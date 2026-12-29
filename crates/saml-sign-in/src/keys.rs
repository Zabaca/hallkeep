//! What an organization signs with: made, sealed, and opened again.

use hallkeep_core::{
    AppId, NewSamlKey, OrganizationId, SamlKey, SamlKeyId, SamlKeys, SealedSamlKey,
};
use hallkeep_keys::{KeyRing, LibraryFailed, OpenError, Place, Purpose, Sealed};
use hallkeep_saml::{Certificate, NewKey, OurMetadata, Refusal, Signer};
use time::OffsetDateTime;

/// Where neither the ring nor the row comes back.
const ANOTHER: &str = "Without that, if it is the key that signs, make another key ready, add its certificate at each app and go over to it. If it is the one beside, end it.";

/// Why a key of an organization is of no use now. Nothing that an app or a person does causes it.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("Key {} for SAML does not open: {}", .key, mend(.source))]
    Closed { key: SamlKeyId, source: OpenError },
    #[error(
        "Key {key} for SAML cannot be used: {source} Find out who can write to the database, and restore the row of the key from a backup. {ANOTHER}"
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
            "it was sealed with ring key {missing}, which is not in the key ring here. Put that line back into the key ring and restart Hallkeep. {ANOTHER}"
        ),
        OpenError::Damaged => format!(
            "it was changed, or moved here from another row. Find out who can write to the database, and restore the row of the key from a backup. {ANOTHER}"
        ),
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
    let made = NewKey::make(&id.to_string(), now).map_err(|_| KeyError::NotMade)?;
    let sealed = ring.seal(&place(organization, id), made.private_key.expose())?;
    Ok(NewSamlKey {
        organization,
        id,
        certificate: made.certificate.der().to_vec(),
        ends_at: made.certificate.ends().map_err(|_| KeyError::NotMade)?,
        private_key: SealedSamlKey(sealed.as_bytes().to_vec()),
    })
}

/// Opens what the organization signs with for this app, and nothing else: there is no other way to a signer,
/// and where the app's own key does not open it gets no answer by the other one, of which it may not have been
/// told. The id, the key and the certificate are of one organization, or
/// it does not open: the key is sealed for the organization that the id is made from, and has to be the one
/// in the certificate.
pub fn open(ring: &KeyRing, keys: &SamlKeys, app: AppId) -> Result<Signer, KeyError> {
    open_with_certificate(ring, keys, app).map(|(signer, _)| signer)
}

/// The same, with the certificate that the app needs for what it signs.
pub fn open_with_certificate(
    ring: &KeyRing,
    keys: &SamlKeys,
    app: AppId,
) -> Result<(Signer, Certificate), KeyError> {
    // An app stays only with a key that is there: the store holds the two together.
    let key = keys.signs_for(app).ok_or(KeyError::NotMade)?;
    opened(ring, keys, key)
}

/// The certificates of an organization that apps may be told of. There is always one.
#[derive(Debug)]
pub struct Certificates<'a> {
    /// The one that signs, unless that one is left out.
    pub first: (&'a SamlKey, Certificate),
    pub second: Option<(&'a SamlKey, Certificate)>,
    /// Why the other one is not told of. For the log, and for whoever looks at the keys.
    pub left_out: Option<KeyError>,
}

/// The one way from the rows to a certificate that somebody is shown or an app is told of. One whose
/// private half does not open, or is not its own, is left out: it could be anybody's who can write to the
/// database, and an app that took it would let them in as whomever they like.
pub fn certificates<'a>(ring: &KeyRing, keys: &'a SamlKeys) -> Result<Certificates<'a>, KeyError> {
    let held = |key: &'a SamlKey| opened(ring, keys, key).map(|(_, own)| (key, own));
    let (first, second, left_out) = match (held(keys.active()), keys.beside().map(held)) {
        (Ok(active), None) => (active, None, None),
        (Ok(active), Some(Ok(beside))) => (active, Some(beside), None),
        (Ok(one), Some(Err(why))) | (Err(why), Some(Ok(one))) => (one, None, Some(why)),
        (Err(why), None | Some(Err(_))) => return Err(why),
    };
    Ok(Certificates {
        first,
        second,
        left_out,
    })
}

/// What the organization's login says of itself to apps, which send people to `sign_in`. With both
/// certificates, so that an app which reads them goes on through a change in either direction. Beside it
/// comes why one of them is left out.
///
/// An app that takes one alone takes the first. While apps stay with the key from before, that is the first, or
/// such an app would be out as soon as it reads this again, though nobody changed anything of it.
pub fn metadata(
    ring: &KeyRing,
    keys: &SamlKeys,
    sign_in: &str,
) -> Result<(String, Option<KeyError>), KeyError> {
    let told = certificates(ring, keys)?;
    let (key, active) = &told.first;
    let beside = told.second.as_ref().map(|(_, beside)| beside);
    let (first, next) = match beside {
        Some(beside) if !keys.staying().is_empty() => (beside, Some(active)),
        beside => (active, beside),
    };
    let ours = OurMetadata {
        id: keys.id(),
        sign_in,
        certificate: first,
        next,
    };
    let written = ours.write().map_err(|source| KeyError::Unfit {
        key: key.id,
        source,
    })?;
    Ok((written, told.left_out))
}

