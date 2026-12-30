//! What whoever turns a login by SAML on is shown, and has to have seen for themselves (ticket 45, part g, refusal
//! R69).

use hallkeep_core::{
    Acting, ApprovalFailure, Approvals, Asked, Believed, Event, Failure, InTry, KnownKind, Maker,
    OutsideBefore, OutsideLoginChange, OutsideLoginFailure, OutsideLogins, SignedTry,
    TheirSamlChange, TurnOnOutside, Yes,
};

use crate::approvals::{to_ask, waits};
use crate::error::{Error, Result};
use crate::manage::tests::{inside, key_by};
use crate::outside_in_use::{Is, Tried, certificate, failed, now};

/// The login is off, and an owner beside the admin is there.
async fn start() -> Tried {
    let tried = Tried::create().await;
    tried.set(Is::Off).await;
    let a = &tried.fixture.a;
    tried.make_owner(a, &a.member).await;
    let ready = format!(
        "UPDATE organizations SET rules = '{{\"methods\": [\"passkey\"], \"second_step\": false}}'
        WHERE id = '{}'",
        a.organization
    );
    tried.fixture.database.run(ready).await;
    tried
}

fn fingerprint(of: u8) -> [u8; 32] {
    certificate(of, of).fingerprint
}

/// Goes there and comes back with an answer that this certificate signed.
async fn tries(tried: &Tried, by: &Acting, signed: u8) {
    comes_back(tried, by, signed, false).await;
}

async fn comes_back(tried: &Tried, by: &Acting, signed: u8, name_is_address: bool) {
    let version = tried.is().await.version;
    let signed = Some(SignedTry {
        with: fingerprint(signed),
        name_is_address,
    });
    let store = &tried.fixture.store;
    let done = store.outside_login_tried(by, tried.login, version, signed, now());
    assert!(done.await.unwrap());
}

async fn turns_on(tried: &Tried, by: &Acting, kept: &[u8]) -> Result<bool> {
    let read = TurnOnOutside {
        kept: kept.iter().copied().map(fingerprint).collect(),
        authorities: vec![fingerprint(2)],
        ..TurnOnOutside::at(tried.is().await.version)
    };
    let store = &tried.fixture.store;
    let on = store.turn_on_outside_login(by, tried.login, &read).await;
    on.map(|is| is.on)
}

async fn adds(tried: &Tried, by: &Acting, of: u8, key: u8) {
    let is = tried.is().await;
    let mut all = is.kind.saml().unwrap().certificates.clone();
    all.push(certificate(of, key));
    let change = OutsideLoginChange {
        saml: TheirSamlChange {
            certificates: Some(all),
            ..TheirSamlChange::default()
        },
        ..OutsideLoginChange::default()
    };
    let store = &tried.fixture.store;
    let changed = store.change_outside_login(by, tried.login, None, &change);
    changed.await.unwrap();
}

/// Refusal R69: an admin puts a certificate of their own beside the server's, and tries it. That it signed says nothing
/// for it, to nobody but them.
#[tokio::test]
async fn whoever_turns_one_on_has_tried_it_and_keeps_what_did_not_sign_with_a_word() {
    let tried = start().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    let admin = inside(store, a, &a.admin).await;
    let owner = inside(store, a, &a.member).await;
    let not_kept = || failed(OutsideLoginFailure::NotKept);
    let on = async |kept: &[u8]| turns_on(&tried, &owner, kept).await;
    assert_eq!(on(&[1, 2]).await, failed(OutsideLoginFailure::NotTried));
    tries(&tried, &admin, 2).await;
    let by_another = failed(OutsideLoginFailure::TriedByAnother);
    assert_eq!(on(&[1, 2]).await, by_another);
    tries(&tried, &owner, 1).await;
    assert_eq!(on(&[]).await, not_kept());
    assert_eq!(on(&[1]).await, not_kept());
    // The admin's own try takes the owner's away.
    tries(&tried, &admin, 2).await;
    assert_eq!(on(&[1, 2]).await, by_another);
    tries(&tried, &owner, 1).await;
    // Whoever has the key of the one that signed is that server, whichever certificate it is in.
    adds(&tried, &admin, 4, 1).await;
    assert_eq!(on(&[2]).await, failed(OutsideLoginFailure::NotTried));
    tries(&tried, &owner, 4).await;
    assert_eq!(on(&[1, 4]).await, not_kept());
    assert_eq!(
        turns_on(&tried, &admin, &[2]).await,
        failed(OutsideLoginFailure::ByOwner)
    );
    let read = TurnOnOutside::at(tried.is().await.version - 1);
    let old = store.turn_on_outside_login(&owner, tried.login, &read);
    let is = tried.is().await.version;
    assert_eq!(
        old.await.map(|is| is.on),
        Err(Failure::VersionOld(is).into())
    );
    assert_eq!(on(&[2]).await, Ok(true));
}

