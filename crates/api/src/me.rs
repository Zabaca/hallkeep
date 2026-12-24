//! Who is calling, the organization itself, and what the caller may do there.

use axum::http::Method;
use hallkeep_core::{Acting, OrganizationId, Permission, Role, decide_inside};
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;
use utoipa::ToSchema;
use utoipa::openapi::schema::{Array, Object, Schema, Type};
use uuid::Uuid;

use crate::Storage;
use crate::caller::{Caller, failed};
use crate::description::Shape;
use crate::problem::{Code, Problem, name_of};
use crate::route::{Answer, Call, Route};
use crate::shown::{Note, RoleShown, Short};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::me(
            "whoami",
            "Says who is calling, and what they may do in which organization.",
            Shape::of::<Me>(),
        ),
        Route::inside(
            Method::GET,
            "",
            "get_organization",
            "Shows the organization.",
            Permission::Read,
            Shape::of::<Short>(),
            organization,
        ),
    ]
}

/// Who is calling.
#[derive(Serialize, ToSchema)]
pub struct Me {
    kind: Kind,
    /// Where they can call something. Its `id` or its `name` goes in the address of every other
    /// route.
    organizations: Vec<Mine>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = CallerKind)]
enum Kind {
    /// A program with a key.
    Agent,
    /// A person who is signed in to the console.
    Person,
}

/// An organization, and the caller in it.
#[derive(Serialize, ToSchema)]
#[schema(as = MyOrganization)]
pub struct Mine {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "northwind")]
    name: String,
    #[schema(example = "Northwind Dental")]
    title: String,
    /// The caller's own id here: that of the agent, or of the person's place in the organization.
    /// Null when `role` is.
    #[schema(required = true, example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f")]
    caller_id: Option<Uuid>,
    /// What the caller is called here.
    #[schema(required = true, example = "deploy-agent")]
    caller_name: Option<String>,
    /// Null when the caller cannot do anything here at the moment. `notes` says why.
    #[schema(required = true)]
    role: Option<RoleShown>,
    /// What the role allows. Each route says which one it needs.
    #[schema(schema_with = permissions)]
    permissions: Vec<String>,
    notes: Vec<Note>,
}

/// Any of those there are.
fn permissions() -> Schema {
    let all = Role::Owner.permissions().iter().copied().map(name_of);
    let one = Object::builder()
        .schema_type(Type::String)
        .enum_values(Some(all));
    let some = Array::builder()
        .items(one)
        .description(Some(
            "What the role allows. Each route says which one it needs.",
        ))
        .examples([json!(["read", "manage_apps"])]);
    some.into()
}

pub async fn me<S: Storage>(
    storage: &S,
    caller: Caller,
    now: OffsetDateTime,
) -> Result<Answer, Problem> {
    let me = match caller {
        Caller::Agent(by) => Me {
            kind: Kind::Agent,
            organizations: vec![mine(storage, &by).await?],
        },
        Caller::Person(session) => {
            let own = storage.organizations_of(&session).await;
            let mut organizations = Vec::new();
            for one in own.map_err(failed)? {
                let by = decide_inside(storage, session.person, one.id, session.id, now).await;
                organizations.push(match by.map_err(failed)? {
                    Ok(by) => mine(storage, &by).await?,
                    Err(refused) => {
                        let why = Problem::from(refused.reason);
                        Mine {
                            id: one.id.as_uuid(),
                            name: one.name,
                            title: one.title,
                            caller_id: None,
                            caller_name: None,
                            role: None,
                            permissions: Vec::new(),
                            notes: vec![Note::new(why.code.as_str(), why.detail, why.fix)],
                        }
                    }
                });
            }
            Me {
                kind: Kind::Person,
                organizations,
            }
        }
    };
    Ok(Answer::of(&me))
}

async fn mine<S: Storage>(storage: &S, by: &Acting) -> Result<Mine, Problem> {
    let whoami = storage.whoami(by).await.map_err(failed)?;
    let id = match by.actor() {
        hallkeep_core::Actor::Person(id) => Some(id.as_uuid()),
        hallkeep_core::Actor::Agent(id) => Some(id.as_uuid()),
        _ => None,
    };
    let permissions = by.role().permissions();
    let nothing = Note::new(
        Code::NotPermitted.as_str(),
        "The role member opens apps, and can do nothing here.",
        "Ask an admin of the organization for the role auditor or admin.",
    );
    Ok(Mine {
        id: whoami.organization.id.as_uuid(),
        name: whoami.organization.name,
        title: whoami.organization.title,
        caller_id: id,
        caller_name: Some(whoami.name),
        role: Some(by.role().into()),
        permissions: permissions.iter().copied().map(name_of).collect(),
        notes: if permissions.is_empty() {
            vec![nothing]
        } else {
            Vec::new()
        },
    })
}

async fn organization<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let whoami = call.storage.whoami(&call.by).await.map_err(failed)?;
    let organization = Short::of(whoami.organization, OrganizationId::as_uuid);
    Ok(Answer::of(&organization))
}
