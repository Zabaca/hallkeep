//! What somebody who helps reads when a sign-in by SAML went wrong, and that it mends it (ticket 32f). What an
//! explanation says is done, by typing it where it is a command, and then the same person gets in.

use std::path::Path;

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeyPair;
use aws_lc_rs::signature::RSA_PKCS1_SHA256;
use hallkeep_core::{PersonId, SamlFault, Sessions, SignedInBy};
use hallkeep_keys::{RandomToken, TokenKind};

use super::support::helper::{Helper, Told};
use super::support::{SESSION, run};
use super::*;

mod tried;

const RSA_SHA256: &str = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256";
const RSA_SHA1: &str = "http://www.w3.org/2000/09/xmldsig#rsa-sha1";
const ROBIN: &str = "--person robin@example.com --app wiki";

/// The private key of an app, and its certificate.
struct Key {
    private: Vec<u8>,
    certificate: Vec<u8>,
}

impl Key {
    fn new() -> Self {
        let pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_RSA_SHA256).unwrap();
        let named = rcgen::CertificateParams::new(["wiki.example.com".to_owned()]).unwrap();
        Self {
            certificate: named.self_signed(&pair).unwrap().der().to_vec(),
            private: pair.serialize_der(),
        }
    }

    /// The address with a signature over all that it sends.
    fn signs(&self, path: &str, algorithm: &str) -> String {
        let (at, query) = path.split_once('?').unwrap();
        let mut named = Url::parse(ISSUER).unwrap();
        named.query_pairs_mut().append_pair("SigAlg", algorithm);
        let over = format!("{query}&{}", named.query().unwrap());
        let pair = KeyPair::from_pkcs8(&self.private).unwrap();
        let mut signature = vec![0; pair.public_modulus_len()];
        let random = SystemRandom::new();
        pair.sign(&RSA_PKCS1_SHA256, &random, over.as_bytes(), &mut signature)
            .unwrap();
        let mut signed = Url::parse(ISSUER).unwrap();
        let signature = STANDARD.encode(signature);
        signed
            .query_pairs_mut()
            .append_pair("Signature", &signature);
        format!("{at}?{over}&{}", signed.query().unwrap())
    }
}

struct World {
    server: Server,
    helper: Helper,
    browser: Browser,
    passkey: Passkey,
    wiki: App,
    key: Key,
}

impl World {
    async fn new() -> Self {
        Self::with(|_| ()).await
    }

    async fn with(change: impl FnOnce(&mut SamlConnection)) -> Self {
        let server = Server::start().await;
        let (browser, passkey) = server.set_up().await;
        // What of it waits for a person is a test of approvals.
        let alone = "UPDATE organizations SET agents_need_approval = false";
        server.database.run(alone).await;
        let key = Key::new();
        let wiki = connect(&server, "Wiki", |connection| {
            connection.certificates = vec![certificate(&key.certificate).unwrap()];
            change(connection);
        })
        .await;
        Self {
            helper: Helper::owner(&server),
            server,
            browser,
            passkey,
            wiki,
            key,
        }
    }

    async fn run(&self, sql: &str) {
        self.server.database.run(sql).await;
    }

    async fn checks(&self, does: bool) {
        self.run(&format!(
            "UPDATE saml_connections SET checks_requests = {does}"
        ))
        .await;
    }

    async fn names(&self, from: &str, format: &str) {
        self.run(IS_THEIRS).await;
        self.run(&format!(
            "UPDATE saml_connections SET name_from = '{from}', name_format = '{format}',
                name_meant_for = NULL, answers_anyway = false"
        ))
        .await;
    }

    /// The names of an app at which this can go wrong.
    async fn is_set_for(&self, fault: SamlFault) {
        match fault {
            SamlFault::PersistentNames => self.names("address", "email").await,
            _ => self.names("permanent_id", "persistent").await,
        }
    }

    /// From now on nobody was sent to it as it is set.
    async fn is_set_anew(&self) {
        self.run("UPDATE apps SET set_at = clock_timestamp()").await;
    }

    fn sign_in_address(&self) -> String {
        format!("{ISSUER}{}/sign-in", self.wiki.path())
    }

    /// A good one, as an app sends it that signs.
    fn to_be_signed(&self) -> String {
        let to = format!("Destination=\"{}\"", self.sign_in_address());
        self.wiki.asking(&to, "")
    }

    fn at(&self, attributes: &str, when: OffsetDateTime) -> String {
        let when = at(when);
        let attributes = format!("IssueInstant=\"{when}\" {attributes}");
        self.wiki
            .sends(&self.wiki.written(&attributes, &self.wiki.id, ""))
    }

    /// Does what is wrong in this way.
    async fn does(&mut self, fault: SamlFault) -> Page {
        let path = self.sends(fault).await;
        if fault == SamlFault::SignedInside {
            let (to, request) = path.split_once("?SAMLRequest=").unwrap();
            let fields = [("SAMLRequest", request)];
            return self.browser.send_form(to, &fields).await;
        }
        self.browser.get(&path).await
    }

