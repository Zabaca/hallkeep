//! What a customer's own SAML server answers, taken or refused through what the crate gives out: every answer of
//! `tests/saml/hostile` and `tests/saml/sent`, and more that are made and signed here by hand.
#![cfg(test)]

mod common;

use std::path::Path;
use std::sync::LazyLock;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeyPair;
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, RSA_PKCS1_SHA256, RSA_PSS_SHA256, RsaEncoding,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::{KEY, OTHER};
use hallkeep_core::OutsideLoginId;
use hallkeep_saml::outside::{
    Begun, Fault, LONGEST_POSTED, Login, Returned, Said, SetUp, Whose, seems_to_answer,
};
use hallkeep_saml::{Certificate, NewKey};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

// Those that others made.

/// Each named by itself: that is how `scripts/touched` finds what this reads.
const HOSTILE: &str = "../../tests/saml/hostile/answers";
const SENT: &str = "../../tests/saml/sent";

fn file(folder: &str, name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
    std::fs::read(folder.join(name)).unwrap()
}

fn listed(folder: &str) -> Value {
    serde_json::from_slice(&file(folder, "cases.json")).unwrap()
}

/// The word of `cases.json` for a refusal.
fn word(why: Fault) -> &'static str {
    match why {
        Fault::NotSigned => "signature",
        Fault::UnfitSignature => "algorithm",
        Fault::Encrypted => "encrypted",
        Fault::NotOneAssertion => "one-assertion",
        Fault::ForAnother => "audience",
        Fault::AnotherAddress => "address",
        Fault::AnotherIssuer => "issuer",
        Fault::AnotherRequest => "request",
        Fault::TooOld { .. } | Fault::NotYet { .. } | Fault::NoTime => "time",
        Fault::TheyRefused => "status",
        Fault::NoName | Fault::PassingName | Fault::NameOfAnother => "name",
        Fault::Unreadable | Fault::Doctype | Fault::TooLong | Fault::NoText => "form",
        other => panic!("{other:?}"),
    }
}

fn judge(of: &str, case: &Value, given: &Value) {
    // Some are signed by another key than the rest.
    let given = |name: &str| case.get(name).unwrap_or(&given[name]).as_str().unwrap();
    let certificate = String::from_utf8(file(of, given("certificate"))).unwrap();
    let login = Login::new(SetUp {
        id: *LOGIN,
        them: given("them"),
        sign_in: SIGN_IN,
        certificates: vec![Certificate::from_text(&certificate).unwrap()],
        us: given("us"),
        back_to: given("back_to"),
        address_in: None,
        name_in: None,
    });
    let now = OffsetDateTime::parse(given("at"), &Rfc3339).unwrap();
    let posted = STANDARD.encode(file(of, &format!("{}.xml", case["name"].as_str().unwrap())));
    let said = Returned::read(&posted, &login.unwrap(), now);
    let said = said.and_then(|returned| returned.of(&waits(given("asked"))));
    let reads = case.get("says").map_or_else(
        || case.get("or_reads").or(case.get("takes")),
        |_| None::<&Value>,
    );
    match (said, reads) {
        (Ok(said), Some(reads)) => {
            assert_eq!(said.who().name(), reads);
            assert_eq!(said.who().issuer(), given("them"));
            assert_eq!(said.asked(), given("asked"));
        }
        (Err(why), None) => {
            // There is one word of ours for both: telling them apart would ask the certificate in the message.
            let says = case["says"].as_str().unwrap();
            let says = if says == "certificate" {
                "signature"
            } else {
                says
            };
            assert_eq!(word(why), says, "{why:?}");
        }
        (said, reads) => panic!("{said:?} where {reads:?} was to be read"),
    }
}

/// A test for each, by its name in `cases.json`, and one that none is missing.
macro_rules! every_answer {
    ($module:ident, $list:expr, [$($name:ident),* $(,)?]) => {
        mod $module {
            use super::*;

            $(#[test]
            fn $name() {
                $list(Some(stringify!($name)));
            })*

            #[test]
            fn each_answer_of_the_list_is_a_test() {
                let tests = [$(stringify!($name)),*];
                assert_eq!($list(None), tests);
            }
        }
    };
}

/// Judges the one of this name. Without one it gives all names.
fn hostile(name: Option<&str>) -> Vec<String> {
    let list = listed(HOSTILE);
    let cases = list["cases"].as_array().unwrap();
    each(cases, name, |case| judge(HOSTILE, case, &list["given"]))
}

fn sent(name: Option<&str>) -> Vec<String> {
    let list = listed(SENT);
    each(list.as_array().unwrap(), name, |case| {
        judge(SENT, case, &case["given"])
    })
}

fn each(cases: &[Value], name: Option<&str>, judge: impl Fn(&Value)) -> Vec<String> {
    let called = |case: &Value| case["name"].as_str().unwrap().replace('-', "_");
    if let Some(name) = name {
        judge(cases.iter().find(|case| called(case) == name).unwrap());
    }
    cases.iter().map(called).collect()
}

