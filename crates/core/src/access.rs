//! The decision on who gets in, which is made here and nowhere else (ADR 0007). How it is asked, and
//! what keeps a check from being left out, is in the crate's own documentation.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::session::Counted;
use crate::{
    Acting, AppId, AppSessionId, AppSessionRow, Has, KnownServer, MembershipId, Mention, Method,
    OrganizationId, OutsideLogin, OutsideLoginId, Permission, PersonId, ProofRow, Proven, Role,
    Rules, RulesRow, SecondStep, SessionId, SessionRow, SignedInBy, Storage, Through,
};

/// Where the decision reads. Only the `store` crate implements this.
pub trait AccessStorage: Storage {
    /// Everything about whether this person, in this session, may open the app, or without an app,
    /// their organizations themselves. All of it is from one moment, and nothing is from a cache.
    fn access_rows(
        &self,
        person: PersonId,
        session: SessionId,
        app: Option<AppId>,
    ) -> impl Future<Output = Result<AccessRows, Self::Error>> + Send;

    /// The same for something that rests on this person's sign-in to an app.
    fn app_session_rows(
        &self,
        person: PersonId,
        app_session: AppSessionId,
    ) -> impl Future<Output = Result<AppSessionRows, Self::Error>> + Send;

    /// What this person could show, whatever they did show.
    fn what_they_have(
        &self,
        person: PersonId,
    ) -> impl Future<Output = Result<Has, Self::Error>> + Send;

    /// The same with the session at Hallkeep that the sign-in goes with now, from the same moment.
    fn there_rows(
        &self,
        person: PersonId,
        app_session: AppSessionId,
    ) -> impl Future<Output = Result<ThereRows, Self::Error>> + Send;
}

/// What there is to judge.
#[derive(Clone, Debug)]
pub struct AccessRows {
    /// None when there is no such session, or it is not this person's.
    pub session: Option<SessionRow>,
    /// All of the person's memberships, also those that have ended.
    pub memberships: Vec<MembershipRow>,
    /// None when none was asked for, or it does not exist.
    pub app: Option<AppRow>,
}

/// What there is to judge when a sign-in to an app is used again.
#[derive(Clone, Debug)]
pub struct AppSessionRows {
    /// None when there is no such sign-in, or it is not this person's.
    pub app_session: Option<AppSessionRow>,
    /// All of the person's memberships, with their access to the app that this is a sign-in to.
    pub memberships: Vec<MembershipRow>,
    pub app: Option<AppRow>,
}

/// What there is to judge where each request of a person is seen.
#[derive(Clone, Debug)]
pub struct ThereRows {
    pub again: AppSessionRows,
    /// None when it is gone, or the sign-in to the app is.
    pub session: Option<SessionRow>,
}

#[derive(Clone, Debug)]
pub struct MembershipRow {
    pub id: MembershipId,
    pub organization: OrganizationId,
    pub ended_at: Option<OffsetDateTime>,
    /// None when the organization is hidden from the person, as it is once the membership has ended.
    pub shown: Option<OrganizationRow>,
    /// The roles held inside Hallkeep.
    pub inside: Vec<Role>,
    /// The names of the groups the member is in.
    pub groups: BTreeSet<String>,
    /// One for each time access to the app was given, to the member or to one of their groups, with
    /// the role in the app that came with it. Without any, there is no access.
    pub access: Vec<Option<String>>,
}

#[derive(Clone, Debug)]
pub struct OrganizationRow {
    pub name: String,
    pub title: String,
    pub rules: Rules,
}

#[derive(Clone, Debug)]
pub struct AppRow {
    pub name: Mention<AppId>,
    pub owner: OrganizationId,
    pub disabled_at: Option<OffsetDateTime>,
    /// Which of the person's organizations it is open to.
    pub serves: BTreeSet<OrganizationId>,
}

/// Whether someone may open an app.
#[derive(Debug)]
#[must_use = "nobody gets in, or is told why not, without looking at this"]
#[allow(
    clippy::large_enum_variant,
    reason = "there is one for each request, and nobody keeps it"
)]
pub enum Decision {
    Granted(Granted),
    /// They have access through several of their organizations. Ask which one, and decide again with
    /// it. Nothing is granted yet, and the one they choose can still ask for another proof.
    Choose(Vec<Choice>),
    Refused(Refused),
}

/// Someone may open an app, now. See the crate's documentation for what it is worth.
#[derive(Debug)]
#[must_use]
pub struct Granted {
    app: Mention<AppId>,
    app_owner: OrganizationId,
    person: PersonId,
    session: Option<SessionId>,
    place: Place,
    tells: SignInTells,
    taken: Vec<Proven>,
}

/// What the decision has for an app to be told. Nobody gets in with it: that takes a [`Granted`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInTells {
    /// The organization the access was given in, as it is called now. What the person belongs to
    /// besides is not told.
    pub organization: Mention<OrganizationId>,
    /// The person's roles in the app.
    pub roles: BTreeSet<String>,
    /// The names of the person's groups. None when they came through another organization than the
    /// app's own: a group there can have the same name as one here, and its admins would decide who is
    /// in it.
    pub groups: Option<BTreeSet<String>>,
    /// When the person signed in, as far as it counts for the organization.
    pub auth_time: OffsetDateTime,
    /// What was proven, as far as it counts for the organization.
    pub proofs: Vec<ProofRow>,
}

/// An admin tries an app as themselves. Nothing is granted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tried {
    /// Why they would not get in as things are.
    pub now: Result<(), Reason>,
    /// What the app would be told of them, if it were turned on and open to the organization that they come
    /// through, and they had access to it there. None when a named one is not theirs, or the one that they come
    /// through asks for a proof that they have not shown.
    pub tells: Option<SignInTells>,
    /// [`Granted::taken`], where that is known.
    pub taken: Vec<Proven>,
    /// None when a named one is not theirs.
    pub through: Option<TriedThrough>,
}

/// The organization that a trial speaks for: the one that the request names, or the one that they have access in.
/// Of several it is the app's own, or else the first that would let them in. Without any it is the app's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriedThrough {
    pub title: String,
    /// Whether the app belongs to it.
    pub is_own: bool,
    /// The titles of all that they would be asked to choose from. Empty when nobody asks.
    pub choices: Vec<String>,
}

/// One of a person's places: an organization, and their membership there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub organization: OrganizationId,
    pub membership: MembershipId,
}

/// An organization to choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub place: Place,
    pub title: String,
}

/// Someone may not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub reason: Reason,
    /// The person's places that the reason is about, for the audit logs it belongs in. Empty when it
    /// is about none, and then no organization is told.
    pub places: Vec<Place>,
    /// The organization that the app belongs to, when it is about how that has set the app. It is
    /// told that someone was turned away, and not who.
    pub app_owner: Option<OrganizationId>,
}

/// Why someone does not get in. The first that applies, in the order here, but for
/// [`Reason::ProofMissing`]: that the session is over comes before everything, so that an old cookie
/// learns nothing, and what an organization asks for comes last.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    #[error("This person is disabled in the whole installation. An operator can enable them.")]
    Disabled,
    #[error(
        "The app is turned off or was removed. An admin of the organization it belongs to can turn it on."
    )]
    AppOff,
    #[error(
        "This person does not belong to an organization that uses this. An admin there can invite them."
    )]
    NotAMember,
    #[error(
        "This person's membership has ended. An admin of the organization can invite them again."
    )]
    Ended,
    #[error(
        "This person was not given access to the app. An admin of their organization can give it, to them or to a group they are in."
    )]
    NoAccess,
    #[error(transparent)]
    ProofMissing(#[from] Missing),
}

/// What the person has to prove first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Missing {
    /// There is no session, or it is too old for the organization.
    #[error("The session is over. Sign in again.")]
    SignIn,
    /// They are signed in through the outside login of an organization, which says nothing to any
    /// other. Whether they belong to another is not told, nor what it would ask for: whoever runs
    /// that login could sign in as anyone there, and would learn where else each of them belongs.
    #[error(
        "How this person signed in counts only in the organization whose login it was. Sign in another way."
    )]
    AnotherWay,
    /// They are signed in, and not in a way this organization accepts. These are the ones it does.
    #[error("The organization asks for another way to sign in. Sign in with one it accepts.")]
    Method(BTreeSet<Method>),
    #[error("The organization asks for a second step. Complete one.")]
    SecondStep,
}

impl Reason {
    /// A name for programs, which never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Disabled => "person_disabled",
            Self::AppOff => "app_off",
            Self::NotAMember => "not_a_member",
            Self::Ended => "membership_ended",
            Self::NoAccess => "no_access",
            Self::ProofMissing(Missing::SignIn) => "sign_in_missing",
            Self::ProofMissing(Missing::AnotherWay) => "another_way_missing",
            Self::ProofMissing(Missing::Method(_)) => "sign_in_method_missing",
            Self::ProofMissing(Missing::SecondStep) => "second_step_missing",
        }
    }
}

impl Granted {
    pub fn app(&self) -> &Mention<AppId> {
        &self.app
    }

    /// The organization the app belongs to, whose id for the person it is given.
    pub fn app_owner(&self) -> OrganizationId {
        self.app_owner
    }

