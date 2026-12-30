//! Tests that a login of an app's maker says something to a customer that takes it, and to nobody else (refusals R51
//! and R60).

use hallkeep_core::{
    AppId, AppSessionId, Customers, Decision, Failure, KnownServer, Means, MeansChange, Missing,
    NotAllowed, OnlyOutside, OrganizationFailure, Organizations, OutsideButton, OutsideLogins,
    OutsidePeople, Proven, Reason, Risk, Role, RulesChange, SessionId, Sessions, SignInRefusal,
    SignedInBy, SignsUpTo, ToCustomers, UnknownAccount, WhoSignsUp, WhoseLogins, decide_access,
    decide_again, decide_fully_signed_in,
};
use sqlx::AssertSqlSafe;

use super::*;
use crate::approvals::waits;
use crate::customers::tests::{opens_to, shown, signs};
use crate::error::Error;
use crate::manage::tests::{agent, inside};
use crate::only_outside::tests as only_outside;
use crate::testing::{Fixture, Member};

const BROWSER: [u8; 32] = [7; 32];
const TAKES: &str = r#"UPDATE organizations SET rules = '{"methods":["passkey","outside_login_of_app"],"second_step":false}'"#;

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn account(subject: &str) -> OutsideAccount {
    OutsideAccount {
        issuer: "https://accounts.google.com".to_owned(),
        subject: subject.to_owned(),
        by_saml: false,
        signed_by: None,
    }
}

/// The app of organization A, on the way to it through any customer.
fn at(fixture: &Fixture) -> AtApp {
    AtApp {
        app: fixture.a.app,
        named: None,
    }
}

fn to(open: bool) -> ToCustomers<'static> {
    if open {
        ToCustomers::Open(&[KnownServer::Google, KnownServer::GitHub])
    } else {
        ToCustomers::Closed
    }
}

async fn opens(fixture: &Fixture, login: OutsideLogin, open: bool) -> Result<OutsideLoginSettings> {
    let a = &fixture.a;
    let by = inside(&fixture.store, a, &a.admin).await;
    let app = Ref::Id(a.app);
    fixture
        .store
        .open_to_customers(&by, login.id, &app, to(open))
        .await
}

/// Organization B is a customer of A's app and takes A's login, as everybody here does.
async fn place() -> Fixture {
    let fixture = Fixture::create().await;
    let (a, b) = (&fixture.a, &fixture.b);
    fixture
        .open_app(a.app, a.organization, b.organization)
        .await;
    let made = format!(
        "SET session_replication_role = replica;
        UPDATE app_organizations SET made_for_app = true, owner_title = 'A', served_name = 'b', served_title = 'B'
            WHERE app_id = '{0}' AND served_organization_id = '{1}';
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), organization_id, '{0}', id FROM memberships WHERE organization_id = '{1}'",
        a.app, b.organization
    );
    fixture.database.run(made).await;
    fixture.database.run(TAKES).await;
    opens(&fixture, a.outside, true).await.unwrap();
    fixture
}

/// This part's share of the changes that [`crate::changes`] makes.
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (login, app) = (walk.side.outside.id, Ref::Id(walk.side.app));
    // Nobody opens one that is off.
    let is_on = "SELECT count(*) FROM outside_logins WHERE disabled_at IS NULL";
    let is_on = walk.fixture.database.value(is_on).await != "0";
    for (name, open) in [
        ("open_to_customers off", false),
        ("open_to_customers", true),
    ] {
        if open && !is_on {
            continue;
        }
        let done = walk
            .store
            .open_to_customers(walk.by, login, &app, to(open))
            .await;
        walk.did(name, done).await;
    }
}

async fn came(store: &Store, login: OutsideLogin) -> UnknownAccount {
    let unknown = UnknownAccount {
        id: Uuid::now_v7(),
        browser: BROWSER,
        login,
        sealed: b"sealed".to_vec(),
    };
    let kept = store.keep_unknown_account(&unknown, None, now()).await;
    kept.unwrap();
    unknown
}

async fn connects(fixture: &Fixture, member: &Member, subject: &str) -> Connected {
    let unknown = came(&fixture.store, fixture.a.outside).await;
    connects_this(fixture, member, &unknown, subject).await
}

