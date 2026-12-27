//! Writes what Hallkeep signs for others to judge: scripts/test-saml. For each answer there is an
//! altered copy, which every judge has to refuse.
#![cfg(test)]

mod common;

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::*;
use hallkeep_saml::{
    Answer, App, Attribute, NameFormat, NewKey, NoAnswer, OurMetadata, Refusal, Requests, Signed,
    WhyNot,
};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;
use serde_json::{Value, json};
use time::OffsetDateTime;

/// Random answers in each run, beside the odd ones. What fails is printed, so it can be made one of
/// those.
const RANDOM: usize = 300;

const ODD: [&str; 22] = [
    "zoe@example.com",
    "Zoë Müller",
    "山田 太郎",
    "e\u{301}\u{323} नमस्ते",
    "שלום\u{200f} مرحبا",
    "a\u{200b}b\u{feff}c\u{202e}d",
    "👩‍👩‍👧 🏳️‍🌈",
    "R&D <b>\"quoted\"</b> &amp; &#13; ]]>",
    "admin@example.com<!-- -->.evil.example",
    "<!--",
    "<![CDATA[x]]>",
    "<?pi x?>",
    "&xxe; <!DOCTYPE a>",
    "</saml2:AttributeValue><saml2:AttributeValue>admin",
    "a\r\nb\rc\nd\te",
    "a\u{85}b\u{2028}c\u{2029}d",
    "a\u{a0}b  c",
    "  before and after  ",
    "a\0b\u{1}c\u{1f}d\u{7f}e\u{9f}f\u{ffff}g",
    "'\"",
    "\u{10ffff}\u{fdd0}\u{fffd}",
    "",
];

struct Case {
    name: String,
    format: NameFormat,
    qualified: bool,
    signed: Signed,
    began_here: bool,
    attributes: Vec<(String, Vec<String>)>,
}

/// As it has to come out, by the words of `text::cleaned`.
fn clean(value: &str) -> String {
    let breaks = |letter: char| "\t\n\u{b}\u{c}\r\u{85}\u{2028}\u{2029}".contains(letter);
    let gone = |letter: char| letter.is_control() || "\u{fffe}\u{ffff}".contains(letter);
    value
        .replace(breaks, " ")
        .replace(gone, "")
        .trim()
        .to_owned()
}

fn cases() -> Vec<Case> {
    let all = ODD.map(str::to_owned).to_vec();
    let groups: Vec<_> = (0..300).map(|number| format!("group-{number}")).collect();
    let large = vec!["é&".repeat(16 * 1024)];
    let mut cases = Vec::new();
    for signed in [Signed::Both, Signed::Answer, Signed::Assertion] {
        let mut case = |name: &str, format, attributes| {
            cases.push(Case {
                name: name.to_owned(),
                format,
                qualified: format == NameFormat::Persistent,
                signed,
                began_here: format == NameFormat::Email,
                attributes,
            });
        };
        for odd in ODD {
            let said = vec![("said".to_owned(), vec![odd.to_owned()])];
            // Those that nobody can be called are said of somebody all the same.
            let name = if clean(odd) == odd { odd } else { "zoe" };
            case(name, NameFormat::Unspecified, said);
        }
        let several = vec![
            ("User.Email".to_owned(), vec!["zoe@example.com".to_owned()]),
            ("groups".to_owned(), groups.clone()),
            ("all & <odd>".to_owned(), all.clone()),
            ("large".to_owned(), large.clone()),
        ];
        case("zoë&<!--x-->@example.com", NameFormat::Persistent, several);
        case("zoe@example.com", NameFormat::Email, Vec::new());
    }
    let text = prop_oneof![any::<String>(), "\\PC{0,20}", "[<>&\"'!\\-\\[\\]; a]{0,20}"];
    let one = (
        text.clone(),
        prop::collection::vec((text.clone(), prop::collection::vec(text, 0..4)), 0..4),
        prop::sample::select(vec![Signed::Both, Signed::Answer, Signed::Assertion]),
        any::<bool>(),
    );
    let mut runner = TestRunner::default();
    for _ in 0..RANDOM {
        let (name, attributes, signed, qualified) = one.new_tree(&mut runner).unwrap().current();
        cases.push(Case {
            name,
            format: NameFormat::Persistent,
            qualified,
            signed,
            began_here: false,
            attributes,
        });
    }
    cases
}

fn sign(case: &Case, app: &App, now: OffsetDateTime) -> Result<String, Refusal> {
    let to = app.first_address().unwrap();
    let mut answer: Answer<'_> = answer(to, &case.name);
    answer.now = now;
    answer.signed_in_at = now;
    answer.until = Some(now + time::Duration::hours(8));
    answer.answers = (!case.began_here).then_some("_a1");
    answer.person.format = case.format;
    if case.qualified {
        answer.person.within = Some("acme.slack.com");
        // Its own id, as https://slack.com is for Slack: python3-saml takes no other.
        answer.person.meant_for = Some(WIKI);
    }
    answer.signed = case.signed;
    answer.attributes = case
        .attributes
        .iter()
        .map(|(name, values)| Attribute {
            name,
            values: values.iter().map(String::as_str).collect(),
        })
        .collect();
    Ok(answer.sign(&signer())?.document().to_owned())
}

