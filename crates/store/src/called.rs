//! What somebody or something is called, as it is read from a row. A name that was stored before
//! `hallkeep_core::title` held new ones to its rule can have marks in it that nobody sees, or that turn the
//! direction of writing. It is read without them, here, so that nothing above this crate has to think of it.

use hallkeep_core::{as_seen, has_marks, name_part_shown, title_shown};
use serde::Deserialize;
use serde_json::Value;
use sqlx::error::BoxDynError;
use sqlx::postgres::{PgRow, PgTypeInfo, PgValueRef};
use sqlx::{Decode, Postgres, Row, Type};

/// Whether the membership `m` shows the address that its person joined with, or came back with. Only of such
/// a one an organization is told whether they have shown it to be theirs: ADR 0002 says why.
macro_rules! as_they_joined {
    () => {
        "(m.changed_at IS NULL OR m.changed_at IS NOT DISTINCT FROM m.back_since)"
    };
}
pub(crate) use as_they_joined;

/// A name or a title. `String` in its place would show it as it is stored.
#[derive(Deserialize)]
#[serde(from = "String")]
pub(crate) struct Called(pub(crate) String);

impl From<String> for Called {
    fn from(stored: String) -> Self {
        Self(title_shown(&stored))
    }
}

impl Type<Postgres> for Called {
    fn type_info() -> PgTypeInfo {
        <String as Type<Postgres>>::type_info()
    }

    fn compatible(other: &PgTypeInfo) -> bool {
        <String as Type<Postgres>>::compatible(other)
    }
}

impl<'r> Decode<'r, Postgres> for Called {
    fn decode(value: PgValueRef<'r>) -> Result<Self, BoxDynError> {
        <&str as Decode<Postgres>>::decode(value).map(|stored| Self(title_shown(stored)))
    }
}

pub(crate) fn name_in(row: &PgRow, column: &str) -> Result<String, sqlx::Error> {
    row.try_get(column).map(|Called(name)| name)
}

pub(crate) fn if_name_in(row: &PgRow, column: &str) -> Result<Option<String>, sqlx::Error> {
    let name: Option<Called> = row.try_get(column)?;
    Ok(name.map(|Called(name)| name))
}

/// A first or a last name: none where there is none, and never `(no name)` in its place.
pub(crate) fn name_part_in(row: &PgRow, column: &str) -> Result<Option<String>, sqlx::Error> {
    let stored: Option<&str> = row.try_get(column)?;
    Ok(name_part_shown(stored))
}

/// What was written down when something happened, with the names of then in it.
pub(crate) fn written(mut report: Value) -> Value {
    clean(&mut report);
    report
}

/// The same for a report that is passed on as the text it is stored in.
pub(crate) fn written_text(report: String) -> String {
    without_marks(&report).unwrap_or(report)
}

fn clean(value: &mut Value) {
    match value {
        Value::String(text) => {
            if let Some(clean) = without_marks(text) {
                *text = clean;
            }
        }
        Value::Array(all) => all.iter_mut().for_each(clean),
        Value::Object(all) => all.values_mut().for_each(clean),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// None when there is no such mark, which is nearly always. What is not a name is left as it is then.
fn without_marks(text: &str) -> Option<String> {
    has_marks(text).then(|| as_seen(text))
}
