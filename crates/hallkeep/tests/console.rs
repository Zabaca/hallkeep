//! The console's own addresses, against the running program. What the console shows is gone through in
//! a browser (`tests/browser`), so these hold whether it was included or not.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use hallkeep_core::{PendingRequest, Visitor, Waiting};
use support::{BROWSER, CONSOLE_POLICY, SESSION, Server};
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
        assert_eq!(policy, CONSOLE_POLICY, "{path}");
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

    // A browser without a cookie gets one for this alone, as on the way to an app. It opens two tabs
    // at once here, and neither takes the other's.
    let mut new = server.browser();
    let (mut one, mut two) = (new.clone(), new.clone());
    let first = one.get("/console/_sign-in").await;
    let second = two.get(&format!("/console/_sign-in?to={asked}")).await;
    let cookie = first.header("set-cookie");
    let (_, id) = first.header("location").split_once("request=").unwrap();
    let start = format!("{BROWSER}_{}=", id.replace('-', ""));
    assert!(cookie.starts_with(&start), "{id}");
    assert!(cookie.ends_with("; Path=/; HttpOnly; SameSite=Lax; Max-Age=3600; Secure"));
    new.cookies.extend(one.cookies);
    new.cookies.extend(two.cookies);
    assert_eq!(new.cookies.len(), 2);
    for (left_by, to) in [(first, "/console"), (second, there)] {
        let done = new.sign_in(&left_by.onward(), &mut passkey).await;
        assert_eq!(new.get(&done.onward()).await.onward(), to);
    }
    // Nothing of that is left behind.
    let left: Vec<_> = new.cookies.keys().map(String::as_str).collect();
    assert_eq!(left, [SESSION]);
}

/// Refusal R20: anyone can open the way to the sign-in, as often as they like, and what is kept for it
/// has the limits of a request of an app.
#[tokio::test]
async fn visits_from_the_console_do_not_pile_up() {
    let server = Server::start().await;
    let (mut signed_in, mut passkey) = server.set_up().await;
    let waiting = "SELECT count(*)::text FROM pending_requests".to_owned();
    let leave = async |browser: &mut support::Browser, turn: usize| {
        let to = format!("/console/_sign-in?to=/console/acme/{turn}");
        browser.get(&to).await.onward()
    };
    let mut stranger = server.browser();
    let mut visits = Vec::new();
    for turn in 0..30 {
        visits.push(leave(&mut stranger, turn).await);
        assert!(stranger.cookies.len() <= 10);
    }
    assert_eq!(stranger.cookies.len(), 10);
    assert_eq!(server.database.value(waiting.clone()).await, "10");
    for (turn, to) in [
        (19, "/"),
        (20, "/console/acme/20"),
        (29, "/console/acme/29"),
    ] {
        let mut browser = stranger.clone();
        let done = browser.sign_in(&visits[turn], &mut passkey).await.onward();
        let ends_at = match to {
            "/" => done,
            _ => browser.get(&done).await.onward(),
        };
        assert_eq!(ends_at, to);
    }
    // One that has a cookie for everything, with what it has beside that.
    let mut known = stranger.clone();
    known.cookies.extend(signed_in.cookies.clone());
    assert!(known.cookies.contains_key(BROWSER));
    for turn in 0..12 {
        leave(&mut known, turn).await;
    }
    assert_eq!(server.database.value(waiting.clone()).await, "10");

    // When there are too many of everyone's, those of whoever has the most make room.
    let fill = "INSERT INTO pending_requests (id, browser_hash, continue_at, data, expires_at)
        SELECT gen_random_uuid(), sha256(n::text::bytea), '/a', '{}', now() + interval '1 hour'
        FROM generate_series(1, 20000) AS n";
    server.database.run(fill).await;
    let mut late = server.browser();
    let to = leave(&mut late, 1).await;
    let kept = server.database.value(waiting).await;
    assert!(kept.parse::<u32>().unwrap() <= 20_000, "{kept}");
    let done = late.sign_in(&to, &mut passkey).await.onward();
    assert_eq!(late.get(&done).await.onward(), "/console/acme/1");
    assert_eq!(signed_in.get("/console").await.header("location"), "");
}

