use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

use hallkeep_core::{
    ApprovalFailure, CustomerRow, Customers, Decision, Failure, Holder, Invitations, KeyStorage,
    Management, NewKey, NotAllowed, Organizations, PersonId, SamlLogins, SignsUpTo, decide_access,
    decide_again, decide_fully_signed_in, decide_inside, decide_key,
};
use sqlx::Executor;
use time::Duration;

use super::*;
use crate::changes::{functions_with, in_all_files};
use crate::error::Error;
use crate::manage::tests::{agent, inside};
use crate::scope::Settings;
use crate::testing::{Fixture, Member, Side, hurried};
use crate::{NoWayBack, Vouched};

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn failure(failure: OrganizationFailure) -> Error {
    failure.into()
}

async fn name_of(fixture: &Fixture, side: &Side) -> String {
    let name = "SELECT name FROM organizations WHERE id = ";
    let name = format!("{name}'{}'", side.organization);
    fixture.database.value(name).await
}

async fn owns(fixture: &Fixture, side: &Side, member: &Member) -> Acting {
    let operator = Acting::operator(side.organization);
    let given = fixture
        .store
        .give_role(&operator, member.membership, Role::Owner);
    given.await.unwrap();
    inside(&fixture.store, side, member).await
}

/// Ends it as whoever runs Hallkeep.
async fn end(fixture: &Fixture, side: &Side) -> EndedOrganization {
    let operator = Acting::operator(side.organization);
    let name = name_of(fixture, side).await;
    let ended = fixture.store.end_organization(&operator, &name);
    ended.await.unwrap()
}

/// It ended so long ago, more than the day for which an offer is kept that was taken back. The upkeep has removed
/// those since.
async fn ended_before(fixture: &Fixture, side: &Side, ago: &str) {
    let sql = format!(
        "SET session_replication_role = replica;
        UPDATE organization_ends SET ended_at = now() - interval '{ago}'
        WHERE organization_id = '{0}' AND taken_back_at IS NULL;
        DELETE FROM offers_taken_back WHERE '{0}' IN (organization_id, served_organization_id)",
        side.organization
    );
    fixture.database.run(sql).await;
}

/// How many rows each table has that say in one of these columns that they are of this organization: those that point
/// to it, and those that hold its id without a key, going by their name.
async fn rows_of(fixture: &Fixture, side: &Side) -> Vec<(String, i64)> {
    let mut superuser = fixture.database.superuser().await;
    let columns: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text FROM information_schema.columns
        WHERE table_schema = 'hallkeep' AND (table_name, column_name) IN (
            SELECT c.relname, a.attname FROM pg_constraint f
            JOIN pg_class c ON c.oid = f.conrelid
            JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = ANY (f.conkey)
            WHERE f.contype = 'f' AND f.confrelid = 'hallkeep.organizations'::regclass
            UNION
            SELECT c.relname, a.attname FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid
            WHERE c.relkind = 'r' AND a.attname LIKE '%organization_id' AND NOT a.attisdropped)
        ORDER BY 1, 2",
    )
    .fetch_all(&mut superuser)
    .await
    .unwrap();
    let mut found = Vec::new();
    for (table, column) in columns {
        let sql = format!("SELECT count(*) FROM hallkeep.{table} WHERE {column} = $1");
        let count: i64 = sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(side.organization.as_uuid())
            .fetch_one(&mut superuser)
            .await
            .unwrap();
        found.push((format!("{table}.{column}"), count));
    }
    found
}

/// Refusal: an admin, a member, an agent with whatever role, and an owner whose sign-in is long ago end nothing, and
/// neither does whoever names another one.
#[tokio::test]
async fn only_an_owner_who_is_there_ends_an_organization_or_whoever_runs_hallkeep() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let name = &name_of(&fixture, a).await;
    let other = &name_of(&fixture, &fixture.b).await;
    let tries = async |by: &Acting, name: &str| store.end_organization(by, name).await;

    let member = inside(store, a, &a.member).await;
    let not = Error::from(NotAllowed::Permission);
    assert_eq!(tries(&member, name).await, Err(not));
    let by_owner = || Err(failure(OrganizationFailure::EndedByOwner));
    let admin = inside(store, a, &a.admin).await;
    assert_eq!(tries(&admin, name).await, by_owner());

    let key = NewKey {
        agent: "owners-agent".to_owned(),
        role: Some(Role::Owner),
        read_only: false,
        apps: None,
        expires_at: now() + Duration::DAY,
        hash: [9; 32],
        may_end_sooner: true,
    };
    let operator = Acting::operator(a.organization);
    store.add_key(&operator, &key, None, now()).await.unwrap();
    let agent = decide_key(store, [9; 32], now()).await.unwrap().unwrap();
    for approval in [true, false] {
        if !approval {
            fixture.agents_need_no_approval().await;
        }
        assert_eq!(tries(&agent, name).await, by_owner());
    }
    let owner = owns(&fixture, a, &a.shared).await;
    let another = || Err(failure(OrganizationFailure::EndsAnother));
    for wrong in [other.as_str(), "", "Organization"] {
        assert_eq!(tries(&owner, wrong).await, another(), "{wrong}");
        assert_eq!(tries(&operator, wrong).await, another(), "{wrong}");
    }
    // It takes a sign-in from the last minutes, as all that is risky.
    let proven = |ago: &str| {
        format!(
            "SET session_replication_role = replica;
            UPDATE session_proofs SET proven_at = now() - interval '{ago}'"
        )
    };
    fixture.database.run(proven("1 hour")).await;
    let again = tries(&owner, name).await;
    let again_first = matches!(
        again,
        Err(Error::Management(Failure::Approval(
            ApprovalFailure::SignInAgain
        )))
    );
    assert!(again_first, "{again:?}");
    assert_eq!(store.ended_organizations().await, Ok(Vec::new()));

    fixture.database.run(proven("0 minutes")).await;
    let ended = tries(&owner, name).await.unwrap();
    assert_eq!(&ended.organization.name, name);
    assert_eq!(ended.organization.id, a.organization);
    assert_eq!(store.ended_organizations().await, Ok(vec![ended]));
    // Not twice.
    assert_eq!(tries(&operator, name).await, Err(Error::Ended));
}

