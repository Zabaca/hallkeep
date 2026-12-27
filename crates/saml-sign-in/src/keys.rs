//! What an organization signs with: made, sealed, and opened again.

use hallkeep_core::{
    NewSamlKey, OrganizationId, SamlKey, SamlKeyId, SamlKeys, SamlSigning, SealedSamlKey,
};
use hallkeep_keys::{KeyRing, LibraryFailed, OpenError, Place, Purpose, Sealed};
use hallkeep_saml::{Certificate, NewKey, OurMetadata, Refusal, Signer};
use time::OffsetDateTime;

/// Why an organization cannot sign its answers now. Nothing that an app or a person does causes it.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("Key {} for SAML does not open: {}", .key, mend(.source))]
    Closed { key: SamlKeyId, source: OpenError },
    #[error(
        "Key {key} for SAML cannot be used: {source} Restore its row from a backup. Without one, make another key ready, add its certificate at each app and go over to it."
    )]
    Unfit { key: SamlKeyId, source: Refusal },
    /// The machine has no randomness or no memory left.
    #[error("A key for SAML could not be made. Try again.")]
    NotMade,
}

impl KeyError {
    /// A name for programs, which never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Closed { .. } => "saml_key_closed",
            Self::Unfit { .. } => "saml_key_unfit",
            Self::NotMade => "saml_key_not_made",
        }
    }
}

impl From<LibraryFailed> for KeyError {
    fn from(_: LibraryFailed) -> Self {
        Self::NotMade
    }
}

/// What to do about one that does not open. Nobody can type it in again, but there can be another.
fn mend(source: &OpenError) -> String {
    match source {
        OpenError::MissingKey { missing } => format!(
            "it was sealed with ring key {missing}, which is not in the key ring here. Put that line back into the key ring and restart Hallkeep. If it is lost for good, make another key ready, add its certificate at each app and go over to it."
        ),
        OpenError::Damaged => "it was changed, or moved here from another row. Restore its row from a backup. Without one, make another key ready, add its certificate at each app and go over to it.".to_owned(),
    }
}

/// The organization is its owner, so that no other's rows hold a key that opens there.
fn place(organization: OrganizationId, key: SamlKeyId) -> Place {
    Place {
        purpose: Purpose::SamlKey,
        owner: organization.as_uuid(),
        row: key.as_uuid(),
    }
}

/// A new key for this organization, sealed. It can take a second on a slow machine, so no transaction is
/// open meanwhile, and nothing else waits on its thread.
pub fn new_key(
    ring: &KeyRing,
    organization: OrganizationId,
    now: OffsetDateTime,
) -> Result<NewSamlKey, KeyError> {
    let id = SamlKeyId::new();
    let made = NewKey::make(now).map_err(|_| KeyError::NotMade)?;
    let sealed = ring.seal(&place(organization, id), made.private_key.expose())?;
    Ok(NewSamlKey {
        organization,
        id,
        certificate: made.certificate.der().to_vec(),
        ends_at: made.certificate.ends().map_err(|_| KeyError::NotMade)?,
        private_key: SealedSamlKey(sealed.as_bytes().to_vec()),
    })
}

/// Opens what the organization signs with. The id, the key and the certificate are of one organization, or
/// it does not open: the key is sealed for the organization that the id is made from, and has to be the one
/// in the certificate.
pub fn open(ring: &KeyRing, signing: &SamlSigning) -> Result<Signer, KeyError> {
    let keys = &signing.keys;
    let key = keys.active().id;
    let sealed = Sealed::from_bytes(signing.private_key.0.clone());
    let private_key = ring
        .open(&place(keys.organization(), key), &sealed)
        .map_err(|source| KeyError::Closed { key, source })?;
    let certificate = certificate(keys.active())?;
    Signer::open(keys.id(), private_key.expose(), &certificate)
        .map_err(|source| KeyError::Unfit { key, source })
}

/// What the organization's login says of itself to apps, which send people to `sign_in`. With both
/// certificates, so that an app which reads them goes on through a change in either direction.
pub fn metadata(keys: &SamlKeys, sign_in: &str) -> Result<String, KeyError> {
    let active = certificate(keys.active())?;
    let beside = keys.beside().map(certificate).transpose()?;
    let ours = OurMetadata {
        id: keys.id(),
        sign_in,
        certificate: &active,
        next: beside.as_ref(),
    };
    let key = keys.active().id;
    ours.write()
        .map_err(|source| KeyError::Unfit { key, source })
}

