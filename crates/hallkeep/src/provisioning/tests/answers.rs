//! A yes to the account of somebody by name.

use hallkeep_core::provisioning::{
    AsksPeople, Closing as Closes, ExternalIds, Kind, Part, ProvisioningFailure, ShownLine,
    Waiting, YesTo,
};

use hallkeep_scim::Unclear;

use super::leaving::{Loses, Unheard, is_open};
use super::yes::{one, there};
use super::*;

const ROBIN: &str = "member-a@example.com";

impl World {
    pub async fn asked(&self) -> Vec<Waiting> {
        let app = self.app();
        let all = self.store().accounts_that_wait(&self.by, &app, None, 100);
        all.await.unwrap()
    }

    async fn asked_of(&self, name: &str) -> Waiting {
        let all = self.asked().await;
        let own = all.into_iter().find(|one| one.member.name == name);
        own.unwrap()
    }

    pub async fn yes_to(&self, all: &[&Waiting]) -> hallkeep_store::Result<()> {
        let all: Vec<_> = all.iter().map(|one| (one.member.id, one.read)).collect();
        let app = self.app();
        let agreed = self.store().agree_to_accounts(&self.by, &app, &all, now());
        agreed.await
    }

    async fn is_not_theirs(&self, one: &Waiting) -> hallkeep_store::Result<()> {
        let (app, whom) = (self.app(), (one.member.id, one.read));
        self.store()
            .say_not_theirs(&self.by, &app, whom, now())
            .await
    }

    /// An app that is looked after, where this account waits for a person as Robin's.
    async fn waiting(quirks: &Quirks, peer: &StandIn, account: Value) -> (Self, String) {
        let world = Self::before(quirks).await;
        let id = peer.put_there(account).await;
        let preview = world.reads(peer).await;
        world.agrees(preview, Part::Usual).await;
        world.works(peer).await;
        (world, id)
    }
}

/// One that another system looks after.
fn from_elsewhere() -> Value {
    let mut account = there(ROBIN);
    account["externalId"] = json!("elsewhere-7");
    account
}

fn with_an_office() -> Value {
    let mut account = there(ROBIN);
    account["emails"] = json!([{ "value": ROBIN }, { "value": "office@example.com" }]);
    account
}

/// Refusal R40. Nothing is done with an account from another system, or with a strange address in it, before somebody says
/// yes to it by name. After that it is Robin's, whichever request nobody hears the answer to, and there is no second one.
#[tokio::test]
async fn a_yes_by_name_gives_the_account_that_was_read() {
    for (quirks, account, answer) in [
        (STRICT, from_elsewhere(), YesTo::TakeOver),
        (LIKE_SLACK, from_elsewhere(), YesTo::TakeOver),
        (STRICT, with_an_office(), YesTo::Theirs),
        (KEEPS_NO_ID, with_an_office(), YesTo::Theirs),
    ] {
        let mut at = 0;
        loop {
            let what = format!("{:?} {answer:?} {at}", quirks.external_ids);
            let peer = StandIn::new(quirks);
            let (world, id) = World::waiting(&quirks, &peer, account.clone()).await;
            let many = peer.all().await.len();
            let before = one(&peer, &id).await;
            assert_eq!(before["displayName"], "Another", "{what}");
            let asked = world.asked_of("member").await;
            assert_eq!((asked.answer, asked.is_alone), (Some(answer), false));

            world.yes_to(&[&asked]).await.unwrap();
            assert!(
                world
                    .asked()
                    .await
                    .iter()
                    .all(|one| one.member.name != "member")
            );
            world.does_kind(&peer, "find_accounts").await;
            let unheard = Unheard {
                peer: &peer,
                at,
                asked: AtomicUsize::new(0),
            };
            world.does_kind(&unheard, "settle_account").await;
            world.hours(&peer).await;
            assert_eq!(world.robins().await, None, "{what}");
            let after = one(&peer, &id).await;
            assert_ne!(after["displayName"], "Another", "{what}");
            assert_eq!(peer.all().await.len(), many, "{what}");
            // It is known as Robin's, so it is closed when Robin leaves.
            world.loses(Loses::Organization).await;
            world.hours(&peer).await;
            assert!(!is_open(&peer, &id).await, "{what}");
            assert_eq!(world.robins().await, None, "{what}");
            if unheard.asked.load(Ordering::Relaxed) <= at {
                assert!(at > 2, "{what}");
                break;
            }
            at += 1;
        }
    }
}

/// Refusal R40. Whoever leaves after a yes to an account from another system, and before it was carried out, is out of it.
#[tokio::test]
async fn whoever_leaves_after_a_yes_by_name_is_out() {
    for quirks in [STRICT, LIKE_SLACK] {
        for closing in [Closes::Deactivate, Closes::Delete] {
            let what = format!("{:?} {closing:?}", quirks.external_ids);
            let peer = StandIn::new(quirks);
            let (world, _) = World::waiting(&quirks, &peer, there("else@example.org")).await;
            world.closing(closing).await;
            let id = peer.put_there(from_elsewhere()).await;
            let had =
                "UPDATE app_accounts k SET account_id = NULL, other_id = NULL FROM memberships m
                WHERE m.id = k.membership_id AND m.name = 'member'";
            world.run(had).await;
            for one in peer.all().await {
                if one["emails"][0]["value"] == ROBIN && one["id"] != id.as_str() {
                    peer.removes(one["id"].as_str().unwrap());
                }
            }
            world.wants().await;
            world.hours(&peer).await;
            let asked = world.asked_of("member").await;
            assert_eq!(asked.answer, Some(YesTo::TakeOver), "{what}");
            world.yes_to(&[&asked]).await.unwrap();
            world.loses(Loses::Organization).await;
            world.hours(&peer).await;
            assert!(!is_open(&peer, &id).await, "{what}");
            assert_eq!(world.robins().await, None, "{what}");
        }
    }
}

