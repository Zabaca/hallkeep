//! Every address that Hallkeep answers, asked by someone who has shown nothing (refusal R25).
//!
//! One machine can ask thousands of times each second. If each of these took a connection to the
//! database for itself, everyone else would wait to sign in. So what a stranger asks is counted, and
//! refused when it is too much, or it is one question together with all others of that moment.
//!
//! The addresses are read from the source, so a new one is missing here until someone says what a
//! stranger can send to it. What the store asks for them is walked through in its own `strangers`.
//!
//! What this cannot see: an address that a macro or a loop adds, but for the table of the API.

use std::path::Path;
use std::pin::Pin;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_api::table;
use hallkeep_core::{
    Acting, AppId, Attempt, CameFrom, CodeTaken, ConnectedFrom, Connections, Event, Mail, MayTry,
    OrganizationId, OwnMailServer, PersonId, Postbox, RequestFault, SamlLogins, Sessions,
    SignedInBy, Tokens, Tries, Try, Undelivered,
};
use hallkeep_keys::{Cookies, KeyRing, RandomToken, TokenKind};
use hallkeep_store::Store;
use hallkeep_store::testing::{Fixture, TestDatabase, begun, hold_line, turn_in, until_waiting};
use hyper::service::Service;
use hyper_util::service::TowerToHyperService;
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::task::JoinSet;
use url::form_urlencoded;
use uuid::Uuid;

use crate::keys::Opened;
use crate::server::{LIMITS, router};

const AT_ONCE: u32 = 100;
const ISSUER: &str = "https://login.example.com";

/// Someone with no session, who has opened the sign-in page as anyone can.
struct Stranger {
    from: CameFrom,
    /// The cookie and the form's token of that page.
    browser: String,
    form: String,
    /// The client id of an app without a secret, and of one that has one.
    public: String,
    app: String,
    /// The host of an app behind a front check. They come to it through its proxy, which has this key.
    host: String,
    /// Where an organization signs people in with SAML, and an app of it.
    saml: String,
    saml_app: AppId,
    proxy_key: String,
}

/// What is right, and was made by us.
struct Right {
    app_secret: String,
    key: String,
}

type Asked = Request<Body>;
type Ask = fn(&Stranger) -> Asked;

fn token(kind: TokenKind) -> String {
    RandomToken::new(kind).unwrap().expose().to_owned()
}

/// What a browser sends back of what `Set-Cookie` said.
fn kept(set: &str) -> String {
    set.split(';').next().unwrap().to_owned()
}

fn cookie(kind: TokenKind) -> String {
    let made_up = RandomToken::new(kind).unwrap();
    kept(&Cookies::of(ISSUER).set(kind, &made_up))
}

impl Stranger {
    fn asks(&self, method: &str, path: &str, headers: &[(&str, &str)], body: String) -> Asked {
        let mut asked = Request::builder()
            .method(method)
            .uri(path)
            .extension(self.from)
            .extension(ConnectedFrom(self.from.0));
        for (name, value) in headers {
            asked = asked.header(*name, *value);
        }
        asked.body(body.into()).unwrap()
    }

    /// Opens a page, with the cookies that a browser would have, of which that of the session is made
    /// up.
    fn opens(&self, path: &str) -> Asked {
        let session = cookie(TokenKind::Session);
        let cookies = format!("{}; {session}", self.browser);
        self.asks("GET", path, &[("cookie", &cookies)], String::new())
    }

    /// Sends what a page of ours would.
    fn sends(&self, path: &str, kind: &str, body: String) -> Asked {
        let session = cookie(TokenKind::Session);
        let cookies = format!("{}; {session}", self.browser);
        let headers = [
            ("cookie", cookies.as_str()),
            ("origin", ISSUER),
            ("sec-fetch-site", "same-origin"),
            ("content-type", kind),
        ];
        self.asks("POST", path, &headers, body)
    }

    fn step(&self, path: &str, data: &Value) -> Asked {
        let sent = json!({ "form": self.form, "data": data });
        self.sends(path, "application/json", sent.to_string())
    }

    /// Sends a form that works without a script.
    fn fills_in(&self, path: &str, fields: &str) -> Asked {
        let body = format!("form={}&{fields}", self.form);
        self.sends(path, "application/x-www-form-urlencoded", body)
    }

    /// One that nobody has, and another each time.
    fn an_address(&self) -> String {
        format!("address={}%40example.com", Uuid::now_v7())
    }

    /// Presses a button of an invitation that was made up.
    fn presses(&self, button: &str) -> Asked {
        let path = format!("/invitation/{}/{button}", token(TokenKind::Invitation));
        self.fills_in(&path, &format!("session={}", Uuid::now_v7()))
    }

    /// Answers with a passkey that is none.
    fn answers(&self, path: &str, response: &Value) -> Asked {
        let credential =
            json!({ "id": "AAAA", "rawId": "AAAA", "type": "public-key", "response": response });
        self.step(
            path,
            &json!({ "step": Uuid::now_v7(), "credential": credential }),
        )
    }

    /// From a page at an address that no app has.
    fn on_a_page(&self, method: &str, path: &str, more: &[(&str, &str)], body: String) -> Asked {
        let origin = format!("https://{}.example.com", Uuid::now_v7());
        let headers = [&[("origin", origin.as_str())], more].concat();
        self.asks(method, path, &headers, body)
    }

    fn as_public(&self) -> String {
        format!("client_id={}", self.public)
    }

    fn with_a_wrong_secret(&self) -> String {
        let secret = token(TokenKind::AppSecret);
        format!("client_id={}&client_secret={secret}", self.app)
    }

    fn exchanges(&self, app: &str) -> Asked {
        let code = token(TokenKind::Code);
        let verifier = "a".repeat(43);
        let body = format!(
            "grant_type=authorization_code&code={code}&{app}&code_verifier={verifier}&redirect_uri=https%3A%2F%2Fwiki.example.com%2Fcallback"
        );
        self.sends_as_an_app("/oauth/token", body)
    }

    fn sends_as_an_app(&self, path: &str, body: String) -> Asked {
        let form = [("content-type", "application/x-www-form-urlencoded")];
        self.on_a_page("POST", path, &form, body)
    }

    /// With a refresh token that was made up.
    fn holds(&self, path: &str, app: &str, name: &str) -> Asked {
        let refresh = token(TokenKind::Refresh);
        let body = format!("grant_type=refresh_token&{name}={refresh}&{app}");
        self.sends_as_an_app(path, body)
    }

    /// Sent on by an app with SAML. What it says is packed as one piece that is not made any shorter.
    fn sent_by_saml(&self, id: &str, answer_at: &str, more: &str) -> Asked {
        let request = saml_request(id, answer_at, more);
        let length = u16::try_from(request.len()).unwrap();
        let (first, second) = (length.to_le_bytes(), (!length).to_le_bytes());
        let packed = [&[1], &first[..], &second, request.as_bytes()].concat();
        let sent = STANDARD.encode(packed);
        let sent: String = form_urlencoded::byte_serialize(sent.as_bytes()).collect();
        self.opens(&format!("{}/sign-in?SAMLRequest={sent}", self.saml))
    }

    /// What a proxy sends of its own, for a visitor with a cookie that they made up.
    fn through_a_proxy(&self, path: &str, host: &str, key: &str) -> Asked {
        let cookies = cookie(TokenKind::Front);
        let url = format!("https://{host}/");
        let headers = [
            ("host", host),
            ("cookie", cookies.as_str()),
            ("hallkeep-proxy-key", key),
            ("x-original-url", url.as_str()),
            ("x-original-method", "GET"),
            ("x-forwarded-method", "GET"),
            ("x-forwarded-proto", "https"),
            ("x-forwarded-host", host),
            ("x-forwarded-uri", "/"),
        ];
        self.asks("GET", path, &headers, String::new())
    }
}

/// The app with SAML that a fixture has.
const WIKI: &str = "https://wiki.example.com";
const WIKI_AT: &str = "https://wiki.example.com/saml";

/// What an app with this id sends, to be answered there.
fn saml_request(id: &str, answer_at: &str, more: &str) -> String {
    let (one, now) = (Uuid::now_v7(), OffsetDateTime::now_utc());
    let now = now.format(&time::format_description::well_known::Rfc3339);
    format!(
        r#"<p:AuthnRequest xmlns:p="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:a="urn:oasis:names:tc:SAML:2.0:assertion" ID="_{one}" Version="2.0" IssueInstant="{}" AssertionConsumerServiceURL="{answer_at}" {more}><a:Issuer>{id}</a:Issuer></p:AuthnRequest>"#,
        now.unwrap()
    )
}

const ATTESTED: fn() -> Value = || json!({ "attestationObject": "AAAA", "clientDataJSON": "AAAA" });

/// Asked by the app's own proxy, by someone who made up its key, and at a host that has no app.
macro_rules! question {
    ($path:expr) => {
        &[
            |they| they.through_a_proxy($path, &they.host, &they.proxy_key),
            |they| they.through_a_proxy($path, &they.host, &token(TokenKind::ProxyKey)),
            |they| {
                let host = format!("{}.example.com", Uuid::now_v7());
                they.through_a_proxy($path, &host, &they.proxy_key)
            },
        ]
    };
}

