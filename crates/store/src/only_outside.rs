//! Everybody has to come through the organization's outside login, but for the owners who are named (ticket 44, part
//! 5). What the rules are for one person is said by [`Rules::for_member`], and here is what it is asked with.

use std::collections::BTreeSet;

use hallkeep_core::{
    Acting, Actor, MembershipId, OnlyOutside, OrganizationFailure, OrganizationId, PersonId, Rules,
    SaysOnlyOutside, SessionRow, may_take_only_outside,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::Result;
use crate::scope::{AsPerson, InOrganization, Tx};

impl Tx<InOrganization> {
    /// The memberships of all owners, disabled or not: whether somebody is is not told.
    async fn owner_members(&mut self) -> Result<BTreeSet<MembershipId>> {
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT m.id FROM memberships m
            JOIN membership_roles h ON h.organization_id = m.organization_id AND h.membership_id = m.id
            JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
            WHERE m.organization_id = $1 AND m.ended_at IS NULL AND r.key = 'owner'",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        Ok(ids.into_iter().map(MembershipId::from_uuid).collect())
    }

    /// These rules of the organization as they hold for this person: see [`Rules::for_member`].
    pub(crate) async fn rules_of(&mut self, rules: &Rules, person: PersonId) -> Result<Rules> {
        if rules.owners_with_passkey.is_empty() {
            return Ok(rules.clone());
        }
        let member: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM memberships
            WHERE organization_id = $1 AND person_id = $2 AND ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(person.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        match member {
            Some(member) => {
                self.rules_of_member(rules, MembershipId::from_uuid(member))
                    .await
            }
            None => Ok(rules.clone()),
        }
    }

    pub(crate) async fn rules_of_member(
        &mut self,
        rules: &Rules,
        member: MembershipId,
    ) -> Result<Rules> {
        if rules.owners_with_passkey.is_empty() {
            return Ok(rules.clone());
        }
        let is_owner = self.owner_members().await?.contains(&member);
        Ok(rules.clone().for_member(member, is_owner))
    }

    /// Whether an owner besides this one has something of their own that the rules take of them.
    pub(crate) async fn another_gets_in(&mut self, person: PersonId) -> Result<bool> {
        let (owners, rules) = (self.owners(None).await?, self.rules(None).await?.rules);
        for owner in owners.into_iter().filter(|owner| *owner != person) {
            if self.has_means(owner, &rules).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Refuses that everybody has to come through the outside login, unless an owner says so who gets in without it.
    pub(crate) async fn may_take_only_outside(
        &mut self,
        by: &Acting,
        session: Option<(PersonId, &SessionRow)>,
        rules: &Rules,
        is_new: bool,
        now: OffsetDateTime,
    ) -> Result<()> {
        let (Actor::Person(member), Some((person, session))) = (by.actor(), session) else {
            return Err(OrganizationFailure::from(OnlyOutside::ByOwner).into());
        };
        let has = self.has_as(person).await?;
        let owners = self.owner_members().await?;
        let maker = SaysOnlyOutside {
            member,
            has: &has,
            session,
        };
        may_take_only_outside(rules, maker, by.organization(), &owners, is_new, now)
            .map_err(OrganizationFailure::from)?;
        Ok(())
    }
}

impl Tx<AsPerson> {
    /// Where they are an owner who is named, in one order for everybody.
    async fn named_in(&mut self) -> Result<BTreeSet<OrganizationId>> {
        let belongs_to = self.belongs_to().await?.into_iter();
        let named = belongs_to.filter(|row| row.rules.are_of_a_named_owner());
        Ok(named.map(|row| row.organization).collect())
    }

    /// Waits for whoever changes one of these organizations, or another named owner who removes a passkey at this moment.
    /// Before the person is held, as in every change of an organization.
    pub(crate) async fn hold_where_named(mut self) -> Result<Self> {
        let person = PersonId::from_uuid(self.person());
        for organization in self.named_in().await? {
            let mut there = self.in_organization(organization).await?;
            there.hold().await?;
            self = there.as_person(person).await?;
        }
        Ok(self)
    }

    /// Whether some organization has no other owner who gets in without its outside login.
    pub(crate) async fn last_named_owner(mut self) -> Result<(Self, bool)> {
        let person = PersonId::from_uuid(self.person());
        for organization in self.named_in().await? {
            let mut there = self.in_organization(organization).await?;
            let is_last = !there.another_gets_in(person).await?;
            self = there.as_person(person).await?;
            if is_last {
                return Ok((self, true));
            }
        }
        Ok((self, false))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use hallkeep_core::{
        At, Changed, Decision, Failure, JustShown, LeaveDates, Management, Means, MeansChange,
        MeansVersion, Method, Missing, NewKey, NotAllowed, Organizations, OutsideLogins, Plans,
        Proven, Reason, Role, RulesChange, SessionId, Sessions, SignedInBy, Spot, Through, Wanted,
        WantedRole, Who, decide_access, decide_fully_signed_in, decide_inside, decide_key,
    };

    use super::*;
    use crate::error::Error;
    use crate::manage::tests::agent;
    use crate::testing::{Fixture, Member, Side, end_membership};

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    /// Everybody has been here for long, everybody has a passkey, the rules take one beside the login, and the admin
    /// is an owner. The member is connected to the login.
    async fn begin() -> Fixture {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let long_ago = format!(
            "DELETE FROM outside_people; DELETE FROM sessions;
            UPDATE memberships SET created_at = now() - interval '30 days';
            UPDATE organizations SET created_at = now() - interval '30 days',
                rules = '{{\"methods\": [\"outside_login\", \"passkey\"], \"second_step\": false}}';
            INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
                VALUES (gen_random_uuid(), '{}', '{}', '{}', 'https://accounts.google.com', 'one', now())",
            a.organization,
            a.member.person.as_uuid(),
            a.outside.id
        );
        fixture.database.run(long_ago).await;
        make_owner(&fixture, a, &a.admin).await;
        fixture
    }

    pub(crate) fn whoever_runs_it(side: &Side) -> Acting {
        Acting::operator(side.organization)
    }

    pub(crate) async fn make_owner(fixture: &Fixture, side: &Side, member: &Member) {
        let sql = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{}', '{}')",
            side.organization, member.membership, side.roles.owner
        );
        fixture.database.run(sql).await;
    }

    /// A session in which they showed this, one after the other.
    pub(crate) async fn shows(fixture: &Fixture, member: &Member, by: &[SignedInBy]) -> SessionId {
        let store = &fixture.store;
        let hash = || {
            let (one, other) = (Uuid::now_v7(), Uuid::now_v7());
            let both = [*one.as_bytes(), *other.as_bytes()].concat();
            <[u8; 32]>::try_from(both).unwrap()
        };
        let version = format!(
            "SELECT means_version FROM people WHERE id = '{}'",
            member.person.as_uuid()
        );
        let version = fixture.database.value(version).await.parse().unwrap();
        let shown = |by| JustShown::new(by, MeansVersion::from_i64(version));
        let session = store.start_session(member.person, shown(by[0]), hash(), now());
        let mut session = session.await.unwrap().unwrap();
        for more in &by[1..] {
            let proven = shown(*more).map(Proven::SignIn);
            let more = store.step_up(member.person, session, proven, hash(), now());
            session = more.await.unwrap().unwrap();
        }
        session
    }

    pub(crate) async fn inside(
        fixture: &Fixture,
        side: &Side,
        member: &Member,
        by: &[SignedInBy],
    ) -> Acting {
        let session = shows(fixture, member, by).await;
        let by = decide_inside(
            &fixture.store,
            member.person,
            side.organization,
            session,
            now(),
        );
        by.await.unwrap().unwrap()
    }

    /// Removes the only passkey that they have, by which they have just signed in.
    async fn removes_passkey(fixture: &Fixture, member: &Member) -> Changed {
        let session = shows(fixture, member, &[SignedInBy::Passkey]).await;
        let store = &fixture.store;
        let full = decide_fully_signed_in(store, member.person, session, now()).await;
        let id = format!(
            "SELECT id FROM passkeys WHERE person_id = '{}'",
            member.person.as_uuid()
        );
        let id = fixture.database.value(id).await.parse().unwrap();
        let change = MeansChange::RemovePasskey { id };
        let changed = store
            .change_means(&full.unwrap().unwrap(), &change, now())
            .await;
        changed.unwrap()
    }

    /// What they lack to open the app.
    async fn lacks(
        fixture: &Fixture,
        side: &Side,
        member: &Member,
        by: SignedInBy,
    ) -> Option<Missing> {
        let session = shows(fixture, member, &[by]).await;
        let through = Some(side.organization);
        let opens = decide_access(
            &fixture.store,
            member.person,
            side.app,
            through,
            session,
            now(),
        );
        match opens.await.unwrap() {
            Decision::Granted(_) => None,
            Decision::Refused(refused) => match refused.reason {
                Reason::ProofMissing(missing) => Some(missing),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    pub(crate) fn only(owners: &[&Member]) -> RulesChange {
        RulesChange {
            methods: Some([Method::OutsideLogin].into()),
            owners_with_passkey: Some(owners.iter().map(|one| one.membership).collect()),
            ..RulesChange::default()
        }
    }

    pub(crate) async fn sets(
        fixture: &Fixture,
        by: &Acting,
        change: &RulesChange,
    ) -> Result<Rules> {
        let is = fixture.store.change_rules(by, None, change, now()).await;
        is.map(|is| is.rules)
    }

    pub(crate) fn refused(why: OnlyOutside) -> Result<Rules> {
        Err(Failure::Organization(why.into()).into())
    }

    /// Refusal R19: everybody has to come through the login once an owner says so who gets in without it. Whoever
    /// says so shows it themselves, so no key, no admin and nobody who runs Hallkeep does.
    #[tokio::test]
    async fn an_owner_who_gets_in_without_it_has_everybody_come_through_it() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (outside, passkey) = (SignedInBy::OutsideLogin(a.outside), SignedInBy::Passkey);
        let both = [outside, passkey];
        let owner = inside(&fixture, a, &a.admin, &both).await;
        assert_eq!(owner.role(), Role::Owner);

        let alone = only(&[&a.admin]);
        make_owner(&fixture, a, &a.shared).await;
        fixture
            .database
            .run(format!(
                "DELETE FROM membership_roles WHERE membership_id = '{0}';
                INSERT INTO membership_roles (organization_id, membership_id, role_id)
                    VALUES ('{1}', '{0}', '{2}')",
                a.member.membership, a.organization, a.roles.admin
            ))
            .await;
        let admin = inside(&fixture, a, &a.member, &both).await;
        assert_eq!(admin.role(), Role::Admin);
        let (key, _) = agent(store, a, "all", [7; 32]).await;
        let operator = Acting::operator(a.organization);
        for by in [&admin, &key, &operator] {
            let change = only(&[&a.admin, &a.member]);
            let said = sets(&fixture, by, &change).await;
            assert_eq!(said, refused(OnlyOutside::ByOwner), "{by:?}");
        }
        for (change, why) in [
            (
                RulesChange {
                    owners_with_passkey: None,
                    ..alone.clone()
                },
                OnlyOutside::NameYourself,
            ),
            (only(&[&a.shared]), OnlyOutside::NameYourself),
            (
                only(&[&a.admin, &a.member]),
                OnlyOutside::NoOwner(a.member.membership),
            ),
            (
                RulesChange {
                    methods: None,
                    ..alone.clone()
                },
                OnlyOutside::NotTheRule,
            ),
        ] {
            assert_eq!(sets(&fixture, &owner, &change).await, refused(why));
            let weighed = store.weigh_rules(&owner, None, &change, now()).await;
            assert_eq!(weighed.unwrap_err(), refused(why).unwrap_err());
        }
        // Another owner has no passkey: that is said to nobody.
        let gone = |member: &Member| {
            format!(
                "DELETE FROM passkeys WHERE person_id = '{}'",
                member.person.as_uuid()
            )
        };
        fixture.database.run(gone(&a.shared)).await;
        let touches = async |named: &[&Member]| {
            let touches = store.weigh_rules(&owner, None, &only(named), now()).await;
            touches.unwrap()
        };
        assert_eq!(
            touches(&[&a.admin, &a.shared]).await,
            touches(&[&a.admin]).await
        );
        // They came by the login too long ago, or not at all.
        let by_passkey = inside(&fixture, a, &a.admin, &[passkey]).await;
        let said = sets(&fixture, &by_passkey, &alone).await;
        assert_eq!(said, refused(OnlyOutside::ComeByItFirst));
        let late = "UPDATE session_proofs SET proven_at = now() - interval '16 minutes'
            WHERE method = 'outside_login'";
        fixture.database.run(late).await;
        let said = sets(&fixture, &owner, &alone).await;
        assert_eq!(said, refused(OnlyOutside::ComeByItFirst));

        let owner = inside(&fixture, a, &a.admin, &both).await;
        let is = sets(&fixture, &owner, &only(&[&a.admin, &a.shared])).await;
        let is = is.unwrap();
        assert!(is.take_only_outside());
        assert_eq!(is.owners_with_passkey.len(), 2);

        // Without a passkey nobody says it.
        fixture.database.run(gone(&a.admin)).await;
        let said = sets(&fixture, &owner, &alone).await;
        assert_eq!(said, refused(OnlyOutside::NoPasskey));
    }

    /// Refusals R19 and R60: what somebody has of their own opens nothing here from then on, but for the owners who
    /// are named, and for those a passkey alone. It goes on opening what is theirs elsewhere.
    #[tokio::test]
    async fn everybody_comes_through_it_but_for_the_owners_who_are_named() {
        let fixture = begin().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let (outside, passkey) = (SignedInBy::OutsideLogin(a.outside), SignedInBy::Passkey);
        let only_it = Some(Missing::Method([Method::OutsideLogin].into()));
        make_owner(&fixture, a, &a.shared).await;
        assert_eq!(lacks(&fixture, a, &a.member, passkey).await, None);
        let owner = inside(&fixture, a, &a.admin, &[outside, passkey]).await;
        let is = sets(&fixture, &owner, &only(&[&a.admin])).await;
        assert!(is.unwrap().take_only_outside());

        for (member, by, missing) in [
            (&a.member, passkey, only_it.clone()),
            (&a.member, outside, None),
            // An owner who is not named is as everybody else.
            (&a.shared, passkey, only_it.clone()),
            (&a.admin, passkey, None),
            (&a.admin, outside, None),
            (
                &a.admin,
                SignedInBy::Password,
                Some(Missing::Method(
                    [Method::OutsideLogin, Method::Passkey].into(),
                )),
            ),
        ] {
            let lacks = lacks(&fixture, a, member, by).await;
            assert_eq!(lacks, missing, "{by:?}");
        }
        assert_eq!(lacks(&fixture, b, &a.shared, passkey).await, None);

        // The name counts while they are an owner, and no longer.
        make_owner(&fixture, a, &a.member).await;
        let role = |sql: &str| {
            format!(
                "{sql} WHERE membership_id = '{}' AND role_id = '{}'",
                a.admin.membership, a.roles.owner
            )
        };
        fixture
            .database
            .run(role("DELETE FROM membership_roles"))
            .await;
        assert_eq!(lacks(&fixture, a, &a.admin, passkey).await, only_it);
        make_owner(&fixture, a, &a.admin).await;
        assert_eq!(lacks(&fixture, a, &a.admin, passkey).await, None);
    }

    /// Refusal R19: the last owner who gets in without the login keeps the role and stays, though others are owners.
    #[tokio::test]
    async fn the_last_owner_who_is_named_stays() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let both = [SignedInBy::OutsideLogin(a.outside), SignedInBy::Passkey];
        make_owner(&fixture, a, &a.shared).await;
        let owner = inside(&fixture, a, &a.admin, &both).await;
        sets(&fixture, &owner, &only(&[&a.admin])).await.unwrap();

        let last = Err(Error::NotAllowed(NotAllowed::LastOwner));
        let operator = Acting::operator(a.organization);
        let me = a.admin.membership;
        let taken = async || {
            let taken = store.take_role(&operator, me, Role::Owner).await;
            taken.map(drop)
        };
        assert_eq!(taken().await, last);
        assert_eq!(end_membership(store, &operator, me).await, last);
        // Whoever does it may be an owner who is here, by the login: that is not one who gets in without it.
        let by_login = [SignedInBy::OutsideLogin(a.outside)];
        let another = inside(&fixture, a, &a.shared, &by_login).await;
        let role = store.take_role(&another, me, Role::Owner).await;
        assert_eq!(role.map(drop), last);
        assert_eq!(end_membership(store, &another, me).await, last);
        let date = now() + time::Duration::DAY;
        let date = store.set_leave_date(&another, me, date).await;
        assert_eq!(date.map(drop), last);
        // Nor does their last passkey go, though a password and a second step open another organization of theirs, and
        // another owner has a passkey.
        let elsewhere = format!(
            "UPDATE second_steps SET confirmed_at = now() WHERE person_id IN ('{0}', '{1}');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                VALUES (gen_random_uuid(), '{2}', '{0}', 'admin-a', 'admin-a@example.com');
            UPDATE organizations SET rules = '{{\"methods\": [\"passkey\", \"password\"]}}' WHERE id = '{2}'",
            a.admin.person.as_uuid(),
            a.shared.person.as_uuid(),
            fixture.b.organization
        );
        fixture.database.run(elsewhere).await;
        let removes = async |member: &Member| removes_passkey(&fixture, member).await;
        assert_eq!(removes(&a.admin).await, Changed::LastNamedOwner);
        assert_eq!(store.locked_out().await.unwrap(), []);
        sets(&fixture, &owner, &only(&[&a.admin, &a.shared]))
            .await
            .unwrap();
        // Each has one now, and whoever removes theirs while the other's is going keeps it.
        let slow = "CREATE FUNCTION slow() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN PERFORM pg_catalog.pg_sleep(2); RETURN OLD; END $$;
            CREATE TRIGGER slow BEFORE DELETE ON passkeys FOR EACH ROW EXECUTE FUNCTION slow()";
        fixture.database.run(slow).await;
        let second = async {
            fixture.database.until_one_sleeps().await;
            removes(&a.shared).await
        };
        // The other's role and membership wait for it too.
        let other = a.shared.membership;
        let role = async {
            fixture.database.until_one_sleeps().await;
            store.take_role(&operator, other, Role::Owner).await
        };
        let end = async {
            fixture.database.until_one_sleeps().await;
            end_membership(store, &operator, other).await
        };
        let (first, second, role, end) = tokio::join!(removes(&a.admin), second, role, end);
        assert!(matches!(first, Changed::Done(_)), "{first:?}");
        assert_eq!(second, Changed::LastNamedOwner);
        assert_eq!(role.map(drop), last);
        assert_eq!(end, last);
        fixture.database.run("DROP FUNCTION slow() CASCADE").await;
        let gone = format!(
            "SELECT count(DISTINCT person_id) FROM passkeys WHERE person_id IN ('{}', '{}')",
            a.admin.person.as_uuid(),
            a.shared.person.as_uuid()
        );
        assert_eq!(fixture.database.value(gone).await, "1");
        // Whoever has none left does not take away the one who has, though they are named themselves.
        let first = inside(&fixture, a, &a.admin, &by_login).await;
        let role = store.take_role(&first, other, Role::Owner).await;
        assert_eq!(role.map(drop), last);
        assert_eq!(end_membership(store, &first, other).await, last);
        let again = format!(
            "DELETE FROM passkeys WHERE person_id = '{0}';
            INSERT INTO passkeys (id, person_id, credential_id, credential, passkey_domain, name)
                SELECT gen_random_uuid(), '{0}', '\\x0a0b', credential, passkey_domain, name FROM passkeys LIMIT 1",
            a.shared.person.as_uuid()
        );
        fixture.database.run(again).await;
        assert_eq!(taken().await, Ok(()));

        // Whoever runs Hallkeep is told where none of those who are named gets in any more.
        let gone = format!(
            "DELETE FROM passkeys WHERE person_id = '{}'",
            a.shared.person.as_uuid()
        );
        fixture.database.run(gone).await;
        let locked_out = store.locked_out().await.unwrap();
        assert_eq!(locked_out.len(), 1);
        assert!(!locked_out[0].by_broken_rules);

        // Another owner whom they send a link to gets in by it: the rules take a passkey again.
        make_owner(&fixture, a, &a.member).await;
        let (person, has) = (a.member.person, hallkeep_core::Has::default());
        let opened = store.in_organization(a.organization, |mut tx| async move {
            let kept_out = tx.keeps_out_owner(person, &has).await?;
            tx.take_passkeys_too().await?;
            Ok((tx, kept_out))
        });
        assert!(opened.await.unwrap());
        let rules = store.sign_in_rules(&operator).await.unwrap().rules;
        assert!(rules.owners_with_passkey.is_empty() && !rules.take_only_outside());
    }

    /// Only the one passkey by which the last named owner gets in stays. Whatever else they change, and a
    /// passkey beside another, goes as anybody's does.
    #[tokio::test]
    async fn the_last_named_owner_changes_what_does_not_keep_them_in() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let both = [SignedInBy::OutsideLogin(a.outside), SignedInBy::Passkey];
        let owner = inside(&fixture, a, &a.admin, &both).await;
        sets(&fixture, &owner, &only(&[&a.admin])).await.unwrap();
        let person = a.admin.person;
        let changes = async |change: &MeansChange| {
            let session = shows(&fixture, &a.admin, &[SignedInBy::Passkey]).await;
            let full = decide_fully_signed_in(store, person, session, now()).await;
            let full = full.unwrap().unwrap();
            store.change_means(&full, change, now()).await.unwrap()
        };
        let first = format!(
            "SELECT id FROM passkeys WHERE person_id = '{}'",
            person.as_uuid()
        );
        let first = fixture.database.value(first).await.parse().unwrap();
        let name = "Laptop".to_owned();
        let renamed = changes(&MeansChange::RenamePasskey { id: first, name }).await;
        assert!(matches!(renamed, Changed::Done(_)), "{renamed:?}");
        let second = format!(
            "INSERT INTO passkeys (id, person_id, credential_id, credential, passkey_domain, name)
                SELECT gen_random_uuid(), person_id, '\\x0a0b', credential, passkey_domain, name
                FROM passkeys WHERE id = '{first}'"
        );
        fixture.database.run(second).await;
        let removed = changes(&MeansChange::RemovePasskey { id: first }).await;
        assert!(matches!(removed, Changed::Done(_)), "{removed:?}");
    }

    /// Refusal R19: nor does the last one go by a date, a file or an agent, by two ends at one moment, or by a change of
    /// the names.
    #[tokio::test]
    async fn the_last_owner_who_is_named_stays_in_every_way() {
        let fixture = begin().await;
        fixture.database.run("TRUNCATE managed").await;
        fixture.agents_need_no_approval().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by_login = [SignedInBy::OutsideLogin(a.outside)];
        let both = [SignedInBy::OutsideLogin(a.outside), SignedInBy::Passkey];
        for more in [&a.shared, &a.member] {
            make_owner(&fixture, a, more).await;
        }
        let owner = inside(&fixture, a, &a.admin, &both).await;
        sets(&fixture, &owner, &only(&[&a.admin])).await.unwrap();

        let last = || Err(Error::NotAllowed(NotAllowed::LastOwner));
        let operator = Acting::operator(a.organization);
        let key = NewKey {
            agent: "planner".to_owned(),
            role: Some(Role::Owner),
            read_only: false,
            apps: None,
            expires_at: now() + time::Duration::DAY,
            hash: [9; 32],
            may_end_sooner: true,
        };
        store.add_key(&operator, &key, None, now()).await.unwrap();
        let agent = decide_key(store, [9; 32], now()).await.unwrap().unwrap();
        let another = inside(&fixture, a, &a.shared, &by_login).await;
        let me = a.admin.membership;
        let at = |is| At {
            spot: Spot::default(),
            is,
        };
        let file = Wanted {
            file: "a.toml".to_owned(),
            allow_remove: true,
            roles: vec![WantedRole {
                spot: Spot::default(),
                role: Role::Owner,
                people: vec![
                    at(Who::Id(a.shared.membership)),
                    at(Who::Id(a.member.membership)),
                ],
            }],
            ..Wanted::default()
        };
        for by in [&another, &agent, &operator] {
            let role = store.take_role(by, me, Role::Owner).await;
            assert_eq!(role.map(drop), last(), "{by:?}");
            assert_eq!(end_membership(store, by, me).await, last(), "{by:?}");
            let date = now() + time::Duration::DAY;
            let date = store.set_leave_date(by, me, date).await;
            assert_eq!(date.map(drop), last(), "{by:?}");
            let plan = store.make_plan(by, &file, now()).await.unwrap();
            let applied = store.apply_plan(by, plan.id, now()).await;
            assert_eq!(applied.map(drop), last(), "{by:?}");
        }

        // Two of those who are named end at one moment, and the second stays.
        sets(&fixture, &owner, &only(&[&a.admin, &a.shared]))
            .await
            .unwrap();
        let third = inside(&fixture, a, &a.member, &both).await;
        let slow = "CREATE FUNCTION slow() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN PERFORM pg_catalog.pg_sleep(1); RETURN NEW; END $$;
            CREATE TRIGGER slow BEFORE UPDATE OF ended_at ON memberships FOR EACH ROW EXECUTE FUNCTION slow()";
        fixture.database.run(slow).await;
        let second = async {
            fixture.database.until_one_sleeps().await;
            end_membership(store, &third, a.shared.membership).await
        };
        let (first, second) = tokio::join!(end_membership(store, &third, me), second);
        assert_eq!(first, Ok(()));
        assert_eq!(second, last());
        fixture.database.run("DROP FUNCTION slow() CASCADE").await;

        // The one who is left names a second, who has no passkey: then nobody takes the first one's name out either.
        let left = inside(&fixture, a, &a.shared, &both).await;
        sets(&fixture, &left, &only(&[&a.shared, &a.member]))
            .await
            .unwrap();
        let none = format!(
            "DELETE FROM passkeys WHERE person_id = '{}'",
            a.member.person.as_uuid()
        );
        fixture.database.run(none).await;
        let alone = sets(&fixture, &third, &only(&[&a.member])).await;
        assert_eq!(alone, refused(OnlyOutside::NoPasskey));
        assert_eq!(store.locked_out().await.unwrap(), []);
    }

    /// An owner removes their only passkey, and names themselves in another tab. Whoever is second sees what the first did.
    #[tokio::test]
    async fn nobody_is_named_by_a_passkey_that_is_going() {
        let fixture = begin().await;
        let a = &fixture.a;
        let both = [SignedInBy::OutsideLogin(a.outside), SignedInBy::Passkey];
        let owner = inside(&fixture, a, &a.admin, &both).await;
        let person = a.admin.person.as_uuid();
        let mut other = fixture.database.superuser().await;
        for sql in [
            "BEGIN".to_owned(),
            format!("SELECT FROM people WHERE id = '{person}' FOR UPDATE"),
            format!("DELETE FROM passkeys WHERE person_id = '{person}'"),
        ] {
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                .execute(&mut other)
                .await
                .unwrap();
        }
        let is_done = std::sync::atomic::AtomicBool::new(false);
        let change = only(&[&a.admin]);
        let names = async {
            let said = sets(&fixture, &owner, &change).await;
            is_done.store(true, std::sync::atomic::Ordering::Relaxed);
            said
        };
        let goes = async {
            let done = || is_done.load(std::sync::atomic::Ordering::Relaxed);
            fixture.database.until_waiting(1, done).await;
            sqlx::raw_sql("COMMIT").execute(&mut other).await.unwrap();
        };
        let (said, ()) = tokio::join!(names, goes);
        assert_eq!(said, refused(OnlyOutside::NoPasskey));
    }

    /// The other server is away: a named owner comes in with the passkey alone, says who else may, and gives everybody
    /// another way again. An agent's word for that waits. No name is left then.
    #[tokio::test]
    async fn a_named_owner_opens_it_again_while_the_login_is_away() {
        let fixture = begin().await;
        fixture.agents_need_no_approval().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (outside, passkey) = (SignedInBy::OutsideLogin(a.outside), SignedInBy::Passkey);
        make_owner(&fixture, a, &a.shared).await;
        let owner = inside(&fixture, a, &a.admin, &[outside, passkey]).await;
        sets(&fixture, &owner, &only(&[&a.admin])).await.unwrap();

        let owner = inside(&fixture, a, &a.admin, &[passkey]).await;
        assert!(matches!(owner.through(), Through::Session { .. }));
        let is = sets(&fixture, &owner, &only(&[&a.admin, &a.shared])).await;
        assert_eq!(is.unwrap().owners_with_passkey.len(), 2);
        let without = sets(&fixture, &owner, &only(&[&a.shared])).await;
        assert_eq!(without, refused(OnlyOutside::NameYourself));
        // What is no way to sign in changes without a word about them.
        let sooner = RulesChange {
            longest_hours: Some(8),
            ..RulesChange::default()
        };
        let operator = Acting::operator(a.organization);
        let is = sets(&fixture, &operator, &sooner).await.unwrap();
        assert_eq!(is.owners_with_passkey.len(), 2);

        let open = RulesChange {
            methods: Some([Method::OutsideLogin, Method::Passkey].into()),
            ..RulesChange::default()
        };
        let (key, _) = agent(store, a, "all", [7; 32]).await;
        crate::approvals::waits(sets(&fixture, &key, &open).await);
        let is = sets(&fixture, &owner, &open).await.unwrap();
        assert!(is.owners_with_passkey.is_empty());
        assert_eq!(lacks(&fixture, a, &a.member, passkey).await, None);
        let stored = format!(
            "SELECT (rules ? 'owners_with_passkey')::text FROM organizations WHERE id = '{}'",
            a.organization
        );
        assert_eq!(fixture.database.value(stored).await, "false");

        // Turning the login off does the same.
        let owner = inside(&fixture, a, &a.admin, &[outside, passkey]).await;
        sets(&fixture, &owner, &only(&[&a.admin])).await.unwrap();
        let off = store.turn_off_outside_login(&owner, a.outside.id, &[], now());
        assert!(!off.await.unwrap().on);
        let is = store.sign_in_rules(&operator).await.unwrap().rules;
        assert!(is.owners_with_passkey.is_empty() && !is.take_only_outside());
    }

    /// Who comes by the login gets in, whatever else they have.
    #[tokio::test]
    async fn the_count_says_who_never_came_by_it() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let both = [SignedInBy::OutsideLogin(a.outside), SignedInBy::Passkey];
        let owner = inside(&fixture, a, &a.admin, &both).await;
        let change = only(&[&a.admin]);
        let touches = store.weigh_rules(&owner, None, &change, now()).await;
        let touches = touches.unwrap();
        let asked = touches.people - touches.joined_lately - touches.address_not_said;
        assert_eq!((touches.then.ready, touches.then.no_way), (1, asked - 1));
        assert_eq!(touches.worse.no_way, touches.now.ready - 1);
    }
}
