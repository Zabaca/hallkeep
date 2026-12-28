//! The same cases against every kind of app: `scim2-server`, which others wrote (`scripts/test-scim`), and
//! stand-ins that behave as Slack and GitHub say they do.

#![cfg(test)]

mod common;

use common::*;
use hallkeep_scim::{
    By, Changes, Closing, ExternalIds, Fault, Field, FindsByAddress, Person, Step, Unclear, Ways,
};
use serde_json::{Value, json};

const ROBIN: &str = "robin@example.com";
const KIM: &str = "kim@example.com";
const LEE: &str = "lee@example.com";
const SAM: &str = "sam@example.com";

fn slack() -> (Quirks, Ways) {
    let ways = Ways {
        external_ids: ExternalIds::KeptAsMade,
        keeps_user_name: false,
        finds_by_external_id: false,
        finds_by_address: FindsByAddress::Email,
        ..Ways::default()
    };
    (LIKE_SLACK, ways)
}

fn github(changes: Changes) -> (Quirks, Ways) {
    let ways = Ways {
        finds_by_address: FindsByAddress::Never,
        changes,
        ..Ways::default()
    };
    (LIKE_GITHUB, ways)
}

/// Every stand-in with the ways that fit it.
fn stand_ins() -> Vec<(&'static str, Quirks, Ways)> {
    let patches = |patches| Quirks { patches, ..STRICT };
    let changes = |changes| Ways {
        changes,
        ..Ways::default()
    };
    let (slack, slacks) = slack();
    let (github, githubs) = self::github(Changes::Patch);
    vec![
        ("strict", STRICT, Ways::default()),
        (
            "all fields together",
            patches(Some(Changes::PatchTogether)),
            changes(Changes::PatchTogether),
        ),
        ("no PATCH", patches(None), changes(Changes::Put)),
        ("like Slack", slack, slacks),
        ("like GitHub", github, githubs),
        ("like GitHub, by PUT", github, self::github(Changes::Put).1),
        (
            "keeps no id of ours",
            Quirks {
                external_ids: ExternalIds::NotKept,
                filters: &["userName", "emails.value"],
                ..STRICT
            },
            Ways {
                external_ids: ExternalIds::NotKept,
                ..Ways::default()
            },
        ),
        (
            "frees the address of a closed account",
            Quirks {
                closed_holds: false,
                ..STRICT
            },
            Ways {
                closed_holds_address: false,
                ..Ways::default()
            },
        ),
        (
            "answers with nothing",
            Quirks {
                says_nothing: true,
                ..STRICT
            },
            Ways::default(),
        ),
    ]
}

async fn every_case<P: Peer>(name: &str, new: impl AsyncFn() -> P, ways: &Ways) {
    println!("{name}");
    a_first_connection(&new().await, ways).await;
    what_is_there_stays(&new().await, ways).await;
    a_closed_account_opens_again(&new().await, ways).await;
    what_was_seen_before_is_not_done_blindly(&new().await, ways).await;
    a_name_cannot_end_a_filter_or_a_path(&new().await, ways).await;
    for how in EVERY_WAY {
        stopped_at_each_request(&new, ways, how).await;
    }
}

#[tokio::test]
async fn stand_ins_pass_every_case() {
    for (name, quirks, ways) in stand_ins() {
        every_case(name, async || StandIn::new(quirks), &ways).await;
    }
}

#[tokio::test]
#[ignore = "scripts/test-scim starts the server"]
async fn a_server_that_others_wrote_passes_every_case() {
    for changes in [Changes::Patch, Changes::PatchTogether, Changes::Put] {
        let ways = Ways {
            changes,
            ..Ways::default()
        };
        every_case(&format!("theirs, {changes:?}"), Theirs::new, &ways).await;
        let ways = Ways {
            finds_by_address: FindsByAddress::Never,
            ..ways
        };
        every_case(
            &format!("theirs, {changes:?}, by its list"),
            Theirs::new,
            &ways,
        )
        .await;
    }
}

fn find<'a>(all: &'a [Value], address: &str) -> Vec<&'a Value> {
    let has = |one: &&Value| {
        let emails = one["emails"].as_array().unwrap();
        emails.iter().any(|email| {
            let value = email["value"].as_str().unwrap();
            value.eq_ignore_ascii_case(address)
        })
    };
    all.iter().filter(has).collect()
}

