//! What each code, link and change is refused for, and that one of many at once wins.

use std::cell::Cell;
use std::fmt::Debug;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use hallkeep_core::{
    Actor, Attempt, Decision, Departures, Failure, Invitations, Jobs, JustShown, KeyId, Made,
    Maker, Management, MemberKnown, NewInvitation, NewKey, NewLink, NewPasskey, Proven,
    RecoveryNeeds, Role, Sessions, SignInRefusal, SignIns, Try, Whose, Work, decide_access,
    decide_fully_signed_in, decide_inside, decide_key,
};
use sqlx::{AssertSqlSafe, Executor};
use time::Duration;
use tokio::task::JoinSet;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::set_default;
use tracing::{Event as Logged, Metadata, Subscriber};

use super::*;
use crate::changes::Walk;
use crate::testing::{Fixture, Member, Side, patient};

const BROWSER: [u8; 32] = [8; 32];
const OTHER_BROWSER: [u8; 32] = [9; 32];
const LINK: [u8; 32] = [7; 32];
const SHARED: &str = "shared@example.com";

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn job(work: Work) -> NewJob {
    let id = JobId::new();
    NewJob {
        id,
        whose: Whose::Nobody,
        app: None,
        key: id.to_string(),
        work,
        sealed: None,
    }
}

fn started(side: &Side, membership: MembershipId) -> StartedBy {
    StartedBy {
        organization: side.organization,
        membership,
        unless_come: false,
    }
}

fn passkey(id: u8) -> NewPasskey {
    NewPasskey {
        credential_id: vec![id; 16],
        credential: "{}".to_owned(),
        name: "Phone".to_owned(),
    }
}

async fn full(store: &Store, member: &Member) -> FullySignedIn {
    let decided = decide_fully_signed_in(store, member.person, member.session, now()).await;
    decided.unwrap().unwrap()
}

/// A second step that waits in this session to be shown to work.
async fn begin_totp(store: &Store, by: &FullySignedIn) -> Uuid {
    let (id, sealed) = (Uuid::now_v7(), vec![1]);
    let begin = MeansChange::BeginTotp { id, sealed };
    let begun = store.change_means(by, &begin, now()).await;
    assert!(matches!(begun, Ok(Changed::Done(_))), "{begun:?}");
    id
}

fn another_password() -> MeansChange {
    MeansChange::SetPassword {
        hash: "new".to_owned(),
    }
}

fn new_codes(replaces: Option<OffsetDateTime>) -> MeansChange {
    MeansChange::NewRecoveryCodes {
        codes: vec![[2; 32]],
        replaces,
    }
}

fn rename(id: Uuid) -> MeansChange {
    MeansChange::RenamePasskey {
        id,
        name: "Key".to_owned(),
    }
}

fn confirm(id: Uuid) -> MeansChange {
    MeansChange::ConfirmTotp {
        id,
        half_minute: 1,
        codes: vec![[1; 32]],
    }
}

async fn acting(store: &Store, side: &Side, who: &Member) -> Acting {
    let (person, session) = (who.person, who.session);
    let decided = decide_inside(store, person, side.organization, session, now()).await;
    decided.unwrap().unwrap()
}

/// How many of so many at the same moment did it.
async fn won<F>(count: u8, one: impl Fn(u8) -> F) -> usize
where
    F: Future<Output = Result<bool>> + Send + 'static,
{
    let mut tries = JoinSet::new();
    for at in 0..count {
        tries.spawn(one(at));
    }
    let done = tries.join_all().await;
    done.into_iter().filter(|done| *done == Ok(true)).count()
}

/// This part's share of the changes that [`crate::changes`] makes.
pub(crate) async fn every_change(walk: &mut Walk<'_>) {
    let work = Work::SendRecovery {
        started: Some(started(walk.side, walk.side.member.membership)),
    };
    let member = walk.side.member.membership;
    let job = job(work);
    let done = walk.store.start_recovery(walk.by, member, &job, now());
    walk.did("start_recovery", done.await).await;
    let done = walk.store.stop_recovery(walk.by, member, now());
    walk.did("stop_recovery", done.await).await;
}

fn code(purpose: CodeFor, person: Option<PersonId>) -> MailedCode {
    MailedCode {
        id: Uuid::now_v7(),
        browser: BROWSER,
        address: SHARED.to_owned(),
        purpose,
        person,
        app: None,
        account: None,
        sealed: b"sealed".to_vec(),
    }
}

async fn keep(store: &Store, code: &MailedCode, at: OffsetDateTime) {
    let job = job(Work::SendCode {
        code: code.id,
        signs_up: false,
    });
    store.keep_code(code, &job, None, at).await.unwrap();
}

#[tokio::test]
async fn a_code_by_mail_belongs_to_one_browser_and_has_five_tries() {
    let fixture = Fixture::create().await;
    let (store, asked) = (&fixture.store, now());
    let kept = code(CodeFor::SignIn, None);
    keep(store, &kept, asked).await;
    let tried = |id, browser, purpose, at| store.try_code(id, browser, purpose, at);
    let (sign_in, late) = (CodeFor::SignIn, asked + CODE_LASTS);
    for (id, browser, purpose, at) in [
        (kept.id, OTHER_BROWSER, sign_in, asked),
        (Uuid::now_v7(), BROWSER, sign_in, asked),
        (kept.id, BROWSER, CodeFor::Verify, asked),
        (kept.id, BROWSER, sign_in, late),
    ] {
        assert_eq!(
            tried(id, browser, purpose, at).await.unwrap().map(drop),
            None
        );
    }
    assert_eq!(store.use_code(kept.id, late).await, Ok(None));
    // None of these was a try. Of fifty at once there are five.
    let five = won(50, |_| {
        let (store, id) = (store.clone(), kept.id);
        async move {
            let tried = store.try_code(id, BROWSER, CodeFor::SignIn, now()).await?;
            Ok(tried.is_some_and(|tried| tried.address == SHARED && tried.sealed == b"sealed"))
        }
    });
    assert_eq!(five.await, 5);
}

#[tokio::test]
async fn a_code_by_mail_is_used_once() {
    let fixture = Fixture::create().await;
    let store = &fixture.store;
    let kept = code(CodeFor::SignIn, None);
    keep(store, &kept, now()).await;
    let used = won(50, |_| {
        let (store, id) = (store.clone(), kept.id);
        async move {
            let used = store.use_code(id, now()).await;
            used.map(|used| used.is_some())
        }
    });
    assert_eq!(used.await, 1);
    let tried = store
        .try_code(kept.id, BROWSER, CodeFor::SignIn, now())
        .await;
    assert!(tried.unwrap().is_none());
    // And it is not sent any more.
    assert!(store.code_to_send(kept.id, now()).await.unwrap().is_none());
}

/// The code is locked while it is looked up whose the address is, so whatever takes it back waits.
#[tokio::test]
async fn a_code_is_used_up_in_one_piece_with_the_look_whose_it_is() {
    let fixture = Fixture::create().await;
    let (store, database) = (&patient(&fixture.store), &fixture.database);
    let kept = code(CodeFor::SignIn, None);
    keep(store, &kept, now()).await;
    let mut other = database.superuser().await;
    let hold = "BEGIN; LOCK TABLE people IN ACCESS EXCLUSIVE MODE";
    other.execute(hold).await.unwrap();
    let meanwhile = async {
        database.until_one_waits().await;
        let free = "SELECT count(*) FROM (SELECT FROM email_codes FOR UPDATE SKIP LOCKED) c";
        let free = database.value(free).await;
        other.execute("COMMIT").await.unwrap();
        free
    };
    let all = database.value("SELECT count(*) FROM email_codes").await;
    let (used, free) = tokio::join!(store.use_code(kept.id, now()), meanwhile);
    let whose = used.unwrap().unwrap().whose;
    assert_eq!(whose.map(|(person, _)| person), Some(fixture.shared));
    let (all, free) = (all.parse::<u8>().unwrap(), free.parse::<u8>().unwrap());
    assert_eq!(free + 1, all);
}

/// An address goes over between the look for whoever has it and the look at what they have. Then it says
/// nothing of the one before, and they do not come with the number that they have since.
#[tokio::test]
async fn an_address_that_goes_over_meanwhile_finds_nobody() {
    let fixture = Fixture::create().await;
    let (store, database) = (&patient(&fixture.store), &fixture.database);
    let (first, second) = (fixture.shared.as_uuid(), fixture.a.member.person.as_uuid());
    for what in ["password", "code"] {
        let before = format!(
            "DELETE FROM person_emails WHERE address = '{SHARED}';
            INSERT INTO person_emails (id, person_id, address, verified_at) VALUES
                (gen_random_uuid(), '{first}', '{SHARED}', now()),
                (gen_random_uuid(), '{second}', '{SHARED}', NULL)"
        );
        database.run(before).await;
        assert_eq!(fixture.person_at(SHARED).await, Ok(Some(fixture.shared)));
        let mut other = database.superuser().await;
        let hold = "BEGIN; LOCK TABLE people IN ACCESS EXCLUSIVE MODE";
        other.execute(hold).await.unwrap();
        let goes_over = async {
            database.until_one_waits().await;
            let sql = format!(
                "UPDATE person_emails SET verified_at = NULL WHERE person_id = '{first}';
                UPDATE person_emails SET verified_at = now()
                    WHERE person_id = '{second}' AND address = '{SHARED}';
                UPDATE people SET means_version = means_version + 1 WHERE id = '{first}'; COMMIT"
            );
            other.execute(AssertSqlSafe(sql)).await.unwrap();
        };
        if what == "password" {
            let (kept, ()) = tokio::join!(store.password_of(SHARED), goes_over);
            let kept = kept.unwrap();
            assert_eq!((kept.person, kept.hash), (None, None));
        } else {
            let (whose, ()) = tokio::join!(store.person_at(SHARED), goes_over);
            assert_eq!(whose, Ok(None));
        }
        let is = fixture.person_at(SHARED).await;
        assert_eq!(is, Ok(Some(fixture.a.member.person)));
    }
}

#[tokio::test]
async fn a_code_is_sent_only_to_whoever_has_the_address() {
    let fixture = Fixture::create().await;
    let (store, database, shared) = (&fixture.store, &fixture.database, fixture.shared);
    let sent = async |code: &MailedCode, at| {
        keep(store, code, now()).await;
        let found = store.code_to_send(code.id, at).await.unwrap();
        found.filter(|code| code.has_somebody)
    };
    let sign_in = || code(CodeFor::SignIn, None);
    // A password alone makes a code worth something, whatever their organizations take.
    assert!(sent(&sign_in(), now()).await.unwrap().is_taken);
    database.run("DELETE FROM passwords").await;
    assert!(!sent(&sign_in(), now()).await.unwrap().is_taken);
    let takes = "UPDATE organizations SET rules = '{\"methods\": [\"email_code\"]}'";
    database.run(takes).await;
    let found = sent(&sign_in(), now()).await.unwrap();
    assert!(found.is_taken && found.purpose == CodeFor::SignIn && found.to == SHARED);
    assert!(
        sent(&sign_in(), now() + CODE_LASTS + Duration::MINUTE)
            .await
            .is_none()
    );
    let nobodys = MailedCode {
        address: "nobody@example.com".to_owned(),
        ..sign_in()
    };
    assert!(sent(&nobodys, now()).await.is_none());

    // To show that an address is theirs it goes there also when it does not count yet.
    let verify = |person| code(CodeFor::Verify, Some(person));
    database
        .run("UPDATE person_emails SET verified_at = NULL")
        .await;
    assert!(sent(&sign_in(), now()).await.is_none());
    assert!(sent(&verify(shared), now()).await.is_some());

    database
        .run("UPDATE person_emails SET verified_at = now()")
        .await;
    database.run("UPDATE people SET disabled_at = now()").await;
    assert!(sent(&sign_in(), now()).await.is_none());
}

#[tokio::test]
async fn the_state_between_two_steps_belongs_to_one_browser_and_is_used_once() {
    let fixture = Fixture::create().await;
    let (store, begun) = (&fixture.store, now());
    let step = FirstStep {
        person: fixture.shared,
        by: SignedInBy::EmailCode,
        proven_at: OffsetDateTime::UNIX_EPOCH,
        version: MeansVersion::from_i64(3),
        request: Some(RequestId::new()),
        through: Some(fixture.a.organization),
    };
    let id = store.keep_first_step(BROWSER, &step, begun).await.unwrap();
    let late = begun + FIRST_STEP_LASTS;
    for (id, browser, at) in [
        (id, OTHER_BROWSER, begun),
        (Uuid::now_v7(), BROWSER, begun),
        (id, BROWSER, late),
    ] {
        assert_eq!(store.first_step(id, browser, at).await, Ok(None));
        assert_eq!(store.take_first_step(id, browser, at).await, Ok(false));
    }
    assert_eq!(store.first_step(id, BROWSER, begun).await, Ok(Some(step)));
    let taken = won(50, |_| {
        let store = store.clone();
        async move { store.take_first_step(id, BROWSER, now()).await }
    });
    assert_eq!(taken.await, 1);
    assert_eq!(store.first_step(id, BROWSER, begun).await, Ok(None));
}

