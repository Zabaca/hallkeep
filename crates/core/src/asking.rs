//! Asking for access to an app, and the answer (ticket 25b).
//!
//! Whoever is turned away may ask, and hears the same whichever of the four reasons it was: that they have
//! no access, that their organization does not use the app, that they belong to none that does any more, or
//! that they are disabled. Which one it is, they are not told, so nothing that they see may depend on it: see
//! [`AskedFor`]. Only the job that looks afterwards ([`crate::Work::PassOnAsking`]) knows whether an admin
//! can say yes, and makes an [`AccessRequest`] in each organization where one can.

use std::future::Future;

use time::{Duration, OffsetDateTime};

use crate::{
    AccessRequestId, Acting, AppId, AskedId, Grant, GroupId, Listed, Member, MembershipId, Mention,
    Named, OrganizationId, Page, PersonId, Ref, RoleId, Storage, as_seen, title::READ_AT_MOST,
};

/// For how many answers one person can wait at once: one for an app, and one more for each organization that
/// is asked for it by name.
pub const MOST_ASKED_FOR: usize = 10;
/// How long an answer is waited for.
pub const ASKING_LASTS: Duration = Duration::days(30);
/// How long after a no they can ask for the same app again.
pub const ASKED_AGAIN_FROM: Duration = Duration::days(7);
/// For how long a yes stands on their pages when they do not open the app. Migration 0037 rests on it that this is
/// not longer than [`ASKED_AGAIN_FROM`].
pub const YES_STANDS: Duration = Duration::days(7);
/// How many letters the few words can have, those of whoever asks and those of a no.
pub const FEW_WORDS: usize = 300;
/// How many admins get the letter that somebody waits. The others see it in the console.
pub const ADMINS_TOLD: i64 = 20;

/// Something that a person asked for, as they see it. It is made of what they did and of the answer, and of
/// nothing else. That nobody can say yes, that they left, and that the app was removed, was closed to their
/// organization or is called something else now: none of it shows here. A yes is only here while the app is open
/// to them, and when it was taken again nothing is left, so that they can ask anew.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedFor {
    pub id: AskedId,
    pub app: AppId,
    /// What the app was called when they asked.
    pub title: String,
    pub asked_at: OffsetDateTime,
    pub no: Option<No>,
    /// When they were given access while they waited, by whoever gave it and whichever way.
    pub yes: Option<OffsetDateTime>,
    /// The organization that the app had named when they asked. Then only that it opens through that one is
    /// a yes. None when they asked without a name.
    pub named: Option<OrganizationId>,
    /// The organizations of theirs that it was passed on to. None while it is on its way.
    pub asked_of: Option<Vec<OrganizationId>>,
}

impl AskedFor {
    /// Whether the organization is one that was asked.
    pub fn is_of(&self, organization: OrganizationId) -> bool {
        match (self.named, &self.asked_of) {
            (Some(named), _) => named == organization,
            (None, asked_of) => asked_of
                .as_ref()
                .is_none_or(|all| all.contains(&organization)),
        }
    }
}

/// The asking that speaks on the page of an app, among `all` of theirs, the newest first. `named` is the
/// organization that the app names, where the person is turned away: then only what was asked of that one
/// speaks, and no yes, which is of another. One that still holds them back goes before a newer one.
pub fn standing(
    all: &[AskedFor],
    app: AppId,
    named: Option<OrganizationId>,
    now: OffsetDateTime,
) -> Option<&AskedFor> {
    let of_it = || {
        all.iter().filter(move |one| {
            // What was asked by name of one that is not theirs has reached nobody, so it is not what they
            // wait for where nothing is named.
            let reached =
                one.named.is_none() || one.asked_of.as_ref().is_none_or(|all| !all.is_empty());
            one.app == app && named.map_or(reached, |named| one.is_of(named) && one.yes.is_none())
        })
    };
    of_it()
        .find(|one| !one.state(now).is_open())
        .or_else(|| of_it().next())
}

/// The answer no. When several organizations could have said yes, it is there once each of them has not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct No {
    pub at: OffsetDateTime,
    pub reason: Option<String>,
}

/// Where someone stands who may want an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskedState {
    /// They can ask, for the first time or because nothing is left of the last.
    Never,
    Waits,
    /// Nobody has answered in [`ASKING_LASTS`], so they can ask again.
    Unanswered,
    No {
        /// From when they can ask again. None when they can.
        again_from: Option<OffsetDateTime>,
    },
    /// It is open to them, and they have not opened it since.
    Yes,
}

impl AskedFor {
    pub fn state(&self, now: OffsetDateTime) -> AskedState {
        if self.yes.is_some() {
            return AskedState::Yes;
        }
        if let Some(no) = &self.no {
            let again_from = no.at + ASKED_AGAIN_FROM;
            return AskedState::No {
                again_from: (now < again_from).then_some(again_from),
            };
        }
        if now < self.asked_at + ASKING_LASTS {
            AskedState::Waits
        } else {
            AskedState::Unanswered
        }
    }
}

