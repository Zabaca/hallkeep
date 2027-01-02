//! Accepting an invitation. Whoever opens the link is told where it leads and whom it was meant for,
//! and nothing happens before they press a button: somebody new makes a passkey, and someone who signs
//! in here already joins as who they are.
//!
//! In between they may have to sign in. The link's hash waits in a pending request then, whose id
//! stands in the addresses below in the place of the link.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use askama::Template;
use askama::filters::HtmlSafeOutput;
use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Form, Router};
use hallkeep_core::{
    Accepted, FullySignedIn, Invited, InvitedAs, JustShown, Keeps, MeansVersion, Method, NameParts,
    NewMeans, NewPasskey, NewPerson, NoTitle, OfLink, Opens, OutsideButton, OutsideLoginId,
    PersonId, RequestId, Session, SignedInBy, ToJoin, Try, WhoseLogins, title,
};
use hallkeep_keys::{TokenHash, TokenKind};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::coming::WayOut;
use crate::hashing::Sets;
use crate::means::{New, NotFresh, fresh_to_change, new_password, who_is_fresh};
use crate::pages::{Frame, Way, listed, said_of, show, show_as};
use crate::problem::{Problem, Told, WrongField};
use crate::setup::typed_title;
use crate::sign_in::{Asked, onward, with_cookie};
use crate::site::{Here, Part};
use crate::steps::{Answer, Posted, Sent, Step, go};
use crate::when::{When, day, moment};
use crate::{App, Storage};

/// Where someone comes back to who had to sign in first.
pub const BACK: &str = "/invitation";
const SIGN_IN: &str = "/sign-in";

/// The same whether a link was used, ended or never was one.
pub const OVER: Problem = told(&Told {
    status: StatusCode::NOT_FOUND,
    code: "invitation_over",
    title: "This invitation does not work any more",
    detail: "An invitation works once and for a week, and only the newest one counts. If you have joined already, just sign in. If not, ask an admin there to send it again.",
});

/// For whoever has the link that an agent was handed, before anybody said yes (refusal R45). It names
/// nobody, and only the link itself gets this answer.
const NOT_YET: Problem = told(&Told {
    status: StatusCode::NOT_FOUND,
    code: "invitation_not_ready",
    title: "This invitation is not ready yet",
    detail: "Somebody has to say yes to it first. Ask whoever sent it to you, and try the same link later.",
});

const MEMBER_ALREADY: Problem = told(&Told {
    status: StatusCode::CONFLICT,
    code: "member_already",
    title: "You belong there already",
    detail: "Nothing was changed, and the invitation still works. If it was meant for somebody else, they open it in a browser of their own.",
});

const IS_KNOWN: Problem = told(&Told {
    status: StatusCode::CONFLICT,
    code: "signs_in_already",
    title: "Somebody signs in with this address already",
    detail: "Nothing was changed, and the invitation still works. Load the page again and sign in, then join as who you are.",
});

const NO_PASSWORD: Problem = told(&Told {
    status: StatusCode::CONFLICT,
    code: "password_not_taken",
    title: "You cannot join with a password here",
    detail: "Nothing was done, and the invitation still works. Open its link again and make a passkey: your fingerprint, face or screen lock is then all it takes.",
});

const UNSEEN: Problem = told(&Told {
    status: StatusCode::CONFLICT,
    code: "own_means_unseen",
    title: "Something new gets in as you",
    detail: "It was made while this page was open. You have not joined, and nothing was changed. The invitation still works: load its page again and look at what is new.",
});

const SOMEONE_ELSE: Problem = told(&Told {
    status: StatusCode::CONFLICT,
    code: "signed_in_as_someone_else",
    title: "Who is signed in here has changed",
    detail: "Nothing was done. Load the page again and look at who would join.",
});

const fn told(told: &'static Told) -> Problem {
    Problem::Told {
        told,
        reference: None,
    }
}

pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
        .route("/invitation", get(back::<S>))
        .route("/invitation/{link}", get(page::<S>).post(page_again::<S>))
        .route("/invitation/{link}/sign-in", post(sign_in::<S>))
        .route("/invitation/{link}/by/{login}", get(by_login::<S>))
        .route("/invitation/{link}/join", post(join::<S>))
        .route(
            "/invitation/{link}/password",
            get(password_page::<S>).post(password::<S>),
        )
        .route("/invitation/{link}/start", post(start::<S>))
        .route("/invitation/{link}/finish", post(finish::<S>))
}

