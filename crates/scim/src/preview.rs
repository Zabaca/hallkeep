//! What would be done, before anything is.

use std::fmt;

use hallkeep_core::MembershipId;
use hallkeep_core::provisioning::{Kind, Who};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{AccountId, AppAccount, Closing, Fault, Profile};

/// All that would be done in an app, and what is left alone. It can be kept, and shown again as it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    /// One for each person who was asked about, in that order.
    pub steps: Vec<(MembershipId, Step)>,
    /// There, and nobody's here. They are only shown: no step is about one of them.
    pub not_known: Vec<AppAccount>,
    /// Accounts that the app counts and that were not read: one without an id, or one that it left out.
    pub unread: usize,
    /// Accounts that its list leaves out, and that are there when they are asked for by their id. Such a
    /// list may leave out others too.
    pub left_out: Vec<AccountId>,
    /// Of all that stands here, the app's address, its ways and what closing is.
    pub print: Print,
}

/// What a preview says, as SHA-256. Whoever says yes says it to this.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Print(pub(crate) [u8; 32]);

impl Print {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for Print {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Print {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// What is to be done for one person. It holds the account as it was read, so that taking the step can
/// tell whether it still is so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// The account is as it should be. `by` says how it is known. Taking it reads the account once more,
    /// and the caller keeps its id.
    Matched {
        account: AppAccount,
        by: By,
        strange: Vec<StrangeAddress>,
    },
    /// There is none.
    Make(Profile),
    Change {
        account: AppAccount,
        by: By,
        /// Never empty. That a closed account is opened again is one of them.
        differences: Vec<Difference>,
        strange: Vec<StrangeAddress>,
    },
    Close {
        account: AppAccount,
        by: By,
        strange: Vec<StrangeAddress>,
        /// What closing was when this was worked out. A yes to the one is none to the other.
        how: Closing,
    },
    /// They should have none, and none that is open is known.
    Nothing,
    /// None is made for them: this one has their address or their name, and somebody has said that it is not theirs.
    NotTheirs(AppAccount),
    /// It cannot be told whose account it is. Only this person is left alone: the others go on.
    Unclear(Unclear),
}

impl Step {
    /// The account that is there, where one is.
    pub fn account(&self) -> Option<&AppAccount> {
        match self {
            Self::Matched { account, .. }
            | Self::Change { account, .. }
            | Self::Close { account, .. } => Some(account),
            Self::Make(_) | Self::Nothing | Self::NotTheirs(_) | Self::Unclear(_) => None,
        }
    }

    /// The same, and the one that somebody has to look at first.
    pub fn asks_about(&self) -> Option<&AppAccount> {
        match self {
            Self::Unclear(
                Unclear::AnotherId(account)
                | Unclear::NoLongerFits(account)
                | Unclear::SomebodyElses { account, .. },
            )
            | Self::NotTheirs(account) => Some(account),
            Self::Unclear(Unclear::SeveralPeople { account, .. }) => account.as_ref(),
            step => step.account(),
        }
    }

    /// The addresses in that account that are not known as this person's. They are said wherever the step is,
    /// also where it does not wait.
    pub fn strange(&self) -> &[StrangeAddress] {
        match self {
            Self::Matched { strange, .. }
            | Self::Change { strange, .. }
            | Self::Close { strange, .. } => strange,
            Self::Make(_) | Self::Nothing | Self::NotTheirs(_) | Self::Unclear(_) => &[],
        }
    }

