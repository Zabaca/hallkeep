//! The accounts that people have in an app, and how Hallkeep looks after them (ticket 33).
//!
//! What an app says of an account is text that nobody here wrote. It is shown to whoever manages apps and to no agent, which
//! gets the numbers and who of here it is about. The store leaves it out.

use std::collections::BTreeMap;

use axum::http::Method;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::provisioning::{
    ANSWERED_AT_ONCE, AccountTold, AppSetup, Changes, Closing, Connection, ConnectionChange,
    ExternalIds, FindsByAddress, Kind, Look, Part, Preview, ProvisionedApp, ProvisioningFailure,
    Puzzle, Read as Print, SHOWN_FOR, SealedToken, ShownLine, State, StepTold, StillUsed, Stopped,
    Untried, Waiting, Ways, YesTo, deletions_in_a_day,
};
use hallkeep_core::{
    App, AppId, Failure, MayTry, MembershipId, Named, Permission, PreviewId, Ref, Role,
    TRIES_OF_APPS, Thing,
};
use hallkeep_keys::app_token_place;
use serde::Serialize;
use serde_json::Value;
use time::{Duration, OffsetDateTime};
use tokio::time::timeout;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Fields, Read, each, flag, object, text, wrong};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Parameter, Route, Takes, an_id, limit};
use crate::shown::{List, Note, RoleShown, Short, Who};
use crate::{Storage, rules};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[("preview", "The id of a preview of the accounts in an app.")];

/// Each [`Kind`] by its name.
const KINDS: &[&str] = &[
    "asks",
    "delete",
    "delete_at_once",
    "make",
    "match",
    "change",
    "turn_off",
    "fits",
    "address_taken",
    "not_told",
    "stays",
    "of_others",
    "of_nobody",
];

/// Shorter than any request may take, so that it is told that the app is slow, and not Hallkeep.
const TRIED_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/provisioning",
            "list_provisioning_to_see_to",
            "Lists the apps in which accounts wait for a person, or of which Hallkeep asks nothing any more.",
            Permission::ManageApps,
            Shape::of::<ToSeeToShown>(),
            to_see_to,
        ),
        Route::inside(
            Method::POST,
            "/apps/{app}/provisioning/again",
            "try_accounts_again",
            "Has what an app refused, or what was tried for a day and given up, tried again.",
            Permission::ManageApps,
            Shape::of::<ProvisioningShown>(),
            again,
        )
        .more("It allows nothing that was not allowed before. What takes a yes is asked again, also where one was said and the app then refused.")
        .tells_version(),
        Route::inside(
            Method::GET,
            "/apps/{app}/provisioning",
            "get_provisioning",
            "Shows whether and how Hallkeep looks after the accounts that people have in an app.",
            Permission::Read,
            Shape::of::<ProvisioningShown>(),
            show,
        )
        .more("The token is never shown.")
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/apps/{app}/provisioning",
            "change_provisioning",
            "Connects an app by SCIM 2.0, or changes what is sent of how it is connected.",
            Permission::ManageApps,
            Shape::of::<ProvisioningShown>(),
            change,
        )
        .more("A new connection needs `address` and `token`. With another host, the token has to be given again. A token goes with its `address`, or with `If-Match` where the address that is kept is meant. At another address, also one with only another path, nothing is known of the accounts any more, and those at the one before stay as they are. A token is tried at once: the app is asked for one account, and nothing is saved when it does not let Hallkeep in. Two apps of one organization cannot be at one address. Nothing is done in the app before somebody has seen what it would be and said yes to it.")
        .takes::<ProvisioningToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::DELETE,
            "/apps/{app}/provisioning",
            "remove_provisioning",
            "Has Hallkeep look after the accounts in an app no more.",
            Permission::ManageApps,
            Shape::of::<ProvisioningShown>(),
            remove,
        )
        .more("It closes nobody's account. Each stays as it is in the app, also when its person leaves, until the app is connected again or somebody closes it there. The answer says how many those are.")
        .versioned()
        .tells_version(),
        Route::inside(
            Method::POST,
            "/apps/{app}/provisioning/workspace",
            "say_whose_workspace",
            "Says that nobody outside the organization uses the workspace at the app, or takes that back.",
            Permission::ManageApps,
            Shape::of::<ProvisioningShown>(),
            say_whose,
        )
        .more("Hallkeep cannot see who else uses the workspace that a token leads to. Until somebody has said that it is this organization's alone, a person is asked about each account whose person loses the app, and none is deleted. After that they are turned off or deleted without asking, also if somebody outside this organization uses them. It counts until the app has another token or address. For accounts of owners only an owner's word counts: after another one, a person is still asked about each until an owner says it too. When an agent asks, a person has to allow it.")
        .takes::<WhoseWorkspace>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::GET,
            "/apps/{app}/provisioning/preview",
            "get_accounts_preview",
            "Shows what would be done with the accounts in an app, in numbers, as it was read last.",
            Permission::Read,
            Shape::of::<LookShown>(),
            look,
        ),
        Route::inside(
            Method::POST,
            "/apps/{app}/provisioning/preview",
            "preview_accounts",
            "Has the list of accounts in an app read, to see what would be done.",
            Permission::ManageApps,
            Shape::of::<LookShown>(),
            ask,
        )
        .more("Nothing is changed in the app. It takes from seconds to minutes: ask with `GET .../provisioning/preview` until `under_way` is null. When the list could not be read, it is tried again by itself for a day, more and more seldom. Asked for again meanwhile, it is tried now, about once a minute at most."),
        Route::inside(
            Method::GET,
            "/apps/{app}/provisioning/preview/{preview}/lines",
            "list_preview_lines",
            "Lists what a preview says of each person, and of each account that is nobody's here. Whatever waits for somebody comes first.",
            Permission::ManageApps,
            Shape::list_of::<LineShown>(),
            lines,
        )
        .more("An agent gets the people here and what would be done, and nothing of what the app says.")
        .lists(&[Parameter {
            name: "kind",
            what: "Only the lines of this kind, as the preview counts them.",
            example: "make",
            takes: Takes::OneOf(KINDS),
        }]),
        Route::inside(
            Method::POST,
            "/apps/{app}/provisioning/preview/{preview}/yes",
            "agree_to_preview",
            "Says yes to what a preview shows. From the first yes on, Hallkeep looks after the accounts in the app.",
            Permission::ManageApps,
            Shape::of::<LookShown>(),
            agree,
        )
        .more("`usual` covers what is made, matched, changed and turned off, and `deletions` what is deleted for good. Neither covers what stands under `asks`: that takes a yes for each. A preview is good for an hour, and only as long as the connection and who can open the app stay as they were, and nobody says of an account that `part` covers that it is not theirs. When an agent asks, a person has to allow it within that hour.")
        .takes::<PartToAgree>(),
        Route::inside(
            Method::GET,
            "/apps/{app}/provisioning/waiting",
            "list_waiting_accounts",
            "Lists whose accounts in an app wait for a person, and what a yes would mean.",
            Permission::ManageApps,
            Shape::list_of::<WaitingShown>(),
            waiting,
        )
        .more("Those who have waited longest come first. An agent gets who it is and what a yes would mean, and nothing of what the app says.")
        .lists(&[]),
        Route::inside(
            Method::POST,
            "/apps/{app}/provisioning/waiting/yes",
            "agree_to_accounts",
            "Says yes to the accounts of some people, each as it was read.",
            Permission::ManageApps,
            Shape::of::<AccountsAgreed>(),
            agree_to_accounts,
        )
        .more("All of them or none. Several go together when `answer` is the same for all and none is `alone`. A yes counts for a day, and only as long as the account is as it was read. It takes a role that reaches everybody whom it names. When an agent asks, a person has to allow it, and is shown the account.")
        .takes::<AccountsToAgree>(),
        Route::inside(
            Method::POST,
            "/apps/{app}/provisioning/waiting/not-theirs",
            "say_account_not_theirs",
            "Says that the account in a question is not this person's, as it was read.",
            Permission::ManageApps,
            Shape::of::<ProvisioningShown>(),
            say_not_theirs,
        )
        .more("Nothing is done in the app, and the question is over. The same is asked again only when something else in the account points to them: their id, or an address or a name of theirs that was not in it. As long as it has their address, no other account is made for them, which the preview counts under `address_taken`. A later yes to the account takes this back. It takes the role that a yes takes. When an agent asks, a person has to allow it, and is shown the account.")
        .takes::<AccountToAgree>()
        .tells_version(),
    ]
}