    /// Where the app sends somebody with what is wrong in this way. One that is signed inside comes as a form.
    async fn sends(&mut self, fault: SamlFault) -> String {
        let now = OffsetDateTime::now_utc();
        let hour = time::Duration::HOUR;
        let usual = "ID=\"_1\" Version=\"2.0\"";
        let wiki = &self.wiki;
        match fault {
            SamlFault::NoApp => {
                let usual = format!("{usual} IssueInstant=\"{}\"", at(now));
                wiki.sends(&wiki.written(&usual, "https://evil.example.com", ""))
            }
            SamlFault::SeveralApps => {
                self.second_with_the_same_id().await;
                self.wiki.asking("", "")
            }
            SamlFault::Address => wiki.asking(&answer_to("https://wiki.example.com/ACS"), ""),
            SamlFault::NotSigned => {
                self.checks(true).await;
                self.to_be_signed()
            }
            SamlFault::WrongSignature => {
                self.checks(true).await;
                Key::new().signs(&self.to_be_signed(), RSA_SHA256)
            }
            SamlFault::UnfitSignature => {
                self.checks(true).await;
                self.key.signs(&self.to_be_signed(), RSA_SHA1)
            }
            SamlFault::SignedInside => {
                self.checks(true).await;
                let inside = r#"<d:Signature xmlns:d="http://www.w3.org/2000/09/xmldsig#"><d:SignedInfo><d:CanonicalizationMethod Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/><d:SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"/><d:Reference URI="_1"><d:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"/><d:DigestValue>AAAA</d:DigestValue></d:Reference></d:SignedInfo><d:SignatureValue>AAAA</d:SignatureValue></d:Signature>"#;
                let request = STANDARD.encode(self.wiki.request("_1", "", inside));
                format!("{}/sign-in?SAMLRequest={request}", self.wiki.path())
            }
            SamlFault::TooLong => format!(
                "{}&RelayState={}",
                {
                    let path = wiki.asking("", "");
                    path.split_once("&RelayState").unwrap().0.to_owned()
                },
                "a".repeat(5000)
            ),
            SamlFault::Unreadable => {
                format!("{}/sign-in?SAMLRequest=evil.example.com", wiki.path())
            }
            SamlFault::NoIssuer => {
                let usual = format!("{usual} IssueInstant=\"{}\"", at(now));
                let request = wiki.written(&usual, "", "");
                wiki.sends(&request.replace("<a:Issuer></a:Issuer>", ""))
            }
            SamlFault::UnfitId => self.at("ID=\"1 2\" Version=\"2.0\"", now),
            SamlFault::TooOld => self.at(usual, now - hour),
            SamlFault::NotYet => self.at(usual, now + hour),
            SamlFault::ForAnotherAddress => {
                wiki.asking("Destination=\"https://evil.example.com/saml\"", "")
            }
            SamlFault::AnotherVersion => self.at("ID=\"_1\" Version=\"1.1\"", now),
            SamlFault::AnotherBinding => wiki.asking(
                "ProtocolBinding=\"urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Artifact\"",
                "",
            ),
            SamlFault::AsksForSomeone => wiki.asking(
                "",
                "<a:Subject><a:NameID>evil@example.com</a:NameID></a:Subject>",
            ),
            SamlFault::EmailNames => wiki.asking("", &kind("1.1:nameid-format:emailAddress", "")),
            SamlFault::PersistentNames => {
                wiki.asking("", &kind("2.0:nameid-format:persistent", ""))
            }
            SamlFault::OtherNames => wiki.asking("", &kind("2.0:nameid-format:transient", "")),
            SamlFault::NameMeantFor => wiki.asking(
                "",
                &kind(
                    "2.0:nameid-format:persistent",
                    "SPNameQualifier=\"https://group.example.com\"",
                ),
            ),
            SamlFault::WayNotMet => {
                self.proven("password").await;
                self.wiki.asking("IsPassive=\"true\"", &wants(&[SEVERAL]))
            }
            SamlFault::WayNotThere => wiki.asking("", &wants(&[KERBEROS])),
        }
    }

    /// How the browser's sign-in was proven, and nothing beside.
    async fn proven(&self, by: &str) {
        self.run(&format!(
            "SET session_replication_role = replica; DELETE FROM session_proofs;
            UPDATE organizations SET rules = '{{\"methods\": [\"passkey\", \"password\"], \"second_step\": false}}';
            INSERT INTO session_proofs (id, session_id, person_id, method, proven_at, passkey_id)
            SELECT gen_random_uuid(), s.id, s.person_id, '{by}', now(),
                CASE '{by}' WHEN 'passkey' THEN (SELECT id FROM passkeys LIMIT 1) END
            FROM sessions s WHERE s.revoked_at IS NULL"
        ))
        .await;
    }

    async fn second_with_the_same_id(&self) {
        connect(&self.server, "Notes", |_| ()).await;
        self.one_id_for_all().await;
    }

    async fn one_id_for_all(&self) {
        self.run(&format!(
            "SET session_replication_role = replica;
            UPDATE saml_connections SET entity_id = '{0}'; UPDATE saml_addresses SET entity_id = '{0}'",
            self.wiki.id
        ))
        .await;
    }

    /// The same sign-in once the explanation was followed.
    async fn does_it_right(&mut self, fault: SamlFault) {
        let page = match fault {
            // What the app sends is right now, just as it was.
            SamlFault::Address => {
                let first = self.wiki.address.clone();
                "https://wiki.example.com/ACS".clone_into(&mut self.wiki.address);
                let page = self.does(fault).await;
                self.wiki.answer(&page);
                // And the other one still is.
                self.wiki.address = first;
                self.browser.get(&self.wiki.asking("", "")).await
            }
            SamlFault::NotSigned => {
                let path = self.to_be_signed();
                let page = self.browser.get(&path).await;
                self.wiki.answer(&page);
                // The other way out, which is said first.
                self.checks(true).await;
                let path = self.key.signs(&self.to_be_signed(), RSA_SHA256);
                self.browser.get(&path).await
            }
            SamlFault::WrongSignature | SamlFault::UnfitSignature => {
                let path = self.key.signs(&self.to_be_signed(), RSA_SHA256);
                self.browser.get(&path).await
            }
            SamlFault::SeveralApps => {
                let address = answer_to(&self.wiki.address.replace('&', "&amp;"));
                self.browser.get(&self.wiki.asking(&address, "")).await
            }
            SamlFault::ForAnotherAddress => {
                let path = self.to_be_signed();
                self.browser.get(&path).await
            }
            SamlFault::AnotherBinding => {
                let post = "ProtocolBinding=\"urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST\"";
                self.browser.get(&self.wiki.asking(post, "")).await
            }
            SamlFault::EmailNames | SamlFault::OtherNames => {
                let asks = kind("2.0:nameid-format:persistent", "");
                self.browser.get(&self.wiki.asking("", &asks)).await
            }
            SamlFault::PersistentNames => {
                let asks = kind("1.1:nameid-format:emailAddress", "");
                self.browser.get(&self.wiki.asking("", &asks)).await
            }
            SamlFault::WayNotMet => {
                self.proven("passkey").await;
                self.browser
                    .get(&self.wiki.asking("IsPassive=\"true\"", &wants(&[SEVERAL])))
                    .await
            }
            _ => self.browser.get(&self.wiki.asking("", "")).await,
        };
        self.wiki.answer(&page);
        // Not the start of the next.
        self.checks(false).await;
        self.names("permanent_id", "persistent").await;
        self.run("DELETE FROM apps WHERE name = 'notes'").await;
    }

