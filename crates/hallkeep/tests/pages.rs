//! How the pages protect whoever uses them, against the running program.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use hallkeep_core::{AppId, Mention};
use hallkeep_store::testing::without_tokens;
use serde_json::json;
use support::{
    BROWSER, Browser, ISSUER, POLICY, Page, SCRIPT_LOST, SESSION, Server, link_in, pending, run,
};

/// What another login server sends somebody back with stands in the address, which the program logs without it.
#[tokio::test]
async fn what_came_back_in_an_address_is_not_logged() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    server.logged().await;
    let back = "/outside/back/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";
    let sent = "code=their-code&state=our-state&iss=their-issuer";
    let page = browser.get(&format!("{back}?{sent}")).await;
    assert_eq!(page.status, 400, "{}", page.body);
    let log = server.logged().await;
    assert!(log.contains("route=\"/outside/back/{login}\""), "{log}");
    for secret in ["their-code", "our-state", "their-issuer", "6a1d2b3c4d5e"] {
        assert!(!log.contains(secret), "{log}");
    }
}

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
        // A time is that of the reader wherever there is one.
        if page.body.contains("<time") {
            assert!(page.body.contains("/scripts/times.js\"></script>"));
        }
        assert!(!page.body.contains("&#60;time"), "{}", page.body);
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
            assert!(answer.body.contains("Go to my apps"), "{}", answer.body);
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
    let (_, after) = page.body.split_once("<h1").unwrap();
    let (_, after) = after.split_once('>').unwrap();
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
    // The longest there may be is 16 KB.
    let fits = json!({ "form": form, "data": { "request": "a".repeat(15_000) } });
    assert_eq!(browser.post("/sign-in/start", &fits).await.status, 200);
    let long = json!({ "form": form, "data": { "request": "a".repeat(17_000) } });
    let answer = browser.post("/sign-in/start", &long).await;
    assert_eq!(
        (answer.status, answer.code().as_str()),
        (413, "request_too_long")
    );
    // Nor from a page that lost its script.
    let long = format!("form={form}&request={}", "a".repeat(17_000));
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
    assert!(page.status == 200 && !without_tokens(&page.body).contains("Wiki"));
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
    // Whoever is not signed in does that first, and by way of no page of their own.
    let mut guest = server.browser();
    let own = pending(&server, &mut guest, Some(payroll.clone())).await;
    let to = format!("/no-access?request={own}&then=password");
    assert_eq!(
        guest.get(&to).await.onward(),
        format!("/sign-in?request={own}")
    );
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

    // Loaded again, it is the same visit, with the same number and one entry. Another visit has its own.
    let again = browser.get(&path).await;
    assert!(again.body.contains(&number[..9]), "{}", again.body);
    let entries = "SELECT count(organization_id) FROM audit_log WHERE kind = 'app_refused'";
    assert_eq!(server.database.value(entries).await, "1");
    let another = pending(&server, &mut browser, Some(payroll.clone())).await;
    let another = browser.get(&format!("/no-access?request={another}")).await;
    assert!(!another.body.contains(&number[..9]), "{}", another.body);
    assert_eq!(server.database.value(entries).await, "2");
    // What is wrong now is another thing, so it is written down.
    let off = "UPDATE apps SET disabled_at = now()";
    server.database.run(off).await;
    assert!(browser.get(&path).await.body.contains(&number[..9]));
    browser.get(&path).await;
    assert_eq!(server.database.value(entries).await, "3");
    // What is wrong again is written again, though it says the same as the first.
    server
        .database
        .run("UPDATE apps SET disabled_at = NULL")
        .await;
    browser.get(&path).await;
    browser.get(&path).await;
    assert_eq!(server.database.value(entries).await, "4");
    // So it is when the app was open to them in between.
    let give = "INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), m.organization_id, a.id, m.id FROM memberships m, apps a
        WHERE a.title = 'Payroll'";
    server.database.run(give).await;
    let on = browser.get(&path).await.onward();
    assert_eq!(on, format!("/continue?request={id}"));
    server.database.run("DELETE FROM access").await;
    browser.get(&path).await;
    browser.get(&path).await;
    assert_eq!(server.database.value(entries).await, "5");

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

