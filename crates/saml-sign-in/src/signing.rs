//! Where answers are signed: apart from the web threads, and only a few at once (ticket 32). A signature takes long
//! enough that a crowd of them on a web thread would keep everybody waiting who has anything else on it.
//!
//! Whoever is signed in goes before all who are not, so that no stranger's question takes their turn. Among either,
//! each organization whose apps are asked for has one turn and then goes behind the others, and in it each who asks.
//! So nobody's many hold up somebody else's one. They go in rounds, in which nobody has more than [`OF_A_ROUND`] turns:
//! an organization with many people who each ask once waits for no others who ask again and again. Whoever asks stands in one organization at a time, whatever they ask
//! for meanwhile, so nobody has more turns for having more organizations.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hallkeep_core::{CameFrom, OrganizationId, PersonId};
use tokio::sync::oneshot;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, timeout};

/// How long an answer waits for its turn. A request may take twice as long.
const PATIENCE: Duration = Duration::from_secs(10);
/// How many who are signed in have a place at once. A slow machine signs for all of them within [`PATIENCE`].
const PLACES: usize = 500;
/// How many others have one.
const STRANGERS: usize = 400;
/// So many more, of either, for organizations that have few when one has all the rest.
const KEPT: usize = 50;
/// How many one person has: more than anybody opens at once. With less room it is less, down to one
/// ([`Line::has_room`]).
const OF_ONE: usize = 50;
/// How many turns whoever asks has before everybody else who waits had one: to open an app can take two signatures.
const OF_A_ROUND: usize = 2;
/// How many quiet questions are answered at once in the app's own words where there was no room for them, and how soon
/// there is another one. It is work for whoever asked too much, so there is little of it.
const EXCUSES: u32 = 50;
const AN_EXCUSE_EACH: Duration = Duration::from_millis(100);

/// Too many are before them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Many;

/// Why nothing was signed.
#[derive(Debug)]
pub enum NotSigned {
    Many,
    /// The work broke.
    Broken(tokio::task::JoinError),
}

#[derive(Clone)]
pub struct Signing(Arc<Inner>);

struct Inner {
    at_once: usize,
    lines: Mutex<Lines>,
}

#[derive(Default)]
struct Lines {
    working: usize,
    /// Tells those who wait apart.
    last: u64,
    signed_in: Line,
    strangers: Line,
    /// When all excuses are there again.
    excused: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Asker {
    Person(PersonId),
    /// A whole site of IPv6 is one, or whoever has it would have 65,536 turns.
    Site(Option<IpAddr>),
}

impl Asker {
    fn from(from: Option<CameFrom>) -> Self {
        Self::Site(from.map(|CameFrom(address)| match address.to_canonical() {
            IpAddr::V6(address) => IpAddr::V6((address.to_bits() >> 80 << 80).into()),
            address => address,
        }))
    }
}

/// Who asks, and whose app it is for.
#[derive(Clone, Copy)]
struct Who {
    organization: OrganizationId,
    asker: Asker,
}

/// Of those who are signed in, or of all others.
#[derive(Default)]
struct Line {
    /// How many places there are taken, from before they stand in the line until they are done.
    places: usize,
    of_organization: HashMap<OrganizationId, usize>,
    of_asker: HashMap<Asker, usize>,
    /// Who waits and still has a turn in this round.
    now: Ring,
    /// Who waits for the next one.
    later: Ring,
    /// How many turns each had in this round.
    had: HashMap<Asker, usize>,
}

/// Who waits, in the order of their turns.
#[derive(Default)]
struct Ring(VecDeque<(OrganizationId, Askers)>);

/// Those who wait in one organization, each with all that they wait for.
type Askers = VecDeque<(Asker, VecDeque<Waiting>)>;

struct Waiting {
    number: u64,
    give: oneshot::Sender<Turn>,
}

/// One of the few that sign now. The next one's turn comes when this is dropped.
struct Turn(Option<Arc<Inner>>);

/// Whoever has one gets their turn in time, unless they asked for many: before them go those who wait, and whoever comes
/// meanwhile, each [`OF_A_ROUND`] times at most. So that of somebody who is signed in is taken before their sign-in is
/// saved: after that the same request cannot be sent again.
pub struct Place {
    inner: Arc<Inner>,
    who: Who,
}

/// Leaves the line when whoever waits stops waiting.
struct Waits<'a> {
    inner: &'a Inner,
    who: Who,
    number: u64,
}

