//! Limits on tries (ticket 10b).
//!
//! They are counted in the database, so they hold over all copies of the program. Counting must not
//! become the way to keep Hallkeep busy, so four things keep it small:
//!
//! - What the database said has to wait is remembered here until then, for a few seconds at most, and
//!   is refused without asking again. That something may be tried is never remembered.
//! - What comes at once for the same count is counted together, so an office whose people all come at
//!   nine, or a machine that never stops, is one statement after the other and not thousands.
//! - Counting waits in a line that has half of the connections it works over, in which each network
//!   goes in turn and someone who is known goes first.
//! - Refusals are counted here, and written to the audit log now and then as one entry.
//!
//! Whoever tried something that was good is not turned away when the count cannot be put right. They
//! wait for it as long as for a turn, since a slow server would otherwise have their next step to do as
//! well, just when it is behind. Then it goes on without them.

use std::collections::HashMap;
use std::future::Future;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration as Pause;

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_core::{
    A_MOMENT, ASKS, Actor, AppId, Asking, Attempt, CODE_LASTS, CameFrom, Event, Failure, Growing,
    LETTERS_OF_OWN_CUSTOMERS, MayTry, OWN_TRIES, OrganizationId, PersonId, Rate, Ref, Storage,
    TRIES_OF_APPS, Tries, Try,
};
use time::{Duration, OffsetDateTime};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::keys::UNKNOWN_KEYS;
use crate::scope::{Anywhere, InOrganization, Limits, System, Tx};
use crate::together::Together;
use crate::turns::{Caller, Turn};

/// How long it is remembered that something has to wait. It can have been let off since, by another
/// copy of the program.
const REMEMBERED: Duration = Duration::seconds(10);
/// The pauses between the times that something is tried which nobody waits for, in milliseconds. That
/// is for a minute in all.
const PAUSES: [u64; 8] = [250, 500, 1000, 2000, 4000, 8000, 16_000, 32_000];
/// A try that there is no turn for is told to come back after this.
const NO_ROOM: Duration = Duration::SECOND;
/// The digits of a letter to somebody who signs up can come back for so long, since they work no longer.
const AWAITED: Duration = CODE_LASTS;
/// Most people have typed their digits by then, and each that is right makes room for another letter.
const DIGITS_TAKE: Duration = Duration::minutes(2);
/// How often the log says, of each setting, that people who sign up wait because of it.
const SAID_EVERY: Duration = Duration::minutes(10);
/// How many of each are remembered. With more, all are forgotten, and the database is asked again.
const MOST: usize = 10_000;

/// How many entries one network, or one person who is signed in, can make with what apps send wrong and
/// with being turned away, in one organization's log, or in that of none, in each copy of the program.
/// Anyone can name an app and send nonsense, and an entry is kept for long. What there is more of is
/// counted into one.
const NOTED: Rate = Rate {
    at_once: 300,
    every: Duration::seconds(10),
};

/// As much of that can be about one app. So an app that is set up wrong, or that somebody plays with,
/// leaves room for what is wrong with the others.
const NOTED_OF_AN_APP: Rate = Rate {
    at_once: 100,
    every: Duration::seconds(10),
};

/// What all strangers together can make, however many networks they have. Those who are signed in are
/// only as many as there are.
const NOTED_OF_STRANGERS: Rate = Rate {
    at_once: 1000,
    every: Duration::seconds(5),
};

const LETTERS_SETTING: &str = "HALLKEEP_SIGN_UP_LETTERS_A_DAY";
const DOMAINS_SETTING: &str = "HALLKEEP_SIGN_UP_SHARED_DOMAINS";

/// The letters of all organizations of one app that were made by signing up to it. Half of what they have in a day is
/// there at once, and the other half comes in the course of it, so no day has more, wherever it begins.
const LETTERS_OF_OWN: Rate = Rate {
    at_once: LETTERS_OF_OWN_CUSTOMERS / 2,
    every: Duration::milliseconds(24 * 60 * 60 * 1000 / (LETTERS_OF_OWN_CUSTOMERS / 2) as i64),
};
/// Those that are counted together: what they count for, and how many they leave alone.
type Alike = (Count, i32);

