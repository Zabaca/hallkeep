//! Many who lose an app at once, where closing is deleting.

use hallkeep_core::provisioning::{Closing as Closes, Kind, Part, Waiting, YesTo};

use super::leaving::is_open;
use super::yes::there;
use super::*;

impl World {
    /// So many more have an account in the app, and their names begin with this.
    async fn have(&self, peer: &StandIn, name: &str, many: usize) {
        let (org, group) = (self.fixture.a.organization, self.fixture.a.group);
        let app = self.fixture.a.app;
        for n in 1..=many {
            let member = uuid::Uuid::now_v7();
            let address = format!("{name}-{n}@example.com");
            let mut account = there(&address);
            account["externalId"] = json!(member.to_string());
            let id = peer.put_there(account).await;
            self.run(&format!(
                "WITH one AS (INSERT INTO people (id, name) VALUES (gen_random_uuid(), 'Many') RETURNING id)
                INSERT INTO memberships (id, organization_id, person_id, name, address_said, address)
                    SELECT '{member}', '{org}', id, '{name} {n}', true, '{address}' FROM one;
                INSERT INTO group_members (organization_id, group_id, membership_id)
                    VALUES ('{org}', '{group}', '{member}');
                INSERT INTO app_accounts (organization_id, app_id, membership_id, account_id, known_as,
                    seen, seen_at) VALUES ('{org}', '{app}', '{member}', '{id}', ARRAY['{address}'],
                    '{{ \"should\": \"have\", \"wanted\": 0 }}', now())"
            ))
            .await;
        }
    }

    /// All whose names begin with this can open the app no more, as when a group is removed.
    async fn lose(&self, name: &str) {
        self.run(&format!(
            "DELETE FROM group_members i USING memberships m
            WHERE m.id = i.membership_id AND m.name LIKE '{name} %'"
        ))
        .await;
        let find = "INSERT INTO jobs (id, organization_id, kind, app_id, key)
            SELECT gen_random_uuid(), organization_id, 'find_accounts', app_id, gen_random_uuid()::text
            FROM provisioning";
        self.run(find).await;
    }

    /// All closing that there is to do. The others would wait for it, and are not what this is about.
    async fn closes_all(&self, sends: &impl Sends) {
        self.looks().await;
        self.does_kind(sends, "find_accounts").await;
        let left = "SELECT count(*) FROM jobs WHERE kind = 'close_account' AND done_at IS NULL";
        for _ in 0..10 {
            if self.value(left).await == "0" {
                return;
            }
            self.later().await;
            self.does_kind(sends, "close_account").await;
        }
        panic!("it comes to no end");
    }

    async fn a_day_later(&self) {
        let older = "SET session_replication_role = replica;
            UPDATE audit_log SET at = at - interval '25 hours'";
        self.run(older).await;
    }

    /// Who is asked about, each with whether the account is there, and open.
    async fn held(&self, peer: &StandIn) -> Vec<(String, bool)> {
        let mut held = Vec::new();
        let asked = self.waits().await.into_iter();
        // The others wait only for their turn.
        for (name, waits) in asked.filter(|(_, waits)| !matches!(waits, Waits::Agreed { .. })) {
            let Some(Step::Close { account, how, .. }) = waits.step() else {
                panic!("{name} {waits:?}")
            };
            assert_eq!(*how, Closing::Delete, "{name}");
            held.push((name, is_open(peer, account.id.as_str()).await));
        }
        held
    }
}

async fn deletes(quirks: Quirks) -> (StandIn, World) {
    let peer = StandIn::new(quirks);
    let world = World::new(peer_ways(&quirks)).await;
    world.works(&peer).await;
    world.closing(Closes::Delete).await;
    (peer, world)
}

