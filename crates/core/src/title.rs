//! What a person, an app, an organization or a group is called, as people read it. Somebody typed it, and
//! others decide by it, so nothing may stand in it that a reader does not see.
//!
//! | In what is sent | What becomes of it |
//! |---|---|
//! | A line break that is not at an end, another control character, a mark that turns the direction of writing | It is refused. Whoever sends one means something else than a name. |
//! | A joiner that does something where it stands | It stays: Persian, Sinhala, Hindi and Malayalam are not written right without, and neither are many emoji. |
//! | Anything else that cannot be seen: a joiner that does nothing there, a mark of direction, a space without width | It is left out. A phone or a copied text brings it along, and nobody could find it to take it out. |
//! | A space of another width, or several of them | One plain space. |
//!
//! Hebrew and Arabic need no mark to be read from right to left: their letters say it. What was stored before
//! this was so goes through the same rule when it is read, and is never refused.

use icu_properties::props::{
    CanonicalCombiningClass, EmojiModifier, ExtendedPictographic, JoiningType,
};
use icu_properties::{CodePointMapData, CodePointSetData};

use crate::is_unseen;

/// So long it is at most.
pub const TITLE_LENGTH: usize = 200;

/// What stands for a name of which nothing can be seen. No new one is taken.
pub const NAMELESS: &str = "(no name)";

/// Why something is no name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoTitle {
    /// Nothing in it can be seen.
    Nothing,
    TooLong,
    /// It has a line break, or a mark that turns the direction of writing, with which it can look like
    /// another.
    Hidden,
}

/// A name that somebody gives, as it is kept.
pub fn title(sent: &str) -> Result<String, NoTitle> {
    one_line(sent, TITLE_LENGTH)
}

/// The same for other words that people read, of `most` characters.
pub fn one_line(sent: &str, most: usize) -> Result<String, NoTitle> {
    // A line break at an end came along with what was copied, and breaks nothing.
    let sent = sent.trim();
    let kept = as_seen(sent);
    if kept.is_empty() {
        Err(NoTitle::Nothing)
    } else if sent.chars().any(|one| breaks(one) || turns(one)) {
        Err(NoTitle::Hidden)
    } else if kept.chars().count() > most {
        Err(NoTitle::TooLong)
    } else {
        Ok(kept)
    }
}

/// A name that is stored, as it is shown. Nothing is refused here: it can be older than the rule.
pub fn title_shown(stored: &str) -> String {
    let shown = as_seen(stored);
    if shown.is_empty() {
        NAMELESS.to_owned()
    } else {
        shown
    }
}

/// One line of what can be seen, without the marks that cannot. It can be empty.
pub fn as_seen(text: &str) -> String {
    let mut seen = String::with_capacity(text.len());
    let mut rest = text.chars();
    while let Some(letter) = rest.next() {
        if letter.is_whitespace() || breaks(letter) {
            if !seen.is_empty() && !seen.ends_with(' ') {
                seen.push(' ');
            }
        } else if !is_unseen(letter) || does_something(&seen, letter, rest.as_str()) {
            seen.push(letter);
        }
    }
    seen.truncate(seen.trim_end().len());
    seen
}

/// A control character, or one of the two that Unicode has for the end of a line or a paragraph.
fn breaks(letter: char) -> bool {
    letter.is_control() || matches!(letter, '\u{2028}' | '\u{2029}')
}

