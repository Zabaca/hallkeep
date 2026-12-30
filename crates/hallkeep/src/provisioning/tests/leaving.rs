//! Somebody leaves while a person was asked about an account for them, or has said that it is theirs.

use hallkeep_core::provisioning::{Closing as Closes, Kind, Part, ShownLine};
use hallkeep_core::{AccountState, PreviewId};
use hallkeep_scim::Unclear;

use super::yes::{TWICE, there};
use super::*;

const ROBIN: &str = "member-a@example.com";

/// How somebody loses an app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Loses {
    Group,
    Organization,
}

impl World {
    pub async fn loses(&self, how: Loses) {
        if how == Loses::Group {
            self.leaves(self.robin()).await;
        } else {
            let ended = end_membership(self.store(), &self.by, self.robin().membership).await;
            ended.unwrap();
        }
    }

    pub async fn closing(&self, closing: Closes) {
        let change = ConnectionChange {
            closing: Some(closing),
            ..ConnectionChange::default()
        };
        self.connect(change).await;
    }

    /// Whatever can be done now is done, some hours long.
    pub async fn hours(&self, sends: &impl Sends) {
        for _ in 0..2 {
            // Nobody waits for those who are to be out, whose jobs come first.
            self.looks().await;
            self.does_kind(sends, "find_accounts").await;
            self.later().await;
            self.works(sends).await;
        }
    }

    pub async fn robins(&self) -> Option<Waits> {
        self.waits_with("member").await
    }

    /// Whatever is tried now is given up, since it was for a day.
    async fn day_without_answer(&self, peer: &StandIn) {
        let away = Way::new(peer, async |_, _| says(503));
        self.wants().await;
        self.does_kind(&away, "find_accounts").await;
        for _ in 0..2 {
            self.later().await;
            let old = "UPDATE jobs SET created_at = now() - interval '25 hours'";
            self.run(old).await;
            self.does_kind(&away, "settle_account").await;
        }
        self.later().await;
    }

    /// What the next preview says of Robin.
    async fn shown(&self, peer: &impl Sends) -> (PreviewId, Kind, Option<Step>) {
        let id = self.reads(peer).await;
        let lines = self.lines(id).await;
        let robin = |line: &&ShownLine| {
            let member = line.member.as_ref();
            member.is_some_and(|one| one.id == self.robin().membership)
        };
        let line = lines.iter().find(robin).unwrap();
        let step = line.step.as_deref();
        let step = step.and_then(|step| serde_json::from_str(step).ok());
        (id, line.kind, step)
    }
}

pub async fn is_open(peer: &StandIn, id: &str) -> bool {
    let all = peer.all().await;
    let one = all.iter().find(|one| one["id"] == id);
    one.is_some_and(|one| one["active"] != json!(false))
}

/// Every account that somebody is asked about by this.
fn named(waits: &Waits) -> Vec<String> {
    if let Some(Step::Unclear(Unclear::SeveralAccounts(ids))) = waits.step() {
        return ids.iter().map(|id| id.as_str().to_owned()).collect();
    }
    let account = waits
        .account()
        .into_iter()
        .map(|one| one.id.as_str().to_owned());
    account.collect()
}

/// Refusal R40. A person said yes to Robin's account, and Robin leaves before it is Robin's turn, since the app is away.
/// The account is closed as the app is set to, without another question, and the preview says so.
#[tokio::test]
async fn whoever_leaves_after_a_yes_is_out() {
    for quirks in [STRICT, LIKE_SLACK, KEEPS_NO_ID] {
        for closing in [Closes::Deactivate, Closes::Delete] {
            for how in [Loses::Group, Loses::Organization] {
                let what = format!("{:?} {closing:?} {how:?}", quirks.external_ids);
                let peer = StandIn::new(quirks);
                let world = World::before(&quirks).await;
                world.closing(closing).await;
                let id = peer.put_there(there(ROBIN)).await;
                let preview = world.reads(&peer).await;
                world.agrees(preview, Part::Usual).await;
                let away = Way::new(&peer, async |_, _| says(503));
                world.looks().await;
                world.works(&away).await;
                world.loses(how).await;
                world.run("DELETE FROM silent_lines").await;

                let (_, kind, step) = world.shown(&peer).await;
                let is_right = match closing {
                    Closes::Delete => Kind::DeleteAtOnce,
                    Closes::Deactivate => Kind::TurnOff,
                };
                assert_eq!(kind, is_right, "{what}");
                assert_eq!(step.unwrap().account().unwrap().id.as_str(), id);
                world.hours(&peer).await;
                assert!(!is_open(&peer, &id).await, "{what}");
                assert_eq!(world.robins().await, None, "{what}");
                let known = "SELECT count(*) FROM app_accounts k JOIN memberships m ON m.id = k.membership_id
                    WHERE m.name = 'member' AND k.account_id IS NOT NULL";
                let is_kept = closing == Closes::Deactivate;
                assert_eq!(world.value(known).await, u8::from(is_kept).to_string());
            }
        }
    }
}

