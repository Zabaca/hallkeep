//! What the report on somebody who leaves says of their account in the app. Refusal R40: somebody who left is not
//! called closed while their account is open.

use hallkeep_core::provisioning::{Closing as Closes, Previews};
use hallkeep_core::{AccountState, AppLeft, Departures, ReportLine, Reported};

use super::leaving::is_open;
use super::stays::Through;
use super::yes::there;
use super::*;

const ROBIN: &str = "member-a@example.com";

impl World {
    /// Robin's place in the organization ends, and this is what the answer to that says of the app.
    async fn ends_robin(&self) -> AppLeft {
        let (by, id) = (&self.by, self.robin().membership);
        let report = self.store().end_membership(by, id, now()).await.unwrap();
        let app = self.fixture.a.app;
        report
            .apps
            .into_iter()
            .find(|one| one.app.id == app)
            .unwrap()
    }

    /// The same as the report says it now, and whether somebody has a line to tick for it.
    pub(super) async fn says_left(&self) -> (AppLeft, bool) {
        self.says_left_of(self.robin()).await
    }

    async fn says_left_of(&self, who: &Member) -> (AppLeft, bool) {
        let id = who.membership;
        let report = self.store().departure(&self.by, id, now()).await.unwrap();
        let Reported::Of(report) = report else {
            panic!("there is no report");
        };
        let app = self.fixture.a.app;
        let needs = report.lines().contains(&ReportLine::App(app));
        let mut apps = report.apps.into_iter();
        (apps.find(|one| one.app.id == app).unwrap(), needs)
    }
}

fn state(app: &AppLeft) -> AccountState {
    app.account_state()
}

#[tokio::test]
async fn closed_is_said_once_the_app_has_shown_it() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    let at_once = world.ends_robin().await;
    assert_eq!(state(&at_once), AccountState::BeingClosed);
    // However long the app is away.
    let away = Way::new(&peer, async |_, _| says(503));
    world.hours(&away).await;
    let (app, needs) = world.says_left().await;
    assert_eq!((state(&app), needs), (AccountState::BeingClosed, false));

    world.later().await;
    world.hours(&peer).await;
    let (app, needs) = world.says_left().await;
    assert_eq!((state(&app), needs), (AccountState::Closed, false));
    let account = app.account.as_ref().unwrap();
    assert!(account.at.is_some() && !account.is_only_off && !account.keeps_no_id);
}

/// Where the app deletes and a yes was to turning off and no more, the report does not leave the account out as gone.
#[tokio::test]
async fn one_that_is_only_turned_off_where_the_app_deletes_is_said_to_stay() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.closing(Closes::Delete).await;
    world.works(&peer).await;
    world.said_whose(false).await;
    world.ends_robin().await;
    world.hours(&peer).await;
    let (app, _) = world.says_left().await;
    assert_eq!(state(&app), AccountState::Waits);
    let asked = world.asked().await;
    world.yes_to(&[&asked[0]]).await.unwrap();
    world.hours(&peer).await;
    world.wants().await;
    world.hours(&peer).await;
    let (app, _) = world.says_left().await;
    let waits = world.waits().await;
    assert!(
        app.account.as_ref().is_some_and(|one| one.is_only_off),
        "{:?} {waits:?}",
        app.account
    );
}

#[tokio::test]
async fn what_could_not_be_done_for_a_day_is_not_said_to_be_done() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    world.ends_robin().await;
    let away = Way::new(&peer, async |_, _| says(503));
    world.hours(&away).await;
    world
        .run("UPDATE jobs SET created_at = now() - interval '25 hours' WHERE done_at IS NULL")
        .await;
    world.later().await;
    world.hours(&away).await;
    let (app, needs) = world.says_left().await;
    assert_eq!((state(&app), needs), (AccountState::NotSure, true));
    assert!(app.account.is_some_and(|one| one.waits.is_some()));
}

#[tokio::test]
async fn a_deleted_account_stays_said_when_it_is_looked_at_again() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.closing(Closes::Delete).await;
    world.works(&peer).await;
    world.ends_robin().await;
    world.hours(&peer).await;
    for _ in 0..2 {
        let (app, needs) = world.says_left().await;
        assert_eq!((state(&app), needs), (AccountState::Closed, false));
        world.wants().await;
        world.hours(&peer).await;
    }
}

