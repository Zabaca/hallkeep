//! How a customer's own SAML server and Hallkeep are made known to each other, and what a browser is sent there
//! with.
#![cfg(test)]

mod common;

use std::io::Read;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::{KEY, NOW, OTHER, inside, values};
use flate2::read::DeflateDecoder;
use hallkeep_core::OutsideLoginId;
use hallkeep_saml::outside::{Begun, Fault, Login, NotRead, Ours, SetUp, Theirs};
use hallkeep_saml::{AppMetadata, Certificate, LONGEST_METADATA, OurMetadata, Refusal};

const THEM: &str = "https://sso.example.com/metadata";
const SIGN_IN: &str = "https://sso.example.com/sign-in";
const US: &str = "https://login.example.com/outside/saml/7";
const BACK_TO: &str = "https://login.example.com/outside/saml/7/answer";
const REDIRECT: &str = "HTTP-Redirect";
const POST: &str = "HTTP-POST";

fn set_up(sign_in: &str) -> SetUp<'_> {
    SetUp {
        id: OutsideLoginId::new(),
        them: THEM,
        sign_in,
        certificates: vec![KEY.certificate.clone()],
        us: US,
        back_to: BACK_TO,
        address_in: None,
        name_in: None,
    }
}

/// A server can make its certificate anew with the key that it had. Whoever has that key signs for both.
#[test]
fn a_certificate_that_was_made_anew_has_the_key_of_the_one_before() {
    let pair = rcgen::KeyPair::try_from(KEY.private_key.expose()).unwrap();
    let asked = rcgen::CertificateParams::new(Vec::new()).unwrap();
    let anew = asked.self_signed(&pair).unwrap();
    let anew = Certificate::from_der(anew.der()).unwrap();
    assert_ne!(anew.fingerprint(), KEY.certificate.fingerprint());
    assert_eq!(anew.key(), KEY.certificate.key());
    assert_ne!(anew.key(), OTHER.certificate.key());
}

// What the browser is sent off with.

fn sent_off(sign_in: &str, again: bool) -> (Begun, String) {
    let login = Login::new(set_up(sign_in)).unwrap();
    login.begin(NOW, again).unwrap()
}

/// The request in an address, read without the library that wrote it.
fn request_in(address: &str) -> String {
    let (_, sent) = address.split_once("SAMLRequest=").unwrap();
    let sent = sent.replace("%2B", "+").replace("%2F", "/");
    let packed = STANDARD.decode(sent.replace("%3D", "=")).unwrap();
    let mut document = String::new();
    let mut reader = DeflateDecoder::new(packed.as_slice());
    reader.read_to_string(&mut document).unwrap();
    document
}

#[test]
fn the_request_names_us_our_address_and_the_sign_in_that_is_kept() {
    let (begun, address) = sent_off(SIGN_IN, false);
    let document = request_in(&address);
    for (attribute, value) in [
        ("ID", begun.request()),
        ("Version", "2.0"),
        ("IssueInstant", "2026-12-27T10:00:00Z"),
        ("Destination", SIGN_IN),
        ("AssertionConsumerServiceURL", BACK_TO),
        (
            "ProtocolBinding",
            "urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST",
        ),
    ] {
        assert_eq!(values(&document, attribute), [value], "{attribute}");
    }
    assert!(document.contains(&format!(">{US}</")), "{document}");
}

/// Everybody who comes in is found by it, in an index that takes no more bytes than so many.
#[test]
fn what_a_server_calls_itself_has_an_end_in_bytes() {
    let begins = "https://sso.example.com/";
    let fits = format!("{begins}{}", "a".repeat(1024 - begins.len()));
    let too_long = format!("{begins}{}", "\u{e9}".repeat(513));
    // As it stands in instructions that are for everybody.
    let to_fill_in = format!("{begins}{{tenantid}}/");
    for (them, is_taken) in [(&fits, true), (&too_long, false), (&to_fill_in, false)] {
        let mut set_up = set_up(SIGN_IN);
        set_up.them = them;
        let why = Login::new(set_up).err();
        assert_eq!(why, (!is_taken).then_some(Fault::UnfitIssuer));
        let said = usual().replacen(THEM, them, 1);
        let why = Theirs::read(&said).err();
        assert_eq!(why, (!is_taken).then_some(NotRead::UnfitIssuer));
    }
}

