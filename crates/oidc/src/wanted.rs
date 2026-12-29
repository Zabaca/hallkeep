//! What an app asks for when it sends someone to sign in. Nothing here looks at who they are.

use hallkeep_core::{ClaimsAsked, ConnectedApp, OrganizationId, RequestFault};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::{Duration, OffsetDateTime};

use crate::claims::{self, ACR_VALUES, OFFLINE, SCOPES, with_scopes};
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
    // Ours: the id that the claim `organization` says, of the one that the app is to be opened through.
    "organization",
    // These are for whoever draws the pages. A passkey needs neither.
    "login_hint",
    "acr_values",
    "claims",
    "request",
    "request_uri",
    "registration",
];

/// What `prompt` can say.
pub const PROMPTS: [&str; 5] = ["none", "login", "consent", "select_account", "create"];

/// What other login servers have, and an app may send because of that. What is wrong with a request is
/// written down in these words and ours, and in no others.
pub mod elsewhere {
    pub const SCOPES: &[&str] = &[
        "openid",
        "profile",
        "email",
        "groups",
        "roles",
        "offline_access",
        "address",
        "phone",
        "offline",
        "read",
        "write",
        "api",
        "user",
        "user:email",
        "read:user",
        "all",
        "default",
    ];
    pub const RESPONSE_TYPES: &[&str] = &["code", "token", "id_token", "none"];
    pub const RESPONSE_MODES: &[&str] = &[
        "query",
        "fragment",
        "form_post",
        "web_message",
        "jwt",
        "query.jwt",
        "fragment.jwt",
        "form_post.jwt",
    ];
    pub const PROMPTS: &[&str] = &["none", "login", "consent", "select_account", "create"];
    pub const METHODS: &[&str] = &["S256", "plain", "SHA256", "SHA-256", "none"];
    pub const ACR_VALUES: &[&str] = &[
        "phr", "phrh", "mfa", "sfa", "0", "1", "2", "3", "silver", "gold",
    ];
    pub const GRANTS: &[&str] = &[
        "authorization_code",
        "refresh_token",
        "client_credentials",
        "password",
        "implicit",
        "urn:ietf:params:oauth:grant-type:device_code",
        "urn:ietf:params:oauth:grant-type:jwt-bearer",
        "urn:ietf:params:oauth:grant-type:saml2-bearer",
        "urn:ietf:params:oauth:grant-type:token-exchange",
    ];
    pub const CLAIMS: &[&str] = &[
        "iss",
        "sub",
        "aud",
        "exp",
        "iat",
        "auth_time",
        "nonce",
        "acr",
        "amr",
        "at_hash",
        "azp",
        "sid",
        "name",
        "given_name",
        "family_name",
        "middle_name",
        "nickname",
        "preferred_username",
        "profile",
        "picture",
        "website",
        "email",
        "email_verified",
        "gender",
        "birthdate",
        "zoneinfo",
        "locale",
        "phone_number",
        "phone_number_verified",
        "address",
        "updated_at",
        "groups",
        "roles",
        "organization",
    ];
}

/// The length of a hash in base64.
const CHALLENGE: usize = 43;

/// How many bytes one parameter may have, and all of them together. That is more than apps send, and
/// anyone can have a request kept for an hour.
pub const LONGEST_VALUE: usize = 2 * 1024;
const LONGEST_IN_ALL: usize = 4 * 1024;
/// The hint is an ID token of ours, which can name many groups. It is looked at once and not kept,
/// so it does not count with the others.
pub const HINT: &str = "id_token_hint";
const LONGEST_HINT: usize = 8 * 1024;

/// What was understood of a request. It is kept as it is while the person signs in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The person wants to sign up, and is led to that first.
    #[serde(default)]
    pub signs_up: bool,
    /// In seconds.
    pub max_age: Option<u32>,
    /// An ID token of the person it has to be, until it is known whom it names.
    #[serde(skip)]
    pub hint: Option<String>,
    /// The person it has to be, by the id the app knows them by. When there are several, it has to be
    /// each of them.
    pub meant: Vec<String>,
    /// The person has to have signed in in one of these ways, by the names that `acr` has. Any will do
    /// when it is empty.
    pub ways: Vec<String>,
    /// The organization that the app is to be opened through, by the app's own word. That it names one opens
    /// nothing: the decision is asked about that one alone.
    pub organization: Option<OrganizationId>,
}

