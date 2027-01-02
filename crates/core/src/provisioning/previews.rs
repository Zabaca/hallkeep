//! What would be done in an app before anything is, as it is kept and shown, and a person's yes to it (ticket 33).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::{KnownAccount, NotTheirs, Side, StillUsed};
use crate::saml::words;
use crate::{Acting, AppId, MembershipId, Named, PreviewId, Ref, Storage};

/// How long after it was read somebody can say yes to a preview.
pub const SHOWN_FOR: Duration = Duration::hours(1);
/// How long a yes counts for an account that nobody got to yet, such as while the app does not answer. After that
/// a person is asked again.
pub const AGREED_FOR: Duration = Duration::days(1);

words!(
    /// What one line of a preview is about. They are in the order in which they are shown: first whatever waits for
    /// somebody.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    Kind {
        /// Only a person can say whose account it is, for each by itself.
        Asks = "asks",
        /// The account would be deleted. It takes a yes of its own.
        Delete = "delete",
        /// The app is looked after already and closing is deleting, so the account of somebody who has left or lost the
        /// app is deleted without a yes, as soon as it is their turn.
        DeleteAtOnce = "delete_at_once",
        /// One is made for them.
        Make = "make",
        /// One is there that has their address and nobody else's. It becomes theirs, and is opened again if it is closed.
        Match = "match",
        /// What the app says of them is another name, address or id than it should be, or it is closed.
        Change = "change",
        /// It is closed and not deleted.
        TurnOff = "turn_off",
        /// It is as it should be.
        Fits = "fits",
        /// They can open the app and none is made for them, since one has their address of which somebody has said that it is
        /// not theirs.
        AddressTaken = "address_taken",
        /// They can open the app and nothing is done, since they have not shown that their address is theirs. So the
        /// app may not be told of them. The account that is known as theirs stays as it was, and is in the line.
        NotTold = "not_told",
        /// Its person has left or lost the app, and still has it without this organization. Nothing is done with it.
        Stays = "stays",
        /// An account that somebody here has something to do with, and that is not to be theirs: they cannot open the app,
        /// or they stand under `not_told`. Nothing is done with it.
        OfOthers = "of_others",
        /// Hallkeep knows nothing of whose it is, and never touches it.
        OfNobody = "of_nobody",
    }
);

words!(
    /// What somebody says yes to.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    Part {
        /// All that needs no word of its own. After it Hallkeep looks after the accounts in the app.
        Usual = "usual",
        /// The accounts that would be deleted.
        Deletions = "deletions",
    }
);

impl Kind {
    /// Whether an account of somebody who should have none would be closed, or somebody asked about it.
    pub fn is_of_an_open_one(self) -> bool {
        matches!(
            self,
            Self::Asks | Self::Delete | Self::DeleteAtOnce | Self::TurnOff
        )
    }

    /// Whether the account is not as it should be, and it waits for nobody that it is put right.
    pub fn is_put_right(self) -> bool {
        matches!(
            self,
            Self::DeleteAtOnce | Self::Make | Self::Change | Self::TurnOff
        )
    }
}

impl Part {
    pub fn covers(self, kind: Kind) -> bool {
        match self {
            Self::Usual => matches!(
                kind,
                Kind::Make | Kind::Match | Kind::Change | Kind::TurnOff | Kind::Fits
            ),
            Self::Deletions => kind == Kind::Delete,
        }
    }
}

/// Somebody who can open the app, or whose account there is known, as an app's list is held against them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToRead {
    pub known: KnownAccount,
    /// The app's ids of the accounts that were known as theirs when it was connected before.
    pub had: Vec<String>,
    /// The address that the organization shows for them, also once they have left.
    pub shown: String,
    pub side: Side,
    pub name: String,
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    /// None when they have not said that it is theirs, so that the app may not be told.
    pub address: Option<String>,
    /// What the app hears as their name at sign-in, where that is not their address.
    pub name_there: Option<String>,
    /// What a person has to do first, or has said yes to: [`Settled::waits`](super::Settled::waits) of the last time.
    pub waits: Option<String>,
    /// As [`ToSettle`](super::ToSettle) has it.
    pub only_off: bool,
}

/// One line of a preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// None for an account that is in nobody's step.
    pub member: Option<(MembershipId, Side)>,
    pub kind: Kind,
    /// JSON of the crate `scim`'s, which the store does not look into: the step, or the account and who here has to
    /// do with it.
    pub step: Option<String>,
    /// Whether somebody still uses the account all the same, or can. Then nothing is done with it, or a person is asked.
    pub used: StillUsed,
    /// The accounts of which it was known, when this was worked out, that they are not this person's. When somebody has
    /// said so of another one since, the line is old.
    pub not_theirs: Vec<NotTheirs>,
}