/// The sign-in page sends whoever is signed in back to the first page. So when there can be no request to sign
/// in with, they are told so, and whoever is not signed in begins at the first page.
#[tokio::test]
async fn whoever_cannot_begin_a_sign_in_is_told_and_not_sent_round() {
    const GO: &str = "/console/_sign-in?to=/console/northwind-dental";
    let server = Server::start().await;
    let (signed_in, _) = server.set_up().await;
    let mut over = signed_in.clone();
    let mut made_up = server.browser();
    let cookie = support::altered(&signed_in.cookies[SESSION]);
    made_up.cookies.insert(SESSION.to_owned(), cookie);
    let refused = async |status: u16, code: &str| {
        let mut signed_in = signed_in.clone();
        let page = signed_in.get(GO).await;
        assert_eq!(page.status, status, "{}", page.body);
        assert!(page.body.contains(code), "{code}: {}", page.body);
        assert_eq!(page.header("cache-control"), "no-store");
        assert_eq!(page.header("x-frame-options"), "DENY");
        for mut other in [server.browser(), made_up.clone()] {
            let page = other.get(GO).await;
            assert_eq!((page.status, page.header("location")), (303, "/sign-in"));
            assert_eq!(page.header("retry-after"), "");
            assert_eq!(other.get("/sign-in").await.status, 200);
        }
        page
    };

    // Each has begun one, and then as many as it may.
    for mut browser in [signed_in.clone(), server.browser(), made_up.clone()] {
        assert!(browser.get(GO).await.onward().contains("?request="));
    }
    let used_up = "UPDATE tries SET held_until = now() + interval '90 seconds',
        kept_until = now() + interval '1 hour' WHERE kind = 'sign_in_begun'";
    server.database.run(used_up).await;
    let page = refused(429, "That was tried too often").await;
    let wait: u32 = page.header("retry-after").parse().unwrap();
    // The database's clock and the program's are two, and the program rounds up.
    assert!((30..=95).contains(&wait), "{wait}");

    // What is kept for it cannot be.
    server.database.run("DELETE FROM tries").await;
    let hold = "CREATE FUNCTION not_now() RETURNS trigger LANGUAGE plpgsql AS
            $$ BEGIN RAISE EXCEPTION 'not now'; END $$;
        CREATE TRIGGER not_now BEFORE INSERT ON pending_requests FOR EACH ROW EXECUTE FUNCTION not_now()";
    server.database.run(hold).await;
    // What was refused a moment ago is remembered for a few seconds.
    let mut waited = 0;
    while signed_in.clone().get(GO).await.status == 429 {
        waited += 1;
        assert!(waited < 100, "it is held for good");
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    let page = refused(500, "Something went wrong here").await;
    assert!(!page.body.contains("not now"), "{}", page.body);

    // A session that is over is none.
    server
        .database
        .run("UPDATE sessions SET revoked_at = now()")
        .await;
    let page = over.get(GO).await;
    assert_eq!((page.status, page.header("location")), (303, "/sign-in"));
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
    let kept = server.store.keep_request(
        Visitor {
            browser: browser.hash(),
            also: &[],
            from: None,
            person: None,
        },
        &kept,
        now,
    );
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
    for page in ["/apps", "/ways-in"] {
        let page = browser.get(page).await;
        assert!(page.body.contains(to_the_console), "{}", page.body);
    }
    assert_eq!(server.browser().get("/").await.onward(), "/sign-in");
    server
        .database
        .run("DELETE FROM membership_roles".to_owned())
        .await;
    assert_eq!(browser.get("/").await.onward(), "/apps");
    for page in ["/apps", "/ways-in"] {
        let page = browser.get(page).await;
        assert_eq!(page.status, 200);
        assert!(!page.body.contains(to_the_console), "{}", page.body);
    }
}