/// A word of `core` with what it means, for the description.
macro_rules! told {
    ($(#[$of:meta])* $name:ident = $core:ident { $($(#[$doc:meta])* $value:ident,)+ }) => {
        #[derive(Clone, Copy, Serialize, ToSchema)]
        $(#[$of])*
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($(#[$doc])* $value,)+
        }

        impl From<$core> for $name {
            fn from(one: $core) -> Self {
                match one {
                    $($core::$value => Self::$value,)+
                }
            }
        }
    };
}

told!(
    /// What is done with an account that somebody should no longer have.
    #[schema(as = Closing, example = "deactivate")]
    ClosingShown = Closing {
        /// It is turned off, and can be opened again.
        Deactivate,
        /// It is deleted, with whatever the app deletes along with it.
        Delete,
    }
);

told!(
    /// What becomes of `externalId`, our id for a person.
    #[schema(as = ExternalIds, example = "kept")]
    ExternalIdsShown = ExternalIds {
        /// The app keeps it, and takes another one later.
        Kept,
        /// It stays what it was when the account was made.
        KeptAsMade,
        /// An account is known by the app's own id and by address alone.
        NotKept,
    }
);

told!(
    /// How an account is found by one of its addresses.
    #[schema(as = FindsByAddress, example = "standard")]
    FindsByAddressShown = FindsByAddress {
        /// By `emails.value`.
        Standard,
        /// By `email`, a name that the standard does not have.
        Email,
        /// Not at all, or only as the app itself writes it. The whole list is read then.
        Never,
    }
);

told!(
    /// How an account is changed, and closed.
    #[schema(as = AccountChanges, example = "patch")]
    ChangesShown = Changes {
        /// PATCH, with one operation for each field.
        Patch,
        /// PATCH, with one operation that has all fields as its value.
        PatchTogether,
        /// PUT, for an app that takes no PATCH.
        Put,
    }
);

told!(
    /// What one line of a preview is about.
    #[schema(as = PreviewKind, example = "asks")]
    KindShown = Kind {
        /// Only a person can say whose account it is, for each by itself.
        Asks,
        /// The account would be deleted, which takes a yes of its own.
        Delete,
        /// It is deleted without a yes as soon as it is their turn, since the app is looked after already and closing is
        /// deleting. There is a limit for a day, and what is over it waits for a person.
        DeleteAtOnce,
        /// One is made for them.
        Make,
        /// One is there with their address and nobody else's. It becomes theirs, and is opened if it is closed.
        Match,
        /// What the app says of them is another name, address or id than it should be, or it is closed.
        Change,
        /// It is closed and not deleted.
        TurnOff,
        /// It is as it should be.
        Fits,
        /// None is made for them, since one has their address of which somebody has said that it is not theirs.
        AddressTaken,
        /// They have not shown that their address is theirs, so the app may not be told of them. None is made, and the
        /// one that is known as theirs stays as it was. It is in the line.
        NotTold,
        /// It is no longer theirs by this organization, and stays as it is because they still have the app.
        Stays,
        /// An account that has to do with somebody here and is not to be theirs. Nothing is done with it.
        OfOthers,
        /// Hallkeep knows nothing of whose it is, and never touches it.
        OfNobody,
    }
);

told!(
    /// What a yes to somebody's account means.
    #[schema(as = AccountYes, example = "take_over")]
    YesToShown = YesTo {
        /// It is theirs, with all addresses that are in it, and is kept as it should be from now on.
        Theirs,
        /// The same for one with an id from another system, or of somebody who has left (`had_by`).
        TakeOver,
        /// The same for one that is somebody else's here (`had_by`), who has it no more after that.
        HandOver,
        /// It is theirs, and is closed.
        TurnOff,
        /// It is theirs, and is deleted for good.
        Delete,
        /// It is not theirs. The log says this of an answer. No yes means it.
        NotTheirs,
    }
);

/// How far an app is connected.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ProvisioningState, example = "on")]
pub enum StateShown {
    NotConnected,
    /// Nobody has said yes to what would be done, so nothing is.
    SettingUp,
    On,
    /// It has another token, and nothing is written before an account that is known was found with it.
    NewToken,
    /// Nothing is asked of it until somebody has changed its connection. `notes` says why.
    Stopped,
}

/// How Hallkeep looks after the accounts in an app.
#[derive(Serialize, ToSchema)]
#[schema(as = Provisioning)]
pub struct ProvisioningShown {
    app: Short,
    state: StateShown,
    /// Null when it is not connected.
    #[schema(required = true)]
    connection: Option<ConnectionShown>,
    /// Of how many people an account in the app is known, or an address by which there can be one.
    #[schema(example = 41)]
    known: u32,
    /// How many accounts wait for somebody's word by name. The list of them can be a few shorter: where one account was
    /// asked about for two people and one has got it, the other is in no list until that is done. Whoever is listed with
    /// the reason `not_told` waits for nobody's word, and is not counted.
    #[schema(example = 6)]
    waiting: u32,
    /// How many have a yes that is not carried out yet.
    #[schema(example = 0)]
    being_done: u32,
    /// Whether somebody has said that nobody outside the organization uses the workspace at the app. Until then a person is
    /// asked about the account of whoever loses the app, and it is not deleted. When it was not an owner who said it, that goes
    /// on for the accounts of owners, until an owner says it too.
    #[schema(example = false)]
    own_workspace: bool,
    /// How many of those who wait do so for nothing else, at most. Their accounts are closed when you say it. Those of owners
    /// are among them only when you are one.
    #[schema(example = 4)]
    closed_when_said: u32,
    /// How many accounts of owners wait for an owner. They wait on when anybody else says whose the workspace is.
    #[schema(example = 0)]
    waiting_for_owner: u32,
    /// How many are deleted within 24 hours without a word, by how many are known now. The rest is asked about.
    #[schema(example = 8)]
    deletions_in_a_day: u64,
    /// The app's: it goes up with each change of either. Send it as `If-Match` with a change that rests on what you
    /// read.
    #[schema(example = 2)]
    version: i64,
    /// What is still to be done, or to be known.
    notes: Vec<Note>,
}

/// How an app is connected, without its token.
#[derive(Serialize, ToSchema)]
#[schema(as = ProvisioningConnection)]
pub struct ConnectionShown {
    /// The one below which the app has its `Users`.
    #[schema(example = "https://app.example.com/scim/v2")]
    address: String,
    closing: ClosingShown,
    /// Whether the differences that are found each night are put right, or only shown.
    #[schema(example = false)]
    puts_right: bool,
    ways: WaysShown,
}

/// How an app does what the standard leaves open.
#[derive(Serialize, ToSchema)]
#[schema(as = ProvisioningWays)]
pub struct WaysShown {
    external_ids: ExternalIdsShown,
    /// Whether the app keeps the user name that it is sent, and makes none of its own out of it.
    #[schema(example = true)]
    keeps_user_name: bool,
    /// Whether the app finds an account by `externalId`.
    #[schema(example = true)]
    finds_by_external_id: bool,
    finds_by_address: FindsByAddressShown,
    changes: ChangesShown,
    /// Whether a closed account still holds its address, so that nobody else can have it.
    #[schema(example = true)]
    closed_holds_address: bool,
    /// Whether the app has groups. Nothing uses it yet.
    #[schema(example = true)]
    groups: bool,
    /// Whether the app wants `application/json` where the standard has `application/scim+json`.
    #[schema(example = false)]
    plain_json: bool,
}

/// What to change of how an app is connected.
#[derive(ToSchema)]
#[schema(example = json!({
    "address": "https://app.example.com/scim/v2",
    "token": "...",
    "closing": "deactivate"
}))]
#[allow(dead_code, reason = "it describes what `change` reads")]
pub struct ProvisioningToChange {
    /// What the app's settings name as the address for SCIM. It begins with https:// and has nothing after a question
    /// mark.
    #[schema(max_length = 1024, nullable = false)]
    address: Option<String>,
    /// The app makes it in its settings for SCIM. It is kept sealed, and never shown again.
    #[schema(max_length = 4096, nullable = false)]
    token: Option<String>,
    /// Without it, `deactivate` when the connection is new.
    #[schema(nullable = false)]
    closing: Option<ClosingShown>,
    /// Without it, false when the connection is new.
    #[schema(nullable = false)]
    puts_right: Option<bool>,
    #[schema(nullable = false)]
    ways: Option<WaysToChange>,
}

