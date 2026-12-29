//! Apps that say what is not so, in every way of asking them. Nobody is called closed who is not, and
//! nobody else's account is taken.

#![cfg(test)]

mod common;

use common::*;
use hallkeep_scim::{
    Answer, App, By, Changes, Closing, ExternalIds, Fault, FindsByAddress, Listing, Method,
    NotSent, Person, Request, Sends, Should, Step, Unclear, Ways,
};
use serde_json::{Value, json};

const ROBIN: &str = "robin@example.com";
const KIM: &str = "kim@example.com";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lie {
    /// None, to see that the tests see something.
    None,
    /// Something on the way answers everything with a page of its own.
    NothingIsThere,
    /// The account by itself is not there, as the standard says it, and the list has it.
    OneIsNotThere,
    /// The same, with a page of its own.
    OneIsNotThereAsPage,
    /// A change is answered as if it was done.
    SaysDone,
    /// Two on each page, the second of them once more on the next.
    PagesOverlap,
    /// The list has everybody but this one.
    LeavesOut,
    /// It says how many are on the page, and not how many there are.
    CountsThePage,
}

const LIES: [Lie; 8] = [
    Lie::None,
    Lie::NothingIsThere,
    Lie::OneIsNotThere,
    Lie::OneIsNotThereAsPage,
    Lie::SaysDone,
    Lie::PagesOverlap,
    Lie::LeavesOut,
    Lie::CountsThePage,
];

/// An app that lies about one account.
struct Lies<'a> {
    peer: &'a StandIn,
    lie: Lie,
    about: String,
}

fn answer(status: u16, body: &str) -> Answer {
    Answer {
        status,
        retry_after: None,
        body: body.as_bytes().to_vec(),
    }
}

fn not_there() -> Answer {
    let schema = "urn:ietf:params:scim:api:messages:2.0:Error";
    answer(
        404,
        &json!({ "schemas": [schema], "status": "404" }).to_string(),
    )
}

fn list(total: usize, accounts: &[Value]) -> Answer {
    answer(
        200,
        &json!({ "totalResults": total, "Resources": accounts }).to_string(),
    )
}

impl Sends for Lies<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let page = "<html>not found</html>";
        let is_one = !request.address.path().ends_with("/Users");
        let is_about = request.address.path().ends_with(&self.about);
        let query: Vec<_> = request.address.query_pairs().into_owned().collect();
        let is_list = !is_one && request.method == Method::Get;
        let is_whole = !query.iter().any(|(name, _)| name == "filter");
        match self.lie {
            Lie::NothingIsThere => return Ok(answer(404, page)),
            Lie::OneIsNotThere if is_about && request.method == Method::Get => {
                return Ok(not_there());
            }
            Lie::OneIsNotThereAsPage if is_about && request.method == Method::Get => {
                return Ok(answer(404, page));
            }
            Lie::SaysDone if is_one && request.method != Method::Get => {
                let all = self.peer.all().await;
                let mut one = all.into_iter().find(|one| one["id"] == self.about).unwrap();
                one["active"] = json!(false);
                return Ok(answer(200, &one.to_string()));
            }
            Lie::PagesOverlap if is_list && is_whole => {
                let start = query.iter().find(|(name, _)| name == "startIndex");
                let start: usize = start.unwrap().1.parse().unwrap();
                let all = self.peer.all().await;
                let from = (start - 1) - (start - 1) / 2;
                let page: Vec<_> = all.iter().skip(from).take(2).cloned().collect();
                let is_beyond = start > all.len();
                return Ok(list(all.len(), if is_beyond { &[] } else { &page }));
            }
            _ => {}
        }
        let answered = self.peer.send(request).await?;
        if !is_list || !matches!(self.lie, Lie::LeavesOut | Lie::CountsThePage) {
            return Ok(answered);
        }
        let mut body: Value = serde_json::from_slice(&answered.body).unwrap();
        let resources = body["Resources"].as_array_mut().unwrap();
        if self.lie == Lie::LeavesOut {
            let before = resources.len();
            resources.retain(|one| one["id"] != self.about);
            let left = before - resources.len();
            let total = body["totalResults"].as_u64().unwrap();
            body["totalResults"] = json!(total - left as u64);
        } else {
            body["totalResults"] = json!(resources.len());
        }
        Ok(answer(200, &body.to_string()))
    }
}