/// Refusal R40. Somebody else here has to do with the account by the time of the yes, or whoever it was for has left. What
/// was asked is something else then, and nothing is written there.
#[tokio::test]
async fn an_account_from_elsewhere_is_given_to_nobody_who_is_not_alone_with_it() {
    let peer = StandIn::new(STRICT);
    let mut account = from_elsewhere();
    account["emails"] = json!([{ "value": ROBIN }, { "value": "office@example.com" }]);
    let (world, id) = World::waiting(&STRICT, &peer, account).await;
    let before = one(&peer, &id).await;
    let asked = world.asked_of("member").await;
    world.yes_to(&[&asked]).await.unwrap();
    let office = "UPDATE memberships SET address = 'office@example.com' WHERE name = 'admin'";
    world.run(office).await;
    world.hours(&peer).await;
    assert_eq!(one(&peer, &id).await, before);
    let waits = world.robins().await.unwrap();
    assert!(
        matches!(
            waits.step(),
            Some(Step::Unclear(Unclear::SeveralPeople { .. }))
        ),
        "{waits:?}"
    );
    // It takes a yes that names the other one.
    let asked = world.asked_of("member").await;
    assert_eq!(
        (asked.answer, asked.is_alone),
        (Some(YesTo::HandOver), true)
    );

    // Whoever should have none by now is given none, and it is closed in the app by hand.
    let (world, id) = {
        let peer = StandIn::new(STRICT);
        let (world, id) = World::waiting(&STRICT, &peer, from_elsewhere()).await;
        world.loses(Loses::Organization).await;
        world.hours(&peer).await;
        (world, id)
    };
    let asked = world.asked_of("member").await;
    assert!(asked.waits.as_ref().unwrap().contains(&id));
    assert_eq!(asked.answer, None);
    let old: hallkeep_store::Result<()> = Err(ProvisioningFailure::QuestionOld.into());
    assert_eq!(world.yes_to(&[&asked]).await, old);
}

/// Refusal R40. A yes is to what was read. An account that has changed since, before the yes or after it, is asked about
/// anew, and nothing is written in it.
#[tokio::test]
async fn a_yes_by_name_is_none_to_what_came_since() {
    let old = || Err(ProvisioningFailure::QuestionOld.into());
    for account in [from_elsewhere(), with_an_office()] {
        let peer = StandIn::new(STRICT);
        let (world, id) = World::waiting(&STRICT, &peer, account).await;
        let asked = world.asked_of("member").await;
        let more = json!({ "emails": [{ "value": ROBIN }, { "value": "desk@example.com" }] });
        peer.alter(&id, more).await;
        world.wants().await;
        world.hours(&peer).await;
        assert_eq!(world.yes_to(&[&asked]).await, old());

        let now = world.asked_of("member").await;
        assert_ne!(now.read, asked.read);
        world.yes_to(&[&now]).await.unwrap();
        // The same yes counts once.
        assert_eq!(world.yes_to(&[&now]).await, old());
        let more = json!({ "emails": [{ "value": ROBIN }, { "value": "third@example.com" }] });
        peer.alter(&id, more).await;
        let before = one(&peer, &id).await;
        world.hours(&peer).await;
        assert_eq!(one(&peer, &id).await, before);
        assert!(world.asked_of("member").await.answer.is_some());
    }
}

/// Refusal R40. An account that has the address of somebody else here is answered by itself, and what is not alike is not
/// answered at once.
#[tokio::test]
async fn one_yes_is_for_what_is_alike() {
    let one_by_one = || Err(ProvisioningFailure::OneByOne.into());
    let peer = StandIn::new(STRICT);
    let world = World::before(&STRICT).await;
    peer.put_there(from_elsewhere()).await;
    let mut admins = there("admin-a@example.com");
    admins["emails"] =
        json!([{ "value": "admin-a@example.com" }, { "value": "office@example.com" }]);
    peer.put_there(admins).await;
    let mut shareds = there("shared@example.com");
    shareds["emails"] = json!([{ "value": "shared@example.com" }, { "value": "desk@example.com" }]);
    peer.put_there(shareds).await;
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    world.works(&peer).await;
    let robins = world.asked_of("member").await;
    let admins = world.asked_of("admin").await;
    let shareds = world.asked_of("shared").await;
    let before = peer.all().await;
    assert_eq!(world.yes_to(&[&robins, &admins]).await, one_by_one());
    let many = vec![&robins; 101];
    assert_eq!(world.yes_to(&many).await, one_by_one());
    let old: hallkeep_store::Result<()> = Err(ProvisioningFailure::QuestionOld.into());
    assert_eq!(world.yes_to(&[]).await, old);
    // With the question of somebody else.
    let mixed = Waiting {
        read: admins.read,
        ..shareds.clone()
    };
    assert_eq!(world.yes_to(&[&mixed]).await, old);
    // One of two does not wait, so the other gets no yes either.
    let mut nobodys = shareds.clone();
    nobodys.member.id = hallkeep_core::MembershipId::new();
    assert_eq!(world.yes_to(&[&shareds, &nobodys]).await, old);

    // Office is the address of somebody here by now.
    let names = "UPDATE app_accounts k SET waits = jsonb_set(waits, '{step,change,strange,0,of}',
            jsonb_build_array(jsonb_build_object('member', gen_random_uuid())))
        FROM memberships m WHERE m.id = k.membership_id AND m.name = 'admin'";
    world.run(names).await;
    let named = world.asked_of("admin").await;
    assert!(named.is_alone);
    assert_eq!(world.yes_to(&[&named, &shareds]).await, one_by_one());
    world.hours(&peer).await;
    assert_eq!(peer.all().await, before);

    world.wants().await;
    world.hours(&peer).await;
    let admins = world.asked_of("admin").await;
    let shareds = world.asked_of("shared").await;
    assert_eq!(world.yes_to(&[&admins, &shareds]).await, Ok(()));
    let log =
        "SELECT string_agg(details -> 'member' ->> 'name' || ' ' || (details ->> 'answer'), ', '
        ORDER BY details -> 'member' ->> 'name') FROM audit_log WHERE kind = 'account_answered'";
    assert_eq!(world.value(log).await, "admin theirs, shared theirs");
    world.hours(&peer).await;
    let who: Vec<_> = world.asked().await;
    assert_eq!(who.len(), 1);
    assert_eq!(who[0].member.name, "member");
}

