//! An app as it was saved, for `saml`; whether it can be saved so; and which of several a request is from.

use std::collections::HashSet;

use hallkeep_core::{
    LONGEST_SAML_URI, MOST_SAML_ATTRIBUTES, SamlAddress, SamlApp, SamlCertificate, SamlConnection,
};
use hallkeep_saml::{
    Address, AnswerAt, App, Certificate, Refusal, Requests, is_entity_id, is_name,
};

/// Why an app cannot be set up like this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unfit {
    #[error("{0}")]
    Saml(#[from] Refusal),
    #[error("The app has the same address twice.")]
    AddressTwice,
    #[error("An id or an address of the app is longer than {LONGEST_SAML_URI} bytes.")]
    TooLong,
    #[error(
        "Within what the names are unique, or for whom they are, has a space or letters that nobody sees."
    )]
    UnfitQualifier,
    #[error(
        "The app is told more than {MOST_SAML_ATTRIBUTES} attributes. Leave out those it does not use."
    )]
    TooManyAttributes,
}

/// Why no app is found for a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoApp {
    #[error("No app here has this id.")]
    Unknown,
    #[error("No app with this id has the address that the request asks to be answered at.")]
    NotRegistered,
    /// Any choice between them could send somebody to the wrong one.
    #[error(
        "Several apps have this id, and the request does not give the address that says which one it is from."
    )]
    Several,
}

/// The app as `saml` holds a request against it and answers it.
pub fn app(connection: &SamlConnection) -> Result<App, Refusal> {
    let addresses = connection.addresses.iter().map(|one| Address {
        address: one.address.clone(),
        number: one.number,
    });
    let requests = if connection.checks_requests {
        let certificates = connection.certificates.iter();
        let certificates = certificates.map(|one| Certificate::from_der(&one.der));
        Requests::Signed(certificates.collect::<Result<_, _>>()?)
    } else {
        Requests::Unchecked
    };
    App::new(&connection.id, addresses.collect(), requests)
}

/// Whether an app can be saved like this. What is not looked at here fails when somebody signs in.
pub fn fits(connection: &SamlConnection) -> Result<(), Unfit> {
    // Also of one that is not asked for: whoever turns the check on later finds them good.
    let certificates = connection.certificates.iter();
    let certificates = certificates.map(|one| Certificate::from_der(&one.der));
    let certificates: Vec<_> = certificates.collect::<Result<_, _>>()?;
    if certificates.len() > hallkeep_saml::MOST_CERTIFICATES {
        return Err(Refusal::TooManyCertificates.into());
    }
    app(connection)?;
    let mut addresses = HashSet::new();
    for SamlAddress { address, .. } in &connection.addresses {
        if address.len() > LONGEST_SAML_URI {
            return Err(Unfit::TooLong);
        }
        if !addresses.insert(address) {
            return Err(Unfit::AddressTwice);
        }
    }
    let naming = &connection.naming;
    let mut qualifiers = naming.within.iter().chain(&naming.meant_for);
    if !qualifiers.clone().all(|one| is_entity_id(one)) {
        return Err(Unfit::UnfitQualifier);
    }
    if connection.id.len() > LONGEST_SAML_URI || qualifiers.any(|one| one.len() > LONGEST_SAML_URI)
    {
        return Err(Unfit::TooLong);
    }
    if connection.attributes.len() > MOST_SAML_ATTRIBUTES {
        return Err(Unfit::TooManyAttributes);
    }
    let mut names = HashSet::new();
    for attribute in &connection.attributes {
        if !is_name(&attribute.name) {
            return Err(Refusal::UnfitAttribute.into());
        }
        if !names.insert(&attribute.name) {
            return Err(Refusal::AttributeTwice.into());
        }
    }
    Ok(())
}

/// A certificate of an app as it is saved, from the form that is stored (DER).
pub fn certificate(der: &[u8]) -> Result<SamlCertificate, Refusal> {
    let certificate = Certificate::from_der(der)?;
    Ok(SamlCertificate {
        der: certificate.der().to_vec(),
        fingerprint: certificate.fingerprint(),
    })
}

