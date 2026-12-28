//! What is asked for a step, how often, and what is told of it afterwards.

#![cfg(test)]

mod common;

use std::sync::atomic::{AtomicBool, Ordering};

use common::*;
use hallkeep_scim::{
    Answer, Changes, Closing, ExternalIds, Fault, Field, FindsByAddress, Listing, Method, NotSent,
    Person, Request, Sends, Step, Unclear, Ways,
};
use serde_json::{Value, json};

const ROBIN: &str = "robin@example.com";

fn ours(person: &Person) -> Value {
    json!({ "externalId": id(person) })
}

fn keeps(person: &Person, account: &str) -> Person {
    Person {
        account: Some(account.to_owned().try_into().unwrap()),
        ..person.clone()
    }
}

/// The program was stopped after a step was done, and takes the same one again.
#[tokio::test]
async fn a_step_that_was_taken_before_is_taken_as_done() {
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let robin = has(ROBIN, "Robin Vega");
    let make = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let first = take(&app, &peer, &robin, &make).await.unwrap();
    assert_eq!(take(&app, &peer, &robin, &make).await.unwrap(), first);
    let roy = Person {
        should: has(ROBIN, "Robin Roy").should,
        ..robin
    };
    let change = app.look_up(&peer, &roy, &nobody(), NOW).await.unwrap();
    let first = take(&app, &peer, &roy, &change).await.unwrap();
    assert_eq!(first.as_ref().unwrap().name.as_deref(), Some("Robin Roy"));
    assert_eq!(take(&app, &peer, &roy, &change).await.unwrap(), first);
    assert_eq!((peer.writes(), peer.all().await.len()), (2, 1));
}

/// Our id was taken out of an account since it was looked at.
#[tokio::test]
async fn a_match_that_lost_our_id_is_no_match_any_more() {
    let peer = StandIn::new(LIKE_SLACK);
    let ways = Ways {
        external_ids: ExternalIds::KeptAsMade,
        keeps_user_name: false,
        finds_by_external_id: false,
        ..Ways::default()
    };
    let app = app(&peer, &ways, Closing::Deactivate);
    let robin = has(ROBIN, "Robin Vega");
    let a1 = peer
        .put_there(with(account(ROBIN, "Robin Vega"), ours(&robin)))
        .await;
    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    assert!(matches!(step, Step::Matched { .. }) && !step.waits_for_a_person());
    peer.alter(&a1, json!({ "externalId": null })).await;
    let taken = take(&app, &peer, &robin, &step).await;
    assert_eq!(taken, Err(Fault::Different));
    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    assert!(matches!(step, Step::Matched { .. }) && step.waits_for_a_person());
}

/// The whole list of a large app is read when it has to be, and not for each change.
#[tokio::test]
async fn a_known_account_with_our_id_needs_no_list_unless_somebody_leaves() {
    let ways = Ways {
        finds_by_external_id: false,
        finds_by_address: FindsByAddress::Never,
        ..Ways::default()
    };
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &ways, Closing::Deactivate);
    let robin = has(ROBIN, "Robin Vega");
    let a1 = peer
        .put_there(with(account(ROBIN, "Robin Vega"), ours(&robin)))
        .await;
    let robin = keeps(&robin, &a1);
    let asked = async |person: &Person| {
        app.look_up(&peer, person, &nobody(), NOW).await.unwrap();
        let asked = peer.asked();
        let lists = asked.iter().filter(|one| one.contains("startIndex"));
        (lists.count(), asked.len())
    };
    assert_eq!(asked(&robin).await, (0, 1));
    assert_eq!(asked(&left(&robin)).await, (2, 3));
    peer.alter(&a1, json!({ "externalId": null })).await;
    assert_eq!(asked(&robin).await, (2, 3));
}

