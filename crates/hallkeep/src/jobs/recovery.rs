//! Making a recovery link and sending it to the person's own address (ticket 12).

use hallkeep_core::{
    FIRST_LINK_LASTS, Job, LINK_LASTS, Mail, PersonId, RecoveryNeeds, SignIns, StartedBy,
    ToRecover, greeting,
};
use hallkeep_keys::{RandomToken, TokenKind, address_asked};
use time::OffsetDateTime;

use crate::jobs::beat::Sent;
use crate::jobs::{NotDone, With};
use crate::mail::NotSent;

pub async fn send(with: &With, job: &Job, started: Option<StartedBy>) -> Sent {
    let mut link = None;
    let done = write_and_send(with, job, started, &mut link).await;
    Sent { link, done }
}

/// `may_have` is the link that somebody may have in the end.
async fn write_and_send(
    with: &With,
    job: &Job,
    started: Option<StartedBy>,
    may_have: &mut Option<[u8; 32]>,
) -> Result<(), NotDone> {
    let address = match started {
        Some(_) => None,
        None => Some(address_asked(&with.ring, job).map_err(NotDone::silence)?),
    };
    let now = OffsetDateTime::now_utc();
    let to = with
        .store
        .to_recover(address.as_deref(), started, job.id, now);
    let to = to.await.map_err(NotDone::silence)?;
    // Whoever asked is not told that nobody is there, and it is no fault either. All is done as for
    // somebody, but that no link is kept, which belongs to a person, and that the letter goes nowhere.
    let has_somebody = to.is_some();
    let to = to.unwrap_or_else(|| ToRecover {
        person: PersonId::new(),
        address: address.unwrap_or_else(|| "nobody@example.com".to_owned()),
        name: "Nobody".to_owned(),
        needs: None,
        lasts: LINK_LASTS,
    });
    let installation = with.store.installation().await;
    let installation = installation
        .map_err(NotDone::silence)?
        .ok_or_else(|| NotDone::silence("Hallkeep is not set up yet."))?;
    let link = RandomToken::new(TokenKind::Recovery).map_err(NotDone::silence)?;
    let address = format!("{}/recover/{}", installation.issuer, link.expose());
    let mail = letter(&to, started.is_some(), address, now);
    let started_in = started.map(|by| by.organization);
    let hash = *link.hash().as_bytes();
    let is_let_in = to.needs != Some(RecoveryNeeds::AnInvitation);
    if !has_somebody || !is_let_in {
        let written = with.store.add_no_link(job.id).await;
        written.map_err(NotDone::silence)?;
        return if has_somebody {
            Ok(with.mailer.send(&no_link(&to)).await?)
        } else {
            Ok(with.mailer.write_for_nobody(&mail)?)
        };
    }
    // Before the letter, which can be read as soon as the mail server has it.
    let kept = with
        .store
        .add_link_to_send(hash, &to, started_in, job.id, now);
    if !kept.await.map_err(NotDone::silence)? {
        return Ok(());
    }
    let sent = with.mailer.send(&mail).await;
    // When nobody said whether it was taken, they may have it.
    if matches!(sent, Ok(()) | Err(NotSent::NotConfirmed)) {
        *may_have = Some(hash);
    }
    Ok(sent?)
}

/// To somebody who belongs nowhere. The page said the same as to everyone, so only this letter can say it.
fn no_link(to: &ToRecover) -> Mail {
    let hello = greeting(&to.name);
    Mail {
        to: to.address.clone(),
        subject: "You need an invitation".to_owned(),
        text: format!(
            "{hello}\n\nSomeone asked to get back in with this address. You belong to no organization here at present, so there is no link in this letter.\n\nAn invitation is the way in. Ask an admin of the organization for one. If you still have the passkey or the password that you signed in with, it goes on working.\n\nIf this was not you, do nothing."
        ),
        code: None,
        link: None,
        good_until: None,
        look: None,
    }
}