#[tokio::test]
async fn a_question_is_nothing_to_tick() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    world.said_whose(false).await;
    // Nobody is asked before the first look at the app, and the report says already that somebody will be.
    let at_once = world.ends_robin().await;
    assert_eq!(state(&at_once), AccountState::Waits);
    assert!(at_once.account.unwrap().asks_first);
    let (app, needs) = world.says_left().await;
    assert_eq!((state(&app), needs), (AccountState::Waits, false));
    assert!(app.account.unwrap().asks_first);
    world.hours(&peer).await;
    let (app, needs) = world.says_left().await;
    assert_eq!((state(&app), needs), (AccountState::Waits, false));
    assert!(
        app.account
            .is_some_and(|one| one.waits.is_some() && !one.asks_first)
    );
    // Once it is closed by a yes, nobody is said to be asked when it is looked at again.
    let asked = world.asked().await;
    world.yes_to(&[&asked[0]]).await.unwrap();
    assert_eq!(state(&world.says_left().await.0), AccountState::BeingClosed);
    world.hours(&peer).await;
    assert_eq!(state(&world.says_left().await.0), AccountState::Closed);
    world.wants().await;
    assert_eq!(state(&world.says_left().await.0), AccountState::BeingClosed);
}

/// The report goes by how the app is connected now. An account that it had before is said until it was looked for there,
/// and after that what was found.
#[tokio::test]
async fn after_an_app_is_connected_anew_the_report_says_that_there_was_an_account() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    world.ends_robin().await;
    let id = id_of(&peer, ROBIN).await;
    let app = Ref::Id(world.fixture.a.app);
    let gone = world.store().remove_provisioning(&world.by, &app, None);
    gone.await.unwrap();
    let change = ConnectionChange {
        address: Some(peer.address()),
        ways: Some(peer_ways(&STRICT)),
        ..world.token()
    };
    world.connect(change).await;
    let says = async || {
        let (app, needs) = world.says_left().await;
        (state(&app), app.account.unwrap().was_looked_after, needs)
    };
    assert_eq!(says().await, (AccountState::ByHand, true, true));
    world.run("UPDATE provisioning SET agreed_at = now()").await;
    assert_eq!(says().await, (AccountState::NotSure, true, true));
    world.wants().await;
    world.hours(&peer).await;
    assert!(!is_open(&peer, &id).await);
    assert_eq!(says().await, (AccountState::NoneKnown, true, true));
}

#[tokio::test]
async fn whoever_has_the_app_by_another_way_keeps_the_account() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    world.is_open_elsewhere(Through::AnotherOrganization).await;
    world.opens_it_elsewhere().await;
    world.kim_leaves(false).await;
    world.hours(&peer).await;
    let (app, needs) = world.says_left_of(&world.fixture.a.shared).await;
    assert_eq!((state(&app), needs), (AccountState::Stays, false));
}

#[tokio::test]
async fn where_a_second_account_would_not_be_seen_somebody_looks() {
    let peer = StandIn::new(KEEPS_NO_ID);
    let world = World::new(peer_ways(&KEEPS_NO_ID)).await;
    world.works(&peer).await;
    world.ends_robin().await;
    world.hours(&peer).await;
    let (app, needs) = world.says_left().await;
    assert_eq!((state(&app), needs), (AccountState::Closed, true));
    assert!(app.account.is_some_and(|one| one.keeps_no_id));

    // Nothing here closes anything after the app is disconnected.
    let id = Ref::Id(world.fixture.a.app);
    let removed = world.store().remove_provisioning(&world.by, &id, None);
    removed.await.unwrap();
    let (app, needs) = world.says_left().await;
    assert_eq!((state(&app), needs), (AccountState::ByHand, true));
    assert!(app.account.is_some_and(|one| one.was_looked_after));
}