    async fn last(&self, kind: &str) -> String {
        let entry = logged(&self.server, kind).await;
        entry["reference"].as_str().unwrap().to_owned()
    }

    /// Somebody else who is a member and is signed in.
    async fn colleague(&self) -> Browser {
        let access = "INSERT INTO people (id, name) VALUES (gen_random_uuid(), 'Kim Aziz');
            INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT gen_random_uuid(), id, 'kim@example.com', now()
                FROM people WHERE name = 'Kim Aziz';
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
                SELECT gen_random_uuid(), o.id, p.id, p.name, 'kim@example.com', true
                FROM organizations o, people p WHERE p.name = 'Kim Aziz';
            INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), a.organization_id, a.id, m.id FROM apps a, memberships m
                WHERE m.name = 'Kim Aziz'";
        self.run(access).await;
        kim(&self.server).await
    }

    /// What is only looked at leaves nothing behind.
    async fn traces(&self) -> String {
        let all = "SELECT concat_ws(' ', (SELECT count(*) FROM app_sessions),
            (SELECT count(*) FROM saml_names), (SELECT count(*) FROM saml_requests),
            (SELECT count(*) FROM audit_log), (SELECT count(*) FROM subjects))";
        self.server.database.value(all).await
    }
}

/// Somebody else in a browser of their own, signed in.
async fn kim(server: &Server) -> Browser {
    let person = "SELECT id FROM people WHERE name = 'Kim Aziz'";
    let person: Uuid = server.database.value(person).await.parse().unwrap();
    let person = PersonId::from_uuid(person);
    let token = RandomToken::new(TokenKind::Session).unwrap();
    let (hash, now) = (*token.hash().as_bytes(), OffsetDateTime::now_utc());
    let started = server
        .store
        .start_session(person, SignedInBy::Passkey, hash, now);
    started.await.unwrap().unwrap();
    let mut browser = server.browser();
    let cookie = token.expose().to_owned();
    browser.cookies.insert(SESSION.to_owned(), cookie);
    browser
}

fn answer_to(address: &str) -> String {
    format!("AssertionConsumerServiceURL=\"{address}\"")
}

fn kind(format: &str, more: &str) -> String {
    format!("<p:NameIDPolicy Format=\"urn:oasis:names:tc:SAML:{format}\" {more}/>")
}

/// Who can mend it, whether by typing something, and what has to be said. A new fault does not compile before
/// it is here, and in `World::does`.
fn expected(fault: SamlFault) -> (&'static str, bool, &'static [&'static str]) {
    let keeper = "app_keeper";
    match fault {
        SamlFault::NoApp => (keeper, false, &["\"saml.id\"", "letter for letter"]),
        SamlFault::SeveralApps => (keeper, false, &["AssertionConsumerServiceURL"]),
        SamlFault::Address => (
            "admin",
            true,
            &[
                "Sent        https://wiki.example.com/ACS",
                "Capital and small letters differ",
                "look at it twice",
                "--address 0=https://wiki.example.com/acs --address https://wiki.example.com/ACS",
            ],
        ),
        SamlFault::NotSigned => (
            "admin",
            true,
            &[
                "Have Wiki sign its requests",
                "Only if Wiki has no such setting",
                "anybody can begin a sign-in in the name of Wiki",
                "--checks-requests false",
            ],
        ),
        SamlFault::SignedInside => (
            "admin",
            true,
            &["by redirect", "Only if Wiki has no such setting"],
        ),
        SamlFault::WrongSignature => (
            "admin",
            false,
            &[
                "somebody else may be sending requests in the name of Wiki",
                "take the certificate out of its own settings, never out of a message",
                "\"hallkeep app show wiki\" shows the fingerprints",
                "\"hallkeep saml change wiki --certificate FILE\"",
            ],
        ),
        SamlFault::UnfitSignature => (keeper, false, &["RSA and SHA-256"]),
        SamlFault::TooLong => (keeper, false, &["RelayState"]),
        SamlFault::Unreadable => (keeper, false, &["is often cut"]),
        SamlFault::NoIssuer => (keeper, false, &["Issuer"]),
        SamlFault::UnfitId => (keeper, false, &["begins with a letter or _"]),
        SamlFault::TooOld | SamlFault::NotYet => {
            (keeper, false, &["clock", "when the request came"])
        }
        SamlFault::ForAnotherAddress => (keeper, false, &["/sign-in, letter for letter"]),
        SamlFault::AnotherVersion => (keeper, false, &["SAML 2.0"]),
        SamlFault::AnotherBinding => (keeper, false, &["HTTP-POST"]),
        SamlFault::AsksForSomeone => (keeper, false, &["Subject"]),
        SamlFault::EmailNames => (
            keeper,
            false,
            &["names that are emailAddress", "ask for persistent"],
        ),
        SamlFault::PersistentNames => (
            keeper,
            false,
            &["names that are persistent", "ask for emailAddress"],
        ),
        SamlFault::OtherNames => (keeper, false, &["No such name is made here"]),
        SamlFault::NameMeantFor => (keeper, false, &["SPNameQualifier", "open Wiki again"]),
        SamlFault::WayNotMet => (keeper, false, &["A passkey"]),
        SamlFault::WayNotThere => (keeper, false, &["there is not here"]),
    }
}

/// The commands that an explanation has in a sentence, since whoever types one decides something, and whether
/// it shows here that this mended it.
fn in_words(fault: SamlFault) -> &'static [(&'static str, bool)] {
    const ANYWAY: (&str, bool) = ("hallkeep saml change wiki --answers-anyway true", true);
    match fault {
        SamlFault::EmailNames => &[
            ("hallkeep saml change wiki --name-from address", true),
            ANYWAY,
        ],
        SamlFault::PersistentNames => &[
            ("hallkeep saml change wiki --name-from permanent_id", true),
            ANYWAY,
        ],
        SamlFault::NameMeantFor => &[
            ("hallkeep saml change wiki --name-for QUALIFIER", false),
            ANYWAY,
        ],
        SamlFault::OtherNames | SamlFault::WayNotMet | SamlFault::WayNotThere => &[ANYWAY],
        _ => &[],
    }
}