fn letter(to: &ToRecover, by_an_admin: bool, link: String, now: OffsetDateTime) -> Mail {
    let asked = if by_an_admin {
        "An admin of your organization has started this for you."
    } else {
        "Someone asked to get back in with this address."
    };
    let needs = match to.needs {
        None | Some(RecoveryNeeds::AnInvitation) => "",
        Some(RecoveryNeeds::SecondStep) => {
            " You will also need the digits of your authenticator app, or one of your recovery codes."
        }
        Some(RecoveryNeeds::AnAdmin) => {
            " This link alone is not enough for you. Ask an admin to start a recovery for you too, and if you belong to several organizations, an admin of each. If nobody there can, ask whoever runs Hallkeep: with the command \"hallkeep recover-owner\" they let an owner back in, who can then help you."
        }
    };
    let hello = greeting(&to.name);
    // Whoever was never here has nothing to get back to.
    if to.lasts == FIRST_LINK_LASTS && to.needs.is_none() {
        let days = to.lasts.whole_days();
        return Mail {
            to: to.address.clone(),
            subject: "Choose how you sign in".to_owned(),
            text: format!(
                "{hello}\n\nYour organization has a new page to sign in to its apps, and you have not been there yet. An admin has sent you this link, with which you choose how you sign in there from now on. It works once, within {days} days.\n\nIf you do not know what this is about, ask at your organization before you open it. Never pass it on: whoever has the link can sign in as you."
            ),
            code: None,
            link: Some(("Choose how you sign in".to_owned(), link)),
            good_until: Some(now + to.lasts),
            look: None,
        };
    }
    let within = match to.lasts.whole_days() {
        0 => "for one hour".to_owned(),
        days => format!("within {days} days"),
    };
    let text = format!(
        "{hello}\n\n{asked} Open the link to choose a new way to sign in. It works once, {within}.{needs}\n\nIf this was not you, do nothing. Nothing has changed, and nobody else has this link. Never pass it on."
    );
    Mail {
        to: to.address.clone(),
        subject: "Get back in".to_owned(),
        text,
        code: None,
        link: Some(("Get back in".to_owned(), link)),
        good_until: Some(now + to.lasts),
        look: None,
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::PersonId;
    use time::Duration;

    use super::*;

    #[test]
    fn a_letter_says_who_began_it_and_what_the_link_is_short_of() {
        for (needs, by_an_admin, says) in [
            (None, false, "Someone asked"),
            (None, true, "An admin of your organization"),
            (Some(RecoveryNeeds::SecondStep), false, "authenticator app"),
            (Some(RecoveryNeeds::AnAdmin), false, "Ask an admin"),
        ] {
            let to = ToRecover {
                person: PersonId::new(),
                address: "robin@example.com".to_owned(),
                name: "Robin".to_owned(),
                needs,
                lasts: LINK_LASTS,
            };
            let now = OffsetDateTime::UNIX_EPOCH;
            let mail = letter(
                &to,
                by_an_admin,
                "https://login.example.com/x".to_owned(),
                now,
            );
            assert!(mail.text.contains(says), "{}", mail.text);
            assert_eq!(mail.to, "robin@example.com");
            assert_eq!(mail.good_until, Some(now + LINK_LASTS));
            assert!(mail.text.contains("once, for one hour."));
            let first = ToRecover {
                lasts: Duration::days(7),
                ..to
            };
            let mail = letter(&first, true, String::new(), now);
            assert_eq!(mail.good_until, Some(now + Duration::days(7)));
            assert!(mail.text.contains("once, within 7 days."), "{}", mail.text);
            // Nobody gets back in who was never there.
            let gets_back = mail.subject == "Get back in";
            assert_eq!(gets_back, needs.is_some(), "{}", mail.subject);
        }
    }

    #[test]
    fn whoever_belongs_nowhere_is_sent_no_link() {
        let mail = no_link(&ToRecover {
            person: PersonId::new(),
            address: "robin@example.com".to_owned(),
            name: "Robin".to_owned(),
            needs: Some(RecoveryNeeds::AnInvitation),
            lasts: LINK_LASTS,
        });
        assert!(mail.link.is_none() && !mail.text.contains("://"));
        assert!(mail.text.contains("An invitation is the way in"));
    }
}
