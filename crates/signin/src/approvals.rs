//! What agents ask a person for: the page that lists it, the one that shows a change and takes the yes
//! or the no, and the way to sign in again for it (ticket 17).
//!
//! What a change is, in words, and making it are the API's: see [`Approves`]. Here is only who looks and
//! what they answered.

use askama::Template;
use axum::extract::State;
use axum::extract::rejection::FormRejection;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Extension, Form, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::{
    Acting, Actor, Approval, ApprovalFilter, ApprovalId, ApprovalState, Approves, CanAnswer, Event,
    Failure, LONGEST_REASON, MembershipId, Mention, Named, NotAllowed, NotDone, OrganizationId,
    Page, Permission, PictureOf, Role, RulesCompared, Session, Told, decide_inside, one_line,
};
use serde::Deserialize;
use time::{Duration, OffsetDateTime};

use crate::pages::{Frame, show};
use crate::problem::Problem;
use crate::sign_in::onward;
use crate::site::{Here, Part};
use crate::{App, Storage};

pub fn routes<S: Storage, A: Approves>(approver: A) -> Router<App<S>> {
    Router::new()
        .route("/approvals", get(list::<S, A>))
        .route(
            "/approvals/{organization}/{approval}",
            get(page::<S, A>).post(answer::<S, A>),
        )
        .route(
            "/approvals/{organization}/{approval}/sign-in",
            get(again::<S>),
        )
        .layer(Extension(approver))
}

const AT: &str = "/approvals";
/// The policy of every page, but that the page of one approval holds a picture in itself.
const POLICY: HeaderValue = HeaderValue::from_static(
    "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self' data:; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
);
/// How many of one organization are listed. No more than these wait at once.
const MOST: u16 = 100;

impl<S: Storage> App<S> {
    /// Sends someone to sign in, and from there back to one of these pages.
    pub async fn sign_in_first(&self, here: &Here, back: &str) -> Result<Response, Problem> {
        let id = self.comes_back(here, back, "{}".to_owned()).await?;
        Ok(Redirect::to(&here.link(&onward("/sign-in", id, None))).into_response())
    }

    /// The person in one of their organizations, when they may read there.
    pub async fn inside(
        &self,
        session: &Session,
        organization: OrganizationId,
    ) -> Result<Option<Acting>, Problem> {
        let now = OffsetDateTime::now_utc();
        let (person, session) = (session.person, session.id);
        let by = decide_inside(&self.storage, person, organization, session, now).await;
        let by = by.map_err(Problem::stored::<S>)?.ok();
        Ok(by.filter(|by| by.may(Permission::Read)))
    }

    pub async fn organizations(
        &self,
        session: &Session,
    ) -> Result<Vec<Mention<OrganizationId>>, Problem> {
        let own = self.storage.organizations_of(session).await;
        own.map_err(Problem::stored::<S>)
    }
}

/// The path of the page of one, under `at`. None for what is no address of one, whoever wrote it.
pub fn path_of(at: &str, (organization, approval): &(String, String)) -> Option<String> {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
    let whole = |part: &str| (1..=63).contains(&part.len()) && part.bytes().all(plain);
    (whole(organization) && whole(approval)).then(|| format!("{at}/{organization}/{approval}"))
}

/// For a yes, which takes a sign-in from the last minutes. It leads back to what was asked.
async fn again<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(names): Part<(String, String)>,
) -> Result<Response, Problem> {
    let to = path_of(AT, &names).ok_or(Problem::NotFound)?;
    app.sign_in_first(&here, &to).await
}

/// One that waits, in the list.
struct Waiting {
    organization: String,
    link: String,
    agent: String,
    title: String,
    since: String,
}

#[derive(Template)]
#[template(path = "approvals.html")]
struct ListPage {
    frame: Frame,
    waiting: Vec<Waiting>,
    /// Whether it says of each in which organization it is.
    several: bool,
    /// Whether the console has something for them.
    console: bool,
}

impl ListPage {
    fn title(&self) -> String {
        match self.waiting.len() {
            0 => "Nothing waits for you".to_owned(),
            1 => "One thing waits for a yes".to_owned(),
            count => format!("{count} things wait for a yes"),
        }
    }
}