#[tokio::test]
async fn digits_and_recovery_codes_count_once() {
    let fixture = Fixture::create().await;
    let (store, member) = (&fixture.store, &fixture.a.member);
    let by = full(store, member).await;
    let person = member.person;
    begin_totp(store, &by).await;
    let begun = store.begun_totp(&by).await.unwrap().unwrap();
    // It was not shown to work yet.
    assert!(store.totp(person).await.unwrap().is_none());
    assert_eq!(store.use_totp(person, begun.id, 5).await, Ok(None));
    let codes: Vec<_> = (0..10).map(|at| [at; 32]).collect();
    let confirm = MeansChange::ConfirmTotp {
        id: begun.id,
        half_minute: 100,
        codes: codes.clone(),
    };
    let other = full(store, &fixture.a.admin).await;
    assert_eq!(
        store.change_means(&other, &confirm, now()).await,
        Ok(Changed::Gone)
    );
    let done = store.change_means(&by, &confirm, now()).await;
    assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
    assert_eq!(
        store.change_means(&by, &confirm, now()).await,
        Ok(Changed::Gone)
    );
    let has = store.has(person).await.unwrap();
    assert!(has.second_step && has.recovery_codes == 10);

    // The digits it was confirmed with are used, and so are all before.
    let whose = fixture.a.admin.person;
    for (person, half_minute) in [(person, 99), (person, 100), (whose, 101)] {
        let used = store.use_totp(person, begun.id, half_minute).await;
        assert_eq!(used, Ok(None), "{half_minute}");
    }
    let used = won(50, |_| {
        let (store, id) = (store.clone(), begun.id);
        async move {
            let used = store.use_totp(person, id, 101).await;
            used.map(|used| used.is_some())
        }
    });
    assert_eq!(used.await, 1);

    assert_eq!(
        store.use_recovery_code(whose, [3; 32], now()).await,
        Ok(None)
    );
    assert_eq!(
        store.use_recovery_code(person, [99; 32], now()).await,
        Ok(None)
    );
    let used = won(50, |_| {
        let store = store.clone();
        async move {
            let used = store.use_recovery_code(person, [3; 32], now()).await;
            used.map(|used| used.is_some())
        }
    });
    assert_eq!(used.await, 1);
    assert_eq!(store.has(person).await.unwrap().recovery_codes, 9);

    // New ones end the old ones.
    let made_at = store.own_means(person).await.unwrap().codes_made_at;
    let anew = |replaces| MeansChange::NewRecoveryCodes {
        codes: vec![[50; 32]],
        replaces,
    };
    // Also of 50 that a page sends at once, and never in place of others than it was made for.
    for other in [None, made_at.map(|at| at - Duration::SECOND)] {
        let done = store.change_means(&by, &anew(other), now()).await;
        assert_eq!(done, Ok(Changed::DoneBefore));
    }
    let by = Arc::new(by);
    let made = won(50, |_| {
        let (store, by, anew) = (store.clone(), by.clone(), anew(made_at));
        async move {
            let done = store.change_means(&by, &anew, now()).await;
            done.map(|done| matches!(done, Changed::Done(_)))
        }
    });
    assert_eq!(made.await, 1);
    assert_eq!(
        store.use_recovery_code(person, [4; 32], now()).await,
        Ok(None)
    );
    let done = store.use_recovery_code(person, [50; 32], now()).await;
    assert!(matches!(done, Ok(Some(_))), "{done:?}");
}

async fn passkeys_of(store: &Store, person: PersonId) -> Vec<Uuid> {
    let means = store.own_means(person).await.unwrap();
    means.passkeys.iter().map(|passkey| passkey.id).collect()
}

/// Refusal R24, as far as one's own ways in go.
#[tokio::test]
async fn of_two_ways_in_that_are_removed_at_once_one_stays() {
    for _ in 0..5 {
        let fixture = Fixture::create().await;
        let (store, member) = (&fixture.store, &fixture.a.member);
        let by = full(store, member).await;
        let add = store
            .add_passkey(&by, "login.example.com", &passkey(1), now())
            .await;
        assert!(matches!(add, Ok(Some(_))), "{add:?}");
        let ids = passkeys_of(store, member.person).await;
        assert_eq!(ids.len(), 2);
        // The password is no way in where a second step is asked for.
        let removed = won(20, |at| {
            let (store, id) = (store.clone(), ids[usize::from(at) % 2]);
            let (person, session) = (member.person, member.session);
            async move {
                let by = decide_fully_signed_in(&store, person, session, now()).await?;
                let remove = MeansChange::RemovePasskey { id };
                let done = store.change_means(&by.unwrap(), &remove, now()).await?;
                assert_ne!(done, Changed::SessionOver);
                Ok(matches!(done, Changed::Done(_)))
            }
        });
        assert_eq!(removed.await, 1);
        assert_eq!(passkeys_of(store, member.person).await.len(), 1);
    }
}

#[tokio::test]
async fn the_last_way_in_stays() {
    let fixture = Fixture::create().await;
    let (store, member, database) = (&fixture.store, &fixture.a.member, &fixture.database);
    let by = full(store, member).await;
    let id = passkeys_of(store, member.person).await[0];
    let change = async |change| store.change_means(&by, &change, now()).await.unwrap();
    assert_eq!(
        change(MeansChange::RemovePasskey { id }).await,
        Changed::LastWayIn
    );
    assert_eq!(change(MeansChange::RemoveSecondStep).await, Changed::Gone);
    let begun = begin_totp(store, &by).await;
    let done = change(confirm(begun)).await;
    assert!(matches!(done, Changed::Done(_)), "{done:?}");
    // Now the password and the app are one.
    let done = change(MeansChange::RemovePasskey { id }).await;
    assert!(matches!(done, Changed::Done(_)), "{done:?}");
    assert_eq!(
        change(MeansChange::RemovePasskey { id }).await,
        Changed::Gone
    );
    assert_eq!(
        change(MeansChange::RemovePassword).await,
        Changed::LastWayIn
    );
    assert_eq!(
        change(MeansChange::RemoveSecondStep).await,
        Changed::LastWayIn
    );
    let one_step = "UPDATE organizations SET rules = '{\"second_step\": false}'";
    database.run(one_step).await;
    let done = change(MeansChange::RemoveSecondStep).await;
    assert!(matches!(done, Changed::Done(_)), "{done:?}");
    assert_eq!(
        change(MeansChange::RemovePassword).await,
        Changed::LastWayIn
    );
    let log = "SELECT string_agg(concat_ws(':', kind, details ->> 'why'), ' ' ORDER BY id)
        FROM audit_log WHERE person_id IS NOT NULL
        AND kind IN ('passkey_removed', 'second_step_set', 'recovery_codes_made',
            'recovery_codes_removed', 'second_step_removed', 'password_removed')";
    let written = "second_step_set recovery_codes_made passkey_removed \
        recovery_codes_removed:step_removed second_step_removed";
    assert_eq!(database.value(log).await, written);
}

/// Somebody comes back who has a passkey and nothing else. What they never had is not said to be gone.
#[tokio::test]
async fn only_what_was_there_is_written_down_as_removed() {
    let fixture = Fixture::create().await;
    let (store, database) = (&fixture.store, &fixture.database);
    let person = fixture.a.member.person;
    let only_a_passkey = "DELETE FROM second_steps; DELETE FROM passwords";
    database.run(only_a_passkey).await;
    send(&fixture, Some(&fixture.a), LINK).await;
    let recovery = RecoverWith {
        keeps_old: Some(false),
        ..recover_with(person, a_passkey(1))
    };
    let done = store.recover(&recovery, now()).await;
    assert!(matches!(done, Ok(Some(_))), "{done:?}");
    let log = format!(
        "SELECT string_agg(kind, ' ' ORDER BY id) FROM audit_log
        WHERE person_id = '{}' AND kind LIKE '%\\_removed'",
        person.as_uuid()
    );
    assert_eq!(database.value(log).await, "passkey_removed");
}

/// A code by mail is no way in where no mail is sent.
#[tokio::test]
async fn a_code_that_cannot_be_sent_is_no_way_in_that_is_left() {
    let fixture = Fixture::create().await;
    let (store, member) = (&fixture.store, &fixture.a.member);
    let takes = "UPDATE organizations SET
        rules = '{\"methods\": [\"passkey\", \"password\", \"email_code\"], \"second_step\": false}'";
    fixture.database.run(takes).await;
    let by = full(store, member).await;
    let id = passkeys_of(store, member.person).await[0];
    let remove = async |change, mail| {
        let store = store.with_mail(mail);
        store.change_means(&by, &change, now()).await
    };
    let done = remove(MeansChange::RemovePasskey { id }, false).await;
    assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
    let last = remove(MeansChange::RemovePassword, false).await;
    assert_eq!(last, Ok(Changed::LastWayIn));
    let done = remove(MeansChange::RemovePassword, true).await;
    assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
}

/// Whoever knew the old password can be why there is a new one.
#[tokio::test]
async fn a_password_from_before_it_was_replaced_counts_for_nothing_beside_anything() {
    let fixture = Fixture::create().await;
    let (store, database, member) = (&fixture.store, &fixture.database, &fixture.a.member);
    let person = member.person;
    let takes = "UPDATE organizations SET
        rules = '{\"methods\": [\"passkey\", \"password\"], \"second_step\": true}'";
    database.run(takes).await;
    // Without a passkey, two things of theirs or a new password are enough to set up the rest.
    database.run("DELETE FROM passkeys").await;
    let totp = Proven::SecondStep(SecondStep::Totp);
    let code = Proven::SignIn(SignedInBy::EmailCode);
    let passkey = Proven::SignIn(SignedInBy::Passkey);
    let opens = async |session| {
        let decided = decide_access(store, person, fixture.a.app, None, session, now()).await;
        let is_full = decide_fully_signed_in(store, person, session, now()).await;
        let opens = matches!(decided.unwrap(), Decision::Granted(_));
        (opens, is_full.unwrap().is_ok())
    };
    let (all, none) = ((true, true), (false, false));
    let own = (false, true);
    for (at, beside, before, after) in [
        (90, None, own, none),
        (91, Some(totp), all, none),
        (92, Some(code), own, none),
        (93, Some(passkey), all, all),
    ] {
        let by = fixture.shown(person, SignedInBy::Password).await;
        let begun = store.start_session(person, by, [at; 32], now()).await;
        let (mut session, mut cookie) = (begun.unwrap().unwrap(), at);
        if let Some(beside) = beside {
            cookie = at + 10;
            let more = fixture.shown(person, beside).await;
            let more = store.step_up(person, session, more, [cookie; 32], now());
            session = more.await.unwrap().unwrap();
        }
        assert_eq!(opens(session).await, before, "{beside:?}");
        let by = decide_fully_signed_in(store, person, session, now()).await;
        let by = by.unwrap().unwrap();
        let done = store.change_means(&by, &another_password(), now()).await;
        assert!(matches!(done, Ok(Changed::Done(_))), "{beside:?} {done:?}");
        assert_eq!(opens(session).await, after, "{beside:?}");

        // Where it was all that they showed they are not signed in, and nothing takes it along.
        let is_open = matches!(at, 92 | 93);
        let found = store.session([cookie; 32], now()).await.unwrap();
        assert_eq!(found.is_some(), is_open, "{beside:?}");
        let more = fixture.shown(person, totp).await;
        let more = store.step_up(person, session, more, [at + 50; 32], now());
        assert_eq!(more.await.unwrap().is_some(), is_open, "{beside:?}");
        let next = store.session([at + 50; 32], now()).await.unwrap();
        let old = Proven::SignIn(SignedInBy::Password);
        for found in [found, next].into_iter().flatten() {
            assert!(found.proofs.iter().all(|proof| proof.proven != old));
        }
    }
}

