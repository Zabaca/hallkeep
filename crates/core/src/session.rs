//! Sessions: what was proven in one, and for how long and for whom that counts.
//!
//! A session does not say "signed in". It holds proofs, and each organization's rules are checked
//! against them (ADR 0007). So the limits on time are the organizations' too: the same session can
//! be good for one of a person's organizations and too old for another.

use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::means::asked_of_own;
use crate::{
    Changed, FullySignedIn, Has, Missing, OrganizationId, OutsideLogin, PersonId, Rules, SessionId,
    SignInRefusal, Storage,
};

/// A way to sign in, as an organization's rules name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Passkey,
    Password,
    EmailCode,
    OutsideLogin,
    /// Google or GitHub, set up by whoever makes an app and opened to its customers. It is one of its own, so that a
    /// customer that has everybody come by its own outside login does not take this one with it.
    OutsideLoginOfApp,
}

/// A sign-in method that was completed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignedInBy {
    Passkey,
    Password,
    EmailCode,
    /// It proves nothing but to the organization that the login counts for.
    OutsideLogin(OutsideLogin),
}

/// A second step that was completed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecondStep {
    Totp,
    RecoveryCode,
}

/// What a check found to be true. Make one only after the check has passed: there is no such thing
/// as a proof that is still waiting for something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Proven {
    SignIn(SignedInBy),
    SecondStep(SecondStep),
}

/// How many times something that a person signs in with was taken away or replaced. It is read in the same
/// look as whatever they show is held against, and it goes up behind the lock that a session begins behind:
/// if it has, what they showed may be what is gone. Adding something leaves it as it is.
///
/// Zero is for somebody new. Where nobody read it, it turns away everybody who ever lost something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeansVersion(i64);

impl MeansVersion {
    /// As the store has it.
    pub fn from_i64(version: i64) -> Self {
        Self(version)
    }

    pub fn as_i64(self) -> i64 {
        self.0
    }
}

/// What somebody has just shown. A plain way to sign in, or a [`Proven`], is one that names no passkey and
/// was shown by somebody new.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JustShown<T> {
    pub what: T,
    pub version: MeansVersion,
    /// The id by which their device knows the passkey.
    pub passkey: Option<Vec<u8>>,
    /// Of an outside login whose server was asked to sign them in anew: when it says that it did, and no moment after
    /// that. See [`ProofRow::is_anew`].
    pub anew_at: Option<OffsetDateTime>,
}

impl<T> From<T> for JustShown<T> {
    fn from(what: T) -> Self {
        Self::new(what, MeansVersion::default())
    }
}

impl<T> JustShown<T> {
    pub fn new(what: T, version: MeansVersion) -> Self {
        Self {
            what,
            version,
            passkey: None,
            anew_at: None,
        }
    }

    pub fn with(what: T, version: MeansVersion, passkey: &[u8]) -> Self {
        Self {
            what,
            version,
            passkey: Some(passkey.to_vec()),
            anew_at: None,
        }
    }

    /// The same of something else that was shown by it.
    pub fn map<U>(self, what: impl FnOnce(T) -> U) -> JustShown<U> {
        JustShown {
            what: what(self.what),
            version: self.version,
            passkey: self.passkey,
            anew_at: self.anew_at,
        }
    }
}

impl Proven {
    /// What it is called where an app or an admin is told how somebody signed in.
    pub fn name(&self) -> &'static str {
        match self {
            Self::SignIn(by) => by.method().as_str(),
            Self::SecondStep(SecondStep::Totp) => "totp",
            Self::SecondStep(SecondStep::RecoveryCode) => "recovery_code",
        }
    }
}

/// A person's open session, found by its cookie. It says who is there. What they may open is for
/// [`crate::decide_access`] and [`crate::decide_inside`] to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: SessionId,
    pub person: PersonId,
    pub proofs: Vec<ProofRow>,
}

impl Session {
    /// Whether the person may see here that they belong to this organization. Someone who came through
    /// another one's outside login may not: whoever runs that login could be the one who is there.
    pub fn tells_of(&self, organization: OrganizationId) -> bool {
        signed_in_for(&self.proofs, organization)
    }

    /// Whether they signed in by some means of their own. Whoever came through the outside login of an
    /// organization alone is not told what this person has, nor asked for it.
    pub fn has_own_sign_in(&self) -> bool {
        own_sign_in(&self.proofs)
    }

    /// When they last showed something. **An outside login does not say that somebody is there now,** only that
    /// their browser was let in at that server at some time. So whoever asks for a sign-in from `just_now` hears of
    /// what they showed by themselves, and of a login whose server said that they signed in there just then.
    pub fn last_shown(&self, just_now: bool) -> Option<OffsetDateTime> {
        self.last_of(just_now, |_| true)
    }

    /// The same, as far as this organization is concerned: that they signed in anew is not another one's to say.
    pub fn last_shown_to(
        &self,
        organization: OrganizationId,
        just_now: bool,
    ) -> Option<OffsetDateTime> {
        self.last_of(just_now, |proven| proven.counts_for(organization))
    }

    fn last_of(&self, just_now: bool, counts: impl Fn(Proven) -> bool) -> Option<OffsetDateTime> {
        let proofs = self.proofs.iter().filter(|proof| counts(proof.proven));
        let shown = proofs.filter(|proof| !just_now || proof.proven.is_own() || proof.is_anew);
        shown.map(|proof| proof.at).max()
    }
}

/// Whether one of these is a sign-in by some means of the person's own, however long ago.
fn own_sign_in(proofs: &[ProofRow]) -> bool {
    let mut proofs = proofs.iter();
    proofs.any(|proof| proof.is_sign_in() && proof.proven.is_own())
}

/// Whether one of these is a sign-in, however long ago, that says something to this organization.
fn signed_in_for(proofs: &[ProofRow], organization: OrganizationId) -> bool {
    let mut proofs = proofs.iter();
    proofs.any(|proof| proof.is_sign_in() && proof.proven.counts_for(organization))
}

/// What there is to sign out of in a browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToSignOut {
    pub session: SessionId,
    pub person: PersonId,
    /// Whether the session is open. When it is not, whoever is there now need not be the person whose
    /// it was, and is not to be told who that is.
    pub is_open: bool,
}

/// One of a person's sessions, as they see it on their own page. Nothing about the browser it is in
/// is kept, so this is what there is to tell one from another by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnSession {
    pub id: SessionId,
    /// When they came in. Not when they showed or set up something since.
    pub signed_in_at: OffsetDateTime,
    /// By what. None where nobody wrote it down, which is so for what an earlier version began.
    pub signed_in_by: Option<Method>,
    /// When they were last seen in it, at Hallkeep or in an app behind a front check.
    pub last_seen_at: OffsetDateTime,
    /// Whether it is still signed in to Hallkeep. One that is not is listed because apps that were
    /// opened from it still are.
    pub is_open: bool,
    /// The apps that were opened from it and are still signed in, by name.
    pub apps: Vec<SignedInApp>,
}

/// An app that was opened from a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedInApp {
    pub title: String,
    /// Whether it stays signed in when this session is signed out of, as the app was set up.
    pub stays: bool,
}

/// Where someone is signed in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnSessions {
    /// The latest first.
    pub sessions: Vec<OwnSession>,
    /// Whether there are more than are listed.
    pub has_more: bool,
}

