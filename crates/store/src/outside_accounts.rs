//! The accounts that somebody here is known by at another server, for whoever may change the organization: which there
//! are, and removing one that was somebody else's all along. Somebody's own are theirs to take off
//! ([`crate::outside_people`]).

use hallkeep_core::{
    Acting, Actor, Event, MemberAccount, MembershipId, Named, NotAllowed, OutsideLoginFailure,
    OutsideLoginId, Permission, PersonId, Thing,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::called::Called;
use crate::manage::missing;
use crate::scope::{InOrganization, Tx};
use crate::sessions::hold;
use crate::tokens::Ended;
use crate::{Result, Store};

/// Read while the person's scope is set beside the organization's: the organization by itself sees no account.
const ACCOUNTS: &str =
    "SELECT p.id, p.login_id, p.login_removed, l.title::text AS title, p.issuer, p.address, p.connected_at
    FROM outside_people p
    LEFT JOIN outside_logins l ON l.organization_id = p.organization_id AND l.id = p.login_id
    WHERE p.organization_id = $1 AND p.person_id = $2 ORDER BY p.connected_at, p.id";

fn account(row: &PgRow) -> Result<MemberAccount> {
    let login: Option<Uuid> = row.try_get("login_id")?;
    let title: Option<Called> = row.try_get("title")?;
    Ok(MemberAccount {
        id: row.try_get("id")?,
        login: login.zip(title).map(|(id, Called(name))| Named {
            id: OutsideLoginId::from_uuid(id),
            name,
        }),
        login_removed: row.try_get("login_removed")?,
        issuer: row.try_get("issuer")?,
        address: row.try_get("address")?,
        connected_at: row.try_get("connected_at")?,
    })
}

impl Store {
    pub(crate) async fn accounts_of(
        &self,
        by: &Acting,
        member: MembershipId,
    ) -> Result<Vec<MemberAccount>> {
        if !by.may(Permission::ChangeOrganization) {
            return Err(NotAllowed::Permission.into());
        }
        self.read_one_moment(by, |mut tx| async move {
            let (_, person) = tx.account_holder(member).await?;
            let accounts = tx.accounts_beside(person).await?;
            Ok((tx, accounts))
        })
        .await
    }

    pub(crate) async fn remove_account(
        &self,
        by: &Acting,
        member: MembershipId,
        id: Uuid,
        now: OffsetDateTime,
    ) -> Result<MemberAccount> {
        let permission = Permission::ChangeOrganization;
        self.take_away(by, permission, |mut tx, own| async move {
            let (name, person) = tx.account_holder(member).await?;
            // An agent that somebody added is another one, and waits for a yes.
            if matches!(by.actor(), Actor::Person(one) if one == member) {
                return Err(OutsideLoginFailure::OwnAccount.into());
            }
            let whom = tx.member(member).await?;
            let held = whom.ok_or_else(|| missing(Thing::Person))?.held;
            if held.iter().any(|role| *role > own.role()) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            // Whoever is coming in by it at this moment is in before this and signed out by it, or stays out.
            tx.ask_as(person, hold(person)).await?;
            let accounts = tx.accounts_beside(person).await?;
            let is = accounts.into_iter().find(|one| one.id == id);
            let is = is.ok_or(OutsideLoginFailure::NoSuchAccount)?;
            tx.release(person, member, &is, now).await?;
            let event = Event::OutsideAccountRemoved {
                member: name,
                login: is.login.clone(),
            };
            tx.record(by.actor(), &event).await?;
            // The sessions that came by it are over, and what rests on them with them.
            Ok((tx, is, Ended::by_the_database()))
        })
        .await
    }
}

impl Tx<InOrganization> {
    /// Somebody who belongs here, by the name of their place and as the person.
    async fn account_holder(
        &mut self,
        member: MembershipId,
    ) -> Result<(Named<MembershipId>, PersonId)> {
        let row = sqlx::query(
            "SELECT person_id, coalesce(name::text, '') AS name FROM memberships
            WHERE organization_id = $1 AND id = $2 AND ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .fetch_optional(self.connection())
        .await?
        .ok_or_else(|| missing(Thing::Person))?;
        let Called(name) = row.try_get("name")?;
        let name = Named { id: member, name };
        Ok((name, PersonId::from_uuid(row.try_get("person_id")?)))
    }

    async fn accounts_beside(&mut self, person: PersonId) -> Result<Vec<MemberAccount>> {
        sqlx::query("SELECT set_config('hallkeep.person', $1, true)")
            .bind(person.as_uuid().to_string())
            .execute(self.connection())
            .await?;
        let rows = sqlx::query(ACCOUNTS)
            .bind(self.organization())
            .bind(person.as_uuid())
            .fetch_all(self.connection())
            .await;
        let returned = self.come_back().await;
        let rows = rows?;
        returned?;
        rows.iter().map(account).collect()
    }

    /// The row goes, and whoever signed in by the account as this person is out: it may have been somebody else.
    async fn release(
        &mut self,
        person: PersonId,
        member: MembershipId,
        is: &MemberAccount,
        now: OffsetDateTime,
    ) -> Result<()> {
        sqlx::query("SELECT set_config('hallkeep.person', $1, true)")
            .bind(person.as_uuid().to_string())
            .execute(self.connection())
            .await?;
        let gone = sqlx::query("DELETE FROM outside_people WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(is.id)
            .execute(self.connection())
            .await;
        let returned = self.come_back().await;
        let gone = gone?;
        returned?;
        if gone.rows_affected() != 1 {
            return Err(OutsideLoginFailure::NoSuchAccount.into());
        }
        self.visit(person).await?;
        // What they were halfway in by counts no more, nor does an app that outlasts signing out: ADR 0007.
        let ended = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "UPDATE people SET means_version = means_version + 1 WHERE id = '{0}';
            SELECT end_admissions_of('{0}', '{member}')",
            person.as_uuid()
        )))
        .execute(self.connection())
        .await;
        let returned = self.come_back().await;
        ended?;
        returned?;
        let Some(login) = &is.login else {
            // Whoever took it off signed out everywhere else by that.
            return Ok(());
        };
        self.visit(person).await?;
        let ended = sqlx::query(
            "UPDATE sessions SET revoked_at = $3 WHERE person_id = $1 AND revoked_at IS NULL
                AND id = ANY (ARRAY(
                    SELECT session_id FROM session_proofs WHERE person_id = $1 AND outside_login_id = $2))",
        )
        .bind(person.as_uuid())
        .bind(login.id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await;
        let returned = self.come_back().await;
        ended?;
        returned
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        Failure, JustShown, Means, MeansChange, OutsideLogins, OutsidePeople, Risk, Sessions,
        SignInRefusal, SignedInBy, decide_fully_signed_in,
    };

    use super::*;
    use crate::approvals::waits;
    use crate::manage::tests::{agent, inside};
    use crate::outside_people::tests::{account as account_there, connects};
    use crate::outside_switch::tests::{begin, connect, make_owner, number};
    use crate::testing::Fixture;

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn failed<T>(why: OutsideLoginFailure) -> Result<T> {
        Err(Failure::OutsideLogin(why).into())
    }

    async fn rows(fixture: &Fixture) -> i64 {
        number(fixture, "SELECT count(*) FROM outside_people").await
    }

    /// Their session came by the login.
    async fn came_in(fixture: &Fixture, person: PersonId, session: Uuid, login: OutsideLoginId) {
        let sql = format!(
            "INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
                outside_login_id, outside_edition)
            SELECT gen_random_uuid(), '{session}', '{}', 'outside_login', organization_id, now(), login_id, edition
            FROM outside_editions WHERE login_id = '{login}'",
            person.as_uuid()
        );
        fixture.database.run(sql).await;
    }

    #[tokio::test]
    async fn one_that_was_somebody_elses_belongs_to_nobody_and_whoever_came_by_it_is_out() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        connect(&fixture, a, &a.member, a.outside).await;
        connect(&fixture, &fixture.b, &fixture.b.shared, fixture.b.outside).await;
        came_in(
            &fixture,
            a.member.person,
            a.member.session.as_uuid(),
            a.outside.id,
        )
        .await;
        let had = store
            .outside_accounts_of(&by, a.member.membership)
            .await
            .unwrap();
        assert_eq!(had.len(), 1);
        assert_eq!(
            had[0].login.as_ref().map(|login| login.id),
            Some(a.outside.id)
        );
        // Of somebody elsewhere, nothing is seen or taken.
        let theirs = store
            .outside_accounts_of(&by, fixture.b.shared.membership)
            .await;
        assert!(theirs.is_err());
        let gone = store
            .remove_outside_account(&by, a.member.membership, had[0].id, now())
            .await
            .unwrap();
        assert_eq!(gone, had[0]);
        assert_eq!(
            rows(&fixture).await,
            1,
            "that of the other organization stays"
        );
        let ended = format!(
            "SELECT count(*) FROM sessions WHERE id = '{}' AND revoked_at IS NOT NULL",
            a.member.session.as_uuid()
        );
        assert_eq!(number(&fixture, &ended).await, 1);
        let again = store
            .remove_outside_account(&by, a.member.membership, had[0].id, now())
            .await;
        assert_eq!(again, failed(OutsideLoginFailure::NoSuchAccount));
    }

    /// One that they took off stays written down to them, and holds the account all the same: it can be removed.
    #[tokio::test]
    async fn one_that_is_taken_off_is_listed_and_removed_too() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        connect(&fixture, a, &a.member, a.outside).await;
        fixture
            .database
            .run("UPDATE outside_people SET login_id = NULL")
            .await;
        let had = store
            .outside_accounts_of(&by, a.member.membership)
            .await
            .unwrap();
        assert_eq!((had.len(), had[0].login.clone()), (1, None));
        assert!(!had[0].login_removed, "they took it off");
        let gone = store
            .remove_outside_account(&by, a.member.membership, had[0].id, now())
            .await;
        assert!(gone.is_ok());
        assert_eq!(rows(&fixture).await, 0);
    }

    /// Whoever reads them is told why one has no login: nobody took it off where the login was removed.
    #[tokio::test]
    async fn one_whose_login_was_removed_says_so() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let owner = Acting::operator(a.organization);
        connect(&fixture, a, &a.member, a.outside).await;
        // While it is open to an app's customers it is not removed.
        fixture.database.run("DELETE FROM customer_logins").await;
        let off = store.turn_off_outside_login(&owner, a.outside.id, &[], now());
        assert!(!off.await.unwrap().on);
        store
            .remove_outside_login(&owner, a.outside.id, None)
            .await
            .unwrap();
        let had = store
            .outside_accounts_of(&by, a.member.membership)
            .await
            .unwrap();
        assert_eq!((had[0].login.clone(), had[0].login_removed), (None, true));
    }

    #[tokio::test]
    async fn not_their_own_not_an_owners_unless_by_an_owner_and_not_of_whoever_was_ended() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        for member in [&a.admin, &a.member, &a.ended] {
            connect(&fixture, a, member, a.outside).await;
        }
        let id_of = async |member: MembershipId| -> Uuid {
            let sql = format!(
                "SELECT o.id FROM outside_people o JOIN memberships m USING (organization_id, person_id)
                WHERE m.id = '{member}'"
            );
            let mut db = fixture.database.superuser().await;
            let id = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .fetch_one(&mut db)
                .await;
            fixture.database.keep(db).await;
            id.unwrap()
        };
        let remove = async |by: &Acting, member: MembershipId| {
            let id = id_of(member).await;
            let done = store.remove_outside_account(by, member, id, now()).await;
            done.map(drop)
        };
        assert_eq!(
            remove(&admin, a.admin.membership).await,
            failed(OutsideLoginFailure::OwnAccount)
        );
        assert_eq!(
            remove(&admin, a.ended.membership).await,
            Err(missing(Thing::Person))
        );
        make_owner(&fixture, a, &a.member).await;
        assert_eq!(
            remove(&admin, a.member.membership).await,
            Err(NotAllowed::AboveOwnRole.into())
        );
        let member = inside(store, a, &a.shared).await;
        assert_eq!(
            remove(&member, a.admin.membership).await,
            Err(NotAllowed::Permission.into())
        );
        assert_eq!(rows(&fixture).await, 3);
        let operator = Acting::operator(a.organization);
        assert_eq!(remove(&operator, a.member.membership).await, Ok(()));
    }

    #[tokio::test]
    async fn whoever_is_halfway_in_by_it_stays_out() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        connects(store, &a.member, a.outside, "0042").await;
        let known = store
            .person_of_account(a.outside, &account_there("0042"), now())
            .await;
        let (person, version) = known.unwrap().unwrap();
        let member = a.member.membership;
        let had = store.outside_accounts_of(&by, member).await.unwrap();
        store
            .remove_outside_account(&by, member, had[0].id, now())
            .await
            .unwrap();
        let shown = JustShown::new(SignedInBy::OutsideLogin(a.outside), version);
        let came = store.start_session(person, shown, [77; 32], now()).await;
        assert_eq!(
            came.unwrap().map(drop),
            Err(SignInRefusal::OutsideLoginChanged)
        );
    }

    /// What an app keeps working with while nobody is there was given to whoever came in, so it ends too.
    #[tokio::test]
    async fn what_outlasts_signing_out_of_an_app_ends_with_it() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        connect(&fixture, a, &a.member, a.outside).await;
        let admission = format!(
            "SELECT count(*) FROM admissions WHERE membership_id = '{}' AND ended_at IS NULL",
            a.member.membership
        );
        assert!(number(&fixture, &admission).await > 0);
        let member = a.member.membership;
        let had = store.outside_accounts_of(&by, member).await.unwrap();
        store
            .remove_outside_account(&by, member, had[0].id, now())
            .await
            .unwrap();
        assert_eq!(number(&fixture, &admission).await, 0);
    }

    /// Whether an admin removes it or they take it off, the sign-ins that end are those to the apps of its
    /// organization: not those of the same person elsewhere.
    #[tokio::test]
    async fn an_account_that_goes_ends_the_apps_of_its_organization_alone() {
        for taken_off in [false, true] {
            let fixture = begin().await;
            let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
            connect(&fixture, a, &a.shared, a.outside).await;
            let open = async |member: MembershipId| {
                let open = format!(
                    "SELECT count(*) FROM admissions WHERE membership_id = '{member}' AND ended_at IS NULL"
                );
                number(&fixture, &open).await
            };
            let elsewhere = open(b.shared.membership).await;
            assert!(open(a.shared.membership).await > 0 && elsewhere > 0);

            let person = a.shared.person;
            let id = store.own_accounts(person).await.unwrap()[0].id;
            if taken_off {
                let by = decide_fully_signed_in(store, person, a.shared.session, now()).await;
                let off = MeansChange::TakeAccountOff { id };
                let by = by.unwrap().unwrap();
                store.change_means(&by, &off, now()).await.unwrap();
            } else {
                let by = inside(store, a, &a.admin).await;
                let removed = store.remove_outside_account(&by, a.shared.membership, id, now());
                removed.await.unwrap();
            }
            assert_eq!(open(a.shared.membership).await, 0, "{taken_off}");
            assert_eq!(open(b.shared.membership).await, elsewhere, "{taken_off}");
        }
    }

    /// Whatever the organization lets its agents do: it is somebody's way in, and frees an account for another.
    #[tokio::test]
    async fn an_agent_waits_for_a_yes() {
        let fixture = begin().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, _) = agent(store, a, "helper", [7; 32]).await;
        let anything = "UPDATE organizations SET agents_need_approval = false";
        fixture.database.run(anything).await;
        connect(&fixture, a, &a.member, a.outside).await;
        let had = store
            .outside_accounts_of(&by, a.member.membership)
            .await
            .unwrap();
        let asked = store
            .remove_outside_account(&by, a.member.membership, had[0].id, now())
            .await;
        assert!(waits(asked).risks.contains(&Risk::ChangesWhoIsWho));
        assert_eq!(rows(&fixture).await, 1);
    }
}
