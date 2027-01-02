//! The domains that an organization shows to be its own (ticket 42g). Asking DNS is not here: whoever calls
//! begins a look, asks, and says what was found.

use hallkeep_core::{
    Acting, Actor, AppId, ByDomain, DomainFailure, DomainName, Domains, Event, Failure, Found,
    LOOKS_APART, MOST_DOMAINS, MayTry, OrganizationId, OwnDomain, Permission, SEEN_WITHIN, Thing,
    Through,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::missing;
use crate::scope::{InOrganization, System, Tx};
use crate::tokens::Ended;

/// How many of those that are due are had at a time. What is left is found the next time.
pub const DOMAINS_DUE_AT_A_TIME: usize = 100;

macro_rules! select_domains {
    ($($rest:expr),*) => {
        concat!(
            "SELECT domain, value, added_at, looked_at, found, seen_at, told_proven, joins
            FROM domains WHERE organization_id = $1 ",
            $($rest),*
        )
    };
}

/// A domain whose daily look is due.
pub struct Due {
    pub organization: OrganizationId,
    pub domain: DomainName,
}

fn found_as(found: Found) -> &'static str {
    match found {
        Found::Here => "here",
        Found::NoRecord => "no_record",
        Found::OtherValues => "other_values",
        Found::NoAnswer => "no_answer",
    }
}

/// A row that says what no version of Hallkeep writes.
fn broken(what: &str) -> Error {
    sqlx::Error::Decode(what.into()).into()
}

fn named(domain: &str) -> Result<DomainName> {
    DomainName::of(domain).ok_or_else(|| broken("a domain that is none"))
}

fn own_domain(row: &PgRow) -> Result<OwnDomain> {
    let domain: String = row.try_get("domain")?;
    let found: Option<String> = row.try_get("found")?;
    let found = found.map(|found| match found.as_str() {
        "here" => Ok(Found::Here),
        "no_record" => Ok(Found::NoRecord),
        "other_values" => Ok(Found::OtherValues),
        "no_answer" => Ok(Found::NoAnswer),
        _ => Err(broken("a finding at a domain that is none")),
    });
    Ok(OwnDomain {
        domain: named(&domain)?,
        value: row.try_get("value")?,
        added_at: row.try_get("added_at")?,
        looked_at: row.try_get("looked_at")?,
        found: found.transpose()?,
        seen_at: row.try_get("seen_at")?,
        joins: row.try_get("joins")?,
    })
}

fn refused(why: DomainFailure) -> Error {
    Failure::Domain(why).into()
}

impl Tx<InOrganization> {
    async fn turn_joining(
        &mut self,
        by: &Acting,
        domain: &DomainName,
        joins: bool,
        now: OffsetDateTime,
    ) -> Result<OwnDomain> {
        self.key_is_for(by, AppId::from_uuid(uuid::Uuid::nil()))
            .await?;
        let was = self.domain_row(domain).await?.0;
        if was.joins == joins {
            return Ok(was);
        }
        if joins {
            if !was.is_proven(now) {
                return Err(refused(DomainFailure::NotProven));
            }
            // It opens the organization to people, so whoever is signed in shows that it is them now.
            if let Through::Session { person, session } = by.through() {
                self.signed_in_lately(person, session, now).await??;
            }
        }
        sqlx::query("UPDATE domains SET joins = $3 WHERE organization_id = $1 AND domain = $2")
            .bind(self.organization())
            .bind(domain.as_str())
            .bind(joins)
            .execute(self.connection())
            .await?;
        let event = Event::DomainJoinsChanged {
            domain: domain.as_str().to_owned(),
            joins,
        };
        self.record(by.actor(), &event).await?;
        Ok(self.domain_row(domain).await?.0)
    }

    /// Held until the change is saved.
    async fn domain_row(&mut self, domain: &DomainName) -> Result<(OwnDomain, bool)> {
        let found = self.find_domain(domain).await?;
        found.ok_or_else(|| missing(Thing::Domain))
    }