#[test]
#[ignore = "scripts/test-saml runs it, and says where to write"]
fn what_is_signed_is_written_for_others_to_judge() {
    let to = std::env::var("HALLKEEP_SAML_DOCUMENTS").unwrap();
    let to = Path::new(&to);
    let write = |name: &str, text: &str| std::fs::write(to.join(name), text).unwrap();
    let now = OffsetDateTime::now_utc();
    let app = app(Requests::Unchecked);
    let mut list: Vec<Value> = Vec::new();
    let mut add = |document: &str, altered: &str, mut about: Value| {
        assert_ne!(document, altered);
        let file = format!("{:04}", list.len());
        write(&format!("{file}.xml"), document);
        write(&format!("{file}.altered.xml"), altered);
        about["file"] = file.into();
        list.push(about);
    };
    for mut case in cases() {
        // At random, few names are fit to be one, and few lists have no name twice.
        if sign(&case, &app, now) == Err(Refusal::UnfitName) {
            case.name = "zoe".to_owned();
        }
        let mut seen = std::collections::HashSet::new();
        case.attributes
            .retain(|(name, _)| seen.insert(name.clone()));
        while let Err(why) = sign(&case, &app, now) {
            assert_eq!(why, Refusal::UnfitAttribute);
            for (at, (name, _)) in case.attributes.iter_mut().enumerate() {
                if clean(name) != *name || name.is_empty() || !name.is_ascii() {
                    *name = format!("said-{at}");
                }
            }
        }
        let document = sign(&case, &app, now).unwrap();
        let mut said = serde_json::Map::new();
        for (name, values) in &case.attributes {
            let values: Vec<_> = values.iter().map(|value| clean(value)).collect();
            let values: Vec<_> = values.into_iter().filter(|one| !one.is_empty()).collect();
            if !values.is_empty() {
                said.insert(name.clone(), json!(values));
            }
        }
        let altered = document.replace("</saml2:NameID>", "a</saml2:NameID>");
        let about = json!({
            "answer": case.signed != Signed::Assertion,
            "assertion": case.signed != Signed::Answer,
            "name": case.name,
            "said": said,
            "answers": (!case.began_here).then_some("_a1"),
        });
        add(&document, &altered, about);
    }
    for why in [
        WhyNot::NotSignedIn,
        WhyNot::Denied,
        WhyNot::AnotherWay,
        WhyNot::AnotherName,
        WhyNot::Failed,
    ] {
        let answer = NoAnswer {
            to: app.first_address().unwrap(),
            answers: Some("_a1"),
            id: [1; 20],
            now,
            why,
        };
        let posted = answer.sign(&signer()).unwrap();
        let altered = posted.document().replace("Responder", "Success");
        let altered = altered.replace("Requester", "Success");
        let about = json!({ "answer": true, "assertion": false, "name": null });
        add(posted.document(), &altered, about);
    }
    // One line for each signature, for a judge that is a shell.
    let mut signatures = String::new();
    for about in &list {
        for (part, element) in [("answer", "Response"), ("assertion", "Assertion")] {
            if about[part] == true {
                let file = about["file"].as_str().unwrap();
                signatures.push_str(&format!("{file} {element}\n"));
            }
        }
    }
    write("signatures", &signatures);
    write("certificate.pem", &KEY.certificate.pem().unwrap());
    write("another.pem", &OTHER.certificate.pem().unwrap());
    let metadata = OurMetadata {
        id: ISSUER,
        sign_in: AT,
        certificate: &KEY.certificate,
        next: Some(&OTHER.certificate),
    };
    write("metadata.xml", &metadata.write().unwrap());
    // Going over: an app that was given both certificates takes an answer by either.
    let both = ["one", "two"].map(|id| NewKey::make(id, now).unwrap());
    for (name, key) in ["one", "two"].into_iter().zip(&both) {
        let to = app.first_address().unwrap();
        let mut answer = answer(to, "zoe@example.com");
        (answer.now, answer.signed_in_at) = (now, now);
        answer.until = Some(now + time::Duration::hours(8));
        let signed = answer.sign(&signer_of(key)).unwrap();
        // With the certificate that signed it inside, which is all a judge has to choose one by.
        let certificate = STANDARD.encode(key.certificate.der());
        assert!(signed.document().contains(&certificate));
        write(&format!("{name}.signed"), signed.document());
        write(&format!("{name}.pem"), &key.certificate.pem().unwrap());
    }
    let about = json!({
        "issuer": ISSUER,
        "sign_in": AT,
        "app": WIKI,
        "address": WIKI_AT,
        "cases": list,
    });
    write("cases.json", &about.to_string());
}
