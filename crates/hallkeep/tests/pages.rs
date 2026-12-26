//! How the pages protect whoever uses them, against the running program.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use hallkeep_core::{AppId, Mention, PendingRequest, Visitor, Waiting};
use serde_json::json;
use support::{BROWSER, Browser, ISSUER, POLICY, Page, SCRIPT_LOST, SESSION, Server, link_in, run};
use time::OffsetDateTime;

/// Refusal R8, for every page there is.
#[tokio::test]
async fn no_page_is_framed_kept_or_sent_on() {
    let server = Server::start().await;
    let setup = server.setup_link();
    let mut browser = server.browser();
    let mut seen = vec![browser.get("/").await, browser.get(&setup).await];
    let (mut browser, mut passkey) = server.set_up().await;
    let recover = link_in(&run(&server.database, &["recover-owner"]).1).unwrap();
    let create = [
        "organization",
        "create",
        "Southwind",
        "--owner",
        "sam@example.com",
    ];
    let invited = link_in(&run(&server.database, &create).1).unwrap();
    seen.push(server.browser().get(&invited).await);
    for path in [
        "/",
        "/apps",
        "/passkeys/new",
        &recover,
        &invited,
        "/none",
        "/apps/",
    ] {
        seen.push(browser.get(path).await);
    }
    for path in ["/ways-in", "/ways-in/second-step", "/sign-in/password"] {
        seen.push(browser.get(path).await);
        assert_eq!(seen.last().unwrap().status, 200, "{path}");
    }
    for path in ["/recover", "/recover/asked", &format!("{recover}/password")] {
        seen.push(browser.get(path).await);
        assert_eq!(seen.last().unwrap().status, 200, "{path}");
    }
    // 303 is what makes the browser ask for the next page without sending the form again.
    let out = browser.sign_out().await;
    assert_eq!(out.status, 303);
    seen.push(out);
    seen.push(browser.get("/sign-in").await);
    seen.push(browser.sign_in("/sign-in", &mut passkey).await);
    seen.push(browser.submit("/sign-out", String::new()).await);
    seen.push(browser.submit("/apps", String::new()).await);
    assert_eq!(seen.last().unwrap().status, 405);
    assert_eq!(seen.last().unwrap().header("allow"), "GET,HEAD");
    for page in seen {
        assert_eq!(page.header("content-security-policy"), POLICY);
        assert_eq!(page.header("x-frame-options"), "DENY");
        assert_eq!(page.header("x-content-type-options"), "nosniff");
        assert_eq!(page.header("referrer-policy"), "same-origin");
        assert_eq!(page.header("cache-control"), "no-store");
        assert_ne!(page.status, 307);
        // Nothing for the policy to stop: no script or style is in the page itself.
        for inline in ["<style", "style=", "onclick", "<script>", "javascript:"] {
            assert!(!page.body.contains(inline), "{inline}");
        }
    }
}

#[tokio::test]
async fn styles_and_the_script_are_kept_and_everything_they_name_is_there() {
    let server = Server::start().await;
    let mut browser = server.browser();
    let page = browser.get(&server.setup_link()).await;
    let mut paths: Vec<_> = page
        .body
        .split(['"'])
        .filter(|part| part.starts_with("/assets/"))
        .map(str::to_owned)
        .collect();
    assert_eq!(paths.len(), 4);
    let fonts = browser.get(&paths[0]).await;
    let folder = paths[0].trim_end_matches("/styles/fonts.css").to_owned();
    let version = folder.strip_prefix("/assets/").unwrap();
    let is_hex = |letter: char| letter.is_ascii_hexdigit();
    assert!(version.len() == 16 && version.chars().all(is_hex));
    for part in fonts.body.split("url(\"..").skip(1) {
        paths.push(format!("{folder}{}", part.split_once('"').unwrap().0));
    }
    assert_eq!(paths.len(), 7);
    for path in &paths {
        let kind = match path.rsplit_once('.').unwrap().1 {
            "css" => "text/css; charset=utf-8",
            "js" => "text/javascript; charset=utf-8",
            _ => "font/woff2",
        };
        let asset = server.browser().get(path).await;
        assert_eq!((asset.status, asset.header("content-type")), (200, kind));
        assert!(asset.header("cache-control").contains("immutable"));
        assert_eq!(asset.header("set-cookie"), "");
        // From a copy of another version.
        let other = path.replace(&folder, "/assets/other");
        let asset = browser.get(&other).await;
        assert_eq!(
            (asset.status, asset.header("cache-control")),
            (200, "no-store")
        );
    }
    for none in ["styles/passkey.js", "styles/none.css", "styles/..%2Ffonts"] {
        let asset = browser.get(&format!("{folder}/{none}")).await;
        assert_eq!(asset.status, 404, "{none}");
    }
}

