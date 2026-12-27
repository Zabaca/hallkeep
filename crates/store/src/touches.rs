//! Whom a change of the sign-in rules touches (ticket 24): the questions, which are asked of each member
//! in their own scope and say of nobody who it was. What comes of them, `core` says.

use hallkeep_core::{
    Acting, Has, OrganizationId, ProofRow, RulesChange, SeenRow, SessionRow, Touches, Weighing,
};
use sqlx::postgres::PgRow;
use sqlx::{Error as SqlError, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::scope::{InOrganization, Tx};
use crate::sessions::{proven, seconds};

impl Store {
    /// See [`hallkeep_core::Organizations::weigh_rules`].
    pub(crate) async fn touched_by_rules(
        &self,
        by: &Acting,
        version: Option<i64>,
        change: &RulesChange,
        now: OffsetDateTime,
    ) -> Result<Touches> {
        self.read_one_moment(by, |mut tx| async move {
            let was = tx.rules(version).await?.rules;
            let (becomes, changes) = was.changed(change)?;
            if !changes.is_empty() {
                tx = tx.leaves_someone_in(by, by.role(), &becomes, now).await?;
            }
            // It goes from one person to the next, which with thousands takes a small server longer than a
            // list may.
            sqlx::query("SET LOCAL statement_timeout = '5s'")
                .execute(tx.connection())
                .await?;
            let mut weighing = Weighing::new(by.organization(), &was, &becomes, now);
            tx.weigh_people(&mut weighing).await?;
            tx.weigh_sessions(&mut weighing, now).await?;
            Ok((tx, weighing.touches()))
        })
        .await
    }
}

impl Tx<InOrganization> {
    async fn weigh_people(&mut self, weighing: &mut Weighing<'_>) -> Result<()> {
        let sends_mail = self.sends_mail;
        let rows = sqlx::query(
            "SELECT passkey, password, second_step, address, not_shown, count(*) AS people
            FROM what_members_have() GROUP BY 1, 2, 3, 4, 5",
        )
        .fetch_all(self.connection())
        .await?;
        for row in rows {
            let is_so = |column| row.try_get::<bool, _>(column);
            let address = is_so("address")?;
            let has = Has {
                passkeys: is_so("passkey")?.into(),
                // When it was set says nothing here.
                password_since: is_so("password")?.then_some(OffsetDateTime::UNIX_EPOCH),
                second_step: is_so("second_step")?,
                recovery_codes: 0,
                address,
                gets_codes: address && sends_mail,
                to_show: sends_mail && is_so("not_shown")?,
            };
            let people: i64 = row.try_get("people")?;
            weighing.add_people(&has, people.unsigned_abs());
        }
        Ok(())
    }

    async fn weigh_sessions(
        &mut self,
        weighing: &mut Weighing<'_>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let organization = OrganizationId::from_uuid(self.organization());
        let rows = sqlx::query("SELECT * FROM sessions_of_members($1)")
            .bind(now)
            .fetch_all(self.connection())
            .await?;
        // They come one member after the other, and one session after the other.
        let proofs = rows.iter().map(|row| {
            let of: (i32, Uuid) = (row.try_get("member")?, row.try_get("session")?);
            Ok((of, row))
        });
        let proofs = proofs.collect::<Result<Vec<_>, SqlError>>()?;
        for member in proofs.chunk_by(|((one, _), _), ((next, _), _)| one == next) {
            let sessions = member.chunk_by(|((_, one), _), ((_, next), _)| one == next);
            let sessions = sessions.filter_map(|proofs| session(organization, proofs));
            weighing.add_sessions(&sessions.collect::<Result<Vec<_>, _>>()?);
        }
        Ok(())
    }
}

/// None without a row, which there is for each proof.
fn session(
    organization: OrganizationId,
    proofs: &[((i32, Uuid), &PgRow)],
) -> Option<Result<SessionRow, SqlError>> {
    let (_, first) = proofs.first()?;
    let read = || {
        let seen: Option<OffsetDateTime> = first.try_get("seen_here_at")?;
        let idle_here: Option<i32> = first.try_get("idle_here")?;
        let seen = seen.zip(idle_here).map(|(last_seen_at, idle)| SeenRow {
            organization,
            last_seen_at,
            idle: seconds(idle),
        });
        Ok(SessionRow {
            // One of somebody who was disabled is over.
            person_disabled_at: None,
            revoked_at: None,
            expires_at: first.try_get("expires_at")?,
            last_seen_at: first.try_get("last_seen_at")?,
            idle: seconds(first.try_get("session_idle")?),
            seen_in: seen.into_iter().collect(),
            proofs: proofs
                .iter()
                .map(|(_, row)| proof(organization, row))
                .collect::<Result<_, _>>()?,
        })
    };
    Some(read())
}

fn proof(organization: OrganizationId, row: &PgRow) -> Result<ProofRow, SqlError> {
    let name: String = row.try_get("method")?;
    let of: Option<Uuid> = row.try_get("organization_id")?;
    let idle_by: Option<i32> = row.try_get("idle_by_here")?;
    Ok(ProofRow {
        idle: seconds(row.try_get("idle_seconds")?),
        idle_by: idle_by
            .map(|idle| (organization, seconds(idle)))
            .into_iter()
            .collect(),
        ..ProofRow::new(
            proven(&name, of.map(OrganizationId::from_uuid))?,
            row.try_get("proven_at")?,
        )
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::{Duration, Instant};

    use hallkeep_core::{
        EntryFilter, Failure, GetIn, HasOnly, Management, Means, Method, OrganizationFailure,
        Organizations, Page, Role, StillIn,
    };

    use super::*;
    use crate::error::Error;
    use crate::scope::System;
    use crate::testing::{Fixture, Member, Side};

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn methods(methods: &[Method]) -> RulesChange {
        RulesChange {
            methods: Some(BTreeSet::from_iter(methods.iter().copied())),
            ..RulesChange::default()
        }
    }

    async fn weighed(fixture: &Fixture, side: &Side, change: &RulesChange) -> Touches {
        let by = Acting::operator(side.organization);
        let touches = fixture.store.weigh_rules(&by, None, change, now()).await;
        touches.unwrap()
    }

    /// Everybody in the fixture has a passkey, a password and an address, and one session with a passkey.
    #[tokio::test]
    async fn a_change_of_the_rules_says_how_many_it_touches() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let of = |member: &Member| member.person.as_uuid();
        let (member, shared) = (of(&a.member), of(&a.shared));
        let some = format!(
            "DELETE FROM passkeys WHERE person_id IN ('{member}', '{shared}');
            UPDATE second_steps SET confirmed_at = now() WHERE person_id = '{shared}';
            UPDATE organizations SET rules = '{{\"second_step\": false}}'"
        );
        fixture.database.run(some).await;
        let before = "SELECT concat_ws(' ', (SELECT count(*) FROM audit_log),
            (SELECT sum(version) FROM organizations))";
        let was = fixture.database.value(before).await;

        let two_steps = RulesChange {
            second_step: Some(true),
            ..RulesChange::default()
        };
        let touches = weighed(&fixture, a, &two_steps).await;
        let ready = |ready| GetIn {
            ready,
            ..GetIn::default()
        };
        let expected = Touches {
            // The admin, the member and whoever is in both. Whoever left is nobody's to count.
            people: 3,
            now: ready(3),
            then: GetIn {
                second_step: 1,
                ..ready(2)
            },
            has: HasOnly {
                no_second_step: 1,
                only_passkey: 0,
                only_password: 1,
            },
            signed_in: StillIn {
                people: 3,
                ..StillIn::default()
            },
        };
        assert_eq!(touches, expected);
        // Without mail the one with a password alone can show nothing else.
        let without = fixture.store.with_mail(false);
        let by = Acting::operator(a.organization);
        let touches = without.weigh_rules(&by, None, &two_steps, now()).await;
        assert_eq!(touches.unwrap().then.no_way, 1);

        // Whoever signed in with a passkey, in a session that this organization saw them away from.
        let sql = format!(
            "UPDATE session_presence SET last_seen_at = now() - interval '1 minute',
                idle_seconds = 3600 WHERE person_id = '{member}' AND organization_id = '{}';
            UPDATE session_proofs SET proven_at = now() - interval '5 hours'
            WHERE person_id = '{shared}'",
            a.organization
        );
        fixture.database.run(sql).await;
        let shorter = RulesChange {
            methods: Some([Method::Passkey, Method::Password, Method::EmailCode].into()),
            idle_minutes: Some(30),
            longest_hours: Some(4),
            ..RulesChange::default()
        };
        let touches = weighed(&fixture, a, &shorter).await;
        let expected = StillIn {
            people: 3,
            again: 2,
            too_long: 1,
            away_too_long: 1,
            proved_too_little: 0,
        };
        assert_eq!(touches.signed_in, expected);
        let touches = weighed(&fixture, a, &methods(&[Method::Password])).await;
        assert_eq!(touches.signed_in.proved_too_little, 3);
        assert_eq!(touches.has.no_second_step, 1);

        assert_eq!(fixture.database.value(before).await, was);

        // How long they had been away before a session took the place of another is kept with the proof: for
        // every organization, or for this one, which saw them in its apps.
        let idle = RulesChange {
            idle_minutes: Some(30),
            ..RulesChange::default()
        };
        let here = "UPDATE session_presence SET last_seen_at = now(), idle_seconds = 0;
            UPDATE sessions SET last_seen_at = now(), idle_seconds = 0;
            UPDATE session_proofs SET proven_at = now(), idle_seconds = 0, idle_by = '{}',
                idle_by_seconds = '{}'";
        for (set, away) in [
            ("idle_seconds = 0".to_owned(), 0),
            ("idle_seconds = 3600".to_owned(), 1),
            (
                format!(
                    "idle_by = '{{{}}}', idle_by_seconds = '{{3600}}'",
                    a.organization
                ),
                1,
            ),
            (
                format!(
                    "idle_seconds = 3600, idle_by = '{{{}}}', idle_by_seconds = '{{60}}'",
                    a.organization
                ),
                0,
            ),
        ] {
            fixture.database.run(here).await;
            let sql = format!("UPDATE session_proofs SET {set} WHERE person_id = '{member}'");
            fixture.database.run(sql).await;
            let touches = weighed(&fixture, a, &idle).await;
            assert_eq!(touches.signed_in.away_too_long, away, "{set}");
        }
    }

    /// What was proven in one session counts together, and nothing of another does.
    #[tokio::test]
    async fn each_session_is_weighed_by_itself() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let (person, session) = (a.member.person.as_uuid(), a.member.session.as_uuid());
        let other = Uuid::now_v7();
        let proof = |session: Uuid, method: &str| {
            format!(
                "INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
                VALUES (gen_random_uuid(), '{session}', '{person}', '{method}', now());"
            )
        };
        let sql = format!(
            "UPDATE organizations SET rules = '{{\"second_step\": false}}';
            DELETE FROM session_proofs WHERE person_id = '{person}'; {} {}",
            proof(session, "password"),
            proof(session, "totp")
        );
        fixture.database.run(sql).await;
        let two_steps = RulesChange {
            second_step: Some(true),
            ..RulesChange::default()
        };
        let touches = weighed(&fixture, a, &two_steps).await;
        assert_eq!((touches.signed_in.people, touches.signed_in.again), (3, 0));
        let sql = format!(
            "INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
            VALUES ('{other}', '{person}', pg_catalog.sha256('other'), now() + interval '1 day'); {}",
            proof(other, "password")
        );
        fixture.database.run(sql).await;
        let touches = weighed(&fixture, a, &two_steps).await;
        let expected = StillIn {
            people: 3,
            again: 1,
            proved_too_little: 1,
            ..StillIn::default()
        };
        assert_eq!(touches.signed_in, expected);
    }

    /// An address that they gave and did not show yet is something that they can still do, where a letter
    /// can go there.
    #[tokio::test]
    async fn an_address_that_was_not_shown_helps_only_with_mail() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let sql = format!(
            "UPDATE person_emails SET verified_at = NULL WHERE person_id = '{}'",
            a.member.person.as_uuid()
        );
        fixture.database.run(sql).await;
        let by = Acting::operator(a.organization);
        for (sends_mail, no_way) in [(true, 0), (false, 1)] {
            let store = fixture.store.with_mail(sends_mail);
            let password = methods(&[Method::Password]);
            let touches = store.weigh_rules(&by, None, &password, now()).await;
            assert_eq!(touches.unwrap().then.no_way, no_way);
        }
    }

    /// Two ways to ask the same thing, of one person and of all.
    #[tokio::test]
    async fn all_are_asked_for_what_one_is() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let id = a.member.person.as_uuid();
        for change in [
            "SELECT 1".to_owned(),
            format!("UPDATE second_steps SET confirmed_at = now() WHERE person_id = '{id}'"),
            format!("UPDATE person_emails SET verified_at = NULL WHERE person_id = '{id}'"),
            format!(
                "UPDATE passkeys SET passkey_domain = 'old.example.com' WHERE person_id = '{id}'"
            ),
            format!("DELETE FROM passwords WHERE person_id = '{id}'"),
            format!("DELETE FROM person_emails WHERE person_id = '{id}'"),
        ] {
            fixture.database.run(change).await;
            let mut one_by_one = Vec::new();
            for member in [&a.admin, &a.member, &a.shared] {
                let has = store.has(member.person).await.unwrap();
                one_by_one.push([
                    has.passkeys > 0,
                    has.password_since.is_some(),
                    has.second_step,
                    has.address,
                    has.to_show,
                ]);
            }
            let mut tx = store
                .begin(InOrganization::from(a.organization))
                .await
                .unwrap();
            let all: Vec<(bool, bool, bool, bool, bool)> =
                sqlx::query_as("SELECT * FROM what_members_have()")
                    .fetch_all(tx.connection())
                    .await
                    .unwrap();
            let mut all: Vec<_> = all.into_iter().map(<[bool; 5]>::from).collect();
            one_by_one.sort_unstable();
            all.sort_unstable();
            assert_eq!(all, one_by_one);
            // What comes after it in the transaction is asked as the organization again.
            let scope: (Option<Uuid>, Option<Uuid>) =
                sqlx::query_as("SELECT scope_organization(), scope_person()")
                    .fetch_one(tx.connection())
                    .await
                    .unwrap();
            assert_eq!(scope, (Some(a.organization.as_uuid()), None));
        }
    }

    /// Refusal R17: neither question says anything outside an organization, nor of another one's people,
    /// and what somebody proved to another organization or did there is not in it.
    #[tokio::test]
    async fn nothing_is_said_of_whoever_belongs_elsewhere() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let sql = format!(
            "UPDATE sessions SET last_seen_at = now(), idle_seconds = 0;
            UPDATE session_presence SET idle_seconds = 7777 WHERE organization_id = '{}';
            INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at)
                VALUES (gen_random_uuid(), '{}', '{}', 'outside_login', '{}', now())",
            b.organization,
            fixture.shared_session.as_uuid(),
            fixture.shared.as_uuid(),
            b.organization
        );
        fixture.database.run(sql).await;
        let asked = async |tx: &mut sqlx::PgConnection| {
            let have = "SELECT count(*) FROM what_members_have()";
            let sessions = "SELECT coalesce(string_agg(concat_ws(' ', method, idle_here,
                organization_id), ',' ORDER BY method, idle_here), '') FROM sessions_of_members(now())";
            let have: i64 = sqlx::query_scalar(have).fetch_one(&mut *tx).await.unwrap();
            let sessions: String = sqlx::query_scalar(sessions).fetch_one(tx).await.unwrap();
            (have, sessions)
        };
        let mut tx = store
            .begin(InOrganization::from(a.organization))
            .await
            .unwrap();
        let (have, sessions) = asked(tx.connection()).await;
        assert_eq!(have, 3);
        let elsewhere = b.organization.as_uuid().to_string();
        assert!(!sessions.contains("7777") && !sessions.contains(&elsewhere));
        assert_eq!(sessions.matches("passkey").count(), 3, "{sessions}");
        let mut tx = store.begin(System::FindSession).await.unwrap();
        assert_eq!(asked(tx.connection()).await, (0, String::new()));
        let mut tx = store
            .begin(crate::scope::AsPerson::new(a.admin.person))
            .await
            .unwrap();
        assert_eq!(asked(tx.connection()).await, (0, String::new()));
    }

    #[tokio::test]
    async fn what_would_be_refused_is_refused_before_it_as_well() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = Acting::operator(a.organization);
        let owner = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{}', '{}', '{}')",
            a.organization,
            a.member.membership.as_uuid(),
            a.roles.owner.as_uuid()
        );
        fixture.database.run(owner).await;
        let weigh = async |by: &Acting, version, change: &RulesChange| {
            let before = store.weigh_rules(by, version, change, now()).await;
            let done = store.change_rules(by, version, change, now()).await;
            assert_eq!(before.clone().map(drop), done.map(drop));
            before.map(drop)
        };
        let refused = |why| Err(Error::Management(Failure::Organization(why)));
        let code = methods(&[Method::EmailCode]);
        // A second step that was begun and not shown is none.
        assert_eq!(
            weigh(&by, None, &code).await,
            refused(OrganizationFailure::RulesShutOutOwners)
        );
        let nothing = weigh(&by, None, &methods(&[])).await;
        assert!(matches!(
            nothing,
            Err(Error::Management(Failure::Organization(
                OrganizationFailure::RulesNobodyMeets(_)
            )))
        ));
        let old = weigh(&by, Some(1000), &methods(&[Method::Passkey])).await;
        assert!(old.is_err());
        // Whoever is there with a passkey would not be let in by a password.
        let admin = store.sign_in_rules(&by).await.unwrap();
        assert_eq!(admin.rules.methods.len(), 2);
        let session = hallkeep_core::decide_inside(
            store,
            a.admin.person,
            a.organization,
            a.admin.session,
            now(),
        );
        let admin = session.await.unwrap().unwrap();
        assert_eq!(admin.role(), Role::Admin);
        let password = RulesChange {
            second_step: Some(false),
            ..methods(&[Method::Password])
        };
        assert!(matches!(
            weigh(&admin, None, &password).await,
            Err(Error::Management(Failure::Organization(
                OrganizationFailure::RulesShutOutMaker(_)
            )))
        ));
        let entries = EntryFilter::default();
        let page = Page {
            after: None,
            limit: 200,
        };
        let entries = store.entries(&by, &entries, page).await.unwrap().items;
        assert!(
            entries
                .iter()
                .all(|one| one.kind != "sign_in_rules_changed")
        );
    }

    /// With 5,000 people, whom Postgres does not know of yet. It believes the tables are empty, as they
    /// were when it last counted.
    #[tokio::test]
    async fn five_thousand_people_are_weighed_soon() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let fill = format!(
            "ANALYZE;
            CREATE TEMP TABLE new AS SELECT gen_random_uuid() AS id, gen_random_uuid() AS session, n
                FROM generate_series(1, 5000) n;
            INSERT INTO people (id, name) SELECT id, 'Robin ' || n FROM new;
            INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT gen_random_uuid(), id, 'robin' || n || '@example.com', now() FROM new;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT gen_random_uuid(), '{}', id, 'Robin ' || n, 'robin' || n || '@example.com' FROM new;
            INSERT INTO passwords (person_id, hash) SELECT id, 'not a hash' FROM new;
            INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name)
                SELECT gen_random_uuid(), id, 'login.example.com', id::text::bytea, '{{}}', 'laptop'
                FROM new WHERE n % 2 = 0;
            INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                SELECT s, id, sha256(s::text::bytea), now() + interval '1 day'
                FROM new, LATERAL (VALUES (session), (gen_random_uuid())) AS one (s);
            INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
                SELECT gen_random_uuid(), id, person_id, 'password', now() - interval '2 hours'
                FROM sessions WHERE person_id IN (SELECT id FROM new)",
            a.organization
        );
        fixture.database.run(fill).await;
        let rules = "UPDATE organizations SET rules = '{\"second_step\": false}'";
        fixture.database.run(rules).await;
        let change = RulesChange {
            second_step: Some(true),
            longest_hours: Some(1),
            ..RulesChange::default()
        };
        let begun = Instant::now();
        let touches = weighed(&fixture, a, &change).await;
        let took = begun.elapsed();
        assert_eq!((touches.people, touches.then.second_step), (5003, 2500));
        assert_eq!(touches.signed_in.too_long, 5000);
        // Far more than it takes, and far less than reading a table for each of them.
        assert!(took < Duration::from_secs(20), "{took:?}");
    }
}
