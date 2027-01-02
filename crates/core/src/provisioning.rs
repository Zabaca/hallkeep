//! How Hallkeep looks after the accounts that people have in an app (ticket 33): where the app takes that, how it
//! differs from others, what is done there without anybody asking, and what is known of each account.
//!
//! The protocol is in the crate `scim`. How one app differs from another is data: no app is named in the code.
//! What can be done the same way for all is not in here. A look-up has one filter, always, since some apps
//! take no more, and what an app sends as `"False"` is read as `false`.

use std::fmt;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use url::{Origin, Url};
use uuid::Uuid;

use crate::manage::Setter;
use crate::saml::words;
use crate::{
    Acting, AppId, Change, MayTry, MembershipId, Mention, OrganizationId, Ref, Role, Storage,
};

mod answers;
mod deletions;
mod everybody;
mod not_theirs;
mod previews;
mod settling;
mod setup;

pub use answers::{ANSWERED_AT_ONCE, AccountShown, AsksPeople, Lost, Read, Waiting, YesTo};
pub use deletions::{MayDelete, deletions_in_a_day};
pub use everybody::{Everybody, EverybodyStorage, Somebody, Who, compared};
pub use not_theirs::{NotTheirs, points_to};
pub use previews::{
    AGREED_FOR, Ended, Kind, Line, Look, NewPreview, Part, Preview, Previews, SHOWN_FOR, ShownLine,
    ToRead, UnderWay,
};
pub use settling::{AccountThere, Found, MADE_LATE, Settled, ShouldBe, Side, StillUsed, ToSettle};
pub use setup::{AccountTold, AppSetup, Differs, Puzzle, StepTold, StrangeTold, Untried};

/// How an app does what the standard leaves open. What is left out is as most apps have it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ways {
    pub external_ids: ExternalIds,
    /// Whether the app keeps `userName` as it was sent, which is the person's address. Some make a name
    /// of their own out of it. Then it is no difference, and nobody is looked for by it.
    pub keeps_user_name: bool,
    /// Whether the app finds an account by `externalId`, also where it writes our id in capitals. Where it
    /// does not, the whole list is read unless the account that is known has our id.
    pub finds_by_external_id: bool,
    pub finds_by_address: FindsByAddress,
    pub changes: Changes,
    /// Whether a closed account still holds its address. Where it does, a closed account with somebody's
    /// address is opened again, unless it has an id from somewhere else, because the app would refuse a
    /// second one. Where it does not, a closed account is somebody's only if it is known by an id.
    pub closed_holds_address: bool,
    /// Whether the app has groups that can be filled from here. Nothing uses it yet.
    pub groups: bool,
    /// Whether the app wants `application/json` where the standard has `application/scim+json`.
    pub plain_json: bool,
}

impl Default for Ways {
    fn default() -> Self {
        Self {
            external_ids: ExternalIds::Kept,
            keeps_user_name: true,
            finds_by_external_id: true,
            finds_by_address: FindsByAddress::Standard,
            changes: Changes::Patch,
            closed_holds_address: true,
            groups: true,
            plain_json: false,
        }
    }
}

words!(
    /// How an account is found by one of its addresses.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    FindsByAddress {
        /// By `emails.value`.
        Standard = "standard",
        /// By `email`, a name that the standard does not have.
        Email = "email",
        /// Not at all, or only as the app itself writes it, capitals and all. The whole list is read, so that
        /// no account is made beside one that is there.
        Never = "never",
    }
);

words!(
    /// What becomes of `externalId`, our id for a person. It is sent with every new account, because some apps
    /// refuse one without it.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    ExternalIds {
        /// The app keeps it, and takes another one later.
        Kept = "kept",
        /// It stays what it was when the account was made. One that was there before stays
        /// without ours. That is no difference, and nothing in it ever says that it is theirs.
        KeptAsMade = "kept_as_made",
        /// An account is known by the app's id and by address alone.
        NotKept = "not_kept",
    }
);

words!(
    /// How an account is changed, and closed.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    Changes {
        /// PATCH, with one operation for each field, which names it.
        Patch = "patch",
        /// PATCH, with one operation that has all fields as its value and names none.
        PatchTogether = "patch_together",
        /// PUT, for an app that takes no PATCH. It erases what is left out, so the account is read right
        /// before, and everything that the app said of it goes back with it.
        Put = "put",
    }
);

words!(
    /// What is done with an account that somebody should no longer have.
    ///
    /// It is not one of the [`Ways`], which can come with a template: that something is deleted is what a person
    /// has said of this one app.
    #[derive(Default, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    Closing {
        /// `active` is set to `false`. The app keeps what is theirs, and it can be opened again.
        #[default]
        Deactivate = "deactivate",
        /// It is deleted, with what the app deletes along with it. When the app refuses that, nothing else is
        /// tried, as nothing else falls back to this.
        Delete = "delete",
    }
);

