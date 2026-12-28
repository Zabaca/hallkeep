//! The one module that touches `samael` (ADR 0009). It hands out our own types and our own words: the
//! library's errors repeat parts of what was sent.

use std::sync::LazyLock;

use samael::attribute::{Attribute, AttributeValue};
use samael::crypto::{CertificateParams, CryptoError, UrlVerifierError};
use samael::idp::{self, AuthnResponseParams, UnverifiedAuthnRequest};
use samael::key_info::{KeyInfo, X509Data};
use samael::metadata::{
    Endpoint, EntityDescriptorType, HTTP_POST_BINDING, IdpSsoDescriptor, KeyDescriptor,
};
use samael::ns::{NAMEID_FORMAT_ENTITY, SAML_PROTOCOL_NS};
use samael::schema::{
    AttributeStatement, AuthnContextComparison, AuthnContextRefs, AuthnRequest, Issuer, Response,
    Status, StatusCode,
};
use samael::signature::Signature;
use samael::url::{percent_decode_form_strict, validate_http_endpoint_url};
use samael::{
    Binding, C14nAlgorithm, DigestAlgorithm, EntityDescriptor, IdentityProvider, NameIdFormat,
    ParseError, PrivateKey, SignatureAlgorithm, SignaturePolicy, SigningCredentials, Timestamp,
    ToXmlDocument, sign_xml,
};
use time::{Duration, OffsetDateTime};

use crate::answer::{Called, NameFormat, Signed, WhyNot};
use crate::request::{Comparison, WantedFormat, WantedName, WantedWay, Wants};
use crate::{Address, AnswerAt, AppMetadata, Refusal, Registered};

pub use samael::Certificate;

/// How an app may ask to be answered.
pub const POST: &str = HTTP_POST_BINDING;

/// Bits of an RSA key.
const SHORTEST_KEY: usize = 2048;

/// Bytes of an answer. A browser posts it, and few servers take more in one form.
const LONGEST_ANSWER: usize = 1024 * 1024;

/// How we sign: RS256 with exclusive canonicalization, and nothing else.
static OURS: LazyLock<SignaturePolicy> = LazyLock::new(|| {
    let mut policy = SignaturePolicy::default();
    policy.signature_algorithms = vec![SignatureAlgorithm::RsaSha256];
    policy.digest_algorithms = vec![DigestAlgorithm::Sha256];
    policy.canonicalization_algorithms = vec![C14nAlgorithm::Exclusive];
    policy.max_xml_bytes = LONGEST_ANSWER;
    policy.min_rsa_bits = SHORTEST_KEY;
    policy
});

/// Whether it is a whole address that a browser can be sent to.
pub fn is_address(address: &str) -> bool {
    validate_http_endpoint_url(address).is_ok()
}

// Requests.

/// A request that reads, with what its signature is over.
pub struct Unproven<'a>(UnverifiedAuthnRequest<'a>);

/// What a request says.
pub struct Fields {
    pub id: String,
    pub version: String,
    pub sent_at: OffsetDateTime,
    pub destination: Option<String>,
    pub to: AnswerAt,
    pub binding: Option<String>,
    pub names_someone: bool,
    pub again: bool,
    pub quietly: bool,
    pub wants: Wants,
}

pub fn read_redirect(
    query: &str,
    longest: usize,
) -> Result<(Unproven<'_>, Option<String>), Refusal> {
    let request =
        UnverifiedAuthnRequest::from_redirect_query_with_max_bytes(query, longest).map_err(read)?;
    let relay_state = match request.unverified_raw_relay_state() {
        Some(raw) => Some(percent_decode_form_strict(raw).map_err(|_| Refusal::Unreadable)?),
        None => None,
    };
    Ok((Unproven(request), relay_state))
}

pub fn read_post(request: &str, longest: usize) -> Result<Unproven<'static>, Refusal> {
    UnverifiedAuthnRequest::from_post_with_max_bytes(request, longest)
        .map(Unproven)
        .map_err(read)
}