/// What stands in `route(..)`, after the name of the crate, and what a stranger can send there. Where
/// that is nothing, it says why.
const ROUTES: &[(&str, Result<&[Ask], &str>)] = &[
    (
        "hallkeep \"/healthz\"",
        Ok(&[|they| they.opens("/healthz")]),
    ),
    ("hallkeep \"/readyz\"", Ok(&[|they| they.opens("/readyz")])),
    // signin
    ("signin \"/\"", Ok(&[|they| they.opens("/")])),
    ("signin \"/apps\"", Ok(&[|they| they.opens("/apps")])),
    (
        "signin \"/approvals\"",
        Ok(&[|they| they.opens("/approvals")]),
    ),
    (
        "signin \"/approvals/{organization}/{approval}\"",
        Ok(&[
            |they| they.opens(&format!("/approvals/northwind/{}", Uuid::now_v7())),
            |they| {
                let path = format!("/approvals/northwind/{}", Uuid::now_v7());
                let body = format!("form={}&seen=x&answer=yes", they.form);
                they.sends(&path, "application/x-www-form-urlencoded", body)
            },
        ]),
    ),
    (
        "signin \"/approvals/{organization}/{approval}/sign-in\"",
        Ok(&[|they| they.opens(&format!("/approvals/northwind/{}/sign-in", Uuid::now_v7()))]),
    ),
    (
        "signin \"/moves/{organization}/{move}\"",
        Ok(&[
            |they| they.opens(&format!("/moves/northwind/{}", Uuid::now_v7())),
            |they| {
                let path = format!("/moves/northwind/{}", Uuid::now_v7());
                let body = format!("form={}&seen=x", they.form);
                they.sends(&path, "application/x-www-form-urlencoded", body)
            },
        ]),
    ),
    (
        "signin \"/moves/{organization}/{move}/sign-in\"",
        Ok(&[|they| they.opens(&format!("/moves/northwind/{}/sign-in", Uuid::now_v7()))]),
    ),
    (
        "signin \"/moves/{organization}/{move}/{names}\"",
        Ok(&[|they| they.opens(&format!("/moves/northwind/{}/people", Uuid::now_v7()))]),
    ),
    (
        "signin \"/no-access\"",
        Ok(&[|they| they.opens(&format!("/no-access?request={}", Uuid::now_v7()))]),
    ),
    (
        "signin \"/no-access/ask\"",
        Ok(&[|they| they.fills_in("/no-access/ask", &format!("request={}", Uuid::now_v7()))]),
    ),
    (
        "signin \"/apps/ask\"",
        Ok(&[|they| they.fills_in("/apps/ask", &format!("asked={}", Uuid::now_v7()))]),
    ),
    (
        "signin \"/sign-in\"",
        Ok(&[
            |they| they.opens("/sign-in"),
            |they| they.opens(&format!("/sign-in?request={}", Uuid::now_v7())),
            |they| they.fills_in("/sign-in", &format!("request={}", Uuid::now_v7())),
        ]),
    ),
    (
        "signin \"/sign-in/start\"",
        Ok(&[|they| they.step("/sign-in/start", &json!({ "request": Uuid::now_v7() }))]),
    ),
    (
        "signin \"/sign-in/finish\"",
        Ok(&[|they| {
            let used = json!({
                "authenticatorData": "AAAA", "clientDataJSON": "AAAA", "signature": "AAAA",
            });
            they.answers("/sign-in/finish", &used)
        }]),
    ),
    (
        "signin \"/sign-out\"",
        Ok(&[|they| {
            let body = format!("form={}&request={}", they.form, Uuid::now_v7());
            they.sends("/sign-out", "application/x-www-form-urlencoded", body)
        }]),
    ),
    (
        "signin \"/passkeys/new\"",
        Ok(&[
            |they| they.opens("/passkeys/new"),
            |they| they.fills_in("/passkeys/new", "name=Phone"),
        ]),
    ),
    (
        "signin \"/passkeys/new/start\"",
        Ok(&[|they| they.step("/passkeys/new/start", &json!({ "name": "laptop" }))]),
    ),
    (
        "signin \"/passkeys/new/finish\"",
        Ok(&[|they| they.answers("/passkeys/new/finish", &ATTESTED())]),
    ),
    (
        "signin \"/recover\"",
        Ok(&[
            |they| they.opens("/recover"),
            |they| they.fills_in("/recover", &they.an_address()),
        ]),
    ),
    (
        "signin \"/recover/asked\"",
        Ok(&[|they| they.opens("/recover/asked")]),
    ),
    (
        "signin \"/invitation\"",
        Ok(&[|they| they.opens(&format!("/invitation?request={}", Uuid::now_v7()))]),
    ),
    (
        "signin \"/invitation/{link}\"",
        Ok(&[
            |they| they.opens(&format!("/invitation/{}", token(TokenKind::Invitation))),
            |they| they.opens(&format!("/invitation/{}", Uuid::now_v7())),
            |they| {
                let path = format!("/invitation/{}", token(TokenKind::Invitation));
                they.fills_in(&path, "name=Robin")
            },
        ]),
    ),
    (
        "signin \"/invitation/{link}/sign-in\"",
        Ok(&[|they| they.presses("sign-in")]),
    ),
    (
        "signin \"/invitation/{link}/by/{login}\"",
        Ok(&[|they| {
            let link = token(TokenKind::Invitation);
            they.opens(&format!("/invitation/{link}/by/{}", Uuid::now_v7()))
        }]),
    ),
    (
        "signin \"/invitation/{link}/join\"",
        Ok(&[|they| they.presses("join")]),
    ),
    (
        "signin \"/invitation/{link}/password\"",
        Ok(&[
            |they| {
                let link = token(TokenKind::Invitation);
                they.opens(&format!("/invitation/{link}/password"))
            },
            |they| {
                let link = token(TokenKind::Invitation);
                let typed = "name=Robin&password=eight+red+kites+here";
                they.fills_in(&format!("/invitation/{link}/password"), typed)
            },
        ]),
    ),
    (
        "signin \"/invitation/{link}/start\"",
        Ok(&[|they| {
            let link = token(TokenKind::Invitation);
            they.step(
                &format!("/invitation/{link}/start"),
                &json!({ "name": "Robin" }),
            )
        }]),
    ),
    (
        "signin \"/invitation/{link}/finish\"",
        Ok(&[|they| {
            let link = token(TokenKind::Invitation);
            they.answers(&format!("/invitation/{link}/finish"), &ATTESTED())
        }]),
    ),
    (
        "signin \"/recover/{link}\"",
        Ok(&[
            |they| they.opens(&format!("/recover/{}", token(TokenKind::Recovery))),
            |they| they.fills_in(&format!("/recover/{}", token(TokenKind::Recovery)), ""),
        ]),
    ),
    (
        "signin \"/recover/{link}/start\"",
        Ok(&[|they| {
            let link = token(TokenKind::Recovery);
            they.step(&format!("/recover/{link}/start"), &json!({ "old": "keep" }))
        }]),
    ),
    (
        "signin \"/recover/{link}/second-step\"",
        Ok(&[|they| {
            let link = token(TokenKind::Recovery);
            they.fills_in(&format!("/recover/{link}/second-step"), "code=123456")
        }]),
    ),
    (
        "signin \"/recover/{link}/password\"",
        Ok(&[
            |they| {
                let link = token(TokenKind::Recovery);
                they.opens(&format!("/recover/{link}/password"))
            },
            |they| {
                let link = token(TokenKind::Recovery);
                let sent = "old=keep&password=seven+green+boats";
                they.fills_in(&format!("/recover/{link}/password"), sent)
            },
        ]),
    ),
    // signin, the other ways in
    (
        "signin \"/sign-in/password\"",
        Ok(&[
            |they| they.opens("/sign-in/password"),
            |they| {
                let sent = format!("{}&password=seven+green+boats", they.an_address());
                they.fills_in("/sign-in/password", &sent)
            },
            |they| {
                let sent = "address=robin%40example.com&password=seven+green+boats";
                they.fills_in("/sign-in/password", sent)
            },
        ]),
    ),
    (
        "signin \"/sign-in/code\"",
        Ok(&[
            |they| they.opens("/sign-in/code"),
            |they| they.fills_in("/sign-in/code", &they.an_address()),
        ]),
    ),
    (
        "signin \"/sign-in/code/{id}\"",
        Ok(&[
            |they| they.opens(&format!("/sign-in/code/{}", Uuid::now_v7())),
            |they| {
                let path = format!("/sign-in/code/{}", Uuid::now_v7());
                they.fills_in(&path, "code=123456")
            },
        ]),
    ),
    // Without a request of theirs they are told so before an app is looked for.
    (
        "signin \"/sign-up\"",
        Ok(&[
            |they| they.opens("/sign-up"),
            |they| they.opens(&format!("/sign-up?request={}", Uuid::now_v7())),
            |they| {
                let sent = format!("{}&request={}", they.an_address(), Uuid::now_v7());
                they.fills_in("/sign-up", &sent)
            },
        ]),
    ),
    // Whoever is not signed in is sent to do that, once there is a request of theirs.
    (
        "signin \"/sign-up/as-i-am\"",
        Ok(&[|they| {
            let sent = format!("request={}&with={}", Uuid::now_v7(), Uuid::now_v7());
            they.fills_in("/sign-up/as-i-am", &sent)
        }]),
    ),
    (
        "signin \"/sign-up/as-i-am/join\"",
        Ok(&[|they| {
            let sent = format!("request={}&with={}", Uuid::now_v7(), Uuid::now_v7());
            they.fills_in("/sign-up/as-i-am/join", &sent)
        }]),
    ),
    (
        "signin \"/sign-up/as-i-am/show\"",
        Ok(&[|they| {
            let sent = format!("request={}&with={}", Uuid::now_v7(), Uuid::now_v7());
            they.fills_in("/sign-up/as-i-am/show", &sent)
        }]),
    ),
    (
        "signin \"/sign-up/as-i-am/start\"",
        Ok(&[|they| {
            let sent = json!({ "request": Uuid::now_v7(), "with": Uuid::now_v7() });
            they.step("/sign-up/as-i-am/start", &sent)
        }]),
    ),
    (
        "signin \"/sign-up/as-i-am/finish\"",
        Ok(&[|they| they.answers("/sign-up/as-i-am/finish", &ATTESTED())]),
    ),
    (
        "signin \"/sign-up/{code}/name/start\"",
        Ok(&[|they| {
            let path = format!("/sign-up/{}/name/start", Uuid::now_v7());
            they.step(&path, &json!({ "name": "Robin" }))
        }]),
    ),
    (
        "signin \"/sign-up/{code}/name/finish\"",
        Ok(&[|they| {
            let path = format!("/sign-up/{}/name/finish", Uuid::now_v7());
            they.answers(&path, &ATTESTED())
        }]),
    ),
    (
        "signin \"/sign-up/{code}\"",
        Ok(&[
            |they| they.opens(&format!("/sign-up/{}", Uuid::now_v7())),
            |they| {
                let path = format!("/sign-up/{}", Uuid::now_v7());
                they.fills_in(&path, "code=123456")
            },
        ]),
    ),
    (
        "signin \"/sign-up/{code}/name\"",
        Ok(&[
            |they| they.opens(&format!("/sign-up/{}/name", Uuid::now_v7())),
            |they| {
                let path = format!("/sign-up/{}/name", Uuid::now_v7());
                they.fills_in(&path, "name=Robin")
            },
        ]),
    ),
    (
        "signin \"/sign-in/second-step\"",
        Ok(&[
            |they| they.opens("/sign-in/second-step"),
            |they| they.fills_in("/sign-in/second-step", "code=123456"),
        ]),
    ),
    (
        "signin \"/sign-in/second-step/{id}\"",
        Ok(&[
            |they| they.opens(&format!("/sign-in/second-step/{}", Uuid::now_v7())),
            |they| {
                let path = format!("/sign-in/second-step/{}", Uuid::now_v7());
                they.fills_in(&path, "code=123456")
            },
        ]),
    ),
    (
        "signin \"/ways-in\"",
        Ok(&[|they| they.opens("/ways-in?said=password-set")]),
    ),
    (
        "signin \"/address\"",
        Ok(&[
            |they| they.opens(&format!("/address?through={}", Uuid::now_v7())),
            |they| {
                let sent = format!("through={}&address=robin@example.com", Uuid::now_v7());
                they.fills_in("/address", &sent)
            },
        ]),
    ),
    (
        "signin \"/address/not-now\"",
        Ok(&[|they| {
            let sent = format!("through={}", Uuid::now_v7());
            they.fills_in("/address/not-now", &sent)
        }]),
    ),
    (
        "signin \"/ways-in/sessions/end\"",
        Ok(&[|they| {
            let sent = format!("session={}", Uuid::now_v7());
            they.fills_in("/ways-in/sessions/end", &sent)
        }]),
    ),
    (
        "signin \"/ways-in/sessions/end-others\"",
        Ok(&[|they| they.fills_in("/ways-in/sessions/end-others", "")]),
    ),
    (
        "signin \"/ways-in/passkeys/{id}/name\"",
        Ok(&[|they| {
            let path = format!("/ways-in/passkeys/{}/name", Uuid::now_v7());
            they.fills_in(&path, "name=laptop")
        }]),
    ),
    (
        "signin \"/ways-in/passkeys/{id}/remove\"",
        Ok(&[|they| {
            let path = format!("/ways-in/passkeys/{}/remove", Uuid::now_v7());
            they.fills_in(&path, "")
        }]),
    ),
    (
        "signin \"/ways-in/accounts/{id}/remove\"",
        Ok(&[|they| {
            let path = format!("/ways-in/accounts/{}/remove", Uuid::now_v7());
            they.fills_in(&path, "")
        }]),
    ),
    (
        "signin \"/ways-in/password\"",
        Ok(&[
            |they| they.opens("/ways-in/password"),
            |they| they.fills_in("/ways-in/password", "password=seven+green+boats"),
        ]),
    ),
    (
        "signin \"/ways-in/password/remove\"",
        Ok(&[|they| they.fills_in("/ways-in/password/remove", "")]),
    ),
    (
        "signin \"/ways-in/second-step\"",
        Ok(&[
            |they| they.opens("/ways-in/second-step"),
            |they| {
                let sent = format!("id={}&code=123456", Uuid::now_v7());
                they.fills_in("/ways-in/second-step", &sent)
            },
        ]),
    ),
    (
        "signin \"/ways-in/second-step/remove\"",
        Ok(&[|they| they.fills_in("/ways-in/second-step/remove", "")]),
    ),
    (
        "signin \"/ways-in/recovery-codes\"",
        Ok(&[|they| they.fills_in("/ways-in/recovery-codes", "")]),
    ),
    (
        "signin \"/ways-in/addresses/{id}\"",
        Ok(&[|they| they.fills_in(&format!("/ways-in/addresses/{}", Uuid::now_v7()), "")]),
    ),
    (
        "signin \"/ways-in/codes/{id}\"",
        Ok(&[
            |they| they.opens(&format!("/ways-in/codes/{}", Uuid::now_v7())),
            |they| {
                let path = format!("/ways-in/codes/{}", Uuid::now_v7());
                they.fills_in(&path, "code=123456")
            },
        ]),
    ),
    (
        "signin \"/recover/{link}/finish\"",
        Ok(&[|they| {
            let link = token(TokenKind::Recovery);
            they.answers(&format!("/recover/{link}/finish"), &ATTESTED())
        }]),
    ),
    (
        "signin \"/setup/{link}\"",
        Ok(&[
            |they| they.opens(&format!("/setup/{}", token(TokenKind::Setup))),
            |they| they.fills_in(&format!("/setup/{}", token(TokenKind::Setup)), "name=Robin"),
        ]),
    ),
    (
        "signin \"/setup/{link}/start\"",
        Ok(&[|they| {
            let link = token(TokenKind::Setup);
            they.step(&format!("/setup/{link}/start"), &json!({}))
        }]),
    ),
    (
        "signin \"/setup/{link}/finish\"",
        Ok(&[|they| {
            let link = token(TokenKind::Setup);
            they.answers(&format!("/setup/{link}/finish"), &ATTESTED())
        }]),
    ),
    (
        "signin \"/connect\"",
        Ok(&[
            |they| they.opens("/connect"),
            |they| they.opens(&format!("/connect?{}", they.sent_by_a_program())),
        ]),
    ),
    (
        "signin PAGE",
        Ok(&[
            |they| they.opens(&format!("/connect/ask?request={}", Uuid::now_v7())),
            |they| {
                let (request, through) = (Uuid::now_v7(), Uuid::now_v7());
                let body = format!(
                    "form={}&request={request}&through={through}&seen=x&answer=look",
                    they.form
                );
                they.sends("/connect/ask", "application/x-www-form-urlencoded", body)
            },
        ]),
    ),
    (
        "signin \"/outside/try/{organization}/{login}\"",
        Ok(&[
            |they| {
                they.opens(&format!(
                    "/outside/try/{}/{}",
                    Uuid::now_v7(),
                    Uuid::now_v7()
                ))
            },
            |they| {
                let path = format!("/outside/try/{}/{}", Uuid::now_v7(), Uuid::now_v7());
                they.fills_in(&path, "")
            },
        ]),
    ),
    (
        "signin \"/outside/go/{login}\"",
        Ok(&[|they| they.opens(&format!("/outside/go/{}", Uuid::now_v7()))]),
    ),
    (
        "signin \"/outside/account/{id}\"",
        Ok(&[|they| they.opens(&format!("/outside/account/{}", Uuid::now_v7()))]),
    ),
    (
        "signin \"/outside/account/{id}/sign-in\"",
        Ok(&[|they| they.fills_in(&format!("/outside/account/{}/sign-in", Uuid::now_v7()), "")]),
    ),
    (
        "signin \"/outside/account/{id}/connect\"",
        Ok(&[|they| {
            let path = format!("/outside/account/{}/connect", Uuid::now_v7());
            they.fills_in(&path, &format!("session={}", Uuid::now_v7()))
        }]),
    ),
    (
        "signin \"/outside/account/{id}/instead\"",
        Ok(&[|they| {
            let path = format!("/outside/account/{}/instead", Uuid::now_v7());
            they.fills_in(&path, &format!("session={}", Uuid::now_v7()))
        }]),
    ),
    (
        "signin \"/outside/account/{id}/stay\"",
        Ok(&[|they| they.fills_in(&format!("/outside/account/{}/stay", Uuid::now_v7()), "")]),
    ),
    (
        "signin \"/outside/account/{id}/new\"",
        Ok(&[
            |they| they.opens(&format!("/outside/account/{}/new", Uuid::now_v7())),
            |they| {
                let path = format!("/outside/account/{}/new", Uuid::now_v7());
                they.fills_in(&path, &they.an_address())
            },
        ]),
    ),
    (
        "signin \"/outside/account/{id}/new/{code}\"",
        Ok(&[
            |they| {
                let (id, code) = (Uuid::now_v7(), Uuid::now_v7());
                they.opens(&format!("/outside/account/{id}/new/{code}"))
            },
            |they| {
                let (id, code) = (Uuid::now_v7(), Uuid::now_v7());
                they.fills_in(&format!("/outside/account/{id}/new/{code}"), "code=123456")
            },
        ]),
    ),
    (
        "signin \"/outside/account/{id}/join\"",
        Ok(&[
            |they| they.opens(&format!("/outside/account/{}/join", Uuid::now_v7())),
            |they| {
                let path = format!("/outside/account/{}/join", Uuid::now_v7());
                they.fills_in(&path, "name=Robin")
            },
        ]),
    ),
    (
        "signin \"/outside/account/{id}/join/{code}\"",
        Ok(&[
            |they| {
                let (id, code) = (Uuid::now_v7(), Uuid::now_v7());
                they.opens(&format!("/outside/account/{id}/join/{code}"))
            },
            |they| {
                let (id, code) = (Uuid::now_v7(), Uuid::now_v7());
                they.fills_in(&format!("/outside/account/{id}/join/{code}"), "name=Robin")
            },
        ]),
    ),
    (
        "signin \"/outside/back/{login}\"",
        Ok(&[
            |they| they.opens(&format!("/outside/back/{}", Uuid::now_v7())),
            |they| {
                let state = token(TokenKind::Code);
                let login = Uuid::now_v7();
                they.opens(&format!("/outside/back/{login}?code=a&state={state}"))
            },
        ]),
    ),
    (
        "signin \"/assets/{version}/{folder}/{file}\"",
        Ok(&[|they| they.opens("/assets/1/fonts/none.woff2")]),
    ),
    (
        "signin \"/look/picture/{organization}/{file}\"",
        Ok(&[|they| {
            let none = "0".repeat(64);
            they.opens(&format!("/look/picture/{}/{none}.png", Uuid::now_v7()))
        }]),
    ),
    (
        "signin fallback async || Problem::NotFound)",
        Ok(&[|they| they.opens("/nothing")]),
    ),
    (
        "signin fallback async || Problem::Method)",
        Ok(&[|they| they.asks("DELETE", "/sign-in", &[], String::new())]),
    ),
    // oidc
    (
        "oidc OidcAddresses::DISCOVERY",
        Ok(&[|they| {
            they.on_a_page(
                "GET",
                "/.well-known/openid-configuration",
                &[],
                String::new(),
            )
        }]),
    ),
    (
        "oidc OidcAddresses::KEYS",
        Ok(&[
            |they| they.on_a_page("GET", "/oauth/keys", &[], String::new()),
            |they| they.on_a_page("OPTIONS", "/oauth/keys", &[], String::new()),
        ]),
    ),
    (
        "oidc OidcAddresses::TOKEN",
        Ok(&[
            |they| they.exchanges(&they.as_public()),
            |they| they.exchanges(&they.with_a_wrong_secret()),
            |they| {
                let secret = token(TokenKind::AppSecret);
                they.exchanges(&format!(
                    "client_id={}&client_secret={secret}",
                    Uuid::now_v7()
                ))
            },
            |they| they.exchanges(&format!("client_id={}", Uuid::now_v7())),
            |they| they.holds("/oauth/token", &they.as_public(), "refresh_token"),
        ]),
    ),
    (
        "oidc OidcAddresses::REVOCATION",
        Ok(&[
            |they| they.holds("/oauth/revoke", &they.as_public(), "token"),
            |they| they.holds("/oauth/revoke", &they.with_a_wrong_secret(), "token"),
            |they| {
                let body = format!("token=made.up.token&{}", they.as_public());
                they.sends_as_an_app("/oauth/revoke", body)
            },
        ]),
    ),
    (
        "oidc OidcAddresses::INTROSPECTION",
        Ok(&[
            |they| they.holds("/oauth/introspect", &they.as_public(), "token"),
            |they| they.holds("/oauth/introspect", &they.with_a_wrong_secret(), "token"),
        ]),
    ),
    (
        "oidc OidcAddresses::SIGN_OUT",
        Ok(&[
            |they| they.opens("/oauth/sign-out"),
            |they| they.opens(&format!("/oauth/sign-out?client_id={}", they.app)),
            |they| they.opens(&format!("/oauth/sign-out?client_id={}", Uuid::now_v7())),
            |they| they.opens("/oauth/sign-out?id_token_hint=made.up.token"),
            |they| they.sends_as_an_app("/oauth/sign-out", format!("client_id={}", they.app)),
        ]),
    ),
    (
        "oidc SIGNED_OUT",
        Ok(&[|they| they.opens(&format!("/oauth/signed-out?request={}", Uuid::now_v7()))]),
    ),
    (
        "oidc OidcAddresses::USERINFO",
        Ok(&[|they| {
            let made_up = [("authorization", "Bearer made.up.token")];
            they.on_a_page("GET", "/oauth/userinfo", &made_up, String::new())
        }]),
    ),
    (
        "oidc OidcAddresses::AUTHORIZATION",
        Ok(&[
            |they| they.opens(&format!("/oauth/authorize?{}", they.wants(&they.app))),
            |they| {
                let nobody = Uuid::now_v7().to_string();
                they.opens(&format!("/oauth/authorize?{}", they.wants(&nobody)))
            },
            |they| {
                let elsewhere = they.wants(&they.app).replace("callback", "elsewhere");
                they.opens(&format!("/oauth/authorize?{elsewhere}"))
            },
            |they| {
                let form = [("content-type", "application/x-www-form-urlencoded")];
                they.on_a_page("POST", "/oauth/authorize", &form, they.wants(&they.app))
            },
        ]),
    ),
    (
        "oidc CONTINUE",
        Ok(&[|they| they.opens(&format!("/oauth/continue?request={}", Uuid::now_v7()))]),
    ),
    (
        "oidc TRY",
        Ok(&[
            |they| they.opens(&format!("/oauth/try?client_id={}", they.app)),
            |they| they.opens(&format!("/oauth/try?{}", they.wants(&they.app))),
            |they| they.opens(&format!("/oauth/try?client_id={}", Uuid::now_v7())),
        ]),
    ),
    (
        "oidc TRIED",
        Ok(&[|they| they.opens(&format!("/oauth/tried?request={}", Uuid::now_v7()))]),
    ),
    // saml-sign-in
    (
        "saml-sign-in \"/saml/{organization}\"",
        Ok(&[
            |they| they.opens(&they.saml),
            |they| they.opens(&format!("/saml/{}", Uuid::now_v7())),
            |they| they.opens("/saml/northwind"),
        ]),
    ),
    (
        "signin \"/outside/saml/{login}/answer\"",
        Ok(&[
            |they| {
                they.fills_in(
                    &format!("/outside/saml/{}/answer", Uuid::now_v7()),
                    "SAMLResponse=YQ==",
                )
            },
            |they| they.fills_in("/outside/saml/northwind/answer", "SAMLResponse=YQ=="),
        ]),
    ),
    (
        "signin \"/outside/saml/{login}/no\"",
        Ok(&[|they| {
            they.opens(&format!(
                "/outside/saml/{}/no?why=not_signed",
                Uuid::now_v7()
            ))
        }]),
    ),
    (
        "signin \"/outside/answer/{value}\"",
        Ok(&[
            |they| they.opens(&format!("/outside/answer/{}", token(TokenKind::Code))),
            |they| they.opens("/outside/answer/a"),
        ]),
    ),
    (
        "saml-sign-in \"/outside/saml/{login}\"",
        Ok(&[
            |they| they.opens(&format!("/outside/saml/{}", Uuid::now_v7())),
            |they| they.opens("/outside/saml/northwind"),
        ]),
    ),
    (
        "saml-sign-in \"/saml/{organization}/sign-in\"",
        Ok(&[
            |they| they.sent_by_saml(WIKI, WIKI_AT, ""),
            |they| they.sent_by_saml(WIKI, "https://elsewhere.example.com", ""),
            |they| they.sent_by_saml(&format!("https://{}", Uuid::now_v7()), WIKI_AT, ""),
            |they| they.sent_by_saml(WIKI, WIKI_AT, "Destination=\"https://example.com\""),
            // It is answered at once, with a signature.
            |they| they.sent_by_saml(WIKI, WIKI_AT, "IsPassive=\"true\""),
            |they| they.opens(&format!("{}/sign-in?SAMLRequest=AAAA", they.saml)),
            |they| {
                they.opens(&format!(
                    "/saml/{}/sign-in?SAMLRequest=AAAA",
                    Uuid::now_v7()
                ))
            },
            |they| {
                let request = STANDARD.encode(saml_request(WIKI, WIKI_AT, ""));
                let request: String = form_urlencoded::byte_serialize(request.as_bytes()).collect();
                let form = [("content-type", "application/x-www-form-urlencoded")];
                let path = format!("{}/sign-in", they.saml);
                they.on_a_page("POST", &path, &form, format!("SAMLRequest={request}"))
            },
        ]),
    ),
    (
        "saml-sign-in \"/saml/{organization}/open/{app}\"",
        Ok(&[
            |they| they.opens(&format!("{}/open/{}", they.saml, they.saml_app)),
            |they| they.opens(&format!("{}/open/{}", they.saml, Uuid::now_v7())),
        ]),
    ),
    (
        "saml-sign-in \"/saml/{organization}/try/{app}\"",
        Ok(&[
            |they| they.opens(&format!("{}/try/{}", they.saml, they.saml_app)),
            |they| they.opens(&format!("{}/try/{}", they.saml, Uuid::now_v7())),
            |they| they.opens("/saml/northwind/try/wiki"),
            |they| {
                let request = "a".repeat(8000);
                they.opens(&format!(
                    "{}/try/{}?SAMLRequest={request}",
                    they.saml, they.saml_app
                ))
            },
            |they| {
                let request = "a".repeat(30_000);
                they.opens(&format!(
                    "{}/try/{}?SAMLRequest={request}",
                    they.saml, they.saml_app
                ))
            },
        ]),
    ),
    (
        "saml-sign-in TRIED",
        Ok(&[|they| they.opens(&format!("/saml/tried?request={}", Uuid::now_v7()))]),
    ),
    (
        "saml-sign-in CONTINUE",
        Ok(&[|they| they.opens(&format!("/saml/continue?request={}", Uuid::now_v7()))]),
    ),
    // front-check
    (
        "front-check ASKED_BY_NGINX",
        Ok(question!("/front-check/nginx")),
    ),
    (
        "front-check ASKED_BY_CADDY",
        Ok(question!("/front-check/caddy")),
    ),
    (
        "front-check ASKED_BY_TRAEFIK",
        Ok(question!("/front-check/traefik")),
    ),
    (
        "front-check &format!(\"{ASKED_BY_ENVOY}/\")",
        Ok(question!("/front-check/envoy/")),
    ),
    (
        "front-check &format!(\"{ASKED_BY_ENVOY}/{{*path}}\")",
        Ok(question!("/front-check/envoy/a")),
    ),
    (
        "front-check own_pages::OVER",
        Ok(&[|they| they.opens("/sign-in-over")]),
    ),
    (
        "front-check &format!(\"{OWN_PATH}sign-in\")",
        Ok(question!("/_hallkeep/sign-in?to=/")),
    ),
    (
        "front-check &format!(\"{OWN_PATH}back\")",
        Ok(&[|they| {
            // With the cookie of a try, which they can make up as well.
            let (id, code) = (Uuid::now_v7(), token(TokenKind::Code));
            let (kind, lasts) = (TokenKind::Front, time::Duration::HOUR);
            let begun = RandomToken::new(kind).unwrap();
            let begun = kept(&Cookies::of(ISSUER).set_for(kind, id, &begun, lasts));
            let path = format!(
                "/_hallkeep/back?state={}./&code={code}&iss={ISSUER}",
                id.simple()
            );
            let headers = [
                ("cookie", begun.as_str()),
                ("hallkeep-proxy-key", they.proxy_key.as_str()),
                ("x-forwarded-proto", "https"),
                ("x-forwarded-host", they.host.as_str()),
            ];
            they.asks("GET", &path, &headers, String::new())
        }]),
    ),
    // console
    ("console \"/console\"", Ok(&[|they| they.opens("/console")])),
    (
        "console \"/console/\"",
        Ok(&[|they| they.opens("/console/")]),
    ),
    (
        "console \"/console/{*path}\"",
        Ok(&[|they| they.opens("/console/people")]),
    ),
    (
        "console \"/console/_assets/{file}\"",
        Ok(&[|they| they.opens("/console/_assets/none.js")]),
    ),
    (
        "console \"/console/_sign-in\"",
        Ok(&[|they| they.opens("/console/_sign-in?to=/console")]),
    ),
    (
        "console \"/console/_back\"",
        Ok(&[|they| they.opens(&format!("/console/_back?request={}", Uuid::now_v7()))]),
    ),
    // mcp
    (
        "mcp \"/.well-known/oauth-protected-resource\"",
        Ok(&[|they| they.opens("/.well-known/oauth-protected-resource")]),
    ),
    (
        "mcp \"/.well-known/oauth-protected-resource/mcp\"",
        Ok(&[|they| they.opens("/.well-known/oauth-protected-resource/mcp")]),
    ),
    (
        "mcp \"/.well-known/oauth-authorization-server/mcp\"",
        Ok(&[|they| they.opens("/.well-known/oauth-authorization-server/mcp")]),
    ),
    (
        "mcp \"/mcp/token\"",
        Ok(&[
            |they| {
                let code = token(TokenKind::Code);
                let body = format!(
                    "grant_type=authorization_code&code={code}&redirect_uri=x&code_verifier=x&client_id=x"
                );
                they.sends_as_an_app("/mcp/token", body)
            },
            |they| {
                let refresh = token(TokenKind::Refresh);
                let body = format!("grant_type=refresh_token&refresh_token={refresh}&client_id=x");
                they.sends_as_an_app("/mcp/token", body)
            },
        ]),
    ),
    (
        "mcp \"/mcp\"",
        Ok(&[
            |they| they.speaks("made.up.token"),
            |they| they.speaks(&token(TokenKind::Agent)),
            |they| they.speaks(&token(TokenKind::Key)),
        ]),
    ),
    // api
    (
        "api \"/openapi.json\"",
        Ok(&[|they| they.opens("/api/openapi.json")]),
    ),
    ("api \"/api/\"", Ok(&[|they| they.opens("/api/")])),
    (
        "api fallback async || route::no_route())",
        Ok(&[|they| they.opens("/api/v1/nothing")]),
    ),
    (
        "api fallback async || {",
        Ok(&[|they| they.asks("PUT", "/api/v1/me", &[], String::new())]),
    ),
    (
        "api path",
        Err("each route of its table is asked for itself"),
    ),
    ("api nest \"/api\"", Err("the same")),
];