async fn connects_this(
    fixture: &Fixture,
    member: &Member,
    unknown: &UnknownAccount,
    subject: &str,
) -> Connected {
    let store = &fixture.store;
    let by = decide_fully_signed_in(store, member.person, member.session, now()).await;
    let by = by.unwrap().unwrap();
    let new = ByAccount {
        unknown,
        account: &account(subject),
        address: Some("robin@example.com"),
    };
    let done = store.connect_at_customer(&by, new, at(fixture), now());
    done.await.unwrap()
}

/// Whose account it is, and at which customer it gets them in.
async fn whose(
    fixture: &Fixture,
    at: AtApp,
    subject: &str,
) -> Option<(PersonId, Option<OrganizationId>)> {
    let (login, account) = (fixture.a.outside, account(subject));
    let known = fixture.store.person_at_app(login, &account, at, now());
    let known = known.await.unwrap()?;
    let takes = known.takes.inspect(|taken| {
        assert_eq!(taken.taken_from(), Some(KnownServer::Google));
        assert_eq!((taken.id, taken.edition), (login.id, login.edition));
    });
    Some((known.person, takes.map(|taken| taken.organization())))
}

fn by(login: OutsideLogin) -> SignedInBy {
    SignedInBy::OutsideLogin(login)
}

async fn may_open(
    fixture: &Fixture,
    person: PersonId,
    session: SessionId,
    through: OrganizationId,
) -> std::result::Result<(), Reason> {
    let app = fixture.a.app;
    let decided = decide_access(&fixture.store, person, app, Some(through), session, now()).await;
    match decided.unwrap() {
        Decision::Granted(granted) => {
            assert_eq!(granted.place().organization, through);
            Ok(())
        }
        Decision::Refused(refused) => Err(refused.reason),
        other => panic!("{other:?}"),
    }
}

async fn app_opens(
    fixture: &Fixture,
    person: PersonId,
    session: SessionId,
    through: OrganizationId,
) -> AppSessionId {
    let (store, app) = (&fixture.store, fixture.a.app);
    let decided = decide_access(store, person, app, Some(through), session, now()).await;
    let Decision::Granted(granted) = &decided.unwrap() else {
        panic!("they may not open it");
    };
    let started = store.as_person(person, |mut tx| async move {
        let started = tx.start_app_session(granted).await?;
        Ok((tx, started))
    });
    started.await.unwrap().unwrap().0
}

/// Refusals R51 and R60: a customer's people come in by it at that customer, for as long as the login stands as it was,
/// is open to the app's customers, and the customer takes it in its own rules.
#[tokio::test]
async fn a_taken_login_goes_with_everything_that_it_rests_on() {
    const ENDS: [(&str, &str); 6] = [
        (
            "the login is turned off",
            "UPDATE outside_logins SET disabled_at = now() WHERE id = 'ID'",
        ),
        (
            "the login is changed",
            "UPDATE outside_logins SET created_at = now() + interval '1 second' WHERE id = 'ID'",
        ),
        (
            "the login is removed",
            "DELETE FROM outside_logins WHERE id = 'ID'",
        ),
        (
            "it is closed to them",
            "DELETE FROM customer_logins WHERE login_id = 'ID'",
        ),
        (
            "it is a customer no more",
            "DELETE FROM app_organizations WHERE made_for_app",
        ),
        (
            "the customer takes it no more",
            r#"UPDATE organizations SET rules = '{"methods":["passkey","outside_login"],"second_step":false}'"#,
        ),
    ];
    for (how, what) in ENDS {
        let fixture = place().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let person = b.member.person;
        assert_eq!(whose(&fixture, at(&fixture), "0042").await, None);
        assert_eq!(connects(&fixture, &b.member, "0042").await, Connected::Done);
        let known = Some((person, Some(b.organization)));
        assert_eq!(whose(&fixture, at(&fixture), "0042").await, known);

        let taken = a.outside.taken(KnownServer::Google, b.organization);
        let started = store.start_session(person, by(taken), [1; 32], now()).await;
        let session = started.unwrap().unwrap();
        let found = store.session([1; 32], now()).await.unwrap().unwrap();
        assert_eq!(found.proofs[0].proven, Proven::SignIn(by(taken)));
        assert_eq!(
            may_open(&fixture, person, session, b.organization).await,
            Ok(())
        );
        let app = app_opens(&fixture, person, session, b.organization).await;
        let token = async || decide_again(store, person, app, now()).await.unwrap();
        assert!(token().await.is_ok());

        let waits = came(store, a.outside).await;
        fixture
            .database
            .run(what.replace("ID", &a.outside.id.to_string()))
            .await;
        let refused = may_open(&fixture, person, session, b.organization).await;
        assert!(refused.is_err(), "{how}");
        assert!(token().await.is_err(), "{how}");
        let still = whose(&fixture, at(&fixture), "0042").await;
        assert_eq!(still.and_then(|(_, at)| at), None, "{how}");
        if !how.starts_with("the customer") {
            // The row is gone as well, or what it says counts for nothing.
            assert_eq!(store.session([1; 32], now()).await.unwrap(), None, "{how}");
            let again = store.start_session(person, by(taken), [2; 32], now()).await;
            assert_eq!(
                again.unwrap(),
                Err(SignInRefusal::OutsideLoginChanged),
                "{how}"
            );
        }
        let more = connects_this(&fixture, &b.admin, &waits, "0043").await;
        assert_eq!(more, Connected::NotAMember, "{how}");
    }
}