impl Unproven<'_> {
    /// The id of the app it says it is from. None when it does not say so in the one usual way: a
    /// qualifier could make another name of it.
    pub fn issuer(&self) -> Option<&str> {
        let issuer = self.0.unverified_request().issuer.as_ref()?;
        let usual = |format: &str| format.trim() == NAMEID_FORMAT_ENTITY;
        let plain = issuer.format.as_deref().is_none_or(usual)
            && issuer.name_qualifier.is_none()
            && issuer.sp_name_qualifier.is_none()
            && issuer.sp_provided_id.is_none();
        self.0.unverified_issuer().filter(|_| plain)
    }

    pub fn to(&self) -> Result<AnswerAt, Refusal> {
        to(self.0.unverified_request())
    }

    #[cfg(any(test, feature = "fuzz"))]
    pub fn sent_at(&self) -> Option<OffsetDateTime> {
        ours(self.0.unverified_request().issue_instant)
    }

    /// What it says, whoever wrote it.
    pub fn unchecked(self) -> Result<Fields, Refusal> {
        fields(self.0.into_unverified_request())
    }

    /// What it says, once its signature is one of these certificates'. That signature is over the
    /// query as it was sent, `RelayState` included.
    pub fn prove(self, certificates: &[Certificate], longest: usize) -> Result<Fields, Refusal> {
        if !self.0.has_signature() {
            return Err(Refusal::NotSigned);
        }
        if !self.0.is_redirect() {
            return Err(Refusal::SignedInside);
        }
        let mut policy = SignaturePolicy::default();
        policy.max_xml_bytes = longest;
        policy.min_rsa_bits = SHORTEST_KEY;
        let proven = self.0.verify_with_certs(certificates, &policy);
        fields(proven.map_err(unproven)?.into_request())
    }
}

fn to(request: &AuthnRequest) -> Result<AnswerAt, Refusal> {
    let address = &request.assertion_consumer_service_url;
    match (address, request.assertion_consumer_service_index) {
        (Some(address), None) => Ok(AnswerAt::Address(address.clone())),
        (None, Some(number)) => Ok(AnswerAt::Number(number)),
        (None, None) => Ok(AnswerAt::First),
        // The standard has one or the other, and they could say different things.
        (Some(_), Some(_)) => Err(Refusal::Unreadable),
    }
}

/// The library passes over `Scoping`, so nobody hears of that one.
fn wants(request: &mut AuthnRequest) -> Wants {
    let way = request.requested_authn_context.take().map(|asked| {
        let classes = match asked.refs() {
            AuthnContextRefs::ClassRefs(classes) => classes.as_slice(),
            AuthnContextRefs::DeclRefs(_) => &[],
        };
        let trimmed = |class: &String| class.trim().to_owned();
        WantedWay {
            classes: classes.iter().map(trimmed).collect(),
            comparison: match asked.comparison {
                None | Some(AuthnContextComparison::Exact) => Comparison::Exact,
                Some(AuthnContextComparison::Minimum) => Comparison::Minimum,
                Some(AuthnContextComparison::Better) => Comparison::Better,
                Some(AuthnContextComparison::Maximum) => Comparison::Maximum,
            },
        }
    });
    let name = request.name_id_policy.take().map(|asked| WantedName {
        format: match asked.format.as_deref().map(str::trim) {
            None => WantedFormat::Any,
            Some(sent) => named(sent),
        },
        meant_for: asked.sp_name_qualifier,
    });
    Wants {
        way,
        name: name.filter(|name| *name != WantedName::default()),
        conditions: request.conditions.is_some(),
        attributes: request.attribute_consuming_service_index,
    }
}

fn named(sent: &str) -> WantedFormat {
    // The standard writes it in both ways.
    let any = "urn:oasis:names:tc:SAML:2.0:nameid-format:unspecified";
    if [NameIdFormat::Unspecified.uri(), any].contains(&sent) {
        return WantedFormat::Any;
    }
    let mut ours = [NameFormat::Email, NameFormat::Persistent].into_iter();
    match ours.find(|one| format(*one) == sent) {
        Some(one) => WantedFormat::One(one),
        None => WantedFormat::Another(sent.to_owned()),
    }
}

