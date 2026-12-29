//! What cannot be seen from outside of the crate: the library by itself, without the second look.

use std::path::Path;

use hallkeep_core::OutsideLoginId;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::*;
use crate::Certificate;
use crate::library::Read;

/// An answer of `tests/saml` and what whoever judges it goes by.
struct Case {
    name: String,
    document: String,
    pem: String,
    login: Login,
    asked: String,
    now: OffsetDateTime,
    /// Who may come out of it, if anybody does.
    signed: Option<String>,
}

fn cases() -> Vec<Case> {
    let of_ours = Path::new(env!("CARGO_MANIFEST_DIR"));
    let list = |folder: &Path| -> Value {
        serde_json::from_str(&std::fs::read_to_string(folder.join("cases.json")).unwrap()).unwrap()
    };
    let hostile = of_ours.join("../../tests/saml/hostile/answers");
    let sent = of_ours.join("../../tests/saml/sent");
    let (all, real) = (list(&hostile), list(&sent));
    let of = |folder: &Path, case: &Value, given: &Value| {
        let given = |name: &str| {
            let own = case.get(name).unwrap_or(&given[name]);
            own.as_str().unwrap().to_owned()
        };
        let name = case["name"].as_str().unwrap().to_owned();
        let document = std::fs::read(folder.join(format!("{name}.xml"))).unwrap();
        let pem = std::fs::read_to_string(folder.join(given("certificate"))).unwrap();
        let login = Login::new(SetUp {
            id: OutsideLoginId::new(),
            them: &given("them"),
            sign_in: "https://sso.example.com/sign-in",
            certificates: vec![Certificate::from_text(&pem).unwrap()],
            us: &given("us"),
            back_to: &given("back_to"),
            address_in: None,
            name_in: None,
        });
        let signed = case.get("takes").or(case.get("or_reads"));
        Case {
            name,
            document: String::from_utf8(document).unwrap(),
            pem,
            login: login.unwrap(),
            asked: given("asked"),
            now: OffsetDateTime::parse(&given("at"), &Rfc3339).unwrap(),
            signed: signed.map(|name| name.as_str().unwrap().to_owned()),
        }
    };
    let made = all["cases"].as_array().unwrap().iter();
    let real = real.as_array().unwrap().iter();
    made.map(|case| of(&hostile, case, &all["given"]))
        .chain(real.map(|case| of(&sent, case, &case["given"])))
        .collect()
}

impl Case {
    /// What the library alone makes of it.
    fn alone(&self) -> Result<Read, Fault> {
        self.login
            .reader
            .read(&self.document, &self.asked, self.now)
    }
}

/// The counting finds what was found so far. What protects is that nothing is read but what was signed, so with
/// the whole look taken away nobody else comes out either.
#[test]
fn without_the_second_look_nobody_comes_out_whom_nobody_signed() {
    let mut passed = Vec::new();
    for case in cases() {
        let Ok(read) = case.alone() else {
            assert!(
                case.signed.is_none() || case.name.starts_with("to-"),
                "{}",
                case.name
            );
            continue;
        };
        let name = read.name.unwrap().value;
        match &case.signed {
            Some(signed) => assert_eq!(&name, signed, "{}", case.name),
            None => {
                assert!(name == "robin@northwind.example" || name.is_empty());
                passed.push(case.name);
            }
        }
    }
    // Refused by the look, but for the empty name.
    let only_the_look = [
        "wrapped-3",
        "wrapped-7",
        "unsigned-behind",
        "no-name",
        "sent-to-another-address",
        "issuer-of-the-answer",
        "they-said-no",
    ];
    assert_eq!(passed, only_the_look);
}

/// Every one that has a second assertion in it, wherever that stands.
#[test]
fn no_wrapped_answer_gives_the_forged_name_when_nothing_is_counted() {
    let mut wrapped = 0;
    for case in cases() {
        let Ok(answer) = crate::library::Element::answer(&case.document) else {
            continue;
        };
        if answer.count(&["Assertion"]) < 2 {
            continue;
        }
        wrapped += 1;
        if let Ok(read) = case.alone() {
            assert_eq!(
                read.name.unwrap().value,
                "robin@northwind.example",
                "{}",
                case.name
            );
            assert_eq!(read.id, "_assertion-1", "{}", case.name);
        }
        let holds = look::holds(&case.document, &case.login, "_assertion-1", &case.asked);
        assert_eq!(holds, Err(Fault::NotOneAssertion), "{}", case.name);
    }
    assert_eq!(wrapped, 24);
}

/// The one that stands in the answer is the one that was read.
#[test]
fn an_answer_with_another_assertion_than_the_one_that_was_read_is_refused() {
    let all = cases();
    let case = all
        .iter()
        .find(|case| case.name == "good-assertion")
        .unwrap();
    let holds = |id| look::holds(&case.document, &case.login, id, &case.asked);
    assert_eq!(holds("_assertion-1"), Ok(()));
    assert_eq!(holds("_assertion-2"), Err(Fault::NotOneAssertion));
}

/// Writes for each answer that the library takes what it read it from. `xmlsec1` has to have hashed the very same
/// bytes.
#[test]
#[ignore = "scripts/test-saml runs it, and says where to write"]
fn what_was_read_is_written_for_xmlsec1_to_compare() {
    let to = std::env::var("HALLKEEP_SAML_DOCUMENTS").unwrap();
    let to = Path::new(&to);
    let mut list = String::new();
    for case in cases() {
        if case.alone().is_err() {
            continue;
        }
        let signed = case.login.reader.signed(&case.document).unwrap();
        let element = if signed.contains("Response ") {
            "Response"
        } else {
            "Assertion"
        };
        let write = |end: &str, text: &str| {
            std::fs::write(to.join(format!("{}.{end}", case.name)), text).unwrap();
        };
        write("xml", &case.document);
        write("read", &signed);
        write("pem", &case.pem);
        list.push_str(&format!("{} {element}\n", case.name));
    }
    std::fs::write(to.join("taken"), list).unwrap();
}
