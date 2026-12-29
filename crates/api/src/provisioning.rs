//! How an app is connected in which Hallkeep looks after the accounts that people have there (ticket 33).

use axum::http::Method;
use hallkeep_core::provisioning::{
    Changes, Closing, Connection, ConnectionChange, ExternalIds, FindsByAddress, ProvisionedApp,
    ProvisioningFailure, SealedToken, State, Stopped, Untried, Ways, deletions_in_a_day,
};
use hallkeep_core::{App, AppId, MayTry, Permission, Ref, TRIES_OF_APPS, Thing};
use hallkeep_keys::app_token_place;
use serde::Serialize;
use serde_json::Value;
use time::Duration;
use tokio::time::timeout;
use utoipa::ToSchema;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Fields, Read, flag, text, wrong};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route};
use crate::shown::{Note, Short};

/// Shorter than any request may take, so that it is told that the app is slow, and not Hallkeep.
const TRIED_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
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
        .more("A new connection needs `address` and `token`. With another host, the token has to be given again. A token is tried at once: the app is asked for one account, and nothing is saved when it does not let Hallkeep in. Two apps of one organization cannot be at one address. Nothing is done in the app before somebody has seen what it would be and said yes to it.")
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

fn wanted<S>(call: &Call<S>) -> Result<Ref<AppId>, Problem> {
    call.reference("app", AppId::from_uuid, Thing::App)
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
    fn of(is: ProvisionedApp) -> Self {
        let mut notes = Vec::new();
        if is.forgotten > 0 {
            notes.push(stay_open(is.forgotten));
        }
        let state = match is.state {
            State::On => StateShown::On,
            State::SettingUp => {
                notes.push(Note::new(
                    "provisioning_not_agreed",
                    "Nobody has said yes to what would be done, so nothing is done in the app.",
                    "The connection is kept. There is no way yet to show what would be done and to take a yes, and until there is, nothing comes of it.",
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
        Self {
            app: Short::of(is.app, AppId::as_uuid),
            state,
            connection: Some(is.connection.into()),
            known: is.known,
            deletions_in_a_day: deletions_in_a_day(is.known.into()),
            version: is.version,
            notes,
        }
    }
}

/// What is said when what was known of accounts is forgotten.
fn stay_open(many: u32) -> Note {
    Note::new(
        "accounts_stay",
        format!(
            "{many} App accounts that were looked after stay as they are where they are. Nothing here can close them any more, also when their person leaves, unless the app is connected again."
        ),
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

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let is = call.storage.provisioning(&call.by, &wanted).await;
    if let Some(is) = is.map_err(failed)? {
        return Ok(answer(&ProvisioningShown::of(is)));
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
    // First its version, so that a change after this is seen when it is saved.
    let app = call.storage.app(&call.by, &wanted).await.map_err(failed)?;
    let was = call.storage.provisioning(&call.by, &wanted).await;
    let was = was.map_err(failed)?;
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
    let version = call.version.or(Some(app.version));
    let done = call
        .storage
        .change_provisioning(&call.by, &wanted, version, &change);
    let done = done.await.map_err(failed)?;
    Ok(answer(&ProvisioningShown::of(done)))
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

/// Why nothing more is asked of an app, and what to do.
fn stopped(why: Stopped) -> (&'static str, &'static str) {
    let detail = match why {
        Stopped::TokenRefused => "The app refuses the token, so nothing more is asked of it.",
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
                "This is not what would be done any more. It was read more than an hour ago, somebody said yes to it already, or the connection or who can open the app has changed.",
                "Have the app's accounts read again, look at what would be done, and say yes to that.",
            ),
            ProvisioningFailure::QuestionOld => Self::new(
                Code::QuestionOutdated,
                "At least one of these App accounts has changed since it was read, needs no answer any more, or can only be put right in the app. Nothing was agreed to.",
                "Read again who waits, and say yes to what is asked now.",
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
                        "Somebody who uses it still has this app, so the App account that was asked about stays as it is for: {}. Nothing was agreed to.",
                        ids.join(", ")
                    ),
                    "Leave it, and say yes to the others without it. If it has to go all the same, that can only be done in the app itself.",
                )
            }
        }
    }
}