words!(
    /// Why nothing more is asked of an app until somebody has changed how it is connected. Each is of the whole
    /// app: what goes wrong for one person stops nobody else.
    Stopped {
        TokenRefused = "token_refused",
        /// Hallkeep's own key ring does not open the token any more, so the app was not asked.
        TokenLost = "token_lost",
        /// The token is good and may not look after accounts.
        NotAllowed = "not_allowed",
        /// Hallkeep does not send to the address.
        AddressRefused = "address_refused",
        Redirect = "redirect",
        NotScim = "not_scim",
        /// Its list takes longer to read than there is time for, or never ends.
        TooSlow = "too_slow",
    }
);

/// What the app lets Hallkeep in with, sealed with the key ring.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedToken(pub Vec<u8>);

impl fmt::Debug for SealedToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SealedToken")
    }
}

/// How Hallkeep reaches the accounts in an app, and what it does there. The token is not among this, so that
/// nothing which shows this can show that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    /// The one below which the app has its `Users`.
    pub address: String,
    pub ways: Ways,
    pub closing: Closing,
    /// Whether the differences that are found each night are put right, or only shown.
    pub puts_right: bool,
}

/// What to change of it. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionChange {
    pub address: Option<String>,
    pub token: Option<SealedToken>,
    pub ways: Option<Ways>,
    pub closing: Option<Closing>,
    pub puts_right: Option<bool>,
}

/// What the settings are called where a change is written down.
mod field {
    pub const ADDRESS: &str = "provisioning.address";
    pub const TOKEN: &str = "provisioning.token";
    pub const KNOWN: &str = "provisioning.known";
    pub const CLOSING: &str = "provisioning.closing";
    pub const PUTS_RIGHT: &str = "provisioning.puts_right";
    pub const OWN_WORKSPACE: &str = "provisioning.own_workspace";
    pub const CLOSES: &str = "provisioning.closes";
    /// The same in an app where accounts are deleted.
    pub const DELETES: &str = "provisioning.deletes";
    /// Somebody had what could not be done tried again. `to` is for how many.
    pub const TRIED_AGAIN: &str = "provisioning.tried_again";
    pub const EXTERNAL_IDS: &str = "provisioning.external_ids";
    pub const KEEPS_USER_NAME: &str = "provisioning.keeps_user_name";
    pub const FINDS_BY_EXTERNAL_ID: &str = "provisioning.finds_by_external_id";
    pub const FINDS_BY_ADDRESS: &str = "provisioning.finds_by_address";
    pub const CHANGES: &str = "provisioning.changes";
    pub const CLOSED_HOLDS_ADDRESS: &str = "provisioning.closed_holds_address";
    pub const GROUPS: &str = "provisioning.groups";
    pub const PLAIN_JSON: &str = "provisioning.plain_json";
}

/// The host of an address with the way of asking and the port. None for what cannot be asked, or has a name and
/// a password in it: those would stand in the log.
fn origin(address: &str) -> Option<Origin> {
    let address = Url::parse(address).ok()?;
    if !address.username().is_empty() || address.password().is_some() {
        return None;
    }
    Some(address.origin()).filter(Origin::is_tuple)
}

/// Whether what is sent to the one goes to another place than what is sent to the other.
fn is_elsewhere(from: &str, to: &str) -> bool {
    let (from, to) = (origin(from), origin(to));
    from.is_none() || from != to
}

/// Whether two addresses are one place, however they are written. An account there with the same id is the same one.
pub fn is_one_place(one: &str, other: &str) -> bool {
    let place = |address: &str| {
        let (scheme, host, port) = match origin(address)? {
            Origin::Tuple(scheme, host, port) => (scheme, host.to_string(), port),
            Origin::Opaque(_) => return None,
        };
        // With a dot in the end it is the same name.
        let host = host.strip_suffix('.').unwrap_or(&host).to_owned();
        let address = Url::parse(address).ok()?;
        let path = address.path().split('/').filter(|part| !part.is_empty());
        let path: Vec<_> = path.map(as_most_write_it).collect();
        Some((scheme, host, port, path))
    };
    place(one).is_some_and(|one| place(other) == Some(one))
}

/// A part of a path where only what has to be is written as a number, and that in capitals (RFC 3986, 6.2.2).
fn as_most_write_it(part: &str) -> String {
    let mut written = String::with_capacity(part.len());
    let mut rest = part;
    while let Some((before, after)) = rest.split_once('%') {
        written.push_str(before);
        let number = after.split_at_checked(2);
        let number = number.and_then(|(number, after)| {
            let is = u8::from_str_radix(number, 16).ok()?;
            Some((char::from(is), number, after))
        });
        rest = match number {
            Some((is, _, after)) if is.is_ascii_alphanumeric() || "-._~".contains(is) => {
                written.push(is);
                after
            }
            Some((_, number, after)) => {
                written.push('%');
                written.push_str(&number.to_ascii_uppercase());
                after
            }
            None => {
                written.push('%');
                after
            }
        };
    }
    written.push_str(rest);
    written
}