/// Refusal R40. A group is removed, and with it many lose the app. A few of them are deleted, as the app is set to. The
/// others are turned off, and somebody is asked by name, however often it is looked again and also when a day is over. A
/// yes to that deletes them, and whoever leaves on another day is deleted as before.
#[tokio::test]
async fn many_who_lose_an_app_at_once_are_not_all_deleted() {
    let (peer, world) = deletes(STRICT).await;
    world.have(&peer, "stays", 4).await;
    world.have(&peer, "goes", 8).await;
    let many = peer.all().await.len();
    world.lose("goes").await;
    world.closes_all(&peer).await;
    // Of fifteen, a fifth.
    assert_eq!(peer.all().await.len(), many - 3);
    for _ in 0..2 {
        let held = world.held(&peer).await;
        assert_eq!(held.len(), 5, "{held:?}");
        assert!(held.iter().all(|(_, is_open)| !is_open), "{held:?}");
        // It is theirs as before.
        let known = "SELECT count(*) FROM app_accounts
            WHERE account_id = waits #>> '{step,close,account,id}'";
        assert_eq!(world.value(known).await, "5");
        world.a_day_later().await;
        world.wants().await;
        world.closes_all(&peer).await;
        assert_eq!(peer.all().await.len(), many - 3);
    }
    let log = "SELECT count(*) FROM audit_log WHERE kind = 'account_deletion_sent'
        AND details ->> 'agreed' = 'false'";
    assert_eq!(world.value(log).await, "3");

    let asked = world.asked().await;
    assert!(asked.iter().all(|one| one.answer == Some(YesTo::Delete)));
    let (first, rest) = asked.split_first().unwrap();
    // Turned on by hand in the app, it is turned off again and not deleted.
    let theirs = |waits: &Waiting| {
        let waits: Waits = serde_json::from_str(waits.waits.as_ref().unwrap()).unwrap();
        waits.account().unwrap().id.as_str().to_owned()
    };
    let id = theirs(first);
    peer.alter(&id, json!({ "active": true })).await;
    world.wants().await;
    world.closes_all(&peer).await;
    assert_eq!(peer.all().await.len(), many - 3);
    assert!(!is_open(&peer, &id).await);

    let rest: Vec<_> = rest.iter().collect();
    world.yes_to(&rest).await.unwrap();
    world.closes_all(&peer).await;
    assert_eq!(peer.all().await.len(), many - 7);
    assert_eq!(world.held(&peer).await.len(), 1);
    // What somebody said yes to takes nobody's room.
    world.loses(super::leaving::Loses::Organization).await;
    world.closes_all(&peer).await;
    assert_eq!(peer.all().await.len(), many - 8);
    assert_eq!(world.held(&peer).await.len(), 1);
}

/// Refusal R40. Many wait until somebody says that the workspace is the organization's alone. That is no yes to deleting each:
/// a few are deleted, as on any day, and the others are turned off and asked about by name.
#[tokio::test]
async fn whose_a_workspace_is_said_to_be_deletes_no_more_than_a_day_does() {
    let (peer, world) = deletes(STRICT).await;
    world.have(&peer, "stays", 4).await;
    world.have(&peer, "goes", 8).await;
    let many = peer.all().await.len();
    world.said_whose(false).await;
    world.lose("goes").await;
    world.closes_all(&peer).await;
    assert_eq!(peer.all().await.len(), many);
    let asked = world.asked().await;
    assert_eq!(asked.len(), 8);
    assert!(asked.iter().all(|one| one.answer == Some(YesTo::TurnOff)));
    let app = world.app();
    let said = world
        .store()
        .say_whose_workspace(&world.by, &app, None, Some(8));
    said.await.unwrap();
    world.closes_all(&peer).await;
    assert_eq!(peer.all().await.len(), many - 3);
    let held = world.held(&peer).await;
    assert_eq!(held.len(), 5, "{held:?}");
    assert!(held.iter().all(|(_, is_open)| !is_open), "{held:?}");
}