async fn list<S: Storage, A: Approves>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(approver): Extension<A>,
) -> Result<Response, Problem> {
    let Some(session) = here.session(&app).await? else {
        return app.sign_in_first(&here, "/approvals").await;
    };
    let now = OffsetDateTime::now_utc();
    let mut waiting = Vec::new();
    let mut looked = 0;
    for organization in app.organizations(&session).await? {
        let Some(by) = app.inside(&session, organization.id).await? else {
            continue;
        };
        looked += 1;
        let all = Page {
            after: None,
            limit: MOST,
        };
        let filter = ApprovalFilter { waiting: true };
        let found = app.storage.approvals(&by, filter, all, now).await;
        let found = found.map_err(Problem::stored::<S>)?.items.into_iter();
        // One whose agent works for somebody who is disabled is listed as over.
        for approval in found.filter(|one| one.state == ApprovalState::Waits) {
            // What is about them is not theirs to answer, unless there is nobody else.
            if approval.can == CanAnswer::IsAboutThem {
                continue;
            }
            let told = approver.told(&by, &approval).await;
            waiting.push(Waiting {
                organization: organization.title.clone(),
                link: here.link(&format!("/approvals/{}/{}", organization.name, approval.id)),
                title: told.map_or_else(|not| not.detail, |told| told.title),
                since: ago(now - approval.created_at),
                agent: approval.agent.name,
            });
        }
    }
    show(&ListPage {
        frame: Frame::of(&here),
        waiting,
        several: looked > 1,
        console: looked > 0,
    })
}

#[derive(Template)]
#[template(path = "approval.html")]
struct ApprovalPage {
    frame: Frame,
    /// The address of the page itself.
    here: String,
    /// That of the organization in the console, which opens for whoever may read this.
    console: String,
    organization: String,
    approval: Approval,
    told: Told,
    /// Of a change of the sign-in rules that waits.
    compared: Option<RulesCompared>,
    /// Of a change of a picture that waits.
    pictured: Option<Pictured>,
    /// The picture that is asked for could not be drawn, so there is no yes.
    unshown: bool,
    can: CanAnswer,
    own: bool,
    /// It is about them, and still theirs to answer: nobody else can.
    about_them: bool,
    /// What became of the answer that was just given.
    trouble: Option<(String, String)>,
    /// The reason that was typed with a no that was not taken, so that it is not typed again.
    typed: String,
    /// Of one that waits and was refused before: who said no and when, and why in their words.
    no_before: Option<(String, Option<String>)>,
    now: OffsetDateTime,
}

impl ApprovalPage {
    fn question(&self) -> String {
        let agent = &self.approval.agent.name;
        let what = lower(&self.told.title);
        match self.approval.state {
            ApprovalState::Waits => format!("The agent \"{agent}\" asks to {what}"),
            _ => format!("The agent \"{agent}\" asked to {what}"),
        }
    }

    fn pieces(&self) -> Vec<Piece> {
        pieces(&self.question())
    }

    /// Whether the question is set smaller.
    fn long(&self) -> bool {
        self.question().chars().count() > LONG
    }

    fn yes(&self) -> String {
        format!("Yes, {}", lower(&self.told.title))
    }

    /// Who may answer it.
    fn whoever(&self) -> &'static str {
        if self.approval.asked.needs == Role::Owner {
            "An owner"
        } else {
            "An admin or an owner"
        }
    }

    /// Where the console shows this person.
    fn by_hand(&self, who: &Named<MembershipId>) -> String {
        let organization = self.here.rsplit('/').nth(1).unwrap_or_default();
        format!(
            "{}/console/{organization}?open=person.{}",
            self.frame.issuer, who.id
        )
    }

    fn asked(&self) -> String {
        ago(self.now - self.approval.created_at)
    }

    fn left(&self) -> String {
        long(self.approval.expires_at - self.now)
    }

    fn answered(&self) -> String {
        let at = self.approval.answered_at;
        at.map_or_else(String::new, |at| ago(self.now - at))
    }

    /// Who did what was asked for before anybody answered.
    fn done_by(&self) -> String {
        let Some(by) = &self.approval.done_by else {
            return "somebody".to_owned();
        };
        match (by.kind.as_str(), &by.name) {
            ("agent", Some(name)) => format!("the agent \"{name}\""),
            ("operator", _) => "whoever runs Hallkeep".to_owned(),
            (_, Some(name)) => format!("\"{name}\""),
            _ => "somebody".to_owned(),
        }
    }

    fn answered_by(&self) -> &str {
        let by = self.approval.answered_by.as_ref();
        by.map_or("Someone", |by| &by.name)
    }
}

