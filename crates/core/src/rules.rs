//! What an organization asks of whoever opens its apps or its console.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize};
use time::Duration;

use crate::{MembershipId, Method};

/// An organization's sign-in rules. They are checked against what a session proved each time an app
/// or the organization itself is opened, so a change holds from the next moment on.
///
/// Where something in them cannot be read, such as a rule that this version does not know, nobody gets
/// in there: passing it over would let in whom it was meant to keep out. See [`Rules::read`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    /// The sign-in methods that count here. With only [`Method::OutsideLogin`] in it, everyone has
    /// to come through the organization's own outside login, but for these owners.
    pub methods: BTreeSet<Method>,
    /// The owners who come in with a passkey of theirs as well, where the rules take nothing but an outside login:
    /// its server can be away. See [`Rules::for_member`]. It is left out where there are none, since a version that
    /// does not know it lets nobody in.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub owners_with_passkey: BTreeSet<MembershipId>,
    /// Whether a password or an emailed code needs a second step. The other methods never do.
    pub second_step: bool,
    /// How long someone may be away before they have to sign in again. The type keeps it under 46
    /// days.
    pub idle_minutes: u16,
    /// How long a sign-in counts, however busy they are.
    pub longest_hours: u16,
    /// Whether something else was stored than could be read, which shuts the organization.
    #[serde(skip)]
    pub(crate) unread: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            methods: BTreeSet::from([Method::Passkey, Method::Password]),
            owners_with_passkey: BTreeSet::new(),
            second_step: true,
            idle_minutes: 24 * 60,
            longest_hours: 7 * 24,
            unread: false,
        }
    }
}

/// One rule as it is stored, which may be one that cannot be read.
#[derive(Default, Deserialize)]
#[serde(untagged)]
enum Said<T> {
    This(T),
    Unread(IgnoredAny),
    #[default]
    #[serde(skip)]
    Nothing,
}

impl<T> Said<T> {
    fn or(self, usual: T) -> T {
        match self {
            Self::This(said) => said,
            Self::Unread(_) | Self::Nothing => usual,
        }
    }
}

/// Rules of which something cannot be read, taken one by one.
#[derive(Deserialize)]
struct Pieces {
    #[serde(default)]
    methods: Said<BTreeSet<Method>>,
    #[serde(default)]
    owners_with_passkey: Said<BTreeSet<MembershipId>>,
    #[serde(default)]
    second_step: Said<bool>,
    #[serde(default)]
    idle_minutes: Said<u16>,
    #[serde(default)]
    longest_hours: Said<u16>,
    #[serde(flatten)]
    unknown: BTreeMap<String, IgnoredAny>,
}

impl Rules {
    /// The rules as they are stored. Where something cannot be read they shut their organization, and
    /// what can be read goes on counting for how its people may change the way they sign in: see
    /// [`crate::decide_fully_signed_in`].
    ///
    /// Which sign-in was wanted is not known when that is what cannot be read, or when there is a rule
    /// that nobody knows. Then only a passkey is strong enough whatever it was.
    pub fn read<'de, D: Deserializer<'de> + Copy>(stored: D) -> Self {
        if let Ok(rules) = Self::deserialize(stored) {
            return rules;
        }
        let Ok(pieces) = Pieces::deserialize(stored) else {
            return Self::unreadable();
        };
        let usual = Self::unreadable();
        let methods = match pieces.methods {
            Said::This(methods) if pieces.unknown.is_empty() => methods,
            Said::Nothing if pieces.unknown.is_empty() => Self::default().methods,
            _ => usual.methods,
        };
        Self {
            methods,
            owners_with_passkey: pieces.owners_with_passkey.or(usual.owners_with_passkey),
            second_step: pieces.second_step.or(usual.second_step),
            idle_minutes: pieces.idle_minutes.or(usual.idle_minutes),
            longest_hours: pieces.longest_hours.or(usual.longest_hours),
            unread: true,
        }
    }

    /// What stands in for rules of which nothing can be read.
    pub(crate) fn unreadable() -> Self {
        Self {
            methods: BTreeSet::from([Method::Passkey]),
            unread: true,
            ..Self::default()
        }
    }

    /// These rules as they hold for one member: an owner who is named takes a passkey along, where everybody else has
    /// to come through the outside login. **Whoever judges a person by the rules of an organization judges by
    /// these.** Whoever is no owner any more is as everybody else.
    pub fn for_member(mut self, id: MembershipId, is_owner: bool) -> Self {
        if is_owner && self.take_only_outside() && self.owners_with_passkey.contains(&id) {
            self.methods.insert(Method::Passkey);
        }
        self
    }

    /// Whether these are what [`Rules::for_member`] gave an owner who is named.
    pub fn are_of_a_named_owner(&self) -> bool {
        !self.owners_with_passkey.is_empty() && !self.take_only_outside()
    }

    /// Whether something in them could not be read, so that nobody gets in.
    pub fn are_unread(&self) -> bool {
        self.unread
    }

    /// The sign-in methods that open the organization.
    pub(crate) fn opened_by(&self) -> BTreeSet<Method> {
        if self.unread {
            BTreeSet::new()
        } else {
            self.methods.clone()
        }
    }