/// Refusal: from that moment nobody gets into it or to an app through it, by any door, and it shows in nothing. The
/// other organization, which some of them belong to as well, notices nothing.
#[tokio::test]
async fn an_organization_that_has_ended_is_shut_at_every_door() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    // Its people have an app of the other one too.
    fixture
        .open_app(b.app, b.organization, a.organization)
        .await;
    let given = format!(
        "SET session_replication_role = replica;
        INSERT INTO access (id, organization_id, app_id, membership_id)
        VALUES (gen_random_uuid(), '{}', '{}', '{}')",
        a.organization, b.app, a.admin.membership
    );
    fixture.database.run(given).await;
    let _ = agent(store, a, "ops", [7; 32]).await;
    let link = "SELECT encode(token_hash, 'hex') FROM invitations WHERE organization_id = ";
    let link = format!("{link}'{}' LIMIT 1", a.organization);
    let link: [u8; 32] = {
        let hex = fixture.database.value(link).await;
        std::array::from_fn(|at| {
            let two = hex.get(at * 2..at * 2 + 2).unwrap();
            u8::from_str_radix(two, 16).unwrap()
        })
    };
    let by = inside(store, a, &a.admin).await;
    let (person, session) = (a.admin.person, a.admin.session);
    let is_in = async |app, through| {
        let decided = decide_access(store, person, app, through, session, now()).await;
        matches!(decided, Ok(Decision::Granted(_)))
    };
    let still_in = async |member: &Member| {
        let decided = decide_again(store, member.person, member.app_session, now()).await;
        matches!(decided, Ok(Ok(_)))
    };
    let shared = &b.shared;
    let inside_b = decide_inside(store, shared.person, b.organization, shared.session, now());
    assert!(matches!(inside_b.await, Ok(Ok(_))));
    assert!(is_in(a.app, None).await);
    assert!(is_in(b.app, None).await);
    assert!(is_in(b.app, Some(a.organization)).await);
    assert!(store.key_row([7; 32]).await.unwrap().is_some());

    end(&fixture, a).await;

    assert!(!is_in(a.app, None).await);
    assert!(!is_in(b.app, None).await);
    assert!(!is_in(b.app, Some(a.organization)).await);
    assert!(!still_in(&a.member).await);
    assert!(store.key_row([7; 32]).await.unwrap().is_none());
    assert_eq!(store.invited(link, now()).await, Ok(None));
    let inside_a = decide_inside(store, person, a.organization, session, now()).await;
    assert!(matches!(inside_a, Ok(Err(_))), "{inside_a:?}");
    // Whoever was let in a moment before reads nothing either.
    assert_eq!(store.settings(&by).await, Err(Error::Ended));
    let there = store.organizations().await.unwrap();
    assert!(there.iter().all(|one| one.id == b.organization));
    assert!(store.is_set_up().await.unwrap());
    for walled in [a.organization, OrganizationId::new()] {
        let keys = store.saml_signing(walled).await;
        assert_eq!(keys, Ok(None), "{walled}");
    }

    let inside_b = decide_inside(store, shared.person, b.organization, shared.session, now());
    assert!(matches!(inside_b.await, Ok(Ok(_))));
    assert!(still_in(&b.member).await);
    // What is said to be new for the other one's app is that nobody comes through this one.
    store.remove_expired().await.unwrap();
    store.read_logs_further().await.unwrap();
    store.remove_old_entries().await.unwrap();
}

/// Refusal: another organization is told no more of one that has ended than of an id that nobody has.
#[tokio::test]
async fn one_that_has_ended_is_as_one_that_never_was_for_whoever_names_it() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let by = Acting::operator(a.organization);
    let app = Ref::Id(a.app);
    end(&fixture, b).await;
    for to in [b.organization, OrganizationId::new()] {
        let offered = store.offer_app(&by, &app, to, None, now()).await;
        let nobody = Err(failure(OrganizationFailure::NobodyToOffer));
        assert_eq!(offered.map(drop), nobody, "{to}");
        let full = decide_fully_signed_in(store, a.admin.person, a.admin.session, now());
        let full = full.await.unwrap().unwrap();
        let to = SignsUpTo::Customer(to);
        let asked = store.asked_at_sign_up(&full, a.app, &to, "admin-a@example.com");
        assert!(matches!(
            asked.await,
            Ok(Err(hallkeep_core::SignedUp::NotOpen))
        ));
    }
}

/// Refusal: an app that names an organization in its request learns no more of one that has ended than of an id that
/// nobody has, also from somebody who belongs to it.
#[tokio::test]
async fn an_app_that_names_one_that_has_ended_names_nobody() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    fixture
        .open_app(a.app, a.organization, b.organization)
        .await;
    let (person, session) = (b.shared.person, b.shared.session);
    let named = async |organization: OrganizationId| {
        let decided = decide_access(store, person, a.app, Some(organization), session, now());
        match decided.await.unwrap() {
            Decision::Refused(refused) => format!("{:?}", refused.reason),
            _ => "gets in".to_owned(),
        }
    };
    let nobody = named(OrganizationId::new()).await;
    let before = named(b.organization).await;
    assert_ne!(before, nobody);
    end(&fixture, b).await;
    assert_eq!(named(b.organization).await, nobody);
}

/// Refusal: the program of an app is kept out of a customer that has ended, as out of one that was never made for it.
#[tokio::test]
async fn an_app_does_not_act_for_a_customer_that_has_ended() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let (_, key) = agent(store, a, "sync", [7; 32]).await;
    let made_for = format!(
        "SET session_replication_role = replica;
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id, owner_title,
            made_for_app)
        VALUES ('{}', '{}', '{}', 'A', true)",
        a.organization, a.app, b.organization
    );
    fixture.database.run(made_for).await;
    let row = async || {
        let row = store.customer_row(a.organization, key, a.app, b.organization);
        row.await.unwrap()
    };
    assert!(row().await.opening.is_some());
    end(&fixture, b).await;
    let CustomerRow { opening, .. } = row().await;
    assert!(opening.is_none());
}

/// Refusal: nobody comes into it, however they come. Every change goes by one of these, whoever was let in before: see
/// `changes::every_change_there_is_is_among_them`.
#[tokio::test]
async fn no_way_leads_into_an_organization_that_has_ended() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let (over, person) = (a.organization, b.member.person);
    end(&fixture, a).await;
    let ended = Err(Error::Ended);
    let nothing = store.in_organization(over, |tx| async move { Ok((tx, ())) });
    assert_eq!(nothing.await, ended);
    let nothing = store.at_one_moment(over, |tx| async move { Ok((tx, ())) });
    assert_eq!(nothing.await, ended);
    let nothing = store.joining(over, person, |tx| async move { Ok((tx, ())) });
    assert_eq!(nothing.await, ended);
    for first in [None, Some((&Acting::operator(over)).into())] {
        let nothing = store.change_in(over, first, |tx| async move { Ok((tx, ())) });
        assert_eq!(nothing.await, ended);
    }
    // In the middle of something else as well.
    let nothing = store.as_person(person, |tx| async move {
        Ok((tx.in_organization(over).await?, ()))
    });
    assert_eq!(nothing.await, ended);
    let nothing = store.as_person(person, |tx| async move {
        Ok((tx.joining(over, person).await?, ()))
    });
    assert_eq!(nothing.await, ended);
}

