//! Two copies of the program over one database, something in front that sends each request to one that is there, and
//! people who sign in meanwhile: for what an operator does while Hallkeep runs (tickets 53b and 53c).

#![allow(dead_code, reason = "each file of tests uses a part of it")]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as Kept};
use std::time::{Duration, Instant};

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_store::testing::until;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde_json::Value;
use tokio::sync::{Mutex, RwLock};
use tokio::task::{JoinError, JoinSet};
use tokio::time::sleep;

use crate::support::{Browser, Copy, ISSUER, Page, Server, text};
use crate::test_server::TestServer;

pub const APP: &str = "00000000-0000-4000-8000-0000000000a1";
const CALLBACK: &str = "https://wiki.example.com/callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
/// Each signs in once, since nobody is sent many codes in a row.
const PEOPLE: usize = 4000;
/// How many are on their way at once.
const AT_ONCE: usize = 6;
/// So many have to come through before the next change.
const BETWEEN: usize = 8;

/// One request: what it was for, when it was sent and how long the answer took.
pub struct Asked {
    pub what: &'static str,
    pub at: Instant,
    pub took: Duration,
}

/// Somebody who is in the app.
pub struct SignedIn {
    /// Their number, which is in their address.
    pub person: usize,
    pub refresh: String,
}

/// The two copies, and what people do meanwhile.
pub struct Load {
    /// Where a request can go now. Each holds this until it is answered, so none is on its way to a copy that stops.
    pub there: RwLock<Vec<String>>,
    turn: AtomicUsize,
    pub mail: TestServer,
    next_person: AtomicUsize,
    done: AtomicUsize,
    pub is_over: AtomicBool,
    /// What the app was given last.
    token: Mutex<String>,
    pub asked: Kept<Vec<Asked>>,
    /// What stopped somebody, and when.
    pub failed: Kept<Vec<(Instant, String)>>,
    /// Goes on when somebody fails, to see who else does.
    goes_on_after: bool,
}

impl Load {
    /// Does one thing at one of the copies, and the next thing at the other, while both are there.
    pub async fn at<T>(
        &self,
        browser: &mut Browser,
        what: &'static str,
        does: impl AsyncFnOnce(&mut Browser) -> T,
    ) -> T {
        let there = self.there.read().await;
        let turn = self.turn.fetch_add(1, Ordering::Relaxed);
        there[turn % there.len()].clone_into(&mut browser.base);
        let at = Instant::now();
        let answer = does(browser).await;
        let took = at.elapsed();
        self.asked.lock().unwrap().push(Asked { what, at, took });
        answer
    }

    /// Notes what stopped somebody.
    pub fn fails(&self, error: JoinError) {
        let why = error.into_panic();
        let said = why.downcast_ref::<String>().cloned();
        let said = said.or_else(|| why.downcast_ref::<&str>().map(|said| (*said).to_owned()));
        let said = said.unwrap_or_default();
        self.failed.lock().unwrap().push((Instant::now(), said));
    }