/// From how many letters on a question is set smaller.
const LONG: usize = 60;

/// A part of a question as it is drawn.
#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Words(String),
    /// What stands before the @ of an address, and from it on: it is broken there or not at all, so
    /// that whoever answers reads it as one thing (R38).
    Address(String, String),
    /// A word with a hyphen, as the name of an agent often is. It is not broken there where it fits on a line.
    Whole(String),
}

fn pieces(text: &str) -> Vec<Piece> {
    let mut all = Vec::new();
    let mut words = String::new();
    for chunk in text.split_inclusive(' ') {
        let word = chunk.trim_end_matches(' ');
        let halves = word.split_once('@');
        let piece = match halves.filter(|(before, _)| !before.is_empty()) {
            Some((before, after)) => Piece::Address(before.to_owned(), format!("@{after}")),
            None if word.contains('-') => Piece::Whole(word.to_owned()),
            None => {
                words.push_str(chunk);
                continue;
            }
        };
        if !words.is_empty() {
            all.push(Piece::Words(std::mem::take(&mut words)));
        }
        all.push(piece);
        words.push_str(chunk.strip_prefix(word).unwrap_or_default());
    }
    if !words.is_empty() {
        all.push(Piece::Words(words));
    }
    all
}

/// A title in the middle of a sentence. All begin with a word of ours.
fn lower(title: &str) -> String {
    let mut letters = title.chars();
    let first = letters.next().map(|first| first.to_ascii_lowercase());
    first.into_iter().chain(letters).collect()
}

/// A time in words. Nobody has to know in which zone the server is.
pub fn long(time: Duration) -> String {
    let minutes = time.whole_minutes();
    // To the nearest one, or a day would be 23 hours as soon as it began.
    let hours = if minutes < 60 { 0 } else { (minutes + 30) / 60 };
    match (hours, minutes) {
        (_, ..1) => "less than a minute".to_owned(),
        (_, 1) => "1 minute".to_owned(),
        (0, minutes) => format!("{minutes} minutes"),
        (1, _) => "1 hour".to_owned(),
        (hours, _) if hours < 48 => format!("{hours} hours"),
        (hours, _) => format!("{} days", hours / 24),
    }
}

pub fn ago(time: Duration) -> String {
    if time < Duration::MINUTE {
        "just now".to_owned()
    } else {
        format!("{} ago", long(time))
    }
}

/// Who looks, and at what.
struct Seen {
    by: Acting,
    organization: Mention<OrganizationId>,
    approval: ApprovalId,
}

fn page_of(seen: &Seen) -> String {
    format!("/approvals/{}/{}", seen.organization.name, seen.approval)
}

impl<S: Storage> App<S> {
    /// Whoever looks, in the organization that is named. None when they have to sign in first. What is not theirs
    /// to see is not there.
    pub async fn in_organization(
        &self,
        here: &Here,
        organization: &str,
    ) -> Result<Option<(Acting, Mention<OrganizationId>)>, Problem> {
        let Some(session) = here.session(self).await? else {
            return Ok(None);
        };
        let own = self.organizations(&session).await?.into_iter();
        let organization = own
            .into_iter()
            .find(|own| own.name == organization || own.id.to_string() == organization)
            .ok_or(Problem::NotFound)?;
        let by = self.inside(&session, organization.id).await?;
        Ok(Some((by.ok_or(Problem::NotFound)?, organization)))
    }

    async fn seen(
        &self,
        here: &Here,
        (organization, approval): &(String, String),
    ) -> Result<Option<Seen>, Problem> {
        let Some((by, organization)) = self.in_organization(here, organization).await? else {
            return Ok(None);
        };
        Ok(Some(Seen {
            by,
            organization,
            approval: approval.parse().map_err(|_| Problem::NotFound)?,
        }))
    }

