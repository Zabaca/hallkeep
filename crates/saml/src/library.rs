//! The one module that touches `samael` (ADR 0009, 0010). It hands out our own types and our own words: the
//! library's errors repeat parts of what was sent.

use std::fmt;
use std::sync::LazyLock;

use samael::attribute::{Attribute, AttributeValue};
use samael::crypto::{CertificateParams, CryptoError, UrlVerifierError};
use samael::idp::{self, AuthnResponseParams, UnverifiedAuthnRequest};
use samael::key_info::{KeyInfo, X509Data};
use samael::metadata::{
    Endpoint, EntityDescriptorType, HTTP_POST_BINDING, IdpSsoDescriptor, IndexedEndpoint,
    KeyDescriptor, SpSsoDescriptor,
};
use samael::ns::{
    NAMEID_FORMAT_ENTITY, NAMEID_FORMAT_TRANSIENT, SAML_PROTOCOL_NS, SAML_STATUS_SUCCESS,
};
use samael::schema::{
    AttributeStatement, AuthnContextComparison, AuthnContextRefs, AuthnRequest, Issuer, Response,
    Status, StatusCode,
};
use samael::signature::Signature;
use samael::traits::{deserialize_xml_bounded, deserialize_xml_bounded_with_root};
use samael::url::{percent_decode_form_strict, validate_http_endpoint_url};
use samael::{
    AuthnRequestBindingExt, Binding, C14nAlgorithm, DigestAlgorithm, EntityDescriptor,
    ExpectedRequest, IdentityProvider, NameIdFormat, ParseError, PrivateKey, ServiceProvider,
    SignatureAlgorithm, SignaturePolicy, SignedDuration, SigningCredentials, SpError, Timestamp,
    TimingPolicy, ToXmlDocument, sign_xml, verify_and_extract_signed,
};
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use time::{Duration, OffsetDateTime};

use crate::answer::{CLOCKS_APART, COUNTS_FOR, Called, NameFormat, Signed, WhyNot};
use crate::outside::{Fault, LONGEST_POSTED, NotRead, Theirs};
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

/// In the form in which each kind of key says which kind it is (SubjectPublicKeyInfo).
pub fn public_key(certificate: &Certificate) -> Result<Vec<u8>, Refusal> {
    let key = certificate.public_key().and_then(|key| key.to_spki_der());
    key.map_err(|_| Refusal::UnfitCertificate)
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

    let certificates = signing(&role.key_descriptors).ok_or(Refusal::UnfitCertificate)?;
    let names = role.name_id_formats.iter();
    Ok(AppMetadata {
        id: metadata.entity_id.trim().to_owned(),
        addresses: addresses.collect(),
        certificates,
        signs: role.authn_requests_signed == Some(true),
        names: names.map(|one| named(one.trim())).collect(),
    })
}

/// Whether SAML 2.0 is among the protocols that somebody says they speak.
fn speaks(protocols: &Option<String>) -> bool {
    let mut protocols = protocols
        .iter()
        .flat_map(|all| all.split_ascii_whitespace());
    protocols.any(|one| one == SAML_PROTOCOL_NS)
}

/// Each certificate that is there to sign with, once. Nothing when one of them is no good.
fn signing(keys: &[KeyDescriptor]) -> Option<Vec<crate::Certificate>> {
    let signing = keys.iter().filter(|key| key.is_signing());
    let mut certificates = Vec::new();
    for text in signing
        .flat_map(|key| &key.key_info.x509_data)
        .flat_map(|data| &data.certificates)
    {
        let certificate = Certificate::from_base64(text).ok().filter(fits)?;
        let certificate = crate::Certificate::of(certificate);
        if !certificates.contains(&certificate) {
            certificates.push(certificate);
        }
    }
    Some(certificates)
}

// What a customer's own server and Hallkeep say of themselves to each other, and the request that is sent there.

pub fn write_our_metadata(id: &str, back_to: &str) -> Result<String, Fault> {
    let metadata = EntityDescriptor {
        entity_id: id.to_owned(),
        sp_sso_descriptors: vec![SpSsoDescriptor {
            protocol_support_enumeration: Some(SAML_PROTOCOL_NS.to_owned()),
            authn_requests_signed: Some(false),
            want_assertions_signed: Some(true),
            name_id_formats: vec![format(NameFormat::Persistent).to_owned()],
            assertion_consumer_services: vec![IndexedEndpoint {
                binding: POST.to_owned(),
                location: back_to.to_owned(),
                response_location: None,
                index: 0,
                is_default: Some(true),
            }],
            ..SpSsoDescriptor::default()
        }],
        ..EntityDescriptor::default()
    };
    metadata.to_xml_document().map_err(|_| Fault::Library)
}

