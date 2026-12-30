//! What the report on somebody who leaves says of their account in the app. Refusal R40: somebody who left is not
//! called closed while their account is open.

use hallkeep_core::provisioning::Closing as Closes;
use hallkeep_core::{AccountState, AppLeft, Departures, ReportLine, Reported};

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
    async fn says_left(&self) -> (AppLeft, bool) {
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
    world.ends_robin().await;
    world.hours(&peer).await;
    let (app, needs) = world.says_left().await;
    assert_eq!((state(&app), needs), (AccountState::Waits, false));
    assert!(app.account.is_some_and(|one| one.waits.is_some()));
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