    /// The same where it may have been removed. With it, what the log said last.
    async fn find_domain(&mut self, domain: &DomainName) -> Result<Option<(OwnDomain, bool)>> {
        let row = sqlx::query(select_domains!("AND domain = $2 FOR UPDATE"))
            .bind(self.organization())
            .bind(domain.as_str())
            .fetch_optional(self.connection())
            .await?;
        let Some(row) = row else { return Ok(None) };
        Ok(Some((own_domain(&row)?, row.try_get("told_proven")?)))
    }

    /// Keeps what a look for the value `asked` found, and writes in the log when the domain begins to count and
    /// when it stops.
    async fn keep_found(
        &mut self,
        by: Actor,
        domain: &DomainName,
        asked: &str,
        found: Found,
        now: OffsetDateTime,
    ) -> Result<OwnDomain> {
        let (was, told_proven) = self.domain_row(domain).await?;
        // Removed and added again while it was asked about: what was found says nothing of the value it has now.
        if was.value != asked {
            return Ok(was);
        }
        let seen_at = match found {
            Found::Here => Some(now),
            _ => was.seen_at,
        };
        let counts = seen_at.is_some_and(|seen| now - seen <= SEEN_WITHIN);
        sqlx::query(
            "UPDATE domains SET looked_at = $3, found = $4, seen_at = $5, told_proven = $6
            WHERE organization_id = $1 AND domain = $2",
        )
        .bind(self.organization())
        .bind(domain.as_str())
        .bind(now)
        .bind(found_as(found))
        .bind(seen_at)
        .bind(counts)
        .execute(self.connection())
        .await?;
        if counts != told_proven {
            let domain = domain.as_str().to_owned();
            let event = if counts {
                Event::DomainProven { domain }
            } else {
                Event::DomainLost { domain }
            };
            self.record(by, &event).await?;
        }
        Ok(self.domain_row(domain).await?.0)
    }
}

impl Tx<InOrganization> {
    /// Whether this organization lets whoever has this address join without being invited (R73). The domain is held
    /// until the change is saved, so that it is not taken back meanwhile.
    pub(crate) async fn lets_join(&mut self, address: &str, now: OffsetDateTime) -> Result<bool> {
        let Some(domain) = hallkeep_core::domain_of(address) else {
            return Ok(false);
        };
        let lets = sqlx::query(
            "SELECT FROM domains WHERE organization_id = $1 AND domain = $2 AND joins AND seen_at >= $3
            FOR SHARE",
        )
        .bind(self.organization())
        .bind(domain.as_str())
        .bind(now - SEEN_WITHIN)
        .fetch_optional(self.connection())
        .await?;
        Ok(lets.is_some())
    }
}

/// How many customers of one app are offered to somebody, of those that let them in by one domain.
const MOST_OFFERED: i64 = 20;

impl Tx<System> {
    /// Only in [`System::FindApp`]. The customers of the app that let whoever has this address join by its domain.
    /// What else the app says of who signs up is not asked here.
    pub(crate) async fn joins_by(
        &mut self,
        app: AppId,
        address: &str,
        now: OffsetDateTime,
    ) -> Result<Vec<ByDomain>> {
        let Some(domain) = hallkeep_core::domain_of(address) else {
            return Ok(Vec::new());
        };
        let rows: Vec<(uuid::Uuid, String)> = sqlx::query_as(
            "SELECT o.served_organization_id, o.served_title::text
            FROM domains d
            JOIN app_organizations o ON o.served_organization_id = d.organization_id AND o.app_id = $1
                AND o.made_for_app
            WHERE d.domain = $2 AND d.joins AND d.seen_at >= $3
                AND NOT EXISTS (SELECT FROM organization_ends e
                    WHERE e.organization_id = d.organization_id AND e.taken_back_at IS NULL)
            ORDER BY o.served_title, o.served_organization_id LIMIT $4",
        )
        .bind(app.as_uuid())
        .bind(domain.as_str())
        .bind(now - SEEN_WITHIN)
        .bind(MOST_OFFERED)
        .fetch_all(self.connection())
        .await?;
        let all = rows.into_iter().map(|(organization, title)| ByDomain {
            organization: OrganizationId::from_uuid(organization),
            title,
        });
        Ok(all.collect())
    }
}

impl Domains for Store {
    async fn domains(&self, by: &Acting) -> Result<Vec<OwnDomain>> {
        self.read(by, |mut tx| async move {
            let rows = sqlx::query(select_domains!("ORDER BY domain"))
                .bind(tx.organization())
                .fetch_all(tx.connection())
                .await?;
            let all = rows.iter().map(own_domain).collect::<Result<_>>()?;
            Ok((tx, all))
        })
        .await
    }

