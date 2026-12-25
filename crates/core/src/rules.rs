//! What an organization asks of whoever opens its apps or its console.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::Duration;

use crate::Method;

/// An organization's sign-in rules. They are checked against what a session proved each time an app
/// or the organization itself is opened, so a change holds from the next moment on.
///
/// A rule that this version does not know makes the rules unreadable, and then nobody gets in there:
/// passing it over would let in whom it was meant to keep out. See [`Rules::unreadable`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    /// The sign-in methods that count here. With only [`Method::OutsideLogin`] in it, everyone has
    /// to come through the organization's own outside login.
    pub methods: BTreeSet<Method>,
    /// Whether a password or an emailed code needs a second step. The other methods never do.
    pub second_step: bool,
    /// How long someone may be away before they have to sign in again. The type keeps it under 46
    /// days.
    pub idle_minutes: u16,
    /// How long a sign-in counts, however busy they are.
    pub longest_hours: u16,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            methods: BTreeSet::from([Method::Passkey, Method::Password]),
            second_step: true,
            idle_minutes: 24 * 60,
            longest_hours: 7 * 24,
        }
    }
}

impl Rules {
    /// What stands in for rules that cannot be read: no way to sign in is accepted. Only the
    /// organization whose rules they are is shut, and not the others of the same people.
    pub fn unreadable() -> Self {
        Self {
            methods: BTreeSet::new(),
            ..Self::default()
        }
    }

    /// Why nobody could ever get in by these rules, if that is so. Such rules are refused when they
    /// are saved. Where they are met all the same, they shut the organization they belong to, and
    /// count for nothing elsewhere: see [`crate::decide_fully_signed_in`].
    pub fn fault(&self) -> Option<RulesFault> {
        if self.methods.is_empty() {
            Some(RulesFault::NoMethod)
        } else if self.idle_minutes == 0 {
            Some(RulesFault::NoIdleTime)
        } else if self.longest_hours == 0 {
            Some(RulesFault::NoTime)
        } else {
            None
        }
    }

    /// These, or the usual ones in place of such that nobody can meet.
    pub(crate) fn or_usual(&self) -> Self {
        match self.fault() {
            Some(_) => Self::default(),
            None => self.clone(),
        }
    }

    pub(crate) fn idle(&self) -> Duration {
        Duration::minutes(self.idle_minutes.into())
    }

    pub(crate) fn longest(&self) -> Duration {
        Duration::hours(self.longest_hours.into())
    }
}

/// What makes rules impossible to meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RulesFault {
    #[error("No way to sign in is allowed, so nobody could. Name at least one.")]
    NoMethod,
    #[error("A session that may not idle at all is over at once. Allow at least a minute.")]
    NoIdleTime,
    #[error("A sign-in that counts for no time is over at once. Allow at least an hour.")]
    NoTime,
}

#[cfg(test)]
mod tests {
    use serde_json::{from_str, to_value};

    use super::*;

    #[test]
    fn what_an_organization_does_not_say_is_the_usual() {
        assert_eq!(from_str::<Rules>("{}").unwrap(), Rules::default());
        let strict: Rules = from_str(r#"{"methods":["outside_login"],"idle_minutes":15}"#).unwrap();
        assert_eq!(strict.methods, BTreeSet::from([Method::OutsideLogin]));
        assert_eq!(strict.idle(), Duration::minutes(15));
        assert_eq!(strict.longest(), Duration::days(7));
        assert!(strict.second_step);
        let stored = to_value(&strict).unwrap();
        assert_eq!(serde_json::from_value::<Rules>(stored).unwrap(), strict);
    }

    #[test]
    fn rules_that_nobody_can_meet_are_known() {
        for (text, fault) in [
            ("{}", None),
            (
                r#"{"methods":["outside_login"],"idle_minutes":1,"longest_hours":1}"#,
                None,
            ),
            (r#"{"methods":[]}"#, Some(RulesFault::NoMethod)),
            (r#"{"idle_minutes":0}"#, Some(RulesFault::NoIdleTime)),
            (r#"{"longest_hours":0}"#, Some(RulesFault::NoTime)),
        ] {
            assert_eq!(from_str::<Rules>(text).unwrap().fault(), fault, "{text}");
        }
        assert_eq!(Rules::unreadable().fault(), Some(RulesFault::NoMethod));
    }

    #[test]
    fn a_rule_that_cannot_be_read_is_not_passed_over() {
        for text in [
            r#"{"only_from_the_office":true}"#,
            r#"{"methods":["carrier_pigeon"]}"#,
            r#"{"idle_minutes":-1}"#,
            r#"{"longest_hours":70000}"#,
        ] {
            assert!(from_str::<Rules>(text).is_err(), "{text}");
        }
    }
}
