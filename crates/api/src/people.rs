//! People as the organization knows them. The id is that of their place in it: another organization
//! that has the same person knows them by another one (ADR 0002).

use axum::http::Method;
use hallkeep_core::{
    GroupId, Member, MemberFilter, MembershipId, Permission, RecoveryUnderWay, Role, Sorted, Thing,
};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{text, wrong};
use crate::leave_dates::LeaveDateShown;
use crate::problem::Problem;
use crate::route::{Answer, Call, Parameter, Route, Takes, a_reference, page_by_name, search};
use crate::rules;
use crate::shown::{ActorShown, RoleShown, Short, SortedList};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/people",
            "list_people",
            "Lists the people of the organization by name.",
            Permission::Read,
            Shape::sorted_list_of::<Person>(),
            list,
        )
        .lists(&[
            Parameter {
                name: "search",
                what: "Only who is called something like this. Every word has to be somewhere in their name or their address, in capitals or not.",
                example: "robin",
                takes: Takes::Text,
            },
            Parameter {
                name: "called",
                what: "Only who has exactly this name, in capitals or not. Several people can have one name.",
                example: "Robin Vega",
                takes: Takes::Text,
            },
            Parameter {
                name: "address",
                what: "Only who has this email address, in capitals or not.",
                example: "robin@example.com",
                takes: Takes::Text,
            },
            Parameter {
                name: "group",
                what: "Only who is in this group. Its id or its short name.",
                example: "staff",
                takes: Takes::Text,
            },
            Parameter {
                name: "role",
                what: "Only who has this role inside Hallkeep, which is more than being a member.",
                example: "owner",
                takes: Takes::OneOf(&["auditor", "helper", "admin", "owner"]),
            },
            Parameter {
                name: "ended",
                what: "Send true to also see those who have left.",
                example: "true",
                takes: Takes::Flag,
            },
        ]),
        Route::inside(
            Method::GET,
            "/people/{person}",
            "get_person",
            "Shows one person, also after they have left.",
            Permission::Read,
            Shape::of::<PersonToShow>(),
            show,
        )
        .tells_version(),
    ]
}

/// A person, as this organization knows them.
#[derive(Serialize, ToSchema)]
pub struct Person {
    /// Of their place in this organization. Everything here that asks for a person takes it.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "Robin Vega")]
    name: String,
    /// Their first name, for apps that take the first and the last name apart. Null when nobody said it:
    /// nothing is taken from the name.
    #[schema(required = true, example = "Robin")]
    given_name: Option<String>,
    /// Their last name, as the first.
    #[schema(required = true, example = "Vega")]
    family_name: Option<String>,
    /// The email address the organization wrote down.
    #[schema(example = "robin@example.com")]
    address: String,
    /// What another system calls them.
    #[schema(required = true, example = "e-1042")]
    external_id: Option<String>,
    /// Goes up with each change of a name or of the address. Send it as `If-Match` with a change that
    /// rests on what you read.
    #[schema(example = 1)]
    version: i64,
    /// Inside Hallkeep. What they are in an app is in the access they were given.
    roles: Vec<RoleShown>,
    groups: Vec<Short>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    joined_at: OffsetDateTime,
    /// When they left. Null while they belong here.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    ended_at: Option<OffsetDateTime>,
    /// The date on which they are to leave. Null for almost everybody.
    #[schema(required = true)]
    leaving: Option<LeaveDateShown>,
    /// When their name and address were taken out of all that the organization keeps, which an owner can ask for
    /// once they have been gone 30 days. Null until then, and again if they come back.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    name_removed_at: Option<OffsetDateTime>,
    /// The last change of the name or the address, and who made it. Null while they are as they were when
    /// the person first joined. For whoever left and came back it says who invited them back. An address says who somebody is only as far as you trust whoever wrote it.
    #[schema(required = true)]
    changed: Option<PersonLastChanged>,
}