/// The words of a refusal are put in at the end, and what was said on the way there has to stay.
#[tokio::test]
async fn a_refusal_keeps_the_cookie_and_the_methods() {
    let server = Server::start().await;
    server.set_up().await;
    let first = server.browser().get("/recover/x").await;
    assert_eq!(first.status, 404);
    let cookie = first.header("set-cookie");
    assert!(cookie.starts_with("__Host-hk_browser="), "{cookie}");
    let mut browser = server.browser();
    browser.get("/sign-in").await;
    let wrong = browser.get("/sign-in/start").await;
    assert_eq!((wrong.status, wrong.header("allow")), (405, "POST"));
}

/// Refusal R9: the cookie of a session is another one after each sign-in, and is worth nothing after
/// signing out.
#[tokio::test]
async fn a_session_cookie_is_new_with_each_sign_in_and_over_with_sign_out() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let first = browser.clone();
    let done = browser.sign_in_again(&server, &mut passkey).await;
    let cookie = done.header("set-cookie");
    assert!(
        cookie.starts_with("__Host-hk_session=hk_session_"),
        "{cookie}"
    );
    assert!(
        cookie.ends_with("; Path=/; HttpOnly; SameSite=Lax; Secure"),
        "{cookie}"
    );
    assert_ne!(first.cookies[SESSION], browser.cookies[SESSION]);
    // Whoever had the old cookie is out.
    let sign_in = "/sign-in";
    assert_eq!(first.clone().get("/apps").await.onward(), sign_in);
    assert_eq!(browser.get("/apps").await.status, 200);

    // One that somebody else chose is not taken on.
    let chosen = "hk_session_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    let mut fixed = server.browser();
    fixed.cookies.insert(SESSION.to_owned(), chosen.to_owned());
    assert_eq!(fixed.get("/apps").await.onward(), sign_in);
    fixed.sign_in(sign_in, &mut passkey).await;
    assert_ne!(fixed.cookies[SESSION], chosen);

    let before = browser.clone();
    let out = browser.sign_out().await;
    assert_eq!(out.onward(), "/sign-in?signed-out");
    assert!(!browser.cookies.contains_key(SESSION));
    assert!(out.header("set-cookie").contains("Max-Age=0"));
    assert_eq!(before.clone().get("/apps").await.onward(), sign_in);
    assert!(
        browser
            .get("/sign-in?signed-out")
            .await
            .body
            .contains("You are signed out")
    );
    // The other browser is still signed in.
    assert_eq!(fixed.get("/apps").await.status, 200);
    assert_eq!(fixed.get("/sign-in").await.onward(), "/");
    assert_eq!(fixed.get("/").await.onward(), "/console");
}

impl Browser {
    /// Someone who is signed in is shown the sign-in page only on the way to something.
    async fn sign_in_again(&mut self, server: &Server, passkey: &mut support::Passkey) -> Page {
        let id = pending(server, self, None).await;
        self.sign_in(&format!("/sign-in?request={id}"), passkey)
            .await
    }
}

