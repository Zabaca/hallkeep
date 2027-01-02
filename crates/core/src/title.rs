//! What a person, an app, an organization or a group is called, as people read it. Somebody typed it, and
//! others decide by it, so nothing may stand in it that a reader does not see.
//!
//! | In what is sent | What becomes of it |
//! |---|---|
//! | A line break that is not at an end, another control character, a mark that turns the direction of writing, a character that no two devices have to show the same (U+FFF9 to U+FFFB, private use) | It is refused. Whoever sends one means something else than a name. |
//! | More marks on one letter than any writing has: more than three that stand over or under each other, or more than six of any kind | It is refused. They are drawn over the lines above and below. |
//! | A joiner that does something where it stands | It stays: Persian, Sinhala, Hindi and Malayalam are not written right without, and neither are many emoji. |
//! | Anything else that cannot be seen: a joiner that does nothing there, a mark of direction, a space without width | It is left out. A phone or a copied text brings it along, and nobody could find it to take it out. |
//! | A space of another width, or several of them | One plain space. |
//!
//! Hebrew and Arabic need no mark to be read from right to left: their letters say it. What was stored before
//! this was so goes through the same rule when it is read, and is never refused.

use icu_properties::props::{
    CanonicalCombiningClass, EmojiModifier, ExtendedPictographic, GeneralCategory, JoiningType,
};
use icu_properties::{CodePointMapData, CodePointSetData};

use crate::is_unseen;

/// So long it is at most.
pub const TITLE_LENGTH: usize = 200;

/// How many times as long as it may be is looked at.
pub(crate) const READ_AT_MOST: usize = 10;

/// What stands for a name of which nothing can be seen. No new one is taken.
pub const NAMELESS: &str = "(no name)";

/// Why something is no name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoTitle {
    /// Nothing in it can be seen.
    Nothing,
    TooLong,
    /// It has a line break, a mark that turns the direction of writing, with which it can look like another,
    /// or a character that is no letter anywhere.
    Hidden,
    /// It has a letter with so many marks over or under it that they are drawn over the lines beside it.
    Piled,
}

/// A name that somebody gives, as it is kept.
pub fn title(sent: &str) -> Result<String, NoTitle> {
    one_line(sent, TITLE_LENGTH)
}

/// A first or a last name as it is kept, which may be empty: none when nothing of it can be seen. There is no
/// such thing as an empty one, anywhere.
pub fn name_part(sent: &str) -> Result<Option<String>, NoTitle> {
    match title(sent) {
        Ok(kept) => Ok(Some(kept)),
        Err(NoTitle::Nothing) => Ok(None),
        Err(why) => Err(why),
    }
}

/// A first or a last name that is stored, as it is shown.
pub fn name_part_shown(stored: Option<&str>) -> Option<String> {
    stored.map(as_seen).filter(|shown| !shown.is_empty())
}

