//! Signing up to an app against the running program: who gets in, and that nobody learns who is known before the
//! digits (refusal R57).

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

#[path = "sign_up/agreed.rs"]
mod agreed;
#[path = "sign_up/by_domain.rs"]
mod by_domain;
#[path = "sign_up/fakes.rs"]
mod fakes;
#[path = "sign_up/known.rs"]
mod known;
#[path = "sign_up/own.rs"]
mod own;
#[path = "sign_up/set.rs"]
mod set;
mod support;
#[path = "../src/mail/test_server.rs"]
mod test_server;
#[path = "sign_up/who.rs"]
mod who;

use std::time::Duration;

use serde_json::json;
use support::{Browser, ISSUER, Page, Passkey, SESSION, Server, field};
use test_server::{Answers, Security, TestServer};
use tokio::time::{Instant, sleep};

const HERE: &str = "/api/v1/organizations/northwind-dental";
const OPS: &str = "ops@example.com";
const KIM: &str = "kim@example.com";
const NOT_OPEN: &str = "You cannot sign up here by yourself";

struct Place {
    server: Server,
    mail: TestServer,
    /// The owner of the organization that the app belongs to.
    owner: Browser,
}

impl Place {
    /// With an app, to which nobody can sign up yet.
    async fn new() -> Self {
        let mail = TestServer::start(Security::None, Answers::default()).await;
        let server = Server::start_with(Some(mail.port)).await;
        let (owner, _) = server.set_up().await;
        let place = Self {
            server,
            mail,
            owner,
        };
        place
            .run(
                "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    SELECT md5('notes')::uuid, o.id, i.id, 'notes', 'Notes' FROM organizations o, issuers i;
                INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                    SELECT organization_id, id, organization_id FROM apps;
                INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses)
                    SELECT organization_id, id, id, '{https://notes.example.com/callback}' FROM apps",
            )
            .await;
        place
    }

    /// With the app open to whoever signs up.
    async fn open() -> Self {
        let mut place = Self::new().await;
        let sent = json!({ "owner": OPS });
        let sign_up = format!("{HERE}/apps/notes/sign-up");
        let on = place.owner.post(&sign_up, &sent).await;
        assert_eq!(on.status, 200, "{}", on.body);
        place
    }

    fn with_letters_at_once(&mut self, letters: u16) {
        self.server.stop();
        self.server.letters_at_once = Some(letters);
        self.server.start_again();
        self.owner.base.clone_from(&self.server.base);
    }

    async fn run(&self, sql: &str) {
        self.server.database.run(sql).await;
    }

    async fn value(&self, sql: &str) -> String {
        self.server.database.value(sql).await
    }

    /// Opens the app as anybody can, which leads to signing in. Gives the way there.
    async fn opens_notes(&self, browser: &mut Browser) -> String {
        let app = self.value("SELECT md5('notes')::uuid").await;
        browser.get(&request_of(&app)).await.onward()
    }

    /// The page to sign up, by the link on the page to sign in.
    async fn signs_up(&self, browser: &mut Browser) -> String {
        let sign_in = self.opens_notes(browser).await;
        let page = browser.get(&sign_in).await;
        let to = sign_in.replace("/sign-in?", "/sign-up?");
        assert!(page.body.contains(&to), "{}", page.body);
        to
    }

    /// Asks for digits, and gives the page to type them on.
    async fn asks(&self, browser: &mut Browser, address: &str) -> String {
        let to = self.signs_up(browser).await;
        browser.fill_in(&to, &[("address", address)]).await.onward()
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

    async fn digits(&self, to: &str, before: usize) -> String {
        let letter = self.letter(to, before).await;
        digits_in(&letter).unwrap_or_else(|| panic!("{letter}"))
    }

    /// As far as the page that asks what they are called.
    async fn to_the_name(&self, browser: &mut Browser, address: &str, before: usize) -> String {
        let to = self.asks(browser, address).await;
        let digits = self.digits(address, before).await;
        let next = browser.fill_in(&to, &[("code", &digits)]).await.onward();
        assert!(next.contains("/name?request="), "{next}");
        next
    }

    /// Whether the app opens to whoever goes there.
    async fn is_opened(browser: &mut Browser, to: &str) -> bool {
        let page = browser.get(to).await;
        let to = page.header("location");
        page.status == 303 && to.starts_with("https://notes.example.com/callback?code=")
    }
}

/// What the app sends whoever opens it to.
fn request_of(app: &str) -> String {
    format!(
        "/oauth/authorize?client_id={app}&redirect_uri=https%3A%2F%2Fnotes.example.com%2Fcallback\
        &response_type=code&scope=openid+email&state=s&nonce=n&code_challenge_method=S256\
        &code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    )
}

fn digits_in(letter: &str) -> Option<String> {
    let mut lines = letter.lines().map(str::trim);
    let digits = lines.find(|line| line.len() == 6 && line.bytes().all(|b| b.is_ascii_digit()));
    digits.map(ToOwned::to_owned)
}

/// The people of the organization that was made for whoever signs up: address, whether they are there, role.
const THERE: &str =
    "SELECT coalesce(string_agg(concat_ws(' ', m.address, (m.ended_at IS NULL)::text,
        (SELECT string_agg(r.key, ',') FROM membership_roles h JOIN roles r ON r.id = h.role_id
            WHERE h.membership_id = m.id)), '; ' ORDER BY m.id), '')
    FROM memberships m JOIN organizations o ON o.id = m.organization_id
    WHERE o.title = 'Customers of Notes'";

#[tokio::test]
async fn somebody_new_signs_up_and_is_in_the_app() {
    let place = Place::open().await;
    let mut there = place.server.browser();
    let name = place
        .to_the_name(&mut there, "robin.new@example.com", 0)
        .await;
    // Nothing of them is kept before the last button, and nobody is signed in.
    assert_eq!(place.value(THERE).await, "");
    assert!(!there.cookies.contains_key(SESSION));
    let page = there.get(&name).await;
    assert!(
        page.body
            .contains("Northwind Dental sees who there uses Notes.")
    );
    let nameless = there.fill_in(&name, &[("name", " ")]).await;
    assert_eq!(nameless.status, 422);
    assert!(nameless.body.contains("Fill this in."));
    let sent = [("name", "Robin New"), ("given_name", "Robin")];
    let done = there.fill_in(&name, &sent).await;
    let on = done.onward();
    assert!(there.cookies.contains_key(SESSION));
    assert!(Place::is_opened(&mut there, &on).await, "{on}");
    assert_eq!(place.value(THERE).await, "robin.new@example.com true");

    // Twice with the same digits makes nobody, and the page says what to do.
    let again = there.get(&name).await;
    assert_eq!(again.status, 410);
    assert!(again.body.contains("These digits are over"));
    // They are nobody in the organization that the app belongs to.
    let in_ours =
        "SELECT count(*) FROM memberships m JOIN organizations o ON o.id = m.organization_id
        WHERE o.name = 'northwind-dental'";
    assert_eq!(place.value(in_ours).await, "1");
    // The next time they sign in as everybody does.
    let mut later = place.server.browser();
    let to = place.asks(&mut later, "robin.new@example.com").await;
    let letter = place.letter("robin.new@example.com", 1).await;
    assert!(letter.contains("you sign in with it already"), "{letter}");
    let digits = digits_in(&letter).unwrap();
    let on = later.fill_in(&to, &[("code", &digits)]).await.onward();
    assert!(Place::is_opened(&mut later, &on).await, "{on}");
    assert_eq!(place.value(THERE).await, "robin.new@example.com true");
}

