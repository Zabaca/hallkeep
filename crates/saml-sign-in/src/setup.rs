//! What the API is handed to set apps up with (ticket 32e-2).

use std::collections::BTreeSet;
use std::pin::Pin;
use std::sync::Arc;

use hallkeep_core::{
    LONGEST_SAML_URI, NewSamlKey, OrganizationId, OutsideLoginId, SamlAddress, SamlApp,
    SamlCertificate, SamlCertificateText, SamlConnection, SamlKey, SamlKeyId, SamlKeys,
    SamlMetadata, SamlSetup, SamlUnfit, TheirCertificate, TheirSaml, TheirSamlChange,
};
use hallkeep_keys::KeyRing;
use hallkeep_saml::outside::{Fault, Login, SetUp, Theirs};
use hallkeep_saml::{AppMetadata, Certificate, Refusal, is_name};
use time::OffsetDateTime;

use crate::answer::{Decided, kind_of};
use crate::{KeptRequest, Unfit, certificate, certificates, fits, is_person_id, new_key, open};

/// What reaches the address where an app has its metadata. It says why there is none in words for an admin, and
/// nothing of what came back.
pub trait ReadsMetadata: Send + Sync {
    fn metadata_at<'a>(
        &'a self,
        address: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;
}

pub struct Setup<R> {
    pub ring: Arc<KeyRing>,
    pub reads: R,
}

impl<R: ReadsMetadata> SamlSetup for Setup<R> {
    fn new_key(
        &self,
        organization: OrganizationId,
        now: OffsetDateTime,
    ) -> Result<NewSamlKey, String> {
        new_key(&self.ring, organization, now).map_err(|error| error.to_string())
    }

    fn told(&self, keys: &SamlKeys) -> Vec<(SamlKeyId, SamlCertificateText)> {
        let (told, left_out) = match certificates(&self.ring, keys) {
            Ok(all) => {
                let one =
                    |(key, certificate): &(&SamlKey, _)| Some((key.id, text(certificate).ok()?));
                let second = all.second.as_ref().and_then(one);
                let told = one(&all.first).into_iter().chain(second).collect();
                (told, all.left_out)
            }
            Err(error) => (Vec::new(), Some(error)),
        };
        if let Some(error) = left_out {
            tracing::error!(code = error.code(), "{error}");
        }
        told
    }

    fn certificate(&self, text: &str) -> Result<SamlCertificate, String> {
        let read = Certificate::from_text(text).and_then(|one| certificate(one.der()));
        read.map_err(|why| why.to_string())
    }

    fn fits(&self, connection: &SamlConnection) -> Result<(), SamlUnfit> {
        fits(connection).map_err(|why| SamlUnfit {
            field: field(connection, why),
            detail: why.to_string(),
        })
    }

    fn is_person_id(&self, id: &str) -> bool {
        is_person_id(id)
    }

    fn is_too_much(
        &self,
        keys: &SamlKeys,
        app: &SamlApp,
        groups: &BTreeSet<String>,
        roles: &BTreeSet<String>,
    ) -> Result<bool, String> {
        let anybody = Decided::of_anybody(app, groups, roles);
        // Nearly always this is all, and no key is opened for it.
        if !anybody.can_be_too_much(&app.connection) {
            return Ok(false);
        }
        let signer = open(&self.ring, keys, app.app.id).map_err(|why| why.to_string())?;
        // It has a made-up name and was over long ago, but the groups, the roles and the key are the real ones. An
        // app that does not look at the clock would take it, so it never leaves the function that measures it.
        let long_ago = OffsetDateTime::UNIX_EPOCH;
        let request = KeptRequest::begun_here(app, long_ago);
        let measured = anybody.is_too_much(app, &request, &signer, long_ago);
        measured.map_err(|why| why.to_string())
    }

