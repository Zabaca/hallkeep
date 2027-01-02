//! Why nobody was signed in, in our words.

use serde::de::IntoDeserializer;
use serde::de::value::{Error as NotOne, StrDeserializer};
use serde::{Deserialize, Serialize};

use crate::Claimed;

/// Why an outside login could not be set up, or nobody was signed in by it. None of them repeats what that
/// server or the browser sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    // How it is set up. An admin can mend it.
    #[error(
        "The issuer is no whole address that starts with https://, or it has a ? or # in it. Copy it from the other server's settings."
    )]
    UnfitIssuer,
    #[error(
        "The issuer has capitals in its https:// or in the name of its server. Write everything up to the first / after https:// small, and the rest letter for letter."
    )]
    HostInCapitals,
    #[error(
        "The client id or the secret is empty, too long, or has a space or a letter that nobody sees. Copy it again."
    )]
    UnfitClient,
    #[error(
        "The claim that everybody must have cannot be one that people write themselves or that every token has, such as email or aud. Name one that only the other server's admin sets, and what it must say."
    )]
    UnfitClaim,
    #[error(
        "This address of Microsoft's is for everybody. Enter the one of your own company: put your tenant's id where it says common, organizations, consumers or 9188040d-6c67-4c5b-b112-36a304b66dad."
    )]
    SharedAddress,
    #[error(
        "This is the address of Google or GitHub, which Hallkeep knows already. Choose it by name in place of another server."
    )]
    KnownByName,
    #[error(
        "The other server does not take the client id or the secret. Make a new secret there and save it here."
    )]
    ClientRefused,
    /// What keeps it is another one than it was locked with. Whoever uses this crate finds that out.
    #[error(
        "Hallkeep cannot open the secret that it keeps for this login: it was locked with a key that is not here any more. Save the secret here again."
    )]
    SecretLost,
    #[error(
        "GitHub does not let Hallkeep read the email addresses of whoever signs in, or GitHub was asked too often. Try again in an hour. If it stays so: a GitHub App needs the account permission \"Email addresses\" for that, to read them. Set it there. An OAuth app needs nothing more."
    )]
    AddressesRefused,
    #[error(
        "The other server does not know the address that people come back to. Enter it there, letter for letter."
    )]
    ReturnAddressRefused,
    #[error(
        "Hallkeep does not send to an address of this server. If it is in a network of your own, whoever runs Hallkeep can allow that network."
    )]
    AddressNotAllowed,
    #[error("Nothing at the issuer's address speaks OpenID Connect. Check the issuer.")]
    NotOpenId,
    #[error(
        "The server at this address says that it is another issuer. Enter the one that it names, letter for letter, if it is the one you mean."
    )]
    AnotherIssuer,
    #[error(
        "An address in the server's own document is not one that starts with https://, or has something in it that does not belong there."
    )]
    UnfitAddress,
    #[error(
        "The server cannot do what Hallkeep needs: a code, and an ID token signed with RS256, PS256 or ES256."
    )]
    CannotDo,
    #[error(
        "This server does not say when or how somebody signed in there, so that cannot be asked of it."
    )]
    CannotSay,
    #[error(
        "The other server does not say when somebody signed in there, and an app that asks for a new sign-in needs that. Have it send \"auth_time\" in the ID token."
    )]
    NoTime,

    // The other server is away, or is not what it should be. Nobody here can mend it.
    #[error("The other server did not answer, or has a fault of its own.")]
    NoAnswer,
    #[error("The other server answers with more than Hallkeep reads.")]
    TooMuch,
    #[error("The other server's answer does not read.")]
    Unreadable,
    #[error("The other server sent something that is not signed by it, or was changed on the way.")]
    NotSigned,
    #[error("The other server sent something in another server's name.")]
    AnotherName,
    #[error("The other server sent something that is meant for another app.")]
    ForAnother,
    #[error("The other server sent the answer to another sign-in.")]
    AnotherSignIn,
    #[error(
        "The other server's answer is too old or from the future, so its clock and ours are apart."
    )]
    WrongTime,
    #[error("The other server does not say who signed in.")]
    Nobody,
    #[error("The other server spoke of two people in one sign-in.")]
    TwoPeople,

    // Whoever signs in can do something about it.
    #[error("This sign-in is over, or was finished before. Start again.")]
    Over,
    #[error("This sign-in was begun in another browser. Start again in this one.")]
    AnotherBrowser,
    #[error("The other server says that you did not agree. Start again, or sign in another way.")]
    NotAgreed,
    #[error("The other server let nobody in. Sign in there first, or sign in here another way.")]
    TheyRefused,
    #[error(
        "You signed in there too long ago, or in another way than is asked for here. Sign in there again."
    )]
    NotAsAsked,
    #[error(
        "This login is not for the account that you signed in with there. Choose another account."
    )]
    NotForThisAccount,
    /// Whoever calls did not ask the server again when [`crate::Server::is_stale`] said so.
    #[error(
        "What Hallkeep knows of the other server is too old. Try again, and tell whoever runs Hallkeep if it stays so."
    )]
    OldServer,
    #[error(
        "The cryptography library failed. Try again, and look at the machine that Hallkeep runs on if it stays so."
    )]
    Library,
}

/// Why a server could not be looked up.
#[derive(Clone, Debug)]
pub struct NotFound {
    pub fault: Fault,
    /// With [`Fault::AnotherIssuer`], the issuer that it says it is, for the admin to compare. Often a slash at
    /// the end is all that differs.
    pub names: Option<Claimed<String>>,
}

impl From<Fault> for NotFound {
    fn from(fault: Fault) -> Self {
        Self { fault, names: None }
    }
}

impl From<NotFound> for Fault {
    fn from(why: NotFound) -> Self {
        why.fault
    }
}

/// Whose it is to do something, which a page says before anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Whoever set the login up.
    Admin,
    /// The other server, or whoever runs it.
    Theirs,
    /// Whoever is signing in.
    Person,
    /// Whoever runs Hallkeep.
    Ours,
}

impl Fault {
    /// The name it is written down by.
    pub fn name(self) -> String {
        let name = serde_json::to_value(self).ok();
        let name = name.as_ref().and_then(serde_json::Value::as_str);
        name.unwrap_or_default().to_owned()
    }

    /// None for a name that another version gave.
    pub fn named(name: &str) -> Option<Self> {
        let name: StrDeserializer<NotOne> = name.into_deserializer();
        Self::deserialize(name).ok()
    }

    pub fn whose(self) -> Whose {
        match self {
            Self::UnfitIssuer
            | Self::HostInCapitals
            | Self::UnfitClient
            | Self::UnfitClaim
            | Self::SharedAddress
            | Self::KnownByName
            | Self::ClientRefused
            | Self::SecretLost
            | Self::AddressesRefused
            | Self::ReturnAddressRefused
            | Self::AddressNotAllowed
            | Self::NotOpenId
            | Self::AnotherIssuer
            | Self::UnfitAddress
            | Self::CannotDo
            | Self::CannotSay
            | Self::NoTime => Whose::Admin,
            Self::NoAnswer
            | Self::TooMuch
            | Self::Unreadable
            | Self::NotSigned
            | Self::AnotherName
            | Self::ForAnother
            | Self::AnotherSignIn
            | Self::WrongTime
            | Self::Nobody
            | Self::TwoPeople => Whose::Theirs,
            Self::Over
            | Self::AnotherBrowser
            | Self::NotAgreed
            | Self::TheyRefused
            | Self::NotAsAsked
            | Self::NotForThisAccount => Whose::Person,
            Self::OldServer | Self::Library => Whose::Ours,
        }
    }
}
