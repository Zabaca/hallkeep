//! How a route is declared, and what every one of them goes through.
//!
//! A route inside an organization cannot be written down without the permission it needs, and its
//! handler runs only for a caller who has it. The same declaration makes the description at
//! `/api/openapi.json`.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::RequestExt;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Path, Request};
use axum::http::request::Parts;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hallkeep_core::marks::KEEPS_MARKS;
use hallkeep_core::provisioning::AppSetup;
use hallkeep_core::{
    Acting, ActingForApp, Actor, AppId, ByName, DrawsPreview, ForCustomer, NotForCustomer, Once,
    OrganizationId, Page, Permission, Postbox, ReadsRecords, Ref, SamlSetup, Thing, Through, Words,
    json_takes, let_in_at_customer, without_marks,
};
use hallkeep_keys::{KeyRing, TokenKind};
use hallkeep_look::picture;
use serde::Serialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use tokio::time::timeout;
use url::form_urlencoded;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::{self, Caller};
use crate::description::Shape;
use crate::fields::{Fields, Read, shortened, unknown_field, wrong};
use crate::log::Exports;
use crate::mail::Tests;
use crate::problem::{Code, Fault, MOST_FAULTS, Problem};
use crate::secrets::Secrets;
use crate::{App, Storage, approvals, json, looks, me, plans, rules};

/// Under the server's own limit, so that whoever waits is told in the form they can read.
const ANSWERED_WITHIN: Duration = Duration::from_secs(15);
/// For whatever is no configuration file.
const LONGEST_BODY: usize = 64 * 1024;
/// Bytes that the values in a body may take once they are read, beside its texts. The secrets of a file are
/// the most that anybody sends, and take 1 MB.
const MOST_TAKEN: usize = 20 * LONGEST_BODY;
const LONGEST_ONCE: usize = 200;
const LONGEST_SEARCH: usize = 200;
const USUAL_LIMIT: u16 = 50;
const HIGHEST_LIMIT: u16 = 200;

type Answering = Pin<Box<dyn Future<Output = Result<Answer, Problem>> + Send>>;

/// What a route does.
enum Does<S> {
    /// Says who is calling. The one route without a permission.
    Me,
    Inside(Permission, Box<dyn Fn(Call<S>) -> Answering + Send + Sync>),
    /// What an app's own key does at a customer of it (ticket 42). It needs each of these, and nobody else
    /// calls it, a person neither. Nothing of it waits for a person's word.
    AtCustomer(
        &'static [ForCustomer],
        Box<dyn Fn(Call<S>) -> Answering + Send + Sync>,
    ),
}

/// A route as it is declared.
pub struct Route<S> {
    pub method: Method,
    /// Under `/api/v1`.
    pub path: &'static str,
    /// A name for programs that are made from the description. It never changes.
    pub id: &'static str,
    /// What it does, in one sentence.
    pub summary: &'static str,
    /// What else there is to know before calling it.
    pub more: &'static str,
    pub parameters: Vec<Parameter>,
    /// The body.
    pub takes: Option<Shape>,
    /// How many bytes the body has at most.
    pub longest: usize,
    pub answers: Shape,
    /// Whether it takes a configuration file. Its body is then read only for a few at a time.
    at_a_desk: bool,
    /// Whether no agent can do it, so that none ever waits for a person to allow it.
    for_people: bool,
    /// Whether the body may also be a picture file itself. It is read as the JSON that holds it.
    pub takes_picture: bool,
    /// Whether it creates something, and so takes an `Idempotency-Key`.
    pub creates: bool,
    /// Whether it takes an `If-Match`.
    pub versioned: bool,
    /// Whether it does nothing without one.
    pub needs_version: bool,
    /// Whether the answer has the version of what it shows as its `ETag`.
    pub tells_version: bool,
    /// Whether the answer is one of these on each line.
    pub in_lines: bool,
    /// Whether it answers with no body.
    pub answers_nothing: bool,
    does: Does<S>,
}

/// A parameter in the address, after the question mark.
#[derive(Clone, Copy)]
pub struct Parameter {
    pub name: &'static str,
    pub what: &'static str,
    pub example: &'static str,
    pub takes: Takes,
}

/// What a parameter can be, as the description says it. The handler reads it, and says what is wrong.
#[derive(Clone, Copy)]
pub enum Takes {
    Text,
    Id,
    /// Up to so many, each as a parameter of its own with the same name.
    Ids(usize),
    Time,
    Flag,
    /// From one to the other.
    Number(u16, u16),
    OneOf(&'static [&'static str]),
}

