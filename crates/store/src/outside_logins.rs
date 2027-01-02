//! Tests that what an outside login proved goes with the login (refusal R51). They change it as somebody at
//! the organization would, and look at who is still in, here and in an app.

use hallkeep_core::{
    AccessStorage, Acting, AgentSignIns, AppId, AppSessionId, Approvals, Decision, KeyStorage,
    Management, Missing, NewAgentSignIn, NewKey, NotAllowed, OrganizationId, OutsideLogin,
    PersonId, Proven, Reason, Role, SecondStep, SessionId, Sessions, SignInRefusal, SignedInBy,
    Yes, decide_access, decide_again, decide_inside, judge_key,
};
use sqlx::{AssertSqlSafe, Executor};
use time::OffsetDateTime;

use crate::approvals::{to_ask, waits};
use crate::manage::tests::agent;
use crate::testing::{Fixture, Member, nobodys_login, patient};

const PASSKEY: Proven = Proven::SignIn(SignedInBy::Passkey);

/// Everything that an organization can do to a login that takes what it proved with it.
const TAKES_IT_ALONG: &[(&str, &str)] = &[
    ("removed", "DELETE FROM outside_logins WHERE id = 'ID'"),
    (
        "turned off",
        "UPDATE outside_logins SET disabled_at = now() WHERE id = 'ID'",
    ),
    (
        "turned off and on again",
        "UPDATE outside_logins SET disabled_at = now() WHERE id = 'ID';
        UPDATE outside_logins SET disabled_at = NULL WHERE id = 'ID'",
    ),
    (
        "changed",
        "UPDATE outside_logins SET created_at = now() + interval '1 second' WHERE id = 'ID'",
    ),
    (
        "changed, and changed back",
        "UPDATE outside_logins SET created_at = created_at + interval '1 second' WHERE id = 'ID';
        UPDATE outside_logins SET created_at = created_at - interval '1 second' WHERE id = 'ID'",
    ),
    (
        "turned off, and its edition written again",
        "UPDATE outside_logins SET disabled_at = now() WHERE id = 'ID';
        INSERT INTO outside_editions (edition, organization_id, login_id)
            VALUES ('EDITION', 'OWNER', 'ID')",
    ),
    (
        "made again with the same id",
        "WITH gone AS (DELETE FROM outside_logins WHERE id = 'ID' RETURNING *) SELECT FROM gone;
        INSERT INTO outside_logins (id, organization_id, kind, title)
            VALUES ('ID', 'OWNER', 'google', 'Google')",
    ),
];

fn by(login: OutsideLogin) -> Proven {
    Proven::SignIn(SignedInBy::OutsideLogin(login))
}

/// Does this to a login as its organization, whose wall lets through nothing else. Only somebody who runs the
/// database can turn one on yet (0062).
async fn does(fixture: &Fixture, login: OutsideLogin, what: &str) {
    let organization = login.organization();
    let sql = what
        .replace("ID", &login.id.to_string())
        .replace("OWNER", &organization.to_string())
        .replace("EDITION", &login.edition.to_string());
    if what.contains("disabled_at = NULL") || what.contains("INSERT INTO outside_logins") {
        return fixture.database.run(sql).await;
    }
    let sql = &sql;
    let done = fixture
        .store
        .in_organization(organization, |mut tx| async move {
            tx.connection().execute(AssertSqlSafe(sql.clone())).await?;
            Ok((tx, ()))
        });
    done.await.unwrap();
}

/// Both organizations take an outside login and a passkey.
async fn take_both(fixture: &Fixture) {
    let rules = r#"UPDATE organizations SET rules = '{"methods":["outside_login","passkey"]}'"#;
    fixture.database.run(rules).await;
}

/// Somebody signs in by each of these, one after the other, in a session with this cookie.
async fn comes(fixture: &Fixture, person: PersonId, shows: &[Proven], cookie: u8) -> SessionId {
    let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
    let [Proven::SignIn(first), more @ ..] = shows else {
        panic!("nobody comes in by {shows:?}")
    };
    // The last of the sessions that take each other's place has the cookie.
    let hash = |after: usize| [cookie + 50 * u8::try_from(more.len() - after).unwrap(); 32];
    let started = store.start_session(person, *first, hash(0), now).await;
    let mut session = started.unwrap().unwrap();
    for (after, proven) in (1..).zip(more) {
        let step_up = store.step_up(person, session, *proven, hash(after), now);
        session = step_up.await.unwrap().unwrap();
    }
    session
}

