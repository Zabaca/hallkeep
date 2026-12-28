//! What a passkey must be refused for (R24), and what nobody can tell from a refusal (R13), against
//! the running program.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use hallkeep_core::{PersonId, Sessions, SignedInBy};
use hallkeep_keys::{RandomToken, TokenKind};
use serde_json::{Value, json};
use support::{Browser, Page, Passkey, SESSION, Server, text};
use time::OffsetDateTime;

/// Signs in with a passkey that something is wrong with.
async fn refused(server: &Server, passkey: &mut Passkey) -> Page {
    let mut browser = server.browser();
    let answer = browser.sign_in("/sign-in", passkey).await;
    assert_eq!(answer.status, 403, "{}", answer.body);
    assert_eq!(answer.code(), "passkey_refused");
    assert!(!browser.cookies.contains_key(SESSION));
    answer
}

/// Each refusal is in the audit log under the number that the person was given.
async fn noted(server: &Server, answer: &Page) -> String {
    let reference = answer.json()["reference"].as_str().unwrap().to_owned();
    let entry = format!(
        "SELECT kind || ' ' || (details ->> 'why') || ' ' || (person_id IS NOT NULL)
        FROM audit_log WHERE reference = '{reference}'"
    );
    server.database.value(entry).await
}

#[tokio::test]
async fn a_passkey_that_lies_is_refused() {
    let server = Server::start().await;
    let (_, good) = server.set_up().await;
    type Lie = fn(&mut Passkey);
    let lies: [(&str, Lie); 6] = [
        ("another origin", |key| {
            key.origin = "https://login.example.com.evil.example".to_owned();
        }),
        ("another port", |key| {
            key.origin = "https://login.example.com:8443".to_owned();
        }),
        ("another domain", |key| {
            key.domain = "example.com".to_owned();
        }),
        ("no finger or PIN", |key| key.flags = 1),
        ("nobody there", |key| key.flags = 4),
        ("a bad signature", |key| key.spoil_signature = true),
    ];
    for (name, lie) in lies {
        let mut passkey = good.clone();
        lie(&mut passkey);
        let answer = refused(&server, &mut passkey).await;
        let entry = noted(&server, &answer).await;
        assert_eq!(entry, "sign_in_refused passkey_failed true", "{name}");
    }
    let mut passkey = good;
    let answer = server.browser().sign_in("/sign-in", &mut passkey).await;
    assert_eq!(answer.onward(), "/");

    // A copy of it is one use behind.
    let mut copy = passkey.clone();
    let answer = server.browser().sign_in("/sign-in", &mut passkey).await;
    assert_eq!(answer.onward(), "/");
    let answer = refused(&server, &mut copy).await;
    let entry = noted(&server, &answer).await;
    assert_eq!(entry, "sign_in_refused passkey_failed true");
}

#[tokio::test]
async fn a_new_passkey_that_lies_is_not_kept() {
    let server = Server::start().await;
    type Lie = fn(&mut Passkey);
    let lies: [Lie; 4] = [
        |key| key.origin = "https://evil.example".to_owned(),
        |key| key.domain = "evil.example".to_owned(),
        |key| key.flags = 1,
        |key| key.flags = 4,
    ];
    for lie in lies {
        let mut passkey = Passkey::new();
        lie(&mut passkey);
        let mut browser = server.browser();
        let link = server.setup_link();
        let answer = browser.make(&link, support::owner(), &mut passkey).await;
        assert_eq!(
            (answer.status, answer.code().as_str()),
            (422, "passkey_not_made")
        );
    }
    assert_eq!(
        server.database.value("SELECT count(*) FROM people").await,
        "0"
    );
}

