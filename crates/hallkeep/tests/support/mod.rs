//! The real program over a database of its own, a browser that sends what it is told to, and a
//! passkey that can be made to lie.

#![allow(dead_code, reason = "each file of tests uses a part of it")]

pub mod authentik;
pub mod helper;
pub mod listens;
pub mod wiki;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::rand::{SystemRandom, fill};
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair, RSA_PKCS1_SHA256, RsaKeyPair,
};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{AppId, Mention, OrganizationId, PendingRequest, Visitor, Waiting};
use hallkeep_keys::{KeyRing, TokenHash, TokenKind};
use hallkeep_store::Store;
use hallkeep_store::testing::{TestDatabase, open};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use time::OffsetDateTime;

/// What the installations of the tests are known as. They listen elsewhere, as behind a proxy.
pub const ISSUER: &str = "https://login.example.com";
const DOMAIN: &str = "login.example.com";

pub fn command(database: &TestDatabase, arguments: &[&str]) -> Command {
    command_of(PROGRAM, database, arguments)
}

/// The program that is built from what is here.
pub const PROGRAM: &str = env!("CARGO_BIN_EXE_hallkeep");

fn command_of(program: &str, database: &TestDatabase, arguments: &[&str]) -> Command {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .env("HALLKEEP_DATABASE_URL", database.url())
        .env("HALLKEEP_PUBLIC_ADDRESS", ISSUER)
        .env("HALLKEEP_LISTEN", "127.0.0.1:0");
    command
}

/// What a command printed, and whether it went well.
pub fn run(database: &TestDatabase, arguments: &[&str]) -> (bool, String) {
    ran(command(database, arguments))
}

fn ran(mut command: Command) -> (bool, String) {
    let out = command.output().unwrap();
    let said = [out.stdout, out.stderr].concat();
    (out.status.success(), String::from_utf8(said).unwrap())
}

/// The link in what was printed.
pub fn link_in(said: &str) -> Option<String> {
    let line = said.lines().map(str::trim);
    let mut links = line.filter(|line| line.starts_with(ISSUER));
    links.next().map(|link| link[ISSUER.len()..].to_owned())
}

/// The link with another last letter than it has.
pub fn altered(link: &str) -> String {
    let other = if link.ends_with('A') { 'B' } else { 'A' };
    format!("{}{other}", &link[..link.len() - 1])
}

pub struct Server {
    pub database: TestDatabase,
    pub store: Store,
    ring: String,
    pub base: String,
    /// Where it may reach apps beside public addresses. The apps of the tests are on this machine.
    pub networks: &'static str,
    /// From which programs may be let in as agents.
    pub programs: &'static str,
    /// The port on this machine where its mail server is, if it has one.
    pub mail: Option<u16>,
    /// Which addresses it believes about where a request comes from.
    pub proxies: Option<&'static str>,
    /// How many threads answer requests, in place of one for each processor.
    pub threads: Option<u8>,
    /// How many letters may be on their way at once, in place of the usual number.
    pub letters_at_once: Option<u16>,
    /// Any others, by their variables.
    pub settings: Vec<(&'static str, &'static str)>,
    /// What is started: [`PROGRAM`], or that of another version.
    pub program: String,
    process: Option<Child>,
    log: Arc<Mutex<String>>,
    /// What each copy has said, by the number of its process: also of one that has stopped.
    copies: Mutex<Vec<(u32, Arc<Mutex<String>>)>>,
    /// Of every browser, so that they share their connections, and the program closes those when it ends.
    pub http: reqwest::Client,
}

/// Another copy of the program over the same database, which stops when this is dropped.
pub struct Copy {
    process: Child,
    pub base: String,
    /// What it said until it had started.
    pub said: String,
}

/// Whether it ended since the database had not answered in time, or others had its tables for longer than an update waits.
fn is_late(said: &str) -> bool {
    let late = ["unavailable", "connection_failed", "interrupted", "locked"];
    late.iter()
        .any(|why| said.contains(&format!("[database_{why}]")))
}

/// Where the program listens that said this as it started.
fn base_in(said: &str) -> String {
    let (_, port) = said.rsplit_once("listening=127.0.0.1:").unwrap();
    format!("http://127.0.0.1:{}", port.trim())
}

impl Copy {
    /// Asks it to stop, as whoever gives it another setting does. What is under way is finished.
    pub fn stop(mut self) {
        let kill = Command::new("kill")
            .arg(self.process.id().to_string())
            .status();
        assert!(kill.unwrap().success());
        assert!(self.process.wait().unwrap().success());
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(process) = self.process.take() {
            // Postgres closes its connections while it stands still. When it ends with them open, each keeps a
            // port of this machine for a while, and there were 17 (`TestDatabase` says more).
            let id = process.id().to_string();
            let _ = Command::new("kill").args(["-STOP", &id]).status();
            // Ends it, also when the database could not be dropped.
            let _ends = Copy {
                process,
                base: String::new(),
                said: String::new(),
            };
            self.database.end();
        }
        // What the program had to say of it, for whoever reads why a test failed.
        if std::thread::panicking()
            && let Ok(log) = self.log.lock()
        {
            eprintln!("the program's log:\n{log}");
            for (id, log) in self.copies.lock().iter().flat_map(|all| all.iter()) {
                if let Ok(log) = log.lock() {
                    eprintln!("the log of the copy {id}:\n{log}");
                }
            }
        }
    }
}

