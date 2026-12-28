//! The second step: the digits of an authenticator app or a recovery code, and setting it up.

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{
    Changed, FullySignedIn, JustShown, KeptTotp, MeansChange, MeansVersion, Method, PersonId,
    Proven, SecondStep, SignInRefusal, Try,
};
use hallkeep_keys::{Place, Purpose, RecoveryCode, Sealed, Totp};
use qrcodegen::{QrCode, QrCodeEcc};
use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::means::GONE;
use crate::means::own::{Said, change, fresh, fresh_to_change, not_changed};
use crate::pages::{
    CodesWereShownPage, Frame, RecoveryCodesPage, SecondStepPage, SetSecondStepPage, Wrong, show,
    show_as,
};
use crate::problem::Problem;
use crate::sign_in::{Asked, Own};
use crate::site::{Here, Part};
use crate::steps::{Nothing, Posted};
use crate::{App, Storage};

#[derive(Deserialize)]
pub struct Typed {
    #[serde(default)]
    code: String,
}

fn place(person: PersonId, id: Uuid) -> Place {
    Place {
        purpose: Purpose::SecondStep,
        owner: person.as_uuid(),
        row: id,
    }
}

impl<S: Storage> App<S> {
    fn open_totp(&self, person: PersonId, kept: KeptTotp) -> Result<Totp, Problem> {
        let sealed = Sealed::from_bytes(kept.sealed);
        let secret = self.ring.open(&place(person, kept.id), &sealed);
        let secret = secret.map_err(Problem::failed)?;
        Totp::kept(secret.expose()).ok_or_else(|| Problem::failed("a second step is no secret"))
    }

    async fn use_digits(
        &self,
        person: PersonId,
        digits: &str,
    ) -> Result<Option<MeansVersion>, Problem> {
        let kept = self.storage.totp(person).await;
        let Some(kept) = kept.map_err(Problem::stored::<S>)? else {
            return Ok(None);
        };
        let id = kept.id;
        let totp = self.open_totp(person, kept)?;
        let Some(half_minute) = totp.half_minute(digits, OffsetDateTime::now_utc()) else {
            return Ok(None);
        };
        let used = self.storage.use_totp(person, id, half_minute).await;
        used.map_err(Problem::stored::<S>)
    }
}

/// Holds what someone typed against their second step, and uses it up. Gives which it was, or the
/// number under which the refusal is found.
///
/// Only for someone who has shown something of theirs before: whoever could try these about anybody
/// would use up that person's tries.
pub async fn check<S: Storage>(
    app: &App<S>,
    here: &Here,
    person: PersonId,
    typed: &str,
) -> Result<Result<JustShown<SecondStep>, String>, Problem> {
    let (id, code) = (person.as_uuid(), RecoveryCode::typed(typed));
    let (what, step) = match code {
        Some(_) => (Try::RecoveryCode, SecondStep::RecoveryCode),
        None => (Try::SecondStep, SecondStep::Totp),
    };
    let attempt = here.attempt(what, Some(id.as_bytes()));
    app.may_try(attempt).await?;
    let used = match code {
        Some(code) => {
            let now = OffsetDateTime::now_utc();
            let used = app.storage.use_recovery_code(person, code.hash(), now);
            used.await.map_err(Problem::stored::<S>)?
        }
        None => app.use_digits(person, typed).await?,
    };
    let Some(version) = used else {
        let refused = app.refused(Some(person), SignInRefusal::SecondStepWrong);
        return Ok(Err(refused.await?));
    };
    app.storage.it_worked(attempt).await;
    Ok(Ok(JustShown::new(step, version)))
}

pub fn wrong_code(reference: String) -> Wrong {
    Wrong {
        title: "That code does not work",
        detail: "Each code works once. Wait until your app shows the next one, and check that the clock of your phone is right. Or use a recovery code that you have not used yet.",
        reference: Some(reference),
    }
}

fn page_of(here: &Here, asked: Asked, send_to: String, wrong: Option<Wrong>) -> SecondStepPage {
    SecondStepPage {
        frame: Frame::of(here),
        asked,
        send_to,
        wrong,
    }
}

const FROM_A_SESSION: &str = "/sign-in/second-step";