async fn opens(
    fixture: &Fixture,
    app: AppId,
    person: PersonId,
    session: SessionId,
) -> AppSessionId {
    let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
    let decision = decide_access(store, person, app, None, session, now).await;
    let Decision::Granted(granted) = &decision.unwrap() else {
        panic!("they may not open it");
    };
    let started = store.as_person(person, |mut tx| async move {
        let started = tx.start_app_session(granted).await?;
        Ok((tx, started))
    });
    started.await.unwrap().unwrap().0
}

/// What is left of them: how many proofs their cookie still brings, whether it opens the app, whether they get
/// into the organization, and whether the app gets a new token. The last three with why not.
type Left = (
    Option<usize>,
    Result<(), Reason>,
    Result<(), Reason>,
    Result<(), Reason>,
);

async fn left(
    fixture: &Fixture,
    person: PersonId,
    session: SessionId,
    cookie: u8,
    app: AppSessionId,
) -> Left {
    let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
    let found = store.session([cookie; 32], now).await.unwrap();
    let opens = decide_access(store, person, fixture.a.app, None, session, now).await;
    let opens = match opens.unwrap() {
        Decision::Granted(_) => Ok(()),
        Decision::Refused(refused) => Err(refused.reason),
        other => panic!("{other:?}"),
    };
    let inside = decide_inside(store, person, fixture.a.organization, session, now).await;
    let again = decide_again(store, person, app, now).await;
    (
        found.map(|session| session.proofs.len()),
        opens,
        inside.unwrap().map(drop).map_err(|refused| refused.reason),
        again.unwrap().map(drop).map_err(|refused| refused.reason),
    )
}

/// Refusal R51: what somebody proved by an outside login of an organization ends with that login, in the
/// session and in the app that they opened, whichever way it ends. What another login proved stays, and so
/// does what they showed of their own.
#[tokio::test]
async fn what_a_login_proved_goes_with_the_login() {
    let sign_in = || Err(Reason::ProofMissing(Missing::SignIn));
    let all = |proofs| (Some(proofs), Ok(()), Ok(()), Ok(()));
    for (how, what) in TAKES_IT_ALONG {
        let fixture = Fixture::create().await;
        take_both(&fixture).await;
        let (a, b) = (&fixture.a, &fixture.b);
        let other = fixture.database.outside_login(a.organization).await;
        let everybody: [(&Member, Vec<Proven>, Left); 5] = [
            (
                &a.member,
                vec![by(a.outside)],
                (None, sign_in(), sign_in(), sign_in()),
            ),
            (&a.admin, vec![by(other)], all(1)),
            (&a.shared, vec![by(a.outside), by(other)], all(1)),
            (&a.member, vec![by(a.outside), PASSKEY], all(1)),
            // One of another organization says nothing here, and here nothing is left.
            (
                &a.shared,
                vec![by(b.outside), by(a.outside)],
                (
                    Some(1),
                    Err(Reason::ProofMissing(Missing::AnotherWay)),
                    Err(Reason::ProofMissing(Missing::AnotherWay)),
                    sign_in(),
                ),
            ),
        ];
        let mut came = Vec::new();
        for (cookie, (member, shows, _)) in (1..).zip(&everybody) {
            let session = comes(&fixture, member.person, shows, cookie).await;
            let app = opens(&fixture, a.app, member.person, session).await;
            let before = left(&fixture, member.person, session, cookie, app).await;
            assert_eq!(before, all(shows.len()), "{how}: {shows:?}");
            came.push((session, app));
        }
        does(&fixture, a.outside, what).await;
        for ((cookie, (member, shows, expected)), (session, app)) in (1..).zip(&everybody).zip(came)
        {
            let after = left(&fixture, member.person, session, cookie, app).await;
            assert_eq!(after, *expected, "{how}: {shows:?}");
        }
    }
}

