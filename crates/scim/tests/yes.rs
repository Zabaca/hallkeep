//! What a person's yes to an account is good for, and for how long.

#![cfg(test)]

mod common;

use common::*;
use hallkeep_scim::{
    AppAccount, By, Changes, Closing, ExternalIds, Fault, Field, FindsByAddress, Person, Step,
    Unclear, Ways,
};
use serde_json::{Value, json};

const ROBIN: &str = "robin@example.com";
const KIM: &str = "kim@example.com";

/// Apps that do not take our id for an account that was there before.
fn never_take_ours() -> [(Quirks, Ways); 2] {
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
    let quirks = Quirks {
        external_ids: ExternalIds::NotKept,
        ..STRICT
    };
    [(LIKE_SLACK, as_made), (quirks, not)]
}

/// The person as they are kept after a yes to this account.
fn taken(person: &Person, account: &AppAccount) -> Person {
    let mut known_as = account.addresses.clone();
    known_as.push(account.user_name.clone());
    Person {
        account: Some(account.id.clone()),
        known_as,
        ..person.clone()
    }
}

#[tokio::test]
async fn the_first_yes_counts_for_good_where_an_app_never_takes_our_id() {
    for (quirks, ways) in never_take_ours() {
        let peer = StandIn::new(quirks);
        let app = app(&peer, &ways, Closing::Deactivate);
        peer.put_there(account(ROBIN, "Robin Old")).await;
        let robin = has(ROBIN, "Robin Vega");
        let first = app.look_up(&peer, &robin, NOW).await.unwrap();
        assert!(first.is_new_to_us());
        let account = app.take(&peer, &robin, &first, NOW).await.unwrap();
        let mut robin = taken(&robin, &account.unwrap());

        // Another name and another address, and then they leave.
        robin.should = has("robin.roy@example.com", "Robin Roy").should;
        let change = app.look_up(&peer, &robin, NOW).await.unwrap();
        let by_account = matches!(
            &change,
            Step::Change {
                by: By::Account,
                ..
            }
        );
        assert!(by_account && !change.is_new_to_us(), "{change:?}");
        app.take(&peer, &robin, &change, NOW).await.unwrap();
        let gone = left(&robin);
        let close = app.look_up(&peer, &gone, NOW).await.unwrap();
        assert!(matches!(close, Step::Close { .. }) && !close.is_new_to_us());
        assert_eq!(app.take(&peer, &gone, &close, NOW).await, Ok(None));
        assert_eq!(peer.all().await[0]["active"], false);
    }
}

/// The id was given out again, or somebody made the account into another person's.
#[tokio::test]
async fn a_yes_ends_when_nothing_in_the_account_is_theirs_any_more() {
    for (quirks, ways) in never_take_ours() {
        let peer = StandIn::new(quirks);
        let app = app(&peer, &ways, Closing::Deactivate);
        let there = peer.put_there(account(ROBIN, "Robin Vega")).await;
        let robin = has(ROBIN, "Robin Vega");
        let step = app.look_up(&peer, &robin, NOW).await.unwrap();
        let mut robin = taken(&robin, step.account().unwrap());
        // What an app does not say fits nobody.
        robin.known_as.push(String::new());
        let gone = left(&robin);
        let close = app.look_up(&peer, &gone, NOW).await.unwrap();
        assert!(matches!(
            close,
            Step::Close {
                by: By::Account,
                ..
            }
        ));

        // One of the two is enough: the user name alone, in other capitals.
        let kims =
            json!({ "emails": [{ "value": KIM, "primary": true }], "displayName": "Kim Lee" });
        peer.alter(&there, kims).await;
        peer.alter(&there, json!({ "userName": ROBIN.to_uppercase() }))
            .await;
        let still = app.look_up(&peer, &gone, NOW).await.unwrap();
        assert!(
            matches!(
                still,
                Step::Close {
                    by: By::Account,
                    ..
                }
            ),
            "{still:?}"
        );

        for name in [KIM, ""] {
            peer.alter(&there, json!({ "userName": name })).await;
            let before = peer.all().await;
            let step = app.look_up(&peer, &gone, NOW).await.unwrap();
            assert!(
                matches!(step, Step::Unclear(Unclear::NoLongerFits(_))),
                "{step:?}"
            );
            for step in [&step, &close] {
                let taken = app.take(&peer, &gone, step, NOW).await;
                assert_eq!(taken, Err(Fault::NotSure));
            }
            // Who should have one gets it only with another yes, and Kim is not kept from it.
            let again = app.look_up(&peer, &robin, NOW).await.unwrap();
            assert!(again.is_new_to_us(), "{again:?}");
            let kim = has(KIM, "Kim Lee");
            let both = preview(&app, &peer, &[gone.clone(), kim]).await;
            assert!(matches!(
                both.steps[0].1,
                Step::Unclear(Unclear::NoLongerFits(_))
            ));
            assert!(both.steps[1].1.account().is_some() && both.steps[1].1.is_new_to_us());
            assert_eq!((peer.writes(), peer.all().await), (0, before));
        }
    }
    // An app that takes our id has none in an account that we took over only when somebody took it out.
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    peer.put_there(account(ROBIN, "Robin Vega")).await;
    let robin = has(ROBIN, "Robin Vega");
    let step = app.look_up(&peer, &robin, NOW).await.unwrap();
    let gone = left(&taken(&robin, step.account().unwrap()));
    let close = app.look_up(&peer, &gone, NOW).await.unwrap();
    assert!(matches!(close, Step::Close { .. }) && close.is_new_to_us());
}