fn ways() -> Vec<(Quirks, Ways)> {
    let usual = Ways::default();
    let by_list = Ways {
        finds_by_external_id: false,
        finds_by_address: FindsByAddress::Never,
        ..usual.clone()
    };
    vec![
        (STRICT, usual.clone()),
        (STRICT, by_list.clone()),
        (
            STRICT,
            Ways {
                changes: Changes::Put,
                ..usual.clone()
            },
        ),
        (
            LIKE_SLACK,
            Ways {
                external_ids: ExternalIds::KeptAsMade,
                keeps_user_name: false,
                ..by_list
            },
        ),
        (
            Quirks {
                external_ids: ExternalIds::NotKept,
                ..STRICT
            },
            Ways {
                external_ids: ExternalIds::NotKept,
                ..usual
            },
        ),
    ]
}

fn open_ids(all: &[Value]) -> Vec<String> {
    let open = all.iter().filter(|one| one["active"] != json!(false));
    open.map(|one| one["id"].as_str().unwrap().to_owned())
        .collect()
}

fn keeps(person: &Person, account: &str) -> Person {
    Person {
        account: Some(account.to_owned().try_into().unwrap()),
        ..person.clone()
    }
}

/// Whatever an app says: who is said to be out is out, or it is said that nobody knows.
#[tokio::test]
async fn nobody_is_called_closed_whose_account_is_open() {
    let mut said = 0;
    for (quirks, ways) in ways() {
        for lie in LIES {
            for closing in [Closing::Deactivate, Closing::Delete] {
                let peer = StandIn::new(Quirks { page: 3, ..quirks });
                for n in 0..3 {
                    peer.put_there(account(&format!("p{n}@example.com"), "A Person"))
                        .await;
                }
                let robin = has(ROBIN, "Robin Vega");
                let ours = json!({ "externalId": id(&robin) });
                let theirs = with(account(ROBIN, "Robin Vega"), ours);
                let about = peer.put_there(theirs).await;
                let app = app(&peer, &ways, closing);
                let gone = left(&keeps(&robin, &about));
                let well = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
                assert!(matches!(well, Step::Close { .. }), "{well:?}");
                let lies = Lies {
                    peer: &peer,
                    lie,
                    about: about.clone(),
                };
                let case = format!("{lie:?} {closing:?} {ways:?}");
                let is_in = || async { open_ids(&peer.all().await).contains(&about) };

                // What is said without anything being done.
                let mut listing = Listing::new();
                if app.read_on(&lies, &mut listing, NOW).await.is_ok() {
                    let people = std::slice::from_ref(&gone);
                    let unasked = app.preview(people, &nobody(), &listing).unwrap();
                    assert_ne!(unasked.steps[0].1, Step::Nothing, "{case}");
                    if app.ask_for(&lies, people, &mut listing, NOW).await.is_ok() {
                        let whole = app.preview(people, &nobody(), &listing).unwrap();
                        assert_ne!(whole.steps[0].1, Step::Nothing, "{case}");
                        let is_left_out = matches!(lie, Lie::LeavesOut | Lie::PagesOverlap);
                        assert_eq!(!whole.left_out.is_empty(), is_left_out, "{case}");
                    }
                }
                let looked = app.look_up(&lies, &gone, &nobody(), NOW).await;
                assert_ne!(looked, Ok(Step::Nothing), "{case}");

                let done = take(&app, &lies, &gone, &well).await;
                if done.is_ok() {
                    said += 1;
                    assert!(!is_in().await, "{case}");
                }
                let is_lie = !matches!(
                    lie,
                    Lie::None | Lie::PagesOverlap | Lie::LeavesOut | Lie::CountsThePage
                );
                assert!(done.is_err() || !is_lie, "{case}");
                if lie == Lie::SaysDone {
                    assert_eq!(done, Err(Fault::StillOpen), "{case}");
                }
                if lie == Lie::None {
                    assert_eq!(done, Ok(None), "{case}");
                    assert_eq!(
                        app.look_up(&peer, &gone, &nobody(), NOW).await,
                        Ok(Step::Nothing)
                    );
                }
            }
        }
    }
    assert!(said > 20, "{said}");
}

