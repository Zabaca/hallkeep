//! What it takes to have one person's account in an app be as it should, without anybody asking (ticket 33).

use time::{Duration, OffsetDateTime};

use super::{KnownAccount, OwnConnection, YesTo};
use crate::MembershipId;
use crate::Profile;

/// How it should be for somebody in an app, read when it is needed and never before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShouldBe {
    /// They can open the app, whether or not it is turned off. Without an address in the profile there is nothing
    /// that the app may be told: then it is neither said that they have an account nor that they have none.
    Have(Profile),
    /// They have left, or cannot open it any more.
    HaveNone,
    /// The same, and they have the app without this organization as well: through another one, or as a customer. The app
    /// knows them by one id whichever way they come, so it is one account, and it stays as it is. Which way that is, is
    /// told to nobody.
    Stays,
}

/// All that is known of somebody and an app at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToSettle {
    pub with: OwnConnection,
    pub should: ShouldBe,
    pub known: KnownAccount,
    /// The app's ids of the accounts that were known as theirs when it was connected before.
    pub had: Vec<String>,
    /// The address that the organization shows for them, also once they have left.
    pub shown: String,
    /// Since when an account was to be made for them of which nobody has heard whether it was.
    pub unsure_since: Option<OffsetDateTime>,
    /// What a person has to do first, or has said yes to: [`Settled::waits`] of the last time.
    pub waits: Option<String>,
    /// How many things have happened that the account may have to follow. When it is another number in the end,
    /// what was read here is not how it is any more.
    pub wanted: i64,
    /// By the clock of the database.
    pub read_at: OffsetDateTime,
}

/// How long an app can take to make an account that nobody waits for any more. That none is there says something only
/// after it.
pub const MADE_LATE: Duration = Duration::minutes(10);

impl ToSettle {
    /// Whether what is about to be done is still the thing to do, when this is read once more right before it. A yes counts
    /// only while it is kept, and what somebody has said of the same account for another person is something that has
    /// happened. Addresses that the app was told meanwhile were told by whoever asks.
    pub fn is_still(&self, now: &Self) -> bool {
        let known = |of: &Self| (of.known.id.clone(), of.known.other_id.clone());
        self.with == now.with
            && self.should == now.should
            && self.waits == now.waits
            && self.wanted == now.wanted
            && known(self) == known(now)
    }

    /// Whether an account that was to be made for them can still come, though none was there when it was looked.
    pub fn can_come_late(&self) -> bool {
        self.unsure_since
            .is_some_and(|since| self.read_at < since + MADE_LATE)
    }
}

/// Which way it was settled, as it is kept. A later look at who can open the app is held against it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Have,
    HaveNone,
    Stays,
}

impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Have => "have",
            Self::HaveNone => "have_none",
            Self::Stays => "stays",
        }
    }
}

impl ShouldBe {
    pub fn side(&self) -> Side {
        match self {
            Self::Have(_) => Side::Have,
            Self::HaveNone => Side::HaveNone,
            Self::Stays => Side::Stays,
        }
    }
}

/// How it ended. The two are JSON of the crate `scim`'s, and the store does not look into them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settled {
    pub side: Side,
    /// The account as the app said last that it is.
    pub account: Option<String>,
    /// What a person has to do first. Nobody looks again by themselves until something changes here.
    pub waits: Option<String>,
}

/// An account as the app shows it, of which it is asked whether somebody still uses it.
#[derive(Clone, Copy)]
pub struct AccountThere<'a> {
    /// None where it is not known which one it is.
    pub id: Option<&'a str>,
    /// Every address in it, and its user name.
    pub addresses: &'a [String],
}

/// Whether somebody still uses an account in an app without this organization. Of two answers the later one here counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StillUsed {
    No,
    /// It cannot be told. The app was told an address in it of somebody who had that address before the one whose it is to
    /// be, or was, and it was not made for this one while the address was theirs. Our id in it says nothing: a yes writes
    /// that into any account. A person may turn it off. Nobody deletes it.
    Unsure,
    /// It cannot be told either. Its person has an app of another organization at the same place, and nothing says whether
    /// the accounts there are the same ones ([`are_one_workspace`]). The same goes for it.
    PerhapsElsewhere,
    Yes,
}

impl StillUsed {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Unsure => "unsure",
            Self::PerhapsElsewhere => "perhaps_elsewhere",
            Self::Yes => "yes",
        }
    }

    /// None for a word of another version.
    pub fn from_word(word: &str) -> Option<Self> {
        let all = [Self::No, Self::Unsure, Self::PerhapsElsewhere, Self::Yes];
        all.into_iter().find(|one| one.as_str() == word)
    }

    /// Whether a question about the account takes no yes with this `answer`. Where it cannot be told, it is turned off by one
    /// and not deleted.
    pub fn takes_no(self, answer: Option<YesTo>) -> bool {
        self == Self::Yes || self.is_unsure() && answer == Some(YesTo::Delete)
    }

    /// Whether a person has to say so before the account is turned off, and nobody deletes it.
    pub fn is_unsure(self) -> bool {
        matches!(self, Self::Unsure | Self::PerhapsElsewhere)
    }
}

/// Somebody whom two connections at one place know, as one of them does.
#[derive(Clone)]
pub struct KnownThere {
    /// The app's own id of their account.
    pub id: String,
    /// What the app was told of them, the last one last.
    pub known_as: Vec<String>,
    /// Their address in the organization, and our ids for them.
    pub ours: Vec<String>,
}

