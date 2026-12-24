//! What an app asks for when it sends someone to sign in. Nothing here looks at who they are.

use hallkeep_core::{ClaimsAsked, ConnectedApp, RequestFault};
use serde_json::Value;
use time::{Duration, OffsetDateTime};

use crate::claims::{self, SCOPES};
use crate::parameters::Parameters;
use crate::problem::Wrong;

/// The parameters of an authorization request.
pub const PARAMETERS: &[&str] = &[
    "client_id",
    "redirect_uri",
    "response_type",
    "response_mode",
    "scope",
    "state",
    "nonce",
    "code_challenge",
    "code_challenge_method",
    "prompt",
    "max_age",
    "id_token_hint",
    // These are for whoever draws the pages. A passkey needs neither.
    "login_hint",
    "acr_values",
    "claims",
    "request",
    "request_uri",
    "registration",
];

/// The length of a hash in base64.
const CHALLENGE: usize = 43;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Those of [`SCOPES`] that were asked for.
    pub scopes: Vec<String>,
    pub claims: ClaimsAsked,
    pub nonce: Option<String>,
    pub challenge: Option<String>,
    /// Nothing may be shown to the person.
    pub quietly: bool,
    /// The person has to sign in, also when they are signed in.
    pub again: bool,
    pub max_age: Option<Duration>,
    /// An ID token of the person it has to be.
    pub hint: Option<String>,
    /// The person it has to be, by the id the app knows them by.
    pub subject: Option<String>,
}

impl Wanted {
    pub fn read(sent: &Parameters, app: &ConnectedApp) -> Result<Self, Wrong> {
        if let Some(name) = sent.faulty() {
            return Err(Wrong::unreadable(format!(
                "The parameter {name} was sent twice, or with characters in it that cannot be seen. Send it once."
            )));
        }
        for (name, error) in [
            ("request", "request_not_supported"),
            ("request_uri", "request_uri_not_supported"),
            ("registration", "registration_not_supported"),
        ] {
            if sent.get(name).is_some() {
                let detail = format!(
                    "Hallkeep does not take the parameter {name}. Send each parameter by itself."
                );
                return Err(Wrong::new(RequestFault::NotSupported, error, detail).sent(name));
            }
        }
        match sent.get("response_type") {
            Some("code") => {}
            None => {
                return Err(Wrong::unreadable(
                    "The parameter response_type is missing. Send response_type=code.",
                ));
            }
            Some(other) => {
                return Err(Wrong::new(
                    RequestFault::NotSupported,
                    "unsupported_response_type",
                    "Hallkeep only gives a code. Send response_type=code.",
                )
                .sent(other)
                .allowed(["code"]));
            }
        }
        if let Some(other) = sent.get("response_mode").filter(|mode| *mode != "query") {
            return Err(Wrong::new(
                RequestFault::NotSupported,
                "invalid_request",
                "Hallkeep answers in the query of the redirect address. Send response_mode=query, or leave it out.",
            )
            .sent(other)
            .allowed(["query"]));
        }
        let asked = |scope: &&str| {
            let mut sent = sent.get("scope").unwrap_or_default().split(' ');
            sent.any(|sent| sent == *scope)
        };
        let scopes: Vec<String> = SCOPES
            .into_iter()
            .filter(asked)
            .map(str::to_owned)
            .collect();
        if !asked(&"openid") {
            return Err(Wrong::new(
                RequestFault::Scope,
                "invalid_scope",
                "The scope openid is missing. Send at least scope=openid.",
            )
            .sent(sent.get("scope").unwrap_or_default())
            .allowed(SCOPES));
        }
        let (quietly, again) = prompt(sent)?;
        let max_age = sent.get("max_age").map(|sent| {
            sent.parse::<u32>().map_err(|_| {
                Wrong::unreadable("The parameter max_age has to be a whole number of seconds.")
            })
        });
        let claims = match sent.get("claims") {
            None => Value::Null,
            Some(sent) => serde_json::from_str(sent)
                .ok()
                .filter(Value::is_object)
                .ok_or_else(|| {
                    Wrong::unreadable("The parameter claims has to be a JSON object.")
                })?,
        };
        let subject = claims
            .pointer("/id_token/sub/value")
            .and_then(Value::as_str);
        Ok(Self {
            claims: claims::asked(&scopes, &claims),
            scopes,
            nonce: sent.get("nonce").map(str::to_owned),
            challenge: challenge(sent, app.pkce_required || app.secret.is_none())?,
            quietly,
            again,
            max_age: max_age
                .transpose()?
                .map(|seconds| Duration::seconds(seconds.into())),
            hint: sent.get("id_token_hint").map(str::to_owned),
            subject: subject.map(str::to_owned),
        })
    }