    async fn add_domain(
        &self,
        by: &Acting,
        domain: &DomainName,
        value: &str,
        now: OffsetDateTime,
    ) -> Result<OwnDomain> {
        self.change(by, Permission::ChangeOrganization, |mut tx, _| async move {
            // Of two that are added at once, one waits, so that there are never more than may be.
            tx.hold().await?;
            let has: i64 =
                sqlx::query_scalar("SELECT count(*) FROM domains WHERE organization_id = $1")
                    .bind(tx.organization())
                    .fetch_one(tx.connection())
                    .await?;
            let added = sqlx::query(
                "INSERT INTO domains (organization_id, domain, value, added_at)
                VALUES ($1, $2, $3, $4) ON CONFLICT (organization_id, domain) DO NOTHING",
            )
            .bind(tx.organization())
            .bind(domain.as_str())
            .bind(value)
            .bind(now)
            .execute(tx.connection())
            .await?;
            if added.rows_affected() == 0 {
                return Err(refused(DomainFailure::HasIt));
            }
            if usize::try_from(has).unwrap_or(MOST_DOMAINS) >= MOST_DOMAINS {
                return Err(refused(DomainFailure::TooMany));
            }
            let event = Event::DomainAdded {
                domain: domain.as_str().to_owned(),
            };
            tx.record(by.actor(), &event).await?;
            let added = tx.domain_row(domain).await?.0;
            Ok((tx, added))
        })
        .await
    }

    async fn begin_look(
        &self,
        by: &Acting,
        domain: &DomainName,
        now: OffsetDateTime,
    ) -> Result<OwnDomain> {
        let begun = self
            .change(by, Permission::ChangeOrganization, |mut tx, _| async move {
                // A domain is of the whole organization, so a key that is for some apps has no say in it. Nothing
                // here is written in the log, which would say so.
                tx.key_is_for(by, AppId::from_uuid(uuid::Uuid::nil()))
                    .await?;
                let (was, _) = tx.domain_row(domain).await?;
                if was.looked_at.is_some_and(|at| now - at < LOOKS_APART) {
                    return Err(refused(DomainFailure::LookedJustNow));
                }
                sqlx::query(
                    "UPDATE domains SET looked_at = $3 WHERE organization_id = $1 AND domain = $2",
                )
                .bind(tx.organization())
                .bind(domain.as_str())
                .bind(now)
                .execute(tx.connection())
                .await?;
                Ok((tx, was))
            })
            .await?;
        // Counted once it is known that they may ask, so that nobody else can use it up.
        if self.may_look_at_a_domain(by.organization(), now).await? == MayTry::Now {
            return Ok(begun);
        }
        // Nothing was asked, so it was not looked at.
        let before = begun.looked_at;
        self.change(by, Permission::ChangeOrganization, |mut tx, _| async move {
            // Unless somebody has looked since.
            sqlx::query(
                "UPDATE domains SET looked_at = $3
                WHERE organization_id = $1 AND domain = $2 AND looked_at = $4",
            )
            .bind(tx.organization())
            .bind(domain.as_str())
            .bind(before)
            .bind(now)
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        })
        .await?;
        Err(refused(DomainFailure::LookedOften))
    }

    async fn looked(
        &self,
        by: &Acting,
        domain: &DomainName,
        asked: &str,
        found: Found,
        now: OffsetDateTime,
    ) -> Result<OwnDomain> {
        self.change(by, Permission::ChangeOrganization, |mut tx, _| async move {
            let is = tx.keep_found(by.actor(), domain, asked, found, now).await?;
            Ok((tx, is))
        })
        .await
    }

    async fn set_joins(
        &self,
        by: &Acting,
        domain: &DomainName,
        joins: bool,
        now: OffsetDateTime,
    ) -> Result<OwnDomain> {
        if joins {
            return self
                .change(by, Permission::ChangeOrganization, |mut tx, _| async move {
                    let is = tx.turn_joining(by, domain, true, now).await?;
                    Ok((tx, is))
                })
                .await;
        }
        // It takes a way in, and so goes past a full line.
        self.take_away(by, Permission::ChangeOrganization, |mut tx, _| async move {
            let is = tx.turn_joining(by, domain, false, now).await?;
            Ok((tx, is, Ended::no_access()))
        })
        .await
    }

