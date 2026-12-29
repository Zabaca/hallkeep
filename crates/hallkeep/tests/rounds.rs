//! Nobody is sent round in a circle: each way of being signed in is walked against the pages that send
//! people on, until a page is shown or an app is reached.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use std::fmt::Write;

use hallkeep_keys::{RandomToken, TokenKind};
use support::{Browser, ISSUER, SESSION, Server};
use tokio::task::JoinSet;

const RULES: [(&str, &str); 4] = [
    ("the usual", "{}"),
    ("a passkey", r#"{"methods":["passkey"]}"#),
    (
        "a password and a second step",
        r#"{"methods":["password"],"second_step":true}"#,
    ),
    (
        "anything and a second step",
        r#"{"methods":["passkey","password","email_code"],"second_step":true}"#,
    ),
];

/// What somebody has, by letter: a passkey (k), a password (p), a second step (s), an address shown to be
/// theirs (a).
const HAS: [&str; 5] = ["k", "kpa", "kpsa", "pa", "psa"];
const ROLES: [&str; 2] = ["owner", "member"];

/// What they showed in this browser. What is old was shown two days ago.
const SHOWED: [&[&str]; 7] = [
    &["passkey"],
    &["password"],
    &["password", "totp"],
    &["password", "email_code"],
    &["outside_login"],
    &["old passkey"],
    &["old password", "old totp"],
];

/// To an app, with and without its wish for a sign-in from the last minute.
const APP: &str = "/oauth/authorize?client_id=IT&redirect_uri=https%3A%2F%2Fpayroll.example.com%2Fcallback\
    &response_type=code&scope=openid&state=s&nonce=n&code_challenge_method=S256\
    &code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const PAGES: [&str; 4] = [
    "/",
    "/sign-in",
    "/ways-in/second-step",
    "/console/_sign-in?to=/console/northwind-dental/people",
];

#[derive(Clone)]
struct Someone {
    who: String,
    browser: Browser,
}

/// The rows of one person: what they have, and that they belong to the organization.
fn person(sql: &mut String, who: &str, has: &str, role: &str) {
    let id = format!("md5('{who}')::uuid");
    let shown = if has.contains('a') { "now()" } else { "NULL" };
    write!(
        sql,
        "INSERT INTO people (id, name) VALUES ({id}, 'Kim Aziz');
        INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), {id}, '{who}@example.com', {shown});
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT {id}, id, {id}, 'Kim Aziz', '{who}@example.com' FROM organizations;
        INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, {id}, id FROM roles
            WHERE key = '{role}' AND key <> 'member' AND app_id IS NULL;"
    )
    .unwrap();
    for (letter, row) in [
        (
            'k',
            "INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name)
                SELECT gen_random_uuid(), ID, passkey_domain, decode(md5('WHO'), 'hex'), credential, name
                FROM passkeys LIMIT 1;",
        ),
        (
            'p',
            "INSERT INTO passwords (person_id, hash, changed_at)
                VALUES (ID, 'none', now() - interval '3 days');",
        ),
        (
            's',
            "INSERT INTO second_steps (id, person_id, kind, sealed, confirmed_at)
                VALUES (gen_random_uuid(), ID, 'totp', '\\x00', now());",
        ),
    ] {
        if has.contains(letter) {
            sql.push_str(&row.replace("ID", &id).replace("WHO", who));
        }
    }
}

/// A session of theirs in which this was shown. Gives its cookie.
fn session(sql: &mut String, who: &str, n: usize, showed: &[&str]) -> String {
    let token = RandomToken::new(TokenKind::Session).unwrap();
    let mut hash = String::new();
    for byte in token.hash().as_bytes() {
        write!(hash, "{byte:02x}").unwrap();
    }
    let (id, person) = (
        format!("md5('{who} {n}')::uuid"),
        format!("md5('{who}')::uuid"),
    );
    write!(
        sql,
        "INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
            VALUES ({id}, {person}, decode('{hash}', 'hex'), now() + interval '30 days');"
    )
    .unwrap();
    for proof in showed {
        let (method, ago) = match proof.strip_prefix("old ") {
            Some(method) => (method, "2 days"),
            None => (*proof, "1 second"),
        };
        write!(
            sql,
            "INSERT INTO session_proofs (id, session_id, person_id, method, proven_at, organization_id,
                    outside_login_id, outside_edition)
                SELECT gen_random_uuid(), {id}, {person}, '{method}', now() - interval '{ago}',
                    o.organization_id, o.login_id, o.edition
                FROM (SELECT) one LEFT JOIN outside_editions o ON '{method}' = 'outside_login';"
        )
        .unwrap();
    }
    token.expose().to_owned()
}

