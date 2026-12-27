//! The other login server. What it says is JSON that a test can change before it is asked, and it signs with
//! `aws-lc-rs` itself, so that nothing of what checks a token has made it.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::hmac;
use aws_lc_rs::io::Positive;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair as RsaKey, KeySize};
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_FIXED_SIGNING, ECDSA_P384_SHA384_FIXED_SIGNING, EcdsaKeyPair, KeyPair,
    RSA_PKCS1_SHA256, RSA_PKCS1_SHA512, RSA_PSS_SHA256, RsaEncoding,
};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hallkeep_outside::{
    Answer, Asked, Begun, Browser, Fault, Kind, Login, Method, NotSent, Request, Returned, Said,
    Secret, Sends, Server,
};
use serde_json::{Value, json};
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use url::{Url, form_urlencoded};
use zeroize::Zeroizing;

pub const NOW: OffsetDateTime = datetime!(2026-12-27 12:00 UTC);
pub const ISSUER: &str = "https://login.example.com/of/northwind";
pub const US: &str = "hallkeep-at-northwind";
pub const OUR_SECRET: &str = "a+secret/with:odd%letters";
pub const RETURNS_TO: &str = "https://id.example.org/outside/northwind/back";
pub static BROWSER: LazyLock<Browser> = LazyLock::new(|| Browser::of("a cookie").unwrap());

pub static THEIRS: LazyLock<RsaKey> = LazyLock::new(|| RsaKey::generate(KeySize::Rsa2048).unwrap());
pub static A_STRANGERS: LazyLock<RsaKey> =
    LazyLock::new(|| RsaKey::generate(KeySize::Rsa2048).unwrap());
pub static OF_A_CURVE: LazyLock<EcdsaKeyPair> =
    LazyLock::new(|| EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap());
pub static OF_ANOTHER_CURVE: LazyLock<EcdsaKeyPair> =
    LazyLock::new(|| EcdsaKeyPair::generate(&ECDSA_P384_SHA384_FIXED_SIGNING).unwrap());

