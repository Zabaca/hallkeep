//! What an app can do to us with its answers, and whose account is never touched.

#![cfg(test)]

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::*;
use hallkeep_core::InvitationId;
use hallkeep_core::provisioning::{Kind, Part, Somebody};
use hallkeep_scim::{
    AccountId, Again, Answer, App, By, Changes, Closing, ExternalIds, Fault, Field, FindsByAddress,
    LONGEST_ANSWER, Listing, MOST_ACCOUNTS, Method, NotSent, Person, Preview, Request, Sends,
    Should, Step, Token, Unclear, Ways, Who,
};
use serde_json::{Value, json};

const ROBIN: &str = "robin@example.com";
const KIM: &str = "kim@example.com";

/// An app whose answers a test writes itself.
struct Says<F> {
    answer: F,
    asked: AtomicUsize,
}

impl<F: Fn(usize, &Request) -> Result<Answer, NotSent> + Sync> Sends for Says<F> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let before = self.asked.fetch_add(1, Ordering::Relaxed);
        assert!(before < 5_000, "it asks without an end");
        (self.answer)(before, &request)
    }
}

fn says<F: Fn(usize, &Request) -> Result<Answer, NotSent> + Sync>(answer: F) -> Says<F> {
    Says {
        answer,
        asked: AtomicUsize::new(0),
    }
}

fn plain(status: u16, body: &Value) -> Result<Answer, NotSent> {
    Ok(Answer {
        status,
        retry_after: None,
        body: body.to_string().into_bytes(),
    })
}

fn list(total: usize, accounts: &[Value]) -> Result<Answer, NotSent> {
    plain(
        200,
        &json!({ "totalResults": total, "Resources": accounts }),
    )
}

fn at(address: &str, ways: Ways, closing: Closing) -> Result<App, Fault> {
    App::new(address, Token::new(TOKEN).unwrap(), ways, closing, false)
}

fn usual() -> App {
    at(
        "https://app.example.com/scim/v2",
        Ways::default(),
        Closing::Deactivate,
    )
    .unwrap()
}

/// What a preview says of these people, one step for each.
async fn steps(there: &[Value], people: &[Person], ways: &Ways) -> (Vec<Step>, Preview) {
    let peer = StandIn::new(STRICT);
    for account in there {
        peer.put_there(account.clone()).await;
    }
    let whole = preview(&app(&peer, ways, Closing::Deactivate), &peer, people).await;
    let ids: Vec<_> = whole.steps.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        ids,
        people.iter().map(|person| person.id).collect::<Vec<_>>()
    );
    let steps = whole.steps.iter().map(|(_, step)| step.clone()).collect();
    (steps, whole)
}

/// Some apps answer with an error past their last page. It is the end when as many came as the app says,
/// and otherwise nobody knows who is missing.
#[tokio::test]
async fn an_error_past_the_last_page_is_the_end_when_all_are_there() {
    let nameless = |n: usize| json!({ "id": n.to_string() });
    let whole = Ok(());
    for (total, status, expected) in [
        (3, 400, whole),
        (3, 404, whole),
        (4, 400, Err(Fault::NotScim)),
        (4, 404, Err(Fault::NotScim)),
        // These say something else than that there is no such page.
        (3, 401, Err(Fault::TokenRefused)),
        (3, 403, Err(Fault::NotAllowed)),
        (3, 500, Err(Fault::NoAnswer)),
        (3, 302, Err(Fault::Redirect)),
    ] {
        let ends = says(|before, _| match before {
            0 => list(total, &[nameless(0), nameless(1)]),
            1 => list(total, &[nameless(2)]),
            _ => plain(status, &json!({})),
        });
        let mut listing = Listing::new();
        let read = usual().read_on(&ends, &mut listing, NOW).await;
        assert_eq!(read, expected, "{total} {status}");
        assert_eq!(listing.is_whole(), expected.is_ok(), "{total} {status}");
        assert_eq!(ends.asked.load(Ordering::Relaxed), 3);
    }
    // One account in it does not read, so it is not known who that is.
    let unfit = says(|before, _| match before {
        0 => list(2, &[nameless(0), json!({ "id": "" })]),
        _ => plain(400, &json!({})),
    });
    let read = usual().read_on(&unfit, &mut Listing::new(), NOW).await;
    assert_eq!(read, Err(Fault::NotScim));
    // Where nothing came at all, nothing there speaks SCIM.
    for status in [400, 404] {
        let nothing = says(|_, _| plain(status, &json!({})));
        let read = usual().read_on(&nothing, &mut Listing::new(), NOW).await;
        assert_eq!(read, Err(Fault::NotScim));
    }
}

#[tokio::test]
async fn a_list_that_never_ends_is_given_up_on() {
    let nameless = |n: usize| json!({ "id": n.to_string() });
    // The same page again and again, as an app sends that knows no pages.
    let same = says(|_, _| list(500, &[nameless(1), nameless(2)]));
    let mut listing = Listing::new();
    let read = usual().read_on(&same, &mut listing, NOW).await;
    assert_eq!(read, Err(Fault::Endless));
    assert_eq!(same.asked.load(Ordering::Relaxed), 2);
    assert!(!listing.is_whole() && usual().preview(&[], &nobody(), &listing).is_none());

    // Always somebody new, a few at a time and many at once.
    for (each, most) in [(1, 2_000), (100, MOST_ACCOUNTS / 100 + 1), (5_000, 5)] {
        let new = says(|before, _| {
            let page: Vec<_> = (0..each).map(|n| nameless(before * each + n)).collect();
            list(usize::MAX, &page)
        });
        let mut listing = Listing::new();
        let read = usual().read_on(&new, &mut listing, NOW).await;
        assert_eq!(read, Err(Fault::Endless));
        assert!(new.asked.load(Ordering::Relaxed) <= most, "{each}");
        assert!(!listing.is_whole());
    }

    // As many as there is room for are read.
    let full = says(|before, _| {
        let each = if before < MOST_ACCOUNTS / 5_000 {
            5_000
        } else {
            0
        };
        let page: Vec<_> = (0..each).map(|n| nameless(before * 5_000 + n)).collect();
        list(MOST_ACCOUNTS, &page)
    });
    let mut listing = Listing::new();
    let read = usual().read_on(&full, &mut listing, NOW).await;
    assert_eq!(read, Ok(()));

    // Few, and long.
    let long = says(|before, _| {
        let one = |n| {
            let text = "é".repeat(300);
            let emails: Vec<_> = (0..20).map(|n| format!("{n}{text}")).collect();
            json!({ "id": format!("{before}-{n}"), "emails": emails, "userName": text })
        };
        let page: Vec<_> = (0..50).map(one).collect();
        list(1_000_000, &page)
    });
    let read = usual().read_on(&long, &mut Listing::new(), NOW).await;
    assert_eq!(read, Err(Fault::Endless));
    let asked = long.asked.load(Ordering::Relaxed);
    assert!((25..30).contains(&asked), "{asked}");

    // Pages of accounts that do not read are no progress either.
    let unread = says(|_, _| list(1_000_000, &[json!({ "id": "" })]));
    let read = usual().read_on(&unread, &mut Listing::new(), NOW).await;
    assert_eq!(read, Err(Fault::Endless));
}

