//! The end of an organization, and the way back from it, for whoever runs Hallkeep (refusal R53).

use hallkeep_core::{Acting, EndedOrganization, Mention, OrganizationId, Organizations};
use hallkeep_store::{MaybeTwoPeople, Store};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::config::DatabaseSetting;
use crate::links::open;

pub(crate) fn coded(error: hallkeep_store::Error) -> String {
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
            "This would end {} ({}). Nothing was changed. Nobody could sign in through it or to an app of it any more. {} What it has is removed for good 30 days later, its audit log included. Its people stay in Hallkeep, with how they sign in and what they have in other organizations. Somebody who belongs only to this one can begin elsewhere as somebody new in those 30 days, when they sign up or accept an invitation with the same address and are not signed in to Hallkeep at that moment. They are then here as two people, and that address leads to the new one. Accounts that Hallkeep made for them in apps stay open there. Take out first what you want to keep: \"hallkeep export\" writes how it is set up, and an auditor of it can download its audit log. Then say --yes. [not_sure]",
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
    let two = store.who_may_be_two_people(back.id, one.ended_at).await;
    let two = two.map_err(coded);
    if json {
        let (two, not_looked) = match &two {
            Ok(two) => (Some(two), None),
            Err(why) => (None, Some(why)),
        };
        let two = two.map(|all| {
            let all = all.iter();
            let all = all.map(|one| json!({ "name": one.name, "addresses": one.addresses }));
            all.collect::<Vec<_>>()
        });
        let mut said = json!({
            "id": back.id,
            "name": back.name,
            "title": back.title,
            "maybe_two_people": two,
        });
        if let (Some(why), Some(said)) = (not_looked, said.as_object_mut()) {
            said.insert("not_looked".to_owned(), json!(why));
        }
        return Ok(format!("{said:#}"));
    }
    Ok(format!(
        "{} ({}) is back, and its apps that were on are on again. Whoever was signed in to an app signs in to it once more. Whoever was signed in to Hallkeep itself still is where that has not run out, and so is a program that acts for them.{} Not back: offers of apps, from it and to it, and letters that waited when it ended. An invitation whose letter did not go out says so, and is sent again.{}",
        back.title,
        back.name,
        if two.as_ref().is_ok_and(Vec::is_empty) {
            ""
        } else {
            " Only somebody who began anew elsewhere meanwhile may be signed out."
        },
        about_two_people(&two)
    ))
}

/// Who may be here and elsewhere as two people. It names no command that moves an address, for nobody: whether the
/// one here ever read the mail there is not known, and whoever runs what is printed would hand it to them.
fn about_two_people(two: &Result<Vec<MaybeTwoPeople>, String>) -> String {
    let two = match two {
        Ok(two) => two,
        Err(why) => {
            return format!(
                "\n\nWhether somebody here began anew elsewhere since it ended could not be looked up: {why}. If somebody tells you that they do not get in any more, Hallkeep's README says what to do, under \"Somebody who is here as two people\"."
            );
        }
    };
    let (many, they) = match two.len() {
        0 => return String::new(),
        1 => ("1 person here has".to_owned(), "that person"),
        many => (format!("{many} people here have"), "they"),
    };
    let list: String = two
        .iter()
        .map(|one| format!("\n  {}: {}", one.name, one.addresses.join(", ")))
        .collect();
    format!(
        "\n\n{many} an address, and somebody else has shown since it ended that they read the mail there. Hallkeep does not know whether {they} ever did. Whoever is both is here as two people now. To find out, ask both. Write to the address itself, and ask whoever reads there. Ask the person here by another way than that address: through an admin here who knows them, or by a call. Each gains something by a yes, so neither is enough alone. If one says no or cannot be reached, change nothing. If both say that they are one person, go on as Hallkeep's README says, under \"Somebody who is here as two people\".{list}"
    )
}

fn who_loses(others: usize) -> String {
    match others {
        0 => "No other organization has an app of it.".to_owned(),
        1 => "1 other organization would lose the apps that it has from it.".to_owned(),
        _ => format!("{others} other organizations would lose the apps that they have from it."),
    }
}

pub(crate) async fn named(store: &Store, name: &str) -> Result<Mention<OrganizationId>, String> {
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

    /// Refusal: who may be two people tells of people elsewhere. Only the command at the machine asks it, and
    /// nothing of the API, the console or a program that acts for somebody.
    #[test]
    fn only_the_command_asks_who_may_be_two_people() {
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
                        .contains("who_may_be_two_people(")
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
