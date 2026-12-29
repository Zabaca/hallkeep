//! Six digits by mail: to sign in, and to show that an address is somebody's.
//!
//! Whoever asks for one is answered before anybody has looked whether the address is known. That is
//! seen where the letter is written, and only there (refusal R13).

use std::collections::BTreeSet;

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{
    AppId, CodeFor, FullySignedIn, JustShown, MailedCode, MeansChange, OrganizationId, PersonId,
    SignInRefusal, SignedInBy, TriedCode, Try, UsedCode,
};
use hallkeep_keys::{SixDigits, code_asked, open_digits, seal_digits};
use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::means::own::{Said, change, fresh, fresh_to_change};
use crate::means::{GONE, NO_MAIL};
use crate::pages::{AskCodePage, CodePage, Frame, Wrong, show, show_as};
use crate::problem::Problem;
use crate::setup::typed_address;
use crate::sign_in::{Asked, Own};
use crate::site::{Here, Part};
use crate::steps::Posted;
use crate::{App, Storage};

pub async fn ask<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
    after: Result<Query<After>, QueryRejection>,
) -> Result<Response, Problem> {
    if !app.sends_mail {
        return Err(Problem::from(&NO_MAIL));
    }
    let asked = Asked::of(asked);
    let way = app.at_sign_in(&here, &asked).await?;
    show(&AskCodePage {
        frame: Frame::of(&here).on(way),
        asked,
        address: After::address(after, &here),
        wrong: None,
    })
}

/// The code that was asked for before, for whoever asks for another.
#[derive(Deserialize)]
pub struct After {
    after: Option<String>,
}

impl After {
    /// The address that this browser typed for it.
    pub fn address(after: Result<Query<Self>, QueryRejection>, here: &Here) -> String {
        let after = after.ok().and_then(|Query(after)| after.after);
        let after = after.and_then(|id| Uuid::try_parse(&id).ok());
        let typed = after.and_then(|id| here.typed_by(id.as_bytes()));
        typed.unwrap_or_default()
    }
}

#[derive(Deserialize)]
pub struct Address {
    #[serde(default)]
    pub address: String,
}

/// A code that was right.
struct Right {
    used: UsedCode,
    says_to: Vec<OrganizationId>,
}

impl<S: Storage> App<S> {
    /// Makes a code and queues its letter. Gives the code's id. `says_to` are the organizations that the
    /// person says the address to, once the digits are right, and `app` is the one that somebody signs up to.
    pub async fn send_code(
        &self,
        here: &Here,
        address: &str,
        purpose: CodeFor,
        person: Option<PersonId>,
        app: Option<AppId>,
        says_to: &[OrganizationId],
    ) -> Result<Uuid, Problem> {
        let id = Uuid::now_v7();
        let digits = SixDigits::new().map_err(Problem::failed)?;
        let code = MailedCode {
            id,
            browser: here.browser(),
            address: address.to_owned(),
            purpose,
            person,
            app,
            account: None,
            sealed: seal_digits(&self.ring, id, &digits, says_to).map_err(Problem::failed)?,
        };
        self.queue_code(here, code).await
    }

    /// The same for somebody new who came with an account at an outside login, which waits under this id.
    pub async fn send_code_to_join(
        &self,
        here: &Here,
        address: &str,
        account: Uuid,
    ) -> Result<Uuid, Problem> {
        let id = Uuid::now_v7();
        let digits = SixDigits::new().map_err(Problem::failed)?;
        let code = MailedCode {
            id,
            browser: here.browser(),
            address: address.to_owned(),
            purpose: CodeFor::Join,
            person: None,
            app: None,
            account: Some(account),
            sealed: seal_digits(&self.ring, id, &digits, &[]).map_err(Problem::failed)?,
        };
        self.queue_code(here, code).await
    }

    async fn queue_code(&self, here: &Here, code: MailedCode) -> Result<Uuid, Problem> {
        let (id, now) = (code.id, OffsetDateTime::now_utc());
        let job = code_asked(id, matches!(code.purpose, CodeFor::SignUp | CodeFor::Join));
        let kept = self.storage.keep_code(&code, &job, here.from, now);
        kept.await.map_err(Problem::stored::<S>)?;
        Ok(id)
    }

