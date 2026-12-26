//! Letters, and how they are sent (ticket 13).

use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::Storage;

/// A letter. Every part of it is private: who it is for, and the link or the code in it. So it
/// waits sealed with the key ring, and shows itself in no log.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mail {
    pub to: String,
    pub subject: String,
    /// Plain text, with an empty line between two paragraphs. The HTML is made from it.
    pub text: String,
    /// Digits or letters to type over, which stand by themselves under the text.
    #[serde(default)]
    pub code: Option<String>,
    /// The one thing to press, with what it says. It stands last.
    pub link: Option<(String, String)>,
    /// When what is in it stops working. It is not sent after that.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub good_until: Option<OffsetDateTime>,
}

impl fmt::Debug for Mail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Mail")
    }
}

/// How what is said to a mail server is kept from others on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailSecurity {
    /// TLS from the first moment on.
    Tls,
    /// TLS that is asked for first. A server that does not offer it is not used.
    Starttls,
    /// Nothing is kept from anybody. Only for whoever chose it by this name.
    None,
}

impl MailSecurity {
    pub const ALL: [Self; 3] = [Self::Tls, Self::Starttls, Self::None];

    /// The name it is stored and set by.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tls => "tls",
            Self::Starttls => "starttls",
            Self::None => "none",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == name)
    }

    /// The port that a mail server takes this on, unless it says otherwise.
    pub fn usual_port(self) -> u16 {
        match self {
            Self::Tls => 465,
            Self::Starttls => 587,
            Self::None => 25,
        }
    }
}

/// A mail server, and as whom Hallkeep sends through it. Its password is not among this, so that
/// nothing which shows this can show that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailServer {
    pub host: String,
    pub port: u16,
    pub security: MailSecurity,
    /// What it knows Hallkeep by. A login comes with a password, and none without.
    pub login: Option<String>,
    /// The address that letters come from.
    pub sender: String,
    pub sender_name: String,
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
            text: "Type this code.".to_owned(),
            code: Some("123456".to_owned()),
            link: None,
            good_until: None,
        };
        assert_eq!(format!("{mail:?}"), "Mail");
    }

    /// One that waits while Hallkeep is replaced by a newer one.
    #[test]
    fn a_letter_is_read_as_it_was_kept() {
        let kept = r#"{"to":"robin@example.com","subject":"a","text":"b","link":["c","d"]}"#;
        let mail: Mail = serde_json::from_str(kept).unwrap();
        assert_eq!(mail.link, Some(("c".to_owned(), "d".to_owned())));
        let again = serde_json::to_string(&mail).unwrap();
        assert_eq!(serde_json::from_str::<Mail>(&again).unwrap(), mail);
    }
}
