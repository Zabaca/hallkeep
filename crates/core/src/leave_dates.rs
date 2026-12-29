//! Somebody leaves on a date (34c). Until then nothing of theirs has changed. When the database's clock says
//! that the date has come, the program ends the membership as it is ended now, in the name of whoever set
//! the date.

use std::future::Future;

use time::{Duration, OffsetDateTime};

use crate::{Acting, Maker, MembershipId, Named, Storage};

/// The furthest that a date can lie ahead. One beyond it is taken for a typing error.
pub const MOST_AHEAD: Duration = Duration::days(731);

/// For so long before a date Home says that somebody leaves, and after it what did not go as it was set.
pub const SAID_AHEAD: Duration = Duration::days(14);

/// The date on which a member is to leave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveDate {
    pub at: OffsetDateTime,
    /// Whoever set it.
    pub by: Maker,
    /// The date has come and they were the only owner, so nothing was done.
    pub is_held: bool,
    /// The person that it is about set it, or said yes to the agent that did. Only such a date do they take
    /// back or move themselves.
    pub is_theirs: bool,
}

/// A date that whoever runs the organization should know of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateToKnow {
    pub member: Named<MembershipId>,
    pub date: LeaveDate,
    /// It has been done, though the person was an owner by then and whoever set it was not.
    pub was_owner_by_then: bool,
}

pub trait LeaveDates: Storage {
    /// Sets the date, or moves it. It is refused as ending them now would be.
    fn set_leave_date(
        &self,
        by: &Acting,
        id: MembershipId,
        at: OffsetDateTime,
    ) -> impl Future<Output = Result<LeaveDate, Self::Error>> + Send;

    /// The same date for several, as one change. All or none, as
    /// [`end_memberships`](crate::Departures::end_memberships).
    fn set_leave_dates(
        &self,
        by: &Acting,
        ids: &[MembershipId],
        at: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<(Named<MembershipId>, LeaveDate)>, Self::Error>> + Send;

    /// Takes it back, and answers with what it was.
    fn take_back_leave_date(
        &self,
        by: &Acting,
        id: MembershipId,
    ) -> impl Future<Output = Result<LeaveDate, Self::Error>> + Send;

    /// Those within [`SAID_AHEAD`] from now or held, and those of the last [`SAID_AHEAD`] that were done for
    /// somebody higher than whoever set them. The soonest first, at most 100.
    fn dates_to_know(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<Vec<DateToKnow>, Self::Error>> + Send;

    /// Ends whoever's date has come, in every organization, a round at a time. It is the program's own to
    /// call, and asks for nobody. Answers with how many it ended, and with 0 only when nobody is due any more,
    /// also when another copy of the program ended them.
    fn end_who_is_due(&self) -> impl Future<Output = Result<usize, Self::Error>> + Send;

    /// How many have a date that has come and are not ended yet, in every organization. A date that is held is
    /// not one of them.
    fn due_to_leave(&self) -> impl Future<Output = Result<usize, Self::Error>> + Send;
}
