//! The issuer's signing keys: making them, when each takes over from the last, and which public
//! halves apps are shown.

use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use jsonwebtoken::EncodingKey;
use jsonwebtoken::jwk::{
    AlgorithmParameters, CommonParameters, EllipticCurve, Jwk, JwkSet, PublicKeyUse,
};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{KeyRing, LONGEST_TOKEN, LibraryFailed, OpenError, Place, Purpose, Sealed};

/// How long one signing key signs before the next takes over.
pub const ACTIVE_FOR: Duration = Duration::days(90);

/// How long a signing key is published before it signs, so that apps which keep a copy of the
/// public keys have it by then.
pub const PUBLISHED_AHEAD: Duration = Duration::days(7);

/// How long a retired signing key stays published: until the last token it signed has ended, and an
/// hour for a running copy that had not yet noticed the change.
pub const RETIRED_FOR: Duration = LONGEST_TOKEN.saturating_add(Duration::hours(1));

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Algorithm {
    /// What every app understands.
    #[default]
    Rs256,
    Es256,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Published, and does not sign yet.
    Next,
    /// Signs. There is one for each issuer and algorithm.
    Active,
    /// Signs no more, and is published until what it signed has ended.
    Retired,
}

/// A signing key as the database keeps it.
#[derive(Clone, Debug)]
pub struct SigningKey {
    /// Also the `kid` in every token it signs.
    pub id: Uuid,
    pub issuer: Uuid,
    pub algorithm: Algorithm,
    pub state: State,
    /// When it entered its state.
    pub since: OffsetDateTime,
    pub private_key: Sealed,
    pub public_key: PublicKey,
}

/// The public half of a signing key, stored as JSON in the form of a JWK's own members.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "AlgorithmParameters", into = "AlgorithmParameters")]
pub struct PublicKey(AlgorithmParameters);

/// One change to the stored signing keys.
#[derive(Debug)]
pub enum Change {
    Add(SigningKey),
    /// The state becomes active, since now.
    Activate(Uuid),
    /// The state becomes retired, since now.
    Retire(Uuid),
    /// Nothing it signed is still valid, so the row goes, with its private key.
    Remove(Uuid),
}

/// An active signing key, opened. `Debug` shows nothing of the private key, and dropping it wipes
/// the key.
#[derive(Debug)]
pub struct Signer {
    pub(crate) id: Uuid,
    pub(crate) algorithm: Algorithm,
    pub(crate) key: EncodingKey,
}

/// An issuer's public keys, as apps are shown them. It serializes as a JWK set.
#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct KeySet(pub(crate) JwkSet);

/// Why a stored signing key cannot sign.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SigningKeyError {
    #[error("Signing key {id} is not the active one, so it may not sign. Use the active one.")]
    NotActive { id: Uuid },
    #[error("Signing key {id} did not open. {source}")]
    Closed { id: Uuid, source: OpenError },
    #[error(
        "The private and public halves of signing key {id} do not belong together. Restore its row from a backup."
    )]
    Mismatch { id: Uuid },
}

/// What has to change now in the signing keys of one issuer and algorithm. A timer calls this.
///
/// `keys` are the stored ones; `new_id` is used if a key has to be made. Make the changes in the
/// order given and in the transaction that read `keys`, with other running copies locked out.
///
/// The first key signs at once, since no app holds an older copy of the public keys.
pub fn rotate(
    ring: &KeyRing,
    issuer: Uuid,
    algorithm: Algorithm,
    keys: &[SigningKey],
    new_id: Uuid,
    now: OffsetDateTime,
) -> Result<Vec<Change>, LibraryFailed> {
    let ours = || {
        keys.iter()
            .filter(|key| key.issuer == issuer && key.algorithm == algorithm)
    };
    let in_state = |state| ours().find(|key| key.state == state);
    let new = |state| SigningKey::generate(ring, issuer, algorithm, state, new_id, now);

    let mut changes = Vec::new();
    match (in_state(State::Active), in_state(State::Next)) {
        (None, None) => changes.push(Change::Add(new(State::Active)?)),
        (None, Some(next)) => changes.push(Change::Activate(next.id)),
        (Some(active), None) => {
            if now - active.since >= ACTIVE_FOR - PUBLISHED_AHEAD {
                changes.push(Change::Add(new(State::Next)?));
            }
        }
        (Some(active), Some(next)) => {
            if now - active.since >= ACTIVE_FOR && now - next.since >= PUBLISHED_AHEAD {
                changes.push(Change::Retire(active.id));
                changes.push(Change::Activate(next.id));
            }
        }
    }
    let ended = ours().filter(|key| !key.is_published(now));
    changes.extend(ended.map(|key| Change::Remove(key.id)));
    Ok(changes)
}

impl SigningKey {
    fn generate(
        ring: &KeyRing,
        issuer: Uuid,
        algorithm: Algorithm,
        state: State,
        id: Uuid,
        now: OffsetDateTime,
    ) -> Result<Self, LibraryFailed> {
        let key = algorithm.generate()?;
        Ok(Self {
            id,
            issuer,
            algorithm,
            state,
            since: now,
            private_key: ring.seal(&place(issuer, id), key.as_bytes())?,
            public_key: algorithm.public_key(&key).ok_or(LibraryFailed)?,
        })
    }

