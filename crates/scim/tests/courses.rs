//! Courses by chance: people come, move and leave, others in the app hand accounts on, and jobs and yeses
//! come in any order. One sentence holds in all of them: nobody's account gets another person's address,
//! unless a person said so and read both names.

#![cfg(test)]

mod common;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use common::*;
use hallkeep_core::MembershipId;
use hallkeep_scim::{
    App, Changes, Closing, ExternalIds, Fault, FindsByAddress, Person, Should, Step, Unclear, Ways,
};
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};

/// The first three are here, and each of them has two addresses. The others are in the app alone.
const NAMES: [&str; 5] = ["Robin Vega", "Kim Lee", "Lee Park", "Dana Roe", "Sam Poe"];
const HERE: usize = 3;

fn address(who: usize, is_new: bool) -> String {
    let name = NAMES[who].to_lowercase().replace(' ', ".");
    let new = if is_new { ".new" } else { "" };
    format!("{name}{new}@example.com")
}

/// How somebody in the app hands an account on.
#[derive(Clone, Copy, Debug)]
enum Hands {
    /// Its addresses alone.
    Addresses,
    /// The address comes beside those that are there.
    Beside,
    /// Addresses, user name and name.
    All,
    /// The user name alone, which is an address.
    UserName,
}

#[derive(Clone, Debug)]
struct HandsOn {
    account: Index,
    to: usize,
    how: Hands,
}