impl Wanted {
    pub fn read(sent: &Parameters, app: &ConnectedApp) -> Result<Self, Wrong> {
        sent.whole()?;
        short_enough(sent)?;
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
                .sent_words(other, elsewhere::RESPONSE_TYPES)
                .allowed(["code"]));
            }
        }
        if let Some(other) = sent.get("response_mode").filter(|mode| *mode != "query") {
            return Err(Wrong::new(
                RequestFault::NotSupported,
                "invalid_request",
                "Hallkeep answers in the query of the redirect address. Send response_mode=query, or leave it out.",
            )
            .sent_words(other, elsewhere::RESPONSE_MODES)
            .allowed(["query"]));
        }
        let asked = |scope: &&str| {
            let mut sent = sent.get("scope").unwrap_or_default().split(' ');
            sent.any(|sent| sent == *scope)
        };
        let scopes: Vec<String> = SCOPES
            .into_iter()
            .filter(asked)
            // An app that is not set to have a refresh token gets none, and reads that in the scopes
            // it was given.
            .filter(|scope| *scope != OFFLINE || app.offline_access)
            .map(str::to_owned)
            .collect();
        if !asked(&"openid") {
            return Err(Wrong::new(
                RequestFault::Scope,
                "invalid_scope",
                "The scope openid is missing. Send at least scope=openid.",
            )
            .sent_words(sent.get("scope").unwrap_or_default(), elsewhere::SCOPES)
            .allowed(SCOPES));
        }
        let Prompt {
            quietly,
            again,
            signs_up,
        } = prompt(sent)?;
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
        mean_something(&claims)?;
        let wanted = Self {
            claims: claims::asked(&scopes, &claims),
            scopes,
            nonce: sent.get("nonce").map(str::to_owned),
            challenge: challenge(sent)?,
            quietly,
            again,
            signs_up,
            max_age: max_age.transpose()?,
            hint: sent.get(HINT).map(str::to_owned),
            meant: meant(&claims)?,
            ways: ways(&claims)?,
            organization: organization(sent)?,
        };
        wanted.fits(app)?;
        Ok(wanted)
    }

    /// What depends on how the app is set, which can change while the person signs in (refusal R5).
    pub fn fits(&self, app: &ConnectedApp) -> Result<(), Wrong> {
        if self.challenge.is_none() && (app.pkce_required || app.secret.is_none()) {
            return Err(pkce_missing());
        }
        Ok(())
    }

    /// The claims for each place, as the app is set to read them.
    pub fn claims_for(&self, app: &ConnectedApp) -> ClaimsAsked {
        let mut claims = self.claims.clone();
        if app.groups_in_id_token {
            claims.id_token = with_scopes(claims.id_token, &self.scopes, &["groups", "roles"]);
        }
        if app.profile_in_id_token {
            claims.id_token = with_scopes(claims.id_token, &self.scopes, &["profile", "email"]);
        }
        claims
    }

    /// What is wrong when the person signed in in another way than the app insists on.
    pub fn another_way(&self) -> Wrong {
        let detail = "The parameter claims insists on an acr that this sign-in does not have. Hallkeep gives phr for a passkey, mfa for two steps and sfa for one.";
        let error = "unmet_authentication_requirements";
        Wrong::new(RequestFault::WayOfSignIn, error, detail)
            .sent_words(&self.ways.join(" "), elsewhere::ACR_VALUES)
            .allowed(ACR_VALUES)
    }

    /// Whether the app takes this way of signing in, by its name in `acr`.
    pub fn takes_way(&self, way: Option<&str>) -> bool {
        self.ways.is_empty() || self.ways.iter().any(|one| Some(one.as_str()) == way)
    }

    /// Whether the app cares when they signed in.
    pub fn is_about_when(&self) -> bool {
        self.again || self.max_age.is_some()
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
            || !self.again
                && self
                    .max_age
                    .is_none_or(|longest| now - at <= Duration::seconds(longest.into()))
    }
}