/// What stands there, not judged yet but for the certificates.
pub fn read_their_metadata(sent: &str, longest: usize) -> Result<Theirs, NotRead> {
    let whole = EntityDescriptorType::from_xml_with_max_bytes(sent, longest);
    let whole = whole.map_err(|why| match read(idp::Error::ParseMetadata(why)) {
        Refusal::Doctype => NotRead::Doctype,
        Refusal::TooLong => NotRead::TooLong,
        _ => NotRead::Unreadable,
    })?;
    // A file can hold many. Apps among them do not count.
    let mut servers = whole.iter().filter_map(|(one, _)| {
        let mut roles = one.idp_sso_descriptors.iter();
        let role = roles.find(|role| speaks(&role.protocol_support_enumeration))?;
        Some((one, role))
    });
    let (metadata, role) = servers.next().ok_or(NotRead::NotAServer)?;
    if servers.next().is_some() {
        return Err(NotRead::SeveralServers);
    }
    let takes = |binding: Binding| {
        let mut services = role.single_sign_on_services.iter();
        services.find(move |one| one.binding.trim() == binding.uri())
    };
    let Some(sign_in) = takes(Binding::HttpRedirect) else {
        return Err(match takes(Binding::HttpPost) {
            Some(_) => NotRead::OnlyByPost,
            None => NotRead::NoSignIn,
        });
    };
    Ok(Theirs {
        id: metadata.entity_id.trim().to_owned(),
        sign_in: sign_in.location.trim().to_owned(),
        certificates: signing(&role.key_descriptors).ok_or(NotRead::UnfitCertificate)?,
    })
}

/// Bytes of the address where people sign in there. The standard has it for ids, and real ones have a hundred.
const LONGEST_SIGN_IN: usize = 1024;

/// Whether a browser can be sent to this address with a request: only over https, since people type their password
/// there, and only where the library can add the request to it.
pub fn takes_requests(address: &str) -> bool {
    let tried = Request {
        id: "_a",
        to: address,
        from: "a",
        back_to: "https://login.example.com/",
        now: OffsetDateTime::UNIX_EPOCH,
        again: false,
    };
    address.starts_with("https://")
        && address.len() <= LONGEST_SIGN_IN
        && is_address(address)
        && sent_off(&tried).is_ok()
}

/// What another server is asked for.
pub struct Request<'a> {
    pub id: &'a str,
    pub to: &'a str,
    pub from: &'a str,
    pub back_to: &'a str,
    pub now: OffsetDateTime,
    pub again: bool,
}

/// The address with the request in it. It names no kind of name: some servers turn a sign-in away when another one is
/// set there.
pub fn sent_off(request: &Request<'_>) -> Result<String, Fault> {
    let asks = AuthnRequest {
        id: request.id.to_owned(),
        issue_instant: theirs(request.now).map_err(|_| Fault::Library)?,
        destination: Some(request.to.to_owned()),
        issuer: Some(Issuer {
            value: Some(request.from.to_owned()),
            ..Issuer::default()
        }),
        force_authn: request.again.then_some(true),
        assertion_consumer_service_url: Some(request.back_to.to_owned()),
        protocol_binding: Some(POST.to_owned()),
        ..AuthnRequest::default()
    };
    asks.redirect("").map_err(|_| Fault::Library)
}

// What a customer's own server answers (ADR 0010).

/// The kind of name that is another one at every sign-in.
pub const TRANSIENT: &str = NAMEID_FORMAT_TRANSIENT;

/// The kind of name that is an email address.
pub fn is_address_format(format: &str) -> bool {
    format == NameIdFormat::EmailAddress.uri()
}

/// What an answer says when somebody signed in.
pub const SUCCESS: &str = SAML_STATUS_SUCCESS;