    /// Why nobody could ever get in by these rules, if that is so. Such rules are refused when they
    /// are saved. Where they are met all the same, they shut the organization they belong to.
    pub fn fault(&self) -> Option<RulesFault> {
        if self.opened_by().is_empty() {
            Some(RulesFault::NoMethod)
        } else if self.idle_minutes == 0 {
            Some(RulesFault::NoIdleTime)
        } else if self.longest_hours == 0 {
            Some(RulesFault::NoTime)
        } else {
            None
        }
    }

    /// What these ask for outside their own organization, so that a mistake in them does not keep a
    /// person from what is their own. The usual takes the place of each rule that nobody can meet, and
    /// all others stay as they are: a mistake in one must not undo another.
    pub(crate) fn or_usual(&self) -> Self {
        let usual = Self::default();
        let mut rules = Self {
            unread: false,
            ..self.clone()
        };
        if rules.methods.is_empty() {
            // The usual methods are safe only with their second step.
            rules.methods = usual.methods;
            rules.second_step = usual.second_step;
        }
        if rules.idle_minutes == 0 {
            rules.idle_minutes = usual.idle_minutes;
        }
        if rules.longest_hours == 0 {
            rules.longest_hours = usual.longest_hours;
        }
        rules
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
    use serde_json::{Value, from_str, json, to_value};

    use super::*;

    /// Refusal R19: only where the rules take nothing but an outside login, only for whoever is named, and only while
    /// they are an owner. A passkey is all that it adds.
    #[test]
    fn an_owner_who_is_named_takes_a_passkey_along() {
        let (named, other) = (MembershipId::new(), MembershipId::new());
        let rules = |methods: &[Method]| Rules {
            methods: methods.iter().copied().collect(),
            owners_with_passkey: BTreeSet::from([named]),
            ..Rules::default()
        };
        let only = rules(&[Method::OutsideLogin]);
        let takes = |rules: &Rules, id, is_owner| rules.clone().for_member(id, is_owner).methods;
        let with_passkey = BTreeSet::from([Method::OutsideLogin, Method::Passkey]);
        assert_eq!(takes(&only, named, true), with_passkey);
        assert_eq!(takes(&only, named, false), only.methods);
        assert_eq!(takes(&only, other, true), only.methods);
        for beside in [Method::Password, Method::OutsideLoginOfApp] {
            let more = rules(&[Method::OutsideLogin, beside]);
            assert_eq!(takes(&more, named, true), more.methods);
        }

        let stored = serde_json::to_value(&only).unwrap();
        assert_eq!(Rules::read(&stored), only);
        // A version from before knows no such word, so it is not there without need.
        let stored = serde_json::to_value(Rules::default()).unwrap();
        assert!(stored.get("owners_with_passkey").is_none(), "{stored}");
        let broken =
            serde_json::json!({"methods": ["outside_login"], "owners_with_passkey": "all"});
        assert!(Rules::read(&broken).are_unread());
    }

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

    /// (what is stored, what it asks of someone who changes how they sign in)
    #[test]
    fn a_rule_that_cannot_be_met_or_read_undoes_no_other() {
        let passkey = json!({"methods": ["passkey"]});
        for (stored, elsewhere, unread) in [
            (
                json!({"methods": ["passkey"], "second_step": false, "idle_minutes": 0, "longest_hours": 2}),
                json!({"methods": ["passkey"], "second_step": false, "longest_hours": 2}),
                false,
            ),
            (
                json!({"methods": ["email_code"], "idle_minutes": 5, "longest_hours": 0}),
                json!({"methods": ["email_code"], "idle_minutes": 5}),
                false,
            ),
            // A password without a second step was meant for other methods, if for any.
            (
                json!({"methods": [], "second_step": false, "idle_minutes": 5}),
                json!({"idle_minutes": 5}),
                false,
            ),
            (
                json!({"methods": ["passkey", "password"], "second_step": "no", "idle_minutes": -1, "longest_hours": 2}),
                json!({"longest_hours": 2}),
                true,
            ),
            (
                json!({"second_step": false, "longest_hours": 70_000, "idle_minutes": 5}),
                json!({"second_step": false, "idle_minutes": 5}),
                true,
            ),
            // It may have asked for more than the usual methods do.
            (
                json!({"methods": ["passkey", "carrier_pigeon"]}),
                passkey.clone(),
                true,
            ),
            (json!({"methods": null}), passkey.clone(), true),
            (
                json!({"methods": ["password"], "only_from_the_office": true, "idle_minutes": 5}),
                json!({"methods": ["passkey"], "idle_minutes": 5}),
                true,
            ),
            (json!({"only_from_the_office": true}), passkey.clone(), true),
            (json!("all of them"), passkey.clone(), true),
            (Value::Null, passkey, true),
        ] {
            let rules = Rules::read(&stored);
            assert_eq!(rules.are_unread(), unread, "{stored}");
            assert!(rules.fault().is_some(), "{stored}");
            let expected: Rules = serde_json::from_value(elsewhere).unwrap();
            assert_eq!(rules.or_usual(), expected, "{stored}");
        }
        let good = json!({"methods": ["outside_login"], "idle_minutes": 5});
        let rules = Rules::read(&good);
        assert_eq!(rules, serde_json::from_value(good).unwrap());
        assert_eq!(rules.or_usual(), rules);
        // Nobody says so by themselves.
        assert!(from_str::<Rules>(r#"{"unread":false}"#).is_err());
    }
}
