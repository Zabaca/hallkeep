//! What whoever runs Hallkeep says after the database was restored from a backup (ticket 53, refusal R76). The guide is
//! `docs/backups.md`.

use hallkeep_store::{CameBack, Connected, Restored, ToLookAt};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::config::DatabaseSetting;
use crate::ending::coded;
use crate::links::open;

/// Where the guide is that says how to look at each.
const GUIDE: &str = "docs/backups.md";

pub async fn say(database: &DatabaseSetting, is_sure: bool, json: bool) -> Result<String, String> {
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let now = OffsetDateTime::now_utc();
    let said = open(&url).await?.restored(is_sure, now).await;
    match said.map_err(coded)? {
        Restored::InUse(others) => Err(format!(
            "Hallkeep may still be running on this database, so this cannot end everything. Nothing was changed. These are connected and could change it, or hold what this needs:{}\nA role of Hallkeep's is a copy of it that still runs, or a connection pooler that keeps its connections: stop it. Anything else that is not yours to stop can be ended in \"psql\" as a superuser, with pg_terminate_backend. Who can only read, such as a monitor, is in the way only while it reads. Then run this again. [database_in_use]",
            others.iter().map(connected).collect::<String>()
        )),
        Restored::NotSetUp => Err(
            "There is no organization in this database, so nobody can have been let in and nothing has to end. Nothing was changed. Look whether this is the database that you restored. [not_set_up]"
                .to_owned(),
        ),
        Restored::Before(at) if json => Ok(format!(
            "{:#}",
            json!({ "ended_now": false, "said_before_at": when(at) })
        )),
        Restored::Before(at) => Ok(format!(
            "This was said already, {}, and nothing has come to life since. Nothing was changed.",
            when(at)
        )),
        Restored::Would(found) => Err(format!(
            "This would end what the backup brought back. Nothing was changed.\n\n{}\n\nIf this is the database that you restored, say --yes. [not_sure]",
            told(&found, now, "Would end")
        )),
        Restored::Now(found) if json => Ok(format!("{:#}", shown(&found, now))),
        Restored::Now(found) => Ok(format!(
            "{}\n\nGo on as {GUIDE} says, under \"After a restore\".",
            told(&found, now, "Ended")
        )),
    }
}

/// One line for each.
pub(crate) fn connected(one: &Connected) -> String {
    let program = match one.program.as_str() {
        "" => "a program without a name",
        name => name,
    };
    let from = one.came_from.as_deref();
    format!(
        "\n  {program}, as the role {}, from {}, since {}, connections: {}",
        one.role,
        from.unwrap_or("where Postgres does not say"),
        one.since
            .map_or_else(|| "a time that Postgres does not say".to_owned(), when),
        one.connections
    )
}

fn when(at: OffsetDateTime) -> String {
    let at = at.replace_nanosecond(0).unwrap_or(at);
    at.format(&Rfc3339).unwrap_or_default()
}

/// Everything that ended, by what it is called in an answer for programs and for people.
fn counts(found: &CameBack) -> [(&'static str, &'static str, u64); 10] {
    [
        ("sessions", "sessions of people in Hallkeep", found.sessions),
        (
            "sign_ins",
            "sign-ins to apps, with their codes and refresh tokens",
            found.sign_ins,
        ),
        (
            "steps",
            "sign-ins under way, and codes and links sent by mail",
            found.steps,
        ),
        (
            "recovery_codes",
            "recovery codes: whoever needs some makes new ones",
            found.recovery_codes,
        ),
        ("keys", "keys of agents: each needs a new one", found.keys),
        (
            "invitations",
            "open invitations: send again those that are still wanted",
            found.invitations,
        ),
        (
            "approvals",
            "approvals that waited: the agent asks anew",
            found.approvals,
        ),
        (
            "plans",
            "plans and previews that were not applied",
            found.plans,
        ),
        (
            "jobs",
            "letters, and work in the accounts of apps, that waited",
            found.jobs,
        ),
        (
            "signing_keys",
            "signing keys of Hallkeep: it makes a new one as it starts, and an app that keeps the old one has to be started again",
            found.signing_keys,
        ),
    ]
}

