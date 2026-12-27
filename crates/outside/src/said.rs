//! What an outside login said of somebody, once all of it was checked.

use std::fmt;

use time::OffsetDateTime;

/// The longest subject (OpenID Connect Core, 2).
pub const LONGEST_SUBJECT: usize = 255;

/// The most of anything else that is kept of one claim.
pub const LONGEST_CLAIM: usize = 320;

/// Who somebody is at an outside login: its issuer and its own id for them. **This and nothing else is what
/// somebody is known again by.** Both are compared letter for letter.
///
/// Only a sign-in that was checked makes one.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Outsider {
    pub(crate) issuer: String,
    pub(crate) subject: String,
}

impl Outsider {
    /// The [`crate::Login::issuer`] of the login.
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// Theirs is never reused. At GitHub it is the number of the account, never its name, which somebody
    /// else can have tomorrow.
    pub fn subject(&self) -> &str {
        &self.subject
    }
}

impl fmt::Debug for Outsider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Outsider of {}", self.issuer)
    }
}

/// Something that an outside login says of somebody, and that Hallkeep knows nothing about. It cannot be
/// compared, printed or taken for text of ours: whoever wants it writes [`Claimed::as_they_say`].
///
/// ```compile_fail,E0369
/// fn is_known(theirs: &hallkeep_outside::Claimed<String>, ours: &hallkeep_outside::Claimed<String>) -> bool {
///     theirs == ours
/// }
/// ```
#[derive(Clone)]
pub struct Claimed<T>(pub(crate) T);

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

/// An email address that they have for somebody. **It is no verified address,** also when they call it that:
/// whoever runs that server can write any address here, and it links nobody to anybody.
#[derive(Clone)]
pub struct TheirAddress {
    /// As it came, which need not even be an address.
    pub address: String,
    pub they_call_it_verified: bool,
    pub is_main: bool,
}

/// What they say of somebody, to fill in a form with.
#[derive(Clone, Debug, Default)]
pub struct Claims {
    pub name: Option<Claimed<String>>,
    /// GitHub has several of them.
    pub addresses: Vec<Claimed<TheirAddress>>,
    /// The domain that Google manages the account for (`hd`). An address of that domain does not say so.
    pub domain: Option<Claimed<String>>,
}

/// How they say that somebody signed in there. Whether it counts for anything is the organization's to say.
#[derive(Clone, Debug, Default)]
pub struct How {
    /// `acr`. Where something was asked for, it is one of that.
    pub level: Option<Claimed<String>>,
    /// `amr` (RFC 8176).
    pub methods: Vec<Claimed<String>>,
}

/// What an outside login said of whoever signed in. Only a sign-in that was checked from end to end makes
/// one. It proves something to the organization whose login it is, and to nobody else, which `core` holds.
///
/// ```compile_fail,E0451
/// fn made_up(who: hallkeep_outside::Outsider) -> hallkeep_outside::Said {
///     hallkeep_outside::Said { who, claims: Default::default(), how: Default::default(), signed_in_at: None }
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Said {
    pub(crate) who: Outsider,
    pub(crate) claims: Claims,
    pub(crate) how: How,
    pub(crate) signed_in_at: Option<OffsetDateTime>,
}

impl Said {
    pub fn who(&self) -> &Outsider {
        &self.who
    }

    pub fn claims(&self) -> &Claims {
        &self.claims
    }

    pub fn how(&self) -> &How {
        &self.how
    }

    /// When they signed in there (`auth_time`), which can be days ago. None where that server does not say.
    pub fn signed_in_at(&self) -> Option<OffsetDateTime> {
        self.signed_in_at
    }
}
