//! Turning an organization's outside login off, and what it let in (ticket 44, part 2b, refusals R51 and R60). Nothing
//! here turns one on.
//!
//! Off comes first: the server on the other side may be somebody else's by now. So nothing is counted before it, and
//! what the login let in is read after it as well as before.

use hallkeep_core::{
    Acting, AgentId, Event, JOINED_LATELY, MOST_SHOWN, MembershipId, Method, Named, NotAllowed,
    OutsideLetIn, OutsideLoginFailure, OutsideLoginId, OutsideLoginSettings, Permission, PersonId,
    Ref, Rules, RulesChange, Through, Weighing, WhoCameBy,
};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::Called;
use crate::error::Result;
use crate::outside_settings::named;
use crate::scope::{InOrganization, Tx};
use crate::tokens::Ended;

/// Who has connected an account to come in by a login, each asked in their own scope as in [`crate::touches`]: an
/// account elsewhere is theirs, and the organization's by the login alone.
const CONNECTED: &str = "WITH connected AS MATERIALIZED (
        SELECT m.id, coalesce(m.name::text, '') AS name, m.address_said AS said,
            greatest(m.created_at, m.came_back_at) > $3 AS lately,
            CASE WHEN set_config('hallkeep.person', m.person_id::text, true) <> '' THEN (
                SELECT max(o.connected_at) FROM outside_people o WHERE o.person_id = m.person_id
                    AND o.organization_id = $1 AND o.login_id = $2) END AS since
        FROM memberships m WHERE m.organization_id = $1 AND m.ended_at IS NULL)
    SELECT id, name, since, count(*) OVER () AS people,
        count(*) FILTER (WHERE lately) OVER () AS lately,
        count(*) FILTER (WHERE NOT lately AND NOT said) OVER () AS not_said
    FROM connected WHERE since IS NOT NULL ORDER BY since DESC, id LIMIT $4";

impl Store {
    pub(crate) async fn turn_off(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        end: &[AgentId],
        now: OffsetDateTime,
    ) -> Result<OutsideLoginSettings> {
        let permission = Permission::ChangeOrganization;
        self.take_away(by, permission, |mut tx, own| async move {
            if !end.is_empty() && !own.role().may(Permission::ManageAgents) {
                return Err(NotAllowed::Permission.into());
            }
            let is = tx.outside_login(login).await?;
            if is.on {
                tx.turn_off(by, is, now).await?;
            }
            for agent in end {
                tx.end_agent(&own, by, &Ref::Id(*agent), now).await?;
            }
            let is = tx.outside_login(login).await?;
            // What it proved is held against its edition, which the database takes away with this.
            Ok((tx, is, Ended::by_the_database()))
        })
        .await
    }

    pub(crate) async fn let_in(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        now: OffsetDateTime,
    ) -> Result<WhoCameBy> {
        if !by.may(Permission::ChangeOrganization) {
            return Err(NotAllowed::Permission.into());
        }
        self.read_one_moment(by, |mut tx| async move {
            tx.outside_login(login).await?;
            let came = tx.who_came_by(login, now).await?;
            Ok((tx, came))
        })
        .await
    }
}

