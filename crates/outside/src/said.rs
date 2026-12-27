//! What an outside login said of somebody, once all of it was checked.

use std::fmt;

use hallkeep_core::one_line;
use time::OffsetDateTime;
use url::Url;

use crate::Fault;
use crate::json::Object;

/// The longest subject (OpenID Connect Core, 2).
pub const LONGEST_SUBJECT: usize = 255;

/// The most characters that are kept of any other claim, as many as an address can have.
pub const LONGEST_CLAIM: usize = 320;

/// The most addresses that are kept of somebody.
pub const MOST_ADDRESSES: usize = 100;

/// The most ways in which they signed in there (`amr`) that are kept. Nobody uses so many at once.
pub const MOST_METHODS: usize = 20;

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

/// What they say, if it is something to show, by the rule for every name (`title` in `core`): without what
/// nobody sees. What is longer than anything of its kind, or has something in it that steers a screen or turns
/// the direction of writing, is as good as not said.
pub(crate) fn claimed(text: &str) -> Option<Claimed<String>> {
    one_line(text, LONGEST_CLAIM).ok().map(Claimed)
}

/// An email address that they have for somebody. **It is no verified address,** also when they call it that:
/// whoever runs that server can write any address here, and it links nobody to anybody.
#[derive(Clone)]
pub struct TheirAddress {
    /// What they gave, which need not even be an address.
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
}

impl Claims {
    pub(crate) fn of(told: &Object) -> Self {
        // Google's page has it as text.
        let verified = told.get("email_verified");
        let verified = verified
            .is_some_and(|value| value.as_bool() == Some(true) || value.as_str() == Some("true"));
        let address = told.text("email").and_then(claimed);
        Self {
            name: told.text("name").and_then(claimed),
            addresses: address
                .map(|address| {
                    Claimed(TheirAddress {
                        address: address.0,
                        they_call_it_verified: verified,
                        is_main: true,
                    })
                })
                .into_iter()
                .collect(),
        }
    }

    /// Takes over what is missing here.
    pub(crate) fn or(&mut self, more: Self) {
        if self.name.is_none() {
            self.name = more.name;
        }
        if self.addresses.is_empty() {
            self.addresses = more.addresses;
        }
    }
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
/// use hallkeep_outside::{Outsider, Said};
/// fn made_up(came_back_to: url::Url, who: Outsider) -> Said {
///     Said { came_back_to, who, claims: Ok(Default::default()), how: Default::default(), signed_in_at: None }
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Said {
    pub(crate) came_back_to: Url,
    pub(crate) who: Outsider,
    pub(crate) claims: Result<Claims, Fault>,
    pub(crate) how: How,
    pub(crate) signed_in_at: Option<OffsetDateTime>,
}

impl Said {
    /// The [`crate::Login::returns_to`] of the login that they came through, which no other login has. Two organizations can have a login at one server, Google above all, and
    /// then somebody is the same [`Outsider`] in both: only this tells whose login it was.
    pub fn came_back_to(&self) -> &Url {
        &self.came_back_to
    }

    pub fn who(&self) -> &Outsider {
        &self.who
    }

    /// What there is to fill in a form with. **A fault is that it could not be read, which is not that they
    /// told none.** Who it is stands all the same, so somebody who is known here gets in, and only a first
    /// sign-in, which needs an address, stops at it.
    pub fn claims(&self) -> Result<&Claims, Fault> {
        self.claims.as_ref().map_err(|fault| *fault)
    }

    pub fn how(&self) -> &How {
        &self.how
    }

    /// When they signed in there (`auth_time`), which can be days ago. None where that server does not say.
    pub fn signed_in_at(&self) -> Option<OffsetDateTime> {
        self.signed_in_at
    }
}
