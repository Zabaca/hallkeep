//! From an empty database to an owner, and an owner's way back in, against the running program.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use hallkeep_store::testing::without_tokens;
use serde_json::json;
use support::{ISSUER, Passkey, SESSION, Server, altered, link_in, owner, run};

#[tokio::test]
async fn an_empty_database_becomes_an_organization_with_its_owner_signed_in() {
    let mut server = Server::start().await;
    let mut browser = server.browser();
    let waiting = browser.get("/").await;
    assert_eq!(waiting.status, 503);
    assert!(waiting.body.contains("hallkeep setup-link"));

    // The link was printed at the start, and another one at the next.
    let first = link_in(&server.stop()).unwrap();
    server.start_again();
    let mut browser = server.browser();
    let page = browser.get(&first).await;
    assert_eq!(page.status, 200);
    assert!(page.body.contains("This address is permanent."));
    assert!(page.body.contains(ISSUER));

    // The first signing key takes a while, as on a small machine.
    let slowly = "CREATE FUNCTION slowly() RETURNS trigger LANGUAGE plpgsql AS
            $$ BEGIN PERFORM pg_sleep(1); RETURN NEW; END $$;
        CREATE TRIGGER slowly BEFORE INSERT ON signing_keys
            FOR EACH ROW EXECUTE FUNCTION slowly()";
    server.database.run(slowly).await;
    let mut passkey = Passkey::new();
    let done = browser.make(&first, owner(), &mut passkey).await;
    assert_eq!(done.onward(), "/");
    // Setup is not done before it is there, so that the first app can sign someone in.
    assert_eq!(browser.get("/oauth/keys").await.status, 200);
    let apps = browser.get("/apps").await;
    assert_eq!(apps.status, 200);
    for shown in ["Robin Vega", "owner of Northwind Dental"] {
        assert!(apps.body.contains(shown), "{}", apps.body);
    }
    let made = "SELECT origin || ' ' || passkey_domain FROM issuers";
    assert_eq!(
        server.database.value(made).await,
        "https://login.example.com login.example.com"
    );
    let keys = "SELECT count(*) FROM signing_keys WHERE state = 'active'";
    assert_eq!(server.database.value(keys).await, "1");

    // Now there is no setup: not with this link, not with the second, and no third is made.
    let second = link_in(&server.stop()).unwrap();
    assert_ne!(first, second);
    server.start_again();
    let mut browser = server.browser();
    for link in [&first, &second, "/setup/other"] {
        let page = browser.get(link).await;
        assert_eq!(page.status, 404);
        assert!(page.body.contains("There is no page here"));
        let started = browser.post(&format!("{link}/start"), &json!({})).await;
        assert_eq!(started.code(), "page_not_found");
    }
    let (good, said) = run(&server.database, &["setup-link"]);
    assert!(!good && said.contains("[already_set_up]"), "{said}");
    assert_eq!(link_in(&server.stop()), None);
}

#[tokio::test]
async fn setup_says_which_fields_are_wrong() {
    let server = Server::start().await;
    let link = server.setup_link();
    let mut browser = server.browser();
    let form = browser.get(&link).await.form_token();
    let data = json!({ "organization": " ", "address": "robin" });
    let sent = json!({ "form": form, "data": data });
    let answer = browser.post(&format!("{link}/start"), &sent).await;
    assert_eq!(
        (answer.status, answer.code().as_str()),
        (422, "fields_wrong")
    );
    let fields = answer.json()["fields"].clone();
    let names: Vec<_> = fields
        .as_array()
        .unwrap()
        .iter()
        .map(|field| &field["name"])
        .collect();
    assert_eq!(names, ["organization", "name", "address"]);
}

#[tokio::test]
async fn a_setup_link_is_refused_late_or_altered() {
    let server = Server::start().await;
    let (link, other) = (server.setup_link(), server.setup_link());
    let mut browser = server.browser();
    let mut passkey = Passkey::new();
    assert_eq!(browser.get(&altered(&link)).await.status, 404);

    // A step belongs to the link it was made with.
    let (form, asked) = browser.start(&link, owner()).await;
    let made = passkey.make(&asked["options"]);
    let moved = browser.finish(&other, &form, &asked, made).await;
    assert_eq!(moved.code(), "passkey_step_over");

    let (form, asked) = browser.start(&link, owner()).await;
    let made = passkey.make(&asked["options"]);
    server
        .database
        .run("UPDATE setup_links SET expires_at = now() - interval '1 minute'")
        .await;
    let late = browser.finish(&link, &form, &asked, made).await;
    assert_eq!((late.status, late.code().as_str()), (404, "link_over"));
    let page = browser.get(&link).await;
    assert_eq!(page.status, 404);
    assert!(page.body.contains("hallkeep setup-link"));
    assert_eq!(
        server.database.value("SELECT count(*) FROM people").await,
        "0"
    );
    assert!(!browser.cookies.contains_key(SESSION));
}