#[derive(Clone, Debug)]
enum Happens {
    HandsOn(HandsOn),
    /// Another system writes its id into it, or takes out what stands there.
    Id(Index, Option<&'static str>),
    IsOpen(Index, bool),
    /// This person shows one of the two addresses of that one, as sales@ goes from one to the next. An
    /// address is never shown by two.
    Shows(usize, usize, bool),
    Leaves(usize),
    Comes(usize),
    /// Something is done for this person: by itself, or with somebody who says yes to whatever is shown.
    /// The step is from a preview of all or from looking up one. Between the look and the doing, somebody
    /// may hand the account on.
    Work {
        who: usize,
        says_yes: bool,
        from_preview: bool,
        between: Option<HandsOn>,
    },
}

fn hands_on() -> impl Strategy<Value = HandsOn> {
    let how = prop::sample::select(vec![
        Hands::Addresses,
        Hands::Beside,
        Hands::All,
        Hands::UserName,
    ]);
    (any::<Index>(), 0..NAMES.len(), how).prop_map(|(account, to, how)| HandsOn {
        account,
        to,
        how,
    })
}

fn happens() -> impl Strategy<Value = Happens> {
    let between = prop::option::weighted(0.2, hands_on());
    let work = (0..HERE, any::<bool>(), any::<bool>(), between);
    let work = work.prop_map(|(who, says_yes, from_preview, between)| Happens::Work {
        who,
        says_yes,
        from_preview,
        between,
    });
    let id = prop::sample::select(vec![None, Some("other-system-7")]);
    prop_oneof![
        8 => work,
        3 => hands_on().prop_map(Happens::HandsOn),
        1 => (any::<Index>(), id).prop_map(|(at, id)| Happens::Id(at, id)),
        1 => (any::<Index>(), any::<bool>()).prop_map(|(at, open)| Happens::IsOpen(at, open)),
        2 => (0..HERE, 0..HERE, any::<bool>())
            .prop_map(|(who, whose, new)| Happens::Shows(who, whose, new)),
        1 => (0..HERE).prop_map(Happens::Leaves),
        1 => (0..HERE).prop_map(Happens::Comes),
    ]
}

/// One of each kind: it takes our id, keeps it as it was made, or keeps none.
fn kinds() -> [(Quirks, Ways); 4] {
    let put = Ways {
        changes: Changes::Put,
        finds_by_address: FindsByAddress::Never,
        ..Ways::default()
    };
    let as_made = Ways {
        external_ids: ExternalIds::KeptAsMade,
        keeps_user_name: false,
        finds_by_external_id: false,
        finds_by_address: FindsByAddress::Email,
        ..Ways::default()
    };
    let not = Ways {
        external_ids: ExternalIds::NotKept,
        ..Ways::default()
    };
    let keeps_none = Quirks {
        external_ids: ExternalIds::NotKept,
        ..STRICT
    };
    [
        (STRICT, Ways::default()),
        (LIKE_GITHUB, put),
        (LIKE_SLACK, as_made),
        (keeps_none, not),
    ]
}

/// All that can come of a course.
const KINDS: [&str; 8] = [
    "made",
    "held",
    "different",
    "written",
    "written by a yes",
    "closed",
    "closed by a yes",
    "closed with a strange address",
];

/// After so many rounds of 1,000 courses a kind that is still rare does not come up any more, and that is a fault.
const MOST_ROUNDS: usize = 10;

/// What came of all courses together, so that none of them is about nothing.
#[derive(Default)]
struct Seen(BTreeMap<&'static str, usize>);

impl Seen {
    fn one(&mut self, what: &'static str) {
        *self.0.entry(what).or_default() += 1;
    }

    /// Whether each of them came up often enough to have been tried.
    fn is_enough(&self) -> bool {
        KINDS.iter().all(|what| self.0.get(what) > Some(&5))
    }
}

/// All addresses that an app's own account says, as text.
fn addresses(account: &Value) -> BTreeSet<String> {
    let emails = account["emails"].as_array().into_iter().flatten();
    let emails = emails.filter_map(|one| one["value"].as_str());
    let name = account["userName"].as_str().filter(|n| n.contains('@'));
    emails.chain(name).map(str::to_lowercase).collect()
}

struct World {
    peer: StandIn,
    app: App,
    ways: Ways,
    closing: Closing,
    people: Vec<Person>,
}

impl World {
    async fn of(kind: usize, closing: Closing, there: &[(usize, Option<&str>)]) -> Self {
        let (quirks, ways) = kinds()[kind].clone();
        let peer = StandIn::new(quirks);
        for (who, id) in there {
            let own = account(&address(*who, false), NAMES[*who]);
            peer.put_there(with(own, json!({ "externalId": id }))).await;
        }
        let people = (0..HERE).map(|who| has(&address(who, false), NAMES[who]));
        Self {
            app: app(&peer, &ways, closing),
            people: people.collect(),
            peer,
            ways,
            closing,
        }
    }

    async fn hands_on(&self, one: &HandsOn) {
        let all = self.peer.all().await;
        if all.is_empty() {
            return;
        }
        let there = one.account.get(&all);
        let new = address(one.to, false);
        let theirs = account(&new, NAMES[one.to]);
        let to = match one.how {
            Hands::Addresses => json!({ "emails": theirs["emails"] }),
            Hands::Beside => {
                let mut emails = there["emails"].as_array().cloned().unwrap_or_default();
                emails.push(json!({ "value": new, "type": "other", "primary": false }));
                json!({ "emails": emails })
            }
            Hands::All => theirs,
            Hands::UserName => json!({ "userName": new }),
        };
        self.peer.alter(there["id"].as_str().unwrap(), to).await;
    }

    async fn alters(&self, at: &Index, to: Value) {
        let all = self.peer.all().await;
        if !all.is_empty() {
            let id = at.get(&all)["id"].as_str().unwrap();
            self.peer.alter(id, to).await;
        }
    }

    async fn goes_on(&mut self, what: &Happens, seen: &mut Seen) {
        match what {
            Happens::HandsOn(one) => self.hands_on(one).await,
            Happens::Id(at, id) => self.alters(at, json!({ "externalId": id })).await,
            Happens::IsOpen(at, is_open) => self.alters(at, json!({ "active": is_open })).await,
            Happens::Shows(who, whose, is_new) => {
                if self.people[*who].should != Should::HaveNone {
                    self.shows(*who, &address(*whose, *is_new));
                }
            }
            Happens::Leaves(who) => self.people[*who].should = Should::HaveNone,
            Happens::Comes(who) => self.shows(*who, &address(*who, false)),
            Happens::Work {
                who,
                says_yes,
                from_preview,
                between,
            } => {
                let step = self.step(*who, *from_preview).await;
                self.works(*who, &step, *says_yes, between.as_ref(), seen)
                    .await;
            }
        }
    }

    fn shows(&mut self, who: usize, address: &str) {
        if !self.others_show(self.people[who].id).contains(address) {
            self.people[who].should = has(address, NAMES[who]).should;
        }
    }

    /// The addresses that all others here show.
    fn others_show(&self, but: MembershipId) -> BTreeSet<String> {
        let others = self.people.iter().filter(|one| one.id != but);
        let shown = others.filter_map(|one| match &one.should {
            Should::Have(profile) => Some(profile.address.clone()),
            Should::HaveNone => None,
        });
        shown.collect()
    }

    async fn step(&self, who: usize, from_preview: bool) -> Step {
        let person = &self.people[who];
        let whole = preview(&self.app, &self.peer, &self.people).await;
        let shown = whole.steps[who].1.clone();
        let everybody = here(&self.people);
        let alone = self.app.look_up(&self.peer, person, &everybody, NOW);
        let alone = alone.await.unwrap();
        // Both ways of looking say the same, and name the same people. Only for an app that cannot be asked for an
        // address or an id, a second account beside the known one is not looked for as long as nobody is asked.
        let reads_all =
            self.ways.finds_by_address == FindsByAddress::Never || !self.ways.finds_by_external_id;
        let asks = matches!(alone, Step::Unclear(_)) || alone.waits_for_a_person();
        if asks || !reads_all {
            assert_eq!(shown, alone);
        } else if shown != alone {
            assert!(matches!(shown, Step::Unclear(_)), "{shown:?} {alone:?}");
        }
        assert_eq!(self.app.beside(person, &alone, &everybody), alone);
        if from_preview { shown } else { alone }
    }

    /// What 33 does with a step, and what it keeps of it.
    async fn works(
        &mut self,
        who: usize,
        step: &Step,
        says_yes: bool,
        between: Option<&HandsOn>,
        seen: &mut Seen,
    ) {
        let another = match step {
            Step::Unclear(Unclear::AnotherId(account)) => Some(account.clone()),
            _ => None,
        };
        let is_asked = step.waits_for_a_person() || another.is_some();
        if is_asked && !says_yes {
            seen.one("held");
            return;
        }
        if let Some(one) = between {
            self.hands_on(one).await;
        }
        let mut person = self.people[who].clone();
        if let Should::Have(profile) = &person.should {
            person.known_as.push(profile.address.clone());
        }
        // What stood in it when a person said yes.
        let read = another.as_ref().or(step.account()).filter(|_| is_asked);
        let mut said = Vec::new();
        if let Some(read) = read {
            said.extend(read.addresses.iter().cloned());
            said.push(read.user_name.clone());
        }

        let before = self.peer.all().await;
        let done = match &another {
            Some(account) => {
                let everybody = here(&self.people);
                let done = self
                    .app
                    .take_over(&self.peer, &person, account, &everybody, NOW);
                done.await.map(Some)
            }
            None => take(&self.app, &self.peer, &person, step).await,
        };
        let after = self.peer.all().await;
        // One that somebody else shows by now is theirs no more, unless it was read just now.
        let others = self.others_show(person.id);
        let mut known = person.known_as.clone();
        known.retain(|one| !others.contains(&one.to_lowercase()));
        known.extend(said.iter().cloned());
        self.is_right(&person, &known, (&before, &after), is_asked, seen);

        match done {
            Ok(there) => {
                if let Some(read) = read {
                    person = person.after_a_yes_to(read);
                }
                if let Some(there) = there {
                    // An account of the app belongs to one person here.
                    for other in &mut self.people {
                        other.account = other.account.take().filter(|id| *id != there.id);
                    }
                    person.account = Some(there.id);
                }
                self.people[who] = person;
            }
            Err(fault) => {
                assert_eq!(before, after, "{fault} {step:?}");
                if fault == Fault::Different {
                    seen.one("different");
                }
                // The app may have been told of it all the same.
                self.people[who].known_as = person.known_as;
            }
        }
    }

    /// Held against what the app really has: `known` is every address that is this person's, or that a person
    /// read when they said yes.
    fn is_right(
        &self,
        person: &Person,
        known: &[String],
        (before, after): (&[Value], &[Value]),
        is_asked: bool,
        seen: &mut Seen,
    ) {
        let known: BTreeSet<_> = known.iter().map(|one| one.to_lowercase()).collect();
        let leaves = person.should == Should::HaveNone;
        let mut written = 0;
        for was in before {
            let is = after.iter().find(|one| one["id"] == was["id"]);
            if is == Some(was) {
                continue;
            }
            written += 1;
            let there = addresses(was);
            let strange: Vec<_> = there.difference(&known).collect();
            let has_ours = was["externalId"] == id(person).as_str();
            let only_closes = leaves
                && has_ours
                && self.ways.external_ids != ExternalIds::NotKept
                && self.closing == Closing::Deactivate;
            assert!(
                strange.is_empty() || only_closes,
                "{strange:?} is not known as theirs, asked {is_asked}: {was} became {is:?}"
            );
            seen.one(match (leaves, is_asked) {
                (true, true) => "closed by a yes",
                (true, false) if !strange.is_empty() => "closed with a strange address",
                (true, false) => "closed",
                (false, true) => "written by a yes",
                (false, false) => "written",
            });
        }
        assert!(written <= 1);
        if after.len() > before.len() {
            seen.one("made");
        }
    }
}

#[test]
fn nobodys_account_gets_another_persons_address_by_itself() {
    let seen = RefCell::new(Seen::default());
    let there = (
        0..NAMES.len(),
        prop::sample::select(vec![None, None, None, Some("other-system-7")]),
    );
    let course = (
        0..4_usize,
        prop::sample::select(vec![Closing::Deactivate, Closing::Delete]),
        prop::collection::vec(there, 0..4),
        prop::collection::vec(happens(), 1..30),
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    // The rarest kinds come up a few times in 1,000 courses, and now and then too seldom to say anything.
    let mut rounds = 0;
    while rounds < MOST_ROUNDS && !seen.borrow().is_enough() {
        rounds += 1;
        let mut runner = TestRunner::new(Config {
            cases: 1000,
            // A course that failed once would fail for every mutant after it.
            failure_persistence: None,
            ..Config::default()
        });
        let ran = runner.run(&course, |(kind, closing, there, course)| {
            let mut own = Seen::default();
            runtime.block_on(async {
                let mut world = World::of(kind, closing, &there).await;
                for what in &course {
                    world.goes_on(what, &mut own).await;
                }
            });
            for (what, times) in own.0 {
                *seen.borrow_mut().0.entry(what).or_default() += times;
            }
            Ok(())
        });
        if let Err(why) = ran {
            panic!("{why}");
        }
    }
    let seen = seen.into_inner();
    assert!(seen.is_enough(), "in {rounds} rounds: {:?}", seen.0);
}