/// What an explanation says of how an app is set up, or was once that has changed.
const OF_THAT_TIME: [&str; 5] = [
    "is set up here to get",
    "it is set up to get",
    "it has none here",
    "it does not have here",
    "Several apps here have",
];

/// None of them is an app with OpenID Connect.
fn says_nothing_of_oidc(told: &Told) {
    for word in ["client_id", "secret", "token", "redirect_addresses", "PKCE"] {
        assert!(!told.said.contains(word), "{word}: {}", told.said);
    }
}

#[tokio::test]
async fn each_fault_of_an_app_is_explained_and_the_fix_mends_it() {
    // Of one app and person only so many are written down in a minute.
    for some in SamlFault::ALL.chunks(7) {
        each_is_mended(some).await;
    }
}

async fn each_is_mended(faults: &[SamlFault]) {
    let mut world = World::with(|connection| {
        connection.addresses[0].address = "https://wiki.example.com/acs".to_owned();
    })
    .await;
    world.wiki.address = "https://wiki.example.com/acs".to_owned();
    for &fault in faults {
        println!("== {fault:?}");
        let (who, is_typed, says) = expected(fault);
        world.is_set_for(fault).await;
        let page = world.does(fault).await;
        let entry = logged(&world.server, "app_request_refused").await;
        assert_eq!(
            entry["saml"],
            serde_json::to_value(fault).unwrap(),
            "{entry}"
        );
        let reference = entry["reference"].as_str().unwrap();
        if page.status == 400 {
            assert!(page.body.contains(reference), "{}", page.body);
        }
        let told = world.helper.explain(reference);
        assert_eq!(told.json["saml"], entry["saml"], "{}", told.said);
        assert_eq!(told.who_mends(), who, "{}", told.said);
        told.has(says);
        says_nothing_of_oidc(&told);
        // Whoever wrote the request wrote these.
        assert!(!told.said.contains("evil"), "{}", told.said);
        assert_eq!(told.json["mended"], false);
        assert_eq!(!told.commands().is_empty(), is_typed, "{}", told.said);
        let is_of_now = |later: &Told| {
            for words in OF_THAT_TIME {
                assert!(!later.said.contains(words), "{words}: {}", later.said);
            }
        };
        let still = |later: &Told, is_mended: bool| {
            assert_eq!(later.json["mended"], is_mended, "{}", later.said);
            is_of_now(later);
        };
        still(&told, false);
        if is_typed {
            world.helper.mends(&told);
            still(&world.helper.explain(reference), true);
        }
        for &(line, is_mended) in in_words(fault) {
            assert!(told.said.contains(&format!("\"{line}\"")), "{}", told.said);
            let line = line.replace("QUALIFIER", "https://group.example.com");
            world.helper.good(&line);
            // What was refused, once more.
            let page = world.does(fault).await;
            world.wiki.answer(&page);
            let later = world.helper.explain(reference);
            still(&later, is_mended);
            // Nobody is sent the other way any more, which would stop it.
            assert!(!later.said.contains("--name-"), "{}", later.said);
            world.is_set_for(fault).await;
            still(&world.helper.explain(reference), false);
        }
        world.does_it_right(fault).await;
        let later = world.helper.explain(reference);
        is_of_now(&later);
        // By now no signature is looked at any more.
        let is_of_a_signature =
            matches!(fault, SamlFault::WrongSignature | SamlFault::UnfitSignature);
        assert!(
            !is_of_a_signature || later.json["mended"] == true,
            "{}",
            later.said
        );
        world.is_set_anew().await;
    }
}

/// An address is only put into a command where it is a small change to one that the app has, and never in
/// place of the others.
#[tokio::test]
async fn an_address_from_elsewhere_is_in_no_command() {
    let mut world = World::new().await;
    for (sent, says) in [
        (
            "https://evil.example.net/acs",
            &[
                "evil.example.net",
                "whoever wrote the request may not have been Wiki",
            ][..],
        ),
        ("http://wiki.example.com/acs?a=1&amp;b=2", &["Wiki"]),
    ] {
        world
            .browser
            .get(&world.wiki.asking(&answer_to(sent), ""))
            .await;
        let told = world
            .helper
            .explain(&world.last("app_request_refused").await);
        assert_eq!(told.json["saml"], "address");
        told.has(says);
        for command in told.commands() {
            assert!(
                !command.contains("evil") && !command.contains("http:"),
                "{command}"
            );
        }
    }
    // A shell does nothing with what is in it, and both that it has are the app's then.
    let sent = "https://wiki.example.com/$(id)?a=`id`;id|id&amp;b";
    world
        .browser
        .get(&world.wiki.asking(&answer_to(sent), ""))
        .await;
    let told = world
        .helper
        .explain(&world.last("app_request_refused").await);
    if !told.commands().is_empty() {
        world.helper.mends(&told);
        let has = "SELECT string_agg(address, ' ' ORDER BY place) FROM saml_addresses";
        assert_eq!(
            world.server.database.value(has).await,
            "https://wiki.example.com/acs?a=1&b=2 https://wiki.example.com/$(id)?a=`id`;id|id&b"
        );
    }
    // By its number, which is not one that it has.
    let numbered = world.wiki.asking("AssertionConsumerServiceIndex=\"7\"", "");
    world.browser.get(&numbered).await;
    let told = world
        .helper
        .explain(&world.last("app_request_refused").await);
    told.has(&[
        "its address number 7, and it had none here",
        "AssertionConsumerServiceURL",
    ]);
    assert_eq!(told.commands(), [""; 0]);
    assert_eq!(told.json["mended"], false);
    world
        .run("UPDATE saml_addresses SET number = 7 WHERE place = 1")
        .await;
    let page = world.browser.get(&numbered).await;
    world.wiki.answer(&page);
    let later = world
        .helper
        .explain(told.json["reference"].as_str().unwrap());
    assert_eq!(later.json["mended"], true, "{}", later.said);
}

