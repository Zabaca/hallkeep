//! Sending the six digits of a code (ticket 12). Whether anyone has the address is seen here and not
//! where they asked, so that asking takes as long for everyone.

use hallkeep_core::{CodeFor, CodeToSend, Mail};
use hallkeep_keys::open_digits;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::jobs::{NotDone, With};
use crate::mail::Trial;

pub async fn send(with: &With, id: Uuid, trial: Trial) -> Result<(), NotDone> {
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
        return Ok(with.mailer.write_for_nobody(&letter, trial).await?);
    }
    Ok(with.mailer.send_by_clock(&letter, trial).await?)
}

fn letter(code: &CodeToSend, digits: &str) -> Mail {
    let (subject, text) = match (code.purpose, code.is_taken) {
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
    Mail {
        to: code.to.clone(),
        subject: subject.to_owned(),
        text: text.to_owned(),
        code: code.is_taken.then(|| digits.to_owned()),
        link: None,
        good_until: Some(code.expires_at),
    }
}

#[cfg(test)]
mod tests {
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
            };
            let mail = letter(&code, "123456");
            assert_eq!(mail.code.is_some(), is_taken);
            assert!(!mail.subject.contains("123456") && !mail.text.contains("123456"));
            assert_eq!(mail.good_until, Some(OffsetDateTime::UNIX_EPOCH));
        }
    }
}
