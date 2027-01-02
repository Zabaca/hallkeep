//! Who should have an account in an app and does not, or the other way round, and what came of looking after it
//! (ticket 33).
//!
//! Nothing that happens here may be lost, also when it happens in the middle of the work on it. So whatever changes
//! who can open an app queues a look at it, each time anew, and that look counts up `wanted` for each who differs
//! before it queues them. Work on one person ends in the same transaction in which `wanted` is read once more.
//!
//! Whoever locks somebody's row in `app_accounts` and their job locks the row first, and of several rows those of
//! the smaller membership.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hallkeep_core::provisioning::{
    AccountThere, Found, KnownAccount, MADE_LATE, NotTheirs, OwnConnection, ProvisioningFailure,
    Settled, ShouldBe, Side, State, StillUsed, ToSettle, compared, is_one_place,
};
use hallkeep_core::{
    AccountDid, Actor, AppId, Event, GIVEN_UP_AFTER, Job, MembershipId, Mention, Named,
    OrganizationId, PersonId, Role,
};
use serde_json::{Value, json};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::name_in;
use crate::error::Result;
use crate::jobs::attempts;
use crate::manage::each;
use crate::scope::{Anywhere, AsOneWhoStillHas, InOrganization, System, Tx};

/// How many of the accounts that are known are asked for after a new token. When the app has none of those that
/// were seen last, it is another one.
const ASKED_FOR: i64 = 100;