    fn read(&self, metadata: &str) -> Result<SamlMetadata, String> {
        let said = AppMetadata::read(metadata).map_err(|why| why.to_string())?;
        let certificates = said.certificates.iter().map(text);
        Ok(SamlMetadata {
            certificates: certificates
                .collect::<Result<_, _>>()
                .map_err(|why| why.to_string())?,
            id: said.id,
            addresses: said
                .addresses
                .into_iter()
                .map(|one| SamlAddress {
                    address: one.address,
                    number: one.number,
                })
                .collect(),
            signs: said.signs,
            names: said.names.iter().map(kind_of).collect(),
        })
    }

    fn their_certificate(&self, text: &str) -> Result<TheirCertificate, String> {
        let read = Certificate::from_text(text).and_then(|one| theirs(&one));
        read.map_err(|why| why.to_string())
    }

    fn is_authority(&self, der: &[u8]) -> bool {
        Certificate::from_der(der).is_ok_and(|one| one.is_authority())
    }

    fn certificate_text(&self, der: &[u8]) -> Result<SamlCertificateText, String> {
        let read = Certificate::from_der(der).and_then(|one| text(&one));
        read.map_err(|why| why.to_string())
    }

    fn unfit_of_theirs(&self, sent: &TheirSamlChange) -> Vec<SamlUnfit> {
        // What stands in where nothing was sent.
        const FITS: &str = "https://login.example.com/";
        let whole = |them: Option<&String>, sign_in: Option<&String>| {
            let login = Login::new(SetUp {
                id: OutsideLoginId::new(),
                them: them.map_or(FITS, String::as_str),
                sign_in: sign_in.map_or(FITS, String::as_str),
                certificates: Vec::new(),
                us: FITS,
                back_to: FITS,
                address_in: None,
                name_in: None,
            });
            // That none is there is looked at after all of this.
            login.err().filter(|why| *why != Fault::NoCertificate)
        };
        let attribute = |name: &Option<Option<String>>| {
            let name = name.as_ref().and_then(Option::as_ref);
            let is_unfit = name.is_some_and(|name| !is_name(name));
            is_unfit.then_some(Fault::UnfitAttribute)
        };
        let faults = [
            ("issuer", whole(sent.issuer.as_ref(), None)),
            ("sign_in_address", whole(None, sent.sign_in.as_ref())),
            ("address_attribute", attribute(&sent.address_in)),
            ("name_attribute", attribute(&sent.name_in)),
        ];
        let unfit = |(field, why): (&'static str, Option<Fault>)| {
            let detail = why?.to_string();
            Some(SamlUnfit { field, detail })
        };
        faults.into_iter().filter_map(unfit).collect()
    }

    fn read_theirs(&self, metadata: &str) -> Result<TheirSaml, String> {
        let said = Theirs::read(metadata).map_err(|why| why.to_string())?;
        let certificates: Result<_, _> = said.certificates.iter().map(theirs).collect();
        Ok(TheirSaml {
            issuer: Some(said.id),
            sign_in: Some(said.sign_in),
            certificates: certificates.map_err(|why| why.to_string())?,
            ..TheirSaml::default()
        })
    }

    fn fetch<'a>(
        &'a self,
        address: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        self.reads.metadata_at(address)
    }
}

fn text(certificate: &Certificate) -> Result<SamlCertificateText, Refusal> {
    Ok(SamlCertificateText {
        pem: certificate.pem()?,
        fingerprint: certificate.fingerprint(),
        ends_at: certificate.ends()?,
    })
}

fn theirs(certificate: &Certificate) -> Result<TheirCertificate, Refusal> {
    Ok(TheirCertificate {
        der: certificate.der().to_vec(),
        fingerprint: certificate.fingerprint(),
        key: certificate.key()?,
        ends_at: certificate.ends()?,
        added_at: None,
        last_signed_at: None,
        last_tried_by: None,
        signs_people_in: false,
        key_may_be_known: false,
        added_by: None,
    })
}