/// A key that someone has seen is not the one that the next one is shown.
#[tokio::test]
async fn a_second_step_that_was_begun_belongs_to_its_session() {
    let fixture = Fixture::create().await;
    let (store, member) = (&fixture.store, &fixture.a.member);
    let person = member.person;
    let begin = async |cookie| {
        let by = SignedInBy::Passkey;
        let begun = store.start_session(person, by, cookie, now()).await;
        begun.unwrap().unwrap()
    };
    let full = async |session| {
        let by = decide_fully_signed_in(store, person, session, now()).await;
        by.unwrap().unwrap()
    };
    let begun = async |by: &FullySignedIn| {
        let found = store.begun_totp(by).await.unwrap();
        found.map(|kept| kept.id)
    };
    let (one, two) = (begin([20; 32]).await, begin([21; 32]).await);
    let (one, two) = (full(one).await, full(two).await);
    let seen = begin_totp(store, &one).await;
    assert_eq!(begun(&one).await, Some(seen));
    // The fixture has one that belongs to nobody any more, and it is not shown either.
    assert_eq!(begun(&two).await, None);
    let done = store.change_means(&two, &confirm(seen), now()).await;
    assert_eq!(done, Ok(Changed::Gone));
    // Each has its own, and a new one takes the place only of one's own.
    let own = begin_totp(store, &two).await;
    assert_eq!(
        (begun(&one).await, begun(&two).await),
        (Some(seen), Some(own))
    );
    let anew = begin_totp(store, &two).await;
    assert_eq!(
        (begun(&one).await, begun(&two).await),
        (Some(seen), Some(anew))
    );
    let done = store.change_means(&two, &confirm(own), now()).await;
    assert_eq!(done, Ok(Changed::Gone));
    // Nor does the session that takes the place of one get its key.
    let more = Proven::SignIn(SignedInBy::EmailCode);
    let next = store.step_up(person, one.session(), more, [22; 32], now());
    let next = full(next.await.unwrap().unwrap()).await;
    assert_eq!(begun(&next).await, None);
    // All of them go when something is taken away.
    let set = MeansChange::SetPassword {
        hash: "new".to_owned(),
    };
    let done = store.change_means(&two, &set, now()).await;
    assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
    assert_eq!(begun(&two).await, None);
    let left = format!(
        "SELECT count(*) FROM second_steps WHERE person_id = '{}'",
        person.as_uuid()
    );
    assert_eq!(fixture.database.value(left).await, "0");
    let last = begin_totp(store, &two).await;
    let done = store.change_means(&two, &confirm(last), now()).await;
    assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
    assert_eq!(store.totp(person).await.unwrap().unwrap().id, last);
}

/// What was typed on the page of a link was typed with what they had then.
#[tokio::test]
async fn a_recovery_under_way_ends_when_something_is_taken_away() {
    for (which, ends) in [("password", true), ("codes", true), ("name", false)] {
        let fixture = Fixture::create().await;
        let (store, member) = (&fixture.store, &fixture.a.member);
        let (person, by) = (member.person, full(store, member).await);
        let set = confirm(begin_totp(store, &by).await);
        let done = store.change_means(&by, &set, now()).await;
        assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
        send(&fixture, None, LINK).await;
        let step = SecondStep::RecoveryCode;
        let shown = store.shown_in_recovery(LINK, BROWSER, person, step, now());
        assert_eq!(shown.await, Ok(true));
        let change = match which {
            "password" => another_password(),
            "codes" => new_codes(store.own_means(person).await.unwrap().codes_made_at),
            _ => rename(passkeys_of(store, person).await[0]),
        };
        let done = store.change_means(&by, &change, now()).await;
        assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
        let recovery = recover_with(person, a_passkey(1));
        let recovered = store.recover(&recovery, now()).await;
        assert_eq!(recovered.map(|done| done.is_some()), Ok(!ends), "{which}");
    }
}

#[tokio::test]
async fn whoever_got_in_with_what_is_taken_away_is_out() {
    let fixture = Fixture::create().await;
    let (store, member) = (&fixture.store, &fixture.a.member);
    let person = member.person;
    let begin = async |cookie| {
        let by = fixture.shown(person, SignedInBy::Passkey).await;
        let begun = store.start_session(person, by, cookie, now()).await;
        begun.unwrap().unwrap()
    };
    let is_open = async |cookie| store.session(cookie, now()).await.unwrap().is_some();
    let by = full(store, member).await;
    let add = store
        .add_passkey(&by, "login.example.com", &passkey(1), now())
        .await;
    assert!(matches!(add, Ok(Some(_))), "{add:?}");

    let own = begin([20; 32]).await;
    let by = decide_fully_signed_in(store, person, own, now()).await;
    let by = by.unwrap().unwrap();
    for (at, change, ends) in [
        (
            30,
            MeansChange::RenamePasskey {
                id: passkeys_of(store, person).await[0],
                name: "Key".to_owned(),
            },
            false,
        ),
        (
            31,
            MeansChange::SetPassword {
                hash: "new".to_owned(),
            },
            true,
        ),
        (
            32,
            MeansChange::RemovePasskey {
                id: passkeys_of(store, person).await[0],
            },
            true,
        ),
        (33, MeansChange::RemovePassword, true),
        // Where there was none, nobody got in with it.
        (
            34,
            MeansChange::SetPassword {
                hash: "new".to_owned(),
            },
            false,
        ),
    ] {
        begin([at; 32]).await;
        let done = store.change_means(&by, &change, now()).await;
        assert!(matches!(done, Ok(Changed::Done(_))), "{at} {done:?}");
        assert_eq!(is_open([at; 32]).await, !ends, "{at}");
        assert!(is_open([20; 32]).await, "{at}");
    }

    // Nobody changes anything with a session that has ended, or as someone who is disabled.
    let change = MeansChange::RemovePassword;
    let disable = "UPDATE people SET disabled_at = now()";
    fixture.database.run(disable).await;
    let refused = store.change_means(&by, &change, now()).await;
    assert_eq!(refused, Ok(Changed::SessionOver));
    let enable = "UPDATE people SET disabled_at = NULL";
    fixture.database.run(enable).await;
    store.end_session(person, own, now()).await.unwrap();
    let refused = store.change_means(&by, &change, now()).await;
    assert_eq!(refused, Ok(Changed::SessionOver));
}

const WAYS: [(SignedInBy, SignInRefusal); 3] = [
    (SignedInBy::Passkey, SignInRefusal::PasskeyUnknown),
    (SignedInBy::Password, SignInRefusal::PasswordWrong),
    (SignedInBy::EmailCode, SignInRefusal::EmailCodeWrong),
];

/// What was shown with this number signs nobody in as them, whichever way, nor adds anything to a session
/// of theirs that goes on, whose cookie is `[70; 32]`.
async fn is_late(store: &Store, person: PersonId, own: SessionId, version: MeansVersion) {
    for (by, why) in WAYS {
        let shown = || JustShown::new(by, version);
        let start = store.start_session(person, shown(), [71; 32], now()).await;
        assert_eq!(start, Ok(Err(why)));
        let after = store.start_session_after([70; 32], person, shown(), [71; 32], now());
        assert_eq!(after.await, Ok(Err(why)));
        let more = JustShown::new(Proven::SignIn(by), version);
        let step_up = store.step_up(person, own, more, [71; 32], now()).await;
        assert_eq!(step_up, Ok(None));
    }
}

/// Someone can be halfway through signing in with what is taken away in that moment. It is saved between
/// the look at what they show and the session.
#[tokio::test]
async fn what_was_shown_before_something_was_taken_away_signs_nobody_in() {
    let fixture = Fixture::create().await;
    let (store, member) = (&fixture.store, &fixture.a.member);
    let person = member.person;
    let own = store
        .start_session(person, SignedInBy::Passkey, [70; 32], now())
        .await;
    let own = own.unwrap().unwrap();
    let by = decide_fully_signed_in(store, person, own, now()).await;
    let by = by.unwrap().unwrap();
    let before = fixture.shown(person, ()).await.version;
    let mut last = before;
    // By the clocks of the copies the second was before the first, and says nothing of what came first.
    for at in [now(), now() - Duration::minutes(1)] {
        let done = store.change_means(&by, &another_password(), at).await;
        let Ok(Changed::Done(version)) = done else {
            panic!("{done:?}");
        };
        is_late(store, person, own, last).await;
        last = version;
    }
    is_late(store, person, own, before).await;
    // The session that it was done in goes on, and what is shown from now on counts.
    assert!(store.session([70; 32], now()).await.unwrap().is_some());
    for (at, (by, _)) in (72..).zip(WAYS) {
        let by = JustShown::new(by, last);
        let start = store.start_session(person, by, [at; 32], now()).await;
        assert!(start.unwrap().is_ok());
    }
    // It is nothing to anybody else.
    let other = fixture.a.admin.person;
    let start = store.start_session(other, SignedInBy::Password, [80; 32], now());
    assert!(start.await.unwrap().is_ok());
}

/// The change has begun and waits, for a connection or for another change, while somebody shows what it
/// takes away. By the clock they showed it after the change, and it is what was right then.
#[tokio::test]
async fn what_is_shown_while_a_change_waits_signs_nobody_in() {
    let fixture = Fixture::create().await;
    let (store, member) = (&fixture.store, &fixture.a.member);
    let person = member.person;
    let own = store
        .start_session(person, SignedInBy::Passkey, [70; 32], now())
        .await;
    let own = own.unwrap().unwrap();
    let by = decide_fully_signed_in(store, person, own, now()).await;
    let by = by.unwrap().unwrap();
    let id = person.as_uuid();
    let address = format!(
        "INSERT INTO person_emails (id, person_id, address, verified_at)
        VALUES (gen_random_uuid(), '{id}', 'work@example.com', now())"
    );
    fixture.database.run(address).await;
    let mut other = fixture.database.superuser().await;
    let hold = format!("BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('{id}', 0))");
    other.execute(AssertSqlSafe(hold)).await.unwrap();
    let change = another_password();
    let change = store.change_means(&by, &change, now());
    let meanwhile = async {
        fixture.database.until_one_waits().await;
        let kept = store.password_of("work@example.com").await.unwrap();
        assert_eq!(kept.person, Some(person));
        assert_ne!(kept.hash.as_deref(), Some("new"));
        other.execute("COMMIT").await.unwrap();
        kept.version
    };
    let (done, version) = tokio::join!(change, meanwhile);
    assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
    is_late(store, person, own, version).await;
}

/// Whoever only adds something, or is signed in elsewhere too, turns nobody away: not themselves on
/// another device, who is halfway in.
#[tokio::test]
async fn only_what_takes_something_away_ends_what_was_begun() {
    let fixture = Fixture::create().await;
    let (store, database, member) = (&fixture.store, &fixture.database, &fixture.a.member);
    let person = member.person;
    database.run("DELETE FROM second_steps").await;
    database.run("DELETE FROM passwords").await;
    let begun = fixture.shown(person, ()).await.version;
    let is_last = async || fixture.shown(person, ()).await.version == begun;
    for at in [70, 71] {
        let by = JustShown::new(SignedInBy::Passkey, begun);
        let start = store.start_session(person, by, [at; 32], now()).await;
        assert!(start.unwrap().is_ok());
        assert!(is_last().await, "{at}");
    }
    let session = store.session([70; 32], now()).await.unwrap().unwrap().id;
    let by = decide_fully_signed_in(store, person, session, now()).await;
    let by = by.unwrap().unwrap();
    let domain = "login.example.com";
    let added = store.add_passkey(&by, domain, &passkey(1), now()).await;
    assert_eq!(added, Ok(Some(begun)));
    let step = begin_totp(store, &by).await;
    let elsewhere = "elsewhere@example.com".to_owned();
    // A first password, a first second step and an address more: nobody got in with what is new.
    for change in [
        rename(passkeys_of(store, person).await[0]),
        another_password(),
        confirm(step),
        MeansChange::VerifyAddress {
            address: elsewhere,
            to: vec![],
        },
    ] {
        let done = store.change_means(&by, &change, now()).await;
        assert_eq!(done, Ok(Changed::Done(begun)));
    }
    let used = store.use_totp(person, step, 2).await;
    assert_eq!(used, Ok(Some(begun)));
    assert_eq!(
        store.use_recovery_code(person, [1; 32], now()).await,
        Ok(Some(begun))
    );
    let by_passkey = JustShown::new(SignedInBy::Passkey, begun);
    let start = store.start_session(person, by_passkey, [72; 32], now());
    assert!(start.await.unwrap().is_ok());

    // New codes in place of the old ones do: one of the old can be what was shown beside a password.
    let made_at = store.own_means(person).await.unwrap().codes_made_at;
    let done = store.change_means(&by, &new_codes(made_at), now()).await;
    let Ok(Changed::Done(last)) = done else {
        panic!("{done:?}");
    };
    assert_ne!(last, begun);
    is_late(store, person, by.session(), begun).await;
}

/// Whoever reads one mailbox of someone's asks for a link there, and waits until an admin starts a
/// recovery that goes to another.
#[tokio::test]
async fn an_admins_word_is_for_the_links_that_admins_started() {
    let fixture = Fixture::create().await;
    let (store, person) = (&fixture.store, fixture.a.member.person);
    send(&fixture, None, LINK).await;
    let to = send(&fixture, Some(&fixture.a), [6; 32]).await;
    assert_eq!(to.needs, None);
    let found = store.recovering(LINK, BROWSER, now()).await.unwrap();
    assert!(found.unwrap().needs.is_some());
    let recovery = recover_with(person, a_passkey(1));
    assert_eq!(store.recover(&recovery, now()).await, Ok(None));
    // Nor is one that is asked for after it.
    assert!(send(&fixture, None, [5; 32]).await.needs.is_some());
    let theirs = RecoverWith {
        link: [6; 32],
        ..recover_with(person, a_passkey(1))
    };
    let done = store.recover(&theirs, now()).await;
    assert!(matches!(done, Ok(Some(_))), "{done:?}");
}

