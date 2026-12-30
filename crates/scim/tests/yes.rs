//! What a person's yes to an account is good for, and for how long.

#![cfg(test)]

mod common;

use common::*;
use hallkeep_core::provisioning::{Kind, NotTheirs, points_to};
use hallkeep_scim::{
    Answer, AppAccount, By, Changes, Closing, ExternalIds, Fault, Field, FindsByAddress, Listing,
    Method, NotSent, Person, Request, Sends, Should, Step, StrangeAddress, Unclear, Ways,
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
        let first = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        assert!(first.waits_for_a_person());
        let account = take(&app, &peer, &robin, &first).await.unwrap();
        let mut robin = taken(&robin, &account.unwrap());

        // Another name and another address, and then they leave.
        robin.should = has("robin.roy@example.com", "Robin Roy").should;
        let change = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let by_account = matches!(
            &change,
            Step::Change {
                by: By::Account,
                ..
            }
        );
        assert!(by_account && !change.waits_for_a_person(), "{change:?}");
        take(&app, &peer, &robin, &change).await.unwrap();
        let gone = left(&robin);
        let close = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
        assert!(matches!(close, Step::Close { .. }) && !close.waits_for_a_person());
        assert_eq!(take(&app, &peer, &gone, &close).await, Ok(None));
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
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let mut robin = taken(&robin, step.account().unwrap());
        // What an app does not say fits nobody.
        robin.known_as.push(String::new());
        let gone = left(&robin);
        let close = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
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
        let still = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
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
            let step = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
            assert!(
                matches!(step, Step::Unclear(Unclear::NoLongerFits(_))),
                "{step:?}"
            );
            // A yes from before is one to another account, and nobody can say of this one that it is closed.
            for (step, why) in [(&step, Fault::NotSure), (&close, Fault::Different)] {
                assert_eq!(take(&app, &peer, &gone, step).await, Err(why));
            }
            // Who should have one gets it only with another yes. Kim gets it with one that names whom it is taken from.
            let again = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
            assert!(again.waits_for_a_person(), "{again:?}");
            let kim = has(KIM, "Kim Lee");
            let both = preview(&app, &peer, &[gone.clone(), kim]).await;
            assert!(matches!(
                both.steps[0].1,
                Step::Unclear(Unclear::NoLongerFits(_))
            ));
            let (why, who, account) = whose(&both.steps[1].1);
            assert_eq!((why, who), ("another", vec![gone.id.into()]));
            assert_eq!(account, there.as_str().into());
            assert_eq!((peer.writes(), peer.all().await), (0, before));
        }
    }
    // An app that takes our id has none in an account that we took over only when somebody took it out.
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    peer.put_there(account(ROBIN, "Robin Vega")).await;
    let robin = has(ROBIN, "Robin Vega");
    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let gone = left(&taken(&robin, step.account().unwrap()));
    let close = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
    assert!(matches!(close, Step::Close { .. }) && close.waits_for_a_person());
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
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
            panic!("{step:?}")
        };
        assert_eq!(seen.external_id.as_deref(), Some("other-system-7"));
        assert_eq!(take(&app, &peer, &robin, &step).await, Err(Fault::Unclear));
        // Whoever left takes nothing over.
        let gone = left(&robin);
        let taken = app.take_over(&peer, &gone, seen, &nobody(), NOW).await;
        assert_eq!(taken, Err(Fault::Different));
        assert_eq!(peer.writes(), 0);

        let after = app
            .take_over(&peer, &robin, seen, &nobody(), NOW)
            .await
            .unwrap();
        assert_eq!(after.external_id, Some(id(&robin)));
        assert_eq!(after.name.as_deref(), Some("Robin Vega"));
        assert_eq!(after.id.as_str(), there);
        // Once more, by a program that was stopped before it heard of it.
        assert_eq!(
            app.take_over(&peer, &robin, seen, &nobody(), NOW).await,
            Ok(after)
        );
        assert_eq!((peer.writes(), peer.all().await.len()), (1, 1));
        // Nobody else gets it with the same yes.
        let kim = has(ROBIN, "Kim Lee");
        let taken = app.take_over(&peer, &kim, seen, &nobody(), NOW).await;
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
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
            panic!("{step:?}")
        };
        peer.alter(&there, since).await;
        let taken = app.take_over(&peer, &robin, seen, &nobody(), NOW).await;
        assert_eq!(taken, Err(Fault::Different));
        assert_eq!(peer.writes(), 0);
    }

    // By now they have the address of another account, and the yes was not to that one.
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    peer.put_there(from_another_system()).await;
    let kims = json!({ "externalId": "other-system-9" });
    peer.put_there(with(account(KIM, "Kim Lee"), kims)).await;
    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
        panic!("{step:?}")
    };
    let moved = Person {
        should: has(KIM, "Robin Vega").should,
        ..robin.clone()
    };
    let taken = app.take_over(&peer, &moved, seen, &nobody(), NOW).await;
    assert_eq!((taken, peer.writes()), (Err(Fault::Different), 0));
}

/// What somebody in the app does to the account between the yes and the doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Since {
    Nothing,
    /// The addresses, the user name and the name are Kim's.
    IsKims,
    /// The address alone is Kim's.
    HasKims,
    /// Kim's address stands beside theirs.
    HasKimsToo,
    UserName,
    Name,
    IsClosed,
    IsGone,
    HasAnotherId,
    HasOurId,
    LostOurId,
}

const SINCE: [Since; 11] = [
    Since::Nothing,
    Since::IsKims,
    Since::HasKims,
    Since::HasKimsToo,
    Since::UserName,
    Since::Name,
    Since::IsClosed,
    Since::IsGone,
    Since::HasAnotherId,
    Since::HasOurId,
    Since::LostOurId,
];

async fn happens(since: Since, peer: &StandIn, at: &str, robin: &Person) {
    let to = match since {
        Since::Nothing => return,
        Since::IsGone => return peer.removes(at),
        Since::IsKims => account(KIM, "Kim Lee"),
        Since::HasKims => json!({ "emails": [{ "value": KIM, "primary": true }] }),
        Since::HasKimsToo => {
            json!({ "emails": [{ "value": ROBIN, "primary": true }, { "value": KIM }] })
        }
        Since::UserName => json!({ "userName": "kim" }),
        Since::Name => json!({ "displayName": "Kim Lee" }),
        Since::IsClosed => json!({ "active": false }),
        Since::HasAnotherId => json!({ "externalId": "other-system-7" }),
        Since::HasOurId => json!({ "externalId": id(robin) }),
        Since::LostOurId => json!({ "externalId": null }),
    };
    peer.alter(at, to).await;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    Keep,
    Change,
    Open,
    Close,
}

