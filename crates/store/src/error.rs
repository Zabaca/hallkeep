use hallkeep_core::{Failure, NotAllowed};
use sqlx::error::DatabaseError;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why the store did not do what it was asked.
///
/// Postgres puts the row in its messages ("Key (address)=(...) already exists"), and keys are checked
/// across organizations, so nothing of a message is kept here or logged.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Nothing was done.
    #[error(
        "The database cannot be reached, and nothing was changed. Try again in a moment. If this goes on, check that Postgres is running and that Hallkeep can reach it."
    )]
    Unavailable,
    /// Nothing was done. It is not tried again by itself: room comes only when somebody makes some.
    #[error(
        "The disk of the database is full, and nothing was changed. Whoever runs Hallkeep has to make room for Postgres. Then try again."
    )]
    Full,
    /// Every connection was in use for as long as one was waited for, or too many wait already. Nothing
    /// was done.
    #[error(
        "Hallkeep is doing as much at once as it can, and nothing was changed. Try again in a moment. If this goes on, look for what keeps the database busy."
    )]
    Busy,
    /// A query took longer than any should. Nothing was done.
    #[error(
        "This takes too long to find, and nothing was changed. Ask for less at once: in the audit log a shorter time, elsewhere a smaller limit."
    )]
    TooLong,
    /// The connection has another name in Postgres than the one that was given to it. Whoever has to know that no other
    /// copy is connected cannot tell. Nothing was done.
    #[error(
        "Something between this command and Postgres, such as a connection pooler, gives connections another name, so a Hallkeep that still runs cannot be told from this command. Nothing was changed. Run this again with the database's own address in HALLKEEP_DATABASE_URL, past the pooler."
    )]
    Renamed,
    /// The connection was lost while the change was being saved.
    #[error(
        "The database went away while this was being saved, so it may or may not have been done. Look before you try again."
    )]
    Interrupted,
    #[error("{0}")]
    Taken(Taken),
    /// Whoever makes the change may not.
    #[error(transparent)]
    NotAllowed(#[from] NotAllowed),
    /// Refused for a reason that the API has words for.
    #[error("This was refused: {0:?}.")]
    Management(Failure),
    /// It names something that does not exist, or that belongs to another organization. The two are
    /// not told apart.
    #[error(
        "This names something that is not in this organization, or that something else still needs. Check the ids."
    )]
    Reference,
    /// The organization has ended, and nobody gets into it (refusal R53).
    #[error(
        "This organization has ended, and nothing was changed. Whoever runs Hallkeep can bring it back for 30 days after its end, with `hallkeep end-organization NAME --take-back`."
    )]
    Ended,
    #[error(
        "A value is not allowed here ({rule}). Names use a to z, 0 and 9 and hyphens, up to 63 characters; titles have up to 200; an address looks like name@example.com."
    )]
    Invalid {
        /// The name of the rule in the database.
        rule: String,
    },
    /// A fault in Hallkeep, or a wall doing its work.
    #[error(
        "The database refused this ({state}). That is a fault in Hallkeep, not in what you did. Please report it with what the log says."
    )]
    Refused {
        /// What Postgres calls the fault (its SQLSTATE), or the kind of fault outside it.
        state: String,
    },
}

/// What has to be unique and is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Taken {
    #[error("This name is already used here. Choose another.")]
    Name,
    #[error("This external id is already used here. Each one stands for a single thing.")]
    ExternalId,
    /// Only for someone who has shown that the address is theirs. Anyone else would learn from it
    /// that a person with this address exists.
    #[error("This address already belongs to a person. Sign in with it instead.")]
    Address,
    #[error("This person already has a membership here. Change that one.")]
    Membership,
    #[error("This passkey is already in use. Sign in with it, or make another.")]
    Passkey,
    #[error("This member is already in the group.")]
    GroupMember,
    #[error("This member already has the role.")]
    MemberRole,
    #[error("This access has already been given.")]
    Access,
    #[error("Another app with this id already has this address.")]
    SamlAddress,
    #[error("Somebody else is already called this at the app.")]
    SamlPersonId,
    #[error(
        "Another customer of the app has this their_id. Each one stands for a single customer."
    )]
    TheirId,
}