every_answer!(
    hostile_answers,
    hostile,
    [
        good_assertion,
        good_response,
        good_both,
        good_no_key_info,
        good_letters,
        good_written_otherwise,
        good_lines,
        good_prefix_list,
        good_prefix_list_of_the_list,
        good_prefix_list_twice,
        good_prefix_list_inside,
        good_prefix_list_default,
        wrapped_1,
        wrapped_2,
        wrapped_3,
        wrapped_4,
        wrapped_5,
        wrapped_6,
        wrapped_7,
        wrapped_8,
        same_id_before,
        same_id_behind,
        same_id_around,
        same_id_signature_moved,
        unsigned_behind,
        in_advice,
        signature_in_extensions,
        signature_in_status,
        two_signed,
        two_in_signed_response,
        another_id_attribute,
        id_twice_by_namespace,
        id_in_two_letters,
        id_in_small_letters,
        id_of_xml,
        signature_under_xml_xmlns,
        unsigned,
        signature_empty,
        altered_name,
        altered_around,
        altered_prefix,
        altered_digest,
        digest_in_a_comment,
        two_signed_infos,
        two_signed_infos_behind,
        void_digest,
        void_signature,
        covers_nothing,
        covers_something_else,
        covers_another_site,
        covers_a_file,
        two_references,
        name_left_out,
        a_program_in_it,
        comments_signed,
        sha1,
        sha1_digest,
        hmac_with_certificate,
        hmac_with_public_key,
        hmac_with_nothing,
        another_certificate,
        another_certificate_hidden,
        another_certificate_both,
        old_certificate,
        bare_key,
        inside_is_another,
        comment_in_name,
        comment_in_attribute,
        cdata_in_name,
        comment_in_audience,
        instruction_in_name,
        element_in_name,
        two_names,
        no_name,
        doctype,
        doctype_in_small_letters,
        doctype_entity,
        doctype_file,
        doctype_attribute,
        doctype_laughs,
        two_roots,
        attribute_twice,
        undeclared_prefix,
        cut,
        another_namespace,
        another_root,
        assertion_alone,
        encoding_that_lies,
        encrypted,
        encrypted_beside,
        for_another_app,
        for_nobody_in_particular,
        for_us_and_only_another,
        unknown_condition,
        to_another_address,
        sent_to_another_address,
        from_another_issuer,
        issuer_of_the_answer,
        to_another_request,
        to_another_request_inside,
        to_no_request,
        to_no_request_inside,
        too_late,
        too_early,
        without_end,
        not_for_whoever_brings_it,
        without_confirmation,
        old_version,
        they_said_no,
        they_said_no_alone,
        no_assertion,
    ]
);

every_answer!(
    real_answers,
    sent,
    [
        authentik_assertion,
        authentik_both,
        authentik_response,
        keycloak_assertion,
        keycloak_both,
        keycloak_default,
        simplesamlphp_default,
        simplesamlphp_mail,
        simplesamlphp_persistent,
    ]
);

// Those made here.

const THEM: &str = "https://sso.example.com/metadata";
const SIGN_IN: &str = "https://sso.example.com/sign-in";
const US: &str = "https://login.example.com/outside/7/metadata";
const BACK_TO: &str = "https://login.example.com/outside/7/answer";
const EMAIL: &str = "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress";
const PERSISTENT: &str = "urn:oasis:names:tc:SAML:2.0:nameid-format:persistent";
const DS: &str = "http://www.w3.org/2000/09/xmldsig#";
const SAML: &str = "urn:oasis:names:tc:SAML:2.0:assertion";
const SAMLP: &str = "urn:oasis:names:tc:SAML:2.0:protocol";
const EXCLUSIVE: &str = "http://www.w3.org/2001/10/xml-exc-c14n#";
const RSA: &str = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256";

/// An assertion in its canonical form. The parts are text, so that anything can be put there.
#[derive(Clone)]
struct Assertion {
    id: String,
    asked: &'static str,
    issued: &'static str,
    until: &'static str,
    name: String,
    statement: &'static str,
    attributes: String,
}

