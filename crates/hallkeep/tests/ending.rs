//! The end of an organization, the way back and what is left of it, against the running program (refusal R53).

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use std::time::Duration;

use serde_json::{Value, json};
use support::{Server, run};
use tokio::time::sleep;

const HERE: &str = "/api/v1/organizations/northwind-dental";
const NAME: &str = "northwind-dental";

fn command(server: &Server, more: &[&str]) -> (bool, String) {
    run(&server.database, &[&["end-organization"], more].concat())
}

#[tokio::test]
async fn an_owner_ends_it_and_nobody_gets_in_until_it_is_brought_back() {
    let server = Server::start().await;
    let (mut owner, mut passkey) = server.set_up().await;
    let made = run(&server.database, &["key", "create", "--owner"]).1;
    let key = made.lines().map(str::trim);
    let key = key.into_iter().find(|line| line.starts_with("hk_key_"));
    let bearer = format!("Bearer {}", key.unwrap());
    let mut agent = server.browser().with("authorization", &bearer);
    let end = format!("{HERE}/end");

    // Refusal: no key, whatever its role, and nobody who names another one.
    let named = json!({ "name": NAME });
    let refused = agent.post(&end, &named).await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (403, "ended_by_owner")
    );
    let refused = owner.post(&end, &json!({ "name": "contoso" })).await;
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert_eq!(refused.code(), "not_its_name");
    let refused = owner.post(&end, &json!({})).await;
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert_eq!(owner.get(HERE).await.status, 200);

    let ended = owner.post(&end, &named).await;
    assert_eq!(ended.status, 200, "{}", ended.body);
    assert_eq!(ended.json()["name"], NAME);

    // As an organization that never was, for whoever belonged to it and for its agent.
    for browser in [&mut owner, &mut agent] {
        let there = browser.get(HERE).await;
        let never = browser.get("/api/v1/organizations/contoso").await;
        assert_eq!(there.status, never.status, "{}", there.body);
        assert_eq!(there.code(), never.code(), "{}", there.body);
        assert!(!there.body.contains("Northwind"), "{}", there.body);
    }
    let me = owner.get("/api/v1/me").await;
    assert!(!me.body.contains(NAME), "{}", me.body);

    let (good, listed) = command(&server, &["--json"]);
    assert!(good, "{listed}");
    let listed: Value = serde_json::from_str(&listed).unwrap();
    assert_eq!(listed[0]["name"], NAME);
    assert_eq!(listed[0]["kept_until"], ended.json()["kept_until"]);

    let (good, said) = command(&server, &[NAME, "--take-back"]);
    assert!(good, "{said}");
    let mut again = server.browser();
    let page = again.sign_in("/sign-in", &mut passkey).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert_eq!(again.get(HERE).await.status, 200);
}

/// Somebody would wait for a letter that never comes.
#[tokio::test]
async fn an_invitation_says_that_its_letter_did_not_go_out_before_the_end() {
    let server = Server::start_with(Some(1)).await;
    let (mut owner, _) = server.set_up().await;
    let invitations = format!("{HERE}/invitations");
    let body = json!({ "address": "pat@example.com", "send": true });
    let made = owner.post(&invitations, &body).await;
    assert_eq!(made.status, 201, "{}", made.body);
    assert!(command(&server, &[NAME, "--yes"]).0);
    let (good, said) = command(&server, &[NAME, "--take-back"]);
    assert!(good && said.contains("letters that waited"), "{said}");
    let after = owner.get(&invitations).await.json();
    let letter = &after["items"][0]["letter"];
    assert_eq!(letter["state"], "not_sent", "{after}");
    assert!(
        letter["why"]
            .as_str()
            .unwrap()
            .contains("Send the invitation again"),
        "{after}"
    );
    let id = after["items"][0]["id"].as_str().unwrap();
    let again = owner
        .post(&format!("{invitations}/{id}/send-again"), &json!({}))
        .await;
    assert_eq!(again.status, 200, "{}", again.body);
    assert_ne!(
        again.json()["letter"]["state"],
        "not_sent",
        "{}",
        again.body
    );
}

#[tokio::test]
async fn the_command_says_first_what_would_end() {
    let mut server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let (good, said) = command(&server, &[]);
    assert!(
        good && said.contains("No organization here has ended"),
        "{said}"
    );
    let (good, said) = command(&server, &[NAME]);
    assert!(!good && said.contains("[not_sure]"), "{said}");
    assert!(said.contains("Its people stay"), "{said}");
    assert!(said.contains("No other organization has"), "{said}");
    assert_eq!(owner.get(HERE).await.status, 200);
    let (good, said) = command(&server, &["contoso", "--yes"]);
    assert!(!good && said.contains("[organization_not_found]"), "{said}");
    let (good, said) = command(&server, &[NAME, "--take-back"]);
    assert!(!good && said.contains("[organization_not_found]"), "{said}");

    let (good, said) = command(&server, &[NAME, "--yes"]);
    assert!(good && said.contains("has ended"), "{said}");
    assert_ne!(owner.get(HERE).await.status, 200);
    let (good, said) = command(&server, &[NAME, "--yes"]);
    assert!(!good && said.contains("[organization_not_found]"), "{said}");

    // Refusal: not after 30 days.
    let long_ago = "SET session_replication_role = replica;
        UPDATE hallkeep.organization_ends SET ended_at = now() - interval '31 days'";
    server.database.run(long_ago).await;
    let (good, said) = command(&server, &[NAME, "--take-back"]);
    assert!(!good && said.contains("[ended_too_long_ago]"), "{said}");

    // The program itself removes it then, and nobody has to ask.
    server.start_again();
    let there = "SELECT count(*) FROM hallkeep.organizations";
    for _ in 0..1500 {
        if server.database.value(there).await == "0" {
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(server.database.value(there).await, "0");
    let (good, said) = command(&server, &[]);
    assert!(
        good && said.contains("No organization here has ended"),
        "{said}"
    );
}
