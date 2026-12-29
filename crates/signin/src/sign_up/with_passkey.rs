//! The last step for somebody new who makes a passkey there. Without one, the button beside it does the same.

use axum::extract::State;
use axum::response::Response;
use hallkeep_core::{JustShown, Keeps, MeansVersion, PersonId, SignedInBy};
use serde::Deserialize;
use uuid::Uuid;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::invitations::Typed;
use crate::problem::{Problem, WrongField};
use crate::setup::typed_title;
use crate::sign_in::Asked;
use crate::site::Part;
use crate::steps::{Answer, Sent, Step, go};
use crate::{App, Storage};

use super::{IS_KNOWN, SaysNew, SentAgreed, TERMS_MOVED};

#[derive(Deserialize)]
pub struct Fields {
    #[serde(default)]
    request: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    given_name: String,
    #[serde(default)]
    family_name: String,
    #[serde(flatten)]
    agreed: SentAgreed,
}

pub async fn start<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Sent(here, fields): Sent<Fields>,
) -> Result<Response, Problem> {
    // Before their device makes one that would be for nothing.
    let page = app.may_go_on(&here, id).await?;
    let name = typed_title(&fields.name);
    let (typed, parts) = Typed::read(&fields.given_name, &fields.family_name);
    let (Ok(name), Some(parts)) = (&name, parts) else {
        let wrong = name.err().map(|message| WrongField {
            name: "name",
            message: message.into(),
        });
        let all = wrong.into_iter().chain(typed.faults());
        return Err(Problem::Fields(all.collect()));
    };
    let agreed = fields.agreed.read(&page.takes);
    let agreed = agreed.ok_or(Problem::from(&TERMS_MOVED))?;
    let person = PersonId::new();
    let passkeys = &here.site.passkeys;
    let (options, state) = passkeys.ask_new(person, name, Vec::new())?;
    let step = Step::SignUp {
        state,
        request: fields.request,
        code: Some(id),
        person: person.as_uuid(),
        name: name.clone(),
        parts,
        address: String::new(),
        is_invited: false,
        keeps: Keeps::default(),
        agreed,
    };
    app.ask(&here, &step, options).await
}

pub async fn finish<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Sent(here, answer): Sent<Answer<RegisterPublicKeyCredential>>,
) -> Result<Response, Problem> {
    let page = app.may_go_on(&here, id).await?;
    let Step::SignUp {
        state,
        request,
        code,
        person,
        name,
        parts,
        agreed,
        ..
    } = app.step(&here, answer.step).await?
    else {
        return Err(Problem::StepOver);
    };
    if code != Some(id) {
        return Err(Problem::StepOver);
    }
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
        name,
        parts,
        passkey: Some(passkey),
        agreed,
    };
    app.signs_up_as_new(&here, id, &page, new).await?;
    let session = here.start_session(&app, person, by).await?;
    let session = session.map_err(|_| Problem::from(&IS_KNOWN))?;
    let asked = Asked {
        request,
        ..Asked::default()
    };
    Ok(go(&app.goes_to(&here, &asked).await?.to, Some(session)))
}
