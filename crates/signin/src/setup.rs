//! Setting an installation up: its first organization, with its owner and their passkey. It is there
//! until it has been done once.

use std::borrow::Cow;
use std::time::Duration;

use axum::Extension;
use axum::extract::State;
use axum::response::Response;
use hallkeep_core::{
    JustShown, MeansVersion, NewInstallation, NoAddress, NoTitle, PersonId, SignedInBy, Try,
    mail_address, title,
};
use hallkeep_keys::{TokenHash, TokenKind};
use serde::Deserialize;
use time::OffsetDateTime;
use tokio::time::timeout;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::pages::{Frame, SetupPage, show};
use crate::problem::{Problem, WrongField};
use crate::site::{Here, Part};
use crate::steps::{Answer, Posted, Sent, Step, go};
use crate::{App, Storage};

/// How long the end of setup waits for the first signing key. With what the database may take before
/// it, that is less than a request may take.
const FIRST_KEY: Duration = Duration::from_secs(5);

const OVER: Problem = Problem::LinkOver {
    command: "hallkeep setup-link",
};

/// As the person typed them.
#[derive(Default, Deserialize)]
pub struct Fields {
    #[serde(default)]
    pub organization: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub address: String,
}

/// The hash of a link that still works.
async fn working<S: Storage>(app: &App<S>, here: &Here, link: &str) -> Result<[u8; 32], Problem> {
    let hash = TokenHash::of_presented(TokenKind::Setup, link).map_err(|_| OVER)?;
    let hash = *hash.as_bytes();
    let attempt = here.attempt(Try::Link, Some(&hash));
    app.may_try(attempt).await?;
    let works = app
        .storage
        .setup_link_works(hash, OffsetDateTime::now_utc());
    if !works.await.map_err(Problem::stored::<S>)? {
        return Err(OVER);
    }
    app.storage.it_worked(attempt).await;
    Ok(hash)
}

pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(link): Part<String>,
) -> Result<Response, Problem> {
    working(&app, &here, &link).await?;
    show(&SetupPage {
        frame: Frame::of(&here),
        link,
        typed: Fields::default(),
    })
}

pub async fn page_again<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Posted(here, _, typed): Posted<Fields>,
) -> Result<Response, Problem> {
    working(&app, &here, &link).await?;
    show(&SetupPage {
        frame: Frame::without_script(&here),
        link,
        typed,
    })
}

pub async fn start<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Sent(here, fields): Sent<Fields>,
) -> Result<Response, Problem> {
    let link = working(&app, &here, &link).await?;
    let mut wrong = Vec::new();
    let mut read = |name, value: &str| {
        typed_title(value).unwrap_or_else(|message| {
            let message = message.into();
            wrong.push(WrongField { name, message });
            String::new()
        })
    };
    let organization = read("organization", &fields.organization);
    let name = read("name", &fields.name);
    let address = typed_address(&fields.address);
    let address = address.map_err(|message| {
        let name = "address";
        wrong.push(WrongField { name, message });
    });
    let (true, Ok(address)) = (wrong.is_empty(), address) else {
        return Err(Problem::Fields(wrong));
    };
    let person = PersonId::new();
    let (options, state) = here.site.passkeys.ask_new(person, &name, Vec::new())?;
    let step = Step::SetUp {
        state,
        link,
        person: person.as_uuid(),
        organization,
        name,
        address,
    };
    app.ask(&here, &step, options).await
}

pub async fn finish<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Sent(here, answer): Sent<Answer<RegisterPublicKeyCredential>>,
) -> Result<Response, Problem> {
    let used = working(&app, &here, &link).await?;
    let Step::SetUp {
        state,
        link,
        person,
        organization,
        name,
        address,
    } = app.step(&here, answer.step).await?
    else {
        return Err(Problem::StepOver);
    };
    if used != link {
        return Err(Problem::StepOver);
    }
    let person = PersonId::from_uuid(person);
    let (passkeys, title) = (&here.site.passkeys, "First passkey".to_owned());
    let passkey = app
        .new_passkeys
        .read(passkeys, &answer.credential, &state, title);
    let passkey = passkey.await?;
    // Nobody new has lost anything.
    let version = MeansVersion::default();
    let by = JustShown::with(SignedInBy::Passkey, version, &passkey.credential_id);
    let new = NewInstallation {
        issuer: here.site.issuer.clone(),
        passkey_domain: here.site.domain.clone(),
        organization,
        person,
        name,
        address,
        passkey,
    };
    let done = app.storage.set_up(link, &new, OffsetDateTime::now_utc());
    if !done.await.map_err(Problem::stored::<S>)? {
        return Err(OVER);
    }
    app.set_up.notify_one();
    let session = here.start_session(&app, person, by);
    let session = session.await?.ok();
    // So that the first app they open can sign them in. It is set up without it too.
    let _ = timeout(FIRST_KEY, app.keys.clone().wait_for(Result::is_ok)).await;
    Ok(go(&here.link("/"), session))
}

/// The name that somebody typed, as it is kept, or what to say beside the field. `hallkeep_core::title` says
/// what is left out of it.
pub fn typed_title(typed: &str) -> Result<String, &'static str> {
    title(typed).map_err(|why| match why {
        NoTitle::Nothing => "Fill this in.",
        NoTitle::TooLong => "Use at most 200 characters.",
        NoTitle::Hidden => {
            "There is a line break in this, a mark that turns the direction of writing, or a character that not every device can show. Type it here instead of pasting it."
        }
        NoTitle::Piled => {
            "One letter in this has more marks over or under it than any writing has. Take some of them away."
        }
    })
}

/// The email address that somebody typed, as Hallkeep writes it, or what to say beside the field.
pub fn typed_address(typed: &str) -> Result<String, Cow<'static, str>> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err("Fill this in.".into());
    }
    mail_address(typed).map_err(|why| match why {
        NoAddress::Malformed => "Write the whole address, such as robin@example.com.".into(),
        NoAddress::TooLong => "Use an address of at most 254 characters.".into(),
        why => format!("{why} {}", why.fix()).into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_something_people_can_read() {
        for good in ["R", "Robin Vega", &"é".repeat(200)] {
            assert_eq!(typed_title(good).as_deref(), Ok(good));
        }
        for bad in [
            "",
            "\u{3164}",
            "a\nb",
            "a\0b",
            "\u{202e}kraP miK",
            &"é".repeat(201),
        ] {
            assert!(typed_title(bad).is_err(), "{bad:?}");
        }
        assert_eq!(typed_title(" Kim\u{200b} Park ").as_deref(), Ok("Kim Park"));
    }

    #[test]
    fn whoever_types_an_address_reads_what_is_wrong_with_it() {
        assert_eq!(
            typed_address(" robin@m\u{fc}ller.example ").as_deref(),
            Ok("robin@xn--mller-kva.example")
        );
        let long = format!("robin@{}example.com", "a.".repeat(130));
        for (typed, says) in [
            (" ", "Fill this in."),
            ("robin", "Write the whole address"),
            (&long, "at most 254 characters"),
            ("s\u{430}m@example.com", "looks like \"a\". Type it anew"),
        ] {
            let said = typed_address(typed).unwrap_err();
            assert!(said.contains(says), "{said}");
        }
    }
}