/// Refusal R69: an address can go to somebody else there, who then comes in as the person before them.
#[tokio::test]
async fn names_that_are_addresses_are_taken_with_a_word() {
    let tried = start().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    let admin = inside(store, a, &a.admin).await;
    let owner = inside(store, a, &a.member).await;
    let (with_key, _) = key_by(store, &admin, "watcher", [5; 32]).await;
    let is_refused = || failed(OutsideLoginFailure::NamesAreAddresses);
    let with_word = async |by: &Acting| {
        let read = TurnOnOutside {
            kept: vec![fingerprint(2)],
            names_are_addresses: true,
            ..TurnOnOutside::at(tried.is().await.version)
        };
        let on = store.turn_on_outside_login(by, tried.login, &read).await;
        on.map(|is| is.on)
    };
    comes_back(&tried, &owner, 1, true).await;
    assert_eq!(turns_on(&tried, &owner, &[2]).await, is_refused());
    // An agent says it too, and whoever says yes reads it.
    assert_eq!(turns_on(&tried, &with_key, &[2]).await, is_refused());
    let asked = waits(with_word(&with_key).await);
    assert!(believed(&asked).names_are_addresses);
    // It is of the last try alone.
    tries(&tried, &owner, 1).await;
    let asked = waits(turns_on(&tried, &with_key, &[2]).await);
    assert!(!believed(&asked).names_are_addresses);
    comes_back(&tried, &owner, 1, true).await;
    assert!(!tried.is().await.on);
    assert_eq!(with_word(&owner).await, Ok(true));
}

fn before(asked: &Asked) -> Box<OutsideBefore> {
    let mut events = asked.events.iter();
    let before = events.find_map(|event| match event {
        Event::OutsideLoginTurnedOn { before, .. } => before.clone(),
        _ => None,
    });
    before.unwrap()
}

fn believed(asked: &Asked) -> Believed {
    before(asked).believes.unwrap()
}