/// Refusal R55. All of it is right and signed, so what refuses it is its length: what is made of it when it is
/// read can take many times that.
#[tokio::test]
async fn a_passkey_that_says_too_much_is_refused() {
    let server = Server::start().await;
    let mut new = Passkey::new();
    for (says, browser_says, status) in [(8193, 0, 422), (0, 4097, 422), (7000, 4096, 200)] {
        (new.says, new.browser_says) = (says, browser_says);
        let mut browser = server.browser();
        let link = server.setup_link();
        let answer = browser.make(&link, support::owner(), &mut new).await;
        assert_eq!(
            answer.status, status,
            "{says} {browser_says} {}",
            answer.body
        );
    }
    for (says, browser_says) in [(1025, 0), (0, 4097)] {
        (new.says, new.browser_says) = (says, browser_says);
        let answer = refused(&server, &mut new).await;
        let entry = noted(&server, &answer).await;
        assert_eq!(entry, "sign_in_refused passkey_failed true");
    }
    (new.says, new.browser_says) = (1024, 4096);
    let answer = server.browser().sign_in("/sign-in", &mut new).await;
    assert_eq!(answer.onward(), "/");
}

/// Refusal R55, the other way round: as much as an honest one can say. The key is one by RSA, as Windows Hello
/// makes them, and a new one comes with two certificates of its maker, for which nobody asked. A real one had
/// 4,416 bytes.
#[tokio::test]
async fn the_largest_passkey_that_is_honest_signs_in() {
    // What a browser says at most, in a frame of another site, with the words that Chrome adds.
    let longest = format!("https://{}:65535", "a".repeat(253));
    let browser_says = serde_json::json!({
        "type": "webauthn.create",
        "challenge": "a".repeat(43),
        "origin": longest,
        "crossOrigin": true,
        "topOrigin": longest,
        "other_keys_can_be_added_here": "do not compare clientDataJSON against a template. See https://goo.gl/yabPex",
    });
    let browser_says = browser_says.to_string().len();
    assert!(browser_says < 1024, "{browser_says}");
    let server = Server::start().await;
    let mut new = Passkey::by_rsa();
    new.browser_says = browser_says;
    let link = server.setup_link();
    for (with_statement, status) in [(8193, 422), (8192, 200)] {
        new.with_statement = with_statement;
        let mut browser = server.browser();
        let answer = browser.make(&link, support::owner(), &mut new).await;
        assert_eq!(answer.status, status, "{with_statement} {}", answer.body);
    }
    // The hash of the domain, flags and a count are 37 bytes, and the rest is for extensions.
    new.says = 1024;
    let answer = server.browser().sign_in("/sign-in", &mut new).await;
    assert_eq!(answer.onward(), "/");
}

/// Refusal R55. A form with very many names takes many times its length when it is read.
#[tokio::test]
async fn a_form_has_an_end() {
    let server = Server::start().await;
    server.set_up().await;
    let mut browser = server.browser();
    let form = browser.get("/sign-in/password").await.form_token();
    for (length, status) in [(16 * 1024, 422), (16 * 1024 + 1, 413)] {
        let mut sent = format!("form={form}&more=");
        sent.push_str(&"a".repeat(length - sent.len()));
        let page = browser.submit("/sign-in/password", sent).await;
        assert_eq!(page.status, status, "{length}");
    }
}

/// A second person, with a passkey of their own.
async fn second_person(server: &Server, passkey: &mut Passkey) {
    let own = &passkey.handle;
    let person = uuid(own);
    let other = "019b4e6a-0000-7000-8000-000000000002";
    let mut new = Passkey::new();
    new.handle = other
        .replace('-', "")
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    let owner = format!("SELECT count(*) FROM people WHERE id = '{person}'");
    assert_eq!(server.database.value(owner).await, "1");
    server
        .database
        .run(format!(
            "INSERT INTO people (id, name) VALUES ('{other}', 'Sam Ito')"
        ))
        .await;
    *passkey = new;
}

fn uuid(bytes: &[u8]) -> String {
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let part = |from: usize, to: usize| &hex[from..to];
    [
        part(0, 8),
        part(8, 12),
        part(12, 16),
        part(16, 20),
        part(20, 32),
    ]
    .join("-")
}

