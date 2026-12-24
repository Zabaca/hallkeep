//! The audit log: who did what, and when.

use axum::http::Method;
use hallkeep_core::{
    AppId, Entry, EntryFilter, EntryId, Event, GroupId, Holder, MembershipId, Named, Permission,
    Proven, SecondStep, SignInRefusal, SignedInBy,
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Read, text, wrong};
use crate::problem::Problem;
use crate::route::{Answer, Call, Parameter, Route, an_id, page};
use crate::shown::List;

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/audit-log",
            "list_audit_log",
            "Lists what happened in the organization and who did it, the newest first.",
            Permission::ReadAuditLog,
            Shape::list_of::<EntryShown>(),
            list,
        )
        .more("That an app was opened means that a sign-in to it was allowed and handed out. Whether the app then took it, Hallkeep cannot see.")
        .lists(&[
            Parameter {
                name: "kind",
                what: "Only this kind of entry.",
                example: "access_given",
            },
            Parameter {
                name: "actor",
                what: "Only what this person or agent did. Their id.",
                example: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
            },
            Parameter {
                name: "about",
                what: "Only what names this app, group, person, agent or key. Its id.",
                example: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
            },
            Parameter {
                name: "from",
                what: "Only from this time on.",
                example: "2027-01-10T00:00:00Z",
            },
            Parameter {
                name: "until",
                what: "Only before this time.",
                example: "2027-01-11T00:00:00Z",
            },
        ]),
    ]
}

/// Something that happened.
#[derive(Serialize, ToSchema)]
#[schema(as = AuditEntry, example = json!({
    "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
    "at": "2027-01-10T09:30:00Z",
    "kind": "app_added",
    "actor": {
        "kind": "agent",
        "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f",
        "name": "deploy-agent"
    },
    "sentence": "deploy-agent added the app Grafana.",
    "details": { "app": { "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d60", "name": "Grafana" } },
    "reference": null
}))]
pub struct EntryShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    at: OffsetDateTime,
    /// The kind never changes its name, so programs can decide by it.
    #[schema(example = "app_added")]
    kind: String,
    actor: ActorShown,
    /// What happened, for people to read. The words can change.
    #[schema(example = "deploy-agent added the app Grafana.")]
    sentence: String,
    /// What was named, with the names of that time.
    #[schema(value_type = Object)]
    details: Value,
    /// What a person was shown to quote, when something went wrong for them.
    #[schema(example = json!(null))]
    reference: Option<String>,
}

/// Who did it.
#[derive(Serialize, ToSchema)]
#[schema(as = Actor)]
pub struct ActorShown {
    /// `person`, `agent`, `operator` for whoever runs Hallkeep, at the machine itself, or `system`
    /// for Hallkeep on its own.
    #[schema(example = "agent")]
    kind: String,
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Option<Uuid>,
    /// What they were called then.
    #[schema(example = "deploy-agent")]
    name: Option<String>,
}

impl From<Entry> for EntryShown {
    fn from(entry: Entry) -> Self {
        let details = serde_json::from_str(&entry.details).unwrap_or_else(|_| json!({}));
        let who = match (entry.actor.name.as_deref(), entry.actor.kind.as_str()) {
            (Some(name), _) => name,
            (None, "operator") => "Whoever runs Hallkeep",
            (None, "system") => "Hallkeep",
            (None, "agent") => "An agent",
            (None, _) => "Someone",
        };
        Self {
            sentence: sentence(who, &entry.kind, &details),
            id: entry.id.as_uuid(),
            at: entry.at,
            kind: entry.kind,
            actor: ActorShown {
                kind: entry.actor.kind,
                id: entry.actor.id,
                name: entry.actor.name,
            },
            details,
            reference: entry.reference,
        }
    }
}

fn sentence(who: &str, kind: &str, details: &Value) -> String {
    let mut event = details.as_object().cloned().unwrap_or_else(Map::new);
    event.insert("kind".to_owned(), kind.into());
    match serde_json::from_value(Value::Object(event)) {
        Ok(event) => format!("{who} {}.", did(&event)),
        // Written by a later version, before a way back to this one.
        Err(_) => format!("{who}: {}.", kind.replace('_', " ")),
    }
}

