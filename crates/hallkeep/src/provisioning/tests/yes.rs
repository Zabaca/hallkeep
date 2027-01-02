//! What is read of an app before anything is done there, and what comes of a yes to it.

use hallkeep_core::PreviewId;
use hallkeep_core::provisioning::{Closing as Closes, Previews, ProvisioningFailure};
use hallkeep_core::provisioning::{Kind, Look, Part, ShownLine};

use super::app::LIKE_GITHUB;
use super::*;

/// An app that takes one address twice.
pub const TWICE: Quirks = Quirks {
    holds_addresses: false,
    ..LIKE_SLACK
};

pub fn there(address: &str) -> Value {
    json!({ "userName": address, "displayName": "Another", "active": true,
        "emails": [{ "value": address }] })
}

impl World {
    /// The same before anybody has said yes.
    pub async fn before(quirks: &Quirks) -> Self {
        let world = Self::new(peer_ways(quirks)).await;
        world
            .run("UPDATE provisioning SET agreed_at = NULL; DELETE FROM jobs")
            .await;
        world
    }

    pub fn app(&self) -> Ref<AppId> {
        Ref::Id(self.fixture.a.app)
    }

    async fn look(&self) -> Look {
        self.store().last_look(&self.by, &self.app()).await.unwrap()
    }

    /// Has the list read, and gives which preview came of it.
    pub async fn reads(&self, sends: &impl Sends) -> PreviewId {
        let asked = self.store().ask_for_preview(&self.by, &self.app()).await;
        asked.unwrap();
        self.does_kind(sends, "read_accounts").await;
        let look = self.look().await;
        let Some(last) = look.last else {
            panic!("{:?}, {}", look.under_way, self.stopped().await)
        };
        last.id
    }

    /// Only the work of one kind that can be done now.
    pub async fn does_kind(&self, sends: &impl Sends, kind: &str) {
        self.run(&format!(
            "UPDATE jobs SET next_at = next_at + interval '10 years'
            WHERE kind <> '{kind}' AND done_at IS NULL"
        ))
        .await;
        for job in self.takes().await {
            drop(self.does(sends, &job).await);
        }
        self.run(
            "UPDATE jobs SET next_at = next_at - interval '10 years'
            WHERE done_at IS NULL AND next_at > now() + interval '5 years'",
        )
        .await;
    }

    pub async fn says_yes(&self, id: PreviewId, part: Part) -> hallkeep_store::Result<()> {
        let app = self.app();
        let agreed = self
            .store()
            .agree_to_preview(&self.by, &app, id, part, now());
        agreed.await
    }

    pub async fn agrees(&self, id: PreviewId, part: Part) {
        self.says_yes(id, part).await.unwrap();
    }

    pub async fn lines(&self, id: PreviewId) -> Vec<ShownLine> {
        let app = self.app();
        let lines = self
            .store()
            .preview_lines(&self.by, &app, id, None, 0, 1000);
        lines.await.unwrap()
    }

    /// Whom each line is about, by name, and what it says.
    pub async fn says(&self, id: PreviewId) -> Vec<(String, Kind)> {
        let lines = self.lines(id).await;
        let name = |line: &ShownLine| line.member.as_ref().map(|one| one.name.clone());
        let mut lines: Vec<_> = lines
            .iter()
            .map(|line| (name(line).unwrap_or_default(), line.kind))
            .collect();
        lines.sort();
        lines
    }

    pub async fn waits_with(&self, name: &str) -> Option<Waits> {
        let waits = self.waits().await;
        let own = waits.into_iter().find(|(who, _)| who == name);
        own.map(|(_, waits)| waits)
    }
}

pub async fn one(peer: &StandIn, id: &str) -> Value {
    let all = peer.all().await;
    all.into_iter().find(|one| one["id"] == id).unwrap()
}

/// Refusal R40. Before a yes nothing is sent but questions. After it whoever was shown with an account that is theirs
/// has it, the others get one, whoever has to be looked at waits, and what is nobody's here is as it was.
#[tokio::test]
async fn nothing_is_done_before_a_yes_and_then_what_was_shown() {
    for quirks in [STRICT, LIKE_SLACK, KEEPS_NO_ID] {
        let peer = StandIn::new(quirks);
        let world = World::before(&quirks).await;
        // Whoever works here and cannot open the app.
        let shared = &world.fixture.a.shared;
        world.leaves(shared).await;
        let robins = peer.put_there(there("member-a@example.com")).await;
        let mut two = there("admin-a@example.com");
        two["emails"] =
            json!([{ "value": "admin-a@example.com" }, { "value": "office@example.com" }]);
        let admins = peer.put_there(two).await;
        let shareds = peer.put_there(there("shared@example.com")).await;
        let nobodys = peer.put_there(there("kim@example.org")).await;
        let before = peer.all().await;

        let id = world.reads(&peer).await;
        world.looks().await;
        world.works(&peer).await;
        assert_eq!(peer.writes(), 0);
        assert_eq!(peer.all().await, before);
        let shown = [
            ("", Kind::OfOthers),
            ("", Kind::OfNobody),
            ("admin", Kind::Asks),
            ("member", Kind::Match),
        ];
        let shown = shown.map(|(name, kind)| (name.to_owned(), kind));
        assert_eq!(world.says(id).await, shown);
        // Whoever waits for somebody is on top, and those of nobody are last.
        let lines = world.lines(id).await;
        assert_eq!(lines[0].kind, Kind::Asks);
        assert!(lines[3].step.as_ref().unwrap().contains("kim@example.org"));

        // It opens the app to them again, so the yes is to another one.
        world.comes(shared).await;
        let agreed = world.says_yes(id, Part::Usual);
        let old = ProvisioningFailure::PreviewOld;
        assert_eq!(agreed.await, Err(old.into()));
        let id = world.reads(&peer).await;
        world.agrees(id, Part::Usual).await;
        assert_eq!(peer.writes(), 0, "a yes does nothing in the app by itself");
        world.works(&peer).await;
        for (id, whose) in [(&nobodys, "kim"), (&admins, "admin")] {
            let was = before.iter().find(|one| one["id"] == id.as_str()).unwrap();
            assert_eq!(&one(&peer, id).await, was, "{whose}");
        }
        assert_eq!(peer.all().await.len(), 4);
        for id in [&robins, &shareds] {
            assert_ne!(one(&peer, id).await["displayName"], "Another");
        }
        let Some(Waits::Step(step)) = world.waits_with("admin").await else {
            panic!("{:?}", world.waits().await)
        };
        assert_eq!(step.strange().len(), 1);
        assert_eq!(world.waits().await.len(), 1);

        // It is theirs from now on, also when they leave.
        world.leaves(world.robin()).await;
        world.works(&peer).await;
        assert_eq!(one(&peer, &robins).await["active"], json!(false));
        assert_eq!(world.waits().await.len(), 1);
    }
}

