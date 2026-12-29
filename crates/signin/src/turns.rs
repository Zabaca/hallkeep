//! Whose turn it is to ask the server of an outside login (ticket 44, part 2b-2).
//!
//! Anybody can come back with a code that they made up, and Hallkeep has to ask the other server about it. **So what
//! many of them take, they take from each other.** A network from which somebody signed in lately goes first, then one
//! that nothing is known of, and one whose codes were refused goes last.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hallkeep_core::{CameFrom, OrganizationId};
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout};

/// How many questions to other servers are on their way at once, and how many of them for one organization. So whoever
/// comes to one whose server is slow takes no turn away from the people of others.
const AT_ONCE: usize = 50;
const FOR_ONE: usize = 10;
/// How many of one organization's are for all networks together whose codes were refused. An office can be one of them
/// by somebody's doing, so it is more than a few.
const FOR_REFUSED: usize = 5;
/// How many there are for one network, whatever organizations it comes to.
const FROM_ONE: usize = 20;
/// How many are for all organizations together whose servers took longer than this within the last minute. The server
/// can be somebody's own, and then it is as slow as they like.
const FOR_SLOW: usize = AT_ONCE / 2;
const SLOW: Duration = Duration::from_secs(3);
const SLOW_FOR: Duration = Duration::from_secs(60);
/// So many codes were refused, each within this time after the one before.
const SEVERAL: u8 = 3;
const REFUSED_WITHIN: Duration = Duration::from_secs(60);
/// How long it counts that somebody signed in from a network. An office comes back after a holiday.
const SIGNED_IN_WITHIN: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// How many networks are remembered.
const MOST_REMEMBERED: usize = 10_000;
/// How long somebody waits. With what the question may take, it is less than a request may.
pub const WAITS: Duration = Duration::from_secs(7);

/// Whose people come, and from which network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Asker {
    organization: OrganizationId,
    network: Option<IpAddr>,
}

impl Asker {
    pub fn of(organization: OrganizationId, from: Option<CameFrom>) -> Self {
        Self {
            organization,
            network: crate::hashing::network(from),
        }
    }
}

#[derive(Default)]
pub struct Turns(Mutex<Line>);

#[derive(Default)]
struct Line {
    last: u64,
    asks: Vec<Asks>,
    /// In the order in which they came.
    waits: Vec<Waits>,
    seen: HashMap<Asker, Seen>,
    /// The organizations whose servers took long, and when that was last.
    slow: HashMap<OrganizationId, Instant>,
}

struct Asks {
    number: u64,
    by: Asker,
    since: Instant,
}

/// What came of the codes from a network.
#[derive(Clone, Copy, Default)]
struct Seen {
    signed_in: Option<Instant>,
    /// How many were refused, and when the last one was.
    refused: Option<(u8, Instant)>,
}

impl Seen {
    /// No more than [`SEVERAL`].
    fn refusals(&self) -> u8 {
        let lately = self
            .refused
            .filter(|(_, last)| last.elapsed() < REFUSED_WITHIN);
        lately.map_or(0, |(many, _)| many)
    }

    fn has_signed_in(&self) -> bool {
        self.signed_in
            .is_some_and(|at| at.elapsed() < SIGNED_IN_WITHIN)
    }

    /// The lowest goes first.
    fn rank(&self) -> u8 {
        match self.refusals() {
            0 => u8::from(!self.has_signed_in()),
            many => 1 + many,
        }
    }
}

struct Waits {
    number: u64,
    by: Asker,
    goes: oneshot::Sender<()>,
}

/// A turn, or a place in the line. It is given back when this is dropped, also by whoever waits no longer.
pub struct Turn<'a> {
    of: &'a Turns,
    number: u64,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut line = self.of.line();
        let at = line.asks.iter().position(|one| one.number == self.number);
        if let Some(asked) = at.map(|at| line.asks.swap_remove(at))
            && asked.since.elapsed() > SLOW
        {
            line.slow.retain(|_, last| last.elapsed() < SLOW_FOR);
            line.slow.insert(asked.by.organization, Instant::now());
        }
        line.waits.retain(|one| one.number != self.number);
        line.go_on();
    }
}

