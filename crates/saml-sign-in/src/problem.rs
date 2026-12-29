//! What a person is told on a page when an app with SAML does not open, and what the app and the
//! organization's log are told of it.

use hallkeep_core::{Outage, RequestFault, SamlConnection, SamlFault, SamlNameAsked, ToldApp};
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
    /// It is not theirs to try, or there is no such app. Which of the two is not said.
    NotToTry,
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
    /// The same, as closely as whoever mends it has to know it.
    pub saml: SamlFault,
    pub sent: Option<String>,
    pub allowed: Vec<String>,
    /// If the app hears of it.
    pub told: Option<ToldApp>,
}

impl Wrong {
    fn new(why: RequestFault, saml: SamlFault, sent: &str) -> Self {
        Self {
            why,
            saml,
            sent: Some(sent.to_owned()),
            allowed: Vec::new(),
            told: None,
        }
    }

    pub fn no_app(why: NoApp, at: &AnswerAt) -> Self {
        match why {
            NoApp::Unknown => Self::new(
                RequestFault::AppUnknown,
                SamlFault::NoApp,
                "an id that no app here has",
            ),
            NoApp::NotRegistered => Self::new(
                RequestFault::RedirectAddress,
                SamlFault::Address,
                &at.to_string(),
            ),
            NoApp::Several => Self::new(
                RequestFault::Unreadable,
                SamlFault::SeveralApps,
                "a request without the address to answer at, and several apps have its id",
            ),
        }
    }

    pub fn address(at: &AnswerAt, connection: &SamlConnection) -> Self {
        let registered = connection.addresses.iter();
        Self {
            allowed: registered.map(|one| one.address.clone()).collect(),
            ..Self::new(
                RequestFault::RedirectAddress,
                SamlFault::Address,
                &at.to_string(),
            )
        }
    }

    /// Each refusal by its name, so that a new one does not compile before it is known what mends it.
    pub fn refused(why: Refusal) -> Self {
        use RequestFault::{AppNotProven, NotSupported, Unreadable};
        let (fault, saml, sent) = match why {
            Refusal::NotSigned => (
                AppNotProven,
                SamlFault::NotSigned,
                "a request that is not signed",
            ),
            Refusal::WrongSignature => (
                AppNotProven,
                SamlFault::WrongSignature,
                "a request with a signature that is not the app's",
            ),
            Refusal::UnfitSignature => (
                AppNotProven,
                SamlFault::UnfitSignature,
                "a request that is signed in a way that is not taken",
            ),
            Refusal::SignedInside => (
                AppNotProven,
                SamlFault::SignedInside,
                "a request that is signed inside, and only one that comes by redirect is checked",
            ),
            Refusal::TooLong | Refusal::RelayStateTooLong => (
                Unreadable,
                SamlFault::TooLong,
                "a request that is too long",
            ),
            Refusal::NoIssuer => (
                Unreadable,
                SamlFault::NoIssuer,
                "a request that does not say which app it is from",
            ),
            Refusal::UnfitId => (
                Unreadable,
                SamlFault::UnfitId,
                "a request with an id that cannot be one",
            ),
            Refusal::TooOld => (
                Unreadable,
                SamlFault::TooOld,
                "a request that is too old, so the clocks may be apart",
            ),
            Refusal::NotYet => (
                Unreadable,
                SamlFault::NotYet,
                "a request from the future, so the clocks are apart",
            ),
            Refusal::ForAnotherAddress => (
                Unreadable,
                SamlFault::ForAnotherAddress,
                "a request that is meant for another address",
            ),
            Refusal::AnotherVersion => (
                NotSupported,
                SamlFault::AnotherVersion,
                "a request of another version of SAML",
            ),
            Refusal::AnotherBinding => (
                NotSupported,
                SamlFault::AnotherBinding,
                "a request to be answered not by POST",
            ),
            Refusal::AsksForSomeone => (
                NotSupported,
                SamlFault::AsksForSomeone,
                "a request for a person of its own choice",
            ),
            Refusal::Unreadable
            | Refusal::Doctype
            // Of what an app sends, `Wrong::address` tells these two, and nobody holds a request against
            // another app than the one that it names.
            | Refusal::NotRegistered
            | Refusal::NoAddress
            | Refusal::AnotherApp
            // What an app is set up with, or an answer made of. No request is refused with these.
            | Refusal::UnfitAppId
            | Refusal::UnfitAddress
            | Refusal::NumberTwice
            | Refusal::TooManyAddresses
            | Refusal::TooManyCertificates
            | Refusal::NoCertificate
            | Refusal::UnfitCertificate
            | Refusal::NotAnApp
            | Refusal::SeveralApps
            | Refusal::UnfitIssuer
            | Refusal::UnfitKey
            | Refusal::AnotherKey
            | Refusal::UnfitName
            | Refusal::UnfitAttribute
            | Refusal::AttributeTwice
            | Refusal::SameIds
            | Refusal::AlreadyOver
            | Refusal::TooMuchToSay
            | Refusal::AnotherWay
            | Refusal::NotMade => (
                Unreadable,
                SamlFault::Unreadable,
                "a request that is cut, or is not what SAML says",
            ),
        };
        Self::new(fault, saml, sent)
    }

