use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use hallkeep_core::provisioning::{
    Closing, ConnectionChange, FindsByAddress, KnownAccount, Provisioning, SealedToken, Ways,
};
use hallkeep_core::{
    Acting, Doing, Invitations, Jobs, Management, MemberChange, Ref, Work, decide_inside,
};
use hallkeep_scim::{Answer, Method, NotSent, Request, Waits};
use hallkeep_store::testing::{Fixture, Member, end_membership, patient};
use serde_json::{Value, json};
use tokio::sync::Notify;

use super::*;
use app::{Breaks, How, LIKE_SLACK, Peer, Quirks, STRICT, StandIn, TOKEN};

mod answers;
#[path = "../../../scim/tests/common/mod.rs"]
mod app;
mod deletions;
mod leaving;
mod names;
mod report;
mod stays;
mod yes;

/// An app that keeps no id of ours, as some do.
const KEEPS_NO_ID: Quirks = Quirks {
    external_ids: ExternalIds::NotKept,
    ..STRICT
};

/// Our program, with an app that is connected and to which somebody has said yes.
struct World {
    fixture: Fixture,
    ring: KeyRing,
    by: Acting,
}

impl World {
    async fn new(ways: Ways) -> Self {
        let mut fixture = Fixture::create().await;
        // What the program could not do since the database stood still it does later, and nobody here waits for that.
        fixture.store = patient(&fixture.store);
        let sql = "SET session_replication_role = replica;
            DELETE FROM provisioning; DELETE FROM app_accounts; DELETE FROM jobs; DELETE FROM told_addresses;
            UPDATE memberships m SET address = e.address, address_said = true FROM person_emails e
                WHERE e.person_id = m.person_id AND m.ended_at IS NULL";
        fixture.database.run(sql).await;
        let (a, now) = (&fixture.a, now());
        let session = a.admin.session;
        let by = decide_inside(&fixture.store, a.admin.person, a.organization, session, now);
        let by = by.await.unwrap().unwrap();
        let ring = KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap();
        let world = Self { fixture, ring, by };
        let change = ConnectionChange {
            address: Some(StandIn::new(STRICT).address()),
            ways: Some(ways),
            ..world.token()
        };
        world.connect(change).await;
        let agree = "UPDATE provisioning SET agreed_at = now()";
        world.run(agree).await;
        world
    }

    /// Whether the workspace at the app is the organization's alone, as somebody has said, or nobody.
    async fn said_whose(&self, is_said: bool) {
        self.run(&format!(
            "UPDATE provisioning SET own_workspace = {is_said}, said_by_owner = {is_said} WHERE organization_id = '{}'",
            self.fixture.a.organization
        ))
        .await;
    }

    /// The right one, sealed anew.
    fn token(&self) -> ConnectionChange {
        let place = app_token_place(self.fixture.a.organization, self.fixture.a.app);
        let sealed = self.ring.seal(&place, TOKEN.as_bytes()).unwrap();
        ConnectionChange {
            token: Some(SealedToken(sealed.as_bytes().to_vec())),
            ..ConnectionChange::default()
        }
    }

    /// It is said whose the workspace there is, too.
    async fn connect(&self, change: ConnectionChange) {
        let app = Ref::Id(self.fixture.a.app);
        let changed = self
            .store()
            .change_provisioning(&self.by, &app, None, &change);
        changed.await.unwrap();
        self.said_whose(true).await;
    }

    fn store(&self) -> &Store {
        &self.fixture.store
    }

    fn robin(&self) -> &Member {
        &self.fixture.a.member
    }

    async fn run(&self, sql: &str) {
        self.fixture.database.run(sql).await;
    }

    async fn value(&self, sql: &str) -> String {
        self.fixture.database.value(sql).await
    }