impl Tx<InOrganization> {
    async fn turn_off(
        &mut self,
        by: &Acting,
        is: OutsideLoginSettings,
        now: OffsetDateTime,
    ) -> Result<()> {
        let (was, change) = self.rules_without(is.id).await?;
        let change = change.map(|change| was.changed(&change)).transpose()?;
        let then = change.as_ref().map_or(&was, |(rules, _)| rules);
        self.leaves_an_owner(by, is.id, &was, then, now).await?;
        // Whoever turns it off themselves does not wait for a count. Whoever says yes to an agent reads one.
        let let_in = if self.is_asked_by_agent() {
            Some(self.who_came_by(is.id, now).await?.counts)
        } else {
            None
        };
        sqlx::query(
            "UPDATE outside_logins SET disabled_at = $3, version = version + 1
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(is.id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await?;
        let event = Event::OutsideLoginTurnedOff {
            login: named(&is),
            set_up: (&OutsideLoginSettings { on: false, ..is }).into(),
            let_in,
        };
        self.record(by.actor(), &event).await?;
        if let Some((rules, changes)) = change {
            self.save_rules(&rules).await?;
            self.record(by.actor(), &Event::SignInRulesChanged { changes })
                .await?;
        }
        Ok(())
    }

    /// The rules as they are, and what becomes of them once this login is off: when none is left that is on, they
    /// take none.
    async fn rules_without(
        &mut self,
        login: OutsideLoginId,
    ) -> Result<(Rules, Option<RulesChange>)> {
        let rules = self.rules(None).await?.rules;
        let another: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM outside_logins
                WHERE organization_id = $1 AND id <> $2 AND disabled_at IS NULL)",
        )
        .bind(self.organization())
        .bind(login.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let change = (!another).then(|| rules.without_outside()).flatten();
        Ok((rules, change))
    }

    /// Refuses to take the last way in from the owners. Where none of them comes by this login, none loses one.
    async fn leaves_an_owner(
        &mut self,
        by: &Acting,
        login: OutsideLoginId,
        was: &Rules,
        then: &Rules,
        now: OffsetDateTime,
    ) -> Result<()> {
        let takes = |rules: &Rules| rules.methods.contains(&Method::OutsideLogin);
        if !takes(was) {
            return Ok(());
        }
        let mut loses = false;
        for owner in self.owners(None).await? {
            let logins = self.comes_by(owner).await?;
            if takes(then) && logins.iter().any(|one| *one != login.as_uuid()) {
                return Ok(());
            }
            loses |= logins.contains(&login.as_uuid());
        }
        let maker = match by.through() {
            Through::Session { person, .. } => Some(person),
            _ => None,
        };
        if !loses || self.an_owner_gets_in(maker, then, now).await? {
            return Ok(());
        }
        Err(OutsideLoginFailure::NoOwnerLeft.into())
    }

    /// The logins of this organization that are on, and by which this person comes in.
    async fn comes_by(&mut self, person: PersonId) -> Result<Vec<Uuid>> {
        let logins = sqlx::query_scalar(
            "SELECT o.login_id FROM outside_people o JOIN outside_editions e
                ON e.organization_id = o.organization_id AND e.login_id = o.login_id
            WHERE o.person_id = $1 AND o.organization_id = $2",
        )
        .bind(person.as_uuid())
        .bind(self.organization());
        self.visit(person).await?;
        let found = logins.fetch_all(self.connection()).await;
        let returned = self.come_back().await;
        // What failed first says why.
        let found = found?;
        returned?;
        Ok(found)
    }

    pub(crate) async fn who_came_by(
        &mut self,
        login: OutsideLoginId,
        now: OffsetDateTime,
    ) -> Result<WhoCameBy> {
        // It asks about each person here, as weighing the rules does.
        sqlx::query("SET LOCAL statement_timeout = '5s'")
            .execute(self.connection())
            .await?;
        let joined_by = now - JOINED_LATELY;
        let connected = sqlx::query(CONNECTED)
            .bind(self.organization())
            .bind(login.as_uuid())
            .bind(joined_by)
            .bind(i64::from(MOST_SHOWN))
            .fetch_all(self.connection())
            .await;
        let returned = self.come_back().await;
        let connected = connected?;
        returned?;
        let mut counts = OutsideLetIn::default();
        let mut people = Vec::new();
        for row in &connected {
            let count = |name| row.try_get(name).map(i64::unsigned_abs);
            counts.people = count("people")?;
            counts.joined_lately = count("lately")?;
            counts.address_not_said = count("not_said")?;
            let (id, Called(name)) = (row.try_get("id")?, row.try_get("name")?);
            let id = MembershipId::from_uuid(id);
            people.push((Named { id, name }, row.try_get("since")?));
        }
        if counts.people > 0 {
            let (was, change) = self.rules_without(login).await?;
            let then = match change {
                Some(change) => was.changed(&change)?.0,
                None => was,
            };
            let mut weighing = Weighing::new(&then, &then, 0, 0);
            let another = then.methods.contains(&Method::OutsideLogin);
            self.weigh_who_came_by(&mut weighing, joined_by, login, another)
                .await?;
            let then = weighing.touches().then;
            counts.sets_up = then.second_step + then.another_way;
            counts.no_way = then.no_way;
        }
        let ids: Vec<(Uuid, i64)> = sqlx::query_as(
            "SELECT a.id, count(*) OVER () FROM agents a
            WHERE a.organization_id = $1 AND a.ended_at IS NULL AND EXISTS (SELECT FROM keys k
                WHERE k.organization_id = $1 AND k.agent_id = a.id AND $2 = ANY (k.outside_logins))
            ORDER BY a.id DESC LIMIT $3",
        )
        .bind(self.organization())
        .bind(login.as_uuid())
        .bind(i64::from(MOST_SHOWN))
        .fetch_all(self.connection())
        .await?;
        let mut agents = Vec::new();
        for (id, all) in ids {
            counts.agents = all.unsigned_abs();
            let agent = Ref::Id(AgentId::from_uuid(id));
            agents.push(self.agent_with_keys(&agent, now).await?);
        }
        Ok(WhoCameBy {
            counts,
            people,
            agents,
        })
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        Approvals, Failure, OnlyIf, OutsideLogin, OutsideLoginChange, OutsideLoginNoted,
        OutsideLogins, Risk, Role, SealedOutsideSecret, Yes,
    };

    use super::*;
    use crate::approvals::{to_ask, waits};
    use crate::error::Error;
    use crate::manage::tests::{agent, inside};
    use crate::testing::{Fixture, Member, Side};

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn failed<T>(why: OutsideLoginFailure) -> Result<T> {
        Err(Failure::OutsideLogin(why).into())
    }

    fn secret() -> OutsideLoginChange {
        OutsideLoginChange {
            secret: Some(SealedOutsideSecret(b"new".to_vec())),
            ..OutsideLoginChange::default()
        }
    }

    /// The rules take a passkey and an outside login, and everybody has been here for long.
    async fn begin() -> Fixture {
        let fixture = Fixture::create().await;
        rules(&fixture, r#"["outside_login", "passkey"]"#).await;
        let long_ago = "DELETE FROM outside_people;
            UPDATE memberships SET created_at = now() - interval '30 days'";
        fixture.database.run(long_ago).await;
        fixture
    }

    async fn rules(fixture: &Fixture, methods: &str) {
        let rules = format!("UPDATE organizations SET rules = '{{\"methods\": {methods}}}'");
        fixture.database.run(rules).await;
    }

    async fn connect(fixture: &Fixture, side: &Side, member: &Member, login: OutsideLogin) {
        let sql = format!(
            "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
                VALUES (gen_random_uuid(), '{}', '{}', '{}', 'https://accounts.google.com',
                    gen_random_uuid()::text, clock_timestamp())",
            side.organization, member.person.as_uuid(), login.id
        );
        fixture.database.run(sql).await;
    }

    async fn make_owner(fixture: &Fixture, side: &Side, member: &Member) {
        let sql = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{}', '{}')",
            side.organization, member.membership, side.roles.owner
        );
        fixture.database.run(sql).await;
    }

    async fn take_means(fixture: &Fixture, member: &Member) {
        let sql = format!(
            "DELETE FROM passkeys WHERE person_id = '{0}'; DELETE FROM passwords WHERE person_id = '{0}'",
            member.person.as_uuid()
        );
        fixture.database.run(sql).await;
    }

    /// What is on, what the rules take, and what the log has of both.
    async fn state(fixture: &Fixture, side: &Side) -> String {
        let sql = format!(
            "SELECT concat(
                (SELECT count(*) FROM outside_editions WHERE organization_id = o.id), ' on, ',
                rules->'methods', ' ', rules->'second_step', ',',
                (SELECT string_agg(' ' || kind, '' ORDER BY id) FROM audit_log
                    WHERE organization_id = o.id AND kind IN ('outside_login_turned_off', 'sign_in_rules_changed')))
            FROM organizations o WHERE id = '{}'",
            side.organization
        );
        fixture.database.value(sql).await
    }