/// An account that was deleted in the app by hand.
#[tokio::test]
async fn a_known_account_that_is_nowhere_is_gone_once_it_was_asked_for() {
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let robin = keeps(&has(ROBIN, "Robin Vega"), "deleted");
    let people = [
        robin.clone(),
        left(&keeps(&has("kim@example.com", "Kim Lee"), "deleted-too")),
    ];
    let mut listing = Listing::new();
    app.read_on(&peer, &mut listing, NOW).await.unwrap();
    assert!(listing.is_whole());
    let unasked = app.preview(&people, &nobody(), &listing).unwrap();
    for (_, step) in &unasked.steps {
        assert_eq!(step, &Step::Unclear(Unclear::LeftOut));
    }
    app.ask_for(&peer, &people, &mut listing, NOW)
        .await
        .unwrap();
    let asked = app.preview(&people, &nobody(), &listing).unwrap();
    assert!(matches!(asked.steps[0].1, Step::Make(_)));
    assert_eq!(asked.steps[1].1, Step::Nothing);
    assert_eq!((asked.unread, asked.left_out.len()), (0, 0));
    assert!(matches!(
        app.look_up(&peer, &people[0], &nobody(), NOW).await,
        Ok(Step::Make(_))
    ));
    assert_eq!(
        app.look_up(&peer, &people[1], &nobody(), NOW).await,
        Ok(Step::Nothing)
    );
}

/// The way to an app on which every change goes wrong once it is there, or before.
struct Fails<'a> {
    peer: &'a StandIn,
    gets_there: bool,
    answer: Result<u16, NotSent>,
    is_asked: AtomicBool,
}

impl Sends for Fails<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        if request.method == Method::Get {
            assert!(
                self.answer != Ok(400) || !self.is_asked.load(Ordering::Relaxed),
                "a clear no needs no second look"
            );
            return self.peer.send(request).await;
        }
        self.is_asked.store(true, Ordering::Relaxed);
        if self.gets_there {
            self.peer.send(request).await?;
        }
        self.answer.map(|status| Answer {
            status,
            retry_after: None,
            body: Vec::new(),
        })
    }
}

/// What came of a change is what is read, and what is told of one that did nothing is why.
#[tokio::test]
async fn how_an_account_is_afterwards_is_read() {
    let robin = has(ROBIN, "Robin Vega");
    let lost = Err(NotSent::NoAnswer);
    let old = with(account(ROBIN, "Robin Old"), ours(&robin));
    let closed = with(account(ROBIN, "Robin Vega"), ours(&robin));
    let closed = with(closed, json!({ "active": false }));
    let open = with(account(ROBIN, "Robin Vega"), ours(&robin));
    let change = [&old, &closed];
    for (there, closing, gets_there, answer, expected) in [
        (change[0], None, true, lost, Ok(())),
        (change[0], None, false, lost, Err(Fault::NoAnswer)),
        (change[0], None, false, Ok(400), Err(Fault::NotTaken)),
        // It keeps the name that it has. The account is told as it is.
        (change[0], None, false, Ok(200), Ok(())),
        (change[1], None, true, Ok(500), Ok(())),
        (change[1], None, false, Ok(200), Err(Fault::NotSure)),
        (&open, Some(Closing::Deactivate), true, lost, Ok(())),
        (
            &open,
            Some(Closing::Deactivate),
            false,
            lost,
            Err(Fault::NoAnswer),
        ),
        (
            &open,
            Some(Closing::Deactivate),
            false,
            Ok(204),
            Err(Fault::StillOpen),
        ),
        (&open, Some(Closing::Delete), true, Ok(404), Ok(())),
        (
            &open,
            Some(Closing::Delete),
            false,
            Ok(404),
            Err(Fault::StillOpen),
        ),
        (&open, Some(Closing::Delete), true, lost, Ok(())),
    ] {
        let peer = StandIn::new(STRICT);
        peer.put_there(there.clone()).await;
        let app = app(&peer, &Ways::default(), closing.unwrap_or_default());
        let person = if closing.is_some() {
            left(&robin)
        } else {
            robin.clone()
        };
        let step = app.look_up(&peer, &person, &nobody(), NOW).await.unwrap();
        let fails = Fails {
            peer: &peer,
            gets_there,
            answer,
            is_asked: AtomicBool::new(false),
        };
        let taken = take(&app, &fails, &person, &step).await;
        let case = format!("{there} {closing:?} {gets_there} {answer:?}");
        assert_eq!(taken.clone().map(|_| ()), expected, "{case}");
        if let Ok(Some(after)) = taken {
            let name = if gets_there || there == &closed {
                "Robin Vega"
            } else {
                "Robin Old"
            };
            assert_eq!(after.name.as_deref(), Some(name), "{case}");
        }
    }
}