/// The unique keys a person can run into. Any other is a fault in Hallkeep.
pub(crate) const UNIQUE: &[(&str, Taken)] = &[
    ("organizations_name_key", Taken::Name),
    ("groups_name_key", Taken::Name),
    ("apps_name_key", Taken::Name),
    ("roles_key_key", Taken::Name),
    ("agents_name_key", Taken::Name),
    ("memberships_external_id_key", Taken::ExternalId),
    ("groups_external_id_key", Taken::ExternalId),
    ("person_emails_verified_key", Taken::Address),
    ("memberships_person_key", Taken::Membership),
    ("passkeys_credential_key", Taken::Passkey),
    ("group_members_pkey", Taken::GroupMember),
    ("membership_roles_pkey", Taken::MemberRole),
    ("access_once_key", Taken::Access),
    ("saml_addresses_one_app_key", Taken::SamlAddress),
    ("saml_person_ids_one_person_key", Taken::SamlPersonId),
    ("app_organizations_their_id_key", Taken::TheirId),
];

impl Error {
    /// A name for programs, which never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable | Self::Full => "database_unavailable",
            Self::Busy | Self::TooLong => "database_busy",
            Self::Interrupted => "database_interrupted",
            Self::Renamed => "database_through_pooler",
            Self::Taken(Taken::Name) => "name_taken",
            Self::Taken(Taken::ExternalId) => "external_id_taken",
            Self::Taken(Taken::Address) => "address_taken",
            Self::Taken(Taken::Membership) => "already_a_member",
            Self::Taken(Taken::Passkey) => "passkey_taken",
            Self::Taken(Taken::GroupMember) => "already_in_group",
            Self::Taken(Taken::MemberRole) => "already_has_role",
            Self::Taken(Taken::Access) => "already_has_access",
            Self::Taken(Taken::SamlAddress) => "saml_address_taken",
            Self::Taken(Taken::SamlPersonId) => "saml_person_id_taken",
            Self::Taken(Taken::TheirId) => "their_id_taken",
            Self::NotAllowed(why) => why.code(),
            Self::Management(_) => "refused",
            Self::Reference => "not_in_organization",
            Self::Ended => "organization_ended",
            Self::Invalid { .. } => "value_not_allowed",
            Self::Refused { .. } => "database_refused",
        }
    }

    /// When the walls refuse to add something to a sign-in to an app that was open a moment ago, what it
    /// rested on was taken meanwhile. That is no fault, and is not logged as one.
    pub(crate) fn of_a_sign_in(error: sqlx::Error) -> Self {
        let state = error.as_database_error().and_then(DatabaseError::code);
        if state.as_deref() == Some("42501") {
            return Self::Reference;
        }
        error.into()
    }

    /// What a lost connection means once the changes were being saved.
    pub(crate) fn while_saving(self) -> Self {
        match self {
            Self::Unavailable => Self::Interrupted,
            other => other,
        }
    }
}

impl From<sqlx::Error> for Error {
    #[track_caller]
    fn from(error: sqlx::Error) -> Self {
        use sqlx::Error as E;
        let kind = match &error {
            E::Database(error) => return from_database(error.as_ref()),
            E::Io(_) | E::Tls(_) | E::PoolTimedOut | E::PoolClosed | E::WorkerCrashed => {
                return Self::Unavailable;
            }
            E::RowNotFound => "row not found",
            E::Encode(_) => "encode",
            E::Decode(_) | E::ColumnDecode { .. } => "decode",
            _ => "other",
        };
        // The error's own text can hold a value from the row, so only its kind is told, and which column it was.
        let (column, is_null) = match &error {
            E::ColumnDecode { index, source } => (
                index.as_str(),
                source.is::<sqlx::error::UnexpectedNullError>(),
            ),
            _ => ("", false),
        };
        let at = std::panic::Location::caller();
        tracing::error!(kind, column, is_null, %at, "the store could not make sense of an answer");
        Self::Refused {
            state: kind.to_owned(),
        }
    }
}

