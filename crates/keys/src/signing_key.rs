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

/// How long signing keys read from the database may be used. A running copy reads them again every
/// hour, so one that reaches this has lost its database or its timer.
pub const READ_AGAIN_WITHIN: Duration = Duration::hours(6);

/// How long a retired signing key stays published: until the last token it signed has ended, also
/// when a running copy had not yet noticed that it was retired.
pub const RETIRED_FOR: Duration = LONGEST_TOKEN.saturating_add(READ_AGAIN_WITHIN);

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

/// What is left of a signing key that was removed: enough to know what it signed.
#[derive(Clone, Debug)]
pub struct PastKey {
    pub id: Uuid,
    pub algorithm: Algorithm,
    /// Nothing shows any more that it is what the key had. Whoever can write to the database could
    /// put their own there, and then say for an app that somebody signs out.
    pub public_key: PublicKey,
}

/// One change to the stored signing keys.
#[derive(Debug)]
pub enum Change {
    Add(SigningKey),
    /// The state becomes active, since now.
    Activate(Uuid),
    /// The state becomes retired, since now.
    Retire(Uuid),
    /// Nothing it signed is still valid, so the private key goes, and what is left is a [`PastKey`].
    Remove(Uuid),
}

/// An active signing key, opened. `Debug` shows nothing of the private key, and dropping it wipes
/// the key.
#[derive(Debug)]
pub struct Signer {
    pub(crate) id: Uuid,
    pub(crate) algorithm: Algorithm,
    pub(crate) key: EncodingKey,
    pub(crate) read: ReadAt,
}

/// An issuer's public keys, to check tokens with and to show to apps.
#[derive(Clone, Debug)]
pub struct KeySet {
    pub(crate) keys: JwkSet,
    pub(crate) read: ReadAt,
}

/// When signing keys were read from the database.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReadAt(pub(crate) OffsetDateTime);

/// The signing keys in memory are too old to use, which is Hallkeep's fault and not the token's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "The signing keys were last read from the database {} hours ago or more, so they are not used any more. Check that Hallkeep reaches its database, or restart it.",
    READ_AGAIN_WITHIN.whole_hours()
)]
pub struct StaleKeys;

/// Why a stored signing key cannot sign.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SigningKeyError {
    #[error("Signing key {id} is not the active one, so it may not sign. Use the active one.")]
    NotActive { id: Uuid },
    #[error("Signing key {id} does not open: {}", mend(.source))]
    Closed { id: Uuid, source: OpenError },
    #[error(
        "The private and public halves of signing key {id} do not belong together. Restore its row from a backup, or see {GUIDE} for how to go on with a new one."
    )]
    Mismatch { id: Uuid },
}

/// What helps when a signing key is lost for good.
const GUIDE: &str = "docs/signing-key.md";

/// Nobody can enter a signing key again, as they can other secrets.
fn mend(source: &OpenError) -> String {
    match source {
        OpenError::MissingKey { missing } => format!(
            "it was sealed with ring key {missing}, which is not in the key ring here. Put that line back into the key ring and restart Hallkeep. If it is lost for good, see {GUIDE}."
        ),
        OpenError::Damaged => format!(
            "it was changed, or moved here from another row. Restore its row from a backup, or see {GUIDE} for how to go on with a new one."
        ),
    }
}

