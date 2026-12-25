//! Limits on tries (ticket 10b).
//!
//! They are counted in the database, so they hold over all copies of the program. Counting must not
//! become the way to keep Hallkeep busy, so three things keep it small:
//!
//! - What the database said has to wait is remembered here until then, for a few seconds at most, and
//!   is refused without asking again. That something may be tried is never remembered, but for a
//!   secret that worked a moment ago.
//! - What is counted waits in a line that has half of the connections it works over, in which each
//!   network goes in turn and someone who is known goes first.
//! - Refusals are counted here, and written to the audit log now and then as one entry.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_core::{
    ASKS, Actor, Asking, Attempt, CameFrom, Event, Given, Growing, MayTry, OWN_TRIES, PersonId,
    Rate, Tries, Try,
};
use time::{Duration, OffsetDateTime};
use tokio::time::Instant;
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::keys::UNKNOWN_KEYS;
use crate::scope::{Limits, System, Tx};
use crate::turns::Caller;
use crate::{Lane, Store};

/// How long it is remembered that something has to wait. It can have been let off since, by another
/// copy of the program.
const REMEMBERED: Duration = Duration::seconds(10);
/// How long a secret that worked is not counted.
const GOOD_FOR: Duration = Duration::minutes(5);
/// What there is no turn for is told to come back after this.
const NO_ROOM: Duration = Duration::SECOND;
/// How many of each are remembered. With more, all are forgotten, and the database is asked again.
const MOST: usize = 10_000;

/// The hash of something with what kind of thing it is, so that no two kinds are ever the same.
fn hashed(kind: &str, parts: &[&[u8]]) -> [u8; 32] {
    let mut all = Vec::from(kind);
    for part in parts {
        all.push(0);
        // So that nobody can move a letter from one part to the next.
        all.extend(part.len().to_be_bytes());
        all.extend(*part);
    }
    let mut hash = [0; 32];
    hash.copy_from_slice(digest(&SHA256, &all).as_ref());
    hash
}

fn secret(what: Try, about: &[u8]) -> (&'static str, [u8; 32]) {
    (what.as_str(), hashed("secret", &[about]))
}

/// Where someone comes from, which many people can share. IPv6 gives each customer a network of
/// their own, of which the first half of the address is the name. All that come from nowhere are together.
pub(crate) fn network(from: Option<CameFrom>) -> [u8; 32] {
    let address = from.map(|CameFrom(address)| address.to_canonical());
    match address {
        None => hashed("nowhere", &[]),
        Some(std::net::IpAddr::V4(address)) => hashed("network", &[&address.octets()]),
        Some(std::net::IpAddr::V6(address)) => {
            let network = address.to_bits() >> 64 << 64;
            hashed("network", &[&network.to_be_bytes()])
        }
    }
}

pub(crate) fn person(id: PersonId) -> [u8; 32] {
    hashed("person", &[id.as_uuid().as_bytes()])
}

/// The same thing, however it was typed.
fn plain(about: &[u8]) -> Vec<u8> {
    let text = std::str::from_utf8(about).map(|text| text.trim().to_lowercase());
    text.map_or_else(|_| about.to_vec(), String::into_bytes)
}

#[derive(Clone, Copy)]
enum Limit {
    Rate(Rate),
    Growing(Growing),
}

/// One of the things that a try counts for.
#[derive(Clone, Copy)]
struct Counted {
    kind: &'static str,
    what: [u8; 32],
    limit: Limit,
}

/// All that a try counts for, in the order in which their rows are locked. The network is last: it is
/// what most others wait for.
fn counted(attempt: &Attempt<'_>, known: Option<PersonId>) -> Vec<Counted> {
    let limits = attempt.what.limits();
    let one = |what, limit| Counted {
        kind: attempt.what.as_str(),
        what,
        limit,
    };
    let place = known.map_or_else(|| network(attempt.from), person);
    let about = attempt.about.map(plain);
    let mut all = Vec::with_capacity(3);
    if let (Some(about), Some(growing)) = (&about, limits.of_one) {
        let what = hashed("one", &[&place, about]);
        all.push(one(what, Limit::Growing(growing)));
    }
    if known.is_some() {
        all.push(one(place, Limit::Rate(OWN_TRIES)));
        return all;
    }
    if let (Some(about), Some(rate)) = (&about, limits.of_person) {
        all.push(one(hashed("everywhere", &[about]), Limit::Rate(rate)));
    }
    all.push(one(place, Limit::Rate(limits.of_network)));
    all
}