/// Refusal R51: what it proves counts at the customer that took it, for somebody who belongs to several. It is
/// neither the maker's own login nor one of another customer, whatever is written beside its id.
#[tokio::test]
async fn it_says_nothing_at_another_organization() {
    let fixture = place().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let person = fixture.shared;
    let google = KnownServer::Google;
    // They belong to the maker's as well, which has the login itself and takes the method besides.
    let taken = a.outside.taken(google, b.organization);
    let session = store.start_session(person, by(taken), [1; 32], now()).await;
    let session = session.unwrap().unwrap();
    assert_eq!(
        may_open(&fixture, person, session, b.organization).await,
        Ok(())
    );
    let at_a = may_open(&fixture, person, session, a.organization).await;
    assert_eq!(at_a, Err(Reason::ProofMissing(Missing::AnotherWay)));

    let wrong = [
        (
            "the maker is no customer",
            a.outside.taken(google, a.organization),
        ),
        (
            "another server",
            a.outside.taken(KnownServer::GitHub, b.organization),
        ),
        (
            "a login that is not open",
            b.outside.taken(google, b.organization),
        ),
        (
            "as the customer's own",
            OutsideLogin::of(b.organization, a.outside.id, a.outside.edition),
        ),
        (
            "another edition",
            OutsideLogin::of(a.organization, a.outside.id, Uuid::now_v7())
                .taken(google, b.organization),
        ),
    ];
    for (how, login) in wrong {
        let came = store.start_session(person, by(login), [2; 32], now()).await;
        assert_eq!(
            came.unwrap(),
            Err(SignInRefusal::OutsideLoginChanged),
            "{how}"
        );
        let more = store
            .step_up(person, session, Proven::SignIn(by(login)), [3; 32], now())
            .await;
        assert_eq!(more.unwrap(), None, "{how}");
    }
    // Nor in an app that is open, once that says it was opened through an organization that is no customer.
    let app = app_opens(&fixture, person, session, b.organization).await;
    let proven = async || {
        let row = store.as_person(person, |mut tx| async move {
            let row = tx.app_session_row(app).await?;
            Ok((tx, row))
        });
        row.await.unwrap().unwrap().1.methods
    };
    assert_eq!(proven().await, [Proven::SignIn(by(taken))]);
    let elsewhere = format!(
        "SET session_replication_role = replica;
        UPDATE app_sessions SET organization_id = gen_random_uuid() WHERE id = '{app}'"
    );
    fixture.database.run(elsewhere).await;
    assert_eq!(proven().await, []);
    // The wall says so too, to a row that is written past the program's words.
    for (from, of) in [
        ("NULL", b.organization),
        ("'github'", b.organization),
        ("'google'", a.organization),
    ] {
        let sql = format!(
            "INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
                outside_login_id, outside_edition, taken_from)
            VALUES (gen_random_uuid(), '{}', '{}', 'outside_login', '{of}', now(), '{}', '{}', {from})",
            session.as_uuid(), person.as_uuid(),
            a.outside.id, a.outside.edition
        );
        let sql = &sql;
        let done = store.as_person(person, |mut tx| async move {
            sqlx::query(AssertSqlSafe(sql.clone()))
                .execute(tx.connection())
                .await?;
            Ok((tx, ()))
        });
        assert!(done.await.is_err(), "{from} {of}");
    }
}

