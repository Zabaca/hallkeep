//! What a person is told on a page when an app with SAML does not open, and what the app and the
//! organization's log are told of it.

use hallkeep_core::{Outage, RequestFault, SamlConnection, ToldApp};
use hallkeep_saml::{AnswerAt, Refusal, WhyNot};
use hallkeep_visits::{Failed, Stop};
use time::Duration;

use crate::NoApp;

/// What is on the page. None of it is what an app sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageProblem {
    /// No organization here signs people in with SAML at this address, or it has no such app.
    NotFound,
    /// No app of the organization has the id that was sent.
    AppUnknown {
        reference: String,
    },
    /// The app asked to be answered at an address that it did not register. The page does not say which.
    Address {
        app: Option<String>,
        reference: String,
    },
    /// The request cannot be read, or does not hold against the app.
    Request {
        reference: String,
    },
    /// It was answered, is too old, or was begun in another browser.
    RequestOver,
    /// The app knows people by their address, and has none of theirs.
    NoAddress,
    /// The app knows somebody else by what they would be called there.
    AnothersName {
        reference: String,
    },
    /// What the app would be told of them is longer than one takes.
    TooMuchToSay {
        reference: String,
    },
    TooManyTries {
        wait: Duration,
    },
    NotSetUp,
    /// The database is away, or something of ours did not work.
    Failed {
        outage: Option<Outage>,
        reference: Option<String>,
    },
}

impl From<Failed> for PageProblem {
    fn from(failed: Failed) -> Self {
        let Failed { outage, reference } = failed;
        Self::Failed { outage, reference }
    }
}

impl From<Stop> for PageProblem {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::RequestOver => Self::RequestOver,
            Stop::TooManyTries { wait } => Self::TooManyTries { wait },
            Stop::NotSetUp => Self::NotSetUp,
            Stop::Failed(failed) => failed.into(),
        }
    }
}

/// What is wrong with a request, for the log of the organization. What an app sent is not in it, but for an
/// address in its short form: whoever reads a log is often a program, and anybody can send one of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub why: RequestFault,
    pub sent: Option<String>,
    pub allowed: Vec<String>,
    /// If the app hears of it.
    pub told: Option<ToldApp>,
}

impl Wrong {
    fn new(why: RequestFault, sent: &str) -> Self {
        Self {
            why,
            sent: Some(sent.to_owned()),
            allowed: Vec::new(),
            told: None,
        }
    }

    pub fn no_app(why: NoApp, at: &AnswerAt) -> Self {
        match why {
            NoApp::Unknown => Self::new(RequestFault::AppUnknown, "an id that no app here has"),
            NoApp::NotRegistered => Self::new(RequestFault::RedirectAddress, &at.to_string()),
            NoApp::Several => Self::new(
                RequestFault::Unreadable,
                "a request without the address to answer at, and several apps have its id",
            ),
        }
    }

    pub fn address(at: &AnswerAt, connection: &SamlConnection) -> Self {
        let registered = connection.addresses.iter();
        Self {
            allowed: registered.map(|one| one.address.clone()).collect(),
            ..Self::new(RequestFault::RedirectAddress, &at.to_string())
        }
    }

    pub fn refused(why: Refusal) -> Self {
        use RequestFault::{AppNotProven, NotSupported, Unreadable};
        let (fault, sent) = match why {
            Refusal::NotSigned => (AppNotProven, "a request that is not signed"),
            Refusal::WrongSignature => (
                AppNotProven,
                "a request with a signature that is not the app's",
            ),
            Refusal::UnfitSignature => (
                AppNotProven,
                "a request that is signed in a way that is not taken",
            ),
            Refusal::SignedInside => (
                AppNotProven,
                "a request that is signed inside, and only one that comes by redirect is checked",
            ),
            Refusal::TooLong | Refusal::RelayStateTooLong => {
                (Unreadable, "a request that is too long")
            }
            Refusal::NoIssuer => (
                Unreadable,
                "a request that does not say which app it is from",
            ),
            Refusal::UnfitId => (Unreadable, "a request with an id that cannot be one"),
            Refusal::TooOld => (
                Unreadable,
                "a request that is too old, so the clocks may be apart",
            ),
            Refusal::NotYet => (
                Unreadable,
                "a request from the future, so the clocks are apart",
            ),
            Refusal::ForAnotherAddress => {
                (Unreadable, "a request that is meant for another address")
            }
            Refusal::AnotherVersion => (NotSupported, "a request of another version of SAML"),
            Refusal::AnotherBinding => (NotSupported, "a request to be answered not by POST"),
            Refusal::AsksForSomeone => (NotSupported, "a request for a person of its own choice"),
            _ => (
                Unreadable,
                "a request that is cut, or is not what SAML says",
            ),
        };
        Self::new(fault, sent)
    }

    /// What the person does not do, or the app is not set up to get. The app is told in the standard's words,
    /// which have no place for ours.
    pub fn not_as_asked(why: WhyNot) -> Self {
        let (fault, error, sent, detail) = match why {
            WhyNot::AnotherName => (
                RequestFault::NotSupported,
                "InvalidNameIDPolicy",
                "a wish for another kind of name than the app is set up to get",
                "The app asks for another kind of name than the one that it is set up to get here. Set both to the same.",
            ),
            _ => (
                RequestFault::WayOfSignIn,
                "NoAuthnContext",
                "a wish for another way to sign in",
                "The person did not sign in the way that the app asks for (RequestedAuthnContext).",
            ),
        };
        Self {
            told: Some(ToldApp {
                error: error.to_owned(),
                detail: detail.to_owned(),
            }),
            ..Self::new(fault, sent)
        }
    }
}