const LIMIT: Parameter = Parameter {
    name: "limit",
    what: "How many to give, from 1 to 200. Without it, 50.",
    example: "50",
    takes: Takes::Number(1, HIGHEST_LIMIT),
};
const AFTER: Parameter = Parameter {
    name: "after",
    what: "Where to go on: `next` of the answer before, just as it is. Without it, the list begins at its beginning.",
    example: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
    takes: Takes::Text,
};

impl<S: Storage> Route<S> {
    /// A route in an organization. `path` begins after `/organizations/{organization}`.
    pub fn inside<F>(
        method: Method,
        path: &'static str,
        id: &'static str,
        summary: &'static str,
        needs: Permission,
        answers: Shape,
        run: fn(Call<S>) -> F,
    ) -> Self
    where
        F: Future<Output = Result<Answer, Problem>> + Send + 'static,
    {
        let run = Box::new(move |call| -> Answering { Box::pin(run(call)) });
        Self::new(method, path, id, summary, answers, Does::Inside(needs, run))
    }

    /// A route at a customer of an app, for that app's key. `path` begins after
    /// `/organizations/{organization}`, which is the app's own, and has `{app}` and `{customer}`.
    pub fn at_customer<F>(
        method: Method,
        path: &'static str,
        id: &'static str,
        summary: &'static str,
        needs: &'static [ForCustomer],
        answers: Shape,
        run: fn(Call<S>) -> F,
    ) -> Self
    where
        F: Future<Output = Result<Answer, Problem>> + Send + 'static,
    {
        let run = Box::new(move |call| -> Answering { Box::pin(run(call)) });
        let does = Does::AtCustomer(needs, run);
        Self::new(method, path, id, summary, answers, does)
    }

    pub fn me(id: &'static str, summary: &'static str, answers: Shape) -> Self {
        Self::new(Method::GET, "/me", id, summary, answers, Does::Me)
    }

    fn new(
        method: Method,
        path: &'static str,
        id: &'static str,
        summary: &'static str,
        answers: Shape,
        does: Does<S>,
    ) -> Self {
        Self {
            method,
            path,
            id,
            summary,
            more: "",
            parameters: Vec::new(),
            takes: None,
            longest: LONGEST_BODY,
            answers,
            at_a_desk: false,
            for_people: false,
            takes_picture: false,
            creates: false,
            versioned: false,
            needs_version: false,
            tells_version: false,
            in_lines: false,
            answers_nothing: false,
            does,
        }
    }

    pub fn more(self, more: &'static str) -> Self {
        Self { more, ..self }
    }

    pub fn takes<T: ToSchema>(self) -> Self {
        Self {
            takes: Some(Shape::of::<T>()),
            ..self
        }
    }

    pub fn longest(self, longest: usize) -> Self {
        Self { longest, ..self }
    }

    pub fn at_a_desk(self) -> Self {
        Self {
            at_a_desk: true,
            ..self
        }
    }

    pub fn takes_picture(self) -> Self {
        Self {
            takes_picture: true,
            ..self
        }
    }

    pub fn creates(self) -> Self {
        Self {
            creates: true,
            ..self
        }
    }

    pub fn versioned(self) -> Self {
        Self {
            versioned: true,
            ..self
        }
    }

    /// For what somebody answers for as they read it.
    pub fn at_a_version_only(self) -> Self {
        Self {
            versioned: true,
            needs_version: true,
            ..self
        }
    }

    pub fn tells_version(self) -> Self {
        Self {
            tells_version: true,
            ..self
        }
    }

    /// A list, with these ways to say which part of it.
    pub fn lists(self, filters: &[Parameter]) -> Self {
        Self {
            parameters: [filters, &[LIMIT, AFTER]].concat(),
            ..self
        }
    }

    /// What else can be said in the address, for what is not a list of pages.
    pub fn filtered(self, filters: &[Parameter]) -> Self {
        Self {
            parameters: filters.to_vec(),
            ..self
        }
    }

    /// It answers with a line of JSON for each of what it answers, and not with one of them.
    pub fn in_lines(self) -> Self {
        Self {
            in_lines: true,
            ..self
        }
    }

    /// It answers with no body, when it went well.
    pub fn answers_nothing(self) -> Self {
        Self {
            answers_nothing: true,
            ..self
        }
    }

    /// What only a person does. The handler turns agents away.
    pub fn for_people(self) -> Self {
        Self {
            for_people: true,
            ..self
        }
    }

    /// Whether a person may have to allow it when an agent asks: every change, because which is risky is
    /// judged by what it does. A file is only planned at a desk. An app's server, at its customers, waits
    /// for nobody.
    pub fn can_wait(&self) -> bool {
        self.method != Method::GET
            && !self.at_a_desk
            && !self.for_people
            && self.for_customer().is_none()
    }