impl Line {
    fn has_room(&self, who: Who) -> bool {
        let usual = match who.asker {
            Asker::Person(_) => PLACES,
            Asker::Site(_) => STRANGERS,
        };
        let left = (usual + KEPT).saturating_sub(self.places);
        let of_organization = self.of_organization.get(&who.organization);
        let of_organization = of_organization.copied().unwrap_or_default();
        let of_asker = self.of_asker.get(&who.asker).copied().unwrap_or_default();
        // Nobody has more than a part of what the others leave, so ten who never stop asking leave room for the next.
        if matches!(who.asker, Asker::Person(_)) && of_asker * (PLACES / OF_ONE) >= left {
            return false;
        }
        left > KEPT || of_organization.max(of_asker) * 2 < left
    }

    fn take(&mut self, who: Who) -> Result<(), Many> {
        if !self.has_room(who) {
            return Err(Many);
        }
        self.places += 1;
        *self.of_organization.entry(who.organization).or_default() += 1;
        *self.of_asker.entry(who.asker).or_default() += 1;
        Ok(())
    }

    fn give_back(&mut self, who: Who) {
        self.places = self.places.saturating_sub(1);
        one_less(&mut self.of_organization, who.organization);
        one_less(&mut self.of_asker, who.asker);
    }

    fn join(&mut self, who: Who, new: Waiting) {
        let theirs = self.now.of(who.asker);
        match theirs.or_else(|| self.later.of(who.asker)) {
            Some(theirs) => theirs.push_back(new),
            None => self.stand(who, VecDeque::from([new])),
        }
    }

    /// Behind the others of this round, or of the next one.
    fn stand(&mut self, who: Who, theirs: VecDeque<Waiting>) {
        let had = self.had.get(&who.asker).copied().unwrap_or_default();
        let ring = match had < OF_A_ROUND {
            true => &mut self.now,
            false => &mut self.later,
        };
        ring.add(who, theirs);
    }

    /// Whose turn it is now, who is not in the line any more then.
    fn next(&mut self) -> Option<Waiting> {
        // One that always more people come to would have no end for whoever waits for the next.
        if self.now.0.is_empty() || self.had.len() >= PLACES {
            self.had.clear();
            for (organization, askers) in std::mem::take(&mut self.later).0 {
                for (asker, theirs) in askers {
                    let who = Who {
                        organization,
                        asker,
                    };
                    self.now.add(who, theirs);
                }
            }
        }
        let (who, mut theirs) = self.now.next()?;
        let next = theirs.pop_front();
        *self.had.entry(who.asker).or_default() += 1;
        if !theirs.is_empty() {
            self.stand(who, theirs);
        }
        next
    }

    fn leave(&mut self, asker: Asker, number: u64) {
        self.now.leave(asker, number);
        self.later.leave(asker, number);
    }
}

impl Ring {
    /// What somebody waits for already, in whichever organization.
    fn of(&mut self, asker: Asker) -> Option<&mut VecDeque<Waiting>> {
        let mut askers = self.0.iter_mut().flat_map(|(_, askers)| askers);
        askers
            .find(|(one, _)| *one == asker)
            .map(|(_, theirs)| theirs)
    }

    fn add(&mut self, who: Who, theirs: VecDeque<Waiting>) {
        let new = (who.asker, theirs);
        let mut all = self.0.iter_mut();
        match all.find(|(one, _)| *one == who.organization) {
            Some((_, askers)) => askers.push_back(new),
            None => self.0.push_back((who.organization, VecDeque::from([new]))),
        }
    }

    /// The first of the first organization, which goes behind the others.
    fn next(&mut self) -> Option<(Who, VecDeque<Waiting>)> {
        let (organization, mut askers) = self.0.pop_front()?;
        let (asker, theirs) = askers.pop_front()?;
        if !askers.is_empty() {
            self.0.push_back((organization, askers));
        }
        let who = Who {
            organization,
            asker,
        };
        Some((who, theirs))
    }

    fn leave(&mut self, asker: Asker, number: u64) {
        for (_, askers) in &mut self.0 {
            for (_, theirs) in askers.iter_mut().filter(|(one, _)| *one == asker) {
                theirs.retain(|one| one.number != number);
            }
            askers.retain(|(_, theirs)| !theirs.is_empty());
        }
        self.0.retain(|(_, askers)| !askers.is_empty());
    }
}