impl Connection {
    /// Whether another one is at another place, where an account with the same id is somebody else's. Customers of an app can
    /// have one host, each with a path of their own.
    pub fn is_elsewhere(&self, other: &Self) -> bool {
        !is_one_place(&self.address, &other.address)
    }
}

impl ConnectionChange {
    /// The connection as it becomes, and each setting that differs from what it `was`.
    ///
    /// The token goes with the host that it was given for. With another one it has to be given again, or
    /// whoever may change this could have it sent to a host of theirs.
    pub fn apply(
        &self,
        was: Option<&Connection>,
    ) -> Result<(Connection, Vec<Change>), ProvisioningFailure> {
        // For a new one, each setting that is not as most apps have it is told.
        let mut becomes = was.cloned().unwrap_or(Connection {
            address: String::new(),
            ways: Ways::default(),
            closing: Closing::default(),
            puts_right: false,
        });
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        let address = self.address.as_ref().map(|to| to.trim().to_owned());
        set.text(field::ADDRESS, &mut becomes.address, &address);
        let closing = self.closing.as_ref();
        set.set(field::CLOSING, &mut becomes.closing, closing, |one| {
            one.as_str().to_owned()
        });
        set.switch(field::PUTS_RIGHT, &mut becomes.puts_right, self.puts_right);
        if let Some(to) = &self.ways {
            to.set(&mut becomes.ways, &mut set);
        }
        if becomes.address.is_empty() {
            return Err(ProvisioningFailure::Missing("address"));
        }
        if origin(&becomes.address).is_none() {
            return Err(ProvisioningFailure::AddressUnfit);
        }
        match (was, &self.token) {
            (None, None) => return Err(ProvisioningFailure::Missing("token")),
            (Some(was), None) if is_elsewhere(&was.address, &becomes.address) => {
                return Err(ProvisioningFailure::TokenAgain);
            }
            (_, None) => {}
            // What it is does not go into a log, only that it was given.
            (_, Some(_)) => changes.push(Change {
                field: field::TOKEN.to_owned(),
                from: String::new(),
                to: "given".to_owned(),
            }),
        }
        Ok((becomes, changes))
    }
}

impl Ways {
    fn set(&self, becomes: &mut Self, set: &mut Setter<'_>) {
        // Each by its name, or one that is added is in no log.
        let Self {
            external_ids,
            keeps_user_name,
            finds_by_external_id,
            finds_by_address,
            changes,
            closed_holds_address,
            groups,
            plain_json,
        } = self;
        let now = &mut becomes.external_ids;
        set.set(field::EXTERNAL_IDS, now, Some(external_ids), |one| {
            one.as_str().to_owned()
        });
        let now = &mut becomes.finds_by_address;
        let to = Some(finds_by_address);
        set.set(field::FINDS_BY_ADDRESS, now, to, |one| {
            one.as_str().to_owned()
        });
        set.set(field::CHANGES, &mut becomes.changes, Some(changes), |one| {
            one.as_str().to_owned()
        });
        for (field, now, to) in [
            (
                field::KEEPS_USER_NAME,
                &mut becomes.keeps_user_name,
                keeps_user_name,
            ),
            (
                field::FINDS_BY_EXTERNAL_ID,
                &mut becomes.finds_by_external_id,
                finds_by_external_id,
            ),
            (
                field::CLOSED_HOLDS_ADDRESS,
                &mut becomes.closed_holds_address,
                closed_holds_address,
            ),
            (field::GROUPS, &mut becomes.groups, groups),
            (field::PLAIN_JSON, &mut becomes.plain_json, plain_json),
        ] {
            set.switch(field, now, Some(*to));
        }
    }
}

/// How it is written down that an app is connected no more.
pub fn disconnected(was: &Connection) -> Change {
    Change {
        field: field::ADDRESS.to_owned(),
        from: was.address.clone(),
        to: String::new(),
    }
}

/// How it is written down that what was known of so many people's accounts is forgotten, and with it every yes that
/// was given to one of them. None when nothing was.
pub fn forgotten(known: u32) -> Option<Change> {
    (known > 0).then(|| Change {
        field: field::KNOWN.to_owned(),
        from: known.to_string(),
        to: "0".to_owned(),
    })
}