    async fn remove_domain(&self, by: &Acting, domain: &DomainName) -> Result<OwnDomain> {
        self.take_away(by, Permission::ChangeOrganization, |mut tx, _| async move {
            let was = tx.domain_row(domain).await?.0;
            sqlx::query("DELETE FROM domains WHERE organization_id = $1 AND domain = $2")
                .bind(tx.organization())
                .bind(domain.as_str())
                .execute(tx.connection())
                .await?;
            let event = Event::DomainRemoved {
                domain: domain.as_str().to_owned(),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, was, Ended::no_access()))
        })
        .await
    }
}

impl Store {
    /// Those that were last looked at more than a day ago by the database's clock, the longest ago first.
    pub async fn domains_due(&self) -> Result<Vec<Due>> {
        self.system(System::Jobs, |mut tx| async move {
            let rows: Vec<(uuid::Uuid, String)> = sqlx::query_as(
                "SELECT organization_id, domain FROM domains
                ORDER BY looked_at NULLS FIRST LIMIT $1",
            )
            .bind(i64::try_from(DOMAINS_DUE_AT_A_TIME).unwrap_or(1))
            .fetch_all(tx.connection())
            .await?;
            let due = rows.into_iter().map(|(organization, domain)| {
                Ok(Due {
                    organization: OrganizationId::from_uuid(organization),
                    domain: named(&domain)?,
                })
            });
            let due = due.collect::<Result<_>>()?;
            Ok((tx, due))
        })
        .await
    }

    /// The value that the record of this one has to have. None when it was removed meanwhile.
    pub async fn domain_value(&self, due: &Due) -> Result<Option<String>> {
        self.change_in(due.organization, None, |mut tx| async move {
            let found = tx.find_domain(&due.domain).await?;
            Ok((tx, found.map(|(is, _)| is.value)))
        })
        .await
    }

    /// What the program's own daily look found.
    pub async fn looked_daily(
        &self,
        due: &Due,
        asked: &str,
        found: Found,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.change_in(due.organization, None, |mut tx| async move {
            // It may have been removed while it was asked about.
            if tx.find_domain(&due.domain).await?.is_some() {
                tx.keep_found(Actor::System, &due.domain, asked, found, now)
                    .await?;
            }
            Ok((tx, ()))
        })
        .await
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by) = (walk.store, walk.by);
    let now = OffsetDateTime::now_utc();
    let domain = DomainName::of("walked.example").unwrap();
    let done = store.add_domain(by, &domain, "hallkeep-domain=1", now);
    walk.did("add_domain", done.await).await;
    let done = store.begin_look(by, &domain, now).await;
    walk.did("begin_look", done).await;
    let done = store.looked(by, &domain, "hallkeep-domain=1", Found::Here, now);
    walk.did("looked", done.await).await;
    let done = store.set_joins(by, &domain, true, now).await;
    walk.did("set_joins", done).await;
    let due = Due {
        organization: by.organization(),
        domain: domain.clone(),
    };
    walk.did("domain_value", store.domain_value(&due).await)
        .await;
    let done = store.looked_daily(&due, "hallkeep-domain=1", Found::NoRecord, now);
    walk.did("looked_daily", done.await).await;
    // Where so many wait that it could not be added, it can still be removed.
    let there = format!(
        "INSERT INTO domains (organization_id, domain, value, added_at)
        VALUES ('{}', '{}', 'hallkeep-domain=1', now()) ON CONFLICT DO NOTHING",
        by.organization(),
        domain.as_str(),
    );
    walk.prepare(there).await;
    // Stopping goes past a full line, where turning it on did not.
    let on = "UPDATE domains SET joins = true".to_owned();
    walk.prepare(on).await;
    let done = store.set_joins(by, &domain, false, now).await;
    walk.did("set_joins", done).await;
    let done = store.remove_domain(by, &domain).await;
    walk.did("remove_domain", done).await;
}

#[cfg(test)]
mod tests {
    use hallkeep_core::ApprovalFailure;

