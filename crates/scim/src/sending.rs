//! What is sent and what comes back. Nothing here opens a connection.

use std::fmt;
use std::future::Future;

use url::Url;
use zeroize::Zeroizing;

/// The most that is read of one answer: a page of a list, with all that an app says of a person.
pub const LONGEST_ANSWER: usize = 1024 * 1024;

/// What the app lets us in with. It is shown nowhere: `Debug` says only that there is one.
#[derive(Clone)]
pub struct Token(Zeroizing<String>);

impl Token {
    pub fn new(token: impl Into<String>) -> Self {
        Self(Zeroizing::new(token.into()))
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

/// One request to an app, whole. `Debug` leaves out the token, what stands behind `?` in the address, and
/// what is sent, since the last two hold somebody's address.
#[derive(Clone)]
pub struct Request {
    pub method: Method,
    /// Below the address that the app was set up with, always.
    pub address: Url,
    /// For the header `Authorization`, as [`Request::authorization`] writes it.
    pub(crate) token: Token,
    /// For the headers `Accept` and, where there is a body, `Content-Type`.
    pub media_type: &'static str,
    pub body: Option<String>,
}

impl Request {
    /// The value of the header `Authorization`. It is a secret.
    pub fn authorization(&self) -> Zeroizing<String> {
        Zeroizing::new(format!("Bearer {}", self.token.0.as_str()))
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} {}", self.method, self.address.path())
    }
}

/// What an app answered. Nothing of it is trusted, so `Debug` shows the number alone.
#[derive(Clone)]
pub struct Answer {
    pub status: u16,
    /// The header `Retry-After` as it came.
    pub retry_after: Option<String>,
    pub body: Vec<u8>,
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Answer {}", self.status)
    }
}

/// Why there is no answer. Whether the app did what it was asked is not known then, except with
/// [`NotSent::Address`], so whoever asked looks before asking again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotSent {
    /// It is an address that Hallkeep does not send to, such as one in a private network. Nothing was
    /// sent.
    Address,
    /// It was not reached, took too long, or stopped in the middle.
    NoAnswer,
    /// The answer is longer than [`LONGEST_ANSWER`].
    TooMuch,
}

/// Sends a request to an app and gives back the answer, whatever its number.
///
/// Whoever does it follows no redirect, since the token would go along, tries nothing a second time, reads
/// no more than [`LONGEST_ANSWER`], and ends by itself when no answer comes.
pub trait Sends: Sync {
    fn send(&self, request: Request) -> impl Future<Output = Result<Answer, NotSent>> + Send;
}