/// How it is written down that somebody has said that the workspace at an app is the organization's alone, by which so many
/// accounts are closed that waited for nothing else, or that nobody says so any more. Where it was said before, it is an owner
/// who says it on top, and it goes for owners from then on.
pub fn whose_workspace(closes: Option<u32>, closing: Closing, was_said: bool) -> Vec<Change> {
    let is_own = closes.is_some();
    let mut changes = vec![Change {
        field: field::OWN_WORKSPACE.to_owned(),
        from: was_said.to_string(),
        to: is_own.to_string(),
    }];
    let closes = closes.filter(|many| *many > 0);
    changes.extend(closes.map(|many| {
        Change {
            field: match closing {
                Closing::Deactivate => field::CLOSES,
                Closing::Delete => field::DELETES,
            }
            .to_owned(),
            from: "0".to_owned(),
            to: many.to_string(),
        }
    }));
    changes
}

/// What is written down when somebody has what could not be done tried again, for that many accounts.
pub fn tried_again(many: u64) -> Vec<Change> {
    vec![Change {
        field: field::TRIED_AGAIN.to_owned(),
        from: String::new(),
        to: many.to_string(),
    }]
}

pub fn says_tried_again(changes: &[Change]) -> bool {
    matches!(changes, [only] if only.field == field::TRIED_AGAIN)
}

/// Whether accounts are closed from then on that somebody was asked about until now, as far as an organization says of
/// itself that nobody else uses them.
pub(crate) fn says_whose_workspace(changes: &[Change]) -> bool {
    let says = |change: &Change| change.field == field::OWN_WORKSPACE && change.to != "false";
    changes.iter().any(says)
}

/// Whether a change says how many accounts were known, which is another number from one hour to the next.
pub(crate) fn is_count(change: &Change) -> bool {
    change.field == field::KNOWN
}

/// Whether a change of a setting decides what becomes of people's accounts in the app, so that a person has
/// to say it: they go to another address, which ends the yes, so that nobody's is closed until somebody has
/// looked, are deleted and not closed, are put right with nobody looking, or are
/// told apart by something else. So does whatever forgets what is known of accounts: nothing here can close those of
/// people who have left after that, and each yes would have to be given anew. For an app that is only being
/// connected, neither its first host nor how it keeps ids is such a thing, since nothing is done there before a
/// person has said yes to the preview.
pub(crate) fn decides_over_accounts(changes: &[Change]) -> bool {
    let is_first = |change: &Change| change.field == field::ADDRESS && change.from.is_empty();
    let is_first = changes.iter().any(is_first);
    changes.iter().any(|change| match change.field.as_str() {
        field::ADDRESS => !is_first && !change.to.is_empty(),
        // Whatever is not one of these two is a word that a later version wrote.
        field::CLOSING => change.to != Closing::Deactivate.as_str(),
        field::PUTS_RIGHT | field::OWN_WORKSPACE => change.to != "false",
        field::EXTERNAL_IDS => !is_first,
        field::KNOWN => true,
        _ => false,
    })
}

/// How far an app is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nobody has said yes to what would be done, so nothing is.
    SettingUp,
    On,
    /// It has another token, and accounts in it are known. Some apps have one address for all their customers, so
    /// this can be another one's. Until one of those accounts was found there, nothing is written.
    NewToken,
    /// Nothing is asked of it until somebody has changed its connection.
    Stopped(Stopped),
}

/// What there is to see to in an app whose accounts Hallkeep looks after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToSeeTo {
    pub app: Mention<AppId>,
    /// Nothing more is asked of the app until somebody changes how it is connected.
    pub stopped: Option<Stopped>,
    /// How many accounts wait for a person. Whoever has yet to show their address is not among them.
    pub waiting: u32,
    /// Of those, how many the app has refused, or were tried for a day.
    pub not_done: u32,
}

/// An app whose accounts Hallkeep looks after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisionedApp {
    pub app: Mention<AppId>,
    /// Counts the changes to the app and its connection.
    pub version: i64,
    pub connection: Connection,
    pub state: State,
    /// Of how many people an account in it is known, or an address by which there can be one. Each account stays as
    /// it is when the connection is removed, and nothing here can close it after that.
    pub known: u32,
    /// How many wait for somebody's word. It can be a few more than are listed: whoever is asked about the same account as
    /// somebody who got a yes is in no list while that yes counts. Whoever is listed as `not_told` waits for nobody's word
    /// and is not counted.
    pub waiting: u32,
    /// For how many somebody has said yes, and nobody got to it yet.
    pub being_done: u32,
    /// How many were known at the host before, when it was changed to another one just now. They stay as they are
    /// there, and nothing is known of them any more.
    pub forgotten: u32,
    /// [`OwnConnection::own_workspace`].
    pub own_workspace: bool,
    /// [`OwnConnection::said_by_owner`].
    pub said_by_owner: bool,
    /// How many wait for nothing but that somebody says it, at most: whoever has the app elsewhere is among them. Once
    /// somebody has who is no owner, those are the ones of owners.
    pub closed_when_said: u32,
    /// How many accounts of owners wait for that. For them only an owner's word counts, so they wait on after anybody
    /// else's.
    pub of_owners: u32,
}