fn one_less<K: std::hash::Hash + Eq>(places: &mut HashMap<K, usize>, of: K) {
    if let Some(left) = places.get_mut(&of) {
        *left = left.saturating_sub(1);
        if *left == 0 {
            places.remove(&of);
        }
    }
}

impl Lines {
    fn of(&mut self, asker: Asker) -> &mut Line {
        match asker {
            Asker::Person(_) => &mut self.signed_in,
            Asker::Site(_) => &mut self.strangers,
        }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Lines> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// None when it does not come in time.
    async fn turn(self: &Arc<Self>, who: Who) -> Option<Turn> {
        let (wait, _waits) = {
            let lines = &mut *self.lock();
            // Whoever waits is given a turn as soon as there is one, so nobody is passed by here.
            if lines.working < self.at_once {
                lines.working += 1;
                return Some(Turn(Some(self.clone())));
            }
            lines.last += 1;
            let number = lines.last;
            let (give, wait) = oneshot::channel();
            lines.of(who.asker).join(who, Waiting { number, give });
            let inner = &**self;
            (wait, Waits { inner, who, number })
        };
        timeout(PATIENCE, wait).await.ok()?.ok()
    }
}

impl Drop for Waits<'_> {
    fn drop(&mut self) {
        let mut lines = self.inner.lock();
        lines.of(self.who.asker).leave(self.who.asker, self.number);
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let Some(inner) = self.0.take() else {
            return;
        };
        loop {
            let mut lines = inner.lock();
            let next = lines.signed_in.next();
            let Some(next) = next.or_else(|| lines.strangers.next()) else {
                lines.working = lines.working.saturating_sub(1);
                return;
            };
            drop(lines);
            // Whoever stopped waiting is passed over, and their turn is not lost.
            let Err(mut unwanted) = next.give.send(Turn(Some(inner.clone()))) else {
                return;
            };
            unwanted.0 = None;
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut lines = self.inner.lock();
        lines.of(self.who.asker).give_back(self.who);
    }
}

impl Signing {
    pub fn new() -> Self {
        let threads = std::thread::available_parallelism().map_or(2, usize::from);
        Self::with(threads.clamp(1, 4))
    }

    fn with(at_once: usize) -> Self {
        Self(Arc::new(Inner {
            at_once,
            lines: Mutex::default(),
        }))
    }

    /// For somebody who is signed in. `owner` is whose the app is.
    pub fn place(&self, owner: OrganizationId, person: PersonId) -> Result<Place, Many> {
        self.place_of(owner, Asker::Person(person))
    }

    fn place_of(&self, organization: OrganizationId, asker: Asker) -> Result<Place, Many> {
        let who = Who {
            organization,
            asker,
        };
        self.0.lock().of(asker).take(who)?;
        let inner = self.0.clone();
        Ok(Place { inner, who })
    }

    /// For anybody else, once it was counted that they ask.
    pub async fn for_a_stranger<T: Send + 'static>(
        &self,
        owner: OrganizationId,
        from: Option<CameFrom>,
        sign: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, NotSigned> {
        let place = self.place_of(owner, Asker::from(from));
        place.map_err(|Many| NotSigned::Many)?.sign(sign).await
    }

    /// Whether there is one more answer for an app that asked quietly and for which there was no room. It takes it.
    pub fn may_excuse(&self) -> bool {
        let lines = &mut *self.0.lock();
        let now = Instant::now();
        let from = lines.excused.map_or(now, |then| then.max(now));
        if from - now > AN_EXCUSE_EACH * (EXCUSES - 1) {
            return false;
        }
        lines.excused = Some(from + AN_EXCUSE_EACH);
        true
    }
}

impl Place {
    pub async fn sign<T: Send + 'static>(
        self,
        sign: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, NotSigned> {
        let turn = self.inner.turn(self.who).await.ok_or(NotSigned::Many)?;
        work((turn, self), sign).await
    }
}

/// It goes on also when whoever asked has left, and only then is it the next one's turn.
async fn work<T: Send + 'static>(
    held: impl Send + 'static,
    sign: impl FnOnce() -> T + Send + 'static,
) -> Result<T, NotSigned> {
    let done = spawn_blocking(move || {
        let done = sign();
        drop(held);
        done
    });
    done.await.map_err(NotSigned::Broken)
}

