//! Taking out the name of somebody who left, for whoever runs Hallkeep. An owner does it in the console.

use hallkeep_core::{
    Acting, Departures, Failure, Management, Member, MemberFilter, MembershipId, NameKept,
    OrganizationFailure, Page,
};
use hallkeep_store::{Error, Store};
use serde_json::json;
use time::format_description::well_known::Rfc3339;

use crate::config::DatabaseSetting;
use crate::ending::{coded, named};
use crate::links::open;

pub async fn remove_name(
    database: &DatabaseSetting,
    organization: &str,
    person: &str,
    is_sure: bool,
    json: bool,
) -> Result<String, String> {
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let store = open(&url).await?;
    let organization = named(&store, organization).await?;
    let by = Acting::operator(organization.id);
    let member = found(&store, &by, person).await?;
    if !is_sure {
        // Nothing is asked for that would be refused.
        if store.name_can_go(&by, member.id).await.map_err(why_not)? {
            return Ok(
                "Their name and address are taken out already. Nothing was changed.".to_owned(),
            );
        }
        let left = member.ended_at.and_then(|at| at.format(&Rfc3339).ok());
        let when = left.map_or_else(String::new, |at| format!(", gone since {at},"));
        let kept = store.name_kept(&by, member.id).await.map_err(coded)?;
        return Err(format!(
            "This would take the name and the address of {} ({}){when} out of their membership in {}, the invitations that they accepted or were asked back with, the audit log and the reports, which say \"somebody who left\" from then on. {} Their name stays where they changed something for others themselves; where an agent of theirs did it, only their id stays. A plan, an approval or a move that names them is itself kept up to about 30 days more; what the audit log says of it stays as long as the log does. Invitations from before they left that they never accepted are not looked for, nor is what somebody typed. Nothing was changed. It cannot be taken back. To do it, say --yes. [not_sure]",
            member.name,
            member.address,
            organization.title,
            stays_with(member.id, &kept)
        ));
    }
    store.remove_name(&by, member.id).await.map_err(why_not)?;
    if json {
        return Ok(format!("{:#}", json!({ "id": member.id })));
    }
    Ok("Their name and address are taken out, for good.".to_owned())
}

/// In words of its own: what the store says of these is for a program.
fn why_not(error: Error) -> String {
    let Error::Management(Failure::Organization(failure)) = &error else {
        return coded(error);
    };
    match failure {
        OrganizationFailure::NotLeftLongEnough => "Their name can be taken out once they have been gone 30 days. Nothing was changed. [not_left_long_enough]".to_owned(),
        OrganizationFailure::AccountStillOpen => "An account of theirs in an app waits for a person, or is still to be closed. Nothing was changed. Look at their report and at the apps with provisioning. [account_still_open]".to_owned(),
        OrganizationFailure::InvitedAgain => "An invitation to their address can still be accepted. Nothing was changed. End it first if they are not coming back. [invited_again]".to_owned(),
        _ => coded(error),
    }
}

fn stays_with(person: MembershipId, kept: &NameKept) -> String {
    let mut lines: Vec<String> = kept
        .apps
        .iter()
        .map(|one| {
            let title = &one.app.title;
            if one.names.is_empty() {
                return format!(
                    "\n  {title} was told a name of theirs, of which Hallkeep keeps only a print."
                );
            }
            let take = if one.has_given_id {
                format!(
                    " Once their account there is gone: hallkeep saml take-id {} --person {}",
                    one.app.name,
                    person.as_uuid()
                )
            } else {
                String::new()
            };
            format!("\n  {title} knows them as {}.{take}", one.names.join(", "))
        })
        .collect();
    if let Some(name) = &kept.elsewhere {
        lines.push(format!(
            "\n  The server that they were moved from knew them as {name}."
        ));
    }
    let own =
        "Ids that say nothing of a person stay as well, and an app may keep their name by itself.";
    if lines.is_empty() {
        return own.to_owned();
    }
    format!(
        "This stays, or somebody new with such a name would come into their account there:{}\n{own}",
        lines.concat()
    )
}

/// By their id, or by the address that the organization has of them, also after they left.
async fn found(store: &Store, by: &Acting, person: &str) -> Result<Member, String> {
    if let Ok(id) = person.parse::<uuid::Uuid>() {
        return store
            .person(by, MembershipId::from_uuid(id))
            .await
            .map_err(coded);
    }
    let filter = MemberFilter {
        address: Some(person.to_owned()),
        ended: true,
        ..MemberFilter::default()
    };
    let page = Page {
        after: None,
        limit: 2,
    };
    let found = store.people(by, &filter, &page).await.map_err(coded)?;
    match <[Member; 1]>::try_from(found.items) {
        Ok([member]) => Ok(member),
        Err(none) if none.is_empty() => Err(format!(
            "Nobody of this organization has the address {person}. Nothing was changed. [person_not_found]"
        )),
        Err(_) => Err(format!(
            "More than one has the address {person}. Nothing was changed. Give the id instead. [person_not_found]"
        )),
    }
}