impl Stranger {
    /// The request of an app that sends them to sign in.
    fn wants(&self, client_id: &str) -> String {
        format!(
            "client_id={client_id}&redirect_uri=https%3A%2F%2Fwiki.example.com%2Fcallback&response_type=code&scope=openid&code_challenge={}&code_challenge_method=S256",
            "a".repeat(43)
        )
    }

    /// What a program sends with somebody, to be let in.
    fn sent_by_a_program(&self) -> String {
        let program = "client_id=https%3A%2F%2Fagent.example.com%2Fclient";
        let asks = self.wants(&self.app);
        let (_, rest) = asks.split_once('&').unwrap();
        format!("{program}&{rest}")
    }

    /// As an agent does, with a token that they made up.
    fn speaks(&self, token: &str) -> Asked {
        let shown = format!("Bearer {token}");
        let headers = [
            ("host", "login.example.com"),
            ("authorization", shown.as_str()),
            ("accept", "application/json, text/event-stream"),
            ("content-type", "application/json"),
        ];
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        self.asks("POST", "/mcp", &headers, body.to_string())
    }
}

/// The first argument of each `route(..)` in the sources of a crate, and of what else adds addresses.
/// What is below the first tests of a file is left out.
fn routes_in(name: &str, text: &str) -> Vec<String> {
    let code = text.split("#[cfg(test)]\nmod ").next().unwrap();
    let ways = [
        (".route(", ""),
        (".nest(", "nest "),
        (".route_service(", "service "),
        (".nest_service(", "service "),
        (".fallback_service(", "service "),
        // For whatever has no address. Those of one address are asked with it.
        ("\n        .fallback(", "fallback "),
        (".method_not_allowed_fallback(", "fallback "),
        ("Router::route(", "by name "),
        ("Router::nest(", "by name "),
        ("Router::fallback(", "by name "),
    ];
    let mut found = Vec::new();
    for (way, called) in ways {
        for after in code.split(way).skip(1) {
            let first = after.trim_start().split([',', '\n']).next().unwrap();
            found.push(format!("{name} {called}{first}"));
        }
    }
    found
}

