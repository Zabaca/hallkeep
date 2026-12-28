//! What it takes to have one person's account in an app be as it should, without anybody asking (ticket 33).

use time::OffsetDateTime;

use super::{KnownAccount, OwnConnection};
use crate::Profile;

/// How it should be for somebody in an app, read when it is needed and never before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShouldBe {
    /// They can open the app, whether or not it is turned off. Without an address in the profile there is nothing
    /// that the app may be told: then it is neither said that they have an account nor that they have none.
    Have(Profile),
    /// They have left, or cannot open it any more.
    HaveNone,
}

/// All that is known of somebody and an app at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToSettle {
    pub with: OwnConnection,
    pub should: ShouldBe,
    pub known: KnownAccount,
    /// An account was to be made for them, and nobody heard whether it was.
    pub is_unsure: bool,
    /// What a person has to do first, or has said yes to: [`Settled::waits`] of the last time.
    pub waits: Option<String>,
    /// How many things have happened that the account may have to follow. When it is another number in the end,
    /// what was read here is not how it is any more.
    pub wanted: i64,
    /// By the clock of the database.
    pub read_at: OffsetDateTime,
}

/// Which way it was settled, as it is kept. A later look at who can open the app is held against it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Have,
    HaveNone,
}

impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Have => "have",
            Self::HaveNone => "have_none",
        }
    }
}

impl ShouldBe {
    pub fn side(&self) -> Side {
        match self {
            Self::Have(_) => Side::Have,
            Self::HaveNone => Side::HaveNone,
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

/// How an account was found to be somebody's, by whoever asks nobody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found<'a> {
    /// The app made it for them just now, under this id. An app can give an id out again, so whoever had it before
    /// has none any more.
    Made(&'a str),
    /// It was there. When it is known as somebody else's, it stays theirs.
    There(&'a str),
    /// The same, and a person has said that it is theirs, with these addresses and names in it as they saw it.
    Agreed(&'a str, &'a [String]),
    /// It is there no more.
    Gone,
}