    fn accounts<'a, S>(&'a self, sends: &'a S, readings: &'a Readings) -> Accounts<'a, S> {
        Accounts {
            store: self.store(),
            ring: &self.ring,
            sends,
            readings,
            owner: self.fixture.a.organization,
            app: self.fixture.a.app,
        }
    }

    async fn takes(&self) -> Vec<Job> {
        // The database's clock can be a little ahead.
        let soon = now() + time::Duration::seconds(5);
        let taken = self.store().take_jobs(&Doing::default(), soon).await;
        taken.unwrap()
    }

    async fn does(&self, sends: &impl Sends, job: &Job) -> Result<(), NotDone> {
        let readings = Readings::default();
        let accounts = self.accounts(sends, &readings);
        let done = match &job.work {
            Work::FindAccounts { changed } => accounts.find(job, changed).await,
            Work::SettleAccount { member } => accounts.settle(job, *member, true).await,
            Work::CloseAccount { member } => accounts.settle(job, *member, false).await,
            Work::ReadAccounts { asked_by } => accounts.read(job, *asked_by).await,
            // What ends sign-ins, which is not what this is about.
            _ => Ok(()),
        };
        match &done {
            Ok(()) => self.store().job_done(job, now()).await.unwrap(),
            Err(why) => {
                let failed = self.store().job_failed(job, why.met, &why.why, now());
                failed.await.unwrap();
            }
        }
        done
    }

    /// One copy of the program, until nothing is left that can be done now. Those who are to be out come first, or
    /// the others would wait for them in here.
    async fn works(&self, sends: &impl Sends) {
        loop {
            let mut jobs = self.takes().await;
            if jobs.is_empty() {
                return;
            }
            jobs.sort_by_key(|job| !matches!(job.work, Work::CloseAccount { .. }));
            for job in jobs {
                drop(self.does(sends, &job).await);
            }
        }
    }

    /// Time goes by, and whatever another copy had is free again. The look at night is only had by whoever asks for it:
    /// else it would come in between by what time of day it is.
    async fn later(&self) {
        self.run(
            "DELETE FROM silent_lines;
            UPDATE jobs SET next_at = now() WHERE done_at IS NULL AND next_at < now() + interval '50 minutes'
                AND key NOT LIKE '% each night'",
        )
        .await;
    }

    async fn looks(&self) {
        let hourly = "UPDATE jobs SET next_at = now()
            WHERE done_at IS NULL AND key NOT LIKE '% each night'";
        self.run(hourly).await;
    }

    async fn leaves(&self, who: &Member) {
        let group = Ref::Id(self.fixture.a.group);
        let left = self
            .store()
            .remove_from_group(&self.by, &group, who.membership);
        left.await.unwrap();
    }

    async fn comes(&self, who: &Member) {
        let group = Ref::Id(self.fixture.a.group);
        let come = self.store().add_to_group(&self.by, &group, who.membership);
        come.await.unwrap();
    }

    /// Why something waits for a person, by name.
    async fn waits(&self) -> Vec<(String, Waits)> {
        let waits = "SELECT coalesce(json_agg(json_build_array(m.name, k.waits) ORDER BY m.name), '[]')
            FROM app_accounts k JOIN memberships m ON m.id = k.membership_id WHERE k.waits IS NOT NULL";
        serde_json::from_str(&self.value(waits).await).unwrap()
    }

    async fn stopped(&self) -> String {
        self.value("SELECT coalesce(stopped, 'on') FROM provisioning")
            .await
    }

    /// Forgets all that was done, for another turn in the same database.
    async fn anew(&self) {
        self.run(
            "DELETE FROM jobs; DELETE FROM silent_lines; DELETE FROM app_accounts;
            UPDATE provisioning SET stopped = NULL, agreed_at = now()",
        )
        .await;
    }
}

/// Who has an open account in there, by the address, and how many accounts there are.
async fn open(peer: &StandIn) -> (Vec<String>, usize) {
    let all = peer.all().await;
    let open = all.iter().filter(|one| one["active"] != json!(false));
    let mut open: Vec<_> = open.map(address).collect();
    open.sort();
    (open, all.len())
}

fn address(account: &Value) -> String {
    let address = account["emails"][0]["value"].as_str();
    address.unwrap_or_default().to_owned()
}

/// The way to an app, with something in it that a test puts there: whatever this gives is the answer.
struct Way<'a, F> {
    peer: &'a StandIn,
    asked: AtomicUsize,
    instead: F,
}

impl<'a, F> Way<'a, F> {
    fn new(peer: &'a StandIn, instead: F) -> Self {
        Self {
            peer,
            asked: AtomicUsize::new(0),
            instead,
        }
    }
}

impl<F, A> Sends for Way<'_, F>
where
    F: Fn(usize, Method) -> A + Sync,
    A: Future<Output = Option<Answer>> + Send,
{
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let at = self.asked.fetch_add(1, Ordering::Relaxed);
        match (self.instead)(at, request.method).await {
            Some(answer) => Ok(answer),
            None => self.peer.send(request).await,
        }
    }
}

fn says(status: u16) -> Option<Answer> {
    Some(Answer {
        status,
        retry_after: None,
        body: b"{}".to_vec(),
    })
}

#[tokio::test]
async fn accounts_follow_who_can_open_the_app() {
    for quirks in [STRICT, LIKE_SLACK] {
        let peer = StandIn::new(quirks);
        let ways = peer_ways(&quirks);
        let world = World::new(ways).await;
        let a = &world.fixture.a;
        world.works(&peer).await;
        let all = [
            "admin-a@example.com",
            "member-a@example.com",
            "shared@example.com",
        ];
        assert_eq!(open(&peer).await, (all.map(str::to_owned).to_vec(), 3));
        assert_eq!(world.waits().await, []);
        let writes = peer.writes();
        world.looks().await;
        world.works(&peer).await;
        assert_eq!(
            peer.writes(),
            writes,
            "nothing changed, so nothing is asked for"
        );

        let change = MemberChange {
            name: Some("Robin".to_owned()),
            ..MemberChange::default()
        };
        let robin = a.member.membership;
        let changed = world.store().change_person(&world.by, robin, None, &change);
        changed.await.unwrap();
        world.works(&peer).await;
        let has = |all: &[Value]| all.iter().any(|one| one["displayName"] == "Robin");
        assert!(has(&peer.all().await));

        world.leaves(&a.member).await;
        end_membership(world.store(), &world.by, a.shared.membership)
            .await
            .unwrap();
        world.works(&peer).await;
        assert_eq!(open(&peer).await, (vec![all[0].to_owned()], 3));
        // Their own account is opened again, and no second one is made.
        world.comes(&a.member).await;
        world.works(&peer).await;
        let two = all[..2].iter().map(|one| (*one).to_owned()).collect();
        assert_eq!(open(&peer).await, (two, 3));
        assert_eq!(world.waits().await, []);
    }
}

