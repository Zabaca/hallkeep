//! Signing up to an app that takes people whom nobody invited (ticket 41, refusal R57).
//!
//! Three pages: an address, the six digits that went to it, and what they are called. Until the digits are
//! right nothing says whether the address is known here. Each page is the same for every address, and what
//! differs stands in the letter alone. Whoever signs in here already is signed in by the same digits.

mod known;
mod with_passkey;

use std::borrow::Cow;

use askama::Template;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use hallkeep_core::{
    CameTo, CodeFor, InvitedThere, JustShown, MaySignUp, MeansVersion, NameParts, NewMeans,
    NewPasskey, PersonId, Role, ShownCode, SignInRefusal, SignedInBy, SignedUp, SignsUp, SignsUpTo,
    TakesPeople, Try, WhoSignsUp,
};
use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::invitations::Typed;
use crate::means::NO_MAIL;
use crate::means::code::{Address, After, Digits, and_after, wrong_digits};
use crate::pages::{AskedBy, CodePage, Frame, Wrong, show, show_as};
use crate::problem::{Held, Problem, Told};
use crate::setup::{typed_address, typed_title};
use crate::sign_in::Asked;
use crate::site::{Here, Part};
use crate::steps::Posted;
use crate::{App, Storage};

const NOT_OPEN: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "sign_up_not_open",
    title: "You cannot sign up here by yourself",
    detail: "This app takes nobody new whom no one invited. Ask whoever told you about it to invite you. If you have been here before, open the app again and sign in.",
};

/// The same whether there is such an organization or not, and whoever they are.
const NOT_THERE: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "sign_up_not_there",
    title: "Nobody gets in there by signing up",
    detail: "The app asked for one organization, and people get into that one by an invitation alone. Ask whoever told you about it to invite you. If you have been here before, open the app again and sign in.",
};

const OVER: Told = Told {
    status: StatusCode::GONE,
    code: "sign_up_over",
    title: "These digits are over",
    detail: "They were used already, are more than an hour old, or were typed in another browser. If you have signed up, just sign in. If not, open the app again and sign up once more.",
};

/// Only for whoever has shown that the address is theirs.
const NOT_WITH_THIS: Told = Told {
    status: StatusCode::CONFLICT,
    code: "sign_up_not_with_this_address",
    title: "You cannot sign up with this address",
    detail: "Somebody belonged there with it before, or still does. If that is you, sign in, or ask an admin there to invite you. If not, they can invite you too, or use another address.",
};

const IS_KNOWN: Told = Told {
    status: StatusCode::CONFLICT,
    code: "signs_in_already",
    title: "Somebody signs in with this address already",
    detail: "Nothing was changed. If that is you, open the app again and sign in.",
};

pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
        .route("/sign-up", get(ask::<S>).post(asked::<S>))
        .route("/sign-up/as-i-am", post(known::page_again::<S>))
        .route("/sign-up/as-i-am/join", post(known::join::<S>))
        .route("/sign-up/as-i-am/start", post(known::start::<S>))
        .route("/sign-up/as-i-am/finish", post(known::finish::<S>))
        .route("/sign-up/{code}", get(digits_page::<S>).post(typed::<S>))
        .route("/sign-up/{code}/name", get(name_page::<S>).post(join::<S>))
        .route("/sign-up/{code}/name/start", post(with_passkey::start::<S>))
        .route(
            "/sign-up/{code}/name/finish",
            post(with_passkey::finish::<S>),
        )
}

#[derive(Template)]
#[template(path = "sign_up.html")]
struct SignUpPage {
    frame: Frame,
    asked: Asked,
    app: String,
    address: String,
    wrong: Option<Cow<'static, str>>,
}

#[derive(Template)]
#[template(path = "sign_up_name.html")]
struct NamePage {
    frame: Frame,
    asked: Asked,
    send_to: String,
    takes: TakesPeople,
    invited: Option<InvitedThere>,
    name: String,
    wrong_name: Option<&'static str>,
    typed: Typed,
}

impl NamePage {
    fn as_what(&self) -> Option<&'static str> {
        invited_as(self.invited.as_ref()?.role)
    }
}

/// What somebody is there with this role, where that is more than belonging to it.
fn invited_as(role: Role) -> Option<&'static str> {
    match role {
        Role::Member => None,
        Role::Auditor => Some("an auditor"),
        Role::Helper => Some("a helper"),
        Role::Admin => Some("an admin"),
        Role::Owner => Some("its owner"),
    }
}