/// One is closed as they leave, and the other is another system's. The report goes on saying that there were two.
#[tokio::test]
async fn two_accounts_of_one_person_are_said_after_one_is_dealt_with() {
    let quirks = Quirks {
        holds_addresses: false,
        keeps_user_name: false,
        ..STRICT
    };
    let peer = StandIn::new(quirks);
    let world = World::new(peer_ways(&quirks)).await;
    world.works(&peer).await;
    let mut other = there(ROBIN);
    other["externalId"] = json!("elsewhere-7");
    let other = peer.put_there(other).await;
    world.wants().await;
    world.works(&peer).await;
    let at_once = world.ends_robin().await;
    assert_eq!(at_once.accounts_then, 2);
    world.hours(&peer).await;
    peer.alter(&other, json!({ "active": false })).await;
    world.wants().await;
    world.hours(&peer).await;
    let (app, needs) = world.says_left().await;
    assert_eq!(app.accounts_then, 2, "{:?}", app.account);
    assert_eq!((state(&app), needs), (AccountState::Closed, true));
}

impl World {
    /// What the log has of accounts that a job wrote, in order, with whose each is.
    async fn written(&self) -> String {
        let log = "SELECT coalesce(string_agg(concat_ws(' ', details ->> 'did', details #>> '{member,name}'),
            ', ' ORDER BY details ->> 'did', details #>> '{member,name}'), '')
            FROM audit_log WHERE kind = 'account_written'";
        self.value(log).await
    }
}

#[tokio::test]
async fn the_log_has_what_the_app_took_and_nothing_that_it_did_not() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    let refuses = Way::new(&peer, async |_, method| {
        if method == Method::Get {
            None
        } else {
            says(400)
        }
    });
    world.works(&refuses).await;
    assert_eq!(world.written().await, "");
    world.anew().await;
    world.wants().await;
    world.hours(&peer).await;
    let made = world.written().await;
    assert_eq!(made.matches("made ").count(), 3, "{made}");
    world.ends_robin().await;
    world.hours(&peer).await;
    world.wants().await;
    world.hours(&peer).await;
    assert_eq!(world.written().await, format!("{made}, turned_off member"));
}

impl World {
    /// What the log has of what an app was about to be sent, as `written` has it.
    async fn sent(&self) -> String {
        let log = "SELECT coalesce(string_agg(concat_ws(' ', details ->> 'did', details #>> '{member,name}'),
            ', ' ORDER BY details ->> 'did', details #>> '{member,name}'), '')
            FROM audit_log WHERE kind = 'account_write_sent'";
        self.value(log).await
    }

    /// Our program ends right after the app has done the first thing that changes what it has.
    async fn ends_after_a_write(&self, peer: &StandIn) {
        let writes = peer.writes();
        for after in 0..50 {
            let way = Breaks {
                peer,
                how: How::Dies,
                after,
                asked: AtomicUsize::new(0),
                died: Notify::new(),
            };
            tokio::select! {
                () = self.works(&way) => panic!("it was never stopped"),
                () = way.died.notified() => {}
            }
            if peer.writes() > writes {
                return;
            }
            self.later().await;
        }
        panic!("nothing was written");
    }
}

/// What is sent is in the log before it goes out. So where our program ends between that and the app's answer, somebody
/// reads that there was something.
#[tokio::test]
async fn the_log_has_what_goes_out_also_where_we_stop_before_the_answer() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world
        .run(
            "DELETE FROM access WHERE membership_id IS NOT NULL;
            SET session_replication_role = replica;
            UPDATE memberships SET address_said = false WHERE name <> 'member'",
        )
        .await;
    world.wants().await;
    world.ends_after_a_write(&peer).await;
    assert_eq!(world.written().await, "");
    assert_eq!(world.sent().await, "made member");
    world.later().await;
    world.works(&peer).await;

    world.leaves(world.robin()).await;
    world.ends_after_a_write(&peer).await;
    assert_eq!(world.sent().await, "made member, turned_off member");
    assert!(!world.written().await.contains("turned_off"));
}

/// Where the log takes nothing, nothing goes out, and nobody's account is said to come.
#[tokio::test]
async fn nothing_goes_out_and_none_can_come_where_the_log_takes_nothing() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world
        .run(
            "CREATE FUNCTION takes_nothing() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'the log takes nothing'; END $$;
            CREATE TRIGGER takes_nothing BEFORE INSERT ON audit_log FOR EACH ROW
                WHEN (NEW.kind = 'account_write_sent') EXECUTE FUNCTION takes_nothing()",
        )
        .await;
    world.works(&peer).await;
    assert_eq!(peer.writes(), 0);
    let can_come = "SELECT count(*) FROM app_accounts WHERE unsure_since IS NOT NULL";
    assert_eq!(world.value(can_come).await, "0");
    world.run("DROP TRIGGER takes_nothing ON audit_log").await;
    world.later().await;
    world.works(&peer).await;
    assert_eq!(peer.all().await.len(), 3);
}