/// Refusal R60: nobody opens a login whose address was typed, one that is off, or one to an app that is not theirs.
#[tokio::test]
async fn only_google_and_github_are_opened_and_only_when_on() {
    let fixture = Fixture::create().await;
    fixture.database.run("DELETE FROM customer_logins").await;
    let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
    let by = inside(store, a, &a.admin).await;
    let failed = |why: OutsideLoginFailure| Err::<(), _>(why.into());
    let open = async |login: OutsideLoginId, app: AppId| {
        let app = Ref::Id(app);
        let done = store.open_to_customers(&by, login, &app, to(true));
        done.await.map(drop)
    };
    let typed = OutsideLoginId::new();
    database
        .run(format!(
            "INSERT INTO outside_logins (id, organization_id, kind, title, issuer)
            VALUES ('{typed}', '{0}', 'open_id', 'Work', 'https://login.example.com');
            INSERT INTO outside_logins (id, organization_id, kind, title, disabled_at)
            VALUES (uuidv7(), '{0}', 'github', 'Off', now())",
            a.organization
        ))
        .await;
    assert_eq!(
        open(typed, a.app).await,
        failed(OutsideLoginFailure::NotForCustomers)
    );
    let saml = format!(
        "SELECT id FROM outside_logins WHERE by_saml AND organization_id = '{}'",
        a.organization
    );
    let saml = database.value(saml).await.parse().unwrap();
    assert_eq!(
        open(saml, a.app).await,
        failed(OutsideLoginFailure::NotForCustomers)
    );
    let off = format!(
        "SELECT id FROM outside_logins WHERE title = 'Off' AND organization_id = '{}'",
        a.organization
    );
    let off = database.value(off).await.parse().unwrap();
    assert_eq!(open(off, a.app).await, failed(OutsideLoginFailure::IsOff));
    assert_eq!(
        open(b.outside.id, a.app).await,
        failed(OutsideLoginFailure::NotThere)
    );
    assert!(open(a.outside.id, b.app).await.is_err());
    // Which way each server goes with a code for another address has to be known: of these two it is not yet.
    let app = Ref::Id(a.app);
    for tried in [KnownServer::TRIED, &[KnownServer::GitHub]] {
        let to = ToCustomers::Open(tried);
        let done = store.open_to_customers(&by, a.outside.id, &app, to).await;
        assert_eq!(done.map(drop), failed(OutsideLoginFailure::KindNotTried));
    }
    // Nor past the program: the kind is the login's own.
    let (login, here, app) = (typed, a.organization, a.app);
    let past = store.in_organization(here, |mut tx| async move {
        sqlx::query("INSERT INTO customer_logins (organization_id, app_id, login_id, kind) VALUES ($1, $2, $3, 'google')")
            .bind(here.as_uuid())
            .bind(app.as_uuid())
            .bind(login.as_uuid())
            .execute(tx.connection())
            .await?;
        Ok((tx, ()))
    });
    assert!(past.await.is_err());

    // Twice is once, in the log too.
    for open in [true, true, false, false] {
        let set = opens(&fixture, a.outside, open).await.unwrap();
        assert_eq!(
            set.customers_of
                .iter()
                .map(|app| app.id)
                .collect::<Vec<_>>(),
            if open { vec![a.app] } else { vec![] }
        );
    }
    let kinds = "SELECT string_agg(kind, ' ' ORDER BY id) FROM audit_log WHERE kind IN ('outside_login_opened', 'outside_login_closed')";
    assert_eq!(
        database.value(kinds).await,
        "outside_login_opened outside_login_closed"
    );
}