/// Only what is sent is changed. In a new connection, whatever is left out is as most apps have it.
#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what `change` reads")]
pub struct WaysToChange {
    #[schema(nullable = false)]
    external_ids: Option<ExternalIdsShown>,
    #[schema(nullable = false)]
    keeps_user_name: Option<bool>,
    #[schema(nullable = false)]
    finds_by_external_id: Option<bool>,
    #[schema(nullable = false)]
    finds_by_address: Option<FindsByAddressShown>,
    #[schema(nullable = false)]
    changes: Option<ChangesShown>,
    #[schema(nullable = false)]
    closed_holds_address: Option<bool>,
    #[schema(nullable = false)]
    groups: Option<bool>,
    #[schema(nullable = false)]
    plain_json: Option<bool>,
}

/// The last look at the accounts in an app.
#[derive(Serialize, ToSchema)]
#[schema(as = AccountsLook)]
pub struct LookShown {
    /// A list that somebody asked for and that is not read yet.
    #[schema(required = true)]
    under_way: Option<UnderWayShown>,
    /// A list that somebody asked for and that could not be read for a day, so that it is tried no more. Null once another
    /// one is asked for or was read, and after a week.
    #[schema(required = true, example = json!(null))]
    ended: Option<EndedShown>,
    /// Null when there is none, or it is older than a week.
    #[schema(required = true)]
    last: Option<PreviewShown>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = LookEnded)]
pub struct EndedShown {
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    at: OffsetDateTime,
    /// Why it did not come to anything the last time.
    #[schema(example = "The app does not answer.")]
    why: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = LookUnderWay)]
pub struct UnderWayShown {
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    since: OffsetDateTime,
    /// Why it did not come to anything the last time. It is tried again.
    #[schema(required = true, example = json!(null))]
    trouble: Option<String>,
}

/// What would be done with the accounts in an app.
#[derive(Serialize, ToSchema)]
#[schema(as = AccountsPreview)]
pub struct PreviewShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    made_at: OffsetDateTime,
    /// Until when somebody can say yes to it, if nothing changes before.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T10:30:00Z")]
    good_until: OffsetDateTime,
    /// Whether somebody of the organization asked for it. Otherwise it is the look that Hallkeep takes by itself each day,
    /// or whoever runs the machine asked for it there.
    #[schema(example = true)]
    asked_for: bool,
    /// How many there are of each kind.
    counts: PreviewCounts,
    /// Of how many of each kind somebody had said, before this was read, that the account in it is not this person's. A yes
    /// to them takes that back. Among the lines of a kind they come first.
    said_not_theirs: PreviewCounts,
    /// Accounts that the app counts and does not show. While there are any, nobody new gets an account, since they may
    /// have one already.
    #[schema(example = 0)]
    unread: u32,
    /// How many accounts that are known the app's list leaves out. It may leave out others too.
    #[schema(example = 0)]
    left_out: u32,
    /// When somebody said yes to it. The log says who.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(required = true, value_type = Option<String>, format = DateTime, example = json!(null))]
    agreed_at: Option<OffsetDateTime>,
    /// When somebody said yes to its deletions, which take a yes of their own.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(required = true, value_type = Option<String>, format = DateTime, example = json!(null))]
    deletions_agreed_at: Option<OffsetDateTime>,
}

/// How many there are of each kind.
#[derive(Serialize, ToSchema)]
pub struct PreviewCounts {
    #[schema(example = 6)]
    asks: u32,
    #[schema(example = 0)]
    delete: u32,
    #[schema(example = 0)]
    delete_at_once: u32,
    #[schema(example = 3)]
    make: u32,
    #[schema(example = 41)]
    r#match: u32,
    #[schema(example = 2)]
    change: u32,
    #[schema(example = 1)]
    turn_off: u32,
    #[schema(example = 0)]
    fits: u32,
    #[schema(example = 0)]
    address_taken: u32,
    #[schema(example = 0)]
    not_told: u32,
    #[schema(example = 0)]
    stays: u32,
    #[schema(example = 0)]
    of_others: u32,
    #[schema(example = 12)]
    of_nobody: u32,
}

#[derive(Serialize, ToSchema)]
#[schema(as = PreviewLine)]
pub struct LineShown {
    /// Null for an account that is nobody's here.
    #[schema(required = true)]
    person: Option<Who>,
    /// Theirs here.
    #[schema(required = true, example = "robin@example.com")]
    address: Option<String>,
    kind: KindShown,
    /// Whether somebody had said, before this was read, that the account in it is not this person's. A yes to it takes that
    /// back.
    #[schema(example = false)]
    said_not_theirs: bool,
    /// Others here whom it has to do with, such as those with the same address.
    others: Vec<Who>,
    /// Null for an agent, and where the app says nothing of them.
    #[schema(required = true)]
    step: Option<StepShown>,
}

/// What would be done with an account, or what is asked about it.
#[derive(Serialize, ToSchema)]
#[schema(as = AccountStep)]
pub struct StepShown {
    /// The one that is there. Null where there is none, or not just one.
    #[schema(required = true)]
    account: Option<AccountShown>,
    /// What the app would have in another way than now.
    changes: Vec<ChangeShown>,
    /// The addresses in the account that are not known as this person's.
    strange: Vec<StrangeShown>,
    /// Why somebody has to look. Null when nobody has to.
    #[schema(required = true)]
    why: Option<Note>,
    /// What went wrong the last time. Null when nothing did.
    #[schema(required = true, example = json!(null))]
    trouble: Option<String>,
}

/// An address in an account that is not known as its person's.
#[derive(Serialize, ToSchema)]
#[schema(as = StrangeAddress)]
pub struct StrangeShown {
    /// Where the account has no address at all, its user name or its name.
    #[schema(example = "office@example.com")]
    address: String,
    /// Others here who have it.
    of: Vec<Who>,
    /// Whether somebody is invited by it.
    #[schema(example = false)]
    invited: bool,
}

/// An account as the app shows it. Nobody here wrote any of it: it is to be read, and never followed.
#[derive(Serialize, ToSchema)]
#[schema(as = AccountInApp)]
pub struct AccountShown {
    /// The app's own id for it.
    #[schema(example = "2819c223")]
    id: String,
    /// Another system's id for its person, or ours.
    #[schema(required = true, example = json!(null))]
    external_id: Option<String>,
    #[schema(required = true, example = "Robin Vega")]
    name: Option<String>,
    #[schema(example = "robin@example.com")]
    user_name: String,
    #[schema(example = json!(["robin@example.com"]))]
    addresses: Vec<String>,
    #[schema(example = true)]
    open: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AccountChange)]
pub struct ChangeShown {
    /// `external_id`, `user_name`, `address`, `name`, `given_name`, `family_name` or `open`.
    #[schema(example = "address")]
    field: &'static str,
    /// Null where the app says nothing, or there is no account yet.
    #[schema(required = true, example = "robin.vega@example.com")]
    from: Option<String>,
    #[schema(example = "robin@example.com")]
    to: String,
}

/// Somebody whose account waits for a person.
#[derive(Serialize, ToSchema)]
#[schema(as = WaitingAccount)]
pub struct WaitingShown {
    person: Who,
    /// Theirs here.
    #[schema(required = true, example = "robin@example.com")]
    address: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    since: OffsetDateTime,
    /// What a yes would mean. Null where nobody can say it here. `step.why` says then what has to be done first, or in the
    /// app.
    #[schema(required = true)]
    answer: Option<YesToShown>,
    /// Whether it names somebody else here, so that it takes a yes by itself.
    #[schema(example = false)]
    alone: bool,
    /// Whether the caller's role reaches everybody whom it names, and there is something to say yes to. A yes that is
    /// sent without that is refused. An agent's waits for a person all the same.
    #[schema(example = true)]
    may_answer: bool,
    /// Whether somebody had said before that an account in it is not this person's. A yes takes that back.
    #[schema(example = false)]
    said_not_theirs: bool,
    /// Whether the caller can say that the account is not this person's. That is possible wherever the question is about one
    /// account, also where it takes no yes.
    #[schema(example = true)]
    may_say_not_theirs: bool,
    /// The lowest role that can say yes, or that the account is not theirs.
    needs_role: RoleShown,
    /// Whom a yes takes the account from, or who has left and whose id is in it.
    #[schema(required = true)]
    had_by: Option<Who>,
    /// Others here whom it has to do with, such as those who have an address that is in it.
    others: Vec<Who>,
    /// What took the app from them, of somebody who should have no account. Null where the log does not say.
    #[schema(required = true)]
    lost: Option<LostShown>,
    /// Which question this is. Send it with a yes, which is then to this one and to no later one.
    #[schema(example = "n4bQgYhMfWWaL-qgxVrQFaO_TxsrC4Is0V1sFbDwCgg")]
    read: String,
    /// Null for an agent.
    #[schema(required = true)]
    step: Option<StepShown>,
}

