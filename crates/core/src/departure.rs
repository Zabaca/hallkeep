//! Somebody leaves an organization: what they had, what ended with it, and what is left to do by hand.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::provisioning::Stopped;
use crate::{
    Acting, AgentId, AppId, ApprovalId, Given, GroupId, InvitationId, KeyId, KeyLowered, Maker,
    MembershipId, Mention, Named, OutsideLoginId, Role, Storage,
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
    /// Logins that are on and rest on something that they put there. What is taken out of one since is here no more.
    #[serde(skip)]
    pub logins: Vec<LoginLeft>,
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
    /// The lines that somebody has ticked. They are kept beside the report, and are none in what would end.
    #[serde(skip)]
    pub ticks: BTreeMap<ReportLine, Tick>,
}

impl Departure {
    /// The lines that need a person once they have left: what only somebody can see or do. There are none
    /// before.
    pub fn lines(&self) -> BTreeSet<ReportLine> {
        if self.left.is_none() {
            return BTreeSet::new();
        }
        let blind = self.unread.contains(&Part::AppsOpened);
        let apps = self.apps.iter().filter(|app| app.needs_a_person(blind));
        let keys = self.keys.iter().map(|key| ReportLine::Key(key.id));
        let invitations = self.invitations.iter();
        let logins = self.logins.iter();
        let files = self.files.iter();
        apps.map(|app| ReportLine::App(app.app.id))
            .chain(keys)
            .chain(invitations.map(|one| ReportLine::Invitation(one.id)))
            .chain(logins.map(|one| ReportLine::Login(one.login.id)))
            .chain(files.map(|one| ReportLine::File(one.file.clone())))
            .collect()
    }
}

/// A line of a report, by which it is ticked: `app:`, `key:`, `invitation:`, `login:` or `file:` and
/// which one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReportLine {
    App(AppId),
    Key(KeyId),
    Invitation(InvitationId),
    Login(OutsideLoginId),
    File(String),
}

impl fmt::Display for ReportLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::App(id) => write!(f, "app:{}", id.as_uuid()),
            Self::Key(id) => write!(f, "key:{}", id.as_uuid()),
            Self::Invitation(id) => write!(f, "invitation:{}", id.as_uuid()),
            Self::Login(id) => write!(f, "login:{}", id.as_uuid()),
            Self::File(file) => write!(f, "file:{file}"),
        }
    }
}

impl ReportLine {
    /// The longest that a line is.
    pub const LONGEST: usize = 250;

    /// The line that reads so. None for anything else.
    pub fn read(said: &str) -> Option<Self> {
        if said.len() > Self::LONGEST {
            return None;
        }
        let (kind, which) = said.split_once(':')?;
        let id = || uuid::Uuid::parse_str(which).ok();
        match kind {
            "app" => id().map(|id| Self::App(AppId::from_uuid(id))),
            "key" => id().map(|id| Self::Key(KeyId::from_uuid(id))),
            "invitation" => id().map(|id| Self::Invitation(InvitationId::from_uuid(id))),
            "login" => id().map(|id| Self::Login(OutsideLoginId::from_uuid(id))),
            "file" if !which.is_empty() => Some(Self::File(which.to_owned())),
            _ => None,
        }
    }
}

/// Who ticked a line, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tick {
    pub by: Maker,
    pub at: OffsetDateTime,
}

/// What came of ticking a line, or of taking its tick back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ticking {
    /// How the line stands now.
    Is(Option<Tick>),
    /// The report has no such line that needs a person.
    NoSuchLine,
    /// There is no report to tick: never [`Reported::Of`].
    NoReport(Reported),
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
    /// Anybody may sign up to it, so whoever left can come into it as somebody new. It is looked up each time.
    #[serde(skip)]
    pub open_sign_up: bool,
    /// Their account there, where Hallkeep looks after the accounts in the app. It is looked up each time, and none
    /// of somebody who is back.
    #[serde(skip)]
    pub account: Option<AccountNow>,
    /// How many accounts were theirs there as they left, where it was more than one. That is kept: what is done
    /// about them afterwards says it no more.
    #[serde(default)]
    pub accounts_then: u32,
}

/// What has become of somebody's account in an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountNow {
    pub state: AccountState,
    /// When the app was read that showed the account closed, or gone.
    pub at: Option<OffsetDateTime>,
    /// What waits with it, as it is kept, which holds what the app says. None for whoever is not told that.
    pub waits: Option<String>,
    /// It is turned off and was not deleted, though the app deletes.
    pub is_only_off: bool,
    /// The app keeps no id of ours, so a second account there with their address is not seen.
    pub keeps_no_id: bool,
    /// Nothing more is asked of the app until somebody changes how it is connected.
    pub is_stopped: bool,
    /// Why. None also while it is seen whether a new token is for the same app.
    pub stopped_by: Option<Stopped>,
    /// The account was open when the app was read last.
    pub was_open: bool,
    /// Hallkeep knew of an account of theirs there before the app was connected anew or no more.
    pub was_looked_after: bool,
    /// The app's own ids, where a person is asked which of several accounts is theirs. It is what the app says, and
    /// is shown as that is.
    pub ids: Vec<String>,
    /// The address of an account that was to be made, where nobody heard whether it was.
    pub sought: Option<String>,
    /// Hallkeep will ask before it turns the account off, and has not yet: nobody has said that nobody outside the
    /// organization uses the workspace at the app, or no owner has, of an owner.
    pub asks_first: bool,
}