#[tokio::test]
async fn a_passkey_signs_in_nobody_but_its_own_person() {
    let server = Server::start().await;
    let (_, owners) = server.set_up().await;
    let mut second = owners.clone();
    second_person(&server, &mut second).await;

    // The owner's passkey, saying that it is the second person's.
    let mut moved = owners.clone();
    moved.handle = second.handle.clone();
    let answer = refused(&server, &mut moved).await;
    let unknown = "sign_in_refused passkey_unknown false";
    assert_eq!(noted(&server, &answer).await, unknown);

    // One nobody has, saying that it is the owner's, also under the id of the owner's own.
    let mut made_up = Passkey::new();
    made_up.handle = owners.handle.clone();
    let answer = refused(&server, &mut made_up).await;
    assert_eq!(noted(&server, &answer).await, unknown);
    made_up.id = owners.id.clone();
    let answer = refused(&server, &mut made_up).await;
    let failed = "sign_in_refused passkey_failed true";
    assert_eq!(noted(&server, &answer).await, failed);

    // One that does not say whose it is.
    for handle in [vec![], vec![0; 16], vec![7; 5]] {
        let mut nameless = owners.clone();
        nameless.handle = handle;
        let answer = refused(&server, &mut nameless).await;
        assert_eq!(noted(&server, &answer).await, unknown);
    }
}

/// Refusal R13. What differs between the two answers is only the number, and both are checked as far
/// as the signature, for a passkey that stays on
/// one device, for one that is copied to others as those of phones are, and for one that says it is
/// the other kind.
#[tokio::test]
async fn nobody_can_tell_whether_a_passkey_is_known() {
    const STAYS: u8 = 1 | 4;
    const COPIED: u8 = 1 | 4 | 8;
    let server = Server::start().await;
    let (mut browser, stays) = server.set_up().await;
    let mut copied = Passkey::new();
    copied.flags = COPIED;
    let name = json!({ "name": "Phone" });
    let made = browser.make("/passkeys/new", name, &mut copied).await;
    assert_eq!(made.onward(), "/ways-in?said=passkey-added");
    let signed_in = server.browser().sign_in("/sign-in", &mut copied).await;
    assert_eq!(signed_in.onward(), "/");
    for (known, flags) in [
        (&stays, STAYS),
        (&copied, COPIED),
        (&stays, COPIED),
        (&copied, STAYS),
    ] {
        let mut known = known.clone();
        known.spoil_signature = true;
        known.flags = flags;
        let mut unknown = Passkey::new();
        unknown.handle = vec![9; 16];
        unknown.flags = flags;
        look_the_same(&server, known, unknown).await;
    }
}

/// Not by the clock, which has let differences pass: the log says how far each check went. The
/// signature is the last of it, and takes nearly all of the time.
async fn look_the_same(server: &Server, known: Passkey, unknown: Passkey) {
    let mut answers = Vec::new();
    for mut passkey in [known, unknown] {
        server.logged().await;
        let page = refused(server, &mut passkey).await;
        let log = server.logged().await;
        assert!(
            log.contains("a passkey was refused: AuthenticationFailure\n"),
            "{log}"
        );
        let mut body = page.json();
        assert_eq!(body["reference"].take().as_str().unwrap().len(), 9);
        let names: Vec<_> = page.headers.keys().map(ToString::to_string).collect();
        answers.push((page.status, names, body));
    }
    assert_eq!(answers[0], answers[1]);
}