#[tokio::test]
async fn a_password_is_found_by_an_address_that_was_verified() {
    let fixture = Fixture::create().await;
    let store = &fixture.store;
    let found = store.password_of("Shared@Example.com").await.unwrap();
    assert_eq!(found.person, Some(fixture.shared));
    assert_eq!(found.hash.as_deref(), Some("not a hash"));
    let nobody = KeptPassword {
        person: None,
        hash: None,
        version: MeansVersion::default(),
    };
    assert!(store.password_of("nobody@example.com").await.unwrap() == nobody);

    let since = store.has(fixture.shared).await.unwrap().password_since;
    let again = |was| store.hash_password_again(fixture.shared, was, "a better hash");
    again("another").await.unwrap();
    let kept = async || store.password_of(SHARED).await.unwrap().hash.unwrap();
    assert_eq!(kept().await, "not a hash");
    again("not a hash").await.unwrap();
    assert_eq!(kept().await, "a better hash");
    // It is no new password, and does not count as one.
    assert_eq!(
        store.has(fixture.shared).await.unwrap().password_since,
        since
    );

    let unverify = "UPDATE person_emails SET verified_at = NULL";
    fixture.database.run(unverify).await;
    assert!(store.password_of(SHARED).await.unwrap() == nobody);
    assert_eq!(store.person_at(SHARED).await, Ok(None));
}

#[tokio::test]
async fn an_address_is_verified_for_one_person() {
    let fixture = Fixture::create().await;
    let (store, database, member) = (&fixture.store, &fixture.database, &fixture.a.member);
    let by = full(store, member).await;
    let verify = |address: &str| MeansChange::VerifyAddress {
        address: address.to_owned(),
        to: vec![],
    };
    let person = member.person;
    let add = format!(
        "INSERT INTO person_emails (id, person_id, address) VALUES
            (gen_random_uuid(), '{0}', '{SHARED}');
        INSERT INTO person_emails (id, person_id, address, given) VALUES
            (gen_random_uuid(), '{0}', 'new@example.com', false)",
        person.as_uuid()
    );
    database.run(add).await;
    let verified = async |address| store.change_means(&by, &verify(address), now()).await;
    assert_eq!(verified(SHARED).await, Ok(Changed::Taken));
    // One that nobody had written down is theirs all the same, and to show an address is to give it.
    for address in ["elsewhere@example.com", "New@example.com"] {
        let done = verified(address).await;
        assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
        let theirs = fixture.person_at(address).await;
        assert_eq!(theirs, Ok(Some(person)));
    }
    let given = "SELECT bool_and(given)::text FROM person_emails";
    assert_eq!(database.value(given).await, "true");
    assert_eq!(fixture.person_at("new@example.com").await, Ok(Some(person)));
    assert_eq!(fixture.person_at(SHARED).await, Ok(Some(fixture.shared)));
}

/// Refusal R43. Two organizations show an address of the same person that they have shown to be theirs.
#[tokio::test]
async fn an_organization_is_told_of_an_address_only_what_the_person_says_to_it() {
    use hallkeep_core::Connections;

    const WORK: &str = "work@example.com";
    let fixture = Fixture::create().await;
    let (store, database) = (&fixture.store, &fixture.database);
    let (a, b) = (&fixture.a, &fixture.b);
    let person = a.shared.person;
    let by = full(store, &a.shared).await;
    let write = async |address: &str| {
        let write = format!(
            "UPDATE memberships SET address = '{address}' WHERE person_id = '{}'",
            person.as_uuid()
        );
        database.run(write).await;
    };
    let told = async || {
        let mut all = Vec::new();
        for side in [a, b] {
            let (session, through) = (a.shared.session, Some(side.organization));
            let profile = store.profile(person, session, a.organization, a.app, through);
            let address = profile.await.unwrap().address.is_some();
            let me = acting(store, side, &side.shared).await;
            let whoami = Management::whoami(store, &me).await.unwrap();
            assert_eq!(whoami.address_is_verified, Some(address));
            all.push(address);
        }
        all
    };
    let own = async || {
        let own = store.own_means(person).await.unwrap().addresses;
        let one = own.into_iter().find(|one| one.address == WORK);
        let one = one.map(|one| (one.is_verified, one.shown_by));
        one.map(|(shown, by)| (shown, by.iter().map(|one| one.is_said).collect::<Vec<_>>()))
    };
    let say = async |address: &str, to: &Side| {
        let (address, to) = (address.to_owned(), to.organization);
        let say = MeansChange::SayAddress { address, to };
        store.change_means(&by, &say, now()).await.unwrap()
    };
    let verify = async |to: &[&Side]| {
        let to = to.iter().map(|side| side.organization).collect();
        let address = WORK.to_owned();
        let verify = MeansChange::VerifyAddress { address, to };
        let done = store.change_means(&by, &verify, now()).await;
        assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
    };
    assert_eq!(told().await, [true, true]);
    write(WORK).await;
    // To say so of one that nothing has shown to be theirs says nothing.
    assert_eq!(say(WORK, a).await, Changed::Gone);
    assert_eq!(own().await, Some((false, vec![false, false])));
    // With the code they say it to the one that they were asked for.
    verify(&[a]).await;
    assert_eq!(told().await, [true, false]);
    assert_eq!(own().await, Some((true, vec![true, false])));
    // It goes with the next address, and does not come back with this one.
    for address in ["other@example.com", WORK] {
        write(address).await;
        assert_eq!(told().await, [false, false], "{address}");
    }
    // Apps where they have an account are told addresses that are said, so they are looked at now.
    let looks = |at: &Side| {
        let of = at.organization;
        format!(
            "SELECT count(*) FROM jobs WHERE kind = 'find_accounts' AND organization_id = '{of}'"
        )
    };
    let before = database.value(looks(b)).await;
    assert!(matches!(say(WORK, b).await, Changed::Done(_)));
    assert_ne!(database.value(looks(b)).await, before);
    assert_eq!(told().await, [false, true]);
    // The page showed another than there is by now, or they have left.
    assert_eq!(say(SHARED, a).await, Changed::Gone);
    let ended = |at: &str| {
        let member = a.shared.membership;
        format!("UPDATE memberships SET ended_at = {at} WHERE id = '{member}'")
    };
    database.run(ended("now()")).await;
    assert_eq!(say(WORK, a).await, Changed::Gone);
    let back = format!("SET session_replication_role = replica; {}", ended("NULL"));
    database.run(back).await;
    // To no organization that the page did not name. In other letters it is the same address.
    verify(&[]).await;
    assert_eq!(told().await, [false, true]);
    verify(&[a, b]).await;
    write("Work@Example.com").await;
    let said = "SELECT bool_and(address_said)::text FROM memberships WHERE address_key =";
    let said = format!("{said} '{WORK}'");
    assert_eq!(database.value(said).await, "true");
}

/// An admin writes their own address while they say in another tab that it is theirs. Both take the person first
/// and then the membership, so that neither waits for the other without end.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_changes_their_own_address_and_says_that_it_is_theirs_is_not_held_up() {
    let fixture = Fixture::create().await;
    let (a, me) = (&fixture.a, &fixture.a.admin);
    let url = fixture.database.url();
    let mut copies = Vec::new();
    for _ in 0..2 {
        copies.push(patient(&crate::testing::open(&url).await));
    }
    // The fixture shows it for somebody else.
    let shown = format!(
        "UPDATE person_emails SET verified_at = NULL WHERE address = '{SHARED}';
        INSERT INTO person_emails (id, person_id, address, verified_at)
        VALUES (gen_random_uuid(), '{}', '{SHARED}', now())",
        me.person.as_uuid()
    );
    fixture.database.run(shown).await;
    let by = acting(&copies[0], a, me).await;
    let own = full(&copies[1], me).await;
    let writes = async {
        for at in 0..120 {
            let address = if at % 2 == 0 {
                SHARED
            } else {
                "nobody@example.com"
            };
            let change = hallkeep_core::MemberChange {
                address: Some(address.to_owned()),
                ..Default::default()
            };
            let written = copies[0].change_person(&by, me.membership, None, &change);
            written.await.unwrap();
        }
    };
    let says = async {
        for _ in 0..240 {
            let say = MeansChange::SayAddress {
                address: SHARED.to_owned(),
                to: a.organization,
            };
            let said = copies[1].change_means(&own, &say, now()).await;
            assert!(
                matches!(said, Ok(Changed::Done(_) | Changed::Gone)),
                "{said:?}"
            );
        }
    };
    tokio::join!(writes, says);
    // Its counts are sure to be there only once they are closed.
    for copy in &copies {
        copy.pool.close().await;
        copy.changing.pool.close().await;
    }
    let deadlocks = "SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()";
    assert_eq!(fixture.database.value(deadlocks).await, "0");
}

/// The letter goes where it would have gone anyway: whoever wrote the address could read the mailbox, and so
/// whether it is shown to be theirs.
#[tokio::test]
async fn a_recovery_goes_to_no_address_that_only_an_admin_says_is_theirs() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let member = a.member.membership;
    let more = format!(
        "INSERT INTO person_emails (id, person_id, address, verified_at)
        VALUES (gen_random_uuid(), '{}', 'elsewhere@example.com', now() + interval '1 day')",
        a.member.person.as_uuid()
    );
    fixture.database.run(more).await;
    let goes_to = async || {
        let started = Some(started(a, member));
        let to = store.to_recover(None, started, JobId::new(), now()).await;
        to.unwrap().unwrap().address
    };
    for address in ["elsewhere@example.com", "nobody@example.com"] {
        let write = format!("UPDATE memberships SET address = '{address}' WHERE id = '{member}'");
        fixture.database.run(write).await;
        assert_eq!(goes_to().await, "member-a@example.com", "{address}");
    }
    fixture.joined_with(member, "elsewhere@example.com").await;
    assert_eq!(goes_to().await, "elsewhere@example.com");
}

fn recover_with(person: PersonId, means: NewMeans) -> RecoverWith {
    RecoverWith {
        link: LINK,
        browser: BROWSER,
        person,
        means,
        keeps_old: Some(true),
        letter: None,
    }
}

fn a_passkey(id: u8) -> NewMeans {
    NewMeans::Passkey(passkey(id))
}

/// Sends the link to the member of organization A.
async fn send(fixture: &Fixture, by: Option<&Side>, link: [u8; 32]) -> ToRecover {
    let store = &fixture.store;
    let started = by.map(|side| started(side, side.member.membership));
    let address = by.is_none().then_some("member-a@example.com");
    let to = store
        .to_recover(address, started, JobId::new(), now())
        .await;
    let to = to.unwrap().unwrap();
    let started_in = by.map(|side| side.organization);
    keep_link(store, link, &to, started_in).await;
    to
}

/// Whatever takes an address away from somebody ends what came of it.
#[tokio::test]
async fn an_address_that_is_taken_back_opens_nothing_any_more() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let shared = fixture.shared;
    let to = store
        .to_recover(Some(SHARED), None, JobId::new(), now())
        .await;
    keep_link(store, LINK, &to.unwrap().unwrap(), None).await;
    let works = async || {
        let found = store.recovering(LINK, BROWSER, now()).await.unwrap();
        found.is_some()
    };
    assert!(works().await);
    let to_sign_in = code(CodeFor::SignIn, None);
    let to_show = code(CodeFor::Verify, Some(shared));
    let somebody_elses = code(CodeFor::Verify, Some(a.member.person));
    for code in [&to_sign_in, &to_show, &somebody_elses] {
        keep(store, code, now()).await;
    }
    assert!(
        store
            .take_back_address("Shared@Example.com", now())
            .await
            .unwrap()
            .is_some()
    );
    assert!(!works().await);
    for (code, still_works) in [
        (&to_sign_in, false),
        (&to_show, false),
        (&somebody_elses, true),
    ] {
        let tried = store.try_code(code.id, BROWSER, code.purpose, now()).await;
        assert_eq!(tried.unwrap().is_some(), still_works, "{:?}", code.purpose);
        let sent = store.code_to_send(code.id, now()).await.unwrap();
        let sent = sent.filter(|code| code.has_somebody);
        assert_eq!(sent.is_some(), still_works, "{:?}", code.purpose);
    }
    // Whoever is in may have got in by it.
    let session = a.shared.session;
    let still = decide_fully_signed_in(store, shared, session, now()).await;
    assert!(still.unwrap().is_err());
    let other = full(store, &a.member).await;
    assert_eq!(other.person(), a.member.person);
}

/// The addresses of which somebody can show that they are theirs.
#[tokio::test]
async fn what_an_organization_shows_of_someone_can_be_shown_to_be_theirs() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let own = async || {
        let means = store.own_means(fixture.shared).await.unwrap();
        let addresses = means.addresses.into_iter();
        let all = addresses.map(|one| {
            let shown_by = one
                .shown_by
                .iter()
                .map(|one| &*one.title)
                .collect::<Vec<_>>()
                .join(" and ");
            (one.address, one.is_verified, one.is_given, shown_by)
        });
        (all.collect::<Vec<_>>(), means.has.to_show)
    };
    let one = |address: &str, is_verified, is_given, shown_by: &str| {
        (
            address.to_owned(),
            is_verified,
            is_given,
            shown_by.to_owned(),
        )
    };
    let show = async |address: &str| {
        let id = a.shared.membership.as_uuid();
        let show = format!("UPDATE memberships SET address = '{address}' WHERE id = '{id}'");
        database.run(show).await;
    };
    let titles = "SELECT string_agg(title, ' and ' ORDER BY title) FROM organizations
        WHERE name IN ('org-a', 'org-b')";
    let both = database.value(titles).await;
    show("SHARED@example.com").await;
    let known = one(SHARED, true, true, &both);
    assert_eq!(own().await, (vec![known], false));
    show("work@example.com").await;
    let (title_a, title_b) = both.split_once(" and ").unwrap();
    let mut two = vec![
        one(SHARED, true, true, title_b),
        one("work@example.com", false, false, title_a),
    ];
    assert_eq!(own().await, (two.clone(), true));
    // Nothing can show it where no mail is sent, nor once they have left.
    let unsent = store.clone().with_mail(false);
    assert!(!unsent.own_means(fixture.shared).await.unwrap().has.to_show);
    let by = acting(store, a, &a.admin).await;
    let ended = store.end_membership(&by, a.shared.membership, now()).await;
    ended.unwrap();
    two.pop();
    assert_eq!(own().await, (two, false));
}

