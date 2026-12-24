//! What the answers of several routes are made of.

use hallkeep_core::{Listed, Mention, Named, Role};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

/// Part of a list.
#[derive(Serialize, ToSchema)]
pub struct List<T: ToSchema> {
    pub items: Vec<T>,
    /// Send this as `after` to go on. Null when there is nothing after these.
    #[schema(example = json!(null))]
    pub next: Option<Uuid>,
}

impl<T: ToSchema> List<T> {
    pub fn of<R>(listed: Listed<R>, id: fn(&R) -> Uuid, show: fn(R) -> T) -> Self {
        let last = listed.items.last().map(id);
        Self {
            next: last.filter(|_| listed.more),
            items: listed.items.into_iter().map(show).collect(),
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

/// Something to know about the answer, with what to do about it.
#[derive(Serialize, ToSchema)]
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
            Role::Admin => Self::Admin,
            Role::Owner => Self::Owner,
        }
    }
}