    /// What it does at a customer. None for every route that knows nothing of customers.
    pub fn for_customer(&self) -> Option<&'static [ForCustomer]> {
        match self.does {
            Does::AtCustomer(needs, _) => Some(needs),
            Does::Me | Does::Inside(..) => None,
        }
    }

    /// The permission it needs of a role in the organization that the address names. None for `/me`, and for
    /// what [`Route::for_customer`] says of.
    pub fn needs(&self) -> Option<Permission> {
        match self.does {
            Does::Me | Does::AtCustomer(..) => None,
            Does::Inside(needs, _) => Some(needs),
        }
    }

    /// The whole path.
    pub fn whole_path(&self) -> String {
        match self.does {
            Does::Me => format!("/api/v1{}", self.path),
            Does::Inside(..) | Does::AtCustomer(..) => {
                format!("/api/v1/organizations/{{organization}}{}", self.path)
            }
        }
    }

    pub(crate) async fn answer(self: Arc<Self>, app: Arc<App<S>>, request: Request) -> Response {
        let keeps_marks = request.headers().contains_key(KEEPS_MARKS);
        let answer = match timeout(ANSWERED_WITHIN, self.run(&app, request)).await {
            Ok(Ok(answer)) => answer.into_response(),
            Ok(Err(problem)) => problem.into_response(),
            Err(_) => Problem {
                retry_after: Some(5),
                ..Problem::new(
                    Code::TookTooLong,
                    "This took longer than 15 seconds, so Hallkeep gave up on it. It may or may not have been done.",
                    "Look whether it was done before you send it again. With the same Idempotency-Key, sending it again is safe.",
                )
            }
            .into_response(),
        };
        if keeps_marks
            || answer
                .headers()
                .get(header::CONTENT_TYPE)
                .is_some_and(|kind| kind == LINES)
        {
            return answer;
        }
        // It is all there already, so this waits for nothing.
        let (parts, body) = answer.into_parts();
        match to_bytes(body, usize::MAX).await {
            Ok(body) => match str::from_utf8(&body) {
                Ok(text) => Response::from_parts(parts, Body::from(without_marks(text))),
                Err(_) => Response::from_parts(parts, Body::from(body)),
            },
            Err(error) => Problem::failed(error).into_response(),
        }
    }

    async fn run(&self, app: &App<S>, mut request: Request) -> Result<Answer, Problem> {
        let names = request.extract_parts::<Path<BTreeMap<String, String>>>();
        let Path(names) = names.await.map_err(|_| no_route())?;
        let (parts, body) = request.into_parts();
        let done = self.run_for(app, &names, parts, body).await;
        done.map_err(|problem| problem.with_less(&self.parameters).filled_in(&names))
    }

    /// The order matters: whoever may not do this learns nothing from what they sent.
    async fn run_for(
        &self,
        app: &App<S>,
        names: &BTreeMap<String, String>,
        parts: Parts,
        body: Body,
    ) -> Result<Answer, Problem> {
        let now = OffsetDateTime::now_utc();
        let issuer = app.issuer().await?;
        let caller = caller::find(app, &issuer, &parts, now).await?;
        let organization = names.get("organization").map_or("", String::as_str);
        let (by, run, at_customer) = match &self.does {
            Does::Me => {
                self.query(&parts)?;
                let body = parsed(&parts, &whole(body, self.longest).await?)?;
                Fields::of(body).done(Some(()))?;
                self.once(&parts, names, &Map::new())?;
                self.version(&parts)?;
                return me::me(&app.storage, caller, now).await;
            }
            Does::Inside(needs, run) => {
                let by = Caller::inside(caller, &app.storage, organization, now).await?;
                if !by.may(*needs) {
                    return Err(Problem::not_permitted(by.role(), *needs));
                }
                (by, run, None)
            }
            Does::AtCustomer(needs, run) => {
                // Said before anything of the organization or the customer is looked at.
                if matches!(caller, Caller::Person(_)) {
                    return Err(Problem::from(NotForCustomer::NotOfApp));
                }
                let by = Caller::inside(caller, &app.storage, organization, now).await?;
                let at = at_customer(&app.storage, &by, names, needs).await?;
                (by, run, Some(at))
            }
        };
        let query = self.query(&parts)?;
        let (parts, body, place) = if self.at_a_desk {
            // JSON takes many times more than its bytes, so it is read in a place.
            let sender = app.desks.making.line(&by)?;
            let body = whole(body, self.longest).await?;
            let place = app.desks.making.place_for(sender, &by).await?;
            let read = move || {
                let body = parsed(&parts, &body);
                (parts, body)
            };
            let (place, (parts, body)) = plans::apart(place, read).await?;
            (parts, body?, Some(place))
        } else {
            let is_file = self.takes_picture && is_picture(&parts);
            // A file is held to its own size before it is made into text.
            let longest = if is_file {
                picture::MOST_BYTES
            } else {
                self.longest
            };
            let bytes = whole(body, longest)
                .await
                .map_err(|problem| match is_file {
                    true => Problem {
                        fix: looks::to_do(picture::Refused::TooManyBytes).to_owned(),
                        ..problem
                    },
                    false => problem,
                })?;
            let body = match is_file {
                // From here on it is like any other body: also one that waits for a person.
                true => Map::from_iter([("picture".to_owned(), STANDARD.encode(&bytes).into())]),
                false => parsed(&parts, &bytes)?,
            };
            (parts, body, None)
        };
        if self.takes.is_none() {
            Fields::of(body.clone()).done(Some(()))?;
        }
        let once = self.once(&parts, names, &body)?;
        let version = self.version(&parts)?;
        let asks = matches!(by.actor(), Actor::Agent(_)) && self.can_wait();
        let request = asks.then(|| approvals::Request {
            route: self.id.to_owned(),
            names: names.clone(),
            query: query.clone(),
            body: body.clone(),
            once: once.clone(),
            version,
            asked_at: now,
            secret: None,
            new_id: None,
        });
        let secrets = Secrets::default();
        let new_id = NewId::default();
        let call = Call {
            storage: app.storage.clone(),
            ring: app.ring.clone(),
            post: app.post.clone(),
            saml: app.saml.clone(),
            draws: app.draws.clone(),
            records: app.records.clone(),
            provisioning: app.provisioning.clone(),
            tests: app.tests.clone(),
            by,
            exports: app.exports.clone(),
            desks: app.desks.clone(),
            place,
            issuer: issuer.clone(),
            names: names.clone(),
            query: Fields::of(query),
            body: Fields::of(body),
            once,
            version,
            now,
            asked_at: now,
            secrets: secrets.clone(),
            new_id: new_id.clone(),
            at_customer,
        };
        let is_person = matches!(call.by.actor(), Actor::Person(_));
        let for_them = move |problem: Problem| match is_person {
            true => problem.for_a_person(),
            false => problem,
        };
        if self.method == Method::GET {
            return run(call).await.map_err(for_them);
        }
        let by = call.by.clone();
        let warning = plans::warning(self.id, &call).await?;
        match (run(call).await, request) {
            // Whatever route forgets [`Secrets::door`]: no agent becomes a person by what it is answered.
            (Ok(answer), _)
                if answer.has_door
                    && matches!(by.actor(), Actor::Agent(_))
                    && !secrets.may_show_a_door() =>
            {
                Err(Problem::failed(
                    "an agent was about to be handed a link that lets somebody in",
                ))
            }
            (Ok(answer), _) => Ok(Answer { warning, ..answer }),
            (Err(problem), Some(mut request)) => {
                request.new_id = new_id.get();
                approvals::keep(app, &by, request, secrets, problem, &issuer).await
            }
            (Err(problem), None) => Err(for_them(problem)),
        }
    }

    /// Makes a change that waited, with what was sent then. The order is that of
    /// [`Route::run_for`], and all that it judged is judged again.
    pub(crate) async fn run_again(
        &self,
        app: &App<S>,
        storage: S,
        by: Acting,
        request: approvals::Request,
    ) -> Result<Answer, Problem> {
        let Does::Inside(needs, run) = &self.does else {
            return Err(no_route());
        };
        if !by.may(*needs) {
            return Err(Problem::not_permitted(by.role(), *needs));
        }
        let names = request.names.clone();
        let call = Call {
            storage,
            ring: app.ring.clone(),
            post: app.post.clone(),
            saml: app.saml.clone(),
            draws: app.draws.clone(),
            records: app.records.clone(),
            provisioning: app.provisioning.clone(),
            tests: app.tests.clone(),
            by,
            exports: app.exports.clone(),
            desks: app.desks.clone(),
            place: None,
            issuer: app.issuer().await?,
            names: request.names,
            query: Fields::of(request.query),
            body: Fields::of(request.body),
            once: request.once,
            version: request.version,
            now: OffsetDateTime::now_utc(),
            asked_at: request.asked_at,
            secrets: Secrets::made_before(request.secret),
            new_id: NewId::kept(request.new_id),
            at_customer: None,
        };
        let answer = run(call).await;
        answer.map_err(|problem| problem.with_less(&self.parameters).filled_in(&names))
    }

    /// The parameters, of which each is one that the route declares and is there once. One that can be there
    /// more often is a list.
    fn query(&self, parts: &Parts) -> Result<Map<String, Value>, Problem> {
        let (mut found, mut faults, mut count) = (Map::new(), Vec::new(), 0);
        let known: Vec<_> = self.parameters.iter().map(|one| one.name).collect();
        let query = parts.uri.query().unwrap_or_default();
        for (name, value) in form_urlencoded::parse(query.as_bytes()) {
            let is_list = |one: &Parameter| one.name == name && matches!(one.takes, Takes::Ids(_));
            if self.parameters.iter().any(is_list) {
                if let Value::Array(all) = found.entry(name).or_insert_with(|| json!([])) {
                    all.push(value.into());
                }
                continue;
            }
            let unknown = !known.contains(&name.as_ref());
            if !unknown
                && found
                    .insert(name.clone().into_owned(), value.into_owned().into())
                    .is_none()
            {
                continue;
            }
            count += 1;
            if faults.len() == MOST_FAULTS {
                continue;
            }
            faults.push(if unknown {
                unknown_field("parameter", &name, &known)
            } else {
                Fault::new(
                    name,
                    Code::FieldTwice,
                    "This parameter is there more than once.",
                    "Send it once.",
                )
            });
        }
        if faults.is_empty() {
            Ok(found)
        } else {
            Err(Problem::first_faults(faults, count))
        }
    }

    fn once(
        &self,
        parts: &Parts,
        names: &BTreeMap<String, String>,
        body: &Map<String, Value>,
    ) -> Result<Option<Once>, Problem> {
        const NAME: &str = "Idempotency-Key";
        let mut sent = parts.headers.get_all(NAME).into_iter();
        let Some(first) = sent.next() else {
            return Ok(None);
        };
        if !self.creates {
            return Err(Fault::new(
                NAME,
                Code::HeaderNotTaken,
                "Only what creates something is recognized by this header when it is sent again, and this is not. Nothing was done.",
                "Leave the header out. If you do not know whether an earlier try was done, look before you send it again.",
            )
            .into());
        }
        let key = first.to_str().ok().filter(|key| {
            (1..=LONGEST_ONCE).contains(&key.len())
                && key.bytes().all(|byte| byte.is_ascii_graphic())
        });
        let (Some(key), None) = (key, sent.next()) else {
            return Err(Fault::new(
                NAME,
                Code::ValueWrong,
                format!("This has to be there once, with 1 to {LONGEST_ONCE} letters, digits or signs, and no spaces."),
                "Make a random one for each new thing, such as a UUID.",
            )
            .into());
        };
        let place: Vec<_> = names
            .iter()
            .filter(|(name, _)| *name != "organization")
            .map(|(_, value)| value.as_str())
            .collect();
        let body = Value::Object(body.clone());
        Ok(Some(Once {
            key: key.to_owned(),
            request: format!("{} {} {body}", self.id, place.join("/")),
        }))
    }

    fn at_any_version(&self) -> Result<Option<i64>, Problem> {
        if self.needs_version {
            return Err(no_version());
        }
        Ok(None)
    }

    fn version(&self, parts: &Parts) -> Result<Option<i64>, Problem> {
        const NAME: &str = "If-Match";
        let mut sent = parts.headers.get_all(NAME).into_iter();
        let Some(first) = sent.next() else {
            return self.at_any_version();
        };
        if !self.versioned {
            return Err(Fault::new(
                NAME,
                Code::HeaderNotTaken,
                "This cannot be tied to a version. Nothing was done.",
                "Leave the header out. If it matters what is there now, read it first.",
            )
            .into());
        }
        let text = first.to_str().unwrap_or_default().trim();
        if text == "*" {
            return self.at_any_version();
        }
        let number = text.trim_start_matches("W/").trim_matches('"').parse();
        match (number, sent.next()) {
            (Ok(number), None) => Ok(Some(number)),
            _ => Err(Fault::new(
                NAME,
                Code::ValueWrong,
                "This is not a version.",
                "Give the \"version\" of what you read, in quotes, such as If-Match: \"3\".",
            )
            .into()),
        }
    }
}

