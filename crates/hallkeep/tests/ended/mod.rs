//! How long an app keeps someone signed in, and what ends it (ticket 11).

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::{Path, State};
use hallkeep_store::testing::without_tokens;
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tokio::time::sleep;

use super::*;

pub const OFFLINE: &str = "openid email groups offline_access";

/// An app that keeps people signed in, and that people come back to after signing out.
pub async fn connect_offline(server: &Server, name: &str, secret: bool) -> App {
    let app = connect(server, name, secret).await;
    let set = format!(
        "UPDATE oidc_connections SET offline_access = true,
            logout_addresses = '{{{}}}' WHERE app_id = '{}'",
        bye(&app),
        app.id
    );
    server.database.run(set).await;
    app
}

fn bye(app: &App) -> String {
    app.redirect.replace("/callback", "/bye")
}

impl App {
    /// Signs in someone who is signed in to Hallkeep, with a refresh token.
    pub async fn open(&self, server: &Server, browser: &mut Browser) -> Value {
        let page = shown(browser, &self.asking(&[("scope", OFFLINE)])).await;
        self.tokens(server, &self.code(&page)).await
    }

    pub async fn refresh(&self, server: &Server, token: &Value, changes: &[(&str, &str)]) -> Page {
        self.post(server, "/oauth/token", {
            let mut fields = vec![
                ("grant_type", "refresh_token"),
                ("refresh_token", token.as_str().unwrap()),
            ];
            fields.extend(changes);
            fields
        })
        .await
    }

    /// One that has to go well.
    pub async fn next(&self, server: &Server, tokens: &Value) -> Value {
        let page = self.refresh(server, &tokens["refresh_token"], &[]).await;
        assert_eq!(page.status, 200, "{}", page.body);
        page.json()
    }

    /// The error of one that is refused, and why it was, by the log.
    async fn refused(&self, server: &Server, tokens: &Value) -> (String, Value) {
        let page = self.refresh(server, &tokens["refresh_token"], &[]).await;
        let (status, error) = refused(&page);
        assert_eq!(status, 400, "{}", page.body);
        (error, noted(server, &page).await)
    }

    async fn post(&self, server: &Server, path: &str, mut fields: Vec<(&str, &str)>) -> Page {
        if self.secret.is_none() {
            fields.push(("client_id", &self.client_id));
        }
        let send = || async { self.caller(server).send_form(path, &fields).await };
        answered(send).await
    }

    async fn about(&self, server: &Server, token: &Value) -> Value {
        let fields = vec![("token", token.as_str().unwrap())];
        let page = self.post(server, "/oauth/introspect", fields).await;
        assert_eq!(page.status, 200, "{}", page.body);
        page.json()
    }

    pub async fn revoke(&self, server: &Server, token: &str) -> Page {
        self.post(server, "/oauth/revoke", vec![("token", token)])
            .await
    }

    /// Where the app sends someone who signs out there.
    pub fn signing_out(&self, tokens: &Value, changes: &[(&str, &str)]) -> String {
        let fields = vec![
            ("id_token_hint", tokens["id_token"].as_str().unwrap().into()),
            ("post_logout_redirect_uri", bye(self)),
            ("state", "a&b".to_owned()),
        ];
        address("/oauth/sign-out", &changed(fields, changes))
    }
}

fn address(path: &str, fields: &[(String, String)]) -> String {
    let mut url = Url::parse(ISSUER).unwrap();
    url.query_pairs_mut().extend_pairs(fields);
    format!("{path}?{}", url.query().unwrap_or_default())
}

async fn is_open(server: &Server, tokens: &Value) -> bool {
    let asked = answered(|| userinfo(server, &tokens["access_token"])).await;
    asked.status == 200
}

/// Refusal R3 beside it: a refresh token is given only to an app that is set to have one and asks.
#[tokio::test]
async fn an_app_keeps_someone_signed_in_with_what_is_true_today() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    for secret in [true, false] {
        let name = if secret { "Wiki" } else { "Tool" };
        let app = connect(&server, name, secret).await;
        let without = app.open(&server, &mut browser).await;
        assert_eq!(without["scope"], "openid email groups");
        assert!(without.get("refresh_token").is_none(), "{without}");
        let set = "UPDATE oidc_connections SET offline_access = true, groups_in_id_token = true";
        server.database.run(set).await;
        let page = browser.get(&app.asking(&[])).await;
        let without = app.tokens(&server, &app.code(&page)).await;
        assert!(without.get("refresh_token").is_none(), "{without}");

        let first = app.open(&server, &mut browser).await;
        assert_eq!(first["scope"], OFFLINE);
        let joins = format!(
            "INSERT INTO groups (id, organization_id, name, title)
            SELECT gen_random_uuid(), id, 'group-{0}', 'Staff' FROM organizations;
            INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT g.organization_id, g.id, m.id FROM groups g, memberships m
            WHERE g.name = 'group-{0}'",
            name.to_lowercase()
        );
        server.database.run(joins).await;
        let second = app.next(&server, &first).await;
        assert_eq!(
            (&second["token_type"], &second["scope"]),
            (&json!("Bearer"), &json!(OFFLINE))
        );
        assert_ne!(second["refresh_token"], first["refresh_token"]);
        let before = claims(&server, &app, &first["id_token"], "JWT").await;
        let after = claims(&server, &app, &second["id_token"], "JWT").await;
        for same in ["sub", "sid", "auth_time", "aud", "acr", "amr"] {
            assert_eq!(before[same], after[same], "{same}");
        }
        // It answers no request that had one.
        assert!(after.get("nonce").is_none());
        let group = json!(format!("group-{}", name.to_lowercase()));
        let groups = |claims: &Value| claims["groups"].as_array().unwrap().contains(&group);
        assert!(!groups(&before) && groups(&after), "{before} {after}");
        assert!(is_open(&server, &second).await);

        // With fewer scopes it says less, that one time.
        let token = &second["refresh_token"];
        let page = app
            .refresh(&server, token, &[("scope", "openid email")])
            .await;
        let less = page.json();
        assert_eq!(less["scope"], "openid email");
        let id = claims(&server, &app, &less["id_token"], "JWT").await;
        assert!(id.get("groups").is_none(), "{id}");
        let told = userinfo(&server, &less["access_token"]).await.json();
        assert!(told.get("groups").is_none(), "{told}");
        // More than was given is refused, and the token is as good as before.
        let token = &less["refresh_token"];
        let used = "SELECT count(used_at) FROM refresh_tokens";
        let before = server.database.value(used).await;
        let page = app.refresh(&server, token, &[("scope", "roles")]).await;
        assert_eq!(server.database.value(used).await, before);
        assert_eq!(refused(&page), (400, "invalid_scope".to_owned()));
        assert_eq!(noted(&server, &page).await["why"], "refresh_scope");
        let all = app.next(&server, &less).await;
        assert_eq!(all["scope"], OFFLINE);
    }
}

