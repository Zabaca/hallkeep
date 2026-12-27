//! The cookies a browser holds a token in, written and read in one place.

use std::collections::BTreeMap;

use aws_lc_rs::digest;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use time::Duration;
use uuid::Uuid;

use crate::{LibraryFailed, RandomToken, TokenKind};

/// How many cookies one answer takes away at most. A browser can hold very many, whoever made it, and
/// a proxy in front gives up on an answer with too many headers. The next answer takes more, so they
/// go faster than they come.
const CLEARED_AT_ONCE: usize = 5;

/// How much of what somebody typed is kept, in bytes. More than any name that a page takes.
const MOST_TYPED: usize = 512;

/// How long it is kept: as long as it takes to sign in.
const TYPED_LASTS: Duration = Duration::minutes(15);

/// Whether the browser says that a page of `issuer` sent this. All of today's say so with every
/// change, so what says nothing is refused too. `origins` and `sites` are the values of all headers
/// `Origin` and `Sec-Fetch-Site`.
pub fn sent_by_own_page<'a>(
    issuer: &str,
    origins: impl IntoIterator<Item = &'a [u8]>,
    sites: impl IntoIterator<Item = &'a [u8]>,
) -> bool {
    let mut origins = origins.into_iter();
    let same_origin = origins.next() == Some(issuer.as_bytes()) && origins.next().is_none();
    same_origin && sites.into_iter().all(|site| site == b"same-origin")
}

/// The browser that a request is to be kept for while someone signs in.
///
/// One that shows no cookie gets one for this request alone. It may be opening several tabs at
/// once, and with one cookie for all of them the last would take the others' requests away. Such
/// cookies are as few as the requests that a browser may have: the oldest go with theirs.
pub struct KeptFor {
    cookies: Cookies,
    browser: [u8; 32],
    each: Vec<(Uuid, [u8; 32])>,
    new: Option<RandomToken>,
}

impl KeptFor {
    /// The hash that the request is kept under.
    pub fn browser(&self) -> [u8; 32] {
        self.browser
    }

    /// Those that the same browser's other requests are kept under.
    pub fn also(&self) -> Vec<[u8; 32]> {
        self.each.iter().map(|(_, browser)| *browser).collect()
    }

