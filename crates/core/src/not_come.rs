//! Whoever a move brought from another login server and who has not come yet: who they are, how each can still come,
//! and a letter to several of them at once (ticket 36d-3).

use std::collections::BTreeSet;

use time::{Duration, OffsetDateTime};

use crate::{
    Acting, ByName, Management, Member, MembershipId, Named, NewJob, OwnerWaits, Page,
    RecoveryUnderWay, Role, Sorted, Words,
};

/// How many can be written to at once.
pub const LETTERS_AT_ONCE: usize = 100;
/// The console says it at its home from so long before the first password ends.
const SAID_BEFORE_IT_ENDS: Duration = Duration::days(30);
/// The same for whoever has no password, which has no end, since they were brought.
const SAID_AFTER_THEY_CAME_BY_LETTER_ALONE: Duration = Duration::days(60);

/// One of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotCome {
    pub member: Member,
    /// Until when the password counts that came with them. None when they need a letter.
    pub password_until: Option<OffsetDateTime>,
    /// The letter that somebody here sent them last, while its link can still work, for whoever may send one.
    pub recovery: Option<RecoveryUnderWay>,
}

/// All of them, counted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotComeCounts {
    pub people: u64,
    /// Of them, who gets in by a letter alone.
    pub need_letter: u64,
    /// When the first password ends.
    pub first_password_ends_at: Option<OffsetDateTime>,
    /// Since when somebody waits who needs a letter: when the first of those was brought.
    pub need_letter_since: Option<OffsetDateTime>,
    /// For whoever may send one.
    pub letters: Option<LettersToday>,
    /// Owners whose password stays past its time, though nobody has used it, because no other owner counts as able to
    /// get in. For an owner alone: it says that of the others.
    pub owners: Option<Vec<OwnerWaits>>,
}

impl NotComeCounts {
    /// Whether it is time that somebody looks at it.
    pub fn is_due(&self, now: OffsetDateTime) -> bool {
        let ends = self.first_password_ends_at;
        let since = self.need_letter_since;
        ends.is_some_and(|ends| ends - now <= SAID_BEFORE_IT_ENDS)
            || since.is_some_and(|since| now - since >= SAID_AFTER_THEY_CAME_BY_LETTER_ALONE)
    }
}

/// How many letters an organization can still send within this day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LettersToday {
    pub left: u64,
    /// The most there are in a day. Whoever runs Hallkeep sets it.
    pub most: u64,
}

/// Why somebody who was marked gets no letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoLetter {
    /// There is nobody with this id, or it is another organization's.
    Unknown,
    Left,
    /// They signed in since. Nobody is told where: it can have been at another organization.
    Came,
    /// No move made them, so they never waited for this.
    NotBrought,
    /// They have a role inside Hallkeep, and no letter alone brings such a person in for days.
    HasRole,
    /// One was written already. Whether it came is not said, also when the program knows that it could not send it: it
    /// tries only where an address was shown, and whether that is so is not for the organization to know (R43).
    OnItsWay,
    /// They were sent [`crate::LETTERS_TO_ONE_IN_A_DAY`] within a day.
    TooManyToThem,
    /// The organization has sent as many as there can be within a day.
    TooManyToday,
}

impl NoLetter {
    /// A name for programs, which never changes.
    pub fn code(self) -> &'static str {
        match self {
            Self::Unknown => "person_not_found",
            Self::Left => "has_left",
            Self::Came => "has_come",
            Self::NotBrought => "not_brought",
            Self::HasRole => "has_role",
            Self::OnItsWay => "letter_on_its_way",
            Self::TooManyToThem => "too_many_to_them",
            Self::TooManyToday => "too_many_today",
        }
    }

    /// What is so, to stand after a name, and what to do.
    pub fn says(self) -> &'static str {
        match self {
            Self::Unknown => "Nobody here has this id.",
            Self::Left => "They have left. To have them back, invite them.",
            Self::Came => "They have signed in since, so they need no letter.",
            Self::NotBrought => {
                "No move brought them. If they cannot sign in, start a recovery on their page."
            }
            Self::HasRole => {
                "They have a role inside Hallkeep, and a letter that lasts for days is not for them. Make sure that it is them, and start a recovery on their page: its link lasts an hour."
            }
            Self::OnItsWay => {
                "A letter was written to them already. Nobody here sees whether it came. If it did not, stop it on their page, and send another."
            }
            Self::TooManyToThem => {
                "They were sent as many letters today as there can be. Try again tomorrow."
            }
            Self::TooManyToday => {
                "The organization has sent as many letters today as there can be. Try again tomorrow, or ask whoever runs Hallkeep for more (HALLKEEP_MAIL_LETTERS_A_DAY)."
            }
        }
    }
}