/// Refusal R3. Each is good but for one thing.
#[tokio::test]
async fn a_refresh_token_counts_once_in_time_and_for_its_own_app() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let wiki = connect_offline(&server, "Wiki", true).await;
    let crm = connect_offline(&server, "Crm", true).await;
    let grant = "invalid_grant".to_owned();
    let mut open = async || wiki.open(&server, &mut browser).await;

    // The answer was lost: the same comes again, and nobody is signed out.
    let first = open().await;
    let second = wiki.next(&server, &first).await;
    let again = wiki.next(&server, &first).await;
    assert_eq!(second["refresh_token"], again["refresh_token"]);
    let third = wiki.next(&server, &again).await;
    // Now nothing can have been lost, so whoever sends it again is not to be trusted.
    let other = open().await;
    let page = wiki.refresh(&server, &first["refresh_token"], &[]).await;
    assert_eq!(refused(&page), (400, grant.clone()));
    let said = noted(&server, &page).await;
    assert_eq!(
        (&said["kind"], &said["by"]),
        (&json!("refresh_replayed"), &json!("Robin Vega"))
    );
    for tokens in [&third, &second, &first] {
        let (error, said) = wiki.refused(&server, tokens).await;
        assert_eq!(
            (error, &said["why"]),
            (grant.clone(), &json!("refresh_over"))
        );
        assert!(!is_open(&server, tokens).await);
    }
    assert!(is_open(&server, &other).await);

    // Another app's: it hears no more than of one that is none, and spoils nothing.
    let page = crm.refresh(&server, &other["refresh_token"], &[]).await;
    let none = RandomToken::new(TokenKind::Refresh).unwrap();
    let unknown = crm.refresh(&server, &json!(none.expose()), &[]).await;
    assert_eq!(refused(&page), (400, grant.clone()));
    assert_eq!(
        page.json()["error_description"],
        unknown.json()["error_description"]
    );
    let why = async |page: &Page| noted(&server, page).await["why"].clone();
    assert_eq!(noted(&server, &page).await["by"], "Robin Vega");
    assert_eq!(why(&page).await, "refresh_of_another_app");
    assert_eq!(why(&unknown).await, "refresh_unknown");
    // In the name of an app without a secret anybody can make one up, so nothing is written of it.
    let phone = connect_offline(&server, "Phone", false).await;
    let written = server.database.value("SELECT count(*) FROM audit_log");
    let written = written.await;
    let altered = support::altered(other["refresh_token"].as_str().unwrap());
    for wrong in [
        altered.as_str(),
        "nonsense",
        other["access_token"].as_str().unwrap(),
    ] {
        let page = phone.refresh(&server, &json!(wrong), &[]).await;
        assert_eq!(refused(&page), (400, grant.clone()));
        assert_eq!(page.json().get("reference"), None);
        // Of an app that has shown its secret, whoever looks after it is told, without what was sent.
        let page = wiki.refresh(&server, &json!(wrong), &[]).await;
        assert_eq!(refused(&page), (400, grant.clone()));
        let said = noted(&server, &page).await;
        assert_eq!(
            (&said["why"], &said["sent"]),
            (&json!("refresh_unknown"), &Value::Null)
        );
    }
    let now = server.database.value("SELECT count(*) FROM audit_log");
    let now: u32 = now.await.parse().unwrap();
    assert_eq!(now, written.parse::<u32>().unwrap() + 3);
    let page = wiki.refresh(&server, &json!(""), &[]).await;
    assert_eq!(refused(&page), (400, "invalid_request".to_owned()));
    // With another app's secret, and with none.
    let mut fields = vec![
        ("grant_type".to_owned(), "refresh_token".to_owned()),
        (
            "refresh_token".to_owned(),
            other["refresh_token"].as_str().unwrap().to_owned(),
        ),
        ("client_id".to_owned(), wiki.client_id.clone()),
    ];
    for secret in [None, crm.secret.clone()] {
        fields.extend(secret.map(|secret| ("client_secret".to_owned(), secret)));
        let page = send(&mut server.browser(), "/oauth/token", &fields).await;
        assert_eq!(refused(&page), (401, "invalid_client".to_owned()));
    }
    let other = wiki.next(&server, &other).await;

    // The app is set to have none any more.
    let set = |set: &str| format!("UPDATE oidc_connections SET offline_access = {set}");
    server.database.run(set("false")).await;
    let page = wiki.refresh(&server, &other["refresh_token"], &[]).await;
    assert_eq!(refused(&page), (400, "unauthorized_client".to_owned()));
    assert_eq!(why(&page).await, "refresh_not_allowed");
    server.database.run(set("true")).await;
    let other = wiki.next(&server, &other).await;

    // Late.
    let late = "UPDATE refresh_tokens SET expires_at = now() - interval '1 second'
        WHERE used_at IS NULL";
    server.database.run(late).await;
    let (error, said) = wiki.refused(&server, &other).await;
    assert_eq!((error, &said["why"]), (grant, &json!("refresh_expired")));
}

/// Of 50 at once all get the same next token, and of 50 that come too late none gets anything.
#[tokio::test(flavor = "multi_thread")]
async fn of_50_refreshes_at_once_one_family_is_left() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    let first = app.open(&server, &mut browser).await;
    let token = first["refresh_token"].as_str().unwrap().to_owned();
    let fifty = async || {
        let mut tries = JoinSet::new();
        for _ in 0..50 {
            let (caller, token) = (app.caller(&server), token.clone());
            tries.spawn(answered(move || {
                let (mut caller, token) = (caller.clone(), token.clone());
                async move {
                    let fields = [("grant_type", "refresh_token"), ("refresh_token", &token)];
                    caller.send_form("/oauth/token", &fields).await
                }
            }));
        }
        tries.join_all().await
    };
    let next: std::collections::BTreeSet<_> = fifty()
        .await
        .into_iter()
        .map(|page| {
            assert_eq!(page.status, 200, "{}", page.body);
            page.json()["refresh_token"].to_string()
        })
        .collect();
    assert_eq!(next.len(), 1);
    // The database does not let that time change, which is switched off here.
    let used = "SET LOCAL session_replication_role = replica;
        UPDATE refresh_tokens SET used_at = used_at - interval '1 minute'";
    server.database.run(used).await;
    for page in fifty().await {
        assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));
    }
    assert!(!is_open(&server, &first).await);
    let replayed = "SELECT count(*) FROM audit_log WHERE kind = 'refresh_replayed'";
    assert_eq!(server.database.value(replayed).await, "1");
}

