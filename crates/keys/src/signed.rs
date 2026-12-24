//! Signing tokens, and checking tokens of ours.

use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::{DecodingKey, Header, TokenData, Validation, decode, decode_header, encode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use time::{Duration, OffsetDateTime};

use crate::{KeySet, Signer};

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

/// Why nothing was signed. Each is a mistake in the code that asked, except the last.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SignError {
    #[error("The claims of a token have to be an object with names.")]
    NotAnObject,
    #[error("The claim `{0}` is set when a token is signed. Leave it out of the claims.")]
    Reserved(&'static str),
    #[error("A token has to last at least a second and at most {} hours.", LONGEST_TOKEN.whole_hours())]
    Lifetime,
    #[error("The cryptography library could not sign.")]
    Library,
}

/// Why a token was refused.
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
            .and_then(|kid| self.0.find(&kid))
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
        }
    }
}