/// The same for other words that people read, of `most` characters.
pub fn one_line(sent: &str, most: usize) -> Result<String, NoTitle> {
    // A line break at an end came along with what was copied, and breaks nothing.
    let sent = sent.trim();
    // Nobody has so many marks in a name that nobody sees.
    if sent.chars().nth(READ_AT_MOST * most).is_some() {
        return Err(NoTitle::TooLong);
    }
    let kept = as_seen(sent);
    if kept.is_empty() {
        Err(NoTitle::Nothing)
    } else if sent
        .chars()
        .any(|one| breaks(one) || turns(one) || is_no_letter(one))
    {
        Err(NoTitle::Hidden)
    } else if kept.chars().count() > most {
        Err(NoTitle::TooLong)
    } else if is_piled(&kept) {
        // The last, so that whoever lets this pass knows that nothing else is wrong with it.
        Err(NoTitle::Piled)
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
    seen_in(text.chars())
}

/// It goes over the letters once from each end, however many marks there are: what somebody sends is cleaned
/// before anybody knows whether it is good, and a whole report is cleaned at once.
fn seen_in(letters: impl DoubleEndedIterator<Item = char> + Clone) -> String {
    let joining = CodePointMapData::<JoiningType>::new();
    // What is written above or below a letter does not come between it and the next.
    let is_base = |one: char| joining.get(one) != JoiningType::Transparent;
    // For each joiner, the last one first: what is seen after it, and which letter that is or belongs to.
    let mut after = Vec::new();
    let (mut next, mut next_base) = (None, None);
    for letter in letters.clone().rev() {
        if matches!(letter, APART | TOGETHER) {
            after.push((next, next_base));
        } else if is_gap(letter) || !is_hidden(letter) {
            next = Some(letter);
            if is_base(letter) {
                next_base = next;
            }
        }
    }
    let mut seen = Seen::default();
    for letter in letters {
        let stays = match letter {
            _ if is_gap(letter) => {
                if !seen.line.is_empty() && seen.last != Some(' ') {
                    seen.push(' ', true);
                }
                continue;
            }
            APART | TOGETHER => {
                let (next, next_base) = after.pop().unwrap_or_default();
                seen.takes_joiner(letter, next, next_base)
            }
            AS_EMOJI => seen.last.is_some_and(is_picture),
            _ => !is_hidden(letter),
        };
        if stays {
            seen.push(letter, is_base(letter));
        }
    }
    let mut line = seen.line;
    line.truncate(line.trim_end().len());
    line
}

/// What is left out wherever it stands, but for the three that can change how others are drawn.
fn is_hidden(letter: char) -> bool {
    is_unseen(letter) || is_no_letter(letter)
}

/// Whether there is something in it that [`as_seen`] is for, other than a space or a line break.
pub fn has_marks(text: &str) -> bool {
    text.chars().any(|one| !is_gap(one) && is_hidden(one))
}

fn is_gap(letter: char) -> bool {
    letter.is_whitespace() || breaks(letter)
}

/// A control character, or one of the two that Unicode has for the end of a line or a paragraph.
fn breaks(letter: char) -> bool {
    letter.is_control() || matches!(letter, '\u{2028}' | '\u{2029}')
}

/// Whether there is a mark in it that turns the direction of writing, which changes how what stands around it reads.
pub fn turns_writing(text: &str) -> bool {
    text.chars().any(turns)
}

/// The marks that turn the direction of all that comes after them. The three that only stand for a letter of
/// one direction, U+200E, U+200F and U+061C, are left out like anything else that is not seen.
fn turns(letter: char) -> bool {
    matches!(letter, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// What Unicode has no picture for: the marks around a note between the lines, and the places where each
/// maker of letters puts what they like. One device shows nothing there, or a box, and another a sign.
fn is_no_letter(letter: char) -> bool {
    matches!(letter, '\u{fff9}'..='\u{fffb}' | '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{10ffff}')
}

/// Marks that are drawn further from their letter the more of them there are. Vietnamese has two of them,
/// Greek as it was written three, and Thai and Lao two.
const MOST_PILED: usize = 3;

/// Marks of any kind on one letter. Burmese has up to five, and a Hebrew letter with its points and the sign
/// that it is sung by as many.
const MOST_MARKS: usize = 6;

/// Whether one letter has more marks than any writing puts there. What takes room of its own in the line is
/// a letter here, and a joiner is nothing.
fn is_piled(text: &str) -> bool {
    let kind = CodePointMapData::<GeneralCategory>::new();
    let class = CodePointMapData::<CanonicalCombiningClass>::new();
    let (mut marks, mut piled) = (0, 0);
    for one in text.chars() {
        let encloses = match kind.get(one) {
            GeneralCategory::NonspacingMark => false,
            GeneralCategory::EnclosingMark => true,
            _ if matches!(one, APART | TOGETHER | AS_EMOJI) => continue,
            _ => {
                (marks, piled) = (0, 0);
                continue;
            }
        };
        let is_thai_or_lao = matches!(one, '\u{e00}'..='\u{eff}');
        let (above, below) = (
            CanonicalCombiningClass::Above,
            CanonicalCombiningClass::Below,
        );
        marks += 1;
        piled +=
            usize::from(encloses || is_thai_or_lao || [above, below].contains(&class.get(one)));
        if marks > MOST_MARKS || piled > MOST_PILED {
            return true;
        }
    }
    false
}

const APART: char = '\u{200c}';
const TOGETHER: char = '\u{200d}';
const AS_EMOJI: char = '\u{fe0f}';

fn is_picture(letter: char) -> bool {
    CodePointSetData::new::<ExtendedPictographic>().contains(letter)
}

/// The line so far, and what a joiner asks of it.
#[derive(Default)]
struct Seen {
    line: String,
    last: Option<char>,
    /// The last that is not written above or below another.
    base: Option<char>,
    /// The last that is not a colour of skin or a mark on an emoji.
    drawn: Option<char>,
}

impl Seen {
    fn push(&mut self, letter: char, is_base: bool) {
        self.line.push(letter);
        self.last = Some(letter);
        if is_base {
            self.base = self.last;
        }
        if letter != AS_EMOJI && !CodePointSetData::new::<EmojiModifier>().contains(letter) {
            self.drawn = self.last;
        }
    }

    /// Whether a joiner changes how what stands beside it is drawn. Between letters it is what RFC 5892 (A.1
    /// and A.2) takes in the name of a website, and a little more for Bengali.
    fn takes_joiner(&self, joiner: char, next: Option<char>, next_base: Option<char>) -> bool {
        let Some(last) = self.last else {
            return false;
        };
        // Of several in a row only the first does something.
        if matches!(last, APART | TOGETHER) {
            return false;
        }
        // Whether two letters of Hindi and its relatives become one.
        let is_virama = |one: char| {
            CodePointMapData::<CanonicalCombiningClass>::new().get(one)
                == CanonicalCombiningClass::Virama
        };
        let is_letter = |one: char| one.is_alphabetic() && !one.is_ascii();
        if is_virama(last) && next.is_some_and(is_letter) {
            return true;
        }
        if joiner == TOGETHER {
            let pictures = self.drawn.is_some_and(is_picture) && next.is_some_and(is_picture);
            return pictures || (is_letter(last) && next.is_some_and(is_virama));
        }
        let joining = CodePointMapData::<JoiningType>::new();
        let both = JoiningType::DualJoining;
        let to_the_next = |one| [JoiningType::LeftJoining, both].contains(&joining.get(one));
        let to_the_last = |one| [JoiningType::RightJoining, both].contains(&joining.get(one));
        self.base.is_some_and(to_the_next) && next_base.is_some_and(to_the_last)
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
            "Kim Park\u{fff9}",
            "Kim\u{fffb} Park",
            "Kim \u{e000}",
            "\u{f8ff} Music",
            "Kim\u{10fffd}",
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
        let marks = |many| title(&format!("a{}", "\u{ad}".repeat(many)));
        assert_eq!(marks(1_999), Ok("a".to_owned()));
        assert_eq!(marks(2_000), Err(NoTitle::TooLong));
        assert_eq!(title(&"é".repeat(200)), Ok("é".repeat(200)));
    }

    /// Each as it is typed with every mark by itself, and as one letter with its marks where there is one.
    #[test]
    fn names_with_marks_that_their_writing_has_are_taken() {
        for name in [
            // Vietnamese and Yoruba.
            "Nguye\u{302}\u{303}n Thi\u{323} Ha\u{300}",
            "Tru\u{31b}o\u{31b}\u{300}ng Vie\u{323}\u{302}t",
            "O\u{323}la\u{301}bi\u{301}si\u{301}",
            // Greek as it was written, and Lithuanian with its stress.
            "\u{3c9}\u{314}\u{342}\u{345}",
            "i\u{307}\u{301}",
            // Thai and Lao: a vowel and a tone on one letter, and a sign that it is not said.
            "น้ำทิพย์ ศรีสุวรรณ",
            "ผู้ใหญ่บ้าน ที่นี่",
            "ສີສຸວັນ ເພັດ ນ້ຳ",
            // Hebrew with its points: a letter with a dot in it, one over it and a vowel under it, and the
            // sign by which it is sung.
            "שָׁלוֹם בֵּן־גּוּרְיוֹן",
            "ש\u{5bc}\u{5c1}\u{5b8}\u{5bd}\u{596}",
            // Arabic with its vowels, and as the Quran has it.
            "مُحَمَّدٌ",
            "ٱللَّٰهُ",
            "ٱلرَّحْمَٰنِ",
            "ل\u{651}\u{64e}\u{670}\u{653}",
            // Hindi, Bengali, Tamil, Burmese, Khmer and Tibetan.
            "हिंदी ज़िंदगी क\u{93c}\u{94d}\u{902}",
            "বাঁকুড়া",
            "ஸ்ரீநிவாசன்",
            "မြို့ ညွှန့် လွှုံ့",
            "ភ្នំពេញ ស្រ្តី",
            "བསྒྲུབས་ ཧཱུྃ",
            // A key as an emoji, and a digit in a ring.
            "1\u{fe0f}\u{20e3} Desk",
        ] {
            assert!(title(name).is_ok(), "{}", name.escape_unicode());
        }
    }

    #[test]
    fn more_marks_on_a_letter_than_any_writing_has_are_refused() {
        let on = |letter: &str, marks: &str| title(&format!("Kim {letter}{marks} Park"));
        for (letter, marks, most) in [
            ("a", "\u{301}", 3),
            ("a", "\u{323}", 3),
            ("a", "\u{20dd}", 3),
            ("ส", "\u{e47}", 3),
            ("ส", "\u{e49}", 3),
            ("ນ", "\u{ec9}", 3),
            ("ب", "\u{64e}", 6),
            ("ש", "\u{5b8}", 6),
            ("a", "\u{334}", 6),
        ] {
            assert!(on(letter, &marks.repeat(most)).is_ok(), "{marks:?}");
            let more = on(letter, &marks.repeat(most + 1));
            assert_eq!(more, Err(NoTitle::Piled), "{marks:?}");
        }
        // Above and below count as one, and so do marks with what cannot be seen between them.
        let mixed = on("a", "\u{301}\u{323}\u{300}\u{324}");
        assert_eq!(mixed, Err(NoTitle::Piled));
        let apart = on("a", &"\u{301}\u{34f}\u{200d}".repeat(4));
        assert_eq!(apart, Err(NoTitle::Piled));
        let first = title(&"\u{301}".repeat(4));
        assert_eq!(first, Err(NoTitle::Piled));
        // Each letter begins anew.
        assert!(title(&"a\u{301}\u{302}\u{303}".repeat(20)).is_ok());
        // What is stored from before is shown as it is.
        let old = format!("a{}", "\u{301}".repeat(30));
        assert_eq!(title_shown(&old), old);
        assert_eq!(name_part_shown(Some(&old)), Some(old));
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
        assert_eq!(title_shown("Kim\u{fff9} Pa\u{e000}rk"), "Kim Park");
    }

    /// Letters that count how often one is taken.
    #[derive(Clone)]
    struct Counted<'a>(std::str::Chars<'a>, &'a std::cell::Cell<usize>);

    impl Iterator for Counted<'_> {
        type Item = char;

        fn next(&mut self) -> Option<char> {
            self.1.set(self.1.get() + 1);
            self.0.next()
        }
    }

    impl DoubleEndedIterator for Counted<'_> {
        fn next_back(&mut self) -> Option<char> {
            self.1.set(self.1.get() + 1);
            self.0.next_back()
        }
    }

    /// Whoever sends many marks takes no more time than whoever sends as many letters.
    #[test]
    fn each_letter_is_looked_at_twice_whatever_it_is() {
        const MANY: usize = 5_000;
        for many in [
            "a",
            "\u{ad}",
            "\u{200c}",
            "\u{200d}",
            "ب\u{64e}\u{200c}",
            "\u{64e}\u{200c}",
            "\u{1f469}\u{1f3fd}\u{200d}",
            "\u{1f3fd}\u{200d}",
        ] {
            let text = format!("ب{}", many.repeat(MANY));
            let looks = std::cell::Cell::new(0);
            assert_eq!(seen_in(Counted(text.chars(), &looks)), as_seen(&text));
            assert_eq!(looks.get(), 2 * text.chars().count() + 2, "{many:?}");
        }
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
            prop_assert!(!once.chars().any(|one| breaks(one) || turns(one) || is_no_letter(one)));
            let may = [' ', APART, TOGETHER, AS_EMOJI];
            prop_assert!(once.chars().all(|one| !is_unseen(one) || may.contains(&one)));
            if let Ok(kept) = title(&text) {
                prop_assert_eq!(title_shown(&kept), kept);
            }
        }
    }
}