/// Refusal R21 at each refresh, also when it is lost while the app asks.
#[tokio::test]
async fn access_is_asked_for_again_at_each_refresh() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    let mut tokens = app.open(&server, &mut browser).await;
    let gives = "INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), a.organization_id, a.id, m.id FROM apps a, memberships m";
    for (takes, gives) in [
        ("DELETE FROM access", gives),
        (
            r#"UPDATE organizations SET rules = '{"methods": ["outside_login"]}'"#,
            "UPDATE organizations SET rules = '{}'",
        ),
    ] {
        server.database.run(takes).await;
        let (error, said) = app.refused(&server, &tokens).await;
        assert_eq!(
            (error.as_str(), &said["kind"]),
            ("invalid_grant", &json!("app_refused"))
        );
        // What was given is as if the answer had been lost.
        server.database.run(gives).await;
        tokens = app.next(&server, &tokens).await;
    }
    let asked = app.refresh(&server, &tokens["refresh_token"], &[]);
    let page = lose_access_meanwhile(&server, asked).await;
    assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));
    // An end is for good, unlike access.
    server.database.run(gives).await;
    let tokens = app.next(&server, &tokens).await;
    let ends = "UPDATE memberships SET ended_at = now()";
    server.database.run(ends).await;
    let (error, _) = app.refused(&server, &tokens).await;
    assert_eq!(error, "invalid_grant");
}

/// An app that is open to several organizations tells their people apart by this, so it is always told
/// it, and only of the one that they came through.
#[tokio::test]
async fn an_app_is_told_through_which_organization_someone_came_and_that_stays() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    let own = "SELECT organization_id FROM apps";
    let own = server.database.value(own).await;
    let name = format!("SELECT name FROM organizations WHERE id = '{own}'");
    let name = server.database.value(name).await;
    let title = format!("SELECT title FROM organizations WHERE id = '{own}'");
    let title = server.database.value(title).await;
    let told = async |tokens: &Value| {
        let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
        let info = userinfo(&server, &tokens["access_token"]).await.json();
        assert_eq!(id["organization"], info["organization"]);
        // An API that checks the token by itself, or asks about it, can tell them apart too.
        let access = claims(&server, &app, &tokens["access_token"], "at+jwt").await;
        let about = app.about(&server, &tokens["access_token"]).await;
        for says in [&access, &about] {
            let which = json!({ "id": id["organization"]["id"] });
            assert_eq!(says["organization"], which, "{says}");
        }
        // Nothing of any other is anywhere.
        let all = format!("{id} {info} {access} {about}");
        (id["organization"].clone(), all)
    };
    // Open to one, and asked for nothing.
    let page = browser.get(&app.asking(&[("scope", "openid")])).await;
    let tokens = app.tokens(&server, &app.code(&page)).await;
    let expected = json!({ "id": own, "name": name, "title": title });
    assert_eq!(told(&tokens).await.0, expected);

    let south = second_organization(&server, &app).await;
    let mut open = Vec::new();
    for (through, name, title, other) in [
        (
            &own,
            name.as_str(),
            title.as_str(),
            [&south, "southwind", "Southwind <Dental>"],
        ),
        (
            &south,
            "southwind",
            "Southwind <Dental>",
            [&own, name.as_str(), title.as_str()],
        ),
    ] {
        let to = browser.get(&app.asking(&[("scope", OFFLINE)])).await;
        let choice = format!("{}&through={through}", to.onward());
        let page = browser.get(&choice).await;
        let first = app.tokens(&server, &app.code(&page)).await;
        let next = app.next(&server, &first).await;
        let narrow = [("scope", "openid")];
        let narrow = app.refresh(&server, &next["refresh_token"], &narrow).await;
        let narrow = narrow.json();
        for tokens in [&first, &next, &narrow] {
            let (organization, all) = told(tokens).await;
            let expected = json!({ "id": through, "name": name, "title": title });
            assert_eq!(organization, expected);
            assert!(!other.iter().any(|other| all.contains(*other)), "{all}");
        }
        // The answer about a refresh token names it too: the one of the sign-in, and not the app's owner.
        let about = app.about(&server, &narrow["refresh_token"]).await;
        assert_eq!(about["organization"], json!({ "id": through }), "{about}");
        open.push(narrow);
    }
    // Access through the other is as good as ever, and is not taken in its place.
    let ends = format!("DELETE FROM access WHERE organization_id = '{south}'");
    server.database.run(ends).await;
    let (error, said) = app.refused(&server, &open[1]).await;
    assert_eq!(error, "invalid_grant");
    assert_eq!(said["reason"], "no_access", "{said}");
    assert!(!is_open(&server, &open[1]).await);
    // What it is called is as it is now, and its id stays.
    let called = format!("UPDATE organizations SET title = 'North <b>' WHERE id = '{own}'");
    server.database.run(called).await;
    let next = app.next(&server, &open[0]).await;
    let expected = json!({ "id": own, "name": name, "title": "North <b>" });
    assert_eq!(told(&next).await.0, expected);
}