/// The page and its headers, without what is another one each time.
fn seen(page: &Page, request: &str) -> String {
    let mut body = page.body.replace(request, "REQUEST");
    if page.body.contains("name=\"form\"") {
        body = body.replace(&page.form_token(), "FORM");
    }
    // When it was, to the minute, and the pages are looked at one after the other.
    let mut parts = body.split("datetime=\"");
    let first = parts.next().unwrap_or_default().to_owned();
    body = parts.fold(first, |all, part| all + part.split_once('"').unwrap().1);
    if let Some((before, after)) = body.split_once("give them this number: ") {
        body = format!("{before}{}", &after[9..]);
    }
    let mut headers: Vec<_> = page
        .headers
        .iter()
        .filter(|(name, _)| *name != "date")
        .map(|(name, value)| format!("{name}: {value:?}").replace(request, "REQUEST"))
        .collect();
    headers.sort();
    format!("{} {headers:?} {body}", page.status)
}

/// Refusal R33: whoever is turned away can ask, and nothing on the way tells them whether anybody could say
/// yes. Here each stands before the same app for another reason. Whoever is disabled is signed out, so they see
/// the page only when that happens while it is made: what is kept for them is compared in the store's test
/// `asking::asking_leaves_the_same_whatever_the_reason_was`.
#[tokio::test]
async fn whoever_asks_for_access_learns_nothing_of_why_they_were_turned_away() {
    // It has the title of theirs: the page names whose the app is, which is of the app and not of the
    // reason.
    let another = "INSERT INTO organizations (id, name, title)
        VALUES ('0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d09', 'southwind', 'Northwind Dental')";
    let elsewhere = "SET session_replication_role = replica;
        UPDATE apps SET organization_id = '0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d09';
        DELETE FROM app_organizations";
    // What is queued, noted as it comes: the program may have done it before the test looks.
    let note = "CREATE TABLE queued (by bigint, what text);
        CREATE FUNCTION note() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$ BEGIN
            INSERT INTO hallkeep.queued VALUES (txid_current(), NEW.kind || ' ' || (NEW.data ->> 'asked'));
            RETURN NEW;
        END $$;
        CREATE TRIGGER note AFTER INSERT ON jobs FOR EACH ROW EXECUTE FUNCTION note()";
    let mut all = Vec::new();
    for (why, change, waits) in [
        ("no_access", "SELECT 1", "1"),
        // The organization that has it is not theirs, and it is not open to theirs.
        ("not_a_member", elsewhere, "0"),
        // They have left the only one that they were in.
        ("ended", "UPDATE memberships SET ended_at = now()", "0"),
    ] {
        let server = Server::start().await;
        let (mut browser, _) = server.set_up().await;
        let payroll = app(&server, "Payroll").await;
        server.database.run(another).await;
        server.database.run(change).await;
        server.database.run(note).await;
        let id = pending(&server, &mut browser, Some(payroll)).await;
        let path = format!("/no-access?request={id}");
        let mut told = Vec::new();
        let page = browser.get(&path).await;
        assert!(page.body.contains("Ask for access"), "{why}: {}", page.body);
        let form = page.form_token();
        told.push(seen(&page, &id));
        let fields = format!("form={form}&request={id}&why=For+the+month%27s+end.");
        let asked = browser.submit("/no-access/ask", fields.clone()).await;
        assert_eq!((asked.status, asked.onward()), (303, path.clone()), "{why}");
        told.push(seen(&asked, &id));
        // What is kept and queued, but for whose it is and when.
        let queued = "SELECT q.app_title || ' ' || q.why || ' ' || (q.expires_at - q.created_at)
                || ' ' || (SELECT string_agg(replace(what, q.id::text, 'this'), ', ' ORDER BY what)
                    FROM queued WHERE by IN (SELECT by FROM queued WHERE what LIKE 'pass_on_asking %'))
            FROM asked_access q";
        let queued = server.database.value(queued).await;
        assert!(queued.ends_with("pass_on_asking this"), "{why}: {queued}");
        told.push(queued);
        // While it is not passed on, and afterwards, when it was or was not.
        told.push(seen(&browser.get(&path).await, &id));
        let passed_on = "SELECT count(passed_on_at) FROM asked_access";
        let mut tries = 0;
        while server.database.value(passed_on).await == "0" {
            tries += 1;
            assert!(tries < 300, "{why}: it is not passed on");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let waiting = "SELECT count(*) FROM access_requests";
        assert_eq!(server.database.value(waiting).await, waits, "{why}");
        // Another press changes nothing.
        told.push(seen(&browser.submit("/no-access/ask", fields).await, &id));
        let page = browser.get(&path).await;
        assert!(page.body.contains("You asked for <b>Payroll</b> on "));
        assert!(!page.body.contains("Ask for access"));
        told.push(seen(&page, &id));
        // One entry in each log for the whole visit.
        let reason = "SELECT concat_ws(' ', string_agg(DISTINCT details ->> 'reason', ' '),
                count(*) - count(DISTINCT concat('in ', organization_id)))
            FROM audit_log WHERE kind = 'app_refused'";
        assert_eq!(server.database.value(reason).await, format!("{why} 0"));
        // On the page of their apps, which has their organizations as well.
        let apps = browser.get("/apps").await.body;
        let (_, asks) = apps.split_once("<div class=\"stack\">").unwrap();
        let asks = asks.split_once("</div>").unwrap().0;
        told.push(asks.split_once("<time").unwrap().0.to_owned());
        // Of oneself one is told there that one belongs to none any more, and by the other page nothing.
        let nowhere = "You belong to no organization here any more";
        assert_eq!(apps.contains(nowhere), why == "ended", "{why}: {apps}");
        assert_eq!(apps.contains("Looking for another app?"), why != "ended");
        // Their line goes on with the name that they saw, also when a no lets them ask again.
        let later = "SET session_replication_role = replica;
            UPDATE apps SET title = 'Wages';
            DELETE FROM access_requests;
            UPDATE asked_access SET answered_at = now() - interval '8 days', reason = '<b>Not now</b>'";
        server.database.run(later).await;
        let apps = browser.get("/apps").await;
        assert!(apps.body.contains("Ask for Payroll again") && !apps.body.contains("Wages"));
        assert!(apps.body.contains("&#60;b&#62;Not now&#60;/b&#62;"));
        let (_, line) = apps.body.split_once("name=\"asked\" value=\"").unwrap();
        let asked = &line[..36];
        let fields = format!("form={}&asked={asked}", apps.form_token());
        let again = browser.submit("/apps/ask", fields).await;
        assert_eq!((again.status, again.onward()), (303, "/apps".to_owned()));
        told.push(seen(&again, &id));
        let apps = browser.get("/apps").await.body;
        assert!(apps.contains("You asked for <b>Payroll</b> on ") && !apps.contains("Wages"));
        all.push((why, told));
    }
    let (_, first) = &all[0];
    for (why, told) in &all {
        for (one, other) in told.iter().zip(first) {
            assert_eq!(one, other, "{why}");
        }
    }
}