#[cfg(test)]
mod tests {
    use tokio::task::{JoinHandle, yield_now};

    use super::*;

    type Order = Arc<Mutex<Vec<String>>>;
    type Nth = fn(usize) -> Asker;

    fn person() -> Asker {
        Asker::Person(PersonId::new())
    }

    fn at(address: &str) -> Asker {
        Asker::from(Some(CameFrom(address.parse().unwrap())))
    }

    fn who(organization: OrganizationId, asker: Asker) -> Who {
        Who {
            organization,
            asker,
        }
    }

    /// Signs its name when its turn has come.
    async fn waits(signing: &Signing, order: &Order, name: &str, who: Who) -> JoinHandle<()> {
        let (signing, order, name) = (signing.clone(), order.clone(), name.to_owned());
        let waiting = tokio::spawn(async move {
            let place = signing.place_of(who.organization, who.asker).unwrap();
            let signed = place.sign(move || order.lock().unwrap().push(name)).await;
            signed.unwrap();
        });
        yield_now().await;
        waiting
    }

    /// One thread runs only some of those that were spawned before it goes on here.
    async fn all_stand_in_line() {
        for _ in 0..100 {
            yield_now().await;
        }
    }

    /// Everything is as if nobody had ever asked.
    fn is_empty(signing: &Signing) -> bool {
        let lines = signing.0.lock();
        let is_empty = |line: &Line| {
            line.places == 0
                && line.of_organization.is_empty()
                && line.of_asker.is_empty()
                && line.now.0.is_empty()
                && line.later.0.is_empty()
                && line.had.is_empty()
        };
        lines.working == 0 && is_empty(&lines.signed_in) && is_empty(&lines.strangers)
    }

    /// The names in the order in which they were signed, when these waited behind one that signed.
    async fn in_turn(all: Vec<(&str, Who)>) -> Vec<String> {
        let (signing, order) = (Signing::with(1), Order::default());
        let first = signing.0.turn(all[0].1).await.unwrap();
        let mut waiting = Vec::new();
        for (name, who) in all {
            waiting.push(waits(&signing, &order, name, who).await);
        }
        assert!(order.lock().unwrap().is_empty(), "one at a time");
        drop(first);
        for one in waiting {
            one.await.unwrap();
        }
        assert!(is_empty(&signing));
        let order = order.lock().unwrap();
        order.clone()
    }

    /// Refusal: no stranger takes the turn of somebody who is signed in, however many came before.
    #[tokio::test]
    async fn whoever_is_signed_in_goes_before_all_strangers() {
        let owner = OrganizationId::new();
        let mut all = vec![("stranger", who(owner, Asker::from(None))); 50];
        all.extend((0..3).map(|_| ("known", who(owner, person()))));
        let order = in_turn(all).await;
        assert_eq!(order[..4], ["known", "known", "known", "stranger"]);
        assert_eq!(order.len(), 53);
    }

    /// Refusal: an organization, or somebody in it, that asks for much takes nobody else's turn, whether those who ask
    /// are signed in or not.
    #[tokio::test]
    async fn one_that_asks_for_much_leaves_the_others_their_turn() {
        let askers: [Nth; 2] = [|_| person(), |n| at(&format!("192.0.2.{n}"))];
        for asker in askers {
            let (loud, quiet) = (OrganizationId::new(), OrganizationId::new());
            let mut all = Vec::new();
            for who in (0..10).map(|n| who(loud, asker(n))) {
                all.extend(vec![("loud", who); 20]);
            }
            all.push(("of the same", who(loud, asker(10))));
            all.extend(vec![("quiet", who(quiet, asker(11))); 2]);
            let order = in_turn(all).await;
            let turn = |name| order.iter().position(|one| one == name).unwrap();
            assert_eq!(turn("quiet"), 1, "the other organization is next");
            assert_eq!(order[3], "quiet", "and then it goes behind");
            // Once after each of the ten, and the two of the other organization.
            assert_eq!(turn("of the same"), 12);
            assert_eq!(order.len(), 203);
        }
    }

