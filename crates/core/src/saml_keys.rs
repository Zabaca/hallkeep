//! What an organization signs its SAML answers with (ticket 32).
//!
//! Every app that signs people in by SAML knows the organization's login by an id and a certificate, and
//! somebody typed both into it. So the id never changes, and a certificate is changed in three steps that
//! an admin takes when they like: another key is made ready beside the one that signs, the apps are told
//! of its certificate, and then it signs. The one before stays beside it, so that there is a way back,
//! until somebody ends it.
//!
//! Most apps hold one certificate alone, so nobody can give all of them the next one at the same moment.
//! Whoever goes over can therefore have the apps that are there stay with the key from before. Each is then
//! answered with that one until somebody says that it has the new certificate.

use std::fmt;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::{Acting, AppId, Mention, OrganizationId, Ref, SamlKeyId, Storage};

/// So long before a certificate ends, somebody is told. Each app has to be told of the next one by hand.
pub const SAML_KEY_TOLD_AHEAD: Duration = Duration::days(60);

/// So many apps are named to whoever goes over to another key. The rest is a number.
pub const SAML_APPS_NAMED: usize = 10;

/// The apps that use SAML and that somebody has, or ever had. Each needs the certificate of the key that signs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlGiven {
    /// By title, up to [`SAML_APPS_NAMED`].
    pub apps: Vec<Mention<AppId>>,
    /// How many there are beside them.
    #[serde(default)]
    pub more: usize,
}

/// What a key is for at this moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SamlKeyState {
    /// It signs, for every app that does not stay with the one before.
    Active,
    /// It has signed nothing yet.
    Next,
    /// It signed before, and can again. It still does for the apps that stay with it.
    Former,
}

/// For whom a key is to sign from now on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SamlSignsFor {
    /// For every app, at once.
    Every,
    /// For those that are added after this. Each one that is there stays with the key that it is answered with.
    New,
    /// For this app, which has its certificate. The others are answered as they were.
    App(Ref<AppId>),
}

/// A key as its row says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlKey {
    pub id: SamlKeyId,
    pub state: SamlKeyState,
    /// When it entered its state.
    pub since: OffsetDateTime,
    /// As DER. Whoever can write to the database can put another one here, and every app that takes it lets
    /// them in as anybody. So it is shown and told only through `saml-sign-in`'s `certificates`, which
    /// holds it against the private half.
    pub certificate: Vec<u8>,
    /// The last second that the certificate counts.
    pub ends_at: OffsetDateTime,
    pub private_key: SealedSamlKey,
}

/// A fingerprint as most programs show it, by which people tell one certificate from another.
pub fn shown_fingerprint(fingerprint: &[u8]) -> String {
    let two = |byte: &u8| format!("{byte:02X}");
    let two: Vec<_> = fingerprint.iter().map(two).collect();
    two.join(":")
}

/// The private half, sealed with the key ring for this organization and this key alone.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedSamlKey(pub Vec<u8>);

impl fmt::Debug for SealedSamlKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SealedSamlKey")
    }
}

/// What apps know an organization's login by, which is where its metadata is as well. It is so before there is
/// a key. `origin` is the installation's.
pub fn saml_login_id(origin: &str, organization: OrganizationId) -> String {
    format!("{origin}{}", login_at(organization))
}

/// Where apps send people to, by the id of the login.
pub fn saml_signs_in_at(id: &str) -> String {
    format!("{id}/sign-in")
}

fn login_at(organization: OrganizationId) -> String {
    format!("/saml/{organization}")
}

/// Where somebody opens an app with SAML from a page of ours, without having been at the app.
pub fn saml_app_opens_at(owner: OrganizationId, app: AppId) -> String {
    format!("{}/open/{app}", login_at(owner))
}

/// What apps know an organization's login by, all of it from one moment. The store puts it together from
/// one organization's rows, and nobody can exchange a part of it afterwards.
///
/// ```compile_fail,E0451
/// # use hallkeep_core::SamlKeys;
/// fn with_the_id_of_another(own: SamlKeys, other: SamlKeys) -> SamlKeys {
///     SamlKeys { id: other.id().to_owned(), ..own }
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlKeys {
    organization: OrganizationId,
    id: String,
    active: SamlKey,
    beside: Option<SamlKey>,
    staying: Vec<Mention<AppId>>,
}

impl SamlKeys {
    /// `origin` is the installation's. The id is made from the organization, for which the private half is
    /// sealed as well: with another organization's id, it does not open.
    pub fn new(
        origin: &str,
        organization: OrganizationId,
        active: SamlKey,
        beside: Option<SamlKey>,
    ) -> Self {
        Self {
            organization,
            id: saml_login_id(origin, organization),
            active,
            beside,
            staying: Vec::new(),
        }
    }

    /// With the apps that are still answered with the key beside the one that signs, by their titles.
    #[must_use]
    pub fn with_staying(self, staying: Vec<Mention<AppId>>) -> Self {
        Self { staying, ..self }
    }

    pub fn organization(&self) -> OrganizationId {
        self.organization
    }

    /// What SAML calls the entity id. It is an address with nothing in it that an admin can change.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The one that signs for every app that is not among [`Self::staying`].
    pub fn active(&self) -> &SamlKey {
        &self.active
    }

    /// The one that is to sign after it, or that did before. Apps are told of it too.
    pub fn beside(&self) -> Option<&SamlKey> {
        self.beside.as_ref()
    }

    /// The apps that are answered with the key from before.
    pub fn staying(&self) -> &[Mention<AppId>] {
        &self.staying
    }