fn fields(mut request: AuthnRequest) -> Result<Fields, Refusal> {
    Ok(Fields {
        to: to(&request)?,
        wants: wants(&mut request),
        id: request.id,
        version: request.version,
        sent_at: ours(request.issue_instant).ok_or(Refusal::Unreadable)?,
        destination: request.destination,
        binding: request.protocol_binding,
        names_someone: request.subject.is_some(),
        again: request.force_authn.unwrap_or(false),
        quietly: request.is_passive.unwrap_or(false),
    })
}

/// Our word for why a document does not read.
fn read(why: idp::Error) -> Refusal {
    match why {
        idp::Error::ParseAuthnRequest(why) | idp::Error::ParseMetadata(why) => match why {
            ParseError::DtdNotAllowed => Refusal::Doctype,
            ParseError::InputTooLarge { .. } => Refusal::TooLong,
            _ => Refusal::Unreadable,
        },
        _ => Refusal::Unreadable,
    }
}

/// Our word for why a signature does not count.
fn unproven(why: idp::Error) -> Refusal {
    match why {
        idp::Error::RedirectVerification(
            UrlVerifierError::InvalidSignatureAlgorithm(_)
            | UrlVerifierError::KeyTooSmall { .. }
            | UrlVerifierError::KeyAlgorithmMismatch,
        ) => Refusal::UnfitSignature,
        _ => Refusal::WrongSignature,
    }
}

// Keys and certificates.

/// A private key and its certificate, to sign with.
#[derive(Clone)]
pub struct Key(IdentityProvider);

impl Key {
    pub fn open(private_key: &[u8], certificate: &Certificate) -> Result<Self, Refusal> {
        let private_key = PrivateKey::from_pkcs8_der(private_key).map_err(|_| Refusal::UnfitKey)?;
        // None for a key of another kind.
        if private_key
            .rsa_bits()
            .is_none_or(|bits| bits < SHORTEST_KEY)
        {
            return Err(Refusal::UnfitKey);
        }
        let credentials = SigningCredentials::new(private_key, certificate.clone())
            .map_err(|_| Refusal::AnotherKey)?;
        Ok(Self(IdentityProvider::new(credentials)))
    }

    /// An empty place for a signature over the element with this id.
    fn place(&self, id: &str) -> Signature {
        Signature::template_with_encoded_cert(
            id,
            // The library's own has line breaks, which would be in the document as `&#xD;`.
            self.0.certificate().to_base64(),
            SignatureAlgorithm::RsaSha256,
            DigestAlgorithm::Sha256,
        )
    }
}

/// A certificate that a private key gives itself.
pub fn certify(
    private_key: &[u8],
    name: &str,
    from: OffsetDateTime,
    days: u32,
) -> Result<Certificate, Refusal> {
    let private_key = PrivateKey::from_pkcs8_der(private_key).map_err(|_| Refusal::UnfitKey)?;
    let params = CertificateParams::new(name, days);
    Certificate::self_signed_at(&private_key, &params, theirs(from)?).map_err(|_| Refusal::NotMade)
}

pub fn certificate(der: &[u8]) -> Result<Certificate, Refusal> {
    let certificate = Certificate::from_der(der).map_err(|_| Refusal::UnfitCertificate)?;
    if fits(&certificate) {
        Ok(certificate)
    } else {
        Err(Refusal::UnfitCertificate)
    }
}

/// One as people copy it: in PEM, or the letters alone, as they stand in metadata.
pub fn certificate_in(text: &str) -> Result<Certificate, Refusal> {
    let read = if text.contains("-----BEGIN") {
        Certificate::from_pem(text.trim().as_bytes())
    } else {
        Certificate::from_base64(text)
    };
    let read = read.map_err(|_| Refusal::UnfitCertificate)?;
    certificate(read.as_der())
}

/// Whether a signature by its key can be checked. A key that is not RSA is long enough in each kind
/// that the library reads.
fn fits(certificate: &Certificate) -> bool {
    let long = |key: &samael::PublicKey| key.rsa_bits().is_none_or(|bits| bits >= SHORTEST_KEY);
    certificate.public_key().is_ok_and(long)
}