#[tokio::test]
async fn a_list_goes_on_where_it_stopped() {
    let peer = StandIn::new(Quirks { page: 10, ..STRICT });
    for n in 0..35 {
        peer.put_there(account(&format!("p{n}@example.com"), "A Person"))
            .await;
    }
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let mut listing = Listing::new();
    let busy = says(|before, request| {
        if before % 2 == 1 {
            return Ok(Answer {
                status: 429,
                retry_after: Some("7".to_owned()),
                body: Vec::new(),
            });
        }
        let mut answer = None;
        let work = async { answer = Some(peer.send(request.clone()).await) };
        futures_done(work);
        answer.unwrap()
    });
    let mut stops = 0;
    while let Err(fault) = app.read_on(&busy, &mut listing, NOW).await {
        let wait = Duration::from_secs(7);
        assert_eq!(fault, Fault::Busy { wait: Some(wait) });
        assert_eq!(fault.again(), Again::After(wait));
        assert!(app.preview(&[], &nobody(), &listing).is_none());
        stops += 1;
        assert!(stops < 10);
    }
    assert_eq!(stops, 4);
    // Four pages, and one that says that there is nobody else.
    assert_eq!(peer.asked().len(), 5, "no page is asked for twice");
    let whole = app.preview(&[], &nobody(), &listing).unwrap();
    assert_eq!((whole.not_known.len(), whole.unread), (35, 0));
}

/// Runs what never waits.
fn futures_done(work: impl Future<Output = ()>) {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    assert!(std::pin::pin!(work).poll(&mut context).is_ready());
}

/// Who is missing from a list would be made a second time.
#[tokio::test]
async fn what_an_app_left_out_is_said() {
    let short = says(|before, _| match before {
        0 => list(
            5,
            &[
                json!({ "id": "a" }),
                json!({ "id": 5 }),
                json!({ "userName": "b" }),
            ],
        ),
        _ => list(5, &[]),
    });
    let mut listing = Listing::new();
    usual().read_on(&short, &mut listing, NOW).await.unwrap();
    let whole = usual().preview(&[], &nobody(), &listing).unwrap();
    // One without an id, and two that never came.
    assert_eq!((whole.not_known.len(), whole.unread), (2, 3));
}

#[tokio::test]
async fn an_account_of_nobody_here_is_only_shown() {
    let robin = has(ROBIN, "Robin Vega");
    let odd = [
        json!({ "userName": "root" }),
        json!({ "userName": "robin", "emails": [{ "value": "robin@example.com.example.org" }] }),
        json!({ "userName": "robin@example.com@example.org" }),
        json!({ "userName": "robin@example.com\u{200b}" }),
        json!({ "userName": "r", "externalId": format!("{}\u{0}", id(&robin)) }),
        json!({ "userName": "robin@еxample.com" }),
    ];
    let (steps, whole) = steps(
        &odd,
        &[robin.clone(), left(&has(KIM, "Kim Roy"))],
        &Ways::default(),
    )
    .await;
    assert!(matches!(steps[0], Step::Make(_)), "{:?}", steps[0]);
    assert_eq!(steps[1], Step::Nothing);
    assert_eq!(whole.not_known.len(), odd.len());
}

/// Two people here for one account, however the app writes their address. Everybody else goes on.
#[tokio::test]
async fn one_address_for_two_people_stops_those_two_alone() {
    let [robin, other, kim] = [
        (ROBIN, "Robin Vega"),
        ("Robin@EXAMPLE.com", "Robin Roy"),
        (KIM, "Kim Roy"),
    ]
    .map(|(address, name)| has(address, name));
    let people = [robin.clone(), other.clone(), kim];
    // Also when neither has an account yet.
    for there in [vec![], vec![account("ROBIN@example.com", "Robin Vega")]] {
        let (steps, whole) = steps(&there, &people, &Ways::default()).await;
        let at = (!there.is_empty()).then_some("there-1");
        assert_eq!(whose(&steps[0]), ("several", vec![other.id.into()], at));
        assert_eq!(whose(&steps[1]), ("several", vec![robin.id.into()], at));
        assert!(matches!(steps[2], Step::Make(_)));
        assert!(whole.not_known.is_empty());
    }

    // By the ids that we keep: one account cannot be two people's.
    let mut robin = robin;
    let mut kim = has(KIM, "Kim Roy");
    robin.account = Some("there-1".to_owned().try_into().unwrap());
    kim.account = robin.account.clone();
    let there = [account(ROBIN, "Robin Vega")];
    for people in [[robin.clone(), kim.clone()], [robin.clone(), left(&kim)]] {
        let (steps, _) = steps(&there, &people, &Ways::default()).await;
        let at = Some("there-1");
        assert_eq!(whose(&steps[0]), ("several", vec![kim.id.into()], at));
        assert_eq!(whose(&steps[1]), ("several", vec![robin.id.into()], at));
    }
}

/// Somebody got the address of a person who is still here, or who is to be closed.
#[tokio::test]
async fn an_account_that_is_somebody_elses_is_not_taken_over() {
    let kim = has(KIM, "Kim Roy");
    let kims = with(account(ROBIN, "Kim Roy"), json!({ "externalId": id(&kim) }));
    let robin = has(ROBIN, "Robin Vega");
    for kim in [kim.clone(), left(&kim)] {
        let (steps, _) = steps(
            std::slice::from_ref(&kims),
            &[robin.clone(), kim.clone()],
            &Ways::default(),
        )
        .await;
        let kims = ("another", vec![kim.id.into()], Some("there-1"));
        assert_eq!(whose(&steps[0]), kims);
        assert!(matches!(
            steps[1],
            Step::Change {
                by: By::ExternalId,
                ..
            } | Step::Close {
                by: By::ExternalId,
                ..
            }
        ));
    }
    // An account of their own and another one with their address.
    let own = with(
        account("old@example.com", "Robin Vega"),
        json!({ "externalId": id(&robin) }),
    );
    let (steps, _) = steps(
        &[own, account(ROBIN, "Robin Vega")],
        &[robin],
        &Ways::default(),
    )
    .await;
    assert!(matches!(&steps[0], Step::Unclear(Unclear::SeveralAccounts(ids)) if ids.len() == 2));
}