    /// The values of `Set-Cookie` to send once it is kept. `most` is how many a browser may have.
    pub fn set(&self, request: Uuid, lasts: Duration, most: usize) -> Vec<String> {
        const KIND: TokenKind = TokenKind::Browser;
        let Some(new) = &self.new else {
            return Vec::new();
        };
        // With the new one.
        let too_many = (self.each.len() + 1).saturating_sub(most);
        let oldest = self.each.iter().take(too_many.min(CLEARED_AT_ONCE));
        let mut all: Vec<_> = oldest
            .map(|(oldest, _)| self.cookies.clear_for(KIND, *oldest))
            .collect();
        all.push(self.cookies.set_for(KIND, request, new, lasts));
        all
    }
}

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

    /// A cookie of its own for one thing that a browser is in the middle of, so that tabs opened at
    /// once by a browser without any cookie do not take each other's. It goes by itself.
    pub fn set_for(
        self,
        kind: TokenKind,
        what: Uuid,
        token: &RandomToken,
        lasts: Duration,
    ) -> String {
        let secure = if self.secure { "; Secure" } else { "" };
        format!(
            "{}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{secure}",
            self.name_for(kind, what),
            token.expose(),
            lasts.whole_seconds()
        )
    }

    pub fn clear_for(self, kind: TokenKind, what: Uuid) -> String {
        let secure = if self.secure { "; Secure" } else { "" };
        format!(
            "{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}",
            self.name_for(kind, what)
        )
    }

    /// The token of the cookie that [`Cookies::set_for`] wrote, as [`Cookies::read`] does.
    pub fn read_for<'a>(
        self,
        headers: impl IntoIterator<Item = &'a str>,
        kind: TokenKind,
        what: Uuid,
    ) -> Option<RandomToken> {
        read(headers, &self.name_for(kind, what), kind)
    }

    /// The tokens of all cookies that [`Cookies::set_for`] wrote, with what each is for and in the
    /// order of that. As in [`Cookies::read`], what is there twice is not there.
    pub fn read_each<'a>(
        self,
        headers: impl IntoIterator<Item = &'a str>,
        kind: TokenKind,
    ) -> Vec<(Uuid, RandomToken)> {
        let start = format!("{}_", self.name(kind));
        let mut found = BTreeMap::new();
        for (name, value) in pairs(headers) {
            let what = name.strip_prefix(&start);
            if let Some(what) = what.and_then(|what| Uuid::try_parse(what).ok()) {
                let once = !found.contains_key(&what);
                found.insert(what, once.then_some(value));
            }
        }
        let read = |(what, value): (Uuid, Option<&str>)| {
            Some((what, RandomToken::presented(kind, value?).ok()?))
        };
        found.into_iter().filter_map(read).collect()
    }

    /// The browser that sent these values of `Cookie`, to keep a request for.
    pub fn keep_for<'a>(
        self,
        headers: impl IntoIterator<Item = &'a str>,
    ) -> Result<KeptFor, LibraryFailed> {
        const KIND: TokenKind = TokenKind::Browser;
        let headers: Vec<_> = headers.into_iter().collect();
        let (browser, new) = match self.read(headers.iter().copied(), KIND) {
            Some(known) => (*known.hash().as_bytes(), None),
            None => {
                let new = RandomToken::new(KIND)?;
                (*new.hash().as_bytes(), Some(new))
            }
        };
        let each = self.read_each(headers, KIND).into_iter();
        Ok(KeptFor {
            cookies: self,
            browser,
            each: each
                .map(|(what, token)| (what, *token.hash().as_bytes()))
                .collect(),
            new,
        })
    }

    /// Keeps what somebody typed on a page and would lose by having to sign in again. It is in their
    /// browser and never in an address or a log, and it is for `whose` alone. Gives the value of
    /// `Set-Cookie`, or nothing where there is nothing to keep.
    pub fn keep_typed(self, whose: &[u8], typed: &str) -> Option<String> {
        if typed.is_empty() || typed.len() > MOST_TYPED {
            return None;
        }
        let secure = if self.secure { "; Secure" } else { "" };
        Some(format!(
            "{}={}.{}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{secure}",
            self.typed_name(),
            mark_of(whose),
            URL_SAFE_NO_PAD.encode(typed),
            TYPED_LASTS.whole_seconds()
        ))
    }

    /// The value of `Set-Cookie` that takes it away.
    pub fn forget_typed(self) -> String {
        let secure = if self.secure { "; Secure" } else { "" };
        format!(
            "{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}",
            self.typed_name()
        )
    }

    /// What was kept, as the values of `Cookie` have it.
    pub fn typed<'a>(self, headers: impl IntoIterator<Item = &'a str>) -> Option<Typed> {
        let name = self.typed_name();
        let mut found = pairs(headers).filter(|(named, _)| *named == name);
        let (_, value) = found.next()?;
        let once = found.next().is_none();
        once.then(|| Typed(value.to_owned()))
    }

    fn typed_name(self) -> String {
        let start = if self.secure { "__Host-" } else { "" };
        format!("{start}hk_typed")
    }

    fn name_for(self, kind: TokenKind, what: Uuid) -> String {
        format!("{}_{}", self.name(kind), what.simple())
    }

    /// Whether this cookie is there more than once. No browser sends a cookie of ours twice, so
    /// someone else put one there.
    pub fn is_doubled<'a>(
        self,
        headers: impl IntoIterator<Item = &'a str>,
        kind: TokenKind,
    ) -> bool {
        let name = self.name(kind);
        pairs(headers).filter(|(named, _)| *named == name).count() > 1
    }

    /// The token in the values of `Cookie`. None also when there are two, because one of them was
    /// put there by someone else and nothing says which.
    pub fn read<'a>(
        self,
        headers: impl IntoIterator<Item = &'a str>,
        kind: TokenKind,
    ) -> Option<RandomToken> {
        read(headers, &self.name(kind), kind)
    }
}

/// What a browser kept of somebody's typing. It says nothing until it is known who asks.
pub struct Typed(String);

impl Typed {
    /// What was typed, if it was `whose`. Somebody else who signs in at the same browser is not shown
    /// it.
    pub fn by(&self, whose: &[u8]) -> Option<String> {
        let (mark, typed) = self.0.split_once('.')?;
        if mark != mark_of(whose) || typed.len() > MOST_TYPED * 2 {
            return None;
        }
        String::from_utf8(URL_SAFE_NO_PAD.decode(typed).ok()?).ok()
    }
}

