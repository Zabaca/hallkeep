//! What is told of a sign-in that went wrong, and what mends it (ticket 18). Each thing that can be
//! wrong is brought about as an app or a person does it. It is explained by the command, what that says
//! to type is typed, and the same sign-in has to work. Run with `--nocapture` it prints all of it.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use hallkeep_core::{Missing, OrganizationId, Reason, RequestFault};

use super::ended::{OFFLINE, connect_offline};
use super::*;

/// Someone who helps, with a key and a shell.
struct Helper {
    server: String,
    key: String,
}

impl Helper {
    /// With the first key, which is an owner's.
    fn owner(server: &Server) -> Self {
        let (good, said) = support::run(&server.database, &["key", "create", "--owner", "--json"]);
        assert!(good, "{said}");
        let made: Value = serde_json::from_str(&said).unwrap();
        Self::with(server, &made)
    }

    fn with(server: &Server, made: &Value) -> Self {
        Self {
            server: server.base.clone(),
            key: made["secret"].as_str().unwrap().to_owned(),
        }
    }

    /// Another one, who may do less.
    fn makes(&self, server: &Server, role: &str) -> Self {
        let made = self.good(&format!(
            "hallkeep key create a-{role} --role {role} --json"
        ));
        Self::with(server, &serde_json::from_str(&made).unwrap())
    }

    /// Types a line just as it was printed, in a shell as people have one.
    fn types(&self, line: &str) -> (bool, String) {
        let program = Path::new(env!("CARGO_BIN_EXE_hallkeep"));
        let done = Command::new("/bin/sh")
            .args(["-c", line])
            .env_clear()
            .env("PATH", program.parent().unwrap())
            .env("HOME", env!("CARGO_TARGET_TMPDIR"))
            .env("HALLKEEP_SERVER", &self.server)
            .env("HALLKEEP_KEY", &self.key)
            .output()
            .unwrap();
        let said = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
        println!("$ {line}\n{said}");
        assert!(!said.contains('\u{2014}') && !said.contains("/api/v1") || line.contains("--json"));
        (done.status.success(), said)
    }

    fn good(&self, line: &str) -> String {
        let (good, said) = self.types(line);
        assert!(good, "{line}: {said}");
        said
    }

    /// The explanation as programs get it and as people do.
    fn explain(&self, asked: &str) -> Told {
        let said = self.good(&format!("hallkeep explain {asked}"));
        let json = self.good(&format!("hallkeep explain {asked} --json"));
        let json: Value = serde_json::from_str(&json).unwrap();
        assert!(said.contains(&format!("[{}]", json["code"].as_str().unwrap())));
        Told { said, json }
    }

    /// Types what the explanation says to, one after the other, and gives the last answer.
    fn mends(&self, told: &Told) -> Value {
        assert_eq!(told.json["fix"]["yours"], true, "{}", told.said);
        let mut last = Value::Null;
        for line in told.commands() {
            let line = line.replace("OFFER", last["id"].as_str().unwrap_or_default());
            last = serde_json::from_str(&self.good(&format!("{line} --json"))).unwrap();
        }
        last
    }
}

/// An explanation.
struct Told {
    said: String,
    json: Value,
}

impl Told {
    fn code(&self) -> &str {
        self.json["code"].as_str().unwrap()
    }

    /// The lines that are there to be typed.
    fn commands(&self) -> Vec<&str> {
        let (_, fix) = self.said.split_once("\nWhat to do").unwrap();
        let lines = fix.lines().map(str::trim);
        lines.filter(|line| line.starts_with("hallkeep ")).collect()
    }

    fn who_mends(&self) -> &str {
        self.json["fix"]["who"].as_str().unwrap()
    }

    /// The steps with what became of each, but for those that nothing is known of.
    fn steps(&self) -> Vec<(&str, &str)> {
        let steps = self.json["steps"].as_array().unwrap().iter();
        let text = |step: &'_ Value, name: &str| -> &'static str {
            Box::leak(step[name].as_str().unwrap().to_owned().into_boxed_str())
        };
        steps
            .map(|step| (text(step, "step"), text(step, "state")))
            .filter(|(_, state)| *state == "done" || *state == "stopped")
            .collect()
    }

    fn has(&self, parts: &[&str]) {
        for part in parts {
            assert!(
                self.said.contains(part),
                "{part:?} is not in: {}",
                self.said
            );
        }
    }
}

/// The number that a person or an app was told, wherever it stands.
fn reference_in(page: &Page) -> Option<String> {
    let number = if page.status == 303 {
        let to = Url::parse(page.header("location")).unwrap();
        let told = to
            .query_pairs()
            .find(|(name, _)| name == "error_description")?;
        told.1.split_once(" Reference ")?.1.to_owned()
    } else if page.header("content-type") == "application/json" {
        page.json()["reference"].as_str()?.to_owned()
    } else {
        page.body
            .split_once("give them this number: ")?
            .1
            .to_owned()
    };
    Some(number[..9].to_owned())
}

/// Everything there is to go wrong with.
struct World {
    server: Server,
    helper: Helper,
    browser: Browser,
    passkey: Passkey,
    colleague: Browser,
    wiki: App,
    crm: App,
}

impl World {
    async fn new() -> Self {
        let server = Server::start().await;
        let (browser, passkey) = server.set_up().await;
        let colleague = colleague(&server).await;
        Self {
            helper: {
                // What of it waits for a person is a test of approvals.
                let alone = "UPDATE organizations SET agents_need_approval = false";
                server.database.run(alone).await;
                Helper::owner(&server)
            },
            wiki: connect_offline(&server, "Wiki", true).await,
            crm: connect_offline(&server, "Crm", true).await,
            server,
            browser,
            passkey,
            colleague,
        }
    }

    async fn asks(&mut self, changes: &[(&str, &str)]) -> Page {
        self.browser.get(&self.wiki.asking(changes)).await
    }

    async fn code(&mut self) -> String {
        let page = self.asks(&[]).await;
        self.wiki.code(&page)
    }

    /// One of a sign-in that goes on.
    async fn code_for_tokens(&mut self) -> String {
        let page = self.asks(&[("scope", OFFLINE)]).await;
        self.wiki.code(&page)
    }

    async fn exchange(&mut self, code: &str, changes: &[(&str, &str)]) -> Page {
        self.wiki.exchange(&self.server, code, changes).await
    }

    async fn tokens(&mut self) -> Value {
        self.wiki.open(&self.server, &mut self.browser).await
    }

    async fn refresh(&mut self, tokens: &Value, changes: &[(&str, &str)]) -> Page {
        let token = &tokens["refresh_token"];
        self.wiki.refresh(&self.server, token, changes).await
    }

    /// Someone who is signed in elsewhere and signs out there.
    async fn elsewhere(&mut self) -> Browser {
        let mut elsewhere = self.server.browser();
        elsewhere.sign_in("/sign-in", &mut self.passkey).await;
        elsewhere
    }

    /// Does what is wrong in this way, and gives what came of it.
    async fn does(&mut self, why: RequestFault) -> Page {
        let slash = format!("{}/", self.wiki.redirect);
        match why {
            RequestFault::AppUnknown => self.asks(&[("client_id", "wiki")]).await,
            RequestFault::AppNotProven => {
                let code = self.code().await;
                let secret = self.wiki.secret.replace("a wrong one".to_owned());
                let page = self.exchange(&code, &[]).await;
                self.wiki.secret = secret;
                page
            }
            RequestFault::RedirectAddress => self.asks(&[("redirect_uri", &slash)]).await,
            RequestFault::Unreadable => self.asks(&[("response_type", "")]).await,
            RequestFault::NotSupported => self.asks(&[("response_type", "token")]).await,
            RequestFault::Scope => self.asks(&[("scope", "profile email")]).await,
            RequestFault::PkceMissing => {
                self.asks(&[("code_challenge", ""), ("code_challenge_method", "")])
                    .await
            }
            RequestFault::PkceMethod => self.asks(&[("code_challenge_method", "plain")]).await,
            // They are asked who they are, and it is still them.
            RequestFault::SomeoneElse => {
                let theirs = self.wiki.open(&self.server, &mut self.colleague).await;
                let hint = theirs["id_token"].as_str().unwrap();
                let path = self.wiki.asking(&[("id_token_hint", hint)]);
                through_sign_in(&mut self.browser, &mut self.passkey, &path).await
            }
            RequestFault::WayOfSignIn => {
                let asks = r#"{"id_token":{"acr":{"essential":true,"value":"mfa"}}}"#;
                self.asks(&[("claims", asks)]).await
            }
            RequestFault::CodeUnknown => {
                let none = RandomToken::new(TokenKind::Code).unwrap();
                self.exchange(none.expose(), &[]).await
            }
            RequestFault::CodeOfAnotherApp => {
                let code = self
                    .crm
                    .code(&self.browser.get(&self.crm.asking(&[])).await);
                self.exchange(&code, &[]).await
            }
            RequestFault::CodeExpired => {
                let code = self.code().await;
                let late = "UPDATE auth_codes SET expires_at = now() - interval '1 second'
                    WHERE used_at IS NULL";
                self.server.database.run(late).await;
                self.exchange(&code, &[]).await
            }
            RequestFault::CodeUsed => {
                let code = self.code().await;
                assert_eq!(self.exchange(&code, &[]).await.status, 200);
                self.exchange(&code, &[]).await
            }
            RequestFault::CodeOver => {
                let mut elsewhere = self.elsewhere().await;
                let code = self.wiki.code(&elsewhere.get(&self.wiki.asking(&[])).await);
                elsewhere.sign_out().await;
                self.exchange(&code, &[]).await
            }
            RequestFault::CodeRedirectAddress => {
                let code = self.code().await;
                self.exchange(&code, &[("redirect_uri", &slash)]).await
            }
            RequestFault::VerifierWrong => {
                let code = self.code().await;
                let other = VERIFIER.to_lowercase();
                self.exchange(&code, &[("code_verifier", &other)]).await
            }
            RequestFault::VerifierNotExpected => {
                self.helper.good("hallkeep app change wiki --pkce false");
                let without = [("code_challenge", ""), ("code_challenge_method", "")];
                let page = self.asks(&without).await;
                self.helper.good("hallkeep app change wiki --pkce true");
                self.exchange(&self.wiki.code(&page), &[]).await
            }
            RequestFault::RefreshNotAllowed => {
                let tokens = self.tokens().await;
                self.helper
                    .good("hallkeep app change wiki --offline-access false");
                self.refresh(&tokens, &[]).await
            }
            RequestFault::RefreshUnknown => {
                let none = RandomToken::new(TokenKind::Refresh).unwrap();
                self.refresh(&json!({ "refresh_token": none.expose() }), &[])
                    .await
            }
            RequestFault::RefreshOfAnotherApp => {
                let theirs = self.crm.open(&self.server, &mut self.browser).await;
                self.refresh(&theirs, &[]).await
            }
            RequestFault::RefreshExpired => {
                let tokens = self.tokens().await;
                let late = "UPDATE refresh_tokens SET expires_at = now() - interval '1 second'
                    WHERE used_at IS NULL";
                self.server.database.run(late).await;
                self.refresh(&tokens, &[]).await
            }
            RequestFault::RefreshOver => {
                let mut elsewhere = self.elsewhere().await;
                let tokens = self.wiki.open(&self.server, &mut elsewhere).await;
                elsewhere.sign_out().await;
                self.refresh(&tokens, &[]).await
            }
            RequestFault::RefreshScope => {
                let tokens = self.tokens().await;
                self.refresh(&tokens, &[("scope", "openid roles")]).await
            }
            RequestFault::TokenOfAnotherApp => {
                let theirs = self.crm.open(&self.server, &mut self.browser).await;
                let token = theirs["refresh_token"].as_str().unwrap();
                self.wiki.revoke(&self.server, token).await
            }
            RequestFault::SignOutAddress => {
                let address = [("post_logout_redirect_uri", "https://wiki.example.com/Bye")];
                self.signs_out(&address).await
            }
            // Without its client_id nobody could say whose request it was.
            RequestFault::SignOutHint => {
                let client_id = self.wiki.client_id.clone();
                self.signs_out(&[("id_token_hint", "nonsense"), ("client_id", &client_id)])
                    .await
            }
        }
    }

    /// How an app was set before says nothing of whether it is set right now.
    fn is_set_anew(&self) {
        for pkce in [false, true] {
            let line = format!("hallkeep app change wiki --pkce {pkce}");
            self.helper.good(&line);
        }
    }

    async fn signs_out(&mut self, changes: &[(&str, &str)]) -> Page {
        let mut elsewhere = self.elsewhere().await;
        let tokens = self.wiki.open(&self.server, &mut elsewhere).await;
        elsewhere
            .get(&self.wiki.signing_out(&tokens, changes))
            .await
    }