/// Refusal R40. An app that can delete and not turn off. The rest stays as it is, and is asked about all the same. It is no
/// fault of the app, which goes on.
#[tokio::test]
async fn where_an_app_turns_nobody_off_the_rest_is_asked_about() {
    let quirks = Quirks {
        patches: None,
        ..STRICT
    };
    let (peer, world) = deletes(quirks).await;
    world.have(&peer, "goes", 5).await;
    let many = peer.all().await.len();
    world.lose("goes").await;
    for _ in 0..2 {
        world.closes_all(&peer).await;
        assert_eq!(peer.all().await.len(), many - 3);
        let held = world.held(&peer).await;
        assert_eq!(held.len(), 2);
        assert!(held.iter().all(|(_, is_open)| *is_open), "{held:?}");
        assert_eq!(world.stopped().await, "on");
        world.wants().await;
    }
}

/// Refusal R40. What is turned off is in the preview as something to delete, and a yes to the usual part does not do it. The
/// yes to deleting does. When the answer to a deletion is lost it is sent again, and takes no more room by that.
#[tokio::test]
async fn whoever_is_turned_off_is_deleted_by_a_yes_to_the_preview() {
    let (peer, world) = deletes(STRICT).await;
    world.have(&peer, "goes", 6).await;
    let many = peer.all().await.len();
    world.lose("goes").await;
    let is_lost = AtomicBool::new(false);
    let lost = Way::new(&peer, async |_, method| {
        (method == Method::Delete && !is_lost.swap(true, Ordering::Relaxed)).then(|| Answer {
            status: 503,
            retry_after: None,
            body: Vec::new(),
        })
    });
    world.closes_all(&lost).await;
    assert!(is_lost.load(Ordering::Relaxed));
    assert_eq!(peer.all().await.len(), many - 3);
    let preview = world.reads(&peer).await;
    let says = world.says(preview).await;
    let asked = says.iter().filter(|(_, kind)| *kind == Kind::Delete);
    assert_eq!(asked.count(), 3, "{says:?}");
    for (part, gone) in [(Part::Usual, 3), (Part::Deletions, 6)] {
        world.agrees(preview, part).await;
        world.closes_all(&peer).await;
        assert_eq!(peer.all().await.len(), many - gone, "{part:?}");
    }
    assert_eq!(world.held(&peer).await, []);
}

/// Refusal R40. The app refuses a deletion that somebody said yes to, or is away for a day. Why is said beside the question,
/// also after the next look, and nothing is deleted before somebody says yes once more.
#[tokio::test]
async fn why_an_app_did_not_delete_is_said_and_it_takes_another_yes() {
    for (status, why) in [
        (405, Fault::CannotDelete),
        (403, Fault::NotAllowed),
        (503, Fault::Busy { wait: None }),
    ] {
        let (peer, world) = deletes(STRICT).await;
        world.have(&peer, "goes", 4).await;
        let many = peer.all().await.len();
        world.lose("goes").await;
        world.closes_all(&peer).await;
        let asked = world.asked().await.remove(0);
        world.yes_to(&[&asked]).await.unwrap();
        world.does_kind(&peer, "find_accounts").await;
        let refuses = Way::new(&peer, async |_, method| {
            (method == Method::Delete).then(|| says(status)).flatten()
        });
        world.does_kind(&refuses, "close_account").await;
        let old = "UPDATE jobs SET created_at = now() - interval '25 hours' WHERE done_at IS NULL";
        world.run(old).await;
        world.later().await;
        world.does_kind(&refuses, "close_account").await;
        for _ in 0..2 {
            let waits = world.waits().await;
            let Some((_, Waits::Refused(undone) | Waits::GivenUp(undone))) = waits.first() else {
                panic!("{status} {waits:?}")
            };
            assert_eq!(undone.why, why.to_string());
            assert_eq!(peer.all().await.len(), many - 3, "{status}");
            world.wants().await;
            world.closes_all(&peer).await;
        }
        let asked = world.asked().await.remove(0);
        assert_eq!(asked.answer, Some(YesTo::Delete));
        world.yes_to(&[&asked]).await.unwrap();
        world.closes_all(&peer).await;
        assert_eq!(peer.all().await.len(), many - 4, "{status}");
    }
}