/// The yes to a whole preview asks for no role above that of whoever looks after apps, since it gives nobody's account to
/// another. Should it ever, it needs what the yes by name needs: a role that reaches everybody whom it is about.
#[tokio::test]
async fn a_yes_to_a_whole_preview_gives_nobodys_account_to_another() {
    let (robin, kim) = (has(ROBIN, "Robin Vega"), has(KIM, "Kim Roy"));
    let ids = [
        None,
        Some(id(&robin)),
        Some(id(&kim)),
        Some("else-7".to_owned()),
    ];
    let addresses: [&[&str]; 4] = [&[ROBIN], &[KIM], &[ROBIN, KIM], &[]];
    let mut covered = 0;
    for external_ids in [
        ExternalIds::Kept,
        ExternalIds::KeptAsMade,
        ExternalIds::NotKept,
    ] {
        for (ours, addresses) in ids.iter().flat_map(|id| addresses.map(|all| (id, all))) {
            for (is_known, is_gone, is_open) in
                (0..8).map(|case| (case & 1 > 0, case & 2 > 0, case & 4 > 0))
            {
                let ways = Ways {
                    external_ids,
                    ..Ways::default()
                };
                let peer = StandIn::new(STRICT);
                let emails: Vec<_> = addresses
                    .iter()
                    .map(|one| json!({ "value": one }))
                    .collect();
                let first = addresses.first().unwrap_or(&"nobody@example.com");
                let more = json!({ "emails": emails, "active": is_open });
                let mut there = with(account(first, "Some Body"), more);
                if let Some(ours) = ours {
                    there = with(there, json!({ "externalId": ours }));
                }
                let at = peer.put_there(there).await;
                let mut robin = robin.clone();
                if is_known {
                    robin.account = Some(AccountId::try_from(at.clone()).unwrap());
                    robin.known_as.push(ROBIN.to_owned());
                }
                if is_gone {
                    robin = left(&robin);
                }
                let app = app(&peer, &ways, Closing::Deactivate);
                let whole = preview(&app, &peer, &[robin.clone(), kim.clone()]).await;
                let is_covered = |step: &&Step| {
                    Part::ALL.iter().any(|part| part.covers(step.kind()))
                        && step.asks_about().is_some()
                };
                let is_known_there = |whose: &_| *whose == robin.id && is_known;
                let taken: Vec<_> = whole
                    .steps
                    .iter()
                    .map(|(_, step)| step)
                    .filter(is_covered)
                    .collect();
                assert!(taken.len() < 2, "{taken:?}");
                for (whose, step) in &whole.steps {
                    let Some(account) = step.asks_about().filter(|_| is_covered(&step)) else {
                        continue;
                    };
                    covered += 1;
                    let other = if *whose == robin.id { &kim } else { &robin };
                    let case = format!(
                        "{external_ids:?} {ours:?} {addresses:?} {is_known} {is_gone} {step:?}"
                    );
                    // Our own id of whoever gets it is in it, and no address but theirs: the app has given the number of
                    // the account to another one since.
                    let has_own = account.external_id == Some(whose.as_uuid().to_string())
                        && external_ids != ExternalIds::NotKept;
                    let is_known = other.account.as_ref() == Some(&account.id);
                    assert!(!is_known || has_own && step.strange().is_empty(), "{case}");
                    let is_theirs = account.external_id == Some(id(other));
                    // Where our ids stay for good, somebody has said since that it is theirs all the same.
                    let was_theirs = is_known_there(whose) && external_ids == ExternalIds::NotKept;
                    assert!(!is_theirs || was_theirs, "{case}");
                }
            }
        }
    }
    assert!(covered > 50, "{covered}");
}

/// Whoever left is closed by an id alone: an address may be somebody else's by now.
#[tokio::test]
async fn nobody_is_closed_by_an_address() {
    let peer = StandIn::new(STRICT);
    let theirs = peer.put_there(account(ROBIN, "Robin Vega")).await;
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let robin = has(ROBIN, "Robin Vega");
    let gone = left(&robin);
    assert_eq!(job(&app, &peer, &gone).await, Ok(Step::Nothing));
    // Not with a step that somebody put together either.
    let Step::Change { account, .. } = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap()
    else {
        panic!("it has no id of ours yet")
    };
    let step = Step::Close {
        account,
        by: By::Account,
        strange: Vec::new(),
        how: Closing::Deactivate,
    };
    assert_eq!(take(&app, &peer, &gone, &step).await, Err(Fault::Different));
    assert_eq!(peer.writes(), 0);
    assert_eq!(peer.all().await[0]["id"], theirs);
}

#[tokio::test]
async fn deleting_is_never_a_fallback_and_has_none() {
    let robin = has(ROBIN, "Robin Vega");
    let there = with(
        account(ROBIN, "Robin Vega"),
        json!({ "externalId": id(&robin) }),
    );
    for (closing, quirks, expected, sent) in [
        (
            Closing::Delete,
            Quirks {
                deletes: Deletes::No,
                ..STRICT
            },
            Err(Fault::CannotDelete),
            "Delete",
        ),
        (
            Closing::Deactivate,
            Quirks {
                patches: None,
                ..STRICT
            },
            Err(Fault::NotTaken),
            "Patch",
        ),
        (
            Closing::Deactivate,
            Quirks {
                closes_nothing: true,
                ..STRICT
            },
            Err(Fault::StillOpen),
            "Patch",
        ),
        (
            Closing::Deactivate,
            Quirks {
                closes_nothing: true,
                says_nothing: true,
                ..STRICT
            },
            Err(Fault::StillOpen),
            "Patch",
        ),
        (
            Closing::Delete,
            Quirks {
                deletes: Deletes::OnlyCloses,
                ..STRICT
            },
            Ok(()),
            "Delete",
        ),
    ] {
        let peer = StandIn::new(quirks);
        peer.put_there(there.clone()).await;
        let app = app(&peer, &Ways::default(), closing);
        let done = job(&app, &peer, &left(&robin)).await.map(|_| ());
        assert_eq!(done, expected);
        let writes: Vec<_> = peer
            .asked()
            .into_iter()
            .filter(|one| !one.starts_with("Get"))
            .collect();
        assert!(
            writes.len() == 1 && writes[0].starts_with(sent),
            "{writes:?}"
        );
    }
    // Some apps show a change only after a while.
    assert_eq!(Fault::StillOpen.again(), Again::Later);
    assert_eq!(Fault::CannotDelete.again(), Again::Never);
}

/// An app that ignores what it was asked for, or answers for somebody else.
#[tokio::test]
async fn an_answer_about_somebody_else_is_not_taken() {
    let quirks = Quirks {
        ignores_filters: true,
        ..STRICT
    };
    let peer = StandIn::new(quirks);
    for n in 0..150 {
        peer.put_there(account(&format!("p{n}@example.com"), "A Person"))
            .await;
    }
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let mut robin = has(ROBIN, "Robin Vega");
    assert!(matches!(job(&app, &peer, &robin).await, Ok(Step::Make(_))));
    assert_eq!(peer.all().await.len(), 151);
    assert!(matches!(
        job(&app, &peer, &robin).await,
        Ok(Step::Matched { .. })
    ));

    robin.account = Some("a".to_owned().try_into().unwrap());
    let other = says(|_, request| {
        assert_eq!(request.method, Method::Get);
        plain(
            200,
            &with(account(ROBIN, "Robin Vega"), json!({ "id": "b" })),
        )
    });
    assert_eq!(
        usual().look_up(&other, &robin, &nobody(), NOW).await,
        Err(Fault::NotScim)
    );
    let mut theirs = has(ROBIN, "Robin Vega");
    theirs.account = robin.account.clone();
    let step = Step::Close {
        account: serde_json::from_value(json!({
            "id": "a", "external_id": null, "user_name": "", "addresses": [], "name": null,
            "given_name": null, "family_name": null, "is_open": true,
        }))
        .unwrap(),
        by: By::Account,
        strange: Vec::new(),
        how: Closing::Deactivate,
    };
    let taken = take(&usual(), &other, &left(&theirs), &step).await;
    assert_eq!(taken, Err(Fault::NotScim));
}

