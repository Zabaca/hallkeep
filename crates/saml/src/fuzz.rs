//! What the targets in `fuzz/` call: the readers of what strangers send, with what has to hold
//! whatever that is. Each panics when it does not.

use std::sync::LazyLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use time::{Duration, OffsetDateTime};

use crate::{Address, App, AppMetadata, Asked, NewKey, Refusal, Requests, Sent};

const AT: &str = "https://login.example.com/saml";
const REGISTERED: [&str; 2] = ["https://wiki.example.com/saml", "http://wiki:8080/?a=b"];

/// The same app twice: its signature is checked, or not.
static APPS: LazyLock<Result<[App; 2], Refusal>> = LazyLock::new(|| {
    // No certificate is from before 1970.
    let long_ago = OffsetDateTime::UNIX_EPOCH + Duration::days(365);
    let certificate = NewKey::make("app", long_ago)?.certificate;
    let app = |requests| {
        let address = |(address, number): (&str, u16)| Address {
            address: address.to_owned(),
            number: Some(number),
        };
        let addresses = REGISTERED.into_iter().zip(0..).map(address).collect();
        App::new("https://wiki.example.com", addresses, requests)
    };
    Ok([
        app(Requests::Signed(vec![certificate]))?,
        app(Requests::Unchecked)?,
    ])
});

/// A request: as a query, as the field of a form, and as the document in one.
pub fn request(sent: &str) {
    held(Sent::Redirect { query: sent });
    for request in [sent, &STANDARD.encode(sent)] {
        held(Sent::Post {
            request,
            relay_state: None,
        });
    }
}

/// Whatever bytes a stranger sends: as what is unpacked, as the document that was packed, as what a
/// form has in it, and as the letters themselves.
pub fn bytes(sent: &[u8]) {
    for packed in [sent, &stored(sent)] {
        held(Sent::Redirect {
            query: &query(packed),
        });
    }
    held(Sent::Post {
        request: &STANDARD.encode(sent),
        relay_state: None,
    });
    if let Ok(sent) = std::str::from_utf8(sent) {
        request(sent);
        held(Sent::Post {
            request: sent,
            relay_state: Some(sent),
        });
    }
}

/// The bytes in the form of packed ones, as they are.
fn stored(bytes: &[u8]) -> Vec<u8> {
    let Ok(length) = u16::try_from(bytes.len()) else {
        return Vec::new();
    };
    let mut packed = vec![1];
    packed.extend(length.to_le_bytes());
    packed.extend((!length).to_le_bytes());
    packed.extend(bytes);
    packed
}

pub(crate) fn escaped(base64: &str) -> String {
    let escaped = base64.replace('+', "%2B").replace('/', "%2F");
    escaped.replace('=', "%3D")
}

fn query(packed: &[u8]) -> String {
    let request = escaped(&STANDARD.encode(packed));
    format!("SAMLRequest={request}&RelayState=a%20b")
}

/// Holds a request against an app, at the time that it says it is from.
pub fn held(sent: Sent<'_>) {
    let apps = APPS.as_ref();
    assert!(apps.is_ok());
    for app in apps.into_iter().flatten() {
        let Ok(asked) = Asked::read(sent) else {
            return;
        };
        let now = asked.sent_at().unwrap_or(OffsetDateTime::UNIX_EPOCH);
        let to = app.answer_at(asked.answer_at()).map(|to| to.address());
        if let Ok(request) = asked.of(app, AT, now) {
            assert!(REGISTERED.contains(&request.to.address()));
            assert_eq!(to, Ok(request.to.address()));
            assert!(crate::request::is_id(&request.id));
            // Nobody has the key.
            assert!(!request.proven);
        }
    }
}

/// The metadata of an app.
pub fn metadata(sent: &str) {
    let Ok(read) = AppMetadata::read(sent) else {
        return;
    };
    assert!(!read.addresses.is_empty());
    let requests = Requests::Unchecked;
    match App::new(read.id, read.addresses, requests) {
        Ok(app) => assert!(app.first_address().is_ok()),
        Err(why) => assert_eq!(why, Refusal::NumberTwice),
    }
}

