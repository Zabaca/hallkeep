//! The description of the API for programs, in OpenAPI, made from the routes themselves.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use utoipa::openapi::{RefOr, Schema};
use utoipa::{PartialSchema, ToSchema};

use crate::approvals::WaitsShown;
use crate::problem::{Code, ProblemShown, name_of};
use crate::route::{LINES, PICTURES, Route, Takes};
use crate::shown::{List, SortedList};
use crate::{Storage, names, table};

/// What a body looks like.
#[derive(Clone)]
pub struct Shape {
    name: String,
    /// It, and all that it is made of, by their names.
    all: BTreeMap<String, Value>,
}

impl Shape {
    pub fn of<T: ToSchema>() -> Self {
        let mut all: Vec<(String, RefOr<Schema>)> = Vec::new();
        T::schemas(&mut all);
        let name = T::name().into_owned();
        all.push((name.clone(), <T as PartialSchema>::schema()));
        let as_json = |(name, schema)| (name, serde_json::to_value(schema).unwrap_or_default());
        Self {
            name,
            all: all.into_iter().map(as_json).collect(),
        }
    }

    /// A list of these. Each kind of list has a name of its own.
    pub fn list_of<T: ToSchema>() -> Self {
        Self::listing::<T, List<T>>()
    }

    /// The same for one that is sorted by name.
    pub fn sorted_list_of<T: ToSchema>() -> Self {
        Self::listing::<T, SortedList<T>>()
    }

    fn listing<T: ToSchema, L: ToSchema>() -> Self {
        let mut list = Self::of::<L>();
        let whole = list.all.remove(&list.name).unwrap_or_default();
        list.name = format!("{}List", T::name());
        list.all.insert(list.name.clone(), whole);
        list.all.extend(Self::of::<T>().all);
        list
    }

    fn reference(&self) -> Value {
        json!({ "$ref": format!("#/components/schemas/{}", self.name) })
    }
}

/// An example of a schema: its own, or one put together from those of its fields.
fn example(schema: &Value, all: &BTreeMap<String, Value>) -> Value {
    if let Some(example) = schema.get("example") {
        return example.clone();
    }
    if let Some(name) = schema.get("$ref").and_then(Value::as_str) {
        let name = name.rsplit('/').next().unwrap_or(name);
        return all.get(name).map_or(Value::Null, |one| example(one, all));
    }
    if let Some(parts) = schema.get("allOf").and_then(Value::as_array) {
        let parts = parts.iter().map(|part| example(part, all));
        let fields = parts.filter_map(|part| part.as_object().cloned()).flatten();
        return Value::Object(fields.collect());
    }
    // What may be null is shown as it is when it is not.
    if let Some(ways) = schema.get("oneOf").and_then(Value::as_array) {
        let way = ways
            .iter()
            .find(|way| way.get("type") != Some(&json!("null")));
        return way.map_or(Value::Null, |way| example(way, all));
    }
    if let Some(items) = schema.get("items") {
        return json!([example(items, all)]);
    }
    if let Some(fields) = schema.get("properties").and_then(Value::as_object) {
        let fields = fields.iter();
        let fields = fields.map(|(name, field)| (name.clone(), example(field, all)));
        return Value::Object(fields.collect());
    }
    if let Some(first) = schema.get("enum").and_then(|all| all.get(0)) {
        return first.clone();
    }
    Value::Null
}

/// What a name in the path stands for.
fn what_is(name: &str) -> &'static str {
    match name {
        "organization" => "The organization's id or its short name. `GET /api/v1/me` lists them.",
        "app" => "The app's id or its short name.",
        "group" => "The group's id or its short name.",
        "person" => "The person's id, from the list of people.",
        "access" => "The id of the access, from the list of access.",
        "key" => "The key's id, from the list of keys. It is not the key itself.",
        other => names()
            .find(|(name, _)| *name == other)
            .map_or("", |(_, what)| what),
    }
}

