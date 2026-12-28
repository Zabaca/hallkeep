//! What Hallkeep puts into a command that it prints, for somebody to copy.

/// Whether every shell reads it as the one word that it is, cmd among them.
pub fn is_plain(word: &str) -> bool {
    word.starts_with(|first: char| first.is_ascii_alphanumeric() || "/._".contains(first))
        && word
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_./:@+=".contains(&byte))
}

/// The word where it is plain, and otherwise what stands for it, such as ADDRESS. The word itself is then said
/// beside the command.
pub fn plain_or(word: &str, instead: &str) -> String {
    if is_plain(word) { word } else { instead }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_plain_by_its_first_letter_and_by_all_of_them() {
        let begins = |letter: char| letter.is_ascii_alphanumeric() || "/._".contains(letter);
        let goes_on = |letter: char| begins(letter) || "-:@+=".contains(letter);
        for letter in (0..=0xff).map(char::from) {
            assert_eq!(
                is_plain(&format!("{letter}a")),
                begins(letter),
                "{letter:?}"
            );
            assert_eq!(
                is_plain(&format!("a{letter}")),
                goes_on(letter),
                "{letter:?}"
            );
        }
        assert!(!is_plain(""));
        assert_eq!(
            plain_or("robin+home@example.com", "ADDRESS"),
            "robin+home@example.com"
        );
        assert_eq!(plain_or("robin&home@example.com", "ADDRESS"), "ADDRESS");
    }
}
