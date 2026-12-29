//! The letter that tells an admin that somebody waits for access (ticket 25b), and the one that tells whoever
//! asked what the answer is (26b).

use hallkeep_core::{
    AnswerToTell, AskedId, Mail, Mailing, MembershipId, OrganizationId, PassesOn, Said, SignIns,
    ToTell, could_be_a_link, greeting,
};
use time::OffsetDateTime;

use crate::jobs::letters::opened;
use crate::jobs::{NotDone, With};
use crate::mail::PATIENT;

/// Through the organization's own mail server when it has one, and otherwise through the installation's.
pub async fn tell(
    with: &With,
    organization: OrganizationId,
    admin: MembershipId,
) -> Result<(), NotDone> {
    let now = OffsetDateTime::now_utc();
    let waits = with.store.who_waits(organization, admin, now).await;
    // It was answered meanwhile, or this one answers nothing here any more.
    let Some(waits) = waits.map_err(NotDone::silence)? else {
        return Ok(());
    };
    let mail = letter(&waits, &issuer(with).await?);
    let own = with.store.mail_server_of(organization).await;
    match own.map_err(NotDone::silence)? {
        Some(own) => {
            let own = opened(&with.ring, organization, own).map_err(NotDone::silence)?;
            Ok(with.mailer.send_through(&own, &mail, PATIENT).await?)
        }
        None => Ok(with.mailer.send(&mail).await?),
    }
}

async fn issuer(with: &With) -> Result<String, NotDone> {
    let installation = with.store.installation().await;
    let installation = installation.map_err(NotDone::silence)?;
    let installation =
        installation.ok_or_else(|| NotDone::silence("Hallkeep is not set up yet."))?;
    Ok(installation.issuer)
}

/// Only through the installation's mail server, like the codes that a person asks for. Through an organization's
/// own, whoever runs that would read from a letter coming whether an address that an admin wrote is theirs, and
/// they would read which of their organizations answered. Without one they read the answer on their page.
pub async fn tell_answer(
    with: &With,
    organization: OrganizationId,
    member: MembershipId,
    asked: AskedId,
) -> Result<(), NotDone> {
    if !with.mailer.has_server() {
        return Ok(());
    }
    let now = OffsetDateTime::now_utc();
    let answer = with.store.answer_to_tell(organization, member, asked, now);
    let Some(answer) = answer.await.map_err(NotDone::silence)? else {
        return Ok(());
    };
    let mail = answer_letter(&answer, &issuer(with).await?);
    Ok(with.mailer.send(&mail).await?)
}

/// Without the reason of a no: that is on the page, in the admin's words.
fn answer_letter(answer: &AnswerToTell, issuer: &str) -> Mail {
    let hello = greeting(&answer.name);
    let app = if could_be_a_link(&answer.app) {
        "an app"
    } else {
        &answer.app
    };
    let (subject, says, press) = match answer.said {
        Said::Yes => (
            "You can open what you asked for",
            "The answer is yes: it is open to you.",
            "Open it from your apps",
        ),
        Said::No {
            with_a_reason: true,
        } => (
            "The answer is no",
            "The answer is no. The reason is with your apps, and so is the day from which you can ask again.",
            "Read the reason",
        ),
        Said::No {
            with_a_reason: false,
        } => (
            "The answer is no",
            "The answer is no. The day from which you can ask again is with your apps.",
            "See your apps",
        ),
    };
    Mail {
        to: answer.to.clone(),
        subject: subject.to_owned(),
        text: format!("{hello}\n\nYou asked for access to {app}. {says}"),
        code: None,
        link: Some((press.to_owned(), format!("{issuer}/apps"))),
        good_until: None,
        look: None,
    }
}

