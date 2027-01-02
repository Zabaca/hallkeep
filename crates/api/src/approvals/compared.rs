//! A change of the sign-in rules as whoever answers for it sees it: how they are now beside how they
//! would be, and whom that touches, as Settings says before saving.

use hallkeep_core::{
    Acting, Approval, ApprovalState, Event, Method as Way, Permission, RulesChange, RulesCompared,
    Touches,
};
use time::OffsetDateTime;

use crate::settings;
use crate::{App, Storage};

/// None for all but a change of the sign-in rules that still waits.
pub async fn compared<S: Storage>(
    app: &App<S>,
    by: &Acting,
    approval: &Approval,
) -> Option<RulesCompared> {
    if approval.state != ApprovalState::Waits {
        return None;
    }
    let change = change_of(&approval.asked.events)?;
    // By the rules of this moment, which may not be those of when it was asked.
    let now = app.storage.sign_in_rules(by).await.ok()?.rules;
    let (_, changes) = now.changed(&change).ok()?;
    let rows: Vec<_> = changes
        .iter()
        .filter_map(|one| {
            let what = settings::rule(&one.field, &one.from)?;
            let then = settings::rule(&one.field, &one.to)?;
            Some((what.0.to_owned(), what.1, then.1))
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    let fewer = change.methods.as_ref().is_some_and(|then| {
        let mut ways = now.methods.iter();
        ways.any(|way| !then.contains(way))
    });
    let stricter = fewer || (change.second_step == Some(true) && !now.second_step);
    let mut says = Vec::new();
    // Who may not change the rules is not told whom that would touch.
    // Where a login is turned off or on with it, what that does has the counts of those whom it touches, which are others:
    // to the rules nobody has an outside login (`Weighing`).
    let mut events = approval.asked.events.iter();
    let goes_with_a_login = events.any(|event| {
        matches!(
            event,
            Event::OutsideLoginTurnedOff { .. } | Event::OutsideLoginTurnedOn { .. }
        )
    });
    if by.may(Permission::ChangeOrganization) && !goes_with_a_login {
        let touches = app
            .storage
            .weigh_rules(by, None, &change, OffsetDateTime::now_utc());
        says = match touches.await {
            Ok(touches) if stricter => counted(touches, stricter),
            // Nobody gets in less easily, and for whom it counts is said all the same.
            Ok(touches) => {
                let everybody = match touches.people {
                    1 => "It counts for the 1 person who belongs here.".to_owned(),
                    people => format!("It counts for all {people} people who belong here."),
                };
                let mut says = vec![everybody];
                says.extend(counted(touches, stricter));
                says
            }
            Err(_) => vec!["How many people this touches could not be counted.".to_owned()],
        };
    }
    if stricter {
        says.push(
            "It counts at once, also for those who are signed in: whoever does not meet it has to sign in again."
                .to_owned(),
        );
    }
    Some(RulesCompared { rows, says })
}

/// What the change asked for, of what a rule can be.
fn change_of(events: &[Event]) -> Option<RulesChange> {
    let changes = events.iter().find_map(|event| match event {
        Event::SignInRulesChanged { changes } => Some(changes),
        _ => None,
    })?;
    let mut change = RulesChange::default();
    for one in changes {
        match one.field.as_str() {
            "methods" => {
                let known = [
                    Way::Passkey,
                    Way::Password,
                    Way::EmailCode,
                    Way::OutsideLogin,
                ];
                let ways = one.to.split(", ");
                let ways = ways.filter_map(|way| known.into_iter().find(|one| one.as_str() == way));
                change.methods = Some(ways.collect());
            }
            "second_step" => change.second_step = one.to.parse().ok(),
            "idle_minutes" => change.idle_minutes = one.to.parse().ok(),
            "longest_hours" => change.longest_hours = one.to.parse().ok(),
            _ => {}
        }
    }
    Some(change)
}

/// The counts, in the words that Settings has for them (`console/src/settings/Effect.words.ts`).
fn counted(touches: Touches, stricter: bool) -> Vec<String> {
    let persons = |people: u64, one: &str, many: &str| match people {
        1 => format!("1 person {one}"),
        _ => format!("{people} people {many}"),
    };
    let worse = touches.worse;
    let mut says = Vec::new();
    for (people, one, many) in [
        (
            worse.no_way,
            "could not get in any more and would need a recovery.",
            "could not get in any more and would need a recovery.",
        ),
        (
            worse.another_way,
            "has to set up something else first, such as a passkey.",
            "have to set up something else first, such as a passkey.",
        ),
        (
            worse.second_step,
            "has no second step and will be asked for one.",
            "have no second step and will be asked for one.",
        ),
    ] {
        if people > 0 {
            says.push(persons(people, one, many));
        }
    }
    let (lately, not_said) = (touches.joined_lately, touches.address_not_said);
    // Who is counted apart is in no count, so it is said wherever a count could be missing them.
    let can_miss = stricter || !says.is_empty();
    let missing = can_miss && lately + not_said > 0;
    if stricter && says.is_empty() {
        let of = if missing { "Of those counted, n" } else { "N" };
        says.push(format!("{of}obody has to set anything up because of this."));
    }
    if can_miss && lately > 0 {
        says.push(persons(
            lately,
            "who joined in the last seven days is not counted here.",
            "who joined in the last seven days are not counted here.",
        ));
    }
    if can_miss && not_said > 0 {
        says.push(persons(
            not_said,
            "has not said yet that their address is theirs, so this cannot be told for them.",
            "have not said yet that their addresses are theirs, so this cannot be told for them.",
        ));
    }
    says
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{GetIn, Worse};

    use super::*;

    fn touches(second_step: u64, joined_lately: u64, address_not_said: u64) -> Touches {
        Touches {
            people: 9,
            joined_lately,
            address_not_said,
            now: GetIn::default(),
            then: GetIn::default(),
            worse: Worse {
                second_step,
                ..Worse::default()
            },
        }
    }

    #[test]
    fn whom_it_touches_is_said_as_settings_says_it() {
        assert_eq!(
            counted(touches(2, 1, 0), true),
            [
                "2 people have no second step and will be asked for one.",
                "1 person who joined in the last seven days is not counted here.",
            ]
        );
        assert_eq!(
            counted(touches(0, 0, 0), true),
            ["Nobody has to set anything up because of this."]
        );
        assert_eq!(
            counted(touches(0, 3, 0), true),
            [
                "Of those counted, nobody has to set anything up because of this.",
                "3 people who joined in the last seven days are not counted here.",
            ]
        );
        assert_eq!(
            counted(touches(0, 0, 1), true),
            [
                "Of those counted, nobody has to set anything up because of this.",
                "1 person has not said yet that their address is theirs, so this cannot be told for them.",
            ]
        );
        // A change that asks no more of anyone has nothing to count.
        assert!(counted(touches(0, 3, 2), false).is_empty());
    }
}