    /// Refusal R51: off is off at once, by an admin alone. The rules take an outside login for as long as one is on.
    #[tokio::test]
    async fn off_is_an_admins_word_and_the_last_one_leaves_the_rules() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        assert_eq!(by.role(), Role::Admin);
        let other = fixture.database.outside_login(a.organization).await;
        let off = async |login: OutsideLogin| {
            let is = store
                .turn_off_outside_login(&by, login.id, &[], now())
                .await;
            assert!(!is.unwrap().on);
            state(&fixture, a).await
        };
        let one = r#"1 on, ["outside_login", "passkey"] , outside_login_turned_off"#;
        assert_eq!(off(a.outside).await, one);
        assert_eq!(
            off(a.outside).await,
            one,
            "what is off stays off without a word"
        );
        assert_eq!(
            off(other).await,
            r#"0 on, ["passkey"] true, outside_login_turned_off outside_login_turned_off sign_in_rules_changed"#
        );
        // Nobody else's.
        let not_there = store.turn_off_outside_login(&by, fixture.b.outside.id, &[], now());
        assert_eq!(not_there.await, failed(OutsideLoginFailure::NotThere));

        // Where they took nothing else, what is usual comes in its place, with its second step.
        let b = &fixture.b;
        rules(&fixture, r#"["outside_login"], "second_step": false"#).await;
        let by = Acting::operator(b.organization);
        let is = store
            .turn_off_outside_login(&by, b.outside.id, &[], now())
            .await;
        assert!(!is.unwrap().on);
        assert_eq!(
            state(&fixture, b).await,
            r#"0 on, ["passkey", "password"] true, outside_login_turned_off sign_in_rules_changed"#
        );
    }