/// Okta and Google turn a sign-in away that asks for another kind of name than is set there, and nobody looks at
/// a signature or a `RelayState` of ours.
#[test]
fn the_request_asks_for_nothing_that_a_server_could_refuse() {
    let (_, address) = sent_off(SIGN_IN, false);
    let document = request_in(&address);
    for word in [
        "NameIDPolicy",
        "RequestedAuthnContext",
        "Subject",
        "Conditions",
        "ForceAuthn",
        "IsPassive",
        "Signature",
    ] {
        assert!(!document.contains(word), "{word}");
    }
    for word in ["RelayState", "SigAlg", "Signature"] {
        assert!(!address.contains(word), "{word}");
    }
    let (_, address) = sent_off(SIGN_IN, true);
    assert_eq!(values(&request_in(&address), "ForceAuthn"), ["true"]);
}

#[test]
fn what_their_address_has_in_it_stays() {
    let leads = |sign_in: &str, to: &str| {
        let (_, address) = sent_off(sign_in, false);
        assert!(address.starts_with(to), "{address:.90}");
        assert!(address.bytes().all(|byte| byte.is_ascii_graphic()));
        assert_eq!(values(&request_in(&address), "Destination"), [sign_in]);
    };
    leads(SIGN_IN, "https://sso.example.com/sign-in?SAMLRequest=");
    leads(
        "https://sso.example.com:8443/in?idpid=C01&a=b%20c",
        "https://sso.example.com:8443/in?idpid=C01&a=b%20c&SAMLRequest=",
    );
}

#[test]
fn an_address_that_nobody_can_be_sent_to_is_not_set_up() {
    let refuses = |sign_in: &str| Login::new(set_up(sign_in)).err();
    let as_long_as = |length: usize| format!("{SIGN_IN}{}", "a".repeat(length - SIGN_IN.len()));
    assert_eq!(refuses(&as_long_as(1024)), None);
    for sign_in in [
        "",
        "/sign-in",
        "sso.example.com",
        "javascript:alert(1)",
        // Whoever stands in between would read the password that is typed there.
        "http://sso.example.com/sign-in",
        "https://",
        "https://robin@sso.example.com/",
        "https://login.example.com\\@sso.example.com/",
        "https://sso.example.com/a b",
        "https://sso.example.com/a\r\nSet-Cookie: a=b",
        " https://sso.example.com/",
        "https://sso.exampl\u{435}.com/",
        "https://sso.example.com/\u{202e}",
        "https://sso.example.com/#part",
        // A second one beside ours, and which of the two counts is theirs to say.
        "https://sso.example.com/?SAMLRequest=a",
        "https://sso.example.com/?samlrequest=a",
        "https://sso.example.com/?SAML%52equest=a",
        "https://sso.example.com/?RelayState=a",
        "https://sso.example.com/?Signature=a",
        "https://sso.example.com/?a=b;SAMLRequest=a",
        &as_long_as(1025),
    ] {
        assert_eq!(refuses(sign_in), Some(Fault::UnfitSignIn), "{sign_in:.60}");
    }
}

// Our metadata.

#[test]
fn our_metadata_has_our_id_and_the_one_address_for_answers() {
    let ours = Ours {
        id: US,
        back_to: BACK_TO,
    };
    let document = ours.write().unwrap();
    assert_eq!(values(&document, "entityID"), [US]);
    assert_eq!(values(&document, "Location"), [BACK_TO]);
    let post = "urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST";
    assert_eq!(values(&document, "Binding"), [post]);
    assert_eq!(values(&document, "AuthnRequestsSigned"), ["false"]);
    assert_eq!(values(&document, "WantAssertionsSigned"), ["true"]);
    // Somebody is known by it for good, so the kind that is another one each time is not in the list.
    let lasting = "urn:oasis:names:tc:SAML:2.0:nameid-format:persistent";
    assert_eq!(inside(&document, "md:NameIDFormat"), [lasting]);
    // It holds for as long as the login is there, and there is no key of ours to encrypt with.
    for word in ["validUntil", "cacheDuration", "KeyDescriptor", "Signature"] {
        assert!(!document.contains(word), "{word}");
    }
    // As a server reads it.
    let read = AppMetadata::read(&document).unwrap();
    assert_eq!(read.id, US);
    assert_eq!(read.addresses.first().unwrap().address, BACK_TO);

    for (id, back_to) in [("a b", BACK_TO), ("", BACK_TO), (US, "/answer")] {
        assert_eq!(Ours { id, back_to }.write().err(), Some(Fault::UnfitOwn));
    }
}

// Theirs.

fn form_of(der: &[u8]) -> String {
    STANDARD.encode(der)
}

fn key(purpose: &str, text: &str) -> String {
    format!(
        "<KeyDescriptor {purpose}><ds:KeyInfo><ds:X509Data><ds:X509Certificate>{text}</ds:X509Certificate></ds:X509Data></ds:KeyInfo></KeyDescriptor>"
    )
}

fn service(binding: &str, address: &str) -> String {
    format!(
        r#"<SingleSignOnService Binding="urn:oasis:names:tc:SAML:2.0:bindings:{binding}" Location="{address}"/>"#
    )
}