/// Refusal: an organization ends itself and no other, takes that back from no scope of its own, and nobody writes in
/// it but by these.
#[tokio::test]
async fn an_end_is_written_by_the_organization_and_taken_back_at_the_machine_alone() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let writes = async |scope: Settings, sql: String| {
        let mut tx = store.begin(scope).await.unwrap();
        let done = tx.connection().execute(AssertSqlSafe(sql)).await;
        let done = done.map(|done| done.rows_affected());
        if done.is_ok() {
            tx.commit().await.unwrap();
        }
        done.map_err(|error| {
            error
                .as_database_error()
                .unwrap()
                .code()
                .unwrap()
                .into_owned()
        })
    };
    let of = |side: &Side| Settings {
        organization: Some(side.organization.as_uuid()),
        ..Settings::default()
    };
    let person = Settings {
        person: Some(a.shared.person.as_uuid()),
        ..Settings::default()
    };
    let as_system = |system| Settings {
        system: Some(system),
        ..Settings::default()
    };
    let ends = |side: &Side| {
        let id = side.organization;
        format!("INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{id}', now())")
    };
    let walled = Err("42501".to_owned());
    assert_eq!(writes(of(b), ends(a)).await, walled);
    assert_eq!(writes(person, ends(a)).await, walled);
    for system in System::ALL {
        assert_eq!(
            writes(as_system(*system), ends(a)).await,
            walled,
            "{system:?}"
        );
    }
    assert_eq!(writes(of(a), ends(a)).await, Ok(1));

    let back = "UPDATE organization_ends SET taken_back_at = now()".to_owned();
    let gone = "DELETE FROM organization_ends".to_owned();
    for scope in [of(a), of(b), person] {
        assert_eq!(writes(scope, back.clone()).await, Ok(0));
        assert_eq!(writes(scope, gone.clone()).await, Ok(0));
    }
    for system in System::ALL {
        let system = as_system(*system);
        assert_eq!(writes(system, gone.clone()).await, Ok(0), "{system:?}");
        if system.system != Some(System::Operator) {
            assert_eq!(writes(system, back.clone()).await, Ok(0), "{system:?}");
        }
    }
    let again = "UPDATE organization_ends SET ended_at = now()".to_owned();
    let operator = as_system(System::Operator);
    // When it ended is said once.
    assert_eq!(writes(operator, again).await, Err("23001".to_owned()));
    ended_before(&fixture, a, "30 days 1 second").await;
    assert_eq!(writes(operator, back.clone()).await, Ok(0));
    ended_before(&fixture, a, "29 days").await;
    assert_eq!(writes(operator, back).await, Ok(1));
}

/// Refusal: a change that waited while the organization ended is not made. Whoever ended it was told that it is over.
#[tokio::test]
async fn a_change_that_waited_for_the_end_is_not_made() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let admin = inside(store, a, &a.admin).await;
    let mut holder = database.superuser().await;
    let holds = format!(
        "BEGIN; SELECT FROM organizations WHERE id = '{}' FOR NO KEY UPDATE;
        INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{0}', now())",
        a.organization
    );
    holder.execute(AssertSqlSafe(holds)).await.unwrap();
    let app = Ref::Id(a.app);
    let title = AppChange {
        title: Some("Late".to_owned()),
        ..AppChange::default()
    };
    let done = AtomicBool::new(false);
    let changes = async {
        let changed = store.change_app(&admin, &app, None, &title, now()).await;
        done.store(true, SeqCst);
        changed.map(drop)
    };
    let release = async {
        database.until_waiting(1, || done.load(SeqCst)).await;
        assert!(!done.load(SeqCst), "it did not wait");
        holder.execute("COMMIT").await.unwrap();
    };
    let (changed, ()) = tokio::join!(changes, release);
    assert_eq!(changed, Err(Error::Ended));
    let title = format!("SELECT title FROM apps WHERE id = '{}'", a.app);
    assert_ne!(database.value(title).await, "Late");
}

/// Refusal: nobody is signed in still to an app of it, wherever they belong, nor to an app of others by belonging to
/// it. The apps are told, and the log of whoever had the app says that it is off.
#[tokio::test]
async fn the_apps_of_it_are_off_everywhere_and_told() {
    let fixture = Fixture::create().await;
    let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
    for (side, other) in [(a, b), (b, a)] {
        fixture
            .open_app(side.app, side.organization, other.organization)
            .await;
        let given = format!(
            "SET session_replication_role = replica;
            INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{0}', '{1}', '{2}');
            INSERT INTO admissions (id, organization_id, app_id, membership_id, person_id, ground)
                VALUES (gen_random_uuid(), '{0}', '{1}', '{2}', '{3}', hallkeep.ground('{1}', '{0}'))",
            other.organization, side.app, other.admin.membership, other.admin.person.as_uuid()
        );
        database.run(given).await;
    }
    let standing = async |side: &Side, app: AppId| {
        let standing = format!(
            "SELECT count(*) FROM admissions x WHERE organization_id = '{}' AND app_id = '{app}'
                AND stands(x)",
            side.organization
        );
        database.value(standing).await
    };
    for (side, app) in [(a, b.app), (b, a.app)] {
        assert_ne!(standing(side, app).await, "0");
    }
    let own_to_own = standing(b, b.app).await;
    database.run("DELETE FROM jobs").await;

    end(&fixture, a).await;
    for (side, app) in [(a, a.app), (a, b.app), (b, a.app)] {
        assert_eq!(standing(side, app).await, "0");
    }
    assert_eq!(standing(b, b.app).await, own_to_own);
    let told = "SELECT string_agg(DISTINCT organization_id || ' ' || (data ->> 'app'), ', '
            ORDER BY organization_id || ' ' || (data ->> 'app'))
        FROM jobs WHERE kind = 'end_sign_ins_to_app' AND done_at IS NULL";
    let mut expected: Vec<_> = [(b, a.app), (a, b.app)]
        .map(|(side, app)| format!("{} {app}", side.organization))
        .to_vec();
    let told = database.value(told).await;
    expected.retain(|one| !told.contains(one));
    assert_eq!(expected, [""; 0], "{told}");
    let there = format!(
        "SELECT string_agg(kind || ' ' || actor, ', ') FROM audit_log
        WHERE organization_id = '{}' AND kind = 'app_changed' AND at > now() - interval '1 minute'",
        b.organization
    );
    assert_eq!(database.value(there).await, "app_changed system");
    // What tells them is done in it still.
    store
        .end_sign_ins_to_app(a.organization, b.app, None)
        .await
        .unwrap();
}