/// What was sent and not answered is looked for. It is not sent a second time.
#[tokio::test]
async fn a_lost_answer_is_looked_up_and_not_sent_again() {
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let robin = has(ROBIN, "Robin Vega");
    for (answer, expected) in [
        (Err(NotSent::NoAnswer), Fault::NoAnswer),
        (plain(502, &json!("")), Fault::NoAnswer),
        (plain(201, &json!("made")), Fault::NotSure),
        (Err(NotSent::TooMuch), Fault::TooMuch),
    ] {
        let lost = says(|_, request| {
            if request.method == Method::Post {
                return answer.clone();
            }
            list(0, &[])
        });
        let made = job(&app, &lost, &robin).await;
        assert_eq!(made, Err(expected));
        // Three looks by us, which are two times three questions, the one that makes it and the look after.
        assert_eq!(lost.asked.load(Ordering::Relaxed), 10);
    }
    // It was done, and only the answer was lost.
    let lost = says(|_, request| {
        let mut answer = None;
        futures_done(async { answer = Some(peer.send(request.clone()).await) });
        match request.method {
            Method::Get => answer.unwrap(),
            _ => Err(NotSent::NoAnswer),
        }
    });
    assert!(matches!(job(&app, &lost, &robin).await, Ok(Step::Make(_))));
    assert_eq!((peer.writes(), peer.all().await.len()), (1, 1));
}

#[tokio::test]
async fn an_address_that_a_hidden_account_holds_is_said() {
    let taken = says(|_, request| match request.method {
        Method::Post => plain(409, &json!({ "scimType": "uniqueness" })),
        _ => list(0, &[]),
    });
    let made = job(&usual(), &taken, &has(ROBIN, "Robin Vega")).await;
    assert_eq!(made, Err(Fault::AddressTaken));
    assert_eq!(Fault::AddressTaken.again(), Again::Never);
}

/// Refusal R9: the token goes to the app and nowhere else, and only where nobody on the way reads it.
#[tokio::test]
async fn a_token_is_sent_to_a_safe_address_alone_and_never_shown() {
    for wrong in [
        "http://app.example.com/scim",
        "http://localhost.example.com/scim",
        "ftp://app.example.com/scim",
        "https://robin@app.example.com/scim",
        "https://robin:secret@app.example.com/scim",
        "https://app.example.com/scim?a=b",
        "https://app.example.com/scim#a",
        "app.example.com/scim",
        "data:text/plain,a",
        "",
    ] {
        let made = at(wrong, Ways::default(), Closing::Deactivate);
        assert_eq!(made.err(), Some(Fault::UnfitAddress), "{wrong}");
    }
    for (fine, users) in [
        ("https://app.example.com", "https://app.example.com/Users"),
        (
            "https://app.example.com/scim/v2/",
            "https://app.example.com/scim/v2/Users",
        ),
        (
            "http://127.0.0.1:8080/a b",
            "http://127.0.0.1:8080/a%20b/Users",
        ),
        ("http://[::1]:8080", "http://[::1]:8080/Users"),
        ("http://localhost:8080", "http://localhost:8080/Users"),
    ] {
        let app = at(fine, Ways::default(), Closing::Deactivate).unwrap();
        let looks = says(|_, request| {
            assert_eq!(
                request.address.as_str(),
                format!("{users}?startIndex=1&count=1")
            );
            let shown = format!("{request:?}");
            assert!(shown.contains("Get") && !shown.contains(TOKEN), "{shown}");
            list(0, &[])
        });
        app.check(&looks, NOW).await.unwrap();
        assert!(!format!("{app:?}").contains(TOKEN));
    }
    for wrong in ["", "a b", "a\nb", "a\r\nHost: b", "é", "a\u{0}"] {
        assert_eq!(
            Token::new(wrong).err(),
            Some(Fault::UnfitToken),
            "{wrong:?}"
        );
    }
}

#[tokio::test]
async fn an_app_that_sends_elsewhere_or_too_much_is_not_followed() {
    let mut whole = json!({ "totalResults": 0 }).to_string().into_bytes();
    whole.resize(LONGEST_ANSWER, b' ');
    let fits = says(|_, _| {
        Ok(Answer {
            status: 200,
            retry_after: None,
            body: whole.clone(),
        })
    });
    assert_eq!(usual().check(&fits, NOW).await, Ok(()));
    let mut whole = whole.clone();
    whole.push(b' ');
    for (answer, expected) in [
        (plain(302, &json!({})), Fault::Redirect),
        (plain(200, &json!("<html>")), Fault::NotScim),
        (plain(401, &json!({})), Fault::TokenRefused),
        (
            Ok(Answer {
                status: 200,
                retry_after: None,
                body: whole,
            }),
            Fault::TooMuch,
        ),
        (Err(NotSent::Address), Fault::UnfitAddress),
    ] {
        let looks = says(|_, _| answer.clone());
        assert_eq!(usual().check(&looks, NOW).await, Err(expected));
        assert_eq!(looks.asked.load(Ordering::Relaxed), 1);
    }
}

/// Whoever says yes to a preview says yes to this one.
#[tokio::test]
async fn a_print_is_of_everything_that_a_preview_was_worked_out_from() {
    let peer = StandIn::new(STRICT);
    let kims = peer.put_there(account(KIM, "Kim Roy")).await;
    peer.put_there(account(ROBIN, "Robin Vega")).await;
    let mut people = vec![has(ROBIN, "Robin Vega"), has(KIM, "Kim Roy")];
    let of = async |address: &str, ways: Ways, closing, people: &[Person]| {
        let app = at(address, ways, closing).unwrap();
        preview(&app, &peer, people).await.print
    };
    let here = peer.address();
    let usual =
        async |people: &[Person]| of(&here, Ways::default(), Closing::Deactivate, people).await;
    let first = usual(&people).await;
    let mut backwards = people.clone();
    backwards.reverse();
    assert_eq!(usual(&backwards).await, first);
    let ways = Ways {
        changes: Changes::Put,
        ..Ways::default()
    };
    assert_ne!(of(&here, ways, Closing::Deactivate, &people).await, first);
    assert_ne!(
        of(&here, Ways::default(), Closing::Delete, &people).await,
        first
    );
    assert_ne!(usual(&people[..1]).await, first);
    let kim = people.pop().unwrap();
    people.push(left(&kim));
    assert_ne!(usual(&people).await, first);
    people.pop();
    people.push(kim);
    assert_eq!(usual(&people).await, first);
    peer.alter(&kims, json!({ "displayName": "Kim" })).await;
    assert_ne!(usual(&people).await, first);
}