/// What took an app from somebody.
#[derive(Serialize, ToSchema)]
#[schema(as = LostApp)]
pub struct LostShown {
    /// The entry of the audit log that says it.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    entry: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    at: OffsetDateTime,
    #[schema(example = "group_member_removed")]
    kind: String,
    /// The group that led them to the app, where it was by one.
    #[schema(required = true, example = "Staff")]
    group: Option<String>,
    /// Who did it, by the name they had then.
    #[schema(required = true, example = "Kim Lee")]
    by: Option<String>,
}

/// Whose the workspace at an app is.
#[derive(ToSchema)]
#[schema(example = json!({ "own": true, "closes": 4 }))]
#[allow(dead_code, reason = "it describes what `say_whose` reads")]
pub struct WhoseWorkspace {
    /// True when nobody outside the organization uses it, and false to take that back.
    own: bool,
    /// With `true`: what the connection has under `closed_when_said`, as you have read it.
    #[schema(nullable = false)]
    closes: Option<u32>,
}

/// Which part of a preview somebody says yes to.
#[derive(ToSchema)]
#[schema(example = json!({ "part": "usual" }))]
#[allow(dead_code, reason = "it describes what `agree` reads")]
pub struct PartToAgree {
    /// `usual`, or `deletions`.
    part: String,
}

#[derive(ToSchema)]
#[schema(example = json!({ "accounts": [{
    "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
    "read": "n4bQgYhMfWWaL-qgxVrQFaO_TxsrC4Is0V1sFbDwCgg"
}] }))]
#[allow(dead_code, reason = "it describes what `agree_to_accounts` reads")]
pub struct AccountsToAgree {
    /// Up to 100.
    accounts: Vec<AccountToAgree>,
}

#[derive(ToSchema)]
#[schema(example = json!({
    "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
    "read": "n4bQgYhMfWWaL-qgxVrQFaO_TxsrC4Is0V1sFbDwCgg"
}))]
#[allow(
    dead_code,
    reason = "it describes what `agree_to_accounts` and `say_not_theirs` read"
)]
pub struct AccountToAgree {
    person: Uuid,
    /// As the list of those who wait has it.
    read: String,
}

#[derive(Serialize, ToSchema)]
pub struct AccountsAgreed {
    /// To how many accounts it was.
    #[schema(example = 3)]
    agreed: usize,
}

fn wanted<S>(call: &Call<S>) -> Result<Ref<AppId>, Problem> {
    call.reference("app", AppId::from_uuid, Thing::App)
}

fn person(named: Named<MembershipId>) -> Who {
    Who::of(named, MembershipId::as_uuid)
}

fn people(all: Vec<Named<MembershipId>>) -> Vec<Who> {
    all.into_iter().map(person).collect()
}

impl From<Connection> for ConnectionShown {
    fn from(is: Connection) -> Self {
        Self {
            address: is.address,
            closing: is.closing.into(),
            puts_right: is.puts_right,
            ways: WaysShown {
                external_ids: is.ways.external_ids.into(),
                keeps_user_name: is.ways.keeps_user_name,
                finds_by_external_id: is.ways.finds_by_external_id,
                finds_by_address: is.ways.finds_by_address.into(),
                changes: is.ways.changes.into(),
                closed_holds_address: is.ways.closed_holds_address,
                groups: is.ways.groups,
                plain_json: is.ways.plain_json,
            },
        }
    }
}

impl ProvisioningShown {
    /// `at` is the address of the app's own settings in the API.
    fn of(is: ProvisionedApp, by: Role, at: &str) -> Self {
        let mut notes = Vec::new();
        let closed = is.closed_by_word_of(by);
        if is.forgotten > 0 {
            notes.push(stay_open(is.forgotten));
        }
        let state = match is.state {
            State::On => StateShown::On,
            State::SettingUp => {
                notes.push(Note::new(
                    "provisioning_not_agreed",
                    "Nobody has said yes to what would be done, so nothing is done in the app.",
                    format!("Have the app's accounts read with \"POST {at}/preview\" and look at what would be done. Then say yes to it with \"POST {at}/preview/{{preview}}/yes\"."),
                ));
                StateShown::SettingUp
            }
            State::NewToken => {
                notes.push(Note::new(
                    "provisioning_new_token",
                    "The app has another token. Nothing is written there before one of the accounts that are known was found with it.",
                    "Wait a few minutes, and look here again.",
                ));
                StateShown::NewToken
            }
            State::Stopped(why) => {
                let (detail, fix) = stopped(why);
                notes.push(Note::new("app_provisioning_stopped", detail, fix));
                StateShown::Stopped
            }
        };
        if !is.own_workspace {
            let deletes = is.connection.closing == Closing::Delete;
            let of_owners = is.closed_when_said - closed;
            notes.push(not_said_whose([closed, of_owners], deletes, at));
        } else if !is.said_by_owner {
            let wait = match is.of_owners {
                0 => String::new(),
                1 => " One waits now.".to_owned(),
                many => format!(" {many} wait now."),
            };
            notes.push(Note::new(
                "owners_accounts_wait",
                format!("Somebody who is not an owner, or an agent, has said that this workspace is this organization's alone. For accounts of owners that does not count: a person is still asked about each.{wait}"),
                format!("An owner can say it too, with \"POST {at}/workspace\", or answer about each by name, with \"GET {at}/waiting\"."),
            ));
        }
        Self {
            app: Short::of(is.app, AppId::as_uuid),
            state,
            connection: Some(is.connection.into()),
            known: is.known,
            waiting: is.waiting,
            being_done: is.being_done,
            own_workspace: is.own_workspace,
            closed_when_said: closed,
            waiting_for_owner: is.of_owners,
            deletions_in_a_day: deletions_in_a_day(is.known.into()),
            version: is.version,
            notes,
        }
    }
}

/// What is said for as long as nobody has said whose the workspace is, with how many wait for that, and how many more for an
/// owner's word. Whoever has chosen that accounts are deleted is told that these are not.
fn not_said_whose([many, of_owners]: [u32; 2], deletes: bool, at: &str) -> Note {
    let wait = match many {
        0 => String::new(),
        1 => " One account waits for that.".to_owned(),
        many => format!(" {many} accounts wait for that."),
    };
    let for_owner = match of_owners {
        0 => String::new(),
        1 => " One account of an owner waits for an owner's word.".to_owned(),
        many => format!(" {many} accounts of owners wait for an owner's word."),
    };
    let stay = if deletes {
        " One that is turned off by a yes until then stays in the app turned off, also after that. One that the app did not turn off is deleted only if somebody says yes to that too."
    } else {
        ""
    };
    Note::new(
        "workspace_not_said",
        format!(
            "Hallkeep cannot see whether anybody outside this organization uses this workspace too. So it asks about the account of whoever loses this app here, and deletes none.{stay}{wait}{for_owner}"
        ),
        format!(
            "Look in the app who uses it. If this workspace is this organization's alone, say so with \"POST {at}/workspace\". Accounts of whoever loses this app here are then turned off or deleted without asking, also if somebody outside this organization uses them. That can be taken back, and what was deleted by then stays gone."
        ),
    )
}

/// What is said when what was known of accounts is forgotten.
fn stay_open(many: u32) -> Note {
    let stay = if many == 1 {
        "One App account that was looked after stays as it is where it is. Nothing here can close it any more, also when its person leaves, unless the app is connected again.".to_owned()
    } else {
        format!(
            "{many} App accounts that were looked after stay as they are where they are. Nothing here can close them any more, also when their person leaves, unless the app is connected again."
        )
    };
    Note::new(
        "accounts_stay",
        stay,
        "Close in the app by hand whatever should not be open there.",
    )
}

fn not_connected(app: App, notes: Vec<Note>) -> ProvisioningShown {
    ProvisioningShown {
        app: Short {
            id: app.id.as_uuid(),
            name: app.name,
            title: app.title,
        },
        state: StateShown::NotConnected,
        connection: None,
        known: 0,
        waiting: 0,
        being_done: 0,
        own_workspace: false,
        closed_when_said: 0,
        waiting_for_owner: 0,
        deletions_in_a_day: deletions_in_a_day(0),
        version: app.version,
        notes,
    }
}

/// Where all of this is in the API, as the caller wrote it.
fn at_api<S>(call: &Call<S>) -> String {
    let (organization, app) = (call.organization(), call.name("app"));
    format!("/api/v1/organizations/{organization}/apps/{app}/provisioning")
}

fn answer(shown: &ProvisioningShown) -> Answer {
    Answer::of(shown).at_version(shown.version)
}