fn from_another_system() -> Value {
    with(
        account(ROBIN, "Robin Old"),
        json!({ "externalId": "other-system-7" }),
    )
}

/// An account that another login system made, with a person's yes for this one.
#[tokio::test]
async fn an_account_with_another_id_is_taken_over_only_by_a_yes_to_it() {
    for changes in [Changes::Patch, Changes::PatchTogether, Changes::Put] {
        let quirks = Quirks {
            patches: Some(changes).filter(|changes| *changes != Changes::Put),
            ..STRICT
        };
        let ways = Ways {
            changes,
            ..Ways::default()
        };
        let peer = StandIn::new(quirks);
        let app = app(&peer, &ways, Closing::Deactivate);
        let there = peer.put_there(from_another_system()).await;
        let robin = has(ROBIN, "Robin Vega");
        let step = app.look_up(&peer, &robin, NOW).await.unwrap();
        let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
            panic!("{step:?}")
        };
        assert_eq!(seen.external_id.as_deref(), Some("other-system-7"));
        assert_eq!(
            app.take(&peer, &robin, &step, NOW).await,
            Err(Fault::Unclear)
        );
        // Whoever left takes nothing over.
        let gone = left(&robin);
        let taken = app.take_over(&peer, &gone, seen, NOW).await;
        assert_eq!(taken, Err(Fault::Different));
        assert_eq!(peer.writes(), 0);

        let after = app.take_over(&peer, &robin, seen, NOW).await.unwrap();
        assert_eq!(after.external_id, Some(id(&robin)));
        assert_eq!(after.name.as_deref(), Some("Robin Vega"));
        assert_eq!(after.id.as_str(), there);
        // Once more, by a program that was stopped before it heard of it.
        assert_eq!(app.take_over(&peer, &robin, seen, NOW).await, Ok(after));
        assert_eq!((peer.writes(), peer.all().await.len()), (1, 1));
        // Nobody else gets it with the same yes.
        let kim = has(ROBIN, "Kim Lee");
        let taken = app.take_over(&peer, &kim, seen, NOW).await;
        assert_eq!(taken, Err(Fault::Different));
        assert_eq!(peer.writes(), 1);
    }
}

#[tokio::test]
async fn a_yes_is_to_the_account_as_it_was_seen() {
    let robin = has(ROBIN, "Robin Vega");
    for since in [
        json!({ "externalId": "other-system-8" }),
        json!({ "displayName": "Kim Lee" }),
        json!({ "active": false }),
        json!({ "externalId": null }),
    ] {
        let peer = StandIn::new(STRICT);
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        let there = peer.put_there(from_another_system()).await;
        let step = app.look_up(&peer, &robin, NOW).await.unwrap();
        let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
            panic!("{step:?}")
        };
        peer.alter(&there, since).await;
        let taken = app.take_over(&peer, &robin, seen, NOW).await;
        assert_eq!(taken, Err(Fault::Different));
        assert_eq!(peer.writes(), 0);
    }

    // By now they have the address of another account, and the yes was not to that one.
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    peer.put_there(from_another_system()).await;
    let kims = json!({ "externalId": "other-system-9" });
    peer.put_there(with(account(KIM, "Kim Lee"), kims)).await;
    let step = app.look_up(&peer, &robin, NOW).await.unwrap();
    let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
        panic!("{step:?}")
    };
    let moved = Person {
        should: has(KIM, "Robin Vega").should,
        ..robin.clone()
    };
    let taken = app.take_over(&peer, &moved, seen, NOW).await;
    assert_eq!((taken, peer.writes()), (Err(Fault::Different), 0));
}

