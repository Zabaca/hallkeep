//! Who may open which app: access that was given to a person or to a group.

use axum::http::Method;
use hallkeep_core::{
    AccessId, AppId, Grant, GrantFilter, GroupId, Holder, Made, MembershipId, Permission, Ref,
    RoleId, Thing,
};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{text, wrong};
use crate::groups::PEOPLE;
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Parameter, Route, Takes, a_reference, an_id, page};
use crate::shown::{List, Short, Who};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/access",
            "list_access",
            "Lists the access that was given, to people and to groups.",
            Permission::Read,
            Shape::list_of::<Access>(),
            list,
        )
        .more("Someone can open an app through a group too. Who can open an app in the end, and what someone can open, have lists of their own: \"apps/{app}/people\" and \"people/{person}/apps\".")
        .lists(&[
            Parameter {
                name: "app",
                what: "Only to this app. Its id or its short name.",
                example: "grafana-prod",
                takes: Takes::Text,
            },
            Parameter {
                name: "person",
                what: "Only what was given to this person directly, and not to their groups. Their id.",
                example: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                takes: Takes::Id,
            },
            Parameter {
                name: "group",
                what: "Only what was given to this group. Its id or its short name.",
                example: "staff",
                takes: Takes::Text,
            },
            Parameter {
                name: "given_to",
                what: "Only what was given to groups, whichever they are, or only what was given to people directly.",
                example: "group",
                takes: Takes::OneOf(&["person", "group"]),
            },
        ]),
        Route::inside(
            Method::POST,
            "/access",
            "grant_access",
            "Lets a person or everyone in a group open an app.",
            Permission::ManageAccess,
            Shape::of::<AccessGiven>(),
            grant,
        )
        .more("The app can be one of another organization that is open to this one. With a role, the app is told that they have it. To change the role of access that was given, remove it and give it again.")
        .takes::<AccessToGrant>()
        .creates(),
        Route::inside(
            Method::DELETE,
            "/access/{access}",
            "remove_access",
            "Takes away access that was given.",
            Permission::ManageAccess,
            Shape::of::<Access>(),
            remove,
        )
        .more("Someone who was also given access in another way, such as through a group, keeps that. An app with SAML is told nothing: whoever is in it stays in until it ends that itself. The answer is what was taken away."),
    ]
}

/// Access to an app, as it was given.
#[derive(Serialize, ToSchema)]
pub struct Access {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    app: Short,
    /// Whether the app is turned on. While it is not, this access opens nothing.
    #[schema(example = true)]
    app_enabled: bool,
    /// Whom it was given to. Null when that is a group.
    #[schema(required = true)]
    person: Option<Who>,
    /// Which group it was given to. Null when that is a person.
    #[schema(required = true)]
    group: Option<Short>,
    /// What it makes them in the app. Null when it says nothing about that.
    #[schema(required = true, example = json!(null))]
    role: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
}

impl From<Grant> for Access {
    fn from(grant: Grant) -> Self {
        let (person, group) = match grant.to {
            Holder::Person(person) => (Some(Who::of(person, MembershipId::as_uuid)), None),
            Holder::Group(group) => (None, Some(Short::of(group, GroupId::as_uuid))),
        };
        Self {
            id: grant.id.as_uuid(),
            app: Short::of(grant.app, AppId::as_uuid),
            app_enabled: grant.app_enabled,
            person,
            group,
            role: grant.role,
            created_at: grant.created_at,
        }
    }
}

/// Access to give, to either a person or a group.
#[derive(ToSchema)]
#[schema(example = json!({ "app": "grafana-prod", "group": "staff" }))]
#[allow(dead_code, reason = "it describes what `grant` reads")]
pub struct AccessToGrant {
    /// The app's id or its short name.
    app: String,
    /// The person's id, from the list of people. Leave it out for a group.
    #[schema(nullable = false)]
    person: Option<Uuid>,
    /// The group's id or its short name. Leave it out for a person.
    #[schema(nullable = false)]
    group: Option<String>,
    /// What it makes them in the app: the id or the short name of one of the app's own roles. Leave
    /// it out when the app has none, or decides that itself.
    #[schema(nullable = false)]
    role: Option<String>,
}

/// Says which field named what is not there.
pub fn at_its_field(problem: Problem) -> Problem {
    match problem.code {
        Code::AppNotFound => problem.at("app"),
        Code::PersonNotFound => problem.at("person"),
        Code::GroupNotFound => problem.at("group"),
        Code::RoleNotFound => problem.at("role"),
        _ => problem,
    }
}

/// Those of this organization who may open an app that needs a first and a last name, and lack one. They
/// are let in all the same: what happens then is for the app to decide. Each is given theirs with
/// `PATCH` on `people/{person}`.
#[derive(Serialize, ToSchema)]
pub struct LackingNames {
    /// How many there are. Only people of this organization are counted and named, also for an app that
    /// is open to others.
    #[schema(example = 1)]
    total: u64,
    /// The first of them by name, at most 20.
    people: Vec<Who>,
}