/// It says done only where the app has shown it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountState {
    /// Nothing is done in the app by Hallkeep.
    ByHand,
    Closed,
    /// Hallkeep has yet to do it, or tries again.
    BeingClosed,
    /// Somebody can say yes to closing or deleting it.
    Waits,
    /// Look in the app.
    NotSure,
    NoneKnown,
    /// They have the app without this organization.
    Stays,
}

impl AppLeft {
    /// Whether it may still hold an account of theirs that somebody has to look at: they used it, or could have
    /// for all that is known (`blind`: which apps they opened could not be read). Whoever keeps it as a customer
    /// keeps their account there.
    ///
    /// Where Hallkeep looks after the accounts, it says so itself: one that it has closed, or closes, or asks
    /// about, is nothing to do by hand.
    pub fn needs_a_person(&self, blind: bool) -> bool {
        let used =
            blind || self.last_opened_at.is_some() || !matches!(self.sign_ins, SignInsLeft::None);
        match self.account_state() {
            AccountState::Stays | AccountState::BeingClosed | AccountState::Waits => false,
            AccountState::Closed => {
                self.accounts_then > 1 || self.account.as_ref().is_some_and(|one| one.keeps_no_id)
            }
            AccountState::NotSure => true,
            AccountState::NoneKnown | AccountState::ByHand => used,
        }
    }

    /// Whoever keeps the app as a customer keeps their account there, as with any other way that they have the app
    /// without this organization.
    pub fn account_state(&self) -> AccountState {
        if self.is_customer {
            return AccountState::Stays;
        }
        let account = self.account.as_ref();
        account.map_or(AccountState::ByHand, |one| one.state)
    }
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

/// A login that is on, and whom it lets in rests on something that they put there, or an agent of theirs or on their
/// word. By SAML **whoever has the key to one of its certificates comes in as anybody who is known by it,** and may have
/// left. By OpenID Connect that is whoever runs the other server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginLeft {
    pub login: Named<OutsideLoginId>,
    /// Where people sign in, if they chose that.
    pub sign_in_address: Option<String>,
    /// The fingerprints of the certificates that they added.
    pub certificates: Vec<String>,
    /// Of one by OpenID Connect.
    pub server: Option<ServerLeft>,
}

/// The other server of a login by OpenID Connect, and what of it was theirs. At least one is not [`ByThem::No`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerLeft {
    /// The address by which it names itself.
    pub issuer: String,
    /// Whether they set the login up, and with that chose the server.
    pub set_up: ByThem,
    /// Whether they chose the client that Hallkeep is there. Whoever did mostly knows its secret.
    pub client: ByThem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ByThem {
    Yes,
    No,
    /// A version of Hallkeep wrote it that did not keep who it was, and the log did not say it when that was filled in.
    NotKnown,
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
    /// Which logins rest on something that they put there.
    Logins,
    Files,
    /// Which apps they keep as a customer of them.
    Customers,
    /// What has become of their accounts in apps.
    Accounts,
}

impl Part {
    pub const ALL: [Self; 10] = [
        Self::AppsOpened,
        Self::Access,
        Self::SignIns,
        Self::Keys,
        Self::Requests,
        Self::Invitations,
        Self::Logins,
        Self::Files,
        Self::Customers,
        Self::Accounts,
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

/// How many are ended, or given a date, in one go.
pub const MOST_ENDED_AT_ONCE: usize = 50;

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

    /// Ends several as one change, each with a report of their own, in the order given. All or none: where one
    /// cannot be ended, nothing is, and [`Failure::NotAll`](crate::Failure) names each such. Whoever does it is
    /// not among others: they leave by themselves.
    fn end_memberships(
        &self,
        by: &Acting,
        ids: &[MembershipId],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<Departure>, Self::Error>> + Send;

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

    /// Ticks a line of the report on the last time that they left, or takes the tick back. A tick changes
    /// nothing but the report. A line that is ticked already keeps who ticked it first.
    fn tick(
        &self,
        by: &Acting,
        id: MembershipId,
        line: &ReportLine,
        done: bool,
    ) -> impl Future<Output = Result<Ticking, Self::Error>> + Send;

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
    use time::OffsetDateTime;

    use super::{AppLeft, SignInsLeft};
    use crate::{AppId, Mention, Permission, Role};

    /// What keeps a line from being ticked.
    #[test]
    fn an_app_that_they_never_used_or_keep_as_a_customer_needs_nobody() {
        let mut app = AppLeft {
            app: Mention {
                id: AppId::new(),
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            is_here: Some(true),
            launch_address: None,
            access: Vec::new(),
            last_opened_at: None,
            sign_ins: SignInsLeft::None,
            has_front_check: Some(false),
            is_customer: false,
            open_sign_up: false,
            account: None,
            accounts_then: 0,
        };
        assert!(!app.needs_a_person(false));
        // Where nobody can say whether they used it, somebody has to look.
        assert!(app.needs_a_person(true));
        app.last_opened_at = Some(OffsetDateTime::UNIX_EPOCH);
        assert!(app.needs_a_person(false));
        app.is_customer = true;
        assert!(!app.needs_a_person(false));
        assert!(!app.needs_a_person(true));
    }

    /// `GET .../departure` asks for the one right alone.
    #[test]
    fn whoever_ends_a_membership_can_read_the_report_again() {
        for role in Role::ALL {
            let ends = role.may(Permission::ManagePeople);
            assert!(!ends || role.may(Permission::ReadAuditLog), "{role:?}");
        }
    }
}