/// Tells one from another without saying who.
fn mark_of(whose: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, whose))
}

fn read<'a>(
    headers: impl IntoIterator<Item = &'a str>,
    name: &str,
    kind: TokenKind,
) -> Option<RandomToken> {
    let mut found = pairs(headers).filter(|(named, _)| *named == name);
    let (_, value) = found.next()?;
    if found.next().is_some() {
        return None;
    }
    RandomToken::presented(kind, value).ok()
}

/// Every cookie there is, by name and value.
fn pairs<'a>(
    headers: impl IntoIterator<Item = &'a str>,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    headers
        .into_iter()
        .flat_map(|header| header.split(';'))
        .filter_map(|cookie| cookie.trim_matches([' ', '\t']).split_once('='))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::string_slice, reason = "a test may panic")]

    use super::*;

    const KIND: TokenKind = TokenKind::Session;

    #[test]
    fn what_was_typed_comes_back_to_who_typed_it_and_to_nobody_else() {
        let cookies = Cookies::of("https://login.example.com");
        let (robin, sam) = (Uuid::now_v7(), Uuid::now_v7());
        let (mine, theirs) = (robin.as_bytes().as_slice(), sam.as_bytes().as_slice());
        let typed = "Zoë's phone; the \"old\" one";
        let set = cookies.keep_typed(mine, typed).unwrap();
        for part in [
            "__Host-hk_typed=",
            "; HttpOnly",
            "; Secure",
            "; Max-Age=900",
        ] {
            assert!(set.contains(part), "{set}");
        }
        // Neither who it is nor what they typed is there to be read at a glance. A long word, since two
        // letters are in what is drawn by lot now and then.
        assert!(!set.contains("phone") && !set.contains(&robin.to_string()));
        let sent = set.split(';').next().unwrap();
        let kept = cookies.typed([sent]).unwrap();
        assert_eq!(kept.by(mine).as_deref(), Some(typed));
        assert_eq!(kept.by(theirs), None);
        // One that somebody else put beside it, and ones that make no sense.
        assert!(cookies.typed([sent, "__Host-hk_typed=other"]).is_none());
        for wrong in [
            "",
            "other",
            "a.b",
            &format!("{}!", sent.split_once('=').unwrap().1),
        ] {
            let sent = format!("__Host-hk_typed={wrong}");
            assert_eq!(cookies.typed([sent.as_str()]).unwrap().by(mine), None);
        }
        assert_eq!(cookies.keep_typed(mine, ""), None);
        assert_eq!(cookies.keep_typed(mine, &"a".repeat(MOST_TYPED + 1)), None);
    }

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

    /// Refusal R23.
    #[test]
    fn only_our_own_page_is_our_own() {
        const OURS: &str = "https://login.example.com";
        let sent = |origins: &[&'static str], sites: &[&'static str]| {
            let bytes =
                |all: &[&'static str]| all.iter().map(|one| one.as_bytes()).collect::<Vec<_>>();
            sent_by_own_page(OURS, bytes(origins), bytes(sites))
        };
        assert!(sent(&[OURS], &[]));
        assert!(sent(&[OURS], &["same-origin"]));
        for (origins, sites) in [
            (&[][..], &[][..]),
            (&[], &["same-origin"]),
            (&["null"], &[]),
            (&["https://login.example.com.evil.example"], &[]),
            (&["https://login.example.com:8443"], &[]),
            (&[OURS, OURS], &[]),
            (&[OURS], &["same-site"]),
            (&[OURS], &["cross-site"]),
            (&[OURS], &["same-origin", "cross-site"]),
        ] {
            assert!(!sent(origins, sites), "{origins:?} {sites:?}");
        }
    }

    #[test]
    fn a_browser_without_a_cookie_gets_one_for_each_request_and_the_oldest_goes() {
        let cookies = Cookies::of("https://login.example.com");
        let of_all = RandomToken::new(TokenKind::Browser).unwrap();
        let shown = cookies.set(TokenKind::Browser, &of_all);
        let known = cookies.keep_for([shown.as_str()]).unwrap();
        assert_eq!(known.browser(), *of_all.hash().as_bytes());
        assert_eq!(
            known.set(Uuid::from_u128(9), Duration::HOUR, 1),
            Vec::<String>::new()
        );

        let mut sent = Vec::new();
        for at in 1..=3 {
            let kept = cookies.keep_for(sent.iter().map(String::as_str)).unwrap();
            assert_eq!(kept.also().len(), sent.len());
            assert!(!kept.also().contains(&kept.browser()));
            let set = kept.set(Uuid::from_u128(at), Duration::HOUR, 2);
            assert_eq!(set.len(), if at == 3 { 2 } else { 1 });
            if let [cleared, _] = &set[..] {
                assert_eq!(
                    *cleared,
                    cookies.clear_for(TokenKind::Browser, Uuid::from_u128(1))
                );
            }
            sent.extend(set);
        }
    }

    #[test]
    fn a_browser_with_very_many_cookies_is_told_to_drop_a_few_at_a_time() {
        let cookies = Cookies::of("https://login.example.com");
        let mut sent: Vec<String> = (1..=100)
            .map(|at| {
                let token = RandomToken::new(TokenKind::Browser).unwrap();
                cookies.set_for(
                    TokenKind::Browser,
                    Uuid::from_u128(at),
                    &token,
                    Duration::HOUR,
                )
            })
            .collect();
        for (at, left) in (101..=130).zip((20..=96).rev().step_by(4)) {
            let kept = cookies.keep_for(sent.iter().map(String::as_str)).unwrap();
            let set = kept.set(Uuid::from_u128(at), Duration::HOUR, 20);
            assert_eq!(set.len(), 6);
            for cleared in set.iter().take(5) {
                let (name, _) = cleared.split_once('=').unwrap();
                sent.retain(|cookie| !cookie.starts_with(name));
            }
            sent.extend(set.last().cloned());
            assert_eq!(sent.len(), left);
        }
        assert_eq!(sent.len(), 20);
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

    #[test]
    fn what_a_browser_is_in_the_middle_of_has_a_cookie_of_its_own() {
        const BROWSER: TokenKind = TokenKind::Browser;
        let token = RandomToken::new(BROWSER).unwrap();
        let (one, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let cookies = Cookies::of("https://login.example.com");
        let name = "__Host-hk_browser_00000000000000000000000000000001";
        let shown = token.expose();
        assert_eq!(
            cookies.set_for(BROWSER, one, &token, Duration::HOUR),
            format!("{name}={shown}; Path=/; HttpOnly; SameSite=Lax; Max-Age=3600; Secure")
        );
        assert_eq!(
            cookies.clear_for(BROWSER, one),
            format!("{name}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure")
        );
        let plain = Cookies::of("http://localhost:8080");
        assert!(!plain.clear_for(BROWSER, one).contains("Secure"));
        let set = plain.set_for(BROWSER, one, &token, Duration::HOUR);
        assert!(set.starts_with("hk_browser_") && !set.contains("Secure"));

        let sent = format!("{name}={shown}");
        let read = |what| cookies.read_for([sent.as_str()], BROWSER, what);
        assert_eq!(read(one).unwrap().hash(), token.hash());
        assert!(read(other).is_none());
        assert!(cookies.read([sent.as_str()], BROWSER).is_none());

        let second = RandomToken::new(BROWSER).unwrap();
        let second = cookies.set_for(BROWSER, other, &second, Duration::HOUR);
        let (second, _) = second.split_once(';').unwrap();
        let plain = format!("__Host-hk_browser={shown}");
        let each = |sent: &[&str]| cookies.read_each(sent.iter().copied(), BROWSER).len();
        assert_eq!(each(&[&format!("{sent}; {second}"), &plain]), 2);
        let both = cookies.read_each([second, sent.as_str()], BROWSER);
        assert_eq!(
            both.iter().map(|(what, _)| *what).collect::<Vec<_>>(),
            [one, other]
        );
        assert_eq!(both[0].1.hash(), token.hash());
        assert_eq!(each(&[&sent, second, &sent]), 1);
        assert_eq!(each(&[&sent, &sent, &sent]), 0);
        assert_eq!(each(&[&plain, "__Host-hk_browser_x=a"]), 0);
        assert_eq!(each(&[&sent.replace("hk_browser_0", "hk_session_0")]), 0);
        assert_eq!(each(&[&format!("{name}=nonsense")]), 0);
    }
}