fn peer_ways(quirks: &Quirks) -> Ways {
    let finds_by_id = quirks.filters.contains(&"externalId");
    let by_address = if quirks.filters.contains(&"email") {
        FindsByAddress::Email
    } else {
        FindsByAddress::Standard
    };
    Ways {
        external_ids: quirks.external_ids,
        keeps_user_name: quirks.keeps_user_name,
        finds_by_external_id: finds_by_id,
        finds_by_address: by_address,
        ..Ways::default()
    }
}

/// Refusal R40. Wherever our program or the app stops, another copy goes on, nobody gets a second account, and
/// whoever left has no open one that nobody is told of.
#[tokio::test]
async fn stopped_after_any_request_another_copy_ends_it() {
    stopped_after_any_request(STRICT).await;
}

/// The same.
#[tokio::test]
async fn stopped_at_an_app_that_keeps_the_first_id_another_copy_ends_it() {
    stopped_after_any_request(LIKE_SLACK).await;
}

/// The same.
#[tokio::test]
async fn stopped_at_an_app_that_keeps_no_id_another_copy_ends_it() {
    stopped_after_any_request(KEEPS_NO_ID).await;
}

async fn stopped_after_any_request(quirks: Quirks) {
    tokio::join!(stops_at_each(quirks, false), stops_at_each(quirks, true));
}

/// An app that says that something went wrong is to a job as one that does not answer, so there are three ways here
/// and not five. The crate tries them all.
async fn stops_at_each(quirks: Quirks, is_leaving: bool) {
    let world = World::new(peer_ways(&quirks)).await;
    // One person is enough, and the others would only be asked about as well.
    world
        .run(
            "DELETE FROM access WHERE membership_id IS NOT NULL;
            SET session_replication_role = replica;
            UPDATE memberships SET address_said = false WHERE name <> 'member'",
        )
        .await;
    let asked = stops_once(&world, quirks, is_leaving, None).await;
    assert!(asked.iter().any(|one| !one.starts_with("Get")), "{asked:?}");
    for (after, request) in asked.iter().enumerate() {
        for how in [How::Dies, How::NotThere, How::Lost] {
            // Where nothing is written, it is the same whether the question got there.
            if how != How::Lost || !request.starts_with("Get") {
                stops_once(&world, quirks, is_leaving, Some((how, after))).await;
            }
        }
    }
}

/// Gives what the app was asked by the copy that is stopped, or by one that is not.
async fn stops_once(
    world: &World,
    quirks: Quirks,
    is_leaving: bool,
    stop: Option<(How, usize)>,
) -> Vec<String> {
    let what = format!("{stop:?}, leaving: {is_leaving}");
    let peer = StandIn::new(quirks);
    world.anew().await;
    world.begins().await;
    if is_leaving {
        world.works(&peer).await;
        world.leaves(world.robin()).await;
        peer.asked();
    }
    let (how, after) = stop.unwrap_or((How::Dies, usize::MAX));
    let way = Breaks {
        peer: &peer,
        how,
        after,
        asked: AtomicUsize::new(0),
        died: Notify::new(),
    };
    tokio::select! {
        () = world.works(&way) => {}
        () = way.died.notified() => {}
    }
    let asked = peer.asked();
    let is_stopped = way.asked.load(Ordering::Relaxed) > after;
    assert_eq!(is_stopped, stop.is_some(), "{what}");
    world.later().await;
    world.works(&peer).await;
    if !is_leaving {
        let (is_open, all) = open(&peer).await;
        assert_eq!((is_open.len(), all), (1, 1), "{what}");
        world.leaves(world.robin()).await;
        world.works(&peer).await;
    }
    let (is_open, _) = open(&peer).await;
    let is_told = !world.waits().await.is_empty();
    assert!(is_open.is_empty() || is_told, "{what}: {is_open:?}");
    // Our id in an account says whose it is, so there is nothing to ask anybody.
    assert!(
        !is_told || quirks.external_ids == ExternalIds::NotKept,
        "{what}"
    );
    world.comes(world.robin()).await;
    asked
}

impl World {
    /// Has it looked for, as every change does.
    async fn begins(&self) {
        self.run(
            "INSERT INTO jobs (id, organization_id, kind, app_id, data, key)
            SELECT gen_random_uuid(), organization_id, 'find_accounts', app_id, '{\"changed\": []}',
                'find_accounts ' || gen_random_uuid() FROM provisioning",
        )
        .await;
    }
}