/// Which part of a name is which is never guessed, not even for an app that cannot do without both.
#[tokio::test]
async fn a_name_is_never_taken_apart() {
    let named = |given: Option<&str>, family: Option<&str>| {
        let mut person = has(ROBIN, "Kim de la Cruz");
        if let Should::Have(profile) = &mut person.should {
            profile.given_name = given.map(str::to_owned);
            profile.family_name = family.map(str::to_owned);
        }
        person
    };
    let (kim, cruz) = (Some("Kim"), Some("de la Cruz"));
    for (given, family) in [
        (kim, cruz),
        (None, None),
        (None, cruz),
        (kim, None),
        (Some(" "), cruz),
    ] {
        let person = named(given, family);
        let given = given.filter(|given| *given != " ");
        for needs_full_name in [false, true] {
            let peer = StandIn::new(STRICT);
            let token = Token::new(TOKEN).unwrap();
            let (at, ways) = (peer.address(), Ways::default());
            let app = App::new(&at, token, ways, Closing::Deactivate, needs_full_name).unwrap();
            let people = std::slice::from_ref(&person);
            let shown = preview(&app, &peer, people).await.steps[0].1.clone();
            let step = app.look_up(&peer, &person, &nobody(), NOW).await.unwrap();
            assert_eq!(shown, step);
            let lacks_one = given.is_none() || family.is_none();
            if needs_full_name && lacks_one {
                assert_eq!(step, Step::Unclear(Unclear::NoFullName));
                let taken = take(&app, &peer, &person, &step).await;
                assert_eq!((taken, peer.writes()), (Err(Fault::Unclear), 0));
                // Whoever has one already keeps the names that stand in it, and the rest is told.
                peer.put_there(account(ROBIN, "Robin Vega")).await;
                let change = app.look_up(&peer, &person, &nobody(), NOW).await.unwrap();
                let names = [Field::GivenName, Field::FamilyName];
                let told = [given, family]
                    .into_iter()
                    .zip(names)
                    .filter(|(own, _)| own.is_some());
                let told: Vec<_> = told.map(|(_, field)| field).collect();
                let mut fields = fields(&change);
                fields.retain(|field| names.contains(field));
                assert_eq!(fields, told);
                continue;
            }
            assert!(take(&app, &peer, &person, &step).await.is_ok());
            let again = app.look_up(&peer, &person, &nobody(), NOW).await.unwrap();
            assert!(matches!(again, Step::Matched { .. }), "{again:?}");
            let name = &peer.all().await[0]["name"];
            assert_eq!(name["formatted"], "Kim de la Cruz");
            assert_eq!(
                (name["givenName"].as_str(), name["familyName"].as_str()),
                (given, family)
            );
        }
    }
}

/// The app has the parts right, and Hallkeep has only the whole. Whoever put them right does it once.
#[tokio::test]
async fn a_name_that_is_right_in_the_app_stays() {
    for changes in [Changes::Patch, Changes::PatchTogether, Changes::Put] {
        let quirks = Quirks {
            patches: Some(changes).filter(|one| *one != Changes::Put),
            ..STRICT
        };
        let ways = Ways {
            changes,
            ..Ways::default()
        };
        let peer = StandIn::new(quirks);
        let app = app(&peer, &ways, Closing::Deactivate);
        let kim = has(KIM, "Kim de la Cruz");
        let name = |whole: &str| json!({ "formatted": whole, "givenName": "Kim", "familyName": "de la Cruz" });
        let there = json!({ "externalId": id(&kim), "name": name("Kim de la Cruz") });
        peer.put_there(with(account(KIM, "Kim de la Cruz"), there))
            .await;
        job(&app, &peer, &kim).await.unwrap();
        assert_eq!(peer.writes(), 0, "{changes:?}");
        // Another whole name does not say which part of it is new.
        let kim = Person {
            should: has(KIM, "Kim Cruz").should,
            ..kim
        };
        job(&app, &peer, &kim).await.unwrap();
        assert_eq!(peer.all().await[0]["name"], name("Kim Cruz"), "{changes:?}");
    }
}

fn fields(step: &Step) -> Vec<Field> {
    let Step::Change { differences, .. } = step else {
        panic!("{step:?}")
    };
    differences.iter().map(|one| one.field).collect()
}

/// Whoever is looked up alone is held against everybody here, by all accounts that were found and not only by
/// one of them, and so is a preview: also against those who do not have the app, and who are only invited.
#[tokio::test]
async fn both_ways_of_looking_name_whoever_has_as_much_to_do_with_an_account() {
    let robin = has(ROBIN, "Robin Vega");
    let ours = with(
        account("old@example.com", "Robin Vega"),
        json!({ "externalId": id(&robin) }),
    );
    let emails = json!([{ "value": ROBIN, "primary": true }, { "value": KIM }]);
    let another = with(
        account(ROBIN, "Robin Vega"),
        json!({ "externalId": "other-system-7", "emails": emails }),
    );
    let invited = Who::Invited(InvitationId::new());
    let kim = has(KIM, "Kim Roy");
    let kims = |who: Who, address: Option<&str>, account: Option<&str>| Somebody {
        who,
        address: address.map(str::to_owned),
        account: account.map(str::to_owned),
        ..somebody(&kim)
    };
    let member = Who::from(kim.id);
    for has_ours in [false, true] {
        let peer = StandIn::new(STRICT);
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        if has_ours {
            peer.put_there(ours.clone()).await;
        }
        let at = peer.put_there(another.clone()).await;
        // Of two accounts none is said to be the one.
        let there = (!has_ours).then_some(at.as_str());
        let several = |who| Some(("several", vec![who], there));
        for (other, expected) in [
            // It has an address of theirs too.
            (kims(member, Some(KIM), None), several(member)),
            (
                kims(invited, Some("KIM@example.com"), None),
                several(invited),
            ),
            // It was known as theirs, whether they work here or have left.
            (
                kims(member, Some("k@example.com"), Some(&at)),
                several(member),
            ),
            (kims(member, None, Some(&at)), several(member)),
            // They have nothing to do with it.
            (kims(member, Some("k@example.com"), None), None),
            (kims(member, None, None), None),
        ] {
            let case = format!("{has_ours} {other:?}");
            let everybody = everybody(vec![somebody(&robin), other]);
            let mut listing = Listing::new();
            app.read_on(&peer, &mut listing, NOW).await.unwrap();
            let people = std::slice::from_ref(&robin);
            let shown = app.preview(people, &everybody, &listing).unwrap();
            let alone = app.look_up(&peer, &robin, &everybody, NOW).await.unwrap();
            assert_eq!(shown.steps[0].1, alone, "{case}");
            if let Some(expected) = expected {
                assert_eq!(whose(&alone), expected, "{case}");
                // The print is of whom it names.
                let without = app.preview(people, &nobody(), &listing).unwrap();
                assert_ne!(shown.print, without.print, "{case}");
            } else {
                let is_as_alone = match &alone {
                    Step::Unclear(Unclear::SeveralAccounts(ids)) => has_ours && ids.len() == 2,
                    Step::Unclear(Unclear::AnotherId(_)) => !has_ours,
                    _ => false,
                };
                assert!(is_as_alone, "{case} {alone:?}");
            }
        }

        // The other one has our id for Kim, who has no address here that is in it.
        let kims_own = json!({ "externalId": id(&kim) });
        peer.alter(&at, kims_own).await;
        let everybody = everybody(vec![kims(member, None, None)]);
        let mut listing = Listing::new();
        app.read_on(&peer, &mut listing, NOW).await.unwrap();
        let shown = app.preview(std::slice::from_ref(&robin), &everybody, &listing);
        let alone = app.look_up(&peer, &robin, &everybody, NOW).await.unwrap();
        assert_eq!(whose(&alone), ("another", vec![member], Some(at.as_str())));
        assert_eq!(shown.unwrap().steps[0].1, alone);
    }
}

