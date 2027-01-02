//! Refusal R59: what an organization, and each of its apps, shows of itself on the pages of the way in
//! (ticket 43).

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::{AppId, Mention};
use reqwest::Method;
use serde_json::{Value, json};
use support::{Browser, Page, Server, field, pending, run};

const LOOK: &str = "/api/v1/organizations/northwind-dental/look";
const HELP: &str = "https://help.example.com/sign-in";
const TERMS: &str = "https://example.com/terms?v=2#people";
const PRIVACY: &str = "https://example.com/privacy";
/// 240 by 72, with a note in the file.
const NOTED: &str = "iVBORw0KGgoAAAANSUhEUgAAAPAAAABIAQMAAADyAurJAAAAIGNIUk0AAHomAACAhAAA+gAAAIDoAAB1MAAA6mAAADqYAAAXcJy6UTwAAAADUExURRp/ZFSz2wQAAAAYdEVYdGNvbW1lbnQAbWFkZS1hdC10aGUtZGVza0iDNugAAAAZSURBVEjHY2AYBaNgFIyCUTAKRsEoGBoAAAi4AAG7G+6bAAAAAElFTkSuQmCC";
/// 100 by 40, another one.
const PALE: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAAoAQMAAAAyts0AAAAAA1BMVEX09PDY2jBzAAAAD0lEQVQoz2NgGAWjgHgAAAIwAAEse+c0AAAAAElFTkSuQmCC";
/// 100 by 40, a black bar with nothing behind it.
const BLACK: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAAoCAYAAAAIeF9DAAAATklEQVRo3u3RMQ6AMAwEwcD//5zUSDQ0eIuZ2sVZuxYAAADQcX243dNjh/7+1T09gCdBYgSJESRGkBhBYgSJESRGkBhBAAAAAAAAAODdAUFSARZPSwfzAAAAAElFTkSuQmCC";

async fn app(owner: &mut Browser, name: &str) -> Mention<AppId> {
    let short = name.to_lowercase();
    let body = json!({
        "name": short,
        "title": name,
        "oidc": { "redirect_addresses": ["https://wiki.example.com/callback"] },
    });
    let made = owner
        .post("/api/v1/organizations/northwind-dental/apps", &body)
        .await;
    assert_eq!(made.status, 201, "{}", made.body);
    Mention {
        id: made.json()["id"].as_str().unwrap().parse().unwrap(),
        name: short,
        title: name.to_owned(),
    }
}

/// Whoever set up asks through their own browser, a moment after they signed in.
async fn set(owner: &mut Browser, path: &str, look: Value) {
    let said = owner.patch(path, &look).await;
    assert_eq!(said.status, 200, "{}", said.body);
}

/// A page of the way in in its two halves: the question, and the answer.
/// The side of the question, with the links that go with it and come last, and the side of the answer.
fn halves(page: &Page) -> (String, &str) {
    let (question, answer) = page.body.split_once("<div class=\"answer").unwrap();
    let Some((answer, links)) = answer.split_once("<p class=\"small links\">") else {
        return (question.to_owned(), answer);
    };
    // The side of the answer has ended before them.
    let [opened, closed] = ["<div", "</div"].map(|tag| answer.matches(tag).count());
    assert_eq!(closed, opened + 1, "{answer}");
    (format!("{question}{links}"), answer)
}

fn shows_nothing(page: &Page, of: &str) {
    for part in [
        "/look/",
        HELP,
        "example.com/terms",
        PRIVACY,
        "class=\"small links\"",
        "<blockquote",
    ] {
        assert!(!page.body.contains(part), "{of}: {part}: {}", page.body);
    }
}

#[tokio::test]
async fn a_colour_that_cannot_be_read_and_a_link_that_is_not_safe_are_refused() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let long = format!("https://example.com/{}", "a".repeat(2000));
    let wordy = "word ".repeat(25);
    for (part, sent) in [
        ("colour", "teal"),
        ("colour", "#12345"),
        ("colour", "#1a7f6480"),
        ("colour", "url(https://example.com/a.png)"),
        ("colour", "#fff;}body{display:none"),
        ("colour", ""),
        ("help_address", "http://example.com/help"),
        ("help_address", "HTTPS://example.com/help"),
        ("help_address", "javascript:alert(1)"),
        ("help_address", "data:text/html,hello"),
        ("terms_address", "//example.com/terms"),
        ("terms_address", "/terms"),
        ("terms_address", "https://"),
        ("terms_address", "https:///terms"),
        ("terms_address", "https://sam@example.com/terms"),
        ("privacy_address", "https://sam:secret@example.com/privacy"),
        ("privacy_address", "https://example.com/a b"),
        ("privacy_address", "https://example.com/\u{202e}txt"),
        (
            "privacy_address",
            "https://example.com\\@elsewhere.example.net/",
        ),
        // A browser reads another host than the one that is written.
        ("help_address", "https://example.com%2eevil.example.net/"),
        ("help_address", "https://exampIe.com/help"),
        ("terms_address", "https://EXAMPLE.com/terms"),
        ("privacy_address", "https://0x7f.1/privacy"),
        ("privacy_address", &long),
        // Nothing in the line can be followed or called, and it is one line that shows all it holds.
        ("line", ""),
        ("line", "Welcome.\nType your password below."),
        ("line", "Welcome \u{202e}kcab"),
        ("line", "Lost? See help.example.com"),
        ("line", "Lost? See help\u{200b}.example\u{200b}.com"),
        ("line", "Write to desk@example.com"),
        ("line", "https://example.com"),
        ("line", "Call 020 7946 0958"),
        ("line", "Call 020\u{2013}7946\u{2013}0958"),
        ("line", "Lost? Write to mailto:desk"),
        ("line", &wordy),
    ] {
        let said = owner.patch(LOOK, &json!({ part: sent })).await;
        assert_eq!(said.status, 422, "{part} {sent}: {}", said.body);
        assert_eq!(said.json()["field"], part, "{sent}");
    }
    let is = owner.get(LOOK).await.json();
    for part in [
        "colour",
        "line",
        "help_address",
        "terms_address",
        "privacy_address",
    ] {
        assert_eq!(is["set"][part], Value::Null, "{part}");
    }
}