/// How a customer's server may sign. Not RSA-PSS, which the library does not know, and nothing with SHA-1.
static THEIRS: LazyLock<SignaturePolicy> = LazyLock::new(|| {
    let mut policy = SignaturePolicy::default();
    policy.signature_algorithms = vec![
        SignatureAlgorithm::RsaSha256,
        SignatureAlgorithm::RsaSha384,
        SignatureAlgorithm::RsaSha512,
        SignatureAlgorithm::EcdsaSha256,
        SignatureAlgorithm::EcdsaSha384,
        SignatureAlgorithm::EcdsaSha512,
    ];
    policy.digest_algorithms = vec![
        DigestAlgorithm::Sha256,
        DigestAlgorithm::Sha384,
        DigestAlgorithm::Sha512,
    ];
    policy.canonicalization_algorithms = vec![
        C14nAlgorithm::Exclusive,
        C14nAlgorithm::ExclusiveWithComments,
    ];
    policy.max_xml_bytes = LONGEST_POSTED;
    // A quote takes one letter as it is sent, and six in the form that is signed. This is for both places.
    policy.max_canonical_bytes = 4 * LONGEST_POSTED;
    // The answer's own, and that of the assertion. More would only take time.
    policy.max_signatures = 2;
    policy.min_rsa_bits = SHORTEST_KEY;
    policy
});

/// Reads what one server signs with the keys of these certificates and no others.
#[derive(Clone)]
pub struct Reader {
    library: ServiceProvider,
    certificates: Vec<Certificate>,
}

impl fmt::Debug for Reader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Reader({} certificates)", self.certificates.len())
    }
}

/// What a signed assertion says, as far as it is used. The library read it from the text that it hashed.
pub struct Read {
    pub id: String,
    pub issued: OffsetDateTime,
    pub until: OffsetDateTime,
    pub name: Option<Name>,
    pub attributes: Vec<(String, Vec<String>)>,
    pub signed_in_at: OffsetDateTime,
    pub session_ends: Option<OffsetDateTime>,
    pub way: Option<String>,
    pub certificate: Certificate,
}

/// What somebody is called, and where that name counts.
pub struct Name {
    pub value: String,
    pub format: Option<String>,
    pub within: Option<String>,
    pub meant_for: Option<String>,
}

impl Reader {
    pub fn new(
        them: &str,
        us: &str,
        back_to: &str,
        certificates: Vec<Certificate>,
    ) -> Result<Self, Fault> {
        // Each in a place of its own: of several in one, the library drops those that may sign others as soon as
        // there is one that may not. SimpleSAMLphp's may.
        let key = |certificate: &Certificate| KeyDescriptor {
            key_use: Some("signing".to_owned()),
            key_info: KeyInfo {
                id: None,
                x509_data: vec![X509Data {
                    certificates: vec![certificate.to_base64()],
                }],
            },
            encryption_methods: Vec::new(),
        };
        let server = EntityDescriptor {
            entity_id: them.to_owned(),
            idp_sso_descriptors: vec![IdpSsoDescriptor {
                protocol_support_enumeration: Some(SAML_PROTOCOL_NS.to_owned()),
                key_descriptors: certificates.iter().map(key).collect(),
                ..IdpSsoDescriptor::default()
            }],
            ..EntityDescriptor::default()
        };
        let seconds = |time: Duration| SignedDuration::from_secs(time.whole_seconds());
        let times = TimingPolicy::new(seconds(COUNTS_FOR), seconds(CLOCKS_APART));
        let library = ServiceProvider::builder(us, back_to)
            .timing_policy(times.map_err(|_| Fault::Library)?)
            .signature_policy(THEIRS.clone())
            // Keycloak signs only the answer around it, unless it is told otherwise.
            .require_assertions_signed(false)
            .enforce_certificate_validity(false)
            .build_with_idp(server)
            .map_err(|_| Fault::Library)?;
        Ok(Self {
            library,
            certificates,
        })
    }

    /// The text that one of the certificates signed, in the form in which it was hashed.
    pub fn signed(&self, document: &str) -> Option<String> {
        let signed = verify_and_extract_signed(document, &self.certificates, &THEIRS);
        signed.ok().map(|signed| signed.xml().to_owned())
    }