/// Refusal: signing up leads into the customers' organization alone. An app that names another one is told of
/// nobody who came in by that, and its page to sign in does not offer it.
#[tokio::test]
async fn whoever_signs_up_gets_into_no_other_organization_that_the_app_names() {
    let place = Place::open().await;
    let id = |title: &str| format!("SELECT id FROM organizations WHERE title = '{title}'");
    let ours = place.value(&id("Northwind Dental")).await;
    let customers = place.value(&id("Customers of Notes")).await;
    for (named, address, is_in) in [(&ours, KIM, false), (&customers, "sam@example.com", true)] {
        let mut new = place.server.browser();
        let app = place.value("SELECT md5('notes')::uuid").await;
        let sign_in = format!("{}&organization={named}", request_of(&app));
        let sign_in = new.get(&sign_in).await.onward();
        let page = new.get(&sign_in).await;
        let request = sign_in.split_once("request=").unwrap().1;
        let sign_up = format!("/sign-up?request={}", request.split('&').next().unwrap());
        assert_eq!(page.body.contains("/sign-up?"), is_in, "{}", page.body);
        // By its address, which anybody can write.
        let digits_at = new
            .fill_in(&sign_up, &[("address", address)])
            .await
            .onward();
        let digits = place.digits(address, 0).await;
        let name = new.fill_in(&digits_at, &[("code", &digits)]).await.onward();
        let on = new.fill_in(&name, &[("name", "Sam Ito")]).await.onward();
        if is_in {
            assert!(Place::is_opened(&mut new, &on).await, "{on}");
            continue;
        }
        let refused = new.get(&on).await.onward();
        assert!(refused.starts_with("/no-access?"), "{refused}");
        let page = new.get(&refused).await;
        assert!(
            page.body.contains("You do not have access to Notes"),
            "{}",
            page.body
        );
        assert!(!page.body.contains("can sign up to"), "{}", page.body);
        let codes = "SELECT count(*) FROM auth_codes";
        assert_eq!(place.value(codes).await, "0");
    }
}

/// Otherwise the organization would have no owner, and their invitation would say that they belong there already.
#[tokio::test]
async fn the_first_owner_who_signs_up_before_opening_the_letter_is_the_owner() {
    let place = Place::open().await;
    let invitation = place.letter(OPS, 0).await;
    assert!(invitation.contains("Customers of Notes"), "{invitation}");
    let (_, link) = invitation
        .split_once(&format!("{ISSUER}/invitation/"))
        .unwrap();
    let link = link.split_whitespace().next().unwrap();
    let mut ops = place.server.browser();
    let name = place.to_the_name(&mut ops, OPS, 1).await;
    let page = ops.get(&name).await;
    let says = "You are invited to Customers of Notes, as its owner.";
    assert!(page.body.contains(says), "{}", page.body);
    let on = ops.fill_in(&name, &[("name", "Sam Ito")]).await.onward();
    assert!(Place::is_opened(&mut ops, &on).await, "{on}");
    assert_eq!(place.value(THERE).await, "ops@example.com true owner");
    let page = ops.get(&format!("/invitation/{link}")).await;
    assert_eq!(page.status, 404, "{}", page.body);
}

#[tokio::test]
async fn digits_are_good_only_in_the_browser_that_asked() {
    let place = Place::open().await;
    let mut there = place.server.browser();
    let to = place.asks(&mut there, "robin.new@example.com").await;
    let digits = place.digits("robin.new@example.com", 0).await;
    let typed = [("code", digits.as_str())];
    let mut other = place.server.browser();
    assert_eq!(other.fill_in(&to, &typed).await.status, 403);
    let name = there.fill_in(&to, &typed).await.onward();
    // Nor does the page after it open anywhere else.
    assert_eq!(other.get(&name).await.status, 410);
    let form = other.get("/sign-in").await.form_token();
    let sent = [("name", "Somebody Else")];
    assert_eq!(other.send_in(&name, &form, &sent).await.status, 410);
    // The digits of a sign-up are none to sign in with, and the other way round.
    let as_sign_in = to.replace("/sign-up/", "/sign-in/code/");
    assert_eq!(there.fill_in(&as_sign_in, &typed).await.status, 403);
    assert_eq!(place.value(THERE).await, "");

    // Nor does the page for a name open before the digits were right.
    let to = place.asks(&mut there, "kim.new@example.com").await;
    let name = to.replace('?', "/name?");
    assert_eq!(there.get(&name).await.status, 410);
    assert_eq!(there.send_in(&name, &form, &sent).await.status, 403);
    for _ in 0..5 {
        assert_eq!(there.fill_in(&to, &[("code", "12")]).await.status, 403);
    }
    let digits = place.digits("kim.new@example.com", 0).await;
    let late = there.fill_in(&to, &[("code", &digits)]).await;
    assert_ne!(late.status, 303, "{}", late.body);
}

/// Each of these happens after the digits were right and before the last button.
#[tokio::test]
async fn nobody_gets_in_by_what_was_so_a_moment_ago() {
    let mut place = Place::open().await;
    let sign_up = format!("{HERE}/apps/notes/sign-up");
    let mut there = place.server.browser();
    let name = place
        .to_the_name(&mut there, "robin.new@example.com", 0)
        .await;
    let form = there.get(&name).await.form_token();
    let sent = [("name", "Robin New")];
    let off = place.owner.delete(&sign_up).await;
    assert_eq!(off.status, 200, "{}", off.body);
    let refused = there.send_in(&name, &form, &sent).await;
    assert_eq!(refused.status, 404);
    assert!(refused.body.contains(NOT_OPEN), "{}", refused.body);
    assert!(!refused.body.contains("Go to my apps"), "{}", refused.body);
    // Nor is there a way in to begin with, by the link or without it.
    let sign_in = place.opens_notes(&mut there).await;
    let page = there.get(&sign_in).await;
    assert!(!page.body.contains("/sign-up"));
    let (to, its_form) = (sign_in.replace("/sign-in?", "/sign-up?"), page.form_token());
    for page in [
        there.get(&to).await,
        there.send_in(&to, &its_form, &[("address", KIM)]).await,
    ] {
        assert_eq!(page.status, 404);
        assert!(page.body.contains(NOT_OPEN));
    }

    assert_eq!(place.owner.post(&sign_up, &json!({})).await.status, 200);
    place.run("UPDATE apps SET disabled_at = now()").await;
    assert_eq!(there.send_in(&name, &form, &sent).await.status, 404);
    place.run("UPDATE apps SET disabled_at = NULL").await;
    // What they typed is still good.
    assert_eq!(place.value(THERE).await, "");
    let on = there.send_in(&name, &form, &sent).await.onward();
    assert!(Place::is_opened(&mut there, &on).await, "{on}");

    // An invitation that is ended meanwhile gives nobody a role any more.
    let mut ops = place.server.browser();
    let name = place.to_the_name(&mut ops, OPS, 1).await;
    assert!(ops.get(&name).await.body.contains("as its owner"));
    let form = ops.get(&name).await.form_token();
    place
        .run("UPDATE invitations SET revoked_at = now() WHERE used_at IS NULL")
        .await;
    ops.send_in(&name, &form, &[("name", "Sam Ito")])
        .await
        .onward();
    let who = place.value(THERE).await;
    assert_eq!(who, "robin.new@example.com true; ops@example.com true");
}

