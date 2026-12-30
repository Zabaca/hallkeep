//! The accounts that a person is known by at another login server, as an admin sees them, and removing one that
//! was somebody else's (ticket 44, part 4b). Somebody's own are on their own page.

use axum::http::Method;
use hallkeep_core::{MemberAccount, MembershipId, OutsideLoginFailure, Permission, Thing};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::problem::Problem;
use crate::route::{Answer, Call, Route};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[(
    "outside_account",
    "The id of one of the accounts of a person, from `GET .../people/{person}/outside-accounts`.",
)];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/people/{person}/outside-accounts",
            "list_outside_accounts",
            "Lists the accounts at outside logins that a person here is known by.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideAccounts>(),
            all,
        )
        .more("Those that the person has taken off are listed too: they let nobody in, and nobody else can connect one while it is written down to this person."),
        Route::inside(
            Method::DELETE,
            "/people/{person}/outside-accounts/{outside_account}",
            "remove_outside_account",
            "Removes an account from a person, because it was never theirs.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideAccountShown>(),
            remove,
        )
        .more("The account belongs to nobody then, and whoever it is connects it, signed in by their own means. Whoever had signed in by it as this person is signed out of Hallkeep, and every sign-in of this person to an app ends, also one that would outlast signing out. An app may keep somebody signed in until they sign out there too. Keys and agents made then go on: the audit log has them. An agent waits for a yes, an owner's account takes an owner, and your own is taken off on your own page at /ways-in."),
    ]
}

/// The accounts that a person is known by.
#[derive(Serialize, ToSchema)]
struct OutsideAccounts {
    /// The first connected first.
    accounts: Vec<OutsideAccountShown>,
}

/// An account at another login server, by which somebody here is known.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideAccount)]
struct OutsideAccountShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    /// The outside login that it comes in by. `null` when the person has taken it off, or the login was removed.
    #[schema(required)]
    login: Option<AccountLoginShown>,
    /// There is no login because that was removed, and not because the person took the account off.
    #[schema(example = false)]
    login_removed: bool,
    /// What the other server calls itself.
    #[schema(example = "https://accounts.google.com")]
    issuer: String,
    /// The address that the other server gave when it was connected, to tell one account from another by.
    #[schema(required, example = "robin@example.com")]
    address: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T12:00:00Z")]
    connected_at: OffsetDateTime,
}

/// The outside login of an account.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideAccountLogin)]
struct AccountLoginShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "Google")]
    title: String,
}

fn shown(account: MemberAccount) -> OutsideAccountShown {
    OutsideAccountShown {
        id: account.id,
        login: account.login.map(|login| AccountLoginShown {
            id: login.id.as_uuid(),
            title: login.name,
        }),
        login_removed: account.login_removed,
        issuer: account.issuer,
        address: account.address,
        connected_at: account.connected_at,
    }
}

fn whose<S>(call: &Call<S>) -> Result<MembershipId, Problem> {
    call.id("person", MembershipId::from_uuid, Thing::Person)
}

async fn all<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let accounts = call.storage.outside_accounts_of(&call.by, whose(&call)?);
    let accounts = accounts.await.map_err(failed)?;
    Ok(Answer::of(&OutsideAccounts {
        accounts: accounts.into_iter().map(shown).collect(),
    }))
}

async fn remove<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let person = whose(&call)?;
    let id = call.id("outside_account", |id| id, Thing::Person);
    let id = id.map_err(|_| Problem::from(OutsideLoginFailure::NoSuchAccount))?;
    let gone = call
        .storage
        .remove_outside_account(&call.by, person, id, call.now);
    Ok(Answer::of(&shown(gone.await.map_err(failed)?)))
}
