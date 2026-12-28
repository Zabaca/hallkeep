//! Keys, certificates, the metadata of both sides, and how an app is set up.
#![cfg(test)]

mod common;

use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use aws_lc_rs::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _};
use common::*;
use hallkeep_saml::{
    Address, App, AppMetadata, Certificate, LASTS_FOR, LONGEST_METADATA, MOST_ADDRESSES,
    MOST_CERTIFICATES, NameFormat, NewKey, OurMetadata, Refusal, Requests, Signer, WantedFormat,
};
use time::Duration;

#[test]
fn a_new_key_signs_with_its_own_certificate_for_years() {
    let key = NewKey::make("ours", NOW).unwrap();
    assert!(Signer::open(ISSUER, key.private_key.expose(), &key.certificate).is_ok());
    assert_eq!(LASTS_FOR.whole_days(), 1825);
    assert_eq!(key.certificate.ends(), Ok(NOW + LASTS_FOR));
    let length = key.certificate.der().len();
    let shown = format!("{:?}", key.certificate);
    assert_eq!(shown, format!("Certificate({length} bytes)"));
    let kept = Certificate::from_der(key.certificate.der()).unwrap();
    assert_eq!(kept, key.certificate);
    let pem = kept.pem().unwrap();
    assert!(pem.starts_with("-----BEGIN CERTIFICATE-----\n"));
    assert!(pem.trim_end().ends_with("-----END CERTIFICATE-----"));
    // As it is copied from there, and as it stands in metadata.
    let letters: String = pem.lines().filter(|line| !line.starts_with('-')).collect();
    for text in [&pem, &format!("\n {pem}\n"), &letters] {
        assert_eq!(Certificate::from_text(text), Ok(kept.clone()));
    }
    let private = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----";
    for text in ["", "AAAA", "-----BEGIN CERTIFICATE-----", private] {
        assert_eq!(Certificate::from_text(text), Err(Refusal::UnfitCertificate));
    }
    let another = NewKey::make("ours", NOW).unwrap();
    assert_ne!(another.private_key.expose(), key.private_key.expose());
}

/// The name is in it twice, as whose it is and as who made it, and nothing else that could tell of anybody.
#[test]
fn a_certificate_is_called_by_its_keys_own_id() {
    let key = NewKey::make("0197a0c4-7a51-7c3e-9d2b-3f5e8a1b6c7d", NOW).unwrap();
    let said = String::from_utf8_lossy(key.certificate.der()).into_owned();
    let name = "Hallkeep 0197a0c4-7a51-7c3e-9d2b-3f5e8a1b6c7d";
    assert_eq!(said.matches(name).count(), 2);
    assert_eq!(said.matches("Hallkeep").count(), 2);
    // Too long for a certificate, or no id at all.
    assert_eq!(
        NewKey::make(&"a".repeat(56), NOW).err(),
        Some(Refusal::NotMade)
    );
}

#[test]
fn a_key_is_never_shown() {
    let shown = format!("{:?} {:?} {:?}", *KEY, KEY.private_key, signer());
    assert_eq!(shown.matches("PrivateKey(..)").count(), 2);
    assert!(shown.contains("Signer(..)"));
    // Not in the form of a list either.
    let begins = KEY.private_key.expose().get(..4).unwrap();
    assert!(!shown.contains(&format!("{begins:?}").replace(['[', ']'], "")));
}

#[test]
fn only_an_rsa_key_that_is_long_enough_signs_and_only_with_its_own_certificate() {
    let own = &KEY.certificate;
    let open = |key: &[u8], certificate| Signer::open(ISSUER, key, certificate).err();
    assert_eq!(
        open(KEY.private_key.expose(), &OTHER.certificate),
        Some(Refusal::AnotherKey)
    );
    let random = aws_lc_rs::rand::SystemRandom::new();
    let curve = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &random).unwrap();
    assert_eq!(open(curve.as_ref(), own), Some(Refusal::UnfitKey));
    assert_eq!(open(b"", own), Some(Refusal::UnfitKey));
    for id in ["", "a b", "a\u{85}"] {
        let unfit = Signer::open(id, KEY.private_key.expose(), own).err();
        assert_eq!(unfit, Some(Refusal::UnfitIssuer));
    }
    let cut = KEY.private_key.expose().split_last().unwrap().1;
    assert_eq!(open(cut, own), Some(Refusal::UnfitKey));
    assert_eq!(open(SHORT_KEY, own), Some(Refusal::UnfitKey));
    let long = KeyPair::generate(KeySize::Rsa3072).unwrap();
    assert!(long.public_key().as_ref().len() > 256);
    let long = long.as_der().unwrap();
    assert_eq!(open(long.as_ref(), own), Some(Refusal::AnotherKey));
}