    async fn show_approval<A: Approves>(
        &self,
        here: &Here,
        approver: &A,
        seen: Seen,
        trouble: Option<(String, String)>,
        typed: String,
    ) -> Result<Response, Problem> {
        let now = OffsetDateTime::now_utc();
        let approval = self.storage.approval(&seen.by, seen.approval, now).await;
        let approval = approval.map_err(|error| stored_or_missing::<S>(error))?;
        let is_them = |who: &MembershipId| seen.by.actor() == Actor::Person(*who);
        let own = approval
            .on_word_of
            .as_ref()
            .is_some_and(|word| is_them(&word.id));
        let about_them = approval.asked.about().iter().any(is_them);
        let told = approver.told(&seen.by, &approval).await;
        let told = told.unwrap_or_else(|not| Told {
            title: "Change something".to_owned(),
            says: vec![not.detail],
            folds: Vec::new(),
            plan: Vec::new(),
            notes: vec![not.fix],
        });
        let compared = approver.compared(&seen.by, &approval).await;
        let mut pictured = pictured(&seen.by, &approval);
        if let Some(pictured) = &mut pictured {
            let png = approver.picture_asked(&seen.by, &approval).await;
            pictured.then =
                png.map(|png| format!("data:image/png;base64,{}", STANDARD.encode(png)));
        }
        // Nobody says yes to what they have not seen.
        let unshown = matches!(
            approval.can,
            CanAnswer::Yes | CanAnswer::SignInAgain | CanAnswer::SignInByOwnMeans
        ) && pictured.as_ref().is_some_and(|one| one.then.is_none());
        let no_before = approval.said_no_before.as_deref().map(|no| {
            let who = match &no.by {
                Some(by) if is_them(&by.id) => "You",
                Some(by) => &by.name,
                None => "Someone",
            };
            let more = if no.or_more { " or more" } else { "" };
            let often = match no.times {
                1 => String::new(),
                times => format!(" It was refused {times} times{more} this week."),
            };
            let said = format!(
                "{who} said no to the same request {}.{often}",
                ago(now - no.at)
            );
            (said, no.reason.clone())
        });
        let path = page_of(&seen);
        let mut page = show(&ApprovalPage {
            frame: Frame::of(here),
            here: here.link(&path),
            console: here.link(&format!("/console/{}", seen.organization.name)),
            organization: seen.organization.title,
            can: approval.can,
            approval,
            told,
            compared,
            pictured,
            unshown,
            own,
            about_them,
            trouble,
            typed,
            no_before,
            now,
        })?;
        let headers = page.headers_mut();
        headers.insert(header::CONTENT_SECURITY_POLICY, POLICY);
        Ok(page)
    }
}

/// The picture that is there now beside the one that would be.
struct Pictured {
    /// It is the one for dark screens.
    dark: bool,
    /// Where the one that is there is given out, when there is one.
    now: Option<String>,
    /// The one that is asked for, held by the page itself, so that a yes is offered only where it is.
    /// None when it could not be drawn.
    then: Option<String>,
}

/// None for all but a change that would set a picture, while it waits.
fn pictured(by: &Acting, approval: &Approval) -> Option<Pictured> {
    if approval.state != ApprovalState::Waits {
        return None;
    }
    let changes = approval.asked.events.iter().find_map(|event| match event {
        Event::LookChanged { changes, .. } => Some(changes),
        _ => None,
    })?;
    let one = changes
        .iter()
        .find(|one| one.field.starts_with("picture") && !one.to.is_empty())?;
    let now = (!one.from.is_empty()).then(|| {
        let now = PictureOf {
            organization: by.organization(),
            hash: one.from.clone(),
            width: 0,
            height: 0,
        };
        now.address()
    });
    Some(Pictured {
        dark: one.field == "picture_dark",
        now,
        then: None,
    })
}

pub fn failed(error: Failure) -> Problem {
    Problem::failed(format!("{error:?}"))
}

/// What is not there is not there for them, and all else is as it always is.
pub fn stored_or_missing<S: Storage>(error: S::Error) -> Problem {
    if S::outage(&error).is_some() {
        return Problem::stored::<S>(error);
    }
    match error.into() {
        Failure::NotFound(_) | Failure::NotAllowed(_) => Problem::NotFound,
        other => failed(other),
    }
}

async fn page<S: Storage, A: Approves>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(approver): Extension<A>,
    Part(names): Part<(String, String)>,
) -> Result<Response, Problem> {
    let Some(seen) = app.seen(&here, &names).await? else {
        let to = path_of(AT, &names).ok_or(Problem::NotFound)?;
        return app.sign_in_first(&here, &to).await;
    };
    app.show_approval(&here, &approver, seen, None, String::new())
        .await
}