#[tokio::test]
async fn nothing_of_a_look_but_the_colour_is_on_the_answer_side() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let wiki = app(&mut owner, "Wiki").await;
    let organization = json!({ "colour": "#1A7F64", "help_address": HELP, "terms_address": TERMS });
    set(&mut owner, LOOK, organization).await;
    // The app's own stands over its organization's, part by part.
    let of_the_app = "/api/v1/organizations/northwind-dental/apps/wiki/look";
    set(
        &mut owner,
        of_the_app,
        json!({ "privacy_address": PRIVACY }),
    )
    .await;
    let is = owner.get(of_the_app).await.json();
    assert_eq!(is["set"]["colour"], Value::Null);
    assert_eq!(is["shown"]["colour"], "#1a7f64");
    assert_eq!(is["shown"]["terms_address"], TERMS);

    let mut browser = server.browser();
    let id = pending(&server, &mut browser, Some(wiki.clone())).await;
    for path in [
        format!("/sign-in?request={id}"),
        format!("/sign-in/password?request={id}"),
    ] {
        let page = browser.get(&path).await;
        assert_eq!(page.status, 200, "{path}");
        let (question, answer) = halves(&page);
        assert!(question.contains("/look/1a7f64.css"), "{path}: {question}");
        for link in [HELP, "https://example.com/terms?v=2#people", PRIVACY] {
            let link = format!("href=\"{}\" rel=\"noreferrer\"", link.replace('&', "&#38;"));
            assert!(question.contains(&link), "{path}: {link}: {question}");
        }
        for part in [HELP, "example.com/terms", PRIVACY, "/look/", "<img"] {
            assert!(!answer.contains(part), "{path}: {part}: {answer}");
        }
    }
    // A sign-in for no app looks as the only organization does, without the app's own part.
    let page = browser.get("/sign-in").await;
    let (question, _) = halves(&page);
    assert!(question.contains("/look/1a7f64.css"), "{question}");
    assert!(question.contains(HELP) && !question.contains(PRIVACY));

    // The sheet says the accent and nothing else, and no other name is a sheet.
    let start = page.body.find("/assets/").unwrap() + "/assets/".len();
    let version = page.body[start..].split('/').next().unwrap();
    let sheet = browser
        .get(&format!("/assets/{version}/look/1a7f64.css"))
        .await;
    assert_eq!(sheet.status, 200);
    assert_eq!(sheet.header("content-type"), "text/css; charset=utf-8");
    let said: Vec<_> = sheet
        .body
        .trim()
        .strip_prefix(":root{")
        .and_then(|sheet| sheet.strip_suffix('}'))
        .unwrap()
        .split(';')
        .map(|one| one.split_once(':').unwrap().0)
        .collect();
    let accent = [
        "--accent",
        "--accent-hover",
        "--on-accent",
        "--on-accent-soft",
        "--in-accent",
    ];
    assert_eq!(said, accent);
    for other in [
        "look/1A7F64.css",
        "look/1a7f6.css",
        "look/1a7f644.css",
        "look/red.css",
        "look/1a7f64.js",
        "styles/1a7f64.css",
        "look/..%2f1a7f64.css",
    ] {
        let said = browser.get(&format!("/assets/{version}/{other}")).await;
        assert_eq!(said.status, 404, "{other}");
    }
}

/// An invitation is the organization's, and the page of somebody's apps is that of the only one that they
/// belong to. Neither has an app, and the links stay off the page of apps.
#[tokio::test]
async fn a_line_of_text_is_quoted_on_the_question_side_under_whose_it_is() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let wiki = app(&mut owner, "Wiki").await;
    let words = "Welcome back. Lost? Ask <the> front desk.";
    set(&mut owner, LOOK, json!({ "line": words })).await;
    let said = "<figcaption><bdi>Northwind Dental</bdi> says</figcaption><blockquote dir=\"auto\">";
    let escaped = "Welcome back. Lost? Ask &#60;the&#62; front desk.</blockquote>";

    let mut browser = server.browser();
    let id = pending(&server, &mut browser, Some(wiki.clone())).await;
    // A sign-in for an app and one for none, each with the name right before the words.
    for path in [format!("/sign-in?request={id}"), "/sign-in".to_owned()] {
        let page = browser.get(&path).await;
        let (question, answer) = halves(&page);
        let quoted = format!("{said}{escaped}");
        assert!(question.contains(&quoted), "{path}: {question}");
        assert!(!answer.contains("Welcome back"), "{path}: {answer}");
    }

    // The app's own stands in its place.
    let of_the_app = "/api/v1/organizations/northwind-dental/apps/wiki/look";
    let own = json!({ "line": "The wiki of the practice." });
    set(&mut owner, of_the_app, own).await;
    let page = browser.get(&format!("/sign-in?request={id}")).await;
    let own = "The wiki of the practice.</blockquote>";
    assert!(page.body.contains(own), "{}", page.body);
    assert!(!page.body.contains("Welcome back"), "{}", page.body);

    // What is taken away is said no more.
    set(&mut owner, LOOK, json!({ "line": null })).await;
    let page = browser.get("/sign-in").await;
    assert!(!page.body.contains("<figure"), "{}", page.body);
}

#[tokio::test]
async fn a_file_sets_a_look_and_an_agents_waits_as_it_does_by_hand() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    app(&mut owner, "Wiki").await;
    let here = "/api/v1/organizations/northwind-dental";
    let plans = format!("{here}/plans");
    let file = |text: &str| json!({ "file": "hallkeep.toml", "text": text });

    // A line that could be followed is refused where it stands.
    let bad = "[organization.look]\nline = \"See help.example.com\"\n";
    let refused = owner.post(&plans, &file(bad)).await;
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert!(
        refused.body.contains("organization.look.line"),
        "{}",
        refused.body
    );

    let text = format!(
        "[organization.look]\ncolour = \"#1A7F64\"\nline = \"Welcome back.\"\nhelp_address = \"{HELP}\"\n\
         [apps.wiki.look]\nterms_address = \"{TERMS}\"\n\
         [apps.pay]\ntitle = \"Pay\"\n\
         [apps.pay.saml]\nid = \"https://pay.example.com/sp\"\n\
         addresses = [{{ address = \"https://pay.example.com/acs\" }}]\n\
         [apps.pay.look]\nline = \"Pay what is due.\"\n"
    );
    let plan = owner.post(&plans, &file(&text)).await;
    assert_eq!(plan.status, 200, "{}", plan.body);
    let id = plan.json()["id"].as_str().unwrap().to_owned();
    let applied = owner.post(&format!("{plans}/{id}/apply"), &json!({})).await;
    assert_eq!(applied.status, 200, "{}", applied.body);
    let is = owner.get(&format!("{here}/apps/wiki/look")).await.json();
    assert_eq!(is["set"]["terms_address"], TERMS);
    assert_eq!(is["shown"]["line"], "Welcome back.");
    assert_eq!(is["shown"]["colour"], "#1a7f64");
    // An app that uses SAML has a look as any other.
    let is = owner.get(&format!("{here}/apps/pay/look")).await.json();
    assert_eq!(is["set"]["line"], "Pay what is due.");
    // Once done, the same file asks for nothing.
    let again = owner.post(&plans, &file(&text)).await;
    assert_eq!(again.json()["changes"], json!([]), "{}", again.body);
    let export = owner.get(&format!("{here}/export")).await;
    for part in [
        "[organization.look]",
        "line = \\\"Welcome back.\\\"",
        "[apps.wiki.look]",
        "[apps.pay.look]",
        "line = \\\"Pay what is due.\\\"",
    ] {
        assert!(export.body.contains(part), "{part}: {}", export.body);
    }

    // An agent that applies a file with another line waits for a person, who reads it.
    let key = json!({ "agent": "helper-agent", "role": "admin", "expires_in_days": 5 });
    let made = owner.post(&format!("{here}/keys"), &key).await;
    let key = made.json()["secret"].as_str().unwrap().to_owned();
    let http = reqwest::Client::new();
    let asks = async |path: String, body: Value| {
        let request = http
            .post(format!("{}{path}", server.base))
            .bearer_auth(&key);
        let answer = request.json(&body).send().await.unwrap();
        let status = answer.status().as_u16();
        (status, answer.json::<Value>().await.unwrap())
    };
    let other = "[organization.look]\nline = \"Ask the front desk.\"\n";
    let (status, plan) = asks(plans.clone(), file(other)).await;
    assert_eq!(status, 200, "{plan}");
    let id = plan["id"].as_str().unwrap();
    let (status, said) = asks(format!("{plans}/{id}/apply"), json!({})).await;
    assert_eq!(status, 202, "{said}");
    assert_eq!(said["approval"]["risks"], json!(["changes_sign_in_page"]));
    let guest = server.browser().get("/sign-in").await;
    assert!(!guest.body.contains("front desk"), "{}", guest.body);
    let path = said["approval"]["page"].as_str().unwrap();
    let path = path.strip_prefix(support::ISSUER).unwrap();
    let page = owner.get(path).await;
    assert!(page.body.contains("Ask the front desk."), "{}", page.body);

    // Empty text takes a part away, which waits for nobody.
    let gone = "[organization.look]\nline = \"\"\n";
    let (_, plan) = asks(plans.clone(), file(gone)).await;
    let id = plan["id"].as_str().unwrap();
    let (status, said) = asks(format!("{plans}/{id}/apply"), json!({})).await;
    assert_eq!(status, 200, "{said}");
}

