//! An app as it is set up, and the one way to an address that an answer may go to.

use std::collections::HashSet;
use std::fmt;

use hallkeep_core::SAML_ADDRESS_NUMBER;

use crate::{Certificate, Refusal, library, text};

/// Where an app takes answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub address: String,
    /// The number that the app's metadata gives it. A request may name the number instead.
    pub number: Option<u16>,
}

/// Addresses of one app. Real ones have a handful.
pub const MOST_ADDRESSES: usize = 100;

/// Certificates that one app signs with. Each request, by anybody, is tried against all of them.
pub const MOST_CERTIFICATES: usize = 10;

/// Where an app asks to be answered. It holds what was sent, whoever sent it. `Display` is what a log
/// and an admin are shown of it, and `Debug` is the same.
#[derive(Clone, PartialEq, Eq)]
pub enum AnswerAt {
    /// It does not say, so at its first address.
    First,
    Address(String),
    Number(u16),
}

impl fmt::Display for AnswerAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::First => f.write_str("its first address"),
            Self::Address(address) => f.write_str(&text::shown_address(address)),
            Self::Number(number) => write!(f, "{SAML_ADDRESS_NUMBER}{number}"),
        }
    }
}

impl fmt::Debug for AnswerAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// What is done about signatures on an app's requests.
#[derive(Clone, Debug)]
pub enum Requests {
    /// Nobody gave a certificate, or whoever set the app up wants none checked. A signature is not
    /// looked at then, and a request that has one counts for no more than one that has none. Many
    /// apps sign whether or not anyone checks. The answer goes to a registered address either way.
    Unchecked,
    /// Each request has to be signed with the key of one of these. There is no setting for "check it
    /// if there is one", because whoever alters a request can also take its signature away.
    Signed(Vec<Certificate>),
}

/// An app as it is set up.
#[derive(Clone, Debug)]
pub struct App {
    id: String,
    addresses: Vec<Address>,
    requests: Requests,
}

/// An address that this app has registered. Only an [`App`] gives one out, and it is needed for every
/// answer.
///
/// ```compile_fail
/// # use hallkeep_saml::{App, Registered};
/// fn elsewhere<'a>(app: &'a App) -> Registered<'a> {
///     Registered { app, address: "https://evil.example.net/" }
/// }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Registered<'a> {
    app: &'a App,
    address: &'a str,
}

impl App {
    /// The first address is the one for a request that names none, and for a sign-in that began here.
    pub fn new(
        id: impl Into<String>,
        addresses: Vec<Address>,
        requests: Requests,
    ) -> Result<Self, Refusal> {
        let id = id.into();
        if !text::is_entity_id(&id) {
            return Err(Refusal::UnfitAppId);
        }
        fit(&addresses)?;
        let mut numbers = HashSet::new();
        let mut given = addresses.iter().filter_map(|one| one.number);
        if !given.all(|number| numbers.insert(number)) {
            return Err(Refusal::NumberTwice);
        }
        if let Requests::Signed(certificates) = &requests {
            if certificates.is_empty() {
                return Err(Refusal::NoCertificate);
            }
            few(certificates)?;
        }
        Ok(Self {
            id,
            addresses,
            requests,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// This address, if it is one of the app's. It is compared as the text it is, and never taken
    /// apart, because a browser and a server do not take every address apart in the same way.
    pub fn address(&self, sent: &str) -> Result<Registered<'_>, Refusal> {
        self.found(|one| one.address == sent)
    }

    /// The address that a request asks for, if it is one of the app's.
    pub fn answer_at(&self, asked: &AnswerAt) -> Result<Registered<'_>, Refusal> {
        match asked {
            AnswerAt::First => self.first_address(),
            AnswerAt::Address(address) => self.address(address),
            AnswerAt::Number(number) => self.found(|one| one.number == Some(*number)),
        }
    }

    /// Where an answer goes that no request asked for, or whose request named no address.
    pub fn first_address(&self) -> Result<Registered<'_>, Refusal> {
        self.found(|_| true)
    }

    pub(crate) fn requests(&self) -> &Requests {
        &self.requests
    }

    fn found(&self, is_it: impl Fn(&Address) -> bool) -> Result<Registered<'_>, Refusal> {
        let own = self.addresses.iter().find(|one| is_it(one));
        let address = &own.ok_or(Refusal::NotRegistered)?.address;
        Ok(Registered { app: self, address })
    }
}

/// Whether an app can have these addresses.
pub(crate) fn fit(addresses: &[Address]) -> Result<(), Refusal> {
    if addresses.is_empty() {
        return Err(Refusal::NoAddress);
    }
    if addresses.len() > MOST_ADDRESSES {
        return Err(Refusal::TooManyAddresses);
    }
    if !addresses
        .iter()
        .all(|one| library::is_address(&one.address))
    {
        return Err(Refusal::UnfitAddress);
    }
    Ok(())
}

/// Whether an app can have as many certificates.
pub(crate) fn few(certificates: &[Certificate]) -> Result<(), Refusal> {
    if certificates.len() > MOST_CERTIFICATES {
        return Err(Refusal::TooManyCertificates);
    }
    Ok(())
}

impl<'a> Registered<'a> {
    pub fn address(&self) -> &'a str {
        self.address
    }

    /// The app whose address it is.
    pub fn app(&self) -> &'a App {
        self.app
    }
}
