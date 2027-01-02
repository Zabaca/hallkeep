//! Logins by SAML that are tried (ticket 45, part e; refusal R68), through the pages and the database that Hallkeep
//! has. The other server is made up here: it writes its answers as text and signs them with `aws-lc-rs` itself, so
//! that nothing of what checks an answer has made it. What an answer can have wrong in itself is tried in the crate
//! that reads it; here it is what becomes of one that is posted.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use axum::body::{Body, to_bytes};
use axum::http::Request;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hallkeep_core::{
    CameFrom, ConnectedFrom, NewOutsideLogin, Organizations, OutsideKind, OutsideLoginChange,
    OutsideLoginId, OutsideLoginSettings, OutsideLogins, SamlSetup, TheirCertificate, TheirSaml,
    TheirSamlChange,
};
use hallkeep_keys::{RandomToken, Sealed, TokenKind, outside_begun_place};
use hyper::service::Service;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tokio::task::JoinSet;
use url::{Url, form_urlencoded};

use crate::outside_try::{All, Browser, ISSUER, Log, Page, cookie, leads_nowhere};

pub const THEM: &str = "https://sso.northwind.example/metadata";
pub const SIGN_IN: &str = "https://sso.northwind.example/sign-in?of=people";
const PERSISTENT: &str = "urn:oasis:names:tc:SAML:2.0:nameid-format:persistent";
pub const OVER: &str = "This sign-in is over";
pub const ELSEWHERE: &str = "begun in another browser";

/// The other server's key, with the certificate that an admin has of it.
pub struct Key {
    pair: EcdsaKeyPair,
    made: rcgen::KeyPair,
    pub certificate: TheirCertificate,
}

pub fn key(all: &All) -> Key {
    let made = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let pair = made.serialize_der();
    Key {
        pair: EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pair).unwrap(),
        certificate: certificate(all, &made),
        made,
    }
}

impl Key {
    /// Another certificate with this key.
    pub fn again(&self, all: &All) -> TheirCertificate {
        certificate(all, &self.made)
    }
}

fn certificate(all: &All, key: &rcgen::KeyPair) -> TheirCertificate {
    let named = rcgen::CertificateParams::new(vec!["sso.northwind.example".to_owned()]).unwrap();
    let certificate = STANDARD.encode(named.self_signed(key).unwrap().der());
    let reads = hallkeep_saml_sign_in::Setup {
        ring: all.ring.clone(),
        reads: crate::outgoing::outgoing(""),
    };
    reads.their_certificate(&certificate).unwrap()
}

/// What the form on a page of ours sends as it is.
fn button(page: &Page) -> String {
    let fields = page.body.split("<input type=\"hidden\" name=\"").skip(1);
    let fields = fields.map(|field| {
        let (name, value) = field.split_once("\" value=\"").unwrap();
        format!("{name}={}", value.split('"').next().unwrap())
    });
    fields.collect::<Vec<_>>().join("&")
}

/// What an answer says. The parts are text, so that a test puts there what it wants.
#[derive(Clone)]
pub struct Says {
    pub assertion: String,
    pub asked: String,
    pub them: String,
    pub us: String,
    pub back_to: String,
    pub name: String,
    pub issued: OffsetDateTime,
    /// When they say that whoever it is signed in there. None says when the answer was made.
    pub signed_in: Option<OffsetDateTime>,
}

fn at(time: OffsetDateTime) -> String {
    let time = time.replace_nanosecond(0).unwrap();
    time.format(&Rfc3339).unwrap()
}

impl Says {
    fn text(&self, signature: &str) -> String {
        let Self {
            assertion,
            asked,
            them,
            us,
            back_to,
            name,
            issued,
            signed_in,
        } = self;
        let signed_in = at(signed_in.unwrap_or(*issued));
        let (issued, until) = (at(*issued), at(*issued + Duration::minutes(4)));
        format!(
            r#"<saml:Assertion xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="{assertion}" IssueInstant="{issued}" Version="2.0"><saml:Issuer>{them}</saml:Issuer>{signature}<saml:Subject>{name}<saml:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer"><saml:SubjectConfirmationData InResponseTo="{asked}" NotOnOrAfter="{until}" Recipient="{back_to}"></saml:SubjectConfirmationData></saml:SubjectConfirmation></saml:Subject><saml:Conditions><saml:AudienceRestriction><saml:Audience>{us}</saml:Audience></saml:AudienceRestriction></saml:Conditions><saml:AuthnStatement AuthnInstant="{signed_in}"><saml:AuthnContext><saml:AuthnContextClassRef>urn:oasis:names:tc:SAML:2.0:ac:classes:Password</saml:AuthnContextClassRef></saml:AuthnContext></saml:AuthnStatement><saml:AttributeStatement><saml:Attribute Name="mail"><saml:AttributeValue>robin@northwind.example</saml:AttributeValue></saml:Attribute><saml:Attribute Name="cn"><saml:AttributeValue>Robin &lt;Vega&gt;</saml:AttributeValue></saml:Attribute></saml:AttributeStatement></saml:Assertion>"#
        )
    }