/// How many of the apps that an invitation opens are named.
const APPS_NAMED: usize = 5;

/// The apps that the groups of an invitation open, as they stand in a sentence. None where there are none.
pub fn opens(invited: &Invited) -> Option<String> {
    let all = &invited.opens;
    let mut named: Vec<Cow<'_, str>> = all.iter().take(APPS_NAMED).map(Into::into).collect();
    if let more @ 1.. = all.len().saturating_sub(APPS_NAMED) {
        named.push(format!("{more} more").into());
    }
    (!named.is_empty()).then(|| listed(&named))
}

/// For somebody without a session here.
#[derive(Template)]
#[template(path = "invitation.html")]
struct InvitationPage {
    frame: Frame,
    link: String,
    invited: Invited,
    sends_mail: bool,
    /// They said that they are not who had the address before.
    is_new: bool,
    /// As they typed it, or as whoever invited them did.
    name: String,
    typed: Typed,
    /// The outside logins that somebody new can join by.
    outside: Vec<WayOut>,
}

impl InvitationPage {
    fn was_somebody(&self) -> bool {
        !self.invited.is_known && (self.invited.was_here || self.invited.has_left)
    }

    /// Whether they are asked first which of the two they are.
    fn asks_who(&self) -> bool {
        self.invited.is_known || (self.was_somebody() && !self.is_new)
    }

    fn until(&self) -> When {
        moment(&self.invited.expires_at)
    }
}

/// For somebody new who joins with a password.
#[derive(Template)]
#[template(path = "join_password.html")]
struct JoinPasswordPage {
    frame: Frame,
    link: String,
    invited: Invited,
    name: String,
    address: String,
    wrong_name: Option<&'static str>,
    typed: Typed,
    /// What is wrong with the password.
    wrong: Option<&'static str>,
}

/// For someone who is signed in.
#[derive(Template)]
#[template(path = "join.html")]
struct JoinPage {
    frame: Frame,
    link: String,
    invited: Invited,
    /// Who would join.
    name: String,
    typed: Typed,
    /// Goes back with the button, which is good for this session alone.
    session: String,
    /// They signed in too long ago to join without doing so again.
    signs_in_first: bool,
    theirs: Theirs,
    /// Something of it is new since they were asked.
    is_new: bool,
}

impl JoinPage {
    fn until(&self) -> When {
        moment(&self.invited.expires_at)
    }
}

/// What somebody who is signed in is asked about before they join, and what joining does to them.
#[derive(Default)]
pub struct Theirs {
    pub makes_passkey: bool,
    /// Whoever reads the mail that comes to the address that they join with can get in there as them.
    pub code_is_enough: bool,
    /// The passkey that they just used is not among those that they are asked about.
    pub keeps_passkey: bool,
    /// They are signed in on another device, where joining signs them out.
    pub is_elsewhere: bool,
    /// What they are asked about.
    pub asks: Vec<Row>,
}

impl Theirs {
    /// With a tick at what they have said is theirs, `keeps`.
    pub fn of(joins: &ToJoin, keeps: &Keeps) -> Self {
        let row = |one: &Opens| Row {
            is_ticked: keeps.mine.contains(&one.key()),
            ..Row::of(one)
        };
        let is_passkey = |one: &Opens| matches!(one, Opens::Passkey(_));
        Self {
            // Whoever is asked about something is told on the next page, once it is known what is left.
            makes_passkey: joins.opens.is_empty() && joins.needs_passkey(&Keeps::default()),
            code_is_enough: joins.code_is_enough(),
            keeps_passkey: joins.opens.iter().any(is_passkey) && joins.used_passkey,
            is_elsewhere: joins.signed_in_elsewhere,
            asks: joins.opens.iter().map(row).collect(),
        }
    }
}