    /// Whether a sign-in at `at` is recent enough. `asked_at` is when the app asked, if the person was
    /// sent to sign in since: whoever did that has done all that can be asked of them.
    pub fn takes(
        &self,
        at: OffsetDateTime,
        asked_at: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) -> bool {
        asked_at.is_some_and(|asked_at| at >= asked_at)
            || !self.again && self.max_age.is_none_or(|longest| now - at <= longest)
    }
}

/// Whether nothing may be shown, and whether the person has to sign in again. Someone who is to
/// choose who they are does so by signing in. A company's own apps need no consent, so nobody is
/// asked for it.
fn prompt(sent: &Parameters) -> Result<(bool, bool), Wrong> {
    let prompts: Vec<&str> = sent.get("prompt").unwrap_or_default().split(' ').collect();
    let has = |one: &str| prompts.contains(&one);
    if has("none") && prompts.len() > 1 {
        return Err(Wrong::unreadable(
            "The parameter prompt says none and something else. Send one or the other.",
        ));
    }
    Ok((has("none"), has("login") || has("select_account")))
}

/// Refusal R5: plain is no protection, and is what a method that is left out means.
fn challenge(sent: &Parameters, required: bool) -> Result<Option<String>, Wrong> {
    const SEND: &str = "Send code_challenge with code_challenge_method=S256.";
    let method = sent.get("code_challenge_method");
    let Some(challenge) = sent.get("code_challenge") else {
        if required || method.is_some() {
            return Err(Wrong::new(
                RequestFault::PkceMissing,
                "invalid_request",
                format!("This app has to use PKCE. {SEND}"),
            ));
        }
        return Ok(None);
    };
    let is_hash = challenge.len() == CHALLENGE
        && challenge
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if method != Some("S256") || !is_hash {
        return Err(Wrong::new(
            RequestFault::PkceMethod,
            "invalid_request",
            format!("Hallkeep takes PKCE only with the method S256. {SEND}"),
        )
        .sent(method.unwrap_or("plain"))
        .allowed(["S256"]));
    }
    Ok(Some(challenge.to_owned()))
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{AppId, Mention, OrganizationId};

    use super::*;

    const GOOD: &str = "response_type=code&scope=openid&code_challenge_method=S256&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

    fn app(secret: bool, pkce_required: bool) -> ConnectedApp {
        ConnectedApp {
            app: Mention {
                id: AppId::new(),
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            owner: OrganizationId::new(),
            client_id: "wiki".to_owned(),
            secret: secret.then_some([0; 32]),
            pkce_required,
            redirect_addresses: Vec::new(),
            groups_in_id_token: false,
        }
    }

    fn read(sent: &str) -> Result<Wanted, Wrong> {
        Wanted::read(&Parameters::read(sent, PARAMETERS), &app(true, true))
    }

    /// `GOOD` with one parameter in place of the one it has.
    fn with(name: &str, value: &str) -> Result<Wanted, Wrong> {
        let mut parts: Vec<_> = GOOD.split('&').map(str::to_owned).collect();
        parts.retain(|part| !part.starts_with(&format!("{name}=")));
        parts.push(format!("{name}={value}"));
        read(&parts.join("&"))
    }

    #[test]
    fn a_good_request_is_read() {
        let wanted = read(GOOD).unwrap();
        assert_eq!(wanted.scopes, ["openid"]);
        assert!(!wanted.quietly && !wanted.again && wanted.max_age.is_none());
        assert!(wanted.challenge.is_some() && wanted.nonce.is_none());
        let scopes = with("scope", "email+openid+offline_access+email").unwrap();
        assert_eq!(scopes.scopes, ["openid", "email"]);
        assert_eq!(scopes.claims.userinfo, ["email", "email_verified"]);
        assert_eq!(with("nonce", "a%20b").unwrap().nonce.unwrap(), "a b");
        assert!(with("response_mode", "query").is_ok());
        let longest = with("max_age", "4294967295").unwrap().max_age;
        assert_eq!(longest, Some(Duration::seconds(4_294_967_295)));
        let subject = with("claims", "{\"id_token\":{\"sub\":{\"value\":\"a\"}}}").unwrap();
        assert_eq!(subject.subject.as_deref(), Some("a"));
    }

    #[test]
    fn a_request_with_one_thing_wrong_is_refused() {
        for (name, value, error) in [
            ("response_type", "", "invalid_request"),
            ("response_type", "token", "unsupported_response_type"),
            (
                "response_type",
                "code+id_token",
                "unsupported_response_type",
            ),
            ("response_mode", "fragment", "invalid_request"),
            ("scope", "", "invalid_scope"),
            ("scope", "profile+openid2", "invalid_scope"),
            ("prompt", "none+login", "invalid_request"),
            ("max_age", "-1", "invalid_request"),
            ("max_age", "4294967296", "invalid_request"),
            ("claims", "[]", "invalid_request"),
            ("claims", "{", "invalid_request"),
            ("state", "%00", "invalid_request"),
            ("request", "e30", "request_not_supported"),
            (
                "request_uri",
                "https://a.example.com",
                "request_uri_not_supported",
            ),
            ("registration", "{}", "registration_not_supported"),
            ("code_challenge", "", "invalid_request"),
            ("code_challenge", "short", "invalid_request"),
            ("code_challenge_method", "", "invalid_request"),
            ("code_challenge_method", "plain", "invalid_request"),
            ("code_challenge_method", "s256", "invalid_request"),
        ] {
            let wrong = with(name, value).unwrap_err();
            assert_eq!(wrong.error, error, "{name}={value}");
        }
        assert!(read(&format!("{GOOD}&scope=openid")).is_err());
    }

    /// Refusal R5.
    #[test]
    fn pkce_is_left_out_only_by_an_app_with_a_secret_that_is_set_so() {
        let without = Parameters::read("response_type=code&scope=openid", PARAMETERS);
        for (secret, required, allowed) in [
            (true, false, true),
            (true, true, false),
            (false, false, false),
            (false, true, false),
        ] {
            let read = Wanted::read(&without, &app(secret, required));
            assert_eq!(read.is_ok(), allowed, "{secret} {required}");
        }
        // A method and nothing to go with it is a mistake in any app.
        let half = "response_type=code&scope=openid&code_challenge_method=S256";
        let half = Parameters::read(half, PARAMETERS);
        assert!(Wanted::read(&half, &app(true, false)).is_err());
    }

    #[test]
    fn a_sign_in_is_recent_enough_or_was_made_for_this() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::DAY;
        let ago = |seconds| now - Duration::seconds(seconds);
        let any = Wanted::default();
        assert!(any.takes(ago(1000), None, now));
        let recent = Wanted {
            max_age: Some(Duration::seconds(10)),
            ..Wanted::default()
        };
        assert!(recent.takes(ago(10), None, now));
        assert!(!recent.takes(ago(11), None, now));
        assert!(recent.takes(ago(11), Some(ago(11)), now));
        assert!(!recent.takes(ago(12), Some(ago(11)), now));
        let again = Wanted {
            again: true,
            ..Wanted::default()
        };
        assert!(!again.takes(now, None, now));
        assert!(!again.takes(ago(12), Some(ago(11)), now));
        assert!(again.takes(ago(11), Some(ago(11)), now));
        // The edge of the calendar.
        let end = time::macros::datetime!(9999-12-31 23:59:59 UTC);
        let longest = Wanted {
            max_age: Some(Duration::seconds(i64::from(u32::MAX))),
            ..Wanted::default()
        };
        assert!(!longest.takes(OffsetDateTime::UNIX_EPOCH, None, end));
    }

    #[test]
    fn what_a_person_is_asked_follows_the_prompt() {
        for (prompt, quietly, again) in [
            ("none", true, false),
            ("login", false, true),
            ("select_account", false, true),
            ("consent", false, false),
            ("consent+login", false, true),
            ("other", false, false),
        ] {
            let wanted = with("prompt", prompt).unwrap();
            assert_eq!((wanted.quietly, wanted.again), (quietly, again), "{prompt}");
        }
    }
}