/// The connection with what it takes to be let in, for whatever asks the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnConnection {
    pub connection: Connection,
    pub token: SealedToken,
    pub state: State,
    /// Whether the app cannot do without a first and a last name. It is a setting of the app itself, which
    /// every way of telling it who somebody is goes by.
    pub needs_full_name: bool,
    /// Another one for each place, and each time that the app is connected. What is kept of an account is of this
    /// one place, since the same id is somebody else's at another. A new token does not change it.
    pub place: Uuid,
    /// Whether somebody has said that nobody outside the organization uses the workspace at the app that this leads to. Until
    /// then whoever loses the app is asked about ([`StillUsed::Perhaps`]). It is of this address and this token: with
    /// another one nobody has said so.
    pub own_workspace: bool,
    /// Whether an owner has said it. Anybody else's word goes for no account of an owner, about which a person is asked still.
    pub said_by_owner: bool,
}

impl ProvisionedApp {
    /// How many are closed when somebody with this role says whose the workspace is.
    pub fn closed_by_word_of(&self, role: Role) -> u32 {
        let of_others = if role.reaches(Role::Owner) {
            0
        } else {
            self.of_owners
        };
        self.closed_when_said.saturating_sub(of_others)
    }
}

/// What is known of somebody's account in an app. `Debug` shows none of their addresses.
#[derive(Clone, PartialEq, Eq)]
pub struct KnownAccount {
    pub member: MembershipId,
    /// The app's own id for it. None where none is known.
    pub id: Option<String>,
    /// Every address that the app was told for them, and every address and user name that stood in the account
    /// when a person said yes to it. Nothing else.
    pub known_as: Vec<String>,
    /// The id from somewhere else that is in it, where a person said yes to that.
    pub other_id: Option<String>,
    /// Accounts of which somebody has said that they are not theirs.
    pub not_theirs: Vec<NotTheirs>,
}

impl fmt::Debug for KnownAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut known = f.debug_struct("KnownAccount");
        known.field("member", &self.member).finish_non_exhaustive()
    }
}

/// Why something was not done with the connection of an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProvisioningFailure {
    /// Hallkeep does not look after the accounts in this app, or no longer at the place where it did.
    NotConnected,
    /// A new connection needs this field.
    Missing(&'static str),
    /// The token was given for another host.
    TokenAgain,
    /// Nothing can be asked there.
    AddressUnfit,
    /// Nothing is asked of the app until its connection was changed.
    HasStopped(Stopped),
    /// What somebody says yes to is not what would be done by now: it is older than [`SHOWN_FOR`], got a yes before,
    /// or the connection or who can open the app has changed. It has to be read anew.
    PreviewOld,
    /// The same for the accounts of some people: at least one of the questions is not the one that was read, or needs
    /// no answer any more.
    QuestionOld,
    /// Somebody said yes to several at once that take one each: more than [`ANSWERED_AT_ONCE`], or not the same for
    /// all, or one names somebody else here.
    OneByOne,
    /// Somebody has the app without this organization whose account it is or was, or whose address is in it, so it stays as
    /// it is. These are the members whose questions were about such accounts, in the order in which they were given. Who
    /// uses them is not said.
    StillUsed(Vec<MembershipId>),
    /// So many accounts are closed when somebody says whose the workspace is, and not as many as they have read.
    ClosesOthers(u32),
    /// This app of the organization is connected at the same place already. Whoever loses the one and keeps the other would
    /// be closed out of both.
    SamePlace(Mention<AppId>),
}

