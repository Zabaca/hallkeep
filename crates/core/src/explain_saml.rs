//! What an explanation says of apps with SAML alone (ticket 32f).

use serde::{Deserialize, Serialize};

use crate::{SamlIdHolder, SamlNameAsked};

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
    /// For names that are addresses, and the app was set up to get others.
    EmailNames,
    /// For names that never change, and it was set up to get others.
    PersistentNames,
    /// For names of a kind that is not made here.
    OtherNames,
    /// For names that are for somebody else than it is set up to get.
    NameMeantFor,
    /// For a way to sign in that this person did not use.
    WayNotMet,
    /// For a way to sign in that there is not here.
    WayNotThere,
}

impl SamlFault {
    /// Every one there is.
    pub const ALL: [Self; 23] = [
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
        Self::EmailNames,
        Self::PersistentNames,
        Self::OtherNames,
        Self::NameMeantFor,
        Self::WayNotMet,
        Self::WayNotThere,
    ];

    /// As the log has it.
    pub fn code(self) -> &'static str {
        match self {
            Self::NoApp => "no_app",
            Self::SeveralApps => "several_apps",
            Self::Address => "address",
            Self::NotSigned => "not_signed",
            Self::WrongSignature => "wrong_signature",
            Self::UnfitSignature => "unfit_signature",
            Self::SignedInside => "signed_inside",
            Self::TooLong => "too_long",
            Self::Unreadable => "unreadable",
            Self::NoIssuer => "no_issuer",
            Self::UnfitId => "unfit_id",
            Self::TooOld => "too_old",
            Self::NotYet => "not_yet",
            Self::ForAnotherAddress => "for_another_address",
            Self::AnotherVersion => "another_version",
            Self::AnotherBinding => "another_binding",
            Self::AsksForSomeone => "asks_for_someone",
            Self::EmailNames => "email_names",
            Self::PersistentNames => "persistent_names",
            Self::OtherNames => "other_names",
            Self::NameMeantFor => "name_meant_for",
            Self::WayNotMet => "way_not_met",
            Self::WayNotThere => "way_not_there",
        }
    }

    /// The kind of name that was asked for, where the app is set up to get another one. Whether it still is
    /// shows in how it is set up now.
    pub fn asked_name(self) -> Option<SamlNameAsked> {
        match self {
            Self::EmailNames => Some(SamlNameAsked::Email),
            Self::PersistentNames => Some(SamlNameAsked::Persistent),
            Self::OtherNames => Some(SamlNameAsked::Other),
            _ => None,
        }
    }
}

/// How the log writes it down that an app named one of its addresses by a number, which stands after this.
pub const SAML_ADDRESS_NUMBER: &str = "its address number ";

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
    /// With all their groups and roles, it would be told more than an app takes.
    ToldTooMuch,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_is_called_what_the_log_calls_it() {
        for fault in SamlFault::ALL {
            assert_eq!(serde_json::to_value(fault).unwrap(), fault.code());
        }
    }
}
