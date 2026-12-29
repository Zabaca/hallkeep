//! Somebody leaves on a date: setting it, taking it back, and who is about to.

use axum::http::Method;
use hallkeep_core::{DateToKnow, LeaveDate, MOST_AHEAD, MembershipId, Permission, Thing};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::wrong;
use crate::log::moment;
use crate::problem::Problem;
use crate::route::{Answer, Call, Route};
use crate::shown::{ActorShown, Who};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::PUT,
            "/people/{person}/leaving",
            "set_leave_date",
            "Sets the date on which a person leaves, or moves it.",
            Permission::ManagePeople,
            Shape::of::<LeaveDateShown>(),
            set,
        )
        .more("Nothing of theirs changes until then, and nobody tells them. At that time Hallkeep begins to end their membership as \"DELETE .../people/{person}\" does, in your name, and writes the report, also if you may not end them by then, or your key has ended. Where many leave at one moment it takes longer, about 10 a second. If Hallkeep is not running then, nobody signs in through it either, and it ends them as it starts: it answers once that is done, after 30 seconds at most, and goes on with the rest. It is refused as that \"DELETE\" would be now. The last owner is looked at again at that time: they stay, and the date says that it is held. Whoever leaves does not take back or move a date that somebody else set for them. Whoever leaves sooner, or comes back, has no date. An agent's request always waits until a person allows it.")
        .takes::<LeaveDateToSet>(),
        Route::inside(
            Method::DELETE,
            "/people/{person}/leaving",
            "take_back_leave_date",
            "Takes back the date on which a person was to leave, and answers with what it was.",
            Permission::ManagePeople,
            Shape::of::<LeaveDateShown>(),
            take_back,
        )
        .more("Until that time. An agent's request always waits until a person allows it."),
        Route::inside(
            Method::GET,
            "/leaving",
            "list_leaving",
            "Lists who leaves within 14 days, and the dates that did not go as they were set.",
            Permission::Read,
            Shape::of::<DatesToKnowShown>(),
            list,
        )
        .more("A date stays in it when the person was the only owner at that time, so that nothing was done, until somebody takes it back or sets another. One that was done for somebody who was an owner by then, though whoever set it was not, is in it for 14 days. The soonest first, at most 100. Every date that is set stands with the person."),
    ]
}

/// When a person is to leave.
#[derive(ToSchema)]
#[schema(example = json!({ "at": "2027-01-31T18:00:00+01:00" }))]
#[allow(dead_code, reason = "it describes what `set` reads")]
pub struct LeaveDateToSet {
    /// With its date and time zone. It has to be still to come, and within two years.
    #[schema(value_type = String, format = DateTime)]
    at: String,
}

/// The date on which a person leaves.
#[derive(Serialize, ToSchema)]
#[schema(as = LeaveDate)]
pub struct LeaveDateShown {
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-31T17:00:00Z")]
    pub at: OffsetDateTime,
    /// Who set it, in whose name they are ended.
    pub by: ActorShown,
    /// The time has come and they were the only owner, so nothing was done.
    #[schema(example = false)]
    pub held: bool,
    /// The person who leaves set it, or said yes to the agent that did. They take back or move only such a
    /// date. Another one is for somebody else who may end their membership.
    #[schema(example = false)]
    pub own: bool,
}

impl From<LeaveDate> for LeaveDateShown {
    fn from(date: LeaveDate) -> Self {
        Self {
            at: date.at,
            by: date.by.into(),
            held: date.is_held,
            own: date.is_theirs,
        }
    }
}

/// A date that whoever runs the organization should know of.
#[derive(Serialize, ToSchema)]
#[schema(as = DateToKnow)]
pub struct DateToKnowShown {
    person: Who,
    date: LeaveDateShown,
    /// It has been done, though they were an owner by then and whoever set it was not.
    #[schema(example = false)]
    was_owner_by_then: bool,
}

impl From<DateToKnow> for DateToKnowShown {
    fn from(one: DateToKnow) -> Self {
        Self {
            person: Who::of(one.member, MembershipId::as_uuid),
            date: one.date.into(),
            was_owner_by_then: one.was_owner_by_then,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = DatesToKnow)]
pub struct DatesToKnowShown {
    items: Vec<DateToKnowShown>,
}

async fn set<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let mut body = std::mem::take(&mut call.body);
    let latest = call.now + MOST_AHEAD;
    let at = body.need("at", "\"2027-01-31T18:00:00+01:00\"", |value| {
        let at = moment(value)?;
        if at > latest {
            return wrong(
                "This is more than two years from now.",
                "Look at the year, and give a time within two years.",
            );
        }
        Ok(at)
    });
    let at = body.done(at)?;
    let set = call.storage.set_leave_date(&call.by, id, at).await;
    Ok(Answer::of(&LeaveDateShown::from(set.map_err(failed)?)))
}

async fn take_back<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let was = call.storage.take_back_leave_date(&call.by, id).await;
    Ok(Answer::of(&LeaveDateShown::from(was.map_err(failed)?)))
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    std::mem::take(&mut call.query).done(Some(()))?;
    let dates = call.storage.dates_to_know(&call.by).await;
    let items = dates
        .map_err(failed)?
        .into_iter()
        .map(DateToKnowShown::from);
    Ok(Answer::of(&DatesToKnowShown {
        items: items.collect(),
    }))
}
