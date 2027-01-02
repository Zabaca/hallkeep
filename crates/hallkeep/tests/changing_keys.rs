//! The key ring and the signing keys changed while people sign in, with two copies of the program and something in
//! front that sends each request to one that is there. Nobody notices (ticket 53b).

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;
#[path = "../src/mail/test_server.rs"]
mod test_server;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_keys::KeyRing;
use hallkeep_store::testing::until;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde_json::Value;
use support::{Browser, Copy, ISSUER, Server, text};
use test_server::{Answers, Security, TestServer};
use tokio::sync::{Mutex, RwLock};
use tokio::task::JoinSet;
use tokio::time::sleep;

const APP: &str = "00000000-0000-4000-8000-0000000000a1";
const CALLBACK: &str = "https://wiki.example.com/callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
/// Each signs in once, since nobody is sent many codes in a row.
const PEOPLE: usize = 2000;
/// How many are on their way at once.
const AT_ONCE: usize = 6;
/// So many have to come through before the next change.
const BETWEEN: usize = 8;

/// The two copies, and what people do meanwhile.
struct Load {
    /// Where a request can go now. Each holds this until it is answered, so none is on its way to a copy that stops.
    there: RwLock<Vec<String>>,
    turn: AtomicUsize,
    mail: TestServer,
    next_person: AtomicUsize,
    done: AtomicUsize,
    is_over: AtomicBool,
    /// What the app was given last.
    token: Mutex<String>,
}

impl Load {
    /// Does one thing at one of the copies, and the next thing at the other, while both are there.
    async fn at<T>(&self, browser: &mut Browser, what: impl AsyncFnOnce(&mut Browser) -> T) -> T {
        let there = self.there.read().await;
        let turn = self.turn.fetch_add(1, Ordering::Relaxed);
        there[turn % there.len()].clone_into(&mut browser.base);
        what(browser).await
    }

    /// Somebody who has never been here gets a code by mail, types it and opens the app.
    async fn signs_in(&self, browser: &Browser) {
        let person = self.next_person.fetch_add(1, Ordering::Relaxed);
        assert!(person < PEOPLE, "more people than were made");
        let address = format!("person{person}@example.com");
        let from = format!("198.51.{}.{}", person / 250, person % 250 + 1);
        let mut browser = browser.clone().with("x-forwarded-for", &from);
        let asked = self.at(&mut browser, async |browser| {
            browser
                .fill_in("/sign-in/code", &[("address", &address)])
                .await
        });
        let page = asked.await.onward();
        let digits = self.digits(&address).await;
        let typed = self.at(&mut browser, async |browser| {
            browser.fill_in(&page, &[("code", &digits)]).await
        });
        assert_eq!(typed.await.onward(), "/");

        let challenge = text(digest(&SHA256, VERIFIER.as_bytes()).as_ref());
        let asks = format!(
            "/oauth/authorize?client_id={APP}&redirect_uri=https%3A%2F%2Fwiki.example.com%2Fcallback&response_type=code&scope=openid&state=s&nonce=n&code_challenge={challenge}&code_challenge_method=S256"
        );
        let opened = self.at(&mut browser, async |browser| browser.get(&asks).await);
        let opened = opened.await;
        let to = reqwest::Url::parse(opened.header("location"));
        let to = to.unwrap_or_else(|_| panic!("{}: {}", opened.status, opened.body));
        let code = to.query_pairs().find(|(name, _)| name == "code");
        let code = code.unwrap_or_else(|| panic!("{to}")).1.into_owned();
        let fields = [
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", CALLBACK),
            ("code_verifier", VERIFIER),
            ("client_id", APP),
        ];
        let given = self.at(&mut browser, async |browser| {
            browser.send_form("/oauth/token", &fields).await
        });
        let given = given.await;
        assert_eq!(given.status, 200, "{}", given.body);
        let token = given.json()["id_token"].as_str().unwrap().to_owned();
        // Whichever copy the app asks for the keys.
        let keys = self.at(&mut browser, async |browser| {
            browser.get("/oauth/keys").await
        });
        assert!(is_signed(&token, &keys.await.body));
        *self.token.lock().await = token;
        self.done.fetch_add(1, Ordering::Relaxed);
    }