#[tokio::test]
async fn whoever_was_ended_there_is_told_only_after_the_digits() {
    let place = Place::open().await;
    let address = "robin.new@example.com";
    let mut there = place.server.browser();
    let name = place.to_the_name(&mut there, address, 0).await;
    there
        .fill_in(&name, &[("name", "Robin New")])
        .await
        .onward();
    place
        .run(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = now() WHERE address = 'robin.new@example.com'",
        )
        .await;
    let mut again = place.server.browser();
    let name = place.to_the_name(&mut again, address, 1).await;
    let page = again.get(&name).await;
    assert_eq!(page.status, 409);
    assert!(page.body.contains("You cannot sign up with this address"));
    // The form of the page before, which belongs to the same browser.
    let form = again.get(&name.replace("/name?", "?")).await.form_token();
    let sent = [("name", "Robin New")];
    assert_eq!(again.send_in(&name, &form, &sent).await.status, 409);
    assert_eq!(place.value(THERE).await, "robin.new@example.com false");
}

/// What a page says to whoever looks closely, but for what is another each time.
fn seen(page: &Page, address: &str) -> (u16, Vec<String>, String) {
    let mut body = page.body.replace(address, "ADDRESS");
    if let Some((_, form)) = page.body.split_once("name=\"form\" value=\"") {
        body = body.replace(form.split('"').next().unwrap(), "FORM");
    }
    let headers = page.headers.iter();
    let headers = headers
        .filter(|(name, _)| !["date", "location", "set-cookie"].contains(&name.as_str()))
        .map(|(name, value)| format!("{name}: {}", value.to_str().unwrap()));
    let set = page.headers.get_all("set-cookie").iter();
    let set = set.map(|cookie| {
        let (name, rest) = cookie.to_str().unwrap().split_once('=').unwrap();
        format!("{name} {}", rest.split_once(';').unwrap().1)
    });
    (page.status, headers.chain(set).collect(), body)
}

/// Somebody new, known, disabled (who is stuck), invited there, ended there and of a domain that cannot sign up: many of each, in turn. Nothing before the digits differs but
/// what the letter says, and one goes out to each.
#[tokio::test]
async fn nobody_learns_from_the_pages_who_is_known() {
    const EACH: usize = 125;
    const KINDS: [&str; 6] = ["fresh", "known", "stuck", "asked", "ended", "other"];
    let place = Place::open().await;
    place
        .run(
            "SET session_replication_role = replica;
            CREATE TABLE public.some AS SELECT kind || n AS called, md5(kind || n)::uuid AS id, kind
                FROM unnest(ARRAY['known', 'ended', 'stuck']) kind, generate_series(101, 225) n;
            INSERT INTO people (id, name) SELECT id, called FROM public.some;
            INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT gen_random_uuid(), id, called || '@example.com', now() FROM public.some;
            INSERT INTO memberships (id, organization_id, person_id, name, address, ended_at)
                SELECT gen_random_uuid(), o.id, s.id, s.called, s.called || '@example.com',
                    CASE s.kind WHEN 'ended' THEN now() END
                FROM public.some s, organizations o WHERE o.title = 'Customers of Notes';
            UPDATE people SET disabled_at = now() WHERE name LIKE 'stuck%';
            INSERT INTO invitations (id, organization_id, address, role_id, token_hash, created_at, expires_at)
                SELECT gen_random_uuid(), o.id, 'asked' || n || '@example.com', r.id,
                    sha256(('asked' || n)::bytea), now(), now() + interval '7 days'
                FROM generate_series(101, 225) n, organizations o
                JOIN roles r ON r.organization_id = o.id AND r.key = 'member' AND r.app_id IS NULL
                WHERE o.title = 'Customers of Notes';
            UPDATE sign_ups SET domains = '{example.com}', waits = true",
        )
        .await;
    let at = |which: usize| ["example.com", "example.net"][usize::from(KINDS[which] == "other")];
    let mut browsers = Vec::new();
    for _ in KINDS {
        let mut browser = place.server.browser();
        let to = place.signs_up(&mut browser).await;
        let form = browser.get(&to).await.form_token();
        browsers.push((browser, to, form));
    }
    let mut times = [const { Vec::new() }; 6];
    let mut first = None;
    for n in 101..101 + EACH {
        // So many are more than one network has.
        if n % 20 == 0 {
            place.run("DELETE FROM tries").await;
        }
        // Whoever comes first in a round is another each time, so that no kind has the best place.
        for turn in 0..KINDS.len() {
            let which = (turn + n) % KINDS.len();
            let (browser, to, form) = &mut browsers[which];
            let address = format!("{}{n}@{}", KINDS[which], at(which));
            let began = Instant::now();
            let sent = browser.send_in(to, form, &[("address", &address)]).await;
            times[which].push(began.elapsed());
            let digits = sent.onward();
            let page = browser.get(&digits).await;
            let wrong = browser.fill_in(&digits, &[("code", "")]).await;
            assert_eq!((sent.status, page.status, wrong.status), (303, 200, 403));
            // What is another each time: the code's id, the request's and the number to look it up by.
            let id = digits.split(['/', '?']).nth(2).unwrap().to_owned();
            let request = digits.split_once("request=").unwrap().1.to_owned();
            let number = wrong.body.split_once("give them this number: ");
            let number = number.unwrap().1.split('.').next().unwrap().to_owned();
            let look = [&sent, &page, &wrong].map(|page| {
                let (status, headers, body) = seen(page, &address);
                let body = body
                    .replace(&id, "ID")
                    .replace(&request, "REQUEST")
                    .replace(&number, "NUMBER");
                (status, headers, body)
            });
            match &first {
                None => first = Some(look),
                Some(first) => assert_eq!(&look, first, "{address}"),
            }
        }
    }
    let middle = times.map(|mut all| {
        all.sort_unstable();
        all[all.len() / 2]
    });
    println!("the middle of {EACH}: {KINDS:?} {middle:?}");
    let (least, most) = (middle.iter().min().unwrap(), middle.iter().max().unwrap());
    assert!(*most < *least * 2, "{middle:?}");

    // One letter to each, and it alone says who is known.
    for (which, kind) in KINDS.into_iter().enumerate() {
        let letter = place.letter(&format!("{kind}101@{}", at(which)), 0).await;
        let is_known = ["known", "stuck"].contains(&kind);
        assert_eq!(letter.contains("already"), is_known, "{letter}");
        // Nothing that does not hold for whoever cannot sign in, and no digits that would let nobody in.
        if kind == "stuck" {
            assert!(digits_in(&letter).is_none(), "{letter}");
            for promise in ["as you always do", "you sign in with it"] {
                assert!(!letter.contains(promise), "{letter}");
            }
        }
    }
    let letters = "SELECT count(*) FROM jobs WHERE kind = 'send_code'";
    assert_eq!(place.value(letters).await, (KINDS.len() * EACH).to_string());
}

