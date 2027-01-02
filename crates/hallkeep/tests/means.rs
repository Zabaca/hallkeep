//! Passwords, codes by mail, second steps and recovery against the running program: what each lets in,
//! and what it turns away (refusals R8, R10, R13, R18, R21, R22 and R25).

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;
#[path = "../src/mail/test_server.rs"]
mod test_server;

use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::{AppId, Mention, PersonId, Sessions, SignedInBy};
use hallkeep_keys::{RandomToken, TokenKind, Totp};
use hallkeep_store::testing::until;
use hallkeep_store::testing::without_tokens;
use serde_json::json;
use support::{Browser, ISSUER, Page, Passkey, SESSION, Server, altered, link_in, pending, run};
use test_server::{Answers, HANGS_UP, Security, TestServer};
use time::OffsetDateTime;
use tokio::sync::{Mutex, RwLock};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep};

const ROBIN: &str = "robin@example.com";
const KIM: &str = "kim@example.com";
/// What the page to sign in says where a code by mail is taken.
const BY_CODE: &str = "Get a code by email";
const PASSWORD: &str = "seven green boats";
const BY_PASSWORD: &str = "Use your password";
/// What it says to somebody who is signed in and whose password would not get them further.
const NOT_ENOUGH_HERE: &str = ", and your password is not enough here.";
/// What an organization takes that wants one thing and no more.
const ONE_STEP: &str = r#"{"methods":["passkey","password","email_code"],"second_step":false}"#;
const TWO_STEPS: &str = r#"{"methods":["passkey","password","email_code"],"second_step":true}"#;

const KIM_IS_ADMIN: &str = "INSERT INTO membership_roles (organization_id, membership_id, role_id)
    SELECT organization_id, md5('kim here')::uuid, id FROM roles
    WHERE key = 'admin' AND app_id IS NULL";

/// All tests here run beside each other, but those that go by the clock have the machine to themselves.
/// Hashes from elsewhere give way to all other work, so beside other tests they are not looked at in time.
static BESIDE_OTHERS: RwLock<()> = RwLock::const_new(());

/// Everything with a mail server, and the owner signed in.
struct Place {
    server: Server,
    mail: TestServer,
    browser: Browser,
    passkey: Passkey,
    /// Let go of last. A test that made two of these could wait for itself.
    _turn: Box<dyn Send + Sync>,
}

impl Place {
    async fn new() -> Self {
        Self::start(Box::new(BESIDE_OTHERS.read().await)).await
    }

    async fn start(turn: Box<dyn Send + Sync>) -> Self {
        let mail = TestServer::start(Security::None, Answers::default()).await;
        let server = Server::start_with(Some(mail.port)).await;
        let (browser, passkey) = server.set_up().await;
        Self {
            server,
            mail,
            browser,
            passkey,
            _turn: turn,
        }
    }

    /// With the owner's address shown to be theirs, and a password.
    async fn with_a_password() -> Self {
        Self::new().await.and_a_password().await
    }

    /// The same with no other test beside it, for one that goes by the clock.
    async fn alone() -> Self {
        let turn = Box::new(BESIDE_OTHERS.write().await);
        Self::start(turn).await.and_a_password().await
    }

    /// Starts the program again with another number than the usual one.
    fn with_letters_at_once(&mut self, letters: u16) {
        self.server.stop();
        self.server.letters_at_once = Some(letters);
        self.server.start_again();
        self.browser.base = self.server.base.clone();
    }

    async fn and_a_password(mut self) -> Self {
        // They have lost something before. So whatever is shown here without the number that was read
        // with it signs nobody in.
        self.run(
            "UPDATE person_emails SET verified_at = now(); UPDATE people SET means_version = 7",
        )
        .await;
        let set = [("password", PASSWORD)];
        let done = self.browser.fill_in("/ways-in/password", &set).await;
        assert_eq!(done.onward(), "/ways-in?said=password-set");
        self
    }

    async fn run(&self, sql: &str) {
        self.server.database.run(sql).await;
    }

    async fn value(&self, sql: &str) -> String {
        self.server.database.value(sql).await
    }

    async fn rules(&self, rules: &str) {
        let sql = format!("UPDATE organizations SET rules = '{rules}'");
        self.run(&sql).await;
    }

    /// The letter that this address was sent after so many others.
    async fn letter(&self, to: &str, before: usize) -> String {
        for _ in 0..1000 {
            let letters = self.mail.letters().into_iter();
            if let Some(letter) = letters.filter(|letter| letter.to == to).nth(before) {
                return letter.text;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("no letter came to {to}");
    }

    /// Waits until all work is done, so that what was not sent will not be.
    async fn all_sent(&self) {
        self.none_left("done_at IS NULL").await;
    }

    async fn none_left(&self, which: &str) {
        let left = format!("SELECT count(*) FROM jobs WHERE {which}");
        for _ in 0..1000 {
            if self.value(&left).await == "0" {
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("the work was not done");
    }

    /// The line of the log with this code, which comes a moment after the start.
    async fn warned(&self, code: &str) -> String {
        for _ in 0..1000 {
            let log = self.server.logged().await;
            if let Some(line) = log.lines().find(|line| line.contains(code)) {
                return line.to_owned();
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("nothing was said of {code}");
    }

    async fn why(&self, page: &Page) -> String {
        let (_, after) = page.body.split_once("give them this number: ").unwrap();
        let reference = after.split('.').next().unwrap();
        self.value(&format!(
            "SELECT (details ->> 'why') || ' ' || (person_id IS NOT NULL)
            FROM audit_log WHERE reference = '{reference}'"
        ))
        .await
    }

    /// Another person in the same organization, whose address is theirs, with the same password.
    async fn kim(&self) {
        self.run(&format!(
            "INSERT INTO people (id, name) VALUES (md5('kim')::uuid, 'Kim Aziz');
            INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES (gen_random_uuid(), md5('kim')::uuid, '{KIM}', now());
            INSERT INTO passwords (person_id, hash, changed_at)
                SELECT md5('kim')::uuid, hash, now() - interval '30 days' FROM passwords;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT md5('kim here')::uuid, id, md5('kim')::uuid, 'Kim Aziz', '{KIM}' FROM organizations"
        ))
        .await;
    }

    /// An app that everybody here may open. Gives the address at which it asks for a new sign-in.
    async fn payroll(&self) -> String {
        self.run(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT md5('payroll')::uuid, o.id, i.id, 'payroll', 'Payroll' FROM organizations o, issuers i;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT organization_id, id, organization_id FROM apps;
            INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses)
                SELECT organization_id, id, id, '{https://payroll.example.com/callback}' FROM apps;
            INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), m.organization_id, a.id, m.id FROM memberships m, apps a"
        )
        .await;
        let app = self.value("SELECT md5('payroll')::uuid").await;
        format!(
            "/oauth/authorize?client_id={app}&redirect_uri=https%3A%2F%2Fpayroll.example.com%2Fcallback\
        &response_type=code&scope=openid&state=s&nonce=n&code_challenge_method=S256\
        &code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&prompt=login"
        )
    }

    /// Whether the organization lets this browser in, and the code of the refusal if not. A member may
    /// not read the list, and is told so only once they are in.
    async fn inside(&self, browser: &mut Browser) -> String {
        let people = "/api/v1/organizations/northwind-dental/people";
        let page = browser.get(people).await;
        if page.status == 200 || page.code() == "not_permitted" {
            "in".to_owned()
        } else {
            page.code()
        }
    }
}

fn digits_in(letter: &str) -> String {
    let mut lines = letter.lines().map(str::trim);
    let digits = lines.find(|line| line.len() == 6 && line.bytes().all(|b| b.is_ascii_digit()));
    digits.unwrap_or_else(|| panic!("{letter}")).to_owned()
}

fn recovery_link_in(letter: &str) -> String {
    let (_, after) = letter.split_once(&format!("{ISSUER}/recover/")).unwrap();
    let link: String = after
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || "-_".contains(*c))
        .collect();
    format!("/recover/{link}")
}

/// What stands between two parts of a page.
fn between<'a>(page: &'a str, start: &str, end: &str) -> &'a str {
    let (_, after) = page.split_once(start).unwrap_or_else(|| panic!("{page}"));
    after.split_once(end).unwrap().0
}

/// An authenticator app.
struct Phone(Totp);

impl Phone {
    /// Types in the key that the page shows.
    fn with(key: &str) -> Self {
        let (mut bits, mut held, mut secret) = (0_u32, 0, Vec::new());
        for letter in key.bytes().filter(|letter| *letter != b' ') {
            let value = match letter {
                b'A'..=b'Z' => letter - b'A',
                _ => letter - b'2' + 26,
            };
            bits = (bits << 5) | u32::from(value);
            held += 5;
            if held >= 8 {
                held -= 8;
                secret.push(u8::try_from((bits >> held) & 0xff).unwrap());
            }
        }
        Self(Totp::kept(&secret).unwrap())
    }

    /// Its digits so many half minutes from now. Those of the next one are taken too, and each counts
    /// once, so a test that needs new ones need not wait.
    fn shows(&self, later: i64) -> String {
        let at = OffsetDateTime::now_utc() + time::Duration::seconds(30 * later);
        self.0.digits_at(at)
    }
}

/// Sets up a second step for whoever is signed in there. Gives the phone and the recovery codes.
async fn second_step(browser: &mut Browser) -> (Phone, Vec<String>) {
    let page = browser.get("/ways-in/second-step").await;
    assert_eq!(page.status, 200, "{}", page.body);
    let id = between(&page.body, "name=\"id\" value=\"", "\"");
    let phone = Phone::with(between(&page.body, "<code class=\"secret\">", "<"));
    let sent = [("id", id), ("code", &phone.shows(0))];
    let form = page.form_token();
    let done = browser.send_in("/ways-in/second-step", &form, &sent).await;
    assert_eq!(done.status, 200, "{}", done.body);
    let codes = done.body.split("<li><code>").skip(1);
    let codes: Vec<_> = codes
        .map(|code| code.split('<').next().unwrap().to_owned())
        .collect();
    assert_eq!(codes.len(), 10);
    (phone, codes)
}

/// Types an address and a password.
async fn password(browser: &mut Browser, address: &str, password: &str) -> Page {
    let sent = [("address", address), ("password", password)];
    browser.fill_in("/sign-in/password", &sent).await
}

/// Asks for a code by mail, and gives the page for its digits.
async fn asks_for_a_code(browser: &mut Browser, address: &str) -> String {
    let sent = [("address", address)];
    browser.fill_in("/sign-in/code", &sent).await.onward()
}

#[tokio::test]
async fn a_password_with_a_second_step_signs_someone_in() {
    let mut place = Place::with_a_password().await;
    let (phone, codes) = second_step(&mut place.browser).await;
    let mut there = place.server.browser();
    let next = password(&mut there, " ROBIN@example.com ", PASSWORD).await;
    // 303, so that the password is not sent on (refusal R8).
    assert_eq!(next.status, 303);
    let next = next.onward();
    assert!(next.starts_with("/sign-in/second-step/"), "{next}");
    // With the password alone nobody is signed in.
    assert!(!there.cookies.contains_key(SESSION));
    assert_eq!(there.get("/apps").await.onward(), "/sign-in");
    let done = there.fill_in(&next, &[("code", &phone.shows(1))]).await;
    assert_eq!(done.onward(), "/");
    assert_eq!(place.inside(&mut there).await, "in");
    assert_eq!(there.get("/").await.onward(), "/console");

    // A recovery code does the same, however it is typed.
    let mut there = place.server.browser();
    let next = password(&mut there, ROBIN, PASSWORD).await.onward();
    let typed = codes[0].to_uppercase().replace('-', " ");
    assert_eq!(
        there.fill_in(&next, &[("code", &typed)]).await.onward(),
        "/"
    );
    assert_eq!(place.inside(&mut there).await, "in");
}

#[tokio::test]
async fn a_wrong_password_and_an_unknown_address_get_the_same_answer() {
    let place = Place::with_a_password().await;
    place
        .run(
            "INSERT INTO people (id, name) VALUES (md5('sam')::uuid, 'Sam Ito');
        INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), md5('sam')::uuid, 'sam@example.com', now()),
                (gen_random_uuid(), md5('sam')::uuid, 'other@example.com', NULL)",
        )
        .await;
    let mut answers = Vec::new();
    for (address, typed, why) in [
        (ROBIN, "seven green goats", "password_wrong true"),
        (ROBIN, "", "password_wrong true"),
        // Nobody has it, its person has no password, and it was never shown to be theirs.
        ("nobody@example.com", PASSWORD, "password_wrong false"),
        ("sam@example.com", PASSWORD, "password_wrong true"),
        ("other@example.com", PASSWORD, "password_wrong false"),
    ] {
        let mut browser = place.server.browser();
        let page = password(&mut browser, address, typed).await;
        assert_eq!(page.status, 403, "{}", page.body);
        assert!(!browser.cookies.contains_key(SESSION));
        assert_eq!(place.why(&page).await, why, "{address}");
        let reference = between(&page.body, "give them this number: ", ".").to_owned();
        let form = page.form_token();
        let body = page.body.replace(&reference, "").replace(&form, "");
        let names: Vec<_> = page.headers.keys().map(ToString::to_string).collect();
        answers.push((names, body.replace(address, "")));
    }
    for answer in &answers {
        assert_eq!(answer, &answers[0]);
    }
}

