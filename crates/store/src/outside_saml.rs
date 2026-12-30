//! What the database holds of an outside login that speaks SAML, whatever the program asks of it (migrations 0078 and 0080,
//! refusal R68).

use hallkeep_core::OrganizationId;
use sqlx::{AssertSqlSafe, Executor};

use crate::error::Error;
use crate::testing::Fixture;

const CHECK: &str = "23514";
const TAKEN: &str = "23505";
const POINTS_NOWHERE: &str = "23503";
const TRIGGER: &str = "23001";

/// What becomes of a statement of the program's for this organization: how many rows, or why not. It is not undone.
async fn does(fixture: &Fixture, organization: OrganizationId, sql: &str) -> Result<u64, String> {
    let done = fixture.store.in_organization(organization, |mut tx| {
        let sql = AssertSqlSafe(sql.to_owned());
        async move {
            let done = tx.connection().execute(sql).await.map_err(Error::from)?;
            Ok::<_, Error>((tx, done.rows_affected()))
        }
    });
    done.await.map_err(|why| match why {
        Error::Refused { state } => state,
        Error::Invalid { .. } => CHECK.to_owned(),
        Error::Reference => POINTS_NOWHERE.to_owned(),
        other => panic!("{other:?}"),
    })
}

fn refused(state: &str) -> Result<u64, String> {
    Err(state.to_owned())
}

/// Nothing but a try turns one on, whoever asks the database, and what came of it goes with whatever it was of.
#[tokio::test]
async fn a_login_by_saml_is_turned_on_only_as_it_was_tried() {
    let fixture = Fixture::create().await;
    let of = fixture.a.organization;
    let off = "UPDATE outside_logins SET disabled_at = now() WHERE by_saml";
    fixture.database.run(off).await;
    let on = "UPDATE outside_logins SET disabled_at = NULL WHERE by_saml";
    assert_eq!(does(&fixture, of, on).await, refused(TRIGGER));
    let new = format!(
        "INSERT INTO outside_logins (id, organization_id, kind, title, issuer, sign_in, tried_at)
        VALUES (gen_random_uuid(), '{of}', 'saml', 'Another', 'another', 'https://sso.example.com/', now())"
    );
    assert_eq!(does(&fixture, of, &new).await, refused(TRIGGER));
    let tried =
        "UPDATE outside_logins SET tried_at = now(), tried_name_is_address = true WHERE by_saml";
    assert_eq!(does(&fixture, of, tried).await, Ok(1));
    let known = "SELECT count(*) FROM outside_logins WHERE tried_name_is_address";
    assert_eq!(fixture.database.value(known).await, "1");
    let elsewhere = "UPDATE outside_logins SET sign_in = 'https://sso.example.com/2' WHERE by_saml";
    assert_eq!(does(&fixture, of, elsewhere).await, Ok(1));
    assert_eq!(fixture.database.value(known).await, "0");
    assert_eq!(does(&fixture, of, on).await, refused(TRIGGER));
    assert_eq!(does(&fixture, of, tried).await, Ok(1));
    assert_eq!(does(&fixture, of, on).await, Ok(1));
}

#[tokio::test]
async fn no_kind_of_login_has_what_is_anothers() {
    let fixture = Fixture::create().await;
    let of = fixture.a.organization;
    let title = "UPDATE outside_logins SET title = 'x'";
    assert_eq!(does(&fixture, of, title).await, Ok(2));
    for set in [
        "sign_in = 'https://sso.example.com/' WHERE NOT by_saml",
        "address_in = 'mail' WHERE NOT by_saml",
        "tried_at = now(), tried_name_is_address = false WHERE NOT by_saml",
        "name_in = 'cn' WHERE NOT by_saml",
        "issuer = 'https://sso.example.com' WHERE NOT by_saml",
        "client_id = 'hallkeep' WHERE by_saml",
        "only_claim = 'hd', only_is = 'example.com' WHERE by_saml",
        // Where a password is typed, nobody stands in between.
        "sign_in = 'http://sso.example.com/' WHERE by_saml",
        "sign_in = 'javascript:alert(1)' WHERE by_saml",
        "address_in = '' WHERE by_saml",
    ] {
        let sql = format!("UPDATE outside_logins SET {set}");
        assert_eq!(does(&fixture, of, &sql).await, refused(CHECK), "{set}");
    }
    let everybody = "UPDATE outside_logins SET lets_in = 'everybody' WHERE by_saml";
    assert_eq!(does(&fixture, of, everybody).await, Ok(1));

    // A certificate and what was signed by it is of a login by SAML alone.
    let certificate = "INSERT INTO outside_certificates (organization_id, login_id, by_saml, key_hash, certificate, ends_at)
        SELECT organization_id, id, BY, sha256('x'::bytea), 'x', now() FROM outside_logins WHERE NOT by_saml";
    for (by, state) in [("true", POINTS_NOWHERE), ("false", CHECK)] {
        let sql = certificate.replace("BY", by);
        assert_eq!(does(&fixture, of, &sql).await, refused(state));
    }
}