/// What waited to be done for its people is not done any more, and no offer waits.
#[tokio::test]
async fn nothing_is_done_for_its_people_any_more() {
    let fixture = Fixture::create().await;
    let (database, a) = (&fixture.database, &fixture.a);
    let wait = format!(
        "INSERT INTO jobs (id, organization_id, kind, key)
            SELECT gen_random_uuid(), '{}', kind, 'ending ' || kind
            FROM unnest(ARRAY['send_mail', 'tell_signed_out']) AS kind",
        a.organization
    );
    database.run(format!("DELETE FROM jobs; {wait}")).await;
    end(&fixture, a).await;
    let waits =
        "SELECT string_agg(key, ', ') FROM jobs WHERE done_at IS NULL AND key LIKE 'ending %'";
    assert_eq!(database.value(waits).await, "ending tell_signed_out");
    let offers =
        "SELECT count(*) FROM app_offers WHERE '{}' IN (organization_id, served_organization_id)";
    let offers = offers.replace("{}", &a.organization.to_string());
    assert_eq!(database.value(offers).await, "0");
}

/// Whoever runs Hallkeep brings it back as it was, for 30 days. Refusal: no app is on that was off before, nobody is
/// signed in to one by what they had, nobody else brings it back, and nobody does later.
#[tokio::test]
async fn it_is_brought_back_as_it_was_and_not_after_30_days() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let owner = owns(&fixture, a, &a.shared).await;
    let off = format!(
        "INSERT INTO apps (id, organization_id, issuer_id, name, title, disabled_at)
        SELECT gen_random_uuid(), '{}', id, 'off-before', 'Off', now() - interval '60 days' FROM issuers",
        a.organization
    );
    database.run(off).await;
    let on = format!(
        "SELECT string_agg(name, ' ' ORDER BY name) FROM apps
        WHERE organization_id = '{}' AND disabled_at IS NULL",
        a.organization
    );
    let before = database.value(&on).await;
    let operator = Acting::operator(a.organization);
    assert_eq!(store.bring_back(&operator).await, Ok(None));

    let ended = end(&fixture, a).await;
    let by_owner = Err(failure(OrganizationFailure::EndedByOwner));
    assert_eq!(store.bring_back(&owner).await, by_owner);
    ended_before(&fixture, a, "30 days 1 second").await;
    assert_eq!(store.bring_back(&operator).await, Ok(None));
    assert_eq!(store.settings(&operator).await, Err(Error::Ended));

    let ago = format!(
        "SET session_replication_role = replica;
        UPDATE organization_ends SET ended_at = now() - interval '29 days' WHERE taken_back_at IS NULL;
        UPDATE apps SET disabled_at = (SELECT ended_at FROM organization_ends WHERE taken_back_at IS NULL)
        WHERE name <> 'off-before' AND organization_id = '{}'",
        a.organization
    );
    database.run(ago).await;
    let back = store.bring_back(&operator).await.unwrap();
    assert_eq!(back, Some(ended.organization));
    assert_eq!(database.value(&on).await, before);
    assert!(store.settings(&operator).await.is_ok());
    let again = inside(store, a, &a.shared).await;
    assert!(store.settings(&again).await.is_ok());
    for member in [&a.member, &a.admin] {
        let still = decide_again(store, member.person, member.app_session, now()).await;
        assert!(matches!(still, Ok(Err(_))), "{still:?}");
    }
    let (person, session) = (a.admin.person, a.admin.session);
    let opens = decide_access(store, person, a.app, None, session, now()).await;
    assert!(matches!(opens, Ok(Decision::Granted(_))), "{opens:?}");
    let log = format!(
        "SELECT string_agg(kind || ' ' || actor, ', ' ORDER BY at, id) FROM audit_log
        WHERE organization_id = '{}' AND kind LIKE 'organization\\_%' AND actor = 'operator'",
        a.organization
    );
    assert_eq!(
        database.value(log).await,
        "organization_ended operator, organization_brought_back operator"
    );
    // It can end again.
    end(&fixture, a).await;
}

/// All it had is removed after 30 days, in every table, and nothing before that. The other one keeps all but what
/// was this one's.
#[tokio::test]
async fn all_that_it_had_is_removed_after_30_days_and_nothing_of_another() {
    let fixture = Fixture::create().await;
    let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
    let there = rows_of(&fixture, a).await;
    let empty: Vec<_> = there.iter().filter(|(_, count)| *count == 0).collect();
    let none = "each table has a row here, or this would not see that it is left";
    assert!(
        empty
            .iter()
            .all(|(table, _)| table == "recovery_links.started_in"),
        "{none}: {empty:?}"
    );
    fixture
        .open_app(a.app, a.organization, b.organization)
        .await;
    let changed_by = "SET session_replication_role = replica;
        UPDATE memberships m SET changed_at = now(), changed_by_agent = NULL, changed_by_membership = (SELECT id FROM memberships o
            WHERE o.organization_id = m.organization_id AND o.id <> m.id LIMIT 1)";
    database.run(changed_by).await;
    let people = database.value("SELECT count(*) FROM people").await;

    assert_eq!(store.remove_ended().await, Ok(Vec::new()));
    end(&fixture, a).await;
    let of_b = rows_of(&fixture, b).await;
    ended_before(&fixture, a, "30 days 59 minutes").await;
    let of_a = rows_of(&fixture, a).await;
    assert_eq!(store.remove_ended().await, Ok(Vec::new()));
    assert_eq!(rows_of(&fixture, a).await, of_a);

    ended_before(&fixture, a, "30 days 61 minutes").await;
    // It stops halfway and goes on the next time.
    assert_eq!(store.remove_ended_within(20).await, Ok(Vec::new()));
    let halfway = rows_of(&fixture, a).await;
    assert_ne!(halfway, of_a);
    assert_eq!(store.remove_ended().await, Ok(vec![a.organization]));
    let left: Vec<_> = rows_of(&fixture, a).await;
    let left: Vec<_> = left.iter().filter(|(_, count)| *count > 0).collect();
    assert!(left.is_empty(), "{left:?}");
    let lost: Vec<_> = rows_of(&fixture, b).await;
    let lost: Vec<_> = lost
        .iter()
        .zip(&of_b)
        .filter(|(is, was)| is != was)
        .collect();
    let app = "app_organizations.served_organization_id".to_owned();
    let served = of_b.iter().find(|(table, _)| *table == app).unwrap().1;
    assert_eq!(lost, [(&(app.clone(), served - 1), &(app, served))]);
    // Whoever belonged to it is a person still, and may belong elsewhere.
    assert_eq!(database.value("SELECT count(*) FROM people").await, people);
    assert_eq!(store.ended_organizations().await, Ok(Vec::new()));
    assert_eq!(store.remove_ended().await, Ok(Vec::new()));
}

