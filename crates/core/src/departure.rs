//! Somebody leaves an organization: what they had, what ended with it, and what is left to do by hand.

use std::collections::BTreeSet;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::{
    Acting, AppId, Given, GroupId, InvitationId, KeyLowered, Maker, MembershipId, Mention, Named,
    Role, Storage,
};

/// How long the tokens work that an app is given. One that checks them by itself takes the last of somebody
/// who left until then.
pub const TOKEN_LASTS: Duration = Duration::minutes(5);

/// The report on somebody who left, or on what would happen if they did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Departure {
    /// What the organization called them, and the address it showed.
    pub person: Named<MembershipId>,
    pub address: String,
    /// None as long as they are here.
    pub left: Option<Left>,
    pub roles: BTreeSet<Role>,
    pub groups: Vec<Mention<GroupId>>,
    pub apps: Vec<AppLeft>,
    /// Those that they made, or that were made with one of those, and that stop.
    pub keys: Vec<KeyLowered>,
    /// Open ones that they sent. They do nothing until somebody sends them again.
    pub invitations: Vec<InvitationLeft>,
    /// Files whose last plan named them. The next one is refused.
    pub files: Vec<String>,
    /// From when on the audit log has every sign-in.
    #[serde(with = "time::serde::rfc3339")]
    pub log_since: OffsetDateTime,
    /// What could not be read in time. With nothing here the report is complete.
    pub unread: BTreeSet<Part>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub by: Maker,
    /// Until when the report is there, as long as the log is kept for as long as now.
    #[serde(with = "time::serde::rfc3339")]
    pub kept_until: OffsetDateTime,
}

/// An app that they could open, or that they opened from here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppLeft {
    pub app: Mention<AppId>,
    /// Whether it was open to the organization. None when that could not be read.
    pub is_here: Option<bool>,
    pub launch_address: Option<String>,
    /// Nothing when it was taken from them before.
    pub access: Vec<Given>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_opened_at: Option<OffsetDateTime>,
    pub sign_ins: SignInsLeft,
    /// A proxy asks Hallkeep about each request to it, so it lets them in no more at once.
    pub has_front_check: bool,
}

/// What became of their sign-ins to an app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInsLeft {
    /// It could not be read in time.
    Unknown,
    /// There was none.
    None,
    /// There is one, which would end.
    Open,
    /// Hallkeep ended them, and the app does not want to be told.
    Ended,
    /// The app is being told. With what went wrong the last time.
    Telling { why: Option<String> },
    Told {
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
    },
    /// It could not be told of one at least, and that is not tried again.
    NotTold {
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
        why: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitationLeft {
    pub id: InvitationId,
    pub address: String,
}

/// A part of the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// Which apps they opened, and when last.
    AppsOpened,
    /// Their groups, and the access that they had.
    Access,
    SignIns,
    Keys,
    Invitations,
    Files,
}

impl Part {
    pub const ALL: [Self; 6] = [
        Self::AppsOpened,
        Self::Access,
        Self::SignIns,
        Self::Keys,
        Self::Invitations,
        Self::Files,
    ];
}

/// Ending a membership, and what is told of it. The report is for whoever may read the audit log, and so for
/// everyone who can end a membership.
pub trait Departures: Storage {
    /// Ends someone's membership, and makes the report in the same change.
    fn end_membership(
        &self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Departure, Self::Error>> + Send;

    /// What that would do. It is refused as that would be, and changes nothing.
    fn before_leaving(
        &self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Departure, Self::Error>> + Send;

    /// The report on the last time that they left, with what has become of it since. None when they did not, or
    /// when that is longer ago than the audit log is kept.
    fn departure(
        &self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<Departure>, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use crate::{Permission, Role};

    /// `GET .../departure` asks for the one right alone.
    #[test]
    fn whoever_ends_a_membership_can_read_the_report_again() {
        for role in Role::ALL {
            let ends = role.may(Permission::ManagePeople);
            assert!(!ends || role.may(Permission::ReadAuditLog), "{role:?}");
        }
    }
}
