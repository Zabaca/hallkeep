//! OpenID Connect as far as others than the crate `oidc` know of it: where an app finds its parts,
//! which the API tells whoever adds an app, and what `oidc` reads and keeps.

use std::future::Future;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::provisioning::compared;
use crate::{
    AccessStorage, AppId, AppSessionId, CameFrom, Event, Granted, Mention, OrganizationId,
    PersonId, RequestId, SessionId,
};

/// The addresses under an issuer. Only the first is the standard's. The others are in what it answers,
/// and never change, since apps keep them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OidcAddresses {
    pub discovery: String,
    pub authorization: String,
    pub token: String,
    pub userinfo: String,
    pub keys: String,
    pub sign_out: String,
    pub revocation: String,
    pub introspection: String,
}

impl OidcAddresses {
    pub const DISCOVERY: &str = "/.well-known/openid-configuration";
    pub const AUTHORIZATION: &str = "/oauth/authorize";
    pub const TOKEN: &str = "/oauth/token";
    pub const USERINFO: &str = "/oauth/userinfo";
    pub const KEYS: &str = "/oauth/keys";
    pub const SIGN_OUT: &str = "/oauth/sign-out";
    pub const REVOCATION: &str = "/oauth/revoke";
    pub const INTROSPECTION: &str = "/oauth/introspect";

    /// `issuer` is the stored one, which has no slash at the end.
    pub fn of(issuer: &str) -> Self {
        let at = |path| format!("{issuer}{path}");
        Self {
            discovery: at(Self::DISCOVERY),
            authorization: at(Self::AUTHORIZATION),
            token: at(Self::TOKEN),
            userinfo: at(Self::USERINFO),
            keys: at(Self::KEYS),
            sign_out: at(Self::SIGN_OUT),
            revocation: at(Self::REVOCATION),
            introspection: at(Self::INTROSPECTION),
        }
    }
}

/// An app, as what comes from it is held against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectedApp {
    pub app: Mention<AppId>,
    /// The organization it belongs to, which has its own id for each person.
    pub owner: OrganizationId,
    pub client_id: String,
    /// The hash of its secret. None for an app that cannot keep one.
    pub secret: Option<[u8; 32]>,
    pub pkce_required: bool,
    /// Those of its list, and its front check's.
    pub redirect_addresses: Vec<String>,
    /// Where someone may be sent back to who signed out by way of the app.
    pub logout_addresses: Vec<String>,
    /// Whether the scopes for groups and roles count for the ID token too, and not only for userinfo.
    pub groups_in_id_token: bool,
    /// The same for the scopes `profile` and `email`.
    pub profile_in_id_token: bool,
    /// Whether it gets a refresh token when it asks for the scope `offline_access`.
    pub offline_access: bool,
}

/// This machine, as an app on it may name it. The name `localhost` is not here: it can be made to
/// mean another machine (RFC 8252, 8.3).
const THIS_MACHINE: [&str; 2] = ["http://127.0.0.1", "http://[::1]"];

/// Whether an app that has these addresses may have people sent to this one. It is compared as the text
/// it is, and never taken apart, because a browser and a server do not take every address apart in the
/// same way.
///
/// An app without a secret, which is what `public` says, runs on the person's own machine and takes
/// whatever port is free, so for it alone the port of [`THIS_MACHINE`] is not compared (RFC 8252, 7.3).
pub fn may_return_to(registered: &[String], public: bool, sent: &str) -> bool {
    registered.iter().any(|registered| {
        registered == sent
            || public && without_port(registered).is_some_and(|one| without_port(sent) == Some(one))
    })
}

/// The address as it is to be registered: without the port, where that is not compared.
pub fn to_register(sent: &str, public: bool) -> String {
    let free = without_port(sent).filter(|_| public);
    free.map_or_else(
        || sent.to_owned(),
        |(machine, path)| format!("{machine}{path}"),
    )
}

/// The two sides of the port in an address on this machine. None for any other address.
pub(crate) fn without_port(address: &str) -> Option<(&str, &str)> {
    THIS_MACHINE.iter().find_map(|machine| {
        let rest = address.strip_prefix(machine)?;
        let after = match rest.strip_prefix(':') {
            Some(port) => {
                let after = port.trim_start_matches(|letter: char| letter.is_ascii_digit());
                port.strip_suffix(after)?.parse::<u16>().ok()?;
                after
            }
            None => rest,
        };
        (after.is_empty() || after.starts_with(['/', '?'])).then_some((*machine, after))
    })
}

/// The names of the claims an app is to get in each place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimsAsked {
    pub id_token: Vec<String>,
    pub userinfo: Vec<String>,
}