pub fn pem(certificate: &Certificate) -> Result<String, Refusal> {
    let pem: Result<_, CryptoError> = certificate.to_pem();
    pem.map_err(|_| Refusal::NotMade)
}

pub fn ends(certificate: &Certificate) -> Result<OffsetDateTime, Refusal> {
    ours(certificate.not_after()).ok_or(Refusal::UnfitCertificate)
}

// Answers.

/// What every answer has.
pub struct Outer<'a> {
    pub id: String,
    pub issuer: &'a str,
    pub to: Registered<'a>,
    pub answers: Option<&'a str>,
    pub now: OffsetDateTime,
}

/// What is said of a person.
pub struct Told<'a> {
    pub assertion_id: String,
    pub not_before: OffsetDateTime,
    pub ends: OffsetDateTime,
    pub signed_in_at: OffsetDateTime,
    pub class: &'a str,
    pub until: Option<OffsetDateTime>,
    pub person: Called<'a>,
    pub attributes: Vec<(String, Vec<String>)>,
    pub signed: Signed,
}

impl Outer<'_> {
    /// The library's own template with what it cannot be asked for put in, signed as often as there are
    /// places for a signature.
    pub fn answer(self, told: Told<'_>, key: &Key) -> Result<String, Refusal> {
        let now = theirs(self.now)?;
        let ends = theirs(told.ends)?;
        let mut asked = AuthnResponseParams::new(
            self.issuer,
            self.to.app().id(),
            self.to.address(),
            told.person.name,
        )
        .name_id_format(format(told.person.format))
        .authn_context_class_ref(told.class)
        .authn_instant(theirs(told.signed_in_at)?);
        asked.in_response_to = self.answers;
        asked.session_not_on_or_after = told.until.map(theirs).transpose()?;
        let made = key.0.build_response_template_at(&asked, now);
        let mut answer = made.map_err(|_| Refusal::NotMade)?;

        let mut assertion = answer.assertion.take().ok_or(Refusal::NotMade)?;
        let conditions = assertion.conditions.as_mut().ok_or(Refusal::NotMade)?;
        conditions.not_before = Some(theirs(told.not_before)?);
        conditions.not_on_or_after = Some(ends);
        let subject = assertion.subject.as_mut().ok_or(Refusal::NotMade)?;
        for confirmation in &mut subject.subject_confirmations {
            let data = confirmation.subject_confirmation_data.as_mut();
            data.ok_or(Refusal::NotMade)?.not_on_or_after = Some(ends);
        }
        let name = subject.name_id.as_mut().ok_or(Refusal::NotMade)?;
        name.name_qualifier = told.person.within.map(str::to_owned);
        name.sp_name_qualifier = told.person.meant_for.map(str::to_owned);
        if !told.attributes.is_empty() {
            let attributes = told.attributes.iter().map(attribute).collect();
            assertion.attribute_statements = vec![AttributeStatement { attributes }];
        }

        let (outer, inner) = match told.signed {
            Signed::Both => (true, true),
            Signed::Answer => (true, false),
            Signed::Assertion => (false, true),
        };
        assertion.signature = inner.then(|| key.place(&told.assertion_id));
        assertion.id = told.assertion_id;
        answer.signature = outer.then(|| key.place(&self.id));
        answer.id = self.id;
        answer.assertion = Some(assertion);
        signed(&answer, key)
    }

    pub fn no_answer(self, why: WhyNot, key: &Key) -> Result<String, Refusal> {
        let (first, second) = match why {
            WhyNot::NotSignedIn => ("Responder", Some("NoPassive")),
            WhyNot::Denied => ("Responder", Some("RequestDenied")),
            WhyNot::AnotherWay => ("Responder", Some("NoAuthnContext")),
            WhyNot::AnotherName => ("Requester", Some("InvalidNameIDPolicy")),
            WhyNot::Failed => ("Responder", None),
        };
        let code = |name, nested| StatusCode {
            value: format!("urn:oasis:names:tc:SAML:2.0:status:{name}"),
            nested,
        };
        let answer = Response {
            signature: Some(key.place(&self.id)),
            id: self.id,
            in_response_to: self.answers.map(str::to_owned),
            issue_instant: theirs(self.now)?,
            destination: Some(self.to.address().to_owned()),
            issuer: Some(Issuer {
                value: Some(self.issuer.to_owned()),
                ..Issuer::default()
            }),
            status: Status {
                status_code: code(first, second.map(|name| Box::new(code(name, None)))),
                status_message: None,
                status_detail: None,
            },
            ..Response::default()
        };
        signed(&answer, key)
    }
}