/// The look alone makes the organization the file's, so that no other file sets it behind its back.
#[tokio::test]
async fn a_second_file_cannot_set_the_look_that_a_first_one_sets() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let plans = "/api/v1/organizations/northwind-dental/plans";
    let look = |file: &str, line: &str| {
        let text = format!("[organization.look]\nline = \"{line}\"\n");
        json!({ "file": file, "text": text })
    };

    let plan = owner.post(plans, &look("a.toml", "Of the first.")).await;
    assert_eq!(plan.status, 200, "{}", plan.body);
    let id = plan.json()["id"].as_str().unwrap().to_owned();
    let applied = owner.post(&format!("{plans}/{id}/apply"), &json!({})).await;
    assert_eq!(applied.status, 200, "{}", applied.body);

    let refused = owner.post(plans, &look("b.toml", "Of the second.")).await;
    assert_eq!(refused.status, 422, "{}", refused.body);
    let code = &refused.json()["faults"][0]["code"];
    assert_eq!(code, "set_by_another_file", "{}", refused.body);
}

#[tokio::test]
async fn the_preview_is_the_sign_in_page_with_nobodys_form_and_no_script() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    app(&mut owner, "Wiki").await;
    let look = json!({ "colour": "#1a7f64", "line": "Welcome back.", "help_address": HELP });
    set(&mut owner, LOOK, look).await;
    let of_the_app = "/api/v1/organizations/northwind-dental/apps/wiki/look";

    let page = async |owner: &mut Browser, path: &str| {
        let got = owner.get(path).await;
        assert_eq!(got.status, 200, "{path}: {}", got.body);
        got.json()["page"].as_str().unwrap().to_owned()
    };
    let shown = page(&mut owner, &format!("{LOOK}/preview")).await;
    for part in [
        "Use your passkey",
        "Welcome back.",
        "/look/1a7f64.css",
        ">Help<span",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    // Every link and form leads nowhere, those of the look too.
    assert!(!shown.contains(HELP), "{shown}");
    let mut leads = 0;
    for tag in shown.split('<') {
        let name = match tag.split_whitespace().next() {
            Some("a") => " href=\"",
            Some("form") => " action=\"",
            _ => continue,
        };
        let to = tag
            .split_once(name)
            .and_then(|(_, rest)| rest.split('"').next());
        assert_eq!(to, Some("about:invalid"), "{tag}");
        leads += 1;
    }
    assert!(leads >= 3, "{shown}");
    // Nothing on it runs, and nothing in it is anybody's.
    assert!(!shown.contains("<script"), "{shown}");
    assert!(!shown.contains("<noscript"), "{shown}");
    assert!(shown.contains("name=\"form\" value=\"\""), "{shown}");
    assert!(!shown.contains("name=\"request\""), "{shown}");

    // A colour that is not saved, and none. What is saved stays as it is.
    let tried = page(&mut owner, &format!("{LOOK}/preview?colour=%23ff8800")).await;
    assert!(tried.contains("/look/ff8800.css"), "{tried}");
    let without = page(&mut owner, &format!("{LOOK}/preview?colour=")).await;
    assert!(!without.contains("/look/"), "{without}");
    let saved = owner.get(LOOK).await.json();
    assert_eq!(saved["set"]["colour"], "#1a7f64");

    // An app's page names it and whose it is, and an app without a colour takes the organization's.
    set(&mut owner, of_the_app, json!({ "colour": "#7a1f5c" })).await;
    let own = page(&mut owner, &format!("{of_the_app}/preview")).await;
    for part in [
        "Sign in to open Wiki",
        "an app of <bdi>Northwind Dental</bdi>",
        "/look/7a1f5c.css",
    ] {
        assert!(own.contains(part), "{part}: {own}");
    }
    let theirs = page(&mut owner, &format!("{of_the_app}/preview?colour=")).await;
    assert!(theirs.contains("/look/1a7f64.css"), "{theirs}");

    for (path, code) in [
        (format!("{LOOK}/preview?colour=nothing"), "colour"),
        (format!("{LOOK}/preview?line=Other"), "line"),
    ] {
        let refused = owner.get(&path).await;
        assert_eq!(refused.status, 422, "{path}: {}", refused.body);
        let field = &refused.json()["faults"][0]["field"];
        assert_eq!(field, code, "{path}: {}", refused.body);
    }
    let guest = server.browser().get(&format!("{LOOK}/preview")).await;
    assert_eq!(guest.status, 401, "{}", guest.body);
}

#[tokio::test]
async fn an_invitation_and_my_apps_look_as_their_organization() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let look = json!({ "colour": "#1a7f64", "terms_address": TERMS });
    set(&mut owner, LOOK, look).await;
    let invitations = "/api/v1/organizations/northwind-dental/invitations";
    let body = json!({ "address": "kim@example.com" });
    let made = owner.post(invitations, &body).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = made.json()["link"].as_str().unwrap().to_owned();
    let page = server
        .browser()
        .get(link.strip_prefix(support::ISSUER).unwrap())
        .await;
    assert_eq!(page.status, 200, "{}", page.body);
    let (question, answer) = halves(&page);
    assert!(question.contains("/look/1a7f64.css"), "{question}");
    assert!(question.contains("example.com/terms"), "{question}");
    for part in ["example.com/terms", "/look/"] {
        assert!(!answer.contains(part), "{part}: {answer}");
    }

    // With a picture too, which the page of apps does not show, and neither does signing out fail.
    let own = format!("{LOOK}/picture");
    let said = owner.put_file(&own, "image/png", file(PALE)).await;
    assert_eq!(said.status, 200, "{}", said.body);
    let page = owner.get("/apps").await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(page.body.contains("/look/1a7f64.css"), "{}", page.body);
    assert!(!page.body.contains("example.com/terms"), "{}", page.body);
    assert_eq!(owner.get("/sign-out").await.status, 200);
}

