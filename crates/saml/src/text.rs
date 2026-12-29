//! What may stand in a document, before it is signed.

use hallkeep_core::is_unseen;
use hallkeep_core::{CUT, LEFT_OUT};

/// Letters that are shown of what somebody else wrote.
const SHOWN: usize = 300;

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

/// Whether it can be the id of a customer's own server. People are found by it, so it ends by bytes. One with `{` in
/// it has a place to fill in, as `https://sts.windows.net/{tenantid}/`, and is nobody's.
pub fn is_their_id(text: &str) -> bool {
    is_entity_id(text) && text.len() <= LONGEST_URI && !text.contains(['{', '}'])
}

/// No more of it than a line in a log can have.
pub fn cut(text: &str) -> String {
    match text.char_indices().nth(SHOWN) {
        Some((ends, _)) => format!("{}{CUT}", text.split_at(ends).0),
        None => text.to_owned(),
    }
}

/// An address that anybody may have written, for a log and for a page: letters that no address has are
/// written as numbers (`%0A`), so nothing turns the writing around or ends the line. What stands
/// behind `?` or `#` is left out, since it can be a secret.
pub fn shown_address(sent: &str) -> String {
    let (kept, left_out) = match sent.find(['?', '#']) {
        Some(at) => (sent.split_at(at + 1).0, LEFT_OUT),
        None => (sent, ""),
    };
    let mut shown = String::new();
    // Each letter becomes one or more, so no more of them can be needed.
    for letter in kept.chars().take(SHOWN + 1) {
        if letter.is_ascii_graphic() && !"<>\"'`\\{}|^".contains(letter) {
            shown.push(letter);
        } else {
            let mut bytes = [0; 4];
            for byte in letter.encode_utf8(&mut bytes).bytes() {
                shown.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    cut(&format!("{shown}{left_out}"))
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

    #[test]
    fn an_address_that_anybody_wrote_is_shown_short_and_plain() {
        for (sent, shown) in [
            (
                "https://wiki.example.com/saml/%61",
                "https://wiki.example.com/saml/%61",
            ),
            (
                "https://wikí.example.com/",
                "https://wik%C3%AD.example.com/",
            ),
            ("https://a/\r\nb c", "https://a/%0D%0Ab%20c"),
            ("https://a/\u{202e}b", "https://a/%E2%80%AEb"),
            ("https://a/<script>\"'`", "https://a/%3Cscript%3E%22%27%60"),
            ("https://a/b?key=secret#c", "https://a/b?..."),
            ("https://a/b#key=secret?", "https://a/b#..."),
            ("", ""),
        ] {
            assert_eq!(shown_address(sent), shown);
        }
        let long = "a".repeat(SHOWN);
        assert_eq!(shown_address(&long), long);
        for longer in [format!("{long}a"), "a".repeat(64 * 1024)] {
            assert_eq!(shown_address(&longer), format!("{long}{CUT}"));
        }
        assert_eq!(cut(&"é".repeat(SHOWN + 1)), "é".repeat(SHOWN) + CUT);
    }

    proptest! {
        #[test]
        fn whatever_is_shown_of_an_address_is_one_short_line(sent in any::<String>()) {
            let shown = shown_address(&sent);
            prop_assert!(shown.bytes().all(|byte| byte.is_ascii_graphic() || byte == b' '));
            prop_assert!(!shown.contains(['<', '>', '"', '\'']));
            prop_assert!(shown.len() <= SHOWN + CUT.len());
        }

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
