//! Whom a change of the sign-in rules touches (ticket 24): the questions, which are asked of each member
//! in their own scope and say of nobody who it was. What comes of them, `core` says.

use hallkeep_core::{Acting, Has, JOINED_LATELY, OutsideLoginId, RulesChange, Touches, Weighing};
use sqlx::postgres::PgRow;
use sqlx::{Executor, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::scope::{InOrganization, Tx};

/// What each member who joined by then, and has said that their address is theirs, has to sign in with, as
/// `has` in src/means.rs asks it of one, and how many have the same. Of the others nothing is even asked, so
/// that not the time that it takes tells anything of them either.
///
/// What people have set up is theirs, and no wall is opened for this: the statement goes into the scope of
/// each person itself, before it asks anything of them. It is one statement, because one for each person
/// takes ten times as long.
///
/// So it matters in what order Postgres does this, and only what is here makes sure of it:
/// - `CASE` asks nothing before its condition is met.
/// - Each question compares with `m.person_id` and gives a value, so it is asked anew for each person. An
///   `EXISTS` there could be answered for all at once, in the scope of whoever comes first, and would say of
///   everybody else that they have nothing.
macro_rules! what_members_have {
    ($more:literal) => {
        concat!("SELECT has, count(*) AS people FROM (
        SELECT CASE WHEN set_config('hallkeep.person', m.person_id::text, true) <> '' THEN ARRAY[
            (SELECT count(*) > 0 FROM passkeys k WHERE k.person_id = m.person_id
                AND k.passkey_domain = (SELECT passkey_domain FROM issuers)),
            (SELECT count(*) > 0 FROM passwords p WHERE p.person_id = m.person_id),
            (SELECT count(*) > 0 FROM second_steps s WHERE s.person_id = m.person_id
                AND s.kind = 'totp' AND s.confirmed_at IS NOT NULL),
            (SELECT count(*) > 0 FROM person_emails e WHERE e.person_id = m.person_id
                AND e.verified_at IS NOT NULL),
            (SELECT count(*) > 0 FROM person_emails e WHERE e.person_id = m.person_id
                AND e.verified_at IS NULL)
            OR (SELECT count(*) > 0 FROM memberships o WHERE o.person_id = m.person_id
                AND o.ended_at IS NULL AND NOT EXISTS (SELECT FROM person_emails e
                    WHERE e.person_id = m.person_id AND e.address_key = o.address_key))",
            $more, "
        ] END AS has
        FROM memberships m WHERE m.organization_id = $1 AND m.ended_at IS NULL
            AND greatest(m.created_at, m.came_back_at) <= $2 AND m.address_said
    ) asked GROUP BY has")
    };
}
const WHAT_MEMBERS_HAVE: &str = what_members_have!("");

/// The same, and whether they come in by the outside login $3, and by another one that is on.
const WHAT_THEY_HAVE_AND_COME_BY: &str = what_members_have!(
    ",
            (SELECT count(*) > 0 FROM outside_people o WHERE o.person_id = m.person_id
                AND o.organization_id = $1 AND o.login_id = $3),
            (SELECT count(*) > 0 FROM outside_people o JOIN outside_editions e
                    ON e.organization_id = o.organization_id AND e.login_id = o.login_id
                WHERE o.person_id = m.person_id AND o.organization_id = $1 AND o.login_id <> $3)"
);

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
                tx = tx.leaves_someone_in(by, &was, &becomes, now).await?;
                tx.go_with_outside(&was, &becomes).await?;
            }
            // It asks about each person, which with a hundred thousand takes a small server longer than a list
            // may.
            sqlx::query("SET LOCAL statement_timeout = '5s'")
                .execute(tx.connection())
                .await?;
            let joined_by = now - JOINED_LATELY;
            let (lately, not_said) = tx.counted_apart(joined_by).await?;
            let mut weighing = Weighing::new(&was, &becomes, lately, not_said);
            tx.weigh_people(&mut weighing, joined_by).await?;
            Ok((tx, weighing.touches()))
        })
        .await
    }
}

/// What somebody has, by the answers to [`WHAT_MEMBERS_HAVE`].
fn in_row(
    [passkey, password, second_step, address, not_shown]: [bool; 5],
    sends_mail: bool,
) -> Has {
    Has {
        passkeys: usize::from(passkey),
        // When it was set says nothing here.
        password_since: password.then_some(OffsetDateTime::UNIX_EPOCH),
        second_step,
        recovery_codes: 0,
        address,
        gets_codes: address && sends_mail,
        to_show: sends_mail && not_shown,
    }
}

impl Tx<InOrganization> {
    /// How many are only counted: who joined after then, and of the others who have not said that their
    /// address is theirs.
    async fn counted_apart(&mut self, joined_by: OffsetDateTime) -> Result<(u64, u64)> {
        let (lately, not_said): (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE greatest(created_at, came_back_at) > $2),
                count(*) FILTER (WHERE greatest(created_at, came_back_at) <= $2 AND NOT address_said)
            FROM memberships WHERE organization_id = $1 AND ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(joined_by)
        .fetch_one(self.connection())
        .await?;
        Ok((lately.unsigned_abs(), not_said.unsigned_abs()))
    }

