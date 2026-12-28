//! An app, a key, and requests written by hand, so that nothing here rests on the library under test.
#![allow(dead_code)]

use std::io::Write;
use std::sync::LazyLock;

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeyPair;
use aws_lc_rs::signature::RSA_PKCS1_SHA256;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::write::DeflateEncoder;
use hallkeep_saml::{
    Address, Answer, App, Attribute, Called, Certificate, Ids, NameFormat, NewKey, Registered,
    Requests, Signed, Signer, Way,
};
use time::OffsetDateTime;

/// 2026-12-27T10:00:00Z.
pub const NOW: OffsetDateTime = match OffsetDateTime::from_unix_timestamp(1_798_365_600) {
    Ok(now) => now,
    Err(_) => OffsetDateTime::UNIX_EPOCH,
};
pub const AT: &str = "https://login.example.com/saml/acme";
pub const ISSUER: &str = "https://login.example.com/saml/acme/metadata";
pub const WIKI: &str = "https://wiki.example.com/saml/metadata";
pub const WIKI_AT: &str = "https://wiki.example.com/saml/acs";
pub const RSA_SHA256: &str = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256";

pub static KEY: LazyLock<NewKey> = LazyLock::new(|| NewKey::make("ours", NOW).unwrap());
/// The app's own, or anybody else's.
pub static OTHER: LazyLock<NewKey> = LazyLock::new(|| NewKey::make("other", NOW).unwrap());

pub fn signer() -> Signer {
    signer_of(&KEY)
}

pub fn signer_of(key: &NewKey) -> Signer {
    Signer::open(ISSUER, key.private_key.expose(), &key.certificate).unwrap()
}

pub fn addresses() -> Vec<Address> {
    let numbered = |address: &str, number| Address {
        address: address.to_owned(),
        number,
    };
    vec![
        numbered(WIKI_AT, Some(0)),
        numbered("https://wiki.example.com/other", Some(7)),
        numbered("https://wiki.example.com/query?a=b", None),
    ]
}

pub fn app(requests: Requests) -> App {
    App::new(WIKI, addresses(), requests).unwrap()
}

pub fn signed_by(certificate: &Certificate) -> App {
    app(Requests::Signed(vec![certificate.clone()]))
}

/// A request with these attributes on it and these elements in it. It says nothing else.
pub fn request_of(attributes: &str, elements: &str) -> String {
    format!(
        r#"<samlp:AuthnRequest xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" {attributes}>{elements}</samlp:AuthnRequest>"#
    )
}

pub const USUAL: &str = r#"ID="_a1" Version="2.0" IssueInstant="2026-12-27T10:00:00Z" Destination="https://login.example.com/saml/acme""#;
pub const FROM_WIKI: &str = "<saml:Issuer>https://wiki.example.com/saml/metadata</saml:Issuer>";

/// The usual one with more attributes.
pub fn request(more: &str) -> String {
    request_of(&format!("{USUAL} {more}"), FROM_WIKI)
}

pub fn packed(document: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(document).unwrap();
    encoder.finish().unwrap()
}

pub fn escaped(text: &str) -> String {
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"-._~".contains(byte);
    let one = |byte: u8| match byte {
        byte if plain(&byte) => char::from(byte).to_string(),
        byte => format!("%{byte:02X}"),
    };
    text.bytes().map(one).collect()
}

pub fn query(document: &str) -> String {
    query_of(&packed(document.as_bytes()))
}

pub fn query_of(packed: &[u8]) -> String {
    format!("SAMLRequest={}", escaped(&STANDARD.encode(packed)))
}

pub fn form(document: &str) -> String {
    STANDARD.encode(document)
}

/// The query with a signature over all of it.
pub fn signed(query: &str, key: &NewKey, algorithm: &str) -> String {
    let pair = KeyPair::from_pkcs8(key.private_key.expose()).unwrap();
    let over = format!("{query}&SigAlg={}", escaped(algorithm));
    let mut signature = vec![0; pair.public_modulus_len()];
    let random = SystemRandom::new();
    pair.sign(&RSA_PKCS1_SHA256, &random, over.as_bytes(), &mut signature)
        .unwrap();
    format!("{over}&Signature={}", escaped(&STANDARD.encode(signature)))
}

pub fn answer<'a>(to: Registered<'a>, name: &'a str) -> Answer<'a> {
    Answer {
        to,
        answers: Some("_a1"),
        ids: Ids {
            answer: [1; 20],
            assertion: [2; 20],
        },
        now: NOW,
        signed_in_at: NOW,
        way: Way {
            asked: None,
            proven: &[],
        },
        until: None,
        person: Called {
            name,
            format: NameFormat::Persistent,
            within: None,
            meant_for: None,
        },
        attributes: vec![Attribute {
            name: "groups",
            values: vec!["staff", "admins"],
        }],
        signed: Signed::Both,
    }
}

/// What stands between this tag and the end of its element, each time it is there. The library does
/// not read it here.
pub fn inside(document: &str, element: &str) -> Vec<String> {
    let mut found = Vec::new();
    for part in document.split(&format!("<{element}")).skip(1) {
        if !part.starts_with(['>', ' ']) {
            continue;
        }
        let (_, rest) = part.split_once('>').unwrap();
        let (text, _) = rest.split_once(&format!("</{element}>")).unwrap();
        found.push(plain(text));
    }
    found
}

/// The values of this attribute, wherever it is.
pub fn values(document: &str, attribute: &str) -> Vec<String> {
    let begins = format!(" {attribute}=\"");
    let parts = document.split(&begins).skip(1);
    parts
        .map(|part| plain(part.split_once('"').unwrap().0))
        .collect()
}

fn plain(text: &str) -> String {
    let mut parts = text.split('&');
    let mut plain = parts.next().unwrap().to_owned();
    for part in parts {
        let (name, rest) = part.split_once(';').unwrap();
        plain.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            other => panic!("{other}"),
        });
        plain.push_str(rest);
    }
    plain
}
