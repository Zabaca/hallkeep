//! What the other server said of somebody, once all of it was checked.

use std::fmt;

use hallkeep_core::OutsideLoginId;
use time::OffsetDateTime;

use crate::Certificate;

/// The most characters that are kept of what they claim, as many as an address can have.
pub const LONGEST_CLAIM: usize = 320;

/// Bytes in the name that somebody is known by here, which is as much as is kept of one.
pub const LONGEST_SUBJECT: usize = 255;

/// Who somebody is at one login: the login, the server's entity ID and its name for them. **All three are what
/// somebody is known again by, and nothing else is.** They are compared letter for letter.
///
/// The entity ID alone says little: it is a text that an admin typed, beside a certificate of their choice. Whoever
/// sets up a second login with the same one can have it say any name, so nobody is ever looked for without the login.
///
/// Only a checked answer makes one.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Outsider {
    pub(super) login: OutsideLoginId,
    pub(super) issuer: String,
    pub(super) name: String,
}

impl Outsider {
    /// The login that they came through, and so whose organization it was.
    pub fn login(&self) -> OutsideLoginId {
        self.login
    }

    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// Their `NameID`. **It stays somebody's only as long as the other server keeps it so.** One that is an email
    /// address goes to somebody else when the address does, and whoever sets the login up is told that.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Debug for Outsider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Outsider of {}", self.issuer)
    }
}

/// Something that the other server says of somebody, and that Hallkeep knows nothing about. It cannot be
/// compared, printed or taken for text of ours: whoever wants it writes [`Claimed::as_they_say`].
///
/// ```compile_fail,E0369
/// use hallkeep_saml::outside::Claimed;
/// fn is_known(theirs: &Claimed<String>, ours: &Claimed<String>) -> bool {
///     theirs == ours
/// }
/// ```
#[derive(Clone)]
pub struct Claimed<T>(pub(super) T);

impl<T> Claimed<T> {
    pub fn as_they_say(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Claimed<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Claimed")
    }
}

/// What they say of somebody, to fill in a form with. What is longer than anything of its kind, or has something
/// in it that steers a screen or turns the direction of writing, is as good as not said.
#[derive(Clone, Debug)]
pub struct Claims {
    /// The attribute that was set up for it, or else the name when the server calls that an email address.
    /// **It is no verified address,** and need not even be one.
    pub address: Option<Claimed<String>>,
    pub name: Option<Claimed<String>>,
}

/// What a customer's server said of whoever signed in. Only an answer that was checked from end to end makes one.
/// It proves something to the organization whose login it is, and to nobody else.
///
/// ```compile_fail,E0451
/// use hallkeep_saml::outside::Said;
/// fn made_up(real: Said) -> Said {
///     Said { asked: "_a1".to_owned(), ..real }
/// }
/// ```
#[derive(Clone)]
pub struct Said {
    pub(super) who: Outsider,
    pub(super) assertion: String,
    pub(super) remember_until: OffsetDateTime,
    pub(super) asked: String,
    pub(super) claims: Claims,
    pub(super) signed_in_at: OffsetDateTime,
    pub(super) session_ends: Option<OffsetDateTime>,
    pub(super) way: Option<Claimed<String>>,
    pub(super) certificate: Certificate,
    pub(super) format: Option<Claimed<String>>,
    pub(super) is_address: bool,
}

impl Said {
    pub fn who(&self) -> &Outsider {
        &self.who
    }

    /// The id of the assertion, which counts once at this login.
    pub fn assertion(&self) -> &str {
        &self.assertion
    }

    /// From then on the same answer is refused for its age. Never more than a few minutes away.
    pub fn remember_until(&self) -> OffsetDateTime {
        self.remember_until
    }

    /// The request that it answers, for the comparison with the one that the browser's cookie names.
    pub fn asked(&self) -> &str {
        &self.asked
    }

    pub fn claims(&self) -> &Claims {
        &self.claims
    }

    /// When they signed in there, which can be days ago.
    pub fn signed_in_at(&self) -> OffsetDateTime {
        self.signed_in_at
    }

    /// When the other server wants the sign-in to end (`SessionNotOnOrAfter`).
    pub fn session_ends(&self) -> Option<OffsetDateTime> {
        self.session_ends
    }

    /// How they say that somebody signed in there (`AuthnContextClassRef`). Whether it counts for anything is the
    /// organization's to say.
    pub fn way(&self) -> Option<&Claimed<String>> {
        self.way.as_ref()
    }

    /// What kind of name they say it is that somebody is known by here (`Format`).
    pub fn format(&self) -> Option<&Claimed<String>> {
        self.format.as_ref()
    }

    /// Whether that name is an email address, as they say or as it looks. One goes to somebody else when the address
    /// does.
    pub fn is_known_by_address(&self) -> bool {
        self.is_address || self.who.name.contains('@')
    }

    /// The one of the login's certificates whose key signed it, so that an admin sees when an old one is no
    /// longer in use.
    pub fn certificate(&self) -> &Certificate {
        &self.certificate
    }
}

impl fmt::Debug for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Said by {}", self.who.issuer)
    }
}