/// What something is counted under: its kind, and the hash of what it is.
type Count = (&'static str, [u8; 32]);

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

/// The address, in whichever case, that somebody has shown who made an organization of their own by signing up to this
/// app. It hides nothing from whoever reads the database and guesses: the owner's address stands there as it is, and goes
/// when this does.
pub(crate) fn hash_of_address(app: AppId, address: &str) -> [u8; 32] {
    let address = address.to_ascii_lowercase();
    hashed(
        "made one of their own",
        &[app.as_uuid().as_bytes(), address.as_bytes()],
    )
}

/// Where someone comes from, which many people can share. IPv6 gives each customer a network of
/// their own, of which the first half of the address is the name. All that come from nowhere are together.
pub(crate) fn network(from: Option<CameFrom>) -> [u8; 32] {
    let address = from.map(|CameFrom(address)| address.to_canonical());
    match address {
        None => hashed("nowhere", &[]),
        Some(IpAddr::V4(address)) => hashed("network", &[&address.octets()]),
        Some(IpAddr::V6(address)) => {
            let network = address.to_bits() >> 64 << 64;
            hashed("network", &[&network.to_be_bytes()])
        }
    }
}

/// The same where whoever has a site of IPv6 with its 65,536 networks counts once: for whose turn it is to have a
/// letter sent, and for letters to those who sign up while few are left.
pub(crate) fn site(from: Option<CameFrom>) -> [u8; 32] {
    let site = from.map(|CameFrom(address)| match address.to_canonical() {
        IpAddr::V6(address) => IpAddr::V6((address.to_bits() >> 80 << 80).into()),
        address => address,
    });
    network(site.map(CameFrom))
}

pub(crate) fn person(id: PersonId) -> [u8; 32] {
    hashed("person", &[id.as_uuid().as_bytes()])
}

/// The same thing, however it was typed.
fn plain(about: &[u8]) -> Vec<u8> {
    let text = std::str::from_utf8(about).map(|text| text.trim().to_lowercase());
    text.map_or_else(|_| about.to_vec(), String::into_bytes)
}

/// One of the counts that a try takes from.
#[derive(Clone, Copy)]
struct Of {
    count: Count,
    /// What it is remembered as here, and counted together by. It is the count itself, but where not all who take
    /// from one can take as much.
    known_as: Count,
    rate: Rate,
    /// See [`TryLimits::when_short`](hallkeep_core::TryLimits::when_short), and so for the next two.
    when_short: Option<u32>,
    are_few: Option<u32>,
    spares_few: bool,
    /// Whether it is everybody's together.
    is_everybodys: bool,
}

impl Of {
    fn new(count: Count, rate: Rate) -> Self {
        Self {
            count,
            known_as: count,
            rate,
            when_short: None,
            are_few: None,
            spares_few: false,
            is_everybodys: false,
        }
    }

    /// How many are left alone when what everybody has is short. Less than none for those that can take more than
    /// there is.
    fn leaves(&self, before: Before) -> i32 {
        let whole = |of: u32| i32::try_from(of).unwrap_or(i32::MAX);
        match self.when_short {
            Some(most) if before.is_short => whole(self.rate.at_once.saturating_sub(most)),
            None if self.spares_few && before.are_few => -whole(self.rate.at_once),
            _ => 0,
        }
    }

    /// What there is to say to the tries after it, when the next one is there `then`.
    fn after(&self, then: OffsetDateTime, now: OffsetDateTime) -> Before {
        let Rate { at_once, every } = self.rate;
        let few = self.are_few.map(|few| at_once.saturating_sub(few));
        Before {
            is_short: now - then < every * (at_once.saturating_sub(1) / 2),
            are_few: few.is_some_and(|left| now - then >= every * left - every),
        }
    }
}

/// What the last try before it says that has something for everybody.
#[derive(Clone, Copy, Default)]
struct Before {
    /// More than half of that is used.
    is_short: bool,
    are_few: bool,
}

/// What became of one that was to be taken.
#[derive(Clone, Copy)]
struct Taken {
    is_held: bool,
    /// When there is another one, which is long ago while there are many.
    next: OffsetDateTime,
}

/// All that a try counts for.
struct Counts {
    /// First, so that whoever sends thousands about different things is stopped by this one.
    rates: Vec<Of>,
    growing: Option<(Count, Growing)>,
    /// Who waits for their turn to be counted, and where.
    line: Line,
}

/// Where counting waits for its turn.
#[derive(Clone, Copy)]
enum Line {
    /// With all that is tried, over the connections for signing in.
    Trying(Caller),
    /// With the look-ups of keys in this line, over the connections for those.
    Calling(Uuid, Option<Caller>),
}

impl Counts {
    fn of(attempt: &Attempt<'_>, known: Option<PersonId>, letters: u32) -> Self {
        let limits = attempt.what.limits_with(letters);
        let kind = attempt.what.as_str();
        let place = known.map_or_else(
            || match limits.is_of_a_site {
                true => site(attempt.from),
                false => network(attempt.from),
            },
            person,
        );
        let about = attempt.about.map(plain);
        let mut rates = Vec::with_capacity(2);
        if known.is_some() {
            rates.push(Of::new((kind, place), OWN_TRIES));
        } else {
            let each = about.as_ref().filter(|_| limits.is_of_each);
            let place = each.map_or(place, |about| hashed("each", &[&place, about]));
            rates.push(Of {
                when_short: limits.when_short,
                ..Of::new((kind, place), limits.of_network)
            });
            if let (Some(about), Some(rate)) = (&about, limits.of_person) {
                let of_one = (kind, hashed("everywhere", &[about]));
                let of_all = (kind, hashed("everywhere", &[]));
                rates.push(Of {
                    known_as: of_one,
                    are_few: limits.are_few,
                    spares_few: limits.spares_few,
                    is_everybodys: true,
                    ..Of::new(if limits.spares_few { of_all } else { of_one }, rate)
                });
            }
        }
        let growing = about.zip(limits.of_one);
        let growing =
            growing.map(|(about, growing)| ((kind, hashed("one", &[&place, &about])), growing));
        let caller = known.map_or(Caller::Network(place), Caller::Person);
        let line = if attempt.what == Try::UnknownKey {
            Line::Calling(UNKNOWN_KEYS, Some(caller))
        } else {
            Line::Trying(caller)
        };
        Self {
            rates,
            growing,
            line,
        }
    }

    fn all(&self) -> impl Iterator<Item = Count> {
        let rates = self.rates.iter().map(|of| of.known_as);
        rates.chain(self.growing.map(|(count, _)| count))
    }
}

/// What kind of try was refused, and at which app when it was about one.
type Refused = (&'static str, Option<(OrganizationId, AppId)>);

/// What this copy of the program remembers between tries.
#[derive(Default)]
pub(crate) struct Memory {
    remembered: Mutex<Remembered>,
    cookies: Together<[u8; 32], PersonId>,
}

#[derive(Default)]
struct Remembered {
    /// What has to wait, until when, and until when this is believed.
    held: HashMap<Count, (OffsetDateTime, OffsetDateTime)>,
    refused: HashMap<Refused, u32>,
    /// Until when what is noted of requests that were refused is used up.
    noted: HashMap<NotedOf, OffsetDateTime>,
    /// With so many of these it is looked for those that are as good as new. That goes through all of
    /// them, so the next time is when there are twice as many as were left.
    noted_cleared_at: usize,
    /// Of each network that has letters for an app: how many are not answered, and when the last one went out.
    awaited: HashMap<Count, (u32, OffsetDateTime)>,
    /// When the log last said that people who sign up wait, by the setting.
    said: HashMap<&'static str, OffsetDateTime>,
    /// What waits to be counted together. It is there for as long as someone sees to it.
    together: HashMap<Alike, Waiting>,
}

/// What the entries are counted for that a refusal makes, by whose log they are in. Who is a person that
/// is signed in, or a network.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum NotedOf {
    App(Option<OrganizationId>, AppId, [u8; 32]),
    One(Option<OrganizationId>, [u8; 32]),
    Strangers(Option<OrganizationId>),
}

/// A refusal that is to be written down.
#[derive(Clone, Copy)]
pub(crate) struct ToNote {
    /// What more of it is counted as.
    pub what: &'static str,
    /// Whose log it is for.
    pub owner: Option<OrganizationId>,
    pub app: Option<AppId>,
    pub person: Option<PersonId>,
    /// Where they come from, which counts for whoever is not known.
    pub from: Option<CameFrom>,
}

#[derive(Default)]
struct Waiting {
    /// Tries, each with its moment. What holds one back is told until when.
    takes: Vec<(OffsetDateTime, oneshot::Sender<Result<Taken>>)>,
    /// Those that worked, which do not count.
    returns: Vec<oneshot::Sender<Result<()>>>,
}

impl Remembered {
    fn count_refused(&mut self, what: Refused, more: u32) {
        let count = self.refused.entry(what).or_default();
        *count = count.saturating_add(more);
    }
}

impl Memory {
    fn lock(&self) -> MutexGuard<'_, Remembered> {
        self.remembered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Until when any of these has to wait, as far as is known here.
    fn held(
        &self,
        counts: impl Iterator<Item = Count>,
        now: OffsetDateTime,
    ) -> Option<OffsetDateTime> {
        let held = &self.lock().held;
        let until = counts.filter_map(|count| {
            let (until, believed) = held.get(&count)?;
            (now < *until && now < *believed).then_some(*until)
        });
        until.max()
    }

    fn hold(&self, count: Count, until: OffsetDateTime, now: OffsetDateTime) {
        let held = &mut self.lock().held;
        if held.len() >= MOST {
            held.clear();
        }
        held.insert(count, (until, now + REMEMBERED));
    }

    /// A letter goes out that counts under this.
    fn letter_went(&self, count: Count, now: OffsetDateTime) {
        let awaited = &mut self.lock().awaited;
        if awaited.len() >= MOST {
            awaited.retain(|_, (_, last)| now - *last < AWAITED);
        }
        if awaited.len() >= MOST {
            awaited.clear();
        }
        let (open, last) = awaited.entry(count).or_insert((0, now));
        if now - *last >= AWAITED {
            *open = 0;
        }
        (*open, *last) = (open.saturating_add(1), now);
    }

    /// Its digits came back, or it did not go out after all.
    fn letter_is_answered(&self, count: Count) {
        if let Some((open, _)) = self.lock().awaited.get_mut(&count) {
            *open = open.saturating_sub(1);
        }
    }

    /// Whether the digits of a letter can still come back, as far as is known here.
    fn is_awaited(&self, count: Count, now: OffsetDateTime) -> bool {
        let awaited = &self.lock().awaited;
        awaited
            .get(&count)
            .is_some_and(|(open, last)| *open > 0 && now - *last < AWAITED)
    }

    /// Tells whoever runs the program that people who sign up have to wait, and what they can set. It names nobody,
    /// no address and no network.
    fn say_who_waits(&self, what: Try, letters: u32, now: OffsetDateTime) {
        let (setting, why) = match what {
            Try::SignUpShare | Try::SignUpSite | Try::SignUpSiteOfAll => (
                LETTERS_SETTING,
                "one network has as many letters without an answer as it gets",
            ),
            Try::SignUpOfApp => (
                LETTERS_SETTING,
                "one app has as many letters without an answer as it gets",
            ),
            Try::SignUpOfAll => (
                LETTERS_SETTING,
                "all apps together have as many letters without an answer as they get",
            ),
            Try::SignUpDomain => (
                DOMAINS_SETTING,
                "one network has as many letters to addresses at one domain as it gets",
            ),
            _ => return,
        };
        {
            let said = &mut self.lock().said;
            if said.get(setting).is_some_and(|at| now - *at < SAID_EVERY) {
                return;
            }
            said.insert(setting, now);
        }
        match setting {
            DOMAINS_SETTING => tracing::warn!(
                code = "sign_up_domain_used_up",
                "People who sign up have to wait for their letters: {why}. If these are people and no script, such as a school, name their domain in {setting} and start Hallkeep again. Nobody joins an organization by an address at that domain then."
            ),
            _ => tracing::warn!(
                code = "sign_up_letters_used_up",
                "People who sign up have to wait for their letters: {why}. If these are people and no script, such as a class that signs up at once, set {setting} above {letters} and start Hallkeep again."
            ),
        }
    }

    fn refuse(&self, attempt: &Attempt<'_>, wait: Duration) -> MayTry {
        let what = (attempt.what.as_str(), attempt.at);
        self.lock().count_refused(what, 1);
        after(wait)
    }

    /// Whether a refusal gets an entry of its own. If not, it is counted. Nothing is remembered of one
    /// that gets none, so there is never more of it than there are entries.
    pub fn is_noted(&self, one: ToNote, now: OffsetDateTime) -> bool {
        let ToNote { owner, app, .. } = one;
        let who = one.person.map_or_else(|| network(one.from), person);
        let of_app = app.map(|app| (NotedOf::App(owner, app, who), NOTED_OF_AN_APP));
        let of_strangers = (NotedOf::Strangers(owner), NOTED_OF_STRANGERS);
        let of_strangers = one.person.is_none().then_some(of_strangers);
        let counts = [
            Some((NotedOf::One(owner, who), NOTED)),
            of_app,
            of_strangers,
        ];
        let counts = counts.into_iter().flatten();

        let remembered = &mut *self.lock();
        let noted = &mut remembered.noted;
        let is_used_up = |of: &NotedOf| noted.get(of).is_some_and(|until| now < *until);
        if counts.clone().any(|(of, _)| is_used_up(&of)) {
            remembered.count_refused((one.what, owner.zip(app)), 1);
            return false;
        }
        if noted.len() >= remembered.noted_cleared_at.max(MOST) {
            // As good as new, for each of them: this one takes the longest.
            let longest = NOTED_OF_STRANGERS.every * NOTED_OF_STRANGERS.at_once;
            noted.retain(|_, until| *until > now - longest);
            remembered.noted_cleared_at = noted.len() * 2;
        }
        for (of, rate) in counts {
            let at_first = now - rate.every * rate.at_once.saturating_sub(1);
            let until = noted.entry(of).or_insert(at_first);
            *until = at_first.max(*until) + rate.every;
        }
        true
    }

    /// Adds something to what is counted together. Whether nobody sees to it yet.
    fn join(&self, alike: Alike, add: impl FnOnce(&mut Waiting)) -> bool {
        let together = &mut self.lock().together;
        let is_first = !together.contains_key(&alike);
        add(together.entry(alike).or_default());
        is_first
    }

    /// Whether anything waits to be counted. If not, nobody sees to it any more.
    fn is_waited_for(&self, alike: Alike) -> bool {
        let together = &mut self.lock().together;
        let there = together.get(&alike);
        let waits = there.is_some_and(|all| !(all.takes.is_empty() && all.returns.is_empty()));
        if !waits {
            together.remove(&alike);
        }
        waits
    }

    fn waiting(&self, alike: Alike) -> Waiting {
        let there = &mut self.lock().together;
        there
            .get_mut(&alike)
            .map(std::mem::take)
            .unwrap_or_default()
    }
}

/// In whole seconds, and never too few.
fn after(wait: Duration) -> MayTry {
    MayTry::After(Duration::seconds(wait.whole_seconds() + 1))
}

impl<S> Tx<S> {
    /// Counts one more letter of an organization that came of somebody who signed up to this app, with those that all of
    /// them have sent. `is_one_of_few` when it goes out also where all together have none left. When there is none left it says from when on there is. It is counted with the change that
    /// sends it: whatever undoes that gives it back.
    pub(crate) async fn counts_with_all_own(
        self,
        app: Uuid,
        is_one_of_few: bool,
        now: OffsetDateTime,
    ) -> Result<(Tx<Anywhere>, Option<OffsetDateTime>)> {
        let mut tx = self.enter(System::Tries).await?;
        // A count alone need not wait for the disk. What it is counted with here does.
        sqlx::query("SET LOCAL synchronous_commit TO DEFAULT")
            .execute(tx.connection())
            .await?;
        let leaves = match is_one_of_few {
            true => -i32::try_from(LETTERS_OF_OWN.at_once).unwrap_or(i32::MAX),
            false => 0,
        };
        let count = ("letters_of_own", hashed("app", &[app.as_bytes()]));
        let (given, next) = tx.take(count, LETTERS_OF_OWN, leaves, 1, now).await?;
        Ok((tx.anywhere(), (given == 0).then_some(next)))
    }
}

impl Tx<System> {
    /// Takes up to `most` of what there is at this rate. Says how many, and when there is another
    /// one. What is not taken is not counted. So many are left alone, as if they were not there, and where that is
    /// less than none so many more are taken than there are.
    async fn take(
        &mut self,
        (kind, what): Count,
        rate: Rate,
        leaves: i32,
        most: usize,
        now: OffsetDateTime,
    ) -> Result<(usize, OffsetDateTime)> {
        // `held_until` can be long past: there is as much left as that is ago. `counted` is how many
        // this gives.
        let taken: Option<(i32, OffsetDateTime)> = sqlx::query_as(
            "INSERT INTO tries AS t (kind, what, counted, held_until, kept_until)
            SELECT $1, $2, given, now - so_many + given * every, now + given * every
            FROM (SELECT $3::timestamptz, $4::interval, $5::interval, least($6, $7 - $8))
                AS a (now, every, so_many, given)
            ON CONFLICT (kind, what) DO UPDATE SET (counted, held_until, kept_until) = (
                SELECT given, since + given * $4::interval,
                    since + given * $4::interval + $5::interval
                FROM (SELECT greatest(t.held_until, $3::timestamptz - $5::interval)) AS b (since),
                    LATERAL (SELECT least($6, 1 + floor(extract(epoch FROM $3::timestamptz - $8 * $4::interval - since)
                        / extract(epoch FROM $4::interval)))::integer) AS c (given))
            WHERE t.held_until <= $3 - $8 * $4::interval
            RETURNING counted, held_until",
        )
        .bind(kind)
        .bind(what.as_slice())
        .bind(now)
        .bind(rate.every)
        .bind(rate.every * rate.at_once.saturating_sub(1))
        .bind(i32::try_from(most).unwrap_or(i32::MAX))
        .bind(i32::try_from(rate.at_once).unwrap_or(i32::MAX))
        .bind(leaves)
        .fetch_optional(self.connection())
        .await?;
        let (given, until) = match taken {
            Some((given, until)) => (usize::try_from(given).unwrap_or(0), until),
            None => (0, self.held_until((kind, what)).await?),
        };
        Ok((given, until + rate.every * leaves))
    }

    async fn give_back(&mut self, (kind, what): Count, rate: Rate, count: usize) -> Result<()> {
        sqlx::query(
            "UPDATE tries SET held_until = held_until - $3::interval,
                kept_until = kept_until - $3::interval
            WHERE kind = $1 AND what = $2",
        )
        .bind(kind)
        .bind(what.as_slice())
        .bind(rate.every * i32::try_from(count).unwrap_or(i32::MAX))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Counts one more, or says until when it has to wait, and then counts nothing.
    async fn count(
        &mut self,
        (kind, what): Count,
        growing: Growing,
        now: OffsetDateTime,
    ) -> Result<Option<OffsetDateTime>> {
        // Those that come at once do so in no order, so what holds nothing back is no time at all.
        let counted = sqlx::query(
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
        .bind(kind)
        .bind(what.as_slice())
        .bind(now)
        .bind(i32::try_from(growing.free).unwrap_or(i32::MAX))
        .bind(growing.first)
        .bind(growing.longest)
        .bind(growing.forgotten)
        .execute(self.connection())
        .await?;
        if counted.rows_affected() == 1 {
            return Ok(None);
        }
        Ok(Some(self.held_until((kind, what)).await?))
    }

    async fn held_until(&mut self, (kind, what): Count) -> Result<OffsetDateTime> {
        let until =
            sqlx::query_scalar("SELECT held_until FROM tries WHERE kind = $1 AND what = $2")
                .bind(kind)
                .bind(what.as_slice())
                .fetch_one(self.connection());
        Ok(until.await?)
    }

    /// Whoever it is about is here, so it begins anew.
    async fn begin_anew(&mut self, (kind, what): Count) -> Result<()> {
        sqlx::query("DELETE FROM tries WHERE kind = $1 AND what = $2")
            .bind(kind)
            .bind(what.as_slice())
            .execute(self.connection())
            .await?;
        Ok(())
    }
}

impl Store {
    /// The person who signed in where this is tried, as the cookie says that the browser shows. When
    /// the try is about somebody, only if it is about them.
    pub(crate) async fn known_there(&self, attempt: &Attempt<'_>) -> Result<Option<PersonId>> {
        let Some(cookie) = attempt.session else {
            return Ok(None);
        };
        let Some(whose) = self.whose(cookie).await? else {
            return Ok(None);
        };
        let about = attempt.about.filter(|_| attempt.what.is_about_a_person());
        let Some(about) = about else {
            return Ok(Some(whose));
        };
        if about == whose.as_uuid().as_bytes() {
            return Ok(Some(whose));
        }
        let address = &String::from_utf8(plain(about)).unwrap_or_default();
        let theirs = self.as_person(whose, |mut tx| async move {
            let theirs: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM person_emails WHERE person_id = $1
                    AND verified_at IS NOT NULL
                    AND address_key = lower($2 COLLATE \"C\"))",
            )
            .bind(whose.as_uuid())
            .bind(address)
            .fetch_one(tx.connection())
            .await?;
            Ok((tx, theirs))
        });
        Ok(theirs.await?.then_some(whose))
    }

    /// Whose cookie this is or was.
    pub(crate) async fn whose(&self, cookie: [u8; 32]) -> Result<Option<PersonId>> {
        self.together(|store| &store.memory.cookies, cookie, Self::owners)
            .await
    }

    async fn owners(self, cookies: Vec<[u8; 32]>) -> Result<HashMap<[u8; 32], PersonId>> {
        let cookies: &Vec<&[u8]> = &cookies.iter().map(|cookie| &cookie[..]).collect();
        self.system(System::FindSession, |mut tx| async move {
            let found: Vec<([u8; 32], Uuid)> = sqlx::query_as(
                "SELECT cookie_hash::bytea, person_id FROM sessions WHERE cookie_hash = ANY($1)",
            )
            .bind(cookies)
            .fetch_all(tx.connection())
            .await?;
            let found = found.into_iter();
            let found = found.map(|(cookie, person)| (cookie, PersonId::from_uuid(person)));
            Ok((tx, found.collect()))
        })
        .await
    }

    /// Waits for a turn to count, and gives the store to do it with.
    async fn turn_to_count(&self, line: Line) -> Result<(Self, Turn)> {
        match line {
            Line::Calling(id, caller) => self.judge(id, caller).await,
            Line::Trying(caller) => {
                // Someone who is known is not turned away here as long as a slow server would let them
                // in. Strangers can be many, and make room sooner.
                let wait = match caller {
                    Caller::Person(_) => self.patience,
                    _ => self.patience / 2,
                };
                let until = Instant::now() + wait;
                let turn = self.counting.wait(Uuid::nil(), Some(caller), until).await?;
                Ok((self.over(&self.own_lane(), Limits::USUAL), turn))
            }
        }
    }

    /// Takes one, with all others that want one of the same at this moment.
    async fn take(&self, of: Of, leaves: i32, line: Line, now: OffsetDateTime) -> Result<Taken> {
        let (tell, told) = oneshot::channel();
        let add = |together: &mut Waiting| together.takes.push((now, tell));
        self.see_to(of, leaves, line, add);
        self.is_told(told).await
    }

    async fn give_back(&self, of: Of, line: Line) -> Result<()> {
        let (tell, told) = oneshot::channel();
        let add = |together: &mut Waiting| together.returns.push(tell);
        self.see_to(of, 0, line, add);
        self.is_told(told).await
    }

    /// Waits for what has become of it. What was under way when it came can take as long as a lost
    /// database is waited for, and then it may take that long itself, but nobody waits for ever.
    async fn is_told<T>(&self, told: oneshot::Receiver<Result<T>>) -> Result<T> {
        let since = Instant::now();
        let told = timeout(self.patience.saturating_mul(2), told).await;
        told.map_err(|_| self.gives_up(since))?
            .map_err(|_| Error::Busy)?
    }

    /// It goes on when whoever came first has gone away, since others wait for it too. Only those are counted together
    /// that leave as many alone: whoever is to leave none would be held by what another one leaves.
    fn see_to(&self, of: Of, leaves: i32, line: Line, add: impl FnOnce(&mut Waiting)) {
        let alike = (of.known_as, leaves);
        if self.memory.join(alike, add) {
            let store = self.clone();
            tokio::spawn(async move {
                while store.memory.is_waited_for(alike) {
                    let turn = store.turn_to_count(line).await;
                    // Only now, so that all who came while it waited are among them.
                    let waiting = store.memory.waiting(alike);
                    match turn {
                        Ok((over, turn)) => {
                            // Apart, so that if it panics there is still someone who sees to the next.
                            let counting = tokio::spawn(async move {
                                over.count_together(of, leaves, waiting).await;
                                turn.done();
                            });
                            let _ = counting.await;
                        }
                        Err(_) => waiting.has_no_turn(line),
                    }
                }
            });
        }
    }

    async fn count_together(&self, of: Of, leaves: i32, waiting: Waiting) {
        let Of { count, rate, .. } = of;
        let Waiting { takes, returns } = waiting;
        let (wanted, returned) = (takes.len(), returns.len());
        let gives_back = !returns.is_empty();
        let now = takes.iter().map(|(now, _)| *now).max();
        let done = self.system(System::Tries, |mut tx| async move {
            if gives_back {
                tx.give_back(count, rate, returned).await?;
            }
            let taken = match now {
                Some(now) => tx.take(count, rate, leaves, wanted, now).await?,
                None => (0, OffsetDateTime::UNIX_EPOCH),
            };
            Ok((tx, taken))
        });
        let done = done.await;
        if let (Ok((given, until)), Some(now)) = (&done, now)
            && *given < wanted
        {
            self.memory.hold(of.known_as, *until, now);
        }
        for tell in returns {
            let _ = tell.send(done.clone().map(drop));
        }
        for (at, (_, tell)) in takes.into_iter().enumerate() {
            let taken = done.clone();
            let _ = tell.send(taken.map(|(given, next)| Taken {
                is_held: at >= given,
                next,
            }));
        }
    }

    /// Counts one try of something that has a growing wait. It goes on when whoever asked has gone
    /// away: their turn would otherwise be free only when the connection they left behind is.
    async fn count(
        &self,
        count: Count,
        growing: Growing,
        line: Line,
        now: OffsetDateTime,
    ) -> Result<Option<OffsetDateTime>> {
        let store = self.clone();
        let counting = tokio::spawn(async move {
            let Ok((over, turn)) = store.turn_to_count(line).await else {
                return Ok(Some(now + NO_ROOM));
            };
            // Those before it can have found that out.
            if let Some(until) = store.memory.held([count].into_iter(), now) {
                return Ok(Some(until));
            }
            let held = over.system(System::Tries, |mut tx| async move {
                let held = tx.count(count, growing, now).await?;
                Ok((tx, held))
            });
            let held = held.await;
            turn.done();
            if let Ok(Some(until)) = held {
                store.memory.hold(count, until, now);
            }
            held
        });
        counting.await.map_err(|_| Error::Busy)?
    }

    /// Writes down how many tries this copy of the program refused, one entry for each kind and app.
    /// It is done now and then, and when the program stops.
    pub async fn note_refused(&self) -> Result<()> {
        let refused: Vec<_> = self.memory.lock().refused.keys().copied().collect();
        for what in refused {
            // One at a time, so that whoever is stopped in the middle leaves the others counted.
            let Some(count) = self.memory.lock().refused.remove(&what) else {
                continue;
            };
            let Err(error) = self.note_one(what, count).await else {
                continue;
            };
            if Self::outage(&error).is_some() {
                self.memory.lock().count_refused(what, count);
                return Err(error);
            }
            // The same would come of it the next time.
            let (what, _) = what;
            tracing::error!(code = error.code(), what, count, "refused tries: {error}");
        }
        Ok(())
    }

    async fn note_one(&self, (what, at): Refused, count: u32) -> Result<()> {
        let event = |app| Event::TriesRefused {
            what: what.to_owned(),
            count,
            app,
        };
        let Some((organization, app)) = at else {
            let noted = self.system(System::Upkeep, |mut tx| async move {
                tx.record(Actor::System, &event(None)).await?;
                Ok((tx, ()))
            });
            return noted.await;
        };
        self.in_one_that_may_have_ended(organization, |mut tx: Tx<InOrganization>| async move {
            let app = match tx.app_here(&Ref::Id(app)).await {
                Ok(app) => Some(app.name),
                // It can have been removed since.
                Err(Error::Management(Failure::NotFound(_))) => None,
                Err(error) => return Err(error),
            };
            let event = event(app);
            tx.record(Actor::System, &event).await?;
            Ok((tx, ()))
        })
        .await
    }

    /// Takes back what a good try was counted for.
    async fn put_right(&self, attempt: &Attempt<'_>) -> Result<()> {
        let known = at_last(|| self.known_there(attempt)).await?;
        let counts = &Counts::of(attempt, known, self.sign_up_letters);
        if attempt.what == Try::SignUpShare
            && let Some(of) = counts.rates.first()
        {
            self.memory.letter_is_answered(of.known_as);
        }
        let rates = async {
            for of in &counts.rates {
                at_last(|| self.give_back(*of, counts.line)).await?;
            }
            Ok(())
        };
        let growing = async {
            let Some((count, _)) = counts.growing else {
                return Ok(());
            };
            at_last(|| {
                self.system(System::Tries, |mut tx| async move {
                    tx.begin_anew(count).await?;
                    Ok((tx, ()))
                })
            })
            .await
        };
        let (rates, growing) = tokio::join!(rates, growing);
        let held = &mut self.memory.lock().held;
        for count in counts.all() {
            held.remove(&count);
        }
        rates.and(growing)
    }
}

/// Does something that nobody waits for until it is done, or for a minute.
async fn at_last<T, F>(work: impl Fn() -> F) -> Result<T>
where
    F: Future<Output = Result<T>>,
{
    for pause in PAUSES {
        if let Ok(done) = work().await {
            return Ok(done);
        }
        sleep(Pause::from_millis(pause)).await;
    }
    work().await
}

impl Waiting {
    fn has_no_turn(self, line: Line) {
        for (now, tell) in self.takes {
            let _ = tell.send(match line {
                Line::Trying(_) => Ok(Taken {
                    is_held: true,
                    next: now + NO_ROOM,
                }),
                // They were let in and did not ask too much: it is Hallkeep that has too much to do.
                Line::Calling(..) => Err(Error::Busy),
            });
        }
        for tell in self.returns {
            let _ = tell.send(Err(Error::Busy));
        }
    }
}

impl Store {
    /// Counts tries for all that they count for, or for none when something holds one of them back. Which one
    /// that is, and until when.
    async fn count_all(
        &self,
        all: &[Counts],
        now: OffsetDateTime,
    ) -> Result<Option<(usize, OffsetDateTime)>> {
        for (at, counts) in all.iter().enumerate() {
            if let Some(until) = self.memory.held(counts.all(), now) {
                return Ok(Some((at, until)));
            }
        }
        let mut held = None;
        let mut taken = Vec::new();
        let mut before = Before::default();
        'rates: for (at, counts) in all.iter().enumerate() {
            for of in &counts.rates {
                let leaves = of.leaves(before);
                let took = self.take(*of, leaves, counts.line, now);
                let took = took.await?;
                if took.is_held {
                    held = Some((at, took.next));
                    break 'rates;
                }
                if of.is_everybodys {
                    before = of.after(took.next - of.rate.every * leaves, now);
                }
                taken.push((*of, counts.line));
            }
        }
        // Last, because it cannot be given back: one more makes the next wait longer.
        for (at, counts) in all.iter().enumerate() {
            if held.is_none()
                && let Some((count, growing)) = counts.growing
            {
                let until = self.count(count, growing, counts.line, now).await?;
                held = until.map(|until| (at, until));
            }
        }
        if held.is_some() {
            for (of, line) in taken {
                self.give_back(of, line).await?;
            }
        }
        Ok(held)
    }
}

impl Tries for Store {
    async fn may_try(&self, attempt: Attempt<'_>, now: OffsetDateTime) -> Result<MayTry> {
        let known = self.known_there(&attempt).await?;
        let held = self
            .count_all(&[Counts::of(&attempt, known, self.sign_up_letters)], now)
            .await?;
        Ok(held.map_or(MayTry::Now, |(_, until)| {
            self.memory.refuse(&attempt, until - now)
        }))
    }

    async fn may_try_all(
        &self,
        attempts: &[Attempt<'_>],
        now: OffsetDateTime,
    ) -> Result<std::result::Result<(), (usize, Duration)>> {
        let mut all = Vec::with_capacity(attempts.len());
        for attempt in attempts {
            all.push(Counts::of(
                attempt,
                self.known_there(attempt).await?,
                self.sign_up_letters,
            ));
        }
        let held = self.count_all(&all, now).await?;
        let shares = || {
            let all = attempts.iter().zip(&all);
            all.filter(|(attempt, _)| attempt.what == Try::SignUpShare)
                .filter_map(|(_, counts)| counts.rates.first())
        };
        let Some((at, mut until)) = held else {
            for of in shares() {
                self.memory.letter_went(of.known_as, now);
            }
            return Ok(Ok(()));
        };
        // Whoever only found no turn to be counted is no sign of too few letters.
        if let Some(attempt) = attempts.get(at).filter(|_| until - now > A_MOMENT) {
            self.memory
                .say_who_waits(attempt.what, self.sign_up_letters, now);
            // There is room as soon as somebody beside them types their digits, and not only when time gives it.
            if attempt.what == Try::SignUpShare
                && shares().any(|of| self.memory.is_awaited(of.known_as, now))
            {
                until = until.min(now + DIGITS_TAKE - Duration::SECOND);
            }
        }
        let refused = attempts
            .get(at)
            .map(|attempt| self.memory.refuse(attempt, until - now));
        let wait = match refused {
            Some(MayTry::After(wait)) => wait,
            _ => until - now,
        };
        Ok(Err((at, wait)))
    }

    async fn it_worked(&self, attempt: Attempt<'_>) {
        let (store, about) = (self.clone(), attempt.about.map(<[u8]>::to_vec));
        let Attempt {
            what,
            from,
            at,
            session,
            ..
        } = attempt;
        let putting_right = tokio::spawn(async move {
            let attempt = Attempt {
                what,
                about: about.as_deref(),
                from,
                at,
                session,
            };
            if let Err(error) = store.put_right(&attempt).await {
                tracing::warn!(
                    code = error.code(),
                    "a good try stays counted as if it had failed: {error}"
                );
            }
        });
        let _ = timeout(self.patience / 2, putting_right).await;
    }
}

impl Store {
    /// Counts one of [`TRIES_OF_APPS`] of this organization.
    pub(crate) async fn may_try_an_app(
        &self,
        organization: OrganizationId,
        now: OffsetDateTime,
    ) -> Result<MayTry> {
        let whose = hashed("organization", &[organization.as_uuid().as_bytes()]);
        let count = ("app_tried", whose);
        let held = match self.memory.held([count].into_iter(), now) {
            Some(until) => Some(until),
            None => {
                let line = Line::Trying(Caller::Network(whose));
                let of = Of::new(count, TRIES_OF_APPS);
                let took = self.take(of, 0, line, now).await?;
                took.is_held.then_some(took.next)
            }
        };
        Ok(held.map_or(MayTry::Now, |until| after(until - now)))
    }

    /// Counts one look at a domain that this organization asked for (ticket 42g). Each is a question to a name
    /// server, about a name that they chose.
    pub(crate) async fn may_look_at_a_domain(
        &self,
        organization: OrganizationId,
        now: OffsetDateTime,
    ) -> Result<MayTry> {
        let whose = hashed("organization", &[organization.as_uuid().as_bytes()]);
        let count = ("domain_looked", whose);
        let held = match self.memory.held([count].into_iter(), now) {
            Some(until) => Some(until),
            None => {
                let line = Line::Trying(Caller::Network(whose));
                let rate = Rate {
                    at_once: 30,
                    every: time::Duration::minutes(2),
                };
                let took = self.take(Of::new(count, rate), 0, line, now).await?;
                took.is_held.then_some(took.next)
            }
        };
        Ok(held.map_or(MayTry::Now, |until| after(until - now)))
    }
}

impl Asking for Store {
    async fn may_ask(&self, caller: [u8; 32], now: OffsetDateTime) -> Result<MayTry> {
        let count = ("asks", caller);
        let held = match self.memory.held([count].into_iter(), now) {
            Some(until) => Some(until),
            None => {
                let (id, who) = self.known.line_of(&caller);
                let line = Line::Calling(id, who);
                let took = self.take(Of::new(count, ASKS), 0, line, now).await?;
                took.is_held.then_some(took.next)
            }
        };
        Ok(held.map_or(MayTry::Now, |until| after(until - now)))
    }
}

#[cfg(test)]
mod tests {

    use hallkeep_core::{
        CameAs, Connections, Mention, Place, Reason, Refused as TurnedAway, RequestFault,
        SIGN_UP_LETTERS, Sessions, SignIns, SignedInBy,
    };
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::{Fixture, all_turns, open, until};

    const NOW: MayTry = MayTry::Now;

    #[tokio::test(start_paused = true)]
    async fn what_nobody_waits_for_is_tried_for_a_minute() {
        for (works_at, tried, seconds) in [(1, 1, 0.0), (3, 3, 0.75), (9, 9, 63.75), (10, 9, 63.75)]
        {
            let (begun, times) = (Instant::now(), std::cell::Cell::new(0));
            let done = at_last(async || {
                times.set(times.get() + 1);
                let works = times.get() == works_at;
                works.then_some(()).ok_or(Error::Busy)
            });
            assert_eq!(done.await.is_ok(), works_at == tried);
            assert_eq!(times.get(), tried);
            assert_eq!(begun.elapsed(), Pause::from_secs_f64(seconds));
        }
    }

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
            at: None,
            session: None,
        }
    }

    fn after(seconds: i64) -> MayTry {
        MayTry::After(Duration::seconds(seconds + 1))
    }

    /// Another copy of the program, which remembers nothing of what this one was told.
    async fn copy(fixture: &Fixture) -> Store {
        open(&fixture.database.url()).await
    }

    /// Every turn that there is to count tries, until this is dropped.
    async fn all_turns_to_count(store: &Store) -> impl Sized + use<> {
        let caller = Some(Caller::Unknown);
        let wait = async || {
            let turn = store.counting.wait(Uuid::nil(), caller, Instant::now());
            turn.await
        };
        all_turns(wait).await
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
        store.put_right(&robin).await.unwrap();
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
        store.put_right(&elsewhere).await.unwrap();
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
            store.put_right(&there).await.unwrap();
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
            at: None,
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
        // For letters in turn it is the first 48 bits that count.
        let ways = ["2001:db8:1:2::3", "2001:db8:1:ffff::4"].map(|one| site(from(one)));
        assert_eq!(ways[0], ways[1]);
        assert_ne!(ways[0], site(from("2001:db8:2:2::3")));
        assert_eq!(site(from("192.0.2.1")), site(from("::ffff:192.0.2.1")));
        assert_ne!(site(from("192.0.2.1")), site(from("192.0.2.2")));

        let later = start + rate.every * 3;
        assert_eq!(use_up(store, same, later).await, 3);
        // One that worked does not count.
        store.put_right(&same).await.unwrap();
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
        for number in 0..500 {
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
    /// What goes out for a network, an address and an app at once, and is held back by any of them.
    #[tokio::test]
    async fn what_counts_as_several_tries_counts_as_all_or_none() {
        const HERE: &str = "192.0.2.1";
        const ELSEWHERE: &str = "198.51.100.1";
        let fixture = Fixture::create().await;
        let at = now();
        let all = |from| {
            let to = if from == HERE {
                "robin@example.com"
            } else {
                "kim@example.com"
            };
            [
                about(Try::SignUpFrom, "", from),
                about(Try::SignUpLetter, to, from),
                about(Try::SignUpOfApp, "notes", from),
            ]
        };
        let left = async || {
            let sql = "SELECT string_agg(concat_ws(' ', kind, what, counted, held_until), ', '
                ORDER BY kind, what) FROM tries";
            fixture.database.value(sql).await
        };
        // So that each has its rows by now: one that is given back whole stays, and says nothing.
        for from in [HERE, ELSEWHERE] {
            let first = fixture.store.may_try_all(&all(from), at).await;
            assert_eq!(first.unwrap(), Ok(()), "{from}");
        }
        // As much of the app as one network has.
        use_up(
            &copy(&fixture).await,
            about(Try::SignUpOfApp, "notes", HERE),
            at,
        )
        .await;
        let before = left().await;
        // More often than an address has letters, each time by a copy that remembers nothing of it.
        for n in 0..7 {
            let held = copy(&fixture).await.may_try_all(&all(HERE), at).await;
            assert!(matches!(held, Ok(Err((2, _)))), "{n}: {held:?}");
        }
        assert_eq!(left().await, before);

        // Where the address holds it back, it costs the app and the network nothing.
        for n in 1..5 {
            let went = copy(&fixture).await.may_try_all(&all(ELSEWHERE), at).await;
            assert_eq!(went.unwrap(), Ok(()), "{n}");
        }
        let before = left().await;
        let held = copy(&fixture).await.may_try_all(&all(ELSEWHERE), at).await;
        assert_eq!(held.unwrap(), Err((1, Duration::seconds(61))));
        assert_eq!(left().await, before);
    }

    /// Refusal: one network uses up neither what an app has for everybody nor, with others of its owner's, what is
    /// left of it. Whoever comes from anywhere else gets their letter.
    #[tokio::test]
    async fn a_network_has_a_share_of_an_app_and_less_of_it_while_that_is_short() {
        let fixture = Fixture::create().await;
        let (store, at) = (&fixture.store, now());
        let gets =
            async |app: &'static str, from: &'static str, at| letters(store, app, from, at).await;
        let (one, office) = ("192.0.2.1", "198.51.100.1");
        assert_eq!(gets("notes", one, at).await, 125);
        // It is the share that holds it back, and only at this app.
        let held = store.may_try_all(&letter("notes", one), at).await;
        assert!(matches!(held, Ok(Err((1, _)))), "{held:?}");
        assert_eq!(gets("wiki", one, at).await, 125);
        // An office where 30 wait for their digits, before there is little left.
        for _ in 0..30 {
            let went = store.may_try_all(&letter("notes", office), at).await;
            assert_eq!(went, Ok(Ok(())));
        }
        for from in ["192.0.2.2", "192.0.2.3"] {
            assert_eq!(gets("notes", from, at).await, 125);
        }
        // 405 are used. The next has what is left until half of them are, and one to see it by.
        assert_eq!(gets("notes", "192.0.2.4", at).await, 95);
        assert_eq!(gets("notes", "192.0.2.5", at).await, 20);
        assert_eq!(gets("notes", "2001:db8::1", at).await, 20);
        // The office has more than that already. Each who types their digits makes room for one who comes after.
        assert_eq!(gets("notes", office, at).await, 0);
        for _ in 0..11 {
            for attempt in letter("notes", office) {
                store.it_worked(attempt).await;
            }
        }
        assert_eq!(gets("notes", office, at).await, 1);
        // At another app nothing is short.
        assert_eq!(gets("wiki", office, at).await, 125);
        // It is over when enough has come back: after half a day, and a network has more again by then.
        let later = at + Duration::hours(12);
        assert_eq!(gets("notes", "192.0.2.6", later).await, 125);
    }

    /// What a letter to somebody who signs up counts for.
    fn letter<'a>(app: &'a str, from: &'a str) -> [Attempt<'a>; 5] {
        [
            about(Try::SignUpOfApp, app, from),
            about(Try::SignUpShare, app, from),
            about(Try::SignUpSite, app, from),
            about(Try::SignUpOfAll, app, from),
            about(Try::SignUpSiteOfAll, "", from),
        ]
    }

    /// How many letters go out until none does any more.
    async fn letters(store: &Store, app: &str, from: &str, at: OffsetDateTime) -> usize {
        let mut good = 0;
        while store.may_try_all(&letter(app, from), at).await.unwrap() == Ok(()) {
            good += 1;
            assert!(good < 2_000, "this never ends");
        }
        good
    }

    /// Refusal: whoever has a site of IPv6 uses up neither what an app has nor what all apps have, however many of
    /// its networks and however many apps they take. With 100 letters for each app, where 1 in 50 is what a site has
    /// while few are left.
    #[tokio::test]
    async fn a_site_of_ipv6_uses_up_neither_an_app_nor_all_of_them() {
        let fixture = Fixture::create().await;
        let store = fixture.store.with_sign_up_letters(100);
        let at = now();
        let from_site = async |app: &str, site: usize| {
            let mut good = 0;
            for n in 0..30 {
                let from = format!("2001:db8:{site:x}:{n:x}::1");
                good += letters(&store, app, &from, at).await;
            }
            good
        };
        // Before that it is as many networks as it has: the phones of a company can be one site.
        assert_eq!(from_site("one", 0).await, 50);
        // Somebody elsewhere gets theirs, and so would 24 more sites.
        let mut sites = 1;
        while from_site("one", sites).await == 2 {
            sites += 1;
        }
        assert_eq!(sites, 26);
        let held = store.may_try_all(&letter("one", "192.0.2.1"), at).await;
        assert!(matches!(held, Ok(Err((0, _)))), "{held:?}");

        // All apps together have 300, of which 100 are gone. The same site takes what is there until half are.
        assert_eq!(from_site("two", 0).await, 50);
        assert_eq!(from_site("three", 0).await, 0);
        assert_eq!(from_site("three", 100).await, 2);
    }

    /// Whoever waits for those beside them is told a time that goes by them: a short one while digits can still come
    /// back, and the long one once nobody will type any.
    #[tokio::test]
    async fn a_network_waits_for_digits_only_while_they_can_come_back() {
        let fixture = Fixture::create().await;
        let store = fixture.store.with_sign_up_letters(100);
        let at = now();
        assert_eq!(letters(&store, "one", "192.0.2.1", at).await, 12);
        let wait = async |store: &Store, at| {
            let held = store.may_try_all(&letter("one", "192.0.2.1"), at).await;
            held.unwrap().unwrap_err().1
        };
        assert_eq!(wait(&store, at).await, Duration::minutes(2));
        let late = at + Duration::minutes(9);
        assert_eq!(wait(&store, late).await, Duration::minutes(2));
        // Another copy of the program knows nothing of who types there, and says what is sure.
        let hours = Duration::hours(2)..Duration::hours(3);
        assert!(hours.contains(&wait(&copy(&fixture).await, late).await));
        let over = at + Duration::minutes(11);
        assert!(hours.contains(&wait(&store, over).await));

        // All of them are answered, and the twelve that go out after that are awaited again.
        for _ in 0..12 {
            for attempt in letter("one", "192.0.2.1") {
                store.it_worked(attempt).await;
            }
        }
        assert_eq!(letters(&store, "one", "192.0.2.1", over).await, 12);
        assert_eq!(wait(&store, over).await, Duration::minutes(2));
    }

    /// Refusal: a flood of one organization's apps keeps nobody out of another's. What that has open is counted with
    /// all the same.
    #[tokio::test]
    async fn an_app_with_little_open_has_letters_when_all_together_have_none() {
        let fixture = Fixture::create().await;
        let store = &fixture.store.with_sign_up_letters(100);
        let at = now();
        let mut flood = 0;
        for app in ["one", "two", "three"] {
            for n in 0..120 {
                let from = format!("2001:db8:{n:x}::1");
                flood += letters(store, app, &from, at).await;
            }
        }
        assert_eq!(flood, 300);
        let used_up = "UPDATE tries SET held_until = now() + interval '1 hour'
            WHERE kind = 'sign_up_of_all' AND held_until > now() - interval '1 day'";
        fixture.database.run(used_up).await;
        let store = &copy(&fixture).await.with_sign_up_letters(100);
        let of_all = "SELECT max(held_until) FROM tries WHERE kind = 'sign_up_of_all'";
        let before = fixture.database.value(of_all).await;
        // Another copy of the flood at the same moment does not take their place.
        let held = store.may_try_all(&letter("one", "192.0.2.200"), at).await;
        assert!(matches!(held, Ok(Err(_))), "{held:?}");
        let mut good = 0;
        for n in 0..20 {
            good += letters(store, "ours", &format!("192.0.2.{n}"), at).await;
        }
        assert_eq!(good, 10);
        let held = store.may_try_all(&letter("ours", "192.0.2.99"), at).await;
        assert!(matches!(held, Ok(Err((3, _)))), "{held:?}");
        assert_ne!(fixture.database.value(of_all).await, before);
        // Digits that were right give back as much as was taken, and then a site has its two again.
        for n in 0..20 {
            let from = format!("192.0.2.{n}");
            for attempt in letter("ours", &from) {
                if n < 5 {
                    store.it_worked(attempt).await;
                    store.it_worked(attempt).await;
                }
            }
        }
        assert_eq!(fixture.database.value(of_all).await, before);
        assert_eq!(letters(store, "ours", "192.0.2.99", at).await, 2);
    }

    /// How many of those who ask for a letter are held while others at the same moment type their digits. Each of the
    /// first networks has some of the letters open that there are `before`, and one asks from each of the others.
    async fn held_while_others_type(
        fixture: &Fixture,
        (type_there, ask_there): ([&str; 4], [&str; 4]),
        open: usize,
        before: &str,
    ) -> usize {
        let store = copy(fixture).await;
        let mut held = 0;
        for _ in 0..15 {
            fixture.database.run("DELETE FROM tries").await;
            store.memory.lock().held.clear();
            for n in 0..open {
                let from = type_there.get(n % 4).unwrap();
                let may = store.may_try_all(&letter("ours", from), now()).await;
                assert_eq!(may, Ok(Ok(())));
            }
            fixture.database.run(before).await;
            let mut all = JoinSet::new();
            for (types, asks) in type_there.into_iter().zip(ask_there) {
                let (types, asks) = (types.to_owned(), asks.to_owned());
                let (typing, asking) = (store.clone(), store.clone());
                all.spawn(async move {
                    for one in letter("ours", &types) {
                        typing.it_worked(one).await;
                    }
                    true
                });
                all.spawn(async move {
                    let may = asking.may_try_all(&letter("ours", &asks), now()).await;
                    may.unwrap().is_ok()
                });
            }
            held += all.join_all().await.iter().filter(|may| !**may).count();
        }
        held
    }

    /// Whoever asks for a letter while others there type their digits waits for nothing, when nothing is short.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_letter_goes_out_while_others_type_their_digits() {
        let fixture = Fixture::create().await;
        let office = ["198.51.100.1"; 4];
        let held = held_while_others_type(&fixture, (office, office), 30, "SELECT 1").await;
        assert_eq!(held, 0);
    }

    /// Nor at an app with little open, when all together have none.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_app_with_little_open_is_spared_while_others_type_their_digits() {
        let fixture = Fixture::create().await;
        let used_up = "UPDATE tries SET held_until = now() + interval '1 hour'
            WHERE kind = 'sign_up_of_all'";
        let homes = ["203.0.113.1", "203.0.113.2", "203.0.113.3", "203.0.113.4"];
        let others = ["203.0.113.5", "203.0.113.6", "203.0.113.7", "203.0.113.8"];
        let held = held_while_others_type(&fixture, (homes, others), 4, used_up).await;
        assert_eq!(held, 0);
    }

    /// Whoever runs it says how many letters each app has.
    #[tokio::test]
    async fn an_operator_says_how_many_letters_an_app_has_for_people_who_sign_up() {
        let fixture = Fixture::create().await;
        let store = fixture.store.with_sign_up_letters(10);
        let at = now();
        for (what, most) in [
            (Try::SignUpOfApp, 10),
            (Try::SignUpOfAll, 30),
            (Try::SignUpShare, 1),
        ] {
            let attempt = about(what, "notes", "192.0.2.1");
            assert_eq!(use_up(&store, attempt, at).await, most, "{what:?}");
        }
        // Of most numbers a day has no whole part, and none of them may keep everybody out.
        for letters in [1, 7, 700, 1100, 99_999, 100_000] {
            fixture.database.run("DELETE FROM tries").await;
            let store = fixture.store.with_sign_up_letters(letters);
            let app = &format!("app {letters}");
            let may = store.may_try_all(&letter(app, "192.0.2.9"), at).await;
            assert_eq!(may, Ok(Ok(())), "{letters}");
        }
    }

    #[tokio::test]
    async fn who_signed_in_before_is_not_counted_with_their_neighbours() {
        let fixture = Fixture::create().await;
        let (store, at) = (&fixture.store, now());
        let stranger = Attempt {
            what: Try::SignInBegun,
            about: None,
            from: from("192.0.2.1"),
            at: None,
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
        // Nor are two people who both signed in counted together.
        let colleague = fixture.a.admin.person;
        let session = store.start_session(colleague, SignedInBy::Passkey, [7; 32], at);
        session.await.unwrap().unwrap();
        let colleague = Attempt {
            session: Some([7; 32]),
            ..stranger
        };
        assert_eq!(use_up(store, colleague, at).await, OWN_TRIES.at_once);
        let made_up = Attempt {
            session: Some([8; 32]),
            ..stranger
        };
        assert_ne!(store.may_try(made_up, at).await, Ok(NOW));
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

    /// Whoever looks after an app sees in their own log that it is attacked, and how much.
    #[tokio::test]
    async fn what_was_refused_at_an_app_is_told_to_its_organization() {
        let fixture = Fixture::create().await;
        let (store, a, at) = (&fixture.store, &fixture.a, now());
        let wrong = |app| Attempt {
            at: Some((a.organization, app)),
            ..about(Try::AppSecret, "wiki", "192.0.2.1")
        };
        let refuse = async |attempt, times| {
            use_up(store, attempt, at).await;
            for _ in 1..times {
                assert_ne!(store.may_try(attempt, at).await, Ok(NOW));
            }
        };
        refuse(wrong(a.app), 20).await;
        // One that was removed since, and one of an organization that is not there.
        refuse(wrong(AppId::new()), 30).await;
        let nowhere = Some((OrganizationId::new(), a.app));
        refuse(
            Attempt {
                at: nowhere,
                ..wrong(a.app)
            },
            40,
        )
        .await;
        let app = "SELECT jsonb_build_object('id', id, 'name', name::text, 'title', title::text)
            FROM apps WHERE id = ";
        let app = fixture.database.value(format!("{app}'{}'", a.app)).await;
        let event = Event::AppRequestRefused {
            app: serde_json::from_str(&app).unwrap(),
            asked_at: None,
            told_app: None,
            saml: None,
            why: RequestFault::Unreadable,
            sign_in: None,
            sent: None,
            allowed: Vec::new(),
        };
        let owner = Some(a.organization);
        for _ in 0..NOTED_OF_AN_APP.at_once + 5 {
            let noted = store
                .app_request_refused(owner, None, &event, "one", None)
                .await;
            assert_eq!(noted, Ok(()));
        }

        // While there is no connection to be had, they stay counted.
        let mut taken = Vec::new();
        for _ in 0..store.pool.options().get_max_connections() {
            taken.push(store.begin(System::Upkeep).await.unwrap());
        }
        let hurried = store.with_patience(std::time::Duration::from_millis(50));
        for _ in 0..3 {
            assert_eq!(hurried.note_refused().await, Err(Error::Busy));
        }
        drop(taken);
        assert_eq!(store.note_refused().await, Ok(()));
        assert_eq!(store.note_refused().await, Ok(()));
        let entries = format!(
            "SELECT string_agg(concat_ws(' ', details->>'what', details->>'count',
                details->'app'->>'title', organization_id = '{}', actor), ', '
                ORDER BY (details->>'count')::int)
            FROM audit_log WHERE kind = 'tries_refused'",
            a.organization
        );
        assert_eq!(
            fixture.database.value(entries).await,
            "app_request 5 Wiki t system, app_secret 20 Wiki t system, app_secret 30 t system"
        );
    }

    #[tokio::test]
    async fn what_a_caller_of_the_api_may_ask_is_counted_over_all_copies() {
        let fixture = Fixture::create().await;
        let copies = [copy(&fixture).await, copy(&fixture).await];
        let (caller, at) = ([1; 32], now());
        let burst = async |at| {
            let mut all = JoinSet::new();
            for turn in 0..150 {
                let store = copies[turn % 2].clone();
                all.spawn(async move { store.may_ask(caller, at).await.unwrap() });
            }
            let all = all.join_all().await;
            assert!(all.iter().all(|one| [NOW, after(0)].contains(one)));
            all.iter().filter(|one| **one == NOW).count()
        };
        // The first burst is as large as it says, not one more.
        assert_eq!(burst(at).await, 100);
        let [one, other] = &copies;
        assert_eq!(other.may_ask([2; 32], at).await, Ok(NOW));
        assert_eq!(burst(at + ASKS.every * 7).await, 7);
        assert_eq!(one.may_ask(caller, at + ASKS.every * 7).await, Ok(after(0)));
        assert_eq!(burst(at + Duration::DAY).await, 100);
    }

    #[tokio::test]
    async fn how_often_an_organization_has_apps_tried_is_counted_over_all_copies() {
        let fixture = Fixture::create().await;
        let copies = [copy(&fixture).await, copy(&fixture).await];
        let (a, b, at) = (fixture.a.organization, fixture.b.organization, now());
        let tried = async |at| {
            let mut all = JoinSet::new();
            for turn in 0..40 {
                let store = copies[turn % 2].clone();
                all.spawn(async move { store.may_try_an_app(a, at).await.unwrap() });
            }
            let all = all.join_all().await;
            all.iter().filter(|one| **one == NOW).count()
        };
        assert_eq!(tried(at).await, 15);
        assert_eq!(copies[1].may_try_an_app(b, at).await, Ok(NOW));
        let mut in_an_hour = 15;
        for four_minutes in 1..15 {
            in_an_hour += tried(at + Duration::minutes(4) * four_minutes).await;
        }
        assert_eq!(in_an_hour, 29);
    }

    /// Whoever was let in and asks no more than they may is not told that they ask too much.
    #[tokio::test]
    async fn a_full_server_is_not_the_callers_fault() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let caller = [1; 32];
        let (id, who) = store.known.line_of(&caller);
        let hurried = store.with_patience(std::time::Duration::from_secs(1));
        let turns = all_turns(async || hurried.judge(id, who).await).await;
        assert_eq!(hurried.may_ask(caller, now()).await, Err(Error::Busy));
        drop(turns);
        // On a slow server this takes longer than whoever hurries has.
        assert_eq!(store.may_ask(caller, now()).await, Ok(NOW));
    }

    /// Refusals R20 and R25: anyone can send nonsense in the name of an app.
    #[tokio::test]
    async fn what_apps_send_wrong_does_not_fill_the_log() {
        let fixture = Fixture::create().await;
        let (store, start) = (&fixture.store, now());
        let owner = Some(fixture.a.organization);
        let person = Some(fixture.a.member.person);
        let one = ToNote {
            what: "app_request",
            owner,
            app: None,
            person: None,
            from: from("192.0.2.1"),
        };
        let noted = |one, times, at| {
            (0..times)
                .filter(|_| store.memory.is_noted(one, at))
                .count()
        };
        assert_eq!(noted(ToNote { owner: None, ..one }, 400, start), 300);
        // An app takes a part of what a network can have written down, whoever it is of.
        let [wiki, desk] = [AppId::new(), AppId::new()].map(Some);
        let of_app = |app| ToNote { app, ..one };
        assert_eq!(noted(of_app(wiki), 400, start), 100);
        assert_eq!(noted(of_app(desk), 400, start), 100);
        assert_eq!(noted(one, 400, start), 100);
        // Neither someone who is signed in there, nor another network, has less because of it.
        let known = ToNote {
            person,
            ..of_app(wiki)
        };
        assert_eq!(noted(known, 400, start), 100);
        let other = ToNote {
            from: from("192.0.2.2"),
            ..of_app(wiki)
        };
        assert_eq!(noted(other, 400, start), 100);
        let later = start + NOTED_OF_AN_APP.every * 2;
        assert_eq!(noted(of_app(wiki), 400, later), 2);

        // However many networks there are, there is an end to it, and not for who is signed in.
        let start = start + Duration::DAY;
        let many = (0..2000)
            .filter(|n| {
                let from = from(&format!("198.51.{}.{}", 100 + n / 250, n % 250));
                store.memory.is_noted(ToNote { from, ..one }, start)
            })
            .count();
        assert_eq!(many, 1000);
        assert_eq!(noted(known, 400, start), 100);
        // Of those that got no entry nothing is kept: the networks, their sum, the person and the app.
        let kept = |at| {
            let noted = &store.memory.lock().noted;
            noted.values().filter(|until| **until > at).count()
        };
        assert_eq!(kept(start - Duration::HOUR), 1000 + 1 + 2);
        let event = Event::SessionEnded;
        let count = async || {
            let count = "SELECT count(*) FROM audit_log WHERE reference = 'one'";
            fixture.database.value(count).await
        };
        *store.memory.lock() = Remembered::default();
        let refused = async || {
            let noted = store
                .app_request_refused(None, None, &event, "one", None)
                .await;
            assert_eq!(noted, Ok(()));
        };
        refused().await;
        assert_eq!(count().await, "1");
        // Used up for longer than this test takes, however slow the server is.
        let nobodys = ToNote {
            owner: None,
            from: None,
            ..one
        };
        assert_eq!(noted(nobodys, 300, start + Duration::DAY), 300);
        refused().await;
        refused().await;
        assert_eq!(count().await, "1");
        store.remove_expired().await.unwrap();
        let entry = "SELECT details->>'count' FROM audit_log WHERE kind = 'tries_refused'";
        assert_eq!(fixture.database.value(entry).await, "2");
    }

    /// Uses up what someone, or a network, can have written down at one app, for longer than a test takes,
    /// however slow the server is.
    fn write_all_down(store: &Store, one: ToNote) {
        let later = now() + Duration::DAY;
        let times = (0..200).filter(|_| store.memory.is_noted(one, later));
        assert_eq!(times.count(), NOTED_OF_AN_APP.at_once as usize);
        store.memory.lock().refused.clear();
    }

    /// The same for someone who opens an app over and over that does not open for them. What gets no
    /// entry in one log gets none in the other.
    #[tokio::test]
    async fn who_is_turned_away_does_not_fill_two_logs() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        let app = "SELECT jsonb_build_object('id', id, 'name', name::text, 'title', title::text)
            FROM apps WHERE id = ";
        let app = fixture.database.value(format!("{app}'{}'", a.app)).await;
        let app: Mention<AppId> = serde_json::from_str(&app).unwrap();
        let place = Place {
            organization: b.organization,
            membership: b.shared.membership,
        };
        let is_off = TurnedAway {
            reason: Reason::AppOff,
            places: vec![place],
            app_owner: Some(a.organization),
        };
        let refused = async |turned_away: &TurnedAway, times| {
            for _ in 0..times {
                let noted = store.app_refused(fixture.shared, &app, turned_away, None, None, "off");
                assert_eq!(noted.await, Ok(()));
            }
        };
        let theirs = ToNote {
            what: "app_refused",
            owner: Some(a.organization),
            app: Some(app.id),
            person: Some(fixture.shared),
            from: None,
        };
        refused(&is_off, 1).await;
        write_all_down(store, theirs);
        refused(&is_off, 5).await;
        // What an app sends in the name of the same person counts with it.
        let came_as = Some(CameAs {
            person: fixture.shared,
            through: b.organization,
        });
        let wrong = Event::AppRequestRefused {
            app: Some(app.clone()),
            asked_at: None,
            told_app: None,
            saml: None,
            why: RequestFault::Unreadable,
            sign_in: None,
            sent: None,
            allowed: Vec::new(),
        };
        let noted = async |came_as, reference| {
            let owner = Some(a.organization);
            let noted = store.app_request_refused(owner, came_as, &wrong, reference, None);
            assert_eq!(noted.await, Ok(()));
        };
        noted(came_as, "wrong").await;
        noted(None, "strangers").await;
        let count = async |reference, side: OrganizationId| {
            let count = format!(
                "SELECT count(*) FROM audit_log
                WHERE reference = '{reference}' AND organization_id = '{side}'"
            );
            fixture.database.value(count).await
        };
        for side in [a.organization, b.organization] {
            assert_eq!(count("off", side).await, "1");
            assert_eq!(count("wrong", side).await, "0");
        }
        assert_eq!(count("strangers", a.organization).await, "1");
        store.note_refused().await.unwrap();
        // Only the owner of the app is told how often.
        let counted = "SELECT string_agg(concat_ws(' ', details->>'what', details->>'count',
                details->'app'->>'id' = '{app}', organization_id = '{owner}'), ', '
                ORDER BY details->>'what')
            FROM audit_log WHERE kind = 'tries_refused'";
        let counted = counted.replace("{app}", &a.app.to_string());
        let counted = counted.replace("{owner}", &a.organization.to_string());
        let told = "app_refused 5 t t, app_request 1 t t";
        assert_eq!(fixture.database.value(counted).await, told);

        // Where it is their own organization that does not let them in, that one is told, and at which app.
        let open = format!(
            "SET session_replication_role = replica;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            VALUES ('{}', '{}', '{}')",
            a.organization, a.app, b.organization
        );
        fixture.database.run(open).await;
        let not_given = TurnedAway {
            reason: Reason::NoAccess,
            app_owner: None,
            ..is_off
        };
        let owner = Some(b.organization);
        write_all_down(store, ToNote { owner, ..theirs });
        refused(&not_given, 5).await;
        store.note_refused().await.unwrap();
        let counted = format!(
            "SELECT concat_ws(' ', details->>'count', details->'app'->>'title')
            FROM audit_log WHERE kind = 'tries_refused' AND organization_id = '{}'",
            b.organization
        );
        assert_eq!(fixture.database.value(counted).await, "5 Wiki");
    }

    /// Going through all of them for each new one would take longer the more there are.
    #[tokio::test]
    async fn what_is_noted_is_forgotten_now_and_then() {
        let (memory, start) = (Memory::default(), now());
        let note = |organizations: u32, at| {
            for _ in 0..organizations {
                let owner = Some(OrganizationId::new());
                for n in 0..1000 {
                    let one = ToNote {
                        what: "app_request",
                        owner,
                        app: None,
                        person: None,
                        from: from(&format!("198.51.{}.{}", 100 + n / 250, n % 250)),
                    };
                    assert!(memory.is_noted(one, at));
                }
            }
        };
        let kept = || {
            let remembered = memory.lock();
            (remembered.noted.len(), remembered.noted_cleared_at)
        };
        note(9, start);
        assert_eq!(kept(), (9 * 1001, 0));
        // None of them is as good as new yet.
        note(2, start);
        assert_eq!(kept(), (11 * 1001, 2 * MOST));
        // The moment in which each network is as good as new, after one entry that was written down.
        let is_new = start - NOTED.every * (NOTED.at_once - 2)
            + NOTED_OF_STRANGERS.every * NOTED_OF_STRANGERS.at_once;
        note(8, is_new);
        assert_eq!(kept(), (19 * 1001, 2 * MOST));
        note(1, is_new);
        let (there, again_at) = kept();
        assert!(
            there < 10 * 1001 && again_at < 2 * MOST,
            "{there} {again_at}"
        );
        assert!(again_at > 8 * 1001);
    }

    /// Whoever holds a token of an app without a secret can send faults in the name of its person, and so
    /// can a stranger in that of nobody. What tells that a sign-in was ended by one has its entry all
    /// the same, and there is one of those for each sign-in.
    #[tokio::test]
    async fn no_faults_crowd_out_what_ended_a_sign_in() {
        let fixture = Fixture::create().await;
        let (a, store) = (&fixture.a, &fixture.store);
        let wiki = Mention {
            id: a.app,
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        };
        let fault = |why| Event::AppRequestRefused {
            app: Some(wiki.clone()),
            asked_at: None,
            told_app: None,
            saml: None,
            why,
            sign_in: Some(Uuid::now_v7()),
            sent: None,
            allowed: Vec::new(),
        };
        let member = Some(CameAs {
            person: a.member.person,
            through: a.organization,
        });
        let is_written = async |came_as, event: &Event, reference: &str| {
            let owner = Some(a.organization);
            let noted = store.app_request_refused(owner, came_as, event, reference, None);
            assert_eq!(noted.await, Ok(()));
            let count = format!("SELECT count(*) FROM audit_log WHERE reference = '{reference}'");
            fixture.database.value(count).await == "1"
        };
        for came_as in [member, None] {
            let often = ToNote {
                what: "app_request",
                owner: Some(a.organization),
                app: Some(a.app),
                person: came_as.map(|came_as| came_as.person),
                from: None,
            };
            write_all_down(store, often);
            let replayed = Event::RefreshReplayed {
                app: wiki.clone(),
                sign_in: Some(Uuid::now_v7()),
            };
            let who = if came_as.is_some() {
                "member"
            } else {
                "nobody"
            };
            assert!(is_written(came_as, &replayed, &format!("{who} replayed")).await);
            for why in RequestFault::ALL {
                let reference = format!("{who} {}", why.code());
                let is_there = is_written(came_as, &fault(why), &reference).await;
                assert_eq!(is_there, why.ends_the_sign_in(), "{reference}");
            }
        }
    }

    /// What was told to wait is refused without asking the database again, for a moment. What is just
    /// used up is not, since another copy can have given one back.
    #[tokio::test]
    async fn only_what_was_told_to_wait_is_remembered() {
        let fixture = Fixture::create().await;
        let (store, at) = (&fixture.store, now());
        let office = Attempt {
            what: Try::Password,
            about: None,
            from: from("192.0.2.1"),
            at: None,
            session: None,
        };
        for _ in 0..Try::Password.limits().of_network.at_once {
            assert_eq!(store.may_try(office, at).await, Ok(NOW));
        }
        let other = copy(&fixture).await;
        other.put_right(&office).await.unwrap();
        assert_eq!(store.may_try(office, at).await, Ok(NOW));

        let wait = store.may_try(office, at).await;
        assert_eq!(wait, Ok(after(20)));
        let elsewhere = about(Try::Password, "robin", "192.0.2.2");
        assert_eq!(use_up(store, elsewhere, at).await, 10);
        fixture.database.run("DELETE FROM tries").await;
        assert_eq!(store.may_try(office, at).await, wait);
        assert_ne!(store.may_try(elsewhere, at).await, Ok(NOW));
        assert_eq!(other.may_try(office, at).await, Ok(NOW));
        let later = at + REMEMBERED;
        assert_eq!(store.may_try(office, later).await, Ok(NOW));
    }

    /// What there is no turn for has to come back in a moment, and what was good goes on without it.
    #[tokio::test]
    async fn nobody_who_was_good_is_turned_away_because_there_is_no_turn_to_count() {
        let fixture = Fixture::create().await;
        let at = now();
        let robin = about(Try::Password, "robin", "192.0.2.1");
        assert_eq!(fixture.store.may_try(robin, at).await, Ok(NOW));
        // Only for what waits in vain. On a slow server a good try takes longer than that.
        let store = fixture
            .store
            .with_patience(std::time::Duration::from_secs(1));
        let caller = Caller::Unknown;
        let turns = all_turns_to_count(&store).await;
        let wrong = about(Try::Password, "somebody", "192.0.2.1");
        assert_eq!(store.may_try(wrong, at).await, Ok(after(1)));
        // What the pages tell them by: they have done nothing too often.
        assert!(matches!(after(1), MayTry::After(wait) if wait <= hallkeep_core::A_MOMENT));
        store.it_worked(robin).await;
        let network = "SELECT held_until FROM tries WHERE kind = 'password'
            AND held_until <> '-infinity'";
        let before = fixture.database.value(network).await;
        let growing = Try::Password.limits().of_one.unwrap();
        let held = store.count(("password", [1; 32]), growing, Line::Trying(caller), at);
        assert_eq!(held.await, Ok(Some(at + NO_ROOM)));
        drop(turns);
        // The count is put right when there is one again: for the one, and for the whole network.
        let database = &fixture.database;
        let one = "SELECT count(*) FROM tries WHERE kind = 'password' AND held_until = '-infinity'";
        until("the count is put right", async || {
            database.value(one).await == "0" && database.value(network).await != before
        })
        .await;
    }

    #[tokio::test]
    async fn who_is_known_waits_for_a_turn_all_the_time_they_have() {
        let fixture = Fixture::create().await;
        let (second, at) = (std::time::Duration::from_secs(1), now());
        let store = fixture.store.with_patience(second * 4);
        let (person, by) = (fixture.a.member.person, SignedInBy::Passkey);
        let started = store.start_session(person, by, [9; 32], at).await;
        started.unwrap().unwrap();
        let turns = all_turns_to_count(&store).await;
        let stranger = Attempt {
            what: Try::PasskeyAsked,
            about: None,
            from: from("192.0.2.1"),
            at: None,
            session: None,
        };
        let known = Attempt {
            session: Some([9; 32]),
            ..stranger
        };
        let release = async {
            sleep(second * 3).await;
            drop(turns);
        };
        let (known, stranger, ()) = tokio::join!(
            store.may_try(known, at),
            store.may_try(stranger, at),
            release
        );
        assert_eq!((known, stranger), (Ok(NOW), Ok(after(1))));
    }

    /// Whatever became of those who should have counted it, whoever tries is told something.
    #[tokio::test]
    async fn nobody_waits_for_ever_to_be_counted() {
        let fixture = Fixture::create().await;
        let patience = std::time::Duration::from_millis(100);
        let store = fixture.store.with_patience(patience);
        let robin = about(Try::Password, "robin", "192.0.2.1");
        for of in Counts::of(&robin, None, SIGN_UP_LETTERS).rates {
            assert!(store.memory.join((of.count, 0), |_| ()));
        }
        let started = Instant::now();
        let told = store.may_try(robin, now()).await;
        assert_eq!(told, Err(Error::Unavailable));
        assert!(started.elapsed() >= patience);
        // Nor to be let in: that goes on without it, after half the time they have.
        let store = store.with_patience(std::time::Duration::from_secs(2));
        let started = Instant::now();
        store.it_worked(robin).await;
        let (took, second) = (started.elapsed(), std::time::Duration::from_secs(1));
        assert!(took >= second && took < second * 3, "{took:?}");
    }

    /// Or a flood would wait for the disk, once for each count. What lets someone in does wait.
    #[tokio::test]
    async fn only_counting_does_not_wait_for_the_disk() {
        let fixture = Fixture::create().await;
        fixture
            .database
            .run(
                "DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET synchronous_commit = on',
                    current_database()); END $$",
            )
            .await;
        let store = copy(&fixture).await;
        for (system, waits) in [
            (System::SignIn, "on"),
            (System::Tries, "off"),
            (System::SignIn, "on"),
        ] {
            let found = store.system(system, |mut tx| async move {
                let found: String = sqlx::query_scalar("SHOW synchronous_commit")
                    .fetch_one(tx.connection())
                    .await?;
                Ok((tx, found))
            });
            assert_eq!(found.await.unwrap(), waits, "{system:?}");
        }
    }

    /// Those that come at once are one statement, and not one each.
    #[tokio::test]
    async fn what_comes_at_once_is_counted_together() {
        let fixture = Fixture::create().await;
        let (store, at) = (&fixture.store, now());
        fixture
            .database
            .run(
                "CREATE TABLE public.written (n int);
                CREATE FUNCTION public.write() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
                    AS $$ BEGIN INSERT INTO public.written VALUES (1); RETURN NULL; END $$;
                CREATE TRIGGER written AFTER INSERT OR UPDATE ON tries
                    FOR EACH ROW EXECUTE FUNCTION public.write()",
            )
            .await;
        let mut all = JoinSet::new();
        for _ in 0..500 {
            let store = store.clone();
            all.spawn(async move {
                let office = Attempt {
                    what: Try::SignInBegun,
                    about: None,
                    from: from("192.0.2.1"),
                    at: None,
                    session: None,
                };
                let may = store.may_try(office, at).await.unwrap();
                store.it_worked(office).await;
                may
            });
        }
        assert!(all.join_all().await.iter().all(|one| *one == NOW));
        let written = fixture
            .database
            .value("SELECT count(*) FROM public.written");
        let written: u32 = written.await.parse().unwrap();
        assert!(written < 50, "{written}");
        until("all are counted", async || {
            store.memory.lock().together.is_empty()
        })
        .await;
        // All of them were given back.
        let office = Attempt {
            what: Try::SignInBegun,
            about: None,
            from: from("192.0.2.1"),
            at: None,
            session: None,
        };
        assert_eq!(use_up(store, office, at).await, 1000);
    }
}
