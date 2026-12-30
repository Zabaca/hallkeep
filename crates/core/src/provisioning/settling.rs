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
    /// Whether the last yes about their account was to turning it off, and to no more. Then it is not deleted without a
    /// person being asked, also when that yes is over.
    pub only_off: bool,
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
    /// It cannot be told. Many customers of an app can have one address there, and then the token says whose accounts are
    /// meant. Whether others have the same ones Hallkeep does not see, and does not say. So of whoever loses the app it is
    /// asked, for as long as nobody has said that the workspace there is the organization's alone
    /// ([`OwnConnection::own_workspace`](super::OwnConnection::own_workspace)). A person may turn it off. Nobody deletes it.
    Perhaps,
    /// It cannot be told either. The app was told an address in it of somebody who had that address before the one whose it is to
    /// be, or was, and it was not made for this one while the address was theirs. Our id in it says nothing: a yes writes
    /// that into any account. The same goes for it.
    Unsure,
    Yes,
}

impl StillUsed {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Perhaps => "perhaps",
            Self::Unsure => "unsure",
            Self::Yes => "yes",
        }
    }

    /// None for a word of another version.
    pub fn from_word(word: &str) -> Option<Self> {
        let all = [Self::No, Self::Perhaps, Self::Unsure, Self::Yes];
        all.into_iter().find(|one| one.as_str() == word)
    }

    /// Whether a question about the account takes no yes with this `answer`. Where it cannot be told, it is turned off by one
    /// and not deleted.
    pub fn takes_no(self, answer: Option<YesTo>) -> bool {
        self == Self::Yes || self.is_unsure() && answer == Some(YesTo::Delete)
    }

    /// Whether a person has to say so before the account is turned off, and nobody deletes it.
    pub fn is_unsure(self) -> bool {
        matches!(self, Self::Perhaps | Self::Unsure)
    }
}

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

    /// Refusal R40. What cannot be told is turned off by a yes, and not deleted.
    #[test]
    fn what_cannot_be_told_is_deleted_by_no_yes() {
        for (used, answer, takes_no) in [
            (StillUsed::No, YesTo::Delete, false),
            (StillUsed::Unsure, YesTo::Delete, true),
            (StillUsed::Unsure, YesTo::TurnOff, false),
            (StillUsed::Perhaps, YesTo::Delete, true),
            (StillUsed::Perhaps, YesTo::TurnOff, false),
            (StillUsed::Yes, YesTo::TurnOff, true),
        ] {
            assert_eq!(used.takes_no(Some(answer)), takes_no, "{used:?} {answer:?}");
            assert_eq!(StillUsed::from_word(used.as_str()), Some(used));
        }
        assert!(StillUsed::Yes > StillUsed::Unsure && StillUsed::Perhaps > StillUsed::No);
        // That it was somebody else's says more than that nobody can see it.
        assert!(StillUsed::Unsure > StillUsed::Perhaps);
    }
}