/// Refusal R40. The account was given to somebody else, or got another address, or the address is somebody else's here,
/// between the yes and the doing. Then it is not touched, and a person is asked again.
#[tokio::test]
async fn an_account_that_is_not_as_it_was_agreed_is_not_touched() {
    let kims = |world: &World| {
        format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET address = 'member-a@example.com' WHERE id = '{}'",
            world.fixture.a.admin.membership
        )
    };
    for quirks in [STRICT, LIKE_SLACK, KEEPS_NO_ID] {
        for case in ["another name", "another address", "somebody else's", "late"] {
            let peer = StandIn::new(quirks);
            let world = World::before(&quirks).await;
            let id = peer.put_there(there("member-a@example.com")).await;
            let preview = world.reads(&peer).await;
            world.agrees(preview, Part::Usual).await;
            match case {
                "another name" => peer.alter(&id, json!({ "userName": "kim" })).await,
                "another address" => {
                    let two = json!([{ "value": "member-a@example.com" }, { "value": "kim@example.org" }]);
                    peer.alter(&id, json!({ "emails": two })).await;
                }
                "somebody else's" => world.run(&kims(&world)).await,
                _ => {
                    let day = "UPDATE app_accounts SET waits = jsonb_set(waits, '{agreed,until}',
                        to_jsonb(floor(extract(epoch FROM now()))::bigint - 5)) WHERE waits ? 'agreed'";
                    world.run(day).await;
                }
            }
            let before = one(&peer, &id).await;
            world.works(&peer).await;
            assert_eq!(one(&peer, &id).await, before, "{case}");
            let waits = world.waits_with("member").await;
            assert!(matches!(waits, Some(Waits::Step(_))), "{case}: {waits:?}");
        }
    }
}

/// Refusal R40. The program or the app stops at any request after a yes. Another copy ends it by the same yes, with no
/// second account and no second question.
#[tokio::test]
async fn a_yes_that_was_stopped_at_any_request_is_carried_out_by_another_copy() {
    tokio::join!(
        carried_out_after_any_stop(STRICT),
        carried_out_after_any_stop(LIKE_SLACK),
        carried_out_after_any_stop(KEEPS_NO_ID)
    );
}

async fn carried_out_after_any_stop(quirks: Quirks) {
    let world = World::before(&quirks).await;
    world
        .run(
            "DELETE FROM access WHERE membership_id IS NOT NULL;
            SET session_replication_role = replica;
            UPDATE memberships SET address_said = false WHERE name <> 'member'",
        )
        .await;
    let mut after = 0;
    loop {
        let mut is_over = false;
        for how in [How::Dies, How::NotThere, How::Lost] {
            let peer = StandIn::new(quirks);
            let anew = "DELETE FROM jobs; DELETE FROM silent_lines; DELETE FROM app_accounts;
                UPDATE provisioning SET agreed_at = NULL, stopped = NULL";
            world.run(anew).await;
            let id = peer.put_there(there("member-a@example.com")).await;
            let preview = world.reads(&peer).await;
            world.agrees(preview, Part::Usual).await;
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
            is_over = way.asked.load(Ordering::Relaxed) <= after;
            world.later().await;
            world.works(&peer).await;
            assert_eq!(world.waits().await, [], "{after}");
            assert_eq!(peer.all().await.len(), 1, "{after}");
            assert_ne!(one(&peer, &id).await["displayName"], "Another", "{after}");
            let has = "SELECT account_id || ' ' || cardinality(known_as) FROM app_accounts
                WHERE account_id IS NOT NULL";
            assert!(world.value(has).await.starts_with(&id), "{after}");
        }
        if is_over {
            assert!(after > 2, "{after}");
            return;
        }
        after += 1;
    }
}

/// An app where closing is deleting, and that is set up again. Robin had an account there and has left.
async fn robin_would_be_deleted(peer: &StandIn) -> World {
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(peer).await;
    let delete = ConnectionChange {
        closing: Some(Closes::Delete),
        ..ConnectionChange::default()
    };
    world.connect(delete).await;
    world.run("UPDATE provisioning SET agreed_at = NULL").await;
    world.leaves(world.robin()).await;
    world.works(peer).await;
    world
}

impl World {
    /// The app does not answer for a day. Then it is back, and is looked at once more.
    async fn a_day_goes_by(&self, peer: &StandIn) {
        let looks = "UPDATE app_accounts SET wanted = wanted + 1";
        self.run(looks).await;
        self.begins().await;
        let silent = Way::new(peer, async |_, _| says(503));
        self.does_kind(&silent, "find_accounts").await;
        for _ in 0..3 {
            // Only the closing, for which the others wait a minute each.
            self.does_kind(&silent, "close_account").await;
            let old =
                "UPDATE jobs SET created_at = now() - interval '25 hours' WHERE done_at IS NULL";
            self.run(old).await;
            self.later().await;
        }
        self.run(
            "UPDATE app_accounts SET waits = jsonb_set(waits, '{agreed,until}', '1')
            WHERE waits ? 'agreed'",
        )
        .await;
        self.run(looks).await;
        self.begins().await;
        self.works(peer).await;
    }
}

async fn is_there(peer: &StandIn, one: &str) -> bool {
    peer.all().await.iter().map(address).any(|own| own == one)
}

/// Whether a person is asked about deleting an account, with or without why it was not done before.
fn is_asked_to_delete(waits: Option<&Waits>) -> bool {
    let deletes = |step: &Step| matches!(step, Step::Close { how, .. } if *how == Closing::Delete);
    waits.is_some_and(|waits| {
        !matches!(waits, Waits::Agreed { .. })
            && waits.is_for_a_person()
            && waits.step().is_some_and(deletes)
    })
}

/// Refusal R40. A yes to deleting counts for a day as every other does. The app was away for that long, so a person is
/// asked again.
#[tokio::test]
async fn a_yes_to_deleting_is_over_after_a_day() {
    let peer = StandIn::new(STRICT);
    let world = robin_would_be_deleted(&peer).await;
    for _ in 0..2 {
        let preview = world.reads(&peer).await;
        world.agrees(preview, Part::Usual).await;
        world.agrees(preview, Part::Deletions).await;
        world.a_day_goes_by(&peer).await;
        assert!(is_there(&peer, "member-a@example.com").await);
        let waits = world.waits_with("member").await;
        assert!(is_asked_to_delete(waits.as_ref()), "{waits:?}");
    }
}