fn after(id: Uuid) -> String {
    format!("{FROM_A_SESSION}/{id}")
}

/// After a password or a code by mail. The same for whoever opens it.
pub async fn page_after<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<Uuid>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let mut page = page_of(&here, Asked::of(asked), after(id), None);
    let way = app.at_sign_in(&here, &page.asked).await?;
    page.frame.set_way(way);
    show(&page)
}

pub async fn typed_after<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Posted(here, asked, typed): Posted<Typed>,
) -> Result<Response, Problem> {
    // Counted before it is looked up, since anybody can make an id up.
    let looks = here.attempt(Try::SecondStep, None);
    app.may_try(looks).await?;
    let now = OffsetDateTime::now_utc();
    let step = app.storage.first_step(id, here.browser(), now).await;
    let step = step.map_err(Problem::stored::<S>)?;
    let Some(step) = step else {
        return Err(app.first_step_over(&here).await?);
    };
    app.storage.it_worked(looks).await;
    let second = match check(&app, &here, step.person, &typed.code).await? {
        Ok(second) => second,
        Err(reference) => {
            let mut page = page_of(&here, asked, after(id), Some(wrong_code(reference)));
            let way = app.at_sign_in(&here, &page.asked).await?;
            page.frame.set_way(way);
            return show_as(StatusCode::FORBIDDEN, &page);
        }
    };
    // Of two that were right at once, one goes on.
    let taken = app.storage.take_first_step(id, here.browser(), now).await;
    if !taken.map_err(Problem::stored::<S>)? {
        return Err(app.first_step_over(&here).await?);
    }
    let asked = Asked {
        request: step.request.map(|id| id.to_string()),
        through: step.through.map(|id| id.to_string()),
        ..asked
    };
    // By the number of the first, which is the older one.
    let (by, at) = (JustShown::new(step.by, step.version), step.proven_at);
    app.all_shown(&here, step.person, by, Some(second.what), at, &asked)
        .await
}

/// For someone who is signed in and has not shown their second step, or not lately.
pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = Asked::of(asked);
    if here.session(&app).await?.is_none() {
        let to = here.link(&asked.at("/sign-in"));
        return Ok(Redirect::to(&to).into_response());
    }
    let mut page = page_of(&here, asked, FROM_A_SESSION.to_owned(), None);
    let way = app.at_sign_in(&here, &page.asked).await?;
    page.frame.set_way(way);
    show(&page)
}

pub async fn typed<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, typed): Posted<Typed>,
) -> Result<Response, Problem> {
    let session = here.session(&app).await?.ok_or(Problem::SignInAgain)?;
    // An organization's word for who this is says nothing of the person, whose tries these are.
    if !session.has_own_sign_in() {
        return Err(Problem::SignInAgain);
    }
    let person = session.person;
    let second = match check(&app, &here, person, &typed.code).await? {
        Ok(second) => second,
        Err(reference) => {
            let to = FROM_A_SESSION.to_owned();
            let mut page = page_of(&here, asked, to, Some(wrong_code(reference)));
            let way = app.at_sign_in(&here, &page.asked).await?;
            page.frame.set_way(way);
            return show_as(StatusCode::FORBIDDEN, &page);
        }
    };
    let second = JustShown::new(Proven::SecondStep(second.what), second.version);
    let now = OffsetDateTime::now_utc();
    let whole = here.step_up(&app, person, session.id, second, now);
    let whole = whole.await?;
    let (_, cookie) = whole.ok_or(Problem::SignInAgain)?;
    let to = app.goes_to(&here, &asked).await?;
    to.answer_with(&app, &here, cookie).await
}

/// A picture that a phone reads, as the outline of its dark squares. Each side has four squares of room.
fn picture(address: &str) -> Result<(String, i32), Problem> {
    let code = QrCode::encode_text(address, QrCodeEcc::Medium).map_err(Problem::failed)?;
    let mut outline = String::new();
    for y in 0..code.size() {
        for x in 0..code.size() {
            if code.get_module(x, y) {
                outline.push_str(&format!("M{} {}h1v1h-1z", x + 4, y + 4));
            }
        }
    }
    Ok((outline, code.size() + 8))
}