/// Every address that an app has of somebody is there afterwards, however it writes them.
#[tokio::test]
async fn addresses_are_kept_however_an_app_writes_them() {
    let old = |value: &str, primary: bool| json!({ "value": value, "primary": primary });
    for (emails, expected) in [
        (json!(null), vec![ROBIN]),
        (json!([]), vec![ROBIN]),
        (json!("old@example.com"), vec![ROBIN]),
        // The first is the main one where none says so.
        (
            json!(["old@example.com", "home@example.com"]),
            vec![ROBIN, "home@example.com"],
        ),
        (
            json!([old("home@example.com", false), old("old@example.com", true)]),
            vec![ROBIN, "home@example.com"],
        ),
        // One without an address is not the main one, whatever it says, and stays.
        (
            json!([{ "type": "other" }, "old@example.com"]),
            vec![ROBIN, ""],
        ),
        (
            json!([{ "type": "other", "primary": true }, old("old@example.com", false)]),
            vec![ROBIN, ""],
        ),
        // Two main ones, which the standard does not allow. The first is replaced.
        (
            json!([old("old@example.com", true), old("home@example.com", true)]),
            vec![ROBIN, "home@example.com"],
        ),
        (
            json!([
                old("home@example.com", true),
                old("Robin@Example.com", false)
            ]),
            vec!["Robin@Example.com", "home@example.com"],
        ),
    ] {
        let peer = StandIn::new(STRICT);
        let robin = has(ROBIN, "Robin Vega");
        let there = with(account("old@example.com", "Robin Vega"), ours(&robin));
        let there = with(there, json!({ "emails": emails, "userName": null }));
        peer.put_there(there).await;
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let Step::Change { differences, .. } = &step else {
            panic!("{step:?}")
        };
        // What an app does not say is told as nothing, and not as an empty text.
        assert_eq!(differences[0].field, Field::UserName);
        assert_eq!(differences[0].from, None);
        take(&app, &peer, &robin, &step).await.unwrap();
        let all = peer.all().await;
        let after = all[0]["emails"].as_array().unwrap();
        let values: Vec<_> = after
            .iter()
            .map(|one| one["value"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(values, expected, "{emails}");
        let main = after.iter().filter(|one| one["primary"] == json!(true));
        assert_eq!(main.count(), 1, "{emails}");
        assert_eq!(after[0]["primary"], json!(true));
    }
}

/// The app counts the page alone, and one on it has no id.
#[tokio::test]
async fn an_account_without_an_id_is_counted_whatever_the_app_counts() {
    struct Page;
    impl Sends for Page {
        async fn send(&self, _: Request) -> Result<Answer, NotSent> {
            let page = json!({ "totalResults": 1, "Resources": [{ "id": "a" }, { "id": "" }] });
            Ok(Answer {
                status: 200,
                retry_after: None,
                body: page.to_string().into_bytes(),
            })
        }
    }
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let mut listing = Listing::new();
    app.read_on(&Page, &mut listing, NOW).await.unwrap();
    assert!(!listing.is_whole());
    assert!(app.preview(&[], &nobody(), &listing).unwrap().unread > 0);
}

/// Some apps put the name that they are sent in the place of the whole one, so it is sent whole, and only
/// when it is about the name.
#[tokio::test]
async fn a_name_is_sent_only_when_it_changes() {
    struct Sees<'a>(&'a StandIn, std::sync::Mutex<Vec<Value>>);
    impl Sends for Sees<'_> {
        async fn send(&self, request: Request) -> Result<Answer, NotSent> {
            if let Some(body) = &request.body {
                let body: Value = serde_json::from_str(body).unwrap();
                let value = body["Operations"][0]["value"].clone();
                self.1.lock().unwrap().push(value);
            }
            self.0.send(request).await
        }
    }
    let quirks = Quirks {
        patches: Some(Changes::PatchTogether),
        ..STRICT
    };
    let ways = Ways {
        changes: Changes::PatchTogether,
        ..Ways::default()
    };
    let peer = StandIn::new(quirks);
    let mut robin = has(ROBIN, "Robin Vega");
    let sees = Sees(&peer, std::sync::Mutex::default());
    let app = app(&peer, &ways, Closing::Deactivate);
    let there = with(account("old@example.com", "Robin Vega"), ours(&robin));
    let name = json!({ "formatted": "Robin Vega", "givenName": "Robin", "familyName": "Vega", "middleName": "J" });
    peer.put_there(with(there, json!({ "name": name }))).await;
    job(&app, &sees, &robin).await.unwrap();
    robin.should = named(has(ROBIN, "Robin Roy"), "Robin", "Roy").should;
    job(&app, &sees, &robin).await.unwrap();
    let sent = sees.1.into_inner().unwrap();
    assert_eq!(sent[0].get("name"), None);
    assert_eq!(sent[1]["name"]["middleName"], "J");
    assert_eq!(sent[1]["name"]["familyName"], "Roy");
}

