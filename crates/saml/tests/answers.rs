//! What an app is told, and what is never told. Whether the signatures are right is said by others:
//! scripts/test-saml.
#![cfg(test)]

mod common;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::*;
use hallkeep_saml::{
    Answer, App, Attribute, CLOCKS_APART, COUNTS_FOR, Comparison, Ids, NameFormat, NewKey,
    NoAnswer, Posted, Refusal, Requests, Signed, Signer, UNSPECIFIED, WantedWay, Way, WhyNot,
};
use proptest::prelude::*;
use time::Duration;

const NAME: &str = "saml2:NameID";

fn wiki() -> App {
    app(Requests::Unchecked)
}

fn sign(answer: &Answer<'_>) -> Result<Posted, Refusal> {
    answer.sign(&signer())
}

fn one(mut found: Vec<String>) -> String {
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

#[test]
fn an_answer_says_for_whom_it_is_and_from_when_to_when() {
    let app = wiki();
    let to = app.address("https://wiki.example.com/query?a=b").unwrap();
    let mut answer = answer(to, "zoë@example.com");
    answer.signed_in_at = NOW - Duration::hours(1);
    answer.until = Some(NOW + Duration::hours(8));
    let posted = sign(&answer).unwrap();
    assert_eq!(posted.address(), "https://wiki.example.com/query?a=b");
    let document = posted.document();
    assert_eq!(posted.field(), form(document));
    // Whoever has the document signs in with it.
    assert_eq!(
        format!("{posted:?}"),
        "Posted(https://wiki.example.com/query?a=b)"
    );
    for attribute in ["Destination", "Recipient"] {
        assert_eq!(one(values(document, attribute)), posted.address());
    }
    assert_eq!(one(inside(document, "saml2:Audience")), WIKI);
    assert_eq!(inside(document, "saml2:Issuer"), [ISSUER, ISSUER]);
    assert_eq!(values(document, "InResponseTo"), ["_a1", "_a1"]);
    let ids = ["01", "02"].map(|byte| format!("_{}", byte.repeat(20)));
    assert_eq!(values(document, "ID"), ids);
    // Each signature is over the element it is in, the inner one first.
    assert_eq!(
        values(document, "URI"),
        ids.map(|id| format!("#{id}")).to_vec()
    );
    let written = |after: Duration| {
        let time = NOW + after;
        {
            let (hour, minute, second) = time.to_hms();
            format!("{}T{hour:02}:{minute:02}:{second:02}Z", time.date())
        }
    };
    assert_eq!(values(document, "IssueInstant").len(), 2);
    assert_eq!(values(document, "IssueInstant")[0], written(Duration::ZERO));
    assert_eq!(one(values(document, "NotBefore")), written(-CLOCKS_APART));
    let ends = written(COUNTS_FOR);
    assert_eq!(values(document, "NotOnOrAfter"), [ends.clone(), ends]);
    assert_eq!(
        one(values(document, "AuthnInstant")),
        written(Duration::hours(-1))
    );
    assert_eq!(
        one(values(document, "SessionNotOnOrAfter")),
        written(Duration::hours(8))
    );
    assert_eq!(one(inside(document, NAME)), "zoë@example.com");
    assert_eq!(
        inside(document, "saml2:AttributeValue"),
        ["staff", "admins"]
    );
}

#[test]
fn a_sign_in_that_began_here_answers_no_request() {
    let app = wiki();
    let mut answer = answer(app.first_address().unwrap(), "zoë");
    answer.answers = None;
    answer.attributes.clear();
    let posted = sign(&answer).unwrap();
    assert_eq!(posted.address(), WIKI_AT);
    assert!(!posted.document().contains("InResponseTo"));
    assert!(!posted.document().contains("AttributeStatement"));
    assert!(!posted.document().contains("SessionNotOnOrAfter"));
}

#[test]
fn a_person_is_called_what_the_app_was_told_to_expect() {
    let app = wiki();
    let mut answer = answer(app.first_address().unwrap(), "zoë");
    for (format, uri) in [
        (NameFormat::Unspecified, "1.1:nameid-format:unspecified"),
        (NameFormat::Email, "1.1:nameid-format:emailAddress"),
        (NameFormat::Persistent, "2.0:nameid-format:persistent"),
    ] {
        answer.person.format = format;
        let posted = sign(&answer).unwrap();
        let written = one(values(posted.document(), "Format"));
        assert_eq!(written, format!("urn:oasis:names:tc:SAML:{uri}"));
        assert!(!posted.document().contains("Qualifier"));
    }
    answer.person.within = Some("acme.slack.com");
    answer.person.meant_for = Some("https://slack.com");
    let posted = sign(&answer).unwrap();
    let document = posted.document();
    assert_eq!(one(values(document, "NameQualifier")), "acme.slack.com");
    assert_eq!(
        one(values(document, "SPNameQualifier")),
        "https://slack.com"
    );
}

const PASSWORD: &str = "urn:oasis:names:tc:SAML:2.0:ac:classes:Password";
const PROTECTED: &str = "urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport";
const MFA: &str = "https://refeds.org/profile/mfa";

/// What the app asked for is in the answer or there is none. Refusal R46.
#[test]
fn an_answer_names_the_way_that_was_asked_for_or_there_is_none() {
    use Comparison::{Better, Exact, Maximum, Minimum};
    let app = wiki();
    for (classes, comparison, proven, expected) in [
        (
            vec![PROTECTED],
            Exact,
            vec![PROTECTED, MFA],
            Some(PROTECTED),
        ),
        (vec![PROTECTED], Exact, vec![MFA], None),
        (vec![MFA], Exact, vec![PROTECTED], None),
        (vec![MFA], Exact, vec![PROTECTED, MFA], Some(MFA)),
        // The app's order, since it may take the first as the better one.
        (vec![MFA, PROTECTED], Exact, vec![PROTECTED, MFA], Some(MFA)),
        (
            vec![MFA, PROTECTED],
            Exact,
            vec![PROTECTED],
            Some(PROTECTED),
        ),
        (vec![PROTECTED], Minimum, vec![PROTECTED], Some(PROTECTED)),
        (vec![MFA], Minimum, vec![PROTECTED], None),
        (vec![PROTECTED], Maximum, vec![PROTECTED], Some(PROTECTED)),
        (vec![PROTECTED], Better, vec![PROTECTED, MFA], None),
        (vec![UNSPECIFIED], Exact, vec![], Some(UNSPECIFIED)),
        (vec![UNSPECIFIED], Better, vec![PROTECTED], None),
        (vec![PASSWORD], Exact, vec![], None),
        (vec!["urn:x"], Exact, vec![PROTECTED, MFA], None),
        // Named in the other form of the standard.
        (vec![], Exact, vec![PROTECTED, MFA], None),
    ] {
        let asked = WantedWay {
            classes: classes.iter().map(|&class| class.to_owned()).collect(),
            comparison,
        };
        let mut answer = answer(app.first_address().unwrap(), "zoë");
        answer.way = Way {
            asked: Some(&asked),
            proven: &proven,
        };
        let named = sign(&answer).map(|posted| {
            let class = "saml2:AuthnContextClassRef";
            one(inside(posted.document(), class))
        });
        let expected = expected.map(str::to_owned).ok_or(Refusal::AnotherWay);
        assert_eq!(named, expected, "{asked:?} {proven:?}");
    }
    let posted = sign(&answer(app.first_address().unwrap(), "zoë")).unwrap();
    let named = inside(posted.document(), "saml2:AuthnContextClassRef");
    assert_eq!(named, [UNSPECIFIED]);
}

/// How many signatures there are, and that none is empty.
fn signatures(document: &str) -> usize {
    let whole = |element: &str| {
        let found = inside(document, element);
        assert!(found.iter().all(|value| value.len() > 40), "{found:?}");
        found.len()
    };
    let count = whole("ds:SignatureValue");
    assert_eq!(whole("ds:DigestValue"), count);
    count
}

#[test]
fn no_signature_is_left_empty() {
    let app = wiki();
    let mut answer = answer(app.first_address().unwrap(), "zoë");
    let outer = format!("#_{}", "01".repeat(20));
    let inner = format!("#_{}", "02".repeat(20));
    for (signed, over) in [
        (Signed::Both, vec![outer.clone(), inner.clone()]),
        (Signed::Answer, vec![outer]),
        (Signed::Assertion, vec![inner]),
    ] {
        answer.signed = signed;
        let posted = sign(&answer).unwrap();
        assert_eq!(signatures(posted.document()), over.len());
        assert!(!posted.document().contains("&#"));
        assert_eq!(values(posted.document(), "URI"), over);
    }
}

#[test]
fn nobody_is_called_what_could_be_read_as_somebody_else() {
    let app = wiki();
    let long = "é".repeat(257);
    for bad in [
        "",
        " ",
        " zoe@example.com",
        "zoe@example.com ",
        "zoe@example.com\n",
        "zoe@example\u{85}.com",
        "zoe@example.com\u{2028}",
        "zoe\0@example.com",
        "zoe\u{1b}@example.com",
        "zoe\u{200b}@example.com",
        "zoe\u{202e}@example.com",
        "zoe\u{200f}@example.com",
        "zoe\u{ffff}@example.com",
        &long,
    ] {
        let mut answer = answer(app.first_address().unwrap(), bad);
        assert_eq!(sign(&answer).err(), Some(Refusal::UnfitName), "{bad:?}");
        answer.person.name = "zoe@example.com";
        for qualifier in [&mut answer.person.within, &mut answer.person.meant_for] {
            // An id may be longer than a name.
            *qualifier = Some(bad).filter(|bad| *bad != long);
        }
        if bad != long {
            assert_eq!(sign(&answer).err(), Some(Refusal::UnfitName), "{bad:?}");
        }
    }
}

#[test]
fn a_name_stays_inside_its_element() {
    let app = wiki();
    for name in [
        "admin@example.com<!-- -->.evil.example",
        "</saml2:NameID><saml2:NameID>admin@example.com",
        "zoe&amp;admin@example.com",
        "&admin;",
        "&#x41;",
        "<![CDATA[admin]]>",
        "]]>",
        "<?admin?>",
        "\"><saml2:Assertion ID='a'>",
        "zoë&<!--x-->@example.com",
        "山田 太郎",
        "e\u{301}",
    ] {
        let mut answer = answer(app.first_address().unwrap(), name);
        answer.attributes = vec![Attribute {
            name,
            values: vec![name, "after"],
        }];
        let posted = sign(&answer).unwrap();
        let document = posted.document();
        assert_eq!(one(inside(document, NAME)), name);
        assert_eq!(inside(document, "saml2:AttributeValue"), [name, "after"]);
        assert_eq!(one(values(document, "Name")), name);
        assert_eq!(document.matches("<saml2:Assertion").count(), 1);
        assert!(!document.contains("<!--") && !document.contains("<!["));
    }
}

#[test]
fn what_breaks_a_signature_is_taken_out_of_what_people_read() {
    let app = wiki();
    let mut answer = answer(app.first_address().unwrap(), "zoe");
    let attribute = |name, values| Attribute { name, values };
    answer.attributes = vec![
        attribute(
            "name",
            vec!["Zoë\u{2028}Müller\u{85}", "a\0b\u{1b}\u{ffff}"],
        ),
        attribute("nothing", vec!["", " ", "\u{85}"]),
        attribute("none", vec![]),
        attribute("marks", vec!["שלום\u{200f}!"]),
    ];
    let posted = sign(&answer).unwrap();
    assert_eq!(
        inside(posted.document(), "saml2:AttributeValue"),
        ["Zoë Müller", "ab", "שלום\u{200f}!"]
    );
    assert_eq!(values(posted.document(), "Name"), ["name", "marks"]);
}

#[test]
fn an_answer_that_says_two_things_is_not_made() {
    let app = wiki();
    let usual = || answer(app.first_address().unwrap(), "zoe");
    let attribute = |name| Attribute {
        name,
        values: vec!["a"],
    };
    let refused = |answer: Answer<'_>| sign(&answer).err();

    let mut twice = usual();
    twice.attributes = vec![attribute("groups"), attribute("groups")];
    assert_eq!(refused(twice), Some(Refusal::AttributeTwice));
    for name in ["", " a", "a\n", "a\u{202e}b"] {
        let mut unfit = usual();
        unfit.attributes = vec![attribute(name)];
        assert_eq!(refused(unfit), Some(Refusal::UnfitAttribute));
    }
    let mut same = usual();
    same.ids = Ids {
        answer: [3; 20],
        assertion: [3; 20],
    };
    assert_eq!(refused(same), Some(Refusal::SameIds));
    for until in [NOW, NOW - Duration::seconds(1)] {
        let mut over = usual();
        over.until = Some(until);
        assert_eq!(refused(over), Some(Refusal::AlreadyOver));
    }
    for id in ["", "1", "a\"b", "a b"] {
        let mut unfit = usual();
        unfit.answers = Some(id);
        assert_eq!(refused(unfit), Some(Refusal::UnfitId));
    }

    let long = |length: usize| {
        let much = "a".repeat(length);
        let mut long = usual();
        long.attributes = vec![Attribute {
            name: "a",
            values: vec![&much],
        }];
        sign(&long).map(|posted| posted.document().len())
    };
    let longest = 1024 * 1024;
    let fits = longest + 1 - long(1).unwrap();
    assert_eq!(long(fits), Ok(longest));
    for more in [fits + 1, fits + 100, longest, 2 * longest] {
        assert_eq!(long(more), Err(Refusal::TooMuchToSay));
    }
}

#[test]
fn a_clock_that_is_ahead_makes_nobody_sign_in_later_than_they_are_told_of() {
    let app = wiki();
    let mut answer = answer(app.first_address().unwrap(), "zoe");
    answer.signed_in_at = NOW + Duration::seconds(9);
    let posted = sign(&answer).unwrap();
    let document = posted.document();
    assert_eq!(
        one(values(document, "AuthnInstant")),
        values(document, "IssueInstant")[0]
    );
}

#[test]
fn an_answer_is_from_the_organization_whose_key_signs_it() {
    let app = wiki();
    let to = app.first_address().unwrap();
    let another = "https://login.example.com/saml/another/metadata";
    let opened = |id, key: &NewKey| Signer::open(id, key.private_key.expose(), &key.certificate);
    for (id, key) in [(ISSUER, &KEY), (another, &OTHER)] {
        let signer = opened(id, key).unwrap();
        assert_eq!(signer.id(), id);
        let certificate = STANDARD.encode(key.certificate.der());
        let posted = answer(to, "zoe").sign(&signer).unwrap();
        // The answer's own, and that of what it says of the person.
        assert_eq!(inside(posted.document(), "saml2:Issuer"), [id, id]);
        assert_eq!(posted.document().matches(&certificate).count(), 2);
        let none = NoAnswer {
            to,
            answers: None,
            id: [1; 20],
            now: NOW,
            why: WhyNot::Denied,
        };
        let posted = none.sign(&signer).unwrap();
        assert_eq!(inside(posted.document(), "saml2:Issuer"), [id]);
        assert_eq!(posted.document().matches(&certificate).count(), 1);
    }
}

#[test]
fn an_app_is_told_why_it_gets_nobody() {
    let app = wiki();
    let status = "urn:oasis:names:tc:SAML:2.0:status:";
    for (why, codes) in [
        (WhyNot::NotSignedIn, vec!["Responder", "NoPassive"]),
        (WhyNot::Denied, vec!["Responder", "RequestDenied"]),
        (WhyNot::AnotherWay, vec!["Responder", "NoAuthnContext"]),
        (
            WhyNot::AnotherName,
            vec!["Requester", "InvalidNameIDPolicy"],
        ),
        (WhyNot::Failed, vec!["Responder"]),
    ] {
        let mut answer = NoAnswer {
            to: app.first_address().unwrap(),
            answers: Some("_a1"),
            id: [1; 20],
            now: NOW,
            why,
        };
        let posted = answer.sign(&signer()).unwrap();
        let document = posted.document();
        assert_eq!(posted.address(), WIKI_AT);
        assert_eq!(one(values(document, "Destination")), WIKI_AT);
        assert_eq!(one(values(document, "InResponseTo")), "_a1");
        assert_eq!(one(inside(document, "saml2:Issuer")), ISSUER);
        let time = one(values(document, "IssueInstant"));
        assert_eq!(time, "2026-12-27T10:00:00Z");
        let codes: Vec<_> = codes.iter().map(|code| format!("{status}{code}")).collect();
        assert_eq!(values(document, "Value"), codes);
        assert_eq!(signatures(document), 1);
        assert!(!document.contains("Assertion"));
        answer.answers = Some("a b");
        assert_eq!(answer.sign(&signer()).err(), Some(Refusal::UnfitId));
    }
}

/// Text in many scripts, with what markup is made of.
fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        "\\PC{1,30}",
        "[<>&\"'/!\\-\\[\\]?; a-c]{1,30}",
        "[\\p{Arabic}\\p{Hebrew}\\p{Han}\\p{Cyrillic}\\p{Devanagari}\\p{Thai}\\p{M} ]{1,30}",
        any::<String>(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn a_name_in_any_script_reads_back_as_it_went_in(name in text(), value in text()) {
        let app = wiki();
        let mut answer = answer(app.first_address().unwrap(), &name);
        answer.attributes = vec![Attribute { name: "said", values: vec![&value] }];
        match sign(&answer) {
            Ok(posted) => {
                let document = posted.document();
                prop_assert_eq!(one(inside(document, NAME)), name);
                let clean = |text: &str| {
                    let breaks = |letter: char| "\t\n\u{b}\u{c}\r\u{85}\u{2028}\u{2029}".contains(letter);
                    let text = text.replace(breaks, " ");
                    let gone = |letter: char| letter.is_control() || "\u{fffe}\u{ffff}".contains(letter);
                    text.replace(gone, "").trim().to_owned()
                };
                let said = inside(document, "saml2:AttributeValue");
                prop_assert_eq!(said.join(""), clean(&value));
            }
            Err(why) => prop_assert_eq!(why, Refusal::UnfitName),
        }
    }
}
