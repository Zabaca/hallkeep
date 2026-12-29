//! Whoever a move from another login server brought and who has not come yet, and a letter to several of them
//! (ticket 36d-3).

use std::collections::BTreeSet;

use axum::http::Method;
use hallkeep_core::{
    LETTERS_AT_ONCE, MembershipId, NotCome, Permission, StartedBy, Through, has_role_inside,
};
use hallkeep_keys::recovery_started;
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{each, wrong};
use crate::people::{Person, RecoveryShown};
use crate::problem::{Code, Problem};
use crate::recovery::needs_mail_server;
use crate::route::{Answer, Call, Parameter, Route, Takes, an_id, page_by_name, search};
use crate::shown::SortedList;

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/not-come",
            "list_not_come",
            "Lists by name whoever a move from another login server brought and who has not come yet.",
            Permission::Read,
            Shape::sorted_list_of::<PersonNotCome>(),
            list,
        )
        .more("Whoever has signed in anywhere since they were brought is not among them, and neither is whoever has left.")
        .lists(&[Parameter {
            name: "search",
            what: "Only who is called something like this. Every word has to be somewhere in their name or their address, in capitals or not.",
            example: "robin",
            takes: Takes::Text,
        }, Parameter {
            name: "needs_letter",
            what: "Send true for only those who get in by a letter alone, and false for only those whose password still counts.",
            example: "true",
            takes: Takes::Flag,
        }]),
        Route::inside(
            Method::GET,
            "/not-come/counts",
            "count_not_come",
            "Says how many were brought and have not come yet, and by when they have to.",
            Permission::Read,
            Shape::of::<NotComeCounts>(),
            counts,
        ),
        Route::inside(
            Method::POST,
            "/not-come/letters",
            "write_to_not_come",
            "Sends several of those who have not come yet a letter each, with a link by which they choose how to sign in.",
            Permission::StartRecovery,
            Shape::of::<LettersWritten>(),
            write,
        )
        .takes::<WhomToWrite>()
        .for_people()
        .more("Each link works once, for seven days, and goes to the person's own address. Nobody else sees it. Whoever sends it says that these are people whom the organization knows, as when a recovery is started for one. Whoever came, left or was given a role inside Hallkeep in the meantime gets none, and the answer names each who got none, with why. The letters count toward those that the organization can send within a day: when there is no room for all, the first ones in the list get theirs. No agent can do this, whatever its role. It takes the mail server of whoever runs Hallkeep."),
    ]
}

/// Somebody who was brought and has not come yet.
#[derive(Serialize, ToSchema)]
pub struct PersonNotCome {
    #[serde(flatten)]
    person: Person,
    /// Until when they can come with the password that they had there. Null when they need a letter.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-04-10T09:30:00Z")]
    password_until: Option<OffsetDateTime>,
    /// The letter that somebody here sent them last, for as long as its link works. Null when there is none, when it
    /// was stopped, and for a caller who may not send one.
    #[schema(required = true, example = json!(null))]
    recovery: Option<RecoveryShown>,
    /// Whether they can be among those who are sent a letter at once. Whoever has a role inside Hallkeep cannot.
    #[schema(example = true)]
    can_be_written_to: bool,
}

impl From<NotCome> for PersonNotCome {
    fn from(one: NotCome) -> Self {
        Self {
            can_be_written_to: !has_role_inside(&one.member.roles),
            person: one.member.into(),
            password_until: one.password_until,
            recovery: one.recovery.map(RecoveryShown::from),
        }
    }
}

/// How many have not come yet.
#[derive(Serialize, ToSchema)]
pub struct NotComeCounts {
    #[schema(example = 12)]
    people: u64,
    /// Of them, how many get in by a letter alone.
    #[schema(example = 3)]
    need_letter: u64,
    /// When the first password ends that came with one of them. Null when there is none.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-04-10T09:30:00Z")]
    first_password_ends_at: Option<OffsetDateTime>,
    /// Whether it is time to look at it: the first password ends within 30 days, or somebody has needed a letter for 60.
    #[schema(example = true)]
    is_due: bool,
    /// Null for a caller who may not send one.
    #[schema(required = true)]
    letters: Option<LettersToday>,
    /// Owners whose password does not end though nobody has used it, because no other owner counts as able to get in.
    /// It ends once another owner has signed in, or has said that their address is theirs. Null for everybody but an owner.
    #[schema(required = true, example = json!(null))]
    owners_who_wait: Option<Vec<OwnerNotCome>>,
}

/// How many letters can go out within this day.
#[derive(Serialize, ToSchema)]
pub struct LettersToday {
    /// How many more, invitations and recoveries together.
    #[schema(example = 180)]
    left: u64,
    /// The most there are in a day. Whoever runs Hallkeep sets it.
    #[schema(example = 200)]
    most: u64,
    /// How many people can be written to at once.
    #[schema(example = 100)]
    at_once: usize,
}