    pub fn person(&self) -> PersonId {
        self.person
    }

    /// The browser's session. Only [`decide_again`] can answer without one.
    pub fn session(&self) -> Option<SessionId> {
        self.session
    }

    /// Where the access was given. The organization need not be the app's own.
    pub fn place(&self) -> Place {
        self.place
    }

    /// All that there is for the app to be told.
    pub fn tells(&self) -> &SignInTells {
        &self.tells
    }

    pub fn organization(&self) -> &Mention<OrganizationId> {
        &self.tells.organization
    }

    pub fn roles(&self) -> &BTreeSet<String> {
        &self.tells.roles
    }

    pub fn groups(&self) -> Option<&BTreeSet<String>> {
        self.tells.groups.as_ref()
    }

    /// When the person signed in, as far as it counts for the organization: none of
    /// [`Granted::proofs`] is older. A sign-in to an app keeps this and the methods of the proofs, and
    /// [`decide_again`] holds them against the rules later.
    pub fn auth_time(&self) -> OffsetDateTime {
        self.tells.auth_time
    }

    /// What of [`Granted::proofs`] the organization's rules take, with every second step. A code by email is
    /// among the proofs also where it opens nothing, so whoever says to an app that somebody signed in as it
    /// asked goes by these.
    pub fn taken(&self) -> &[Proven] {
        &self.taken
    }

    /// What was proven, as far as it counts for the organization. An outside login of another one is
    /// not in it, so the app does not learn of that.
    pub fn proofs(&self) -> &[ProofRow] {
        &self.tells.proofs
    }
}

/// Whether a person may open an app, and through which membership.
///
/// `through` is the organization they chose after a [`Decision::Choose`].
pub async fn decide_access<S: AccessStorage>(
    storage: &S,
    person: PersonId,
    app: AppId,
    through: Option<OrganizationId>,
    session: SessionId,
    now: OffsetDateTime,
) -> Result<Decision, S::Error> {
    let rows = storage.access_rows(person, session, Some(app)).await?;
    Ok(match judge_app(person, through, session, rows, now) {
        Ok(decision) => decision,
        Err(refused) => Decision::Refused(refused),
    })
}

/// Whether a member of an organization could open an app through it, if they proved now all that it
/// asks for. It gives their roles in the app. This is [`decide_access`] itself, asked with a session in
/// which everything was just proven, so that nobody is told another answer than a sign-in gives.
///
/// It lets nobody in. What it does not say is what an organization may not know (ADR 0002): whether the
/// person is disabled in the whole installation, how they sign in, and where else they belong.
/// [`Reason::ProofMissing`] means that the organization's rules can be met by nobody.
pub fn judge_opening(
    app: AppRow,
    member: MembershipRow,
    now: OffsetDateTime,
) -> Result<BTreeSet<String>, Reason> {
    let organization = member.organization;
    let any = OutsideLogin::of(organization, OutsideLoginId::new(), Uuid::nil());
    let of_app = any.taken(KnownServer::Google, organization);
    let proofs = [
        Proven::SignIn(SignedInBy::Passkey),
        Proven::SignIn(SignedInBy::Password),
        Proven::SignIn(SignedInBy::EmailCode),
        Proven::SignIn(SignedInBy::OutsideLogin(any)),
        Proven::SignIn(SignedInBy::OutsideLogin(of_app)),
        Proven::SecondStep(SecondStep::Totp),
    ];
    let session = SessionRow {
        person_disabled_at: None,
        revoked_at: None,
        expires_at: now + Duration::HOUR,
        last_seen_at: now,
        idle: Duration::ZERO,
        seen_in: Vec::new(),
        proofs: proofs.map(|proven| ProofRow::new(proven, now)).to_vec(),
    };
    let rows = AccessRows {
        session: Some(session),
        memberships: vec![member],
        app: Some(app),
    };
    let (person, id) = (
        PersonId::from_uuid(Uuid::nil()),
        SessionId::from_uuid(Uuid::nil()),
    );
    match judge_app(person, Some(organization), id, rows, now) {
        Ok(Decision::Granted(granted)) => Ok(granted.tells.roles),
        // One membership leaves nothing to choose.
        Ok(Decision::Choose(_)) => Err(Reason::NoAccess),
        Ok(Decision::Refused(refused)) | Err(refused) => Err(refused.reason),
    }
}

/// What would come of it if someone who looks after an app opened it now, and what the app would be told.
/// None for everyone else, and for an app that does not exist. This is [`decide_access`] itself, asked
/// once with what there is and once with what somebody could still have to set. `named` is the organization
/// that the request names.
pub async fn decide_trying<S: AccessStorage>(
    storage: &S,
    person: PersonId,
    app: AppId,
    named: Option<OrganizationId>,
    session: SessionId,
    now: OffsetDateTime,
) -> Result<Option<Tried>, S::Error> {
    let rows = storage.access_rows(person, session, Some(app)).await?;
    Ok(judge_trying(person, session, named, rows, now))
}

/// Whether a sign-in to an app still holds: for a code, a token or a refresh token that rests on it.
///
/// It does not ask for the browser's session, which may be long gone. The organization's rules are
/// held against what the sign-in to the app says was proven, and when. That the session went by itself
/// does not end it. What does is its own end, which signing out of Hallkeep brings too, the end of the
/// membership or the access, or the rules.
pub async fn decide_again<S: AccessStorage>(
    storage: &S,
    person: PersonId,
    app_session: AppSessionId,
    now: OffsetDateTime,
) -> Result<Result<Granted, Refused>, S::Error> {
    let rows = storage.app_session_rows(person, app_session).await?;
    Ok(judge_again(person, rows, now))
}

/// Someone may go on in an app, and has just asked it for something.
#[derive(Debug)]
#[must_use]
pub struct StillThere {
    pub granted: Granted,
    /// When they were last seen, as far as the organization they came through is concerned, once that is
    /// so long ago that it is to be noted anew.
    pub last_seen: Option<OffsetDateTime>,
}

/// [`decide_again`] for an app of which Hallkeep sees every request, as behind a front check. How long
/// the person was away can be told there, so it counts.
///
/// What they have proven is held against the rules a second time, in the session that they have at
/// Hallkeep, exactly as when they open the app from there. So nobody goes on here whom Hallkeep would
/// ask to sign in, and nobody is sent there who comes back at once and is sent there again. The rules
/// are those of the one organization that they came through, as everywhere.
pub async fn decide_while_there<S: AccessStorage>(
    storage: &S,
    person: PersonId,
    app_session: AppSessionId,
    now: OffsetDateTime,
) -> Result<Result<StillThere, Refused>, S::Error> {
    let rows = storage.there_rows(person, app_session).await?;
    Ok(judge_while_there(person, rows, now))
}

/// Whether a person may act in an organization itself: its console, and the API with the console's
/// session. What they may do there is in the answer.
pub async fn decide_inside<S: AccessStorage>(
    storage: &S,
    person: PersonId,
    organization: OrganizationId,
    session: SessionId,
    now: OffsetDateTime,
) -> Result<Result<Acting, Refused>, S::Error> {
    let rows = storage.access_rows(person, session, None).await?;
    let through = Through::Session { person, session };
    Ok(judge_inside(organization, through, rows, now))
}

/// [`decide_inside`] for every organization that they belong or belonged to, all from one moment and one look.
pub async fn decide_inside_each<S: AccessStorage>(
    storage: &S,
    person: PersonId,
    session: SessionId,
    now: OffsetDateTime,
) -> Result<BTreeMap<OrganizationId, Result<Acting, Refused>>, S::Error> {
    let rows = storage.access_rows(person, session, None).await?;
    let through = Through::Session { person, session };
    Ok(judge_inside_each(through, rows, now))
}

/// Someone who has just shown all that it takes to be them, by means of their own. See
/// [`decide_fully_signed_in`].
#[derive(Debug)]
#[must_use]
pub struct FullySignedIn {
    person: PersonId,
    session: SessionId,
    auth_time: OffsetDateTime,
}

impl FullySignedIn {
    pub fn person(&self) -> PersonId {
        self.person
    }

    pub fn session(&self) -> SessionId {
        self.session
    }

    /// The age of the oldest proof that was needed. What asks for a recent sign-in looks at this.
    pub fn auth_time(&self) -> OffsetDateTime {
        self.auth_time
    }
}