/// It is done only to what somebody has read.
pub fn no_version() -> Problem {
    Fault::new(
        "If-Match",
        Code::FieldMissing,
        "This header has to name the version that you read, since you answer for it as it is. Nothing was done.",
        "Read it first, look at what it says, and send its \"version\" in quotes, such as If-Match: \"3\".",
    )
    .into()
}

pub fn no_route() -> Problem {
    Problem::new(
        Code::RouteNotFound,
        "There is nothing at this address. It does not mean that what you look for is not there.",
        "Compare the address with the description at /api/openapi.json. Most begin with /api/v1/organizations/ and the short name of the organization, which GET /api/v1/me gives.",
    )
}

async fn whole(body: Body, longest: usize) -> Result<Bytes, Problem> {
    to_bytes(body, longest).await.map_err(|_| {
        Problem::new(
            Code::BodyTooLong,
            format!(
                "The body is longer than {} KiB, or it ended too early. Nothing was changed.",
                longest / 1024
            ),
            "Send less at once.",
        )
    })
}

/// The kinds of picture that can be sent as they are.
pub const PICTURES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

/// Whether the body says that it is a picture, of whatever kind: what it is instead of one that is taken is
/// told from how it begins, and said as of any other. No page of another site can send one without asking
/// first, as with JSON.
fn is_picture(parts: &Parts) -> bool {
    let kind = parts.headers.get(header::CONTENT_TYPE);
    let kind = kind.and_then(|kind| kind.to_str().ok()).unwrap_or_default();
    let whole = kind.split_once('/');
    whole.is_some_and(|(kind, _)| kind.trim().eq_ignore_ascii_case("image"))
}