/// What somebody joins, and by which page.
pub struct Joins {
    /// The path of the page. Its steps are below it.
    pub at: String,
    /// The organization's title.
    pub to: String,
    pub way: Way,
    /// What the page's address holds, to go back with the button.
    pub fields: Vec<(&'static str, String)>,
}

/// What stops working, before it does.
#[derive(Template)]
#[template(path = "join_stops.html")]
pub struct StopsPage {
    frame: Frame,
    joins: Joins,
    session: String,
    /// What they were asked about and what they ticked, to go back with the button.
    fields: Vec<String>,
    /// The same of the two names that they typed.
    typed: Typed,
    stops: Vec<Row>,
    makes_passkey: bool,
    /// An address is among them, and no code can show it again.
    loses_for_good: bool,
}

/// The fields of the first and the last name, which may be left empty: as they were typed, with what is
/// wrong beside each. Nothing is ever put into them from the name.
#[derive(Clone, Default)]
pub struct Typed {
    pub given: String,
    pub family: String,
    pub wrong_given: Option<&'static str>,
    pub wrong_family: Option<&'static str>,
}

impl Typed {
    /// What the two say, or the same fields with what is wrong.
    pub fn read(given: &str, family: &str) -> (Self, Option<NameParts>) {
        // What cannot be seen is nothing.
        let part = |typed: &str| match title(typed) {
            Err(NoTitle::Nothing) => Ok(None),
            _ => typed_title(typed).map(Some),
        };
        let (given_name, family_name) = (part(given), part(family));
        let typed = Self {
            given: given.trim().to_owned(),
            family: family.trim().to_owned(),
            wrong_given: given_name.as_ref().err().copied(),
            wrong_family: family_name.as_ref().err().copied(),
        };
        let parts = given_name.ok().zip(family_name.ok());
        let parts = parts.map(|(given_name, family_name)| NameParts {
            given_name,
            family_name,
        });
        (typed, parts)
    }

    pub fn is_wrong(&self) -> bool {
        self.wrong_given.is_some() || self.wrong_family.is_some()
    }

    /// For what has no page of its own to say it on.
    pub fn faults(&self) -> Vec<WrongField> {
        let wrong = [
            ("given_name", self.wrong_given),
            ("family_name", self.wrong_family),
        ];
        let wrong = wrong.into_iter().filter_map(|(name, message)| {
            let message = message?.into();
            Some(WrongField { name, message })
        });
        wrong.collect()
    }
}

/// One thing that lets somebody in as them.
pub struct Row {
    pub key: String,
    pub what: String,
    /// Words of ours with days in them, and nothing that somebody typed.
    pub more: HtmlSafeOutput<String>,
    /// They have said that it is theirs.
    pub is_ticked: bool,
}

impl Row {
    fn of(one: &Opens) -> Self {
        let (what, more) = match one {
            Opens::Passkey(passkey) => {
                let used = passkey.last_used_at.as_ref().map(day);
                let used = used.map_or_else(
                    || "never used".to_owned(),
                    |day| format!("last used on {day}"),
                );
                let made = day(&passkey.created_at);
                let more = format!("A passkey, made on {made}, {used}");
                (passkey.name.clone(), more)
            }
            Opens::Password { since } => {
                ("The password".to_owned(), format!("Set on {}", day(since)))
            }
            Opens::SecondStep {
                since,
                codes_made_at,
            } => {
                let codes = codes_made_at.map(|_| ", with its recovery codes");
                let more = format!("Set up on {}{}", day(since), codes.unwrap_or_default());
                ("The app that shows digits".to_owned(), more)
            }
            Opens::RecoveryCodes { made_at } => {
                let more = format!("Made on {}", day(made_at));
                ("The recovery codes".to_owned(), more)
            }
            Opens::Address { address, .. } => {
                let more = "Whoever reads its mail can get in".to_owned();
                (address.clone(), more)
            }
            Opens::Account(account) => {
                let used = account.last_used_at.as_ref().map(day);
                let used = used.map_or_else(
                    || "not used since".to_owned(),
                    |day| format!("last used on {day}"),
                );
                let made = day(&account.connected_at);
                let more = format!("An account elsewhere, connected on {made}, {used}");
                (said_of(account), more)
            }
        };
        Self {
            key: one.key(),
            what,
            more: HtmlSafeOutput(more),
            is_ticked: false,
        }
    }
}

/// What a pending request keeps of an invitation.
#[derive(Serialize, Deserialize)]
struct Kept {
    link: [u8; 32],
}

/// The hash of a link that still works, and what it says. `link` is the link's token, or the id of the
/// request that keeps its hash.
async fn working<S: Storage>(
    app: &App<S>,
    here: &Here,
    link: &str,
) -> Result<([u8; 32], Invited), Problem> {
    let hash = if link.parse::<RequestId>().is_ok() {
        let request = app.request(here, Some(link)).await?;
        let request = request.map(|(_, request)| request);
        let request = request.filter(|request| request.continue_at == BACK);
        let request = request.ok_or(Problem::RequestOver)?;
        let kept: Kept = serde_json::from_str(&request.data).map_err(Problem::failed)?;
        kept.link
    } else {
        let hash = TokenHash::of_presented(TokenKind::Invitation, link).map_err(|_| OVER)?;
        *hash.as_bytes()
    };
    let attempt = here.attempt(Try::Link, Some(&hash));
    app.may_try(attempt).await?;
    let found = app.storage.of_link(hash, OffsetDateTime::now_utc());
    let invited = match found.await.map_err(Problem::stored::<S>)? {
        Some(OfLink::Says(invited)) => *invited,
        Some(OfLink::Waits) => return Err(NOT_YET),
        None => return Err(OVER),
    };
    app.storage.it_worked(attempt).await;
    Ok((hash, invited))
}

#[derive(Default, Deserialize)]
struct Who {
    /// Sent by somebody new: another is signed in to the browser, or had the address before.
    new: Option<String>,
}

async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(link): Part<String>,
    who: Result<Query<Who>, QueryRejection>,
) -> Result<Response, Problem> {
    let who = who.map(|Query(who)| who).unwrap_or_default();
    let is_new = who.new.is_some();
    shown(&app, &here, Frame::of(&here), link, is_new, None).await
}

