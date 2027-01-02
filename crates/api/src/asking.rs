//! Who waits for access to an app, and the answer (ticket 25b). There is no route for asking: that is done on
//! the page of whoever was turned away, which says the same whatever the reason was (ADR 0005 has the rest).

use axum::http::Method;
use hallkeep_core::{
    AccessRequest as Request, AccessRequestFilter, AccessRequestId, Answer as Answered, AppId,
    Asker as Asks, AskingFailure, FEW_WORDS, GroupId, MembershipId, Permission, RoleId, Thing,
    one_line,
};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::access::{Access, at_its_field};
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Read, text, wrong};
use crate::groups::PEOPLE;
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Parameter, Route, Takes, a_reference, an_id, page};
use crate::rules;
use crate::shown::{List, Short};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[(
    "request",
    "The id of a request for access, from the list of them.",
)];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/access-requests",
            "list_access_requests",
            "Lists who waits for access to an app, the first who asked first.",
            Permission::Read,
            Shape::list_of::<AccessRequest>(),
            list,
        )
        .more("Somebody asks on the page that turned them away. Here is only what an answer can still be given to: a request goes when they get in by any way, when they leave, when the app goes or is closed to this organization, and after 30 days.")
        .lists(&[
            Parameter {
                name: "app",
                what: "Only for this app. Its id or its short name.",
                example: "grafana-prod",
                takes: Takes::Text,
            },
            Parameter {
                name: "person",
                what: "Only what this person asked for. Their id.",
                example: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                takes: Takes::Id,
            },
            Parameter {
                name: "domain",
                what: "Only who has an address at this domain, and at none below it.",
                example: "northwind.example",
                takes: Takes::Text,
            },
        ]),
        Route::inside(
            Method::GET,
            "/access-requests/{request}",
            "show_access_request",
            "Shows one request for access.",
            Permission::Read,
            Shape::of::<AccessRequest>(),
            show,
        ),
        Route::inside(
            Method::POST,
            "/access-requests/{request}/accept",
            "accept_access_request",
            "Says yes to somebody who asked: gives access, to them or to a group that they are in.",
            Permission::ManageAccess,
            Shape::of::<Access>(),
            accept,
        )
        .more("The answer is the access that was given, as \"POST access\" gives it. Of two who answer at once one does, and the other hears that the request is not there. Nobody answers what they asked for themselves, and neither does a key that they made.")
        .takes::<RequestToAccept>(),
        Route::inside(
            Method::POST,
            "/access-requests/{request}/decline",
            "decline_access_request",
            "Says no to somebody who asked.",
            Permission::ManageAccess,
            Shape::of::<AccessRequest>(),
            decline,
        )
        .more("They read on their page that the answer was no, with the reason if there is one, and not who gave it. They can ask for the same app again after a week. When the app is open to several of their organizations, they read it once all of those have said no. The answer is the request as it was.")
        .takes::<RequestToDecline>(),
    ]
}

/// Somebody who waits for access to an app.
#[derive(Serialize, ToSchema)]
pub struct AccessRequest {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    person: Asker,
    app: Short,
    /// Why they need it, in their own words. Null when they said nothing. It is what somebody typed, and says
    /// nothing about what is true.
    #[schema(required = true, example = "For the month's end.")]
    why: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
    /// When it goes by itself.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-02-09T09:30:00Z")]
    expires_at: OffsetDateTime,
}

/// Whoever asks. Two people can have the same name, and whoever joins types their own: go by the address.
#[derive(Serialize, ToSchema)]
pub struct Asker {
    /// Of their place in this organization.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "Robin Vega")]
    name: String,
    /// The email address the organization wrote down.
    #[schema(example = "robin@example.com")]
    address: String,
    /// Whether they have shown that the address is theirs. False also while they have not said so here of an
    /// address that somebody else wrote: whether they have shown such a one is not told.
    #[schema(example = true)]
    address_is_verified: bool,
    /// Whether somebody else who belongs to the organization has a name that reads the same: without regard to
    /// capitals, marks on letters, letters of another alphabet that are drawn alike and what nobody sees.
    #[schema(example = false)]
    name_is_shared: bool,
    /// Whether they came by themselves, by signing up or by an outside login, and nobody here has let them into an app yet.
    #[schema(example = false)]
    is_from_outside: bool,
}

impl From<Asks> for Asker {
    fn from(person: Asks) -> Self {
        Self {
            id: person.id.as_uuid(),
            name: person.name,
            address: person.address,
            address_is_verified: person.address_is_verified,
            name_is_shared: person.name_is_shared,
            is_from_outside: person.is_stranger,
        }
    }
}

impl From<Request> for AccessRequest {
    fn from(request: Request) -> Self {
        Self {
            id: request.id.as_uuid(),
            person: request.person.into(),
            app: Short::of(request.app, AppId::as_uuid),
            why: request.why,
            created_at: request.created_at,
            expires_at: request.expires_at,
        }
    }
}

