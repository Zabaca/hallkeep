//! Ticket 16.

use super::Part;

pub const PART: Part = Part {
    entries: &[(
        "plan_applied",
        r#"{ "plan": "{id}", "file": "hallkeep.toml" }"#,
    )],
    ..Part::NONE
};