impl AskedState {
    /// Whether this app can be asked for, if there are not too many already.
    pub fn is_open(&self) -> bool {
        match self {
            Self::Never | Self::Unanswered => true,
            Self::Waits | Self::Yes => false,
            Self::No { again_from } => again_from.is_none(),
        }
    }
}

/// Whether someone who asked for all of these waits for as many as one can.
pub fn waits_for_most(all: &[AskedFor], now: OffsetDateTime) -> bool {
    let waiting = all.iter().filter(|one| one.state(now) == AskedState::Waits);
    waiting.count() >= MOST_ASKED_FOR
}

/// Whether someone can ask for the app now, who asked for all of these. `named` as for [`standing`].
pub fn may_ask(
    all: &[AskedFor],
    app: AppId,
    named: Option<OrganizationId>,
    now: OffsetDateTime,
) -> bool {
    let before = standing(all, app, named, now);
    before.is_none_or(|one| one.state(now).is_open()) && !waits_for_most(all, now)
}

/// The few words as they are kept: one line of what can be seen, as with a name ([`as_seen`]), and no longer
/// than [`FEW_WORDS`]. None when nothing is left.
pub fn few_words(sent: &str) -> Option<String> {
    let looked_at = sent.trim_start().chars().take(READ_AT_MOST * FEW_WORDS);
    let looked_at: String = looked_at.collect();
    let short: String = as_seen(&looked_at).chars().take(FEW_WORDS).collect();
    // What was cut can leave a mark or a space at the end.
    let short = as_seen(&short);
    (!short.is_empty()).then_some(short)
}

/// Whoever asks, as an admin has to know them who lets them in by it. A name alone does not say who it is:
/// whoever joins types their own, and can type somebody else's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asker {
    pub id: MembershipId,
    pub name: String,
    /// The one that the organization wrote down.
    pub address: String,
    /// Whether they have shown that it is theirs, and have said so to the organization. Until they
    /// did, it is not said: whoever may write it could try one address after the other, and learn which they
    /// have elsewhere.
    pub address_is_verified: bool,
    /// Whether somebody else who belongs here now has a name that reads the same: capitals, marks on letters,
    /// letters of another alphabet that are drawn alike and what nobody sees make no other one of it.
    pub name_is_shared: bool,
    /// They signed up from outside by themselves, and nobody has let them into any app here.
    pub is_stranger: bool,
}

impl Asker {
    pub fn named(&self) -> Named<MembershipId> {
        Named {
            id: self.id,
            name: self.name.clone(),
        }
    }
}

/// Somebody who waits for an app, as their organization sees it. It names no other organization, also when the
/// app is open to several of theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRequest {
    pub id: AccessRequestId,
    pub person: Asker,
    pub app: Mention<AppId>,
    /// In their own words.
    pub why: Option<String>,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccessRequestFilter {
    pub app: Option<AppId>,
    pub person: Option<MembershipId>,
    /// What stands after the @ of their address, in small letters. One who sends in many does not hide the others.
    pub domain: Option<String>,
}

/// What an admin answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Gives access, as it is given by hand.
    Yes {
        /// To a group that they are in. None gives it to them alone.
        group: Option<Ref<GroupId>>,
        /// What it makes them in the app.
        role: Option<Ref<RoleId>>,
    },
    No {
        /// They read it as it is written here.
        reason: Option<String>,
    },
}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskingFailure {
    /// Nobody answers what they asked for themselves, nor with a key that goes back to them.
    Own,
}

/// Who gets a letter that somebody waits, and what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToTell {
    pub admin: Member,
    pub organization: Mention<OrganizationId>,
    /// The one that has waited longest.
    pub first: AccessRequest,
    pub waiting: u64,
}

/// Who gets the letter with the answer, and what it says. It says no more than their pages do: which organization
/// answered is not in it, nor is that there were others. So the address and the name are none that an organization
/// has for them, or one letter told apart from another would say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswerToTell {
    /// Of those that they have shown to be theirs, the oldest.
    pub to: String,
    /// What they call themselves.
    pub name: String,
    /// What the app was called when they asked.
    pub app: String,
    pub said: Said,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Yes,
    /// The reason is on their page: it is in the words of an admin, and a letter of Hallkeep's is believed.
    No {
        with_a_reason: bool,
    },
}

/// What the sign-in pages need of the database for it.
pub trait Asks: Storage {
    /// What this person asked for and has not opened, the newest first.
    fn asked_for(
        &self,
        person: PersonId,
    ) -> impl Future<Output = Result<Vec<AskedFor>, Self::Error>> + Send;