/// The button for a passkey was pressed on one of the pages below, which had lost its script.
async fn page_again<S: Storage>(
    State(app): State<App<S>>,
    Part(named): Part<String>,
    Posted(here, _, typed): Posted<Fields>,
) -> Result<Response, Problem> {
    let frame = Frame::without_script(&here);
    let (parts, _) = Typed::read(&typed.given_name, &typed.family_name);
    let Some(session) = typed.session else {
        let typed = Some((typed.name, parts));
        return shown(&app, &here, frame, named, true, typed).await;
    };
    let (link, invited) = working(&app, &here, &named).await?;
    let (session, full) = match as_shown(&app, &here, &session).await? {
        Ok(is) => is,
        Err(missing) => return first_shows(&app, &here, missing.page()?, link).await,
    };
    let joins = to_join(&app, &invited, full.person(), Some(&full)).await?;
    let keeps = typed.ticked.keeps();
    if joins.is_unseen(&keeps) {
        return look_again(&app, &here, named, invited, &session, &joins, parts).await;
    }
    if joins.opens.is_empty() || !parts.faults().is_empty() {
        let page = join_page(&app, &here, named, invited, &session, Some(&joins), &keeps).await?;
        let frame = frame.looking(&page.invited.shown.look, &page.invited.shown.owner);
        return show(&JoinPage {
            frame,
            typed: parts,
            ..page
        });
    }
    let to = by_link(&named, invited);
    show(&stops_page(
        &app, frame, to, &session, &joins, &keeps, parts,
    ))
}

fn by_link(link: &str, invited: Invited) -> Joins {
    Joins {
        at: format!("/invitation/{link}"),
        way: Way {
            by: None,
            look: invited.shown.look,
            owner: invited.shown.owner,
        },
        to: invited.to,
        fields: Vec::new(),
    }
}

/// Someone who has just signed in.
async fn back<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
    who: Result<Query<Who>, QueryRejection>,
) -> Result<Response, Problem> {
    let who = who.map(|Query(who)| who).unwrap_or_default();
    let request = Asked::of(asked).request.ok_or(Problem::RequestOver)?;
    if request.parse::<RequestId>().is_err() {
        return Err(Problem::RequestOver);
    }
    shown(
        &app,
        &here,
        Frame::of(&here),
        request,
        who.new.is_some(),
        None,
    )
    .await
}

