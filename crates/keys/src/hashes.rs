//! The two hashes that OpenID Connect asks for, as it writes them. Neither is of a secret that could
//! be guessed.

use aws_lc_rs::digest::{SHA256, digest};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// What an app sends at the start for a verifier that it shows at the end (RFC 7636, `S256`).
pub fn code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()))
}

/// A hash of a text that is no secret, to tell whether it is still the same.
pub fn text_hash(text: &str) -> String {
    URL_SAFE_NO_PAD.encode(digest(&SHA256, text.as_bytes()))
}

/// The same as bytes, for what is kept so.
pub fn text_print(text: &str) -> [u8; 32] {
    let mut print = [0; 32];
    print.copy_from_slice(digest(&SHA256, text.as_bytes()).as_ref());
    print
}

/// What an ID token says of the access token that comes with it, so that neither can be exchanged
/// (OpenID Connect Core 3.1.3.6). It is the half of a hash as long as the signature's, which for all
/// of [`crate::Algorithm`] is SHA-256.
pub fn token_half_hash(token: &str) -> String {
    let hash = digest(&SHA256, token.as_bytes());
    let half = hash.as_ref().iter().take(16).copied();
    URL_SAFE_NO_PAD.encode(half.collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example in RFC 7636, appendix B.
    #[test]
    fn a_challenge_is_as_the_standard_says() {
        assert_eq!(
            code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    /// The access token and its hash in OpenID Connect Core, appendix A.3.
    #[test]
    fn half_a_hash_is_as_the_standard_says() {
        assert_eq!(
            token_half_hash("jHkWEdUXMU1BwAsC4vtUsZwnNvTIxEl0z9K3vx5KF0Y"),
            "77QmUPtjPfzWtF2AnpK9RQ"
        );
    }
}
