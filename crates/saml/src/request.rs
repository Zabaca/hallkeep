//! What an app asks when it sends somebody to sign in.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::library::{self, Fields, Unproven};
use crate::{AnswerAt, App, NameFormat, Refusal, Registered, Requests, text};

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

/// The two ways a request arrives, each as it was sent. `Debug` shows neither: an app may have put
/// anything into a `RelayState`.
#[derive(Clone, Copy)]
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

/// A request that reads, from whom it says. Anybody can write one. `Debug` leaves out the
/// `RelayState`.
pub struct Asked<'a> {
    unproven: Unproven<'a>,
    issuer: String,
    to: AnswerAt,
    relay_state: Option<String>,
}

/// What an app asks for beyond an answer. Nothing here is done by this crate, and but for the way to sign
/// in, an answer says nothing of it: an app that does not look takes it as done. So whoever answers does what is asked,
/// or says that it is not done, with [`NoAnswer`](crate::NoAnswer).
///
/// `Scoping` (which login servers may be asked) is missing, since the library passes over it. So is
/// `AllowCreate="false"`, which says to make no new name for somebody: ours are not made for a request.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wants {
    /// How the person has to have signed in (`RequestedAuthnContext`). It goes into
    /// [`Answer::way`](crate::Answer::way). If it was not done: [`WhyNot::AnotherWay`](crate::WhyNot::AnotherWay).
    pub way: Option<WantedWay>,
    /// What the person is to be called (`NameIDPolicy`), when it says anything that the app does not get
    /// anyway. If it is set up to get another: [`WhyNot::AnotherName`](crate::WhyNot::AnotherName).
    pub name: Option<WantedName>,
    /// Whether the app asks for limits on the answer (`Conditions`). The standard leaves it to us
    /// whether they are kept, so the person is let in, and an admin is told. The same goes for the
    /// next.
    pub conditions: bool,
    /// The number of a set of attributes in the app's metadata.
    pub attributes: Option<u16>,
}

/// How an app wants a person to have signed in, such as with a second factor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WantedWay {
    /// The ways it names, each as an address. One of them is enough. Empty when it names them in the
    /// other form of the standard (`AuthnContextDeclRef`), which can never be met here.
    pub classes: Vec<String>,
    pub comparison: Comparison,
}

/// How the way somebody signed in has to compare with the ones named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    /// One of them. This is also what is meant when nothing is said.
    Exact,
    /// As strong as one of them, or stronger.
    Minimum,
    /// Stronger than each of them.
    Better,
    /// As strong as can be, and no stronger than one of them.
    Maximum,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WantedName {
    pub format: WantedFormat,
    /// For whom the name is to be (`SPNameQualifier`).
    pub meant_for: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WantedFormat {
    /// It leaves the kind of name to us.
    #[default]
    Any,
    One(NameFormat),
    /// One that is not made here, such as a new name at each sign-in (`transient`).
    Another(String),
}

/// A request that holds against the app it is from. `Debug` leaves out the `RelayState`.
#[derive(Clone)]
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
    pub wants: Wants,
}

impl fmt::Debug for Sent<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Redirect { .. } => "Redirect(..)",
            Self::Post { .. } => "Post(..)",
        })
    }
}

/// Cut, since it holds what was sent.
impl fmt::Debug for Wants {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            way,
            name,
            conditions,
            attributes,
        } = self;
        let all = format!("Wants({way:?}, {name:?}, {conditions}, {attributes:?})");
        f.write_str(&text::cut(&all))
    }
}

impl fmt::Debug for Asked<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Asked")
            .field("issuer", &self.issuer)
            .field("to", &self.to)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Request<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("id", &self.id)
            .field("app", &self.to.app().id())
            .field("to", &self.to.address())
            .field("again", &self.again)
            .field("quietly", &self.quietly)
            .field("proven", &self.proven)
            .field("wants", &self.wants)
            .finish_non_exhaustive()
    }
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
            to: unproven.to()?,
            unproven,
            issuer,
            relay_state,
        })
    }

    /// The id of the app that it says it is from, to find the app by. Nothing shows that it is.
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// Where it asks to be answered, as it was sent: to find the app when several have the same id,
    /// and to tell an admin which address is not registered, in the short form that it prints as.
    pub fn answer_at(&self) -> &AnswerAt {
        &self.to
    }

    /// When it says that it was made, to try an old one as if it had just come.
    pub fn sent_at(&self) -> Option<OffsetDateTime> {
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
            to,
            binding,
            names_someone,
            again,
            quietly,
            mut wants,
        } = fields;
        // A name for this app is what it gets anyway.
        if let Some(name) = &mut wants.name {
            name.meant_for.take_if(|id| id == app.id());
        }
        wants.name.take_if(|name| *name == WantedName::default());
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
        Ok(Request {
            id,
            to: app.answer_at(&to)?,
            relay_state: self.relay_state,
            again,
            quietly,
            proven,
            wants,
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