async fn shown<S: Storage>(
    app: &App<S>,
    here: &Here,
    frame: Frame,
    link: String,
    is_new: bool,
    typed: Option<(String, Typed)>,
) -> Result<Response, Problem> {
    let (_, invited) = working(app, here, &link).await?;
    let session = if is_new {
        None
    } else {
        here.session(app).await?
    };
    let Some(session) = session else {
        let (name, typed) = match typed {
            Some((name, typed)) => (name, typed),
            None => (invited.name.clone().unwrap_or_default(), Typed::default()),
        };
        let outside = if invited.takes.contains(&Method::OutsideLogin) {
            let of = WhoseLogins::Organization(invited.organization);
            let shown = app.storage.outside_buttons(of).await;
            let shown = shown.map_err(Problem::stored::<S>)?.into_iter();
            // An invitation is taken with what is of the organization that it is to.
            let shown = shown.filter(|button| button.for_customers.is_none());
            let way = |button: OutsideButton| WayOut {
                at: here.link(&format!("/invitation/{link}/by/{}", button.login)),
                button,
            };
            shown.map(way).collect()
        } else {
            Vec::new()
        };
        return show(&InvitationPage {
            outside,
            frame: frame.looking(&invited.shown.look, &invited.shown.owner),
            link,
            name,
            typed,
            invited,
            sends_mail: app.sends_mail,
            is_new,
        });
    };
    let fresh = who_is_fresh(app, here).await?.ok().map(|(_, full)| full);
    let joins = to_join(app, &invited, session.person, fresh.as_ref()).await?;
    let joins = fresh.map(|_| &joins);
    let keeps = Keeps::default();
    show(&join_page(app, here, link, invited, &session, joins, &keeps).await?)
}

/// Something is new since they were asked. They look at all of it again, and nothing is ticked.
async fn look_again<S: Storage>(
    app: &App<S>,
    here: &Here,
    link: String,
    invited: Invited,
    session: &Session,
    joins: &ToJoin,
    typed: Typed,
) -> Result<Response, Problem> {
    let nothing = Keeps::default();
    let page = join_page(app, here, link, invited, session, Some(joins), &nothing).await?;
    let page = JoinPage {
        is_new: true,
        typed,
        ..page
    };
    show_as(StatusCode::CONFLICT, &page)
}

/// What stops working if they keep no more than this.
pub fn stops_page<S: Storage>(
    app: &App<S>,
    frame: Frame,
    to: Joins,
    session: &Session,
    joins: &ToJoin,
    keeps: &Keeps,
    typed: Typed,
) -> StopsPage {
    let lost = joins.lost(keeps);
    let is_address = |one: &&Opens| matches!(one, Opens::Address { .. });
    StopsPage {
        typed,
        frame: frame.on(to.way.clone()),
        joins: to,
        session: session.id.as_uuid().to_string(),
        fields: fields(joins, keeps),
        loses_for_good: !app.sends_mail && lost.iter().any(is_address),
        makes_passkey: joins.needs_passkey(keeps),
        stops: lost.into_iter().map(Row::of).collect(),
    }
}

/// `joins` is None for somebody who has to sign in again first, and is asked then. What they ticked before,
/// `keeps` has.
async fn join_page<S: Storage>(
    app: &App<S>,
    here: &Here,
    link: String,
    invited: Invited,
    session: &Session,
    joins: Option<&ToJoin>,
    keeps: &Keeps,
) -> Result<JoinPage, Problem> {
    let home = app.storage.home(session).await;
    Ok(JoinPage {
        frame: Frame::of(here).looking(&invited.shown.look, &invited.shown.owner),
        link,
        invited,
        name: home.map_err(Problem::stored::<S>)?.name,
        typed: Typed::default(),
        session: session.id.as_uuid().to_string(),
        signs_in_first: joins.is_none(),
        theirs: joins.map_or_else(Theirs::default, |joins| Theirs::of(joins, keeps)),
        is_new: false,
    })
}

async fn to_join<S: Storage>(
    app: &App<S>,
    invited: &Invited,
    person: PersonId,
    by: Option<&FullySignedIn>,
) -> Result<ToJoin, Problem> {
    let invited_as = app.storage.invited_as(invited, person, by).await;
    match invited_as.map_err(Problem::stored::<S>)? {
        InvitedAs::MemberAlready => Err(MEMBER_ALREADY),
        InvitedAs::CanJoin(joins) => Ok(joins),
    }
}

/// What somebody was on the way to when it was an invitation: the link's hash, and what it says now.
pub async fn by_link_kept<S: Storage>(
    app: &App<S>,
    here: &Here,
    asked: &Asked,
) -> Result<Option<([u8; 32], Invited)>, Problem> {
    let Some(request) = &asked.request else {
        return Ok(None);
    };
    let kept = app.request(here, Some(request)).await?;
    if kept.is_none_or(|(_, request)| request.continue_at != BACK) {
        return Ok(None);
    }
    Ok(Some(working(app, here, request).await?))
}