/// Every POST there is, from another site and without the page's token.
#[tokio::test]
async fn another_site_cannot_send_our_forms() {
    let server = Server::start().await;
    let setup = server.setup_link();
    let mut stranger = server.browser();
    let form = stranger.get(&setup).await.form_token();
    let routes = |base: &str| [format!("{base}/start"), format!("{base}/finish")];
    let evil = "https://evil.example";
    let elsewhere = |browser: &Browser| {
        [
            browser.clone().with("origin", evil),
            browser.clone().with("origin", "null"),
            browser.clone().with("origin", ""),
            browser.clone().with("origin", "http://login.example.com"),
            browser
                .clone()
                .with("origin", "https://login.example.com:8443"),
            browser.clone().with("sec-fetch-site", "cross-site"),
            browser.clone().with("sec-fetch-site", "same-site"),
            browser.clone().with("sec-fetch-site", "none"),
        ]
    };
    let sent = |form: &str| json!({ "form": form, "data": support::owner() });
    for path in routes(&setup) {
        for mut browser in elsewhere(&stranger) {
            let answer = browser.post(&path, &sent(&form)).await;
            assert_eq!(
                (answer.status, answer.code().as_str()),
                (403, "request_from_elsewhere")
            );
        }
    }
    let (mut browser, _) = server.set_up().await;
    let recover = link_in(&run(&server.database, &["recover-owner"]).1).unwrap();
    let form = browser.get("/apps").await.form_token();
    let paths = ["/sign-in", "/passkeys/new", recover.as_str()];
    for path in paths.into_iter().flat_map(routes) {
        for mut browser in elsewhere(&browser) {
            let answer = browser.post(&path, &sent(&form)).await;
            assert_eq!(answer.code(), "request_from_elsewhere", "{path}");
        }
    }
    let pages = ["/sign-out", "/sign-in", "/passkeys/new", recover.as_str()];
    for mut browser in elsewhere(&browser) {
        for path in pages {
            let answer = browser.submit(path, format!("form={form}")).await;
            assert_eq!(answer.status, 403, "{path}");
            assert!(answer.body.contains("This did not come from Hallkeep"));
        }
    }

    // From our own page, and with the token of another browser or none.
    let others = server.browser().get("/sign-in").await.form_token();
    let data = json!({ "name": "Phone", "step": hallkeep_core::StepId::new() });
    for token in ["", others.as_str()] {
        for path in [
            "/sign-in/start",
            "/passkeys/new/start",
            &format!("{recover}/start"),
        ] {
            let answer = browser
                .post(path, &json!({ "form": token, "data": data }))
                .await;
            assert_eq!(
                (answer.status, answer.code().as_str()),
                (403, "page_out_of_date")
            );
        }
        for path in pages {
            let answer = browser.submit(path, format!("form={token}")).await;
            assert_eq!(answer.status, 403, "{path}");
        }
    }
    for path in pages {
        assert_eq!(browser.submit(path, String::new()).await.status, 400);
    }
    // Without the browser's cookie there is nothing the token could belong to.
    let mut forgetful = browser.clone();
    forgetful.cookies.remove(BROWSER);
    let answer = forgetful.submit("/sign-out", format!("form={form}")).await;
    assert_eq!(answer.status, 403);
    // An older browser does not say `Sec-Fetch-Site`. Its `Origin` is enough.
    let mut older = browser.clone().with("sec-fetch-site", "");
    assert_eq!(older.get("/apps").await.status, 200);
    let answer = older.submit("/sign-out", format!("form={form}")).await;
    assert_eq!(answer.status, 303);
}

fn title(page: &Page) -> &str {
    let (_, after) = page.body.split_once("<h1>").unwrap();
    after.split_once("</h1>").unwrap().0
}

/// The same page, which says why nothing happened, and whose button works once the script is there.
fn is_back(page: &Page, before: &Page) {
    assert_eq!(page.status, 200, "{}", page.body);
    assert_eq!(title(page), title(before));
    assert!(!before.body.contains(SCRIPT_LOST));
    assert_eq!(page.body.matches(SCRIPT_LOST).count(), 1);
    assert_eq!(page.header("cache-control"), "no-store");
}