/// What they are on the way to, with the organization that the app named, and nothing else that can stand in an
/// address.
fn only_the_way(asked: &Asked) -> Asked {
    let named = asked.named().is_some();
    Asked {
        request: asked.request.clone(),
        through: asked.through.clone().filter(|_| named),
        only: asked.only.clone().filter(|_| named),
        ..Asked::default()
    }
}

/// The mailbox that an address is of, as far as anybody can see from outside: many addresses with a `+` lead to
/// one, and a script has as many of them as it likes.
fn mailbox(address: &str) -> String {
    let (name, domain) = address.rsplit_once('@').unwrap_or((address, ""));
    let name = name.split_once('+').map_or(name, |(name, _)| name);
    format!("{name}@{domain}").to_ascii_lowercase()
}

impl<S: Storage> App<S> {
    /// The app that they are on the way to, when it takes them.
    async fn signs_up_to(&self, here: &Here, asked: &Asked) -> Result<TakesPeople, Problem> {
        if !self.sends_mail {
            return Err(Problem::from(&NO_MAIL));
        }
        let request = self.request(here, asked.request.as_deref()).await?;
        let (_, request) = request.ok_or(Problem::RequestOver)?;
        let app = request.app.ok_or(Problem::from(&NOT_OPEN))?;
        let takes = self.storage.takes_people(app.id).await;
        let takes = takes.map_err(Problem::stored::<S>)?;
        let takes = takes.ok_or(Problem::from(&NOT_OPEN))?;
        // Before anybody signs up: the app's own request would turn them away after it.
        match asked.lets_in_through(takes.into) {
            true => Ok(takes),
            false => Err(Problem::from(&NOT_THERE)),
        }
    }

    /// Counted before the address is looked at, and for every address alike. As all three or none: whoever is told
    /// that no letter goes out has used up none of theirs. Not by session: whoever signs up has
    /// none, and one that is there makes no difference.
    async fn may_be_written_to(
        &self,
        here: &Here,
        mailbox: &str,
        takes: &TakesPeople,
    ) -> Result<(), Problem> {
        let app = takes.app.id.as_uuid();
        let attempts = [
            here.attempt_of_nobody(Try::SignUpFrom, None),
            here.attempt_of_nobody(Try::SignUpLetter, Some(mailbox.as_bytes())),
            here.attempt_of_nobody(Try::SignUpOfApp, Some(app.as_bytes())),
        ];
        let may = self.storage.may_try_all(&attempts, now()).await;
        may.map_err(Problem::stored::<S>)?.map_err(|(at, wait)| {
            let by = match at {
                0 => Held::Network,
                1 => Held::Address,
                _ => Held::App,
            };
            Problem::SignUpHeld { by, wait }
        })
    }

    /// Before the line in which all wait who sign up there, and nothing gives it back: whoever has one code that is
    /// good could otherwise fill that line with it, and everybody else would be told to try again.
    async fn may_take_a_place(&self, here: &Here) -> Result<(), Problem> {
        self.may_try(here.attempt_of_nobody(Try::SignUp, None))
            .await
    }

    /// What the digits that they have typed are good for by now.
    async fn may_go_on(&self, here: &Here, id: Uuid) -> Result<NamePage, Problem> {
        let attempt = here.attempt(Try::EmailCode, Some(id.as_bytes()));
        self.may_try(attempt).await?;
        let may = self.storage.may_sign_up(shown(here, id), now()).await;
        let (takes, invited) = match may.map_err(Problem::stored::<S>)? {
            MaySignUp::Yes { takes, invited } => (takes, invited),
            MaySignUp::NotOpen => return Err(Problem::from(&NOT_OPEN)),
            MaySignUp::NotWithThis => return Err(Problem::from(&NOT_WITH_THIS)),
            MaySignUp::Over => return Err(Problem::from(&OVER)),
        };
        self.storage.it_worked(attempt).await;
        let name = invited.as_ref().and_then(|one| one.name.clone());
        Ok(NamePage {
            frame: frame_for(here, &takes),
            asked: Asked::default(),
            send_to: format!("/sign-up/{id}/name"),
            takes,
            name: name.unwrap_or_default(),
            invited,
            wrong_name: None,
            typed: Typed::default(),
        })
    }
}

/// What somebody new says of themselves.
struct SaysNew {
    person: PersonId,
    name: String,
    parts: NameParts,
    passkey: Option<NewPasskey>,
}

