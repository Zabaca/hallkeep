//! Refresh tokens, and the ends of sign-ins to apps (ticket 11).

use std::future::Future;

use time::{Duration, OffsetDateTime};

use crate::{AppId, AppSessionId, AppSignIn, CodeOf, OrganizationId, PersonId, Storage};

/// For how long after its first use a refresh token gets the same answer again, as long as the token
/// in that answer was not used. An app that lost the answer asks once more, mostly when it has waited
/// for ten seconds or so. After that, whoever sends it is taken for a thief or for a victim of one.
///
/// It gives a thief nothing that lasts. They and the app then have the same next token, and whichever
/// of them uses it more than a moment after the other is found out.
pub const ASKED_TWICE_WITHIN: Duration = Duration::seconds(30);

/// A refresh token to keep. The token itself is with the app alone.
#[derive(Clone, Copy, Debug)]
pub struct NewRefresh {
    pub hash: [u8; 32],
    /// What the one after it is made with.
    pub salt: [u8; 32],
}

/// What came of [`Tokens::refresh`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refreshed {
    /// The next token is made of the one that was sent and this salt, and is kept already. Of any
    /// number of tries at once, all get the same.
    Given(Box<AppSignIn>, [u8; 32]),
    Unknown,
    /// It is not touched, so that no app can spoil another's.
    OfAnotherApp(CodeOf),
    Expired(CodeOf),
    /// It was used before, and not a moment ago. The sign-in, with all that was given for it, has now
    /// ended.
    Replayed(CodeOf),
    /// The sign-in had ended before.
    Over(CodeOf),
}

/// A refresh token as it is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshRow {
    pub app: AppId,
    pub of: CodeOf,
    pub app_session: AppSessionId,
    pub scopes: Vec<String>,
    pub expires_at: OffsetDateTime,
    /// Whether it was not used, and its sign-in has not ended.
    pub is_unused: bool,
}

/// What `oidc` needs of the database for them.
pub trait Tokens: Storage {
    /// Keeps the first refresh token of a sign-in to an app. False when the sign-in has ended since,
    /// and then there is none.
    fn give_refresh_token(
        &self,
        sign_in: &AppSignIn,
        new: NewRefresh,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// Uses up a refresh token that this app sent, and keeps the one that takes its place, whose hash
    /// `next` makes of the salt of the one that was sent. `salt` is for the new one. `owner` is the
    /// organization that the app belongs to, for the profile.
    ///
    /// As with [`Connections::take_code`](crate::Connections::take_code), ask
    /// [`decide_again`](crate::decide_again) last of all.
    fn refresh(
        &self,
        app: AppId,
        owner: OrganizationId,
        hash: [u8; 32],
        next: impl Fn(&[u8; 32]) -> [u8; 32] + Send + Sync,
        salt: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Refreshed, Self::Error>> + Send;

    /// Ends a sign-in to an app because the app says so, and writes that down for the organization that
    /// the person came through. False when it had ended before.
    fn sign_out_of_app(
        &self,
        person: PersonId,
        app_session: AppSessionId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// A refresh token of any app, looked at and left as it is.
    fn refresh_token(
        &self,
        hash: [u8; 32],
    ) -> impl Future<Output = Result<Option<RefreshRow>, Self::Error>> + Send;
}
