//! A sign-in that is under way at an outside login.

use std::fmt;

use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

use crate::Login;

/// How long somebody has to come back. GitHub's codes last as long.
pub const BEGUN_COUNTS_FOR: Duration = Duration::minutes(10);

/// How far the clocks of that server and ours may be apart.
pub const CLOCKS_APART: Duration = Duration::minutes(1);

/// The longest that is read of what a browser brings back.
pub const LONGEST_RETURN: usize = 8 * 1024;

/// Which browser it is: the SHA-256 of a cookie that only it has.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Browser(pub [u8; 32]);

impl fmt::Debug for Browser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Browser")
    }
}

/// What a sign-in that began is found by when the browser comes back: the SHA-256 of its `state`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Found(pub [u8; 32]);

/// What is kept from the moment that a browser is sent off until it is back. It is kept under [`Begun::by`]
/// and sealed, since the nonce and the PKCE verifier are in it, and **taken out as it is looked up**, so that
/// it counts once, whatever comes of it.
///
/// It holds what the browser was sent with: the issuer, our id there and the return address. A login that is
/// set up otherwise by the time that somebody comes back does not go on with it.
pub struct Begun {
    pub(crate) by: Found,
    pub(crate) text: Zeroizing<String>,
    pub(crate) at: OffsetDateTime,
}

impl Begun {
    pub fn by(&self) -> Found {
        self.by
    }

    /// All of it, for whoever seals and keeps it.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_over(&self, now: OffsetDateTime) -> bool {
        !(-CLOCKS_APART..BEGUN_COUNTS_FOR).contains(&(now - self.at))
    }
}

impl fmt::Debug for Begun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Begun")
    }
}

/// What a browser brought back, read and not yet believed. Its `state` says what it is to be held against.
pub struct Returned {
    pub(crate) by: Found,
}

impl Returned {
    pub fn by(&self) -> Found {
        self.by
    }
}

impl fmt::Debug for Returned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Returned")
    }
}

/// Somebody came back in the browser that began it, from the server that they were sent to, with a code.
/// Only that makes one, and exchanging the code uses it up.
pub struct Back<'a> {
    pub(crate) login: &'a Login,
}

impl fmt::Debug for Back<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Back from {}", self.login.issuer())
    }
}