#[test]
fn an_address_is_seen_however_it_is_added() {
    let text = "
    Router::new()
        .route(\"/one\", get(one))
        .route(
            TWO,
            get(two),
        )
        .nest_service(\"/three\", three)
        .fallback(four);
    Router::route(router, \"/five\", get(five))
#[cfg(test)]
mod tests {
    fn four() { Router::new().route(\"/four\", get(four)) }
}
";
    let found = [
        "a \"/one\"",
        "a TWO",
        "a service \"/three\"",
        "a fallback four);",
        "a by name router",
    ];
    assert_eq!(routes_in("a", text), found);
}

/// A new address is missing here until it is said what a stranger can send to it.
#[test]
fn every_address_there_is_is_among_them() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut there = Vec::new();
    for one in std::fs::read_dir(crates).unwrap() {
        let one = one.unwrap().path();
        let name = one.file_name().unwrap().to_str().unwrap().to_owned();
        let mut folders = vec![one.join("src")];
        while let Some(folder) = folders.pop() {
            let Ok(all) = std::fs::read_dir(&folder) else {
                continue;
            };
            for path in all.map(|entry| entry.unwrap().path()) {
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|kind| kind == "rs")
                    && !path.ends_with("hallkeep/src/strangers.rs")
                {
                    there.extend(routes_in(&name, &std::fs::read_to_string(path).unwrap()));
                }
            }
        }
    }
    let mut said: Vec<_> = ROUTES.iter().map(|(name, _)| *name).collect();
    said.sort_unstable();
    there.sort_unstable();
    assert_eq!(said, there);
}

/// Everything that is counted has been used up from where they are, as after a moment of a flood.
async fn use_up(store: &Store, from: CameFrom) {
    for what in [
        Try::PasskeyAsked,
        Try::PasskeyAnswered,
        Try::Link,
        Try::SignInBegun,
        Try::AskedQuietly,
        Try::NoAccessPage,
        Try::UnknownKey,
        Try::AppSecret,
        Try::ProxyKey,
        Try::Password,
        Try::EmailCodeSent,
        Try::EmailCode,
        Try::SecondStep,
        Try::RecoveryCode,
        Try::RecoveryAsked,
        Try::PasswordSet,
        Try::AccessAsked,
    ] {
        let attempt = Attempt {
            what,
            about: None,
            from: Some(from),
            at: None,
            session: None,
        };
        let (mut goes_on, mut asked) = (true, 0);
        while goes_on {
            asked += 200;
            assert!(asked < 100_000, "{what:?} has no limit");
            let mut all = JoinSet::new();
            for _ in 0..200 {
                let store = store.clone();
                all.spawn(async move { store.may_try(attempt, OffsetDateTime::now_utc()).await });
            }
            let answers = all.join_all().await;
            // Or each of the many times that this is called would wait for nothing.
            assert!(answers.iter().any(Result::is_ok), "{:?}", answers.first());
            goes_on = answers.iter().all(|one| *one == Ok(MayTry::Now));
        }
    }
}

/// Of an installation that sends mail. No stranger gets as far as sending any here.
struct Post;

impl Postbox for Post {
    fn has_server(&self) -> bool {
        true
    }

    fn send_through<'a>(
        &'a self,
        _: OrganizationId,
        _: OwnMailServer,
        _: &'a Mail,
    ) -> Pin<Box<dyn Future<Output = Result<(), Undelivered>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }
}

struct Everything {
    fixture: Fixture,
    right: Right,
    routes: TowerToHyperService<Router>,
    ring: std::sync::Arc<KeyRing>,
    they: Stranger,
}

impl Everything {
    async fn start() -> Self {
        let database = TestDatabase::create().await;
        let ring = KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap();
        let opened = Opened::open(&database.url(), ring).await.unwrap();
        let fixture = Fixture::fill(database, opened.store().clone()).await;
        // The fixture's own cannot be opened.
        fixture.database.run("DELETE FROM signing_keys").await;
        let now = OffsetDateTime::now_utc();
        opened.rotate_signing_keys(now).await.unwrap();

        // Nor its key for SAML.
        fixture
            .database
            .run("DELETE FROM saml_apps_staying; DELETE FROM saml_keys")
            .await;
        let of_a = fixture.a.organization;
        let key = hallkeep_saml_sign_in::new_key(&opened.ring(), of_a, now).unwrap();
        let by = Acting::operator(of_a);
        let begun = opened.store().begin_saml(&by, &key, now);
        begun.await.unwrap();

        let (a, b) = (fixture.a.app, fixture.b.app);
        // One that is known here, and its hash as the database has it.
        let new = |kind| {
            let token = RandomToken::new(kind).unwrap();
            let hash = token.hash();
            let hash: String = hash.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
            (
                token.expose().to_owned(),
                format!("decode('{hash}', 'hex')"),
            )
        };
        let (proxy_key, proxy) = new(TokenKind::ProxyKey);
        let (app_secret, secret) = new(TokenKind::AppSecret);
        let (key, hash) = new(TokenKind::Key);
        let organization = fixture.a.organization;
        let set = format!(
            "UPDATE oidc_connections SET client_secret_hash = NULL WHERE app_id = '{b}';
            UPDATE oidc_connections SET client_secret_hash = {secret} WHERE app_id = '{a}';
            INSERT INTO keys (id, organization_id, agent_id, hash, expires_at) SELECT gen_random_uuid(), organization_id, id, {hash}, now() + interval '1 day' FROM agents WHERE organization_id = '{organization}';
            UPDATE front_checks SET proxy_key_hash = {proxy} WHERE app_id = '{a}'"
        );
        fixture.database.run(set).await;
        let of = async |what: &str, app| {
            let find = format!("SELECT {what} WHERE app_id = '{app}'");
            fixture.database.value(find).await
        };
        let mut they = Stranger {
            from: CameFrom([192, 0, 2, 1].into()),
            browser: String::new(),
            form: String::new(),
            public: of("client_id FROM oidc_connections", b).await,
            app: of("client_id FROM oidc_connections", a).await,
            saml: format!("/saml/{organization}"),
            saml_app: a,
            host: of("host FROM front_checks", a).await,
            proxy_key,
        };
        let address = ISSUER.parse().unwrap();
        let (keys, ring) = (opened.keys(), opened.ring());
        let set_up = std::sync::Arc::default();
        let outside = crate::server::Outside {
            outgoing: crate::outgoing::outgoing(""),
            post: std::sync::Arc::new(Post),
            domains: hallkeep_sign_up::Domains::default(),
        };
        let routes = router(
            opened.store(),
            address,
            set_up,
            keys,
            ring.clone(),
            outside,
            LIMITS,
        );
        // The keys are gone with whoever reads them.
        std::mem::forget(opened);
        let routes = TowerToHyperService::new(routes);

        let page = they.asks("GET", "/sign-in", &[], String::new());
        let page = routes.call(page).await.unwrap();
        let cookie = page.headers()["set-cookie"].to_str().unwrap();
        they.browser = kept(cookie);
        let page = to_bytes(page.into_body(), usize::MAX).await.unwrap();
        let page = String::from_utf8(page.to_vec()).unwrap();
        let (_, form) = page.split_once("data-form=\"").unwrap();
        they.form = form.split('"').next().unwrap().to_owned();
        Self {
            fixture,
            right: Right { app_secret, key },
            routes,
            ring,
            they,
        }
    }

    /// The routes of SAML and `/healthz`, where a busy machine has longer for a connection than the pages give it.
    fn patient_by_saml(&self) -> TowerToHyperService<Router> {
        let store = self.fixture.store.with_patience(Duration::from_secs(60));
        let ring = self.ring.clone();
        let health = Router::new().route("/healthz", axum::routing::get(async || "ok"));
        let routes = hallkeep_saml_sign_in::routes(store, crate::pages::Drawn, ring);
        TowerToHyperService::new(routes.merge(health))
    }

    async fn note_all_there_is_room_for(&self) {
        let store = &self.fixture.store;
        // Of what an app or a stranger sends that cannot be read, so much is written down for each
        // network and organization.
        let event = Event::AppRequestRefused {
            app: None,
            asked_at: None,
            told_app: None,
            saml: None,
            why: RequestFault::Unreadable,
            sign_in: None,
            sent: None,
            allowed: Vec::new(),
        };
        let (a, b) = (&self.fixture.a, &self.fixture.b);
        for owner in [None, Some(a.organization), Some(b.organization)] {
            for _ in 0..400 {
                let from = Some(self.they.from);
                let noted = store.app_request_refused(owner, None, &event, "one", from);
                noted.await.unwrap();
            }
        }
    }

    /// How many transactions began while so many asked this at once, and what they were told.
    async fn at_once(&self, ask: impl Fn(&Stranger) -> Asked) -> (u32, Vec<u16>) {
        let store = &self.fixture.store;
        use_up(store, self.they.from).await;
        let before = begun(store);
        let mut all = JoinSet::new();
        for _ in 0..AT_ONCE {
            let answer = self.routes.call(ask(&self.they));
            all.spawn(async move {
                let answer = answer.await.unwrap();
                let status = answer.status().as_u16();
                if status >= 500 {
                    // Which of the things that can give up it was, for whoever reads why this is red.
                    let said = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
                    println!("{status}: {}", title_of(&String::from_utf8_lossy(&said)));
                }
                status
            });
        }
        let mut told = all.join_all().await;
        told.sort_unstable();
        told.dedup();
        (begun(store) - before, told)
    }
}

/// What a page says that it is about, or all of what is no page.
fn title_of(said: &str) -> &str {
    let title = said.split_once("<title>").map_or(said, |(_, after)| after);
    title.split("</title>").next().unwrap()
}

#[tokio::test]
async fn no_stranger_takes_a_connection_with_each_request() {
    let all = Everything::start().await;
    all.note_all_there_is_room_for().await;
    let (mut too_many, mut any) = (Vec::new(), false);
    let mut look = |name: String, (begun, told): (u32, Vec<u16>)| {
        println!("{name}: {begun} transactions, told {told:?}");
        // What fails in itself would show nothing.
        assert!(told.iter().all(|status| *status < 500), "{name}: {told:?}");
        any |= begun > 0;
        if begun >= AT_ONCE / 2 {
            too_many.push(format!("{name}: {begun} for {AT_ONCE}"));
        }
    };
    for (name, asks) in ROUTES {
        for (at, ask) in asks.iter().copied().flatten().enumerate() {
            look(format!("{name} {at}"), all.at_once(ask).await);
        }
    }
    for route in table::<Store>() {
        let path = route.whole_path().replace(['{', '}'], "");
        let method = route.method.as_str();
        let with_key = all.at_once(|they| {
            let key = format!("Bearer {}", token(TokenKind::Key));
            they.asks(method, &path, &[("authorization", &key)], String::new())
        });
        look(format!("{method} {path} with a key"), with_key.await);
        let with_session = all.at_once(|they| {
            let session = cookie(TokenKind::Session);
            let headers = [("cookie", session.as_str()), ("origin", ISSUER)];
            they.asks(method, &path, &headers, String::new())
        });
        look(
            format!("{method} {path} with a session"),
            with_session.await,
        );
    }
    assert!(too_many.is_empty(), "{too_many:#?}");
    assert!(any, "nothing is counted");
}

/// The cookies of so many new people of the organization, who are signed in and have the app with SAML.
async fn signed_in(all: &Everything, many: usize) -> Vec<String> {
    let (organization, app) = (all.fixture.a.organization, all.they.saml_app);
    let numbers = format!("generate_series(1, {many}) n");
    let join = format!(
        "SET session_replication_role = replica;
        INSERT INTO people (id, name) SELECT md5('one ' || n)::uuid, 'Person ' || n FROM {numbers};
        INSERT INTO memberships (id, organization_id, person_id, name, address, changed_at, address_said)
            SELECT md5('member ' || n)::uuid, '{organization}', md5('one ' || n)::uuid, 'Person ' || n,
                'person' || n || '@example.com', now(), true FROM {numbers};
        INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), md5('one ' || n)::uuid, 'person' || n || '@example.com', now()
            FROM {numbers};
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), '{organization}', '{app}', md5('member ' || n)::uuid FROM {numbers}"
    );
    all.fixture.database.run(join).await;
    let mut cookies = Vec::new();
    for n in 1..=many {
        let person = format!("SELECT md5('one {n}')::uuid");
        let person: Uuid = all.fixture.database.value(person).await.parse().unwrap();
        let session = RandomToken::new(TokenKind::Session).unwrap();
        let hash = *session.hash().as_bytes();
        let (by, now) = (SignedInBy::Passkey, OffsetDateTime::now_utc());
        let store = &all.fixture.store;
        let started = store.start_session(PersonId::from_uuid(person), by, hash, now);
        started.await.unwrap().unwrap();
        let set = Cookies::of(ISSUER).set(TokenKind::Session, &session);
        cookies.push(kept(&set));
    }
    cookies
}

