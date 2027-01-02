//! What is left to look at after the database was restored from a backup, until an owner says that it is done
//! (ticket 53).

use axum::http::Method;
use hallkeep_core::{CameAlong, Permission, Through, ToLookThrough};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Route};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        // For whoever reads the log, which says that it was restored: what comes back is theirs to judge, and it names
        // nobody. Most of it is an admin's to mend, so it is not for owners alone.
        Route::inside(
            Method::GET,
            "/restore",
            "show_restore",
            "Says whether the database was restored from a backup, and what is left to look at since.",
            Permission::ReadAuditLog,
            Shape::of::<Restore>(),
            show,
        )
        .more("What happened after the backup was made is lost, and Hallkeep cannot know what it was. So each thing on the list is for somebody who does. It is said until an owner says that all was looked at, or until `said_until`, when the audit log no longer keeps the restore."),
        Route::inside(
            Method::POST,
            "/restore/done",
            "end_restore",
            "Says that all was looked at after the database was restored.",
            Permission::ChangeOrganization,
            Shape::of::<Restore>(),
            done,
        )
        .for_people()
        .more("Only an owner does this, signed in, and no agent, whatever its role. It changes nothing else, and is written in the audit log. Where nothing is left to look at, nothing is changed."),
    ]
}

/// The database that was restored, as far as it has to be looked at.
#[derive(Serialize, ToSchema)]
pub struct Restore {
    /// When whoever runs Hallkeep said that the database was restored. Null when it never was, or when an owner has
    /// said that all was looked at.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-04-10T09:30:00Z")]
    restored_at: Option<OffsetDateTime>,
    /// The newest thing that the backup knew of. The backup can have been made later than that. Null when it knew of
    /// nothing, and where there is nothing to look at.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-04-10T08:12:00Z")]
    known_until: Option<OffsetDateTime>,
    /// From when on this is no longer said, done or not: the audit log does not keep the restore for longer. It follows
    /// `audit_kept_days` of the organization. Null where there is nothing to look at.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2028-04-09T09:30:00Z")]
    said_until: Option<OffsetDateTime>,
    /// In the order in which to look at them.
    to_look_at: Vec<LeftToLookAt>,
}

/// One thing that came along with the backup.
#[derive(Serialize, ToSchema)]
pub struct LeftToLookAt {
    /// One of `people`, `ways_in`, `access`, `rules`, `apps`, `saml_certificate`, `saml_names`, `outside_logins`,
    /// `accounts`, `agents`, `invitations` and `names`. None of them ever changes, and others can come.
    #[schema(value_type = String, example = "people")]
    code: &'static str,
    /// What is so now.
    #[schema(value_type = String, example = "Whoever has left since the backup is a member again, with their roles and apps.")]
    what: &'static str,
    /// Who can see to it.
    #[schema(value_type = String, example = "An admin or an owner can change it.")]
    who: &'static str,
    /// The page of Hallkeep on which it is looked at.
    #[schema(example = "https://login.example.com/console/northwind-dental/people")]
    page: String,
}

impl Restore {
    fn of(found: Option<ToLookThrough>, issuer: &str, organization: &str) -> Self {
        let item = |one: CameAlong| LeftToLookAt {
            code: one.code(),
            what: one.says(),
            who: one.who().says(),
            page: one.page(issuer, organization),
        };
        Self {
            restored_at: found.as_ref().map(|one| one.restored_at),
            known_until: found.as_ref().and_then(|one| one.known_until),
            said_until: found.as_ref().map(|one| one.said_until),
            to_look_at: found
                .map(|one| one.items.into_iter().map(item).collect())
                .unwrap_or_default(),
        }
    }
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let found = call.storage.to_look_through(&call.by).await;
    let found = found.map_err(failed)?;
    Ok(Answer::of(&Restore::of(
        found,
        &call.issuer,
        call.organization(),
    )))
}

async fn done<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let Through::Session { .. } = call.by.through() else {
        return Err(Problem::new(
            Code::ForPeople,
            "That all was looked at is said by a person who is an owner, and not by an agent, whatever its role. Nothing was changed.",
            "Tell an owner what is seen to, and ask them to say it in the console, on Home.",
        ));
    };
    call.storage
        .looked_through(&call.by)
        .await
        .map_err(failed)?;
    Ok(Answer::of(&Restore::of(None, "", "")))
}