fn is_open(account: &Value) -> bool {
    account["active"] == json!(true)
}

/// Without what the app itself writes when it is changed.
fn told(all: &[Value]) -> Vec<Value> {
    let mut all = all.to_vec();
    for one in &mut all {
        one.as_object_mut().unwrap().remove("meta");
    }
    all
}

/// With both names said, since one of the apps takes nobody without.
fn has(address: &str, name: &str) -> Person {
    let (given, family) = name.rsplit_once(' ').unwrap();
    named(common::has(address, name), given, family)
}

/// Look, preview, act. Whoever is not known here is not touched.
async fn a_first_connection(peer: &impl Peer, ways: &Ways) {
    let app = app(peer, ways, Closing::Deactivate);
    app.check(peer, NOW).await.unwrap();
    let [robin, kim, lee] = [
        (ROBIN, "Robin Vega"),
        (KIM, "Kim de Vries"),
        (LEE, "Lee Park"),
    ]
    .map(|(address, name)| has(address, name));
    let kim = named(kim, "Kim", "de Vries");
    // In other capitals and under an older name.
    let robins = account("Robin@Example.COM", "Robin Old");
    let robins = peer.put_there(robins).await;
    let sams = peer.put_there(account(SAM, "Sam Ito")).await;
    // Of the same person twice, as an app has it that lets two accounts have one address.
    let twice = json!({ "userName": "lee.old" });
    let mut lees = vec![peer.put_there(account(LEE, "Lee Park")).await];
    lees.push(peer.put_there(with(account(LEE, "Lee Park"), twice)).await);
    lees.sort();
    // Whoever left, and has an account from us still.
    let gone = has("jo@example.com", "Jo Blum");
    let ours = json!({ "externalId": id(&gone) });
    let gones = peer
        .put_there(with(account("jo@example.com", "Jo Blum"), ours))
        .await;
    let mut gone = left(&gone);
    if ways.external_ids == ExternalIds::NotKept {
        gone.account = Some(gones.clone().try_into().unwrap());
    }

    let before = peer.all().await;
    let mut people = vec![robin, kim, lee, gone];
    let first = preview(&app, peer, &people).await;
    assert_eq!(
        told(&peer.all().await),
        told(&before),
        "looking changes nothing"
    );
    assert_eq!(first.unread, 0);
    let not_known: Vec<_> = first.not_known.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(not_known, [&sams]);
    let steps: Vec<_> = first.steps.iter().map(|(_, step)| step).collect();
    let Step::Change {
        account: there,
        by: By::Address,
        differences,
        ..
    } = steps[0]
    else {
        panic!("{:?}", steps[0])
    };
    assert_eq!(there.id.as_str(), robins);
    let name = differences
        .iter()
        .find(|one| one.field == Field::Name)
        .unwrap();
    assert_eq!(name.from.as_deref(), Some("Robin Old"));
    assert_eq!(name.to, "Robin Vega");
    // Capitals alone are no difference.
    let of_address = [Field::UserName, Field::Address];
    assert!(
        !differences
            .iter()
            .any(|one| of_address.contains(&one.field))
    );
    assert!(steps[0].waits_for_a_person());
    assert!(matches!(steps[1], Step::Make(_)) && !steps[1].waits_for_a_person());
    let Step::Unclear(Unclear::SeveralAccounts(several)) = steps[2] else {
        panic!("{:?}", steps[2])
    };
    let mut several: Vec<_> = several.iter().map(|id| id.as_str().to_owned()).collect();
    several.sort();
    assert_eq!(several, lees);
    assert!(matches!(steps[3], Step::Close { .. }) && !steps[3].waits_for_a_person());

    for (person, (_, step)) in people.iter_mut().zip(&first.steps) {
        // The same alone as in the whole list.
        assert_eq!(
            app.look_up(peer, person, &nobody(), NOW).await.unwrap(),
            *step
        );
        let taken = take(&app, peer, person, step).await;
        if matches!(step, Step::Unclear(_)) {
            assert_eq!(taken, Err(Fault::Unclear));
            continue;
        }
        let after = taken.unwrap();
        person.account = after.map(|account| account.id).or(person.account.take());
    }
    let all = peer.all().await;
    assert_eq!(find(&all, SAM), find(&before, SAM));
    assert_eq!(
        told(&all)
            .iter()
            .filter(|one| lees.contains(&one["id"].as_str().unwrap().to_owned()))
            .count(),
        2
    );
    let kims = find(&all, KIM);
    assert_eq!(kims.len(), 1);
    assert_eq!(kims[0]["name"]["familyName"], "de Vries");
    assert_eq!(kims[0]["displayName"], "Kim de Vries");
    if ways.external_ids != ExternalIds::NotKept {
        assert_eq!(kims[0]["externalId"], id(&people[1]));
    }
    assert!(is_open(kims[0]) && !is_open(find(&all, "jo@example.com")[0]));
    assert_eq!(find(&all, ROBIN)[0]["displayName"], "Robin Vega");

    let second = preview(&app, peer, &people).await;
    let steps: Vec<_> = second.steps.iter().map(|(_, step)| step).collect();
    assert!(matches!(steps[0], Step::Matched { .. }), "{:?}", steps[0]);
    assert!(matches!(steps[1], Step::Matched { .. }), "{:?}", steps[1]);
    assert!(matches!(steps[2], Step::Unclear(_)));
    assert_eq!(steps[3], &Step::Nothing);
    assert_ne!(first.print, second.print);
    assert_eq!(second.print, preview(&app, peer, &people).await.print);
    // It can be kept and read again.
    let kept = serde_json::to_string(&second).unwrap();
    assert_eq!(
        serde_json::from_str::<hallkeep_scim::Preview>(&kept).unwrap(),
        second
    );
}