/// Refusal: however many come by SAML at once, with strangers among them, everybody who is signed in gets into the app,
/// and `/healthz` answers meanwhile. All of it on one web thread. Nothing here goes by the time that a busy machine
/// takes, so everybody waits longer for a connection than the pages do. The next test holds where it is signed.
#[tokio::test]
async fn many_who_come_by_saml_at_once_all_get_in() {
    let all = Everything::start().await;
    let routes = all.patient_by_saml();
    let ask = |request: Asked, is_signed_in: bool| {
        let answer = routes.call(request);
        async move {
            let answer = answer.await.unwrap();
            let status = answer.status().as_u16();
            let said = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
            (
                is_signed_in,
                status,
                String::from_utf8_lossy(&said).into_owned(),
            )
        }
    };
    let people = signed_in(&all, 100).await;
    let mut asked = JoinSet::new();
    for _ in 0..100 {
        let quiet = all.they.sent_by_saml(WIKI, WIKI_AT, "IsPassive=\"true\"");
        asked.spawn(ask(quiet, false));
    }
    for cookie in people {
        let mut request = all.they.sent_by_saml(WIKI, WIKI_AT, "");
        let cookie = cookie.parse().unwrap();
        request.headers_mut().insert("cookie", cookie);
        asked.spawn(ask(request, true));
    }
    let request = all.they.asks("GET", "/healthz", &[], String::new());
    assert_eq!(ask(request, false).await.1, 200);
    assert!(!asked.is_empty(), "it is answered meanwhile");
    let mut let_in = 0;
    for (is_signed_in, status, said) in asked.join_all().await {
        if is_signed_in {
            assert_eq!(status, 200, "{}", title_of(&said));
            assert!(said.contains("name=\"SAMLResponse\""), "{said}");
            let_in += 1;
        } else {
            // Where there is no turn to count them, they are told to come back.
            assert!([200, 429].contains(&status), "{}", title_of(&said));
        }
    }
    assert_eq!(let_in, 100);
}