/// A code to give to an app, and what the app sent when it asked.
#[derive(Clone, Debug)]
pub struct NewCode {
    pub hash: [u8; 32],
    pub expires_at: OffsetDateTime,
    /// Exactly as it was sent.
    pub redirect_address: String,
    pub code_challenge: Option<String>,
    pub nonce: Option<String>,
    pub scopes: Vec<String>,
    pub claims: ClaimsAsked,
    /// The pending request that it answers, with the hash of its browser's cookie. It is over then.
    pub answers: Option<(RequestId, [u8; 32])>,
    /// Whether the person can be asked something first.
    pub may_ask: bool,
}

/// What came of [`Connections::issue_code`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeIssued {
    Issued,
    /// The person was signed out or disabled since, and the pending request is still there.
    SessionOver,
    /// The pending request was answered already.
    RequestOver,
    /// What let them in was taken away in that moment: the app was removed or closed to their
    /// organization, or their membership ended. Nothing was kept, and the decision asked again says
    /// which it is.
    Changed,
    /// The app asks for their address, and they have not said yet that the one which the organization shows is
    /// theirs, nor in this session that they go on without it. Nothing was kept, and the pending request is still there.
    AddressNotSaid,
}

/// The sign-in to an app that a code is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeOf {
    pub person: PersonId,
    /// The one they came through.
    pub organization: OrganizationId,
    /// What the app knows the sign-in by.
    pub sid: Uuid,
}

/// Who sent a request that was wrong, as far as it is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameAs {
    pub person: PersonId,
    /// The one they came through, or the one they could have come through when the request was wrong
    /// before that was settled. Someone who could come through none is not told to any.
    pub through: OrganizationId,
}

/// A sign-in to an app with what the app was given for it, which each token for it is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSignIn {
    pub of: CodeOf,
    pub app_session: AppSessionId,
    /// Read in the same moment.
    pub profile: Profile,
    pub scopes: Vec<String>,
    pub claims: ClaimsAsked,
}

/// A code as it is stored, once it is used up. What was sent with it is still to be held against it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeRow {
    pub sign_in: AppSignIn,
    pub redirect_address: String,
    pub code_challenge: Option<String>,
    pub nonce: Option<String>,
    /// Whether it is written down that the app gets people in. When not, and this one does get in, see
    /// [`Connections::app_worked`].
    pub is_app_known_to_work: bool,
}

/// What came of [`Connections::take_code`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodeTaken {
    Taken(Box<CodeRow>),
    Unknown,
    /// It is not touched, so that no app can spoil another's.
    OfAnotherApp(CodeOf),
    Expired(CodeOf),
    /// It was used before. What came of that has now ended.
    Used(CodeOf),
    /// The sign-in that it was for had ended before.
    Over(CodeOf),
}

/// A sign-in to an app that was found by what the app knows it by, over or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownSignIn {
    pub person: PersonId,
    pub app_session: AppSessionId,
    /// The session that it hangs on, or hung on when it ended. None when that is gone.
    pub session: Option<SessionId>,
    pub profile: Profile,
    /// Whether the app came to userinfo with a token of it. None when nobody looked.
    pub asked_userinfo: Option<bool>,
    /// What of [`Profile::addresses`] the app was not told yet, as far as it is written down.
    pub untold: Vec<String>,
}

/// What an app can be told of a person beside their groups and roles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// What the app knows them by: what it called them before it came to Hallkeep, or else the id that its owner
    /// has for them. None before they first signed in to an app of it.
    pub subject: Option<String>,
    /// As the organization calls them that they came through.
    pub name: String,
    /// Their first and last name as that organization has them, and none of another. None where it has
    /// none: there is no empty one.
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    /// The one that this organization shows, when they have shown it to be theirs. Otherwise the first
    /// that they have, and never one that only an organization wrote.
    pub address: Option<String>,
    /// What they signed in as at the login server that they came from. Only for an app that was told it there, and
    /// of those who came to it with one: another could be read as somebody else there.
    pub name_there: Option<String>,
}

impl Profile {
    /// Each part of it that is an address, by the claim that tells it: also an id from elsewhere, or a name, that is
    /// itself one.
    pub fn addresses(&self) -> impl Iterator<Item = (&'static str, &str)> {
        let parts = [
            ("sub", &self.subject),
            ("email", &self.address),
            ("preferred_username", &self.name_there),
        ];
        let parts = parts.into_iter();
        let parts = parts.filter_map(|(claim, one)| Some((claim, one.as_deref()?)));
        parts.filter(|(_, one)| compared(one).is_some())
    }
}

/// What the crate `oidc` needs of the database.
pub trait Connections: AccessStorage {
    /// The same storage, for what an app asks that has shown who it is. That waits in a line of the app,
    /// and never in that of a person, which others stand in. When it is one already, it stays the first
    /// app's.
    fn asked_by(&self, app: AppId) -> Self
    where
        Self: Sized;

    /// The same storage, for one request that asks for several things about someone. It waits for its
    /// turn once, before the first, and has it until [`decide_again`](crate::decide_again), which is the
    /// last. So what the first of them used up is not lost for want of a turn for the next.
    fn in_one_turn(&self) -> Self
    where
        Self: Sized;