/// The object in the body. An empty body is an empty object, of which each field is then missing.
fn parsed(parts: &Parts, bytes: &[u8]) -> Result<Map<String, Value>, Problem> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Map::new());
    }
    let kind = parts.headers.get(header::CONTENT_TYPE);
    let kind = kind.and_then(|kind| kind.to_str().ok()).unwrap_or_default();
    let kind = kind.split(';').next().unwrap_or_default().trim();
    let json = ["application/json", "application/merge-patch+json"];
    if !json.iter().any(|json| kind.eq_ignore_ascii_case(json)) {
        return Err(Problem::new(
            Code::ContentTypeWrong,
            "The request does not say that its body is JSON. Nothing was changed.",
            "Send the body as JSON, with the header \"Content-Type: application/json\".",
        ));
    }
    if json_takes(bytes) > MOST_TAKEN {
        return Err(Problem::new(
            Code::BodyTooLong,
            format!(
                "There are too many objects and values in the body: they would take more than {} KiB once they are read. Nothing was changed.",
                MOST_TAKEN / 1024
            ),
            "Send less at once.",
        ));
    }
    match json::read(bytes) {
        Ok((Value::Object(sent), twice)) if twice.count == 0 => Ok(sent),
        Ok((Value::Object(_), twice)) => {
            let fault = |name: &String| {
                Fault::new(
                    shortened(name),
                    Code::FieldTwice,
                    "This field is there more than once, so it is not clear which one counts.",
                    "Send it once.",
                )
            };
            let faults = twice.names.iter().map(fault).collect();
            Err(Problem::first_faults(faults, twice.count))
        }
        Ok(_) => Err(Problem::new(
            Code::BodyUnreadable,
            "The body is JSON, and not an object. Nothing was changed.",
            "Send an object, in curly brackets.",
        )),
        // Its words name a place, and nothing of what was sent.
        Err(error) => Err(Problem::new(
            Code::BodyUnreadable,
            format!(
                "The body stops being JSON at line {}, column {}. Nothing was changed.",
                error.line(),
                error.column()
            ),
            "Correct it there. A quote inside text is written \\\", and there is no comma after the last field.",
        )),
    }
}

