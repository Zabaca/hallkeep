//! What Hallkeep knows and the rules it holds to: the types for people, organizations, apps and
//! sessions, the one decision on whether someone gets in, the audit events, and the traits the
//! other crates reach storage through. It depends on no other crate of ours, and it does no input
//! or output, so every rule here can be tested without a database.

mod id;
mod record;

pub use id::{
    AgentId, AppId, AppSessionId, GroupId, IssuerId, MembershipId, OrganizationId, PersonId,
    RoleId, SessionId,
};
pub use record::{Group, NewGroup};