    /// Tries a code that was sent, which counts whether or not it is right. The second is there when it was, and
    /// is whom the person says the address to.
    pub async fn digits_are(
        &self,
        here: &Here,
        id: Uuid,
        purpose: CodeFor,
        typed: &str,
    ) -> Result<(Option<TriedCode>, Option<Vec<OrganizationId>>), Problem> {
        let now = OffsetDateTime::now_utc();
        let tried = self.storage.try_code(id, here.browser(), purpose, now);
        let Some(tried) = tried.await.map_err(Problem::stored::<S>)? else {
            return Ok((None, None));
        };
        let opened = open_digits(&self.ring, id, tried.sealed.clone()).map_err(Problem::failed)?;
        let is_right = SixDigits::are(typed, opened.digits());
        Ok((Some(tried), is_right.then(|| opened.says_to())))
    }

    /// The same, and it is used when it was right.
    async fn code_is_right(
        &self,
        here: &Here,
        id: Uuid,
        purpose: CodeFor,
        typed: &str,
    ) -> Result<(Option<TriedCode>, Option<Right>), Problem> {
        let (tried, right) = self.digits_are(here, id, purpose, typed).await?;
        let Some(says_to) = right else {
            return Ok((tried, None));
        };
        // Of two who type it at once, one is right.
        let used = self.storage.use_code(id, OffsetDateTime::now_utc()).await;
        let used = used.map_err(Problem::stored::<S>)?;
        Ok((tried, used.map(|used| Right { used, says_to })))
    }
}

pub async fn asked<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, typed): Posted<Address>,
) -> Result<Response, Problem> {
    if !app.sends_mail {
        return Err(Problem::from(&NO_MAIL));
    }
    let address = match typed_address(&typed.address) {
        Ok(address) => address,
        Err(message) => {
            let way = app.at_sign_in(&here, &asked).await?;
            let page = AskCodePage {
                frame: Frame::of(&here).on(way),
                asked,
                address: typed.address.trim().to_owned(),
                wrong: Some(message),
            };
            return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
        }
    };
    let attempt = here.attempt(Try::EmailCodeSent, Some(address.as_bytes()));
    app.may_try(attempt).await?;
    let id = app
        .send_code(&here, &address, CodeFor::SignIn, None, None, &[])
        .await?;
    let to = asked.at(&format!("/sign-in/code/{id}"));
    let mut response = Redirect::to(&here.link(&to)).into_response();
    // For whoever asks for another from the next page.
    here.keep(id.as_bytes(), &address, &mut response)?;
    Ok(response)
}

/// The same address, saying which code came before.
pub fn and_after(path: &str, id: Uuid) -> String {
    let with = if path.contains('?') { '&' } else { '?' };
    format!("{path}{with}after={id}")
}

fn page_of(here: &Here, asked: Asked, id: Uuid, wrong: Option<Wrong>) -> CodePage {
    CodePage {
        frame: Frame::of(here),
        purpose: CodeFor::SignIn,
        to: None,
        send_to: format!("/sign-in/code/{id}"),
        again: and_after(&asked.at("/sign-in/code"), id),
        asked,
        wrong,
    }
}

/// The same for whoever opens it: that a code was asked for says nothing of anyone.
pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<Uuid>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let mut page = page_of(&here, Asked::of(asked), id, None);
    let way = app.at_sign_in(&here, &page.asked).await?;
    page.frame.set_way(way);
    show(&page)
}

#[derive(Deserialize)]
pub struct Digits {
    #[serde(default)]
    pub code: String,
}

/// The organizations that show an address, by the page that they ask for a code on: their ids with commas
/// between. Whoever says that it is theirs says it to these, and not to one that wrote it since.
#[derive(Deserialize)]
pub struct Named {
    #[serde(default)]
    named: String,
}

impl Named {
    /// One that is no id is passed over.
    fn ids(&self) -> impl Iterator<Item = OrganizationId> {
        self.named.split(',').filter_map(|id| id.parse().ok())
    }
}

pub fn wrong_digits(reference: Option<String>) -> Wrong {
    Wrong {
        title: "These digits do not work",
        detail: "Look at the newest letter. A code works once, for ten minutes, and only in the browser it was asked for from. After five wrong tries you need another.",
        reference,
    }
}

