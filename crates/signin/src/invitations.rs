//! Accepting an invitation. Whoever opens the link is told where it leads and whom it was meant for,
//! and nothing happens before they press a button: somebody new makes a passkey, and someone who signs
//! in here already joins as who they are.
//!
//! In between they may have to sign in. The link's hash waits in a pending request then, whose id
//! stands in the addresses below in the place of the link.

use std::collections::HashMap;

use askama::Template;
use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Form, Router};
use hallkeep_core::{
    Accepted, FullySignedIn, Invited, InvitedAs, Keeps, NewMeans, NewPasskey, NewPerson, Opens,
    PendingRequest, PersonId, RequestId, Session, SignedInBy, Try, Visitor, day_and_time,
};
use hallkeep_keys::{TokenHash, TokenKind};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::hashing::Sets;
use crate::means::{New, NotFresh, code_to_show, fresh_to_change, new_password, who_is_fresh};
use crate::pages::{Frame, day, show, show_as};
use crate::problem::{Problem, Told, WrongField};
use crate::setup::wrong_title;
use crate::sign_in::{Asked, onward, with_cookie};
use crate::site::{Here, Part};
use crate::steps::{Answer, Posted, Sent, Step, go};
use crate::{App, Storage};

/// Where someone comes back to who had to sign in first.
const BACK: &str = "/invitation";
const SIGN_IN: &str = "/sign-in";