    /// Whether a person has to say yes to this step by itself. After the first preview nobody looks at each
    /// step any more, so whoever takes them by itself asks this first. It waits
    ///
    /// - when nothing in the account says that it is theirs: it has no id of ours, and only an address leads
    ///   to it, or an id of the app's that was kept and that no longer counts;
    /// - when something would be written over or deleted, and the account has an address that is not known as
    ///   theirs ([`StrangeAddress`]), whatever id is in it. Somebody in the app may have handed it on.
    ///
    /// With our id in it an account is closed all the same, since that can be taken back, and it is theirs who
    /// should no longer be in there. Without our id that waits too.
    pub fn waits_for_a_person(&self) -> bool {
        let is_strange = !self.strange().is_empty();
        match self {
            Self::Matched { by, .. } => *by == By::Address,
            Self::Change { by, .. } => *by == By::Address || is_strange,
            Self::Close { by, how, .. } => {
                let says_whose = *by == By::ExternalId && *how == Closing::Deactivate;
                *by == By::Address || is_strange && !says_whose
            }
            Self::Make(_) | Self::Nothing | Self::NotTheirs(_) | Self::Unclear(_) => false,
        }
    }

    /// Under what it is shown, which says whether the yes to a whole preview is one to this.
    pub fn kind(&self) -> Kind {
        if self.waits_for_a_person() && !self.strange().is_empty() {
            return Kind::Asks;
        }
        match self {
            Self::Unclear(_) => Kind::Asks,
            Self::Make(_) => Kind::Make,
            Self::Matched { by, .. } | Self::Change { by, .. } if *by == By::Address => Kind::Match,
            Self::Change { .. } => Kind::Change,
            Self::Matched { .. } | Self::Nothing => Kind::Fits,
            Self::NotTheirs(_) => Kind::AddressTaken,
            Self::Close { how, .. } if *how == Closing::Delete => Kind::Delete,
            Self::Close { .. } => Kind::TurnOff,
        }
    }
}

/// What a person has to do before anything more is done about somebody's account. It is kept with the account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Waits {
    /// Say yes to this step, or put right in the app whose account it is.
    Step(Step),
    /// Look in the app. They should have none, and one may have been made for them that is not known. This one has
    /// their address, where one was found.
    MayBeThere(Option<AppAccount>),
    /// The app does not do it, and will not when it is asked again.
    Refused(Undone),
    /// It could not be done for a day.
    GivenUp(Undone),
    /// They show that their address is theirs. Until then the app may not be told of them, and nothing is asked of it.
    /// The step is what stood here before, so that the account in it is not forgotten.
    NotTold { step: Option<Step> },
    /// Nothing: a person has said yes to this step. It counts until then, in seconds since 1970, and for as long as
    /// the step is still the one to do ([`App::is_agreed`](crate::App)).
    Agreed { step: Step, until: i64 },
}

/// What was not done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Undone {
    pub why: String,
    /// The step that a person was asked about before, or had said yes to. The store keeps it here, so that the account in
    /// it is not forgotten.
    #[serde(default)]
    pub step: Option<Step>,
    /// Somebody has had it tried again. Then whatever takes a yes is asked anew, so that it can be answered.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
}

impl From<Fault> for Undone {
    fn from(fault: Fault) -> Self {
        Self {
            why: fault.to_string(),
            step: None,
            again: false,
        }
    }
}

impl Waits {
    /// The step that a person was asked about, or has said yes to, whether or not that still counts.
    pub fn step(&self) -> Option<&Step> {
        match self {
            Self::Step(step) | Self::Agreed { step, .. } => Some(step),
            Self::Refused(undone) | Self::GivenUp(undone) => undone.step.as_ref(),
            Self::NotTold { step } => step.as_ref(),
            Self::MayBeThere(_) => None,
        }
    }

    /// The one account that a person was asked about, or has said yes to, as it was then.
    pub fn account(&self) -> Option<&AppAccount> {
        match self {
            Self::MayBeThere(account) => account.as_ref(),
            waits => waits.step()?.asks_about(),
        }
    }

    /// The step that a yes is for which counts at this moment.
    pub fn agreed(&self, now: OffsetDateTime) -> Option<&Step> {
        match self {
            Self::Agreed { step, until } if now.unix_timestamp() < *until => Some(step),
            _ => None,
        }
    }