/// What signing out of Hallkeep ends, also for a code that was given just before.
#[tokio::test]
async fn signing_out_of_hallkeep_ends_the_sign_ins_to_apps() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let wiki = connect_offline(&server, "Wiki", true).await;
    let lasting = connect_offline(&server, "Sync", true).await;
    let outlasts = format!(
        "UPDATE oidc_connections SET outlasts_sign_out = true WHERE app_id = '{}'",
        lasting.id
    );
    server.database.run(outlasts).await;

    // Signing in again is not signing out.
    let tokens = wiki.open(&server, &mut browser).await;
    let path = wiki.asking(&[("prompt", "login")]);
    wiki.code(&through_sign_in(&mut browser, &mut passkey, &path).await);
    let tokens = wiki.next(&server, &tokens).await;

    let kept = lasting.open(&server, &mut browser).await;
    let code = wiki.code(&browser.get(&wiki.asking(&[])).await);
    let mut elsewhere = server.browser();
    elsewhere.sign_in("/sign-in", &mut passkey).await;
    let other = wiki.open(&server, &mut elsewhere).await;
    assert_eq!(browser.sign_out().await.onward(), "/sign-in?signed-out");

    let page = wiki.exchange(&server, &code, &[]).await;
    assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));
    assert_eq!(noted(&server, &page).await["why"], "code_over");
    let (_, said) = wiki.refused(&server, &tokens).await;
    assert_eq!(said["why"], "refresh_over");
    assert!(!is_open(&server, &tokens).await);
    // Another browser of the same person, and an app that is set to go on.
    assert!(is_open(&server, &other).await);
    lasting.next(&server, &kept).await;
}

/// The session at Hallkeep is long over, and the apps went on by themselves.
#[tokio::test]
async fn signing_out_after_days_ends_what_the_apps_kept_going() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let wiki = connect_offline(&server, "Wiki", true).await;
    let crm = connect_offline(&server, "Crm", true).await;
    for by_the_app in [false, true] {
        let mut browser = server.browser();
        browser.sign_in("/sign-in", &mut passkey).await;
        let one = wiki.open(&server, &mut browser).await;
        let two = crm.open(&server, &mut browser).await;
        let away = "UPDATE sessions SET last_seen_at = now() - interval '20 days',
            created_at = now() - interval '20 days', expires_at = now() - interval '1 day'
            WHERE expires_at > now()";
        server.database.run(away).await;
        assert_eq!(browser.get("/apps").await.onward(), "/sign-in");
        let one = wiki.next(&server, &one).await;
        let two = crm.next(&server, &two).await;

        if by_the_app {
            // It is this browser's own, so nobody is asked.
            let typed = SESSION.replace("session", "typed");
            browser.cookies.insert(typed.clone(), "a.b".to_owned());
            let page = browser.get(&wiki.signing_out(&one, &[])).await;
            assert!(page.header("location").starts_with(&bye(&wiki)));
            assert!(!browser.cookies.contains_key(SESSION));
            // Nor does the next one there read whose address was typed.
            assert!(!browser.cookies.contains_key(&typed));
        } else {
            // To look at the page ends nothing, and it does not say who it was.
            let page = browser.get("/sign-out").await;
            assert_eq!(page.status, 200);
            assert!(page.body.contains("Do you want to sign out?"));
            assert!(page.body.contains("are still signed in"), "{}", page.body);
            let read = without_tokens(&page.body);
            assert!(!read.contains("Robin"), "{}", page.body);
            assert_eq!(browser.get("/oauth/signed-out").await.onward(), "/sign-out");
            assert!(is_open(&server, &one).await);
            let form = format!("form={}", page.form_token());
            let to = browser.submit("/sign-out", form).await.onward();
            assert_eq!(to, "/sign-in?signed-out");
        }
        for (app, tokens) in [(&wiki, &one), (&crm, &two)] {
            assert!(!is_open(&server, tokens).await);
            let (_, said) = app.refused(&server, tokens).await;
            assert_eq!(said["why"], "refresh_over");
        }
        let after = browser.get("/sign-out").await.onward();
        assert_eq!(after, "/sign-in?signed-out");
    }
}

#[tokio::test]
async fn an_app_gives_back_and_asks_about_its_own_tokens_only() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let wiki = connect_offline(&server, "Wiki", true).await;
    let crm = connect_offline(&server, "Crm", true).await;
    let tool = connect_offline(&server, "Tool", false).await;
    let nothing = json!({ "active": false });
    let tokens = wiki.open(&server, &mut browser).await;
    let id = claims(&server, &wiki, &tokens["id_token"], "JWT").await;
    for kind in ["access_token", "refresh_token"] {
        let about = wiki.about(&server, &tokens[kind]).await;
        assert_eq!(about["active"], true, "{kind}");
        for (name, expected) in [
            ("sub", &id["sub"]),
            ("sid", &id["sid"]),
            ("scope", &json!(OFFLINE)),
            ("client_id", &json!(wiki.client_id)),
            ("organization", &json!({ "id": id["organization"]["id"] })),
        ] {
            assert_eq!(&about[name], expected, "{kind} {name}");
        }
        assert!(about["exp"].as_i64() > Some(OffsetDateTime::now_utc().unix_timestamp()));
        // It is good, and it is not theirs.
        assert_eq!(crm.about(&server, &tokens[kind]).await, nothing);
        let page = crm.revoke(&server, tokens[kind].as_str().unwrap()).await;
        assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));
        let said = noted(&server, &page).await;
        assert_eq!(said["why"], "token_of_another_app");
        // What a refresh token says of whose it is; an access token is not looked up for that.
        let named = said["by"] == "Robin Vega";
        assert_eq!(named, kind == "refresh_token", "{said}");
    }
    assert!(is_open(&server, &tokens).await);
    for wrong in [&tokens["id_token"], &json!("nonsense")] {
        assert_eq!(wiki.about(&server, wrong).await, nothing);
        let page = wiki.revoke(&server, wrong.as_str().unwrap()).await;
        assert_eq!((page.status, page.body.as_str()), (200, ""));
    }
    assert!(is_open(&server, &tokens).await);
    // Without a secret anyone could ask about what they found.
    let token = tokens["access_token"].as_str().unwrap();
    let page = tool
        .post(&server, "/oauth/introspect", vec![("token", token)])
        .await;
    assert_eq!(refused(&page), (401, "invalid_client".to_owned()));
    for path in ["/oauth/introspect", "/oauth/revoke"] {
        let page = wiki.post(&server, path, vec![]).await;
        assert_eq!(refused(&page), (400, "invalid_request".to_owned()));
        let nobody = || async { server.browser().send_form(path, &[("token", token)]).await };
        let page = answered(nobody).await;
        assert_eq!(refused(&page), (401, "invalid_client".to_owned()));
    }

    // Used, and gone with their access.
    let next = wiki.next(&server, &tokens).await;
    assert_eq!(wiki.about(&server, &tokens["refresh_token"]).await, nothing);
    server.database.run("DELETE FROM access").await;
    for kind in ["access_token", "refresh_token"] {
        assert_eq!(wiki.about(&server, &next[kind]).await, nothing);
    }
    let gives = "INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), a.organization_id, a.id, m.id FROM apps a, memberships m";
    server.database.run(gives).await;

    // Either token given back ends the whole sign-in, and that once.
    for (app, kind) in [
        (&wiki, "access_token"),
        (&wiki, "refresh_token"),
        (&tool, "refresh_token"),
    ] {
        let tokens = app.open(&server, &mut browser).await;
        let others = app.open(&server, &mut browser).await;
        for _ in 0..2 {
            let page = app.revoke(&server, tokens[kind].as_str().unwrap()).await;
            assert_eq!((page.status, page.body.as_str()), (200, ""));
        }
        assert!(!is_open(&server, &tokens).await);
        assert_eq!(app.refused(&server, &tokens).await.1["why"], "refresh_over");
        assert!(is_open(&server, &others).await);
    }
    let noted = "SELECT count(*) FROM audit_log WHERE kind = 'app_signed_out'";
    assert_eq!(server.database.value(noted).await, "3");
}

