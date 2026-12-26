//! What an app sends: names and values in the address or in a form. Nobody is known yet when it is
//! read, so nothing of it is trusted, and nothing of it is written down or shown before it is
//! [`cleaned`].

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_core::{CUT, LEFT_OUT, UNSEEN, encoded_again, fully_decoded};
use url::form_urlencoded;
use uuid::Uuid;

use crate::problem::Wrong;

/// The longest form that is read. What of it is kept has shorter limits: see `wanted`.
pub const LONGEST: usize = 16 * 1024;

/// Those of the parameters that mean something to us. Any other is passed over, as the standard asks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parameters {
    values: BTreeMap<&'static str, String>,
    /// Sent twice, or with characters in them that cannot be read. Their values are not read.
    faulty: Vec<&'static str>,
}

/// What cannot be seen, and what stands for bytes that are not UTF-8: an app would get something
/// else back than it sent.
fn cannot_be_read(letter: char) -> bool {
    letter.is_control() || letter == char::REPLACEMENT_CHARACTER
}

impl Parameters {
    pub fn read(sent: &[u8], known: &[&'static str]) -> Self {
        let mut read = Self::default();
        for (name, value) in form_urlencoded::parse(sent) {
            let Some(name) = known.iter().copied().find(|known| *known == name) else {
                continue;
            };
            // An empty one counts as not sent (RFC 6749, 3.1).
            if value.is_empty() || read.faulty.contains(&name) {
                continue;
            }
            if read.values.contains_key(name) || value.chars().any(cannot_be_read) {
                read.values.remove(name);
                read.faulty.push(name);
            } else {
                read.values.insert(name, value.into_owned());
            }
        }
        read
    }

    /// None when it was not sent, or not in a way that can be read.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    /// With this in the place of what was not sent.
    pub fn or(mut self, name: &'static str, value: &str) -> Self {
        if !self.faulty.contains(&name) {
            self.values.entry(name).or_insert_with(|| value.to_owned());
        }
        self
    }

    /// Whether this is all that was sent.
    pub fn is_only(&self, name: &str) -> bool {
        self.faulty.is_empty() && self.values.keys().all(|sent| *sent == name)
    }

    /// Those that were sent and could not be read.
    pub fn faulty(&self) -> impl Iterator<Item = &'static str> {
        self.faulty.iter().copied()
    }

    /// How many bytes each has.
    pub fn lengths(&self) -> impl Iterator<Item = (&'static str, usize)> {
        self.values.iter().map(|(name, value)| (*name, value.len()))
    }

    /// Whether all of them can be read.
    pub fn whole(&self) -> Result<(), Wrong> {
        self.faulty.first().map_or(Ok(()), |name| {
            Err(Wrong::unreadable(format!(
                "The parameter {name} was sent twice, or holds characters that cannot be read. Send it once, as UTF-8."
            ))
            .sent(name))
        })
    }
}

/// How much of what an app sent is written down.
const SHOWN: usize = 500;