/// Whether a person may change how they sign in: add a passkey, set a password or a second step, or
/// remove one. Whatever does that takes a [`FullySignedIn`].
///
/// A session can hold less than a sign-in: a password whose second step is still to come, or only an
/// organization's word for who this is. Whoever could add a passkey with that would have made
/// themselves a whole one. So the person's own proofs have to be enough to enter each of their
/// organizations that takes any, by its rules, and by the usual rules when none does.
///
/// Where nobody can meet a rule, the usual one is asked for in its place, so that someone who belongs to
/// several organizations can still take a stolen passkey away when one of them made a mistake. Where it
/// cannot be known which sign-in an organization wants, it takes a passkey: whoever has none has to
/// wait until the rules can be read again, or be let in anew by whoever runs the machine. The other
/// way round, a sign-in that this organization would refuse could add a passkey that opens it later.
///
/// Where someone has nothing that an organization takes, such as a password where a passkey is asked
/// for, they cannot show it either. Then it takes two things of theirs, whatever they are, to set up
/// what is missing. One is not enough: it would open an organization that asks for two.
///
/// Someone who cannot do that yet, such as one who was just invited or is recovering, has to show
/// something else, which is for that flow to check.
pub async fn decide_fully_signed_in<S: AccessStorage>(
    storage: &S,
    person: PersonId,
    session: SessionId,
    now: OffsetDateTime,
) -> Result<Result<FullySignedIn, Refused>, S::Error> {
    // First what they have. If something is taken away in between, more is asked of them, not less.
    let has = storage.what_they_have(person).await?;
    let rows = storage.access_rows(person, session, None).await?;
    Ok(judge_fully_signed_in(person, session, rows, &has, now))
}

/// A membership that has not ended, with its organization.
struct Live {
    row: MembershipRow,
    organization: OrganizationRow,
}

impl Live {
    fn proofs(&self, session: &SessionRow, now: OffsetDateTime) -> Result<Counted, Refused> {
        self.asks(session.proofs_for(self.row.organization, &self.organization.rules, now))
    }

    fn asks(&self, proofs: Result<Counted, Missing>) -> Result<Counted, Refused> {
        proofs.map_err(|missing| Refused::at([&self.row], missing.into()))
    }

    fn granted(
        self,
        app: AppRow,
        person: PersonId,
        session: Option<SessionId>,
        proofs: Counted,
    ) -> Granted {
        let place = self.row.place();
        let tells = SignInTells {
            organization: Mention {
                id: place.organization,
                name: self.organization.name,
                title: self.organization.title,
            },
            roles: self.row.access.into_iter().flatten().collect(),
            groups: (place.organization == app.owner).then_some(self.row.groups),
            auth_time: proofs.since,
            proofs: proofs.proofs,
        };
        Granted {
            app: app.name,
            app_owner: app.owner,
            person,
            session,
            place,
            tells,
            taken: proofs.taken,
        }
    }
}

impl MembershipRow {
    fn place(&self) -> Place {
        Place {
            organization: self.organization,
            membership: self.id,
        }
    }
}

impl Refused {
    fn at<'a>(rows: impl IntoIterator<Item = &'a MembershipRow>, reason: Reason) -> Self {
        Self {
            reason,
            places: rows.into_iter().map(MembershipRow::place).collect(),
            app_owner: None,
        }
    }

    /// Whether the app is not there any more. One that is turned off still has an owner.
    pub fn is_of_removed_app(&self) -> bool {
        self.reason == Reason::AppOff && self.app_owner.is_none()
    }

    /// Only what the owner of the app can mend itself: that it is off, or not open to whoever came.
    /// Whether somebody belongs to it, or is disabled, is not told this way. Both
    /// refusals name no place, so nothing else tells an organization of them.
    fn of_app(self, owner: OrganizationId) -> Self {
        let is_owners = matches!(self.reason, Reason::AppOff | Reason::NotAMember);
        Self {
            app_owner: is_owners.then_some(owner),
            ..self
        }
    }
}

/// What to answer when no membership was found that the session says anything about. Someone who
/// came only through an outside login is not told whether there is one.
fn no_place(session: &SessionRow, refused: Refused) -> Refused {
    if refused.reason == Reason::NotAMember && !session.has_own_sign_in() {
        Refused::at([], Missing::AnotherWay.into())
    } else {
        refused
    }
}

/// The session, when it is not over and the person not disabled.
fn session_of(row: Option<SessionRow>, now: OffsetDateTime) -> Result<SessionRow, Refused> {
    let session = row
        .filter(|session| !session.is_over(now) && session.has_sign_in())
        .ok_or_else(|| Refused::at([], Missing::SignIn.into()))?;
    if session.person_disabled_at.is_some() {
        return Err(Refused::at([], Reason::Disabled));
    }
    Ok(session)
}

/// The memberships that the session says something about. Of the others nothing may show in an
/// answer, be it a refusal, a choice or what is logged.
fn within_reach(session: &SessionRow, mut memberships: Vec<MembershipRow>) -> Vec<MembershipRow> {
    memberships.retain(|row| session.has_sign_in_for(row.organization));
    memberships
}

/// Those of the memberships that have not ended, of which there is at least one.
fn live(memberships: Vec<MembershipRow>) -> Result<Vec<Live>, Refused> {
    if memberships.is_empty() {
        return Err(Refused::at([], Reason::NotAMember));
    }
    let ended = Refused::at(&memberships, Reason::Ended);
    let live: Vec<_> = memberships
        .into_iter()
        .filter(|row| row.ended_at.is_none())
        .filter_map(|mut row| {
            let organization = row.shown.take()?;
            Some(Live { row, organization })
        })
        .collect();
    if live.is_empty() {
        Err(ended)
    } else {
        Ok(live)
    }
}

/// The app, and the memberships through which they have access to it, of which there is at least one.
fn openings(
    app: Option<AppRow>,
    mut memberships: Vec<MembershipRow>,
    through: Option<OrganizationId>,
) -> Result<(AppRow, Live, Vec<Live>), Refused> {
    let app = app.ok_or_else(|| Refused::at([], Reason::AppOff))?;
    if app.disabled_at.is_some() {
        return Err(Refused::at([], Reason::AppOff).of_app(app.owner));
    }
    memberships.retain(|row| {
        app.serves.contains(&row.organization)
            && through.is_none_or(|chosen| chosen == row.organization)
    });
    let live = live(memberships).map_err(|refused| refused.of_app(app.owner))?;
    let no_access = Refused::at(live.iter().map(|live| &live.row), Reason::NoAccess);
    let mut open = live.into_iter().filter(|live| !live.row.access.is_empty());
    let first = open.next().ok_or(no_access)?;
    Ok((app, first, open.collect()))
}

fn judge_app(
    person: PersonId,
    through: Option<OrganizationId>,
    session_id: SessionId,
    rows: AccessRows,
    now: OffsetDateTime,
) -> Result<Decision, Refused> {
    let session = session_of(rows.session, now)?;
    let memberships = within_reach(&session, rows.memberships);
    let (app, member, others) =
        openings(rows.app, memberships, through).map_err(|refused| no_place(&session, refused))?;
    if !others.is_empty() {
        let choice = |live: Live| Choice {
            place: live.row.place(),
            title: live.organization.title,
        };
        let all = std::iter::once(member).chain(others);
        return Ok(Decision::Choose(all.map(choice).collect()));
    }
    let proofs = member.proofs(&session, now)?;
    let granted = member.granted(app, person, Some(session_id), proofs);
    Ok(Decision::Granted(granted))
}

fn judge_trying(
    person: PersonId,
    session: SessionId,
    named: Option<OrganizationId>,
    rows: AccessRows,
    now: OffsetDateTime,
) -> Option<Tried> {
    let owner = rows.app.as_ref()?.owner;
    let through = Through::Session { person, session };
    let acting = judge_inside(owner, through, rows.clone(), now).ok()?;
    if !acting.may(Permission::ReadAuditLog) {
        return None;
    }
    let ways = named.map_or_else(|| ways_in(&rows, owner), |named| vec![named]);
    let (mut as_it_is, choices) = match judge_app(person, named, session, rows.clone(), now) {
        Ok(Decision::Granted(_)) => (Ok(()), Vec::new()),
        Ok(Decision::Choose(choices)) => {
            let titles = choices.into_iter().map(|choice| choice.title);
            (Ok(()), titles.collect())
        }
        Ok(Decision::Refused(refused)) | Err(refused) => (Err(refused.reason), Vec::new()),
    };
    let through = |at| {
        let title = title_of(&rows, at)?;
        Some(TriedThrough {
            title,
            is_own: at == owner,
            choices,
        })
    };
    let mut why_not = None;
    for &at in &ways {
        let mut mended = rows.clone();
        if let Some(app) = &mut mended.app {
            app.disabled_at = None;
            app.serves.insert(at);
        }
        for member in &mut mended.memberships {
            if member.organization == at {
                // Beside access that they have, this adds nothing.
                member.access.push(None);
            }
        }
        match judge_app(person, Some(at), session, mended, now) {
            Ok(Decision::Granted(granted)) => {
                return Some(Tried {
                    now: as_it_is,
                    tells: Some(granted.tells),
                    taken: granted.taken,
                    through: through(at),
                });
            }
            Ok(Decision::Refused(refused)) | Err(refused) => {
                why_not.get_or_insert(refused.reason);
            }
            // Of one there is nothing to choose.
            Ok(Decision::Choose(_)) => {}
        }
    }
    // Whichever they chose, it would not let them in.
    if let (Ok(()), Some(reason)) = (&as_it_is, why_not) {
        as_it_is = Err(reason);
    }
    Some(Tried {
        now: as_it_is,
        tells: None,
        taken: Vec::new(),
        through: through(*ways.first()?),
    })
}

