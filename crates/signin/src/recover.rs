//! Getting back in: asking for a link, and what someone does with one. The link goes to the person's own
//! address, or was made at the machine itself. Opening it does not use it up; the new way in does.
//!
//! A link shows one thing, that they read that mailbox. Where that is not enough the page says what is
//! missing, and nothing is set up before it is there (`hallkeep_core::recovery_needs`).

use axum::Extension;
use axum::extract::Query;
use axum::extract::State;
use axum::extract::rejection::QueryRejection;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{
    JustShown, Mail, MeansVersion, NewJob, NewMeans, OwnKey, RecoverWith, Recovering, SignedInBy,
    Try, Whose, could_be_a_link, greeting,
};
use hallkeep_keys::{TokenHash, TokenKind, letter, recovery_asked};
use serde::Deserialize;
use time::OffsetDateTime;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::hashing::Sets;
use crate::means::{New, check, new_password, wrong_code};
use crate::pages::{
    AskRecoveryPage, Frame, KeysShown, RecoverPage, RecoverPasswordPage, RecoveryAskedPage, Wrong,
    said_of, show, show_as,
};
use crate::problem::{Problem, Told, WrongField};
use crate::setup::typed_address;
use crate::sign_in::{Asked, with_cookie};
use crate::site::{Here, Part};
use crate::steps::{Answer, Posted, Sent, Step, go};
use crate::{App, Storage};

const OVER: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "link_over",
    title: "This link does not work any more",
    detail: "A link works once and for an hour. Ask for a new one from the sign-in page, under \"I cannot get in\". Whoever runs Hallkeep can also make one for an owner with the command \"hallkeep recover-owner\".",
};

const MORE_NEEDED: Told = Told {
    status: StatusCode::FORBIDDEN,
    code: "recovery_needs_more",
    title: "This link alone is not enough",
    detail: "Nothing was changed. Open the link again: the page says what else to show.",
};

/// Someone who asks for a link, by the address they typed.
#[derive(Deserialize)]
pub struct Address {
    #[serde(default)]
    address: String,
}

pub async fn ask<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
    after: Result<Query<After>, QueryRejection>,
) -> Result<Response, Problem> {
    let after = after.ok().and_then(|Query(after)| after.after);
    // What was typed with a password that did not work, in this browser.
    let typed = (after.as_deref() == Some("password")).then(|| here.typed_by(&here.browser()));
    show(&AskRecoveryPage {
        frame: Frame::of(&here),
        asked: Asked::of(asked),
        address: typed.flatten().unwrap_or_default(),
        sends_mail: app.sends_mail,
        wrong: None,
    })
}

/// The answer is the same for every address. Whether anybody has it is seen when the letter is written.
/// Where someone came from, when that says something.
#[derive(Deserialize)]
pub struct After {
    after: Option<String>,
}

pub async fn asked<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, typed): Posted<Address>,
) -> Result<Response, Problem> {
    let address = typed_address(&typed.address);
    let (true, Ok(address)) = (app.sends_mail, &address) else {
        let page = AskRecoveryPage {
            frame: Frame::of(&here),
            asked,
            address: typed.address.trim().to_owned(),
            sends_mail: app.sends_mail,
            wrong: address.err(),
        };
        return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
    };
    let attempt = here.attempt(Try::RecoveryAsked, Some(address.as_bytes()));
    app.may_try(attempt).await?;
    let job = recovery_asked(&app.ring, address).map_err(Problem::failed)?;
    let queued = app.storage.ask_recovery(&job, here.from).await;
    queued.map_err(Problem::stored::<S>)?;
    Ok(Redirect::to(&here.link("/recover/asked")).into_response())
}

pub async fn sent<S: Storage>(
    State(_): State<App<S>>,
    Extension(here): Extension<Here>,
) -> Result<Response, Problem> {
    show(&RecoveryAskedPage {
        frame: Frame::of(&here),
    })
}

/// The hash of a link that still works, and whom it is for.
async fn working<S: Storage>(
    app: &App<S>,
    here: &Here,
    link: &str,
) -> Result<([u8; 32], Recovering), Problem> {
    let over = || Problem::from(&OVER);
    let hash = TokenHash::of_presented(TokenKind::Recovery, link).map_err(|_| over())?;
    let hash = *hash.as_bytes();
    let attempt = here.attempt(Try::Link, Some(&hash));
    app.may_try(attempt).await?;
    let now = OffsetDateTime::now_utc();
    let found = app.storage.recovering(hash, here.browser(), now).await;
    let found = found.map_err(Problem::stored::<S>)?.ok_or_else(over)?;
    app.storage.it_worked(attempt).await;
    Ok((hash, found))
}