/// How to say yes. With nothing in it, access is given to them alone.
#[derive(ToSchema)]
#[schema(example = json!({ "group": "staff" }))]
#[allow(dead_code, reason = "it describes what `accept` reads")]
pub struct RequestToAccept {
    /// A group that they are in, to give everyone in it access: its id or its short name.
    #[schema(nullable = false)]
    group: Option<String>,
    /// What it makes them in the app: the id or the short name of one of the app's own roles.
    #[schema(nullable = false)]
    role: Option<String>,
}

/// How to say no.
#[derive(ToSchema)]
#[schema(example = json!({ "reason": "The office does that for everyone." }))]
#[allow(dead_code, reason = "it describes what `decline` reads")]
pub struct RequestToDecline {
    /// They read this as it is written here. One line of at most 300 characters.
    #[schema(nullable = false)]
    reason: Option<String>,
}

fn a_reason(value: &Value) -> Read<String> {
    one_line(text(value)?, FEW_WORDS).or_else(|_| {
        wrong(
            format!(
                "This is empty, longer than {FEW_WORDS} characters, or has a line break in it, a mark that turns the direction of writing, a character that not every device can show, or a letter with more marks over or under it than any writing has."
            ),
            "Give one line of plain text, or leave it out.",
        )
    })
}

fn asked<S>(call: &Call<S>) -> Result<AccessRequestId, Problem> {
    call.id("request", AccessRequestId::from_uuid, Thing::AccessRequest)
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page(&mut query, AccessRequestId::from_uuid);
    let app = query.may("app", |value| a_reference(value, AppId::from_uuid));
    let person = query.may("person", |value| {
        an_id(value, MembershipId::from_uuid, PEOPLE)
    });
    let domain = query.may("domain", rules::domain);
    query.done(Some(()))?;
    let (storage, by) = (&call.storage, &call.by);
    let not_there = |error: S::Error| at_its_field(failed(error));
    // An empty list would say that nobody waits, when the name was wrong.
    let app = match app {
        Some(app) => Some(storage.app_here(by, &app).await.map_err(not_there)?.id),
        None => None,
    };
    let person = match person {
        Some(person) => Some(storage.person(by, person).await.map_err(not_there)?.id),
        None => None,
    };
    let filter = AccessRequestFilter {
        app,
        person,
        domain,
    };
    let all = storage.access_requests(by, &filter, page, call.now).await;
    let all = all.map_err(failed)?;
    let all = List::of(all, |one| one.id.as_uuid(), AccessRequest::from);
    Ok(Answer::of(&all))
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let request = call
        .storage
        .access_request(&call.by, asked(&call)?, call.now);
    let request = request.await.map_err(failed)?;
    Ok(Answer::of(&AccessRequest::from(request)))
}

async fn accept<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let group = body.may("group", |value| a_reference(value, GroupId::from_uuid));
    let role = body.may("role", |value| a_reference(value, RoleId::from_uuid));
    let yes = body.done(Some(Answered::Yes { group, role }))?;
    let id = asked(&call)?;
    let done = call
        .storage
        .answer_access_request(&call.by, id, &yes, call.now)
        .await;
    let grant = match done {
        Ok((_, Some(grant))) => grant,
        Ok(_) => return Err(Problem::failed("a yes gave no access")),
        Err(error) => return Err(why_not(&call, id, failed(error)).await),
    };
    Ok(Answer::of(&Access::from(grant)))
}

/// What was wrong with a yes, with what to do about it here.
async fn why_not<S: Storage>(call: &Call<S>, id: AccessRequestId, problem: Problem) -> Problem {
    match problem.code {
        Code::NotInGroup => Problem {
            fix: "Name no group, which gives access to them alone, or name one that they are in."
                .to_owned(),
            ..problem
        },
        // Which app it is stands in the request, and what to do names it.
        Code::RoleNotFound => {
            let request = call.storage.access_request(&call.by, id, call.now).await;
            let app = request.map(|request| request.app.id.to_string());
            let app = app.map(|app| ("app".to_owned(), app)).into_iter();
            at_its_field(problem).filled_in(&app.collect())
        }
        _ => at_its_field(problem),
    }
}

async fn decline<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let reason = body.may("reason", a_reason);
    let no = body.done(Some(Answered::No { reason }))?;
    let id = asked(&call)?;
    let done = call
        .storage
        .answer_access_request(&call.by, id, &no, call.now);
    let (request, _) = done.await.map_err(failed)?;
    Ok(Answer::of(&AccessRequest::from(request)))
}

impl From<AskingFailure> for Problem {
    fn from(why: AskingFailure) -> Self {
        match why {
            AskingFailure::Own => Self::new(
                Code::OwnRequest,
                "The caller asked for this access, or acts with a key of whoever did. Nothing was changed.",
                "Ask another admin of the organization to answer.",
            ),
        }
    }
}