/// The same whether a link was used, ended or never was one.
const OVER: Problem = told(&Told {
    status: StatusCode::NOT_FOUND,
    code: "invitation_over",
    title: "This invitation does not work any more",
    detail: "An invitation works once and for a week, and only the newest one counts. If you have joined already, just sign in. If not, ask whoever invited you to send it again.",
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

const UNSAID: Problem = told(&Told {
    status: StatusCode::CONFLICT,
    code: "own_means_unsaid",
    title: "First look at how you sign in",
    detail: "You have not joined, because you did not say that you made your passkeys and your password yourself, or a new one was made just now. The invitation still works. Remove what you do not know on the page about how you sign in. Then open the invitation again.",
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
        .route("/invitation/{link}", get(page::<S>))
        .route("/invitation/{link}/sign-in", post(sign_in::<S>))
        .route("/invitation/{link}/join", post(join::<S>))
        .route(
            "/invitation/{link}/password",
            get(password_page::<S>).post(password::<S>),
        )
        .route("/invitation/{link}/address", post(show_address::<S>))
        .route("/invitation/{link}/start", post(start::<S>))
        .route("/invitation/{link}/finish", post(finish::<S>))
}

/// For somebody without a session here.
#[derive(Template)]
#[template(path = "invitation.html")]
struct InvitationPage {
    frame: Frame,
    link: String,
    invited: Invited,
    sends_mail: bool,
}

impl InvitationPage {
    fn until(&self) -> String {
        day_and_time(self.invited.expires_at)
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
    /// Goes back with the button, which is good for this session alone.
    session: String,
    /// They signed in too long ago to join without doing so again.
    signs_in_first: bool,
    makes_passkey: bool,
    /// Nothing would be left for them to sign in with if they kept none of the other addresses.
    needs_one: bool,
    /// They kept none, and make a passkey for that.
    keeps_none: bool,
    /// They have shown that the address which was invited is theirs, so the organization's apps see it.
    is_theirs: bool,
    /// Somebody else has.
    is_taken: bool,
    sends_mail: bool,
    /// What else lets somebody in as them, for them to say what of it is theirs.
    opens: Opens,
}

impl JoinPage {
    fn made_one(&self) -> bool {
        self.opens.passkeys + usize::from(self.opens.has_password) == 1
    }

    /// Such as "2 passkeys and a password, the newest from 5 December 2026", when it is asked about, and
    /// that moment for the box.
    fn made(&self) -> Option<(String, i128)> {
        let until = self.opens.made_until?;
        let passkeys = match self.opens.passkeys {
            0 => None,
            1 => Some("A passkey".to_owned()),
            more => Some(format!("{more} passkeys")),
        };
        let password = if passkeys.is_some() {
            "a password"
        } else {
            "A password"
        };
        let password = self.opens.has_password.then(|| password.to_owned());
        let all: Vec<_> = [passkeys, password].into_iter().flatten().collect();
        let newest = if self.made_one() { "" } else { "the newest " };
        let said = format!("{}, {newest}from {}", all.join(" and "), day(&until));
        Some((said, until.unix_timestamp_nanos()))
    }

    fn until(&self) -> String {
        day_and_time(self.invited.expires_at)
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
    let invited = app.storage.invited(hash, OffsetDateTime::now_utc());
    let invited = invited.await.map_err(Problem::stored::<S>)?.ok_or(OVER)?;
    app.storage.it_worked(attempt).await;
    Ok((hash, invited))
}

#[derive(Default, Deserialize)]
struct Who {
    /// Sent by somebody new, in a browser where someone else is signed in.
    new: Option<String>,
    /// Sent by someone who kept no other address, and needs a passkey then.
    none: Option<String>,
    /// They typed the right code, and the address counts as somebody else's.
    taken: Option<String>,
}

async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(link): Part<String>,
    who: Result<Query<Who>, QueryRejection>,
) -> Result<Response, Problem> {
    let who = who.map(|Query(who)| who).unwrap_or_default();
    shown(&app, &here, link, &who).await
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
    shown(&app, &here, request, &who).await
}

/// Where someone comes back to whose code was right for an address that counts as somebody else's. None when
/// they were not about to join.
pub async fn back_from_taken<S: Storage>(
    app: &App<S>,
    here: &Here,
    asked: &Asked,
) -> Result<Option<String>, Problem> {
    let request = app.request(here, asked.request.as_deref()).await?;
    let back = request.filter(|(_, request)| request.continue_at == BACK);
    Ok(back.map(|(id, _)| here.link(&format!("{}&taken", onward(BACK, id, None)))))
}

async fn shown<S: Storage>(
    app: &App<S>,
    here: &Here,
    link: String,
    who: &Who,
) -> Result<Response, Problem> {
    let (_, invited) = working(app, here, &link).await?;
    let frame = Frame::of(here);
    let session = if who.new.is_some() {
        None
    } else {
        here.session(app).await?
    };
    let Some(session) = session else {
        return show(&InvitationPage {
            frame,
            link,
            invited,
            sends_mail: app.sends_mail,
        });
    };
    let can = can_join(app, &invited, session.person).await?;
    let needs_one = can.needs_passkey_alone && !can.needs_passkey;
    let keeps_none = needs_one && who.none.is_some();
    let signs_in_first = who_is_fresh(app, here).await?.is_err();
    let home = app.storage.home(&session).await;
    show(&JoinPage {
        frame,
        link,
        invited,
        name: home.map_err(Problem::stored::<S>)?.name,
        session: session.id.as_uuid().to_string(),
        signs_in_first,
        makes_passkey: (can.needs_passkey || keeps_none) && !signs_in_first,
        needs_one,
        keeps_none,
        is_theirs: can.is_theirs,
        is_taken: who.taken.is_some() && !can.is_theirs,
        sends_mail: app.sends_mail,
        opens: can.opens,
    })
}

/// What it is for someone who can join. See [`InvitedAs::CanJoin`].
struct Can {
    needs_passkey: bool,
    needs_passkey_alone: bool,
    is_theirs: bool,
    opens: Opens,
}

async fn can_join<S: Storage>(
    app: &App<S>,
    invited: &Invited,
    person: PersonId,
) -> Result<Can, Problem> {
    let invited_as = app.storage.invited_as(invited, person).await;
    match invited_as.map_err(Problem::stored::<S>)? {
        InvitedAs::MemberAlready => Err(MEMBER_ALREADY),
        InvitedAs::CanJoin {
            needs_passkey,
            needs_passkey_alone,
            is_theirs,
            opens,
        } => Ok(Can {
            needs_passkey,
            needs_passkey_alone,
            is_theirs,
            opens,
        }),
    }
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
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    let back = PendingRequest {
        app: None,
        continue_at: BACK.to_owned(),
        data: serde_json::to_string(&Kept { link }).map_err(Problem::failed)?,
    };
    let now = OffsetDateTime::now_utc();
    let visitor = Visitor {
        browser: here.browser(),
        also: &[],
        from: here.from,
        person: here.session(app).await?.map(|session| session.person),
    };
    let kept = app.storage.keep_request(visitor, &back, now);
    kept.await.map_err(Problem::stored::<S>)
}

/// What a button without a passkey sends.
#[derive(Deserialize)]
struct Pressed {
    form: String,
    #[serde(default)]
    session: String,
    #[serde(flatten)]
    ticked: Ticked,
}

/// The boxes that they ticked, by name. The script sends no two fields of one name, so each address has a
/// name of its own.
#[derive(Default, Deserialize)]
#[serde(transparent)]
struct Ticked(HashMap<String, String>);

impl Ticked {
    /// The value of the box about their passkeys and their password is when the newest was made. What
    /// cannot be read is not ticked.
    fn keeps(&self) -> Keeps {
        let names = self.0.keys();
        let addresses = names.filter_map(|name| name.strip_prefix("mine-")?.parse().ok());
        let made = self.0.get("made").and_then(|at| at.parse().ok());
        let made = made.and_then(|at| OffsetDateTime::from_unix_timestamp_nanos(at).ok());
        Keeps {
            addresses: addresses.collect(),
            made_until: made,
        }
    }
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
    let (link, _) = working(&app, &here, &named).await?;
    let full = match as_shown(&app, &here, &sent.session).await? {
        Ok((_, full)) => full,
        Err(missing) => return first_shows(&app, &here, missing.page()?, link).await,
    };
    let to = match accepted(&app, link, &full, &sent.ticked.keeps(), None).await? {
        Accepted::SignedOut => return first_shows(&app, &here, SIGN_IN, link).await,
        // Its page asks for one.
        Accepted::NeedsPasskey => format!("/invitation/{named}?none"),
        _ => "/".to_owned(),
    };
    Ok(Redirect::to(&here.link(&to)).into_response())
}

/// Sends a code to the address that was invited, by which they show that it is theirs, and has them come
/// back to join.
async fn show_address<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(link): Part<String>,
    sent: Result<Form<Pressed>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let (link, invited) = working(&app, &here, &link).await?;
    let full = match as_shown(&app, &here, &sent.session).await? {
        Ok((_, full)) => full,
        Err(missing) => return first_shows(&app, &here, missing.page()?, link).await,
    };
    can_join(&app, &invited, full.person()).await?;
    let asked = Asked {
        request: Some(comes_back(&app, &here, link).await?.to_string()),
        ..Asked::default()
    };
    code_to_show(&app, &here, &full, &invited.address, &asked).await
}

/// Joins as someone who signs in here already. What is no fault of theirs comes back.
async fn accepted<S: Storage>(
    app: &App<S>,
    link: [u8; 32],
    full: &FullySignedIn,
    keeps: &Keeps,
    passkey: Option<&NewPasskey>,
) -> Result<Accepted, Problem> {
    let now = OffsetDateTime::now_utc();
    let accepted = app.storage.join(link, full, keeps, passkey, now).await;
    refused(accepted.map_err(Problem::stored::<S>)?)
}

fn refused(accepted: Accepted) -> Result<Accepted, Problem> {
    match accepted {
        Accepted::LinkOver => Err(OVER),
        Accepted::MemberAlready => Err(MEMBER_ALREADY),
        Accepted::IsKnown => Err(IS_KNOWN),
        Accepted::Unsaid => Err(UNSAID),
        Accepted::Joined | Accepted::NeedsPasskey | Accepted::SignedOut => Ok(accepted),
    }
}

/// What the page of a new passkey sends: a name from somebody new, and otherwise the session.
#[derive(Deserialize)]
struct Fields {
    #[serde(default)]
    name: String,
    session: Option<String>,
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
    let (person, called, name, have) = match fields.session {
        Some(session) => {
            let is = as_shown(&app, &here, &session).await?;
            let (session, full) = is.map_err(|_| Problem::SignInAgain)?;
            let person = full.person();
            let home = app.storage.home(&session).await;
            let called = home.map_err(Problem::stored::<S>)?.name;
            let can = can_join(&app, &invited, person).await?;
            // Before their device makes one that would be for nothing.
            if can.opens.is_unsaid(&keeps) {
                return Err(UNSAID);
            }
            let have = app.storage.passkey_ids(person, &here.site.domain);
            let have = have.await.map_err(Problem::stored::<S>)?;
            (person, called, None, have)
        }
        None if invited.is_known => return Err(IS_KNOWN),
        None => {
            let name = fields.name.trim().to_owned();
            if let Some(message) = wrong_title(&name) {
                let name = "name";
                return Err(Problem::Fields(vec![WrongField { name, message }]));
            }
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
    } = app.step(&here, answer.step).await?
    else {
        return Err(Problem::StepOver);
    };
    if used != link {
        return Err(Problem::StepOver);
    }
    let person = PersonId::from_uuid(person);
    let passkeys = &here.site.passkeys;
    let passkey = passkeys.read_new(&answer.credential, &state, "First passkey".to_owned())?;
    let Some(name) = name else {
        let full = fresh_to_change(&app, &here).await?;
        // The browser can have changed hands between the two steps.
        if person != full.person() {
            return Err(SOMEONE_ELSE);
        }
        return match accepted(&app, link, &full, &keeps, Some(&passkey)).await? {
            Accepted::Joined => Ok(go(&here.link("/"), None)),
            _ => Err(Problem::SignInAgain),
        };
    };
    let new = NewPerson {
        id: person,
        name,
        means: NewMeans::Passkey(passkey),
    };
    let now = OffsetDateTime::now_utc();
    let joined = app.storage.join_as_new(link, &new, now).await;
    refused(joined.map_err(Problem::stored::<S>)?)?;
    let session = here.start_session(&app, person, SignedInBy::Passkey, now);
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
        frame: Frame::of(&here),
        link,
        name: invited.name.clone().unwrap_or_default(),
        address: invited.address.clone(),
        invited,
        wrong_name: None,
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
}

/// Somebody new joins with a password. Their address is known to be theirs by the link, which only a
/// letter to it had.
async fn password<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Posted(here, _, typed): Posted<NewNamed>,
) -> Result<Response, Problem> {
    let (hash, invited) = with_password(&app, &here, &link).await?;
    let name = typed.name.trim().to_owned();
    let again = |wrong_name, wrong| {
        let page = JoinPasswordPage {
            frame: Frame::of(&here),
            link: link.clone(),
            name: name.clone(),
            address: invited.address.clone(),
            invited: invited.clone(),
            wrong_name,
            wrong,
        };
        show_as(StatusCode::UNPROCESSABLE_ENTITY, &page)
    };
    if let Some(message) = wrong_title(&name) {
        return again(Some(message), None);
    }
    let about = [&*name, &*invited.address, &*invited.to];
    let new = new_password(&app, &here, Sets::Link(hash), typed.password, &about).await?;
    let means = match new {
        New::Kept(new) => NewMeans::Password(new),
        New::Unfit(message) => return again(None, Some(message)),
    };
    let new = NewPerson {
        id: PersonId::new(),
        name,
        means,
    };
    let now = OffsetDateTime::now_utc();
    let joined = app.storage.join_as_new(hash, &new, now).await;
    if refused(joined.map_err(Problem::stored::<S>)?)? != Accepted::Joined {
        return Err(NO_PASSWORD);
    }
    let session = here.start_session(&app, new.id, SignedInBy::Password, now);
    let to = here.link("/");
    Ok(match session.await? {
        Ok(cookie) => with_cookie(&to, cookie),
        Err(_) => Redirect::to(&to).into_response(),
    })
}
