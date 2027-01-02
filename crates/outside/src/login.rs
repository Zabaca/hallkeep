//! An outside login as it is set up, and what its server says of itself.

use std::fmt;

use hallkeep_core::{OnlyIf, OutsideKind};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use url::Url;

use crate::json::Object;
use crate::said::claimed;
use crate::sending::{self, ShownBy};
use crate::signature::{self, Key, NotSigned};
use crate::{Fault, Method, NotFound, Request, Secret, Sends};

/// How long what a server says of itself is used before it is asked again. A key that it no longer shows
/// stops counting here by then.
pub const SERVER_COUNTS_FOR: Duration = Duration::hours(1);

/// More keys than this are not read. The largest servers show fewer than ten.
pub const MOST_KEYS: usize = 100;
/// Letters of each text that a key is shown by. The longest that can sign here, of 8,192 bits, has 1,366.
pub(crate) const LONGEST_OF_A_KEY: usize = 1400;

/// The longest that an address, a client id, a secret, or a value in a login's settings is.
pub const LONGEST_SETTING: usize = 2048;

/// Which server it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Any that speaks OpenID Connect, by its issuer, letter for letter as its own document has it.
    OpenId {
        issuer: String,
        only: Option<OnlyWith>,
    },
    Google {
        /// With one, only the accounts that Google itself manages for this domain (`hd`). Without one,
        /// everybody who has a Google account: an address says nothing about whose account it is.
        only_domain: Option<String>,
    },
    /// GitHub's own steps. Its published pages have no ID token, so its word is what its API answers to the
    /// token of whoever signs in.
    GitHub,
}

impl Kind {
    /// As an admin set it up. What an organization cannot keep is none: a condition at GitHub. None for a server that
    /// speaks SAML, which is asked in another way than this crate's.
    pub fn of(kind: &OutsideKind, only: Option<&OnlyIf>) -> Option<Self> {
        Some(match kind {
            OutsideKind::OpenId { issuer } => Self::OpenId {
                issuer: issuer.clone(),
                only: only.map(|only| OnlyWith {
                    claim: only.claim.clone(),
                    is: only.is.clone(),
                }),
            },
            OutsideKind::Google => Self::Google {
                only_domain: only.map(|only| only.is.clone()),
            },
            OutsideKind::GitHub => Self::GitHub,
            OutsideKind::Saml(_) => return None,
        })
    }
}

/// A claim that the signed token must have, with this text and nothing else, or nobody is signed in. It is
/// for a server that has more people than the organization, as `hd` is at Google.
///
/// **It has to be one that only the admin of that server sets,** which Hallkeep cannot know of every claim.
/// Refused are those that the standard gives to the person, who writes them there themselves, and those that
/// speak of the token or of the sign-in, which everybody's has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlyWith {
    pub claim: String,
    pub is: String,
}

/// The claims of the person (OpenID Connect Core, 5.1), and those of a token or a sign-in (2 and 3.3.2.11 there,
/// RFC 7519, RFC 9068, and `ver` at Microsoft).
const EVERYBODYS: [&str; 40] = [
    "acr",
    "address",
    "amr",
    "at_hash",
    "aud",
    "auth_time",
    "azp",
    "birthdate",
    "c_hash",
    "client_id",
    "email",
    "email_verified",
    "exp",
    "family_name",
    "gender",
    "given_name",
    "iat",
    "iss",
    "jti",
    "locale",
    "middle_name",
    "name",
    "nbf",
    "nickname",
    "nonce",
    "phone_number",
    "phone_number_verified",
    "picture",
    "preferred_username",
    "profile",
    "s_hash",
    "scope",
    "sid",
    "sub",
    "token_type",
    "typ",
    "updated_at",
    "ver",
    "website",
    "zoneinfo",
];

/// The tenant that all private accounts of Microsoft's are in. Its document names it like that of a company.
const EVERY_PRIVATE_ACCOUNT: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