/// Whoever removes a login is told first that what the customers' people connected goes with it, and not whether there
/// is any.
#[tokio::test]
async fn one_that_is_open_to_customers_is_not_removed() {
    let fixture = place().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    fixture
        .database
        .run("DELETE FROM outside_people; DELETE FROM taken_accounts")
        .await;
    let by = inside(store, a, &a.admin).await;
    let remove = async || store.remove_outside_login(&by, a.outside.id, None).await;
    let off = async || {
        let off = store.turn_off_outside_login(&by, a.outside.id, &[], now());
        off.await.unwrap()
    };
    off().await;
    let open = Err(OutsideLoginFailure::IsOpen.into());
    assert_eq!(remove().await, open, "nobody is connected");
    fixture
        .database
        .run("UPDATE outside_logins SET disabled_at = NULL")
        .await;
    let edition = fixture.database.value(format!(
        "SELECT edition FROM outside_editions WHERE login_id = '{}'",
        a.outside.id
    ));
    let login = OutsideLogin::of(a.organization, a.outside.id, edition.await.parse().unwrap());
    let unknown = came(store, login).await;
    assert_eq!(
        connects_this(&fixture, &b.member, &unknown, "0042").await,
        Connected::Done
    );
    off().await;
    assert_eq!(remove().await, open, "somebody is connected");
    let there = "SELECT count(*) FROM taken_accounts";
    assert_eq!(fixture.database.value(there).await, "1");
    opens(&fixture, a.outside, false).await.unwrap();
    // Closed, it says nothing any more of what is still there. So an agent waits, and whoever says yes reads that.
    // Also where agents need no yes.
    let alone = "UPDATE organizations SET agents_need_approval = false";
    fixture.database.run(alone).await;
    let agent = agent(store, a, "robot", [91; 32]).await.0;
    let removed = store.remove_outside_login(&agent, a.outside.id, None).await;
    assert_eq!(waits(removed).risks, [Risk::LosesForGood].into());
    assert_eq!(fixture.database.value(there).await, "1");
    assert_eq!(remove().await, Ok(()));
    assert_eq!(fixture.database.value(there).await, "0");
}

/// Refusal R60: an account is one person's at all customers of the app together, also after they took it off. What
/// they left is not another's to come by.
#[tokio::test]
async fn an_account_is_one_persons_at_all_customers() {
    let fixture = place().await;
    let (store, b) = (&fixture.store, &fixture.b);
    assert_eq!(connects(&fixture, &b.member, "0042").await, Connected::Done);
    assert_eq!(
        connects(&fixture, &b.admin, "0042").await,
        Connected::SomebodyElses
    );
    let robin = Some((b.member.person, Some(b.organization)));
    assert_eq!(whose(&fixture, at(&fixture), "0042").await, robin);
    // Through a customer that they do not belong to, they are known and not let in.
    let elsewhere = AtApp {
        named: Some(OrganizationId::new()),
        ..at(&fixture)
    };
    assert_eq!(
        whose(&fixture, elsewhere, "0042").await,
        Some((b.member.person, None))
    );
    // Not for whoever has set the login up, and not at an app that it is not open to.
    let of_maker = store
        .person_of_account(fixture.a.outside, &account("0042"), now())
        .await;
    assert_eq!(of_maker, Ok(None));
    let another = AtApp {
        app: b.app,
        named: None,
    };
    assert_eq!(
        whose(&fixture, another, "0042").await,
        Some((b.member.person, None))
    );

    let full = decide_fully_signed_in(store, b.member.person, b.member.session, now()).await;
    let full = full.unwrap().unwrap();
    let own = store.own_accounts(b.member.person).await.unwrap();
    let one = own.iter().find(|one| one.subject == "0042").unwrap();
    assert_eq!(
        (one.login.name.as_str(), one.lets_in, &one.address),
        ("Google", true, &None)
    );
    let off = MeansChange::TakeAccountOff { id: one.id };
    store.change_means(&full, &off, now()).await.unwrap();
    assert_eq!(whose(&fixture, at(&fixture), "0042").await, None);
    assert_eq!(
        connects(&fixture, &b.admin, "0042").await,
        Connected::SomebodyElses
    );
    assert_eq!(whose(&fixture, at(&fixture), "0042").await, None);
}