#[track_caller]
fn from_database(error: &dyn DatabaseError) -> Error {
    let state = error.code().unwrap_or_default().into_owned();
    if is_lost(&state) {
        return Error::Unavailable;
    }
    let constraint = error.constraint().unwrap_or_default();
    match state.as_str() {
        "23503" => return Error::Reference,
        // Nothing was done, and it goes on as soon as there is room. Only whoever runs Postgres can make some.
        "53100" => {
            tracing::error!("the disk of the database is full, so nothing can be saved");
            return Error::Full;
        }
        // It ran into the limit on a statement. Another try would take as long.
        "57014" => return Error::TooLong,
        "23001" if constraint == "organization_ended" => return Error::Ended,
        // Whoever has left is not in the organization either, and what has ended is not there.
        "23001" if constraint.ends_with("_ended") => return Error::Reference,
        // Postgres keeps every character in a text but this one.
        "22021" | "22P05" => {
            return Error::Invalid {
                rule: "no_zero_bytes".to_owned(),
            };
        }
        "23514" => {
            return Error::Invalid {
                rule: constraint.to_owned(),
            };
        }
        "23505" => {
            if let Some((_, taken)) = UNIQUE.iter().find(|(name, _)| *name == constraint) {
                return Error::Taken(*taken);
            }
        }
        _ => {}
    }
    let table = error.table().unwrap_or_default();
    let at = std::panic::Location::caller();
    tracing::error!(state, constraint, table, %at, "the database refused a statement");
    Error::Refused { state }
}