/// Who left and is not known by the app's id: a list that is short may have them.
#[tokio::test]
async fn a_list_with_fewer_than_it_says_is_not_whole() {
    let peer = StandIn::new(STRICT);
    for n in 0..3 {
        peer.put_there(account(&format!("p{n}@example.com"), "A Person"))
            .await;
    }
    let robin = has(ROBIN, "Robin Vega");
    let ours = json!({ "externalId": id(&robin) });
    let about = peer
        .put_there(with(account(ROBIN, "Robin Vega"), ours))
        .await;
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let read = async |lie| {
        let lies = Lies {
            peer: &peer,
            lie,
            about: about.clone(),
        };
        let mut listing = Listing::new();
        app.read_on(&lies, &mut listing, NOW).await.unwrap();
        listing
    };
    let listing = read(Lie::PagesOverlap).await;
    assert!(!listing.is_whole());
    let preview = app.preview(&[left(&robin)], &nobody(), &listing).unwrap();
    assert_eq!(preview.unread, 1);
    assert_eq!(preview.steps[0].1, Step::Unclear(Unclear::LeftOut));
    // One who is to get an account is looked up first, so nothing is made beside it.
    let first = app
        .preview(std::slice::from_ref(&robin), &nobody(), &listing)
        .unwrap();
    assert!(matches!(first.steps[0].1, Step::Make(_)));

    // Of 150, 100 on a page, and the app counts the page.
    for n in 3..149 {
        peer.put_there(account(&format!("p{n}@example.com"), "A Person"))
            .await;
    }
    let listing = read(Lie::CountsThePage).await;
    assert!(listing.is_whole());
    let preview = app.preview(&[robin], &nobody(), &listing).unwrap();
    assert_eq!((preview.not_known.len(), preview.unread), (149, 0));
}

/// Where a list is all there is to look in, a short one makes nobody.
#[tokio::test]
async fn nobody_is_made_beside_an_account_that_a_list_may_leave_out() {
    let peer = StandIn::new(STRICT);
    for address in ["p1@example.com", KIM, "p2@example.com", ROBIN] {
        peer.put_there(account(address, "Robin Vega")).await;
    }
    let ways = Ways {
        finds_by_external_id: false,
        finds_by_address: FindsByAddress::Never,
        ..Ways::default()
    };
    let app = app(&peer, &ways, Closing::Deactivate);
    let lies = Lies {
        peer: &peer,
        lie: Lie::PagesOverlap,
        about: String::from("none"),
    };
    let robin = has(ROBIN, "Robin Vega");
    let looked = app.look_up(&lies, &robin, &nobody(), NOW).await;
    assert_eq!(looked, Ok(Step::Unclear(Unclear::LeftOut)));
    let Should::Have(profile) = robin.should.clone() else {
        panic!("they should have one")
    };
    let made = take(&app, &lies, &robin, &Step::Make(profile)).await;
    assert_eq!(made, Err(Fault::NotSure));
    assert_eq!(peer.writes(), 0);
}

/// The id that is kept was given out again, or somebody else has the account by now.
#[tokio::test]
async fn an_account_that_is_somebody_elses_by_now_is_not_touched() {
    let kim = has(KIM, "Kim Lee");
    for foreign in [id(&kim), "other-system-7".to_owned()] {
        for (quirks, ways) in ways() {
            if ways.external_ids == ExternalIds::NotKept {
                continue;
            }
            let peer = StandIn::new(quirks);
            let theirs = json!({ "externalId": foreign });
            let kims = peer.put_there(with(account(KIM, "Kim Lee"), theirs)).await;
            let before = peer.all().await;
            let app = app(&peer, &ways, Closing::Deactivate);
            let robin = keeps(&has(ROBIN, "Robin Vega"), &kims);
            for person in [robin.clone(), left(&robin)] {
                let step = app.look_up(&peer, &person, &nobody(), NOW).await.unwrap();
                let Step::Unclear(Unclear::AnotherId(there)) = &step else {
                    panic!("{step:?}")
                };
                assert_eq!(there.external_id.as_ref(), Some(&foreign));
                // With Kim beside them it can be said whose it is, and Kim goes on.
                let both = [person.clone(), kim.clone()];
                let whole = preview(&app, &peer, &both).await;
                if foreign == id(&kim) {
                    let kims = ("another", vec![kim.id.into()], Some(kims.as_str()));
                    assert_eq!(whose(&whole.steps[0].1), kims);
                    assert!(!matches!(whole.steps[1].1, Step::Unclear(_)));
                }
                // Not with a step from before either.
                let was = json!({ "externalId": id(&robin) });
                let old = StandIn::new(quirks);
                old.put_there(with(account(KIM, "Kim Lee"), was)).await;
                let step = app.look_up(&old, &person, &nobody(), NOW).await.unwrap();
                assert!(step.account().is_some(), "{step:?}");
                let taken = take(&app, &peer, &person, &step).await;
                assert_eq!(taken, Err(Fault::Different));
            }
            assert_eq!((peer.writes(), peer.all().await), (0, before));
        }
    }
}

