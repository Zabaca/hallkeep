//! Why nobody was signed in, in our words.

use serde::de::IntoDeserializer;
use serde::de::value::{Error as NotOne, StrDeserializer};
use serde::{Deserialize, Serialize};
use time::Duration;

/// Why such a login could not be set up, or nobody was signed in by it. None of them repeats what was sent, so
/// each can be shown and logged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    // How it is set up here.
    #[error(
        "The other server's id is empty, too long, or has letters that an id cannot have. Copy its entity ID from its settings, letter for letter. Where it has {{ and }}, your company's own id belongs."
    )]
    UnfitIssuer,
    #[error(
        "The address where people sign in is no whole address that starts with https://, is too long, or has something in it that Hallkeep adds itself, such as SAMLRequest. Copy it from the other server's settings."
    )]
    UnfitSignIn,
    #[error(
        "There is no certificate to check answers with. Add the one that the other server signs with."
    )]
    NoCertificate,
    #[error("There are more certificates than anybody changes between. Leave out the old ones.")]
    TooManyCertificates,
    #[error(
        "The name of an attribute is empty, too long, or has letters that nobody sees. Copy it from the other server's settings."
    )]
    UnfitAttribute,
    #[error(
        "Hallkeep's own id or address for this login is not fit to be one. This is a fault of Hallkeep."
    )]
    UnfitOwn,

    // What an admin of the login can mend, here or in the other server's settings.
    #[error(
        "The answer is not signed as Hallkeep needs it: one whole assertion, or the answer around it, signed with the key of a certificate that is set up here, and unchanged since. Compare the certificates here with the one that the other server signs with now."
    )]
    NotSigned,
    #[error(
        "The answer is signed in a way that is no longer safe, or that Hallkeep does not know. Set the other server to RSA or ECDSA with SHA-256, over the whole assertion, and to exclusive canonicalization (exc-c14n)."
    )]
    UnfitSignature,
    #[error(
        "The answer is encrypted, which Hallkeep does not read. Turn that off in the other server's settings for Hallkeep."
    )]
    Encrypted,
    #[error(
        "The answer has to hold one assertion, and has none or several. Set the other server to send one."
    )]
    NotOneAssertion,
    #[error(
        "The answer is meant for another app, for nobody in particular, or under a condition that Hallkeep does not know. Enter Hallkeep's id for this login as the audience in the other server's settings."
    )]
    ForAnother,
    #[error(
        "The answer is meant for another address. Enter Hallkeep's address for this login in the other server's settings, letter for letter."
    )]
    AnotherAddress,
    #[error(
        "The answer is from another server than the one that is set up here. Compare the entity ID here with the other server's, letter for letter."
    )]
    AnotherIssuer,
    #[error(
        "The answer does not say in a plain name who signed in: there is none, it is too long, or it has spaces around it or letters that nobody sees. Choose another NameID in the other server's settings."
    )]
    NoName,
    #[error(
        "The other server calls each person something else at every sign-in, so Hallkeep could not know them again. In its settings, choose a NameID that stays the same: persistent instead of transient."
    )]
    PassingName,
    #[error(
        "The name in the answer belongs to another server or another app, so it could be somebody else's here. In the other server's settings, leave out the qualifiers of the NameID or set them to its own id and to Hallkeep's."
    )]
    NameOfAnother,
    #[error(
        "The answer gives several email addresses for one person. Set the other server to send only the main one."
    )]
    SeveralAddresses,

    #[error(
        "An attribute in the answer holds more XML in place of text, which Hallkeep does not read. Set the other server to leave that one out. Shibboleth's eduPersonTargetedID is one."
    )]
    NoText,

    // The other server is not what it should be.
    #[error(
        "The answer is longer than Hallkeep reads. The other server may be sending every group: send only what is needed."
    )]
    TooLong,
    #[error("The answer is not what SAML says it should be, or it was cut on the way.")]
    Unreadable,
    #[error(
        "The answer has a DOCTYPE, which nothing in SAML needs and which can make a reader do harm."
    )]
    Doctype,
    #[error("The answer counted until {} ago. If people do not wait that long, the other server's clock is slow or ours is fast.", long(*by))]
    #[serde(skip)]
    TooOld { by: Duration },
    #[error("The answer counts only from {} from now. The other server's clock is fast, or ours is slow.", long(*by))]
    #[serde(skip)]
    NotYet { by: Duration },
    #[error(
        "The answer does not say from when and until when it counts in the way that SAML has for it."
    )]
    NoTime,

    // Whoever signs in can do something about it.
    #[error("The other server let nobody in. Sign in there first, or sign in here another way.")]
    TheyRefused,
    #[error("The answer is not to a sign-in that waits here. Start again.")]
    AnotherRequest,
    /// Not said by this crate, which keeps no time of a request: whoever asked for a new sign-in holds its time
    /// against [`Said::signed_in_at`](super::Said::signed_in_at).
    #[error(
        "The other server did not sign you in anew, as it was asked to. Sign out there and try again, or sign in here another way."
    )]
    NotAsAsked,

    #[error(
        "The library for SAML failed. Try again, and tell whoever runs Hallkeep if it stays so."
    )]
    Library,
}