/// Off to an outside login, for somebody new. The link stays here: the way there names a request that keeps its hash.
async fn by_login<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part((link, login)): Part<(String, OutsideLoginId)>,
) -> Result<Response, Problem> {
    let (link, _) = working(&app, &here, &link).await?;
    let id = comes_back(&app, &here, link).await?;
    let to = onward(&crate::coming::way_to(login), id, None);
    Ok(Redirect::to(&here.link(&to)).into_response())
}

/// Sends someone to a page where they show who they are, and from there back to the invitation.
async fn first_shows<S: Storage>(
    app: &App<S>,
    here: &Here,
    path: &str,
    link: [u8; 32],
) -> Result<Response, Problem> {
    let id = comes_back(app, here, link).await?;
    Ok(Redirect::to(&here.link(&onward(path, id, None))).into_response())
}

/// Keeps the invitation for someone who comes back to it.
async fn comes_back<S: Storage>(
    app: &App<S>,
    here: &Here,
    link: [u8; 32],
) -> Result<RequestId, Problem> {
    let link = serde_json::to_string(&Kept { link }).map_err(Problem::failed)?;
    app.comes_back(here, BACK, link).await
}

/// What a button without a passkey sends.
#[derive(Deserialize)]
struct Pressed {
    form: String,
    #[serde(default)]
    session: String,
    #[serde(default)]
    given_name: String,
    #[serde(default)]
    family_name: String,
    #[serde(flatten)]
    ticked: Ticked,
}

/// What they were asked about, and the boxes that they ticked. The script sends no two fields of one name, so
/// each has a name of its own.
#[derive(Default, Deserialize)]
#[serde(transparent)]
pub struct Ticked(HashMap<String, String>);

const ASKED: &str = "asked-";
const MINE: &str = "mine-";
/// They were told what stops working.
const SURE: &str = "sure";
/// They were told so, and want to tick something else.
const BACK_TO_ALL: &str = "back";

impl Ticked {
    pub fn keeps(&self) -> Keeps {
        let with = |start: &str| -> BTreeSet<String> {
            let keys = self.0.keys().filter_map(|name| name.strip_prefix(start));
            keys.map(str::to_owned).collect()
        };
        Keeps {
            shown: with(ASKED),
            mine: with(MINE),
        }
    }

    pub fn is_sure(&self) -> bool {
        self.0.contains_key(SURE)
    }

    pub fn goes_back(&self) -> bool {
        self.0.contains_key(BACK_TO_ALL)
    }
}

/// The names under which a page sends the same again.
fn fields(joins: &ToJoin, keeps: &Keeps) -> Vec<String> {
    let keys = joins.opens.iter().map(Opens::key);
    let names = keys.flat_map(|key| {
        let mine = keeps.mine.contains(&key).then(|| format!("{MINE}{key}"));
        [Some(format!("{ASKED}{key}")), mine]
    });
    names.flatten().collect()
}

/// For someone who signs in here already, also when it is as somebody else than who is signed in now.
async fn sign_in<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(link): Part<String>,
    sent: Result<Form<Pressed>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let (link, _) = working(&app, &here, &link).await?;
    first_shows(&app, &here, SIGN_IN, link).await
}

/// Someone who is signed in as whom the page named, and showed so a moment ago.
async fn as_shown<S: Storage>(
    app: &App<S>,
    here: &Here,
    session: &str,
) -> Result<Result<(Session, FullySignedIn), NotFresh>, Problem> {
    let is = here.session(app).await?;
    if is.is_some_and(|is| is.id.as_uuid().to_string() != session) {
        return Err(SOMEONE_ELSE);
    }
    who_is_fresh(app, here).await
}