/// What the app has beside what we tell it, also where PUT erases what is left out.
async fn what_is_there_stays(peer: &impl Peer, ways: &Ways) {
    let app = app(peer, ways, Closing::Deactivate);
    let robin = has(ROBIN, "Robin Vega");
    let extra = json!({
        "externalId": id(&robin),
        "title": "Dentist",
        "emails": [
            { "value": "old@example.com", "type": "work", "primary": true },
            { "value": "home@example.org", "type": "home", "primary": false },
        ],
        "name": { "formatted": "Robin Old", "givenName": "Robin", "familyName": "Old", "middleName": "J" },
    });
    let theirs = peer
        .put_there(with(account("old@example.com", "Robin Old"), extra))
        .await;
    let mut robin = robin;
    robin.account = Some(theirs.try_into().unwrap());
    robin.known_as = vec!["old@example.com".to_owned()];
    let step = job(&app, peer, &robin).await.unwrap();
    assert!(
        matches!(
            step,
            Step::Change {
                by: By::Account | By::ExternalId,
                ..
            }
        ),
        "{step:?}"
    );
    let all = peer.all().await;
    assert_eq!(all.len(), 1);
    let now = &all[0];
    assert_eq!(now["title"], "Dentist");
    assert_eq!(now["name"]["middleName"], "J");
    assert_eq!(now["name"]["formatted"], "Robin Vega");
    assert_eq!(now["name"]["familyName"], "Vega");
    let emails: Vec<_> = now["emails"].as_array().unwrap().iter().collect();
    let emails: Vec<_> = emails
        .iter()
        .map(|one| {
            (
                one["value"].as_str().unwrap(),
                one["primary"] == json!(true),
            )
        })
        .collect();
    assert_eq!(emails, [(ROBIN, true), ("home@example.org", false)]);
    let again = app.look_up(peer, &robin, &nobody(), NOW).await.unwrap();
    assert!(matches!(again, Step::Matched { .. }), "{again:?}");
    // The other address of theirs becomes the main one, and is there once.
    let home = has("home@example.org", "Robin Vega");
    robin.should = home.should;
    job(&app, peer, &robin).await.unwrap();
    let all = peer.all().await;
    let emails = all[0]["emails"].as_array().unwrap();
    assert_eq!(
        emails
            .iter()
            .filter(|one| one["value"] == "home@example.org")
            .count(),
        1
    );
    let again = app.look_up(peer, &robin, &nobody(), NOW).await.unwrap();
    assert!(matches!(again, Step::Matched { .. }), "{again:?}");
}