/// The address of an office goes from one to the other, and with it the account in the app that has it.
async fn office_goes_to_the_admin(world: &World, peer: &StandIn) -> String {
    world.wants().await;
    world.hours(peer).await;
    let kept = "SELECT account_id FROM app_accounts k JOIN memberships m ON m.id = k.membership_id
        WHERE m.name = 'member'";
    let id = world.value(kept).await;
    // Whatever the admin had there is gone.
    for one in peer.all().await {
        if one["emails"].to_string().contains("admin-a@") {
            peer.removes(one["id"].as_str().unwrap());
        }
    }
    world
        .run(
            "SET session_replication_role = replica;
            UPDATE person_emails SET address = 'robin@example.com' WHERE address = 'member-a@example.com';
            UPDATE person_emails SET address = 'member-a@example.com' WHERE address = 'admin-a@example.com';
            UPDATE memberships SET address = 'robin@example.com' WHERE name = 'member';
            UPDATE memberships SET address = 'member-a@example.com' WHERE name = 'admin';
            UPDATE app_accounts k SET account_id = NULL, known_as = '{}' FROM memberships m
                WHERE m.id = k.membership_id AND m.name = 'admin'",
        )
        .await;
    id
}

/// Refusal R40. An account that is known as Robin's has the address of somebody else here now. It is theirs only after a
/// yes that names both. Robin has it no more after that, and gets another one while Robin still works here. That is so
/// whichever answer of the app is lost, and nobody has two.
#[tokio::test]
async fn an_account_goes_to_somebody_else_by_a_yes_that_names_both() {
    for quirks in [STRICT, KEEPS_NO_ID, LIKE_SLACK] {
        for is_gone in [false, true] {
            let mut at = 0;
            loop {
                let what = format!("{:?} {is_gone} {at}", quirks.external_ids);
                let peer = StandIn::new(quirks);
                let world = World::new(peer_ways(&quirks)).await;
                let id = office_goes_to_the_admin(&world, &peer).await;
                if is_gone {
                    world.loses(Loses::Organization).await;
                }
                world
                    .run(
                        "UPDATE app_accounts k SET wanted = wanted + 1 FROM memberships m
                        WHERE m.id = k.membership_id AND m.name = 'admin'",
                    )
                    .await;
                world.looks().await;
                world.does_kind(&peer, "find_accounts").await;
                // Only the admin is looked at, before anything is done about Robin.
                let robins = "DELETE FROM jobs j USING memberships m
                    WHERE m.id = j.membership_id AND m.name <> 'admin'";
                world.run(robins).await;
                world.does_kind(&peer, "settle_account").await;
                let before = one(&peer, &id).await;
                let asked = world.asked_of("admin").await;
                assert_eq!(asked.answer, Some(YesTo::HandOver), "{what} {asked:?}");
                assert!(asked.is_alone);
                assert_eq!(before["id"], id.as_str());

                world.yes_to(&[&asked]).await.unwrap();
                world.does_kind(&peer, "find_accounts").await;
                world.run(robins).await;
                let unheard = Unheard {
                    peer: &peer,
                    at,
                    asked: AtomicUsize::new(0),
                };
                world.does_kind(&unheard, "settle_account").await;
                world.wants().await;
                world.hours(&peer).await;
                let whose = "SELECT string_agg(m.name, ' ') FROM app_accounts k
                    JOIN memberships m ON m.id = k.membership_id WHERE k.account_id = '{id}'";
                let whose = world.value(&whose.replace("{id}", &id)).await;
                assert_eq!(whose, "admin", "{what}");
                assert!(is_open(&peer, &id).await, "{what}");
                let of = |address: &'static str| {
                    let peer = &peer;
                    async move {
                        let all = peer.all().await;
                        let has = |one: &&Value| one["emails"].to_string().contains(address);
                        all.iter().filter(has).count()
                    }
                };
                assert_eq!(of("member-a@example.com").await, 1, "{what}");
                // Where Robin's id stays in that account for good, a second one with it would be taken for the first.
                let is_stuck = !is_gone && quirks.external_ids == ExternalIds::KeptAsMade;
                let has_one = usize::from(!is_gone && !is_stuck);
                assert_eq!(of("robin@example.com").await, has_one, "{what}");
                let waits = world.waits().await;
                assert_eq!(waits.len(), usize::from(is_stuck), "{what} {waits:?}");
                if is_stuck {
                    let waits = world.robins().await.unwrap();
                    let admins = matches!(waits.step(), Some(Step::Unclear(Unclear::SomebodyElses {
                        who, account
                    })) if *who == world.fixture.a.admin.membership.into() && account.id.as_str() == id);
                    assert!(admins, "{what} {waits:?}");
                }
                let log = "SELECT details ->> 'answer' || ' ' || (details -> 'had_by' ->> 'name')
                    FROM audit_log WHERE kind = 'account_answered'";
                assert_eq!(world.value(log).await, "hand_over member");
                if unheard.asked.load(Ordering::Relaxed) <= at {
                    assert!(at > 2, "{what}");
                    break;
                }
                at += 1;
            }
        }
    }
}

/// Has only the admin looked at, before anything is done about Robin.
async fn looks_at_the_admin(world: &World, sends: &impl Sends) {
    let wants = "UPDATE app_accounts k SET wanted = wanted + 1 FROM memberships m
        WHERE m.id = k.membership_id AND m.name = 'admin'";
    world.run(wants).await;
    world.looks().await;
    world.does_kind(sends, "find_accounts").await;
    let others = "DELETE FROM jobs j USING memberships m
        WHERE m.id = j.membership_id AND m.name <> 'admin'";
    world.run(others).await;
    world.does_kind(sends, "settle_account").await;
}