/// To keep the id of a match is to take the account over, so it is looked at once more.
#[tokio::test]
async fn a_match_is_read_again_before_it_is_taken() {
    for (quirks, ways) in ways() {
        let peer = StandIn::new(quirks);
        let a1 = peer.put_there(account(ROBIN, "Robin Vega")).await;
        let app = app(&peer, &ways, Closing::Deactivate);
        let robin = has(ROBIN, "Robin Vega");
        let mut step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        if ways.external_ids == ExternalIds::Kept {
            // Such an app is told our id, and that is no match yet.
            take(&app, &peer, &robin, &step).await.unwrap();
            step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        }
        assert!(matches!(step, Step::Matched { .. }), "{step:?}");
        let taken = take(&app, &peer, &robin, &step).await.unwrap();
        assert_eq!(taken.unwrap().id.as_str(), a1);
        let kims = with(account(KIM, "Kim Lee"), json!({ "externalId": null }));
        peer.alter(&a1, kims).await;
        let taken = take(&app, &peer, &robin, &step).await;
        assert_eq!(taken, Err(Fault::Different), "{ways:?}");
    }
}

/// An app that answers POST with this, and has that afterwards.
struct Makes {
    answer: Answer,
    after: Vec<Value>,
    is_made: std::sync::atomic::AtomicBool,
}

impl Sends for Makes {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        use std::sync::atomic::Ordering::Relaxed;
        if request.method == Method::Post {
            self.is_made.store(true, Relaxed);
            return Ok(self.answer.clone());
        }
        let after = if self.is_made.load(Relaxed) {
            self.after.as_slice()
        } else {
            &[]
        };
        let path = request.address.path();
        if path.ends_with("/Users") {
            return Ok(list(after.len(), after));
        }
        let mut all = after.iter();
        let one = all.find(|one| path.ends_with(one["id"].as_str().unwrap()));
        Ok(one.map_or_else(not_there, |one| answer(200, &one.to_string())))
    }
}

/// The id of an account that was "made" is kept, and it is closed when the person leaves.
#[tokio::test]
async fn only_an_account_with_our_id_is_taken_for_the_one_that_was_made() {
    let robin = has(ROBIN, "Robin Vega");
    let of = |more: Value| {
        with(
            account(ROBIN, "Robin Vega"),
            with(json!({ "id": "a" }), more),
        )
    };
    let boss = of(json!({}));
    let other = of(json!({ "externalId": "other-system-7" }));
    let ours = of(json!({ "externalId": id(&robin).to_uppercase() }));
    let closed = with(ours.clone(), json!({ "active": false }));
    let kims = with(account(KIM, "Kim Lee"), json!({ "id": "a" }));
    let kept = Ways::default();
    let made = Ways {
        external_ids: ExternalIds::KeptAsMade,
        ..Ways::default()
    };
    let not = Ways {
        external_ids: ExternalIds::NotKept,
        ..Ways::default()
    };
    let different = Err(Fault::Different);
    let not_sure = Err(Fault::NotSure);
    for (ways, status, named, after, expected) in [
        (&kept, 201, &ours, vec![&ours], Ok(())),
        (&made, 201, &ours, vec![&ours], Ok(())),
        (&made, 500, &ours, vec![&ours], Ok(())),
        (&kept, 200, &boss, vec![&boss], different),
        (&made, 201, &boss, vec![&boss], different),
        (&made, 500, &other, vec![&other], different),
        (&kept, 201, &kims, vec![&kims], different),
        // It says that it made one, and there is none, or it is closed.
        (&kept, 201, &ours, vec![], not_sure),
        (&kept, 201, &ours, vec![&closed], not_sure),
        // It says no, and somebody has the address.
        (&kept, 409, &boss, vec![&boss], different),
        (&kept, 400, &boss, vec![&boss], Err(Fault::NotTaken)),
        (&kept, 500, &ours, vec![], Err(Fault::NoAnswer)),
        // Where no id is kept, the app has to say that it is new, and which one it is.
        (&not, 201, &boss, vec![&boss], Ok(())),
        (&not, 200, &boss, vec![&boss], different),
        (&not, 500, &boss, vec![&boss], different),
        (&not, 201, &kims, vec![&kims], different),
        (&not, 201, &boss, vec![], not_sure),
    ] {
        let app = App::new(
            "https://app.example.com/scim/v2",
            hallkeep_scim::Token::new(TOKEN).unwrap(),
            ways.clone(),
            Closing::Deactivate,
            false,
        );
        let sends = Makes {
            answer: answer(status, &named.to_string()),
            after: after.iter().map(|one| (*one).clone()).collect(),
            is_made: false.into(),
        };
        let done = job(&app.unwrap(), &sends, &robin).await.map(|_| ());
        assert_eq!(done, expected, "{status} {named} {after:?} {ways:?}");
    }
}

