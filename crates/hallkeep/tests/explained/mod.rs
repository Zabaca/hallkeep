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
            helper: Helper::owner(&server),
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
                    let mut browser = self.signed_in_by(SignedInBy::OutsideLogin(south)).await;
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
                said.contains("give the reference to whoever runs Hallkeep"),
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
                    &["membership of Robin Vega", "invite them again"],
                );
                assert_eq!(world.helper.explain(ROBIN).code(), reason.code());
                // Joining again is ticket 13's, and the database lets nothing else do it.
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
        "you have not shown yet that one is yours",
    ] {
        assert!(page.body.contains(part), "{part}: {}", page.body);
    }
    assert!(!page.body.contains("href=\"https://wiki"));
    assert_eq!(everything(&world.server).await, before);

    // What it shows is what the app gets once they come.
    let told = world.helper.explain(ROBIN);
    world.helper.mends(&told);
    let tokens = world.tokens().await;
    let id_token = claims(&world.server, &world.wiki, &tokens["id_token"], "JWT").await;
    let before = everything(&world.server).await;
    let page = world.tries(&mut browser, &link).await;
    assert!(page.body.contains("Wiki opens for you"));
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