/// Refusal R40. The app refuses to say or to do anything about Robin, before a yes to deleting or after it. When it does
/// no more, nothing is deleted that nobody has said yes to since.
#[tokio::test]
async fn a_refusal_makes_no_yes_of_a_question() {
    for is_agreed in [false, true] {
        let peer = StandIn::new(STRICT);
        let world = robin_would_be_deleted(&peer).await;
        let preview = world.reads(&peer).await;
        world.agrees(preview, Part::Usual).await;
        if is_agreed {
            world.agrees(preview, Part::Deletions).await;
        }
        // About Robin alone, so that the app is asked on.
        let refuses = Way::new(&peer, async |at, method| match method {
            Method::Get if at > 0 || is_agreed => None,
            Method::Get => says(403),
            _ => says(400),
        });
        world.does_kind(&peer, "find_accounts").await;
        world.does_kind(&refuses, "close_account").await;
        assert!(refuses.asked.load(Ordering::Relaxed) > 0);
        assert_eq!(world.stopped().await, "on");
        world
            .run("UPDATE app_accounts SET wanted = wanted + 1")
            .await;
        world.begins().await;
        world.works(&peer).await;
        assert!(is_there(&peer, "member-a@example.com").await, "{is_agreed}");
        let waits = world.waits_with("member").await;
        assert!(is_asked_to_delete(waits.as_ref()), "{is_agreed}: {waits:?}");
    }
}

/// Refusal R40. Where closing is deleting, the first yes deletes nobody's account, and neither does the time that goes
/// by nor an app that is silent. A yes to that by itself does.
#[tokio::test]
async fn an_account_is_deleted_by_a_yes_to_that_alone() {
    let peer = StandIn::new(STRICT);
    let world = robin_would_be_deleted(&peer).await;
    let preview = world.reads(&peer).await;
    let shown = world.says(preview).await;
    assert!(
        shown.contains(&("member".to_owned(), Kind::Delete)),
        "{shown:?}"
    );
    world.agrees(preview, Part::Usual).await;
    world.works(&peer).await;
    let robins = "member-a@example.com";
    assert!(is_there(&peer, robins).await);
    world.a_day_goes_by(&peer).await;
    assert!(is_there(&peer, robins).await);
    let waits = world.waits_with("member").await;
    let Some(Waits::Step(Step::Close { .. })) = waits else {
        panic!("{waits:?}")
    };

    world.agrees(preview, Part::Deletions).await;
    world.works(&peer).await;
    assert!(!is_there(&peer, robins).await);
    assert_eq!(world.waits().await, []);
    // Whoever leaves later is deleted as the connection says.
    end_membership(world.store(), &world.by, world.fixture.a.shared.membership)
        .await
        .unwrap();
    world.works(&peer).await;
    assert_eq!(peer.all().await.len(), 1);
}

/// Whoever has not shown that their address is theirs is not told of, and neither is it said that they have no account.
#[tokio::test]
async fn whoever_may_not_be_told_of_is_shown_apart() {
    let peer = StandIn::new(STRICT);
    let world = World::before(&STRICT).await;
    let unsaid = "SET session_replication_role = replica;
        UPDATE memberships SET address_said = false WHERE name = 'member'";
    world.run(unsaid).await;
    peer.put_there(there("member-a@example.com")).await;
    let id = world.reads(&peer).await;
    let says = world.says(id).await;
    assert_eq!(says[0], (String::new(), Kind::OfOthers));
    assert!(
        says.contains(&("member".to_owned(), Kind::NotTold)),
        "{says:?}"
    );
    let lines = world.lines(id).await;
    let own = lines.iter().find(|line| line.kind == Kind::NotTold);
    assert_eq!(own.unwrap().step, None);
    world.agrees(id, Part::Usual).await;
    world.works(&peer).await;
    assert_eq!(peer.all().await.len(), 3);
    assert_eq!(world.waits().await, []);
}

/// Somebody who had an account and whose address is not shown any more keeps it as it was, and their line has it. It is
/// not said to be somebody else's, and nobody else's stands there.
#[tokio::test]
async fn an_account_of_whoever_may_not_be_told_of_any_more_stands_in_their_line() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    world
        .run(&format!(
            "UPDATE person_emails SET verified_at = NULL WHERE person_id = '{}'",
            world.robin().person.as_uuid()
        ))
        .await;
    peer.put_there(there("nobody@example.com")).await;
    let before = peer.all().await;
    let preview = world.reads(&peer).await;
    let says = world.says(preview).await;
    let of: Vec<_> = says
        .iter()
        .map(|(name, kind)| (name.as_str(), *kind))
        .collect();
    assert!(of.contains(&("member", Kind::NotTold)), "{of:?}");
    assert!(of.contains(&("", Kind::OfNobody)), "{of:?}");
    assert!(of.iter().all(|(_, kind)| *kind != Kind::OfOthers), "{of:?}");
    assert_eq!(of.len(), 4, "{of:?}");
    let lines = world.lines(preview).await;
    let own = lines
        .iter()
        .find(|line| line.kind == Kind::NotTold)
        .unwrap();
    let step: Value = serde_json::from_str(own.step.as_deref().unwrap()).unwrap();
    let theirs = before
        .iter()
        .find(|one| address(one) == "member-a@example.com");
    assert_eq!(step["account"]["id"], theirs.unwrap()["id"]);
    assert_eq!(own.others, []);
    world.hours(&peer).await;
    assert_eq!(peer.all().await, before);
}

/// A list that cannot be read says why. One that asks to wait goes on where it stopped, and an app that is looked after
/// goes on when only its list is at fault.
#[tokio::test]
async fn a_list_that_cannot_be_read_says_why() {
    let peer = StandIn::new(STRICT);
    let endless = |at: usize| {
        let page = json!({ "schemas": [], "totalResults": 90_000, "startIndex": 1,
            "Resources": [{ "id": format!("one-{}", at % 2), "userName": "kim" }] });
        Some(Answer {
            status: 200,
            retry_after: None,
            body: page.to_string().into_bytes(),
        })
    };
    let world = World::before(&STRICT).await;
    for (status, why) in [
        (401, "token_refused"),
        (403, "not_allowed"),
        (200, "too_slow"),
    ] {
        let asked = world.store().ask_for_preview(&world.by, &world.app()).await;
        asked.unwrap();
        let refuses = Way::new(&peer, async |at, _| match status {
            200 => endless(at),
            _ => says(status),
        });
        world.does_kind(&refuses, "read_accounts").await;
        assert_eq!(world.stopped().await, why);
        assert_eq!(world.look().await, Look::default());
        world.run("UPDATE provisioning SET stopped = NULL").await;
    }

    let waits = Way::new(&peer, async |at, _| {
        (at == 0).then(|| Answer {
            status: 429,
            retry_after: Some("1".to_owned()),
            body: Vec::new(),
        })
    });
    let id = world.reads(&waits).await;
    world.agrees(id, Part::Usual).await;
    world.works(&peer).await;

    let asked = world.store().ask_for_preview(&world.by, &world.app()).await;
    asked.unwrap();
    let never_ends = Way::new(&peer, async |at, _| endless(at));
    world.does_kind(&never_ends, "read_accounts").await;
    assert_eq!(world.stopped().await, "on");
    assert!(world.look().await.under_way.unwrap().trouble.is_some());
}

