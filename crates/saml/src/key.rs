//! The key an organization signs its answers with, and its certificate.

use std::fmt;

use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

use crate::{Certificate, Refusal, library, text};

/// How long a certificate counts. Changing one is work at every app, so it is long. It is not longer
/// than an RSA key of 2,048 bits is thought good for.
pub const LASTS_FOR: Duration = Duration::days(5 * 365);

/// A certificate counts from a little before it is made, for an app whose clock is behind.
const COUNTS_BEFORE: Duration = Duration::days(1);

/// A private key as it is stored (PKCS #8), once it was sealed. `Debug` shows nothing of it, and
/// dropping it wipes it.
pub struct PrivateKey(Zeroizing<Vec<u8>>);

impl PrivateKey {
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for PrivateKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PrivateKey(..)")
    }
}

/// A key that was just made, with its certificate.
#[derive(Debug)]
pub struct NewKey {
    pub private_key: PrivateKey,
    pub certificate: Certificate,
}

impl NewKey {
    /// An RSA key of 2,048 bits, which every app takes.
    ///
    /// `id` is the key's own, and is in the name of its certificate. Two by one name are taken for one
    /// by programs that look a certificate up by it, OpenSSL among them, and an app that was given both
    /// would refuse whatever the second signs. It says nothing of whose the key is.
    pub fn make(id: &str, now: OffsetDateTime) -> Result<Self, Refusal> {
        let pair = KeyPair::generate(KeySize::Rsa2048).map_err(|_| Refusal::NotMade)?;
        let pkcs8 = pair.as_der().map_err(|_| Refusal::NotMade)?;
        let private_key = PrivateKey(Zeroizing::new(pkcs8.as_ref().to_vec()));
        let from = now - COUNTS_BEFORE;
        let days = u32::try_from((LASTS_FOR + COUNTS_BEFORE).whole_days())
            .map_err(|_| Refusal::NotMade)?;
        let name = format!("Hallkeep {id}");
        let certificate = library::certify(private_key.expose(), &name, from, days)?;
        Ok(Self {
            private_key,
            certificate: Certificate::of(certificate),
        })
    }
}

/// An organization's own login, to sign as: its id, its private key and the certificate of that. All
/// three belong to one organization and are read together, in its own scope. An answer says it is from
/// this id and has no other way to say from whom, so no organization's key signs in another's name.
///
/// ```compile_fail
/// # use hallkeep_saml::Signer;
/// fn as_another(own: Signer) -> Signer {
///     Signer { id: "https://login.example.com/saml/another".to_owned(), ..own }
/// }
/// ```
///
/// `Debug` shows nothing of the key. Dropping it wipes the key, as far as the library does: see
/// `docs/research/saml-library.md`.
#[derive(Clone)]
pub struct Signer {
    id: String,
    key: library::Key,
}

impl Signer {
    /// Only for an RSA key, and only with its own certificate: with another, every app would refuse
    /// every answer.
    pub fn open(
        id: impl Into<String>,
        private_key: &[u8],
        certificate: &Certificate,
    ) -> Result<Self, Refusal> {
        let id = id.into();
        if !text::is_entity_id(&id) {
            return Err(Refusal::UnfitIssuer);
        }
        let key = library::Key::open(private_key, certificate.inner())?;
        Ok(Self { id, key })
    }

    /// The id that is in our metadata and in every answer.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn key(&self) -> &library::Key {
        &self.key
    }
}

impl fmt::Debug for Signer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Signer(..)")
    }
}
