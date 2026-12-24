//! Signing tokens, and checking tokens of ours.

use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::{DecodingKey, Header, TokenData, Validation, decode, decode_header, encode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use time::{Duration, OffsetDateTime};

use crate::{KeySet, Signer, StaleKeys};

/// No token is signed for longer. Retired signing keys are published for as long as this.
pub const LONGEST_TOKEN: Duration = Duration::hours(24);

/// How far the clocks of two running copies may be apart.
const CLOCKS_APART: Duration = Duration::minutes(1);

/// The kind of a signed token, which its `typ` says, so that one is never taken for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenType {
    /// Tells an app who signed in.
    Id,
    /// Lets an app ask for something on the person's behalf (RFC 9068).
    Access,
}

/// What a token is bound to. The same value signs it and checks it, and every part has to match.
#[derive(Clone, Copy, Debug)]
pub struct Binding<'a> {
    pub token_type: TokenType,
    /// The issuer's address.
    pub issuer: &'a str,
    /// Whom the token is for.
    pub audience: &'a str,
}

/// Why nothing was signed. The first three are mistakes in the code that asked.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SignError {
    #[error("The claims of a token have to be an object with names.")]
    NotAnObject,
    #[error("The claim `{0}` is set when a token is signed. Leave it out of the claims.")]
    Reserved(&'static str),
    #[error("A token has to last at least a second and at most {} hours.", LONGEST_TOKEN.whole_hours())]
    Lifetime,
    #[error(transparent)]
    Stale(#[from] StaleKeys),
    #[error("The cryptography library could not sign.")]
    Library,
}

/// Why a token was refused. All but `Stale` are about the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CheckError {
    #[error("This is not a complete signed token. Send the whole token as it was issued.")]
    Malformed,
    #[error("No current signing key signed this token. Get a new one.")]
    UnknownKey,
    #[error("The token names another algorithm than its signing key has.")]
    WrongAlgorithm,
    #[error("The token's signature is wrong: it was changed, or someone else signed it.")]
    BadSignature,
    #[error("This is another type of token. An ID token is not an access token.")]
    WrongType,
    #[error("Another issuer issued this token.")]
    WrongIssuer,
    #[error("This token is meant for another audience.")]
    WrongAudience,
    #[error("The token has expired. Get a new one.")]
    Expired,
    #[error(
        "The token was issued in the future. Check the clocks of the machines Hallkeep runs on."
    )]
    NotYetValid,
    #[error(transparent)]
    Stale(#[from] StaleKeys),
}

/// Set by [`Signer::sign`], or never used by us.
const RESERVED: [&str; 5] = ["iss", "aud", "iat", "exp", "nbf"];

impl Signer {
    /// Signs `claims` together with who issued them, whom they are for, and how long they hold.
    pub fn sign(
        &self,
        binding: &Binding,
        claims: &impl Serialize,
        now: OffsetDateTime,
        lifetime: Duration,
    ) -> Result<String, SignError> {
        let Ok(Value::Object(mut claims)) = serde_json::to_value(claims) else {
            return Err(SignError::NotAnObject);
        };
        if let Some(name) = RESERVED.into_iter().find(|name| claims.contains_key(*name)) {
            return Err(SignError::Reserved(name));
        }
        if lifetime < Duration::SECOND || lifetime > LONGEST_TOKEN {
            return Err(SignError::Lifetime);
        }
        self.read.fresh(now)?;
        let issued_at = now.unix_timestamp();
        claims.insert("iss".to_owned(), binding.issuer.into());
        claims.insert("aud".to_owned(), binding.audience.into());
        claims.insert("iat".to_owned(), issued_at.into());
        claims.insert(
            "exp".to_owned(),
            (issued_at + lifetime.whole_seconds()).into(),
        );

        let mut header = Header::new(self.algorithm.jwt());
        header.typ = Some(binding.token_type.typ().to_owned());
        header.kid = Some(self.id.to_string());
        encode(&header, &claims, &self.key).map_err(|_| SignError::Library)
    }
}