/// The same once nothing is missing any more.
async fn enough<S: Storage>(
    app: &App<S>,
    here: &Here,
    link: &str,
) -> Result<([u8; 32], Recovering), Problem> {
    let (hash, found) = working(app, here, link).await?;
    if found.needs.is_some() {
        return Err(Problem::from(&MORE_NEEDED));
    }
    Ok((hash, found))
}

/// What their keys are, for whoever has shown enough. A link that is short of something says nothing of
/// them.
async fn keys_of<S: Storage>(app: &App<S>, found: &Recovering) -> Result<Vec<OwnKey>, Problem> {
    if found.needs.is_some() {
        return Ok(Vec::new());
    }
    let keys = app
        .storage
        .own_keys(found.person, OffsetDateTime::now_utc());
    keys.await.map_err(Problem::stored::<S>)
}

fn page_of(
    here: &Here,
    link: String,
    found: Recovering,
    keys: &[OwnKey],
    wrong: Option<Wrong>,
) -> RecoverPage {
    RecoverPage {
        frame: Frame::of(here),
        link,
        is_new: found.has_nothing_before(),
        name: found.name,
        needs: found.needs,
        keys: KeysShown::of(keys),
        old: None,
        takes_password: found.takes_password && found.address.is_some(),
        opens: found.opens,
        accounts: found.accounts.iter().map(said_of).collect(),
        wrong,
    }
}

pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(link): Part<String>,
) -> Result<Response, Problem> {
    let (_, found) = working(&app, &here, &link).await?;
    let keys = keys_of(&app, &found).await?;
    show(&page_of(&here, link, found, &keys, None))
}

#[derive(Deserialize)]
pub struct Code {
    #[serde(default)]
    code: String,
}

/// The second step on the page of a link. It counts for this link, in this browser.
pub async fn second_step<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Posted(here, _, typed): Posted<Code>,
) -> Result<Response, Problem> {
    let (hash, found) = working(&app, &here, &link).await?;
    let person = found.person;
    let to = here.link(&format!("/recover/{link}"));
    if found.needs.is_none() {
        return Ok(Redirect::to(&to).into_response());
    }
    let step = match check(&app, &here, person, &typed.code).await? {
        Ok(step) => step,
        Err(reference) => {
            let page = page_of(&here, link, found, &[], Some(wrong_code(reference)));
            return show_as(StatusCode::FORBIDDEN, &page);
        }
    };
    let now = OffsetDateTime::now_utc();
    let storage = &app.storage;
    let shown = storage.shown_in_recovery(hash, here.browser(), person, step.what, now);
    if !shown.await.map_err(Problem::stored::<S>)? {
        return Err(Problem::from(&OVER));
    }
    Ok(Redirect::to(&to).into_response())
}

/// Whether what they had goes on working. It is asked and never assumed.
#[derive(Deserialize)]
pub struct Choice {
    #[serde(default)]
    old: Option<String>,
}

/// Why it is not known what becomes of what they had.
#[derive(Clone, Copy)]
enum NotChosen {
    /// The page asked, and got no answer.
    Skipped,
    /// The page did not ask, because there was nothing, and there is something by now.
    NotAsked,
}

impl NotChosen {
    /// To stand below the question.
    fn says(self) -> &'static str {
        match self {
            Self::Skipped => "Choose one of the two.",
            Self::NotAsked => {
                "Somebody may have signed in as you since this page was opened. Choose one of the two."
            }
        }
    }
}

/// The same for a page that cannot show the question itself.
const ASKS_NOW: Told = Told {
    status: StatusCode::CONFLICT,
    code: "recovery_asks_now",
    title: "There is a question to answer first",
    detail: "Somebody may have signed in as you since this page was opened. Nothing was changed. Open the link again: it asks what should happen with how you signed in before.",
};

impl Choice {
    fn keeps_old(&self) -> Option<bool> {
        match self.old.as_deref() {
            Some("keep") => Some(true),
            Some("remove") => Some(false),
            _ => None,
        }
    }

    /// The same of whom it is for. It is None where nothing was there before, so that nothing was asked.
    fn of(&self, found: &Recovering) -> Result<Option<bool>, NotChosen> {
        match self.keeps_old() {
            None if found.has_nothing_before() => Ok(None),
            // What the page sends that does not ask.
            None if self.old.as_deref() == Some("nothing") => Err(NotChosen::NotAsked),
            None => Err(NotChosen::Skipped),
            chosen => Ok(chosen),
        }
    }
}

pub async fn page_again<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Posted(here, _, choice): Posted<Choice>,
) -> Result<Response, Problem> {
    let (_, found) = working(&app, &here, &link).await?;
    let keys = keys_of(&app, &found).await?;
    show(&RecoverPage {
        frame: Frame::without_script(&here),
        old: choice.keeps_old(),
        ..page_of(&here, link, found, &keys, None)
    })
}