/// Refusal R51: they came back from the other server just as the login was changed, so what it said was held
/// against what it is no more. They are refused, and a session that they have goes on as it is.
#[tokio::test]
async fn a_login_that_changed_meanwhile_lets_nobody_in() {
    for (how, what) in TAKES_IT_ALONG {
        let fixture = Fixture::create().await;
        let (store, a, now) = (&fixture.store, &fixture.a, OffsetDateTime::now_utc());
        let person = a.member.person;
        does(&fixture, a.outside, what).await;
        let came = SignedInBy::OutsideLogin(a.outside);
        let refused = Err(SignInRefusal::OutsideLoginChanged);
        let started = store.start_session(person, came, [1; 32], now).await;
        assert_eq!(started.unwrap(), refused, "{how}");

        let own = comes(&fixture, person, &[PASSKEY], 2).await;
        let instead = store.start_session_after([2; 32], person, came, [3; 32], now);
        assert_eq!(instead.await.unwrap(), refused, "{how}");
        let more = store
            .step_up(person, own, by(a.outside), [4; 32], now)
            .await;
        assert_eq!(more.unwrap(), None, "{how}");
        let found = store.session([2; 32], now).await.unwrap().unwrap();
        assert_eq!((found.id, found.proofs.len()), (own, 1), "{how}");
    }
}

/// Refusal R51: the same, when the login changes after it was looked at and before the session is written.
#[tokio::test]
async fn a_login_that_changes_at_that_very_moment_leaves_no_proof() {
    for (how, what) in TAKES_IT_ALONG {
        let fixture = Fixture::create().await;
        take_both(&fixture).await;
        // It waits for the lock for as long as the test takes to see it wait.
        let store = &patient(&fixture.store);
        let (a, now) = (&fixture.a, OffsetDateTime::now_utc());
        let person = a.member.person;
        let mut holds = fixture.database.superuser().await;
        let lock = "BEGIN; LOCK TABLE sessions IN SHARE MODE";
        holds.execute(lock).await.unwrap();
        let came = SignedInBy::OutsideLogin(a.outside);
        let changes = async {
            fixture.database.until_one_waits().await;
            does(&fixture, a.outside, what).await;
            holds.execute("COMMIT").await.unwrap();
        };
        let started = store.start_session(person, came, [1; 32], now);
        let (started, ()) = tokio::join!(started, changes);
        fixture.database.keep(holds).await;
        let session = started.unwrap().unwrap();
        assert_eq!(store.session([1; 32], now).await.unwrap(), None, "{how}");
        let entered = decide_access(store, person, a.app, None, session, now).await;
        let Decision::Refused(refused) = entered.unwrap() else {
            panic!("{how}: they are in");
        };
        assert_eq!(refused.reason, Reason::ProofMissing(Missing::SignIn));
    }
}

/// Refusal R51: a login says something for its own organization alone, whatever is written beside its id, to
/// somebody who belongs to both. That goes for the program's own words and for a row that is written past it.
#[tokio::test]
async fn a_login_of_another_organization_proves_nothing_here() {
    let fixture = Fixture::create().await;
    let (a, b, now) = (&fixture.a, &fixture.b, OffsetDateTime::now_utc());
    let (store, database, person) = (&fixture.store, &fixture.database, fixture.shared);
    let rules = r#"UPDATE organizations SET rules = '{"methods":["outside_login"]}'"#;
    database.run(rules).await;
    let passed_off = |of: OrganizationId, login: OutsideLogin| {
        SignedInBy::OutsideLogin(OutsideLogin::of(of, login.id, login.edition))
    };
    let start = store.start_session(person, passed_off(a.organization, b.outside), [1; 32], now);
    let refused = Err(SignInRefusal::OutsideLoginChanged);
    assert_eq!(start.await.unwrap(), refused);

    let session = comes(&fixture, person, &[by(b.outside)], 2).await;
    let app = opens(&fixture, b.app, person, session).await;
    let as_of_a = format!(
        "SET session_replication_role = replica;
        UPDATE session_proofs SET organization_id = '{0}' WHERE session_id = '{1}';
        UPDATE app_sessions SET organization_id = '{0}' WHERE id = '{app}'",
        a.organization,
        session.as_uuid()
    );
    database.run(as_of_a).await;
    let rows = store.access_rows(person, session, None).await.unwrap();
    assert_eq!(rows.session.unwrap().proofs, []);
    let kept = store.as_person(person, |mut tx| async move {
        let row = tx.app_session_row(app).await?;
        Ok((tx, row))
    });
    assert_eq!(kept.await.unwrap().unwrap().1.methods, []);
}