/// Signing out that begins at the app, by whoever it is that sits there.
#[tokio::test]
async fn an_app_signs_someone_out_and_has_them_back() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    let crm = connect_offline(&server, "Crm", true).await;
    let back = format!("{}?state=a%26b", bye(&app));
    for as_form in [false, true] {
        let mut browser = server.browser();
        browser.sign_in("/sign-in", &mut passkey).await;
        let tokens = app.open(&server, &mut browser).await;
        let other = crm.open(&server, &mut browser).await;
        let mut path = app.signing_out(&tokens, &[("client_id", &app.client_id)]);
        if as_form {
            // What a browser does with cookies that are `SameSite=Lax`.
            let mut form = server.browser().with("origin", "https://wiki.example.com");
            let fields = Url::parse(ISSUER).unwrap().join(&path).unwrap();
            let fields: Vec<_> = fields.query_pairs().into_owned().collect();
            let page = send(&mut form, "/oauth/sign-out", &fields).await;
            assert_eq!(page.status, 303);
            assert!(is_open(&server, &tokens).await);
            path = page.onward();
        }
        let page = browser.get(&path).await;
        assert_eq!((page.status, page.header("location")), (303, back.as_str()));
        assert!(!browser.cookies.contains_key(SESSION));
        assert!(!is_open(&server, &tokens).await);
        assert!(!is_open(&server, &other).await);
        // Once more, with nobody signed in. What somebody typed there before goes too: the next one would read it.
        let typed = || "__Host-hk_typed".to_owned();
        browser.cookies.insert(typed(), "a.b".to_owned());
        let page = browser.get(&path).await;
        assert_eq!((page.status, page.header("location")), (303, back.as_str()));
        assert!(!browser.cookies.contains_key(&typed()));
        // Without an address the last page is ours.
        let path = app.signing_out(&tokens, &[("post_logout_redirect_uri", ""), ("state", "")]);
        let page = browser.get(&path).await;
        assert_eq!(page.status, 200, "{}", page.body);
        assert!(page.body.contains("You are signed out"));
        assert!(!page.body.contains("Go back to"));
    }
    // The other session of the same person goes on.
    assert_eq!(browser.get("/apps").await.status, 200);
}

/// Any site can send a browser here, so without an ID token of theirs a person is asked.
#[tokio::test]
async fn whoever_did_not_say_so_is_asked_before_they_are_signed_out() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let mut colleague = colleague(&server).await;
    let app = connect_offline(&server, "Wiki", true).await;
    let own = app.open(&server, &mut browser).await;
    let theirs = app.open(&server, &mut colleague).await;
    // The same person at another browser, once while that goes on and once when it is over.
    let mut elsewhere = server.browser();
    elsewhere.sign_in("/sign-in", &mut passkey).await;
    let open = app.open(&server, &mut elsewhere).await;
    let over = app.open(&server, &mut elsewhere).await;
    app.revoke(&server, over["refresh_token"].as_str().unwrap())
        .await;
    let whole = format!("{}?state=a%26b", bye(&app));
    for (path, app_known) in [
        ("/oauth/sign-out".to_owned(), false),
        // Whose address this is, nobody said.
        (app.signing_out(&own, &[("id_token_hint", "")]), false),
        (
            app.signing_out(
                &own,
                &[("id_token_hint", ""), ("client_id", &app.client_id)],
            ),
            true,
        ),
        // Someone else sits here than the app means.
        (app.signing_out(&theirs, &[]), true),
        (app.signing_out(&open, &[]), true),
        (app.signing_out(&over, &[]), true),
    ] {
        let mut browser = server.browser();
        browser.sign_in("/sign-in", &mut passkey).await;
        let to = browser.get(&path).await.onward();
        let page = browser.get(&to).await;
        assert_eq!(page.status, 200, "{path}: {}", page.body);
        assert!(page.body.contains("Do you want to sign out?"));
        assert!(page.body.contains("You are signed in as <b>Robin Vega</b>"));
        assert_eq!(page.body.contains("Wiki sent you here"), app_known);
        assert_eq!(page.header("content-security-policy"), support::POLICY);
        // Nothing has ended yet, and going on by hand leads back.
        assert_eq!(browser.get("/apps").await.status, 200);
        let by_hand = to.replace("/sign-out", "/oauth/signed-out");
        assert_eq!(browser.get(&by_hand).await.onward(), "/sign-out");

        let form = page.form_token();
        let request = to.split_once("request=").map(|(_, request)| request);
        assert_eq!(request.is_some(), app_known);
        let sent = match request {
            Some(request) => format!("form={form}&request={request}&back=yes"),
            None => format!("form={form}"),
        };
        let to = browser.submit("/sign-out", sent).await.onward();
        assert_eq!(browser.get("/apps").await.onward(), "/sign-in");
        let page = browser.get(&to).await;
        assert_eq!(page.status, 200, "{}", page.body);
        assert!(page.body.contains("signed out"), "{}", page.body);
        // A link and no redirect: a page of ours sends no form that ends at an app.
        let link = whole.replace('&', "&#38;");
        assert_eq!(page.body.contains(&link), app_known, "{}", page.body);
    }
    // The one that the app named is signed out of the app all the same, and of nothing else.
    assert!(!is_open(&server, &theirs).await);
    assert_eq!(colleague.get("/apps").await.status, 200);
    assert!(!is_open(&server, &open).await);
    assert_eq!(elsewhere.get("/apps").await.status, 200);
    // Nobody at all is signed in: there is nothing to ask, and nowhere that they are sent.
    let path = app.signing_out(&own, &[("id_token_hint", "")]);
    let page = server.browser().get(&path).await;
    assert!(page.status == 200 && page.body.contains("You are signed out"));
    let sign_in = server.browser().get("/sign-out").await.onward();
    assert_eq!(sign_in, "/sign-in?signed-out");
}

