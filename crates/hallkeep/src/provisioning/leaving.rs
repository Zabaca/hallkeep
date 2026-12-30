//! Whoever should have no account, while a person was asked about one for them, or has said that it is theirs, and nobody
//! got to it yet. By nothing else would it be known that it has to do with them.

use hallkeep_core::provisioning::Everybody;
use hallkeep_scim::{AccountId, By, Closing, Person, Should, Step, Unclear, Waits};
use time::OffsetDateTime;

/// Whether this account is known to be nobody's here.
pub fn is_nobodys(id: &AccountId, everybody: &Everybody) -> bool {
    everybody.with_account(id.as_str()).next().is_none()
}

/// The person with the account that somebody has said is theirs, for as long as that yes counts. They leave as if it had
/// been carried out.
pub fn after_their_yes(
    person: &Person,
    before: Option<&Waits>,
    at: OffsetDateTime,
    is_free: impl Fn(&AccountId) -> bool,
) -> Option<Person> {
    let account = match before?.agreed(at)? {
        Step::Matched { account, .. }
        | Step::Change { account, .. }
        | Step::Unclear(Unclear::AnotherId(account)) => account,
        _ => return None,
    };
    let is_theirs = match &person.account {
        Some(known) => *known == account.id,
        None => is_free(&account.id),
    };
    (person.should == Should::HaveNone && is_theirs).then(|| person.after_a_yes_to(account))
}

/// The account that was turned off since a person has to say yes before it is deleted. What they are asked about is it as
/// it was after that. One that they said yes to is still to be deleted when somebody has closed it in the app since.
pub fn turned_off(before: &Waits) -> Option<AccountId> {
    match before.step()? {
        Step::Close {
            account,
            how: Closing::Delete,
            ..
        } if !account.is_open || matches!(before, Waits::Agreed { .. }) => Some(account.id.clone()),
        _ => None,
    }
}

/// The step as it was agreed to, where somebody has said yes to turning this account off and by now it would be deleted: since
/// then it was said whose the workspace is. Nothing is deleted by a yes to less.
pub fn only_turned_off(agreed: &Step, now: &Step) -> Option<Step> {
    let Step::Close {
        account: seen,
        how: Closing::Deactivate,
        ..
    } = agreed
    else {
        return None;
    };
    let mut off = now.clone();
    let Step::Close { account, how, .. } = &mut off else {
        return None;
    };
    let is_it = seen.id == account.id && account.is_open && *how == Closing::Delete;
    *how = Closing::Deactivate;
    is_it.then_some(off)
}

/// Whether a person was asked about this account for no other reason than that it could not be told whether somebody still
/// uses it, and nobody has answered. When that can be told, nothing is left to ask, and it is closed as any other.
pub fn was_only_whether_used(before: &Waits, step: &Step) -> bool {
    let Waits::Step(was) = before else {
        return false;
    };
    let is_of = |one: &Step| one.account().map(|account| account.id.clone());
    let turns_off =
        matches!(was, Step::Close { account, how: Closing::Deactivate, .. } if account.is_open);
    turns_off && !was.waits_for_a_person() && is_of(was) == is_of(step)
}

/// Whether this closes the account that they were said to have, and nothing in it is another's by now. `person` is what
/// [`after_their_yes`] gave.
pub fn is_said(step: &Step, person: Option<&Person>) -> bool {
    let (
        Some(person),
        Step::Close {
            account,
            by,
            strange,
            ..
        },
    ) = (person, step)
    else {
        return false;
    };
    // An app can give an id out again, and one that says nothing does not say that it is still the same.
    let says_whose = *by != By::Address || !account.leads_from().is_empty();
    person.account.as_ref() == Some(&account.id) && strange.is_empty() && says_whose
}

/// The same person once for each account that somebody was asked about for them, or that was known as theirs when the app
/// was connected before (`had`), as if it had been theirs. It is by nothing but that, so whatever comes of it waits for a
/// person: at another place the same id can be another account.
pub fn asked(
    person: &Person,
    before: Option<&Waits>,
    had: &[String],
    is_free: impl Fn(&AccountId) -> bool,
) -> Vec<Person> {
    if person.should != Should::HaveNone {
        return Vec::new();
    }
    let with = |id: &AccountId| Person {
        account: Some(id.clone()),
        other_id: None,
        ..person.clone()
    };
    let step = before.and_then(Waits::step);
    let mut all: Vec<_> = match (step, before.and_then(Waits::account)) {
        (Some(Step::Unclear(Unclear::SeveralAccounts(ids))), _) => ids.iter().map(with).collect(),
        (Some(step), Some(account)) if step.account().is_some() => {
            // What was not strange in it then was known as theirs, or was their address here.
            let mut theirs = person.after_a_yes_to(account);
            let strange = step.strange();
            theirs.known_as.retain(|one| {
                person.known_as.contains(one) || !strange.iter().any(|other| other.address == *one)
            });
            vec![theirs]
        }
        (_, Some(account)) => vec![with(&account.id)],
        _ => Vec::new(),
    };
    for id in had {
        let id = AccountId::try_from(id.clone()).ok();
        let id = id.filter(|id| {
            all.iter()
                .all(|one: &Person| one.account.as_ref() != Some(id))
        });
        all.extend(id.as_ref().map(with));
    }
    let is_new =
        |one: &Person| one.account != person.account && one.account.as_ref().is_some_and(&is_free);
    all.into_iter().filter(is_new).collect()
}

