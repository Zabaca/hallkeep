//! What the targets in `fuzz/` call: the readers of what strangers send, with what has to hold
//! whatever that is. Each panics when it does not.

mod signed;

use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::OutsideLoginId;
use time::{Duration, OffsetDateTime};

use crate::outside::{Begun, Fault, Login, Returned, Said, SetUp, Theirs};
use crate::{Address, App, AppMetadata, Asked, Certificate, NewKey, Refusal, Requests, Sent};

pub use signed::signed;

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

static TAKEN: Mutex<(u64, Option<Instant>)> = Mutex::new((0, None));

/// Counts what was taken: a run that took nothing looked at refusals alone. It says so once a second, and
/// `scripts/fuzz-night` reads that.
pub fn count(taken: bool) {
    let Ok(mut counted) = TAKEN.lock() else {
        return;
    };
    let (count, said) = &mut *counted;
    *count += u64::from(taken);
    if taken && said.is_none_or(|said| said.elapsed().as_secs() > 0) {
        *said = Some(Instant::now());
        eprintln!("taken: {count}");
    }
}

static LOGIN_ID: LazyLock<OutsideLoginId> = LazyLock::new(OutsideLoginId::new);

/// The login that the answers of `tests/saml/hostile` are for. The private keys were thrown away.
static LOGIN: LazyLock<Result<Login, Fault>> = LazyLock::new(|| {
    let pems = [
        include_str!("../../../tests/saml/hostile/answers/northwind.pem"),
        include_str!("../../../tests/saml/hostile/answers/northwind-after.pem"),
    ];
    Login::new(SetUp {
        id: *LOGIN_ID,
        them: "https://sso.northwind.example/metadata",
        sign_in: "https://sso.northwind.example/sign-in",
        certificates: pems.into_iter().flat_map(Certificate::from_text).collect(),
        us: "https://login.example.com/outside/7/metadata",
        back_to: "https://login.example.com/outside/7/answer",
        address_in: Some("email"),
        name_in: None,
    })
});

/// The metadata of a customer's server. Whatever is read of it can be set up, and sends a browser to the address that
/// whoever pasted it was shown. Says whether anything was read.
pub fn their_metadata(sent: &str) -> bool {
    let Ok(read) = Theirs::read(sent) else {
        return false;
    };
    let login = Login::new(SetUp {
        id: *LOGIN_ID,
        them: &read.id,
        sign_in: &read.sign_in,
        certificates: read.certificates,
        us: "https://login.example.com/outside/7/metadata",
        back_to: "https://login.example.com/outside/7/answer",
        address_in: None,
        name_in: None,
    });
    let sent_off = login.and_then(|login| login.begin(OffsetDateTime::UNIX_EPOCH, true));
    let address = sent_off.map(|(_, address)| address).unwrap_or_default();
    assert!(address.starts_with("https://"));
    // It goes into a header.
    assert!(address.bytes().all(|byte| byte.is_ascii_graphic()));
    let added = address.strip_prefix(&read.sign_in).unwrap_or_default();
    assert!(
        added
            .trim_start_matches(['?', '&'])
            .starts_with("SAMLRequest=")
    );
    // Their server finds the request by its name, so nothing else there has that one. What another name has in it, or
    // the path, is nothing to it.
    assert_eq!(called(&address, "SAMLRequest"), 1);
    assert!(!address.contains('#'));
    true
}

/// How many of an address's parameters have this name, for a server that reads names in either case or takes `;` for
/// `&`.
fn called(address: &str, name: &str) -> usize {
    let (_, query) = address.split_once('?').unwrap_or_default();
    let names = query
        .split(['&', ';'])
        .filter_map(|one| one.split('=').next());
    names.filter(|one| one.eq_ignore_ascii_case(name)).count()
}

/// 2027-01-10T12:01:00Z.
const THEN: i64 = 1_799_582_460;

/// All whom those keys ever signed. Olive is not among them.
const SIGNED: [&str; 4] = [
    "robin@northwind.example",
    "kim@northwind.example",
    "zo\u{eb}.\u{5c71}\u{7530}&co@northwind.example",
    "olive@northwind.example.evil.example",
];

/// An answer of a customer's server, as the document and as what a form has in it. Nobody comes out whom the
/// server did not sign. Says whether anybody did.
pub fn answer(sent: &str) -> bool {
    let encoded = STANDARD.encode(sent);
    // Both are tried, whatever comes of the first.
    let taken = [sent, &encoded].map(|posted| answered(posted).is_some());
    taken.contains(&true)
}