/// Refusal R7: each request has one thing wrong with it. Nothing is ended and nobody is sent on.
#[tokio::test]
async fn a_request_to_sign_out_with_something_wrong_ends_nothing() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    let crm = connect_offline(&server, "Crm", true).await;
    let own = app.open(&server, &mut browser).await;
    let theirs = crm.open(&server, &mut browser).await;
    let altered = support::altered(own["id_token"].as_str().unwrap());
    let long = format!("https://wiki.example.com/{}", "a".repeat(100));
    let none = AppId::new().to_string();
    for (change, why) in [
        (("id_token_hint", altered.as_str()), "sign_out_hint"),
        (("id_token_hint", "nonsense"), "sign_out_hint"),
        (
            ("id_token_hint", own["access_token"].as_str().unwrap()),
            "sign_out_hint",
        ),
        // Good, and another app's than says it is asking.
        (("client_id", crm.client_id.as_str()), "sign_out_hint"),
        // Good, and another app's than the address is of.
        (
            ("id_token_hint", theirs["id_token"].as_str().unwrap()),
            "sign_out_address",
        ),
        (
            ("post_logout_redirect_uri", app.redirect.as_str()),
            "sign_out_address",
        ),
        (
            ("post_logout_redirect_uri", long.as_str()),
            "sign_out_address",
        ),
        (
            ("post_logout_redirect_uri", "https://wiki.example.com/bye/"),
            "sign_out_address",
        ),
        (("state", "a\0b"), "unreadable"),
    ] {
        let page = browser.get(&app.signing_out(&own, &[change])).await;
        assert_eq!((page.status, page.header("location")), (400, ""), "{why}");
        assert!(page.body.contains("could not sign you out here"));
        assert!(page.body.contains("href=\"/sign-out\""));
        assert_eq!(page.header("content-security-policy"), support::POLICY);
        assert_eq!(logged(&server, &page).await["why"], why, "{change:?}");
    }
    let unknown = [("id_token_hint", ""), ("client_id", none.as_str())];
    let page = browser.get(&app.signing_out(&own, &unknown)).await;
    assert_eq!(logged(&server, &page).await["why"], "app_unknown");
    let path = app.signing_out(&own, &[]);
    let mut other = server.browser().with("content-type", "text/plain");
    let page = other.send_form("/oauth/sign-out", &[]).await;
    assert_eq!(page.status, 400);
    assert_eq!(browser.head(&path).await.status, 405);
    assert!(is_open(&server, &own).await && is_open(&server, &theirs).await);
    assert_eq!(browser.get("/apps").await.status, 200);
    // With nothing wrong it does what it says.
    browser.get(&path).await.header("location");
    assert!(!is_open(&server, &own).await);
}

/// What apps are told at `/<name>`, with the answer that each gets.
#[derive(Clone, Default)]
struct Told {
    got: Arc<Mutex<Vec<(String, String)>>>,
    answer: Arc<AtomicU16>,
}

impl Told {
    /// Listens on this machine, and gives the address.
    async fn listen(&self) -> String {
        async fn take(
            State(told): State<Told>,
            Path(name): Path<String>,
            body: String,
        ) -> Response {
            if name == "silent" {
                std::future::pending::<()>().await;
            }
            told.got.lock().unwrap().push((name, body));
            StatusCode::from_u16(told.answer.load(Ordering::SeqCst))
                .unwrap()
                .into_response()
        }
        self.answer.store(200, Ordering::SeqCst);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let routes = Router::new().route("/{name}", axum::routing::post(take));
        let routes = routes.with_state(self.clone());
        tokio::spawn(async move { axum::serve(listener, routes).await });
        address
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .got
            .lock()
            .unwrap()
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        names.sort();
        names
    }

