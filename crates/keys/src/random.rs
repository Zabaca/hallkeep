//! The random tokens and codes people and programs are handed.

use std::fmt;

use aws_lc_rs::{constant_time, digest, hmac, rand};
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
    /// The link with which an owner adds a passkey, made at the machine itself.
    Recovery,
    /// The cookie that tells one browser from another, before it is known who is there.
    Browser,
    /// The cookie on the host of an app behind a front check. It is worth nothing at Hallkeep itself.
    Front,
    /// What a proxy shows that asks whether to let someone through to an app.
    ProxyKey,
    /// What a program shows that a person let in as an agent. It is worth nothing at the API.
    Agent,
}

impl TokenKind {
    /// Whether it lets whoever has it become somebody, or act as them. An agent is handed none of these
    /// without a person's word, or it would be a person itself, whom no approval holds.
    pub const fn lets_somebody_in(self) -> bool {
        match self {
            Self::Session | Self::Invitation | Self::Setup | Self::Recovery => true,
            Self::Key
            | Self::Code
            | Self::Refresh
            | Self::AppSecret
            | Self::Browser
            | Self::Front
            | Self::ProxyKey
            | Self::Agent => false,
        }
    }

    /// Whether one that lets somebody in stands anywhere in this text. It takes the whole of it: a group
    /// can be called what one begins with.
    pub fn lets_in_with(text: &str) -> bool {
        let doors = [Self::Session, Self::Invitation, Self::Setup, Self::Recovery];
        let is_whole = |rest: &str| {
            let random = rest.bytes().take(RANDOM_LENGTH);
            let is_letter = |one: &u8| one.is_ascii_alphanumeric() || matches!(one, b'-' | b'_');
            random.filter(is_letter).count() == RANDOM_LENGTH
        };
        doors
            .into_iter()
            .any(|kind| text.split(kind.prefix()).skip(1).any(is_whole))
    }
}

/// What a token on a page is made of, so that it is never the same as anything else made of the
/// same cookie.
const FORM: &[u8] = b"hallkeep form";

/// The same for a refresh token that is made of the last one.
const REFRESH: &[u8] = b"hallkeep refresh";

/// Letters and digits that are not taken for one another when read aloud: Crockford's base 32.
pub(crate) const REFERENCE_LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A token as whoever it is for has it. Only its hash is stored.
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
            Self::Recovery => "hk_recover_",
            Self::Browser => "hk_browser_",
            Self::Front => "hk_front_",
            Self::ProxyKey => "hk_proxy_",
            Self::Agent => "hk_agent_",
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
            Self::Recovery => "recovery",
            Self::Browser => "browser",
            Self::Front => "front check",
            Self::ProxyKey => "proxy key",
            Self::Agent => "agent",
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

    /// One that somebody presents.
    pub fn presented(kind: TokenKind, presented: &str) -> Result<Self, WrongToken> {
        TokenHash::of_presented(kind, presented)?;
        Ok(Self(Zeroizing::new(presented.to_owned())))
    }

    /// What a page made for the holder of this cookie sends back, to show that it was that page.
    /// Another site can make the browser send the cookie, and cannot read or work out this.
    pub fn form_token(&self) -> String {
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.0.as_bytes());
        URL_SAFE_NO_PAD.encode(hmac::sign(&key, FORM))
    }

    /// The refresh token that takes this one's place. It is made of this one and of a salt that is
    /// stored beside its hash, so that an app that asks twice is given the same, and nobody can work
    /// it out who has only one of the two.
    pub fn next_refresh(&self, salt: &[u8; 32]) -> Self {
        let key = hmac::Key::new(hmac::HMAC_SHA256, salt);
        let mut made = hmac::Context::with_key(&key);
        made.update(REFRESH);
        made.update(self.0.as_bytes());
        let made = Zeroizing::new(URL_SAFE_NO_PAD.encode(made.sign()));
        let prefix = TokenKind::Refresh.prefix();
        Self(Zeroizing::new(format!("{prefix}{}", made.as_str())))
    }

    pub fn made_form_token(&self, presented: &str) -> bool {
        let made = self.form_token();
        constant_time::verify_slices_are_equal(made.as_bytes(), presented.as_bytes()).is_ok()
    }
}

/// What [`RandomToken::next_refresh`] takes, new for each token.
pub fn new_salt() -> Result<[u8; 32], LibraryFailed> {
    let mut salt = [0; 32];
    rand::fill(&mut salt)?;
    Ok(salt)
}

/// 160 random bits, as SAML wants them in the id of an answer. It is no secret.
pub fn new_answer_id() -> Result<[u8; 20], LibraryFailed> {
    let mut id = [0; 20];
    rand::fill(&mut id)?;
    Ok(id)
}

/// A number for a person to read out and an admin to find an entry by, such as `7F3K-20QX`. It is no
/// secret.
pub fn new_reference() -> Result<String, LibraryFailed> {
    let mut random = [0; 8];
    rand::fill(&mut random)?;
    Ok(reference(&random))
}