/// Which setting it is about.
fn field(connection: &SamlConnection, why: Unfit) -> &'static str {
    let is_too_long = |text: &str| text.len() > LONGEST_SAML_URI;
    let mut addresses = connection.addresses.iter();
    match why {
        Unfit::Saml(Refusal::UnfitAppId) => "id",
        Unfit::Saml(
            Refusal::NoCertificate | Refusal::UnfitCertificate | Refusal::TooManyCertificates,
        ) => "certificates",
        Unfit::Saml(Refusal::UnfitAttribute | Refusal::AttributeTwice)
        | Unfit::TooManyAttributes => "attributes",
        Unfit::UnfitQualifier => "naming",
        Unfit::TooLong if is_too_long(&connection.id) => "id",
        Unfit::TooLong if !addresses.any(|one| is_too_long(&one.address)) => "naming",
        Unfit::Saml(_) | Unfit::AddressTwice | Unfit::TooLong => "addresses",
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        LONGEST_SAML_URI, SamlAttribute, SamlNameFormat, SamlNameFrom, SamlNaming, SamlSigned,
        SamlSource,
    };

    use super::*;

    struct Nothing;

    impl ReadsMetadata for Nothing {
        fn metadata_at<'a>(
            &'a self,
            _: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
            Box::pin(async { Err("Nobody is reached here.".to_owned()) })
        }
    }

    fn setup() -> Setup<Nothing> {
        let ring = KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap();
        Setup {
            ring: Arc::new(ring),
            reads: Nothing,
        }
    }

    fn connection() -> SamlConnection {
        SamlConnection {
            id: "https://wiki.example.com".to_owned(),
            addresses: vec![SamlAddress {
                address: "https://wiki.example.com/saml".to_owned(),
                number: None,
            }],
            certificates: Vec::new(),
            checks_requests: false,
            naming: SamlNaming {
                format: SamlNameFormat::Email,
                from: SamlNameFrom::Address,
                within: None,
                meant_for: None,
            },
            attributes: Vec::new(),
            signed: SamlSigned::Both,
            answers_anyway: false,
        }
    }

    #[test]
    fn what_does_not_fit_names_the_setting() {
        let setup = setup();
        setup.fits(&connection()).unwrap();
        let long = format!("https://wiki.example.com/{}", "a".repeat(LONGEST_SAML_URI));
        let attribute = |name: &str| SamlAttribute {
            name: name.to_owned(),
            from: SamlSource::Name,
        };
        let of = |change: &dyn Fn(&mut SamlConnection)| {
            let mut one = connection();
            change(&mut one);
            setup.fits(&one).unwrap_err().field
        };
        for (field, change) in [
            (
                "id",
                &(|one: &mut SamlConnection| one.id = String::new())
                    as &dyn Fn(&mut SamlConnection),
            ),
            ("id", &|one| one.id.clone_from(&long)),
            ("addresses", &|one| one.addresses.clear()),
            ("addresses", &|one| {
                one.addresses[0].address = "wiki".to_owned()
            }),
            ("addresses", &|one| {
                one.addresses[0].address.clone_from(&long)
            }),
            ("addresses", &|one| {
                let same = one.addresses[0].clone();
                one.addresses.push(same);
            }),
            ("certificates", &|one| one.checks_requests = true),
            ("naming", &|one| one.naming.within = Some("a b".to_owned())),
            ("naming", &|one| one.naming.meant_for = Some(long.clone())),
            ("attributes", &|one| one.attributes = vec![attribute("")]),
            ("attributes", &|one| {
                one.attributes = vec![attribute("a"); 2]
            }),
        ] {
            assert_eq!(of(change), field);
        }
    }

    /// Refusal R68: what would send people somewhere over http, or with half an address, is refused before it is kept.
    #[test]
    fn what_no_server_of_theirs_could_be_reached_with_names_the_setting() {
        let setup = setup();
        let nothing = TheirSamlChange::default();
        assert_eq!(setup.unfit_of_theirs(&nothing), []);
        let text = |text: &str| Some(text.to_owned());
        let sent = TheirSamlChange {
            issuer: text("urn:northwind"),
            sign_in: text("https://sso.northwind.example/in?of=people"),
            certificates: Some(Vec::new()),
            address_in: Some(text("mail")),
            name_in: Some(None),
            ..TheirSamlChange::default()
        };
        assert_eq!(setup.unfit_of_theirs(&sent), []);
        for sign_in in [
            "http://sso.northwind.example/in",
            "sso.northwind.example",
            "https://sso.northwind.example/in?SAMLRequest=a",
        ] {
            let all = TheirSamlChange {
                issuer: text("a b"),
                sign_in: text(sign_in),
                address_in: Some(text("")),
                name_in: Some(text("a\nb")),
                ..TheirSamlChange::default()
            };
            let unfit = setup.unfit_of_theirs(&all);
            let fields: Vec<_> = unfit.iter().map(|one| one.field).collect();
            let each = [
                "issuer",
                "sign_in_address",
                "address_attribute",
                "name_attribute",
            ];
            assert_eq!(fields, each, "{sign_in}");
        }
    }

    #[test]
    fn a_servers_metadata_reads_as_what_a_login_is_set_up_with() {
        const NORTHWIND: &str = include_str!("../../../tests/saml/metadata/northwind.xml");
        let setup = setup();
        let read = setup.read_theirs(NORTHWIND).unwrap();
        let sent = TheirSamlChange {
            issuer: read.issuer.clone(),
            sign_in: read.sign_in.clone(),
            ..TheirSamlChange::default()
        };
        assert!(sent.issuer.is_some() && sent.sign_in.is_some());
        assert_eq!(setup.unfit_of_theirs(&sent), []);
        let one = &read.certificates[0];
        let text = setup.certificate_text(&one.der).unwrap();
        assert_eq!(setup.their_certificate(&text.pem).as_ref(), Ok(one));
        assert_ne!(one.key, one.fingerprint);
        // No app's, nor ours.
        assert!(setup.read_theirs("<EntityDescriptor/>").is_err());
        assert!(setup.their_certificate("a key").is_err());
    }

    /// Refusal R29. A certificate that is not of its own key is shown to nobody.
    #[test]
    fn only_a_certificate_whose_private_half_opens_is_told() {
        let (setup, other) = (setup(), setup());
        let (organization, now) = (OrganizationId::new(), OffsetDateTime::now_utc());
        let row = |new: NewSamlKey, state| SamlKey {
            id: new.id,
            state,
            since: now,
            certificate: new.certificate,
            ends_at: new.ends_at,
            private_key: new.private_key,
        };
        let new = |setup: &Setup<Nothing>| setup.new_key(organization, now).unwrap();
        let keys = |active, next| {
            let active = row(active, hallkeep_core::SamlKeyState::Active);
            let next = row(next, hallkeep_core::SamlKeyState::Next);
            SamlKeys::new(
                "https://login.example.com",
                organization,
                active,
                Some(next),
            )
        };
        let told = |keys: &SamlKeys| {
            let told = setup.told(keys);
            told.into_iter().map(|(id, _)| id).collect::<Vec<_>>()
        };
        let both = keys(new(&setup), new(&setup));
        let ids = [both.active().id, both.beside().unwrap().id];
        assert_eq!(told(&both), ids);
        let one = keys(new(&setup), new(&other));
        assert_eq!(told(&one), [one.active().id]);
        let one = keys(new(&other), new(&setup));
        assert_eq!(told(&one), [one.beside().unwrap().id]);
        assert_eq!(told(&keys(new(&other), new(&other))), []);

        // What is shown reads again as the same.
        let (_, text) = setup.told(&both).remove(0);
        let read = setup.certificate(&text.pem).unwrap();
        assert_eq!(read.fingerprint, text.fingerprint);
        assert_eq!(read.der, both.active().certificate);
    }
}