/// The library names some faults with what was sent beside them.
#[tokio::test]
async fn what_a_stranger_sends_is_not_logged() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let said = text(br#""hunter2""#);
    let mut stranger = server.browser();
    let (form, asked) = stranger.start("/sign-in", json!({})).await;
    let mut used = passkey.sign(&asked["options"]);
    used["response"]["clientDataJSON"] = json!(said);
    let answer = stranger.finish("/sign-in", &form, &asked, used).await;
    assert_eq!(answer.code(), "passkey_refused");

    let name = json!({ "name": "Phone" });
    let (form, asked) = browser.start("/passkeys/new", name).await;
    let mut made = Passkey::new().make(&asked["options"]);
    made["response"]["clientDataJSON"] = json!(said);
    let answer = browser.finish("/passkeys/new", &form, &asked, made).await;
    assert_eq!(answer.code(), "passkey_not_made");

    let log = server.logged().await;
    assert_eq!(
        log.matches("refused: ParseJSONFailure\n").count(),
        2,
        "{log}"
    );
    assert!(!log.contains("hunter2"), "{log}");
}

#[tokio::test]
async fn an_answer_counts_once_in_time_and_in_the_browser_that_was_asked() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let mut browser = server.browser();
    let (form, asked) = browser.start("/sign-in", json!({})).await;
    let used = passkey.sign(&asked["options"]);

    // Another browser that has seen everything but the cookie.
    let mut thief = server.browser();
    let own_form = thief.get("/sign-in").await.form_token();
    let stolen = thief
        .finish("/sign-in", &own_form, &asked, used.clone())
        .await;
    assert_eq!(
        (stolen.status, stolen.code().as_str()),
        (409, "passkey_step_over")
    );
    let stolen = thief.finish("/sign-in", &form, &asked, used.clone()).await;
    assert_eq!(stolen.code(), "page_out_of_date");

    let mut tries = tokio::task::JoinSet::new();
    for _ in 0..50 {
        let (mut browser, form) = (browser.clone(), form.clone());
        let (asked, used) = (asked.clone(), used.clone());
        tries.spawn(async move { browser.finish("/sign-in", &form, &asked, used).await.status });
    }
    let mut answers = tries.join_all().await;
    answers.sort_unstable();
    assert_eq!((answers[0], answers[1], answers[49]), (200, 409, 409));

    let (form, asked) = browser.start("/sign-in", json!({})).await;
    let used = passkey.sign(&asked["options"]);
    server
        .database
        .run("UPDATE passkey_steps SET expires_at = now() - interval '1 minute'")
        .await;
    let late = browser.finish("/sign-in", &form, &asked, used).await;
    assert_eq!(late.code(), "passkey_step_over");

    // An answer to an earlier question, sent as the answer to this one.
    let (_, before) = browser.start("/sign-in", json!({})).await;
    let old = passkey.sign(&before["options"]);
    let (form, asked) = browser.start("/sign-in", json!({})).await;
    let replayed = browser.finish("/sign-in", &form, &asked, old).await;
    assert_eq!(replayed.code(), "passkey_refused");
}

#[tokio::test]
async fn a_disabled_person_is_told_only_after_their_passkey_was_right() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    server
        .database
        .run("UPDATE people SET disabled_at = now()")
        .await;
    let mut browser = server.browser();
    let answer = browser.sign_in("/sign-in", &mut passkey).await;
    assert_eq!(
        (answer.status, answer.code().as_str()),
        (403, "person_disabled")
    );
    assert!(!browser.cookies.contains_key(SESSION));
    let entry = noted(&server, &answer).await;
    assert_eq!(entry, "sign_in_refused person_disabled true");
    passkey.spoil_signature = true;
    refused(&server, &mut passkey).await;
}

