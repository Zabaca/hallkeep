//! An outside login as it is set up, and what its server says of itself.

use std::fmt;

use time::{Duration, OffsetDateTime};
use url::Url;

use crate::{Fault, Secret};

/// How long what a server says of itself is used before it is asked again. A key that it no longer shows
/// stops counting here by then.
pub const SERVER_COUNTS_FOR: Duration = Duration::hours(1);

/// More keys than this are not read. The largest servers show fewer than ten.
pub const MOST_KEYS: usize = 100;

/// Which server it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Any that speaks OpenID Connect, by its issuer, letter for letter as its own document has it.
    OpenId { issuer: String },
    Google {
        /// With one, only the accounts that Google itself manages for this domain (`hd`). Without one,
        /// everybody who has a Google account: an address says nothing about whose account it is.
        only_domain: Option<String>,
    },
    /// GitHub's own steps. It has no ID token in its published pages, so its word is what its API answers
    /// to the token of whoever signs in.
    GitHub,
}

/// An outside login that is set up. It is made by `Login::new` alone, so what is in it was judged.
///
/// **Its return address is its own.** Two logins never share one: a server that does not say who it is when
/// it sends somebody back (`iss`, RFC 9207) is told from another by where they arrive (RFC 9700, 4.4).
#[derive(Clone)]
pub struct Login {
    pub(crate) kind: Kind,
    pub(crate) client_id: String,
    #[expect(dead_code, reason = "the step that shows it is to come")]
    pub(crate) secret: Secret,
    pub(crate) returns_to: Url,
}

impl Login {
    /// What it says who somebody is under, always the same for one login. Google writes its own in two ways,
    /// and GitHub's pages name none, so it is the one that its server names.
    pub fn issuer(&self) -> &str {
        match &self.kind {
            Kind::OpenId { issuer } => issuer,
            Kind::Google { .. } => "https://accounts.google.com",
            Kind::GitHub => "https://github.com/login/oauth",
        }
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
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Login {}", self.issuer())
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
    pub(crate) algorithms: Vec<Algorithm>,
    /// Whether it promises to say who it is when it sends somebody back.
    pub(crate) names_itself: bool,
    pub(crate) read_at: OffsetDateTime,
}

impl Server {
    pub fn is_stale(&self, now: OffsetDateTime) -> bool {
        // From the future is wrong too: a clock was set back.
        !(Duration::ZERO..SERVER_COUNTS_FOR).contains(&(now - self.read_at))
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
    pub names_itself: bool,
}

/// What is asked for beyond who somebody is. Nothing, unless the organization's rules need it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// They have to have signed in there no longer ago than this. What comes back has to say when they did.
    pub no_longer_ago: Option<Duration>,
    /// They have to have signed in there in one of these ways (`acr`), as that server names them.
    pub in_one_of: Vec<String>,
}

impl Asked {
    /// GitHub never says when or how somebody signed in there, and Google says neither unless it is set up to
    /// in its own console. What cannot be answered is not asked.
    pub fn of(self, kind: &Kind) -> Result<Self, Fault> {
        match kind {
            Kind::OpenId { .. } => Ok(self),
            Kind::Google { .. } | Kind::GitHub if self == Self::default() => Ok(self),
            Kind::Google { .. } | Kind::GitHub => Err(Fault::CannotSay),
        }
    }
}
