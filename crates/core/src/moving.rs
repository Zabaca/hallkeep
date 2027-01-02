//! Coming from another login server: who somebody was there, and an owner's one yes to all that comes (tickets
//! 31 and 36).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Acting, ApprovalFailure, Management, MembershipId, MoveId, Named, PersonId, Rules};

/// How long what would be brought is kept. In that time an owner says yes to it and it is brought.
pub const MOVE_LASTS: Duration = Duration::days(1);
/// How long a password that was brought opens something here before it was used once, unless whoever brings it
/// says another time.
pub const UNUSED_PASSWORD_LASTS: Duration = Duration::days(90);

/// What would be brought, before anybody said yes to it.
#[derive(Clone, Debug)]
pub struct NewMove {
    pub id: MoveId,
    /// SHA-256 over what is to come: the people, what each app calls them, and of each password its form and the
    /// moment it was set. The yes is to this and to nothing else. Never over a hash or a key, since it is kept,
    /// and whoever reads it could try passwords against it.
    pub print: [u8; 32],
    /// What the page shows, as one JSON object. Never a hash or a key: it is kept as it is.
    pub shown: String,
}

/// A move as an owner reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub id: MoveId,
    pub print: [u8; 32],
    pub shown: String,
    pub made_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub agreed: Option<(Named<MembershipId>, OffsetDateTime)>,
}

/// What an owner is shown before the yes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveShown {
    pub of: Move,
    /// Whether they signed in lately enough to say yes, or what they are to do first.
    pub lately: Result<(), ApprovalFailure>,
    /// By which everybody who comes signs in here.
    pub rules: Rules,
}

/// The one yes to all that comes, for the page that asks for it.
pub trait Moves: Management {
    /// For an owner alone.
    fn move_shown(
        &self,
        by: &Acting,
        id: MoveId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<MoveShown, Self::Error>> + Send;

    fn agree_to_move(
        &self,
        by: &Acting,
        id: MoveId,
        print: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// Somebody who comes.
#[derive(Debug)]
pub struct Comes {
    /// A new id, or the one they came with before. What is sealed for them is sealed for this one.
    pub person: PersonId,
    pub id_there: String,
    /// What they signed in as there.
    pub name_there: String,
    pub name: String,
    /// It signs them in from then on, by the word of the owner. No app is told it before they say themselves that
    /// it is theirs.
    pub address: String,
    pub password: Option<ComesPassword>,
}

/// The password that somebody had there. It is wiped when it goes, and there is no second one.
pub struct ComesPassword {
    pub hash: Zeroizing<String>,
    /// When they chose it.
    pub since: OffsetDateTime,
    /// When upkeep ends it, unless it was used by then.
    pub unused_until: OffsetDateTime,
    pub beside: Beside,
}

/// What was asked for there beside the password.
pub enum Beside {
    Nothing,
    /// The digits of an app, under a key that is sealed for this step of this person.
    Digits {
        id: Uuid,
        sealed: Vec<u8>,
    },
    /// Something that cannot come. Then the password does not either: alone it would open here what it did not
    /// open there.
    Other,
}

impl fmt::Debug for ComesPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ComesPassword")
    }
}

/// Whether an app can know somebody by this id. As the table has it.
pub fn can_be_called(called: &str) -> bool {
    (1..=255).contains(&called.len())
        && called.bytes().all(|byte| (b' '..=b'~').contains(&byte))
        && called.trim() == called
}

/// A member of whom it is asked whether an app would know them again.
#[derive(Clone, PartialEq, Eq)]
pub struct AskedAgain {
    pub person: MembershipId,
    /// None for somebody who was not found there. Then it is only said whether they came from there.
    pub there: Option<ToldThere>,
}

/// What another login server tells an app of somebody today.
#[derive(Clone, PartialEq, Eq)]
pub struct ToldThere {
    /// Who has their address there now, as that server numbers its people. It can be somebody else than it was.
    pub person_there: String,
    pub id: String,
    /// The sign-in name that the app is told of them there, if it is told one.
    pub sign_in_name: Option<String>,
}

/// Whether an app would know somebody again who comes from here, by what another login server tells it of them.
/// Of each who was asked about, in their order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllKnownAgain {
    pub each: Vec<KnownAgain>,
    /// As [`MoveRefused::ServedOthers`] says it. Until then nobody of whom no id is kept gets one.
    pub no_ids_until: Option<OffsetDateTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnownAgain {
    /// It is told the same from here, and of the same person.
    Same,
    /// They came from there as somebody else than has their address there now. So nothing else can be said of them.
    SomebodyElse,
    /// Another one is kept. By this organization's own sign-ins the app was not told it yet.
    Another,
    /// None is kept, and by this organization's own sign-ins the app was told nothing of them yet.
    NoneKept,
    /// The app was told of them through this organization already, and by another one. That stays.
    ToldAlready,
    /// The same, and with another sign-in name than they have there by now. That name stays when the app is added
    /// anew too, since the one before may still be told it.
    ToldAnotherName,
    /// Nothing was sent of them, and they came from there. So the app may know them by something.
    FromThere,
    /// Nothing was sent of them, and they never came from there.
    OnlyHere,
}

impl KnownAgain {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::SomebodyElse => "somebody_else",
            Self::Another => "another",
            Self::NoneKept => "none_kept",
            Self::ToldAlready => "told_already",
            Self::ToldAnotherName => "told_another_name",
            Self::FromThere => "from_there",
            Self::OnlyHere => "only_here",
        }
    }
}

