//! SAML, the connection for the apps that take nothing newer: reading what an app asks, making and
//! signing the answer, our metadata, and reading the app's. It depends on `core` alone. It has no
//! clock, no database, no network and no key ring: the time, the random ids, the keys, the addresses
//! and what the person is called are arguments.
//!
//! # From an app and back
//!
//! 1. [`Asked::read`] reads the request and says which app claims to have sent it, and where it asks
//!    to be answered. Nothing in it is proven yet.
//! 2. [`Asked::of`] holds it against that app, as it is set up, and gives a [`Request`]. What the app
//!    asks for beyond an answer is in [`Request::wants`]: whoever answers does it or says that it is
//!    not done.
//! 3. While the person signs in, what is needed of the request is kept as text. Then
//!    [`App::address`] holds the address against the app again, as it is set up by then.
//! 4. [`Answer::sign`] makes the answer, or [`NoAnswer::sign`] one that says why there is none.
//!
//! **An answer goes only to an address that the app has registered.** Both take a [`Registered`],
//! which nothing but an [`App`] gives out, and only for one of its own. The answer is for that app
//! too, so one app's cannot be sent to another.
//!
//! **An answer is from whoever's key signs it.** A [`Signer`] holds an organization's id and its key
//! together, and an answer takes the id from there.
//!
//! **What an app signs is checked only over the address of a redirect.** Checking a signature inside
//! a document from outside is what most faults in SAML were about, and ADR 0009 leaves it out for apps.
//!
//! # The other way round
//!
//! [`outside`] is for a customer whose own login server speaks SAML: there Hallkeep is the app, and reads what
//! that server signed. It shares nothing with the above but the library and the certificates.
//!
//! Only `library.rs` touches the library that makes and reads the documents.

mod answer;
mod app;
mod certificate;
#[cfg(any(test, feature = "fuzz"))]
pub mod fuzz;
mod key;
mod library;
mod metadata;
pub mod outside;
mod request;
mod text;

pub use answer::{
    Answer, Attribute, CLOCKS_APART, COUNTS_FOR, Called, Ids, NameFormat, NoAnswer, Posted, Signed,
    UNSPECIFIED, Way, WhyNot,
};
pub use app::{Address, AnswerAt, App, MOST_ADDRESSES, MOST_CERTIFICATES, Registered, Requests};
pub use certificate::Certificate;
pub use key::{LASTS_FOR, NewKey, PrivateKey, Signer};
pub use metadata::{AppMetadata, LONGEST_METADATA, OurMetadata};
pub use request::{
    Asked, Comparison, LONGEST_ID, LONGEST_RELAY_STATE, LONGEST_REQUEST, REQUEST_COUNTS_FOR,
    Request, Sent, WantedFormat, WantedName, WantedWay, Wants,
};
pub use text::{LONGEST_NAME, is_entity_id, is_name};

/// Why something was not read or not made. None of them repeats what was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    // What an app sends.
    #[error("It is longer than Hallkeep reads.")]
    TooLong,
    #[error("It is not what SAML says it should be, or it was cut on the way.")]
    Unreadable,
    #[error("It has a DOCTYPE, which nothing in SAML needs and which can make a reader do harm.")]
    Doctype,
    #[error("The RelayState is longer than Hallkeep gives back.")]
    RelayStateTooLong,
    #[error("The request does not say which app it is from.")]
    NoIssuer,
    #[error("The request is from another app than the one it is held against.")]
    AnotherApp,
    #[error("The request is not in version 2.0 of SAML.")]
    AnotherVersion,
    #[error("The id of the request is empty, too long, or has letters that an id cannot have.")]
    UnfitId,
    #[error("The request is too old. The clocks may be apart, or somebody sent it again.")]
    TooOld,
    #[error("The request is from the future, so the clocks are apart.")]
    NotYet,
    #[error("The request is meant for another address than the one it came to.")]
    ForAnotherAddress,
    #[error("The app has not registered the address that the request asks to be answered at.")]
    NotRegistered,
    #[error("The request asks for the answer in another way than by POST.")]
    AnotherBinding,
    #[error("The request asks for a person of its own choice, which Hallkeep does not promise.")]
    AsksForSomeone,
    #[error("The app signs its requests, and this one is not signed.")]
    NotSigned,
    #[error("The signature on the request is not the app's, or the request was altered.")]
    WrongSignature,
    #[error(
        "The request is signed in a way that is no longer safe, or that Hallkeep does not know."
    )]
    UnfitSignature,
    #[error(
        "The request is signed inside, which Hallkeep does not check. It checks requests that come by redirect."
    )]
    SignedInside,

    // What an app is set up with.
    #[error("The app's id is empty, too long, or has letters that an id cannot have.")]
    UnfitAppId,
    #[error("The app has no address to send an answer to.")]
    NoAddress,
    #[error("An address is no whole address that starts with https:// or http://.")]
    UnfitAddress,
    #[error("Two addresses of the app have the same number.")]
    NumberTwice,
    #[error("The app has more than {MOST_ADDRESSES} addresses. Leave out those it no longer uses.")]
    TooManyAddresses,
    #[error("The app has more than {MOST_CERTIFICATES} certificates. Leave out the old ones.")]
    TooManyCertificates,
    #[error("There is no certificate to check the app's signature with.")]
    NoCertificate,
    #[error("A certificate does not read, or its key is too short or of a kind that is not used.")]
    UnfitCertificate,
    #[error("This is not the metadata of one app that takes SAML 2.0.")]
    NotAnApp,
    #[error(
        "This file describes several apps or login servers. Give the file of this one app alone, or type its id and address."
    )]
    SeveralApps,

    // What an answer is made of.
    #[error("Hallkeep's own id is empty, too long, or has letters that an id cannot have.")]
    UnfitIssuer,
    #[error("The private key does not read, is too short, or is no RSA key.")]
    UnfitKey,
    #[error("The certificate is not the one of this private key.")]
    AnotherKey,
    #[error("A person cannot be called this: it is empty, too long, or has letters nobody sees.")]
    UnfitName,
    #[error("An attribute has no name, or one with letters that nobody sees.")]
    UnfitAttribute,
    #[error("Two attributes have the same name.")]
    AttributeTwice,
    #[error("The answer and what it says of the person have the same id.")]
    SameIds,
    #[error("The sign-in is already over.")]
    AlreadyOver,
    #[error("What is said of the person is longer than an app reads.")]
    TooMuchToSay,
    #[error("The person did not sign in the way that the app asked for.")]
    AnotherWay,
    #[error("The document could not be made. This is a fault of Hallkeep.")]
    NotMade,
}
