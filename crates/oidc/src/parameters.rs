//! What an app sends: names and values in the address or in a form. Nobody is known yet when it is
//! read, so nothing of it is trusted, and nothing of it is written down or shown before it is
//! [`cleaned`].

use std::collections::BTreeMap;

use hallkeep_core::{CUT, LEFT_OUT};
use url::form_urlencoded;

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

/// An address that is not one of these, as the audit log may hold it. What stands before an `@`, after
/// a `#`, or behind a name in the query can be somebody's password or token, and says nothing of why the
/// address is wrong, unless one that is registered has the same.
///
/// Like the comparison itself, this takes nothing apart in the way a browser does: it cuts at the marks
/// that are there.
pub fn cleaned_address(sent: &str, registered: &[String]) -> String {
    // Written for an address a second time, the marks are numbers.
    if !sent.contains("://") {
        let marks = sent.to_ascii_lowercase();
        let first = ["%3f", "%23", "?", "#"]
            .iter()
            .filter_map(|mark| marks.find(mark));
        let ends = first.min().unwrap_or(sent.len());
        let (marks, _) = marks.split_at(ends);
        let begins = ["%40", "@"]
            .iter()
            .filter_map(|mark| marks.rfind(mark))
            .max();
        let (address, rest) = sent.split_at(ends);
        let (before, address) = address.split_at(begins.unwrap_or(0));
        let left_out = |part: &str| if part.is_empty() { "" } else { LEFT_OUT };
        return cleaned(&format!("{}{address}{}", left_out(before), left_out(rest)));
    }
    let (address, fragment) = match sent.split_once('#') {
        Some((address, _)) => (address, format!("#{LEFT_OUT}")),
        None => (sent, String::new()),
    };
    let (address, query) = match address.split_once('?') {
        Some((address, query)) => (address, format!("?{}", names_of(query, registered))),
        None => (address, String::new()),
    };
    let (scheme, rest) = match address.split_once("://") {
        Some((scheme, rest)) => (format!("{scheme}://"), rest),
        None => (String::new(), address),
    };
    let ends = rest.find(['/', '\\']).unwrap_or(rest.len());
    let (place, path) = rest.split_at(ends);
    let place = match place.rsplit_once('@') {
        Some((_, host)) => format!("{LEFT_OUT}@{host}"),
        None => place.to_owned(),
    };
    cleaned(&format!("{scheme}{place}{path}{query}{fragment}"))
}

/// A query with the names that are in it, and only those values that a registered address has too.
fn names_of(query: &str, registered: &[String]) -> String {
    let known: Vec<&str> = registered
        .iter()
        .filter_map(|address| address.split_once('?'))
        .flat_map(|(_, query)| query.split('&'))
        .collect();
    let shown = query.split('&').map(|pair| {
        if pair.is_empty() || known.contains(&pair) {
            return pair.to_owned();
        }
        match pair.split_once('=') {
            Some((name, _)) => format!("{name}={LEFT_OUT}"),
            // It may be a value that has no name.
            None => LEFT_OUT.to_owned(),
        }
    });
    shown.collect::<Vec<_>>().join("&")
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
        ];
        for (sent, kept) in [
            (
                "https://wiki.example.com/callback/",
                "https://wiki.example.com/callback/",
            ),
            (
                "https://wiki.example.com/@robin",
                "https://wiki.example.com/@robin",
            ),
            (
                "https://robin:hush@wiki.example.com/a",
                "https://...@wiki.example.com/a",
            ),
            (
                "https://robin:hush@x@wiki.example.com",
                "https://...@wiki.example.com",
            ),
            (
                "https:\\\\robin:hush@wiki.example.com",
                "...@wiki.example.com",
            ),
            (
                "robin:hush@wiki.example.com/a?b",
                "...@wiki.example.com/a...",
            ),
            (
                "https://wiki.example.com/a?token=hush&c",
                "https://wiki.example.com/a?token=...&...",
            ),
            (
                "https://wiki.example.com/a?hush",
                "https://wiki.example.com/a?...",
            ),
            (
                "https://wiki.example.com/a?tenant=7&b",
                "https://wiki.example.com/a?tenant=7&b",
            ),
            (
                "https://wiki.example.com/a?tenant=8",
                "https://wiki.example.com/a?tenant=...",
            ),
            (
                "https://wiki.example.com/a#hush",
                "https://wiki.example.com/a#...",
            ),
            (
                "https://wiki.example.com/a?b=c#hush?d",
                "https://wiki.example.com/a?b=...#...",
            ),
            (
                "https%3A%2F%2Fwiki.example.com%2Fa",
                "https%3A%2F%2Fwiki.example.com%2Fa",
            ),
            (
                "https%3A%2F%2Fwiki.example.com%3Ftoken%3Dhush",
                "https%3A%2F%2Fwiki.example.com...",
            ),
            (
                "https%3a%2f%2frobin%3Ahush%40wiki.example.com",
                "...%40wiki.example.com",
            ),
            ("", ""),
        ] {
            assert_eq!(cleaned_address(sent, &registered), kept, "{sent}");
        }
    }

    proptest! {
        /// Wherever in the parts that can hold one a secret stands, it is gone.
        #[test]
        fn a_secret_in_an_address_is_never_written_down(
            before in "[a-z]{0,5}", after in "[a-z&=]{0,9}", place in 0..4,
        ) {
            let secret = "HUSH";
            let sent = match place {
                0 => format!("https://{before}:{secret}@wiki.example.com/{after}"),
                1 => format!("https://wiki.example.com/a?{before}={secret}{after}"),
                2 => format!("https://wiki.example.com/a?{before}#{secret}{after}"),
                _ => format!("https://wiki.example.com/a?{after}&{secret}"),
            };
            let written = cleaned_address(&sent, &["https://wiki.example.com/a?b=c".to_owned()]);
            prop_assert!(!written.contains(secret), "{} of {}", written, sent);
        }
    }
}
