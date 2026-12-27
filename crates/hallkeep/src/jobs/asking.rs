//! The letter that tells an admin that somebody waits for access (ticket 25b).

use hallkeep_core::{
    Mail, Mailing, MembershipId, OrganizationId, PassesOn, SignIns, ToTell, could_be_a_link,
    greeting,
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
    let installation = with.store.installation().await;
    let installation = installation
        .map_err(NotDone::silence)?
        .ok_or_else(|| NotDone::silence("Hallkeep is not set up yet."))?;
    let mail = letter(&waits, &installation.issuer);
    let own = with.store.mail_server_of(organization).await;
    match own.map_err(NotDone::silence)? {
        Some(own) => {
            let own = opened(&with.ring, organization, own).map_err(NotDone::silence)?;
            Ok(with.mailer.send_through(&own, &mail, PATIENT).await?)
        }
        None => Ok(with.mailer.send(&mail).await?),
    }
}

/// Without the words of whoever asks: a letter of Hallkeep's is believed, and those are anybody's. The address
/// is not: somebody in the organization wrote it.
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
    let app = named(&first.app.title, "an app");
    let at = named(&organization.title, "your organization");
    let others = match waiting.saturating_sub(1) {
        0 => String::new(),
        1 => " One more request waits.".to_owned(),
        more => format!(" {more} more requests wait."),
    };
    let text = format!(
        "{hello}\n\n{who} ({address}) asks for access to {app} at {at}.{doubts}{others} You can say yes or no in the console.\n\nYou get no letter for those who ask while somebody waits, and the next one when nobody does. A request goes by itself after 30 days."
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
                address: "robin@example.com".to_owned(),
                external_id: None,
                version: 1,
                roles: BTreeSet::new(),
                groups: Vec::new(),
                created_at: now,
                ended_at: None,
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