/// Where an app cannot be asked for one id or address, those who get their first account share one list. Nobody gets a
/// second one by it. An account that somebody makes by hand meanwhile is named once all have theirs.
#[tokio::test]
async fn those_who_get_their_first_account_share_a_list() {
    let peer = StandIn::new(TWICE);
    let ways = Ways {
        finds_by_address: FindsByAddress::Never,
        ..peer_ways(&TWICE)
    };
    let world = World::new(ways).await;
    world.finds(&peer).await;
    peer.asked();
    let readings = Readings::default();
    let accounts = world.accounts(&peer, &readings);
    let mut jobs = world.takes().await;
    jobs.retain(|job| matches!(job.work, Work::SettleAccount { .. }));
    assert_eq!(jobs.len(), 3);
    for (at, job) in jobs.iter().enumerate() {
        let Work::SettleAccount { member } = job.work else {
            panic!("{:?}", job.work)
        };
        accounts.settle(job, member, false).await.unwrap();
        if at == 0 {
            // By hand, for somebody whose turn comes only now.
            let theirs = format!(
                "SELECT address FROM memberships WHERE id = '{}'",
                match jobs[1].work {
                    Work::SettleAccount { member } => member,
                    _ => panic!("{:?}", jobs[1].work),
                }
            );
            let address = world.value(&theirs).await;
            peer.put_there(there(&address)).await;
        }
    }
    let lists = |asked: Vec<String>| {
        let lists = asked.iter().filter(|one| one.contains("startIndex=1&"));
        lists.count()
    };
    // The one before, and one after each was made, which says what came of it.
    assert_eq!(lists(peer.asked()), 1);
    assert_eq!(peer.all().await.len(), 4);
    assert_eq!(world.waits().await, []);

    // It waits for whoever has not had their turn.
    for job in &jobs {
        world.store().job_done(job, now()).await.unwrap();
    }
    world
        .run("UPDATE app_accounts SET wanted = wanted + 1")
        .await;
    world.begins().await;
    world.does_kind(&peer, "find_accounts").await;
    let due = "UPDATE jobs SET next_at = now() WHERE kind = 'read_accounts'";
    world.run(due).await;
    world.does_kind(&peer, "read_accounts").await;
    assert_eq!(world.look().await, Look::default());
    world.does_kind(&peer, "settle_account").await;
    world.run(due).await;
    world.does_kind(&peer, "read_accounts").await;
    let last = world.look().await.last.unwrap();
    assert_eq!(last.asked_by, None);
    assert_eq!(last.counts[&Kind::Asks], 1);
    assert_eq!(last.counts[&Kind::Fits], 2);
}

/// Whoever was tried before may have been made an account, which the list from before does not have.
#[tokio::test]
async fn whoever_was_tried_before_gets_a_list_of_their_own() {
    let peer = StandIn::new(TWICE);
    let ways = Ways {
        finds_by_address: FindsByAddress::Never,
        ..peer_ways(&TWICE)
    };
    let world = World::new(ways).await;
    world.finds(&peer).await;
    let readings = Readings::default();
    // The account is made, and nobody hears of it.
    let dies = Breaks {
        peer: &peer,
        how: How::Lost,
        after: 2,
        asked: AtomicUsize::new(0),
        died: Notify::new(),
    };
    let jobs = world.takes().await;
    let is_robins = |job: &&Job| {
        let member = world.robin().membership;
        job.work == Work::SettleAccount { member }
    };
    let job = jobs.iter().find(is_robins).unwrap();
    let member = world.robin().membership;
    let lost = world.accounts(&dies, &readings);
    assert!(lost.settle(job, member, false).await.is_err());
    let made = peer.all().await.len();
    let mut again = job.clone();
    for attempts in [1, 2] {
        again.attempts = attempts;
        let accounts = world.accounts(&peer, &readings);
        accounts.settle(&again, member, false).await.unwrap();
        assert_eq!(peer.all().await.len(), made.max(1), "{attempts}");
    }
}

/// GitHub finds nobody by an address. Its list is read once for all who are there already as well.
#[tokio::test]
async fn everybody_who_is_there_already_is_matched_from_one_list() {
    let peer = StandIn::new(LIKE_GITHUB);
    let ways = Ways {
        finds_by_address: FindsByAddress::Never,
        ..peer_ways(&LIKE_GITHUB)
    };
    let world = World::new(ways).await;
    world
        .run("UPDATE provisioning SET agreed_at = NULL; DELETE FROM jobs")
        .await;
    let named = "UPDATE memberships SET given_name = 'Robin', family_name = 'Vega'";
    world.run(named).await;
    for who in ["member-a@example.com", "shared@example.com"] {
        peer.put_there(
            json!({ "userName": who, "displayName": "Another", "active": true,
            "externalId": "", "name": { "givenName": "A", "familyName": "B" },
            "emails": [{ "value": who, "type": "work", "primary": true }] }),
        )
        .await;
    }
    let id = world.reads(&peer).await;
    world.agrees(id, Part::Usual).await;
    world.works(&peer).await;
    assert_eq!(world.waits().await, []);
    assert_eq!(peer.all().await.len(), 3);
}

/// How many people a large organization has here. Whatever is written for each is written in several portions.
const MANY: usize = 2_500;

/// Each statement has seconds, however many people there are. Half of them have an account in the app already.
#[tokio::test]
async fn a_yes_for_thousands_is_one_yes() {
    let quirks = Quirks {
        page: 100,
        ..STRICT
    };
    let peer = StandIn::new(quirks);
    let world = World::before(&quirks).await;
    let (org, group) = (world.fixture.a.organization, world.fixture.a.group);
    let fill = format!(
        "CREATE TABLE public.many AS SELECT n, gen_random_uuid() AS person, gen_random_uuid() AS member
            FROM generate_series(1, {MANY}) n;
        INSERT INTO people (id, name) SELECT person, 'Many' FROM public.many;
        INSERT INTO memberships (id, organization_id, person_id, name, address_said, address)
            SELECT member, '{org}', person, 'Many ' || n, true, 'many-' || n || '@example.com' FROM public.many;
        INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), person, 'many-' || n || '@example.com', now() FROM public.many;
        INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT '{org}', '{group}', member FROM public.many;
        ANALYZE"
    );
    world.run(&fill).await;
    for n in 1..=MANY / 2 {
        peer.put_there(there(&format!("many-{n}@example.com")))
            .await;
        peer.put_there(there(&format!("nobody-{n}@example.org")))
            .await;
    }

    let id = world.reads(&peer).await;
    let last = world.look().await.last.unwrap();
    let counted = [Kind::Match, Kind::OfNobody].map(|kind| last.counts[&kind]);
    assert_eq!(counted.map(|many| many as usize), [MANY / 2; 2]);
    world.agrees(id, Part::Usual).await;
    let written = "SELECT count(*) FROM app_accounts WHERE waits ? 'agreed'";
    let written: usize = world.value(written).await.parse().unwrap();
    assert!(written >= MANY, "{written}");

    world.does_kind(&peer, "find_accounts").await;
    let jobs = "SELECT count(*) FROM jobs WHERE kind = 'settle_account'";
    let jobs: usize = world.value(jobs).await.parse().unwrap();
    assert!(jobs >= MANY, "{jobs}");
}