/// The invitation of an app's new customer looks as the app's sign-in does: in what the app has set, over what
/// its owner has, and never in what the customer itself has.
#[tokio::test]
async fn an_invitation_that_brings_an_app_looks_as_the_app_does() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    app(&mut owner, "Wiki").await;
    let organization = json!({ "colour": "#1a7f64", "terms_address": TERMS });
    set(&mut owner, LOOK, organization).await;
    let of_the_app = "/api/v1/organizations/northwind-dental/apps/wiki/look";
    let own = json!({ "colour": "#990000", "line": "Ask the wiki desk." });
    set(&mut owner, of_the_app, own).await;
    let picture = format!("{of_the_app}/picture");
    let said = owner.put_file(&picture, "image/png", file(PALE)).await;
    assert_eq!(said.status, 200, "{}", said.body);

    let customer = json!({ "title": "Lakeside Bakery", "owner": "sam@example.com" });
    let customers = "/api/v1/organizations/northwind-dental/apps/wiki/customers";
    let made = owner.post(customers, &customer).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = made.json()["link"].as_str().unwrap().to_owned();
    let link = link.strip_prefix(support::ISSUER).unwrap().to_owned();
    let id = made.json()["id"].as_str().unwrap().to_owned();
    server
        .database
        .run(format!(
            "INSERT INTO looks (organization_id, colour, line)
            VALUES ('{id}', '#123456', 'We are the bakery.')"
        ))
        .await;

    // Whoever is signed in to the browser or not.
    let mut browser = server.browser();
    for page in [browser.get(&link).await, owner.get(&link).await] {
        assert_eq!(page.status, 200, "{}", page.body);
        let (question, _) = halves(&page);
        for part in [
            "/look/990000.css",
            "Ask the wiki desk.",
            "<bdi>Northwind Dental</bdi> says",
            "example.com/terms",
            "/look/picture/",
        ] {
            assert!(question.contains(part), "{part}: {question}");
        }
        for theirs in ["123456", "We are the bakery."] {
            assert!(!page.body.contains(theirs), "{theirs}: {}", page.body);
        }
    }

    // An app with nothing of its own looks as its owner does, and an owner with nothing gives none.
    let none = json!({ "colour": null, "line": null });
    set(&mut owner, of_the_app, none).await;
    let gone = owner.delete(&picture).await;
    assert_eq!(gone.status, 200, "{}", gone.body);
    let page = browser.get(&link).await;
    assert!(page.body.contains("/look/1a7f64.css"), "{}", page.body);
    let none = json!({ "colour": null, "terms_address": null });
    set(&mut owner, LOOK, none).await;
    shows_nothing(&browser.get(&link).await, "no look of the app or its owner");

    // Without the app it is an invitation like any other.
    server
        .database
        .run(format!(
            "DELETE FROM app_organizations WHERE served_organization_id = '{id}'"
        ))
        .await;
    let page = browser.get(&link).await;
    assert!(page.body.contains("/look/123456.css"), "{}", page.body);
    assert!(
        page.body.contains("<bdi>Lakeside Bakery</bdi> says"),
        "{}",
        page.body
    );
}

/// A page that decides about Hallkeep itself, and a page that says that something is wrong, is never
/// framed by what an organization chose.
#[tokio::test]
async fn an_error_page_and_a_page_about_hallkeep_itself_show_no_look() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let all = json!({
        "colour": "#1a7f64",
        "line": "Welcome back.",
        "help_address": HELP,
        "terms_address": TERMS,
        "privacy_address": PRIVACY,
    });
    set(&mut owner, LOOK, all).await;
    for path in [
        "/approvals",
        "/invitation/nothing",
        "/nowhere",
        "/setup/nothing",
    ] {
        let page = owner.get(path).await;
        shows_nothing(&page, path);
    }
    let mut guest = server.browser();
    for path in ["/recover", "/recover/asked", "/invitation/nothing"] {
        let page = guest.get(path).await;
        shows_nothing(&page, path);
    }
    // A form that does not carry what it has to is answered by an error.
    let refused = guest.submit("/sign-in", "form=nothing".to_owned()).await;
    assert!(refused.status >= 400, "{}", refused.status);
    shows_nothing(&refused, "a refused form");
}

/// Two organizations: neither's look is shown for the other, and a sign-in that is for no app looks as
/// none does.
#[tokio::test]
async fn another_organizations_look_is_not_shown() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let wiki = app(&mut owner, "Wiki").await;
    set(&mut owner, LOOK, json!({ "help_address": HELP })).await;
    let create = [
        "organization",
        "create",
        "Southwind",
        "--owner",
        "sam@example.com",
    ];
    run(&server.database, &create);
    // Their customer, to whom the app is open, has a look of its own.
    server
        .database
        .run(format!(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
            WHERE a.id = '{}' AND o.name = 'southwind';
            INSERT INTO looks (organization_id, colour, terms_address)
            SELECT id, '#990000', 'https://southwind.example.net/terms' FROM organizations
            WHERE name = 'southwind'",
            wiki.id
        ))
        .await;
    let mut browser = server.browser();
    let id = pending(&server, &mut browser, Some(wiki)).await;
    let page = browser.get(&format!("/sign-in?request={id}")).await;
    assert!(page.body.contains(HELP), "{}", page.body);
    for theirs in ["southwind.example.net", "990000"] {
        assert!(!page.body.contains(theirs), "{}", page.body);
    }
    let page = browser.get("/sign-in").await;
    assert_eq!(page.status, 200);
    for one in [HELP, "southwind.example.net", "/look/"] {
        assert!(!page.body.contains(one), "{one}: {}", page.body);
    }
    // Nor is it read or changed by the owner of the first.
    let theirs = "/api/v1/organizations/southwind/look";
    assert_eq!(owner.get(theirs).await.status, 404);
    let said = owner.patch(theirs, &json!({ "colour": "#000000" })).await;
    assert_eq!(said.status, 404, "{}", said.body);
}

/// The page of a sign-in that was begun before the organization of its app ended, which now says nothing
/// of whose the app is. It does not look as the one that is left does.
#[tokio::test]
async fn a_page_of_an_app_whose_organization_has_ended_takes_no_others_look() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let wiki = app(&mut owner, "Wiki").await;
    let create = [
        "organization",
        "create",
        "Southwind",
        "--owner",
        "sam@example.com",
    ];
    run(&server.database, &create);
    let own = format!("{LOOK}/picture");
    let said = owner.put_file(&own, "image/png", file(NOTED)).await;
    assert_eq!(said.status, 200, "{}", said.body);
    let picture = said.json()["shown"]["picture"]["address"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(fetch(&server, &picture).await.0, 200);
    server
        .database
        .run(
            "INSERT INTO looks (organization_id, colour, terms_address)
            SELECT id, '#990000', 'https://southwind.example.net/terms' FROM organizations
            WHERE name = 'southwind'",
        )
        .await;
    let mut browser = server.browser();
    let id = pending(&server, &mut browser, Some(wiki)).await;
    run(
        &server.database,
        &["end-organization", "northwind-dental", "--yes"],
    );
    // Nor is its picture given out any more, to whoever has its address.
    assert_eq!(fetch(&server, &picture).await.0, 404);
    // With one left, a sign-in for no app looks as that one.
    let page = browser.get("/sign-in").await;
    assert!(page.body.contains("southwind.example.net"), "{}", page.body);
    let page = browser.get(&format!("/sign-in?request={id}")).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(page.body.contains("Wiki"), "{}", page.body);
    for theirs in ["southwind.example.net", "990000", "/look/"] {
        assert!(!page.body.contains(theirs), "{}", page.body);
    }
}