    async fn weigh_people(
        &mut self,
        weighing: &mut Weighing<'_>,
        joined_by: OffsetDateTime,
    ) -> Result<()> {
        let sends_mail = self.sends_mail;
        if weighing.asks_who_comes_by_it() {
            // By any that is on: no login has this id.
            let none = OutsideLoginId::from_uuid(Uuid::nil());
            for row in self.what_members_have(joined_by, Some(none)).await? {
                let [a, b, c, d, e, _, comes_by_it]: [bool; 7] = row.try_get("has")?;
                let people: i64 = row.try_get("people")?;
                let has = in_row([a, b, c, d, e], sends_mail);
                weighing.add_people_by_login(&has, comes_by_it, people.unsigned_abs());
            }
            return Ok(());
        }
        for row in self.what_members_have(joined_by, None).await? {
            let people: i64 = row.try_get("people")?;
            weighing.add_people(
                &in_row(row.try_get("has")?, sends_mail),
                people.unsigned_abs(),
            );
        }
        Ok(())
    }

    /// The same of those alone who come in by this outside login. Not of whoever comes by another that is on, where
    /// `another` says that such a one counts.
    pub(crate) async fn weigh_who_came_by(
        &mut self,
        weighing: &mut Weighing<'_>,
        joined_by: OffsetDateTime,
        login: OutsideLoginId,
        another: bool,
    ) -> Result<()> {
        let sends_mail = self.sends_mail;
        for row in self.what_members_have(joined_by, Some(login)).await? {
            let [a, b, c, d, e, by_it, by_another]: [bool; 7] = row.try_get("has")?;
            if by_it && !(another && by_another) {
                let people: i64 = row.try_get("people")?;
                weighing.add_people(&in_row([a, b, c, d, e], sends_mail), people.unsigned_abs());
            }
        }
        Ok(())
    }

    /// Asks [`WHAT_MEMBERS_HAVE`], and comes back to the organization from the person who was last.
    async fn what_members_have(
        &mut self,
        joined_by: OffsetDateTime,
        login: Option<OutsideLoginId>,
    ) -> Result<Vec<PgRow>> {
        // Each question is about one person. When Postgres counted a table while it was empty it would read
        // all of it each time, so here it always goes by an index.
        let settings = "SET LOCAL enable_seqscan = off; SET LOCAL jit = off";
        self.connection().execute(settings).await?;
        let organization = self.organization();
        let asked = match login {
            None => sqlx::query(WHAT_MEMBERS_HAVE)
                .bind(organization)
                .bind(joined_by),
            Some(login) => sqlx::query(WHAT_THEY_HAVE_AND_COME_BY)
                .bind(organization)
                .bind(joined_by)
                .bind(login.as_uuid()),
        };
        let rows = asked.fetch_all(self.connection()).await;
        let returned = self.come_back().await;
        // What failed first says why. The way back fails after it in any case.
        let rows = rows?;
        returned?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use super::*;
    use crate::error::Error;
    use crate::manage::tests::{agent, inside};
    use crate::scope::System;
    use crate::testing::{Fixture, Member, Side, until};
    use hallkeep_core::{
        EntryFilter, Failure, GetIn, Management, Means, MembershipId, Method, OrganizationFailure,
        Organizations, Page, Role, Worse,
    };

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

    /// Everybody in the fixture joined long ago, an organization that is as old, and nobody comes from outside: with a
    /// login that is on no second step can be asked for.
    const LONG_AGO: &str = "UPDATE outside_logins SET disabled_at = now();
        UPDATE memberships SET created_at = now() - interval '30 days';
        UPDATE organizations SET created_at = now() - interval '30 days'";

    async fn joined_long_ago() -> Fixture {
        let fixture = Fixture::create().await;
        fixture.agents_need_no_approval().await;
        fixture.database.run(LONG_AGO).await;
        fixture
    }

    /// Everybody in the fixture has a passkey, a password and an address.
    #[tokio::test]
    async fn a_change_of_the_rules_says_how_many_it_touches() {
        let fixture = joined_long_ago().await;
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
            joined_lately: 0,
            address_not_said: 0,
            now: ready(3),
            then: GetIn {
                second_step: 1,
                ..ready(2)
            },
            worse: Worse {
                second_step: 1,
                ..Worse::default()
            },
        };
        assert_eq!(touches, expected);
        // Without mail the one with a password alone can show nothing else.
        let without = fixture.store.with_mail(false);
        let by = Acting::operator(a.organization);
        let touches = without.weigh_rules(&by, None, &two_steps, now()).await;
        let touches = touches.unwrap();
        assert_eq!((touches.then.no_way, touches.worse.no_way), (1, 1));
        assert_eq!(fixture.database.value(before).await, was);
    }

    /// What an organization may send to learn more of somebody by asking twice.
    fn all_changes() -> Vec<RulesChange> {
        use Method::{EmailCode, Passkey, Password};
        let mut changes = Vec::new();
        for ways in [
            &[Passkey][..],
            &[Password],
            &[EmailCode],
            &[Passkey, Password],
            &[Passkey, EmailCode],
            &[Password, EmailCode],
            &[Passkey, Password, EmailCode],
        ] {
            for second_step in [false, true] {
                changes.push(RulesChange {
                    second_step: Some(second_step),
                    idle_minutes: Some(1),
                    longest_hours: Some(1),
                    ..methods(ways)
                });
            }
        }
        changes
    }