/// Whether this is an address of Microsoft's for people of every company, or of none. The documents of the
/// first two name an issuer that nobody has, and the third one's leads to [`EVERY_PRIVATE_ACCOUNT`].
fn is_shared(issuer: &Url) -> bool {
    let path = issuer.path().to_ascii_lowercase();
    let first = path.split('/').find(|part| !part.is_empty());
    let is_microsofts = issuer.host_str() == Some("login.microsoftonline.com");
    path.contains(EVERY_PRIVATE_ACCOUNT)
        || is_microsofts && matches!(first, Some("common" | "organizations" | "consumers"))
}

/// An outside login that is set up. It is made by [`Login::new`] alone, so what is in it was judged.
///
/// **Its return address is its own.** Two logins never share one: a server that does not say who it is when
/// it sends somebody back (`iss`, RFC 9207) is told from another by where they arrive (RFC 9700, 4.4).
#[derive(Clone)]
pub struct Login {
    pub(crate) kind: Kind,
    pub(crate) client_id: String,
    pub(crate) secret: Secret,
    pub(crate) returns_to: Url,
    pub(crate) only: Option<OnlyWith>,
}

const GOOGLE: &str = "https://accounts.google.com";
pub(crate) const GITHUB: &str = "https://github.com/login/oauth";

/// What Hallkeep writes into the address that it sends a browser to, or that would change what comes of it.
const OURS_TO_SAY: [&str; 17] = [
    "acr_values",
    "claims",
    "client_id",
    "code_challenge",
    "code_challenge_method",
    "id_token_hint",
    "login_hint",
    "max_age",
    "nonce",
    "prompt",
    "redirect_uri",
    "registration",
    "request",
    "request_uri",
    "response_mode",
    "response_type",
    "scope",
];

/// Without anything in it that somebody who reads it does not see.
fn is_plain(text: &str) -> bool {
    (1..=LONGEST_SETTING).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_graphic())
}

/// An address that Hallkeep asks, or sends a browser to.
fn address(text: &str) -> Option<Url> {
    let address = Url::parse(text).ok().filter(|_| is_plain(text))?;
    let names_nobody = address.username().is_empty() && address.password().is_none();
    let fits = address.scheme() == "https"
        && address.has_host()
        && names_nobody
        && address.fragment().is_none();
    fits.then_some(address)
}

impl Login {
    /// `returns_to` is an address of ours, made from the installation's own issuer, that no other login has.
    pub fn new(
        kind: Kind,
        client_id: &str,
        secret: Secret,
        returns_to: Url,
    ) -> Result<Self, Fault> {
        let only = match &kind {
            Kind::OpenId { issuer, only } => {
                // Its host is shown to people as it is written, and a browser reads some ways to write one as another.
                let is_small = issuer.starts_with("https://");
                let written = issuer.split_once("://");
                let written = written.and_then(|(_, at)| at.split(['/', ':']).next());
                let read = address(issuer).filter(|read| read.query().is_none());
                let read = read.ok_or(Fault::UnfitIssuer)?;
                if is_shared(&read) {
                    return Err(Fault::SharedAddress);
                }
                if !is_small || read.host_str() != written {
                    let is_it =
                        |host: &str| written.is_some_and(|at| at.eq_ignore_ascii_case(host));
                    return Err(match read.host_str() {
                        Some(host) if is_it(host) => Fault::HostInCapitals,
                        _ => Fault::UnfitIssuer,
                    });
                }
                // Theirs are other steps, and who somebody is there would be known in two ways.
                if [GOOGLE, GITHUB].contains(&issuer.trim_end_matches('/')) {
                    return Err(Fault::KnownByName);
                }
                only.clone()
            }
            Kind::Google { only_domain } => only_domain.as_ref().map(|domain| OnlyWith {
                claim: "hd".to_owned(),
                is: domain.to_ascii_lowercase(),
            }),
            Kind::GitHub => None,
        };
        let unfit = |only: &OnlyWith| {
            let is = &only.is;
            !is_plain(&only.claim)
                || EVERYBODYS.contains(&only.claim.as_str())
                || !(1..=LONGEST_SETTING).contains(&is.len())
                || is.chars().any(char::is_control)
        };
        if only.as_ref().is_some_and(unfit) {
            return Err(Fault::UnfitClaim);
        }
        if !is_plain(client_id) || !secret.fits() {
            return Err(Fault::UnfitClient);
        }
        Ok(Self {
            kind,
            client_id: client_id.to_owned(),
            secret,
            returns_to,
            only,
        })
    }