fn attribute((name, values): &(String, Vec<String>)) -> Attribute {
    let value = |value: &String| AttributeValue {
        attribute_type: Some("xs:string".to_owned()),
        value: Some(value.clone()),
    };
    Attribute {
        friendly_name: None,
        name: name.clone(),
        name_format: None,
        values: values.iter().map(value).collect(),
    }
}

/// The places for a signature in an answer: its own, and that of what it says of the person.
fn places(answer: &Response) -> impl Iterator<Item = &Signature> {
    let inner = answer.assertion.as_ref();
    let inner = inner.and_then(|assertion| assertion.signature.as_ref());
    answer.signature.iter().chain(inner)
}

/// The document with every signature in it. Before it goes out it is read again: each place has to be
/// filled, and all else has to say what was put in. So nothing goes out that lacks a signature, or in
/// which a value broke out of its element.
fn signed(answer: &Response, key: &Key) -> Result<String, Refusal> {
    let mut document = answer.to_xml_document().map_err(|_| Refusal::NotMade)?;
    for _ in places(answer) {
        let private_key = key.0.credentials().private_key();
        document = sign_xml(&document, private_key, &OURS).map_err(|why| match why {
            CryptoError::InputTooLarge { .. } => Refusal::TooMuchToSay,
            _ => Refusal::NotMade,
        })?;
    }
    if document.len() > LONGEST_ANSWER {
        return Err(Refusal::TooMuchToSay);
    }
    if is_whole(answer, &document) {
        Ok(document)
    } else {
        Err(Refusal::NotMade)
    }
}

fn is_whole(answer: &Response, document: &str) -> bool {
    let Ok(mut read) = Response::from_xml_with_max_bytes(document, LONGEST_ANSWER) else {
        return false;
    };
    let filled = |place: &Signature| {
        let digests = &place.signed_info.references;
        let digest = |one: &samael::signature::Reference| {
            let value = one.digest_value.as_ref();
            value.is_some_and(|value| value.base64_content.is_some())
        };
        place.signature_value.base64_content.is_some() && digests.iter().all(digest)
    };
    if places(&read).count() != places(answer).count() || !places(&read).all(filled) {
        return false;
    }
    let mut meant = answer.clone();
    for one in [&mut meant, &mut read] {
        one.signature = None;
        if let Some(assertion) = &mut one.assertion {
            assertion.signature = None;
        }
    }
    meant == read
}

fn format(format: NameFormat) -> &'static str {
    match format {
        NameFormat::Unspecified => NameIdFormat::Unspecified,
        NameFormat::Email => NameIdFormat::EmailAddress,
        NameFormat::Persistent => NameIdFormat::Persistent,
    }
    .uri()
}

// Metadata.

pub fn write_metadata(
    id: &str,
    sign_in: &str,
    certificates: &[&Certificate],
) -> Result<String, Refusal> {
    let key = |certificate: &&Certificate| KeyDescriptor {
        key_use: Some("signing".to_owned()),
        key_info: KeyInfo {
            id: None,
            x509_data: vec![X509Data {
                certificates: vec![certificate.to_base64()],
            }],
        },
        encryption_methods: Vec::new(),
    };
    let endpoint = |binding: Binding| Endpoint {
        binding: binding.uri().to_owned(),
        location: sign_in.to_owned(),
        response_location: None,
    };
    let metadata = EntityDescriptor {
        entity_id: id.to_owned(),
        idp_sso_descriptors: vec![IdpSsoDescriptor {
            protocol_support_enumeration: Some(SAML_PROTOCOL_NS.to_owned()),
            key_descriptors: certificates.iter().map(key).collect(),
            single_sign_on_services: [Binding::HttpRedirect, Binding::HttpPost]
                .map(endpoint)
                .to_vec(),
            ..IdpSsoDescriptor::default()
        }],
        ..EntityDescriptor::default()
    };
    metadata.to_xml_document().map_err(|_| Refusal::NotMade)
}