fn parameters<S: Storage>(route: &Route<S>) -> Vec<Value> {
    let mut all = Vec::new();
    let path = route.whole_path();
    for part in path.split('/') {
        if let Some(name) = part
            .strip_prefix('{')
            .and_then(|part| part.strip_suffix('}'))
        {
            all.push(json!({
                "name": name, "in": "path", "required": true,
                "description": what_is(name), "schema": { "type": "string" },
            }));
        }
    }
    for one in &route.parameters {
        // A number and a switch are written without quotes.
        let example = match one.takes {
            Takes::Number(..) | Takes::Flag => serde_json::from_str(one.example).ok(),
            Takes::Ids(_) => Some(json!([one.example])),
            _ => None,
        };
        all.push(json!({
            "name": one.name, "in": "query", "required": false,
            "description": one.what, "example": example.unwrap_or(json!(one.example)),
            "schema": what_it_takes(one.takes),
        }));
    }
    let mut header = |name: &str, required: bool, what: &str, example: &str| {
        all.push(json!({
            "name": name, "in": "header", "required": required,
            "description": what, "example": example, "schema": { "type": "string" },
        }));
    };
    if route.creates {
        header(
            "Idempotency-Key",
            false,
            "Up to 200 letters, digits or signs, new for each new thing. Sending the same request again with the same key within a day creates nothing more, and answers with what was created, the header `Idempotent-Replay: true`, and no secret.",
            "6f1c1f9e-2f0b-4a53-9a52-0a4c8f3b7a11",
        );
    }
    if route.versioned {
        header(
            "If-Match",
            route.needs_version,
            "The `version` that you read, in quotes, as `ETag` has it. When it has been changed since, nothing happens and the answer is `version_old`. Send back a number that an answer gave you, also for what you just made: a first one is mostly not 1.",
            "\"3\"",
        );
    }
    all
}

fn what_it_takes(takes: Takes) -> Value {
    match takes {
        Takes::Text => json!({ "type": "string" }),
        Takes::Id => json!({ "type": "string", "format": "uuid" }),
        Takes::Ids(most) => json!({
            "type": "array", "maxItems": most, "items": { "type": "string", "format": "uuid" },
        }),
        Takes::Time => json!({ "type": "string", "format": "date-time" }),
        Takes::Flag => json!({ "type": "boolean" }),
        Takes::Number(from, to) => json!({ "type": "integer", "minimum": from, "maximum": to }),
        Takes::OneOf(all) => json!({ "type": "string", "enum": all }),
    }
}

fn operation<S: Storage>(route: &Route<S>) -> Value {
    let needs = match (route.needs(), route.for_customer()) {
        (Some(needs), _) => format!("Needs the permission `{}`.", name_of(needs)),
        (None, Some(needs)) => {
            let needs = needs
                .iter()
                .map(|what| format!("`{}`", name_of(what.needs())));
            let needs: Vec<_> = needs.collect();
            format!(
                "Needs a key of the app's organization that names the app, whose role has the permission {}.",
                needs.join(" and ")
            )
        }
        (None, None) => "Needs no permission, only a key or a session.".to_owned(),
    };
    let more = if route.more.is_empty() {
        needs
    } else {
        format!("{} {needs}", route.more)
    };
    let body = |shape: &Shape| {
        let example = example(&shape.reference(), &shape.all);
        json!({ "application/json": { "schema": shape.reference(), "example": example } })
    };
    let mut answers = Map::new();
    let good = |what: &str, mut headers: Map<String, Value>| {
        if route.tells_version {
            let etag = json!({
                "description": "The `version` in the answer, in quotes, for `If-Match`.",
                "required": true, "schema": { "type": "string" }, "example": "\"3\"",
            });
            headers.insert("ETag".to_owned(), etag);
        }
        let mut content = body(&route.answers);
        if route.in_lines {
            content = json!({ LINES: content.get("application/json") });
        }
        json!({ "description": what, "headers": headers, "content": content })
    };
    if route.creates {
        answers.insert("201".to_owned(), good("It was created.", Map::new()));
        let replay = json!({
            "description": "Says that this was done before.",
            "required": true, "schema": { "type": "string", "enum": ["true"] }, "example": "true",
        });
        let before = good(
            "The same request created it before. Nothing was done this time.",
            Map::from_iter([("Idempotent-Replay".to_owned(), replay)]),
        );
        answers.insert("200".to_owned(), before);
    } else if route.answers_nothing {
        let gone = json!({ "description": "It was done. There is nothing to show of it." });
        answers.insert("204".to_owned(), gone);
    } else {
        answers.insert("200".to_owned(), good("It went well.", Map::new()));
    }
    if route.can_wait() {
        let waits = Shape::of::<WaitsShown>();
        let example = example(&waits.reference(), &waits.all);
        let content =
            json!({ "application/json": { "schema": waits.reference(), "example": example } });
        answers.insert(
            "202".to_owned(),
            json!({
                "description": "Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again.",
                "content": content,
            }),
        );
    }
    answers.insert(
        "default".to_owned(),
        json!({ "$ref": "#/components/responses/Problem" }),
    );
    let mut operation = json!({
        "operationId": route.id,
        "summary": route.summary,
        "description": more,
        "parameters": parameters(route),
        "responses": answers,
    });
    if let (Some(takes), Some(fields)) = (&route.takes, operation.as_object_mut()) {
        let mut content = body(takes);
        if route.takes_picture
            && let Some(kinds) = content.as_object_mut()
        {
            for kind in PICTURES {
                let file = json!({ "schema": { "type": "string", "format": "binary" } });
                kinds.insert(kind.to_owned(), file);
            }
        }
        let sent = json!({ "required": true, "content": content });
        fields.insert("requestBody".to_owned(), sent);
    }
    operation
}