    /// What a key is told of each, before the change and by it. The rules are put back each time.
    async fn all_answers(fixture: &Fixture, by: &Acting) -> Vec<Result<Touches>> {
        let rules = format!(
            "(SELECT rules FROM organizations WHERE id = '{}')",
            by.organization()
        );
        let was = fixture.database.value(rules).await;
        let mut answers = Vec::new();
        for change in all_changes() {
            let before = fixture.store.weigh_rules(by, None, &change, now()).await;
            let done = fixture.store.change_rules(by, None, &change, now()).await;
            assert_eq!(before.clone().map(drop), done.map(drop), "{change:?}");
            let back = format!(
                "UPDATE organizations SET rules = '{was}' WHERE id = '{}'",
                by.organization()
            );
            fixture.database.run(back).await;
            answers.push(before);
        }
        answers
    }

    /// Refusal R17: whoever asks before and after somebody joins cannot tell whether they were here
    /// before, and so belong to another organization. Neither the counts nor the refusals say it, also when
    /// the one who joins is made an owner beside one who has a passkey alone.
    #[tokio::test]
    async fn nobody_can_tell_whether_whoever_joins_belongs_elsewhere() {
        for as_owner in [false, true] {
            let fixture = joined_long_ago().await;
            let (a, b) = (&fixture.a, &fixture.b);
            let owner = a.roles.owner.as_uuid();
            let own = |membership: Uuid| {
                format!(
                    "INSERT INTO membership_roles (organization_id, membership_id, role_id)
                    VALUES ('{}', '{membership}', '{owner}');",
                    a.organization
                )
            };
            let first = format!(
                "UPDATE organizations SET rules = '{{\"second_step\": false}}';
                DELETE FROM passwords WHERE person_id = '{0}';
                DELETE FROM person_emails WHERE person_id = '{0}'; {1}",
                a.admin.person.as_uuid(),
                own(a.admin.membership.as_uuid())
            );
            fixture.database.run(first).await;
            let (key, _) = agent(&fixture.store, a, "ops", [7; 32]).await;
            let joins = |person: Uuid| {
                let membership = Uuid::now_v7();
                format!(
                    "INSERT INTO memberships (id, organization_id, person_id, name, address)
                    VALUES ('{membership}', '{}', '{person}', 'Robin', '{person}@example.com'); {}",
                    a.organization,
                    if as_owner {
                        own(membership)
                    } else {
                        String::new()
                    }
                )
            };
            let (with_passkey, with_password) = (Uuid::now_v7(), Uuid::now_v7());
            // Whoever belongs elsewhere is signed in there, with a passkey, a password and a second step.
            let elsewhere = b.member.person.as_uuid();
            let elsewhere_with_password = b.admin.person.as_uuid();
            let returns = a.ended.person.as_uuid();
            let mut before = all_answers(&fixture, &key).await;
            let refused = before.iter().filter(|answer| answer.is_err()).count();
            assert_eq!(refused, 6, "the owner has a passkey alone");
            for (who, sql) in [
                (
                    "new, with a passkey",
                    format!(
                        "INSERT INTO people (id, name) VALUES ('{with_passkey}', 'Robin');
                        INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name)
                        VALUES (gen_random_uuid(), '{with_passkey}', 'login.example.com', 'one', '{{}}', 'laptop');
                        {}",
                        joins(with_passkey)
                    ),
                ),
                (
                    "new, with a password",
                    format!(
                        "INSERT INTO people (id, name) VALUES ('{with_password}', 'Robin');
                        INSERT INTO person_emails (id, person_id, address, verified_at)
                        VALUES (gen_random_uuid(), '{with_password}', '{with_password}@example.com', now());
                        INSERT INTO passwords (person_id, hash) VALUES ('{with_password}', 'not a hash'); {}",
                        joins(with_password)
                    ),
                ),
                (
                    "elsewhere, with all there is",
                    format!(
                        "UPDATE second_steps SET confirmed_at = now() WHERE person_id = '{elsewhere}'; {}",
                        joins(elsewhere)
                    ),
                ),
                (
                    "elsewhere, with a password alone",
                    format!(
                        "DELETE FROM passkeys WHERE person_id = '{elsewhere_with_password}'; {}",
                        joins(elsewhere_with_password)
                    ),
                ),
                (
                    "was here years ago",
                    format!(
                        "SELECT set_config('hallkeep.organization', '{}', false),
                            set_config('hallkeep.person', '{returns}', false);
                        UPDATE memberships SET ended_at = NULL
                        WHERE person_id = '{returns}' AND organization_id = '{0}'; {1}",
                        a.organization,
                        if as_owner { own(a.ended.membership.as_uuid()) } else { String::new() }
                    ),
                ),
            ] {
                fixture.database.run(sql).await;
                let after = all_answers(&fixture, &key).await;
                for touches in before.iter_mut().flatten() {
                    touches.people += 1;
                    touches.joined_lately += 1;
                }
                assert_eq!(after, before, "{who}, as an owner: {as_owner}");
                // Nor by where they sign in meanwhile.
                let more = "UPDATE sessions SET last_seen_at = now(), idle_seconds = 0;
                    UPDATE session_proofs SET proven_at = now()";
                fixture.database.run(more).await;
                assert_eq!(all_answers(&fixture, &key).await, before, "{who}");
            }
            let lately = before.iter().flatten().map(|touches| touches.joined_lately);
            assert!(lately.eq([5; 8]));
        }
    }

    /// Refusal R17, and whom it must not stop: in an organization that is new itself the first owner
    /// counts, or it could not change its rules, and in each whoever is signed in and asks.
    #[tokio::test]
    async fn a_new_owner_counts_when_they_are_the_first_or_ask_themselves() {
        let fixture = Fixture::create().await;
        fixture.agents_need_no_approval().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (first, second) = (&a.admin, &a.member);
        let of = |member: &Member| member.person.as_uuid();
        // The first has a password alone, the second a passkey alone.
        let sql = format!(
            "UPDATE organizations SET rules = '{{\"second_step\": false}}';
            DELETE FROM passkeys WHERE person_id = '{}';
            DELETE FROM passwords WHERE person_id = '{}';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT '{2}', m, '{3}' FROM unnest(ARRAY['{4}', '{5}']::uuid[]) AS m",
            of(first),
            of(second),
            a.organization,
            a.roles.owner.as_uuid(),
            first.membership.as_uuid(),
            second.membership.as_uuid()
        );
        fixture.database.run(sql).await;
        let (key, _) = agent(store, a, "ops", [7; 32]).await;
        let signed_in = inside(store, a, second).await;
        let admin = {
            let sql = format!(
                "INSERT INTO membership_roles (organization_id, membership_id, role_id)
                VALUES ('{}', '{}', '{}') ON CONFLICT DO NOTHING",
                a.organization,
                a.shared.membership.as_uuid(),
                a.roles.admin.as_uuid()
            );
            fixture.database.run(sql).await;
            inside(store, a, &a.shared).await
        };
        assert_eq!((signed_in.role(), admin.role()), (Role::Owner, Role::Admin));
        let passkey = methods(&[Method::Passkey]);
        let password = methods(&[Method::Password]);
        let shut_out = Err(Error::Management(Failure::Organization(
            OrganizationFailure::RulesShutOutOwners,
        )));
        for (what, organization_since, first_since, second_since, by, change, may) in [
            (
                "first day",
                "3 hours",
                "2 hours",
                "1 hour",
                &key,
                &password,
                true,
            ),
            (
                "first day, the other",
                "3 hours",
                "2 hours",
                "1 hour",
                &key,
                &passkey,
                false,
            ),
            (
                "first day, the other first",
                "3 hours",
                "1 hour",
                "2 hours",
                &key,
                &passkey,
                true,
            ),
            (
                "a week to the hour",
                "167 hours",
                "2 hours",
                "1 hour",
                &key,
                &password,
                true,
            ),
            (
                "an old one with new owners",
                "169 hours",
                "2 hours",
                "1 hour",
                &key,
                &password,
                false,
            ),
            (
                "the same by themselves",
                "30 days",
                "2 hours",
                "1 hour",
                &signed_in,
                &passkey,
                true,
            ),
            (
                "by a key", "30 days", "30 days", "2 days", &key, &passkey, false,
            ),
            (
                "by an admin",
                "30 days",
                "30 days",
                "2 days",
                &admin,
                &passkey,
                false,
            ),
            (
                "by themselves",
                "30 days",
                "30 days",
                "2 days",
                &signed_in,
                &passkey,
                true,
            ),
            (
                "after a week",
                "30 days",
                "30 days",
                "8 days",
                &key,
                &passkey,
                true,
            ),
        ] {
            let sql = format!(
                "UPDATE organizations SET rules = '{{\"second_step\": false}}',
                    created_at = now() - interval '{organization_since}';
                UPDATE memberships SET created_at = now() - interval '{first_since}'
                    WHERE id = '{}';
                UPDATE memberships SET created_at = now() - interval '{second_since}'
                    WHERE id = '{}'",
                first.membership.as_uuid(),
                second.membership.as_uuid()
            );
            fixture.database.run(sql).await;
            let expected = if may { Ok(()) } else { shut_out.clone() };
            let before = store.weigh_rules(by, None, change, now()).await;
            assert_eq!(before.map(drop), expected, "{what}");
            let done = store.change_rules(by, None, change, now()).await;
            assert_eq!(done.map(drop), expected, "{what}");
        }
    }

    /// Refusal R17: an owner who gives the role up for a while, and has it back from a second mailbox of
    /// their own, learns nothing of the newcomer who is then the owner that is here longest.
    #[tokio::test]
    async fn nobody_steps_aside_to_learn_of_a_new_owner() {
        let mut answers = Vec::new();
        for elsewhere in [false, true] {
            let fixture = joined_long_ago().await;
            let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
            let (robin, mailbox) = (&a.admin, &a.member);
            let (key, _) = agent(store, a, "ops", [7; 32]).await;
            // Whoever is new has a passkey alone, and whoever belongs elsewhere a password too.
            let (newcomer, membership) = (b.member.person.as_uuid(), MembershipId::new());
            let less = if elsewhere {
                String::new()
            } else {
                format!("DELETE FROM passwords WHERE person_id = '{newcomer}';")
            };
            let sql = format!(
                "UPDATE organizations SET rules = '{{\"second_step\": false}}'; {less}
                DELETE FROM passwords WHERE person_id IN ('{}', '{}');
                INSERT INTO memberships (id, organization_id, person_id, name, address, created_at)
                VALUES ('{membership}', '{}', '{newcomer}', 'Sam', 'sam@example.com',
                    now() - interval '2 hours');
                UPDATE memberships SET created_at = now() - interval '1 hour' WHERE id = '{}'",
                robin.person.as_uuid(),
                mailbox.person.as_uuid(),
                a.organization,
                mailbox.membership
            );
            fixture.database.run(sql).await;
            let by = Acting::operator(a.organization);
            for owner in [robin.membership, membership, mailbox.membership] {
                store.give_role(&by, owner, Role::Owner).await.unwrap();
            }
            let itself = inside(store, a, robin).await;
            let gives_up = store.take_role(&itself, robin.membership, Role::Owner);
            gives_up.await.unwrap();
            answers.push(all_answers(&fixture, &key).await);
            let second = inside(store, a, mailbox).await;
            let back = store.give_role(&second, robin.membership, Role::Owner);
            back.await.unwrap();
        }
        assert_eq!(answers[0], answers[1]);
        // All but the one that leaves the ways in as they are.
        let refused = answers[0].iter().filter(|answer| answer.is_err()).count();
        assert_eq!(refused, 13);
    }

    /// Refusal R19 is about the ways to sign in. Where those stay as they are, no owner is asked about: an
    /// owner whom they shut out already loses nothing by shorter sign-ins, and a refusal would tell of them.
    #[tokio::test]
    async fn rules_that_leave_the_ways_in_alone_are_not_refused_for_an_owner() {
        let fixture = joined_long_ago().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let sql = format!(
            "UPDATE organizations SET rules = '{{\"methods\": [\"password\"], \"second_step\": false}}';
            DELETE FROM passwords WHERE person_id = '{}'",
            a.admin.person.as_uuid()
        );
        fixture.database.run(sql).await;
        let by = Acting::operator(a.organization);
        let owner = a.admin.membership;
        store.give_role(&by, owner, Role::Owner).await.unwrap();
        let (key, _) = agent(store, a, "ops", [7; 32]).await;
        let shut_out = Err(Error::Management(Failure::Organization(
            OrganizationFailure::RulesShutOutOwners,
        )));
        let shorter = RulesChange {
            idle_minutes: Some(30),
            longest_hours: Some(3),
            ..RulesChange::default()
        };
        let second_step = RulesChange {
            second_step: Some(true),
            ..shorter.clone()
        };
        let other_way = RulesChange {
            longest_hours: Some(3),
            ..methods(&[Method::Password, Method::EmailCode])
        };
        // Without mail nobody gets in by a code either.
        let store = store.with_mail(false);
        for (change, expected) in [
            (&second_step, shut_out.clone()),
            (&other_way, shut_out),
            (&shorter, Ok(())),
        ] {
            let before = store.weigh_rules(&key, None, change, now()).await;
            assert_eq!(before.map(drop), expected, "{change:?}");
            let done = store.change_rules(&key, None, change, now()).await;
            assert_eq!(done.map(drop), expected, "{change:?}");
        }
        // Where the rules cannot be read, a passkey stands in for what they say. That is no way that stays.
        let whole = RulesChange {
            second_step: Some(true),
            idle_minutes: Some(30),
            longest_hours: Some(3),
            ..methods(&[Method::Passkey])
        };
        for (stored, expected) in [
            (r#"{"methods": ["knock"]}"#, false),
            (r#"{"methods": ["passkey"], "idle_minutes": 0}"#, true),
        ] {
            let sql = format!(
                "DELETE FROM passkeys WHERE person_id = '{}';
                ALTER TABLE organizations DROP CONSTRAINT IF EXISTS rules_can_be_met;
                UPDATE organizations SET rules = '{stored}'",
                a.admin.person.as_uuid()
            );
            fixture.database.run(sql).await;
            let before = store.weigh_rules(&key, None, &whole, now()).await;
            assert_eq!(before.is_ok(), expected, "{stored} {before:?}");
        }
    }

    /// Whoever joined lately and would be worse off is not said to be: that alone would tell of them.
    #[tokio::test]
    async fn whoever_joined_lately_is_not_among_those_who_are_worse_off() {
        let fixture = joined_long_ago().await;
        let a = &fixture.a;
        let password =
            "UPDATE organizations SET rules = '{\"second_step\": false}'; DELETE FROM passkeys";
        fixture.database.run(password).await;
        let passkey = methods(&[Method::Passkey]);
        assert_eq!(weighed(&fixture, a, &passkey).await.worse.no_way, 3);
        let lately = format!(
            "UPDATE memberships SET created_at = now() - interval '1 day' WHERE id = '{}'",
            a.member.membership.as_uuid()
        );
        fixture.database.run(lately).await;
        let touches = weighed(&fixture, a, &passkey).await;
        let worse = Worse {
            no_way: 2,
            ..Worse::default()
        };
        assert_eq!((touches.worse, touches.joined_lately), (worse, 1));
    }

    /// Seven days after they joined, or came back, they count as everybody does.
    #[tokio::test]
    async fn whoever_joined_a_week_ago_is_counted_like_all() {
        let fixture = joined_long_ago().await;
        let a = &fixture.a;
        let member = a.member.membership.as_uuid();
        for (set, lately) in [
            ("created_at = now() - interval '6 days 23 hours'", 1),
            ("created_at = now() - interval '7 days 1 hour'", 0),
            ("came_back_at = now() - interval '6 days 23 hours'", 1),
            ("came_back_at = now() - interval '7 days 1 hour'", 0),
            // Another name is no return, and neither is an end alone.
            (
                "name = 'Robin', changed_at = now(), last_ended_at = now()",
                0,
            ),
        ] {
            let sql = format!("UPDATE memberships SET {set} WHERE id = '{member}'");
            fixture.database.run(sql).await;
            let touches = weighed(&fixture, a, &methods(&[Method::Passkey])).await;
            let counted = (touches.people, touches.joined_lately, touches.then.ready);
            assert_eq!(counted, (3, lately, 3 - lately), "{set}");
        }
    }

    /// An address that they gave and did not show yet is something that they can still do, where a letter
    /// can go there.
    #[tokio::test]
    async fn an_address_that_was_not_shown_helps_only_with_mail() {
        let fixture = joined_long_ago().await;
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
            let mut all = Vec::new();
            for row in tx.what_members_have(now(), None).await.unwrap() {
                let has: [bool; 5] = row.get("has");
                all.extend(vec![
                    has;
                    usize::try_from(row.get::<i64, _>("people")).unwrap()
                ]);
            }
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

    /// Refusal R17: the question says nothing outside an organization, nor of another one's people.
    #[tokio::test]
    async fn nothing_is_said_of_whoever_belongs_elsewhere() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        // Always of this organization, whoever asks.
        let asked = async |tx: &mut sqlx::PgConnection| {
            let rows = sqlx::query(WHAT_MEMBERS_HAVE)
                .bind(a.organization.as_uuid())
                .bind(now());
            let rows = rows.fetch_all(tx).await.unwrap();
            rows.iter()
                .map(|row| row.get::<i64, _>("people"))
                .sum::<i64>()
        };
        let mut tx = store
            .begin(InOrganization::from(a.organization))
            .await
            .unwrap();
        assert_eq!(asked(tx.connection()).await, 3);
        let mut tx = store
            .begin(InOrganization::from(fixture.b.organization))
            .await
            .unwrap();
        assert_eq!(asked(tx.connection()).await, 0);
        let mut tx = store.begin(System::FindSession).await.unwrap();
        assert_eq!(asked(tx.connection()).await, 0);
        // A person sees that they belong there themselves, and what they have is theirs to see.
        let mut tx = store
            .begin(crate::scope::AsPerson::new(a.admin.person))
            .await
            .unwrap();
        assert_eq!(asked(tx.connection()).await, 1);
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

    /// People in three organizations, each with what chance gave them of all that is asked about. Some left, or
    /// came back, or joined lately, and some are known here by an address that is somebody else's.
    const BY_CHANCE: &str = "SET session_replication_role = replica;
        CREATE FUNCTION public.dice(below int) RETURNS int LANGUAGE sql VOLATILE
            RETURN floor(random() * below)::int;
        CREATE TABLE public.chance AS SELECT n, gen_random_uuid() AS id, public.dice(4) AS keys,
            public.dice(4) AS steps, public.dice(4) AS addresses FROM generate_series(1, 90) n;
        INSERT INTO people (id, name) SELECT id, 'Robin ' || n FROM public.chance;
        INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name)
            SELECT gen_random_uuid(), id, CASE public.dice(2) WHEN 0 THEN 'old.example.com'
                ELSE (SELECT passkey_domain FROM issuers) END, (n || ' ' || k)::bytea, '{}', 'laptop'
            FROM public.chance, generate_series(1, 3) k WHERE k <= keys;
        INSERT INTO passwords (person_id, hash)
            SELECT id, 'not a hash' FROM public.chance WHERE public.dice(2) = 0;
        INSERT INTO second_steps (id, person_id, kind, sealed, confirmed_at)
            SELECT gen_random_uuid(), id, 'totp', '', CASE public.dice(2) WHEN 0 THEN now() END
            FROM public.chance, generate_series(1, 2) k WHERE k <= steps;
        INSERT INTO second_steps (id, person_id, kind, code_hash, confirmed_at)
            SELECT gen_random_uuid(), id, 'recovery_code', sha256((n || ' ' || k)::bytea), now()
            FROM public.chance, generate_series(1, 3) k WHERE public.dice(2) = 0;
        INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), id, 'Robin' || n || '-' || k || '@example.com',
                CASE WHEN public.dice(3) > 0 THEN now() END
            FROM public.chance, generate_series(1, 3) k WHERE k <= addresses;
        INSERT INTO memberships (id, organization_id, person_id, name, address_said, address, created_at, came_back_at, ended_at)
            SELECT gen_random_uuid(), o.id, c.id, 'Robin', true,
                'robin' || c.n + public.dice(8) / 7 || '-' || 1 + public.dice(2) || '@Example.com',
                now() - public.dice(20) * interval '1 day',
                CASE public.dice(4) WHEN 0 THEN now() - public.dice(20) * interval '1 day' END,
                CASE public.dice(5) WHEN 0 THEN now() END
            FROM public.chance c, organizations o WHERE public.dice(3) > 0";

    /// The same answer by a superuser, whom no wall stops, so that nothing depends on when a scope is set.
    const WITHOUT_WALLS: &str = "SELECT has, count(*) FROM (SELECT ARRAY[
            m.person_id IN (SELECT person_id FROM hallkeep.passkeys
                WHERE passkey_domain = (SELECT passkey_domain FROM hallkeep.issuers)),
            m.person_id IN (SELECT person_id FROM hallkeep.passwords),
            m.person_id IN (SELECT person_id FROM hallkeep.second_steps
                WHERE kind = 'totp' AND confirmed_at IS NOT NULL),
            m.person_id IN (SELECT person_id FROM hallkeep.person_emails WHERE verified_at IS NOT NULL),
            m.person_id IN (SELECT person_id FROM hallkeep.person_emails WHERE verified_at IS NULL)
                OR m.person_id IN (SELECT o.person_id FROM hallkeep.memberships o
                    LEFT JOIN hallkeep.person_emails e
                        ON e.person_id = o.person_id AND e.address_key = o.address_key
                    WHERE o.ended_at IS NULL AND e.id IS NULL)
            ] AS has
            FROM hallkeep.memberships m
            WHERE m.organization_id = $1 AND m.ended_at IS NULL
                AND greatest(m.created_at, m.came_back_at) <= $2
        ) t GROUP BY 1 ORDER BY 1";

    /// The statement sets the scope of one person after the other while it runs, and Postgres does not promise
    /// in which order it does what. So by whatever way it comes to the answer, that is compared with the
    /// truth. The control is the same statement with `EXISTS`, which Postgres may work out once for all.
    #[tokio::test]
    async fn one_statement_says_of_all_what_is_true_of_each() {
        type Answers = Vec<(Vec<bool>, i64)>;
        const WAYS: [&str; 10] = [
            "seqscan",
            "indexscan",
            "indexonlyscan",
            "bitmapscan",
            "nestloop",
            "hashjoin",
            "mergejoin",
            "hashagg",
            "material",
            "sort",
        ];
        let rounds = std::env::var("HALLKEEP_ROUNDS").map_or(3, |rounds| rounds.parse().unwrap());
        let once_for_all =
            WHAT_MEMBERS_HAVE.replace("(SELECT count(*) > 0 FROM", "EXISTS (SELECT FROM");
        assert_ne!(once_for_all, WHAT_MEMBERS_HAVE);
        let (mut kinds, mut control_is_wrong) = (BTreeSet::new(), 0);
        for round in 0..rounds {
            let fixture = Fixture::create().await;
            let mut superuser = fixture.database.superuser().await;
            let seed = fixture.database.value("SELECT random()").await;
            let fill = format!("SELECT setseed({seed}); {BY_CHANCE}");
            fixture.database.run(fill).await;
            // What Postgres knows of the tables is right in one round and nothing in the next.
            if round % 2 == 0 {
                fixture.database.run("ANALYZE").await;
            }
            for side in [&fixture.a, &fixture.b] {
                for without in 0..=WAYS.len() {
                    let scope = InOrganization::from(side.organization);
                    let mut tx = fixture.store.begin(scope).await.unwrap();
                    let joined_by = now() - time::Duration::days(i64::try_from(without).unwrap());
                    let truth: Answers = sqlx::query_as(WITHOUT_WALLS)
                        .bind(side.organization.as_uuid())
                        .bind(joined_by)
                        .fetch_all(&mut superuser)
                        .await
                        .unwrap();
                    if let Some(way) = WAYS.get(without) {
                        let off = format!("SET LOCAL enable_{way} = off");
                        let off = sqlx::AssertSqlSafe(off);
                        tx.connection().execute(off).await.unwrap();
                    }
                    let mut say = async |statement: &str| {
                        let mut said: Answers = sqlx::query_as(sqlx::AssertSqlSafe(statement))
                            .bind(side.organization.as_uuid())
                            .bind(joined_by)
                            .fetch_all(tx.connection())
                            .await
                            .unwrap();
                        // Each finds the scope that the store asks from.
                        tx.come_back().await.unwrap();
                        said.sort_unstable();
                        said
                    };
                    let said = say(WHAT_MEMBERS_HAVE).await;
                    let without = WAYS.get(without);
                    assert_eq!(said, truth, "seed {seed}, without {without:?}");
                    control_is_wrong += u32::from(say(&once_for_all).await != truth);
                    kinds.extend(said.into_iter().map(|(has, _)| has));
                }
            }
        }
        // Of the 32 there can be, all but a few that are rare.
        assert!(kinds.len() > 20, "{kinds:?}");
        assert!(control_is_wrong > 0, "this comparison notices nothing");
    }

    /// Counts the statements that Postgres says it has done, also those within a function.
    #[derive(Clone, Default)]
    struct Statements(Arc<AtomicUsize>);

    impl tracing::Subscriber for Statements {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            metadata.target() == "sqlx::postgres::notice"
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::Id {
            tracing::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::Id, _: &tracing::Id) {}
        fn event(&self, _: &tracing::Event<'_>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        fn enter(&self, _: &tracing::Id) {}
        fn exit(&self, _: &tracing::Id) {}
    }

    /// With four times the people it does not one statement more, and reads for each of them no more than
    /// what is theirs. What grows with each is what stopped it in a large organization.
    #[tokio::test]
    async fn more_people_take_no_more_statements() {
        let mut fixture = joined_long_ago().await;
        let tell = "DO $$ DECLARE s text; BEGIN
            FOREACH s IN ARRAY ARRAY['session_preload_libraries = auto_explain',
                'auto_explain.log_min_duration = 0', 'auto_explain.log_nested_statements = on',
                'auto_explain.log_level = notice'] LOOP
                EXECUTE format('ALTER DATABASE %I SET ', current_database()) || s;
            END LOOP; END $$";
        fixture.database.run(tell).await;
        let change = RulesChange {
            second_step: Some(true),
            ..RulesChange::default()
        };
        let mut found = Vec::new();
        for more in [200, 600] {
            let fill = format!(
                "CREATE TEMP TABLE new AS SELECT gen_random_uuid() AS id, gen_random_uuid()::text AS name
                    FROM generate_series(1, {more});
                INSERT INTO people (id, name) SELECT id, name FROM new;
                INSERT INTO person_emails (id, person_id, address, verified_at)
                    SELECT gen_random_uuid(), id, name || '@example.com', now() FROM new;
                INSERT INTO memberships (id, organization_id, person_id, name, address_said, address, created_at)
                    SELECT gen_random_uuid(), '{}', id, name, true, name || '@example.com',
                        now() - interval '30 days' FROM new;
                INSERT INTO passwords (person_id, hash) SELECT id, 'not a hash' FROM new;
                INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name)
                    SELECT gen_random_uuid(), id, 'login.example.com', name::bytea, '{{}}', 'laptop' FROM new",
                fixture.a.organization
            );
            fixture.database.run(fill).await;
            // It also opens the store anew, whose connections then tell of what they do.
            let read = fixture.all_read().await;
            let people = weighed(&fixture, &fixture.a, &change).await.people;
            let read = fixture.all_read().await - read;
            let statements = Statements::default();
            let _counts = tracing::subscriber::set_default(statements.clone());
            // Whether anybody listens is remembered for the whole program, and another test may have it
            // remembered just now that nobody does.
            until("a statement is told of", async || {
                tracing::callsite::rebuild_interest_cache();
                weighed(&fixture, &fixture.a, &change).await;
                statements.0.swap(0, Ordering::Relaxed) > 0
            })
            .await;
            weighed(&fixture, &fixture.a, &change).await;
            found.push((people, statements.0.load(Ordering::Relaxed), read));
        }
        let ((few, before, read), (many, after, read_more)) = (found[0], found[1]);
        assert_eq!((few, many), (203, 803));
        assert_eq!(after, before);
        let each = (read_more - read) / 600;
        assert!(each <= 25, "{each} for each person");
    }

    /// With 5,000 people, whom Postgres does not know of yet. It believes the tables are empty, as they
    /// were when it last counted.
    #[tokio::test]
    async fn five_thousand_people_are_weighed_soon() {
        let fixture = Fixture::create().await;
        let off = "UPDATE outside_logins SET disabled_at = now()";
        fixture.database.run(off).await;
        let a = &fixture.a;
        let change = RulesChange {
            second_step: Some(true),
            ..RulesChange::default()
        };
        fixture.database.run("ANALYZE").await;
        // From the sixth time on a connection keeps the way it goes about it, which is made for a few people
        // and would read all of a table for each. There is more than one connection.
        for _ in 0..40 {
            weighed(&fixture, a, &change).await;
        }
        // No temporary table, since the schema that comes with the first one makes Postgres forget it.
        let fill = format!(
            "CREATE TABLE public.new AS SELECT gen_random_uuid() AS id, gen_random_uuid() AS session, n
                FROM generate_series(1, 5000) n;
            INSERT INTO people (id, name) SELECT id, 'Robin ' || n FROM public.new;
            INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT gen_random_uuid(), id, 'robin' || n || '@example.com', now() FROM public.new;
            INSERT INTO memberships (id, organization_id, person_id, name, address_said, address, created_at)
                SELECT gen_random_uuid(), '{}', id, 'Robin ' || n, true, 'robin' || n || '@example.com',
                    now() - interval '30 days' FROM public.new;
            INSERT INTO passwords (person_id, hash) SELECT id, 'not a hash' FROM public.new;
            INSERT INTO second_steps (id, person_id, kind, code_hash)
                SELECT gen_random_uuid(), id, 'recovery_code', pg_catalog.sha256(id::text::bytea)
                FROM public.new, generate_series(1, 10);
            INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name)
                SELECT gen_random_uuid(), id, 'login.example.com', id::text::bytea, '{{}}', 'laptop'
                FROM public.new WHERE n % 2 = 0",
            a.organization
        );
        fixture.database.run(fill).await;
        let rules = "UPDATE organizations SET rules = '{\"second_step\": false}'";
        fixture.database.run(rules).await;
        let begun = Instant::now();
        let touches = weighed(&fixture, a, &change).await;
        let took = begun.elapsed();
        assert_eq!((touches.people, touches.joined_lately), (5003, 3));
        assert_eq!(touches.worse.second_step, 2500);
        // Far more than it takes, and far less than reading a table for each of them.
        assert!(took < Duration::from_secs(20), "{took:?}");
    }
}