fn told(found: &CameBack, now: OffsetDateTime, ended: &str) -> String {
    let mut said = match found.known_until {
        Some(at) => format!(
            "The newest thing that this backup knows of is from {}. It can have been made later than that. What happened after it was made is lost, and Hallkeep cannot know what it was.",
            when(at)
        ),
        None => "This backup does not say from when it is. What happened after it was made is lost, and Hallkeep cannot know what it was.".to_owned(),
    };
    said.push_str(&format!("\n\n{ended}:"));
    for (_, what, many) in counts(found) {
        said.push_str(&format!("\n  {many:>6}  {what}"));
    }
    said.push_str(
        "\n\nNot ended, because only you can know. Each of these is again as it was in the backup:\
        \n  - whoever has left since is a member again, with their roles and apps\
        \n  - a role, a group or an app that was taken away since is given again\
        \n  - a passkey, a second step or a password that was removed or changed since works again\
        \n  - sign-in rules, apps, outside logins, and the secrets and certificates that were replaced since are the old ones\
        \n  - a name or an address that was removed since is there again",
    );
    for one in &found.organizations {
        said.push_str(&about(one));
    }
    for one in &found.ended {
        let (name, until) = (&one.organization.name, one.kept_until());
        said.push_str(&format!(
            "\n\n{} ({name}) has ended in this backup.",
            one.organization.title
        ));
        said.push_str(&if until <= now {
            format!(
                " Its 30 days were over {}, so Hallkeep removes all that it had as soon as it serves. If it was brought back since, do not start Hallkeep yet: {GUIDE} says what to do first.",
                when(until)
            )
        } else {
            format!(
                " If it was brought back since, \"hallkeep end-organization {name} --take-back\" does so again, until {}.",
                when(until)
            )
        });
    }
    said
}

fn about(one: &ToLookAt) -> String {
    let mut said = format!(
        "\n\n{} ({}), members in this backup: {}.",
        one.organization.title, one.organization.name, one.members
    );
    if one.due_to_leave > 0 {
        said.push_str(&format!(
            "\n  {} of them had a date of leaving that has come: their access ends as soon as Hallkeep serves. If a date was moved since, an admin brings that person back.",
            one.due_to_leave
        ));
    }
    if !one.agents.is_empty() {
        said.push_str(&format!(
            "\n  Agents without a key now: {}.",
            one.agents.join(", ")
        ));
    }
    if !one.accounts_held.is_empty() {
        said.push_str(&format!(
            "\n  Accounts in these apps are left alone until somebody has looked at what Hallkeep would change there, and agreed: {}.",
            one.accounts_held.join(", ")
        ));
    }
    if let Some((certificate, since)) = &one.saml_certificate {
        said.push_str(&format!(
            "\n  Apps with SAML have to trust the certificate with the SHA-256 fingerprint {certificate}, which signs since {}. If it was replaced since, they let nobody in, or trust a key that was given up: make a new one.",
            when(*since)
        ));
    }
    if !one.saml_apps.is_empty() {
        said.push_str(&format!(
            "\n  Apps with SAML know each person by a name or an address, and Hallkeep has forgotten which it told them since: {}. Before a name or an address goes to somebody else, look in the app whose account it is, or they get into that.",
            one.saml_apps.join(", ")
        ));
    }
    if !one.outside_logins.is_empty() {
        said.push_str(&format!(
            "\n  Outside logins that are on: {}.",
            one.outside_logins.join(", ")
        ));
    }
    said
}

fn shown(found: &CameBack, now: OffsetDateTime) -> Value {
    let ended = counts(found).map(|(name, _, many)| (name.to_owned(), json!(many)));
    let ended: serde_json::Map<_, _> = ended.into_iter().collect();
    let organizations = found.organizations.iter().map(|one| {
        let certificate = one.saml_certificate.as_ref();
        json!({
            "id": one.organization.id,
            "name": one.organization.name,
            "members": one.members,
            "due_to_leave": one.due_to_leave,
            "agents_without_a_key": one.agents,
            "accounts_left_alone": one.accounts_held,
            "saml_certificate": certificate.map(|(sha256, since)| json!({ "sha256": sha256, "since": when(*since) })),
            "outside_logins": one.outside_logins,
            "saml_apps": one.saml_apps,
        })
    });
    let over = found.ended.iter().map(|one| {
        json!({
            "id": one.organization.id,
            "name": one.organization.name,
            "ended_at": when(one.ended_at),
            "kept_until": when(one.kept_until()),
            "removed_at_the_start": one.kept_until() <= now,
        })
    });
    json!({
        "ended_now": true,
        "known_until": found.known_until.map(when),
        "ended": ended,
        "organizations": organizations.collect::<Vec<_>>(),
        "ended_organizations": over.collect::<Vec<_>>(),
    })
}