    /// Refusal: whoever asked once and has a place gets their turn, although others who have one never stop asking, each
    /// for an organization of their own. Everybody there goes before them twice at most, however many more they ask for.
    #[tokio::test]
    async fn whoever_asked_once_waits_for_nobody_who_asks_again_and_again() {
        for (loud, each, once) in [(20, 10, 60), (8, 30, 100)] {
            let signing = Signing::with(1);
            let signed = Arc::new(Mutex::new(0));
            let first = signing.0.turn(who(OrganizationId::new(), person())).await;
            let mut never_stop = Vec::new();
            for who in (0..loud).map(|_| who(OrganizationId::new(), person())) {
                for _ in 0..each {
                    let (signing, signed) = (signing.clone(), signed.clone());
                    never_stop.push(tokio::spawn(async move {
                        // It has an end, also where nobody else ever gets a turn.
                        for _ in 0..1000 {
                            if let Ok(place) = signing.place_of(who.organization, who.asker) {
                                let signed = signed.clone();
                                place
                                    .sign(move || *signed.lock().unwrap() += 1)
                                    .await
                                    .unwrap();
                            }
                            yield_now().await;
                        }
                    }));
                }
            }
            all_stand_in_line().await;
            let (office, mut waiting) = (OrganizationId::new(), Vec::new());
            for _ in 0..once {
                let place = signing.place_of(office, person()).unwrap();
                let signed = signed.clone();
                waiting.push(tokio::spawn(place.sign(move || {
                    let mut signed = signed.lock().unwrap();
                    *signed += 1;
                    *signed
                })));
            }
            all_stand_in_line().await;
            drop(first);
            let mut last = 0;
            for one in waiting {
                last = last.max(one.await.unwrap().unwrap());
            }
            for one in never_stop {
                one.abort();
            }
            assert!(last <= once + loud * OF_A_ROUND, "{last} beside {loud}");
        }
    }

    /// And whoever asked for more does not wait for ever while always somebody new comes.
    #[test]
    fn a_round_has_an_end() {
        let (mut line, owner) = (Line::default(), OrganizationId::new());
        let join = |line: &mut Line, asker, number| {
            let (give, _) = oneshot::channel();
            line.join(who(owner, asker), Waiting { number, give });
        };
        let me = person();
        for number in 1..=3 {
            join(&mut line, me, number);
        }
        let mut turns = Vec::new();
        for turn in 1..2000 {
            join(&mut line, person(), 0);
            if line.next().unwrap().number > 0 {
                turns.push(turn);
            }
        }
        assert_eq!(turns.len(), 3, "{turns:?}");
        assert!(turns[1] < 5 && turns[2] > PLACES, "{turns:?}");
    }

    /// Refusal: nobody has more turns for having more organizations, or more networks of one site.
    #[tokio::test]
    async fn nobody_has_a_turn_for_each_organization_of_their_own() {
        let me = person();
        for many in [
            [me; 30],
            std::array::from_fn(|n| at(&format!("2001:db8:1:{n}::1"))),
        ] {
            let mut all: Vec<_> = many
                .into_iter()
                .map(|one| ("mine", who(OrganizationId::new(), one)))
                .collect();
            let other = match many[0] {
                Asker::Person(_) => person(),
                Asker::Site(_) => at("2001:db8:2::1"),
            };
            all.push(("other", who(OrganizationId::new(), other)));
            assert_eq!(in_turn(all).await[1], "other");
        }
    }

    /// Refusal: a line that is full of strangers ends for them, and not for whoever is signed in.
    #[tokio::test(start_paused = true)]
    async fn each_line_has_an_end_of_its_own() {
        let (signing, order) = (Signing::with(1), Order::default());
        let owner = OrganizationId::new();
        let nobody = who(owner, Asker::from(None));
        let first = signing.0.turn(nobody).await.unwrap();
        let mut strangers = Vec::new();
        for _ in 0..STRANGERS {
            strangers.push(waits(&signing, &order, "stranger", nobody).await);
        }
        let one_more = signing.for_a_stranger(owner, None, || ()).await;
        assert!(matches!(one_more, Err(NotSigned::Many)));
        // One who left makes room, and is not in the line any more.
        strangers.pop().unwrap().abort();
        yield_now().await;
        let line = signing.0.lock().strangers.now.0[0].1[0].1.len();
        assert_eq!(line, STRANGERS - 1);
        strangers.push(waits(&signing, &order, "late", nobody).await);

        let known = waits(&signing, &order, "known", who(owner, person())).await;
        drop(first);
        known.await.unwrap();
        assert_eq!(order.lock().unwrap()[0], "known");
        for one in strangers {
            one.await.unwrap();
        }
        // Nobody waits for ever, and nothing is left of whoever gave up.
        let held = signing.0.turn(nobody).await.unwrap();
        let late = signing.place(owner, PersonId::new()).unwrap();
        assert!(matches!(late.sign(|| ()).await, Err(NotSigned::Many)));
        drop(held);
        assert!(is_empty(&signing));
    }