/// Refusal R40. An app can answer with an account that it had before, also when it says that it made one. It counts as made
/// for them only when it says so and the account has what was sent, with no other address.
#[tokio::test]
async fn an_account_that_was_there_is_not_taken_for_a_new_one() {
    let robin = has(ROBIN, "Robin Vega");
    let sent = with(
        account(ROBIN, "Robin Vega"),
        json!({ "id": "a", "externalId": id(&robin) }),
    );
    let of = |more: Value| with(sent.clone(), more);
    let not = Ways {
        external_ids: ExternalIds::NotKept,
        ..Ways::default()
    };
    for (ways, status, after, is_new) in [
        (Ways::default(), 201, of(json!({})), true),
        (not.clone(), 201, of(json!({ "externalId": null })), true),
        (Ways::default(), 200, of(json!({})), false),
        (Ways::default(), 500, of(json!({})), false),
        (
            Ways::default(),
            201,
            of(json!({ "displayName": "Kim Lee", "name": { "formatted": "Kim Lee" } })),
            false,
        ),
        (
            not,
            201,
            of(
                json!({ "externalId": null, "emails": [{ "value": ROBIN, "primary": true }, { "value": KIM }] }),
            ),
            false,
        ),
    ] {
        let app = App::new(
            "https://app.example.com/scim/v2",
            hallkeep_scim::Token::new(TOKEN).unwrap(),
            ways,
            Closing::Deactivate,
            false,
        );
        let app = app.unwrap();
        let sends = Makes {
            answer: answer(status, &after.to_string()),
            after: vec![after.clone()],
            is_made: false.into(),
        };
        let step = app.look_up(&sends, &robin, &nobody(), NOW).await.unwrap();
        assert!(matches!(step, Step::Make(_)));
        let taken = app.take(&sends, &robin, &step, NOW).await.unwrap();
        assert!(taken.account.is_some());
        assert_eq!(taken.is_new, is_new, "{status} {after}");
        // Made before, when nobody was there any more to hear of it.
        if status == 500 {
            let taken = app.take(&sends, &robin, &step, NOW).await.unwrap();
            assert!(taken.account.is_some() && !taken.is_new);
        }
    }
}

/// The name that an app hears at sign-in is no other address, also where it reads as one.
#[tokio::test]
async fn an_account_with_the_name_that_it_was_sent_is_a_new_one() {
    let mut robin = has(ROBIN, "Robin Vega");
    let Should::Have(profile) = &mut robin.should else {
        panic!("Robin should have one")
    };
    profile.user_name = Some("robin@old.example.com".to_owned());
    for (named, is_new) in [("robin@old.example.com", true), (KIM, false)] {
        let after = with(
            account(ROBIN, "Robin Vega"),
            json!({ "id": "a", "externalId": id(&robin), "userName": named }),
        );
        let app = App::new(
            "https://app.example.com/scim/v2",
            hallkeep_scim::Token::new(TOKEN).unwrap(),
            Ways::default(),
            Closing::Deactivate,
            false,
        );
        let app = app.unwrap();
        let sends = Makes {
            answer: answer(201, &after.to_string()),
            after: vec![after],
            is_made: false.into(),
        };
        let step = app.look_up(&sends, &robin, &nobody(), NOW).await.unwrap();
        let taken = app.take(&sends, &robin, &step, NOW).await.unwrap();
        assert_eq!(taken.is_new, is_new, "{named}");
    }
}