/// The table of ticket 33, "Between the yes and the doing". A yes to one account does nothing to an account
/// that is somebody else's by then.
#[tokio::test]
async fn a_yes_does_nothing_to_what_is_somebody_elses_by_then() {
    let [as_made, not] = never_take_ours();
    let kept = (STRICT, Ways::default());
    let mut tried = 0;
    for ((quirks, ways), by) in [
        (kept.clone(), By::ExternalId),
        (kept, By::Address),
        (as_made.clone(), By::ExternalId),
        (as_made.clone(), By::Account),
        (as_made, By::Address),
        (not.clone(), By::Account),
        (not, By::Address),
    ] {
        for doing in [Doing::Keep, Doing::Change, Doing::Open, Doing::Close] {
            let is_kept = ways.external_ids == ExternalIds::Kept;
            let is_no_step = match doing {
                // It lacks our id, which is a difference.
                Doing::Keep => is_kept && by == By::Address,
                Doing::Change | Doing::Open => false,
                // Nobody is closed by an address.
                Doing::Close => !is_kept && by == By::Address,
            };
            if is_no_step {
                continue;
            }
            for since in SINCE {
                let is_told = ways.external_ids != ExternalIds::NotKept;
                let is_no_case = match since {
                    Since::HasAnotherId => !is_told,
                    Since::HasOurId => !is_told || by == By::ExternalId,
                    Since::LostOurId => by != By::ExternalId,
                    _ => false,
                };
                if is_no_case {
                    continue;
                }
                for closing in [Closing::Deactivate, Closing::Delete] {
                    let peer = StandIn::new(Quirks {
                        deletes: Deletes::Yes,
                        ..quirks
                    });
                    let app = app(&peer, &ways, closing);
                    let name = if doing == Doing::Change {
                        "Robin Roy"
                    } else {
                        "Robin Vega"
                    };
                    let mut robin = has(ROBIN, name);
                    let mut there = account(ROBIN, "Robin Vega");
                    if by == By::ExternalId {
                        there = with(there, json!({ "externalId": id(&robin) }));
                    }
                    there = with(there, json!({ "active": doing != Doing::Open }));
                    let at = peer.put_there(there).await;
                    if by != By::Address || is_kept {
                        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
                        robin = taken(&robin, step.account().unwrap());
                    }
                    if doing == Doing::Close {
                        robin = left(&robin);
                    }
                    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
                    let case = format!("{doing:?} {by:?} {since:?} {closing:?} {ways:?}");
                    let is_so = match (&step, doing) {
                        (Step::Matched { by: is, .. }, Doing::Keep)
                        | (Step::Change { by: is, .. }, Doing::Change | Doing::Open)
                        | (Step::Close { by: is, .. }, Doing::Close) => *is == by,
                        _ => false,
                    };
                    assert!(is_so, "{case} {step:?}");

                    happens(since, &peer, &at, &robin).await;
                    let before = peer.all().await;
                    let done = take(&app, &peer, &robin, &step).await;
                    let says_whose = by == By::ExternalId;
                    let is_done = match (doing, since) {
                        (_, Since::Nothing) | (Doing::Open, Since::IsClosed) => true,
                        (Doing::Close, Since::IsGone) => true,
                        // What is deleted does not come back, so anything else about it is a reason not to.
                        (Doing::Close, _) if closing == Closing::Delete => false,
                        (Doing::Close, Since::IsKims | Since::HasKims | Since::HasKimsToo) => {
                            says_whose
                        }
                        (Doing::Close, Since::UserName) | (Doing::Keep, Since::HasKimsToo) => {
                            says_whose
                        }
                        (Doing::Keep, Since::UserName) => says_whose && !ways.keeps_user_name,
                        (Doing::Close, Since::Name | Since::IsClosed) => true,
                        _ => false,
                    };
                    tried += 1;
                    if !is_done {
                        assert_eq!(done, Err(Fault::Different), "{case}");
                        assert_eq!((peer.writes(), peer.all().await), (0, before), "{case}");
                        continue;
                    }
                    assert!(done.is_ok(), "{case} {done:?}");
                    let is_there = matches!(since, Since::IsClosed | Since::IsGone);
                    let is_no_write = doing == Doing::Keep || doing == Doing::Close && is_there;
                    let writes = usize::from(!is_no_write);
                    assert_eq!(peer.writes(), writes, "{case}");
                    let all = peer.all().await;
                    let is_open = all.iter().any(|one| one["active"] == true);
                    assert_eq!(is_open, doing != Doing::Close, "{case}");
                }
            }
        }
    }
    assert_eq!(tried, 472);
}

/// One that says neither an address nor a user name is told apart by its name, and only such a one.
#[tokio::test]
async fn an_account_that_says_only_a_name_is_closed_under_that_name() {
    let robin = has(ROBIN, "Robin Vega");
    for (more, since, expected) in [
        (json!({}), "Robin Vega", Err(Fault::NotTaken)),
        (json!({}), "Kim Lee", Err(Fault::Different)),
        (
            json!({ "emails": [{ "value": ROBIN }] }),
            "Kim Lee",
            Err(Fault::NotTaken),
        ),
        (json!({ "userName": "robin" }), "Kim Lee", Ok(())),
    ] {
        let peer = StandIn::new(STRICT);
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        let bare = json!({ "displayName": "Robin Vega", "active": true });
        let at = peer.put_there(with(bare, more)).await;
        let mut gone = left(&robin);
        gone.account = Some(at.clone().try_into().unwrap());
        let close = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
        assert!(matches!(close, Step::Close { .. }) && close.waits_for_a_person());
        peer.alter(&at, json!({ "displayName": since })).await;
        // This app was asked to close it, and does that for none without a user name.
        let done = take(&app, &peer, &gone, &close).await;
        assert_eq!(done.map(|_| ()), expected);
    }
}

/// The app takes a change, and right after it the account is like this.
struct Then<'a>(&'a StandIn, &'a str, Value);

impl Sends for Then<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let is_change = request.method == Method::Patch;
        let answered = self.0.send(request).await?;
        if is_change {
            self.0.alter(self.1, self.2.clone()).await;
        }
        Ok(answered)
    }
}

/// What `take` gives back is kept as theirs, so it is never somebody else's.
#[tokio::test]
async fn an_account_that_went_to_somebody_else_is_not_given_back() {
    for (quirks, mut ways) in never_take_ours() {
        ways.changes = Changes::Patch;
        for (then, is_theirs) in [
            (account(KIM, "Kim Lee"), false),
            // It has no address any more, or Kim's beside the new one of theirs.
            (
                json!({ "emails": [], "userName": "kim", "displayName": "Kim Lee" }),
                false,
            ),
            (
                json!({ "emails": [{ "value": "robin.roy@example.com" }, { "value": KIM }] }),
                false,
            ),
            // It says nothing any more.
            (
                json!({ "emails": [], "userName": "", "displayName": null, "name": null }),
                false,
            ),
            // The app writes the name in its own way, or keeps the address that it had.
            (json!({ "displayName": "VEGA, Robin" }), true),
            (account(ROBIN, "Robin Vega"), true),
        ] {
            let peer = StandIn::new(quirks);
            let app = app(&peer, &ways, Closing::Deactivate);
            let at = peer.put_there(account(ROBIN, "Robin Old")).await;
            let mut robin = has(ROBIN, "Robin Vega");
            let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
            robin = taken(&robin, step.account().unwrap());
            robin.should = has("robin.roy@example.com", "Robin Vega").should;
            let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
            let sends = Then(&peer, &at, then.clone());
            let done = take(&app, &sends, &robin, &step).await;
            if is_theirs {
                assert_eq!(done.unwrap().unwrap().id.as_str(), at, "{then}");
            } else {
                assert_eq!(done, Err(Fault::Different), "{then}");
            }
            assert_eq!(peer.writes(), 1);
        }
    }
}