    /// Refusal: an organization has every place that is for all, and those that are kept are for others, of whom none
    /// has all. There is an end to them all.
    #[test]
    fn one_organization_does_not_have_every_place() {
        let all: [(usize, Nth); 2] = [
            (PLACES, |_| person()),
            (STRANGERS, |n| at(&format!("10.0.{}.{}", n / 250, n % 250))),
        ];
        for (usual, asker) in all {
            let signing = Signing::with(1);
            let (loud, mut number) = (OrganizationId::new(), 0);
            let mut take = |organization| {
                number += 1;
                signing.place_of(organization, asker(number))
            };
            // An office whose people all come at once has room for each.
            let mut places: Vec<_> = (0..usual).map(|_| take(loud).unwrap()).collect();
            assert!(take(loud).is_err());
            for rest in [17, 11] {
                let other = OrganizationId::new();
                places.extend((0..rest).map(|_| take(other).unwrap()));
                assert!(take(other).is_err(), "{rest}");
            }
            for _ in 28..KEPT {
                places.push(take(OrganizationId::new()).unwrap());
            }
            assert!(take(OrganizationId::new()).is_err());
            assert_eq!(places.len(), usual + KEPT);
            drop(places);
            assert!(is_empty(&signing));
        }
    }

    /// Whoever has some of the places that are kept does not get the rest through organizations of their own.
    #[test]
    fn nobody_has_all_places_that_are_kept_for_others() {
        let (signing, loud) = (Signing::with(1), OrganizationId::new());
        let site = |n: usize| at(&format!("10.0.{}.{}", n / 250, n % 250));
        let mut places: Vec<_> = (0..STRANGERS)
            .map(|n| signing.place_of(loud, site(n)).unwrap())
            .collect();
        let mut own = 0;
        while let Ok(place) = signing.place_of(OrganizationId::new(), at("192.0.2.1")) {
            places.push(place);
            own += 1;
            assert!(own < KEPT);
        }
        assert_eq!(own, 17);
        assert!(
            signing
                .place_of(OrganizationId::new(), at("192.0.2.2"))
                .is_ok()
        );
    }

    /// Refusal: one who is signed in and never stops asking leaves the places of all others, and so do many of them.
    #[test]
    fn one_person_does_not_have_every_place() {
        let (signing, owner) = (Signing::with(1), OrganizationId::new());
        let me = PersonId::new();
        let mut own: Vec<_> = (0..OF_ONE)
            .map(|_| signing.place(owner, me).unwrap())
            .collect();
        assert_eq!(signing.place(owner, me).err(), Some(Many));
        assert!(signing.place(OrganizationId::new(), me).is_err());
        assert!(signing.place(owner, PersonId::new()).is_ok());
        own.pop();
        assert!(signing.place(owner, me).is_ok());

        // Each takes what they get, and there is room for the next in the very same organization.
        for _ in 0..20 {
            let one = PersonId::new();
            let before = own.len();
            while let Ok(place) = signing.place(owner, one) {
                own.push(place);
                assert!(own.len() < PLACES);
            }
            assert!(own.len() > before);
        }
    }

    /// Refusal: a signature keeps nobody waiting who has something else on the same web thread. There is one here, and
    /// this one is not done before something else was.
    #[tokio::test]
    async fn the_web_thread_goes_on_while_something_is_signed() {
        let signing = Signing::with(1);
        let (tell, told) = std::sync::mpsc::channel();
        let place = signing.place(OrganizationId::new(), PersonId::new());
        let signed = place.unwrap();
        let signed = signed.sign(move || told.recv_timeout(Duration::from_secs(20)));
        let (signed, ()) = tokio::join!(signed, async { tell.send(()).unwrap() });
        assert_eq!(signed.unwrap(), Ok(()));
    }

