//! The last step for somebody new who makes a passkey there. Without one, the button beside it does the same.

use axum::extract::State;
use axum::response::Response;
use hallkeep_core::{JustShown, Keeps, MeansVersion, PersonId, SignedInBy};
use serde::Deserialize;
use uuid::Uuid;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::coming::Brought;
use crate::invitations::Typed;
use crate::problem::{Problem, WrongField};
use crate::setup::typed_title;
use crate::sign_in::Asked;
use crate::site::Part;
use crate::steps::{Answer, Sent, Step, go};
use crate::{App, Storage};

use super::{CHANGED, IS_KNOWN, SaysNew, SentAgreed, SentPlace, TERMS_MOVED};

#[derive(Deserialize)]
pub struct Fields {
    #[serde(default)]
    request: Option<String>,
    #[serde(default)]
    account: Option<Uuid>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    given_name: String,
    #[serde(default)]
    family_name: String,
    #[serde(flatten)]
    agreed: SentAgreed,
    #[serde(flatten)]
    place: SentPlace,
}

pub async fn start<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Sent(here, fields): Sent<Fields>,
) -> Result<Response, Problem> {
    // Before their device makes one that would be for nothing.
    let place = fields.place;
    let asked = Asked {
        request: fields.request,
        ..Asked::default()
    };
    let page = app.may_go_on(&here, id, &asked, place.wants()).await?;
    let page = page.map_err(|_| Problem::from(&CHANGED))?;
    let to = place.to_go_to(&page.takes.into)?;
    let name = typed_title(&fields.name);
    let (typed, parts) = Typed::read(&fields.given_name, &fields.family_name);
    let (Ok(name), Some(parts), Ok(_)) = (&name, parts, &to) else {
        let wrong = |name, message: &'static str| WrongField {
            name,
            message: message.into(),
        };
        let name = name.err().map(|message| wrong("name", message));
        let title = to.err().map(|message| wrong("organization", message));
        let all = name.into_iter().chain(title).chain(typed.faults());
        return Err(Problem::Fields(all.collect()));
    };
    let agreed = fields.agreed.read(&page.takes);
    let agreed = agreed.ok_or(Problem::from(&TERMS_MOVED))?;
    let person = PersonId::new();
    let passkeys = &here.site.passkeys;
    let (options, state) = passkeys.ask_new(person, name, Vec::new())?;
    let step = Step::SignUp {
        state,
        request: asked.request,
        code: Some(id),
        person: person.as_uuid(),
        name: name.clone(),
        parts,
        place,
        address: String::new(),
        is_invited: false,
        keeps: Keeps::default(),
        account: fields.account,
        agreed,
    };
    app.ask(&here, &step, options).await
}

pub async fn finish<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Sent(here, answer): Sent<Answer<RegisterPublicKeyCredential>>,
) -> Result<Response, Problem> {
    app.counts_digits(&here, id).await?;
    let Step::SignUp {
        state,
        request,
        code,
        person,
        name,
        parts,
        account,
        agreed,
        place,
        ..
    } = app.step(&here, answer.step).await?
    else {
        return Err(Problem::StepOver);
    };
    if code != Some(id) {
        return Err(Problem::StepOver);
    }
    let asked = Asked {
        request,
        account,
        ..Asked::default()
    };
    let page = app.goes_on(&here, id, &asked, place.wants()).await?;
    let page = page.map_err(|_| Problem::from(&CHANGED))?;
    let to = place.to_go_to(&page.takes.into)?;
    let to = to.map_err(|_| Problem::StepOver)?;
    let brought = Brought::of(&app, &here, &asked).await?;
    let passkeys = &here.site.passkeys;
    let title = "First passkey".to_owned();
    let passkey = app
        .new_passkeys
        .read(passkeys, &answer.credential, &state, title);
    let passkey = passkey.await?;
    let person = PersonId::from_uuid(person);
    // Nobody new has lost anything.
    let version = MeansVersion::default();
    let by = JustShown::with(SignedInBy::Passkey, version, &passkey.credential_id);
    let new = SaysNew {
        person,
        to,
        name,
        parts,
        passkey: Some(passkey),
        agreed,
    };
    app.signs_up_as_new(&here, id, &page, brought.as_ref(), new)
        .await?;
    let session = here.start_session(&app, person, by).await?;
    let session = session.map_err(|_| Problem::from(&IS_KNOWN))?;
    Ok(go(&app.goes_to(&here, &asked).await?.to, Some(session)))
}