/// Refusal R51: a proof that names no login, as nobody could write one but by hand, counts for nothing. Nor does
/// a sign-in to an app that says an outside login was there and not which.
#[tokio::test]
async fn a_proof_that_names_no_login_counts_for_nothing() {
    let fixture = Fixture::create().await;
    take_both(&fixture).await;
    let person = fixture.a.member.person;
    let session = comes(&fixture, person, &[by(fixture.a.outside)], 1).await;
    let app = opens(&fixture, fixture.a.app, person, session).await;
    let nameless = "SET session_replication_role = replica;
        UPDATE session_proofs SET outside_login_id = NULL, outside_edition = NULL;
        UPDATE app_sessions SET outside_editions = '{}'";
    fixture.database.run(nameless).await;
    let nothing = || Err(Reason::ProofMissing(Missing::SignIn));
    let after = left(&fixture, person, session, 1, app).await;
    assert_eq!(after, (None, nothing(), nothing(), nothing()));
}

/// What of a login counts: a change of it ends what the login proved.
const COUNTS: &[&str] = &[
    "client_id",
    "created_at",
    "disabled_at",
    "id",
    "issuer",
    "kind",
    "lets_in",
    "only_claim",
    "only_is",
    "organization_id",
    "sign_in",
];

/// What of a login does not, with the reason at `outside_login_harmless` in 0094.
const HARMLESS: &[&str] = &[
    "address_in",
    "by_saml",
    "client_set_at",
    "client_set_by_agent",
    "client_set_by_membership",
    "client_set_on_word_of",
    "name_in",
    "set_up_at",
    "set_up_by_agent",
    "set_up_by_membership",
    "set_up_on_word_of",
    "sign_in_set_at",
    "sign_in_set_by_agent",
    "sign_in_set_by_membership",
    "sign_in_set_on_word_of",
    "title",
    "tried_at",
    "tried_by",
    "tried_name_is_address",
    "tried_with",
    "turned_on_at",
    "version",
];

/// Refusal R51: whoever adds a column to a login says here on which side it is. What says whom the login lets in,
/// and what is believed of them, counts: the address, the client ID, whose people come, whether its second step is
/// trusted. Until somebody says so the database lets it count. A secret is on neither: it is no column of a login, and
/// has a table of its own.
#[tokio::test]
async fn each_column_of_a_login_is_on_one_side() {
    let fixture = Fixture::create().await;
    let harmless =
        "SELECT string_agg(one, ' ' ORDER BY one) FROM unnest(outside_login_harmless()) one";
    assert_eq!(fixture.database.value(harmless).await, HARMLESS.join(" "));
    let columns = "SELECT string_agg(attname, ' ' ORDER BY attname) FROM pg_attribute
        WHERE attrelid = 'outside_logins'::regclass AND attnum > 0 AND NOT attisdropped";
    for column in fixture.database.value(columns).await.split(' ') {
        let [counts, harmless] = [COUNTS, HARMLESS].map(|side| side.contains(&column));
        assert_ne!(counts, harmless, "{column} is on neither side, or on both");
    }
}

/// Refusal R51: a column that nobody thought of ends what was proven. A new title does not, and nor does writing
/// what is there already.
#[tokio::test]
async fn a_new_title_signs_nobody_out_and_a_column_that_nobody_thought_of_does() {
    let fixture = Fixture::create().await;
    let (database, login) = (&fixture.database, fixture.a.outside);
    let more = "ALTER TABLE outside_logins ADD COLUMN IF NOT EXISTS title text,
        ADD COLUMN nobody_thought_of text";
    database.run(more).await;
    for (set, still) in [
        ("id = id", true),
        ("title = 'Company login'", true),
        ("title = 'Another', nobody_thought_of = 'x'", false),
    ] {
        let sql = format!("UPDATE outside_logins SET {set} WHERE id = 'ID'");
        does(&fixture, login, &sql).await;
        let now = database.outside_login_now(login.organization(), login.id);
        assert_eq!(now.await == login, still, "{set}");
    }
}