/// Robin left. The account under the id that was kept has the address of Kim, who works here.
#[tokio::test]
async fn an_account_with_the_address_of_somebody_who_works_here_waits_for_a_person() {
    for (quirks, ways) in never_take_ours() {
        let peer = StandIn::new(quirks);
        let app = app(&peer, &ways, Closing::Deactivate);
        let at = peer.put_there(account(ROBIN, "Robin Vega")).await;
        let robin = has(ROBIN, "Robin Vega");
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let gone = left(&taken(&robin, step.account().unwrap()));
        let kims = json!({ "emails": [{ "value": KIM, "primary": true }] });
        peer.alter(&at, kims).await;
        let people = [
            gone.clone(),
            has(KIM, "Kim Lee"),
            has("lee@example.com", "Lee Park"),
        ];

        let whole = preview(&app, &peer, &people).await;
        let step = &whole.steps[0].1;
        assert!(matches!(
            step,
            Step::Close {
                by: By::Account,
                ..
            }
        ));
        assert_eq!(step.strange(), [strange(KIM, &people[1..2])]);
        assert!(step.waits_for_a_person());
        let theirs = ("another", vec![gone.id.into()], Some(at.as_str()));
        assert_eq!(whose(&whole.steps[1].1), theirs);
        // One who is looked up alone is held against the others.
        let alone = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
        assert!(alone.waits_for_a_person());
        assert_eq!(alone.strange(), [strange(KIM, &[])]);
        assert_eq!(app.beside(&gone, &alone, &here(&people)), *step);
        assert_eq!(app.beside(&gone, &alone, &here(&people[2..])), alone);
        assert_eq!(peer.writes(), 0);
        // A person read both names and said yes.
        assert_eq!(take(&app, &peer, &gone, step).await, Ok(None));
        assert_eq!(peer.all().await[0]["active"], false);
    }
}

/// Somebody in the app changes the account right before one of our requests.
struct Before<'a> {
    peer: &'a StandIn,
    at: &'a str,
    request: usize,
    asked: std::sync::atomic::AtomicUsize,
}

impl Sends for Before<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let before = self
            .asked
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if before == self.request {
            let kims = json!({ "displayName": "Kim Lee" });
            self.peer.alter(self.at, kims).await;
        }
        self.peer.send(request).await
    }
}

/// It is read twice before it is taken over, and has to be as it was seen both times.
#[tokio::test]
async fn an_account_that_changes_while_it_is_taken_over_is_left_alone() {
    let robin = has(ROBIN, "Robin Vega");
    let mut is_written = false;
    for request in 0..20 {
        let peer = StandIn::new(STRICT);
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        let at = peer.put_there(from_another_system()).await;
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
            panic!("{step:?}")
        };
        peer.asked();
        let way = Before {
            peer: &peer,
            at: &at,
            request,
            asked: std::sync::atomic::AtomicUsize::new(0),
        };
        let done = app.take_over(&way, &robin, seen, &nobody(), NOW).await;
        if peer.writes() > 0 {
            // Only when it is the write itself that comes next, nobody looks any more.
            let asked = peer.asked();
            assert!(
                request > 1 && !asked[request].starts_with("Get"),
                "{asked:?}"
            );
            assert!(asked[..request].iter().all(|one| one.starts_with("Get")));
            is_written = true;
            break;
        }
        assert_eq!(done, Err(Fault::Different), "{request}");
    }
    assert!(is_written);
}

/// `take_over` asks by itself whose the other id is, and whether they have an account already.
#[tokio::test]
async fn nobody_who_works_here_loses_an_account_to_a_yes_for_somebody_else() {
    let robin = has(ROBIN, "Robin Vega");
    let kim = has(KIM, "Kim Lee");
    let kims_id = json!({ "externalId": id(&kim) });
    let peer = StandIn::new(STRICT);
    let deactivates = app(&peer, &Ways::default(), Closing::Deactivate);
    peer.put_there(with(account(ROBIN, "Kim Lee"), kims_id))
        .await;
    // Looked up alone, nobody knows whose that id is.
    let step = deactivates
        .look_up(&peer, &robin, &nobody(), NOW)
        .await
        .unwrap();
    let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
        panic!("{step:?}")
    };
    let mut kept = has("lee@example.com", "Lee Park");
    kept.account = Some(seen.id.clone());
    let has_one = has("dana@example.com", "Dana Roe");
    for others in [
        vec![has_one.clone(), kim.clone()],
        // They show an address that is in it.
        vec![has(ROBIN, "Kim Lee")],
        // It was theirs before.
        vec![kept],
    ] {
        let others = here(&others);
        let done = deactivates.take_over(&peer, &robin, seen, &others, NOW);
        assert_eq!(done.await, Err(Fault::Different));
        assert_eq!(peer.writes(), 0);
    }
    // Kim has left, and is not among those who work here.
    let others = here(&[has_one, left(&kim)]);
    let done = deactivates.take_over(&peer, &robin, seen, &others, NOW);
    assert_eq!(done.await.unwrap().external_id, Some(id(&robin)));

    // Robin has one with our id, open or closed, and another system made a second one.
    for is_open in [true, false] {
        let peer = StandIn::new(STRICT);
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        let second = peer.put_there(from_another_system()).await;
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
            panic!("{step:?}")
        };
        let ours = json!({ "externalId": id(&robin), "active": is_open });
        let ours = with(account("old@example.com", "Robin Vega"), ours);
        let first = peer.put_there(ours).await;
        let several = [second, first].map(|id| id.try_into().unwrap()).to_vec();
        let several = Step::Unclear(Unclear::SeveralAccounts(several));
        let people = std::slice::from_ref(&robin);
        assert_eq!(preview(&app, &peer, people).await.steps[0].1, several);
        assert_eq!(
            app.look_up(&peer, &robin, &nobody(), NOW).await,
            Ok(several)
        );
        let done = app.take_over(&peer, &robin, seen, &nobody(), NOW).await;
        assert_eq!((done, peer.writes()), (Err(Fault::Different), 0));
    }
}