/// An entry from before the log said which refusal it was.
#[tokio::test]
async fn an_older_entry_asks_for_a_new_one() {
    let mut world = World::new().await;
    world.does(SamlFault::NotSigned).await;
    let reference = world.last("app_request_refused").await;
    world
        .run(
            "SET session_replication_role = replica;
            UPDATE audit_log SET details = details - 'saml' WHERE kind = 'app_request_refused'",
        )
        .await;
    let told = world.helper.explain(&reference);
    assert_eq!(told.json["saml"], Value::Null);
    told.has(&["not in an entry as old as this", "with the new reference"]);
    says_nothing_of_oidc(&told);
}

/// Refusal R35. Whose name it is, and both ways out of it.
#[tokio::test]
async fn a_name_of_somebody_else_is_explained_and_both_ways_out_are_typed() {
    let mut world = World::with(by_address).await;
    world.run(IS_THEIRS).await;
    let mut kim = world.colleague().await;
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    world.wiki.answer(&page);
    let opened = world.helper.explain(ROBIN);
    assert_eq!(
        (opened.code(), &opened.json["now"]["opens"]),
        ("opened", &json!(true))
    );
    opened.has(&["Whether Wiki let them in is not known here"]);

    // The name goes to somebody else, as an address does after somebody left.
    let goes = "SET session_replication_role = replica;
        UPDATE saml_names SET person_id = (SELECT id FROM people WHERE name = 'Kim Aziz')";
    world.run(goes).await;
    let before = world.traces().await;
    let told = world.helper.explain(ROBIN);
    assert_eq!(world.traces().await, before);
    assert_eq!(
        (told.code(), &told.json["now"]),
        (
            "name_of_someone_else",
            &json!({ "opens": false, "roles": [], "reason": "name_of_someone_else" })
        ),
        "{}",
        told.said
    );
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    assert_eq!(page.status, 403, "{}", page.body);
    let reference = world.last("saml_name_refused").await;
    assert!(page.body.contains(&reference), "{}", page.body);
    let told = world.helper.explain(&reference);
    assert_eq!(
        (told.code(), told.who_mends()),
        ("name_of_someone_else", "admin")
    );
    told.has(&[
        "is what it calls Kim Aziz",
        "hallkeep saml give-id wiki",
        "--was",
    ]);
    says_nothing_of_oidc(&told);
    assert!(!told.said.contains("got into"), "{}", told.said);
    assert_eq!(told.json["mended"], false);
    let line = told.commands()[0].to_owned();

    // It is another person: an id of their own, and nobody's before.
    let (another, _) = line.split_once(" --was").unwrap();
    world.helper.good(&another.replace("ID", "robin-2"));
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    assert_eq!(world.wiki.answer(&page).name(), "robin-2");
    let later = world.helper.explain(&reference);
    assert_eq!(later.json["mended"], true, "{}", later.said);
    world
        .wiki
        .answer(&kim.get(&world.wiki.asking("", "")).await);

    // Or it is theirs, and whose it was is named. A person says so, and an agent only asks.
    let theirs = line.replace("ID", "robin@example.com");
    let (good, said) = world.helper.types(&theirs);
    assert!(
        !good && said.contains("A person has to allow this first"),
        "{said}"
    );
    assert!(said.contains("belonged to \"Kim Aziz\""), "{said}");
    let request = &told.json["fix"]["requests"][0];
    let mut body = request["body"].clone();
    body["id_there"] = json!("robin@example.com");
    let path = request["path"].as_str().unwrap();
    let given = world.browser.post(path, &body).await;
    assert_eq!(given.status, 200, "{}", given.body);
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    assert_eq!(world.wiki.answer(&page).name(), "robin@example.com");
}

/// Refusal R35. What is missing is said as the app's condition. Which of the two it is stays with the person.
#[tokio::test]
async fn somebody_without_an_address_is_told_of_alike_whatever_the_reason() {
    let mut world = World::with(by_address).await;
    let mut said = Vec::new();
    for reason in [
        "UPDATE person_emails SET verified_at = NULL; UPDATE memberships SET address_said = true",
        "UPDATE person_emails SET verified_at = now(); UPDATE memberships SET address_said = false",
    ] {
        world
            .run(&format!("SET session_replication_role = replica; {reason}"))
            .await;
        let before = world.traces().await;
        let told = world.helper.explain(ROBIN);
        assert_eq!(world.traces().await, before);
        assert_eq!(told.code(), "address_needed", "{}", told.said);
        assert_eq!(told.json["now"]["opens"], false);
        told.has(&["Wiki knows people by their address"]);
        assert_eq!(told.commands(), [""; 0]);
        said.push(told.said);
        let page = world.browser.get(&world.wiki.asking("", "")).await;
        assert!(!page.body.contains("SAMLResponse"), "{}", page.body);
    }
    assert_eq!(said[0], said[1]);
    world.run(IS_THEIRS).await;
    let told = world.helper.explain(ROBIN);
    assert_eq!(told.json["now"]["opens"], true, "{}", told.said);
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    world.wiki.answer(&page);
}

/// Somebody new at an app that knows people by an id of our own gets one as they come.
#[tokio::test]
async fn whoever_has_no_id_yet_is_not_said_to_be_kept_out() {
    let mut world = World::new().await;
    let before = world.traces().await;
    let told = world.helper.explain(ROBIN);
    assert_eq!(world.traces().await, before);
    assert_eq!(told.json["now"]["opens"], true, "{}", told.said);
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    world.wiki.answer(&page);
}

