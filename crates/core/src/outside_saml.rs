//! The way back from an organization's own server that speaks SAML (ticket 45, part e).
//!
//! The answer comes as a post of another site, for which a browser shows no cookie. So nobody knows by then who is
//! there: the answer is kept, and the browser sent on to where its cookie comes along. **A refused answer changes
//! nothing,** since anybody can post one.

use std::fmt;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    BegunOutside, BegunSignIn, BegunTry, CameFrom, MembershipId, OrganizationId, OutsideLoginId,
    OutsideLoginSettings, Storage,
};

/// A login at which somebody waits for an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlWaits {
    pub organization: OrganizationId,
    /// As it is set up now.
    pub login: OutsideLoginSettings,
}

/// An answer that holds, until the browser is back that it is for.
#[derive(Clone, PartialEq, Eq)]
pub struct SamlAnswer {
    /// What the sealed part is sealed for.
    pub id: Uuid,
    /// The SHA-256 of the value in the address that the browser is sent on to.
    pub value: [u8; 32],
    pub login: OutsideLoginId,
    /// The SHA-256 of the id of the request that it answers.
    pub request: [u8; 32],
    pub sealed: Vec<u8>,
}

/// A kept answer, with what was begun by the request that it answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlReturned {
    /// What the sealed part of the answer is sealed for.
    pub id: Uuid,
    pub sealed: Vec<u8>,
    pub begun: BegunOutside,
}

/// What of an answer is written down as it counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SamlCounts {
    /// The SHA-256 of the assertion's id.
    pub assertion: [u8; 32],
    /// From then on it is refused for its age.
    pub until: OffsetDateTime,
    /// The certificate that signed it, by its fingerprint.
    pub certificate: [u8; 32],
    /// Whose try it was. None for a sign-in.
    pub tried_by: Option<MembershipId>,
}

impl fmt::Debug for SamlAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SamlAnswer at {}", self.login)
    }
}

pub trait OutsideSaml: Storage {
    /// Keeps a try for [`BEGUN_LASTS`](crate::BEGUN_LASTS). Its `state` is the SHA-256 of the request's id.
    fn begin_saml_try(
        &self,
        begun: &BegunTry,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// The same for somebody who comes to sign in, of whom nothing is known.
    fn begin_saml_sign_in(
        &self,
        begun: &BegunSignIn,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// The login, while anybody waits for an answer there. A sign-in waits for as long as the login stays as it was
    /// then. It is asked before an answer is read.
    fn saml_waits(
        &self,
        login: OutsideLoginId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<SamlWaits>, Self::Error>> + Send;

    /// What was begun at this login by the request with this SHA-256 of its id, while it waits. It stays there.
    fn saml_begun(
        &self,
        login: OutsideLoginId,
        request: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<BegunOutside>, Self::Error>> + Send;

    /// Keeps an answer for as long as its request waits, in the place of the one before. False when nobody at that
    /// login waits for it.
    fn keep_saml_answer(
        &self,
        answer: &SamlAnswer,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// What is kept under this value. It stays there.
    fn saml_answer(
        &self,
        value: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<SamlReturned>, Self::Error>> + Send;

    /// Takes it out together with the request that waited, and writes the assertion down. **True for one who asks,
    /// and for nobody after them,** nor for an assertion that counted at this login before, nor for one signed by a
    /// certificate that was taken away since it was read.
    fn take_saml_answer(
        &self,
        value: [u8; 32],
        counts: &SamlCounts,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}