/// The user name that was theirs is enough to find it again, whatever its capitals. The addresses wait.
#[tokio::test]
async fn an_account_is_known_by_a_user_name_that_is_no_address() {
    for (quirks, ways) in never_take_ours() {
        for (name, by) in [
            ("robin.v", By::Account),
            ("Robin.V", By::Account),
            ("robin.w", By::Address),
        ] {
            let peer = StandIn::new(quirks);
            let app = app(&peer, &ways, Closing::Deactivate);
            let kims = with(account(KIM, "Robin Vega"), json!({ "userName": name }));
            let at = peer.put_there(kims).await;
            let mut robin = has(ROBIN, "Robin Vega");
            robin.known_as = vec!["robin.v".to_owned()];
            robin.account = Some(at.try_into().unwrap());
            let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
            let Step::Change { by: is, .. } = &step else {
                panic!("{step:?}")
            };
            assert_eq!(*is, by, "{name}");
            assert_eq!(step.strange(), [strange(KIM, &[])]);
            assert!(step.waits_for_a_person());
            let gone = app
                .look_up(&peer, &left(&robin), &nobody(), NOW)
                .await
                .unwrap();
            assert_eq!(
                matches!(gone, Step::Close { .. }),
                by == By::Account,
                "{name}"
            );
        }
    }
}

/// The address as the app has it, and whose it is of these.
fn strange(address: &str, of: &[Person]) -> StrangeAddress {
    StrangeAddress {
        address: address.to_owned(),
        of: of.iter().map(|one| one.id.into()).collect(),
    }
}

/// Ours is in it, or only the app's id was kept. An app that takes our id later has it in every account.
fn known_by() -> Vec<(Quirks, Ways, By)> {
    let [as_made, not] = never_take_ours();
    let put = Ways {
        changes: Changes::Put,
        ..Ways::default()
    };
    vec![
        (STRICT, Ways::default(), By::ExternalId),
        (STRICT, put, By::ExternalId),
        (as_made.0, as_made.1.clone(), By::ExternalId),
        (as_made.0, as_made.1, By::Account),
        (not.0, not.1, By::Account),
    ]
}

/// The rule for every step and each kind of app: what is written over or deleted waits at an address that is
/// not known as Robin's, whoever's it is and whatever id is in the account. Closing goes on with our id.
#[tokio::test]
async fn an_address_that_is_not_known_as_theirs_waits_for_a_person() {
    const DANA: &str = "Dana@Elsewhere.example.com";
    const NEW: &str = "robin.roy@example.com";
    let kim = has(KIM, "Kim Lee");
    // Kim once had this one. That it is known of them is not said to anybody.
    let mut lee = left(&has("lee@example.com", "Lee Park"));
    lee.known_as.push(DANA.to_owned());
    let mut waited = 0;
    for (quirks, ways, by) in known_by() {
        let main = |address: &str| json!([{ "value": address, "primary": true }]);
        let beside =
            |address: &str| json!([{ "value": ROBIN, "primary": true }, { "value": address }]);
        for (emails, said) in [
            (main(ROBIN), None),
            // It was told to the app, and in capitals it is the same one.
            (main("ROBIN@Example.COM"), None),
            (main(NEW), None),
            (main(KIM), Some(strange(KIM, std::slice::from_ref(&kim)))),
            (beside(KIM), Some(strange(KIM, std::slice::from_ref(&kim)))),
            (main(DANA), Some(strange(DANA, &[]))),
            (beside(DANA), Some(strange(DANA, &[]))),
            // What does not read as an address is not known either.
            (beside("Kim at home"), Some(strange("Kim at home", &[]))),
        ] {
            for (doing, closing) in [
                (Doing::Change, Closing::Deactivate),
                (Doing::Open, Closing::Deactivate),
                (Doing::Close, Closing::Deactivate),
                (Doing::Close, Closing::Delete),
            ] {
                let peer = StandIn::new(Quirks {
                    deletes: Deletes::Yes,
                    ..quirks
                });
                let app = app(&peer, &ways, closing);
                let mut robin = has(NEW, "Robin Roy");
                robin.known_as.push(ROBIN.to_owned());
                let mut there = with(account(ROBIN, "Robin Vega"), json!({ "emails": emails }));
                if by == By::ExternalId {
                    there = with(there, json!({ "externalId": id(&robin) }));
                }
                there = with(there, json!({ "active": doing != Doing::Open }));
                let at = peer.put_there(there).await;
                robin.account = Some(at.try_into().unwrap());
                if doing == Doing::Close {
                    robin = left(&robin);
                }

                let people = [robin.clone(), kim.clone(), lee.clone()];
                let step = preview(&app, &peer, &people).await.steps[0].1.clone();
                let alone = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
                assert_eq!(app.beside(&robin, &alone, &here(&people)), step);
                let case = format!("{doing:?} {closing:?} {by:?} {emails} {ways:?} {step:?}");
                assert_eq!(step.strange(), said.as_slice(), "{case}");
                let goes_on =
                    doing == Doing::Close && closing == Closing::Deactivate && by == By::ExternalId;
                let waits = said.is_some() && !goes_on;
                assert_eq!(step.waits_for_a_person(), waits, "{case}");
                assert_eq!(alone.waits_for_a_person(), waits, "{case}");
                assert!(!format!("{step:?}").contains('@'));
                waited += usize::from(waits);

                // One yes settles it for good.
                let seen = step.account().unwrap();
                let mut known = robin.clone();
                known.known_as.extend(seen.addresses.iter().cloned());
                let again = app.look_up(&peer, &known, &nobody(), NOW).await.unwrap();
                assert!(
                    again.strange().is_empty() && !again.waits_for_a_person(),
                    "{case}"
                );
                // It is good for the doing, whether it was kept before that or not.
                let person = if waits { known } else { robin };
                assert!(take(&app, &peer, &person, &step).await.is_ok(), "{case}");
                assert_eq!(peer.writes(), 1, "{case}");
            }
        }
    }
    assert_eq!(waited, 5 * 5 * 4 - 3 * 5);
}

/// An address that the app was told for Robin is the one that Kim shows here by now, as sales@ goes from who
/// leaves to who comes after, and Kim uses the account. It was known as Robin's, and that no longer counts.
#[tokio::test]
async fn an_address_that_went_from_robin_to_kim_waits_for_a_person() {
    const SALES: &str = "sales@example.com";
    for (quirks, ways, by) in known_by() {
        for (leaves, closing) in [
            (false, Closing::Deactivate),
            (true, Closing::Deactivate),
            (true, Closing::Delete),
        ] {
            let peer = StandIn::new(quirks);
            let app = app(&peer, &ways, closing);
            let mut robin = has(ROBIN, "Robin Vega");
            robin.known_as.push(SALES.to_owned());
            let mut there = account(SALES, "Kim Lee");
            if by == By::ExternalId {
                there = with(there, json!({ "externalId": id(&robin) }));
            }
            robin.account = Some(peer.put_there(there).await.try_into().unwrap());
            if leaves {
                robin = left(&robin);
            }
            let people = [robin.clone(), has(SALES, "Kim Lee")];
            let shown = preview(&app, &peer, &people).await.steps[0].1.clone();
            let alone = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
            assert_eq!(app.beside(&robin, &alone, &here(&people)), shown);
            let case = format!("{leaves} {closing:?} {by:?} {:?}", ways.external_ids);
            assert_eq!(shown.strange(), [strange(SALES, &people[1..])], "{case}");
            let goes_on = leaves && closing == Closing::Deactivate && by == By::ExternalId;
            assert_eq!(shown.waits_for_a_person(), !goes_on, "{case}");
        }
    }
}