/// Whether Postgres rolled the transaction back for a reason that passes: connections cut or not yet
/// taken, a server that is stopping or starting, two transactions in each other's way, or one that
/// ran into the time limits that src/scope.rs sets.
fn is_lost(state: &str) -> bool {
    state.starts_with("08")
        || matches!(
            state,
            "57P01" | "57P02" | "57P03" | "53300" | "40001" | "40P01" | "55P03" | "25P03"
        )
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use hallkeep_core::{Outage, Storage};
    use sqlx::Executor;
    use tracing::span::{Attributes, Id, Record};
    use tracing::subscriber::with_default;
    use tracing::{Metadata, Subscriber};

    use super::*;
    use crate::Store;
    use crate::scope::{InOrganization, Mode};
    use crate::testing::Fixture;

    /// Counts what is logged.
    struct Log(Arc<AtomicUsize>);

    impl Subscriber for Log {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }
        fn record(&self, _: &Id, _: &Record<'_>) {}
        fn record_follows_from(&self, _: &Id, _: &Id) {}
        fn event(&self, _: &tracing::Event<'_>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
        fn enter(&self, _: &Id) {}
        fn exit(&self, _: &Id) {}
    }

    #[tokio::test]
    async fn only_what_the_walls_refuse_is_taken_for_a_sign_in_that_is_over() {
        let fixture = Fixture::create().await;
        let walled =
            "INSERT INTO jobs (id, kind, key) VALUES (gen_random_uuid(), 'send_mail', 'x')";
        for (sql, expected, logged) in [
            (walled, Error::Reference, 0),
            (
                "SELECT 1 / 0",
                Error::Refused {
                    state: "22012".to_owned(),
                },
                1,
            ),
        ] {
            let own = InOrganization::from(fixture.a.organization);
            let mut tx = fixture.store.begin(own).await.unwrap();
            let error = tx.connection().execute(sql).await.unwrap_err();
            let count = Arc::new(AtomicUsize::new(0));
            let error = with_default(Log(count.clone()), || Error::of_a_sign_in(error));
            assert_eq!(error, expected);
            assert_eq!(count.load(Ordering::SeqCst), logged, "{sql}");
        }
    }

    #[tokio::test]
    async fn an_error_does_not_show_the_row_it_ran_into() {
        let fixture = Fixture::create().await;
        let mut superuser = fixture.database.superuser().await;
        let insert = "INSERT INTO person_emails (id, person_id, address, verified_at) SELECT gen_random_uuid(), ";
        for (sql, code) in [
            (
                format!("{insert} id, 'shared@example.com', now() FROM people LIMIT 1"),
                "address_taken",
            ),
            (
                format!("{insert} gen_random_uuid(), 'new@example.com', now()"),
                "not_in_organization",
            ),
            (
                format!("{insert} id, 'no address', now() FROM people LIMIT 1"),
                "value_not_allowed",
            ),
            (
                format!("{insert} 'secret'::uuid, 'new@example.com', now()"),
                "database_refused",
            ),
            (
                "UPDATE people SET name = convert_from('\\x610062', 'UTF8')".to_owned(),
                "value_not_allowed",
            ),
            (
                "UPDATE organizations SET title = '{\"a\": \"secret\\u0000\"}'::jsonb ->> 'a'"
                    .to_owned(),
                "value_not_allowed",
            ),
            (
                "INSERT INTO group_members (organization_id, group_id, membership_id)
                SELECT m.organization_id, g.id, m.id FROM memberships m
                JOIN groups g USING (organization_id) WHERE m.ended_at IS NOT NULL"
                    .to_owned(),
                "not_in_organization",
            ),
            ("DELETE FROM memberships".to_owned(), "database_refused"),
            ("UPDATE issuers SET id = id".to_owned(), "database_refused"),
        ] {
            let error = superuser
                .execute(sqlx::AssertSqlSafe(sql))
                .await
                .unwrap_err();
            let postgres = format!("{error:?}");
            let error = Error::from(error);
            assert_eq!(error.code(), code, "{postgres}");
            let shown = format!("{error} {error:?}");
            for private in [
                "shared@example.com",
                "new@example.com",
                "no address",
                "secret",
                "Key (",
            ] {
                assert!(!shown.contains(private), "{shown}");
            }
        }
    }

    #[tokio::test]
    async fn every_unique_key_that_is_named_exists() {
        let fixture = Fixture::create().await;
        let keys: Vec<String> =
            sqlx::query_scalar("SELECT indexrelid::regclass::text FROM pg_index WHERE indisunique")
                .fetch_all(&mut fixture.database.superuser().await)
                .await
                .unwrap();
        for (name, _) in UNIQUE {
            assert!(keys.iter().any(|key| key == name), "{name}");
        }
    }

    #[test]
    fn each_error_has_a_code_of_its_own() {
        let taken: HashSet<_> = UNIQUE
            .iter()
            .map(|(_, taken)| Error::Taken(*taken))
            .map(|e| e.code())
            .collect();
        assert_eq!(taken.len(), 11);
        let codes = [
            Error::Unavailable,
            Error::Busy,
            Error::Interrupted,
            Error::Renamed,
            Error::Reference,
            Error::Ended,
            Error::Management(Failure::Gone),
            Error::Invalid {
                rule: String::new(),
            },
            Error::Refused {
                state: String::new(),
            },
        ]
        .map(|error| error.code());
        assert_eq!(taken.union(&codes.into_iter().collect()).count(), 20);
    }

    #[test]
    fn a_fault_that_passes_is_told_from_one_that_does_not() {
        for state in [
            "08006", "57P01", "57P02", "57P03", "53300", "40001", "40P01", "55P03", "25P03",
        ] {
            assert!(is_lost(state), "{state}");
        }
        for state in ["", "23505", "42501", "57014"] {
            assert!(!is_lost(state), "{state}");
        }
        assert_eq!(Error::from(sqlx::Error::PoolTimedOut), Error::Unavailable);
        for (error, kind) in [
            (sqlx::Error::RowNotFound, "row not found"),
            (sqlx::Error::Encode("a value".into()), "encode"),
            (sqlx::Error::Decode("a value".into()), "decode"),
            (sqlx::Error::BeginFailed, "other"),
        ] {
            let state = kind.to_owned();
            assert_eq!(Error::from(error), Error::Refused { state });
        }
        let odd = Error::Reference;
        assert_eq!(odd.clone().while_saving(), odd);
    }

    /// A disk that is full does not become less so within seconds, and each try writes a line.
    #[tokio::test]
    async fn a_full_disk_is_not_tried_again() {
        let fixture = Fixture::create().await;
        let runs = &AtomicUsize::new(0);
        let own = InOrganization::from(fixture.a.organization);
        let said = fixture.store.run(Mode::Changes, own, |mut tx| async move {
            runs.fetch_add(1, Ordering::SeqCst);
            let full = "DO $$ BEGIN RAISE EXCEPTION USING ERRCODE = 'disk_full'; END $$";
            tx.connection().execute(full).await?;
            Ok((tx, ()))
        });
        assert_eq!(said.await, Err(Error::Full));
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert_eq!(Error::Full.while_saving(), Error::Full);
    }

    #[test]
    fn what_passes_is_told_from_a_fault() {
        for (error, outage) in [
            (Error::Unavailable, Some(Outage::Away)),
            (Error::Full, Some(Outage::Away)),
            (Error::Interrupted, Some(Outage::Away)),
            (Error::Busy, Some(Outage::Busy)),
            (Error::Reference, None),
        ] {
            assert_eq!(Store::outage(&error), outage, "{error}");
        }
    }
}