impl Server {
    /// Whoever is signed in anywhere comes by an outside login besides, just now, and the rules take that too.
    pub async fn comes_by_an_outside_login(&self) {
        let organization = "SELECT id FROM organizations";
        let organization = self.database.value(organization).await;
        self.database
            .outside_login(organization.parse().unwrap())
            .await;
        let came = r#"UPDATE organizations SET rules = '{"methods": ["passkey", "outside_login"]}';
            INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
                    outside_login_id, outside_edition)
                SELECT gen_random_uuid(), s.id, s.person_id, 'outside_login', o.organization_id, now(),
                    o.login_id, o.edition
                FROM sessions s, outside_editions o WHERE s.revoked_at IS NULL"#;
        self.database.run(came).await;
    }

    /// They belong to two organizations. They came by this one's login just now, which is all that it takes, without being asked to sign in
    /// anew, and by the other one's with that.
    pub async fn came_by_anothers(&self) {
        let other = OrganizationId::new();
        let made = format!(
            "INSERT INTO organizations (id, name, title) VALUES ('{other}', 'other', 'The Other Company');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT gen_random_uuid(), '{other}', person_id, name, address FROM memberships"
        );
        self.database.run(made).await;
        let login = self.database.outside_login(other).await;
        let theirs = format!(
            r#"INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
                    outside_login_id, outside_edition, is_anew)
                SELECT gen_random_uuid(), p.session_id, p.person_id, p.method, '{other}', max(p.proven_at),
                    e.login_id, e.edition, bool_or(p.is_anew)
                FROM session_proofs p, outside_editions e
                WHERE p.method = 'outside_login' AND e.login_id = '{}'
                GROUP BY p.session_id, p.person_id, p.method, e.login_id, e.edition;
            UPDATE organizations SET rules = '{{"methods": ["outside_login"]}}';
            UPDATE session_proofs SET is_anew = false, proven_at = now()
                WHERE method = 'outside_login' AND organization_id <> '{other}'"#,
            login.id
        );
        self.database.run(theirs).await;
    }

    pub async fn start() -> Self {
        Self::start_with(None).await
    }

    /// Stops, and starts over the same database, with a mail server or without one.
    pub fn restart_with(&mut self, mail: Option<u16>) {
        self.stop();
        self.mail = mail;
        self.start_again();
    }

    /// Starts again, and believes this machine about where a request comes from.
    pub fn restart_behind_a_proxy(&mut self) {
        self.stop();
        self.proxies = Some("127.0.0.1");
        self.start_again();
    }

    /// With a mail server at this port, which has no TLS and asks for no password.
    pub async fn start_with(mail: Option<u16>) -> Self {
        let database = TestDatabase::ready().await;
        let store = open(&database.url()).await;
        Self::with(database, store, mail)
    }

    /// Over a database that has something in it, such as that of a fixture.
    pub fn over(database: TestDatabase, store: Store) -> Self {
        Self::with(database, store, None)
    }

    /// Another version of the program, over an empty database that it sets up itself. `store` is of another database,
    /// since ours would bring that one up to date.
    pub fn of_version(program: &str, database: TestDatabase, store: Store, mail: u16) -> Self {
        Self::of(program, database, store, Some(mail))
    }

    fn with(database: TestDatabase, store: Store, mail: Option<u16>) -> Self {
        Self::of(PROGRAM, database, store, mail)
    }

    fn of(program: &str, database: TestDatabase, store: Store, mail: Option<u16>) -> Self {
        // Sooner than Hallkeep closes one that asks for nothing: on a slow machine it would do so while the
        // next request is on its way.
        let idle = Duration::from_secs(5);
        let http = reqwest::Client::builder()
            .redirect(Policy::none())
            .pool_idle_timeout(idle);
        let mut server = Self {
            store,
            database,
            ring: KeyRing::new_line().unwrap().to_string(),
            base: String::new(),
            networks: "127.0.0.0/8",
            programs: "127.0.0.0/8",
            mail,
            proxies: None,
            threads: None,
            letters_at_once: None,
            settings: Vec::new(),
            program: program.to_owned(),
            process: None,
            log: Arc::default(),
            copies: Mutex::default(),
            http: http.build().unwrap(),
        };
        server.start_again();
        server
    }

    fn serve(&self) -> Command {
        let mut command = command_of(&self.program, &self.database, &["serve"]);
        command
            .env(KeyRing::VARIABLE, &self.ring)
            .env("HALLKEEP_OUTGOING_NETWORKS", self.networks)
            .env("HALLKEEP_PROGRAM_NETWORKS", self.programs)
            .envs(self.settings.iter().copied());
        if let Some(port) = self.mail {
            command
                .env("HALLKEEP_MAIL_HOST", "127.0.0.1")
                .env("HALLKEEP_MAIL_PORT", port.to_string())
                .env("HALLKEEP_MAIL_SECURITY", "none")
                .env("HALLKEEP_MAIL_SENDER", "login@example.com");
        }
        if let Some(proxies) = self.proxies {
            command.env("HALLKEEP_PROXIES", proxies);
        }
        if let Some(letters) = self.letters_at_once {
            command.env("HALLKEEP_LETTERS_AT_ONCE", letters.to_string());
        }
        if let Some(threads) = self.threads {
            command.env("TOKIO_WORKER_THREADS", threads.to_string());
        }
        command
    }

    /// For a command at the machine that seals something.
    pub fn ring(&self) -> &str {
        &self.ring
    }

    /// It starts with this one from now on.
    pub fn give_ring(&mut self, ring: &str) {
        ring.clone_into(&mut self.ring);
    }

    /// What the program opens with that is sealed in its database.
    pub fn key_ring(&self) -> KeyRing {
        KeyRing::parse(&self.ring).unwrap()
    }

    /// What went wrong by the word of the copies from [`Self::copy`], in the order that they were started.
    pub fn warned(&self) -> Vec<String> {
        let copies = self.copies.lock().unwrap();
        let said = copies.iter().map(|(_, log)| log.lock().unwrap().clone());
        let said = said.collect::<String>();
        let bad = |line: &&str| [" WARN ", " ERROR "].iter().any(|word| line.contains(word));
        said.lines().filter(bad).map(str::to_owned).collect()
    }

    /// A second copy, which has begun to work once it says that it has. Tried again as in `start_again`.
    pub fn copy(&self) -> Copy {
        for _ in 0..10 {
            let mut command = self.serve();
            command.stdout(Stdio::null()).stderr(Stdio::piped());
            let mut process = command.spawn().unwrap();
            let kept = Arc::<Mutex<String>>::default();
            let mut copies = self.copies.lock().unwrap();
            copies.push((process.id(), kept.clone()));
            drop(copies);
            let log = BufReader::new(process.stderr.take().unwrap()).lines();
            let mut log = log.map_while(Result::ok).inspect(move |line| {
                kept.lock().unwrap().push_str(&format!("{line}\n"));
            });
            let mut said = String::new();
            for line in log.by_ref() {
                said.push_str(&format!("{line}\n"));
                if line.contains("Hallkeep has started.") {
                    // All of it, or the program would come to a stop when the pipe is full.
                    std::thread::spawn(move || log.for_each(drop));
                    return Copy {
                        process,
                        base: base_in(&said),
                        said,
                    };
                }
            }
            process.wait().unwrap();
            assert!(is_late(&said), "{said}");
        }
        panic!("the database never answered in time");
    }

    /// As whoever runs it does: when the database has not answered in time, once more.
    pub fn start_again(&mut self) -> String {
        for _ in 0..10 {
            let said = self.try_to_start();
            if said.contains("Hallkeep has started.") {
                return said;
            }
            assert!(is_late(&said), "{said}");
        }
        panic!("the database never answered in time");
    }

    /// What it said until it had started, or until it ended.
    pub fn try_to_start(&mut self) -> String {
        let mut process = self
            .serve()
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let log = BufReader::new(process.stderr.take().unwrap());
        self.process = Some(process);
        // All of it, or the program would come to a stop when the pipe is full.
        let (kept, before) = (self.log.clone(), self.log.lock().unwrap().len());
        let reads = std::thread::spawn(move || {
            for line in log.lines().map_while(Result::ok) {
                kept.lock().unwrap().push_str(&format!("{line}\n"));
            }
        });
        let begun = std::time::Instant::now();
        loop {
            let has_ended = reads.is_finished();
            let mut log = self.log.lock().unwrap();
            let line = log[before..].split_inclusive('\n');
            let mut until = before;
            let has_started = line.into_iter().any(|line| {
                until += line.len();
                line.contains("Hallkeep has started.")
            });
            if has_started || has_ended {
                let said: String = log.drain(before..until).collect();
                drop(log);
                if has_started {
                    self.base = base_in(&said);
                }
                return said;
            }
            // Longer than it waits for the database, and for another copy that sets that up.
            let is_late = begun.elapsed() > Duration::from_secs(120);
            assert!(!is_late, "it neither starts nor ends: {}", &log[before..]);
            drop(log);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Turns the database into one that answers and takes no changes, as a copy of it that others write to does.
    pub async fn only_reads(&self, only: bool) {
        self.database
            .run(format!(
                "SET TRANSACTION READ WRITE;
                DO $$ BEGIN
                    EXECUTE format('ALTER DATABASE %I SET default_transaction_read_only = {only}', current_database());
                END $$;
                SELECT pg_terminate_backend(pid) FROM pg_stat_activity
                    WHERE datname = current_database() AND pid <> pg_backend_pid()"
            ))
            .await;
    }

    /// What was logged since this was last asked. A request is logged before it is answered, so all
    /// that came before is there once a request of its own is.
    pub async fn logged(&self) -> String {
        assert_eq!(self.browser().get("/no-such-page").await.status, 404);
        for _ in 0..500 {
            if self.log.lock().unwrap().contains("route=\"none\"") {
                return std::mem::take(&mut self.log.lock().unwrap());
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the log did not come");
    }

    /// Asks the program to stop, and gives all it printed.
    pub fn stop(&mut self) -> String {
        let mut process = self.process.take().unwrap();
        let kill = Command::new("kill").arg(process.id().to_string()).status();
        assert!(kill.unwrap().success());
        let mut said = String::new();
        let mut out = process.stdout.take().unwrap();
        out.read_to_string(&mut said).unwrap();
        assert!(process.wait().unwrap().success());
        said
    }

    pub fn browser(&self) -> Browser {
        Browser {
            http: self.http.clone(),
            base: self.base.clone(),
            cookies: BTreeMap::new(),
            headers: HeaderMap::new(),
            when_busy: None,
        }
    }

    /// What a command of the version that is started here printed, and whether it went well.
    pub fn run(&self, arguments: &[&str]) -> (bool, String) {
        ran(command_of(&self.program, &self.database, arguments))
    }

    pub fn setup_link(&self) -> String {
        let (good, said) = self.run(&["setup-link"]);
        assert!(good, "{said}");
        link_in(&said).unwrap()
    }

    /// Sets it up, with an owner whose passkey is given back beside the browser they did it in.
    pub async fn set_up(&self) -> (Browser, Passkey) {
        let mut browser = self.browser();
        let mut passkey = Passkey::new();
        let done = browser
            .make(&self.setup_link(), owner(), &mut passkey)
            .await;
        assert_eq!(done.status, 200, "{}", done.body);
        // The first signing key is made a moment after setup. Until then no app gets a token, and no letter
        // goes out. On a very busy machine Postgres can end the transaction in which it is made, and the next
        // try is a minute later.
        let since = Instant::now();
        let mut asks = self.browser();
        while asks.get("/oauth/keys").await.status != 200 {
            assert!(since.elapsed() < Duration::from_secs(90), "no signing key");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        (browser, passkey)
    }
}

pub fn owner() -> Value {
    json!({ "organization": "Northwind Dental", "name": "Robin Vega", "address": "robin@example.com" })
}

/// What a page says whose button was pressed without its script.
pub const SCRIPT_LOST: &str =
    "A part of this page did not load. Press again. If this stays, try another browser or network.";

pub struct Page {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: String,
}

impl Page {
    pub fn header(&self, name: &str) -> &str {
        let value = self.headers.get(name).map(|value| value.to_str().unwrap());
        value.unwrap_or_default()
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("{}", self.body))
    }

    pub fn code(&self) -> String {
        self.json()["code"].as_str().unwrap_or_default().to_owned()
    }

    /// Where it sends the browser, without the issuer that every such address has to begin with.
    pub fn onward(&self) -> String {
        let page_goes_on = self
            .body
            .split_once("http-equiv=\"refresh\" content=\"0;url=");
        let to = if let Some((_, to)) = page_goes_on {
            // It is a page like the others, and leads to no address but one of ours.
            assert_eq!(
                (self.status, self.header("cache-control")),
                (200, "no-store")
            );
            assert_eq!(self.header("referrer-policy"), "same-origin");
            assert_eq!(self.header("content-security-policy"), POLICY);
            to.split_once('"').unwrap().0.replace("&#38;", "&")
        } else if self.status == 200 {
            self.json()["go"].as_str().unwrap().to_owned()
        } else {
            assert_eq!(self.status, 303, "{}", self.body);
            self.header("location").to_owned()
        };
        to.strip_prefix(ISSUER).unwrap().to_owned()
    }

    pub fn form_token(&self) -> String {
        let marks = ["data-form=\"", "name=\"form\" value=\""];
        let after = marks.iter().find_map(|mark| self.body.split_once(mark));
        let (_, after) = after.unwrap_or_else(|| panic!("no form in {}", self.body));
        after.split_once('"').unwrap().0.to_owned()
    }
}

#[derive(Clone)]
pub struct Browser {
    http: reqwest::Client,
    pub base: String,
    pub cookies: BTreeMap<String, String>,
    /// Sent with everything, in place of what the browser would send.
    pub headers: HeaderMap,
    /// For one of very many at once: told that Hallkeep is doing as much as it can, as a busy machine makes it say,
    /// it sends the same again, as that page asks a person to. Any other answer is the answer. All who share this
    /// count how often, and there is an end to it.
    pub when_busy: Option<Arc<AtomicUsize>>,
}

/// How often so many together are told to try again, before something is wrong.
const MOST_BUSY: usize = 20;

/// The policy of every page, the console's and those on the way to an app too. All of it is here, so
/// that whoever loosens it for one page sees that it is for all.
pub const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

pub const SESSION: &str = "__Host-hk_session";
pub const BROWSER: &str = "__Host-hk_browser";

impl Browser {
    pub fn with(mut self, name: &'static str, value: &str) -> Self {
        let name = HeaderName::from_static(name);
        self.headers
            .insert(name, HeaderValue::from_str(value).unwrap());
        self
    }

    pub fn hash(&self) -> [u8; 32] {
        let token = &self.cookies[BROWSER];
        let hash = TokenHash::of_presented(TokenKind::Browser, token).unwrap();
        *hash.as_bytes()
    }

    async fn send(&mut self, mut request: reqwest::RequestBuilder) -> Page {
        loop {
            let again = self.when_busy.as_ref().and_then(|_| request.try_clone());
            let page = self.send_once(request).await;
            let (503, Some(again), Some(busy)) = (page.status, again, &self.when_busy) else {
                return page;
            };
            if !page.body.contains("Hallkeep is doing as much as it can") {
                return page;
            }
            let before = busy.fetch_add(1, Ordering::Relaxed);
            assert!(
                before < MOST_BUSY,
                "busy {before} times before: {}",
                page.body
            );
            tokio::time::sleep(Duration::from_secs(1)).await;
            request = again;
        }
    }

    async fn send_once(&mut self, request: reqwest::RequestBuilder) -> Page {
        let cookies: Vec<_> = self
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        let mut request = request.build().unwrap();
        if !cookies.is_empty() {
            let value = HeaderValue::from_str(&cookies.join("; ")).unwrap();
            request.headers_mut().insert("cookie", value);
        }
        for (name, value) in &self.headers {
            if value.is_empty() {
                request.headers_mut().remove(name);
            } else {
                request.headers_mut().insert(name, value.clone());
            }
        }
        let path = request.url().path().to_owned();
        let is_form = request.method() == reqwest::Method::POST
            && request.headers().get("content-type").is_some_and(|kind| {
                kind.as_bytes()
                    .starts_with(b"application/x-www-form-urlencoded")
            });
        // One of another site, or of a program, is not held by our policy.
        let is_ours = request.headers().get("origin") == Some(&HeaderValue::from_static(ISSUER));
        let response = self.http.execute(request).await.unwrap();
        // One of our pages can be where a form led, and browsers hold its `form-action` against each address
        // that comes after it. So `Onward` in signin makes a page of its own of this.
        let to = response.headers().get("location");
        let to = to.map_or("", |to| to.to_str().unwrap());
        assert!(
            path.starts_with("/oauth/") || !to.starts_with(&format!("{ISSUER}/oauth/continue")),
            "{path} leads on to an app by a redirect, at which browsers stop after a form"
        );
        assert!(
            !(is_form && is_ours) || is_here(to),
            "the form at {path} leads to {to} by a redirect, at which browsers stop"
        );
        for cookie in response.headers().get_all("set-cookie") {
            let cookie = cookie.to_str().unwrap();
            let (name, value) = cookie.split_once('=').unwrap();
            let value = value.split(';').next().unwrap();
            if value.is_empty() {
                self.cookies.remove(name);
            } else {
                self.cookies.insert(name.to_owned(), value.to_owned());
            }
        }
        Page {
            status: response.status().as_u16(),
            headers: response.headers().clone(),
            body: response.text().await.unwrap(),
        }
    }

    pub async fn get(&mut self, path: &str) -> Page {
        self.send(self.http.get(format!("{}{path}", self.base)))
            .await
    }

    /// Only asks what `get` would be answered.
    pub async fn head(&mut self, path: &str) -> Page {
        self.send(self.http.head(format!("{}{path}", self.base)))
            .await
    }

    /// As the script of a page of ours sends it.
    pub async fn post(&mut self, path: &str, body: &Value) -> Page {
        self.send_json(reqwest::Method::POST, path, body).await
    }

    pub async fn put(&mut self, path: &str, body: &Value) -> Page {
        self.send_json(reqwest::Method::PUT, path, body).await
    }

    pub async fn patch(&mut self, path: &str, body: &Value) -> Page {
        self.send_json(reqwest::Method::PATCH, path, body).await
    }

    pub async fn delete(&mut self, path: &str) -> Page {
        self.send_json(reqwest::Method::DELETE, path, &json!({}))
            .await
    }

    /// As a page of ours sends a file.
    pub async fn put_file(&mut self, path: &str, kind: &str, file: Vec<u8>) -> Page {
        let request = self
            .http
            .put(format!("{}{path}", self.base))
            .header("origin", ISSUER)
            .header("sec-fetch-site", "same-origin")
            .header("accept", "application/json")
            .header("content-type", kind)
            .body(file);
        self.send(request).await
    }

    async fn send_json(&mut self, method: reqwest::Method, path: &str, body: &Value) -> Page {
        let request = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header("origin", ISSUER)
            .header("sec-fetch-site", "same-origin")
            .header("accept", "application/json")
            .header("content-type", "application/json")
            .body(body.to_string());
        self.send(request).await
    }

    /// As a form on a page of ours sends it.
    pub async fn submit(&mut self, path: &str, body: String) -> Page {
        let request = self
            .http
            .post(format!("{}{path}", self.base))
            .header("origin", ISSUER)
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body);
        self.send(request).await
    }

    /// Opens the page at `path`, fills this in and sends it, as someone without a script does. The hidden
    /// fields are what the address holds.
    pub async fn fill_in(&mut self, path: &str, fields: &[(&str, &str)]) -> Page {
        let page = self.get(path).await;
        assert_eq!(page.status, 200, "{path}: {}", page.body);
        self.send_in(path, &page.form_token(), fields).await
    }

    /// The same with the token of a page that is open already.
    pub async fn send_in(&mut self, path: &str, form: &str, fields: &[(&str, &str)]) -> Page {
        let (path, hidden) = path.split_once('?').unwrap_or((path, ""));
        let mut body = encoded(&[&[("form", form)], fields].concat());
        if !hidden.is_empty() {
            body = format!("{body}&{hidden}");
        }
        self.submit(path, body).await
    }

    /// Presses the button for a passkey on a page that lost its script: the browser sends the form
    /// itself, with what is hidden in it and what was typed.
    pub async fn press_without_script(&mut self, page: &Page, typed: &[(&str, &str)]) -> Page {
        let (before, form) = page.body.split_once(" data-passkey=").unwrap();
        let (_, tag) = before.rsplit_once("<form ").unwrap();
        let path = tag.strip_prefix(&format!("method=\"post\" action=\"{ISSUER}"));
        let path = path.unwrap().strip_suffix('"').unwrap();
        let (form, _) = form.split_once("</form>").unwrap();
        let mut url = reqwest::Url::parse(ISSUER).unwrap();
        for hidden in form.split("<input type=\"hidden\" name=\"").skip(1) {
            let (name, value) = hidden.split_once("\" value=\"").unwrap();
            let (value, _) = value.split_once('"').unwrap();
            url.query_pairs_mut().append_pair(name, value);
        }
        url.query_pairs_mut().extend_pairs(typed);
        self.submit(path, url.query().unwrap().to_owned()).await
    }

    /// As a program sends it, or a page of another site: nothing says that it is ours.
    pub async fn send_form(&mut self, path: &str, fields: &[(&str, &str)]) -> Page {
        let request = self
            .http
            .post(format!("{}{path}", self.base))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(encoded(fields));
        self.send(request).await
    }

    /// What a browser asks before a page of another site may send something.
    pub async fn ask_before(&mut self, path: &str) -> Page {
        let url = format!("{}{path}", self.base);
        let request = self.http.request(reqwest::Method::OPTIONS, url);
        self.send(request).await
    }

    /// The page at `path` and the first step on it: the form's token, and what was asked.
    pub async fn start(&mut self, path: &str, fields: Value) -> (String, Value) {
        let page = self.get(path).await;
        assert_eq!(page.status, 200, "{}", page.body);
        let form = page.form_token();
        let sent = json!({ "form": form, "data": fields });
        let path = path.split('?').next().unwrap();
        let asked = self.post(&format!("{path}/start"), &sent).await;
        assert_eq!(asked.status, 200, "{}", asked.body);
        (form, asked.json())
    }

    pub async fn finish(
        &mut self,
        path: &str,
        form: &str,
        asked: &Value,
        credential: Value,
    ) -> Page {
        let data = json!({ "step": asked["step"], "credential": credential });
        let path = path.split('?').next().unwrap();
        self.post(
            &format!("{path}/finish"),
            &json!({ "form": form, "data": data }),
        )
        .await
    }

    pub async fn make(&mut self, path: &str, fields: Value, passkey: &mut Passkey) -> Page {
        let (form, asked) = self.start(path, fields).await;
        let made = passkey.make(&asked["options"]);
        self.finish(path, &form, &asked, made).await
    }

    pub async fn sign_in(&mut self, path: &str, passkey: &mut Passkey) -> Page {
        let (form, asked) = self.start(path, sign_in_fields(path)).await;
        let used = passkey.sign(&asked["options"]);
        self.finish(path, &form, &asked, used).await
    }

    pub async fn sign_out(&mut self) -> Page {
        let form = self.get("/apps").await.form_token();
        self.submit("/sign-out", format!("form={form}")).await
    }
}

/// Whether a redirect stays on this server.
fn is_here(to: &str) -> bool {
    to.is_empty()
        || (to.starts_with('/') && !to.starts_with("//"))
        || to
            .strip_prefix(ISSUER)
            .is_some_and(|path| path.is_empty() || path.starts_with(['/', '?']))
}

pub fn hash_of(session: &str) -> [u8; 32] {
    let hash = TokenHash::of_presented(TokenKind::Session, session).unwrap();
    *hash.as_bytes()
}

/// What a hidden field of a page holds.
pub fn field(page: &str, name: &str) -> String {
    let mark = format!("name=\"{name}\" value=\"");
    let (_, after) = page.split_once(&mark).unwrap_or_else(|| panic!("{page}"));
    after.split_once('"').unwrap().0.to_owned()
}

fn encoded(fields: &[(&str, &str)]) -> String {
    let mut url = reqwest::Url::parse("https://a.example.com").unwrap();
    url.query_pairs_mut().extend_pairs(fields);
    url.query().unwrap_or_default().to_owned()
}

/// The hidden fields of the sign-in page, which are what its address holds.
pub fn sign_in_fields(path: &str) -> Value {
    let fields = path.split_once('?').map_or("", |(_, fields)| fields);
    let fields = fields.split('&').filter_map(|field| field.split_once('='));
    fields
        .map(|(name, value)| (name.to_owned(), json!(value)))
        .collect()
}

/// A passkey in software. What a real one would never do is set in its fields.
#[derive(Clone)]
pub struct Passkey {
    pub key: Vec<u8>,
    pub id: Vec<u8>,
    pub handle: Vec<u8>,
    pub counter: u32,
    pub origin: String,
    pub domain: String,
    /// 1 is presence and 4 is the finger or PIN.
    pub flags: u8,
    pub spoil_signature: bool,
    /// How many bytes it says of itself, and the browser beside it, when that is more than has to be.
    pub says: usize,
    pub browser_says: usize,
    /// The key is one by RSA, as Windows Hello makes them.
    pub is_rsa: bool,
    /// A statement of its maker comes with a new one, though nobody asks for it, so that both have so many
    /// bytes.
    pub with_statement: usize,
}

const ATTESTED: u8 = 0x40;
const EXTENDED: u8 = 0x80;

/// An extension that nobody knows, with so many bytes in it.
fn unknown_extension(bytes: usize) -> Vec<u8> {
    let long = u16::try_from(bytes).unwrap().to_be_bytes();
    [&[0xa1, 0x61, b'x', 0x59], &long[..], &vec![0; bytes]].concat()
}

/// Bytes in CBOR, up to 64 KB of them.
fn bytes(some: &[u8]) -> Vec<u8> {
    let long = u16::try_from(some.len()).unwrap().to_be_bytes();
    [&[0x59], &long[..], some].concat()
}

/// A new passkey with what its maker states.
fn attestation(format: &str, statement: &[u8], data: &[u8]) -> Vec<u8> {
    let name = |name: &str| [&[0x60 | u8::try_from(name.len()).unwrap()], name.as_bytes()].concat();
    [
        vec![0xa3],
        name("fmt"),
        name(format),
        name("attStmt"),
        statement.to_vec(),
        name("authData"),
        bytes(data),
    ]
    .concat()
}

/// A new passkey with the certificates of its maker, two as from Windows Hello, so long in all.
fn stated(data: &[u8], client: &[u8], length: usize) -> Vec<u8> {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut names = rcgen::DistinguishedName::new();
    for (kind, name) in [
        (rcgen::DnType::CountryName, "US"),
        (rcgen::DnType::OrganizationName, "Northwind Keys"),
        (
            rcgen::DnType::OrganizationalUnitName,
            "Authenticator Attestation",
        ),
        (rcgen::DnType::CommonName, "Northwind Keys One"),
    ] {
        names.push(kind, name);
    }
    let certificate = |more: usize| {
        let mut made = rcgen::CertificateParams::default();
        made.distinguished_name = names.clone();
        made.is_ca = rcgen::IsCa::ExplicitNoCa;
        // An extension that nobody knows.
        let more =
            rcgen::CustomExtension::from_oid_content(&[1, 3, 6, 1, 4, 1, 99999, 1], vec![0; more]);
        made.custom_extensions.push(more);
        made.self_signed(&key).unwrap().der().to_vec()
    };
    let first = certificate(1000);
    let signs = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &key.serialize_der());
    let signed = [data, digest(&SHA256, client).as_ref()].concat();
    let signature = signs.unwrap().sign(&SystemRandom::new(), &signed).unwrap();
    let made = |more: usize| {
        let statement = [
            &b"\xa3\x63alg\x26\x63sig"[..],
            &bytes(signature.as_ref()),
            b"\x63x5c\x82",
            &bytes(&first),
            &bytes(&certificate(more)),
        ];
        attestation("packed", &statement.concat(), data)
    };
    // A signature can be a byte or two shorter than the one before.
    let mut more = length - made(1000).len() + 1000;
    loop {
        let made = made(more);
        match made.len().cmp(&length) {
            std::cmp::Ordering::Equal => return made,
            std::cmp::Ordering::Less => more += 1,
            std::cmp::Ordering::Greater => more -= 1,
        }
    }
}

impl Passkey {
    pub fn new() -> Self {
        let mut id = vec![0; 32];
        fill(&mut id).unwrap();
        let key = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_ASN1_SIGNING).unwrap();
        Self {
            key: key.to_pkcs8v1().unwrap().as_ref().to_vec(),
            id,
            handle: Vec::new(),
            counter: 0,
            origin: ISSUER.to_owned(),
            domain: DOMAIN.to_owned(),
            flags: 1 | 4,
            spoil_signature: false,
            says: 0,
            browser_says: 0,
            is_rsa: false,
            with_statement: 0,
        }
    }

    pub fn by_rsa() -> Self {
        let key = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
        Self {
            key: key.as_der().unwrap().as_ref().to_vec(),
            is_rsa: true,
            ..Self::new()
        }
    }

    fn key(&self) -> EcdsaKeyPair {
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &self.key).unwrap()
    }

    fn client_data(&self, kind: &str, options: &Value) -> Vec<u8> {
        let (challenge, origin) = (&options["challenge"], &self.origin);
        let mut data =
            json!({ "type": kind, "challenge": challenge, "origin": origin, "crossOrigin": false });
        if self.browser_says > 0 {
            data["more"] = "".into();
            let more = self.browser_says - data.to_string().len();
            data["more"] = "a".repeat(more).into();
        }
        data.to_string().into_bytes()
    }

    fn authenticator_data(&self, flags: u8) -> Vec<u8> {
        let mut data = digest(&SHA256, self.domain.as_bytes()).as_ref().to_vec();
        data.push(flags);
        data.extend(self.counter.to_be_bytes());
        data
    }

    /// What `navigator.credentials.create` gives.
    pub fn make(&mut self, options: &Value) -> Value {
        let handle = options["user"]["id"].as_str().unwrap();
        self.handle = URL_SAFE_NO_PAD.decode(handle).unwrap();
        let client = self.client_data("webauthn.create", options);
        let mut attestation = self.attestation(None);
        if self.says > 0 {
            let more = self.says - self.attestation(Some(0)).len();
            attestation = self.attestation(Some(more));
        }
        if self.with_statement > 0 {
            let data = self.new_data(None);
            attestation = stated(&data, &client, self.with_statement);
        }
        json!({
            "id": text(&self.id),
            "rawId": text(&self.id),
            "type": "public-key",
            "response": {
                "attestationObject": text(&attestation),
                "clientDataJSON": text(&client),
            },
        })
    }

    /// Nobody says who made it.
    fn attestation(&self, more: Option<usize>) -> Vec<u8> {
        attestation("none", &[0xa0], &self.new_data(more))
    }

    /// With so many bytes in an extension, if it has one.
    fn new_data(&self, more: Option<usize>) -> Vec<u8> {
        let extended = more.map_or(0, |_| EXTENDED);
        let mut data = self.authenticator_data(self.flags | ATTESTED | extended);
        data.extend([0; 16]);
        data.extend(u16::try_from(self.id.len()).unwrap().to_be_bytes());
        data.extend(&self.id);
        if self.is_rsa {
            let key = RsaKeyPair::from_pkcs8(&self.key).unwrap();
            data.extend([0xa4, 1, 3, 3, 0x39, 1, 0, 0x20]);
            data.extend(bytes(
                key.public_key().modulus().big_endian_without_leading_zero(),
            ));
            data.extend([0x21, 0x43, 1, 0, 1]);
        } else {
            let key = self.key();
            let point = key.public_key().as_ref();
            data.extend([0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32]);
            data.extend(&point[1..33]);
            data.extend([0x22, 0x58, 32]);
            data.extend(&point[33..65]);
        }
        data.extend(more.map(unknown_extension).unwrap_or_default());
        data
    }

    fn signature(&self, signed: &[u8]) -> Vec<u8> {
        let random = SystemRandom::new();
        if self.is_rsa {
            let key = RsaKeyPair::from_pkcs8(&self.key).unwrap();
            let mut signature = vec![0; key.public_modulus_len()];
            key.sign(&RSA_PKCS1_SHA256, &random, signed, &mut signature)
                .unwrap();
            signature
        } else {
            let signature = self.key().sign(&random, signed).unwrap();
            signature.as_ref().to_vec()
        }
    }

    /// What `navigator.credentials.get` gives.
    pub fn sign(&mut self, options: &Value) -> Value {
        self.counter += 1;
        let mut data = self.authenticator_data(self.flags);
        if self.says > 0 {
            data = self.authenticator_data(self.flags | EXTENDED);
            let more = self.says - data.len() - unknown_extension(0).len();
            data.extend(unknown_extension(more));
        }
        let client = self.client_data("webauthn.get", options);
        let signed = [&data, digest(&SHA256, &client).as_ref()].concat();
        let mut signature = self.signature(&signed);
        if self.spoil_signature {
            *signature.last_mut().unwrap() ^= 1;
        }
        json!({
            "id": text(&self.id),
            "rawId": text(&self.id),
            "type": "public-key",
            "response": {
                "authenticatorData": text(&data),
                "clientDataJSON": text(&client),
                "signature": text(&signature),
                "userHandle": text(&self.handle),
            },
        })
    }
}

pub fn text(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Keeps a request for a browser as the way in of an app will.
pub async fn pending(
    server: &Server,
    browser: &mut Browser,
    app: Option<Mention<AppId>>,
) -> String {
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
