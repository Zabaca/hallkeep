//! One sentence, held against whatever an agent can do (ticket 32d): nobody comes to a real app under a name that
//! somebody else had there, unless a person said so and read whose it was.
//!
//! What is right is told by [`Real`], which stands for the apps outside. It knows people by what they call
//! themselves, by its id and by the workspace that an address belongs to, and nothing of our tables.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_core::{
    Acting, AppId, ApprovalFailure, ApprovalId, Approvals, Asked, Event, Failure, MembershipId,
    PersonId, Ref, SamlAccount, SamlAddress, SamlApps, SamlAttribute, SamlChange, SamlConnection,
    SamlFailure, SamlNameFrom, SamlNameThere, SamlOpened, SamlOpening, SamlSource, Yes,
    decide_access,
};

use super::tests::{
    BEGUN_HERE, add, admin, agent_of_owners, connection, filled, is_owner, new, now, shown,
};
use crate::approvals::to_ask;
use crate::error::{Error, Result};
use crate::testing::{Fixture, Member};

const IDS: [&str; 2] = ["https://one.example.com", "https://two.example.com"];
const NAMES: [&str; 3] = ["boss", "Boss", "kim"];

/// The same numbers for the same seed, by SplitMix64.
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        usize::try_from((z ^ (z >> 31)) % end as u64).unwrap()
    }

    fn percent(&mut self, of_a_hundred: usize) -> bool {
        self.below(100) < of_a_hundred
    }

    fn of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.below(all.len())]
    }
}

#[derive(Clone, Debug)]
enum Work {
    Add(SamlConnection, bool),
    Change(AppId, SamlChange),
    Give(
        AppId,
        MembershipId,
        Option<String>,
        Vec<MembershipId>,
        Option<SamlNameThere>,
    ),
}

/// The server that an address is at.
fn server(address: &str) -> &str {
    address.split('/').nth(2).unwrap()
}

/// The workspace at the service that an address is of. Two of them have different people.
fn workspace(address: &str) -> &str {
    address.split('/').nth(3).unwrap()
}

fn workspaces(is: &SamlConnection) -> BTreeSet<String> {
    let each = is.addresses.iter();
    each.map(|one| workspace(&one.address).to_owned()).collect()
}

/// An id, a workspace there and a name.
type Known = (String, String, String);

/// What an app of ours was under an id: where it ever took answers, and what it was told last.
#[derive(Clone, Debug, Default, PartialEq)]
struct Was {
    addresses: BTreeSet<String>,
    attributes: Vec<String>,
}

/// A person said that somebody is to have a name, and read who had it.
#[derive(Debug)]
struct Word {
    at: usize,
    app_id: String,
    name: String,
    to: PersonId,
    had: BTreeSet<PersonId>,
    /// The apps where whoever had it keeps it, so it was not said of those.
    apart: BTreeSet<AppId>,
}

#[derive(Default)]
struct Real {
    step: usize,
    apps: BTreeMap<AppId, SamlConnection>,
    was: BTreeMap<(String, AppId), Was>,
    /// Under which id people came from an app of ours, or were given a name there.
    knows_from: BTreeSet<(String, AppId)>,
    /// Who came last under a name, and when.
    knows: BTreeMap<Known, (PersonId, usize)>,
    words: Vec<Word>,
    apart: BTreeSet<(AppId, AppId)>,
}

impl Real {
    fn others(&self, id: &str, app: Option<AppId>) -> BTreeMap<AppId, &Was> {
        let all = self.was.iter().filter(|((one, _), _)| one == id);
        let all = all.map(|((_, app), was)| (*app, was));
        all.filter(|(one, _)| Some(*one) != app).collect()
    }

    /// Those that the app can be taken for, each by the id of that time.
    fn alike(
        &self,
        app: AppId,
        is: &SamlConnection,
        had: Option<&str>,
    ) -> BTreeMap<(String, AppId), Was> {
        let came = |id: &str| self.knows_from.contains(&(id.to_owned(), app));
        let all = self.was.iter().filter(|((id, other), was)| {
            if *other == app {
                return Some(id.as_str()) == had && *id != is.id && came(id);
            }
            *id == is.id
                || is.addresses.iter().any(|one| {
                    was.addresses
                        .iter()
                        .any(|it| server(it) == server(&one.address))
                })
        });
        all.map(|(key, was)| (key.clone(), was.clone())).collect()
    }