/// The app does what this request asks, and nobody hears of it.
pub struct Unheard<'a> {
    pub peer: &'a StandIn,
    pub at: usize,
    pub asked: AtomicUsize,
}

impl Sends for Unheard<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let answer = self.peer.send(request).await;
        if self.asked.fetch_add(1, Ordering::Relaxed) == self.at {
            return Err(NotSent::NoAnswer);
        }
        answer
    }
}

/// Refusal R40. The same when the answer to any request on the way is lost.
#[tokio::test]
async fn whoever_leaves_after_a_yes_is_out_whatever_is_not_heard() {
    for quirks in [STRICT, KEEPS_NO_ID] {
        for closing in [Closes::Deactivate, Closes::Delete] {
            let mut at = 0;
            loop {
                let what = format!("{:?} {closing:?} {at}", quirks.external_ids);
                let peer = StandIn::new(quirks);
                let world = World::before(&quirks).await;
                world.closing(closing).await;
                let id = peer.put_there(there(ROBIN)).await;
                let preview = world.reads(&peer).await;
                world.agrees(preview, Part::Usual).await;
                world.loses(Loses::Organization).await;
                world.does_kind(&peer, "find_accounts").await;
                let unheard = Unheard {
                    peer: &peer,
                    at,
                    asked: AtomicUsize::new(0),
                };
                world.does_kind(&unheard, "close_account").await;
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
}

/// What was asked about an account for Robin, or came of a yes to it, before Robin left.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Asked {
    /// Another address is in it.
    Strange,
    /// The app was away for a day after the yes.
    GivenUp,
    /// The app refused to do it after the yes.
    Refused,
    /// Another system looks after it.
    AnotherId,
    /// The connection was changed after the yes.
    TakenBack,
    /// Two have Robin's address.
    Several,
    /// It was handed on after the yes.
    HandedOn,
    /// It is just as much somebody else's here.
    Peoples,
}

async fn asks(world: &World, peer: &StandIn, quirks: Quirks, asked: Asked) -> Vec<String> {
    let mut account = there(ROBIN);
    if asked == Asked::Strange {
        account["emails"] = json!([{ "value": ROBIN }, { "value": "office@example.com" }]);
    }
    if asked == Asked::Peoples {
        account["emails"] = json!([{ "value": ROBIN }, { "value": "admin-a@example.com" }]);
    }
    if asked == Asked::AnotherId {
        account["externalId"] = json!("elsewhere-7");
    }
    let mut ids = vec![peer.put_there(account.clone()).await];
    if asked == Asked::Several {
        ids.push(peer.put_there(account).await);
        ids.sort();
    }
    let preview = world.reads(peer).await;
    world.agrees(preview, Part::Usual).await;
    match asked {
        Asked::GivenUp => {
            for _ in 0..2 {
                world.day_without_answer(peer).await;
            }
            let waits = world.robins().await;
            assert!(matches!(waits, Some(Waits::GivenUp(_))), "{waits:?}");
        }
        Asked::Refused => {
            let refuses = Way::new(peer, async |_, method| match method {
                Method::Get => None,
                _ => says(403),
            });
            world.looks().await;
            world.works(&refuses).await;
            let waits = world.robins().await;
            assert!(matches!(waits, Some(Waits::Refused(_))), "{waits:?}");
            // Whatever comes of the next try, the account is not forgotten.
            world.day_without_answer(peer).await;
        }
        Asked::TakenBack => {
            let ways = Ways {
                plain_json: true,
                ..peer_ways(&quirks)
            };
            let change = ConnectionChange {
                ways: Some(ways),
                ..ConnectionChange::default()
            };
            world.connect(change).await;
        }
        Asked::HandedOn => {
            let id = &ids[0];
            let kims = json!({ "userName": "office@example.com",
                "emails": [{ "value": "office@example.com" }] });
            peer.alter(id, kims).await;
        }
        Asked::Strange | Asked::AnotherId | Asked::Several | Asked::Peoples => {
            world.works(peer).await;
        }
    }
    ids
}

/// Refusal R40. A person was asked about an account for Robin, or a yes to it came to nothing. Robin leaves. As long as
/// the account is open somebody is asked, and the preview names Robin. A yes to the whole closes it, or leaves the question.
#[tokio::test]
async fn whoever_leaves_with_a_question_is_named_until_it_is_closed() {
    for (quirks, asked) in [
        (STRICT, Asked::Strange),
        (STRICT, Asked::GivenUp),
        (STRICT, Asked::Refused),
        (STRICT, Asked::AnotherId),
        (STRICT, Asked::TakenBack),
        (STRICT, Asked::HandedOn),
        (LIKE_SLACK, Asked::Strange),
        (LIKE_SLACK, Asked::GivenUp),
        (LIKE_SLACK, Asked::AnotherId),
        (LIKE_SLACK, Asked::HandedOn),
        (KEEPS_NO_ID, Asked::Strange),
        (KEEPS_NO_ID, Asked::GivenUp),
        (KEEPS_NO_ID, Asked::TakenBack),
        (KEEPS_NO_ID, Asked::HandedOn),
        (TWICE, Asked::Several),
        (STRICT, Asked::Peoples),
        (KEEPS_NO_ID, Asked::Peoples),
    ] {
        for closing in [Closes::Deactivate, Closes::Delete] {
            let what = format!("{:?} {asked:?} {closing:?}", quirks.external_ids);
            let peer = StandIn::new(quirks);
            let world = World::before(&quirks).await;
            world.closing(closing).await;
            let mut ids = asks(&world, &peer, quirks, asked).await;
            world.loses(Loses::Organization).await;
            let mut was_closed = false;
            // Also before it is Robin's turn.
            let (_, kind, _) = world.shown(&peer).await;
            let asks = [Kind::Asks, Kind::TurnOff, Kind::Delete];
            assert!(asks.contains(&kind), "{what}: {kind:?}");
            for turn in 0..2 {
                world.hours(&peer).await;
                let waits = world.robins().await;
                let Some(waits) = waits else {
                    panic!("{what} {turn}: nobody is told of {ids:?}")
                };
                assert_eq!(named(&waits), ids, "{what} {turn}");
                for id in &ids {
                    assert!(is_open(&peer, id).await, "{what} {turn}");
                }
                let (preview, kind, step) = world.shown(&peer).await;
                let step = step.unwrap();
                assert!(asks.contains(&kind), "{what}: {kind:?}");
                // It is nobody else's meanwhile.
                let nobodys = |(_, kind): &(String, Kind)| *kind == Kind::OfNobody;
                assert!(!world.says(preview).await.iter().any(nobodys), "{what}");
                if ids.len() == 1 {
                    assert_eq!(step.asks_about().unwrap().id.as_str(), ids[0], "{what}");
                } else {
                    assert_eq!(kind, Kind::Asks, "{what}");
                }
                world.agrees(preview, Part::Usual).await;
                world.hours(&peer).await;
                if kind == Kind::Delete {
                    assert_eq!(named(&world.robins().await.unwrap()), ids, "{what}");
                    world.agrees(preview, Part::Deletions).await;
                    world.hours(&peer).await;
                }
                if kind != Kind::Asks {
                    assert!(!is_open(&peer, &ids[0]).await, "{what}");
                    assert_eq!(world.robins().await, None, "{what}");
                    was_closed = true;
                    break;
                }
            }
            let is_closed_by_a_yes =
                matches!(asked, Asked::GivenUp | Asked::Refused | Asked::TakenBack);
            assert_eq!(was_closed, is_closed_by_a_yes, "{what}");
            // Somebody closes them by hand, one after the other.
            while let Some(id) = ids.pop().filter(|_| !was_closed) {
                peer.alter(&id, json!({ "active": false })).await;
                world.wants().await;
                world.hours(&peer).await;
                let waits = world.robins().await;
                let named = waits.as_ref().map(named).unwrap_or_default();
                assert_eq!(named, ids, "{what}");
            }
        }
    }
}

/// Refusal R40. Robin has an account that is known, and somebody was asked about another one beside it. The known one is
/// closed without a word, or waits for one, and the other is not forgotten over that.
#[tokio::test]
async fn an_account_beside_the_known_one_is_not_forgotten() {
    for closing in [Closes::Deactivate, Closes::Delete] {
        for is_strange in [false, true] {
            let what = format!("{closing:?} {is_strange}");
            let quirks = Quirks {
                holds_addresses: false,
                keeps_user_name: false,
                ..STRICT
            };
            let peer = StandIn::new(quirks);
            let world = World::new(peer_ways(&quirks)).await;
            world.closing(closing).await;
            world.works(&peer).await;
            let known = id_of(&peer, ROBIN).await;
            let mut other = there(ROBIN);
            other["externalId"] = json!("elsewhere-7");
            let other = peer.put_there(other).await;
            world.wants().await;
            world.works(&peer).await;
            assert_eq!(named(&world.robins().await.unwrap()).len(), 2);
            if is_strange {
                // Nothing in it says any more whose it is.
                let kims = json!({ "externalId": null, "userName": "office@example.com",
                    "emails": [{ "value": "office@example.com" }] });
                peer.alter(&known, kims).await;
            }
            world.loses(Loses::Organization).await;
            if closing == Closes::Delete || is_strange {
                // Whoever waited for a person is deleted by a yes alone.
                world.hours(&peer).await;
                let mut both = [known.clone(), other.clone()];
                both.sort();
                let mut waits = named(&world.robins().await.unwrap());
                waits.sort();
                assert_eq!(waits, both, "{what}");
                let (preview, kind, _) = world.shown(&peer).await;
                assert_eq!(kind, Kind::Asks, "{what}");
                world.agrees(preview, Part::Usual).await;
                world.hours(&peer).await;
                let mut waits = named(&world.robins().await.unwrap());
                waits.sort();
                assert_eq!(waits, both, "{what}");
                peer.alter(&known, json!({ "active": false })).await;
                world.wants().await;
            }
            world.hours(&peer).await;
            assert!(!is_open(&peer, &known).await, "{what}");
            assert_eq!(named(&world.robins().await.unwrap()), [other], "{what}");
        }
    }
}

/// Refusal R40. Whose the account is that Robin was asked about is said by now: it is another one's. So nobody is asked
/// about Robin, and it stays as it is.
#[tokio::test]
async fn an_account_that_went_to_another_is_not_closed_with_robin() {
    for was_agreed in [true, false] {
        for by_an_admin in [true, false] {
            let what = format!("{was_agreed} {by_an_admin}");
            let peer = StandIn::new(STRICT);
            let world = World::before(&STRICT).await;
            let asked = if was_agreed {
                Asked::HandedOn
            } else {
                Asked::Strange
            };
            let id = asks(&world, &peer, STRICT, asked).await.remove(0);
            let admin = world.fixture.a.admin.membership;
            if by_an_admin {
                // Nothing in the account says so.
                let theirs = format!(
                    "UPDATE app_accounts SET account_id = '{id}' WHERE membership_id = '{admin}'"
                );
                world.run(&theirs).await;
            } else {
                peer.alter(&id, json!({ "externalId": admin.to_string() }))
                    .await;
            }
            world.loses(Loses::Organization).await;
            world.hours(&peer).await;
            assert_eq!(world.robins().await, None, "{what}");
            assert!(is_open(&peer, &id).await, "{what}");
            let (_, kind, _) = world.shown(&peer).await;
            assert_eq!(kind, Kind::Fits, "{what}");
            // It is open, and the report does not say that it was closed.
            let (app, _) = world.says_left().await;
            assert_ne!(app.account_state(), AccountState::Closed, "{what}");
        }
    }
}

/// An app that shows less than it has: neither this account, nor that it is not there.
struct Hides<'a> {
    peer: &'a StandIn,
    id: &'a str,
    /// It says of the account itself that there is none.
    denies: bool,
    lists: bool,
}

impl Sends for Hides<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let is_list = request.method == Method::Get && request.address.path().ends_with("/Users");
        let is_first = request
            .address
            .query_pairs()
            .any(|(name, of)| name == "startIndex" && of == "1");
        if self.denies && request.address.path().ends_with(self.id) {
            let body = json!({ "schemas": ["urn:ietf:params:scim:api:messages:2.0:Error"],
                "status": "404" });
            return Ok(Answer {
                status: 404,
                retry_after: None,
                body: body.to_string().into_bytes(),
            });
        }
        let mut answer = self.peer.send(request).await?;
        if is_list {
            let mut page: Value = serde_json::from_slice(&answer.body).unwrap();
            if !self.lists
                && let Some(all) = page["Resources"].as_array_mut()
            {
                let before = all.len();
                all.retain(|one| is_first && one["id"] != self.id);
                if !self.denies && is_first && all.len() < before {
                    page["totalResults"] = json!(page["totalResults"].as_u64().unwrap() - 1);
                }
            }
            answer.body = page.to_string().into_bytes();
        }
        Ok(answer)
    }
}