    /// What the person does not do, or the app is not set up to get. The app is told in the standard's words,
    /// which have no place for ours: those are for whoever has to mend it.
    pub fn not_as_asked(why: WhyNot, request: &KeptRequest, connection: &SamlConnection) -> Self {
        let (fault, saml, error, sent, detail) = match why {
            WhyNot::AnotherName => {
                let (saml, sent, detail) = another_name(request, connection);
                (
                    RequestFault::NotSupported,
                    saml,
                    "InvalidNameIDPolicy",
                    sent,
                    detail,
                )
            }
            _ => {
                let can_be = request.wants.way.as_ref().is_some_and(is_possible);
                let (saml, who) = if can_be {
                    (
                        SamlFault::WayNotMet,
                        "The person did not sign in the way that the app asked for (RequestedAuthnContext). A passkey, or a password with a second step, meets most of what apps ask for.",
                    )
                } else {
                    (
                        SamlFault::WayNotThere,
                        "The app asked for a way to sign in that there is not here (RequestedAuthnContext).",
                    )
                };
                (
                    RequestFault::WayOfSignIn,
                    saml,
                    "NoAuthnContext",
                    "a wish for another way to sign in".to_owned(),
                    who.to_owned(),
                )
            }
        };
        Self {
            told: Some(ToldApp {
                error: error.to_owned(),
                detail,
            }),
            ..Self::new(fault, saml, &sent)
        }
    }
}

/// What was sent, and what was wrong with it then. Which kind of name it was is one of our own words. How the
/// app is set up can change after this, so what there is to do is said where that is known.
fn another_name(request: &KeptRequest, connection: &SamlConnection) -> (SamlFault, String, String) {
    let format = connection.naming.format;
    let gets = format.in_the_standard();
    let asked = request.wants.name.as_ref();
    let asked = asked.map_or(SamlNameAsked::Unspecified, |name| kind_of(&name.format));
    if asked.is_met_by(format) {
        return (
            SamlFault::NameMeantFor,
            "a wish for names that are for somebody else (SPNameQualifier) than the app was set up to get".to_owned(),
            "The app asked for names that are for somebody else (SPNameQualifier) than it was set up to get.".to_owned(),
        );
    }
    let (fault, kind) = match asked {
        SamlNameAsked::Unspecified | SamlNameAsked::Email => {
            (SamlFault::EmailNames, "emailAddress")
        }
        SamlNameAsked::Persistent => (SamlFault::PersistentNames, "persistent"),
        SamlNameAsked::Transient => (SamlFault::OtherNames, "new at each sign-in (transient)"),
        SamlNameAsked::Other => (SamlFault::OtherNames, "of a kind that is not made here"),
    };
    (
        fault,
        format!("a wish for names that are {kind}, and it was set up to get {gets}"),
        format!("The app asked for names that are {kind}, and was set up here to get {gets}."),
    )
}