/// The organizations that somebody opens an app through where the request names none, with the app's own first:
/// each where they have access, or only the app's own if there is none.
fn ways_in(rows: &AccessRows, owner: OrganizationId) -> Vec<OrganizationId> {
    let (Some(app), Some(session)) = (&rows.app, &rows.session) else {
        return vec![owner];
    };
    let open = rows.memberships.iter().filter(|row| {
        row.ended_at.is_none()
            && row.shown.is_some()
            && !row.access.is_empty()
            && app.serves.contains(&row.organization)
            && session.has_sign_in_for(row.organization)
    });
    let mut ways: Vec<_> = open.map(|row| row.organization).collect();
    if ways.is_empty() {
        return vec![owner];
    }
    ways.sort_by_key(|way| *way != owner);
    ways
}

/// Nothing is told of one that is not theirs, or that the session says nothing about.
fn title_of(rows: &AccessRows, at: OrganizationId) -> Option<String> {
    let session = rows.session.as_ref()?;
    let mut theirs = rows.memberships.iter();
    let row = theirs.find(|row| {
        row.organization == at && row.ended_at.is_none() && session.has_sign_in_for(at)
    })?;
    Some(row.shown.as_ref()?.title.clone())
}

/// A sign-in to an app that has not ended, with the app and the membership that it rests on. What was
/// proven is still to be judged.
fn signed_in_at(rows: AppSessionRows) -> Result<(AppSessionRow, AppRow, Live), Refused> {
    let signed_in = rows
        .app_session
        .filter(|signed_in| signed_in.ended_at.is_none())
        .ok_or_else(|| Refused::at([], Missing::SignIn.into()))?;
    if signed_in.person_disabled_at.is_some() {
        return Err(Refused::at([], Reason::Disabled));
    }
    // A person has one membership in an organization, so there are no others.
    let through = Some(signed_in.organization);
    let (app, member, _) = openings(rows.app, rows.memberships, through)?;
    Ok((signed_in, app, member))
}

fn judge_again(
    person: PersonId,
    rows: AppSessionRows,
    now: OffsetDateTime,
) -> Result<Granted, Refused> {
    let (signed_in, app, member) = signed_in_at(rows)?;
    let proofs = member.asks(signed_in.proofs_for(&member.organization.rules, now))?;
    Ok(member.granted(app, person, signed_in.session, proofs))
}

fn judge_while_there(
    person: PersonId,
    rows: ThereRows,
    now: OffsetDateTime,
) -> Result<StillThere, Refused> {
    let session = session_of(rows.session, now)?;
    let (signed_in, app, member) = signed_in_at(rows.again)?;
    let rules = &member.organization.rules;
    member.proofs(&session, now)?;
    let proofs = member.asks(signed_in.proofs_for(rules, now))?;
    Ok(StillThere {
        last_seen: session.to_be_noted_for(member.row.organization, rules, now),
        granted: member.granted(app, person, signed_in.session, proofs),
    })
}

fn judge_inside(
    organization: OrganizationId,
    through: Through,
    rows: AccessRows,
    now: OffsetDateTime,
) -> Result<Acting, Refused> {
    let session = session_of(rows.session, now)?;
    let mut memberships = within_reach(&session, rows.memberships);
    memberships.retain(|row| row.organization == organization);
    let not_a_member = Refused::at([], Reason::NotAMember);
    let member = live(memberships)
        .and_then(|mut live| live.pop().ok_or(not_a_member))
        .map_err(|refused| no_place(&session, refused))?;
    member.proofs(&session, now)?;
    // Whoever belongs here is at least a member.
    let role = member.row.inside.iter().copied().max();
    Ok(Acting::person(
        member.row.place(),
        through,
        role.unwrap_or(Role::Member),
    ))
}

/// Each is judged with only the memberships in it, so that many of them cost no more than they have to.
fn judge_inside_each(
    through: Through,
    rows: AccessRows,
    now: OffsetDateTime,
) -> BTreeMap<OrganizationId, Result<Acting, Refused>> {
    let mut each = BTreeMap::<_, Vec<_>>::new();
    for row in rows.memberships {
        each.entry(row.organization).or_default().push(row);
    }
    let judged = each.into_iter().map(|(organization, memberships)| {
        let rows = AccessRows {
            session: rows.session.clone(),
            memberships,
            app: None,
        };
        (organization, judge_inside(organization, through, rows, now))
    });
    judged.collect()
}

fn judge_fully_signed_in(
    person: PersonId,
    session_id: SessionId,
    rows: AccessRows,
    has: &Has,
    now: OffsetDateTime,
) -> Result<FullySignedIn, Refused> {
    let session = session_of(rows.session, now)?;
    let live = rows
        .memberships
        .into_iter()
        .filter(|row| row.ended_at.is_none());
    let rules = |row: MembershipRow| {
        Some(RulesRow {
            organization: row.organization,
            rules: row.shown?.rules,
        })
    };
    let belongs_to: Vec<_> = live.filter_map(rules).collect();
    let auth_time = session
        .fully_signed_in(&belongs_to, has, now)
        .map_err(|missing| Refused::at([], missing.into()))?;
    Ok(FullySignedIn {
        person,
        session: session_id,
        auth_time,
    })
}

#[cfg(test)]
mod tests {
    use proptest::collection::{btree_set, vec};
    use proptest::option::{of, weighted};
    use proptest::prelude::*;
    use time::macros::datetime;

    use super::*;
    use crate::{SeenRow, SignInStep};

    const NOW: OffsetDateTime = datetime!(2027-01-10 12:00 UTC);

    fn organization(number: u128) -> OrganizationId {
        OrganizationId::from_uuid(Uuid::from_u128(number))
    }

    fn time() -> impl Strategy<Value = OffsetDateTime> {
        (-2000_i64..2000).prop_map(|minutes| NOW + Duration::minutes(minutes))
    }

    /// Few organizations, so that they often meet. With what is chosen below, a few in a hundred get in.
    fn an_organization() -> impl Strategy<Value = OrganizationId> {
        (1_u128..4).prop_map(organization)
    }

    /// By one of the outside logins of an organization, which can have several.
    fn outside(of: OrganizationId, login: u128) -> Proven {
        let id = OutsideLoginId::from_uuid(Uuid::from_u128(login));
        Proven::SignIn(SignedInBy::OutsideLogin(OutsideLogin::of(
            of,
            id,
            Uuid::nil(),
        )))
    }

    /// By one that another organization has set up, as this one takes it.
    fn taken(by: OrganizationId, login: u128) -> Proven {
        let id = OutsideLoginId::from_uuid(Uuid::from_u128(login));
        let login = OutsideLogin::of(organization(9), id, Uuid::nil());
        Proven::SignIn(SignedInBy::OutsideLogin(
            login.taken(KnownServer::Google, by),
        ))
    }

    fn proof() -> impl Strategy<Value = ProofRow> {
        let proven = prop_oneof![
            Just(Proven::SignIn(SignedInBy::Passkey)),
            Just(Proven::SignIn(SignedInBy::Password)),
            Just(Proven::SignIn(SignedInBy::EmailCode)),
            (an_organization(), 1_u128..3).prop_map(|(of, login)| outside(of, login)),
            (an_organization(), 1_u128..3).prop_map(|(by, login)| taken(by, login)),
            Just(Proven::SecondStep(SecondStep::Totp)),
        ];
        let idle_by = vec(weighted(0.2, 0_i64..200), 3);
        let proof = (proven, 0_i64..1500, 0_i64..200, idle_by, any::<bool>());
        proof.prop_map(|(proven, age, idle, idle_by, is_anew)| ProofRow {
            is_anew: is_anew && !proven.is_own(),
            proven,
            passkey: None,
            at: NOW - Duration::minutes(age),
            idle: Duration::minutes(idle),
            idle_by: (1..)
                .zip(idle_by)
                .filter_map(|(number, idle)| Some((organization(number), Duration::minutes(idle?))))
                .collect(),
        })
    }

    prop_compose! {
        fn session()(
            person_disabled_at in weighted(0.1, time()),
            revoked_at in weighted(0.1, time()),
            expires_in in -200_i64..2000,
            away in 0_i64..300,
            idle in 0_i64..200,
            seen_in in vec(weighted(0.3, (0_i64..300, 0_i64..200)), 3),
            proofs in vec(proof(), 0..5),
        ) -> SessionRow {
            let seen_in = (1..).zip(seen_in).filter_map(|(number, seen)| {
                let (away, idle) = seen?;
                Some(SeenRow {
                    organization: organization(number),
                    last_seen_at: NOW - Duration::minutes(away),
                    idle: Duration::minutes(idle),
                })
            }).collect();
            let expires_at = NOW + Duration::minutes(expires_in);
            let last_seen_at = NOW - Duration::minutes(away);
            let idle = Duration::minutes(idle);
            SessionRow { person_disabled_at, revoked_at, expires_at, last_seen_at, idle, seen_in, proofs }
        }
    }

    prop_compose! {
        fn rules()(
            methods in btree_set(prop_oneof![
                Just(Method::Passkey), Just(Method::Password),
                Just(Method::EmailCode), Just(Method::OutsideLogin),
                Just(Method::OutsideLoginOfApp),
            ], 0..6),
            second_step in any::<bool>(),
            idle_minutes in 0_u16..2000,
            longest_hours in 0_u16..40,
            unread in weighted(0.1, Just(())),
        ) -> Rules {
            let unread = unread.is_some();
            Rules { methods, second_step, idle_minutes, longest_hours, unread, ..Rules::default() }
        }
    }