/// One that is taken.
#[cfg(test)]
pub(crate) fn usual_query() -> String {
    query(&stored(tests::REQUEST.as_bytes()))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::sample::Index;

    use super::*;

    pub(super) const REQUEST: &str = r##"<?xml version="1.0"?><p:AuthnRequest xmlns:p="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:a="urn:oasis:names:tc:SAML:2.0:assertion" ID="_a1" Version="2.0" IssueInstant="2026-12-27T10:00:00Z" Destination="https://login.example.com/saml" AssertionConsumerServiceURL="https://wiki.example.com/saml" ProtocolBinding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" ForceAuthn="true"><a:Issuer>https://wiki.example.com</a:Issuer><p:NameIDPolicy Format="urn:oasis:names:tc:SAML:2.0:nameid-format:persistent" AllowCreate="true"/></p:AuthnRequest>"##;

    const METADATA: &str = r##"<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="https://wiki.example.com"><md:SPSSODescriptor AuthnRequestsSigned="true" protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol"><md:KeyDescriptor use="signing"><ds:KeyInfo xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:X509Data><ds:X509Certificate>AAAA</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor><md:AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" Location="https://wiki.example.com/saml" index="0" isDefault="true"/></md:SPSSODescriptor></md:EntityDescriptor>"##;

    /// What takes the place of a few letters.
    fn put_in() -> impl Strategy<Value = String> {
        let parts = vec![
            "",
            "<",
            ">",
            "&",
            "\"",
            "'",
            "/>",
            "</",
            "<!--",
            "-->",
            "<![CDATA[",
            "]]>",
            "<?a ?>",
            "&#x41;",
            "&#0;",
            "&a;",
            "<!DOCTYPE a>",
            "xmlns=\"\"",
            "xmlns:p=\"a\"",
            " ID=\"_b\"",
            "\0",
            "\u{85}",
            "\u{2028}",
            "\u{202e}",
            "<p:",
            "<a:Issuer>",
            "%",
            "=",
            "&RelayState=",
        ];
        prop_oneof![
            prop::sample::select(parts).prop_map(str::to_owned),
            any::<String>()
        ]
    }

    type Changes = Vec<(Index, usize, String)>;

    fn changes() -> impl Strategy<Value = Changes> {
        prop::collection::vec((any::<Index>(), 0..12_usize, put_in()), 0..4)
    }

    fn altered(document: &str, changes: &Changes) -> String {
        let mut letters: Vec<char> = document.chars().collect();
        for (at, length, put_in) in changes {
            let from = at.index(letters.len().max(1)).min(letters.len());
            let to = (from + length).min(letters.len());
            letters.splice(from..to, put_in.chars());
        }
        letters.into_iter().collect()
    }

    fn packed(document: &str) -> Vec<u8> {
        use std::io::Write;
        let level = flate2::Compression::fast();
        let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), level);
        encoder.write_all(document.as_bytes()).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn what_is_altered_here_is_taken_as_it_is() {
        let app = &APPS.as_ref().unwrap()[1];
        for query in [query(&packed(REQUEST)), usual_query()] {
            let asked = Asked::read(Sent::Redirect { query: &query }).unwrap();
            let now = asked.sent_at().unwrap();
            assert!(asked.of(app, AT, now).is_ok());
        }
        let read = AppMetadata::read(&METADATA.replace("AAAA", ""));
        assert_eq!(read.err(), Some(Refusal::UnfitCertificate));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(5000))]

        #[test]
        fn an_altered_request_is_read_or_refused(changes in changes()) {
            let document = altered(REQUEST, &changes);
            request(&query(&packed(&document)));
            request(&document);
        }

        #[test]
        fn a_request_altered_on_the_way_is_read_or_refused(
            changes in changes(),
            at in any::<Index>(),
            byte in any::<u8>(),
        ) {
            let mut packed = packed(REQUEST);
            let at = at.index(packed.len());
            packed[at] = byte;
            bytes(&packed);
            request(&altered(&query(&packed), &changes));
        }

        #[test]
        fn whatever_bytes_are_sent_are_read_or_refused(
            sent in any::<Vec<u8>>(),
            at in any::<Index>(),
        ) {
            bytes(&sent);
            let mut document = REQUEST.as_bytes().to_vec();
            let at = at.index(document.len());
            document.splice(at..at, sent);
            bytes(&document);
        }

        #[test]
        fn altered_metadata_is_read_or_refused(changes in changes()) {
            metadata(&altered(METADATA, &changes));
            let without = METADATA.replace("<ds:X509Certificate>AAAA</ds:X509Certificate>", "");
            metadata(&altered(&without, &changes));
            let list = "EntitiesDescriptor xmlns:md=\"urn:oasis:names:tc:SAML:2.0:metadata\"";
            let list = format!("<md:{list}>{without}</md:EntitiesDescriptor>");
            metadata(&altered(&list, &changes));
        }
    }
}