fn short_enough(sent: &Parameters) -> Result<(), Wrong> {
    let mut in_all = 0;
    for (name, length) in sent.lengths() {
        let longest = if name == HINT {
            LONGEST_HINT
        } else {
            in_all += length;
            LONGEST_VALUE
        };
        if length > longest {
            let detail = format!(
                "The parameter {name} has {length} bytes, and Hallkeep takes {longest}. Send a shorter one."
            );
            return Err(Wrong::unreadable(detail)
                .sent(&format!("{name} of {length} bytes"))
                .allowed([format!("{longest} bytes")]));
        }
    }
    if in_all > LONGEST_IN_ALL {
        let detail = format!(
            "The parameters have {in_all} bytes together, and Hallkeep takes {LONGEST_IN_ALL}. Send less, such as a shorter state."
        );
        return Err(Wrong::unreadable(detail)
            .sent(&format!("{in_all} bytes together"))
            .allowed([format!("{LONGEST_IN_ALL} bytes")]));
    }
    Ok(())
}

/// Whether the parameter `claims` has the form that the standard gives it. An app that writes
/// `"essential": "true"` insists on something, and would never hear that nobody understood.
fn mean_something(claims: &Value) -> Result<(), Wrong> {
    for place in ["id_token", "userinfo"] {
        let asked = match claims.get(place) {
            None | Some(Value::Null) => continue,
            Some(Value::Object(asked)) => asked,
            Some(_) => {
                let detail = format!(
                    "The parameter claims has an {place} that is no JSON object. Send an object with the names of the claims in it."
                );
                return Err(Wrong::unreadable(detail).sent(place));
            }
        };
        for (name, how) in asked {
            let fits = match how {
                Value::Null => true,
                Value::Object(how) => {
                    how.get("essential").is_none_or(Value::is_boolean)
                        && how.get("values").is_none_or(Value::is_array)
                }
                _ => false,
            };
            if !fits {
                // What an app sent is not said back to it, but for the names that we have as well.
                let known = claims::ALL.into_iter().find(|known| known == name);
                let detail = format!(
                    "The parameter claims asks for {} in a way that means nothing. Send null, or an object with essential as true or false, value, or a list in values.",
                    known.unwrap_or("a claim")
                );
                return Err(Wrong::unreadable(detail).sent_words(name, elsewhere::CLAIMS));
            }
        }
    }
    Ok(())
}

/// Whom the app means by the claim `sub`. It would be signed in as someone else if that were passed
/// over, so what cannot be read is refused (OpenID Connect Core, 5.5.1).
fn meant(claims: &Value) -> Result<Vec<String>, Wrong> {
    let mut meant = Vec::new();
    for place in ["id_token", "userinfo"] {
        let asked = claims.get(place).and_then(|place| place.get("sub"));
        match asked {
            None | Some(Value::Null) => {}
            Some(Value::Object(asked)) if !asked.contains_key("values") => {
                match asked.get("value") {
                    None => {}
                    Some(Value::String(subject)) => meant.push(subject.clone()),
                    Some(_) => return Err(wrong_claim("sub")),
                }
            }
            Some(_) => return Err(wrong_claim("sub")),
        }
    }
    Ok(meant)
}

/// The ways of signing in that the app insists on (OpenID Connect Core, 5.5.1.1). When it does not
/// insist, it reads in the ID token which it was.
fn ways(claims: &Value) -> Result<Vec<String>, Wrong> {
    let Some(asked) = claims.pointer("/id_token/acr") else {
        return Ok(Vec::new());
    };
    if asked.get("essential") != Some(&Value::Bool(true)) {
        return Ok(Vec::new());
    }
    let ways = match (asked.get("value"), asked.get("values")) {
        (None, None) => return Ok(Vec::new()),
        (Some(one), None) => std::slice::from_ref(one),
        (None, Some(Value::Array(several))) if !several.is_empty() => several,
        _ => return Err(wrong_claim("acr")),
    };
    let text = |way: &Value| way.as_str().map(str::to_owned);
    let ways: Option<Vec<_>> = ways.iter().map(text).collect();
    ways.ok_or_else(|| wrong_claim("acr"))
}

fn wrong_claim(name: &str) -> Wrong {
    let detail = match name {
        "sub" => {
            "The parameter claims asks for a sub that is not one id. Send it as text, in value."
        }
        _ => {
            "The parameter claims insists on an acr and does not say which. Send text in value, or a list of texts in values."
        }
    };
    Wrong::unreadable(detail).sent(name)
}