/// A person, with what whoever manages them has to know.
#[derive(Serialize, ToSchema)]
pub struct PersonToShow {
    #[serde(flatten)]
    person: Person,
    /// The recovery that somebody here started for them last, for as long as its link works. Null when there
    /// is none, when it was stopped, and for a caller who may not start one.
    #[schema(required = true, example = json!(null))]
    recovery: Option<RecoveryShown>,
}

/// A recovery that is under way. Whether the person got the link or used it is theirs to say.
#[derive(Serialize, ToSchema)]
#[schema(as = RecoveryUnderWay)]
pub struct RecoveryShown {
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    started_at: OffsetDateTime,
    by: ActorShown,
    /// When the link stops working if the letter went out at once. While the mail server is away the letter
    /// waits, for a day at most, and the time counts from then on. Stopping the recovery stops
    /// that too.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T10:30:00Z")]
    until: OffsetDateTime,
}

impl From<RecoveryUnderWay> for RecoveryShown {
    fn from(recovery: RecoveryUnderWay) -> Self {
        Self {
            started_at: recovery.started_at,
            by: recovery.by.into(),
            until: recovery.until,
        }
    }
}

/// When what somebody is called or shown with was changed last, and by whom.
#[derive(Serialize, ToSchema)]
pub struct PersonLastChanged {
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    at: OffsetDateTime,
    by: ActorShown,
}

impl From<Member> for Person {
    fn from(member: Member) -> Self {
        let groups = member.groups.into_iter();
        Self {
            id: member.id.as_uuid(),
            name: member.name,
            given_name: member.given_name,
            family_name: member.family_name,
            address: member.address,
            external_id: member.external_id,
            version: member.version,
            roles: member.roles.into_iter().map(RoleShown::from).collect(),
            groups: groups
                .map(|group| Short::of(group, GroupId::as_uuid))
                .collect(),
            joined_at: member.created_at,
            ended_at: member.ended_at,
            leaving: member.leaving.map(LeaveDateShown::from),
            name_removed_at: member.name_removed_at,
            changed: member.changed.map(|changed| PersonLastChanged {
                at: changed.at,
                by: changed.by.into(),
            }),
        }
    }
}

pub fn listed(people: Sorted<Member>) -> Answer {
    Answer::of(&SortedList::of(people, Person::from))
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page_by_name(&mut query);
    let search = search(&mut query);
    let called = query.may("called", |value| {
        let name = text(value)?;
        if name.contains('\0') {
            return wrong("This is not a name.", "Give one such as Robin Vega.");
        }
        Ok(name.to_owned())
    });
    let address = query.may("address", rules::mail_address);
    let group = query.may("group", |value| a_reference(value, GroupId::from_uuid));
    // Not `member`: whoever has another role is one too, with or without saying so.
    let role = query.may("role", |value| {
        let role = Role::from_name(text(value)?).filter(|role| *role != Role::Member);
        role.map_or_else(
            || {
                wrong(
                    "The list cannot be asked for this role.",
                    "Give auditor, helper, admin or owner.",
                )
            },
            Ok,
        )
    });
    let ended = query.may("ended", |value| match value.as_str() {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => wrong("This is neither true nor false.", "Give true or false."),
    });
    query.done(Some(()))?;
    let group = match group {
        None => None,
        Some(group) => {
            let found = call.storage.group(&call.by, &group).await;
            Some(found.map_err(|error| failed(error).at("group"))?.id)
        }
    };
    let filter = MemberFilter {
        search,
        called,
        address,
        group,
        role,
        ended: ended.unwrap_or(false),
    };
    let people = call.storage.people(&call.by, &filter, &page).await;
    Ok(listed(people.map_err(failed)?))
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let person = call.storage.person(&call.by, id).await.map_err(failed)?;
    let known = call.storage.person_known(&call.by, id, call.now).await;
    let known = known.map_err(failed)?;
    let version = person.version;
    let shown = PersonToShow {
        person: person.into(),
        recovery: known.recovery.map(RecoveryShown::from),
    };
    Ok(Answer::of(&shown).at_version(version))
}