/// People are known by the issuer: whoever could change it would take them over.
#[tokio::test]
async fn an_issuer_is_set_once_and_is_one_logins_alone() {
    let fixture = Fixture::create().await;
    let of = fixture.a.organization;
    let new = |id: &str| {
        format!(
            "INSERT INTO outside_logins (id, organization_id, kind, title, disabled_at)
            VALUES ('{id}', '{of}', 'saml', 'Another', now())"
        )
    };
    let one = "00000000-0000-4000-8000-000000000001";
    assert_eq!(does(&fixture, of, &new(one)).await, Ok(1));
    let set = |to: &str| format!("UPDATE outside_logins SET issuer = {to} WHERE id = '{one}'");
    let theirs = "'https://sso.example.com/metadata'";
    // There is a login to that server already, and in another organization there may be one as well.
    assert_eq!(does(&fixture, of, &set(theirs)).await, refused(TAKEN));
    assert_eq!(does(&fixture, of, &set("'another'")).await, Ok(1));
    for to in ["'https://third.example.com'", "NULL"] {
        assert_eq!(does(&fixture, of, &set(to)).await, refused(TRIGGER), "{to}");
    }
    let another = "00000000-0000-4000-8000-000000000002";
    assert_eq!(does(&fixture, of, &new(another)).await, Ok(1));
    let kind = format!("UPDATE outside_logins SET kind = 'google' WHERE id = '{another}'");
    assert_eq!(does(&fixture, of, &kind).await, refused(TRIGGER));
    // A server that speaks both ways calls itself the same in both.
    let both = format!(
        "INSERT INTO outside_logins (id, organization_id, kind, title, issuer, disabled_at)
        VALUES (gen_random_uuid(), '{of}', 'open_id', 'Both', {theirs}, now())"
    );
    assert_eq!(does(&fixture, of, &both).await, Ok(1));
}

/// An owner who turns one on is shown who set the address and each certificate, and when.
#[tokio::test]
async fn nobody_writes_another_time_or_name_beside_what_was_set() {
    let fixture = Fixture::create().await;
    let of = fixture.a.organization;
    let database = &fixture.database;
    // Everything happened long ago, in the rows themselves.
    let long_ago = "SET session_replication_role = replica;
        UPDATE outside_logins SET sign_in_set_at = '2026-01-01', turned_on_at = '2026-01-01' WHERE by_saml;
        UPDATE outside_certificates SET added_at = '2026-01-01';
        SET session_replication_role = origin";
    database.run(long_ago).await;
    let since = |what: &str, table: &str| {
        format!(
            "SELECT bool_and({what} > now() - interval '1 hour') FROM {table}
            WHERE organization_id = '{of}' AND by_saml"
        )
    };
    let address = since("sign_in_set_at", "outside_logins");
    let (me, sql) = (fixture.a.admin.membership, "UPDATE outside_logins SET");
    for set in [
        "sign_in_set_at = now()".to_owned(),
        format!("sign_in_set_by_membership = '{me}'"),
        // Written again, as it is.
        format!("sign_in = sign_in, sign_in_set_by_membership = '{me}', title = 'A new title'"),
    ] {
        let sql = format!("{sql} {set} WHERE by_saml");
        assert_eq!(does(&fixture, of, &sql).await, refused(TRIGGER), "{set}");
    }
    assert_eq!(database.value(&address).await, "false");
    let moved = format!(
        "{sql} sign_in = 'https://evil.example.com/', sign_in_set_at = '2026-01-01',
            sign_in_set_by_membership = '{me}' WHERE by_saml"
    );
    assert_eq!(does(&fixture, of, &moved).await, Ok(1));
    assert_eq!(database.value(&address).await, "true");

    let certificate = "INSERT INTO outside_certificates
            (organization_id, login_id, key_hash, certificate, ends_at, added_at, last_signed_at)
        SELECT organization_id, id, sha256('x'::bytea), 'x', now(), '2026-01-01', now()
        FROM outside_logins WHERE by_saml";
    assert_eq!(does(&fixture, of, certificate).await, Ok(1));
    let new = format!(
        "SELECT (added_at > now() - interval '1 hour', last_signed_at) FROM outside_certificates
        WHERE organization_id = '{of}' AND certificate = 'x'"
    );
    assert_eq!(database.value(new).await, "(t,)");
    for (set, answer) in [
        ("last_signed_at = now()", Ok(2)),
        ("added_at = now()", refused(TRIGGER)),
        ("ends_at = now()", refused(TRIGGER)),
        ("added_by_membership = NULL, last_signed_at = NULL", Ok(2)),
        ("certificate = 'z'", refused(TRIGGER)),
        ("key_hash = sha256('z'::bytea)", refused(TRIGGER)),
    ] {
        let sql = format!("UPDATE outside_certificates SET {set}");
        assert_eq!(does(&fixture, of, &sql).await, answer, "{set}");
    }

    // When it was last on, nobody says either.
    let on = since("turned_on_at", "outside_logins");
    let said = format!("{sql} turned_on_at = now() WHERE by_saml");
    assert_eq!(does(&fixture, of, &said).await, Ok(1));
    assert_eq!(database.value(&on).await, "false");
    let turned = format!("{sql} disabled_at = NULL WHERE by_saml");
    database.run(turned).await;
    assert_eq!(database.value(&on).await, "true");
}

