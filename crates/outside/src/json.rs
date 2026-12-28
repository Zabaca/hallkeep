//! Reading what another server wrote. The usual reader takes the last of two things with the same name, and
//! somebody else may have looked at the first, so here that does not read. Nor does what is nested deep.

use std::fmt;

use hallkeep_core::json_takes;
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

use crate::sending::LONGEST_ANSWER;

/// How deep it may be nested. A server's keys are three deep, and claims a few more.
const DEEPEST: u8 = 16;
/// Bytes that its values may take once they are read, beside its texts.
const MOST_TAKEN: usize = 20 * LONGEST_ANSWER;

/// An object of theirs.
#[derive(Clone, Default, Serialize)]
pub(crate) struct Object(Map<String, Value>);

impl Object {
    pub(crate) fn read(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(fit(bytes)?).ok()
    }

    pub(crate) fn of(value: Value) -> Option<Self> {
        match value {
            Value::Object(names) => Some(Self(names)),
            _ => None,
        }
    }

    /// `null` is as good as nothing.
    pub(crate) fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name).filter(|value| !value.is_null())
    }

    pub(crate) fn text(&self, name: &str) -> Option<&str> {
        self.get(name)?.as_str()
    }

    pub(crate) fn list(&self, name: &str) -> Option<&[Value]> {
        self.get(name)?.as_array().map(Vec::as_slice)
    }

    /// Whether this list has this text in it. None without the list.
    pub(crate) fn lists(&self, name: &str, text: &str) -> Option<bool> {
        let is_it = |value: &Value| value.as_str() == Some(text);
        Some(self.list(name)?.iter().any(is_it))
    }

    pub(crate) fn is_true(&self, name: &str) -> bool {
        self.get(name).and_then(Value::as_bool) == Some(true)
    }
}

impl<'de> Deserialize<'de> for Object {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let read = Level(0).deserialize(deserializer)?;
        Self::of(read).ok_or_else(|| D::Error::custom("no object"))
    }
}

/// A list of theirs that stands alone.
pub(crate) fn list(bytes: &[u8]) -> Option<Vec<Value>> {
    let mut reader = serde_json::Deserializer::from_slice(fit(bytes)?);
    let read = Level(0).deserialize(&mut reader).ok()?;
    reader.end().ok()?;
    match read {
        Value::Array(list) => Some(list),
        _ => None,
    }
}

/// What does not take too much once it is read.
fn fit(bytes: &[u8]) -> Option<&[u8]> {
    (json_takes(bytes) <= MOST_TAKEN).then_some(bytes)
}

#[derive(Clone, Copy)]
struct Level(u8);

impl<'de> DeserializeSeed<'de> for Level {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl Level {
    fn deeper<E: Error>(self) -> Result<Self, E> {
        if self.0 < DEEPEST {
            Ok(Self(self.0 + 1))
        } else {
            Err(E::custom("nested too deep"))
        }
    }
}

impl<'de> Visitor<'de> for Level {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON with each name once")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_f64<E: Error>(self, value: f64) -> Result<Value, E> {
        let number = Number::from_f64(value).ok_or_else(|| E::custom("no number"))?;
        Ok(Value::Number(number))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> Result<Value, A::Error> {
        let within = self.deeper()?;
        let mut list = Vec::new();
        while let Some(value) = from.next_element_seed(within)? {
            list.push(value);
        }
        Ok(Value::Array(list))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut from: A) -> Result<Value, A::Error> {
        let within = self.deeper()?;
        let mut names = Map::new();
        while let Some(name) = from.next_key::<String>()? {
            let value = from.next_value_seed(within)?;
            if names.insert(name, value).is_some() {
                return Err(A::Error::custom("a name is there twice"));
            }
        }
        Ok(Value::Object(names))
    }
}

#[cfg(test)]
mod tests {
    use serde::de::Expected;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_name_that_is_there_twice_does_not_read_at_any_depth() {
        let good = Object::read(br#"{"a": [1, -2, 1.5, true, null, {"b": "c"}], "d": {"a": 1}}"#);
        let good = good.unwrap();
        let expected = json!([1, -2, 1.5, true, null, {"b": "c"}]);
        assert_eq!(good.list("a").unwrap(), expected.as_array().unwrap());
        assert!(good.get("d").is_some());
        for twice in [
            r#"{"sub": "one", "sub": "two"}"#,
            r#"{"sub": "one", "s\u0075b": "one"}"#,
            r#"{"a": {"b": 1, "b": 1}}"#,
            r#"{"a": [{"b": 1, "b": 1}]}"#,
        ] {
            assert!(Object::read(twice.as_bytes()).is_none(), "{twice}");
        }
        assert!(list(br#"[{"b": 1}]"#).is_some());
        assert!(list(br#"[{"b": 1, "b": 1}]"#).is_none());
        assert!(list(br#"[1] 2"#).is_none());
        assert!(list(br#"{"a": 1}"#).is_none());
        assert!(Object::read(b"[1]").is_none());
        let wanted: &dyn Expected = &Level(0);
        assert_eq!(wanted.to_string(), "JSON with each name once");
        assert!(Object::read(br#"{"a": 1} 2"#).is_none());
    }

    #[test]
    fn what_is_nested_deep_does_not_read() {
        let nested = |deep: usize| {
            let text = format!(r#"{{"a": {}{}}}"#, "[".repeat(deep), "]".repeat(deep));
            Object::read(text.as_bytes()).is_some()
        };
        assert!(nested(usize::from(DEEPEST) - 1));
        assert!(!nested(usize::from(DEEPEST)));
        assert!(!nested(100_000));
    }

    /// Refusal R54. It would take a hundred times its length.
    #[test]
    fn what_takes_too_much_once_it_is_read_does_not_read() {
        let with = |times: usize| format!(r#"{{"a":[{}1]}}"#, r#"{"":0},"#.repeat(times));
        assert!(Object::read(with(5_000).as_bytes()).is_some());
        let made = with(10_000);
        assert!(made.len() < LONGEST_ANSWER && Object::read(made.as_bytes()).is_none());
        let alone = made.strip_prefix(r#"{"a":"#).unwrap().strip_suffix('}');
        assert!(list(alone.unwrap().as_bytes()).is_none());
    }

    #[test]
    fn null_is_nothing() {
        let object = Object::read(br#"{"a": null, "b": false, "c": ["x"]}"#).unwrap();
        assert!(object.get("a").is_none());
        assert!(object.get("b").is_some() && !object.is_true("b"));
        assert_eq!(object.lists("c", "x"), Some(true));
        assert_eq!(object.lists("c", "y"), Some(false));
        assert_eq!(object.lists("a", "x"), None);
    }
}
