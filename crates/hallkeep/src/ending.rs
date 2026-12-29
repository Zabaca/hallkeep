//! The end of an organization, and the way back from it, for whoever runs Hallkeep (refusal R53).

use hallkeep_core::{Acting, EndedOrganization, Mention, OrganizationId, Organizations, plain_or};
use hallkeep_store::{AddressWent, NoWayBack, Store};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::config::DatabaseSetting;
use crate::links::open;

fn coded(error: hallkeep_store::Error) -> String {
    format!("{error} [{}]", error.code())
}

fn day(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

/// Those that have ended and can be brought back or are not removed yet.
pub async fn list(database: &DatabaseSetting, json: bool) -> Result<String, String> {
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let ended = open(&url).await?.ended_organizations().await;
    let ended = ended.map_err(coded)?;
    if json {
        let all: Vec<_> = ended.iter().map(shown).collect();
        return Ok(format!("{:#}", json!(all)));
    }
    if ended.is_empty() {
        return Ok("No organization here has ended. To end one, give its short name.".to_owned());
    }
    let lines: String = ended
        .iter()
        .map(|one| {
            format!(
                "\n  {}  {}, ended {}, can be brought back until {}",
                one.organization.name,
                one.organization.title,
                day(one.ended_at),
                day(one.kept_until())
            )
        })
        .collect();
    Ok(format!(
        "These have ended. \"hallkeep end-organization NAME --take-back\" brings one back:{lines}"
    ))
}

pub async fn end(
    database: &DatabaseSetting,
    name: &str,
    is_sure: bool,
    json: bool,
) -> Result<String, String> {
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let store = open(&url).await?;
    let one = named(&store, name).await?;
    let by = Acting::operator(one.id);
    if !is_sure {
        let others = store.who_loses_apps_with(&by).await.map_err(coded)?;
        return Err(format!(
            "This would end {} ({}). Nothing was changed. Nobody could sign in through it or to an app of it any more. {} What it has is removed for good 30 days later, its audit log included. Its people stay in Hallkeep, with how they sign in and what they have in other organizations. Whoever belongs only to this one, and meanwhile signs up or is invited elsewhere with the same address, begins there as somebody new, and the address is then not theirs here any more. Accounts that Hallkeep made for them in apps stay open there. Take out first what you want to keep: \"hallkeep export\" writes how it is set up, and an auditor of it can download its audit log. Then say --yes. [not_sure]",
            one.title,
            one.name,
            who_loses(others)
        ));
    }
    let ended = store
        .end_organization(&by, &one.name)
        .await
        .map_err(coded)?;
    if json {
        return Ok(format!("{:#}", shown(&ended)));
    }
    Ok(format!(
        "{} ({}) has ended. Nobody gets into it, and its apps are turned off. Until {} \"hallkeep end-organization {} --take-back\" brings it back. After that what it had is removed.",
        ended.organization.title,
        ended.organization.name,
        day(ended.kept_until()),
        ended.organization.name
    ))
}

pub async fn take_back(
    database: &DatabaseSetting,
    name: &str,
    json: bool,
) -> Result<String, String> {
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let store = open(&url).await?;
    let ended = store.ended_organizations().await.map_err(coded)?;
    let one = ended.iter().find(|one| one.organization.name == name);
    let Some(one) = one else {
        return Err(format!(
            "No organization with the short name {name} has ended here. Nothing was changed. \"hallkeep end-organization\" lists those that have. [organization_not_found]"
        ));
    };
    let by = Acting::operator(one.organization.id);
    let back = store.bring_back(&by).await;
    let Some(back) = back.map_err(coded)? else {
        return Err(format!(
            "{name} ended more than 30 days ago, and what it had is being removed. It cannot be brought back. [ended_too_long_ago]"
        ));
    };
    // It is back whatever comes of this.
    let went = store.whose_address_went(back.id, one.ended_at).await;
    let went = went.map_err(coded);
    if json {
        let (went, not_looked) = match &went {
            Ok(went) => (Some(went), None),
            Err(why) => (None, Some(why)),
        };
        let went = went.map(|all| {
            let all = all.iter();
            let all = all.map(|one| json!({ "name": one.name, "address": one.address, "no_way_back": one.no_way_back.map(code_of) }));
            all.collect::<Vec<_>>()
        });
        let mut said = json!({
            "id": back.id,
            "name": back.name,
            "title": back.title,
            "address_went": went,
        });
        if let (Some(why), Some(said)) = (not_looked, said.as_object_mut()) {
            said.insert("not_looked".to_owned(), json!(why));
        }
        return Ok(format!("{said:#}"));
    }
    Ok(format!(
        "{} ({}) is back, and its apps that were on are on again. Whoever was signed in to an app signs in to it once more. Not back: offers of apps, from it and to it, and letters that waited when it ended. An invitation whose letter did not go out says so, and is sent again. {}",
        back.title,
        back.name,
        who_is_still_in(&back.name, &went)
    ))
}

/// As "hallkeep vouch" says it when it refuses for that.
const fn code_of(why: NoWayBack) -> &'static str {
    match why {
        NoWayBack::OnlyShown => "address_only_shown",
        NoWayBack::SeveralHaveIt => "address_unclear",
    }
}