    #[tokio::test]
    async fn work_that_breaks_and_whoever_left_cost_nobody_their_turn() {
        let (signing, order) = (Signing::with(1), Order::default());
        let owner = OrganizationId::new();
        let broken = signing.place(owner, PersonId::new()).unwrap();
        let broken: Result<(), _> = broken.sign(|| panic!("on purpose")).await;
        assert!(matches!(broken, Err(NotSigned::Broken(_))));
        let first = signing.0.turn(who(owner, person())).await.unwrap();
        let gone = waits(&signing, &order, "gone", who(owner, person())).await;
        let nobody = who(owner, Asker::from(None));
        let stays = waits(&signing, &order, "stays", nobody).await;
        gone.abort();
        assert!(gone.await.is_err());
        drop(first);
        stays.await.unwrap();
        assert_eq!(*order.lock().unwrap(), ["stays"]);
        assert!(is_empty(&signing));
    }

    /// Who waits, with nobody to hear when their turn comes.
    fn waiting(number: u64) -> Waiting {
        let (give, _) = oneshot::channel();
        Waiting { number, give }
    }

    #[tokio::test]
    async fn a_place_and_a_turn_are_held_until_the_work_is_done() {
        let (signing, order) = (Signing::with(1), Order::default());
        let owner = OrganizationId::new();
        let (begins, began) = oneshot::channel();
        let (tell, told) = std::sync::mpsc::channel::<()>();
        let (place, first) = (signing.place(owner, PersonId::new()), order.clone());
        let asked = tokio::spawn(place.unwrap().sign(move || {
            begins.send(()).unwrap();
            // It has an end, also where nobody says to go on.
            let _ = told.recv_timeout(Duration::from_secs(20));
            first.lock().unwrap().push("first".to_owned());
        }));
        began.await.unwrap();
        assert_eq!(signing.0.lock().signed_in.places, 1);
        // Also when whoever asked has left.
        asked.abort();
        assert!(asked.await.is_err());
        let next = waits(&signing, &order, "next", who(owner, person())).await;
        assert_eq!(signing.0.lock().signed_in.places, 2);
        tell.send(()).unwrap();
        next.await.unwrap();
        assert_eq!(*order.lock().unwrap(), ["first", "next"]);
        assert!(is_empty(&signing));
    }

    #[test]
    fn whoever_leaves_takes_their_whole_entry_along() {
        let (mut line, me, you) = (Line::default(), person(), person());
        let mine = who(OrganizationId::new(), me);
        line.join(mine, waiting(1));
        line.join(who(OrganizationId::new(), you), waiting(2));
        line.leave(me, 1);
        // An empty entry that stayed would be given the next turn, and nobody would have it.
        assert_eq!(line.next().map(|next| next.number), Some(2));

        // And in the next round, where whoever had their turns of this one waits.
        line.had.insert(me, OF_A_ROUND);
        line.join(mine, waiting(3));
        line.join(mine, waiting(4));
        assert_eq!(line.later.0[0].1.len(), 1, "they stand there once");
        line.leave(me, 3);
        line.leave(me, 4);
        assert!(line.later.0.is_empty());
    }

    /// Whoever stopped waiting in the very moment of their turn is passed over, and no second turn is made of it.
    #[test]
    fn a_turn_that_nobody_takes_stays_one() {
        let signing = Signing::with(2);
        {
            let mut lines = signing.0.lock();
            lines.working = 2;
            let gone = who(OrganizationId::new(), person());
            lines.signed_in.join(gone, waiting(1));
        }
        drop(Turn(Some(signing.0.clone())));
        assert_eq!(signing.0.lock().working, 1);
    }

    #[test]
    fn an_address_of_ipv4_that_is_written_as_ipv6_is_its_own() {
        assert_ne!(at("::ffff:192.0.2.1"), at("::ffff:192.0.2.2"));
        assert_eq!(at("::ffff:192.0.2.1"), at("192.0.2.1"));
    }

    /// Refusal: what is answered although there was no room has an end, however often it is asked.
    #[tokio::test(start_paused = true)]
    async fn there_are_only_so_many_excuses() {
        let signing = Signing::with(1);
        let many = || (0..1000).filter(|_| signing.may_excuse()).count();
        assert_eq!(many(), 50);
        tokio::time::advance(Duration::from_millis(300)).await;
        assert_eq!(many(), 3);
        tokio::time::advance(Duration::from_secs(3600)).await;
        assert_eq!(many(), 50);
    }
}
