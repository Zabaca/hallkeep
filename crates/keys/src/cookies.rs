//! The cookies a browser holds a token in, written and read in one place.

use crate::{RandomToken, TokenKind};

/// How an installation's cookies are written, which its issuer decides.
#[derive(Clone, Copy, Debug)]
pub struct Cookies {
    /// Whether the browser keeps them to `https`. Only an issuer on the machine itself is without.
    secure: bool,
}

impl Cookies {
    /// Over `https`, `__Host-` makes the browser refuse one that another host set, or that came over
    /// plain `http`. Browsers do not agree on whether `http://localhost` may have such cookies, so
    /// there they are plain.
    pub fn of(issuer: &str) -> Self {
        Self {
            secure: !issuer.starts_with("http://"),
        }
    }

    fn name(self, kind: TokenKind) -> String {
        let start = if self.secure { "__Host-" } else { "" };
        format!("{start}{}", kind.prefix().trim_end_matches('_'))
    }

    /// The value of `Set-Cookie`. It lasts until the browser is closed: how long a session is good
    /// for is decided here and not there.
    pub fn set(self, kind: TokenKind, token: &RandomToken) -> String {
        let secure = if self.secure { "; Secure" } else { "" };
        format!(
            "{}={}; Path=/; HttpOnly; SameSite=Lax{secure}",
            self.name(kind),
            token.expose()
        )
    }

    /// The value of `Set-Cookie` that takes it away.
    pub fn clear(self, kind: TokenKind) -> String {
        let secure = if self.secure { "; Secure" } else { "" };
        format!(
            "{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}",
            self.name(kind)
        )
    }

    /// The token in the values of `Cookie`. None also when there are two, because one of them was
    /// put there by someone else and nothing says which.
    pub fn read<'a>(
        self,
        headers: impl IntoIterator<Item = &'a str>,
        kind: TokenKind,
    ) -> Option<RandomToken> {
        let name = self.name(kind);
        let mut found = headers
            .into_iter()
            .flat_map(|header| header.split(';'))
            .filter_map(|cookie| cookie.trim_matches([' ', '\t']).split_once('='))
            .filter(|(named, _)| *named == name);
        let (_, value) = found.next()?;
        if found.next().is_some() {
            return None;
        }
        RandomToken::presented(kind, value).ok()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::string_slice, reason = "a test may panic")]

    use super::*;

    const KIND: TokenKind = TokenKind::Session;

    #[test]
    fn a_cookie_is_kept_to_its_host_and_from_scripts() {
        let token = RandomToken::new(KIND).unwrap();
        let shown = token.expose();
        let cookies = Cookies::of("https://login.example.com");
        assert_eq!(
            cookies.set(KIND, &token),
            format!("__Host-hk_session={shown}; Path=/; HttpOnly; SameSite=Lax; Secure")
        );
        assert_eq!(
            cookies.clear(KIND),
            "__Host-hk_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure"
        );
        let cookies = Cookies::of("http://localhost:8080");
        assert_eq!(
            cookies.set(KIND, &token),
            format!("hk_session={shown}; Path=/; HttpOnly; SameSite=Lax")
        );
        assert!(!cookies.clear(KIND).contains("Secure"));
        let browser = cookies.clear(TokenKind::Browser);
        assert!(browser.starts_with("hk_browser=;"));
    }

    #[test]
    fn a_cookie_is_read_among_others_and_only_when_it_is_certain() {
        let cookies = Cookies::of("https://login.example.com");
        let token = RandomToken::new(KIND).unwrap();
        let mine = format!("__Host-hk_session={}", token.expose());
        let read = |headers: &[&str]| {
            let found = cookies.read(headers.iter().copied(), KIND);
            found.is_some_and(|found| found.hash() == token.hash())
        };
        assert!(read(&[&mine]));
        assert!(read(&["a=b", &format!("c; {mine} ; d=e")]));
        // Without the prefix, another host of the domain can have set it.
        let plain = mine.trim_start_matches("__Host-");
        for headers in [
            &[][..],
            &["__Host-hk_session"],
            &["__Host-hk_session="],
            &[plain],
            &[&mine[..mine.len() - 1]],
            &[&format!("{mine}; {mine}")],
            &[&mine, "__Host-hk_session=other"],
            &["__Host-hk_session=other", &mine],
        ] {
            assert!(!read(headers), "{headers:?}");
        }
        assert!(cookies.read([mine.as_str()], TokenKind::Browser).is_none());
    }
}