/// A link on the page where people sign in leads them somewhere, so a person has to say yes to it. A
/// colour leads nowhere, and neither does a link that is taken away.
#[tokio::test]
async fn an_agent_changes_where_a_sign_in_page_links_only_with_a_persons_yes() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let key = json!({ "agent": "helper-agent", "role": "admin", "expires_in_days": 5 });
    let keys = "/api/v1/organizations/northwind-dental/keys";
    let made = owner.post(keys, &key).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let key = made.json()["secret"].as_str().unwrap().to_owned();
    let http = reqwest::Client::new();
    let asks = |look: Value| {
        let request = http
            .request(Method::PATCH, format!("{}{LOOK}", server.base))
            .bearer_auth(&key)
            .json(&look);
        async move {
            let answer = request.send().await.unwrap();
            let status = answer.status().as_u16();
            (status, answer.json::<Value>().await.unwrap())
        }
    };

    let (status, said) = asks(json!({ "colour": "#1a7f64" })).await;
    assert_eq!(status, 200, "{said}");
    let (status, said) = asks(json!({ "terms_address": TERMS })).await;
    assert_eq!(status, 202, "{said}");
    assert_eq!(said["code"], "waits_for_approval");
    assert_eq!(said["approval"]["risks"], json!(["changes_sign_in_page"]));
    let mut guest = server.browser();
    let page = guest.get("/sign-in").await;
    assert!(!page.body.contains("example.com/terms"), "{}", page.body);

    let path = said["approval"]["page"].as_str().unwrap();
    let path = path.strip_prefix(support::ISSUER).unwrap();
    let page = owner.get(path).await;
    // The whole address, so that whoever says yes sees where it leads.
    let whole = "The link to the terms leads to &#34;https://example.com/terms?v=2#people&#34;.";
    assert!(page.body.contains(whole), "{}", page.body);
    shows_nothing_of_a_sheet(&page);
    let seen = field(&page.body, "seen");
    let yes = format!("form={}&seen={seen}&answer=yes", page.form_token());
    let done = owner.submit(path, yes).await;
    assert_eq!(done.status, 303, "{}", done.body);
    let page = guest.get("/sign-in").await;
    assert!(page.body.contains("example.com/terms"), "{}", page.body);

    // A line can say anything, so it waits too, and whoever says yes reads all of it.
    let (status, said) = asks(json!({ "line": "Ask the front desk." })).await;
    assert_eq!(status, 202, "{said}");
    assert_eq!(said["approval"]["risks"], json!(["changes_sign_in_page"]));
    let path = said["approval"]["page"].as_str().unwrap();
    let path = path.strip_prefix(support::ISSUER).unwrap();
    let page = owner.get(path).await;
    let whole = "The line of text says &#34;Ask the front desk.&#34;.";
    assert!(page.body.contains(whole), "{}", page.body);
    assert!(!page.body.contains("<blockquote"), "{}", page.body);
    assert!(!guest.get("/sign-in").await.body.contains("front desk"));

    let (status, said) = asks(json!({ "terms_address": null })).await;
    assert_eq!(status, 200, "{said}");
    let page = guest.get("/sign-in").await;
    assert!(!page.body.contains("example.com/terms"), "{}", page.body);
}

fn file(of: &str) -> Vec<u8> {
    STANDARD.decode(of).unwrap()
}

/// As anybody fetches it, without a cookie: the status, the headers that matter, and the bytes.
async fn fetch(server: &Server, address: &str) -> (u16, [String; 4], Vec<u8>) {
    let answer = reqwest::get(format!("{}{address}", server.base))
        .await
        .unwrap();
    let status = answer.status().as_u16();
    let headers = [
        "content-type",
        "content-security-policy",
        "cache-control",
        "cross-origin-resource-policy",
    ]
    .map(|name| {
        let value = answer.headers().get(name);
        value.map_or_else(String::new, |value| value.to_str().unwrap().to_owned())
    });
    (status, headers, answer.bytes().await.unwrap().to_vec())
}

#[tokio::test]
async fn a_picture_is_on_the_question_side_and_is_given_out_drawn_anew() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let wiki = app(&mut owner, "Wiki").await;
    let own = format!("{LOOK}/picture");
    let said = owner.put_file(&own, "image/png", file(NOTED)).await;
    assert_eq!(said.status, 200, "{}", said.body);
    let shown = said.json()["shown"]["picture"].clone();
    let address = shown["address"].as_str().unwrap().to_owned();
    assert_eq!(
        (&shown["width"], &shown["height"]),
        (&json!(240), &json!(72))
    );
    // In JSON too, and for a dark screen.
    let said = owner
        .put(&format!("{own}-dark"), &json!({ "picture": PALE }))
        .await;
    assert_eq!(said.status, 200, "{}", said.body);
    let dark = said.json()["shown"]["picture_dark"]["address"]
        .as_str()
        .unwrap()
        .to_owned();

    let mut browser = server.browser();
    let id = pending(&server, &mut browser, Some(wiki)).await;
    let page = browser.get(&format!("/sign-in?request={id}")).await;
    let (question, answer) = halves(&page);
    let light = format!(
        "<img class=\"look-picture\" src=\"{address}\" width=\"240\" height=\"72\" alt=\"\">"
    );
    assert!(question.contains(&light), "{question}");
    let source = format!("<source media=\"(prefers-color-scheme: dark)\" srcset=\"{dark}\"");
    assert!(question.contains(&source), "{question}");
    assert!(
        !answer.contains("<img") && !answer.contains("/look/"),
        "{answer}"
    );
    let policy = page.header("content-security-policy");
    assert!(policy.contains("img-src 'self';"), "{policy}");

    // Given to anybody who knows both, as a picture that no browser runs, without what the file said.
    let (status, headers, png) = fetch(&server, &address).await;
    assert_eq!(status, 200);
    assert_eq!(
        headers,
        [
            "image/png",
            "default-src 'none'; sandbox",
            "public, max-age=86400",
            "same-origin"
        ]
    );
    assert!(png.starts_with(b"\x89PNG"));
    assert!(!png.windows(16).any(|some| some == b"made-at-the-desk"));
    // Where there is nothing, nobody learns whether there is such an organization.
    let parts: Vec<_> = address.split('/').collect();
    let (organization, name) = (parts[3], parts[4]);
    let nobody = "01890a5d-ac96-774b-bcce-b302099a8057";
    let none = format!("{}.png", "0".repeat(64));
    let mut said = Vec::new();
    for address in [
        format!("/look/picture/{organization}/{none}"),
        format!("/look/picture/{nobody}/{name}"),
        format!("/look/picture/{nobody}/{none}"),
        format!("/look/picture/northwind-dental/{name}"),
        format!(
            "/look/picture/{organization}/{}",
            name.trim_end_matches(".png")
        ),
        // A name with a quote in it gets no further than a name that nothing has.
        format!("/look/picture/{organization}/{}%27.png", "0".repeat(63)),
    ] {
        let (status, headers, body) = fetch(&server, &address).await;
        assert_eq!(status, 404, "{address}");
        // Each says its own number, and nothing else differs.
        let body = String::from_utf8(body).unwrap();
        said.push((headers, body.len()));
    }
    said.dedup();
    assert_eq!(said.len(), 1, "{said:?}");

    // Once no look names it, it is gone.
    let gone = owner.delete(&own).await;
    assert_eq!(gone.status, 200, "{}", gone.body);
    assert_eq!(fetch(&server, &address).await.0, 404);
    let page = browser.get("/sign-in").await;
    assert!(
        page.body.contains("class=\"look-picture dark-only\""),
        "{}",
        page.body
    );
}