/// It hits whoever has the address as well, so it says what is left to them, and codes to sign in are counted apart.
#[tokio::test]
async fn so_many_letters_go_to_one_address_and_then_it_says_when_the_next_can() {
    let place = Place::open().await;
    place
        .run("UPDATE person_emails SET verified_at = now(); UPDATE organizations SET rules =
            '{\"methods\":[\"passkey\",\"email_code\"],\"second_step\":false}' WHERE name = 'northwind-dental'")
        .await;
    let mut refused = Vec::new();
    for n in 0..7 {
        // Many addresses of one mailbox are one.
        let address = format!("robin+{n}@example.com");
        let mut browser = place.server.browser();
        let to = place.signs_up(&mut browser).await;
        let page = browser.fill_in(&to, &[("address", &address)]).await;
        if page.status != 303 {
            refused.push((n, page));
        }
    }
    let (at, page) = refused.first().expect("one is refused");
    assert_eq!((*at, page.status), (5, 429));
    assert!(
        page.body
            .contains("Letters enough went to this address today")
    );
    // It can be somebody who is disabled, or a stranger who asks.
    assert!(!page.body.contains("signs in as always"), "{}", page.body);
    assert!(
        page.body.contains("This holds up no sign-in"),
        "{}",
        page.body
    );
    let wait: u32 = page.header("retry-after").parse().unwrap();
    assert!((1..=4 * 3600).contains(&wait), "{wait}");
    // Nobody else is held up by it, and whoever is known signs in.
    let mut other = place.server.browser();
    let to = place.asks(&mut other, KIM).await;
    assert!(to.starts_with("/sign-up/"));
    let mut robin = place.server.browser();
    let sent = [("address", "robin@example.com")];
    let to = robin.fill_in("/sign-in/code", &sent).await.onward();
    let digits = place.digits("robin@example.com", 0).await;
    let on = robin.fill_in(&to, &[("code", &digits)]).await.onward();
    assert_eq!(on, "/");
}

/// Digits that were right give back what the letter took from the address and the app, and not from the network: a
/// script that reads its own mail types every code. Whoever is held up by others is told that it is not them.
#[tokio::test]
async fn so_many_letters_go_out_for_one_network_and_for_one_app() {
    let mut place = Place::open().await;
    let left = async |place: &Place, kind: &str| {
        let sql = format!(
            "SELECT string_agg(held_until::text, ' ' ORDER BY held_until) FROM tries
            WHERE kind = '{kind}' AND held_until > '-infinity'"
        );
        place.value(&sql).await
    };
    let kinds = [
        "sign_up_from",
        "sign_up_domain",
        "sign_up_letter",
        "sign_up_of_app",
        "sign_up_share",
        "sign_up_site",
        "sign_up_of_all",
        "sign_up_site_of_all",
    ];
    let mut browser = place.server.browser();
    let to = place.asks(&mut browser, KIM).await;
    let digits = place.digits(KIM, 0).await;
    let mut sent = Vec::new();
    for kind in kinds {
        sent.push(left(&place, kind).await);
    }
    browser.fill_in(&to, &[("code", &digits)]).await.onward();
    let is_kept = [true, true, false, false, false, false, false, false];
    for ((kind, before), kept) in kinds.into_iter().zip(sent).zip(is_kept) {
        assert_eq!(left(&place, kind).await == before, kept, "{kind}");
    }

    let used_up = [
        ("sign_up_of_app", "Many are signing up just now"),
        ("sign_up_of_all", "Many are signing up just now"),
        ("sign_up_share", "Many are signing up from where you are"),
        ("sign_up_site", "Many are signing up from where you are"),
        (
            "sign_up_site_of_all",
            "Many are signing up from where you are",
        ),
        ("sign_up_domain", "Many are signing up from where you are"),
        ("sign_up_from", "Many are signing up from where you are"),
    ];
    // The next one has to be there still: what is all left again is forgotten a moment after the program starts.
    place
        .run("CREATE RULE kept AS ON DELETE TO tries DO INSTEAD NOTHING")
        .await;
    for (kind, title) in used_up {
        let all = format!(
            "UPDATE tries SET held_until = now() + interval '9 minutes 30 seconds'
            WHERE kind = '{kind}' AND held_until > '-infinity'"
        );
        place.run(&all).await;
        if kind == "sign_up_of_all" {
            place.run(FLOODED).await;
        }
        let mut other = place.server.browser();
        let to = place.signs_up(&mut other).await;
        let page = other.fill_in(&to, &[("address", "new@example.com")]).await;
        assert_eq!(page.status, 429, "{kind}: {}", page.body);
        assert!(page.body.contains(title), "{}", page.body);
        assert!(page.body.contains("in 10 minutes"), "{}", page.body);
        // A program is told the same as a person.
        assert_eq!(page.header("retry-after"), "600", "{kind}");
        assert!(page.body.contains("Nothing is wrong with your address"));
        // Where several hold it back it says one of them, so only the next one does after this. All of it is back: a
        // network has less of an app that is short.
        place
            .run(&all.replace("+ interval '9 minutes 30 seconds'", "- interval '30 days'"))
            .await;
        place.server.start_again();
    }
    let letters = "SELECT count(*) FROM jobs WHERE kind = 'send_code'";
    assert_eq!(place.value(letters).await, "1");
}

/// The app has 200 of its thousand letters open, and so more than those that are spared.
const FLOODED: &str = "UPDATE tries SET held_until = now() - 799 * interval '86.4 seconds'
    WHERE kind = 'sign_up_of_app' AND held_until > '-infinity'
        AND held_until = (SELECT min(held_until) FROM tries WHERE kind = 'sign_up_of_app')";

/// Refusal: what all apps have together is used up by a flood of some, and the others have a tenth of their own then.
/// Whoever is held back at one that is flooded does not learn whether it is that one or all.
#[tokio::test]
async fn a_flood_of_one_app_keeps_nobody_out_of_another() {
    let mut place = Place::open().await;
    let mut browser = place.server.browser();
    place.asks(&mut browser, KIM).await;
    place.run(FLOODED).await;
    with_wiki(&mut place).await;
    let wiki = place.value("SELECT md5('wiki')::uuid").await;
    let there = browser.get(&request_of(&wiki)).await.onward();
    let there = there.replace("/sign-in?", "/sign-up?");
    let page = browser.fill_in(&there, &[("address", KIM)]).await;
    assert_eq!(page.status, 303, "{}", page.body);
    // For the network and for everybody, whichever app it is for.
    let of_all = "SELECT count(*) FROM tries WHERE kind = 'sign_up_of_all'";
    assert_eq!(place.value(of_all).await, "2");

    let here = place.signs_up(&mut browser).await;
    let mut said = Vec::new();
    for (kind, which) in [
        // The network has a count of its own under it, which began less long ago.
        ("sign_up_of_all", "held_until < now() - interval '2 hours'"),
        ("sign_up_of_app", "true"),
    ] {
        place
            .run(&format!(
                "UPDATE tries SET held_until = now() + interval '9 minutes 30 seconds'
                WHERE kind = '{kind}' AND {which}"
            ))
            .await;
        let page = browser
            .fill_in(&here, &[("address", "new@example.com")])
            .await;
        assert_eq!(page.status, 429, "{kind}: {}", page.body);
        assert!(page.body.contains("Many are signing up just now"));
        let number = page.body.split_once("give them this number: ");
        let number = number.map(|(_, rest)| rest.split('.').next().unwrap().to_owned());
        let (_, _, body) = seen(&page, "new@example.com");
        said.push(body.replace(&number.unwrap_or_default(), "NUMBER"));
        // What was just said of the one is not remembered of the other.
        if kind == "sign_up_of_all" {
            let page = browser
                .fill_in(&there, &[("address", "new@example.com")])
                .await;
            assert_eq!(page.status, 303, "{}", page.body);
        }
        place.server.start_again();
        browser.base.clone_from(&place.server.base);
    }
    assert_eq!(said[0], said[1]);
}

/// Refusal: digits give back the letter that they came in, and no other, however often they are typed.
#[tokio::test]
async fn the_same_digits_give_back_one_letter() {
    let place = Place::open().await;
    let left = "SELECT extract(epoch FROM max(held_until))::bigint FROM tries
        WHERE kind = 'sign_up_of_app' AND held_until > '-infinity'";
    let left = async || place.value(left).await.parse::<i64>().unwrap();
    let (mut kim, mut robin) = (place.server.browser(), place.server.browser());
    place.asks(&mut robin, "robin.new@example.com").await;
    let one = left().await;
    let to = place.asks(&mut kim, KIM).await;
    let both = left().await;
    assert!(both > one, "{one} {both}");
    let digits = place.digits(KIM, 0).await;
    for n in 0..4 {
        kim.fill_in(&to, &[("code", &digits)]).await.onward();
        assert_eq!(left().await, one, "typed {} times", n + 1);
    }
}

/// No letter went to them, so they are not told later that enough of them did, wherever they try from. Nor does it
/// cost those who share their network.
#[tokio::test]
async fn whoever_is_turned_away_for_the_app_has_used_up_no_letter_of_theirs() {
    let mut place = Place::open().await;
    let mut browser = place.server.browser();
    place.asks(&mut browser, KIM).await;
    // Else it is as good as unused after ten seconds, and what is given back then is written down as another time.
    place
        .run("UPDATE tries SET held_until = now() - interval '10 minutes' WHERE kind = 'sign_up_from'")
        .await;
    let network = "SELECT held_until FROM tries WHERE kind = 'sign_up_from'";
    let before = place.value(network).await;
    let used_up = "UPDATE tries SET held_until = now() + interval '1 hour'
        WHERE kind = 'sign_up_of_app' AND held_until > '-infinity'";
    place.run(used_up).await;
    let to = place.signs_up(&mut browser).await;
    let robin = [("address", "robin.new@example.com")];
    for n in 0..7 {
        // What this copy of the program remembers of a refusal, it does not count at all.
        place.server.start_again();
        browser.base.clone_from(&place.server.base);
        let page = browser.fill_in(&to, &robin).await;
        assert_eq!(page.status, 429, "{n}: {}", page.body);
        let says = "Many are signing up just now";
        assert!(page.body.contains(says), "{n}: {}", page.body);
    }
    assert_eq!(place.value(network).await, before);
    place
        .run("UPDATE tries SET held_until = now() WHERE kind = 'sign_up_of_app'")
        .await;
    place.server.start_again();
    browser.base.clone_from(&place.server.base);
    let sent = browser.fill_in(&to, &robin).await;
    assert_eq!(sent.status, 303, "{}", sent.body);
    place.letter("robin.new@example.com", 0).await;
}

/// Everybody who signs up to one organization waits in one line of 100. A network that sends more than its share
/// is told so at once, takes no place there, and somebody from elsewhere finds one.
#[tokio::test(flavor = "multi_thread")]
async fn no_network_fills_the_line_of_those_who_sign_up() {
    const SENT: usize = 120;
    let place = Place::open().await;
    let mut browser = place.server.browser();
    let to = place.to_the_name(&mut browser, KIM, 0).await;
    let form = browser.get(&to).await.form_token();
    // Digits of this browser that are good, for as many mailboxes.
    let more = format!(
        "INSERT INTO email_codes (id, browser_hash, address, purpose, sealed, app_id, shown_until, expires_at)
            SELECT md5('code' || n)::uuid, browser_hash, 'new' || n || '@example.com', purpose, sealed, app_id,
                shown_until, expires_at
            FROM email_codes, generate_series(1, {SENT}) n"
    );
    place.run(&more).await;
    let (_, request) = to.split_once('?').unwrap();
    let mut codes = Vec::new();
    for n in 1..=SENT {
        let code = place.value(&format!("SELECT md5('code{n}')::uuid")).await;
        codes.push(format!("/sign-up/{code}/name?{request}"));
    }
    let holds = "BEGIN;
        SELECT FROM organizations WHERE title = 'Customers of Notes' FOR UPDATE;
        SELECT pg_sleep(6);
        COMMIT";
    let begun = "SELECT count(*) FROM pg_stat_activity
        WHERE datname = current_database() AND wait_event = 'PgSleep'";
    let sends = async {
        while place.value(begun).await == "0" {
            sleep(Duration::from_millis(10)).await;
        }
        let mut all = tokio::task::JoinSet::new();
        for code in codes {
            let (mut browser, form) = (browser.clone(), form.clone());
            all.spawn(async move { browser.send_in(&code, &form, &[("name", "Robin")]).await });
        }
        all.join_all().await
    };
    let ((), pages) = tokio::join!(place.server.database.run(holds), sends);
    let held: Vec<_> = pages.iter().filter(|page| page.status == 429).collect();
    for page in &held {
        let says = "Try again in a moment";
        assert!(page.body.contains(says), "{}", page.body);
    }

    // Whoever waited in vain is not in, is not told that they are, and has their digits still.
    let waited: Vec<_> = pages.iter().filter(|page| page.status == 503).collect();
    assert_eq!(waited.len() + held.len(), SENT, "nobody could get in");
    // One more each half second, and they may come over some. A very busy machine has no turn to count some others.
    assert!((1..=65).contains(&waited.len()), "{}", waited.len());
    for page in waited {
        assert!(!page.body.contains("signed up"), "{}", page.body);
    }
    assert_eq!(place.value(THERE).await, "");
    // Nor has it cost their domain anything: it has all of its 500, of which one comes back each minute.
    let used = "SELECT count(*) FROM tries
        WHERE kind = 'sign_up_of_domain' AND held_until > now() - interval '498 minutes 30 seconds'";
    assert_eq!(place.value(used).await, "0");
    let good = "SELECT count(*) FROM email_codes WHERE used_at IS NULL AND shown_until > now()";
    assert_eq!(place.value(good).await, (SENT + 1).to_string());
    assert!(!browser.cookies.contains_key(SESSION));
    place.run("DELETE FROM tries WHERE kind = 'sign_up'").await;
    // What this copy of the program remembers of a refusal.
    sleep(Duration::from_secs(11)).await;
    let on = browser.send_in(&to, &form, &[("name", "Kim")]).await;
    assert!(on.body.contains("Going on to Notes"), "{}", on.body);
    assert_eq!(place.value(THERE).await, "kim@example.com true");
}

/// While Hallkeep has no turn left to count a try, whoever presses a button once is not told that they, or others
/// where they are, tried too often, nor that letters enough went to them.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_has_no_turn_to_be_counted_is_not_told_that_they_tried_too_often() {
    let mut place = Place::open().await;
    place.server.restart_behind_a_proxy();
    let mut browser = place.server.browser();
    let to = place.to_the_name(&mut browser, KIM, 0).await;
    let form = browser.get(&to).await.form_token();
    let (_, request) = to.split_once('?').unwrap();
    let mut letter = place.server.browser();
    let sign_up = place.signs_up(&mut letter).await;
    let letters = letter.get(&sign_up).await.form_token();
    let holds = "BEGIN; LOCK TABLE tries; SELECT pg_sleep(8); COMMIT";
    let begun = "SELECT count(*) FROM pg_stat_activity
        WHERE datname = current_database() AND wait_event = 'PgSleep'";
    let sends = async {
        while place.value(begun).await == "0" {
            sleep(Duration::from_millis(10)).await;
        }
        let mut all = tokio::task::JoinSet::new();
        for n in 0..40 {
            // Each from a network of their own, whose tries are counted by themselves.
            let from: reqwest::header::HeaderValue = format!("198.51.{n}.1").parse().unwrap();
            let (mut browser, form) = (browser.clone(), form.clone());
            browser.headers.insert("x-forwarded-for", from.clone());
            let id = format!("01890a5d-ac96-774b-bcce-b302099a{n:04}");
            let to = format!("/sign-up/{id}/name?{request}");
            all.spawn(async move { browser.send_in(&to, &form, &[("name", "Robin")]).await });
            let (mut letter, form, to) = (letter.clone(), letters.clone(), sign_up.clone());
            letter.headers.insert("x-forwarded-for", from);
            all.spawn(async move {
                let address = format!("new{n}@example.com");
                letter.send_in(&to, &form, &[("address", &address)]).await
            });
        }
        all.join_all().await
    };
    let ((), pages) = tokio::join!(place.server.database.run(holds), sends);
    let mut told = std::collections::BTreeMap::new();
    for page in &pages {
        let title = page.body.split("<h1>").nth(1).unwrap_or_default();
        let title = title.split("</h1>").next().unwrap_or_default().to_owned();
        *told.entry((page.status, title)).or_insert(0) += 1;
    }
    let moment = (429, "Try again in a moment".to_owned());
    assert!(told.contains_key(&moment), "{told:?}");
    assert!(
        told.keys().all(|one| one.0 == 503 || *one == moment),
        "{told:?}"
    );
}