#[tokio::test]
async fn what_an_app_does_not_keep_is_no_difference() {
    let robin = has(ROBIN, "Robin Vega");
    let there = with(
        account(ROBIN, "Robin Vega"),
        json!({ "userName": "robin_example_com" }),
    );
    let kept = Ways::default();
    let made = Ways {
        external_ids: ExternalIds::KeptAsMade,
        keeps_user_name: false,
        finds_by_address: FindsByAddress::Never,
        ..Ways::default()
    };
    let people = [robin];
    let (first, _) = steps(std::slice::from_ref(&there), &people, &kept).await;
    let Step::Change { differences, .. } = &first[0] else {
        panic!("{:?}", first[0])
    };
    let fields: Vec<_> = differences.iter().map(|one| one.field).collect();
    assert_eq!(fields, [Field::ExternalId, Field::UserName]);
    let (second, _) = steps(&[there], &people, &made).await;
    assert!(matches!(
        second[0],
        Step::Matched {
            by: By::Address,
            ..
        }
    ));
    assert!(second[0].waits_for_a_person());
}

/// What is unclear is not done, and is not called done.
#[tokio::test]
async fn nothing_is_sent_for_what_is_as_it_should_be_or_unclear() {
    let silent = says(|_, _| panic!("nothing is to be asked"));
    let robin = has(ROBIN, "Robin Vega");
    for (step, expected) in [
        (Step::Nothing, Ok(None)),
        (
            Step::Unclear(Unclear::SeveralAccounts(Vec::new())),
            Err(Fault::Unclear),
        ),
        (Step::Unclear(Unclear::LeftOut), Err(Fault::NotSure)),
    ] {
        let taken = take(&usual(), &silent, &robin, &step).await;
        assert_eq!(taken, expected);
    }
    assert_eq!(Fault::Unclear.again(), Again::Never);
    assert_eq!(Fault::NotSure.again(), Again::Later);
}

fn as_slack() -> Ways {
    Ways {
        external_ids: ExternalIds::KeptAsMade,
        keeps_user_name: false,
        finds_by_external_id: false,
        finds_by_address: FindsByAddress::Email,
        ..Ways::default()
    }
}

/// Nobody lies. The answer to closing Robin's account is lost, Kim gets the address and, with a
/// person's yes, the account. Then Robin's closing is tried again.
#[tokio::test]
async fn an_account_that_went_to_somebody_else_is_not_closed_for_who_had_it() {
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let mut robin = has(ROBIN, "Robin Vega");
    job(&app, &peer, &robin).await.unwrap();
    let made = peer.all().await[0]["id"].as_str().unwrap().to_owned();
    robin.account = Some(made.try_into().unwrap());
    let (_, lost) = broken(&peer, &app, &left(&robin), How::Lost, 4).await;
    assert_eq!(lost, Some(Err(Fault::NoAnswer)));
    let there = peer.all().await[0].clone();
    assert_eq!(there["active"], false);
    // It says still that it is Robin's, so somebody takes that out of it first.
    let kim = has(ROBIN, "Kim Roy");
    assert_eq!(job(&app, &peer, &kim).await, Err(Fault::Unclear));
    let made = there["id"].as_str().unwrap();
    peer.alter(made, json!({ "externalId": null })).await;
    assert!(job(&app, &peer, &kim).await.unwrap().waits_for_a_person());
    let kims = peer.all().await;
    assert_eq!(kims[0]["active"], true);
    let again = app
        .look_up(&peer, &left(&robin), &nobody(), NOW)
        .await
        .unwrap();
    assert!(matches!(again, Step::Unclear(Unclear::AnotherId(_))));
    let taken = take(&app, &peer, &left(&robin), &again).await;
    assert_eq!(taken, Err(Fault::Unclear));
    assert_eq!(peer.all().await, kims);
}

/// An account was turned off, since a person has to say yes before it is deleted. It is still there to be asked about,
/// and nothing else that is closed is. Only the yes to that deletes it, and none when it is another's by then.
#[tokio::test]
async fn a_closed_account_is_deleted_only_for_whom_it_waits() {
    // The other one says yes to deleting, and only closes.
    for (quirks, ways, stay) in [(STRICT, Ways::default(), 0), (LIKE_SLACK, as_slack(), 1)] {
        let peer = StandIn::new(quirks);
        let app = app(&peer, &ways, Closing::Delete);
        let mut robin = has(ROBIN, "Robin Vega");
        job(&app, &peer, &robin).await.unwrap();
        let made: hallkeep_scim::AccountId = peer.all().await[0]["id"]
            .as_str()
            .unwrap()
            .to_owned()
            .try_into()
            .unwrap();
        robin.account = Some(made.clone());
        let gone = left(&robin);
        job(&app.turning_off(), &peer, &gone).await.unwrap();
        assert_eq!(peer.all().await[0]["active"], false);
        // Closed is all that is asked of any other.
        assert_eq!(job(&app, &peer, &gone).await, Ok(Step::Nothing));

        let waits = Person {
            turned_off: Some(made.clone()),
            ..gone.clone()
        };
        let step = app.look_up(&peer, &waits, &nobody(), NOW).await.unwrap();
        assert!(
            matches!(&step, Step::Close { account, how: Closing::Delete, .. } if !account.is_open && account.id == made)
        );
        let kim = has(KIM, "Kim Roy");
        let theirs = peer.all().await;
        peer.alter(made.as_str(), json!({ "externalId": id(&kim) }))
            .await;
        assert_eq!(
            take(&app, &peer, &waits, &step).await,
            Err(Fault::Different)
        );
        assert_eq!(peer.all().await.len(), 1);
        peer.alter(
            made.as_str(),
            json!({ "externalId": theirs[0]["externalId"] }),
        )
        .await;
        // Without the word of whoever waits it is only closed, which it is.
        take(&app, &peer, &gone, &step).await.unwrap();
        assert_eq!(peer.all().await, theirs);
        take(&app, &peer, &waits, &step).await.unwrap();
        assert_eq!(peer.all().await.len(), stay);
    }
}

