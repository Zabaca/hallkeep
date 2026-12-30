//! Answers that are really signed. A fuzzer cannot sign, so what it alters seldom comes past the signature. Here it
//! says what somebody's server signs, and what whoever carries the answer puts around it and into it.

use std::sync::LazyLock;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeyPair;
use aws_lc_rs::signature::RSA_PKCS1_SHA256;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::{OutsideLoginId, one_line};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use crate::outside::{Begun, LONGEST_CLAIM, Login, Returned, Said, SetUp};
use crate::{CLOCKS_APART, NewKey};

const THEM: &str = "https://sso.example.com/metadata";
const US: &str = "https://login.example.com/outside/7/metadata";
const BACK_TO: &str = "https://login.example.com/outside/7/answer";
const PASSWORD: &str = "urn:oasis:names:tc:SAML:2.0:ac:classes:Password";
const MAIL: &str = "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress";
const DS: &str = "http://www.w3.org/2000/09/xmldsig#";
const EXCLUSIVE: &str = "http://www.w3.org/2001/10/xml-exc-c14n#";

/// 2027-01-10T12:01:00Z.
const NOW: OffsetDateTime = match OffsetDateTime::from_unix_timestamp(1_799_582_460) {
    Ok(now) => now,
    Err(_) => OffsetDateTime::UNIX_EPOCH,
};

struct Server {
    key: KeyPair,
    id: OutsideLoginId,
    login: Login,
}

/// The key is gone when the program ends, so no input of a night is an answer that anybody could use.
static SERVER: LazyLock<Option<Server>> = LazyLock::new(|| {
    let made = NewKey::make("theirs", NOW - Duration::DAY).ok()?;
    let id = OutsideLoginId::new();
    let login = Login::new(SetUp {
        id,
        them: THEM,
        sign_in: "https://sso.example.com/sign-in",
        certificates: vec![made.certificate],
        us: US,
        back_to: BACK_TO,
        address_in: Some("email"),
        name_in: Some("name"),
    });
    Some(Server {
        key: KeyPair::from_pkcs8(made.private_key.expose()).ok()?,
        id,
        login: login.ok()?,
    })
});

/// How many lines say what is signed.
#[cfg(test)]
pub(super) const SAYS: usize = 13;

/// What the server signs, a line for each. An empty line, or none, is what an honest one says.
struct Says<'a> {
    /// Its first letter says whether all of the answer is signed, as Keycloak does it, or the assertion alone.
    whole: bool,
    id: &'a str,
    asked: &'a str,
    name: &'a str,
    format: &'a str,
    within: &'a str,
    meant_for: &'a str,
    address: &'a str,
    called: &'a str,
    issuer: &'a str,
    audience: &'a str,
    recipient: &'a str,
    /// Seconds from now.
    ends_in: i32,
}