/// What there is to see to in apps.
#[derive(Serialize, ToSchema)]
#[schema(as = AccountsToSeeTo)]
pub struct ToSeeToShown {
    /// Only those in which there is something, by their titles.
    apps: Vec<AppToSeeToShown>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppToSeeTo)]
pub struct AppToSeeToShown {
    app: Short,
    /// Why nothing more is asked of the app, and what to do. Null when it is asked.
    #[schema(required = true)]
    stopped: Option<Note>,
    /// How many accounts wait for a person.
    #[schema(example = 2)]
    waiting: u32,
    /// Of those, how many the app refused, or were tried for a day.
    #[schema(example = 0)]
    not_done: u32,
}

async fn to_see_to<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let apps = call.storage.provisioning_to_see_to(&call.by).await;
    let apps = apps
        .map_err(failed)?
        .into_iter()
        .map(|one| AppToSeeToShown {
            app: Short::of(one.app, AppId::as_uuid),
            stopped: one.stopped.map(|why| {
                let (detail, fix) = stopped(why);
                Note::new("app_provisioning_stopped", detail, fix)
            }),
            waiting: one.waiting,
            not_done: one.not_done,
        });
    Ok(Answer::of(&ToSeeToShown {
        apps: apps.collect(),
    }))
}

async fn again<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let app = wanted(&call)?;
    let is = call.storage.try_accounts_again(&call.by, &app).await;
    Ok(answer(&ProvisioningShown::of(
        is.map_err(failed)?,
        call.by.role(),
        &at_api(&call),
    )))
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let is = call.storage.provisioning(&call.by, &wanted).await;
    if let Some(is) = is.map_err(failed)? {
        return Ok(answer(&ProvisioningShown::of(
            is,
            call.by.role(),
            &at_api(&call),
        )));
    }
    let app = call.storage.app(&call.by, &wanted).await.map_err(failed)?;
    let connect = Note::new(
        "app_not_provisioned",
        "Hallkeep does not look after the accounts in this app.",
        format!(
            "Connect it with \"PATCH {}\", with the address and a token that the app gives for SCIM.",
            at_api(&call)
        ),
    );
    Ok(answer(&not_connected(app, vec![connect])))
}

/// How long the address can be, which the database holds it to, and a token.
const ADDRESS: usize = 1024;
const TOKEN: usize = 4096;

/// What it is, is not repeated: a key can stand in it.
fn address(value: &Value) -> Read<String> {
    let sent = text(value)?.trim();
    if sent.is_empty() || sent.len() > ADDRESS || sent.contains(char::is_whitespace) {
        return wrong(
            format!("This is empty, longer than {ADDRESS} bytes, or has a space in it."),
            "Copy the address for SCIM from the app's settings, whole. It begins with https://.",
        );
    }
    Ok(sent.to_owned())
}

/// It is not repeated either.
fn token(value: &Value) -> Read<String> {
    let sent = text(value)?.trim();
    let is_fit = sent.bytes().all(|byte| byte.is_ascii_graphic());
    if sent.is_empty() || sent.len() > TOKEN || !is_fit {
        return wrong(
            format!(
                "This is empty, longer than {TOKEN} characters, or has one in it that no token has."
            ),
            "Copy the token from the app once more, whole and without a space.",
        );
    }
    Ok(sent.to_owned())
}

/// One of a few words.
fn word<T: Copy>(value: &Value, all: &[T], name: fn(T) -> &'static str) -> Read<T> {
    let sent = text(value)?;
    let found = all.iter().copied().find(|one| name(*one) == sent);
    found.map_or_else(
        || {
            let all: Vec<_> = all.iter().map(|one| name(*one)).collect();
            wrong(
                "There is no such choice.",
                format!("Give one of these: {}.", all.join(", ")),
            )
        },
        Ok,
    )
}

/// The ways with what was sent in the place of what is there.
fn ways(body: &mut Fields, is: Ways) -> Ways {
    let external_ids = body.may("external_ids", |value| {
        word(value, ExternalIds::ALL, ExternalIds::as_str)
    });
    let finds_by_address = body.may("finds_by_address", |value| {
        word(value, FindsByAddress::ALL, FindsByAddress::as_str)
    });
    let changes = body.may("changes", |value| {
        word(value, Changes::ALL, Changes::as_str)
    });
    let mut switch = |name, is| body.may(name, flag).unwrap_or(is);
    Ways {
        external_ids: external_ids.unwrap_or(is.external_ids),
        keeps_user_name: switch("keeps_user_name", is.keeps_user_name),
        finds_by_external_id: switch("finds_by_external_id", is.finds_by_external_id),
        finds_by_address: finds_by_address.unwrap_or(is.finds_by_address),
        changes: changes.unwrap_or(is.changes),
        closed_holds_address: switch("closed_holds_address", is.closed_holds_address),
        groups: switch("groups", is.groups),
        plain_json: switch("plain_json", is.plain_json),
    }
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let app = call.storage.app(&call.by, &wanted).await.map_err(failed)?;
    let was = call.storage.provisioning(&call.by, &wanted).await;
    let was = was.map_err(failed)?;
    // Read together with the address, so that a change after this is seen when it is saved.
    let version = was.as_ref().map_or(app.version, |was| was.version);
    let is = was.as_ref().map(|was| &was.connection);
    let mut body = std::mem::take(&mut call.body);
    let has_ways = body.has("ways");
    let is_now = is.map(|is| is.ways.clone()).unwrap_or_default();
    let ways = body.part("ways", |body| ways(body, is_now));
    let mut change = ConnectionChange {
        address: body.may("address", address),
        token: None,
        ways: has_ways.then_some(ways),
        closing: body.may("closing", |value| {
            word(value, Closing::ALL, Closing::as_str)
        }),
        puts_right: body.may("puts_right", flag),
    };
    let token = body.may("token", token);
    body.done(Some(()))?;
    // Whoever has read it before a change does not know to which address this would go by now.
    if call.version.is_some_and(|read| read != version) {
        return Err(Failure::VersionOld(version).into());
    }
    // It would go to the address that is kept, whoever has saved that one meanwhile.
    if let Some(is) =
        is.filter(|_| token.is_some() && change.address.is_none() && call.version.is_none())
    {
        return Err(Fault::new(
            "address",
            Code::FieldMissing,
            format!(
                "A token alone goes to the address that is kept, {}, and this does not say that it is the one you mean. Nothing was sent there or saved.",
                is.address
            ),
            format!("Send \"address\" with the token, or say what you have read with If-Match: \"{version}\"."),
        )
        .into());
    }
    if let Some(token) = &token {
        let place = app_token_place(call.by.organization(), app.id);
        let sealed = call.ring.seal(&place, token.as_bytes());
        let sealed = sealed.map_err(Problem::failed)?;
        change.token = Some(SealedToken(sealed.as_bytes().to_vec()));
    }
    let (becomes, _) = change.apply(is)?;
    if !call.provisioning.fits(&becomes) {
        return Err(ProvisioningFailure::AddressUnfit.into());
    }
    if let Some(token) = &token {
        // Whoever would be refused afterwards has nobody asked.
        let may = call
            .storage
            .may_try_app(&call.by, &wanted, &becomes.address, call.now)
            .await;
        if let MayTry::After(wait) = may.map_err(failed)? {
            return Err(tried_too_often(wait));
        }
        let tried = timeout(TRIED_WITHIN, call.provisioning.try_out(&becomes, token)).await;
        tried.unwrap_or(Err(Untried::Silent)).map_err(untried)?;
    }
    // What was tried is what is saved: the token goes to no address that somebody else has saved meanwhile.
    let done = call
        .storage
        .change_provisioning(&call.by, &wanted, Some(version), &change);
    let done = done.await.map_err(failed)?;
    Ok(answer(&ProvisioningShown::of(
        done,
        call.by.role(),
        &at_api(&call),
    )))
}

async fn say_whose<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let own = body.need("own", "true", flag);
    let closes = body.may("closes", |value| {
        let many = value.as_u64().and_then(|many| u32::try_from(many).ok());
        many.map_or_else(
            || {
                wrong(
                    "This is not a number of accounts.",
                    "Give what the connection has under \"closed_when_said\".",
                )
            },
            Ok,
        )
    });
    if own == Some(true) && closes.is_none() {
        body.fault(
            "closes",
            "This closes accounts that wait until now, and it is not said how many.",
            "Read the connection, and give what it has under \"closed_when_said\".",
        );
    }
    let own = body.done(own)?;
    let app = wanted(&call)?;
    let said =
        call.storage
            .say_whose_workspace(&call.by, &app, call.version, closes.filter(|_| own));
    let is = said.await.map_err(failed)?;
    Ok(answer(&ProvisioningShown::of(
        is,
        call.by.role(),
        &at_api(&call),
    )))
}