pub async fn start<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Sent(here, choice): Sent<Choice>,
) -> Result<Response, Problem> {
    let (link, found) = enough(&app, &here, &link).await?;
    let keeps_old = choice.of(&found).map_err(|why| match why {
        NotChosen::NotAsked => Problem::from(&ASKS_NOW),
        NotChosen::Skipped => Problem::Fields(vec![WrongField {
            name: "old",
            message: why.says().into(),
        }]),
    })?;
    let person = found.person;
    let have = app.storage.passkey_ids(person, &here.site.domain);
    let have = have.await.map_err(Problem::stored::<S>)?;
    // A device that had one can make another in its place only when the old one is to go.
    let have = if keeps_old == Some(false) {
        Vec::new()
    } else {
        have
    };
    let (options, state) = here.site.passkeys.ask_new(person, &found.name, have)?;
    let step = Step::Recover {
        state,
        link,
        person: person.as_uuid(),
        keeps_old,
    };
    app.ask(&here, &step, options).await
}

impl<S: Storage> App<S> {
    /// The letter that says that someone came back, to their own address.
    fn came_back(
        &self,
        here: &Here,
        found: &Recovering,
        keys: &[OwnKey],
        with_password: bool,
        keeps_old: bool,
    ) -> Result<Option<NewJob>, Problem> {
        let Some(address) = found.address.as_ref().filter(|_| self.sends_mail) else {
            return Ok(None);
        };
        let lost_password = found.replaces_password(with_password);
        let old = match (lost_password, found.loses_step(with_password, keeps_old)) {
            _ if !keeps_old => {
                "What you signed in with before does not work any more, and you are signed out of Hallkeep everywhere else. An app you opened there may keep you signed in until you sign out in it too."
            }
            (true, true) => {
                "The password and the second step you had before do not work any more, and you are signed out of Hallkeep everywhere else. An app you opened there may keep you signed in until you sign out in it too. Your passkeys go on working, if you have any."
            }
            (true, false) => {
                "The password you had before does not work any more, and you are signed out of Hallkeep everywhere else. An app you opened there may keep you signed in until you sign out in it too. Whatever else you signed in with goes on working."
            }
            (false, true) => {
                "The second step you had before does not work any more, and you are signed out of Hallkeep everywhere else. An app you opened there may keep you signed in until you sign out in it too. Whatever else you signed in with goes on working."
            }
            (false, false) => "What you signed in with before goes on working.",
        };
        let keys = if keeps_old || keys.is_empty() {
            ""
        } else {
            " The keys for agents that were made in your name have stopped working too."
        };
        let title = &here.site.title;
        let title = Some(title.as_str()).filter(|title| !could_be_a_link(title));
        let title = title.unwrap_or("Hallkeep");
        let hello = greeting(&found.name);
        let (subject, what) = if found.has_nothing_before() {
            let what = format!(
                "Someone has just used the link that was sent to you, and set up a way to sign in as you at {title}."
            );
            ("You can sign in now", what)
        } else {
            let what = format!(
                "Someone has just got back in as you with a recovery link, and set up a new way to sign in at {title}. {old}{keys}"
            );
            ("You are back in", what)
        };
        let mail = Mail {
            to: address.clone(),
            subject: subject.to_owned(),
            text: format!(
                "{hello}\n\n{what}\n\nIf that was you, there is nothing to do. If it was not, tell an admin of your organization now: they can keep whoever it is out."
            ),
            code: None,
            link: None,
            good_until: None,
            look: None,
        };
        let job = letter(&self.ring, Whose::Person(found.person), None, &mail);
        job.map(Some).map_err(Problem::failed)
    }

    /// Gives what it left, for the session that begins with it: read any later, what they set up here can
    /// have been taken away again. None when nothing was asked and there is something by now.
    async fn recover(
        &self,
        here: &Here,
        link: [u8; 32],
        found: &Recovering,
        means: NewMeans,
        keeps_old: Option<bool>,
    ) -> Result<Option<MeansVersion>, Problem> {
        let keys = keys_of(self, found).await?;
        let (with_password, keeps) = (means.is_password(), keeps_old != Some(false));
        let recovery = RecoverWith {
            link,
            browser: here.browser(),
            person: found.person,
            letter: self.came_back(here, found, &keys, with_password, keeps)?,
            means,
            keeps_old,
        };
        let now = OffsetDateTime::now_utc();
        let done = self.storage.recover(&recovery, now).await;
        let done = done.map_err(Problem::stored::<S>)?;
        if done.is_none() {
            let still = self.storage.recovering(link, here.browser(), now).await;
            let still = still.map_err(Problem::stored::<S>)?;
            let asks = |found: Recovering| found.needs.is_none() && !found.has_nothing_before();
            if keeps_old.is_some() || !still.is_some_and(asks) {
                return Err(Problem::from(&OVER));
            }
        }
        Ok(done)
    }
}