    /// Which organization they last opened the app through, to put it first where they are asked which. It
    /// is theirs alone, and nothing is decided by it.
    fn last_chosen(
        &self,
        person: PersonId,
        app: AppId,
    ) -> impl Future<Output = Result<Option<OrganizationId>, Self::Error>> + Send;

    fn connected_app(
        &self,
        client_id: &str,
    ) -> impl Future<Output = Result<Option<ConnectedApp>, Self::Error>> + Send;

    /// Whether an app that is turned on has a redirect address on this origin.
    fn is_origin_of_an_app(
        &self,
        origin: &str,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// Keeps a code for whoever was let in, together with their sign-in to the app and the entry in
    /// the audit log. The person gets their id with the app's owner if they have none yet.
    fn issue_code(
        &self,
        granted: Granted,
        code: &NewCode,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<CodeIssued, Self::Error>> + Send;

    /// Uses up a code that this app sent. Of any number of tries at once, one gets it. Any other ends
    /// what came of it. `owner` is the organization that the app belongs to, for the profile.
    ///
    /// It says nothing of whether the person may still open the app: ask
    /// [`decide_again`](crate::decide_again) after this, and after everything else that is read.
    fn take_code(
        &self,
        app: AppId,
        owner: OrganizationId,
        hash: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<CodeTaken, Self::Error>> + Send;

    /// Notes that somebody got into an app at this time, the first ever or the first after it failed. It is
    /// to be written down after they were answered, and only while [`CodeRow::is_app_known_to_work`] says
    /// that it is not there.
    fn app_worked(
        &self,
        app: AppId,
        owner: OrganizationId,
        at: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Whose code this is, if it is one of this app's. It is not used up. This is for the log only: an
    /// app that has not shown who it is is told nothing of it.
    fn code_of(
        &self,
        app: AppId,
        hash: [u8; 32],
    ) -> impl Future<Output = Result<Option<CodeOf>, Self::Error>> + Send;

    /// Ends a sign-in to an app, and with it all that rests on it.
    fn end_app_session(
        &self,
        person: PersonId,
        app_session: AppSessionId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// The sign-in that an app of `owner` knows by this id, ended or not, and what can be told of the
    /// person.
    fn app_session(
        &self,
        sid: Uuid,
        owner: OrganizationId,
    ) -> impl Future<Output = Result<Option<KnownSignIn>, Self::Error>> + Send;

    /// Notes that the app came to userinfo with a token of this sign-in, which is told to whoever wonders
    /// why the app knows no address: see [`Attempted::asked_userinfo`](crate::Attempted).
    fn asked_userinfo(
        &self,
        person: PersonId,
        app_session: AppSessionId,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Writes down that the app of this sign-in is told these addresses, before it is. The app goes by them
    /// from then on: an account in it that has one can be this person's, whatever they show later (refusal R40).
    fn addresses_told(
        &self,
        person: PersonId,
        app_session: AppSessionId,
        addresses: &[String],
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Who someone is to an app of `owner` when they come `through` an organization. Before that is decided
    /// there is no address in it.
    fn profile(
        &self,
        person: PersonId,
        session: SessionId,
        owner: OrganizationId,
        app: AppId,
        through: Option<OrganizationId>,
    ) -> impl Future<Output = Result<Profile, Self::Error>> + Send;

    /// Writes down an [`Event::AppRequestRefused`] or an [`Event::RefreshReplayed`], in the log of the
    /// app's owner, or where the app is not known, in no organization's. `person` is named in it if
    /// the owner knows them as a member and they did not come through another organization.
    ///
    /// When they did, it is in the log of that one as well, which knows who it was and not what the app
    /// sent or has registered: that is its owner's.
    ///
    /// `from` counts for whoever is not known. When there was too much of it, it is only counted, but for
    /// what ended a sign-in ([`EndedBy`](crate::EndedBy)): of that there is one for each.
    fn app_request_refused(
        &self,
        owner: Option<OrganizationId>,
        person: Option<CameAs>,
        event: &Event,
        reference: &str,
        from: Option<CameFrom>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Apps keep these addresses, so a change here breaks them.
    #[test]
    fn the_addresses_are_these() {
        let made = OidcAddresses::of("https://login.example.com");
        let expected = OidcAddresses {
            discovery: "https://login.example.com/.well-known/openid-configuration".to_owned(),
            authorization: "https://login.example.com/oauth/authorize".to_owned(),
            token: "https://login.example.com/oauth/token".to_owned(),
            userinfo: "https://login.example.com/oauth/userinfo".to_owned(),
            keys: "https://login.example.com/oauth/keys".to_owned(),
            sign_out: "https://login.example.com/oauth/sign-out".to_owned(),
            revocation: "https://login.example.com/oauth/revoke".to_owned(),
            introspection: "https://login.example.com/oauth/introspect".to_owned(),
        };
        assert_eq!(made, expected);
    }
}