/// PUT erases what is left out, so what we do not understand has to go back as it came.
#[tokio::test]
async fn a_put_gives_back_letter_by_letter_what_it_does_not_change() {
    struct Wrote(std::sync::Mutex<String>, String);
    impl Sends for Wrote {
        async fn send(&self, request: Request) -> Result<Answer, NotSent> {
            let mut wrote = self.0.lock().unwrap();
            if let Some(body) = request.body {
                assert_eq!(request.method, Method::Put);
                *wrote = body;
            }
            let there = if wrote.is_empty() { &self.1 } else { &*wrote };
            let body = if request.address.path().ends_with("/a1") {
                there.clone()
            } else {
                format!(r#"{{"totalResults":1,"Resources":[{there}]}}"#)
            };
            Ok(Answer {
                status: 200,
                retry_after: None,
                body: body.into_bytes(),
            })
        }
    }
    let robin = has(ROBIN, "Robin Vega");
    let kept = [
        r#""number":123456789012345678901234567890"#,
        r#""parts":{"b":0.10000000000000000000001,"a":[1.0,1e2,-0]}"#,
        r#""text":"\u00e9 \/""#,
    ];
    let there = format!(
        r#"{{"id":"a1",{},"externalId":"{}","userName":"{ROBIN}","emails":[{{"value":"{ROBIN}","primary":true,"n":98765432109876543210987}}],"displayName":"Robin Old","name":{{"givenName":"Robin","rank":11111111111111111111111,"familyName":"Vega"}}}}"#,
        kept.join(","),
        id(&robin),
    );
    let ways = Ways {
        changes: Changes::Put,
        ..Ways::default()
    };
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &ways, Closing::Deactivate);
    let sends = Wrote(std::sync::Mutex::default(), there);
    let step = job(&app, &sends, &robin).await.unwrap();
    assert!(matches!(step, Step::Change { .. }), "{step:?}");
    let roy = Person {
        should: named(has(ROBIN, "Robin Roy"), "Robin", "Roy").should,
        ..robin
    };
    job(&app, &sends, &roy).await.unwrap();
    let wrote = sends.0.into_inner().unwrap();
    let as_before = [
        r#""rank":11111111111111111111111"#,
        r#""n":98765432109876543210987"#,
        r#""familyName":"Roy""#,
        r#""displayName":"Robin Roy""#,
    ];
    for part in kept.iter().chain(&as_before) {
        assert!(wrote.contains(part), "{part} in {wrote}");
    }
}