#[derive(Deserialize)]
struct Answered {
    form: String,
    /// The hash of what they were shown.
    #[serde(default)]
    seen: String,
    answer: Answer,
    /// Why they say no, which is never asked for.
    #[serde(default)]
    reason: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Answer {
    Yes,
    No,
}

/// What is said of a reason that cannot be kept, and what to do. Nothing was answered then.
const UNFIT_REASON: (&str, &str) = (
    "Nothing was answered yet: your reason is longer than 500 characters, or has a mark that turns the direction of writing, a character that not every device can show, or a letter with more marks over or under it than any writing has.",
    "Change it, or empty it, and say no again.",
);

async fn answer<S: Storage, A: Approves>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(approver): Extension<A>,
    Part(names): Part<(String, String)>,
    sent: Result<Form<Answered>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let seen = app.seen(&here, &names).await?;
    let seen = seen.ok_or(Problem::PageOver)?;
    let done = match sent.answer {
        Answer::Yes => approver.allow(&seen.by, seen.approval, sent.seen).await,
        Answer::No => {
            let typed = sent.reason.trim();
            let reason = one_line(typed, LONGEST_REASON).ok();
            if reason.is_none() && !typed.is_empty() {
                let trouble = Some((UNFIT_REASON.0.to_owned(), UNFIT_REASON.1.to_owned()));
                return app
                    .show_approval(&here, &approver, seen, trouble, sent.reason)
                    .await;
            }
            let now = OffsetDateTime::now_utc();
            let refused = app
                .storage
                .refuse(&seen.by, seen.approval, reason.as_deref(), now)
                .await;
            match refused.map_err(Into::into) {
                Ok(_) => Ok(()),
                Err(Failure::NotFound(_)) => return Err(Problem::NotFound),
                // The page says who may, or what became of it. What they wrote is nowhere else, so it is given back.
                Err(Failure::Approval(_) | Failure::NotAllowed(NotAllowed::Permission)) => {
                    let Some(reason) = reason else {
                        return Ok(Redirect::to(&here.link(&page_of(&seen))).into_response());
                    };
                    let trouble = Some((
                        "Your no was not taken, and what you wrote was not kept.".to_owned(),
                        format!("You wrote: {reason}"),
                    ));
                    return app
                        .show_approval(&here, &approver, seen, trouble, reason)
                        .await;
                }
                Err(error) => return Err(failed(error)),
            }
        }
    };
    match done {
        // So that loading the page again sends nothing again (refusal R8).
        Ok(()) => Ok(Redirect::to(&here.link(&page_of(&seen))).into_response()),
        Err(NotDone { detail, fix, .. }) => {
            let trouble = Some((detail, fix));
            app.show_approval(&here, &approver, seen, trouble, String::new())
                .await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn someone_comes_back_only_to_a_page_of_ours() {
        let path = |organization: &str, approval: &str| {
            path_of(AT, &(organization.to_owned(), approval.to_owned()))
        };
        let id = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";
        assert_eq!(
            path("northwind", id),
            Some(format!("/approvals/northwind/{id}"))
        );
        for bad in [
            "",
            "..",
            "/evil.example.com",
            "a?b",
            "a#b",
            "a\r\nb",
            "a%2f",
            "a\\b",
        ] {
            assert_eq!(path("northwind", bad), None, "{bad}");
            assert_eq!(path(bad, id), None, "{bad}");
        }
    }

    #[test]
    fn an_address_in_a_question_is_one_thing_on_each_side_of_its_at() {
        let words = |text: &str| Piece::Words(text.to_owned());
        assert_eq!(
            pieces("make \"Ana\" (\"ana@example.com\") an admin"),
            [
                words("make \"Ana\" "),
                Piece::Address("(\"ana".to_owned(), "@example.com\")".to_owned()),
                words(" an admin"),
            ]
        );
        assert_eq!(pieces("open @here"), [words("open @here")]);
        let whole = Piece::Whole("\"ops-agent\"".to_owned());
        assert_eq!(
            pieces("the \"ops-agent\" asks"),
            [words("the "), whole, words(" asks")]
        );
    }

    #[test]
    fn a_time_is_said_in_words() {
        for (seconds, said) in [
            (59, "less than a minute"),
            (60, "1 minute"),
            (3599, "59 minutes"),
            (3600, "1 hour"),
            (5399, "1 hour"),
            (86_000, "24 hours"),
            (172_800, "2 days"),
        ] {
            assert_eq!(long(Duration::seconds(seconds)), said);
        }
        assert_eq!(ago(Duration::seconds(-3)), "just now");
        assert_eq!(ago(Duration::minutes(5)), "5 minutes ago");
    }
}