async fn join<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(named): Part<String>,
    sent: Result<Form<Pressed>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let (link, invited) = working(&app, &here, &named).await?;
    let (session, full) = match as_shown(&app, &here, &sent.session).await? {
        Ok(is) => is,
        Err(missing) => return first_shows(&app, &here, missing.page()?, link).await,
    };
    let joins = to_join(&app, &invited, full.person(), Some(&full)).await?;
    let keeps = sent.ticked.keeps();
    let (typed, parts) = Typed::read(&sent.given_name, &sent.family_name);
    if sent.ticked.goes_back() {
        let is_new = joins.is_unseen(&keeps);
        let page = join_page(&app, &here, named, invited, &session, Some(&joins), &keeps).await?;
        return show(&JoinPage {
            is_new,
            typed,
            ..page
        });
    }
    if joins.is_unseen(&keeps) {
        return look_again(&app, &here, named, invited, &session, &joins, typed).await;
    }
    let Some(parts) = parts else {
        let page = join_page(&app, &here, named, invited, &session, Some(&joins), &keeps).await?;
        let page = JoinPage { typed, ..page };
        return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
    };
    let loses = !joins.lost(&keeps).is_empty() && !sent.ticked.is_sure();
    if joins.needs_passkey(&keeps) || loses {
        let (frame, to) = (Frame::of(&here), by_link(&named, invited));
        return show(&stops_page(
            &app, frame, to, &session, &joins, &keeps, typed,
        ));
    }
    let to = match accepted(&app, link, &full, &keeps, None, &parts).await? {
        Accepted::SignedOut => return first_shows(&app, &here, SIGN_IN, link).await,
        // Something was taken away at this moment, and the page asks for one.
        Accepted::NeedsPasskey => format!("/invitation/{named}"),
        _ => "/".to_owned(),
    };
    Ok(Redirect::to(&here.link(&to)).into_response())
}

/// Joins as someone who signs in here already. What is no fault of theirs comes back.
async fn accepted<S: Storage>(
    app: &App<S>,
    link: [u8; 32],
    full: &FullySignedIn,
    keeps: &Keeps,
    passkey: Option<&NewPasskey>,
    parts: &NameParts,
) -> Result<Accepted, Problem> {
    let now = OffsetDateTime::now_utc();
    let accepted = app
        .storage
        .join(link, full, keeps, passkey, parts, now)
        .await;
    refused(accepted.map_err(Problem::stored::<S>)?)
}

fn refused(accepted: Accepted) -> Result<Accepted, Problem> {
    match accepted {
        Accepted::LinkOver => Err(OVER),
        Accepted::MemberAlready => Err(MEMBER_ALREADY),
        Accepted::IsKnown => Err(IS_KNOWN),
        Accepted::Unseen => Err(UNSEEN),
        Accepted::Joined | Accepted::NeedsPasskey | Accepted::SignedOut => Ok(accepted),
    }
}

/// What the page of a new passkey sends: a name from somebody new, and otherwise the session.
#[derive(Deserialize)]
struct Fields {
    #[serde(default)]
    name: String,
    session: Option<String>,
    #[serde(default)]
    given_name: String,
    #[serde(default)]
    family_name: String,
    #[serde(flatten)]
    ticked: Ticked,
}

async fn start<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Sent(here, fields): Sent<Fields>,
) -> Result<Response, Problem> {
    let (link, invited) = working(&app, &here, &link).await?;
    let keeps = fields.ticked.keeps();
    let (typed, parts) = Typed::read(&fields.given_name, &fields.family_name);
    let parts = parts.ok_or_else(|| Problem::Fields(typed.faults()))?;
    let (person, called, name, have) = match fields.session {
        Some(session) => {
            let is = as_shown(&app, &here, &session).await?;
            let (session, full) = is.map_err(|_| Problem::SignInAgain)?;
            let person = full.person();
            let home = app.storage.home(&session).await;
            let called = home.map_err(Problem::stored::<S>)?.name;
            let joins = to_join(&app, &invited, person, Some(&full)).await?;
            // Before their device makes one that would be for nothing.
            if joins.is_unseen(&keeps) {
                return Err(UNSEEN);
            }
            let have = app.storage.passkey_ids(person, &here.site.domain);
            let have = have.await.map_err(Problem::stored::<S>)?;
            (person, called, None, have)
        }
        None if invited.is_known => return Err(IS_KNOWN),
        None => {
            let name = typed_title(&fields.name).map_err(|message| {
                let (name, message) = ("name", message.into());
                Problem::Fields(vec![WrongField { name, message }])
            })?;
            (PersonId::new(), name.clone(), Some(name), Vec::new())
        }
    };
    let (options, state) = here.site.passkeys.ask_new(person, &called, have)?;
    let step = Step::Join {
        state,
        link,
        person: person.as_uuid(),
        name,
        keeps,
        parts,
    };
    app.ask(&here, &step, options).await
}