/// An RSA key of 1,024 bits that nothing uses, and its certificate:
/// `openssl req -x509 -newkey rsa:1024 -nodes -days 36500 -subj /CN=short -outform DER`.
const SHORT_KEY: &[u8] = include_bytes!("short.key.der");
const SHORT_CERTIFICATE: &[u8] = include_bytes!("short.certificate.der");

#[test]
fn a_certificate_that_cannot_check_anything_is_refused() {
    let cut = KEY.certificate.der().split_last().unwrap().1;
    for bad in [b"".as_slice(), b"a", cut, SHORT_CERTIFICATE] {
        assert_eq!(
            Certificate::from_der(bad).err(),
            Some(Refusal::UnfitCertificate)
        );
    }
}

fn set_up(id: &str, addresses: &[(&str, Option<u16>)]) -> Option<Refusal> {
    let address = |(address, number): &(&str, Option<u16>)| Address {
        address: (*address).to_owned(),
        number: *number,
    };
    let addresses = addresses.iter().map(address).collect();
    App::new(id, addresses, Requests::Unchecked).err()
}

#[test]
fn an_app_is_set_up_with_an_id_and_whole_addresses() {
    let good = (WIKI_AT, None);
    assert_eq!(set_up(WIKI, &[good]), None);
    assert_eq!(set_up("wiki", &[("http://wiki:8080/", None)]), None);
    let long = "a".repeat(1025);
    for id in ["", " ", "a b", "a\n", "a\u{200b}", &long] {
        assert_eq!(set_up(id, &[good]), Some(Refusal::UnfitAppId), "{id:.9}");
    }
    assert_eq!(set_up(WIKI, &[]), Some(Refusal::NoAddress));
    for bad in [
        "",
        "/saml/acs",
        "//wiki.example.com/",
        "wiki.example.com",
        "javascript:alert(1)",
        "ftp://wiki.example.com/",
        "https://",
        "https:///a",
        "https://a@wiki.example.com/",
        "https://wiki.example.com:99999/",
        "https://wiki.example.com/#a",
        "https://wiki.example.com/a b",
        " https://wiki.example.com/",
        "https://wiki.example.com/\n",
        "https://wiki.example.com/\"onload=",
        "https://wiki.example.com\\@evil.example.net/",
        "https://wikí.example.com/",
    ] {
        let both = [good, (bad, None)];
        assert_eq!(set_up(WIKI, &both), Some(Refusal::UnfitAddress), "{bad}");
    }
    let other = "https://wiki.example.com/other";
    let twice = [(WIKI_AT, Some(1)), (other, Some(1))];
    assert_eq!(set_up(WIKI, &twice), Some(Refusal::NumberTwice));
    let none = App::new(WIKI, addresses(), Requests::Signed(Vec::new()));
    assert_eq!(none.err(), Some(Refusal::NoCertificate));
}

