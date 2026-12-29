//! Whether a server's own key signed a token. Only this file touches the library that checks it.
//!
//! The library is asked for nothing else. It would take an issuer that is a list, does not look at `iat`,
//! and reads the clock itself, so what a token says is judged in `token.rs`.

use std::fmt;

use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::jwk::{
    AlgorithmParameters, EllipticCurve, Jwk, KeyAlgorithm, KeyOperations, PublicKeyUse,
};
use jsonwebtoken::{Algorithm as Library, DecodingKey, Validation, decode, decode_header};
use serde_json::Value;

use crate::json::Object;
use crate::login::LONGEST_OF_A_KEY;
use crate::{Algorithm, Fault, MOST_KEYS};

/// A key that a server shows, with what it may have signed with.
#[derive(Clone)]
pub(crate) struct Key {
    id: Option<String>,
    fits: Vec<Algorithm>,
    key: DecodingKey,
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Key {:?}", self.fits)
    }
}

/// Why no claims came out of a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotSigned {
    /// None of these keys signed it, by the name it gives or by its signature. That server may have a new one,
    /// also under the name of an old one or under none.
    NoKey,
    Wrong,
    /// One of these keys signed it, and what it says does not read.
    Unreadable,
}

impl Algorithm {
    pub(crate) const ALL: [Self; 3] = [Self::Rs256, Self::Ps256, Self::Es256];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rs256 => "RS256",
            Self::Ps256 => "PS256",
            Self::Es256 => "ES256",
        }
    }

    fn library(self) -> Library {
        match self {
            Self::Rs256 => Library::RS256,
            Self::Ps256 => Library::PS256,
            Self::Es256 => Library::ES256,
        }
    }
}

/// The keys that a server shows and that one of these algorithms fits. What is for something else, or of a
/// kind that is not taken, is passed over: servers show such beside the others.
pub(crate) fn keys(shown: &Object, algorithms: &[Algorithm]) -> Result<Vec<Key>, Fault> {
    let shown = shown.list("keys").ok_or(Fault::Unreadable)?;
    if shown.len() > MOST_KEYS {
        return Err(Fault::TooMuch);
    }
    Ok(shown
        .iter()
        .filter_map(|key| usable(key, algorithms))
        .collect())
}

fn usable(shown: &Value, algorithms: &[Algorithm]) -> Option<Key> {
    let jwk: Jwk = serde_json::from_value(shown.clone()).ok()?;
    let common = &jwk.common;
    let signs = matches!(common.public_key_use, None | Some(PublicKeyUse::Signature));
    let operations = common.key_operations.as_ref();
    if !signs || operations.is_some_and(|may| !may.contains(&KeyOperations::Verify)) {
        return None;
    }
    // What kind of key it is says what it can have signed with, before anything else does. A secret that is
    // shown to everybody (`oct`) signs nothing.
    let of_its_kind: &[Algorithm] = match &jwk.algorithm {
        AlgorithmParameters::RSA(_) => &[Algorithm::Rs256, Algorithm::Ps256],
        AlgorithmParameters::EllipticCurve(key) if key.curve == EllipticCurve::P256 => {
            &[Algorithm::Es256]
        }
        _ => return None,
    };
    let fits = |algorithm: &Algorithm| {
        let named = match common.key_algorithm {
            None => true,
            Some(KeyAlgorithm::RS256) => *algorithm == Algorithm::Rs256,
            Some(KeyAlgorithm::PS256) => *algorithm == Algorithm::Ps256,
            Some(KeyAlgorithm::ES256) => *algorithm == Algorithm::Es256,
            Some(_) => false,
        };
        named && algorithms.contains(algorithm)
    };
    let fits: Vec<Algorithm> = of_its_kind.iter().copied().filter(fits).collect();
    // A key is kept for as long as its server is known.
    let is_short = |text: &String| text.len() <= LONGEST_OF_A_KEY;
    let is_kept = common.key_id.as_ref().is_none_or(is_short)
        && match &jwk.algorithm {
            AlgorithmParameters::RSA(key) => is_short(&key.n) && is_short(&key.e),
            _ => true,
        };
    if fits.is_empty() || !is_kept {
        return None;
    }
    Some(Key {
        id: common.key_id.clone(),
        fits,
        key: DecodingKey::from_jwk(&jwk).ok()?,
    })
}

/// The claims of a token that one of these keys signed. What the token says of itself only finds the key:
/// a key that it brings along, or an address to get one from, is not looked at.
pub(crate) fn claims(token: &str, keys: &[Key]) -> Result<Object, NotSigned> {
    let header = decode_header(token).map_err(|_| NotSigned::Wrong)?;
    // One of another type is for another purpose, such as an access token or word that somebody signed out.
    let is_id_token = |typ: &String| typ.eq_ignore_ascii_case("JWT");
    if !header.typ.as_ref().is_none_or(is_id_token) {
        return Err(NotSigned::Wrong);
    }
    let mut ours = Algorithm::ALL.into_iter();
    let algorithm = ours
        .find(|ours| ours.library() == header.alg)
        .ok_or(NotSigned::Wrong)?;
    let is_it = |key: &&Key| {
        key.fits.contains(&algorithm) && (header.kid.is_none() || key.id == header.kid)
    };
    let mut fit = keys.iter().filter(is_it);
    let key = match (fit.next(), fit.next()) {
        (Some(key), None) => key,
        (None, _) => return Err(NotSigned::NoKey),
        // A server with several keys has to say which.
        (Some(_), Some(_)) => return Err(NotSigned::Wrong),
    };
    let mut validation = Validation::new(algorithm.library());
    validation.required_spec_claims.clear();
    validation.validate_exp = false;
    validation.validate_aud = false;
    let read = decode::<Object>(token, &key.key, &validation);
    // The library looks at the signature first, and only then at what was signed.
    read.map(|read| read.claims)
        .map_err(|error| match error.kind() {
            ErrorKind::Json(_) => NotSigned::Unreadable,
            ErrorKind::InvalidSignature => NotSigned::NoKey,
            _ => NotSigned::Wrong,
        })
}