/// The secret that waits in this session to be seen working, or a new one.
async fn begun<S: Storage>(app: &App<S>, full: &FullySignedIn) -> Result<(Uuid, Totp), Problem> {
    let person = full.person();
    let kept = app.storage.begun_totp(full).await;
    if let Some(kept) = kept.map_err(Problem::stored::<S>)? {
        return Ok((kept.id, app.open_totp(person, kept)?));
    }
    let (id, totp) = (Uuid::now_v7(), Totp::new().map_err(Problem::failed)?);
    let sealed = app.ring.seal(&place(person, id), totp.expose());
    let sealed = sealed.map_err(Problem::failed)?.as_bytes().to_vec();
    change(app, full, &MeansChange::BeginTotp { id, sealed }).await?;
    Ok((id, totp))
}

async fn set_as<S: Storage>(
    app: &App<S>,
    here: &Here,
    asked: Asked,
    full: &FullySignedIn,
    wrong: Option<Wrong>,
) -> Result<SetSecondStepPage, Problem> {
    let (id, totp) = begun(app, full).await?;
    let means = app.storage.own_means(full.person()).await;
    let means = means.map_err(Problem::stored::<S>)?;
    let mut own = means.addresses.iter();
    let own = own.find(|one| one.is_verified).map(|one| &one.address);
    let address = totp.address(&here.site.title, own.unwrap_or(&means.name));
    let address = address.map_err(Problem::failed)?;
    let (outline, side) = picture(&address)?;
    Ok(SetSecondStepPage {
        frame: Frame::of(here).on(app.on_the_way(here, &asked).await?),
        asked,
        id: id.to_string(),
        outline,
        side,
        address: address.to_string(),
        to_type: totp.to_type().to_string(),
        has_one: means.has.second_step,
        takes_passkey: means.takes(Method::Passkey),
        wrong,
    })
}

pub async fn set_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = Asked::of(asked);
    match fresh(&app, &here, Own::SecondStep, &asked).await? {
        Ok(full) => show(&set_as(&app, &here, asked, &full, None).await?),
        Err(show_first) => Ok(show_first),
    }
}

#[derive(Deserialize)]
pub struct Confirmed {
    id: Uuid,
    #[serde(default)]
    code: String,
}

/// Recovery codes to write down, and what is kept of them.
fn codes() -> Result<(Vec<String>, Vec<[u8; 32]>), Problem> {
    let codes = (0..RecoveryCode::EACH_TIME).map(|_| RecoveryCode::new());
    let codes: Vec<_> = codes.collect::<Result<_, _>>().map_err(Problem::failed)?;
    let written = codes.iter().map(|code| code.to_write_down().to_string());
    Ok((
        written.collect(),
        codes.iter().map(RecoveryCode::hash).collect(),
    ))
}

pub async fn set<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, typed): Posted<Confirmed>,
) -> Result<Response, Problem> {
    let full = fresh_to_change(&app, &here).await?;
    let (person, now) = (full.person(), OffsetDateTime::now_utc());
    let kept = app.storage.begun_totp(&full).await;
    let kept = kept.map_err(Problem::stored::<S>)?;
    // Another page can have begun a new one, which is not what this one showed.
    let Some(kept) = kept.filter(|kept| kept.id == typed.id) else {
        let set = app.storage.totp(person).await;
        let set = set.map_err(Problem::stored::<S>)?;
        // The page that showed the codes was loaded again.
        if set.is_some_and(|set| set.id == typed.id) {
            let next = Said::SecondStepSet.then_on(&app, &here, &asked).await?;
            return were_shown(&app, &here, person, next.to).await;
        }
        return Err(Problem::from(&GONE));
    };
    let totp = app.open_totp(person, kept)?;
    let Some(half_minute) = totp.half_minute(&typed.code, now) else {
        let wrong = Wrong {
            title: "These digits are not the ones your app should show",
            detail: "Type the six digits that it shows now for this place. If they are right, check that the clock of your phone is.",
            reference: None,
        };
        let page = set_as(&app, &here, asked, &full, Some(wrong)).await?;
        return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
    };
    let (written, hashes) = codes()?;
    let confirm = MeansChange::ConfirmTotp {
        id: typed.id,
        half_minute,
        codes: hashes,
    };
    let version = change(&app, &full, &confirm).await?;
    let second = JustShown::new(Proven::SecondStep(SecondStep::Totp), version);
    let whole = here.step_up(&app, person, full.session(), second, now);
    let whole = whole.await?;
    let (_, cookie) = whole.ok_or(Problem::SignInAgain)?;
    let page = RecoveryCodesPage {
        frame: Frame::of(&here).on(app.on_the_way(&here, &asked).await?),
        codes: written,
        is_new_step: true,
        next: Said::SecondStepSet.then_on(&app, &here, &asked).await?.to,
    };
    let mut response = show(&page)?;
    let headers = response.headers_mut();
    headers.append(axum::http::header::SET_COOKIE, cookie);
    Ok(response)
}

