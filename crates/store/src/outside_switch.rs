//! Turning an organization's outside login off and on, and what it let in (ticket 44, part 2b, refusals R51 and R60).
//!
//! Off comes first: the server on the other side may be somebody else's by now. So nothing is counted before it, and
//! what the login let in is read after it as well as before.

use hallkeep_core::{
    Acting, Actor, AgentId, Change, Event, JOINED_LATELY, LastTry, MOST_SHOWN, Maker, MembershipId,
    Method, Named, NotAllowed, OrganizationFailure, OutsideBefore, OutsideLetIn,
    OutsideLoginFailure, OutsideLoginId, OutsideLoginSettings, Permission, PersonId, Ref, Role,
    Rules, RulesChange, TheirSaml, Through, TurnOnOutside, Weighing, WhoCameBy,
};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::Called;
use crate::error::Result;
use crate::leave_dates::set_by;
use crate::organization::expected;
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

/// Who last set a login up, and who tried it since. Both kinds of entry are few, so all of them are looked through.
const BY_WHOM: &str = "SELECT DISTINCT ON (tried) kind = 'outside_login_tried' AS tried,
        CASE actor WHEN 'person' THEN actor_id END AS member,
        CASE actor WHEN 'agent' THEN actor_id END AS agent, actor_name::text AS name
    FROM audit_log WHERE organization_id = $1 AND details->'login'->>'id' = $2::text
        AND (kind IN ('outside_login_added', 'outside_login_tried') OR kind = 'outside_login_changed' AND EXISTS (
            SELECT FROM jsonb_array_elements(details->'changes') c WHERE c->>'field' <> 'title'))
    ORDER BY tried, at DESC, id DESC";