/// Refusal R40. The yes that names both is to the account as it was read, for a day, and between two whom an address tells
/// apart. Otherwise nothing is done with the account for the other one, and it goes on being Robin's.
#[tokio::test]
async fn a_yes_that_names_both_is_none_when_anything_is_different() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Since {
        AnotherAddress,
        OneAddress,
        OneAddressBefore,
        RunOut,
    }
    let one_address =
        "UPDATE memberships SET address = 'member-a@example.com' WHERE name = 'member'";
    for quirks in [STRICT, KEEPS_NO_ID] {
        for since in [
            Since::AnotherAddress,
            Since::OneAddress,
            Since::OneAddressBefore,
            Since::RunOut,
        ] {
            let what = format!("{:?} {since:?}", quirks.external_ids);
            let peer = StandIn::new(quirks);
            let world = World::new(peer_ways(&quirks)).await;
            let id = office_goes_to_the_admin(&world, &peer).await;
            if since == Since::OneAddressBefore {
                world.run(one_address).await;
            }
            looks_at_the_admin(&world, &peer).await;
            let asked = world.asked_of("admin").await;
            if since == Since::OneAddressBefore {
                // It is put right here first.
                assert_eq!(asked.answer, None, "{what}");
                let old: hallkeep_store::Result<()> = Err(ProvisioningFailure::QuestionOld.into());
                assert_eq!(world.yes_to(&[&asked]).await, old, "{what}");
                continue;
            }
            world.yes_to(&[&asked]).await.unwrap();
            match since {
                Since::AnotherAddress => {
                    let emails =
                        json!({ "emails": [{ "value": ROBIN }, { "value": "desk@example.com" }] });
                    peer.alter(&id, emails).await;
                }
                Since::OneAddress => world.run(one_address).await,
                Since::OneAddressBefore | Since::RunOut => {
                    let over =
                        "UPDATE app_accounts SET waits = jsonb_set(waits, '{agreed,until}', '1')
                        WHERE waits ? 'agreed'";
                    world.run(over).await;
                }
            }
            let before = one(&peer, &id).await;
            if since == Since::RunOut {
                // Robin leaves, and nothing keeps the account open any more. Where only its addresses say whose it is,
                // that is asked first.
                world.loses(Loses::Organization).await;
                world.does_kind(&peer, "find_accounts").await;
                world.does_kind(&peer, "close_account").await;
                let is_closed = !is_open(&peer, &id).await;
                assert_eq!(
                    is_closed,
                    quirks.external_ids == ExternalIds::Kept,
                    "{what}"
                );
                assert_eq!(world.robins().await.is_none(), is_closed, "{what}");
            } else {
                looks_at_the_admin(&world, &peer).await;
                assert_eq!(one(&peer, &id).await, before, "{what}");
                assert!(
                    world
                        .asked()
                        .await
                        .iter()
                        .any(|one| one.member.name == "admin")
                );
            }
            let whose = format!(
                "SELECT m.name FROM app_accounts k JOIN memberships m ON m.id = k.membership_id
                WHERE k.account_id = '{id}'"
            );
            assert_eq!(world.value(&whose).await, "member", "{what}");
        }
    }
}

/// Refusal R40. While Robin is being closed out of the app, the account becomes somebody else's: by a yes that names both,
/// or because it is known as theirs by now. From then on nothing closes it for Robin, whatever was said before, and
/// however far that has got.
#[tokio::test]
async fn an_account_that_becomes_anothers_meanwhile_is_not_closed_for_robin() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum By {
        Yes,
        Known,
    }
    for (quirks, by) in [
        (STRICT, By::Yes),
        (STRICT, By::Known),
        (KEEPS_NO_ID, By::Known),
    ] {
        for closing in [Closes::Deactivate, Closes::Delete] {
            let mut at = 0;
            loop {
                let what = format!("{:?} {by:?} {closing:?} {at}", quirks.external_ids);
                let peer = StandIn::new(quirks);
                let (world, id) = if by == By::Yes {
                    let world = World::new(peer_ways(&quirks)).await;
                    let id = office_goes_to_the_admin(&world, &peer).await;
                    world.closing(closing).await;
                    looks_at_the_admin(&world, &peer).await;
                    (world, id)
                } else {
                    let world = World::before(&quirks).await;
                    world.closing(closing).await;
                    let id = peer.put_there(there(ROBIN)).await;
                    let preview = world.reads(&peer).await;
                    world.agrees(preview, Part::Usual).await;
                    (world, id)
                };
                let store = world.store();
                let (owner, app) = (world.fixture.a.organization, world.fixture.a.app);
                let admin = world.fixture.a.admin.membership;
                world.loses(Loses::Organization).await;
                world.does_kind(&peer, "find_accounts").await;
                let (did, is_written) = (AtomicBool::new(false), AtomicBool::new(false));
                // Only before a question it can still be stopped, and only until something is written.
                let becomes = Way::new(&peer, async |asked, method| {
                    let wrote = is_written.fetch_or(method != Method::Get, Ordering::Relaxed);
                    if asked != at || method != Method::Get || wrote {
                        return None;
                    }
                    did.store(true, Ordering::Relaxed);
                    if by == By::Yes {
                        let asked = world.asked_of("admin").await;
                        assert_eq!(asked.answer, Some(YesTo::HandOver));
                        world.yes_to(&[&asked]).await.unwrap();
                    } else {
                        let is = store.to_settle(owner, app, admin).await.unwrap().unwrap();
                        let found = Found::There(&id);
                        assert!(store.keep_found(owner, app, &is, found).await.unwrap());
                    }
                    None
                });
                world.does_kind(&becomes, "close_account").await;
                if did.load(Ordering::Relaxed) {
                    assert!(is_open(&peer, &id).await, "{what}");
                    world.hours(&peer).await;
                    assert!(is_open(&peer, &id).await, "{what}");
                    assert_eq!(world.robins().await, None, "{what}");
                } else {
                    assert!(at > 1, "{what}");
                    break;
                }
                at += 1;
            }
        }
    }
}

/// Refusal R40. An account with the id of somebody who has left, of whom nothing is kept for this app, goes to nobody along
/// with others. A yes that names them gives it to Robin.
#[tokio::test]
async fn the_account_of_somebody_who_left_is_given_alone() {
    let peer = StandIn::new(STRICT);
    let world = World::before(&STRICT).await;
    world.fixture.write_who_left().await;
    let left = world.fixture.a.ended.membership;
    let mut account = there(ROBIN);
    account["externalId"] = json!(left.as_uuid().to_string());
    let id = peer.put_there(account).await;
    let mut second = there("admin-a@example.com");
    second["externalId"] = json!("elsewhere-9");
    peer.put_there(second).await;
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    world.works(&peer).await;

    let (robins, other) = (
        world.asked_of("member").await,
        world.asked_of("admin").await,
    );
    assert_eq!(
        (robins.answer, other.answer),
        (other.answer, Some(YesTo::TakeOver))
    );
    assert_eq!(robins.had_by.as_ref().map(|had| had.id), Some(left));
    let alone: hallkeep_store::Result<()> = Err(ProvisioningFailure::OneByOne.into());
    assert_eq!(world.yes_to(&[&robins, &other]).await, alone);
    world.yes_to(&[&robins]).await.unwrap();
    world.hours(&peer).await;
    let robin = world.robin().membership.as_uuid().to_string();
    assert_eq!(one(&peer, &id).await["externalId"], robin.as_str());
    assert_eq!(world.robins().await, None);
}

