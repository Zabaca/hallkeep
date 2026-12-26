//! Letting an agent in: the page to which the program of an agent sends a person, who says whether it
//! may work for them, and what it may do (ticket 17).
//!
//! What the program sent and what goes back to it is the protocol's: see [`LetsAgentsIn`]. Here is only
//! who is there, what they are shown and what they answered. An agent that is let in here is one like
//! any other, so what it may not do without a person it may not do either when it came this way.

use askama::Template;
use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Query, RawQuery, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Extension, Form, Router};
use hallkeep_core::{
    Acting, AgentMay, ApprovalFailure, Failure, LetsAgentsIn, MOST_KEYS, Mention, NotLetIn,
    OrganizationId, Outage, PendingRequest, PersonId, Program, RequestId, Role, Session, Try,
    Visitor, most_for_agent,
};
use serde::Deserialize;
use time::OffsetDateTime;

use crate::pages::{Frame, show};
use crate::problem::Problem;
use crate::sign_in::{Asked, onward};
use crate::site::Here;
use crate::{App, Storage};

const PAGE: &str = "/connect/ask";

pub fn routes<S: Storage, L: LetsAgentsIn>(lets_in: L) -> Router<App<S>> {
    Router::new()
        .route("/connect", get(begin::<S, L>))
        .route(PAGE, get(page::<S, L>).post(answer::<S, L>))
        .layer(Extension(lets_in))
}

/// Where a program sends someone. What it sent is kept, and never in an address of ours.
async fn begin<S: Storage, L: LetsAgentsIn>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(lets_in): Extension<L>,
    RawQuery(sent): RawQuery,
) -> Result<Response, Problem> {
    let wants = match lets_in.wants(&here.site.issuer, &sent.unwrap_or_default()) {
        Ok(wants) => wants,
        Err(not) => return not_let_in(&here, not),
    };
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    let person = here.session(&app).await?.map(|session| session.person);
    let id = app.keep(&here, person, wants).await?;
    Ok(Redirect::to(&here.link(&onward(PAGE, id, None))).into_response())
}

/// Said when nobody was let in, or when the program is to go on.
#[derive(Template)]
#[template(path = "connect_over.html")]
struct OverPage {
    frame: Frame,
    title: String,
    detail: String,
    /// Where the browser goes from here, by itself.
    back: Option<String>,
}

fn not_let_in(here: &Here, not: NotLetIn) -> Result<Response, Problem> {
    let page = show(&OverPage {
        frame: Frame::of(here),
        title: "This program cannot be let in".to_owned(),
        detail: format!("{} {}", not.detail, not.fix),
        back: None,
    })?;
    Ok((StatusCode::BAD_REQUEST, page).into_response())
}

/// A page and no redirect, because browsers follow none to another site after a form.
fn back_to(here: &Here, title: String, back: String) -> Result<Response, Problem> {
    show(&OverPage {
        frame: Frame::of(here),
        title,
        detail: "You can close this page if the program does not go on by itself.".to_owned(),
        back: Some(back),
    })
}

#[derive(Template)]
#[template(path = "connect.html")]
struct AskPage {
    frame: Frame,
    /// The address of the page itself, without what follows it.
    here: String,
    request: RequestId,
    program: Program,
    organization: Mention<OrganizationId>,
    /// The most that it could do, if that is more than looking.
    most: Option<Role>,
    trouble: Option<Trouble>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trouble {
    SignInAgain,
    /// It is not what they were shown before.
    Changed,
}

impl AskPage {
    fn question(&self) -> String {
        format!("Let a program from {} work for you?", self.program.host)
    }

    fn most(&self) -> &'static str {
        match self.most {
            Some(Role::Helper) => "a helper",
            Some(Role::Admin | Role::Owner) => "an admin",
            Some(Role::Member | Role::Auditor) | None => "an auditor",
        }
    }
}

/// Asks in which organization, when somebody may let an agent in in more than one.
#[derive(Template)]
#[template(path = "connect_where.html")]
struct WherePage {
    frame: Frame,
    choices: Vec<(String, String)>,
}

/// Who is there, with what they came for.
struct Came {
    request: RequestId,
    wants: String,
    /// Where they may let an agent in.
    may: Vec<(Mention<OrganizationId>, Acting)>,
}

impl<S: Storage> App<S> {
    /// Keeps what a program wants until the person has answered.
    async fn keep(
        &self,
        here: &Here,
        person: Option<PersonId>,
        wants: String,
    ) -> Result<RequestId, Problem> {
        let back = PendingRequest {
            app: None,
            continue_at: PAGE.to_owned(),
            data: wants,
        };
        let visitor = Visitor {
            browser: here.browser(),
            also: &[],
            from: here.from,
            person,
        };
        let now = OffsetDateTime::now_utc();
        let kept = self.storage.keep_request(visitor, &back, now).await;
        kept.map_err(Problem::stored::<S>)
    }

    /// Uses the kept request up. A button that is pressed three times answers once.
    async fn take(&self, here: &Here, request: RequestId) -> Result<(), Problem> {
        let now = OffsetDateTime::now_utc();
        let taken = self
            .storage
            .take_request(request, here.browser(), now)
            .await;
        if taken.map_err(Problem::stored::<S>)? {
            Ok(())
        } else {
            Err(Problem::RequestOver)
        }
    }