/// The same address comes into the account between the look and the doing. Nothing that `take` knows says
/// that it is Kim's by now, so any address that was not seen is enough.
#[tokio::test]
async fn an_address_that_was_theirs_once_is_not_deleted_unseen() {
    const SALES: &str = "sales@example.com";
    for (quirks, ways, by) in known_by() {
        for main in [true, false] {
            let peer = StandIn::new(Quirks {
                deletes: Deletes::Yes,
                ..quirks
            });
            let app = app(&peer, &ways, Closing::Delete);
            let mut robin = has(ROBIN, "Robin Vega");
            robin.known_as.push(SALES.to_owned());
            let mut there = account(ROBIN, "Robin Vega");
            if by == By::ExternalId {
                there = with(there, json!({ "externalId": id(&robin) }));
            }
            let at = peer.put_there(there).await;
            robin.account = Some(at.clone().try_into().unwrap());
            let gone = left(&robin);
            let step = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
            assert!(!step.waits_for_a_person());
            let emails =
                json!([{ "value": ROBIN, "primary": !main }, { "value": SALES, "primary": main }]);
            peer.alter(&at, json!({ "emails": emails })).await;
            let done = take(&app, &peer, &gone, &step).await;
            assert_eq!((done, peer.writes()), (Err(Fault::Different), 0));
        }
    }
}

/// With our id in it and no address at all, the user name stands for one, or else the name.
#[tokio::test]
async fn an_account_without_an_address_waits_when_its_names_are_not_theirs() {
    let silent = json!({ "active": true, "emails": [] });
    for (names, said) in [
        (
            json!({ "userName": "kim", "displayName": "Kim Lee" }),
            Some("kim"),
        ),
        (json!({ "userName": "kim" }), Some("kim")),
        (json!({ "displayName": "Kim Lee" }), Some("Kim Lee")),
        // One of the two is Robin's.
        (
            json!({ "userName": "kim", "displayName": "Robin Vega" }),
            None,
        ),
        (
            json!({ "userName": "Robin.V", "displayName": "Kim Lee" }),
            None,
        ),
        // Nothing in it says that it is anybody else's.
        (json!({}), None),
    ] {
        let peer = StandIn::new(STRICT);
        let mut robin = has(ROBIN, "Robin Vega");
        robin.known_as.push("robin.v".to_owned());
        let there = with(
            with(silent.clone(), names.clone()),
            json!({ "externalId": id(&robin) }),
        );
        let at = peer.put_there(there).await;
        robin.account = Some(at.try_into().unwrap());
        let [closes, deletes] = [Closing::Deactivate, Closing::Delete]
            .map(|closing| app(&peer, &Ways::default(), closing));
        let step = closes.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        assert!(matches!(
            step,
            Step::Change {
                by: By::ExternalId,
                ..
            }
        ));
        let expected: Vec<_> = said.map(|said| strange(said, &[])).into_iter().collect();
        assert_eq!(step.strange(), expected, "{names}");
        assert_eq!(step.waits_for_a_person(), said.is_some(), "{names}");
        // What somebody who left is called is not kept. So the name says nothing for them.
        let gone = left(&robin);
        let closed = closes.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
        assert!(!closed.waits_for_a_person(), "{names}");
        let deleted = deletes.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
        let is_kims = said.is_some() || names["userName"] == "kim";
        assert_eq!(deleted.waits_for_a_person(), is_kims, "{names}");
    }
}

/// An address that the app sends as something else than a text is not known as anybody's, and it is there.
#[tokio::test]
async fn an_address_that_does_not_read_waits_for_a_person() {
    let robin = has(ROBIN, "Robin Vega");
    for value in [json!({ "address": KIM }), json!([KIM]), json!(1.5)] {
        let peer = StandIn::new(STRICT);
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        let emails = json!([{ "value": value, "primary": true }]);
        let ours = json!({ "externalId": id(&robin), "emails": emails });
        peer.put_there(with(account(ROBIN, "Robin Vega"), ours))
            .await;
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        assert_eq!(step.strange(), [strange(&value.to_string(), &[])]);
        assert!(step.waits_for_a_person());
        // With a yes it is replaced, as it is the main one.
        let done = take(&app, &peer, &robin, &step).await.unwrap().unwrap();
        assert_eq!(done.addresses, [ROBIN]);
    }
}

/// The change was made, by a program that was stopped before it heard of it. Then Kim's address came beside.
#[tokio::test]
async fn what_was_done_before_is_not_theirs_when_another_address_came_into_it() {
    for (quirks, ways, by) in known_by() {
        let peer = StandIn::new(quirks);
        let app = app(&peer, &ways, Closing::Deactivate);
        let mut robin = has(ROBIN, "Robin Roy");
        let mut there = account(ROBIN, "Robin Vega");
        if by == By::ExternalId {
            there = with(there, json!({ "externalId": id(&robin) }));
        }
        let at = peer.put_there(there).await;
        robin.account = Some(at.clone().try_into().unwrap());
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let done = take(&app, &peer, &robin, &step).await;
        // Heard of it the second time.
        assert_eq!(take(&app, &peer, &robin, &step).await, done);
        let beside = json!([{ "value": ROBIN, "primary": true }, { "value": KIM }]);
        peer.alter(&at, json!({ "emails": beside })).await;
        let done = take(&app, &peer, &robin, &step).await;
        assert_eq!(
            (done, peer.writes()),
            (Err(Fault::Different), 1),
            "{ways:?}"
        );
    }

    // The same after taking over.
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let at = peer.put_there(from_another_system()).await;
    let robin = has(ROBIN, "Robin Vega");
    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
        panic!("{step:?}")
    };
    assert!(seen.strange_to(&robin).is_empty());
    assert_eq!(seen.strange_to(&has(KIM, "Kim Lee")), [ROBIN]);
    app.take_over(&peer, &robin, seen, &nobody(), NOW)
        .await
        .unwrap();
    let beside = json!([{ "value": ROBIN, "primary": true }, { "value": KIM }]);
    peer.alter(&at, json!({ "emails": beside })).await;
    let done = app.take_over(&peer, &robin, seen, &nobody(), NOW).await;
    assert_eq!((done, peer.writes()), (Err(Fault::Different), 1));
}

/// Between the look and the yes, the app was set to delete.
#[tokio::test]
async fn a_yes_to_closing_is_none_to_deleting() {
    let peer = StandIn::new(STRICT);
    let robin = has(ROBIN, "Robin Vega");
    let ours = json!({ "externalId": id(&robin) });
    peer.put_there(with(account(ROBIN, "Robin Vega"), ours))
        .await;
    let gone = left(&robin);
    let [closes, deletes] =
        [Closing::Deactivate, Closing::Delete].map(|closing| app(&peer, &Ways::default(), closing));
    for (one, other) in [(&closes, &deletes), (&deletes, &closes)] {
        let step = one.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
        let done = take(other, &peer, &gone, &step).await;
        assert_eq!((done, peer.writes()), (Err(Fault::Different), 0));
    }
}