/// Refusal R60: whoever was ended at the customer is known by their account and gets in nowhere by it, and connects no
/// other.
#[tokio::test]
async fn an_account_lets_nobody_in_who_was_ended_at_the_customer() {
    let fixture = place().await;
    let (a, b) = (&fixture.a, &fixture.b);
    let person = b.member.person;
    connects(&fixture, &b.member, "0042").await;
    let ended = format!(
        "SET session_replication_role = replica;
        UPDATE memberships SET ended_at = now() WHERE person_id = '{}'",
        person.as_uuid()
    );
    fixture.database.run(ended).await;
    let known = Some((person, None));
    for named in [None, Some(b.organization)] {
        let at = AtApp { app: a.app, named };
        assert_eq!(whose(&fixture, at, "0042").await, known);
        let none = fixture.store.customer_of(person, a.outside, at).await;
        assert_eq!(none, Ok(None));
    }
    let more = connects(&fixture, &b.member, "0043").await;
    assert_eq!(more, Connected::NotAMember);
}

/// Refusal R60: past the program's words too, an organization that the app was only opened to sees no login of its
/// maker's, and nobody writes an account down where the login says nothing.
#[tokio::test]
async fn the_walls_keep_a_login_to_the_customers() {
    let fixture = place().await;
    let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
    let sees = async || {
        let sees = store.in_organization(b.organization, |mut tx| async move {
            let seen = "SELECT count(*) FROM customer_logins WHERE login_id = $1";
            let seen = sqlx::query_scalar::<_, i64>(seen).bind(a.outside.id.as_uuid());
            let seen = seen.fetch_one(tx.connection()).await?;
            Ok((tx, seen))
        });
        sees.await.unwrap()
    };
    let person = b.member.person;
    let writes = async |login: OutsideLogin, kind: &str, at: OrganizationId, subject: &str| {
        let sql = &format!(
            "INSERT INTO taken_accounts (id, organization_id, person_id, login_id, kind, subject, connected_at)
            VALUES (gen_random_uuid(), '{at}', '{}', '{}', '{kind}', '{subject}', now())",
            person.as_uuid(),
            login.id
        );
        let done = store.as_person(person, |mut tx| async move {
            sqlx::query(AssertSqlSafe(sql.clone()))
                .execute(tx.connection())
                .await?;
            Ok((tx, ()))
        });
        done.await.is_ok()
    };
    assert_eq!(sees().await, 1);
    assert!(writes(a.outside, "google", b.organization, "1").await);
    assert!(!writes(a.outside, "github", b.organization, "2").await);
    // On, theirs, and not one that anybody opened.
    assert!(!writes(b.outside, "google", b.organization, "3").await);
    let opened =
        "SET session_replication_role = replica; UPDATE app_organizations SET made_for_app = false";
    database.run(opened).await;
    assert_eq!(sees().await, 0);
    assert!(!writes(a.outside, "google", b.organization, "4").await);
}

