//! Somebody new who comes by an organization's outside login (ticket 44, part 3).
//!
//! That the other server knows them opens nothing here. They hold the link of an invitation, or the login lets in
//! everybody who comes by it. And they show an address by a letter of ours, whatever address came along: only then is
//! it looked at whether somebody has it here, or had it.

use time::OffsetDateTime;

use crate::{
    InvitedThere, MeansVersion, NameParts, OutsideAccount, PersonId, ShownCode, Storage,
    UnknownAccount,
};

/// What lets somebody new in besides the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinsBy {
    /// The hash of an invitation's link. It says the address, and a link that did not come there in a letter of ours
    /// does not show that it is theirs: `shown` does, where a letter can be sent.
    Link {
        link: [u8; 32],
        shown: Option<ShownCode>,
    },
    /// Digits alone, where the login lets in everybody who comes by it.
    Digits(ShownCode),
}

/// Somebody new, with the account that they came with.
#[derive(Clone, Debug)]
pub struct NewByAccount<'a> {
    pub person: PersonId,
    pub name: String,
    pub parts: NameParts,
    pub account: &'a OutsideAccount,
    /// What the other server says, for them to tell their accounts apart by.
    pub their_address: Option<&'a str>,
    pub by: JoinsBy,
}

/// Whether somebody may join by an account, for a page. The change asks all of it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MayJoin {
    Yes {
        /// The one that they have from then on.
        address: String,
        /// What an invitation says that is taken with it.
        invited: Option<InvitedThere>,
        /// The account is theirs from before, and they come back as who they were.
        is_back: bool,
    },
    No(StaysOut),
}

/// Who somebody is once they have joined, for the session that begins then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoinedAs {
    pub person: PersonId,
    pub version: MeansVersion,
}

/// Why somebody does not join. Nothing was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaysOut {
    /// The account waits no longer: it was used, or the login was changed or turned off meanwhile.
    Over,
    /// The digits are not of this account and browser, were not typed, or are over.
    NotShown,
    /// The invitation does not work any more, or is another organization's.
    LinkOver,
    /// The login lets in nobody whom no one invited, or the organization takes no outside login.
    NotOpen,
    /// Somebody signs in here with the address, or the account was somebody's who still belongs there.
    IsKnown,
    /// The account was somebody's who does not belong there any more, and it alone does not bring them back.
    HasLeft,
    /// Somebody belonged there with the address, or does and has not shown it.
    WasThere,
    /// The app whose customers belong there takes addresses of other domains.
    WrongDomain,
}

pub trait OutsideNew: Storage {
    /// To be called once the digits were right, and only then. Gives whether it is the first time, or None when they
    /// do not count for this account.
    fn digits_to_join_were_right(
        &self,
        unknown: &UnknownAccount,
        code: ShownCode,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<bool>, Self::Error>> + Send;

    /// Changes nothing. Before somebody has shown an address it says nothing of any.
    fn may_join_by_account(
        &self,
        unknown: &UnknownAccount,
        account: &OutsideAccount,
        by: JoinsBy,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<MayJoin, Self::Error>> + Send;

    /// Makes a person who belongs to the login's organization and is connected to the account, and uses up `unknown`,
    /// the digits and the invitation: all of it or nothing. Whoever is not invited is a plain member with no app.
    ///
    /// Whoever was ended there, is invited again and has nothing but this account comes back as the person they were.
    /// Whoever has anything else signs in with that: a login that its organization runs takes nothing of theirs away.
    fn join_by_account(
        &self,
        unknown: &UnknownAccount,
        new: &NewByAccount<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Result<JoinedAs, StaysOut>, Self::Error>> + Send;
}