/// Refusal R40. Robin has left, and nothing in the account that is known as Robin's says so any more: it has the address of
/// the admin. A yes to a whole preview leaves it alone, and one by name says whom it is taken from.
#[tokio::test]
async fn what_was_a_leavers_goes_to_nobody_by_a_yes_to_the_whole() {
    let peer = StandIn::new(KEEPS_NO_ID);
    let world = World::new(peer_ways(&KEEPS_NO_ID)).await;
    world.wants().await;
    world.hours(&peer).await;
    let admins = "admin-a@example.com";
    let id = id_of(&peer, ROBIN).await;
    peer.removes(&id_of(&peer, admins).await);
    let is_the_admins =
        json!({ "userName": admins, "displayName": "admin", "emails": [{ "value": admins }] });
    peer.alter(&id, is_the_admins).await;
    let forget = "UPDATE app_accounts k SET account_id = NULL, known_as = '{}' FROM memberships m
        WHERE m.id = k.membership_id AND m.name = 'admin'";
    world.run(forget).await;
    // Not from the app alone: whoever is still here is asked about by their address.
    let robin = world.robin().membership;
    let left = end_membership(world.store(), &world.by, robin);
    left.await.unwrap();
    world.hours(&peer).await;
    let whose = async || {
        let sql = format!(
            "SELECT string_agg(m.name, ' ') FROM app_accounts k
            JOIN memberships m ON m.id = k.membership_id WHERE k.account_id = '{id}'"
        );
        world.value(&sql).await
    };

    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    world.works(&peer).await;
    world.hours(&peer).await;
    assert_eq!(whose().await, "member");
    let asked = world.asked_of("admin").await;
    assert_eq!(
        (asked.answer, asked.is_alone),
        (Some(YesTo::HandOver), true)
    );
    assert_eq!(asked.had_by.as_ref().unwrap().name, "member");
    world.yes_to(&[&asked]).await.unwrap();
    world.hours(&peer).await;
    assert_eq!(whose().await, "admin");
    assert!(is_open(&peer, &id).await);
}

/// Refusal R40. The owner has left, and nothing is known here of an account of theirs. One in the app has their id from
/// here and the address of the admin. Whoever is asked about it is told whose it was, and the admin alone cannot say yes,
/// also where the app is said to keep no ids.
#[tokio::test]
async fn an_id_in_an_account_names_whoever_has_left() {
    for external_ids in [ExternalIds::Kept, ExternalIds::NotKept] {
        let peer = StandIn::new(STRICT);
        let world = World::before(&STRICT).await;
        let a = &world.fixture.a;
        let robin = world.robin().membership;
        let owns = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, id, '{}' FROM memberships WHERE id IN ('{robin}', '{}')",
            a.roles.owner, a.shared.membership
        );
        world.run(&owns).await;
        let operator = Acting::operator(a.organization);
        let left = end_membership(world.store(), &operator, robin);
        left.await.unwrap();
        let mut account = there("admin-a@example.com");
        account["externalId"] = json!(robin.as_uuid().to_string().to_uppercase());
        let id = peer.put_there(account).await;
        let ways = Ways {
            external_ids,
            ..peer_ways(&STRICT)
        };
        let change = ConnectionChange {
            ways: Some(ways),
            ..ConnectionChange::default()
        };
        world.connect(change).await;

        let preview = world.reads(&peer).await;
        world.agrees(preview, Part::Usual).await;
        world.works(&peer).await;
        world.hours(&peer).await;
        let asked = world.asked_of("admin").await;
        assert_eq!(asked.had_by.as_ref().unwrap().name, "member");
        let refused = hallkeep_core::NotAllowed::AboveOwnRole;
        let said = world.yes_to(&[&asked]).await;
        assert_eq!(said, Err(refused.into()), "{external_ids:?}");
        let (app, whom) = (world.app(), [(asked.member.id, asked.read)]);
        let said = world
            .store()
            .agree_to_accounts(&operator, &app, &whom, now());
        said.await.unwrap();
        world.hours(&peer).await;
        let has = "SELECT string_agg(m.name || ' ' || k.account_id, ', ') FROM app_accounts k
            JOIN memberships m ON m.id = k.membership_id WHERE m.name IN ('member', 'admin')";
        assert_eq!(world.value(has).await, format!("admin {id}"));
        // It is over with that.
        world.wants().await;
        world.hours(&peer).await;
        let waits = "SELECT count(*) FROM app_accounts WHERE waits IS NOT NULL";
        assert_eq!(world.value(waits).await, "0", "{external_ids:?}");
        assert!(is_open(&peer, &id).await);
    }
}

/// How the admin has an app forget what is known of its accounts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Anew {
    Disconnected,
    AtAnotherHost,
}