fn tried_too_often(wait: Duration) -> Problem {
    Problem {
        retry_after: Some(wait.whole_seconds().max(1).unsigned_abs()),
        ..Problem::new(
            Code::TooManyRequests,
            format!(
                "Hallkeep has asked apps with a new token {} times in a short while, and does it once in {} minutes from then on. Nothing was sent or saved.",
                TRIES_OF_APPS.at_once,
                TRIES_OF_APPS.every.whole_minutes()
            ),
            "Wait, then send it again.",
        )
    }
}

fn untried(why: Untried) -> Problem {
    let silent = |detail| {
        Problem::new(
            Code::AppDoesNotAnswer,
            detail,
            "Look whether the app works and the address is the one from its settings, and send this again in a few minutes.",
        )
    };
    let (field, detail) = match why {
        Untried::Address => return ProvisioningFailure::AddressUnfit.into(),
        Untried::Silent => {
            return silent(
                "The app did not answer, or has a fault of its own, when Hallkeep asked for an account. Nothing was saved.",
            );
        }
        Untried::Busy => {
            return silent("The app asks to wait, since it is busy. Nothing was saved.");
        }
        Untried::Token => ("token", "No app has such a token. Nothing was saved."),
        Untried::Stops(why) => match why {
            // It was given a moment ago, so this is none that anybody meets.
            Stopped::TokenLost => (
                "token",
                "Hallkeep cannot read this token. Nothing was saved.",
            ),
            Stopped::TokenRefused => ("token", "The app refuses this token. Nothing was saved."),
            Stopped::NotAllowed => (
                "token",
                "The app says that this token may not look after accounts. Nothing was saved.",
            ),
            Stopped::AddressRefused => (
                "address",
                "Hallkeep does not send to this address. Nothing was saved.",
            ),
            Stopped::Redirect => (
                "address",
                "This address leads to another one, and the token is not sent there. Nothing was saved.",
            ),
            Stopped::NotScim | Stopped::TooSlow => (
                "address",
                "What answers at this address does not speak SCIM 2.0. Nothing was saved.",
            ),
        },
    };
    let fix = match field {
        "token" => {
            "Make a new token in the app, with the right to look after accounts, and copy it whole."
        }
        _ => "Copy the address for SCIM from the app's settings, whole.",
    };
    Fault::new(field, Code::ValueWrong, detail, fix).into()
}

async fn remove<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let removed = call
        .storage
        .remove_provisioning(&call.by, &wanted, call.version);
    let was = removed.await.map_err(failed)?;
    let app = call.storage.app(&call.by, &wanted).await.map_err(failed)?;
    let left = (was.known > 0).then(|| stay_open(was.known));
    let shown = ProvisioningShown {
        known: was.known,
        ..not_connected(app, left.into_iter().collect())
    };
    Ok(answer(&shown))
}

impl From<Look> for LookShown {
    fn from(look: Look) -> Self {
        Self {
            under_way: look.under_way.map(|one| UnderWayShown {
                since: one.since,
                trouble: one.trouble,
            }),
            ended: look.ended.map(|one| EndedShown {
                at: one.at,
                why: one.why,
            }),
            last: look.last.map(PreviewShown::from),
        }
    }
}

impl From<&BTreeMap<Kind, u32>> for PreviewCounts {
    fn from(counts: &BTreeMap<Kind, u32>) -> Self {
        let many = |kind| counts.get(&kind).copied().unwrap_or(0);
        Self {
            asks: many(Kind::Asks),
            delete: many(Kind::Delete),
            delete_at_once: many(Kind::DeleteAtOnce),
            make: many(Kind::Make),
            r#match: many(Kind::Match),
            change: many(Kind::Change),
            turn_off: many(Kind::TurnOff),
            fits: many(Kind::Fits),
            address_taken: many(Kind::AddressTaken),
            not_told: many(Kind::NotTold),
            stays: many(Kind::Stays),
            of_others: many(Kind::OfOthers),
            of_nobody: many(Kind::OfNobody),
        }
    }
}

impl From<Preview> for PreviewShown {
    fn from(one: Preview) -> Self {
        Self {
            id: one.id.as_uuid(),
            made_at: one.made_at,
            good_until: one.made_at + SHOWN_FOR,
            asked_for: one.asked_by.is_some(),
            counts: PreviewCounts::from(&one.counts),
            said_not_theirs: PreviewCounts::from(&one.denied),
            unread: one.unread,
            left_out: one.left_out,
            agreed_at: one.agreed.map(|(_, at)| at),
            deletions_agreed_at: one.deletions_agreed_at,
        }
    }
}

async fn look<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let look = call.storage.last_look(&call.by, &wanted(&call)?).await;
    Ok(Answer::of(&LookShown::from(look.map_err(failed)?)))
}

async fn ask<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let asked = call
        .storage
        .ask_for_preview(&call.by, &wanted(&call)?)
        .await;
    asked.map_err(failed)?;
    look(call).await
}

fn preview<S>(call: &Call<S>) -> Result<PreviewId, Problem> {
    // One that never was is as one that is over.
    let id = rules::uuid(call.name("preview")).map(PreviewId::from_uuid);
    id.ok_or_else(|| ProvisioningFailure::PreviewOld.into())
}

fn not_here<T>() -> Read<T> {
    wrong(
        "This is not where this list can go on.",
        "Give \"next\" from the answer before, as it is. Leave it out to begin.",
    )
}

/// As many as were asked for, and where the list goes on when there are more.
fn listed<T, R: ToSchema>(
    mut found: Vec<T>,
    limit: u16,
    next: impl Fn(&T) -> String,
    show: impl Fn(T) -> R,
) -> List<R> {
    let has_more = found.len() > usize::from(limit);
    found.truncate(limit.into());
    List {
        next: found.last().filter(|_| has_more).map(next),
        items: found.into_iter().map(show).collect(),
    }
}

async fn lines<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let from = query.may("after", |value| {
        let after = value.as_str().and_then(|text| text.parse::<u32>().ok());
        after
            .and_then(|after| after.checked_add(1))
            .map_or_else(not_here, Ok)
    });
    let kind = query.may("kind", |value| word(value, Kind::ALL, Kind::as_str));
    let limit = limit(&mut query);
    query.done(Some(()))?;
    let (app, id) = (wanted(&call)?, preview(&call)?);
    let from = from.unwrap_or(0);
    let found = call
        .storage
        .preview_lines(&call.by, &app, id, kind, from, limit + 1);
    let shown = listed(
        found.await.map_err(failed)?,
        limit,
        |line| line.place.to_string(),
        |line| LineShown::of(line, &*call.provisioning),
    );
    Ok(Answer::of(&shown))
}

async fn agree<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let part = body.need("part", "\"usual\"", |value| {
        word(value, Part::ALL, Part::as_str)
    });
    let part = body.done(part)?;
    let (app, id) = (wanted(&call)?, preview(&call)?);
    let agreed = call
        .storage
        .agree_to_preview(&call.by, &app, id, part, call.now);
    agreed.await.map_err(failed)?;
    look(call).await
}

/// Where the list of those who wait goes on. The time is as fine as the database has it.
fn at(since: OffsetDateTime, id: MembershipId) -> String {
    let since = since.unix_timestamp_nanos() / 1000;
    URL_SAFE_NO_PAD.encode(format!("{since} {}", id.as_uuid()))
}

fn from_at(text: &str) -> Option<(OffsetDateTime, MembershipId)> {
    let text = String::from_utf8(URL_SAFE_NO_PAD.decode(text).ok()?).ok()?;
    let (since, id) = text.split_once(' ')?;
    let since = i128::from(since.parse::<i64>().ok()?) * 1000;
    let since = OffsetDateTime::from_unix_timestamp_nanos(since).ok()?;
    Some((since, MembershipId::from_uuid(rules::uuid(id)?)))
}

async fn waiting<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let after = query.may("after", |value| {
        value.as_str().and_then(from_at).map_or_else(not_here, Ok)
    });
    let limit = limit(&mut query);
    query.done(Some(()))?;
    let app = wanted(&call)?;
    let found = call
        .storage
        .accounts_that_wait(&call.by, &app, after, limit + 1);
    let shown = listed(
        found.await.map_err(failed)?,
        limit,
        |one| at(one.since, one.member.id),
        |one| WaitingShown::of(one, call.by.role(), &*call.provisioning),
    );
    Ok(Answer::of(&shown))
}