/// Whose question, or yes, is about one of these accounts, whether by itself or as one of several. It is how `Waits` of the
/// crate `scim` is written: nothing in it but an account has an `id`.
macro_rules! waits_about {
    ($ids:literal) => {
        concat!(
            "(waits IS NOT NULL AND (jsonb_path_exists(waits, '$.**.id ? (@ == $ids[*])',
                    jsonb_build_object('ids', ",
            $ids,
            "::text[]))
                OR jsonb_path_exists(waits, '$.**.several_accounts[*] ? (@ == $ids[*])',
                    jsonb_build_object('ids', ",
            $ids,
            "::text[]))))"
        )
    };
}
pub(crate) use waits_about;

/// When today the list of the app `app_id` is looked at: between 0 and 6 UTC.
macro_rules! tonight {
    () => {
        "date_trunc('day', now(), 'UTC')
            + make_interval(secs => (hashtextextended(app_id::text, 0) & 2147483647) % 21600)"
    };
}

/// Whether something that is written down changes who can open an app, or what an app is told of somebody.
fn is_followed(event: &Event) -> bool {
    matches!(
        event,
        Event::AccessGiven { .. }
            | Event::AccessTaken { .. }
            | Event::GroupMemberAdded { .. }
            | Event::GroupMemberRemoved { .. }
            | Event::GroupRemoved { .. }
            | Event::MembershipEnded { .. }
            | Event::InvitationAccepted { .. }
            | Event::AddressVouched { .. }
            | Event::AppRoleRemoved { .. }
            | Event::AppClosedTo { .. }
            | Event::AppOffered { .. }
            | Event::AppOfferAnswered { .. }
            | Event::MemberChanged { .. }
            // All that waited ended with it, also what looks each hour.
            | Event::OrganizationBroughtBack { .. }
    )
}

impl<S> Tx<S> {
    /// Queues a look at who can open each app of the organization that is connected, or this one. `changed` is
    /// somebody whom it calls otherwise from now on, or shows with another address.
    ///
    /// Each time anew, because one that is under way may have passed by what happens only now. Whichever begins
    /// first does for all that wait.
    pub(crate) async fn begin_finds(
        &mut self,
        organization: Uuid,
        app: Option<AppId>,
        changed: Option<MembershipId>,
    ) -> Result<()> {
        let changed = each(changed.as_slice(), |one| one.as_uuid());
        sqlx::query(
            "INSERT INTO jobs (id, organization_id, kind, app_id, data, key)
            SELECT gen_random_uuid(), organization_id, 'find_accounts', app_id, $3,
                'find_accounts ' || gen_random_uuid()
            FROM provisioning WHERE organization_id = $1 AND ($2::uuid IS NULL OR app_id = $2)",
        )
        .bind(organization)
        .bind(app.map(AppId::as_uuid))
        .bind(json!({ "changed": changed }))
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

/// That a membership `m` has an app `o`, by itself or by a group. Of whoever is known by nothing but these addresses, $4,
/// it counts only where the owner of the app knows one of them to be theirs already: the app was told it, through
/// whichever organization, since it knows them by one id. Or the organization was made for the app, shows it, and they
/// said there that it is theirs. Of any other address nothing is said, because whoever may write into an account of
/// the app would learn from it who else has the app (ADR 0002).
macro_rules! has_it {
    () => {
        "EXISTS (SELECT FROM access g
            WHERE g.organization_id = m.organization_id AND g.app_id = o.app_id
                AND (g.membership_id = m.id OR g.group_id IN (SELECT i.group_id FROM group_members i
                    WHERE i.organization_id = m.organization_id AND i.membership_id = m.id)))
        AND ($4::text[] IS NULL
            OR EXISTS (SELECT FROM told_addresses t WHERE t.person_id = m.person_id AND t.app_id = o.app_id
                AND t.address IN (SELECT told_address(o.app_id, one) FROM unnest($4) one))
            OR o.made_for_app AND m.address_said AND m.address_key = ANY ($4)
                AND EXISTS (SELECT FROM person_emails e WHERE e.person_id = m.person_id
                    AND e.verified_at IS NOT NULL AND e.address_key = m.address_key))"
    };
}

impl Tx<AsOneWhoStillHas> {
    /// Which of the organization's apps at this place the person has: this one, through another organization, which can have
    /// been made for the app, and any other one in any way. It is read as the person, who sees all that they belong to, and
    /// no more than the yes or no may be told (ADR 0002). That the app is turned off for now changes nothing, and neither
    /// does that the other organization has ended, until it is removed.
    ///
    /// Of another organization's own app nothing is asked, whatever it is connected to.
    async fn apps_there(&mut self, at: &Place<'_>) -> Result<Vec<Uuid>> {
        let apps = sqlx::query_scalar(concat!(
            "SELECT DISTINCT o.app_id FROM memberships m
                JOIN app_organizations o ON o.served_organization_id = m.organization_id
                WHERE m.person_id = $1 AND m.ended_at IS NULL AND o.organization_id = $2
                    AND (o.app_id = $3 AND m.organization_id <> $2 OR o.app_id = ANY ($5)) AND ",
            has_it!()
        ))
        .bind(self.person())
        .bind(at.owner.as_uuid())
        .bind(at.app.as_uuid())
        .bind(at.told)
        .bind(Vec::from_iter(at.others.keys()))
        .fetch_all(self.connection())
        .await?;
        Ok(apps)
    }
}

/// The app's own id of each account that is known, by whose it is.
type Known = HashMap<Uuid, String>;

/// Where an app has somebody's account.
#[derive(Clone, Copy)]
struct Place<'a> {
    owner: OrganizationId,
    app: AppId,
    /// Every other app of the organization that is connected to the same place.
    others: &'a BTreeMap<Uuid, Known>,
    /// The addresses in the account, where nothing else says whose it is.
    told: Option<&'a [String]>,
}

impl Tx<Anywhere> {
    /// Whether each of these people has the app without the organization, or another one of its apps that leads to the same
    /// account. With each comes the app's own id of the account: one that is known by another id over there is another one,
    /// and does not count. No more than the answer may be told.
    ///
    /// Each person is asked about in their own scope.
    async fn still_have(
        self,
        at: Place<'_>,
        all: &[(PersonId, Option<&str>)],
    ) -> Result<(Self, Vec<bool>)> {
        let mut now = self;
        let mut still_have = Vec::with_capacity(all.len());
        for (person, id) in all {
            let mut theirs = now.for_who_still_has(*person).await?;
            let apps = theirs.apps_there(&at).await?;
            now = theirs.anywhere();
            let is_same = |app: &Uuid| {
                let there = at.others.get(app);
                let there = there.and_then(|known| known.get(&person.as_uuid()));
                id.zip(there).is_none_or(|(one, other)| one == other)
            };
            still_have.push(apps.iter().any(is_same));
        }
        Ok((now, still_have))
    }
}

impl Tx<InOrganization> {
    /// Whether each of these members still uses their account in the app without this organization, whether or not they can
    /// open it here.
    pub(crate) async fn who_has_without(
        mut self,
        app: AppId,
        members: &[MembershipId],
    ) -> Result<(Self, Vec<(MembershipId, StillUsed)>)> {
        if members.is_empty() {
            return Ok((self, Vec::new()));
        }
        let owner = OrganizationId::from_uuid(self.organization());
        let people: Vec<(Uuid, Uuid, Option<String>)> = sqlx::query_as(
            "SELECT m.id, m.person_id, k.account_id FROM memberships m
            LEFT JOIN app_accounts k ON k.organization_id = $1 AND k.app_id = $3 AND k.membership_id = m.id
            WHERE m.organization_id = $1 AND m.id = ANY ($2) ORDER BY m.id",
        )
        .bind(self.organization())
        .bind(each(members, |one| one.as_uuid()))
        .bind(app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let with = self.own_connection(app).await?;
        let whom: Vec<_> = people.iter().map(|(_, person, _)| *person).collect();
        let others = self.others_there(app, with.as_ref(), &whom).await?;
        let at = Place {
            owner,
            app,
            others: &others,
            told: None,
        };
        // Whether somebody outside uses the same workspace is not looked for. A person says it, of the connection.
        let nobody_said = with.as_ref().is_some_and(|with| !with.own_workspace);
        let mut not_said_of = BTreeSet::new();
        if with.is_some_and(|with| with.own_workspace && !with.said_by_owner) {
            let roles = self.highest_of_each(members).await?;
            let owners = roles.into_iter().filter(|(_, role)| *role == Role::Owner);
            not_said_of.extend(owners.map(|(id, _)| id));
        }
        let all: Vec<_> = people
            .iter()
            .map(|(_, person, id)| (PersonId::from_uuid(*person), id.as_deref()))
            .collect();
        let (now, still_have) = self.anywhere().still_have(at, &all).await?;
        let members = people.iter().map(|(id, ..)| MembershipId::from_uuid(*id));
        let is_used = |(id, has)| match has {
            true => (id, StillUsed::Yes),
            false if nobody_said || not_said_of.contains(&id) => (id, StillUsed::Perhaps),
            false => (id, StillUsed::No),
        };
        let have = members.zip(still_have).map(is_used).collect();
        Ok((now.in_organization(owner).await?, have))
    }

    /// Every other app of the organization that is connected to the same place, with which account of these people is known
    /// there.
    async fn others_there(
        &mut self,
        app: AppId,
        with: Option<&OwnConnection>,
        people: &[Uuid],
    ) -> Result<BTreeMap<Uuid, Known>> {
        let Some(with) = with else {
            return Ok(BTreeMap::new());
        };
        let others: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT app_id, address FROM provisioning WHERE organization_id = $1 AND app_id <> $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let others = others.into_iter();
        let there = others.filter(|(_, other)| is_one_place(&with.connection.address, other));
        let mut there: BTreeMap<_, _> = there.map(|(app, _)| (app, Known::new())).collect();
        if there.is_empty() {
            return Ok(there);
        }
        let known: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
            "SELECT k.app_id, m.person_id, k.account_id FROM app_accounts k
                JOIN memberships m ON m.organization_id = $1 AND m.id = k.membership_id
            WHERE k.organization_id = $1 AND k.app_id = ANY ($2) AND k.account_id IS NOT NULL
                AND m.person_id = ANY ($3)",
        )
        .bind(self.organization())
        .bind(Vec::from_iter(there.keys()))
        .bind(people)
        .fetch_all(self.connection())
        .await?;
        for (app, person, id) in known {
            there.entry(app).or_default().insert(person, id);
        }
        Ok(there)
    }

    /// Whether somebody has the app without this organization who has to do with an account in it: one of these members, or
    /// whoever one of these addresses belongs to, as far as the app was told so. `own` is whose account it is to be, whose own
    /// addresses are in it by right. They need not belong here, and what is told is no more than this.
    ///
    /// The app is told no address that is not in here as [`compared`] has it.
    pub(crate) async fn still_used_by_others(
        self,
        app: AppId,
        own: MembershipId,
        members: &[MembershipId],
        account: &AccountThere<'_>,
    ) -> Result<(Self, StillUsed)> {
        let (tx, still_have) = self.who_has_without(app, members).await?;
        let of_members = still_have.into_iter().map(|(_, is)| is).max();
        let of_members = of_members.unwrap_or(StillUsed::No);
        tx.or_used_by_an_address(app, own, of_members, account)
            .await
    }

    /// The same where it is known of the members already ([`Self::who_has_without`]), who can be asked about at once for many
    /// accounts.
    pub(crate) async fn or_used_by_an_address(
        self,
        app: AppId,
        own: MembershipId,
        of_members: StillUsed,
        account: &AccountThere<'_>,
    ) -> Result<(Self, StillUsed)> {
        let owner = OrganizationId::from_uuid(self.organization());
        let mut tx = self;
        if of_members == StillUsed::Yes {
            return Ok((tx, StillUsed::Yes));
        }
        let addresses = account.addresses.iter();
        let addresses: Vec<_> = addresses.filter_map(|one| compared(one)).collect();
        if addresses.is_empty() {
            return Ok((tx, of_members));
        }
        let (own, made_at): (Uuid, Option<OffsetDateTime>) = sqlx::query_as(
            "SELECT person_id, (SELECT made_at FROM app_accounts
                WHERE organization_id = $1 AND app_id = $3 AND membership_id = $2 AND made_id = $4)
            FROM memberships WHERE organization_id = $1 AND id = $2",
        )
        .bind(tx.organization())
        .bind(own.as_uuid())
        .bind(app.as_uuid())
        .bind(account.id)
        .fetch_one(tx.connection())
        .await?;
        let with = tx.own_connection(app).await?;
        let others_there = tx.others_there(app, with.as_ref(), &[]).await?;
        let at = Place {
            owner,
            app,
            others: &others_there,
            told: None,
        };
        let apps: Vec<_> = others_there
            .keys()
            .copied()
            .chain([app.as_uuid()])
            .collect();
        let has_customers: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM app_organizations
                WHERE organization_id = $1 AND app_id = ANY ($2) AND made_for_app)",
        )
        .bind(tx.organization())
        .bind(&apps)
        .fetch_one(tx.connection())
        .await?;
        let mut finding = tx.enter(System::FindPerson).await?;
        // Whom an app was told of may have taken the address out since.
        let mut people: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT t.person_id FROM unnest($1::uuid[]) app CROSS JOIN unnest($2) one
                JOIN told_addresses t ON t.app_id = app AND t.address = told_address(app, one)
            WHERE t.person_id <> $3 ORDER BY person_id",
        )
        .bind(apps)
        .bind(&addresses)
        .bind(own)
        .fetch_all(finding.connection())
        .await?;
        let whose: Vec<(String, Option<Uuid>, Option<OffsetDateTime>)> = sqlx::query_as(
            "SELECT one, e.person_id, e.verified_at FROM unnest($1) one
                LEFT JOIN person_emails e ON e.verified_at IS NOT NULL AND e.address_key = one",
        )
        .bind(&addresses)
        .fetch_all(finding.connection())
        .await?;
        if has_customers {
            // Somebody is asked about for each address, also where nobody has it, so that the answer takes as long
            // (ADR 0002).
            let holder = |(_, one, _): &(_, Option<Uuid>, _)| {
                let one = one.filter(|one| *one != own);
                one.unwrap_or_else(|| PersonId::new().as_uuid())
            };
            people.extend(whose.iter().map(holder));
        }
        // An address goes from one person to the next, and back. What the app was told of whoever had it before says nothing
        // of an account that was made for this one, as long as the address has been theirs ever since: whatever takes it
        // from them empties `verified_at`.
        let whose = whose.into_iter();
        let (own_ones, others): (Vec<_>, Vec<_>) = whose.partition(|(_, one, _)| *one == Some(own));
        let since_made =
            |since: Option<_>| made_at.zip(since).is_some_and(|(at, since)| since <= at);
        let own_ones = own_ones
            .into_iter()
            .filter(|(.., since)| !since_made(*since));
        let addresses_of =
            |all: Vec<(String, _, _)>| all.into_iter().map(|(one, ..)| one).collect::<Vec<_>>();
        let mut found = of_members;
        let mut now = finding.anywhere();
        for (told, so) in [
            (addresses_of(own_ones.collect()), StillUsed::Unsure),
            (addresses_of(others), StillUsed::Yes),
        ] {
            let at = Place {
                told: Some(&told),
                ..at
            };
            let people = people.iter().filter(|_| !told.is_empty());
            let all: Vec<_> = people
                .map(|one| (PersonId::from_uuid(*one), None))
                .collect();
            let (back, still_have) = now.still_have(at, &all).await?;
            now = back;
            if still_have.contains(&true) {
                found = found.max(so);
            }
        }
        Ok((now.in_organization(owner).await?, found))
    }

    /// Whatever is written down as done here is followed in the apps. It is once for all that one transaction
    /// does, but for each whose name or address is another one.
    pub(crate) async fn follow(&mut self, event: &Event) -> Result<()> {
        if !is_followed(event) {
            return Ok(());
        }
        let own = self.organization();
        if let Event::MemberChanged { member, .. } = event {
            return self.begin_finds(own, None, Some(member.id)).await;
        }
        if self.followed != Some(own) {
            self.begin_finds(own, None, None).await?;
            self.followed = Some(own);
        }
        Ok(())
    }

    /// Queues the look at the whole list for the next night, of an app that is on: between 0 and 6 UTC, and for each app at a
    /// moment of its own, so that they do not all come at once.
    async fn look_at_night(&mut self, app: AppId) -> Result<()> {
        sqlx::query(concat!(
            "INSERT INTO jobs (id, organization_id, kind, app_id, key, next_at)
            SELECT gen_random_uuid(), organization_id, 'read_accounts', app_id,
                concat_ws(' ', 'read_accounts', app_id, 'each night'),
                CASE WHEN tonight > now() THEN tonight ELSE tonight + interval '1 day' END
            FROM provisioning, LATERAL (SELECT ",
            tonight!(),
            " AS tonight) AS night
            WHERE organization_id = $1 AND app_id = $2 AND agreed_at IS NOT NULL AND stopped IS NULL
            ON CONFLICT DO NOTHING"
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The person's row, as long as nobody else changes it. None when nothing is known of them, or the app is
    /// not connected any more.
    async fn hold_wanted(&mut self, app: AppId, member: MembershipId) -> Result<Option<i64>> {
        let wanted = sqlx::query_scalar(
            "SELECT wanted FROM app_accounts
            WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3 FOR UPDATE",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(wanted)
    }

    /// The same as [`Store::to_settle`], in a transaction that goes on.
    pub(crate) async fn read_to_settle(
        mut self,
        app: AppId,
        member: MembershipId,
    ) -> Result<(Self, Option<ToSettle>)> {
        let owner = OrganizationId::from_uuid(self.organization());
        // What happens after this is counted, so it is read first.
        let row = sqlx::query(
            "SELECT wanted, account_id, known_as, other_id, not_theirs, unsure_since, only_off,
                waits::text, clock_timestamp() AS read_at
            FROM app_accounts WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let with = self.own_connection(app).await?;
        let (Some(row), Some(with)) = (row, with) else {
            return Ok((self, None));
        };
        let (person, shown, has): (Uuid, String, bool) = sqlx::query_as(
            "SELECT m.person_id, m.address::text, m.ended_at IS NULL
                AND EXISTS (SELECT FROM app_organizations s
                    WHERE s.app_id = $2 AND s.served_organization_id = $1)
                AND EXISTS (SELECT FROM access g WHERE g.organization_id = $1 AND g.app_id = $2
                    AND (g.membership_id = m.id OR g.group_id IN (
                        SELECT i.group_id FROM group_members i
                        WHERE i.organization_id = $1 AND i.membership_id = m.id)))
            FROM memberships m WHERE m.organization_id = $1 AND m.id = $3",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let person = PersonId::from_uuid(person);
        let should = if has {
            let mut theirs = self.as_person(person).await?;
            let profile = theirs.profile(owner, Some(app), Some(owner)).await?;
            self = theirs.in_organization(owner).await?;
            ShouldBe::Have(profile)
        } else {
            let id: Option<String> = row.try_get("account_id")?;
            let others = self
                .others_there(app, Some(&with), &[person.as_uuid()])
                .await?;
            let at = Place {
                owner,
                app,
                others: &others,
                told: None,
            };
            let theirs = [(person, id.as_deref())];
            let (now, still_have) = self.anywhere().still_have(at, &theirs).await?;
            self = now.in_organization(owner).await?;
            if still_have.contains(&true) {
                ShouldBe::Stays
            } else {
                ShouldBe::HaveNone
            }
        };
        let had = sqlx::query_scalar(
            "SELECT account_id FROM accounts_once_known
            WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3 ORDER BY account_id",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let found = ToSettle {
            with,
            should,
            known: known_account(&row, member)?,
            had,
            shown,
            unsure_since: row.try_get("unsure_since")?,
            waits: row.try_get("waits")?,
            only_off: row.try_get("only_off")?,
            wanted: row.try_get("wanted")?,
            read_at: row.try_get("read_at")?,
        };
        Ok((self, Some(found)))
    }

    /// Somebody's account in an app, as the log names both. None when either is gone.
    async fn whose_there(
        &mut self,
        app: AppId,
        member: MembershipId,
    ) -> Result<Option<(Mention<AppId>, Named<MembershipId>)>> {
        let name = sqlx::query_scalar(
            "SELECT name::text FROM memberships WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let is = self.provisioned(app).await?;
        Ok(is
            .zip(name)
            .map(|(is, name)| (is.app, Named { id: member, name })))
    }

    /// Whether the last that the log has of somebody's account in the last day is that the app was asked for the same.
    async fn is_sent(&mut self, app: AppId, member: MembershipId, did: AccountDid) -> Result<bool> {
        let last: Option<bool> = sqlx::query_scalar(
            "SELECT e.kind = 'account_write_sent' AND e.details -> 'did' = $4
            FROM audit_log_about b JOIN audit_log e ON e.organization_id = $1 AND e.id = b.entry_id
            WHERE b.organization_id = $1 AND b.about = $3 AND b.at > now() - interval '1 day'
                AND e.kind IN ('account_write_sent', 'account_written')
                AND e.details #>> '{app,id}' = $2::uuid::text
            ORDER BY b.at DESC, b.entry_id DESC LIMIT 1",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .bind(Json(did))
        .fetch_optional(self.connection())
        .await?;
        Ok(last == Some(true))
    }

    /// Writes down that nothing is done with somebody's account, once for as long as that is so.
    async fn say_that_it_stays(&mut self, app: AppId, member: MembershipId) -> Result<()> {
        let row = sqlx::query(
            "SELECT m.name::text, k.seen ->> 'should' = 'stays' IS TRUE AS is_said FROM memberships m
            JOIN app_accounts k ON k.organization_id = $1 AND k.app_id = $2 AND k.membership_id = m.id
            WHERE m.organization_id = $1 AND m.id = $3",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .fetch_one(self.connection())
        .await?;
        if row.try_get("is_said")? {
            return Ok(());
        }
        if let Some(is) = self.provisioned(app).await? {
            let name = name_in(&row, "name")?;
            let member = Named { id: member, name };
            let event = Event::AccountStays {
                app: is.app,
                member,
            };
            self.record(Actor::System, &event).await?;
        }
        Ok(())
    }

    /// Ends a job where its work is written down. It is this copy's no more when the answer is no.
    async fn end_job(&mut self, job: &Job, now: OffsetDateTime) -> Result<bool> {
        let ended = sqlx::query(
            "UPDATE jobs SET done_at = $4, last_error = NULL
            WHERE organization_id = $1 AND id = $2 AND attempts = $3 AND done_at IS NULL",
        )
        .bind(self.organization())
        .bind(job.id.as_uuid())
        .bind(attempts(job))
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(ended.rows_affected() == 1)
    }

    /// With `is_given_up`, whoever waits for a person goes on waiting for the same. And whether it was given up or the
    /// app refused: a deletion that waits for a person's word goes on waiting. Of anything else the step is kept beside why it
    /// was not done, since the account that somebody was asked about, or said yes to, need not be known otherwise (`Undone`
    /// of the crate `scim`). A yes to deleting is a question again by that, so that nothing is deleted later without one.
    ///
    /// While an account stays nobody is asked about it. What they wait with is kept, since it can be all that tells which
    /// account it is, and a yes to it is over.
    async fn write_settled(
        &mut self,
        app: AppId,
        member: MembershipId,
        settled: &Settled,
        is_given_up: bool,
    ) -> Result<()> {
        if settled.side == Side::Stays {
            self.say_that_it_stays(app, member).await?;
        }
        sqlx::query(
            "UPDATE app_accounts k SET
                -- Nothing was looked at for whoever may not be told of, so what was seen stays. Without `wanted` the
                -- look for accounts takes them up again, which is how theirs is made once they have shown it.
                seen = CASE WHEN $6::jsonb ? 'not_told'
                    THEN (coalesce(seen, '{}') - 'wanted') || jsonb_build_object('should', $4::text)
                    ELSE jsonb_build_object('should', $4::text, 'wanted', wanted, 'account', $5::jsonb,
                        'closed', $4 = 'have_none' AND $5::jsonb IS NULL
                            AND coalesce((seen ->> 'closed')::boolean, false)) END,
                seen_at = now(), waits = n.waits, only_off = only_off AND $4 <> 'have',
                waits_since = CASE WHEN n.waits IS NULL THEN NULL
                    WHEN k.waits = n.waits THEN waits_since ELSE now() END
            FROM (SELECT membership_id, CASE
                    WHEN $4 = 'stays' AND waits ? 'agreed' THEN jsonb_build_object('step', waits #> '{agreed,step}')
                    WHEN $4 = 'stays' THEN waits
                    WHEN $7 AND waits ?| ARRAY['step', 'may_be_there'] THEN waits
                    WHEN NOT ($7 OR coalesce($6::jsonb ? 'refused', false)) THEN $6::jsonb
                    WHEN waits #>> '{step,close,how}' = 'delete' OR waits ? 'may_be_there' THEN waits
                    ELSE (SELECT jsonb_object_agg(what, undone || jsonb_build_object('step', coalesce(
                            waits -> 'step', waits #> '{agreed,step}', waits #> '{refused,step}',
                            waits #> '{given_up,step}')))
                        FROM jsonb_each($6::jsonb) AS new (what, undone)) END AS waits
                FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3) n
            WHERE k.organization_id = $1 AND k.app_id = $2 AND k.membership_id = n.membership_id",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .bind(settled.side.as_str())
        .bind(&settled.account)
        .bind(&settled.waits)
        .bind(is_given_up)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

impl Store {
    /// Does `Work::FindAccounts`, and with it all others of the app that wait. The next comes in an hour by itself,
    /// for whatever nobody told of.
    ///
    /// Of an app that is being set up or has stopped, it only notes whose name or address is another one. The rest
    /// is found when it goes on.
    pub async fn find_accounts(
        &self,
        job: &Job,
        owner: OrganizationId,
        app: AppId,
        changed: &[MembershipId],
        now: OffsetDateTime,
    ) -> Result<()> {
        self.in_organization(owner, |mut tx| async move {
            if !tx.end_job(job, now).await? {
                return Ok((tx, ()));
            }
            // What is seen to wait is of a change that is there, and all of them are looked at after this.
            let waiting: Vec<(Uuid, Value)> = sqlx::query_as(
                "SELECT id, coalesce(data -> 'changed', '[]') FROM jobs
                WHERE organization_id = $1 AND line = 'find_accounts ' || $2::uuid AND done_at IS NULL
                    AND tried = 0
                FOR UPDATE SKIP LOCKED",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .fetch_all(tx.connection())
            .await?;
            let mut all = each(changed, |one| one.as_uuid());
            let mut done = Vec::with_capacity(waiting.len());
            for (id, changed) in waiting {
                done.push(id);
                // Of a later version, which has queued the rest of it otherwise.
                all.extend(serde_json::from_value::<Vec<Uuid>>(changed).unwrap_or_default());
            }
            sqlx::query("UPDATE jobs SET done_at = $2 WHERE id = ANY ($1)")
                .bind(done)
                .bind(now)
                .execute(tx.connection())
                .await?;
            // Each is counted before they are queued: a job that is about to end waits for the count, or has ended.
            sqlx::query(
                "WITH app AS MATERIALIZED (
                    SELECT agreed_at IS NOT NULL AND stopped IS NULL AS is_on,
                        EXISTS (SELECT FROM app_organizations s
                            WHERE s.app_id = $2 AND s.served_organization_id = $1) AS is_open
                    FROM provisioning WHERE organization_id = $1 AND app_id = $2),
                may AS MATERIALIZED (
                    SELECT g.membership_id AS id FROM access g
                    WHERE g.organization_id = $1 AND g.app_id = $2 AND g.membership_id IS NOT NULL
                    UNION
                    SELECT i.membership_id FROM access g JOIN group_members i
                        ON i.organization_id = $1 AND i.group_id = g.group_id
                    WHERE g.organization_id = $1 AND g.app_id = $2),
                people AS MATERIALIZED (
                    SELECT m.id, m.address_said, k.membership_id IS NOT NULL AS is_known, k.wanted, k.seen, k.seen_at,
                        app.is_on, app.is_open AND m.ended_at IS NULL AND may.id IS NOT NULL AS has,
                        k.waits IS NOT NULL AND NOT k.waits ? 'not_told' AS is_asked
                    FROM app CROSS JOIN memberships m
                    LEFT JOIN may ON may.id = m.id
                    LEFT JOIN app_accounts k
                        ON k.organization_id = $1 AND k.app_id = $2 AND k.membership_id = m.id
                    WHERE m.organization_id = $1 AND (may.id IS NOT NULL OR k.membership_id IS NOT NULL
                        -- Whoever had an account when the app was connected before, which is looked for once.
                        OR m.id IN (SELECT membership_id FROM accounts_once_known
                            WHERE organization_id = $1 AND app_id = $2))),
                differ AS MATERIALIZED (
                    SELECT id, has, is_on AND (address_said OR NOT has OR is_asked) AS is_queued FROM people
                    WHERE is_known AND id = ANY ($3)
                        -- What was asked about them before another address was written for them, and every yes to
                        -- it, is over: their line becomes `not_told`, and then they are left alone as before.
                        OR is_on AND is_asked AND has AND NOT address_said
                        OR is_on AND (address_said OR NOT has) AND CASE WHEN is_known THEN
                            CASE WHEN has THEN seen ->> 'should' IS DISTINCT FROM 'have'
                                -- Whether they still have it without this organization is asked again each day.
                                WHEN seen ->> 'should' = 'stays' THEN seen_at < now() - interval '1 day'
                                ELSE seen ->> 'should' IS DISTINCT FROM 'have_none' END
                                OR (seen ->> 'wanted')::bigint IS DISTINCT FROM wanted
                            -- Otherwise they have the app, or had an account.
                            ELSE true END),
                counted AS (
                    INSERT INTO app_accounts AS k (organization_id, app_id, membership_id, wanted)
                    SELECT $1, $2, id, 1 FROM differ ORDER BY id
                    ON CONFLICT (organization_id, app_id, membership_id)
                        DO UPDATE SET wanted = k.wanted + 1
                    RETURNING membership_id)
                INSERT INTO jobs AS j (id, organization_id, kind, app_id, data, key, membership_id)
                SELECT gen_random_uuid(), $1,
                    CASE WHEN d.has THEN 'settle_account' ELSE 'close_account' END,
                    $2, jsonb_build_object('member', d.id), concat_ws(' ', 'settle_account', $2, d.id), d.id
                FROM counted JOIN differ d ON d.id = counted.membership_id WHERE d.is_queued
                ON CONFLICT (organization_id, person_id, key) WHERE done_at IS NULL
                    -- One that is under way is held for longer again in a moment. What was tried for a day was the
                    -- other thing, and this one has a day of its own.
                    DO UPDATE SET kind = excluded.kind, created_at = now(),
                        next_at = least(j.next_at, now() + interval '2 minutes')
                    WHERE j.kind <> excluded.kind",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(all)
            .execute(tx.connection())
            .await?;
            sqlx::query(
                "INSERT INTO jobs (id, organization_id, kind, app_id, key, next_at)
                SELECT gen_random_uuid(), organization_id, 'find_accounts', app_id,
                    concat_ws(' ', 'find_accounts', app_id, 'each hour'), now() + interval '1 hour'
                FROM provisioning WHERE organization_id = $1 AND app_id = $2
                    AND agreed_at IS NOT NULL AND stopped IS NULL
                ON CONFLICT DO NOTHING",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .execute(tx.connection())
            .await?;
            tx.look_at_night(app).await?;
            Ok((tx, ()))
        })
        .await
    }

    /// How it should be for somebody in an app, and what is known of their account there. None when they are not
    /// looked after there any more.
    pub async fn to_settle(
        &self,
        owner: OrganizationId,
        app: AppId,
        member: MembershipId,
    ) -> Result<Option<ToSettle>> {
        self.in_organization(owner, |tx| tx.read_to_settle(app, member))
            .await
    }

    /// Which of these have the app without this organization, so that their accounts stay as they are.
    pub async fn who_still_has(
        &self,
        owner: OrganizationId,
        app: AppId,
        members: &[MembershipId],
    ) -> Result<BTreeSet<MembershipId>> {
        let have = self
            .in_organization(owner, |tx| tx.who_has_without(app, members))
            .await?;
        let have = have.into_iter().filter(|(_, is)| *is == StillUsed::Yes);
        Ok(have.map(|(member, _)| member).collect())
    }

    /// Whether somebody still has the app without this organization who has to do with this account: one of these members, or
    /// whoever an address in it is of, other than the one whose account it is to be.
    pub async fn still_used(
        &self,
        owner: OrganizationId,
        app: AppId,
        own: MembershipId,
        members: &[MembershipId],
        account: &AccountThere<'_>,
    ) -> Result<StillUsed> {
        self.in_organization(owner, |tx| {
            tx.still_used_by_others(app, own, members, account)
        })
        .await
    }

    /// Ends the work on somebody, with what came of it, or with nothing when it could not be begun. The answer is
    /// no when something has happened since `was` was read that the account may have to follow: then nothing is
    /// written, and it is looked at anew.
    pub async fn end_settling(
        &self,
        job: &Job,
        (owner, app): (OrganizationId, AppId),
        was: &ToSettle,
        settled: Option<&Settled>,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.in_organization(owner, |mut tx| async move {
            let member = was.known.member;
            match tx.hold_wanted(app, member).await? {
                Some(wanted) if wanted != was.wanted => return Ok((tx, false)),
                None => return Ok((tx, true)),
                Some(_) => {}
            }
            // When it is another copy's by now, that one says what came of it.
            if let (true, Some(settled)) = (tx.end_job(job, now).await?, settled) {
                tx.write_settled(app, member, settled, false).await?;
            }
            Ok((tx, true))
        })
        .await
    }

    /// The same for what could not be done for a day. With `and_all` it is the app that did not answer, so
    /// whatever else waits in the line, was tried and is as old is over too: each would only find that out by
    /// itself.
    pub async fn give_up_settling(
        &self,
        job: &Job,
        (owner, app): (OrganizationId, AppId),
        was: &ToSettle,
        settled: &Settled,
        and_all: bool,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.in_organization(owner, |mut tx| async move {
            let member = was.known.member;
            let mut old: Vec<Uuid> = sqlx::query_scalar(
                "SELECT membership_id FROM jobs
                WHERE organization_id = $1 AND line = $2 AND done_at IS NULL AND created_at <= $3
                    AND tried = 1 AND next_at <= $4 AND membership_id IS NOT NULL AND $5",
            )
            .bind(tx.organization())
            .bind(&job.line.name)
            .bind(now - GIVEN_UP_AFTER)
            .bind(now)
            .bind(and_all)
            .fetch_all(tx.connection())
            .await?;
            old.push(member.as_uuid());
            let held: Vec<(Uuid, i64)> = sqlx::query_as(
                "SELECT membership_id, wanted FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = ANY ($3)
                ORDER BY membership_id FOR UPDATE",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(&old)
            .fetch_all(tx.connection())
            .await?;
            let own = held.iter().find(|(id, _)| *id == member.as_uuid());
            match own {
                Some((_, wanted)) if *wanted != was.wanted => return Ok((tx, false)),
                None => return Ok((tx, true)),
                Some(_) => {}
            }
            if tx.end_job(job, now).await? {
                tx.write_settled(app, member, settled, true).await?;
            }
            // Those that nobody has taken since.
            let others: Vec<Uuid> = sqlx::query_scalar(
                "UPDATE jobs SET done_at = $4 WHERE organization_id = $1 AND line = $2
                    AND done_at IS NULL AND created_at <= $3 AND tried = 1 AND next_at <= $4
                    AND membership_id = ANY ($5) AND $6
                RETURNING membership_id",
            )
            .bind(tx.organization())
            .bind(&job.line.name)
            .bind(now - GIVEN_UP_AFTER)
            .bind(now)
            .bind(each(&held, |(id, _)| *id))
            .bind(and_all)
            .fetch_all(tx.connection())
            .await?;
            for other in others {
                let settled = Settled {
                    // Of the others nobody has asked whether theirs stays.
                    side: match settled.side {
                        Side::Stays => Side::HaveNone,
                        side => side,
                    },
                    account: None,
                    ..settled.clone()
                };
                let other = MembershipId::from_uuid(other);
                tx.write_settled(app, other, &settled, true).await?;
            }
            Ok((tx, true))
        })
        .await
    }

    /// Writes down what an app is asked for about somebody's account, before it is asked. What is asked again in a day,
    /// since it was not taken, is there already.
    pub async fn log_account_write(
        &self,
        owner: OrganizationId,
        app: AppId,
        member: MembershipId,
        did: AccountDid,
    ) -> Result<()> {
        self.in_organization(owner, |mut tx| async move {
            if !tx.is_sent(app, member, did).await?
                && let Some((app, member)) = tx.whose_there(app, member).await?
            {
                let event = Event::AccountWriteSent { app, member, did };
                tx.record(Actor::System, &event).await?;
            }
            Ok((tx, ()))
        })
        .await
    }

    /// Writes down that the app has taken what was sent about somebody's account.
    pub async fn log_account_written(
        &self,
        owner: OrganizationId,
        app: AppId,
        member: MembershipId,
        did: AccountDid,
    ) -> Result<()> {
        self.in_organization(owner, |mut tx| async move {
            if let Some((app, member)) = tx.whose_there(app, member).await? {
                let event = Event::AccountWritten { app, member, did };
                tx.record(Actor::System, &event).await?;
            }
            Ok((tx, ()))
        })
        .await
    }

    /// Keeps which account was found to be somebody's, by whoever asks nobody. The answer is no, and nothing is
    /// kept, when a person has said otherwise since `was` was read: of theirs, or of the one who has this account.
    ///
    /// It need not be the one that the app was asked for at first. As long as that one can still come, it stays known
    /// that it can.
    pub async fn keep_found(
        &self,
        owner: OrganizationId,
        app: AppId,
        was: &ToSettle,
        found: Found<'_>,
    ) -> Result<bool> {
        self.in_organization(owner, |mut tx| async move {
            tx.hold_connection_at(app, was.with.place).await?;
            let is_new = matches!(found, Found::Made(_));
            let from = match found {
                Found::HandedOver(.., from) => Some(from),
                _ => None,
            };
            let (id, known_as, other_id) = match found {
                Found::Made(id) | Found::There(id) => (Some(id), &[][..], None),
                Found::Agreed(id, known_as) => (Some(id), known_as, None),
                Found::AgreedWith(id, known_as, other) => (Some(id), known_as, Some(other)),
                Found::HandedOver(id, known_as, other, _) => (Some(id), known_as, other),
                Found::Gone => (None, &[][..], None),
            };
            let member = was.known.member;
            let held = tx.hold_accounts(app, member, id).await?;
            let own = held.iter().find(|one| one.known.member == member);
            let is_as_read = own.is_some_and(|own| {
                own.known.id == was.known.id
                    && own.known.other_id == was.known.other_id
                    && own.known.not_theirs == was.known.not_theirs
            });
            let mut others = held.iter().filter(|one| one.known.member != member);
            let other = others.clone().find(|one| one.known.id.as_deref() == id);
            // Nobody can have said that it is another's before it was there.
            let is_free = other.is_none_or(|other| {
                is_new && other.seen_at < Some(was.read_at) || from == Some(other.known.member)
            });
            if !is_as_read || !is_free {
                return Ok((tx, false));
            }
            let (mut tx, still_have) = tx.who_has_without(app, from.as_slice()).await?;
            if still_have.iter().any(|(_, is)| *is == StillUsed::Yes) {
                return Ok((tx, false));
            }
            // By nobody's word it would not have been found to be theirs while it was another's before.
            match found {
                Found::There(_) => {}
                Found::Gone => tx.forget_who_had(app, was.known.id.as_deref()).await?,
                _ => tx.forget_who_had(app, id).await?,
            }
            if id.is_some() && others.next().is_some() {
                tx.take_account(app, member, id).await?;
                tx.begin_finds(owner.as_uuid(), Some(app), None).await?;
            }
            sqlx::query(
                "UPDATE app_accounts SET account_id = $4,
                    known_as = last_names(known_as || $5),
                    unsure_since = CASE WHEN $6 THEN unsure_since END,
                    made_id = CASE WHEN $8 OR made_id = $4 THEN $4 END,
                    made_at = CASE WHEN $8 THEN $9 WHEN made_id = $4 THEN made_at END,
                    other_id = coalesce($7, CASE WHEN account_id = $4 THEN other_id END),
                    -- The app has given its id out again, and this one was made for them.
                    not_theirs = CASE WHEN $8 THEN jsonb_path_query_array(not_theirs, '$[*] ? (@.id != $id)',
                        jsonb_build_object('id', $4::text)) ELSE not_theirs END,
                    -- Without its number nothing else says afterwards that there was one and it is gone.
                    seen = CASE WHEN $10 AND seen IS NOT NULL THEN seen || jsonb_build_object('closed', true)
                        ELSE seen END
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(member.as_uuid())
            .bind(id)
            .bind(known_as)
            .bind(was.can_come_late())
            .bind(other_id)
            .bind(is_new)
            // The app was asked for it after this.
            .bind(was.read_at)
            .bind(matches!(found, Found::Gone))
            .execute(tx.connection())
            .await?;
            Ok((tx, true))
        })
        .await
    }

    /// Notes that an account which may have been made was seen not to be there, by a look that began [`MADE_LATE`]
    /// after it was to be made.
    pub async fn was_not_made(
        &self,
        owner: OrganizationId,
        app: AppId,
        was: &ToSettle,
    ) -> Result<()> {
        self.in_organization(owner, |mut tx| async move {
            tx.hold_connection_at(app, was.with.place).await?;
            sqlx::query(
                "UPDATE app_accounts SET unsure_since = NULL
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3
                    AND unsure_since <= $4",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(was.known.member.as_uuid())
            .bind(was.read_at - MADE_LATE)
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        })
        .await
    }

    /// Whether somebody else is to be closed out of the app now, or waits only because the app does not answer.
    /// One whom it answered about, and who is asked about again later, holds nobody up.
    pub async fn closing_goes_first(
        &self,
        job: &Job,
        owner: OrganizationId,
        app: AppId,
    ) -> Result<bool> {
        self.in_organization(owner, |mut tx| async move {
            let waits = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM jobs
                    WHERE organization_id = $1 AND line = 'close_account ' || $2::uuid
                        AND done_at IS NULL AND refused_at IS NULL
                        AND next_at <= now() + interval '15 minutes' AND id <> $3)",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(job.id.as_uuid())
            .fetch_one(tx.connection())
            .await?;
            Ok((tx, waits))
        })
        .await
    }

    /// The accounts that were seen last, to ask for after a new token.
    pub async fn accounts_seen_last(
        &self,
        owner: OrganizationId,
        app: AppId,
    ) -> Result<Vec<KnownAccount>> {
        self.in_organization(owner, |mut tx| async move {
            let rows = sqlx::query(
                "SELECT membership_id, account_id, known_as, other_id, not_theirs FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2 AND account_id IS NOT NULL
                ORDER BY seen_at DESC NULLS LAST, membership_id LIMIT $3",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(ASKED_FOR)
            .fetch_all(tx.connection())
            .await?;
            let read = |row: &PgRow| {
                let member = MembershipId::from_uuid(row.try_get("membership_id")?);
                known_account(row, member)
            };
            let known = rows.iter().map(read).collect::<Result<_>>()?;
            Ok((tx, known))
        })
        .await
    }

    /// What came of looking for them with the new token. When none is there, it is another app, and somebody has to
    /// say yes to what would be done in it. Nothing comes of this when the connection was changed since.
    pub async fn token_was_tried(
        &self,
        owner: OrganizationId,
        app: AppId,
        with: &OwnConnection,
        is_the_same: bool,
    ) -> Result<()> {
        self.in_organization(owner, |mut tx| async move {
            let is = tx.hold_as_found(app, with).await?;
            if is == Some(State::NewToken) {
                sqlx::query(
                    "UPDATE provisioning SET stopped = NULL,
                        agreed_at = CASE WHEN $3 THEN agreed_at END
                    WHERE organization_id = $1 AND app_id = $2",
                )
                .bind(tx.organization())
                .bind(app.as_uuid())
                .bind(is_the_same)
                .execute(tx.connection())
                .await?;
            }
            Ok((tx, ()))
        })
        .await
    }
}

/// A row of `app_accounts` that nobody else changes for now.
pub(crate) struct Held {
    pub known: KnownAccount,
    pub seen_at: Option<OffsetDateTime>,
}

pub(crate) fn known_account(row: &PgRow, member: MembershipId) -> Result<KnownAccount> {
    Ok(KnownAccount {
        member,
        id: row.try_get("account_id")?,
        known_as: row.try_get("known_as")?,
        other_id: row.try_get("other_id")?,
        not_theirs: not_theirs(row)?,
    })
}

pub(crate) fn not_theirs(row: &PgRow) -> Result<Vec<NotTheirs>> {
    let Json(all) = row.try_get("not_theirs")?;
    Ok(all)
}

impl Tx<InOrganization> {
    /// What is known of this person, of whoever has the account with this id, and of whoever waits because of it.
    pub(crate) async fn hold_accounts(
        &mut self,
        app: AppId,
        member: MembershipId,
        id: Option<&str>,
    ) -> Result<Vec<Held>> {
        let rows = sqlx::query(concat!(
            "SELECT membership_id, account_id, known_as, other_id, not_theirs, seen_at FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2
                    AND (membership_id = $3 OR account_id = $4 OR ",
            waits_about!("ARRAY[$4]"),
            ") ORDER BY membership_id FOR UPDATE"
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .bind(id)
        .fetch_all(self.connection())
        .await?;
        let read = |row: &PgRow| -> Result<Held> {
            let member = MembershipId::from_uuid(row.try_get("membership_id")?);
            Ok(Held {
                known: known_account(row, member)?,
                seen_at: row.try_get("seen_at")?,
            })
        };
        rows.iter().map(read).collect()
    }

    /// Whose the account with this id was when the app was connected before counts no more: it is gone, the app has made it
    /// anew, or a person has said whose it is now.
    pub(crate) async fn forget_who_had(&mut self, app: AppId, id: Option<&str>) -> Result<()> {
        sqlx::query(
            "DELETE FROM accounts_once_known WHERE organization_id = $1 AND app_id = $2 AND account_id = $3",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(id)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whoever else has the account with this id has none any more, and is looked after anew. Says who it was.
    ///
    /// What somebody was asked about it for others is over, and so is a yes to that. Of several accounts the rest is
    /// still asked about.
    pub(crate) async fn take_account(
        &mut self,
        app: AppId,
        member: MembershipId,
        id: Option<&str>,
    ) -> Result<Option<MembershipId>> {
        let had = sqlx::query_scalar(
            "UPDATE app_accounts SET account_id = NULL, other_id = NULL, made_id = NULL, made_at = NULL,
                wanted = wanted + 1
            WHERE organization_id = $1 AND app_id = $2 AND account_id = $3 AND membership_id <> $4
            RETURNING membership_id",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(id)
        .bind(member.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        sqlx::query(concat!(
            "UPDATE app_accounts SET wanted = wanted + 1,
                (waits, waits_since) = (
                    SELECT CASE WHEN rest <> '[]' THEN jsonb_build_object('step', jsonb_build_object(
                            'unclear', jsonb_build_object('several_accounts', rest))) END,
                        CASE WHEN rest <> '[]' THEN waits_since END
                    FROM jsonb_path_query_array(waits, '$.**.several_accounts[*] ? (@ != $id)',
                        jsonb_build_object('id', $3::text)) AS rest)
            WHERE organization_id = $1 AND app_id = $2 AND membership_id <> $4 AND ",
            waits_about!("ARRAY[$3]")
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(id)
        .bind(member.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(had.map(MembershipId::from_uuid))
    }

    /// The connection as it is, as long as it is the one that something was found with, until this ends.
    pub(crate) async fn hold_as_found(
        &mut self,
        app: AppId,
        with: &OwnConnection,
    ) -> Result<Option<State>> {
        match self.hold_connection_at(app, with.place).await {
            Err(why) if why == ProvisioningFailure::NotConnected.into() => return Ok(None),
            held => held?,
        }
        let is = self.own_connection(app).await?;
        // Each token that is given is sealed anew, so the same one is the same time that it was given. A way that
        // is not in the row, since that is older, is as most apps have it.
        let is = is.filter(|is| {
            is.token == with.token
                && is.connection.address == with.connection.address
                && is.connection.ways == with.connection.ways
        });
        Ok(is.map(|is| is.state))
    }
}

#[cfg(test)]
mod tests;