/// A letter that may have gone is sent again, with another link: nobody can read the first one again.
#[tokio::test]
async fn whoever_asked_once_has_one_link_that_works() {
    let fixture = Fixture::create().await;
    let store = &fixture.store;
    let (asked, others) = (JobId::new(), JobId::new());
    let to = async |job| {
        let found = store.to_recover(Some("member-a@example.com"), None, job, now());
        found.await.unwrap()
    };
    let works = async |link| {
        let found = store.recovering(link, BROWSER, now()).await.unwrap();
        found.is_some()
    };
    let whom = to(asked).await.unwrap();
    let add = async |link, job| {
        let kept = store.add_link_to_send(link, &whom, None, job, now()).await;
        assert_eq!(kept, Ok(true));
    };
    let sent = async |link| {
        let noted = store.letters_done(&[], &[link], now()).await;
        assert_eq!(noted, Ok(()));
    };
    add([1; 32], asked).await;
    sent([1; 32]).await;
    add([2; 32], others).await;
    // Until the next letter is there, the one they have is good.
    add([3; 32], asked).await;
    assert!(works([1; 32]).await && works([3; 32]).await);
    sent([3; 32]).await;
    assert!(!works([1; 32]).await);
    assert!(works([2; 32]).await && works([3; 32]).await);

    // One is sent again also when as many wait as there can be, since it takes the place of its own.
    for at in 10..14 {
        send(&fixture, None, [at; 32]).await;
    }
    assert!(to(others).await.is_none());
    assert!(to(asked).await.is_some());
}

async fn keep_link(store: &Store, link: [u8; 32], to: &ToRecover, by: Option<OrganizationId>) {
    store
        .add_link_to_send(link, to, by, JobId::new(), now())
        .await
        .unwrap();
    store.letters_done(&[], &[link], now()).await.unwrap();
}

/// Their mailbox can be somebody else's by now, and nobody can say that it is them.
#[tokio::test]
async fn a_link_opens_nobody_while_they_belong_nowhere() {
    let fixture = Fixture::create().await;
    let (store, database, member) = (&fixture.store, &fixture.database, &fixture.a.member);
    let belongs = async |ended_at: &str| {
        let id = member.membership.as_uuid();
        let change = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = {ended_at} WHERE id = '{id}'"
        );
        database.run(change).await;
    };
    let to = store.to_recover(Some("member-a@example.com"), None, JobId::new(), now());
    keep_link(store, LINK, &to.await.unwrap().unwrap(), None).await;
    let opens_them = async || {
        let has = store.own_means(member.person).await.unwrap().has;
        (has.passkeys, has.password_since)
    };
    let before = opens_them().await;
    for (ended_at, needs) in [
        ("now()", RecoveryNeeds::AnInvitation),
        ("NULL", RecoveryNeeds::AnAdmin),
        ("now()", RecoveryNeeds::AnInvitation),
    ] {
        belongs(ended_at).await;
        let found = store.recovering(LINK, BROWSER, now()).await.unwrap();
        assert_eq!(found.unwrap().needs, Some(needs));
        let with = recover_with(member.person, a_passkey(9));
        assert_eq!(store.recover(&with, now()).await, Ok(None));
    }
    assert_eq!(opens_them().await, before);
}

/// The link alone is one step, and their organization asks for two.
#[tokio::test]
async fn a_link_by_mail_alone_does_not_recover_who_is_asked_for_two() {
    let fixture = Fixture::create().await;
    let (store, member) = (&fixture.store, &fixture.a.member);
    let person = member.person;
    let to = send(&fixture, None, LINK).await;
    assert_eq!(
        (to.person, to.address.as_str()),
        (person, "member-a@example.com")
    );
    assert_eq!(to.needs, Some(RecoveryNeeds::AnAdmin));
    let found = store
        .recovering(LINK, BROWSER, now())
        .await
        .unwrap()
        .unwrap();
    assert_eq!((found.person, found.needs), (person, to.needs));
    let recovery = recover_with(person, a_passkey(1));
    assert_eq!(store.recover(&recovery, now()).await, Ok(None));

    // An admin says that it is them.
    let to = send(&fixture, Some(&fixture.a), [6; 32]).await;
    assert_eq!((to.person, to.needs), (person, None));
    // Now either link does, in any browser, and once.
    let done = won(50, |at| {
        let store = store.clone();
        let link = if at % 2 == 0 { LINK } else { [6; 32] };
        let recovery = RecoverWith {
            link,
            means: a_passkey(at + 1),
            ..recover_with(person, a_passkey(1))
        };
        async move {
            let done = store.recover(&recovery, now()).await;
            done.map(|done| done.is_some())
        }
    });
    assert_eq!(done.await, 1);
    for link in [LINK, [6; 32]] {
        assert_eq!(store.recovering(link, BROWSER, now()).await, Ok(None));
    }
    let means = store.own_means(person).await.unwrap();
    assert!(means.recovered_at.is_some() && means.passkeys.len() == 2);
}

#[tokio::test]
async fn a_second_step_on_the_page_of_a_link_counts_in_that_browser() {
    let fixture = Fixture::create().await;
    let (store, member) = (&fixture.store, &fixture.a.member);
    let (person, by) = (member.person, full(store, member).await);
    let confirm = confirm(begin_totp(store, &by).await);
    let done = store.change_means(&by, &confirm, now()).await;
    assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
    let to = send(&fixture, None, LINK).await;
    assert_eq!(to.needs, Some(RecoveryNeeds::SecondStep));
    let shown = |browser, person| {
        let step = SecondStep::Totp;
        store.shown_in_recovery(LINK, browser, person, step, now())
    };
    assert_eq!(shown(BROWSER, fixture.shared).await, Ok(false));
    assert_eq!(shown(BROWSER, person).await, Ok(true));
    let elsewhere = RecoverWith {
        browser: OTHER_BROWSER,
        ..recover_with(person, a_passkey(1))
    };
    assert_eq!(store.recover(&elsewhere, now()).await, Ok(None));
    let own = RecoverWith {
        keeps_old: Some(false),
        ..recover_with(person, a_passkey(1))
    };
    let done = store.recover(&own, now()).await;
    assert!(matches!(done, Ok(Some(_))), "{done:?}");
    // The app was seen to be theirs, so it stays. Nothing else does.
    let has = store.has(person).await.unwrap();
    assert!(has.second_step && has.recovery_codes == 0);
    assert_eq!((has.passkeys, has.password_since), (1, None));
    let why = "SELECT string_agg(details ->> 'why', ' ') FROM audit_log
        WHERE kind = 'recovery_codes_removed'";
    assert_eq!(fixture.database.value(why).await, "recovered");
}

#[tokio::test]
async fn what_they_had_goes_when_they_say_so() {
    let password = || NewMeans::Password("new".to_owned());
    let (none, a_password) = (&[][..], &["passwords"][..]);
    let (a_step, either) = (&["second_steps"][..], &["passwords", "second_steps"][..]);
    for (without, keeps_old, means, passkeys, has_password, has_step, stay_in) in [
        (none, true, a_passkey(1), 2, true, true, true),
        (none, false, a_passkey(1), 1, false, false, false),
        // They would be asked for the second step that they could not show. Whoever got in with that, or
        // with the password that this one takes the place of, is out.
        (none, true, password(), 1, true, false, false),
        (a_password, true, password(), 1, true, false, false),
        (a_step, true, password(), 1, true, false, false),
        (either, true, password(), 1, true, false, true),
        (none, false, password(), 0, true, false, false),
    ] {
        let fixture = Fixture::create().await;
        let (store, member) = (&fixture.store, &fixture.a.member);
        let person = member.person;
        let confirm = "UPDATE second_steps SET confirmed_at = now()";
        fixture.database.run(confirm).await;
        let begun = format!(
            "INSERT INTO second_steps (id, person_id, kind, sealed) SELECT gen_random_uuid(), '{}',
                'totp', 'seen'",
            person.as_uuid()
        );
        fixture.database.run(begun).await;
        for table in without {
            let lacks = format!(
                "DELETE FROM {table} WHERE person_id = '{}'",
                person.as_uuid()
            );
            fixture.database.run(lacks).await;
        }
        send(&fixture, Some(&fixture.a), LINK).await;
        let recovery = RecoverWith {
            keeps_old: Some(keeps_old),
            ..recover_with(person, means)
        };
        let done = store.recover(&recovery, now()).await;
        assert!(matches!(done, Ok(Some(_))), "{done:?}");
        let has = store.has(person).await.unwrap();
        assert_eq!(has.passkeys, passkeys, "{keeps_old}");
        assert_eq!(has.password_since.is_some(), has_password);
        assert_eq!(has.second_step, has_step);
        let open = format!(
            "SELECT count(*) FROM sessions WHERE person_id = '{}' AND revoked_at IS NULL",
            person.as_uuid()
        );
        let open = fixture.database.value(open).await;
        assert_eq!(open, if stay_in { "1" } else { "0" });
        // Whoever began to set up a second step has seen its key.
        let begun = format!(
            "SELECT count(*) FROM second_steps WHERE person_id = '{}' AND confirmed_at IS NULL
                AND kind = 'totp'",
            person.as_uuid()
        );
        assert_eq!(fixture.database.value(begun).await, "0");
        // And nobody else lost anything.
        assert_eq!(store.has(fixture.shared).await.unwrap().passkeys, 1);
    }
}

#[tokio::test]
async fn a_link_works_only_while_all_it_rests_on_stands() {
    let fixture = Fixture::create().await;
    let (store, database, person) = (&fixture.store, &fixture.database, fixture.a.member.person);
    send(&fixture, Some(&fixture.a), LINK).await;
    let recovery = recover_with(person, a_passkey(1));
    let late = now() + LINK_LASTS;
    assert_eq!(store.recovering(LINK, BROWSER, late).await, Ok(None));
    assert_eq!(store.recover(&recovery, late).await, Ok(None));
    assert_eq!(store.recovering([5; 32], BROWSER, now()).await, Ok(None));
    let someone_else = recover_with(fixture.shared, a_passkey(1));
    assert_eq!(store.recover(&someone_else, now()).await, Ok(None));
    for (change, back) in [
        (
            "UPDATE people SET disabled_at = now()",
            "UPDATE people SET disabled_at = NULL",
        ),
        (
            "UPDATE person_emails SET verified_at = NULL",
            "UPDATE person_emails SET verified_at = now()",
        ),
        (
            "UPDATE person_emails SET address = 'x' || address",
            "UPDATE person_emails SET address = substr(address, 2)",
        ),
    ] {
        database.run(change).await;
        assert_eq!(
            store.recovering(LINK, BROWSER, now()).await,
            Ok(None),
            "{change}"
        );
        assert_eq!(store.recover(&recovery, now()).await, Ok(None), "{change}");
        database.run(back).await;
        let works = store.recovering(LINK, BROWSER, now()).await.unwrap();
        assert!(works.is_some(), "{back}");
    }
}