fn holder(holder: &Holder<Named<MembershipId>, Named<GroupId>>) -> String {
    match holder {
        Holder::Person(person) => person.name.clone(),
        Holder::Group(group) => format!("the group {}", group.name),
    }
}

/// What someone did, after their name.
fn did(event: &Event) -> String {
    let app = |app: &Named<AppId>| format!("the app {}", app.name);
    match event {
        Event::SessionStarted { by } => format!("signed in with {}", way(*by)),
        Event::SessionSteppedUp { with } => format!(
            "also proved who they are with {}",
            match with {
                Proven::SignIn(by) => way(*by),
                Proven::SecondStep(SecondStep::Totp) => "a code from their phone",
                Proven::SecondStep(SecondStep::RecoveryCode) => "a recovery code",
            }
        ),
        Event::SessionEnded => "signed out".to_owned(),
        Event::SignInRefused { why } => format!(
            "was not signed in: {}",
            match why {
                SignInRefusal::PasskeyUnknown => "the passkey is not known",
                SignInRefusal::PasskeyFailed => "the passkey's answer was wrong",
                SignInRefusal::PersonDisabled => "their sign-in is turned off",
            }
        ),
        Event::PasskeyAdded => "added a passkey".to_owned(),
        Event::AppOpened { app: one, .. } => format!("was signed in to {}", app(one)),
        Event::AppRequestRefused { app: one, why, .. } => {
            let of = one
                .as_ref()
                .map_or("an app that is not known".to_owned(), app);
            let why = json!(why);
            let why = why.as_str().unwrap_or_default().replace('_', " ");
            format!("sent a wrong request for {of} ({why})")
        }
        Event::AppRefused { app: one, reason } => format!(
            "was not let in to {} ({})",
            app(one),
            reason.code().replace('_', " ")
        ),
        Event::OrganizationMade { organization } => {
            format!("made the organization {}", organization.name)
        }
        Event::RecoveryLinkMade { owner } => {
            format!("made a link for {} to add a new passkey", owner.name)
        }
        Event::RoleGiven { to, role } => format!("gave {} the role {}", to.name, role.as_str()),
        Event::RoleTaken { from, role } => {
            format!("took the role {} from {}", role.as_str(), from.name)
        }
        Event::MembershipEnded { member, .. } => {
            format!("ended the membership of {}", member.name)
        }
        Event::GroupAdded { group } => format!("added the group {}", group.name),
        Event::GroupRemoved { group } => {
            format!("removed the group {} and the access it had", group.name)
        }
        Event::GroupMemberAdded { group, member } => {
            format!("put {} in the group {}", member.name, group.name)
        }
        Event::GroupMemberRemoved { group, member } => {
            format!("took {} out of the group {}", member.name, group.name)
        }
        Event::AppAdded { app: one } => format!("added {}", app(one)),
        Event::AppChanged { app: one, changes } => {
            let fields: Vec<_> = changes.iter().map(|one| one.field.as_str()).collect();
            format!("changed {} of {}", fields.join(", "), app(one))
        }
        Event::AppRemoved { app: one } => format!("removed {} and all access to it", app(one)),
        Event::AppSecretMade { app: one } => {
            format!(
                "made a new secret for {}, in place of the one before",
                app(one)
            )
        }
        Event::AccessGiven { app: one, to } => {
            format!("gave {} access to {}", holder(to), app(one))
        }
        Event::AccessTaken { app: one, from } => {
            format!("took access to {} from {}", app(one), holder(from))
        }
        Event::AgentAdded { agent, role } => {
            format!(
                "added the agent {} with the role {}",
                agent.name,
                role.as_str()
            )
        }
        Event::KeyMade { agent, .. } => format!("made a key for the agent {}", agent.name),
        Event::KeyEnded { agent, .. } => format!("ended a key of the agent {}", agent.name),
        Event::RingKeyAdded => "began to use a new ring key".to_owned(),
        Event::SigningKeyAdded { .. } => "added a signing key".to_owned(),
        Event::SigningKeyActivated { .. } => "began to sign with another signing key".to_owned(),
        Event::SigningKeyRetired { .. } => "stopped signing with a signing key".to_owned(),
        Event::SigningKeyRemoved { .. } => "removed a signing key".to_owned(),
    }
}