/// Refusal R51: whoever is not of the organization hears the same of its login, whether it is there, off, changed
/// or was never there: by asking, by coming with it, and in what the database says to a row that names it.
#[tokio::test]
async fn nobody_else_learns_how_a_login_stands() {
    let mut told = Vec::new();
    for (how, what) in [("there", "")].iter().chain(TAKES_IT_ALONG) {
        let fixture = Fixture::create().await;
        let (store, a, now) = (&fixture.store, &fixture.a, OffsetDateTime::now_utc());
        let (login, stranger) = (fixture.b.outside, a.member.person);
        if !what.is_empty() {
            does(&fixture, login, what).await;
        }
        for login in [login, nobodys_login()] {
            let asks = format!(
                "SELECT outside_login_stands('{0}', '{1}', '{2}'),
                    (SELECT count(*) FROM outside_logins WHERE id = '{0}')
                    + (SELECT count(*) FROM outside_editions WHERE login_id = '{0}')",
                login.id,
                login.edition,
                login.organization()
            );
            let asks = &asks;
            let of_a = store.in_organization(a.organization, |mut tx| async move {
                let asks = sqlx::query_as(AssertSqlSafe(asks.clone()));
                let found: (bool, i64) = asks.fetch_one(tx.connection()).await?;
                Ok((tx, found))
            });
            let of_stranger = store.as_person(stranger, |mut tx| async move {
                let asks = sqlx::query_as(AssertSqlSafe(asks.clone()));
                let found: (bool, i64) = asks.fetch_one(tx.connection()).await?;
                Ok((tx, found))
            });
            let names_it = store.in_organization(a.organization, |mut tx| async move {
                let names =
                    "INSERT INTO outside_editions (organization_id, login_id) VALUES ($1, $2)";
                let names = sqlx::query(names).bind(a.organization.as_uuid());
                let names = names.bind(login.id.as_uuid());
                names.execute(tx.connection()).await?;
                Ok((tx, ()))
            });
            let comes = SignedInBy::OutsideLogin(login);
            let comes = store.start_session(stranger, comes, [9; 32], now).await;
            let more = store.step_up(stranger, a.member.session, by(login), [8; 32], now);
            let answers = format!(
                "{:?} {:?} {:?} {comes:?} {:?}",
                of_a.await,
                of_stranger.await,
                names_it.await,
                more.await
            );
            told.push((*how, answers));
        }
    }
    let (_, first) = &told[0];
    let nothing = "Ok((false, 0)) Ok((false, 0)) Err(";
    assert!(first.starts_with(nothing), "{first}");
    for (how, answers) in &told {
        assert_eq!(answers, first, "{how}");
    }
}

/// Of several logins that let somebody in, each is written down with the sign-in to the app, which goes on
/// while one is left.
#[tokio::test]
async fn a_sign_in_to_an_app_rests_on_every_login_that_let_them_in() {
    let fixture = Fixture::create().await;
    take_both(&fixture).await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (person, now) = (a.member.person, OffsetDateTime::now_utc());
    let other = fixture.database.outside_login(a.organization).await;
    let session = comes(&fixture, person, &[by(a.outside), by(other)], 1).await;
    // At the same moment, or the later one alone would count.
    let at_once = "SET session_replication_role = replica;
        UPDATE session_proofs SET proven_at = date_trunc('second', now())";
    fixture.database.run(at_once).await;
    let app = opens(&fixture, fixture.a.app, person, session).await;
    let still = async || {
        let again = decide_again(store, person, app, now).await.unwrap();
        again.map(|granted| {
            let proofs = granted.proofs().iter().map(|proof| proof.proven);
            proofs.collect::<Vec<_>>()
        })
    };
    let both = still().await.unwrap();
    assert!(both.len() == 2 && both.contains(&by(a.outside)) && both.contains(&by(other)));
    does(
        &fixture,
        a.outside,
        "DELETE FROM outside_logins WHERE id = 'ID'",
    )
    .await;
    assert_eq!(still().await.unwrap(), [by(other)]);
    does(
        &fixture,
        other,
        "DELETE FROM outside_logins WHERE id = 'ID'",
    )
    .await;
    let refused = still().await.unwrap_err();
    assert_eq!(refused.reason, Reason::ProofMissing(Missing::SignIn));
}