const SEND_PKCE: &str = "Send code_challenge with code_challenge_method=S256.";

fn pkce_missing() -> Wrong {
    Wrong::new(
        RequestFault::PkceMissing,
        "invalid_request",
        format!("This app has to use PKCE. {SEND_PKCE}"),
    )
}

/// As in [`Wanted`].
struct Prompt {
    quietly: bool,
    again: bool,
    signs_up: bool,
}

/// Someone who is to choose who they are does so by signing in. A company's own apps need no consent, so
/// nobody is asked for it.
fn prompt(sent: &Parameters) -> Result<Prompt, Wrong> {
    let prompts = sent.get("prompt").unwrap_or_default().split(' ');
    let prompts: Vec<&str> = prompts.filter(|one| !one.is_empty()).collect();
    let has = |one: &str| prompts.contains(&one);
    // An app that asks for something else would take it that the person was asked.
    if let Some(other) = prompts.iter().find(|one| !PROMPTS.contains(one)) {
        return Err(Wrong::unreadable(
            "The parameter prompt has a value that Hallkeep does not know. Send none, login, consent, select_account or create.",
        )
        .sent_words(other, elsewhere::PROMPTS)
        .allowed(PROMPTS));
    }
    if has("none") && prompts.len() > 1 {
        return Err(Wrong::unreadable(
            "The parameter prompt says none and something else. Send one or the other.",
        ));
    }
    // The standard advises against the two together, and what an app would mean by it is anybody's guess.
    if has("create") && prompts.len() > 1 {
        return Err(Wrong::unreadable(
            "The parameter prompt says create and something else. Send create alone for somebody who signs up.",
        ));
    }
    Ok(Prompt {
        quietly: has("none"),
        again: has("login") || has("select_account"),
        signs_up: has("create"),
    })
}

fn organization(sent: &Parameters) -> Result<Option<OrganizationId>, Wrong> {
    let sent = sent.get("organization").map(|sent| {
        sent.parse().map_err(|_| {
            let detail = "The parameter organization is no id. Send the id that the claim organization says, or leave it out.";
            Wrong::unreadable(detail).sent("organization")
        })
    });
    sent.transpose()
}