/// The page that turned them away promises the answer there and with their apps. A yes stands in both, with the
/// way into the app, until they open it.
#[tokio::test]
async fn a_yes_stands_where_it_was_promised_until_the_app_is_opened() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let payroll = app(&server, "Payroll").await;
    let id = pending(&server, &mut browser, Some(payroll.clone())).await;
    let path = format!("/no-access?request={id}");
    let form = browser.get(&path).await.form_token();
    let fields = format!("form={form}&request={id}");
    let asked = browser.submit("/no-access/ask", fields).await;
    assert_eq!(asked.onward(), path);
    let page = browser.get(&path).await;
    assert!(
        page.body
            .contains("The answer will be here and with your apps.")
    );

    let give = format!(
        "INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), organization_id, '{}', id FROM memberships",
        payroll.id
    );
    let shown = "UPDATE person_emails SET verified_at = now()";
    server.database.run(shown).await;
    server.database.run(give).await;
    // Nothing sends mail here. So there is no letter, and that is no fault that anybody has to look at.
    let letter = "SELECT coalesce(max(CASE WHEN done_at IS NOT NULL OR last_error IS NOT NULL
        THEN concat('over ', last_error) END), 'waits') FROM jobs WHERE kind = 'tell_answer'";
    let mut tries = 0;
    while server.database.value(letter).await == "waits" {
        tries += 1;
        assert!(tries < 300, "nobody looks after the letter");
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(server.database.value(letter).await, "over ");
    let run = async |sql: &str| server.database.run(sql).await;
    let onward = format!("/continue?request={id}\">Open Payroll</a>");
    let says = "You asked for Payroll, and the answer is yes.";
    for _ in 0..2 {
        let page = browser.get(&path).await;
        assert_eq!(page.status, 200);
        assert!(page.body.contains("<h1>Payroll is open to you</h1>"));
        assert!(
            page.body.contains(says) && page.body.contains(&onward),
            "{}",
            page.body
        );
    }
    let yes = "You asked for <b>Payroll</b>, and the answer is yes: it is open to you.";
    let apps = browser.get("/apps").await.body;
    assert!(
        apps.contains(&format!("{yes} You open it at its own address.</p>")),
        "{apps}"
    );
    assert!(!apps.contains("Ask for Payroll"), "{apps}");
    run("UPDATE apps SET launch_address = 'https://payroll.example.com/'").await;
    let apps = browser.get("/apps").await.body;
    let way = "<a class=\"b\" href=\"https://payroll.example.com/\">Open Payroll</a>";
    assert!(apps.contains(&format!("{yes}</p>\n{way}")), "{apps}");

    // It is open to them, and asks for something else.
    run(r#"UPDATE organizations SET rules = '{"methods": ["outside_login"]}'"#).await;
    let page = browser.get(&path).await.body;
    assert!(
        page.contains("Payroll asks for another way to sign in") && page.contains(says),
        "{page}"
    );
    run("UPDATE organizations SET rules = '{}'; UPDATE apps SET disabled_at = now()").await;
    let page = browser.get(&path).await.body;
    assert!(
        page.contains("Payroll is turned off") && !page.contains("the answer"),
        "{page}"
    );
    assert!(!browser.get("/apps").await.body.contains("You asked for"));
    run("UPDATE apps SET disabled_at = NULL").await;

    // What was opened goes from there with the first sign-in to it: the store's tests see to that.
    run("DELETE FROM asked_access").await;
    let to = browser.get(&path).await.onward();
    assert_eq!(to, format!("/continue?request={id}"));
    assert!(!browser.get("/apps").await.body.contains("You asked for"));
}

/// The app opens for two of their organizations, and only the other one than they came through said yes.
#[tokio::test]
async fn a_yes_in_another_organization_is_said_and_leads_there() {
    const SOUTH: &str = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d09";
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let payroll = app(&server, "Payroll").await;
    let north = "SELECT id FROM organizations";
    let north = server.database.value(north).await;
    let another = format!(
        "INSERT INTO organizations (id, name, title) VALUES ('{SOUTH}', 'southwind', 'Southwind');
        INSERT INTO memberships (id, organization_id, person_id, name, address)
        SELECT gen_random_uuid(), '{SOUTH}', id, name, 'robin@example.com' FROM people"
    );
    server.database.run(another).await;
    let opens = format!(
        "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
        SELECT organization_id, id, '{SOUTH}' FROM apps"
    );
    server.database.run(opens).await;
    let id = pending(&server, &mut browser, Some(payroll.clone())).await;
    let path = format!("/no-access?request={id}&through={north}");
    let page = browser.get(&path).await;
    let fields = format!("form={}&request={id}&through={north}", page.form_token());
    browser.submit("/no-access/ask", fields.clone()).await;
    let give = format!(
        "INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), organization_id, '{}', id FROM memberships
        WHERE organization_id = '{SOUTH}'",
        payroll.id
    );
    server.database.run(give).await;
    // Without when the program told the admins: that may come between two looks.
    let kept = "SELECT (to_jsonb(q) - 'passed_on_at')::text FROM asked_access q";
    let was = server.database.value(kept).await;
    for _ in 0..2 {
        let page = browser.get(&path).await.body;
        assert!(page.contains("<h1>Payroll is open to you</h1>"), "{page}");
        assert!(page.contains("the answer is yes") && !page.contains("Ask for access"));
        // Not through the one that said nothing.
        let onward = format!("/continue?request={id}\">Open Payroll</a>");
        assert!(page.contains(&onward), "{page}");
        // Nor does a press on a page from before take the yes away.
        let pressed = browser.submit("/no-access/ask", fields.clone()).await;
        assert_eq!((pressed.status, pressed.onward()), (303, path.clone()));
        assert_eq!(server.database.value(kept).await, was);
    }
    let apps = browser.get("/apps").await.body;
    assert!(apps.contains("You asked for <b>Payroll</b>, and the answer is yes"));
    // The way that the button leads is open.
    let page = browser.get(&format!("/no-access?request={id}")).await;
    assert!(page.body.contains("<h1>Payroll is open to you</h1>"));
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

    // Whoever could open it and whoever could not read the same of one that is gone, and nothing of who
    // removed it.
    let gone =
        "SET session_replication_role = replica; DELETE FROM app_organizations; DELETE FROM apps";
    server.database.run(gone).await;
    let page = browser.get(&path).await;
    let says = "That worked. Payroll was removed, so it opens for nobody.</p>";
    assert!(page.body.contains(says), "{}", page.body);
    assert!(page.body.contains("Payroll is not here any more"));
    assert!(!page.body.contains("turned") && !page.body.contains("Ask for access"));
    let left = "UPDATE memberships SET ended_at = now()";
    server.database.run(left).await;
    let after = browser.get(&path).await;
    assert_eq!(seen(&after, &id), seen(&page, &id));
}

/// A name from before there was a rule for them is shown without what nobody sees.
#[tokio::test]
async fn an_old_name_is_shown_without_its_marks() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let payroll = app(&server, "Payroll").await;
    let marked = "SET session_replication_role = replica;
        UPDATE people SET name = U&'\\202EkraP\\202C miK';
        UPDATE organizations SET title = U&'North\\200Bwind';
        UPDATE apps SET title = U&'Pay\\2066roll'";
    server.database.run(marked).await;
    let title = "Pay\u{2066}roll".to_owned();
    let request = Mention { title, ..payroll };
    let id = pending(&server, &mut browser, Some(request)).await;
    for (path, says) in [
        ("/apps".to_owned(), ["kraP miK", "Northwind"]),
        (format!("/no-access?request={id}"), ["kraP miK", "Payroll"]),
        ("/ways-in".to_owned(), ["Northwind", "Northwind"]),
    ] {
        let page = browser.get(&path).await;
        assert!(
            says.iter().all(|one| page.body.contains(one)),
            "{path}: {}",
            page.body
        );
        let marks = ['\u{202e}', '\u{202c}', '\u{200b}', '\u{2066}'];
        assert!(!page.body.contains(marks), "{path}");
    }
}