    async fn came(
        &self,
        here: &Here,
        session: &Session,
        request: Option<&str>,
    ) -> Result<Came, Problem> {
        let found = self.request(here, request).await?;
        let (request, kept) = found.ok_or(Problem::RequestOver)?;
        // Another page's, whose data is something else.
        if kept.continue_at != PAGE {
            return Err(Problem::RequestOver);
        }
        let mut may = Vec::new();
        for organization in self.organizations(session).await? {
            if let Some(by) = self.inside(session, organization.id).await? {
                may.push((organization, by));
            }
        }
        Ok(Came {
            request,
            wants: kept.data,
            may,
        })
    }
}

/// The organization that was chosen, or the only one there is.
fn chosen(came: &mut Came, through: Option<&str>) -> Option<(Mention<OrganizationId>, Acting)> {
    let place = match through {
        Some(through) => came
            .may
            .iter()
            .position(|(organization, _)| organization.id.to_string() == through)?,
        None if came.may.len() == 1 => 0,
        None => return None,
    };
    Some(came.may.swap_remove(place))
}

fn ask(
    here: &Here,
    request: RequestId,
    program: Program,
    (organization, by): (Mention<OrganizationId>, &Acting),
    trouble: Option<Trouble>,
) -> Result<Response, Problem> {
    let most = most_for_agent(by.role());
    show(&AskPage {
        frame: Frame::of(here),
        here: here.link(PAGE),
        request,
        program,
        organization,
        most: (most > Role::Auditor).then_some(most),
        trouble,
    })
}

async fn page<S: Storage, L: LetsAgentsIn>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(lets_in): Extension<L>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let Query(asked) = asked.unwrap_or_default();
    let Some(session) = here.session(&app).await? else {
        let found = app.request(&here, asked.request.as_deref()).await?;
        let (request, _) = found.ok_or(Problem::RequestOver)?;
        let sign_in = here.link(&onward("/sign-in", request, None));
        return Ok(Redirect::to(&sign_in).into_response());
    };
    let mut came = app.came(&here, &session, asked.request.as_deref()).await?;
    if came.may.is_empty() {
        let not = NotLetIn {
            detail: "Your role here does not let you read what Hallkeep holds, so no program can do it for you.".to_owned(),
            fix: "Nobody was let in. An admin can give you a role, or make an agent with a key.".to_owned(),
        };
        return not_let_in(&here, not);
    }
    let Some((organization, by)) = chosen(&mut came, asked.through.as_deref()) else {
        let choice = |(organization, _): &(Mention<OrganizationId>, Acting)| {
            let at = onward(PAGE, came.request, Some(organization.id));
            (organization.title.clone(), here.link(&at))
        };
        return show(&WherePage {
            frame: Frame::of(&here),
            choices: came.may.iter().map(choice).collect(),
        });
    };
    // Only now, so that nobody who has not signed in has Hallkeep ask anything of anyone.
    match lets_in.program(&came.wants).await {
        Ok(program) => ask(&here, came.request, program, (organization, &by), None),
        Err(not) => not_let_in(&here, not),
    }
}

#[derive(Deserialize)]
struct Answered {
    form: String,
    request: String,
    /// The id of the organization.
    through: String,
    /// The hash of what they were shown.
    seen: String,
    answer: Answer,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Answer {
    Look,
    Change,
    No,
}

async fn answer<S: Storage, L: LetsAgentsIn>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(lets_in): Extension<L>,
    sent: Result<Form<Answered>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let session = here.session(&app).await?.ok_or(Problem::PageOver)?;
    let mut came = app.came(&here, &session, Some(&sent.request)).await?;
    let issuer = here.site.issuer.clone();
    let may = match sent.answer {
        Answer::Look => AgentMay::Look,
        Answer::Change => AgentMay::Change,
        Answer::No => {
            app.take(&here, came.request).await?;
            return match lets_in.not_let_in(&issuer, &came.wants) {
                Ok(back) => back_to(&here, "Nobody was let in".to_owned(), back),
                Err(not) => not_let_in(&here, not),
            };
        }
    };
    let (organization, by) = chosen(&mut came, Some(&sent.through)).ok_or(Problem::NotFound)?;
    let program = match lets_in.program(&came.wants).await {
        Ok(program) => program,
        Err(not) => return not_let_in(&here, not),
    };
    let again = |request, program, trouble| {
        let inside = (organization.clone(), &by);
        ask(&here, request, program, inside, Some(trouble))
    };
    if program.seen != sent.seen {
        return again(came.request, program, Trouble::Changed);
    }
    app.take(&here, came.request).await?;
    match lets_in.let_in(&by, &issuer, &came.wants, may).await {
        Ok(back) => back_to(
            &here,
            format!("The program from {} can work for you now", program.host),
            back,
        ),
        Err(Failure::Approval(ApprovalFailure::SignInAgain)) => {
            // They come back to it, so there has to be one again.
            let request = app.keep(&here, Some(session.person), came.wants).await?;
            again(request, program, Trouble::SignInAgain)
        }
        Err(Failure::TooManyKeys) => not_let_in(
            &here,
            NotLetIn {
                detail: format!("The organization has {MOST_KEYS} keys of agents that work, which is the most there can be."),
                fix: "Nobody was let in. \"hallkeep key list\" shows them, with when each was used last, and \"hallkeep key end\" ends one that nobody needs. Then begin again in the program.".to_owned(),
            },
        ),
        Err(Failure::NotAllowed(_)) => Err(Problem::NotFound),
        Err(Failure::Unavailable | Failure::Interrupted) => Err(outage(Outage::Away)),
        Err(Failure::Busy) => Err(outage(Outage::Busy)),
        Err(error) => Err(Problem::failed(format!("{error:?}"))),
    }
}

fn outage(outage: Outage) -> Problem {
    Problem::Outage {
        outage,
        reference: None,
    }
}