#[tokio::test]
async fn without_a_mail_server_nobody_can_sign_up() {
    let mut place = Place::open().await;
    place.server.restart_with(None);
    let base = place.server.base.clone();
    let mut there = place.server.browser();
    let sign_in = place.opens_notes(&mut there).await;
    assert!(!there.get(&sign_in).await.body.contains("/sign-up"));
    let to = sign_in.replace("/sign-in?", "/sign-up?");
    assert_eq!(there.get(&to).await.status, 404);
    place.owner.base = base;
    let sign_up = format!("{HERE}/apps/notes/sign-up");
    place.owner.delete(&sign_up).await;
    let on = place.owner.post(&sign_up, &json!({})).await;
    assert_eq!(on.code(), "no_mail_server", "{}", on.body);
    let shows = place.owner.get(&sign_up).await.json();
    assert_eq!(shows["open"], false);
}

#[tokio::test]
async fn it_is_turned_on_once_somebody_owns_where_they_go() {
    let mut place = Place::new().await;
    let sign_up = format!("{HERE}/apps/notes/sign-up");
    let shows = place.owner.get(&sign_up).await.json();
    assert_eq!(
        (&shows["open"], &shows["organization"]),
        (&json!(false), &json!(null))
    );
    let nobody = place.owner.post(&sign_up, &json!({})).await;
    assert_eq!(nobody.status, 422, "{}", nobody.body);
    assert_eq!(
        nobody.json()["faults"][0]["field"],
        "owner",
        "{}",
        nobody.body
    );
    assert_eq!(place.value("SELECT count(*) FROM organizations").await, "1");
    let on = place
        .owner
        .post(&sign_up, &json!({ "owner": OPS }))
        .await
        .json();
    assert_eq!(on["open"], true);
    assert_eq!(on["organization"]["title"], "Customers of Notes");
    assert_eq!(on["notes"][0]["code"], "owner_is_invited");
    let off = place.owner.delete(&sign_up).await.json();
    assert_eq!(
        (&off["open"], &off["organization"]),
        (&json!(false), &on["organization"])
    );
    let again = place.owner.post(&sign_up, &json!({})).await.json();
    assert_eq!(
        (&again["open"], &again["organization"]),
        (&json!(true), &on["organization"])
    );
    assert_eq!(place.value("SELECT count(*) FROM organizations").await, "2");
}