    use super::*;
    use crate::manage::tests::{agent, inside};
    use crate::testing::{Fixture, open, until};
    use sqlx::Executor;

    /// To the microsecond, which is what the database keeps.
    fn now() -> OffsetDateTime {
        let now = OffsetDateTime::now_utc();
        now - time::Duration::nanoseconds(i64::from(now.nanosecond() % 1000))
    }

    /// Without the domain that the fixture has for the tests of the walls.
    async fn fixture() -> Fixture {
        let fixture = Fixture::create().await;
        fixture.database.run("DELETE FROM domains").await;
        fixture
    }

    fn domain(name: &str) -> DomainName {
        DomainName::of(name).unwrap()
    }

    /// As whoever looked for the value that the domain has.
    async fn looked(
        store: &Store,
        by: &Acting,
        domain: &DomainName,
        found: Found,
        at: OffsetDateTime,
    ) -> Result<OwnDomain> {
        let all = store.domains(by).await?.into_iter();
        let value = all.filter(|one| one.domain == *domain).map(|one| one.value);
        let value: String = value.collect();
        store.looked(by, domain, &value, found, at).await
    }

    async fn looked_daily(
        store: &Store,
        due: &Due,
        found: Found,
        at: OffsetDateTime,
    ) -> Result<()> {
        let value = store.domain_value(due).await?.unwrap_or_default();
        store.looked_daily(due, &value, found, at).await
    }

    fn says<T: std::fmt::Debug>(got: Result<T>, why: DomainFailure) {
        assert_eq!(got.map(|_| ()), Err(refused(why)));
    }

    async fn entries(fixture: &Fixture, kind: &str) -> String {
        let count = format!("SELECT count(*)::text FROM audit_log WHERE kind = '{kind}'");
        fixture.database.value(count).await
    }