    /// The same sign-in once the explanation was followed. `typed` is the last answer to what was typed.
    async fn does_it_right(&mut self, why: RequestFault, typed: &Value) {
        let page = match why {
            RequestFault::AppNotProven => {
                let secret = typed["settings"]["client_secret"].as_str().unwrap();
                self.wiki.secret = Some(secret.to_owned());
                self.asks(&[]).await
            }
            // What the app sent is right now, just as it was.
            RequestFault::RedirectAddress => {
                let page = self.does(why).await;
                let to = page.header("location");
                assert!(
                    to.starts_with(&format!("{}/?code=", self.wiki.redirect)),
                    "{to}"
                );
                self.asks(&[]).await
            }
            RequestFault::SignOutAddress => {
                let page = self.does(why).await;
                assert_eq!(
                    (page.status, page.header("location")),
                    (303, "https://wiki.example.com/Bye?state=a%26b")
                );
                self.asks(&[]).await
            }
            RequestFault::PkceMissing => {
                let page = self.does(why).await;
                let page = self
                    .exchange(&self.wiki.code(&page), &[("code_verifier", "")])
                    .await;
                assert_eq!(page.status, 200, "{}", page.body);
                self.helper.good("hallkeep app change wiki --pkce true");
                self.asks(&[]).await
            }
            RequestFault::SomeoneElse => {
                let theirs = self.wiki.open(&self.server, &mut self.colleague).await;
                let hint = theirs["id_token"].as_str().unwrap();
                let asks = self
                    .wiki
                    .asking(&[("id_token_hint", hint), ("prompt", "none")]);
                self.colleague.get(&asks).await
            }
            // With a passkey, which is what the fix names first.
            RequestFault::WayOfSignIn => {
                let asks = r#"{"id_token":{"acr":{"essential":true,"value":"phr"}}}"#;
                self.asks(&[("claims", asks)]).await
            }
            RequestFault::SignOutHint => {
                let page = self.signs_out(&[]).await;
                assert_eq!(page.status, 303, "{}", page.body);
                self.asks(&[]).await
            }
            _ => self.asks(&[("scope", OFFLINE)]).await,
        };
        let code = self.wiki.code(&page);
        let tokens = self.wiki.tokens(&self.server, &code).await;
        if tokens["scope"] == OFFLINE {
            self.wiki.next(&self.server, &tokens).await;
        }
    }
}