/// The one thread that is there for such work is kept busy here, so an answer that comes all the same was signed on
/// the web thread, and a question that comes afterwards was left for too late.
async fn is_signed_aside_and_last(all: &Everything, ask: impl Fn() -> Asked) {
    let store = &all.fixture.store;
    let ask = || all.routes.call(ask());
    // What is read once is known after the first, so the second says how many questions there are.
    assert_eq!(ask().await.unwrap().status().as_u16(), 200);
    let before = begun(store);
    assert_eq!(ask().await.unwrap().status().as_u16(), 200);
    let questions = begun(store) - before;

    let (go_on, wait) = std::sync::mpsc::channel::<()>();
    let busy = tokio::task::spawn_blocking(move || wait.recv());
    let before = begun(store);
    let asked = tokio::spawn(ask());
    let end = Instant::now() + Duration::from_secs(60);
    while begun(store) - before < questions {
        assert!(Instant::now() < end, "a question comes after the signature");
        all.fixture.database.value("SELECT 'one'".to_owned()).await;
    }
    // Time for the last of them to be answered.
    for _ in 0..20 {
        all.fixture.database.value("SELECT 'one'".to_owned()).await;
    }
    assert!(!asked.is_finished(), "it is signed on the web thread");
    let before = begun(store);
    go_on.send(()).unwrap();
    busy.await.unwrap().unwrap();
    assert_eq!(asked.await.unwrap().unwrap().status().as_u16(), 200);
    assert_eq!(begun(store), before, "a question comes after the signature");
}

