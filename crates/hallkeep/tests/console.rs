//! The console's own addresses, against the running program. What the console shows is gone through in
//! a browser (`console/program`), so these hold whether it was included or not.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use hallkeep_core::{PendingRequest, SignIns};
use support::{BROWSER, SESSION, Server};
use time::OffsetDateTime;

/// Refusal R8 for the console, and that no page of it is ever kept.
#[tokio::test]
async fn no_page_of_the_console_is_framed_or_kept() {
    let server = Server::start().await;
    let mut browser = server.browser();
    for path in [
        "/console",
        "/console/",
        "/console/acme/groups?open=group.staff",
        "/console/none/of/these",
        "/console/_none",
        "/console/_assets/none.js",
        "/console/_assets/..%2Findex.html",
        "/console/_sign-in",
        "/console/_back",
    ] {
        let page = browser.get(path).await;
        assert!(page.status < 500, "{path}");
        let policy = page.header("content-security-policy");
        for part in [
            "default-src 'none'",
            "script-src 'self';",
            "style-src 'self';",
            "frame-ancestors 'none'",
            "form-action 'self'",
            "base-uri 'none'",
        ] {
            assert!(policy.contains(part), "{path}: {policy}");
        }
        assert!(!policy.contains("unsafe"));
        assert_eq!(page.header("x-frame-options"), "DENY");
        assert_eq!(page.header("x-content-type-options"), "nosniff");
        assert_eq!(page.header("referrer-policy"), "same-origin");
        assert_eq!(page.header("cache-control"), "no-store", "{path}");
        for inline in ["<style", "style=", "onclick", "<script>", "javascript:"] {
            assert!(!page.body.contains(inline), "{path}: {inline}");
        }
    }
    for none in ["none.js", "..%2Findex.html", "%FF"] {
        let file = browser.get(&format!("/console/_assets/{none}")).await;
        assert!((400..500).contains(&file.status), "{none}");
    }
    let sent = browser.submit("/console", String::new()).await;
    assert_eq!(sent.status, 405);
}

/// Before setup there is nobody who could sign in, and the sign-in page says so.
#[tokio::test]
async fn before_setup_signing_in_leads_to_the_page_that_says_so() {
    let server = Server::start().await;
    let mut browser = server.browser();
    let sent = browser.get("/console/_sign-in?to=/console/acme").await;
    assert_eq!((sent.status, sent.header("location")), (303, "/sign-in"));
    let back = browser.get("/console/_back?request=x").await;
    assert_eq!(back.header("location"), "/console");
}

#[tokio::test]
async fn whoever_signs_in_from_the_console_is_back_where_they_were() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let there = "/console/northwind-dental/groups?open=group.staff";
    let asked = there.replace('?', "%3F").replace('=', "%3D");
    // Also while the session still holds, because the API can ask for more than it shows.
    let page = browser.get(&format!("/console/_sign-in?to={asked}")).await;
    let sign_in = page.onward();
    assert!(sign_in.starts_with("/sign-in?request="), "{sign_in}");
    let before = browser.cookies[SESSION].clone();
    let done = browser.sign_in(&sign_in, &mut passkey).await;
    assert_ne!(browser.cookies[SESSION], before);
    let back = done.onward();
    assert!(back.starts_with("/console/_back?request="), "{back}");
    assert_eq!(browser.get(&back).await.onward(), there);

    // A browser without a cookie gets one, as from the pages.
    let mut new = server.browser();
    let page = new.get("/console/_sign-in").await;
    let cookie = page.header("set-cookie");
    assert!(cookie.ends_with("; Path=/; HttpOnly; SameSite=Lax; Secure"));
    let done = new.sign_in(&page.onward(), &mut passkey).await;
    assert_eq!(new.get(&done.onward()).await.onward(), "/console");
}

/// Refusal R2 for the console: nobody is sent anywhere but to a page of it, and only the browser that
/// left from there.
#[tokio::test]
async fn nobody_is_sent_from_the_sign_in_to_where_another_chose() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let left_from = async |browser: &mut support::Browser, to: &str| {
        let page = browser.get(&format!("/console/_sign-in?to={to}")).await;
        let onward = page.onward();
        onward.split_once("request=").unwrap().1.to_owned()
    };
    for bad in [
        "https://evil.example/console",
        "//evil.example/console",
        "/%5Cevil.example/console",
        "/console/../sign-out",
        "/console/_sign-in",
        "/apps",
        "/console&to=/console/acme",
        "%00",
        "%FF",
    ] {
        let request = left_from(&mut browser, bad).await;
        let page = browser
            .get(&format!("/console/_back?request={request}"))
            .await;
        assert_eq!(page.onward_or_console(), "/console", "{bad}");
    }
    let request = left_from(&mut browser, "/console/acme").await;
    let back = format!("/console/_back?request={request}");
    assert_eq!(
        browser.get(&back).await.onward_or_console(),
        "/console/acme"
    );
    let mut other = server.browser();
    assert_eq!(other.get(&back).await.onward_or_console(), "/console");
    other.get("/sign-in").await;
    assert!(other.cookies.contains_key(BROWSER));
    assert_eq!(other.get(&back).await.onward_or_console(), "/console");

    // What an app's sign-in kept is not the console's to go on with.
    let kept = PendingRequest {
        app: None,
        continue_at: "/oauth/continue".to_owned(),
        data: r#"{"to": "/console/acme"}"#.to_owned(),
    };
    let now = OffsetDateTime::now_utc();
    let kept = server.store.keep_request(browser.hash(), &kept, now);
    let kept = kept.await.unwrap();
    let page = browser.get(&format!("/console/_back?request={kept}")).await;
    assert_eq!(page.onward_or_console(), "/console");
    for none in ["", "?request=x", "?request=a&request=b"] {
        let page = browser.get(&format!("/console/_back{none}")).await;
        assert_eq!(page.onward_or_console(), "/console", "{none}");
    }
}

impl support::Page {
    /// Where it sends the browser. `/console` alone has no issuer before it.
    fn onward_or_console(&self) -> String {
        assert_eq!(self.status, 303);
        match self.header("location") {
            "/console" => "/console".to_owned(),
            _ => self.onward(),
        }
    }
}

/// The owner lands in the console, and someone who only opens apps on their apps.
#[tokio::test]
async fn everyone_lands_where_they_have_something_to_do() {
    let server = Server::start().await;
    assert_eq!(server.browser().get("/").await.status, 503);
    let (mut browser, _) = server.set_up().await;
    assert_eq!(browser.get("/").await.onward(), "/console");
    let to_the_console = "https://login.example.com/console\"";
    assert!(browser.get("/apps").await.body.contains(to_the_console));
    assert_eq!(server.browser().get("/").await.onward(), "/sign-in");
    server
        .database
        .run("DELETE FROM membership_roles".to_owned())
        .await;
    assert_eq!(browser.get("/").await.onward(), "/apps");
    assert!(!browser.get("/apps").await.body.contains(to_the_console));
}
