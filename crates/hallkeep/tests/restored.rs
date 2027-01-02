//! After a database was restored from a copy: what was alive in it lets nobody in, against the running program
//! (refusal R76). `scripts/rehearse-loss` does the same with a copy that Postgres made.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_core::AppId;
use serde_json::{Value, json};
use sqlx::Connection;
use support::{Browser, Page, Passkey, Server, link_in, run, text};

const HERE: &str = "/api/v1/organizations/northwind-dental";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CALLBACK: &str = "https://wiki.example.com/callback";
const GUIDE: &str = include_str!("../../../docs/backups.md");

/// An app that everybody here has access to, and that can stay signed in.
async fn connect(server: &Server) -> String {
    let id = AppId::new();
    let app = format!(
        "INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT '{id}', o.id, i.id, 'wiki', 'Wiki' FROM organizations o, issuers i;
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT id, '{id}', id FROM organizations;
        INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses, offline_access)
            SELECT id, '{id}', '{id}', '{{{CALLBACK}}}', true FROM organizations;
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), organization_id, '{id}', id FROM memberships"
    );
    server.database.run(app).await;
    id.to_string()
}

async fn code(browser: &mut Browser, app: &str) -> Page {
    let challenge = text(digest(&SHA256, VERIFIER.as_bytes()).as_ref());
    let asks = format!(
        "/oauth/authorize?client_id={app}&redirect_uri={CALLBACK}&response_type=code&state=1\
        &scope=openid+offline_access&code_challenge={challenge}&code_challenge_method=S256"
    );
    browser.get(&asks).await
}

fn code_in(page: &Page) -> String {
    let to = page.header("location");
    let (_, code) = to
        .split_once("code=")
        .unwrap_or_else(|| panic!("no code: {to}"));
    code.split('&').next().unwrap().to_owned()
}

async fn exchange(server: &Server, app: &str, code: &str) -> Page {
    let fields = [
        ("grant_type", "authorization_code"),
        ("client_id", app),
        ("code", code),
        ("redirect_uri", CALLBACK),
        ("code_verifier", VERIFIER),
    ];
    server.browser().send_form("/oauth/token", &fields).await
}

async fn refresh(server: &Server, app: &str, token: &str) -> Page {
    let fields = [
        ("grant_type", "refresh_token"),
        ("client_id", app),
        ("refresh_token", token),
    ];
    server.browser().send_form("/oauth/token", &fields).await
}

/// The command, with the connections of the test itself gone: they count as somebody else's.
async fn restored(server: &Server, more: &[&str]) -> (bool, String) {
    let mut db = server.database.superuser().await;
    sqlx::query(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
        WHERE datname = current_database() AND pid <> pg_backend_pid()",
    )
    .execute(&mut db)
    .await
    .unwrap();
    db.close().await.unwrap();
    run(&server.database, &[&["restored"], more].concat())
}