#[tokio::test]
async fn a_file_that_is_no_picture_that_is_taken_is_refused_and_nothing_is_kept() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let own = format!("{LOOK}/picture");
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".to_vec();
    let mut cut = file(NOTED);
    cut.truncate(60);
    let mut huge = file(NOTED);
    huge.resize(513 * 1024, 0);
    let mut wide = file(NOTED);
    // The width in the header, far over what is taken.
    wide[16..20].copy_from_slice(&40_000_u32.to_be_bytes());
    for (kind, sent, code) in [
        // Each under its own kind, and each told as what it is not.
        ("image/svg+xml", svg.clone(), "picture_refused"),
        (
            "image/gif",
            b"GIF89a\x01\0\x01\0".to_vec(),
            "picture_refused",
        ),
        (
            "IMAGE/HEIC; x=y",
            b"\0\0\0\x18ftypheic".to_vec(),
            "picture_refused",
        ),
        (
            "image/avif",
            b"\0\0\0\x18ftypavif".to_vec(),
            "picture_refused",
        ),
        ("imagery/gif", file(NOTED), "content_type_wrong"),
        ("text/html", file(NOTED), "content_type_wrong"),
        (
            "multipart/form-data; boundary=x",
            file(NOTED),
            "content_type_wrong",
        ),
        ("image/png", svg.clone(), "picture_refused"),
        (
            "image/jpeg",
            b"GIF89a\x01\0\x01\0".to_vec(),
            "picture_refused",
        ),
        ("image/png", cut, "picture_refused"),
        ("image/png", wide, "picture_refused"),
        // A file is held to the size of a picture before anything is made of it.
        ("image/png", huge, "body_too_long"),
        ("image/png", vec![0; 800 * 1024], "body_too_long"),
    ] {
        // The limits of a file are said to one that is over them.
        let over = sent.len() > 512 * 1024;
        let said = owner.put_file(&own, kind, sent).await;
        assert!((400..500).contains(&said.status), "{kind}: {}", said.body);
        assert_eq!(said.json()["code"], code, "{kind}: {}", said.body);
        let to_do = said.json()["fix"].as_str().unwrap().to_owned();
        assert_eq!(to_do.contains("1024"), over, "{kind}: {}", said.body);
        if code == "picture_refused" {
            assert!(!said.body.contains("JSON"), "{kind}: {}", said.body);
        }
    }
    let said = owner.put(&own, &json!({ "picture": "not base64!" })).await;
    assert_eq!(said.json()["field"], "picture", "{}", said.body);
    let is = owner.get(LOOK).await;
    assert_eq!(is.json()["set"]["picture"], Value::Null, "{}", is.body);

    // Another site cannot send one, and neither can somebody who is not signed in.
    let request = reqwest::Client::new()
        .put(format!("{}{own}", server.base))
        .header("content-type", "image/png")
        .body(file(NOTED));
    assert_eq!(request.send().await.unwrap().status().as_u16(), 401);

    // Each file is read and drawn anew, so there are only so many in an hour.
    let mut last = None;
    for _ in 0..31 {
        let said = owner.put_file(&own, "image/png", svg.clone()).await;
        last = Some(said);
    }
    let last = last.unwrap();
    assert_eq!(last.status, 429, "{}", last.body);
    assert!(last.header("retry-after").parse::<u32>().unwrap() > 0);
}

/// Black writing with nothing behind it cannot be seen on a dark screen, and nobody who sets it on a light
/// one would know.
#[tokio::test]
async fn whoever_sets_a_picture_is_told_where_it_cannot_be_seen() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let own = format!("{LOOK}/picture");
    let dark = format!("{own}-dark");
    let notes = |said: &Page| {
        assert_eq!(said.status, 200, "{}", said.body);
        let said = said.json();
        let notes = said["notes"].as_array().unwrap().clone();
        let codes = notes
            .iter()
            .map(|one| one["code"].as_str().unwrap().to_owned());
        codes.collect::<Vec<_>>()
    };
    let said = owner.put_file(&own, "image/png", file(BLACK)).await;
    assert_eq!(notes(&said), ["picture_unseen_on_dark"]);
    assert!(said.body.contains("as the picture for dark screens"));
    let said = owner.put_file(&dark, "image/png", file(BLACK)).await;
    assert_eq!(notes(&said), ["picture_unseen_on_dark"]);
    // With one for dark screens, the other is not shown there.
    let said = owner.put_file(&dark, "image/png", file(PALE)).await;
    assert!(notes(&said).is_empty(), "{}", said.body);
    let said = owner.put_file(&own, "image/png", file(BLACK)).await;
    assert!(notes(&said).is_empty(), "{}", said.body);
    let said = owner.put_file(&own, "image/png", file(PALE)).await;
    assert_eq!(notes(&said), ["picture_unseen_on_light"]);
    // A photo is made smaller, and seen everywhere.
    let photo = include_bytes!("../../look/cases/pictures/photo.jpg").to_vec();
    let said = owner.put_file(&own, "image/jpeg", photo).await;
    assert!(notes(&said).is_empty(), "{}", said.body);
    let shown = &said.json()["shown"]["picture"];
    assert_eq!(
        (&shown["width"], &shown["height"]),
        (&json!(108), &json!(144))
    );
    assert!(notes(&owner.get(LOOK).await).is_empty());
}

/// What is refused now can have been stored before. It is shown as it is, and the rest can be changed.
#[tokio::test]
async fn a_line_and_a_title_from_before_a_rule_go_on_being_shown() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    set(&mut owner, LOOK, json!({ "line": "Welcome back." })).await;
    let title = format!("No{}rthwind", "\u{301}".repeat(9));
    server
        .database
        .run(format!(
            "UPDATE looks SET line = 'Ask at 10.0.0.1/login'; UPDATE organizations SET title = '{title}'"
        ))
        .await;
    let page = server.browser().get("/sign-in").await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(page.body.contains("Ask at 10.0.0.1/login"), "{}", page.body);
    assert!(page.body.contains(&title), "{}", page.body);
    set(&mut owner, LOOK, json!({ "colour": "#990000" })).await;
    let is = owner.get(LOOK).await.json();
    assert_eq!(is["set"]["line"], "Ask at 10.0.0.1/login");
    for line in ["Ask at 10.0.0.1/login", &title] {
        let said = owner.patch(LOOK, &json!({ "line": line })).await;
        assert_eq!(said.status, 422, "{}", said.body);
        assert_eq!(said.json()["field"], "line", "{}", said.body);
    }
}

