//! Apps that sign people in with SAML (ticket 32c). The routes come with 32e.

use hallkeep_core::{SamlConnection, SamlFailure, shown_fingerprint};

use serde::Serialize;
use utoipa::ToSchema;

use crate::approvals::words::whose_it_was;
use crate::plans::words::quoted;
use crate::problem::{Code, Fault, Problem};

/// How an app is connected with SAML.
#[derive(Serialize, ToSchema)]
#[schema(as = Saml)]
pub struct SamlShown {
    /// What the app calls itself: its entity id.
    #[schema(example = "https://notes.example.com")]
    id: String,
    /// Where the app takes answers (assertion consumer service). The first is used where a sign-in names none.
    addresses: Vec<SamlAddressShown>,
    /// SHA-256 of each certificate that the app signs its requests with.
    #[schema(example = json!([]))]
    certificates: Vec<String>,
    /// Whether each request has to be signed with the key of one of them.
    #[schema(example = false)]
    checks_requests: bool,
    naming: SamlNamingShown,
    /// What the app is told of a person beside their name.
    attributes: Vec<SamlAttributeShown>,
    /// Which parts of an answer are signed: `both`, `answer` or `assertion`.
    #[schema(example = "both")]
    signed: &'static str,
}

/// Where an app takes answers.
#[derive(Serialize, ToSchema)]
#[schema(as = SamlAddress)]
pub struct SamlAddressShown {
    #[schema(example = "https://notes.example.com/saml")]
    address: String,
    /// What the app's metadata calls it by.
    #[schema(required = true, example = json!(null))]
    number: Option<u16>,
}

/// What people are called at the app.
#[derive(Serialize, ToSchema)]
#[schema(as = SamlNaming)]
pub struct SamlNamingShown {
    /// `unspecified`, `email` or `persistent`.
    #[schema(example = "email")]
    format: &'static str,
    /// `address`, or `permanent_id`: the one that never changes.
    #[schema(example = "address")]
    from: &'static str,
    /// Within what the names are unique (`NameQualifier`).
    #[schema(required = true, example = json!(null))]
    within: Option<String>,
    /// For whom they are (`SPNameQualifier`).
    #[schema(required = true, example = json!(null))]
    meant_for: Option<String>,
}

/// Something that the app is told of a person.
#[derive(Serialize, ToSchema)]
#[schema(as = SamlAttribute)]
pub struct SamlAttributeShown {
    /// As the app wants it.
    #[schema(example = "email")]
    name: String,
    /// `permanent_id`, `address`, `name`, `given_name`, `family_name`, `groups` or `roles`.
    #[schema(example = "address")]
    from: &'static str,
}

impl From<SamlConnection> for SamlShown {
    fn from(saml: SamlConnection) -> Self {
        let addresses = saml.addresses.into_iter().map(|one| SamlAddressShown {
            address: one.address,
            number: one.number,
        });
        let attributes = saml.attributes.into_iter().map(|one| SamlAttributeShown {
            name: one.name,
            from: one.from.as_str(),
        });
        let certificates = saml.certificates.iter();
        Self {
            id: saml.id,
            addresses: addresses.collect(),
            certificates: certificates
                .map(|one| shown_fingerprint(&one.fingerprint))
                .collect(),
            checks_requests: saml.checks_requests,
            naming: SamlNamingShown {
                format: saml.naming.format.as_str(),
                from: saml.naming.from.as_str(),
                within: saml.naming.within,
                meant_for: saml.naming.meant_for,
            },
            attributes: attributes.collect(),
            signed: saml.signed.as_str(),
        }
    }
}

impl From<SamlFailure> for Problem {
    fn from(why: SamlFailure) -> Self {
        match why {
            SamlFailure::AnotherWay => Self::new(
                Code::AppNotSaml,
                "This app does not sign people in with SAML.",
                "Read the app to see how it does, or add another one that uses SAML.",
            ),
            SamlFailure::AddressTaken => Self::new(
                Code::SamlAddressTaken,
                "Another app with the same id has one of these addresses, or this one has it twice. A request could not be told to be of one of them.",
                "Give each address once, to the one app that takes answers there.",
            ),
            SamlFailure::AddressForm(usual) => {
                let fix = usual.map_or_else(
                    || {
                        "Give the whole address, beginning with https://, as the app shows it."
                            .to_owned()
                    },
                    |usual| {
                        format!(
                            "Write {}, and see that the app calls itself by just that too.",
                            quoted(&usual)
                        )
                    },
                );
                Fault::new(
                    "saml.addresses",
                    Code::ValueWrong,
                    "This address can be written in a plainer way that leads to the same place. In this one it could be another app's, and nobody would see it.",
                    fix,
                )
                .into()
            }
            SamlFailure::PersonIdTaken => Self::new(
                Code::SamlPersonIdTaken,
                "Somebody else is called this at the app, or something that an app can take for the same. They would be one person there.",
                "Find who has it in the list of this app's ids, and take it from them first if it is not theirs. If nobody has it there, it is somebody's address: they are called so where they have no id of their own.",
            ),
            SamlFailure::PersonIdWas(one) => Self::new(
                Code::SamlPersonIdWasTaken,
                whose_it_was(&quoted(&one.app.title), one.member, &one.was, |was| {
                    quoted(&was.name)
                }),
                format!(
                    "Make sure that this is what you want. Then send it again with everybody who had it in `was`: {}.",
                    one.was
                        .iter()
                        .map(|was| was.id.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ),
            SamlFailure::PersonIdElsewhere => Self::new(
                Code::SamlPersonIdElsewhere,
                "This id is in use at this app by somebody whom you cannot see, so it cannot be given to anybody here. Whoever has it is that person to the app.",
                "Give them another id. Whether this one is given up is for the admins of the organization that the other person belongs to.",
            ),
            SamlFailure::IdFixed => Self::new(
                Code::SamlIdFixed,
                "This app has people with an id of their own, or was said to be another account at its service. That was said of the app with this id, and would be wrong for another one.",
                "Take those ids from the people first. If it was said to be another account, or if there are too many ids, remove the app and add it again with the other id.",
            ),
            SamlFailure::PersonIdUnfit => Self::new(
                Code::SamlPersonIdUnfit,
                "Nobody can be called this. An id has up to 256 letters, and none that cannot be seen.",
                "Copy the id from the app again, without what stands around it.",
            ),
        }
    }
}