    async fn until(&self, count: usize) {
        for _ in 0..3000 {
            if self.names().len() >= count {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("told {:?} and not {count}", self.names());
    }
}

/// The app wants to be told there.
async fn tell_at(server: &Server, app: &App, address: &str) {
    let set = format!(
        "UPDATE oidc_connections SET tell_sign_out_address = '{address}' WHERE app_id = '{}'",
        app.id
    );
    server.database.run(set).await;
}

pub async fn until_value(server: &Server, sql: &str, expected: &str) {
    let mut value = String::new();
    for _ in 0..3000 {
        value = server.database.value(sql).await;
        if value == expected {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("{sql} gave {value} and not {expected}");
}

const WAITS: &str = "SELECT count(*) FROM jobs WHERE done_at IS NULL";

/// No pause is waited for: neither the job's nor that of the place it goes to.
const NOW: &str = "UPDATE jobs SET next_at = now();
    UPDATE silent_lines SET next_at = now(), new_at = now()";

/// The app checks what it is told as the standard says, and tries again when it could not take it.
#[tokio::test]
async fn an_app_is_told_of_an_end_until_it_has_heard_it() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    let told = Told::default();
    let there = told.listen().await;
    tell_at(&server, &app, &format!("{there}/wiki")).await;
    let tokens = app.open(&server, &mut browser).await;
    let id = claims(&server, &app, &tokens["id_token"], "JWT").await;

    told.answer.store(500, Ordering::SeqCst);
    browser.sign_out().await;
    told.until(1).await;
    let failed = "SELECT coalesce(max(last_error), '') FROM jobs";
    until_value(
        &server,
        failed,
        "The app answered with 500 Internal Server Error, and not with 200.",
    )
    .await;
    told.answer.store(200, Ordering::SeqCst);
    until_value(&server, "SELECT count(*) FROM silent_lines", "1").await;
    server.database.run(NOW).await;
    told.until(2).await;
    until_value(&server, WAITS, "0").await;

    let got = told.got.lock().unwrap().clone();
    let mut ids = Vec::new();
    for (_, body) in got {
        let token = body.strip_prefix("logout_token=").unwrap();
        let said = claims(&server, &app, &json!(token), "logout+jwt").await;
        assert_eq!((&said["sub"], &said["sid"]), (&id["sub"], &id["sid"]));
        let event = "http://schemas.openid.net/event/backchannel-logout";
        assert_eq!(said["events"], json!({ event: {} }));
        // With one it could be taken for an ID token.
        assert!(said.get("nonce").is_none());
        let number = |name: &str| said[name].as_i64().unwrap();
        assert_eq!(number("exp") - number("iat"), 120);
        ids.push(said["jti"].clone());
        // It opens nothing.
        let page = userinfo(&server, &json!(token)).await;
        assert_eq!(page.status, 401);
    }
    assert_ne!(ids[0], ids[1]);
    let log = server.logged().await;
    // Which app, what is wrong, and since when, in one place. A slow server warns of other things too.
    let warns = "An app could not be told that someone signed out, and it is tried again.";
    let mut lines = log.lines().filter(|line| line.contains(warns));
    let line = lines.next().unwrap_or_else(|| panic!("{log}"));
    for said in [
        " WARN ",
        "The app answered with 500 Internal Server Error",
        "app=\"wiki\"",
        "since=\"20",
    ] {
        assert!(line.contains(said), "{line}");
    }
    assert!(!log.contains("eyJ") && !log.contains(id["sub"].as_str().unwrap()));
}

/// The report on somebody who left follows the program as it tells the app of them.
#[tokio::test]
async fn whoever_left_is_reported_on_as_the_app_is_told() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    let told = Told::default();
    let there = told.listen().await;
    tell_at(&server, &app, &format!("{there}/wiki")).await;
    let here = "/api/v1/organizations/northwind-dental";
    let sam = json!({ "address": "sam@example.com", "send": false });
    let made = owner
        .post(&format!("{here}/invitations"), &sam)
        .await
        .json();
    let link = made["link"]
        .as_str()
        .unwrap()
        .strip_prefix(ISSUER)
        .unwrap()
        .to_owned();
    let mut sam = server.browser();
    let joined = sam
        .make(&link, json!({ "name": "Sam Ito" }), &mut Passkey::new())
        .await;
    assert_eq!(joined.status, 200, "{}", joined.body);
    let id = "SELECT id FROM memberships WHERE name = 'Sam Ito'";
    let id = server.database.value(id).await;
    let access = json!({ "app": app.id, "person": id });
    let given = owner.post(&format!("{here}/access"), &access).await;
    assert_eq!(given.status, 201, "{}", given.body);
    let tokens = app.open(&server, &mut sam).await;
    // Their owner is signed in there too, and stays so.
    let owners = app.open(&server, &mut owner).await;

    told.answer.store(500, Ordering::SeqCst);
    let left = owner.delete(&format!("{here}/people/{id}")).await.json();
    let telling = json!({ "state": "telling", "at": null, "why": null });
    assert_eq!(left["apps"][0]["sign_ins"], telling, "{left}");
    assert!(left["apps"][0]["last_opened_at"].is_string(), "{left}");
    let refused = app.refresh(&server, &tokens["refresh_token"], &[]).await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    let path = format!("{here}/people/{id}/departure");
    let mut reaches = async |state: &str, why: &str| {
        for _ in 0..1000 {
            let now = owner.get(&path).await.json()["apps"][0]["sign_ins"].clone();
            let says = now["why"].as_str().unwrap_or_default();
            if now["state"] == state && says.contains(why) {
                return now;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("it was never {state}");
    };
    reaches("telling", "500 Internal Server Error").await;
    until_value(&server, "SELECT count(*) FROM silent_lines", "1").await;
    told.answer.store(200, Ordering::SeqCst);
    server.database.run(NOW).await;
    let now = reaches("told", "").await;
    assert!(now["at"].is_string() && now["why"].is_null(), "{now}");
    app.next(&server, &owners).await;
}

/// What an app says about one sign-in, or that it was not there, is no reason not to tell it of the
/// next. Nothing here is hurried on by hand.
#[tokio::test]
async fn an_app_is_told_of_the_next_end_whatever_became_of_the_last() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    let told = Told::default();
    let there = told.listen().await;
    tell_at(&server, &app, &format!("{there}/wiki")).await;
    let end = async |browser: &mut Browser| {
        let tokens = app.open(&server, browser).await;
        app.revoke(&server, tokens["refresh_token"].as_str().unwrap())
            .await;
    };
    let silent = "SELECT count(*) FROM silent_lines";

    told.answer.store(400, Ordering::SeqCst);
    for _ in 0..5 {
        end(&mut browser).await;
    }
    let refused = "SELECT count(*) FROM jobs WHERE refused_at IS NOT NULL AND done_at IS NULL";
    until_value(&server, refused, "5").await;
    assert_eq!(server.database.value(silent).await, "0");
    // They are asked about again in a minute, which a slow machine may take for the rest of this.
    let later = "UPDATE jobs SET next_at = now() + interval '1 hour' WHERE done_at IS NULL";
    server.database.run(later).await;
    told.answer.store(200, Ordering::SeqCst);
    end(&mut browser).await;
    told.until(6).await;
    // The others are asked about again.
    until_value(&server, WAITS, "5").await;
    server.database.run(NOW).await;
    told.until(11).await;
    until_value(&server, WAITS, "0").await;

    // Nobody listens there. When the app says where it is, it is told, also of what it missed.
    tell_at(&server, &app, "http://127.0.0.1:9/wiki").await;
    end(&mut browser).await;
    until_value(&server, silent, "1").await;
    tell_at(&server, &app, &format!("{there}/moved")).await;
    told.until(12).await;
    until_value(&server, WAITS, "0").await;
    assert_eq!(told.names().first().unwrap(), "moved");
}

/// Offboarding someone and disabling them are told in the same way. That every end is, for every
/// organization that the app is open to, is tested where the ends are written, in `store`.
#[tokio::test]
async fn every_way_that_a_sign_in_ends_is_told_to_the_app() {
    for ends in [
        "UPDATE memberships SET ended_at = now()",
        "UPDATE people SET disabled_at = now()",
    ] {
        let server = Server::start().await;
        let (mut browser, _) = server.set_up().await;
        let app = connect_offline(&server, "Wiki", true).await;
        let told = Told::default();
        let there = told.listen().await;
        tell_at(&server, &app, &format!("{there}/wiki")).await;
        let tokens = app.open(&server, &mut browser).await;
        server.database.run(ends).await;
        told.until(1).await;
        // By the time it was told, there is nothing left that it could refresh with.
        app.refused(&server, &tokens).await;
        until_value(&server, WAITS, "0").await;
        assert_eq!(told.names(), ["wiki"], "{ends}");
    }
}

/// Two copies of the program over one database, with an app that never answers in the way.
#[tokio::test]
async fn two_copies_tell_each_app_once_and_wait_for_nobody() {
    let server = Server::start().await;
    let _second = server.copy();
    let (mut browser, _) = server.set_up().await;
    let wiki = connect_offline(&server, "Wiki", true).await;
    let slow = connect_offline(&server, "Slow", true).await;
    let told = Told::default();
    let there = told.listen().await;
    tell_at(&server, &wiki, &format!("{there}/wiki")).await;
    tell_at(&server, &slow, &format!("{there}/silent")).await;
    for _ in 0..12 {
        slow.open(&server, &mut browser).await;
    }
    for _ in 0..20 {
        wiki.open(&server, &mut browser).await;
    }
    browser.sign_out().await;
    told.until(20).await;
    let waits = |app: &App| format!("{WAITS} AND app_id = '{}'", app.id);
    until_value(&server, &waits(&wiki), "0").await;
    // The other has not been given up, and each was told of its own sign-in.
    assert_eq!(server.database.value(waits(&slow)).await, "12");
    let mut got = told.got.lock().unwrap().clone();
    got.sort();
    got.dedup();
    assert_eq!(got.len(), 20);
    let once = format!(
        "SELECT max(attempts) FROM jobs WHERE app_id = '{}'",
        wiki.id
    );
    assert_eq!(server.database.value(once).await, "1");
}

/// Refusal R7: Hallkeep is not to be used to reach what only it can reach. After a day the
/// organization reads that its app was never told.
#[tokio::test]
async fn an_address_inside_is_not_reached_unless_the_operator_allows_it() {
    let mut server = Server::start().await;
    server.stop();
    server.networks = "";
    server.start_again();
    let (mut browser, _) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    let told = Told::default();
    let there = told.listen().await;
    let by_name = there.replace("127.0.0.1", "localhost");
    for address in [&there, &by_name] {
        tell_at(&server, &app, &format!("{address}/wiki")).await;
        let tokens = app.open(&server, &mut browser).await;
        app.revoke(&server, tokens["refresh_token"].as_str().unwrap())
            .await;
        // The first address failed a moment ago, and the app is not tried for a while.
        server.database.run(NOW).await;
        let why = "SELECT coalesce(max(last_error), '') LIKE '%HALLKEEP_OUTGOING_NETWORKS%'
            FROM jobs WHERE done_at IS NULL";
        until_value(&server, why, "true").await;
        let day = "UPDATE jobs SET created_at = now() - interval '1 day'";
        server.database.run(day).await;
        server.database.run(NOW).await;
        until_value(&server, WAITS, "0").await;
    }
    // Both within an hour, so they are one entry.
    let hour = "UPDATE not_told SET given_up_at = now() - interval '1 hour'";
    server.database.run(hour).await;
    let noted = "SELECT concat_ws(' ', count(*), bool_and(details -> 'given_up' = '2'
            AND details ->> 'why' LIKE '%not public%' AND details -> 'since' IS NOT NULL))
        FROM audit_log WHERE kind = 'sign_out_not_told' AND organization_id IS NOT NULL
            AND actor = 'system' AND details -> 'given_up' <> '0'";
    until_value(&server, noted, "1 t").await;
    // Whoever looks after the app reads there what is wrong, and no more about the network.
    let log = server
        .database
        .value("SELECT string_agg(details::text, ' ') FROM audit_log")
        .await;
    assert!(!log.contains("127.0.0.1:"), "{log}");
    assert_eq!(told.names(), [""; 0]);
}

/// The tokens and the state of an app are in neither log.
#[tokio::test]
async fn nothing_secret_of_an_end_is_logged_or_stored() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    let first = app.open(&server, &mut browser).await;
    let second = app.next(&server, &first).await;
    app.next(&server, &second).await;
    app.refresh(&server, &first["refresh_token"], &[]).await;
    let bad = [("state", "state-of-the-app"), ("client_id", "none")];
    browser.get(&app.signing_out(&first, &bad)).await;
    let good = [("state", "state-of-the-app")];
    browser.get(&app.signing_out(&first, &good)).await;
    app.revoke(&server, second["refresh_token"].as_str().unwrap())
        .await;

