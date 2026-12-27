//! The keys for SAML (ticket 32b). The routes come with 32e.

use hallkeep_core::SamlKeyFailure;

use crate::problem::{Code, Problem};

impl From<SamlKeyFailure> for Problem {
    fn from(why: SamlKeyFailure) -> Self {
        match why {
            SamlKeyFailure::NoneYet => Self::new(
                Code::SamlKeyNotFound,
                "The organization has no key for SAML yet.",
                "Add an app that uses SAML. The first key is made with it.",
            ),
            SamlKeyFailure::NotThere => Self::new(
                Code::SamlKeyNotFound,
                "The organization has no such key for SAML, or has it no more.",
                "Read which keys there are now, then decide again.",
            ),
            SamlKeyFailure::AlreadyBeside => Self::new(
                Code::SamlKeyExists,
                "There is a second key beside the one that signs, and there can be only one. No key was made.",
                "Go over to that key if it is the next one. If it is the one before, end it once every app has the new certificate, and then make another.",
            ),
            SamlKeyFailure::Signs => Self::new(
                Code::SamlKeySigns,
                "This key signs every answer to apps that use SAML, so it cannot be ended.",
                "Make another key ready, add its certificate at each app and go over to it. Then end this one.",
            ),
            SamlKeyFailure::Over => Self::new(
                Code::SamlKeyOver,
                "The certificate of this key has ended, and apps that look at it would let nobody in.",
                "End this key and make another one ready.",
            ),
        }
    }
}