/// As whom an app knows somebody who came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdAtApp {
    pub called: String,
    /// What they signed in as there, when the app was told it and goes on being told it.
    pub login: Option<String>,
}

/// What would come of keeping the ids of an app, for everybody at once and before any is kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdsLookedAt {
    /// Those whose id is kept already, by their ids there.
    pub kept: BTreeSet<String>,
    /// Those who get an id that another of these lets go of, or let go of one: they are kept in one change. The app
    /// was never told what they let go of.
    pub together: BTreeSet<String>,
    pub refused: BTreeMap<String, MoveRefused>,
}

/// Of those who came from another login server and have access to an app, how many it would not know again. They are the
/// numbers of [`KnownAgain`], as far as this server knows them alone: whether an id that is kept is still the one
/// there, only the other one says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdsMissing {
    /// No id is kept, and one still can be.
    pub missing: usize,
    /// They opened it from here before one was kept, so it has them as somebody new.
    pub told: usize,
    pub of: usize,
    /// Nobody at all has access to it yet, so these are all who came: each can get it once it has a secret.
    pub before_access: bool,
    /// No id is kept for it before then: it was open to another organization a short while ago.
    #[serde(default)]
    pub not_before: Option<OffsetDateTime>,
}

impl IdsMissing {
    /// How many it knows again.
    pub fn known(self) -> usize {
        self.of.saturating_sub(self.missing + self.told)
    }

    /// Whether it gets no secret like this. Of an app that nobody is known to again it can still be put right for
    /// those who have not opened it, unless more have: then it is in use, and most likely never was elsewhere.
    pub fn is_to_be_put_right(self) -> bool {
        self.known() == 0 && self.missing > 0 && self.missing >= self.told
    }

    /// Whether there is something to say of it. Of an app that all opened from here there is not.
    pub fn is_something(self) -> bool {
        self.missing > 0 || (self.told > 0 && self.known() > 0)
    }
}

/// What came of bringing somebody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brought {
    New(MembershipId),
    /// They were a member already, by the same address. Nothing of theirs was brought but who they were there.
    WasHere(MembershipId),
    /// An earlier run brought them. When they never signed in here, their password is now the one that they have
    /// there today, or none.
    Again(MembershipId),
}