    let log = server.logged().await;
    let audit = "SELECT string_agg(concat_ws(' ', kind, details, reference), ' ') FROM audit_log";
    let audit = server.database.value(audit).await;
    assert!(log.contains("route=\"/oauth/sign-out\""), "{log}");
    for secret in [
        first["refresh_token"].as_str().unwrap(),
        second["refresh_token"].as_str().unwrap(),
        first["id_token"].as_str().unwrap(),
        "state-of-the-app",
    ] {
        assert!(!log.contains(secret), "{log}");
        assert!(!audit.contains(secret), "{audit}");
    }
}

/// The person is known to the app by an id from before it came here.
fn is_called(app: &App, called: &str) -> String {
    format!(
        "INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
        SELECT organization_id, id, (SELECT id FROM people), $one${called}$one$ FROM apps WHERE id = '{}'",
        app.id
    )
}

/// An app that is removed is told the end of each sign-in by the id that it knows.
#[tokio::test]
async fn an_app_that_is_removed_is_told_who_it_was() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect_offline(&server, "Wiki", true).await;
    server.database.run(is_called(&app, "robin-7")).await;
    let told = Told::default();
    let there = told.listen().await;
    tell_at(&server, &app, &format!("{there}/wiki")).await;
    let tokens = app.open(&server, &mut browser).await;
    let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
    assert_eq!(id["sub"], "robin-7");
    let gone = browser
        .delete("/api/v1/organizations/northwind-dental/apps/wiki")
        .await;
    assert_eq!(gone.status, 200, "{}", gone.body);
    told.until(1).await;
    let (_, body) = told.got.lock().unwrap()[0].clone();
    let token = json!(body.strip_prefix("logout_token=").unwrap());
    let said = claims(&server, &app, &token, "logout+jwt").await;
    assert_eq!((&said["sub"], &said["sid"]), (&id["sub"], &id["sid"]));
}