    /// Notes that they ask, unless they wait already, may not yet, or wait for too many. It looks at nothing
    /// else and says nothing of it, so whoever asks learns nothing from the answer, nor from how long it
    /// takes. `title` is what they were shown, and `named` the organization that the app had named. With one,
    /// the asking is of that one alone, and leaves what was asked of others as it is.
    fn ask_for_access(
        &self,
        person: PersonId,
        app: AppId,
        title: &str,
        why: Option<&str>,
        named: Option<OrganizationId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// What the API needs of it.
pub trait Answers: Storage {
    /// What waits for an answer, the oldest first.
    fn access_requests(
        &self,
        by: &Acting,
        filter: &AccessRequestFilter,
        page: Page<AccessRequestId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Listed<AccessRequest>, Self::Error>> + Send;

    fn access_request(
        &self,
        by: &Acting,
        id: AccessRequestId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<AccessRequest, Self::Error>> + Send;

    /// Answers one, which is then gone. With yes it gives what was given. Of two who answer at once, one does:
    /// the other hears that it is not there.
    fn answer_access_request(
        &self,
        by: &Acting,
        id: AccessRequestId,
        answer: &Answer,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(AccessRequest, Option<Grant>), Self::Error>> + Send;
}

/// What the jobs need of it.
pub trait PassesOn: Storage {
    /// Makes a request in each organization of theirs where an admin could say yes, which can be none. Done
    /// again it does nothing.
    fn pass_on_asking(
        &self,
        person: PersonId,
        asked: AskedId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// None when nothing waits by now, or this one cannot answer it any more, or has not shown that the
    /// address is theirs: it is one that somebody in the organization typed.
    fn who_waits(
        &self,
        organization: OrganizationId,
        admin: MembershipId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<ToTell>, Self::Error>> + Send;

    /// None when their page does not have this answer any more, since they opened the app or it was taken
    /// again; and when nothing shows that the address which the organization has for them is theirs.
    fn answer_to_tell(
        &self,
        organization: OrganizationId,
        member: MembershipId,
        asked: AskedId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<AnswerToTell>, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(app: AppId, asked_at: OffsetDateTime, no: Option<OffsetDateTime>) -> AskedFor {
        AskedFor {
            id: AskedId::new(),
            app,
            title: "Payroll".to_owned(),
            asked_at,
            no: no.map(|at| No { at, reason: None }),
            yes: None,
            named: None,
            asked_of: None,
        }
    }

    #[test]
    fn one_waits_for_30_days_and_asks_again_a_week_after_a_no() {
        let (app, start) = (AppId::new(), OffsetDateTime::UNIX_EPOCH);
        let day = |days| start + Duration::days(days);
        let second = Duration::SECOND;
        let waits = [asked(app, start, None)];
        for (at, may) in [(start, false), (day(30) - second, false), (day(30), true)] {
            assert_eq!(may_ask(&waits, app, None, at), may, "{at}");
            let state = if may {
                AskedState::Unanswered
            } else {
                AskedState::Waits
            };
            assert_eq!(waits[0].state(at), state);
        }
        // Also when the no comes on the last day.
        for no in [day(2), day(30) - second] {
            let refused = [asked(app, start, Some(no))];
            let again = no + Duration::days(7);
            for (at, from) in [
                (no, Some(again)),
                (again - second, Some(again)),
                (again, None),
            ] {
                assert_eq!(may_ask(&refused, app, None, at), from.is_none(), "{at}");
                let state = AskedState::No { again_from: from };
                assert_eq!(refused[0].state(at), state);
            }
        }
        assert!(may_ask(&[], app, None, start));
    }

    #[test]
    fn a_few_words_are_one_short_line() {
        for (sent, kept) in [
            ("  For the month's end. ", Some("For the month's end.")),
            ("one\r\ntwo\0", Some("one two")),
            ("a\u{202e}b", Some("ab")),
            ("a\u{200b}b", Some("ab")),
            (" \n\u{2066}", None),
            ("", None),
        ] {
            assert_eq!(few_words(sent).as_deref(), kept, "{sent:?}");
        }
        let long = "\u{e9}".repeat(FEW_WORDS + 1);
        assert_eq!(few_words(&long).unwrap().chars().count(), FEW_WORDS);
        // What stands so far behind marks that nobody sees is not read.
        let marks = |many| few_words(&format!("a{}b", "\u{ad}".repeat(many)));
        assert_eq!(marks(10 * FEW_WORDS - 2).as_deref(), Some("ab"));
        assert_eq!(marks(10 * FEW_WORDS - 1).as_deref(), Some("a"));
    }

    #[test]
    fn one_waits_for_ten_apps_at_most() {
        let (now, app) = (OffsetDateTime::UNIX_EPOCH, AppId::new());
        let mut all: Vec<_> = (0..9).map(|_| asked(AppId::new(), now, None)).collect();
        // What was answered, and what nobody answered in time, is not waited for.
        all.push(asked(AppId::new(), now, Some(now)));
        all.push(asked(AppId::new(), now - ASKING_LASTS, None));
        assert!(may_ask(&all, app, None, now));
        all.push(asked(AppId::new(), now, None));
        assert!(!may_ask(&all, app, None, now) && waits_for_most(&all, now));
        assert!(may_ask(&all, app, None, now + ASKING_LASTS));
    }
}