pub async fn finish<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Sent(here, answer): Sent<Answer<RegisterPublicKeyCredential>>,
) -> Result<Response, Problem> {
    let (used, found) = enough(&app, &here, &link).await?;
    let step = app.step(&here, answer.step).await?;
    let Step::Recover {
        state,
        link,
        person,
        keeps_old,
    } = step
    else {
        return Err(Problem::StepOver);
    };
    if used != link || found.person.as_uuid() != person {
        return Err(Problem::StepOver);
    }
    let name = "Passkey made in recovery".to_owned();
    let passkeys = &here.site.passkeys;
    let passkey = app
        .new_passkeys
        .read(passkeys, &answer.credential, &state, name);
    let passkey = passkey.await?;
    let id = passkey.credential_id.clone();
    let means = NewMeans::Passkey(passkey);
    let version = app.recover(&here, link, &found, means, keeps_old).await?;
    let version = version.ok_or(Problem::from(&ASKS_NOW))?;
    let by = JustShown::with(SignedInBy::Passkey, version, &id);
    let session = here.start_session(&app, found.person, by);
    Ok(go(&here.link("/"), session.await?.ok()))
}

fn password_page_of(
    here: &Here,
    link: String,
    found: &Recovering,
    keys: &[OwnKey],
    old: Option<bool>,
    wrong: Option<&'static str>,
    wrong_old: Option<&'static str>,
) -> RecoverPasswordPage {
    RecoverPasswordPage {
        frame: Frame::of(here),
        link,
        address: found.address.clone().unwrap_or_default(),
        loses_step: found.loses_step(true, true),
        had_password: found.replaces_password(true),
        is_new: found.has_nothing_before(),
        keys: KeysShown::of(keys),
        accounts: found.accounts.iter().map(said_of).collect(),
        old,
        wrong,
        wrong_old,
    }
}

pub async fn password_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(link): Part<String>,
) -> Result<Response, Problem> {
    let (_, found) = enough(&app, &here, &link).await?;
    let keys = keys_of(&app, &found).await?;
    let page = password_page_of(&here, link, &found, &keys, None, None, None);
    show(&page)
}

#[derive(Deserialize)]
pub struct WithPassword {
    #[serde(flatten)]
    choice: Choice,
    #[serde(default)]
    password: String,
}

pub async fn password<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Posted(here, _, typed): Posted<WithPassword>,
) -> Result<Response, Problem> {
    let (hash, found) = enough(&app, &here, &link).await?;
    // Without an address there is nothing to type it with.
    let Some(address) = found.address.clone() else {
        return Err(Problem::from(&MORE_NEEDED));
    };
    let chosen = typed.choice.of(&found);
    let old = chosen.ok().flatten();
    let keys = keys_of(&app, &found).await?;
    let again = |wrong, wrong_old| {
        let link = link.clone();
        let page = password_page_of(&here, link, &found, &keys, old, wrong, wrong_old);
        show_as(StatusCode::UNPROCESSABLE_ENTITY, &page)
    };
    let keeps_old = match chosen {
        Ok(keeps_old) => keeps_old,
        Err(why) => return again(None, Some(why.says())),
    };
    let about = [found.name.as_str(), address.as_str()];
    let sets = Sets::Person(found.person);
    let new = match new_password(&app, &here, sets, typed.password, &about).await? {
        New::Kept(new) => new,
        New::Unfit(message) => return again(Some(message), None),
    };
    let means = NewMeans::Password(new);
    let version = app.recover(&here, hash, &found, means, keeps_old).await?;
    let Some(version) = version else {
        let (_, found) = enough(&app, &here, &link).await?;
        let keys = keys_of(&app, &found).await?;
        let wrong = Some(NotChosen::NotAsked.says());
        let page = password_page_of(&here, link, &found, &keys, None, None, wrong);
        return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
    };
    let (person, by) = (found.person, SignedInBy::Password);
    let now = OffsetDateTime::now_utc();
    // What they showed on the page of the link was their second step.
    let by = JustShown::new(by, version);
    let shown = here.shown(&app, person, by, found.shown, now);
    let to = here.link("/");
    Ok(match shown.await? {
        Ok(cookie) => with_cookie(&to, cookie),
        Err(_) => Redirect::to(&to).into_response(),
    })
}