    /// Somebody who has never been here gets a code by mail, types it and opens the app.
    pub async fn signs_in(&self, browser: &Browser) -> SignedIn {
        let person = self.next_person.fetch_add(1, Ordering::Relaxed);
        assert!(person < PEOPLE, "more people than were made");
        let address = format!("person{person}@example.com");
        let from = format!("198.51.{}.{}", person / 250, person % 250 + 1);
        let mut browser = browser.clone().with("x-forwarded-for", &from);
        let asked = self.at(&mut browser, "asks for a code", async |browser| {
            let fields = [("address", address.as_str())];
            browser.fill_in("/sign-in/code", &fields).await
        });
        let page = asked.await.onward();
        let digits = self.digits(&address).await;
        let typed = self.at(&mut browser, "types the code", async |browser| {
            browser.fill_in(&page, &[("code", &digits)]).await
        });
        assert_eq!(typed.await.onward(), "/");

        let challenge = text(digest(&SHA256, VERIFIER.as_bytes()).as_ref());
        let asks = format!(
            "/oauth/authorize?client_id={APP}&redirect_uri=https%3A%2F%2Fwiki.example.com%2Fcallback&response_type=code&scope=openid%20offline_access&state=s&nonce=n&code_challenge={challenge}&code_challenge_method=S256"
        );
        let opened = self.at(&mut browser, "opens the app", async |browser| {
            browser.get(&asks).await
        });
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
        let given = self.at(&mut browser, "the app gets its tokens", async |browser| {
            browser.send_form("/oauth/token", &fields).await
        });
        let given = given.await;
        assert_eq!(given.status, 200, "{}", given.body);
        let given = given.json();
        let token = given["id_token"].as_str().unwrap().to_owned();
        let refresh = given["refresh_token"].as_str().unwrap();
        // At the other copy than the one that gave it.
        let again = self.refreshes(&mut browser, refresh).await;
        assert_eq!(again.status, 200, "{}", again.body);
        let refresh = again.json()["refresh_token"].as_str().unwrap().to_owned();
        // Whichever copy the app asks for the keys.
        let keys = self.at(&mut browser, "the app gets the keys", async |browser| {
            browser.get("/oauth/keys").await
        });
        assert!(is_signed(&token, &keys.await.body));
        *self.token.lock().await = token;
        self.done.fetch_add(1, Ordering::Relaxed);
        SignedIn { person, refresh }
    }

    /// The app asks for new tokens.
    pub async fn refreshes(&self, browser: &mut Browser, token: &str) -> Page {
        let fields = [
            ("grant_type", "refresh_token"),
            ("refresh_token", token),
            ("client_id", APP),
        ];
        self.at(browser, "the app refreshes them", async |browser| {
            browser.send_form("/oauth/token", &fields).await
        })
        .await
    }

    async fn digits(&self, address: &str) -> String {
        let letter = self.letter(address).await;
        let mut lines = letter.lines().map(str::trim);
        let digits = lines.find(|line| line.len() == 6 && line.parse::<u32>().is_ok());
        digits.unwrap().to_owned()
    }