/// Marks that cannot be seen, or that turn the direction of writing, with which a text can look like
/// another.
fn is_hidden(letter: char) -> bool {
    letter.is_control()
        || matches!(letter, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// What an app sent, as the audit log may hold it: cut, without hidden characters, and not at all
/// when there is something in it that looks like one of our secrets.
pub fn cleaned(sent: &str) -> String {
    if sent.contains("hk_") {
        return "(left out, because it can hold a secret)".to_owned();
    }
    let mut shown: String = sent
        .chars()
        .filter(|letter| !is_hidden(*letter))
        .take(SHOWN)
        .collect();
    if sent.chars().nth(SHOWN).is_some() {
        shown.push_str(CUT);
    }
    shown
}

/// What stands between the words of a list. The standard has a space, and the others are mistakes that
/// apps make, such as to encode a list twice.
const BETWEEN: [&str; 6] = [" ", ",", ";", "+", "%20", "%2B"];

/// Those words that are known here, and of any other only that there was one and how long it was. What
/// an app sends in a wrong place can be a secret, and whoever reads the log, often a program, reads
/// nothing in it that a stranger wrote.
pub fn known_words(sent: &str, known: &[&str]) -> String {
    let word = |word: &str| {
        let is_known = |one: &&str| one.eq_ignore_ascii_case(word);
        if word.is_empty() || known.iter().any(is_known) {
            word.to_owned()
        } else {
            format!("(unknown, {} characters)", word.chars().count())
        }
    };
    let (mut shown, mut rest) = (String::new(), sent);
    let first_mark = |text: &str| {
        let marks = BETWEEN.into_iter();
        let marks = marks.filter_map(|mark| text.find(mark).map(|at| (at, mark)));
        marks.min()
    };
    while let Some((ends, mark)) = first_mark(rest) {
        let (before, after) = rest.split_at(ends);
        shown.push_str(&word(before));
        shown.push_str(mark);
        rest = after.strip_prefix(mark).unwrap_or_default();
    }
    shown + &word(rest)
}

/// What apps call the pages that people come back to. A part of a path is kept when it is one of these:
/// it is then our own word that is written down, and not what an app sent.
const USUAL_WORDS: &[&str] = &[
    "_hallkeep",
    "api",
    "auth",
    "authenticate",
    "authorize",
    "authorized",
    "back",
    "callback",
    "callbacks",
    "cb",
    "code",
    "connect",
    "generic",
    "generic_oauth",
    "google",
    "hallkeep",
    "identity",
    "index.html",
    "keycloak",
    "login",
    "logged-out",
    "logout",
    "oauth",
    "oauth2",
    "oauth2callback",
    "oidc",
    "openid",
    "openid-connect",
    "openid_connect",
    "redirect",
    "return",
    "session",
    "sessions",
    "sign-in",
    "sign-out",
    "signed-out",
    "signin",
    "signin-oidc",
    "signout",
    "signout-callback-oidc",
    "sso",
    "user",
    "users",
    "v1",
    "v2",
    "web",
];

/// The same for names in a query. Their values are left out.
const USUAL_NAMES: &[&str] = &[
    "client",
    "code",
    "key",
    "lang",
    "next",
    "provider",
    "redirect",
    "return_to",
    "state",
    "tenant",
    "token",
];

/// An address that is not one of these, as the audit log may hold it. A password, a code or a token can
/// stand anywhere in it, written as numbers too, so this keeps what is known to be harmless and leaves
/// out the rest, with [`LEFT_OUT`] in its place: the scheme, the host and the port, and of the path and
/// the query what a registered address has too or [`USUAL_WORDS`]. That is what most mistakes are
/// made of: a slash, another scheme or port, a capital letter, or the path of another version of the app.
///
/// Whatever else was changed leaves a mark as well, so an address that was not registered never becomes
/// one that is.
pub fn cleaned_address(sent: &str, registered: &[String]) -> String {
    let is_unseen = |letter: char| is_hidden(letter) || letter.is_whitespace();
    let seen: String = sent.chars().filter(|letter| !is_unseen(*letter)).collect();
    let known = Known::of(registered);
    let shown = match encoded_again(&seen) {
        None => known.shown(&seen),
        Some((address, times)) => (0..times).fold(known.shown(&address), |text, _| {
            form_urlencoded::byte_serialize(text.as_bytes()).collect()
        }),
    };
    let unseen = if sent.chars().any(is_unseen) {
        UNSEEN
    } else {
        ""
    };
    match shown.char_indices().nth(SHOWN) {
        Some((ends, _)) => {
            let (shown, _) = shown.split_at(ends);
            format!("{shown}{unseen}{CUT}")
        }
        None => format!("{shown}{unseen}"),
    }
}

/// What can be written down of an address, because the app's own addresses have it, in small letters.
struct Known {
    schemes: BTreeSet<String>,
    hosts: BTreeSet<String>,
    words: BTreeSet<String>,
    names: BTreeSet<String>,
    /// A name with its value, just as it is registered.
    pairs: BTreeSet<String>,
}

impl Known {
    fn of(registered: &[String]) -> Self {
        let mut known = Self {
            schemes: ["http", "https"].map(str::to_owned).into(),
            hosts: BTreeSet::new(),
            words: USUAL_WORDS.iter().map(|word| (*word).to_owned()).collect(),
            names: USUAL_NAMES.iter().map(|name| (*name).to_owned()).collect(),
            pairs: BTreeSet::new(),
        };
        for address in registered {
            let (address, query) = address.split_once('?').unwrap_or((address, ""));
            for pair in query.split('&') {
                let name = pair.split_once('=').map_or(pair, |(name, _)| name);
                known.names.insert(name.to_ascii_lowercase());
                known.pairs.insert(pair.to_owned());
            }
            let (scheme, rest) = address.split_once(':').unwrap_or(("", address));
            known.schemes.insert(scheme.to_ascii_lowercase());
            let rest = rest.strip_prefix("//").map_or(rest, |rest| {
                let (host, path) = split_before(rest, '/');
                known.hosts.insert(host.to_ascii_lowercase());
                known.hosts.insert(without_port(host).to_ascii_lowercase());
                path
            });
            let words = rest.split('/').map(str::to_ascii_lowercase);
            known.words.extend(words);
        }
        // Without its scheme an address begins with the host, or with two slashes and the host.
        known.words.extend(known.hosts.iter().cloned());
        known
    }

    fn shown(&self, address: &str) -> String {
        let (address, fragment) = split_before(address, '#');
        let (address, query) = split_before(address, '?');
        let begins = match address.split_once("://") {
            Some((scheme, rest)) => {
                let (place, path) = split_before(rest, '/');
                Some((self.scheme(scheme), "://", self.place(place), path))
            }
            // An app on a phone can have `com.example.app:/callback`.
            None => address.split_once(':').and_then(|(scheme, path)| {
                let is_known = self.schemes.contains(&scheme.to_ascii_lowercase());
                is_known.then(|| (scheme.to_owned(), ":", String::new(), path))
            }),
        };
        let (mut shown, path) = match begins {
            Some((scheme, mark, place, path)) => (format!("{scheme}{mark}{place}"), path),
            // It is no whole address, and only a host that is known can be told from a password.
            None => {
                let (place, path) = split_before(address, '/');
                let (before, host) = place
                    .rsplit_once('@')
                    .map_or(("", place), |(_, host)| (BEFORE_HOST, host));
                (format!("{before}{}", self.word(host)), path)
            }
        };
        let words = path.split('/').map(|word| self.word(word));
        shown.push_str(&words.collect::<Vec<_>>().join("/"));
        if let Some(query) = query.strip_prefix('?') {
            let pairs = query.split('&').map(|pair| self.pair(pair));
            shown.push('?');
            shown.push_str(&pairs.collect::<Vec<_>>().join("&"));
        }
        if !fragment.is_empty() {
            shown.push('#');
            shown.push_str(LEFT_OUT);
        }
        shown
    }

    fn scheme(&self, scheme: &str) -> String {
        if self.schemes.contains(&scheme.to_ascii_lowercase()) {
            scheme.to_owned()
        } else {
            LEFT_OUT.to_owned()
        }
    }

    /// The host and the port, with whatever is before them only told to be there.
    fn place(&self, place: &str) -> String {
        let (before, place) = place
            .rsplit_once('@')
            .map_or(("", place), |(_, place)| (BEFORE_HOST, place));
        let host = without_port(place);
        let port = place.strip_prefix(host).unwrap_or_default();
        let is_name = |byte: u8| byte.is_ascii_alphanumeric() || b"-.".contains(&byte);
        let is_number = |byte: u8| byte.is_ascii_hexdigit() || b"[:]".contains(&byte);
        let host =
            if host.bytes().all(is_name) || host.starts_with('[') && host.bytes().all(is_number) {
                host.to_owned()
            } else {
                begins_with(&self.hosts, host, is_name)
            };
        let is_port = |port: &str| port.len() <= 5 && port.bytes().all(|one| one.is_ascii_digit());
        let port = match port.strip_prefix(':') {
            Some(number) if !is_port(number) => format!(":{LEFT_OUT}"),
            _ => port.to_owned(),
        };
        format!("{before}{host}{port}")
    }

    /// A part of a path.
    fn word(&self, word: &str) -> String {
        let is_known = |word: &str| {
            let word = word.to_ascii_lowercase();
            self.words.contains(&word) || matches!(word.as_str(), "" | "." | "..")
        };
        if is_known(word) || is_known(&fully_decoded(word)) {
            return word.to_owned();
        }
        let is_letter = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte);
        begins_with(&self.words, word, is_letter)
    }

    fn pair(&self, pair: &str) -> String {
        if pair.is_empty() || self.pairs.contains(pair) {
            return pair.to_owned();
        }
        match pair.split_once('=') {
            Some((name, _)) if self.names.contains(&name.to_ascii_lowercase()) => {
                format!("{name}={LEFT_OUT}")
            }
            // It may be a value that has no name.
            _ => LEFT_OUT.to_owned(),
        }
    }
}

/// What stands for a name or a password before a host.
const BEFORE_HOST: &str = "...@";

/// The beginning of a text up to the first letter that is another, when that much of it is known, and
/// that something came after it.
fn begins_with(known: &BTreeSet<String>, text: &str, is: impl Fn(u8) -> bool) -> String {
    let (begins, _) = text.split_at(text.bytes().position(|byte| !is(byte)).unwrap_or(0));
    if known.contains(&begins.to_ascii_lowercase()) {
        format!("{begins}{LEFT_OUT}")
    } else {
        LEFT_OUT.to_owned()
    }
}

/// What comes before the first of these marks, and the mark with what comes after it.
fn split_before(text: &str, mark: char) -> (&str, &str) {
    text.split_at(text.find(mark).unwrap_or(text.len()))
}

/// The colons of an address like `[::1]` are not before a port.
fn without_port(place: &str) -> &str {
    let bracket = place.rfind(']').unwrap_or(0);
    let (host, port) = place.split_at(bracket);
    let host_ends = bracket + port.find(':').unwrap_or(port.len());
    place.get(..host_ends).unwrap_or(host)
}

/// The client_id that an app sent, as the log may hold it. Apps are set up with the secret in its place,
/// so one that is not made as ours are is not written down.
pub fn cleaned_client_id(sent: &str) -> String {
    let is_ours = sent.len() == 36 && Uuid::try_parse(sent).is_ok();
    match sent {
        "" => String::new(),
        _ if is_ours => sent.to_owned(),
        _ => "(left out, because no client_id of Hallkeep looks like it)".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const KNOWN: &[&str] = &["state", "nonce"];

    #[test]
    fn what_is_sent_twice_or_cannot_be_read_is_not_read() {
        let read = |sent: &[u8]| Parameters::read(sent, KNOWN);
        let good = read("state=a%20b%C3%A4ä&nonce=c&other=d&other=e&other=%FF".as_bytes());
        assert_eq!(
            (good.get("state"), good.get("nonce")),
            (Some("a bää"), Some("c"))
        );
        assert!(good.get("other").is_none() && good.whole().is_ok());
        assert_eq!(
            good.lengths().collect::<Vec<_>>(),
            [("nonce", 1), ("state", 7)]
        );
        for bad in [
            &b"state=a&state=a"[..],
            b"state=a&state=b&state=c",
            b"state=%00",
            b"state=a%0d%0ab",
            b"state=%00&state=a",
            // Not UTF-8, written both ways, and cut in the middle of a letter.
            b"state=a%FFb",
            b"state=a\xffb",
            b"state=%C3",
        ] {
            assert!(read(bad).get("state").is_none(), "{bad:?}");
            assert!(
                read(bad)
                    .whole()
                    .unwrap_err()
                    .detail
                    .contains("parameter state")
            );
        }
        assert_eq!(read(b"state=&state=a").get("state"), Some("a"));
        assert_eq!(read(b"state=").get("state"), None);
    }

    #[test]
    fn what_is_written_down_is_cut_and_holds_no_secret() {
        assert_eq!(
            cleaned("https://a.example.com/b"),
            "https://a.example.com/b"
        );
        assert_eq!(cleaned("a\u{202e}b\nc\u{200b}\0"), "abc");
        assert_eq!(cleaned(&"ä".repeat(500)), "ä".repeat(500));
        assert_eq!(
            cleaned(&"ä".repeat(501)),
            format!("{} (cut)", "ä".repeat(500))
        );
        assert!(!cleaned("https://a.example.com?code=hk_code_abc").contains("abc"));
    }

    #[test]
    fn an_address_is_written_down_without_what_can_be_a_secret() {
        let registered = [
            "https://wiki.example.com/callback".to_owned(),
            "https://wiki.example.com/back?tenant=7&b".to_owned(),
            "com.example.wiki:/back".to_owned(),
        ];
        for (sent, kept) in [
            (
                "https://wiki.example.com/callback/",
                "https://wiki.example.com/callback/",
            ),
            (
                "https://wiki.example.com/@robin",
                "https://wiki.example.com/...",
            ),
            (
                "http://WIKI.example.com:8443/Callback",
                "http://WIKI.example.com:8443/Callback",
            ),
            (
                "https://wiki.example.com/oauth/%63allback",
                "https://wiki.example.com/oauth/%63allback",
            ),
            (
                "https://wiki.example.com/callback/%2e%2e/admin",
                "https://wiki.example.com/callback/%2e%2e/...",
            ),
            (
                "https://robin:hush@wiki.example.com/back",
                "https://...@wiki.example.com/back",
            ),
            (
                "https://robin:hush@x@wiki.example.com",
                "https://...@wiki.example.com",
            ),
            ("https://robin:hush/callback", "https://robin:.../callback"),
            ("https://[::1]:80/back", "https://[::1]:80/back"),
            ("https://[hush]:80/back", "https://...:80/back"),
            (
                "hush://wiki.example.com/back",
                "...://wiki.example.com/back",
            ),
            ("com.example.wiki:/Back", "com.example.wiki:/Back"),
            ("com.example.hush:/back", ".../back"),
            ("https:\\\\robin:hush@wiki.example.com", "https:..."),
            (
                "robin:hush@wiki.example.com/back?b",
                "...@wiki.example.com/back?b",
            ),
            ("wiki.example.com/callback", "wiki.example.com/callback"),
            ("//wiki.example.com/callback", "//wiki.example.com/callback"),
            ("//hush/callback", "//.../callback"),
            ("/callback", "/callback"),
            ("hush", "..."),
            (
                "https://wiki.example.com/back?token=hush&c",
                "https://wiki.example.com/back?token=...&...",
            ),
            (
                "https://wiki.example.com/back?hush=1",
                "https://wiki.example.com/back?...",
            ),
            (
                "https://wiki.example.com/back?tenant=7&b",
                "https://wiki.example.com/back?tenant=7&b",
            ),
            (
                "https://wiki.example.com/back?tenant=8",
                "https://wiki.example.com/back?tenant=...",
            ),
            (
                "https://wiki.example.com/back#hush",
                "https://wiki.example.com/back#...",
            ),
            (
                "https://wiki.example.com/back?b=c#hush?d",
                "https://wiki.example.com/back?b=...#...",
            ),
            (
                "https%3A%2F%2Fwiki.example.com%2Fback",
                "https%3A%2F%2Fwiki.example.com%2Fback",
            ),
            (
                "https%253A%252F%252Fwiki.example.com%252Fhush",
                "https%253A%252F%252Fwiki.example.com%252F...",
            ),
            (
                "https%3A%2F%2Fwiki.example.com%3Ftoken%3Dhush",
                "https%3A%2F%2Fwiki.example.com%3Ftoken%3D...",
            ),
            (
                "https%3a%2f%2frobin%3Ahush%40wiki.example.com",
                "https%3A%2F%2F...%40wiki.example.com",
            ),
            (
                "https://wiki.example.com/callback ",
                "https://wiki.example.com/callback (with something that cannot be seen)",
            ),
            (
                "https://wiki.example.com/call\u{200b}back",
                "https://wiki.example.com/callback (with something that cannot be seen)",
            ),
            ("", ""),
        ] {
            assert_eq!(cleaned_address(sent, &registered), kept, "{sent}");
        }
    }

    #[test]
    fn of_a_list_only_the_words_that_are_known_are_kept() {
        for (sent, kept) in [
            ("", ""),
            ("OpenID email", "OpenID email"),
            ("openid,email", "openid,email"),
            (
                "openid%20email+hush",
                "openid%20email+(unknown, 4 characters)",
            ),
            (" h\u{fc}sh  email", " (unknown, 4 characters)  email"),
            ("openid2", "(unknown, 7 characters)"),
            (
                "<img src=x>",
                "(unknown, 4 characters) (unknown, 6 characters)",
            ),
        ] {
            assert_eq!(known_words(sent, &["openid", "email"]), kept);
        }
    }

    #[test]
    fn a_long_address_is_cut_and_says_so() {
        let sent = format!("https://wiki.example.com{}", "/callback".repeat(500));
        let written = cleaned_address(&sent, &[]);
        assert_eq!(written.chars().count(), SHOWN + CUT.len());
        assert!(written.ends_with(CUT));
        let hidden = cleaned_address(&format!("{sent}\u{200b}"), &[]);
        assert!(hidden.ends_with(&format!("{UNSEEN}{CUT}")));
    }

    #[test]
    fn a_mark_that_is_written_as_a_number_hides_no_secret() {
        let registered = ["https://wiki.example.com/callback".to_owned()];
        for sent in [
            "https://wiki.example.com/callback;jsessionid=HUSH",
            "https://wiki.example.com/callback%3Ftoken%3DHUSH",
            "https://wiki.example.com%2Fcallback%3Ftoken%3DHUSH",
            "https://wiki.example.com/callback%23access_token%3DHUSH",
            "https://robin%3AHUSH%40wiki.example.com/callback",
            "https://wiki.example.com/callback/HUSH",
            "https://wiki.example.com/callback%253Ftoken%253DHUSH",
            "https%253A%252F%252Fwiki.example.com%252Fcallback%25253FHUSH",
        ] {
            let written = cleaned_address(sent, &registered);
            assert!(!written.contains("HUSH"), "{written}");
        }
        // The word is known, and what stood after it is said to have been there.
        let after = "https://wiki.example.com/callback;jsessionid=HUSH";
        assert_eq!(
            cleaned_address(after, &registered),
            "https://wiki.example.com/callback..."
        );
    }

    /// An app that has the two the wrong way round sends its secret as the client_id.
    #[test]
    fn a_secret_in_the_place_of_the_client_id_is_not_written_down() {
        let ours = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";
        assert_eq!(cleaned_client_id(ours), ours);
        assert_eq!(cleaned_client_id(""), "");
        for secret in [
            "HUSH".to_owned(),
            format!("{ours}HUSH"),
            ours.replace('-', ""),
            format!("{{{ours}}}"),
        ] {
            assert!(cleaned_client_id(&secret).starts_with("(left out"));
        }
    }

    proptest! {
        /// Wherever it stands, and however often the address or a part of it was encoded. In the place
        /// of the host nothing can be told from one.
        #[test]
        fn a_secret_in_an_address_is_never_written_down(
            before in "[a-z:/?#@=&;%]{0,12}", after in "[a-z:/?#@=&;%]{0,12}",
            place in 0..5, times in 0..4,
        ) {
            let secret = format!("{before}HUSH{after}");
            let secret: String = (0..times).fold(secret, |text, _| {
                form_urlencoded::byte_serialize(text.as_bytes()).collect()
            });
            let sent = match place {
                0 => format!("https://{secret}@wiki.example.com/a"),
                1 => format!("https://wiki.example.com/{secret}"),
                2 => format!("https://wiki.example.com/a?{secret}"),
                3 => format!("https://wiki.example.com/a#{secret}"),
                _ => format!("https://wiki.example.com/a?b=c{secret}"),
            };
            // A slash in it ends the host, and then it stands there.
            let ends = |text: &str| text.contains(['/', '?', '#']);
            prop_assume!(place != 0 || times > 0 || !ends(&before) && !ends(&after));
            let written = cleaned_address(&sent, &["https://wiki.example.com/a?b=c".to_owned()]);
            prop_assert!(!written.contains("HUSH"), "{} of {}", written, sent);
        }

        /// What was refused is never written down as an address that would have been right.
        #[test]
        fn no_address_becomes_a_registered_one(
            sent in "(https://wiki\\.example\\.com/callback|https%3A%2F%2Fwiki.example.com%2Fcallback)?[a-z/ ?#%.\u{200b}]{0,6}",
            any in "\\PC{0,40}",
        ) {
            let registered = ["https://wiki.example.com/callback".to_owned()];
            for sent in [sent, any] {
                let written = cleaned_address(&sent, &registered);
                prop_assert_eq!(written == registered[0], sent == registered[0], "{}", sent);
            }
        }
    }
}
