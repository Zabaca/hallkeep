//! What a person is told on a page when an app with SAML does not open, and what the app and the
//! organization's log are told of it.

use hallkeep_core::{
    Outage, RequestFault, SamlConnection, SamlNameAsked, SamlNameFormat, SamlNameFrom, ToldApp,
};
use hallkeep_saml::{AnswerAt, Refusal, WhyNot};
use hallkeep_visits::{Failed, Stop};
use time::Duration;

use crate::NoApp;
use crate::answer::kind_of;
use crate::kept::KeptRequest;
use crate::signing::{Many, NotSigned};
use crate::ways::is_possible;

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
    /// So many are signing in at this moment that their answer had no turn.
    ManySignIn,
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

impl From<Many> for PageProblem {
    fn from(Many: Many) -> Self {
        Self::ManySignIn
    }
}

impl From<NotSigned> for PageProblem {
    fn from(why: NotSigned) -> Self {
        match why {
            NotSigned::Many => Self::ManySignIn,
            NotSigned::Broken(error) => Failed::new(error).into(),
        }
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
    /// which have no place for ours: those are for whoever has to mend it.
    pub fn not_as_asked(why: WhyNot, request: &KeptRequest, connection: &SamlConnection) -> Self {
        let (fault, error, sent, detail) = match why {
            WhyNot::AnotherName => {
                let (sent, detail) = another_name(request, connection);
                (
                    RequestFault::NotSupported,
                    "InvalidNameIDPolicy",
                    sent,
                    detail,
                )
            }
            _ => {
                let can_be = request.wants.way.as_ref().is_some_and(is_possible);
                let who = if can_be {
                    "The person did not sign in the way that the app asks for (RequestedAuthnContext). A passkey, or a password with a second step, meets most of what apps ask for."
                } else {
                    "The app asks for a way to sign in that there is not here (RequestedAuthnContext), so nobody gets in to it."
                };
                (
                    RequestFault::WayOfSignIn,
                    "NoAuthnContext",
                    "a wish for another way to sign in".to_owned(),
                    format!("{who} {ANYWAY}"),
                )
            }
        };
        Self {
            told: Some(ToldApp {
                error: error.to_owned(),
                detail,
            }),
            ..Self::new(fault, &sent)
        }
    }
}

/// What helps with an app that cannot be told to ask for less.
const ANYWAY: &str = "If the app cannot be told to ask for something else, \"saml.answers_anyway\": true lets people in all the same.";

/// What was sent, and what is to be done. Which kind of name it was is one of our own words.
fn another_name(request: &KeptRequest, connection: &SamlConnection) -> (String, String) {
    const SOMEBODY_ELSE: &str = "Whoever is called something else is somebody else to the app.";
    let naming = &connection.naming;
    let gets = match naming.format {
        SamlNameFormat::Unspecified => "unspecified",
        SamlNameFormat::Email => "emailAddress",
        SamlNameFormat::Persistent => "persistent",
    };
    let asked = request.wants.name.as_ref();
    let asked = asked.map_or(SamlNameAsked::Unspecified, |name| kind_of(&name.format));
    if asked.is_met_by(naming.format) {
        return (
            "a wish for names that are for somebody else (SPNameQualifier) than the app is set up to get".to_owned(),
            format!("The app asks for names that are for somebody else (SPNameQualifier) than it is set up to get. Set \"saml.naming.meant_for\" to what the app has there. {ANYWAY}"),
        );
    }
    // Where they come from decides the kind, unless somebody set both.
    let (kind, (from, word)) = match asked {
        SamlNameAsked::Unspecified | SamlNameAsked::Email => (
            "emailAddress",
            (SamlNameFrom::Address, SamlNameFormat::Email),
        ),
        SamlNameAsked::Persistent => (
            "persistent",
            (SamlNameFrom::PermanentId, SamlNameFormat::Persistent),
        ),
        SamlNameAsked::Transient | SamlNameAsked::Other => {
            let kind = if asked == SamlNameAsked::Transient {
                "new at each sign-in (transient)"
            } else {
                "of a kind that is not made here"
            };
            return (
                format!("a wish for names that are {kind}, and it is set up to get {gets}"),
                format!(
                    "The app asks for names that are {kind}. No such name is made here, and it is set up to get {gets}. Have the app ask for emailAddress or persistent (NameIDFormat). {ANYWAY}"
                ),
            );
        }
    };
    let set = if naming.from == from {
        format!("\"saml.naming.format\": \"{}\"", word.as_str())
    } else {
        format!("\"saml.naming.from\": \"{}\"", from.as_str())
    };
    (
        format!("a wish for names that are {kind}, and it is set up to get {gets}"),
        format!(
            "The app asks for names that are {kind}, and is set up here to get {gets}. Give it those with {set}, or have the app ask for {gets}. {SOMEBODY_ELSE} {ANYWAY}"
        ),
    )
}