fn role(inside: &str) -> String {
    format!(
        r#"<IDPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol">{inside}</IDPSSODescriptor>"#
    )
}

fn entity(id: &str, inside: &str) -> String {
    format!(
        r#"<EntityDescriptor xmlns="urn:oasis:names:tc:SAML:2.0:metadata" xmlns:ds="http://www.w3.org/2000/09/xmldsig#" entityID="{id}">{inside}</EntityDescriptor>"#
    )
}

fn own_key() -> String {
    key(r#"use="signing""#, &form_of(KEY.certificate.der()))
}

fn usual() -> String {
    entity(THEM, &role(&(own_key() + &service(REDIRECT, SIGN_IN))))
}

fn refused(document: &str) -> Option<NotRead> {
    Theirs::read(document).err()
}

#[test]
fn three_things_are_read_of_their_metadata() {
    let own = form_of(KEY.certificate.der());
    let (first, rest) = own.split_at(64);
    let inside = [
        // In lines, a second time, one that says nothing of what it is for, and one that signs nothing.
        key(r#"use="signing""#, &format!("\n  {first}\n{rest} ")),
        own_key(),
        key("", &form_of(OTHER.certificate.der())),
        key(r#"use="encryption""#, "not looked at"),
        service("SOAP", "https://sso.example.com/soap"),
        service(POST, "https://sso.example.com/post"),
        service(REDIRECT, &format!(" {SIGN_IN} ")),
        service(REDIRECT, "https://sso.example.com/second"),
    ];
    // What Entra ID and AD FS have beside it, and an end that is long over: what is saved is a copy.
    let other = r#"<RoleDescriptor xsi:type="fed:SecurityTokenServiceType" protocolSupportEnumeration="http://docs.oasis-open.org/wsfed/federation/200706" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:fed="http://docs.oasis-open.org/wsfed/federation/200706"/>"#;
    let document = entity(THEM, &format!("{other}{}", role(&inside.concat())));
    let ended = r#" validUntil="2001-01-01T00:00:00Z" entityID="#;
    let document = document.replace(" entityID=", ended);
    // Windows begins a file with this.
    let document = format!("\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n{document}\r\n");
    let read = Theirs::read(&document).unwrap();
    assert_eq!((&*read.id, &*read.sign_in), (THEM, SIGN_IN));
    let certificates = [KEY.certificate.clone(), OTHER.certificate.clone()];
    assert_eq!(read.certificates, certificates);
    let set_up = SetUp {
        them: &read.id,
        certificates: read.certificates.clone(),
        ..set_up(&read.sign_in)
    };
    assert!(Login::new(set_up).is_ok());
}

#[test]
fn what_is_missing_in_their_metadata_is_said_in_words() {
    let of = |inside: &str| refused(&entity(THEM, &role(inside)));
    let (own, leads) = (own_key(), service(REDIRECT, SIGN_IN));
    assert_eq!(of(&format!("{own}{leads}")), None);
    assert_eq!(of(&own), Some(NotRead::NoSignIn));
    let soap = service("SOAP", SIGN_IN);
    assert_eq!(of(&format!("{own}{soap}")), Some(NotRead::NoSignIn));
    let post = service(POST, SIGN_IN);
    assert_eq!(of(&format!("{own}{post}")), Some(NotRead::OnlyByPost));
    let said = NotRead::OnlyByPost.to_string();
    assert!(said.contains("only by POST, which Hallkeep does not send. Look for an address with"));

    assert_eq!(of(&leads), Some(NotRead::NoCertificate));
    let secret = key(r#"use="encryption""#, &form_of(KEY.certificate.der()));
    let only_secret = of(&format!("{secret}{leads}"));
    assert_eq!(only_secret, Some(NotRead::NoCertificate));
    let short = form_of(include_bytes!("short.certificate.der"));
    for text in ["AAAA", "", &short] {
        // One that is no good beside one that is: which of them signs is not known here.
        let of = of(&format!("{own}{}{leads}", key("", text)));
        assert_eq!(of, Some(NotRead::UnfitCertificate), "{text:.9}");
    }

    for id in ["", "a b", &"a".repeat(1025)] {
        let document = entity(id, &role(&format!("{own}{leads}")));
        assert_eq!(refused(&document), Some(NotRead::UnfitIssuer), "{id:.9}");
    }
    for address in [
        "",
        "http://sso.example.com/sign-in",
        "javascript:alert(1)",
        "https://sso.example.com/?SAMLRequest=a",
        "https://robin@sso.example.com/",
    ] {
        let of = of(&format!("{own}{}", service(REDIRECT, address)));
        assert_eq!(of, Some(NotRead::UnfitSignIn), "{address}");
    }
}

#[test]
fn of_their_metadata_only_so_many_certificates_are_read() {
    let of = |count: i64| {
        let keys = (0..count).map(|day| {
            let another = quick_certificate(NOW + time::Duration::days(day));
            key("", &form_of(another.der()))
        });
        let keys: String = keys.collect();
        Theirs::read(&entity(THEM, &role(&(keys + &service(REDIRECT, SIGN_IN)))))
    };
    assert_eq!(of(10).unwrap().certificates.len(), 10);
    assert_eq!(of(11).err(), Some(NotRead::TooManyCertificates));
}

/// With a key on a curve: eleven RSA keys would take seconds.
fn quick_certificate(made: time::OffsetDateTime) -> Certificate {
    let pair = rcgen::KeyPair::generate().unwrap();
    let mut asked = rcgen::CertificateParams::new(Vec::new()).unwrap();
    asked.not_before = made;
    asked.not_after = made + time::Duration::days(365);
    let certificate = asked.self_signed(&pair).unwrap();
    Certificate::from_der(certificate.der()).unwrap()
}

#[test]
fn metadata_of_something_else_than_one_login_server_is_refused() {
    let good = usual();
    assert_eq!(refused(&good), None);
    let doctype = format!("<!DOCTYPE a [<!ENTITY a \"b\">]>{good}");
    assert_eq!(refused(&doctype), Some(NotRead::Doctype));
    let older = good.replace("SAML:2.0:protocol", "SAML:1.1:protocol");
    assert_eq!(refused(&older), Some(NotRead::NotAServer));

    // Our own, pasted by mistake: the likeliest one of all.
    let ours = Ours {
        id: US,
        back_to: BACK_TO,
    };
    assert_eq!(refused(&ours.write().unwrap()), Some(NotRead::NotAServer));
    // What Hallkeep says of itself to apps is that of a login server, so two of them can be put together.
    let as_a_server = OurMetadata {
        id: THEM,
        sign_in: SIGN_IN,
        certificate: &KEY.certificate,
        next: Some(&OTHER.certificate),
    };
    let read = Theirs::read(&as_a_server.write().unwrap()).unwrap();
    assert_eq!((&*read.id, &*read.sign_in), (THEM, SIGN_IN));
    assert_eq!(read.certificates.len(), 2);

    // One is found beside apps and in a list within a list, and of two none is chosen.
    let list = |inside: &str| {
        format!(
            r#"<EntitiesDescriptor xmlns="urn:oasis:names:tc:SAML:2.0:metadata">{inside}</EntitiesDescriptor>"#
        )
    };
    let app = ours.write().unwrap();
    let app = app.split_once("?>").map_or(&*app, |(_, rest)| rest);
    let beside = list(&format!("{app}{}", list(&good)));
    assert_eq!(Theirs::read(&beside).unwrap().id, THEM);
    assert_eq!(refused(&list(app)), Some(NotRead::NotAServer));
    assert_eq!(refused(&list("")), Some(NotRead::NotAServer));
    let two = list(&format!("{good}{}", list(&good.replace(THEM, "b"))));
    assert_eq!(refused(&two), Some(NotRead::SeveralServers));

    for bad in [
        "",
        "a",
        "\u{feff}",
        "https://sso.example.com/metadata",
        "<html></html>",
        &good.replace("/EntityDescriptor", "/Ent"),
    ] {
        assert_eq!(refused(bad), Some(NotRead::Unreadable), "{bad:.50}");
    }
    let filled = |spaces: usize| format!("{good}{}", " ".repeat(spaces));
    let fits = LONGEST_METADATA - good.len();
    assert_eq!(refused(&filled(fits)), None);
    assert_eq!(refused(&filled(fits + 1)), Some(NotRead::TooLong));
    // An app's reader keeps to apps.
    assert_eq!(AppMetadata::read(&good).err(), Some(Refusal::NotAnApp));
}

/// Whoever wrote the file may have put anything into it, and the sentence stands on a page.
#[test]
fn nothing_of_their_metadata_is_in_a_refusal() {
    let secret = "hunter2";
    for document in [
        entity(
            &format!("{secret} {secret}"),
            &role(&(own_key() + &service(REDIRECT, SIGN_IN))),
        ),
        entity(THEM, &role(&(own_key() + &service(REDIRECT, secret)))),
        entity(
            THEM,
            &role(&(key("", secret) + &service(REDIRECT, SIGN_IN))),
        ),
        format!("<{secret}>"),
        format!("<!DOCTYPE {secret}>{}", usual()),
    ] {
        let why = refused(&document).unwrap();
        assert!(!format!("{why} {why:?}").contains(secret), "{why:?}");
    }
}