/// Refusal R40. The app has a fault, or something on the way answers for it, when an account that was turned off is to be
/// deleted. That it is closed says nothing, since it was before. The yes is tried again, and the account stays known.
#[tokio::test]
async fn a_fault_of_the_app_is_not_taken_for_a_deletion() {
    for status in [500, 502, 504, 408, 404] {
        let (peer, world) = deletes(STRICT).await;
        world.have(&peer, "goes", 4).await;
        world.lose("goes").await;
        world.closes_all(&peer).await;
        let many = peer.all().await.len();
        let asked = world.asked().await.remove(0);
        world.yes_to(&[&asked]).await.unwrap();
        world.does_kind(&peer, "find_accounts").await;
        let ill = Way::new(&peer, async |_, method| {
            let page = || Answer {
                status,
                retry_after: None,
                body: b"<html>Not here</html>".to_vec(),
            };
            (method == Method::Delete).then(page)
        });
        world.does_kind(&ill, "close_account").await;
        assert_eq!(peer.all().await.len(), many);
        let known =
            "SELECT count(*) FROM app_accounts WHERE waits ? 'agreed' AND account_id IS NOT NULL";
        assert_eq!(world.value(known).await, "1", "{status}");
        world.closes_all(&peer).await;
        assert_eq!(peer.all().await.len(), many - 1, "{status}");
    }
}

/// Refusal R40. Somebody says yes to deleting an account, and it is changed in the app before that is done. It is another
/// one than they have seen, so they are asked anew.
#[tokio::test]
async fn an_account_that_changed_since_the_yes_is_asked_about_anew() {
    for (what, turns_off) in [("opened", true), ("renamed", true), ("closed", false)] {
        let patches = STRICT.patches.filter(|_| turns_off);
        let (peer, world) = deletes(Quirks { patches, ..STRICT }).await;
        world.have(&peer, "goes", 4).await;
        world.lose("goes").await;
        world.closes_all(&peer).await;
        let many = peer.all().await.len();
        let account = async || {
            let asked = world.asked().await.remove(0);
            let waits: Waits = serde_json::from_str(asked.waits.as_ref().unwrap()).unwrap();
            let id = waits.account().unwrap().id.as_str().to_owned();
            (asked, id)
        };
        let (asked, id) = account().await;
        world.yes_to(&[&asked]).await.unwrap();
        let change = match what {
            "opened" => json!({ "active": true }),
            "renamed" => json!({ "displayName": "Kim Roy", "name": { "formatted": "Kim Roy" } }),
            _ => json!({ "active": false }),
        };
        peer.alter(&id, change).await;
        world.closes_all(&peer).await;
        assert_eq!(peer.all().await.len(), many, "{what}");
        let (again, same) = account().await;
        assert_eq!((again.member.id, same), (asked.member.id, id), "{what}");
        assert!(again.read != asked.read || what == "opened", "{what}");
        assert_eq!(again.answer, Some(YesTo::Delete), "{what}");
        world.yes_to(&[&again]).await.unwrap();
        world.closes_all(&peer).await;
        assert_eq!(peer.all().await.len(), many - 1, "{what}");
    }
}

/// An app that says one account in two ways.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Says {
    /// Its list leaves out the names that the account itself has.
    LessInAList,
    /// Every other time the addresses come in another order.
    InAnyOrder,
    /// Our id is in its list, and not in the account by itself.
    OurIdInAList,
}

struct TwoWays<'a> {
    peer: &'a StandIn,
    says: Says,
    read: AtomicUsize,
}

impl Sends for TwoWays<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let is_question = request.method == Method::Get;
        let mut answer = self.peer.send(request).await?;
        let Ok(mut body) = serde_json::from_slice::<Value>(&answer.body) else {
            return Ok(answer);
        };
        if let Some(all) = body.get_mut("Resources").and_then(Value::as_array_mut) {
            let all = all.iter_mut().filter_map(Value::as_object_mut);
            for one in all.filter(|_| self.says == Says::LessInAList) {
                one.remove("displayName");
                one.remove("name");
            }
        } else if self.says == Says::OurIdInAList
            && let Some(one) = body.as_object_mut()
        {
            one.remove("externalId");
        } else if let Some(all) = body.get_mut("emails").and_then(Value::as_array_mut)
            && is_question
            && self.says == Says::InAnyOrder
            && self.read.fetch_add(1, Ordering::Relaxed).is_multiple_of(2)
        {
            all.reverse();
        }
        answer.body = body.to_string().into_bytes();
        Ok(answer)
    }
}