/// Whoever leaves would keep the second one.
#[tokio::test]
async fn a_second_account_with_our_id_is_seen_and_in_any_capitals() {
    let robin = has(ROBIN, "Robin Vega");
    let ours = json!({ "externalId": id(&robin).to_uppercase() });
    let first = with(account("old@example.com", "Robin Vega"), ours.clone());
    let first = with(first, json!({ "active": false }));
    let second = with(account(ROBIN, "Robin Vega"), ours);
    for (quirks, ways) in ways() {
        if ways.external_ids == ExternalIds::NotKept {
            continue;
        }
        let peer = StandIn::new(quirks);
        let kept = peer.put_there(first.clone()).await;
        let app = app(&peer, &ways, Closing::Deactivate);
        // By our id alone, whatever its capitals.
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let by_id = matches!(
            &step,
            Step::Change {
                by: By::ExternalId,
                ..
            }
        );
        assert!(by_id, "{step:?}");
        let open = peer.put_there(second.clone()).await;
        for gone in [left(&robin), left(&keeps(&robin, &kept))] {
            let step = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
            assert_eq!(step.account().unwrap().id.as_str(), open);
            assert_eq!(
                preview(&app, &peer, std::slice::from_ref(&gone))
                    .await
                    .steps[0]
                    .1,
                step
            );
            take(&app, &peer, &gone, &step).await.unwrap();
            assert!(open_ids(&peer.all().await).is_empty());
            peer.alter(&open, json!({ "active": true })).await;
        }
    }
}

/// An address in a log says who is where.
#[tokio::test]
async fn nothing_that_is_shown_in_a_log_says_who_it_is() {
    let peer = StandIn::new(STRICT);
    let theirs = with(account(KIM, "Kim Old"), json!({ "externalId": KIM }));
    peer.put_there(theirs).await;
    peer.put_there(account(ROBIN, "Robin Old")).await;
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let mut listing = Listing::new();
    app.read_on(&peer, &mut listing, NOW).await.unwrap();
    let mut people = [
        has(ROBIN, "Robin Vega"),
        has(KIM, "Kim Lee"),
        has("lee@example.com", "Lee Park"),
    ];
    people[0].known_as = vec![ROBIN.to_owned()];
    people[0].account = Some(ROBIN.to_owned().try_into().unwrap());
    app.ask_for(&peer, &people, &mut listing, NOW)
        .await
        .unwrap();
    let whole = app.preview(&people, &nobody(), &listing).unwrap();
    assert!(matches!(whole.steps[0].1, Step::Change { .. }));
    assert!(matches!(
        whole.steps[1].1,
        Step::Unclear(Unclear::AnotherId(_))
    ));
    assert!(matches!(whole.steps[2].1, Step::Make(_)));
    let shown = format!("{whole:?} {people:?} {listing:?} {app:?}");
    let parts = [
        "Change { account: AppAccount(open), by: Address, differences: [Difference(ExternalId), ",
        "Make(Profile)",
        "AnotherId(AppAccount(open))",
        "account: Some(AccountId)",
        "should: Have(Profile)",
        "Listing(2 of 2, over: true)",
        "Token",
    ];
    for part in parts {
        assert!(shown.contains(part), "{part} in {shown}");
    }
    let print = whole.print.to_string();
    assert!(print.len() == 64 && print.chars().all(|letter| letter.is_ascii_hexdigit()));
    assert!(shown.contains(&print));
    let answered = format!("{:?}", answer(404, KIM));
    assert!(answered.contains("404") && !answered.contains(KIM));
    for word in ["@example.com", "Robin", "Kim", "Lee", TOKEN] {
        assert!(!shown.contains(word), "{word} in {shown}");
    }
}