/// Refusals R57 and R60: whoever signs up brings the account with them, or nothing of them is kept.
#[tokio::test]
async fn an_account_comes_in_with_somebody_new_or_not_at_all() {
    let fixture = place().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let to = SignsUpTo::Customer(b.organization);
    opens_to(&fixture, a.app, &to).await;
    let signs_up = async |unknown: &UnknownAccount, subject: &str, address: &str| {
        let (person, account) = (PersonId::new(), account(subject));
        let who = WhoSignsUp::New {
            person,
            means: None,
            shown: shown(store, a.app, address).await,
            account: Some(ByAccount {
                unknown,
                account: &account,
                address: Some("robin@example.net"),
            }),
        };
        (
            person,
            store.sign_up(&signs(a.app, &to, who), now()).await.unwrap(),
        )
    };
    let is_there = async |person: PersonId| {
        fixture
            .database
            .value(format!(
                "SELECT count(*) FROM people WHERE id = '{}'",
                person.as_uuid()
            ))
            .await
            == "1"
    };
    let waits = came(store, a.outside).await;
    let (robin, done) = signs_up(&waits, "0042", "robin@example.com").await;
    assert!(matches!(done, SignedUp::Joined(_)), "{done:?}");
    assert_eq!(
        whose(&fixture, at(&fixture), "0042").await,
        Some((robin, Some(b.organization)))
    );

    let other_browser = UnknownAccount {
        browser: [9; 32],
        ..came(store, a.outside).await
    };
    let elses = came(store, a.outside).await;
    let refused = [
        ("used up", &waits, "0043", SignedUp::AccountOver),
        (
            "of another browser",
            &other_browser,
            "0044",
            SignedUp::AccountOver,
        ),
        ("somebody else's", &elses, "0042", SignedUp::AccountTaken),
    ];
    for (number, (how, unknown, subject, why)) in refused.into_iter().enumerate() {
        let (person, done) = signs_up(unknown, subject, &format!("new{number}@example.com")).await;
        assert_eq!(done, why, "{how}");
        assert!(!is_there(person).await, "{how}");
    }
    // The customer takes it no more.
    let last = came(store, a.outside).await;
    fixture
        .database
        .run(r#"UPDATE organizations SET rules = '{"methods":["passkey","email_code"]}'"#)
        .await;
    let (person, done) = signs_up(&last, "0045", "last@example.com").await;
    assert_eq!(done, SignedUp::AccountOver);
    assert!(!is_there(person).await);
}

/// Refusals R19 and R60: a customer has everybody come through a login of its own. The app's login at Google is not that
/// one: whoever came by it does not turn the rule on, is not counted as somebody who gets in, and comes in no more, in a
/// session from before either. Nor is an owner by it one who gets in while the customer's own is away.
#[tokio::test]
async fn an_apps_login_never_stands_in_for_the_customers_own() {
    let fixture = place().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let both = r#"UPDATE memberships SET created_at = now() - interval '30 days';
        UPDATE organizations SET created_at = now() - interval '30 days',
            rules = '{"methods":["passkey","outside_login","outside_login_of_app"],"second_step":false}'"#;
    fixture.database.run(both).await;
    only_outside::make_owner(&fixture, b, &b.admin).await;
    only_outside::make_owner(&fixture, b, &b.shared).await;
    for (member, subject) in [(&b.member, "0042"), (&b.shared, "0043")] {
        let connected = connects(&fixture, member, subject).await;
        assert_eq!(connected, Connected::Done);
    }
    let taken = by(a.outside.taken(KnownServer::Google, b.organization));
    let (own, passkey) = (by(b.outside), SignedInBy::Passkey);
    let before = only_outside::shows(&fixture, &b.member, &[taken]).await;
    let person = b.member.person;
    assert_eq!(
        may_open(&fixture, person, before, b.organization).await,
        Ok(())
    );
    let app = app_opens(&fixture, person, before, b.organization).await;

    let alone = only_outside::only(&[&b.admin]);
    let owner = only_outside::inside(&fixture, b, &b.admin, &[taken, passkey]).await;
    let said = only_outside::sets(&fixture, &owner, &alone).await;
    assert_eq!(said, only_outside::refused(OnlyOutside::ComeByItFirst));

    // The admin alone ever came by the customer's own, and the two others have the account at Google.
    let others = format!(
        "DELETE FROM outside_people WHERE person_id <> '{}'",
        b.admin.person.as_uuid()
    );
    fixture.database.run(others).await;
    let owner = only_outside::inside(&fixture, b, &b.admin, &[own, passkey]).await;
    let touches = store.weigh_rules(&owner, None, &alone, now()).await;
    let then = touches.unwrap().then;
    assert_eq!((then.ready, then.no_way), (1, 2));

    // It goes with every other way, and does not come back beside it.
    let is = only_outside::sets(&fixture, &owner, &alone).await.unwrap();
    assert_eq!(is.methods, [Method::OutsideLogin].into());
    let only_it = Reason::ProofMissing(Missing::Method([Method::OutsideLogin].into()));
    let after = only_outside::shows(&fixture, &b.member, &[taken]).await;
    for session in [before, after] {
        let refused = may_open(&fixture, person, session, b.organization).await;
        assert_eq!(refused, Err(only_it.clone()));
    }
    assert!(
        decide_again(store, person, app, now())
            .await
            .unwrap()
            .is_err()
    );
    let known = whose(&fixture, at(&fixture), "0042").await;
    assert_eq!(known, Some((person, None)));
    let of = WhoseLogins::Organization(b.organization);
    let shown = store.outside_buttons(of).await.unwrap();
    assert!(
        shown.iter().all(|one| one.for_customers.is_none()),
        "{shown:?}"
    );
    let beside = RulesChange {
        methods: Some([Method::OutsideLogin, Method::OutsideLoginOfApp].into()),
        ..RulesChange::default()
    };
    let shut_out = Err(Failure::Organization(OrganizationFailure::RulesShutOutOwners).into());
    let owner = only_outside::inside(&fixture, b, &b.admin, &[own, passkey]).await;
    assert_eq!(
        only_outside::sets(&fixture, &owner, &beside).await,
        shut_out
    );

    // The other owner is named too, has the account at Google and no passkey: the one who has stays.
    let two = only_outside::only(&[&b.admin, &b.shared]);
    only_outside::sets(&fixture, &owner, &two).await.unwrap();
    let gone = format!(
        "DELETE FROM passkeys WHERE person_id = '{}'",
        b.shared.person.as_uuid()
    );
    fixture.database.run(gone).await;
    let operator = only_outside::whoever_runs_it(b);
    let role = store
        .take_role(&operator, b.admin.membership, Role::Owner)
        .await;
    assert_eq!(
        role.map(drop),
        Err(Error::NotAllowed(NotAllowed::LastOwner))
    );

    // The customer's own goes, and the rule with it, though the app's is open still.
    let off = store.turn_off_outside_login(&owner, b.outside.id, &[], now());
    assert!(!off.await.unwrap().on);
    let is = store.sign_in_rules(&operator).await.unwrap().rules;
    assert_eq!(is, Rules::default());
    let open = "SELECT (count(*) > 0)::text FROM customer_logins";
    assert_eq!(fixture.database.value(open).await, "true");

    // Nor is it left as the only way where there is no owner whom that would shut out.
    fixture.database.run("DELETE FROM membership_roles").await;
    let of_app = RulesChange {
        methods: Some([Method::OutsideLoginOfApp].into()),
        ..RulesChange::default()
    };
    for change in [&beside, &of_app] {
        assert_eq!(
            only_outside::sets(&fixture, &operator, change).await,
            shut_out
        );
    }
}

/// A customer that is made while a login is open begins with rules that take it, and shows its button. Nobody else
/// does.
#[tokio::test]
async fn the_button_is_there_for_the_customers_alone() {
    let fixture = place().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let buttons = async |of: WhoseLogins| {
        let shown: Vec<OutsideButton> = store.outside_buttons(of).await.unwrap();
        let google = shown.into_iter().filter(|one| one.login == a.outside.id);
        google.map(|one| one.for_customers).collect::<Vec<_>>()
    };
    let google = Some(KnownServer::Google);
    assert_eq!(buttons(WhoseLogins::App(a.app)).await, [google]);
    assert_eq!(
        buttons(WhoseLogins::Organization(b.organization)).await,
        [google]
    );
    // To its own people it is what they call it.
    assert_eq!(
        buttons(WhoseLogins::Organization(a.organization)).await,
        [None]
    );
    assert!(
        store
            .customer_takes(b.organization, a.outside)
            .await
            .unwrap()
    );

    fixture
        .database
        .run(r#"UPDATE organizations SET rules = '{"methods":["passkey"]}'"#)
        .await;
    assert_eq!(buttons(WhoseLogins::Organization(b.organization)).await, []);
    assert!(
        !store
            .customer_takes(b.organization, a.outside)
            .await
            .unwrap()
    );

    let made = async |number: u8| {
        let id = OrganizationId::new();
        let new = crate::customers::tests::customer(a.app, number);
        let by = inside(store, a, &a.admin).await;
        store
            .make_customer(&by, &hallkeep_core::NewCustomer { id, ..new }, None, now())
            .await
            .unwrap();
        store.customer_takes(id, a.outside).await.unwrap()
    };
    assert!(made(201).await);
    opens(&fixture, a.outside, false).await.unwrap();
    assert!(!made(202).await);
    assert_eq!(buttons(WhoseLogins::App(a.app)).await, [None]);
}