/// Robin left. One account has our id, and the one that was kept before has an id from elsewhere and Kim's
/// address. The first is closed, and the second is of no interest to anybody's step for Robin.
#[tokio::test]
async fn an_account_that_was_theirs_before_does_not_keep_theirs_open() {
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let mut robin = has(ROBIN, "Robin Vega");
    let ours = json!({ "externalId": id(&robin) });
    peer.put_there(with(account(ROBIN, "Robin Vega"), ours))
        .await;
    let kims = json!({ "externalId": "other-system-7" });
    let before = peer.put_there(with(account(KIM, "Kim Lee"), kims)).await;
    robin.account = Some(before.try_into().unwrap());
    let people = [left(&robin), has(KIM, "Kim Lee")];
    let shown = preview(&app, &peer, &people).await.steps[0].1.clone();
    let alone = app
        .look_up(&peer, &people[0], &nobody(), NOW)
        .await
        .unwrap();
    assert_eq!(app.beside(&people[0], &alone, &here(&people)), shown);
    assert!(matches!(shown, Step::Close { .. }) && !shown.waits_for_a_person());
}

/// An id from elsewhere that is no text we read is still one.
#[tokio::test]
async fn an_id_that_does_not_read_is_not_none() {
    let robin = has(ROBIN, "Robin Vega");
    for foreign in [
        json!(12345678901234567890123.0),
        json!({ "value": "x" }),
        json!(["x"]),
        json!(true),
    ] {
        let peer = StandIn::new(STRICT);
        let theirs = with(
            account(ROBIN, "Robin Vega"),
            json!({ "externalId": foreign }),
        );
        peer.put_there(theirs).await;
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let Step::Unclear(Unclear::AnotherId(there)) = &step else {
            panic!("{foreign} {step:?}")
        };
        // A person is shown what stands there.
        assert_eq!(there.external_id, Some(foreign.to_string()));
    }
    // One that says nothing is none.
    for nothing in [json!(null), json!(""), json!(" ")] {
        let peer = StandIn::new(STRICT);
        let theirs = with(
            account(ROBIN, "Robin Vega"),
            json!({ "externalId": nothing }),
        );
        peer.put_there(theirs).await;
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        assert!(
            matches!(
                step,
                Step::Change {
                    by: By::Address,
                    ..
                }
            ),
            "{step:?}"
        );
    }
}

/// Two previews that say something else have two prints, and the order of an app's list says nothing.
#[tokio::test]
async fn a_print_is_of_what_was_shown() {
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let mut robin = has(ROBIN, "Robin Vega");
    robin.account = Some("gone".to_owned().try_into().unwrap());
    let people = [robin];
    let mut listing = Listing::new();
    app.read_on(&peer, &mut listing, NOW).await.unwrap();
    let one = app.preview(&people, &nobody(), &listing).unwrap();
    app.ask_for(&peer, &people, &mut listing, NOW)
        .await
        .unwrap();
    let two = app.preview(&people, &nobody(), &listing).unwrap();
    assert_ne!(one.steps, two.steps);
    assert_ne!(one.print, two.print);

    let people = [has(ROBIN, "Robin Vega")];
    let twice = [
        with(account(ROBIN, "Robin Vega"), json!({ "id": "a" })),
        with(account(ROBIN, "Robin Roy"), json!({ "id": "b" })),
    ];
    let mut said = Vec::new();
    for order in [[0, 1], [1, 0]] {
        let peer = Shows(order.map(|at| twice[at].clone()).to_vec());
        let mut listing = Listing::new();
        app.read_on(&peer, &mut listing, NOW).await.unwrap();
        said.push(app.preview(&people, &nobody(), &listing).unwrap());
    }
    assert!(matches!(
        said[0].steps[0].1,
        Step::Unclear(Unclear::SeveralAccounts(_))
    ));
    assert_eq!(
        (&said[0].steps, said[0].print),
        (&said[1].steps, said[1].print)
    );
}

/// An app whose list is this one, in this order.
struct Shows(Vec<Value>);

impl Sends for Shows {
    async fn send(&self, _: Request) -> Result<Answer, NotSent> {
        let list = json!({ "totalResults": self.0.len(), "Resources": self.0 });
        Ok(Answer {
            status: 200,
            retry_after: None,
            body: list.to_string().into_bytes(),
        })
    }
}

/// An id of ours whose person has left is another id like any, and so is one that does not read.
#[tokio::test]
async fn an_id_of_somebody_who_left_gives_way_to_a_yes_too() {
    let robin = has(ROBIN, "Robin Vega");
    for theirs in [json!(id(&has(KIM, "Kim Lee"))), json!({ "value": 1 })] {
        let peer = StandIn::new(STRICT);
        let app = app(&peer, &Ways::default(), Closing::Deactivate);
        peer.put_there(with(
            account(ROBIN, "Kim Lee"),
            json!({ "externalId": theirs }),
        ))
        .await;
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
            panic!("{step:?}")
        };
        let after = app
            .take_over(&peer, &robin, seen, &nobody(), NOW)
            .await
            .unwrap();
        assert_eq!(after.external_id, Some(id(&robin)));
    }
}

#[tokio::test]
async fn two_people_who_lead_to_one_account_are_both_said() {
    let robin = has(ROBIN, "Robin Vega");
    // Two people here lead to it, which is said before anybody is asked for a yes.
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let emails = json!({ "emails": [{ "value": ROBIN, "primary": true }, { "value": KIM }] });
    let at = peer.put_there(with(from_another_system(), emails)).await;
    let people = [robin.clone(), has(KIM, "Kim Lee")];
    let several = preview(&app, &peer, &people).await.steps.remove(0).1;
    let both = ("several", vec![people[1].id.into()], Some(at.as_str()));
    assert_eq!(whose(&several), both);
    let alone = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    assert!(matches!(alone, Step::Unclear(Unclear::AnotherId(_))));
    assert_eq!(app.beside(&robin, &alone, &here(&people)), several);
}

/// An app that says yes to our id and keeps the other one all the same.
#[tokio::test]
async fn an_account_that_keeps_the_other_id_is_not_taken_over() {
    let robin = has(ROBIN, "Robin Vega");
    let quirks = Quirks {
        external_ids: ExternalIds::KeptAsMade,
        ..STRICT
    };
    let peer = StandIn::new(quirks);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    peer.put_there(from_another_system()).await;
    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
        panic!("{step:?}")
    };
    let taken = app.take_over(&peer, &robin, seen, &nobody(), NOW).await;
    assert_eq!((taken, peer.writes()), (Err(Fault::NotSure), 1));

    // Where no id is kept, there is none to take over.
    let ways = Ways {
        external_ids: ExternalIds::NotKept,
        ..Ways::default()
    };
    let app = common::app(&peer, &ways, Closing::Deactivate);
    let taken = app.take_over(&peer, &robin, seen, &nobody(), NOW).await;
    assert_eq!((taken, peer.writes()), (Err(Fault::Unclear), 1));
}