/// Strangers come in from then on, so an organization that lets its agents do everything else without a word does
/// not let them do this.
#[tokio::test]
async fn an_agent_lets_people_sign_up_only_with_a_persons_yes() {
    let mut place = Place::new().await;
    place
        .run("UPDATE organizations SET agents_need_approval = false")
        .await;
    let new = json!({ "agent": "ops-agent", "role": "admin" });
    let key = place.owner.post(&format!("{HERE}/keys"), &new).await.json();
    let mut agent = place.server.browser();
    let key = format!("Bearer {}", key["secret"].as_str().unwrap());
    agent.headers.insert("authorization", key.parse().unwrap());
    let sign_up = format!("{HERE}/apps/notes/sign-up");
    let there = "SELECT concat((SELECT count(*) FROM organizations), ' ',
        (SELECT count(*) FROM sign_ups WHERE on_since IS NOT NULL))";
    let sent = json!({ "owner": OPS });
    let asked = agent.post(&sign_up, &sent).await;
    assert_eq!(asked.status, 202, "{}", asked.body);
    assert_eq!(place.value(there).await, "1 0");
    let asked = asked.json();
    let page = asked["approval"]["page"].as_str().unwrap();
    let page = page.strip_prefix(ISSUER).unwrap().to_owned();
    let shown = place.owner.get(&page).await;
    for said in [
        "asks to let anybody sign up to",
        "Let anybody who has an email address sign up to the app",
        "Customers of Notes",
        "people whose membership here you ended",
    ] {
        assert!(shown.body.contains(said), "{said}: {}", shown.body);
    }
    for other in ["to a new customer", "decides who of its people"] {
        assert!(!shown.body.contains(other), "{other}: {}", shown.body);
    }
    // What is made then has another id than what was shown, and is the same for all that.
    let seen = field(&shown.body, "seen");
    let yes = [("seen", seen.as_str()), ("answer", "yes")];
    let done = place.owner.send_in(&page, &shown.form_token(), &yes).await;
    assert_eq!(done.status, 303, "{}", done.body);
    assert_eq!(place.value(there).await, "2 1");
    assert!(place.letter(OPS, 0).await.contains("Customers of Notes"));

    // To stop it needs no word. To begin again does.
    assert_eq!(agent.delete(&sign_up).await.status, 200);
    assert_eq!(place.value(there).await, "2 0");
    assert_eq!(agent.post(&sign_up, &json!({})).await.status, 202);
    assert_eq!(place.value(there).await, "2 0");
}