async fn finish<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Sent(here, answer): Sent<Answer<RegisterPublicKeyCredential>>,
) -> Result<Response, Problem> {
    let (used, _) = working(&app, &here, &link).await?;
    let Step::Join {
        state,
        link,
        person,
        name,
        keeps,
        parts,
    } = app.step(&here, answer.step).await?
    else {
        return Err(Problem::StepOver);
    };
    if used != link {
        return Err(Problem::StepOver);
    }
    let person = PersonId::from_uuid(person);
    let passkeys = &here.site.passkeys;
    let title = "First passkey".to_owned();
    let passkey = app
        .new_passkeys
        .read(passkeys, &answer.credential, &state, title);
    let passkey = passkey.await?;
    let Some(name) = name else {
        let full = fresh_to_change(&app, &here).await?;
        // The browser can have changed hands between the two steps.
        if person != full.person() {
            return Err(SOMEONE_ELSE);
        }
        return match accepted(&app, link, &full, &keeps, Some(&passkey), &parts).await? {
            Accepted::Joined => Ok(go(&here.link("/"), None)),
            _ => Err(Problem::SignInAgain),
        };
    };
    // Nobody new has lost anything.
    let version = MeansVersion::default();
    let by = JustShown::with(SignedInBy::Passkey, version, &passkey.credential_id);
    let new = NewPerson {
        id: person,
        name,
        parts,
        means: NewMeans::Passkey(passkey),
    };
    let now = OffsetDateTime::now_utc();
    let joined = app.storage.join_as_new(link, &new, now).await;
    refused(joined.map_err(Problem::stored::<S>)?)?;
    let session = here.start_session(&app, person, by);
    Ok(go(&here.link("/"), session.await?.ok()))
}

/// A link that works, for somebody new who may join with a password.
async fn with_password<S: Storage>(
    app: &App<S>,
    here: &Here,
    link: &str,
) -> Result<([u8; 32], Invited), Problem> {
    let (hash, invited) = working(app, here, link).await?;
    if invited.is_known {
        return Err(IS_KNOWN);
    }
    if !invited.takes_password() {
        return Err(NO_PASSWORD);
    }
    Ok((hash, invited))
}

async fn password_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(link): Part<String>,
) -> Result<Response, Problem> {
    let (_, invited) = with_password(&app, &here, &link).await?;
    show(&JoinPasswordPage {
        frame: Frame::of(&here).looking(&invited.shown.look, &invited.shown.owner),
        link,
        name: invited.name.clone().unwrap_or_default(),
        address: invited.address.clone(),
        invited,
        wrong_name: None,
        typed: Typed::default(),
        wrong: None,
    })
}

/// Not to be printed, for the password in it.
#[derive(Deserialize)]
struct NewNamed {
    #[serde(default)]
    name: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    given_name: String,
    #[serde(default)]
    family_name: String,
}

/// Somebody new joins with a password. Their address is known to be theirs by the link, which only a
/// letter to it had.
async fn password<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Posted(here, _, typed): Posted<NewNamed>,
) -> Result<Response, Problem> {
    let (hash, invited) = with_password(&app, &here, &link).await?;
    let name = typed_title(&typed.name);
    let (parts_typed, parts) = Typed::read(&typed.given_name, &typed.family_name);
    let again = |wrong_name, wrong| {
        let page = JoinPasswordPage {
            frame: Frame::of(&here).looking(&invited.shown.look, &invited.shown.owner),
            link: link.clone(),
            name: typed.name.trim().to_owned(),
            address: invited.address.clone(),
            invited: invited.clone(),
            wrong_name,
            typed: parts_typed.clone(),
            wrong,
        };
        show_as(StatusCode::UNPROCESSABLE_ENTITY, &page)
    };
    let name = match &name {
        Ok(name) => name.clone(),
        Err(message) => return again(Some(*message), None),
    };
    let Some(parts) = parts else {
        return again(None, None);
    };
    let about = [&*name, &*invited.address, &*invited.to];
    let new = new_password(&app, &here, Sets::Link(hash), typed.password, &about).await?;
    let means = match new {
        New::Kept(new) => NewMeans::Password(new),
        New::Unfit(message) => return again(None, Some(message)),
    };
    let new = NewPerson {
        id: PersonId::new(),
        name,
        parts,
        means,
    };
    let now = OffsetDateTime::now_utc();
    let joined = app.storage.join_as_new(hash, &new, now).await;
    if refused(joined.map_err(Problem::stored::<S>)?)? != Accepted::Joined {
        return Err(NO_PASSWORD);
    }
    let session = here.start_session(&app, new.id, SignedInBy::Password.into());
    let to = here.link("/");
    Ok(match session.await? {
        Ok(cookie) => with_cookie(&to, cookie),
        Err(_) => Redirect::to(&to).into_response(),
    })
}