impl WaitingShown {
    fn of(one: Waiting, by: Role, told: &dyn AppSetup) -> Self {
        let answer = one.answer.filter(|_| !one.takes_no_yes());
        let first = one
            .used
            .and_then(whose_it_is)
            .or_else(|| one.comes_after.then(asked_of_another));
        let last = one.used.and_then(if_nothing_else);
        // Somebody else gets what was theirs, with all that is in it.
        let looks_first = last.is_some() && answer.is_some() && one.had_by.is_some();
        let names = one.others.iter().chain(&one.had_by).chain([&one.member]);
        let step = one.waits.and_then(|kept| told.waits(&kept));
        let step = step.map(|step| StepShown::of(step, names, answer.is_some()));
        Self {
            step: step.map(|step| StepShown {
                why: first
                    .or_else(|| {
                        step.why
                            .map(|why| if looks_first { look_first(why) } else { why })
                    })
                    .or(last),
                ..step
            }),
            person: person(one.member),
            address: one.address,
            may_answer: answer.is_some() && by.reaches(one.needs),
            said_not_theirs: one.is_denied,
            may_say_not_theirs: one.names_one && by.reaches(one.needs),
            needs_role: one.needs.into(),
            since: one.since,
            answer: answer.map(YesToShown::from),
            alone: one.is_alone,
            had_by: one.had_by.map(person),
            others: people(one.others),
            lost: one.lost.map(|lost| LostShown {
                entry: lost.entry.as_uuid(),
                at: lost.at,
                kind: lost.kind,
                group: lost.group,
                by: lost.by,
            }),
            read: URL_SAFE_NO_PAD.encode(one.read.0),
        }
    }
}

fn question(value: &Value) -> Read<Print> {
    let print = URL_SAFE_NO_PAD.decode(text(value)?).ok();
    let print = print.and_then(|print| print.try_into().ok());
    print.map_or_else(
        || {
            wrong(
                "This is not what the list has under \"read\".",
                "Copy it from the list of those who wait, as it is.",
            )
        },
        |print| Ok(Print(print)),
    )
}

/// Whose question it is, and which one was read.
fn read(one: &mut Fields) -> Option<(MembershipId, Print)> {
    let from = "the list of those who wait";
    let id = |value: &Value| an_id(value, MembershipId::from_uuid, from);
    let person = one.need("person", "the id of a person from the list", id);
    let read = one.need("read", "what the list has under \"read\"", question);
    person.zip(read)
}

async fn say_not_theirs<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let whom = read(&mut body);
    let whom = body.done(whom)?;
    let app = wanted(&call)?;
    let said = call.storage.say_not_theirs(&call.by, &app, whom, call.now);
    said.await.map_err(failed)?;
    show(call).await
}

async fn agree_to_accounts<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let whom = body.need(
        "accounts",
        "[{ \"person\": \"...\", \"read\": \"...\" }]",
        |value| {
            let fewer = "Say yes to those that are alike, up to 100 at once.";
            each(value, ANSWERED_AT_ONCE, fewer, |one| object(one, read))
        },
    );
    if whom.as_ref().is_some_and(Vec::is_empty) {
        body.fault(
            "accounts",
            "There is nobody in this list.",
            "Name at least one person from the list of those who wait.",
        );
    }
    let whom = body.done(whom)?;
    let app = wanted(&call)?;
    let agreed = call
        .storage
        .agree_to_accounts(&call.by, &app, &whom, call.now);
    agreed.await.map_err(failed)?;
    Ok(Answer::of(&AccountsAgreed { agreed: whom.len() }))
}

/// What comes before all other reasons to look at an account.
fn whose_it_is(used: StillUsed) -> Option<Note> {
    match used {
        StillUsed::No | StillUsed::Perhaps => None,
        StillUsed::Unsure => Some(can_be_somebody_elses()),
        StillUsed::Yes => Some(is_somebody_elses()),
    }
}

/// What is said where there is no other reason: it is so of whoever loses an app, for as long as nobody has said whose the
/// workspace there is.
fn if_nothing_else(used: StillUsed) -> Option<Note> {
    (used == StillUsed::Perhaps).then(may_still_be_used)
}

impl LineShown {
    fn of(line: ShownLine, told: &dyn AppSetup) -> Self {
        let first = whose_it_is(line.used);
        Self {
            address: line.address,
            kind: line.kind.into(),
            said_not_theirs: line.is_denied,
            step: line
                .step
                .and_then(|kept| told.step(&kept))
                .map(|step| StepShown::of(step, line.member.iter().chain(&line.others), true))
                .map(|step| StepShown {
                    why: first
                        .or(step.why)
                        .or_else(|| if_nothing_else(line.used))
                        .or_else(|| (line.kind == Kind::Asks).then(may_have_been_made)),
                    ..step
                }),
            person: line.member.map(person),
            others: people(line.others),
        }
    }
}

impl From<AccountTold> for AccountShown {
    fn from(one: AccountTold) -> Self {
        Self {
            id: one.id,
            external_id: one.external_id,
            name: one.name,
            user_name: one.user_name,
            addresses: one.addresses,
            open: one.is_open,
        }
    }
}

impl StepShown {
    /// With everybody whom it can name, and whether somebody can say yes to it here.
    fn of<'a>(
        step: StepTold,
        names: impl Iterator<Item = &'a Named<MembershipId>> + Clone,
        takes_a_yes: bool,
    ) -> Self {
        let changes = step.changes.into_iter().map(|one| ChangeShown {
            field: one.field,
            from: one.from,
            to: one.to,
        });
        Self {
            account: step.account.map(AccountShown::from),
            changes: changes.collect(),
            strange: step
                .strange
                .into_iter()
                .map(|one| StrangeShown {
                    address: one.address,
                    of: names
                        .clone()
                        .filter(|named| one.of.contains(&named.id))
                        .map(|named| person(named.clone()))
                        .collect(),
                    invited: one.is_invited,
                })
                .collect(),
            why: step.why.map(|puzzle| why(puzzle, takes_a_yes)),
            trouble: step.trouble,
        }
    }
}

/// Why somebody is asked about whoever left, where no account of theirs is known.
fn may_have_been_made() -> Note {
    Note::new(
        "may_be_there",
        "An account was to be made for them, and the app never said whether it was.",
        "Look in the app for one with their name or address, and close it there. Hallkeep looks again each night.",
    )
}

/// Why an account of somebody who left stays as it is, whatever anybody says.
fn is_somebody_elses() -> Note {
    Note::new(
        "still_used",
        "An address in this account is somebody else's, who still has the app. They may use another account there, which Hallkeep cannot tell, so it leaves this one as it is.",
        "Look in the app whose it is. If it has to be closed all the same, that can only be done there.",
    )
}

/// Why an account of somebody who left is only turned off, and by a person's word.
fn can_be_somebody_elses() -> Note {
    Note::new(
        "can_be_anothers",
        "The app knew somebody else by an address in this account, and they may still use it. Hallkeep cannot tell whose it is.",
        "Look in the app whose it is. Hallkeep turns it off only when a person has said so, and does not delete it.",
    )
}

/// The same where it is their own.
fn may_still_be_used() -> Note {
    Note::new(
        "may_still_be_used",
        "Hallkeep cannot see whether this account is still used.",
        "Look in the app whether anybody still works with it. Hallkeep turns it off only when a person has said so, which can be undone, and does not delete it. If you cannot tell, have it turned off.",
    )
}

/// Why nobody has an account deleted yet.
fn asked_of_another() -> Note {
    Note::new(
        "asked_of_another",
        "Somebody who can open the app is asked whether this account is theirs.",
        "Answer that question first. Hallkeep then looks at this account once more.",
    )
}

/// The same for an account that goes to somebody else here.
fn look_first(why: Note) -> Note {
    let fix = format!(
        "{} Look in the app first whether anybody still works with it: Hallkeep cannot see that.",
        why.fix
    );
    Note { fix, ..why }
}