/// Sessions as the store keeps them. The cookie holds a random token of which the store sees only
/// the hash, and each of these that makes a session takes the hash of a new one.
pub trait Sessions: Storage {
    /// Starts a session for someone who has just signed in. Refused when the person is disabled, or
    /// came through the outside login of an organization they do not belong to.
    ///
    /// It is refused too when something that they sign in with was taken away or replaced since what they
    /// showed was looked at: it may be what they showed. See [`MeansVersion`].
    ///
    /// For a browser that had no session. See [`Sessions::start_session_after`].
    fn start_session(
        &self,
        person: PersonId,
        by: impl Into<JustShown<SignedInBy>> + Send,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Result<SessionId, SignInRefusal>, Self::Error>> + Send;

    /// The same in a browser that holds the cookie of another session, `before`, whether that is still
    /// open or not. What was proven in it does not count in the new one, but for what
    /// [`SessionRow::signed_in_again`] leaves.
    ///
    /// Signing in again is not signing out: when it was the same person's, the sign-ins to apps that
    /// were begun with it go on with the new one. When it was somebody else's, they are signed out.
    fn start_session_after(
        &self,
        before: [u8; 32],
        person: PersonId,
        by: impl Into<JustShown<SignedInBy>> + Send,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Result<SessionId, SignInRefusal>, Self::Error>> + Send;

    /// Adds a proof, which makes a new session in place of the old one, with its proofs. None when
    /// the old one is over, or was replaced a moment ago, or the proof is the outside login of an
    /// organization they left: then they sign in from the start.
    ///
    /// `person` is whom the check was about. It is refused when the session is someone else's, and when
    /// something was taken away as in [`Sessions::start_session`].
    fn step_up(
        &self,
        person: PersonId,
        session: SessionId,
        proven: impl Into<JustShown<Proven>> + Send,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<SessionId>, Self::Error>> + Send;

    /// The open session with this cookie, and notes that the person is there.
    fn session(
        &self,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<Session>, Self::Error>> + Send;

    /// What signing out would end in the browser with this cookie, also when the session itself is over
    /// because its time was up: apps may have kept the person signed in since. None when that has
    /// nothing left, or was signed out of.
    fn to_sign_out(
        &self,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<ToSignOut>, Self::Error>> + Send;

    /// Signs out of Hallkeep, also when the time of the session was up. The sign-ins to apps that were
    /// begun with the session are over with it, and apps that want to be told are, soon after. An app
    /// that was set to outlast this when the person signed in to it, and holds a refresh token, is told
    /// and keeps it.
    fn end_session(
        &self,
        person: PersonId,
        session: SessionId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Where the person is signed in: their sessions of which something is left, whichever organization
    /// they were begun for. It is the person's own to see. No organization is shown it.
    fn own_sessions(
        &self,
        person: PersonId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<OwnSessions, Self::Error>> + Send;

    /// Signs out `which`, a session of the person who does it, as [`Sessions::end_session`] does.
    /// [`Changed::Gone`] when it is not one of theirs that is still there, somebody else's included,
    /// and [`Changed::SessionOver`] when the session that it is done from has ended meanwhile.
    fn end_own_session(
        &self,
        by: &FullySignedIn,
        which: SessionId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Changed, Self::Error>> + Send;

    /// Signs out every session of theirs but the one that it is done from, and whatever is halfway in:
    /// a link to get back, a second step that was begun. [`Changed::SessionOver`] when that one has
    /// ended meanwhile, and then nothing is.
    fn end_other_own_sessions(
        &self,
        by: &FullySignedIn,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Changed, Self::Error>> + Send;
}

/// A session as it is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRow {
    pub person_disabled_at: Option<OffsetDateTime>,
    pub revoked_at: Option<OffsetDateTime>,
    pub expires_at: OffsetDateTime,
    pub last_seen_at: OffsetDateTime,
    /// The longest the person was away since this session began, up to `last_seen_at`. Without it,
    /// coming back to one organization after hours would hide those hours from a stricter one.
    pub idle: Duration,
    /// Where they were also seen in the apps of an organization, at most one for each.
    pub seen_in: Vec<SeenRow>,
    pub proofs: Vec<ProofRow>,
}

/// When someone was there as far as one organization is concerned, which sees them in its apps behind a
/// front check. Hallkeep's own pages count here too, and nothing of any other organization's does:
/// otherwise one could keep alive what another's rules end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenRow {
    pub organization: OrganizationId,
    pub last_seen_at: OffsetDateTime,
    /// As in [`SessionRow::idle`].
    pub idle: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProofRow {
    pub proven: Proven,
    /// Which passkey it was. None for anything else, and where that is not known.
    pub passkey: Option<Uuid>,
    pub at: OffsetDateTime,
    /// The longest the person was away between the proof and the beginning of this session, which
    /// can have replaced the one it was proven in.
    pub idle: Duration,
    /// The same as far as an organization is concerned that saw them in its apps meanwhile, at most one
    /// for each: see [`SeenRow`].
    pub idle_by: Vec<(OrganizationId, Duration)>,
    /// Of an outside login: its server was asked to sign them in anew, and said that it did. **For an app that asks
    /// for a new sign-in, and for nothing of Hallkeep's own:** there whoever runs that server would be believed.
    pub is_anew: bool,
}

/// A sign-in to an app as it is stored. It outlasts the session it was made in, whose proofs go when
/// that is removed, so it holds what [`crate::Granted`] said then: when they signed in, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSessionRow {
    /// Where the membership is that it rests on.
    pub organization: OrganizationId,
    /// None when the session is gone.
    pub session: Option<SessionId>,
    pub person_disabled_at: Option<OffsetDateTime>,
    /// When it ended, or this moment for one that is over and whose end was not written down yet.
    pub ended_at: Option<OffsetDateTime>,
    pub auth_time: OffsetDateTime,
    pub methods: Vec<Proven>,
}

/// What was proven, as far as it counts for one organization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Counted {
    /// As old as the oldest of the proofs.
    pub since: OffsetDateTime,
    pub proofs: Vec<ProofRow>,
    /// Those of them that the rules take, and every second step.
    pub taken: Vec<Proven>,
}

/// One of the organizations a person belongs to now, with its rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulesRow {
    pub organization: OrganizationId,
    pub rules: Rules,
}

impl Method {
    /// The name it is stored under, which never changes.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passkey => "passkey",
            Self::Password => "password",
            Self::EmailCode => "email_code",
            Self::OutsideLogin => "outside_login",
            Self::OutsideLoginOfApp => "outside_login_of_app",
        }
    }

    /// A passkey asks for the finger or PIN as well, and an outside login has its own rules. One of an app is set up by
    /// somebody else, who says nothing of a second step.
    pub fn is_enough_alone(self) -> bool {
        matches!(self, Self::Passkey | Self::OutsideLogin)
    }
}

impl SignedInBy {
    pub fn method(self) -> Method {
        match self {
            Self::Passkey => Method::Passkey,
            Self::Password => Method::Password,
            Self::EmailCode => Method::EmailCode,
            Self::OutsideLogin(login) => login.method(),
        }
    }
}

impl Proven {
    fn signed_in_by(self) -> Option<Method> {
        match self {
            Self::SignIn(by) => Some(by.method()),
            Self::SecondStep(_) => None,
        }
    }

    fn counts_for(self, organization: OrganizationId) -> bool {
        match self {
            Self::SignIn(SignedInBy::OutsideLogin(by)) => by.organization() == organization,
            _ => true,
        }
    }

    /// Whether it is the person's own, and not an organization's word for them.
    pub fn is_own(self) -> bool {
        !matches!(self, Self::SignIn(SignedInBy::OutsideLogin(_)))
    }

    /// Whether it counts for any of the organizations the person belongs to. An outside login goes
    /// with the membership.
    pub fn counts_in(self, belongs_to: &[RulesRow]) -> bool {
        match self {
            Self::SignIn(SignedInBy::OutsideLogin(by)) => {
                let mut belongs_to = belongs_to.iter();
                belongs_to.any(|row| row.organization == by.organization())
            }
            _ => true,
        }
    }
}

impl SessionRow {
    /// How stale `last_seen_at` may get, so that not every request writes. Someone can seem to have
    /// been away this much longer than they were, and never shorter.
    const NOTED_EVERY: Duration = Duration::MINUTE;

    /// Whether to note that the person is there.
    pub fn is_to_be_noted(&self, now: OffsetDateTime) -> bool {
        now - self.last_seen_at >= Self::NOTED_EVERY
    }

    /// The same for one organization, where each request to its apps is seen: when they were last seen, if
    /// that is so long ago. With a limit of a minute, noting it once a minute would be too late each time,
    /// however busy someone is.
    pub(crate) fn to_be_noted_for(
        &self,
        organization: OrganizationId,
        rules: &Rules,
        now: OffsetDateTime,
    ) -> Option<OffsetDateTime> {
        let (last_seen_at, _) = self.seen(Some(organization));
        let every = Self::NOTED_EVERY.min(rules.idle() / 2);
        (now - last_seen_at >= every).then_some(last_seen_at)
    }

    pub(crate) fn is_over(&self, now: OffsetDateTime) -> bool {
        self.revoked_at.is_some() || self.expires_at <= now
    }

    /// When they were last seen, and the longest that they were away before. Without an organization, or
    /// where it has not seen them in its apps, that is at Hallkeep itself.
    fn seen(&self, by: Option<OrganizationId>) -> (OffsetDateTime, Duration) {
        let mut seen_in = self.seen_in.iter();
        let there = seen_in.find(|row| Some(row.organization) == by);
        there.map_or((self.last_seen_at, self.idle), |row| {
            (row.last_seen_at, row.idle)
        })
    }

    fn idle_at(&self, by: Option<OrganizationId>, now: OffsetDateTime) -> Duration {
        let (last_seen_at, idle) = self.seen(by);
        idle.max(now - last_seen_at)
    }

    /// What was proven recently enough for these rules, by whichever way. They are those of the
    /// organization, if there is one.
    fn fresh(
        &self,
        organization: Option<OrganizationId>,
        rules: &Rules,
        now: OffsetDateTime,
    ) -> Vec<&ProofRow> {
        let idle = self.idle_at(organization, now);
        self.proofs
            .iter()
            .filter(|proof| {
                let away = proof.idle_by(organization).max(idle);
                now - proof.at < rules.longest() && away < rules.idle()
            })
            .collect()
    }

    /// Whether the person is still signed in as far as any of the organizations they belong to is
    /// concerned. It lets nobody in anywhere.
    ///
    /// Each organization's rules are asked only about what counts there. Otherwise a session begun
    /// by the outside login of one would last as long as another one allows, and tell of it. Rules
    /// that nobody can meet close their own organization, and not the person's own page.
    pub fn is_open(&self, belongs_to: &[RulesRow], now: OffsetDateTime) -> bool {
        let signed_in = |organization, rules: &Rules, counts: &dyn Fn(Proven) -> bool| {
            let mut fresh = self.fresh(organization, rules, now).into_iter();
            fresh.any(|proof| proof.is_sign_in() && counts(proof.proven))
        };
        !self.is_over(now)
            && self.person_disabled_at.is_none()
            && if belongs_to.is_empty() {
                signed_in(None, &Rules::default(), &Proven::is_own)
            } else {
                belongs_to.iter().any(|row| {
                    let organization = row.organization;
                    let counts = |proven: Proven| proven.counts_for(organization);
                    signed_in(Some(organization), &row.rules.or_usual(), &counts)
                })
            }
    }

    /// Whether anything in it is a sign-in.
    pub(crate) fn has_sign_in(&self) -> bool {
        self.proofs.iter().any(ProofRow::is_sign_in)
    }

    /// Whether they signed in by some means of their own, however long ago.
    pub(crate) fn has_own_sign_in(&self) -> bool {
        own_sign_in(&self.proofs)
    }

    /// Whether they signed in, however long ago, in a way that says something to this organization.
    pub(crate) fn has_sign_in_for(&self, organization: OrganizationId) -> bool {
        signed_in_for(&self.proofs, organization)
    }

    /// Whether what the person proved by means of their own is enough for each of these rules, and
    /// since when. One that takes nothing but its own outside login asks for the usual, as for whoever
    /// belongs nowhere: with these they connect what opens it. The usual also stands in
    /// for a single rule that nobody can meet, or one organization's mistake would keep a person from
    /// taking a stolen passkey away.
    ///
    /// Someone who set up a second step is asked for it whatever the rules say. And where they have
    /// nothing that an organization takes, two things of theirs are enough to set that up: see
    /// [`Has::two_of_theirs`]. Not where its rules cannot be read, since nobody knows what it takes.
    pub(crate) fn fully_signed_in(
        &self,
        belongs_to: &[RulesRow],
        has: &Has,
        now: OffsetDateTime,
    ) -> Result<OffsetDateTime, Missing> {
        if !self.has_own_sign_in() {
            return Err(Missing::AnotherWay);
        }
        let mut since = now;
        for (organization, asked) in asked_of_own(belongs_to) {
            let rules = Rules {
                second_step: asked.second_step || has.second_step,
                unread: false,
                ..asked
            };
            let fresh = self.fresh(organization, &rules, now);
            let fresh: Vec<_> = fresh.into_iter().cloned().collect();
            let shown = match counted(fresh.clone(), Proven::is_own, &rules) {
                Ok(counted) => counted.since,
                Err(missing) if asked.unread || has.can_meet(&rules) => return Err(missing),
                Err(missing) => has.two_of_theirs(&fresh, now).ok_or(missing)?,
            };
            since = since.min(shown);
        }
        Ok(since)
    }

    /// The proofs that count for an organization, or what they lack for its rules.
    pub(crate) fn proofs_for(
        &self,
        organization: OrganizationId,
        rules: &Rules,
        now: OffsetDateTime,
    ) -> Result<Counted, Missing> {
        let fresh = self.fresh(Some(organization), rules, now);
        let fresh = fresh.into_iter().cloned().collect();
        counted(fresh, |proven| proven.counts_for(organization), rules)
    }

    /// The proofs of the session that takes this one's place when something more was proven. Each
    /// takes along how long the person had been away, so that a new proof makes no old one younger. An
    /// organization that saw them in its apps knows better how long that was, and only it goes by that.
    /// An outside login of an organization they have left stays behind.
    pub fn stepped_up(
        &self,
        new: ProofRow,
        belongs_to: &[RulesRow],
        now: OffsetDateTime,
    ) -> Vec<ProofRow> {
        let idle = self.idle_at(None, now);
        let idle_by = |proof: &ProofRow| {
            let of = belongs_to.iter().map(|row| row.organization);
            let seen = of.filter(|of| {
                let mut before = proof.idle_by.iter();
                self.seen_in.iter().any(|row| row.organization == *of)
                    || before.any(|(by, _)| by == of)
            });
            let away = |of| proof.idle_by(Some(of)).max(self.idle_at(Some(of), now));
            seen.map(|of| (of, away(of))).collect()
        };
        let mut proofs: Vec<_> = self
            .proofs
            .iter()
            .filter(|proof| proof.proven != new.proven && proof.proven.counts_in(belongs_to))
            .map(|proof| ProofRow {
                proven: proof.proven,
                passkey: proof.passkey,
                at: proof.at,
                idle: proof.idle.max(idle),
                idle_by: idle_by(proof),
                is_anew: proof.is_anew,
            })
            .collect();
        proofs.push(new);
        proofs
    }

    /// The same when they signed in again, which begins with what they show then. **What an outside login
    /// proved and what they show by themselves do not take each other's place:** an organization can take the
    /// one alone, and an app can ask for the other from just now. So neither could be had without losing the
    /// other. Each keeps its own time.
    pub fn signed_in_again(
        &self,
        new: ProofRow,
        belongs_to: &[RulesRow],
        now: OffsetDateTime,
    ) -> Vec<ProofRow> {
        let is_new_own = new.proven.is_own();
        let mut proofs = self.stepped_up(new, belongs_to, now);
        let last = proofs.pop();
        proofs.retain(|proof| proof.proven.is_own() != is_new_own);
        proofs.extend(last);
        proofs
    }
}

impl AppSessionRow {
    /// When it is over by its organization's rules, for whatever is given out for it to end by itself.
    /// The rules can change: [`crate::decide_again`] judges by those of the moment.
    pub fn ends_at(&self, belongs_to: &[RulesRow]) -> OffsetDateTime {
        let mut belongs_to = belongs_to.iter();
        let own = belongs_to.find(|row| row.organization == self.organization);
        let longest = own.map_or(Duration::ZERO, |row| row.rules.or_usual().longest());
        self.auth_time + longest
    }

    /// Like [`SessionRow::proofs_for`], from what was written down at the sign-in to the app. How
    /// long the person has been away since cannot be known here: an app renews on its own.
    pub(crate) fn proofs_for(
        &self,
        rules: &Rules,
        now: OffsetDateTime,
    ) -> Result<Counted, Missing> {
        let fresh = if now - self.auth_time < rules.longest() {
            let proof = |proven: &Proven| ProofRow::new(*proven, self.auth_time);
            self.methods.iter().map(proof).collect()
        } else {
            Vec::new()
        };
        let counts = |proven: Proven| proven.counts_for(self.organization);
        counted(fresh, counts, rules)
    }
}

impl Rules {
    /// Whether somebody who proves the same again gets into this organization, or what they lack. It is
    /// the decision that says so.
    pub fn take(&self, organization: OrganizationId, proven: &[Proven]) -> Result<(), Missing> {
        let now = OffsetDateTime::UNIX_EPOCH;
        let proofs = proven.iter().map(|proven| ProofRow::new(*proven, now));
        let counts = |proven: Proven| proven.counts_for(organization);
        counted(proofs.collect(), counts, self).map(|_| ())
    }
}

/// Holds proofs that are recent enough against an organization's rules. `counts` says which of them
/// mean anything there.
///
/// Of several ways in which they satisfy the rules, the latest one counts, and nothing older than it
/// does. So whoever writes down one time for all of them makes none younger than it is.
fn counted(
    mut proofs: Vec<ProofRow>,
    counts: impl Fn(Proven) -> bool,
    rules: &Rules,
) -> Result<Counted, Missing> {
    if !proofs.iter().any(ProofRow::is_sign_in) {
        return Err(Missing::SignIn);
    }
    proofs.retain(|proof| counts(proof.proven));

    let second_step = proofs
        .iter()
        .filter(|proof| !proof.is_sign_in())
        .map(|proof| proof.at)
        .max();
    let methods = rules.opened_by();
    let allowed: Vec<_> = proofs
        .iter()
        .filter_map(|proof| Some((proof.proven.signed_in_by()?, proof.at)))
        .filter(|(method, _)| methods.contains(method))
        .collect();
    if allowed.is_empty() {
        return Err(Missing::Method(methods));
    }
    let since = allowed
        .into_iter()
        .filter_map(|(method, at)| {
            if rules.second_step && !method.is_enough_alone() {
                second_step.map(|step| step.min(at))
            } else {
                Some(at)
            }
        })
        .max()
        .ok_or(Missing::SecondStep)?;
    proofs.retain(|proof| proof.at >= since);
    let taken = proofs.iter().map(|proof| proof.proven);
    let taken = taken.filter(|proven| proven.signed_in_by().is_none_or(|by| methods.contains(&by)));
    Ok(Counted {
        since,
        taken: taken.collect(),
        proofs,
    })
}

impl ProofRow {
    pub fn new(proven: Proven, now: OffsetDateTime) -> Self {
        Self {
            proven,
            passkey: None,
            at: now,
            idle: Duration::ZERO,
            idle_by: Vec::new(),
            is_anew: false,
        }
    }

    fn idle_by(&self, organization: Option<OrganizationId>) -> Duration {
        let mut idle_by = self.idle_by.iter();
        let there = idle_by.find(|(by, _)| Some(*by) == organization);
        there.map_or(self.idle, |(_, idle)| *idle)
    }

    fn is_sign_in(&self) -> bool {
        self.proven.signed_in_by().is_some()
    }
}

/// When a session with these proofs is over for all the organizations that they count for, however
/// busy the person is. None when nothing in it is a sign-in.
pub fn session_ends_at(proofs: &[ProofRow], belongs_to: &[RulesRow]) -> Option<OffsetDateTime> {
    let ends_at = |proof: &ProofRow| {
        let asked = belongs_to
            .iter()
            .filter(|row| proof.proven.counts_for(row.organization));
        let longest = asked.map(|row| row.rules.or_usual().longest()).max();
        proof.at + longest.unwrap_or_else(|| Rules::default().longest())
    };
    proofs
        .iter()
        .filter(|proof| proof.is_sign_in())
        .map(ends_at)
        .max()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use time::macros::datetime;

    use super::*;

    const NOW: OffsetDateTime = datetime!(2027-01-10 12:00 UTC);
    const HOUR: Duration = Duration::HOUR;
    const SECOND: Duration = Duration::SECOND;
    const PASSKEY: Proven = Proven::SignIn(SignedInBy::Passkey);
    const PASSWORD: Proven = Proven::SignIn(SignedInBy::Password);
    const EMAIL_CODE: Proven = Proven::SignIn(SignedInBy::EmailCode);
    const TOTP: Proven = Proven::SecondStep(SecondStep::Totp);
    /// Whoever has these can meet any rule that a person's own means can.
    const ALL: Has = Has {
        passkeys: 1,
        password_since: Some(datetime!(2027-01-01 12:00 UTC)),
        second_step: false,
        recovery_codes: 0,
        address: true,
        gets_codes: true,
        to_show: false,
    };

    #[test]
    fn what_was_proven_is_told_by_its_name() {
        let recovery = Proven::SecondStep(SecondStep::RecoveryCode);
        let names = [PASSKEY, PASSWORD, EMAIL_CODE, TOTP, recovery].map(|proven| proven.name());
        assert_eq!(
            names,
            ["passkey", "password", "email_code", "totp", "recovery_code"]
        );
    }

    /// Proven and seen an hour ago.
    fn session(proven: &[Proven]) -> SessionRow {
        SessionRow {
            person_disabled_at: None,
            revoked_at: None,
            expires_at: NOW + HOUR,
            last_seen_at: NOW - HOUR,
            idle: Duration::ZERO,
            seen_in: Vec::new(),
            proofs: proven
                .iter()
                .map(|proven| ProofRow::new(*proven, NOW - HOUR))
                .collect(),
        }
    }

    fn rules(methods: &[Method], second_step: bool) -> Rules {
        Rules {
            methods: methods.iter().copied().collect(),
            second_step,
            ..Rules::default()
        }
    }

    #[test]
    fn rules_take_the_same_again_only_while_it_is_enough() {
        let (here, elsewhere) = (OrganizationId::new(), OrganizationId::new());
        let outside = |of| Proven::SignIn(SignedInBy::OutsideLogin(crate::OutsideLogin::only(of)));
        let taken = crate::OutsideLogin::only(elsewhere).taken(crate::KnownServer::Google, here);
        let taken = Proven::SignIn(SignedInBy::OutsideLogin(taken));
        let method = |methods: &[Method]| Err(Missing::Method(methods.iter().copied().collect()));
        let (passkey, password) = (Method::Passkey, Method::Password);
        for (methods, second_step, proven, taken) in [
            (&[passkey, password][..], true, &[PASSKEY][..], Ok(())),
            (&[password], true, &[PASSKEY], method(&[password])),
            (&[password], true, &[PASSWORD], Err(Missing::SecondStep)),
            (&[password], true, &[PASSWORD, TOTP], Ok(())),
            (&[password], false, &[PASSWORD], Ok(())),
            (&[password], false, &[TOTP], Err(Missing::SignIn)),
            (&[Method::OutsideLogin], true, &[outside(here)], Ok(())),
            (
                &[Method::OutsideLogin],
                true,
                &[outside(elsewhere)],
                method(&[Method::OutsideLogin]),
            ),
            // An app's login is not the organization's own, though it counts for the same organization.
            (
                &[Method::OutsideLogin],
                true,
                &[taken],
                method(&[Method::OutsideLogin]),
            ),
        ] {
            let rules = rules(methods, second_step);
            assert_eq!(rules.take(here, proven), taken, "{rules:?} {proven:?}");
        }
    }

    fn belongs_to(rules: Rules) -> RulesRow {
        RulesRow {
            organization: OrganizationId::new(),
            rules,
        }
    }

    fn missing(session: &SessionRow, organization: OrganizationId, rules: &Rules) -> Missing {
        session.proofs_for(organization, rules, NOW).unwrap_err()
    }

    #[test]
    fn what_was_proven_is_held_against_the_rules() {
        use Method::*;
        let here = OrganizationId::new();
        let outside = Proven::SignIn(SignedInBy::OutsideLogin(crate::OutsideLogin::only(here)));
        let recovery = Proven::SecondStep(SecondStep::RecoveryCode);
        let usual = Rules::default();
        let open = rules(&[Passkey, Password, EmailCode], false);
        let only_outside = rules(&[OutsideLogin], true);
        let ask = |methods: &[Method]| Some(Missing::Method(methods.iter().copied().collect()));

        for (proven, rules, expected) in [
            (vec![PASSKEY], &usual, None),
            (vec![PASSWORD, TOTP], &usual, None),
            (vec![TOTP, PASSWORD], &usual, None),
            (vec![PASSWORD, recovery], &usual, None),
            (vec![PASSWORD, PASSKEY], &usual, None),
            (vec![PASSWORD], &open, None),
            (vec![EMAIL_CODE], &open, None),
            (vec![outside], &only_outside, None),
            (vec![PASSWORD], &usual, Some(Missing::SecondStep)),
            // One way to sign in is no second step for another.
            (
                vec![PASSWORD, EMAIL_CODE],
                &usual,
                Some(Missing::SecondStep),
            ),
            (vec![EMAIL_CODE, TOTP], &usual, ask(&[Passkey, Password])),
            (vec![PASSKEY, TOTP], &only_outside, ask(&[OutsideLogin])),
            (vec![outside], &usual, ask(&[Passkey, Password])),
            (
                vec![PASSKEY],
                &super::Rules {
                    methods: BTreeSet::new(),
                    ..usual.clone()
                },
                ask(&[]),
            ),
            // A second step alone is not a sign-in.
            (vec![TOTP], &usual, Some(Missing::SignIn)),
            (vec![], &open, Some(Missing::SignIn)),
        ] {
            let answer = session(&proven).proofs_for(here, rules, NOW);
            assert_eq!(answer.err(), expected, "{proven:?} for {rules:?}");
        }
    }

    #[test]
    fn an_outside_login_proves_nothing_to_another_organization() {
        let (here, there) = (OrganizationId::new(), OrganizationId::new());
        let outside = Proven::SignIn(SignedInBy::OutsideLogin(crate::OutsideLogin::only(there)));
        let any = rules(
            &[Method::Passkey, Method::Password, Method::OutsideLogin],
            true,
        );
        let refused = Missing::Method(any.methods.clone());
        assert_eq!(missing(&session(&[outside]), here, &any), refused);
        assert_eq!(missing(&session(&[outside, TOTP]), here, &any), refused);
        assert!(session(&[outside]).proofs_for(there, &any, NOW).is_ok());

        // Nor is it mentioned among what counts.
        let both = session(&[outside, PASSKEY]).proofs_for(here, &any, NOW);
        assert_eq!(both.unwrap().proofs, [ProofRow::new(PASSKEY, NOW - HOUR)]);
    }

    #[test]
    fn a_sign_in_counts_for_as_long_as_the_organization_says() {
        let here = OrganizationId::new();
        let rules = Rules {
            longest_hours: 2,
            ..Rules::default()
        };
        let aged = |proven: &[Proven], age| {
            let mut session = session(proven);
            session.proofs[0].at = NOW - age;
            session.proofs_for(here, &rules, NOW).err()
        };
        assert_eq!(aged(&[PASSKEY], 2 * HOUR - SECOND), None);
        assert_eq!(aged(&[PASSKEY], 2 * HOUR), Some(Missing::SignIn));
        assert_eq!(aged(&[TOTP, PASSWORD], 2 * HOUR - SECOND), None);
        let old_step = aged(&[TOTP, PASSWORD], 2 * HOUR);
        assert_eq!(old_step, Some(Missing::SecondStep));
    }

    /// One time is written down for all that counts, so none of it may be older.
    #[test]
    fn the_latest_way_in_counts_and_nothing_older() {
        let here = OrganizationId::new();
        let (usual, open) = (Rules::default(), rules(&[Method::Password], false));
        let passkeys = rules(&[Method::Passkey], true);
        // Hours ago, and the numbers of those that count.
        for (proofs, rules, since, counts) in [
            (vec![(PASSKEY, 5)], &usual, 5, vec![0]),
            (vec![(PASSKEY, 5), (TOTP, 1)], &usual, 5, vec![0, 1]),
            (vec![(PASSWORD, 5), (TOTP, 1)], &usual, 5, vec![0, 1]),
            (vec![(TOTP, 5), (PASSWORD, 1)], &usual, 5, vec![0, 1]),
            (vec![(PASSWORD, 5), (PASSKEY, 1)], &usual, 1, vec![1]),
            // The password alone would not do, so it makes the passkey no younger.
            (vec![(PASSKEY, 5), (PASSWORD, 1)], &usual, 5, vec![0, 1]),
            (vec![(PASSKEY, 5), (PASSWORD, 1)], &passkeys, 5, vec![0, 1]),
            (vec![(TOTP, 5), (PASSWORD, 1)], &open, 1, vec![1]),
            (
                vec![(PASSWORD, 5), (TOTP, 4), (PASSKEY, 3)],
                &usual,
                3,
                vec![2],
            ),
        ] {
            let mut session = session(&[]);
            let proof = |(proven, hours): &(_, i32)| ProofRow::new(*proven, NOW - *hours * HOUR);
            session.proofs = proofs.iter().map(proof).collect();
            let expected = Counted {
                since: NOW - since * HOUR,
                taken: match (&proofs[..], rules == &passkeys) {
                    ([passkey, _], true) => vec![passkey.0],
                    _ => counts.iter().map(|at| proofs[*at].0).collect(),
                },
                proofs: counts
                    .iter()
                    .map(|at| session.proofs[*at].clone())
                    .collect(),
            };
            let counted = session.proofs_for(here, rules, NOW);
            assert_eq!(counted, Ok(expected), "{proofs:?}");
        }
    }

    /// An app is told of a way to sign in only what the organization itself takes (refusal R48).
    #[test]
    fn a_way_that_the_rules_do_not_take_is_not_said_to_be_taken() {
        let code = Proven::SignIn(SignedInBy::EmailCode);
        let taken = |methods: &[Method], second_step, proven: &[Proven]| {
            let session = session(proven);
            let rules = rules(methods, second_step);
            let counted = session.proofs_for(OrganizationId::new(), &rules, NOW);
            counted.unwrap().taken
        };
        let password = [Method::Password];
        assert_eq!(taken(&password, false, &[code, PASSWORD]), [PASSWORD]);
        assert_eq!(
            taken(&password, true, &[code, PASSWORD, TOTP]),
            [PASSWORD, TOTP]
        );
        let both = [Method::Password, Method::EmailCode];
        assert_eq!(taken(&both, false, &[code, PASSWORD]), [code, PASSWORD]);
    }

    #[test]
    fn a_sign_in_to_an_app_is_held_against_the_rules_of_today() {
        let here = OrganizationId::new();
        let outside = Proven::SignIn(SignedInBy::OutsideLogin(crate::OutsideLogin::only(here)));
        let app_session = |methods: &[Proven]| AppSessionRow {
            organization: here,
            session: None,
            person_disabled_at: None,
            ended_at: None,
            auth_time: NOW - 3 * HOUR,
            methods: methods.to_vec(),
        };
        let usual = Rules::default();
        let longest = |longest_hours| Rules {
            longest_hours,
            ..Rules::default()
        };
        for (methods, rules, expected) in [
            (vec![PASSKEY], &usual, None),
            (vec![PASSWORD, TOTP], &usual, None),
            (vec![PASSWORD], &usual, Some(Missing::SecondStep)),
            (vec![outside], &rules(&[Method::OutsideLogin], true), None),
            (
                vec![PASSKEY],
                &rules(&[Method::OutsideLogin], true),
                Some(Missing::Method(BTreeSet::from([Method::OutsideLogin]))),
            ),
            (vec![PASSKEY], &longest(4), None),
            (vec![PASSKEY], &longest(3), Some(Missing::SignIn)),
        ] {
            let answer = app_session(&methods).proofs_for(rules, NOW);
            assert_eq!(answer.clone().err(), expected, "{methods:?} for {rules:?}");
            if let Ok(counted) = answer {
                assert_eq!(counted.since, NOW - 3 * HOUR);
                assert_eq!(counted.proofs.len(), methods.len());
            }
        }
    }

    #[test]
    fn someone_who_was_away_too_long_signs_in_again() {
        let here = OrganizationId::new();
        let rules = Rules {
            idle_minutes: 90,
            ..Rules::default()
        };
        let limit = Duration::minutes(90);
        let short = limit - SECOND;
        for (since, before, before_this_session, open) in [
            (short, short, short, true),
            (limit, Duration::ZERO, Duration::ZERO, false),
            // They are back, and were seen just now for another organization.
            (Duration::ZERO, limit, Duration::ZERO, false),
            // The same, and proved something else since.
            (Duration::ZERO, Duration::ZERO, limit, false),
        ] {
            let mut session = session(&[PASSKEY]);
            session.last_seen_at = NOW - since;
            session.idle = before;
            session.proofs[0].idle = before_this_session;
            let expected = (!open).then_some(Missing::SignIn);
            assert_eq!(session.proofs_for(here, &rules, NOW).err(), expected);
            let strict = belongs_to(rules.clone());
            assert_eq!(session.is_open(std::slice::from_ref(&strict), NOW), open);
            // Another organization is more patient.
            assert!(session.is_open(&[strict, belongs_to(Rules::default())], NOW));
        }
    }

    /// Refusal R22: what one organization sees of someone in its apps says nothing to another.
    #[test]
    fn work_in_an_organizations_apps_counts_there_and_nowhere_else() {
        let quarter = Rules {
            idle_minutes: 15,
            ..Rules::default()
        };
        let [at_work, elsewhere] = [(); 2].map(|()| belongs_to(quarter.clone()));
        let seen = |last_seen_at, idle| SeenRow {
            organization: at_work.organization,
            last_seen_at,
            idle,
        };
        let is_enough = |session: &SessionRow, row: &RulesRow| {
            let enough = session
                .proofs_for(row.organization, &row.rules, NOW)
                .is_ok();
            let alone = std::slice::from_ref(row);
            assert_eq!(session.is_open(alone, NOW), enough);
            assert_eq!(session.fully_signed_in(alone, &ALL, NOW).is_ok(), enough);
            enough
        };
        // An hour since Hallkeep's own page, and at work until now.
        let mut session = session(&[PASSKEY]);
        assert!(!is_enough(&session, &at_work) && !is_enough(&session, &elsewhere));
        session.seen_in = vec![seen(NOW, 14 * Duration::MINUTE)];
        assert!(is_enough(&session, &at_work) && !is_enough(&session, &elsewhere));
        let both = [at_work.clone(), elsewhere.clone()];
        assert!(session.is_open(&both, NOW));
        assert_eq!(
            session.fully_signed_in(&both, &ALL, NOW),
            Err(Missing::SignIn)
        );
        // A new session, and one after that, take along what each of them knows. What is proven now is new
        // to both.
        let next = |session: &SessionRow, proven, belongs_to: &[RulesRow]| SessionRow {
            last_seen_at: NOW,
            idle: Duration::ZERO,
            seen_in: Vec::new(),
            proofs: session.stepped_up(ProofRow::new(proven, NOW), belongs_to, NOW),
            ..session.clone()
        };
        let once = next(&session, TOTP, &both);
        let twice = next(&once, PASSWORD, &both);
        assert!(is_enough(&once, &at_work) && !is_enough(&once, &elsewhere));
        assert!(is_enough(&twice, &at_work) && is_enough(&twice, &elsewhere));
        for stepped_up in [&once, &twice] {
            let old = &stepped_up.proofs[0];
            let by = vec![(at_work.organization, 14 * Duration::MINUTE)];
            assert_eq!((old.idle, &old.idle_by), (HOUR, &by));
        }
        // What was over stays over, also when they left meanwhile and are back.
        let left = next(&once, TOTP, std::slice::from_ref(&elsewhere));
        assert!(!is_enough(&next(&left, TOTP, &both), &at_work));
        let mut over = session.clone();
        over.seen_in = vec![seen(NOW - 15 * Duration::MINUTE, Duration::ZERO)];
        let over = next(&over, TOTP, &both);
        assert!(!is_enough(&over, &at_work));
        assert!(!is_enough(&next(&over, TOTP, &both), &at_work));
        assert!(is_enough(&next(&over, PASSKEY, &both), &at_work));

        // The other way round too: Hallkeep's page hides no time that the organization knows of.
        session.last_seen_at = NOW;
        session.seen_in = vec![seen(NOW, 15 * Duration::MINUTE)];
        assert!(!is_enough(&session, &at_work) && is_enough(&session, &elsewhere));
    }

    #[test]
    fn a_new_proof_makes_no_old_one_younger() {
        let mut old = session(&[PASSKEY, PASSWORD]);
        old.idle = 3 * HOUR;
        old.proofs[1].idle = 5 * HOUR;
        let proof = |proven, at, idle| ProofRow {
            idle,
            ..ProofRow::new(proven, at)
        };
        let before = NOW - HOUR;
        assert_eq!(
            old.stepped_up(ProofRow::new(TOTP, NOW), &[], NOW),
            [
                proof(PASSKEY, before, 3 * HOUR),
                proof(PASSWORD, before, 5 * HOUR),
                proof(TOTP, NOW, Duration::ZERO),
            ]
        );
        // Being away until this moment counts too, and the same proof takes the place of the old.
        old.last_seen_at = NOW - 4 * HOUR;
        assert_eq!(
            old.stepped_up(ProofRow::new(PASSWORD, NOW), &[], NOW),
            [
                proof(PASSKEY, before, 4 * HOUR),
                proof(PASSWORD, NOW, Duration::ZERO),
            ]
        );
    }

    /// Whoever signs in again begins anew. A passkey takes the place of a password, and not of an outside login, which
    /// gets no younger by it.
    #[test]
    fn an_outside_login_and_ones_own_means_stand_beside_each_other() {
        let here = OrganizationId::new();
        let outside = Proven::SignIn(SignedInBy::OutsideLogin(crate::OutsideLogin::only(here)));
        let mut before = session(&[PASSWORD, TOTP, outside]);
        let old = NOW - 2 * HOUR;
        for proof in &mut before.proofs {
            proof.at = old;
        }
        let only_outside = [RulesRow {
            organization: here,
            ..belongs_to(rules(&[Method::OutsideLogin], false))
        }];
        let again = |new, belongs_to: &[RulesRow]| {
            let proofs = before.signed_in_again(ProofRow::new(new, NOW), belongs_to, NOW);
            let proofs = proofs.iter().map(|proof| (proof.proven, proof.at));
            proofs.collect::<Vec<_>>()
        };
        assert_eq!(
            again(PASSKEY, &only_outside),
            [(outside, old), (PASSKEY, NOW)]
        );
        assert_eq!(
            again(outside, &only_outside),
            [(PASSWORD, old), (TOTP, old), (outside, NOW)]
        );
        // They have left it.
        assert_eq!(again(PASSKEY, &[]), [(PASSKEY, NOW)]);

        // The organization goes by the outside login's own time.
        let mut session = session(&[]);
        session.proofs = before.signed_in_again(ProofRow::new(PASSKEY, NOW), &only_outside, NOW);
        let rules = &only_outside[0].rules;
        let since = |rules: &Rules| session.proofs_for(here, rules, NOW).map(|all| all.since);
        assert_eq!(since(rules), Ok(old));
        let mut lately = rules.clone();
        lately.longest_hours = 1;
        let missing = Missing::Method(BTreeSet::from([Method::OutsideLogin]));
        assert_eq!(since(&lately), Err(missing));
    }

    #[test]
    fn an_outside_login_goes_with_the_membership() {
        let (left, stayed) = (belongs_to(Rules::default()), belongs_to(Rules::default()));
        let theirs = Proven::SignIn(SignedInBy::OutsideLogin(crate::OutsideLogin::only(
            left.organization,
        )));
        let session = session(&[theirs]);
        let stayed_only = std::slice::from_ref(&stayed);
        let both = [stayed.clone(), left];
        assert!(session.is_open(&both, NOW));
        assert!(!session.is_open(stayed_only, NOW));
        assert!(!session.is_open(&[], NOW));
        assert_eq!(
            session
                .stepped_up(ProofRow::new(TOTP, NOW), &both, NOW)
                .len(),
            2
        );
        assert_eq!(
            session.stepped_up(ProofRow::new(TOTP, NOW), stayed_only, NOW),
            [ProofRow::new(TOTP, NOW)]
        );
    }

    #[test]
    fn a_session_is_open_until_something_ends_it() {
        let open = session(&[PASSWORD]);
        assert!(open.is_open(&[], NOW));
        assert!(!session(&[TOTP]).is_open(&[], NOW));
        assert!(open.is_open(&[], open.expires_at - SECOND));
        assert!(!open.is_open(&[], open.expires_at));
        for ended in [
            SessionRow {
                revoked_at: Some(NOW),
                ..open.clone()
            },
            SessionRow {
                person_disabled_at: Some(NOW),
                ..open.clone()
            },
        ] {
            assert!(!ended.is_open(&[], NOW));
        }
        // Without an organization the usual limits hold.
        let long_ago = SessionRow {
            last_seen_at: NOW - 24 * HOUR,
            ..open
        };
        assert!(!long_ago.is_open(&[], NOW));
    }

    #[test]
    fn rules_that_nobody_can_meet_close_only_their_own_organization() {
        let here = session(&[PASSKEY]);
        for broken in [
            Rules::unreadable(),
            Rules {
                idle_minutes: 0,
                ..Rules::default()
            },
            Rules {
                longest_hours: 0,
                ..Rules::default()
            },
        ] {
            let row = belongs_to(broken.clone());
            assert!(here.proofs_for(row.organization, &broken, NOW).is_err());
            assert!(here.is_open(std::slice::from_ref(&row), NOW), "{broken:?}");
            let ends = session_ends_at(&here.proofs, &[row]);
            assert_eq!(ends, Some(NOW - HOUR + Duration::days(7)));
        }
    }

    /// How long another organization would have let them stay would tell of it.
    #[test]
    fn an_outside_login_lasts_as_long_as_its_own_organization_says() {
        let hours = |longest_hours| {
            belongs_to(Rules {
                longest_hours,
                idle_minutes: longest_hours * 60,
                ..Rules::default()
            })
        };
        let (strict, patient) = (hours(2), hours(9));
        let theirs = Proven::SignIn(SignedInBy::OutsideLogin(crate::OutsideLogin::only(
            strict.organization,
        )));
        let both = [strict.clone(), patient];
        let mut here = session(&[theirs, TOTP]);
        for (age, open) in [(2 * HOUR - SECOND, true), (2 * HOUR, false)] {
            here.proofs[0].at = NOW - age;
            assert_eq!(here.is_open(&both, NOW), open);
            assert_eq!(here.is_open(std::slice::from_ref(&strict), NOW), open);
        }
        let ends_at = |proofs: &[ProofRow]| session_ends_at(proofs, &both);
        assert_eq!(ends_at(&here.proofs), Some(NOW));
        // Their own passkey counts in both, and an earlier one can still be what lasts longest.
        let own = [
            ProofRow::new(PASSKEY, NOW - HOUR),
            ProofRow::new(theirs, NOW),
        ];
        assert_eq!(ends_at(&own), Some(NOW + 8 * HOUR));
    }

    #[test]
    fn a_full_sign_in_takes_what_every_organization_asks() {
        use Method::*;
        let of = OrganizationId::new();
        let outside = Proven::SignIn(SignedInBy::OutsideLogin(crate::OutsideLogin::only(of)));
        let usual = Rules::default;
        let ask = |methods: &[Method]| Some(Missing::Method(methods.iter().copied().collect()));
        let alone = || rules(&[Password], false);
        let only_outside = || rules(&[OutsideLogin], false);
        let no_idle = |rules| Rules {
            idle_minutes: 0,
            ..rules
        };
        let no_method = || rules(&[], false);
        for (proven, rules, expected) in [
            (vec![PASSKEY], vec![], None),
            (vec![PASSWORD, TOTP], vec![], None),
            (vec![PASSWORD], vec![], Some(Missing::SecondStep)),
            (vec![EMAIL_CODE], vec![], ask(&[Passkey, Password])),
            (vec![PASSWORD], vec![alone()], None),
            (
                vec![PASSWORD],
                vec![alone(), usual()],
                Some(Missing::SecondStep),
            ),
            (vec![PASSWORD, TOTP], vec![alone(), usual()], None),
            (
                vec![PASSWORD, TOTP],
                vec![usual(), rules(&[Passkey], true)],
                ask(&[Passkey]),
            ),
            // No means of theirs opens such an organization, so the usual rules stand in.
            (
                vec![PASSWORD],
                vec![only_outside()],
                Some(Missing::SecondStep),
            ),
            // They stay beside another organization's rules.
            (
                vec![PASSWORD],
                vec![only_outside(), alone()],
                Some(Missing::SecondStep),
            ),
            (vec![PASSWORD, TOTP], vec![only_outside(), alone()], None),
            (vec![PASSKEY], vec![only_outside()], None),
            // A rule that nobody can meet keeps nobody from their own means: the usual stands in.
            (vec![PASSKEY], vec![no_method()], None),
            (vec![PASSWORD, TOTP], vec![usual(), no_method()], None),
            (
                vec![PASSWORD],
                vec![alone(), no_method()],
                Some(Missing::SecondStep),
            ),
            (vec![PASSWORD, TOTP], vec![no_idle(usual())], None),
            (vec![PASSWORD], vec![no_idle(alone())], None),
            // It does not undo the others.
            (
                vec![PASSWORD, TOTP],
                vec![no_idle(rules(&[Passkey], true))],
                ask(&[Passkey]),
            ),
            (vec![PASSKEY], vec![no_idle(rules(&[Passkey], true))], None),
            // Nobody knows what these asked for, so it takes the strongest.
            (vec![PASSKEY], vec![Rules::unreadable()], None),
            (
                vec![PASSWORD, TOTP],
                vec![usual(), Rules::unreadable()],
                ask(&[Passkey]),
            ),
            // An organization's word is no means of the person's own.
            (vec![outside], vec![], Some(Missing::AnotherWay)),
            (
                vec![outside, TOTP],
                vec![rules(&[OutsideLogin, Passkey], false)],
                Some(Missing::AnotherWay),
            ),
            (
                vec![outside, PASSWORD],
                vec![rules(&[OutsideLogin, Password], true)],
                Some(Missing::SecondStep),
            ),
        ] {
            let belongs_to: Vec<_> = rules.into_iter().map(belongs_to).collect();
            let answer = session(&proven).fully_signed_in(&belongs_to, &ALL, NOW);
            assert_eq!(answer.err(), expected, "{proven:?} for {belongs_to:?}");
        }
        // The oldest that was needed counts.
        let mut both = session(&[PASSWORD, PASSKEY]);
        both.proofs[1].at = NOW;
        let [usual, alone] = [usual(), alone()].map(belongs_to);
        let since = both.fully_signed_in(std::slice::from_ref(&usual), &ALL, NOW);
        assert_eq!(since, Ok(NOW));
        let since = both.fully_signed_in(&[usual, alone], &ALL, NOW);
        assert_eq!(since, Ok(NOW - HOUR));
    }

    /// A stricter organization wants what they do not have, and they are to set it up.
    #[test]
    fn who_has_nothing_that_is_taken_shows_two_things() {
        use Method::*;
        let one_step = rules(&[Password, EmailCode], false);
        let passkeys = rules(&[Passkey], true);
        let passwords = rules(&[Password], true);
        let password = Has { passkeys: 0, ..ALL };
        let with_step = Has {
            second_step: true,
            ..password
        };
        let passkey = Has {
            password_since: None,
            ..ALL
        };
        let just_set = Has {
            password_since: Some(NOW - 14 * Duration::MINUTE),
            ..password
        };
        let ask = |methods: &[Method]| Some(Missing::Method(methods.iter().copied().collect()));
        let step = Some(Missing::SecondStep);
        for (proven, has, rules, expected) in [
            // A password where a passkey is asked for.
            (
                vec![PASSWORD],
                password,
                vec![&one_step, &passkeys],
                ask(&[Passkey]),
            ),
            (
                vec![EMAIL_CODE],
                password,
                vec![&one_step, &passkeys],
                ask(&[Passkey]),
            ),
            (
                vec![PASSWORD, EMAIL_CODE],
                password,
                vec![&one_step, &passkeys],
                None,
            ),
            (
                vec![PASSWORD, TOTP],
                with_step,
                vec![&one_step, &passkeys],
                None,
            ),
            // A second step where they have none.
            (vec![PASSWORD], password, vec![&passwords], step.clone()),
            (vec![PASSWORD, EMAIL_CODE], password, vec![&passwords], None),
            // And a passkey where a password is asked for.
            (vec![PASSKEY], passkey, vec![&passwords], None),
            (
                vec![EMAIL_CODE],
                passkey,
                vec![&passwords],
                ask(&[Password]),
            ),
            // What they have, they show.
            (
                vec![PASSWORD, EMAIL_CODE],
                ALL,
                vec![&passkeys],
                ask(&[Passkey]),
            ),
            (vec![PASSWORD], with_step, vec![&one_step], step.clone()),
            (
                vec![PASSWORD, EMAIL_CODE],
                with_step,
                vec![&one_step, &passkeys],
                step,
            ),
            (vec![PASSKEY], with_step, vec![], None),
            // Nobody knows what these take.
            (
                vec![PASSWORD, TOTP],
                with_step,
                vec![&Rules::unreadable()],
                ask(&[Passkey]),
            ),
            (
                vec![TOTP],
                with_step,
                vec![&passkeys],
                Some(Missing::AnotherWay),
            ),
        ] {
            let rules = rules.into_iter().cloned();
            let belongs_to: Vec<_> = rules.map(belongs_to).collect();
            let answer = session(&proven).fully_signed_in(&belongs_to, &has, NOW);
            assert_eq!(answer.err(), expected, "{proven:?} {has:?} {belongs_to:?}");
        }
        let mut known = session(&[PASSWORD]);
        known.proofs[0].at = NOW - 14 * Duration::MINUTE;
        let theirs = [belongs_to(passkeys.clone())];
        let shown = known.fully_signed_in(&theirs, &just_set, NOW);
        assert_eq!(shown, Ok(known.proofs[0].at));
        // Not with what is too old for that organization.
        let mut old = session(&[PASSWORD, EMAIL_CODE]);
        old.proofs[0].at = NOW - 8 * 24 * HOUR;
        let refused = old.fully_signed_in(&theirs, &password, NOW);
        assert_eq!(refused, Err(Missing::Method(passkeys.methods)));
        for proof in &mut old.proofs {
            proof.at = NOW - 8 * 24 * HOUR;
        }
        let refused = old.fully_signed_in(&[belongs_to(passwords)], &password, NOW);
        assert_eq!(refused, Err(Missing::SignIn));
    }

    #[test]
    fn a_session_ends_with_its_last_sign_in() {
        let hours = |longest_hours| {
            belongs_to(Rules {
                longest_hours,
                ..Rules::default()
            })
        };
        let proofs = [
            ProofRow::new(PASSWORD, NOW - 9 * HOUR),
            ProofRow::new(PASSKEY, NOW - 2 * HOUR),
            ProofRow::new(TOTP, NOW),
        ];
        let signed_in = NOW - 2 * HOUR;
        let ends_at = |rules: &[RulesRow]| session_ends_at(&proofs, rules);
        assert_eq!(ends_at(&[]), Some(signed_in + Duration::days(7)));
        assert_eq!(ends_at(&[hours(5), hours(8)]), Some(signed_in + 8 * HOUR));
        assert_eq!(session_ends_at(&proofs[2..], &[]), None);
        // The longest that rules can say does not overflow.
        assert!(ends_at(&[hours(u16::MAX)]).is_some());
    }

    #[test]
    fn that_someone_is_there_is_noted_once_a_minute() {
        let session = SessionRow {
            last_seen_at: NOW,
            ..session(&[PASSKEY])
        };
        assert!(!session.is_to_be_noted(NOW + Duration::seconds(59)));
        assert!(session.is_to_be_noted(NOW + Duration::minutes(1)));
        let [here, elsewhere] = [(); 2].map(|()| OrganizationId::new());
        let session = SessionRow {
            last_seen_at: NOW - HOUR,
            seen_in: vec![SeenRow {
                organization: here,
                last_seen_at: NOW,
                idle: Duration::ZERO,
            }],
            ..session
        };
        for (idle_minutes, seconds) in [(1, 30), (2, 60), (15, 60), (1440, 60)] {
            let rules = Rules {
                idle_minutes,
                ..Rules::default()
            };
            let noted =
                |of, seconds| session.to_be_noted_for(of, &rules, NOW + Duration::seconds(seconds));
            assert_eq!(noted(here, seconds - 1), None);
            assert_eq!(noted(here, seconds), Some(NOW));
            assert_eq!(noted(elsewhere, 0), Some(NOW - HOUR));
        }
    }
}