/// What somebody whom two connections at one place know says of whether these lead to the same accounts. Many customers of
/// an app can have one address there, and then the token says whose accounts are meant. None when it says nothing.
///
/// The same id says that they do, unless it can be the same by chance or because the app makes it from what it is told.
/// Different ids say that they do not where both were told the same address, since no two accounts of one customer have it.
pub fn are_one_workspace(here: &KnownThere, there: &KnownThere) -> Option<bool> {
    if here.id != there.id {
        let told = |one: &KnownThere| super::compared(one.known_as.last()?);
        let is_same = told(here).is_some_and(|address| told(there) == Some(address));
        return is_same.then_some(false);
    }
    let id = here.id.to_lowercase();
    let is_long = id.chars().count() >= SAYS_SOMETHING;
    let names = [here, there]
        .into_iter()
        .flat_map(|one| one.known_as.iter().chain(&one.ours));
    let is_made_of = |name: &String| {
        let name = name.to_lowercase();
        let before = name.split_once('@').map(|(before, _)| before.to_owned());
        let bare = name.replace('-', "");
        let mut parts = [Some(name), before, Some(bare)].into_iter().flatten();
        parts.any(|part| part.chars().count() > 2 && id.contains(&part))
    };
    let is_random =
        is_long && id.chars().any(char::is_alphabetic) && !names.into_iter().any(is_made_of);
    is_random.then_some(true)
}

/// A shorter id can be the same at two customers of an app by chance.
const SAYS_SOMETHING: usize = 8;

/// How an account was found to be somebody's, by whoever asks nobody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found<'a> {
    /// The app made it for them just now, under this id, and says so. An app can give an id out again, so whoever had it
    /// before has none any more.
    Made(&'a str),
    /// It was there. When it is known as somebody else's, it stays theirs.
    There(&'a str),
    /// The same, and a person has said that it is theirs, with these addresses and names in it as they saw it.
    Agreed(&'a str, &'a [String]),
    /// The same for one with this id from somewhere else in it, which the app never takes out.
    AgreedWith(&'a str, &'a [String], &'a str),
    /// The same for one that is this other person's until now, with the id from somewhere else that stays in it.
    HandedOver(&'a str, &'a [String], Option<&'a str>, MembershipId),
    /// It is there no more.
    Gone,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refusal R40. An id says that two connections lead to the same accounts only where it cannot be the same by chance, and is
    /// not made of what the app is told of its person.
    #[test]
    fn only_an_id_that_says_something_tells_one_workspace() {
        let ours = "01a2c346-7c9c-7108-a25f-cc20b1cd0611";
        let one = |id: &str, known_as: &[&str]| KnownThere {
            id: id.to_owned(),
            known_as: known_as.iter().map(ToString::to_string).collect(),
            ours: vec!["robin.lee@example.com".to_owned(), ours.to_owned()],
        };
        let told = &["r.lee", "robin@example.com"][..];
        for (here, there, is) in [
            ("U07QK3ZP9XA", "U07QK3ZP9XA", Some(true)),
            // Anybody's at another customer.
            ("12345678901", "12345678901", None),
            ("U07QK3Z", "U07QK3Z", None),
            // Made of what the app was told, so the same at each customer.
            ("robin@example.com", "robin@example.com", None),
            ("user-Robin@Example.com", "user-Robin@Example.com", None),
            ("employee-robin-1", "employee-robin-1", None),
            ("name:r.lee:a", "name:r.lee:a", None),
            ("robin.lee@example.com", "robin.lee@example.com", None),
            (ours, ours, None),
            (
                "x01A2C3467C9C7108A25FCC20B1CD0611",
                "x01A2C3467C9C7108A25FCC20B1CD0611",
                None,
            ),
            // No two accounts of one customer have one address.
            ("U07QK3ZP9XA", "U99AAAAAAAA", Some(false)),
            ("1", "2", Some(false)),
        ] {
            let is_one = are_one_workspace(&one(here, told), &one(there, told));
            assert_eq!(is_one, is, "{here} {there}");
        }
        // Of two addresses, or of none, different ids say nothing: one person can have two accounts at one customer.
        for known in [&["robin@home.example.com"][..], &[], &["r.lee"]] {
            let is_one = are_one_workspace(&one("U07QK3ZP9XA", told), &one("U99AAAAAAAA", known));
            assert_eq!(is_one, None, "{known:?}");
        }
        let nobody = |id| one(id, &[]);
        assert_eq!(
            are_one_workspace(&nobody("U07QK3ZP9XA"), &nobody("U99AAAAAAAA")),
            None
        );
    }

    /// Refusal R40. What cannot be told is turned off by a yes, and not deleted.
    #[test]
    fn what_cannot_be_told_is_deleted_by_no_yes() {
        for (used, answer, takes_no) in [
            (StillUsed::No, YesTo::Delete, false),
            (StillUsed::Unsure, YesTo::Delete, true),
            (StillUsed::Unsure, YesTo::TurnOff, false),
            (StillUsed::PerhapsElsewhere, YesTo::Delete, true),
            (StillUsed::PerhapsElsewhere, YesTo::TurnOff, false),
            (StillUsed::Yes, YesTo::TurnOff, true),
        ] {
            assert_eq!(used.takes_no(Some(answer)), takes_no, "{used:?} {answer:?}");
            assert_eq!(StillUsed::from_word(used.as_str()), Some(used));
        }
        assert!(StillUsed::Yes > StillUsed::PerhapsElsewhere && StillUsed::Unsure > StillUsed::No);
    }
}