/// Refusal R30. The pages of an invitation are in `invitations`.
#[tokio::test]
async fn a_button_that_lost_its_script_gives_the_page_back_with_what_was_typed() {
    let server = Server::start().await;
    let setup = server.setup_link();
    let mut browser = server.browser();
    let page = browser.get(&setup).await;
    let typed = [
        ("organization", "Northwind <img src=x>\"Dental"),
        ("name", "Robin Vega"),
        ("address", "robin@example"),
    ];
    let again = browser.press_without_script(&page, &typed).await;
    is_back(&again, &page);
    assert!(!again.body.contains("<img"), "{}", again.body);
    for kept in [
        "Northwind &#60;img src=x&#62;&#34;Dental",
        "Robin Vega",
        "robin@example",
    ] {
        let kept = format!(" value=\"{kept}\" required");
        assert!(again.body.contains(&kept), "{kept}: {}", again.body);
    }
    let log = server.logged().await;
    assert!(log.contains("method=POST route=\"/setup/{link}\""), "{log}");
    for secret in ["Northwind", "Robin", "robin@example", "hk_setup"] {
        assert!(!log.contains(secret), "{secret}: {log}");
    }
    // Pressed again, with the script.
    let sent = json!({ "form": again.form_token(), "data": support::owner() });
    let asked = browser.post(&format!("{setup}/start"), &sent).await;
    assert_eq!(asked.status, 200, "{}", asked.body);
    let over = browser
        .submit("/setup/x", format!("form={}", page.form_token()))
        .await;
    assert_eq!(over.status, 404);

    let (mut browser, mut passkey) = server.set_up().await;
    let recover = link_in(&run(&server.database, &["recover-owner"]).1).unwrap();
    let page = browser.get(&recover).await;
    let again = browser.press_without_script(&page, &[]).await;
    is_back(&again, &page);
    assert!(!again.body.contains(" checked"), "{}", again.body);
    let keep = [("old", "keep")];
    let again = browser.press_without_script(&page, &keep).await;
    is_back(&again, &page);
    let kept = "value=\"keep\" checked";
    assert!(again.body.contains(kept), "{}", again.body);
    let form = format!("form={}", page.form_token());
    let over = browser.submit("/recover/x", form.clone()).await;
    assert_eq!(over.status, 404);

    let page = browser.get("/passkeys/new").await;
    let phone = [("name", "Phone")];
    let again = browser.press_without_script(&page, &phone).await;
    is_back(&again, &page);
    assert!(again.body.contains(" value=\"Phone\" required"));

    // Who is signed in and asked for nothing more is not asked again.
    let on = browser.submit("/sign-in", form).await;
    assert_eq!(on.onward(), "/");
    let old = "UPDATE session_proofs SET proven_at = now() - interval '16 minutes'";
    server.database.run(old).await;
    let to = browser.press_without_script(&page, &phone).await.onward();
    assert_eq!(to, "/sign-in?then=passkey");
    let page = browser.get(&to).await;
    let again = browser.press_without_script(&page, &[]).await;
    is_back(&again, &page);
    assert!(again.body.contains("name=\"then\" value=\"passkey\""));

    let wiki = app(&server, "Wiki").await;
    let mut guest = server.browser();
    let id = pending(&server, &mut guest, Some(wiki)).await;
    let page = guest.get(&format!("/sign-in?request={id}")).await;
    let again = guest.press_without_script(&page, &[]).await;
    is_back(&again, &page);
    assert!(again.body.contains("Sign in to open Wiki"));
    // It still leads to where they were going.
    let request = format!("name=\"request\" value=\"{id}\"");
    assert!(again.body.contains(&request), "{}", again.body);
    // In another browser it is nobody's, and does not go along.
    let page = format!("/sign-in?request={id}");
    let page = server.browser().get(&page).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(!page.body.contains("name=\"request\""), "{}", page.body);
    let sent = json!({ "form": again.form_token(), "data": { "request": id } });
    let asked = guest.post("/sign-in/start", &sent).await.json();
    let used = passkey.sign(&asked["options"]);
    let done = guest
        .finish("/sign-in", &again.form_token(), &asked, used)
        .await;
    assert_eq!(done.onward(), format!("/continue?request={id}"));
}