impl<S: Storage> App<S> {
    async fn signs_up_as_new(
        &self,
        here: &Here,
        id: Uuid,
        takes: &TakesPeople,
        new: SaysNew,
    ) -> Result<(), Problem> {
        self.may_take_a_place(here).await?;
        let signs_up = SignsUp {
            app: takes.app.id,
            to: SignsUpTo::Customer(takes.into),
            name: new.name,
            parts: new.parts,
            who: WhoSignsUp::New {
                person: new.person,
                means: new.passkey.map(NewMeans::Passkey),
                shown: shown(here, id),
            },
        };
        let done = self.storage.sign_up(&signs_up, now()).await;
        Err(Problem::from(match done.map_err(Problem::stored::<S>)? {
            SignedUp::Joined(_) => return Ok(()),
            SignedUp::NotShown => &OVER,
            SignedUp::HasLeft | SignedUp::NotTheirAddress | SignedUp::GoesByOwner => &NOT_WITH_THIS,
            SignedUp::Not(_) => &IS_KNOWN,
            SignedUp::NotOpen => &NOT_OPEN,
        }))
    }
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn shown(here: &Here, id: Uuid) -> ShownCode {
    ShownCode {
        id,
        browser: here.browser(),
    }
}

async fn ask<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
    after: Result<Query<After>, QueryRejection>,
    who: Result<Query<known::As>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&Asked::of(asked));
    let who = known::As::of(who);
    if !who.is_new() && here.session(&app).await?.is_some() {
        return known::page(&app, &here, asked, who).await;
    }
    let takes = app.signs_up_to(&here, &asked).await?;
    show(&SignUpPage {
        frame: frame_for(&here, &takes),
        asked,
        app: takes.app.title,
        address: After::address(after, &here),
        wrong: None,
    })
}

async fn asked<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, typed): Posted<Address>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&asked);
    let takes = app.signs_up_to(&here, &asked).await?;
    let address = match typed_address(&typed.address) {
        Ok(address) => address,
        Err(message) => {
            let page = SignUpPage {
                frame: frame_for(&here, &takes),
                asked,
                app: takes.app.title,
                address: typed.address.trim().to_owned(),
                wrong: Some(message),
            };
            return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
        }
    };
    let mailbox = mailbox(&address);
    app.may_be_written_to(&here, &mailbox, &takes).await?;
    let to = CodeFor::SignUp;
    let id = app.send_code(&here, &address, to, None, Some(takes.app.id), &[]);
    let id = id.await?;
    let to = asked.at(&format!("/sign-up/{id}"));
    let mut response = Redirect::to(&here.link(&to)).into_response();
    // For whoever asks for another from the next page.
    here.keep(id.as_bytes(), &address, &mut response)?;
    Ok(response)
}

/// Its last line says what they sign up to, and whose it is.
fn frame_for(here: &Here, takes: &TakesPeople) -> Frame {
    Frame::of(here).by(Some(AskedBy {
        app: takes.app.title.clone(),
        owner: takes.owner_title.clone(),
    }))
}

fn digits_page_of(
    here: &Here,
    by: Option<AskedBy>,
    asked: Asked,
    id: Uuid,
    wrong: Option<Wrong>,
) -> CodePage {
    CodePage {
        frame: Frame::of(here).by(by),
        purpose: CodeFor::SignUp,
        to: here.typed_by(id.as_bytes()),
        send_to: format!("/sign-up/{id}"),
        again: and_after(&asked.at("/sign-up"), id),
        asked,
        wrong,
    }
}

/// The same for whoever opens it: that digits were asked for says nothing of anyone.
async fn digits_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<Uuid>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&Asked::of(asked));
    let by = app.on_the_way(&here, &asked).await?;
    show(&digits_page_of(&here, by, asked, id, None))
}

