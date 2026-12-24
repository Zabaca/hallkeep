//! What an app sends: names and values in the address or in a form. Nobody is known yet when it is
//! read, so nothing of it is trusted, and nothing of it is written down or shown before it is
//! [`cleaned`].

use std::collections::BTreeMap;

use url::form_urlencoded;

/// More than any app sends with one request. The longest part is the app's own `state`.
pub const LONGEST: usize = 16 * 1024;

/// Those of the parameters that mean something to us. Any other is passed over, as the standard asks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parameters {
    values: BTreeMap<&'static str, String>,
    /// Sent twice, or with characters in them that cannot be seen. Their values are not read.
    faulty: Vec<&'static str>,
}

impl Parameters {
    pub fn read(sent: &str, known: &[&'static str]) -> Self {
        let mut read = Self::default();
        for (name, value) in form_urlencoded::parse(sent.as_bytes()) {
            let Some(name) = known.iter().copied().find(|known| *known == name) else {
                continue;
            };
            // An empty one counts as not sent (RFC 6749, 3.1).
            if value.is_empty() || read.faulty.contains(&name) {
                continue;
            }
            if read.values.contains_key(name) || value.chars().any(char::is_control) {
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

    /// One of those that cannot be read.
    pub fn faulty(&self) -> Option<&'static str> {
        self.faulty.first().copied()
    }

    /// The same again, without what means nothing to us.
    pub fn text(&self) -> String {
        form_urlencoded::Serializer::new(String::new())
            .extend_pairs(&self.values)
            .finish()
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
    use proptest::prelude::*;

    use super::*;

    const KNOWN: &[&str] = &["state", "nonce"];

    #[test]
    fn what_is_sent_twice_or_cannot_be_seen_is_not_read() {
        let read = |sent| Parameters::read(sent, KNOWN);
        let good = read("state=a%20b&nonce=c&other=d&other=e");
        assert_eq!(
            (good.get("state"), good.get("nonce")),
            (Some("a b"), Some("c"))
        );
        assert_eq!((good.get("other"), good.faulty()), (None, None));
        for bad in [
            "state=a&state=a",
            "state=a&state=b&state=c",
            "state=%00",
            "state=a%0d%0ab",
            "state=%00&state=a",
        ] {
            assert_eq!(
                (read(bad).get("state"), read(bad).faulty()),
                (None, Some("state")),
                "{bad}"
            );
        }
        assert_eq!(read("state=&state=a").get("state"), Some("a"));
        assert_eq!(read("state=").get("state"), None);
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

    proptest! {
        #[test]
        fn what_was_read_is_read_again_the_same(sent in "([a-z%&=+0-9]|state=|nonce=|&){0,60}") {
            let read = Parameters::read(&sent, KNOWN);
            let again = Parameters::read(&read.text(), KNOWN);
            prop_assert_eq!(&again.values, &read.values);
            prop_assert_eq!(again.faulty(), None);
        }
    }
}