/// An app that refuses is asked again and again. That is one entry in a day and not one for each time, until it takes
/// something.
#[tokio::test]
async fn what_goes_out_again_is_in_the_log_once() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    let fails = Way::new(&peer, async |_, method| {
        if method == Method::Get {
            None
        } else {
            says(503)
        }
    });
    world.works(&fails).await;
    let sent = world.sent().await;
    assert_eq!(sent.matches("made ").count(), 3, "{sent}");
    for _ in 0..3 {
        world.later().await;
        world.works(&fails).await;
    }
    assert_eq!(world.sent().await, sent);
    // A day later it is there once more.
    for (ago, times) in [("23 hours", 3), ("25 hours", 6)] {
        world
            .run(&format!(
                "SET session_replication_role = replica;
                UPDATE audit_log SET at = now() - interval '{ago}' WHERE kind = 'account_write_sent';
                UPDATE audit_log_about b SET at = e.at FROM audit_log e WHERE e.id = b.entry_id"
            ))
            .await;
        world.later().await;
        world.works(&fails).await;
        let again = world.sent().await;
        assert_eq!(again.matches("made ").count(), times, "{ago}: {again}");
    }
    world.later().await;
    world.works(&peer).await;
    assert_eq!(world.written().await, sent);
    // Once it was taken, the next is another.
    let change = MemberChange {
        name: Some("Robin".to_owned()),
        ..MemberChange::default()
    };
    let changed = world
        .store()
        .change_person(&world.by, world.robin().membership, None, &change);
    changed.await.unwrap();
    world.hours(&peer).await;
    assert_eq!(world.sent().await.matches("changed ").count(), 1);
    let change = MemberChange {
        name: Some("Robin V".to_owned()),
        ..MemberChange::default()
    };
    let changed = world
        .store()
        .change_person(&world.by, world.robin().membership, None, &change);
    changed.await.unwrap();
    world.hours(&peer).await;
    assert_eq!(world.sent().await.matches("changed ").count(), 2);
}

#[tokio::test]
async fn the_log_says_closed_only_where_the_app_shows_it() {
    for (closing, did) in [
        (Closes::Deactivate, "turned_off"),
        (Closes::Delete, "deleted"),
    ] {
        let peer = StandIn::new(STRICT);
        let world = World::new(peer_ways(&STRICT)).await;
        world.closing(closing).await;
        world.works(&peer).await;
        world.ends_robin().await;
        // It says yes to every change and does nothing.
        let says_yes = Way::new(&peer, async |_, method| {
            if method == Method::Get {
                None
            } else {
                says(200)
            }
        });
        for _ in 0..3 {
            world.hours(&says_yes).await;
            world.later().await;
        }
        let written = world.written().await;
        assert!(!written.contains(did), "{written}");
        world.hours(&peer).await;
        let written = world.written().await;
        assert_eq!(written.matches(did).count(), 1, "{written}");
    }
}

/// A refusal is no answer and has none. Tried again, whoever said yes is asked once more.
#[tokio::test]
async fn what_an_app_refused_after_a_yes_is_asked_again() {
    for closing in [Closes::Deactivate, Closes::Delete] {
        let peer = StandIn::new(STRICT);
        let world = World::new(peer_ways(&STRICT)).await;
        world.closing(closing).await;
        world.works(&peer).await;
        let id = id_of(&peer, ROBIN).await;
        world.said_whose(false).await;
        world.ends_robin().await;
        world.hours(&peer).await;
        let asked = world.asked().await;
        world.yes_to(&[&asked[0]]).await.unwrap();
        let refuses = Way::new(&peer, async |_, method| {
            if method == Method::Get {
                None
            } else {
                says(400)
            }
        });
        world.hours(&refuses).await;
        assert!(is_open(&peer, &id).await);
        world.tries_again().await;
        world.hours(&peer).await;
        // Nothing was done by the yes from before.
        assert!(is_open(&peer, &id).await);
        let asked = world.asked().await;
        assert!(
            asked[0].answer.is_some(),
            "{closing:?}: {:?}",
            world.waits().await
        );
        world.yes_to(&[&asked[0]]).await.unwrap();
        world.hours(&peer).await;
        assert!(!is_open(&peer, &id).await, "{closing:?}");
    }
}