/// Refusal R69: the page of the yes has every certificate and the address, with who set each and when, what the owner's
/// own try shows of it, and what those people were called lately. The yes is for that and for nothing else.
#[tokio::test]
async fn a_yes_is_for_the_list_that_was_shown() {
    let tried = start().await;
    let (fixture, a) = (&tried.fixture, &tried.fixture.a);
    let store = &fixture.store;
    let admin = inside(store, a, &a.admin).await;
    let owner = inside(store, a, &a.member).await;
    let (with_key, _) = key_by(store, &admin, "watcher", [5; 32]).await;
    let since = format!(
        "ALTER TABLE outside_logins DISABLE TRIGGER USER;
        UPDATE outside_logins SET turned_on_at = now() - interval '1 hour',
            sign_in_set_at = now() - interval '2 hours' WHERE id = '{0}';
        ALTER TABLE outside_logins ENABLE TRIGGER USER;",
        tried.login
    );
    fixture.database.run(since).await;
    adds(&tried, &admin, 3, 3).await;
    adds(&tried, &with_key, 4, 1).await;
    let renamed = format!(
        "INSERT INTO audit_log (id, organization_id, kind, actor, actor_name, at, details)
        VALUES (gen_random_uuid(), '{}', 'member_changed', 'system', NULL, now(), jsonb_build_object(
            'member', jsonb_build_object('id', '{}', 'name', 'Vera of the server'),
            'changes', jsonb_build_array(jsonb_build_object('field', 'name', 'from', 'Vera of the server', 'to', 'x'))))",
        a.organization, a.admin.membership
    );
    fixture.database.run(renamed).await;

    let asks = async |kept: &[u8]| turns_on(&tried, &with_key, kept).await;
    tries(&tried, &admin, 1).await;
    let by_no_owner = failed(OutsideLoginFailure::TriedByAnother);
    assert_eq!(asks(&[2, 3]).await, by_no_owner);
    tries(&tried, &owner, 1).await;
    assert_eq!(asks(&[2]).await, failed(OutsideLoginFailure::NotKept));
    // The audit log lets go of a try one day, and the login still says whose it was.
    let gone = "ALTER TABLE audit_log DISABLE TRIGGER USER;
        DELETE FROM audit_log_about; DELETE FROM audit_log WHERE kind = 'outside_login_tried';
        ALTER TABLE audit_log ENABLE TRIGGER USER;";
    fixture.database.run(gone).await;
    let asked = waits(asks(&[2, 3]).await);
    let tried_by = before(&asked).tried_by;
    assert!(matches!(tried_by, Some(Maker::Person(one)) if one.id == a.member.membership));
    let is = believed(&asked);
    let each = is.certificates.iter();
    let each: Vec<_> = each
        .map(|one| (one.in_try, one.put.is_new, one.is_authority))
        .collect();
    let of = |of: u8| {
        let shown = hallkeep_core::shown_fingerprint(&fingerprint(of));
        let mut all = is.certificates.iter();
        let place = all.position(|one| one.fingerprint == shown).unwrap();
        (&is.certificates[place].put.who, each[place])
    };
    assert_eq!(of(1).1, (InTry::Signed, true, false));
    assert_eq!(of(2).1, (InTry::Nothing, true, true));
    assert_eq!(of(3).1, (InTry::Nothing, true, false));
    assert_eq!(of(4).1, (InTry::SameKey, true, false));
    assert!(!is.sign_in.is_new);
    let there = tried.is().await;
    let address = there.kind.saml().unwrap().sign_in.clone();
    assert_eq!(Some(&is.sign_in_address), address.as_ref());
    assert!(matches!(&of(3).0.by, Maker::Person(one) if one.id == a.admin.membership));
    let by_agent = of(4).0;
    assert!(matches!(&by_agent.by, Maker::Agent(one) if one.name == "watcher"));
    let word = by_agent.on_word_of.as_ref();
    assert_eq!(word.map(|one| one.id), Some(a.admin.membership));
    let mut known = asked.known.iter();
    let known = known.find(|one| one.id == a.admin.membership.as_uuid());
    let known = known.unwrap();
    assert_eq!(known.kind, KnownKind::Person);
    assert_eq!(known.before[0].was, "Vera of the server");
    // The API has the same people beside the login.
    let there = tried.is().await;
    let people = &there.kind.saml().unwrap().history.people;
    let there = people.iter().find(|one| one.id == known.id).unwrap();
    assert_eq!((&there.before, &there.at), (&known.before, &known.at));

    let approval = store.ask(&with_key, &to_ask(asked.clone()), now()).await;
    let id = approval.unwrap().id;
    let says_yes = async |seen: &str| {
        let yes = store.with_yes(Yes {
            approval: id,
            by: owner.clone(),
            seen: seen.to_owned(),
        });
        let read = TurnOnOutside {
            kept: [2, 3].map(fingerprint).to_vec(),
            authorities: vec![fingerprint(2)],
            ..TurnOnOutside::at(tried.is().await.version)
        };
        let on = yes.turn_on_outside_login(&with_key, tried.login, &read);
        on.await.map(|is| is.on)
    };
    // Another certificate signed since, so other ones are doubted.
    tries(&tried, &owner, 3).await;
    let Err(Error::Management(Failure::OutsideLogin(OutsideLoginFailure::NotKept))) =
        says_yes(&asked.seen).await
    else {
        panic!("the ones that nobody doubted before");
    };
    tries(&tried, &owner, 1).await;
    let Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(now_is)))) =
        says_yes(&asked.seen).await
    else {
        panic!("another try");
    };
    assert!(!tried.is().await.on);
    assert_eq!(says_yes(&now_is.seen).await, Ok(true));
}

/// Refusal R69: an owner who is disabled says nothing any more, so what they tried shows an agent's owner nothing.
#[tokio::test]
async fn the_try_of_an_owner_who_is_disabled_counts_no_more() {
    let tried = start().await;
    let (fixture, a) = (&tried.fixture, &tried.fixture.a);
    let admin = inside(&fixture.store, a, &a.admin).await;
    let owner = inside(&fixture.store, a, &a.member).await;
    let (with_key, _) = key_by(&fixture.store, &admin, "watcher", [5; 32]).await;
    tries(&tried, &owner, 1).await;
    waits(turns_on(&tried, &with_key, &[2]).await);
    let person = a.member.person.as_uuid();
    let disabled = format!("UPDATE people SET disabled_at = now() WHERE id = '{person}'");
    fixture.database.run(disabled).await;
    let asks = turns_on(&tried, &with_key, &[2]).await;
    assert_eq!(asks, failed(OutsideLoginFailure::TriedByAnother));
}