/// A request that may be done, as a handler gets it.
pub struct Call<S> {
    pub storage: S,
    /// For what is kept sealed, such as the password of a mail server.
    pub ring: Arc<KeyRing>,
    pub post: Arc<dyn Postbox>,
    pub saml: Arc<dyn SamlSetup>,
    pub draws: Arc<dyn DrawsPreview>,
    pub records: Arc<dyn ReadsRecords>,
    pub provisioning: Arc<dyn AppSetup>,
    pub tests: Arc<Tests>,
    pub by: Acting,
    pub exports: Arc<Exports>,
    pub desks: Arc<plans::Desks>,
    /// Where the work on a configuration file is done, for a route that takes one.
    pub place: Option<plans::Place>,
    pub issuer: Arc<str>,
    pub names: BTreeMap<String, String>,
    pub query: Fields,
    pub body: Fields,
    pub once: Option<Once>,
    /// The version that the change was made for.
    pub version: Option<i64>,
    pub now: OffsetDateTime,
    /// When it was asked for, which is now unless it waited for a person's word. What is said in days is
    /// counted from here, so that it is what they were shown.
    pub asked_at: OffsetDateTime,
    /// What is made here and shown once.
    pub secrets: Secrets,
    /// The id of what is made here, where whoever is asked about it is shown it.
    pub new_id: NewId,
    /// The app's key at its customer, for a route of [`Route::at_customer`].
    at_customer: Option<ActingForApp>,
}

impl<S> Call<S> {
    pub fn at_customer(&self) -> Result<&ActingForApp, Problem> {
        let missing = || Problem::failed("this route is not one at a customer");
        self.at_customer.as_ref().ok_or_else(missing)
    }

    /// Whether the app's own key asks, at a customer that knows nothing of whoever holds it.
    pub fn is_by_app(&self) -> bool {
        self.at_customer.is_some()
    }
}

/// The id of the one thing that a request makes. It is kept with a request that waits for a person, so that
/// their yes makes the one that they were shown.
#[derive(Clone, Default)]
pub struct NewId(Arc<Mutex<Option<Uuid>>>);

