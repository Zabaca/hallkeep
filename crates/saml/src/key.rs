//! The key an organization signs its answers with, and its certificate.

use std::fmt;

use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

use crate::{Certificate, Refusal, library};

/// How long a certificate counts. Changing one is work at every app, so it is long. It is not longer
/// than an RSA key of 2,048 bits is thought good for.
pub const LASTS_FOR: Duration = Duration::days(5 * 365);

/// A certificate counts from a little before it is made, for an app whose clock is behind.
const COUNTS_BEFORE: Duration = Duration::days(1);

/// The name in every certificate. Apps show it to whoever set them up and look at nothing in it.
const COMMON_NAME: &str = "Hallkeep";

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
    pub fn make(now: OffsetDateTime) -> Result<Self, Refusal> {
        let pair = KeyPair::generate(KeySize::Rsa2048).map_err(|_| Refusal::NotMade)?;
        let pkcs8 = pair.as_der().map_err(|_| Refusal::NotMade)?;
        let private_key = PrivateKey(Zeroizing::new(pkcs8.as_ref().to_vec()));
        let from = now - COUNTS_BEFORE;
        let days = u32::try_from((LASTS_FOR + COUNTS_BEFORE).whole_days())
            .map_err(|_| Refusal::NotMade)?;
        let certificate = library::certify(private_key.expose(), COMMON_NAME, from, days)?;
        Ok(Self {
            private_key,
            certificate: Certificate::of(certificate),
        })
    }
}

/// A private key that was opened to sign with, and its certificate. `Debug` shows nothing of the key.
/// Dropping it wipes the key, as far as the library does: see `docs/research/saml-library.md`.
#[derive(Clone)]
pub struct Signer(library::Key);

impl Signer {
    /// Only for an RSA key, and only with its own certificate: with another, every app would refuse
    /// every answer.
    pub fn open(private_key: &[u8], certificate: &Certificate) -> Result<Self, Refusal> {
        library::Key::open(private_key, certificate.inner()).map(Self)
    }

    pub(crate) fn key(&self) -> &library::Key {
        &self.0
    }
}

impl fmt::Debug for Signer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Signer(..)")
    }
}