/// Whose it is to do something, which a page says before anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Whoever set the login up, here or at the other server.
    Admin,
    /// Whoever runs the other server.
    Theirs,
    /// Whoever is signing in.
    Person,
    /// Whoever runs Hallkeep.
    Ours,
}

const TOO_OLD: &str = "too_old-";
const NOT_YET: &str = "not_yet-";

impl Fault {
    /// The name it is written down by, and goes by in an address. With a time it has the seconds behind it.
    pub fn name(self) -> String {
        match self {
            Self::TooOld { by } => format!("{TOO_OLD}{}", by.whole_seconds()),
            Self::NotYet { by } => format!("{NOT_YET}{}", by.whole_seconds()),
            unit => {
                let name = serde_json::to_value(unit).ok();
                let name = name.as_ref().and_then(serde_json::Value::as_str);
                name.unwrap_or_default().to_owned()
            }
        }
    }

    /// None for what is no name of ours, whoever wrote it.
    pub fn named(name: &str) -> Option<Self> {
        let by = |seconds: &str| {
            seconds
                .parse::<u32>()
                .ok()
                .map(|by| Duration::seconds(by.into()))
        };
        if let Some(seconds) = name.strip_prefix(TOO_OLD) {
            return Some(Self::TooOld { by: by(seconds)? });
        }
        if let Some(seconds) = name.strip_prefix(NOT_YET) {
            return Some(Self::NotYet { by: by(seconds)? });
        }
        let name: StrDeserializer<NotOne> = name.into_deserializer();
        Self::deserialize(name).ok()
    }

    pub fn whose(self) -> Whose {
        match self {
            Self::UnfitIssuer
            | Self::UnfitSignIn
            | Self::NoCertificate
            | Self::TooManyCertificates
            | Self::UnfitAttribute
            | Self::NotSigned
            | Self::UnfitSignature
            | Self::Encrypted
            | Self::NotOneAssertion
            | Self::ForAnother
            | Self::AnotherAddress
            | Self::AnotherIssuer
            | Self::NoName
            | Self::PassingName
            | Self::NameOfAnother
            | Self::SeveralAddresses
            | Self::NoText => Whose::Admin,
            Self::TooLong
            | Self::Unreadable
            | Self::Doctype
            | Self::TooOld { .. }
            | Self::NotYet { .. }
            | Self::NoTime => Whose::Theirs,
            Self::TheyRefused | Self::AnotherRequest | Self::NotAsAsked => Whose::Person,
            Self::UnfitOwn | Self::Library => Whose::Ours,
        }
    }
}

/// A length of time as somebody says it, in the largest unit that fits twice.
fn long(time: Duration) -> String {
    let units = [
        (time.whole_days(), "days"),
        (time.whole_hours(), "hours"),
        (time.whole_minutes(), "minutes"),
    ];
    let fits = units.into_iter().find(|(count, _)| *count >= 2);
    let (count, unit) = fits.unwrap_or((time.whole_seconds(), "seconds"));
    format!("{count} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It stands in an address, where anybody can write anything.
    #[test]
    fn a_fault_comes_back_by_its_name_and_nothing_else_does() {
        for fault in [
            Fault::NotSigned,
            Fault::AnotherRequest,
            Fault::Library,
            Fault::TooOld {
                by: Duration::seconds(437),
            },
            Fault::NotYet { by: Duration::ZERO },
        ] {
            assert_eq!(Fault::named(&fault.name()), Some(fault), "{}", fault.name());
        }
        assert_eq!(Fault::NotSigned.name(), "not_signed");
        for name in [
            "",
            "NotSigned",
            "not signed",
            "too_old",
            "too_old-",
            "too_old--1",
            "too_old-99999999999",
            "<b>",
        ] {
            assert_eq!(Fault::named(name), None, "{name}");
        }
    }
}