/// A certificate comes and goes while people work: nobody is signed out by it, and what was tried was tried with
/// others.
#[tokio::test]
async fn a_certificate_changes_no_edition_and_takes_away_that_it_was_tried() {
    let fixture = Fixture::create().await;
    let of = fixture.a.organization;
    let database = &fixture.database;
    database
        .run("UPDATE outside_logins SET disabled_at = NULL WHERE by_saml")
        .await;
    let now = format!(
        "SELECT (SELECT edition FROM outside_editions e WHERE e.login_id = l.id) || ' ' || (tried_at IS NOT NULL)
        FROM outside_logins l WHERE by_saml AND organization_id = '{of}'"
    );
    let version =
        format!("SELECT version FROM outside_logins WHERE by_saml AND organization_id = '{of}'");
    let tried = "UPDATE outside_logins SET tried_at = now() WHERE by_saml";
    for change in [
        "INSERT INTO outside_certificates (organization_id, login_id, key_hash, certificate, ends_at)
            SELECT organization_id, id, sha256('x'::bytea), 'x', now() FROM outside_logins WHERE by_saml",
        "DELETE FROM outside_certificates WHERE certificate = 'x'",
    ] {
        assert_eq!(does(&fixture, of, tried).await, Ok(1));
        let (was, before) = (database.value(&now).await, database.value(&version).await);
        assert!(was.ends_with("true"), "{was}");
        assert_eq!(does(&fixture, of, change).await, Ok(1));
        assert_eq!(database.value(&now).await, was.replace("true", "false"));
        // One who is trying it at this moment does not say that this was tried.
        assert_ne!(database.value(&version).await, before);
    }
    // That it signed is no change.
    assert_eq!(does(&fixture, of, tried).await, Ok(1));
    let was = database.value(&now).await;
    let signed = "UPDATE outside_certificates SET last_signed_at = now()";
    assert_eq!(does(&fixture, of, signed).await, Ok(1));
    assert_eq!(database.value(&now).await, was);
}

/// Two servers with one name, or one that speaks both ways: an account in the one is nobody's in the other.
#[tokio::test]
async fn an_account_by_saml_is_another_than_the_one_with_its_name() {
    let fixture = Fixture::create().await;
    let (of, person) = (fixture.a.organization, fixture.a.member.person.as_uuid());
    let database = &fixture.database;
    let account = |by_saml: bool, of_login: bool| {
        format!(
            "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at, by_saml)
            SELECT gen_random_uuid(), '{of}', '{person}', id, 'https://sso.example.com', 'robin', now(), {by_saml}
            FROM outside_logins WHERE organization_id = '{of}' AND by_saml = {of_login}"
        )
    };
    let mut superuser = database.superuser().await;
    let mut state = async |sql: String| {
        let done = superuser.execute(AssertSqlSafe(sql)).await;
        let why = done.map_err(|why| why.as_database_error()?.code().map(String::from));
        why.map(|done| done.rows_affected())
    };
    // The login says how it is spoken to, and not whoever writes the row.
    let nowhere = Err(Some(POINTS_NOWHERE.to_owned()));
    assert_eq!(state(account(true, false)).await, nowhere);
    assert_eq!(state(account(false, true)).await, nowhere);
    assert_eq!(state(account(true, true)).await, Ok(1));
    assert_eq!(state(account(false, false)).await, Ok(1));
    let taken = Err(Some(TAKEN.to_owned()));
    assert_eq!(state(account(true, true)).await, taken);
    // It outlasts its login, and then lets nobody in.
    assert_eq!(
        state("DELETE FROM outside_logins WHERE by_saml".to_owned()).await,
        Ok(2)
    );
    let left = "SELECT count(*) FROM outside_people WHERE by_saml AND login_id IS NULL";
    assert_eq!(database.value(left).await, "1");
}