/// Refusal R40. The address goes to Kim while the app is asked about Robin, to whom a yes gave the account that has it.
/// The yes named nobody else.
#[tokio::test]
async fn a_yes_is_none_when_the_address_is_somebody_elses_meanwhile() {
    let peer = StandIn::new(STRICT);
    let world = World::before(&STRICT).await;
    let robins = "member-a@example.com";
    peer.put_there(there(robins)).await;
    let id = world.reads(&peer).await;
    world.agrees(id, Part::Usual).await;
    world.does_kind(&peer, "find_accounts").await;
    let jobs = world.takes().await;
    let member = world.robin().membership;
    let mut jobs = jobs.iter();
    let job = jobs.find(|job| job.work == Work::SettleAccount { member });
    let kims = format!(
        "SET session_replication_role = replica;
        UPDATE memberships SET address = '{robins}' WHERE id = '{}'",
        world.fixture.a.admin.membership
    );
    let world = &world;
    let way = Way::new(&peer, async |asked, _| {
        if asked == 0 {
            world.run(&kims).await;
        }
        None
    });
    world.does(&way, job.unwrap()).await.unwrap();
    assert_eq!(peer.writes(), 0);
    let waits = world.waits_with("member").await;
    assert!(matches!(waits, Some(Waits::Step(_))), "{waits:?}");
}

/// The list is from before, and somebody was made an account by hand since. The first try can miss that, as it does for
/// whoever is made one in the same second. Whoever is tried again is looked for in a list of now.
#[tokio::test]
async fn a_second_try_does_not_go_by_a_list_from_before() {
    let peer = StandIn::new(TWICE);
    let ways = Ways {
        finds_by_address: FindsByAddress::Never,
        ..peer_ways(&TWICE)
    };
    let world = World::new(ways).await;
    world.finds(&peer).await;
    let readings = Readings::default();
    let accounts = world.accounts(&peer, &readings);
    let jobs = world.takes().await;
    let settles = |job: &Job| match job.work {
        Work::SettleAccount { member } => Some((job.clone(), member)),
        _ => None,
    };
    let mut jobs = jobs.iter().filter_map(settles);
    let (first, member) = jobs.next().unwrap();
    accounts.settle(&first, member, false).await.unwrap();
    let (mut second, member) = jobs.next().unwrap();
    let address = format!("SELECT address FROM memberships WHERE id = '{member}'");
    peer.put_there(there(&world.value(&address).await)).await;
    let before = peer.all().await.len();
    second.attempts = 2;
    accounts.settle(&second, member, false).await.unwrap();
    assert_eq!(peer.all().await.len(), before);
}

/// Refusal R40. A yes to deleting becomes a question again while the app is asked. Nothing is deleted by it.
#[tokio::test]
async fn a_yes_that_is_taken_back_meanwhile_deletes_nothing() {
    for at in 0.. {
        let peer = StandIn::new(STRICT);
        let world = robin_would_be_deleted(&peer).await;
        let preview = world.reads(&peer).await;
        world.agrees(preview, Part::Usual).await;
        world.agrees(preview, Part::Deletions).await;
        world.does_kind(&peer, "find_accounts").await;
        let is_asked = AtomicBool::new(false);
        let is_taken_back = AtomicBool::new(false);
        let way = Way::new(&peer, async |asked, method| {
            if method == Method::Delete {
                is_asked.store(true, Ordering::Relaxed);
            }
            if asked == at && !is_asked.load(Ordering::Relaxed) {
                is_taken_back.store(true, Ordering::Relaxed);
                let back = "UPDATE app_accounts
                    SET waits = jsonb_build_object('step', waits #> '{agreed,step}')
                    WHERE waits ? 'agreed'";
                world.run(back).await;
            }
            None
        });
        world.does_kind(&way, "close_account").await;
        if !is_taken_back.load(Ordering::Relaxed) {
            assert!(at > 1);
            break;
        }
        assert!(is_there(&peer, "member-a@example.com").await, "{at}");
        let waits = world.waits_with("member").await;
        let Some(Waits::Step(Step::Close { .. })) = waits else {
            panic!("{at}: {waits:?}")
        };
    }
}

impl World {
    /// As if something had happened that every account may have to follow.
    pub async fn wants(&self) {
        self.run("UPDATE app_accounts SET wanted = wanted + 1")
            .await;
        self.begins().await;
    }
}

/// One host with several customers of the app, each below a path of its own.
struct Customers<'a> {
    one: &'a StandIn,
    two: &'a StandIn,
}

impl Sends for Customers<'_> {
    async fn send(&self, mut request: Request) -> Result<Answer, NotSent> {
        let path = request.address.path().to_owned();
        if !path.starts_with("/scim/v2/two/") {
            return self.one.send(request).await;
        }
        let path = path.replace("/scim/v2/two/", "/scim/v2/");
        request.address.set_path(&path);
        self.two.send(request).await
    }
}

/// Refusal R40. Two customers of one app at one host, where an account has a small id that both of them know. The
/// preview of the first one says nothing of the second one's accounts.
#[tokio::test]
async fn a_yes_is_to_what_was_looked_at_and_to_no_other_customer() {
    let (one, two) = (StandIn::new(KEEPS_NO_ID), StandIn::new(KEEPS_NO_ID));
    let world = World::before(&KEEPS_NO_ID).await;
    let deletes = ConnectionChange {
        closing: Some(Closes::Delete),
        ..ConnectionChange::default()
    };
    world.connect(deletes).await;
    for peer in [&one, &two] {
        peer.put_there(there("member-a@example.com")).await;
    }
    let both = Customers {
        one: &one,
        two: &two,
    };
    let first = world.reads(&both).await;
    world.agrees(first, Part::Usual).await;
    world.works(&both).await;
    world.run("UPDATE provisioning SET agreed_at = NULL").await;
    world.leaves(world.robin()).await;
    let old = world.reads(&both).await;
    world.agrees(old, Part::Usual).await;
    world.works(&both).await;
    let moved = ConnectionChange {
        address: Some(one.address() + "/two"),
        ..world.token()
    };
    world.connect(moved).await;
    let new = world.reads(&both).await;
    world.agrees(new, Part::Usual).await;
    world.works(&both).await;
    let late = world.says_yes(old, Part::Deletions).await;
    assert_eq!(late, Err(ProvisioningFailure::PreviewOld.into()));
    world.works(&both).await;
    assert!(is_there(&two, "member-a@example.com").await);
}