    prop_compose! {
        fn membership()(
            organization in an_organization(),
            ended_at in weighted(0.2, time()),
            rules in weighted(0.95, rules()),
            inside in vec(proptest::sample::select(&Role::ALL), 0..3),
            access in vec(of(Just("editor".to_owned())), 0..3),
        ) -> MembershipRow {
            MembershipRow {
                id: MembershipId::new(),
                organization,
                ended_at,
                shown: rules.map(|rules| OrganizationRow {
                    name: "name".to_owned(), title: "Title".to_owned(), rules,
                }),
                inside,
                groups: BTreeSet::from(["staff".to_owned()]),
                access,
            }
        }
    }

    prop_compose! {
        fn app()(
            disabled_at in weighted(0.1, time()),
            serves in btree_set(an_organization(), 0..5),
        ) -> AppRow {
            let (id, name, title) = (AppId::new(), "wiki".to_owned(), "Wiki".to_owned());
            let name = Mention { id, name, title };
            AppRow { name, owner: organization(1), disabled_at, serves }
        }
    }

    prop_compose! {
        fn rows()(
            session in weighted(0.95, session()),
            mut memberships in vec(membership(), 0..5),
            app in weighted(0.95, app()),
        ) -> AccessRows {
            // A person has one membership in an organization.
            memberships.sort_by_key(|row| row.organization);
            memberships.dedup_by_key(|row| row.organization);
            AccessRows { session, memberships, app }
        }
    }

    prop_compose! {
        fn app_session()(
            organization in an_organization(),
            session in of(Just(SessionId::new())),
            person_disabled_at in weighted(0.1, time()),
            ended_at in weighted(0.1, time()),
            age in 0_i64..1500,
            proofs in vec(proof(), 1..4),
        ) -> AppSessionRow {
            // Only what counts for its organization is written down.
            let methods = proofs.into_iter().map(|proof| match proof.proven {
                Proven::SignIn(SignedInBy::OutsideLogin(login)) => {
                    let of = if login.taken_from().is_some() { taken } else { outside };
                    of(organization, login.id.as_uuid().as_u128())
                }
                other => other,
            }).collect();
            let auth_time = NOW - Duration::minutes(age);
            AppSessionRow {
                organization, session, person_disabled_at, ended_at, auth_time, methods,
            }
        }
    }

    /// By the organization itself, and where it saw nothing of them, by Hallkeep.
    fn seen_by(session: &SessionRow, organization: OrganizationId) -> (OffsetDateTime, Duration) {
        for row in &session.seen_in {
            if row.organization == organization {
                return (row.last_seen_at, row.idle);
            }
        }
        (session.last_seen_at, session.idle)
    }

    /// Whether what was proven is enough, worked out from the other end.
    fn is_enough(session: &SessionRow, organization: OrganizationId, rules: &Rules) -> bool {
        let (last_seen_at, idle) = seen_by(session, organization);
        let is_fresh = |proof: &&ProofRow| {
            let mut before = proof.idle;
            for (by, idle) in &proof.idle_by {
                if *by == organization {
                    before = *idle;
                }
            }
            let away = [before, idle, NOW - last_seen_at];
            NOW - proof.at < Duration::hours(rules.longest_hours.into())
                && away
                    .iter()
                    .all(|away| *away < Duration::minutes(rules.idle_minutes.into()))
        };
        let fresh: Vec<_> = session.proofs.iter().filter(is_fresh).collect();
        let has = |proven| fresh.iter().any(|proof| proof.proven == proven);
        let stepped = !rules.second_step || has(Proven::SecondStep(SecondStep::Totp));
        !rules.unread
            && rules.methods.iter().any(|method| match method {
                Method::Passkey => has(Proven::SignIn(SignedInBy::Passkey)),
                Method::OutsideLogin => (1..3).any(|login| has(outside(organization, login))),
                Method::OutsideLoginOfApp => {
                    stepped && (1..3).any(|login| has(taken(organization, login)))
                }
                Method::Password => stepped && has(Proven::SignIn(SignedInBy::Password)),
                Method::EmailCode => stepped && has(Proven::SignIn(SignedInBy::EmailCode)),
            })
    }

    fn signed_in_for(session: &SessionRow, organization: OrganizationId) -> bool {
        session.proofs.iter().any(|proof| match proof.proven {
            Proven::SignIn(SignedInBy::OutsideLogin(by)) => {
                let is = |of: fn(OrganizationId, u128) -> Proven| {
                    (1..3).any(|login| proof.proven == of(organization, login))
                };
                (is(outside) || is(taken)) && by.organization() == organization
            }
            Proven::SignIn(_) => true,
            Proven::SecondStep(_) => false,
        })
    }

    /// No session, or one that opens nothing at all.
    fn is_over(session: Option<&SessionRow>) -> bool {
        session.is_none_or(|session| {
            let is_sign_in = |proof: &ProofRow| matches!(proof.proven, Proven::SignIn(_));
            session.is_over(NOW) || !session.proofs.iter().any(is_sign_in)
        })
    }