async fn a_closed_account_opens_again(peer: &impl Peer, ways: &Ways) {
    let app = app(peer, ways, Closing::Deactivate);
    let mut robin = has(ROBIN, "Robin Vega");
    job(&app, peer, &robin).await.unwrap();
    let made = peer.all().await[0]["id"].as_str().unwrap().to_owned();
    robin.account = Some(made.clone().try_into().unwrap());
    let gone = left(&robin);
    for _ in 0..2 {
        job(&app, peer, &gone).await.unwrap();
        let all = peer.all().await;
        assert!(all.len() == 1 && !is_open(&all[0]), "{all:?}");
    }
    let step = job(&app, peer, &robin).await.unwrap();
    let Step::Change { differences, .. } = &step else {
        panic!("{step:?}")
    };
    assert_eq!(differences.len(), 1);
    assert_eq!(
        (differences[0].field, differences[0].to.as_str()),
        (Field::Active, "true")
    );
    job(&app, peer, &gone).await.unwrap();

    // Somebody else gets the address: their account is another one only where the app allows it.
    let next = has(ROBIN, "Robin Roy");
    let step = app.look_up(peer, &next, &nobody(), NOW).await.unwrap();
    let taken = take(&app, peer, &next, &step).await;
    assert_eq!(taken.is_err(), matches!(step, Step::Unclear(_)));
    let all = peer.all().await;
    if ways.closed_holds_address {
        assert_eq!(all.len(), 1);
        if ways.external_ids == ExternalIds::NotKept {
            assert!(step.waits_for_a_person(), "{step:?}");
        } else {
            let Step::Unclear(Unclear::AnotherId(there)) = step else {
                panic!("{step:?}")
            };
            assert_eq!(there.external_id, Some(id(&robin)));
            assert!(!is_open(&all[0]));
        }
    } else {
        assert!(matches!(step, Step::Make(_)));
        assert_eq!(all.len(), 2);
        let olds = all.iter().find(|one| one["id"] == made).unwrap();
        assert!(!is_open(olds));
    }
}

/// Between the look and the act something else happened.
async fn what_was_seen_before_is_not_done_blindly(peer: &impl Peer, ways: &Ways) {
    let app = app(peer, ways, Closing::Deactivate);
    let look = async |person: &Person| app.look_up(peer, person, &nobody(), NOW).await.unwrap();
    let take = async |person: &Person, step: &Step| take(&app, peer, person, step).await;

    // Somebody made the account in the app meanwhile.
    let robin = has(ROBIN, "Robin Vega");
    let make = look(&robin).await;
    let theirs = peer.put_there(account(ROBIN, "Robin Vega")).await;
    let before = told(&peer.all().await);
    assert_eq!(take(&robin, &make).await, Err(Fault::Different));
    // Somebody renamed it there, or here.
    let other = with(json!({}), json!({ "displayName": "Robin V." }));
    peer.alter(&theirs, other).await;
    let change = look(&robin).await;
    peer.alter(&theirs, json!({ "displayName": "R. Vega" }))
        .await;
    let now = told(&peer.all().await);
    assert_eq!(take(&robin, &change).await, Err(Fault::Different));
    let mut renamed = robin.clone();
    renamed.should = has(ROBIN, "Robin Roy").should;
    assert_eq!(take(&renamed, &make).await, Err(Fault::Different));
    let change = look(&robin).await;
    assert_eq!(take(&renamed, &change).await, Err(Fault::Different));
    // Who has left gets nothing any more, and who came back is not closed.
    assert_eq!(take(&left(&robin), &change).await, Err(Fault::Different));
    assert_eq!(take(&left(&robin), &make).await, Err(Fault::Different));
    assert_eq!(told(&peer.all().await), now);
    assert_eq!(before.len(), now.len());

    let mut gone = left(&robin);
    gone.account = Some(theirs.clone().try_into().unwrap());
    let close = look(&gone).await;
    assert!(matches!(close, Step::Close { .. }));
    let mut back = robin.clone();
    back.account = gone.account.clone();
    assert_eq!(take(&back, &close).await, Err(Fault::Different));
    // Another system says by now that the account is somebody else's.
    if ways.external_ids == ExternalIds::Kept {
        peer.alter(&theirs, json!({ "externalId": "another" }))
            .await;
        assert_eq!(take(&gone, &close).await, Err(Fault::Different));
        assert!(is_open(&peer.all().await[0]));
        assert!(matches!(
            look(&gone).await,
            Step::Unclear(Unclear::AnotherId(_))
        ));
        peer.alter(&theirs, json!({ "externalId": id(&gone) }))
            .await;
    }
    // A new name is no reason to leave it open.
    let close = look(&gone).await;
    peer.alter(&theirs, json!({ "displayName": "Someone" }))
        .await;
    assert_eq!(take(&gone, &close).await, Ok(None));
    assert!(!is_open(&peer.all().await[0]));
    assert_eq!(take(&gone, &close).await, Ok(None));
}