/// Refusal R40. A yes that nobody got to yet is a question again when the connection is another one, and stays one when
/// that is taken back.
#[tokio::test]
async fn a_yes_to_deleting_does_not_outlast_the_connection() {
    let peer = StandIn::new(STRICT);
    let world = robin_would_be_deleted(&peer).await;
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    world.agrees(preview, Part::Deletions).await;
    for closing in [Closes::Deactivate, Closes::Delete] {
        let change = ConnectionChange {
            closing: Some(closing),
            ..ConnectionChange::default()
        };
        world.connect(change).await;
    }
    world.works(&peer).await;
    assert!(is_there(&peer, "member-a@example.com").await);
    let waits = world.waits_with("member").await;
    let Some(Waits::Step(Step::Close { .. })) = waits else {
        panic!("{waits:?}")
    };
}

/// One page of the list is no answer of an app, once. An app that is looked after goes on, and whoever leaves is out.
#[tokio::test]
async fn one_bad_page_stops_no_app_that_is_on() {
    let html = Some(Answer {
        status: 200,
        retry_after: None,
        body: b"<html>busy</html>".to_vec(),
    });
    for (what, bad) in [("403", says(403)), ("302", says(302)), ("html", html)] {
        for is_asked in [true, false] {
            let peer = StandIn::new(STRICT);
            let world = World::new(peer_ways(&STRICT)).await;
            world.works(&peer).await;
            let (store, a) = (world.store(), &world.fixture.a);
            if is_asked {
                let asked = store.ask_for_preview(&world.by, &world.app()).await;
                asked.unwrap();
            } else {
                let later = store.look_again_later(a.organization, a.app).await;
                later.unwrap();
                let is_time = "UPDATE jobs SET next_at = now()
                    WHERE kind = 'read_accounts' AND key NOT LIKE '% each night'";
                world.run(is_time).await;
            }
            let way = Way::new(&peer, async |at, _| bad.clone().filter(|_| at == 1));
            world.does_kind(&way, "read_accounts").await;
            assert_eq!(way.asked.load(Ordering::Relaxed), 3, "{what}");
            assert_eq!(world.stopped().await, "on", "{what}");
            let trouble = "SELECT last_error IS NOT NULL FROM jobs WHERE kind = 'read_accounts'
                AND done_at IS NULL AND key NOT LIKE '% each night'";
            assert_eq!(world.value(trouble).await, "true", "{what}");
            let under_way = world.look().await.under_way;
            let trouble = under_way.and_then(|one| one.trouble);
            assert_eq!(trouble.is_some(), is_asked, "{what}");
            world.leaves(world.robin()).await;
            world.later().await;
            world.works(&peer).await;
            let (is_open, _) = open(&peer).await;
            assert!(!is_open.contains(&"member-a@example.com".to_owned()));
        }
    }
    // When it says the same without the list, it is the app.
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    let asked = world.store().ask_for_preview(&world.by, &world.app()).await;
    asked.unwrap();
    let refuses = Way::new(&peer, async |_, _| says(403));
    world.does_kind(&refuses, "read_accounts").await;
    assert_eq!(world.stopped().await, "not_allowed");
}

/// Refusal R40. An account was to become Robin's, by its address. Before anybody got to it, Robin has another address.
/// No second account is made beside it. Somebody is asked, and the yes to that brings the account to the new address.
#[tokio::test]
async fn a_new_address_after_the_yes_makes_no_second_account() {
    for quirks in [STRICT, LIKE_SLACK, KEEPS_NO_ID, TWICE] {
        for (is_gone, was_told) in [(false, false), (false, true), (true, false)] {
            let peer = StandIn::new(quirks);
            let world = World::before(&quirks).await;
            let id = peer.put_there(there("member-a@example.com")).await;
            let preview = world.reads(&peer).await;
            let robin = world.robin().membership;
            let moves = format!(
                "SET session_replication_role = replica;
                UPDATE person_emails SET address = 'robin@example.com'
                    WHERE address = 'member-a@example.com';
                UPDATE memberships SET address = 'robin@example.com' WHERE id = '{robin}'"
            );
            world.run(&moves).await;
            world.agrees(preview, Part::Usual).await;
            if was_told {
                // That the app was told the old one for them says of no account that it is theirs.
                let told = "UPDATE app_accounts SET known_as = ARRAY['member-a@example.com']";
                world.run(told).await;
            }
            if is_gone {
                peer.removes(&id);
                world.works(&peer).await;
                assert_eq!(peer.all().await.len(), 3);
                assert_eq!(world.waits().await, []);
                continue;
            }
            // It is asked on, also when nothing has happened since.
            for _ in 0..2 {
                world.works(&peer).await;
                let waits = world.waits_with("member").await;
                let Some(Waits::Step(Step::Change {
                    account, strange, ..
                })) = waits
                else {
                    panic!("{waits:?}")
                };
                assert_eq!((account.id.as_str(), strange.len()), (id.as_str(), 1));
                assert_eq!(peer.all().await.len(), 3);
                world.wants().await;
            }
            let agrees =
                "UPDATE app_accounts SET waits = jsonb_build_object('agreed', jsonb_build_object(
                    'step', waits -> 'step', 'until', extract(epoch FROM now())::bigint + 60))
                WHERE waits ? 'step'";
            world.run(agrees).await;
            world.wants().await;
            world.works(&peer).await;
            assert_eq!(world.waits().await, []);
            assert_eq!(peer.all().await.len(), 3);
            assert_eq!(address(&one(&peer, &id).await), "robin@example.com");
        }
    }
}