/// Who is said to be able to mend a fault, whether by typing something, and what the explanation has to
/// say. A new fault does not compile before it is here, and in `World::does`.
fn expected(why: RequestFault) -> (&'static str, bool, &'static [&'static str]) {
    match why {
        // Nobody knows whose app it was, so the answer is for all who ask.
        RequestFault::AppUnknown => ("", false, &["client_id", "hallkeep app show APP"]),
        RequestFault::AppNotProven => ("admin", true, &["came with a wrong secret", "new-secret"]),
        RequestFault::RedirectAddress => (
            "admin",
            true,
            &[
                "Sent        https://wiki.example.com/callback/",
                "Registered  https://wiki.example.com/callback\n",
                "has a slash at the end",
            ],
        ),
        RequestFault::Unreadable => ("app_keeper", false, &["response_type=code"]),
        RequestFault::NotSupported => ("app_keeper", false, &["response_type=code"]),
        RequestFault::Scope => ("app_keeper", false, &["\"openid profile email\""]),
        RequestFault::PkceMissing => ("admin", true, &["Turn on PKCE in Wiki", "--pkce false"]),
        RequestFault::PkceMethod => ("app_keeper", false, &["S256"]),
        RequestFault::SomeoneElse => ("person", false, &["Robin Vega is signed in", ISSUER]),
        RequestFault::WayOfSignIn => ("person", false, &["with a passkey"]),
        RequestFault::CodeUnknown => ("app_keeper", false, &["never gave it", ISSUER]),
        RequestFault::CodeOfAnotherApp => ("app_keeper", false, &["given to another app"]),
        RequestFault::CodeExpired => ("app_keeper", false, &["too late"]),
        RequestFault::CodeUsed => ("app_keeper", false, &["twice with the same code"]),
        RequestFault::CodeOver => ("person", false, &["ended before Wiki came"]),
        RequestFault::CodeRedirectAddress => (
            "app_keeper",
            false,
            &["the same address both times", "has a slash at the end"],
        ),
        RequestFault::VerifierWrong => ("app_keeper", false, &["code_verifier", "two tabs"]),
        RequestFault::VerifierNotExpected => ("app_keeper", false, &["without a code_challenge"]),
        RequestFault::RefreshNotAllowed => ("admin", true, &["--offline-access true"]),
        RequestFault::RefreshUnknown => ("app_keeper", false, &["never gave it"]),
        RequestFault::RefreshOfAnotherApp => ("app_keeper", false, &["given to another app"]),
        RequestFault::RefreshExpired => ("person", false, &["longer ago than"]),
        RequestFault::RefreshOver => ("person", false, &["has ended"]),
        RequestFault::RefreshScope => ("app_keeper", false, &["asked for more"]),
        RequestFault::TokenOfAnotherApp => ("app_keeper", false, &["given to another app"]),
        RequestFault::SignOutAddress => (
            "admin",
            true,
            &[
                "Capital and small letters differ",
                "--logout https://wiki.example.com/Bye",
            ],
        ),
        RequestFault::SignOutHint => ("app_keeper", false, &["id_token_hint"]),
    }
}

/// The Done line of the ticket for what an app does wrong, at the token endpoint and everywhere else.
#[tokio::test]
async fn each_fault_of_an_app_is_explained_and_the_fix_mends_it() {
    let mut world = World::new().await;
    for why in RequestFault::ALL {
        println!("== {}", why.code());
        let (who, is_typed, says) = expected(why);
        if is_typed {
            world.is_set_anew();
        }
        let page = world.does(why).await;
        let reference = reference_in(&page).unwrap_or_else(|| panic!("{why:?}: {}", page.body));
        if why == RequestFault::AppUnknown {
            let (good, said) = world.helper.types(&format!("hallkeep explain {reference}"));
            assert!(
                !good && says.iter().all(|part| said.contains(part)),
                "{said}"
            );
            world.does_it_right(why, &Value::Null).await;
            continue;
        }
        let told = world.helper.explain(&reference);
        assert_eq!((told.code(), told.who_mends()), (why.code(), who));
        told.has(says);
        told.has(&["Wiki", &reference]);
        assert_eq!(told.json["mended"], false);
        assert_eq!(!told.commands().is_empty(), is_typed, "{}", told.said);
        let stopped: Vec<_> = told.json["steps"].as_array().unwrap().iter().collect();
        let stopped = stopped.iter().filter(|step| step["state"] == "stopped");
        assert_eq!(stopped.count(), 1, "{}", told.said);
        let typed = if is_typed {
            world.helper.mends(&told)
        } else {
            Value::Null
        };
        world.does_it_right(why, &typed).await;
        // What can be seen to be mended is said to be.
        let later = world.helper.explain(&reference);
        let is_seen =
            is_typed && why != RequestFault::AppNotProven && why != RequestFault::PkceMissing;
        assert_eq!(later.json["mended"], is_seen, "{}", later.said);
    }
    nothing_secret_is_kept(&world).await;
}

/// Neither the log that admins read nor the program's own has a code, a token or a secret in it.
async fn nothing_secret_is_kept(world: &World) {
    let all = "SELECT string_agg(details::text, ' ') FROM audit_log";
    let all = world.server.database.value(all).await + &world.server.logged().await;
    for secret in ["hk_", "a wrong one", VERIFIER, "eyJ"] {
        assert!(!all.contains(secret), "{secret} is in {all}");
    }
    assert!(!all.contains(&VERIFIER.to_lowercase()));
}

/// A refresh token that comes a second time, once nothing can have been lost.
#[tokio::test]
async fn a_token_that_came_twice_and_a_code_nobody_fetched_are_explained() {
    let mut world = World::new().await;
    let first = world.tokens().await;
    let second = world.wiki.next(&world.server, &first).await;
    world.wiki.next(&world.server, &second).await;
    let page = world.refresh(&first, &[]).await;
    let told = world.helper.explain(&reference_in(&page).unwrap());
    assert_eq!(
        (told.code(), told.who_mends()),
        ("refresh_replayed", "app_keeper")
    );
    told.has(&[
        "a second time",
        "Sign in to Wiki again",
        "signed in with a passkey",
    ]);
    let at = told.json["steps"].as_array().unwrap().iter();
    let at: Vec<_> = at.filter(|step| step["state"] == "done").collect();
    assert_eq!(at.len(), 8, "{}", told.said);
    world
        .does_it_right(RequestFault::RefreshOver, &Value::Null)
        .await;

    // The app never came for its tokens, and so nobody was shown a number.
    let asked = "--person robin@example.com --app wiki";
    let opened = world.helper.explain(asked);
    assert_eq!(
        (opened.code(), &opened.json["outcome"]),
        ("opened", &json!("opened"))
    );
    opened.has(&[
        "Robin Vega opened Wiki.",
        "exchanged the code",
        "look in its own log",
    ]);
    world.code().await;
    assert_eq!(world.helper.explain(asked).code(), "opened");
    let late =
        "UPDATE auth_codes SET expires_at = now() - interval '1 second' WHERE used_at IS NULL";
    world.server.database.run(late).await;
    let told = world.helper.explain(asked);
    assert_eq!(
        (told.code(), told.who_mends()),
        ("code_not_fetched", "app_keeper")
    );
    told.has(&[
        "never came",
        "https://login.example.com/.well-known/openid-configuration",
    ]);
    world
        .does_it_right(RequestFault::CodeUnknown, &Value::Null)
        .await;
    assert_eq!(world.helper.explain(asked).code(), "opened");
}

const ROBIN: &str = "--person robin@example.com --app wiki";

/// One of each reason that the decision has. `World::is_refused` does not compile without a new one.
fn reasons() -> [Reason; 9] {
    [
        Reason::Disabled,
        Reason::AppOff,
        Reason::NotAMember,
        Reason::Ended,
        Reason::NoAccess,
        Reason::ProofMissing(Missing::SignIn),
        Reason::ProofMissing(Missing::AnotherWay),
        Reason::ProofMissing(Missing::Method(BTreeSet::new())),
        Reason::ProofMissing(Missing::SecondStep),
    ]
}

impl World {
    async fn run(&self, sql: &str) {
        self.server.database.run(sql).await;
    }

    async fn own_organization_named(&self, name: &str) -> String {
        let named = format!("SELECT id FROM organizations WHERE name = '{name}'");
        self.server.database.value(named).await
    }

    async fn own_organization(&self) -> String {
        let own = "SELECT id FROM organizations WHERE name <> 'southwind'";
        self.server.database.value(own).await
    }

    /// The first person in a browser of their own, signed in by this alone.
    async fn signed_in_by(&self, by: SignedInBy) -> Browser {
        let person = "SELECT id FROM people WHERE name = 'Robin Vega'";
        let person = self.server.database.value(person).await.parse().unwrap();
        let token = RandomToken::new(TokenKind::Session).unwrap();
        let (hash, now) = (*token.hash().as_bytes(), OffsetDateTime::now_utc());
        let person = PersonId::from_uuid(person);
        let started = self.server.store.start_session(person, by, hash, now);
        started.await.unwrap().unwrap();
        let mut browser = self.server.browser();
        let cookie = token.expose().to_owned();
        browser.cookies.insert(SESSION.to_owned(), cookie);
        browser
    }

    /// Opens the app in a browser, and gives the page that says no.
    async fn sees_no(&self, browser: &mut Browser) -> Page {
        let to = browser.get(&self.wiki.asking(&[])).await.onward();
        assert!(to.starts_with("/no-access?"), "{to}");
        browser.get(&to).await
    }

    /// Has the first person refused for this reason, and gives what they or the app were shown.
    async fn is_refused(&mut self, reason: &Reason) -> Page {
        let mut browser = self.browser.clone();
        match reason {
            // It ends all that they had open, and is told once they show that it is them.
            Reason::Disabled => {
                self.run("UPDATE people SET disabled_at = now() WHERE name = 'Robin Vega'")
                    .await;
                let mut browser = self.server.browser();
                browser.sign_in("/sign-in", &mut self.passkey).await
            }
            Reason::AppOff => {
                self.helper.good("hallkeep app change wiki --enabled false");
                self.sees_no(&mut browser).await
            }
            Reason::NotAMember => {
                let own = self.own_organization().await;
                self.helper
                    .good(&format!("hallkeep app close wiki --to {own}"));
                self.sees_no(&mut browser).await
            }
            Reason::Ended => {
                self.run("UPDATE memberships SET ended_at = now() WHERE name = 'Robin Vega'")
                    .await;
                self.sees_no(&mut browser).await
            }
            Reason::NoAccess => {
                self.run("DELETE FROM access").await;
                self.sees_no(&mut browser).await
            }
            Reason::ProofMissing(missing) => match missing {
                // Someone who comes themselves is asked to sign in again. An app that renews its
                // tokens is told, once the organization takes only a sign-in of the last hour.
                Missing::SignIn => {
                    let tokens = self.tokens().await;
                    self.run(
                        r#"UPDATE organizations SET rules = '{"longest_hours": 1}';
                        SET LOCAL session_replication_role = replica;
                        UPDATE app_sessions SET auth_time = now() - interval '2 hours'"#,
                    )
                    .await;
                    self.refresh(&tokens, &[]).await
                }
                // They belong to a second organization, and come through its login to an app that is
                // open to the first alone.
                Missing::AnotherWay => {
                    let south = second_organization(&self.server, &self.wiki).await;
                    self.helper
                        .good(&format!("hallkeep app close wiki --to {south}"));
                    let south = OrganizationId::from_uuid(south.parse().unwrap());
                    let login = self.server.database.outside_login(south).await;
                    let mut browser = self.signed_in_by(SignedInBy::OutsideLogin(login)).await;
                    self.sees_no(&mut browser).await
                }
                Missing::Method(_) => {
                    let mut browser = self.signed_in_by(SignedInBy::EmailCode).await;
                    self.sees_no(&mut browser).await
                }
                Missing::SecondStep => {
                    let mut browser = self.signed_in_by(SignedInBy::Password).await;
                    self.sees_no(&mut browser).await
                }
            },
        }
    }
}

/// The Done line of the ticket for what the decision says no to.
#[tokio::test]
async fn each_reason_of_the_decision_is_explained_and_the_fix_mends_it() {
    for reason in reasons() {
        println!("== {}", reason.code());
        let mut world = World::new().await;
        let page = world.is_refused(&reason).await;
        let reference = reference_in(&page).unwrap_or_else(|| panic!("{reason:?}: {}", page.body));
        let told = |told: &Told, who: &str, says: &[&str]| {
            assert_eq!((told.code(), told.who_mends()), (reason.code(), who));
            told.has(says);
        };
        let explains = || world.helper.explain(&reference);
        // In no organization's log: they are told of nobody that somebody is disabled everywhere, nor
        // that they came through the login of another (ADR 0002).
        let is_told_to_nobody = || {
            let (good, said) = world.helper.types(&format!("hallkeep explain {reference}"));
            assert!(!good && said.contains("[sign_in_not_found]"), "{said}");
            assert!(
                said.contains("give the reference to whoever runs Hallkeep")
                    && said.contains("\"hallkeep audit --kind tries_refused\" shows how often"),
                "{said}"
            );
            let asked = world.helper.explain(ROBIN);
            assert!(
                !asked.said.contains(&reference) && !asked.json.to_string().contains(reason.code())
            );
            assert_eq!(asked.json["now"]["opens"], true);
            asked.has(&[
                "disabled in the whole Hallkeep",
                "ask for the reference on it",
            ]);
        };
        match &reason {
            Reason::Disabled => {
                is_told_to_nobody();
                world.run("UPDATE people SET disabled_at = NULL").await;
            }
            Reason::AppOff => {
                told(
                    &explains(),
                    "admin",
                    &["turned off", "app change wiki --enabled true"],
                );
                let asked = world.helper.explain(ROBIN);
                told(&asked, "admin", &["Robin Vega cannot open Wiki"]);
                world.helper.mends(&asked);
                assert_eq!(explains().json["mended"], true);
            }
            Reason::NotAMember => {
                let of_someone = explains();
                told(
                    &of_someone,
                    "admin",
                    &["offer make wiki --to TO", "Who it was is not told"],
                );
                assert_eq!(of_someone.json["person"], Value::Null);
                let asked = world.helper.explain(ROBIN);
                told(
                    &asked,
                    "admin",
                    &["not open to the people", "offer accept OFFER"],
                );
                world.helper.mends(&asked);
                // What was given went with it when the app was closed.
                let next = world.helper.explain(ROBIN);
                assert_eq!(next.code(), "no_access");
                world.helper.mends(&next);
            }
            Reason::Ended => {
                told(
                    &explains(),
                    "admin",
                    &[
                        "membership of Robin Vega",
                        "\"hallkeep person invite\" and their address",
                    ],
                );
                assert_eq!(world.helper.explain(ROBIN).code(), reason.code());
                // How somebody joins again is tested with invitations, and this is what comes of it.
                world
                    .run(
                        "SET LOCAL session_replication_role = replica;
                        UPDATE memberships SET ended_at = NULL",
                    )
                    .await;
                // What was given went with the membership, and that is what stands in the way now.
                let next = explains();
                assert_eq!(next.json["mended"], false);
                next.has(&[
                    "As things are now it would stop at something else",
                    "access grant",
                ]);
                world.helper.mends(&next);
                assert_eq!(explains().json["mended"], true);
            }
            Reason::NoAccess => {
                let explained = explains();
                told(
                    &explained,
                    "admin",
                    &[
                        "Neither Robin Vega nor a group",
                        "access grant --app wiki --person",
                    ],
                );
                assert_eq!(
                    explained.steps(),
                    [
                        ("request", "done"),
                        ("signed_in", "done"),
                        ("app", "done"),
                        ("membership", "done"),
                        ("access", "stopped")
                    ]
                );
                world.helper.mends(&explained);
                let after = explains();
                assert_eq!(
                    (&after.json["mended"], after.who_mends()),
                    (&json!(true), "person")
                );
                after.has(&["open the app again"]);
            }
            Reason::ProofMissing(missing) => {
                match missing {
                    Missing::AnotherWay => is_told_to_nobody(),
                    Missing::SignIn => told(&explains(), "person", &["longer ago than", "sign in"]),
                    Missing::Method(_) => told(
                        &explains(),
                        "person",
                        &[
                            "sign in with a passkey",
                            "choose to sign in as someone else",
                        ],
                    ),
                    Missing::SecondStep => {
                        told(&explains(), "person", &["second step", "with a passkey"])
                    }
                }
                let mut again = world.elsewhere().await;
                world.wiki.code(&again.get(&world.wiki.asking(&[])).await);
                continue;
            }
        }
        // The same person in the same browser. Whoever was disabled signs in anew.
        let mut browser = match reason {
            Reason::Disabled => world.elsewhere().await,
            _ => world.browser.clone(),
        };
        let code = world.wiki.code(&browser.get(&world.wiki.asking(&[])).await);
        world.wiki.tokens(&world.server, &code).await;
        let last = world.helper.explain(ROBIN);
        assert_eq!(
            (last.code(), &last.json["now"]["opens"]),
            ("opened", &json!(true))
        );
    }
}

/// When it is the rules that nobody can meet, nobody gets in, and signing in again would not help.
#[tokio::test]
async fn rules_that_nobody_can_meet_are_the_organizations_to_mend() {
    let mut world = World::new().await;
    world
        .run(r#"UPDATE organizations SET rules = '{"methods": "all", "idle_minutes": 5}'"#)
        .await;
    let told = world.helper.explain(ROBIN);
    assert_eq!(
        (told.who_mends(), &told.json["outcome"]),
        ("admin", &json!("would_stop"))
    );
    told.has(&[
        "Nobody can meet the sign-in rules",
        "hallkeep rules change ",
        "--method passkey",
    ]);
    let page = world
        .browser
        .clone()
        .get(&world.wiki.asking(&[("prompt", "none")]))
        .await;
    let told = world.helper.explain(&reference_in(&page).unwrap());
    assert_eq!(told.who_mends(), "admin");
    world.helper.mends(&told);
    world.does_it_right(RequestFault::Scope, &Value::Null).await;
}

/// Who may ask, and who is told to ask someone else for the fix.
#[tokio::test]
async fn whoever_may_not_mend_it_is_told_who_may() {
    let mut world = World::new().await;
    let page = world.is_refused(&Reason::NoAccess).await;
    let reference = reference_in(&page).unwrap();
    for (role, may) in [("helper", false), ("auditor", false), ("admin", true)] {
        let helper = world.helper.makes(&world.server, role);
        let told = helper.explain(&reference);
        assert_eq!(told.json["fix"]["yours"], may);
        assert_eq!((told.code(), told.who_mends()), ("no_access", "admin"));
        let asks = format!(
            "Your role here is {role}, which may not do this. Ask someone who is admin or owner."
        );
        assert_eq!(told.said.contains(&asks), !may, "{}", told.said);
        if !may {
            // What is there to be passed on is refused to them.
            for line in told.commands() {
                let (good, said) = helper.types(line);
                assert!(!good && said.contains("[not_permitted]"), "{said}");
            }
        }
    }
}

/// A question that says too little, or two things at once, is sent back with what to say.
#[tokio::test]
async fn a_question_that_is_not_one_is_sent_back() {
    let mut world = World::new().await;
    let page = world.is_refused(&Reason::NoAccess).await;
    let reference = reference_in(&page).unwrap();
    let own = world.own_organization().await;
    let somebody = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";
    for (asked, name) in [
        (String::new(), "reference"),
        (format!("person={somebody}"), "app"),
        ("app=wiki".to_owned(), "person"),
        (format!("reference={reference}&app=wiki"), "reference"),
        (
            format!("reference={reference}&person={somebody}&app=wiki"),
            "reference",
        ),
        // One thing is said of what cannot be read, and nothing of what goes with it.
        ("person=robin&app=wiki".to_owned(), "person"),
        ("reference=nonsense!".to_owned(), "reference"),
    ] {
        let path = format!("/api/v1/organizations/{own}/explanation?{asked}");
        let page = world.browser.get(&path).await;
        assert!((400..500).contains(&page.status), "{asked}: {}", page.body);
        let faults = page.json()["faults"].as_array().unwrap().clone();
        assert_eq!(faults.len(), 1, "{asked}: {faults:?}");
        assert!(faults[0].to_string().contains(name), "{asked}: {faults:?}");
        assert!(!faults[0]["fix"].as_str().unwrap().is_empty());
    }
    // Typed as somebody would who only heard of the command.
    let (good, said) = world.helper.types("hallkeep explain");
    assert!(!good && said.contains("[sign_in_not_said]"), "{said}");
    assert!(said.contains("hallkeep explain --person robin@example.com --app wiki"));
    // As people read a number out.
    let read_out = reference.to_lowercase().replace('-', "");
    assert_eq!(world.helper.explain(&read_out).code(), "no_access");
}

/// The walls: whose sign-in it was is told in the organization they came through. The one that the app
/// belongs to is told what its app sent, and not who came or from where.
#[tokio::test]
async fn an_organization_is_told_of_its_own_people_alone() {
    let mut world = World::new().await;
    // Sam is in the second organization alone, and was given nothing there.
    let session = RandomToken::new(TokenKind::Session).unwrap();
    let sql = include_str!("../../../../tests/front-check/another-organization.sql");
    let sql = sql.replace("{session}", session.expose());
    world
        .run(&format!(
            "{sql}; INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
            WHERE a.name = 'wiki' AND o.name = 'southwind'"
        ))
        .await;
    let mut sam = world.server.browser();
    let cookie = session.expose().to_owned();
    sam.cookies.insert(SESSION.to_owned(), cookie);
    let south = "SELECT id FROM organizations WHERE name = 'southwind'";
    let south = world.server.database.value(south).await;
    let made = [
        "key",
        "create",
        "--owner",
        "--organization",
        "southwind",
        "--json",
    ];
    let (good, made) = support::run(&world.server.database, &made);
    assert!(good, "{made}");
    let theirs = Helper::with(&world.server, &serde_json::from_str(&made).unwrap());
    let not_told = |said: &str| {
        for part in ["Sam", "sam@", "outhwind", south.as_str()] {
            assert!(!said.contains(part), "{part}: {said}");
        }
    };

    // Refused for what is wrong there: nothing of it is seen here, as if it had never been.
    let page = world.sees_no(&mut sam).await;
    let refused = reference_in(&page).unwrap();
    let there = theirs.explain(&refused);
    assert_eq!(
        (there.code(), &there.json["person"]["name"]),
        ("no_access", &json!("Sam Ito"))
    );
    let (good, here) = world
        .helper
        .types(&format!("hallkeep explain {refused} --json"));
    let (_, never) = world.helper.types("hallkeep explain 7F3K-20QX --json");
    assert!(!good);
    let without = |said: &str| {
        let mut said: Value = serde_json::from_str(said).unwrap();
        said["reference"] = Value::Null;
        said
    };
    assert_eq!(without(&here), without(&never));
    not_told(&here);
    for person in ["sam@example.com", "nobody@example.com"] {
        let line = format!("hallkeep explain --person {person} --app wiki");
        let (good, said) = world.helper.types(&line);
        assert!(!good && said.contains("[person_not_found]"), "{said}");
    }

    // The fix there opens it, though the app is another organization's.
    theirs.mends(&there);
    let code = world.wiki.code(&sam.get(&world.wiki.asking(&[])).await);
    let page = world
        .exchange(&code, &[("code_verifier", "x".repeat(43).as_str())])
        .await;
    let reference = reference_in(&page).unwrap();
    let there = theirs.explain(&reference);
    assert_eq!(
        (there.code(), there.who_mends()),
        ("verifier_wrong", "other_organization")
    );
    there.has(&[
        "Sam Ito did not get into Wiki",
        "Under the same reference it sees what the app sent",
    ]);
    let here = world.helper.explain(&reference);
    assert_eq!(
        (here.code(), here.who_mends()),
        ("verifier_wrong", "app_keeper")
    );
    assert_eq!(
        (&here.json["person"], &here.json["now"]),
        (&Value::Null, &Value::Null)
    );
    here.has(&[
        "Someone did not get into Wiki",
        "They came through another organization",
    ]);
    not_told(&here.said);
    not_told(&here.json.to_string());

    // That the app works is known here too, whoever it got in, and nothing else of it.
    let without = [("code_challenge", ""), ("code_challenge_method", "")];
    let mut stranger = world.server.browser();
    let page = stranger.get(&world.wiki.asking(&without)).await;
    let reference = reference_in(&page).unwrap();
    assert_eq!(world.helper.explain(&reference).commands().len(), 1);
    world.wiki.open(&world.server, &mut sam).await;
    let here = world.helper.explain(&reference);
    assert_eq!(here.commands(), [""; 0], "{}", here.said);
    // And not when: Sam is the only one there.
    here.has(&["Wiki has got people in with PKCE. If"]);
    not_told(&here.json.to_string());

    // Turned off here: who came is told nowhere, and by the person it is explained there.
    world
        .helper
        .good("hallkeep app change wiki --enabled false");
    let page = world.sees_no(&mut sam).await;
    let here = world.helper.explain(&reference_in(&page).unwrap());
    assert_eq!(here.code(), "app_off");
    not_told(&here.json.to_string());
    let app = &world.wiki.id;
    let there = theirs.explain(&format!("--person sam@example.com --app {app}"));
    assert_eq!(
        (there.code(), there.who_mends()),
        ("app_off", "other_organization")
    );
}

/// What an app has wrong most often: its own address, by a little.
#[tokio::test]
async fn an_address_that_is_nearly_right_is_put_beside_the_right_one() {
    let mut world = World::new().await;
    let right = world.wiki.redirect.clone();
    let path = |to: &str| format!("https://wiki.example.com{to}");
    assert_eq!(right, path("/callback"));
    for (sent, differs, can_be_added) in [
        (path("/callback/"), "slash_at_end", true),
        (path("/Callback"), "upper_case", true),
        (path("/oauth/callback"), "path", true),
        (
            "http://wiki.example.com/callback".to_owned(),
            "scheme",
            false,
        ),
        (
            "https://wiki.example.com:8443/callback".to_owned(),
            "port",
            false,
        ),
        (
            "https://wiki2.example.com/callback".to_owned(),
            "host",
            false,
        ),
        (
            "https%3A%2F%2Fwiki.example.com%2Fcallback".to_owned(),
            "encoded_twice",
            false,
        ),
        (path("/callback?key=hush"), "query", false),
        // What someone else wrote is cut, and what cannot be seen is told.
        (path("/callback\u{200b}"), "hidden", false),
        (path(&format!("/{}", "a".repeat(5000))), "path", false),
    ] {
        let page = world.asks(&[("redirect_uri", &sent)]).await;
        let told = world.helper.explain(&reference_in(&page).unwrap());
        assert_eq!(
            (told.code(), told.who_mends() == "admin"),
            ("redirect_address", can_be_added),
            "{}",
            told.said
        );
        let compared = &told.json["compared"];
        assert_eq!(compared["registered"], right, "{sent}");
        // Nobody is sent to an address that is not the app's, so the app heard nothing of it.
        assert_eq!(told.json["told_app"], Value::Null);
        assert_eq!(compared["differences"][0]["what"], differs, "{compared}");
        told.has(&[&right]);
        assert!(!told.said.contains("hush") && !told.said.contains('\u{1b}'));
        assert!(told.said.len() < 4000, "{}", told.said.len());
        if can_be_added {
            world.helper.mends(&told);
            let page = world.asks(&[("redirect_uri", &sent)]).await;
            assert!(page.header("location").starts_with(&sent), "{}", page.body);
        } else {
            assert_eq!(told.commands(), [""; 0]);
        }
    }
    for twice in ["\u{1b}[31m", "\0"] {
        let sent = path(&format!("/callback{twice}"));
        let page = world.asks(&[("redirect_uri", &sent)]).await;
        let told = world.helper.explain(&reference_in(&page).unwrap());
        assert_eq!(told.json["compared"], Value::Null);
        told.has(&["not in a way that can be read", &right]);
    }
}

/// What the API and the command say of an app beside it goes along with what became of its sign-ins, and
/// with what an explanation says.
#[tokio::test]
async fn an_app_says_whether_it_gets_people_in() {
    let mut world = World::new().await;
    let stands = |world: &World| {
        let shown = world.helper.good("hallkeep app show wiki --json");
        let shown: Value = serde_json::from_str(&shown).unwrap();
        let listed = world.helper.good("hallkeep app list --json");
        let listed: Value = serde_json::from_str(&listed).unwrap();
        let mut listed = listed["items"].as_array().unwrap().iter();
        let listed = listed.find(|app| app["name"] == "wiki").unwrap();
        assert_eq!(listed["sign_ins"], shown["sign_ins"]);
        shown["sign_ins"].clone()
    };
    let state = |state: &str, ever_worked: bool| {
        json!({ "state": state, "ever_worked": ever_worked, "last_at": null,
            "stopped_since": null, "reference": null, "why": null, "why_since": null,
            "unfinished": null })
    };
    let for_this_reason = |world: &World, why: &str, ever_worked: bool| {
        let mut said = stands(world);
        assert_eq!(said["why"], why, "{said}");
        assert_eq!(said["why_since"].is_string(), why == "changed");
        said["why"] = Value::Null;
        said["why_since"] = Value::Null;
        assert_eq!(said, state("not_known", ever_worked));
    };
    let says = |world: &World, what: &str| {
        for command in ["hallkeep app show wiki", "hallkeep app list"] {
            let said = world.helper.good(command);
            assert!(said.contains(what), "{what}: {said}");
        }
    };
    assert_eq!(stands(&world), state("never_tried", false));
    says(&world, "never tried");

    // An address that is not its own, and the fix.
    let slash = format!("{}/", world.wiki.redirect);
    let page = world.asks(&[("redirect_uri", &slash)]).await;
    let reference = reference_in(&page).unwrap();
    let stopped = stands(&world);
    assert_eq!(
        (&stopped["state"], &stopped["reference"]),
        (&json!("stopped"), &json!(reference))
    );
    assert!(stopped["stopped_since"].is_string());
    assert_eq!(stopped["ever_worked"], false);
    says(&world, "nobody got in yet, tried since ");
    let said = world.helper.good("hallkeep app show wiki");
    assert!(said.contains(&format!("hallkeep explain {reference}")));
    world.helper.mends(&world.helper.explain(&reference));
    for_this_reason(&world, "changed", false);

    // It is sent a code, and cannot use it or never comes for it. Neither is an app that ever worked.
    world.does(RequestFault::AppNotProven).await;
    let stopped = stands(&world);
    assert_eq!(
        (&stopped["state"], &stopped["ever_worked"]),
        (&json!("stopped"), &json!(false))
    );
    world.code().await;
    world
        .run("UPDATE auth_codes SET expires_at = now() - interval '1 second' WHERE used_at IS NULL")
        .await;
    let stopped = stands(&world);
    assert_eq!(
        (&stopped["state"], &stopped["ever_worked"]),
        (&json!("stopped"), &json!(false))
    );
    let worked = "SELECT count(*) FROM apps_that_worked";
    assert_eq!(world.server.database.value(worked).await, "0");

    // Somebody gets in, and what a stranger sends after that stops nothing.
    world.tokens().await;
    let works = stands(&world);
    assert_eq!(
        (&works["state"], &works["ever_worked"]),
        (&json!("works"), &json!(true))
    );
    until_kept(&world).await;
    assert!(works["last_at"].is_string());
    let wrong = [("redirect_uri", "https://wiki.example.com/mallory")];
    let page = world.server.browser().get(&world.wiki.asking(&wrong)).await;
    let mut beside = works.clone();
    beside["reference"] = json!(reference_in(&page).unwrap());
    assert_eq!(stands(&world), beside);
    says(&world, "works, last ");

    // Now the app sends its secret wrongly, after it was given another one.
    world.helper.good("hallkeep app new-secret wiki");
    for_this_reason(&world, "changed", true);
    let said = world.helper.good("hallkeep app show wiki");
    assert!(said.contains("nobody of this organization has got in since it was changed on "));
    says(&world, "changed");
    let code = world.code().await;
    let page = world.exchange(&code, &[]).await;
    let stopped = stands(&world);
    assert_eq!(stopped["state"], "stopped");
    assert_eq!(stopped["reference"], page.json()["reference"]);
    assert_eq!(stopped["ever_worked"], true);
    says(&world, "stopped, since ");

    // It stays so until the app has the right one.
    let made = world.helper.good("hallkeep app new-secret wiki --json");
    let made: Value = serde_json::from_str(&made).unwrap();
    world.wiki.secret = made["settings"]["client_secret"]
        .as_str()
        .map(str::to_owned);
    world.tokens().await;
    assert_eq!(stands(&world)["state"], "works");
    until_kept(&world).await;

    // Days later nobody is signed in to it any more, and what a stranger sends is no sign that it broke.
    let days = "SET session_replication_role = replica; DELETE FROM app_sessions;
        DELETE FROM audit_log WHERE kind NOT IN ('app_opened', 'app_added');
        UPDATE audit_log SET at = at - interval '9 days';
        UPDATE audit_log_about SET at = at - interval '9 days';
        UPDATE apps SET set_at = set_at - interval '9 days';
        UPDATE oidc_connections SET set_at = set_at - interval '9 days';
        UPDATE app_organizations SET created_at = created_at - interval '9 days'";
    world.run(days).await;
    for_this_reason(&world, "long_ago", true);
    let page = world.server.browser().get(&world.wiki.asking(&wrong)).await;
    let quiet = stands(&world);
    assert_eq!(quiet["state"], "not_known");
    assert_eq!(quiet["reference"], json!(reference_in(&page).unwrap()));
    // Nor when the log goes back no further than to that.
    world.run("SET session_replication_role = replica; DELETE FROM audit_log WHERE kind = 'app_opened'").await;
    let cut = stands(&world);
    assert_eq!(
        (&cut["state"], &cut["ever_worked"]),
        (&json!("not_known"), &json!(true))
    );
    world
        .run("SET session_replication_role = replica; DELETE FROM audit_log")
        .await;
    for_this_reason(&world, "long_ago", true);
}

/// Days ago it worked, and since its secret is wrong nobody gets in, though nothing was changed here.
#[tokio::test]
async fn an_app_that_gets_nobody_in_any_more_is_not_said_to_work() {
    let mut world = World::new().await;
    world.tokens().await;
    until_kept(&world).await;
    let ago = "SET session_replication_role = replica;
        UPDATE apps SET set_at = set_at - interval '5 days';
        UPDATE oidc_connections SET set_at = set_at - interval '5 days';
        UPDATE app_organizations SET created_at = created_at - interval '5 days';
        UPDATE audit_log SET at = at - interval '4 days';
        UPDATE audit_log_about SET at = at - interval '4 days';
        UPDATE app_sessions SET created_at = created_at - interval '4 days';
        DELETE FROM auth_codes";
    world.run(ago).await;
    assert_eq!(sign_ins(&world)["state"], "works");
    let first = world.does(RequestFault::AppNotProven).await;
    let since = sign_ins(&world);
    assert_eq!(since["state"], "stopped");
    assert_eq!(since["reference"], json!(reference_in(&first).unwrap()));
    for _ in 0..3 {
        world.does(RequestFault::AppNotProven).await;
    }
    let last = world.does(RequestFault::AppNotProven).await;
    let stopped = sign_ins(&world);
    assert_eq!(stopped["ever_worked"], true);
    assert_eq!(stopped["stopped_since"], since["stopped_since"]);
    let reference = reference_in(&last).unwrap();
    assert_eq!(stopped["reference"], json!(reference));
    // An explanation goes by the same, and has the command that mends it.
    let told = world.helper.explain(&reference);
    assert_eq!(told.commands(), ["hallkeep app new-secret wiki"]);
    // The next sign-in that goes well ends it, for good.
    world.tokens().await;
    assert_eq!(sign_ins(&world)["state"], "works");
    until_kept(&world).await;
}

/// Neither a link that somebody follows who is signed in, nor another name.
#[tokio::test]
async fn a_strangers_link_that_somebody_follows_stops_no_app() {
    let mut world = World::new().await;
    world.tokens().await;
    until_kept(&world).await;
    world
        .helper
        .good("hallkeep app change wiki --title Handbook");
    assert_eq!(sign_ins(&world)["reference"], Value::Null);
    let wrong = [("redirect_uri", "https://wiki.example.com/mallory")];
    let page = world.asks(&wrong).await;
    let shown = sign_ins(&world);
    assert_eq!(shown["state"], "works");
    assert_eq!(shown["reference"], json!(reference_in(&page).unwrap()));
    // Nor after a change that counts.
    world.is_set_anew();
    world.asks(&wrong).await;
    assert_eq!(sign_ins(&world)["state"], "not_known");
}

/// One closed tab is nothing. When it goes on so it can be the app, and is no reason to make it less safe:
/// whoever has a page can send people to the app's own address and nothing more.
#[tokio::test]
async fn an_app_that_comes_for_nobody_any_more_is_not_known_to_work() {
    let mut world = World::new().await;
    world.tokens().await;
    until_kept(&world).await;
    let without = [("code_challenge", ""), ("code_challenge_method", "")];
    let page = world
        .server
        .browser()
        .get(&world.wiki.asking(&without))
        .await;
    let reference = reference_in(&page).unwrap();
    for state in ["works", "works", "not_known"] {
        world.code().await;
        world
            .run("UPDATE auth_codes SET expires_at = now() - interval '1 second' WHERE used_at IS NULL AND expires_at > now()")
            .await;
        assert_eq!(sign_ins(&world)["state"], state);
    }
    let stands = sign_ins(&world);
    assert_eq!(stands["reference"], Value::Null);
    assert_eq!(
        (&stands["why"], &stands["unfinished"]),
        (&json!("unfinished"), &json!(3))
    );
    assert!(stands["why_since"].is_string());
    let said = world.helper.good("hallkeep app show wiki");
    assert!(
        said.contains("it is not known whether it still works: the last 3 sign-ins were begun and not finished, since "),
        "{said}"
    );
    let said = world.helper.good("hallkeep app list");
    assert!(
        said.contains("not known, the last 3 were not finished"),
        "{said}"
    );
    let told = world.helper.explain(&reference);
    assert_eq!(told.commands(), [""; 0], "{}", told.said);
    world.tokens().await;
    assert_eq!(sign_ins(&world)["state"], "works");
}

fn sign_ins(world: &World) -> Value {
    let shown = world.helper.good("hallkeep app show wiki --json");
    let shown: Value = serde_json::from_str(&shown).unwrap();
    shown["sign_ins"].clone()
}

/// That an app works, or does again, is written down once somebody was answered.
async fn until_kept(world: &World) {
    let kept = "SELECT count(*) FROM apps_that_worked WHERE went_wrong_at IS NULL";
    for _ in 0..1000 {
        if world.server.database.value(kept).await != "0" {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("nothing was written down");
}

/// It is held against what is registered now, and not against what was when the app asked.
#[tokio::test]
async fn an_address_is_held_against_those_that_are_registered_now() {
    let mut world = World::new().await;
    let slash = format!("{}/", world.wiki.redirect);
    let page = world.asks(&[("redirect_uri", &slash)]).await;
    let early = reference_in(&page).unwrap();
    let page = world.does(RequestFault::SignOutAddress).await;
    let out = reference_in(&page).unwrap();
    world
        .run(
            "UPDATE oidc_connections SET logout_addresses = '{}',
                redirect_addresses = ARRAY['https://wiki.example.com/new']",
        )
        .await;
    let told = world.helper.explain(&early);
    let registered = &told.json["compared"]["registered"];
    assert_eq!(registered, "https://wiki.example.com/new");
    // Where people go after signing in is not where they go after signing out.
    let told = world.helper.explain(&out);
    told.has(&["Wiki has no such address here"]);
    assert!(!told.said.contains("/new"), "{}", told.said);
}

/// Its address comes and goes with the front check, and is never put in the list.
#[tokio::test]
async fn the_address_of_a_front_check_is_one_that_the_app_has() {
    let mut world = World::new().await;
    let back = |host: &str| format!("https://{host}/_hallkeep/back");
    let to = async |world: &mut World, address: &str| {
        let page = world.asks(&[("redirect_uri", address)]).await;
        reference_in(&page)
    };
    let early = to(&mut world, &back("wiki.example.com")).await.unwrap();
    let told = world.helper.explain(&early);
    told.has(&["has no front check", "hallkeep front-check add wiki --host"]);
    assert_eq!(told.commands(), [""; 0]);
    world
        .helper
        .good("hallkeep front-check add wiki --host wiki.example.com");
    world
        .helper
        .explain(&early)
        .has(&["That is mended by now."]);
    assert_eq!(to(&mut world, &back("wiki.example.com")).await, None);

    // Held against it as against the others, and the command names those of the list alone.
    let wrong = format!("{}/", back("wiki.example.com"));
    let wrong = to(&mut world, &wrong).await.unwrap();
    let told = world.helper.explain(&wrong);
    let registered = &told.json["compared"]["registered"];
    assert_eq!(registered, &json!(back("wiki.example.com")));
    assert_eq!(told.commands(), [""; 0]);
    let slash = format!("{}/", world.wiki.redirect);
    let wrong = to(&mut world, &slash).await.unwrap();
    let told = world.helper.explain(&wrong);
    world.helper.mends(&told);
    assert_eq!(to(&mut world, &slash).await, None);
    assert_eq!(to(&mut world, &back("wiki.example.com")).await, None);

    // Somebody has a page of before still open.
    world
        .helper
        .good("hallkeep front-check change wiki --host docs.example.com");
    let late = to(&mut world, &back("wiki.example.com")).await.unwrap();
    let told = world.helper.explain(&late);
    assert_eq!(told.who_mends(), "person");
    told.has(&["by an old link", &back("docs.example.com")]);
}

#[tokio::test]
async fn a_stranger_has_no_command_printed_about_someone_who_got_in() {
    let mut world = World::new().await;
    world.tokens().await;
    let mut stranger = world.server.browser();
    let id = world.wiki.client_id.clone();
    let guess = [
        ("grant_type", "authorization_code"),
        ("code", "x"),
        ("client_id", id.as_str()),
        ("client_secret", "guess"),
    ];
    let mut wrong = Vec::new();
    for what in ["no pkce", "secret", "address"] {
        match what {
            "no pkce" => {
                let without = [("code_challenge", ""), ("code_challenge_method", "")];
                stranger.get(&world.wiki.asking(&without)).await;
            }
            "secret" => {
                stranger.send_form("/oauth/token", &guess).await;
            }
            _ => {
                let to = [("redirect_uri", "https://wiki.example.com/pages/mallory")];
                stranger.get(&world.wiki.asking(&to)).await;
            }
        }
        let told = world.helper.explain(ROBIN);
        if told.said.contains("Robin Vega did not get into") || told.said.contains("\n  hallkeep ")
        {
            wrong.push((what, told.said));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn what_a_stranger_sent_is_not_said_of_robin() {
    let world = World::new().await;
    let made_up = [("redirect_uri", "https://other.example.net/callback")];
    let mut stranger = world.server.browser();
    let page = stranger.get(&world.wiki.asking(&made_up)).await;
    let told = world.helper.explain(ROBIN);
    assert!(
        !told.said.contains("Robin Vega did not get into Wiki"),
        "{}",
        told.said
    );
    // It is told apart, as nobody's.
    let reference = reference_in(&page).unwrap();
    assert_eq!(told.code(), "opened");
    told.has(&[
        "Wiki has also been turned away without it being known who came",
        "Anyone can send such a request",
        &reference,
    ]);
    let told = world.helper.explain(&reference);
    told.has(&["It is not known who sent this", "need not be its own"]);
    assert_eq!(told.json["person"], Value::Null);
}

/// What makes an app less safe, or stops it, is no way to mend what works, whether it worked before or
/// after, and whoever's browser it was.
#[tokio::test]
async fn nothing_is_to_be_changed_about_an_app_that_works() {
    let mut world = World::new().await;
    for (why, shown) in [
        (RequestFault::PkceMissing, "with PKCE, last at"),
        (RequestFault::AppNotProven, "the right secret, last at"),
        (
            RequestFault::RedirectAddress,
            "the one that was sent is not among those",
        ),
    ] {
        world.is_set_anew();
        let reference = reference_in(&world.does(why).await).unwrap();
        let before = world.helper.explain(&reference);
        assert_eq!(before.commands().len(), 1, "{}", before.said);
        // With what it can be a mistake to type.
        before.has(
            &["it need not be", "Before you change anything"].map(|part| {
                if why == RequestFault::AppNotProven || part.starts_with("Before") {
                    part
                } else {
                    "a link on any page can ask for this in its name"
                }
            }),
        );
        world.tokens().await;
        let again = match why {
            // Only somebody who was let in has a code, so the app gets nobody in any more: see
            // `an_app_that_gets_nobody_in_any_more_is_not_said_to_work`.
            RequestFault::AppNotProven => reference.clone(),
            _ => reference_in(&world.does(why).await).unwrap(),
        };
        for reference in [&reference, &again] {
            let after = world.helper.explain(reference);
            assert_eq!(after.commands(), [""; 0], "{}", after.said);
            assert_eq!(after.who_mends(), "app_keeper");
            after.has(&[
                "Robin Vega got into Wiki, last at",
                "and not with this request",
                shown,
            ]);
            // Someone whose own address it is can add it, and is told what that lets in.
            if why == RequestFault::RedirectAddress {
                after.has(&[
                    "look at that twice, because whoever answers there can sign in",
                    "send it as \"--redirect\" with \"hallkeep app change wiki\", together with every one that is there now",
                    "one that is left out stops working",
                ]);
            } else {
                after.has(&["There is nothing to change here"]);
            }
        }
        let asked = world.helper.explain(ROBIN);
        if why != RequestFault::AppNotProven {
            assert_eq!(asked.code(), why.code());
        }
        assert_eq!(asked.commands(), [""; 0], "{}", asked.said);
    }
    let page = world.does(RequestFault::Scope).await;
    let told = world.helper.explain(&reference_in(&page).unwrap());
    told.has(&["Wiki gets people in as it is set now"]);
}

#[tokio::test]
async fn an_app_works_as_long_as_it_is_set_so_and_came_for_its_tokens() {
    let mut world = World::new().await;
    let mut stranger = world.server.browser();
    let without = [("code_challenge", ""), ("code_challenge_method", "")];
    let page = stranger.get(&world.wiki.asking(&without)).await;
    let reference = reference_in(&page).unwrap();
    let works = |world: &World| world.helper.explain(&reference).commands().is_empty();
    // A code that was given and then found wrong is no time at which it worked.
    let code = world.code().await;
    let other = VERIFIER.to_lowercase();
    let page = world.exchange(&code, &[("code_verifier", &other)]).await;
    assert_eq!(page.status, 400);
    assert!(!works(&world));
    world.tokens().await;
    assert!(works(&world));
    // What nobody fetches hides nothing, however much there is of it.
    for _ in 0..30 {
        world.code().await;
    }
    assert!(works(&world));
    // The used code goes long before the sign-in does.
    world
        .run(
            "SET session_replication_role = replica;
            UPDATE app_sessions SET created_at = created_at - interval '3 hours';
            UPDATE app_organizations SET created_at = created_at - interval '4 hours';
            UPDATE oidc_connections SET set_at = set_at - interval '4 hours';
            UPDATE apps SET set_at = set_at - interval '4 hours'",
        )
        .await;
    world
        .run(
            "SET session_replication_role = replica;
            DELETE FROM auth_codes WHERE used_at IS NOT NULL",
        )
        .await;
    assert!(works(&world));
    // Set in another way since, it says nothing that it worked before that.
    world.is_set_anew();
    assert!(!works(&world));
}

#[tokio::test]
async fn a_link_on_another_site_has_no_command_printed_without_a_warning() {
    let mut world = World::new().await;
    world.tokens().await;
    let without = [("code_challenge", ""), ("code_challenge_method", "")];
    let link = world.wiki.asking(&without);
    world.browser.get(&link).await;
    let told = world.helper.explain(ROBIN);
    let offers = !told.json["fix"]["requests"].as_array().unwrap().is_empty();
    let notes = told.json["notes"].as_array().unwrap();
    assert!(!offers || !notes.is_empty(), "{}\n{}", told.said, told.json);
    assert!(!offers, "{}", told.said);
    let codes: Vec<_> = notes.iter().map(|note| &note["code"]).collect();
    assert!(codes.contains(&&json!("sender_not_known")), "{}", told.said);
}

#[tokio::test]
async fn a_hidden_letter_is_not_mended() {
    let mut world = World::new().await;
    let sent = format!("{}\u{200b}", world.wiki.redirect);
    let page = world.asks(&[("redirect_uri", &sent)]).await;
    let told = world.helper.explain(&reference_in(&page).unwrap());
    assert_eq!(told.json["mended"], false, "{}", told.said);
    assert_eq!(world.helper.explain(ROBIN).code(), "redirect_address");
}

/// Of an address that is not kept whole it is never said that it is there now, nor that it is not.
#[tokio::test]
async fn an_address_that_was_added_is_told_as_far_as_it_is_known() {
    let mut world = World::new().await;
    let right = world.wiki.redirect.clone();
    let sent = format!("{right}?tenant=hush");
    let page = world.asks(&[("redirect_uri", &sent)]).await;
    let reference = reference_in(&page).unwrap();
    let told = world.helper.explain(&reference);
    told.has(&["?tenant=...", "something was left out", "app change wiki"]);
    assert_eq!(told.commands(), [""; 0]);
    let add = |sent: &str| {
        let line = format!("hallkeep app change wiki --redirect '{right}' --redirect '{sent}'");
        world.helper.good(&line)
    };
    add(&format!("{right}/other"));
    let told = world.helper.explain(&reference);
    told.has(&["Set the address in Wiki to"]);
    add(&sent);
    let told = world.helper.explain(&reference);
    assert_eq!(told.json["mended"], false);
    told.has(&["An address like the one that was sent was added since"]);
}

/// There is no command for what the API would refuse, nor for an address that leads somewhere else than
/// it looks.
#[tokio::test]
async fn an_address_is_offered_only_when_it_can_be_added() {
    let mut world = World::new().await;
    for sent in [
        "/callback/../admin",
        "/callback/%2e%2e/admin",
        "/callback/%252e%252e",
        "/callback%2f..%2fadmin",
        "/callback%20",
        "/callback/caf\u{e9}",
        "/callback*",
        "/callback;a=b",
    ] {
        let sent = format!("https://wiki.example.com{sent}");
        let page = world.asks(&[("redirect_uri", &sent)]).await;
        let told = world.helper.explain(&reference_in(&page).unwrap());
        assert_eq!(told.commands(), [""; 0], "{sent}: {}", told.said);
        assert_eq!(told.who_mends(), "app_keeper");
    }
    let slash = format!("{}/", world.wiki.redirect);
    let page = world.asks(&[("redirect_uri", &slash)]).await;
    let reference = reference_in(&page).unwrap();
    assert_eq!(world.helper.explain(&reference).commands().len(), 1);
    // It has as many as it may.
    let all = "UPDATE oidc_connections SET redirect_addresses = redirect_addresses
        || ARRAY(SELECT 'https://wiki.example.com/' || n FROM generate_series(1, 49) n)
        WHERE client_id = ";
    world
        .run(&format!("{all} '{}'", world.wiki.client_id))
        .await;
    let told = world.helper.explain(&reference);
    assert_eq!(told.commands(), [""; 0], "{}", told.said);
}

/// An app on the person's own machine takes whatever port is free.
#[tokio::test]
async fn the_port_of_an_app_on_ones_own_machine_is_no_mistake() {
    let world = World::new().await;
    let made = world
        .helper
        .good("hallkeep app add shell --public --redirect http://127.0.0.1/callback --json");
    let made: Value = serde_json::from_str(&made).unwrap();
    let shell = App {
        id: made["id"].as_str().unwrap().parse().unwrap(),
        client_id: made["settings"]["client_id"].as_str().unwrap().to_owned(),
        secret: None,
        redirect: "http://127.0.0.1/callback".to_owned(),
    };
    let sent = [("redirect_uri", "http://127.0.0.1:5123/callback/")];
    let page = world.server.browser().get(&shell.asking(&sent)).await;
    let reference = reference_in(&page).unwrap();
    let told = world.helper.explain(&reference);
    let differences = told.json["compared"]["differences"].as_array().unwrap();
    assert_eq!(differences.len(), 1, "{}", told.said);
    assert_eq!(differences[0]["what"], "slash_at_end");
    // Registered without the port, it is the same address.
    told.has(&["--redirect http://127.0.0.1/callback/\n"]);
    world.helper.mends(&told);
    let told = world.helper.explain(&reference);
    assert_eq!(told.json["mended"], true, "{}", told.said);
    assert!(!told.said.contains("Before you change anything"));
}

#[tokio::test]
async fn a_wrong_secret_is_still_the_reason_a_minute_later() {
    let mut world = World::new().await;
    world.does(RequestFault::AppNotProven).await;
    world
        .run("UPDATE auth_codes SET expires_at = now() - interval '1 second' WHERE used_at IS NULL")
        .await;
    let told = world.helper.explain(ROBIN);
    assert_eq!(told.code(), "app_not_proven", "{}", told.said);
}

/// The same for a refresh token. One of another app says nothing here, and a code is not used up by
/// whoever has no secret.
#[tokio::test]
async fn a_wrong_secret_belongs_to_whoever_the_app_came_for() {
    let mut world = World::new().await;
    let tokens = world.tokens().await;
    let theirs = world.crm.open(&world.server, &mut world.browser).await;
    let right = world.wiki.secret.replace("a wrong one".to_owned());
    for (tokens, is_known) in [(&tokens, true), (&theirs, false)] {
        let page = world.refresh(tokens, &[]).await;
        let told = world.helper.explain(&reference_in(&page).unwrap());
        assert_eq!(told.code(), "app_not_proven");
        assert_eq!(told.json["person"].is_null(), !is_known, "{}", told.said);
        // They had been let in before, and it is not said that they were not.
        assert!(!told.said.contains("did not get into"), "{}", told.said);
        if is_known {
            told.has(&[
                "Robin Vega was in Wiki",
                "exchanged the code for its tokens",
            ]);
        }
    }
    let code = world.code().await;
    assert_eq!(world.exchange(&code, &[]).await.status, 401);
    world.wiki.secret = right;
    assert_eq!(world.exchange(&code, &[]).await.status, 200);
}

#[tokio::test]
async fn nobody_is_sent_to_themselves_for_an_app_they_removed() {
    let mut world = World::new().await;
    let page = world.does(RequestFault::RedirectAddress).await;
    let reference = reference_in(&page).unwrap();
    world.run("DELETE FROM access").await;
    let mut browser = world.browser.clone();
    let no_access = reference_in(&world.sees_no(&mut browser).await).unwrap();
    world.helper.good("hallkeep app remove wiki");
    let told = world.helper.explain(&reference);
    assert_ne!(told.who_mends(), "other_organization", "{}", told.said);
    assert_eq!(told.commands(), [""; 0], "{}", told.said);
    let told = world.helper.explain(&no_access);
    assert_eq!(told.commands(), [""; 0], "{}", told.said);
    told.has(&["Wiki was removed", "add it again"]);
    // Once that is done it is not said again.
    world
        .helper
        .good("hallkeep app add wiki --title Wiki --redirect https://wiki.example.com/callback");
    let told = world.helper.explain(&no_access);
    assert_eq!(told.who_mends(), "app_keeper", "{}", told.said);
    told.has(&[
        "another app with the name wiki now",
        "hallkeep app show wiki",
    ]);
    assert!(!told.said.contains("add it again"), "{}", told.said);
}

#[tokio::test]
async fn what_ended_the_sign_in_is_what_is_mended() {
    let mut world = World::new().await;
    let tokens = world.tokens().await;
    world
        .helper
        .good("hallkeep access remove --app wiki --person robin@example.com");
    let page = world.refresh(&tokens, &[]).await;
    let told = world.helper.explain(&reference_in(&page).unwrap());
    assert!(
        !told.said.contains("Nothing is set up wrong"),
        "{}",
        told.said
    );
    assert!(!told.commands().is_empty());
    // It is what stands in the way now, and once that is done the same person gets in.
    world.helper.mends(&told);
    world.tokens().await;
}

const NOT_WRONG: &str = "Nothing is set up wrong";

/// What ended the sign-in is looked for in the log, and what there is to do is for that. An app that ends
/// its own sign-ins would do so again.
#[tokio::test]
async fn an_app_that_ends_its_own_sign_ins_is_not_told_that_nothing_is_wrong() {
    let mut world = World::new().await;
    let first = world.tokens().await;
    let second = world.wiki.next(&world.server, &first).await;
    let third = world.wiki.next(&world.server, &second).await;
    world.refresh(&first, &[]).await;
    let page = world.refresh(&third, &[]).await;
    for asked in [ROBIN, &reference_in(&page).unwrap()] {
        let told = world.helper.explain(asked);
        assert_eq!(
            (told.code(), told.who_mends()),
            ("refresh_over", "app_keeper")
        );
        told.has(&[
            "Wiki used a refresh token a second time",
            "never use the old one",
        ]);
        assert!(!told.said.contains(NOT_WRONG), "{}", told.said);
        assert!(!told.said.contains("signed out"), "{}", told.said);
    }
    // It is still the app's to mend when something else stands in the way as well.
    world.run("DELETE FROM access").await;
    let told = world.helper.explain(&reference_in(&page).unwrap());
    told.has(&["never use the old one", "it would stop at something else"]);
    world.run("DELETE FROM admissions").await;
    world
        .helper
        .good("hallkeep access grant --app wiki --person robin@example.com");

    // A code that came twice, and then the token that the first of them gave.
    let code = world.code_for_tokens().await;
    let tokens = world.exchange(&code, &[]).await.json();
    world.exchange(&code, &[]).await;
    let page = world.refresh(&tokens, &[]).await;
    let told = world.helper.explain(&reference_in(&page).unwrap());
    assert_eq!(
        (told.code(), told.who_mends()),
        ("refresh_over", "app_keeper")
    );
    told.has(&["came twice with the same code", "sends each code twice"]);
    assert!(!told.said.contains(NOT_WRONG), "{}", told.said);
}

/// Every fault that ends what came of a code is found again as what ended it, and no other does.
#[tokio::test]
async fn a_code_that_was_wrong_is_what_ended_the_sign_in() {
    let mut world = World::new().await;
    let slash = format!("{}/", world.wiki.redirect);
    let other = VERIFIER.to_lowercase();
    let without = [("code_challenge", ""), ("code_challenge_method", "")];
    for why in RequestFault::ALL {
        let wrong: &[(&str, &str)] = match why {
            RequestFault::CodeRedirectAddress => &[("redirect_uri", &slash)],
            RequestFault::VerifierWrong => &[("code_verifier", &other)],
            // The app sends one all the same.
            RequestFault::VerifierNotExpected => &[],
            // It ends what came of it as well, and is above.
            RequestFault::CodeUsed => continue,
            _ => {
                assert!(!why.ends_the_sign_in(), "{why:?}");
                continue;
            }
        };
        assert!(why.ends_the_sign_in(), "{why:?}");
        let pkce = why != RequestFault::VerifierNotExpected;
        world
            .helper
            .good(&format!("hallkeep app change wiki --pkce {pkce}"));
        let page = world.asks(if pkce { &[] } else { &without }).await;
        let code = world.wiki.code(&page);
        let page = world.exchange(&code, wrong).await;
        let first = world.helper.explain(&reference_in(&page).unwrap());
        assert_eq!(first.code(), why.code());
        let page = world.exchange(&code, &[]).await;
        let told = world.helper.explain(&reference_in(&page).unwrap());
        assert_eq!((told.code(), told.who_mends()), ("code_over", "app_keeper"));
        told.has(&[&format!("was wrong ({})", why.code())]);
        assert_eq!(told.json["fix"], first.json["fix"], "{}", told.said);
    }
}

/// When a sign-in ended is written a moment after it did.
async fn all_ends_are_written(world: &World) {
    let open = "SELECT count(*) FROM app_sessions s WHERE ended_at IS NULL AND sign_in_is_over(s)";
    crate::ended::until_value(&world.server, open, "0").await;
}

/// What people and admins do. It is told by what the log has, and where that has nothing it is said that
/// it is not known: that someone signed out of Hallkeep is theirs alone.
#[tokio::test]
async fn what_ended_a_sign_in_is_told_as_far_as_the_log_has_it() {
    let mut world = World::new().await;
    let (off, on) = (
        "hallkeep app change wiki --enabled false",
        "hallkeep app change wiki --enabled true",
    );
    let (take, give) = (
        "hallkeep access remove --app wiki --person robin@example.com",
        "hallkeep access grant --app wiki --person robin@example.com",
    );
    for (typed, says) in [
        (vec![off, on], "Wiki was turned off at "),
        (vec![take, give], "Access to Wiki was taken from Robin Vega"),
        // The first of them left nothing to end.
        (vec![off, on, take, give], "Wiki was turned off at "),
        (
            vec![take, give, off, on],
            "Access to Wiki was taken from Robin Vega",
        ),
    ] {
        let tokens = world.tokens().await;
        for line in &typed {
            world.helper.good(line);
            all_ends_are_written(&world).await;
        }
        let page = world.refresh(&tokens, &[]).await;
        // The app works as it is set now.
        world.tokens().await;
        let told = world.helper.explain(&reference_in(&page).unwrap());
        assert_eq!((told.code(), told.who_mends()), ("refresh_over", "person"));
        told.has(&[says, "Open Wiki again and sign in", NOT_WRONG]);
    }

    // They had signed out of Hallkeep before, so it was not the app that ended it.
    let mut elsewhere = world.elsewhere().await;
    let tokens = world.wiki.open(&world.server, &mut elsewhere).await;
    elsewhere.sign_out().await;
    all_ends_are_written(&world).await;
    for line in [off, on, take, give] {
        world.helper.good(line);
    }
    let page = world.refresh(&tokens, &[]).await;
    let told = world.helper.explain(&reference_in(&page).unwrap());
    assert_eq!(told.code(), "refresh_over");
    told.has(&["is not known", "signed out of Hallkeep"]);
    assert!(!told.said.contains("was turned off"), "{}", told.said);

    // Before anybody came for tokens again nothing shows that the app is set right.
    let tokens = world.tokens().await;
    world.helper.good(take);
    world.helper.good(give);
    let page = world.refresh(&tokens, &[]).await;
    world.helper.good("hallkeep app new-secret wiki");
    let told = world.helper.explain(&reference_in(&page).unwrap());
    assert!(!told.said.contains(NOT_WRONG), "{}", told.said);
}

#[tokio::test]
async fn signing_out_is_told_when_it_was_out_of_the_app() {
    let mut world = World::new().await;
    // There, or by the app, which can go on with what it gave back.
    for by_the_app in [false, true] {
        let mut elsewhere = world.elsewhere().await;
        let tokens = world.wiki.open(&world.server, &mut elsewhere).await;
        if by_the_app {
            let token = tokens["refresh_token"].as_str().unwrap();
            let page = world.wiki.revoke(&world.server, token).await;
            assert_eq!(page.status, 200, "{}", page.body);
        } else {
            let path = world.wiki.signing_out(&tokens, &[]);
            assert_eq!(elsewhere.get(&path).await.status, 303);
        }
        let page = world.refresh(&tokens, &[]).await;
        let told = world.helper.explain(&reference_in(&page).unwrap());
        assert_eq!(told.code(), "refresh_over");
        told.has(&[
            "Robin Vega was signed out of Wiki at",
            "If nobody signed out",
        ]);
        assert!(!told.said.contains(NOT_WRONG), "{}", told.said);
    }
    for why in [RequestFault::RefreshOver, RequestFault::CodeOver] {
        let page = world.does(why).await;
        let told = world.helper.explain(&reference_in(&page).unwrap());
        assert_eq!(told.code(), why.code());
        told.has(&["is not known", "which no organization is told"]);
        assert!(!told.said.contains(NOT_WRONG), "{}", told.said);
    }
}

/// The rules can be others by the time somebody asks.
#[tokio::test]
async fn how_to_sign_in_is_said_by_the_rules_of_now() {
    let world = World::new().await;
    let asked = async |by: SignedInBy| {
        let mut browser = world.signed_in_by(by).await;
        reference_in(&world.sees_no(&mut browser).await).unwrap()
    };
    let method = asked(SignedInBy::EmailCode).await;
    let second = asked(SignedInBy::Password).await;
    let told = world.helper.explain(&method);
    told.has(&["use a passkey or a password."]);
    world
        .helper
        .explain(&second)
        .has(&["opens after a second step"]);
    world.helper.good("hallkeep rules change --method passkey");
    for reference in [&method, &second] {
        let told = world.helper.explain(reference);
        told.has(&["use a passkey."]);
        let fix = told.json["fix"]["detail"].as_str().unwrap();
        assert!(!fix.contains("password") && !fix.contains("authenticator"));
    }
    let rules = "hallkeep rules change --method passkey --method password --second-step false";
    world.helper.good(rules);
    let told = world.helper.explain(&second);
    told.has(&["Open Wiki again and sign in with a passkey or a password."]);
    assert!(!told.said.contains("after a second step"), "{}", told.said);
}

/// Someone whose sign-in is over, and who would be sent back with the passkey that they came with.
#[tokio::test]
async fn nobody_is_sent_to_sign_in_in_a_way_that_counts_no_more() {
    let mut world = World::new().await;
    let set = async |world: &World, rules: Value| {
        let sql = format!("UPDATE organizations SET rules = '{rules}'");
        world.run(&sql).await;
    };
    let ran_out = world
        .is_refused(&Reason::ProofMissing(Missing::SignIn))
        .await;
    set(&world, json!({})).await;
    let tokens = world.tokens().await;
    for access in ["remove", "grant"] {
        let line = format!("hallkeep access {access} --app wiki --person robin@example.com");
        world.helper.good(&line);
    }
    let taken = world.refresh(&tokens, &[]).await;
    world.tokens().await;
    let references = [&ran_out, &taken].map(|page| reference_in(page).unwrap());
    let all_have = |world: &World, says: &str, is_right: bool| {
        for reference in &references {
            let told = world.helper.explain(reference);
            told.has(&[says]);
            assert_eq!(told.said.contains(NOT_WRONG), is_right, "{}", told.said);
            let no_more = "How they signed in before is not enough here any more";
            assert_eq!(told.said.contains(no_more), !is_right, "{}", told.said);
        }
    };
    let as_before = "Open Wiki again and sign in. Nothing";
    all_have(&world, as_before, true);
    for (rules, says) in [
        (
            json!({ "methods": ["password"] }),
            "sign in with a password and then a second step. How",
        ),
        (
            json!({ "methods": ["password"], "second_step": false }),
            "sign in with a password. How",
        ),
        (
            json!({ "methods": ["password", "outside_login"] }),
            "sign in with a password or an outside login, and a second step after a password. How",
        ),
    ] {
        set(&world, rules).await;
        all_have(&world, says, false);
    }
    set(&world, json!({ "methods": ["password", "passkey"] })).await;
    all_have(&world, as_before, true);
}

/// An app that had shown its secret is not said to be anyone.
#[tokio::test]
async fn what_only_the_app_can_have_sent_is_told_as_its_own() {
    let mut world = World::new().await;
    const ANYONE: &str = "Anyone can send";
    world.does(RequestFault::RefreshNotAllowed).await;
    let told = world.helper.explain(ROBIN);
    told.has(&["also been turned away", "(refresh_not_allowed)."]);
    assert!(!told.said.contains(ANYONE), "{}", told.said);
    world.is_set_anew();
    world.wiki.secret = Some("a wrong one".to_owned());
    world.does(RequestFault::CodeUnknown).await;
    let told = world.helper.explain(ROBIN);
    told.has(&["(app_not_proven)", ANYONE]);
}

/// A code that nobody was given is wrong with one request and with nothing else: it says of no person that
/// they came, and stands beside nobody who is asked about.
#[tokio::test]
async fn a_made_up_code_says_nothing_of_anybody() {
    let mut world = World::new().await;
    let made_up = world.does(RequestFault::CodeUnknown).await;
    let told = world.helper.explain(ROBIN);
    assert!(!told.said.contains("turned away"), "{}", told.said);
    let told = world.helper.explain(&reference_in(&made_up).unwrap());
    let steps = told.json["steps"].as_array().unwrap();
    assert_eq!(steps[0]["step"], "request");
    assert_eq!(steps[0]["state"], "unknown", "{}", told.said);
    assert!(
        !told.said.contains("sent them to Hallkeep"),
        "{}",
        told.said
    );
}

/// When neither of the organizations that somebody could come through is the app's own, nobody is told
/// who it was, and least of all the app's own.
#[tokio::test]
async fn whoever_could_come_through_two_others_is_told_to_nobody() {
    let mut world = World::new().await;
    second_organization(&world.server, &world.wiki).await;
    world
        .run(
            "INSERT INTO organizations (id, name, title)
            VALUES (gen_random_uuid(), 'eastwind', 'Eastwind');
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT gen_random_uuid(), o.id, p.id, p.name, 'robin@example.com', true
            FROM organizations o, people p WHERE o.name = 'eastwind' AND p.name = 'Robin Vega';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
            WHERE a.name = 'wiki' AND o.name = 'eastwind';
            INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), m.organization_id, a.id, m.id
            FROM memberships m JOIN organizations o ON o.id = m.organization_id, apps a
            WHERE o.name = 'eastwind' AND a.name = 'wiki'",
        )
        .await;
    let own = world.own_organization_named("northwind-dental").await;
    world
        .helper
        .good(&format!("hallkeep app close wiki --to {own}"));
    let page = world.does(RequestFault::RedirectAddress).await;
    let reference = reference_in(&page).unwrap();
    let kept = format!(
        "SELECT string_agg(o.name || ' ' || (l.actor_id IS NOT NULL), ', ')
        FROM audit_log l JOIN organizations o ON o.id = l.organization_id
        WHERE l.reference = '{reference}'"
    );
    let kept = world.server.database.value(kept).await;
    assert_eq!(kept, "northwind-dental false");
}

/// The same for whatever else took it away. The app's own mistake is still told as that.
#[tokio::test]
async fn what_stands_in_the_way_now_is_what_there_is_to_do() {
    let mut world = World::new().await;
    let slash = world.does(RequestFault::RedirectAddress).await;
    let slash = reference_in(&slash).unwrap();
    let tokens = world.tokens().await;
    world
        .helper
        .good("hallkeep app change wiki --enabled false");
    let page = world.refresh(&tokens, &[]).await;
    let over = reference_in(&page).unwrap();
    let told = world.helper.explain(&over);
    assert_eq!(told.commands(), ["hallkeep app change wiki --enabled true"]);
    let told = world.helper.explain(&slash);
    assert_eq!(told.code(), "redirect_address");
    told.has(&[
        "it would stop at something else. Wiki was turned off",
        "hallkeep explain --person",
        "says what to do about that",
    ]);
    world.helper.good("hallkeep app change wiki --enabled true");
    world
        .run("UPDATE memberships SET ended_at = now() WHERE name = 'Robin Vega'")
        .await;
    let told = world.helper.explain(&over);
    told.has(&[
        "membership of Robin Vega",
        "\"hallkeep person invite\" and their address",
    ]);
    assert!(!told.said.contains("Nothing is set up wrong"));
}

#[tokio::test]
async fn the_owner_is_not_told_who_could_only_come_through_another_organization() {
    let mut world = World::new().await;
    let theirs = world.wiki.open(&world.server, &mut world.colleague).await;
    let session = RandomToken::new(TokenKind::Session).unwrap();
    let sql = include_str!("../../../../tests/front-check/another-organization.sql");
    let sql = sql.replace("{session}", session.expose());
    world
        .run(&format!(
            "{sql}; INSERT INTO memberships
                (id, organization_id, person_id, name, address, address_said)
            SELECT gen_random_uuid(), o.id, m.person_id, m.name, m.address, true
            FROM organizations o, memberships m
            WHERE o.name = 'southwind' AND m.name = 'Robin Vega';
            DELETE FROM app_organizations WHERE app_id = (SELECT id FROM apps WHERE name = 'wiki');
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
            WHERE a.name = 'wiki' AND o.name = 'southwind'"
        ))
        .await;
    let hint = theirs["id_token"].as_str().unwrap();
    let path = world.wiki.asking(&[("id_token_hint", hint)]);
    let page = through_sign_in(&mut world.browser, &mut world.passkey, &path).await;
    let reference = reference_in(&page).unwrap();
    let told = world.helper.explain(&reference);
    assert_eq!(told.json["person"], Value::Null, "{}", told.said);

    // The one that they could come through is told, and not what the app sent.
    let there = [
        "key",
        "create",
        "--owner",
        "--organization",
        "southwind",
        "--json",
    ];
    let (good, made) = support::run(&world.server.database, &there);
    assert!(good, "{made}");
    let there = Helper::with(&world.server, &serde_json::from_str(&made).unwrap());
    let slash = world.does(RequestFault::RedirectAddress).await;
    for reference in [reference, reference_in(&slash).unwrap()] {
        let told = there.explain(&reference);
        assert_eq!(told.json["person"]["name"], "Robin Vega", "{}", told.said);
        assert!(!told.said.contains("/callback"), "{}", told.said);
        // Where it leads for what stands in the way there.
        if let Some((_, link)) = told.said.split_once("\"hallkeep explain --person") {
            let (link, _) = link.split_once('"').unwrap();
            let there = there.explain(&format!("--person{link}"));
            assert_eq!(there.commands().len(), 1, "{}", there.said);
        } else {
            assert_eq!(told.commands().len(), 1, "{}", told.said);
        }
        let here = world.helper.explain(&reference);
        assert_eq!(here.json["person"], Value::Null, "{}", here.said);
    }
}

/// Somebody chose through which organization they come, and then the app was set in another way.
#[tokio::test]
async fn whoever_chose_an_organization_is_told_to_that_one() {
    let mut world = World::new().await;
    let south = second_organization(&world.server, &world.wiki).await;
    let own = world.own_organization().await;
    let set = async |world: &World, how: &str| {
        let id = &world.wiki.client_id;
        let sql = format!("UPDATE oidc_connections SET {how} WHERE client_id = '{id}'");
        world.run(&sql).await;
    };
    let without = [("code_challenge", ""), ("code_challenge_method", "")];
    for (chosen, other) in [(&south, &own), (&own, &south)] {
        for (before, after) in [
            ("pkce_required = false", "pkce_required = true"),
            (
                "pkce_required = false",
                "redirect_addresses = ARRAY['https://wiki.example.com/new']",
            ),
        ] {
            set(&world, before).await;
            let to = world
                .browser
                .get(&world.wiki.asking(&without))
                .await
                .onward();
            set(&world, after).await;
            let page = world.browser.get(&format!("{to}&through={chosen}")).await;
            let reference = reference_in(&page).unwrap();
            let named = |organization: &str| {
                format!(
                    "SELECT count(*) FROM audit_log WHERE reference = '{reference}'
                    AND actor_id IS NOT NULL AND organization_id = '{organization}'"
                )
            };
            let database = &world.server.database;
            assert_eq!(database.value(named(chosen)).await, "1", "{after}");
            assert_eq!(database.value(named(other)).await, "0", "{after}");
            let right = format!("redirect_addresses = ARRAY['{}']", world.wiki.redirect);
            set(&world, &right).await;
        }
    }
    // Before they chose, the app's own is told.
    let wrong = [("redirect_uri", "https://wiki.example.com/other")];
    let page = world.browser.get(&world.wiki.asking(&wrong)).await;
    let reference = reference_in(&page).unwrap();
    let named = format!(
        "SELECT string_agg(organization_id::text, ', ') FROM audit_log
        WHERE reference = '{reference}' AND actor_id IS NOT NULL"
    );
    assert_eq!(world.server.database.value(named).await, own);
}

/// An app that has its two values the wrong way round sends its secret as the client_id.
#[tokio::test]
async fn a_secret_in_the_place_of_the_client_id_is_not_kept() {
    let world = World::new().await;
    let mut browser = world.browser.clone();
    let swapped = [("client_id", "a wrong one")];
    browser.get(&world.wiki.asking(&swapped)).await;
    browser.get("/oauth/sign-out?client_id=a+wrong+one").await;
    let form = [
        ("grant_type", "authorization_code"),
        ("client_id", "a wrong one"),
        ("client_secret", world.wiki.client_id.as_str()),
    ];
    assert_eq!(browser.send_form("/oauth/token", &form).await.status, 401);
    let kept = "SELECT count(*) FROM audit_log WHERE details ->> 'why' = 'app_unknown'";
    assert_eq!(world.server.database.value(kept).await, "3");
    // Nor in any other place that it does not belong in.
    for name in [
        "response_type",
        "response_mode",
        "scope",
        "prompt",
        "code_challenge_method",
    ] {
        browser
            .get(&world.wiki.asking(&[(name, "a wrong one")]))
            .await;
    }
    let grant = [
        ("grant_type", "a wrong one"),
        ("client_id", world.wiki.client_id.as_str()),
        ("client_secret", world.wiki.secret.as_deref().unwrap()),
    ];
    assert_eq!(browser.send_form("/oauth/token", &grant).await.status, 400);
    let kept =
        "SELECT count(*) FROM audit_log WHERE details ->> 'sent' LIKE '%(unknown, 5 characters)%'";
    assert_eq!(world.server.database.value(kept).await, "5");
    nothing_secret_is_kept(&world).await;
}

/// Nobody is kept from an answer because it could not be written down.
#[tokio::test]
async fn what_cannot_be_written_down_is_answered_all_the_same() {
    let mut world = World::new().await;
    let code = world.code().await;
    world
        .run("ALTER TABLE audit_log ADD CONSTRAINT full_up CHECK (kind NOT LIKE '%refused') NOT VALID")
        .await;
    let page = world.does(RequestFault::RedirectAddress).await;
    assert_eq!(page.status, 400);
    assert!(reference_in(&page).is_some());
    let page = world
        .exchange(&code, &[("redirect_uri", "https://wiki.example.com/other")])
        .await;
    assert_eq!(
        (page.status, &page.json()["error"]),
        (400, &json!("invalid_grant"))
    );
    world
        .helper
        .good("hallkeep app change wiki --enabled false");
    let mut browser = world.browser.clone();
    assert!(reference_in(&world.sees_no(&mut browser).await).is_some());
    world.helper.good("hallkeep app change wiki --enabled true");
    world.tokens().await;
}

/// How much there is in each table.
async fn everything(server: &Server) -> String {
    let count = "SELECT string_agg(table_name || ' ' || (xpath('/row/n/text()', query_to_xml(
            format('SELECT count(*) AS n FROM hallkeep.%I', table_name), false, true, '')))[1]::text,
            ', ' ORDER BY table_name)
        FROM information_schema.tables
        WHERE table_schema = 'hallkeep' AND table_type = 'BASE TABLE'";
    server.database.value(count).await
}

impl World {
    /// The link that the command prints, as a path.
    fn try_link(&self, more: &str) -> String {
        let said = self.helper.good(&format!("hallkeep try wiki {more}"));
        let link = said.lines().map(str::trim);
        let link = link.filter_map(|line| line.strip_prefix(ISSUER)).next();
        link.unwrap().to_owned()
    }

    async fn tries(&self, browser: &mut Browser, link: &str) -> Page {
        let page = browser.get(link).await;
        println!("{}\n", page.body);
        assert!(!page.body.contains('\u{2014}'));
        page
    }
}

/// "Try it": all of a sign-in but what comes of it.
#[tokio::test]
async fn a_test_sign_in_shows_what_the_app_would_be_told_and_makes_nothing() {
    let mut world = World::new().await;
    world.run("DELETE FROM access").await;
    let link = world.try_link("");
    let mut browser = world.browser.clone();
    let before = everything(&world.server).await;
    let page = world.tries(&mut browser, &link).await;
    assert_eq!(page.status, 200);
    for part in [
        "Wiki does not open for you yet",
        "you were not given access to it",
        "<dt>name</dt><dd><code>Robin Vega</code>",
        "<code>https://wiki.example.com/callback</code>",
        "Whoever was given access gets in",
        "is made when you first sign in",
        "an address that nothing has shown to be yours yet",
    ] {
        assert!(page.body.contains(part), "{part}: {}", page.body);
    }
    assert!(!page.body.contains("href=\"https://wiki"));
    assert_eq!(everything(&world.server).await, before);
    // Its styles are those of this version, which a browser keeps.
    let mut parts = page.body.split('"');
    let styles = parts.find(|part| part.starts_with("/assets/")).unwrap();
    let styles = world.server.browser().get(styles).await;
    assert!(styles.header("cache-control").contains("immutable"));

    // Nor is an address missed that the app does not ask for.
    let sent = world.wiki.asking(&[("scope", "openid profile")]);
    let own = world.try_link(&format!("--sent '{ISSUER}{sent}'"));
    let page = world.tries(&mut browser, &own).await;
    assert!(page.body.contains("<dt>name</dt>"), "{}", page.body);
    assert!(!page.body.contains("asks for your email address"));

    // What it shows is what the app gets once they come.
    let told = world.helper.explain(ROBIN);
    world.helper.mends(&told);
    let tokens = world.tokens().await;
    let id_token = claims(&world.server, &world.wiki, &tokens["id_token"], "JWT").await;
    let before = everything(&world.server).await;
    let page = world.tries(&mut browser, &link).await;
    assert!(page.body.contains("Wiki opens for you"));
    assert!(!page.body.contains("is made when you first sign in"));
    for name in ["sub", "auth_time", "acr", "amr", "organization"] {
        let value = match &id_token[name] {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let value = value.replace('"', "&#34;");
        let shown = format!("<dt>{name}</dt><dd><code>{value}</code>");
        assert!(page.body.contains(&shown), "{shown}: {}", page.body);
    }
    for (change, title, others) in [
        (
            "--enabled false",
            "Wiki does not open for you yet",
            "They read that Wiki is turned off",
        ),
        (
            "--enabled true",
            "Wiki opens for you",
            "Whoever was given access gets in",
        ),
    ] {
        world
            .helper
            .good(&format!("hallkeep app change wiki {change}"));
        let page = world.tries(&mut browser, &link).await;
        assert!(page.body.contains(title) && page.body.contains(others));
    }
    let own = world.own_organization().await;
    world
        .helper
        .good(&format!("hallkeep app close wiki --to {own}"));
    let page = world.tries(&mut browser, &link).await;
    assert!(page.body.contains("Wiki is not open to your organization"));
    assert!(page.body.contains("<dt>name</dt>"));
    let head = browser.head(&link).await;
    assert_eq!(head.status, 405);
    let changed = everything(&world.server).await;
    let of = |all: &str, table: &str| {
        let mut all = all.split(", ");
        all.find(|one| one.starts_with(&format!("{table} ")))
            .unwrap()
            .to_owned()
    };
    for table in [
        "auth_codes",
        "app_sessions",
        "refresh_tokens",
        "subjects",
        "pending_requests",
    ] {
        assert_eq!(of(&changed, table), of(&before, table));
    }
}

/// It finds the same fault in the same request as when the app sends it.
#[tokio::test]
async fn a_test_sign_in_finds_what_the_app_asks_for_wrongly() {
    let mut world = World::new().await;
    let slash = format!("{}/", world.wiki.redirect);
    let mut browser = world.browser.clone();
    for (why, changes) in [
        (
            RequestFault::RedirectAddress,
            vec![("redirect_uri", slash.as_str())],
        ),
        (RequestFault::RedirectAddress, vec![("redirect_uri", "")]),
        // Only what was there is tried, and nothing made up for the rest.
        (
            RequestFault::RedirectAddress,
            vec![
                ("redirect_uri", ""),
                ("response_type", ""),
                ("scope", ""),
                ("state", ""),
                ("nonce", ""),
                ("code_challenge", ""),
                ("code_challenge_method", ""),
            ],
        ),
        (RequestFault::Unreadable, vec![("response_type", "")]),
        (RequestFault::Unreadable, vec![("claims", "<b>")]),
        (RequestFault::NotSupported, vec![("response_type", "token")]),
        (RequestFault::Scope, vec![("scope", "profile email")]),
        (
            RequestFault::PkceMissing,
            vec![("code_challenge", ""), ("code_challenge_method", "")],
        ),
        (
            RequestFault::PkceMethod,
            vec![("code_challenge_method", "plain")],
        ),
        (
            RequestFault::WayOfSignIn,
            vec![(
                "claims",
                r#"{"id_token":{"acr":{"essential":true,"value":"mfa"}}}"#,
            )],
        ),
    ] {
        let sent = world.wiki.asking(&changes);
        let real = world.asks(&changes).await;
        let told = world.helper.explain(&reference_in(&real).unwrap());
        assert_eq!(told.code(), why.code());
        let before = everything(&world.server).await;
        let link = world.try_link(&format!("--sent '{ISSUER}{sent}'"));
        let page = world.tries(&mut browser, &link).await;
        assert_eq!(page.status, 200);
        for part in [
            "Wiki is not set up right yet",
            why.code(),
            "Nobody gets in before it is mended",
        ] {
            assert!(page.body.contains(part), "{part}: {}", page.body);
        }
        assert!(!page.body.contains("would be told of you"));
        assert_eq!(everything(&world.server).await, before);
    }
    // What it sent is beside what is right.
    let registered = &world.wiki.redirect;
    for (changes, beside) in [
        (
            ("redirect_uri", slash.as_str()),
            format!(
                "Sent</dt><dd><code>{slash}</code></dd><dt>Registered</dt><dd><code>{registered}</code>"
            ),
        ),
        (
            ("code_challenge_method", "plain"),
            "Sent</dt><dd><code>plain</code></dd><dt>Right</dt><dd><code>S256</code>".to_owned(),
        ),
    ] {
        let sent = world.wiki.asking(&[changes]);
        let link = world.try_link(&format!("--sent '{ISSUER}{sent}'"));
        let page = world.tries(&mut browser, &link).await;
        assert!(page.body.contains(&beside), "{beside}: {}", page.body);
    }
    // Sent twice, which is wrong with each of them, also for someone who has to sign in first.
    for twice in [
        "nonce=a",
        "state=a",
        "response_mode=query&response_mode=query",
    ] {
        let sent = format!("{}&{twice}", world.wiki.asking(&[]));
        let real = world.browser.get(&sent).await;
        let told = world.helper.explain(&reference_in(&real).unwrap());
        assert_eq!(told.code(), "unreadable", "{twice}");
        let link = world.try_link(&format!("--sent '{ISSUER}{sent}'"));
        let mut new = world.server.browser();
        let sign_in = new.get(&link).await.onward();
        let done = new.sign_in(&sign_in, &mut world.passkey).await.onward();
        for page in [world.tries(&mut browser, &link).await, new.get(&done).await] {
            assert!(
                page.body.contains("was sent twice"),
                "{twice}: {}",
                page.body
            );
        }
    }
    let sent = world
        .wiki
        .asking(&[])
        .replace("redirect_uri", "redirect_url");
    let said = world
        .helper
        .good(&format!("hallkeep try wiki --sent '{ISSUER}{sent}'"));
    assert!(said.contains("Wiki sent redirect_url. "), "{said}");
    // What the link does not have is said beside it.
    let sent = world.wiki.asking(&[("id_token_hint", "eyJ")]) + "&client_id=other";
    let said = world
        .helper
        .good(&format!("hallkeep try wiki --sent '{ISSUER}{sent}'"));
    for part in [
        "sent its client_id twice",
        "whether that is you is not looked at",
    ] {
        assert!(said.contains(part), "{said}");
    }
    let sent = world.wiki.asking(&[]);
    let link = world.try_link(&format!("--sent '{ISSUER}{sent}'"));
    let page = world.tries(&mut browser, &link).await;
    assert!(
        page.body.contains("Wiki opens for you") && page.body.contains("Nothing is wrong with it")
    );
}

/// Everyone else gets one answer, and learns nothing of whether there is such an app.
#[tokio::test]
async fn an_app_is_tried_by_those_who_look_after_it() {
    let mut world = World::new().await;
    let link = world.try_link("");
    let nowhere = format!("/oauth/try?client_id={}", uuid::Uuid::now_v7());
    // A member, and an owner of another organization that the app is open to.
    let session = RandomToken::new(TokenKind::Session).unwrap();
    let sql = include_str!("../../../../tests/front-check/another-organization.sql");
    let sql = sql.replace("{session}", session.expose());
    world
        .run(&format!(
            "{sql}; INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
            WHERE a.name = 'wiki' AND o.name = 'southwind';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT m.organization_id, m.id, r.id FROM memberships m
            JOIN roles r ON r.organization_id = m.organization_id AND r.key = 'owner'
            WHERE m.name = 'Sam Ito' AND r.app_id IS NULL"
        ))
        .await;
    let mut sam = world.server.browser();
    let cookie = session.expose().to_owned();
    sam.cookies.insert(SESSION.to_owned(), cookie);
    let own = &world.browser;
    let mut answers = Vec::new();
    let before = everything(&world.server).await;
    for (browser, link) in [
        (&mut world.colleague.clone(), &link),
        (&mut sam, &link),
        (&mut own.clone(), &nowhere),
        (&mut own.clone(), &"/oauth/try".to_owned()),
    ] {
        let page = world.tries(browser, link).await;
        assert_eq!(page.status, 404);
        answers.push(page.body);
    }
    answers.dedup();
    assert_eq!(answers.len(), 1);
    assert_eq!(everything(&world.server).await, before);

    // Someone who is not signed in signs in first, and is told nothing before that.
    for (link, status) in [(&link, 200), (&nowhere, 404)] {
        let mut new = world.server.browser();
        let sign_in = new.get(link).await.onward();
        assert!(sign_in.starts_with("/sign-in?request="), "{sign_in}");
        assert!(!new.get(&sign_in).await.body.contains("Wiki"));
        let done = new.sign_in(&sign_in, &mut world.passkey).await.onward();
        assert!(done.starts_with("/oauth/tried?request="), "{done}");
        let page = new.get(&done).await;
        assert_eq!(page.status, status, "{}", page.body);
        assert_eq!(page.body.contains("Wiki opens for you"), status == 200);
    }
}

/// An app that has its tokens and never asks userinfo can be one that reads the ID token alone. That cannot
/// be known here, so it is what to try and no fault.
#[tokio::test]
async fn an_app_that_never_asks_userinfo_is_told_what_to_try() {
    const NOTE: &str = "userinfo_not_asked";
    let mut world = World::new().await;
    let asked = "--person robin@example.com --app wiki";
    let note = |told: &Told| {
        assert_eq!(told.code(), "opened");
        let notes = told.json["notes"].as_array().unwrap();
        notes.iter().find(|note| note["code"] == NOTE).cloned()
    };
    // The app has not come for its tokens yet.
    let code = world.code().await;
    assert_eq!(note(&world.helper.explain(asked)), None);
    let tokens = world.exchange(&code, &[]).await.json();
    let told = world.helper.explain(asked);
    let said = note(&told).unwrap();
    assert!(
        said["fix"].as_str().unwrap().starts_with("Only if"),
        "{said}"
    );
    told.has(&["--profile-in-id-token", "hallkeep app change wiki"]);

    // Once it asked there is nothing to try, also when that was only once.
    let answer = userinfo(&world.server, &tokens["access_token"]).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(note(&world.helper.explain(asked)), None);

    // One that asks for neither a name nor an address misses none.
    for (scope, is_told) in [("openid groups", false), ("openid email", true)] {
        let page = world.asks(&[("scope", scope)]).await;
        let code = world.wiki.code(&page);
        world.exchange(&code, &[]).await;
        let told = world.helper.explain(asked);
        assert_eq!(note(&told).is_some(), is_told, "{scope}");
    }
    // Nobody looked, as with a sign-in from before this was written down.
    let before = "SET session_replication_role = replica;
        UPDATE app_sessions SET asked_userinfo = NULL";
    world.server.database.run(before).await;
    assert_eq!(note(&world.helper.explain(asked)), None);
    let code = world.code().await;
    world.exchange(&code, &[]).await;
    assert!(note(&world.helper.explain(asked)).is_some());
    // What it says to type does it.
    let set = "hallkeep app change wiki --profile-in-id-token true";
    world.helper.good(set);
    assert_eq!(note(&world.helper.explain(asked)), None);
}
