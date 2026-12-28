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
                "Find who has it in the list of this app's ids, and take it from them first if it is not theirs. If nobody has it there, it is somebody's address: they are called so where they have no id of their own.",
            ),
            SamlFailure::PersonIdWas(one) => Self::new(
                Code::SamlPersonIdWasTaken,
                whose_it_was(&quoted(&one.app.title), one.member, &one.was, |was| {
                    quoted(&was.name)
                }),
                format!(
                    "Make sure that this is what you want. Then send it again with everybody who had it in `was`: {}.",
                    one.was
                        .iter()
                        .map(|was| was.id.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ),
            SamlFailure::PersonIdElsewhere => Self::new(
                Code::SamlPersonIdElsewhere,
                "This id is in use at this app by somebody whom you cannot see, so it cannot be given to anybody here. Whoever has it is that person to the app.",
                "Give them another id. Whether this one is given up is for the admins of the organization that the other person belongs to.",
            ),
            SamlFailure::IdFixed => Self::new(
                Code::SamlIdFixed,
                "This app has people with an id of their own, or was said to be another account at its service. That was said of the app with this id, and would be wrong for another one.",
                "Take those ids from the people first. If it was said to be another account, or if there are too many ids, remove the app and add it again with the other id.",
            ),
            SamlFailure::PersonIdUnfit => Self::new(
                Code::SamlPersonIdUnfit,
                "Nobody can be called this. An id has up to 256 letters, and none that cannot be seen.",
                "Copy the id from the app again, without what stands around it.",
            ),
        }
    }
}