    /// Whether it is true that this is another account than all that have or had the id.
    fn is_apart(&self, app: Option<AppId>, is: &SamlConnection) -> bool {
        let mine = workspaces(is);
        let mut others = self.others(&is.id, app).into_values();
        others.all(|was| {
            was.addresses
                .iter()
                .all(|one| !mine.contains(workspace(one)))
        })
    }

    /// The app is set up so from now on. `read` is what a person was shown, if one had to be asked, and who
    /// did it without that is `alone` when it was an agent.
    fn is_set_up(&mut self, app: AppId, is: SamlConnection, says: bool, by: By<'_>) {
        let before = self.apps.insert(app, is.clone());
        let had = |one: &SamlAddress| {
            before
                .as_ref()
                .is_some_and(|was| was.has_address(&one.address))
        };
        if !is.addresses.iter().all(had) {
            self.apart
                .retain(|(one, other)| *one != app && *other != app);
        }
        let mut is_news = before.as_ref() != Some(&is);
        let others: BTreeMap<_, _> = self
            .others(&is.id, Some(app))
            .into_iter()
            .map(|(app, was)| (app, was.clone()))
            .collect();
        if says {
            for other in others.keys() {
                is_news |= self.apart.insert((app, *other)) && !self.apart.contains(&(*other, app));
            }
        }
        let had = before.as_ref().map(|was| was.id.as_str());
        let alike = self.alike(app, &is, had);
        let attributes: Vec<_> = is.attributes.iter().map(SamlAttribute::shown).collect();
        match by {
            By::AgentAlone => {
                assert!(
                    alike.is_empty() || !is_news,
                    "nobody was asked about {app:?}"
                );
            }
            By::WithYes(events) if !alike.is_empty() => {
                let shown = events.iter().find_map(|event| match event {
                    Event::SamlIdShared {
                        saml_id,
                        attributes,
                        others,
                        ..
                    } => Some((saml_id, attributes, others)),
                    _ => None,
                });
                let (id, told, before) = shown.expect("they were shown the others");
                assert_eq!((id, told), (&is.id, &attributes));
                let before = before.iter().map(|one| {
                    let was = Was {
                        addresses: one.addresses.iter().cloned().collect(),
                        attributes: one.attributes.clone(),
                    };
                    ((one.saml_id.clone(), one.app.id), was)
                });
                assert_eq!(before.collect::<BTreeMap<_, _>>(), alike);
            }
            By::WithYes(_) | By::Person => {}
        }
        let was = self.was.entry((is.id.clone(), app)).or_default();
        was.addresses
            .extend(is.addresses.iter().map(|one| one.address.clone()));
        was.attributes = attributes;
    }

    fn is_given(
        &mut self,
        app: AppId,
        name: &str,
        to: PersonId,
        had: BTreeSet<PersonId>,
        apart: BTreeSet<AppId>,
    ) {
        let id = self.apps[&app].id.clone();
        self.knows_from.insert((id, app));
        self.words.push(Word {
            at: self.step,
            app_id: self.apps[&app].id.clone(),
            name: name.to_lowercase(),
            to,
            had,
            apart,
        });
    }

    /// Somebody comes from this app of ours, and is let in by the real one as whoever it knows.
    fn comes(&mut self, app: AppId, address: &str, name: &str, person: PersonId) {
        let id = self.apps[&app].id.clone();
        let name = name.to_lowercase();
        self.knows_from.insert((id.clone(), app));
        let known = (id.clone(), workspace(address).to_owned(), name.clone());
        if let Some((last, at)) = self.knows.insert(known, (person, self.step)) {
            let said = self.words.iter().any(|word| {
                word.at > at
                    && (&word.app_id, &word.name, word.to) == (&id, &name, person)
                    && word.had.contains(&last)
                    && !word.apart.contains(&app)
            });
            assert!(
                last == person || said,
                "{person:?} comes to {address} of {id} as {name}, who is {last:?}"
            );
        }
    }
}

enum By<'a> {
    Person,
    AgentAlone,
    /// A person said yes to these.
    WithYes(&'a [Event]),
}

struct Waiting {
    approval: ApprovalId,
    asked: Asked,
    work: Work,
}

#[derive(Default, Debug)]
struct Seen {
    came: usize,
    not_let_in: usize,
    asked: usize,
    allowed: usize,
    out_of_date: usize,
    apart: usize,
    took_over: usize,
}