/// Refusal R40. The owner has left, and their account looks like the admin's by now. The admin connects the app anew, by
/// which nothing is known of any account. Whose this one was is known all the same, so it takes an owner's word.
#[tokio::test]
async fn whose_an_account_was_outlives_the_connection() {
    for (quirks, how) in [
        (KEEPS_NO_ID, Anew::Disconnected),
        (STRICT, Anew::Disconnected),
        (KEEPS_NO_ID, Anew::AtAnotherHost),
    ] {
        let what = format!("{:?} {how:?}", quirks.external_ids);
        let peer = StandIn::new(quirks);
        let world = World::new(peer_ways(&quirks)).await;
        let a = &world.fixture.a;
        let robin = world.robin().membership;
        let owns = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, id, '{}' FROM memberships WHERE id IN ('{robin}', '{}')",
            a.roles.owner, a.shared.membership
        );
        world.run(&owns).await;
        world.wants().await;
        world.hours(&peer).await;
        let admins = "admin-a@example.com";
        let id = id_of(&peer, ROBIN).await;
        peer.removes(&id_of(&peer, admins).await);
        let is_the_admins = json!({ "userName": admins, "displayName": "admin",
            "externalId": null, "emails": [{ "value": admins }] });
        peer.alter(&id, is_the_admins).await;
        let operator = Acting::operator(a.organization);
        let left = end_membership(world.store(), &operator, robin);
        left.await.unwrap();
        world.run("DELETE FROM jobs").await;

        let anew = async || {
            let (app, store) = (world.app(), world.store());
            if how == Anew::Disconnected {
                let gone = store.remove_provisioning(&world.by, &app, None).await;
                gone.unwrap();
            } else {
                let other = "https://other.example.com/scim/v2".to_owned();
                let to_another = ConnectionChange {
                    address: Some(other),
                    ..world.token()
                };
                world.connect(to_another).await;
            }
            let back = ConnectionChange {
                address: Some(peer.address()),
                ways: Some(peer_ways(&quirks)),
                ..world.token()
            };
            world.connect(back).await;
            let known = "SELECT count(*) FROM app_accounts";
            assert_eq!(world.value(known).await, "0", "{what}");
            let preview = world.reads(&peer).await;
            world.agrees(preview, Part::Usual).await;
            world.works(&peer).await;
            world.hours(&peer).await;
        };
        anew().await;
        let (asked, leavers): (Vec<_>, Vec<_>) = world
            .asked()
            .await
            .into_iter()
            .partition(|one| one.member.name == "admin");
        assert_eq!(asked.len(), 1, "{what} {asked:?}");
        // That it is open is said of whoever left as well, with the admin's name where a yes would close it.
        for one in &leavers {
            assert_eq!(one.member.name, "member", "{what}");
            let names_the_admin = one.others.iter().any(|one| one.name == "admin");
            assert!(one.answer.is_none() || names_the_admin, "{what} {one:?}");
        }
        assert_eq!(asked[0].had_by.as_ref().unwrap().name, "member", "{what}");
        let refused = hallkeep_core::NotAllowed::AboveOwnRole;
        assert_eq!(world.yes_to(&[&asked[0]]).await, Err(refused.into()));
        let (app, whom) = (world.app(), [(asked[0].member.id, asked[0].read)]);
        let said = world
            .store()
            .agree_to_accounts(&operator, &app, &whom, now());
        said.await.unwrap();
        world.hours(&peer).await;
        let has = "SELECT string_agg(m.name || ' ' || k.account_id, ', ') FROM app_accounts k
            JOIN memberships m ON m.id = k.membership_id WHERE m.name IN ('member', 'admin')";
        assert_eq!(world.value(has).await, format!("admin {id}"), "{what}");
        // By that yes it was never Robin's again, whatever is forgotten after it.
        anew().await;
        assert_eq!(world.asked().await, [], "{what}");
        assert_eq!(world.value(has).await, format!("admin {id}"), "{what}");
    }
}

/// Refusal R40. Somebody says that the account with Robin's address is not Robin's. Nothing is done with it, no other one is
/// made beside it, and nobody is asked about it night after night. Once it has another address, Robin gets one of their own,
/// and that one alone is closed when Robin leaves.
#[tokio::test]
async fn an_account_that_is_not_theirs_is_left_alone_and_nobody_is_asked_again() {
    for quirks in [STRICT, LIKE_SLACK, KEEPS_NO_ID] {
        let what = format!("{:?}", quirks.external_ids);
        let peer = StandIn::new(quirks);
        let (world, id) = World::waiting(&quirks, &peer, with_an_office()).await;
        let before = one(&peer, &id).await;
        let (many, writes) = (peer.all().await.len(), peer.writes());
        let asked = world.asked_of("member").await;
        assert!(asked.names_one, "{what}");
        world.run("UPDATE provisioning SET puts_right = true").await;
        world.is_not_theirs(&asked).await.unwrap();
        for _ in 0..2 {
            world.hours(&peer).await;
            assert_eq!(world.robins().await, None, "{what}");
            world.is_a_day_later().await;
            world.is_night(&peer).await;
        }
        assert_eq!(
            (peer.writes(), peer.all().await.len()),
            (writes, many),
            "{what}"
        );
        let preview = world.reads(&peer).await;
        let lines = world.lines(preview).await;
        let of_robin =
            |line: &&ShownLine| line.member.as_ref().is_some_and(|one| one.name == "member");
        let line = lines.iter().find(of_robin).unwrap();
        assert_eq!(line.kind, Kind::AddressTaken, "{what}");
        assert!(line.step.as_ref().unwrap().contains(&id), "{what}");

        let other = json!({ "userName": "front@example.com", "emails": [{ "value": "front@example.com" }] });
        peer.alter(&id, other.clone()).await;
        world.is_a_day_later().await;
        world.is_night(&peer).await;
        world.hours(&peer).await;
        let robins = id_of(&peer, ROBIN).await;
        assert_ne!(robins, id, "{what}");
        assert_eq!(peer.all().await.len(), many + 1, "{what}");
        world.loses(Loses::Organization).await;
        world.hours(&peer).await;
        assert!(!is_open(&peer, &robins).await, "{what}");
        let mut now = one(&peer, &id).await;
        for (name, value) in other.as_object().unwrap() {
            assert_eq!(now[name.as_str()], *value, "{what}");
            now[name.as_str()] = before[name.as_str()].clone();
        }
        assert_eq!(now, before, "{what}");
    }
}

/// Refusal R40. A yes to the deletions of a preview is to what somebody read before it was said that one of the accounts is
/// not theirs. That one stays, and what was said of it too.
#[tokio::test]
async fn a_preview_from_before_deletes_no_account_that_is_not_theirs() {
    for quirks in [STRICT, KEEPS_NO_ID] {
        let (peer, world, robins) = deletes_by_a_yes(&quirks).await;
        let preview = world.reads(&peer).await;
        world.agrees(preview, Part::Usual).await;
        let asked = world.asked_of("member").await;
        assert_eq!(asked.answer, Some(YesTo::Delete));
        world.is_not_theirs(&asked).await.unwrap();
        let said = world.says_yes(preview, Part::Deletions).await;
        assert_eq!(said, Err(ProvisioningFailure::PreviewOld.into()));
        world.hours(&peer).await;
        assert!(is_open(&peer, &robins).await, "{:?}", quirks.external_ids);
        let kept = "SELECT count(*) FROM app_accounts WHERE not_theirs <> '[]'";
        assert_eq!(world.value(kept).await, "1", "{:?}", quirks.external_ids);
        // The next one knows it.
        let preview = world.reads(&peer).await;
        world.agrees(preview, Part::Usual).await;
        world.hours(&peer).await;
        assert!(is_open(&peer, &robins).await, "{:?}", quirks.external_ids);
    }
}

