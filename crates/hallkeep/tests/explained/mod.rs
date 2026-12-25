//! What is told of a sign-in that went wrong, and what mends it (ticket 18). Each thing that can be
//! wrong is brought about as an app or a person does it. It is explained by the command, what that says
//! to type is typed, and the same sign-in has to work. Run with `--nocapture` it prints all of it.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use hallkeep_core::{Reason, RequestFault, SecondStep};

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
        RequestFault::RefreshExpired => ("person", false, &["not used for so long"]),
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
