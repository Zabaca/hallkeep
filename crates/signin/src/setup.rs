//! Setting an installation up: its first organization, with its owner and their passkey. It is there
//! until it has been done once.

use std::time::Duration;

use axum::Extension;
use axum::extract::State;
use axum::response::Response;
use hallkeep_core::{JustShown, MeansVersion, NewInstallation, PersonId, SignedInBy, Try};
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
    let mut read = |name, value: &str, check: fn(&str) -> Option<&'static str>| {
        let value = value.trim();
        if let Some(message) = check(value) {
            wrong.push(WrongField { name, message });
        }
        value.to_owned()
    };
    let organization = read("organization", &fields.organization, wrong_title);
    let name = read("name", &fields.name, wrong_title);
    let address = read("address", &fields.address, wrong_address);
    if !wrong.is_empty() {
        return Err(Problem::Fields(wrong));
    }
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
    let passkey =
        here.site
            .passkeys
            .read_new(&answer.credential, &state, "First passkey".to_owned())?;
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

/// What is wrong with a name that people will read.
pub fn wrong_title(value: &str) -> Option<&'static str> {
    if value.is_empty() {
        Some("Fill this in.")
    } else if value.chars().count() > 200 {
        Some("Use at most 200 characters.")
    } else if value.contains(char::is_control) {
        Some("Leave out what cannot be seen, such as a line break.")
    } else {
        None
    }
}

/// Whether it can be an address. Whether it is theirs only a mail to it can show.
pub fn wrong_address(value: &str) -> Option<&'static str> {
    let parts = value.split_once('@');
    let fits = parts
        .is_some_and(|(name, host)| !name.is_empty() && !host.is_empty() && !host.contains('@'));
    if value.is_empty() {
        Some("Fill this in.")
    } else if !fits || value.contains(|letter: char| letter.is_whitespace() || letter.is_control())
    {
        Some("Write the whole address, such as robin@example.com.")
    } else if value.chars().count() > 254 {
        Some("Use an address of at most 254 characters.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_something_people_can_read() {
        for good in ["R", "Robin Vega", &"é".repeat(200)] {
            assert_eq!(wrong_title(good), None);
        }
        for bad in ["", "a\nb", "a\0b", &"é".repeat(201)] {
            assert!(wrong_title(bad).is_some(), "{bad:?}");
        }
    }

    #[test]
    fn an_address_has_a_name_and_a_host() {
        let long = |length: usize| format!("{}@example.com", "a".repeat(length - 12));
        for good in ["robin@example.com", "a@b", &long(254)] {
            assert_eq!(wrong_address(good), None, "{good}");
        }
        for bad in [
            "",
            "robin",
            "@example.com",
            "robin@",
            "robin@a@b",
            "robin vega@example.com",
            "robin@example.com\0",
            &long(255),
        ] {
            assert!(wrong_address(bad).is_some(), "{bad:?}");
        }
    }
}
