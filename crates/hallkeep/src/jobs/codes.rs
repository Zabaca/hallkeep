//! Sending the six digits of a code (ticket 12). Whether anyone has the address is seen here and not
//! where they asked, so that asking takes as long for everyone.

use hallkeep_core::{CodeFor, CodeToSend, Mail, could_be_a_link};
use hallkeep_keys::open_digits;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::jobs::{NotDone, With};

pub async fn send(with: &With, id: Uuid) -> Result<(), NotDone> {
    let now = OffsetDateTime::now_utc();
    let code = with.store.code_to_send(id, now).await;
    // It was used, or it has run out.
    let Some(code) = code.map_err(NotDone::silence)? else {
        return Ok(());
    };
    let opened = open_digits(&with.ring, id, code.sealed.clone()).map_err(NotDone::silence)?;
    let digits = std::str::from_utf8(opened.digits()).map_err(NotDone::silence)?;
    let letter = letter(&code, digits);
    if !code.has_somebody {
        return Ok(with.mailer.write_for_nobody(&letter)?);
    }
    Ok(with.mailer.send(&letter).await?)
}

fn letter(code: &CodeToSend, digits: &str) -> Mail {
    let (subject, text) = match (code.purpose, code.is_taken) {
        (CodeFor::SignUp, _) => return to_sign_up(code, digits),
        (CodeFor::Join, _) => return to_join(code, digits),
        (CodeFor::Verify, _) => (
            "Your code",
            "Type these digits on the page that asked for them, to show that this address is yours. They work for ten minutes.\n\nIf you did not ask for them, do nothing.",
        ),
        (CodeFor::SignIn, true) => (
            "Your sign-in code",
            "Type these digits on the page that asked for them. They work once, for ten minutes, and only in the browser you asked from.\n\nNobody from your organization will ever ask you for them. If you did not ask for them, do nothing.",
        ),
        // The page said the same as to everyone, so only this letter can say it.
        (CodeFor::SignIn, false) => (
            "You cannot sign in with a code",
            "Someone asked for a code to sign in with this address. Your organization does not let you sign in that way, so there is none.\n\nSign in with your passkey. If you have lost it, choose \"I cannot get in\" on the sign-in page.",
        ),
    };
    written(code, digits, subject.to_owned(), text.to_owned())
}

const TYPE: &str = "They work once, for ten minutes, and only in the browser you asked from.\n\nNobody will ever ask you for them. If you did not ask for them, do nothing.";

/// What it is called was chosen by whoever manages it, and the letter comes from Hallkeep.
fn to(title: Option<&str>) -> String {
    let title = title.filter(|title| !could_be_a_link(title));
    title.map(|title| format!(" {title}")).unwrap_or_default()
}

/// To whoever comes by an outside login and says that they are new. It is the same whoever has the address: the page
/// says who is known once the digits have come back.
fn to_join(code: &CodeToSend, digits: &str) -> Mail {
    let to = to(code.joins.as_deref());
    let text = format!("Type these digits on the page that asked for them, to join{to}. {TYPE}");
    written(code, digits, format!("Your code to join{to}"), text)
}

/// To whoever asked to sign up to an app. The page said the same as to everyone, so only this says who is known.
fn to_sign_up(code: &CodeToSend, digits: &str) -> Mail {
    let signs_up = code.signs_up.as_ref();
    let to = match to(signs_up.map(|one| one.to.as_str())) {
        title if title.is_empty() => title,
        title => format!(" to{title}"),
    };
    let is_known = signs_up.is_some_and(|one| one.is_known);
    let (subject, text) = match (is_known, code.is_taken) {
        (false, _) => (
            format!("Your code to sign up{to}"),
            format!("Type these digits on the page that asked for them, to sign up{to}. {TYPE}"),
        ),
        (true, true) => (
            "You are here already".to_owned(),
            format!(
                "Someone asked to sign up{to} with this address, and you sign in with it already. Type these digits on the page that asked for them, and they sign you in as who you are. {TYPE}"
            ),
        ),
        // Somebody who is disabled reads this too, so it promises nobody that they get in; and somebody
        // of another organization, who can sign up once they are signed in.
        (true, false) => (
            "You are here already".to_owned(),
            format!(
                "Someone asked to sign up{to} with this address, and it is known here already. So there is no code in this letter.\n\nIf it was you, open the app again and choose to sign in. If that does not let you in, choose \"I cannot get in\" on the sign-in page. If no letter comes of that either, ask whoever looks after this sign-in.\n\nIf it was not you who asked, do nothing."
            ),
        ),
    };
    written(code, digits, subject, text)
}