/// Refusal R51: a key goes on when the login goes by which its maker came. So it keeps the organization's own
/// logins that stood in the session it was made in, also beside a passkey, and hands them on to a key that is made
/// with it. One of an agent that was let in does the same.
#[tokio::test]
async fn a_key_keeps_the_logins_behind_it() {
    let fixture = Fixture::create().await;
    take_both(&fixture).await;
    let (store, a, now) = (&fixture.store, &fixture.a, OffsetDateTime::now_utc());
    let other = fixture.database.outside_login(a.organization).await;
    let admin = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{}', '{}')",
        a.organization, a.shared.membership, a.roles.admin
    );
    fixture.database.run(admin).await;
    let new_key = |agent: String, hash| NewKey {
        agent,
        role: Some(Role::Admin),
        read_only: false,
        apps: None,
        expires_at: now + time::Duration::DAY,
        may_end_sooner: false,
        hash,
    };
    let behind = async |hash: [u8; 32]| {
        let key = store.key_row(hash).await.unwrap().unwrap().id;
        let logins = format!(
            "SELECT coalesce(string_agg(l::text, ' ' ORDER BY l), '')
            FROM keys, unnest(outside_logins) l WHERE keys.id = '{key}'"
        );
        fixture.database.value(logins).await
    };
    let ask = |asks: bool| format!("UPDATE organizations SET agents_need_approval = {asks}");
    fixture.database.run(ask(false)).await;
    let mut both = [a.outside.id.to_string(), other.id.to_string()];
    both.sort();
    let (elsewhere, person) = (by(fixture.b.outside), a.shared.person);
    for (number, shows, expected) in [
        (1, vec![PASSKEY], String::new()),
        (2, vec![elsewhere, PASSKEY], String::new()),
        (
            3,
            vec![elsewhere, by(a.outside), PASSKEY],
            a.outside.id.to_string(),
        ),
        (4, vec![PASSKEY, by(other), by(a.outside)], both.join(" ")),
    ] {
        let session = comes(&fixture, person, &shows, number).await;
        let acting = decide_inside(store, person, a.organization, session, now).await;
        let acting = acting.unwrap().unwrap();
        let made = new_key(format!("agent-{number}"), [number; 32]);
        store.add_key(&acting, &made, None, now).await.unwrap();
        assert_eq!(behind([number; 32]).await, expected, "{shows:?}");

        let let_in = NewAgentSignIn {
            agent: "claude".to_owned(),
            role: Role::Admin,
            read_only: false,
            client_id: "https://agent.example.com/".to_owned(),
            redirect_address: "http://127.0.0.1/".to_owned(),
            code_challenge: "c".repeat(43),
            code: [number + 10; 32],
            key: [number + 20; 32],
            ends: Vec::new(),
        };
        store.let_agent_in(&acting, &let_in, now).await.unwrap();
        assert_eq!(behind([number + 20; 32]).await, expected, "{shows:?}");

        let row = store.key_row([number; 32]).await.unwrap();
        let with_key: Acting = judge_key(row, now).unwrap();
        let mut made = new_key(format!("agent-{number}-more"), [number + 30; 32]);
        made.may_end_sooner = true;
        store.add_key(&with_key, &made, None, now).await.unwrap();
        assert_eq!(behind([number + 30; 32]).await, expected, "{shows:?}");
    }

    // Whoever says yes to one stands behind it too: here by the other login, with a key whose maker came by one.
    fixture.database.run(ask(true)).await;
    let row = store.key_row([3; 32]).await.unwrap();
    let with_key = judge_key(row, now).unwrap();
    let mut made = new_key("agent-allowed".to_owned(), [40; 32]);
    made.may_end_sooner = true;
    let asked = waits(store.add_key(&with_key, &made, None, now).await);
    let question = to_ask(asked.clone());
    let approval = store.ask(&with_key, &question, now).await.unwrap().id;
    let session = comes(&fixture, a.admin.person, &[by(other), PASSKEY], 41).await;
    let says_yes = decide_inside(store, a.admin.person, a.organization, session, now).await;
    let yes = Yes {
        approval,
        by: says_yes.unwrap().unwrap(),
        seen: asked.seen,
    };
    let allowed = store.with_yes(yes);
    allowed.add_key(&with_key, &made, None, now).await.unwrap();
    assert_eq!(behind([40; 32]).await, both.join(" "));

    // One that is made at the machine itself has nobody behind it.
    let _ = agent(store, a, "agent-of-operator", [9; 32]).await;
    assert_eq!(behind([9; 32]).await, "");

    // What stood there is still known when the login is gone, or it could not be asked for then.
    let remove = "DELETE FROM outside_logins WHERE id = 'ID'";
    does(&fixture, a.outside, remove).await;
    assert_eq!(behind([4; 32]).await, both.join(" "));
}

