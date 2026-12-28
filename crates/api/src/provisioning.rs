//! The accounts that people have in an app (ticket 33). The routes come with 33e.

use hallkeep_core::provisioning::ProvisioningFailure;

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
        }
    }
}