    /// The one key that this app is answered with. An app that stays is never answered with the other one, also
    /// when its own is of no use: it was not told of it, and somebody who has that key could be why.
    pub fn signs_for(&self, app: AppId) -> Option<&SamlKey> {
        if self.staying.iter().any(|one| one.id == app) {
            self.beside()
        } else {
            Some(self.active())
        }
    }

    /// Whether it is time to go over to another key, or past it. Apps that look at the certificate let
    /// nobody in once it has ended.
    pub fn ends_soon(&self, now: OffsetDateTime) -> bool {
        self.active.ends_at - now <= SAML_KEY_TOLD_AHEAD
    }
}

/// A key that was just made, and is good for this organization alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewSamlKey {
    pub organization: OrganizationId,
    pub id: SamlKeyId,
    pub certificate: Vec<u8>,
    pub ends_at: OffsetDateTime,
    pub private_key: SealedSamlKey,
}

/// Why something was not done with a key. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SamlKeyFailure {
    /// The organization has no app that signs people in by SAML, and never had one.
    NoneYet,
    /// It has no such key, or no more.
    NotThere,
    /// There is one beside the one that signs already.
    AlreadyBeside,
    /// It is the one that signs.
    Signs,
    /// It still signs for these apps, by their titles.
    SignsFor(Vec<String>),
    /// It has signed nothing yet, so it is let sign for new apps before it is for one that is there.
    NotBegun,
    /// Its certificate has ended.
    Over,
}

/// The keys that organizations sign with, as the store keeps them.
pub trait SamlLogins: Storage {
    /// None while there is no key.
    fn saml_keys(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<Option<SamlKeys>, Self::Error>> + Send;

    /// To sign in the name of this organization, and to tell apps of it.
    fn saml_signing(
        &self,
        organization: OrganizationId,
    ) -> impl Future<Output = Result<Option<SamlKeys>, Self::Error>> + Send;

    /// Takes the organization's first key, which signs at once. When there is one, `new` is dropped.
    fn begin_saml(
        &self,
        by: &Acting,
        new: &NewSamlKey,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<SamlKeys, Self::Error>> + Send;

    /// Puts a key beside the one that signs.
    fn add_next_saml_key(
        &self,
        by: &Acting,
        new: &NewSamlKey,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<SamlKeys, Self::Error>> + Send;

    /// Which apps need this certificate once the key signs for these: those that somebody was given and that are
    /// answered with the other key now.
    fn saml_given(
        &self,
        by: &Acting,
        key: SamlKeyId,
        signs_for: &SamlSignsFor,
    ) -> impl Future<Output = Result<SamlGiven, Self::Error>> + Send;

    /// From now on this key signs for these apps. For every one or the new ones, the one that did stays beside
    /// it. Nothing happens when it is so already.
    fn sign_with_saml_key(
        &self,
        by: &Acting,
        key: SamlKeyId,
        signs_for: &SamlSignsFor,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<SamlKeys, Self::Error>> + Send;

    /// Removes the key beside the one that signs, for good. No app may stay with it.
    fn end_saml_key(
        &self,
        by: &Acting,
        key: SamlKeyId,
    ) -> impl Future<Output = Result<SamlKeys, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn key(ends_at: OffsetDateTime) -> SamlKey {
        SamlKey {
            id: SamlKeyId::new(),
            state: SamlKeyState::Active,
            since: datetime!(2027-01-10 12:00 UTC),
            certificate: vec![1],
            ends_at,
            private_key: SealedSamlKey(vec![1]),
        }
    }

    #[test]
    fn a_certificate_that_ends_is_told_of_sixty_days_ahead_and_until_it_is_changed() {
        let ends_at = datetime!(2032-01-09 12:00 UTC);
        let keys = |active, beside| {
            SamlKeys::new(
                "https://login.example.com",
                OrganizationId::new(),
                active,
                beside,
            )
        };
        let one = keys(key(ends_at), None);
        assert_eq!(one.beside(), None);
        let second = Duration::SECOND;
        assert!(!one.ends_soon(ends_at - SAML_KEY_TOLD_AHEAD - second));
        assert!(one.ends_soon(ends_at - SAML_KEY_TOLD_AHEAD));
        assert!(one.ends_soon(ends_at + second));
        // One that is ready changes nothing until it signs, and one that signed before is no matter.
        let later = ends_at + Duration::days(1000);
        let next = key(later);
        let two = keys(key(ends_at), Some(next.clone()));
        assert_eq!(two.beside(), Some(&next));
        assert!(two.ends_soon(ends_at));
        assert!(!keys(key(later), Some(key(ends_at))).ends_soon(ends_at));
    }

    #[test]
    fn an_organization_is_known_by_an_id_of_its_own() {
        let of = |organization| {
            let active = key(datetime!(2032-01-09 12:00 UTC));
            SamlKeys::new("https://login.example.com", organization, active, None)
        };
        let (a, b) = (OrganizationId::new(), OrganizationId::new());
        assert_eq!(of(a).id(), format!("https://login.example.com/saml/{a}"));
        assert_ne!(of(a).id(), of(b).id());
        assert_eq!(of(a).organization(), a);
    }

    #[test]
    fn a_fingerprint_is_shown_as_other_programs_show_it() {
        assert_eq!(shown_fingerprint(&[0, 0x0a, 0xff]), "00:0A:FF");
    }

    #[test]
    fn a_sealed_key_is_not_printed() {
        assert_eq!(format!("{:?}", SealedSamlKey(vec![77; 3])), "SealedSamlKey");
    }
}