/// Refusal R40. The app does not show the account that Robin was asked about in its list, or says that it is not there
/// while its list has it, or lacks one. So it is not said to be gone, and somebody goes on being asked about it.
#[tokio::test]
async fn an_account_that_is_not_shown_is_not_said_to_be_gone() {
    for (denies, lists) in [(false, false), (true, false), (true, true)] {
        let peer = StandIn::new(STRICT);
        let world = World::before(&STRICT).await;
        let id = asks(&world, &peer, STRICT, Asked::Strange).await.remove(0);
        world.loses(Loses::Organization).await;
        let hides = Hides {
            peer: &peer,
            id: &id,
            denies,
            lists,
        };
        for _ in 0..2 {
            world.hours(&hides).await;
            let waits = world.robins().await.unwrap();
            assert_eq!(named(&waits), std::slice::from_ref(&id), "{denies} {lists}");
            let (preview, kind, step) = world.shown(&hides).await;
            assert_eq!(kind, Kind::Asks);
            let step = step.unwrap();
            let shown = step.asks_about().map(|one| one.id.as_str());
            assert_eq!(shown, (lists || !denies).then_some(id.as_str()));
            world.agrees(preview, Part::Usual).await;
        }
        // It is there again, and then really gone.
        world.hours(&peer).await;
        let waits = world.robins().await.unwrap();
        assert_eq!(named(&waits), std::slice::from_ref(&id));
        peer.removes(&id);
        let (_, kind, _) = world.shown(&peer).await;
        assert_eq!(kind, Kind::Fits);
        world.wants().await;
        world.hours(&peer).await;
        assert_eq!(world.robins().await, None);
    }
}

