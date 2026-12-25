//! Letters, and how they are sent (ticket 13).

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Storage;

/// A letter. Every part of it is private: who it is for, and the link or the code in it. So it waits
/// sealed with the key ring, and shows itself in no log.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mail {
    pub to: String,
    pub subject: String,
    /// Plain text. The HTML is made from it.
    pub text: String,
    /// The one thing to press, with what it says.
    pub link: Option<(String, String)>,
}

impl fmt::Debug for Mail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Mail")
    }
}

/// How an organization sends its mail, as the store keeps it.
pub trait Mailing: Storage {}

/// Why a change to it was not made. Its words for the API are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MailFailure {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_does_not_show_itself() {
        let mail = Mail {
            to: "robin@example.com".to_owned(),
            subject: "Your code".to_owned(),
            text: "123456".to_owned(),
            link: None,
        };
        assert_eq!(format!("{mail:?}"), "Mail");
    }
}