/// What has to change now in the signing keys of one issuer and algorithm. A timer calls this.
///
/// `keys` are the stored ones; `new_id` is used if a key has to be made, which can take seconds on a
/// slow machine, so hold no transaction open meanwhile. Make the changes in the order given and only
/// if `keys` are still what is stored, with other running copies locked out.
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
    /// and what a retired one signs could outlive its publication. `now` is when the row was read.
    pub fn open(&self, ring: &KeyRing, now: OffsetDateTime) -> Result<Signer, SigningKeyError> {
        if self.state != State::Active {
            return Err(SigningKeyError::NotActive { id: self.id });
        }
        Ok(Signer {
            id: self.id,
            algorithm: self.algorithm,
            key: self.private_key(ring)?,
            read: ReadAt(now),
        })
    }

    /// Whether it is of use, in whatever state it is. This gives nobody anything to sign with.
    pub fn opens(&self, ring: &KeyRing) -> Result<(), SigningKeyError> {
        self.private_key(ring).map(drop)
    }

    /// The private half, when the public half stored beside it is its own. The public half is not
    /// encrypted, so this is what shows that nobody replaced it in the database.
    fn private_key(&self, ring: &KeyRing) -> Result<EncodingKey, SigningKeyError> {
        let id = self.id;
        let private_key = ring
            .open(&place(self.issuer, id), &self.private_key)
            .map_err(|source| SigningKeyError::Closed { id, source })?;
        let key = self.algorithm.encoding_key(private_key.expose());
        if self.algorithm.public_key(&key).as_ref() != Some(&self.public_key) {
            return Err(SigningKeyError::Mismatch { id });
        }
        Ok(key)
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
    /// The public keys of `issuer` that apps should have now. `now` is when the rows were read.
    ///
    /// A row whose private half does not open, or whose public half is not its own, is left out, so
    /// that one bad row does not stop every sign-in. Why comes back beside the set, for the log.
    pub fn published(
        ring: &KeyRing,
        keys: &[SigningKey],
        issuer: Uuid,
        now: OffsetDateTime,
    ) -> (Self, Vec<SigningKeyError>) {
        let mut published = Vec::new();
        let mut left_out = Vec::new();
        for key in keys {
            if key.issuer == issuer && key.is_published(now) {
                match key.private_key(ring) {
                    Ok(_) => published.push(key.jwk()),
                    Err(error) => left_out.push(error),
                }
            }
        }
        let set = Self {
            keys: JwkSet { keys: published },
            read: ReadAt(now),
        };
        (set, left_out)
    }

    /// The JWK set to show to apps. It serializes as the JSON they expect.
    pub fn jwks(&self, now: OffsetDateTime) -> Result<&JwkSet, StaleKeys> {
        self.read.fresh(now)?;
        Ok(&self.keys)
    }
}

impl Signer {
    /// Whether what it signs can still be checked by whoever has the published keys.
    pub fn is_fresh(&self, now: OffsetDateTime) -> bool {
        self.read.fresh(now).is_ok()
    }
}

impl ReadAt {
    pub(crate) fn fresh(self, now: OffsetDateTime) -> Result<(), StaleKeys> {
        if now - self.0 < READ_AGAIN_WITHIN {
            Ok(())
        } else {
            Err(StaleKeys)
        }
    }
}

impl StaleKeys {
    pub fn code(self) -> &'static str {
        "signing_keys_stale"
    }
}

impl SigningKey {
    pub(crate) fn jwk(&self) -> Jwk {
        jwk(self.id, self.algorithm, &self.public_key)
    }
}

impl PastKey {
    pub(crate) fn jwk(&self) -> Jwk {
        jwk(self.id, self.algorithm, &self.public_key)
    }
}

