//! What is sent and what comes back. Nothing here opens a connection.

use std::fmt;
use std::future::Future;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use url::Url;
use url::form_urlencoded::byte_serialize;
use zeroize::Zeroizing;

use crate::Fault;

/// The most that is read of one answer: a server's document, its keys, or what it says of a person.
pub const LONGEST_ANSWER: usize = 256 * 1024;

/// The longest secret or token. Some servers put all that they know of somebody into one.
const LONGEST_SECRET: usize = 16 * 1024;

/// What Hallkeep proves itself with to an outside login. It is shown nowhere: `Debug` says only that
/// there is one.
#[derive(Clone)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(secret: impl Into<String>) -> Self {
        Self(Zeroizing::new(secret.into()))
    }

    /// Whether it can stand in a header, and nothing in it goes unseen.
    pub(crate) fn fits(&self) -> bool {
        (1..=LONGEST_SECRET).contains(&self.0.len())
            && self.0.bytes().all(|byte| byte.is_ascii_graphic())
    }

    pub(crate) fn shown(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// How a request shows whose it is.
#[derive(Clone)]
pub(crate) enum ShownBy {
    /// What anybody may read, such as a server's keys. Also where the secret is in the body, for a server
    /// that takes it nowhere else.
    Nothing,
    Us {
        client_id: String,
        secret: Secret,
    },
    /// The access token of the person who is signing in. It lives as long as this step.
    Person(Secret),
}

/// One request to an outside login, whole. `Debug` leaves out what it is shown by, what stands behind `?`
/// in the address, and what is sent.
#[derive(Clone)]
pub struct Request {
    pub method: Method,
    pub address: Url,
    pub(crate) shown_by: ShownBy,
    /// For the header `Accept`.
    pub accept: &'static str,
    /// A form, for the header `Content-Type: application/x-www-form-urlencoded`. It is a secret: the code
    /// is in it.
    pub form: Option<Zeroizing<String>>,
}

impl Request {
    /// The value of the header `Authorization`, where it has one. It is a secret.
    pub fn authorization(&self) -> Option<Zeroizing<String>> {
        match &self.shown_by {
            ShownBy::Nothing => None,
            ShownBy::Us { client_id, secret } => {
                // Each is written as in a form before the two are joined (RFC 6749, 2.3.1), or one with a
                // colon in it would be read as another.
                let written = |part: &str| byte_serialize(part.as_bytes()).collect::<String>();
                let id = written(client_id);
                let both = Zeroizing::new(format!("{id}:{}", *Zeroizing::new(written(&secret.0))));
                let both = Zeroizing::new(STANDARD.encode(both.as_bytes()));
                Some(Zeroizing::new(format!("Basic {}", *both)))
            }
            ShownBy::Person(token) => Some(Zeroizing::new(format!("Bearer {}", *token.0))),
        }
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} {}", self.method, self.address.path())
    }
}

/// What an outside login answered. Nothing of it is trusted, so `Debug` shows the number alone.
#[derive(Clone)]
pub struct Answer {
    pub status: u16,
    pub body: Zeroizing<Vec<u8>>,
}

impl Answer {
    /// That it is away, or is asked too much.
    pub(crate) fn is_their_fault(&self) -> bool {
        self.status == 429 || self.status >= 500
    }
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Answer {}", self.status)
    }
}

/// Why there is no answer.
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

/// Sends a request to an outside login and gives back the answer, whatever its number.
///
/// Whoever does it follows no redirect, since the secret would go along, tries nothing a second time, since
/// a code counts once, reads no more than [`LONGEST_ANSWER`], and ends by itself when no answer comes. A
/// server has to show a certificate for its name. Every request says who asks (`User-Agent`): GitHub's API
/// answers none that does not.
pub trait Sends: Sync {
    fn send(&self, request: Request) -> impl Future<Output = Result<Answer, NotSent>> + Send;
}

/// Asks, and says in our words why there is no answer.
pub(crate) async fn ask(sends: &impl Sends, request: Request) -> Result<Answer, Fault> {
    let answer = sends.send(request).await.map_err(|why| match why {
        NotSent::Address => Fault::AddressNotAllowed,
        NotSent::NoAnswer => Fault::NoAnswer,
        NotSent::TooMuch => Fault::TooMuch,
    })?;
    // Whoever sends reads no more than this. Should they, it stops here.
    if answer.body.len() > LONGEST_ANSWER {
        return Err(Fault::TooMuch);
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(shown_by: ShownBy) -> Request {
        Request {
            method: Method::Post,
            address: Url::parse("https://login.example.com/token?of=secret-query").unwrap(),
            shown_by,
            accept: "application/json",
            form: Some(Zeroizing::new("code=secret-code".to_owned())),
        }
    }

    #[test]
    fn a_request_shows_whose_it_is_and_nothing_of_it_is_in_a_log() {
        let us = request(ShownBy::Us {
            client_id: "hall:keep".to_owned(),
            secret: Secret::new("a b:c%"),
        });
        // hall%3Akeep:a+b%3Ac%25
        let expected = "Basic aGFsbCUzQWtlZXA6YStiJTNBYyUyNQ==";
        assert_eq!(us.authorization().unwrap().as_str(), expected);
        let person = request(ShownBy::Person(Secret::new("their-token")));
        assert_eq!(
            person.authorization().unwrap().as_str(),
            "Bearer their-token"
        );
        assert_eq!(request(ShownBy::Nothing).authorization(), None);
        assert_eq!(format!("{us:?} {person:?}"), "Post /token Post /token");
        let answer = Answer {
            status: 200,
            body: Zeroizing::new(b"their-token".to_vec()),
        };
        let shown = format!("{answer:?} {:?}", Secret::new("a"));
        assert_eq!(shown, "Answer 200 Secret");
    }
}