#[tokio::test]
async fn a_browser_is_asked_for_a_passkey_that_needs_no_address() {
    let server = Server::start().await;
    let link = server.setup_link();
    let mut browser = server.browser();
    let (_, asked) = browser.start(&link, support::owner()).await;
    let selection = &asked["options"]["authenticatorSelection"];
    assert_eq!(selection["residentKey"], "required");
    assert_eq!(selection["requireResidentKey"], true);
    assert_eq!(selection["userVerification"], "required");
    assert_eq!(asked["options"]["rp"]["id"], "login.example.com");

    let mut passkey = Passkey::new();
    browser.make(&link, support::owner(), &mut passkey).await;
    let (_, asked) = server.browser().start("/sign-in", json!({})).await;
    assert_eq!(asked["options"]["userVerification"], "required");
    assert_eq!(asked["options"]["allowCredentials"], json!([]));
    // What is needed to check the answer stays here.
    let names: Vec<_> = asked.as_object().unwrap().keys().collect();
    assert_eq!(names, ["options", "step"]);
}

/// The browser's session with its sign-in moved into the past.
async fn age(server: &Server, minutes: u32) {
    let sql = format!("UPDATE session_proofs SET proven_at = now() - interval '{minutes} minutes'");
    server.database.run(sql).await;
}

