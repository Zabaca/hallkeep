//! What the store hands out and takes in. A record belongs to the organization whose transaction read
//! it, so it does not repeat which one that was.

use time::OffsetDateTime;

use crate::GroupId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: GroupId,
    /// Short and unique in the organization, for addresses, files and commands.
    pub name: String,
    /// What people read.
    pub title: String,
    /// What another system calls it.
    pub external_id: Option<String>,
    /// Counts the changes to the group itself, and not who is in it.
    pub version: i64,
    pub created_at: OffsetDateTime,
}

/// A group to create. It has no id: the store makes that (see [`crate::GroupId`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewGroup {
    pub name: String,
    pub title: String,
    pub external_id: Option<String>,
}