    /// The request that the signed part says it answers.
    pub fn asked(&self, document: &str) -> Option<String> {
        let signed = self.signed(document)?;
        let root: Element = deserialize_xml_bounded(&signed, THEIRS.max_canonical_bytes).ok()?;
        let assertion = root.children("Assertion").next().unwrap_or(&root);
        let mut answers = assertion
            .children("Subject")
            .flat_map(|subject| subject.children("SubjectConfirmation"))
            .flat_map(|confirmation| confirmation.children("SubjectConfirmationData"))
            .filter_map(|data| data.attribute("InResponseTo"));
        answers.next().map(str::to_owned)
    }

    /// What was signed, held against this server, this login and this request. The library takes nothing from the
    /// rest of the document.
    pub fn read(&self, document: &str, asked: &str, now: OffsetDateTime) -> Result<Read, Fault> {
        let at = theirs(now).map_err(|_| Fault::Library)?;
        let one = ExpectedRequest::One(asked);
        let read = self.library.parse_xml_response_at(document, one, at);
        let read = read.map_err(|why| fault(&why, now))?;
        let time = |time| ours(time).ok_or(Fault::NoTime);
        let name = read.subject.as_ref().and_then(|one| one.name_id.as_ref());
        Ok(Read {
            id: read.assertion_id().to_owned(),
            issued: time(read.issue_instant)?,
            until: time(read.replay_until())?,
            name: name.map(|name| Name {
                value: name.value.clone(),
                format: name.format.clone(),
                within: name.name_qualifier.clone(),
                meant_for: name.sp_name_qualifier.clone(),
            }),
            attributes: read
                .attributes()
                .map(|one| {
                    let values = one.values.iter().filter_map(|value| value.value.clone());
                    (one.name.clone(), values.collect())
                })
                .collect(),
            signed_in_at: time(read.authn_instant())?,
            session_ends: read.session_not_on_or_after().map(time).transpose()?,
            way: read.authn_context_class_ref().map(str::to_owned),
            certificate: read.signing_cert().clone(),
        })
    }
}

/// Our word for why an answer does not count.
fn fault(why: &SpError, now: OffsetDateTime) -> Fault {
    // The library names the last moment with the allowance for clocks in it, or the first.
    let ended = |last: &Timestamp| match ours(*last) {
        Some(last) => Fault::TooOld {
            by: now - last + CLOCKS_APART,
        },
        None => Fault::NoTime,
    };
    let begins = |first: &Timestamp, allowed: Duration| match ours(*first) {
        Some(first) => Fault::NotYet {
            by: first - now + allowed,
        },
        None => Fault::NoTime,
    };
    match why {
        SpError::SignatureValidation(why) => unsigned(why),
        SpError::AssertionNotSigned => Fault::NotSigned,

        SpError::AssertionExpired { time }
        | SpError::ResponseExpired { time }
        | SpError::AssertionConditionExpired { time }
        | SpError::AssertionSubjectConfirmationExpired { time }
        | SpError::AssertionSessionExpired { time } => ended(time),
        SpError::AssertionConditionNotYetValid { time } => begins(time, CLOCKS_APART),
        SpError::AssertionIssuedInFuture { time }
        | SpError::ResponseIssuedInFuture { time }
        | SpError::AssertionAuthnInstantInFuture { time } => begins(time, Duration::ZERO),
        SpError::AssertionInvalidValidityWindow
        | SpError::AssertionSubjectConfirmationNotOnOrAfterMissing
        | SpError::AssertionSubjectConfirmationNotBeforeForbidden
        | SpError::AssertionMissingAuthnInstant => Fault::NoTime,

        SpError::AssertionMissingConditions
        | SpError::AssertionMissingAudienceRestriction
        | SpError::AssertionUnsupportedCondition
        | SpError::AssertionConditionAudienceRestrictionFailed { .. } => Fault::ForAnother,
        SpError::DestinationValidationError { .. } | SpError::AssertionRecipientMismatch { .. } => {
            Fault::AnotherAddress
        }
        SpError::AssertionIssuerMismatch { .. }
        | SpError::ResponseIssuerMismatch { .. }
        | SpError::MissingResponseIssuer
        | SpError::InvalidIssuerFormat { .. }
        | SpError::InvalidIssuerQualifier => Fault::AnotherIssuer,
        SpError::AssertionInResponseToInvalid { .. }
        | SpError::ResponseInResponseToInvalid { .. } => Fault::AnotherRequest,

        SpError::ResponseBadStatusCode { .. } => Fault::TheyRefused,
        SpError::ResponseMissingAssertion => Fault::NotOneAssertion,
        // One of the two is encrypted.
        SpError::ResponseContainsMultipleAssertions
        | SpError::MissingDecryptionKey
        | SpError::DecryptionFailed
        | SpError::EncryptedAssertionKeyMethodUnsupported { .. }
        | SpError::EncryptedAssertionValueMethodUnsupported { .. } => Fault::Encrypted,

        SpError::ParseSamlResponse(why) | SpError::ParseSamlAssertion(why) => unread(why),
        SpError::MissingIdpSigningCertificates
        | SpError::MetadataExpired { .. }
        | SpError::Crypto(_) => Fault::Library,
        _ => Fault::Unreadable,
    }
}