/// Whom a move brought and who was never here has days for the first letter, when an admin sends it. Nobody
/// else has, and nobody who has anything to say inside Hallkeep, also when they got that since.
#[tokio::test]
async fn only_the_first_letter_to_somebody_who_was_brought_is_good_for_days() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let (person, member) = (a.member.person, a.member.membership);
    let by = acting(store, a, &a.admin).await;
    let is = async |change: &str| {
        let change = format!(
            "SET session_replication_role = replica;
            UPDATE known_elsewhere SET {change} WHERE membership_id = '{member}'"
        );
        database.run(change).await;
    };
    let role = |name: &str| {
        format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, '{member}', id FROM roles
            WHERE organization_id = '{}' AND key = '{name}' AND app_id IS NULL",
            a.organization
        )
    };
    let no_role = format!(
        "DELETE FROM membership_roles WHERE membership_id = '{member}'
            AND role_id NOT IN (SELECT id FROM roles WHERE key = 'member')"
    );
    let lasts = async |address: Option<&str>| {
        let started = address.is_none().then(|| started(a, member));
        let to = store.to_recover(address, started, JobId::new(), now());
        to.await.unwrap().unwrap().lasts
    };
    database.run(no_role.clone()).await;
    // They were a member before, and are only known to be somebody there.
    assert_eq!(lasts(None).await, LINK_LASTS);
    is("was_made = true").await;
    assert_eq!(lasts(None).await, FIRST_LINK_LASTS);
    // Anybody can ask for this one.
    assert_eq!(lasts(Some("member-a@example.com")).await, LINK_LASTS);
    for inside in ["auditor", "admin", "owner"] {
        database.run(role(inside)).await;
        assert_eq!(lasts(None).await, LINK_LASTS, "{inside}");
        database.run(no_role.clone()).await;
    }

    // The organization is told the same.
    let work = Work::SendRecovery {
        started: Some(started(a, member)),
    };
    let begun = store.start_recovery(&by, member, &job(work), now()).await;
    begun.unwrap();
    let known = async |later| {
        let known = store.person_known(&by, member, now() + later).await;
        known.unwrap().recovery
    };
    let under_way = known(Duration::days(6)).await.unwrap();
    assert_eq!(under_way.until - under_way.started_at, FIRST_LINK_LASTS);
    assert_eq!(known(Duration::days(8)).await, None);

    send(&fixture, Some(a), LINK).await;
    let works = async |later| {
        let found = store.recovering(LINK, BROWSER, now() + later).await;
        found.unwrap().is_some()
    };
    let soon = Duration::days(6);
    assert!(works(soon).await);
    assert!(!works(Duration::days(8)).await);
    // Whoever is made an admin meanwhile has the hour that every admin has.
    database.run(role("admin")).await;
    assert!(works(Duration::MINUTE).await);
    assert!(!works(soon).await);
    let recovery = recover_with(person, a_passkey(1));
    assert_eq!(store.recover(&recovery, now() + soon).await, Ok(None));
    database.run(no_role).await;
    assert!(works(soon).await);

    // They came in another way. A letter that still lies somewhere is worth an hour from then on.
    let by = SignedInBy::Password;
    let session = store.start_session(person, by, [44; 32], now()).await;
    assert!(session.unwrap().is_ok());
    assert!(!works(soon).await && works(Duration::MINUTE).await);
    assert_eq!(lasts(None).await, LINK_LASTS);
    assert_eq!(known(Duration::days(6)).await, None);
}

/// A password that was brought ends when upkeep comes by after its day, unless it was used before. Then it is as
/// any other.
#[tokio::test]
async fn a_password_that_was_brought_and_never_used_ends() {
    let fixture = Fixture::create().await;
    let (store, database) = (&fixture.store, &fixture.database);
    let until = async |when: &str| {
        let until = format!(
            "UPDATE passwords SET hash = 'brought', unused_until = now() + interval '{when}'
            WHERE person_id = '{}'",
            fixture.shared.as_uuid()
        );
        database.run(until).await;
    };
    let hash = async || store.password_of(SHARED).await.unwrap().hash;
    let all = async || database.value("SELECT count(*) FROM passwords").await;
    let before = all().await.parse::<u32>().unwrap();
    until("1 minute").await;
    assert_eq!(hash().await.as_deref(), Some("brought"));
    let again = store.hash_password_again(fixture.shared, "brought", "ours");
    again.await.unwrap();
    let waits = "SELECT count(*) FROM passwords WHERE unused_until IS NOT NULL";
    assert_eq!(database.value(waits).await, "0");
    store.remove_expired().await.unwrap();
    assert_eq!(hash().await.as_deref(), Some("ours"));

    // An older copy beside this one knows nothing of the day. What it changes is in use as well.
    for by_an_older_copy in [
        "UPDATE passwords SET hash = 'ours' WHERE hash = 'brought'",
        "INSERT INTO passwords (person_id, hash, changed_at)
            SELECT person_id, 'chosen', now() FROM passwords WHERE hash = 'brought'
            ON CONFLICT (person_id) DO UPDATE SET hash = excluded.hash, changed_at = excluded.changed_at",
    ] {
        until("-1 second").await;
        database.run(by_an_older_copy).await;
        assert_eq!(database.value(waits).await, "0");
        store.remove_expired().await.unwrap();
        assert_eq!(all().await, before.to_string());
    }

    until("-1 second").await;
    store.remove_expired().await.unwrap();
    assert_eq!(hash().await, None);
    assert_eq!(all().await, (before - 1).to_string());

    // One of their own that they set meanwhile has no such end.
    let me = fixture.a.member.person;
    let set = "UPDATE passwords SET unused_until = now() + interval '1 day'";
    database.run(set).await;
    let set = store.as_person(me, |mut tx| async move {
        tx.set_password("ours", now()).await?;
        Ok((tx, ()))
    });
    set.await.unwrap();
    let own = format!("{waits} AND person_id = '{}'", me.as_uuid());
    assert_eq!(database.value(own).await, "0");
}

/// An admin of one organization does not get anyone into another.
#[tokio::test]
async fn an_admin_vouches_for_their_own_organization_alone() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let start = async |side: &Side, link| {
        let started = started(side, side.shared.membership);
        let to = store
            .to_recover(None, Some(started), JobId::new(), now())
            .await;
        let to = to.unwrap().unwrap();
        keep_link(store, link, &to, Some(side.organization)).await;
        to
    };
    let to = start(a, LINK).await;
    assert_eq!((to.person, to.address.as_str()), (fixture.shared, SHARED));
    assert_eq!(to.needs, Some(RecoveryNeeds::AnAdmin));
    let recovery = recover_with(fixture.shared, a_passkey(1));
    assert_eq!(store.recover(&recovery, now()).await, Ok(None));
    assert_eq!(start(b, [6; 32]).await.needs, None);
    let done = store.recover(&recovery, now()).await;
    assert!(matches!(done, Ok(Some(_))), "{done:?}");
}

#[tokio::test]
async fn nobody_gets_a_link_whom_there_is_none_for() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let to = async |address, started| {
        store
            .to_recover(address, started, JobId::new(), now())
            .await
            .unwrap()
    };
    assert_eq!(to(Some("nobody@example.com"), None).await, None);
    assert_eq!(to(None, None).await, None);
    let elsewhere = started(a, fixture.b.member.membership);
    assert_eq!(to(None, Some(elsewhere)).await, None);
    assert_eq!(to(None, Some(started(a, a.ended.membership))).await, None);
    // So many letters, and no more until one is over. Those that no mail server took are none.
    for at in 1..6 {
        let to = to(Some("member-a@example.com"), None).await.unwrap();
        let link = [at + 20; 32];
        let kept = store
            .add_link_to_send(link, &to, None, JobId::new(), now())
            .await;
        assert_eq!(kept, Ok(true));
        // Whoever has the letter before the mail server has said so gets in with it.
        let works = store.recovering(link, BROWSER, now()).await.unwrap();
        assert!(works.is_some());
        send(&fixture, None, [at; 32]).await;
    }
    assert_eq!(to(Some("member-a@example.com"), None).await, None);
    assert!(to(Some(SHARED), None).await.is_some());
    // What strangers have used up is not what an admin has.
    let vouched = started(a, a.member.membership);
    assert!(to(None, Some(vouched)).await.is_some());
    for at in 10..15 {
        send(&fixture, Some(a), [at; 32]).await;
    }
    assert_eq!(to(None, Some(vouched)).await, None);

    // What the organization calls their address is not theirs until they have shown it.
    let elsewhere = "UPDATE memberships SET address = 'typed@example.com'";
    fixture.database.run(elsewhere).await;
    let found = to(None, Some(started(a, a.admin.membership))).await;
    assert_eq!(found.unwrap().address, "admin-a@example.com");
    let unverify = "UPDATE person_emails SET verified_at = NULL";
    fixture.database.run(unverify).await;
    assert_eq!(to(None, Some(started(a, a.admin.membership))).await, None);
}

#[tokio::test]
async fn an_admin_starts_a_recovery_and_only_for_their_own() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let own = |role: &str| {
        format!(
            "UPDATE membership_roles SET role_id = (SELECT id FROM roles
                WHERE organization_id = '{0}' AND key = '{role}')
            WHERE organization_id = '{0}' AND membership_id = '{1}'",
            a.organization, a.admin.membership
        )
    };
    let start = async |member| {
        let by = acting(store, a, &a.admin).await;
        let started = started(a, member);
        let job = job(Work::SendRecovery {
            started: Some(started),
        });
        store.start_recovery(&by, member, &job, now()).await
    };
    fixture.database.run(own("helper")).await;
    assert_eq!(start(a.member.membership).await, Ok(()));
    for gone in [fixture.b.member.membership, a.ended.membership] {
        assert_eq!(start(gone).await, Err(missing(Thing::Person)));
    }
    // Someone else says who a person is, and not they themselves.
    let own_one = Err(NotAllowed::OwnRecovery.into());
    assert_eq!(start(a.admin.membership).await, own_one);
    let make_owner = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id)
        SELECT organization_id, '{}', id FROM roles
        WHERE organization_id = '{}' AND key = 'owner'",
        a.shared.membership, a.organization
    );
    fixture.database.run(make_owner).await;
    let above = Err(NotAllowed::AboveOwnRole.into());
    assert_eq!(start(a.shared.membership).await, above);
    for role in ["auditor", "member"] {
        fixture.database.run(own(role)).await;
        let refused = Err(NotAllowed::Permission.into());
        assert_eq!(start(a.member.membership).await, refused, "{role}");
    }
    // It is not the organization's, whose mail server could read the link.
    let queued = "SELECT string_agg(concat_ws(' ', organization_id, person_id, kind), ', ')
        FROM jobs WHERE kind = 'send_recovery'";
    assert_eq!(fixture.database.value(queued).await, "send_recovery");
    let log = "SELECT count(*) || ' ' || min(details -> 'member' ->> 'name') FROM audit_log
        WHERE kind = 'recovery_started'";
    assert_eq!(fixture.database.value(log).await, "1 member");
}

/// Whether the letter waits or is there already. What the person asked for themselves and what another
/// organization started is not this one's to stop, and the answer does not tell of either.
#[tokio::test]
async fn what_an_organization_started_is_stopped_by_it_and_nothing_else_is() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let member = a.shared.membership;
    let by = acting(store, a, &a.admin).await;
    let recovery = |side: &Side| {
        job(Work::SendRecovery {
            started: Some(started(side, side.shared.membership)),
        })
    };
    let (ours, theirs) = (recovery(a), recovery(b));
    store
        .start_recovery(&by, member, &ours, now())
        .await
        .unwrap();
    let by_b = acting(store, b, &b.admin).await;
    let other = b.shared.membership;
    store
        .start_recovery(&by_b, other, &theirs, now())
        .await
        .unwrap();
    let keep = async |link: u8, side: Option<&Side>, job: &NewJob| {
        let from = side.map(|side| started(side, side.shared.membership));
        let address = side.is_none().then_some(SHARED);
        let to = store.to_recover(address, from, job.id, now()).await;
        let from = side.map(|side| side.organization);
        let to = to.unwrap().unwrap();
        store
            .add_link_to_send([link; 32], &to, from, job.id, now())
            .await
    };
    let own = job(Work::SendRecovery { started: None });
    for (link, side, job) in [(1, Some(a), &ours), (2, Some(b), &theirs), (3, None, &own)] {
        assert_eq!(keep(link, side, job).await, Ok(true));
    }
    let works = async |link: u8| {
        let found = store.recovering([link; 32], BROWSER, now()).await;
        found.unwrap().is_some()
    };
    let under_way = async || {
        let known = store.person_known(&by, member, now()).await.unwrap();
        known
            .recovery
            .map(|recovery| (recovery.by, recovery.until - recovery.started_at))
    };
    let noted = async || {
        let noted = "SELECT count(*) FROM audit_log WHERE kind = 'recovery_stopped'";
        fixture.database.value(noted).await
    };
    let admin = by.actor();
    let (by_whom, lasts) = under_way().await.unwrap();
    assert!(matches!((by_whom, admin), (Maker::Person(who), Actor::Person(id)) if who.id == id));
    assert_eq!(lasts, LINK_LASTS);
    for _ in 0..2 {
        assert_eq!(store.stop_recovery(&by, member, now()).await, Ok(()));
        assert_eq!(under_way().await, None);
        assert_eq!(
            [works(1).await, works(2).await, works(3).await],
            [false, true, true]
        );
        // There was nothing the second time.
        assert_eq!(noted().await, "1");
    }
    let waiting = "SELECT string_agg(data #>> '{started,organization}', ' ') FROM jobs
        WHERE kind = 'send_recovery' AND done_at IS NULL";
    assert_eq!(
        fixture.database.value(waiting).await,
        b.organization.to_string()
    );
    // Whoever was about to send it finds that they are not to.
    assert_eq!(keep(4, Some(a), &ours).await, Ok(false));
    assert!(!works(4).await);
    // It can be started anew.
    store
        .start_recovery(&by, member, &recovery(a), now())
        .await
        .unwrap();
    assert!(under_way().await.is_some());
    // The database has a clock of its own, which can be a little ahead.
    assert_eq!(
        store
            .person_known(&by, member, now() + LINK_LASTS + Duration::MINUTE)
            .await
            .unwrap()
            .recovery,
        None
    );
    // The mail server said "later" for the last time a minute before the day was over, and is asked again two
    // hours after that. The link in that letter works, so its end is written down.
    let late = recovery(a);
    store
        .start_recovery(&by, member, &late, now())
        .await
        .unwrap();
    let sent = now() + Duration::hours(26) - Duration::MINUTE;
    let to = store.to_recover(None, Some(started(a, member)), late.id, sent);
    let to = to.await.unwrap().unwrap();
    let kept = store.add_link_to_send([5; 32], &to, Some(a.organization), late.id, sent);
    assert_eq!(kept.await, Ok(true));
    let stopped = sent + LINK_LASTS / 2;
    for works in [true, false] {
        let found = store.recovering([5; 32], BROWSER, stopped).await;
        assert_eq!(found.unwrap().is_some(), works);
        assert_eq!(store.stop_recovery(&by, member, stopped).await, Ok(()));
        assert_eq!(noted().await, "2");
    }
    // Of what was started two days ago it is not written down.
    store
        .start_recovery(&by, member, &recovery(a), now())
        .await
        .unwrap();
    let days = Duration::days(2);
    for (later, notes) in [
        (days + Duration::MINUTE, "2"),
        (days - Duration::MINUTE, "3"),
    ] {
        let stopped = store.stop_recovery(&by, member, now() + later).await;
        assert_eq!(stopped, Ok(()));
        assert_eq!(noted().await, notes, "{later}");
    }
    assert_eq!(
        store.stop_recovery(&by, other, now()).await,
        Err(missing(Thing::Person))
    );
}