/// Refusal: the web thread signs nothing by SAML, and nothing is asked of the database after a signature, whether
/// somebody is signed in or not, and also when somebody only tries an app and what is signed is only measured.
#[test]
fn what_is_signed_by_saml_is_signed_aside_and_last() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let all = Everything::start().await;
        let person = signed_in(&all, 1).await.remove(0);
        let theirs = |mut request: Asked| {
            let cookie = person.parse().unwrap();
            request.headers_mut().insert("cookie", cookie);
            request
        };
        let sent = |more| all.they.sent_by_saml(WIKI, WIKI_AT, more);
        is_signed_aside_and_last(&all, || theirs(sent(""))).await;
        is_signed_aside_and_last(&all, || sent("IsPassive=\"true\"")).await;

        // Somebody who may try it, and of whom there is so much to tell that it has to be measured.
        let (organization, app) = (all.fixture.a.organization, all.they.saml_app);
        let many = format!(
            "SET session_replication_role = replica;
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT organization_id, md5('member 1')::uuid, id FROM roles
                WHERE organization_id = '{organization}' AND key = 'owner' AND app_id IS NULL;
            UPDATE saml_connections
                SET attributes = (SELECT array_agg('groups' || n) FROM generate_series(1, 20) n),
                    sources = array_fill('groups'::text, ARRAY[20])
                WHERE app_id = '{app}';
            WITH made AS (INSERT INTO groups (id, organization_id, name, title)
                SELECT gen_random_uuid(), '{organization}', 'many-' || n, 'Many ' || n
                FROM generate_series(1, 300) n RETURNING id),
            opened AS (INSERT INTO access (id, organization_id, app_id, group_id)
                SELECT gen_random_uuid(), '{organization}', '{app}', id FROM made)
            INSERT INTO group_members (organization_id, group_id, membership_id)
                SELECT '{organization}', id, md5('member 1')::uuid FROM made"
        );
        all.fixture.database.run(many).await;
        let tries = format!("{}/try/{app}", all.they.saml);
        is_signed_aside_and_last(&all, || theirs(all.they.opens(&tries))).await;
    });
}

/// The signed document that a page brings to the app, at the app's own address, or else the page's status and title.
async fn brought(answer: Response) -> Result<String, (u16, String)> {
    let status = answer.status().as_u16();
    let said = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    let said = String::from_utf8(said.to_vec()).unwrap();
    let Some((form, field)) = said.split_once("name=\"SAMLResponse\" value=\"") else {
        return Err((status, title_of(&said).to_owned()));
    };
    assert_eq!(status, 200);
    assert!(form.contains(&format!("action=\"{WIKI_AT}\"")), "{form}");
    let field = field.split('"').next().unwrap().replace("&#43;", "+");
    Ok(String::from_utf8(STANDARD.decode(field).unwrap()).unwrap())
}

/// It is signed, and says that nobody is signed in and nothing else.
fn says_that_nobody_is_there(document: &str) {
    let words = document.split("SAML:2.0:status:").skip(1);
    let words: Vec<_> = words.filter_map(|one| one.split('"').next()).collect();
    assert_eq!(words, ["Responder", "NoPassive"], "{document}");
    assert!(document.contains("SignatureValue"), "{document}");
    for of_somebody in ["Assertion", "NameID", "StatusMessage", "StatusDetail"] {
        assert!(!document.contains(of_somebody), "{document}");
    }
}

/// Refusal: an app's quiet question about nobody is counted before it is signed, and one about somebody who is signed in
/// is not held back by what strangers asked from there. It is counted apart, so an app that asks so before each sign-in
/// uses up nobody's way in. Over the limit there are only so many answers, and they say what those before did.
#[tokio::test]
async fn a_quiet_question_about_nobody_is_counted() {
    let later = (429, "Try again in a moment".to_owned());
    let all = Everything::start().await;
    let they = &all.they;
    let person = signed_in(&all, 1).await.remove(0);
    let ask = |cookie: Option<&str>| {
        let mut request = they.sent_by_saml(WIKI, WIKI_AT, "IsPassive=\"true\"");
        if let Some(cookie) = cookie {
            let cookie = cookie.parse().unwrap();
            request.headers_mut().insert("cookie", cookie);
        }
        all.routes.call(request)
    };
    says_that_nobody_is_there(&brought(ask(None).await.unwrap()).await.unwrap());
    // One more is let through for each moment that passed since.
    let (mut answered, mut refused) = (1, 0);
    while refused < 20 {
        assert!(answered < 5000, "it is not counted");
        let mut some = JoinSet::new();
        for _ in 0..20 {
            some.spawn(ask(None));
        }
        for one in some.join_all().await {
            match brought(one.unwrap()).await {
                Ok(document) => {
                    says_that_nobody_is_there(&document);
                    answered += 1;
                }
                Err(page) => {
                    assert_eq!(page, later);
                    refused += 1;
                }
            }
        }
    }
    assert!(answered >= 1000, "{answered}");
    assert_eq!(ask(Some(&person)).await.unwrap().status().as_u16(), 200);
    // A new browser there still gets on, whichever way the app sends it.
    let by_post = |more: &str| {
        let request = STANDARD.encode(saml_request(WIKI, WIKI_AT, more));
        let request: String = form_urlencoded::byte_serialize(request.as_bytes()).collect();
        let form = [("content-type", "application/x-www-form-urlencoded")];
        let to = format!("{}/sign-in", they.saml);
        they.asks("POST", &to, &form, format!("SAMLRequest={request}"))
    };
    let by_oidc = format!(
        "/oauth/authorize?client_id={}&response_type=code&scope=openid&redirect_uri=https%3A%2F%2Fwiki.example.com%2Fcallback&state=s&code_challenge={}&code_challenge_method=S256",
        they.app,
        "a".repeat(43)
    );
    for loud in [
        they.sent_by_saml(WIKI, WIKI_AT, ""),
        by_post(""),
        they.opens(&by_oidc),
    ] {
        let to = loud.uri().path().to_owned();
        let status = all.routes.call(loud).await.unwrap().status().as_u16();
        assert_eq!(status, 303, "{to}");
    }

    // An app that did not ask quietly is told nothing: whoever it sent reads our page, and has done nothing wrong there.
    use_up(&all.fixture.store, they.from).await;
    let mut turned_away = 0;
    for _ in 0..100 {
        for loud in [they.sent_by_saml(WIKI, WIKI_AT, ""), by_post("")] {
            let answer = all.routes.call(loud).await.unwrap();
            // One more is let through now and then, and sent on.
            if answer.status() != 303 {
                assert_eq!(brought(answer).await, Err(later.clone()));
                turned_away += 1;
            }
        }
        if turned_away >= 5 {
            break;
        }
    }
    assert!(turned_away >= 5, "nobody is turned away");
    // One that comes as a form is kept as a sign-in is, and so counted as one. Over that limit it is told the same.
    use_up(&all.fixture.store, they.from).await;
    for _ in 0..100 {
        let answer = all
            .routes
            .call(by_post("IsPassive=\"true\""))
            .await
            .unwrap();
        // One more is let through now and then, and sent on.
        if answer.status() != 303 {
            match brought(answer).await {
                Ok(document) => return says_that_nobody_is_there(&document),
                Err(page) => assert_eq!(page, later),
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("no app is told that there was no room");
}

/// Refusal: an app that asks quietly about somebody for whom there is no place is not told that they are signed in, nor
/// whether they may open it.
#[test]
fn a_quiet_question_without_a_place_tells_nothing_of_the_person() {
    let many = (503, "Many people are signing in at this moment".to_owned());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let all = Everything::start().await;
        let person = signed_in(&all, 1).await.remove(0);
        let routes = all.patient_by_saml();
        let ask = || {
            let mut request = all.they.sent_by_saml(WIKI, WIKI_AT, "IsPassive=\"true\"");
            let cookie = person.parse().unwrap();
            request.headers_mut().insert("cookie", cookie);
            routes.call(request)
        };
        let saved = async || {
            let count =
                "SELECT count(*)::text FROM app_sessions WHERE person_id = md5('one 1')::uuid";
            let count = all.fixture.database.value(count.to_owned()).await;
            count.parse::<u32>().unwrap()
        };
        let mut told = 0;
        // How long ten questions take to come as far as a place is not known here. Too short, and there is one for them
        // again. Too long, and the app is out of patience before it is told.
        for longer in 1..=20 {
            let (go_on, wait) = std::sync::mpsc::channel::<()>();
            let busy = tokio::task::spawn_blocking(move || wait.recv());
            let mut asked = JoinSet::new();
            let before = saved().await;
            // As many as one person has places for, who all wait to be signed for.
            for _ in 0..50 {
                asked.spawn(ask());
            }
            let end = Instant::now() + Duration::from_secs(60);
            while saved().await < before + 50 {
                assert!(Instant::now() < end, "they have no places");
            }
            for _ in 0..10 {
                asked.spawn(ask());
            }
            tokio::time::sleep(Duration::from_millis(100) * longer).await;
            go_on.send(()).unwrap();
            busy.await.unwrap().unwrap();
            let mut let_in = 0;
            for one in asked.join_all().await {
                match brought(one.unwrap()).await {
                    Ok(document) if document.contains("status:Success") => let_in += 1,
                    Ok(document) => {
                        says_that_nobody_is_there(&document);
                        told += 1;
                    }
                    Err(page) => assert_eq!(page, many),
                }
            }
            assert!(let_in >= 50, "{let_in}");
            if told > 0 {
                return;
            }
        }
        panic!("no app is told that there was no place");
    });
}

/// Refusal: whoever finds no place to be signed for is not told that the database is away, nothing was saved for them,
/// and the very same request gets them in afterwards.
#[test]
fn whoever_finds_no_place_can_send_the_same_again() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let all = Everything::start().await;
        let person = signed_in(&all, 1).await.remove(0);
        let (go_on, wait) = std::sync::mpsc::channel::<()>();
        let busy = tokio::task::spawn_blocking(move || wait.recv());
        let routes = all.patient_by_saml();
        let ask = |path: String| {
            let mut request = all.they.opens(&path);
            let cookie = person.parse().unwrap();
            request.headers_mut().insert("cookie", cookie);
            let answer = routes.call(request);
            async move {
                let answer = answer.await.unwrap();
                let status = answer.status().as_u16();
                let said = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
                let said = title_of(&String::from_utf8_lossy(&said)).to_owned();
                (path, status, said)
            }
        };
        // Ten more than one person has places for.
        let mut asked = JoinSet::new();
        for _ in 0..60 {
            let request = all.they.sent_by_saml(WIKI, WIKI_AT, "");
            let path = request.uri().path_and_query().unwrap().to_string();
            asked.spawn(ask(path));
        }
        let mut found_none = Vec::new();
        while found_none.len() < 10 {
            let (path, status, said) = asked.join_next().await.unwrap().unwrap();
            assert_eq!(
                (status, said.as_str()),
                (503, "Many people are signing in at this moment")
            );
            found_none.push(path);
        }
        go_on.send(()).unwrap();
        busy.await.unwrap().unwrap();
        for (_, status, said) in asked.join_all().await {
            assert_eq!(status, 200, "{said}");
        }
        let count = "SELECT count(*)::text FROM app_sessions WHERE person_id = md5('one 1')::uuid";
        let saved = all.fixture.database.value(count.to_owned()).await;
        assert_eq!(saved, "50", "nothing is saved for whoever finds no place");
        for path in found_none {
            let (_, status, said) = ask(path).await;
            assert_eq!(status, 200, "{said}");
        }
    });
}

