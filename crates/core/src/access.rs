//! The decision on who gets in, which is made here and nowhere else (ADR 0007). How it is asked, and
//! what keeps a check from being left out, is in the crate's own documentation.

use std::collections::BTreeSet;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::session::Counted;
use crate::{
    Acting, AppId, AppSessionId, AppSessionRow, MembershipId, Method, Named, OrganizationId,
    PersonId, ProofRow, Role, Rules, SessionId, SessionRow, Storage,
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
    pub title: String,
    pub rules: Rules,
}

#[derive(Clone, Debug)]
pub struct AppRow {
    pub name: Named<AppId>,
    pub owner: OrganizationId,
    pub disabled_at: Option<OffsetDateTime>,
    /// Which of the person's organizations it is open to.
    pub serves: BTreeSet<OrganizationId>,
}

/// Whether someone may open an app.
#[derive(Debug)]
#[must_use = "nobody gets in, or is told why not, without looking at this"]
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
    app: Named<AppId>,
    app_owner: OrganizationId,
    person: PersonId,
    session: Option<SessionId>,
    place: Place,
    roles: BTreeSet<String>,
    groups: BTreeSet<String>,
    auth_time: OffsetDateTime,
    proofs: Vec<ProofRow>,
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
            Self::ProofMissing(Missing::Method(_)) => "sign_in_method_missing",
            Self::ProofMissing(Missing::SecondStep) => "second_step_missing",
        }
    }
}