/// A link is being kept while the recovery is stopped. Each of the two is held where the other could pass it,
/// until that one waits as well or is done, and whichever is first, the link does not work afterwards.
#[tokio::test]
async fn no_link_slips_past_the_end_of_its_recovery() {
    let fixture = Fixture::create().await;
    let (store, a) = (patient(&fixture.store), &fixture.a);
    let by = acting(&store, a, &a.admin).await;
    let member = a.member.membership;
    let from = started(a, member);
    let holds = "CREATE FUNCTION public.held() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
            PERFORM pg_advisory_xact_lock_shared(18);
            RETURN NEW;
        END $$";
    fixture.database.run(holds).await;
    let mut holder = fixture.database.superuser().await;
    for (link, held) in [(1, "INSERT"), (2, "UPDATE")] {
        let job = job(Work::SendRecovery {
            started: Some(from),
        });
        store
            .start_recovery(&by, member, &job, now())
            .await
            .unwrap();
        let to = store.to_recover(None, Some(from), job.id, now()).await;
        let to = to.unwrap().unwrap();
        let hold = format!(
            "CREATE TRIGGER held BEFORE {held} ON hallkeep.recovery_links
                FOR EACH STATEMENT EXECUTE FUNCTION public.held()"
        );
        fixture.database.run(hold).await;
        holder.execute("SELECT pg_advisory_lock(18)").await.unwrap();
        let keep = async || {
            let from = Some(a.organization);
            let kept = store.add_link_to_send([link; 32], &to, from, job.id, now());
            kept.await.unwrap()
        };
        let stop = async || {
            let stopped = store.stop_recovery(&by, member, now()).await;
            stopped.unwrap();
        };
        let is_done = Cell::new(false);
        let mut goes_on = async || {
            fixture.database.until_waiting(2, || is_done.get()).await;
            holder
                .execute("SELECT pg_advisory_unlock(18)")
                .await
                .unwrap();
        };
        let is_kept = if held == "INSERT" {
            let second = async {
                fixture.database.until_one_waits().await;
                stop().await;
                is_done.set(true);
            };
            tokio::join!(keep(), second, goes_on()).0
        } else {
            let second = async {
                fixture.database.until_one_waits().await;
                let is_kept = keep().await;
                is_done.set(true);
                is_kept
            };
            tokio::join!(stop(), second, goes_on()).1
        };
        assert_eq!(is_kept, held == "INSERT");
        let found = store.recovering([link; 32], BROWSER, now()).await;
        assert_eq!(found.unwrap(), None, "{held}");
        fixture
            .database
            .run("DROP TRIGGER held ON hallkeep.recovery_links")
            .await;
    }
}

/// Refusal R19. Whoever may start one may stop it, and the person themselves may too.
#[tokio::test]
async fn nobody_stops_the_recovery_of_someone_with_more_to_say() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let is_now = async |membership: MembershipId, role: &str| {
        let sql = format!(
            "DELETE FROM membership_roles WHERE membership_id = '{membership}';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, '{membership}', id FROM roles
            WHERE organization_id = '{}' AND key = '{role}'",
            a.organization
        );
        fixture.database.run(sql).await;
    };
    let (one, other) = (a.admin.membership, a.member.membership);
    let stop = async |member| {
        let by = acting(store, a, &a.admin).await;
        store.stop_recovery(&by, member, now()).await
    };
    let known = async |member| {
        let by = acting(store, a, &a.admin).await;
        store.person_known(&by, member, now()).await
    };
    let started = "INSERT INTO audit_log (id, organization_id, actor, kind, details)
        SELECT gen_random_uuid(), organization_id, 'operator', 'recovery_started',
            jsonb_build_object('member', jsonb_build_object('id', id, 'name', name))
        FROM memberships";
    fixture.database.run(started).await;
    is_now(other, "admin").await;
    is_now(one, "helper").await;
    assert_eq!(stop(other).await, Err(NotAllowed::AboveOwnRole.into()));
    assert_eq!(stop(one).await, Ok(()));
    // It is seen by whoever may start one.
    assert!(known(other).await.unwrap().recovery.is_some());
    is_now(one, "auditor").await;
    assert_eq!(known(other).await, Ok(MemberKnown::default()));
    assert_eq!(stop(other).await, Err(NotAllowed::Permission.into()));
    is_now(one, "admin").await;
    assert!(known(other).await.unwrap().recovery.is_some());
    // A key that an owner made has no more to say than its own role.
    is_now(one, "owner").await;
    let new = NewKey {
        agent: "helper".to_owned(),
        role: Some(Role::Helper),
        expires_at: now() + Duration::DAY,
        hash: [1; 32],
        may_end_sooner: false,
        apps: None,
        read_only: false,
    };
    let by = acting(store, a, &a.admin).await;
    store.add_key(&by, &new, None, now()).await.unwrap();
    let key = with_key(store, 1).await.unwrap();
    for (member, done) in [
        (one, Err(NotAllowed::AboveOwnRole.into())),
        (a.shared.membership, Ok(())),
    ] {
        assert_eq!(store.stop_recovery(&key, member, now()).await, done);
    }
    assert_eq!(known(a.ended.membership).await, Ok(MemberKnown::default()));
    assert_eq!(
        known(fixture.b.member.membership).await,
        Ok(MemberKnown::default())
    );
}

/// An admin who starts one after another fills somebody's mailbox, and so the operator's mail server gets a
/// bad name. They are as many as the letters of invitations, and count with those.
#[tokio::test]
async fn no_more_recoveries_are_started_in_a_day_than_there_are_letters_to_one() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = Arc::new(acting(store, a, &a.admin).await);
    let start = async |member: MembershipId| {
        let started = started(a, member);
        let job = job(Work::SendRecovery {
            started: Some(started),
        });
        store.start_recovery(&by, member, &job, now()).await
    };
    // The letter that invited them, through the installation's mail server.
    let invited = format!(
        "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at, counted)
        SELECT uuidv7(), '{0}', 'MEMBER@example.com', '{1}', pg_catalog.sha256('x'::bytea),
            now() + interval '1 day', true",
        a.organization, a.roles.member
    );
    fixture.database.run(invited).await;
    let started_now = won(12, |_| {
        let (store, by) = (store.clone(), by.clone());
        let member = a.member.membership;
        let started = started(a, member);
        async move {
            let job = job(Work::SendRecovery {
                started: Some(started),
            });
            match store.start_recovery(&by, member, &job, now()).await {
                Ok(()) => Ok(true),
                Err(error) => {
                    assert_eq!(error, Failure::TooManyRecoveries.into());
                    Ok(false)
                }
            }
        }
    });
    assert_eq!(started_now.await, 4);
    let queued = "SELECT count(*) FROM jobs WHERE kind = 'send_recovery'";
    assert_eq!(fixture.database.value(queued).await, "4");
    // Whoever the organization calls something else meanwhile is still the same person.
    let renamed = format!(
        "UPDATE memberships SET address = 'other@example.com' WHERE id = '{}'",
        a.member.membership
    );
    fixture.database.run(renamed).await;
    assert_eq!(start(a.member.membership).await, Ok(()));
    let refused = Err(Failure::TooManyRecoveries.into());
    assert_eq!(start(a.member.membership).await, refused);
    // Nobody else waits for that.
    assert_eq!(start(a.shared.membership).await, Ok(()));
    let a_day = "SET session_replication_role = replica;
        UPDATE audit_log SET at = at - interval '1 day'";
    fixture.database.run(a_day).await;
    assert_eq!(start(a.member.membership).await, Ok(()));
}

/// Nobody is let in with one step where two are asked for, whatever they set up on the way.
#[tokio::test]
async fn a_password_from_a_recovery_opens_no_app_before_the_second_step() {
    let fixture = Fixture::create().await;
    let (store, member) = (&fixture.store, &fixture.a.member);
    let person = member.person;
    send(&fixture, Some(&fixture.a), LINK).await;
    let recovery = RecoverWith {
        keeps_old: Some(false),
        ..recover_with(person, NewMeans::Password("new".to_owned()))
    };
    let version = store.recover(&recovery, now()).await.unwrap().unwrap();
    // What was shown before it is over, and what is set up by it counts.
    let by = SignedInBy::Password;
    let before = store.start_session(person, by, [61; 32], now()).await;
    assert_eq!(before, Ok(Err(SignInRefusal::PasswordWrong)));
    let by = JustShown::new(by, version);
    let session = store.start_session(person, by, [60; 32], now()).await;
    let session = session.unwrap().unwrap();
    let opens = async |session, at| {
        let decided = decide_access(store, person, fixture.a.app, None, session, at).await;
        matches!(decided.unwrap(), Decision::Granted(_))
    };
    assert!(!opens(session, now()).await);
    // They set the rest up in the next minutes, and not later.
    let late = now() + Duration::minutes(16);
    let refused = decide_fully_signed_in(store, person, session, late).await;
    assert!(refused.unwrap().is_err());
    let by = decide_fully_signed_in(store, person, session, now()).await;
    let by = by.unwrap().unwrap();
    let id = Uuid::now_v7();
    for change in [
        MeansChange::BeginTotp {
            id,
            sealed: vec![1],
        },
        MeansChange::ConfirmTotp {
            id,
            half_minute: 1,
            codes: vec![],
        },
    ] {
        let done = store.change_means(&by, &change, now()).await;
        assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
    }
    assert!(!opens(session, now()).await);
    let shown = Proven::SecondStep(SecondStep::Totp);
    let shown = JustShown::new(shown, version);
    let session = store.step_up(person, session, shown, [61; 32], now()).await;
    assert!(opens(session.unwrap().unwrap(), now()).await);
}

async fn make_key(store: &Store, by: &Acting, agent: &str, number: u8) -> Result<KeyId> {
    let key = NewKey {
        agent: agent.to_owned(),
        role: Some(Role::Admin),
        // One that is made with another ends before it.
        expires_at: now() + Duration::DAY - Duration::minutes(number.into()),
        hash: [number; 32],
        may_end_sooner: false,
        apps: None,
        read_only: false,
    };
    let made = store.add_key(by, &key, None, now()).await?;
    Ok(match made {
        Made::Now(key) | Made::Before(key) => key.id,
    })
}

async fn with_key(store: &Store, number: u8) -> Option<Acting> {
    decide_key(store, [number; 32], now()).await.unwrap().ok()
}

const EVERYONE_IS_ADMIN: &str = "INSERT INTO membership_roles
        (organization_id, membership_id, role_id)
    SELECT m.organization_id, m.id, r.id FROM memberships m
    JOIN roles r ON r.organization_id = m.organization_id AND r.key = 'admin' AND r.app_id IS NULL
    WHERE m.ended_at IS NULL ON CONFLICT DO NOTHING";

