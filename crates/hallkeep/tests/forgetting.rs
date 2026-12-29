//! Taking out the name of somebody who left, against the running program (ticket 34).

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use serde_json::{Value, json};
use support::{Browser, Server, run};

const HERE: &str = "/api/v1/organizations/northwind-dental";
const NAME: &str = "northwind-dental";

/// Somebody who belongs to the organization, written as the database keeps them.
async fn belongs(server: &Server, name: &str, address: &str) -> String {
    let id = uuid::Uuid::now_v7().to_string();
    let person = uuid::Uuid::now_v7();
    let sql = format!(
        "INSERT INTO people (id, name) VALUES ('{person}', '{name}');
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT '{id}', id, '{person}', '{name}', '{address}' FROM organizations"
    );
    server.database.run(sql).await;
    id
}

/// As if they had left this many days ago.
async fn gone_for(server: &Server, id: &str, days: u32) {
    let sql = format!(
        "SET session_replication_role = replica;
        UPDATE memberships SET ended_at = now() - interval '{days} days',
            last_ended_at = now() - interval '{days} days' WHERE id = '{id}'"
    );
    server.database.run(sql).await;
}

/// Everything that the organization says of those who were here.
async fn said(owner: &mut Browser, id: &str) -> String {
    let paths = [
        format!("{HERE}/people?ended=true"),
        format!("{HERE}/people/{id}/departure"),
        format!("{HERE}/audit-log"),
    ];
    let mut all = String::new();
    for path in paths {
        let page = owner.get(&path).await;
        assert_eq!(page.status, 200, "{path}: {}", page.body);
        all.push_str(&page.body);
    }
    all
}

#[tokio::test]
async fn an_owner_takes_out_a_name_and_so_does_whoever_runs_it_and_no_key() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let made = run(&server.database, &["key", "create", "--owner"]).1;
    let key = made.lines().map(str::trim);
    let key = key.into_iter().find(|line| line.starts_with("hk_key_"));
    let bearer = format!("Bearer {}", key.unwrap());
    let mut agent = server.browser().with("authorization", &bearer);
    let zyx = belongs(&server, "Zyx Quill", "zyx@example.com").await;
    let wim = belongs(&server, "Wim Vexley", "wim@example.com").await;
    for id in [&zyx, &wim] {
        let ended = owner.delete(&format!("{HERE}/people/{id}")).await;
        assert_eq!(ended.status, 200, "{}", ended.body);
    }
    let name = format!("{HERE}/people/{zyx}/name");
    let soon = owner.delete(&name).await;
    assert_eq!(
        (soon.status, soon.code().as_str()),
        (409, "not_left_long_enough")
    );
    gone_for(&server, &zyx, 31).await;
    gone_for(&server, &wim, 31).await;
    // An app knows Wim by what somebody gave it, and by an id that says nothing of anybody.
    let app = json!({
        "name": "wiki", "title": "Wiki",
        "oidc": { "redirect_addresses": ["https://wiki.example.com/callback"] },
    });
    let app = owner.post(&format!("{HERE}/apps"), &app).await;
    assert_eq!(app.status, 201, "{}", app.body);
    let knows = format!(
        "SET session_replication_role = replica;
        INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
        SELECT m.organization_id, a.id, m.person_id, 'wim.vexley' FROM memberships m
            JOIN apps a ON a.organization_id = m.organization_id WHERE m.id = '{wim}'"
    );
    server.database.run(knows).await;
    let refused = agent.delete(&name).await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (403, "name_removed_by_owner")
    );
    assert!(said(&mut owner, &zyx).await.contains("Zyx Quill"));
    // Nothing of an app knows them.
    let kept = owner.get(&name).await;
    assert_eq!(kept.status, 200, "{}", kept.body);
    assert_eq!(kept.json(), json!({ "apps": [], "elsewhere": null }));

    // It cannot be undone, so a sign-in from a while ago is not enough.
    let signed_in = |ago: u32| {
        format!(
            "SET session_replication_role = replica;
            UPDATE session_proofs SET proven_at = now() - interval '{ago} minutes'"
        )
    };
    server.database.run(signed_in(20)).await;
    let old = owner.delete(&name).await;
    assert_eq!((old.status, old.code().as_str()), (403, "sign_in_again"));
    assert!(said(&mut owner, &zyx).await.contains("Zyx Quill"));
    server.database.run(signed_in(0)).await;

    let removed = owner.delete(&name).await;
    assert_eq!(removed.status, 200, "{}", removed.body);
    let person = removed.json();
    assert_eq!(person["name"], "somebody who left");
    assert!(person["name_removed_at"].is_string(), "{person}");
    let all = said(&mut owner, &zyx).await;
    assert!(
        !all.contains("Zyx Quill") && !all.contains("zyx@example.com"),
        "{all}"
    );
    assert!(
        all.contains("took out the name and address of somebody who left"),
        "{all}"
    );
    // The other is as they were.
    assert!(all.contains("Wim Vexley"), "{all}");

    // Whoever runs Hallkeep, at the machine. Of somebody who is still here it asks for no yes.
    belongs(&server, "Kim Park", "kim@example.com").await;
    let (good, told) = run(&server.database, &["remove-name", NAME, "kim@example.com"]);
    assert!(!good && told.contains("[not_left_long_enough]"), "{told}");
    assert!(!told.contains("--yes"), "{told}");
    // Of somebody whose name is out it says so.
    let (good, told) = run(&server.database, &["remove-name", NAME, &zyx]);
    assert!(good && told.contains("taken out already"), "{told}");
    // And first it says what it would do.
    let command = |more: &[&str]| {
        let given = [&["remove-name", NAME, "wim@example.com"], more].concat();
        run(&server.database, &given)
    };
    let (good, told) = command(&[]);
    assert!(!good && told.contains("Nothing was changed"), "{told}");
    assert!(told.contains("Wim Vexley") && told.contains("[not_sure]"));
    assert!(told.contains("may keep their name by itself"), "{told}");
    assert!(told.contains("Wiki knows them as wim.vexley."), "{told}");
    let kept = owner.get(&format!("{HERE}/people/{wim}/name")).await.json();
    assert_eq!(kept["apps"][0]["app"]["name"], "wiki", "{kept}");
    assert_eq!(kept["apps"][0]["names"], json!(["wim.vexley"]), "{kept}");
    assert_eq!(kept["apps"][0]["given_id"], false, "{kept}");
    let (good, told) = command(&["--yes", "--json"]);
    assert!(good, "{told}");
    let told: Value = serde_json::from_str(&told).unwrap();
    assert_eq!(told["id"], wim.as_str());
    let all = said(&mut owner, &wim).await;
    assert!(!all.contains("Wim Vexley"), "{all}");
    // The log says that what apps call them stays, and not what that is.
    assert!(all.contains("and what apps call them stays"), "{all}");
    assert!(!all.contains("wim.vexley"), "{all}");
}