impl KeySet {
    /// The claims of `token`, if one of these keys signed it for exactly this `binding` and it
    /// holds at `now`.
    pub fn check<T: DeserializeOwned>(
        &self,
        token: &str,
        binding: &Binding,
        now: OffsetDateTime,
    ) -> Result<T, CheckError> {
        self.read.fresh(now)?;
        let token = self.decode(token, binding)?;
        if token.header.typ.as_deref() != Some(binding.token_type.typ()) {
            return Err(CheckError::WrongType);
        }
        let second = |name| token.claims.get(name).and_then(Value::as_i64);
        let (Some(issued_at), Some(expires_at)) = (second("iat"), second("exp")) else {
            return Err(CheckError::Malformed);
        };
        let now = now.unix_timestamp();
        if now >= expires_at {
            return Err(CheckError::Expired);
        }
        if issued_at > now + CLOCKS_APART.whole_seconds() {
            return Err(CheckError::NotYetValid);
        }
        serde_json::from_value(Value::Object(token.claims)).map_err(|_| CheckError::Malformed)
    }

    /// Everything the library checks: signature, algorithm, issuer and audience. It would read the
    /// clock itself for the times, so those are left to [`KeySet::check`].
    fn decode(
        &self,
        token: &str,
        binding: &Binding,
    ) -> Result<TokenData<Map<String, Value>>, CheckError> {
        let unverified = decode_header(token).map_err(|_| CheckError::Malformed)?;
        let key = unverified
            .kid
            .and_then(|kid| self.keys.find(&kid))
            .ok_or(CheckError::UnknownKey)?;
        // The key says which algorithm it is for. What the token says is only compared with it.
        let algorithm = key
            .common
            .key_algorithm
            .and_then(|algorithm| algorithm.try_into().ok())
            .ok_or(CheckError::UnknownKey)?;
        let mut validation = Validation::new(algorithm);
        validation.set_required_spec_claims(&["iss", "aud", "exp"]);
        validation.set_issuer(&[binding.issuer]);
        validation.set_audience(&[binding.audience]);
        validation.validate_exp = false;
        let key = DecodingKey::from_jwk(key).map_err(|_| CheckError::UnknownKey)?;
        decode(token, &key, &validation).map_err(|error| match error.kind() {
            ErrorKind::InvalidAlgorithm => CheckError::WrongAlgorithm,
            ErrorKind::InvalidSignature => CheckError::BadSignature,
            ErrorKind::InvalidIssuer => CheckError::WrongIssuer,
            ErrorKind::InvalidAudience => CheckError::WrongAudience,
            _ => CheckError::Malformed,
        })
    }
}

impl TokenType {
    fn typ(self) -> &'static str {
        match self {
            Self::Id => "JWT",
            Self::Access => "at+jwt",
        }
    }
}

impl SignError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotAnObject => "claims_not_an_object",
            Self::Reserved(_) => "claim_reserved",
            Self::Lifetime => "token_lifetime",
            Self::Stale(error) => error.code(),
            Self::Library => "cryptography_failed",
        }
    }
}