#[tokio::test]
async fn what_was_alive_in_a_copy_lets_nobody_in() {
    let mut server = Server::start().await;
    let (mut owner, mut passkey) = server.set_up().await;
    let app = connect(&server).await;

    let first = code_in(&code(&mut owner, &app).await);
    let tokens = exchange(&server, &app, &first).await.json();
    let refreshes = tokens["refresh_token"].as_str().unwrap();
    let access = format!("Bearer {}", tokens["access_token"].as_str().unwrap());
    let unused = code_in(&code(&mut owner, &app).await);
    let key = run(&server.database, &["key", "create", "--owner"]).1;
    let key = key
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("hk_key_"));
    let key = key.unwrap().to_owned();
    let bearer = format!("Bearer {key}");
    let invited = json!({ "address": "pat@example.com" });
    let invited = owner.post(&format!("{HERE}/invitations"), &invited).await;
    assert_eq!(invited.status, 201, "{}", invited.body);
    let invited = invited.json();
    let invitation = invited["link"].as_str().unwrap();
    let invitation = invitation.strip_prefix(support::ISSUER).unwrap().to_owned();
    let recovery = link_in(&run(&server.database, &["recover-owner"]).1).unwrap();

    // Each of them is good until then, or the refusals below would show nothing.
    assert_eq!(server.browser().get(&invitation).await.status, 200);
    assert_eq!(server.browser().get(&recovery).await.status, 200);
    let mut agent = server.browser().with("authorization", &bearer);
    assert_eq!(agent.get(HERE).await.status, 200);

    // Refusal: while a copy serves.
    let (good, said) = run(&server.database, &["restored", "--yes"]);
    assert!(!good && said.contains("[database_in_use]"), "{said}");
    assert_eq!(owner.get(HERE).await.status, 200);

    server.stop();
    let (good, said) = restored(&server, &[]).await;
    assert!(!good && said.contains("[not_sure]"), "{said}");
    let (good, said) = restored(&server, &["--yes", "--json"]).await;
    assert!(good, "{said}");
    let told: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(told["ended"]["keys"], 1, "{said}");
    assert_eq!(told["ended"]["invitations"], 1, "{said}");
    assert_eq!(told["ended"]["signing_keys"], 1, "{said}");
    assert!(told["known_until"].is_string(), "{said}");
    // Refusal: it tells no secret.
    for secret in [&key, &unused, refreshes, &invitation, &recovery] as [&str; 5] {
        assert!(!said.contains(secret), "{said}");
    }
    assert!(!said.contains("hk_"), "{said}");
    let (good, said) = restored(&server, &["--yes"]).await;
    assert!(good && said.contains("said already"), "{said}");

    server.start_again();
    let mut waits = server.browser();
    while waits.get("/oauth/keys").await.status != 200 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    owner.base.clone_from(&server.base);
    assert_eq!(owner.get(HERE).await.status, 401);
    let asked = code(&mut owner, &app).await;
    assert!(
        !asked.header("location").contains("code="),
        "{}",
        asked.body
    );
    for refused in [
        exchange(&server, &app, &unused).await,
        refresh(&server, &app, refreshes).await,
    ] {
        assert_eq!(refused.status, 400, "{}", refused.body);
        assert_eq!(refused.json()["error"], "invalid_grant");
    }
    for bearer in [&bearer, &access] {
        let mut with = server.browser().with("authorization", bearer);
        assert_eq!(with.get(HERE).await.status, 401, "a key or a token");
        assert_eq!(with.get("/oauth/userinfo").await.status, 401);
    }
    for link in [&invitation, &recovery] {
        let page = server.browser().get(link).await;
        assert!(page.status >= 400, "{} {}", page.status, page.body);
    }

    // Whoever has a way in of their own begins anew.
    let mut again = server.browser();
    let page = again.sign_in("/sign-in", &mut passkey).await;
    assert_eq!(page.status, 200, "{}", page.body);
    let log = again.get(&format!("{HERE}/audit-log")).await;
    assert!(log.body.contains("database_restored"), "{}", log.body);
}

/// An organization was brought back after the copy was made, in which its 30 days are over. Hallkeep would remove it
/// as it starts, so the guide has a statement for whoever runs Postgres.
#[tokio::test]
async fn the_guide_saves_an_organization_that_was_brought_back_since() {
    let mut server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    connect(&server).await;
    server.stop();
    let named = ["end-organization", "northwind-dental"];
    let (good, said) = run(&server.database, &[&named[..], &["--yes"]].concat());
    assert!(good, "{said}");
    let long_ago = "SET session_replication_role = replica;
        UPDATE apps SET disabled_at = disabled_at - interval '40 days';
        UPDATE organization_ends SET ended_at = ended_at - interval '40 days'";
    server.database.run(long_ago).await;

    let (good, said) = restored(&server, &["--yes"]).await;
    assert!(good && said.contains("do not start Hallkeep yet"), "{said}");
    let (good, said) = run(&server.database, &[&named[..], &["--take-back"]].concat());
    assert!(!good && said.contains("[ended_too_long_ago]"), "{said}");

    let sql = GUIDE
        .split("```sql\n")
        .filter_map(|block| block.split("```").next());
    let mut sql = sql.filter(|block| block.contains("organization_ends"));
    let sql = sql
        .next()
        .unwrap()
        .replace("SHORT-NAME", "northwind-dental");
    server.database.run(sql).await;
    let (good, said) = run(&server.database, &[&named[..], &["--take-back"]].concat());
    assert!(good, "{said}");
    server.start_again();
    let mut owner = server.browser();
    owner.sign_in("/sign-in", &mut passkey).await;
    assert_eq!(owner.get(HERE).await.status, 200);
    let off = "SELECT count(*) FROM apps WHERE disabled_at IS NOT NULL";
    assert_eq!(server.database.value(off).await, "0");
}

#[tokio::test]
async fn a_database_without_an_organization_is_not_taken_for_a_restored_one() {
    let mut server = Server::start().await;
    server.stop();
    let (good, said) = restored(&server, &["--yes"]).await;
    assert!(!good && said.contains("[not_set_up]"), "{said}");
}