    /// What it says who somebody is under, always the same for one login. Google writes its own in two ways.
    /// GitHub's pages name none, so it is the one that its server names in a document that those pages do not
    /// mention. **Whether the `sub` of that server's ID tokens is the number that GitHub's API gives is not
    /// known,** and nothing may rest on it: to change over is a decision, with a test against the real one.
    pub fn issuer(&self) -> &str {
        match &self.kind {
            Kind::OpenId { issuer, .. } => issuer,
            Kind::Google { .. } => GOOGLE,
            Kind::GitHub => GITHUB,
        }
    }

    /// Whether that server means itself by this.
    pub(crate) fn is_issuer(&self, named: &str) -> bool {
        let is_google = matches!(self.kind, Kind::Google { .. });
        named == self.issuer() || (is_google && named == "accounts.google.com")
    }

    pub fn kind(&self) -> &Kind {
        &self.kind
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    pub fn returns_to(&self) -> &Url {
        &self.returns_to
    }

    /// Asks the server what it says of itself, and for its keys. GitHub is not asked: where it is and what it
    /// does is in its published pages.
    pub async fn look_up(
        &self,
        sends: &impl Sends,
        now: OffsetDateTime,
    ) -> Result<Server, NotFound> {
        if self.kind == Kind::GitHub {
            return Ok(Server::github(now)?);
        }
        let issuer = self.issuer();
        let at = issuer.strip_suffix('/').unwrap_or(issuer);
        let at = address(&format!("{at}/.well-known/openid-configuration"));
        let request = open_to_all(at.ok_or(Fault::UnfitIssuer)?);
        let answer = sending::ask(sends, request).await?;
        let document = match answer.status {
            200 => Object::read(&answer.body).ok_or(Fault::NotOpenId)?,
            _ if answer.is_their_fault() => return Err(Fault::NoAnswer.into()),
            _ => return Err(Fault::NotOpenId.into()),
        };
        let read = Server::read(&document, issuer, now);
        let mut server = read.map_err(|fault| NotFound {
            fault,
            names: (fault == Fault::AnotherIssuer)
                .then(|| document.text("issuer").and_then(claimed))
                .flatten(),
        })?;
        // A server's document is let go before its keys are asked for.
        drop(document);
        drop(answer);
        server.read_keys(sends, now).await?;
        Ok(server)
    }
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Login {}", self.issuer())
    }
}

/// What anybody may read.
fn open_to_all(address: Url) -> Request {
    Request {
        method: Method::Get,
        address,
        shown_by: ShownBy::Nothing,
        accept: "application/json",
        form: None,
    }
}

/// How a token may be signed. This list is ours: a server's own is only held against it, and what a token
/// names is only compared with what is left. A secret that both sides have (`HS256`) and `none` are not in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    Rs256,
    Ps256,
    Es256,
}

/// Where a server takes our secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SecretIn {
    Header,
    Form,
}

/// What a server says of itself: where it is asked, how it signs, and its keys. It was read from the issuer's
/// own address and names that issuer itself.
///
/// It is the same for everybody, so it can be kept between sign-ins, for [`SERVER_COUNTS_FOR`].
#[derive(Clone, Debug)]
pub struct Server {
    pub(crate) issuer: String,
    pub(crate) authorization: Url,
    pub(crate) token: Url,
    /// Where it tells more of a person than its ID token has.
    pub(crate) userinfo: Option<Url>,
    /// Where its keys are. GitHub has none.
    keys_at: Option<Url>,
    keys: Vec<Key>,
    keys_read_at: OffsetDateTime,
    /// Since when it has been asked for keys that were not known, and how often.
    asked_again: Option<(OffsetDateTime, u8)>,
    algorithms: Vec<Algorithm>,
    pub(crate) secret_in: SecretIn,
    pub(crate) names_itself: bool,
    read_at: OffsetDateTime,
}

