//! A sign-in that is under way at an outside login: the browser goes there and comes back.

use std::fmt;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_keys::code_challenge;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use url::{Url, form_urlencoded};
use zeroize::Zeroizing;

use crate::{Asked, Fault, Kind, Login, Server};

/// How long somebody has to come back. GitHub's codes last as long.
pub const BEGUN_COUNTS_FOR: Duration = Duration::minutes(10);

/// How far the clocks of that server and ours may be apart.
pub const CLOCKS_APART: Duration = Duration::minutes(1);

/// The longest that is read of what a browser brings back.
pub const LONGEST_RETURN: usize = 8 * 1024;

/// Which browser it is: the SHA-256 of a cookie that only it has.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Browser([u8; 32]);

impl Browser {
    /// By what is in its cookie. **Without a cookie it is no browser that began anything,** or all that show
    /// none would be the same one. Before somebody is sent off, such a browser gets a cookie.
    pub fn of(cookie: &str) -> Result<Self, Fault> {
        if cookie.is_empty() {
            return Err(Fault::AnotherBrowser);
        }
        Ok(Self(hashed(cookie)))
    }
}

impl fmt::Debug for Browser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Browser")
    }
}

/// What a sign-in that began is found by when the browser comes back: the SHA-256 of its `state`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Found(pub [u8; 32]);

impl Found {
    fn by(state: &str) -> Self {
        Self(hashed(state))
    }
}

fn hashed(text: &str) -> [u8; 32] {
    let mut hash = [0; 32];
    // SHA-256 has as many.
    let made = digest(&SHA256, text.as_bytes());
    for (to, from) in hash.iter_mut().zip(made.as_ref()) {
        *to = *from;
    }
    hash
}

/// 256 random bits as text, which is also the shape that PKCE asks of its verifier.
fn random() -> Result<Zeroizing<String>, Fault> {
    let mut bytes = Zeroizing::new([0; 32]);
    rand::fill(bytes.as_mut_slice()).map_err(|_| Fault::Library)?;
    Ok(Zeroizing::new(URL_SAFE_NO_PAD.encode(bytes.as_slice())))
}

/// What is kept from the moment that a browser is sent off until it is back. It is kept under [`Begun::by`]
/// and sealed, since the nonce and the PKCE verifier are in it, and **taken out as it is looked up**, so that
/// it counts once, whatever comes of it.
///
/// It holds what the browser was sent with: the issuer, our id there and the return address. A login that is
/// set up otherwise by the time that somebody comes back does not go on with it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Begun {
    by: Found,
    #[serde(with = "time::serde::timestamp")]
    pub(crate) at: OffsetDateTime,
    issuer: String,
    client_id: String,
    returns_to: Url,
    browser: Browser,
    pub(crate) nonce: Zeroizing<String>,
    pub(crate) verifier: Zeroizing<String>,
    pub(crate) asked: Asked,
}

impl Begun {
    pub fn by(&self) -> Found {
        self.by
    }

    /// All of it, for whoever seals and keeps it.
    pub fn text(&self) -> Result<Zeroizing<String>, Fault> {
        let text = serde_json::to_string(self).map_err(|_| Fault::Library)?;
        Ok(Zeroizing::new(text))
    }

    /// What [`Begun::text`] gave.
    pub fn read(text: &str) -> Result<Self, Fault> {
        serde_json::from_str(text).map_err(|_| Fault::Over)
    }

    pub fn is_over(&self, now: OffsetDateTime) -> bool {
        !(-CLOCKS_APART..BEGUN_COUNTS_FOR).contains(&(now - self.at))
    }

    /// Holds what a browser brought back against what it was sent off with. `login` is the one whose return
    /// address it came to, `server` what is known of that one, and `browser` the one that is there now.
    pub fn back<'a>(
        self,
        returned: Returned,
        login: &'a Login,
        server: &Server,
        browser: Browser,
        now: OffsetDateTime,
    ) -> Result<Back<'a>, Fault> {
        if returned.by != self.by || self.is_over(now) {
            return Err(Fault::Over);
        }
        if browser != self.browser {
            return Err(Fault::AnotherBrowser);
        }
        let is_the_same = self.issuer == login.issuer()
            && self.client_id == login.client_id
            && self.returns_to == login.returns_to;
        if !is_the_same {
            return Err(Fault::Over);
        }
        server.is_of(login)?;
        // Before the error is believed too, which another server could have sent.
        match &returned.issuer {
            Some(named) if !login.is_issuer(named) => return Err(Fault::AnotherName),
            None if server.names_itself => return Err(Fault::AnotherName),
            _ => {}
        }
        Ok(Back {
            login,
            begun: self,
            code: returned.brought?,
        })
    }
}

impl fmt::Debug for Begun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Begun")
    }
}