pub async fn typed<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Posted(here, asked, typed): Posted<Digits>,
) -> Result<Response, Problem> {
    let attempt = here.attempt(Try::EmailCode, Some(id.as_bytes()));
    app.may_try(attempt).await?;
    let tried = app.code_is_right(&here, id, CodeFor::SignIn, &typed.code);
    let (tried, right) = tried.await?;
    // Looked up also when it was wrong, for the log, so that both take as long.
    let person = match (&right, &tried) {
        (Some(right), _) => right.used.whose,
        (None, Some(tried)) => {
            let person = app.storage.person_at(&tried.address).await;
            person.map_err(Problem::stored::<S>)?
        }
        (None, None) => None,
    };
    let Some((person, version)) = person.filter(|_| right.is_some()) else {
        let whose = person.map(|(person, _)| person);
        let reference = app.refused(whose, SignInRefusal::EmailCodeWrong).await?;
        let mut page = page_of(&here, asked, id, Some(wrong_digits(Some(reference))));
        let way = app.at_sign_in(&here, &page.asked).await?;
        page.frame.set_way(way);
        return show_as(StatusCode::FORBIDDEN, &page);
    };
    app.storage.it_worked(attempt).await;
    let by = JustShown::new(SignedInBy::EmailCode, version);
    app.first_shown(&here, person, by, &asked).await
}

/// Sends a code to an address of theirs that was not shown to be theirs yet.
pub async fn verify<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Posted(here, asked, named): Posted<Named>,
) -> Result<Response, Problem> {
    // The page of their apps leads here too, long after they signed in.
    let full = match fresh(&app, &here, Own::WaysIn, &asked).await? {
        Ok(full) => full,
        Err(show_first) => return Ok(show_first),
    };
    let person = full.person();
    let means = app.storage.own_means(person).await;
    let means = means.map_err(Problem::stored::<S>)?;
    let mut addresses = means.addresses.iter();
    let own = addresses.find(|one| one.id == id && !one.is_verified);
    let own = own.ok_or(Problem::from(&GONE))?;
    let shown_by = own.shown_by.iter().map(|one| one.organization);
    let named: BTreeSet<_> = named.ids().collect();
    let mut says_to: Vec<_> = shown_by.filter(|one| named.contains(one)).collect();
    // Anybody can write a link that leads through an organization, so that alone names none.
    if let Some(one) = asked.through().filter(|one| says_to.contains(one)) {
        says_to = vec![one];
    }
    code_to_show(&app, &here, &full, &own.address, &asked, &says_to).await
}

/// Sends someone a code by which they show that an address is theirs and say it to these organizations, and
/// leads to where they type it.
pub async fn code_to_show<S: Storage>(
    app: &App<S>,
    here: &Here,
    by: &FullySignedIn,
    address: &str,
    asked: &Asked,
    says_to: &[OrganizationId],
) -> Result<Response, Problem> {
    if !app.sends_mail {
        return Err(Problem::from(&NO_MAIL));
    }
    let attempt = here.attempt(Try::EmailCodeSent, Some(address.as_bytes()));
    app.may_try(attempt).await?;
    let code = app.send_code(
        here,
        address,
        CodeFor::Verify,
        Some(by.person()),
        None,
        says_to,
    );
    let to = asked.at(&format!("/ways-in/codes/{}", code.await?));
    Ok(Redirect::to(&here.link(&to)).into_response())
}

fn verify_page_of(here: &Here, asked: Asked, id: Uuid, wrong: Option<Wrong>) -> CodePage {
    CodePage {
        frame: Frame::of(here),
        purpose: CodeFor::Verify,
        to: None,
        send_to: format!("/ways-in/codes/{id}"),
        again: asked.at("/ways-in"),
        asked,
        wrong,
    }
}

pub async fn verify_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<Uuid>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let mut page = verify_page_of(&here, Asked::of(asked), id, None);
    let way = app.on_the_way(&here, &page.asked).await?;
    page.frame.set_way(way);
    show(&page)
}

pub async fn verified<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Posted(here, asked, typed): Posted<Digits>,
) -> Result<Response, Problem> {
    let full = fresh_to_change(&app, &here).await?;
    let attempt = here.attempt(Try::EmailCode, Some(id.as_bytes()));
    app.may_try(attempt).await?;
    let tried = app.code_is_right(&here, id, CodeFor::Verify, &typed.code);
    let (tried, right) = tried.await?;
    // Someone else can have signed in to this browser since it was asked for.
    let own = tried.filter(|tried| tried.person == Some(full.person()));
    let (Some(own), Some(right)) = (own, right) else {
        let mut page = verify_page_of(&here, asked, id, Some(wrong_digits(None)));
        let way = app.on_the_way(&here, &page.asked).await?;
        page.frame.set_way(way);
        return show_as(StatusCode::FORBIDDEN, &page);
    };
    app.storage.it_worked(attempt).await;
    let address = own.address;
    let to = right.says_to;
    let shown = MeansChange::VerifyAddress { address, to };
    change(&app, &full, &shown).await?;
    let to = Said::AddressShown.then_on(&app, &here, &asked).await?;
    to.answer(&app, &here).await
}