async fn typed<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Posted(here, asked, typed): Posted<Digits>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&asked);
    let attempt = here.attempt(Try::EmailCode, Some(id.as_bytes()));
    app.may_try(attempt).await?;
    let tried = app.digits_are(&here, id, CodeFor::SignUp, &typed.code);
    let (tried, right) = tried.await?;
    let came = match (&tried, right) {
        (Some(_), Some(_)) => {
            let came = app
                .storage
                .code_to_sign_up_was_right(shown(&here, id), now());
            came.await.map_err(Problem::stored::<S>)?
        }
        _ => None,
    };
    let (Some(tried), Some(came)) = (&tried, came) else {
        // Looked up in any case, as for a code to sign in with: whoever is known finds it in their log.
        let whose = match &tried {
            Some(tried) => {
                let whose = app.storage.person_at(&tried.address).await;
                whose.map_err(Problem::stored::<S>)?
            }
            None => None,
        };
        let whose = whose.map(|(person, _)| person);
        let reference = app.refused(whose, SignInRefusal::EmailCodeWrong).await?;
        let wrong = Some(wrong_digits(Some(reference)));
        let by = app.on_the_way(&here, &asked).await?;
        let page = digits_page_of(&here, by, asked, id, wrong);
        return show_as(StatusCode::FORBIDDEN, &page);
    };
    app.storage.it_worked(attempt).await;
    // The letter came to somebody who wanted it, which is told once. What the network has used stays used.
    if came != (CameTo::SignUp { is_first: false }) {
        let mailbox = mailbox(&tried.address);
        let to_them = here.attempt_of_nobody(Try::SignUpLetter, Some(mailbox.as_bytes()));
        app.storage.it_worked(to_them).await;
        if let Some(app_id) = tried.app {
            let app_id = app_id.as_uuid();
            let of_app = here.attempt_of_nobody(Try::SignUpOfApp, Some(app_id.as_bytes()));
            app.storage.it_worked(of_app).await;
        }
    }
    match came {
        CameTo::SignIn(person, version) => {
            let by = JustShown::new(SignedInBy::EmailCode, version);
            app.first_shown(&here, person, by, &asked).await
        }
        CameTo::SignUp { .. } => {
            let to = here.link(&asked.at(&format!("/sign-up/{id}/name")));
            Ok(Redirect::to(&to).into_response())
        }
    }
}

async fn name_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<Uuid>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let page = app.may_go_on(&here, id).await?;
    show(&NamePage {
        asked: only_the_way(&Asked::of(asked)),
        ..page
    })
}

#[derive(Deserialize)]
struct Named {
    /// Sent by the button for a passkey when the page had lost its script.
    #[serde(default)]
    passkey: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    given_name: String,
    #[serde(default)]
    family_name: String,
}

async fn join<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Posted(here, asked, typed): Posted<Named>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&asked);
    let page = app.may_go_on(&here, id).await?;
    let name = typed_title(&typed.name);
    let (parts_typed, parts) = Typed::read(&typed.given_name, &typed.family_name);
    let (Ok(name), Some(parts)) = (&name, parts) else {
        let page = NamePage {
            asked,
            name: typed.name.trim().to_owned(),
            wrong_name: name.err(),
            typed: parts_typed,
            ..page
        };
        return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
    };
    if typed.passkey.is_some() {
        return show(&NamePage {
            frame: Frame::without_script(&here).by(page.frame.line.by),
            asked,
            name: name.clone(),
            typed: parts_typed,
            ..page
        });
    }
    let person = PersonId::new();
    let new = SaysNew {
        person,
        name: name.clone(),
        parts,
        passkey: None,
    };
    app.signs_up_as_new(&here, id, &page.takes, new).await?;
    // Nobody new has lost anything.
    let by = JustShown::new(SignedInBy::EmailCode, MeansVersion::default());
    app.first_shown(&here, person, by, &asked).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_one_mailbox_are_counted_together() {
        for (address, is) in [
            ("robin@example.com", "robin@example.com"),
            ("Robin+1@Example.com", "robin@example.com"),
            ("robin+a+b@example.com", "robin@example.com"),
            ("ro.bin@example.com", "ro.bin@example.com"),
            ("\"a@b\"@example.com", "\"a@b\"@example.com"),
            ("robin", "robin@"),
        ] {
            assert_eq!(mailbox(address), is);
        }
    }

    #[test]
    fn nothing_but_the_way_to_the_app_goes_along() {
        let asked = Asked {
            request: Some("0190a5c0-0000-7000-8000-000000000000".to_owned()),
            through: Some("0190a5c0-0000-7000-8000-000000000001".to_owned()),
            only: Some("1".to_owned()),
            then: Some("ways-in".to_owned()),
            signed_out: Some(String::new()),
        };
        let only = only_the_way(&asked);
        assert_eq!(
            only.at("/sign-up"),
            "/sign-up?request=0190a5c0-0000-7000-8000-000000000000\
            &through=0190a5c0-0000-7000-8000-000000000001&only=1"
        );
        // One that they chose is not one that the app named.
        let chosen = only_the_way(&Asked {
            only: None,
            ..asked
        });
        assert_eq!(
            chosen.at("/sign-up"),
            "/sign-up?request=0190a5c0-0000-7000-8000-000000000000"
        );
        assert!(only.signed_out.is_none());
    }
}
