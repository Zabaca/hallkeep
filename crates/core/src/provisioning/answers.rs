//! Accounts in an app that wait for a person by name, and the yes to them (ticket 33).

use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::StillUsed;
use crate::saml::words;
use crate::{Acting, AppId, EntryId, MembershipId, Named, Ref, Role, Storage};

/// For how many somebody can say yes at once, when it is the same for all of them.
pub const ANSWERED_AT_ONCE: usize = 100;

words!(
    /// What a yes to somebody's account means.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    YesTo {
        /// It is theirs, with all addresses that are in it, and is kept as it should be from now on.
        Theirs = "theirs",
        /// The same for one that another system looks after, or that was somebody's who has left: our id takes the place of
        /// the one in it, where the app lets it.
        TakeOver = "take_over",
        /// The same for one that is known as somebody else's here, who has it no more after that.
        HandOver = "hand_over",
        /// It is theirs, and is closed.
        TurnOff = "turn_off",
        /// It is theirs, and is deleted for good.
        Delete = "delete",
        /// It is not theirs, and nothing is done in the app. This is said instead of a yes, and no question has it as what a
        /// yes would mean.
        NotTheirs = "not_theirs",
    }
);

/// Which question somebody has read, as SHA-256 of what is kept of it. With anything in it changed it is another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read(pub [u8; 32]);

/// What took an app from somebody, as the log has it: one group that was removed can be behind many who wait at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub entry: EntryId,
    pub at: OffsetDateTime,
    /// One of [`Event::KINDS`](crate::Event::KINDS).
    pub kind: String,
    /// The group that led them to the app, where it was by one.
    pub group: Option<String>,
    /// Who did it, by the name they had then.
    pub by: Option<String>,
}

/// Somebody whose account waits for a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub member: Named<MembershipId>,
    /// Theirs here, as the organization shows it.
    pub address: Option<String>,
    pub since: OffsetDateTime,
    /// What a yes would mean. None where nobody can say it here: something has to be put right in the app first.
    pub answer: Option<YesTo>,
    /// Somebody else here is asked whether the same account is theirs, and until that is answered nobody has it deleted.
    pub comes_after: bool,
    /// Whether it is about one account. Then somebody can say that it is not theirs, also where no yes is taken.
    pub names_one: bool,
    /// Whether it names somebody else here. Then it is answered by itself, by whoever has read both names.
    pub is_alone: bool,
    /// Whether somebody had said of an account in it that it is not theirs. A yes takes that back.
    pub is_denied: bool,
    /// The lowest role that can say the yes: it reaches everybody whom the question names, also as they were when they left.
    pub needs: Role,
    /// Of somebody who should have none. None where the log does not say.
    pub lost: Option<Lost>,
    /// Whose the account was here until now, whom a yes takes it from, or whose id is in it and who has left.
    pub had_by: Option<Named<MembershipId>>,
    /// Everybody else here whom the question names: who has the same address, or one that is in the account.
    pub others: Vec<Named<MembershipId>>,
    /// Whether somebody still uses the account without this organization: whose it is or was, or whose address is in it. Who
    /// it is, and whether they belong here, is not said beyond the names above. None where the question names no single
    /// account and nothing is known: that nobody uses them is not said then.
    pub used: Option<StillUsed>,
    pub read: Read,
    /// JSON of the crate `scim`'s `Waits`. None for an agent, which gets no address out of an app that nobody here
    /// wrote.
    pub waits: Option<String>,
}

impl Waiting {
    /// Whether no yes counts ([`ProvisioningFailure::StillUsed`](super::ProvisioningFailure::StillUsed)).
    pub fn takes_no_yes(&self) -> bool {
        self.used.is_some_and(|used| used.takes_no(self.answer))
    }
}

/// Which account it is that somebody is asked about, as the app shows it, for whoever says yes to what an agent asks for.
/// The log does not have it, and no agent is told it: nobody here wrote it. `Debug` shows whose it is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountShown {
    pub member: MembershipId,
    /// The app's own id of it.
    pub id: String,
    pub name: Option<String>,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub addresses: Vec<String>,
    /// What stands in it and is not known as theirs: some of the addresses, or the user name or the name where it has no
    /// address.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strange: Vec<String>,
}

/// Whose accounts wait for a person, for whoever reads it and says yes by name.
pub trait AsksPeople: Storage {
    /// Those who have waited longest first, after this one of the page before.
    fn accounts_that_wait(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        after: Option<(OffsetDateTime, MembershipId)>,
        limit: u16,
    ) -> impl Future<Output = Result<Vec<Waiting>, Self::Error>> + Send;

    /// Somebody's yes to the accounts of these people, each as it was read. It counts for
    /// [`AGREED_FOR`](super::AGREED_FOR), and only as long as the account is as it was. What somebody has said of the same
    /// account for another person before counts no more. It is a question again, since a deletion that has waited for a
    /// person's word is never done without one.
    ///
    /// All of them or none: [`QuestionOld`](super::ProvisioningFailure::QuestionOld),
    /// [`OneByOne`](super::ProvisioningFailure::OneByOne) and [`StillUsed`](super::ProvisioningFailure::StillUsed). It takes
    /// a role that reaches that of everybody whom it names: whoever has somebody's account in an app is them there.
    fn agree_to_accounts(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        whom: &[(MembershipId, Read)],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Somebody's word that the one account in this question is not this person's, as it was read. The question is over and
    /// nothing is done in the app. Whatever says that it is known as theirs goes, and the same is asked anew only when
    /// something in the account points to them that did not ([`NotTheirs`](super::NotTheirs)).
    ///
    /// It takes the role that a yes to the question takes, and is refused as that is, but for
    /// [`StillUsed`](super::ProvisioningFailure::StillUsed): whoever uses the account keeps it.
    fn say_not_theirs(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        whom: (MembershipId, Read),
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

impl fmt::Debug for AccountShown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AccountShown({:?})", self.member)
    }
}