#[tokio::test]
async fn another_passkey_is_added_by_someone_who_just_signed_in() {
    let server = Server::start().await;
    let (mut browser, mut first) = server.set_up().await;
    let mut second = Passkey::new();
    let fields = json!({ "name": "Phone" });
    let (_, asked) = browser.start("/passkeys/new", fields.clone()).await;
    let excluded = &asked["options"]["excludeCredentials"][0]["id"];
    assert_eq!(excluded, &Value::from(text(&first.id)));
    let done = browser
        .make("/passkeys/new", fields.clone(), &mut second)
        .await;
    assert_eq!(done.onward(), "/ways-in?said=passkey-added");
    let form = browser.get("/passkeys/new").await.form_token();
    let nameless = json!({ "form": form, "data": { "name": " " } });
    let nameless = browser.post("/passkeys/new/start", &nameless).await;
    assert_eq!(nameless.code(), "fields_wrong");
    let answer = server.browser().sign_in("/sign-in", &mut second).await;
    assert_eq!(answer.onward(), "/");

    // After a quarter of an hour they are asked again first, and come back to the same page.
    let (form, asked) = browser.start("/passkeys/new", fields.clone()).await;
    let made = Passkey::new().make(&asked["options"]);
    age(&server, 16).await;
    let late = browser.finish("/passkeys/new", &form, &asked, made).await;
    assert_eq!(late.code(), "sign_in_again");
    let sent = json!({ "form": form, "data": fields });
    let late = browser.post("/passkeys/new/start", &sent).await;
    assert_eq!(late.code(), "sign_in_again");
    let to = browser.get("/passkeys/new").await.onward();
    assert_eq!(to, "/sign-in?then=passkey");
    let back = browser.sign_in(&to, &mut first).await.onward();
    assert_eq!(back, "/passkeys/new");
    // What they typed comes back with them, once, and was in no address.
    assert!(browser.get(&back).await.body.contains(r#"value="Phone""#));
    assert!(!browser.get(&back).await.body.contains(r#"value="Phone""#));
    age(&server, 14).await;
    assert_eq!(browser.get("/passkeys/new").await.status, 200);

    // Nobody who is not signed in adds one, and the word of an outside login is not enough.
    let mut stranger = server.browser();
    let form = stranger.get("/sign-in").await.form_token();
    let sent = json!({ "form": form, "data": { "name": "Phone" } });
    let answer = stranger.post("/passkeys/new/start", &sent).await;
    assert_eq!(answer.code(), "sign_in_again");
    let organization = server.database.value("SELECT id FROM organizations").await;
    let login = server
        .database
        .outside_login(organization.parse().unwrap())
        .await;
    let by = SignedInBy::OutsideLogin(login);
    adopt(&server, &mut browser, &first.handle, by).await;
    assert_eq!(browser.get("/apps").await.status, 200);
    let to = browser.get("/passkeys/new").await.onward();
    assert_eq!(to, "/sign-in?then=passkey");
}

/// Puts a session of this person's into the browser, as another way to sign in would.
async fn adopt(server: &Server, browser: &mut Browser, handle: &[u8], by: SignedInBy) {
    let token = RandomToken::new(TokenKind::Session).unwrap();
    let person = PersonId::from_uuid(uuid(handle).parse().unwrap());
    let (hash, now) = (*token.hash().as_bytes(), OffsetDateTime::now_utc());
    let started = server.store.start_session(person, by, hash, now).await;
    assert!(started.unwrap().is_ok());
    let token = token.expose().to_owned();
    assert!(browser.cookies.insert(SESSION.to_owned(), token).is_some());
}

/// Someone begins to add a passkey, and before they finish another person signs in there.
#[tokio::test]
async fn a_passkey_is_added_only_to_the_person_who_asked() {
    let server = Server::start().await;
    let (mut browser, owners) = server.set_up().await;
    let mut second = owners.clone();
    second_person(&server, &mut second).await;
    let (form, asked) = browser
        .start("/passkeys/new", json!({ "name": "Phone" }))
        .await;
    let made = Passkey::new().make(&asked["options"]);
    adopt(&server, &mut browser, &second.handle, SignedInBy::Passkey).await;
    let answer = browser.finish("/passkeys/new", &form, &asked, made).await;
    assert_eq!(answer.code(), "passkey_step_over");
    assert_eq!(
        server.database.value("SELECT count(*) FROM passkeys").await,
        "1"
    );
}

/// Refusal R25: a browser in which someone signed in is not counted with strangers at the same address,
/// so none of those can use up its tries.
#[tokio::test]
async fn a_browser_that_knows_someone_is_counted_apart() {
    let server = Server::start().await;
    let (mut known, _) = server.set_up().await;
    let counts = async |what: &str| {
        let counts = format!("SELECT count(*) FROM tries WHERE kind = '{what}'");
        server.database.value(counts).await
    };
    server.database.run("DELETE FROM tries").await;
    for (browser, page, apart) in [
        (&mut server.browser(), "/sign-in", "1"),
        (&mut server.browser(), "/sign-in", "1"),
        (&mut known, "/passkeys/new", "2"),
    ] {
        let begun = browser.get("/console/_sign-in?to=/console/acme").await;
        assert_eq!(begun.status, 303);
        assert_eq!(counts("sign_in_begun").await, apart);
        let form = browser.get(page).await.form_token();
        let sent = json!({ "form": form, "data": {} });
        let asked = browser.post("/sign-in/start", &sent).await;
        assert_eq!(asked.status, 200, "{}", asked.body);
        assert_eq!(counts("passkey_asked").await, apart);
    }
}

/// The state of one button is no good for another.
#[tokio::test]
async fn a_step_is_good_only_for_its_own_button() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let recover = support::link_in(&support::run(&server.database, &["recover-owner"]).1).unwrap();
    let fields = json!({ "name": "Phone" });
    let begin = async |browser: &mut Browser, path: &str| {
        let fields = match path {
            "/passkeys/new" => fields.clone(),
            "/sign-in" => json!({}),
            _ => json!({ "old": "keep" }),
        };
        let form = browser.get("/passkeys/new").await.form_token();
        let sent = json!({ "form": form, "data": fields });
        let asked = browser.post(&format!("{path}/start"), &sent).await;
        assert_eq!(asked.status, 200, "{}", asked.body);
        (form, asked.json())
    };
    let paths = ["/sign-in", "/passkeys/new", recover.as_str()];
    for from in paths {
        for to in paths.into_iter().filter(|to| *to != from) {
            let (form, asked) = begin(&mut browser, from).await;
            let credential = if to == "/sign-in" {
                passkey.sign(&asked["options"])
            } else {
                let mut options = asked["options"].clone();
                options["user"]["id"] = text(&passkey.handle).into();
                Passkey::new().make(&options)
            };
            let answer = browser.finish(to, &form, &asked, credential).await;
            assert_eq!(answer.code(), "passkey_step_over", "{from} {to}");
        }
    }
}