#[test]
fn an_app_has_only_so_many_addresses_and_certificates() {
    let numbered = |number: usize| format!("https://wiki.example.com/{number}");
    let own: Vec<_> = (0..=MOST_ADDRESSES).map(numbered).collect();
    let own: Vec<_> = own.iter().map(|one| (one.as_str(), None)).collect();
    let (_, most) = own.split_first().unwrap();
    assert_eq!(set_up(WIKI, most), None);
    assert_eq!(set_up(WIKI, &own), Some(Refusal::TooManyAddresses));

    let signs = |many| {
        let certificates = vec![KEY.certificate.clone(); many];
        App::new(WIKI, addresses(), Requests::Signed(certificates)).err()
    };
    assert_eq!(signs(MOST_CERTIFICATES), None);
    assert_eq!(
        signs(MOST_CERTIFICATES + 1),
        Some(Refusal::TooManyCertificates)
    );

    // Whoever pastes a file hears it then, and not only when it is saved.
    let read = |inside: &str| AppMetadata::read(&metadata(WIKI, &role("", inside)));
    let services = own.iter().enumerate();
    let service = |(index, (address, _)): (usize, &(&str, Option<u16>))| {
        service("HTTP-POST", address, &format!(r#"index="{index}""#))
    };
    let services: Vec<_> = services.map(service).collect();
    let (one, most) = services.split_first().unwrap();
    assert_eq!(
        read(&most.concat()).unwrap().addresses.len(),
        MOST_ADDRESSES
    );
    assert_eq!(
        read(&services.concat()).err(),
        Some(Refusal::TooManyAddresses)
    );
    let made = |_| form_of(NewKey::make("app", NOW).unwrap().certificate.der());
    let keys: Vec<_> = (0..=MOST_CERTIFICATES)
        .map(made)
        .map(|text| certificate("", &text))
        .collect();
    let (_, most) = keys.split_first().unwrap();
    // The same one again is one.
    let most = format!("{}{}{one}", most.concat(), most.concat());
    assert_eq!(read(&most).unwrap().certificates.len(), MOST_CERTIFICATES);
    let all = format!("{}{one}", keys.concat());
    assert_eq!(read(&all).err(), Some(Refusal::TooManyCertificates));
    let said = format!(
        "{} {}",
        Refusal::TooManyAddresses,
        Refusal::TooManyCertificates
    );
    assert!(said.contains("more than 100 addresses. Leave out") && said.contains("more than 10 "));
}

#[test]
fn our_metadata_shows_the_next_certificate_beside_the_one_in_use() {
    let mut ours = OurMetadata {
        id: ISSUER,
        sign_in: AT,
        certificate: &KEY.certificate,
        next: None,
    };
    let text = |key: &NewKey| form_of(key.certificate.der());
    let shown = |ours: &OurMetadata<'_>| {
        let document = ours.write().unwrap();
        assert_eq!(values(&document, "entityID"), [ISSUER]);
        assert_eq!(values(&document, "Location"), [AT, AT]);
        let binding = |name| format!("urn:oasis:names:tc:SAML:2.0:bindings:HTTP-{name}");
        assert_eq!(
            values(&document, "Binding"),
            [binding("Redirect"), binding("POST")]
        );
        let shown = inside(&document, "ds:X509Certificate");
        assert_eq!(values(&document, "use"), vec!["signing"; shown.len()]);
        assert!(!document.contains("validUntil"));
        shown
    };
    assert_eq!(shown(&ours), [text(&KEY)]);
    ours.next = Some(&OTHER.certificate);
    assert_eq!(shown(&ours), [text(&KEY), text(&OTHER)]);
    ours.next = Some(&KEY.certificate);
    assert_eq!(shown(&ours), [text(&KEY)]);

    ours.sign_in = "/saml";
    assert_eq!(ours.write().err(), Some(Refusal::UnfitAddress));
    ours.id = "a b";
    assert_eq!(ours.write().err(), Some(Refusal::UnfitIssuer));
}

fn form_of(der: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(der)
}

fn role(attributes: &str, inside: &str) -> String {
    format!(
        r#"<md:SPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol" {attributes}>{inside}</md:SPSSODescriptor>"#
    )
}

fn metadata(id: &str, inside: &str) -> String {
    format!(
        r#"<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" xmlns:ds="http://www.w3.org/2000/09/xmldsig#" entityID="{id}">{inside}</md:EntityDescriptor>"#
    )
}

fn service(binding: &str, address: &str, more: &str) -> String {
    format!(
        r#"<md:AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:{binding}" Location="{address}" {more}/>"#
    )
}

fn certificate(purpose: &str, text: &str) -> String {
    format!(
        "<md:KeyDescriptor {purpose}><ds:KeyInfo><ds:X509Data><ds:X509Certificate>{text}</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor>"
    )
}

#[test]
fn five_things_are_read_of_an_apps_metadata() {
    let own = form_of(OTHER.certificate.der());
    let (first, rest) = own.split_at(64);
    let wrapped = format!("\n  {first}\n{rest} ");
    let services = [
        service(
            "HTTP-Artifact",
            "https://wiki.example.com/artifact",
            r#"index="0""#,
        ),
        service(
            "HTTP-POST",
            "https://wiki.example.com/first",
            r#"index="1""#,
        ),
        service("HTTP-POST", WIKI_AT, r#"index="2" isDefault="true""#),
        service(
            "HTTP-POST",
            "https://wiki.example.com/last",
            r#"index="3" isDefault="false""#,
        ),
    ];
    let keys = [
        certificate(r#"use="signing""#, &wrapped),
        certificate("", &own),
        certificate(r#"use="encryption""#, "not looked at"),
    ];
    let transient = "urn:oasis:names:tc:SAML:2.0:nameid-format:transient";
    let names = [
        transient,
        "\n  urn:oasis:names:tc:SAML:2.0:nameid-format:persistent ",
        "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress",
        "urn:oasis:names:tc:SAML:1.1:nameid-format:unspecified",
    ];
    let names = names.map(|one| format!("<md:NameIDFormat>{one}</md:NameIDFormat>"));
    let document = metadata(
        WIKI,
        &role(
            r#"AuthnRequestsSigned="true" validUntil="2001-01-01T00:00:00Z""#,
            &(keys.concat() + &names.concat() + &services.concat()),
        ),
    );
    let read = AppMetadata::read(&document).unwrap();
    assert_eq!(read.id, WIKI);
    let found: Vec<_> = read
        .addresses
        .iter()
        .map(|one| (one.address.as_str(), one.number))
        .collect();
    assert_eq!(
        found,
        [
            (WIKI_AT, Some(2)),
            ("https://wiki.example.com/first", Some(1)),
            ("https://wiki.example.com/last", Some(3)),
        ]
    );
    assert_eq!(read.certificates, std::slice::from_ref(&OTHER.certificate));
    assert!(read.signs);
    // In its order, since an app often asks for the first.
    assert_eq!(
        read.names,
        [
            WantedFormat::Another(transient.to_owned()),
            WantedFormat::One(NameFormat::Persistent),
            WantedFormat::One(NameFormat::Email),
            WantedFormat::Any,
        ]
    );

    let least = metadata(
        WIKI,
        &role("", &service("HTTP-POST", WIKI_AT, r#"index="0""#)),
    );
    let read = AppMetadata::read(&least).unwrap();
    assert!(read.certificates.is_empty() && !read.signs);
}

#[test]
fn metadata_that_would_set_up_something_else_is_refused() {
    let usual = service("HTTP-POST", WIKI_AT, r#"index="0""#);
    let refused = |document: &str| AppMetadata::read(document).err();
    let of = |id: &str, inside: &str| refused(&metadata(id, &role("", inside)));
    assert_eq!(of(WIKI, &usual), None);
    assert_eq!(of("", &usual), Some(Refusal::UnfitAppId));
    assert_eq!(of("a b", &usual), Some(Refusal::UnfitAppId));
    let artifact = service("HTTP-Artifact", WIKI_AT, r#"index="0""#);
    assert_eq!(of(WIKI, &artifact), Some(Refusal::NoAddress));
    let script = service("HTTP-POST", "javascript:alert(1)", r#"index="1""#);
    assert_eq!(
        of(WIKI, &format!("{usual}{script}")),
        Some(Refusal::UnfitAddress)
    );
    let short = form_of(SHORT_CERTIFICATE);
    for text in ["AAAA", "", &short] {
        let inside = format!("{}{usual}", certificate("", text));
        assert_eq!(of(WIKI, &inside), Some(Refusal::UnfitCertificate));
    }

    let good = metadata(WIKI, &role("", &usual));
    let doctype = format!("<!DOCTYPE a [<!ENTITY a \"b\">]>{good}");
    assert_eq!(refused(&doctype), Some(Refusal::Doctype));
    let older = good.replace("SAML:2.0:protocol", "SAML:1.1:protocol");
    assert_eq!(refused(&older), Some(Refusal::NotAnApp));
    let ours = OurMetadata {
        id: ISSUER,
        sign_in: AT,
        certificate: &KEY.certificate,
        next: None,
    };
    assert_eq!(refused(&ours.write().unwrap()), Some(Refusal::NotAnApp));
    let many = format!(
        r#"<md:EntitiesDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata">{good}</md:EntitiesDescriptor>"#
    );
    // One app is found, also beside login servers and in a list within the list.
    let server = ours.write().unwrap();
    let server = server.split_once("?>").map_or(&*server, |(_, rest)| rest);
    let beside = many.replace(&good, &format!("{server}{many}"));
    for one in [&many, &beside] {
        assert_eq!(AppMetadata::read(one).unwrap().id, WIKI);
    }
    let none = many.replace(&good, server);
    assert_eq!(refused(&none), Some(Refusal::NotAnApp));
    let deep = many.replace(&good, &format!("{many}{good}"));
    assert_eq!(refused(&deep), Some(Refusal::SeveralApps));
    assert_eq!(refused(&many.replace(&good, "")), Some(Refusal::NotAnApp));
    let said = Refusal::SeveralApps.to_string();
    assert!(said.contains("type its id and address"));
    for bad in [
        "",
        "a",
        "<html></html>",
        &many.replace("/md:Entities", "/md:Ent"),
        &good.replace("/md:Entity", "/md:Ent"),
    ] {
        assert_eq!(refused(bad), Some(Refusal::Unreadable), "{bad:.50}");
    }
    let filled = |spaces: usize| format!("{good}{}", " ".repeat(spaces));
    let fits = LONGEST_METADATA - good.len();
    assert_eq!(refused(&filled(fits)), None);
    assert_eq!(refused(&filled(fits + 1)), Some(Refusal::TooLong));
}

#[test]
fn a_certificate_counts_from_before_it_was_made() {
    // An app whose clock is an hour behind takes it at once. The judges look at the rest.
    let der = KEY.certificate.der();
    let written = |time: time::OffsetDateTime| {
        let two = |number: u8| format!("{number:02}");
        let year = two(u8::try_from(time.year() - 2000).unwrap());
        let day = [u8::from(time.month()), time.day(), time.hour()].map(two);
        format!("{year}{}", day.concat())
    };
    let starts = written(NOW - Duration::days(1));
    let found = der
        .windows(starts.len())
        .any(|part| part == starts.as_bytes());
    assert!(found);
}