/// How long to wait before another token that no known key signed has a server asked for its keys again. The first one
/// waits for nothing: Keycloak makes a key when it first signs with it, just after it was looked up.
const ASKED_AGAIN_AFTER: Duration = Duration::minutes(1);
/// How often it is asked before that wait begins. When two people come at once to a Keycloak that has no key yet,
/// it makes two, and the second can come to light only after the first was asked for.
const ASKED_AT_ONCE: u8 = 3;

/// Whether what was read then still counts. From the future is wrong too: a clock was set back.
fn counts(read_at: OffsetDateTime, lasts: Duration, now: OffsetDateTime) -> bool {
    (Duration::ZERO..lasts).contains(&(now - read_at))
}

impl Server {
    fn github(now: OffsetDateTime) -> Result<Self, Fault> {
        let at = |path: &str| address(&format!("{GITHUB}/{path}")).ok_or(Fault::UnfitAddress);
        Ok(Self {
            issuer: GITHUB.to_owned(),
            authorization: at("authorize")?,
            token: at("access_token")?,
            userinfo: None,
            keys_at: None,
            keys: Vec::new(),
            keys_read_at: now,
            asked_again: None,
            algorithms: Vec::new(),
            secret_in: SecretIn::Form,
            names_itself: false,
            read_at: now,
        })
    }

    pub(crate) fn read(
        document: &Object,
        issuer: &str,
        now: OffsetDateTime,
    ) -> Result<Self, Fault> {
        let named = document.text("issuer").ok_or(Fault::NotOpenId)?;
        if named.contains("{tenantid}") {
            return Err(Fault::SharedAddress);
        }
        if named != issuer {
            return Err(Fault::AnotherIssuer);
        }
        let at = |name: &str| match document.get(name) {
            None => Ok(None),
            Some(value) => {
                let read = value.as_str().and_then(address);
                read.map(Some).ok_or(Fault::UnfitAddress)
            }
        };
        let authorization = at("authorization_endpoint")?.ok_or(Fault::CannotDo)?;
        let mut asked = authorization.query_pairs();
        if asked.any(|(name, _)| name == "state" || OURS_TO_SAY.contains(&&*name)) {
            return Err(Fault::UnfitAddress);
        }
        // What is left out has the value that the standard gives it, which is one that will do.
        let can = |name, what| document.lists(name, what).unwrap_or(true);
        let takes = |what| document.lists("token_endpoint_auth_methods_supported", what);
        let secret_in = match (takes("client_secret_basic"), takes("client_secret_post")) {
            (None | Some(true), _) => SecretIn::Header,
            (Some(false), Some(true)) => SecretIn::Form,
            _ => return Err(Fault::CannotDo),
        };
        let signs_with = |ours: &Algorithm| {
            document.lists("id_token_signing_alg_values_supported", ours.as_str()) == Some(true)
        };
        let algorithms: Vec<_> = Algorithm::ALL.into_iter().filter(signs_with).collect();
        let will_do = !algorithms.is_empty()
            && can("response_types_supported", "code")
            && can("response_modes_supported", "query")
            && can("grant_types_supported", "authorization_code")
            && can("code_challenge_methods_supported", "S256")
            && !document.is_true("require_pushed_authorization_requests")
            && !document.is_true("require_signed_request_object");
        if !will_do {
            return Err(Fault::CannotDo);
        }
        Ok(Self {
            issuer: issuer.to_owned(),
            token: at("token_endpoint")?.ok_or(Fault::CannotDo)?,
            userinfo: at("userinfo_endpoint")?,
            keys_at: Some(at("jwks_uri")?.ok_or(Fault::CannotDo)?),
            keys: Vec::new(),
            keys_read_at: now,
            asked_again: None,
            algorithms,
            secret_in,
            names_itself: document.is_true("authorization_response_iss_parameter_supported"),
            read_at: now,
            authorization,
        })
    }

