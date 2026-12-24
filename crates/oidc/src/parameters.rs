//! What an app sends: names and values in the address or in a form. Nobody is known yet when it is
//! read, so nothing of it is trusted, and nothing of it is written down or shown before it is
//! [`cleaned`].

use std::collections::BTreeMap;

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
        shown.push_str(" (cut)");
    }
    shown
}

#[cfg(test)]
mod tests {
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
}
