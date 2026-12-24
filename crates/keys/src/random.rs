//! The random tokens and codes people and programs are handed.

use std::fmt;

use aws_lc_rs::{digest, rand};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use zeroize::Zeroizing;

use crate::LibraryFailed;

/// 256 bits in base64.
const RANDOM_LENGTH: usize = 43;

/// What a random token is for. Each kind has its own prefix, so a leaked one is recognised by
/// scanners, and one kind is never taken for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// What an agent or a script shows the API.
    Key,
    /// The cookie of a session.
    Session,
    /// The code an app exchanges after a sign-in.
    Code,
    /// What an app gets new access tokens with.
    Refresh,
    /// What an app proves itself with.
    AppSecret,
    Invitation,
    /// The link that makes the first admin.
    Setup,
}

/// A new token, shown once to whoever it is for. Only its hash is stored.
pub struct RandomToken(Zeroizing<String>);

/// What is stored of a random token, and what it is found by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenHash([u8; 32]);

/// What was presented does not have the form of the kind that was asked for.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "This is not a complete {} token. It begins with {} and has {RANDOM_LENGTH} characters after that. Copy the whole of it.",
    kind.name(),
    kind.prefix()
)]
pub struct WrongToken {
    kind: TokenKind,
}

impl TokenKind {
    /// What tokens of this kind begin with. Secret scanners are told these, so they never change.
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Key => "hk_key_",
            Self::Session => "hk_session_",
            Self::Code => "hk_code_",
            Self::Refresh => "hk_refresh_",
            Self::AppSecret => "hk_app_",
            Self::Invitation => "hk_invite_",
            Self::Setup => "hk_setup_",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Session => "session",
            Self::Code => "code",
            Self::Refresh => "refresh",
            Self::AppSecret => "app secret",
            Self::Invitation => "invitation",
            Self::Setup => "setup",
        }
    }
}

impl RandomToken {
    pub fn new(kind: TokenKind) -> Result<Self, LibraryFailed> {
        let mut random = Zeroizing::new([0; 32]);
        rand::fill(random.as_mut_slice())?;
        let random = Zeroizing::new(URL_SAFE_NO_PAD.encode(random.as_slice()));
        Ok(Self(Zeroizing::new(format!(
            "{}{}",
            kind.prefix(),
            random.as_str()
        ))))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn hash(&self) -> TokenHash {
        TokenHash::of(&self.0)
    }
}

impl fmt::Debug for RandomToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RandomToken(hidden)")
    }
}

impl TokenHash {
    /// The hash to look a presented token up by.
    pub fn of_presented(kind: TokenKind, presented: &str) -> Result<Self, WrongToken> {
        match presented.strip_prefix(kind.prefix()) {
            Some(random) if random.len() == RANDOM_LENGTH => Ok(Self::of(presented)),
            _ => Err(WrongToken { kind }),
        }
    }

    /// One plain round is enough: what is hashed is random, so there is nothing to guess.
    fn of(token: &str) -> Self {
        let mut hash = [0; 32];
        for (to, from) in hash
            .iter_mut()
            .zip(digest::digest(&digest::SHA256, token.as_bytes()).as_ref())
        {
            *to = *from;
        }
        Self(hash)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl WrongToken {
    pub fn code(&self) -> &'static str {
        "token_malformed"
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::string_slice, reason = "a test may panic")]

    use super::*;

    const KINDS: [TokenKind; 7] = [
        TokenKind::Key,
        TokenKind::Session,
        TokenKind::Code,
        TokenKind::Refresh,
        TokenKind::AppSecret,
        TokenKind::Invitation,
        TokenKind::Setup,
    ];

    #[test]
    fn a_token_is_found_by_its_hash() {
        for kind in KINDS {
            let token = RandomToken::new(kind).unwrap();
            assert!(token.expose().starts_with(kind.prefix()));
            let found = TokenHash::of_presented(kind, token.expose()).unwrap();
            assert_eq!(found, token.hash());
        }
    }

    #[test]
    fn a_token_holds_256_random_bits() {
        let random = || {
            let token = RandomToken::new(TokenKind::Key).unwrap();
            URL_SAFE_NO_PAD
                .decode(token.expose().strip_prefix("hk_key_").unwrap())
                .unwrap()
        };
        let (a, b) = (random(), random());
        assert_eq!((a.len(), b.len()), (32, 32));
        // Every part has to differ, or only some of the bits are random. By chance four bytes are
        // the same once in four thousand million times.
        for (a, b) in a.chunks(4).zip(b.chunks(4)) {
            assert_ne!(a, b);
        }
    }

    #[test]
    fn the_hash_is_sha_256() {
        // The value `printf abc | shasum -a 256` prints.
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let hash = TokenHash::of("abc");
        let shown: String = hash.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(shown, expected);
    }

    #[test]
    fn a_token_of_one_kind_is_refused_as_any_other() {
        for made in KINDS {
            let token = RandomToken::new(made).unwrap();
            for asked in KINDS.into_iter().filter(|kind| *kind != made) {
                assert!(TokenHash::of_presented(asked, token.expose()).is_err());
            }
        }
    }

    #[test]
    fn an_incomplete_token_is_refused_without_showing_it() {
        let token = RandomToken::new(TokenKind::Session).unwrap();
        let whole = token.expose();
        let bad = [
            "",
            "hk_session_",
            &whole[..whole.len() - 1],
            &whole[1..],
            &format!("{whole}A"),
            &format!(" {whole}"),
        ];
        for presented in bad {
            let refused = TokenHash::of_presented(TokenKind::Session, presented).unwrap_err();
            assert_eq!(refused.code(), "token_malformed");
            let message = refused.to_string();
            assert!(message.contains("complete session token"), "{message}");
            assert!(!format!("{message} {refused:?}").contains(&whole[11..40]));
        }
    }

    #[test]
    fn every_kind_has_a_name_people_can_read() {
        for kind in KINDS {
            let refused = TokenHash::of_presented(kind, "").unwrap_err().to_string();
            assert!(refused.contains(kind.prefix()), "{refused}");
            assert!(refused.contains(&format!("complete {} token", kind.name())));
            assert!(!kind.name().is_empty());
        }
    }

    #[test]
    fn debug_shows_no_secret() {
        let token = RandomToken::new(TokenKind::Key).unwrap();
        assert_eq!(format!("{token:?}"), "RandomToken(hidden)");
    }
}