/// Who comes out of a posted answer, and the login that took it.
fn answered(posted: &str) -> Option<(&'static Login, Said)> {
    let login = LOGIN.as_ref();
    assert!(login.is_ok());
    let now = OffsetDateTime::from_unix_timestamp(THEN).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let waits = Begun {
        login: *LOGIN_ID,
        request: "_asked-1".to_owned(),
    };
    let login = login.ok()?;
    let returned = Returned::read(posted, login, now).ok()?;
    // The other one that a key signed an answer to.
    assert!(["_asked-1", "_asked-2"].contains(&returned.asked()));
    let said = returned.of(&waits).ok()?;
    assert!(SIGNED.contains(&said.who().name()));
    assert!(["_assertion-1", "_assertion-2"].contains(&said.assertion()));
    if let Some(address) = &said.claims().address {
        assert!(SIGNED.contains(&address.as_they_say().as_str()));
    }
    Some((login, said))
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

    /// A server's metadata, with a certificate that reads. The nights begin with it.
    const THEIRS: &str = include_str!("../../../tests/saml/metadata/northwind.xml");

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
        assert!(their_metadata(THEIRS));
    }

    #[test]
    fn an_address_may_have_our_parameters_name_in_it_where_it_is_none() {
        let theirs = "https://sso.northwind.example/sign-in?a=b";
        assert!(THEIRS.contains(theirs));
        for (sign_in, taken) in [
            ("https://sso.northwind.example/inSAMLRequest=b", true),
            ("https://sso.northwind.example/in?a.SAMLRequest=b", true),
            ("https://sso.northwind.example/in?a=SAMLRequest=b", true),
            ("https://sso.northwind.example/in?SAMLRequest=b", false),
            (
                "https://sso.northwind.example/in?a=b&amp;samlrequest=b",
                false,
            ),
            ("https://sso.northwind.example/in?%53AMLRequest=b", false),
            ("https://sso.northwind.example/in?a=b;SAMLRequest=b", false),
            ("https://sso.northwind.example/in#SAMLRequest=b", false),
        ] {
            let sent = THEIRS.replace(theirs, sign_in);
            assert_eq!(their_metadata(&sent), taken, "{sign_in}");
        }
        let twice = "https://sso.northwind.example/in?SAMLRequest=a&samlrequest=b;SAMLRequest=c";
        assert_eq!(called(twice, "SAMLRequest"), 3);
    }

    /// The answers of `tests/saml/hostile`, good ones among them.
    static ANSWERS: LazyLock<Vec<String>> = LazyLock::new(|| {
        let folder = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/saml/hostile/answers"
        );
        let files = std::fs::read_dir(folder).unwrap();
        let mut files: Vec<_> = files.map(|file| file.unwrap().path()).collect();
        files.retain(|file| file.extension().is_some_and(|end| end == "xml"));
        files.sort();
        let read = |file: &std::path::PathBuf| std::fs::read_to_string(file).unwrap();
        files.iter().map(read).collect()
    });

    fn one_of(which: &Index) -> &'static str {
        which.get::<String>(ANSWERS.as_slice())
    }

    /// An element of one of them, from its first letter to its last, or a piece that is none.
    fn piece(of: &str, from: &Index, to: &Index) -> String {
        let places: Vec<_> = of.match_indices('<').map(|(at, _)| at).collect();
        let from = places[from.index(places.len())];
        let to = places[to.index(places.len())];
        of.get(from.min(to)..from.max(to)).unwrap().to_owned()
    }

    #[test]
    fn the_answers_that_are_altered_here_are_taken_as_they_are() {
        // Twelve good ones, and six with a comment, CDATA or an instruction in them.
        let taken = ANSWERS.iter().filter(|one| answer(one)).count();
        assert_eq!(taken, 18);
    }

    /// What the nights begin with for answers that are signed here.
    static MADE: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/saml/made");
        let files = std::fs::read_dir(folder).unwrap();
        let read = |file: std::path::PathBuf| {
            let name = file.file_stem().unwrap().to_str().unwrap().to_owned();
            (name, std::fs::read_to_string(file).unwrap())
        };
        files.map(|file| read(file.unwrap().path())).collect()
    });

    #[test]
    fn an_answer_that_is_signed_here_is_taken_unless_it_says_what_does_not_count() {
        assert!(signed(""));
        for (name, made) in MADE.iter() {
            assert_eq!(signed(made), !name.starts_with("no-"), "{name}");
        }
        let taken = MADE.iter().filter(|(name, _)| !name.starts_with("no-"));
        assert_eq!((MADE.len(), taken.count()), (13, 8));
    }

    /// Writes what `xmlsec1` has to have hashed of every answer that is taken among what the nights keep, in the form
    /// of `outside/tests.rs`.
    #[test]
    #[ignore = "scripts/compare-saml-nights runs it, and says what to read and where to write"]
    fn what_the_nights_took_is_written_for_xmlsec1_to_compare() {
        let folder = |name| std::path::PathBuf::from(std::env::var_os(name).unwrap());
        let (kept, to) = (
            folder("HALLKEEP_FUZZ_KEPT"),
            folder("HALLKEEP_SAML_DOCUMENTS"),
        );
        let inputs = |target: &str| {
            let files = std::fs::read_dir(kept.join(target).join("inputs")).unwrap();
            let read =
                |file: std::io::Result<std::fs::DirEntry>| std::fs::read(file.unwrap().path());
            let texts = files.filter_map(|file| String::from_utf8(read(file).unwrap()).ok());
            texts.collect::<Vec<_>>()
        };
        let answers = inputs("saml_answer").into_iter().filter_map(|sent| {
            let (login, said) = answered(&STANDARD.encode(&sent))?;
            Some((sent, login, said))
        });
        // What one server signs with what was done to the answer of another, or a night leaves too few.
        let mut kept = inputs("saml_signed");
        kept.sort();
        let parts = |sent: &String| {
            let lines: Vec<_> = sent.split('\n').map(str::to_owned).collect();
            let (says, done) = lines.split_at(lines.len().min(signed::SAYS));
            (says.join("\n"), done.join("\n"))
        };
        let parts: Vec<_> = kept.iter().map(parts).collect();
        let others = parts.iter().zip(parts.iter().cycle().skip(1));
        let mixed = others.map(|((says, _), (_, done))| format!("{says}\n{done}"));
        let signed: std::collections::BTreeSet<_> = kept.iter().cloned().chain(mixed).collect();
        let signed = signed.iter().filter_map(|sent| signed::taken(sent));
        let mut list = String::new();
        for (at, (document, login, said)) in answers.chain(signed).enumerate() {
            let read = login.reader.signed(&document).unwrap();
            let end = read.find([' ', '>']).unwrap();
            let element = read.get(1..end).unwrap().rsplit(':').next().unwrap();
            let write = |end: &str, text: &str| {
                std::fs::write(to.join(format!("{at}.{end}")), text).unwrap();
            };
            write("xml", &document);
            write("read", &read);
            write("pem", &said.certificate().pem().unwrap());
            list.push_str(&format!("{at} {element}\n"));
        }
        std::fs::write(to.join("taken"), list).unwrap();
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        /// The night's own check is in what is called here.
        #[test]
        fn of_an_answer_that_is_signed_here_comes_out_what_was_signed(
            of in any::<Index>(),
            changes in changes(),
        ) {
            signed(&altered(&of.get::<(String, String)>(MADE.as_slice()).1, &changes));
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(3000))]

        #[test]
        fn an_altered_answer_speaks_of_nobody_whom_nobody_signed(
            of in any::<Index>(),
            changes in changes(),
        ) {
            answer(&altered(one_of(&of), &changes));
        }

        /// Pieces of one put into another is how signatures are wrapped.
        #[test]
        fn an_answer_made_of_two_speaks_of_nobody_whom_nobody_signed(
            (one, two) in any::<(Index, Index)>(),
            pieces in prop::collection::vec(any::<(Index, Index, Index, bool)>(), 1..4),
        ) {
            let mut document = one_of(&one).to_owned();
            for (from, to, at, instead) in &pieces {
                let piece = piece(one_of(&two), from, to);
                let places: Vec<_> = document.match_indices('<').map(|(at, _)| at).collect();
                let at = places[at.index(places.len())];
                let gone = if *instead { piece.len().min(document.len() - at) } else { 0 };
                let end = (at + gone..=document.len()).find(|end| document.is_char_boundary(*end));
                document.replace_range(at..end.unwrap(), &piece);
            }
            answer(&document);
        }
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

        #[test]
        fn altered_metadata_of_theirs_is_read_or_refused(
            changes in changes(),
            // Most of it is the certificate, so the rest is altered by itself too.
            put_in in put_in(),
            (at, place) in (0..8_usize, any::<Index>()),
        ) {
            their_metadata(&altered(THEIRS, &changes));
            let mut parts: Vec<_> = THEIRS.split('"').map(str::to_owned).collect();
            // The address, more often than anything else.
            let leads = parts.iter().position(|part| part.ends_with("?a=b")).unwrap();
            let part = if at < 5 { leads } else { place.index(parts.len()) };
            let ends = parts[part].char_indices().map(|(at, _)| at).collect::<Vec<_>>();
            let at = ends.get(place.index(ends.len().max(1))).copied().unwrap_or(0);
            parts[part].insert_str(at, &put_in);
            their_metadata(&parts.join("\""));
        }
    }
}
