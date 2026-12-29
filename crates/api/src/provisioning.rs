//! The accounts that people have in an app (ticket 33). The routes come with 33e.

use hallkeep_core::provisioning::{ProvisioningFailure, Stopped};

use crate::problem::{Code, Fault, Problem};

impl From<ProvisioningFailure> for Problem {
    fn from(why: ProvisioningFailure) -> Self {
        match why {
            ProvisioningFailure::NotConnected => Self::new(
                Code::AppNotProvisioned,
                "Hallkeep does not look after the accounts in this app.",
                "Connect the app first, with the address and a token that the app gives for SCIM.",
            ),
            ProvisioningFailure::Missing(field) => Fault::new(
                field,
                Code::FieldMissing,
                "Hallkeep does not look after the accounts in this app yet, and a new connection needs this.",
                match field {
                    "address" => "Add \"address\", which the app names as the one for SCIM, such as \"https://app.example.com/scim/v2\".",
                    _ => "Add \"token\". The app makes one in its settings for SCIM.",
                },
            )
            .into(),
            ProvisioningFailure::TokenAgain => Fault::new(
                "token",
                Code::TokenNeededAgain,
                "The token was given for the host as it was, and is sent to no other. Nothing was changed.",
                "Give \"token\" too, with one that is for the new address.",
            )
            .as_problem(),
            ProvisioningFailure::AddressUnfit => Fault::new(
                "address",
                Code::ValueWrong,
                "Nothing can be asked at this address.",
                "Copy the address for SCIM from the app's settings, whole. It begins with https://.",
            )
            .into(),
            ProvisioningFailure::HasStopped(why) => Self::new(
                Code::AppProvisioningStopped,
                match why {
                    Stopped::TokenRefused => "The app refuses the token, so nothing more is asked of it.",
                    Stopped::NotAllowed => {
                        "The token may not look after accounts in the app, so nothing more is asked of it."
                    }
                    Stopped::AddressRefused => "Hallkeep does not send to the app's address.",
                    Stopped::Redirect => {
                        "The app's address sends whoever asks somewhere else, and the token is not sent there."
                    }
                    Stopped::NotScim => "What answers at the address does not speak SCIM.",
                    Stopped::TooSlow => {
                        "The app's list of accounts takes longer to read than there is time for."
                    }
                },
                match why {
                    Stopped::TokenRefused | Stopped::NotAllowed => {
                        "Make a new token in the app, with the right to look after accounts, and give it here."
                    }
                    Stopped::AddressRefused | Stopped::Redirect | Stopped::NotScim => {
                        "Copy the address for SCIM from the app's settings, whole."
                    }
                    Stopped::TooSlow => {
                        "Ask whoever makes the app how its accounts can be read faster, and then give the token once more."
                    }
                },
            ),
            ProvisioningFailure::PreviewOld => Self::new(
                Code::PreviewOutdated,
                "This is not what would be done any more. It was read more than an hour ago, somebody said yes to it already, or the connection or who can open the app has changed.",
                "Have the app's accounts read again, look at what would be done, and say yes to that.",
            ),
            ProvisioningFailure::QuestionOld => Self::new(
                Code::QuestionOutdated,
                "At least one of these App accounts has changed since it was read, needs no answer any more, or can only be put right in the app. Nothing was agreed to.",
                "Read again who waits, and say yes to what is asked now.",
            ),
            ProvisioningFailure::OneByOne => Self::new(
                Code::AnsweredOneByOne,
                "Up to 100 App accounts take one yes, when the same is asked about each and none has to do with somebody else here. Nothing was agreed to.",
                "Say yes to each by itself, or to those that are alike.",
            ),
            ProvisioningFailure::StillUsed(members) => {
                let ids: Vec<_> = members.iter().map(ToString::to_string).collect();
                Self::new(
                    Code::AccountStays,
                    format!(
                        "Somebody who uses it still has this app, so the App account that was asked about stays as it is for: {}. Nothing was agreed to.",
                        ids.join(", ")
                    ),
                    "Leave it, and say yes to the others without it. If it has to go all the same, that can only be done in the app itself.",
                )
            }
        }
    }
}