impl Turns {
    fn line(&self) -> MutexGuard<'_, Line> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// None when it did not come in time. Whoever waits holds nothing that somebody else waits for.
    pub async fn wait(&self, by: Asker) -> Option<Turn<'_>> {
        let (goes, called) = oneshot::channel();
        let number = {
            let mut line = self.line();
            line.last += 1;
            let number = line.last;
            line.waits.push(Waits { number, by, goes });
            line.go_on();
            number
        };
        let turn = Turn { of: self, number };
        timeout(WAITS, called).await.ok()?.ok()?;
        Some(turn)
    }

    /// Somebody signed in here, or the other server said no to a code that they came back with. Nobody who signs in has
    /// it say no often: a code comes from there a moment before, and each is asked about once.
    pub fn answered(&self, by: Asker, signed_in: bool) {
        let mut line = self.line();
        let now = Instant::now();
        let mut seen = line.seen(&by);
        if signed_in {
            seen.signed_in = Some(now);
            // One for one, so that a few refused codes do not slow an office whose people do sign in.
            let left = seen.refusals().saturating_sub(1);
            seen.refused = seen.refused.map(|(_, last)| (left, last));
        } else {
            seen.refused = Some((SEVERAL.min(seen.refusals() + 1), now));
        }
        if line.seen.len() >= MOST_REMEMBERED && !line.seen.contains_key(&by) {
            line.seen
                .retain(|_, seen| seen.has_signed_in() || seen.refusals() > 0);
            // Whoever signed in is forgotten last, or many strangers would have them forgotten.
            let mut all = line.seen.iter();
            let one = all.clone().find(|(_, seen)| !seen.has_signed_in());
            let one = one.or_else(|| all.next()).map(|(by, _)| *by);
            if line.seen.len() >= MOST_REMEMBERED {
                one.and_then(|one| line.seen.remove(&one));
            }
        }
        line.seen.insert(by, seen);
    }
}

impl Line {
    fn seen(&self, by: &Asker) -> Seen {
        self.seen.get(by).copied().unwrap_or_default()
    }

    fn may_ask(&self, by: &Asker) -> bool {
        let many = |of: &dyn Fn(&Asker) -> bool| self.asks.iter().filter(|one| of(&one.by)).count();
        let is_refused = |one: &Asker| self.seen(one).refusals() == SEVERAL;
        let is_there = |one: &Asker| one.organization == by.organization;
        let is_slow = |one: &Asker| {
            let last = self.slow.get(&one.organization);
            last.is_some_and(|last| last.elapsed() < SLOW_FOR)
        };
        self.asks.len() < AT_ONCE
            && (!is_slow(by) || many(&is_slow) < FOR_SLOW)
            && many(&is_there) < FOR_ONE
            && many(&|one| one.network == by.network) < FROM_ONE
            && (!is_refused(by) || many(&|one| is_there(one) && is_refused(one)) < FOR_REFUSED)
            // Until it is known what comes from there, no more are asked about than it takes to know.
            && (self.seen(by).has_signed_in() || many(&|one| one == by) < SEVERAL.into())
    }

