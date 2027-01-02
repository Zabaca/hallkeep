//! What people read of an answer. Names and titles were typed by someone, so nothing in them may move
//! the cursor, colour the screen or turn the direction of writing.

use std::iter::Peekable;
use std::str::Chars;

use hallkeep_core::is_plain;
use serde_json::Value;

/// The text on one line, without what cannot be seen. A whole sequence that a terminal would obey
/// becomes one mark.
pub fn clean(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter == '\u{1b}' && letters.next_if_eq(&'[').is_some() {
            while letters
                .next_if(|next| !matches!(next, '\u{40}'..='\u{7e}'))
                .is_some()
            {}
            letters.next();
            shown.push('\u{fffd}');
        } else if letter.is_control() || is_unseen(letter) && !is_written(&shown, letter, &letters)
        {
            shown.push('\u{fffd}');
        } else {
            shown.push(letter);
        }
    }
    shown
}

/// One word of a command that is printed to be copied, in single quotes. What stands there can come from anyone,
/// so there is none unless a Unix shell and PowerShell both read it as it is: with what cannot be seen, with a
/// letter beyond ASCII or with one of these they do not.
pub fn in_quotes(word: &str) -> Option<String> {
    let is_the_same = word.is_ascii() && !word.contains(['\'', '"', '\\', '!']);
    (is_the_same && clean(word) == word).then(|| format!("'{word}'"))
}

/// The same without quotes where it needs none.
pub fn one_word(word: &str) -> Option<String> {
    if is_plain(word) {
        Some(word.to_owned())
    } else {
        in_quotes(word)
    }
}

/// Stands beside a command with quotes in it.
pub const SHELLS: &str = "The command is for a Unix shell or PowerShell. Do not use it in cmd, where single quotes are no quotes.";

/// Whether it is one of the two joiners, in the middle of a word that is written with them. In a name the
/// server leaves no others.
fn is_written(before: &str, letter: char, after: &Peekable<Chars<'_>>) -> bool {
    let is_foreign = |one: char| !one.is_ascii() && !one.is_whitespace() && !is_unseen(one);
    matches!(letter, '\u{200c}' | '\u{200d}')
        && before.chars().next_back().is_some_and(is_foreign)
        && after.clone().next().is_some_and(is_foreign)
}