    /// Opens the active key to sign with. No other key signs: apps may not have the next one yet,
    /// and what a retired one signs could outlive its publication.
    pub fn open(&self, ring: &KeyRing) -> Result<Signer, SigningKeyError> {
        let id = self.id;
        if self.state != State::Active {
            return Err(SigningKeyError::NotActive { id });
        }
        let private_key = ring
            .open(&place(self.issuer, id), &self.private_key)
            .map_err(|source| SigningKeyError::Closed { id, source })?;
        let key = self.algorithm.encoding_key(private_key.expose());
        if self.algorithm.public_key(&key).as_ref() != Some(&self.public_key) {
            return Err(SigningKeyError::Mismatch { id });
        }
        Ok(Signer {
            id,
            algorithm: self.algorithm,
            key,
        })
    }

    fn is_published(&self, now: OffsetDateTime) -> bool {
        self.state != State::Retired || now - self.since < RETIRED_FOR
    }
}

fn place(issuer: Uuid, id: Uuid) -> Place {
    Place {
        purpose: Purpose::SigningKey,
        owner: issuer,
        row: id,
    }
}

impl KeySet {
    /// The public keys of `issuer` that apps should have now.
    pub fn published(keys: &[SigningKey], issuer: Uuid, now: OffsetDateTime) -> Self {
        let published = keys
            .iter()
            .filter(|key| key.issuer == issuer && key.is_published(now));
        Self(JwkSet {
            keys: published.map(SigningKey::jwk).collect(),
        })
    }
}

impl SigningKey {
    fn jwk(&self) -> Jwk {
        Jwk {
            common: CommonParameters {
                public_key_use: Some(PublicKeyUse::Signature),
                key_algorithm: Some(self.algorithm.jwt().into()),
                key_id: Some(self.id.to_string()),
                ..CommonParameters::default()
            },
            algorithm: self.public_key.0.clone(),
        }
    }
}

impl TryFrom<AlgorithmParameters> for PublicKey {
    type Error = &'static str;

    fn try_from(parameters: AlgorithmParameters) -> Result<Self, Self::Error> {
        match &parameters {
            AlgorithmParameters::RSA(_) => Ok(Self(parameters)),
            AlgorithmParameters::EllipticCurve(key) if key.curve == EllipticCurve::P256 => {
                Ok(Self(parameters))
            }
            _ => Err("not a public key of a kind Hallkeep signs with"),
        }
    }
}

impl From<PublicKey> for AlgorithmParameters {
    fn from(key: PublicKey) -> Self {
        key.0
    }
}

impl Algorithm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rs256 => "RS256",
            Self::Es256 => "ES256",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Rs256, Self::Es256]
            .into_iter()
            .find(|algorithm| algorithm.as_str() == name)
    }

    pub(crate) fn jwt(self) -> jsonwebtoken::Algorithm {
        match self {
            Self::Rs256 => jsonwebtoken::Algorithm::RS256,
            Self::Es256 => jsonwebtoken::Algorithm::ES256,
        }
    }

    fn generate(self) -> Result<EncodingKey, LibraryFailed> {
        match self {
            Self::Rs256 => {
                let pkcs8 = KeyPair::generate(KeySize::Rsa2048)?.as_der()?;
                let key = rsa_private_key(pkcs8.as_ref()).ok_or(LibraryFailed)?;
                Ok(self.encoding_key(key))
            }
            Self::Es256 => {
                let pkcs8 = EcdsaKeyPair::generate_pkcs8(
                    &ECDSA_P256_SHA256_FIXED_SIGNING,
                    &SystemRandom::new(),
                )?;
                Ok(self.encoding_key(pkcs8.as_ref()))
            }
        }
    }

    /// `der` is an `RSAPrivateKey` for RS256 and PKCS #8 for ES256: what `jsonwebtoken` takes, and
    /// what is stored.
    fn encoding_key(self, der: &[u8]) -> EncodingKey {
        match self {
            Self::Rs256 => EncodingKey::from_rsa_der(der),
            Self::Es256 => EncodingKey::from_ec_der(der),
        }
    }

    /// None when `key` is not a private key of this algorithm.
    fn public_key(self, key: &EncodingKey) -> Option<PublicKey> {
        let jwk = Jwk::from_encoding_key(key, self.jwt()).ok()?;
        PublicKey::try_from(jwk.algorithm).ok()
    }
}

/// The `RSAPrivateKey` inside a PKCS #8 document. `aws-lc-rs` writes only the outer form and
/// `jsonwebtoken` signs only with the inner one. For the key sizes in use everything before it is
/// 26 bytes, and a wrong cut would not parse when the public half is taken from it.
fn rsa_private_key(pkcs8: &[u8]) -> Option<&[u8]> {
    pkcs8.get(26..)
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Next => "next",
            Self::Active => "active",
            Self::Retired => "retired",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Next, Self::Active, Self::Retired]
            .into_iter()
            .find(|state| state.as_str() == name)
    }
}

impl SigningKeyError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotActive { .. } => "signing_key_not_active",
            Self::Closed { source, .. } => source.code(),
            Self::Mismatch { .. } => "signing_key_mismatch",
        }
    }
}