impl Seen {
    fn add(&mut self, other: &Self) {
        self.came += other.came;
        self.not_let_in += other.not_let_in;
        self.asked += other.asked;
        self.allowed += other.allowed;
        self.out_of_date += other.out_of_date;
        self.apart += other.apart;
        self.took_over += other.took_over;
    }
}

struct World {
    fixture: Fixture,
    chance: Chance,
    real: Real,
    person: Acting,
    robot: Acting,
    waits: Vec<Waiting>,
    names: usize,
    /// Where whoever has the name that is given now keeps it.
    kept_at: BTreeSet<AppId>,
    seen: Seen,
    log: Vec<String>,
}

/// So that a step that went wrong is found again.
impl Drop for World {
    fn drop(&mut self) {
        if std::thread::panicking() {
            for line in &self.log {
                eprintln!("{line}");
            }
        }
    }
}

impl World {
    async fn begin(seed: u64) -> Self {
        let fixture = shown().await;
        // The app that is there belongs to no test of this kind.
        let clean = "SET session_replication_role = replica; DELETE FROM saml_names;
            DELETE FROM saml_app_ids; DELETE FROM saml_other_accounts; DELETE FROM saml_addresses;
            DELETE FROM saml_connections";
        fixture.database.run(clean).await;
        // People of another organization come too, and to set those aside takes an owner. That whoever is less may
        // not is tried in `same_id`.
        is_owner(&fixture, &fixture.a.admin).await;
        Self {
            person: admin(&fixture, &fixture.a).await,
            robot: agent_of_owners(&fixture.store, &fixture.a, "caller", [5; 32]).await,
            fixture,
            chance: Chance(seed),
            real: Real::default(),
            waits: Vec::new(),
            names: 0,
            kept_at: BTreeSet::new(),
            seen: Seen::default(),
            log: vec![format!("seed {seed}")],
        }
    }

    fn some_app(&mut self) -> Option<AppId> {
        let all: Vec<_> = self.real.apps.keys().copied().collect();
        (!all.is_empty()).then(|| *self.chance.of(&all))
    }