fn jwk(id: Uuid, algorithm: Algorithm, public_key: &PublicKey) -> Jwk {
    Jwk {
        common: CommonParameters {
            public_key_use: Some(PublicKeyUse::Signature),
            key_algorithm: Some(algorithm.jwt().into()),
            key_id: Some(id.to_string()),
            ..CommonParameters::default()
        },
        algorithm: public_key.0.clone(),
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

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::string_slice, reason = "a test may panic")]

    use aws_lc_rs::rsa::KeyPairComponents;
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use jsonwebtoken::{DecodingKey, crypto};
    use serde::Deserialize;
    use serde_json::json;
    use time::macros::datetime;

    use super::*;

    pub const ISSUER: Uuid = Uuid::from_u128(1);
    pub const NOW: OffsetDateTime = datetime!(2027-01-01 12:00 UTC);
    const SECOND: Duration = Duration::SECOND;

    pub fn ring() -> KeyRing {
        KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap()
    }

    pub fn key(ring: &KeyRing, algorithm: Algorithm, state: State, id: u128) -> SigningKey {
        SigningKey::generate(ring, ISSUER, algorithm, state, Uuid::from_u128(id), NOW).unwrap()
    }

    /// ES256 keys, because making one takes no time.
    fn key_since(ring: &KeyRing, state: State, id: u128, since: OffsetDateTime) -> SigningKey {
        SigningKey {
            since,
            ..key(ring, Algorithm::Es256, state, id)
        }
    }

    fn rotated(ring: &KeyRing, keys: &[SigningKey], now: OffsetDateTime) -> Vec<String> {
        let new_id = Uuid::from_u128(99);
        let changes = rotate(ring, ISSUER, Algorithm::Es256, keys, new_id, now).unwrap();
        changes
            .iter()
            .map(|change| match change {
                Change::Add(key) => {
                    assert_eq!((key.id, key.issuer, key.since), (new_id, ISSUER, now));
                    assert_eq!(key.algorithm, Algorithm::Es256);
                    format!("add {}", key.state.as_str())
                }
                Change::Activate(id) => format!("activate {}", id.as_u128()),
                Change::Retire(id) => format!("retire {}", id.as_u128()),
                Change::Remove(id) => format!("remove {}", id.as_u128()),
            })
            .collect()
    }

    #[test]
    fn the_first_key_signs_at_once() {
        let ring = ring();
        assert_eq!(rotated(&ring, &[], NOW), ["add active"]);

        // Keys of another issuer or algorithm do not count.
        let other_issuer = SigningKey {
            issuer: Uuid::from_u128(2),
            ..key(&ring, Algorithm::Es256, State::Active, 3)
        };
        let other_algorithm = SigningKey {
            algorithm: Algorithm::Rs256,
            ..key(&ring, Algorithm::Es256, State::Active, 4)
        };
        let others = [other_issuer, other_algorithm];
        assert_eq!(rotated(&ring, &others, NOW), ["add active"]);
    }

    #[test]
    fn the_next_key_is_published_before_it_signs() {
        let ring = ring();
        let active = key_since(&ring, State::Active, 1, NOW);
        let publish = NOW + ACTIVE_FOR - PUBLISHED_AHEAD;
        let keys = [active.clone()];
        assert!(rotated(&ring, &keys, publish - SECOND).is_empty());
        assert_eq!(rotated(&ring, &keys, publish), ["add next"]);

        let keys = [active, key_since(&ring, State::Next, 2, publish)];
        let take_over = NOW + ACTIVE_FOR;
        assert!(rotated(&ring, &keys, take_over - SECOND).is_empty());
        assert_eq!(rotated(&ring, &keys, take_over), ["retire 1", "activate 2"]);
    }

    #[test]
    fn a_next_key_made_late_is_still_published_first() {
        let ring = ring();
        let made = NOW + ACTIVE_FOR * 2;
        let keys = [
            key_since(&ring, State::Active, 1, NOW),
            key_since(&ring, State::Next, 2, made),
        ];
        let ready = made + PUBLISHED_AHEAD;
        assert!(rotated(&ring, &keys, ready - SECOND).is_empty());
        assert_eq!(rotated(&ring, &keys, ready), ["retire 1", "activate 2"]);
    }

    #[test]
    fn a_next_key_takes_over_when_none_is_active() {
        let ring = ring();
        let keys = [key_since(&ring, State::Next, 2, NOW)];
        assert_eq!(rotated(&ring, &keys, NOW), ["activate 2"]);
    }

    #[test]
    fn a_retired_key_is_published_until_what_it_signed_has_ended() {
        let ring = ring();
        let keys = [
            key_since(&ring, State::Active, 1, NOW),
            key_since(&ring, State::Next, 2, NOW),
            key_since(&ring, State::Retired, 3, NOW),
        ];
        let published = |now| {
            let (set, left_out) = KeySet::published(&ring, &keys, ISSUER, now);
            assert!(left_out.is_empty());
            let ids = set
                .keys
                .keys
                .into_iter()
                .map(|key| key.common.key_id.unwrap());
            ids.map(|id| Uuid::parse_str(&id).unwrap().as_u128())
                .collect::<Vec<_>>()
        };
        let end = NOW + RETIRED_FOR;
        assert!(RETIRED_FOR > LONGEST_TOKEN);
        assert_eq!(published(end - SECOND), [1, 2, 3]);
        assert!(rotated(&ring, &keys, end - SECOND).is_empty());
        assert_eq!(published(end), [1, 2]);
        assert_eq!(rotated(&ring, &keys, end), ["remove 3"]);
        let (none, _) = KeySet::published(&ring, &keys, Uuid::from_u128(9), NOW);
        assert!(none.keys.keys.is_empty());
    }

    #[test]
    fn a_private_key_opens_only_in_its_own_row() {
        let ring = ring();
        for algorithm in [Algorithm::Rs256, Algorithm::Es256] {
            let key = key(&ring, algorithm, State::Active, 1);
            assert!(key.open(&ring, NOW).is_ok());

            let other = Uuid::from_u128(7);
            let moved = [
                SigningKey {
                    id: other,
                    ..key.clone()
                },
                SigningKey {
                    issuer: other,
                    ..key.clone()
                },
            ];
            for moved in moved {
                let refused = moved.open(&ring, NOW).unwrap_err();
                assert_eq!(refused.code(), "encrypted_value_damaged");
                let said = refused.to_string();
                assert!(
                    said.contains("from a backup") && said.contains(GUIDE),
                    "{said}"
                );
            }
            let refused = key.open(&self::ring(), NOW).unwrap_err();
            assert_eq!(refused.code(), "ring_key_missing");
            let said = refused.to_string();
            assert!(
                said.contains("Put that line back") && said.contains(GUIDE),
                "{said}"
            );
        }
    }

    #[test]
    fn only_the_active_key_signs() {
        let ring = ring();
        for state in [State::Next, State::Retired] {
            let refused = key(&ring, Algorithm::Es256, state, 1).open(&ring, NOW);
            assert_eq!(refused.unwrap_err().code(), "signing_key_not_active");
        }
    }

    #[test]
    fn halves_that_do_not_belong_together_are_refused() {
        let ring = ring();
        let one = key(&ring, Algorithm::Es256, State::Active, 1);
        let other = key(&ring, Algorithm::Es256, State::Active, 2);
        let mixed = [
            SigningKey {
                public_key: other.public_key,
                ..one.clone()
            },
            SigningKey {
                algorithm: Algorithm::Rs256,
                ..one
            },
        ];
        for mixed in mixed {
            let refused = mixed.open(&ring, NOW).unwrap_err();
            assert_eq!(refused.code(), "signing_key_mismatch");
            let (set, left_out) = KeySet::published(&ring, &[mixed], ISSUER, NOW);
            assert!(set.keys.keys.is_empty());
            assert_eq!(left_out, [refused]);
        }
    }

    #[test]
    fn debug_and_what_is_stored_show_no_private_key() {
        let ring = ring();
        for algorithm in [Algorithm::Rs256, Algorithm::Es256] {
            let stored = key(&ring, algorithm, State::Active, 1);
            let signer = stored.open(&ring, NOW).unwrap();
            let private = signer.key.as_bytes();
            for shown in [format!("{signer:?}"), format!("{stored:?}")] {
                assert!(!shown.contains(&format!("{:?}", &private[40..60])[1..50]));
                assert!(!shown.contains(&URL_SAFE_NO_PAD.encode(&private[40..60])));
            }
            assert!(format!("{signer:?}").contains("redacted"));
            let sealed = stored.private_key.as_bytes();
            assert!(!sealed.windows(20).any(|part| part == &private[40..60]));
        }
    }

    #[test]
    fn apps_are_shown_public_members_only() {
        let ring = ring();
        let keys = [
            key(&ring, Algorithm::Rs256, State::Active, 1),
            key(&ring, Algorithm::Es256, State::Active, 2),
        ];
        let shown = KeySet::published(&ring, &keys, ISSUER, NOW).0;
        let shown = serde_json::to_value(shown.jwks(NOW).unwrap()).unwrap();
        let members = |at: usize| {
            let key = shown["keys"][at].as_object().unwrap();
            key.keys().map(String::as_str).collect::<Vec<_>>()
        };
        assert_eq!(members(0), ["alg", "e", "kid", "kty", "n", "use"]);
        assert_eq!(members(1), ["alg", "crv", "kid", "kty", "use", "x", "y"]);
        assert_eq!(shown["keys"][0]["alg"], "RS256");
        assert_eq!(shown["keys"][0]["use"], "sig");
        assert_eq!(shown["keys"][0]["kid"], keys[0].id.to_string());
        let modulus = shown["keys"][0]["n"].as_str().unwrap();
        assert_eq!(URL_SAFE_NO_PAD.decode(modulus).unwrap().len(), 2048 / 8);
        assert_eq!(shown["keys"][1]["alg"], "ES256");
    }

    #[test]
    fn a_public_key_survives_storage_and_a_wrong_kind_does_not() {
        let ring = ring();
        for algorithm in [Algorithm::Rs256, Algorithm::Es256] {
            let key = key(&ring, algorithm, State::Active, 1).public_key;
            let stored = serde_json::to_value(&key).unwrap();
            assert_eq!(serde_json::from_value::<PublicKey>(stored).unwrap(), key);
        }
        for wrong in [
            json!({"kty": "oct", "k": "c2VjcmV0"}),
            json!({"kty": "EC", "crv": "P-384", "x": "AA", "y": "AA"}),
            json!({"d": "private"}),
        ] {
            let refused = serde_json::from_value::<PublicKey>(wrong).unwrap_err();
            assert!(refused.to_string().contains("signs with"), "{refused}");
        }
    }

    #[test]
    fn names_are_read_back() {
        for algorithm in [Algorithm::Rs256, Algorithm::Es256] {
            assert_eq!(Algorithm::from_name(algorithm.as_str()), Some(algorithm));
        }
        for state in [State::Next, State::Active, State::Retired] {
            assert_eq!(State::from_name(state.as_str()), Some(state));
        }
        assert_eq!(Algorithm::from_name("none"), None);
        assert_eq!(State::from_name(""), None);
        assert_eq!(Algorithm::default(), Algorithm::Rs256);
    }

    #[test]
    fn signing_agrees_with_rfc_7515() {
        #[derive(Deserialize)]
        struct Example {
            algorithm: String,
            key: serde_json::Map<String, serde_json::Value>,
            jws: String,
        }
        let examples: Vec<Example> =
            serde_json::from_str(include_str!("../vectors/rfc7515.json")).unwrap();
        assert_eq!(examples.len(), 2);
        for example in examples {
            let algorithm = Algorithm::from_name(&example.algorithm).unwrap();
            let part = |name: &str| {
                let part = example.key[name].as_str().unwrap();
                URL_SAFE_NO_PAD.decode(part).unwrap()
            };
            let key = match algorithm {
                Algorithm::Rs256 => {
                    let pair = KeyPair::from_components(&KeyPairComponents {
                        public_key: aws_lc_rs::rsa::PublicKeyComponents {
                            n: part("n"),
                            e: part("e"),
                        },
                        d: part("d"),
                        p: part("p"),
                        q: part("q"),
                        dP: part("dp"),
                        dQ: part("dq"),
                        qInv: part("qi"),
                    })
                    .unwrap();
                    let pkcs8 = pair.as_der().unwrap();
                    algorithm.encoding_key(rsa_private_key(pkcs8.as_ref()).unwrap())
                }
                Algorithm::Es256 => {
                    let point = [vec![4], part("x"), part("y")].concat();
                    let pair = EcdsaKeyPair::from_private_key_and_public_key(
                        &ECDSA_P256_SHA256_FIXED_SIGNING,
                        &part("d"),
                        &point,
                    )
                    .unwrap();
                    algorithm.encoding_key(pair.to_pkcs8v1().unwrap().as_ref())
                }
            };

            let public = algorithm.public_key(&key).unwrap();
            let printed: PublicKey = serde_json::from_value(example.key.clone().into()).unwrap();
            assert_eq!(public, printed);

            let (message, signature) = example.jws.rsplit_once('.').unwrap();
            let ours = crypto::sign(message.as_bytes(), &key, algorithm.jwt()).unwrap();
            // An RS256 signature is always the same. An ES256 one never is, so it is only checked.
            if algorithm == Algorithm::Rs256 {
                assert_eq!(ours, signature);
            }
            let stored = SigningKey {
                public_key: printed,
                ..self::key(&ring(), algorithm, State::Active, 1)
            };
            let public = DecodingKey::from_jwk(&stored.jwk()).unwrap();
            for signature in [ours.as_str(), signature] {
                let agreed =
                    crypto::verify(signature, message.as_bytes(), &public, algorithm.jwt());
                assert!(agreed.unwrap());
            }
        }
    }
}
