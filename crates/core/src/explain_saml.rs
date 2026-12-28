//! What an explanation says of apps with SAML alone (ticket 32f).

use serde::{Deserialize, Serialize};

use crate::SamlIdHolder;

/// What was wrong with a request by SAML, more closely than [`RequestFault`] says it. That one is what
/// programs go by for every app, and this is what somebody has to mend. The log keeps the names, so none of
/// them ever changes.
///
/// [`RequestFault`]: crate::RequestFault
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SamlFault {
    /// No app has the id that was sent.
    NoApp,
    /// Several apps have it, and the request does not say which of their addresses it is from.
    SeveralApps,
    /// To be answered at an address that the app does not have.
    Address,
    /// The app is set to sign, and this was not signed.
    NotSigned,
    /// With none of the app's keys.
    WrongSignature,
    /// In a way that is not taken.
    UnfitSignature,
    /// In the document, where nobody looks, and not in the address.
    SignedInside,
    TooLong,
    Unreadable,
    /// It does not say which app it is from.
    NoIssuer,
    UnfitId,
    TooOld,
    /// It was made later than now.
    NotYet,
    /// It was meant for another login server, or for another address of this one.
    ForAnotherAddress,
    AnotherVersion,
    /// To be answered in another way than by POST.
    AnotherBinding,
    /// It names the person who is to come.
    AsksForSomeone,
    /// For another kind of name than the app is set up to get.
    NameKind,
    /// For names that are for somebody else than it is set up to get.
    NameMeantFor,
    /// For a way to sign in that this person did not use.
    WayNotMet,
    /// For a way to sign in that there is not here.
    WayNotThere,
}

impl SamlFault {
    /// Every one there is.
    pub const ALL: [Self; 21] = [
        Self::NoApp,
        Self::SeveralApps,
        Self::Address,
        Self::NotSigned,
        Self::WrongSignature,
        Self::UnfitSignature,
        Self::SignedInside,
        Self::TooLong,
        Self::Unreadable,
        Self::NoIssuer,
        Self::UnfitId,
        Self::TooOld,
        Self::NotYet,
        Self::ForAnotherAddress,
        Self::AnotherVersion,
        Self::AnotherBinding,
        Self::AsksForSomeone,
        Self::NameKind,
        Self::NameMeantFor,
        Self::WayNotMet,
        Self::WayNotThere,
    ];
}

/// What keeps somebody out of an app with SAML whom the decision lets in, as things are now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SamlStop {
    /// The app knows people by their address, and may not be told theirs. Whether they have not shown that it
    /// is theirs, or have not said that it may be told, is theirs alone to know (ADR 0002).
    AddressNeeded,
    /// It knows somebody else by what they would be called there.
    NameOfSomeoneElse {
        was: Vec<SamlIdHolder>,
        /// Somebody of another organization, too.
        elsewhere: bool,
    },
}