/// All that was worked out from one reading of an app's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPreview {
    pub print: [u8; 32],
    /// The person or the agent who asked for it. None when Hallkeep looked by itself.
    pub asked_by: Option<Uuid>,
    pub unread: u32,
    pub left_out: Vec<String>,
    pub lines: Vec<Line>,
}

/// What was shown of an app. Nothing in one ever changes, so the id says what a yes is to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub id: PreviewId,
    pub asked_by: Option<Uuid>,
    pub made_at: OffsetDateTime,
    /// How many there are of each kind, where there are any.
    pub counts: BTreeMap<Kind, u32>,
    /// Of how many of each kind somebody had said that an account in it is not theirs ([`ShownLine::is_denied`]), where
    /// there are any.
    pub denied: BTreeMap<Kind, u32>,
    /// Accounts that the app counts and does not show.
    pub unread: u32,
    /// How many accounts that are known its list leaves out. It may leave out others too.
    pub left_out: u32,
    /// Who said yes to it, a person or an agent for whom a person did, and when.
    pub agreed: Option<(Uuid, OffsetDateTime)>,
    /// When somebody said yes to its deletions, which is a yes of its own.
    pub deletions_agreed_at: Option<OffsetDateTime>,
}

/// The last look at the accounts in an app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub last: Option<Preview>,
    pub under_way: Option<UnderWay>,
    /// None as soon as another one is asked for, or an app's list was read since.
    pub ended: Option<Ended>,
}

/// A list that somebody asked for and that was given up, since a day went by without it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    pub at: OffsetDateTime,
    /// Why it did not come to anything the last time.
    pub why: String,
}

/// A list that somebody asked for and that is not read yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnderWay {
    pub since: OffsetDateTime,
    /// Why it did not come to anything the last time. It is tried again.
    pub trouble: Option<String>,
}

/// One line as it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownLine {
    /// Where it stands. The next page begins after the last one.
    pub place: u32,
    pub member: Option<Named<MembershipId>>,
    /// Theirs here, as the organization shows it.
    pub address: Option<String>,
    pub kind: Kind,
    /// Everybody else here whom it names.
    pub others: Vec<Named<MembershipId>>,
    /// As in [`Line::used`].
    pub used: StillUsed,
    /// Whether somebody had said of an account in it that it is not theirs. A yes takes that back.
    pub is_denied: bool,
    /// The same JSON. None for an agent, which gets no address out of an app that nobody here wrote.
    pub step: Option<String>,
}

/// What would be done in an app, for whoever reads it and says yes.
pub trait Previews: Storage {
    /// Has the app's list read, for somebody who wants to see what would be done. One that is asked for already does
    /// for them too: when it waits to be tried again, it is tried now, though no sooner after the last time that somebody
    /// asked than a new one would be ([`pause_for_new_after`](crate::pause_for_new_after)). It changes nothing, so it is in no log; who asked stands in the preview.
    fn ask_for_preview(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// The last preview of an app, and whether another one is on its way.
    fn last_look(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<Look, Self::Error>> + Send;

    /// The lines of a preview from this place on, of this kind alone if one is given. An agent gets those of the people
    /// here, without what the app has of them, and of all other accounts no more than how many there are.
    fn preview_lines(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        id: PreviewId,
        kind: Option<Kind>,
        from: u32,
        limit: u16,
    ) -> impl Future<Output = Result<Vec<ShownLine>, Self::Error>> + Send;

    /// Somebody's yes to a part of what was shown. After the first one the accounts are looked after. Each step that
    /// it covers is done once if it is still right by then, within [`AGREED_FOR`].
    ///
    /// Nothing is agreed to when the preview is not how it is any more:
    /// [`PreviewOld`](super::ProvisioningFailure::PreviewOld).
    fn agree_to_preview(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        id: PreviewId,
        part: Part,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refusal R40. The yes to the whole is none to what somebody has to look at, nor to deleting, and nothing is ever
    /// a yes to an account of somebody else.
    #[test]
    fn a_yes_covers_what_it_names_and_nothing_else() {
        let covered = |part: Part| {
            let kinds = Kind::ALL.iter().filter(|kind| part.covers(**kind));
            kinds.map(|kind| kind.as_str()).collect::<Vec<_>>()
        };
        let usual = ["make", "match", "change", "turn_off", "fits"];
        assert_eq!(covered(Part::Usual), usual);
        assert_eq!(covered(Part::Deletions), ["delete"]);
    }
}