/// An app that keeps no id of ours was asked to make an account, and nobody heard whether it did. Then the person
/// leaves. It is looked for by the address it was told, and never forgotten.
#[tokio::test]
async fn an_account_that_may_have_been_made_is_looked_for_when_they_leave() {
    for was_made in [true, false] {
        let peer = StandIn::new(KEEPS_NO_ID);
        let world = World::new(peer_ways(&KEEPS_NO_ID)).await;
        world.works(&peer).await;
        world.leaves(world.robin()).await;
        world.works(&peer).await;
        for one in peer.all().await {
            peer.removes(one["id"].as_str().unwrap());
        }
        world.anew().await;
        world.comes(world.robin()).await;
        let lost = Way::new(&peer, async |_, method| {
            if method == Method::Post && !was_made {
                return says(500);
            }
            None
        });
        world.works(&lost).await;
        // As if the answer had not come.
        world
            .run(
                "SET session_replication_role = replica;
                UPDATE app_accounts SET account_id = NULL, unsure_since = now() - interval '11 minutes'",
            )
            .await;
        world.run("DELETE FROM jobs WHERE done_at IS NULL").await;
        world.leaves(world.robin()).await;
        world.later().await;
        world.works(&peer).await;
        let waits = world.waits().await;
        let of_robin = waits.iter().find(|(name, _)| name == "member");
        let unsure = "SELECT (unsure_since IS NOT NULL)::text FROM app_accounts k
            JOIN memberships m ON m.id = k.membership_id WHERE m.name = 'member'";
        if was_made {
            let Some((_, Waits::MayBeThere(Some(there)))) = of_robin else {
                panic!("{waits:?}")
            };
            assert_eq!(
                there.id.as_str(),
                id_of(&peer, "member-a@example.com").await
            );
            assert_eq!(world.value(unsure).await, "true");
        } else {
            assert_eq!(of_robin, None);
            assert_eq!(world.value(unsure).await, "false");
        }
    }
}

async fn id_of(peer: &StandIn, whose: &str) -> String {
    let all = peer.all().await;
    let one = all.iter().find(|one| address(one) == whose).unwrap();
    one["id"].as_str().unwrap().to_owned()
}

/// A copy stood still for so long that another took its job and ended it. When it goes on, it makes no second
/// account and does not write over what the other wrote.
#[tokio::test]
async fn a_copy_that_comes_back_late_changes_nothing() {
    let world = World::new(peer_ways(&STRICT)).await;
    for at in 0..3 {
        let peer = StandIn::new(STRICT);
        world.anew().await;
        world.begins().await;
        world.finds(&peer).await;
        let job = world.takes().await.remove(0);
        let (world, peer) = (&world, &peer);
        let way = Way::new(peer, async |asked, _| {
            if asked == at {
                world.looks().await;
                world.works(peer).await;
            }
            None
        });
        drop(world.does(&way, &job).await);
        assert!(way.asked.load(Ordering::Relaxed) > at);
        let (is_open, all) = open(peer).await;
        assert_eq!((is_open.len(), all), (3, 3), "{at}");
        assert_eq!(world.waits().await, [], "{at}");
        let known = "SELECT count(DISTINCT account_id)::text FROM app_accounts";
        assert_eq!(world.value(known).await, "3", "{at}");
    }
}

/// Somebody leaves while their account is being made. The same job sees it, whichever request it was at.
#[tokio::test]
async fn whoever_leaves_in_the_middle_of_it_is_out() {
    let world = World::new(peer_ways(&STRICT)).await;
    for at in 0.. {
        let peer = StandIn::new(STRICT);
        world.anew().await;
        world.begins().await;
        for job in world.takes().await {
            world.does(&peer, &job).await.unwrap();
        }
        // The others are not what this is about.
        let others = format!(
            "DELETE FROM jobs WHERE done_at IS NULL AND membership_id IS DISTINCT FROM '{}'",
            world.robin().membership
        );
        world.run(&others).await;
        let world = &world;
        let way = Way::new(&peer, async |asked, _| {
            if asked == at {
                world.leaves(world.robin()).await;
                world.finds(&StandIn::new(STRICT)).await;
            }
            None
        });
        let job = world.takes().await.remove(0);
        world.does(&way, &job).await.unwrap();
        let is_over = way.asked.load(Ordering::Relaxed) <= at;
        if is_over {
            world.leaves(world.robin()).await;
        }
        world.works(&peer).await;
        let (is_open, _) = open(&peer).await;
        assert!(
            !is_open.contains(&"member-a@example.com".to_owned()),
            "{at}"
        );
        world.comes(world.robin()).await;
        if is_over {
            assert!(at > 1);
            return;
        }
    }
}

impl World {
    /// Only what looks for who differs.
    async fn finds(&self, peer: &StandIn) {
        for job in self.takes().await {
            if matches!(job.work, Work::FindAccounts { .. }) {
                self.does(peer, &job).await.unwrap();
            }
        }
    }
}

/// Refusal R40. With a token that no longer counts nothing more is asked, and nobody is said to be at fault.
#[tokio::test]
async fn an_app_that_refuses_the_token_is_asked_no_more() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    let refuses = Way::new(&peer, async |_, _| says(401));
    world.works(&refuses).await;
    assert_eq!(refuses.asked.load(Ordering::Relaxed), 1);
    assert_eq!(world.stopped().await, "token_refused");
    assert_eq!(world.waits().await, []);
    // Whoever leaves meanwhile is not forgotten.
    world.leaves(world.robin()).await;
    world.works(&refuses).await;
    assert_eq!(refuses.asked.load(Ordering::Relaxed), 1);
    world.connect(world.token()).await;
    // Nobody is known in there yet, so it takes another yes.
    world.works(&peer).await;
    assert_eq!(peer.writes(), 0);
    world.run("UPDATE provisioning SET agreed_at = now()").await;
    world.looks().await;
    world.begins().await;
    world.works(&peer).await;
    let (is_open, _) = open(&peer).await;
    assert_eq!(is_open, ["admin-a@example.com", "shared@example.com"]);
}