/// The right body under the id of Kim's account.
#[tokio::test]
async fn an_id_that_is_not_the_made_accounts_is_not_kept() {
    let (robin, kim) = (has(ROBIN, "Robin Vega"), has(KIM, "Kim Roy"));
    let kims = with(
        account(KIM, "Kim Roy"),
        json!({ "id": "kims", "externalId": id(&kim) }),
    );
    let lies = says(|_, request| match request.method {
        Method::Post => plain(
            201,
            &with(
                account(ROBIN, "Robin Vega"),
                json!({ "id": "kims", "externalId": id(&robin) }),
            ),
        ),
        _ if request.address.path().ends_with("/kims") => plain(200, &kims),
        _ => list(0, &[]),
    });
    assert!(job(&usual(), &lies, &robin).await.is_err());
}

/// One account with the addresses of two people here.
#[tokio::test]
async fn one_account_is_not_two_peoples() {
    let peer = StandIn::new(LIKE_SLACK);
    let emails = json!({ "emails": [{ "value": ROBIN, "primary": true }, { "value": KIM }] });
    let there = with(account(ROBIN, "Robin Vega"), emails);
    let at = peer.put_there(there).await;
    let app = app(&peer, &as_slack(), Closing::Deactivate);
    let people = [has(ROBIN, "Robin Vega"), has(KIM, "Kim Roy")];
    let steps = preview(&app, &peer, &people).await.steps;
    for ((person, other), (_, step)) in people.iter().zip(people.iter().rev()).zip(steps) {
        let both = ("several", vec![other.id.into()], Some(at.as_str()));
        assert_eq!(whose(&step), both);
        assert_eq!(take(&app, &peer, person, &step).await, Err(Fault::Unclear));
        // Alone, it takes whoever has one of the addresses that lead to it.
        let alone = app.look_up(&peer, person, &nobody(), NOW).await.unwrap();
        let addresses = alone.account().unwrap().leads_from();
        assert_eq!(addresses.into_iter().collect::<Vec<_>>(), [KIM, ROBIN]);
        assert_eq!(app.beside(person, &alone, &here(&people)), step);
        assert_eq!(app.beside(person, &alone, &here(&[])), alone);
    }
    assert_eq!(peer.writes(), 0);
}

/// What others here say about a step that was worked out for one person alone.
#[tokio::test]
async fn a_step_for_one_alone_is_held_against_the_others() {
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let robin = has(ROBIN, "Robin Vega");
    let same = has("ROBIN@example.com", "Robin Roy");
    let kim = has(KIM, "Kim Roy");
    let make = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let several = app.beside(&robin, &make, &here(std::slice::from_ref(&same)));
    assert_eq!(whose(&several), ("several", vec![same.id.into()], None));
    assert_eq!(
        app.beside(&robin, &make, &here(&[kim.clone(), robin.clone()])),
        make
    );
    let there = peer.put_there(account(ROBIN, "Robin Vega")).await;
    let change = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let mut owner = kim.clone();
    owner.account = Some(there.clone().try_into().unwrap());
    let theirs = app.beside(&robin, &change, &here(&[owner]));
    let kims = ("another", vec![kim.id.into()], Some(there.as_str()));
    assert_eq!(whose(&theirs), kims);
    assert_eq!(
        app.beside(&robin, &Step::Nothing, &here(&[same])),
        Step::Nothing
    );
}

/// Every address answers 404: the app moved, or its SCIM was turned off.
#[tokio::test]
async fn an_app_that_is_not_there_has_closed_nothing() {
    let ways = Ways {
        external_ids: ExternalIds::NotKept,
        ..Ways::default()
    };
    let app = at("https://app.example.com/old", ways, Closing::Deactivate).unwrap();
    let mut robin = left(&has(ROBIN, "Robin Vega"));
    robin.account = Some("a".to_owned().try_into().unwrap());
    let gone = says(|_, _| plain(404, &json!("not found")));
    assert!(app.look_up(&gone, &robin, &nobody(), NOW).await.is_err());
}

/// The app counts one and shows none that reads.
#[tokio::test]
async fn one_that_does_not_read_is_not_none() {
    let robin = has(ROBIN, "Robin Vega");
    let hides = says(|_, request| match request.method {
        Method::Post => plain(201, &json!({ "id": "second", "externalId": id(&robin) })),
        _ => list(1, &[]),
    });
    assert!(usual().look_up(&hides, &left(&robin), &nobody(), NOW).await != Ok(Step::Nothing));
    assert!(job(&usual(), &hides, &robin).await.is_err());
}

/// The answer says closed, and the account reads open.
#[tokio::test]
async fn closed_is_what_reads_closed() {
    let robin = has(ROBIN, "Robin Vega");
    let open = with(
        account(ROBIN, "Robin Vega"),
        json!({ "id": "a", "externalId": id(&robin) }),
    );
    let echoes = says(|_, request| match request.method {
        Method::Patch => plain(200, &with(open.clone(), json!({ "active": false }))),
        _ if request.address.path().ends_with("/a") => plain(200, &open),
        _ => list(1, std::slice::from_ref(&open)),
    });
    let done = job(&usual(), &echoes, &left(&robin)).await;
    assert_eq!(done, Err(Fault::StillOpen));
}

/// An app that came from another login server goes on hearing the name that it knows somebody by, and finds them by it.
/// So that name is made and expected, and never written over with their address, which would lock them out or give them a
/// second, empty account.
#[tokio::test]
async fn the_name_that_an_app_hears_at_sign_in_is_not_written_over() {
    let keeps_no_id = Quirks {
        external_ids: ExternalIds::NotKept,
        ..STRICT
    };
    for quirks in [STRICT, keeps_no_id] {
        let ways = Ways {
            external_ids: quirks.external_ids,
            ..Ways::default()
        };
        let peer = StandIn::new(quirks);
        let app = app(&peer, &ways, Closing::Deactivate);
        let robin = called(has(ROBIN, "Robin Vega"), "member there");
        assert!(matches!(job(&app, &peer, &robin).await, Ok(Step::Make(_))));
        let made = peer.all().await.remove(0);
        assert_eq!(made["userName"], "member there");
        assert_eq!(made["emails"][0]["value"], ROBIN);
        let writes = peer.writes();
        peer.alter(
            made["id"].as_str().unwrap(),
            json!({ "userName": "Member There" }),
        )
        .await;
        let step = job(&app, &peer, &robin).await.unwrap();
        assert!(matches!(step, Step::Matched { .. }), "{step:?}");
        assert_eq!(peer.writes(), writes);
        // One that was made with the address is put right.
        peer.alter(made["id"].as_str().unwrap(), json!({ "userName": ROBIN }))
            .await;
        let step = job(&app, &peer, &robin).await.unwrap();
        assert_eq!(fields(&step), [Field::UserName]);
        assert_eq!(peer.all().await.remove(0)["userName"], "member there");
    }
}