fn is_unseen(letter: char) -> bool {
    matches!(letter, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// The text at a place in an answer, and nothing when it is not there.
pub fn text(value: &Value, at: &str) -> String {
    match value.pointer(at) {
        Some(Value::String(text)) => clean(text),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

/// A person's name where it stands among our words: in quotes, so that it reads as none of them. In a column
/// of its own it needs none.
pub fn quoted(value: &Value, at: &str) -> String {
    let name = text(value, at);
    if name.is_empty() {
        return name;
    }
    format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The same of a person as the answer has them, with the address beside it: two can have one name.
pub fn called(person: &Value) -> String {
    let (name, address) = (quoted(person, "/name"), text(person, "/address"));
    if address.is_empty() {
        name
    } else {
        format!("{name} ({address})")
    }
}

pub fn flag(value: &Value, at: &str) -> bool {
    value.pointer(at).and_then(Value::as_bool).unwrap_or(false)
}

pub fn items<'a>(value: &'a Value, at: &str) -> &'a [Value] {
    let items = value.pointer(at).and_then(Value::as_array);
    items.map(Vec::as_slice).unwrap_or_default()
}

/// Several texts in one, and a word for none.
pub fn joined(value: &Value, at: &str, none: &str) -> String {
    let all: Vec<_> = items(value, at).iter().map(|one| text(one, "")).collect();
    if all.is_empty() {
        none.to_owned()
    } else {
        all.join(", ")
    }
}

/// A time to the minute. They are all in UTC.
pub fn time(value: &Value, at: &str) -> String {
    let time = text(value, at);
    match (time.get(..10), time.get(11..16)) {
        (Some(day), Some(minute)) if time.ends_with('Z') => format!("{day} {minute} UTC"),
        _ => time,
    }
}

fn width(text: &str) -> usize {
    text.chars().count()
}

/// Lines with a name before each value.
pub fn pairs(pairs: &[(&str, String)]) -> String {
    let widest = pairs.iter().map(|(name, _)| width(name)).max();
    let widest = widest.unwrap_or_default();
    let lines: Vec<_> = pairs
        .iter()
        .map(|(name, value)| format!("  {name:widest$}  {value}"))
        .collect();
    lines.join("\n")
}

/// A table with a line of headings.
pub fn table<const N: usize>(headings: [&str; N], rows: Vec<[String; N]>) -> String {
    let all: Vec<_> = std::iter::once(headings.map(str::to_owned))
        .chain(rows)
        .collect();
    let mut widest = [0; N];
    for row in &all {
        for (widest, cell) in widest.iter_mut().zip(row) {
            *widest = width(cell).max(*widest);
        }
    }
    let line = |row: &[String; N]| {
        let cells: Vec<_> = row
            .iter()
            .zip(widest)
            .map(|(cell, widest)| format!("{cell:widest$}"))
            .collect();
        cells.join("  ").trim_end().to_owned()
    };
    all.iter().map(line).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn nothing_that_was_typed_moves_the_cursor_or_hides() {
        for (sent, shown) in [
            ("Künstler & Co", "Künstler & Co"),
            ("a\nb\tc\0", "a\u{fffd}b\u{fffd}c\u{fffd}"),
            ("\u{1b}[31mred\u{1b}[0m", "\u{fffd}red\u{fffd}"),
            ("\u{1b}]0;title\u{7}", "\u{fffd}]0;title\u{fffd}"),
            ("\u{1b}[", "\u{fffd}"),
            ("\u{202e}ikiw", "\u{fffd}ikiw"),
            ("a\u{200b}b", "a\u{fffd}b"),
            ("a\u{200c}b", "a\u{fffd}b"),
            ("علی\u{200c}رضا", "علی\u{200c}رضا"),
            ("\u{9b}2J", "\u{fffd}2J"),
        ] {
            assert_eq!(clean(sent), shown);
        }
    }

    #[test]
    fn a_table_has_its_columns_one_under_the_other() {
        let rows = vec![
            ["wiki".to_owned(), "Künstler".to_owned()],
            ["grafana-prod".to_owned(), String::new()],
        ];
        assert_eq!(
            table(["NAME", "TITLE"], rows),
            "NAME          TITLE\nwiki          Künstler\ngrafana-prod"
        );
        assert_eq!(
            pairs(&[("Issuer", "a".to_owned()), ("Client id", "b".to_owned())]),
            "  Issuer     a\n  Client id  b"
        );
    }

    #[test]
    fn a_name_among_our_words_is_in_quotes_and_cannot_end_them() {
        let of = |name: &str, address: &str| called(&json!({ "name": name, "address": address }));
        assert_eq!(
            of("Robin Vega", "robin@example.com"),
            "\"Robin Vega\" (robin@example.com)"
        );
        assert_eq!(of("Robin Vega", ""), "\"Robin Vega\"");
        assert_eq!(of("A\" left. \\", ""), "\"A\\\" left. \\\\\"");
        assert_eq!(of("علی\u{200c}رضا", ""), "\"علی\u{200c}رضا\"");
        assert_eq!(quoted(&json!({}), "/name"), "");
    }

    #[test]
    fn a_time_is_told_to_the_minute() {
        let at = |time: &str| super::time(&json!({ "at": time }), "/at");
        assert_eq!(at("2027-01-10T09:30:12.5Z"), "2027-01-10 09:30 UTC");
        assert_eq!(at("2027-01-10T09:30:12+01:00"), "2027-01-10T09:30:12+01:00");
        assert_eq!(at("ünsöund"), "ünsöund");
        assert_eq!(super::time(&json!({}), "/at"), "");
    }
}