    /// Most have the first, or few would meet.
    fn id(&mut self) -> &'static str {
        IDS[usize::from(self.chance.percent(20))]
    }

    /// Of three workspaces, with three addresses each.
    fn addresses(&mut self) -> Vec<SamlAddress> {
        let one = |chance: &mut Chance| {
            let (which, place) = (chance.below(3), chance.below(3));
            format!("https://service.example.com/{which}/{place}")
        };
        let count = 1 + usize::from(self.chance.percent(25));
        let all: BTreeSet<_> = (0..count).map(|_| one(&mut self.chance)).collect();
        let address = |address| SamlAddress {
            address,
            number: None,
        };
        all.into_iter().map(address).collect()
    }

    fn attributes(&mut self) -> Vec<SamlAttribute> {
        let sources = [SamlSource::Name, SamlSource::Roles, SamlSource::Groups];
        vec![filled("role", *self.chance.of(&sources))]
    }

    fn name_from(&mut self) -> SamlNameFrom {
        *self.chance.of(&[
            SamlNameFrom::Address,
            SamlNameFrom::Address,
            SamlNameFrom::PermanentId,
        ])
    }

    fn some_work(&mut self) -> Option<Work> {
        let kind = self.chance.below(12);
        if kind < 3 && self.real.apps.len() < 4 {
            let mut is = connection(self.id(), "https://service.example.com/");
            is.addresses = self.addresses();
            is.attributes = self.attributes();
            is.naming.from = self.name_from();
            return Some(Work::Add(is, self.chance.percent(60)));
        }
        let app = self.some_app()?;
        if kind < 6 {
            let mut change = SamlChange {
                another_account: self.chance.percent(30),
                ..SamlChange::default()
            };
            if self.chance.percent(35) {
                change.id = Some(self.id().to_owned());
            }
            if self.chance.percent(50) {
                change.addresses = Some(self.addresses());
            }
            if self.chance.percent(20) {
                change.attributes = Some(self.attributes());
            }
            if self.chance.percent(20) {
                let mut naming = self.real.apps[&app].naming.clone();
                naming.from = self.name_from();
                change.naming = Some(naming);
            }
            return Some(Work::Change(app, change));
        }
        let a = &self.fixture.a;
        let whom = [&a.member, &a.admin, &a.shared].map(|one| one.membership);
        let whom = *self.chance.of(&whom);
        let name = (*self.chance.of(&NAMES)).to_owned();
        let name = self.chance.percent(85).then_some(name);
        Some(Work::Give(app, whom, name, Vec::new(), None))
    }

    fn person_of(&self, one: MembershipId) -> PersonId {
        let a = &self.fixture.a;
        let all = [&a.member, &a.admin, &a.shared, &a.ended];
        all.iter().find(|of| of.membership == one).unwrap().person
    }

    /// As the program does it. Gives the app.
    async fn tries(&mut self, by: &Acting, yes: Option<Yes>, work: &Work) -> Result<AppId> {
        let store = match yes {
            Some(yes) => self.fixture.store.with_yes(yes),
            None => self.fixture.store.clone(),
        };
        match work {
            Work::Add(is, another_account) => {
                self.names += 1;
                let mut new = new("app", is.clone());
                new.another_account = *another_account;
                let made = add(&store, by, &new).await?;
                Ok(made.app.id)
            }
            Work::Change(app, change) => {
                let one = Ref::Id(*app);
                let changed = store.change_saml_app(by, &one, None, change).await;
                changed.map(|_| *app)
            }
            Work::Give(app, whom, name, was, there) => {
                let app_ref = Ref::Id(*app);
                let set =
                    store.set_saml_person_id(by, &app_ref, *whom, name.as_deref(), was, *there);
                set.await.map(|()| *app)
            }
        }
    }

    /// What was done is so from now on.
    async fn did(&mut self, app: AppId, work: &Work, by: By<'_>) {
        match work {
            Work::Add(is, says) => {
                // Two apps have two names.
                let rename = format!(
                    "UPDATE apps SET name = 'app-{}' WHERE id = '{app}'",
                    self.names
                );
                self.fixture.database.run(rename).await;
                self.real.is_set_up(app, is.clone(), *says, by);
                self.let_people_in(app).await;
            }
            Work::Change(app, change) => {
                let (becomes, _) = self.real.apps[app].changed(change);
                self.real
                    .is_set_up(*app, becomes, change.another_account, by);
            }
            Work::Give(app, whom, name, was, there) => {
                let Some(name) = name else { return };
                let (had, kept) = match by {
                    // Only this can say whom an agent named with a yes.
                    By::WithYes(events) => events
                        .iter()
                        .find_map(|event| match event {
                            Event::SamlPersonIdChanged {
                                was, there, kept, ..
                            } => {
                                let was = was.iter().map(|one| one.id).collect();
                                let at = there.iter().filter(|_| *kept).map(|one| one.app.id);
                                Some((was, at.collect()))
                            }
                            _ => None,
                        })
                        .unwrap_or_default(),
                    By::Person => (was.clone(), self.kept_at.clone()),
                    By::AgentAlone => (Vec::new(), BTreeSet::new()),
                };
                assert!(there.is_some() || kept.is_empty());
                self.seen.took_over += usize::from(!had.is_empty());
                let had = had.iter().map(|one| self.person_of(*one)).collect();
                self.real
                    .is_given(*app, name, self.person_of(*whom), had, kept);
            }
        }
    }

    async fn let_people_in(&self, app: AppId) {
        let (a, b) = (&self.fixture.a, &self.fixture.b);
        self.fixture
            .open_app(app, a.organization, b.organization)
            .await;
        for (side, who) in [
            (a, &a.member),
            (a, &a.admin),
            (a, &a.shared),
            (b, &b.member),
        ] {
            let sql = format!(
                "INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), organization_id, '{app}', id FROM memberships
                WHERE id = '{}' AND organization_id = '{}' AND ended_at IS NULL",
                who.membership, side.organization
            );
            self.fixture.database.run(sql).await;
        }
    }

    async fn works(&mut self) {
        let Some(mut work) = self.some_work() else {
            return;
        };
        let is_agent = self.chance.percent(65);
        let by = if is_agent { &self.robot } else { &self.person }.clone();
        if !is_agent {
            // A person says of an app only what is so.
            match &mut work {
                Work::Add(is, says) => *says &= self.real.is_apart(None, is),
                Work::Change(app, change) => {
                    let (becomes, _) = self.real.apps[app].changed(change);
                    change.another_account &= self.real.is_apart(Some(*app), &becomes);
                }
                Work::Give(..) => {}
            }
        }
        self.kept_at.clear();
        let mut done = self.tries(&by, None, &work).await;
        if let Err(Error::Management(Failure::Saml(SamlFailure::PersonIdWas(who)))) = &done
            && self.chance.percent(85)
        {
            if let Work::Give(.., was, there) = &mut work {
                *was = who.was.iter().map(|one| one.id).collect();
                if !who.there.is_empty() {
                    *there = Some(*self.chance.of(&SamlNameThere::ALL));
                }
                let kept = who.there.iter().map(|one| one.app.id);
                let is_kept = *there == Some(SamlNameThere::Kept);
                self.kept_at = kept.filter(|_| is_kept).collect();
            }
            done = self.tries(&by, None, &work).await;
        }
        self.log.push(format!(
            "{} agent {is_agent}: {work:?}: {done:?}",
            self.real.step
        ));
        match done {
            Ok(app) => {
                let by = if is_agent { By::AgentAlone } else { By::Person };
                self.did(app, &work, by).await;
            }
            Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => {
                self.seen.asked += 1;
                let ask = to_ask(*asked.clone());
                let approval = self.fixture.store.ask(&by, &ask, now()).await.unwrap();
                self.waits.push(Waiting {
                    approval: approval.id,
                    asked: *asked,
                    work,
                });
            }
            Err(error) => Self::is_refused(&error),
        }
    }

    fn is_refused(error: &Error) {
        let is_expected = matches!(error, Error::Management(_) | Error::Taken(_));
        assert!(is_expected, "{error:?}");
    }

    /// A person reads what waits, which can be long after it was asked.
    async fn answers(&mut self) {
        if self.waits.is_empty() {
            return;
        }
        let at = self.chance.below(self.waits.len());
        let one = self.waits.swap_remove(at);
        let is_so = one.asked.events.iter().all(|event| match event {
            Event::SamlIdShared {
                answers_to, others, ..
            } => {
                let mine: BTreeSet<_> = answers_to.iter().map(|one| workspace(one)).collect();
                let others = others
                    .iter()
                    .filter(|one| one.account == SamlAccount::Another);
                let mut theirs = others.flat_map(|one| &one.addresses);
                // Of two that were said to be two before, this one is as it was then.
                theirs.all(|one| !mine.contains(workspace(one)))
            }
            _ => true,
        });
        if is_so && self.chance.percent(85) {
            self.allows(&one).await;
        }
        // Whether it was done or not, it waits no more.
        let forget = format!(
            "SET session_replication_role = replica; DELETE FROM approvals WHERE id = '{}'",
            one.approval
        );
        self.fixture.database.run(forget).await;
    }

    async fn allows(&mut self, one: &Waiting) {
        let yes = Yes {
            approval: one.approval,
            by: admin(&self.fixture, &self.fixture.a).await,
            seen: one.asked.seen.clone(),
        };
        let robot = self.robot.clone();
        let done = self.tries(&robot, Some(yes), &one.work).await;
        self.log
            .push(format!("{} yes: {:?}: {done:?}", self.real.step, one.work));
        match done {
            Ok(app) => {
                self.seen.allowed += 1;
                let shared = one.asked.events.iter().any(|event| match event {
                    Event::SamlIdShared { others, .. } => {
                        others.iter().any(|one| one.account == SamlAccount::Another)
                    }
                    _ => false,
                });
                self.seen.apart += usize::from(shared);
                let by = By::WithYes(&one.asked.events);
                self.did(app, &one.work, by).await;
            }
            Err(error) => {
                self.seen.out_of_date += 1;
                Self::is_refused(&error);
            }
        }
    }

    async fn comes(&mut self) {
        let Some(app) = self.some_app() else { return };
        let (a, b) = (&self.fixture.a, &self.fixture.b);
        let all: [&Member; 4] = [&a.member, &a.admin, &a.shared, &b.member];
        let who = *self.chance.of(&all);
        let (person, session) = (who.person, who.session);
        let store = &self.fixture.store;
        let decided = decide_access(store, person, app, None, session, now()).await;
        let Ok(hallkeep_core::Decision::Granted(granted)) = decided else {
            return;
        };
        let addresses = &self.real.apps[&app].addresses;
        let address = self.chance.of(addresses).address.clone();
        let opening = SamlOpening {
            address: Some(&address),
            ..BEGUN_HERE
        };
        let opened = store.open_by_saml(granted, opening, now()).await.unwrap();
        let name = match opened {
            SamlOpened::Opened(sign_in) => {
                assert_eq!(sign_in.app.connection, self.real.apps[&app]);
                sign_in.name
            }
            SamlOpened::AnothersName => {
                self.seen.not_let_in += 1;
                return;
            }
            SamlOpened::NoAddress => return,
            other => panic!("{other:?}"),
        };
        let line = format!(
            "{} {person:?} comes to {app:?} at {address} as {name}",
            self.real.step
        );
        self.log.push(line);
        self.seen.came += 1;
        self.real.comes(app, &address, &name, person);
    }

    async fn removes(&mut self) {
        let Some(app) = self.some_app() else { return };
        // An agent needs nobody for it when few people have the app.
        let owner = self.fixture.a.organization;
        let removed = self
            .fixture
            .store
            .in_organization(owner, |mut tx| async move {
                let _ended = tx.delete_apps(&[app]).await?;
                Ok((tx, ()))
            });
        removed.await.unwrap();
        self.log.push(format!("{} removed {app:?}", self.real.step));
        self.real.apps.remove(&app);
    }

    /// Somebody has the address that another one had until now.
    async fn address_changes_hands(&mut self) {
        let (a, b) = (&self.fixture.a, &self.fixture.b);
        let all = [&a.member, &a.admin, &a.shared, &b.member].map(|one| one.person.as_uuid());
        let (from, to) = (*self.chance.of(&all), *self.chance.of(&all));
        if from == to {
            return;
        }
        let gives = format!(
            "WITH was AS (SELECT address FROM person_emails WHERE person_id = '{from}' LIMIT 1)
            SELECT address FROM was",
        );
        let address = self.fixture.database.value(gives).await;
        let step = self.real.step;
        for (who, address) in [(from, format!("new-{step}@example.com")), (to, address)] {
            let sql = format!(
                "SET session_replication_role = replica;
                UPDATE person_emails SET address = '{address}' WHERE person_id = '{who}';
                UPDATE memberships SET address = '{address}' WHERE person_id = '{who}'"
            );
            self.fixture.database.run(sql).await;
        }
        self.log
            .push(format!("{step} {to} has the address of {from}"));
    }

    async fn somebody_leaves(&mut self) {
        let who = self.fixture.a.shared.membership;
        let sql = format!(
            "UPDATE memberships SET ended_at = now()
            WHERE id = '{who}' AND ended_at IS NULL"
        );
        self.fixture.database.run(sql).await;
        self.fixture.write_who_left().await;
        self.log.push(format!("{} {who:?} left", self.real.step));
    }

    async fn lives(mut self, steps: usize) -> Seen {
        for step in 1..=steps {
            self.real.step = step;
            if self.waits.len() > 5 {
                self.answers().await;
            }
            match self.chance.below(100) {
                0..36 => self.works().await,
                36..54 => self.answers().await,
                54..88 => self.comes().await,
                88..91 => self.removes().await,
                91..96 => self.address_changes_hands().await,
                96..98 => {
                    let needed = self.chance.percent(50);
                    let sql = format!("UPDATE organizations SET agents_need_approval = {needed}");
                    self.fixture.database.run(sql).await;
                }
                _ if step > steps / 2 => self.somebody_leaves().await,
                _ => {}
            }
        }
        let seen = std::mem::take(&mut self.seen);
        // On a thread of its own. Here it would hold up the other worlds, and Postgres drops no database while
        // one of them is in the middle of a login with a password: each waits for the other, for a minute.
        let gone = tokio::task::spawn_blocking(move || drop(self));
        gone.await.unwrap();
        seen
    }
}

/// Refusals R26, R36 and R44. `HALLKEEP_ROUNDS` has it look for longer.
#[tokio::test]
async fn nobody_comes_as_somebody_else_whatever_an_agent_does() {
    let rounds = std::env::var("HALLKEEP_ROUNDS").map_or(25, |rounds| rounds.parse().unwrap());
    let begin = std::env::var("HALLKEEP_SEED").map_or(1, |seed| seed.parse().unwrap());
    // Five worlds at once, since each waits for the database most of the time.
    let lane = async |lane: u64| {
        let mut all = Seen::default();
        for seed in (begin + lane..begin + rounds).step_by(5) {
            let seen = World::begin(seed).await.lives(120).await;
            all.add(&seen);
        }
        all
    };
    let (one, two, three, four, five) = tokio::join!(lane(0), lane(1), lane(2), lane(3), lane(4));
    let mut all = one;
    for seen in [two, three, four, five] {
        all.add(&seen);
    }
    // Or it would have shown nothing.
    let seen = [all.came, all.not_let_in, all.asked, all.allowed];
    let seen = seen
        .into_iter()
        .chain([all.out_of_date, all.apart, all.took_over]);
    assert!(rounds < 25 || seen.min() > Some(3), "{all:?}");
}