    /// Refusal R19: not where the last owner who could come in came by it. Whoever is no owner holds nothing up, and
    /// neither does an owner who did not come by it.
    #[tokio::test]
    async fn it_stays_on_where_no_owner_could_come_in_without_it() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (owner, database) = (&a.shared, &fixture.database);
        make_owner(&fixture, a, owner).await;
        take_means(&fixture, owner).await;
        take_means(&fixture, &a.member).await;
        connect(&fixture, a, &a.member, a.outside).await;
        let on = format!(
            "UPDATE outside_logins SET disabled_at = NULL WHERE id = '{}'",
            a.outside.id
        );
        let by = inside(store, a, &a.admin).await;
        let off = async || {
            rules(&fixture, r#"["outside_login", "passkey"]"#).await;
            database.run(on.clone()).await;
            let is = store
                .turn_off_outside_login(&by, a.outside.id, &[], now())
                .await;
            is.map(|is| is.on)
        };
        assert_eq!(off().await, Ok(false), "an owner who is shut out already");
        connect(&fixture, a, owner, a.outside).await;
        let before = state(&fixture, a).await;
        assert_eq!(off().await, failed(OutsideLoginFailure::NoOwnerLeft));
        assert!(state(&fixture, a).await.starts_with("1 on"), "{before}");
        // By another one that is on.
        let other = database.outside_login(a.organization).await;
        assert_eq!(off().await, failed(OutsideLoginFailure::NoOwnerLeft));
        connect(&fixture, a, owner, other).await;
        assert_eq!(off().await, Ok(false));
        // By a passkey, as the operator's link makes one.
        database
            .run(format!(
                "DELETE FROM outside_logins WHERE id = '{}'",
                other.id
            ))
            .await;
        assert_eq!(off().await, failed(OutsideLoginFailure::NoOwnerLeft));
        let passkey = format!(
            "INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name)
                VALUES (gen_random_uuid(), '{}', 'login.example.com', 'another', '{{}}', 'phone')",
            owner.person.as_uuid()
        );
        database.run(passkey).await;
        assert_eq!(off().await, Ok(false));
    }

