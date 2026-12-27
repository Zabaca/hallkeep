//! What may stand in a document, before it is signed.

use hallkeep_core::is_unseen;

/// Letters in the id of an app or of an organization here, which the standard sets.
const LONGEST_URI: usize = 1024;

/// Letters in what a person is called, which the standard sets for a permanent id.
pub const LONGEST_NAME: usize = 256;

/// What people read, as an app can take it. A line break of any kind becomes a space: node-saml turns
/// U+0085 and U+2028 into another one before it checks the signature, and then refuses it. Control
/// characters go, because a document cannot hold them. So does space at either end, which
/// python3-saml takes off by itself.
///
/// Two texts can come out the same, so nothing that decides who somebody is goes through here.
pub fn cleaned(sent: &str) -> String {
    let mut clean = String::with_capacity(sent.len());
    for letter in sent.chars() {
        match letter {
            '\t'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => clean.push(' '),
            '\u{fffe}' | '\u{ffff}' => {}
            letter if letter.is_control() => {}
            letter => clean.push(letter),
        }
    }
    clean.trim().to_owned()
}

/// Whether it says the same to every reader: nothing in it is unseen but a plain space inside, and
/// nothing is taken off at the ends.
pub fn is_plain(text: &str) -> bool {
    let fits = |letter: char| {
        letter == ' '
            || !(letter.is_control()
                || is_unseen(letter)
                || matches!(letter, '\u{fffe}' | '\u{ffff}'))
    };
    !text.is_empty() && text.trim() == text && text.chars().all(fits)
}

/// Whether it can be what a person is called.
pub fn is_name(text: &str) -> bool {
    is_plain(text) && text.chars().count() <= LONGEST_NAME
}

/// Whether it can be the id of an app, or of an organization here.
pub fn is_entity_id(text: &str) -> bool {
    is_plain(text) && !text.contains(' ') && text.chars().count() <= LONGEST_URI
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn what_people_read_keeps_its_letters_and_loses_what_breaks_a_signature() {
        for (sent, clean) in [
            ("Zoë Müller", "Zoë Müller"),
            ("Zoë\u{2028}Müller", "Zoë Müller"),
            ("Zoë\u{85}Müller\u{85}", "Zoë Müller"),
            ("a\r\nb\tc\u{b}d\u{c}e\u{2029}f", "a  b c d e f"),
            ("a\0b\u{1b}c\u{7f}d\u{9f}e\u{fffe}f\u{ffff}g", "abcdefg"),
            (" \u{a0}a b\u{3000} ", "a b"),
            ("\0 \u{85}", ""),
            // Whoever writes from right to left needs these.
            ("שלום\u{200f}!", "שלום\u{200f}!"),
            ("👩‍👩‍👧", "👩‍👩‍👧"),
        ] {
            assert_eq!(cleaned(sent), clean, "{sent:?}");
        }
    }

    #[test]
    fn what_someone_is_called_reads_the_same_to_everybody() {
        for good in [
            "zoë@example.com",
            "a b",
            "山田",
            "a&b<c>\"d'",
            &"é".repeat(256),
        ] {
            assert!(is_name(good), "{good:?}");
        }
        for bad in [
            "",
            " ",
            " a",
            "a ",
            "a\u{a0}b",
            "a\tb",
            "a\nb",
            "a\0b",
            "a\u{85}b",
            "a\u{2028}b",
            "a\u{200b}b",
            "a\u{200f}b",
            "a\u{202e}b",
            "a\u{ffff}b",
            &"é".repeat(257),
        ] {
            assert!(!is_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn an_id_of_an_app_has_no_space_and_an_end() {
        assert!(is_entity_id("https://wiki.example.com/saml?a=b"));
        assert!(is_entity_id(&"a".repeat(1024)));
        assert!(!is_entity_id(&"a".repeat(1025)));
        assert!(!is_entity_id("a b"));
        assert!(!is_entity_id(""));
    }

    proptest! {
        #[test]
        fn cleaning_twice_changes_nothing_more(sent in any::<String>()) {
            let clean = cleaned(&sent);
            prop_assert_eq!(cleaned(&clean), clean.clone());
            let breaks = clean.contains(['\u{85}', '\u{2028}', '\u{2029}']);
            let control = clean.chars().any(char::is_control);
            prop_assert!(!breaks && !control);
        }
    }
}