impl Granted {
    pub fn app(&self) -> &Named<AppId> {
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

    /// The person's roles in the app.
    pub fn roles(&self) -> &BTreeSet<String> {
        &self.roles
    }

    /// The names of the person's groups in the organization.
    pub fn groups(&self) -> &BTreeSet<String> {
        &self.groups
    }

    /// When the person signed in, as far as it counts for the organization: none of
    /// [`Granted::proofs`] is older. A sign-in to an app keeps this and the methods of the proofs, and
    /// [`decide_again`] holds them against the rules later.
    pub fn auth_time(&self) -> OffsetDateTime {
        self.auth_time
    }

    /// What was proven, as far as it counts for the organization. An outside login of another one is
    /// not in it, so the app does not learn of that.
    pub fn proofs(&self) -> &[ProofRow] {
        &self.proofs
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

/// Whether a sign-in to an app still holds: for a code, a token or a refresh token that rests on it.
///
/// It does not ask for the browser's session, which may be long gone. The organization's rules are
/// held against what the sign-in to the app says was proven, and when. Signing out of Hallkeep does
/// not end it; what does is its own end, that of the membership or the access, or the rules.
pub async fn decide_again<S: AccessStorage>(
    storage: &S,
    person: PersonId,
    app_session: AppSessionId,
    now: OffsetDateTime,
) -> Result<Result<Granted, Refused>, S::Error> {
    let rows = storage.app_session_rows(person, app_session).await?;
    Ok(judge_again(person, rows, now))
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
    Ok(judge_inside(organization, rows, now))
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
        Granted {
            app: app.name,
            app_owner: app.owner,
            person,
            session,
            place: self.row.place(),
            roles: self.row.access.into_iter().flatten().collect(),
            groups: self.row.groups,
            auth_time: proofs.since,
            proofs: proofs.proofs,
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
        }
    }
}

/// The session, when it is not over and the person not disabled.
fn session_of(row: Option<SessionRow>, now: OffsetDateTime) -> Result<SessionRow, Refused> {
    let session = row
        .filter(|session| !session.is_over(now))
        .ok_or_else(|| Refused::at([], Missing::SignIn.into()))?;
    if session.person_disabled_at.is_some() {
        return Err(Refused::at([], Reason::Disabled));
    }
    Ok(session)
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
    let app = app
        .filter(|app| app.disabled_at.is_none())
        .ok_or_else(|| Refused::at([], Reason::AppOff))?;
    memberships.retain(|row| {
        app.serves.contains(&row.organization)
            && through.is_none_or(|chosen| chosen == row.organization)
    });
    let live = live(memberships)?;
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
    let (app, member, others) = openings(rows.app, rows.memberships, through)?;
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

fn judge_again(
    person: PersonId,
    rows: AppSessionRows,
    now: OffsetDateTime,
) -> Result<Granted, Refused> {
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
    let proofs = member.asks(signed_in.proofs_for(&member.organization.rules, now))?;
    Ok(member.granted(app, person, signed_in.session, proofs))
}

fn judge_inside(
    organization: OrganizationId,
    rows: AccessRows,
    now: OffsetDateTime,
) -> Result<Acting, Refused> {
    let session = session_of(rows.session, now)?;
    let mut memberships = rows.memberships;
    memberships.retain(|row| row.organization == organization);
    let not_a_member = Refused::at([], Reason::NotAMember);
    let member = live(memberships)?.pop().ok_or(not_a_member)?;
    member.proofs(&session, now)?;
    // Whoever belongs here is at least a member.
    let role = member.row.inside.iter().copied().max();
    Ok(Acting::person(
        member.row.place(),
        role.unwrap_or(Role::Member),
    ))
}

#[cfg(test)]
mod tests {
    use proptest::collection::{btree_set, vec};
    use proptest::option::{of, weighted};
    use proptest::prelude::*;
    use time::Duration;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::{Proven, SecondStep, SignedInBy};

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

    fn proof() -> impl Strategy<Value = ProofRow> {
        let proven = prop_oneof![
            Just(Proven::SignIn(SignedInBy::Passkey)),
            Just(Proven::SignIn(SignedInBy::Password)),
            Just(Proven::SignIn(SignedInBy::EmailCode)),
            an_organization().prop_map(|of| Proven::SignIn(SignedInBy::OutsideLogin(of))),
            Just(Proven::SecondStep(SecondStep::Totp)),
        ];
        (proven, 0_i64..1500, 0_i64..200).prop_map(|(proven, age, idle)| ProofRow {
            proven,
            at: NOW - Duration::minutes(age),
            idle: Duration::minutes(idle),
        })
    }

    prop_compose! {
        fn session()(
            person_disabled_at in weighted(0.1, time()),
            revoked_at in weighted(0.1, time()),
            expires_in in -200_i64..2000,
            away in 0_i64..300,
            idle in 0_i64..200,
            proofs in vec(proof(), 0..5),
        ) -> SessionRow {
            let expires_at = NOW + Duration::minutes(expires_in);
            let last_seen_at = NOW - Duration::minutes(away);
            let idle = Duration::minutes(idle);
            SessionRow { person_disabled_at, revoked_at, expires_at, last_seen_at, idle, proofs }
        }
    }

    prop_compose! {
        fn rules()(
            methods in btree_set(prop_oneof![
                Just(Method::Passkey), Just(Method::Password),
                Just(Method::EmailCode), Just(Method::OutsideLogin),
            ], 0..5),
            second_step in any::<bool>(),
            idle_minutes in 0_u16..2000,
            longest_hours in 0_u16..40,
        ) -> Rules {
            Rules { methods, second_step, idle_minutes, longest_hours }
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
                shown: rules.map(|rules| OrganizationRow { title: "Title".to_owned(), rules }),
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
            let name = Named { id: AppId::new(), name: "Wiki".to_owned() };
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
                Proven::SignIn(SignedInBy::OutsideLogin(_)) => {
                    Proven::SignIn(SignedInBy::OutsideLogin(organization))
                }
                other => other,
            }).collect();
            let auth_time = NOW - Duration::minutes(age);
            AppSessionRow {
                organization, session, person_disabled_at, ended_at, auth_time, methods,
            }
        }
    }

    /// Whether what was proven is enough, worked out from the other end.
    fn is_enough(session: &SessionRow, organization: OrganizationId, rules: &Rules) -> bool {
        let is_fresh = |proof: &&ProofRow| {
            let away = [proof.idle, session.idle, NOW - session.last_seen_at];
            NOW - proof.at < Duration::hours(rules.longest_hours.into())
                && away
                    .iter()
                    .all(|away| *away < Duration::minutes(rules.idle_minutes.into()))
        };
        let fresh: Vec<_> = session.proofs.iter().filter(is_fresh).collect();
        let has = |proven| fresh.iter().any(|proof| proof.proven == proven);
        let stepped = !rules.second_step || has(Proven::SecondStep(SecondStep::Totp));
        rules.methods.iter().any(|method| match method {
            Method::Passkey => has(Proven::SignIn(SignedInBy::Passkey)),
            Method::OutsideLogin => has(Proven::SignIn(SignedInBy::OutsideLogin(organization))),
            Method::Password => stepped && has(Proven::SignIn(SignedInBy::Password)),
            Method::EmailCode => stepped && has(Proven::SignIn(SignedInBy::EmailCode)),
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

        /// No mix of rows lets in someone who is ended, disabled or without access, and whoever is
        /// refused is refused for something that is true.
        #[test]
        fn nobody_opens_an_app_who_may_not(rows in rows(), through in of(an_organization())) {
            let person = PersonId::new();
            let session = SessionId::new();
            let app = rows.app.clone();
            let could: Vec<_> = rows.memberships.iter().filter(|row| {
                row.ended_at.is_none() && row.shown.is_some() && !row.access.is_empty()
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
                    prop_assert_eq!(granted.groups(), &row.groups);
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
                Ok(Decision::Refused(refused)) | Err(refused) => match refused.reason {
                    Reason::Disabled => {
                        prop_assert!(rows.session.unwrap().person_disabled_at.is_some());
                    }
                    Reason::AppOff => {
                        prop_assert!(app.is_none_or(|app| app.disabled_at.is_some()));
                    }
                    Reason::ProofMissing(missing) => {
                        let over = rows.session.as_ref().is_none_or(|session| session.is_over(NOW));
                        if over {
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
                },
            }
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

        #[test]
        fn nobody_acts_in_an_organization_who_may_not(
            rows in rows(), organization in an_organization(),
        ) {
            match judge_inside(organization, rows.clone(), NOW) {
                Ok(acting) => {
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
    }

    /// The example that each of these spoils in one way.
    fn good() -> AccessRows {
        let member = |number| MembershipRow {
            id: MembershipId::from_uuid(Uuid::from_u128(number)),
            organization: organization(number),
            ended_at: None,
            shown: Some(OrganizationRow {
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
                proofs: vec![ProofRow::new(Proven::SignIn(SignedInBy::Passkey), NOW)],
            }),
            memberships: vec![member(1), member(2), member(3)],
            app: Some(AppRow {
                name: Named {
                    id: AppId::new(),
                    name: "Wiki".to_owned(),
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
        let acting = judge_inside(organization(1), rows.clone(), NOW).unwrap();
        assert_eq!(acting.role(), Role::Admin);
        rows.memberships[0].inside.clear();
        let acting = judge_inside(organization(1), rows.clone(), NOW).unwrap();
        assert_eq!(acting.role(), Role::Member);
        let refused = judge_inside(organization(4), rows, NOW).unwrap_err();
        assert_eq!(refused.reason, Reason::NotAMember);
    }
}