    async fn read_keys(&mut self, sends: &impl Sends, now: OffsetDateTime) -> Result<(), Fault> {
        let Some(at) = self.keys_at.clone() else {
            return Ok(());
        };
        let answer = sending::ask(sends, open_to_all(at)).await?;
        if answer.status != 200 {
            return Err(Fault::NoAnswer);
        }
        let shown = Object::read(&answer.body).ok_or(Fault::Unreadable)?;
        self.keys = signature::keys(&shown, &self.algorithms)?;
        self.keys_read_at = now;
        Ok(())
    }

    /// What a token says that one of this server's keys signed. The server is asked for its keys once more
    /// when these are old, or when none of them signed it and it was not asked too often just now.
    pub(crate) async fn signed(
        &mut self,
        token: &str,
        sends: &impl Sends,
        now: OffsetDateTime,
    ) -> Result<Object, Fault> {
        let are_old = !counts(self.keys_read_at, SERVER_COUNTS_FOR, now);
        if are_old {
            self.read_keys(sends, now).await?;
            self.asked_again = Some((now, 1));
        }
        let mut claims = signature::claims(token, &self.keys);
        let is_unknown = matches!(claims, Err(NotSigned::NoKey));
        let just_now = |(since, _): &(_, u8)| counts(*since, ASKED_AGAIN_AFTER, now);
        let (since, times) = self.asked_again.filter(just_now).unwrap_or((now, 0));
        if is_unknown && !are_old && times < ASKED_AT_ONCE {
            self.asked_again = Some((since, times + 1));
            self.read_keys(sends, now).await?;
            claims = signature::claims(token, &self.keys);
        }
        claims.map_err(|why| match why {
            NotSigned::NoKey | NotSigned::Wrong => Fault::NotSigned,
            NotSigned::Unreadable => Fault::Unreadable,
        })
    }

    /// What is known of one server says nothing of another.
    pub(crate) fn is_of(&self, login: &Login) -> Result<(), Fault> {
        let is_it = self.issuer == login.issuer();
        is_it.then_some(()).ok_or(Fault::AnotherIssuer)
    }

    /// Whether to ask again with [`Login::look_up`] before somebody is sent there, which [`Login::begin`]
    /// insists on.
    pub fn is_stale(&self, now: OffsetDateTime) -> bool {
        !counts(self.read_at, SERVER_COUNTS_FOR, now)
    }

    /// For an admin who tries the login before it is switched on.
    pub fn told(&self) -> Told<'_> {
        Told {
            issuer: &self.issuer,
            authorization: &self.authorization,
            token: &self.token,
            userinfo: self.userinfo.as_ref(),
            algorithms: &self.algorithms,
            names_itself: self.names_itself,
        }
    }
}

/// What there is to show of a [`Server`].
#[derive(Clone, Copy, Debug)]
pub struct Told<'a> {
    pub issuer: &'a str,
    pub authorization: &'a Url,
    pub token: &'a Url,
    pub userinfo: Option<&'a Url>,
    pub algorithms: &'a [Algorithm],
    /// Whether it promises to say who it is when it sends somebody back (`iss`). An admin is shown when it
    /// does not: then the login's own return address is all that tells it from another.
    pub names_itself: bool,
}

/// What is asked for beyond who somebody is. Nothing, unless the organization's rules need it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    /// They have to have signed in there no longer ago than this. What comes back has to say when they did.
    pub no_longer_ago: Option<Duration>,
    /// They have to have signed in there in one of these ways (`acr`), as that server names them.
    pub in_one_of: Vec<String>,
    /// They are asked which account they mean, also when that server knows one. For whoever came back with
    /// the wrong one.
    pub choose: bool,
}

impl Asked {
    /// GitHub never says when or how somebody signed in there, and Google says neither unless it is set up to
    /// in its own console. What cannot be answered is not asked.
    pub(crate) fn can_be_answered(&self, kind: &Kind) -> bool {
        let says = matches!(kind, Kind::OpenId { .. });
        let is_word = |way: &String| is_plain(way);
        let is_time = |ago: Duration| !ago.is_negative();
        let asks = self.no_longer_ago.is_some() || !self.in_one_of.is_empty();
        (says || !asks)
            && self.in_one_of.iter().all(is_word)
            && self.no_longer_ago.is_none_or(is_time)
    }
}
