//! Limits on what anybody may try without having shown who they are (refusal R25, ticket 10b).
//!
//! Every place that takes such a try asks first, and says afterwards when it was a good one. What
//! is asked is counted at once, so that many tries at the same moment do not all get past.

use std::future::Future;
use std::net::IpAddr;

use time::{Duration, OffsetDateTime};

use crate::Storage;

/// Where a request comes from: the address of its connection, unless the operator has named a proxy
/// that may say otherwise. The program puts it with each request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CameFrom(pub IpAddr);

/// The address of the connection itself, whatever a proxy said: whoever is on the other end of it,
/// which is the proxy where there is one. Only for finding out whether that is a proxy of ours (15).
/// For who asks there is [`CameFrom`]. The program puts it with each request too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectedFrom(pub IpAddr);

/// What is tried. What only leaves something behind (a passkey asked for, a sign-in begun, the page
/// about access, a code sent) never "works": it is counted each time. A failure at one holds back
/// nothing else, so nobody loses their passkey to a stranger who guesses passwords.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Try {
    /// Asking for a passkey, which leaves a row until it is answered.
    PasskeyAsked,
    PasskeyAnswered,
    /// Opening a setup link or a recovery link.
    Link,
    /// Beginning a sign-in to an app or the console, which leaves a row until it is over.
    SignInBegun,
    /// Looking at the page that says why someone was not let in.
    NoAccessPage,
    /// A key that the API does not know.
    UnknownKey,
    /// An app showing its secret.
    AppSecret,

    // 12
    Password,
    EmailCodeSent,
    EmailCode,
    SecondStep,
    RecoveryCode,

    // 15
    ProxyKey,
}

impl Try {
    /// The name it is counted under.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PasskeyAsked => "passkey_asked",
            Self::PasskeyAnswered => "passkey_answered",
            Self::Link => "link",
            Self::SignInBegun => "sign_in_begun",
            Self::NoAccessPage => "no_access_page",
            Self::UnknownKey => "unknown_key",
            Self::AppSecret => "app_secret",
            Self::Password => "password",
            Self::EmailCodeSent => "email_code_sent",
            Self::EmailCode => "email_code",
            Self::SecondStep => "second_step",
            Self::RecoveryCode => "recovery_code",
            Self::ProxyKey => "proxy_key",
        }
    }
}

/// One try. It has no `Debug`, because `about` can be somebody's address.
#[derive(Clone, Copy)]
pub struct Attempt<'a> {
    pub what: Try,
    /// Whom or what it is about, as it was sent: an address, a client id, the hash of a key. The
    /// same whether that exists or not. Only its hash is kept.
    pub about: Option<&'a [u8]>,
    /// None where it is not known, as in a test without a connection.
    pub from: Option<CameFrom>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "a try that has to wait must not be looked at"]
pub enum MayTry {
    Now,
    /// Not before this has passed. Say so, and look at nothing.
    After(Duration),
}

pub trait Tries: Storage {
    /// Whether to look at this try, which counts it as one that failed.
    fn may_try(
        &self,
        attempt: Attempt<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<MayTry, Self::Error>> + Send;

    /// The try was a good one, so it does not count against anybody.
    fn it_worked(
        &self,
        attempt: Attempt<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failure at one would hold back another that is counted under the same name.
    #[test]
    fn each_try_is_counted_under_a_name_of_its_own() {
        let all = [
            Try::PasskeyAsked,
            Try::PasskeyAnswered,
            Try::Link,
            Try::SignInBegun,
            Try::NoAccessPage,
            Try::UnknownKey,
            Try::AppSecret,
            Try::Password,
            Try::EmailCodeSent,
            Try::EmailCode,
            Try::SecondStep,
            Try::RecoveryCode,
            Try::ProxyKey,
        ];
        let mut names = all.map(Try::as_str);
        names.sort_unstable();
        assert!(names.is_sorted_by(|one, next| one < next), "{names:?}");
    }
}