/// What is allowed is looked at once more behind the lock. Whoever lost their role in between and is signed in is
/// told to sign in again, and not to ask for a key.
#[tokio::test]
async fn a_person_who_may_no_more_is_told_what_helps_a_person() {
    let mut place = Place::open().await;
    let sign_up = format!("{HERE}/apps/notes/sign-up");
    let takes = "BEGIN;
        SELECT FROM organizations WHERE name = 'northwind-dental' FOR UPDATE;
        SET LOCAL session_replication_role = replica;
        DELETE FROM membership_roles;
        SELECT pg_sleep(2);
        COMMIT";
    let begun = "SELECT count(*) FROM pg_stat_activity
        WHERE datname = current_database() AND wait_event = 'PgSleep'";
    let asks = async {
        while place.server.database.value(begun).await == "0" {
            sleep(Duration::from_millis(10)).await;
        }
        place.owner.delete(&sign_up).await
    };
    let ((), refused) = tokio::join!(place.server.database.run(takes), asks);
    assert_eq!(refused.code(), "not_permitted", "{}", refused.body);
    let fix = refused.json()["fix"].as_str().unwrap().to_owned();
    assert!(fix.starts_with("Sign in again"), "{fix}");
    assert!(!fix.contains("key"), "{fix}");
}

/// With a second app, Wiki, which has customers of its own. Gives the short name of their organization.
async fn with_wiki(place: &mut Place) -> String {
    place
        .run(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT md5('wiki')::uuid, o.id, i.id, 'wiki', 'Wiki' FROM organizations o, issuers i
                WHERE o.name = 'northwind-dental';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT organization_id, id, organization_id FROM apps WHERE name = 'wiki';
            INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses)
                SELECT organization_id, id, id, '{https://notes.example.com/callback}' FROM apps
                WHERE name = 'wiki'",
        )
        .await;
    let sign_up = format!("{HERE}/apps/wiki/sign-up");
    let on = place.owner.post(&sign_up, &json!({ "owner": OPS })).await;
    assert_eq!(on.status, 200, "{}", on.body);
    let theirs = "SELECT name FROM organizations WHERE title = 'Customers of Wiki'";
    place.value(theirs).await
}

/// Signs up to an app with digits alone, and is in it.
async fn signs_up_to(place: &Place, app: &str, address: &str, before: usize) -> Browser {
    let mut browser = place.server.browser();
    let app = place.value(&format!("SELECT md5('{app}')::uuid")).await;
    let sign_in = browser.get(&request_of(&app)).await.onward();
    let to = sign_in.replace("/sign-in?", "/sign-up?");
    let to = browser.fill_in(&to, &[("address", address)]).await.onward();
    let digits = place.digits(address, before).await;
    let name = browser.fill_in(&to, &[("code", &digits)]).await.onward();
    assert!(name.contains("/name?request="), "{name}");
    let on = browser.fill_in(&name, &[("name", "Robin New")]).await;
    assert!(Place::is_opened(&mut browser, &on.onward()).await);
    browser
}

/// The same moment for the database and for this machine, whose clocks need not agree to the second.
const ENDED_A_MINUTE_AGO: &str = "SET session_replication_role = replica;
    UPDATE organization_ends SET ended_at = ended_at - interval '1 minute'";

/// What it says of whoever may be here as two people. Neither whose the address was nor what would move it: that
/// person may never have read the mail there.
fn names_and_moves_nothing(said: &str) {
    for never in [
        "hallkeep vouch",
        "--take-back",
        "--yes",
        "back to them",
        "the address of",
    ] {
        assert!(!said.contains(never), "{never}: {said}");
    }
    asks_both(said);
}

/// Refusal: a yes of whoever reads the mail alone, who can get into somebody else's place by it, or of whoever is at
/// the organization alone, who gets the address by it.
fn asks_both(said: &str) {
    for never in ["not who is named here", "Do not ask the person"] {
        assert!(!said.contains(never), "{never}: {said}");
    }
    for asked in [
        "Write to the address itself",
        "by another way than that address",
        "neither is enough alone",
        "says no or cannot be reached, change nothing",
    ] {
        assert!(said.contains(asked), "{asked}: {said}");
    }
}

/// Robin belonged only to the organization that ended, and signed up elsewhere before it came back. Whoever brings
/// it back is told, and what the README says then has Robin be who they were.
#[tokio::test]
async fn whoever_began_anew_elsewhere_is_named_when_their_organization_is_back() {
    const ROBIN: &str = "robin.new@example.com";
    const HOME: &str = "robin.home@example.com";
    let mut place = Place::open().await;
    let theirs = with_wiki(&mut place).await;
    let theirs = theirs.as_str();
    let command = |more: &[&str]| support::run(&place.server.database, more);
    let was =
        "SELECT m.person_id FROM memberships m JOIN organizations o ON o.id = m.organization_id
        WHERE o.title = 'Customers of Wiki' AND m.address = 'robin.new@example.com'";
    let mut first = signs_up_to(&place, "wiki", ROBIN, 0).await;
    let mut kim = signs_up_to(&place, "wiki", KIM, 0).await;
    let was = place.value(was).await;
    // Robin has shown a second address too.
    let home = format!(
        "INSERT INTO person_emails (id, person_id, address, verified_at)
        VALUES (gen_random_uuid(), '{was}', '{HOME}', now())"
    );
    place.run(&home).await;

    // Before the end, whoever ends it reads that this can come about.
    let (good, said) = command(&["end-organization", theirs]);
    assert!(
        !good && said.contains("can begin elsewhere as somebody new"),
        "{said}"
    );
    assert!(command(&["end-organization", theirs, "--yes"]).0);
    place.run(ENDED_A_MINUTE_AGO).await;
    signs_up_to(&place, "notes", ROBIN, 1).await;
    signs_up_to(&place, "notes", HOME, 0).await;

    let (good, said) = command(&["end-organization", theirs, "--take-back"]);
    assert!(good, "{said}");
    names_and_moves_nothing(&said);
    // One person, whatever they have.
    assert!(said.contains("1 person here"), "{said}");
    let both = format!("Robin New: {HOME}, {ROBIN}");
    assert!(said.contains(&both), "{said}");
    assert!(!said.contains(KIM), "{said}");
    assert!(said.contains("may be signed out"), "{said}");
    assert_ne!(first.get("/api/v1/me").await.status, 200);
    assert_eq!(kim.get("/api/v1/me").await.status, 200);

    // The README's two steps, and Robin is again who they were.
    let readme = include_str!("../../../README.md");
    let about = |line: &&str| line.starts_with("**Somebody who is here as two people.**");
    asks_both(readme.lines().find(about).unwrap());
    for step in [
        "hallkeep vouch robin@example.com --take-back",
        "hallkeep vouch robin@example.com --organization northwind",
    ] {
        assert!(readme.contains(&format!("`{step}`")), "{step}");
    }
    assert!(command(&["vouch", ROBIN, "--take-back"]).0);
    // Where the second refuses, the new one can have it again.
    let new = "SELECT o.name FROM organizations o WHERE o.title = 'Customers of Notes'";
    let new = place.value(new).await;
    let (good, said) = command(&["vouch", ROBIN, "--organization", &new, "--yes"]);
    assert!(good, "{said}");
    assert!(command(&["vouch", ROBIN, "--take-back"]).0);
    let gives = ["vouch", ROBIN, "--organization", theirs];
    let (good, said) = command(&gives);
    assert!(!good && said.contains("[not_sure]"), "{said}");
    assert!(command(&[&gives[..], &["--yes"]].concat()).0);
    let mut last = place.server.browser();
    let page = last.fill_in("/sign-in/code", &[("address", ROBIN)]).await;
    let digits = place.digits(ROBIN, 2).await;
    let page = last.fill_in(&page.onward(), &[("code", &digits)]).await;
    assert_eq!(page.status, 303, "{}", page.body);
    let who =
        "SELECT person_id FROM sessions WHERE revoked_at IS NULL ORDER BY created_at DESC LIMIT 1";
    assert_eq!(place.value(who).await, was);
}