impl NewId {
    fn kept(id: Option<Uuid>) -> Self {
        Self(Arc::new(Mutex::new(id)))
    }

    /// The one that was kept, and otherwise `fresh`, which is kept from now on.
    pub fn or(&self, fresh: Uuid) -> Uuid {
        *self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(fresh)
    }

    fn get(&self) -> Option<Uuid> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<S> Call<S> {
    /// What stands in the address in the place of this name.
    pub fn name(&self, name: &str) -> &str {
        self.names.get(name).map_or("", String::as_str)
    }

    /// The organization as the caller wrote it in the address.
    pub fn organization(&self) -> &str {
        self.name("organization")
    }

    /// What the address names, by its id or its short name.
    pub fn reference<I>(
        &self,
        name: &str,
        id: fn(Uuid) -> I,
        thing: Thing,
    ) -> Result<Ref<I>, Problem> {
        rules::reference(self.name(name), id).ok_or_else(|| Problem::not_found(thing))
    }

    /// What the address names, by its id alone.
    pub fn id<I>(&self, name: &str, id: fn(Uuid) -> I, thing: Thing) -> Result<I, Problem> {
        let uuid = rules::uuid(self.name(name));
        uuid.map(id).ok_or_else(|| Problem::not_found(thing))
    }
}

/// Lets the app's key in at the customer that the address names, or says why not. The order is that in which
/// each refusal tells nothing to whoever may not learn it.
async fn at_customer<S: Storage>(
    storage: &S,
    by: &Acting,
    names: &BTreeMap<String, String>,
    needs: &[ForCustomer],
) -> Result<ActingForApp, Problem> {
    let name = |one: &str| names.get(one).map_or("", String::as_str);
    let Through::Key(key) = by.through() else {
        return Err(Problem::from(NotForCustomer::NotOfApp));
    };
    let app = rules::reference(name("app"), AppId::from_uuid);
    let named = match app {
        Some(app) => {
            let owner = by.organization();
            let found = storage.app_the_key_names(owner, key, &app);
            found.await.map_err(caller::failed)?
        }
        None => None,
    };
    let app = named.ok_or_else(|| Problem::from(NotForCustomer::NotOfApp))?;
    let customer = rules::uuid(name("customer")).map(OrganizationId::from_uuid);
    let customer = customer.ok_or_else(|| Problem::from(NotForCustomer::NoCustomer))?;
    let at = let_in_at_customer(storage, by, app, customer)
        .await
        .map_err(caller::failed)??;
    if let Some(what) = needs.iter().find(|what| !at.may(**what)) {
        return Err(Problem::not_permitted(by.role(), what.needs()));
    }
    Ok(at)
}

/// Which part of a list was asked for.
pub fn page<I>(query: &mut Fields, id: fn(Uuid) -> I) -> Page<I> {
    let after = query.may("after", |value| {
        let after = value.as_str().and_then(rules::uuid);
        after.map_or_else(
            || {
                wrong(
                    "This is not where a list can go on.",
                    "Give \"next\" from the answer before, as it is. Leave it out to begin.",
                )
            },
            |uuid| Ok(id(uuid)),
        )
    });
    Page {
        after,
        limit: limit(query),
    }
}

pub fn limit(query: &mut Fields) -> u16 {
    let limit = query.may("limit", |value| {
        let limit = value.as_str().and_then(|text| text.parse().ok());
        limit
            .filter(|limit| (1..=HIGHEST_LIMIT).contains(limit))
            .map_or_else(
                || {
                    wrong(
                        format!("This has to be a number from 1 to {HIGHEST_LIMIT}."),
                        "Give one of those. For more, go on with \"after\".",
                    )
                },
                Ok,
            )
    });
    limit.unwrap_or(USUAL_LIMIT)
}

/// An id in a parameter or a body. `from` is where to find one.
pub fn an_id<I>(value: &Value, id: fn(Uuid) -> I, from: &str) -> Read<I> {
    let uuid = crate::fields::text(value).map(rules::uuid)?;
    uuid.map_or_else(
        || {
            wrong(
                "This is not an id.",
                format!("Give the \"id\" from {from}."),
            )
        },
        |uuid| Ok(id(uuid)),
    )
}

/// What a list is searched by.
pub const SEARCH: Parameter = Parameter {
    name: "search",
    what: "Only what is called something like this. Every word has to be somewhere in the short name or the title, in capitals or not.",
    example: "graf",
    takes: Takes::Text,
};

pub fn search(query: &mut Fields) -> Option<Words> {
    query.may("search", |value| {
        let words = crate::fields::text(value)?;
        if words.contains('\0') || words.trim().is_empty() {
            return wrong(
                "There is nothing in this to look for.",
                "Give a part of what it is called, or leave this out to see all of them.",
            );
        }
        if words.chars().count() > LONGEST_SEARCH {
            return wrong(
                format!("This is longer than {LONGEST_SEARCH} characters."),
                "Give a part of what it is called.",
            );
        }
        Ok(Words(words.split_whitespace().map(str::to_owned).collect()))
    })
}

/// The same for a list that is sorted by name. Where it goes on is made of what the last one was sorted by,
/// which whoever reads `next` has read already. It is packed so that nobody takes it apart.
pub fn page_by_name(query: &mut Fields) -> Page<ByName> {
    let after = query.may("after", |value| {
        value.as_str().and_then(unpacked).map_or_else(
            || {
                wrong(
                    "This is not where this list can go on.",
                    "Give \"next\" from the answer before, as it is. Leave it out to begin.",
                )
            },
            Ok,
        )
    });
    Page {
        after,
        limit: limit(query),
    }
}

pub fn packed(at: &ByName) -> String {
    URL_SAFE_NO_PAD.encode(json!([at.name, at.address, at.id]).to_string())
}

fn unpacked(text: &str) -> Option<ByName> {
    let read = URL_SAFE_NO_PAD.decode(text).ok()?;
    let (name, address, id): (String, String, Uuid) = serde_json::from_slice(&read).ok()?;
    // The database takes no text with one.
    let is_text = !name.contains('\0') && !address.contains('\0');
    is_text.then_some(ByName { name, address, id })
}

/// An id or a short name in a parameter or a body.
pub fn a_reference<I>(value: &Value, id: fn(Uuid) -> I) -> Read<Ref<I>> {
    let read = crate::fields::text(value).map(|text| rules::reference(text, id))?;
    read.map_or_else(
        || {
            wrong(
                "This is neither an id nor a short name.",
                "Give one of the two, as the list of them shows it. A title is not a name.",
            )
        },
        Ok,
    )
}

/// A line of JSON after the other.
pub const LINES: &str = "application/x-ndjson";

/// What a route answers when all went well.
pub struct Answer {
    status: StatusCode,
    kind: &'static str,
    body: Result<Body, serde_json::Error>,
    version: Option<i64>,
    /// Whether the same request had done it before.
    before: bool,
    /// That a file sets what was changed here, so that it has to be changed there too.
    warning: Option<HeaderValue>,
    /// Whether it holds something that lets somebody in.
    has_door: bool,
}

impl Answer {
    /// It went well, and there is nothing to show of it.
    pub fn nothing() -> Self {
        Self {
            status: StatusCode::NO_CONTENT,
            kind: "application/json",
            has_door: false,
            body: Ok(Body::empty()),
            version: None,
            before: false,
            warning: None,
        }
    }

