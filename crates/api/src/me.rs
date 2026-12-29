//! Who is calling, and what they may do where.

use hallkeep_core::{Acting, AppId, Role, decide_inside};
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
use crate::route::{Answer, Route};
use crate::shown::{Note, RoleShown, Short};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![Route::me(
        "whoami",
        "Says who is calling, and what they may do in which organization.",
        Shape::of::<Me>(),
    )]
}

/// Who is calling.
#[derive(Serialize, ToSchema)]
pub struct Me {
    kind: Kind,
    /// Whether the caller has one passkey and nothing else to sign in with, so that losing its device
    /// shuts them out. False for an agent.
    #[schema(example = false)]
    only_one_passkey: bool,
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
    /// Whether the address that the organization shows of the caller is known to be theirs, and they said so here. Only then is
    /// an app told it, and some apps let nobody in without one. Null for an agent, and when `role` is.
    #[schema(required = true, example = json!(null))]
    address_is_verified: Option<bool>,
    /// Null when the caller cannot do anything here at the moment. `notes` says why.
    #[schema(required = true)]
    role: Option<RoleShown>,
    /// What the role allows. Each route says which one it needs.
    #[schema(schema_with = permissions)]
    permissions: Vec<String>,
    /// The only apps that the caller's key changes something of. Null when it is not for named ones.
    #[schema(required = true)]
    only_apps: Option<Vec<Short>>,
    /// Of a customer of an app, which was made for that one app and has it open still: that app. Null otherwise, and
    /// when `role` is.
    #[schema(required = true, example = json!(null))]
    customer_of: Option<CustomerOf>,
    notes: Vec<Note>,
}

/// The app that an organization is a customer of.
#[derive(Serialize, ToSchema)]
pub struct CustomerOf {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d60")]
    app: Uuid,
    #[schema(example = "Notes")]
    title: String,
    /// The title of the organization that the app belongs to.
    #[schema(example = "Northwind Dental")]
    from: String,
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
            only_one_passkey: false,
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
                            address_is_verified: None,
                            role: None,
                            permissions: Vec::new(),
                            only_apps: None,
                            customer_of: None,
                            notes: vec![Note::new(why.code.as_str(), why.detail, why.fix)],
                        }
                    }
                });
            }
            let means = storage.own_means(session.person).await;
            let has = means.map_err(failed)?.has;
            Me {
                kind: Kind::Person,
                only_one_passkey: has.passkeys == 1 && has.password_since.is_none(),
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
    let customer_of = match storage.app_of_customer(by).await.map_err(failed)? {
        Some(app) => {
            let of = storage.whose_customer(by).await.map_err(failed)?;
            of.map(|of| CustomerOf {
                app: app.as_uuid(),
                title: of.title,
                from: of.owner_title,
            })
        }
        None => None,
    };
    Ok(Mine {
        id: whoami.organization.id.as_uuid(),
        name: whoami.organization.name,
        title: whoami.organization.title,
        caller_id: id,
        caller_name: Some(whoami.name),
        address_is_verified: whoami.address_is_verified,
        role: Some(by.role().into()),
        permissions: permissions.iter().copied().map(name_of).collect(),
        only_apps: whoami.apps.map(|apps| {
            let apps = apps.into_iter();
            apps.map(|app| Short::of(app, AppId::as_uuid)).collect()
        }),
        customer_of,
        notes: if permissions.is_empty() {
            vec![nothing]
        } else {
            Vec::new()
        },
    })
}