#[tokio::test]
async fn an_address_that_was_typed_goes_along_in_that_browser_and_no_other() {
    let place = Place::with_a_password().await;
    let mut browser = place.server.browser();
    let filled = format!(r#"value="{ROBIN}""#);
    let page = password(&mut browser, ROBIN, "seven green goats").await;
    assert!(
        page.body.contains("/recover?after=password"),
        "{}",
        page.body
    );
    let on = "/recover?after=password";
    assert!(browser.get(on).await.body.contains(&filled));
    assert!(!browser.get("/recover").await.body.contains(&filled));
    assert!(!place.server.browser().get(on).await.body.contains(&filled));

    let code = asks_for_a_code(&mut browser, ROBIN).await;
    let id = code.rsplit('/').next().unwrap();
    let again = format!("/sign-in/code?after={id}");
    assert!(browser.get(&code).await.body.contains(&again));
    assert!(browser.get(&again).await.body.contains(&filled));
    assert!(!browser.get("/sign-in/code").await.body.contains(&filled));
    assert!(
        !place
            .server
            .browser()
            .get(&again)
            .await
            .body
            .contains(&filled)
    );
}

/// At a browser that several use, the next one would read whose address was typed there. What somebody typed on a page
/// of their own stays, for when they have signed in again.
#[tokio::test]
async fn an_address_that_was_typed_is_gone_once_somebody_is_in_or_has_left() {
    let mut place = Place::with_a_password().await;
    let kept = |browser: &Browser| {
        browser
            .cookies
            .keys()
            .any(|name| name.ends_with("hk_typed"))
    };
    let mut browser = place.server.browser();
    password(&mut browser, ROBIN, "seven green goats").await;
    assert!(kept(&browser));
    assert_eq!(password(&mut browser, ROBIN, PASSWORD).await.onward(), "/");
    assert!(!kept(&browser));

    // By a passkey too, which says nothing of an address.
    browser.sign_out().await;
    password(&mut browser, ROBIN, "seven green goats").await;
    assert!(kept(&browser));
    let done = browser.sign_in("/sign-in", &mut place.passkey).await;
    assert!(done.status < 400 && !kept(&browser), "{}", done.body);

    password(&mut browser, ROBIN, "seven green goats").await;
    browser.sign_out().await;
    assert!(!kept(&browser));
    // Their session can be over before they press the button.
    password(&mut browser, ROBIN, "seven green goats").await;
    assert_eq!(
        browser.get("/sign-out").await.onward(),
        "/sign-in?signed-out"
    );
    assert!(!kept(&browser));

    browser.sign_in("/sign-in", &mut place.passkey).await;
    let form = browser.get("/passkeys/new").await.form_token();
    place
        .run("UPDATE session_proofs SET proven_at = now() - interval '16 minutes'")
        .await;
    let named = [("name", "Key in the safe")];
    let to = browser.send_in("/passkeys/new", &form, &named).await;
    assert!(kept(&browser), "{}", to.body);
    let to = to.onward();
    let back = browser.sign_in(&to, &mut place.passkey).await.onward();
    assert!(kept(&browser));
    let page = browser.get(&back).await;
    assert!(page.body.contains("Key in the safe"), "{}", page.body);
    assert!(!kept(&browser));
}

#[tokio::test]
async fn a_second_step_belongs_to_one_browser_and_one_person_and_counts_once() {
    let mut place = Place::with_a_password().await;
    let (phone, codes) = second_step(&mut place.browser).await;
    place.kim().await;
    let mut robin = place.server.browser();
    let step = password(&mut robin, ROBIN, PASSWORD).await.onward();

    // In another browser it is nothing, also for someone who signed in there (refusal R10).
    let mut kim = place.server.browser();
    let landed = password(&mut kim, KIM, PASSWORD).await.onward();
    assert_eq!(landed, "/");
    for mut other in [place.server.browser(), kim.clone()] {
        let page = other.fill_in(&step, &[("code", &phone.shows(1))]).await;
        assert_eq!(page.status, 409, "{}", page.body);
        assert!(page.body.contains("begin again"));
        // What the page says of them is true.
        let is_in = other.cookies.contains_key(SESSION);
        assert_eq!(page.body.contains("you are signed in as you were"), is_in);
        assert_eq!(page.body.contains("You were not signed in"), !is_in);
    }
    // Nor do Robin's digits count for Kim, who has no second step.
    let typed = [("code", codes[0].as_str())];
    let page = kim.fill_in("/sign-in/second-step", &typed).await;
    assert_eq!(page.status, 403);
    assert_eq!(place.why(&page).await, "second_step_wrong true");
    assert_eq!(place.inside(&mut kim).await, "second_step_missing");

    // Wrong ones, and those that were used to set it up.
    for wrong in ["000000", "", "abcd-efgh-jkmn-pqrs", &phone.shows(-20)] {
        let page = robin.fill_in(&step, &[("code", wrong)]).await;
        assert_eq!(page.status, 403, "{wrong}: {}", page.body);
        assert!(!robin.cookies.contains_key(SESSION));
        place.run("DELETE FROM tries").await;
    }
    let late = step.clone();
    let form = robin.get(&step).await.form_token();
    assert_eq!(robin.send_in(&step, &form, &typed).await.onward(), "/");
    // The step is over, and so is the code.
    assert_eq!(
        robin
            .send_in(&late, &form, &[("code", &phone.shows(1))])
            .await
            .status,
        409
    );
    let step = password(&mut place.server.browser(), ROBIN, PASSWORD).await;
    let mut again = place.server.browser();
    assert_eq!(step.status, 303);
    let step = password(&mut again, ROBIN, PASSWORD).await.onward();
    assert_eq!(again.fill_in(&step, &typed).await.status, 403);
    // And it runs out.
    place
        .run("UPDATE first_steps SET expires_at = now() - interval '1 minute'")
        .await;
    let page = again.fill_in(&step, &[("code", &codes[1])]).await;
    assert_eq!(page.status, 409);
    assert!(!again.cookies.contains_key(SESSION));
}

/// Someone who has both things of Robin's is between the two when Robin changes the password.
#[tokio::test]
async fn a_changed_password_ends_what_was_begun_with_the_old_one() {
    let mut place = Place::with_a_password().await;
    let (_, codes) = second_step(&mut place.browser).await;
    let mut thief = place.server.browser();
    let step = password(&mut thief, ROBIN, PASSWORD).await.onward();
    let set = [("password", "eight red kites here")];
    let done = place.browser.fill_in("/ways-in/password", &set).await;
    assert_eq!(done.onward(), "/ways-in?said=password-set");
    let page = thief.fill_in(&step, &[("code", &codes[0])]).await;
    assert_eq!(page.status, 409, "{}", page.body);
    assert!(page.body.contains("begin again"));
    assert!(!thief.cookies.contains_key(SESSION));
    assert_eq!(place.inside(&mut place.browser.clone()).await, "in");
}

/// The change waits for another one, and meanwhile somebody types the old password, which is still right.
#[tokio::test]
async fn an_old_password_that_is_typed_while_it_is_changed_signs_nobody_in() {
    let place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let locks = "SELECT count(*) FROM pg_locks, people
        WHERE locktype = 'advisory' AND hashtextextended(people.id::text, 0)
            = (classid::bigint << 32) | objid::bigint AND granted";
    let until = async |granted: bool, count: &str| {
        for _ in 0..1000 {
            if place.value(&format!("{locks} = {granted}")).await == count {
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("not {count} with {granted}");
    };
    // Keeps the lock on them until two wait for it, who then get it in the order in which they came.
    let other_change = format!(
        "DO $$ BEGIN
            PERFORM pg_advisory_xact_lock(hashtextextended(id::text, 0)) FROM people;
            WHILE ({locks} = false) < 2 LOOP PERFORM pg_sleep(0.01); END LOOP;
        END $$"
    );
    let (mut owner, mut thief) = (place.browser.clone(), place.server.browser());
    let changes = async {
        until(true, "1").await;
        let set = [("password", "eight red kites here")];
        owner.fill_in("/ways-in/password", &set).await
    };
    let shows_the_old_one = async {
        until(false, "1").await;
        password(&mut thief, ROBIN, PASSWORD).await
    };
    let ((), changed, refused) = tokio::join!(place.run(&other_change), changes, shows_the_old_one);
    assert_eq!(changed.onward(), "/ways-in?said=password-set");
    assert_eq!(refused.status, 409, "{}", refused.body);
    assert!(refused.body.contains("begin again"));
    assert!(!thief.cookies.contains_key(SESSION));
    assert_eq!(place.inside(&mut owner).await, "in");
    // The new one is right from then on.
    let signed_in = password(&mut thief, ROBIN, "eight red kites here").await;
    assert_eq!(signed_in.onward(), "/");
}

/// The state between the two steps knows where they were going, whatever the form of the second says. So
/// does a passkey that is made on the way.
#[tokio::test]
async fn whoever_is_on_the_way_to_an_app_gets_there() {
    let mut place = Place::with_a_password().await;
    let (_, codes) = second_step(&mut place.browser).await;
    let mut there = place.server.browser();
    let id = pending(&place.server, &mut there, None).await;
    let through = place.value("SELECT id FROM organizations").await;
    let on = format!("request={id}&through={through}");
    let typed = [("address", ROBIN), ("password", PASSWORD)];
    let path = format!("/sign-in/password?{on}");
    let step = there.fill_in(&path, &typed).await.onward();
    let (alone, query) = step.split_once('?').unwrap();
    assert_eq!(query, on);
    let sends_to = format!("action=\"{ISSUER}{alone}\"");
    let page = there.get(&step).await;
    assert!(page.body.contains(&sends_to), "{}", page.body);
    let wrong = there.fill_in(alone, &[("code", "000000")]).await;
    assert_eq!(wrong.status, 403);
    assert!(wrong.body.contains(&sends_to), "{}", wrong.body);
    let done = there.fill_in(alone, &[("code", &codes[0])]).await;
    assert_eq!(done.onward(), format!("/continue?{on}"));

    // Whoever shows a second step has shown two things, and may make a passkey.
    let id = pending(&place.server, &mut there, None).await;
    let on = format!("request={id}&through={through}");
    let page = there.get(&format!("/passkeys/new?{on}")).await;
    let data = json!({ "name": "Phone", "request": id, "through": through });
    let sent = json!({ "form": page.form_token(), "data": data });
    let asked = there.post("/passkeys/new/start", &sent).await.json();
    let made = Passkey::new().make(&asked["options"]);
    let form = page.form_token();
    let done = there.finish("/passkeys/new", &form, &asked, made).await;
    assert_eq!(done.onward(), format!("/continue?{on}"));
}

#[tokio::test]
async fn of_50_at_once_one_second_step_signs_in() {
    let mut place = Place::with_a_password().await;
    let (_, codes) = second_step(&mut place.browser).await;
    let mut browser = place.server.browser();
    let step = password(&mut browser, ROBIN, PASSWORD).await.onward();
    let form = browser.get(&step).await.form_token();
    let mut tries = JoinSet::new();
    for _ in 0..50 {
        let (mut browser, step, form) = (browser.clone(), step.clone(), form.clone());
        let code = codes[0].clone();
        tries.spawn(async move {
            browser
                .send_in(&step, &form, &[("code", &code)])
                .await
                .status
        });
    }
    let answers = tries.join_all().await;
    let won = answers.iter().filter(|status| **status == 303).count();
    assert_eq!(won, 1, "{answers:?}");
    let sessions = "SELECT count(*) FROM session_proofs WHERE method = 'recovery_code'";
    assert_eq!(place.value(sessions).await, "1");
}

#[tokio::test]
async fn a_code_by_mail_counts_once_in_time_and_in_its_own_browser() {
    let place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let mut browser = place.server.browser();
    let page = asks_for_a_code(&mut browser, ROBIN).await;
    let digits = digits_in(&place.letter(ROBIN, 0).await);

    let mut other = place.server.browser();
    let sent = [("code", digits.as_str())];
    let stolen = other.fill_in(&page, &sent).await;
    assert_eq!(stolen.status, 403);
    assert_eq!(place.why(&stolen).await, "email_code_wrong false");
    let wrong = if digits == "123456" {
        "123457"
    } else {
        "123456"
    };
    let refused = browser.fill_in(&page, &[("code", wrong)]).await;
    assert_eq!(refused.status, 403);
    assert_eq!(place.why(&refused).await, "email_code_wrong true");

    let form = browser.get(&page).await.form_token();
    let mut tries = JoinSet::new();
    // Beyond five tries it is dead, so no more than those that are left.
    for _ in 0..4 {
        let (mut browser, page, form) = (browser.clone(), page.clone(), form.clone());
        let digits = digits.clone();
        tries.spawn(async move { browser.send_in(&page, &form, &[("code", &digits)]).await });
    }
    let answers = tries.join_all().await;
    let mut won = answers.iter().filter(|page| page.status == 303);
    assert!(won.next().is_some() && won.next().is_none());
    assert_eq!(browser.send_in(&page, &form, &sent).await.status, 403);
    place.run("DELETE FROM tries").await;

    let page = asks_for_a_code(&mut browser, ROBIN).await;
    let digits = digits_in(&place.letter(ROBIN, 1).await);
    place
        .run("UPDATE email_codes SET expires_at = now() - interval '1 minute'")
        .await;
    let late = browser.fill_in(&page, &[("code", &digits)]).await;
    assert_eq!(late.status, 403);
    assert!(!browser.cookies.contains_key(SESSION));
    place.run("DELETE FROM tries").await;

    let page = asks_for_a_code(&mut browser, ROBIN).await;
    let digits = digits_in(&place.letter(ROBIN, 2).await);
    assert_eq!(
        browser.fill_in(&page, &[("code", &digits)]).await.onward(),
        "/"
    );
    assert_eq!(place.inside(&mut browser).await, "in");
}

/// Refusal R13: the page says the same, and only a letter to somebody's own address says more.
#[tokio::test]
async fn asking_for_a_code_or_a_link_tells_nothing() {
    let place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let mut seen = Vec::new();
    for address in [ROBIN, "nobody@example.com"] {
        let mut browser = place.server.browser();
        let to = asks_for_a_code(&mut browser, address).await;
        let page = browser.get(&to).await;
        let id = to.rsplit('/').next().unwrap().to_owned();
        let shown = page.body.replace(&page.form_token(), "").replace(&id, "");
        let asked = browser.fill_in("/recover", &[("address", address)]).await;
        let to = asked.onward();
        let page = browser.get(&to).await;
        assert!(
            page.body.contains("<h1>Look at your email</h1>"),
            "{}",
            page.body
        );
        seen.push((shown, to.clone(), page.body));
    }
    assert_eq!(seen[0], seen[1]);
    place.all_sent().await;
    let letters = place.mail.letters();
    assert_eq!(letters.len(), 2, "{letters:?}");
    assert!(letters.iter().all(|letter| letter.to == ROBIN));

    // Where codes are not taken the letter says so, and has none. Beside a password they are.
    place.rules("{}").await;
    place.run("DELETE FROM passwords").await;
    asks_for_a_code(&mut place.server.browser(), ROBIN).await;
    let letter = place.letter(ROBIN, 2).await;
    assert!(
        letter.contains("does not let you sign in that way"),
        "{letter}"
    );
    // Nor does the page offer one.
    let page = place.server.browser().get("/sign-in").await;
    assert!(!page.body.contains(BY_CODE), "{}", page.body);
    let digits = |line: &str| line.trim().len() == 6 && line.trim().parse::<u32>().is_ok();
    assert!(!letter.lines().any(digits), "{letter}");
}

/// Refusal R22. Two steps are asked for whichever way someone came in.
#[tokio::test]
async fn an_organization_that_asks_for_two_steps_gets_two() {
    let mut place = Place::with_a_password().await;
    place.kim().await;
    place.rules(ONE_STEP).await;
    // From before the rules changed.
    let mut before = place.server.browser();
    password(&mut before, KIM, PASSWORD).await.onward();
    assert_eq!(place.inside(&mut before).await, "in");
    let mut by_code = place.server.browser();
    let page = asks_for_a_code(&mut by_code, KIM).await;
    let digits = digits_in(&place.letter(KIM, 0).await);
    by_code.fill_in(&page, &[("code", &digits)]).await.onward();
    assert_eq!(place.inside(&mut by_code).await, "in");

    place.rules(TWO_STEPS).await;
    let mut by_password = place.server.browser();
    password(&mut by_password, KIM, PASSWORD).await.onward();
    for browser in [&mut before, &mut by_code, &mut by_password] {
        assert_eq!(place.inside(browser).await, "second_step_missing");
    }
    // Another organization's outside login.
    let member = format!(
        "INSERT INTO organizations (id, name, title)
            VALUES (md5('southwind')::uuid, 'southwind', 'Southwind Dental');
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            VALUES (gen_random_uuid(), md5('southwind')::uuid, md5('kim')::uuid, 'Kim Aziz', '{KIM}')"
    );
    place.run(&member).await;
    let other = place.value("SELECT md5('southwind')::uuid").await;
    let token = RandomToken::new(TokenKind::Session).unwrap();
    let kim = place.value("SELECT md5('kim')::uuid").await;
    let kim = PersonId::from_uuid(kim.parse().unwrap());
    let login = place
        .server
        .database
        .outside_login(other.parse().unwrap())
        .await;
    let by = SignedInBy::OutsideLogin(login);
    let (hash, now) = (*token.hash().as_bytes(), OffsetDateTime::now_utc());
    let started = place.server.store.start_session(kim, by, hash, now).await;
    assert!(started.unwrap().is_ok());
    let mut outside = place.server.browser();
    let cookie = token.expose().to_owned();
    outside.cookies.insert(SESSION.to_owned(), cookie);
    let own = "/api/v1/organizations/northwind-dental/people";
    assert_ne!(outside.get(own).await.status, 200);
    // Nor does it open the pages about what they sign in with, or tell what they have.
    assert_eq!(
        outside.get("/ways-in").await.onward(),
        "/sign-in?then=ways-in"
    );

    // A recovery by mail alone: the letter and the page say that it is not enough.
    place
        .run("DELETE FROM passwords WHERE person_id = md5('kim')::uuid")
        .await;
    let mut back = place.server.browser();
    back.fill_in("/recover", &[("address", KIM)]).await.onward();
    let letter = place.letter(KIM, 1).await;
    assert!(letter.contains("This link alone is not enough"), "{letter}");
    let link = recovery_link_in(&letter);
    let page = back.get(&link).await;
    assert!(page.body.contains("This link alone is not enough"));
    let form = back.get("/sign-in").await.form_token();
    let sent = [("password", "eight red kites here"), ("old", "keep")];
    let set = back
        .send_in(&format!("{link}/password"), &form, &sent)
        .await;
    assert_eq!(set.status, 403, "{}", set.body);
    let start = json!({ "form": form, "data": { "old": "keep" } });
    let start = back.post(&format!("{link}/start"), &start).await;
    assert_eq!(start.code(), "recovery_needs_more");

    // A passkey is two in one.
    let mut robin = place.server.browser();
    robin.sign_in("/sign-in", &mut place.passkey).await.onward();
    assert_eq!(place.inside(&mut robin).await, "in");
}

/// Whoever is refused for want of a second step is led to it, and is in once it is set up.
#[tokio::test]
async fn whoever_lacks_a_second_step_is_led_to_it() {
    let mut place = Place::with_a_password().await;
    place.kim().await;
    place.run(KIM_IS_ADMIN).await;
    // One they have just set.
    place
        .run("UPDATE passwords SET changed_at = now() - interval '1 minute'")
        .await;
    let mut kim = place.server.browser();
    assert_eq!(password(&mut kim, KIM, PASSWORD).await.onward(), "/");
    assert_eq!(place.inside(&mut kim).await, "second_step_missing");
    assert_eq!(kim.get("/").await.onward(), "/ways-in/second-step");
    // That is enough to go on.
    assert_eq!(kim.get("/ways-in/second-step").await.status, 200);
    // One that has been theirs for long is not enough to change how they sign in, and with no mail
    // there is nothing more to show.
    place
        .run("UPDATE passwords SET changed_at = now() - interval '1 day'")
        .await;
    place.server.restart_with(None);
    kim.base = place.server.base.clone();
    let page = kim.get("/ways-in/second-step").await;
    assert_eq!(page.status, 403, "{}", page.body);
    assert!(page.body.contains("Ask an admin of your organization"));
    assert!(page.body.contains("hallkeep recover-owner"));
    // An admin cannot have a link sent either, so nobody is sent to one.
    let page = kim.get("/recover").await;
    assert!(page.body.contains("Ask whoever runs this Hallkeep"));
    assert!(!page.body.contains("admin of your organization"));
    assert_eq!(kim.get("/sign-in/code").await.status, 404);
    // With mail, a code is the second thing.
    place.server.restart_with(Some(place.mail.port));
    kim.base = place.server.base.clone();
    let ask = kim.get("/ways-in/second-step").await.onward();
    assert_eq!(ask, "/sign-in/code?then=second-step");
    let page = asks_for_a_code(&mut kim, KIM).await;
    let to = format!("{page}?then=second-step");
    let digits = digits_in(&place.letter(KIM, 0).await);
    let done = kim.fill_in(&to, &[("code", &digits)]).await;
    assert_eq!(done.onward(), "/ways-in/second-step");
    second_step(&mut kim).await;
    assert_eq!(place.inside(&mut kim).await, "in");
    assert_eq!(kim.get("/").await.onward(), "/console");
}

/// The first page sends nobody to a sign-in page that sends them back to it: one who looks after
/// something and has a passkey signs in with their password.
#[tokio::test]
async fn whoever_looks_after_something_and_typed_a_password_is_asked_for_the_passkey() {
    let place = Place::with_a_password().await;
    place
        .run("UPDATE passwords SET changed_at = now() - interval '1 minute'")
        .await;
    let mut robin = place.server.browser();
    assert_eq!(password(&mut robin, ROBIN, PASSWORD).await.onward(), "/");
    let to = robin.get("/").await.onward();
    assert_eq!(to, "/console/_sign-in");
    let asks = robin.get(&to).await.onward();
    let page = robin.get(&asks).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(page.body.contains(NOT_ENOUGH_HERE), "{}", page.body);
}

/// Somebody who is signed in is offered their password again only where it gets them further. Where it does
/// not, the page says so, and what does. Whoever is not signed in, or came through an outside login alone, is told
/// nothing of what anybody has.
#[tokio::test]
async fn a_password_is_offered_again_only_where_it_is_enough() {
    const GO: &str = "/console/_sign-in";
    const ONCE_MORE: &str = "To go on, show once more that it is you.";
    const ASKS_FOR_THE_PASSKEY: &str = "asks for a sign-in with your passkey.";
    let place = Place::with_a_password().await;
    place.kim().await;
    place
        .run(&format!(
            "UPDATE passwords SET changed_at = now() - interval '1 day';
            {KIM_IS_ADMIN}"
        ))
        .await;
    let app = place.payroll().await;
    let page_at = async |browser: &mut Browser, from: &str| {
        let to = browser.get(from).await.onward();
        assert!(to.starts_with("/sign-in?"), "{from}: {to}");
        let page = browser.get(&to).await;
        assert_eq!(page.status, 200, "{}", page.body);
        page.body
    };
    let has = |body: &str, words: &[&str], not: &[&str]| {
        for word in words {
            assert_eq!(body.matches(word).count(), 1, "{word}: {body}");
        }
        for word in not {
            assert!(!body.contains(word), "{word}: {body}");
        }
    };
    let mut robin = place.server.browser();
    password(&mut robin, ROBIN, PASSWORD).await.onward();
    let mut kim = place.server.browser();
    password(&mut kim, KIM, PASSWORD).await.onward();

    // What the main button says, and what is under "Another way".
    let halves = |body: &str| {
        let (_, after) = body.split_once("class=\"b yes").unwrap();
        assert!(!after.contains("class=\"b yes"), "{body}");
        let (main, more) = after.split_once("<summary>Another way</summary>").unwrap();
        (main.to_owned(), more.to_owned())
    };

    // The usual rules, and nobody has a second step. One has a passkey, the other nothing else.
    let passkey = [
        NOT_ENOUGH_HERE,
        ASKS_FOR_THE_PASSKEY,
        "Lost your passkey?",
        "I cannot get in",
    ];
    let body = page_at(&mut robin, GO).await;
    has(&body, &passkey, &[BY_PASSWORD, BY_CODE, ONCE_MORE]);
    let (_, after) = body.split_once("Lost your passkey? <a href=\"").unwrap();
    let link = after.split('"').next().unwrap();
    assert!(link.contains("/recover?request="), "{link}");
    let recover = robin.get(link.strip_prefix(ISSUER).unwrap()).await;
    assert_eq!(recover.status, 200, "{}", recover.body);
    let body = page_at(&mut robin, &app).await;
    has(&body, &passkey, &[BY_PASSWORD, BY_CODE, ONCE_MORE]);
    has(&body, &["Payroll asks for"], &[]);
    let body = page_at(&mut robin, "/ways-in/second-step").await;
    has(&body, &passkey, &[BY_PASSWORD, BY_CODE, ONCE_MORE]);
    has(
        &body,
        &["To change how you sign in, Hallkeep asks for"],
        &[],
    );

    // The main button of whoever has no passkey is what gets them in there. Another way that would do as well is
    // the lesser one, and none is named that would not.
    let only_passkey = r#"{"methods":["passkey"]}"#;
    let no_passkey = r#"{"methods":["password"],"second_step":true}"#;
    let by_code = r#"{"methods":["passkey","email_code"],"second_step":false}"#;
    let (step, make) = ("Set up a second step", "Make a passkey");
    for (rules, is_main, is_other, is_nowhere) in [
        ("{}", step, vec![make], vec![BY_CODE]),
        (only_passkey, make, vec![], vec![step, BY_CODE]),
        (no_passkey, step, vec![], vec![make, BY_CODE]),
        (by_code, BY_CODE, vec![make], vec![step]),
    ] {
        place.rules(rules).await;
        for from in [GO, &app] {
            let body = page_at(&mut kim, from).await;
            // The script would stop at a page without its form.
            let not = [
                BY_PASSWORD,
                "Use your passkey",
                "Lost your passkey?",
                "scripts/passkey.js",
            ];
            has(
                &body,
                &[NOT_ENOUGH_HERE, "I cannot get in"],
                &[&not[..], &is_nowhere].concat(),
            );
            let (main, more) = halves(&body);
            has(&main, &[is_main], &is_other);
            has(
                &more,
                &[&is_other[..], &["I cannot get in"]].concat(),
                &[is_main],
            );
        }
    }
    // Only asked to show again what is enough, they get that. (the rules, what changes for Kim, the main button,
    // what else there is, what it says)
    let with_step = "INSERT INTO second_steps (id, person_id, kind, sealed, confirmed_at)
        VALUES (gen_random_uuid(), md5('kim')::uuid, 'totp', '\\x00', now())";
    let no_password =
        "DELETE FROM second_steps; DELETE FROM passwords WHERE person_id = md5('kim')::uuid";
    let asks = "Payroll asks for a passkey, and you have none yet. You can make one now, and then you may be asked to \
        sign in once more.";
    for (rules, sql, is_main, is_other, says) in [
        (ONE_STEP, "SELECT 1", BY_PASSWORD, vec![BY_CODE], ONCE_MORE),
        ("{}", with_step, BY_PASSWORD, vec![], ONCE_MORE),
        (ONE_STEP, no_password, BY_CODE, vec![], ONCE_MORE),
        ("{}", "SELECT 1", make, vec![], asks),
    ] {
        place.rules(rules).await;
        place.run(sql).await;
        let body = page_at(&mut kim, &app).await;
        let not = [
            "Use your passkey",
            "Lost your passkey?",
            "scripts/passkey.js",
            NOT_ENOUGH_HERE,
        ];
        has(&body, &[says, is_main, "I cannot get in"], &not);
        let (main, more) = halves(&body);
        has(&main, &[is_main], &is_other);
        has(
            &more,
            &[&is_other[..], &["I cannot get in"]].concat(),
            &[is_main],
        );
    }
    place.rules("{}").await;
    let body = page_at(&mut robin, GO).await;
    let (main, _) = halves(&body);
    has(&main, &["Use your passkey"], &[step, make]);
    has(&body, &["data-passkey=\"use\"", "scripts/passkey.js"], &[]);

    // Nobody else is told any of it.
    let outside = RandomToken::new(TokenKind::Session).unwrap();
    let hash: String = outside
        .hash()
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    place
        .run(&format!(
            "INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                SELECT md5('outside')::uuid, person_id, decode('{hash}', 'hex'), now() + interval '1 day'
                FROM person_emails WHERE address = '{ROBIN}';
            INSERT INTO outside_logins (id, organization_id, kind, title)
                SELECT id, id, 'google', 'Google' FROM organizations;
            INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
                    outside_login_id, outside_edition)
                SELECT gen_random_uuid(), s.id, s.person_id, 'outside_login', o.organization_id, now(),
                    o.login_id, o.edition
                FROM sessions s, outside_editions o WHERE s.id = md5('outside')::uuid"
        ))
        .await;
    let mut through_outside = place.server.browser();
    let cookie = outside.expose().to_owned();
    through_outside.cookies.insert(SESSION.to_owned(), cookie);
    for from in [GO, &app] {
        let told = [NOT_ENOUGH_HERE, "Lost your passkey?", "asks for"];
        let body = page_at(&mut place.server.browser(), from).await;
        has(&body, &[BY_PASSWORD, "I cannot get in"], &told);
        has(&halves(&body).0, &["Use your passkey"], &[BY_PASSWORD]);
        has(
            &body,
            &[],
            &["You are signed in as", "Sign in as someone else"],
        );
        let body = page_at(&mut through_outside, from).await;
        // An app may take the outside login, which the console never does.
        let says = if from == GO {
            "by <b><bdi>Google</bdi></b>. That login does not count for this: sign in by something of your own."
        } else {
            ONCE_MORE
        };
        has(&body, &[says, BY_PASSWORD, "I cannot get in"], &told);
        has(&halves(&body).0, &["Use your passkey"], &[BY_PASSWORD]);
    }

    // Where it is enough by itself.
    place.rules(ONE_STEP).await;
    for from in [GO, &app] {
        let body = page_at(&mut robin, from).await;
        has(
            &body,
            &[ONCE_MORE, BY_PASSWORD, BY_CODE],
            &[NOT_ENOUGH_HERE],
        );
        has(
            &halves(&body).0,
            &["Use your passkey"],
            &[BY_PASSWORD, BY_CODE],
        );
    }
    // And with their second step, which is asked for along with it.
    place.rules("{}").await;
    place
        .run(&format!(
            "INSERT INTO second_steps (id, person_id, kind, sealed, confirmed_at)
                SELECT gen_random_uuid(), person_id, 'totp', '\\x00', now()
                FROM person_emails WHERE address = '{ROBIN}'"
        ))
        .await;
    for from in [GO, &app] {
        let body = page_at(&mut robin, from).await;
        has(
            &body,
            &[ONCE_MORE, BY_PASSWORD, "I cannot get in"],
            &[NOT_ENOUGH_HERE, BY_CODE],
        );
    }
    // Not where only a passkey is taken.
    place.rules(r#"{"methods":["passkey"]}"#).await;
    let body = page_at(&mut robin, GO).await;
    has(&body, &passkey, &[BY_PASSWORD, BY_CODE, ONCE_MORE]);

    // Of two organizations, the one with the app takes a password, and only the other wants a passkey.
    place.rules(ONE_STEP).await;
    place
        .run(&format!(
            r#"INSERT INTO organizations (id, name, title, rules) VALUES (md5('vet')::uuid,
                'lakeside-vet', 'Lakeside Vet', '{{"methods":["passkey"]}}');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT gen_random_uuid(), md5('vet')::uuid, person_id, name, address
                FROM memberships WHERE address = '{ROBIN}'"#
        ))
        .await;
    let body = page_at(&mut robin, &app).await;
    has(&body, &[ONCE_MORE, BY_PASSWORD], &[NOT_ENOUGH_HERE]);
    // Elsewhere it is not known for which of the two they sign in again. It can be the one that lets them in as
    // they are, before a change there or the yes to an agent, and then the password is what they need.
    assert_eq!(place.inside(&mut robin).await, "in");
    let body = page_at(&mut robin, GO).await;
    has(&body, &[ONCE_MORE, BY_PASSWORD], &[NOT_ENOUGH_HERE]);
    // Neither takes it.
    place.rules(only_passkey).await;
    let body = page_at(&mut robin, GO).await;
    has(&body, &passkey, &[BY_PASSWORD, BY_CODE, ONCE_MORE]);
}

/// Whoever sits down where somebody else is still signed in sees who that is, and gets on as themselves with
/// what they have, whatever the other one has. What they were on their way to is kept.
#[tokio::test]
async fn somebody_else_gets_on_where_one_is_still_signed_in() {
    const SOMEONE_ELSE: &str = "Sign in as someone else";
    let mut place = Place::with_a_password().await;
    place.kim().await;
    let app = place.payroll().await;
    let kims_step = "INSERT INTO second_steps (id, person_id, kind, sealed, confirmed_at)
        VALUES (gen_random_uuid(), md5('kim')::uuid, 'totp', '\\x00', now())";
    let only_kims = "DELETE FROM second_steps;
        DELETE FROM passwords WHERE person_id <> md5('kim')::uuid";
    // (the rules, what each has, whether Robin is offered a password, where Kim's leads)
    for (rules, sql, is_offered, leads) in [
        (ONE_STEP, "SELECT 1", true, "/oauth/continue"),
        ("{}", kims_step, false, "/sign-in/second-step"),
        (ONE_STEP, only_kims, false, "/oauth/continue"),
    ] {
        place.rules(rules).await;
        place.run(sql).await;
        let mut there = place.server.browser();
        there.sign_in("/sign-in", &mut place.passkey).await.onward();
        let robins = there.clone();
        let to = there.get(&app).await.onward();
        let page = there.get(&to).await;
        assert!(
            page.body.contains("You are signed in as <b>Robin Vega</b>"),
            "{}",
            page.body
        );
        assert_eq!(page.body.matches(SOMEONE_ELSE).count(), 1, "{}", page.body);
        assert_eq!(page.body.contains(BY_PASSWORD), is_offered, "{}", page.body);

        // The button, with what its form holds.
        let (_, form) = page.body.split_once("/sign-out\">").unwrap();
        let (form, _) = form.split_once("</form>").unwrap();
        assert!(form.contains(SOMEONE_ELSE), "{form}");
        let value = |name: &str| {
            let (_, after) = form
                .split_once(&format!("name=\"{name}\" value=\""))
                .unwrap();
            after.split_once('"').unwrap().0.to_owned()
        };
        let sent = format!("form={}&request={}", value("form"), value("request"));
        let to = there.submit("/sign-out", sent).await.onward();
        assert!(to.starts_with("/sign-in?request="), "{to}");
        let page = there.get(&to).await;
        for word in ["Robin", "You are signed in", SOMEONE_ELSE] {
            let read = without_tokens(&page.body);
            assert!(!read.contains(word), "{word}: {}", page.body);
        }
        assert!(page.body.contains(BY_PASSWORD), "{}", page.body);
        assert_eq!(robins.clone().get("/apps").await.onward(), "/sign-in");

        let typed = to.replace("/sign-in", "/sign-in/password");
        let sent = [("address", KIM), ("password", PASSWORD)];
        let next = there.fill_in(&typed, &sent).await.onward();
        assert!(next.starts_with(leads), "{next}");
        if leads == "/oauth/continue" {
            let done = there.get(&next).await;
            let back = done.header("location");
            assert!(
                back.starts_with("https://payroll.example.com/callback?code="),
                "{back}"
            );
        }
    }
}

/// "Sign in another way", on the way to a change of how they sign in, leads whoever has no passkey to what gets
/// them further: the next of two things of theirs.
#[tokio::test]
async fn whoever_has_no_passkey_is_offered_what_gets_them_to_a_change() {
    let place = Place::with_a_password().await;
    place.kim().await;
    let mut kim = place.server.browser();
    password(&mut kim, KIM, PASSWORD).await.onward();
    let to = kim.get("/ways-in/second-step").await.onward();
    assert_eq!(to, "/sign-in/code?then=second-step");
    let page = kim.get("/sign-in?then=second-step").await;
    let code = format!("href=\"{ISSUER}{to}\">{BY_CODE}</a>");
    let code = code.replace('&', "&amp;");
    assert_eq!(page.body.matches(BY_CODE).count(), 1, "{}", page.body);
    assert!(page.body.contains(&code), "{}", page.body);
    assert!(page.body.contains(NOT_ENOUGH_HERE), "{}", page.body);
    assert!(!page.body.contains("Use your passkey"), "{}", page.body);

    // What they showed is too old, so they begin with the password again.
    place
        .run("UPDATE session_proofs SET proven_at = now() - interval '1 hour'")
        .await;
    let to = kim.get("/ways-in/second-step").await.onward();
    assert_eq!(to, "/sign-in/password?then=second-step");
    let page = kim.get("/sign-in?then=second-step").await;
    assert!(
        page.body
            .contains(&format!("href=\"{ISSUER}{to}\">{BY_PASSWORD}</a>")),
        "{}",
        page.body
    );
    assert!(!page.body.contains(NOT_ENOUGH_HERE), "{}", page.body);

    // Somebody else presses the button here, where nothing but that change was asked for. It was not theirs, so
    // they begin at the sign-in page, and end where whoever signs in there does.
    let form = page.form_token();
    let to = kim
        .submit("/sign-out", format!("form={form}"))
        .await
        .onward();
    assert_eq!(to, "/sign-in?signed-out");
    let page = kim.get(&to).await;
    assert!(
        page.body.contains("You are signed out of Hallkeep."),
        "{}",
        page.body
    );
    let read = without_tokens(&page.body);
    assert!(!read.contains("Kim"), "{}", page.body);
    assert!(
        page.body
            .contains(&format!("href=\"{ISSUER}/sign-in/password\">{BY_PASSWORD}")),
        "{}",
        page.body
    );
    assert_eq!(password(&mut kim, ROBIN, PASSWORD).await.onward(), "/");
}

/// Which organization a sign-in is for, and what that one asks for, decide what the main button is for somebody
/// who has no passkey and whose password is not enough.
#[tokio::test]
async fn the_main_button_goes_by_the_organization_that_asks() {
    const GO: &str = "/console/_sign-in";
    const DIGITS: &str = "Type the digits of your app";
    let place = Place::with_a_password().await;
    place.kim().await;
    let app = place.payroll().await;
    let mut kim = place.server.browser();
    password(&mut kim, KIM, PASSWORD).await.onward();
    let to = asks_for_a_code(&mut kim, KIM).await;
    let digits = digits_in(&place.letter(KIM, 0).await);
    kim.fill_in(&to, &[("code", &digits)]).await.onward();
    // Both were shown, so by the code they are in where that is enough.
    let main_at = async |from: &str| {
        let mut kim = kim.clone();
        let to = kim.get(from).await.onward();
        let page = kim.get(&to).await;
        let (_, after) = page.body.split_once("class=\"b yes").unwrap();
        let (main, _) = after.split_once("</a>").unwrap();
        let (_, words) = main.split_once('>').unwrap();
        (words.to_owned(), page.body)
    };
    let shows = |what: &str| {
        format!(
            "DELETE FROM session_proofs WHERE method <> '{what}' AND person_id = md5('kim')::uuid"
        )
    };

    // One organization lets them in, and the other wants a passkey. What is said is of the other, whichever of
    // the two comes first.
    place
        .run(&format!(
            "INSERT INTO organizations (id, name, title) VALUES
                ('00000000-0000-7000-8000-000000000001', 'lakeside-vet', 'Lakeside Vet'),
                ('ffffffff-ffff-7fff-bfff-ffffffffffff', 'harbor', 'Harbor Books');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT gen_random_uuid(), id, md5('kim')::uuid, 'Kim Aziz', '{KIM}' FROM organizations
                WHERE name <> 'northwind-dental'"
        ))
        .await;
    let by_code = r#"{"methods":["email_code"],"second_step":false}"#;
    for wants in ["lakeside-vet", "harbor"] {
        place.rules(by_code).await;
        place
            .run(&format!(
                r#"UPDATE organizations SET rules = '{{"methods":["passkey"]}}' WHERE name = '{wants}'"#
            ))
            .await;
        assert_eq!(place.inside(&mut kim.clone()).await, "in");
        let (main, body) = main_at(GO).await;
        assert_eq!(main, "Make a passkey", "{wants}: {body}");
        assert!(
            body.contains("You can make one now, and then it opens."),
            "{body}"
        );
    }

    // An app that opens through either of two is for both, until one is chosen.
    place
        .run(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT a.organization_id, a.id, o.id FROM apps a, organizations o WHERE o.name = 'harbor';
            INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), m.organization_id, a.id, m.id
                FROM memberships m JOIN organizations o ON o.id = m.organization_id, apps a
                WHERE o.name = 'harbor'",
        )
        .await;
    place.rules(ONE_STEP).await;
    let (main, body) = main_at(&app).await;
    assert_eq!(main, BY_PASSWORD, "{body}");

    // They have a second step, showed a code alone, and a password is not taken: what is missing are the digits,
    // and not the code once more. The app opens through one organization again.
    place
        .run("DELETE FROM access USING organizations o WHERE organization_id = o.id AND name = 'harbor'")
        .await;
    let step = "INSERT INTO second_steps (id, person_id, kind, sealed, confirmed_at)
        VALUES (gen_random_uuid(), md5('kim')::uuid, 'totp', '\\x00', now())";
    place.run(step).await;
    place.run(&shows("email_code")).await;
    place
        .rules(r#"{"methods":["email_code"],"second_step":true}"#)
        .await;
    for from in [GO, &app] {
        let (main, body) = main_at(from).await;
        assert_eq!(main, DIGITS, "{from}: {body}");
    }
}

/// Whoever sits down at a machine that was left open makes themselves no way in: both buttons for whoever has no
/// passkey ask for the password again, and then for a code from their mail, however the page was reached.
#[tokio::test]
async fn an_open_machine_gives_nobody_a_way_in_of_their_own() {
    let place = Place::with_a_password().await;
    place.kim().await;
    let has = "SELECT (SELECT count(*) FROM passkeys WHERE person_id = md5('kim')::uuid)
        + (SELECT count(*) FROM second_steps
            WHERE person_id = md5('kim')::uuid AND confirmed_at IS NOT NULL)";
    for (rules, path, own) in [
        ("{}", "/ways-in/second-step", "second-step"),
        (r#"{"methods":["passkey"]}"#, "/passkeys/new", "passkey"),
    ] {
        place.rules(rules).await;
        let mut there = place.server.browser();
        password(&mut there, KIM, PASSWORD).await.onward();
        // They had shown all that such a change takes, and went away sixteen minutes ago, still signed in.
        place
            .run(
                "INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
                    SELECT gen_random_uuid(), id, person_id, 'email_code', now() FROM sessions
                    WHERE person_id = md5('kim')::uuid AND revoked_at IS NULL
                    ORDER BY created_at DESC LIMIT 1",
            )
            .await;
        let left_open = there.get(path).await;
        assert_eq!(left_open.status, 200, "{path}: {}", left_open.body);
        place
            .run("UPDATE session_proofs SET proven_at = now() - interval '16 minutes'")
            .await;
        let asks = there.get("/console/_sign-in").await.onward();
        let page = there.get(&asks).await;
        let button = format!("class=\"b yes\" href=\"{ISSUER}");
        let (_, to) = page.body.split_once(&button).unwrap();
        let to = to.split('"').next().unwrap().to_owned();
        assert!(to.starts_with(path), "{to}");
        let first = there.get(&to).await.onward();
        assert!(first.starts_with("/sign-in/password?request="), "{first}");
        assert!(first.ends_with(&format!("&then={own}")), "{first}");

        // The page of the change itself was left open too, and what is sent from it is right.
        let form = left_open.form_token();
        let refused = if own == "passkey" {
            let sent = json!({ "form": form, "data": { "name": "Phone" } });
            there.post("/passkeys/new/start", &sent).await
        } else {
            let id = between(&left_open.body, "name=\"id\" value=\"", "\"");
            let phone = Phone::with(between(&left_open.body, "<code class=\"secret\">", "<"));
            let sent = [("id", id), ("code", &phone.shows(0))];
            there.send_in(path, &form, &sent).await
        };
        assert_eq!(refused.status, 403, "{own}: {}", refused.body);
        assert!(
            refused.body.contains("Sign in again first"),
            "{own}: {}",
            refused.body
        );
        assert_eq!(place.value(has).await, "0");

        // With the password there is still the code.
        let sent = [("address", KIM), ("password", PASSWORD)];
        let next = there.fill_in(&first, &sent).await.onward();
        let next = there.get(&next).await.onward();
        assert!(next.starts_with("/sign-in/code?"), "{next}");
        assert_eq!(place.value(has).await, "0");
    }
}

/// The passkey after a password: what counts as shown, where it leads, and whose it is.
#[tokio::test]
async fn the_passkey_after_a_password_counts_once_it_is_shown() {
    let mut place = Place::with_a_password().await;
    place
        .run("UPDATE passwords SET changed_at = now() - interval '1 day'")
        .await;
    let proofs = "SELECT coalesce(string_agg(p.method, ',' ORDER BY p.method), 'none')
        FROM session_proofs p JOIN sessions s ON s.id = p.session_id WHERE s.revoked_at IS NULL
        AND s.id = (SELECT id FROM sessions ORDER BY created_at DESC, id DESC LIMIT 1)";
    let mut robin = place.server.browser();
    password(&mut robin, ROBIN, PASSWORD).await.onward();
    let first = robin.cookies[SESSION].clone();
    let before = robin.clone();
    assert_eq!(place.inside(&mut robin).await, "second_step_missing");
    let to = robin.get("/").await.onward();
    let asks = robin.get(&to).await.onward();

    // Going on without having shown anything.
    let back = asks.replace("/sign-in", "/console/_back");
    let mut sly = robin.clone();
    sly.get(&back).await.onward();
    assert_eq!(place.inside(&mut sly).await, "second_step_missing");
    assert_eq!(place.value(proofs).await, "password");

    // One that fails.
    place.passkey.spoil_signature = true;
    let failed = robin.sign_in(&asks, &mut place.passkey).await;
    assert_eq!(failed.status, 403, "{}", failed.body);
    assert_eq!(robin.cookies[SESSION], first);
    assert_eq!(place.inside(&mut robin).await, "second_step_missing");
    assert_eq!(place.value(proofs).await, "password");
    place.passkey.spoil_signature = false;

    // The right one.
    let shown = robin.sign_in(&asks, &mut place.passkey).await.onward();
    assert_ne!(robin.cookies[SESSION], first);
    assert_eq!(robin.get(&shown).await.onward(), "/console");
    assert_eq!(place.value(proofs).await, "passkey");
    assert_eq!(place.inside(&mut robin).await, "in");
    assert_eq!(robin.get("/").await.onward(), "/console");
    let mut old = before.clone();
    assert_ne!(place.inside(&mut old).await, "in");
    assert_eq!(old.get("/apps").await.onward(), "/sign-in");

    // With a page to go to.
    let mut robin = place.server.browser();
    password(&mut robin, ROBIN, PASSWORD).await.onward();
    let people = "/console/_sign-in?to=/console/northwind-dental/people";
    let asks = robin.get(people).await.onward();
    let shown = robin.sign_in(&asks, &mut place.passkey).await.onward();
    assert_eq!(
        robin.get(&shown).await.onward(),
        "/console/northwind-dental/people"
    );

    // Somebody else's passkey on the same page: nobody becomes two.
    place.kim().await;
    let mut kim = place.server.browser();
    password(&mut kim, KIM, PASSWORD).await.onward();
    let asks = kim.get("/console/_sign-in").await.onward();
    kim.sign_in(&asks, &mut place.passkey).await.onward();
    assert_eq!(place.value(proofs).await, "passkey");
    let whose = "SELECT name FROM people WHERE id = (SELECT person_id FROM sessions
        ORDER BY created_at DESC, id DESC LIMIT 1)";
    assert_eq!(place.value(whose).await, "Robin Vega");
}

#[tokio::test]
async fn a_recovery_link_and_a_second_step_bring_someone_back_once() {
    let mut place = Place::with_a_password().await;
    let (phone, codes) = second_step(&mut place.browser).await;
    let mut browser = place.server.browser();
    browser
        .fill_in("/recover", &[("address", ROBIN)])
        .await
        .onward();
    let letter = place.letter(ROBIN, 0).await;
    assert!(letter.contains("authenticator app"), "{letter}");
    let link = recovery_link_in(&letter);
    assert_eq!(browser.get(&altered(&link)).await.status, 404);
    let page = browser.get(&link).await;
    assert!(page.body.contains("One more thing, Robin Vega"));
    let form = page.form_token();
    let step = format!("{link}/second-step");
    let wrong = browser.send_in(&step, &form, &[("code", "000000")]).await;
    assert_eq!(wrong.status, 403);
    assert_eq!(place.why(&wrong).await, "second_step_wrong true");
    let right = browser
        .send_in(&step, &form, &[("code", &phone.shows(1))])
        .await;
    assert_eq!(right.onward(), link);

    // It counts in this browser alone.
    let mut other = place.server.browser();
    let page = other.get(&link).await;
    assert!(page.body.contains("One more thing"));
    let sent = [("password", "eight red kites here"), ("old", "remove")];
    let password_page = format!("{link}/password");
    let refused = other
        .send_in(&password_page, &page.form_token(), &sent)
        .await;
    assert_eq!(refused.status, 403, "{}", refused.body);

    // Nothing is assumed of what they had, and a password is held against the same rules.
    let page = browser.get(&password_page).await;
    let form = page.form_token();
    let page = browser.send_in(&password_page, &form, &sent[..1]).await;
    assert_eq!(page.status, 422);
    assert!(page.body.contains("Choose one of the two."));
    let common = [("password", "password1234"), ("old", "remove")];
    let page = browser.send_in(&password_page, &form, &common).await;
    assert_eq!(page.status, 422, "{}", page.body);

    let mut tries = JoinSet::new();
    for _ in 0..50 {
        let (mut browser, form) = (browser.clone(), form.clone());
        let path = password_page.clone();
        tries.spawn(async move {
            let done = browser.send_in(&path, &form, &sent).await;
            (done.status, browser)
        });
    }
    let done = tries.join_all().await;
    let mut won = done.into_iter().filter(|(status, _)| *status == 303);
    let (_, mut browser) = won.next().unwrap();
    assert!(won.next().is_none());
    assert_eq!(place.inside(&mut browser).await, "in");
    assert_eq!(browser.get(&link).await.status, 404);

    // What they had is gone, with its sessions, and they are told so by mail and on their pages.
    assert_eq!(place.browser.get("/apps").await.onward(), "/sign-in");
    let old = place
        .server
        .browser()
        .sign_in("/sign-in", &mut place.passkey)
        .await;
    assert_eq!(old.code(), "passkey_refused");
    let old = password(&mut place.server.browser(), ROBIN, PASSWORD).await;
    assert_eq!(old.status, 403);
    let letter = place.letter(ROBIN, 1).await;
    assert!(letter.contains("got back in as you"));
    let gone = "What you signed in with before does not work any more";
    assert!(letter.contains(gone), "{letter}");
    assert!(
        browser
            .get("/apps")
            .await
            .body
            .contains("Someone got back in as you on")
    );
    let ways = browser.get("/ways-in").await;
    let back = "Someone got back in as you on";
    assert!(ways.body.contains(back), "{}", ways.body);
    // The app was shown and stays. A code from before does not.
    let mut again = place.server.browser();
    let step = password(&mut again, ROBIN, "eight red kites here")
        .await
        .onward();
    assert!(step.starts_with("/sign-in/second-step/"), "{step}");
    let used = again.fill_in(&step, &[("code", &codes[3])]).await;
    assert_eq!(used.status, 403);
    let left = "SELECT string_agg(kind, ' ') FROM second_steps";
    assert_eq!(place.value(left).await, "totp");
}

/// What is seen of it on the person, and what is left of the link once it is stopped.
#[tokio::test]
async fn a_recovery_is_seen_while_it_is_under_way_and_can_be_stopped() {
    let mut place = Place::with_a_password().await;
    place.kim().await;
    let kim = place.value("SELECT md5('kim here')::uuid").await;
    let person = format!("/api/v1/organizations/northwind-dental/people/{kim}");
    let recovery = format!("{person}/recovery");
    let shown = place.browser.get(&person).await.json();
    assert_eq!(shown["recovery"], serde_json::Value::Null);
    // Whether it is theirs is for them to know.
    assert_eq!(shown.get("address_is_verified"), None, "{shown}");
    let started = place.browser.post(&recovery, &json!({})).await;
    assert_eq!(started.status, 200, "{}", started.body);
    let link = recovery_link_in(&place.letter(KIM, 0).await);
    let shown = place.browser.get(&person).await.json();
    assert_eq!(shown["recovery"]["by"]["name"], "Robin Vega", "{shown}");
    assert!(shown["recovery"]["until"].is_string());
    let mut browser = place.server.browser();
    assert_eq!(browser.get(&link).await.status, 200);

    let stopped = place.browser.delete(&recovery).await;
    assert_eq!(stopped.status, 200, "{}", stopped.body);
    let again = place.browser.delete(&recovery).await;
    assert_eq!((again.status, &again.body), (200, &stopped.body));
    let noted = "SELECT count(*) FROM audit_log WHERE kind = 'recovery_stopped'";
    assert_eq!(place.value(noted).await, "1");
    assert_eq!(browser.get(&link).await.status, 404);
    let shown = place.browser.get(&person).await.json();
    assert_eq!(shown["recovery"], serde_json::Value::Null);
    // It does not go out anew either.
    let waiting = "SELECT count(*) FROM jobs WHERE kind = 'send_recovery' AND done_at IS NULL";
    assert_eq!(place.value(waiting).await, "0");

    // An owner's key for helpers does not stop what is to bring the owner back.
    let here = "/api/v1/organizations/northwind-dental";
    let new = json!({ "agent": "helpdesk", "role": "helper" });
    let keys = format!("{here}/keys");
    let made = place.browser.post(&keys, &new).await.json();
    let robin = "SELECT id FROM memberships WHERE id <> md5('kim here')::uuid";
    let robin = place.value(robin).await;
    let http = reqwest::Client::new();
    for (whom, status) in [(robin, 403), (kim, 200)] {
        let url = format!("{}{here}/people/{whom}/recovery", place.server.base);
        let key = made["secret"].as_str().unwrap();
        let asked = http.delete(url).bearer_auth(key).send().await;
        assert_eq!(asked.unwrap().status(), status);
    }
}

/// An admin says that it is them, and never sees the link.
#[tokio::test]
async fn an_admin_starts_a_recovery_and_only_the_person_gets_the_link() {
    let mut place = Place::with_a_password().await;
    place.kim().await;
    let kim = place.value("SELECT md5('kim here')::uuid").await;
    let start = format!("/api/v1/organizations/northwind-dental/people/{kim}/recovery");
    let started = place.browser.post(&start, &json!({})).await;
    assert_eq!(started.status, 200, "{}", started.body);
    assert!(!started.body.contains("/recover/"), "{}", started.body);
    let link = recovery_link_in(&place.letter(KIM, 0).await);
    assert!(place.mail.letters().iter().all(|letter| letter.to == KIM));
    // Nor does anything keep it that somebody here can read.
    let log = place
        .browser
        .get("/api/v1/organizations/northwind-dental/audit-log")
        .await;
    let secret = link.rsplit('/').next().unwrap();
    assert!(
        log.body.contains("recovery_started") && !log.body.contains(secret),
        "{}",
        log.body
    );

    // The admin's word takes the place of the second thing.
    let mut browser = place.server.browser();
    let mut passkey = Passkey::new();
    let done = browser
        .make(&link, json!({ "old": "keep" }), &mut passkey)
        .await;
    assert_eq!(done.onward(), "/");
    assert_eq!(place.inside(&mut browser).await, "in");
    // Their password goes on working, as they chose.
    let old = password(&mut place.server.browser(), KIM, PASSWORD).await;
    assert_eq!(old.onward(), "/");

    // Kim may start none, least of all for the owner.
    let robin = "SELECT id FROM memberships WHERE id <> md5('kim here')::uuid";
    let robin = place.value(robin).await;
    let start = format!("/api/v1/organizations/northwind-dental/people/{robin}/recovery");
    assert_eq!(
        browser.post(&start, &json!({})).await.code(),
        "not_permitted"
    );
    place.run(KIM_IS_ADMIN).await;
    assert_eq!(
        browser.post(&start, &json!({})).await.code(),
        "role_above_own"
    );

    // Where no letter can go out, nobody is told that one is on its way.
    place.all_sent().await;
    place.server.restart_with(None);
    place.browser.base = place.server.base.clone();
    let start = format!("/api/v1/organizations/northwind-dental/people/{kim}/recovery");
    let started = place.browser.post(&start, &json!({})).await;
    assert_eq!(
        (started.status, started.code()),
        (409, "no_mail_server".to_owned())
    );
    let queued = "SELECT count(*) FROM jobs WHERE done_at IS NULL";
    assert_eq!(place.value(queued).await, "0");
}

/// What is no address asks for nothing, and nor does anybody where no mail is sent.
#[tokio::test]
async fn a_link_is_asked_for_with_an_address_and_where_mail_is_sent() {
    let mut place = Place::with_a_password().await;
    let asked = "SELECT count(*) FROM jobs WHERE kind = 'send_recovery'";
    let mut browser = place.server.browser();
    let page = browser.fill_in("/recover", &[("address", "robin")]).await;
    assert_eq!(page.status, 422, "{}", page.body);
    place.server.restart_with(None);
    let mut browser = place.server.browser();
    let page = browser.get("/recover").await;
    assert!(page.body.contains("sends no mail"), "{}", page.body);
    let token = browser.get("/sign-in").await.form_token();
    let sent = [("address", ROBIN)];
    let page = browser.send_in("/recover", &token, &sent).await;
    assert_eq!(page.status, 422, "{}", page.body);
    assert_eq!(place.value(asked).await, "0");
}

/// The page of a link offers a password only to whoever could sign in with one.
#[tokio::test]
async fn a_recovery_offers_a_password_where_one_is_taken_and_can_be_typed() {
    let place = Place::with_a_password().await;
    let link = link_in(&run(&place.server.database, &["recover-owner"]).1).unwrap();
    let keys = r#"{"methods":["passkey"],"second_step":false}"#;
    let nowhere = "UPDATE person_emails SET verified_at = NULL";
    for (rules, change, is_offered) in [
        (ONE_STEP, "", true),
        (keys, "", false),
        (ONE_STEP, nowhere, false),
    ] {
        place.rules(rules).await;
        place.run(change).await;
        let page = place.server.browser().get(&link).await;
        assert!(page.body.contains("Make your passkey"), "{}", page.body);
        let is_there = page.body.contains("Set a password instead");
        assert_eq!(is_there, is_offered, "{rules} {change}");
    }
}

#[tokio::test]
async fn a_recovery_link_that_ran_out_does_nothing() {
    let place = Place::with_a_password().await;
    let link = || link_in(&run(&place.server.database, &["recover-owner"]).1).unwrap();
    let link = link();
    let mut browser = place.server.browser();
    let form = browser.get(&link).await.form_token();
    place
        .run("UPDATE recovery_links SET expires_at = now() - interval '1 minute'")
        .await;
    let sent = [("password", "eight red kites here"), ("old", "remove")];
    let late = browser
        .send_in(&format!("{link}/password"), &form, &sent)
        .await;
    assert_eq!(late.status, 404, "{}", late.body);
    assert!(late.body.contains("Ask for a new one"));
    assert_eq!(place.value("SELECT count(*) FROM passkeys").await, "1");
}

#[tokio::test]
async fn the_last_way_in_stays_also_when_two_are_removed_at_once() {
    let mut place = Place::new().await;
    let mut second = Passkey::new();
    let name = json!({ "name": "Phone" });
    place
        .browser
        .make("/passkeys/new", name, &mut second)
        .await
        .onward();
    // Making one gave the browser another session, and each removal does so again.
    let form = place.browser.get("/ways-in").await.form_token();
    let ids = place
        .value("SELECT string_agg(id::text, ' ') FROM passkeys")
        .await;
    let mut tries = JoinSet::new();
    for id in ids.split(' ') {
        let (mut browser, form) = (place.browser.clone(), form.clone());
        let path = format!("/ways-in/passkeys/{id}/remove");
        tries.spawn(async move { browser.send_in(&path, &form, &[]).await });
    }
    let answers = tries.join_all().await;
    let mut told: Vec<_> = answers.iter().map(|page| page.status).collect();
    told.sort_unstable();
    assert_eq!(told, [303, 409]);
    let last = answers.iter().find(|page| page.status == 409).unwrap();
    assert!(last.body.contains("Add another way first"), "{}", last.body);
    assert!(last.body.contains("href=\"/ways-in\""), "{}", last.body);
    assert_eq!(place.value("SELECT count(*) FROM passkeys").await, "1");

    // Refusal R19: where everybody else has to come through the outside login, they read what to do for the others.
    let named = "UPDATE organizations SET rules = jsonb_build_object('methods', '[\"outside_login\"]'::jsonb,
        'owners_with_passkey', (SELECT jsonb_agg(id) FROM memberships))";
    place.server.database.run(named).await;
    let id = place.value("SELECT id FROM passkeys").await;
    let form = place.browser.get("/ways-in").await.form_token();
    let path = format!("/ways-in/passkeys/{id}/remove");
    let last = place.browser.send_in(&path, &form, &[]).await;
    assert_eq!(last.status, 409, "{}", last.body);
    for told in [
        "Add another passkey first",
        "name another owner",
        "href=\"/ways-in\"",
    ] {
        assert!(last.body.contains(told), "{told}: {}", last.body);
    }
    assert_eq!(place.value("SELECT count(*) FROM passkeys").await, "1");
}

/// Whoever loads a page again sends its form again.
#[tokio::test]
async fn codes_that_were_written_down_go_on_working_when_their_page_is_loaded_again() {
    let mut place = Place::with_a_password().await;
    let made = "SELECT string_agg(encode(code_hash, 'hex'), ' ' ORDER BY code_hash)
        FROM second_steps WHERE kind = 'recovery_code'";
    // The page that set the second step up.
    let page = place.browser.get("/ways-in/second-step").await;
    let id = between(&page.body, "name=\"id\" value=\"", "\"").to_owned();
    let phone = Phone::with(between(&page.body, "<code class=\"secret\">", "<"));
    let (form, digits) = (page.form_token(), phone.shows(0));
    let sent = [("id", id.as_str()), ("code", &digits)];
    let to = "/ways-in/second-step";
    let done = place.browser.send_in(to, &form, &sent).await;
    assert_eq!(done.status, 200, "{}", done.body);
    let first = place.value(made).await;
    let again = place.browser.send_in(to, &form, &sent).await;
    assert_eq!(again.status, 409, "{}", again.body);
    assert!(again.body.contains("Your recovery codes were shown"));
    assert!(!again.body.contains("<li><code>"));
    assert_eq!(place.value(made).await, first);

    // The button on the page that says so makes others, and so does the one among their ways in.
    let to = "/ways-in/recovery-codes";
    let (mut had, mut page) = (first, again);
    for _ in 0..2 {
        let replaces = between(&page.body, "name=\"replaces\" value=\"", "\"");
        let sent = [("replaces", replaces)];
        let done = place.browser.send_in(to, &form, &sent).await;
        assert_eq!(done.status, 200, "{}", done.body);
        assert_eq!(done.body.matches("<li><code>").count(), 10);
        let new = place.value(made).await;
        assert_ne!(new, had);
        for stale in [replaces, "", "x"] {
            let sent = [("replaces", stale)];
            let again = place.browser.send_in(to, &form, &sent).await;
            assert_eq!(again.status, 409, "{}", again.body);
            assert!(again.body.contains("Your recovery codes were shown"));
            assert_eq!(place.value(made).await, new);
        }
        had = new;
        page = place.browser.get("/ways-in").await;
    }
}

/// What does nothing for somebody is left out, and what they have is there all the same.
#[tokio::test]
async fn the_page_has_what_somebody_has_or_can_use() {
    let mut place = Place::with_a_password().await;
    second_step(&mut place.browser).await;
    let only = |method: &str| format!(r#"{{"methods":["passkey"{method}],"second_step":false}}"#);
    let (keys, codes) = (only(""), only(r#","email_code""#));
    for (rules, removed, password, step) in [
        (keys.as_str(), "", true, true),
        (&keys, "DELETE FROM second_steps", true, false),
        (ONE_STEP, "", true, true),
        (&codes, "DELETE FROM passwords", false, true),
        (ONE_STEP, "", true, true),
        (&keys, "", false, false),
    ] {
        place.rules(rules).await;
        place.run(removed).await;
        let page = place.browser.get("/ways-in").await;
        assert_eq!(page.status, 200, "{}", page.body);
        let has = |title: &str| page.body.contains(&format!("<h2>{title}</h2>"));
        let shown = (has("Password"), has("Second step"));
        assert_eq!(shown, (password, step), "{rules} {removed}");
        // Where a passkey does it alone, the page about a second step leads to one.
        let step = place.browser.get("/ways-in/second-step").await.body;
        assert!(step.contains("/passkeys/new\">add a passkey instead</a>"));
        assert!(!page.body.contains("role=\"status\""), "{}", page.body);
    }
    let no_keys = r#"{"methods":["password"],"second_step":true}"#;
    place.rules(no_keys).await;
    let step = place.browser.get("/ways-in/second-step").await;
    assert_eq!(step.status, 200, "{}", step.body);
    assert!(!step.body.contains("passkey"), "{}", step.body);
    // What was just done is said, and a name in the address that is none of these says nothing.
    let said = place.browser.get("/ways-in?said=password-set").await;
    // It takes the focus, so that a screen reader speaks it on a page that has just come.
    let works = "<p class=\"lede\" role=\"status\" tabindex=\"-1\" data-focus>\
        Your password works from now on.</p>";
    assert!(said.body.contains(works), "{}", said.body);
    let said = place.browser.get("/ways-in?said=anything").await;
    assert!(!said.body.contains("role=\"status\""), "{}", said.body);
}

/// What each organization takes, and what one would ask for, is there before anything is removed.
#[tokio::test]
async fn where_organizations_differ_the_page_says_how() {
    let mut place = Place::with_a_password().await;
    second_step(&mut place.browser).await;
    let page = place.browser.get("/ways-in").await;
    for said in ["aken by", "then asks you"] {
        assert!(!page.body.contains(said), "{}", page.body);
    }
    place
        .run(
            r#"INSERT INTO organizations (id, name, title, rules) VALUES (md5('vet')::uuid,
                'lakeside-vet', 'Lakeside Vet', '{"methods":["passkey"],"second_step":false}');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT gen_random_uuid(), md5('vet')::uuid, person_id, name, address
                FROM memberships"#,
        )
        .await;
    let page = place.browser.get("/ways-in").await;
    let title = place
        .value("SELECT title FROM organizations WHERE name = 'northwind-dental'")
        .await;
    let taken = format!("Taken by {title}, but not by Lakeside Vet.");
    assert_eq!(page.body.matches(&taken).count(), 1, "{}", page.body);
    let asks = "Lakeside Vet then asks you to set up a passkey before it lets you in.";
    assert_eq!(page.body.matches("then asks you").count(), 1);
    assert!(page.body.contains(asks), "{}", page.body);
}

/// Their name is what others would try first. Nobody else's is refused for it.
#[tokio::test]
async fn nobody_sets_a_password_that_is_little_more_than_their_name() {
    let mut place = Place::with_a_password().await;
    for (new, status) in [("RobinVega2027", 422), ("SamirKhan2027", 303)] {
        let set = [("password", new)];
        let page = place.browser.fill_in("/ways-in/password", &set).await;
        assert_eq!(page.status, status, "{new} {}", page.body);
        let is_said = page.body.contains("little more than your name");
        assert_eq!(is_said, status == 422, "{new}");
    }
}

/// They have lost something before, and what they show from then on is added to their session.
#[tokio::test]
async fn whoever_lost_something_shows_more_as_anybody_does() {
    let mut place = Place::with_a_password().await;
    let (_, codes) = second_step(&mut place.browser).await;
    let shown = async |place: &Place| {
        let methods = "SELECT string_agg(method, ' ' ORDER BY p.id)
            FROM session_proofs p JOIN sessions s ON s.id = p.session_id
            WHERE s.id = (SELECT id FROM sessions WHERE revoked_at IS NULL
                ORDER BY created_at DESC, id DESC LIMIT 1)";
        place.value(methods).await
    };
    let mut browser = place.server.browser();
    browser.sign_in("/sign-in", &mut place.passkey).await;
    assert_eq!(shown(&place).await, "passkey");
    let more = browser
        .fill_in("/sign-in/second-step", &[("code", &codes[0])])
        .await;
    assert_eq!(more.onward(), "/");
    assert_eq!(shown(&place).await, "passkey recovery_code");
    let last = "SELECT coalesce(passkey_id, id)
            = (SELECT id FROM passkeys ORDER BY created_at DESC LIMIT 1)
        FROM session_proofs ORDER BY proven_at DESC LIMIT 1";
    assert_eq!(place.value(last).await, "false");
    let name = json!({ "name": "Another" });
    let made = browser
        .make("/passkeys/new", name, &mut Passkey::new())
        .await;
    assert_eq!(made.onward(), "/ways-in?said=passkey-added");
    assert_eq!(place.value(last).await, "true");
}

#[tokio::test]
async fn an_address_is_shown_by_a_code_in_ones_own_browser() {
    let mut place = Place::new().await;
    // Nobody signs in with an address that was not shown to be theirs.
    let page = place.browser.get("/ways-in/password").await;
    assert_eq!(page.status, 409);
    assert!(page.body.contains("First show that your address is yours"));
    let page = place.browser.get("/ways-in").await;
    assert!(
        page.body
            .contains("Until a code has shown that it is yours")
    );
    let id = place.value("SELECT id FROM person_emails").await;
    let path = format!("/ways-in/addresses/{id}");
    let sent = place.browser.send_in(&path, &page.form_token(), &[]).await;
    let to = sent.onward();
    let digits = digits_in(&place.letter(ROBIN, 0).await);
    // It signs nobody in.
    let as_sign_in = to.replace("/ways-in/codes/", "/sign-in/code/");
    let typed = [("code", digits.as_str())];
    let refused = place.browser.fill_in(&as_sign_in, &typed).await;
    assert_eq!(refused.status, 403);
    let refused = place.browser.fill_in(&to, &[("code", "")]).await;
    assert_eq!(refused.status, 403);
    let done = place.browser.fill_in(&to, &typed).await;
    assert_eq!(done.onward(), "/ways-in?said=address-shown");
    assert_eq!(
        place
            .value("SELECT count(verified_at) FROM person_emails")
            .await,
        "1"
    );
    assert_eq!(place.browser.get("/ways-in/password").await.status, 200);
}

/// Refusal R22: whoever finds an open browser makes themselves no way in.
#[tokio::test]
async fn how_one_signs_in_is_changed_only_right_after_signing_in() {
    let mut place = Place::with_a_password().await;
    let page = place.browser.get("/ways-in").await;
    let form = page.form_token();
    place
        .run("UPDATE session_proofs SET proven_at = now() - interval '16 minutes'")
        .await;
    let id = place.value("SELECT id FROM passkeys").await;
    let nobody = "00000000-0000-7000-8000-000000000000";
    for path in [
        format!("/ways-in/passkeys/{id}/name"),
        format!("/ways-in/passkeys/{id}/remove"),
        "/ways-in/password".to_owned(),
        "/ways-in/password/remove".to_owned(),
        "/ways-in/second-step/remove".to_owned(),
        "/ways-in/recovery-codes".to_owned(),
        format!("/ways-in/codes/{nobody}"),
        "/ways-in/second-step".to_owned(),
    ] {
        let sent = [
            ("id", nobody),
            ("name", "Mine"),
            ("password", "eight red kites here"),
            ("code", "1"),
        ];
        let page = place.browser.send_in(&path, &form, &sent).await;
        assert_eq!(page.status, 403, "{path}: {}", page.body);
        assert!(
            page.body.contains("sign-in from the last few minutes"),
            "{path}"
        );
        assert!(page.body.contains("href=\"/ways-in\""), "{path}");
        assert!(!page.body.contains("Load the page again"), "{path}");
    }
    // The page of their apps leads to this one too, so whoever presses its button is asked to sign in.
    let path = format!("/ways-in/addresses/{nobody}");
    let sent = place.browser.send_in(&path, &form, &[]).await;
    assert_eq!(sent.onward(), "/sign-in?then=ways-in");
    for (path, then) in [
        ("/ways-in", "ways-in"),
        ("/passkeys/new", "passkey"),
        ("/ways-in/password", "password"),
        ("/ways-in/second-step", "second-step"),
    ] {
        let to = place.browser.get(path).await.onward();
        assert_eq!(to, format!("/sign-in?then={then}"));
        let back = place.browser.clone().sign_in(&to, &mut place.passkey).await;
        assert_eq!(back.onward(), path);
    }
}

/// Every form there is about the ways in, sent by another site, and with the token of another browser or
/// none. And no page of theirs is kept or framed (refusal R8).
#[tokio::test]
async fn no_form_about_a_way_in_is_taken_from_elsewhere() {
    let mut place = Place::with_a_password().await;
    let id = place.value("SELECT id FROM passkeys").await;
    let email = place.value("SELECT id FROM person_emails").await;
    let link = link_in(&run(&place.server.database, &["recover-owner"]).1).unwrap();
    let nobody = "00000000-0000-7000-8000-000000000000";
    let form = place.browser.get("/ways-in").await.form_token();
    let others = place.server.browser().get("/sign-in").await.form_token();
    let filled_in = format!(
        "address={ROBIN}&password=eight+red+kites+here&old=remove&name=Mine&id={nobody}&code=000000&session={nobody}"
    );
    let before = "SELECT concat(max(hash), max(name), count(*)) FROM passwords, passkeys";
    let had = place.value(before).await;
    for path in [
        "/sign-in/password".to_owned(),
        "/sign-in/code".to_owned(),
        format!("/sign-in/code/{nobody}"),
        "/sign-in/second-step".to_owned(),
        format!("/sign-in/second-step/{nobody}"),
        "/recover".to_owned(),
        format!("{link}/second-step"),
        format!("{link}/password"),
        format!("/ways-in/passkeys/{id}/name"),
        format!("/ways-in/passkeys/{id}/remove"),
        "/ways-in/password".to_owned(),
        "/ways-in/password/remove".to_owned(),
        "/ways-in/second-step".to_owned(),
        "/ways-in/second-step/remove".to_owned(),
        "/ways-in/recovery-codes".to_owned(),
        "/ways-in/sessions/end".to_owned(),
        "/ways-in/sessions/end-others".to_owned(),
        format!("/ways-in/addresses/{email}"),
        format!("/ways-in/codes/{nobody}"),
    ] {
        let body = |token: &str| format!("form={token}&{filled_in}");
        let mut elsewhere = place.browser.clone().with("origin", "https://evil.example");
        let page = elsewhere.submit(&path, body(&form)).await;
        assert_eq!(page.status, 403, "{path}: {}", page.body);
        assert!(page.body.contains("This did not come from Hallkeep"));
        for token in ["", others.as_str()] {
            let page = place.browser.submit(&path, body(token)).await;
            assert_eq!(page.status, 403, "{path}: {}", page.body);
            assert!(page.body.contains("out of date"), "{path}: {}", page.body);
            assert_eq!(page.header("cache-control"), "no-store");
            assert_eq!(page.header("x-frame-options"), "DENY");
        }
    }
    assert_eq!(place.value(before).await, had);
    assert_eq!(place.value("SELECT count(*) FROM email_codes").await, "0");
}

/// What somebody only set up is not what they signed in with, whatever it lets them do from then on.
#[tokio::test]
async fn the_page_says_what_somebody_signed_in_with_and_not_what_they_set_up_since() {
    let mut place = Place::with_a_password().await;
    let says = async |browser: &mut Browser, by: &str| {
        let page = browser.get("/ways-in").await;
        let said = between(&page.body, ">Signed in with ", " on ");
        assert_eq!(said, by, "{}", page.body);
    };
    // Whoever set Hallkeep up came in by making their passkey.
    says(&mut place.browser, "a passkey").await;

    let mut there = place.server.browser();
    there.sign_in("/sign-in", &mut place.passkey).await;
    says(&mut there, "a passkey").await;
    for typed in ["seven red kites", "eight green boats"] {
        let typed = [("password", typed)];
        let done = there.fill_in("/ways-in/password", &typed).await;
        assert_eq!(done.onward(), "/ways-in?said=password-set");
        says(&mut there, "a passkey").await;
    }

    // The other way around. Then the password is another one, so what they came in with is gone from what
    // was proven, and the oldest that is left is the passkey they made.
    place.rules(ONE_STEP).await;
    let mut there = place.server.browser();
    let typed = password(&mut there, ROBIN, "eight green boats").await;
    assert_eq!(typed.onward(), "/");
    says(&mut there, "your password").await;
    let mut phone = Passkey::new();
    let made = json!({ "name": "Phone" });
    there.make("/passkeys/new", made, &mut phone).await;
    says(&mut there, "your password").await;
    let set = [("password", "nine blue herons")];
    let done = there.fill_in("/ways-in/password", &set).await;
    assert_eq!(done.onward(), "/ways-in?said=password-set");
    says(&mut there, "your password").await;

    // One that an earlier version began has nothing written down, so it says only when: by the oldest there
    // is, the session itself or what was proven.
    let forgets = "UPDATE sessions SET opened_by = NULL, opened_at = NULL,
        created_at = created_at - interval '5 minutes'";
    place.run(forgets).await;
    let of = "FROM sessions ORDER BY id DESC LIMIT 1";
    let form = "'YYYY-MM-DD\"T\"HH24:MI\"Z\"'";
    let began = format!("SELECT to_char(created_at AT TIME ZONE 'UTC', {form}) {of}");
    let says_when = async |browser: &mut Browser, at: String| {
        let page = browser.get("/ways-in").await;
        assert!(!page.body.contains("Signed in with"), "{}", page.body);
        let said = between(&page.body, ">Signed in on <time datetime=\"", "\"");
        assert_eq!(said, at, "{}", page.body);
    };
    says_when(&mut there, place.value(&began).await).await;
    place
        .run("UPDATE session_proofs SET proven_at = proven_at - interval '9 minutes'")
        .await;
    let proven = format!(
        "SELECT to_char(min(proven_at) AT TIME ZONE 'UTC', {form}) FROM session_proofs
        WHERE session_id = (SELECT id {of})"
    );
    says_when(&mut there, place.value(&proven).await).await;
    there
        .sign_in("/sign-in?then=ways-in", &mut place.passkey)
        .await;
    says(&mut there, "a passkey").await;
}

/// Where someone is signed in is on their own page, with the two ways to end it. Another person's
/// session is not there for them, whatever they send.
#[tokio::test]
async fn a_person_signs_out_their_other_browsers_from_their_page() {
    let mut place = Place::with_a_password().await;
    place.kim().await;
    let mut kims = place.server.browser();
    password(&mut kims, KIM, PASSWORD).await.onward();
    let newest = "SELECT max(id::text) FROM sessions";
    let kims_session = place.value(newest).await;
    let mut laptop = place.server.browser();
    password(&mut laptop, ROBIN, PASSWORD).await.onward();
    let mut phone = place.server.browser();
    password(&mut phone, ROBIN, PASSWORD).await.onward();
    let phones_session = place.value(newest).await;

    let page = place.browser.get("/ways-in").await;
    assert!(
        page.body.contains("Where you are signed in"),
        "{}",
        page.body
    );
    assert_eq!(page.body.matches("This browser").count(), 1);
    assert_eq!(page.body.matches("Another sign-in").count(), 2);
    assert!(page.body.contains("Signed in with your password on "));
    assert!(!page.body.contains(&kims_session));
    let form = page.form_token();
    let end = |id: &str| format!("form={form}&session={id}");

    // As one that is not there.
    for id in [&kims_session, "00000000-0000-7000-8000-000000000000"] {
        let page = place.browser.submit("/ways-in/sessions/end", end(id)).await;
        assert_eq!(page.onward(), "/ways-in");
    }
    assert_eq!(kims.get("/apps").await.status, 200);

    let done = place
        .browser
        .submit("/ways-in/sessions/end", end(&phones_session));
    assert_eq!(done.await.onward(), "/ways-in?said=signed-out-there");
    assert_ne!(phone.get("/apps").await.status, 200);
    assert_eq!(laptop.get("/apps").await.status, 200);

    let all = format!("form={form}");
    let done = place
        .browser
        .submit("/ways-in/sessions/end-others", all.clone());
    assert_eq!(done.await.onward(), "/ways-in?said=signed-out-elsewhere");
    assert_ne!(laptop.get("/apps").await.status, 200);
    assert_eq!(kims.get("/apps").await.status, 200);
    let page = place.browser.get("/ways-in").await;
    assert!(!page.body.contains("Another sign-in"), "{}", page.body);
    assert!(!page.body.contains("Sign out everywhere else"));

    // Whoever finds a browser left open later signs nobody out from it.
    password(&mut laptop, ROBIN, PASSWORD).await.onward();
    place
        .run("UPDATE session_proofs SET proven_at = now() - interval '1 hour'")
        .await;
    let page = place
        .browser
        .submit("/ways-in/sessions/end-others", all)
        .await;
    assert!(page.body.contains("Sign in again first"), "{}", page.body);
    assert_eq!(laptop.get("/apps").await.status, 200);
}

/// Refusal R25: guessing gets slow, and whoever guesses is in nobody's way but their own.
#[tokio::test]
async fn whoever_guesses_is_held_back_and_nobody_else() {
    let mut place = Place::with_a_password().await;
    place.kim().await;
    let mut known = place.server.browser();
    password(&mut known, ROBIN, PASSWORD).await.onward();
    let mut stranger = place.server.browser();
    for _ in 0..10 {
        let page = password(&mut stranger, ROBIN, "not their password").await;
        assert_eq!(page.status, 403);
    }
    // Written another way it is the same address, and another browser is the same network.
    for address in [ROBIN, "Robin@Example.com"] {
        let page = password(&mut place.server.browser(), address, PASSWORD).await;
        assert_eq!(page.status, 429, "{}", page.body);
        assert!(page.headers.contains_key("retry-after"));
    }
    // Robin has a browser that is known, and a passkey, and Kim is another person.
    assert_eq!(password(&mut known, ROBIN, PASSWORD).await.onward(), "/");
    let mut robin = place.server.browser();
    robin.sign_in("/sign-in", &mut place.passkey).await.onward();
    let kim = password(&mut place.server.browser(), KIM, PASSWORD).await;
    assert_eq!(kim.onward(), "/");
}

/// Refusal R25. Beginning again gives nobody new tries at the six digits.
#[tokio::test]
async fn tries_at_a_second_step_are_counted_over_every_beginning() {
    let mut place = Place::with_a_password().await;
    let (phone, _) = second_step(&mut place.browser).await;
    let mut seen = Vec::new();
    for _ in 0..4 {
        let mut thief = place.server.browser();
        let step = password(&mut thief, ROBIN, PASSWORD).await.onward();
        for _ in 0..3 {
            let page = thief.fill_in(&step, &[("code", "000000")]).await;
            seen.push(page.status);
        }
    }
    assert_eq!(seen, [[403; 10].as_slice(), &[429; 2]].concat());
    let mut thief = place.server.browser();
    let step = password(&mut thief, ROBIN, PASSWORD).await.onward();
    let right = thief.fill_in(&step, &[("code", &phone.shows(1))]).await;
    assert_eq!(right.status, 429);
    assert!(!thief.cookies.contains_key(SESSION));
}

/// What was typed or sent stands in no log, and in the database only as something that does not tell it.
#[tokio::test]
async fn no_secret_is_written_down() {
    let mut place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let (_, codes) = second_step(&mut place.browser).await;
    let mut browser = place.server.browser();
    password(&mut browser, ROBIN, "a wrong green boat").await;
    let step = password(&mut browser, ROBIN, PASSWORD).await.onward();
    browser.fill_in(&step, &[("code", "918273")]).await;
    asks_for_a_code(&mut browser, ROBIN).await;
    let digits = digits_in(&place.letter(ROBIN, 0).await);
    browser.fill_in("/recover", &[("address", ROBIN)]).await;
    let link = recovery_link_in(&place.letter(ROBIN, 1).await);
    browser.get(&link).await;
    place.all_sent().await;

    let log = place.server.logged().await;
    let mut kept = String::new();
    for table in [
        "audit_log",
        "email_codes",
        "first_steps",
        "jobs",
        "passwords",
        "recovery_links",
        "second_steps",
        "tries",
    ] {
        let rows = format!("SELECT coalesce(string_agg(t::text, ' '), '') FROM {table} t");
        kept.push_str(&place.value(&rows).await);
    }
    let token = link.rsplit('/').next().unwrap();
    for secret in [PASSWORD, "a wrong green boat", token, &codes[0], &codes[9]] {
        assert!(!log.contains(secret) && !kept.contains(secret), "{secret}");
    }
    // Six digits can be part of a time or an id, so only as a word.
    for secret in ["918273", digits.as_str()] {
        for text in [&log, &kept] {
            let mut words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '.');
            assert!(!words.any(|word| word == secret), "{secret}");
        }
    }
}

/// Someone who knew the password from before a recovery is in, and halfway to a second step.
#[tokio::test]
async fn an_old_password_sets_up_no_second_step_after_a_recovery() {
    let mut place = Place::with_a_password().await;
    place.kim().await;
    place.rules(TWO_STEPS).await;
    let mut thief = place.server.browser();
    let landed = password(&mut thief, KIM, PASSWORD).await.onward();
    assert_eq!(landed, "/");
    let asked = thief.get("/ways-in/second-step").await.onward();
    assert_eq!(asked, "/sign-in/code?then=second-step");
    let kim = place.value("SELECT md5('kim here')::uuid").await;
    let start = format!("/api/v1/organizations/northwind-dental/people/{kim}/recovery");
    assert_eq!(place.browser.post(&start, &json!({})).await.status, 200);
    let link = recovery_link_in(&place.letter(KIM, 0).await);
    place.all_sent().await;
    let mut own = place.server.browser();
    let page = own.get(&format!("{link}/password")).await;
    assert!(page.body.contains("The password you had stops working"));
    let sent = [("password", "eight red kites here"), ("old", "keep")];
    let done = own.fill_in(&format!("{link}/password"), &sent).await;
    assert_eq!(done.onward(), "/");
    let letter = place.letter(KIM, 1).await;
    assert!(
        letter.contains("The password you had before does not work any more"),
        "{letter}"
    );
    assert!(letter.contains("sign in at Northwind Dental. "), "{letter}");
    // They are signed out, and the new password being new is nothing to them.
    for path in ["/ways-in/second-step", "/ways-in", "/apps"] {
        let to = thief.get(path).await.onward();
        assert!(to.starts_with("/sign-in"), "{path}: {to}");
    }
    assert_eq!(place.inside(&mut thief).await, "sign_in_missing");
    // Kim goes on with it.
    second_step(&mut own).await;
    assert_eq!(place.inside(&mut own).await, "in");
}

/// Two who know a password and read the mailbox both begin to set up a second step.
#[tokio::test]
async fn a_key_that_someone_else_saw_is_not_shown_again() {
    let place = Place::with_a_password().await;
    place.kim().await;
    place.rules(TWO_STEPS).await;
    let (mut kim, mut thief) = (place.server.browser(), place.server.browser());
    for (at, browser) in [&mut thief, &mut kim].into_iter().enumerate() {
        password(browser, KIM, PASSWORD).await.onward();
        let page = asks_for_a_code(browser, KIM).await;
        let digits = digits_in(&place.letter(KIM, at).await);
        browser.fill_in(&page, &[("code", &digits)]).await.onward();
    }
    let page = thief.get("/ways-in/second-step").await;
    let key = |page: &Page| between(&page.body, "<code class=\"secret\">", "<").to_owned();
    let id = |page: &Page| between(&page.body, "name=\"id\" value=\"", "\"").to_owned();
    let (seen, seen_id) = (key(&page), id(&page));
    let own = kim.get("/ways-in/second-step").await;
    assert_ne!(key(&own), seen);
    // Nor does it count where it was not begun, though its digits are right.
    let digits = Phone::with(&seen).shows(0);
    let sent = [("id", seen_id.as_str()), ("code", digits.as_str())];
    let form = own.form_token();
    let refused = kim.send_in("/ways-in/second-step", &form, &sent).await;
    assert_eq!(refused.status, 409, "{}", refused.body);
    // Whoever sees the same page again finds the same key there.
    assert_eq!(key(&thief.get("/ways-in/second-step").await), seen);

    let set = [("password", "eight red kites here")];
    kim.fill_in("/ways-in/password", &set).await.onward();
    assert_eq!(thief.get("/apps").await.onward(), "/sign-in");
    let (phone, _) = second_step(&mut kim).await;
    let mut back = place.server.browser();
    back.fill_in("/recover", &[("address", KIM)]).await.onward();
    let link = recovery_link_in(&place.letter(KIM, 2).await);
    place.all_sent().await;
    let form = back.get(&link).await.form_token();
    let step = format!("{link}/second-step");
    for (phone, status) in [(&Phone::with(&seen), 403), (&phone, 303)] {
        let digits = [("code", phone.shows(1))];
        let digits = digits.each_ref().map(|(name, code)| (*name, code.as_str()));
        let page = back.send_in(&step, &form, &digits).await;
        assert_eq!(page.status, status, "{}", page.body);
    }
}

/// An admin's word says that someone else knows the person. From a browser that was left open, or with
/// a key that they made, it would be their own.
#[tokio::test]
async fn nobody_vouches_for_themselves() {
    let mut place = Place::with_a_password().await;
    place.kim().await;
    place.run(KIM_IS_ADMIN).await;
    place.rules(TWO_STEPS).await;
    let mut kim = place.server.browser();
    password(&mut kim, KIM, PASSWORD).await.onward();
    let page = asks_for_a_code(&mut kim, KIM).await;
    let digits = digits_in(&place.letter(KIM, 0).await);
    kim.fill_in(&page, &[("code", &digits)]).await.onward();
    second_step(&mut kim).await;
    place
        .run(
            "UPDATE session_proofs SET proven_at = now() - interval '5 hours'
            WHERE person_id = md5('kim')::uuid",
        )
        .await;
    let to = kim.get("/ways-in").await.onward();
    assert!(to.starts_with("/sign-in"), "{to}");

    let here = "/api/v1/organizations/northwind-dental";
    let id = place.value("SELECT md5('kim here')::uuid").await;
    let start = format!("{here}/people/{id}/recovery");
    let refused = kim.post(&start, &json!({})).await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (403, "own_recovery")
    );
    assert!(
        refused.body.contains("Ask another admin"),
        "{}",
        refused.body
    );
    // Nor with a key they made, or with one that such a key made. A key takes a sign-in from now, and here
    // agents wait for nobody, so that it is this that refuses them.
    place
        .run(
            "UPDATE session_proofs SET proven_at = now();
            UPDATE organizations SET agents_need_approval = false",
        )
        .await;
    let http = reqwest::Client::new();
    let mut by = None::<String>;
    for agent in ["first", "second"] {
        let new = json!({ "agent": agent, "role": "admin" });
        let made = match &by {
            None => kim.post(&format!("{here}/keys"), &new).await.json(),
            Some(key) => {
                let url = format!("{}{here}/keys", place.server.base);
                let asked = http.post(url).bearer_auth(key).json(&new).send().await;
                asked.unwrap().json().await.unwrap()
            }
        };
        let key = made["secret"].as_str().unwrap().to_owned();
        let url = format!("{}{start}", place.server.base);
        let asked = http
            .post(url)
            .bearer_auth(&key)
            .json(&json!({}))
            .send()
            .await;
        let refused: serde_json::Value = asked.unwrap().json().await.unwrap();
        assert_eq!(refused["code"], "own_recovery", "{refused}");
        by = Some(key);
    }
    let started = "SELECT count(*) FROM audit_log WHERE kind = 'recovery_started'";
    assert_eq!(place.value(started).await, "0");
    // Another admin's is another's word, and so is that of a key of theirs.
    assert_eq!(place.browser.post(&start, &json!({})).await.status, 200);
    let new = json!({ "agent": "third", "role": "admin" });
    let made = place
        .browser
        .post(&format!("{here}/keys"), &new)
        .await
        .json();
    let url = format!("{}{start}", place.server.base);
    let key = made["secret"].as_str().unwrap();
    let asked = http
        .post(url)
        .bearer_auth(key)
        .json(&json!({}))
        .send()
        .await;
    assert_eq!(asked.unwrap().status(), 200);
}

/// A code by mail is a way in, but not where no mail is sent.
#[tokio::test]
async fn without_mail_a_code_is_not_the_way_in_that_is_left() {
    let mut place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let page = place.server.browser().get("/sign-in").await;
    assert!(page.body.contains(BY_CODE), "{}", page.body);
    place.server.restart_with(None);
    let page = place.server.browser().get("/sign-in").await;
    assert!(!page.body.contains(BY_CODE), "{}", page.body);
    place.browser.base = place.server.base.clone();
    let id = place.value("SELECT id FROM passkeys").await;
    let form = place.browser.get("/ways-in").await.form_token();
    let path = format!("/ways-in/passkeys/{id}/remove");
    let removed = place.browser.send_in(&path, &form, &[]).await;
    assert_eq!(removed.onward(), "/ways-in?said=passkey-removed");
    let path = "/ways-in/password/remove";
    let last = place.browser.send_in(path, &form, &[]).await;
    assert_eq!(last.status, 409, "{}", last.body);
    assert!(last.body.contains("Add another way first"));
    assert_eq!(place.value("SELECT count(*) FROM passwords").await, "1");
}

/// A letter can be read the moment that the mail server has it.
#[tokio::test]
async fn a_link_is_there_before_its_letter_and_counts_after_it() {
    let place = Place::with_a_password().await;
    place.mail.answer(Answers {
        letter: "451 try later",
        ..Answers::default()
    });
    let mut browser = place.server.browser();
    browser
        .fill_in("/recover", &[("address", ROBIN)])
        .await
        .onward();
    let links = "SELECT count(*) > 0 FROM recovery_links";
    for _ in 0..500 {
        if place.value(links).await == "true" {
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(place.value(links).await, "true");
    let sent = "SELECT count(sent_at) FROM recovery_links";
    assert_eq!(place.value(sent).await, "0");
    place.mail.answer(Answers::default());
    browser
        .fill_in("/recover", &[("address", ROBIN)])
        .await
        .onward();
    let link = recovery_link_in(&place.letter(ROBIN, 0).await);
    assert_eq!(browser.get(&link).await.status, 200);
    for _ in 0..500 {
        if place.value(sent).await != "0" {
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("nobody noted that it was sent");
}

/// The mail server hung up when it had the letter, so it may be there. It is sent again hours later, and by
/// then a code is over.
#[tokio::test]
async fn what_may_have_been_sent_counts_and_nothing_goes_when_it_is_over() {
    let place = Place::with_a_password().await;
    place.mail.answer(Answers {
        letter: HANGS_UP,
        ..Answers::default()
    });
    let mut browser = place.server.browser();
    let asked = [("address", ROBIN)];
    browser.fill_in("/recover", &asked).await.onward();
    asks_for_a_code(&mut browser, ROBIN).await;
    let unsure = "SELECT count(*) FROM jobs WHERE unsure = 1 AND done_at IS NULL";
    for _ in 0..1000 {
        if place.value(unsure).await == "2" {
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(place.value(unsure).await, "2");
    assert_eq!(place.mail.given(), 2);
    let sent = "SELECT count(sent_at) FROM recovery_links";
    assert_eq!(place.value(sent).await, "1");

    place.mail.answer(Answers::default());
    place
        .run(
            "UPDATE recovery_links SET created_at = created_at - interval '2 hours',
                expires_at = expires_at - interval '2 hours';
            UPDATE email_codes SET created_at = created_at - interval '2 hours',
                expires_at = expires_at - interval '2 hours';
            UPDATE jobs SET next_at = now() WHERE done_at IS NULL",
        )
        .await;
    let link = recovery_link_in(&place.letter(ROBIN, 0).await);
    assert_eq!(browser.get(&link).await.status, 200);
    place.all_sent().await;
    assert_eq!(place.mail.letters().len(), 1);
}

/// How sure one can be that two rows of numbers differ, in standard deviations (Mann and Whitney).
/// It looks at the order alone, so one slow moment of the machine weighs little.
fn differ(a: &[f64], b: &[f64]) -> f64 {
    let wins: f64 = a
        .iter()
        .flat_map(|a| {
            b.iter().map(move |b| {
                if a > b {
                    1.0
                } else if a < b {
                    0.0
                } else {
                    0.5
                }
            })
        })
        .sum();
    let count = f64::from(u32::try_from(a.len()).unwrap());
    let middle = count * count / 2.0;
    let spread = (count * count * (2.0 * count + 1.0) / 12.0).sqrt();
    ((wins - middle) / spread).abs()
}

/// Or the test below could pass by seeing nothing.
#[test]
fn a_millisecond_among_two_that_are_scattered_would_be_seen() {
    let took = |more: f64| -> Vec<f64> {
        let scattered = (0..100_u32).map(|n| f64::from(n * 37 % 100) / 50_000.0);
        scattered.map(|time| 0.002 + time + more).collect()
    };
    assert!(differ(&took(0.0), &took(0.0)) < 0.1);
    assert!(differ(&took(0.0), &took(0.001)) > 4.0);
}

/// Known, and twice not. Were the two that nobody has as far apart as the first from them, the machine
/// was measured and not the program.
const WHO: [&str; 3] = ["known", "nobody", "other"];

/// These three in an order drawn anew. With a fixed one, each would always come after the same one, and
/// what the program still does for the one before would count for the next.
fn drawn(seed: &mut u64) -> [usize; 3] {
    let mut order = [0, 1, 2];
    for at in [2, 1] {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        order.swap(at, usize::try_from(*seed % (at as u64 + 1)).unwrap());
    }
    order
}

/// Refusal R13, by the clock: over 300 tries, nobody can tell an address that is known from another by
/// how long its answer takes. Passwords have a test of their own below.
///
/// This does not see what the letter does afterwards to other answers: it is written on the same machine,
/// and takes longer for somebody who is known.
#[tokio::test]
async fn no_clock_tells_a_known_address_from_an_unknown_one() {
    const EACH: usize = 100;
    let mut place = Place::alone().await;
    // Or most of the time would go by waiting for the letters.
    place.with_letters_at_once(50);
    place.rules(ONE_STEP).await;
    // People enough that nobody is tried twice, which would be counted. They belong here, or they would
    // get the short letter that says that they need an invitation.
    place
        .run(&format!(
            "INSERT INTO people (id, name) SELECT md5('p' || n)::uuid, 'Person' FROM generate_series(1, {EACH}) n;
            INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT gen_random_uuid(), md5('p' || n)::uuid, 'known' || n || '@example.com', now()
                FROM generate_series(1, {EACH}) n;
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
                SELECT gen_random_uuid(), id, md5('p' || n)::uuid, 'Person', 'known' || n || '@example.com', true
                FROM organizations, generate_series(1, {EACH}) n"
        ))
        .await;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let mut seed = u64::try_from(now.unwrap().as_nanos()).unwrap() | 1;
    println!("the order is drawn with {seed}");
    let mut letters = 0;
    for path in ["/sign-in/code", "/recover"] {
        let mut took = [const { Vec::new() }; 3];
        for n in 1..=EACH {
            // What was asked before is counted by network, and is not what is measured.
            place.run("DELETE FROM tries").await;
            for at in drawn(&mut seed) {
                let mut browser = place.server.browser();
                let form = browser.get(path).await.form_token();
                let address = format!("{}{n}@example.com", WHO[at]);
                let began = Instant::now();
                let page = browser
                    .send_in(path, &form, &[("address", address.as_str())])
                    .await;
                took[at].push(began.elapsed().as_secs_f64());
                assert_eq!(page.status, 303, "{}", page.body);
            }
        }
        // Or the longer way was not measured.
        place.all_sent().await;
        letters += EACH;
        let sent = place.mail.letters();
        assert_eq!(sent.len(), letters);
        assert!(
            sent.iter()
                .all(|letter| !letter.text.contains("You need an invitation"))
        );

        let [known, nobody, other] = &took;
        let control = differ(nobody, other);
        let sure = [differ(known, nobody), differ(known, other)];
        println!(
            "{path}: {sure:.2?} standard deviations apart, and {control:.2} where nobody is known"
        );
        assert!(
            control < 4.0,
            "{path}: two that nobody has differ, so this measured the machine: {control}"
        );
        assert!(
            sure.iter().all(|sure| *sure < 4.0),
            "{path}: {sure:?}, with {control} beside it"
        );
    }
}

/// Agents may depend on a key, so what goes is named before the choice.
#[tokio::test]
async fn whoever_recovers_is_told_which_keys_go() {
    let mut place = Place::with_a_password().await;
    place.kim().await;
    place.run(KIM_IS_ADMIN).await;
    place.rules(TWO_STEPS).await;
    let mut kim = place.server.browser();
    password(&mut kim, KIM, PASSWORD).await.onward();
    let page = asks_for_a_code(&mut kim, KIM).await;
    let digits = digits_in(&place.letter(KIM, 0).await);
    kim.fill_in(&page, &[("code", &digits)]).await.onward();
    second_step(&mut kim).await;
    let here = "/api/v1/organizations/northwind-dental";
    let http = reqwest::Client::new();
    let mut keys = Vec::new();
    for agent in ["deploy", "backup"] {
        let new = json!({ "agent": agent, "role": "auditor" });
        let made = kim.post(&format!("{here}/keys"), &new).await.json();
        keys.push(made["secret"].as_str().unwrap().to_owned());
    }
    let url = format!("{}{here}/apps", place.server.base);
    let asks = async |key: &String| {
        let asked = http.get(&url).bearer_auth(key).send().await.unwrap();
        asked.status().as_u16()
    };
    assert_eq!(asks(&keys[0]).await, 200);

    // A link that is short of something says nothing of them.
    let mut own = place.server.browser();
    own.fill_in("/recover", &[("address", KIM)]).await.onward();
    let short = own
        .get(&recovery_link_in(&place.letter(KIM, 1).await))
        .await;
    assert!(!short.body.contains("deploy"), "{}", short.body);

    let named = "2 keys for agents were made in your name: backup, deploy.";
    for (at, (old, status)) in [("keep", 200), ("remove", 401)].into_iter().enumerate() {
        let kim = place.value("SELECT md5('kim here')::uuid").await;
        let start = format!("{here}/people/{kim}/recovery");
        assert_eq!(place.browser.post(&start, &json!({})).await.status, 200);
        let link = recovery_link_in(&place.letter(KIM, 2 + 2 * at).await);
        for path in [link.clone(), format!("{link}/password")] {
            let page = own.get(&path).await.body;
            assert!(page.contains(named), "{page}");
            assert!(page.contains("Those keys stop working."), "{page}");
            assert!(page.contains("go on, and so do those keys."), "{page}");
        }
        place.all_sent().await;
        let sent = [("password", "eight red kites here"), ("old", old)];
        let done = own.fill_in(&format!("{link}/password"), &sent).await;
        assert_eq!(done.onward(), "/");
        let letter = place.letter(KIM, 3 + 2 * at).await;
        let is_said = letter.contains("have stopped working too");
        assert_eq!(is_said, old == "remove", "{letter}");
        for key in &keys {
            assert_eq!(asks(key).await, status, "{old}");
        }
    }
    let log =
        "SELECT string_agg(actor_name || ' ' || (details -> 'agent' ->> 'name'), ', ' ORDER BY id)
        FROM audit_log WHERE kind = 'key_ended' AND organization_id IS NOT NULL";
    assert_eq!(place.value(log).await, "Kim Aziz deploy, Kim Aziz backup");
}

/// What came with someone from another login server.
const ELSEWHERE: &str = "correct horse battery staple";
/// Its hash as authentik keeps it, with as many rounds as Django 5.2 makes.
const AUTHENTIKS: &str =
    "pbkdf2_sha256$1000000$Jm2sQ0dVbT7xYp4cRk9LwA$LCIqolhHUvuyW9ecXmNkmXeMiTXI+sttKJPOtTUlcnk=";

impl Place {
    /// So many people of each kind, by whose hash they have: `ours1@example.com`, `authentik1` and
    /// `bcrypt1`. Nobody has `nobody1`.
    async fn people_from_everywhere(&self, each: usize) {
        let bcrypt = bcrypt::hash(ELSEWHERE, 12).unwrap();
        let ours = self.value("SELECT hash FROM passwords").await;
        for (kind, hash) in [
            ("ours", ours.as_str()),
            ("authentik", AUTHENTIKS),
            ("bcrypt", &bcrypt),
        ] {
            self.run(&format!(
                "INSERT INTO people (id, name)
                    SELECT md5('{kind}' || n)::uuid, 'Person' FROM generate_series(1, {each}) n;
                INSERT INTO person_emails (id, person_id, address, verified_at)
                    SELECT gen_random_uuid(), md5('{kind}' || n)::uuid, '{kind}' || n || '@example.com', now()
                    FROM generate_series(1, {each}) n;
                INSERT INTO passwords (person_id, hash)
                    SELECT md5('{kind}' || n)::uuid, '{hash}' FROM generate_series(1, {each}) n;
                INSERT INTO memberships (id, organization_id, person_id, name, address)
                    SELECT gen_random_uuid(), id, md5('{kind}' || n)::uuid, 'Person', '{kind}' || n || '@example.com'
                    FROM organizations, generate_series(1, {each}) n"
            ))
            .await;
        }
    }

    /// Someone in a network of their own, with the form that they fill in.
    async fn at_the_form(&self, network: &str) -> (Browser, String) {
        let mut browser = self.server.browser().with("x-forwarded-for", network);
        let form = browser.get("/sign-in/password").await.form_token();
        (browser, form)
    }
}

const KINDS: [&str; 4] = ["nobody", "ours", "authentik", "bcrypt"];

/// Refusal R13, by the clock, for people who came from another login server and have not signed in here
/// yet. Alone and ten at once, how long the answer takes says nothing of whose hash was looked at.
#[tokio::test]
async fn no_clock_tells_where_a_hash_came_from() {
    let mut place = Place::alone().await;
    place.rules(ONE_STEP).await;
    place.server.restart_behind_a_proxy();
    place.people_from_everywhere(17).await;
    // What is right gets in before that moment, or nothing might be looked at for any of them. It goes
    // first, since what was wrong is still being looked at for a while after its answer.
    for kind in &KINDS[1..] {
        let typed = if *kind == "ours" { PASSWORD } else { ELSEWHERE };
        let address = format!("{kind}17@example.com");
        let (mut browser, form) = place.at_the_form("192.0.2.9").await;
        let began = Instant::now();
        let sent = [("address", address.as_str()), ("password", typed)];
        let page = browser.send_in("/sign-in/password", &form, &sent).await;
        assert_eq!(page.onward(), "/", "{kind}");
        assert!(began.elapsed() < Duration::from_secs(2), "{kind}");
        let hash = format!("SELECT hash FROM passwords WHERE person_id = md5('{kind}17')::uuid");
        assert!(
            place
                .value(&hash)
                .await
                .starts_with("$argon2id$v=19$m=19456,t=2,p=1$")
        );
    }
    for (rounds, at_once) in [(16, 1), (6, 10)] {
        let mut took = [const { Vec::new() }; 4];
        for round in 1..=rounds {
            place.run("DELETE FROM tries").await;
            let mut all = JoinSet::new();
            for turn in 0..KINDS.len() {
                // None of them is always the first.
                let kind = (turn + round) % KINDS.len();
                let network = format!("192.0.2.{}", 1 + kind);
                for n in 0..at_once {
                    let (mut browser, form) = place.at_the_form(&network).await;
                    let address = format!("{}{}@example.com", KINDS[kind], round + n);
                    all.spawn(async move {
                        let sent = [
                            ("address", address.as_str()),
                            ("password", "not their password"),
                        ];
                        let began = Instant::now();
                        let page = browser.send_in("/sign-in/password", &form, &sent).await;
                        let took = began.elapsed().as_secs_f64();
                        assert_eq!(page.status, 403, "{address}: {}", page.body);
                        (kind, took)
                    });
                }
            }
            for (kind, time) in all.join_all().await {
                took[kind].push(time);
            }
        }
        for one in &mut took {
            one.sort_by(f64::total_cmp);
        }
        for (kind, one) in KINDS.iter().zip(&took).skip(1) {
            let sure = differ(&took[0], one);
            println!(
                "{at_once} at once, {kind}: {sure:.2} standard deviations from nobody, {:.3} s and {:.3} s in the middle",
                one[one.len() / 2],
                took[0][took[0].len() / 2]
            );
            assert!(sure < 4.0, "{at_once} at once, {kind}: {sure} {took:?}");
        }
    }
}

/// The same for whoever asks beside them. Someone tries many addresses, and signs in as themselves from
/// the same place: hashes that take long hold up nobody, so that says nothing either.
#[tokio::test]
async fn a_hash_from_elsewhere_holds_up_nobody() {
    const BESIDE: usize = 12;
    let mut place = Place::alone().await;
    place.rules(ONE_STEP).await;
    place.server.restart_behind_a_proxy();
    place.people_from_everywhere(BESIDE).await;
    // The fastest of a few, which a busy machine does not make slower.
    let mut fastest = [f64::MAX; 2];
    for _ in 0..3 {
        for (at, kind) in ["nobody", "bcrypt"].into_iter().enumerate() {
            place.run("DELETE FROM tries").await;
            let (browser, form) = place.at_the_form("192.0.2.1").await;
            let mut beside = JoinSet::new();
            for n in 1..=BESIDE {
                let (mut browser, form) = (browser.clone(), form.clone());
                let address = format!("{kind}{n}@example.com");
                beside.spawn(async move {
                    let sent = [
                        ("address", address.as_str()),
                        ("password", "not their password"),
                    ];
                    browser.send_in("/sign-in/password", &form, &sent).await
                });
            }
            let (mut robin, form) = place.at_the_form("192.0.2.1").await;
            sleep(Duration::from_millis(60)).await;
            let began = Instant::now();
            let sent = [("address", ROBIN), ("password", PASSWORD)];
            let page = robin.send_in("/sign-in/password", &form, &sent).await;
            fastest[at] = began.elapsed().as_secs_f64().min(fastest[at]);
            assert_eq!(page.onward(), "/");
            // Until all of them are answered, and none is looked at any more.
            beside.join_all().await;
        }
    }
    println!(
        "beside nobody {:.3} s, beside slow hashes {:.3} s",
        fastest[0], fastest[1]
    );
    assert!(fastest[1] < 2.0 * fastest[0] + 0.1, "{fastest:?}");
}

/// Whoever runs Hallkeep is told of a hash with which nobody gets in, and of no other.
#[tokio::test]
async fn a_hash_that_nobody_gets_in_with_is_told_in_the_log() {
    let place = Place::alone().await;
    place.rules(ONE_STEP).await;
    let said = "the hash of a password cannot be read";
    let set = |hash: &str| format!("UPDATE passwords SET hash = '{hash}'");
    place.run(&set(AUTHENTIKS)).await;
    let page = password(&mut place.server.browser(), ROBIN, ELSEWHERE).await;
    assert_eq!(page.onward(), "/");
    let log = place.server.logged().await;
    assert!(!log.contains(said), "{log}");

    place.run(&set("nothing that is a hash")).await;
    let page = password(&mut place.server.browser(), ROBIN, ELSEWHERE).await;
    assert_eq!(page.status, 403, "{}", page.body);
    // It can be looked at after the answer.
    for _ in 0..500 {
        let log = place.server.logged().await;
        assert!(!log.contains("nothing that is a hash"), "{log}");
        if log.contains(said) {
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("nobody is told");
}

/// An organization has come from another login server, and all its people come at nine.
#[tokio::test]
async fn an_office_with_hashes_from_elsewhere_gets_in_at_once() {
    const PEOPLE: usize = 12;
    let place = Place::alone().await;
    place.rules(ONE_STEP).await;
    place.people_from_everywhere(PEOPLE).await;
    let mut all = JoinSet::new();
    for n in 1..=PEOPLE {
        let mut browser = place.server.browser();
        all.spawn(async move {
            let address = format!("authentik{n}@example.com");
            let began = Instant::now();
            let page = password(&mut browser, &address, ELSEWHERE).await;
            (page.status, began.elapsed())
        });
    }
    let all = all.join_all().await;
    println!(
        "the last one after {:?}",
        all.iter().map(|(_, took)| took).max()
    );
    assert!(all.iter().all(|(status, _)| *status == 303), "{all:?}");
}

/// Of two changes from one browser at once, the later one ends the session that the other has begun. Their
/// answers can come the other way round, and with the cookie of the first nobody could go on.
async fn keep_if_it_works(latest: &Mutex<Browser>, mut one: Browser) {
    let mut latest = latest.lock().await;
    loop {
        match one.get("/ways-in").await.status {
            200 => break *latest = one,
            503 => sleep(Duration::from_millis(20)).await,
            _ => break,
        }
    }
}

/// Whoever is in goes before those who are not yet, but not without end. They are in with a passkey: a
/// session that rests on the password alone is over with the first change whose answer is lost in the
/// crowd, and all the others are turned away before they are counted.
#[tokio::test]
async fn one_member_who_never_stops_changing_their_password_keeps_nobody_out() {
    let mut place = Place::alone().await;
    place.rules(ONE_STEP).await;
    place.kim().await;
    let mut flood = JoinSet::new();
    let form = place.browser.get("/ways-in/password").await.form_token();
    let latest = Arc::new(Mutex::new(place.browser.clone()));
    for one in 0..200 {
        let (latest, form) = (latest.clone(), form.clone());
        flood.spawn(async move {
            for n in 0.. {
                let mut one_of_them = latest.lock().await.clone();
                let new = format!("nine blue kites {one} {n}");
                let sent = [("password", new.as_str())];
                let set = one_of_them.send_in("/ways-in/password", &form, &sent);
                if set.await.status == 303 {
                    keep_if_it_works(&latest, one_of_them).await;
                }
            }
        });
    }
    sleep(Duration::from_secs(2)).await;
    // They are under way by then, or on a busy machine later. They are counted, and those that were
    // good count as well.
    let counted = "SELECT coalesce(max(counted), 0) FROM tries WHERE kind = 'password_set'";
    let waited = Instant::now();
    while place.value(counted).await.parse::<i32>().unwrap() < 10 {
        assert!(
            waited.elapsed() < Duration::from_secs(60),
            "none is counted"
        );
        sleep(Duration::from_millis(100)).await;
    }
    // Who waits without end is told after ten seconds that there are too many.
    let page = password(&mut place.server.browser(), KIM, PASSWORD).await;
    flood.abort_all();
    assert_eq!(page.status, 303, "{}", page.body);
}

/// A link is good until it was used, and what it is used for costs a hash.
#[tokio::test]
async fn a_recovery_link_hashes_only_so_many_passwords() {
    let place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let mut browser = place.server.browser();
    browser
        .fill_in("/recover", &[("address", ROBIN)])
        .await
        .onward();
    let link = recovery_link_in(&place.letter(ROBIN, 0).await);
    let path = format!("{link}/password");
    let form = browser.get(&path).await.form_token();
    // As if ten were hashed already, and the link not used for any.
    let attempt = |n: u32| {
        let mut browser = browser.clone();
        let (path, form) = (path.clone(), form.clone());
        async move {
            let new = format!("eight red kites {n}");
            let sent = [("password", new.as_str()), ("old", "keep")];
            browser.send_in(&path, &form, &sent).await.status
        }
    };
    let mut all = JoinSet::new();
    let began = Instant::now();
    for n in 0..30 {
        all.spawn(attempt(n));
    }
    let answers = all.join_all().await;
    let count = |status| answers.iter().filter(|one| **one == status).count();
    assert_eq!(count(303), 1, "{answers:?}");
    // On a busy machine they do not come at once. Ten seconds after the tenth there is one more, and so
    // on, each time after twice as long.
    let took = began.elapsed().as_secs();
    let more = [10, 30, 70, 150].iter().filter(|wait| took >= **wait);
    // Whoever comes when the link is used up is told so, and nothing is hashed for them. So what counts is
    // how many were let through, which is kept for a day.
    let hashed = "SELECT max(counted) FROM tries WHERE kind LIKE 'password_set%'
        AND kept_until > now() + interval '12 hours'";
    let hashed: usize = place.value(hashed).await.parse().unwrap();
    assert!(
        hashed <= 10 + more.count(),
        "{took} s: {hashed} {answers:?}"
    );
    assert!(hashed > 1 && count(429) > 0, "{hashed} {answers:?}");
}

/// The mail server is taken away while an organization takes nothing but a code by mail. The program says
/// so as it starts, and the link that whoever runs it can make is the way back.
#[tokio::test]
async fn an_owner_gets_back_in_where_only_codes_are_taken_and_no_mail_is_sent() {
    let mut place = Place::with_a_password().await;
    place.kim().await;
    let only_codes = r#"{"methods":["email_code"],"second_step":true}"#;
    place.rules(only_codes).await;
    second_step(&mut place.browser).await;
    let warned = "owner_locked_out";
    place.server.restart_with(Some(place.mail.port));
    sleep(Duration::from_secs(1)).await;
    let log = place.server.logged().await;
    assert!(!log.contains(warned), "{log}");

    place.server.restart_with(None);
    let line = place.warned(warned).await;
    assert!(
        line.contains("organizations=\"northwind-dental\""),
        "{line}"
    );
    assert!(line.contains("hallkeep recover-owner"), "{line}");

    // Their passkey signs them in, and opens nothing there.
    let mut robin = place.server.browser();
    robin.sign_in("/sign-in", &mut place.passkey).await.onward();
    assert_eq!(place.inside(&mut robin).await, "sign_in_method_missing");

    let link = link_in(&run(&place.server.database, &["recover-owner"]).1).unwrap();
    let mut back = place.server.browser();
    let page = back.get(&link).await;
    assert!(
        page.body.contains("Northwind Dental takes a passkey too"),
        "{}",
        page.body
    );
    // Looking at the page changes nothing.
    let methods = "SELECT rules ->> 'methods' FROM organizations";
    assert_eq!(place.value(methods).await, r#"["email_code"]"#);
    let mut passkey = Passkey::new();
    let made = back
        .make(&link, json!({ "old": "keep" }), &mut passkey)
        .await;
    assert_eq!(made.onward(), "/");
    assert_eq!(place.inside(&mut back).await, "in");
    // Everything else they ask for stays as it was, and the log says who did it.
    let rules = "SELECT (rules -> 'methods') || (rules -> 'second_step') FROM organizations";
    assert_eq!(
        place.value(rules).await,
        r#"["passkey", "email_code", true]"#
    );
    let by = "SELECT actor FROM audit_log WHERE kind = 'sign_in_rules_changed'";
    assert_eq!(place.value(by).await, "operator");
    // Kim, who is no owner, has got nothing by it.
    let mut kim = place.server.browser();
    password(&mut kim, KIM, PASSWORD).await.onward();
    assert_ne!(place.inside(&mut kim).await, "in");

    // What such a link does not mend is told apart from that.
    place.rules(r#"{"methods":["passkey"],"later":1}"#).await;
    place.server.stop();
    place.server.start_again();
    let line = place.warned("rules_let_nobody_in").await;
    assert!(line.contains("hallkeep key create --owner"), "{line}");
}

/// What they showed a moment ago says nothing of what they can show tomorrow.
#[tokio::test]
async fn an_owner_with_a_mailed_code_makes_no_rules_that_nobody_meets() {
    let mut place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let mut robin = place.server.browser();
    let page = asks_for_a_code(&mut robin, ROBIN).await;
    let digits = digits_in(&place.letter(ROBIN, 0).await);
    robin.fill_in(&page, &[("code", &digits)]).await.onward();
    place.all_sent().await;
    place.server.restart_with(None);
    robin.base = place.server.base.clone();
    let only = json!({ "methods": ["email_code"], "second_step": false });
    let rules = "/api/v1/organizations/northwind-dental/rules";
    let done = robin.patch(rules, &only).await;
    assert_eq!(done.status, 409, "{}", done.body);
    assert_eq!(done.code(), "rules_shut_out_owners");

    // With mail they can meet them again.
    place.server.restart_with(Some(place.mail.port));
    robin.base = place.server.base.clone();
    let done = robin.patch(rules, &only).await;
    assert_eq!(done.status, 200, "{}", done.body);
}

impl Place {
    /// Those of [`known_people`], and nobody else.
    async fn only_known_people_are_admins(&self) {
        self.run(
            "SET session_replication_role = replica;
            DELETE FROM membership_roles;
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT m.organization_id, m.id, r.id FROM memberships m
                JOIN roles r ON r.organization_id = m.organization_id AND r.key = 'admin'
                    AND r.app_id IS NULL
                WHERE m.name = 'Person'",
        )
        .await;
    }

    /// Whoever is signed in was turned away from a new app of this organization. Gives the request that they
    /// can ask for access with.
    async fn turned_away_from_an_app_of(&mut self, owner: &str) -> String {
        let id = AppId::new();
        let app = Mention {
            id,
            name: format!("payroll-{id}"),
            title: "Payroll".to_owned(),
        };
        self.run(&format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT '{0}', o.id, i.id, '{1}', '{2}' FROM issuers i, organizations o WHERE o.{owner};
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT id, '{0}', id FROM organizations o WHERE o.{owner}",
            app.id, app.name, app.title
        ))
        .await;
        pending(&self.server, &mut self.browser, Some(app)).await
    }
}

/// People enough that nobody is asked about twice, which would be counted. They belong here.
async fn known_people(place: &Place, count: usize) {
    place
        .run(&format!(
            "INSERT INTO people (id, name) SELECT md5('p' || n)::uuid, 'Person' FROM generate_series(1, {count}) n;
            INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT gen_random_uuid(), md5('p' || n)::uuid, 'known' || n || '@example.com', now()
                FROM generate_series(1, {count}) n;
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
                SELECT gen_random_uuid(), id, md5('p' || n)::uuid, 'Person', 'known' || n || '@example.com', true
                FROM organizations, generate_series(1, {count}) n"
        ))
        .await;
}

/// Refusal R13, by one's own letters: somebody who has an address of their own here asks about others, and
/// sees when their own letter comes. They ask for so many others, and for a code of their own just after
/// those were taken, while a letter to somebody is still on its way.
async fn waits_for_ones_own(place: &Place, others: usize, takes: u64) -> [Vec<f64>; 3] {
    const EACH: usize = 16;
    place.mail.answer(Answers {
        takes: Duration::from_millis(takes),
        ..Answers::default()
    });
    let own = || {
        let letters = place.mail.letters().into_iter();
        letters.filter(|letter| letter.to == ROBIN).count()
    };
    let mut seed = u64::from(std::process::id()) | 1;
    let mut took = [const { Vec::new() }; 3];
    let mut asked = 0;
    for _ in 0..EACH {
        for at in drawn(&mut seed) {
            place.run("DELETE FROM tries").await;
            let mut all = JoinSet::new();
            for _ in 0..others {
                asked += 1;
                let mut browser = place.server.browser();
                let address = format!("{}{asked}@example.com", WHO[at]);
                all.spawn(async move {
                    let page = browser.fill_in("/recover", &[("address", &address)]).await;
                    assert_eq!(page.status, 303, "{}", page.body);
                });
            }
            all.join_all().await;
            let taken = "SELECT count(*) FROM jobs WHERE kind = 'send_recovery' AND attempts > 0";
            while place.value(taken).await != asked.to_string() {
                sleep(Duration::from_millis(5)).await;
            }
            sleep(Duration::from_millis(takes / 3)).await;
            let before = own();
            let mut browser = place.server.browser();
            let began = Instant::now();
            let page = browser
                .fill_in("/sign-in/code", &[("address", ROBIN)])
                .await;
            assert_eq!(page.status, 303, "{}", page.body);
            while own() == before {
                assert!(
                    began.elapsed().as_secs() < 60,
                    "their own letter never came"
                );
                sleep(Duration::from_millis(1)).await;
            }
            took[at].push(began.elapsed().as_secs_f64());
        }
    }
    took
}

#[tokio::test]
async fn ones_own_letter_tells_nothing_of_anothers() {
    let mut place = Place::alone().await;
    // So that the others all go in one moment, and are on their way in the next.
    place.with_letters_at_once(50);
    place.rules(ONE_STEP).await;
    known_people(&place, 3000).await;
    // More than were under way at once before, of a mail server that takes longer than all else.
    let [known, nobody, other] = &waits_for_ones_own(&place, 12, 300).await;
    let control = differ(nobody, other);
    let sure = [differ(known, nobody), differ(known, other)];
    println!("{sure:.2?} standard deviations apart, and {control:.2} where nobody is known");
    assert!(control < 4.0, "this measured the machine: {control}");
    assert!(
        sure.iter().all(|sure| *sure < 4.0),
        "{sure:?}, with {control} beside it"
    );
}

/// Refusal R33: somebody asks for access to an app, and for a code of their own as soon as that was passed on.
/// When the code comes says nothing of whether an admin was written to, who is only where one could say yes.
#[tokio::test]
async fn ones_own_letter_tells_nothing_of_whoever_could_say_yes() {
    const EACH: usize = 12;
    const ADMINS_KNOW: &str = "SELECT NOT EXISTS (SELECT FROM jobs
        WHERE done_at IS NULL AND kind IN ('pass_on_asking', 'tell_who_waits'))";
    let mut place = Place::alone().await;
    place.rules(ONE_STEP).await;
    known_people(&place, 3).await;
    // Robin can say yes nowhere, and three others can in Robin's organization. Of the three apps the first
    // is open there, and the others where nobody can.
    place.only_known_people_are_admins().await;
    place
        .run("INSERT INTO organizations (id, name, title) VALUES (gen_random_uuid(), 'southwind', 'Southwind')")
        .await;
    let mut waiting = Vec::new();
    for owner in [
        "name <> 'southwind'",
        "name = 'southwind'",
        "name = 'southwind'",
    ] {
        waiting.push(place.turned_away_from_an_app_of(owner).await);
    }
    let page = format!("/no-access?request={}", waiting[0]);
    let form = place.browser.get(&page).await.form_token();
    place.mail.answer(Answers {
        takes: Duration::from_millis(300),
        ..Answers::default()
    });
    let count = |of: &str| {
        let letters = place.mail.letters().into_iter();
        letters.filter(|letter| letter.to.starts_with(of)).count()
    };
    let until = async |sql: &str| {
        let began = Instant::now();
        while place.value(sql).await != "true" {
            assert!(began.elapsed().as_secs() < 60, "it never came to {sql}");
            sleep(Duration::from_millis(5)).await;
        }
    };
    let mut seed = u64::from(std::process::id()) | 1;
    let mut took = [const { Vec::new() }; 3];
    for _ in 0..EACH {
        for at in drawn(&mut seed) {
            until(ADMINS_KNOW).await;
            place
                .run("DELETE FROM tries; DELETE FROM access_requests; DELETE FROM asked_access; DELETE FROM jobs")
                .await;
            let press = format!("form={form}&request={}&why=For+work.", waiting[at]);
            let mut browser = place.browser.clone();
            let asked = browser.submit("/no-access/ask", press).await;
            assert_eq!(asked.status, 303, "{}", asked.body);
            until("SELECT EXISTS (SELECT FROM jobs WHERE kind = 'pass_on_asking' AND done_at IS NOT NULL)").await;
            let before = count(ROBIN);
            let began = Instant::now();
            let mut guest = place.server.browser();
            let page = guest.fill_in("/sign-in/code", &[("address", ROBIN)]).await;
            assert_eq!(page.status, 303, "{}", page.body);
            while count(ROBIN) == before {
                assert!(
                    began.elapsed().as_secs() < 60,
                    "their own letter never came"
                );
                sleep(Duration::from_millis(1)).await;
            }
            took[at].push(began.elapsed().as_secs_f64());
        }
    }
    until(ADMINS_KNOW).await;
    // Otherwise there was nothing to hear.
    assert_eq!(count("known"), 3 * EACH);
    let [here, elsewhere, other] = &took;
    let control = differ(elsewhere, other);
    let sure = [differ(here, elsewhere), differ(here, other)];
    println!("{sure:.2?} standard deviations apart, and {control:.2} where nobody could say yes");
    assert!(control < 4.0, "this measured the machine: {control}");
    assert!(
        sure.iter().all(|sure| *sure < 4.0),
        "{sure:?}, with {control} beside it"
    );
}

/// With five letters at once, one is for all but codes and recovery links: many admins are written to one
/// after the other.
#[tokio::test]
async fn letters_to_admins_leave_room_for_codes() {
    const ADMINS: usize = 6;
    let mut place = Place::new().await;
    place.with_letters_at_once(5);
    known_people(&place, ADMINS).await;
    place.mail.answer(Answers {
        takes: Duration::from_millis(300),
        ..Answers::default()
    });
    place.only_known_people_are_admins().await;
    let waiting = place.turned_away_from_an_app_of("name <> ''").await;
    let page = format!("/no-access?request={waiting}");
    let form = place.browser.get(&page).await.form_token();
    let press = format!("form={form}&request={waiting}&why=For+work.");
    let asked = place.browser.submit("/no-access/ask", press).await;
    assert_eq!(asked.status, 303, "{}", asked.body);
    for n in 1..=ADMINS {
        place.letter(&format!("known{n}@example.com"), 0).await;
    }
    assert_eq!(place.mail.most_open(), 1);
}

/// Refusal R13: only letters to somebody meet the mail server, so a number that followed what it answers would
/// say who is known. Whoever wants Hallkeep to find it out by itself: that was built twice and told both times
/// (ticket 10b).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn how_many_letters_go_at_once_never_follows_from_what_the_mail_server_says() {
    let usual = Answers {
        takes: Duration::from_millis(900),
        ..Answers::default()
    };
    let mut place = Place::alone().await;
    place.rules(ONE_STEP).await;
    known_people(&place, 12).await;
    // Of ten, eight are for codes and links, and four of those go each second. One of the four is now and then
    // kept for a letter that failed, so there are enough here for three seconds.
    place.with_letters_at_once(10);
    let known = || {
        (1..=12)
            .map(|n| format!("known{n}@example.com"))
            .collect::<Vec<_>>()
    };
    for answers in [
        Answers {
            at_once: 3,
            ..usual
        },
        Answers {
            at_once: 0,
            ..usual
        },
        Answers {
            recipient: "432 4.3.2 Concurrent connections limit exceeded.",
            ..usual
        },
        Answers {
            letter: "421 4.3.2 closing",
            ..usual
        },
    ] {
        place.run("DELETE FROM tries; DELETE FROM jobs").await;
        place.mail.answer(answers);
        ask(&place, known()).await;
        // Until it is known here what the server said to each.
        place
            .none_left("done_at IS NULL AND last_error IS NULL")
            .await;
        place.run("DELETE FROM tries; DELETE FROM jobs").await;
        place.mail.answer(usual);
        place.mail.forget_most_open();
        let before = place.mail.connections();
        ask(&place, known()).await;
        // After them, so that it takes no place from one of them.
        ask(&place, vec!["nobody@example.com".to_owned()]).await;
        place.all_sent().await;
        let most = place.mail.most_open();
        assert!((4..=8).contains(&most), "{most} after {answers:?}");
        let made = place.mail.connections() - before;
        assert_eq!(made, 12, "a letter for nobody made one, after {answers:?}");
    }
    // Whoever runs it is told, and not once for each letter.
    let advice = "Set HALLKEEP_LETTERS_AT_ONCE to ";
    let log = place.server.logged().await;
    let said = log.lines().filter(|line| line.contains(advice)).count();
    assert_eq!(said, 1, "{log}");
}

/// Refusal R13: a letter that has ended is not late. If it were, one's own would come later after letters to
/// people who are known, which take a moment to send, than after as many to nobody.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_few_letters_at_once_ones_own_comes_no_later_after_those_to_known_people() {
    const BEFORE: usize = 10;
    let mut place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    known_people(&place, BEFORE).await;
    // One goes each second.
    place.with_letters_at_once(2);
    place.mail.answer(Answers {
        takes: Duration::from_millis(1500),
        ..Answers::default()
    });
    // The two in turns, so that both meet the same machine, and the faster of each.
    let mut took = [f64::MAX; 2];
    for _ in 0..2 {
        for (took, who) in took.iter_mut().zip(["known", "nobody"]) {
            place.run("DELETE FROM tries; DELETE FROM jobs").await;
            let others = (1..=BEFORE).map(|n| format!("{who}{n}@example.com"));
            ask(&place, others.collect()).await;
            let began = Instant::now();
            let before = place
                .mail
                .letters()
                .iter()
                .filter(|one| one.to == ROBIN)
                .count();
            ask(&place, vec![ROBIN.to_owned()]).await;
            place.letter(ROBIN, before).await;
            *took = took.min(began.elapsed().as_secs_f64());
        }
    }
    println!("{took:.1?} seconds");
    assert!((took[0] - took[1]).abs() < 3.0, "{took:?}");
}

async fn ask(place: &Place, addresses: Vec<String>) {
    let mut pages = Vec::new();
    for address in addresses {
        let mut browser = place.server.browser();
        pages.push(tokio::spawn(async move {
            browser
                .fill_in("/sign-in/code", &[("address", &address)])
                .await
        }));
    }
    for page in pages {
        assert_eq!(page.await.unwrap().status, 303);
    }
}

/// A letter to an admin that is on its way when the program stops is not sent again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_letter_to_an_admin_is_written_down_when_the_program_stops() {
    let mut place = Place::new().await;
    known_people(&place, 1).await;
    place.mail.answer(Answers {
        takes: Duration::from_millis(400),
        ..Answers::default()
    });
    place.only_known_people_are_admins().await;
    let waiting = place.turned_away_from_an_app_of("name <> ''").await;
    let page = format!("/no-access?request={waiting}");
    let form = place.browser.get(&page).await.form_token();
    let press = format!("form={form}&request={waiting}&why=For+work.");
    let asked = place.browser.submit("/no-access/ask", press).await;
    assert_eq!(asked.status, 303, "{}", asked.body);
    // The mail server has it, and has not said so.
    place.letter("known1@example.com", 0).await;
    let left = "SELECT count(*) FROM jobs WHERE kind = 'tell_who_waits' AND done_at IS NULL";
    assert_eq!(place.value(left).await, "1", "it was too slow to see");
    place.server.stop();
    assert_eq!(place.value(left).await, "0");
}

/// What came of a letter is written down two seconds later. Whoever stops the program before then has
/// nobody sent a second one.
// Whoever waits for the program to stop holds a thread, and the mail server of the test needs one too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_sent_is_written_down_when_the_program_stops() {
    let mut place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let mut browser = place.server.browser();
    for path in ["/sign-in/code", "/recover"] {
        let page = browser.fill_in(path, &[("address", ROBIN)]).await;
        assert_eq!(page.status, 303, "{}", page.body);
    }
    place.letter(ROBIN, 1).await;
    place.server.stop();
    let left = "SELECT count(*) FROM jobs WHERE done_at IS NULL";
    assert_eq!(place.value(left).await, "0");
    let link = "SELECT count(*) FROM recovery_links WHERE sent_at IS NOT NULL";
    assert_eq!(place.value(link).await, "1");
}

/// Refusal R13: what came of the letters that were taken at one moment is written down at one moment, or
/// whoever listens would hear those that went out by their ends.
#[tokio::test]
async fn letters_that_were_taken_together_end_together() {
    let place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    place.mail.answer(Answers {
        takes: Duration::from_millis(300),
        ..Answers::default()
    });
    known_people(&place, 10).await;
    for n in 1..=10 {
        for who in ["known", "nobody"] {
            let mut browser = place.server.browser();
            let address = format!("{who}{n}@example.com");
            let page = browser.fill_in("/recover", &[("address", &address)]).await;
            assert_eq!(page.status, 303, "{}", page.body);
        }
    }
    place.all_sent().await;
    // Taking one sets when it would be taken again.
    let apart = "SELECT count(*) FROM (SELECT FROM jobs WHERE kind = 'send_recovery'
        GROUP BY next_at HAVING count(DISTINCT done_at) > 1) moments";
    assert_eq!(place.value(apart).await, "0");
    let sooner = "SELECT count(*) FROM jobs WHERE kind = 'send_recovery'
        AND done_at < next_at - interval '2 minutes' + interval '1.5 seconds'";
    assert_eq!(place.value(sooner).await, "0");
    let known = place.mail.letters().into_iter();
    assert_eq!(known.filter(|one| one.to.starts_with("known")).count(), 10);
}

/// Whoever a move from another login brought and who has not come (ticket 36d-3).
#[tokio::test]
async fn letters_to_several_bring_in_who_never_came_and_ask_nothing_of_what_was_not() {
    let mut place = Place::with_a_password().await;
    for name in ["lee", "mia"] {
        brought(&place, name).await;
    }
    // Mia came with a password, which is something from before.
    place
        .run(
            "INSERT INTO passwords (person_id, hash, unused_until)
            SELECT md5('mia')::uuid, hash, now() + interval '20 days' FROM passwords",
        )
        .await;
    let here = "/api/v1/organizations/northwind-dental";
    let listed = place.browser.get(&format!("{here}/not-come")).await.json();
    let ids = listed["items"].as_array().unwrap().iter();
    let ids: Vec<_> = ids.map(|one| one["id"].clone()).collect();
    assert_eq!(ids.len(), 2, "{listed}");

    // No agent writes to several, whatever its role.
    let letters = format!("{here}/not-come/letters");
    let whom = json!({ "people": ids });
    let new = json!({ "agent": "robot", "role": "admin" });
    let made = place.browser.post(&format!("{here}/keys"), &new).await;
    let made = made.json();
    let asked = reqwest::Client::new()
        .post(format!("{}{letters}", place.server.base))
        .bearer_auth(made["secret"].as_str().unwrap())
        .json(&whom);
    let asked = asked.send().await.unwrap();
    assert_eq!(asked.status(), 403);
    let said: serde_json::Value = asked.json().await.unwrap();
    assert_eq!(said["code"], "for_people", "{said}");
    let started = "SELECT count(*) FROM audit_log WHERE kind = 'recovery_started'";
    assert_eq!(place.value(started).await, "0");

    let sent = place.browser.post(&letters, &whom).await;
    assert_eq!(sent.status, 200, "{}", sent.body);
    assert_eq!(sent.json()["sent"].as_array().unwrap().len(), 2);
    assert!(!sent.body.contains("/recover/"), "{}", sent.body);

    const ASKED: &str = "What should happen with how you signed in before?";
    let mia = recovery_link_in(&place.letter("mia@example.com", 0).await);
    let page = place.server.browser().get(&mia).await;
    assert!(page.body.contains(ASKED), "{}", page.body);

    let letter = place.letter("lee@example.com", 0).await;
    assert!(letter.contains("Choose how you sign in"), "{letter}");
    let lee = recovery_link_in(&letter);
    let mut browser = place.server.browser();
    for path in [lee.clone(), format!("{lee}/password")] {
        let page = browser.get(&path).await;
        assert!(!page.body.contains(ASKED), "{}", page.body);
        assert!(!page.body.contains("a new pass"), "{}", page.body);
    }
    let done = browser.make(&lee, json!({}), &mut Passkey::new()).await;
    assert_eq!(done.onward(), "/");
    let told = place.letter("lee@example.com", 1).await;
    assert!(told.contains("You can sign in now"), "{told}");
    assert!(!told.contains("before"), "{told}");

    // Lee is off the list, and gets no second letter.
    let counts = place.browser.get(&format!("{here}/not-come/counts")).await;
    assert_eq!(counts.json()["people"], 1, "{}", counts.body);
    let again = place.browser.post(&letters, &whom).await.json();
    let not_sent = again["not_sent"].as_array().unwrap().iter();
    let mut why: Vec<_> = not_sent.map(|one| one["code"].as_str().unwrap()).collect();
    why.sort_unstable();
    assert_eq!(why, ["has_come", "letter_on_its_way"], "{again}");
    assert_eq!(again["sent"], json!([]));
}

/// What the page says to do when a letter did not come brings another one, also while the first is still tried.
#[tokio::test]
async fn whoever_got_no_letter_gets_one_by_what_the_list_says_to_do() {
    let mut place = Place::with_a_password().await;
    let lee = brought(&place, "lee").await;
    place.mail.answer(Answers {
        letter: "450 4.7.1 quota for today",
        ..Answers::default()
    });
    let here = "/api/v1/organizations/northwind-dental";
    let (letters, whom) = (
        format!("{here}/not-come/letters"),
        json!({ "people": [lee] }),
    );
    let sent = place.browser.post(&letters, &whom).await.json();
    assert_eq!(sent["sent"].as_array().unwrap().len(), 1, "{sent}");
    let tried = "SELECT count(*) FROM jobs WHERE kind = 'send_recovery' AND last_error IS NOT NULL";
    until("it was refused", async || place.value(tried).await == "1").await;
    place.mail.answer(Answers::default());

    let again = place.browser.post(&letters, &whom).await.json();
    assert_eq!(
        again["not_sent"][0]["why"],
        "A letter was written to them already. Nobody here sees whether it came. If it did not, stop it on their page, and send another."
    );
    let own = format!("{here}/people/{lee}/recovery");
    assert_eq!(place.browser.delete(&own).await.status, 200);
    let again = place.browser.post(&letters, &whom).await.json();
    assert_eq!(again["sent"].as_array().unwrap().len(), 1, "{again}");
    let letter = place.letter("lee@example.com", 0).await;
    assert!(letter.contains("Choose how you sign in"), "{letter}");
}

const ASKED: &str = "What should happen with how you signed in before?";

/// Somebody whom a move brought without anything to sign in with. It gives their id in the organization.
async fn brought(place: &Place, name: &str) -> String {
    place
        .run(&format!(
            "INSERT INTO people (id, name) VALUES (md5('{name}')::uuid, '{name}');
            INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES (gen_random_uuid(), md5('{name}')::uuid, '{name}@example.com', now());
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
                SELECT md5('{name} here')::uuid, id, md5('{name}')::uuid, '{name}', '{name}@example.com', true
                FROM organizations;
            INSERT INTO known_elsewhere (organization_id, membership_id, person_id, place, id_there,
                    name_there, was_made)
                SELECT organization_id, id, person_id, 'authentik', '{name}', '{name}', true
                FROM memberships WHERE id = md5('{name} here')::uuid"
        ))
        .await;
    let id = format!("SELECT md5('{name} here')::uuid");
    place.value(&id).await
}

/// The same, and the link of the letter that an admin sent them.
async fn is_written_to(place: &mut Place, name: &str) -> String {
    let id = brought(place, name).await;
    let letters = "/api/v1/organizations/northwind-dental/not-come/letters";
    let whom = json!({ "people": [id] });
    let sent = place.browser.post(letters, &whom).await.json();
    assert_eq!(sent["sent"].as_array().unwrap().len(), 1, "{sent}");
    recovery_link_in(&place.letter(&format!("{name}@example.com"), 0).await)
}

/// Whoever reads their mail signs in by a code.
async fn comes_by_a_code(place: &Place, name: &str) -> Browser {
    let address = format!("{name}@example.com");
    let mut stranger = place.server.browser();
    let page = asks_for_a_code(&mut stranger, &address).await;
    let digits = digits_in(&place.letter(&address, 1).await);
    let done = stranger.fill_in(&page, &[("code", &digits)]).await;
    assert_eq!(done.onward(), "/");
    stranger
}

/// Refusal: whoever came as them between opening the link and the new way in does not stay unasked.
#[tokio::test]
async fn whoever_came_as_them_meanwhile_does_not_stay_without_a_question() {
    let mut place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let link = is_written_to(&mut place, "lee").await;
    let mut lee = place.server.browser();
    let page = lee.get(&link).await;
    assert!(!page.body.contains(ASKED), "{}", page.body);
    let form_before = page.form_token();
    let (form, asked) = lee.start(&link, json!({ "old": "nothing" })).await;

    let mut stranger = comes_by_a_code(&place, "lee").await;
    let mut theirs = Passkey::new();
    let name = json!({ "name": "Theirs" });
    let made = stranger.make("/passkeys/new", name, &mut theirs).await;
    assert!(made.status < 400, "{}", made.body);

    let made = Passkey::new().make(&asked["options"]);
    let done = lee.finish(&link, &form, &asked, made).await;
    assert_eq!(done.status, 409);
    assert_eq!(done.json()["code"], "recovery_asks_now");
    let passkeys = "SELECT count(*) FROM passkeys WHERE person_id = md5('lee')::uuid";
    assert_eq!(place.value(passkeys).await, "1");
    // So does a page from before, with either way in, and the link works on.
    let sent = json!({ "form": form_before, "data": { "old": "nothing" } });
    let again = lee.post(&format!("{link}/start"), &sent).await;
    assert_eq!(again.json()["code"], "recovery_asks_now");
    let typed = [("old", "nothing"), ("password", "nine quiet yellow trains")];
    let set = lee
        .send_in(&format!("{link}/password"), &form_before, &typed)
        .await;
    assert_eq!(set.status, 422);
    assert!(set.body.contains(ASKED), "{}", set.body);
    assert!(set.body.contains("Somebody may have signed in as you"));
    assert!(lee.get(&link).await.body.contains(ASKED));

    let remove = json!({ "old": "remove" });
    let done = lee.make(&link, remove, &mut Passkey::new()).await;
    assert_eq!(done.onward(), "/");
    assert_ne!(place.inside(&mut stranger).await, "in");
    assert_eq!(place.value(passkeys).await, "1");
}

/// Refusal: it is judged under the lock, so also whoever comes while the password is being set is asked about.
#[tokio::test]
async fn whoever_comes_while_the_password_is_set_is_asked_about() {
    let mut place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let link = is_written_to(&mut place, "lee").await;
    let mut lee = place.server.browser();
    let path = format!("{link}/password");
    let form = lee.get(&path).await.form_token();
    let mut holds = place.server.database.pool().begin().await.unwrap();
    sqlx::raw_sql(
        "SET LOCAL search_path = hallkeep;
        SET LOCAL session_replication_role = replica;
        SELECT FROM people WHERE id = md5('lee')::uuid FOR UPDATE;
        UPDATE known_elsewhere SET came_at = now() WHERE person_id = md5('lee')::uuid",
    )
    .execute(&mut *holds)
    .await
    .unwrap();
    let typed = [("old", "nothing"), ("password", "nine quiet yellow trains")];
    let waits = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'";
    let comes = async {
        until("it waits", async || place.value(waits).await != "0").await;
        holds.commit().await.unwrap();
    };
    let (set, ()) = tokio::join!(lee.send_in(&path, &form, &typed), comes);
    assert_eq!(set.status, 422);
    assert!(set.body.contains(ASKED), "{}", set.body);
    let passwords = "SELECT count(*) FROM passwords WHERE person_id = md5('lee')::uuid";
    assert_eq!(place.value(passwords).await, "0");
    let chosen = [("old", "remove"), ("password", "nine quiet yellow trains")];
    let set = lee.send_in(&path, &form, &chosen).await;
    assert_eq!(set.onward(), "/");
}

/// Refusal: whoever came by a code alone has set up nothing, and is signed in all the same. So it is asked.
#[tokio::test]
async fn whoever_came_by_a_code_alone_is_asked_about() {
    let mut place = Place::with_a_password().await;
    place.rules(ONE_STEP).await;
    let link = is_written_to(&mut place, "lee").await;
    let mut stranger = comes_by_a_code(&place, "lee").await;
    assert_eq!(place.inside(&mut stranger).await, "in");
    let mut lee = place.server.browser();
    assert!(lee.get(&link).await.body.contains(ASKED));
    let remove = json!({ "old": "remove" });
    let done = lee.make(&link, remove, &mut Passkey::new()).await;
    assert_eq!(done.onward(), "/");
    assert_ne!(place.inside(&mut stranger).await, "in");
}

/// Refusal: an organization is not told that somebody is disabled in the whole installation. They get no letter, and
/// the answers are those that everybody gets, and say who knows.
#[tokio::test]
async fn whoever_is_disabled_gets_no_letter_and_no_answer_says_so() {
    let mut place = Place::with_a_password().await;
    let lee = brought(&place, "lee").await;
    let here = "/api/v1/organizations/northwind-dental";
    let whom = json!({ "people": [lee] });
    let mut said = Vec::new();
    for disabled in ["now()", "NULL"] {
        let turn = "UPDATE people SET disabled_at";
        place
            .run(&format!(
                "{turn} = {disabled} WHERE id = (SELECT person_id FROM memberships WHERE id = '{lee}')"
            ))
            .await;
        let listed = place.browser.get(&format!("{here}/not-come")).await.body;
        let letters = format!("{here}/not-come/letters");
        let several = place.browser.post(&letters, &whom).await.body;
        place.all_sent().await;
        let own = format!("{here}/people/{lee}/recovery");
        assert_eq!(place.browser.delete(&own).await.status, 200);
        let one = place.browser.post(&own, &json!({})).await.body;
        place.all_sent().await;
        assert_eq!(place.browser.delete(&own).await.status, 200);
        assert!(one.contains("Whoever has been disabled"), "{one}");
        said.push((listed, several, one));
        let came = place
            .mail
            .letters()
            .iter()
            .any(|letter| letter.to == "lee@example.com");
        assert_eq!(came, disabled == "NULL");
    }
    assert_eq!(said[0], said[1]);
}