/// Refusal: an admin invited an address and passed the link on, so that whoever joined never showed that they read
/// the mail there. Whoever does showed it elsewhere since. Nothing that is printed hands it to the first.
#[tokio::test]
async fn an_address_that_was_only_typed_is_not_said_to_have_been_theirs() {
    const ROBIN: &str = "robin.new@example.com";
    let place = Place::open().await;
    let command = |more: &[&str]| support::run(&place.server.database, more);
    let made = [
        "organization",
        "create",
        "Southwind",
        "--owner",
        "eve@example.com",
    ];
    let (good, said) = command(&made);
    assert!(good, "{said}");
    let link = support::link_in(&said).unwrap();
    let mut eve = place.server.browser();
    let done = eve
        .make(&link, json!({ "name": "Eve Lund" }), &mut Passkey::new())
        .await;
    assert_eq!(done.status, 200, "{}", done.body);
    let new = json!({ "address": ROBIN, "send": false });
    let invitations = "/api/v1/organizations/southwind/invitations";
    let made = eve.post(invitations, &new).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = made.json()["link"].as_str().unwrap().to_owned();
    let link = link.strip_prefix(ISSUER).unwrap();
    let mut planted = place.server.browser();
    let done = planted
        .make(link, json!({ "name": "Robin New" }), &mut Passkey::new())
        .await;
    assert_eq!(done.status, 200, "{}", done.body);
    assert!(command(&["end-organization", "southwind", "--yes"]).0);
    place.run(ENDED_A_MINUTE_AGO).await;
    let mut robin = signs_up_to(&place, "notes", ROBIN, 0).await;

    let (good, said) = command(&["end-organization", "southwind", "--take-back"]);
    assert!(
        good && said.contains(&format!("Robin New: {ROBIN}")),
        "{said}"
    );
    names_and_moves_nothing(&said);
    assert!(said.contains("does not know whether"), "{said}");
    // Whoever is named can still be signed in, so it is not said that they are out.
    assert_eq!(planted.get("/api/v1/me").await.status, 200);
    assert_eq!(robin.get("/api/v1/me").await.status, 200);
}

/// Nobody is named for whom nothing went, and a program reads who it is as well. The organization is back also when
/// it cannot be found out, and then that is said.
#[tokio::test]
async fn whoever_brings_one_back_is_told_when_nobody_began_anew_and_when_that_is_not_known() {
    const ROBIN: &str = "robin.new@example.com";
    let mut place = Place::open().await;
    let theirs = with_wiki(&mut place).await;
    let theirs = theirs.as_str();
    let command = |more: &[&str]| support::run(&place.server.database, more);
    signs_up_to(&place, "wiki", ROBIN, 0).await;
    let end = ["end-organization", theirs, "--yes"];
    let back = ["end-organization", theirs, "--take-back"];
    let back_json = ["end-organization", theirs, "--take-back", "--json"];
    let read = |said: &str| serde_json::from_str::<serde_json::Value>(said).unwrap();

    assert!(command(&end).0);
    let (good, said) = command(&back);
    assert!(
        good && said.contains("still is where that has not run out"),
        "{said}"
    );
    assert!(
        !said.contains("named below") && !said.contains("somebody else"),
        "{said}"
    );
    assert!(command(&end).0);
    let (good, said) = command(&back_json);
    assert!(good, "{said}");
    assert_eq!(read(&said)["maybe_two_people"], json!([]), "{said}");

    assert!(command(&end).0);
    place.run(ENDED_A_MINUTE_AGO).await;
    signs_up_to(&place, "notes", ROBIN, 1).await;
    let (good, said) = command(&back_json);
    assert!(good, "{said}");
    let theirs_too = json!([{ "name": "Robin New", "addresses": [ROBIN] }]);
    assert_eq!(read(&said)["maybe_two_people"], theirs_too, "{said}");

    // Refusal: it does not say that nobody did when it could not look.
    let hidden = "ALTER TABLE person_emails RENAME COLUMN verified_at TO hidden";
    let shown = "ALTER TABLE person_emails RENAME COLUMN hidden TO verified_at";
    for asks in [&back[..], &back_json[..]] {
        assert!(command(&end).0);
        place.run(hidden).await;
        let (good, said) = command(asks);
        place.run(shown).await;
        assert!(good, "{said}");
        if asks.contains(&"--json") {
            assert!(read(&said)["maybe_two_people"].is_null(), "{said}");
            assert!(read(&said)["not_looked"].is_string(), "{said}");
        } else {
            assert!(said.contains("could not be looked up"), "{said}");
            assert!(said.contains("may be signed out"), "{said}");
            assert!(!said.contains("hallkeep vouch"), "{said}");
        }
        let ended = "SELECT count(*) FROM organization_ends WHERE taken_back_at IS NULL";
        assert_eq!(place.value(ended).await, "0");
    }
}

/// A customer who was then taken on by whoever has the app, and leaves: the app opens to them as before, so the
/// report does not say that they are without it.
#[tokio::test]
async fn whoever_leaves_and_is_a_customer_of_the_app_keeps_it() {
    let mut place = Place::open().await;
    let mut there = place.server.browser();
    let name = place.to_the_name(&mut there, "sam@example.com", 0).await;
    let done = there.fill_in(&name, &[("name", "Sam New")]).await;
    assert!(Place::is_opened(&mut there, &done.onward()).await);
    let taken_on = "INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT md5('staff')::uuid, o.id, p.id, 'Sam New', 'sam@example.com'
            FROM organizations o, people p WHERE o.title = 'Northwind Dental' AND p.name = 'Sam New';
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), organization_id, md5('notes')::uuid, id FROM memberships
            WHERE id = md5('staff')::uuid";
    place.run(taken_on).await;

    let member = place.value("SELECT md5('staff')::uuid").await;
    let ended = place.owner.delete(&format!("{HERE}/people/{member}")).await;
    assert_eq!(ended.status, 200, "{}", ended.body);
    let report = place
        .owner
        .get(&format!("{HERE}/people/{member}/departure"))
        .await;
    for said in [ended.json(), report.json()] {
        let app = &said["apps"][0];
        assert_eq!(app["account"], "stays", "{said}");
        assert_eq!(app["account_notes"][0]["code"], "still_have_app", "{said}");
    }
    let app = place.value("SELECT md5('notes')::uuid").await;
    assert!(Place::is_opened(&mut there, &request_of(&app)).await);
}