/// Who here lacks a name that the app needs, and whether that could not be looked up. It is said beside an
/// answer, which stands without it: so no list is not the same as nobody.
pub(crate) async fn lacking_names<S: Storage>(
    call: &Call<S>,
    app: AppId,
) -> (Option<LackingNames>, bool) {
    match call.storage.lacking_names(&call.by, app).await {
        Ok(lacking) => {
            let told = lacking.map(|lacking| LackingNames {
                total: lacking.total,
                people: lacking
                    .first
                    .into_iter()
                    .map(|person| Who::of(person, MembershipId::as_uuid))
                    .collect(),
            });
            (told, false)
        }
        Err(error) => {
            tracing::warn!(code = "lacking_names_not_read", %error, "Who lacks a first or a last name could not be looked up, and the answer says so.");
            (None, true)
        }
    }
}

/// Access that was just given.
#[derive(Serialize, ToSchema)]
pub struct AccessGiven {
    #[serde(flatten)]
    access: Access,
    /// Who here lacks a first or a last name that the app needs, of all who may open it. Null when it
    /// needs none, when nobody lacks one, and when `lacking_names_not_looked_up` is true.
    #[schema(required = true)]
    lacking_names: Option<LackingNames>,
    /// Who lacks one could not be looked up. So the answer says neither that somebody does nor that
    /// nobody does.
    #[schema(example = false)]
    lacking_names_not_looked_up: bool,
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page(&mut query, AccessId::from_uuid);
    let app = query.may("app", |value| a_reference(value, AppId::from_uuid));
    let person = query.may("person", |value| {
        an_id(value, MembershipId::from_uuid, PEOPLE)
    });
    let group = query.may("group", |value| a_reference(value, GroupId::from_uuid));
    let given_to = query.may("given_to", |value| match text(value)? {
        "person" => Ok(Holder::Person(())),
        "group" => Ok(Holder::Group(())),
        _ => wrong(
            "Access is given to people and to groups, and to nothing else.",
            "Give person or group.",
        ),
    });
    let other = match given_to {
        Some(Holder::Person(())) if group.is_some() => Some("group"),
        Some(Holder::Group(())) if person.is_some() => Some("person"),
        _ => None,
    };
    if let Some(other) = other {
        query.fault(
            "given_to",
            &format!("This leaves out all that \"{other}\" asks for, so nothing could fit both."),
            &format!("Leave out this or \"{other}\"."),
        );
    }
    query.done(Some(()))?;
    let (storage, by) = (&call.storage, &call.by);
    let not_there = |error: S::Error| at_its_field(failed(error));
    // An empty list would say that nobody has access, when the name was wrong.
    let app = match app {
        Some(app) => Some(storage.app_here(by, &app).await.map_err(not_there)?.id),
        None => None,
    };
    let person = match person {
        Some(person) => Some(storage.person(by, person).await.map_err(not_there)?.id),
        None => None,
    };
    let group = match group {
        Some(group) => Some(storage.group(by, &group).await.map_err(not_there)?.id),
        None => None,
    };
    let filter = GrantFilter {
        app,
        person,
        group,
        given_to,
    };
    let grants = storage.grants(by, &filter, page).await.map_err(failed)?;
    let grants = List::of(grants, |one| one.id.as_uuid(), Access::from);
    Ok(Answer::of(&grants))
}

async fn grant<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let app = body.need("app", "\"grafana-prod\"", |value| {
        a_reference(value, AppId::from_uuid)
    });
    let sent = (body.has("person"), body.has("group"));
    let person = body.may("person", |value| {
        an_id(value, MembershipId::from_uuid, PEOPLE)
    });
    let group = body.may("group", |value| a_reference(value, GroupId::from_uuid));
    let role = body.may("role", |value| a_reference(value, RoleId::from_uuid));
    match sent {
        (true, true) => body.fault(
            "group",
            "There is a person and a group, and access is given to one at a time.",
            "Leave one of the two out, and send the other in a request of its own.",
        ),
        (false, false) => body.fault(
            "group",
            "Nothing says whom to give access to.",
            "Add \"group\" with a group's short name, or \"person\" with a person's id.",
        ),
        _ => {}
    }
    let to: Option<Holder<MembershipId, Ref<GroupId>>> =
        person.map(Holder::Person).or(group.map(Holder::Group));
    let (app, to) = body.done(app.zip(to))?;
    let once = call.once.as_ref();
    let role = role.as_ref();
    let made = call
        .storage
        .grant(&call.by, &app, &to, role, once, call.now)
        .await;
    let made = made.map_err(|error| {
        // Which app it was stands in the body here, and not in the address.
        let app = match &app {
            Ref::Id(id) => id.to_string(),
            Ref::Name(name) => name.clone(),
        };
        at_its_field(failed(error)).filled_in(&[("app".to_owned(), app)].into())
    })?;
    let before = matches!(made, Made::Before(_));
    let grant = made.into_inner();
    let app = grant.app.id;
    let (lacking_names, lacking_names_not_looked_up) = lacking_names(&call, app).await;
    let given = AccessGiven {
        access: Access::from(grant),
        lacking_names,
        lacking_names_not_looked_up,
    };
    Ok(Answer::made(&given, before))
}

async fn remove<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("access", AccessId::from_uuid, Thing::Access)?;
    let grant = call.storage.remove_grant(&call.by, id).await;
    Ok(Answer::of(&Access::from(grant.map_err(failed)?)))
}