/// Whoever is about to end a membership reads that somebody will be asked, where that is so. For an owner, anybody else's
/// word on the workspace does not count.
#[tokio::test]
async fn before_they_leave_it_is_said_whether_somebody_will_be_asked() {
    for (said, is_owner, asks) in [
        (None, false, true),
        (Some(false), false, false),
        (Some(false), true, true),
        (Some(true), true, false),
    ] {
        let peer = StandIn::new(STRICT);
        let world = World::new(peer_ways(&STRICT)).await;
        world.works(&peer).await;
        world.said_whose(said.is_some()).await;
        if said == Some(false) {
            world
                .run("UPDATE provisioning SET said_by_owner = false")
                .await;
        }
        if is_owner {
            let a = &world.fixture.a;
            // Two, since the last owner cannot go.
            let owner = format!(
                "INSERT INTO membership_roles (organization_id, membership_id, role_id)
                VALUES ('{0}', '{1}', '{3}'), ('{0}', '{2}', '{3}')",
                a.organization, a.member.membership, a.admin.membership, a.roles.owner
            );
            world.run(&owner).await;
        }
        // The operator may end an owner's membership.
        let by = Acting::operator(world.fixture.a.organization);
        let id = world.robin().membership;
        let would = world.store().before_leaving(&by, id, now()).await.unwrap();
        let app = world.fixture.a.app;
        let app = would.apps.iter().find(|one| one.app.id == app).unwrap();
        let account = app.account.as_ref().unwrap();
        let expected = if asks {
            (AccountState::Waits, true)
        } else {
            (AccountState::BeingClosed, false)
        };
        let case = (said, is_owner);
        assert_eq!((state(app), account.asks_first), expected, "{case:?}");
    }
}

impl World {
    async fn to_see_to(&self) -> Vec<(Option<Stopped>, u32, u32)> {
        let apps = self.store().provisioning_to_see_to(&self.by).await;
        let apps = apps.unwrap().into_iter();
        apps.map(|one| (one.stopped, one.waiting, one.not_done))
            .collect()
    }

    async fn tries_again(&self) {
        let app = Ref::Id(self.fixture.a.app);
        let tried = self.store().try_accounts_again(&self.by, &app).await;
        tried.unwrap();
    }
}

#[tokio::test]
async fn what_was_given_up_is_tried_again_when_somebody_says_so() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    assert_eq!(world.to_see_to().await, []);
    world.ends_robin().await;
    let away = Way::new(&peer, async |_, _| says(503));
    world.hours(&away).await;
    world
        .run("UPDATE jobs SET created_at = now() - interval '25 hours' WHERE done_at IS NULL")
        .await;
    world.later().await;
    world.hours(&away).await;
    assert_eq!(world.to_see_to().await, [(None, 1, 1)]);
    // Nothing happens by itself any more.
    world.hours(&peer).await;
    assert_eq!(world.to_see_to().await, [(None, 1, 1)]);
    world.tries_again().await;
    world.hours(&peer).await;
    assert_eq!(world.to_see_to().await, []);
    let (app, _) = world.says_left().await;
    assert_eq!(state(&app), AccountState::Closed);
}

/// Trying again is no yes.
#[tokio::test]
async fn whoever_is_asked_about_stays_asked_about_when_it_is_tried_again() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    world.said_whose(false).await;
    world.ends_robin().await;
    world.hours(&peer).await;
    let (before, _) = open(&peer).await;
    world.tries_again().await;
    world.hours(&peer).await;
    assert_eq!(world.to_see_to().await, [(None, 1, 0)]);
    assert_eq!(open(&peer).await.0, before);
}

#[tokio::test]
async fn an_app_that_is_asked_nothing_any_more_is_to_be_seen_to() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    let refuses = Way::new(&peer, async |_, _| says(401));
    world.works(&refuses).await;
    let stopped = world.to_see_to().await;
    assert_eq!(stopped, [(Some(Stopped::TokenRefused), 0, 0)]);
}