async fn everyone(server: &Server) -> Vec<Someone> {
    let login = "INSERT INTO outside_logins (id, organization_id, kind, title)
        SELECT gen_random_uuid(), id, 'google', 'Google' FROM organizations;";
    let (mut sql, browser) = (login.to_owned(), server.browser());
    let mut all = vec![Someone {
        who: "somebody who is not signed in".to_owned(),
        browser: browser.clone(),
    }];
    for has in HAS {
        for role in ROLES {
            let who = format!("{has}-{role}");
            person(&mut sql, &who, has, role);
            for (n, showed) in SHOWED.into_iter().enumerate() {
                let mut browser = browser.clone();
                let cookie = session(&mut sql, &who, n, showed);
                browser.cookies.insert(SESSION.to_owned(), cookie);
                let who = format!("{role} who has {has} and showed {showed:?}");
                all.push(Someone { who, browser });
            }
        }
    }
    sql.push_str(
        "INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT md5('payroll')::uuid, o.id, i.id, 'payroll', 'Payroll' FROM organizations o, issuers i;
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT organization_id, id, organization_id FROM apps;
        INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses)
            SELECT organization_id, id, id, '{https://payroll.example.com/callback}' FROM apps;
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), m.organization_id, a.id, m.id FROM memberships m, apps a;",
    );
    server.database.run(sql).await;
    all
}

/// The way that somebody is sent from here, when it does not end within ten steps.
async fn round(mut browser: Browser, start: &str) -> Option<String> {
    let mut way = vec![start.to_owned()];
    for _ in 0..=10 {
        let page = browser.get(way.last()?).await;
        assert!(page.status < 500, "{way:?}: {}", page.body);
        if !(300..400).contains(&page.status) {
            return None;
        }
        let to = page.header("location");
        let to = to.strip_prefix(ISSUER).unwrap_or(to);
        if !to.starts_with('/') {
            assert!(
                to.starts_with("https://payroll.example.com/"),
                "{way:?}: {to}"
            );
            return None;
        }
        way.push(to.to_owned());
    }
    way.truncate(5);
    Some(way.join(" > "))
}

/// About 1,700 walks. The review of the mend for the one round that was found went through 32,000, with
/// other rules, two organizations and more pages, and found no other.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nobody_is_sent_round_in_a_circle() {
    let server = Server::start().await;
    server.set_up().await;
    let all = everyone(&server).await;
    let app = server.database.value("SELECT md5('payroll')::uuid").await;
    let app = APP.replace("IT", &app);
    let fresh = format!("{app}&max_age=60");
    let mut pages = PAGES.map(str::to_owned).to_vec();
    pages.extend([app, fresh]);
    let (mut rounds, mut walks) = (Vec::new(), 0);
    for (asks_for, rules) in RULES {
        // Everybody here is behind one address, which is not to use up what it may try.
        let rules = format!("UPDATE organizations SET rules = '{rules}'; DELETE FROM tries");
        server.database.run(rules).await;
        let mut walking = JoinSet::new();
        for some in all.chunks(all.len().div_ceil(16)) {
            let (some, pages) = (some.to_vec(), pages.clone());
            walking.spawn(async move {
                let mut found = Vec::new();
                for Someone { who, browser } in some {
                    for page in &pages {
                        // Each with cookies of its own, so that nothing is left from another.
                        found.push((who.clone(), round(browser.clone(), page).await));
                    }
                }
                found
            });
        }
        for (who, way) in walking.join_all().await.into_iter().flatten() {
            walks += 1;
            rounds.extend(way.map(|way| format!("{who}, where {asks_for} is asked for: {way}")));
        }
    }
    assert_eq!(walks, 1704);
    assert!(
        rounds.is_empty(),
        "{}:\n{}",
        rounds.len(),
        rounds.join("\n")
    );
}