/// What is exported is taken as it is, also where a rule came after it. Only what is new is held to the rule.
#[tokio::test]
async fn an_export_with_a_line_from_before_a_rule_can_be_applied() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let here = "/api/v1/organizations/northwind-dental";
    set(&mut owner, LOOK, json!({ "line": "Welcome back." })).await;
    let plan = async |owner: &mut Browser, text: &str| {
        let plan = json!({ "file": "h.toml", "text": text });
        owner.post(&format!("{here}/plans"), &plan).await
    };
    let piled = format!("No{}rthwind", "\u{301}".repeat(9));
    for sql in [
        "UPDATE looks SET line = 'Since 1998\u{2013}2026'".to_owned(),
        "UPDATE looks SET line = 'Serving 1,000,000 people'".to_owned(),
        format!("UPDATE looks SET line = 'Hi'; UPDATE organizations SET title = '{piled}'"),
    ] {
        server.database.run(sql).await;
        let export = owner.get(&format!("{here}/export")).await;
        let text = export.json()["text"].as_str().unwrap().to_owned();
        let plan = plan(&mut owner, &text).await;
        assert_eq!(plan.status, 200, "{}", plan.body);
        assert_eq!(plan.json()["changes"], json!([]), "{}", plan.body);
    }

    // Each other title and name that a file holds.
    app(&mut owner, "Wiki").await;
    let file = "[groups.staff]\ntitle = \"Staff\"\nexternal_id = \"e-1\"\n\
                [apps.wiki.roles]\neditor = \"Editor\"\n\
                [apps.wiki.look]\nline = \"Hi\"\n\
                [outside_logins.\"Work\"]\nkind = \"google\"\nclient_id = \"x.example.com\"\nenabled = false\n";
    let made = plan(&mut owner, file).await;
    assert_eq!(made.status, 200, "{}", made.body);
    let id = made.json()["id"].as_str().unwrap().to_owned();
    let done = owner
        .post(&format!("{here}/plans/{id}/apply"), &json!({}))
        .await;
    assert_eq!(done.status, 200, "{}", done.body);
    let line = "Since 1998\u{2013}2026";
    server
        .database
        .run(format!(
            "UPDATE groups SET title = '{piled}', external_id = '{piled}';
             UPDATE apps SET title = '{piled}';
             UPDATE roles SET title = '{piled}' WHERE app_id IS NOT NULL;
             UPDATE outside_logins SET title = '{piled}';
             UPDATE memberships SET given_name = '{piled}', family_name = '{piled}';
             UPDATE looks SET line = '{line}'"
        ))
        .await;
    let export = owner.get(&format!("{here}/export")).await;
    let text = export.json()["text"].as_str().unwrap().to_owned();
    assert!(text.matches(&piled).count() >= 8, "{text}");
    let same = plan(&mut owner, &text).await;
    assert_eq!(same.status, 200, "{}", same.body);
    assert_eq!(same.json()["changes"], json!([]), "{}", same.body);

    // The colour goes through beside it, and so does another name of the same group and app.
    let look =
        |line: &str| format!("[organization.look]\ncolour = \"#990000\"\nline = \"{line}\"\n");
    let other = plan(&mut owner, &look(line)).await;
    assert_eq!(other.status, 200, "{}", other.body);
    let renamed = format!(
        "[groups.people]\nrenamed_from = \"staff\"\ntitle = \"{piled}\"\n\
         [apps.pages]\nrenamed_from = \"wiki\"\ntitle = \"{piled}\"\n"
    );
    let renamed = plan(&mut owner, &renamed).await;
    assert_eq!(renamed.status, 200, "{}", renamed.body);

    // One that is refused and is not what is there, at its place in the file.
    let another = plan(&mut owner, &look("Since 1998\u{2013}2027")).await;
    assert_eq!(another.status, 422, "{}", another.body);
    let fault = &another.json()["faults"][0];
    assert_eq!(fault["field"], "organization.look.line", "{}", another.body);
    assert_eq!(fault["line"], 3, "{}", another.body);
    assert!(
        another.body.contains("from 2026 to 2027"),
        "{}",
        another.body
    );
    // Without a server nobody can say which it is, so both are told.
    let path = std::env::temp_dir().join(format!("{}.toml", AppId::new()));
    std::fs::write(&path, look(line)).unwrap();
    let (went_well, said) = run(&server.database, &["check", path.to_str().unwrap()]);
    std::fs::remove_file(&path).unwrap();
    assert!(went_well, "{said}");
    assert!(said.contains("refused when it is new"), "{said}");
    assert!(said.contains("line 3, organization.look.line"), "{said}");
    // What is there in one place is new in another.
    for elsewhere in [
        format!("[groups.desk]\ntitle = \"{piled}\"\n"),
        format!("[apps.wiki.roles]\nreader = \"{piled}\"\n"),
        format!("[groups.staff]\ntitle = \"{piled}\u{301}\"\n"),
        format!("[organization.look]\nline = \"{piled}\"\n"),
    ] {
        let said = plan(&mut owner, &elsewhere).await;
        assert_eq!(said.status, 422, "{elsewhere}: {}", said.body);
        assert_eq!(said.json()["code"], "file_wrong", "{}", said.body);
    }

    // Beside what is wrong in any case, in the order of the file, and nothing of what is there already: also
    // not of a login of which the kind is missing.
    let wrong = format!(
        "[outside_logins.\"{piled}\"]\nclient_id = \"x.example.com\"\n\
         [groups.desk]\ntitle = \"{piled}\"\nsize = 3\n\
         [groups.people]\nrenamed_from = \"staff\"\ntitle = \"{piled}\"\n\
         [organization]\ntitle = \"New {piled}\"\n"
    );
    // The same where the secret that the file refers to was not sent.
    let secret = format!(
        "[groups.desk]\ntitle = \"{piled}\"\n\
         [apps.wiki]\ntitle = \"{piled}\"\nsecret = {{ variable = \"NOT_SET_HERE\" }}\n\
         [groups.more]\ntitle = \"{piled}\"\n"
    );
    for (text, lines) in [(&wrong, vec![1, 4, 5, 10]), (&secret, vec![2, 5, 7])] {
        let said = plan(&mut owner, text).await;
        assert_eq!(said.status, 422, "{}", said.body);
        let said = said.json();
        let told = said["faults"].as_array().unwrap();
        let told: Vec<_> = told.iter().map(|one| one["line"].clone()).collect();
        assert_eq!(told, lines, "{said}");
        let detail = said["detail"].as_str().unwrap();
        assert!(detail.starts_with(&lines.len().to_string()), "{said}");
    }
    // So is what only the server judges, of SAML and of a login, whichever of them stands first. Of a
    // certificate that is none, nothing is said twice.
    let saml = "[apps.s.saml]\nid = \"https://s.example.com\"\naddresses = [{ address = \"javascript:alert(1)\" }]\n";
    let login = "[outside_logins.\"Z\"]\nkind = \"open_id\"\nissuer = \"http://a.example.com\"\nclient_id = \"c\"\n";
    let theirs = "[outside_logins.\"Y\"]\nkind = \"saml\"\nissuer = \"https://y.example.com\"\n\
                  [outside_logins.\"Y\".saml]\ncertificates = [\"-----BEGIN CERTIFICATE-----\\nbm9uZQ==\\n-----END CERTIFICATE-----\"]\n";
    let ours = theirs.replace("outside_logins.\"Y\"", "apps.y").replace(
        "kind = \"saml\"\nissuer = \"https://y.example.com\"",
        "title = \"Y\"\nenabled = true",
    );
    let ours = ours.replace(
        "certificates",
        "id = \"https://y.example.com\"\ncertificates",
    );
    let new = format!("[groups.desk]\ntitle = \"{piled}\"\n");
    let secret = "[apps.wiki]\nsecret = { variable = \"NOT_SET_HERE\" }\n";
    for (text, lines) in [
        (format!("{new}{login}"), vec![2, 5]),
        (format!("{new}{saml}"), vec![2, 5]),
        (format!("{saml}{login}"), vec![3, 6]),
        (format!("{saml}{new}{login}"), vec![3, 5, 8]),
        (format!("{saml}{secret}{login}"), vec![3, 5, 8]),
        (format!("{theirs}{new}{saml}"), vec![5, 7, 10]),
        (format!("{ours}{new}{login}"), vec![6, 8, 11]),
    ] {
        let said = plan(&mut owner, &text).await.json();
        let told = said["faults"].as_array().unwrap().iter();
        let told: Vec<_> = told.map(|one| one["line"].as_u64().unwrap()).collect();
        assert_eq!(told, lines, "{said}");
    }
    // The command sends nothing that is wrong, so it says which places it cannot judge.
    let path = std::env::temp_dir().join(format!("{}.toml", AppId::new()));
    let person = format!("[people.\"p@example.com\"]\ngiven_name = \"{piled}\"\n");
    std::fs::write(&path, format!("{person}{wrong}")).unwrap();
    let (went_well, said) = run(&server.database, &["check", path.to_str().unwrap()]);
    std::fs::remove_file(&path).unwrap();
    assert!(!went_well && said.contains("2 things are wrong"), "{said}");
    let places = said.split_once("refused when it is new:").unwrap().1;
    let places = places
        .lines()
        .filter_map(|one| one.trim().strip_prefix("line "));
    let places: Vec<_> = places.filter_map(|one| one.split(',').next()).collect();
    assert_eq!(places, ["2", "3", "6", "10", "12"], "{said}");
}