impl CheckError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Malformed => "token_malformed",
            Self::UnknownKey => "token_unknown_key",
            Self::WrongAlgorithm => "token_wrong_algorithm",
            Self::BadSignature => "token_bad_signature",
            Self::WrongType => "token_wrong_type",
            Self::WrongIssuer => "token_wrong_issuer",
            Self::WrongAudience => "token_wrong_audience",
            Self::Expired => "token_expired",
            Self::NotYetValid => "token_not_yet_valid",
            Self::Stale(error) => error.code(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::string_slice, reason = "a test may panic")]

    use jsonwebtoken::jwk::Jwk;
    use jsonwebtoken::{Algorithm as Jwt, EncodingKey};
    use proptest::prelude::*;
    use serde::Deserialize;
    use serde_json::json;

    use super::*;
    use crate::signing_key::ReadAt;
    use crate::signing_key::tests::{ISSUER, NOW, key, ring};
    use crate::{Algorithm, KeyRing, READ_AGAIN_WITHIN, RETIRED_FOR, SigningKey, State};

    const BINDING: Binding = Binding {
        token_type: TokenType::Access,
        issuer: "https://login.example.com",
        audience: "wiki",
    };
    const LIFETIME: Duration = Duration::minutes(5);

    #[derive(Debug, PartialEq, Deserialize)]
    struct Claims {
        sub: String,
    }

    struct Fixture {
        ring: KeyRing,
        stored: SigningKey,
        signer: Signer,
        keys: KeySet,
    }

    fn fixture(algorithm: Algorithm) -> Fixture {
        let ring = ring();
        let stored = key(&ring, algorithm, State::Active, 1);
        Fixture {
            signer: stored.open(&ring, NOW).unwrap(),
            keys: KeySet::published(&ring, std::slice::from_ref(&stored), ISSUER, NOW).0,
            ring,
            stored,
        }
    }

    impl Fixture {
        fn token(&self) -> String {
            let claims = json!({"sub": "ann"});
            self.signer.sign(&BINDING, &claims, NOW, LIFETIME).unwrap()
        }

        fn check(&self, token: &str) -> Result<Claims, CheckError> {
            self.keys.check(token, &BINDING, NOW)
        }

        /// A token that is right in everything `change` leaves alone, signed with `key`.
        fn forge(&self, key: &EncodingKey, change: impl Fn(&mut Header, &mut Value)) -> String {
            let mut header = decode_header(self.token()).unwrap();
            let mut claims = json!({
                "sub": "ann",
                "iss": BINDING.issuer,
                "aud": BINDING.audience,
                "iat": NOW.unix_timestamp(),
                "exp": NOW.unix_timestamp() + 300,
            });
            change(&mut header, &mut claims);
            encode(&header, &claims, key).unwrap()
        }
    }

    fn part(text: &str) -> String {
        use base64::Engine;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text)
    }

    #[test]
    fn a_token_is_signed_and_checked() {
        for algorithm in [Algorithm::Rs256, Algorithm::Es256] {
            let fixture = fixture(algorithm);
            let token = fixture.token();
            let sub = "ann".to_owned();
            assert_eq!(fixture.check(&token), Ok(Claims { sub }));

            let header = decode_header(&token).unwrap();
            assert_eq!(header.alg, algorithm.jwt());
            assert_eq!(header.typ.as_deref(), Some("at+jwt"));
            assert_eq!(header.kid, Some(fixture.stored.id.to_string()));
            let claims: Value = fixture.keys.check(&token, &BINDING, NOW).unwrap();
            let expected = json!({
                "sub": "ann",
                "iss": "https://login.example.com",
                "aud": "wiki",
                "iat": 1_798_804_800,
                "exp": 1_798_805_100,
            });
            assert_eq!(claims, expected);
        }
    }

    #[test]
    fn another_algorithm_is_refused() {
        for algorithm in [Algorithm::Rs256, Algorithm::Es256] {
            let fixture = fixture(algorithm);
            // The forgery itself is sound: unchanged, it passes.
            let same = fixture.forge(&fixture.signer.key, |_, _| ());
            assert!(fixture.check(&same).is_ok());

            let token = fixture.token();
            let (message, signature) = token.rsplit_once('.').unwrap();
            let (_, claims) = message.split_once('.').unwrap();
            let kid = fixture.stored.id;
            let header = part(&format!(r#"{{"alg":"none","typ":"at+jwt","kid":"{kid}"}}"#));
            for signature in ["", signature] {
                let none = format!("{header}.{claims}.{signature}");
                assert_eq!(fixture.check(&none), Err(CheckError::Malformed));
            }

            // The public key as a shared secret, in the forms an attacker can get it in.
            let jwk = fixture.stored.jwk();
            let public = serde_json::to_vec(&jwk).unwrap();
            let decoding = DecodingKey::from_jwk(&jwk).unwrap();
            let raw = match decoding.kind() {
                jsonwebtoken::DecodingKeyKind::SecretOrDer(bytes) => bytes.clone(),
                jsonwebtoken::DecodingKeyKind::RsaModulusExponent { n, .. } => n.clone(),
            };
            for secret in [public, raw] {
                let secret = EncodingKey::from_secret(&secret).unwrap();
                for alg in [Jwt::HS256, Jwt::HS384, Jwt::HS512] {
                    let token = fixture.forge(&secret, |header, _| header.alg = alg);
                    assert_eq!(fixture.check(&token), Err(CheckError::WrongAlgorithm));
                }
            }
        }

        // The right key with another algorithm of its family.
        let fixture = fixture(Algorithm::Rs256);
        for alg in [Jwt::RS384, Jwt::PS256] {
            let token = fixture.forge(&fixture.signer.key, |header, _| header.alg = alg);
            assert_eq!(fixture.check(&token), Err(CheckError::WrongAlgorithm));
        }
    }

    #[test]
    fn another_type_is_refused() {
        let fixture = fixture(Algorithm::Es256);
        let id = Binding {
            token_type: TokenType::Id,
            ..BINDING
        };
        let id_token = fixture
            .signer
            .sign(&id, &json!({"sub": "ann"}), NOW, LIFETIME)
            .unwrap();
        assert_eq!(
            decode_header(&id_token).unwrap().typ.as_deref(),
            Some("JWT")
        );
        assert!(fixture.keys.check::<Claims>(&id_token, &id, NOW).is_ok());
        assert_eq!(fixture.check(&id_token), Err(CheckError::WrongType));
        let refused = fixture.keys.check::<Claims>(&fixture.token(), &id, NOW);
        assert_eq!(refused, Err(CheckError::WrongType));

        let untyped = fixture.forge(&fixture.signer.key, |header, _| header.typ = None);
        assert_eq!(fixture.check(&untyped), Err(CheckError::WrongType));
    }

    #[test]
    fn another_issuer_or_audience_is_refused() {
        let fixture = fixture(Algorithm::Es256);
        let issuer = Binding {
            issuer: "https://login.example.com/",
            ..BINDING
        };
        let audience = Binding {
            audience: "wiki2",
            ..BINDING
        };
        for (binding, expected) in [
            (issuer, CheckError::WrongIssuer),
            (audience, CheckError::WrongAudience),
        ] {
            let refused = fixture
                .keys
                .check::<Claims>(&fixture.token(), &binding, NOW);
            assert_eq!(refused, Err(expected));
        }
    }

    #[test]
    fn another_time_is_refused() {
        let fixture = fixture(Algorithm::Es256);
        let token = fixture.token();
        let at = |now| fixture.keys.check::<Claims>(&token, &BINDING, now).err();
        assert_eq!(at(NOW + LIFETIME - Duration::SECOND), None);
        assert_eq!(at(NOW + LIFETIME), Some(CheckError::Expired));
        assert_eq!(at(NOW - CLOCKS_APART), None);
        assert_eq!(
            at(NOW - CLOCKS_APART - Duration::SECOND),
            Some(CheckError::NotYetValid)
        );
    }

    #[test]
    fn another_key_is_refused() {
        let fixture = fixture(Algorithm::Es256);
        let theirs = key(&fixture.ring, Algorithm::Es256, State::Active, 2);
        let signer = theirs.open(&fixture.ring, NOW).unwrap();

        let unknown = signer
            .sign(&BINDING, &json!({"sub": "ann"}), NOW, LIFETIME)
            .unwrap();
        assert_eq!(fixture.check(&unknown), Err(CheckError::UnknownKey));
        let unnamed = fixture.forge(&fixture.signer.key, |header, _| header.kid = None);
        assert_eq!(fixture.check(&unnamed), Err(CheckError::UnknownKey));

        // Their key under our key's id, alone and with their public key sent along.
        let claimed = fixture.forge(&signer.key, |_, _| ());
        assert_eq!(fixture.check(&claimed), Err(CheckError::BadSignature));
        let brought = fixture.forge(&signer.key, |header, _| header.jwk = Some(theirs.jwk()));
        assert_eq!(fixture.check(&brought), Err(CheckError::BadSignature));
    }

    #[test]
    fn a_changed_token_is_refused() {
        let fixture = fixture(Algorithm::Es256);
        let token = fixture.token();
        let (header, rest) = token.split_once('.').unwrap();
        let (claims, signature) = rest.split_once('.').unwrap();
        let other = part(r#"{"sub":"bob"}"#);
        let changed = format!("{header}.{other}.{signature}");
        assert_eq!(fixture.check(&changed), Err(CheckError::BadSignature));
        for broken in [
            String::new(),
            format!("{header}.{claims}"),
            format!("{token}.x"),
            format!(" {token}"),
            format!("{token}="),
        ] {
            assert_eq!(fixture.check(&broken), Err(CheckError::Malformed));
        }
    }

    #[test]
    fn a_token_without_a_claim_that_binds_it_is_refused() {
        let fixture = fixture(Algorithm::Es256);
        for name in ["iss", "aud", "iat", "exp", "sub"] {
            let token = fixture.forge(&fixture.signer.key, |_, claims| {
                claims.as_object_mut().unwrap().remove(name);
            });
            assert_eq!(fixture.check(&token), Err(CheckError::Malformed), "{name}");
        }
    }

    #[test]
    fn a_public_key_replaced_in_the_database_is_not_trusted() {
        for algorithm in [Algorithm::Rs256, Algorithm::Es256] {
            let ours = fixture(algorithm);
            let theirs = fixture(algorithm);
            let forged = theirs.token();
            let check = |row: SigningKey| {
                let rows = [row, key(&ours.ring, Algorithm::Es256, State::Next, 2)];
                let (keys, left_out) = KeySet::published(&ours.ring, &rows, ISSUER, NOW);
                assert_eq!(keys.jwks(NOW).unwrap().keys.len(), 1);
                assert_eq!(left_out.len(), 1);
                let refused = keys.check::<Claims>(&forged, &BINDING, NOW);
                assert_eq!(refused, Err(CheckError::UnknownKey));
                left_out[0].code()
            };
            let swapped = SigningKey {
                public_key: theirs.stored.public_key.clone(),
                ..ours.stored.clone()
            };
            assert_eq!(check(swapped), "signing_key_mismatch");
            assert_eq!(check(theirs.stored.clone()), "ring_key_missing");
        }
    }

    #[test]
    fn keys_kept_too_long_neither_sign_nor_check() {
        let fixture = fixture(Algorithm::Es256);
        let claims = json!({"sub": "ann"});
        let at = |now| {
            let signed = fixture.signer.sign(&BINDING, &claims, now, LIFETIME);
            let signed = signed.map_err(|error| error.code());
            // Tokens of that moment, so that only the age of the keys is in question.
            let fresh = fixture.stored.open(&fixture.ring, now).unwrap();
            let token = fresh.sign(&BINDING, &claims, now, LIFETIME).unwrap();
            let checked = fixture.keys.check::<Claims>(&token, &BINDING, now);
            let shown = fixture.keys.jwks(now).map_err(StaleKeys::code);
            (
                signed.err(),
                checked.err().map(|error| error.code()),
                shown.err(),
            )
        };
        assert_eq!(
            at(NOW + READ_AGAIN_WITHIN - Duration::SECOND),
            (None, None, None)
        );
        let stale = Some("signing_keys_stale");
        assert_eq!(at(NOW + READ_AGAIN_WITHIN), (stale, stale, stale));
        assert!(StaleKeys.to_string().contains("6 hours"));
    }

    #[test]
    fn the_last_token_of_a_copy_that_missed_a_retirement_ends_while_its_key_is_published() {
        assert!(READ_AGAIN_WITHIN + LONGEST_TOKEN <= RETIRED_FOR);
        assert!(READ_AGAIN_WITHIN >= Duration::hours(3));
    }

    #[test]
    fn a_retired_key_is_accepted_only_while_published() {
        let fixture = fixture(Algorithm::Es256);
        let token = fixture.token();
        let retired = [SigningKey {
            state: State::Retired,
            ..fixture.stored.clone()
        }];
        let check = |now| {
            let (keys, _) = KeySet::published(&fixture.ring, &retired, ISSUER, now);
            keys.check::<Claims>(&token, &BINDING, NOW).err()
        };
        assert_eq!(check(NOW), None);
        assert_eq!(check(NOW + RETIRED_FOR), Some(CheckError::UnknownKey));
    }

    #[test]
    fn what_a_token_is_bound_to_cannot_be_overridden() {
        let signer = fixture(Algorithm::Es256).signer;
        let sign = |claims, lifetime| signer.sign(&BINDING, &claims, NOW, lifetime);
        for name in RESERVED {
            let refused = sign(json!({"sub": "ann", name: "x"}), LIFETIME).unwrap_err();
            assert_eq!(refused, SignError::Reserved(name));
            assert_eq!(refused.code(), "claim_reserved");
        }
        let refused = sign(json!(["sub"]), LIFETIME).unwrap_err();
        assert_eq!(refused.code(), "claims_not_an_object");

        for lifetime in [Duration::SECOND, LONGEST_TOKEN] {
            assert!(sign(json!({}), lifetime).is_ok());
        }
        for lifetime in [
            Duration::ZERO,
            Duration::milliseconds(999),
            LONGEST_TOKEN + Duration::NANOSECOND,
        ] {
            let refused = sign(json!({}), lifetime).unwrap_err();
            assert_eq!(refused.code(), "token_lifetime");
        }
        assert_eq!(SignError::Library.code(), "cryptography_failed");
    }

    #[test]
    fn every_refusal_has_a_code_and_shows_nothing_of_the_token() {
        let codes = [
            (CheckError::Malformed, "token_malformed"),
            (CheckError::UnknownKey, "token_unknown_key"),
            (CheckError::WrongAlgorithm, "token_wrong_algorithm"),
            (CheckError::BadSignature, "token_bad_signature"),
            (CheckError::WrongType, "token_wrong_type"),
            (CheckError::WrongIssuer, "token_wrong_issuer"),
            (CheckError::WrongAudience, "token_wrong_audience"),
            (CheckError::Expired, "token_expired"),
            (CheckError::NotYetValid, "token_not_yet_valid"),
            (CheckError::Stale(StaleKeys), "signing_keys_stale"),
        ];
        for (error, code) in codes {
            assert_eq!(error.code(), code);
        }
    }

    #[test]
    fn checking_agrees_with_wycheproof() {
        #[derive(Deserialize)]
        struct Group {
            public: Jwk,
            tests: Vec<Case>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Case {
            tc_id: u32,
            jws: String,
            result: String,
        }

        let groups: Vec<Group> = serde_json::from_str(include_str!("../vectors/jws.json")).unwrap();
        let (mut valid, mut forged, mut broken) = (0, 0, 0);
        for group in groups {
            let keys = KeySet {
                keys: jsonwebtoken::jwk::JwkSet {
                    keys: vec![group.public],
                },
                read: ReadAt(NOW),
            };
            for case in group.tests {
                let refused = keys.check::<Claims>(&case.jws, &BINDING, NOW).unwrap_err();
                let whole = case.jws.split('.').filter(|part| !part.is_empty()).count() == 3;
                // What they sign is not claims. So a sound signature gets as far as reading the
                // claims, and a wrong one must not.
                if case.result == "valid" {
                    assert_eq!(refused, CheckError::Malformed, "case {}", case.tc_id);
                    valid += 1;
                } else if whole {
                    assert_ne!(refused, CheckError::Malformed, "case {}", case.tc_id);
                    forged += 1;
                } else {
                    broken += 1;
                }
            }
        }
        assert_eq!((valid, forged, broken), (10, 244, 18));
    }

    proptest! {
        #[test]
        fn checking_anything_does_not_panic(text in ".*", claims in ".*") {
            let fixture = fixture(Algorithm::Es256);
            prop_assert!(fixture.check(&text).is_err());
            let header = fixture.token().split_once('.').unwrap().0.to_owned();
            let token = format!("{header}.{}.{}", part(&claims), part(&text));
            prop_assert!(fixture.check(&token).is_err());
        }
    }

    #[test]
    fn a_ring_and_a_signer_can_be_shared_between_requests() {
        fn shared<T: Send + Sync>() {}
        shared::<KeyRing>();
        shared::<Signer>();
        shared::<KeySet>();
    }
}