    /// Whether a person was to look at somebody's account, or has looked. What is deleted then is what they said yes
    /// to. That the step waits for nobody by now is no such word, since nothing brings an account back.
    ///
    /// A deletion that they said yes to, and that the app refused or did not do for a day, is one that they are asked about
    /// again. Why it was not done stays beside it.
    pub fn is_for_a_person(&self) -> bool {
        match self {
            Self::Step(_) | Self::MayBeThere(_) | Self::Agreed { .. } => true,
            Self::Refused(Undone { step, .. })
            | Self::GivenUp(Undone { step, .. })
            | Self::NotTold { step } => step.as_ref().is_some_and(
                |step| matches!(step, Step::Close { how, .. } if *how == Closing::Delete),
            ),
        }
    }
}

/// An address in an account that is not known as the person's whose step this is: the app was never told it
/// for them, and it did not stand in the account when somebody said yes to it
/// ([`Person::known_as`](crate::Person::known_as)). Or somebody else shows it here by now, as an address of an
/// office goes from who leaves to who comes after. `Debug` does not show it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrangeAddress {
    /// As the app has it. What does not read as an address is in here too, and the user name or the name of
    /// an account that has no address at all, where neither is theirs.
    pub address: String,
    /// Others here whom the organization shows with this address, or has invited by it. Only they are named to
    /// anybody. Whatever else is known of an address is not said, and it is not said that something is.
    pub of: Vec<Who>,
}

impl fmt::Debug for StrangeAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "StrangeAddress(of {:?})", self.of)
    }
}

/// How an account is known to be somebody's. An account that has an id from somewhere else is nobody's here,
/// whatever else leads to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// It was theirs before, in an app that does not take our id for it, and it still has an address or
    /// the user name of theirs. That a person said yes to it once counts for as long as that is so.
    Account,
    /// It has our id for them.
    ExternalId,
    /// It has no id of ours, and it has their address, or it was theirs before and does not say so any
    /// more. Somebody who should have no account is led to one only by the latter.
    Address,
}

/// `Debug` shows which field alone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    pub field: Field,
    /// None where the app says nothing.
    pub from: Option<String>,
    pub to: String,
}

impl fmt::Debug for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Difference({:?})", self.field)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    ExternalId,
    UserName,
    /// The main address in `emails`.
    Address,
    Name,
    GivenName,
    FamilyName,
    /// Whether it is open.
    Active,
}

/// Why it cannot be told whose an account is.
///
/// Two addresses are the same as everywhere in Hallkeep: each is brought into the form that `core`'s
/// `mail_address` gives it, where a domain in another alphabet is written as `xn--`, and then capitals do
/// not count. What that takes for no address is nobody's. An account has all the addresses in `emails`, and
/// its `userName` where that is one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unclear {
    /// Several accounts have their address, or our id for them. One of them can have an id from somewhere
    /// else.
    SeveralAccounts(Vec<AccountId>),
    /// Others here have the same address, or the one account is just as much theirs: by its id, or because
    /// one of its addresses is this person's and another one is theirs. They are named, and the account where there
    /// is just one.
    SeveralPeople {
        who: Vec<Who>,
        account: Option<AppAccount>,
    },
    /// The account with their address, or the one that was theirs before, is known to be another person's
    /// here, or that of somebody who has left and whose account is still known.
    SomebodyElses { who: Who, account: AppAccount },
    /// That account has an id from somewhere else: another system looks after it, or the app gave its own id
    /// out a second time. Its `external_id` says which. It is left alone until a person says yes to it for
    /// them, which is [`App::take_over`](crate::App), or takes that id out in the app.
    AnotherId(AppAccount),
    /// The account was theirs before, in an app that does not say whose one is, and nothing in it is theirs
    /// any more. They should have none, and it cannot be made sure that this is still the one to close.
    NoLongerFits(AppAccount),
    /// The app's list leaves accounts out, and theirs may be one of them. [`App::ask_for`](crate::App) asks
    /// for the ones that are known, and [`App::look_up`](crate::App) for one person.
    LeftOut,
    /// They would get an account, but the app takes none without a first and a last name, and the organization has
    /// not said both. A name is never taken apart here: which part is which, only somebody who knows can say.
    NoFullName,
}