    async fn digits(&self, address: &str) -> String {
        for _ in 0..1500 {
            let letters = self.mail.letters();
            if let Some(letter) = letters.iter().find(|letter| letter.to == address) {
                let mut lines = letter.text.lines().map(str::trim);
                let digits = lines.find(|line| line.len() == 6 && line.parse::<u32>().is_ok());
                return digits.unwrap().to_owned();
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("no letter came to {address}");
    }

    /// So many more have signed in, all of it after this was asked.
    async fn goes_on(&self, work: &mut JoinSet<()>) {
        let before = self.done.load(Ordering::Relaxed);
        let enough = before + AT_ONCE + BETWEEN;
        for _ in 0..6000 {
            if let Some(ended) = work.try_join_next() {
                ended.unwrap();
            }
            if self.done.load(Ordering::Relaxed) >= enough {
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("nobody signs in any more");
    }
}

fn is_signed(token: &str, keys: &str) -> bool {
    let keys: JwkSet = serde_json::from_str(keys).unwrap();
    let id = decode_header(token).unwrap().kid.unwrap();
    let Some(key) = keys.find(&id) else {
        return false;
    };
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[APP]);
    validation.set_issuer(&[ISSUER]);
    decode::<Value>(token, &DecodingKey::from_jwk(key).unwrap(), &validation).is_ok()
}

/// Two copies over one database, and the load on them.
struct Running {
    server: Server,
    copies: Vec<Copy>,
    load: Arc<Load>,
    work: JoinSet<()>,
}

impl Running {
    async fn start(ring: &str) -> Self {
        let mail = TestServer::start(Security::None, Answers::default()).await;
        let mut server = Server::start_with(Some(mail.port)).await;
        server.stop();
        // Nothing was sealed yet but the mark of its ring key.
        server.database.run("DELETE FROM key_ring_checks").await;
        server.give_ring(ring);
        server.proxies = Some("127.0.0.1");
        server.start_again();
        server.set_up().await;
        server
            .database
            .run(format!(
                r#"UPDATE organizations SET rules = '{{"methods":["passkey","email_code"],"second_step":false}}';
                INSERT INTO people (id, name)
                    SELECT md5('p' || n)::uuid, 'Person' FROM generate_series(0, {PEOPLE} - 1) n;
                INSERT INTO person_emails (id, person_id, address, verified_at)
                    SELECT gen_random_uuid(), md5('p' || n)::uuid, 'person' || n || '@example.com', now()
                    FROM generate_series(0, {PEOPLE} - 1) n;
                INSERT INTO memberships (id, organization_id, person_id, name, address)
                    SELECT gen_random_uuid(), id, md5('p' || n)::uuid, 'Person', 'person' || n || '@example.com'
                    FROM organizations, generate_series(0, {PEOPLE} - 1) n;
                INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    SELECT '{APP}', o.id, i.id, 'wiki', 'Wiki' FROM organizations o, issuers i;
                INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                    SELECT id, '{APP}', id FROM organizations;
                INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses)
                    SELECT id, '{APP}', '{APP}', '{{{CALLBACK}}}' FROM organizations;
                INSERT INTO access (id, organization_id, app_id, membership_id)
                    SELECT gen_random_uuid(), organization_id, '{APP}', id FROM memberships"#
            ))
            .await;
        let copies = vec![server.copy(), server.copy()];
        server.stop();
        let there = copies.iter().map(|copy| copy.base.clone()).collect();
        let load = Arc::new(Load {
            there: RwLock::new(there),
            turn: AtomicUsize::default(),
            mail,
            next_person: AtomicUsize::default(),
            done: AtomicUsize::default(),
            is_over: AtomicBool::default(),
            token: Mutex::default(),
        });
        let mut browser = server.browser();
        browser.when_busy = Some(Arc::default());
        let mut work = JoinSet::new();
        for _ in 0..AT_ONCE {
            let (load, browser) = (load.clone(), browser.clone());
            work.spawn(async move {
                while !load.is_over.load(Ordering::Relaxed) {
                    load.signs_in(&browser).await;
                }
            });
        }
        let mut running = Self {
            server,
            copies,
            load,
            work,
        };
        running.goes_on().await;
        running
    }

    async fn goes_on(&mut self) {
        self.load.goes_on(&mut self.work).await;
    }

    /// Restarts one copy after the other with this key ring. People sign in while each is away, and while the two
    /// have not the same. What the app was told before still counts at both.
    async fn restart_each(&mut self, ring: &str) {
        self.server.give_ring(ring);
        for _ in 0..2 {
            let token = self.load.token.lock().await.clone();
            let copy = self.copies.remove(0);
            self.load
                .there
                .write()
                .await
                .retain(|base| *base != copy.base);
            tokio::task::block_in_place(|| copy.stop());
            self.goes_on().await;
            let copy = tokio::task::block_in_place(|| self.server.copy());
            // By this whoever does it sees that the copy has the newer one.
            let names = ring.lines().map(|line| &line[8..24]);
            let names = names.collect::<Vec<_>>().join(" ");
            assert!(
                copy.said.contains(&format!("ring_keys=\"{names}\"")),
                "{}",
                copy.said
            );
            self.load.there.write().await.push(copy.base.clone());
            self.copies.push(copy);
            self.goes_on().await;
            for copy in &self.copies {
                let mut browser = self.server.browser();
                copy.base.clone_into(&mut browser.base);
                assert!(is_signed(&token, &browser.get("/oauth/keys").await.body));
            }
        }
    }

    async fn value(&self, sql: &str) -> String {
        self.server.database.value(sql).await
    }

    /// Everybody who is on the way gets there, and each letter went out the first time.
    async fn ends(mut self) {
        self.load.is_over.store(true, Ordering::Relaxed);
        while let Some(ended) = self.work.join_next().await {
            ended.unwrap();
        }
        let waits = "SELECT count(*) FROM jobs WHERE done_at IS NULL AND sealed IS NOT NULL";
        until("no letter waits", async || self.value(waits).await == "0").await;
        let failed = "SELECT count(*) FROM jobs WHERE last_error IS NOT NULL OR attempts > 1";
        assert_eq!(self.value(failed).await, "0");
    }
}

/// As `hallkeep key-ring new` says it: first above the last line in every copy, then at the end in every copy.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_newer_ring_key_comes_while_people_sign_in() {
    let (old, new) = (KeyRing::new_line().unwrap(), KeyRing::new_line().unwrap());
    let mut running = Running::start(&old).await;
    let marks = "SELECT count(*) FROM key_ring_checks";
    running.restart_each(&format!("{}{}", *new, *old)).await;
    assert_eq!(running.value(marks).await, "1");
    running.restart_each(&format!("{}{}", *old, *new)).await;
    // From here on the newer one seals.
    assert_eq!(running.value(marks).await, "2");
    running.ends().await;
}

/// Its whole way: the next key is published, signs, and the one before is taken out. Each copy looks within the
/// hour and there are days between the steps, so here each step is brought near and both look.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn signing_keys_change_while_people_sign_in() {
    let ring = KeyRing::new_line().unwrap();
    let mut running = Running::start(&ring).await;
    let keys = "SELECT string_agg(state, ' ' ORDER BY id) FROM signing_keys";
    assert_eq!(running.value(keys).await, "active");
    for (sooner, then) in [("83 days", "active next"), ("7 days", "retired active")] {
        let moved = format!("UPDATE signing_keys SET since = since - interval '{sooner}'");
        running.server.database.run(moved).await;
        running.restart_each(&ring).await;
        assert_eq!(running.value(keys).await, then);
    }
    running.ends().await;
}