pub(crate) fn why(puzzle: Puzzle, takes_a_yes: bool) -> Note {
    let several;
    let (code, detail, fix) = match puzzle {
        Puzzle::MayBeThere => return may_have_been_made(),
        Puzzle::NotTold => (
            "not_told",
            "They have not shown here that their address is theirs, so the app is not told of them. An account that they have there stays as it was.",
            "They can do that on the page of their apps. Hallkeep then goes on by itself, within an hour.",
        ),
        Puzzle::SeveralAccounts(many) => {
            several = format!("{many} accounts in the app are theirs by an address or an id.");
            (
                "several_accounts",
                several.as_str(),
                "Leave one of them in the app, and take their addresses and our id out of the others.",
            )
        }
        Puzzle::SeveralPeople => (
            "several_people",
            "The account fits several people here.",
            "Give each their own address, here or in the app.",
        ),
        Puzzle::SomebodyElses => (
            "somebody_elses",
            "The account is known as somebody else's here.",
            "Look whose it is. With a yes it is this person's. The other loses it, and gets a new, empty one if they still have the app.",
        ),
        Puzzle::AnotherId => (
            "another_id",
            "The account has another system's id for its person.",
            "Look whether another login server still looks after it. With a yes, Hallkeep does.",
        ),
        Puzzle::NoLongerFits => (
            "no_longer_fits",
            "The account was theirs, and nothing in it says so any more.",
            "Look in the app whose it is now. If it is still theirs and has to be closed, that is done in the app. Hallkeep looks again each night.",
        ),
        Puzzle::LeftOut => (
            "left_out",
            "Their account is known, and the app's list does not have it.",
            "Look in the app whether it is still there.",
        ),
        Puzzle::NoFullName => (
            "no_full_name",
            "The app needs a first and a last name, and theirs are not known apart.",
            "Have them give both, on the page about themselves.",
        ),
        Puzzle::ByAddress => (
            "by_address",
            "Nothing but an address says that the account is theirs.",
            "Look at the name and the addresses in it. Say yes if it is theirs.",
        ),
        Puzzle::Strange => (
            "strange_address",
            "The account has an address that is not known as theirs.",
            "Look whose it is. Say yes if the account is theirs all the same.",
        ),
        Puzzle::NotTheirs => (
            "not_theirs",
            "The account has their address, and somebody has said that it is not theirs. So no other one is made for them.",
            "Give the account its own address in the app, or this person another one here. Then one can be made for them.",
        ),
    };
    // Nobody is told to say a yes that is not taken.
    let fix = match puzzle {
        _ if takes_a_yes => fix,
        Puzzle::SomebodyElses => {
            "Look in the app whose it is, and put right there or here which address is whose."
        }
        Puzzle::AnotherId => {
            "Look in the app whether another login server still looks after it. If it has to be closed, that is done there."
        }
        Puzzle::ByAddress | Puzzle::Strange => {
            "Look in the app whose it is. If it has to be closed, that is done there."
        }
        _ => fix,
    };
    Note::new(code, detail, fix)
}

/// Why nothing more is asked of an app, and what to do.
pub(crate) fn stopped(why: Stopped) -> (&'static str, &'static str) {
    let detail = match why {
        Stopped::TokenRefused => "The app refuses the token, so nothing more is asked of it.",
        Stopped::TokenLost => {
            "Hallkeep cannot open the app's token any more, which it keeps encrypted, so nothing more is asked of the app."
        }
        Stopped::NotAllowed => {
            "The token may not look after accounts in the app, so nothing more is asked of it."
        }
        Stopped::AddressRefused => "Hallkeep does not send to the app's address.",
        Stopped::Redirect => {
            "The app's address sends whoever asks somewhere else, and the token is not sent there."
        }
        Stopped::NotScim => "What answers at the address does not speak SCIM.",
        Stopped::TooSlow => {
            "The app's list of accounts takes longer to read than there is time for."
        }
    };
    let fix = match why {
        Stopped::TokenRefused | Stopped::NotAllowed => {
            "Make a new token in the app, with the right to look after accounts, and give it here."
        }
        Stopped::TokenLost => {
            "Give the token again: the one from the app if you still have it, or a new one from there with the right to look after accounts."
        }
        Stopped::AddressRefused | Stopped::Redirect | Stopped::NotScim => {
            "Copy the address for SCIM from the app's settings, whole."
        }
        Stopped::TooSlow => {
            "Ask whoever makes the app how its accounts can be read faster, and then give the token once more."
        }
    };
    (detail, fix)
}

impl From<ProvisioningFailure> for Problem {
    fn from(why: ProvisioningFailure) -> Self {
        match why {
            ProvisioningFailure::NotConnected => Self::new(
                Code::AppNotProvisioned,
                "Hallkeep does not look after the accounts in this app.",
                "Connect the app first, with the address and a token that the app gives for SCIM.",
            ),
            ProvisioningFailure::Missing(field) => Fault::new(
                field,
                Code::FieldMissing,
                "Hallkeep does not look after the accounts in this app yet, and a new connection needs this.",
                match field {
                    "address" => "Add \"address\", which the app names as the one for SCIM, such as \"https://app.example.com/scim/v2\".",
                    _ => "Add \"token\". The app makes one in its settings for SCIM.",
                },
            )
            .into(),
            ProvisioningFailure::TokenAgain => Fault::new(
                "token",
                Code::TokenNeededAgain,
                "The token was given for the host as it was, and is sent to no other. Nothing was changed.",
                "Give \"token\" too, with one that is for the new address.",
            )
            .as_problem(),
            ProvisioningFailure::AddressUnfit => Fault::new(
                "address",
                Code::ValueWrong,
                "Nothing can be asked at this address.",
                "Copy the address for SCIM from the app's settings. It begins with https://, and has no name, password or key in it and nothing after a question mark.",
            )
            .into(),
            ProvisioningFailure::HasStopped(why) => {
                let (detail, fix) = stopped(why);
                Self::new(Code::AppProvisioningStopped, detail, fix)
            }
            ProvisioningFailure::PreviewOld => Self::new(
                Code::PreviewOutdated,
                "This is not what would be done any more. It was read more than an hour ago, somebody said yes to it already or answered of an account in it whether it is theirs, or the connection or who can open the app has changed.",
                "Have the app's accounts read again, look at what would be done, and say yes to that.",
            ),
            ProvisioningFailure::QuestionOld => Self::new(
                Code::QuestionOutdated,
                "At least one of these App accounts has changed since it was read, needs no answer any more, or can only be put right in the app. Nothing was agreed to.",
                "Read again who waits, and say yes to what is asked now.",
            ),
            ProvisioningFailure::ClosesOthers(many) => Self::new(
                Code::QuestionOutdated,
                format!(
                    "By now this closes up to {many} App {} that wait, and that is not the number that was sent. Nothing was said.",
                    if many == 1 { "account" } else { "accounts" }
                ),
                "Read the connection again, look who waits, and send the number that it has under \"closed_when_said\" now.",
            ),
            ProvisioningFailure::OneByOne => Self::new(
                Code::AnsweredOneByOne,
                "Up to 100 App accounts take one yes, when the same is asked about each and none has to do with somebody else here. Nothing was agreed to.",
                "Say yes to each by itself, or to those that are alike.",
            ),
            ProvisioningFailure::SamePlace(first) => Fault::new(
                "address",
                Code::AddressConnected,
                format!(
                    "The app \"{}\" of this organization is connected at this address already, and the accounts there are the same. Whoever lost one of the two would be closed out of both. Nothing was saved.",
                    first.name
                ),
                "Give the address of the other accounts, or remove the connection of that app first.",
            )
            .as_problem(),
            ProvisioningFailure::StillUsed(members) => {
                let ids: Vec<_> = members.iter().map(ToString::to_string).collect();
                Self::new(
                    Code::AccountStays,
                    format!(
                        "Somebody whose App account it is or was, or whose address is or was in it, still has this app in another way or may have it. So it stays as it is for: {}. Nothing was agreed to.",
                        ids.join(", ")
                    ),
                    "Leave it, and say yes to the others without it. If it has to go all the same, that can only be done in the app itself.",
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refusal R40. Whoever cannot say yes to a question is not told to.
    #[test]
    fn no_question_asks_for_a_yes_that_is_not_taken() {
        for puzzle in [
            Puzzle::SeveralAccounts(2),
            Puzzle::SeveralPeople,
            Puzzle::SomebodyElses,
            Puzzle::AnotherId,
            Puzzle::NoLongerFits,
            Puzzle::LeftOut,
            Puzzle::NoFullName,
            Puzzle::MayBeThere,
            Puzzle::NotTold,
            Puzzle::ByAddress,
            Puzzle::Strange,
        ] {
            let fix = why(puzzle, false).fix;
            assert!(!fix.to_lowercase().contains("yes"), "{puzzle:?}: {fix}");
        }
        for note in [is_somebody_elses(), asked_of_another()] {
            assert!(!note.fix.to_lowercase().contains("yes"), "{}", note.fix);
        }
    }

    #[test]
    fn a_list_can_be_asked_for_by_each_kind() {
        let all: Vec<_> = Kind::ALL.iter().map(|kind| kind.as_str()).collect();
        assert_eq!(KINDS, all);
    }
}