/// The one app that a request is from, of those that have the id in it. `apps` are of one organization, and
/// no two of them have an address in common.
///
/// A number says it only when there is one app: each counts its addresses for itself.
pub fn from_which<'a>(apps: &'a [SamlApp], asked: &AnswerAt) -> Result<&'a SamlApp, NoApp> {
    match (apps, asked) {
        ([], _) => Err(NoApp::Unknown),
        // Whether it has the address, `saml` looks at.
        ([one], _) => Ok(one),
        (several, AnswerAt::Address(address)) => {
            let mut has = several
                .iter()
                .filter(|one| one.connection.has_address(address));
            match (has.next(), has.next()) {
                (Some(one), None) => Ok(one),
                (None, _) => Err(NoApp::NotRegistered),
                (Some(_), Some(_)) => Err(NoApp::Several),
            }
        }
        (_, AnswerAt::First | AnswerAt::Number(_)) => Err(NoApp::Several),
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        AppId, Mention, OrganizationId, SamlAttribute, SamlNameFormat, SamlNameFrom, SamlNaming,
        SamlSigned, SamlSource,
    };
    use hallkeep_saml::NewKey;
    use time::OffsetDateTime;

    use super::*;

    const HERE: &str = "https://wiki.example.com/saml";
    const TWO: &str = "https://two.example.com/saml";

    fn at(address: &str) -> SamlAddress {
        SamlAddress {
            address: address.to_owned(),
            number: None,
        }
    }

    fn told(name: &str) -> SamlAttribute {
        SamlAttribute {
            name: name.to_owned(),
            from: SamlSource::Name,
        }
    }

    fn connection() -> SamlConnection {
        SamlConnection {
            id: "https://wiki.example.com".to_owned(),
            addresses: vec![at(HERE)],
            certificates: Vec::new(),
            checks_requests: false,
            naming: SamlNaming {
                format: SamlNameFormat::Email,
                from: SamlNameFrom::Address,
                within: None,
                meant_for: None,
            },
            attributes: vec![told("name")],
            signed: SamlSigned::Both,
            answers_anyway: false,
        }
    }

    fn a_certificate() -> SamlCertificate {
        let made = NewKey::make("test", OffsetDateTime::now_utc()).unwrap();
        certificate(made.certificate.der()).unwrap()
    }

    fn saved(connection: SamlConnection) -> SamlApp {
        SamlApp {
            app: Mention {
                id: AppId::new(),
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            owner: OrganizationId::new(),
            version: 1,
            connection,
        }
    }

    /// Whatever is saved can be answered. Refusal R34.
    #[test]
    fn what_no_answer_could_go_to_is_not_saved() {
        type Change = fn(&mut SamlConnection);
        let changes: [(Change, Unfit); 17] = [
            (|is| is.id = "a b".to_owned(), Refusal::UnfitAppId.into()),
            (|is| is.id = String::new(), Refusal::UnfitAppId.into()),
            // As many letters as the standard allows, and more bytes than an index holds.
            (|is| is.id = "é".repeat(600), Unfit::TooLong),
            (|is| is.addresses.clear(), Refusal::NoAddress.into()),
            (
                |is| is.addresses = vec![at("javascript:alert(1)")],
                Refusal::UnfitAddress.into(),
            ),
            (|is| is.addresses.push(at(HERE)), Unfit::AddressTwice),
            (
                |is| {
                    is.addresses = [HERE, TWO].map(at).to_vec();
                    for one in &mut is.addresses {
                        one.number = Some(1);
                    }
                },
                Refusal::NumberTwice.into(),
            ),
            (
                |is| is.checks_requests = true,
                Refusal::NoCertificate.into(),
            ),
            (
                |is| is.certificates = vec![a_certificate(); 11],
                Refusal::TooManyCertificates.into(),
            ),
            (
                |is| {
                    is.certificates.push(SamlCertificate {
                        der: b"none".to_vec(),
                        fingerprint: [0; 32],
                    });
                },
                Refusal::UnfitCertificate.into(),
            ),
            (
                |is| is.naming.within = Some("a b".to_owned()),
                Unfit::UnfitQualifier,
            ),
            (
                |is| is.naming.meant_for = Some(String::new()),
                Unfit::UnfitQualifier,
            ),
            (
                |is| is.naming.meant_for = Some("é".repeat(600)),
                Unfit::TooLong,
            ),
            (
                |is| is.attributes.push(told("name")),
                Refusal::AttributeTwice.into(),
            ),
            (
                |is| is.attributes.push(told("")),
                Refusal::UnfitAttribute.into(),
            ),
            (
                |is| is.attributes.push(told("a\u{200b}b")),
                Refusal::UnfitAttribute.into(),
            ),
            (
                |is| is.attributes = (0..51).map(|at| told(&at.to_string())).collect(),
                Unfit::TooManyAttributes,
            ),
        ];
        assert_eq!(fits(&connection()), Ok(()));
        for (at, (change, why)) in changes.into_iter().enumerate() {
            let mut is = connection();
            change(&mut is);
            assert_eq!(fits(&is), Err(why), "{at}");
        }
        let mut is = connection();
        is.addresses = vec![at(&format!("https://a.example.com/{}", "a".repeat(1003)))];
        assert_eq!(fits(&is), Err(Unfit::TooLong));

        let mut is = connection();
        is.certificates = vec![a_certificate(); 10];
        is.checks_requests = true;
        is.naming.within = Some("T1".to_owned());
        assert_eq!(fits(&is), Ok(()));
    }

    /// Refusal R34.
    #[test]
    fn a_request_is_from_one_app_or_from_none() {
        let with = |address: &str, number| {
            let mut is = connection();
            is.addresses = vec![SamlAddress {
                address: address.to_owned(),
                number,
            }];
            saved(is)
        };
        let (one, two) = (with(HERE, Some(1)), with(TWO, Some(2)));
        let both = [one.clone(), two.clone()];
        let address = |at: &str| AnswerAt::Address(at.to_owned());
        let every = [
            AnswerAt::First,
            AnswerAt::Number(2),
            address(HERE),
            address("x"),
        ];
        for asked in &every {
            assert_eq!(from_which(&[], asked), Err(NoApp::Unknown));
            assert_eq!(from_which(&both[..1], asked), Ok(&one));
        }
        assert_eq!(from_which(&both, &address(HERE)), Ok(&one));
        assert_eq!(from_which(&both, &address(TWO)), Ok(&two));
        for other in [
            "https://wiki.example.com/SAML",
            "https://wiki.example.com/saml/",
            "",
        ] {
            assert_eq!(
                from_which(&both, &address(other)),
                Err(NoApp::NotRegistered)
            );
        }
        assert_eq!(from_which(&both, &AnswerAt::First), Err(NoApp::Several));
        assert_eq!(from_which(&both, &AnswerAt::Number(2)), Err(NoApp::Several));
        // The database lets no two have one address. If it did, neither is taken.
        let same = [one.clone(), one];
        assert_eq!(from_which(&same, &address(HERE)), Err(NoApp::Several));
    }

    #[test]
    fn a_saved_app_is_answered_only_where_it_says() {
        let mut is = connection();
        is.addresses.push(SamlAddress {
            address: TWO.to_owned(),
            number: Some(7),
        });
        let app = app(&is).unwrap();
        assert_eq!(app.id(), is.id);
        assert_eq!(app.first_address().unwrap().address(), HERE);
        let seven = app.answer_at(&AnswerAt::Number(7)).unwrap();
        assert_eq!(seven.address(), TWO);
        assert!(app.address("https://evil.example.com/saml").is_err());
    }
}