/// Whoever was signed in as them can have made keys, and keys with those. What the same agents made with
/// a key of somebody else is not theirs.
#[tokio::test]
async fn keys_that_go_back_to_them_end_with_what_they_had() {
    for keeps_old in [true, false] {
        let fixture = Fixture::create().await;
        fixture.agents_need_no_approval().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        fixture.database.run(EVERYONE_IS_ADMIN).await;
        let (here, there) = (
            acting(store, a, &a.shared).await,
            acting(store, b, &b.shared).await,
        );
        let other = acting(store, a, &a.admin).await;
        make_key(store, &here, "deploy", 1).await.unwrap();
        let by_key = with_key(store, 1).await.unwrap();
        make_key(store, &by_key, "backup", 2).await.unwrap();
        make_key(store, &there, "deploy", 3).await.unwrap();
        make_key(store, &other, "deploy", 4).await.unwrap();
        let by_other = with_key(store, 4).await.unwrap();
        make_key(store, &by_other, "report", 5).await.unwrap();
        // The one between is gone, and what it made says itself whose it is.
        make_key(store, &with_key(store, 2).await.unwrap(), "copy", 6)
            .await
            .unwrap();
        let second =
            "UPDATE keys SET ended_at = now() WHERE hash = decode(repeat('02', 32), 'hex')";
        fixture.database.run(second).await;

        let named = |keys: Vec<OwnKey>| {
            let names = keys.into_iter().map(|key| (key.agent, key.place));
            names.collect::<BTreeSet<_>>()
        };
        let expected = [
            ("deploy", "Organization a"),
            ("copy", "Organization a"),
            ("deploy", "Organization b"),
        ];
        let expected = expected.map(|(agent, place)| (agent.to_owned(), place.to_owned()));
        let found = store.own_keys(fixture.shared, now()).await.unwrap();
        assert_eq!(found.len(), 3);
        assert_eq!(named(found), BTreeSet::from(expected));

        let start = async |side: &Side, link| {
            let started = started(side, side.shared.membership);
            let to = store
                .to_recover(None, Some(started), JobId::new(), now())
                .await;
            let to = to.unwrap().unwrap();
            keep_link(store, link, &to, Some(side.organization)).await;
        };
        start(a, LINK).await;
        start(b, [6; 32]).await;
        let recovery = RecoverWith {
            keeps_old: Some(keeps_old),
            ..recover_with(fixture.shared, a_passkey(1))
        };
        let done = store.recover(&recovery, now()).await;
        assert!(matches!(done, Ok(Some(_))), "{done:?}");
        for (number, works) in [
            (1, keeps_old),
            (3, keeps_old),
            (6, keeps_old),
            (4, true),
            (5, true),
        ] {
            let acts = with_key(store, number).await.is_some();
            assert_eq!(acts, works, "{number} {keeps_old}");
        }
        let left = store.own_keys(fixture.shared, now()).await.unwrap();
        assert_eq!(left.is_empty(), !keeps_old);
        for (side, count) in [(a, 2), (b, 1)] {
            let log = format!(
                "SELECT count(*) FROM audit_log WHERE kind = 'key_ended'
                    AND organization_id = '{}' AND actor_id = '{}'",
                side.organization, side.shared.membership
            );
            let count = if keeps_old { 0 } else { count };
            assert_eq!(fixture.database.value(log).await, count.to_string());
        }
    }
}

/// Thieves with their session and with keys of theirs make more all the while.
#[tokio::test]
async fn no_key_that_is_made_meanwhile_outlasts_a_recovery() {
    const THIEVES: u8 = 6;
    const EACH: u8 = 20;
    let fixture = Fixture::create().await;
    fixture.agents_need_no_approval().await;
    let (store, a) = (&fixture.store, &fixture.a);
    fixture.database.run(EVERYONE_IS_ADMIN).await;
    let person = a.member.person;
    let own = acting(store, a, &a.member).await;
    send(&fixture, Some(a), LINK).await;
    let made = Arc::new(AtomicUsize::new(0));
    let mut thieves = JoinSet::new();
    for thief in 0..THIEVES {
        let (store, made, mut by) = (store.clone(), made.clone(), own.clone());
        thieves.spawn(async move {
            for at in 0..EACH {
                let number = 1 + thief * EACH + at;
                let name = format!("thief-{number}");
                match make_key(&store, &by, &name, number).await {
                    Ok(_) => made.fetch_add(1, Ordering::Relaxed),
                    Err(Error::NotAllowed(_)) => return true,
                    Err(error) => panic!("{error}"),
                };
                // Half of them go on with the session, and half with each key that they made.
                if thief % 2 == 0 {
                    match with_key(&store, number).await {
                        Some(next) => by = next,
                        None => return true,
                    }
                }
            }
            false
        });
    }
    while made.load(Ordering::Relaxed) < 10 {
        assert!(thieves.try_join_next().is_none(), "one gave up too soon");
        tokio::task::yield_now().await;
    }
    let recovery = RecoverWith {
        keeps_old: Some(false),
        ..recover_with(person, a_passkey(1))
    };
    let done = store.recover(&recovery, now()).await;
    assert!(matches!(done, Ok(Some(_))), "{done:?}");
    // Each of them was in the middle of it.
    assert!(thieves.join_all().await.into_iter().all(|refused| refused));
    assert_eq!(store.own_keys(person, now()).await, Ok(vec![]));
}

/// Behind the walls Postgres uses an index only for what it knows to tell nothing of the rows that are
/// hidden, so a look-up that is right can still read everybody's. Then it is slow where many belong, and
/// whoever comes in a rush is turned away.
#[tokio::test]
async fn whoever_is_looked_up_by_an_address_is_found_without_reading_everybody() {
    let fixture = Fixture::create().await;
    let a = &fixture.a;
    let fill = format!(
        "SET session_replication_role = replica;
        INSERT INTO people (id, name) SELECT gen_random_uuid(), 'many-' || n
            FROM generate_series(1, 50000) n;
        INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), id, name || '@Example.com', now() FROM people
            WHERE name LIKE 'many-%';
        INSERT INTO memberships (id, organization_id, person_id, name, address, ended_at)
            SELECT gen_random_uuid(), '{}', id, name, name || '@Example.com',
                CASE WHEN name LIKE '%7' THEN now() END FROM people WHERE name LIKE 'many-%';
        INSERT INTO email_codes (id, browser_hash, address, purpose, sealed, expires_at)
            SELECT gen_random_uuid(), decode(repeat('00', 32), 'hex'), name || '@Example.com', 'sign_in',
                '', now() + interval '1 minute' FROM people WHERE name LIKE 'many-%';
        ANALYZE people, person_emails, memberships, email_codes",
        a.organization
    );
    fixture.database.run(fill).await;
    let read = async || {
        let sql = "SELECT sum(coalesce(seq_tup_read, 0) + coalesce(idx_tup_fetch, 0))::bigint
            FROM pg_stat_user_tables
            WHERE relname IN ('person_emails', 'memberships', 'email_codes')";
        fixture.database.value(sql).await.parse::<i64>().unwrap()
    };
    let by = &acting(&fixture.store, a, &a.admin).await;
    let (there, left) = ("many-4444@example.com", "many-4447@example.com");
    let whose = fixture.person_at(there).await.unwrap().unwrap();
    let begin =
        "INSERT INTO sessions (id, cookie_hash, person_id, created_at, last_seen_at, expires_at)
        VALUES (gen_random_uuid(), decode(repeat('01', 32), 'hex'), '";
    let begin = format!(
        "{begin}{}', now(), now(), now() + interval '1 hour')",
        whose.as_uuid()
    );
    fixture.database.run(begin).await;
    let invited = NewInvitation {
        address: left.to_owned(),
        name: None,
        role: Role::Member,
        groups: Vec::new(),
        link: NewLink {
            hash: LINK,
            letter: None,
            handed: false,
        },
    };
    for what in [
        "password",
        "code",
        "recovery",
        "try",
        "invite",
        "invited",
        "take back",
    ] {
        // What a connection has read is counted by the time that it is closed.
        let store = Store::open(&fixture.database.url()).await.unwrap();
        let before = read().await;
        match what {
            "password" => assert!(store.password_of(there).await.unwrap().person == Some(whose)),
            "code" => {
                let found = store.person_at(there).await.unwrap();
                assert_eq!(found.map(|(person, _)| person), Some(whose));
            }
            "recovery" => {
                let to = store.to_recover(Some(there), None, JobId::new(), now());
                assert!(to.await.unwrap().is_some());
            }
            "try" => {
                let attempt = Attempt {
                    what: Try::Password,
                    about: Some(there.as_bytes()),
                    from: None,
                    at: None,
                    session: Some([1; 32]),
                };
                assert_eq!(store.who_is_known_there(&attempt).await, Ok(Some(whose)));
            }
            "invite" => _ = store.invite(by, &invited, None, now()).await.unwrap(),
            "invited" => assert!(store.invited(LINK, now()).await.unwrap().unwrap().was_here),
            _ => assert!(
                store
                    .take_back_address(there, now())
                    .await
                    .unwrap()
                    .is_some()
            ),
        }
        store.pool.close().await;
        store.changing.pool.close().await;
        let read = read().await - before;
        assert!(read < 100, "{what} reads {read} rows");
    }
}

/// The first words of each statement that is run while it is the subscriber.
#[derive(Clone, Default)]
struct Statements(Arc<Mutex<Vec<String>>>);

impl Visit for Statements {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let said = format!("{value:?}");
        // This one opens a connection, which whoever comes next may have to.
        if field.name() == "summary" && !said.contains("SET ROLE") {
            self.0.lock().unwrap().push(said);
        }
    }
}

impl Subscriber for Statements {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, logged: &Logged<'_>) {
        logged.record(&mut self.clone());
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

/// Refusal R13: whoever listens to how quick everything else is meanwhile hears nothing of whether there
/// is somebody. That it takes as long says a clock, and this says that it is the same.
#[tokio::test]
async fn as_much_is_done_for_an_address_that_nobody_has() {
    // While there is one subscriber alone, `tracing` asks only the thread that logs something first whether
    // anybody wants it, and keeps the answer. That can be the thread of another test.
    let _others = [(); 2].map(|()| tracing::Dispatch::new(Statements::default()));
    let fixture = Fixture::create().await;
    let store = &fixture.store;
    let asked = async |address: &str| {
        let own = MailedCode {
            address: address.to_owned(),
            ..code(CodeFor::SignIn, None)
        };
        keep(store, &own, now()).await;
        let (code_seen, link_seen, kept) = (
            Statements::default(),
            Statements::default(),
            Statements::default(),
        );
        let job = JobId::new();
        let found = {
            let _seen = set_default(code_seen.clone());
            store.code_to_send(own.id, now()).await.unwrap().unwrap()
        };
        let to = {
            let _seen = set_default(link_seen.clone());
            store
                .to_recover(Some(address), None, job, now())
                .await
                .unwrap()
        };
        assert_eq!(found.has_somebody, to.is_some());
        {
            let _seen = set_default(kept.clone());
            match &to {
                Some(to) => {
                    let kept = store.add_link_to_send([7; 32], to, None, job, now()).await;
                    assert_eq!(kept, Ok(true));
                }
                None => store.add_no_link(job).await.unwrap(),
            }
        }
        let seen = |of: Statements| of.0.lock().unwrap().clone();
        (
            to.is_some(),
            seen(code_seen),
            seen(link_seen),
            seen(kept).len(),
        )
    };
    let known = asked("member-a@example.com").await;
    let nobody = asked("nobody@example.com").await;
    assert!(known.0 && !nobody.0);
    assert!(known.1.len() > 3 && known.2.len() > 3, "{known:?}");
    assert_eq!((known.1, known.2, known.3), (nobody.1, nobody.2, nobody.3));
}

/// Refusal R60: an account that somebody else connected is gone when the recovery is, also for whoever is on their way
/// back with it.
#[tokio::test]
async fn nobody_comes_in_by_an_account_that_a_recovery_removes() {
    use crate::outside_people::tests::{comes_as_it_goes, connects};

    let fixture = Fixture::create().await;
    fixture.database.run("DELETE FROM outside_people").await;
    let (store, a) = (&fixture.store, &fixture.a);
    let done = connects(store, &a.member, a.outside, "0042").await;
    assert_eq!(done, hallkeep_core::Connected::Done);
    send(&fixture, Some(a), LINK).await;
    comes_as_it_goes(&fixture, a.outside, "0042", async {
        let recovery = RecoverWith {
            keeps_old: Some(false),
            ..recover_with(a.member.person, a_passkey(9))
        };
        assert!(store.recover(&recovery, now()).await.unwrap().is_some());
    })
    .await;
}

/// Refusal: an account at another server is something from before, so it does not stay without a question either.
#[tokio::test]
async fn an_account_that_is_connected_is_asked_about() {
    use crate::outside_people::tests::connects;

    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let person = a.member.person;
    fixture.database.run("DELETE FROM outside_people").await;
    let done = connects(store, &a.member, a.outside, "0042").await;
    assert_eq!(done, hallkeep_core::Connected::Done);
    let brought = format!(
        "SET session_replication_role = replica;
        DELETE FROM passkeys; DELETE FROM passwords; DELETE FROM second_steps; DELETE FROM known_elsewhere;
        INSERT INTO known_elsewhere (organization_id, membership_id, person_id, place, id_there, name_there, was_made)
            SELECT organization_id, id, person_id, 'authentik', '1', 'one', true FROM memberships
            WHERE person_id = '{}' AND organization_id = '{}'",
        person.as_uuid(),
        a.organization
    );
    fixture.database.run(&brought).await;
    send(&fixture, Some(a), LINK).await;
    let recovery = RecoverWith {
        keeps_old: None,
        ..recover_with(person, a_passkey(9))
    };
    assert_eq!(store.recover(&recovery, now()).await, Ok(None));
    fixture.database.run("DELETE FROM outside_people").await;
    assert!(store.recover(&recovery, now()).await.unwrap().is_some());
}