fn way(by: SignedInBy) -> &'static str {
    match by {
        SignedInBy::Passkey => "a passkey",
        SignedInBy::Password => "a password",
        SignedInBy::EmailCode => "a code from an email",
        SignedInBy::OutsideLogin(_) => "an outside login",
    }
}

/// One of the kinds there are.
fn kind(value: &Value) -> Read<String> {
    let sent = text(value)?;
    if Event::KINDS.contains(&sent) {
        return Ok(sent.to_owned());
    }
    wrong(
        "There is no such kind of entry.",
        format!("Give one of: {}.", Event::KINDS.join(", ")),
    )
}

fn moment(value: &Value) -> Read<OffsetDateTime> {
    // A plus that is not written %2B arrives as a space.
    let sent = text(value)?.replace(' ', "+");
    OffsetDateTime::parse(&sent, &Rfc3339).or_else(|_| {
        wrong(
            "This is not a time with its date and time zone.",
            "Give one such as 2027-01-10T09:30:00Z.",
        )
    })
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    const WHO: &str = "the list it is in, or from \"actor\" and \"details\" of an entry";
    let mut query = std::mem::take(&mut call.query);
    let page = page(&mut query, EntryId::from_uuid);
    let filter = EntryFilter {
        kind: query.may("kind", kind),
        actor: query.may("actor", |value| an_id(value, |id| id, WHO)),
        about: query.may("about", |value| an_id(value, |id| id, WHO)),
        from: query.may("from", moment),
        until: query.may("until", moment),
    };
    if let (Some(from), Some(until)) = (filter.from, filter.until)
        && from >= until
    {
        query.fault(
            "until",
            "This is not after \"from\", so nothing could be between them.",
            "Give a later time here, or an earlier one there.",
        );
    }
    query.done(Some(()))?;
    let entries = call.storage.entries(&call.by, &filter, page).await;
    let entries = entries.map_err(failed)?;
    let entries = List::of(entries, |one| one.id.as_uuid(), EntryShown::from);
    Ok(Answer::of(&entries))
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{Change, RequestFault};

    use super::*;

    #[test]
    fn an_entry_is_told_in_a_sentence() {
        let app = Named {
            id: AppId::new(),
            name: "Wiki".to_owned(),
        };
        let group = Named {
            id: GroupId::new(),
            name: "Staff".to_owned(),
        };
        let change = |field: &str| Change {
            field: field.to_owned(),
            from: "a".to_owned(),
            to: "b".to_owned(),
        };
        let refused = |app| Event::AppRequestRefused {
            app,
            why: RequestFault::CodeUsed,
            sent: None,
            allowed: Vec::new(),
        };
        for (event, said) in [
            (
                Event::AccessGiven {
                    app: app.clone(),
                    to: Holder::Group(group),
                },
                "ops gave the group Staff access to the app Wiki.",
            ),
            (
                refused(Some(app.clone())),
                "ops sent a wrong request for the app Wiki (code used).",
            ),
            (
                refused(None),
                "ops sent a wrong request for an app that is not known (code used).",
            ),
            (
                Event::AppChanged {
                    app,
                    changes: vec![change("name"), change("enabled")],
                },
                "ops changed name, enabled of the app Wiki.",
            ),
        ] {
            let Value::Object(mut details) = serde_json::to_value(&event).unwrap() else {
                panic!("an event is an object");
            };
            let kind = details.remove("kind").unwrap();
            let kind = kind.as_str().unwrap();
            assert_eq!(sentence("ops", kind, &Value::Object(details)), said);
        }
        assert_eq!(sentence("ops", "moon_seen", &json!({})), "ops: moon seen.");
        assert_eq!(sentence("ops", "app_added", &json!([1])), "ops: app added.");
    }

    #[test]
    fn a_time_can_be_written_with_its_zone() {
        let read = |sent: &str| moment(&json!(sent)).is_ok();
        assert!(read("2027-01-10T09:30:00Z"));
        assert!(read("2027-01-10T09:30:00+01:00"));
        assert!(read("2027-01-10T09:30:00 01:00"));
        for bad in ["", "yesterday", "2027-01-10", "2027-01-10T09:30:00"] {
            assert!(!read(bad), "{bad}");
        }
    }
}