/// The marks that turn the direction of all that comes after them. The three that only stand for a letter of
/// one direction, U+200E, U+200F and U+061C, are left out like anything else that is not seen.
fn turns(letter: char) -> bool {
    matches!(letter, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

const APART: char = '\u{200c}';
const TOGETHER: char = '\u{200d}';
const AS_EMOJI: char = '\u{fe0f}';

/// Whether a mark that is not seen itself changes how what stands beside it is drawn. Between letters it is
/// what RFC 5892 (A.1 and A.2) takes in the name of a website, and a little more for Bengali.
fn does_something(before: &str, mark: char, rest: &str) -> bool {
    let joining = CodePointMapData::<JoiningType>::new();
    let emoji = CodePointSetData::new::<ExtendedPictographic>();
    let Some(last) = before.chars().next_back() else {
        return false;
    };
    // Of several in a row only the first does something.
    if matches!(last, APART | TOGETHER) {
        return false;
    }
    let mut after = rest
        .chars()
        .filter(|one| one.is_whitespace() || breaks(*one) || !is_unseen(*one));
    let next = after.clone().next();
    // Whether two letters of Hindi and its relatives become one.
    let is_virama = |one: char| {
        CodePointMapData::<CanonicalCombiningClass>::new().get(one)
            == CanonicalCombiningClass::Virama
    };
    let is_letter = |one: char| one.is_alphabetic() && !one.is_ascii();
    let in_a_cluster = is_virama(last) && next.is_some_and(is_letter);
    match mark {
        AS_EMOJI => emoji.contains(last),
        TOGETHER => {
            let drawn = |one: &char| {
                *one != AS_EMOJI && !CodePointSetData::new::<EmojiModifier>().contains(*one)
            };
            let picture = before.chars().rev().find(drawn);
            let pictures = picture.is_some_and(|one| emoji.contains(one))
                && next.is_some_and(|one| emoji.contains(one));
            pictures || in_a_cluster || (is_letter(last) && next.is_some_and(is_virama))
        }
        APART => {
            // What is written above or below a letter does not come between it and the next.
            let base = |one: &char| joining.get(*one) != JoiningType::Transparent;
            let left = before.chars().rev().find(base);
            let right = after.find(base);
            let joins = left.is_some_and(|one| {
                matches!(
                    joining.get(one),
                    JoiningType::LeftJoining | JoiningType::DualJoining
                )
            }) && right.is_some_and(|one| {
                matches!(
                    joining.get(one),
                    JoiningType::RightJoining | JoiningType::DualJoining
                )
            });
            joins || in_a_cluster
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn real_names_stay_as_they_are_written() {
        for name in [
            "R",
            "Kim Park",
            "Zoë O'Neil-Brandt",
            "Nguyễn Thị Hà",
            "金 民洙",
            "محمد عبد الله",
            "مُحَمَّد",
            "דוד בן־גוריון",
            "Payroll (שכר)",
            // Persian, where the joiner keeps two letters of one name apart.
            "علی\u{200c}رضا",
            "نیک\u{200c}پور",
            "مُ\u{200c}مد",
            // Sinhala, Hindi, Malayalam and Bengali.
            "ශ\u{dca}\u{200d}රී",
            "क\u{94d}\u{200d}ष",
            "राम\u{94d}\u{200c}पाल",
            "അന\u{d4d}\u{200d}വർ",
            "র\u{200d}\u{9cd}যাব",
            "Care \u{2764}\u{fe0f}",
            "\u{1f469}\u{1f3fd}\u{200d}\u{1f4bb} Tools",
            "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308} Pride",
        ] {
            assert_eq!(
                title(name).as_deref(),
                Ok(name),
                "{}",
                name.escape_unicode()
            );
            assert_eq!(title_shown(name), name);
        }
    }

    #[test]
    fn what_turns_a_name_or_breaks_it_is_refused() {
        for turned in [
            "\u{202e}kraP miK",
            "Kim\u{202a} Park",
            "Kim \u{2067}Park\u{2069}",
            "Kim\nPark",
            "Kim\u{2028}Park",
            "Kim\u{2029}Park",
            "Kim\u{85}Park",
            "a\0b",
            "Kim\u{1b}[2J",
        ] {
            assert_eq!(title(turned), Err(NoTitle::Hidden), "{turned:?}");
        }
        for nothing in [
            "",
            "  ",
            "\u{3164}",
            "\u{200b}\u{200d}",
            "\u{2800}",
            "\u{202e}",
        ] {
            assert_eq!(title(nothing), Err(NoTitle::Nothing), "{nothing:?}");
            assert_eq!(title_shown(nothing), NAMELESS);
        }
        assert_eq!(title(&"é".repeat(201)), Err(NoTitle::TooLong));
        assert_eq!(title(&"é".repeat(200)), Ok("é".repeat(200)));
    }

    /// Two that look the same are the same.
    #[test]
    fn what_nobody_sees_is_left_out() {
        for (sent, kept) in [
            ("Kim\u{200b} Park", "Kim Park"),
            ("\u{feff}Kim Park\u{200e}", "Kim Park"),
            ("Kim\u{200c}Park", "KimPark"),
            ("Kim\u{200d} Park", "Kim Park"),
            ("Kim\u{ad} Pa\u{34f}rk\u{e0041}", "Kim Park"),
            ("Kim\u{a0}Park", "Kim Park"),
            (" Kim \u{2003} Park ", "Kim Park"),
            ("\nKim Park\r\n", "Kim Park"),
            ("Kim \u{3164} Park", "Kim Park"),
            ("Kim\u{fe0f} Park", "Kim Park"),
            ("\u{200f}דוד\u{200f}", "דוד"),
            // It keeps apart what does not join, and what has nothing after it.
            ("رضا\u{200c}پور", "رضاپور"),
            ("علی\u{200c}", "علی"),
            ("علی\u{200c} رضا", "علی رضا"),
            ("علی\u{200c}\u{200c}\u{200d}رضا", "علی\u{200c}رضا"),
            ("علی\u{200d}رضا", "علیرضا"),
            ("राम\u{94d}\u{200c}", "राम\u{94d}"),
            // A letter with a mark that says which of its shapes is meant.
            ("\u{845b}\u{e0100}城", "\u{845b}城"),
        ] {
            assert_eq!(
                title(sent).as_deref(),
                Ok(kept),
                "{}",
                sent.escape_unicode()
            );
        }
        assert_eq!(title_shown("\u{202e}kraP\u{202c} miK"), "kraP miK");
        assert_eq!(title_shown("Kim\nPark"), "Kim Park");
    }

    fn odd() -> impl Strategy<Value = String> {
        let marks = "\u{200b}\u{200c}\u{200d}\u{200e}\u{202e}\u{2066}\u{fe0f}\u{3164} \n\u{a0}";
        let letters = "aKیرضا\u{64f}क\u{94d}ष\u{2764}\u{1f469}\u{1f3fd}\u{1f4bb}";
        let all: Vec<_> = marks.chars().chain(letters.chars()).collect();
        let one = prop_oneof![4 => proptest::sample::select(all), 1 => any::<char>()];
        proptest::collection::vec(one, 0..24).prop_map(String::from_iter)
    }

    proptest! {
        #[test]
        fn what_was_cleaned_once_stays(text in odd()) {
            let once = as_seen(&text);
            prop_assert_eq!(as_seen(&once), once.clone());
            prop_assert!(!once.chars().any(|one| breaks(one) || turns(one)));
            let may = [' ', APART, TOGETHER, AS_EMOJI];
            prop_assert!(once.chars().all(|one| !is_unseen(one) || may.contains(&one)));
            if let Ok(kept) = title(&text) {
                prop_assert_eq!(title_shown(&kept), kept);
            }
        }
    }
}