/// The apps in which Hallkeep looks after accounts, as the store keeps them.
pub trait Provisioning: Storage {
    /// None for an app that is not connected.
    fn provisioning(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<Option<ProvisionedApp>, Self::Error>> + Send;

    /// Whether this app can be asked now, at an address and with a token that whoever this is has typed. Whoever may not
    /// connect it there is refused before anything is sent, and each organization has
    /// [`TRIES_OF_APPS`](crate::TRIES_OF_APPS), over all copies of the program.
    fn may_try_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        address: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<MayTry, Self::Error>> + Send;

    /// Changes how an app is connected, or connects it. `version` is the one that the change was made for:
    /// without it, any will do.
    ///
    /// With another address it is being set up again, since the yes was to what the app at the one before had.
    /// At another place, which another path is too, all that was known of the accounts is forgotten as well, as when it is
    /// removed. One that had stopped goes on. With another token it is seen first whether the accounts that are known are there
    /// ([`State::NewToken`]). When none is known it is being set up again.
    fn change_provisioning(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &ConnectionChange,
    ) -> impl Future<Output = Result<ProvisionedApp, Self::Error>> + Send;

    /// Says that nobody outside the organization uses the workspace at the app that the connection leads to, or, without
    /// `closes`, that nobody says so any more. From then on the account of whoever loses the app is closed without a
    /// question, and so are those of whoever waits for nothing else. `closes` is how many those are, as whoever says it
    /// has read it: with another number nothing is said ([`ProvisioningFailure::ClosesOthers`]).
    fn say_whose_workspace(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        closes: Option<u32>,
    ) -> impl Future<Output = Result<ProvisionedApp, Self::Error>> + Send;

    /// The apps in which something waits for a person, or of which nothing more is asked, by their titles.
    fn provisioning_to_see_to(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<Vec<ToSeeTo>, Self::Error>> + Send;

    /// Has what the app refused, or what was given up after a day, tried again. It allows nothing that was not
    /// allowed: what takes a yes still takes one.
    fn try_accounts_again(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<ProvisionedApp, Self::Error>> + Send;

    /// Forgets the connection and all that was known of the accounts. It closes none of them. Gives it as it
    /// was.
    fn remove_provisioning(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
    ) -> impl Future<Output = Result<ProvisionedApp, Self::Error>> + Send;

    /// For whatever asks the app. None when it is not connected any more.
    fn connection_of(
        &self,
        owner: OrganizationId,
        app: AppId,
    ) -> impl Future<Output = Result<Option<OwnConnection>, Self::Error>> + Send;

    /// Notes that nothing more is to be asked of the app. It was found with this connection: when that has
    /// changed since, nothing is noted, and the answer is no.
    fn stop_provisioning(
        &self,
        owner: OrganizationId,
        app: AppId,
        found_with: &OwnConnection,
        why: Stopped,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// What is known of the accounts of these people. Whoever is not among them had none that was looked after.
    fn known_accounts(
        &self,
        owner: OrganizationId,
        app: AppId,
        members: &[MembershipId],
    ) -> impl Future<Output = Result<Vec<KnownAccount>, Self::Error>> + Send;

    /// Notes the names and the address by which the app is about to be told of this person, the address last. Afterwards
    /// would be too late: the app can have them, and the program be stopped before it wrote that down.
    ///
    /// `is_unsure` says that an account is about to be made. If nobody hears whether it was, the app can still make it
    /// when nobody waits for it any more, so that has to be known as well.
    ///
    /// When the app is at another place by now than it was `found_with`, nothing is noted, and it is
    /// [`ProvisioningFailure::NotConnected`]. So it is with [`Provisioning::keep_account`].
    fn note_told(
        &self,
        owner: OrganizationId,
        app: AppId,
        found_with: &OwnConnection,
        member: MembershipId,
        names: &[&str],
        is_unsure: bool,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Keeps, on a person's word, which account is this person's now, or that they have none. What they were known
    /// as before stays known.
    ///
    /// An account belongs to one person. Whoever had this one has none from the same moment on, and is given
    /// back. Both are looked after anew, and what was found for either before this is not kept any more.
    fn keep_account(
        &self,
        owner: OrganizationId,
        app: AppId,
        found_with: &OwnConnection,
        is: &KnownAccount,
    ) -> impl Future<Output = Result<Option<MembershipId>, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = "https://app.example.com/scim/v2";

    fn connection() -> Connection {
        Connection {
            address: HERE.to_owned(),
            ways: Ways::default(),
            closing: Closing::Deactivate,
            puts_right: false,
        }
    }

    fn token() -> Option<SealedToken> {
        Some(SealedToken(vec![7, 9]))
    }

    fn to(address: &str, token: Option<SealedToken>) -> ConnectionChange {
        ConnectionChange {
            address: Some(address.to_owned()),
            token,
            ..ConnectionChange::default()
        }
    }

    fn said(changes: &[Change]) -> Vec<String> {
        let one = |one: &Change| format!("{}: {} -> {}", one.field, one.from, one.to);
        changes.iter().map(one).collect()
    }

    #[test]
    fn a_token_and_whose_account_is_whose_are_not_shown() {
        assert_eq!(format!("{:?}", token().unwrap()), "SealedToken");
        let known = KnownAccount {
            member: MembershipId::new(),
            id: Some("robin@example.com".to_owned()),
            known_as: vec!["robin@example.com".to_owned()],
            other_id: Some("robin".to_owned()),
            not_theirs: Vec::new(),
        };
        assert!(!format!("{known:?}").contains("robin"));
    }

    /// Refusal R40. One place is one however it is written, so that what is there is not taken for what is elsewhere.
    #[test]
    fn a_place_that_is_written_otherwise_is_the_same() {
        let at = "https://app.example.com/a%2Fb/scim~1";
        for same in [
            "https://APP.example.com:443/a%2fb/scim~1/",
            "https://app.example.com./a%2Fb/scim~1",
            "https://app.example.com//a%2Fb///scim~1//",
            "https://app.example.com/a%2Fb/%73c%69m%7E1",
            "https://app.example.com/x/../a%2Fb/./scim%7e%31",
        ] {
            assert!(is_one_place(at, same) && is_one_place(same, at), "{same}");
        }
        for other in [
            "https://app.example.com/a/b/scim~1",
            "https://app.example.com/a%252Fb/scim~1",
            "https://app.example.com/a%2Fb/SCIM~1",
            "https://app.example.com/a%2Fb",
            "https://app.example.com/a%2Fb/scim~1%",
            "https://app.example.com:8443/a%2Fb/scim~1",
            "http://app.example.com/a%2Fb/scim~1",
            "https://example.com/a%2Fb/scim~1",
            "https://name@app.example.com/a%2Fb/scim~1",
        ] {
            assert!(!is_one_place(at, other), "{other}");
        }
        let odd = "https://app.example.com/%zz/%2";
        assert!(is_one_place(odd, odd));
    }

    /// Refusal R40. Customers of an app can have one host, each with a path of their own.
    #[test]
    fn what_is_known_of_accounts_goes_to_no_other_place() {
        let at = |address: &str| Connection {
            address: address.to_owned(),
            ..connection()
        };
        let was = at("https://app.example.com/scim/v2/one");
        for (other, is_elsewhere) in [
            ("https://app.example.com/scim/v2/two", true),
            ("https://app.example.com/scim/v2", true),
            ("https://other.example.com/scim/v2/one", true),
            ("https://APP.example.com:443/scim/v2/one/", false),
        ] {
            assert_eq!(was.is_elsewhere(&at(other)), is_elsewhere, "{other}");
        }
    }

    /// Refusal R40.
    #[test]
    fn a_token_goes_to_no_host_but_the_one_it_was_given_for() {
        let was = connection();
        for elsewhere in [
            "https://evil.example.com/scim/v2",
            "https://app.example.com.evil.example.com/scim/v2",
            "https://app.example.com:444/scim/v2",
            "http://app.example.com/scim/v2",
        ] {
            let refused = to(elsewhere, None).apply(Some(&was));
            assert_eq!(refused, Err(ProvisioningFailure::TokenAgain), "{elsewhere}");
            let (becomes, changes) = to(elsewhere, token()).apply(Some(&was)).unwrap();
            assert_eq!(becomes.address, elsewhere);
            assert!(decides_over_accounts(&changes), "{elsewhere}");
        }
        for here in [
            "https://app.example.com/scim/v3",
            "https://APP.example.com:443/scim/v2",
        ] {
            let (_, changes) = to(here, None).apply(Some(&was)).unwrap();
            assert_eq!(changes.len(), 1);
            // The yes ends with it, and then nobody's account is closed until somebody looks.
            assert!(decides_over_accounts(&changes), "{here}");
        }
        for none in [
            "app.example.com",
            "mailto:robin@example.com",
            "https://",
            "?",
            "https://robin:sesame@app.example.com/scim",
            "https://app.example.com@evil.example.com/scim/v2",
            "https://:sesame@app.example.com/scim",
        ] {
            for was in [None, Some(&was)] {
                let refused = to(none, token()).apply(was);
                assert_eq!(refused, Err(ProvisioningFailure::AddressUnfit), "{none}");
            }
        }
    }

    #[test]
    fn a_connection_needs_an_address_and_a_token() {
        let missing = |what| Err(ProvisioningFailure::Missing(what));
        assert_eq!(to(HERE, None).apply(None), missing("token"));
        assert_eq!(to(" ", token()).apply(None), missing("address"));
        let without = ConnectionChange {
            token: token(),
            ..ConnectionChange::default()
        };
        assert_eq!(without.apply(None), missing("address"));

        let (becomes, changes) = to(&format!(" {HERE}\n"), token()).apply(None).unwrap();
        assert_eq!(becomes, connection());
        let first = [
            format!("provisioning.address:  -> {HERE}"),
            "provisioning.token:  -> given".to_owned(),
        ];
        assert_eq!(said(&changes), first);
        // The same again is no change, but for a token, which can be another one.
        let (_, changes) = to(HERE, None).apply(Some(&becomes)).unwrap();
        assert_eq!(changes, []);
        let (_, changes) = to(HERE, token()).apply(Some(&becomes)).unwrap();
        assert_eq!(said(&changes), first[1..]);
    }

    /// Everything that can be set is told, by the word that it is kept as, and it is what waits for a person that
    /// says so.
    #[test]
    fn each_setting_is_told_and_what_decides_over_accounts_waits() {
        let change = |ways: fn(&mut Ways)| {
            let mut other = Ways::default();
            ways(&mut other);
            ConnectionChange {
                ways: Some(other),
                ..ConnectionChange::default()
            }
        };
        let closing = |closing| ConnectionChange {
            closing: Some(closing),
            ..ConnectionChange::default()
        };
        let puts_right = |puts_right| ConnectionChange {
            puts_right: Some(puts_right),
            ..ConnectionChange::default()
        };
        let usual = connection();
        let bold = Connection {
            closing: Closing::Delete,
            puts_right: true,
            ways: Ways {
                external_ids: ExternalIds::NotKept,
                ..Ways::default()
            },
            ..connection()
        };
        for (was, change, told, waits) in [
            (
                &usual,
                closing(Closing::Delete),
                "closing: deactivate -> delete",
                true,
            ),
            (
                &bold,
                closing(Closing::Deactivate),
                "closing: delete -> deactivate",
                false,
            ),
            (&usual, puts_right(true), "puts_right: false -> true", true),
            (&bold, puts_right(false), "puts_right: true -> false", false),
            (
                &usual,
                change(|ways| ways.external_ids = ExternalIds::KeptAsMade),
                "external_ids: kept -> kept_as_made",
                true,
            ),
            (
                &bold,
                change(|_| {}),
                "external_ids: not_kept -> kept",
                true,
            ),
            (
                &usual,
                change(|ways| ways.keeps_user_name = false),
                "keeps_user_name: true -> false",
                false,
            ),
            (
                &usual,
                change(|ways| ways.finds_by_external_id = false),
                "finds_by_external_id: true -> false",
                false,
            ),
            (
                &usual,
                change(|ways| ways.finds_by_address = FindsByAddress::Never),
                "finds_by_address: standard -> never",
                false,
            ),
            (
                &usual,
                change(|ways| ways.changes = Changes::PatchTogether),
                "changes: patch -> patch_together",
                false,
            ),
            (
                &usual,
                change(|ways| ways.closed_holds_address = false),
                "closed_holds_address: true -> false",
                false,
            ),
            (
                &usual,
                change(|ways| ways.groups = false),
                "groups: true -> false",
                false,
            ),
            (
                &usual,
                change(|ways| ways.plain_json = true),
                "plain_json: false -> true",
                false,
            ),
        ] {
            let (becomes, changes) = change.apply(Some(was)).unwrap();
            assert_eq!(said(&changes), [format!("provisioning.{told}")]);
            assert_eq!(decides_over_accounts(&changes), waits, "{told}");
            assert_ne!(&becomes, was);
            if let Some(ways) = change.ways {
                assert_eq!(becomes.ways, ways);
            }
        }

        // Nothing is done in a new one before a person says yes to it, but these two are for later as well.
        let first = |change: ConnectionChange| {
            let change = ConnectionChange {
                address: Some(HERE.to_owned()),
                token: token(),
                ..change
            };
            decides_over_accounts(&change.apply(None).unwrap().1)
        };
        assert!(!first(change(
            |ways| ways.external_ids = ExternalIds::NotKept
        )));
        assert!(first(closing(Closing::Delete)) && first(puts_right(true)));
        let gone = disconnected(&usual);
        assert_eq!(
            said(std::slice::from_ref(&gone)),
            [format!("provisioning.address: {HERE} -> ")]
        );
        assert!(!decides_over_accounts(std::slice::from_ref(&gone)));
        // What people said yes to goes with it, as soon as there is anything of that kind.
        assert_eq!(forgotten(0), None);
        let known = forgotten(3).unwrap();
        assert_eq!(
            said(std::slice::from_ref(&known)),
            ["provisioning.known: 3 -> 0"]
        );
        assert!(decides_over_accounts(&[gone, known]));
    }

    /// The database keeps the ways as JSON and the rest by its word, and both are the same names.
    #[test]
    fn a_word_is_the_same_wherever_it_is_kept() {
        fn both<T: Serialize>(all: &[T], word: fn(&T) -> &'static str) {
            for one in all {
                assert_eq!(serde_json::to_value(one).unwrap(), word(one));
            }
        }
        both(ExternalIds::ALL, |one| one.as_str());
        both(FindsByAddress::ALL, |one| one.as_str());
        both(Changes::ALL, |one| one.as_str());
        both(Closing::ALL, |one| one.as_str());
        let read = serde_json::from_str::<Ways>("{}").unwrap();
        assert_eq!(read, Ways::default());
        assert!(serde_json::from_str::<Ways>(r#"{"of_tomorrow": true}"#).is_err());
    }
}