/// Stopped after each request, and tried again.
#[tokio::test]
async fn taking_over_can_be_stopped_anywhere() {
    let robin = has(ROBIN, "Robin Vega");
    let [as_made, _] = never_take_ours();
    for (how, after, (quirks, ways)) in EVERY_WAY.into_iter().flat_map(|how| {
        let both = [(STRICT, Ways::default()), as_made.clone()];
        both.map(|kind| (0..12).map(move |after| (how, after, kind.clone())))
            .into_iter()
            .flatten()
    }) {
        {
            let peer = StandIn::new(quirks);
            let app = app(&peer, &ways, Closing::Deactivate);
            peer.put_there(from_another_system()).await;
            let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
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
            let nobody = nobody();
            let done = tokio::select! {
                done = app.take_over(&way, &robin, seen, &nobody, NOW) => Some(done),
                () = way.died.notified() => None,
            };
            if let Some(Err(fault)) = done {
                assert_eq!(fault, Fault::NoAnswer, "{how:?} {after}");
            }
            let again = app
                .take_over(&peer, &robin, seen, &nobody, NOW)
                .await
                .unwrap();
            let has_ours = ways.external_ids == ExternalIds::Kept;
            assert_eq!(again.external_id == Some(id(&robin)), has_ours);
            let robin = robin.after_a_yes_to(seen);
            let step = app.look_up(&peer, &robin, &nobody, NOW).await.unwrap();
            assert_eq!(field_of(&step), []);
            assert!(!step.waits_for_a_person());
            assert_eq!(peer.all().await.len(), 1);
        }
    }
}

/// Another system made the account, and its id stays in there for good. The yes to that id is kept, and is
/// good for as long as a first yes to an account without any.
#[tokio::test]
async fn a_yes_to_an_id_that_stays_is_kept_with_it() {
    let [(quirks, ways), _] = never_take_ours();
    let peer = StandIn::new(quirks);
    let app = app(&peer, &ways, Closing::Deactivate);
    let at = peer.put_there(from_another_system()).await;
    let robin = has(ROBIN, "Robin Vega");
    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let Step::Unclear(Unclear::AnotherId(seen)) = &step else {
        panic!("{step:?}")
    };
    // Kim works here, and the id is Kim's: no yes is asked for then, and none counts.
    let kim = Person {
        account: Some(seen.id.clone()),
        ..has(KIM, "Kim Lee")
    };
    let taken = app.take_over(&peer, &robin, seen, &here(&[kim]), NOW).await;
    assert_eq!((taken, peer.writes()), (Err(Fault::Different), 0));

    let after = app
        .take_over(&peer, &robin, seen, &nobody(), NOW)
        .await
        .unwrap();
    assert_eq!(after.external_id.as_deref(), Some("other-system-7"));
    assert_eq!(after.name.as_deref(), Some("Robin Vega"));
    let mut robin = robin.after_a_yes_to(seen);
    assert_eq!(robin.other_id.as_deref(), Some("other-system-7"));

    // What comes later goes on by itself, and Kim is kept from it.
    robin.should = has(ROBIN, "Robin Roy").should;
    let change = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    assert!(!change.waits_for_a_person());
    assert_eq!(field_of(&change), [Field::Name]);
    take(&app, &peer, &robin, &change).await.unwrap();
    let both = preview(&app, &peer, &[robin.clone(), has(ROBIN, "Kim Lee")]).await;
    assert!(
        both.steps
            .iter()
            .all(|(_, step)| matches!(step, Step::Unclear(_)))
    );

    let gone = left(&robin);
    let close = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
    assert!(
        matches!(
            close,
            Step::Close {
                by: By::Account,
                ..
            }
        ) && !close.waits_for_a_person()
    );

    // It is a yes to this id in this account, in an app of this kind, and while something fits.
    let kims = json!({ "emails": [{ "value": KIM, "primary": true }], "userName": "kim" });
    for (since, expected) in [
        (json!({ "externalId": "other-system-8" }), "another"),
        (kims, "none"),
    ] {
        let peer = StandIn::new(quirks);
        let at = peer.put_there(from_another_system()).await;
        peer.alter(&at, since).await;
        let gone = Person {
            account: Some(at.try_into().unwrap()),
            ..gone.clone()
        };
        let step = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
        let is_so = match &step {
            Step::Unclear(Unclear::AnotherId(_)) => expected == "another",
            Step::Unclear(Unclear::NoLongerFits(_)) => expected == "none",
            _ => false,
        };
        assert!(is_so, "{expected} {step:?}");
        assert!(take(&app, &peer, &gone, &close).await.is_err());
        assert_eq!(peer.writes(), 0);
    }
    let elsewhere = Person {
        account: Some("another-account".to_owned().try_into().unwrap()),
        ..robin.clone()
    };
    let step = app
        .look_up(&peer, &elsewhere, &nobody(), NOW)
        .await
        .unwrap();
    assert!(matches!(step, Step::Unclear(Unclear::AnotherId(_))));
    let takes_ours = common::app(&peer, &Ways::default(), Closing::Deactivate);
    let step = takes_ours.preview(&[robin.clone()], &nobody(), &{
        let mut listing = Listing::new();
        takes_ours.read_on(&peer, &mut listing, NOW).await.unwrap();
        listing
    });
    assert!(matches!(
        step.unwrap().steps[0].1,
        Step::Unclear(Unclear::AnotherId(_))
    ));

    assert_eq!(take(&app, &peer, &gone, &close).await, Ok(None));
    assert_eq!(peer.all().await[0]["active"], false);
    assert_eq!(peer.all().await[0]["id"], at);
}