/// Refusal: the walls hold by themselves what the door holds too. A key, an agent that signs in and the link of an
/// approval are not found, whoever runs Hallkeep finds nobody there, and no sign-in has a ground. That of before is none either when it is brought back.
#[tokio::test]
async fn what_leads_to_one_that_has_ended_is_not_found() {
    let fixture = Fixture::create().await;
    let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
    fixture
        .open_app(b.app, b.organization, a.organization)
        .await;
    let waits = "SET session_replication_role = replica;
        UPDATE approvals SET answered_at = NULL, link_hash = sha256(id::text::bytea)";
    database.run(waits).await;
    let found = async |purpose: System, table: &str| {
        let sql = format!("SELECT count(*) FROM {table} WHERE organization_id = $1");
        let sql = &sql;
        let found = store.system(purpose, |mut tx| async move {
            let found: i64 = sqlx::query_scalar(AssertSqlSafe(sql.clone()))
                .bind(a.organization.as_uuid())
                .fetch_one(tx.connection())
                .await?;
            Ok((tx, found))
        });
        found.await.unwrap()
    };
    let places = [
        (System::FindKey, "keys"),
        (System::FindKey, "agent_sign_ins"),
        (System::FindInvitation, "invitations"),
        (System::FindInvitation, "approvals"),
        (System::Operator, "memberships"),
    ];
    let ground = async |app: AppId| {
        let ground = format!("SELECT hallkeep.ground('{app}', '{}')", a.organization);
        database
            .value(format!("SELECT coalesce(({ground})::text, 'none')"))
            .await
    };
    for (purpose, table) in places {
        assert!(found(purpose, table).await > 0, "{table}");
    }
    let owners = store.clone().app_owners(vec![a.app, b.app]).await;
    assert_eq!(owners.unwrap().len(), 2);
    let before = [ground(a.app).await, ground(b.app).await];
    assert!(!before.contains(&"none".to_owned()), "{before:?}");

    end(&fixture, a).await;
    for (purpose, table) in places {
        assert_eq!(found(purpose, table).await, 0, "{table}");
    }
    assert_eq!([ground(a.app).await, ground(b.app).await], ["none", "none"]);
    // Two are asked for in one trip, by two visitors, and the other one's still gets its answer.
    let owners = store.clone().app_owners(vec![a.app, b.app]).await;
    let owners: Vec<_> = owners.unwrap().into_keys().collect();
    assert_eq!(owners, [b.app]);

    let operator = Acting::operator(a.organization);
    let back = store.bring_back(&operator).await;
    assert!(back.unwrap().is_some());
    for (app, before) in [a.app, b.app].into_iter().zip(before) {
        let now = ground(app).await;
        assert!(now != "none" && now != before, "{now}");
    }
}

/// Refusal: the 30 days do not begin by the clock of whichever machine it is ended on, since the database counts them.
/// What was turned off with it is found again by the same moment.
#[tokio::test]
async fn the_30_days_go_by_the_databases_clock() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    end(&fixture, a).await;
    // What is written down has the time of the transaction by itself.
    let same = format!(
        "SELECT (SELECT ended_at FROM organization_ends
                WHERE organization_id = '{0}' AND taken_back_at IS NULL) = ALL (
            SELECT at FROM audit_log WHERE organization_id = '{0}' AND kind = 'organization_ended'
            UNION SELECT disabled_at FROM apps WHERE organization_id = '{0}')",
        a.organization
    );
    assert_eq!(database.value(same).await, "true");
    let operator = Acting::operator(a.organization);
    assert!(store.bring_back(&operator).await.unwrap().is_some());
    let same = format!(
        "SELECT (SELECT max(taken_back_at) FROM organization_ends WHERE organization_id = '{0}')
            = (SELECT at FROM audit_log
                WHERE organization_id = '{0}' AND kind = 'organization_brought_back')",
        a.organization
    );
    assert_eq!(database.value(same).await, "true");
}

/// An app that is signed in to by SAML and nothing else is turned off with it, and is on again after.
#[tokio::test]
async fn one_with_an_app_that_has_saml_alone_ends_and_comes_back() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let operator = Acting::operator(a.organization);
    let app = crate::saml::tests::one_with_saml(store, &operator).await;
    let (named, holder) = (Ref::Id(app), Holder::Person(a.admin.membership));
    let given = store.grant(&operator, &named, &holder, None, None, now());
    given.await.unwrap();
    let (person, session) = (a.admin.person, a.admin.session);
    let opens = async || {
        let opens = decide_access(store, person, app, None, session, now()).await;
        matches!(opens, Ok(Decision::Granted(_)))
    };
    assert!(opens().await);
    end(&fixture, a).await;
    let off = format!("SELECT disabled_at IS NOT NULL FROM apps WHERE id = '{app}'");
    assert_eq!(fixture.database.value(off).await, "true");
    assert!(!opens().await);
    store.bring_back(&operator).await.unwrap().unwrap();
    assert!(opens().await);
}

/// Those that lose an app with it are counted once each, and only for an app that is on.
#[tokio::test]
async fn who_loses_an_app_with_it_is_counted() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let operator = Acting::operator(a.organization);
    let count = async || store.who_loses_apps_with(&operator).await.unwrap();
    assert_eq!(count().await, 0);
    let (own, other) = (a.organization, fixture.b.organization);
    fixture.open_app(a.app, own, other).await;
    assert_eq!(count().await, 1);
    database.run("UPDATE apps SET disabled_at = now()").await;
    assert_eq!(count().await, 0);
}

/// Refusal: one with very many people does not stay for good. With each of them that goes Postgres looks at whatever
/// may point to them, and here each has changed another. Read by an index that is as much for each, however many they
/// are; read through everybody it was too slow at 100,000 (`scripts/large remove`).
#[tokio::test]
async fn one_with_many_people_is_removed_as_well() {
    const PEOPLE: usize = 3000;
    let mut fixture = Fixture::create().await;
    let organization = fixture.a.organization;
    let many = format!(
        "SET session_replication_role = replica;
        INSERT INTO people (id, name)
            SELECT md5('many ' || n)::uuid, 'Person ' || n FROM generate_series(1, {PEOPLE}) n;
        INSERT INTO memberships (id, organization_id, person_id, name, address, changed_at,
                changed_by_membership)
            SELECT md5('member ' || n)::uuid, '{organization}', md5('many ' || n)::uuid, 'Person ' || n,
                'person' || n || '@example.com', now(), md5('member ' || (n % {PEOPLE} + 1))::uuid
            FROM generate_series(1, {PEOPLE}) n;
        ANALYZE people; ANALYZE memberships"
    );
    fixture.database.run(many).await;
    end(&fixture, &fixture.a).await;
    ended_before(&fixture, &fixture.a, "31 days").await;
    let before = fixture.all_read().await;
    assert_eq!(fixture.store.remove_ended().await, Ok(vec![organization]));
    let read = fixture.all_read().await - before;
    assert!(read < 200 * PEOPLE, "{read} rows for {PEOPLE} people");
}