/// Refusal R40. Whoever left has an account with our id, whose number in the app is not known here, as when the answer to
/// its making was lost. The app's list says less than the account does. It is the same account all the same, and is
/// deleted.
#[tokio::test]
async fn whoever_left_has_no_open_account_where_a_list_says_less() {
    let (peer, world) = deletes(STRICT).await;
    world.have(&peer, "goes", 1).await;
    let many = peer.all().await.len();
    world
        .run(
            "UPDATE app_accounts SET account_id = NULL WHERE 'goes-1@example.com' = ANY (known_as)",
        )
        .await;
    world.lose("goes").await;
    let app = TwoWays {
        peer: &peer,
        says: Says::LessInAList,
        read: AtomicUsize::new(0),
    };
    world.closes_all(&app).await;
    assert_eq!(peer.all().await.len(), many - 1);
    assert!(world.held(&peer).await.is_empty());
}

/// Refusal R40. An account that the app says otherwise each time is never the very one that was seen, so it is not deleted.
/// It does not stay open for that: it is turned off, and somebody is asked.
#[tokio::test]
async fn whoever_left_has_no_open_account_where_it_is_said_otherwise_each_time() {
    let (peer, world) = deletes(STRICT).await;
    world.have(&peer, "goes", 1).await;
    let all = peer.all().await;
    let id = all.last().unwrap()["id"].as_str().unwrap().to_owned();
    let two = json!([{ "value": "goes-1@example.com" }, { "value": "goes-1b@example.com" }]);
    peer.alter(&id, json!({ "emails": two })).await;
    world
        .run(
            "UPDATE app_accounts SET known_as = known_as || ARRAY['goes-1b@example.com']
            WHERE 'goes-1@example.com' = ANY (known_as)",
        )
        .await;
    world.lose("goes").await;
    let app = TwoWays {
        peer: &peer,
        says: Says::InAnyOrder,
        read: AtomicUsize::new(0),
    };
    world.closes_all(&app).await;
    assert_eq!(peer.all().await.len(), all.len());
    assert_eq!(world.held(&peer).await, [("goes 1".to_owned(), false)]);
    assert_eq!(world.asked().await[0].answer, Some(YesTo::Delete));
}

/// Refusal R40. Only the app's list says that an account is that of whoever left, and its number is not known here. It is
/// not closed by that, and somebody is asked about it, whose yes is carried out.
#[tokio::test]
async fn whoever_left_is_asked_about_where_only_a_list_says_whose_it_is() {
    for (closing, answer) in [
        (Closes::Delete, YesTo::Delete),
        (Closes::Deactivate, YesTo::TurnOff),
    ] {
        let (peer, world) = deletes(STRICT).await;
        world.closing(closing).await;
        world.have(&peer, "goes", 1).await;
        let all = peer.all().await;
        world
            .run("UPDATE app_accounts SET account_id = NULL WHERE 'goes-1@example.com' = ANY (known_as)")
            .await;
        world.lose("goes").await;
        let app = TwoWays {
            peer: &peer,
            says: Says::OurIdInAList,
            read: AtomicUsize::new(0),
        };
        world.closes_all(&app).await;
        assert_eq!(peer.all().await, all, "{closing:?}");
        let asked = world.asked().await;
        let answers: Vec<_> = asked.iter().map(|one| one.answer).collect();
        assert_eq!(answers, [Some(answer)], "{closing:?}");
        world.yes_to(&[&asked[0]]).await.unwrap();
        world.closes_all(&app).await;
        let (is_open, _) = open(&peer).await;
        assert!(
            !is_open.contains(&"goes-1@example.com".to_owned()),
            "{closing:?}"
        );
        assert_eq!(world.asked().await, [], "{closing:?}");
    }
}