    pub fn of(shown: &impl Serialize) -> Self {
        let body = serde_json::to_string(shown);
        Self {
            status: StatusCode::OK,
            kind: "application/json",
            has_door: body.as_deref().is_ok_and(TokenKind::lets_in_with),
            body: body.map(Body::from),
            version: None,
            before: false,
            warning: None,
        }
    }

    /// Lines of JSON, as they come. When something goes wrong in the middle, the connection is cut:
    /// whoever reads it has to see that it is not whole.
    pub fn lines(lines: Body) -> Self {
        Self {
            status: StatusCode::OK,
            kind: LINES,
            body: Ok(lines),
            version: None,
            before: false,
            warning: None,
            has_door: false,
        }
    }

    /// Nothing is done yet, and it is not for whoever asked to do anything about that.
    pub fn waits(shown: &impl Serialize) -> Self {
        Self {
            status: StatusCode::ACCEPTED,
            ..Self::of(shown)
        }
    }

    /// Something was created, now or by the same request before.
    pub fn made(shown: &impl Serialize, before: bool) -> Self {
        let status = if before {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        };
        Self {
            status,
            before,
            ..Self::of(shown)
        }
    }

    pub fn at_version(self, version: i64) -> Self {
        Self {
            version: Some(version),
            ..self
        }
    }
}

impl IntoResponse for Answer {
    fn into_response(self) -> Response {
        let body = match self.body {
            Ok(body) => body,
            Err(error) => return Problem::failed(error).into_response(),
        };
        let mut response = (self.status, body).into_response();
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(self.kind));
        if let Some(version) = self.version
            && let Ok(version) = HeaderValue::from_str(&format!("\"{version}\""))
        {
            headers.insert(header::ETAG, version);
        }
        if self.before {
            headers.insert("idempotent-replay", HeaderValue::from_static("true"));
        }
        if let Some(warning) = self.warning {
            headers.insert("hallkeep-warning", warning);
        }
        response
    }
}