/// One of the two, held against its own private half.
fn opened(
    ring: &KeyRing,
    keys: &SamlKeys,
    key: &SamlKey,
) -> Result<(Signer, Certificate), KeyError> {
    let sealed = Sealed::from_bytes(key.private_key.0.clone());
    let private_key = ring
        .open(&place(keys.organization(), key.id), &sealed)
        .map_err(|source| KeyError::Closed {
            key: key.id,
            source,
        })?;
    let unfit = |source| KeyError::Unfit {
        key: key.id,
        source,
    };
    let certificate = Certificate::from_der(&key.certificate).map_err(unfit)?;
    let signer = Signer::open(keys.id(), private_key.expose(), &certificate).map_err(unfit)?;
    Ok((signer, certificate))
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use hallkeep_core::{Mention, SamlKeyState};
    use time::Duration;
    use time::macros::datetime;

    use super::*;

    const ORIGIN: &str = "https://login.example.com";
    const SIGN_IN: &str = "https://login.example.com/saml/sign-in";
    const NOW: OffsetDateTime = datetime!(2027-01-10 12:00 UTC);

    fn ring() -> KeyRing {
        KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap()
    }

    fn row(new: &NewSamlKey, state: SamlKeyState) -> SamlKey {
        SamlKey {
            id: new.id,
            state,
            since: NOW,
            certificate: new.certificate.clone(),
            ends_at: new.ends_at,
            private_key: new.private_key.clone(),
        }
    }

    /// As the store would give it, if this row of `key` were the organization's, with the certificate of
    /// another and what is sealed of a third.
    fn signing(
        organization: OrganizationId,
        key: &NewSamlKey,
        certificate: &NewSamlKey,
        sealed: &NewSamlKey,
    ) -> SamlKeys {
        let active = SamlKey {
            certificate: certificate.certificate.clone(),
            private_key: sealed.private_key.clone(),
            ..row(key, SamlKeyState::Active)
        };
        SamlKeys::new(ORIGIN, organization, active, None)
    }

    /// Refusals R29 and R37.
    #[test]
    fn a_key_opens_for_its_own_organization_its_own_row_and_with_its_own_certificate() {
        let ring = ring();
        let (a, b) = (OrganizationId::new(), OrganizationId::new());
        let of_a = new_key(&ring, a, NOW).unwrap();
        let of_b = new_key(&ring, b, NOW).unwrap();
        let next = new_key(&ring, a, NOW).unwrap();

        let signer = open(&ring, &signing(a, &of_a, &of_a, &of_a), AppId::new()).unwrap();
        assert_eq!(signer.id(), format!("{ORIGIN}/saml/{a}"));

        let damaged = |key| KeyError::Closed {
            key,
            source: OpenError::Damaged,
        };
        let refused = |keys: &SamlKeys| open(&ring, keys, AppId::new()).unwrap_err();
        // A's row under B's id, whatever else of it is A's.
        assert_eq!(refused(&signing(b, &of_a, &of_a, &of_a)), damaged(of_a.id));
        // A's row with what was sealed for B, and with what was sealed for A's next.
        for other in [&of_b, &next] {
            assert_eq!(refused(&signing(a, &of_a, &of_a, other)), damaged(of_a.id));
        }
        // The certificate of another one is refused, or every app would refuse every answer.
        for other in [&of_b, &next] {
            let unfit = KeyError::Unfit {
                key: of_a.id,
                source: Refusal::AnotherKey,
            };
            assert_eq!(refused(&signing(a, &of_a, other, &of_a)), unfit);
        }
        let elsewhere = open(
            &self::ring(),
            &signing(a, &of_a, &of_a, &of_a),
            AppId::new(),
        )
        .unwrap_err();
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

    fn app() -> Mention<AppId> {
        Mention {
            id: AppId::new(),
            name: "notes".to_owned(),
            title: "Notes".to_owned(),
        }
    }

    /// Refusal R61. The key of another app is no way round the one that an app stays with, also when that one is
    /// lost: the app was not told of the other.
    #[test]
    fn an_app_that_stays_is_answered_with_its_own_key_or_not_at_all() {
        let (ring, lost) = (ring(), ring());
        let organization = OrganizationId::new();
        let now = new_key(&ring, organization, NOW).unwrap();
        for (made_with, opens) in [(&ring, true), (&lost, false)] {
            let before = new_key(made_with, organization, NOW).unwrap();
            let stays = app();
            let keys = SamlKeys::new(
                ORIGIN,
                organization,
                row(&now, SamlKeyState::Active),
                Some(row(&before, SamlKeyState::Former)),
            )
            .with_staying(vec![stays.clone()]);
            let der = |app| {
                let (_, certificate) = open_with_certificate(&ring, &keys, app)?;
                Ok::<_, KeyError>(certificate.der().to_vec())
            };
            assert_eq!(der(AppId::new()).unwrap(), now.certificate);
            match der(stays.id) {
                Ok(own) => assert!(opens && own == before.certificate),
                Err(why) => {
                    assert!(!opens);
                    assert_eq!(why.code(), "saml_key_closed");
                    assert!(why.to_string().contains(&before.id.to_string()), "{why}");
                }
            }
        }
    }

    /// An app that keeps one certificate alone keeps the first, and nobody is out because of what they read again.
    #[test]
    fn metadata_begins_with_the_key_from_before_while_an_app_stays_with_it() {
        let ring = ring();
        let organization = OrganizationId::new();
        let [before, now] = [(); 2].map(|()| new_key(&ring, organization, NOW).unwrap());
        for (staying, first, second) in [(vec![app()], &before, &now), (Vec::new(), &now, &before)]
        {
            let keys = SamlKeys::new(
                ORIGIN,
                organization,
                row(&now, SamlKeyState::Active),
                Some(row(&before, SamlKeyState::Former)),
            )
            .with_staying(staying);
            let written = metadata(&ring, &keys, SIGN_IN).unwrap().0;
            let written: String = written.split_whitespace().collect();
            let at = |key: &NewSamlKey| written.find(&STANDARD.encode(&key.certificate)).unwrap();
            assert!(at(first) < at(second));
        }
    }

    #[test]
    fn metadata_names_the_organizations_own_id_and_both_certificates() {
        let ring = ring();
        let organization = OrganizationId::new();
        let [one, two] = [(); 2].map(|()| new_key(&ring, organization, NOW).unwrap());
        let written = |beside: Option<&NewSamlKey>| {
            let beside = beside.map(|key| row(key, SamlKeyState::Next));
            let active = row(&one, SamlKeyState::Active);
            let keys = SamlKeys::new(ORIGIN, organization, active, beside);
            let (written, left_out) = metadata(&ring, &keys, SIGN_IN).unwrap();
            assert_eq!(left_out, None);
            written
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

    /// Refusal R37. Whichever of the two it is, and never metadata without a certificate.
    #[test]
    fn a_certificate_that_is_not_its_keys_own_is_told_to_nobody() {
        let (ours, theirs) = (ring(), ring());
        let organization = OrganizationId::new();
        let own = [(); 2].map(|()| new_key(&ours, organization, NOW).unwrap());
        let forged = new_key(&theirs, organization, NOW).unwrap();
        let [one, two] = &own;
        // Sealed with a ring that is lost, or by somebody else; our own key under a certificate of theirs.
        let exchanged = NewSamlKey {
            certificate: forged.certificate.clone(),
            ..two.clone()
        };
        for (bad, code) in [(&forged, "saml_key_closed"), (&exchanged, "saml_key_unfit")] {
            for (active, beside) in [(one, bad), (bad, one)] {
                let keys = SamlKeys::new(
                    ORIGIN,
                    organization,
                    row(active, SamlKeyState::Active),
                    Some(row(beside, SamlKeyState::Next)),
                );
                let told = certificates(&ours, &keys).unwrap();
                assert_eq!((told.first.0.id, told.second.is_none()), (one.id, true));
                assert_eq!(told.first.1.der(), one.certificate);
                let why = told.left_out.unwrap();
                assert!(why.to_string().contains(&bad.id.to_string()), "{why}");
                assert_eq!(why.code(), code);
                let (written, left_out) = metadata(&ours, &keys, SIGN_IN).unwrap();
                assert_eq!(left_out, Some(why));
                let written: String = written.split_whitespace().collect();
                assert!(written.contains(&STANDARD.encode(&one.certificate)));
                assert!(!written.contains(&STANDARD.encode(&bad.certificate)));
            }
            let active = row(bad, SamlKeyState::Active);
            for beside in [None, Some(row(&forged, SamlKeyState::Next))] {
                let keys = SamlKeys::new(ORIGIN, organization, active.clone(), beside);
                assert_eq!(certificates(&ours, &keys).unwrap_err().code(), code);
                assert_eq!(metadata(&ours, &keys, SIGN_IN).unwrap_err().code(), code);
            }
        }
    }

    #[test]
    fn what_is_wrong_with_a_key_is_said_with_what_to_do() {
        let ring = ring();
        let organization = OrganizationId::new();
        let new = new_key(&ring, organization, NOW).unwrap();
        let nonsense = NewSamlKey {
            certificate: b"nonsense".to_vec(),
            ..new.clone()
        };
        let unfit = open(
            &ring,
            &signing(organization, &new, &nonsense, &new),
            AppId::new(),
        )
        .unwrap_err();
        let good = signing(organization, &new, &new, &new);
        let closed = open(&self::ring(), &good, AppId::new()).unwrap_err();
        assert_eq!(unfit.code(), "saml_key_unfit");
        for error in [unfit, closed] {
            let said = error.to_string();
            assert!(said.contains(&new.id.to_string()), "{said}");
            assert!(said.contains("make another key ready"), "{said}");
            assert!(said.contains("If it is the one beside, end it."), "{said}");
        }
    }
}