/// Refusal R49. An organization that the app is only open to reads that it did not go well, and neither what
/// was sent, how the app is set up, nor whose name it was.
#[tokio::test]
async fn an_admin_of_another_organization_reads_no_more_than_the_page_said() {
    let mut world = World::with(|connection| {
        by_address(connection);
        connection.addresses[0].address = "https://wiki.example.com/private/acs".to_owned();
    })
    .await;
    world.wiki.address = "https://wiki.example.com/private/acs".to_owned();
    world.run(IS_THEIRS).await;
    let south = OrganizationId::new();
    let theirs = format!(
        "INSERT INTO organizations (id, name, title) VALUES ('{south}', 'south', 'Southwind');
        INSERT INTO roles (id, organization_id, key, title)
            SELECT gen_random_uuid(), '{south}', key, title FROM roles WHERE app_id IS NULL;
        INSERT INTO people (id, name) VALUES (gen_random_uuid(), 'Kim Aziz');
        INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), id, 'kim@example.com', now() FROM people WHERE name = 'Kim Aziz';
        INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT gen_random_uuid(), '{south}', id, name, 'kim@example.com', true
            FROM people WHERE name = 'Kim Aziz';
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT organization_id, id, '{south}' FROM apps;
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), '{south}', a.id, m.id FROM apps a, memberships m
            WHERE m.organization_id = '{south}'"
    );
    world.run(&theirs).await;
    let mut kim = kim(&world.server).await;
    let (good, made) = run(
        &world.server.database,
        &[
            "key",
            "create",
            "--owner",
            "--organization",
            "south",
            "--json",
        ],
    );
    assert!(good, "{made}");
    let south_helper = Helper::with(&world.server, &serde_json::from_str(&made).unwrap());

    let secrets = |told: &Told| {
        for word in [
            "Robin",
            "private",
            "NameID",
            "naming",
            "not-theirs",
            "saml give-id",
            "persistent",
        ] {
            assert!(!told.said.contains(word), "{word}: {}", told.said);
        }
        assert_eq!(told.json["saml"], Value::Null, "{}", told.said);
        assert_eq!(told.commands(), [""; 0], "{}", told.said);
    };
    let theirs = async |kind: &str| {
        let entry = format!(
            "SELECT reference FROM audit_log WHERE kind = '{kind}' AND organization_id = '{south}'
            ORDER BY id DESC LIMIT 1"
        );
        world.server.database.value(entry).await
    };
    // As when an address went from one to the other.
    world
        .wiki
        .answer(&kim.get(&world.wiki.asking("", "")).await);
    let goes = "SET session_replication_role = replica;
        UPDATE saml_names SET person_id = (SELECT id FROM people WHERE name = 'Robin Vega')";
    world.run(goes).await;
    // The name that they would have there is somebody's of the organization that has the app.
    let page = kim.get(&world.wiki.asking("", "")).await;
    assert_eq!(page.status, 403, "{}", page.body);
    let told = south_helper.explain(&theirs("saml_name_refused").await);
    assert_eq!(told.code(), "name_of_someone_else");
    told.has(&["Ask the organization that Wiki belongs to"]);
    // Whether they get in by now is not known here, so nobody says that they do.
    assert_eq!(told.json["now"], Value::Null);
    assert!(!told.said.contains("As things are now"), "{}", told.said);
    secrets(&told);
    // Whoever has the app learns that somebody is sent to it, and neither who nor when.
    let evil = answer_to("https://wiki.example.com/private/~evil");
    world.browser.get(&world.wiki.asking(&evil, "")).await;
    let its = world.last("app_request_refused").await;
    let told = world.helper.explain(&its);
    assert_eq!(told.commands(), [""; 0], "{}", told.said);
    told.has(&["People are sent to Wiki with an answer as it is set now, and the address"]);
    assert!(!told.said.contains("Kim"), "{}", told.said);
    // What the app asked for that they do not do.
    let asks = kind(
        "2.0:nameid-format:persistent",
        "SPNameQualifier=\"not-theirs\"",
    );
    let page = kim.get(&world.wiki.asking("", &asks)).await;
    assert!(!page.body.contains("not-theirs"), "{}", page.body);
    let told = south_helper.explain(&theirs("app_request_refused").await);
    secrets(&told);
}

/// Where the longest answer is that an app takes, it is said, and not found out once the app counts as opened.
#[tokio::test]
async fn too_many_groups_are_explained() {
    let mut world = World::with(|connection| {
        connection.attributes = vec![SamlAttribute {
            name: "groups".to_owned(),
            from: SamlSource::Groups,
        }];
    })
    .await;
    world.run(&world.in_groups(6000)).await;
    // As the database does by itself a moment later.
    world.run("ANALYZE").await;
    // Whoever tries it reads that too, and what is measured for it is shown to nobody.
    let tried = world.tries(&world.try_link("")).await;
    for part in [
        "Wiki does not open for you yet",
        "longer than an app takes",
        "hallkeep explain --person",
        "group-6000",
    ] {
        assert!(tried.body.contains(part), "{part}");
    }
    // Asked before anybody tried it, without a trace.
    let before = world.traces().await;
    let asked = world.helper.explain(ROBIN);
    assert_eq!(world.traces().await, before);
    assert_eq!(
        (asked.code(), &asked.json["now"]["opens"]),
        ("told_too_much", &json!(false)),
        "{}",
        asked.said
    );
    asked.has(&["is longer than an app takes"]);
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    assert_eq!(page.status, 403, "{}", page.body);
    let reference = world.last("saml_answer_too_long").await;
    assert!(page.body.contains(&reference), "{}", page.body);
    let told = world.helper.explain(&reference);
    assert_eq!(told.json["mended"], false, "{}", told.said);
    assert_eq!((told.code(), told.who_mends()), ("told_too_much", "admin"));
    told.has(&[
        "longer than an app takes",
        "--attribute",
        "hallkeep saml change wiki",
    ]);
    says_nothing_of_oidc(&told);
    world
        .run("UPDATE saml_connections SET attributes = '{}', sources = '{}'")
        .await;
    let later = world.helper.explain(&reference);
    assert_eq!(later.json["mended"], true, "{}", later.said);
    assert_eq!(later.json["now"]["opens"], true, "{}", later.said);
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    world.wiki.answer(&page);
}

/// A signature that is none of the app's is mended with the certificate that the app has now, and what is said
/// to look at first shows which that is.
#[tokio::test]
async fn another_certificate_is_given_with_the_command_that_is_printed() {
    let mut world = World::new().await;
    world.checks(true).await;
    // People are sent to it with the old one, which is said beside it.
    let good = world.key.signs(&world.to_be_signed(), RSA_SHA256);
    let page = world.browser.get(&good).await;
    world.wiki.answer(&page);
    let new = Key::new();
    let signed = new.signs(&world.to_be_signed(), RSA_SHA256);
    assert_eq!(world.browser.get(&signed).await.status, 400);
    let reference = world.last("app_request_refused").await;
    let told = world.helper.explain(&reference);
    assert_eq!(told.json["saml"], "wrong_signature");
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wiki-new-certificate.pem");
    let pem = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        STANDARD.encode(&new.certificate)
    );
    std::fs::write(&file, pem).unwrap();
    let line = "hallkeep saml change wiki --certificate FILE";
    told.has(&[
        &format!("\"{line}\""),
        "takes the place of all",
        "People are sent to Wiki with an answer as it is set now, last at",
    ]);
    let line = line.replace("FILE", &format!("'{}'", file.display()));
    world.helper.good(&line);
    std::fs::remove_file(&file).unwrap();
    let signed = new.signs(&world.to_be_signed(), RSA_SHA256);
    let page = world.browser.get(&signed).await;
    world.wiki.answer(&page);
}