impl<'a> Says<'a> {
    fn read(lines: &mut impl Iterator<Item = &'a str>) -> Self {
        let mut next = |usual: &'a str| match lines.next() {
            None | Some("") => usual,
            Some(line) => line,
        };
        Self {
            whole: next("").starts_with('w'),
            id: next("_assertion-1"),
            asked: next("_asked-1"),
            name: next("robin"),
            format: next(""),
            within: next(""),
            meant_for: next(""),
            address: next(""),
            called: next(""),
            issuer: next(THEM),
            audience: next(US),
            recipient: next(BACK_TO),
            ends_in: next("").parse().unwrap_or(120),
        }
    }

    fn ends(&self) -> OffsetDateTime {
        NOW.saturating_add(Duration::seconds(self.ends_in.into()))
    }

    /// In the form that is hashed, with this signature in it.
    fn assertion(&self, signature: &str) -> String {
        let optional = |name: &str, value: &str| match value {
            "" => String::new(),
            value => format!(r#" {name}="{}""#, in_attribute(value)),
        };
        let attribute = |name: &str, value: &str| match value {
            "" => String::new(),
            value => format!(
                r#"<saml:Attribute Name="{name}"><saml:AttributeValue>{}</saml:AttributeValue></saml:Attribute>"#,
                in_text(value)
            ),
        };
        format!(
            r#"<saml:Assertion xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="{id}" IssueInstant="2027-01-10T12:00:30Z" Version="2.0"><saml:Issuer>{issuer}</saml:Issuer>{signature}<saml:Subject><saml:NameID{format}{within}{meant_for}>{name}</saml:NameID><saml:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer"><saml:SubjectConfirmationData InResponseTo="{asked}" NotOnOrAfter="{ends}" Recipient="{recipient}"></saml:SubjectConfirmationData></saml:SubjectConfirmation></saml:Subject><saml:Conditions><saml:AudienceRestriction><saml:Audience>{audience}</saml:Audience></saml:AudienceRestriction></saml:Conditions><saml:AuthnStatement AuthnInstant="2027-01-10T12:00:00Z"><saml:AuthnContext><saml:AuthnContextClassRef>{PASSWORD}</saml:AuthnContextClassRef></saml:AuthnContext></saml:AuthnStatement><saml:AttributeStatement>{address}{called}<saml:Attribute Name="team"><saml:AttributeValue>staff</saml:AttributeValue></saml:Attribute></saml:AttributeStatement></saml:Assertion>"#,
            id = in_attribute(self.id),
            issuer = in_text(self.issuer),
            // In the order of the alphabet, as the form wants it.
            format = optional("Format", self.format),
            within = optional("NameQualifier", self.within),
            meant_for = optional("SPNameQualifier", self.meant_for),
            name = in_text(self.name),
            asked = in_attribute(self.asked),
            ends = self.ends().format(&Rfc3339).unwrap_or_default(),
            recipient = in_attribute(self.recipient),
            audience = in_text(self.audience),
            address = attribute("email", self.address),
            called = attribute("name", self.called),
        )
    }
}

fn in_text(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;").replace('\r', "&#xD;")
}

fn in_attribute(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    let text = text.replace('"', "&quot;").replace('\t', "&#x9;");
    text.replace('\r', "&#xD;")
}

/// The answer around an assertion, in the form that is hashed when all of it is signed.
fn around(says: &Says<'_>, signature: &str, assertion: &str) -> String {
    let asked = in_attribute(says.asked);
    format!(
        r#"<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" Destination="{BACK_TO}" ID="_answer-1" InResponseTo="{asked}" IssueInstant="2027-01-10T12:00:30Z" Version="2.0"><saml:Issuer xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion">{THEM}</saml:Issuer>{signature}<samlp:Status><samlp:StatusCode Value="urn:oasis:names:tc:SAML:2.0:status:Success"></samlp:StatusCode></samlp:Status>{assertion}</samlp:Response>"#
    )
}