/// Refusal R40. What a preview does not know is not over by a yes to it: the account was closed when the list was read, and
/// is open again by the time of the yes.
#[tokio::test]
async fn a_yes_to_the_whole_ends_no_question() {
    let peer = StandIn::new(STRICT);
    let world = World::before(&STRICT).await;
    let id = asks(&world, &peer, STRICT, Asked::Strange).await.remove(0);
    // Of whoever is to have one it is the question of now that counts.
    let to = json!({ "emails": [{ "value": ROBIN }, { "value": "desk@example.com" }] });
    peer.alter(&id, to).await;
    let (preview, _, _) = world.shown(&peer).await;
    world.agrees(preview, Part::Usual).await;
    let waits = world.robins().await.unwrap();
    assert_eq!(
        waits.step().unwrap().strange()[0].address,
        "desk@example.com"
    );

    world.loses(Loses::Organization).await;
    world.hours(&peer).await;
    peer.alter(&id, json!({ "active": false })).await;
    let (preview, kind, _) = world.shown(&peer).await;
    assert_eq!(kind, Kind::Fits);
    peer.alter(&id, json!({ "active": true })).await;
    world.agrees(preview, Part::Usual).await;
    world.hours(&peer).await;
    assert_eq!(named(&world.robins().await.unwrap()), [id]);
}