/// Without the words of whoever asks: a letter of Hallkeep's is believed, and those are anybody's. The address
/// is not: somebody in the organization wrote it. Of whoever signed up by themselves both are their own words, and
/// stand in the console alone.
fn letter(waits: &ToTell, issuer: &str) -> Mail {
    let named = |name: &str, other: &str| {
        if could_be_a_link(name) {
            other.to_owned()
        } else {
            name.to_owned()
        }
    };
    let ToTell {
        admin,
        organization,
        first,
        waiting,
    } = waits;
    let hello = greeting(&admin.name);
    let person = &first.person;
    let who = named(&person.name, "Somebody");
    let address = &person.address;
    let mut doubts = String::new();
    if !person.address_is_verified {
        doubts.push_str(" Nothing here shows that this address is theirs.");
    }
    if person.name_is_shared {
        doubts.push_str(" Somebody else there has the same name.");
    }
    let who = if person.is_stranger {
        "Somebody who signed up by themselves".to_owned()
    } else {
        format!("{who} ({address})")
    };
    if person.is_stranger {
        doubts = " Nobody there has let them into an app yet. The console shows their name and the address that they have shown to be theirs.".to_owned();
    }
    let app = named(&first.app.title, "an app");
    let at = named(&organization.title, "your organization");
    let others = match waiting.saturating_sub(1) {
        0 => String::new(),
        1 => " One more request waits.".to_owned(),
        more => format!(" {more} more requests wait."),
    };
    let text = format!(
        "{hello}\n\n{who} asks for access to {app} at {at}.{doubts}{others} You can say yes or no in the console.\n\nThis is the only letter while anybody waits, however many more ask. A request that nobody answers goes away after 30 days."
    );
    Mail {
        to: admin.address.clone(),
        subject: "Somebody asks for access".to_owned(),
        text,
        code: None,
        link: Some((
            "See who waits".to_owned(),
            format!("{issuer}/console/{}", organization.name),
        )),
        good_until: None,
        look: None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use hallkeep_core::{AccessRequest, AccessRequestId, AppId, Asker, Member, Mention};

    use super::*;

    fn waits(who: &str, app: &str, waiting: u64) -> ToTell {
        let now = OffsetDateTime::UNIX_EPOCH;
        let id = MembershipId::new();
        ToTell {
            admin: Member {
                id,
                name: "Robin".to_owned(),
                given_name: None,
                family_name: None,
                address: "robin@example.com".to_owned(),
                external_id: None,
                version: 1,
                roles: BTreeSet::new(),
                groups: Vec::new(),
                created_at: now,
                ended_at: None,
                leaving: None,
                name_removed_at: None,
                changed: None,
            },
            organization: Mention {
                id: OrganizationId::new(),
                name: "northwind".to_owned(),
                title: "Northwind Dental".to_owned(),
            },
            first: AccessRequest {
                id: AccessRequestId::new(),
                person: Asker {
                    id,
                    name: who.to_owned(),
                    address: "sam@example.com".to_owned(),
                    address_is_verified: true,
                    name_is_shared: false,
                    is_stranger: false,
                },
                app: Mention {
                    id: AppId::new(),
                    name: "payroll".to_owned(),
                    title: app.to_owned(),
                },
                why: Some("Look at pay.example.com".to_owned()),
                created_at: now,
                expires_at: now,
            },
            waiting,
        }
    }

    #[test]
    fn whoever_asked_reads_the_answer_and_nothing_that_an_admin_wrote() {
        let letter = |app: &str, said| {
            let answer = AnswerToTell {
                to: "sam@example.com".to_owned(),
                name: "Sam".to_owned(),
                app: app.to_owned(),
                said,
            };
            answer_letter(&answer, "https://login.example.com")
        };
        let mail = letter("Payroll", Said::Yes);
        assert_eq!(
            mail.text,
            "Hello Sam,\n\nYou asked for access to Payroll. The answer is yes: it is open to you."
        );
        let (_, link) = mail.link.unwrap();
        assert_eq!(link, "https://login.example.com/apps");
        for (with_a_reason, says) in [
            (true, "The answer is no. The reason is with your apps,"),
            (false, "The answer is no. The day from which"),
        ] {
            let mail = letter("Payroll", Said::No { with_a_reason });
            assert!(mail.text.contains(says), "{}", mail.text);
        }
        let mail = letter("pay.example.com", Said::Yes);
        assert!(!mail.text.contains("pay.example"), "{}", mail.text);
        assert!(mail.text.contains("access to an app. "));
    }

    #[test]
    fn a_letter_says_who_waits_and_nothing_that_they_wrote() {
        let mail = letter(
            &waits("Sam Reyes", "Payroll", 1),
            "https://login.example.com",
        );
        let begins = "Hello Robin,\n\nSam Reyes (sam@example.com) asks for access to Payroll at Northwind Dental. You can say";
        assert!(mail.text.starts_with(begins), "{}", mail.text);
        let (_, link) = mail.link.unwrap();
        assert_eq!(link, "https://login.example.com/console/northwind");
        for (waiting, says) in [
            (2, "Dental. One more request waits. You"),
            (12, " 11 more requests wait. "),
        ] {
            let mail = letter(&waits("Sam Reyes", "Payroll", waiting), "x");
            assert!(mail.text.contains(says), "{}", mail.text);
        }
        let mut new = waits("Sam Reyes", "Payroll", 1);
        new.first.person.is_stranger = true;
        let mail = letter(&new, "x");
        let says = "Robin,\n\nSomebody who signed up by themselves asks for access to Payroll at Northwind Dental. Nobody there has let them into an app yet.";
        assert!(mail.text.contains(says), "{}", mail.text);
        assert!(!mail.text.contains("Sam") && !mail.text.contains("sam@"));
        let mut other = waits("Sam Reyes", "Payroll", 2);
        other.first.person.address_is_verified = false;
        other.first.person.name_is_shared = true;
        let mail = letter(&other, "x");
        let says = "Dental. Nothing here shows that this address is theirs. Somebody else there has the same name. One more";
        assert!(mail.text.contains(says), "{}", mail.text);
        // Not even where they chose what they are called.
        let mail = letter(&waits("Look at pay.example.com", "pay.example.com", 1), "x");
        assert!(!mail.text.contains("pay.example"), "{}", mail.text);
        assert!(
            mail.text
                .contains("Somebody (sam@example.com) asks for access to an app at")
        );
    }
}