fn certificate(key: &SamlKey) -> Result<Certificate, KeyError> {
    Certificate::from_der(&key.certificate).map_err(|source| KeyError::Unfit {
        key: key.id,
        source,
    })
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use hallkeep_core::SamlKeyState;
    use time::Duration;
    use time::macros::datetime;

    use super::*;

    const ORIGIN: &str = "https://login.example.com";
    const NOW: OffsetDateTime = datetime!(2027-01-10 12:00 UTC);

    fn ring() -> KeyRing {
        KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap()
    }

    fn public(new: &NewSamlKey, state: SamlKeyState) -> SamlKey {
        SamlKey {
            id: new.id,
            state,
            since: NOW,
            certificate: new.certificate.clone(),
            ends_at: new.ends_at,
        }
    }

    /// As the store would give it, if these rows were an organization's.
    fn signing(organization: OrganizationId, id: &NewSamlKey, of: &NewSamlKey) -> SamlSigning {
        let active = SamlKey {
            id: id.id,
            ..public(of, SamlKeyState::Active)
        };
        SamlSigning {
            keys: SamlKeys::new(ORIGIN, organization, active, None),
            private_key: id.private_key.clone(),
        }
    }

    /// Refusals R29 and R37.
    #[test]
    fn a_key_opens_for_its_own_organization_its_own_row_and_with_its_own_certificate() {
        let ring = ring();
        let (a, b) = (OrganizationId::new(), OrganizationId::new());
        let of_a = new_key(&ring, a, NOW).unwrap();
        let of_b = new_key(&ring, b, NOW).unwrap();
        let next = new_key(&ring, a, NOW).unwrap();

        let signer = open(&ring, &signing(a, &of_a, &of_a)).unwrap();
        assert_eq!(signer.id(), format!("{ORIGIN}/saml/{a}"));

        let damaged = |key| KeyError::Closed {
            key,
            source: OpenError::Damaged,
        };
        let refused = |signing: &SamlSigning| open(&ring, signing).unwrap_err();
        // A's row under B's id, whatever else of it is A's.
        assert_eq!(refused(&signing(b, &of_a, &of_a)), damaged(of_a.id));
        // A's row with what was sealed for B, and with what was sealed for A's next.
        for other in [&of_b, &next] {
            let moved = SamlSigning {
                private_key: other.private_key.clone(),
                ..signing(a, &of_a, &of_a)
            };
            assert_eq!(refused(&moved), damaged(of_a.id));
        }
        // The certificate of another one is refused, or every app would refuse every answer.
        for other in [&of_b, &next] {
            let unfit = KeyError::Unfit {
                key: of_a.id,
                source: Refusal::AnotherKey,
            };
            assert_eq!(refused(&signing(a, &of_a, other)), unfit);
        }
        let elsewhere = open(&self::ring(), &signing(a, &of_a, &of_a)).unwrap_err();
        assert_eq!(elsewhere.code(), "saml_key_closed");
    }

    #[test]
    fn a_new_key_is_kept_with_what_its_certificate_says_and_is_never_shown() {
        let ring = ring();
        let organization = OrganizationId::new();
        let new = new_key(&ring, organization, NOW).unwrap();
        let certificate = Certificate::from_der(&new.certificate).unwrap();
        assert_eq!(certificate.ends(), Ok(new.ends_at));
        assert!(new.ends_at > NOW + Duration::days(5 * 365 - 1));
        let place = place(organization, new.id);
        let sealed = Sealed::from_bytes(new.private_key.0.clone());
        let private = ring.open(&place, &sealed).unwrap();
        let inside = |bytes: &[u8]| {
            let part = &private.expose()[400..432];
            bytes.windows(part.len()).any(|some| some == part)
        };
        assert!(inside(private.expose()));
        assert!(!inside(&new.private_key.0) && !inside(&new.certificate));
        assert!(format!("{new:?}").contains("private_key: SealedSamlKey }"));
    }

    #[test]
    fn metadata_names_the_organizations_own_id_and_both_certificates() {
        let ring = ring();
        let organization = OrganizationId::new();
        let [one, two] = [(); 2].map(|()| new_key(&ring, organization, NOW).unwrap());
        let written = |beside: Option<&NewSamlKey>| {
            let beside = beside.map(|key| public(key, SamlKeyState::Next));
            let active = public(&one, SamlKeyState::Active);
            let keys = SamlKeys::new(ORIGIN, organization, active, beside);
            metadata(&keys, &format!("{}/sign-in", keys.id())).unwrap()
        };
        let at = |text: &str, key: &NewSamlKey| {
            let text: String = text.split_whitespace().collect();
            text.find(&STANDARD.encode(&key.certificate))
        };
        let (alone, both) = (written(None), written(Some(&two)));
        assert!(alone.contains(&format!("entityID=\"{ORIGIN}/saml/{organization}\"")));
        assert!(at(&alone, &one).is_some() && at(&alone, &two).is_none());
        // An app that reads one certificate alone takes the first.
        assert!(at(&both, &one).unwrap() < at(&both, &two).unwrap());
    }

    #[test]
    fn what_is_wrong_with_a_key_is_said_with_what_to_do() {
        let ring = ring();
        let organization = OrganizationId::new();
        let new = new_key(&ring, organization, NOW).unwrap();
        let mut nonsense = signing(organization, &new, &new);
        nonsense.keys = SamlKeys::new(
            ORIGIN,
            organization,
            SamlKey {
                certificate: b"nonsense".to_vec(),
                ..public(&new, SamlKeyState::Active)
            },
            None,
        );
        let unfit = open(&ring, &nonsense).unwrap_err();
        let closed = open(&self::ring(), &signing(organization, &new, &new)).unwrap_err();
        assert_eq!(unfit.code(), "saml_key_unfit");
        for error in [unfit, closed] {
            let said = error.to_string();
            assert!(said.contains(&new.id.to_string()), "{said}");
            assert!(said.contains("make another key ready"), "{said}");
        }
    }
}