/// What is said of one person stops nobody else, and what is true of all stops the connection.
#[tokio::test]
async fn an_app_may_refuse_one_person() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    let refuses = Way::new(&peer, async |_, method| match method {
        Method::Post => says(403),
        _ => None,
    });
    world.works(&refuses).await;
    assert_eq!(world.stopped().await, "on");
    let waits = world.waits().await;
    assert_eq!(waits.len(), 3);
    let is_refused = |(_, one): &(String, Waits)| matches!(one, Waits::Refused(_));
    assert!(waits.iter().all(is_refused), "{waits:?}");
    // Nothing goes on by itself, also not in an hour.
    let asked = refuses.asked.load(Ordering::Relaxed);
    world.looks().await;
    world.works(&refuses).await;
    assert_eq!(refuses.asked.load(Ordering::Relaxed), asked);

    world.anew().await;
    world.begins().await;
    let refuses = Way::new(&peer, async |_, _| says(403));
    world.works(&refuses).await;
    assert_eq!(world.stopped().await, "not_allowed");
    assert_eq!(world.waits().await, []);
}

/// Refusal R40. Some apps have one address for all their customers. With the token of another one, nothing is
/// written, made or closed.
#[tokio::test]
async fn a_token_of_another_customer_of_the_app_touches_nothing() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    let another = StandIn::new(STRICT);
    // Somebody of theirs has the same id.
    let theirs =
        json!({"userName": "kim", "active": true, "emails": [{"value": "kim@example.org"}]});
    another.put_there(theirs).await;
    let known = "UPDATE app_accounts SET account_id = 'there-1' WHERE account_id = 'made-1'";
    world.run(known).await;
    world.connect(world.token()).await;
    assert_eq!(world.stopped().await, "new_token");
    world.leaves(world.robin()).await;
    world.works(&another).await;
    assert_eq!(another.writes(), 0);
    let agreed = "SELECT (agreed_at IS NULL)::text FROM provisioning";
    assert_eq!(world.value(agreed).await, "true");
    assert_eq!(world.stopped().await, "on");

    // The same app goes on, although one of those who are known is gone from it.
    world.run("UPDATE provisioning SET agreed_at = now()").await;
    peer.removes(&id_of(&peer, "admin-a@example.com").await);
    world.connect(world.token()).await;
    assert_eq!(world.stopped().await, "new_token");
    world.works(&peer).await;
    assert_eq!(world.value(agreed).await, "false");
    let (is_open, _) = open(&peer).await;
    assert!(!is_open.contains(&"member-a@example.com".to_owned()));
}

/// Refusal R40. Only an address says that an account in there is Robin's, and it can be somebody else's. It is not
/// touched and no second one is made, until a person has said whose it is.
#[tokio::test]
async fn what_waits_for_a_person_is_not_done() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    let there = json!({"userName": "robin", "displayName": "Another", "active": true,
        "emails": [{"value": "member-a@example.com"}]});
    let id = peer.put_there(there).await;
    let before = peer.all().await[0].clone();
    world.works(&peer).await;
    world.looks().await;
    world.works(&peer).await;
    let its = async || {
        let all = peer.all().await;
        all.into_iter()
            .find(|one| one["id"] == id.as_str())
            .unwrap()
    };
    assert_eq!(its().await, before);
    assert_eq!(peer.all().await.len(), 3);
    let waits = world.waits().await;
    let [(name, Waits::Step(step))] = waits.as_slice() else {
        panic!("{waits:?}")
    };
    assert_eq!(
        (name.as_str(), step.account().unwrap().id.as_str()),
        ("member", id.as_str())
    );

    let (own, app) = (world.fixture.a.organization, world.fixture.a.app);
    let with = world
        .store()
        .connection_of(own, app)
        .await
        .unwrap()
        .unwrap();
    let is = KnownAccount {
        member: world.robin().membership,
        id: Some(id.clone()),
        known_as: vec!["member-a@example.com".to_owned()],
        other_id: None,
        not_theirs: Vec::new(),
    };
    // Whoever says yes has our id written into it.
    let robin = world.robin().membership.to_string();
    peer.alter(&id, json!({ "externalId": robin })).await;
    let said = world.store().keep_account(own, app, &with, &is);
    said.await.unwrap();
    world.works(&peer).await;
    assert_eq!(world.waits().await, []);
    assert_ne!(its().await, before);
}

/// Refusal R40. An address of an office goes from Robin to Kim while the app is asked about Robin. Then nothing is
/// written into the account that has it before a person has looked.
#[tokio::test]
async fn an_address_that_goes_to_somebody_else_meanwhile_is_seen() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.finds(&peer).await;
    let robin = world.robin().membership;
    let office = "office@example.com";
    let there = json!({"userName": office, "active": true, "externalId": robin.to_string(),
        "emails": [{"value": office}]});
    peer.put_there(there).await;
    let told = format!(
        "UPDATE app_accounts SET known_as = ARRAY['{office}'] WHERE membership_id = '{robin}'"
    );
    world.run(&told).await;
    let jobs = world.takes().await;
    let job = jobs
        .iter()
        .find(|job| job.work == Work::SettleAccount { member: robin })
        .unwrap();
    let kims = format!(
        "SET session_replication_role = replica;
        UPDATE memberships SET address = '{office}' WHERE id = '{}'",
        world.fixture.a.admin.membership
    );
    let world = &world;
    let way = Way::new(&peer, async |asked, _| {
        if asked == 0 {
            world.run(&kims).await;
        }
        None
    });
    world.does(&way, job).await.unwrap();
    assert_eq!(peer.writes(), 0);
    let waits = world.waits().await;
    let [(_, Waits::Step(step))] = waits.as_slice() else {
        panic!("{waits:?}")
    };
    assert_eq!(step.strange().len(), 1);
}