/// An address that comes in between the look and the closing is closed with our id in the account, and told.
#[tokio::test]
async fn what_was_there_right_before_is_told() {
    let peer = StandIn::new(STRICT);
    let app = app(&peer, &Ways::default(), Closing::Deactivate);
    let robin = has(ROBIN, "Robin Vega");
    let ours = json!({ "externalId": id(&robin) });
    let at = peer
        .put_there(with(account(ROBIN, "Robin Vega"), ours))
        .await;
    let gone = left(&robin);
    let step = app.look_up(&peer, &gone, &nobody(), NOW).await.unwrap();
    assert!(step.strange().is_empty());
    let emails = json!([{ "value": ROBIN, "primary": true }, { "value": KIM }]);
    peer.alter(&at, json!({ "emails": emails })).await;
    // The second time it is closed already.
    for _ in 0..2 {
        let done = app.take(&peer, &gone, &step, NOW).await.unwrap();
        assert_eq!(done.account, None);
        assert_eq!(done.before.unwrap().strange_to(&gone), [KIM]);
        assert_eq!(peer.writes(), 1);
    }
    peer.removes(&at);
    let done = app.take(&peer, &gone, &step, NOW).await.unwrap();
    assert_eq!((done.account, done.before), (None, None));

    // The same for what is kept, made and changed.
    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let made = app.take(&peer, &robin, &step, NOW).await.unwrap();
    assert!(made.account.is_some() && made.before.is_none());
    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let kept = app.take(&peer, &robin, &step, NOW).await.unwrap();
    assert_eq!(kept.before, kept.account);
    let roy = Person {
        should: has(ROBIN, "Robin Roy").should,
        ..robin.clone()
    };
    let step = app.look_up(&peer, &roy, &nobody(), NOW).await.unwrap();
    for (before, writes) in [("Robin Vega", 1), ("Robin Roy", 1)] {
        let written = peer.writes();
        let changed = app.take(&peer, &roy, &step, NOW).await.unwrap();
        assert_eq!(changed.account.unwrap().name.as_deref(), Some("Robin Roy"));
        assert_eq!(changed.before.unwrap().name.as_deref(), Some(before));
        assert_eq!(
            peer.writes() - written,
            if before == "Robin Roy" { 0 } else { writes }
        );
    }
}

/// Robin's account was handed to Kim in the app: Kim's address and name, and the user name stayed, as it
/// does in Slack. Both work here.
#[tokio::test]
async fn an_account_with_kims_address_is_not_made_robins_by_itself() {
    for (quirks, ways) in never_take_ours() {
        let peer = StandIn::new(quirks);
        let app = app(&peer, &ways, Closing::Deactivate);
        let at = peer.put_there(account(ROBIN, "Robin Vega")).await;
        let robin = has(ROBIN, "Robin Vega");
        let first = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let robin = taken(&robin, first.account().unwrap());
        let kims =
            json!({ "emails": [{ "value": KIM, "primary": true }], "displayName": "Kim Lee" });
        peer.alter(&at, kims).await;

        let people = [robin.clone(), has(KIM, "Kim Lee")];
        let shown = preview(&app, &peer, &people).await.steps[0].1.clone();
        let alone = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        for step in [shown, app.beside(&robin, &alone, &here(&people))] {
            let is_held = step.waits_for_a_person() || matches!(step, Step::Unclear(_));
            assert!(is_held, "{:?} {step:?}", ways.external_ids);
        }
    }
}

/// The person once somebody has said that this account is not theirs.
fn denied(person: &Person, account: &AppAccount) -> Person {
    let Should::Have(profile) = &person.should else {
        panic!("they should have none")
    };
    let own = person.known_as.iter().chain([&profile.address]);
    let there = account.addresses.iter().chain([&account.user_name]);
    let pointed = points_to(
        person.id,
        own.map(String::as_str),
        account.external_id.as_deref(),
        there.map(String::as_str),
    );
    let id = account.id.as_str().to_owned();
    Person {
        account: None,
        not_theirs: vec![NotTheirs { id, pointed }],
        ..person.clone()
    }
}

/// Refusal R40. Somebody has said that an account is not Robin's. It is Robin's by nothing that was in it then: none is made
/// beside it, nothing in it is changed, and it is not closed when Robin leaves. Our id, or another address of Robin's, asks
/// a person anew, and does nothing by itself.
#[tokio::test]
async fn an_account_that_is_not_theirs_is_asked_about_only_when_something_new_points_to_them() {
    let kept = (STRICT, Ways::default());
    for (quirks, ways) in never_take_ours().into_iter().chain([kept]) {
        let what = format!("{:?}", ways.external_ids);
        let peer = StandIn::new(quirks);
        let app = app(&peer, &ways, Closing::Delete);
        let at = peer.put_there(account(ROBIN, "Another Robin")).await;
        let robin = has(ROBIN, "Robin Vega");
        let first = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        let robin = denied(&robin, first.account().unwrap());
        let writes = peer.writes();
        let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
        assert!(
            matches!(&step, Step::NotTheirs(one) if one.id.as_str() == at),
            "{what} {step:?}"
        );
        assert_eq!(take(&app, &peer, &robin, &step).await, Ok(None));
        let shown = preview(&app, &peer, std::slice::from_ref(&robin)).await;
        assert_eq!(
            (&shown.steps[0].1, step.kind()),
            (&step, Kind::AddressTaken)
        );
        assert_eq!(shown.not_known, []);
        // Also when it is said beside it that it was theirs when the app was connected before.
        let mut gone = left(&robin);
        for before in [None, step.asks_about().map(|one| one.id.clone())] {
            gone.account = before;
            let step = app.look_at(&peer, &gone, &nobody(), NOW).await.unwrap();
            assert_eq!(step, Step::Nothing, "{what}");
        }
        // Nor does it make a question for Kim, whose address is in it too.
        peer.alter(
            &at,
            json!({ "emails": [{ "value": ROBIN }, { "value": KIM }] }),
        )
        .await;
        let kim = has(KIM, "Kim Lee");
        let here = here(&[robin.clone(), kim.clone()]);
        let step = app.look_up(&peer, &kim, &here, NOW).await.unwrap();
        assert!(!matches!(step, Step::Unclear(_)), "{what} {step:?}");
        assert_eq!(peer.writes(), writes, "{what}");

        // An address that is Robin's by now, and was not when it was said.
        let mut other = robin.clone();
        other.known_as.push(KIM.to_owned());
        let step = app.look_up(&peer, &other, &nobody(), NOW).await.unwrap();
        assert!(step.waits_for_a_person(), "{what} {step:?}");
        if ways.external_ids == ExternalIds::NotKept {
            continue;
        }
        peer.alter(
            &at,
            json!({ "externalId": id(&robin), "emails": [{ "value": ROBIN }] }),
        )
        .await;
        for person in [&robin, &left(&robin)] {
            let step = app.look_up(&peer, person, &nobody(), NOW).await.unwrap();
            assert!(step.waits_for_a_person(), "{what} {step:?}");
        }
    }
}

/// Where a closed account does not hold its address, a second one with that address is no doubled one.
#[tokio::test]
async fn an_account_that_is_not_theirs_is_in_nobodys_way_once_its_address_is_free() {
    let peer = StandIn::new(STRICT);
    let ways = Ways {
        closed_holds_address: false,
        ..Ways::default()
    };
    let app = app(&peer, &ways, Closing::Deactivate);
    let at = peer.put_there(account(ROBIN, "Another Robin")).await;
    let robin = has(ROBIN, "Robin Vega");
    let first = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    let robin = denied(&robin, first.account().unwrap());
    peer.alter(&at, json!({ "active": false })).await;
    let step = app.look_up(&peer, &robin, &nobody(), NOW).await.unwrap();
    assert!(matches!(step, Step::Make(_)), "{step:?}");
}

fn field_of(step: &Step) -> Vec<Field> {
    match step {
        Step::Matched { .. } => Vec::new(),
        Step::Change { differences, .. } => differences.iter().map(|one| one.field).collect(),
        other => panic!("{other:?}"),
    }
}