/// The same step, unless it closes an account that has nothing of theirs in it: no id of ours, no address or name that is
/// known as theirs, and not the address that the organization shows for them. It is theirs by nothing but an id that was
/// known when the app was connected before, and at another place that is somebody else's. Then no yes closes it.
pub fn has_something(step: Step, person: &Person, shown: &str) -> Step {
    let Step::Close {
        account,
        by: By::Address,
        ..
    } = &step
    else {
        return step;
    };
    let there = account.addresses.iter().chain([&account.user_name]);
    let there: Vec<_> = there.filter(|one| !one.is_empty()).collect();
    let mut theirs = person.known_as.iter().map(String::as_str).chain([shown]);
    if theirs.any(|one| there.iter().any(|there| there.eq_ignore_ascii_case(one))) {
        return step;
    }
    Step::Unclear(Unclear::NoLongerFits(account.clone()))
}

/// Whether there still is something to ask about the account that such a step is about. It can be closed or gone by
/// now, or say itself that it is somebody else's.
pub fn is_open(step: &Step) -> bool {
    !matches!(
        step,
        Step::Nothing | Step::Unclear(Unclear::SomebodyElses { .. })
    )
}

/// What a person is asked, when these accounts are open besides what is to be done otherwise. `known` is the account
/// that this is about. Of several none is left out.
pub fn beside_others(step: &Step, known: Option<&AccountId>, others: &[(AccountId, Step)]) -> Step {
    let own = known.filter(|_| *step != Step::Nothing);
    match (own, others) {
        (None, [(_, only)]) => only.clone(),
        _ => {
            let ids = own.into_iter().chain(others.iter().map(|(id, _)| id));
            Step::Unclear(Unclear::SeveralAccounts(ids.cloned().collect()))
        }
    }
}

/// What they wait with. It has to name the account, since nothing else does: `is_known` says whether something does.
///
/// Why the app did not do it the last time stays with it, for as long as it is the same question and nobody has had it
/// tried again. A refusal has no answer, so then it is a question once more.
pub fn question(step: Step, before: Option<&Waits>, is_known: bool) -> Waits {
    if let Some(Waits::Refused(undone) | Waits::GivenUp(undone)) = before
        && !undone.again
        && undone.step.as_ref() == Some(&step)
        && let Some(before) = before
    {
        return before.clone();
    }
    let names = |step: &Step| {
        step.asks_about().is_some() || matches!(step, Step::Unclear(Unclear::SeveralAccounts(_)))
    };
    match before.and_then(Waits::account) {
        Some(seen) if !is_known && !names(&step) => Waits::MayBeThere(Some(seen.clone())),
        _ => Waits::Step(step),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Refusal R40. Nothing is deleted without a word because one question about it is over, when that was about anything else
    /// too, or about another account.
    #[test]
    fn a_question_is_over_only_when_nothing_else_was_asked() {
        let closes = |id: &str, how: &str, is_open: bool, by: &str| {
            serde_json::from_value::<Step>(json!({ "close": {
                "account": {
                    "id": id, "external_id": null, "user_name": "robin", "name": null,
                    "addresses": [], "is_open": is_open
                },
                "by": by,
                "strange": [],
                "how": how
            } }))
            .unwrap()
        };
        let now = closes("7", "delete", true, "external_id");
        for (was, is_over) in [
            (closes("7", "deactivate", true, "external_id"), true),
            (closes("8", "deactivate", true, "external_id"), false),
            (closes("7", "delete", true, "external_id"), false),
            (closes("7", "deactivate", false, "external_id"), false),
            // Whether it is theirs was asked too.
            (closes("7", "deactivate", true, "address"), false),
        ] {
            let is = was_only_whether_used(&Waits::Step(was.clone()), &now);
            assert_eq!(is, is_over, "{was:?}");
        }
        assert!(!was_only_whether_used(&Waits::MayBeThere(None), &now));
    }
}