    #[tokio::test]
    async fn a_domain_is_added_once_and_an_organization_has_no_more_than_ten() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let lakeside = domain("lakeside.example");
        let added = store.add_domain(&admin, &lakeside, "one", now()).await;
        assert!(!added.unwrap().is_proven(now()));
        says(
            store.add_domain(&admin, &lakeside, "two", now()).await,
            DomainFailure::HasIt,
        );
        for at in 1..MOST_DOMAINS {
            let other = domain(&format!("{at}.example"));
            store
                .add_domain(&admin, &other, "one", now())
                .await
                .unwrap();
        }
        says(
            store
                .add_domain(&admin, &domain("more.example"), "one", now())
                .await,
            DomainFailure::TooMany,
        );
        assert_eq!(entries(&fixture, "domain_added").await, "10");
        assert_eq!(store.domains(&admin).await.unwrap().len(), MOST_DOMAINS);
    }

    #[tokio::test]
    async fn a_member_adds_none_and_another_organization_sees_and_removes_none() {
        let fixture = fixture().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let admin = inside(store, a, &a.admin).await;
        let member = inside(store, a, &a.member).await;
        let other = inside(store, b, &b.admin).await;
        let lakeside = domain("lakeside.example");
        let by_member = store.add_domain(&member, &lakeside, "one", now()).await;
        assert!(matches!(by_member, Err(Error::NotAllowed(_))));
        store
            .add_domain(&admin, &lakeside, "one", now())
            .await
            .unwrap();

        assert!(store.domains(&other).await.unwrap().is_empty());
        let no_such = Err(missing(Thing::Domain));
        let look = store.begin_look(&other, &lakeside, now()).await;
        assert_eq!(look.map(|_| ()), no_such);
        let looked = looked(store, &other, &lakeside, Found::Here, now()).await;
        assert_eq!(looked.map(|_| ()), no_such);
        let removed = store.remove_domain(&other, &lakeside).await;
        assert_eq!(removed.map(|_| ()), no_such);
        // The other one may have the same, with a value of its own, and is told nothing.
        let added = store.add_domain(&other, &lakeside, "two", now()).await;
        assert_eq!(added.unwrap().value, "two");
        assert_eq!(store.domains(&admin).await.unwrap()[0].value, "one");

        store.remove_domain(&admin, &lakeside).await.unwrap();
        assert!(store.domains(&admin).await.unwrap().is_empty());
        assert_eq!(store.domains(&other).await.unwrap().len(), 1);
        assert_eq!(entries(&fixture, "domain_removed").await, "1");
    }

    #[tokio::test]
    async fn it_counts_while_the_record_was_seen_and_the_log_says_when_that_changes() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let lakeside = domain("lakeside.example");
        let start = now();
        store
            .add_domain(&admin, &lakeside, "one", start)
            .await
            .unwrap();
        let day = time::Duration::days(1);
        let look = |found, days: i32| looked(store, &admin, &lakeside, found, start + day * days);

        let is = look(Found::NoRecord, 0).await.unwrap();
        assert!(!is.is_proven(start));
        assert_eq!(entries(&fixture, "domain_proven").await, "0");
        assert!(look(Found::Here, 1).await.unwrap().is_proven(start + day));
        look(Found::Here, 2).await.unwrap();
        assert_eq!(entries(&fixture, "domain_proven").await, "1");

        // Two days without it, for whatever reason, change nothing.
        let is = look(Found::NoAnswer, 4).await.unwrap();
        assert!(is.is_proven(start + day * 4));
        assert_eq!(entries(&fixture, "domain_lost").await, "0");
        // More than three days after it was last seen it counts no more, and that is said once.
        let is = look(Found::OtherValues, 6).await.unwrap();
        assert!(!is.is_proven(start + day * 6));
        look(Found::NoRecord, 7).await.unwrap();
        assert_eq!(entries(&fixture, "domain_lost").await, "1");
        // Seen again, it counts again.
        assert!(
            look(Found::Here, 8)
                .await
                .unwrap()
                .is_proven(start + day * 8)
        );
        assert_eq!(entries(&fixture, "domain_proven").await, "2");
    }

    #[tokio::test]
    async fn a_domain_is_looked_at_once_a_minute_and_an_organization_thirty_times_an_hour() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let member = inside(store, a, &a.member).await;
        let start = now();
        let all: Vec<_> = (0..MOST_DOMAINS)
            .map(|at| domain(&format!("{at}.example")))
            .collect();
        for one in &all {
            store.add_domain(&admin, one, "one", start).await.unwrap();
        }
        // Whoever may not is not counted either.
        assert!(store.begin_look(&member, &all[0], start).await.is_err());
        store.begin_look(&admin, &all[0], start).await.unwrap();
        let soon = start + time::Duration::seconds(59);
        says(
            store.begin_look(&admin, &all[0], soon).await,
            DomainFailure::LookedJustNow,
        );
        let minute = |at: i64| start + time::Duration::minutes(at);
        for one in &all[1..] {
            store.begin_look(&admin, one, minute(0)).await.unwrap();
        }
        for at in 1..3 {
            for one in &all {
                store.begin_look(&admin, one, minute(at)).await.unwrap();
            }
        }
        // Thirty, and one that has come back meanwhile: no more than two of the next ten pass.
        let mut held = 0;
        for one in &all {
            match store.begin_look(&admin, one, minute(3)).await {
                Ok(_) => {}
                got => {
                    says(got, DomainFailure::LookedOften);
                    held += 1;
                }
            }
        }
        assert!(held >= 8, "{held}");
        // What was held back was not looked at.
        let kept = store.domains(&admin).await.unwrap();
        let last = kept.iter().find(|one| one.domain == all[9]).unwrap();
        assert_eq!(last.looked_at, Some(minute(2)));
        store.begin_look(&admin, &all[9], minute(60)).await.unwrap();
    }

    #[tokio::test]
    async fn the_daily_look_takes_those_of_more_than_a_day_and_none_of_an_ended_organization() {
        let fixture = fixture().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let admin = inside(store, a, &a.admin).await;
        let other = inside(store, b, &b.admin).await;
        let lakeside = domain("lakeside.example");
        store
            .add_domain(&admin, &lakeside, "one", now())
            .await
            .unwrap();
        store
            .add_domain(&other, &lakeside, "two", now())
            .await
            .unwrap();
        // Neither has been looked at.
        assert_eq!(store.domains_due().await.unwrap().len(), 2);
        let long_ago = now() - time::Duration::hours(25);
        looked(store, &admin, &lakeside, Found::Here, long_ago)
            .await
            .unwrap();
        looked(store, &other, &lakeside, Found::Here, now())
            .await
            .unwrap();
        let due = store.domains_due().await.unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].organization, a.organization);
        let value = store.domain_value(&due[0]).await.unwrap();
        assert_eq!(value.as_deref(), Some("one"));
        looked_daily(store, &due[0], Found::NoRecord, now())
            .await
            .unwrap();
        assert!(store.domains_due().await.unwrap().is_empty());
        // What the program found counts as what anybody found.
        let is = store.domains(&admin).await.unwrap().remove(0);
        assert_eq!(is.found, Some(Found::NoRecord));

        looked(store, &admin, &lakeside, Found::Here, long_ago)
            .await
            .unwrap();
        fixture
            .database
            .run(format!(
                "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{}', now())",
                a.organization.as_uuid()
            ))
            .await;
        assert!(store.domains_due().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn an_agent_turns_joining_on_only_with_a_yes_also_where_agents_need_none() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let lakeside = domain("lakeside.example");
        store
            .add_domain(&admin, &lakeside, "one", now())
            .await
            .unwrap();
        looked(store, &admin, &lakeside, Found::Here, now())
            .await
            .unwrap();
        let free = "UPDATE organizations SET agents_need_approval = false";
        fixture.database.run(free).await;
        let robot = agent(store, a, "robot", [91; 32]).await.0;
        let on = store.set_joins(&robot, &lakeside, true, now()).await;
        assert!(
            matches!(
                on,
                Err(Error::Management(Failure::Approval(
                    ApprovalFailure::Waits(_)
                )))
            ),
            "{on:?}"
        );
        assert!(!store.domains(&admin).await.unwrap()[0].joins);
        // To stop it waits for nobody.
        fixture
            .database
            .run("UPDATE domains SET joins = true")
            .await;
        let off = store.set_joins(&robot, &lakeside, false, now()).await;
        assert!(!off.unwrap().joins);
    }

    #[tokio::test]
    async fn joining_is_turned_on_for_a_proven_domain_by_somebody_who_just_signed_in() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let member = inside(store, a, &a.member).await;
        let lakeside = domain("lakeside.example");
        store
            .add_domain(&admin, &lakeside, "one", now())
            .await
            .unwrap();
        let on = || store.set_joins(&admin, &lakeside, true, now());
        says(on().await, DomainFailure::NotProven);
        looked(store, &admin, &lakeside, Found::Here, now())
            .await
            .unwrap();
        assert!(
            store
                .set_joins(&member, &lakeside, true, now())
                .await
                .is_err()
        );
        let long_ago = "UPDATE session_proofs SET proven_at = now() - interval '1 hour'";
        fixture.database.run(long_ago).await;
        let again = Error::from(ApprovalFailure::SignInAgain);
        assert_eq!(on().await.map(|_| ()), Err(again));
        let just_now = "UPDATE session_proofs SET proven_at = now()";
        fixture.database.run(just_now).await;
        assert!(on().await.unwrap().joins);
        on().await.unwrap();
        assert_eq!(entries(&fixture, "domain_joins_changed").await, "1");

        // Turning it off takes no new sign-in, and no proof.
        fixture.database.run(long_ago).await;
        let much_later = now() + time::Duration::days(30);
        let off = store.set_joins(&admin, &lakeside, false, much_later).await;
        assert!(!off.unwrap().joins);
        assert_eq!(entries(&fixture, "domain_joins_changed").await, "2");
    }

    #[tokio::test]
    async fn what_was_found_for_another_value_is_not_kept() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let lakeside = domain("lakeside.example");
        let add = async |value| {
            store
                .add_domain(&admin, &lakeside, value, now())
                .await
                .unwrap()
        };
        add("one").await;
        store.begin_look(&admin, &lakeside, now()).await.unwrap();
        // Removed and added again while the name servers are asked.
        store.remove_domain(&admin, &lakeside).await.unwrap();
        add("two").await;
        let is = store
            .looked(&admin, &lakeside, "one", Found::Here, now())
            .await
            .unwrap();
        assert_eq!((is.seen_at, is.found, is.looked_at), (None, None, None));
        assert_eq!(entries(&fixture, "domain_proven").await, "0");
        let due = store.domains_due().await.unwrap().remove(0);
        store
            .looked_daily(&due, "one", Found::Here, now())
            .await
            .unwrap();
        assert_eq!(store.domains(&admin).await.unwrap()[0].seen_at, None);
    }

    #[tokio::test]
    async fn a_look_that_had_no_answer_is_due_again_after_an_hour() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let lakeside = domain("lakeside.example");
        store
            .add_domain(&admin, &lakeside, "one", now())
            .await
            .unwrap();
        let minutes = time::Duration::minutes;
        for (found, ago, due) in [
            (Found::NoAnswer, 59, 0),
            (Found::NoAnswer, 61, 1),
            (Found::NoRecord, 61, 0),
            (Found::OtherValues, 23 * 60, 0),
            (Found::Here, 25 * 60, 1),
        ] {
            looked(store, &admin, &lakeside, found, now() - minutes(ago))
                .await
                .unwrap();
            let are = store.domains_due().await.unwrap().len();
            assert_eq!(are, due, "{found:?} {ago}");
        }
    }

    #[tokio::test]
    async fn of_many_that_are_added_at_once_no_more_stay_than_may_be() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        for at in 1..MOST_DOMAINS {
            let one = domain(&format!("d{at}.example"));
            store.add_domain(&admin, &one, "v", now()).await.unwrap();
        }
        let mut both = tokio::task::JoinSet::new();
        for at in 0..8 {
            let (store, admin) = (store.clone(), admin.clone());
            both.spawn(async move {
                let one = domain(&format!("more{at}.example"));
                store.add_domain(&admin, &one, "v", now()).await.is_ok()
            });
        }
        let added = both.join_all().await.into_iter().filter(|added| *added);
        assert_eq!(added.count(), 1);
        assert_eq!(store.domains(&admin).await.unwrap().len(), MOST_DOMAINS);
    }

    /// How many wait for what another holds in this database.
    async fn waiting(fixture: &Fixture) -> String {
        let waiting = "SELECT count(*)::text FROM pg_stat_activity
            WHERE datname = current_database() AND wait_event_type = 'Lock'";
        fixture.database.value(waiting.to_owned()).await
    }

    /// A look that the count refuses puts back when it was looked at last, unless somebody has looked since.
    #[tokio::test]
    async fn a_look_that_is_held_back_takes_back_no_later_one() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let lakeside = domain("lakeside.example");
        store
            .add_domain(&admin, &lakeside, "one", now())
            .await
            .unwrap();
        while store
            .may_look_at_a_domain(a.organization, now())
            .await
            .unwrap()
            == MayTry::Now
        {}
        // Another copy, which has not read yet that there were too many, and waits to read it.
        let other = open(&fixture.database.url()).await;
        let mut holder = fixture.database.superuser().await;
        let holds = "BEGIN; LOCK TABLE tries IN EXCLUSIVE MODE";
        holder.execute(holds).await.unwrap();
        let (by, name, start) = (admin.clone(), lakeside.clone(), now());
        let looks = tokio::spawn(async move { other.begin_look(&by, &name, start).await });
        let is_waiting = async || waiting(&fixture).await == "1";
        until("the count is waited for", is_waiting).await;
        let since = "UPDATE domains SET looked_at = looked_at + interval '5 seconds'";
        fixture.database.run(since).await;
        holder.execute("COMMIT").await.unwrap();
        says(looks.await.unwrap(), DomainFailure::LookedOften);
        let kept = store.domains(&admin).await.unwrap();
        assert_eq!(kept[0].looked_at, Some(start + time::Duration::seconds(5)));
    }

    #[tokio::test]
    async fn one_that_is_removed_while_it_is_asked_about_stays_removed() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let lakeside = domain("lakeside.example");
        store
            .add_domain(&admin, &lakeside, "one", now())
            .await
            .unwrap();
        let due = store.domains_due().await.unwrap();
        store.remove_domain(&admin, &lakeside).await.unwrap();
        assert_eq!(store.domain_value(&due[0]).await.unwrap(), None);
        looked_daily(store, &due[0], Found::Here, now())
            .await
            .unwrap();
        assert!(store.domains(&admin).await.unwrap().is_empty());
        assert_eq!(entries(&fixture, "domain_proven").await, "0");
    }
}