/// Refusal R51: whoever turns a login off looks at the keys that it stands behind, and ends them. So none is
/// made after that by somebody who was let in by it just before and waited meanwhile.
#[tokio::test]
async fn nobody_makes_a_key_with_a_login_that_went_meanwhile() {
    const TOTP: Proven = Proven::SecondStep(SecondStep::Totp);
    const PASSWORD: Proven = Proven::SignIn(SignedInBy::Password);
    let fixture = Fixture::create().await;
    take_both(&fixture).await;
    let (store, a, now) = (&fixture.store, &fixture.a, OffsetDateTime::now_utc());
    let (person, login, elsewhere) = (a.shared.person, by(a.outside), by(fixture.b.outside));
    let admin = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{}', '{}')",
        a.organization, a.shared.membership, a.roles.admin
    );
    fixture.database.run(admin).await;
    let off = format!(
        "UPDATE hallkeep.outside_logins SET disabled_at = now() WHERE id = '{}'",
        a.outside.id
    );
    let cases = [
        (vec![login], "nothing", true),
        (vec![login], "login off", false),
        (vec![login, PASSKEY], "login off", true),
        (vec![login], "signed out", false),
        // What is left of these lets nobody in here.
        (vec![login, elsewhere], "login off", false),
        (vec![login, TOTP], "login off", false),
        (vec![login, PASSWORD], "login off", false),
    ];
    let mut number = 0;
    for (shows, how, is_made) in &cases {
        for makes in ["an agent", "a key that reads", "an auditor's key"] {
            number += 1;
            let what = format!("{shows:?}, {how}: {makes}");
            let on = "UPDATE outside_logins SET disabled_at = NULL";
            fixture.database.run(on).await;
            let login = fixture
                .database
                .outside_login_now(a.organization, a.outside.id);
            let login = by(login.await);
            let shows: Vec<_> = shows
                .iter()
                .map(|one| if *one == by(a.outside) { login } else { *one })
                .collect();
            let session = comes(&fixture, person, &shows, number).await;
            let acting = decide_inside(store, person, a.organization, session, now).await;
            let acting = acting.unwrap().unwrap();

            // Somebody else changes something here, and is not done yet.
            let mut other = fixture.database.superuser().await;
            let does = match *how {
                "login off" => off.clone(),
                "signed out" => format!(
                    "UPDATE hallkeep.sessions SET revoked_at = now() WHERE id = '{}'",
                    session.as_uuid()
                ),
                _ => String::new(),
            };
            let holds = format!(
                "BEGIN; SELECT FROM hallkeep.organizations WHERE id = '{}' FOR NO KEY UPDATE; {does}",
                a.organization
            );
            other.execute(AssertSqlSafe(holds)).await.unwrap();
            let hash = [number + 100; 32];
            let making = async {
                if makes == "an agent" {
                    let let_in = NewAgentSignIn {
                        agent: format!("agent-{number}"),
                        role: Role::Admin,
                        read_only: true,
                        client_id: "https://agent.example.com/".to_owned(),
                        redirect_address: "http://127.0.0.1/".to_owned(),
                        code_challenge: "c".repeat(43),
                        code: [number; 32],
                        key: hash,
                        ends: Vec::new(),
                    };
                    return store.let_agent_in(&acting, &let_in, now).await.map(drop);
                }
                let reads = makes == "a key that reads";
                let new = NewKey {
                    agent: format!("agent-{number}"),
                    role: Some(if reads { Role::Admin } else { Role::Auditor }),
                    read_only: reads,
                    apps: None,
                    expires_at: now + time::Duration::DAY,
                    may_end_sooner: false,
                    hash,
                };
                store.add_key(&acting, &new, None, now).await.map(drop)
            };
            let (made, ()) = tokio::join!(making, async {
                fixture.database.until_one_waits().await;
                other.execute("COMMIT").await.unwrap();
            });
            fixture.database.keep(other).await;
            let expected = if *is_made {
                Ok(())
            } else {
                Err(NotAllowed::Permission.into())
            };
            assert_eq!(made, expected, "{what}");
            let there = store.key_row(hash).await.unwrap();
            assert_eq!(there.is_some(), *is_made, "{what}");
        }
    }
}
