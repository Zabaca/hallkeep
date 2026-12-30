//! Certificates, ours and those of apps. SAML uses one only to carry a public key, so nobody asks who
//! issued it.

use std::fmt;

use time::OffsetDateTime;

use crate::{Refusal, library};

/// A certificate that reads, with a key that is long enough.
#[derive(Clone, PartialEq, Eq)]
pub struct Certificate(library::Certificate);

impl Certificate {
    /// From the form it is stored in (DER). That it has ended is no reason to refuse it: apps go on
    /// with such a one for years, and what counts is whether an admin still trusts the key.
    pub fn from_der(der: &[u8]) -> Result<Self, Refusal> {
        library::certificate(der).map(Self)
    }

    /// From what an app's settings page or its metadata shows of it.
    pub fn from_text(text: &str) -> Result<Self, Refusal> {
        library::certificate_in(text).map(Self)
    }

    pub(crate) fn of(certificate: library::Certificate) -> Self {
        Self(certificate)
    }

    pub(crate) fn inner(&self) -> &library::Certificate {
        &self.0
    }

    /// The form to store it in.
    pub fn der(&self) -> &[u8] {
        self.0.as_der()
    }

    /// SHA-256 over that form, by which people tell one from another.
    pub fn fingerprint(&self) -> [u8; 32] {
        sha256(self.der())
    }

    /// SHA-256 over its public key. A certificate that was made anew with the key it had has the same.
    pub fn key(&self) -> Result<[u8; 32], Refusal> {
        library::public_key(&self.0).map(|key| sha256(&key))
    }

    /// The form that the settings of most apps ask for.
    pub fn pem(&self) -> Result<String, Refusal> {
        library::pem(&self.0)
    }

    /// The last second it counts. Apps that look at it refuse every sign-in from then on.
    pub fn ends(&self) -> Result<OffsetDateTime, Refusal> {
        library::ends(&self.0)
    }

    /// Whether it says that it may sign other certificates (`CA:TRUE`). A server's metadata can bring its authority's
    /// beside its own, and whoever holds the key of either comes in. Many servers say it of their own too.
    pub fn is_authority(&self) -> bool {
        self.0.is_ca()
    }
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hash = [0; 32];
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, bytes);
    for (at, byte) in hash.iter_mut().zip(digest.as_ref()) {
        *at = *byte;
    }
    hash
}

impl fmt::Debug for Certificate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Certificate({} bytes)", self.der().len())
    }
}