/// An owner who was brought and has not come yet.
#[derive(Serialize, ToSchema)]
pub struct OwnerNotCome {
    #[schema(example = "Robin Vega")]
    name: String,
    #[schema(example = "robin@example.com")]
    address: String,
}

/// Whom to write to.
#[derive(ToSchema)]
#[schema(example = json!({ "people": ["0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"] }))]
#[allow(dead_code, reason = "it describes what `write` reads")]
pub struct WhomToWrite {
    /// Their ids, from the list of those who have not come yet. Whoever is named twice gets one letter.
    #[schema(min_items = 1, max_items = 100)]
    people: Vec<Uuid>,
}

/// What came of it.
#[derive(Serialize, ToSchema)]
pub struct LettersWritten {
    /// Whom a letter goes to.
    sent: Vec<WrittenTo>,
    not_sent: Vec<NotWrittenTo>,
}

#[derive(Serialize, ToSchema)]
pub struct WrittenTo {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "Robin Vega")]
    name: String,
}

/// Somebody who gets no letter.
#[derive(Serialize, ToSchema)]
pub struct NotWrittenTo {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    /// Null when nobody here has this id.
    #[schema(required = true, example = "Robin Vega")]
    name: Option<String>,
    /// One of `person_not_found`, `has_left`, `has_come`, `not_brought`, `has_role`, `letter_on_its_way`,
    /// `too_many_to_them` and `too_many_today`. None of them ever changes.
    #[schema(value_type = String, example = "has_come")]
    code: &'static str,
    /// The same in words, with what to do.
    #[schema(value_type = String, example = "They have signed in since, so they need no letter.")]
    why: &'static str,
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page_by_name(&mut query);
    let search = search(&mut query);
    let needs_letter = query.may("needs_letter", |value| match value.as_str() {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => wrong("This is neither true nor false.", "Give true or false."),
    });
    query.done(Some(()))?;
    let found = call
        .storage
        .not_come(&call.by, search.as_ref(), needs_letter, &page, call.now)
        .await;
    let found = found.map_err(failed)?;
    Ok(Answer::of(&SortedList::of(found, PersonNotCome::from)))
}

async fn counts<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let counts = call.storage.not_come_counts(&call.by, call.now).await;
    let counts = counts.map_err(failed)?;
    let is_due = counts.is_due(call.now);
    let owner = |one: hallkeep_core::OwnerWaits| OwnerNotCome {
        name: one.name,
        address: one.address,
    };
    Ok(Answer::of(&NotComeCounts {
        people: counts.people,
        need_letter: counts.need_letter,
        first_password_ends_at: counts.first_password_ends_at,
        is_due,
        letters: counts.letters.map(|letters| LettersToday {
            left: letters.left,
            most: letters.most,
            at_once: LETTERS_AT_ONCE,
        }),
        owners_who_wait: counts
            .owners
            .map(|owners| owners.into_iter().map(owner).collect()),
    }))
}

async fn write<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let people = body.need(
        "people",
        "[\"0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e\"]",
        |value| {
            let fewer = "Send fewer at once, and the rest after that.";
            let people = each(value, LETTERS_AT_ONCE, fewer, |one| {
                an_id(
                    one,
                    MembershipId::from_uuid,
                    "the list of those who have not come yet",
                )
            })?;
            if people.is_empty() {
                return wrong("This names nobody.", "Name at least one person.");
            }
            Ok(people)
        },
    );
    let people = body.done(people)?;
    let Through::Session { .. } = call.by.through() else {
        return Err(Problem::new(
            Code::ForPeople,
            "Letters to several people at once are sent by a person, and not by an agent, whatever its role. Nobody was written to.",
            "Ask an admin to do it in the console, under People. For one person an agent can start a recovery, which waits until a person allows it.",
        ));
    };
    needs_mail_server(&call)?;
    let organization = call.by.organization();
    let mut seen = BTreeSet::new();
    let to = people.into_iter().filter(|one| seen.insert(*one));
    let to = to.map(|membership| {
        let started = StartedBy {
            organization,
            membership,
            unless_come: true,
        };
        (membership, recovery_started(started))
    });
    let to: Vec<_> = to.collect();
    let written = call.storage.write_to_not_come(&call.by, &to, call.now);
    let written = written.await.map_err(failed)?;
    let sent = written.sent.into_iter().map(|one| WrittenTo {
        id: one.id.as_uuid(),
        name: one.name,
    });
    let not_sent = written.not_sent.into_iter();
    let not_sent = not_sent.map(|(id, name, why)| NotWrittenTo {
        id: id.as_uuid(),
        name,
        code: why.code(),
        why: why.says(),
    });
    Ok(Answer::of(&LettersWritten {
        sent: sent.collect(),
        not_sent: not_sent.collect(),
    }))
}