    /// The field of the form, signed with this key.
    pub fn signed(&self, key: &Key) -> String {
        const EXCLUSIVE: &str = "http://www.w3.org/2001/10/xml-exc-c14n#";
        const DS: &str = "http://www.w3.org/2000/09/xmldsig#";
        let hashed = STANDARD.encode(digest(&SHA256, self.text("").as_bytes()));
        let info = |declares: &str| {
            format!(
                r##"<ds:SignedInfo{declares}><ds:CanonicalizationMethod Algorithm="{EXCLUSIVE}"></ds:CanonicalizationMethod><ds:SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256"></ds:SignatureMethod><ds:Reference URI="#{}"><ds:Transforms><ds:Transform Algorithm="{DS}enveloped-signature"></ds:Transform><ds:Transform Algorithm="{EXCLUSIVE}"></ds:Transform></ds:Transforms><ds:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"></ds:DigestMethod><ds:DigestValue>{hashed}</ds:DigestValue></ds:Reference></ds:SignedInfo>"##,
                self.assertion
            )
        };
        let over = info(&format!(r#" xmlns:ds="{DS}""#));
        let value = key
            .pair
            .sign(&SystemRandom::new(), over.as_bytes())
            .unwrap();
        let value = STANDARD.encode(value);
        let assertion = self.text(&format!(
            r#"<ds:Signature xmlns:ds="{DS}">{}<ds:SignatureValue>{value}</ds:SignatureValue></ds:Signature>"#,
            info("")
        ));
        let Self {
            asked,
            them,
            back_to,
            issued,
            ..
        } = self;
        let issued = at(*issued);
        STANDARD.encode(format!(
            r#"<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" Destination="{back_to}" ID="_response" InResponseTo="{asked}" IssueInstant="{issued}" Version="2.0"><saml:Issuer>{them}</saml:Issuer><samlp:Status><samlp:StatusCode Value="urn:oasis:names:tc:SAML:2.0:status:Success"/></samlp:Status>{assertion}</samlp:Response>"#
        ))
    }
}

pub fn form(answer: &str) -> String {
    form_urlencoded::Serializer::new(String::new())
        .append_pair("SAMLResponse", answer)
        .append_pair("RelayState", "theirs")
        .finish()
}

fn answers_at(login: OutsideLoginId) -> String {
    format!("/outside/saml/{login}/answer")
}

pub struct Saml {
    pub all: All,
    pub key: Key,
    /// Another of the login's, which the server does not use.
    pub unused: Key,
    pub login: OutsideLoginSettings,
}

impl Saml {
    pub async fn start() -> Self {
        let all = All::start().await;
        let (key, unused) = (key(&all), key(&all));
        let both = vec![key.certificate.clone(), unused.certificate.clone()];
        let login = add(&all, THEM, both).await;
        Self {
            all,
            key,
            unused,
            login,
        }
    }

    pub fn page(&self) -> String {
        self.all.page_of(&self.all.fixture.a, self.login.id)
    }

    /// Goes there from the page of the login, and gives the id of the request that the browser was sent off with.
    pub async fn goes(&self, browser: &Browser) -> String {
        let page = self.all.asks(browser, &self.page(), None).await;
        assert_eq!(page.status, 200, "{}", page.body);
        let pressed = Some(button(&page));
        let page = self.all.asks(browser, &self.page(), pressed).await;
        assert_eq!(page.status, 200, "{}", page.body);
        let (_, to) = page.body.split_once("content=\"0;url=").unwrap();
        let to = to.split('"').next().unwrap().replace("&#38;", "&");
        self.request_in(&to).0
    }

    /// The id of the request that a browser is sent off with, and the request.
    pub fn request_in(&self, to: &str) -> (String, String) {
        assert!(to.starts_with(SIGN_IN), "{to}");
        let to = Url::parse(to).unwrap();
        let (_, request) = to
            .query_pairs()
            .find(|(name, _)| name == "SAMLRequest")
            .unwrap();
        let request = STANDARD.decode(request.as_bytes()).unwrap();
        let mut read = String::new();
        let mut request = flate2::read::DeflateDecoder::new(request.as_slice());
        request.read_to_string(&mut read).unwrap();
        for ours in [self.us(), format!("{ISSUER}{}", answers_at(self.login.id))] {
            assert!(read.contains(&ours), "{ours}: {read}");
        }
        let (_, id) = read.split_once(" ID=\"").unwrap();
        let id = id.split('"').next().unwrap().to_owned();
        (id, read)
    }

    fn us(&self) -> String {
        format!("{ISSUER}/outside/saml/{}", self.login.id)
    }

    /// What an honest server says to this request.
    pub fn says(&self, asked: &str) -> Says {
        Says {
            // One of its own each time.
            assertion: format!("_of{asked}"),
            asked: asked.to_owned(),
            them: THEM.to_owned(),
            us: self.us(),
            back_to: format!("{ISSUER}{}", answers_at(self.login.id)),
            name: format!(r#"<saml:NameID Format="{PERSISTENT}">Robin-0042</saml:NameID>"#),
            issued: OffsetDateTime::now_utc() - Duration::seconds(1),
            signed_in: None,
        }
    }

    pub async fn posts(&self, form: String) -> Page {
        self.posts_at(&answers_at(self.login.id), form).await
    }

    /// As a page of another site makes a browser post it, which shows no cookie then.
    async fn posts_at(&self, path: &str, form: String) -> Page {
        let from = CameFrom([192, 0, 2, 1].into());
        let asked = Request::builder()
            .method("POST")
            .uri(path)
            .extension(from)
            .extension(ConnectedFrom(from.0))
            .header("origin", "https://sso.northwind.example")
            .header("sec-fetch-site", "cross-site")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(Body::from(form));
        let page = self.all.routes.call(asked.unwrap()).await.unwrap();
        let (parts, body) = page.into_parts();
        let body = to_bytes(body, usize::MAX).await.unwrap();
        // A new one would take the place of the one that the try waits for.
        assert!(
            !parts.headers.contains_key("set-cookie"),
            "{:?}",
            parts.headers
        );
        Page {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: String::from_utf8(body.to_vec()).unwrap(),
        }
    }

    /// Where the browser is sent on to with an answer that holds.
    pub async fn posted(&self, says: &Says) -> String {
        self.posted_by(says, &self.key).await
    }

    pub async fn posted_by(&self, says: &Says, key: &Key) -> String {
        let to = sent_to(&self.posts(form(&says.signed(key))).await);
        assert!(to.starts_with("/outside/answer/hk_code_"), "{to}");
        to
    }

    /// Why nothing came of it, as the address says it.
    pub async fn refused(&self, form: String) -> String {
        self.why(&self.refusal(form).await)
    }

    /// Where the browser is sent on to with an answer that is refused.
    pub async fn refusal(&self, form: String) -> String {
        sent_to(&self.posts(form).await)
    }

    /// The reason that is sealed in that address, or `over` where there is none.
    pub fn why(&self, to: &str) -> String {
        let Some((path, why)) = to.split_once("?why=") else {
            assert!(to.ends_with("/no"), "{to}");
            return "over".to_owned();
        };
        let login = path.split('/').nth(3).unwrap().parse().unwrap();
        let sealed = URL_SAFE_NO_PAD.decode(why).unwrap();
        let place = outside_begun_place(login, uuid::Uuid::nil());
        let opened = self.all.ring.open(&place, &Sealed::from_bytes(sealed));
        let refused: serde_json::Value = serde_json::from_slice(opened.unwrap().expose()).unwrap();
        refused["fault"].as_str().unwrap().to_owned()
    }

    async fn is_tried(&self) -> bool {
        let tried = format!(
            "SELECT tried_at IS NOT NULL FROM outside_logins WHERE id = '{}'",
            self.login.id
        );
        self.all.fixture.database.value(tried).await == "true"
    }

    /// Nothing came of it, and this is what they read.
    async fn comes_to_nothing(&self, page: &Page, status: u16, says: &str) {
        assert_eq!(page.status, status, "{says}: {}", page.body);
        assert!(page.body.contains(says), "{says}: {}", page.body);
        assert!(!page.body.contains("Robin"), "{says}: {}", page.body);
        assert!(!self.is_tried().await, "{says}");
        leads_nowhere(page);
    }

    /// Whoever set off has their honest answer taken, whatever was done before.
    async fn is_taken(&self, browser: &Browser, asked: &str) {
        let to = self.posted(&self.says(asked)).await;
        let page = self.all.asks(browser, &to, None).await;
        assert_eq!(page.status, 200, "{}", page.body);
        assert!(page.body.contains("Northwind works"), "{}", page.body);
    }

    pub async fn waiting(&self) -> String {
        let all = "SELECT coalesce(string_agg(concat_ws(' ', id, what, md5(sealed), expires_at), '|' ORDER BY id), '')
            FROM outside_begun WHERE by_saml";
        self.all.fixture.database.value(all).await
    }
}

pub async fn add(
    all: &All,
    them: &str,
    certificates: Vec<TheirCertificate>,
) -> OutsideLoginSettings {
    let new = NewOutsideLogin {
        id: OutsideLoginId::new(),
        kind: OutsideKind::Saml(TheirSaml::default()),
        set: OutsideLoginChange {
            title: Some("Northwind".to_owned()),
            saml: TheirSamlChange {
                issuer: Some(them.to_owned()),
                sign_in: Some(SIGN_IN.to_owned()),
                certificates: Some(certificates),
                address_in: Some(Some("mail".to_owned())),
                name_in: Some(Some("cn".to_owned())),
                ..TheirSamlChange::default()
            },
            ..OutsideLoginChange::default()
        },
    };
    let now = OffsetDateTime::now_utc();
    let made = all
        .fixture
        .store
        .add_outside_login(&all.by, &new, None, now);
    made.await.unwrap().into_inner()
}

pub fn sent_to(page: &Page) -> String {
    assert_eq!(page.status, 303, "{}", page.body);
    let to = page.headers["location"].to_str().unwrap();
    to.strip_prefix(ISSUER).unwrap().to_owned()
}

/// Refusals R60 and R68: whoever comes back from a try is shown who came and what signed it. No session is begun,
/// nobody is connected and nobody joins.
#[tokio::test]
async fn a_try_by_saml_shows_who_came_and_gives_nothing() {
    let saml = Saml::start().await;
    let all = &saml.all;
    let admin = all.admin().await;
    all.asks(&admin, &saml.page(), None).await;
    let before = all.rows().await;
    let asked = saml.goes(&admin).await;
    let to = saml.posted(&saml.says(&asked)).await;
    let page = all.asks(&admin, &to, None).await;
    assert_eq!(page.status, 200, "{}", page.body);
    leads_nowhere(&page);
    let shown = |key: &Key| hallkeep_core::shown_fingerprint(&key.certificate.fingerprint);
    for told in [
        "Northwind works",
        "Robin &#60;Vega&#62;",
        "robin@northwind.example",
        "Robin-0042",
        PERSISTENT,
        "Nobody yet.",
        "Nobody was signed in, connected or let in by it.",
        &format!(
            "This one</dt><dd><code>{}</code><br>Its last day is <time",
            shown(&saml.key)
        ),
        &format!(
            "This one did not</dt><dd><code>{}</code><br>It has never signed anything.",
            shown(&saml.unused)
        ),
    ] {
        assert!(page.body.contains(told), "{told}: {}", page.body);
    }
    // SAML has no word for whether an address is verified.
    assert!(!page.body.contains("verified"), "{}", page.body);
    assert!(
        !page.body.contains("by their email address"),
        "{}",
        page.body
    );
    let after = all.rows().await;
    let differ = after
        .iter()
        .filter(|(table, rows)| before[*table] != **rows);
    let differ: BTreeSet<_> = differ.map(|(table, _)| table.as_str()).collect();
    let expected = BTreeSet::from([
        "audit_log",
        "audit_log_about",
        "outside_certificates",
        "outside_logins",
        "saml_seen",
        "tries",
    ]);
    assert_eq!(differ, expected);
    let of_login = format!(
        "SELECT concat(tried_at IS NOT NULL, disabled_at IS NOT NULL, version = {}) FROM outside_logins WHERE id = '{}'",
        saml.login.version, saml.login.id
    );
    assert_eq!(all.fixture.database.value(of_login).await, "ttt");

    let next = "An owner who has tried it last can turn it on";
    assert!(page.body.contains(next), "{}", page.body);

    let known = format!(
        "SELECT tried_name_is_address FROM outside_logins WHERE id = '{}'",
        saml.login.id
    );
    let is_address = async || all.fixture.database.value(known.clone()).await;
    assert_eq!(is_address().await, "false");
    // Whoever is known by an address is somebody else one day.
    for name in [
        "<saml:NameID>robin@northwind.example</saml:NameID>",
        r#"<saml:NameID Format="urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress">robin</saml:NameID>"#,
    ] {
        let asked = saml.goes(&admin).await;
        let says = Says {
            name: name.to_owned(),
            ..saml.says(&asked)
        };
        let page = all.asks(&admin, &saml.posted(&says).await, None).await;
        assert!(
            page.body
                .contains("tells people apart by their email address"),
            "{name}: {}",
            page.body
        );
        // Whoever turns it on is told.
        assert_eq!(is_address().await, "true");
    }
}

/// Changes the login as an owner at the machine does.
async fn changes(saml: &Saml, change: TheirSamlChange) {
    let change = OutsideLoginChange {
        saml: change,
        ..OutsideLoginChange::default()
    };
    let store = &saml.all.fixture.store;
    let changed = store.change_outside_login(&saml.all.by, saml.login.id, None, &change);
    changed.await.unwrap();
}

/// Refusal R69: an admin who put a false certificate there can sign a try with it. The page that an owner reads after
/// theirs names it all the same, with whose try that was. One with the key of the server's own says so, since whoever
/// takes the one away takes the other.
#[tokio::test]
async fn the_page_after_a_try_names_every_certificate_that_did_not_sign_it() {
    let saml = Saml::start().await;
    let all = &saml.all;
    let a = &all.fixture.a;
    let again = saml.key.again(all);
    let certificates = [&saml.key.certificate, &saml.unused.certificate, &again];
    let certificates = TheirSamlChange {
        certificates: Some(certificates.map(Clone::clone).to_vec()),
        ..TheirSamlChange::default()
    };
    changes(&saml, certificates).await;
    let owner = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{}', '{}')",
        a.organization, a.member.membership, a.roles.owner
    );
    all.fixture.database.run(owner).await;
    let (admin, owner) = (all.admin().await, all.signed_in(a.member.session).await);
    let asked = saml.goes(&admin).await;
    let to = saml.posted_by(&saml.says(&asked), &saml.unused).await;
    let page = all.asks(&admin, &to, None).await;
    assert_eq!(page.status, 200, "{}", page.body);

    let asked = saml.goes(&owner).await;
    let to = saml.posted(&saml.says(&asked)).await;
    let page = all.asks(&owner, &to, None).await.body;
    let of = |start: &str, one: &TheirCertificate| {
        let shown = hallkeep_core::shown_fingerprint(&one.fingerprint);
        let start = format!("{start}</dt><dd><code>{shown}</code><br>");
        let found = page.split_once(&start);
        let (_, says) = found.unwrap_or_else(|| panic!("{start}: {page}"));
        says.split("<br>Its last day is <time")
            .next()
            .unwrap()
            .to_owned()
    };
    let who = format!(
        "SELECT name FROM memberships WHERE id = '{}'",
        a.admin.membership
    );
    let who = all.fixture.database.value(who).await;
    let theirs = of("This one did not", &saml.unused.certificate);
    assert!(
        theirs.starts_with("It last signed on ")
            && theirs.ends_with(&format!("when <bdi>{who}</bdi> tried the login.")),
        "{theirs}"
    );
    let same = of("This one has the same key as the one that signed", &again);
    assert_eq!(same, "It has never signed anything.");
    assert!(!page.contains("Its last day was"), "{page}");

    // Answers by one that is over are taken all the same, and then the page alone says that it is.
    let over = "SET session_replication_role = replica;
        UPDATE outside_certificates SET ends_at = '2026-03-04 05:06Z'";
    all.fixture.database.run(over).await;
    let asked = saml.goes(&owner).await;
    let to = saml.posted(&saml.says(&asked)).await;
    let page = all.asks(&owner, &to, None).await.body;
    let day = "Its last day was <time datetime=\"2026-03-04T05:06Z\">4 March 2026</time>.";
    let signed = format!("{day} Sign-ins go on all the same.");
    let others = format!("{day} Answers by it are still taken.");
    assert!(page.contains("Northwind works"), "{page}");
    let times = |what: &str| page.matches(what).count();
    assert_eq!((times(&signed), times(&others)), (1, 2), "{page}");
}

/// Refusal R69: whoever read where people sign in is sent nowhere else, though somebody changed it meanwhile.
#[tokio::test]
async fn an_address_that_changed_since_the_page_is_shown_before_anybody_goes_there() {
    let saml = Saml::start().await;
    let all = &saml.all;
    let admin = all.admin().await;
    let page = all.asks(&admin, &saml.page(), None).await;
    let elsewhere = TheirSamlChange {
        sign_in: Some("https://other.northwind.example/in".to_owned()),
        ..TheirSamlChange::default()
    };
    changes(&saml, elsewhere).await;
    let whole = button(&page);
    let without = whole.split('&').next().unwrap().to_owned();
    assert_ne!(whole, without);
    for form in [whole, without] {
        let page = all.asks(&admin, &saml.page(), Some(form)).await;
        assert_eq!(page.status, 200);
        let shown = "<b>other.northwind.example</b>";
        assert!(
            page.body.contains(shown) && !page.body.contains("0;url="),
            "{}",
            page.body
        );
    }
    assert_eq!(saml.waiting().await, "");
}

/// Refusal R68: anybody can post, and an answer that is refused changes nothing. Whoever waits still waits, and their
/// honest answer is taken after all of them.
#[tokio::test]
async fn no_refused_answer_changes_anything() {
    let saml = Saml::start().await;
    let all = &saml.all;
    let admin = all.admin().await;
    // Nothing is read while nobody waits, however long it is and whatever it says.
    assert_eq!(saml.refused("a".repeat(1024 * 1024)).await, "over");
    let other = add(
        all,
        "https://other.northwind.example",
        vec![saml.key.certificate.clone()],
    )
    .await
    .id;
    let (asked, waits) = (saml.goes(&admin).await, saml.waiting().await);
    assert_ne!(waits, "");
    let honest = saml.says(&asked);
    let (hour, stranger) = (Duration::HOUR, key(all));
    let ours = |login| {
        (
            format!("{ISSUER}/outside/saml/{login}"),
            format!("{ISSUER}{}", answers_at(login)),
        )
    };
    let (their_us, their_back_to) = ours(other);
    let before = all.rows().await;

    let mut wrong = vec![
        (honest.signed(&stranger), "not_signed"),
        (
            Says {
                us: their_us,
                ..honest.clone()
            }
            .signed(&saml.key),
            "for_another",
        ),
        (
            Says {
                back_to: their_back_to,
                ..honest.clone()
            }
            .signed(&saml.key),
            "another_address",
        ),
        (
            Says {
                them: "https://other.northwind.example".to_owned(),
                ..honest.clone()
            }
            .signed(&saml.key),
            "another_issuer",
        ),
        (
            Says {
                asked: "_abcdefghijklmnopqrstuvwxyz0".to_owned(),
                ..honest.clone()
            }
            .signed(&saml.key),
            "over",
        ),
        (
            Says {
                asked: String::new(),
                ..honest.clone()
            }
            .signed(&saml.key),
            "another_request",
        ),
        (String::new(), "unreadable"),
        ("%%%".to_owned(), "unreadable"),
        (STANDARD.encode("<!DOCTYPE a []><a/>"), "doctype"),
        ("A".repeat(256 * 1024 + 4), "too_long"),
    ];
    for (issued, says) in [
        (honest.issued - hour, "too_old-"),
        (honest.issued + hour, "not_yet-"),
    ] {
        let says_when = Says {
            issued,
            ..honest.clone()
        }
        .signed(&saml.key);
        let told = saml.refused(form(&says_when)).await;
        let by = told
            .strip_prefix(says)
            .expect(&told)
            .parse::<u32>()
            .unwrap();
        assert!((60..3_600).contains(&by), "{told}");
        wrong.push((says_when, says));
    }
    for (answer, says) in wrong {
        let told = saml.refused(form(&answer)).await;
        assert!(told.starts_with(says), "{says}: {told}");
    }
    let hostile = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/saml/hostile/answers");
    let mut posted = 0;
    for file in std::fs::read_dir(hostile).unwrap() {
        let file = file.unwrap().path();
        if file.extension().is_some_and(|kind| kind == "xml") {
            let answer = STANDARD.encode(std::fs::read(&file).unwrap());
            assert_ne!(
                saml.refused(form(&answer)).await,
                "over",
                "{}",
                file.display()
            );
            posted += 1;
        }
    }
    assert!(posted > 60, "{posted}");
    // No answer at all, or two: a program that takes the first and one that takes the last would see another.
    let twice = format!("{0}&{0}", form(&honest.signed(&saml.key)));
    for nothing in [String::new(), "SAMLRequest=YQ==".to_owned(), twice] {
        assert_eq!(saml.posts(nothing).await.status, 400);
    }
    let long = saml.posts(form(&"A".repeat(400 * 1024))).await;
    assert_eq!(long.status, 413, "{}", long.body);
    // At another login, where nobody waits, and at none.
    for login in [other, OutsideLoginId::new()] {
        let page = saml
            .posts_at(&answers_at(login), form(&honest.signed(&saml.key)))
            .await;
        assert_eq!(saml.why(&sent_to(&page)), "over");
    }
    assert_eq!(
        saml.posts_at("/outside/saml/northwind/answer", String::new())
            .await
            .status,
        404
    );

    // Whoever opens the address by hand.
    let opened = all.asks(&admin, &answers_at(saml.login.id), None).await;
    assert_eq!(opened.status, 405, "{}", opened.body);

    assert_eq!(saml.waiting().await, waits);
    let after = all.rows().await;
    let differ = after
        .iter()
        .filter(|(table, rows)| before[*table] != **rows);
    // That somebody tried counts for their network.
    assert_eq!(
        differ.map(|(table, _)| table.as_str()).collect::<Vec<_>>(),
        ["tries"]
    );
    saml.is_taken(&admin, &asked).await;
}

/// Refusal R68: an answer that holds is worth nothing in another browser, and nothing is ended by whoever tries it
/// there. The one who set off has it once.
#[tokio::test]
async fn an_answer_counts_once_and_only_for_whoever_set_off() {
    let saml = Arc::new(Saml::start().await);
    let all = &saml.all;
    let admin = all.admin().await;
    let (a, b) = (&all.fixture.a, &all.fixture.b);
    let member = all.signed_in(a.member.session).await.session;
    let of_b = all.signed_in(b.admin.session).await.session;
    let as_somebody = |session| Browser {
        session,
        ..admin.clone()
    };
    let another_browser = Browser {
        known_by: cookie(TokenKind::Browser).0,
        ..admin.clone()
    };
    let no_cookie = Browser {
        known_by: "a=b".to_owned(),
        session: None,
    };

    let asked = saml.goes(&admin).await;
    let to = saml.posted(&saml.says(&asked)).await;
    let waits = saml.waiting().await;
    for (who, says) in [
        (another_browser, ELSEWHERE),
        (no_cookie, ELSEWHERE),
        (as_somebody(None), OVER),
        (as_somebody(member), ELSEWHERE),
        (as_somebody(of_b), ELSEWHERE),
    ] {
        let page = all.asks(&who, &to, None).await;
        saml.comes_to_nothing(&page, 400, says).await;
        assert!(!page.body.contains("Northwind"), "{}", page.body);
        assert_eq!(saml.waiting().await, waits, "{says}");
    }
    let made_up = RandomToken::new(TokenKind::Code).unwrap();
    for nothing in ["a", made_up.expose(), &asked] {
        let page = all
            .asks(&admin, &format!("/outside/answer/{nothing}"), None)
            .await;
        saml.comes_to_nothing(&page, 400, OVER).await;
    }

    // Whoever loads their page there again has the later one.
    let later = saml.posted(&saml.says(&asked)).await;
    let page = all.asks(&admin, &to, None).await;
    saml.comes_to_nothing(&page, 400, OVER).await;
    let mut at_once = JoinSet::new();
    for _ in 0..20 {
        let (saml, admin, later) = (saml.clone(), admin.clone(), later.clone());
        at_once.spawn(async move { saml.all.asks(&admin, &later, None).await.status });
    }
    let told = at_once.join_all().await;
    assert_eq!(
        told.iter().filter(|status| **status == 200).count(),
        1,
        "{told:?}"
    );
    assert!(
        told.iter().all(|status| [200, 400, 503].contains(status)),
        "{told:?}"
    );
    assert_eq!(all.asks(&admin, &later, None).await.status, 400);
    // The same answer, posted once more: nobody waits for it.
    assert_eq!(
        saml.refused(form(&saml.says(&asked).signed(&saml.key)))
            .await,
        "over"
    );

    // Two tabs: each has its own, in whatever order they come back.
    let (first, second) = (saml.goes(&admin).await, saml.goes(&admin).await);
    saml.is_taken(&admin, &second).await;
    saml.is_taken(&admin, &first).await;

    // One assertion for two requests, which no honest server makes.
    let (first, second) = (saml.goes(&admin).await, saml.goes(&admin).await);
    saml.is_taken(&admin, &first).await;
    let again = Says {
        assertion: saml.says(&first).assertion,
        ..saml.says(&second)
    };
    let page = all.asks(&admin, &saml.posted(&again).await, None).await;
    assert_eq!(page.status, 400, "{}", page.body);
    assert!(page.body.contains(OVER), "{}", page.body);
}

/// Fifty that come at one moment: each is told something, one of them is kept, and it is taken.
#[tokio::test]
async fn of_many_answers_at_once_one_is_kept() {
    let saml = Arc::new(Saml::start().await);
    let admin = saml.all.admin().await;
    let asked = saml.goes(&admin).await;
    let answer = form(&saml.says(&asked).signed(&saml.key));
    let mut at_once = JoinSet::new();
    for _ in 0..50 {
        let (saml, answer) = (saml.clone(), answer.clone());
        at_once.spawn(async move { saml.posts(answer).await });
    }
    let told = at_once.join_all().await;
    let to = told.iter().map(sent_to).filter(|to| !to.contains("/no"));
    let to: Vec<_> = to.collect();
    let mut taken = 0;
    for to in to {
        taken += usize::from(saml.all.asks(&admin, &to, None).await.status == 200);
    }
    assert_eq!(taken, 1);
}

/// Refusal R68: what was changed, taken away or took too long on the way counts for nothing, also when the answer held
/// as it was posted.
#[tokio::test]
async fn an_answer_counts_for_the_login_as_it_was() {
    let saml = Saml::start().await;
    let all = &saml.all;
    let (admin, store) = (all.admin().await, &all.fixture.store);
    let change = async |saml: TheirSamlChange| {
        let change = OutsideLoginChange {
            saml,
            ..OutsideLoginChange::default()
        };
        store
            .change_outside_login(&all.by, saml_id(all).await, None, &change)
            .await
            .unwrap();
    };
    async fn saml_id(all: &All) -> OutsideLoginId {
        let id = "SELECT id FROM outside_logins WHERE issuer = ";
        let id = all.fixture.database.value(format!("{id}'{THEM}'")).await;
        id.parse().unwrap()
    }
    let certificates = |all: &[&Key]| TheirSamlChange {
        certificates: Some(all.iter().map(|key| key.certificate.clone()).collect()),
        ..TheirSamlChange::default()
    };

    // The certificate goes between the post and the page, and between the going and the post.
    let asked = saml.goes(&admin).await;
    let to = saml.posted(&saml.says(&asked)).await;
    change(certificates(&[&saml.unused])).await;
    saml.comes_to_nothing(&all.asks(&admin, &to, None).await, 400, OVER)
        .await;
    assert_eq!(
        saml.refused(form(&saml.says(&asked).signed(&saml.key)))
            .await,
        "not_signed"
    );
    change(certificates(&[&saml.key, &saml.unused])).await;

    let asked = saml.goes(&admin).await;
    let to = saml.posted(&saml.says(&asked)).await;
    let expired = "UPDATE outside_begun SET expires_at = now() - interval '1 minute' WHERE by_saml";
    all.fixture.database.run(expired).await;
    saml.comes_to_nothing(&all.asks(&admin, &to, None).await, 400, OVER)
        .await;
    assert_eq!(
        saml.refused(form(&saml.says(&asked).signed(&saml.key)))
            .await,
        "over"
    );

    // Whoever may change the organization no longer finds nothing here.
    let asked = saml.goes(&admin).await;
    let to = saml.posted(&saml.says(&asked)).await;
    let a = &all.fixture.a;
    let role = |role| {
        format!(
            "UPDATE membership_roles SET role_id = '{role}' WHERE membership_id = '{}'",
            a.admin.membership
        )
    };
    all.fixture.database.run(role(a.roles.auditor)).await;
    let page = all.asks(&admin, &to, None).await;
    saml.comes_to_nothing(
        &page,
        404,
        "There is no outside login here that you can try",
    )
    .await;
    all.fixture.database.run(role(a.roles.admin)).await;
    assert_eq!(all.asks(&admin, &to, None).await.status, 200);

    let asked = saml.goes(&admin).await;
    let to = saml.posted(&saml.says(&asked)).await;
    store
        .remove_outside_login(&all.by, saml.login.id, None)
        .await
        .unwrap();
    assert_eq!(all.asks(&admin, &to, None).await.status, 400);
    assert_eq!(
        saml.refused(form(&saml.says(&asked).signed(&saml.key)))
            .await,
        "over"
    );
}

/// Refusals R53 and R68.
#[tokio::test]
async fn nobody_comes_back_by_saml_to_an_organization_that_has_ended() {
    let saml = Saml::start().await;
    let all = &saml.all;
    let admin = all.admin().await;
    let asked = saml.goes(&admin).await;
    let to = saml.posted(&saml.says(&asked)).await;
    let name = "SELECT name FROM organizations WHERE id = ";
    let name = format!("{name}'{}'", all.fixture.a.organization);
    let name = all.fixture.database.value(name).await;
    all.fixture
        .store
        .end_organization(&all.by, &name)
        .await
        .unwrap();
    let page = all.asks(&admin, &to, None).await;
    saml.comes_to_nothing(
        &page,
        404,
        "There is no outside login here that you can try",
    )
    .await;
    assert_eq!(
        saml.refused(form(&saml.says(&asked).signed(&saml.key)))
            .await,
        "over"
    );
    assert_eq!(all.asks(&admin, &saml.page(), None).await.status, 404);
}

/// Refusal R68: anybody can post an answer that is refused, and lead an admin to the address that has the reason. It is
/// told in the browser that set off with the request, to whoever set off, and to nobody else.
#[tokio::test]
async fn why_an_answer_was_refused_is_told_to_whoever_set_off_alone() {
    let saml = Saml::start().await;
    let all = &saml.all;
    let admin = all.admin().await;
    let (a, member_of) = (&all.fixture.a, all.fixture.a.member.membership);
    // An owner, who may try it as well.
    let set = format!(
        "UPDATE membership_roles SET role_id = '{}' WHERE membership_id = '{member_of}'",
        a.roles.owner
    );
    all.fixture.database.run(set).await;
    let owner = all.signed_in(a.member.session).await;
    let of_b = all.signed_in(all.fixture.b.admin.session).await;
    let nobody = Browser {
        known_by: cookie(TokenKind::Browser).0,
        session: None,
    };
    let same_browser = Browser {
        session: owner.session.clone(),
        ..admin.clone()
    };

    let asked = saml.goes(&admin).await;
    let encrypted = |to: &str| {
        STANDARD.encode(format!(
r#"<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="_a"{to} IssueInstant="2027-01-10T12:00:00Z" Version="2.0"><saml:Issuer>{THEM}</saml:Issuer><samlp:Status><samlp:StatusCode Value="urn:oasis:names:tc:SAML:2.0:status:Success"/></samlp:Status><saml:EncryptedAssertion/></samlp:Response>"#
        ))
    };
    let own = format!(r#" InResponseTo="{asked}""#);
    let own = saml.refusal(form(&encrypted(&own))).await;
    assert_eq!(saml.why(&own), "encrypted");
    for (who, says) in [
        (&nobody, ELSEWHERE),
        (&owner, ELSEWHERE),
        (&of_b, ELSEWHERE),
        (&same_browser, ELSEWHERE),
    ] {
        let page = all.asks(who, &own, None).await;
        saml.comes_to_nothing(&page, 400, says).await;
        assert!(!page.body.contains("encrypted") && !page.body.contains("Northwind"));
    }
    let page = all.asks(&admin, &own, None).await;
    for told in [
        "Turn that off",
        "You can mend this",
        "Try it again",
        &saml.page(),
    ] {
        assert!(page.body.contains(told), "{told}: {}", page.body);
    }

    // What somebody else posts says to an admin what to turn off, and they read none of it.
    for other in ["", r#" InResponseTo="_abcdefghijklmnopqrstuvwxyz0""#] {
        let theirs = saml.refusal(form(&encrypted(other))).await;
        assert_eq!(saml.why(&theirs), "encrypted");
        let page = all.asks(&admin, &theirs, None).await;
        saml.comes_to_nothing(&page, 400, OVER).await;
    }
    // Nor what somebody writes, or of another login.
    let (_, sealed) = own.split_once("?why=").unwrap();
    let no = |login: OutsideLoginId, why: &str| format!("/outside/saml/{login}/no?why={why}");
    let other = OutsideLoginId::new();
    for (login, why) in [
        (saml.login.id, "encrypted"),
        (saml.login.id, ""),
        (saml.login.id, "%3Cb%3E"),
        (saml.login.id, &sealed.to_uppercase()),
        (other, sealed),
    ] {
        let page = all.asks(&admin, &no(login, why), None).await;
        saml.comes_to_nothing(&page, 400, OVER).await;
    }

    // One that cannot be read names no request. It asks for no change of the settings, and an admin reads it.
    let unread = saml.refusal(form("bm8gYW5zd2Vy")).await;
    let page = all.asks(&admin, &unread, None).await;
    assert!(
        page.body.contains("or it was cut on the way"),
        "{}",
        page.body
    );
    let told_at = |at: OffsetDateTime| {
        let refused =
            serde_json::json!({"fault": "unreadable", "request": null, "at": at.unix_timestamp()});
        let place = outside_begun_place(saml.login.id, uuid::Uuid::nil());
        let sealed = all.ring.seal(&place, refused.to_string().as_bytes());
        no(
            saml.login.id,
            &URL_SAFE_NO_PAD.encode(sealed.unwrap().as_bytes()),
        )
    };
    let now = OffsetDateTime::now_utc();
    let page = all
        .asks(&admin, &told_at(now - Duration::minutes(9)), None)
        .await;
    assert!(
        page.body.contains("or it was cut on the way"),
        "{}",
        page.body
    );
    let page = all
        .asks(&admin, &told_at(now - Duration::minutes(11)), None)
        .await;
    saml.comes_to_nothing(&page, 400, OVER).await;
    for who in [&nobody, &of_b] {
        let page = all.asks(who, &unread, None).await;
        saml.comes_to_nothing(&page, 400, OVER).await;
    }
    // It is told while the request waits.
    saml.is_taken(&admin, &asked).await;
    for gone in [&own, &unread] {
        let page = all.asks(&admin, gone, None).await;
        assert!(page.body.contains(OVER), "{}", page.body);
    }
}

/// Refusals R60 and R68: a try is for an owner or an admin of its own organization, and the page says what is missing.
#[tokio::test]
async fn the_page_of_a_try_by_saml_is_for_an_admin_and_says_what_is_missing() {
    let saml = Saml::start().await;
    let all = &saml.all;
    let admin = all.admin().await;
    let page = all.asks(&admin, &saml.page(), None).await.body;
    for told in [
        &saml.us(),
        &answers_at(saml.login.id),
        THEM,
        "<b>sso.northwind.example</b>",
        "can come in as anybody here who uses it, as an owner too",
        "Everybody with an account at that server.",
        "Go on to Northwind",
    ] {
        assert!(page.contains(told), "{told}: {page}");
    }
    let nothing = all.page_of(&all.fixture.a, OutsideLoginId::new());
    let nothing = all.asks(&admin, &nothing, None).await;
    for who in [all.fixture.a.member.session, all.fixture.b.admin.session] {
        let page = all
            .asks(&all.signed_in(who).await, &saml.page(), None)
            .await;
        assert_eq!((page.status, &page.body), (404, &nothing.body));
    }

    let bare = NewOutsideLogin {
        id: OutsideLoginId::new(),
        kind: OutsideKind::Saml(TheirSaml::default()),
        set: OutsideLoginChange {
            title: Some("Bare".to_owned()),
            ..OutsideLoginChange::default()
        },
    };
    let now = OffsetDateTime::now_utc();
    let store = &all.fixture.store;
    let added = store.add_outside_login(&all.by, &bare, None, now).await;
    let version = added.unwrap().into_inner().version;
    let bare = all.page_of(&all.fixture.a, bare.id);
    let page = all.asks(&admin, &bare, None).await.body;
    let missing =
        "This is not here yet: what it calls itself, where people sign in, its certificate.";
    assert!(page.contains(missing) && !page.contains("<form"), "{page}");
    // Nor by the button, with the form token of another page.
    let own = all.asks(&admin, "/sign-out", None).await.body;
    let (_, token) = own.split_once("name=\"form\" value=\"").unwrap();
    let token = token.split('"').next().unwrap();
    let token = format!("form={token}&version={version}");
    let page = all.asks(&admin, &bare, Some(token)).await;
    assert_eq!(page.status, 400, "{}", page.body);
    assert_eq!(saml.waiting().await, "");
}

/// Refusal R68: an answer opens an account at their server's word until it is used up. Neither the program's log nor any
/// row has it, nor where it is kept, nor what it answers.
#[tokio::test]
async fn what_is_posted_is_written_down_nowhere() {
    let log = Log::default();
    let writes = log.clone();
    let listens = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writes.clone())
        .finish();
    // See the test of the same kind in `outside_try`.
    let _another = tracing::Dispatch::new(tracing_subscriber::registry());
    let _here = tracing::subscriber::set_default(listens);
    let saml = Saml::start().await;
    let all = &saml.all;
    let admin = all.admin().await;
    let asked = saml.goes(&admin).await;
    let says = saml.says(&asked);
    let to = saml.posted(&says).await;
    let rows = async || {
        let tables = "SELECT string_agg(relname::text, ' ') FROM pg_class
            WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r'";
        let mut rows = String::new();
        for table in all.fixture.database.value(tables).await.split(' ') {
            let table = format!("SELECT coalesce(string_agg(t::text, ' '), '') FROM {table} t");
            rows += &all.fixture.database.value(table).await;
        }
        rows
    };
    let waiting = rows().await;
    assert_eq!(all.asks(&admin, &to, None).await.status, 200);
    // One of which nothing comes, which is logged.
    let second = saml.goes(&admin).await;
    let their = Says {
        assertion: says.assertion.clone(),
        ..saml.says(&second)
    };
    let to_nothing = saml.posted(&their).await;
    assert_eq!(all.asks(&admin, &to_nothing, None).await.status, 400);
    let written = waiting + &rows().await;
    let said = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(
        said.contains("an outside login was tried, and nothing came of it"),
        "{said}"
    );
    let value = |to: &str| to.rsplit('/').next().unwrap().to_owned();
    for secret in [
        asked,
        second,
        value(&to),
        value(&to_nothing),
        says.assertion,
        "Robin-0042".to_owned(),
        "robin@northwind.example".to_owned(),
    ] {
        assert!(!said.contains(&secret), "{secret} is in\n{said}");
        assert!(!written.contains(&secret), "{secret} is in a row");
    }
}