/// Refusal R40. A yes says of one account that it is Robin's. It closes neither another one that is known, which has to be
/// closed too, nor is it a yes to deleting one that came since.
#[tokio::test]
async fn a_yes_is_to_one_account() {
    let quirks = Quirks {
        holds_addresses: false,
        keeps_user_name: false,
        ..STRICT
    };
    let peer = StandIn::new(quirks);
    let world = World::before(&quirks).await;
    let id = asks(&world, &peer, quirks, Asked::TakenBack)
        .await
        .remove(0);
    let robin = world.robin().membership;
    let agreed = "UPDATE app_accounts SET waits = jsonb_build_object('agreed', jsonb_build_object(
        'step', waits -> 'step', 'until', extract(epoch FROM now())::bigint + 600)) WHERE waits ? 'step'";
    world.run(agreed).await;
    // It is known by the time of the yes, and in the app it has no id of ours any more.
    let known = peer.put_there(there("robin@example.com")).await;
    let knows = format!(
        "UPDATE app_accounts SET account_id = '{known}', known_as = ARRAY['robin@example.com']
        WHERE membership_id = '{robin}'"
    );
    world.run(&knows).await;
    world.loses(Loses::Organization).await;
    world.hours(&peer).await;
    let mut named = named(&world.robins().await.unwrap());
    named.sort();
    assert_eq!(named, [id, known]);

    let peer = StandIn::new(STRICT);
    let world = World::before(&STRICT).await;
    world.closing(Closes::Delete).await;
    let id = peer.put_there(there(ROBIN)).await;
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    peer.removes(&id);
    let mut other = there(ROBIN);
    other["externalId"] = json!(world.robin().membership.to_string());
    let other = peer.put_there(other).await;
    world.loses(Loses::Organization).await;
    world.hours(&peer).await;
    assert!(is_open(&peer, &other).await);
    assert_eq!(self::named(&world.robins().await.unwrap()), [other]);

    // What says nothing any more does not say either that it is still the same.
    let peer = StandIn::new(STRICT);
    let world = World::before(&STRICT).await;
    world.closing(Closes::Delete).await;
    let id = peer.put_there(there(ROBIN)).await;
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    let nobodys = json!({ "userName": "", "emails": [], "displayName": null });
    peer.alter(&id, nobodys).await;
    world.loses(Loses::Organization).await;
    world.hours(&peer).await;
    assert!(is_open(&peer, &id).await);
    assert_eq!(self::named(&world.robins().await.unwrap()), [id]);
}