/// Whoever stole a secret still has it after it was ended or its app was turned off, and can send it as
/// often as they like. A secret that was replaced, and a front check that ended, are made-up ones above.
#[tokio::test]
async fn a_secret_that_works_no_more_is_no_way_to_be_slow() {
    let all = Everything::start().await;
    all.note_all_there_is_room_for().await;
    let (right, a) = (&all.right, all.fixture.a.organization);
    let over = format!(
        "UPDATE keys SET ended_at = now() WHERE organization_id = '{a}' AND ended_at IS NULL;
        UPDATE apps SET disabled_at = now() WHERE organization_id = '{a}'"
    );
    all.fixture.database.run(over).await;
    let key = format!("Bearer {}", right.key);
    type Sends<'a> = &'a dyn Fn(&Stranger) -> Asked;
    let asks: [(&str, Sends); 3] = [
        ("a key that ended", &|they| {
            they.asks(
                "GET",
                "/api/v1/me",
                &[("authorization", &key)],
                String::new(),
            )
        }),
        ("the secret of an app that is off", &|they| {
            let secret = &right.app_secret;
            they.exchanges(&format!("client_id={}&client_secret={secret}", they.app))
        }),
        ("the proxy key of an app that is off", &|they| {
            they.through_a_proxy("/front-check/caddy", &they.host, &they.proxy_key)
        }),
    ];
    for (what, ask) in asks {
        let (begun, told) = all.at_once(ask).await;
        println!("{what}: {begun} transactions, told {told:?}");
        assert!(
            told.iter().all(|status| (400..500).contains(status)),
            "{told:?}"
        );
        assert!((1..AT_ONCE / 2).contains(&begun), "{what}: {begun}");
    }
}

/// With its secret, whatever an app asks about someone waits in a line of the app. So it cannot keep them
/// out of the app of another organization, whose requests wait in its own. Without a secret anyone can
/// ask in its name, and what they ask with somebody's token is that person's.
#[tokio::test]
async fn an_app_with_a_secret_waits_in_its_own_line() {
    let all = Everything::start().await;
    let (they, fixture) = (&all.they, &all.fixture);
    let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
    let offline = "UPDATE oidc_connections SET offline_access = true";
    fixture.database.run(offline).await;
    let ask = async |asked: Asked| {
        let answer = all.routes.call(asked).await.unwrap();
        let status = answer.status().as_u16();
        let said = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        let said: Value = serde_json::from_slice(&said).unwrap_or_default();
        (status, said)
    };
    let with_secret = format!(
        "client_id={}&client_secret={}",
        they.app, all.right.app_secret
    );
    let public = they.as_public();
    let (person, a, b) = (fixture.shared.as_uuid(), &fixture.a, &fixture.b);
    for (side, app, own, other) in [
        (a, &with_secret, a.app.as_uuid(), person),
        (b, &public, person, b.app.as_uuid()),
    ] {
        let code = side.shared.code;
        let taken = store
            .take_code(side.app, side.organization, code, now)
            .await;
        let Ok(CodeTaken::Taken(code)) = taken else {
            panic!("the code of the fixture works");
        };
        let first = RandomToken::new(TokenKind::Refresh).unwrap();
        let given = store.give_refresh_token(&code.sign_in, *first.hash().as_bytes(), now);
        assert_eq!(given.await, Ok(true));
        let refresh = |token: &str| {
            let body = format!("grant_type=refresh_token&refresh_token={token}&{app}");
            they.sends_as_an_app("/oauth/token", body)
        };
        let (status, said) = ask(refresh(first.expose())).await;
        assert_eq!(status, 200, "{said}");
        let held = |name: &str| said[name].as_str().unwrap().to_owned();
        let (access, next) = (held("access_token"), held("refresh_token"));
        let about = |path, token: &str| they.sends_as_an_app(path, format!("token={token}&{app}"));
        let asks = || {
            let bearer = format!("Bearer {access}");
            let bearer = [("authorization", bearer.as_str())];
            let mut asks = vec![they.asks("GET", "/oauth/userinfo", &bearer, String::new())];
            // Only an app with a secret may ask about a token.
            if side.app == a.app {
                asks.extend([&access, &next].map(|token| about("/oauth/introspect", token)));
            }
            asks.push(refresh(&next));
            asks.push(about("/oauth/revoke", &access));
            asks
        };
        let line = hold_line(store, own).await;
        let mut waits = JoinSet::new();
        for asked in asks() {
            let answer = all.routes.call(asked);
            waits.spawn(async move { answer.await.unwrap().status().as_u16() });
        }
        let told = waits.join_all().await;
        assert!(told.iter().all(|status| *status == 503), "{told:?}");
        drop(line);
        let _line = hold_line(store, other).await;
        for asked in asks() {
            let (status, said) = ask(asked).await;
            assert!(status == 200 && said["active"] != false, "{status} {said}");
        }
    }
}

/// A refresh uses the token up first, and then finds out whether the person may still come in. If it
/// waited again for that, behind all others who use the app, it could be cut in between.
#[tokio::test]
async fn a_refresh_is_answered_in_the_turn_in_which_it_used_the_token() {
    let all = Everything::start().await;
    let (they, a) = (&all.they, &all.fixture.a);
    let (store, now) = (&all.fixture.store, OffsetDateTime::now_utc());
    let offline = "UPDATE oidc_connections SET offline_access = true";
    all.fixture.database.run(offline).await;
    let code = store.take_code(a.app, a.organization, a.member.code, now);
    let Ok(CodeTaken::Taken(code)) = code.await else {
        panic!("the code of the fixture works");
    };
    let first = RandomToken::new(TokenKind::Refresh).unwrap();
    let given = store.give_refresh_token(&code.sign_in, *first.hash().as_bytes(), now);
    assert_eq!(given.await, Ok(true));
    let body = format!(
        "grant_type=refresh_token&refresh_token={}&client_id={}&client_secret={}",
        first.expose(),
        they.app,
        all.right.app_secret
    );
    let line = a.app.as_uuid();
    let held = hold_line(store, line).await;
    let answer = tokio::spawn(all.routes.call(they.sends_as_an_app("/oauth/token", body)));
    until_waiting(store, line, 1).await;
    // More than there are turns, and none of them ever gives it back.
    let mut others = JoinSet::new();
    for _ in 0..20 {
        let store = store.clone();
        others.spawn(async move {
            let _turn = turn_in(&store, line).await;
            std::future::pending::<()>().await;
        });
    }
    until_waiting(store, line, 21).await;
    drop(held);
    assert_eq!(answer.await.unwrap().unwrap().status(), 200);
}

/// A stranger at the same address, or everybody behind a proxy that nobody named, uses up all there is.
/// What works then is still let in, and what does not is told what to do.
#[tokio::test]
async fn a_right_secret_is_never_held_back() {
    let all = Everything::start().await;
    let (right, they) = (&all.right, &all.they);
    use_up(&all.fixture.store, they.from).await;
    let ask = async |asked: Asked| {
        let answer = all.routes.call(asked).await.unwrap();
        let (status, waits) = (
            answer.status().as_u16(),
            answer.headers().contains_key("retry-after"),
        );
        let said = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        (status, waits, String::from_utf8(said.to_vec()).unwrap())
    };
    let app =
        |secret: &str| they.exchanges(&format!("client_id={}&client_secret={secret}", they.app));
    let agent = |key: &str| {
        let key = format!("Bearer {key}");
        they.asks(
            "GET",
            "/api/v1/me",
            &[("authorization", &key)],
            String::new(),
        )
    };
    let proxy = |key: &str| they.through_a_proxy("/front-check/caddy", &they.host, key);
    for _ in 0..20 {
        // The secret was right, and the code is not.
        let (status, _, said) = ask(app(&right.app_secret)).await;
        assert!(
            status == 400 && said.contains("invalid_grant"),
            "{status} {said}"
        );
        let (status, _, said) = ask(agent(&right.key)).await;
        assert_eq!(status, 200, "{said}");
        // The proxy was right, and its visitor has not signed in.
        assert_eq!(ask(proxy(&they.proxy_key)).await.0, 401);
    }
    type Wrong<'a> = &'a dyn Fn() -> Asked;
    let wrong: [(Wrong, &str); 3] = [
        (
            &|| app(&token(TokenKind::AppSecret)),
            "The right ones work at once",
        ),
        (
            &|| agent(&token(TokenKind::Key)),
            "Send a key that works, which is let in at once",
        ),
        (&|| proxy(&token(TokenKind::ProxyKey)), ""),
    ];
    for (asked, tells) in wrong {
        let mut told = (0, false, String::new());
        // There is one more each second, which can have come in between.
        for _ in 0..20 {
            use_up(&all.fixture.store, they.from).await;
            told = ask(asked()).await;
            if told.0 == 429 {
                break;
            }
        }
        let (status, waits, said) = told;
        assert!(
            status == 429 && waits && said.contains(tells),
            "{status} {said}"
        );
    }
}
