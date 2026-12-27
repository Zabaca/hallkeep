//! Apps that sign people in with SAML (ticket 32c). The routes come with 32e.

use hallkeep_core::SamlFailure;

use crate::approvals::words::whose_it_was;
use crate::plans::words::quoted;
use crate::problem::{Code, Problem};

impl From<SamlFailure> for Problem {
    fn from(why: SamlFailure) -> Self {
        match why {
            SamlFailure::AnotherWay => Self::new(
                Code::AppNotSaml,
                "This app does not sign people in with SAML.",
                "Read the app to see how it does, or add another one that uses SAML.",
            ),
            SamlFailure::AddressTaken => Self::new(
                Code::SamlAddressTaken,
                "Another app with the same id has one of these addresses, or this one has it twice. A request could not be told to be of one of them.",
                "Give each address once, to the one app that takes answers there.",
            ),
            SamlFailure::PersonIdTaken => Self::new(
                Code::SamlPersonIdTaken,
                "Somebody else is called this at the app, or something that an app can take for the same. They would be one person there.",
                "Find who has it in the list of this app's ids. Take it from them first if it is not theirs.",
            ),
            SamlFailure::PersonIdWas(one) => Self::new(
                Code::SamlPersonIdWasTaken,
                whose_it_was(
                    &quoted(&one.app.title),
                    one.member,
                    &one.was,
                    &quoted(&one.was.name),
                ),
                format!(
                    "Make sure that this is what you want. Then send it again with the id of whoever had it, {}, in `was`.",
                    one.was.id
                ),
            ),
            SamlFailure::PersonIdUnfit => Self::new(
                Code::SamlPersonIdUnfit,
                "Nobody can be called this. An id has up to 256 letters, and none that cannot be seen.",
                "Copy the id from the app again, without what stands around it.",
            ),
        }
    }
}