/// The kinds of what was begun, and of what kind of login each is.
#[tokio::test]
async fn what_was_begun_by_saml_is_of_a_login_by_saml_and_has_one_answer() {
    let fixture = Fixture::create().await;
    let of = fixture.a.organization;
    let begun = |id: u8, what: &str, by_saml: bool, more: &str| {
        let (columns, values) = more.split_once('=').unwrap();
        format!(
            "INSERT INTO outside_begun (id, state_hash, what, organization_id, login_id, sealed, expires_at, {columns})
            SELECT '00000000-0000-4000-8000-00000000000{id}', sha256('{id}'::bytea), '{what}', organization_id, id,
                'sealed', now() + interval '10 minutes', {values}
            FROM outside_logins WHERE by_saml = {by_saml}"
        )
    };
    let edition = "edition=gen_random_uuid()";
    let answers = "answers='00000000-0000-4000-8000-000000000001'";
    for (sql, answer) in [
        (
            begun(1, "saml_sign_in", false, edition),
            refused(POINTS_NOWHERE),
        ),
        (begun(1, "sign_in", true, edition), refused(POINTS_NOWHERE)),
        (begun(1, "saml_sign_in", true, answers), refused(CHECK)),
        (begun(1, "saml_try", true, edition), refused(CHECK)),
        (begun(1, "saml_other", true, edition), refused(CHECK)),
        // To nothing that waits.
        (
            begun(2, "saml_answer", true, answers),
            refused(POINTS_NOWHERE),
        ),
        (begun(1, "saml_sign_in", true, edition), Ok(1)),
        (begun(2, "saml_answer", true, edition), refused(CHECK)),
        (begun(2, "saml_answer", true, answers), Ok(1)),
        (begun(3, "saml_answer", true, answers), refused(TAKEN)),
    ] {
        assert_eq!(does(&fixture, of, &sql).await, answer, "{sql}");
    }
    // It goes with what it answers.
    let gone = "DELETE FROM outside_begun WHERE what = 'saml_sign_in'";
    fixture.database.run(gone).await;
    let left = "SELECT count(*) FROM outside_begun WHERE by_saml";
    assert_eq!(fixture.database.value(left).await, "0");
}

/// The address for a browser with a `state` takes nothing that waits for an answer by SAML, and ends none either.
#[tokio::test]
async fn a_state_finds_nothing_that_was_begun_by_saml() {
    use hallkeep_core::OutsidePeople;
    use time::OffsetDateTime;

    let fixture = Fixture::create().await;
    let database = &fixture.database;
    let begun = "INSERT INTO outside_begun (id, state_hash, what, organization_id, login_id, edition, sealed, expires_at)
        SELECT gen_random_uuid(), decode(repeat('07', 32), 'hex'), 'saml_sign_in', organization_id, id,
            gen_random_uuid(), 'sealed', now() + interval '10 minutes'
        FROM outside_logins WHERE by_saml ORDER BY id LIMIT 1";
    database.run(begun).await;
    let now = OffsetDateTime::now_utc();
    let taken = fixture.store.take_outside_begun([7; 32], now).await;
    assert!(taken.unwrap().is_none());
    let waits = "SELECT count(*) FROM outside_begun WHERE by_saml";
    assert_eq!(database.value(waits).await, "1");
}

#[tokio::test]
async fn an_assertion_is_written_down_once_for_its_login() {
    let fixture = Fixture::create().await;
    let (a, b) = (fixture.a.organization, fixture.b.organization);
    let taken = "INSERT INTO saml_seen (organization_id, login_id, assertion_hash, expires_at)
        SELECT organization_id, id, sha256('another'::bytea), now() + interval '6 minutes'
        FROM outside_logins WHERE by_saml ON CONFLICT DO NOTHING";
    // Whoever comes second hears it, and another organization has the same id to itself.
    for (of, rows) in [(a, 1), (a, 0), (b, 1), (b, 0)] {
        assert_eq!(does(&fixture, of, taken).await, Ok(rows));
    }
    // Nobody makes one forgotten.
    let all = "SELECT count(*) FROM saml_seen";
    let there = fixture.database.value(all).await;
    for sql in [
        "DELETE FROM saml_seen",
        "UPDATE saml_seen SET expires_at = now()",
    ] {
        assert_eq!(does(&fixture, a, sql).await, Ok(0));
    }
    assert_eq!(fixture.database.value(all).await, there);
}