/// What is known of somebody in the moment in which they would be written to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToWrite {
    pub was_brought: bool,
    pub has_come: bool,
    pub has_left: bool,
    pub has_role: bool,
    pub is_on_its_way: bool,
    /// How many letters went to them within a day.
    pub sent_to_them: i64,
    /// How many the organization can still send.
    pub left_today: u64,
}

impl ToWrite {
    /// Whether they get one. What says most of them comes first.
    pub fn may_be_sent(&self) -> Result<(), NoLetter> {
        let over = self.sent_to_them >= crate::LETTERS_TO_ONE_IN_A_DAY;
        for (is, why) in [
            (self.has_left, NoLetter::Left),
            (!self.was_brought, NoLetter::NotBrought),
            (self.has_come, NoLetter::Came),
            (self.has_role, NoLetter::HasRole),
            (self.is_on_its_way, NoLetter::OnItsWay),
            (over, NoLetter::TooManyToThem),
            (self.left_today == 0, NoLetter::TooManyToday),
        ] {
            if is {
                return Err(why);
            }
        }
        Ok(())
    }
}

/// What came of writing to several.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LettersWritten {
    pub sent: Vec<Named<MembershipId>>,
    /// The name is None of somebody whom nobody here knows.
    pub not_sent: Vec<(MembershipId, Option<String>, NoLetter)>,
}

/// Whether they have any role inside Hallkeep but that of a member.
pub fn has_role_inside(roles: &BTreeSet<Role>) -> bool {
    roles.iter().any(|role| *role != Role::Member)
}

pub trait Arrivals: Management {
    /// Those who have not come yet, by name. All of them, or only those who need a letter, or only the others.
    fn not_come(
        &self,
        by: &Acting,
        search: Option<&Words>,
        needs_letter: Option<bool>,
        page: &Page<ByName>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Sorted<NotCome>, Self::Error>> + Send;

    fn not_come_counts(
        &self,
        by: &Acting,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<NotComeCounts, Self::Error>> + Send;

    /// Sends each of these a letter with which they can come, as [`crate::Means::start_recovery`] does for one, with the
    /// job for each. It is judged for each by itself as it is done, so whoever came, left or was given a role since they
    /// were marked gets none. Only a person can do it, and no agent. The letters count toward those that the
    /// organization can send within a day.
    fn write_to_not_come(
        &self,
        by: &Acting,
        to: &[(MembershipId, NewJob)],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<LettersWritten, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    const NOW: OffsetDateTime = datetime!(2027-03-01 09:00 UTC);

    #[test]
    fn it_is_said_a_month_before_the_first_password_ends() {
        let counts = |ends: Option<i64>, since: Option<i64>| NotComeCounts {
            first_password_ends_at: ends.map(|days| NOW + Duration::days(days)),
            need_letter_since: since.map(|days| NOW - Duration::days(days)),
            ..NotComeCounts::default()
        };
        for (ends, since, is_due) in [
            (None, None, false),
            (Some(31), None, false),
            (Some(30), None, true),
            (Some(1), None, true),
            (None, Some(59), false),
            (None, Some(60), true),
            (Some(31), Some(59), false),
            (Some(80), Some(61), true),
        ] {
            assert_eq!(
                counts(ends, since).is_due(NOW),
                is_due,
                "{ends:?} {since:?}"
            );
        }
    }

    /// Refusal: whoever is not somebody who waits for it gets no letter.
    #[test]
    fn a_letter_goes_only_to_whoever_still_waits_for_one() {
        let waits = ToWrite {
            was_brought: true,
            left_today: 1,
            ..ToWrite::default()
        };
        assert_eq!(waits.may_be_sent(), Ok(()));
        let sent_to_them = crate::LETTERS_TO_ONE_IN_A_DAY;
        let but_one = ToWrite {
            sent_to_them: sent_to_them - 1,
            ..waits
        };
        assert_eq!(but_one.may_be_sent(), Ok(()));
        for (not, why) in [
            (
                ToWrite {
                    was_brought: false,
                    ..waits
                },
                NoLetter::NotBrought,
            ),
            (
                ToWrite {
                    has_come: true,
                    ..waits
                },
                NoLetter::Came,
            ),
            (
                ToWrite {
                    has_left: true,
                    has_come: true,
                    ..waits
                },
                NoLetter::Left,
            ),
            (
                ToWrite {
                    has_role: true,
                    ..waits
                },
                NoLetter::HasRole,
            ),
            (
                ToWrite {
                    is_on_its_way: true,
                    ..waits
                },
                NoLetter::OnItsWay,
            ),
            (
                ToWrite {
                    sent_to_them,
                    ..waits
                },
                NoLetter::TooManyToThem,
            ),
            (
                ToWrite {
                    left_today: 0,
                    ..waits
                },
                NoLetter::TooManyToday,
            ),
        ] {
            assert_eq!(not.may_be_sent(), Err(why));
        }
    }
}
