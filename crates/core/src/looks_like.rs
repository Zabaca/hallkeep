//! Whether a title reads as a name that everybody knows, also where it is written in letters that only look the same.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Letters and signs that look like one of the names in question. Those that are the same letter in another shape, such
/// as a full-width one or one with an accent, are found by their parts and are not in it.
const LOOK_LIKE: [(char, &str); 9] = [
    ('b', "8\u{432}\u{3b2}\u{44c}\u{299}"),
    ('e', "3\u{435}\u{454}\u{4bd}\u{3b5}\u{25b}\u{1d07}\u{212e}"),
    ('g', "69\u{261}\u{581}\u{262}\u{50d}"),
    ('h', "\u{4bb}\u{43d}\u{3b7}\u{29c}\u{570}"),
    ('i', "1l|!\u{456}\u{4cf}\u{3b9}\u{131}\u{26a}"),
    ('l', "1i|!\u{456}\u{4cf}\u{3b9}\u{131}\u{29f}\u{1c0}"),
    (
        'o',
        "0\u{43e}\u{3bf}\u{585}\u{1d0f}\u{3c3}\u{966}\u{665}\u{ed0}",
    ),
    ('t', "7+\u{442}\u{3c4}\u{1d1b}"),
    ('u', "v\u{3c5}\u{57d}\u{1d1c}\u{28b}"),
];

fn looks_like(one: char, letter: char) -> bool {
    let mut all = LOOK_LIKE.iter().filter(|(of, _)| *of == letter);
    one == letter || all.any(|(_, others)| others.contains(one))
}

/// Whether some of the words in it, however they are spaced, read as `name`, which is in plain letters. It begins where a
/// word does, so that "Digit Hub" is none.
pub fn reads_as(title: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    // Each with whether a word begins there.
    let mut letters = Vec::new();
    let mut begins = true;
    for one in title.nfkd().flat_map(char::to_lowercase) {
        if is_combining_mark(one) {
            continue;
        }
        if one.is_alphanumeric() || "|!+".contains(one) {
            letters.push((one, begins));
            begins = false;
        } else {
            begins = true;
        }
    }
    letters.windows(name.chars().count()).any(|some| {
        let all = some.iter().zip(name.chars());
        some.first().is_some_and(|(_, begins)| *begins)
            && all
                .into_iter()
                .all(|((one, _), letter)| looks_like(*one, letter))
    })
}