    /// What has to be true of whoever gets in anywhere, and their membership there.
    fn check_let_in(rows: &AccessRows, place: Place) -> Result<MembershipRow, TestCaseError> {
        let session = rows.session.as_ref().unwrap();
        prop_assert!(session.person_disabled_at.is_none(), "disabled");
        prop_assert!(session.revoked_at.is_none() && session.expires_at > NOW);
        let row = rows
            .memberships
            .iter()
            .find(|row| row.id == place.membership)
            .unwrap();
        prop_assert_eq!(row.organization, place.organization);
        prop_assert!(row.ended_at.is_none(), "ended");
        let rules = &row.shown.as_ref().unwrap().rules;
        prop_assert!(is_enough(session, row.organization, rules));
        Ok(row.clone())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(20_000))]

        /// Only someone who may read the log of the organization that an app belongs to tries it, and
        /// what they are shown is what the decision gives them, through whichever organization that is.
        #[test]
        fn only_who_looks_after_an_app_tries_it(rows in rows()) {
            let (person, session) = (PersonId::new(), SessionId::new());
            let owner = rows.app.as_ref().map(|app| app.owner);
            let through = Through::Session { person, session };
            let inside = |owner| judge_inside(owner, through, rows.clone(), NOW).ok();
            let may = owner.and_then(inside).is_some_and(|it| it.may(Permission::ReadAuditLog));
            let tried = judge_trying(person, session, None, rows.clone(), NOW);
            prop_assert_eq!(tried.is_some(), may);
            let Some(tried) = tried else { return Ok(()) };
            let judged = |through| judge_app(person, through, session, rows.clone(), NOW);
            let tells = tried.tells.as_ref();
            let at = tells.map(|tells| tells.organization.id);
            let through = tried.through.as_ref().unwrap();
            prop_assert!(at.is_none_or(|at| through.is_own == (Some(at) == owner)));
            match judged(None) {
                Ok(Decision::Granted(granted)) => {
                    prop_assert_eq!(&tried.now, &Ok(()));
                    prop_assert_eq!(tells, Some(granted.tells()));
                    prop_assert!(through.choices.is_empty());
                }
                Ok(Decision::Choose(choices)) => {
                    prop_assert_eq!(through.choices.len(), choices.len());
                    let of: Vec<_> = choices.iter().map(|one| one.place.organization).collect();
                    let lets_in = |at: &OrganizationId| matches!(judged(Some(*at)), Ok(Decision::Granted(_)));
                    // It is said that they get in only where one of them lets them in, and of that one.
                    prop_assert_eq!(tried.now.is_ok(), of.iter().any(lets_in));
                    prop_assert_eq!(tried.now.is_ok(), tells.is_some());
                    if let Some(at) = at {
                        prop_assert!(of.contains(&at) && lets_in(&at));
                        prop_assert!(at == owner.unwrap() || !of.contains(&owner.unwrap()));
                    }
                }
                Ok(Decision::Refused(refused)) | Err(refused) => {
                    prop_assert_eq!(&tried.now, &Err(refused.reason.clone()));
                    prop_assert!(through.choices.is_empty());
                    // Without access anywhere it is what the app's own would tell. With access in another, whose
                    // rules they have not met, there is nothing to tell.
                    let places: Vec<_> = refused.places.iter().map(|one| one.organization).collect();
                    match at {
                        Some(at) => prop_assert!(at == owner.unwrap() || refused.reason == Reason::AppOff),
                        None => prop_assert!(!places.contains(&owner.unwrap())),
                    }
                }
            }
        }

        /// A trial of a request that names an organization says what the decision says of that one, and tells
        /// of no other.
        #[test]
        fn a_trial_of_a_named_organization_tells_of_no_other(rows in rows(), named in an_organization()) {
            let (person, session) = (PersonId::new(), SessionId::new());
            let Some(tried) = judge_trying(person, session, Some(named), rows.clone(), NOW) else {
                return Ok(());
            };
            let is_theirs = rows.memberships.iter().any(|row| {
                row.organization == named && row.ended_at.is_none() && row.shown.is_some()
                    && rows.session.as_ref().is_some_and(|it| signed_in_for(it, named))
            });
            let now = match judge_app(person, Some(named), session, rows, NOW) {
                Ok(Decision::Refused(refused)) | Err(refused) => Err(refused.reason),
                Ok(_) => Ok(()),
            };
            prop_assert_eq!(&tried.now, &now);
            // Not even what it is called, when it is not theirs or the session says nothing about it.
            prop_assert_eq!(tried.through.is_some(), is_theirs);
            if let Some(tells) = tried.tells {
                prop_assert_eq!(tells.organization.id, named);
            }
            prop_assert!(tried.through.is_none_or(|through| through.choices.is_empty()));
        }

        /// No mix of rows lets in someone who is ended, disabled or without access, and whoever is
        /// refused is refused for something that is true.
        #[test]
        fn nobody_opens_an_app_who_may_not(rows in rows(), through in of(an_organization())) {
            let person = PersonId::new();
            let session = SessionId::new();
            let app = rows.app.clone();
            let could: Vec<_> = rows.memberships.iter().filter(|row| {
                row.ended_at.is_none() && row.shown.is_some() && !row.access.is_empty()
                    && rows.session.as_ref().is_some_and(|it| signed_in_for(it, row.organization))
                    && app.as_ref().is_some_and(|app| app.serves.contains(&row.organization))
                    && through.is_none_or(|chosen| chosen == row.organization)
            }).map(MembershipRow::place).collect();
            match judge_app(person, through, session, rows.clone(), NOW) {
                Ok(Decision::Granted(granted)) => {
                    let row = check_let_in(&rows, granted.place())?;
                    let app = app.unwrap();
                    prop_assert!(app.disabled_at.is_none());
                    prop_assert_eq!(could, [granted.place()]);
                    prop_assert_eq!(granted.app(), &app.name);
                    prop_assert_eq!(granted.app_owner(), app.owner);
                    prop_assert_eq!((granted.person(), granted.session()), (person, Some(session)));
                    let roles: BTreeSet<_> = row.access.into_iter().flatten().collect();
                    prop_assert_eq!(granted.roles(), &roles);
                    let own = row.organization == app.owner;
                    prop_assert_eq!(granted.groups(), own.then_some(&row.groups));
                    let oldest = granted.proofs().iter().map(|proof| proof.at).min();
                    prop_assert_eq!(oldest, Some(granted.auth_time()));
                }
                Ok(Decision::Choose(choices)) => {
                    prop_assert!(choices.len() > 1);
                    let places: Vec<_> = choices.iter().map(|choice| choice.place).collect();
                    prop_assert_eq!(places, could);
                    let session = rows.session.unwrap();
                    prop_assert!(!session.is_over(NOW) && session.person_disabled_at.is_none());
                }
                Ok(Decision::Refused(refused)) | Err(refused) => {
                    // No log gets two entries of one refusal, and the owner's none that it cannot mend.
                    let told: BTreeSet<_> = refused.places.iter().map(|one| one.organization).collect();
                    let owners = refused.app_owner.is_none_or(|owner| !told.contains(&owner));
                    prop_assert!(owners);
                    let can_mend = matches!(refused.reason, Reason::AppOff | Reason::NotAMember);
                    prop_assert!(can_mend || refused.app_owner.is_none());
                    match refused.reason {
                    Reason::Disabled => {
                        prop_assert!(rows.session.unwrap().person_disabled_at.is_some());
                    }
                    Reason::AppOff => {
                        prop_assert!(app.is_none_or(|app| app.disabled_at.is_some()));
                    }
                    Reason::ProofMissing(Missing::AnotherWay) => {
                        prop_assert!(!is_over(rows.session.as_ref()));
                        prop_assert_eq!((could, refused.places), (vec![], vec![]));
                        let elsewhere = organization(99);
                        prop_assert!(!signed_in_for(&rows.session.unwrap(), elsewhere));
                    }
                    Reason::ProofMissing(missing) => {
                        if is_over(rows.session.as_ref()) {
                            prop_assert_eq!(missing, Missing::SignIn);
                            prop_assert_eq!(refused.places, []);
                        } else {
                            prop_assert_eq!(&refused.places, &could);
                            let place = could[0];
                            let row = rows.memberships.iter().find(|row| row.id == place.membership);
                            let rules = &row.unwrap().shown.as_ref().unwrap().rules;
                            let session = rows.session.as_ref().unwrap();
                            prop_assert!(!is_enough(session, place.organization, rules));
                        }
                    }
                    Reason::NotAMember | Reason::Ended | Reason::NoAccess => {
                        prop_assert_eq!(could, []);
                    }
                }
                }
            }
        }

        /// Who can open an app is what the decision says to whoever proved all that is asked for,
        /// whatever else they have. A person who is disabled is the one difference, and a secret.
        #[test]
        fn who_can_open_an_app_is_what_the_decision_says(
            mut rows in rows(), away in 0_i64..100, extra in vec(proof(), 0..3),
        ) {
            let Some(app) = rows.app.clone() else { return Ok(()) };
            for row in rows.memberships.clone() {
                let of = row.organization;
                // Hidden from the person, as an organization is that they left, and not from itself.
                if row.shown.is_none() && row.ended_at.is_none() {
                    continue;
                }
                let said = judge_opening(app.clone(), row, NOW);
                let mut proofs = extra.clone();
                for proven in [
                    Proven::SignIn(SignedInBy::Passkey),
                    Proven::SignIn(SignedInBy::Password),
                    Proven::SignIn(SignedInBy::EmailCode),
                    outside(of, 1),
                    taken(of, 1),
                    Proven::SecondStep(SecondStep::Totp),
                ] {
                    proofs.push(ProofRow::new(proven, NOW));
                }
                rows.session = Some(SessionRow {
                    person_disabled_at: None,
                    revoked_at: None,
                    expires_at: NOW + Duration::minutes(away + 1),
                    last_seen_at: NOW,
                    idle: Duration::ZERO,
                    seen_in: Vec::new(),
                    proofs,
                });
                let (person, session) = (PersonId::new(), SessionId::new());
                let decided = match judge_app(person, Some(of), session, rows.clone(), NOW) {
                    Ok(Decision::Granted(granted)) => Ok(granted.tells.roles),
                    Ok(Decision::Choose(_)) => panic!("they chose"),
                    Ok(Decision::Refused(refused)) | Err(refused) => Err(refused.reason),
                };
                prop_assert_eq!(said, decided);
            }
        }

        /// The explanation of a sign-in puts each reason at a step of the way (ticket 18). Whoever
        /// mends what stopped it gets further or in, and never back to before it, so what is told to
        /// have gone well before that did.
        #[test]
        fn whoever_mends_a_reason_gets_further(rows in rows(), through in of(an_organization())) {
            let mut rows = rows;
            let here = organization(1);
            let mut stopped_at = None;
            for _ in 0..12 {
                let (person, session) = (PersonId::new(), SessionId::new());
                let refused = match judge_app(person, through, session, rows.clone(), NOW) {
                    Ok(Decision::Refused(refused)) | Err(refused) => refused,
                    Ok(_) => return Ok(()),
                };
                // Without a session nobody is refused: they are asked to sign in.
                let nobody = refused.places.is_empty()
                    && refused.reason == Reason::ProofMissing(Missing::SignIn);
                let step = if nobody { SignInStep::Request } else { refused.reason.step() };
                prop_assert!(stopped_at <= Some(step), "{:?} after {:?}", refused, stopped_at);
                stopped_at = Some(step);
                let at = through.unwrap_or(here);
                mend(&mut rows, at, &refused.reason);
            }
            prop_assert!(false, "never let in: {:?}", rows);
        }

        #[test]
        fn nobody_goes_on_in_an_app_who_may_not(
            app_session in weighted(0.95, app_session()), rows in rows(),
        ) {
            let AccessRows { memberships, app, .. } = rows;
            let row = app_session.as_ref().and_then(|signed_in| {
                memberships.iter().find(|row| row.organization == signed_in.organization)
            }).cloned();
            let could = row.as_ref().is_some_and(|row| {
                row.ended_at.is_none() && row.shown.is_some() && !row.access.is_empty()
                    && app.as_ref().is_some_and(|app| {
                        app.disabled_at.is_none() && app.serves.contains(&row.organization)
                    })
            }) && app_session.as_ref().is_some_and(|signed_in| {
                signed_in.ended_at.is_none() && signed_in.person_disabled_at.is_none()
            });
            // As if they had proven it all at that time and were here now.
            let enough = could && {
                let signed_in = app_session.as_ref().unwrap();
                let proof = |proven: &Proven| ProofRow::new(*proven, signed_in.auth_time);
                let rules = &row.as_ref().unwrap().shown.as_ref().unwrap().rules;
                let session = SessionRow {
                    person_disabled_at: None,
                    revoked_at: None,
                    expires_at: NOW,
                    last_seen_at: NOW,
                    idle: Duration::ZERO,
                    seen_in: Vec::new(),
                    proofs: signed_in.methods.iter().map(proof).collect(),
                };
                let patient = Rules { idle_minutes: u16::MAX, ..rules.clone() };
                is_enough(&session, signed_in.organization, &patient)
            };
            let person = PersonId::new();
            let rows = AppSessionRows { app_session: app_session.clone(), memberships, app };
            match judge_again(person, rows, NOW) {
                Ok(granted) => {
                    prop_assert!(enough);
                    let (signed_in, row) = (app_session.unwrap(), row.unwrap());
                    prop_assert_eq!(granted.place(), row.place());
                    prop_assert_eq!((granted.person(), granted.session()), (person, signed_in.session));
                    prop_assert_eq!(granted.auth_time(), signed_in.auth_time);
                    prop_assert_eq!(granted.proofs().len(), signed_in.methods.len());
                }
                Err(refused) => {
                    prop_assert!(!enough);
                    let is_proof = matches!(refused.reason, Reason::ProofMissing(_));
                    prop_assert_eq!(could, is_proof && !refused.places.is_empty());
                }
            }
        }

        /// Where each request is seen, it takes what it takes to go on, and beside that a session at
        /// Hallkeep that would open the app there, the time away included.
        #[test]
        fn nobody_goes_on_where_they_are_seen_whom_hallkeep_would_ask_to_sign_in(
            app_session in weighted(0.98, app_session()), rows in rows(),
        ) {
            let AccessRows { session, memberships, app } = rows;
            let again = AppSessionRows { app_session: app_session.clone(), memberships, app };
            let person = PersonId::new();
            let goes_on = judge_again(person, again.clone(), NOW);
            let of = |row: &&MembershipRow| {
                app_session.as_ref().is_some_and(|one| one.organization == row.organization)
            };
            let member = again.memberships.iter().find(of);
            let place = member.and_then(|row| Some((row.organization, row.shown.clone()?)));
            let limit = place.as_ref().map_or(0, |(_, shown)| shown.rules.idle_minutes);
            let noted_every = Duration::MINUTE.min(Duration::minutes(limit.into()) / 2);
            let is_seen = session.as_ref().is_some_and(|session| {
                !session.is_over(NOW) && session.person_disabled_at.is_none()
                    && place.as_ref().is_some_and(|(of, shown)| is_enough(session, *of, &shown.rules))
            });
            let rows = ThereRows { again, session: session.clone() };
            match judge_while_there(person, rows, NOW) {
                Ok(there) => {
                    prop_assert!(is_seen);
                    let (seen, _) = seen_by(&session.unwrap(), place.unwrap().0);
                    prop_assert!(there.last_seen.is_none_or(|last| last == seen));
                    prop_assert_eq!(there.last_seen.is_some(), seen <= NOW - noted_every);
                    prop_assert_eq!(format!("{:?}", there.granted), format!("{:?}", goes_on.unwrap()));
                }
                Err(_) => prop_assert!(!is_seen || goes_on.is_err()),
            }
        }

        #[test]
        fn nobody_acts_in_an_organization_who_may_not(
            rows in rows(), organization in an_organization(),
        ) {
            let through = through();
            match judge_inside(organization, through, rows.clone(), NOW) {
                Ok(acting) => {
                    prop_assert_eq!(acting.through(), through);
                    prop_assert_eq!(acting.organization(), organization);
                    let crate::Actor::Person(membership) = acting.actor() else {
                        panic!("not a person");
                    };
                    let row = check_let_in(&rows, Place { organization, membership })?;
                    prop_assert!(row.inside.iter().all(|role| *role <= acting.role()));
                    let held = acting.role() == Role::Member || row.inside.contains(&acting.role());
                    prop_assert!(held);
                }
                Err(refused) => {
                    let elsewhere = refused.places.iter().any(|at| at.organization != organization);
                    prop_assert!(!elsewhere);
                }
            }
        }

        #[test]
        fn all_organizations_at_once_are_judged_like_each_alone(rows in rows()) {
            let through = through();
            let each = judge_inside_each(through, rows.clone(), NOW);
            let theirs: BTreeSet<_> = rows.memberships.iter().map(|row| row.organization).collect();
            prop_assert!(each.keys().eq(&theirs));
            for (organization, judged) in each {
                let alone = judge_inside(organization, through, rows.clone(), NOW);
                prop_assert_eq!(format!("{judged:?}"), format!("{alone:?}"));
            }
        }

        /// Whoever runs the outside login of one organization can sign in there as anyone it has. No
        /// answer they get may depend on what the person has elsewhere.
        #[test]
        fn an_outside_login_learns_nothing_of_other_organizations(
            rows in rows(), asked in an_organization(), chosen in of(an_organization()),
            has in has(),
        ) {
            let here = organization(1);
            let mut both = rows;
            for proof in both.session.iter_mut().flat_map(|session| &mut session.proofs) {
                if let Proven::SignIn(_) = proof.proven {
                    proof.proven = outside(here, 1);
                }
            }
            let mut only_here = both.clone();
            only_here.memberships.retain(|row| row.organization == here);
            // The store looks up only which of the person's organizations an app serves.
            if let Some(app) = &mut only_here.app {
                app.serves.retain(|organization| *organization == here);
            }
            let (person, session, through) = (PersonId::new(), SessionId::new(), through());
            let answers = |rows: &AccessRows| {
                let rows = || rows.clone();
                format!(
                    "{:?} {:?} {:?}",
                    judge_app(person, chosen, session, rows(), NOW),
                    judge_inside(asked, through, rows(), NOW),
                    judge_fully_signed_in(person, session, rows(), &has, NOW),
                )
            };
            prop_assert_eq!(answers(&both), answers(&only_here));
        }

        /// Whoever may change how they sign in could have entered each of their organizations that
        /// takes a means of their own, with the usual rules in place of such that nobody can meet. Or
        /// they have nothing that it takes, and showed two things of theirs.
        #[test]
        fn nobody_changes_how_they_sign_in_with_less_than_it_takes(rows in rows(), has in has()) {
            let (person, id) = (PersonId::new(), SessionId::new());
            if let Ok(full) = judge_fully_signed_in(person, id, rows.clone(), &has, NOW) {
                prop_assert_eq!((full.person(), full.session()), (person, id));
                let mut session = rows.session.unwrap();
                prop_assert!(!is_over(Some(&session)) && session.person_disabled_at.is_none());
                session.proofs.retain(|proof| {
                    !matches!(proof.proven, Proven::SignIn(SignedInBy::OutsideLogin(_)))
                });
                prop_assert!(session.proofs.iter().any(|proof| proof.at == full.auth_time()));
                let shown = |proven| session.proofs.iter().any(|proof| proof.proven == proven);
                let [passkey, password, code] = [
                    SignedInBy::Passkey, SignedInBy::Password, SignedInBy::EmailCode,
                ].map(|by| shown(Proven::SignIn(by)));
                let step = shown(Proven::SecondStep(SecondStep::Totp));
                let is_new = has.password_since.is_some_and(|at| NOW - at < Duration::minutes(15));
                let two = usize::from(password) + usize::from(code) + usize::from(step) > 1
                    || (password && is_new);
                let check = |session: &SessionRow, organization, rules: &Rules| {
                    let could = !has.second_step || passkey || step;
                    prop_assert!(could, "a second step that they have was not asked for");
                    let entered = is_enough(session, organization, &rules.or_usual());
                    let has_none = !rules.unread && !has.can_meet(&rules.or_usual());
                    prop_assert!(entered || (has_none && (passkey || two)));
                    Ok(())
                };
                let mut asked = 0;
                for row in rows.memberships.iter().filter(|row| row.ended_at.is_none()) {
                    let Some(OrganizationRow { rules, .. }) = &row.shown else { continue };
                    let outside = [Method::OutsideLogin, Method::OutsideLoginOfApp];
                    let is_own = |one: &Method| !outside.contains(one);
                    if rules.methods.is_empty() || rules.methods.iter().any(is_own) {
                        asked += 1;
                        check(&session, row.organization, rules)?;
                    }
                }
                if asked == 0 {
                    session.seen_in.clear();
                    check(&session, organization(1), &Rules::default())?;
                }
            }
        }
    }

    fn has() -> impl Strategy<Value = Has> {
        (
            0..2_usize,
            of(0..40_i64),
            any::<bool>(),
            0..2_usize,
            any::<bool>(),
            any::<bool>(),
        )
            .prop_map(
                |(passkeys, set, second_step, recovery_codes, address, mail)| Has {
                    passkeys,
                    password_since: set.map(|minutes| NOW - Duration::minutes(minutes)),
                    second_step,
                    recovery_codes,
                    address,
                    gets_codes: address && mail,
                    to_show: !address && mail,
                },
            )
    }

    /// Does what the reason says is missing, for someone who is to come through this organization.
    fn mend(rows: &mut AccessRows, at: OrganizationId, reason: &Reason) {
        let whole = SessionRow {
            person_disabled_at: rows.session.as_ref().and_then(|row| row.person_disabled_at),
            ..good().session.unwrap()
        };
        match reason {
            Reason::Disabled => rows.session.as_mut().unwrap().person_disabled_at = None,
            Reason::AppOff => {
                let app = rows.app.get_or_insert_with(|| good().app.unwrap());
                app.disabled_at = None;
            }
            Reason::NotAMember | Reason::Ended => {
                rows.app.as_mut().unwrap().serves.insert(at);
                // The login of another organization says nothing in this one.
                if !rows.session.as_ref().unwrap().has_own_sign_in() {
                    rows.session = Some(whole);
                }
                let mut member = MembershipRow {
                    organization: at,
                    access: Vec::new(),
                    ..good().memberships.remove(0)
                };
                rows.memberships.retain(|row| {
                    if row.organization == at {
                        member.access.clone_from(&row.access);
                    }
                    row.organization != at
                });
                rows.memberships.push(member);
            }
            Reason::NoAccess => {
                for row in &mut rows.memberships {
                    row.access.push(None);
                }
            }
            Reason::ProofMissing(_) => {
                rows.session = Some(whole);
                for shown in rows
                    .memberships
                    .iter_mut()
                    .filter_map(|row| row.shown.as_mut())
                {
                    shown.rules = Rules::default();
                }
            }
        }
    }

    fn through() -> Through {
        Through::Session {
            person: PersonId::new(),
            session: SessionId::new(),
        }
    }

    /// The example that each of these spoils in one way.
    fn good() -> AccessRows {
        let member = |number| MembershipRow {
            id: MembershipId::from_uuid(Uuid::from_u128(number)),
            organization: organization(number),
            ended_at: None,
            shown: Some(OrganizationRow {
                name: format!("organization-{number}"),
                title: format!("Organization {number}"),
                rules: Rules::default(),
            }),
            inside: vec![Role::Auditor, Role::Admin, Role::Member],
            groups: BTreeSet::new(),
            access: vec![None],
        };
        AccessRows {
            session: Some(SessionRow {
                person_disabled_at: None,
                revoked_at: None,
                expires_at: NOW + Duration::HOUR,
                last_seen_at: NOW,
                idle: Duration::ZERO,
                seen_in: Vec::new(),
                proofs: vec![ProofRow::new(Proven::SignIn(SignedInBy::Passkey), NOW)],
            }),
            memberships: vec![member(1), member(2), member(3)],
            app: Some(AppRow {
                name: Mention {
                    id: AppId::new(),
                    name: "wiki".to_owned(),
                    title: "Wiki".to_owned(),
                },
                owner: organization(9),
                disabled_at: None,
                serves: BTreeSet::from([organization(1)]),
            }),
        }
    }

    fn judge(rows: AccessRows, through: Option<u128>) -> Result<Decision, Refused> {
        let through = through.map(organization);
        judge_app(PersonId::new(), through, SessionId::new(), rows, NOW)
    }

    /// In the order they are given in: each row also has the faults of all that come after it.
    #[test]
    fn each_refusal_says_why_and_whom_it_concerns() {
        type Spoil = fn(&mut AccessRows);
        let spoil: [(Spoil, Reason, &str, usize); 7] = [
            (
                |rows| rows.session = None,
                Reason::ProofMissing(Missing::SignIn),
                "sign_in_missing",
                0,
            ),
            (
                |rows| rows.session.as_mut().unwrap().person_disabled_at = Some(NOW),
                Reason::Disabled,
                "person_disabled",
                0,
            ),
            (
                |rows| rows.app.as_mut().unwrap().disabled_at = Some(NOW),
                Reason::AppOff,
                "app_off",
                0,
            ),
            (
                |rows| rows.app.as_mut().unwrap().serves.clear(),
                Reason::NotAMember,
                "not_a_member",
                0,
            ),
            (
                |rows| rows.memberships[0].ended_at = Some(NOW),
                Reason::Ended,
                "membership_ended",
                1,
            ),
            (
                |rows| rows.memberships[0].access.clear(),
                Reason::NoAccess,
                "no_access",
                1,
            ),
            (
                |rows| {
                    let session = rows.session.as_mut().unwrap();
                    session.proofs[0].proven = Proven::SignIn(SignedInBy::Password);
                },
                Reason::ProofMissing(Missing::SecondStep),
                "second_step_missing",
                1,
            ),
        ];
        assert!(matches!(judge(good(), None), Ok(Decision::Granted(_))));
        for at in 0..spoil.len() {
            let mut rows = good();
            for (spoil, ..) in spoil[at..].iter().rev() {
                spoil(&mut rows);
            }
            let refused = judge(rows, None).unwrap_err();
            let (_, reason, code, places) = &spoil[at];
            assert_eq!(refused.reason, *reason);
            assert_eq!(refused.reason.code(), *code);
            assert_eq!(
                refused.places,
                good().memberships[0..1][..*places]
                    .iter()
                    .map(MembershipRow::place)
                    .collect::<Vec<_>>()
            );
        }
        let method = Reason::ProofMissing(Missing::Method(BTreeSet::new()));
        assert_eq!(method.code(), "sign_in_method_missing");
        let another = Reason::ProofMissing(Missing::AnotherWay);
        assert_eq!(another.code(), "another_way_missing");
    }

    /// What the proptest finds by chance, said once by name: someone who came through A's outside
    /// login, and belongs to A alone or to B too, in each state that B can have them in.
    #[test]
    fn whoever_came_through_one_outside_login_is_told_nothing_of_the_rest() {
        let neutral = Reason::ProofMissing(Missing::AnotherWay);
        let serving = |rows: &mut AccessRows, organizations: &[u128]| {
            let theirs = organizations.iter().map(|number| organization(*number));
            let known: BTreeSet<_> = rows
                .memberships
                .iter()
                .map(|row| row.organization)
                .collect();
            rows.app.as_mut().unwrap().serves = theirs.filter(|it| known.contains(it)).collect();
        };
        let mut only_a = good();
        only_a.session.as_mut().unwrap().proofs[0].proven = outside(organization(1), 1);
        only_a.memberships.truncate(1);
        let rules = &mut only_a.memberships[0].shown.as_mut().unwrap().rules;
        rules.methods.insert(Method::OutsideLogin);

        type InB = fn(&mut MembershipRow);
        let states: [InB; 4] = [
            |_| {},
            |row| row.ended_at = Some(NOW),
            |row| row.access.clear(),
            |row| row.shown.as_mut().unwrap().rules.second_step = false,
        ];
        for state in states {
            let mut both = only_a.clone();
            both.memberships.push(good().memberships.remove(1));
            state(&mut both.memberships[1]);
            for rows in [only_a.clone(), both] {
                let app = |served: &[u128], chosen: Option<u128>| {
                    let mut rows = rows.clone();
                    serving(&mut rows, served);
                    judge(rows, chosen)
                };
                // B's app, and asking for B by name.
                for refused in [
                    app(&[2], None).unwrap_err(),
                    app(&[1, 2], Some(2)).unwrap_err(),
                    judge_inside(organization(2), through(), rows.clone(), NOW).unwrap_err(),
                ] {
                    assert_eq!((&refused.reason, refused.places), (&neutral, vec![]));
                }
                // A's app, which is open to B as well, offers no choice.
                let Ok(Decision::Granted(granted)) = app(&[1, 2], None) else {
                    panic!("not granted");
                };
                assert_eq!(granted.place().organization, organization(1));
            }
        }
    }

    #[test]
    fn two_ways_in_are_asked_about_and_one_is_taken() {
        let mut rows = good();
        let app = rows.app.as_mut().unwrap();
        app.serves.extend([organization(2), organization(3)]);
        // Access in the third place is missing, so it is no choice.
        rows.memberships[2].access.clear();
        // What the second asks for is not proven, and it is still a choice.
        rows.memberships[1]
            .shown
            .as_mut()
            .unwrap()
            .rules
            .methods
            .clear();
        let Ok(Decision::Choose(choices)) = judge(rows.clone(), None) else {
            panic!("no choice was offered");
        };
        let titles: Vec<_> = choices.iter().map(|choice| choice.title.as_str()).collect();
        assert_eq!(titles, ["Organization 1", "Organization 2"]);

        let Ok(Decision::Granted(granted)) = judge(rows.clone(), Some(1)) else {
            panic!("the first was not granted");
        };
        assert_eq!(granted.place().organization, organization(1));
        for (through, reason) in [
            (2, Reason::ProofMissing(Missing::Method(BTreeSet::new()))),
            (3, Reason::NoAccess),
            (4, Reason::NotAMember),
        ] {
            assert_eq!(
                judge(rows.clone(), Some(through)).unwrap_err().reason,
                reason
            );
        }
    }

    #[test]
    fn inside_the_highest_role_counts_and_without_one_a_member_is_a_member() {
        let mut rows = good();
        let acting = judge_inside(organization(1), through(), rows.clone(), NOW).unwrap();
        assert_eq!(acting.role(), Role::Admin);
        rows.memberships[0].inside.clear();
        let acting = judge_inside(organization(1), through(), rows.clone(), NOW).unwrap();
        assert_eq!(acting.role(), Role::Member);
        let refused = judge_inside(organization(4), through(), rows, NOW).unwrap_err();
        assert_eq!(refused.reason, Reason::NotAMember);
    }
}