/// The app has not answered for a day. Then it is said, and nobody is asked about until something changes.
#[tokio::test]
async fn after_a_day_it_is_given_up_and_said() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    let silent = Way::new(&peer, async |_, _| says(503));
    world.works(&silent).await;
    assert_eq!(world.waits().await, []);
    for _ in 0..3 {
        world
            .run("UPDATE jobs SET created_at = now() - interval '25 hours' WHERE done_at IS NULL")
            .await;
        world.later().await;
        world.works(&silent).await;
    }
    let waits = world.waits().await;
    assert_eq!(waits.len(), 3);
    let given_up = |(_, one): &(String, Waits)| matches!(one, Waits::GivenUp(_));
    assert!(waits.iter().all(given_up), "{waits:?}");
    assert_eq!(world.stopped().await, "on");
}

/// Everybody is read once for all who ask within a moment, and again for whoever has asked the app since.
#[tokio::test]
async fn one_reading_serves_many_and_none_that_is_older_than_the_answer() {
    let world = World::new(Ways::default()).await;
    let readings = Readings::default();
    let of = (world.fixture.a.organization, world.fixture.a.app);
    let began = Instant::now();
    let read = async |since| {
        let read = readings.everybody(world.store(), of, since).await;
        read.unwrap()
    };
    let first = read(began).await;
    assert!(Arc::ptr_eq(&first, &read(began).await));
    let second = read(Instant::now()).await;
    assert!(!Arc::ptr_eq(&first, &second));
    let since = Instant::now();
    let (one, other) = tokio::join!(read(since), read(since));
    assert!(Arc::ptr_eq(&one, &other));
}

/// Refusal R40. Robin was taken out, and closing is by deleting. While the app is asked where Robin's account is, that
/// changes. Then nothing is deleted any more, at whichever question it comes.
#[tokio::test]
async fn nobody_is_deleted_who_is_back_before_it_is_done() {
    for what in ["back", "only closed", "another token", "removed"] {
        for at in 0.. {
            let peer = StandIn::new(STRICT);
            let world = World::new(peer_ways(&STRICT)).await;
            let closing = async |by| {
                let change = ConnectionChange {
                    closing: Some(by),
                    ..ConnectionChange::default()
                };
                world.connect(change).await;
            };
            closing(Closing::Delete).await;
            world.works(&peer).await;
            let id = id_of(&peer, "member-a@example.com").await;
            world.leaves(world.robin()).await;
            world.finds(&peer).await;
            let is_changed = AtomicBool::new(false);
            let is_asked = AtomicBool::new(false);
            let way = Way::new(&peer, async |asked, method| {
                if method == Method::Delete {
                    is_asked.store(true, Ordering::Relaxed);
                }
                if asked == at && !is_asked.load(Ordering::Relaxed) {
                    is_changed.store(true, Ordering::Relaxed);
                    match what {
                        "back" => world.comes(world.robin()).await,
                        "only closed" => closing(Closing::Deactivate).await,
                        "another token" => world.connect(world.token()).await,
                        _ => {
                            let app = Ref::Id(world.fixture.a.app);
                            let gone = world.store().remove_provisioning(&world.by, &app, None);
                            gone.await.unwrap();
                        }
                    }
                }
                None
            });
            for job in world.takes().await {
                drop(world.does(&way, &job).await);
            }
            if !is_changed.load(Ordering::Relaxed) {
                // It comes after the deletion was asked for.
                assert!(at > 1, "{what}");
                break;
            }
            let is_there = peer.all().await.iter().any(|one| one["id"] == id.as_str());
            assert!(is_there, "{what} at {at}");
        }
    }
}

/// Refusal R40. Robin leaves while the app is asked whether they have an account. None is made.
#[tokio::test]
async fn nobody_gets_an_account_who_left_before_it_is_made() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.finds(&peer).await;
    let member = world.robin().membership;
    let jobs = world.takes().await;
    let mut jobs = jobs.iter();
    let job = jobs.find(|job| job.work == Work::SettleAccount { member });
    let world = &world;
    let way = Way::new(&peer, async |asked, _| {
        if asked == 0 {
            world.leaves(world.robin()).await;
        }
        None
    });
    world.does(&way, job.unwrap()).await.unwrap();
    assert_eq!(peer.writes(), 0);
    // The app has refused nothing.
    assert_eq!(world.waits().await, []);
}

/// Hands on whatever is to be made only when the test says so, and gives no answer to it.
struct Late<'a> {
    peer: &'a StandIn,
    kept: Mutex<Option<Request>>,
}

impl Sends for Late<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        if request.method == Method::Post {
            *self.kept.lock().await = Some(request);
            return Err(NotSent::NoAnswer);
        }
        self.peer.send(request).await
    }
}

