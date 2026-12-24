//! Reads JSON as `serde_json` does, and also notices a field that is there twice. Readers differ in
//! which of the two they take, so whoever sent it could be told that the other one was done.

use std::fmt::{self, Formatter};

use serde::Deserializer;
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

use crate::problem::MOST_FAULTS;

/// The value, and the whole names of the fields that were there twice.
pub fn read(bytes: &[u8]) -> Result<(Value, Twice), serde_json::Error> {
    let mut twice = Twice::default();
    let mut source = serde_json::Deserializer::from_slice(bytes);
    let reader = Reader {
        at: Place::Whole,
        twice: &mut twice,
    };
    let value = reader.deserialize(&mut source)?;
    source.end()?;
    Ok((value, twice))
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Twice {
    /// Not more of them than are told.
    pub names: Vec<String>,
    pub count: usize,
}

/// Where a value is. It is only written out for a field that is there twice.
#[derive(Clone, Copy)]
enum Place<'a> {
    Whole,
    Field(&'a Place<'a>, &'a str),
    Item(&'a Place<'a>, usize),
}

impl Place<'_> {
    fn name(&self) -> String {
        match self {
            Self::Whole => String::new(),
            Self::Field(Self::Whole, name) => (*name).to_owned(),
            Self::Field(within, name) => format!("{}.{name}", within.name()),
            Self::Item(within, at) => format!("{}[{at}]", within.name()),
        }
    }
}

struct Reader<'a> {
    at: Place<'a>,
    twice: &'a mut Twice,
}

impl<'de> DeserializeSeed<'de> for Reader<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, source: D) -> Result<Value, D::Error> {
        source.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Reader<'_> {
    type Value = Value;

    fn expecting(&self, to: &mut Formatter<'_>) -> fmt::Result {
        to.write_str("JSON")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(Number::from_f64(value).map_or(Value::Null, Value::Number))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut source: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        loop {
            let item = Reader {
                at: Place::Item(&self.at, items.len()),
                twice: &mut *self.twice,
            };
            match source.next_element_seed(item)? {
                Some(item) => items.push(item),
                None => return Ok(items.into()),
            }
        }
    }

    fn visit_map<A: MapAccess<'de>>(self, mut source: A) -> Result<Value, A::Error> {
        let mut fields = Map::new();
        while let Some(name) = source.next_key::<String>()? {
            let at = Place::Field(&self.at, &name);
            let value = source.next_value_seed(Reader {
                at,
                twice: &mut *self.twice,
            })?;
            if fields.contains_key(&name) {
                self.twice.count += 1;
                if self.twice.names.len() < MOST_FAULTS {
                    self.twice.names.push(at.name());
                }
            }
            fields.insert(name, value);
        }
        Ok(fields.into())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn it_reads_what_serde_json_reads() {
        for sent in [
            "null",
            " [1, -2, 1.5, 1e300, 18446744073709551615, \"\\u00e9\", true] ",
            r#"{"a": {"b": [{}, [], {"a": null}]}, "": ""}"#,
        ] {
            let expected: Value = serde_json::from_str(sent).unwrap();
            let read = read(sent.as_bytes()).unwrap();
            assert_eq!(read, (expected, Twice::default()));
        }
        let deep = format!("{}1{}", "[".repeat(5000), "]".repeat(5000));
        for bad in ["", "{", "{} {}", "[1,]", r#"{"a"}"#, "\u{feff}{}", &deep] {
            assert!(read(bad.as_bytes()).is_err(), "{bad:.20}");
        }
    }

    #[test]
    fn a_field_that_is_there_twice_is_named() {
        let sent = r#"{"a": 1, "b": {"c": 1, "c": 1}, "a": 2, "d": [0, {"e": 1, "e": 1, "e": 1}]}"#;
        let (value, twice) = read(sent.as_bytes()).unwrap();
        assert_eq!(twice.names, ["b.c", "a", "d[1].e", "d[1].e"]);
        assert_eq!(value["d"], json!([0, { "e": 1 }]));
        let many = format!("{{{}\"a\":1}}", "\"a\":1,".repeat(1000));
        let (_, twice) = read(many.as_bytes()).unwrap();
        assert_eq!((twice.names.len(), twice.count), (MOST_FAULTS, 1000));
    }
}