/// The same of whatever points to a row that goes, in tables that have few rows here and can have very many. What
/// points to it from another table went before, so an index that begins with the organization finds nothing more to
/// read. A table that points to itself is still full, and needs one for the row.
#[tokio::test]
async fn whatever_points_to_what_goes_is_found_by_an_index() {
    let fixture = Fixture::create().await;
    let without = "WITH points AS (
            SELECT f.*, (SELECT attnum FROM pg_attribute a WHERE a.attrelid = f.conrelid
                AND a.attname = 'organization_id') AS whose
            FROM pg_constraint f JOIN pg_attribute a ON a.attrelid = f.confrelid AND a.attname = 'organization_id'
            WHERE f.contype = 'f' AND f.connamespace = 'hallkeep'::regnamespace)
        SELECT coalesce(string_agg(conname, ' ' ORDER BY conname), '') FROM points f WHERE NOT EXISTS (
            SELECT FROM pg_index i WHERE i.indrelid = f.conrelid AND i.indkey[0] = ANY (f.conkey)
                AND (f.conrelid <> f.confrelid OR i.indkey[0] <> f.whose OR i.indkey[1] = ANY (f.conkey))
                AND (i.indpred IS NULL
                    OR pg_get_expr(i.indpred, i.indrelid) ~ '^\\(\\w+ IS NOT NULL\\)$'))";
    assert_eq!(fixture.database.value(without).await, "");
}

/// Refusal: what takes too long in large portions goes in smaller ones, and does not stay.
#[tokio::test]
async fn what_takes_too_long_goes_in_smaller_portions() {
    let fixture = Fixture::create().await;
    let (database, a) = (&fixture.database, &fixture.a);
    end(&fixture, a).await;
    ended_before(&fixture, a, "31 days").await;
    let slow = format!(
        "SET session_replication_role = replica;
        INSERT INTO groups (id, organization_id, name, title)
            SELECT gen_random_uuid(), '{}', 'many-' || n, 'Many ' || n FROM generate_series(1, 120) n;
        SET session_replication_role = DEFAULT;
        CREATE FUNCTION is_slow() RETURNS trigger LANGUAGE plpgsql AS
            $$BEGIN PERFORM pg_sleep(0.05); RETURN OLD; END$$;
        CREATE TRIGGER is_slow BEFORE DELETE ON groups FOR EACH ROW EXECUTE FUNCTION is_slow()",
        a.organization
    );
    database.run(slow).await;
    let store = hurried(&fixture.store);
    assert_eq!(store.remove_ended().await, Ok(vec![a.organization]));
}

/// Two copies of the program come to it at the same time, and neither says that something went wrong.
#[tokio::test]
async fn two_copies_remove_one_together() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    end(&fixture, a).await;
    ended_before(&fixture, a, "31 days").await;
    let many = format!(
        "SET session_replication_role = replica;
        INSERT INTO groups (id, organization_id, name, title)
            SELECT gen_random_uuid(), '{0}', 'many-' || n, 'Many ' || n FROM generate_series(1, 9000) n",
        a.organization
    );
    fixture.database.run(many).await;
    let done = tokio::join!(
        store.remove_ended(),
        store.remove_ended(),
        store.remove_ended()
    );
    for one in [done.0, done.1, done.2] {
        assert!(one.is_ok(), "{one:?}");
    }
    let left = rows_of(&fixture, a).await;
    assert!(left.iter().all(|(_, count)| *count == 0), "{left:?}");
}

/// Refusal: nothing is removed of one that goes on, whatever this asks for.
#[tokio::test]
async fn nothing_is_removed_of_one_that_has_not_ended_long_ago() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    end(&fixture, b).await;
    // Of one that was brought back in time as well.
    let operator = Acting::operator(a.organization);
    end(&fixture, a).await;
    store.bring_back(&operator).await.unwrap().unwrap();
    let long_ago = "SET session_replication_role = replica;
        UPDATE organization_ends SET ended_at = now() - interval '90 days'
        WHERE ended_at > '2026-01-01' AND organization_id = ";
    let long_ago = format!("{long_ago}'{}'", a.organization);
    fixture.database.run(long_ago).await;
    for side in [a, b] {
        let before = rows_of(&fixture, side).await;
        let mut portions = 1000;
        let gone = store
            .remove_one(side.organization.as_uuid(), &mut portions)
            .await;
        assert_eq!(gone, Ok(true));
        assert_eq!(rows_of(&fixture, side).await, before);
    }
    let logged = |id: OrganizationId| async move {
        let removed = store.system(System::Upkeep, |mut tx| async move {
            let sql = "SELECT remove_audit_log_of_ended($1, 1000)";
            let removed = sqlx::query_scalar::<_, i64>(sql)
                .bind(id.as_uuid())
                .fetch_one(tx.connection())
                .await?;
            Ok((tx, removed))
        });
        removed.await
    };
    ended_before(&fixture, b, "31 days").await;
    assert_eq!(logged(b.organization).await, Ok(0), "only in its own scope");
}

/// Refusal: the walls and the triggers under the removal hold by themselves, each without the others before it. Nothing
/// goes of one that ended less than 30 days ago, whatever the scope `removal` is asked to remove.
#[tokio::test]
async fn nothing_is_removed_before_its_time_by_the_walls_alone() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    end(&fixture, a).await;
    let id = a.organization;
    let of_it = |tx: Tx<System>| async move {
        let mut tx = tx;
        let sql = "SELECT count(*) FROM groups WHERE organization_id = $1";
        let seen: i64 = sqlx::query_scalar(sql)
            .bind(id.as_uuid())
            .fetch_one(tx.connection())
            .await?;
        Ok((tx, seen))
    };
    ended_before(&fixture, a, "29 days").await;
    assert_eq!(store.system(System::Removal, of_it).await, Ok(0));
    // What it does not see it cannot remove, so the other wall is held to be the same in each table.
    let others = "SELECT count(*) FROM pg_policy r JOIN pg_policy d ON d.polrelid = r.polrelid
        WHERE r.polname = 'removal_reads' AND d.polname = 'removal_removes'
            AND pg_get_expr(r.polqual, r.polrelid) <> pg_get_expr(d.polqual, d.polrelid)";
    assert_eq!(database.value(others).await, "0");

    // No wall holds a superuser, and the triggers do.
    let removes = async |table: &str, column: &str| {
        let mut superuser = database.superuser().await;
        let scope = "SELECT set_config('hallkeep.system', 'removal', false)";
        superuser.execute(scope).await.unwrap();
        let sql = format!("DELETE FROM {table} WHERE {column} = '{id}'");
        let done = superuser.execute(AssertSqlSafe(sql)).await;
        let refused = done.map_err(|error| error.as_database_error().unwrap().message().to_owned());
        refused.map(|done| done.rows_affected())
    };
    for (table, column, why) in [
        (
            "audit_log",
            "organization_id",
            "the audit log is kept as long as its organization says",
        ),
        (
            "subjects",
            "organization_id",
            "the id an app knows a person by never changes",
        ),
        (
            "memberships",
            "organization_id",
            "a membership is ended, not removed",
        ),
        ("organizations", "id", "an organization is not removed"),
    ] {
        assert_eq!(removes(table, column).await, Err(why.to_owned()), "{table}");
    }
    // In time the first of them goes, so it was the time that kept it.
    ended_before(&fixture, a, "31 days").await;
    assert_ne!(store.system(System::Removal, of_it).await, Ok(0));
    assert!(removes("audit_log", "organization_id").await.is_ok());
}