/// Refusal R40. An app takes longer to make an account than we wait. Robin leaves, and only then it is there. It is
/// closed, or somebody is told of it, also at an app that keeps our id.
#[tokio::test]
async fn an_account_that_is_made_late_is_not_forgotten() {
    for quirks in [STRICT, LIKE_SLACK, KEEPS_NO_ID] {
        for comes in [true, false] {
            let peer = StandIn::new(quirks);
            let world = World::new(peer_ways(&quirks)).await;
            world.leaves(&world.fixture.a.shared).await;
            let only_robin = "DELETE FROM access WHERE membership_id IS NOT NULL";
            world.run(only_robin).await;
            let late = Late {
                peer: &peer,
                kept: Mutex::default(),
            };
            world.works(&late).await;
            let request = late.kept.lock().await.take().unwrap();
            world.leaves(world.robin()).await;
            world.later().await;
            world.works(&peer).await;
            // Nothing is there yet, which says nothing.
            let unsure = "SELECT count(*) FROM app_accounts WHERE unsure_since IS NOT NULL";
            assert_eq!(world.value(unsure).await, "1");
            if comes {
                peer.send(request).await.unwrap();
            }
            world.later().await;
            world.works(&peer).await;
            let (is_open, all) = open(&peer).await;
            assert_eq!(all, usize::from(comes));
            let is_told = !world.waits().await.is_empty();
            let keeps_none = quirks.external_ids == ExternalIds::NotKept;
            assert_eq!(
                (is_told, is_open.is_empty()),
                (comes && keeps_none, !comes || !keeps_none)
            );
            if comes {
                continue;
            }
            // It is looked for until ten minutes are over, and by a look that began after them.
            world
                .run("UPDATE app_accounts SET unsure_since = now() - interval '9 minutes'")
                .await;
            world.later().await;
            world.works(&peer).await;
            let waiting =
                "SELECT count(*) FROM jobs WHERE kind = 'close_account' AND done_at IS NULL";
            assert_eq!(world.value(waiting).await, "1");
            world
                .run("UPDATE app_accounts SET unsure_since = now() - interval '11 minutes'")
                .await;
            world.later().await;
            world.works(&peer).await;
            assert_eq!(world.value(unsure).await, "0");
            assert_eq!(world.value(waiting).await, "0");
        }
    }
}

/// The app has been silent for a day about Robin's new name. Then Robin leaves, or does so while it is tried for the
/// last time. Closing has a day of its own.
#[tokio::test]
async fn closing_is_tried_for_a_day_of_its_own() {
    for is_in_the_middle in [false, true] {
        let peer = StandIn::new(STRICT);
        let world = World::new(peer_ways(&STRICT)).await;
        world.works(&peer).await;
        let change = MemberChange {
            name: Some("Robin".to_owned()),
            ..MemberChange::default()
        };
        let robin = world.robin().membership;
        let changed = world.store().change_person(&world.by, robin, None, &change);
        changed.await.unwrap();
        let silent = Way::new(&peer, async |_, _| says(503));
        world.works(&silent).await;
        let old = "UPDATE jobs SET created_at = now() - interval '25 hours' WHERE kind = 'settle_account'";
        world.run(old).await;
        world.later().await;
        if is_in_the_middle {
            let world = &world;
            let leaves = Way::new(&peer, async |asked, _| {
                if asked == 0 {
                    world.leaves(world.robin()).await;
                    world.finds(&peer).await;
                }
                says(503)
            });
            world.works(&leaves).await;
        } else {
            world.leaves(world.robin()).await;
            world.finds(&peer).await;
            world.later().await;
            world.works(&silent).await;
        }
        assert_eq!(world.waits().await, [], "{is_in_the_middle}");
        // It answers again a moment later.
        world.later().await;
        world.works(&peer).await;
        let (is_open, _) = open(&peer).await;
        assert!(!is_open.contains(&"member-a@example.com".to_owned()));
    }
}

/// Whoever is to be out goes first, also when their job is the later one in the same hand.
#[tokio::test]
async fn making_waits_for_closing_in_the_same_app() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.leaves(&world.fixture.a.shared).await;
    world.works(&peer).await;
    world.comes(&world.fixture.a.shared).await;
    world.leaves(world.robin()).await;
    world.finds(&peer).await;
    let jobs = world.takes().await;
    let closes = |job: &&Job| matches!(job.work, Work::CloseAccount { .. });
    let closing = jobs.iter().find(closes).unwrap();
    let making = jobs.iter().find(|job| !closes(job)).unwrap();
    let writes = std::sync::Mutex::new(Vec::new());
    let way = Way::new(&peer, async |_, method| {
        if method != Method::Get {
            writes.lock().unwrap().push(method);
        }
        None
    });
    let later = async {
        sleep(Duration::from_millis(200)).await;
        assert_eq!(*writes.lock().unwrap(), []);
        world.does(&way, closing).await.unwrap();
    };
    let (made, ()) = tokio::join!(world.does(&way, making), later);
    made.unwrap();
    assert_eq!(*writes.lock().unwrap(), [Method::Patch, Method::Post]);
}