#[tokio::test]
async fn what_cannot_be_read_is_refused_and_nothing_breaks() {
    let server = Server::start().await;
    // Before setup, which is when a setup link is read.
    let page = server.browser().get("/setup/%FF").await;
    assert_eq!(page.status, 404);
    assert!(page.body.contains("There is no page here"));
    server.set_up().await;
    let mut browser = server.browser();
    let form = browser.get("/sign-in").await.form_token();
    for body in [
        json!(null),
        json!({ "form": form }),
        json!({ "form": form, "data": { "step": "no id", "credential": {} } }),
        json!({ "form": form, "data": { "step": hallkeep_core::StepId::new(), "credential": { "id": 1 } } }),
    ] {
        let answer = browser.post("/sign-in/finish", &body).await;
        assert_eq!(
            (answer.status, answer.code().as_str()),
            (400, "request_unreadable")
        );
    }
    // The longest there may be is 64 KB.
    let fits = json!({ "form": form, "data": { "request": "a".repeat(60_000) } });
    assert_eq!(browser.post("/sign-in/start", &fits).await.status, 200);
    let long = json!({ "form": form, "data": { "request": "a".repeat(70_000) } });
    let answer = browser.post("/sign-in/start", &long).await;
    assert_eq!(
        (answer.status, answer.code().as_str()),
        (413, "request_too_long")
    );
    // Nor from a page that lost its script.
    let long = format!("form={form}&request={}", "a".repeat(70_000));
    let answer = browser.submit("/sign-in", long).await;
    assert_eq!(answer.status, 413);
    let mut plain = browser.clone().with("content-type", "text/plain");
    let answer = plain
        .post("/sign-in/start", &json!({ "form": form, "data": {} }))
        .await;
    assert_eq!(answer.code(), "request_unreadable");
    for path in ["/recover/%00", "/recover/x", "/sign-in?request=%00"] {
        assert!(browser.get(path).await.status < 500, "{path}");
    }
    for path in ["/recover/%FF", "/assets/%FF/a/b", "/%FF"] {
        let page = browser.get(path).await;
        assert_eq!(page.status, 404, "{path}");
        assert!(page.body.contains("There is no page here"), "{path}");
    }
    // What names no request is none.
    for asked in ["request=x", "request=a&request=b"] {
        let page = browser.get(&format!("/sign-in?{asked}")).await;
        assert_eq!(page.status, 200, "{asked}");
        let page = browser.get(&format!("/no-access?{asked}")).await;
        assert_eq!(page.onward(), "/apps", "{asked}");
    }
}

/// Keeps a request for a browser as the way in of an app will.
async fn pending(server: &Server, browser: &mut Browser, app: Option<Mention<AppId>>) -> String {
    if !browser.cookies.contains_key(BROWSER) {
        browser.get("/sign-in").await;
    }
    let request = PendingRequest {
        app,
        continue_at: "/continue".to_owned(),
        data: r#"{"state": "a secret of the app"}"#.to_owned(),
    };
    let now = OffsetDateTime::now_utc();
    let kept = server.store.keep_request(
        Visitor {
            browser: browser.hash(),
            also: &[],
            from: None,
            person: None,
        },
        &request,
        now,
    );
    kept.await.unwrap().to_string()
}

async fn app(server: &Server, name: &str) -> Mention<AppId> {
    let id = AppId::new();
    server
        .database
        .run(format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT '{id}', o.id, i.id, '{}', '{name}' FROM organizations o, issuers i;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT id, '{id}', id FROM organizations",
            name.to_lowercase()
        ))
        .await;
    Mention {
        id,
        name: name.to_lowercase(),
        title: name.to_owned(),
    }
}

#[tokio::test]
async fn a_pending_request_is_carried_through_and_never_told() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let wiki = app(&server, "Wiki").await;
    let mut browser = server.browser();
    let id = pending(&server, &mut browser, Some(wiki)).await;
    let path = format!("/sign-in?request={id}");
    let page = browser.get(&path).await;
    assert!(page.body.contains("Sign in to open Wiki"));
    assert!(!page.body.contains("a secret of the app"));
    let done = browser.sign_in(&path, &mut passkey).await;
    assert_eq!(done.onward(), format!("/continue?request={id}"));

    // In another browser the id is worth nothing.
    let mut other = server.browser();
    let page = other.get(&path).await;
    assert!(page.status == 200 && !page.body.contains("Wiki"));
    let done = other.sign_in(&path, &mut passkey).await;
    assert_eq!(done.onward(), "/");
    // Nor after its hour.
    server
        .database
        .run("UPDATE pending_requests SET expires_at = now() - interval '1 minute'")
        .await;
    assert_eq!(browser.get(&path).await.onward(), "/");
}