/// An app that deletes the account of Robin, who has left, only by a yes, since it did not turn it off after another one.
async fn deletes_by_a_yes(quirks: &Quirks) -> (StandIn, World, String) {
    let peer = StandIn::new(*quirks);
    let world = World::new(peer_ways(quirks)).await;
    world.closing(Closes::Delete).await;
    world.works(&peer).await;
    let robins = id_of(&peer, ROBIN).await;
    world.said_whose(false).await;
    world.loses(Loses::Organization).await;
    world.hours(&peer).await;
    let asked = world.asked_of("member").await;
    world.yes_to(&[&asked]).await.unwrap();
    let refuses = Way::new(&peer, async |_, method| {
        if method == Method::Get {
            None
        } else {
            says(400)
        }
    });
    world.hours(&refuses).await;
    world.said_whose(true).await;
    world.wants().await;
    world.hours(&peer).await;
    (peer, world, robins)
}

/// How somebody says that accounts are deleted.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Says {
    ByName,
    ToAPreview,
    WhoseTheWorkspaceIs,
}

/// Refusal R40. An account that waits to be deleted is somebody else's in the app by now, and the yes comes right after that. It
/// was to the account as it was read, so this one stays, whether our id for whoever left is still in it or not.
#[tokio::test]
async fn an_account_that_went_to_somebody_else_right_before_a_yes_is_not_deleted() {
    let admins = "admin-a@example.com";
    for quirks in [STRICT, KEEPS_NO_ID] {
        for how in [Says::ByName, Says::ToAPreview, Says::WhoseTheWorkspaceIs] {
            // Nothing happens to it, or it goes to somebody else with our id for Robin in it, or without.
            for goes in [None, Some(true), Some(false)] {
                let (peer, world, robins) = if how == Says::WhoseTheWorkspaceIs {
                    let peer = StandIn::new(quirks);
                    let world = World::new(peer_ways(&quirks)).await;
                    world.closing(Closes::Delete).await;
                    world.works(&peer).await;
                    let robins = id_of(&peer, ROBIN).await;
                    world.said_whose(false).await;
                    world.loses(Loses::Organization).await;
                    world.hours(&peer).await;
                    (peer, world, robins)
                } else {
                    deletes_by_a_yes(&quirks).await
                };
                let asked = world.asked_of("member").await;
                let mut preview = None;
                if how == Says::ToAPreview {
                    let read = world.reads(&peer).await;
                    world.agrees(read, Part::Usual).await;
                    preview = Some(read);
                }
                let delete = (how != Says::WhoseTheWorkspaceIs).then_some(YesTo::Delete);
                assert_eq!(asked.answer, delete.or(Some(YesTo::TurnOff)), "{how:?}");
                if let Some(keeps_id) = goes {
                    peer.removes(&id_of(&peer, admins).await);
                    let mut to = json!({ "userName": admins, "emails": [{ "value": admins }] });
                    if !keeps_id {
                        to["externalId"] = Value::Null;
                    }
                    peer.alter(&robins, to).await;
                }
                match how {
                    Says::ByName => world.yes_to(&[&asked]).await.unwrap(),
                    Says::ToAPreview => world.agrees(preview.unwrap(), Part::Deletions).await,
                    Says::WhoseTheWorkspaceIs => world.said_whose(true).await,
                }
                world.wants().await;
                world.hours(&peer).await;
                world.is_a_day_later().await;
                world.is_night(&peer).await;
                world.hours(&peer).await;
                let all = peer.all().await;
                let is_there = all.iter().any(|one| one["id"] == robins.as_str());
                let case = format!("{:?} {how:?} {goes:?}", quirks.external_ids);
                assert_eq!(is_there, goes.is_some(), "{case}");
                // Whoever left is asked about once more, as it is by now.
                let is_asked = world
                    .asked()
                    .await
                    .iter()
                    .any(|one| one.member.name == "member");
                assert_eq!(is_asked, goes.is_some(), "{case}");
            }
        }
    }
}

/// Refusal R40. The same when it goes to somebody else after the yes, before any request that carries it out: whatever the app
/// shows at the last read before it is deleted counts.
#[tokio::test]
async fn an_account_that_went_to_somebody_else_after_a_yes_is_not_deleted() {
    let admins = "admin-a@example.com";
    for quirks in [STRICT, KEEPS_NO_ID] {
        for at in 0.. {
            let (peer, world, robins) = deletes_by_a_yes(&quirks).await;
            let asked = world.asked_of("member").await;
            assert_eq!(asked.answer, Some(YesTo::Delete));
            world.yes_to(&[&asked]).await.unwrap();
            let own = id_of(&peer, admins).await;
            let sent = std::sync::Mutex::new(Vec::new());
            let way = Way::new(&peer, async |n, method: Method| {
                sent.lock().unwrap().push(method);
                if n == at {
                    peer.removes(&own);
                    let to = json!({ "userName": admins, "emails": [{ "value": admins }] });
                    peer.alter(&robins, to).await;
                }
                None
            });
            world.hours(&way).await;
            let sent = sent.into_inner().unwrap();
            let deleted = sent.iter().position(|method| *method == Method::Delete);
            let until = deleted.unwrap_or(sent.len());
            let is_read = sent[at..until].contains(&Method::Get);
            let all = peer.all().await;
            let is_there = all.iter().any(|one| one["id"] == robins.as_str());
            assert_eq!(is_there, is_read, "{:?} {at} {sent:?}", quirks.external_ids);
            let is_asked = world
                .asked()
                .await
                .iter()
                .any(|one| one.member.name == "member");
            assert_eq!(is_asked, is_read, "{:?} {at}", quirks.external_ids);
            if deleted.is_some() {
                // Nobody has read it any more.
                assert!(at > 1 && at == until);
                break;
            }
        }
    }
}

