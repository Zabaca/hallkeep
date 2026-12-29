//! A login as an admin set it up.

use crate::app::MOST_CERTIFICATES;
use hallkeep_core::OutsideLoginId;

use crate::outside::Fault;
use crate::{Certificate, library, text};

/// What an admin typed, and what is ours for this login.
#[derive(Clone, Debug)]
pub struct SetUp<'a> {
    pub id: OutsideLoginId,
    /// The other server's entity ID.
    pub them: &'a str,
    /// Where people sign in there, which a browser is sent to with the request in the address.
    pub sign_in: &'a str,
    /// Those that the other server signs with: several while it goes over to a new one. No other is ever
    /// taken, whatever comes along with an answer.
    pub certificates: Vec<Certificate>,
    /// Our entity ID for this login. **No two logins share one,** nor an address: they are what keeps the answer
    /// for one customer from counting at another, where both use the same server.
    pub us: &'a str,
    /// Where the answers come to.
    pub back_to: &'a str,
    /// The attributes that hold the email address and the name, by the `Name` that the other server gives them.
    pub address_in: Option<&'a str>,
    pub name_in: Option<&'a str>,
}

/// A login that is fit to be used. To make one takes longer than to read an answer with it, so it can be kept.
#[derive(Clone)]
pub struct Login {
    pub(super) id: OutsideLoginId,
    pub(super) them: String,
    pub(super) sign_in: String,
    pub(super) us: String,
    pub(super) back_to: String,
    pub(super) address_in: Option<String>,
    pub(super) name_in: Option<String>,
    pub(super) reader: library::Reader,
}

impl Login {
    pub fn new(set_up: SetUp<'_>) -> Result<Self, Fault> {
        let SetUp {
            id,
            them,
            sign_in,
            certificates,
            us,
            back_to,
            address_in,
            name_in,
        } = set_up;
        if !text::is_entity_id(them) {
            return Err(Fault::UnfitIssuer);
        }
        if !is_own(us, back_to) {
            return Err(Fault::UnfitOwn);
        }
        if !library::takes_requests(sign_in) {
            return Err(Fault::UnfitSignIn);
        }
        if certificates.is_empty() {
            return Err(Fault::NoCertificate);
        }
        if certificates.len() > MOST_CERTIFICATES {
            return Err(Fault::TooManyCertificates);
        }
        if ![address_in, name_in]
            .into_iter()
            .flatten()
            .all(text::is_name)
        {
            return Err(Fault::UnfitAttribute);
        }
        let certificates = certificates.iter().map(|one| one.inner().clone()).collect();
        Ok(Self {
            id,
            reader: library::Reader::new(them, us, back_to, certificates)?,
            them: them.to_owned(),
            sign_in: sign_in.to_owned(),
            us: us.to_owned(),
            back_to: back_to.to_owned(),
            address_in: address_in.map(str::to_owned),
            name_in: name_in.map(str::to_owned),
        })
    }
}

/// Whether it can be our id for a login, and our address.
pub(super) fn is_own(id: &str, back_to: &str) -> bool {
    text::is_entity_id(id) && library::is_address(back_to)
}