/// The app counts one account more than it shows, and cannot be asked for an address. So nobody new gets one, and that
/// is said before the yes.
#[tokio::test]
async fn nobody_is_said_to_be_made_where_an_account_is_not_shown() {
    struct Counts<'a>(&'a StandIn);
    impl Sends for Counts<'_> {
        async fn send(&self, request: Request) -> Result<Answer, NotSent> {
            let is_list = request.method == Method::Get
                && request.address.path().ends_with("/Users")
                && !request
                    .address
                    .query()
                    .unwrap_or_default()
                    .contains("filter");
            let mut answer = self.0.send(request).await?;
            if is_list {
                let mut page: Value = serde_json::from_slice(&answer.body).unwrap();
                page["totalResults"] = json!(page["totalResults"].as_u64().unwrap() + 1);
                answer.body = page.to_string().into_bytes();
            }
            Ok(answer)
        }
    }
    for finds_by_address in [FindsByAddress::Never, FindsByAddress::Standard] {
        let peer = StandIn::new(STRICT);
        let ways = Ways {
            finds_by_address,
            ..peer_ways(&STRICT)
        };
        let world = World::new(ways).await;
        world
            .run("UPDATE provisioning SET agreed_at = NULL; DELETE FROM jobs")
            .await;
        let preview = world.reads(&Counts(&peer)).await;
        let is_made = finds_by_address != FindsByAddress::Never;
        for line in world.lines(preview).await {
            let step: Step = serde_json::from_str(&line.step.unwrap()).unwrap();
            if is_made {
                assert_eq!(line.kind, Kind::Make);
            } else {
                assert_eq!(step, Step::Unclear(Unclear::LeftOut));
            }
        }
        world.agrees(preview, Part::Usual).await;
        world.works(&Counts(&peer)).await;
        assert_eq!(peer.all().await.len(), if is_made { 3 } else { 0 });
    }
}

/// An app that is on, where closing is deleting. Whoever has left is deleted without another word, and the preview says
/// so. Whoever waits for one is deleted by that alone.
#[tokio::test]
async fn who_is_deleted_without_a_word_is_shown_as_that() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    let deletes = || ConnectionChange {
        closing: Some(Closes::Delete),
        ..ConnectionChange::default()
    };
    world.connect(deletes()).await;
    world.works(&peer).await;
    world.leaves(world.robin()).await;
    let preview = world.reads(&peer).await;
    let robin = |kind| ("member".to_owned(), kind);
    assert!(
        world
            .says(preview)
            .await
            .contains(&robin(Kind::DeleteAtOnce))
    );
    // The yes to the whole makes no question of it.
    world.agrees(preview, Part::Usual).await;
    let none = world.says_yes(preview, Part::Deletions).await;
    assert_eq!(none, Err(ProvisioningFailure::PreviewOld.into()));
    world.works(&peer).await;
    assert!(!is_there(&peer, "member-a@example.com").await);

    // Nothing in it says any more that it is Robin's, so somebody is asked first.
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.connect(deletes()).await;
    world.works(&peer).await;
    let id = id_of(&peer, "member-a@example.com").await;
    peer.alter(&id, json!({ "externalId": null })).await;
    world.leaves(world.robin()).await;
    let preview = world.reads(&peer).await;
    assert!(world.says(preview).await.contains(&robin(Kind::Delete)));
    world.works(&peer).await;
    assert!(is_there(&peer, "member-a@example.com").await);

    let peer = StandIn::new(STRICT);
    let world = robin_would_be_deleted(&peer).await;
    for _ in 0..2 {
        let preview = world.reads(&peer).await;
        assert!(world.says(preview).await.contains(&robin(Kind::Delete)));
        world.agrees(preview, Part::Usual).await;
        world.works(&peer).await;
        assert!(is_there(&peer, "member-a@example.com").await);
    }
}

/// An app makes an account later than anybody looks for it, for somebody who has left. The next list has it.
#[tokio::test]
async fn an_account_made_much_later_is_in_the_next_preview() {
    for (quirks, has_left, kind) in [
        (STRICT, false, Kind::TurnOff),
        (STRICT, true, Kind::TurnOff),
        (LIKE_SLACK, true, Kind::TurnOff),
        (KEEPS_NO_ID, false, Kind::OfOthers),
        (KEEPS_NO_ID, true, Kind::OfNobody),
    ] {
        let peer = StandIn::new(quirks);
        let world = World::new(peer_ways(&quirks)).await;
        let late = Late {
            peer: &peer,
            kept: Mutex::default(),
        };
        let only_robin = "DELETE FROM access WHERE membership_id IS NOT NULL";
        world.leaves(&world.fixture.a.shared).await;
        world.run(only_robin).await;
        world.works(&late).await;
        let request = late.kept.lock().await.take().unwrap();
        if has_left {
            let left = end_membership(world.store(), &world.by, world.robin().membership).await;
            left.unwrap();
        } else {
            world.leaves(world.robin()).await;
        }
        world
            .run("UPDATE app_accounts SET unsure_since = now() - interval '11 minutes'")
            .await;
        world.later().await;
        world.works(&peer).await;
        let unsure = "SELECT count(*) FROM app_accounts WHERE unsure_since IS NOT NULL";
        assert_eq!(world.value(unsure).await, "0");
        peer.send(request).await.unwrap();
        let preview = world.reads(&peer).await;
        let kinds: Vec<_> = world
            .says(preview)
            .await
            .into_iter()
            .map(|one| one.1)
            .collect();
        assert!(kinds.contains(&kind), "{kinds:?}");
        world.agrees(preview, Part::Usual).await;
        world.works(&peer).await;
        let (is_open, _) = open(&peer).await;
        assert_eq!(is_open.is_empty(), kind == Kind::TurnOff);
    }
}

/// Whose the account is that Robin was asked about is said by now: it is another one's. So Robin gets one of their own.
#[tokio::test]
async fn an_account_that_went_to_another_holds_nobody_up() {
    for by_an_admin in [true, false] {
        let peer = StandIn::new(STRICT);
        let world = World::before(&STRICT).await;
        let id = peer.put_there(there("member-a@example.com")).await;
        let preview = world.reads(&peer).await;
        let (robin, admin) = (world.robin().membership, world.fixture.a.admin.membership);
        let moves = format!(
        "SET session_replication_role = replica;
        UPDATE person_emails SET address = 'robin@example.com' WHERE address = 'member-a@example.com';
        UPDATE memberships SET address = 'robin@example.com' WHERE id = '{robin}'"
    );
        world.run(&moves).await;
        world.agrees(preview, Part::Usual).await;
        world.works(&peer).await;
        assert!(world.waits_with("member").await.is_some());
        if by_an_admin {
            let theirs = format!(
                "UPDATE app_accounts SET account_id = '{id}' WHERE membership_id = '{admin}'"
            );
            world.run(&theirs).await;
        } else {
            let theirs = json!({ "externalId": admin.to_string() });
            peer.alter(&id, theirs).await;
        }
        world.wants().await;
        world.works(&peer).await;
        assert_eq!(world.waits_with("member").await, None, "{by_an_admin}");
        assert!(is_there(&peer, "robin@example.com").await);
    }
}