/// Who is signed in to Hallkeep itself as before, and who is not because their address is somebody else's now.
fn who_is_still_in(organization: &str, went: &Result<Vec<AddressWent>, String>) -> String {
    const STILL: &str = "was signed in to Hallkeep itself still is where that has not run out, and so is a program that acts for them.";
    let went = match went {
        Ok(went) => went,
        // Without the look nobody knows whether it could be given back, so nothing here takes it from anybody.
        Err(why) => {
            return format!(
                "Whether the address of somebody here has become somebody else's since it ended could not be looked up: {why}. Whoever it happened to is signed out, and cannot sign in here by that address. If somebody tells you so, \"hallkeep vouch ADDRESS\" says whose it is now, and changes nothing."
            );
        }
    };
    let (many, whose) = match went.len() {
        0 => return format!("Whoever {STILL}"),
        1 => ("1 person of it".to_owned(), "the address of"),
        many => (format!("{many} people of it"), "the addresses of"),
    };
    let cost = if went.iter().any(|one| one.no_way_back.is_none()) {
        " Where two commands stand below a name, they give it back to them. They cost something: what was begun elsewhere with the address in the meantime is then without it, and whoever is signed in there is signed out. So ask them first."
    } else {
        ""
    };
    let list: String = went
        .iter()
        .map(|one| {
            let way = way_back(organization, one);
            format!("\n  {}, {}{way}", one.name, one.address)
        })
        .collect();
    format!(
        "But for who is named below, whoever {STILL}\n\nSince it ended, somebody else has shown that {whose} {many} is theirs. Most often that is the same person, who signed up or was invited elsewhere meanwhile and began there as somebody new. They cannot sign in here by it.{cost}{list}"
    )
}

/// The commands that give somebody their address back. None where the second would be refused: after the first it
/// would be nobody's.
fn way_back(organization: &str, one: &AddressWent) -> String {
    let why = match one.no_way_back {
        None => {
            let address = plain_or(&one.address, "ADDRESS");
            return format!(
                "\n    hallkeep vouch {address} --take-back\n    hallkeep vouch {address} --organization {organization} --yes"
            );
        }
        Some(NoWayBack::OnlyShown) => {
            "they never gave it themselves, and belong to another organization too"
        }
        Some(NoWayBack::SeveralHaveIt) => {
            "somebody else here has it as well, and nothing tells which of them is meant"
        }
    };
    format!(
        "\n    It cannot be given back to them: {why}. So leave it with whom it counts for now, or it would be nobody's."
    )
}

fn who_loses(others: usize) -> String {
    match others {
        0 => "No other organization has an app of it.".to_owned(),
        1 => "1 other organization would lose the apps that it has from it.".to_owned(),
        _ => format!("{others} other organizations would lose the apps that they have from it."),
    }
}

async fn named(store: &Store, name: &str) -> Result<Mention<OrganizationId>, String> {
    let all = store.organizations().await.map_err(coded)?;
    let one = all.into_iter().find(|one| one.name == name);
    one.ok_or_else(|| {
        format!(
            "There is no organization with the short name {name}, or it has ended already. Nothing was changed. \"hallkeep end-organization\" lists those that have ended. [organization_not_found]"
        )
    })
}

fn shown(ended: &EndedOrganization) -> serde_json::Value {
    json!({
        "id": ended.organization.id,
        "name": ended.organization.name,
        "title": ended.organization.title,
        "ended_at": day(ended.ended_at),
        "kept_until": day(ended.kept_until()),
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// Refusal: whose address went where tells of people elsewhere. Only the command at the machine asks it, and
    /// nothing of the API, the console or a program that acts for somebody.
    #[test]
    fn only_the_command_asks_whose_address_went() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut folders = vec![crates.to_owned()];
        let mut there = Vec::new();
        while let Some(folder) = folders.pop() {
            for path in std::fs::read_dir(folder).unwrap() {
                let path = path.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|kind| kind == "rs")
                    && std::fs::read_to_string(&path)
                        .unwrap()
                        .contains("whose_address_went(")
                {
                    let path = path.strip_prefix(crates).unwrap();
                    there.push(path.display().to_string());
                }
            }
        }
        there.sort_unstable();
        let (asks, answers) = ("hallkeep/src/ending.rs", "store/src/ending.rs");
        assert_eq!(there, [asks, answers, "store/src/ending/tests.rs"]);
    }
}