/// What this copy of the program remembers between tries.
#[derive(Default)]
pub(crate) struct Memory(Mutex<Remembered>);

#[derive(Default)]
struct Remembered {
    /// What has to wait, until when, and until when this is believed.
    held: HashMap<(&'static str, [u8; 32]), (OffsetDateTime, OffsetDateTime)>,
    /// Secrets that worked, and until when they are not counted.
    good: HashMap<(&'static str, [u8; 32]), OffsetDateTime>,
    /// How many tries of a secret were counted of which nobody has said how they went.
    open: HashMap<(&'static str, [u8; 32]), u32>,
    refused: HashMap<&'static str, u32>,
}

impl Memory {
    fn lock(&self) -> MutexGuard<'_, Remembered> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How long this try has to wait, as far as is known here.
    fn held(&self, counted: &[Counted], now: OffsetDateTime) -> Option<OffsetDateTime> {
        let held = &self.lock().held;
        let until = counted.iter().filter_map(|one| {
            let (until, believed) = held.get(&(one.kind, one.what))?;
            (now < *until && now < *believed).then_some(*until)
        });
        until.max()
    }

    fn hold(&self, one: &Counted, until: OffsetDateTime, now: OffsetDateTime) {
        let held = &mut self.lock().held;
        if held.len() >= MOST {
            held.clear();
        }
        held.insert((one.kind, one.what), (until, now + REMEMBERED));
    }

    fn let_off(&self, counted: &[Counted]) {
        let held = &mut self.lock().held;
        for one in counted {
            held.remove(&(one.kind, one.what));
        }
    }

    /// A secret that works no more is counted again.
    pub fn forget(&self, what: Try, about: &[u8]) {
        let secret = secret(what, about);
        self.lock().good.remove(&secret);
    }

    fn refuse(&self, what: Try, wait: Duration) -> MayTry {
        let refused = &mut self.lock().refused;
        let count = refused.entry(what.as_str()).or_default();
        *count = count.saturating_add(1);
        // Whole seconds, and never too few.
        MayTry::After(Duration::seconds(wait.whole_seconds() + 1))
    }
}

impl Tx<System> {
    /// Counts one more for this, or says until when it has to wait, and then counts nothing.
    async fn count(
        &mut self,
        one: &Counted,
        now: OffsetDateTime,
    ) -> Result<Option<OffsetDateTime>> {
        // `held_until` can be long past: a rate has as much left as that is ago.
        let done = match one.limit {
            Limit::Rate(rate) => {
                sqlx::query(
                    "INSERT INTO tries AS t (kind, what, held_until, kept_until)
                    VALUES ($1, $2, $3::timestamptz - $4::interval + $5::interval,
                        $3::timestamptz + $5::interval)
                    ON CONFLICT (kind, what) DO UPDATE SET
                        held_until = greatest(t.held_until, excluded.held_until - $5::interval)
                            + $5::interval,
                        kept_until = greatest(t.kept_until, $3::timestamptz) + $5::interval
                    WHERE t.held_until <= $3",
                )
                .bind(one.kind)
                .bind(one.what.as_slice())
                .bind(now)
                .bind(rate.every * rate.at_once.saturating_sub(1))
                .bind(rate.every)
            }
            // Those that come at once do so in no order, so what holds nothing back is no time at all.
            Limit::Growing(growing) => {
                sqlx::query(
                    "INSERT INTO tries AS t (kind, what, counted, held_until, kept_until)
                    VALUES ($1, $2, 1, '-infinity', $3::timestamptz + $7::interval)
                    ON CONFLICT (kind, what) DO UPDATE SET (counted, held_until, kept_until) = (
                        SELECT tried,
                            CASE WHEN wait > interval '0' THEN $3::timestamptz + wait
                                ELSE '-infinity' END,
                            $3::timestamptz + wait + $7::interval
                        FROM (SELECT CASE WHEN t.kept_until <= $3 THEN 1 ELSE t.counted + 1 END) AS a (tried),
                            LATERAL (SELECT CASE WHEN tried < $4 THEN interval '0'
                                ELSE least($5::interval * power(2, least(tried - $4, 30)), $6::interval)
                                END) AS b (wait))
                    WHERE t.held_until <= $3",
                )
                .bind(one.kind)
                .bind(one.what.as_slice())
                .bind(now)
                .bind(i32::try_from(growing.free).unwrap_or(i32::MAX))
                .bind(growing.first)
                .bind(growing.longest)
                .bind(growing.forgotten)
            }
        };
        if done.execute(self.connection()).await?.rows_affected() == 1 {
            return Ok(None);
        }
        let until =
            sqlx::query_scalar("SELECT held_until FROM tries WHERE kind = $1 AND what = $2");
        let until = until.bind(one.kind).bind(one.what.as_slice());
        Ok(Some(until.fetch_one(self.connection()).await?))
    }

    /// One that worked does not count. What it is about begins anew: whoever that is, they are here.
    async fn uncount(&mut self, one: &Counted) -> Result<()> {
        let done = match one.limit {
            Limit::Rate(rate) => sqlx::query(
                "UPDATE tries SET held_until = held_until - $3::interval,
                    kept_until = kept_until - $3::interval
                WHERE kind = $1 AND what = $2",
            )
            .bind(one.kind)
            .bind(one.what.as_slice())
            .bind(rate.every),
            Limit::Growing(_) => sqlx::query("DELETE FROM tries WHERE kind = $1 AND what = $2")
                .bind(one.kind)
                .bind(one.what.as_slice()),
        };
        done.execute(self.connection()).await?;
        Ok(())
    }
}

impl Store {
    /// The person who signed in where this is tried, as the cookie says that the browser shows. When
    /// the try is about somebody, only if it is about them.
    async fn known_there(&self, attempt: &Attempt<'_>) -> Result<Option<PersonId>> {
        let Some(cookie) = attempt.session else {
            return Ok(None);
        };
        let somebody = attempt.what.is_about_a_person();
        let about = attempt.about.filter(|_| somebody).map(|about| {
            let id = Uuid::from_slice(about).ok();
            (id, String::from_utf8(plain(about)).unwrap_or_default())
        });
        let about = &about;
        self.system(System::FindSession, |mut tx| async move {
            let whose = sqlx::query_scalar("SELECT person_id FROM sessions WHERE cookie_hash = $1")
                .bind(cookie.as_slice())
                .fetch_optional(tx.connection());
            let Some(whose) = whose.await?.map(PersonId::from_uuid) else {
                return Ok((tx.enter(System::Tries).await?, None));
            };
            let Some((id, address)) = about else {
                return Ok((tx.enter(System::Tries).await?, Some(whose)));
            };
            let mut tx = tx.as_person(whose).await?;
            let theirs = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM person_emails WHERE person_id = $1
                    AND verified_at IS NOT NULL
                    AND lower(address COLLATE \"C\") = lower($2 COLLATE \"C\"))",
            )
            .bind(whose.as_uuid())
            .bind(address);
            let theirs: bool = theirs.fetch_one(tx.connection()).await?;
            let theirs = theirs || *id == Some(whose.as_uuid());
            Ok((tx.enter(System::Tries).await?, theirs.then_some(whose)))
        })
        .await
    }

    /// Counts a try in its turn, or gives what holds it back. This goes on when whoever asked has gone
    /// away: their turn would otherwise be free only when the connection they left behind is.
    async fn count(
        &self,
        what: Try,
        counted: &Arc<[Counted]>,
        caller: Caller,
        now: OffsetDateTime,
    ) -> Result<Option<OffsetDateTime>> {
        let (line, id, lane) = if what == Try::UnknownKey {
            (&self.callers, UNKNOWN_KEYS, self.judging.clone())
        } else {
            let (pool, open) = (self.pool.clone(), self.open.clone());
            (&self.counting, Uuid::nil(), Lane { pool, open })
        };
        let until = Instant::now() + self.patience / 2;
        let Ok(turn) = line.wait(id, Some(caller), until).await else {
            return Ok(Some(now + NO_ROOM));
        };
        // Those before it can have found that out.
        if let Some(until) = self.memory.held(counted, now) {
            return Ok(Some(until));
        }
        let (store, counted) = (self.over(&lane, Limits::USUAL), counted.clone());
        let counting = tokio::spawn(async move {
            let held = Mutex::new(None);
            let (all, holds) = (&counted, &held);
            let done = store.system(System::Tries, |mut tx| async move {
                for one in all.iter() {
                    if let Some(until) = tx.count(one, now).await? {
                        *holds.lock().unwrap_or_else(PoisonError::into_inner) = Some((*one, until));
                        // So that nothing is saved of what was counted before.
                        return Err(Error::Busy);
                    }
                }
                Ok((tx, ()))
            });
            let done = done.await;
            turn.done();
            let held = held.into_inner().unwrap_or_else(PoisonError::into_inner);
            if let Some((one, until)) = held {
                store.memory.hold(&one, until, now);
                return Ok(Some(until));
            }
            done.map(|()| None)
        });
        counting.await.map_err(|_| Error::Busy)?
    }

    /// Writes down how many tries this copy of the program refused, one entry for each kind.
    pub(crate) async fn note_refused(&self) -> Result<()> {
        let refused = std::mem::take(&mut self.memory.lock().refused);
        let events = refused.iter().map(|(what, count)| Event::TriesRefused {
            what: (*what).to_owned(),
            count: *count,
        });
        let events: &Vec<_> = &events.collect();
        if events.is_empty() {
            return Ok(());
        }
        let noted = self.system(System::Upkeep, |mut tx| async move {
            for event in events {
                tx.record(Actor::System, event).await?;
            }
            Ok((tx, ()))
        });
        let noted = noted.await;
        if noted.is_err() {
            let again = &mut self.memory.lock().refused;
            for (what, count) in refused {
                let sum = again.entry(what).or_default();
                *sum = sum.saturating_add(count);
            }
        }
        noted
    }
}

impl Tries for Store {
    async fn may_try(&self, attempt: Attempt<'_>, now: OffsetDateTime) -> Result<MayTry> {
        let what = attempt.what;
        let secret = attempt.about.filter(|_| what.is_about_the_secret());
        let secret = secret.map(|about| self::secret(what, about));
        if let Some(secret) = secret
            && self.memory.lock().good.get(&secret) > Some(&now)
        {
            return Ok(MayTry::Now);
        }
        let known = self.known_there(&attempt).await?;
        let counted: Arc<[_]> = counted(&attempt, known).into();
        let held = match self.memory.held(&counted, now) {
            Some(until) => Some(until),
            None => {
                let caller =
                    known.map_or_else(|| Caller::Network(network(attempt.from)), Caller::Person);
                self.count(what, &counted, caller, now).await?
            }
        };
        if let Some(until) = held {
            return Ok(self.memory.refuse(what, until - now));
        }
        if let Some(secret) = secret {
            let open = &mut self.memory.lock().open;
            if open.len() >= MOST {
                open.clear();
            }
            *open.entry(secret).or_default() += 1;
        }
        Ok(MayTry::Now)
    }

    async fn it_worked(&self, attempt: Attempt<'_>, now: OffsetDateTime) -> Result<()> {
        if let Some(about) = attempt.about.filter(|_| attempt.what.is_about_the_secret()) {
            let secret = secret(attempt.what, about);
            let memory = &mut *self.memory.lock();
            if let Some(open) = memory.open.get_mut(&secret) {
                *open -= 1;
                if *open == 0 {
                    memory.open.remove(&secret);
                }
            } else {
                // It was not counted.
                return Ok(());
            }
            if memory.good.len() >= MOST {
                memory.good.clear();
            }
            memory.good.insert(secret, now + GOOD_FOR);
        }
        let known = self.known_there(&attempt).await?;
        let counted = &counted(&attempt, known);
        self.system(System::Tries, |mut tx| async move {
            for one in counted {
                tx.uncount(one).await?;
            }
            Ok((tx, ()))
        })
        .await?;
        self.memory.let_off(counted);
        Ok(())
    }
}

impl Asking for Store {
    async fn take_requests(
        &self,
        caller: [u8; 32],
        most: u32,
        now: OffsetDateTime,
    ) -> Result<Given> {
        let (id, who) = self.known.line_of(&caller);
        let (store, turn) = self.judge(id, who).await?;
        let given = store.system(System::Tries, |mut tx| async move {
            // `counted` is how many of them this gives.
            let given: Option<i32> = sqlx::query_scalar(
                "INSERT INTO tries AS t (kind, what, counted, held_until, kept_until)
                SELECT 'asks', $1, given, now - so_many + given * every, now + given * every
                FROM (SELECT $2::timestamptz, $3::interval, $4::interval, least($5, $6))
                    AS a (now, every, so_many, given)
                ON CONFLICT (kind, what) DO UPDATE SET (counted, held_until, kept_until) = (
                    SELECT given, since + given * $3::interval,
                        since + given * $3::interval + $4::interval
                    FROM (SELECT greatest(t.held_until, $2::timestamptz - $4::interval)) AS b (since),
                        LATERAL (SELECT least($5, 1 + floor(extract(epoch FROM $2::timestamptz - since)
                            / extract(epoch FROM $3::interval)))::integer) AS c (given))
                WHERE t.held_until <= $2
                RETURNING counted",
            )
            .bind(caller.as_slice())
            .bind(now)
            .bind(ASKS.every)
            .bind(ASKS.every * ASKS.at_once.saturating_sub(1))
            .bind(i32::try_from(most.max(1)).unwrap_or(i32::MAX))
            .bind(i32::try_from(ASKS.at_once).unwrap_or(i32::MAX))
            .fetch_optional(tx.connection())
            .await?;
            let given = match given {
                Some(given) => Given::Requests(given.unsigned_abs()),
                None => {
                    let until: OffsetDateTime = sqlx::query_scalar(
                        "SELECT held_until FROM tries WHERE kind = 'asks' AND what = $1",
                    )
                    .bind(caller.as_slice())
                    .fetch_one(tx.connection())
                    .await?;
                    Given::After(until - now)
                }
            };
            Ok((tx, given))
        });
        let given = given.await;
        turn.done();
        given
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use hallkeep_core::Sessions;
    use hallkeep_core::SignedInBy;
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::Fixture;

    const NOW: MayTry = MayTry::Now;

    fn now() -> OffsetDateTime {
        // As exact as Postgres keeps it.
        let now = OffsetDateTime::now_utc();
        now.replace_microsecond(now.microsecond()).unwrap()
    }

    fn from(address: &str) -> Option<CameFrom> {
        Some(CameFrom(address.parse::<IpAddr>().unwrap()))
    }

    fn about<'a>(what: Try, about: &'a str, address: &str) -> Attempt<'a> {
        Attempt {
            what,
            about: Some(about.as_bytes()),
            from: from(address),
            session: None,
        }
    }

    fn after(seconds: i64) -> MayTry {
        MayTry::After(Duration::seconds(seconds + 1))
    }

    /// Another copy of the program, which remembers nothing of what this one was told.
    async fn copy(fixture: &Fixture) -> Store {
        Store::open(&fixture.database.url()).await.unwrap()
    }

    /// Tries over and over until it has to wait, at one moment. Says how many were good.
    async fn use_up(store: &Store, attempt: Attempt<'_>, at: OffsetDateTime) -> u32 {
        let mut good = 0;
        while store.may_try(attempt, at).await.unwrap() == NOW {
            good += 1;
            assert!(good < 2_000, "this never ends");
        }
        good
    }

    #[tokio::test]
    async fn of_50_at_once_over_two_copies_only_so_many_are_looked_at() {
        let fixture = Fixture::create().await;
        let copies = [copy(&fixture).await, copy(&fixture).await];
        let mut all = JoinSet::new();
        for turn in 0..50 {
            let store = copies[turn % 2].clone();
            all.spawn(async move {
                let robin = about(Try::Password, "robin@example.com", "192.0.2.1");
                store.may_try(robin, now()).await.unwrap()
            });
        }
        let all = all.join_all().await;
        let good = all.iter().filter(|one| **one == NOW).count();
        // Ten that hold nothing back. The last of them makes the next one wait.
        assert_eq!(good, 10);
    }

    #[tokio::test]
    async fn each_that_does_not_work_holds_the_next_one_back_for_longer() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let robin = about(Try::SecondStep, "robin", "192.0.2.1");
        let mut at = now();
        assert_eq!(use_up(store, robin, at).await, 10);
        for wait in [10, 20, 40, 80, 160, 320, 640, 900, 900] {
            assert_eq!(store.may_try(robin, at).await, Ok(after(wait)));
            // Another copy says so too, and not a moment before it is over.
            let other = copy(&fixture).await;
            let soon = at + Duration::seconds(wait) - Duration::MICROSECOND;
            assert_eq!(other.may_try(robin, soon).await, Ok(after(0)));
            at += Duration::seconds(wait);
            assert_eq!(other.may_try(robin, at).await, Ok(NOW));
        }
        // After a day without any, it begins anew.
        at += Duration::minutes(15) + Duration::DAY;
        assert_eq!(use_up(&copy(&fixture).await, robin, at).await, 10);
        // One that works does that too.
        store.it_worked(robin, at).await.unwrap();
        assert_eq!(use_up(store, robin, at).await, 10);
    }

    #[tokio::test]
    async fn nobody_makes_the_tries_of_someone_else_run_out() {
        let fixture = Fixture::create().await;
        let (store, at) = (&fixture.store, now());
        let member = &fixture.a.member;
        let cookie = [9; 32];
        let by = SignedInBy::Passkey;
        let session = store.start_session(member.person, by, cookie, at).await;
        let session = session.unwrap().unwrap();
        let address = "SELECT address FROM person_emails WHERE verified_at IS NOT NULL
            AND person_id = ";
        let address = format!("{address}'{}'", member.person.as_uuid());
        let address = fixture.database.value(address).await;

        // A stranger with as many networks as they need. A password is not held back by them.
        let use_all = async |what, typed: &str| {
            let mut good = 0;
            for network in 0..12 {
                let theirs = format!("198.51.100.{network}");
                good += use_up(store, about(what, typed, &theirs), at).await;
            }
            good
        };
        assert_eq!(use_all(Try::Password, &address).await, 120);
        let elsewhere = about(Try::Password, &address, "192.0.2.1");
        assert_eq!(store.may_try(elsewhere, at).await, Ok(NOW));
        store.it_worked(elsewhere, at).await.unwrap();
        // Of what there is an end to, a new browser waits like anyone.
        assert_eq!(use_all(Try::EmailCodeSent, &address).await, 40);
        let letter = about(Try::EmailCodeSent, &address, "192.0.2.1");
        assert_eq!(store.may_try(letter, at).await, Ok(after(14 * 60)));
        // Where they signed in once they do not, however that session ended, and however the address
        // is typed.
        store.end_session(member.person, session, at).await.unwrap();
        let capitals = format!(" {} ", address.to_uppercase());
        for (what, typed) in [
            (Try::Password, &address),
            (Try::EmailCodeSent, &address),
            (Try::EmailCodeSent, &capitals),
        ] {
            let there = Attempt {
                session: Some(cookie),
                ..about(what, typed, "198.51.100.1")
            };
            assert_eq!(store.may_try(there, at).await, Ok(NOW));
            store.it_worked(there, at).await.unwrap();
        }
        let id = member.person.as_uuid();
        let there = Attempt {
            about: Some(id.as_bytes()),
            session: Some(cookie),
            ..elsewhere
        };
        assert_eq!(use_up(store, there, at).await, 10);
        // Their cookie is worth nothing for anybody else's address, nor is one that nobody has.
        for (typed, cookie) in [("other@example.com", cookie), (&address, [8; 32])] {
            use_all(Try::EmailCodeSent, typed).await;
            let there = Attempt {
                session: Some(cookie),
                ..about(Try::EmailCodeSent, typed, "192.0.2.1")
            };
            assert_ne!(store.may_try(there, at).await, Ok(NOW), "{typed}");
        }
    }

    /// Whether the address is anybody's is never looked up, so there is nothing to tell apart.
    #[tokio::test]
    async fn the_answers_do_not_say_whether_a_person_exists() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let at = now();
        let mut said = Vec::new();
        for (address, network) in [
            ("shared@example.com", "192.0.2.1"),
            ("nobody@example.com", "192.0.2.2"),
        ] {
            let mut answers = Vec::new();
            for step in 0..14 {
                let at = at + Duration::seconds(step * 5);
                let attempt = about(Try::Password, address, network);
                answers.push(store.may_try(attempt, at).await.unwrap());
            }
            said.push(answers);
        }
        assert!(
            said[0].contains(&NOW) && said[0].contains(&after(5)),
            "{said:?}"
        );
        assert_eq!(said[0], said[1]);
    }