pub fn read_metadata(sent: &str, longest: usize) -> Result<AppMetadata, Refusal> {
    let whole = EntityDescriptorType::from_xml_with_max_bytes(sent, longest);
    let whole = whole.map_err(|why| read(idp::Error::ParseMetadata(why)))?;
    let speaks = |protocols: &Option<String>| {
        let mut protocols = protocols
            .iter()
            .flat_map(|all| all.split_ascii_whitespace());
        protocols.any(|one| one == SAML_PROTOCOL_NS)
    };
    // A file can hold many. Login servers among them do not count.
    let mut apps = whole.iter().filter_map(|(one, _)| {
        let mut roles = one.sp_sso_descriptors.iter();
        let role = roles.find(|role| speaks(&role.protocol_support_enumeration))?;
        Some((one, role))
    });
    let (metadata, role) = apps.next().ok_or(Refusal::NotAnApp)?;
    if apps.next().is_some() {
        return Err(Refusal::SeveralApps);
    }

    let mut services: Vec<_> = role.assertion_consumer_services.iter().collect();
    services.retain(|one| one.binding.trim() == POST);
    // The standard's order: the default, then those that say nothing, then those that are not it.
    services.sort_by_key(|one| match one.is_default {
        Some(true) => 0,
        None => 1,
        Some(false) => 2,
    });
    let addresses = services.iter().map(|one| Address {
        address: one.location.trim().to_owned(),
        number: Some(one.index),
    });

    let mut certificates = Vec::new();
    let signing = role.key_descriptors.iter().filter(|key| key.is_signing());
    for text in signing
        .flat_map(|key| &key.key_info.x509_data)
        .flat_map(|data| &data.certificates)
    {
        let certificate = Certificate::from_base64(text).map_err(|_| Refusal::UnfitCertificate)?;
        if !fits(&certificate) {
            return Err(Refusal::UnfitCertificate);
        }
        let certificate = crate::Certificate::of(certificate);
        if !certificates.contains(&certificate) {
            certificates.push(certificate);
        }
    }
    let names = role.name_id_formats.iter();
    Ok(AppMetadata {
        id: metadata.entity_id.trim().to_owned(),
        addresses: addresses.collect(),
        certificates,
        signs: role.authn_requests_signed == Some(true),
        names: names.map(|one| named(one.trim())).collect(),
    })
}

// Times. Whole seconds, which every app reads.

fn theirs(time: OffsetDateTime) -> Result<Timestamp, Refusal> {
    Timestamp::from_second(time.unix_timestamp()).map_err(|_| Refusal::NotMade)
}