/// The account that Robin opens today says nothing but the name. It is found, so that no second one is made, and one with
/// an address that nobody knows as theirs waits for a person.
#[tokio::test]
async fn an_account_with_that_name_alone_gets_no_second_one_beside_it() {
    for (more, is_strange) in [
        (json!({ "emails": [] }), false),
        (json!({ "emails": [{ "value": "old@example.com" }] }), true),
    ] {
        for finds_by_address in [FindsByAddress::Standard, FindsByAddress::Never] {
            let ways = Ways {
                finds_by_address,
                ..Ways::default()
            };
            let peer = StandIn::new(STRICT);
            let there = with(account("member there", "Robin Vega"), more.clone());
            peer.put_there(there).await;
            let app = app(&peer, &ways, Closing::Deactivate);
            let robin = called(has(ROBIN, "Robin Vega"), "member there");
            let alone = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
            let listed = preview(&app, &peer, std::slice::from_ref(&robin)).await;
            assert_eq!(listed.steps[0].1, alone);
            assert!(
                matches!(
                    alone,
                    Step::Change {
                        by: By::Address,
                        ..
                    }
                ),
                "{alone:?}"
            );
            // What the yes to a whole preview covers, and what is asked for by itself.
            let kind = if is_strange { Kind::Asks } else { Kind::Match };
            assert_eq!(alone.kind(), kind, "{alone:?}");
            let without = has(ROBIN, "Robin Vega");
            let step = app.look_up(&peer, &without, &nobody(), NOW).await.unwrap();
            assert!(matches!(step, Step::Make(_)), "{step:?}");
        }
    }
}

/// The app lets Robin into the account with that name, so it does not become Kim's by an address, and what is Kim's by our
/// id is not changed before somebody has read whose name it is.
#[tokio::test]
async fn the_name_by_which_an_app_finds_robin_makes_an_account_nobody_elses() {
    let robin = called(has(ROBIN, "Robin Vega"), "Member There");
    let kim = has(KIM, "Kim Sato");
    let both = [robin.clone(), kim.clone()];
    for has_ours in [false, true] {
        let mut there = with(
            account(KIM, "Kim Sato"),
            json!({ "userName": "member there" }),
        );
        if has_ours {
            there = with(there, json!({ "externalId": id(&kim) }));
        }
        let peer = StandIn::new(STRICT);
        peer.put_there(there).await;
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        let alone = app.look_up(&peer, &kim, &here(&both), NOW).await.unwrap();
        let listed = preview(&app, &peer, &both).await;
        assert_eq!(listed.steps[1].1, alone);
        assert_eq!(alone.kind(), Kind::Asks, "{alone:?}");
        if has_ours {
            let [strange] = alone.strange() else {
                panic!("{alone:?}")
            };
            assert_eq!(strange.address, "member there");
            assert_eq!(strange.of, [Who::from(robin.id)]);
        } else {
            assert_eq!(whose(&alone).1, [Who::from(robin.id)]);
        }
        // Whoever has left is found by no name.
        let after = here(&[left(&robin), kim.clone()]);
        let alone = app.look_up(&peer, &kim, &after, NOW).await.unwrap();
        assert_ne!(alone.kind(), Kind::Asks, "{alone:?}");
    }
}

/// Of an app that is asked for its whole list, the account that is known is read alone. A second one with the name is looked
/// for all the same: the app would refuse the name for the first, or open the second at sign-in.
#[tokio::test]
async fn a_second_account_with_that_name_is_seen_beside_the_one_that_is_known() {
    // Also where another system's id is in it.
    for (finds_by_address, their_id) in [
        (FindsByAddress::Standard, json!(null)),
        (FindsByAddress::Standard, json!("other-system-7")),
        (FindsByAddress::Never, json!(null)),
        (FindsByAddress::Never, json!("other-system-7")),
    ] {
        let ways = Ways {
            finds_by_address,
            ..Ways::default()
        };
        let peer = StandIn::new(STRICT);
        let mut robin = called(has(ROBIN, "Robin Vega"), "member there");
        let ours = with(
            account(ROBIN, "Robin Vega"),
            json!({ "externalId": id(&robin) }),
        );
        let known = peer.put_there(ours).await;
        let named = json!({ "userName": "member there", "emails": [], "externalId": their_id });
        peer.put_there(with(account("a@example.com", "Robin Vega"), named))
            .await;
        robin.account = Some(AccountId::try_from(known).unwrap());
        let app = app(&peer, &ways, Closing::Deactivate);
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let Step::Unclear(Unclear::SeveralAccounts(ids)) = &step else {
            panic!("{step:?}")
        };
        assert_eq!(ids.len(), 2);
    }
}

/// The name in an account says that it is still theirs, where the app keeps no id. Without it, nothing but the number that
/// was kept leads there.
#[tokio::test]
async fn an_account_with_that_name_still_fits_whom_it_was_known_as() {
    let quirks = Quirks {
        external_ids: ExternalIds::NotKept,
        ..STRICT
    };
    let ways = Ways {
        external_ids: quirks.external_ids,
        ..Ways::default()
    };
    let peer = StandIn::new(quirks);
    let there = with(
        account("old@example.com", "Robin Vega"),
        json!({ "userName": "member there" }),
    );
    let known = peer.put_there(there).await;
    let app = app(&peer, &ways, Closing::Deactivate);
    for (name, fits) in [("member there", true), ("another there", false)] {
        let mut robin = called(has(ROBIN, "Robin Vega"), name);
        robin.account = Some(AccountId::try_from(known.clone()).unwrap());
        robin.known_as = vec!["before@example.com".to_owned()];
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let Step::Change { by, strange, .. } = &step else {
            panic!("{step:?}")
        };
        let expected = if fits { By::Account } else { By::Address };
        assert_eq!((*by, strange.len()), (expected, 1), "{step:?}");
    }
}

/// A change that the app made while nobody was there to hear of it is done, also where the name that came into the account
/// reads as an address.
#[tokio::test]
async fn that_name_is_no_new_address_in_an_account() {
    for (named, is_done) in [("robin@old.example.com", true), (KIM, false)] {
        let peer = StandIn::new(STRICT);
        let robin = called(has(ROBIN, "Robin Vega"), "robin@old.example.com");
        let ours = with(
            account(ROBIN, "Robin Vega"),
            json!({ "externalId": id(&robin) }),
        );
        let known = peer.put_there(ours).await;
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        assert_eq!(fields(&step), [Field::UserName]);
        peer.alter(&known, json!({ "userName": named })).await;
        let writes = peer.writes();
        let taken = take(&app, &peer, &robin, &step).await;
        assert_eq!(taken.is_ok(), is_done, "{taken:?}");
        assert_eq!(peer.writes(), writes);
    }
}