/// An app can give the id of a deleted account out again. So it is known as nobody's once it is gone.
#[tokio::test]
async fn a_deleted_account_is_known_as_nobodys() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    let delete = ConnectionChange {
        closing: Some(Closing::Delete),
        ..ConnectionChange::default()
    };
    world.connect(delete).await;
    world.works(&peer).await;
    let known = "SELECT count(*) FROM app_accounts k JOIN memberships m ON m.id = k.membership_id
        WHERE m.name = 'member' AND k.account_id IS NOT NULL";
    assert_eq!(world.value(known).await, "1");
    world.leaves(world.robin()).await;
    world.works(&peer).await;
    assert_eq!(peer.all().await.len(), 2);
    assert_eq!(world.value(known).await, "0");
}

/// Refusal R40. While Robin's account is about to be deleted, somebody says that it is Kim's. Nothing in it says whose
/// it is.
#[tokio::test]
async fn an_account_that_is_somebody_elses_meanwhile_is_not_deleted() {
    for at in 0..2 {
        let peer = StandIn::new(KEEPS_NO_ID);
        let world = World::new(peer_ways(&KEEPS_NO_ID)).await;
        let delete = ConnectionChange {
            closing: Some(Closing::Delete),
            ..ConnectionChange::default()
        };
        world.connect(delete).await;
        world.works(&peer).await;
        let id = id_of(&peer, "member-a@example.com").await;
        world.leaves(world.robin()).await;
        world.finds(&peer).await;
        let a = &world.fixture.a;
        let kims = KnownAccount {
            member: a.admin.membership,
            id: Some(id.clone()),
            known_as: vec!["member-a@example.com".to_owned()],
            other_id: None,
            not_theirs: Vec::new(),
        };
        let world = &world;
        let way = Way::new(&peer, async |asked, _| {
            if asked == at {
                let with = world.store().connection_of(a.organization, a.app).await;
                let with = with.unwrap().unwrap();
                let kept = world
                    .store()
                    .keep_account(a.organization, a.app, &with, &kims);
                kept.await.unwrap();
            }
            None
        });
        for job in world.takes().await {
            drop(world.does(&way, &job).await);
        }
        assert!(way.asked.load(Ordering::Relaxed) > at);
        let all = peer.all().await;
        assert!(all.iter().any(|one| one["id"] == id.as_str()), "{at}");
    }
}

/// Refusal R40. An app gets to a request long after nobody waits for it any more. Meanwhile the next try has made an
/// account, and that is closed since Robin left. Then the first request is done as well. That one is closed too, or
/// somebody is told of it, and of it alone.
#[tokio::test]
async fn an_account_that_is_made_late_beside_another_is_not_forgotten() {
    let frees = |quirks| Quirks {
        closed_holds: false,
        ..quirks
    };
    for (quirks, closing) in [
        (STRICT, Closing::Delete),
        (STRICT, Closing::Deactivate),
        (frees(STRICT), Closing::Deactivate),
        (KEEPS_NO_ID, Closing::Delete),
        (KEEPS_NO_ID, Closing::Deactivate),
        (frees(KEEPS_NO_ID), Closing::Deactivate),
    ] {
        for comes in [true, false] {
            let what = format!("{:?} {closing:?} {comes}", quirks.external_ids);
            let peer = StandIn::new(quirks);
            let world = World::new(peer_ways(&quirks)).await;
            let change = ConnectionChange {
                closing: Some(closing),
                ..ConnectionChange::default()
            };
            world.connect(change).await;
            world.leaves(&world.fixture.a.shared).await;
            let only_robin = "DELETE FROM access WHERE membership_id IS NOT NULL";
            world.run(only_robin).await;
            let late = Late {
                peer: &peer,
                kept: Mutex::default(),
            };
            world.works(&late).await;
            let request = late.kept.lock().await.take().unwrap();
            world.later().await;
            world.works(&peer).await;
            assert_eq!(open(&peer).await.0, ["member-a@example.com"]);
            let first = id_of(&peer, "member-a@example.com").await;
            world.leaves(world.robin()).await;
            world.works(&peer).await;
            assert_eq!(open(&peer).await.0, [""; 0]);
            if comes {
                peer.send(request).await.unwrap();
            }
            for _ in 0..3 {
                world.later().await;
                world.works(&peer).await;
            }
            // Where a closed one holds the address, the app has refused it.
            let second = peer.all().await;
            let second = second.iter().find(|one| one["id"] != first.as_str());
            let waits = world.waits().await;
            if let Some(second) = second
                && quirks.external_ids == ExternalIds::NotKept
            {
                let [(_, Waits::MayBeThere(Some(told)))] = waits.as_slice() else {
                    panic!("{what}: {waits:?}")
                };
                assert_eq!(told.id.as_str(), second["id"], "{what}");
                continue;
            }
            assert_eq!(waits, [], "{what}");
            assert_eq!(open(&peer).await.0, [""; 0], "{what}");
            // After ten minutes nothing is looked for any more.
            let waiting =
                "SELECT count(*) FROM jobs WHERE kind = 'close_account' AND done_at IS NULL";
            assert_eq!(world.value(waiting).await, "1", "{what}");
            let past = "UPDATE app_accounts SET unsure_since = now() - interval '11 minutes'";
            world.run(past).await;
            world.later().await;
            world.works(&peer).await;
            assert_eq!(world.value(waiting).await, "0", "{what}");
            let unsure = "SELECT count(*) FROM app_accounts WHERE unsure_since IS NOT NULL";
            assert_eq!(world.value(unsure).await, "0", "{what}");
            assert_eq!(world.waits().await, [], "{what}");
        }
    }
}