/// The same for what somebody can come back to, such as a page that is loaded again: the same number each
/// time. `what` says what that is, and has something random in it, or two would get the same.
pub fn reference_of(what: &str) -> String {
    reference(digest::digest(&digest::SHA256, format!("reference {what}").as_bytes()).as_ref())
}

fn reference(random: &[u8]) -> String {
    let letters = random.iter().take(8).filter_map(|byte| {
        let letter = REFERENCE_LETTERS.get(usize::from(byte % 32))?;
        Some(char::from(*letter))
    });
    let mut reference: String = letters.collect();
    reference.insert(4, '-');
    reference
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

    const KINDS: [TokenKind; 12] = [
        TokenKind::Key,
        TokenKind::Session,
        TokenKind::Code,
        TokenKind::Refresh,
        TokenKind::AppSecret,
        TokenKind::Invitation,
        TokenKind::Setup,
        TokenKind::Recovery,
        TokenKind::Browser,
        TokenKind::Front,
        TokenKind::ProxyKey,
        TokenKind::Agent,
    ];

    /// A group can be called what a link begins with.
    #[test]
    fn a_text_lets_somebody_in_with_a_whole_token_alone() {
        for kind in [TokenKind::Invitation, TokenKind::Session] {
            let token = RandomToken::new(kind).unwrap();
            let token = token.expose();
            let begun = &token[..token.len() - 1];
            for text in [format!("\"{token}\""), format!("{begun} {token}")] {
                assert!(TokenKind::lets_in_with(&text), "{text}");
            }
            let name = format!(
                "{} how to, and what comes after that is long too",
                kind.prefix()
            );
            for text in [name, format!("\"{begun}\"")] {
                assert!(!TokenKind::lets_in_with(&text), "{text}");
            }
        }
        let key = RandomToken::new(TokenKind::Key).unwrap();
        assert!(!TokenKind::lets_in_with(key.expose()));
    }

    /// Refusal R26: an agent is handed one of these without a person's word.
    #[test]
    fn whatever_lets_somebody_in_is_found_in_a_text_and_nothing_else() {
        for kind in KINDS {
            let token = RandomToken::new(kind).unwrap();
            let is_found = TokenKind::lets_in_with(token.expose());
            assert_eq!(is_found, kind.lets_somebody_in(), "{}", kind.prefix());
        }
    }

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
    fn a_form_token_belongs_to_one_cookie_and_does_not_give_it_away() {
        let new = || RandomToken::new(TokenKind::Browser).unwrap();
        let (mine, other) = (new(), new());
        let form = mine.form_token();
        assert!(mine.made_form_token(&form));
        let again = RandomToken::presented(TokenKind::Browser, mine.expose()).unwrap();
        assert!(again.made_form_token(&form));
        assert!(!other.made_form_token(&form));
        for wrong in ["", &form[1..], &format!("{form}A"), mine.expose()] {
            assert!(!mine.made_form_token(wrong));
        }
        assert_eq!(form.len(), RANDOM_LENGTH);
        // Nor is it what is stored of the cookie.
        assert_ne!(form, URL_SAFE_NO_PAD.encode(mine.hash().as_bytes()));
        assert!(RandomToken::presented(TokenKind::Session, mine.expose()).is_err());
    }

    #[test]
    fn the_next_refresh_token_takes_both_the_last_one_and_its_salt() {
        let new = || RandomToken::new(TokenKind::Refresh).unwrap();
        let (mine, other) = (new(), new());
        let (salt, another) = (new_salt().unwrap(), new_salt().unwrap());
        assert_ne!(salt, another);
        let next = mine.next_refresh(&salt);
        assert_eq!(next.expose(), mine.next_refresh(&salt).expose());
        let presented = TokenHash::of_presented(TokenKind::Refresh, next.expose());
        assert_eq!(presented.unwrap(), next.hash());
        for elsewhere in [
            mine.next_refresh(&another),
            other.next_refresh(&salt),
            next.next_refresh(&salt),
            new(),
        ] {
            assert_ne!(next.expose(), elsewhere.expose());
        }
        // Nor is it anything else that is made of a token.
        assert!(!next.expose().ends_with(&mine.form_token()));
        assert_ne!(next.expose(), mine.expose());
    }

    #[test]
    fn references_are_short_and_differ() {
        let made: std::collections::BTreeSet<_> =
            (0..500).map(|_| new_reference().unwrap()).collect();
        assert_eq!(made.len(), 500);
        let mut letters = std::collections::BTreeSet::new();
        for reference in &made {
            assert_eq!((reference.len(), reference.find('-')), (9, Some(4)));
            letters.extend(reference.replace('-', "").into_bytes());
        }
        let all: Vec<_> = letters.into_iter().collect();
        assert_eq!(all, REFERENCE_LETTERS);
    }

    #[test]
    fn debug_shows_no_secret() {
        let token = RandomToken::new(TokenKind::Key).unwrap();
        assert_eq!(format!("{token:?}"), "RandomToken(hidden)");
    }
}
