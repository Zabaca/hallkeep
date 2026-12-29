//! Somebody leaves an organization: what they had, what ended with it, and what is left to do by hand.

use std::collections::BTreeSet;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::{
    Acting, AgentId, AppId, ApprovalId, Given, GroupId, InvitationId, KeyLowered, Maker,
    MembershipId, Mention, Named, Role, Storage,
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
    /// None in what would end.
    pub left: Option<Left>,
    /// Whether they belong here at this moment, and if they came back and do, since when. Like all that is not
    /// kept with the report, it is looked up each time.
    #[serde(skip)]
    pub is_here: bool,
    #[serde(skip)]
    pub back_since: Option<OffsetDateTime>,
    /// Whether the key that asks goes back to them, and so stops as well.
    #[serde(skip)]
    pub stops_asking_key: bool,
    pub roles: BTreeSet<Role>,
    pub groups: Vec<Mention<GroupId>>,
    pub apps: Vec<AppLeft>,
    /// Those that they made, or that were made with one of those, and that stop.
    pub keys: Vec<KeyLowered>,
    /// What was asked for with those, and still waited for a yes. A report from before Hallkeep kept these has none.
    #[serde(default)]
    pub requests: Vec<RequestLeft>,
    /// Open ones that they sent. They do nothing until somebody sends them again.
    pub invitations: Vec<InvitationLeft>,
    /// Files that name them, in what was applied last or in a text that was only planned.
    #[serde(skip)]
    pub files: Vec<FileNames>,
    /// Files that set something here and of which no plan was applied since Hallkeep keeps whom they name.
    #[serde(skip)]
    pub files_unknown: Vec<String>,
    /// From when on every sign-in to an app is known: since the audit log begins, or as far back as it has been
    /// read. None when which apps they opened could not be read at all.
    #[serde(with = "time::serde::rfc3339::option")]
    pub log_since: Option<OffsetDateTime>,
    /// What is not known. With nothing here the report is complete.
    pub unread: BTreeSet<Part>,
}

/// What an agent asked for and nobody has answered, which is over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestLeft {
    pub id: ApprovalId,
    pub agent: Named<AgentId>,
    #[serde(with = "time::serde::rfc3339")]
    pub asked_at: OffsetDateTime,
}

/// A configuration file that names somebody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileNames {
    pub file: String,
    /// None when the plan of it that was applied last names them, so that the next one is refused. Otherwise
    /// when a text of it that does was last planned.
    pub only_planned_at: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub by: Maker,
    /// The date on which they were to leave, when the program ended them by that. `at` says when it was done.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub due: Option<OffsetDateTime>,
    /// Until when the report is there, as long as the log is kept for as long as now. None when it could not
    /// be written down, and then nobody can read it again.
    #[serde(with = "time::serde::rfc3339::option")]
    pub kept_until: Option<OffsetDateTime>,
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
    /// A proxy asks Hallkeep about each request to it, so it lets them in no more at once. None when that
    /// could not be read.
    pub has_front_check: Option<bool>,
    /// Whether they are a customer of the app as well, by an organization that was made for it, and have it as
    /// that: then the account inside it is theirs as a customer too. It is looked up each time.
    #[serde(skip)]
    pub is_customer: bool,
}

/// What became of their sign-ins to an app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInsLeft {
    /// It could not be read, or not yet.
    Unknown,
    /// They never opened it, as far as the log goes.
    None,
    /// There is one, which would end.
    Open,
    /// For Hallkeep they are over, now or since before, and it has not told the app, which does not want to be.
    /// Whoever was in it may be so still, until the app ends that itself.
    Ended,
    /// The app is being told of this end or of an earlier one. With what went wrong the last time.
    Telling { why: Option<String> },
    /// It was told of the last one, and Hallkeep knows of none before that it could not be told of. They can
    /// still be in it by one that ended while the app wanted to be told of nothing, or that nobody ended and that
    /// was removed after 30 days or more: neither is written down.
    Told {
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
    },
    /// It could not be told of one, now or before, and that is not tried again. It counts whatever the app was
    /// told since, because that was about another sign-in.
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
    Requests,
    Invitations,
    Files,
    /// Which apps they keep as a customer of them.
    Customers,
}

impl Part {
    pub const ALL: [Self; 8] = [
        Self::AppsOpened,
        Self::Access,
        Self::SignIns,
        Self::Keys,
        Self::Requests,
        Self::Invitations,
        Self::Files,
        Self::Customers,
    ];
}

/// What there is to say of the last time that somebody left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reported {
    Of(Box<Departure>),
    NeverLeft,
    /// Longer ago than the audit log is kept.
    TooLongAgo,
    /// It could not be written down when they left at this time, or they left before Hallkeep wrote any.
    NotWritten(OffsetDateTime),
}

/// Who knows somebody by what they were called, also once their name is taken out of the organization.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameKept {
    pub apps: Vec<KeptByApp>,
    /// What they were called at the server that they were moved from, which is kept as well.
    pub elsewhere: Option<String>,
}

/// What stays of what one app calls somebody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptByApp {
    pub app: Mention<AppId>,
    /// What can be read. Empty where only a print of a name is kept.
    pub names: Vec<String>,
    /// Somebody gave them an id there, which whoever may change the app can take away again.
    pub has_given_id: bool,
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

    /// Who goes on knowing them by what they were called, once their name is taken out.
    fn name_kept(
        &self,
        by: &Acting,
        id: MembershipId,
    ) -> impl Future<Output = Result<NameKept, Self::Error>> + Send;

    /// Takes the name and the address of somebody who left 30 days ago or longer out of all that the organization
    /// keeps, for good. Their ids stay, and their name where they changed something for others.
    fn remove_name(
        &self,
        by: &Acting,
        id: MembershipId,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// The report on the last time that they left, with what has become of it since.
    fn departure(
        &self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Reported, Self::Error>> + Send;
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
