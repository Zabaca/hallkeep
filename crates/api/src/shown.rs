//! What the answers of several routes are made of.

use hallkeep_core::{
    AgentId, EntryActor, Listed, Maker, MembershipId, Mention, Named, Role, Sorted,
};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::route::packed;

/// Part of a list.
#[derive(Serialize, ToSchema)]
pub struct List<T: ToSchema> {
    pub items: Vec<T>,
    /// Send this as `after`, just as it is, to go on. Null when there is nothing after these.
    #[schema(required = true, example = json!(null))]
    pub next: Option<String>,
}

impl<T: ToSchema> List<T> {
    pub fn of<R>(listed: Listed<R>, id: fn(&R) -> Uuid, show: impl Fn(R) -> T) -> Self {
        let last = listed.items.last().map(id);
        Self {
            next: last.filter(|_| listed.more).map(|id| id.to_string()),
            items: listed.items.into_iter().map(show).collect(),
        }
    }
}

/// Part of a list that is sorted by name, without regard to capitals or to marks on letters, and then by
/// address.
#[derive(Serialize, ToSchema)]
pub struct SortedList<T: ToSchema> {
    pub items: Vec<T>,
    /// Send this as `after`, just as it is, to go on. Null when there is nothing after these. Somebody whose
    /// name is changed while you go through the pages can be in two of them or in none.
    #[schema(required = true, example = json!(null))]
    pub next: Option<String>,
    /// How many there are in all that fit what was asked for, on every page.
    #[schema(example = 1)]
    pub total: u64,
}

impl<T: ToSchema> SortedList<T> {
    pub fn of<R>(sorted: Sorted<R>, show: impl Fn(R) -> T) -> Self {
        Self {
            next: sorted.next.as_ref().map(packed),
            total: sorted.total,
            items: sorted.items.into_iter().map(show).collect(),
        }
    }
}

/// Something that is named by an id, by a short name, and by a title for people to read.
#[derive(Clone, Serialize, ToSchema)]
pub struct Short {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    pub id: Uuid,
    #[schema(example = "staff")]
    pub name: String,
    #[schema(example = "Staff")]
    pub title: String,
}

impl Short {
    pub fn of<I>(mention: Mention<I>, id: fn(I) -> Uuid) -> Self {
        Self {
            id: id(mention.id),
            name: mention.name,
            title: mention.title,
        }
    }
}

/// A person or an agent. A person's id is that of their place in this organization.
#[derive(Serialize, ToSchema)]
pub struct Who {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    pub id: Uuid,
    #[schema(example = "Robin Vega")]
    pub name: String,
}

impl Who {
    pub fn of<I>(named: Named<I>, id: fn(I) -> Uuid) -> Self {
        Self {
            id: id(named.id),
            name: named.name,
        }
    }
}

/// Who did something.
#[derive(Serialize, ToSchema)]
#[schema(as = Actor)]
pub struct ActorShown {
    pub kind: ActorKind,
    /// Of the agent, or of the person's place in this organization. Null for the others.
    #[schema(required = true, example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    pub id: Option<Uuid>,
    /// Null for `operator` and `system`.
    #[schema(required = true, example = "deploy-agent")]
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(example = "agent")]
pub enum ActorKind {
    Person,
    /// A program with a key.
    Agent,
    /// Whoever runs Hallkeep, at the machine itself.
    Operator,
    /// Hallkeep on its own.
    System,
}

impl ActorShown {
    /// Nobody who is known here.
    pub fn system() -> Self {
        Self {
            kind: ActorKind::System,
            id: None,
            name: None,
        }
    }
}

impl From<EntryActor> for ActorShown {
    fn from(actor: EntryActor) -> Self {
        let kind = match actor.kind.as_str() {
            "agent" => ActorKind::Agent,
            "operator" => ActorKind::Operator,
            "system" => ActorKind::System,
            _ => ActorKind::Person,
        };
        Self {
            kind,
            id: actor.id,
            name: actor.name,
        }
    }
}

impl From<Maker> for ActorShown {
    fn from(maker: Maker) -> Self {
        let (kind, who) = match maker {
            Maker::Person(person) => (
                ActorKind::Person,
                Some(Who::of(person, MembershipId::as_uuid)),
            ),
            Maker::Agent(agent) => (ActorKind::Agent, Some(Who::of(agent, AgentId::as_uuid))),
            Maker::Operator => (ActorKind::Operator, None),
        };
        let (id, name) = who.map(|who| (who.id, who.name)).unzip();
        Self { kind, id, name }
    }
}

/// Something to know about the answer, with what to do about it.
#[derive(Clone, Serialize, ToSchema)]
#[schema(example = json!({
    "code": "nobody_has_access",
    "detail": "Nobody can open this app yet.",
    "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
}))]
pub struct Note {
    /// It never changes, so programs can decide by it.
    pub code: &'static str,
    pub detail: String,
    pub fix: String,
}

impl Note {
    pub fn new(code: &'static str, detail: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
            fix: fix.into(),
        }
    }
}

/// A role inside Hallkeep.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = Role, example = "admin")]
pub enum RoleShown {
    /// Opens apps, and sees nothing here.
    Member,
    /// Reads everything.
    Auditor,
    /// Reads everything, and starts the recovery of someone who cannot sign in.
    Helper,
    /// Changes everything, but for who is an owner.
    Admin,
    /// Also changes who is an owner.
    Owner,
}

impl From<Role> for RoleShown {
    fn from(role: Role) -> Self {
        match role {
            Role::Member => Self::Member,
            Role::Auditor => Self::Auditor,
            Role::Helper => Self::Helper,
            Role::Admin => Self::Admin,
            Role::Owner => Self::Owner,
        }
    }
}