/// Refusal R17. What a stranger's page asks for in the name of an app is no reason to make it less strict, or
/// to answer it anywhere else, while people are sent to it as it is set. By reference and by person alike.
#[tokio::test]
async fn nothing_is_to_be_changed_about_an_app_that_was_answered_as_it_is_set() {
    let mut world = World::with(|connection| {
        connection.addresses[0].address = "https://wiki.example.com/acs".to_owned();
    })
    .await;
    world.wiki.address = "https://wiki.example.com/acs".to_owned();
    let evil = world
        .wiki
        .asking(&answer_to("https://wiki.example.com/~evil/acs"), "");
    for fault in [
        SamlFault::NotSigned,
        SamlFault::SignedInside,
        SamlFault::Address,
        SamlFault::EmailNames,
        SamlFault::OtherNames,
        SamlFault::NameMeantFor,
        SamlFault::WayNotThere,
    ] {
        println!("== {fault:?}");
        world.checks(false).await;
        world.is_set_anew().await;
        let asks = async |world: &mut World| {
            if fault == SamlFault::Address {
                world.browser.get(&evil).await;
            } else {
                world.does(fault).await;
            }
            world.last("app_request_refused").await
        };
        let changes = |told: &Told| {
            let words = [
                "--checks-requests",
                "--answers-anyway",
                "--name-",
                "--address 0",
            ];
            !told.commands().is_empty() || words.iter().any(|one| told.said.contains(one))
        };
        // Never answered as it is set: as before, with its warnings.
        let first = asks(&mut world).await;
        for asked in [first.as_str(), ROBIN] {
            let told = world.helper.explain(asked);
            assert!(changes(&told), "{}", told.said);
        }
        let is_checked = matches!(fault, SamlFault::NotSigned | SamlFault::SignedInside);
        world.checks(is_checked).await;
        let good = world.key.signs(&world.to_be_signed(), RSA_SHA256);
        let page = world.browser.get(&good).await;
        world.wiki.answer(&page);
        let again = asks(&mut world).await;
        for asked in [first.as_str(), again.as_str(), ROBIN] {
            let told = world.helper.explain(asked);
            assert!(!changes(&told), "{}", told.said);
            told.has(&[
                "People are sent to Wiki with an answer as it is set now, last at",
                "A link on any page can ask for this in the name of Wiki",
                "If it happens each time somebody begins in Wiki itself, the two are set up differently",
            ]);
            if fault == SamlFault::Address {
                // Whoever did change it there finds how.
                told.has(&[
                    "ACS URL",
                    "whoever wrote the request may not have been Wiki",
                    "together with every one that is there now",
                ]);
            }
        }
    }
    // Set in another way since, nobody was sent to it so.
    world
        .helper
        .good("hallkeep saml change wiki --signed answer");
    world.browser.get(&evil).await;
    let told = world.helper.explain(ROBIN);
    told.has(&[
        "--address 0=https://wiki.example.com/acs --address 'https://wiki.example.com/~evil/acs'",
    ]);
    // What anybody is called or shown as is no such change.
    world.browser.get(&world.wiki.asking("", "")).await;
    world
        .helper
        .good("hallkeep app change wiki --title 'Our wiki'");
    world.browser.get(&evil).await;
    assert_eq!(world.helper.explain(ROBIN).commands(), [""; 0]);
    // Nor does it come back when the log is gone and they have signed out, one after the other.
    world
        .run("SET session_replication_role = replica; DELETE FROM audit_log WHERE kind = 'app_opened'")
        .await;
    let told = world.helper.explain(ROBIN);
    assert_eq!(told.commands(), [""; 0], "{}", told.said);
    told.has(&["with an answer as it is set now, and the address"]);
    world
        .run("SET session_replication_role = replica; UPDATE app_sessions SET ended_at = now()")
        .await;
    let told = world.helper.explain(ROBIN);
    assert_eq!(told.commands(), [""; 0], "{}", told.said);
}

/// Whoever goes over to another key reads which apps let nobody in without its certificate, before and after.
#[tokio::test]
async fn going_over_to_another_key_names_the_apps_that_need_it() {
    let mut world = World::new().await;
    let needs = "UPDATE organizations SET agents_need_approval = true";
    world.run(needs).await;
    let both = world.helper.good("hallkeep saml new-key --json");
    let both: Value = serde_json::from_str(&both).unwrap();
    let next = both["keys"][1]["id"].as_str().unwrap();
    let over = format!("hallkeep saml sign-with {next}");
    let (good, said) = world.helper.types(&over);
    assert!(
        !good && said.contains("The apps that need it: \"Wiki\" (wiki)."),
        "{said}"
    );

    let at = format!("/api/v1/organizations/{}/saml", world.wiki.organization);
    let sign = format!("{at}/keys/{next}/sign");
    let done = world.browser.post(&sign, &json!({})).await;
    assert_eq!(done.status, 200, "{}", done.body);
    let note = &done.json()["notes"][0];
    assert_eq!(note["code"], "saml_apps_need_certificate");
    assert!(
        note["detail"].as_str().unwrap().contains("Wiki (wiki)"),
        "{note}"
    );
    // It is said to whoever did it, and is nothing that is wrong.
    assert_eq!(world.browser.get(&at).await.json()["notes"], json!([]));
    let said = world.helper.good("hallkeep saml sign-with --help");
    assert!(
        said.contains("Each app has to have its certificate"),
        "{said}"
    );
    // As a person reads it.
    world
        .run("UPDATE organizations SET agents_need_approval = false")
        .await;
    let back = both["keys"][0]["id"].as_str().unwrap();
    let said = world
        .helper
        .good(&format!("hallkeep saml sign-with {back}"));
    assert!(said.contains("Wiki (wiki)"), "{said}");
}