/// Refusal R5: plain is no protection, and is what a method that is left out means.
fn challenge(sent: &Parameters) -> Result<Option<String>, Wrong> {
    let method = sent.get("code_challenge_method");
    let Some(challenge) = sent.get("code_challenge") else {
        // A method and nothing to go with it is a mistake in any app.
        return method.map_or(Ok(None), |_| Err(pkce_missing()));
    };
    let is_hash = challenge.len() == CHALLENGE
        && challenge
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if method != Some("S256") || !is_hash {
        return Err(Wrong::new(
            RequestFault::PkceMethod,
            "invalid_request",
            format!("Hallkeep takes PKCE only with the method S256. {SEND_PKCE}"),
        )
        .sent_words(method.unwrap_or("plain"), elsewhere::METHODS)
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
            logout_addresses: Vec::new(),
            groups_in_id_token: false,
            profile_in_id_token: false,
            offline_access: false,
        }
    }

    fn read(sent: &str) -> Result<Wanted, Wrong> {
        Wanted::read(
            &Parameters::read(sent.as_bytes(), PARAMETERS),
            &app(true, true),
        )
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
        // Only for an app that is set to have it, and that asks.
        let set = ConnectedApp {
            offline_access: true,
            ..app(true, true)
        };
        for (scope, given) in [
            ("openid+offline_access", &["openid", "offline_access"][..]),
            ("openid", &["openid"]),
        ] {
            let sent = GOOD.replace("scope=openid", &format!("scope={scope}"));
            let sent = Parameters::read(sent.as_bytes(), PARAMETERS);
            assert_eq!(Wanted::read(&sent, &set).unwrap().scopes, given);
        }
        assert_eq!(with("nonce", "a%20b").unwrap().nonce.unwrap(), "a b");
        assert!(with("response_mode", "query").is_ok());
        let longest = with("max_age", "4294967295").unwrap().max_age;
        assert_eq!(longest, Some(4_294_967_295));
    }

    /// Whom and which way of signing in an app insists on is either understood or refused, and never
    /// passed over.
    #[test]
    fn what_an_app_insists_on_is_understood_or_refused() {
        let none: &[&str] = &[];
        for (claims, meant, ways) in [
            (r#"{"id_token":{"sub":{"value":"a"}}}"#, &["a"][..], none),
            (
                r#"{"id_token":{"sub":{"value":"a"}},"userinfo":{"sub":{"value":"b"}}}"#,
                &["a", "b"],
                none,
            ),
            (r#"{"id_token":{"sub":null,"acr":null}}"#, none, none),
            (r#"{"id_token":{"sub":{"essential":true}}}"#, none, none),
            (
                r#"{"id_token":{"acr":{"essential":true,"value":"phr"}}}"#,
                none,
                &["phr"],
            ),
            (
                r#"{"id_token":{"acr":{"essential":true,"values":["a","mfa"]}}}"#,
                none,
                &["a", "mfa"],
            ),
            // It only would like to have it.
            (r#"{"id_token":{"acr":{"values":["a"]}}}"#, none, none),
            (r#"{"id_token":{"acr":{"essential":true}}}"#, none, none),
        ] {
            let wanted = with("claims", claims).unwrap();
            assert_eq!(
                (&wanted.meant[..], &wanted.ways[..]),
                (&owned(meant)[..], &owned(ways)[..])
            );
        }
        for claims in [
            r#"{"id_token":{"sub":{"value":7}}}"#,
            r#"{"id_token":{"sub":{"value":null}}}"#,
            r#"{"id_token":{"sub":{"values":["a"]}}}"#,
            r#"{"id_token":{"sub":{"value":"a","values":["a"]}}}"#,
            r#"{"id_token":{"sub":"a"}}"#,
            r#"{"userinfo":{"sub":{"value":7}}}"#,
            r#"{"id_token":{"acr":{"essential":true,"value":7}}}"#,
            r#"{"id_token":{"acr":{"essential":true,"values":"phr"}}}"#,
            r#"{"id_token":{"acr":{"essential":true,"values":[]}}}"#,
            r#"{"id_token":{"acr":{"essential":true,"values":["phr",7]}}}"#,
            r#"{"id_token":{"acr":{"essential":true,"value":"phr","values":["phr"]}}}"#,
            r#"{"id_token":{"acr":{"essential":"true","value":"phr"}}}"#,
            r#"{"id_token":{"acr":{"essential":1,"value":"phr"}}}"#,
            r#"{"id_token":{"acr":{"essential":null,"value":"phr"}}}"#,
            r#"{"id_token":{"acr":["phr"]}}"#,
            r#"{"id_token":{"acr":true}}"#,
            r#"{"id_token":{"acr":{"values":"phr"}}}"#,
        ] {
            let wrong = with("claims", claims).unwrap_err();
            let of = if claims.contains("acr") { "acr" } else { "sub" };
            assert!(wrong.detail.contains(of), "{claims}: {}", wrong.detail);
            assert_eq!(wrong.error, "invalid_request", "{claims}");
        }
        for claims in [
            r#"{"id_token":[]}"#,
            r#"{"id_token":["acr"]}"#,
            r#"{"id_token":"acr"}"#,
            r#"{"userinfo":true}"#,
            r#"{"userinfo":{"email":"yes"}}"#,
            r#"{"userinfo":{"email":{"essential":"false"}}}"#,
        ] {
            let wrong = with("claims", claims).unwrap_err();
            assert_eq!(wrong.error, "invalid_request", "{claims}");
        }
        // The name of a claim that we do not have is the app's own text, and not for an answer.
        let wrong = with("claims", r#"{"userinfo":{"a\"b":1}}"#).unwrap_err();
        assert!(
            wrong.detail.contains("asks for a claim in"),
            "{}",
            wrong.detail
        );
        assert!(with("claims", r#"{"userinfo":{"a\"b":null},"other":1}"#).is_ok());
        let insists = Wanted {
            ways: owned(&["phr", "mfa"]),
            ..Wanted::default()
        };
        assert!(insists.takes_way(Some("mfa")) && !insists.takes_way(Some("sfa")));
        assert!(!insists.takes_way(None) && Wanted::default().takes_way(None));
    }

    fn owned(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    /// What is too long is refused by its limit, which the app is told. Bytes count and not letters.
    #[test]
    fn a_request_has_limits_that_the_app_is_told() {
        let long = |length: usize| "a".repeat(length);
        assert!(with("state", &long(2048)).is_ok());
        assert!(with("id_token_hint", &long(8192)).is_ok());
        for (name, value, limit) in [
            ("state", long(2049), "2048"),
            ("nonce", "ä".repeat(1025), "2048"),
            ("login_hint", long(2049), "2048"),
            ("id_token_hint", long(8193), "8192"),
        ] {
            let wrong = with(name, &value).unwrap_err();
            assert_eq!(wrong.error, "invalid_request");
            assert!(wrong.detail.contains(name) && wrong.detail.contains(limit));
        }
        // All together, without the hint. `GOOD` has 57 bytes in its four values.
        let both = |nonce: usize| {
            let (hint, state, nonce) = (long(8192), long(2048), long(nonce));
            read(&format!(
                "{GOOD}&id_token_hint={hint}&state={state}&nonce={nonce}"
            ))
        };
        assert!(both(4096 - 57 - 2048).is_ok());
        let wrong = both(4096 - 57 - 2047).unwrap_err();
        assert!(wrong.detail.contains("4096"), "{}", wrong.detail);
    }

    /// What we take ourselves is never told as unknown.
    #[test]
    fn whatever_is_ours_is_known() {
        for (ours, known) in [
            (&SCOPES[..], elsewhere::SCOPES),
            (&PROMPTS, elsewhere::PROMPTS),
            (&ACR_VALUES, elsewhere::ACR_VALUES),
            (&crate::token::GRANTS, elsewhere::GRANTS),
            (&claims::ALL, elsewhere::CLAIMS),
        ] {
            for one in ours {
                assert!(known.contains(one), "{one}");
            }
        }
    }

    /// Whichever parameter it is in, and whatever else is wrong.
    #[test]
    fn nothing_that_an_app_made_up_is_written_down() {
        let secret = "s3cr3t-HUSH";
        let claims = [
            format!(r#"{{"id_token":{{"{secret}":1}}}}"#),
            format!(r#"{{"{secret}":1,"id_token":7}}"#),
            format!(r#"{{"id_token":{{"sub":["{secret}"]}}}}"#),
            format!(r#"{{"id_token":{{"acr":{{"essential":true,"value":"{secret}"}}}}}}"#),
        ];
        let mut refused = 0;
        let all = PARAMETERS.iter().map(|name| (*name, secret.to_owned()));
        for (name, value) in all.chain(claims.map(|claims| ("claims", claims))) {
            let value: String = url::form_urlencoded::byte_serialize(value.as_bytes()).collect();
            let wrong = with(name, &value).map(|wanted| wanted.another_way());
            let wrong = match wrong {
                Err(wrong) => {
                    refused += 1;
                    wrong
                }
                Ok(another_way) => another_way,
            };
            let event = wrong.event(None, hallkeep_core::AskedAt::SignIn, true);
            let written = serde_json::to_string(&event).unwrap();
            assert!(!written.contains("HUSH"), "{name}: {written}");
        }
        assert_eq!(refused, 15);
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
            ("organization", "northwind", "invalid_request"),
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
        let without = Parameters::read(b"response_type=code&scope=openid", PARAMETERS);
        for (secret, required, allowed) in [
            (true, false, true),
            (true, true, false),
            (false, false, false),
            (false, true, false),
        ] {
            let read = Wanted::read(&without, &app(secret, required));
            assert_eq!(read.is_ok(), allowed, "{secret} {required}");
        }
        let half = b"response_type=code&scope=openid&code_challenge_method=S256";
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
            max_age: Some(10),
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
            max_age: Some(u32::MAX),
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
            ("+login++consent", false, true),
            ("create", false, false),
        ] {
            let wanted = with("prompt", prompt).unwrap();
            assert_eq!((wanted.quietly, wanted.again), (quietly, again), "{prompt}");
            assert_eq!(wanted.signs_up, prompt == "create", "{prompt}");
        }
        for unknown in [
            "other",
            "Login",
            "login+other",
            "none+other",
            "create+login",
            "none+create",
            "create+create",
            "login,consent",
        ] {
            let wrong = with("prompt", unknown).unwrap_err();
            assert_eq!(wrong.error, "invalid_request", "{unknown}");
            assert!(wrong.detail.contains("prompt"), "{unknown}");
        }
    }
}