/// Refusal R40. The yes was to what the token shows. With another one it can be another customer's of the same app, and
/// nobody is known there by whom to tell. So nothing is made before another yes.
#[tokio::test]
async fn a_new_token_before_anybody_is_known_takes_another_yes() {
    let peer = StandIn::new(STRICT);
    let world = World::before(&STRICT).await;
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    world.connect(world.token()).await;
    world.hours(&peer).await;
    assert_eq!(peer.writes(), 0);
    assert!(world.says_yes(preview, Part::Usual).await.is_err());
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    world.hours(&peer).await;
    assert_eq!(peer.all().await.len(), 3);
}

/// Refusal R40. A yes to an account came to nothing, and Robin, who is still here, has another address by now. The preview
/// asks about that account, as Robin's turn does, and does not say that another one is made. When Robin leaves it is
/// still known. That is so where the app's list leaves the account out, too.
#[tokio::test]
async fn whoever_is_here_with_a_question_is_shown_with_it() {
    for quirks in [STRICT, LIKE_SLACK, KEEPS_NO_ID] {
        let what = format!("{:?}", quirks.external_ids);
        let peer = StandIn::new(quirks);
        let world = World::before(&quirks).await;
        let id = peer.put_there(there(ROBIN)).await;
        let preview = world.reads(&peer).await;
        world.agrees(preview, Part::Usual).await;
        let robin = world.robin().membership;
        world
            .run(&format!(
                "UPDATE app_accounts SET waits = jsonb_set(waits, '{{agreed,until}}', '1')
                    WHERE waits ? 'agreed';
                SET session_replication_role = replica;
                UPDATE person_emails SET address = 'robin@example.com' WHERE address = '{ROBIN}';
                UPDATE memberships SET address = 'robin@example.com' WHERE id = '{robin}'"
            ))
            .await;
        world.works(&peer).await;
        let many = peer.all().await.len();
        let asked = world.robins().await.unwrap();
        assert_eq!(asked.account().unwrap().id.as_str(), id, "{what}");

        let hides = Hides {
            peer: &peer,
            id: &id,
            denies: false,
            lists: false,
        };
        let (_, kind, step) = world.shown(&hides).await;
        assert_eq!((kind, step.as_ref()), (Kind::Asks, asked.step()), "{what}");
        let (preview, kind, step) = world.shown(&peer).await;
        assert_eq!((kind, step.as_ref()), (Kind::Asks, asked.step()), "{what}");
        let lines = world.lines(preview).await;
        let nobodys = lines.iter().filter(|line| line.member.is_none());
        assert_eq!(nobodys.count(), 0, "{what}");
        world.agrees(preview, Part::Usual).await;
        world.hours(&peer).await;
        assert_eq!(peer.all().await.len(), many, "{what}");
        assert!(world.robins().await.is_some(), "{what}");
        world.loses(Loses::Organization).await;
        world.hours(&peer).await;
        let left = world.robins().await.unwrap();
        assert_eq!(named(&left), [id.as_str()], "{what}");
    }
}
