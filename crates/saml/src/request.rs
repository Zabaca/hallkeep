//! What an app asks when it sends somebody to sign in.

use time::{Duration, OffsetDateTime};

use crate::library::{self, Fields, Unproven};
use crate::{App, Refusal, Registered, Requests, text};

/// Bytes that are read of a request, before and after it is unpacked. Real ones have about a
/// thousand.
pub const LONGEST_REQUEST: usize = 64 * 1024;

/// Bytes of a `RelayState`. The standard says 80, and apps put whole addresses in it.
pub const LONGEST_RELAY_STATE: usize = 4096;

/// Letters in the id of a request. It goes back in the answer, twice.
pub const LONGEST_ID: usize = 256;

/// How far the time in a request may be from now, before or after. An id has to be remembered for
/// twice as long to notice that a request is sent again.
pub const REQUEST_COUNTS_FOR: Duration = Duration::minutes(5);

/// The two ways a request arrives, each as it was sent.
#[derive(Clone, Copy, Debug)]
pub enum Sent<'a> {
    /// The query of the address, without the `?`. It is not decoded: a signature is over these very
    /// letters.
    Redirect { query: &'a str },
    /// Two fields of a form, decoded.
    Post {
        request: &'a str,
        relay_state: Option<&'a str>,
    },
}

/// A request that reads, from whom it says. Anybody can write one.
#[derive(Debug)]
pub struct Asked<'a> {
    unproven: Unproven<'a>,
    issuer: String,
    relay_state: Option<String>,
}

/// A request that holds against the app it is from.
#[derive(Clone, Debug)]
pub struct Request<'a> {
    /// The answer names it. Hallkeep takes each once.
    pub id: String,
    /// Where the answer goes.
    pub to: Registered<'a>,
    /// The app's own, given back as it came.
    pub relay_state: Option<String>,
    /// The person has to sign in again, whether or not they are signed in (`ForceAuthn`).
    pub again: bool,
    /// The app wants an answer without a page being shown (`IsPassive`).
    pub quietly: bool,
    /// Whether the app is known to have sent it, by its signature.
    pub proven: bool,
}

impl<'a> Asked<'a> {
    pub fn read(sent: Sent<'a>) -> Result<Self, Refusal> {
        let (unproven, relay_state) = match sent {
            Sent::Redirect { query } => {
                if query.len() > LONGEST_REQUEST {
                    return Err(Refusal::TooLong);
                }
                library::read_redirect(query, LONGEST_REQUEST)?
            }
            Sent::Post {
                request,
                relay_state,
            } => {
                // Base64 is a third longer, and may have line breaks.
                if request.len() > LONGEST_REQUEST * 2 {
                    return Err(Refusal::TooLong);
                }
                let unproven = library::read_post(request, LONGEST_REQUEST)?;
                (unproven, relay_state.map(str::to_owned))
            }
        };
        if let Some(relay_state) = &relay_state {
            if relay_state.len() > LONGEST_RELAY_STATE {
                return Err(Refusal::RelayStateTooLong);
            }
            // No database keeps it, and no form brings it back.
            if relay_state.contains('\0') {
                return Err(Refusal::Unreadable);
            }
        }
        let issuer = unproven.issuer().filter(|id| text::is_entity_id(id));
        let issuer = issuer.ok_or(Refusal::NoIssuer)?.to_owned();
        Ok(Self {
            unproven,
            issuer,
            relay_state,
        })
    }

    /// The id of the app that it says it is from, to find the app by. Nothing shows that it is.
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    #[cfg(any(test, feature = "fuzz"))]
    pub(crate) fn sent_at(&self) -> Option<OffsetDateTime> {
        self.unproven.sent_at()
    }

    /// Holds it against the app. `at` is the address of ours that it came to.
    pub fn of<'b>(
        self,
        app: &'b App,
        at: &str,
        now: OffsetDateTime,
    ) -> Result<Request<'b>, Refusal> {
        if self.issuer != app.id() {
            return Err(Refusal::AnotherApp);
        }
        let (fields, proven) = match app.requests() {
            Requests::Unchecked => (self.unproven.unchecked()?, false),
            Requests::Signed(certificates) => {
                let certificates = certificates.iter().map(|one| one.inner().clone());
                let certificates: Vec<_> = certificates.collect();
                (self.unproven.prove(&certificates, LONGEST_REQUEST)?, true)
            }
        };
        let Fields {
            id,
            version,
            sent_at,
            destination,
            address,
            number,
            binding,
            names_someone,
            again,
            quietly,
        } = fields;
        if version != "2.0" {
            return Err(Refusal::AnotherVersion);
        }
        if !is_id(&id) {
            return Err(Refusal::UnfitId);
        }
        if now - sent_at > REQUEST_COUNTS_FOR {
            return Err(Refusal::TooOld);
        }
        if sent_at - now > REQUEST_COUNTS_FOR {
            return Err(Refusal::NotYet);
        }
        // The standard has it in every signed one, so that none is taken from one server to another.
        match destination {
            Some(destination) if destination != at => return Err(Refusal::ForAnotherAddress),
            None if proven => return Err(Refusal::ForAnotherAddress),
            _ => {}
        }
        if binding.is_some_and(|binding| binding != library::POST) {
            return Err(Refusal::AnotherBinding);
        }
        if names_someone {
            return Err(Refusal::AsksForSomeone);
        }
        let to = match (address, number) {
            (Some(address), None) => app.address(&address)?,
            (None, Some(number)) => app.numbered(number)?,
            (None, None) => app.first_address()?,
            // The standard has one or the other, and they could say different things.
            (Some(_), Some(_)) => return Err(Refusal::Unreadable),
        };
        Ok(Request {
            id,
            to,
            relay_state: self.relay_state,
            again,
            quietly,
            proven,
        })
    }
}

/// An id as the standard has it (an XML name without a colon), of plain letters.
pub(crate) fn is_id(id: &str) -> bool {
    let mut letters = id.chars();
    let first = letters.next();
    first.is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && letters.all(|one| one.is_ascii_alphanumeric() || matches!(one, '_' | '-' | '.'))
        && id.len() <= LONGEST_ID
}
