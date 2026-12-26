//! Refresh tokens, and the ends of sign-ins to apps (ticket 11).

use std::future::Future;

use time::{Duration, OffsetDateTime};

use crate::{AppId, AppSessionId, AppSignIn, CodeOf, OrganizationId, PersonId, Storage};

/// For how long after its first use a refresh token gets the same answer again, as long as the token
/// in that answer was not used. An app that lost the answer asks once more, mostly when it has waited
/// for ten seconds or so. After that, whoever sends it is taken for a thief or for a victim of one.
///
/// It has a price. A thief who always sends a token within this time after the app has, and before the
/// app uses the next, gets what the app gets, and nobody finds out for as long as the sign-in lasts. A
/// thief who is later than that even once ends it. To answer only once would not find them either
/// without signing out honest apps: two workers of one app that refresh at the same moment look the
/// same.
pub const ASKED_TWICE_WITHIN: Duration = Duration::seconds(30);

/// For how long after that use the salt is kept: also for a request that came at the last moment, and
/// then waited for as long as any may. Without the salt an honest app would be taken for a thief.
pub const SALT_KEPT_FOR: Duration = ASKED_TWICE_WITHIN.saturating_add(Duration::seconds(20));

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
    /// The sign-in was over before.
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
    /// Whether it was not used, and the end of its sign-in was not written down.
    pub is_unused: bool,
}

/// What `oidc` needs of the database for them.
pub trait Tokens: Storage {
    /// Keeps the first refresh token of a sign-in to an app, of which only the hash is told. False when
    /// the sign-in has ended since, and then there is none.
    fn give_refresh_token(
        &self,
        sign_in: &AppSignIn,
        hash: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// Uses up a refresh token that this app sent, and keeps the one that takes its place, whose hash
    /// `next` makes of a salt: of this one, or of the one that was taken a moment ago for the same
    /// token. `owner` is the organization that the app belongs to, for the profile.
    ///
    /// The salt is forgotten when the next token is used, and otherwise by
    /// [`Tokens::forget_salts`]. Without it, nothing that is stored leads from a used token to the one
    /// that works.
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

    /// Forgets each salt that is older than [`SALT_KEPT_FOR`], and says how many there were.
    fn forget_salts(
        &self,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<u64, Self::Error>> + Send;

    /// Ends a sign-in to an app because the app says so, and writes that down for the organization that
    /// the person came through. False when it was over before.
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