/// Robin has left, and waits for somebody to say that the account is deleted. Then closing is turning off, which waits
/// for nobody. So Robin is out, without another word.
#[tokio::test]
async fn whoever_waited_to_be_deleted_is_turned_off_when_closing_is_that() {
    let peer = StandIn::new(STRICT);
    let world = robin_would_be_deleted(&peer).await;
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    world.works(&peer).await;
    assert!(world.waits_with("member").await.is_some());
    let turns_off = ConnectionChange {
        closing: Some(Closes::Deactivate),
        ..ConnectionChange::default()
    };
    world.connect(turns_off).await;
    world.works(&peer).await;
    let (is_open, all) = open(&peer).await;
    assert!(!is_open.contains(&"member-a@example.com".to_owned()));
    assert_eq!((all, world.waits().await), (3, Vec::new()));
}

/// Refusal R40. Once a night the app's list is held against what should be there. That changes nothing by itself, until
/// somebody has turned on that it is put right. Then it does what waits for nobody, and whatever is asked is asked on.
#[tokio::test]
async fn what_differs_at_night_is_put_right_only_where_that_is_turned_on() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    let shared = id_of(&peer, "shared@example.com").await;
    let robins = id_of(&peer, "member-a@example.com").await;
    let admins = id_of(&peer, "admin-a@example.com").await;
    peer.alter(&shared, json!({ "displayName": "Another" }))
        .await;
    let more = json!([{ "value": "member-a@example.com" }, { "value": "office@example.com" }]);
    peer.alter(&robins, json!({ "displayName": "Another", "emails": more }))
        .await;
    peer.removes(&admins);
    let before = peer.all().await;

    let at = "SELECT bool_and(next_at > now() AND next_at <= now() + interval '1 day'
            AND extract(hour FROM next_at AT TIME ZONE 'UTC') < 6) AND count(*) = 1
        FROM jobs WHERE key LIKE 'read_accounts % each night' AND done_at IS NULL";
    for puts_right in [false, true] {
        assert_eq!(world.value(at).await, "true");
        world
            .run("UPDATE provisioning SET puts_right = false")
            .await;
        if puts_right {
            world.run("UPDATE provisioning SET puts_right = true").await;
        }
        // Somebody who only wants to see it changes nothing by that.
        world.reads(&peer).await;
        world.works(&peer).await;
        assert_eq!(peer.all().await, before);
        world
            .run("UPDATE jobs SET next_at = now() WHERE key LIKE '% each night'")
            .await;
        world.does_kind(&peer, "read_accounts").await;
        let last = world.look().await.last.unwrap();
        assert_eq!((last.asked_by, last.agreed), (None, None));
        for kind in [Kind::Asks, Kind::Make, Kind::Change] {
            assert_eq!(last.counts.get(&kind), Some(&1), "{kind:?} {last:?}");
        }
        world.works(&peer).await;
        if !puts_right {
            assert_eq!(peer.all().await, before);
            assert_eq!(world.waits().await, []);
            // The next one is for another night.
            world.looks().await;
            world.does_kind(&peer, "find_accounts").await;
        }
    }
    assert_ne!(one(&peer, &shared).await["displayName"], "Another");
    assert_eq!(peer.all().await.len(), 3);
    assert_eq!(one(&peer, &robins).await["displayName"], "Another");
}

/// Refusal R40. One may have been made for Robin, who has left since, and nobody could tell. That the app's list leads to
/// none is not shown as if all were well, since somebody is still to look there.
#[tokio::test]
async fn whoever_may_have_one_is_not_shown_as_right() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    let robins = id_of(&peer, "member-a@example.com").await;
    world.leaves(world.robin()).await;
    world.works(&peer).await;
    peer.removes(&robins);
    for (waits, kind) in [
        ("NULL, waits_since = NULL", Kind::Fits),
        (
            "'{ \"may_be_there\": null }', waits_since = now()",
            Kind::Asks,
        ),
    ] {
        world
            .run(&format!(
                "UPDATE app_accounts SET waits = {waits}
                WHERE membership_id = (SELECT id FROM memberships WHERE name = 'member'
                    AND organization_id = '{}')",
                world.fixture.a.organization
            ))
            .await;
        let preview = world.reads(&peer).await;
        let says = world.says(preview).await;
        let of_robin: Vec<_> = says.iter().filter(|(name, _)| name == "member").collect();
        assert_eq!(of_robin, [&("member".to_owned(), kind)], "{says:?}");
    }
}

/// Refusal R40. Whoever has not shown that their address is theirs is offered no account and gets none. Where that is found
/// only after a yes, their line says why, and once they have shown it their account is made with nothing pressed.
#[tokio::test]
async fn no_account_is_offered_or_made_before_an_address_is_shown() {
    let peer = StandIn::new(STRICT);
    let world = World::before(&STRICT).await;
    let shown = |at: &str| {
        format!(
            "UPDATE person_emails SET verified_at = {at} WHERE person_id = '{}'",
            world.robin().person.as_uuid()
        )
    };
    let is = async || {
        let read = world.store().provisioning(&world.by, &world.app()).await;
        let read = read.unwrap().unwrap();
        (read.waiting, read.being_done)
    };
    let robins = |all: Vec<(String, Kind)>| {
        let found = all.into_iter().find(|(name, _)| name == "member");
        found.map(|(_, kind)| kind)
    };

    world.run(&shown("NULL")).await;
    let preview = world.reads(&peer).await;
    assert_eq!(robins(world.says(preview).await), Some(Kind::NotTold));

    // Shown as it was read, and no more by the time of the doing.
    world.run(&shown("now()")).await;
    let preview = world.reads(&peer).await;
    assert_eq!(robins(world.says(preview).await), Some(Kind::Make));
    world.run(&shown("NULL")).await;
    world.agrees(preview, Part::Usual).await;
    assert_eq!(is().await, (0, 3));
    world.works(&peer).await;
    assert_eq!(peer.all().await.len(), 2);
    // It is no question to anybody: it counts for nothing that waits, and the app is in nobody's list of work.
    assert_eq!(is().await, (0, 0));
    let to_see_to = world.store().provisioning_to_see_to(&world.by).await;
    assert!(to_see_to.unwrap().is_empty());
    let line = world.waits_with("member").await;
    assert!(
        matches!(line, Some(Waits::NotTold { step: Some(_) })),
        "{line:?}"
    );
    let writes = peer.writes();
    world.looks().await;
    world.works(&peer).await;
    assert_eq!(peer.writes(), writes);
    assert_eq!(is().await, (0, 0));

    // The look of each hour takes them up, so whatever it was that showed it need tell of nothing.
    world.run(&shown("now()")).await;
    world.looks().await;
    world.works(&peer).await;
    assert_eq!(peer.all().await.len(), 3);
    assert_eq!(is().await, (0, 0));
    assert!(world.waits().await.is_empty());
}