/// An app that so far was opened from Hallkeep's own page alone, as while it is being set up: its own requests were
/// never right, and it is told what differs, without a command (refusal R17).
#[tokio::test]
async fn an_app_that_was_opened_from_here_alone_is_told_what_differs() {
    let mut world = World::new().await;
    for (fault, both) in [
        (
            SamlFault::EmailNames,
            [
                "In Wiki, have it ask for persistent (NameIDFormat)",
                "or have Hallkeep call people there by their address, as emailAddress",
            ],
        ),
        (
            SamlFault::PersistentNames,
            [
                "In Wiki, have it ask for emailAddress (NameIDFormat)",
                "or have Hallkeep call people there by their permanent id, as persistent",
            ],
        ),
        (
            SamlFault::NotSigned,
            [
                "Hallkeep is set to take only what Wiki signed",
                "Only if Wiki has no such setting, have Hallkeep check no more",
            ],
        ),
        (
            SamlFault::Address,
            ["its own settings show where", "Then send it among"],
        ),
    ] {
        println!("== {fault:?}");
        world.checks(false).await;
        world.is_set_for(fault).await;
        if fault == SamlFault::NotSigned {
            world.checks(true).await;
        }
        world.run(IS_THEIRS).await;
        world.is_set_anew().await;
        let path = format!("{}/open/{}", world.wiki.path(), world.wiki.saml.app.id);
        let page = world.browser.get(&path).await;
        world.wiki.answer(&page);
        world.does(fault).await;
        let told = world
            .helper
            .explain(&world.last("app_request_refused").await);
        assert_eq!(told.commands(), [""; 0], "{}", told.said);
        assert!(!told.said.contains("nothing to change"), "{}", told.said);
        told.has(&both);
        told.has(&["If it happens each time somebody begins in Wiki itself"]);
    }
}

/// What a name is made of stays as it is where only its kind is another one than the app asks for.
#[tokio::test]
async fn only_the_kind_of_a_name_is_changed_where_that_is_enough() {
    let mut world = World::new().await;
    for (from, format, fault, line) in [
        (
            "address",
            "persistent",
            SamlFault::EmailNames,
            "hallkeep saml change wiki --name-format email",
        ),
        (
            "permanent_id",
            "email",
            SamlFault::PersistentNames,
            "hallkeep saml change wiki --name-format persistent",
        ),
    ] {
        world.names(from, format).await;
        world.is_set_anew().await;
        world.does(fault).await;
        let told = world
            .helper
            .explain(&world.last("app_request_refused").await);
        told.has(&[&format!("\"{line}\"")]);
        assert!(!told.said.contains("--name-from"), "{}", told.said);
        world.helper.good(line);
        let page = world.does(fault).await;
        world.wiki.answer(&page);
    }
}

/// Refusal R17. That another organization says yes to an offer of the app changes nothing of how it is connected, so
/// it is no reason to change something for a stranger's link.
#[tokio::test]
async fn an_app_that_is_opened_to_another_organization_was_answered_all_the_same() {
    let mut world = World::with(|connection| {
        connection.addresses[0].address = "https://wiki.example.com/acs".to_owned();
    })
    .await;
    world.wiki.address = "https://wiki.example.com/acs".to_owned();
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    world.wiki.answer(&page);
    let south = OrganizationId::new();
    world
        .run(&format!(
            "INSERT INTO organizations (id, name, title) VALUES ('{south}', 'south', 'Southwind');
            INSERT INTO roles (id, organization_id, key, title)
                SELECT gen_random_uuid(), '{south}', key, title FROM roles WHERE app_id IS NULL"
        ))
        .await;
    // As it is written when a person there says yes to the offer.
    world
        .run(&format!(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT organization_id, id, '{south}' FROM apps"
        ))
        .await;

    // Robin follows a link that anybody can write.
    let evil = answer_to("https://wiki.example.com/~evil/acs");
    let evil = world.wiki.asking(&evil, "");
    assert_eq!(world.browser.get(&evil).await.status, 400);
    let told = world.helper.explain(ROBIN);
    for line in told.commands() {
        world.helper.good(line);
    }
    let page = world.browser.get(&evil).await;
    assert!(
        !page.body.contains("SAMLResponse"),
        "answered at ~evil after {:?}",
        told.commands()
    );
    assert_eq!(told.commands(), [""; 0], "{}", told.said);
}

/// An id that somebody has at another account of a service is given with a word of what becomes of it there, which the
/// refusal names as the command takes it.
#[tokio::test]
async fn an_id_that_somebody_has_at_another_account_is_given_with_a_flag() {
    let world = World::with(by_address).await;
    let _kim = world.colleague().await;
    for name in ["One", "Two"] {
        connect(&world.server, name, |is| {
            is.id = "https://notes.example.com".to_owned();
            is.addresses[0].address = format!("https://notes.example.com/{name}");
        })
        .await;
    }
    // A person said that they are two accounts.
    let apart = "SET session_replication_role = replica;
        INSERT INTO saml_other_accounts (organization_id, entity_id, app_id, other_app_id)
        SELECT one.organization_id, 'https://notes.example.com', two.id, one.id
        FROM apps one, apps two WHERE one.name = 'one' AND two.name = 'two'";
    world.run(apart).await;
    let first = "hallkeep saml give-id one --person kim@example.com --id-there boss";
    let (good, said) = world.helper.types(first);
    assert!(good, "{said}");
    let id = "SELECT id::text FROM memberships WHERE name = 'Kim Aziz'";
    let id = world.server.database.value(id).await;
    let give =
        format!("hallkeep saml give-id two --person robin@example.com --id-there boss --was {id}");
    let (good, said) = world.helper.types(&give);
    assert!(!good, "{said}");
    for words in [
        "\"Kim Aziz\" is also called \"boss\" at \"One\", which has the same id.",
        "--at-other-accounts kept when both are to have it",
        "--at-other-accounts given_up when it is to be theirs no more",
    ] {
        assert!(said.contains(words), "{said}");
    }
    assert!(!said.contains("this id belonged"), "{said}");
    let (good, said) = world
        .helper
        .types(&format!("{give} --at-other-accounts kept"));
    // An agent waits for a person, who reads what becomes of it there.
    assert!(!good && said.contains("They keep it there."), "{said}");
}