    /// What was sent to this address.
    pub async fn letter(&self, address: &str) -> String {
        let at = Instant::now();
        for _ in 0..1500 {
            let letters = self.mail.letters();
            if let Some(letter) = letters.iter().find(|letter| letter.to == address) {
                let (what, took) = ("waits for a letter", at.elapsed());
                self.asked.lock().unwrap().push(Asked { what, at, took });
                return letter.text.clone();
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("no letter came to {address}");
    }

    /// So many more have signed in, all of it after this was asked.
    async fn goes_on(&self, so_many: usize) {
        let before = self.done.load(Ordering::Relaxed);
        let enough = before + AT_ONCE + so_many;
        for _ in 0..6000 {
            let failed = self.failed.lock().unwrap().first().cloned();
            if let Some((_, why)) = failed.filter(|_| !self.goes_on_after) {
                panic!("somebody failed: {why}");
            }
            if self.done.load(Ordering::Relaxed) >= enough {
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
        let failed = self.failed.lock().unwrap();
        panic!("nobody signs in any more: {failed:?}");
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
pub struct Running {
    pub server: Server,
    pub copies: Vec<Copy>,
    pub load: Arc<Load>,
    pub work: JoinSet<()>,
    /// In the browser in which they set it up.
    pub owner: Browser,
    /// How often somebody was told to try again, since a copy did as much as it could.
    pub busy: Arc<AtomicUsize>,
}

impl Running {
    /// Two copies of what this server starts, which has an empty database. `goes_on_after` is whether people go on
    /// when somebody has failed, who is noted either way.
    pub async fn start(mut server: Server, mail: TestServer, goes_on_after: bool) -> Self {
        server.restart_behind_a_proxy();
        let (owner, _) = server.set_up().await;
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
                    SELECT md5('m' || n)::uuid, id, md5('p' || n)::uuid, 'Person', 'person' || n || '@example.com'
                    FROM organizations, generate_series(0, {PEOPLE} - 1) n;
                INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    SELECT '{APP}', o.id, i.id, 'wiki', 'Wiki' FROM organizations o, issuers i;
                INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                    SELECT id, '{APP}', id FROM organizations;
                INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses, offline_access)
                    SELECT id, '{APP}', '{APP}', '{{{CALLBACK}}}', true FROM organizations;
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
            asked: Kept::default(),
            failed: Kept::default(),
            goes_on_after,
        });
        let mut browser = server.browser();
        let busy = Arc::<AtomicUsize>::default();
        browser.when_busy = Some(busy.clone());
        let mut work = JoinSet::new();
        for _ in 0..AT_ONCE {
            let (load, browser) = (load.clone(), browser.clone());
            work.spawn(async move {
                while !load.is_over.load(Ordering::Relaxed) {
                    let (who, browser) = (load.clone(), browser.clone());
                    let signs_in = tokio::spawn(async move { who.signs_in(&browser).await });
                    if let Err(error) = signs_in.await {
                        load.fails(error);
                        sleep(Duration::from_secs(1)).await;
                    }
                }
            });
        }
        let running = Self {
            server,
            copies,
            load,
            work,
            owner,
            busy,
        };
        running.goes_on().await;
        running
    }

    pub async fn goes_on(&self) {
        self.load.goes_on(BETWEEN).await;
    }

    pub async fn so_many_more(&self, people: usize) {
        self.load.goes_on(people).await;
    }

    /// Takes the one that has been there the longest out of the front, and then stops it.
    pub async fn take_one_out(&mut self) {
        let copy = self.copies.remove(0);
        let mut there = self.load.there.write().await;
        there.retain(|base| *base != copy.base);
        drop(there);
        tokio::task::block_in_place(|| copy.stop());
    }

    /// Starts another, which nobody is sent to yet.
    pub fn start_one(&self) -> Copy {
        tokio::task::block_in_place(|| self.server.copy())
    }

    /// Puts it in, behind the one that is there.
    pub async fn put_in(&mut self, copy: Copy) {
        self.load.there.write().await.push(copy.base.clone());
        self.copies.push(copy);
    }

    /// Restarts one copy after the other with this key ring. People sign in while each is away, and while the two
    /// have not the same. What the app was told before still counts at both.
    pub async fn restart_each(&mut self, ring: &str) {
        self.server.give_ring(ring);
        for _ in 0..2 {
            let token = self.load.token.lock().await.clone();
            self.take_one_out().await;
            self.goes_on().await;
            let copy = self.start_one();
            // By this whoever does it sees that the copy has the newer one.
            let names = ring.lines().map(|line| &line[8..24]);
            let names = names.collect::<Vec<_>>().join(" ");
            assert!(
                copy.said.contains(&format!("ring_keys=\"{names}\"")),
                "{}",
                copy.said
            );
            self.put_in(copy).await;
            self.goes_on().await;
            for copy in &self.copies {
                let mut browser = self.server.browser();
                copy.base.clone_into(&mut browser.base);
                assert!(is_signed(&token, &browser.get("/oauth/keys").await.body));
            }
        }
    }

    pub async fn value(&self, sql: &str) -> String {
        self.server.database.value(sql).await
    }

    /// Everybody who is on the way gets there, and each letter went out the first time.
    pub async fn ends(&mut self) {
        self.load.is_over.store(true, Ordering::Relaxed);
        while let Some(ended) = self.work.join_next().await {
            ended.unwrap();
        }
        let failed = self.load.failed.lock().unwrap().first().cloned();
        if let Some((_, why)) = failed.filter(|_| !self.load.goes_on_after) {
            panic!("somebody failed: {why}");
        }
        let waits = "SELECT count(*) FROM jobs WHERE done_at IS NULL AND sealed IS NOT NULL";
        until("no letter waits", async || self.value(waits).await == "0").await;
        let failed = "SELECT count(*) FROM jobs WHERE last_error IS NOT NULL OR attempts > 1";
        assert_eq!(self.value(failed).await, "0");
    }
}
