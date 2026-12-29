//! Taking out the name of somebody who left, for whoever runs Hallkeep. An owner does it in the console.

use hallkeep_core::{
    Acting, Departures, Management, Member, MemberFilter, MembershipId, NameKept, Page,
};
use hallkeep_store::Store;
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
        let left = member.ended_at.and_then(|at| at.format(&Rfc3339).ok());
        let when = left.map_or_else(|| "still here".to_owned(), |at| format!("gone since {at}"));
        let kept = store.name_kept(&by, member.id).await.map_err(coded)?;
        return Err(format!(
            "This would take the name and the address of {} ({}), {when}, out of their membership in {}, its invitations, the audit log and the reports, which say \"somebody who left\" from then on. {} Their name stays where they changed something for others. What somebody typed is not looked through. Nothing was changed. It cannot be taken back. To do it, say --yes. [not_sure]",
            member.name,
            member.address,
            organization.title,
            stays_with(&kept)
        ));
    }
    store.remove_name(&by, member.id).await.map_err(coded)?;
    if json {
        return Ok(format!("{:#}", json!({ "id": member.id })));
    }
    Ok("Their name and address are taken out, for good.".to_owned())
}

fn stays_with(kept: &NameKept) -> String {
    let mut who: Vec<&str> = kept.apps.iter().map(|app| app.title.as_str()).collect();
    if kept.is_from_elsewhere {
        who.push("the server that they were moved from");
    }
    if who.is_empty() {
        return "An app that they used may keep their name by itself.".to_owned();
    }
    format!(
        "What these call them stays, so that nobody new with the same name comes into their account: {}. An app may also keep their name by itself.",
        who.join(", ")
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
