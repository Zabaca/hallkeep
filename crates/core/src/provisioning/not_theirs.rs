//! Accounts in an app of which somebody has said that they are not one person's.
//!
//! What pointed to the person then is kept with it, and points to nobody any more. When something else in the account
//! points to them later, a person is asked anew.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::compared;
use crate::MembershipId;

/// Of so many accounts it is kept that they are not one person's. Of more the first ones are asked about again.
const KEPT: usize = 50;

/// `Debug` shows neither what pointed to them nor the id, which is an address in some apps.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotTheirs {
    /// The app's own id for the account.
    pub id: String,
    /// What in it pointed to this person when somebody said so ([`points_to`]).
    pub pointed: BTreeSet<String>,
}

impl fmt::Debug for NotTheirs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NotTheirs")
    }
}

fn form(name: &str) -> String {
    compared(name).unwrap_or_else(|| name.trim().to_lowercase())
}

/// What in an account points to this person: our id for them, and each address and name in it that is `own`. The store and
/// the crate `scim` both ask it here, so that what is kept and what is held against it are written in one way.
pub fn points_to<'a>(
    member: MembershipId,
    own: impl IntoIterator<Item = &'a str>,
    external_id: Option<&str>,
    there: impl IntoIterator<Item = &'a str>,
) -> BTreeSet<String> {
    let own: BTreeSet<_> = own.into_iter().map(form).collect();
    let names = there.into_iter().filter(|name| !name.is_empty()).map(form);
    let ours = member.as_uuid().to_string();
    let id = external_id.filter(|id| id.eq_ignore_ascii_case(&ours));
    let names = names.filter(|name| own.contains(name));
    names.chain(id.map(|_| ours.clone())).collect()
}

impl NotTheirs {
    /// Whether it still goes for an account in which this points to them.
    pub fn is_said_of(&self, points: &BTreeSet<String>) -> bool {
        points.is_subset(&self.pointed)
    }

    /// Those that are kept once it is said of this one too, in the place of what was said of it before.
    pub fn with(self, mut all: Vec<Self>) -> Vec<Self> {
        all.retain(|one| one.id != self.id);
        all.push(self);
        all.drain(..all.len().saturating_sub(KEPT));
        all
    }

    /// Without any name but those that are kept of this person as it is (`known_as`). What was said goes on.
    pub fn forget_names(&mut self, member: MembershipId, known_as: &[String]) {
        let known: BTreeSet<_> = known_as.iter().map(|name| form(name)).collect();
        let ours = member.as_uuid().to_string();
        self.pointed
            .retain(|name| *name == ours || known.contains(name));
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn robin() -> MembershipId {
        MembershipId::from_uuid(Uuid::from_u128(7))
    }

    fn said(id: &str, pointed: &[&str]) -> NotTheirs {
        NotTheirs {
            id: id.to_owned(),
            pointed: pointed.iter().map(|one| (*one).to_owned()).collect(),
        }
    }

    #[test]
    fn only_what_did_not_point_to_them_then_is_new() {
        let ours = robin().as_uuid().to_string();
        let points = |own: &[&'static str], id: Option<&str>, there: &[&'static str]| {
            points_to(robin(), own.iter().copied(), id, there.iter().copied())
        };
        let own = ["Robin@Example.com", "r.vega", ""];
        let there = ["robin@example.com", "R.Vega", "office@example.com", ""];
        let then = points(&own, None, &there);
        assert_eq!(then, said("", &["robin@example.com", "r.vega"]).pointed);
        let is = NotTheirs {
            id: "7".to_owned(),
            pointed: then,
        };
        // Less than then is nothing new, and an id from elsewhere never points to them.
        assert!(is.is_said_of(&points(&own, Some("other-7"), &there[..1])));
        assert!(is.is_said_of(&points(&own, None, &[])));
        // Our id, and an address in it that is theirs only by now.
        assert!(!is.is_said_of(&points(&own, Some(&ours.to_uppercase()), &there)));
        assert!(!is.is_said_of(&points(&["office@example.com"], None, &there)));
        assert!(!format!("{is:?}").contains("robin"));
    }

    #[test]
    fn it_is_kept_once_of_each_and_of_the_last_ones() {
        let all = (0..KEPT + 3).fold(Vec::new(), |all, n| said(&n.to_string(), &[]).with(all));
        assert_eq!((all.len(), all[0].id.as_str()), (KEPT, "3"));
        let all = said("3", &["r.vega"]).with(all);
        assert_eq!(
            (all.len(), all.last()),
            (KEPT, Some(&said("3", &["r.vega"])))
        );
    }

    #[test]
    fn a_name_that_is_taken_out_goes_and_the_word_stays() {
        let ours = robin().as_uuid().to_string();
        let mut one = said("7", &["robin@example.com", "old@example.com", &ours]);
        one.forget_names(robin(), &["Old@example.com".to_owned()]);
        assert_eq!(one, said("7", &["old@example.com", &ours]));
    }
}