/// Why nothing was brought. Each is for whoever runs the move at the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MoveRefused {
    #[error(
        "No owner has said yes to this move, or it was looked at over a day ago. Look again, and ask for a new yes."
    )]
    NotAgreed,
    #[error(
        "Something is not as it was when the owner said yes. Look again, and ask for a yes to how it is now."
    )]
    Changed,
    #[error(
        "Somebody has shown that this address is theirs, and it is that of no member here. Invite them instead. An app may take them for somebody new, and one that knows people by their address for whoever had it before."
    )]
    BelongsElsewhere,
    #[error(
        "It is the address of a member here, and it is not shown that it is theirs. Ask them to sign in and to say so, which takes a letter. If they typed it here themselves and you know that it is theirs, \"hallkeep vouch ADDRESS --yes\" does as well, at Hallkeep's own machine. Where an admin wrote it, only they can say so. Then bring them."
    )]
    NotSaid,
    #[error(
        "It is the address of a member who left. If they are to come back, or if somebody else has it now, invite them. An app may take them for somebody new, and one that knows people by their address for whoever had it before."
    )]
    Left,
    #[error(
        "Somebody else who came signed in with this name there, or with one that reads the same. Give this one another name there. To end the other one here does not free theirs."
    )]
    NameTaken,
    #[error(
        "An app was told the sign-in name with which they came, or can have been, and keeps their things under it. Give them that name again there, or do not switch an app that is told one."
    )]
    NameTold,
    #[error(
        "They can change the one that they have in authentik themselves, so it is not taken over. Turn that off there, and have an owner read the list again."
    )]
    NameWritten,
    #[error(
        "They came before, as somebody else. Look up who that is, and bring them as that person."
    )]
    CameAsAnother,
    #[error("Nobody came with this id. Bring the people first.")]
    Nobody,
    #[error(
        "The app uses SAML, where each person has an id of their own kind. Set it there instead."
    )]
    UsesSaml,
    #[error(
        "They opened this app through Hallkeep already, or have an account in it from here, and it knows them by another id. With this one they would be somebody else there. What works is to add the app anew: docs/moving says how, under \"An app that was told of somebody too early\"."
    )]
    OpenedAlready,
    #[error(
        "The app was told another id of them already, or can have been, and keeps their things under it. If that one is wrong, add the app anew: docs/moving says how, under \"An app that was told of somebody too early\"."
    )]
    HasAnother,
    #[error(
        "The app is open to another organization too, and who opened it from there cannot be seen here. If people there have used it, do not go on: a day after they are signed out of it nobody can tell any more who they were. Otherwise close it to the others first."
    )]
    ServesOthers,
    /// Until when. It goes by the closing alone: whether anybody came from there is theirs to know.
    #[error(
        "The app was open to another organization a short while ago, and who opened it from there cannot be seen here. No ids are kept for it before {}. If any of your own people can have used it from there, do not go on after that either: it knows them by another id. Otherwise give the command again then, with a new yes if this one is over, and let nobody open the app from here before.", crate::mail::day_and_time(*.0)
    )]
    ServedOthers(OffsetDateTime),
    #[error("The app knows somebody else by this id, or by one that differs only in capitals.")]
    IdTaken,
    #[error("An id for an app has 1 to 255 letters, digits and signs, and no space at either end.")]
    IdInvalid,
    #[error(
        "They came with another sign-in name than they have there by now, and the app would be told that one. Have an owner read the list again: their yes puts it right, unless an app was told it, or can have been."
    )]
    OtherLogin,
}

impl MoveRefused {
    /// A name for programs, which never changes.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotAgreed => "move_not_agreed",
            Self::Changed => "move_changed",
            Self::BelongsElsewhere => "address_belongs_elsewhere",
            Self::NotSaid => "address_not_said",
            Self::Left => "person_left",
            Self::NameTaken => "name_there_taken",
            Self::NameTold => "name_there_told",
            Self::NameWritten => "name_there_written",
            Self::CameAsAnother => "came_as_another",
            Self::Nobody => "nobody_came",
            Self::UsesSaml => "app_uses_saml",
            Self::OpenedAlready => "app_opened_already",
            Self::HasAnother => "app_person_id_kept",
            Self::ServesOthers => "app_serves_others",
            Self::ServedOthers(_) => "app_served_others",
            Self::IdTaken => "app_person_id_taken",
            Self::IdInvalid => "app_person_id_invalid",
            Self::OtherLogin => "came_with_another_login",
        }
    }
}