    /// Calls everybody whose turn it is.
    fn go_on(&mut self) {
        for rank in 0..=1 + SEVERAL {
            for one in std::mem::take(&mut self.waits) {
                if self.seen(&one.by).rank() == rank && self.may_ask(&one.by) {
                    self.asks.push(Asks {
                        number: one.number,
                        by: one.by,
                        since: Instant::now(),
                    });
                    // Whoever left meanwhile gives it back.
                    let _ = one.goes.send(());
                } else {
                    self.waits.push(one);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::task::JoinSet;
    use tokio::time::sleep;

    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn from(organization: OrganizationId, network: [u8; 4]) -> Asker {
        Asker::of(organization, Some(CameFrom(network.into())))
    }

    impl Line {
        /// Whether one more is asked about beside so many from there.
        fn may_ask_more_than(&mut self, by: &Asker, many: usize) -> bool {
            assert!(self.asks.is_empty());
            let since = Instant::now();
            let one = |_| Asks {
                number: 0,
                by: *by,
                since,
            };
            self.asks = (0..many).map(one).collect();
            let may = self.may_ask(by);
            self.asks.clear();
            may
        }
    }

    /// Everybody comes at once and signs in, and the server takes a second for each. How many had their turn, and how long the last
    /// one was there.
    async fn all_at_once(turns: &Arc<Turns>, people: Vec<Asker>) -> (usize, Duration) {
        let begun = Instant::now();
        let mut come = JoinSet::new();
        for by in people {
            let turns = turns.clone();
            come.spawn(async move {
                let _turn = turns.wait(by).await?;
                sleep(SECOND).await;
                turns.answered(by, true);
                Some(begun.elapsed())
            });
        }
        let asked: Vec<_> = come.join_all().await.into_iter().flatten().collect();
        (asked.len(), asked.into_iter().max().unwrap_or_default())
    }

    /// Brings `at_once` codes that it made up, over and over.
    fn makes_codes_up(of: &mut JoinSet<()>, turns: &Arc<Turns>, by: Asker, at_once: usize) {
        for _ in 0..at_once {
            let turns = turns.clone();
            of.spawn(async move {
                loop {
                    if let Some(_turn) = turns.wait(by).await {
                        sleep(SECOND).await;
                        turns.answered(by, false);
                    }
                }
            });
        }
    }

    /// An office comes at one moment while strangers bring codes that they made up. Nobody of it is turned away where
    /// somebody signed in from it lately, whether the strangers came first or not, and from however many networks.
    #[tokio::test(start_paused = true)]
    async fn made_up_codes_turn_nobody_else_away() {
        for networks in [0, 1, 5, 40] {
            for before in [0, 5] {
                for is_known in [true, false] {
                    let turns = Arc::<Turns>::default();
                    let here = OrganizationId::new();
                    let office = from(here, [203, 0, 113, 5]);
                    if is_known {
                        turns.answered(office, true);
                    }
                    let mut strangers = JoinSet::new();
                    for n in 0..networks {
                        makes_codes_up(&mut strangers, &turns, from(here, [198, 51, 100, n]), 10);
                    }
                    sleep(before * SECOND + Duration::from_millis(1)).await;
                    let (asked, last) = all_at_once(&turns, vec![office; 60]).await;
                    let what = format!("{networks} networks, {before} s before, known {is_known}");
                    println!("{what}: {asked} in, the last after {last:?}");
                    if is_known {
                        assert_eq!(asked, 60, "{what}");
                    }
                    assert!(networks > 5 || asked >= 40, "{what}: {asked}");
                }
            }
        }
    }

    /// Somebody in the office itself had a few codes refused, and stopped. The first who sign in make up for it.
    #[tokio::test(start_paused = true)]
    async fn an_office_with_a_stranger_in_it_goes_on() {
        let office = from(OrganizationId::new(), [203, 0, 113, 5]);
        let turns = Arc::<Turns>::default();
        turns.answered(office, true);
        for _ in 0..SEVERAL {
            turns.answered(office, false);
        }
        let (asked, last) = all_at_once(&turns, vec![office; 60]).await;
        assert_eq!(asked, 60);
        assert!(last <= WAITS + SECOND);
        // As long as nobody signs in, it has half of the turns.
        for _ in 0..SEVERAL {
            turns.answered(office, false);
        }
        assert!(!turns.line().may_ask_more_than(&office, FOR_REFUSED));
        sleep(REFUSED_WITHIN).await;
        assert!(turns.line().may_ask_more_than(&office, FOR_REFUSED));
        for _ in 0..SEVERAL {
            turns.answered(office, false);
        }
        // Those codes say nothing of the people of another organization there.
        let another = from(OrganizationId::new(), [203, 0, 113, 5]);
        assert_eq!(all_at_once(&turns, vec![another; 60]).await.0, 60);
    }

    /// Servers that never answer hold up no more than is for one organization, and for one network.
    #[tokio::test(start_paused = true)]
    async fn each_has_so_many_turns() {
        let turns = Turns::default();
        let network = |n| [203, 0, 113, n];
        let (one, another) = (OrganizationId::new(), OrganizationId::new());
        let mut asks = Vec::new();
        for n in 0..FOR_ONE {
            asks.push(
                turns
                    .wait(from(one, network(u8::try_from(n).unwrap())))
                    .await,
            );
        }
        assert!(turns.wait(from(one, network(100))).await.is_none());
        turns.answered(from(another, network(200)), true);
        for _ in 0..FOR_ONE {
            asks.push(turns.wait(from(another, network(200))).await);
        }
        for _ in FOR_ONE..FROM_ONE {
            let by = from(OrganizationId::new(), network(200));
            asks.push(turns.wait(by).await);
        }
        let more = from(OrganizationId::new(), network(200));
        assert!(turns.wait(more).await.is_none());
        while asks.len() < AT_ONCE {
            let n = u8::try_from(asks.len()).unwrap();
            asks.push(
                turns
                    .wait(from(OrganizationId::new(), [192, 0, 2, n]))
                    .await,
            );
        }
        assert!(asks.iter().all(Option::is_some));
        let last = from(OrganizationId::new(), [192, 0, 2, 200]);
        let begun = Instant::now();
        assert!(turns.wait(last).await.is_none());
        assert_eq!(begun.elapsed(), WAITS);
        // Whoever goes away gives the turn back, whether they had it or waited for it.
        {
            let mut waits = std::pin::pin!(turns.wait(last));
            assert!(timeout(SECOND, &mut waits).await.is_err());
            asks.pop();
            // It was called, and does not look.
        }
        assert!(turns.wait(last).await.is_some());
        asks.clear();
        let line = turns.line();
        assert!(line.asks.is_empty() && line.waits.is_empty());
    }

    /// A few organizations whose servers take nine seconds, and then say yes, have half of the turns, so that somebody of
    /// another one is not turned away. A minute after the last slow answer they are like any other.
    #[tokio::test(start_paused = true)]
    async fn slow_servers_share_half_of_the_turns() {
        let turns = Arc::<Turns>::default();
        let slow: Vec<_> = (0..5)
            .map(|n| from(OrganizationId::new(), [198, 51, 100, n]))
            .collect();
        for by in &slow {
            turns.answered(*by, true);
        }
        let mut theirs = JoinSet::new();
        for by in slow.iter().flat_map(|by| [*by; FOR_ONE]) {
            let turns = turns.clone();
            theirs.spawn(async move {
                loop {
                    if let Some(_turn) = turns.wait(by).await {
                        sleep(9 * SECOND).await;
                    }
                }
            });
        }
        sleep(10 * SECOND).await;
        assert_eq!(turns.line().asks.len(), FOR_SLOW);
        let office = from(OrganizationId::new(), [203, 0, 113, 5]);
        turns.answered(office, true);
        assert_eq!(all_at_once(&turns, vec![office; 60]).await.0, 60);
        theirs.shutdown().await;
        assert!(!turns.line().slow.contains_key(&office.organization));
        assert!(turns.line().slow.contains_key(&slow[0].organization));
        sleep(SLOW_FOR).await;
        let again = slow.iter().flat_map(|by| [*by; FOR_ONE]);
        assert_eq!(
            all_at_once(&turns, again.collect()).await,
            (AT_ONCE, SECOND)
        );
    }

    /// An IPv6 network is one, and at most so many are remembered. Strangers have nobody forgotten who signed in.
    #[test]
    fn so_many_networks_are_remembered() {
        let here = OrganizationId::new();
        let at = |address: String| Asker::of(here, Some(CameFrom(address.parse().unwrap())));
        assert_eq!(at("2001:db8::1".into()), at("2001:db8::2:3".into()));
        let turns = Turns::default();
        let office = at("192.0.2.1".into());
        turns.answered(office, true);
        for n in 0..MOST_REMEMBERED + 10 {
            turns.answered(
                at(format!("2001:db8:{:x}:{:x}::1", n >> 16, n & 0xffff)),
                false,
            );
        }
        let line = turns.line();
        assert_eq!(line.seen.len(), MOST_REMEMBERED);
        assert!(line.seen(&office).has_signed_in());
    }
}