/// The signature over what has this ID, given in the form that is hashed.
fn signature(server: &Server, id: &str, over: &str) -> Option<String> {
    let hashed = STANDARD.encode(digest(&SHA256, over.as_bytes()));
    let info = |declares: &str| {
        format!(
            r##"<ds:SignedInfo{declares}><ds:CanonicalizationMethod Algorithm="{EXCLUSIVE}"></ds:CanonicalizationMethod><ds:SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"></ds:SignatureMethod><ds:Reference URI="#{id}"><ds:Transforms><ds:Transform Algorithm="{DS}enveloped-signature"></ds:Transform><ds:Transform Algorithm="{EXCLUSIVE}"></ds:Transform></ds:Transforms><ds:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"></ds:DigestMethod><ds:DigestValue>{hashed}</ds:DigestValue></ds:Reference></ds:SignedInfo>"##,
            id = in_attribute(id),
        )
    };
    let over = info(&format!(r#" xmlns:ds="{DS}""#));
    let mut value = vec![0; server.key.public_modulus_len()];
    let random = SystemRandom::new();
    let how = &RSA_PKCS1_SHA256;
    server
        .key
        .sign(how, &random, over.as_bytes(), &mut value)
        .ok()?;
    let value = STANDARD.encode(value);
    let info = info("");
    Some(format!(
        r#"<ds:Signature xmlns:ds="{DS}">{info}<ds:SignatureValue>{value}</ds:SignatureValue></ds:Signature>"#
    ))
}

/// What arrives. Each line after what is signed is `this|that`, and puts that in the place of the first this. It
/// begins as `{signed}`, or as an answer around that, and whoever carries it can put more of these there:
///
/// - `{signed}`, all that the server signed;
/// - `{signature}`, its signature alone;
/// - `{forged}` and `{other}`, an assertion of somebody whom nobody signed, with the ID of the signed one or another.
fn carried<'a>(
    server: &Server,
    says: &Says<'_>,
    lines: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let (signature, signed) = if says.whole {
        let over = around(says, "", &says.assertion(""));
        let signature = signature(server, "_answer-1", &over)?;
        let signed = around(says, &signature, &says.assertion(""));
        (signature, signed)
    } else {
        let signature = signature(server, says.id, &says.assertion(""))?;
        let signed = says.assertion(&signature);
        (signature, signed)
    };
    let forged = |id| {
        let eve = Says {
            id,
            name: "eve",
            address: "eve@example.com",
            ..Says::read(&mut std::iter::empty())
        };
        eve.assertion("")
    };
    let mut document = if says.whole {
        "{signed}".to_owned()
    } else {
        around(says, "", "{signed}")
    };
    let mut inside = Vec::new();
    for (this, that) in lines.filter_map(|line| line.split_once('|')) {
        if document.contains(this) {
            document = document.replacen(this, that, 1);
        } else {
            inside.push((this, that));
        }
    }
    document = document.replace("{forged}", &forged(says.id));
    document = document.replace("{other}", &forged("_other-1"));
    document = document.replace("{signature}", &signature);
    document = document.replace("{signed}", &signed);
    for (this, that) in inside {
        document = document.replacen(this, that, 1);
    }
    Some(document)
}

/// An answer that is made up and signed. What comes out is what was signed, whatever was done to it on the way. Says
/// whether anybody came out.
pub fn signed(sent: &str) -> bool {
    taken(sent).is_some()
}

/// The answer itself when it is taken, and the login that took it.
pub(super) fn taken(sent: &str) -> Option<(String, &'static Login, Said)> {
    let server = SERVER.as_ref();
    assert!(server.is_some());
    let mut lines = sent.split('\n');
    let says = Says::read(&mut lines);
    let document = server.and_then(|server| carried(server, &says, lines));
    assert!(document.is_some());
    let read = |document: String| {
        let server = server?;
        let returned = Returned::read(&STANDARD.encode(&document), &server.login, NOW).ok()?;
        let waits = Begun {
            login: server.id,
            request: returned.asked().to_owned(),
        };
        let said = returned.of(&waits).ok()?;
        Some((document, &server.login, said))
    };
    let taken = document.and_then(read);
    if let Some((_, _, said)) = &taken {
        holds(said, &says);
    }
    taken
}

fn holds(said: &Said, says: &Says<'_>) {
    assert_eq!(said.who().name(), says.name);
    assert_eq!(said.assertion(), says.id);
    assert_eq!(said.asked(), says.asked);
    // Those of another login, another app or another day say nothing here.
    assert_eq!(says.issuer.trim(), THEM);
    assert_eq!(says.audience.trim(), US);
    assert_eq!(says.recipient, BACK_TO);
    assert!(says.ends() + CLOCKS_APART + Duration::SECOND > NOW);

    let kept = |text: &str| one_line(text, LONGEST_CLAIM).ok();
    let format = Some(says.format.trim()).filter(|format| !format.is_empty());
    let address = match says.address {
        "" if format == Some(MAIL) => kept(says.name),
        "" => None,
        address => kept(address),
    };
    let called = Some(says.called).filter(|called| !called.is_empty());
    let claims = said.claims();
    let they_say = |one: &crate::outside::Claimed<String>| one.as_they_say().clone();
    assert_eq!(claims.address.as_ref().map(they_say), address);
    assert_eq!(claims.name.as_ref().map(they_say), called.and_then(kept));
    assert_eq!(said.format().map(they_say), format.and_then(kept));
    assert_eq!(said.way().map(they_say).as_deref(), Some(PASSWORD));
    assert_eq!(said.signed_in_at(), NOW - Duration::MINUTE);
    assert_eq!(said.session_ends(), None);
}