/// One that cannot be removed keeps no other from it, and what went wrong is said all the same.
#[tokio::test]
async fn one_that_cannot_be_removed_keeps_no_other() {
    let fixture = Fixture::create().await;
    let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
    for side in [a, b] {
        end(&fixture, side).await;
    }
    // The one that fails comes first.
    ended_before(&fixture, a, "32 days").await;
    ended_before(&fixture, b, "31 days").await;
    let held = format!(
        "CREATE TABLE holds (organization_id uuid NOT NULL REFERENCES organizations);
        INSERT INTO holds VALUES ('{}')",
        a.organization
    );
    database.run(held).await;
    assert_eq!(store.remove_ended().await, Err(Error::Reference));
    let left = "SELECT string_agg(id::text, ' ') FROM organizations";
    assert_eq!(database.value(left).await, a.organization.to_string());
}

/// A table that a later ticket makes is in the list, or it is found here, by its key or by the name of its column. If
/// one with a key were not, the organization would not go either; without a key its id would stay for good.
#[tokio::test]
async fn a_new_table_that_is_not_in_the_list_is_found() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let listed: Vec<String> = TABLES
        .iter()
        .flat_map(|(table, columns)| columns.iter().map(move |one| format!("{table}.{one}")))
        .collect();
    let missing = async || {
        let mut there = rows_of(&fixture, a).await;
        // These go by what Postgres itself does with them, by the function for the log, and a day after they came.
        there.retain(|(one, _)| {
            ![
                "audit_log.organization_id",
                "audit_log_about.organization_id",
                "offers_taken_back.organization_id",
                "offers_taken_back.served_organization_id",
                "organization_ends.organization_id",
                "recovery_links.started_in",
            ]
            .contains(&one.as_str())
                && !listed.contains(one)
        });
        there.into_iter().map(|(one, _)| one).collect::<Vec<_>>()
    };
    assert_eq!(missing().await, [""; 0], "put it into TABLES");
    let policies = "SELECT coalesce(string_agg(c.relname, ' '), '') FROM pg_class c
        WHERE c.relnamespace = 'hallkeep'::regnamespace AND c.relkind = 'r' AND (EXISTS (
            SELECT FROM pg_constraint f WHERE f.conrelid = c.oid
                AND f.confrelid = 'hallkeep.organizations'::regclass)
            OR EXISTS (SELECT FROM pg_attribute t WHERE t.attrelid = c.oid
                AND t.attname LIKE '%organization_id' AND NOT t.attisdropped))
        AND c.relname NOT IN ('offers_taken_back', 'organization_ends', 'recovery_links')
        AND 2 <> (SELECT count(*) FROM pg_policy p WHERE p.polrelid = c.oid
            AND p.polname IN ('removal_reads', 'removal_removes'))";
    let policies = fixture.database.value(policies).await;
    assert_eq!(policies, "", "give it the policies of the scope `removal`");

    let new = format!(
        "CREATE TABLE newcomers (organization_id uuid NOT NULL REFERENCES organizations);
        INSERT INTO newcomers VALUES ('{}')",
        a.organization
    );
    fixture.database.run(new).await;
    let without_a_key = "CREATE TABLE strangers (served_organization_id uuid NOT NULL)";
    fixture.database.run(without_a_key).await;
    assert_eq!(
        missing().await,
        [
            "newcomers.organization_id",
            "strangers.served_organization_id"
        ]
    );
    end(&fixture, a).await;
    ended_before(&fixture, a, "31 days").await;
    assert_eq!(store.remove_ended().await, Err(Error::Reference));
    let is_there = "SELECT count(*) FROM organizations WHERE id = ";
    let is_there = format!("{is_there}'{}'", a.organization);
    assert_eq!(fixture.database.value(is_there).await, "1");
}

/// Whoever goes into one that may have ended says here why. Nothing that somebody asks for is among them.
#[test]
fn few_go_into_an_organization_that_may_have_ended() {
    let but = ["scope.rs", "tests.rs", "changes.rs"];
    let there = in_all_files(&but, |file, text| {
        let found = functions_with(text, |code| code.contains("in_one_that_may_have_ended("));
        found.iter().map(|name| format!("{file}::{name}")).collect()
    });
    assert_eq!(
        there,
        [
            // What is still to be read out of its log, by the program.
            "audit::read_logs_further",
            "audit::read_told_before",
            // Its title, for whoever may bring it back.
            "ending::ended_organizations",
            // Apps are told who was signed out, and what came of it is noted.
            "jobs::end_sign_ins_to_app",
            "jobs::job_failed",
            "jobs::note_given_up",
            // Who was refused, in the log.
            "oidc::app_request_refused",
            "oidc::app_worked",
            "signin::turned_away",
            "tries::note_one",
        ]
    );
}