impl Login {
    /// The address to send the browser to, and what to keep until it is back.
    pub fn begin(
        &self,
        server: &Server,
        asked: Asked,
        browser: Browser,
        now: OffsetDateTime,
    ) -> Result<(Url, Begun), Fault> {
        server.is_of(self)?;
        if server.is_stale(now) {
            return Err(Fault::OldServer);
        }
        if !asked.can_be_answered(&self.kind) {
            return Err(Fault::CannotSay);
        }
        let [state, nonce, verifier] = [random()?, random()?, random()?];
        let mut address = server.authorization.clone();
        {
            let mut query = address.query_pairs_mut();
            let is_github = self.kind == Kind::GitHub;
            query
                .append_pair("response_type", "code")
                .append_pair("client_id", &self.client_id)
                .append_pair("redirect_uri", self.returns_to.as_str())
                .append_pair("state", &state)
                .append_pair("code_challenge", &code_challenge(&verifier))
                .append_pair("code_challenge_method", "S256");
            if is_github {
                query.append_pair("scope", "user:email");
            } else {
                query
                    .append_pair("scope", "openid profile email")
                    .append_pair("nonce", &nonce);
            }
            if let Kind::Google { .. } = self.kind
                && let Some(only) = &self.only
            {
                // It only saves them a wrong choice. What counts is the claim that comes back.
                query.append_pair("hd", &only.is);
            }
            // The two mean the same for zero, and not every server heeds both.
            let is_anew = asked.no_longer_ago == Some(Duration::ZERO);
            let prompt = match (is_anew, asked.choose) {
                (true, true) => Some("login select_account"),
                (true, false) => Some("login"),
                (false, true) => Some("select_account"),
                (false, false) => None,
            };
            if let Some(prompt) = prompt {
                query.append_pair("prompt", prompt);
            }
            if let Some(ago) = asked.no_longer_ago {
                query.append_pair("max_age", &ago.whole_seconds().to_string());
            }
            if !asked.in_one_of.is_empty() {
                query.append_pair("acr_values", &asked.in_one_of.join(" "));
            }
        }
        let begun = Begun {
            by: Found::by(&state),
            at: now,
            issuer: self.issuer().to_owned(),
            client_id: self.client_id.clone(),
            returns_to: self.returns_to.clone(),
            browser,
            nonce,
            verifier,
            asked,
        };
        Ok((address, begun))
    }
}

/// What a browser brought back, read and not yet believed. Its `state` says what it is to be held against.
pub struct Returned {
    by: Found,
    issuer: Option<String>,
    brought: Result<Zeroizing<String>, Fault>,
}

impl Returned {
    /// Reads the query of the address that somebody came back to, without its `?`.
    pub fn read(query: &str) -> Result<Self, Fault> {
        if query.len() > LONGEST_RETURN {
            return Err(Fault::TooMuch);
        }
        // Each once, or two who read it could read different things. What else there is, is passed over.
        let one = |name: &str| {
            let mut all = form_urlencoded::parse(query.as_bytes());
            let mut named = all.by_ref().filter(|(is, _)| is == name);
            match (named.next(), named.next()) {
                (one, None) => Ok(one.map(|(_, value)| value.into_owned())),
                (_, Some(_)) => Err(Fault::Unreadable),
            }
        };
        let state = Zeroizing::new(one("state")?.ok_or(Fault::Over)?);
        let brought = match (one("code")?, one("error")?) {
            (Some(code), None) if !code.is_empty() => Ok(Zeroizing::new(code)),
            (None, Some(error)) => Err(refused(&error)),
            _ => return Err(Fault::Unreadable),
        };
        Ok(Self {
            by: Found::by(&state),
            issuer: one("iss")?,
            brought,
        })
    }

    pub fn by(&self) -> Found {
        self.by
    }
}

/// Why they sent somebody back without a code (RFC 6749, 4.1.2.1, and GitHub's pages).
fn refused(error: &str) -> Fault {
    match error {
        "access_denied" => Fault::NotAgreed,
        "temporarily_unavailable" | "server_error" => Fault::NoAnswer,
        "unauthorized_client" | "application_suspended" => Fault::ClientRefused,
        "redirect_uri_mismatch" => Fault::ReturnAddressRefused,
        _ => Fault::TheyRefused,
    }
}

impl fmt::Debug for Returned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Returned")
    }
}

/// Somebody came back in the browser that began it, from the server that they were sent to, with a code.
/// Only that makes one, and [`Back::finish`] uses it up.
pub struct Back<'a> {
    pub(crate) login: &'a Login,
    pub(crate) begun: Begun,
    pub(crate) code: Zeroizing<String>,
}

impl fmt::Debug for Back<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Back from {}", self.login.issuer())
    }
}