/// Refusal R40. The word of an admin on whose the workspace is goes for no account of an owner, about which a person is asked as
/// before. An owner's does.
#[tokio::test]
async fn an_admins_word_on_a_workspace_closes_no_account_of_an_owner() {
    for closing in [Closes::Delete, Closes::Deactivate] {
        let peer = StandIn::new(STRICT);
        let world = World::new(peer_ways(&STRICT)).await;
        world.closing(closing).await;
        world.works(&peer).await;
        let robins = id_of(&peer, ROBIN).await;
        let a = &world.fixture.a;
        let owner = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{0}', '{1}', '{3}'), ('{0}', '{2}', '{3}')",
            a.organization, a.member.membership, a.admin.membership, a.roles.owner
        );
        world.run(&owner).await;
        world.said_whose(false).await;
        let by = Acting::operator(a.organization);
        let left = end_membership(world.store(), &by, a.member.membership);
        left.await.unwrap();
        world.hours(&peer).await;
        world
            .run("UPDATE provisioning SET own_workspace = true, said_by_owner = false")
            .await;
        for _ in 0..2 {
            world.wants().await;
            world.hours(&peer).await;
            assert!(is_open(&peer, &robins).await, "{closing:?}");
            let asked = world.asked_of("member").await;
            assert_eq!(asked.answer, Some(YesTo::TurnOff), "{closing:?}");
            world.is_a_day_later().await;
            world.is_night(&peer).await;
        }
        world.said_whose(true).await;
        world.wants().await;
        world.hours(&peer).await;
        let all = peer.all().await;
        let left = all.iter().find(|one| one["id"] == robins.as_str());
        assert!(
            left.is_none_or(|one| one["active"] == false),
            "{closing:?} {left:?}"
        );
    }
}

/// Refusal R40. The account of whoever left has our id for them, and somebody says that it is not theirs. It is neither
/// turned off nor deleted by that id, also once it is said that the workspace is the organization's alone, and after another
/// night. When it goes to somebody else, a person is asked with the name of whoever had it.
#[tokio::test]
async fn an_account_that_is_not_theirs_is_not_closed_when_they_leave() {
    for (quirks, closing) in [(STRICT, Closes::Delete), (KEEPS_NO_ID, Closes::Deactivate)] {
        let peer = StandIn::new(quirks);
        let world = World::new(peer_ways(&quirks)).await;
        world.closing(closing).await;
        world.works(&peer).await;
        let robins = id_of(&peer, ROBIN).await;
        world.said_whose(false).await;
        world.loses(Loses::Organization).await;
        world.hours(&peer).await;
        let (before, writes) = (one(&peer, &robins).await, peer.writes());
        let asked = world.asked_of("member").await;
        world.is_not_theirs(&asked).await.unwrap();
        world.said_whose(true).await;
        for _ in 0..2 {
            world.hours(&peer).await;
            assert_eq!(world.robins().await, None, "{closing:?}");
            world.is_a_day_later().await;
            world.is_night(&peer).await;
        }
        assert_eq!(peer.writes(), writes, "{closing:?}");
        assert_eq!(one(&peer, &robins).await, before, "{closing:?}");

        let admins = "admin-a@example.com";
        peer.removes(&id_of(&peer, admins).await);
        let to = json!({ "userName": admins, "emails": [{ "value": admins }] });
        peer.alter(&robins, to).await;
        world.wants().await;
        world.hours(&peer).await;
        let asked = world.asked_of("admin").await;
        assert_eq!(asked.had_by.unwrap().name, "member", "{closing:?}");
    }
}

/// Refusal R40. Another address that is written for somebody who is asked about ends the question, and every yes to it:
/// their line is `not_told`, nothing stays being done, and who waited behind them can be answered. Whether the new address
/// is shown elsewhere changes nothing of that (R43).
#[tokio::test]
async fn a_question_is_over_when_another_address_is_written_for_whom_it_was_asked() {
    for (says_yes, elsewhere) in [(false, false), (true, false), (true, true)] {
        let peer = StandIn::new(STRICT);
        let world = World::new(peer_ways(&STRICT)).await;
        world.closing(Closes::Delete).await;
        world.leaves(world.robin()).await;
        world
            .run("DELETE FROM jobs WHERE kind <> 'find_accounts'; DELETE FROM app_accounts")
            .await;
        world.hours(&peer).await;
        // Kim's account has Robin's address as well. Kim leaves, and Robin comes and is asked about it.
        let kims = id_of(&peer, "shared@example.com").await;
        let both = "member-a@example.com";
        let to =
            json!({ "userName": both, "displayName": "shared", "emails": [{ "value": both }] });
        peer.alter(&kims, to).await;
        world.leaves(&world.fixture.a.shared).await;
        world.hours(&peer).await;
        world.comes(world.robin()).await;
        world.hours(&peer).await;
        let asked = world.asked().await;
        let of = |all: &[Waiting], name: &str| {
            let one = all.iter().find(|one| one.member.name == name);
            one.cloned().unwrap()
        };
        assert!(of(&asked, "shared").comes_after);
        if says_yes {
            world.yes_to(&[&of(&asked, "member")]).await.unwrap();
        }

        let robin = world.robin().person.as_uuid();
        if elsewhere {
            world
                .run(&format!(
                    "INSERT INTO person_emails (id, person_id, address, verified_at)
                    VALUES (gen_random_uuid(), '{robin}', 'robin.new@example.com', now())"
                ))
                .await;
        }
        let change = MemberChange {
            address: Some("robin.new@example.com".to_owned()),
            ..MemberChange::default()
        };
        let member = world.robin().membership;
        let written = world
            .store()
            .change_person(&world.by, member, None, &change);
        written.await.unwrap();
        world.hours(&peer).await;

        let line = world.waits_with("member").await;
        assert!(matches!(line, Some(Waits::NotTold { .. })), "{line:?}");
        let read = world.store().provisioning(&world.by, &world.app()).await;
        let read = read.unwrap().unwrap();
        assert_eq!((read.waiting, read.being_done), (1, 0));
        let asked = world.asked().await;
        assert_eq!(of(&asked, "member").answer, None);
        let kim = of(&asked, "shared");
        assert_eq!(
            (kim.comes_after, kim.answer),
            (false, Some(YesTo::Delete)),
            "{says_yes} {elsewhere}"
        );
        assert!(
            peer.all()
                .await
                .iter()
                .any(|one| one["id"] == kims.as_str())
        );
    }
}