    /// Who came by it is known before it is off and after. What else they have is counted, and not even that of
    /// whoever is new or has not said that their address is theirs (ticket 24, refusal R43).
    #[tokio::test]
    async fn who_came_by_it_is_told_before_and_after() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let read = async || {
            let came = store.who_came_by(&by, a.outside.id, now()).await.unwrap();
            let named = came
                .people
                .iter()
                .map(|(who, _)| who.id)
                .collect::<Vec<_>>();
            (came.counts, named)
        };
        assert_eq!(read().await, (OutsideLetIn::default(), vec![]));
        connect(&fixture, a, &a.shared, a.outside).await;
        connect(&fixture, a, &a.member, a.outside).await;
        // Somebody who has left, and the same person elsewhere, are not of here.
        connect(&fixture, a, &a.ended, a.outside).await;
        connect(&fixture, &fixture.b, &fixture.b.shared, fixture.b.outside).await;
        take_means(&fixture, &a.member).await;
        let both = vec![a.member.membership, a.shared.membership];
        let counts = OutsideLetIn {
            people: 2,
            no_way: 1,
            ..OutsideLetIn::default()
        };
        assert_eq!(read().await, (counts, both.clone()));
        store
            .turn_off_outside_login(&by, a.outside.id, &[], now())
            .await
            .unwrap();
        assert_eq!(read().await, (counts, both.clone()));
        for (change, joined_lately, address_not_said) in
            [("address_said = false", 0, 1), ("created_at = now()", 1, 0)]
        {
            let member = a.member.membership;
            let sql = format!("UPDATE memberships SET {change} WHERE id = '{member}'");
            fixture.database.run(sql).await;
            let counts = OutsideLetIn {
                people: 2,
                joined_lately,
                address_not_said,
                ..OutsideLetIn::default()
            };
            assert_eq!(read().await, (counts, both.clone()), "{change}");
        }
        let in_b = inside(store, &fixture.b, &fixture.b.admin).await;
        let not_there = store.who_came_by(&in_b, a.outside.id, now()).await;
        assert_eq!(not_there, failed(OutsideLoginFailure::NotThere));
        let member = inside(store, a, &a.shared).await;
        let not_allowed = Err(NotAllowed::Permission.into());
        assert_eq!(
            store.who_came_by(&member, a.outside.id, now()).await,
            not_allowed
        );
        let off = store.turn_off_outside_login(&member, a.outside.id, &[], now());
        assert_eq!(off.await, Err(NotAllowed::Permission.into()));
    }

    /// An agent goes on when the login goes by which its maker had come. It is told of by any key that it ever had,
    /// and ends in the same step or later. Whom to end holds nothing up.
    #[tokio::test]
    async fn the_agents_that_it_let_in_end_with_it_or_after() {
        let fixture = begin().await;
        let (store, a, database) = (&fixture.store, &fixture.a, &fixture.database);
        let by = inside(store, a, &a.admin).await;
        for (number, name) in [(5, "first"), (6, "second"), (7, "third"), (8, "beside")] {
            let _ = agent(store, a, name, [number; 32]).await;
        }
        let id = async |name: &str| {
            let id = format!("SELECT id FROM agents WHERE name = '{name}'");
            AgentId::from_uuid(database.value(id).await.parse().unwrap())
        };
        let (first, second, third) = (id("first").await, id("second").await, id("third").await);
        let come = format!(
            "SET session_replication_role = replica;
            UPDATE keys SET outside_logins = ARRAY['{}'::uuid] WHERE agent_id IN ('{first}', '{second}', '{third}');
            UPDATE keys SET ended_at = now() WHERE agent_id = '{second}';
            UPDATE agents SET role_id = '{}' WHERE id = '{third}'; RESET session_replication_role",
            a.outside.id, a.roles.owner
        );
        database.run(come).await;
        let read = async || {
            let came = store.who_came_by(&by, a.outside.id, now()).await.unwrap();
            assert_eq!(came.counts.agents, came.agents.len() as u64);
            let of = |agent: &hallkeep_core::Agent| (agent.agent.id, agent.keys.len());
            came.agents.iter().map(of).collect::<Vec<_>>()
        };
        assert_eq!(read().await, [(third, 1), (second, 0), (first, 1)]);
        // One that reaches further than whoever turns it off: then nothing is done, and it goes off without that.
        let off = async |end: &[AgentId]| {
            let is = store
                .turn_off_outside_login(&by, a.outside.id, end, now())
                .await;
            is.map(|is| is.on)
        };
        assert_eq!(
            off(&[first, third]).await,
            Err(NotAllowed::AboveOwnRole.into())
        );
        assert!(state(&fixture, a).await.starts_with("1 on"));
        assert_eq!(read().await.len(), 3);
        assert_eq!(off(&[first]).await, Ok(false));
        assert_eq!(read().await, [(third, 1), (second, 0)]);
        assert_eq!(off(&[second]).await, Ok(false));
        assert_eq!(read().await, [(third, 1)]);
    }

    /// Refusal R26: an agent's word turns none off, also where agents need no yes. Whoever says yes reads the counts,
    /// and the yes stands when somebody else has come by it since.
    #[tokio::test]
    async fn an_agent_waits_for_a_person_who_reads_what_it_let_in() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let alone = "UPDATE organizations SET agents_need_approval = false";
        fixture.database.run(alone).await;
        connect(&fixture, a, &a.shared, a.outside).await;
        let with_key = agent(store, a, "watcher", [5; 32]).await.0;
        let login = a.outside.id;
        let asked = waits(
            store
                .turn_off_outside_login(&with_key, login, &[], now())
                .await,
        );
        assert!(state(&fixture, a).await.starts_with("1 on"));
        assert_eq!(asked.needs, Role::Admin);
        assert_eq!(asked.risks.first(), Some(&Risk::ChangesSignInRules));
        let counts = OutsideLetIn {
            people: 1,
            ..OutsideLetIn::default()
        };
        let told = asked.events.iter().find_map(|event| match event {
            Event::OutsideLoginTurnedOff { let_in, .. } => *let_in,
            _ => None,
        });
        assert_eq!(told, Some(counts));
        let approval = store.ask(&with_key, &to_ask(asked.clone()), now()).await;
        connect(&fixture, a, &a.member, a.outside).await;
        let yes = Yes {
            approval: approval.unwrap().id,
            by: inside(store, a, &a.admin).await,
            seen: asked.seen,
        };
        let off = store.with_yes(yes);
        let off = off
            .turn_off_outside_login(&with_key, login, &[], now())
            .await;
        assert!(!off.unwrap().on);
    }

    /// While it is on, a new secret is an owner's word, whoever asks for it, and signs nobody out. Whatever says who is
    /// believed waits until it is off, and it is not removed with what tells whom it let in.
    #[tokio::test]
    async fn of_one_that_is_on_little_changes() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let login = a.outside.id;
        let (admin, with_key) = (
            inside(store, a, &a.admin).await,
            agent(store, a, "rotator", [5; 32]).await.0,
        );
        let edition = format!("SELECT edition FROM outside_editions WHERE login_id = '{login}'");
        let before = fixture.database.value(edition.clone()).await;
        let changed = store
            .change_outside_login(&admin, login, None, &secret())
            .await;
        assert_eq!(changed, failed(OutsideLoginFailure::SecretByOwner));
        let asked = waits(
            store
                .change_outside_login(&with_key, login, None, &secret())
                .await,
        );
        assert_eq!(
            (asked.needs, asked.risks.first()),
            (Role::Owner, Some(&Risk::StopsSignIn))
        );
        let title = OutsideLoginChange {
            title: Some("Work".to_owned()),
            ..OutsideLoginChange::default()
        };
        let named = store
            .change_outside_login(&with_key, login, None, &title)
            .await;
        assert!(named.unwrap().on);
        make_owner(&fixture, a, &a.shared).await;
        let owner = inside(store, a, &a.shared).await;
        let changed = store
            .change_outside_login(&owner, login, None, &secret())
            .await;
        assert!(changed.unwrap().has_secret);
        assert_eq!(fixture.database.value(edition).await, before);

        let narrowed = OutsideLoginChange {
            only: Some(Some(OnlyIf {
                claim: "hd".to_owned(),
                is: "northwind.example".to_owned(),
            })),
            ..OutsideLoginChange::default()
        };
        let is_on = failed(OutsideLoginFailure::IsOn);
        let changed = store
            .change_outside_login(&owner, login, None, &narrowed)
            .await;
        assert_eq!(changed.map(|_| ()), is_on);
        let remove = async || store.remove_outside_login(&owner, login, None).await;
        assert_eq!(remove().await, failed(OutsideLoginFailure::IsOn));
        connect(&fixture, a, &a.member, a.outside).await;
        let off = store
            .turn_off_outside_login(&owner, login, &[], now())
            .await;
        assert!(!OutsideLoginNoted::from(&off.unwrap()).on);
        assert_eq!(remove().await, failed(OutsideLoginFailure::WasUsed));
        fixture.database.run("DELETE FROM outside_people").await;
        assert_eq!(remove().await, Ok::<_, Error>(()));
    }
}