pub fn in_base64(bytes: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// An RSA key as a server shows it.
pub fn shown(key: &RsaKey, id: &str) -> Value {
    let key = key.public_key();
    let part = |part: Positive<'_>| in_base64(part.big_endian_without_leading_zero());
    json!({
        "kty": "RSA", "use": "sig", "alg": "RS256", "kid": id,
        "n": part(key.modulus()), "e": part(key.exponent()),
    })
}

pub fn shown_of_a_curve(key: &EcdsaKeyPair, curve: &str, id: &str) -> Value {
    // 4, and then the two halves.
    let point = &key.public_key().as_ref()[1..];
    let (x, y) = point.split_at(point.len() / 2);
    json!({ "kty": "EC", "crv": curve, "kid": id, "x": in_base64(x), "y": in_base64(y) })
}

/// How a token is signed.
pub enum Signs {
    With(&'static LazyLock<RsaKey>, &'static dyn RsaEncoding),
    OfACurve(&'static LazyLock<EcdsaKeyPair>),
    /// With a secret that everybody has.
    WithASecret(Vec<u8>),
    Not,
}

impl Signs {
    pub const RS256: Self = Self::With(&THEIRS, &RSA_PKCS1_SHA256);
    pub const RS512: Self = Self::With(&THEIRS, &RSA_PKCS1_SHA512);
    pub const PS256: Self = Self::With(&THEIRS, &RSA_PSS_SHA256);
    pub const BY_A_STRANGER: Self = Self::With(&A_STRANGERS, &RSA_PKCS1_SHA256);

    fn sign(&self, message: &[u8]) -> Vec<u8> {
        let random = SystemRandom::new();
        match self {
            Self::With(key, how) => {
                let mut signed = vec![0; key.public_modulus_len()];
                key.sign(*how, &random, message, &mut signed).unwrap();
                signed
            }
            Self::OfACurve(key) => key.sign(&random, message).unwrap().as_ref().to_vec(),
            Self::WithASecret(secret) => {
                let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
                hmac::sign(&key, message).as_ref().to_vec()
            }
            Self::Not => Vec::new(),
        }
    }
}

pub struct Asks {
    pub method: Method,
    pub address: Url,
    pub authorization: Option<String>,
    pub form: HashMap<String, String>,
}

pub struct Fake {
    pub document: Value,
    pub keys: Value,
    pub header: Value,
    /// `NONCE` and `HALF` in it stand for what belongs there.
    pub claims: Value,
    /// Instead of the claims, for what JSON of a program cannot be.
    pub claims_written: Option<String>,
    pub signs: Signs,
    /// What it does with a token before it gives it away.
    pub alters: fn(String) -> String,
    /// The answer to the code. `ID_TOKEN` in it stands for the token.
    pub exchanged: (u16, Value),
    pub userinfo: (u16, Value),
    /// What is answered at an address, whatever else is said here.
    pub instead: HashMap<&'static str, Result<(u16, String), NotSent>>,
    /// What it does with the query that it sends a browser back with.
    pub sends_back: fn(&mut Vec<(String, String)>),
    pub began: Mutex<HashMap<String, String>>,
    pub asked: Mutex<Vec<Asks>>,
}

impl Fake {
    pub fn honest() -> Self {
        let at = |path: &str| format!("https://login.example.com/{path}");
        Self {
            document: json!({
                "issuer": ISSUER,
                "authorization_endpoint": at("authorize?tenant=7"),
                "token_endpoint": at("token"),
                "userinfo_endpoint": at("userinfo"),
                "jwks_uri": at("keys"),
                "response_types_supported": ["code", "id_token"],
                "id_token_signing_alg_values_supported": ["RS256", "HS256", "PS256", "ES256"],
                "code_challenge_methods_supported": ["plain", "S256"],
                "authorization_response_iss_parameter_supported": true,
            }),
            keys: json!({ "keys": [shown(&THEIRS, "first")] }),
            header: json!({ "alg": "RS256", "typ": "JWT", "kid": "first" }),
            claims: json!({
                "iss": ISSUER,
                "sub": "Robin-0042",
                "aud": US,
                "nonce": "NONCE",
                "at_hash": "HALF",
                "iat": NOW.unix_timestamp(),
                "exp": NOW.unix_timestamp() + 300,
                "auth_time": NOW.unix_timestamp() - 3600,
                "name": "Robin Vega",
                "email": "robin@example.com",
                "email_verified": true,
            }),
            claims_written: None,
            signs: Signs::RS256,
            alters: |token| token,
            exchanged: (
                200,
                json!({ "access_token": "their-token", "token_type": "Bearer", "id_token": "ID_TOKEN" }),
            ),
            userinfo: (
                200,
                json!({ "sub": "Robin-0042", "name": "Robin of userinfo", "email": "robin@elsewhere.example" }),
            ),
            instead: HashMap::new(),
            sends_back: |_| (),
            began: Mutex::default(),
            asked: Mutex::default(),
        }
    }

    /// Says less in its token than it could, as a strict server does.
    pub fn strict() -> Self {
        let mut strict = Self::honest();
        for name in ["name", "email", "email_verified"] {
            strict.claims.as_object_mut().unwrap().remove(name);
        }
        strict
    }

    pub fn login() -> Login {
        Self::login_with(Kind::OpenId {
            issuer: ISSUER.to_owned(),
            only: None,
        })
    }

    pub fn login_with(kind: Kind) -> Login {
        let returns_to = Url::parse(RETURNS_TO).unwrap();
        Login::new(kind, US, Secret::new(OUR_SECRET), returns_to).unwrap()
    }

    fn token(&self) -> String {
        let began = self.began.lock().unwrap();
        let written = self.claims_written.clone();
        let half = digest(&SHA256, b"their-token");
        let claims = written
            .unwrap_or_else(|| self.claims.to_string())
            .replace("NONCE", began.get("nonce").map_or("", |nonce| nonce))
            .replace("HALF", &in_base64(&half.as_ref()[..16]));
        let signed = format!(
            "{}.{}",
            in_base64(self.header.to_string()),
            in_base64(claims)
        );
        let signature = in_base64(self.signs.sign(signed.as_bytes()));
        (self.alters)(format!("{signed}.{signature}"))
    }

    /// Holds a code against what the browser was sent with, as an honest server does.
    fn exchange(&self, asks: &Asks) -> (u16, Value) {
        let began = self.began.lock().unwrap();
        let sent = |name: &str| asks.form.get(name).map_or("", |value| value);
        let challenge = in_base64(digest(&SHA256, sent("code_verifier").as_bytes()));
        let us = "Basic ".to_owned()
            + &STANDARD.encode(format!("{US}:a%2Bsecret%2Fwith%3Aodd%25letters"));
        let in_form = (sent("client_id"), sent("client_secret"));
        let is_us = asks.authorization.as_ref() == Some(&us) && in_form == ("", "")
            || asks.authorization.is_none() && in_form == (US, OUR_SECRET);
        let fits = asks.method == Method::Post
            && sent("grant_type") == "authorization_code"
            && sent("code") == "a code/of+theirs"
            && sent("redirect_uri") == RETURNS_TO
            && began.get("code_challenge") == Some(&challenge);
        match (is_us, fits) {
            (false, _) => (401, json!({ "error": "invalid_client" })),
            (_, false) => (400, json!({ "error": "invalid_grant" })),
            _ => self.exchanged.clone(),
        }
    }

    fn answer(&self, asks: &Asks) -> Result<(u16, String), NotSent> {
        let address = asks.address.as_str();
        if let Some(instead) = self.instead.get(address) {
            return instead.clone();
        }
        let person = asks.authorization.as_deref() == Some("Bearer their-token");
        let open = asks.authorization.is_none();
        let (status, said) = match address {
            "https://login.example.com/of/northwind/.well-known/openid-configuration" if open => {
                (200, self.document.clone())
            }
            "https://login.example.com/keys" if open => (200, self.keys.clone()),
            "https://login.example.com/userinfo" if person => self.userinfo.clone(),
            "https://login.example.com/token" | "https://github.com/login/oauth/access_token" => {
                self.exchange(asks)
            }
            _ => panic!("nobody should ask {address}"),
        };
        Ok((status, said.to_string().replace("ID_TOKEN", &self.token())))
    }

    /// Where its requests went, by path.
    pub fn was_asked(&self) -> Vec<String> {
        let asked = self.asked.lock().unwrap();
        asked
            .iter()
            .map(|asks| asks.address.path().to_owned())
            .collect()
    }

    /// A browser goes there from us, and the person signs in.
    pub async fn sets_off(&self, login: &Login, asked: Asked) -> Result<Trip, Fault> {
        let server = login.look_up(self, NOW).await?;
        self.goes(login, server, asked)
    }

    pub fn goes(&self, login: &Login, server: Server, asked: Asked) -> Result<Trip, Fault> {
        let (address, begun) = login.begin(&server, asked, *BROWSER, NOW)?;
        let sent: HashMap<String, String> = address.query_pairs().into_owned().collect();
        assert_eq!(sent.len(), address.query_pairs().count(), "each once");
        let mut brings = vec![
            ("code".to_owned(), "a code/of+theirs".to_owned()),
            ("state".to_owned(), sent["state"].clone()),
            ("session_state".to_owned(), "of no use to us".to_owned()),
        ];
        if server.told().names_itself {
            brings.push(("iss".to_owned(), login.issuer().to_owned()));
        }
        (self.sends_back)(&mut brings);
        *self.began.lock().unwrap() = sent;
        Ok(Trip {
            address,
            begun,
            brings,
            server,
        })
    }

    pub async fn signs_in(&self, login: &Login, asked: Asked) -> Result<Said, Fault> {
        let mut trip = self.sets_off(login, asked).await?;
        let returned = Returned::read(&trip.query())?;
        assert_eq!(returned.by(), trip.begun.by());
        // It was kept and read again.
        let begun = Begun::read(&trip.begun.text()?)?;
        let back = begun.back(returned, login, &trip.server, *BROWSER, NOW)?;
        back.finish(self, &mut trip.server, NOW).await
    }
}

/// Somebody on their way back.
pub struct Trip {
    pub address: Url,
    pub begun: Begun,
    pub brings: Vec<(String, String)>,
    pub server: Server,
}

impl Trip {
    pub fn query(&self) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.extend_pairs(&self.brings).finish()
    }
}

impl Sends for Fake {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let form = request.form.as_ref().map(|form| {
            form_urlencoded::parse(form.as_bytes())
                .into_owned()
                .collect()
        });
        let asks = Asks {
            method: request.method,
            address: request.address.clone(),
            authorization: request.authorization().map(|value| value.to_string()),
            form: form.unwrap_or_default(),
        };
        let answer = self.answer(&asks);
        self.asked.lock().unwrap().push(asks);
        let (status, body) = answer?;
        Ok(Answer {
            status,
            body: Zeroizing::new(body.into_bytes()),
        })
    }
}

pub fn seconds(at: OffsetDateTime) -> i64 {
    at.unix_timestamp()
}

pub fn ago(minutes: i64) -> i64 {
    seconds(NOW - Duration::minutes(minutes))
}
