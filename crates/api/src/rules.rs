//! What a value in a request has to be. The rules themselves are those of `config`, so that a file is
//! held to the same.

use hallkeep_config::values::{self, FEWER_ADDRESSES, MOST_ADDRESSES};
use hallkeep_core::Ref;
use serde_json::Value;
use uuid::Uuid;

use crate::fields::{Read, each, text, wrong};
use crate::problem::{Code, Fault};

pub use hallkeep_config::values::uuid;

/// The id or the short name in an address or a body. None when it can be neither, so that nothing
/// is there to be found.
pub fn reference<I>(sent: &str, id: fn(Uuid) -> I) -> Option<Ref<I>> {
    if let Some(uuid) = uuid(sent) {
        Some(Ref::Id(id(uuid)))
    } else if values::is_name(sent) {
        Some(Ref::Name(sent.to_owned()))
    } else {
        None
    }
}

/// Text that a rule is held against.
pub fn held<T>(value: &Value, rule: impl FnOnce(&str) -> values::Read<T>) -> Read<T> {
    rule(text(value)?).or_else(|why| wrong(why.detail, why.fix))
}

/// A list in which nothing is there twice.
pub fn no_twice(list: Vec<String>, detail: &str) -> Read<Vec<String>> {
    let twice = values::twice(&list).map(|at| {
        let field = format!("[{at}]");
        Fault::new(field, Code::ValueWrong, detail, "Leave it out here.")
    });
    let faults: Vec<_> = twice.collect();
    if faults.is_empty() {
        Ok(list)
    } else {
        Err(faults)
    }
}

/// A new short name.
pub fn name(value: &Value) -> Read<String> {
    held(value, values::name)
}

/// What people read, as it is kept.
pub fn title(value: &Value) -> Read<String> {
    held(value, values::title)
}

/// A first or a last name, where empty text stands for none.
pub fn name_part(value: &Value) -> Read<Option<String>> {
    if value.as_str() == Some("") {
        return Ok(None);
    }
    title(value).map(Some)
}

/// An email address.
pub fn mail_address(value: &Value) -> Read<String> {
    held(value, values::mail_address)
}

/// What stands after the @ of an address. Not a whole ending, under which everybody buys theirs.
pub fn domain(value: &Value) -> Read<String> {
    hallkeep_sign_up::domain(text(value)?).map_or_else(
        || {
            wrong(
                "This is no domain that somebody has, such as northwind.example. A whole ending like com is none.",
                "Give what stands after the @ in their addresses, without the @.",
            )
        },
        Ok,
    )
}

/// What another system calls something. It is compared exactly and shown to people.
pub fn outside_id(value: &Value) -> Read<String> {
    held(value, values::outside_id)
}

/// Where people may be sent after signing in.
pub fn redirect_addresses(value: &Value, public: bool) -> Read<Vec<String>> {
    addresses_by(value, |sent| values::redirect_address(sent, public))
}

/// Other addresses at the app that Hallkeep may send people to.
pub fn addresses(value: &Value, public: bool) -> Read<Vec<String>> {
    addresses_by(value, |sent| values::address(sent, public))
}

/// They are kept exactly as they are sent.
fn addresses_by(value: &Value, read: impl Fn(&str) -> values::Read<String>) -> Read<Vec<String>> {
    let list = each(value, MOST_ADDRESSES, FEWER_ADDRESSES, |value| {
        held(value, &read)
    })?;
    no_twice(list, "This address is in the list before.")
}

pub fn some_redirect_addresses(value: &Value, public: bool) -> Read<Vec<String>> {
    let list = redirect_addresses(value, public)?;
    if list.is_empty() {
        return wrong(
            "There is no address, so nobody could be sent back to the app.",
            "Give at least one. The app's own documentation says which, often under \"redirect URI\" or \"callback URL\". An app that knows nothing of sign-in needs none once it has a front check.",
        );
    }
    Ok(list)
}

/// One address that a browser opens, or that Hallkeep itself asks.
pub fn web_address(value: &Value) -> Read<String> {
    held(value, values::web_address)
}

/// One that people are sent to, with nothing in it that a browser reads in another way than it looks.
pub fn link_address(value: &Value) -> Read<String> {
    held(value, values::link_address)
}

#[cfg(test)]
mod tests {
    use hallkeep_core::GroupId;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_reference_is_an_id_or_a_name() {
        let id = GroupId::new();
        let read = |sent: &str| reference(sent, GroupId::from_uuid);
        assert_eq!(read(&id.to_string()), Some(Ref::Id(id)));
        assert_eq!(read("staff"), Some(Ref::Name("staff".to_owned())));
        for neither in ["", "Staff", "a b", "a\0", "../a", &"a".repeat(64)] {
            assert_eq!(read(neither), None, "{neither:?}");
        }
    }

    #[test]
    fn a_list_of_addresses_has_none_twice_and_not_too_many() {
        let some = |list: Value| some_redirect_addresses(&list, false);
        assert!(some(json!(["https://a.example.com"])).is_ok());
        assert!(some(json!([])).is_err());
        assert!(addresses(&json!([]), false).is_ok());
        let faults = some(json!(["https://a.example.com", "https://a.example.com"])).unwrap_err();
        assert_eq!(faults[0].field, "[1]");
        let many: Vec<_> = (0..51)
            .map(|at| format!("https://a.example.com/{at}"))
            .collect();
        assert!(some(json!(many)).is_err());
        assert!(some(json!(many[..50])).is_ok());
    }

    #[test]
    fn an_address_of_the_front_check_is_not_for_the_list() {
        let some = |list: Value| some_redirect_addresses(&list, false);
        let own = [
            "https://a.example.com/_hallkeep/back",
            "https://a.example.com/x",
            "http://localhost:3000/_hallkeep/x?y",
            "https://a.example.com/x/../_hallkeep/back",
        ];
        let faults = some(json!(own)).unwrap_err();
        let at: Vec<_> = faults.iter().map(|fault| fault.field.as_str()).collect();
        assert_eq!(at, ["[0]", "[2]", "[3]"]);
        for other in [
            "https://a.example.com/a/_hallkeep/back",
            "https://_hallkeep.example.com/",
        ] {
            assert!(some(json!([other])).is_ok());
        }
    }
}