#[tokio::test]
async fn a_person_is_told_why_an_app_does_not_open() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let payroll = app(&server, "Payroll").await;
    let id = pending(&server, &mut browser, Some(payroll.clone())).await;
    let path = format!("/no-access?request={id}");
    let page = browser.get(&path).await;
    assert_eq!(page.status, 200);
    assert!(page.body.contains("You do not have access to Payroll"));
    let (_, number) = page.body.split_once("give them this number: ").unwrap();
    let entry = format!(
        "SELECT kind || ' ' || (details ->> 'reason') || ' ' || (organization_id IS NOT NULL)
        FROM audit_log WHERE reference = '{}'",
        &number[..9]
    );
    assert_eq!(
        server.database.value(entry).await,
        "app_refused no_access true"
    );

    // Someone else can go on from here with the same request.
    let form = page.form_token();
    let mut guest = browser.clone();
    let out = guest
        .submit("/sign-out", format!("form={form}&request={id}"))
        .await;
    assert_eq!(out.onward(), format!("/sign-in?request={id}"));
    assert_eq!(
        guest.get(&path).await.onward(),
        format!("/sign-in?request={id}")
    );

    let (mut browser, _) = (server.browser(), ());
    assert_eq!(browser.get("/no-access").await.onward(), "/apps");
    assert_eq!(browser.get(&path).await.onward(), "/apps");
}

#[tokio::test]
async fn the_page_about_no_access_decides_again() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let payroll = app(&server, "Payroll").await;
    let id = pending(&server, &mut browser, Some(payroll.clone())).await;
    let none = pending(&server, &mut browser, None).await;
    let path = format!("/no-access?request={id}");
    let own = browser.get(&format!("/no-access?request={none}")).await;
    assert_eq!(own.onward(), "/apps");

    let rules = |rules: &str| format!("UPDATE organizations SET rules = '{rules}'");
    server
        .database
        .run(format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), organization_id, '{}', id FROM memberships",
            payroll.id
        ))
        .await;
    assert_eq!(
        browser.get(&path).await.onward(),
        format!("/continue?request={id}")
    );
    let apps = browser.get("/apps").await;
    assert!(apps.body.contains("One app is open to you"));
    assert!(apps.body.contains("<strong>Payroll</strong>"));

    server
        .database
        .run(rules(r#"{"methods": ["outside_login"]}"#))
        .await;
    let page = browser.get(&path).await;
    assert!(
        page.body
            .contains("Payroll asks for another way to sign in"),
        "{}",
        page.body
    );
    server.database.run(rules("{}")).await;
    server
        .database
        .run("UPDATE apps SET disabled_at = now()")
        .await;
    let page = browser.get(&path).await;
    assert!(page.body.contains("Payroll is turned off"));
}

/// Names are shown as they are and are never markup.
#[tokio::test]
async fn a_name_cannot_put_anything_on_a_page() {
    let server = Server::start().await;
    let mut browser = server.browser();
    let name = "<img src=x onerror=alert(1)>\"'";
    let fields = json!({ "organization": name, "name": name, "address": "robin@example.com" });
    let link = server.setup_link();
    let mut passkey = support::Passkey::new();
    browser.make(&link, fields, &mut passkey).await;
    let recover = link_in(&run(&server.database, &["recover-owner"]).1).unwrap();
    let wiki = app(&server, "Wiki").await;
    let request = Mention {
        title: name.to_owned(),
        ..wiki
    };
    let id = pending(&server, &mut browser, Some(request)).await;
    for path in [
        "/apps",
        &recover,
        &format!("/sign-in?request={id}"),
        &format!("/no-access?request={id}"),
    ] {
        let page = browser.get(path).await;
        assert_eq!(page.status, 200);
        assert!(page.body.contains("img src=x"), "{path}");
        assert!(!page.body.contains("<img"), "{path}");
    }
    assert!(browser.get("/apps").await.body.contains(ISSUER));
}
