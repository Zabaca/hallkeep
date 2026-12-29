//! Hallkeep's secrets: the key ring that opens what the database holds encrypted, the keys that
//! sign tokens, and the random tokens and codes people and programs are handed. It depends on
//! `core` and on no other crate of ours. The cryptography is a library's (ADR 0004); this crate
//! decides only what is encrypted or signed, and with which key.
//!
//! What has to be remembered is returned as values to store, and handed back the same way. The
//! time is always an argument.

use std::sync::Arc;

use hallkeep_core::Outage;
use time::OffsetDateTime;
use tokio::sync::watch;

mod cookies;
mod hashes;
mod letters;
mod outside;
mod passwords;
mod random;
mod ring;
mod second_step;
mod signed;
mod signing_key;
mod unwritten;

pub use cookies::{Cookies, KeptFor, Typed, sent_by_own_page};
pub use hashes::{code_challenge, text_hash, text_print, token_half_hash};
pub use letters::{app_token_place, letter, mail_password_place, open_letter, own_letter};
pub use outside::{outside_begun_place, outside_secret_place};
pub use passwords::{Checked, LONGEST, Password, SHORTEST, Unfit, can_check, is_from_elsewhere};
pub use random::{
    RandomToken, TokenHash, TokenKind, WrongToken, new_answer_id, new_reference, new_salt,
    reference_of,
};
pub use ring::{
    KeyRing, OpenError, Place, Purpose, RingCheck, RingError, RingWarning, Sealed, Secret,
};
pub use second_step::{RecoveryCode, SixDigits, Totp};
pub use signed::{Binding, CheckError, KnownKeys, LONGEST_TOKEN, SignError, TokenType};
pub use signing_key::{
    ACTIVE_FOR, Algorithm, Change, KeySet, PUBLISHED_AHEAD, PastKey, PublicKey, READ_AGAIN_WITHIN,
    RETIRED_FOR, Signer, SigningKey, SigningKeyError, StaleKeys, State, rotate,
};
pub use unwritten::{
    OpenedCode, address_asked, code_asked, open_digits, recovery_asked, recovery_started,
    seal_digits,
};

/// The issuer's keys as they were last read.
#[derive(Debug)]
pub struct Keys {
    pub signer: Signer,
    pub published: KeySet,
    /// For an ID token that an app shows again, long after it got it.
    pub known: KnownKeys,
}

/// The keys as they were last read, which whoever reads them again replaces. Each way in that signs or
/// checks tokens gets one, and asks [`Keys::now`].
pub type KeysNow = watch::Receiver<Result<Arc<Keys>, NoKeys>>;

/// Why nothing can be signed or checked now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoKeys {
    /// The first is made as soon as Hallkeep is set up.
    #[error("there is no signing key yet")]
    NotYet,
    #[error("the signing key does not open")]
    Closed,
    /// This copy has lost its database for that long.
    #[error("the signing keys were not read for hours")]
    Stale,
}

impl Keys {
    /// The keys, when they are fresh enough for what they sign to be checked by others.
    pub fn now(keys: &KeysNow, now: OffsetDateTime) -> Result<Arc<Self>, NoKeys> {
        let keys = keys.borrow().clone()?;
        if keys.signer.is_fresh(now) {
            Ok(keys)
        } else {
            Err(NoKeys::Stale)
        }
    }
}

impl NoKeys {
    pub fn outage(self) -> Outage {
        match self {
            Self::NotYet => Outage::Starting,
            Self::Closed => Outage::KeyClosed,
            Self::Stale => Outage::Away,
        }
    }
}

/// The cryptography library could not do its work, such as finding no randomness. Nothing the
/// caller passed in causes this.
#[derive(Debug, thiserror::Error)]
#[error(
    "The cryptography library failed. Try again; if it goes on, the machine has no working source of randomness or no memory left."
)]
pub struct LibraryFailed;

impl LibraryFailed {
    pub fn code(&self) -> &'static str {
        "cryptography_failed"
    }
}

impl From<aws_lc_rs::error::Unspecified> for LibraryFailed {
    fn from(_: aws_lc_rs::error::Unspecified) -> Self {
        Self
    }
}