fn robin() -> Assertion {
    Assertion {
        id: "_assertion-1".to_owned(),
        asked: "_a1",
        issued: "2026-12-27T10:00:00Z",
        until: "2026-12-27T10:04:00Z",
        name: format!(r#"<saml:NameID Format="{PERSISTENT}">robin</saml:NameID>"#),
        statement: r#" AuthnInstant="2026-12-27T08:00:00Z" SessionNotOnOrAfter="2026-12-27T18:00:00Z""#,
        attributes: attribute("mail", &["robin@example.com"]) + &attribute("cn", &["Robin Hood"]),
    }
}

/// Called this, in a plain name.
fn called(name: &str) -> Assertion {
    named(&format!("<saml:NameID>{name}</saml:NameID>"))
}

fn named(name: &str) -> Assertion {
    Assertion {
        name: name.to_owned(),
        ..robin()
    }
}

fn attribute(name: &str, values: &[&str]) -> String {
    let value = |value: &&str| format!("<saml:AttributeValue>{value}</saml:AttributeValue>");
    let values: String = values.iter().map(value).collect();
    format!(r#"<saml:Attribute Name="{name}">{values}</saml:Attribute>"#)
}

fn told(attributes: String) -> Assertion {
    Assertion {
        attributes,
        ..robin()
    }
}

/// What signs, by the name that XML has for it.
type Signs<'a> = (&'a str, &'a dyn Fn(&[u8]) -> Vec<u8>);

fn rsa(key: &NewKey, how: &'static dyn RsaEncoding, over: &[u8]) -> Vec<u8> {
    let pair = KeyPair::from_pkcs8(key.private_key.expose()).unwrap();
    let mut signature = vec![0; pair.public_modulus_len()];
    pair.sign(how, &SystemRandom::new(), over, &mut signature)
        .unwrap();
    signature
}

impl Assertion {
    fn text(&self, signature: &str) -> String {
        let Self {
            id,
            asked,
            issued,
            until,
            name,
            statement,
            attributes,
        } = self;
        format!(
            r#"<saml:Assertion xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="{id}" IssueInstant="{issued}" Version="2.0"><saml:Issuer>{THEM}</saml:Issuer>{signature}<saml:Subject>{name}<saml:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer"><saml:SubjectConfirmationData InResponseTo="{asked}" NotOnOrAfter="{until}" Recipient="{BACK_TO}"></saml:SubjectConfirmationData></saml:SubjectConfirmation></saml:Subject><saml:Conditions><saml:AudienceRestriction><saml:Audience>{US}</saml:Audience></saml:AudienceRestriction></saml:Conditions><saml:AuthnStatement{statement}><saml:AuthnContext><saml:AuthnContextClassRef>urn:oasis:names:tc:SAML:2.0:ac:classes:Password</saml:AuthnContextClassRef></saml:AuthnContext></saml:AuthnStatement><saml:AttributeStatement>{attributes}</saml:AttributeStatement></saml:Assertion>"#
        )
    }

    fn signed(&self, signs: Signs<'_>) -> String {
        self.signed_in_form(signs, EXCLUSIVE, Some(EXCLUSIVE))
    }

    /// Signed in the forms of these names: of the list of what is signed, and of the assertion. Without a name
    /// for that one it is the inclusive one.
    fn signed_in_form(
        &self,
        (algorithm, sign): Signs<'_>,
        of_list: &str,
        of_assertion: Option<&str>,
    ) -> String {
        // The inclusive one has every namespace that is declared around it, whether or not it is used.
        let around = format!(r#" xmlns:saml="{SAML}" xmlns:samlp="{SAMLP}""#);
        let mut hashed = self.text("");
        if of_assertion != Some(EXCLUSIVE) {
            hashed = hashed.replacen(&format!(r#" xmlns:saml="{SAML}""#), &around, 1);
        }
        let hashed = STANDARD.encode(digest(&SHA256, hashed.as_bytes()));
        let step = |name: &str| format!(r#"<ds:Transform Algorithm="{name}"></ds:Transform>"#);
        let steps = step(&format!("{DS}enveloped-signature"))
            + &of_assertion.map_or_else(String::new, step);
        let info = |declares: &str| {
            format!(
                r##"<ds:SignedInfo{declares}><ds:CanonicalizationMethod Algorithm="{of_list}"></ds:CanonicalizationMethod><ds:SignatureMethod Algorithm="{algorithm}"></ds:SignatureMethod><ds:Reference URI="#{id}"><ds:Transforms>{steps}</ds:Transforms><ds:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"></ds:DigestMethod><ds:DigestValue>{hashed}</ds:DigestValue></ds:Reference></ds:SignedInfo>"##,
                id = self.id,
            )
        };
        let mut declares = format!(r#" xmlns:ds="{DS}""#);
        if of_list != EXCLUSIVE {
            declares += &around;
        }
        let value = STANDARD.encode(sign(info(&declares).as_bytes()));
        self.text(&format!(
            r#"<ds:Signature xmlns:ds="{DS}">{}<ds:SignatureValue>{value}</ds:SignatureValue></ds:Signature>"#,
            info("")
        ))
    }

    /// Signed by the server's key, in an answer that is not signed.
    fn posted(&self) -> String {
        self.posted_by(&KEY)
    }

    fn posted_by(&self, key: &NewKey) -> String {
        posted(&around(
            &self.signed((RSA, &|over| rsa(key, &RSA_PKCS1_SHA256, over))),
        ))
    }
}

fn around(assertion: &str) -> String {
    format!(
        r#"<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" Destination="{BACK_TO}" ID="_response-1" InResponseTo="_a1" IssueInstant="2026-12-27T10:00:00Z" Version="2.0"><saml:Issuer>{THEM}</saml:Issuer><samlp:Status><samlp:StatusCode Value="urn:oasis:names:tc:SAML:2.0:status:Success"/></samlp:Status>{assertion}</samlp:Response>"#
    )
}

fn posted(document: &str) -> String {
    STANDARD.encode(document)
}

/// In the first minute after 10 o'clock.
const NOW: OffsetDateTime = common::NOW.saturating_add(Duration::seconds(30));

static LOGIN: LazyLock<OutsideLoginId> = LazyLock::new(OutsideLoginId::new);

/// The sign-in that was sent off with this request, as it was kept.
fn waits(request: &str) -> Begun {
    waits_at(*LOGIN, request)
}

fn waits_at(login: OutsideLoginId, request: &str) -> Begun {
    serde_json::from_value(json!({ "login": login, "request": request })).unwrap()
}

fn set_up() -> SetUp<'static> {
    SetUp {
        id: *LOGIN,
        them: THEM,
        sign_in: SIGN_IN,
        certificates: vec![KEY.certificate.clone()],
        us: US,
        back_to: BACK_TO,
        address_in: Some("mail"),
        name_in: Some("cn"),
    }
}

fn read_at(posted: &str, now: OffsetDateTime) -> Result<Said, Fault> {
    Returned::read(posted, &Login::new(set_up()).unwrap(), now)?.of(&waits("_a1"))
}

fn read(posted: &str) -> Result<Said, Fault> {
    read_at(posted, NOW)
}

fn refused(assertion: &Assertion) -> Option<Fault> {
    read(&assertion.posted()).err()
}

fn at(text: &str) -> OffsetDateTime {
    OffsetDateTime::parse(text, &Rfc3339).unwrap()
}

#[test]
fn what_is_signed_is_all_that_comes_out() {
    let said = read(&robin().posted()).unwrap();
    let who = said.who();
    assert_eq!(
        (who.login(), who.issuer(), who.name()),
        (*LOGIN, THEM, "robin")
    );
    assert_eq!((said.assertion(), said.asked()), ("_assertion-1", "_a1"));
    let claims = said.claims();
    assert_eq!(
        claims.address.as_ref().unwrap().as_they_say(),
        "robin@example.com"
    );
    assert_eq!(claims.name.as_ref().unwrap().as_they_say(), "Robin Hood");
    assert_eq!(said.signed_in_at(), at("2026-12-27T08:00:00Z"));
    assert_eq!(said.session_ends(), Some(at("2026-12-27T18:00:00Z")));
    let way = said.way().unwrap().as_they_say();
    assert_eq!(way, "urn:oasis:names:tc:SAML:2.0:ac:classes:Password");
    assert_eq!(said.certificate(), &KEY.certificate);
}

#[test]
fn an_answer_to_another_request_says_nothing_of_whom_it_speaks() {
    let login = Login::new(set_up()).unwrap();
    let returned = Returned::read(&robin().posted(), &login, NOW).unwrap();
    assert_eq!(returned.asked(), "_a1");
    assert_eq!(format!("{returned:?}"), "Returned");
    for other in ["_a2", "", "_A1", "_a1 "] {
        let returned = Returned::read(&robin().posted(), &login, NOW).unwrap();
        assert_eq!(
            returned.of(&waits(other)).err(),
            Some(Fault::AnotherRequest),
            "{other:?}"
        );
    }
}

/// An admin types the entity ID, and chooses the certificate that vouches for it.
#[test]
fn one_name_at_two_logins_with_one_entity_id_is_two_people() {
    let id = OutsideLoginId::new();
    let other = Login::new(SetUp { id, ..set_up() }).unwrap();
    let returned = || Returned::read(&robin().posted(), &other, NOW).unwrap();
    let there = returned().of(&waits_at(id, "_a1")).unwrap();
    let here = read(&robin().posted()).unwrap();
    assert_eq!(there.who().name(), here.who().name());
    assert_eq!(there.who().issuer(), here.who().issuer());
    assert!(there.who() != here.who());
    // Nor does the sign-in of one login wait for an answer at the other.
    assert_eq!(
        returned().of(&waits("_a1")).err(),
        Some(Fault::AnotherRequest)
    );
}

#[test]
fn a_sign_in_that_begins_is_kept_whole_and_each_has_a_request_of_its_own() {
    let login = Login::new(set_up()).unwrap();
    let begin = || login.begin(NOW, false).unwrap().0;
    let [one, two] = [begin(), begin()];
    assert_ne!(one.request(), two.request());
    let text = serde_json::to_string(&one).unwrap();
    let kept: Begun = serde_json::from_str(&text).unwrap();
    assert_eq!(kept.request(), one.request());
    // The other server gives it back as it is, and it is one that we take.
    let asked: &'static str = one.request().to_owned().leak();
    let answer =
        Assertion { asked, ..robin() }.signed((RSA, &|over| rsa(&KEY, &RSA_PKCS1_SHA256, over)));
    let answer = around(&answer).replacen(r#" InResponseTo="_a1""#, "", 1);
    let answer = posted(&answer);
    let returned = || Returned::read(&answer, &login, NOW).unwrap();
    assert!(returned().of(&kept).is_ok());
    assert_eq!(returned().of(&two).err(), Some(Fault::AnotherRequest));
}

#[test]
fn an_answer_for_one_login_does_not_count_at_another() {
    let posted = robin().posted();
    let refuses = |set_up| {
        let login = Login::new(set_up).unwrap();
        Returned::read(&posted, &login, NOW).err()
    };
    let us = "https://login.example.com/outside/8/metadata";
    assert_eq!(refuses(SetUp { us, ..set_up() }), Some(Fault::ForAnother));
    let back_to = "https://login.example.com/outside/8/answer";
    let other = SetUp {
        back_to,
        ..set_up()
    };
    assert_eq!(refuses(other), Some(Fault::AnotherAddress));
    let them = "https://sso.example.com/metadata/";
    assert_eq!(
        refuses(SetUp { them, ..set_up() }),
        Some(Fault::AnotherIssuer)
    );
    let certificates = vec![OTHER.certificate.clone()];
    let other = SetUp {
        certificates,
        ..set_up()
    };
    assert_eq!(refuses(other), Some(Fault::NotSigned));
}

#[test]
fn a_name_that_is_empty_or_not_plain_is_refused() {
    // It ends by bytes, since it is kept as it is.
    let (longest, in_letters) = ("a".repeat(255), "山".repeat(85));
    for good in ["robin", "Zo\u{eb} 山田", "a&amp;b", &longest, &in_letters] {
        assert_eq!(refused(&called(good)), None, "{good:?}");
    }
    let (too_long, too_many) = ("a".repeat(256), "山".repeat(86));
    for bad in [
        "",
        " ",
        " robin",
        "robin ",
        "\nrobin\n",
        "ro\nbin",
        "ro\tbin",
        "ro\u{200b}bin",
        "robin\u{feff}",
        "ro\u{202e}bin",
        "ro\u{a0}bin",
        &too_long,
        &too_many,
        &"a".repeat(150_000),
    ] {
        assert_eq!(refused(&called(bad)), Some(Fault::NoName), "{bad:.20?}");
    }
    assert_eq!(refused(&named("")), Some(Fault::NoName));
    // The library passes over an encrypted one, alone or beside one that reads.
    let hidden = "<saml:EncryptedID>AAAA</saml:EncryptedID>";
    for name in [
        hidden.to_owned(),
        format!("<saml:NameID>robin</saml:NameID>{hidden}"),
    ] {
        assert_eq!(refused(&named(&name)), Some(Fault::Encrypted));
    }
}

#[test]
fn a_name_that_changes_each_time_is_refused_with_what_to_set() {
    let kind = "urn:oasis:names:tc:SAML:2.0:nameid-format:transient";
    for kind in [kind.to_owned(), format!(" {kind} ")] {
        let name = format!(r#"<saml:NameID Format="{kind}">_e18a</saml:NameID>"#);
        assert_eq!(refused(&named(&name)), Some(Fault::PassingName));
    }
    assert!(
        Fault::PassingName
            .to_string()
            .contains("persistent instead of transient")
    );
}

#[test]
fn a_name_that_counts_somewhere_else_is_refused() {
    let with = |qualifiers: &str| named(&format!("<saml:NameID {qualifiers}>robin</saml:NameID>"));
    for good in [
        format!(r#"NameQualifier="{THEM}" SPNameQualifier="{US}""#),
        r#"NameQualifier="" SPNameQualifier="""#.to_owned(),
    ] {
        assert_eq!(refused(&with(&good)), None, "{good}");
    }
    for bad in [r#"NameQualifier="other""#, r#"SPNameQualifier="other""#] {
        assert_eq!(refused(&with(bad)), Some(Fault::NameOfAnother), "{bad}");
    }
}

#[test]
fn an_address_that_is_given_twice_is_refused() {
    let one = attribute("mail", &["robin@example.com"]);
    let other = attribute("mail", &["olive@example.com"]);
    let both = attribute("mail", &["robin@example.com", "olive@example.com"]);
    let apart = format!("{one}</saml:AttributeStatement><saml:AttributeStatement>{other}");
    for twice in [one.clone() + &other, one.clone() + &one, both, apart] {
        assert_eq!(
            refused(&told(twice.clone())),
            Some(Fault::SeveralAddresses),
            "{twice}"
        );
    }
    // One that nobody was told to look at can be there as often as it wants to.
    let groups = attribute("groups", &["a", "b"]) + &attribute("groups", &["c"]);
    assert_eq!(refused(&told(one + &groups)), None);
}

#[test]
fn what_they_claim_is_kept_only_when_it_can_be_shown() {
    let claims = |assertion: &Assertion| read(&assertion.posted()).unwrap().claims().clone();
    let none = claims(&told(attribute("Mail", &["robin@example.com"])));
    assert!(none.address.is_none() && none.name.is_none());
    for odd in ["", "a\u{202e}b", &"a".repeat(321)] {
        let told = told(attribute("mail", &[odd]) + &attribute("cn", &[odd]));
        let claims = claims(&told);
        assert!(
            claims.address.is_none() && claims.name.is_none(),
            "{odd:.9?}"
        );
    }
    assert!(
        claims(&told(attribute("cn", &["Robin", "Olive"])))
            .name
            .is_none()
    );
    // A name that the server calls an address is one, where no attribute has it.
    let name = format!(r#"<saml:NameID Format="{EMAIL}">robin@example.com</saml:NameID>"#);
    let mut called = named(&name);
    called.attributes = String::new();
    let address = claims(&called).address.unwrap();
    assert_eq!(address.as_they_say(), "robin@example.com");
    called.name = "<saml:NameID>robin@example.com</saml:NameID>".to_owned();
    assert!(claims(&called).address.is_none());
}

#[test]
fn a_refusal_for_a_time_says_by_how_much_it_is_off() {
    let posted = robin().posted();
    let start = common::NOW;
    let minutes = Duration::minutes;
    // It counts until 10:04, and clocks may be a minute apart.
    for good in [minutes(-1), minutes(0), minutes(5) - Duration::seconds(1)] {
        assert!(read_at(&posted, start + good).is_ok(), "{good}");
    }
    let too_old = |by| Some(Fault::TooOld { by });
    assert_eq!(
        read_at(&posted, start + minutes(5)).err(),
        too_old(minutes(1))
    );
    let late = read_at(&posted, start + minutes(4 + 180)).err();
    assert_eq!(late, too_old(minutes(179)));
    assert!(late.unwrap().to_string().contains(" 2 hours ago"));
    let early = read_at(&posted, start - minutes(11)).err();
    assert_eq!(early, Some(Fault::NotYet { by: minutes(11) }));
    assert!(early.unwrap().to_string().contains(" 11 minutes from now"));
    // An end in a hundred years does not keep an old one good, and need not be remembered.
    let mut forever = robin();
    forever.until = "2126-12-27T10:00:00Z";
    let until = read(&forever.posted()).unwrap().remember_until();
    assert_eq!(until, start + minutes(6) + Duration::SECOND);
    assert!(read_at(&forever.posted(), until - Duration::MILLISECOND).is_ok());
    let by = minutes(1) + Duration::SECOND;
    assert_eq!(read_at(&forever.posted(), until).err(), too_old(by));
    // Signed in there in an hour, and a session that is over.
    let mut odd = robin();
    odd.statement = r#" AuthnInstant="2026-12-27T11:00:30Z""#;
    assert_eq!(refused(&odd), Some(Fault::NotYet { by: minutes(60) }));
    odd.statement =
        r#" AuthnInstant="2026-12-27T08:00:00Z" SessionNotOnOrAfter="2026-12-27T09:00:30Z""#;
    assert_eq!(refused(&odd), too_old(minutes(60)));
}

#[test]
fn the_same_answer_is_taken_again_so_whoever_uses_this_has_to_remember_it() {
    let posted = robin().posted();
    let [one, two] = [read(&posted).unwrap(), read(&posted).unwrap()];
    assert_eq!(one.assertion(), two.assertion());
    // It is remembered for as long as it is taken, also when it ends within a second.
    for (ends, until, last) in [
        (
            "2026-12-27T10:04:00Z",
            "2026-12-27T10:05:01Z",
            "2026-12-27T10:04:59.999Z",
        ),
        (
            "2026-12-27T10:04:00.5Z",
            "2026-12-27T10:05:01.5Z",
            "2026-12-27T10:05:00.999Z",
        ),
    ] {
        let posted = Assertion {
            until: ends,
            ..robin()
        }
        .posted();
        assert_eq!(read(&posted).unwrap().remember_until(), at(until));
        assert!(read_at(&posted, at(last)).is_ok(), "{ends}");
        let after = at(last) + Duration::MILLISECOND;
        assert!(read_at(&posted, after).is_err(), "{ends}");
    }
}

#[test]
fn only_a_way_of_signing_that_we_know_is_taken() {
    let pss = |over: &[u8]| rsa(&KEY, &RSA_PSS_SHA256, over);
    for name in [
        "http://www.w3.org/2007/05/xmldsig-more#sha256-rsa-MGF1",
        "http://www.w3.org/2007/05/xmldsig-more#rsa-pss",
    ] {
        let answer = around(&robin().signed((name, &pss)));
        assert_eq!(
            read(&posted(&answer)).err(),
            Some(Fault::UnfitSignature),
            "{name}"
        );
    }
    // Under the name of the other one it is a wrong signature.
    let answer = around(&robin().signed((RSA, &pss)));
    assert_eq!(read(&posted(&answer)).err(), Some(Fault::NotSigned));
}

/// The inclusive form takes in what is declared around the signed part, where anybody can write. The signatures
/// here are good ones in that form.
#[test]
fn a_signature_over_the_inclusive_form_is_refused_with_what_to_set() {
    let inclusive = "http://www.w3.org/TR/2001/REC-xml-c14n-20010315";
    let commented = format!("{inclusive}#WithComments");
    let newer = "http://www.w3.org/2006/12/xml-c14n11";
    let sign = |over: &[u8]| rsa(&KEY, &RSA_PKCS1_SHA256, over);
    let refused = |of_list, of_assertion| {
        let assertion = robin().signed_in_form((RSA, &sign), of_list, of_assertion);
        read(&posted(&around(&assertion))).err()
    };
    assert_eq!(refused(EXCLUSIVE, Some(EXCLUSIVE)), None);
    let forms = [inclusive, &commented, newer].map(|other| {
        [
            refused(other, Some(EXCLUSIVE)),
            refused(EXCLUSIVE, Some(other)),
            refused(other, Some(other)),
            refused(other, None),
        ]
    });
    assert_eq!(forms, [[Some(Fault::UnfitSignature); 4]; 3]);
    assert_eq!(refused(EXCLUSIVE, None), Some(Fault::UnfitSignature));
    let words = Fault::UnfitSignature.to_string();
    assert!(words.contains("exclusive canonicalization"));
}

#[test]
fn a_signature_by_an_elliptic_curve_is_taken() {
    let random = SystemRandom::new();
    let theirs = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let certificate = rcgen::CertificateParams::default()
        .self_signed(&theirs)
        .unwrap();
    let certificates = vec![Certificate::from_der(certificate.der()).unwrap()];
    let kind = &ECDSA_P256_SHA256_FIXED_SIGNING;
    let pair = EcdsaKeyPair::from_pkcs8(kind, &theirs.serialize_der()).unwrap();
    let signs = |over: &[u8]| pair.sign(&random, over).unwrap().as_ref().to_vec();
    let name = "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256";
    let answer = posted(&around(&robin().signed((name, &signs))));
    let login = Login::new(SetUp {
        certificates,
        ..set_up()
    })
    .unwrap();
    let said = Returned::read(&answer, &login, NOW)
        .unwrap()
        .of(&waits("_a1"))
        .unwrap();
    assert_eq!(said.who().name(), "robin");
    assert_eq!(read(&answer).err(), Some(Fault::NotSigned));
}

#[test]
fn of_two_certificates_either_counts_and_it_is_told_which() {
    let both = [&*KEY, &*OTHER].map(|key| key.certificate.clone());
    for certificates in [both.to_vec(), both.iter().rev().cloned().collect()] {
        let login = Login::new(SetUp {
            certificates,
            ..set_up()
        })
        .unwrap();
        for key in [&*KEY, &*OTHER] {
            let returned = Returned::read(&robin().posted_by(key), &login, NOW).unwrap();
            assert_eq!(
                returned.of(&waits("_a1")).unwrap().certificate(),
                &key.certificate
            );
        }
    }
}

/// SimpleSAMLphp's may sign others, and the library leaves such a one out when it is given beside one that may
/// not.
#[test]
fn a_certificate_that_may_sign_others_counts_beside_one_that_may_not() {
    let list = listed(SENT);
    let mut cases = list.as_array().unwrap().iter();
    let case = cases
        .find(|case| case["name"] == "simplesamlphp-mail")
        .unwrap();
    let given = |name: &str| case["given"][name].as_str().unwrap();
    let text = String::from_utf8(file(SENT, given("certificate"))).unwrap();
    let theirs = Certificate::from_text(&text).unwrap();
    assert!(theirs.is_authority());
    assert!(!KEY.certificate.is_authority());
    let login = Login::new(SetUp {
        id: *LOGIN,
        them: given("them"),
        sign_in: SIGN_IN,
        certificates: vec![KEY.certificate.clone(), theirs.clone()],
        us: given("us"),
        back_to: given("back_to"),
        address_in: Some("mail"),
        name_in: None,
    });
    let answer = file(SENT, "simplesamlphp-mail.xml");
    let returned = Returned::read(&STANDARD.encode(answer), &login.unwrap(), at(given("at")));
    let said = returned.unwrap().of(&waits(given("asked"))).unwrap();
    assert_eq!(said.certificate(), &theirs);
    assert_eq!(
        said.claims().address.as_ref().unwrap().as_they_say(),
        "robin@example.com"
    );
}

#[test]
fn a_certificate_past_its_last_day_goes_on_counting() {
    let old = NewKey::make("old", common::NOW - Duration::days(365 * 30)).unwrap();
    assert!(old.certificate.ends().unwrap() < common::NOW);
    let certificates = vec![old.certificate.clone()];
    let login = Login::new(SetUp {
        certificates,
        ..set_up()
    })
    .unwrap();
    assert!(Returned::read(&robin().posted_by(&old), &login, NOW).is_ok());
}

#[test]
fn what_is_too_long_is_refused_before_it_is_read() {
    let with = |spaces: usize| {
        let answer = around(&robin().signed((RSA, &|over| rsa(&KEY, &RSA_PKCS1_SHA256, over))));
        posted(&answer.replace(
            "<samlp:Status>",
            &format!("{}<samlp:Status>", " ".repeat(spaces)),
        ))
    };
    assert!(read(&with(150_000)).is_ok());
    for spaces in [200_000, 1024 * 1024] {
        let sent = with(spaces);
        assert!(sent.len() > LONGEST_POSTED);
        assert_eq!(read(&sent).err(), Some(Fault::TooLong));
    }
    // As deep as the length allows, inside and outside of the signed part.
    let (open, close) = ("<saml:x>".repeat(10_000), "</saml:x>".repeat(10_000));
    let deep = around(&robin().text(""))
        .replace("<samlp:Status>", &format!("{open}{close}<samlp:Status>"));
    assert_eq!(read(&posted(&deep)).err(), Some(Fault::TooLong));
}

#[test]
fn an_answer_in_lines_is_taken_and_no_other_letters_are() {
    let sent = robin().posted();
    let bytes: Vec<_> = sent.as_bytes().chunks(76).map(<[u8]>::to_vec).collect();
    assert!(read(&String::from_utf8(bytes.join(&b"\r\n"[..])).unwrap()).is_ok());
    for bad in [
        "",
        "%",
        "<samlp:Response/>",
        &format!("{sent}!"),
        &STANDARD.encode([0xff, 0xfe]),
    ] {
        assert_eq!(read(bad).err(), Some(Fault::Unreadable), "{bad:.20}");
    }
}

/// The library reads no such value, whether or not anybody asked for it. Shibboleth has one
/// (`eduPersonTargetedID`), so the refusal says what to do.
#[test]
fn an_attribute_with_an_element_in_it_is_refused_with_what_to_do() {
    let mail = attribute("mail", &["robin@example.com"]);
    let other = |inside: &str| refused(&told(mail.clone() + &attribute("other", &[inside])));
    for inside in ["<saml:NameID>x</saml:NameID>", "a<saml:x></saml:x>b"] {
        assert_eq!(other(inside), Some(Fault::NoText), "{inside}");
    }
    assert_eq!(other(""), None);
}

/// Both are looked for in a database, and one is kept there.
#[test]
fn an_id_that_is_not_fit_to_be_kept_is_refused() {
    let mut odd = robin();
    for (id, why) in [
        ("_".repeat(256), None),
        ("_".repeat(257), Some(Fault::Unreadable)),
    ] {
        odd.id = id;
        assert_eq!(refused(&odd), why);
    }
    let login = Login::new(set_up()).unwrap();
    for (asked, taken) in [
        ("_a1", true),
        ("_a:1", false),
        ("_a%001", false),
        ("", false),
    ] {
        let odd = Assertion { asked, ..robin() };
        let answer = around(&odd.signed((RSA, &|over| rsa(&KEY, &RSA_PKCS1_SHA256, over))));
        let answer = answer.replacen(r#" InResponseTo="_a1""#, "", 1);
        let returned = Returned::read(&posted(&answer), &login, NOW);
        let why = (!taken).then_some(Fault::AnotherRequest);
        assert_eq!(returned.err(), why, "{asked}");
    }
}

/// What nobody signed, around what is signed.
#[test]
fn what_is_around_the_signed_part_can_only_refuse() {
    let good = around(&robin().signed((RSA, &|over| rsa(&KEY, &RSA_PKCS1_SHA256, over))));
    assert!(read(&posted(&good)).is_ok());
    let with = |from: &str, to: &str| {
        let changed = good.replacen(from, to, 1);
        assert_ne!(changed, good, "{from}");
        read(&posted(&changed))
    };
    // What says nothing contradicts nothing.
    for gone in [
        format!(r#" Destination="{BACK_TO}""#),
        r#" InResponseTo="_a1""#.to_owned(),
    ] {
        assert!(with(&gone, "").is_ok(), "{gone}");
    }
    let status = "<samlp:Status>";
    let hidden = |inside: &str| format!("<samlp:Extensions>{inside}</samlp:Extensions>{status}");
    let assertion = robin().text("").replace("_assertion-1", "_evil");
    let foreign = r#"<x xmlns="https://example.com/">"#;
    for (from, to, why) in [
        ("_a1", "_a2".to_owned(), Fault::AnotherRequest),
        (
            BACK_TO,
            "https://other.example.com/".to_owned(),
            Fault::AnotherAddress,
        ),
        (
            THEM,
            "https://other.example.com/".to_owned(),
            Fault::AnotherIssuer,
        ),
        (
            "status:Success",
            "status:Requester".to_owned(),
            Fault::TheyRefused,
        ),
        (
            "<samlp:StatusCode ",
            "<samlp:StatusCode/><samlp:StatusCode ".to_owned(),
            Fault::Unreadable,
        ),
        (
            status,
            format!("<samlp:Status/>{status}"),
            Fault::Unreadable,
        ),
        (
            status,
            format!("<saml:Issuer>{THEM}</saml:Issuer>{status}"),
            Fault::Unreadable,
        ),
        (status, hidden(&assertion), Fault::NotOneAssertion),
        (
            status,
            hidden(&format!("{foreign}{assertion}</x>")),
            Fault::NotOneAssertion,
        ),
        (
            status,
            hidden("<saml:EncryptedAssertion/>"),
            Fault::Encrypted,
        ),
    ] {
        assert_eq!(with(from, &to).err(), Some(why), "{to:.60}");
    }
    // Of the same name in another namespace, it is none.
    assert!(with(status, &hidden(&format!("{foreign}<Assertion/></x>"))).is_ok());
}

/// A server that lets nobody in often signs nothing. That is no fault of the certificate.
#[test]
fn a_no_that_is_not_signed_is_told_as_a_no() {
    let no = around("").replace("status:Success", "status:Responder");
    assert_eq!(read(&posted(&no)).err(), Some(Fault::TheyRefused));
    assert_eq!(Fault::TheyRefused.whose(), Whose::Person);
    assert_eq!(read(&posted(&around(""))).err(), Some(Fault::NotSigned));
}

#[test]
fn a_login_that_cannot_be_right_is_not_set_up() {
    let refuses = |set_up| Login::new(set_up).err();
    let too_long = "a".repeat(1025);
    for them in ["", " ", "https://sso.example.com/ metadata", &too_long] {
        assert_eq!(
            refuses(SetUp { them, ..set_up() }),
            Some(Fault::UnfitIssuer),
            "{them:.9}"
        );
    }
    for us in ["", "a b"] {
        assert_eq!(refuses(SetUp { us, ..set_up() }), Some(Fault::UnfitOwn));
    }
    for back_to in ["", "/answer", "javascript:alert(1)"] {
        assert_eq!(
            refuses(SetUp {
                back_to,
                ..set_up()
            }),
            Some(Fault::UnfitOwn)
        );
    }
    let many = |count| SetUp {
        certificates: vec![KEY.certificate.clone(); count],
        ..set_up()
    };
    assert_eq!(refuses(many(0)), Some(Fault::NoCertificate));
    assert_eq!(refuses(many(10)), None);
    assert_eq!(refuses(many(11)), Some(Fault::TooManyCertificates));
    for name in ["", " mail", "ma\u{200b}il", &"a".repeat(257)] {
        let address_in = Some(name);
        assert_eq!(
            refuses(SetUp {
                address_in,
                ..set_up()
            }),
            Some(Fault::UnfitAttribute)
        );
        assert_eq!(
            refuses(SetUp {
                name_in: address_in,
                ..set_up()
            }),
            Some(Fault::UnfitAttribute)
        );
    }
}

/// Nothing of theirs is in a refusal or in what a log gets of an answer.
#[test]
fn nothing_that_was_sent_is_printed() {
    let said = read(&robin().posted()).unwrap();
    let printed = format!("{said:?} {:?} {:?}", said.claims(), said.way());
    for theirs in ["robin", "Robin", "_assertion-1", "Password"] {
        assert!(!printed.contains(theirs), "{printed}");
    }
}

/// It is asked of answers that nobody has signed.
#[test]
fn a_refused_answer_names_a_request_or_none() {
    let named = |document: &str| seems_to_answer(&STANDARD.encode(document));
    for (document, request) in [
        (
            r#"<a InResponseTo="_one"><b InResponseTo="_two"/></a>"#,
            Some("_one"),
        ),
        ("<a InResponseTo='_one'/>", Some("_one")),
        (
            r#"<a InResponseTo="" b="c"><b InResponseTo="_two"/></a>"#,
            Some("_two"),
        ),
        (r#"<a InResponseTo="_o ne"/>"#, None),
        (r#"<a InResponseTo="_one"#, Some("_one")),
        ("<a InResponseTo=", None),
        ("<a/>", None),
        ("", None),
    ] {
        assert_eq!(named(document).as_deref(), request, "{document}");
    }
    assert_eq!(seems_to_answer("%%%"), None);
}