fn written(code: &CodeToSend, digits: &str, subject: String, text: String) -> Mail {
    Mail {
        to: code.to.clone(),
        subject,
        text,
        code: code.is_taken.then(|| digits.to_owned()),
        link: None,
        good_until: Some(code.expires_at),
        look: None,
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::LetterToSignUp;

    use super::*;

    #[test]
    fn digits_go_only_to_whoever_can_use_them() {
        for (purpose, is_taken) in [
            (CodeFor::SignIn, true),
            (CodeFor::SignIn, false),
            (CodeFor::Verify, true),
        ] {
            let code = CodeToSend {
                to: "robin@example.com".to_owned(),
                purpose,
                sealed: Vec::new(),
                expires_at: OffsetDateTime::UNIX_EPOCH,
                is_taken,
                has_somebody: true,
                signs_up: None,
                joins: None,
            };
            let mail = letter(&code, "123456");
            assert_eq!(mail.code.is_some(), is_taken);
            assert!(!mail.subject.contains("123456") && !mail.text.contains("123456"));
            assert_eq!(mail.good_until, Some(OffsetDateTime::UNIX_EPOCH));
        }
    }

    #[test]
    fn a_letter_to_somebody_who_signs_up_names_the_app_and_says_who_is_known() {
        for (is_known, is_taken) in [(false, true), (true, true), (true, false)] {
            let of = |to: &str| {
                let code = CodeToSend {
                    to: "robin@example.com".to_owned(),
                    purpose: CodeFor::SignUp,
                    sealed: Vec::new(),
                    expires_at: OffsetDateTime::UNIX_EPOCH,
                    is_taken,
                    has_somebody: true,
                    signs_up: Some(LetterToSignUp {
                        to: to.to_owned(),
                        is_known,
                    }),
                    joins: None,
                };
                letter(&code, "123456")
            };
            let mail = of("Notes");
            assert_eq!(mail.code.is_some(), is_taken);
            assert!(mail.text.contains("sign up to Notes"), "{}", mail.text);
            assert_eq!(mail.text.contains("already"), is_known);
            // Whoever gets no digits can be disabled.
            let says_they_get_in = mail.text.contains("you sign in with it");
            assert_eq!(says_they_get_in, is_known && is_taken, "{}", mail.text);
            assert!(mail.link.is_none());
            // A stranger chooses whom this goes to, and an app's name must not lead them anywhere.
            let mail = of("Free money at evil.example");
            assert!(!format!("{}{}", mail.subject, mail.text).contains("evil"));
        }
    }

    #[test]
    fn a_letter_to_somebody_who_joins_names_the_organization_and_nobody() {
        let of = |title: &str, has_somebody| {
            let code = CodeToSend {
                to: "robin@example.com".to_owned(),
                purpose: CodeFor::Join,
                sealed: Vec::new(),
                expires_at: OffsetDateTime::UNIX_EPOCH,
                is_taken: true,
                has_somebody,
                signs_up: None,
                joins: Some(title.to_owned()),
            };
            letter(&code, "123456")
        };
        let mail = of("Northwind", false);
        assert!(mail.text.contains("to join Northwind."), "{}", mail.text);
        assert!(mail.code.is_some() && mail.link.is_none());
        assert_eq!(mail.text, of("Northwind", true).text);
        let mail = of("Free money at evil.example", false);
        assert!(!format!("{}{}", mail.subject, mail.text).contains("evil"));
    }
}