/// Says that the codes were shown, to whoever loads the page again that showed them.
async fn were_shown<S: Storage>(
    app: &App<S>,
    here: &Here,
    person: PersonId,
    next: String,
) -> Result<Response, Problem> {
    let means = app.storage.own_means(person).await;
    let means = means.map_err(Problem::stored::<S>)?;
    let page = CodesWereShownPage {
        frame: Frame::of(here),
        replaces: in_form(means.codes_made_at),
        next,
    };
    show_as(StatusCode::CONFLICT, &page)
}

/// Which codes a form replaces: those that were made at this moment. Nothing, when there are none.
pub fn in_form(made_at: Option<OffsetDateTime>) -> String {
    let nanoseconds = made_at.map(OffsetDateTime::unix_timestamp_nanos);
    nanoseconds.map_or_else(String::new, |at| at.to_string())
}

#[derive(Deserialize)]
pub struct Replaces {
    #[serde(default)]
    replaces: String,
}

impl Replaces {
    fn read(&self) -> Option<OffsetDateTime> {
        let nanoseconds = self.replaces.parse().ok()?;
        OffsetDateTime::from_unix_timestamp_nanos(nanoseconds).ok()
    }
}

pub async fn new_codes<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, _, typed): Posted<Replaces>,
) -> Result<Response, Problem> {
    let full = fresh_to_change(&app, &here).await?;
    let next = here.link(Own::WaysIn.path());
    let (written, codes) = codes()?;
    let replaces = typed.read();
    let anew = MeansChange::NewRecoveryCodes { codes, replaces };
    let changed = app
        .storage
        .change_means(&full, &anew, OffsetDateTime::now_utc());
    match changed.await.map_err(Problem::stored::<S>)? {
        Changed::Done(_) => show(&RecoveryCodesPage {
            frame: Frame::of(&here),
            codes: written,
            is_new_step: false,
            next,
        }),
        Changed::DoneBefore => were_shown(&app, &here, full.person(), next).await,
        other => Err(not_changed(other)),
    }
}

pub async fn remove<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, _, Nothing {}): Posted<Nothing>,
) -> Result<Response, Problem> {
    let full = fresh_to_change(&app, &here).await?;
    change(&app, &full, &MeansChange::RemoveSecondStep).await?;
    Ok(Redirect::to(&Said::SecondStepRemoved.page(&here)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_the_whole_code_with_room_around_it() {
        let address = "otpauth://totp/Northwind%20Dental:robin%40example.com?secret=AAAA";
        let (outline, side) = picture(address).unwrap();
        let code = QrCode::encode_text(address, QrCodeEcc::Medium).unwrap();
        let dark = (0..code.size()).flat_map(|y| (0..code.size()).map(move |x| (x, y)));
        let dark = dark.filter(|(x, y)| code.get_module(*x, *y)).count();
        assert_eq!(outline.matches('M').count(), dark);
        assert_eq!(side, code.size() + 8);
        assert!(outline.starts_with("M4 4h1"));
    }

    #[test]
    fn codes_are_ten_and_what_is_kept_opens_with_them() {
        let (written, hashes) = codes().unwrap();
        assert_eq!((written.len(), hashes.len()), (10, 10));
        for (written, hash) in written.iter().zip(hashes) {
            assert_eq!(RecoveryCode::typed(written).unwrap().hash(), hash);
        }
    }
}