fn ours(time: Timestamp) -> Option<OffsetDateTime> {
    let whole = OffsetDateTime::from_unix_timestamp(time.as_second()).ok()?;
    whole.checked_add(Duration::nanoseconds(time.subsec_nanosecond().into()))
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::rand::SystemRandom;
    use aws_lc_rs::signature::{
        ECDSA_P256_SHA256_ASN1_SIGNING, ECDSA_P256_SHA256_FIXED_SIGNING,
        ECDSA_P384_SHA384_ASN1_SIGNING, ECDSA_P384_SHA384_FIXED_SIGNING, EcdsaKeyPair,
    };
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    use super::*;
    use crate::{App, Asked, NewKey, Requests, Sent};

    /// In the form that OpenSAML writes (ASN.1), and in the one of the standard for XML (fixed).
    #[test]
    fn a_request_signed_with_an_elliptic_curve_is_taken_in_both_forms() {
        let now = OffsetDateTime::from_unix_timestamp(1_798_365_600).unwrap();
        let random = SystemRandom::new();
        let at = "https://login.example.com/saml";
        let plain = crate::fuzz::usual_query();
        for (kind, name) in [
            (&ECDSA_P256_SHA256_ASN1_SIGNING, "ecdsa-sha256"),
            (&ECDSA_P256_SHA256_FIXED_SIGNING, "ecdsa-sha256"),
            (&ECDSA_P384_SHA384_ASN1_SIGNING, "ecdsa-sha384"),
            (&ECDSA_P384_SHA384_FIXED_SIGNING, "ecdsa-sha384"),
        ] {
            let private_key = EcdsaKeyPair::generate_pkcs8(kind, &random).unwrap();
            let pair = EcdsaKeyPair::from_pkcs8(kind, private_key.as_ref()).unwrap();
            let certificate = certify(private_key.as_ref(), "wiki", now, 9).unwrap();
            let certificate = crate::Certificate::from_der(certificate.as_der()).unwrap();
            let address = Address {
                address: "https://wiki.example.com/saml".to_owned(),
                number: None,
            };
            let signs = Requests::Signed(vec![certificate]);
            let app = App::new("https://wiki.example.com", vec![address], signs).unwrap();
            let algorithm = "http%3A%2F%2Fwww.w3.org%2F2001%2F04%2Fxmldsig-more%23";
            let over = format!("{plain}&SigAlg={algorithm}{name}");
            let signature = pair.sign(&random, over.as_bytes()).unwrap();
            let signature = crate::fuzz::escaped(&STANDARD.encode(signature));
            let good = format!("{over}&Signature={signature}");
            let held = |query: &str| Asked::read(Sent::Redirect { query })?.of(&app, at, now);
            assert!(held(&good).unwrap().proven, "{name}");
            let altered = good.replace("RelayState=a", "RelayState=b");
            assert_ne!(altered, good);
            assert_eq!(held(&altered).err(), Some(Refusal::WrongSignature));
        }
    }

    /// An answer as it was meant, and the document of it.
    fn made() -> (Response, String) {
        let now = OffsetDateTime::from_unix_timestamp(1_798_365_600).unwrap();
        let new = NewKey::make("ours", now).unwrap();
        let key = Key::open(new.private_key.expose(), new.certificate.inner()).unwrap();
        let to = "https://wiki.example.com/";
        let mut asked = AuthnResponseParams::new("us", "wiki", to, "zoe");
        asked.signing = idp::ResponseSigning::ResponseAndAssertion;
        let made = key
            .0
            .build_response_template_at(&asked, theirs(now).unwrap());
        let answer = made.unwrap();
        let document = signed(&answer, &key).unwrap();
        (answer, document)
    }

    /// The document without what is in the last element of this name, or in the first.
    fn emptied(document: &str, element: &str, last: bool) -> String {
        let (open, close) = (format!("<{element}>"), format!("</{element}>"));
        let parts = if last {
            document.rsplit_once(&open)
        } else {
            document.split_once(&open)
        };
        let (before, after) = parts.unwrap();
        let (_, after) = after.split_once(&close).unwrap();
        format!("{before}{open}{close}{after}")
    }

    #[test]
    fn a_document_that_is_not_what_was_meant_does_not_go_out() {
        let (answer, document) = made();
        assert!(is_whole(&answer, &document));
        for element in ["ds:SignatureValue", "ds:DigestValue"] {
            for last in [false, true] {
                let document = emptied(&document, element, last);
                assert!(!is_whole(&answer, &document), "{element} {last}");
            }
        }
        let after = document.replace("zoe<", "zoe2<");
        let twice = document.replace("</saml2:NameID>", "</saml2:NameID><saml2:NameID/>");
        for other in [
            after,
            twice,
            document.replace("us<", "them<"),
            String::new(),
        ] {
            assert_ne!(other, document);
            assert!(!is_whole(&answer, &other));
        }
        // Signed in one place where two were meant, and the other way around.
        let mut fewer = answer.clone();
        fewer.signature = None;
        assert!(!is_whole(&fewer, &document));
        let once = fewer.to_xml_document().unwrap();
        assert!(!is_whole(&answer, &once));
    }
}
