//! After a database was restored from a copy: what was alive in it lets nobody in, against the running program
//! (refusal R76). `scripts/rehearse-loss` does the same with a copy that Postgres made.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use serde_json::{Value, json};
use sqlx::Connection;
use support::wiki::{code, code_in, connect, exchange, refresh};
use support::{Server, link_in, run};

const HERE: &str = "/api/v1/organizations/northwind-dental";
const GUIDE: &str = include_str!("../../../docs/backups.md");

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
    // An app that signs somebody out with a token from before is still known to.
    let hint = tokens["id_token"].as_str().unwrap();
    let out = format!("/oauth/sign-out?id_token_hint={hint}");
    let out = server.browser().get(&out).await;
    assert!(out.status < 400, "{} {}", out.status, out.body);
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

    // What is left to look at stays until an owner says that it is done. An agent reads it, and does not say so.
    let key = run(&server.database, &["key", "create", "--owner"]).1;
    let key = key.lines().map(str::trim);
    let key = key
        .clone()
        .find(|line| line.starts_with("hk_key_"))
        .unwrap();
    let mut agent = server
        .browser()
        .with("authorization", &format!("Bearer {key}"));
    let restore = format!("{HERE}/restore");
    let left = agent.get(&restore).await.json();
    assert!(left["known_until"].is_string(), "{left}");
    assert_eq!(left["to_look_at"][0]["code"], "people", "{left}");
    let done = format!("{restore}/done");
    let refused = agent.post(&done, &json!({})).await;
    assert_eq!(refused.json()["code"], "for_people", "{}", refused.body);
    assert_eq!(agent.get(&restore).await.json(), left);
    let said = again.post(&done, &json!({})).await;
    assert_eq!(said.status, 200, "{}", said.body);
    assert!(agent.get(&restore).await.json()["restored_at"].is_null());

    // It was in use since, so a second run would end that too, and says so before it does.
    server.stop();
    let (good, said) = restored(&server, &[]).await;
    assert!(!good && said.contains("[not_sure]"), "{said}");
    assert!(said.contains(" 1  sessions of people"), "{said}");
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

/// Somebody would wait for a letter that never comes.
#[tokio::test]
async fn an_invitation_says_that_its_letter_did_not_go_out() {
    let mut server = Server::start_with(Some(1)).await;
    let (_, mut passkey) = server.set_up().await;
    let mut owner = server.browser();
    owner.sign_in("/sign-in", &mut passkey).await;
    let invitations = format!("{HERE}/invitations");
    let body = json!({ "address": "pat@example.com", "send": true });
    let made = owner.post(&invitations, &body).await;
    assert_eq!(made.status, 201, "{}", made.body);
    server.stop();
    let (good, said) = restored(&server, &["--yes"]).await;
    assert!(good, "{said}");
    server.start_again();
    let mut owner = server.browser();
    owner.sign_in("/sign-in", &mut passkey).await;
    let after = owner.get(&invitations).await.json();
    let letter = &after["items"][0]["letter"];
    assert_eq!(letter["state"], "not_sent", "{after}");
    assert!(
        after.to_string().contains("restored from a backup"),
        "{after}"
    );
}