/// The line under the question: who the app is, whose it is, and where this is. The address is the one
/// that was stored at setup, whatever a request says of itself.
#[tokio::test]
async fn the_line_of_a_sign_in_page_is_made_of_what_is_stored() {
    let server = Server::start().await;
    let (mut signed_in, _) = server.set_up().await;
    // An app of another organization than the only one that there was: it is named by its owner.
    let create = [
        "organization",
        "create",
        "Southwind",
        "--owner",
        "sam@example.com",
    ];
    run(&server.database, &create);
    let wiki = Mention {
        id: AppId::new(),
        name: "wiki".to_owned(),
        title: "Wiki".to_owned(),
    };
    let insert = "INSERT INTO apps (id, organization_id, issuer_id, name, title)
        SELECT";
    let owner = "FROM organizations o, issuers i WHERE o.title = 'Southwind'";
    server
        .database
        .run(format!(
            "{insert} '{}', o.id, i.id, 'wiki', 'Wiki' {owner}",
            wiki.id
        ))
        .await;
    // Hallkeep's words and the address first, before anything that somebody else wrote.
    let named = "<p class=\"soft small line\">This is the sign-in at <bdi>login.example.com</bdi>. It is \
        for <bdi>Wiki</bdi>, an app of <bdi>Southwind</bdi>.</p>";
    let unnamed =
        "<p class=\"soft small line\">This is the sign-in at <bdi>login.example.com</bdi>.</p>";

    let mut browser = server.browser();
    let id = pending(&server, &mut browser, Some(wiki.clone())).await;
    let id_of_theirs = pending(&server, &mut signed_in, Some(wiki)).await;
    for (path, line) in [
        (format!("/sign-in?request={id}"), named),
        (format!("/sign-in/password?request={id}"), named),
        ("/sign-in/password".to_owned(), unnamed),
        // Another browser's request names nothing.
        (format!("/sign-in?request={id_of_theirs}"), unnamed),
    ] {
        for (name, value) in [
            ("host", "elsewhere.example.net"),
            ("x-forwarded-host", "elsewhere.example.net"),
            ("x-forwarded-proto", "http"),
            ("forwarded", "host=elsewhere.example.net"),
        ] {
            browser.headers.insert(name, value.parse().unwrap());
        }
        let page = browser.get(&path).await;
        assert_eq!(page.status, 200, "{path}");
        assert!(page.body.contains(line), "{path}: {}", page.body);
        assert!(!page.body.contains("elsewhere.example.net"), "{path}");
    }
    let page = signed_in
        .get(&format!("/no-access?request={id_of_theirs}"))
        .await;
    assert_eq!(page.status, 200);
    assert!(page.body.contains(named), "{}", page.body);
    // The last page of a sign-out that an app asked for is drawn for `oidc`.
    let page = server.browser().get("/oauth/signed-out").await;
    assert_eq!(page.status, 200);
    assert!(page.body.contains(unnamed), "{}", page.body);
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
