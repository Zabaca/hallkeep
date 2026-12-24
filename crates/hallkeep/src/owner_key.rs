//! `hallkeep key create --owner`: the first key, which only whoever is at the machine can make. Every
//! other key is made with one that is there, over the API.

use hallkeep_cli::KeyToCreate;
use hallkeep_core::{Acting, Failure, Management, Mention, NewKey, OrganizationId, Role};
use hallkeep_keys::{RandomToken, TokenKind};
use serde_json::json;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use crate::config::DatabaseSetting;
use crate::links::open;

/// What the agent is called when nobody says.
const USUAL_NAME: &str = "owner";
const LONGEST_DAYS: u16 = 365;

pub async fn create(new: &KeyToCreate<DatabaseSetting>, json: bool) -> Result<String, String> {
    let url = new.machine.alone().map_err(|faults| faults.to_string())?;
    if !(1..=LONGEST_DAYS).contains(&new.days) {
        return Err(format!(
            "--days has to be from 1 to {LONGEST_DAYS}. [value_wrong]"
        ));
    }
    let agent = new.agent.as_deref().unwrap_or(USUAL_NAME);
    let store = open(&url).await?;
    let coded = |error: hallkeep_store::Error| format!("{error} [{}]", error.code());
    let all = store.organizations().await.map_err(coded)?;
    let organization = the_one(&all, new.organization.as_deref())?;

    let secret =
        RandomToken::new(TokenKind::Key).map_err(|error| format!("{error} [{}]", error.code()))?;
    let now = OffsetDateTime::now_utc();
    let key = NewKey {
        agent: agent.to_owned(),
        role: Some(Role::Owner),
        expires_at: now + Duration::days(new.days.into()),
        hash: *secret.hash().as_bytes(),
    };
    let by = Acting::operator(organization.id);
    let made = store.add_key(&by, &key, None, now).await;
    let made = made.map_err(|error| match Failure::from(error.clone()) {
        Failure::AgentHasRole(role) => format!(
            "There is an agent called {agent} in {}, and its role is {}. Give another name: \"hallkeep key create NAME --owner\". [agent_has_another_role]",
            organization.name,
            role.as_str()
        ),
        Failure::Invalid(_) => "The agent's name has to be 1 to 63 small letters, digits and hyphens, with no hyphen at either end. [value_wrong]".to_owned(),
        _ => coded(error),
    })?;
    let made = made.into_inner();
    let until = made.expires_at.format(&Rfc3339).unwrap_or_default();
    if json {
        let made = json!({
            "id": made.id,
            "agent": made.agent,
            "role": made.role,
            "organization": { "id": organization.id, "name": organization.name, "title": organization.title },
            "expires_at": until,
            "secret": secret.expose(),
        });
        return Ok(format!("{made:#}"));
    }
    Ok(format!(
        "A key for the agent {agent}, which may do everything in {title} until {day}.

  {secret}

It is never shown again. The audit log says that it was made at the machine.

Set HALLKEEP_KEY to it and HALLKEEP_SERVER to the server's address, and \"hallkeep whoami\" tries them.
An agent that needs less gets a key of its own with \"hallkeep key create NAME --role admin\".",
        title = organization.title,
        day = until.get(..10).unwrap_or(&until),
        secret = secret.expose(),
    ))
}

fn the_one<'a>(
    all: &'a [Mention<OrganizationId>],
    named: Option<&str>,
) -> Result<&'a Mention<OrganizationId>, String> {
    let found = match (named, all) {
        (_, []) => {
            return Err("Hallkeep has not been set up, so there is no organization to make a key for. Make a link to set it up with: \"hallkeep setup-link\". [not_set_up]".to_owned());
        }
        (None, [one]) => Some(one),
        (None, _) => None,
        (Some(named), all) => all.iter().find(|one| one.name == named),
    };
    found.ok_or_else(|| {
        let names: Vec<_> = all.iter().map(|one| one.name.as_str()).collect();
        format!(
            "Say for which organization with --organization and one of these: {}. No key was made. [organization_unclear]",
            names.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_made_only_for_an_organization_that_is_clear() {
        let one = |name: &str| Mention {
            id: OrganizationId::new(),
            name: name.to_owned(),
            title: name.to_uppercase(),
        };
        let (single, several) = ([one("a")], [one("a"), one("b")]);
        let found = |all, named| the_one(all, named).map(|one| one.name.clone());
        assert_eq!(found(&single, None), Ok("a".to_owned()));
        assert_eq!(found(&single, Some("a")), Ok("a".to_owned()));
        assert_eq!(found(&several, Some("b")), Ok("b".to_owned()));
        for (all, named, code) in [
            (&[][..], None, "[not_set_up]"),
            (&[], Some("a"), "[not_set_up]"),
            (&single, Some("b"), "[organization_unclear]"),
            (&several, None, "[organization_unclear]"),
        ] {
            assert!(found(all, named).unwrap_err().ends_with(code));
        }
    }
}