    #[tokio::test]
    async fn a_network_has_so_many_and_gets_more_with_time() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let start = now();
        let ask = |address: &str| Attempt {
            what: Try::PasskeyAnswered,
            about: None,
            from: from(address),
            session: None,
        };
        let rate = Try::PasskeyAnswered.limits().of_network;
        // One customer of an internet provider, however many addresses they have.
        for last in 0..rate.at_once {
            let address = format!("2001:db8:1:2:{last:x}::{last:x}");
            assert_eq!(store.may_try(ask(&address), start).await, Ok(NOW));
        }
        let same = ask("2001:db8:1:2:ffff::1");
        assert_eq!(
            store.may_try(same, start).await,
            Ok(after(rate.every.whole_seconds()))
        );
        for other in ["2001:db8:1:3::1", "192.0.2.1"] {
            assert_eq!(store.may_try(ask(other), start).await, Ok(NOW));
        }
        // IPv4 written as IPv6 is the same machine, and what nothing is known of is one network.
        let ways = ["192.0.2.1", "::ffff:192.0.2.1"].map(|one| network(from(one)));
        assert_eq!(ways[0], ways[1]);
        assert_ne!(network(None), network(from("::")));

        let later = start + rate.every * 3;
        assert_eq!(use_up(store, same, later).await, 3);
        // One that worked does not count.
        store.it_worked(same, later).await.unwrap();
        assert_eq!(use_up(store, same, later).await, 1);
        // However long it was, there are never more.
        let long = later + Duration::DAY;
        assert_eq!(use_up(store, same, long).await, rate.at_once);
    }

    /// Where failures with one thing are many, another way in is open: a passkey is not held back by
    /// failed passwords, not even from the same machine.
    #[tokio::test]
    async fn failed_passwords_do_not_hold_back_a_passkey() {
        let fixture = Fixture::create().await;
        let (store, at) = (&fixture.store, now());
        for number in 0..300 {
            let address = format!("person{number}@example.com");
            let one = about(Try::Password, &address, "192.0.2.1");
            assert_eq!(store.may_try(one, at).await, Ok(NOW));
        }
        let one = about(Try::Password, "robin@example.com", "192.0.2.1");
        assert_ne!(store.may_try(one, at).await, Ok(NOW));
        for what in [Try::PasskeyAsked, Try::PasskeyAnswered, Try::SignInBegun] {
            let one = Attempt {
                what,
                about: None,
                ..one
            };
            assert_eq!(store.may_try(one, at).await, Ok(NOW), "{what:?}");
        }
    }

    /// Someone in the same office as a machine that never stops, in a browser that knows them.
    #[tokio::test]
    async fn who_signed_in_before_is_not_counted_with_their_neighbours() {
        let fixture = Fixture::create().await;
        let (store, at) = (&fixture.store, now());
        let stranger = Attempt {
            what: Try::SignInBegun,
            about: None,
            from: from("192.0.2.1"),
            session: None,
        };
        let person = fixture.a.member.person;
        let session = store.start_session(person, SignedInBy::Passkey, [9; 32], at);
        session.await.unwrap().unwrap();
        assert_eq!(use_up(store, stranger, at).await, 1000);
        let known = Attempt {
            session: Some([9; 32]),
            ..stranger
        };
        assert_eq!(use_up(store, known, at).await, OWN_TRIES.at_once);
        let made_up = Attempt {
            session: Some([8; 32]),
            ..stranger
        };
        assert_ne!(store.may_try(made_up, at).await, Ok(NOW));
    }

    #[tokio::test]
    async fn a_key_that_worked_is_not_counted_until_it_works_no_more() {
        let fixture = Fixture::create().await;
        let (store, at) = (&fixture.store, now());
        let key = "one key";
        let good = about(Try::UnknownKey, key, "192.0.2.1");
        let count = async || {
            let count = "SELECT count(*) FROM tries WHERE kind = 'unknown_key' AND counted > 0";
            fixture.database.value(count).await
        };
        assert_eq!(store.may_try(good, at).await, Ok(NOW));
        assert_eq!(count().await, "1");
        store.it_worked(good, at).await.unwrap();
        for _ in 0..200 {
            assert_eq!(store.may_try(good, at).await, Ok(NOW));
            store.it_worked(good, at).await.unwrap();
        }
        assert_eq!(count().await, "0");
        // For five minutes. A wrong one is held back in the meantime, and not this one.
        for number in 0..300 {
            let wrong = format!("wrong {number}");
            let wrong = about(Try::UnknownKey, &wrong, "192.0.2.1");
            assert_eq!(store.may_try(wrong, at).await, Ok(NOW));
        }
        let wrong = about(Try::UnknownKey, "wrong", "192.0.2.1");
        assert_ne!(store.may_try(wrong, at).await, Ok(NOW));
        let still = at + GOOD_FOR - Duration::MICROSECOND;
        assert_eq!(store.may_try(good, still).await, Ok(NOW));
        store.memory.forget(Try::UnknownKey, key.as_bytes());
        assert_ne!(store.may_try(good, at).await, Ok(NOW));
    }

    #[tokio::test]
    async fn refusals_are_one_entry_and_not_one_for_each() {
        let fixture = Fixture::create().await;
        let (store, at) = (&fixture.store, now());
        fixture
            .database
            .run("DELETE FROM audit_log WHERE kind = 'none'")
            .await;
        let entries = "SELECT coalesce(string_agg(kind || ' ' || details::text, ',' ORDER BY details::text), '')
            FROM audit_log WHERE kind = 'tries_refused'";
        store.remove_expired().await.unwrap();
        assert_eq!(fixture.database.value(entries).await, "");
        let robin = about(Try::Password, "robin", "192.0.2.1");
        use_up(store, robin, at).await;
        for _ in 0..999 {
            assert_ne!(store.may_try(robin, at).await, Ok(NOW));
        }
        use_up(store, about(Try::EmailCode, "robin", "192.0.2.1"), at).await;
        store.remove_expired().await.unwrap();
        let said = fixture.database.value(entries).await;
        assert_eq!(said.matches("tries_refused").count(), 2, "{said}");
        assert!(said.contains("1000") && !said.contains("robin"), "{said}");
        store.remove_expired().await.unwrap();
        assert_eq!(fixture.database.value(entries).await, said);
    }

    #[tokio::test]
    async fn what_a_caller_of_the_api_may_ask_is_counted_over_all_copies() {
        let fixture = Fixture::create().await;
        let copies = [copy(&fixture).await, copy(&fixture).await];
        let (caller, at) = ([1; 32], now());
        let mut all = JoinSet::new();
        for turn in 0..40 {
            let store = copies[turn % 2].clone();
            all.spawn(async move { store.take_requests(caller, 3, at).await.unwrap() });
        }
        let given = all.join_all().await.into_iter().map(|given| match given {
            Given::Requests(given) => given,
            Given::After(wait) => {
                assert_eq!(wait, ASKS.every);
                0
            }
        });
        assert_eq!(given.sum::<u32>(), ASKS.at_once);
        let [one, other] = &copies;
        assert_eq!(
            other.take_requests([2; 32], 0, at).await,
            Ok(Given::Requests(1))
        );
        let soon = at + ASKS.every * 7;
        assert_eq!(
            one.take_requests(caller, 50, soon).await,
            Ok(Given::Requests(7))
        );
        assert_eq!(
            other.take_requests(caller, 1, soon).await,
            Ok(Given::After(ASKS.every))
        );
        let long = at + Duration::DAY;
        assert_eq!(
            one.take_requests(caller, 500, long).await,
            Ok(Given::Requests(100))
        );
    }
}