#[tokio::test]
async fn an_owner_without_their_passkey_gets_a_new_one_from_the_machine() {
    let server = Server::start().await;
    let (good, said) = run(&server.database, &["recover-owner"]);
    assert!(!good && said.contains("[not_set_up]"), "{said}");
    server.set_up().await;

    let nobody = ["recover-owner", "--address", "someone@example.com"];
    let (good, said) = run(&server.database, &nobody);
    assert!(!good && said.contains("[owner_unclear]"), "{said}");
    let shown = "robin@example.com  Robin Vega, Northwind Dental (--organization northwind-dental)";
    assert!(said.contains(shown), "{said}");
    // Who is no owner hears who can help.
    for says in [
        "No owner is shown with someone@example.com",
        "an admin of their organization, who starts a recovery",
        "make a link for its owner, who can then do that",
    ] {
        assert!(said.contains(says), "{said}");
    }
    let elsewhere = ["recover-owner", "--organization", "southwind"];
    let (good, said) = run(&server.database, &elsewhere);
    assert!(!good && said.contains("[owner_unclear]"), "{said}");
    let there = [
        "recover-owner",
        "--address",
        "robin@example.com",
        "--organization",
        "northwind-dental",
    ];
    let (good, said) = run(&server.database, &there);
    assert!(
        good && said.contains("Robin Vega (robin@example.com)"),
        "{said}"
    );
    let link = link_in(&said).unwrap();
    let mut browser = server.browser();
    // Looking at it, as a mail program does before anyone, does not use it up.
    for _ in 0..2 {
        let page = browser.get(&link).await;
        assert!(page.body.contains("Make a new passkey, Robin Vega"));
    }
    let mut passkey = Passkey::new();
    let old = json!({ "old": "remove" });
    let done = browser.make(&link, old, &mut passkey).await;
    assert_eq!(done.onward(), "/");
    assert_eq!(browser.get("/apps").await.status, 200);
    let again = browser.get(&link).await;
    assert_eq!(again.status, 404);
    assert!(again.body.contains("hallkeep recover-owner"));

    let mut elsewhere = server.browser();
    let signed_in = elsewhere.sign_in("/sign-in", &mut passkey).await;
    assert_eq!(signed_in.onward(), "/");
    let log = "SELECT string_agg(actor || ' ' || kind, ', ' ORDER BY id) FROM audit_log
        WHERE kind IN ('recovery_link_made', 'passkey_added')";
    assert_eq!(
        server.database.value(log).await,
        "person passkey_added, operator recovery_link_made, person passkey_added"
    );
}

#[tokio::test]
async fn a_recovery_link_is_refused_late_altered_or_with_another_links_step() {
    let server = Server::start().await;
    server.set_up().await;
    let link = || link_in(&run(&server.database, &["recover-owner"]).1).unwrap();
    let (one, two) = (link(), link());
    let mut browser = server.browser();
    let mut passkey = Passkey::new();
    assert_eq!(browser.get(&altered(&one)).await.status, 404);

    let old = json!({ "old": "remove" });
    let (form, asked) = browser.start(&one, old.clone()).await;
    let made = passkey.make(&asked["options"]);
    let moved = browser.finish(&two, &form, &asked, made).await;
    assert_eq!(moved.code(), "passkey_step_over");

    let (form, asked) = browser.start(&one, old).await;
    let made = passkey.make(&asked["options"]);
    server
        .database
        .run("UPDATE recovery_links SET expires_at = now() - interval '1 minute'")
        .await;
    let late = browser.finish(&one, &form, &asked, made).await;
    assert_eq!(late.code(), "link_over");
    assert_eq!(
        server.database.value("SELECT count(*) FROM passkeys").await,
        "1"
    );
}

/// Refusal R14.
#[tokio::test]
async fn no_header_of_a_visitor_changes_a_link() {
    let server = Server::start().await;
    let setup = server.setup_link();
    let hostile = |browser: support::Browser| {
        browser
            .with("host", "evil.example.net")
            .with("x-forwarded-host", "evil.example.net")
            .with("x-forwarded-proto", "http")
            .with("x-forwarded-prefix", "/evil")
            .with("forwarded", "host=evil.example.net;proto=http")
    };
    let mut browser = hostile(server.browser());
    let mut passkey = Passkey::new();
    let mut seen = vec![browser.get("/").await, browser.get(&setup).await];
    assert!(seen[1].body.contains(ISSUER));
    seen.push(browser.make(&setup, owner(), &mut passkey).await);
    let recover = link_in(&run(&server.database, &["recover-owner"]).1).unwrap();
    for path in [
        "/",
        "/apps",
        "/passkeys/new",
        &recover,
        "/no-access",
        "/none",
    ] {
        seen.push(browser.get(path).await);
    }
    seen.push(browser.sign_out().await);
    seen.push(browser.get("/apps").await);
    seen.push(browser.sign_in("/sign-in", &mut passkey).await);
    assert_eq!(seen.last().unwrap().onward(), "/");
    for page in seen {
        let all = format!("{} {:?} {}", page.status, page.headers, page.body);
        assert!(!without_tokens(&all).contains("evil"), "{all}");
        // Each address in a page is the issuer's own, or has no host.
        for start in ["href=\"", "action=\"", "data-steps=\"", "src=\""] {
            for link in page.body.split(start).skip(1) {
                let own = link.starts_with(&format!("{ISSUER}/"));
                let bare = link.starts_with('/') && !link.starts_with("//");
                assert!(own || bare || link.starts_with('#'), "{link}");
            }
        }
        if (300..400).contains(&page.status) {
            page.onward();
        }
    }
}