/// Between the yes and the closing, the app gave the id to somebody else, and says whose it is of neither.
#[tokio::test]
async fn a_yes_to_close_one_account_closes_nobody_elses() {
    let robin = has(ROBIN, "Robin Vega");
    for closing in [Closing::Deactivate, Closing::Delete] {
        let peer = StandIn::new(STRICT);
        let app = app(&peer, &Ways::default(), closing);
        let there = peer.put_there(account(ROBIN, "Robin Vega")).await;
        let step = app.look_up(&peer, &robin, NOW).await.unwrap();
        let gone = left(&taken(&robin, step.account().unwrap()));
        let close = app.look_up(&peer, &gone, NOW).await.unwrap();
        assert!(matches!(close, Step::Close { .. }) && close.is_new_to_us());

        peer.alter(&there, account(KIM, "Kim Lee")).await;
        let before = peer.all().await;
        let taken = app.take(&peer, &gone, &close, NOW).await;
        assert_eq!(taken, Err(Fault::Different));
        assert_eq!((peer.writes(), peer.all().await), (0, before));

        // As it was seen, it is closed.
        peer.alter(&there, account(ROBIN, "Robin Vega")).await;
        assert_eq!(app.take(&peer, &gone, &close, NOW).await, Ok(None));
        assert_eq!(peer.writes(), 1);
    }
}

#[tokio::test]
async fn two_people_who_lead_to_one_account_are_both_said() {
    let robin = has(ROBIN, "Robin Vega");
    // Two people here lead to it, which is said before anybody is asked for a yes.
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let emails = json!({ "emails": [{ "value": ROBIN, "primary": true }, { "value": KIM }] });
    peer.put_there(with(from_another_system(), emails)).await;
    let people = [robin.clone(), has(KIM, "Kim Lee")];
    let several = Step::Unclear(Unclear::SeveralPeople(vec![people[1].id]));
    assert_eq!(preview(&app, &peer, &people).await.steps[0].1, several);
    let alone = app.look_up(&peer, &robin, NOW).await.unwrap();
    assert!(matches!(alone, Step::Unclear(Unclear::AnotherId(_))));
    assert_eq!(app.beside(&robin, &alone, &people), several);
}

/// An app that says yes and keeps the other id, or never takes ours.
#[tokio::test]
async fn an_account_that_keeps_the_other_id_is_not_taken_over() {
    let robin = has(ROBIN, "Robin Vega");
    let quirks = Quirks {
        external_ids: ExternalIds::KeptAsMade,
        ..STRICT
    };
    for (external_ids, expected, writes) in [
        (ExternalIds::Kept, Fault::NotSure, 1),
        (ExternalIds::KeptAsMade, Fault::Unclear, 0),
    ] {
        let peer = StandIn::new(quirks);
        let ways = Ways {
            external_ids,
            ..Ways::default()
        };
        let app = app(&peer, &ways, Closing::Deactivate);
        peer.put_there(from_another_system()).await;
        let step = app.look_up(&peer, &robin, NOW).await.unwrap();
        let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
            panic!("{step:?}")
        };
        let taken = app.take_over(&peer, &robin, seen, NOW).await;
        assert_eq!((taken, peer.writes()), (Err(expected), writes));
    }

    // Stopped after each request, and tried again.
    for how in EVERY_WAY {
        for after in 0..12 {
            let peer = StandIn::new(STRICT);
            let app = app(&peer, &Ways::default(), Closing::Deactivate);
            peer.put_there(from_another_system()).await;
            let step = app.look_up(&peer, &robin, NOW).await.unwrap();
            let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
                panic!("{step:?}")
            };
            let way = Breaks {
                peer: &peer,
                how,
                after,
                asked: std::sync::atomic::AtomicUsize::new(0),
                died: tokio::sync::Notify::new(),
            };
            let done = tokio::select! {
                done = app.take_over(&way, &robin, seen, NOW) => Some(done),
                () = way.died.notified() => None,
            };
            if let Some(Err(fault)) = done {
                assert_eq!(fault, Fault::NoAnswer, "{how:?} {after}");
            }
            let again = app.take_over(&peer, &robin, seen, NOW).await.unwrap();
            assert_eq!(again.external_id, Some(id(&robin)));
            assert_eq!(
                field_of(&app.look_up(&peer, &robin, NOW).await.unwrap()),
                []
            );
            assert_eq!(peer.all().await.len(), 1);
        }
    }
}

fn field_of(step: &Step) -> Vec<Field> {
    match step {
        Step::Matched { .. } => Vec::new(),
        Step::Change { differences, .. } => differences.iter().map(|one| one.field).collect(),
        other => panic!("{other:?}"),
    }
}