const ABOUT: &str = "Everything that can be done in Hallkeep can be done here.

**Who calls.** Send a key as `Authorization: Bearer hk_key_...`. It belongs to one organization, and `GET /api/v1/me` says which, and what it may do.

**When something is wrong**, the answer is `application/problem+json`. Decide by its `code`. `fix` says what to do, and `faults` names every field that is wrong, all at once. A field or a parameter that does not exist is refused, never passed over.

**Not there.** What belongs to another organization is answered exactly as what does not exist.

**Names.** Groups and apps have a short name, which can be used wherever their id can. People, access and keys go by their id.

**Lists** give up to 200 at a time. While `next` is not null there are more: send it as `after`.

**Sending twice.** What creates something takes an `Idempotency-Key`, and a change to what has a `version` takes `If-Match`. Where one of these headers means nothing it is refused.

**When an agent asks for something risky**, such as making someone an admin, the answer is 202 with `waits_for_approval`. It is no error. Nothing is changed until a person allows it on the page in `approval.page`, and `GET /api/v1/organizations/{organization}/approvals/{approval}` says what has become of it. A person who does the same needs a sign-in from the last 15 minutes, or the answer is `sign_in_again`.

**How fast.** A key may send 100 requests at once and 10 a second after that. Beyond that the answer is `too_many_requests`, with `Retry-After`.";

/// The whole description.
pub fn description<S: Storage>() -> Value {
    let problem = Shape::of::<ProblemShown>();
    let mut paths: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut schemas = problem.all.clone();
    schemas.extend(Shape::of::<WaitsShown>().all);
    for route in table::<S>() {
        let method = route.method.as_str().to_lowercase();
        let path = paths.entry(route.whole_path()).or_default();
        path.insert(method, operation(&route));
        schemas.extend(route.answers.all);
        schemas.extend(route.takes.into_iter().flat_map(|shape| shape.all));
    }
    let codes: Vec<_> = Code::ALL
        .iter()
        .map(|code| {
            let status = code.status().as_u16();
            format!("| `{}` | {status} | {} |", code.as_str(), code.title())
        })
        .collect();
    let codes = format!(
        "Something was not done.\n\n| code | status | |\n|---|---|---|\n{}",
        codes.join("\n")
    );
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Hallkeep",
            "version": "v1",
            "description": ABOUT,
            "license": { "name": "Apache-2.0", "identifier": "Apache-2.0" },
        },
        "security": [{ "key": [] }, { "session": [] }],
        "paths": paths,
        "components": {
            "schemas": schemas,
            "responses": {
                "Problem": {
                    "description": codes,
                    "headers": { "Retry-After": {
                        "description": "After how many seconds to try again, where waiting helps.",
                        "schema": { "type": "integer", "minimum": 1 }, "example": 1,
                    } },
                    "content": { "application/problem+json": {
                        "schema": problem.reference(),
                        "example": example(&problem.reference(), &problem.all),
                    } },
                },
            },
            "securitySchemes": {
                "key": {
                    "type": "http", "scheme": "bearer",
                    "description": "A key of an agent, which begins with `hk_key_`.",
                },
                "session": {
                    "type": "apiKey", "in": "cookie", "name": "__Host-hk_session",
                    "description": "The console's own session. A change also needs an `Origin` that is Hallkeep's own address.",
                },
            },
        },
    })
}
