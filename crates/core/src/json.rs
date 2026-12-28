//! How much memory JSON takes once it is read. An object of eight letters takes some 650 bytes, so a short
//! text can take a hundred times its length. That is worked out before anything is read, by whoever reads
//! what somebody else wrote.

/// An object with something in it has room for eleven fields from the first.
const OF_AN_OBJECT: usize = 650;
/// One more in a list or an object, with what a list keeps free as it grows.
const OF_ONE_MORE: usize = 100;

/// Bytes that the values of this JSON take at most, beside its texts. It looks at each letter once and
/// keeps none. Of what is no JSON it says at least what is taken until a reader notices.
pub fn json_takes(sent: &[u8]) -> usize {
    let (mut objects, mut more) = (0_usize, 0_usize);
    let mut letters = sent.iter();
    while let Some(letter) = letters.next() {
        match letter {
            b'{' => objects += 1,
            b'[' | b',' => more += 1,
            b'"' => {
                while let Some(letter) = letters.next() {
                    match letter {
                        b'"' => break,
                        // What comes after it ends no text.
                        b'\\' => _ = letters.next(),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    objects
        .saturating_mul(OF_AN_OBJECT)
        .saturating_add(more.saturating_mul(OF_ONE_MORE))
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value};

    use super::*;

    #[test]
    fn what_is_in_a_text_takes_nothing_more() {
        assert_eq!(json_takes(b""), 0);
        assert_eq!(json_takes(br#""{[,""#), 0);
        assert_eq!(json_takes(br#""\"{[,\\""#), 0);
        assert_eq!(
            json_takes(br#"{"a\\":[1,2]}"#),
            OF_AN_OBJECT + 2 * OF_ONE_MORE
        );
        assert_eq!(json_takes(br#"["{",{}]"#), OF_AN_OBJECT + 2 * OF_ONE_MORE);
        // Cut in the middle of a text, and after what begins a letter in it.
        assert_eq!(json_takes(br#"["{{"#), OF_ONE_MORE);
        assert_eq!(json_takes(br#"["\"#), OF_ONE_MORE);
    }

    /// The numbers are those of the reader in use. When it takes more than that, they have to follow.
    #[test]
    fn an_object_and_a_value_take_no_more_than_is_worked_out() {
        const ROOM: usize = 11;
        let field = size_of::<(String, Value)>();
        assert!(ROOM * field + 2 * size_of::<usize>() <= OF_AN_OBJECT);
        // A list that grows has the old and the new room for a moment, of which the new is twice as much.
        assert!(3 * size_of::<Value>() <= OF_ONE_MORE);
        assert_eq!(size_of::<Map<String, Value>>(), 3 * size_of::<usize>());
    }
}