/// Refusals: an address or an id that would lead to somebody else's account.
async fn a_name_cannot_end_a_filter_or_a_path(peer: &impl Peer, ways: &Ways) {
    let app = app(peer, ways, Closing::Deactivate);
    peer.put_there(account(SAM, "Sam Ito")).await;
    let before = peer.all().await;
    for odd in [
        "o'neil+a%41&count=0@example.com",
        "a#b?c=d/e@example.com",
        "x{}|~`!$^*=@example.com",
    ] {
        let person = has(odd, "Pat \"\\ O'Neil");
        job(&app, peer, &person).await.unwrap();
        let all = peer.all().await;
        assert_eq!(find(&all, odd).len(), 1, "{odd}");
        let step = app.look_up(peer, &person, &nobody(), NOW).await.unwrap();
        assert!(matches!(step, Step::Matched { .. }), "{step:?}");
    }
    let mut robin = left(&has(ROBIN, "Robin Vega"));
    let sams = before[0]["id"].as_str().unwrap();
    for id in [
        format!("x/../{sams}"),
        format!("../Users/{sams}"),
        format!("{sams}?a"),
        format!("{sams}#"),
        "%2e%2e".to_owned(),
    ] {
        robin.account = Some(id.try_into().unwrap());
        let step = app.look_up(peer, &robin, &nobody(), NOW).await;
        assert!(matches!(step, Ok(Step::Nothing) | Err(_)), "{step:?}");
    }
    assert_eq!(find(&peer.all().await, SAM), find(&before, SAM));
}

/// Making, changing and closing, each stopped after every request there is, and then tried again.
async fn stopped_at_each_request<P: Peer>(new: &impl AsyncFn() -> P, ways: &Ways, how: How) {
    for work in ["make", "change", "close", "delete"] {
        let mut is_through = false;
        for after in 0..40 {
            let peer = new().await;
            let closing = match work {
                "delete" => Closing::Delete,
                _ => Closing::Deactivate,
            };
            let app = app(&peer, ways, closing);
            let mut person = has(ROBIN, "Robin Vega");
            if work != "make" {
                job(&app, &peer, &person).await.unwrap();
                let made = peer.all().await[0]["id"].as_str().unwrap().to_owned();
                person.account = Some(made.try_into().unwrap());
            }
            match work {
                "change" => person.should = has("robin.roy@example.com", "Robin Roy").should,
                "close" | "delete" => person = left(&person),
                _ => {}
            }
            let (asked, done) = broken(&peer, &app, &person, how, after).await;
            assert!(asked < 40, "{work} {how:?} {after}: {asked}");
            if matches!(done, Some(Ok(_))) {
                is_through |= asked <= after;
            }
            if let Some(Err(fault)) = done {
                assert_eq!(fault, Fault::NoAnswer, "{work} {how:?} {after}");
            }
            assert!(peer.all().await.len() <= 1);

            let again = job(&app, &peer, &person).await;
            assert!(again.is_ok(), "{work} {how:?} {after}: {again:?}");
            let all = peer.all().await;
            match work {
                "close" => assert!(all.len() == 1 && !is_open(&all[0]), "{all:?}"),
                "delete" => assert!(all.iter().all(|one| !is_open(one)), "{all:?}"),
                _ => {
                    assert_eq!(all.len(), 1, "{work} {how:?} {after}: {all:?}");
                    assert!(is_open(&all[0]));
                    let step = app.look_up(&peer, &person, &nobody(), NOW).await.unwrap();
                    assert!(matches!(step, Step::Matched { .. }), "{step:?}");
                }
            }
            if is_through {
                break;
            }
        }
        assert!(is_through, "{work} never came to its end");
    }
}