/// A picture on the page where people sign in can say anything, so a person sees it and says yes.
#[tokio::test]
async fn an_agent_sets_a_picture_only_with_a_persons_yes_who_sees_it() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let own = format!("{LOOK}/picture");
    let first = owner.put_file(&own, "image/png", file(PALE)).await;
    assert_eq!(first.status, 200, "{}", first.body);
    let key = json!({ "agent": "helper-agent", "role": "admin", "expires_in_days": 5 });
    let keys = "/api/v1/organizations/northwind-dental/keys";
    let made = owner.post(keys, &key).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let key = made.json()["secret"].as_str().unwrap().to_owned();
    let answer = reqwest::Client::new()
        .put(format!("{}{own}", server.base))
        .bearer_auth(&key)
        .header("content-type", "image/png")
        .body(file(NOTED))
        .send()
        .await
        .unwrap();
    assert_eq!(answer.status().as_u16(), 202);
    let said = answer.json::<Value>().await.unwrap();
    // Neither the answer to the agent nor what it reads afterwards carries the file, as it was sent or
    // as it is kept.
    let carries = |text: &str| text.contains("iVBORw0KGgo") || text.contains("made-at-the-desk");
    assert!(!carries(&said.to_string()), "{said}");
    let waits = said["approval"]["id"].as_str().unwrap();
    let of = "/api/v1/organizations/northwind-dental";
    for path in [format!("{of}/approvals/{waits}"), format!("{of}/approvals")] {
        let read = reqwest::Client::new()
            .get(format!("{}{path}", server.base))
            .bearer_auth(&key);
        let read = read.send().await.unwrap().text().await.unwrap();
        assert!(read.contains(waits) && !carries(&read), "{path}: {read}");
    }
    assert_eq!(said["approval"]["risks"], json!(["changes_sign_in_page"]));
    let guest = server.browser().get("/sign-in").await;
    assert!(guest.body.contains("width=\"100\""), "{}", guest.body);

    let path = said["approval"]["page"].as_str().unwrap();
    let path = path.strip_prefix(support::ISSUER).unwrap().to_owned();
    let page = owner.get(&path).await;
    assert!(
        page.body.contains("The picture that would be shown"),
        "{}",
        page.body
    );
    // The page holds the picture in itself, so that nobody is asked about one that did not come.
    assert!(
        page.body
            .contains("src=\"data:image/png;base64,iVBORw0KGgo"),
        "{}",
        page.body
    );
    assert!(page.body.contains("src=\"/look/picture/"), "{}", page.body);
    let policy = page.header("content-security-policy");
    assert!(policy.contains("img-src 'self' data:;"), "{policy}");
    // Who is not signed in sees neither the change nor its picture.
    let strangers = server.browser().get(&path).await;
    assert!(!strangers.body.contains("base64"), "{}", strangers.body);

    // A picture that cannot be drawn is not there to see, and there is no yes to it.
    let kept = "SELECT request FROM approvals";
    server
        .database
        .run(format!(
            "CREATE TABLE kept AS {kept}; UPDATE approvals SET request = '\\x00'"
        ))
        .await;
    let blind = owner.get(&path).await;
    assert!(
        blind.body.contains("you cannot say yes to it yet"),
        "{}",
        blind.body
    );
    assert!(!blind.body.contains("value=\"yes\""), "{}", blind.body);
    assert!(!blind.body.contains("base64"), "{}", blind.body);
    assert!(blind.body.contains("value=\"no\""), "{}", blind.body);
    server
        .database
        .run("UPDATE approvals SET request = kept.request FROM kept; DROP TABLE kept")
        .await;
    let page = owner.get(&path).await;

    let yes = format!(
        "form={}&seen={}&answer=yes",
        page.form_token(),
        field(&page.body, "seen")
    );
    let done = owner.submit(&path, yes).await;
    assert_eq!(done.status, 303, "{}", done.body);
    let guest = server.browser().get("/sign-in").await;
    assert!(guest.body.contains("width=\"240\""), "{}", guest.body);
    let log = owner
        .get("/api/v1/organizations/northwind-dental/audit-log")
        .await;
    assert!(log.body.contains("look_changed"), "{}", log.body);
    assert!(!carries(&log.body), "{}", log.body);
    // Once it is answered, what waited is not given out any more.
    let gone = owner.get(&path).await;
    assert!(!gone.body.contains("base64"), "{}", gone.body);
}

/// What an agent asks for an app waits as what it asks for the organization does.
#[tokio::test]
async fn an_agent_changes_where_the_pages_of_an_app_link_only_with_a_persons_yes() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    app(&mut owner, "Wiki").await;
    let of = "/api/v1/organizations/northwind-dental/apps/wiki/look";
    let key = json!({ "agent": "helper-agent", "role": "admin", "expires_in_days": 5 });
    let made = owner
        .post("/api/v1/organizations/northwind-dental/keys", &key)
        .await;
    assert_eq!(made.status, 201, "{}", made.body);
    let key = made.json()["secret"].as_str().unwrap().to_owned();
    let http = reqwest::Client::new();
    let asks = async |look: Value| {
        let request = http.request(Method::PATCH, format!("{}{of}", server.base));
        let answer = request.bearer_auth(&key).json(&look).send().await.unwrap();
        (
            answer.status().as_u16(),
            answer.json::<Value>().await.unwrap(),
        )
    };
    for part in ["help_address", "terms_address", "privacy_address"] {
        let (status, said) = asks(json!({ "colour": "#1a7f64", part: TERMS })).await;
        assert_eq!(status, 202, "{part}: {said}");
        assert_eq!(said["approval"]["risks"], json!(["changes_sign_in_page"]));
    }
    // Nothing of what waits is there, the colour that came with it neither.
    let is = owner.get(of).await.json();
    for part in ["colour", "help_address", "terms_address", "privacy_address"] {
        assert_eq!(is["set"][part], Value::Null, "{part}");
    }
}

#[tokio::test]
async fn an_apps_own_stands_over_its_organizations_part_by_part() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let wiki = app(&mut owner, "Wiki").await;
    let organization = json!({ "colour": "#1a7f64", "help_address": HELP, "terms_address": TERMS });
    set(&mut owner, LOOK, organization).await;
    let of = "/api/v1/organizations/northwind-dental/apps/wiki/look";
    let own = "https://wiki.example.com/help";
    set(
        &mut owner,
        of,
        json!({ "colour": "#990000", "help_address": own }),
    )
    .await;
    let shown = owner.get(of).await.json()["shown"].clone();
    assert_eq!(shown["colour"], "#990000");
    assert_eq!(shown["help_address"], own);
    assert_eq!(shown["terms_address"], TERMS);
    let mut browser = server.browser();
    let id = pending(&server, &mut browser, Some(wiki)).await;
    let page = browser.get(&format!("/sign-in?request={id}")).await;
    for part in ["/look/990000.css", own, "example.com/terms"] {
        assert!(page.body.contains(part), "{part}: {}", page.body);
    }
    for part in ["/look/1a7f64.css", HELP] {
        assert!(!page.body.contains(part), "{part}: {}", page.body);
    }
}

#[tokio::test]
async fn a_change_that_rests_on_an_old_look_is_refused() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let key = json!({ "agent": "helper-agent", "role": "admin", "expires_in_days": 5 });
    let made = owner
        .post("/api/v1/organizations/northwind-dental/keys", &key)
        .await;
    let key = made.json()["secret"].as_str().unwrap().to_owned();
    let was = owner.get(LOOK).await.json()["version"].as_i64().unwrap();
    set(&mut owner, LOOK, json!({ "colour": "#1a7f64" })).await;
    let http = reqwest::Client::new();
    for (version, status) in [(was, 412), (was + 1, 200)] {
        let request = http.request(Method::PATCH, format!("{}{LOOK}", server.base));
        let request = request
            .bearer_auth(&key)
            .header("if-match", format!("\"{version}\""));
        let answer = request
            .json(&json!({ "colour": "#990000" }))
            .send()
            .await
            .unwrap();
        assert_eq!(answer.status().as_u16(), status, "{version}");
    }
}

fn shows_nothing_of_a_sheet(page: &Page) {
    assert!(!page.body.contains("/look/"), "{}", page.body);
    assert!(
        !page.body.contains("class=\"small links\""),
        "{}",
        page.body
    );
}