/// Of a signature. A certificate that is not the one and an answer that was altered look the same: to tell them
/// apart, the certificate in the message would have to be asked.
fn unsigned(why: &CryptoError) -> Fault {
    match why {
        CryptoError::DtdNotAllowed => Fault::Doctype,
        CryptoError::InputTooLarge { .. }
        | CryptoError::XmlDepthExceeded { .. }
        | CryptoError::TooManyXmlNodes { .. }
        | CryptoError::CanonicalOutputTooLarge { .. } => Fault::TooLong,
        CryptoError::InvalidXml(_) | CryptoError::XmlMissingRootElement => Fault::Unreadable,
        CryptoError::SignatureAlgorithmNotAllowed { .. }
        | CryptoError::DigestAlgorithmNotAllowed { .. }
        | CryptoError::TransformNotAllowed { .. } => Fault::UnfitSignature,
        _ => Fault::NotSigned,
    }
}

fn unread(why: &ParseError) -> Fault {
    match why {
        ParseError::DtdNotAllowed => Fault::Doctype,
        ParseError::InputTooLarge { .. }
        | ParseError::MaxDepthExceeded { .. }
        | ParseError::MaxNodesExceeded { .. } => Fault::TooLong,
        _ => Fault::Unreadable,
    }
}

/// An element with all that is in it, read by the library's own reader: two that take one document differently
/// are how such logins are broken. An element that does not have the namespace that its name has in SAML is
/// named `{}`, and what is in it is there all the same.
#[derive(Default)]
pub struct Element {
    attributes: Vec<(String, String)>,
    children: Vec<(String, Element)>,
    text: String,
}

impl Element {
    /// A whole answer, whoever wrote it.
    pub fn answer(document: &str) -> Result<Self, Fault> {
        let root = ["Response"];
        deserialize_xml_bounded_with_root(document, LONGEST_POSTED, &root, SAML_PROTOCOL_NS)
            .map_err(|why| unread(&why))
    }

    pub fn attribute(&self, name: &str) -> Option<&str> {
        let mut of_it = self.attributes.iter().filter(|(one, _)| one == name);
        of_it.next().map(|(_, value)| value.as_str())
    }

    /// Those directly in it.
    pub fn children(&self, name: &str) -> impl Iterator<Item = &Self> {
        let of_it = self.children.iter().filter(move |(one, _)| one == name);
        of_it.map(|(_, child)| child)
    }

    /// The letters directly in it.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// How many of these names are in it, however deep.
    pub fn count(&self, names: &[&str]) -> usize {
        let one = |(name, child): &(String, Self)| {
            usize::from(names.contains(&name.as_str())) + child.count(names)
        };
        self.children.iter().map(one).sum()
    }

    /// Whether one of this name, however deep, has elements in it.
    pub fn has_more_in(&self, name: &str) -> bool {
        let one = |(of, child): &(String, Self)| {
            (of == name && !child.children.is_empty()) || child.has_more_in(name)
        };
        self.children.iter().any(one)
    }
}

impl<'de> Deserialize<'de> for Element {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct All;

        impl<'de> Visitor<'de> for All {
            type Value = Element;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an element")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut inside: A) -> Result<Element, A::Error> {
                let mut element = Element::default();
                while let Some(key) = inside.next_key::<String>()? {
                    if let Some(name) = key.strip_prefix('@') {
                        element
                            .attributes
                            .push((name.to_owned(), inside.next_value()?));
                    } else if key == "$text" {
                        element.text.push_str(&inside.next_value::<String>()?);
                    } else {
                        element.children.push((key, inside.next_value()?));
                    }
                }
                Ok(element)
            }
        }

        from.deserialize_map(All)
    }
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