impl Store {
    pub(crate) async fn turn_on(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        read: &TurnOnOutside,
    ) -> Result<OutsideLoginSettings> {
        let permission = Permission::ChangeOrganization;
        // The rules change with it, and that goes past those who wait.
        self.take_away(by, permission, |mut tx, own| async move {
            let is = tx.outside_login(login).await?;
            tx.takes_an_owner(by, own.role())?;
            expected(Some(read.version), is.version)?;
            if !is.on {
                tx.turn_on(by, is, read).await?;
            }
            let is = tx.outside_login(login).await?;
            Ok((tx, is, Ended::no_access()))
        })
        .await
    }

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
            Ok((tx, is, Ended::by_the_database()))
        })
        .await
    }

    pub(crate) async fn who_set_up(
        &self,
        by: &Acting,
        login: OutsideLoginId,
    ) -> Result<(Option<Maker>, Option<Maker>)> {
        if !by.may(Permission::ReadAuditLog) {
            return Err(NotAllowed::Permission.into());
        }
        self.read_one_moment(by, |mut tx| async move {
            tx.outside_login(login).await?;
            let who = tx.by_whom(login).await?;
            Ok((tx, who))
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
    /// Whoever runs the other server can come in as an owner, so it takes one, signed in. An agent waits for one:
    /// see [`Event::always_waits`].
    pub(crate) fn takes_an_owner(&self, by: &Acting, role: Role) -> Result<()> {
        let is_there = matches!(by.through(), Through::Session { .. }) && role == Role::Owner;
        if is_there || self.is_of_an_agent() {
            Ok(())
        } else {
            Err(OutsideLoginFailure::ByOwner.into())
        }
    }

    /// Whether an owner of now made the last try: the one who turns it on, or any where an agent asks and an owner says
    /// yes. An admin who put a false certificate there would try it with that one.
    async fn is_tried_by_an_owner(&mut self, by: &Acting, last: Option<&LastTry>) -> Result<bool> {
        let Some(tried_by) = last.and_then(|last| last.by.as_ref()) else {
            return Ok(false);
        };
        if !self.is_of_an_agent() {
            return Ok(by.actor() == Actor::Person(tried_by.id));
        }
        self.is_owner(tried_by.id).await
    }

    async fn turn_on(
        &mut self,
        by: &Acting,
        is: OutsideLoginSettings,
        read: &TurnOnOutside,
    ) -> Result<()> {
        if let Some(why) = is.keeps_off() {
            return Err(why.into());
        }
        if let Some(server) = is.kind.saml() {
            let last = server.history.last_try.as_ref();
            if !self.is_tried_by_an_owner(by, last).await? {
                return Err(OutsideLoginFailure::TriedByAnother.into());
            }
            if !server.not_kept(&read.kept).is_empty() {
                return Err(OutsideLoginFailure::NotKept.into());
            }
            if server.names_are_addresses() && !read.names_are_addresses {
                return Err(OutsideLoginFailure::NamesAreAddresses.into());
            }
        }
        let server = is.kind.saml();
        let kept = server.map_or_else(Vec::new, TheirSaml::kept_by_word);
        let names_are_addresses = server.is_some_and(TheirSaml::names_are_addresses);
        let was = self.rules(None).await?.rules;
        // Rules that cannot be read are refused by this as well.
        let (then, changes) = was.changed(&was.with_outside().unwrap_or_default())?;
        if then.second_step {
            return Err(OutsideLoginFailure::SecondStep.into());
        }
        sqlx::query(
            "UPDATE outside_logins SET disabled_at = NULL, version = version + 1
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(is.id.as_uuid())
        .execute(self.connection())
        .await?;
        let before = match is.tried_at {
            Some(tried_at) if self.is_of_an_agent() => {
                let mut before = self.before(is.id, tried_at, &then).await?;
                if let Some(server) = is.kind.saml() {
                    before.believes = server.believes(&read.authorities);
                    // The log lets go of it one day, and the login does not.
                    let last = server.history.last_try.as_ref();
                    let tried_by = last.and_then(|last| last.by.clone());
                    before.tried_by = tried_by.map(Maker::Person);
                }
                Some(Box::new(before))
            }
            _ => None,
        };
        let event = Event::OutsideLoginTurnedOn {
            login: named(&is),
            set_up: (&OutsideLoginSettings { on: true, ..is }).into(),
            kept,
            names_are_addresses,
            before,
        };
        self.record(by.actor(), &event).await?;
        if !changes.is_empty() {
            self.save_rules(&then).await?;
            self.record(by.actor(), &Event::SignInRulesChanged { changes })
                .await?;
        }
        Ok(())
    }

    /// Who set it up and who tried it, in this order.
    async fn by_whom(&mut self, login: OutsideLoginId) -> Result<(Option<Maker>, Option<Maker>)> {
        let by_whom = sqlx::query(BY_WHOM)
            .bind(self.organization())
            .bind(login.as_uuid())
            .fetch_all(self.connection())
            .await?;
        let (mut set_up_by, mut tried_by) = (None, None);
        for row in by_whom {
            let name: Option<Called> = row.try_get("name")?;
            let name = name.map(|Called(name)| name);
            let by = set_by(row.try_get("member")?, row.try_get("agent")?, name);
            if row.try_get("tried")? {
                tried_by = Some(by);
            } else {
                set_up_by = Some(by);
            }
        }
        Ok((set_up_by, tried_by))
    }

    /// What whoever says yes reads beside what it is. The owners who are connected already are counted and not named:
    /// what else somebody has to sign in with is theirs (ticket 24).
    async fn before(
        &mut self,
        login: OutsideLoginId,
        tried_at: OffsetDateTime,
        then: &Rules,
    ) -> Result<OutsideBefore> {
        let (set_up_by, tried_by) = self.by_whom(login).await?;
        let mut owners = OutsideLetIn::default();
        for (owner, since) in self.owners_since(None).await? {
            let logins = self.comes_by(owner).await?;
            if !logins.contains(&login.as_uuid()) {
                continue;
            }
            owners.people += 1;
            if since > OffsetDateTime::now_utc() - JOINED_LATELY {
                owners.joined_lately += 1;
            } else if !self.has_said_address(owner).await? {
                owners.address_not_said += 1;
            } else if logins.len() == 1 && !self.has_means(owner, then).await? {
                owners.no_way += 1;
            }
        }
        Ok(OutsideBefore {
            set_up_by,
            tried_by,
            tried_at,
            owners: Some(owners),
            believes: None,
            reader: None,
        })
    }

    /// Refuses rules that become such as no login goes with that is on: nobody who comes by one is asked for a second
    /// step, and where they take none its button leads nowhere.
    pub(crate) async fn go_with_outside(&mut self, was: &Rules, rules: &Rules) -> Result<()> {
        let takes = |rules: &Rules| rules.methods.contains(&Method::OutsideLogin);
        let why = if rules.second_step && !was.second_step {
            OrganizationFailure::SecondStepWithOutside
        } else if takes(was) && !takes(rules) {
            OrganizationFailure::OutsideStillOn
        } else {
            return Ok(());
        };
        if self.is_one_on(&[]).await? {
            return Err(why.into());
        }
        Ok(())
    }

    /// Whether one that is not among these is on.
    async fn is_one_on(&mut self, but: &[OutsideLoginId]) -> Result<bool> {
        let but: Vec<Uuid> = but.iter().map(|one| one.as_uuid()).collect();
        let another = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM outside_logins
                WHERE organization_id = $1 AND id <> ALL ($2) AND disabled_at IS NULL)",
        )
        .bind(self.organization())
        .bind(but);
        Ok(another.fetch_one(self.connection()).await?)
    }

    /// What it proved is held against its edition, which the database takes away with this.
    pub(crate) async fn turn_off(
        &mut self,
        by: &Acting,
        is: OutsideLoginSettings,
        now: OffsetDateTime,
    ) -> Result<()> {
        let change = self.leaves_an_owner(by, &[is.id], now).await?;
        // Whoever turns it off themselves does not wait for a count. Whoever says yes to an agent reads one.
        let let_in = if self.is_of_an_agent() {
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

    /// The rules as they are, and what becomes of them once these logins are off: when none is left that is on, they
    /// take none.
    async fn rules_without(
        &mut self,
        logins: &[OutsideLoginId],
    ) -> Result<(Rules, Option<RulesChange>)> {
        let rules = self.rules(None).await?.rules;
        let another = self.is_one_on(logins).await?;
        let change = (!another).then(|| rules.without_outside()).flatten();
        Ok((rules, change))
    }

    /// Refuses to take the last way in from the owners by turning these logins off, or by taking away what the server of
    /// one signs with. Where none of them comes by one, none loses one. What becomes of the rules, when something does. It changes nothing.
    pub(crate) async fn leaves_an_owner(
        &mut self,
        by: &Acting,
        logins: &[OutsideLoginId],
        now: OffsetDateTime,
    ) -> Result<Option<(Rules, Vec<Change>)>> {
        let (was, change) = self.rules_without(logins).await?;
        let change = change.map(|change| was.changed(&change)).transpose()?;
        if !was.methods.contains(&Method::OutsideLogin) {
            return Ok(change);
        }
        let mut loses = false;
        for owner in self.owners(None).await? {
            let comes_by = self.comes_by(owner).await?;
            // The rules take it still where another one is on. One by SAML is no way in before a certificate of it is
            // known to be the server's.
            for one in &comes_by {
                let one = OutsideLoginId::from_uuid(*one);
                if !logins.contains(&one) && self.lets_them_in(one).await? {
                    return Ok(change);
                }
            }
            loses |= comes_by
                .iter()
                .any(|one| logins.contains(&OutsideLoginId::from_uuid(*one)));
        }
        let maker = match by.through() {
            Through::Session { person, .. } => Some(person),
            _ => None,
        };
        let then = change.as_ref().map_or(&was, |(rules, _)| rules);
        if !loses || self.an_owner_gets_in(maker, then, now).await? {
            return Ok(change);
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
            let (was, change) = self.rules_without(&[login]).await?;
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
pub(crate) mod tests {
    use hallkeep_core::{
        ApprovalFailure, Approvals, Asked, Failure, Maker, OnlyIf, OrganizationFailure,
        Organizations, OutsideLogin, OutsideLoginChange, OutsideLoginNoted, OutsideLogins, Over,
        Risk, SealedOutsideSecret, Yes,
    };

    use sqlx::Executor;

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

    /// The rules take a passkey and an outside login, and everybody has been here for long.
    pub(crate) async fn number(fixture: &Fixture, sql: &str) -> i64 {
        let mut db = fixture.database.superuser().await;
        let found = sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .fetch_one(&mut db)
            .await;
        fixture.database.keep(db).await;
        found.unwrap()
    }

    pub(crate) async fn begin() -> Fixture {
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

    pub(crate) async fn connect(
        fixture: &Fixture,
        side: &Side,
        member: &Member,
        login: OutsideLogin,
    ) {
        let sql = format!(
            "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
                VALUES (gen_random_uuid(), '{}', '{}', '{}', 'https://accounts.google.com',
                    gen_random_uuid()::text, clock_timestamp())",
            side.organization, member.person.as_uuid(), login.id
        );
        fixture.database.run(sql).await;
    }

    pub(crate) async fn make_owner(fixture: &Fixture, side: &Side, member: &Member) {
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

    /// The version that whoever turns it on has to have read.
    async fn version(fixture: &Fixture, login: OutsideLoginId) -> i64 {
        let is = format!("SELECT version::text FROM outside_logins WHERE id = '{login}'");
        fixture.database.value(is).await.parse().unwrap()
    }

    /// As whoever has just read it.
    async fn turns_on(fixture: &Fixture, by: &Acting, login: OutsideLoginId) -> Result<bool> {
        let is = version(fixture, login).await;
        let on = fixture
            .store
            .turn_on_outside_login(by, login, &TurnOnOutside::at(is))
            .await;
        on.map(|is| is.on)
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
        // How many it let in is nobody's to read in the log.
        let counts = "SELECT count(*)::text FROM audit_log WHERE audit_log::text LIKE '%let_in%'";
        assert_eq!(fixture.database.value(counts).await, "0");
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
        // Whoever joined a moment ago counts to nobody but themselves, and the operator is told that too.
        let new_here = format!(
            "UPDATE organizations SET created_at = now() - interval '30 days';
            UPDATE memberships SET created_at = now() WHERE id = '{}'",
            owner.membership
        );
        database.run(new_here).await;
        assert_eq!(off().await, failed(OutsideLoginFailure::NoOwnerLeft));
        let operator = Acting::operator(a.organization);
        let by_operator = store.turn_off_outside_login(&operator, a.outside.id, &[], now());
        assert_eq!(by_operator.await, failed(OutsideLoginFailure::NoOwnerLeft));
        let themselves = inside(store, a, owner).await;
        let off = store.turn_off_outside_login(&themselves, a.outside.id, &[], now());
        assert!(!off.await.unwrap().on);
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
        let counts = OutsideLetIn {
            people: 1,
            no_way: 1,
            ..OutsideLetIn::default()
        };
        // Whoever has another one that is on comes in by that.
        connect(&fixture, a, &a.member, a.outside).await;
        take_means(&fixture, &a.member).await;
        assert_eq!(read().await.0, counts);
        let other = fixture.database.outside_login(a.organization).await;
        connect(&fixture, a, &a.member, other).await;
        assert_eq!(
            read().await.0,
            OutsideLetIn {
                no_way: 0,
                ..counts
            }
        );
        let off = format!(
            "UPDATE outside_logins SET disabled_at = now() WHERE id = '{}'",
            other.id
        );
        fixture.database.run(off).await;
        assert_eq!(read().await.0, counts);
        connect(&fixture, a, &a.shared, a.outside).await;
        // Somebody who has left, and the same person elsewhere, are not of here.
        connect(&fixture, a, &a.ended, a.outside).await;
        connect(&fixture, &fixture.b, &fixture.b.shared, fixture.b.outside).await;
        let both = vec![a.shared.membership, a.member.membership];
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
        let other = fixture.database.outside_login(a.organization).await;
        let asked = waits(
            store
                .turn_off_outside_login(&with_key, login, &[], now())
                .await,
        );
        assert!(state(&fixture, a).await.starts_with("2 on"));
        assert_eq!(asked.needs, Role::Admin);
        assert_eq!(asked.risks.first(), Some(&Risk::ChangesSignInRules));
        let counts = OutsideLetIn {
            people: 1,
            ..OutsideLetIn::default()
        };
        let told = |asked: &Asked| {
            let mut events = asked.events.iter();
            events.find_map(|event| match event {
                Event::OutsideLoginTurnedOff { let_in, .. } => *let_in,
                _ => None,
            })
        };
        assert_eq!(told(&asked), Some(counts));
        let approval = store.ask(&with_key, &to_ask(asked.clone()), now()).await;
        let id = approval.unwrap().id;
        connect(&fixture, a, &a.member, a.outside).await;
        let by = inside(store, a, &a.admin).await;
        let says_yes = async |seen: &str| {
            let yes = Yes {
                approval: id,
                by: by.clone(),
                seen: seen.to_owned(),
            };
            let off = store.with_yes(yes);
            off.turn_off_outside_login(&with_key, login, &[], now())
                .await
        };
        // It is another thing once it is the last one that is on, and who reads it anew reads the counts of now.
        let turned_off = store.turn_off_outside_login(&by, other.id, &[], now());
        assert!(!turned_off.await.unwrap().on);
        let anew = match says_yes(&asked.seen).await {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(anew)))) => anew,
            said => panic!("{said:?}"),
        };
        let counts = OutsideLetIn {
            people: 2,
            ..counts
        };
        assert_eq!(told(&anew), Some(counts));
        assert!(!says_yes(&anew.seen).await.unwrap().on);
        let of_it = "SELECT count(*)::text FROM audit_log WHERE audit_log::text LIKE '%let_in%'";
        assert_eq!(fixture.database.value(of_it).await, "0", "none in the log");
    }

    /// Also where agents need no yes: whoever was connected by it has a way in fewer, and what it let in is not found
    /// by it any more. One whose address was typed was open to no customers, so it waits for them alone.
    #[tokio::test]
    async fn an_agent_waits_to_remove_one_with_people() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let alone = "UPDATE organizations SET agents_need_approval = false;
            DELETE FROM customer_logins; SET session_replication_role = replica;
            UPDATE outside_logins SET kind = 'open_id', issuer = 'https://login.example.com' WHERE kind = 'google'";
        fixture.database.run(alone).await;
        connect(&fixture, a, &a.member, a.outside).await;
        let owner = Acting::operator(a.organization);
        let off = store.turn_off_outside_login(&owner, a.outside.id, &[], now());
        assert!(!off.await.unwrap().on);
        let with_key = agent(store, a, "watcher", [5; 32]).await.0;
        let removed = store.remove_outside_login(&with_key, a.outside.id, None);
        waits(removed.await);
    }

    /// When somebody has turned it off meanwhile, whoever opens the request reads who it was.
    #[tokio::test]
    async fn a_request_that_is_over_says_who_turned_it_off() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        connect(&fixture, a, &a.shared, a.outside).await;
        let with_key = agent(store, a, "watcher", [5; 32]).await.0;
        let off = store.turn_off_outside_login(&with_key, a.outside.id, &[], now());
        let asked = waits(off.await);
        let id = store
            .ask(&with_key, &to_ask(asked), now())
            .await
            .unwrap()
            .id;
        let by = inside(store, a, &a.admin).await;
        let off = store.turn_off_outside_login(&by, a.outside.id, &[], now());
        assert!(!off.await.unwrap().on);
        store.outdate(&by, id, Over::DoneAlready).await.unwrap();
        let is = store.approval(&by, id, now()).await.unwrap();
        assert!(is.done_already && is.done_by.is_some(), "{is:?}");
    }

    /// Ending agents takes a role of its own, also here, and nothing is turned off without it. No role has the one
    /// without the other today.
    #[test]
    fn whoever_turns_one_off_may_end_agents() {
        for role in Role::ALL {
            let (off, ends) = (Permission::ChangeOrganization, Permission::ManageAgents);
            assert!(!role.may(off) || role.may(ends), "{role:?}");
        }
    }

    /// Whoever turns a login off holds the organization. Counting lets go of it after five seconds.
    #[tokio::test]
    async fn counting_does_not_hold_the_organization_for_long() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let limit = store
            .read_one_moment(&by, |mut tx| async move {
                tx.who_came_by(a.outside.id, now()).await?;
                let limit: String = sqlx::query_scalar("SHOW statement_timeout")
                    .fetch_one(tx.connection())
                    .await?;
                Ok((tx, limit))
            })
            .await;
        assert_eq!(limit.unwrap(), "5s");
    }

    /// Whatever says who is believed waits until it is off, and it is not removed with what tells whom it let in.
    #[tokio::test]
    async fn of_one_that_is_on_only_the_title_changes() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let login = a.outside.id;
        let owner = Acting::operator(a.organization);
        let title = OutsideLoginChange {
            title: Some("Work".to_owned()),
            ..OutsideLoginChange::default()
        };
        let changed = store.change_outside_login(&owner, login, None, &title);
        assert!(changed.await.unwrap().on);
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
        fixture.database.run("DELETE FROM customer_logins").await;
        connect(&fixture, a, &a.member, a.outside).await;
        let off = store
            .turn_off_outside_login(&owner, login, &[], now())
            .await;
        assert!(!OutsideLoginNoted::from(&off.unwrap()).on);
        // Off, it goes with people connected. Each account stays written down without it, so that whoever is ended
        // later is known by it still.
        assert_eq!(remove().await, Ok::<_, Error>(()));
        let kept = "SELECT count(*) FROM outside_people WHERE login_id IS NULL";
        assert_eq!(number(&fixture, kept).await, 1);
    }

    /// Tried a moment ago, with all that it takes, and off.
    async fn ready(fixture: &Fixture, login: OutsideLoginId) {
        let sql = format!(
            "UPDATE outside_logins SET client_id = 'hallkeep', disabled_at = now() WHERE id = '{login}';
            INSERT INTO outside_secrets (organization_id, login_id, sealed)
                SELECT organization_id, id, 'sealed' FROM outside_logins WHERE id = '{login}'
                ON CONFLICT DO NOTHING;
            UPDATE outside_logins SET tried_at = now() WHERE id = '{login}'"
        );
        fixture.database.run(sql).await;
        rules(fixture, r#"["passkey"], "second_step": false"#).await;
    }

    const BY_AN_OWNER: OutsideLoginFailure = OutsideLoginFailure::ByOwner;

    /// Refusal R60: whoever runs the other server comes in as anybody who is connected. So it is the word of an owner
    /// who has just shown something of their own, and of nobody else, and the rules take it from then on.
    #[tokio::test]
    async fn on_is_the_word_of_an_owner_who_is_there() {
        let fixture = begin().await;
        let (store, a, login) = (&fixture.store, &fixture.a, fixture.a.outside.id);
        ready(&fixture, login).await;
        let on = async |by: &Acting| turns_on(&fixture, by, login).await;
        let off = r#"0 on, ["passkey"] false,"#;
        let by = inside(store, a, &a.admin).await;
        for by in [&by, &Acting::operator(a.organization)] {
            assert_eq!(on(by).await, failed(BY_AN_OWNER));
        }
        let member = inside(store, a, &a.member).await;
        assert_eq!(on(&member).await, Err(NotAllowed::Permission.into()));
        make_owner(&fixture, a, &a.admin).await;
        let by = inside(store, a, &a.admin).await;
        // By a sign-in from before, and by an outside login alone, which says what to do instead.
        let shown_at = async |how: &str| {
            let sql = format!(
                "SET session_replication_role = replica;
                UPDATE session_proofs SET {how} WHERE session_id = '{}'",
                a.admin.session.as_uuid()
            );
            fixture.database.run(sql).await;
        };
        shown_at("proven_at = now() - interval '16 minutes'").await;
        assert_eq!(on(&by).await, Err(ApprovalFailure::SignInAgain.into()));
        assert!(state(&fixture, a).await.starts_with(off));
        shown_at("proven_at = now()").await;
        assert_eq!(on(&by).await, Ok(true));
        let is = state(&fixture, a).await;
        assert!(
            is.starts_with(r#"1 on, ["passkey", "outside_login"] false,"#),
            "{is}"
        );
        assert_eq!(
            on(&by).await,
            Ok(true),
            "what is on stays on without a word"
        );
        let entries = "SELECT string_agg(kind, ' ' ORDER BY id) FROM audit_log
            WHERE kind IN ('outside_login_turned_on', 'sign_in_rules_changed')";
        assert_eq!(
            fixture.database.value(entries).await,
            "outside_login_turned_on sign_in_rules_changed"
        );
        // Nobody else's.
        let not_there = turns_on(&fixture, &by, fixture.b.outside.id);
        assert_eq!(not_there.await, failed(OutsideLoginFailure::NotThere));
    }

    /// Refusal R60: not as nobody has tried it, nor under a name from before that is another's, nor where the rules
    /// promise a second step. While it is on, nobody asks for one, nor takes the login out of the rules beside it.
    #[tokio::test]
    async fn what_does_not_fit_keeps_it_off_and_nothing_comes_to_fit_less() {
        let fixture = begin().await;
        let (store, a, login) = (&fixture.store, &fixture.a, fixture.a.outside.id);
        ready(&fixture, login).await;
        make_owner(&fixture, a, &a.admin).await;
        let by = inside(store, a, &a.admin).await;
        let on = async || turns_on(&fixture, &by, login).await;
        let change = async |sql: &str| {
            fixture.database.run(format!("UPDATE {sql}")).await;
        };
        change("outside_logins SET client_id = 'another' WHERE NOT by_saml").await;
        assert_eq!(on().await, failed(OutsideLoginFailure::NotTried));
        // As a login of another server that was called so before there was a rule for it.
        let another = format!(
            "SET session_replication_role = replica;
            UPDATE outside_logins SET kind = 'open_id', issuer = 'https://login.example.com', tried_at = now()
            WHERE id = '{login}'"
        );
        fixture.database.run(another).await;
        assert_eq!(on().await, failed(OutsideLoginFailure::NameOfAnother));
        change("outside_logins SET title = 'Work'").await;
        change(r#"organizations SET rules = '{"methods": ["passkey"], "second_step": true}'"#)
            .await;
        assert_eq!(on().await, failed(OutsideLoginFailure::SecondStep));
        change(r#"organizations SET rules = '{"methods": ["passkey"], "second_step": false}'"#)
            .await;
        assert_eq!(on().await, Ok(true));

        let asks = async |change: RulesChange| {
            let changed = store.change_rules(&by, None, &change, now()).await;
            changed.map(|now| now.rules.methods.len())
        };
        let second_step = RulesChange {
            second_step: Some(true),
            ..RulesChange::default()
        };
        let without = RulesChange {
            methods: Some([Method::Passkey].into()),
            ..RulesChange::default()
        };
        let refused = |why: OrganizationFailure| Err(Failure::Organization(why).into());
        assert_eq!(
            asks(second_step.clone()).await,
            refused(OrganizationFailure::SecondStepWithOutside)
        );
        assert_eq!(
            asks(without).await,
            refused(OrganizationFailure::OutsideStillOn)
        );
        let sooner = RulesChange {
            idle_minutes: Some(30),
            ..RulesChange::default()
        };
        assert_eq!(asks(sooner).await, Ok(2));
        let off = store.turn_off_outside_login(&by, login, &[], now()).await;
        assert!(!off.unwrap().on);
        assert_eq!(asks(second_step).await, Ok(1));
    }

    /// Refusals R26 and R60: an agent's word turns none on, also where agents need no yes, and an admin's yes is not
    /// enough. The owner reads who set it up and who tried it, and of owners from before only how many.
    #[tokio::test]
    async fn an_agent_waits_for_an_owner_who_reads_who_set_it_up() {
        let fixture = begin().await;
        let (store, a, login) = (&fixture.store, &fixture.a, fixture.a.outside.id);
        let alone = "UPDATE organizations SET agents_need_approval = false";
        fixture.database.run(alone).await;
        let (with_key, _) = agent(store, a, "watcher", [5; 32]).await;
        let admin = inside(store, a, &a.admin).await;
        let off = store.turn_off_outside_login(&admin, login, &[], now());
        off.await.unwrap();
        ready(&fixture, login).await;
        let client = |client_id: &str| OutsideLoginChange {
            client_id: Some(client_id.to_owned()),
            ..OutsideLoginChange::default()
        };
        let titled = OutsideLoginChange {
            title: Some("Work with Google".to_owned()),
            ..OutsideLoginChange::default()
        };
        // Whose word it is by now is that of the last change that counts, and a title is none.
        for (by, change) in [
            (&admin, client("one")),
            (&with_key, client("two")),
            (&admin, titled),
        ] {
            let changed = store.change_outside_login(by, login, None, &change).await;
            changed.unwrap();
        }
        let is = store.outside_logins(&admin).await.unwrap();
        let is = is.iter().find(|one| one.id == login).unwrap().version;
        assert!(
            store
                .outside_login_tried(&admin, login, is, None, now())
                .await
                .unwrap()
        );
        // Three owners from before: one has a passkey, one has nothing else, one has just joined.
        for owner in [&a.shared, &a.member, &a.admin] {
            make_owner(&fixture, a, owner).await;
            connect(&fixture, a, owner, a.outside).await;
        }
        take_means(&fixture, &a.member).await;
        let lately = format!(
            "UPDATE memberships SET created_at = now() WHERE id = '{}'",
            a.shared.membership
        );
        fixture.database.run(lately).await;

        let asks = async || waits(turns_on(&fixture, &with_key, login).await);
        let asked = asks().await;
        assert_eq!(asked.needs, Role::Owner);
        assert_eq!(asked.risks.first(), Some(&Risk::BelievesOthers));
        let told = |asked: &Asked| {
            let mut events = asked.events.iter();
            let before = events.find_map(|event| match event {
                Event::OutsideLoginTurnedOn { before, .. } => before.clone(),
                _ => None,
            });
            *before.unwrap()
        };
        let before = told(&asked);
        assert!(matches!(&before.set_up_by, Some(Maker::Agent(one)) if one.name == "watcher"));
        assert!(
            matches!(&before.tried_by, Some(Maker::Person(one)) if one.id == a.admin.membership)
        );
        let owners = OutsideLetIn {
            people: 3,
            joined_lately: 1,
            no_way: 1,
            ..OutsideLetIn::default()
        };
        assert_eq!(before.owners, Some(owners));
        // Whoever comes by another login too has a way in without this one.
        let other = fixture.database.outside_login(a.organization).await;
        connect(&fixture, a, &a.member, other).await;
        let before = told(&asks().await);
        assert_eq!(before.owners.map(|owners| owners.no_way), Some(0));
        let gone = format!(
            "UPDATE outside_logins SET disabled_at = now() WHERE id = '{}'",
            other.id
        );
        fixture.database.run(gone).await;
        assert!(state(&fixture, a).await.starts_with("0 on"));

        let approval = store.ask(&with_key, &to_ask(asked.clone()), now()).await;
        let id = approval.unwrap().id;
        // It goes on to the version that was asked for.
        let was_read = version(&fixture, login).await;
        let says_yes = async |by: &Acting, seen: &str, read: i64| {
            let yes = store.with_yes(Yes {
                approval: id,
                by: by.clone(),
                seen: seen.to_owned(),
            });
            let on = yes
                .turn_on_outside_login(&with_key, login, &TurnOnOutside::at(read))
                .await;
            on.map(|is| is.on)
        };
        let owner = inside(store, a, &a.admin).await;
        // As an admin again, for a moment.
        let less = format!(
            "DELETE FROM membership_roles WHERE membership_id = '{}' AND role_id = '{}'",
            a.admin.membership, a.roles.owner
        );
        fixture.database.run(less).await;
        assert_eq!(
            says_yes(&owner, &asked.seen, was_read).await,
            Err(NotAllowed::AboveOwnRole.into())
        );
        make_owner(&fixture, a, &a.admin).await;
        // How many owners it lets in changes nothing of the yes.
        connect(&fixture, a, &a.ended, a.outside).await;
        // Another secret does, though the login looks the same and was tried with it.
        let secret = OutsideLoginChange {
            secret: Some(SealedOutsideSecret(b"another".to_vec())),
            ..OutsideLoginChange::default()
        };
        let changed = store.change_outside_login(&admin, login, None, &secret);
        let is = changed.await.unwrap().version;
        let tried = store.outside_login_tried(&admin, login, is, None, now());
        assert!(tried.await.unwrap());
        assert_eq!(
            says_yes(&owner, &asked.seen, was_read).await,
            Err(Failure::VersionOld(is).into())
        );
        let old = says_yes(&owner, &asked.seen, is).await;
        let Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(now_is)))) = old
        else {
            panic!("{old:?}");
        };
        assert!(state(&fixture, a).await.starts_with("0 on"));
        assert_eq!(says_yes(&owner, &now_is.seen, is).await, Ok(true));
        let of_it = "SELECT count(*)::text FROM audit_log WHERE details ? 'before'";
        assert_eq!(fixture.database.value(of_it).await, "0", "none in the log");
    }

    /// Who set a login up, and who tried it, is what the log says. It takes what reading the log takes.
    #[tokio::test]
    async fn who_tried_a_login_is_told_to_who_may_read_the_log() {
        let fixture = Fixture::create().await;
        let (store, a, login) = (&fixture.store, &fixture.a, fixture.a.outside.id);
        let admin = inside(store, a, &a.admin).await;
        let off = store.turn_off_outside_login(&admin, login, &[], now());
        off.await.unwrap();
        let is = version(&fixture, login).await;
        let tried = store.outside_login_tried(&admin, login, is, None, now());
        assert!(tried.await.unwrap());
        let operator = Acting::operator(a.organization);
        for role in Role::ALL {
            // They come in as a member.
            if role != Role::Member {
                let given = store.give_role(&operator, a.member.membership, role);
                given.await.unwrap();
            }
            let by = inside(store, a, &a.member).await;
            let told = store.who_set_up_outside_login(&by, login).await;
            let told = told.map(|(_, tried_by)| tried_by.is_some());
            let expected = match role {
                Role::Member => Err(NotAllowed::Permission.into()),
                _ => Ok(true),
            };
            assert_eq!(told, expected, "{role:?}");
        }
    }

    /// Refusal R60: an admin changes it while an owner turns it on, in another copy of the program. Whoever is second is
    /// refused, whichever it is, so that nobody turns on what they did not read.
    #[tokio::test]
    async fn it_is_not_changed_while_it_is_turned_on() {
        for turns_on_first in [false, true] {
            let fixture = begin().await;
            let (store, a, login) = (&fixture.store, &fixture.a, fixture.a.outside.id);
            let copy = Store::open(&fixture.database.url()).await.unwrap();
            ready(&fixture, login).await;
            make_owner(&fixture, a, &a.admin).await;
            let by = inside(store, a, &a.admin).await;
            let read = version(&fixture, login).await;
            let change = OutsideLoginChange {
                client_id: Some("another".to_owned()),
                ..OutsideLoginChange::default()
            };
            // Whoever is first has done all but write it into the log.
            let mut holds = fixture.database.superuser().await;
            let log = "BEGIN; LOCK TABLE audit_log IN SHARE MODE";
            holds.execute(log).await.unwrap();
            let second = async |waiting: i64| {
                fixture.database.until_waiting(waiting, || false).await;
            };
            let turns = async |waiting: i64| {
                second(waiting).await;
                copy.turn_on_outside_login(&by, login, &TurnOnOutside::at(read))
                    .await
            };
            let changes = async |waiting: i64| {
                second(waiting).await;
                store.change_outside_login(&by, login, None, &change).await
            };
            let lets_go = async {
                second(2).await;
                holds.execute("COMMIT").await.unwrap();
            };
            let (one, other) = (i64::from(!turns_on_first), i64::from(turns_on_first));
            let (on, changed, ()) = tokio::join!(turns(one), changes(other), lets_go);
            if turns_on_first {
                assert!(on.unwrap().on);
                assert_eq!(changed, failed(OutsideLoginFailure::IsOn));
            } else {
                let is = changed.unwrap().version;
                assert!(is > read);
                assert_eq!(on, Err(Failure::VersionOld(is).into()));
            }
            let is = state(&fixture, a).await;
            let expected = format!("{} on", u8::from(turns_on_first));
            assert!(is.starts_with(&expected), "{is}");
        }
    }

    /// Another secret while people come in by it is an owner's as well, and ends nothing of what it proved.
    #[tokio::test]
    async fn another_secret_of_one_that_is_on_is_an_owners() {
        let fixture = begin().await;
        let (store, a, login) = (&fixture.store, &fixture.a, fixture.a.outside.id);
        let edition =
            format!("SELECT edition::text FROM outside_editions WHERE login_id = '{login}'");
        let was = fixture.database.value(edition.clone()).await;
        let secret = OutsideLoginChange {
            secret: Some(SealedOutsideSecret(b"another".to_vec())),
            ..OutsideLoginChange::default()
        };
        let give = async |by: &Acting| {
            let changed = store.change_outside_login(by, login, None, &secret).await;
            changed.map(|is| is.on)
        };
        let admin = inside(store, a, &a.admin).await;
        assert_eq!(give(&admin).await, failed(BY_AN_OWNER));
        let alone = "UPDATE organizations SET agents_need_approval = false";
        fixture.database.run(alone).await;
        let (with_key, _) = agent(store, a, "watcher", [5; 32]).await;
        let asked = waits(give(&with_key).await);
        assert_eq!(asked.needs, Role::Owner);
        assert!(!format!("{asked:?}").contains("another"), "{asked:?}");
        make_owner(&fixture, a, &a.admin).await;
        let owner = inside(store, a, &a.admin).await;
        assert_eq!(give(&owner).await, Ok(true));
        assert_eq!(fixture.database.value(edition).await, was);
    }
}