/// Whose address is somebody else's since the end, and nobody whom that does not concern.
#[tokio::test]
async fn it_is_found_whose_address_went_to_somebody_else_since_the_end() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let went = async |since| {
        let went = store.whose_address_went(a.organization, since).await;
        let went = went.unwrap().into_iter();
        went.map(|one| one.address).collect::<Vec<_>>()
    };
    let since = now() - time::Duration::days(3);
    let none: Vec<String> = Vec::new();
    // Each address with who is in the organization, whether it still counts as theirs, and since when it is another's.
    let gives = |address: &str, person: PersonId, counts: bool| {
        format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at) VALUES
            (gen_random_uuid(), '{}', '{address}', {});",
            person.as_uuid(),
            if counts { "now()" } else { "NULL" }
        )
    };
    let takes = |address: &str, ago: &str| {
        format!(
            "INSERT INTO people (id, name) VALUES (md5('{address}')::uuid, 'New');
            INSERT INTO person_emails (id, person_id, address, verified_at) VALUES
            (gen_random_uuid(), md5('{address}')::uuid, '{address}', now() - interval '{ago}');"
        )
    };
    let (member, admin) = (a.member.person, a.admin.person);
    let theirs = [
        // Not the address that the organization shows, and written otherwise.
        gives("Went@example.com", member, false),
        takes("went@example.com", "1 day"),
        // Another's before the end.
        gives("long-ago@example.com", member, false),
        takes("long-ago@example.com", "4 days"),
        // Nobody else has shown it.
        gives("nobodys@example.com", admin, false),
        gives("still@example.com", admin, true),
        // They said themselves that it is not theirs.
        gives("given-up@example.com", admin, false),
        takes("given-up@example.com", "1 day"),
        "UPDATE person_emails SET given = false, given_up_at = now() WHERE address = 'given-up@example.com'
            AND verified_at IS NULL;"
            .to_owned(),
        // Of another organization.
        gives("elsewhere@example.com", fixture.b.member.person, false),
        takes("elsewhere@example.com", "1 day"),
    ];
    database.run(theirs.concat()).await;
    assert_eq!(went(since).await, ["Went@example.com"]);
    assert_eq!(went(now()).await, none);

    // What the command names gives it back, although the organization does not show this address.
    let new = format!(
        "INSERT INTO memberships (id, organization_id, person_id, name, address)
        VALUES (gen_random_uuid(), '{}', md5('went@example.com')::uuid, 'New', 'went@example.com')",
        fixture.b.organization
    );
    database.run(new).await;
    let name = name_of(&fixture, a).await;
    let taken = store.take_back_address("Went@example.com", now()).await;
    assert_eq!(taken.unwrap().unwrap().name, "New");
    let vouched = store.vouch("Went@example.com", Some(&name), true, now());
    let vouched = vouched.await.unwrap();
    assert!(matches!(vouched, Vouched::Now(..)), "{vouched:?}");
    assert_eq!(went(since).await, none);

    let since_then = "UPDATE person_emails SET verified_at = now()
        WHERE address = 'long-ago@example.com' AND verified_at IS NOT NULL";
    database.run(since_then).await;
    assert_eq!(went(since).await, ["long-ago@example.com"]);

    // Nobody who has left.
    let left = format!(
        "SET session_replication_role = replica;
        UPDATE memberships SET ended_at = now() WHERE id = '{}'",
        a.member.membership
    );
    database.run(left).await;
    assert_eq!(went(since).await, none);
}

/// Whether it could be given back is what `vouch` would say once nobody counts as having it.
#[tokio::test]
async fn it_is_said_where_an_address_that_went_cannot_be_given_back() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let name = name_of(&fixture, a).await;
    let since = now() - time::Duration::days(3);
    // `shared` belongs to another organization too, `member` to this one alone.
    let (member, shared) = (a.member.person, fixture.shared);
    let new = format!(
        "INSERT INTO people (id, name) VALUES (md5('new')::uuid, 'New');
        INSERT INTO memberships (id, organization_id, person_id, name, address)
        VALUES (gen_random_uuid(), '{}', md5('new')::uuid, 'New', 'new@example.com')",
        fixture.b.organization
    );
    database.run(new).await;
    let never_gave = "given = false";
    let gave = "given = true";
    let gave_up = "given = false, given_up_at = now()";
    let only_shown = Some(NoWayBack::OnlyShown);
    let several = Some(NoWayBack::SeveralHaveIt);
    for (who, ways) in [
        (vec![(member, gave)], vec![None]),
        (vec![(member, never_gave)], vec![None]),
        (vec![(shared, gave)], vec![None]),
        (vec![(shared, never_gave)], vec![only_shown]),
        (vec![(member, gave), (shared, gave)], vec![several, several]),
        // The word would be for the one who can have it, and not for the other.
        (
            vec![(member, gave), (shared, never_gave)],
            vec![None, several],
        ),
        // Whoever gave it up is not named, and is in the way only of whoever never gave it.
        (vec![(member, gave_up), (shared, gave)], vec![None]),
        (vec![(member, gave_up), (shared, never_gave)], vec![several]),
    ] {
        let mut rows = "DELETE FROM person_emails WHERE address = 'went@example.com';
            INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), md5('new')::uuid, 'went@example.com', now());"
            .to_owned();
        for (person, set) in &who {
            let person = person.as_uuid();
            rows += &format!(
                "INSERT INTO person_emails (id, person_id, address)
                VALUES (gen_random_uuid(), '{person}', 'went@example.com');
                UPDATE person_emails SET {set}
                WHERE address = 'went@example.com' AND person_id = '{person}';"
            );
        }
        database.run(rows).await;
        let went = store.whose_address_went(a.organization, since).await;
        let mut found: Vec<_> = went.unwrap().iter().map(|one| one.no_way_back).collect();
        // Those that can have it first, whatever they are called.
        found.sort_by_key(Option::is_some);
        assert_eq!(found, ways, "{who:?}");

        let taken = store.take_back_address("went@example.com", now()).await;
        assert!(taken.unwrap().is_some());
        let vouched = store.vouch("went@example.com", Some(&name), true, now());
        let vouched = vouched.await.unwrap();
        let is_given = matches!(vouched, Vouched::Now(..));
        let is_refused = matches!(vouched, Vouched::Which(_) | Vouched::OnlyShown(_));
        // Given to somebody who is not named, in the last case.
        let is_to_another = who.iter().any(|(_, set)| *set == gave_up) && ways == [several];
        assert_eq!(
            is_given,
            ways.contains(&None) || is_to_another,
            "{who:?} {vouched:?}"
        );
        assert_eq!(is_refused, !is_given, "{who:?} {vouched:?}");
    }

    // Whom it counts for now belongs here too, and never gave it: without it they are in nobody's way.
    let here_too = format!(
        "INSERT INTO memberships (id, organization_id, person_id, name, address)
        VALUES (gen_random_uuid(), '{}', md5('new')::uuid, 'New', 'other@example.com');
        DELETE FROM person_emails WHERE address = 'went@example.com';
        INSERT INTO person_emails (id, person_id, address, given, verified_at)
        VALUES (gen_random_uuid(), md5('new')::uuid, 'went@example.com', false, now()),
            (gen_random_uuid(), '{}', 'went@example.com', true, NULL)",
        a.organization,
        member.as_uuid()
    );
    database.run(here_too).await;
    let went = store.whose_address_went(a.organization, since).await;
    let went: Vec<_> = went.unwrap().iter().map(|one| one.no_way_back).collect();
    assert_eq!(went, [None]);
    let taken = store.take_back_address("went@example.com", now()).await;
    assert!(taken.unwrap().is_some());
    let vouched = store.vouch("went@example.com", Some(&name), true, now());
    let vouched = vouched.await.unwrap();
    assert!(matches!(vouched, Vouched::Now(..)), "{vouched:?}");
}