/// Refusal R40. The app's token opens no more, so nobody is closed out of it. Nobody is told that they are about to be.
#[tokio::test]
async fn a_token_that_opens_no_more_stops_the_app_and_the_account_is_said_to_be_open() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    let id = id_of(&peer, ROBIN).await;
    // What a database has that lost its key ring, or whose row was changed.
    world.run("UPDATE provisioning SET token = '\\x01'").await;
    world.ends_robin().await;
    world.hours(&peer).await;
    assert!(is_open(&peer, &id).await);
    assert_eq!(world.stopped().await, "token_lost");
    assert_eq!(world.to_see_to().await, [(Some(Stopped::TokenLost), 0, 0)]);
    let (app, needs) = world.says_left().await;
    assert_eq!((state(&app), needs), (AccountState::NotSure, true));
    let account = app.account.unwrap();
    assert_eq!(account.stopped_by, Some(Stopped::TokenLost));
    assert!(account.was_open);

    // With the token again it goes on where it was.
    world.connect(world.token()).await;
    world.hours(&peer).await;
    assert!(!is_open(&peer, &id).await);
    assert_eq!(world.to_see_to().await, []);
    let (app, needs) = world.says_left().await;
    assert_eq!((state(&app), needs), (AccountState::Closed, false));
}

/// A ring key that this copy lacks is no lost token: a database with it starts no copy that lacks it, so this one is
/// behind the others. The app goes on, and whoever has the ring key closes the account.
#[tokio::test]
async fn a_copy_that_lacks_a_ring_key_stops_no_app_for_the_others() {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.works(&peer).await;
    let id = id_of(&peer, ROBIN).await;
    let newer = KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap();
    let place = app_token_place(world.fixture.a.organization, world.fixture.a.app);
    let sealed = newer.seal(&place, TOKEN.as_bytes()).unwrap();
    let hex: String = sealed
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    world
        .run(&format!("UPDATE provisioning SET token = '\\x{hex}'"))
        .await;
    world.ends_robin().await;
    world.hours(&peer).await;
    assert!(is_open(&peer, &id).await);
    assert_eq!(world.stopped().await, "on");

    world.connect(world.token()).await;
    world.hours(&peer).await;
    assert!(!is_open(&peer, &id).await);
}

/// The same for what looks for who differs, and for what reads the whole list.
#[tokio::test]
async fn whatever_asks_the_app_first_stops_it_when_its_token_opens_no_more() {
    for kind in ["find_accounts", "read_accounts"] {
        let peer = StandIn::new(STRICT);
        let world = World::new(peer_ways(&STRICT)).await;
        world.works(&peer).await;
        // A new token is tried before anything else.
        if kind == "find_accounts" {
            world.connect(world.token()).await;
            assert_eq!(world.stopped().await, "new_token");
        } else {
            let app = Ref::Id(world.fixture.a.app);
            let asked = world.store().ask_for_preview(&world.by, &app).await;
            asked.unwrap();
        }
        world.run("UPDATE provisioning SET token = '\\x01'").await;
        let asks = Way::new(&peer, async |_, _| None);
        world.does_kind(&asks, kind).await;
        assert_eq!(world.stopped().await, "token_lost", "{kind}");
        assert_eq!(asks.asked.load(Ordering::Relaxed), 0, "{kind}");
    }
}

/// Refusal R40. An account was to be made, nobody heard whether it was, and they left. The report does not say that
/// there is none.
#[tokio::test]
async fn an_account_that_may_have_been_made_is_not_said_to_be_none() {
    for quirks in [STRICT, KEEPS_NO_ID] {
        let peer = StandIn::new(quirks);
        let world = World::new(peer_ways(&quirks)).await;
        let unheard = Way::new(&peer, async |_, method| {
            (method == Method::Post).then(|| says(503)).flatten()
        });
        world.works(&unheard).await;
        world.ends_robin().await;
        let away = Way::new(&peer, async |_, _| says(503));
        // Only theirs: whoever is here waits for them, which in here would be for nothing.
        for _ in 0..3 {
            world.later().await;
            let old =
                "UPDATE jobs SET created_at = now() - interval '25 hours' WHERE done_at IS NULL";
            world.run(old).await;
            world.does_kind(&away, "find_accounts").await;
            world.does_kind(&away, "close_account").await;
        }
        let (app, needs) = world.says_left().await;
        assert_eq!((state(&app), needs), (AccountState::NotSure, true));
        assert!(
            app.account
                .is_some_and(|one| one.sought.as_deref() == Some(ROBIN))
        );
    }
}
