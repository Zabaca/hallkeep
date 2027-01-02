//! An organization's own settings and rules, who holds which role in it, its apps' roles, who can
//! open what, and which other organizations an app is open to (ticket 14).

use std::collections::BTreeSet;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::manage::Setter;
use crate::{
    AccessId, Acting, AllKnownAgain, AppId, AskedAgain, Change, Group, GroupId, Has, KeyLowered,
    Listed, Made, Member, MembershipId, Mention, Method, Missing, NEED_APPROVAL, OfferId, Once,
    OrganizationId, Page, Proven, Reason, Ref, Role, RoleId, Rules, RulesFault, SIGNED_IN_LATELY,
    SessionRow, SignedInBy, Storage, Touches, Words,
};

/// How long the audit log is kept, in days: what an organization may choose.
pub const AUDIT_KEPT_DAYS: std::ops::RangeInclusive<u16> = 30..=3660;

/// How long an organization that has ended can be brought back. What it had is removed after that.
pub const ENDED_FOR: Duration = Duration::days(30);

/// How many offers of one organization can wait for the answer of another.
pub const OFFERS_TO_ONE: i64 = 10;

/// How many roles an app has at most. Everyone can have all of them, so what looks at everyone who can
/// open an app has to have an end.
pub const MOST_APP_ROLES: usize = 1000;

/// How many offers can wait for the answer of one organization, whoever made them.
pub const OFFERS_WAITING: i64 = 100;

/// How long an organization offers nothing to another that refused something of it. It is less than an
/// audit log is kept, which is where the refusal is looked up.
pub const REFUSED_FOR: Duration = Duration::DAY;

/// An organization's settings, but for its sign-in rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub organization: Mention<OrganizationId>,
    /// After how many days an entry of the audit log goes by itself.
    pub audit_kept_days: u16,
    /// Whether a risky change by an agent waits until a person has allowed it.
    pub agents_need_approval: bool,
    /// Counts the changes to these and to the sign-in rules.
    pub version: i64,
    pub created_at: OffsetDateTime,
}

/// What to change of them. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsChange {
    pub name: Option<String>,
    pub title: Option<String>,
    pub audit_kept_days: Option<u16>,
    /// Only a person changes this one.
    pub agents_need_approval: Option<bool>,
}

impl Settings {
    /// As they become, and each that differs from what it is now.
    pub fn changed(&self, change: &SettingsChange) -> (Self, Vec<Change>) {
        let mut becomes = self.clone();
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text("name", &mut becomes.organization.name, &change.name);
        set.text("title", &mut becomes.organization.title, &change.title);
        let days = &mut becomes.audit_kept_days;
        set.number("audit_kept_days", days, change.audit_kept_days);
        let asked = &mut becomes.agents_need_approval;
        set.switch(NEED_APPROVAL, asked, change.agents_need_approval);
        (becomes, changes)
    }
}

/// An organization's sign-in rules, with the version that they share with its settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulesNow {
    pub rules: Rules,
    pub version: i64,
}

/// What to change of the sign-in rules. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesChange {
    pub methods: Option<BTreeSet<Method>>,
    /// Only for rules that take nothing but an outside login. Where they take more, none is left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owners_with_passkey: Option<BTreeSet<MembershipId>>,
    pub second_step: Option<bool>,
    pub idle_minutes: Option<u16>,
    pub longest_hours: Option<u16>,
}

impl Rules {
    /// The change that has them take an outside login, or none where they do already.
    pub fn with_outside(&self) -> Option<RulesChange> {
        let mut methods = self.methods.clone();
        methods.insert(Method::OutsideLogin).then(|| RulesChange {
            methods: Some(methods),
            ..RulesChange::default()
        })
    }

    /// The change that takes an outside login out of them, or none where they do not name one. Where they take
    /// nothing else, the usual ways come in its place with their second step.
    pub fn without_outside(&self) -> Option<RulesChange> {
        if self.are_unread() || !self.methods.contains(&Method::OutsideLogin) {
            return None;
        }
        let mut methods = self.methods.clone();
        methods.remove(&Method::OutsideLogin);
        // The login of an app is no way in by itself: whoever makes the app can close it.
        let is_left = methods.iter().any(|one| *one != Method::OutsideLoginOfApp);
        let usual = (!is_left).then(Self::default);
        methods.extend(usual.iter().flat_map(|usual| &usual.methods).copied());
        Some(RulesChange {
            second_step: usual.map(|usual| usual.second_step),
            methods: Some(methods),
            ..RulesChange::default()
        })
    }

    /// As they become, and each that differs from what it is now. Refused when nobody could meet
    /// them. Rules of which something cannot be read are replaced as a whole or not at all: what is
    /// left as it is would otherwise be lost without a word.
    pub fn changed(
        &self,
        change: &RulesChange,
    ) -> Result<(Self, Vec<Change>), OrganizationFailure> {
        let RulesChange {
            methods,
            owners_with_passkey,
            second_step,
            idle_minutes,
            longest_hours,
        } = change;
        let whole = methods.is_some()
            && second_step.is_some()
            && idle_minutes.is_some()
            && longest_hours.is_some();
        if self.are_unread() && !whole {
            return Err(OrganizationFailure::RulesUnread);
        }
        let mut becomes = self.clone();
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.methods("methods", &mut becomes.methods, methods);
        let named = if becomes.take_only_outside() {
            owners_with_passkey.clone()
        } else if owners_with_passkey
            .as_ref()
            .is_some_and(|some| !some.is_empty())
        {
            return Err(OnlyOutside::NotTheRule.into());
        } else {
            Some(BTreeSet::new())
        };
        set.members(
            "owners_with_passkey",
            &mut becomes.owners_with_passkey,
            &named,
        );
        set.switch("second_step", &mut becomes.second_step, *second_step);
        set.number("idle_minutes", &mut becomes.idle_minutes, *idle_minutes);
        set.number("longest_hours", &mut becomes.longest_hours, *longest_hours);
        if becomes.unread {
            becomes.unread = false;
            changes.push(Change {
                field: "rules".to_owned(),
                from: "unreadable".to_owned(),
                to: "replaced".to_owned(),
            });
        }
        match becomes.fault() {
            Some(fault) => Err(OrganizationFailure::RulesNobodyMeets(fault)),
            None => Ok((becomes, changes)),
        }
    }
}

/// What keeps an organization from having everybody come through its outside login. None says of another owner what
/// they have to sign in with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnlyOutside {
    /// It takes an owner who is signed in, and nobody can ask for it.
    ByOwner,
    /// They are not among those whom they name.
    NameYourself,
    /// They have no passkey.
    NoPasskey,
    /// They did not come by it a few minutes ago at most.
    ComeByItFirst,
    /// This one is no owner here.
    NoOwner(MembershipId),
    /// The rules take more than an outside login, so nobody has to be named.
    NotTheRule,
}

impl From<OnlyOutside> for OrganizationFailure {
    fn from(why: OnlyOutside) -> Self {
        Self::OnlyOutside(why)
    }
}

/// Whoever has everybody come through the outside login: what they have, and what they showed.
#[derive(Clone, Copy, Debug)]
pub struct SaysOnlyOutside<'a> {
    pub member: MembershipId,
    pub has: &'a Has,
    pub session: &'a SessionRow,
}

/// Whether they may have everybody come through the outside login, or change which owners need not. `owners` are all
/// who are owners now. `is_new` says that the rules took something else so far:
/// after that the login may be away, and they come to change the names just then.
pub fn may_take_only_outside(
    rules: &Rules,
    maker: SaysOnlyOutside<'_>,
    organization: OrganizationId,
    owners: &BTreeSet<MembershipId>,
    is_new: bool,
    now: OffsetDateTime,
) -> Result<(), OnlyOutside> {
    let named = &rules.owners_with_passkey;
    if !owners.contains(&maker.member) {
        return Err(OnlyOutside::ByOwner);
    }
    if !named.contains(&maker.member) {
        return Err(OnlyOutside::NameYourself);
    }
    if let Some(other) = named.iter().find(|one| !owners.contains(one)) {
        return Err(OnlyOutside::NoOwner(*other));
    }
    if maker.has.passkeys == 0 {
        return Err(OnlyOutside::NoPasskey);
    }
    let came_lately = maker.session.proofs.iter().any(|proof| {
        matches!(proof.proven, Proven::SignIn(SignedInBy::OutsideLogin(by))
            if by.organization() == organization && by.taken_from().is_none())
            && now - proof.at < SIGNED_IN_LATELY
    });
    if is_new && !came_lately {
        return Err(OnlyOutside::ComeByItFirst);
    }
    Ok(())
}

/// Whether what a session proved would be enough for these rules, and otherwise what is missing. For
/// whoever is about to make them theirs. It lets nobody in anywhere.
pub fn would_let_in(
    session: &SessionRow,
    organization: OrganizationId,
    rules: &Rules,
    now: OffsetDateTime,
) -> Result<(), Missing> {
    session.proofs_for(organization, rules, now).map(drop)
}

/// What to change of a group. What is None stays as it is, and `Some(None)` takes the outside id
/// away.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupChange {
    pub name: Option<String>,
    pub title: Option<String>,
    pub external_id: Option<Option<String>>,
}

impl Group {
    /// The group as it becomes, and each setting that differs from what it is now.
    pub fn changed(&self, change: &GroupChange) -> (Self, Vec<Change>) {
        let mut becomes = self.clone();
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text("name", &mut becomes.name, &change.name);
        set.text("title", &mut becomes.title, &change.title);
        let id = &mut becomes.external_id;
        set.maybe("external_id", id, &change.external_id);
        (becomes, changes)
    }
}

/// A role that an app knows, which is the app's own and has nothing to do with [`Role`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRole {
    pub id: RoleId,
    /// What the app is told.
    pub name: String,
    pub title: String,
    pub version: i64,
    /// How many times access was given with it in the organization that owns the app.
    pub grants: i64,
    pub created_at: OffsetDateTime,
}

#[derive(Clone, Debug)]
pub struct NewAppRole {
    pub name: String,
    pub title: String,
}

/// What to change of a role in an app. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppRoleChange {
    pub name: Option<String>,
    pub title: Option<String>,
}

impl AppRole {
    /// The role as it becomes, and each setting that differs from what it is now.
    pub fn changed(&self, change: &AppRoleChange) -> (Self, Vec<Change>) {
        let mut becomes = self.clone();
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text("name", &mut becomes.name, &change.name);
        set.text("title", &mut becomes.title, &change.title);
        (becomes, changes)
    }
}

/// One time that access was given, as one of the people it reaches has it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Given {
    pub id: AccessId,
    /// The group they have it through. None when it was given to them.
    pub group: Option<Mention<GroupId>>,
    /// The role in the app that comes with it.
    pub role: Option<String>,
}

/// Whether someone can open an app, as [`crate::judge_opening`] says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening<W> {
    /// The person or the app that was asked for.
    pub what: W,
    /// Their roles in the app, or why they are refused.
    pub opens: Result<BTreeSet<String>, Reason>,
    /// Each time access was given to them, also when they are refused for something else.
    pub grants: Vec<Given>,
}

/// Somebody, as one app knows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownAt {
    pub id: MembershipId,
    pub name: String,
    /// The app knew them before it came here, by an id that is kept.
    pub known_before: bool,
}

/// Which of them to tell of. What is None leaves nothing out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpeningFilter {
    pub search: Option<Words>,
    /// Only this one, among the people who can open an app.
    pub person: Option<MembershipId>,
    /// Only those who can, or only those who cannot.
    pub opens: Option<bool>,
    /// Also people whose membership has ended.
    pub ended: bool,
}

/// An app that another organization offers to open to this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub id: OfferId,
    pub app: AppId,
    pub app_title: String,
    /// Which organization the app belongs to.
    pub owner_title: String,
    /// The organization it is offered to.
    pub to: OrganizationId,
    pub created_at: OffsetDateTime,
}

/// An organization that an app is open to, or offered to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    pub organization: OrganizationId,
    /// What it is called. None until it has said yes: that is not told to whoever knows its id.
    pub called: Option<(String, String)>,
    /// Whether it has said yes.
    pub open: bool,
    /// Since when it is open, or offered.
    pub since: OffsetDateTime,
}

/// An app of another organization that is open to this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedApp {
    pub app: Mention<AppId>,
    pub owner_title: Option<String>,
    pub enabled: bool,
    pub since: OffsetDateTime,
}

/// An organization that has ended (refusal R53).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndedOrganization {
    pub organization: Mention<OrganizationId>,
    pub ended_at: OffsetDateTime,
}

impl EndedOrganization {
    /// Until when whoever runs Hallkeep can bring it back.
    pub fn kept_until(&self) -> OffsetDateTime {
        self.ended_at + ENDED_FOR
    }
}

/// What the API needs of the database for them. `version` is the one that a change was made for:
/// without it, any will do.
pub trait Organizations: Storage {
    /// Of each of these whether an app of this organization would know them again, in the order in which they were
    /// given. What is kept is never told, and nothing is changed. Whoever is no member is not found. That one of them
    /// opened the app through another organization is not looked at: the answer would say that they belong to it.
    fn known_again(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        asked: &[AskedAgain],
    ) -> impl Future<Output = Result<AllKnownAgain, Self::Error>> + Send;

    fn settings(&self, by: &Acting) -> impl Future<Output = Result<Settings, Self::Error>> + Send;

    fn change_settings(
        &self,
        by: &Acting,
        version: Option<i64>,
        change: &SettingsChange,
    ) -> impl Future<Output = Result<Settings, Self::Error>> + Send;

    fn sign_in_rules(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<RulesNow, Self::Error>> + Send;

    /// Refused when nobody could meet them, and when they would shut out whoever makes them or every
    /// owner there is.
    fn change_rules(
        &self,
        by: &Acting,
        version: Option<i64>,
        change: &RulesChange,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<RulesNow, Self::Error>> + Send;

    /// Whom a change of the rules would touch, in counts. It changes nothing, and is refused as
    /// [`Organizations::change_rules`] is.
    fn weigh_rules(
        &self,
        by: &Acting,
        version: Option<i64>,
        change: &RulesChange,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Touches, Self::Error>> + Send;

    /// Ends the organization, which `name` has to name by its short name. From then on nobody gets into it, by any
    /// door, and its apps are turned off. An owner who is there does it, or whoever runs Hallkeep, and no key.
    fn end_organization(
        &self,
        by: &Acting,
        name: &str,
    ) -> impl Future<Output = Result<EndedOrganization, Self::Error>> + Send;

    fn change_group(
        &self,
        by: &Acting,
        group: &Ref<GroupId>,
        version: Option<i64>,
        change: &GroupChange,
    ) -> impl Future<Output = Result<Group, Self::Error>> + Send;

    /// Gives someone a role inside Hallkeep.
    fn give_role(
        &self,
        by: &Acting,
        to: MembershipId,
        role: Role,
    ) -> impl Future<Output = Result<Member, Self::Error>> + Send;

    /// Takes a role inside Hallkeep from someone, and says which of the keys that they made do less from
    /// then on.
    fn take_role(
        &self,
        by: &Acting,
        from: MembershipId,
        role: Role,
    ) -> impl Future<Output = Result<(Member, Vec<KeyLowered>), Self::Error>> + Send;

    fn app_roles(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        page: Page<RoleId>,
    ) -> impl Future<Output = Result<Listed<AppRole>, Self::Error>> + Send;

    fn app_role(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        role: &Ref<RoleId>,
    ) -> impl Future<Output = Result<AppRole, Self::Error>> + Send;

    fn add_app_role(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        new: &NewAppRole,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<AppRole>, Self::Error>> + Send;

    fn change_app_role(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        role: &Ref<RoleId>,
        version: Option<i64>,
        change: &AppRoleChange,
    ) -> impl Future<Output = Result<AppRole, Self::Error>> + Send;

    /// Removes the role, and with it all access that was given with it. Gives it as it was.
    fn remove_app_role(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        role: &Ref<RoleId>,
        version: Option<i64>,
    ) -> impl Future<Output = Result<AppRole, Self::Error>> + Send;

    /// An app that access can be given to: one's own, or another organization's that is open to
    /// this one.
    fn app_here(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<Mention<AppId>, Self::Error>> + Send;

    /// Whether each person of the organization can open an app, which can be another organization's
    /// that is open to this one.
    fn who_can_open(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        filter: &OpeningFilter,
        page: Page<MembershipId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Listed<Opening<KnownAt>>, Self::Error>> + Send;

    /// Whether a person can open each app that there is for the organization.
    fn what_opens(
        &self,
        by: &Acting,
        person: MembershipId,
        filter: &OpeningFilter,
        page: Page<AppId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Listed<Opening<Mention<AppId>>>, Self::Error>> + Send;

    /// The organizations that an app is open to or offered to.
    fn served(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        page: Page<OrganizationId>,
    ) -> impl Future<Output = Result<Listed<Served>, Self::Error>> + Send;

    /// Offers an app to another organization, which has to say yes before anything comes of it.
    fn offer_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        to: OrganizationId,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<Offer>, Self::Error>> + Send;

    /// Closes an app to another organization, with the access and the sign-ins there, or takes back
    /// the offer. Gives it as it was.
    fn close_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        to: OrganizationId,
    ) -> impl Future<Output = Result<Served, Self::Error>> + Send;

    /// The offers that wait for this organization's answer.
    fn offers(
        &self,
        by: &Acting,
        page: Page<OfferId>,
    ) -> impl Future<Output = Result<Listed<Offer>, Self::Error>> + Send;

    fn accept_offer(
        &self,
        by: &Acting,
        offer: OfferId,
    ) -> impl Future<Output = Result<OpenedApp, Self::Error>> + Send;

    fn refuse_offer(
        &self,
        by: &Acting,
        offer: OfferId,
    ) -> impl Future<Output = Result<Offer, Self::Error>> + Send;

    /// The apps of others that are open to this organization.
    fn opened_apps(
        &self,
        by: &Acting,
        page: Page<AppId>,
    ) -> impl Future<Output = Result<Listed<OpenedApp>, Self::Error>> + Send;

    /// Gives up an app of another organization, with the access and the sign-ins here.
    fn give_up_app(
        &self,
        by: &Acting,
        app: AppId,
    ) -> impl Future<Output = Result<OpenedApp, Self::Error>> + Send;
}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrganizationFailure {
    /// The short name is in use in the installation.
    NameTaken,
    /// Another group has this outside id.
    ExternalIdTaken,
    AlreadyHasRole,
    RoleNotHeld,
    /// There is no date on which this person is to leave.
    NoLeaveDate,
    /// The time that a date names has come already.
    LeaveDatePassed,
    /// Whoever ends several is among them, and leaves by themselves instead.
    OwnAmongOthers,
    /// Somebody else decided the date on which they leave, so they do not take it back or move it.
    LeaveDateDecided,
    /// Shortening the log removes what is older, and only an owner may.
    LogShortenedByOwner,
    RulesNobodyMeets(RulesFault),
    /// Something in the stored rules cannot be read, and the change does not replace all of them.
    RulesUnread,
    /// They would shut out whoever makes them, who has not proven this.
    RulesShutOutMaker(Missing),
    /// No owner has the means to get in by them.
    RulesShutOutOwners,
    /// They take nothing but an outside login, or name owners who need not come through it, and something is missing
    /// for that.
    OnlyOutside(OnlyOutside),
    /// They ask for a second step while an outside login is on, by which nobody is asked for one.
    SecondStepWithOutside,
    /// They take no outside login any more while one is on, so that its button would lead nowhere.
    OutsideStillOn,
    /// The database takes no change of an organization whose rules nobody can meet, until those are
    /// mended.
    RulesFirst,
    /// There is no organization with the id that an app is to be offered to.
    NobodyToOffer,
    AlreadyOffered,
    /// The organization refused an app of this one a short while ago. From this moment on it can be
    /// offered something again.
    OfferRefusedLately(OffsetDateTime),
    /// The app has [`MOST_APP_ROLES`].
    TooManyAppRoles,
    /// As many offers of this organization as there can be wait for the answer of that one.
    TooManyOffersToOne,
    /// As many offers as there can be wait there, whoever made them.
    TooManyOffersThere,
    AlreadyOpen,
    /// The app belongs to this organization, which has closed it to its own people.
    NotOpenHere,
    /// The app is neither open nor offered to the organization that it is to be closed to.
    NotOpenThere,
    /// Several organizations have opened an app with this short name to this one.
    SeveralApps,
    /// Only an owner who is there ends the organization, or whoever runs Hallkeep.
    EndedByOwner,
    /// Only an owner who is there says that all was looked at after a restore.
    RestoreDoneByOwner,
    /// The name that was given to end the organization is not its own.
    EndsAnother,
    /// Only an owner who is there takes out somebody's name, or whoever runs Hallkeep.
    NameRemovedByOwner,
    /// They belong here still, or left less than 30 days ago.
    NotLeftLongEnough,
    /// An account of theirs in an app waits for a person, or is still to be closed.
    AccountStillOpen,
    /// An invitation to their address can still be accepted.
    InvitedAgain,
    /// It has ended, a moment ago for whoever is told so.
    Ended,
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use time::Duration;

    use super::*;

    fn said(changes: &[Change]) -> Vec<String> {
        changes
            .iter()
            .map(|change| format!("{}: {} -> {}", change.field, change.from, change.to))
            .collect()
    }

    fn mention<I>(id: I) -> Mention<I> {
        Mention {
            id,
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        }
    }

    /// Refusal R51: rules that take nothing else become the usual ones, and no others are touched.
    #[test]
    fn rules_without_an_outside_login_take_something_still() {
        let of = |methods: &[Method], second_step| Rules {
            methods: methods.iter().copied().collect(),
            second_step,
            ..Rules::default()
        };
        let without = |rules: Rules| {
            let change = rules.without_outside()?;
            Some(rules.changed(&change).unwrap().0)
        };
        let outside = Method::OutsideLogin;
        assert_eq!(without(of(&[Method::Password], false)), None);
        assert_eq!(
            without(of(&[outside, Method::Password], false)),
            Some(of(&[Method::Password], false))
        );
        assert_eq!(without(of(&[outside], false)), Some(Rules::default()));
        // The login of an app stays, and is never what is left alone.
        let of_app = Method::OutsideLoginOfApp;
        let mut usual = Rules::default();
        usual.methods.insert(of_app);
        assert_eq!(without(of(&[outside, of_app], false)), Some(usual));
        assert_eq!(
            without(of(&[outside, of_app, Method::Password], false)),
            Some(of(&[of_app, Method::Password], false))
        );
    }

    #[test]
    fn settings_say_what_differs() {
        let settings = Settings {
            organization: mention(OrganizationId::new()),
            audit_kept_days: 365,
            agents_need_approval: true,
            version: 1,
            created_at: OffsetDateTime::UNIX_EPOCH,
        };
        let same = SettingsChange {
            name: Some("wiki".to_owned()),
            title: Some("Wiki".to_owned()),
            audit_kept_days: Some(365),
            agents_need_approval: Some(true),
        };
        for nothing in [SettingsChange::default(), same] {
            assert_eq!(settings.changed(&nothing), (settings.clone(), vec![]));
        }
        let (becomes, changes) = settings.changed(&SettingsChange {
            name: Some("notes".to_owned()),
            title: Some("Notes".to_owned()),
            audit_kept_days: Some(30),
            agents_need_approval: Some(false),
        });
        assert_eq!(becomes.organization.name, "notes");
        assert_eq!(becomes.organization.title, "Notes");
        assert_eq!(becomes.audit_kept_days, 30);
        assert!(!becomes.agents_need_approval);
        let all = [
            "name: wiki -> notes",
            "title: Wiki -> Notes",
            "audit_kept_days: 365 -> 30",
            "agents_need_approval: true -> false",
        ];
        assert_eq!(said(&changes), all);
    }

    #[test]
    fn a_group_and_a_role_say_what_differs() {
        let group = Group {
            id: GroupId::new(),
            name: "staff".to_owned(),
            title: "Staff".to_owned(),
            external_id: Some("crm-7".to_owned()),
            version: 1,
            created_at: OffsetDateTime::UNIX_EPOCH,
        };
        let nothing = GroupChange::default();
        assert_eq!(group.changed(&nothing), (group.clone(), vec![]));
        let (becomes, changes) = group.changed(&GroupChange {
            name: Some("all".to_owned()),
            title: Some("All".to_owned()),
            external_id: Some(None),
        });
        assert_eq!(becomes.external_id, None);
        let all = [
            "name: staff -> all",
            "title: Staff -> All",
            "external_id: crm-7 -> ",
        ];
        assert_eq!(said(&changes), all);

        let role = AppRole {
            id: RoleId::new(),
            name: "editor".to_owned(),
            title: "Editor".to_owned(),
            version: 1,
            grants: 0,
            created_at: OffsetDateTime::UNIX_EPOCH,
        };
        let nothing = AppRoleChange::default();
        assert_eq!(role.changed(&nothing), (role.clone(), vec![]));
        let (becomes, changes) = role.changed(&AppRoleChange {
            name: Some("writer".to_owned()),
            title: Some("Writer".to_owned()),
        });
        assert_eq!((&*becomes.name, &*becomes.title), ("writer", "Writer"));
        let all = ["name: editor -> writer", "title: Editor -> Writer"];
        assert_eq!(said(&changes), all);
    }

    #[test]
    fn rules_change_one_by_one_and_say_what_differs() {
        let usual = Rules::default();
        let nothing = RulesChange::default();
        assert_eq!(usual.changed(&nothing), Ok((usual.clone(), vec![])));
        let change = RulesChange {
            owners_with_passkey: None,
            methods: Some(BTreeSet::from([Method::Passkey, Method::EmailCode])),
            second_step: Some(false),
            idle_minutes: Some(30),
            longest_hours: Some(12),
        };
        let (becomes, changes) = usual.changed(&change).unwrap();
        assert_eq!(Some(&becomes.methods), change.methods.as_ref());
        let rest = (
            becomes.second_step,
            becomes.idle_minutes,
            becomes.longest_hours,
        );
        assert_eq!(rest, (false, 30, 12));
        let all = [
            "methods: passkey, password -> passkey, email_code",
            "second_step: true -> false",
            "idle_minutes: 1440 -> 30",
            "longest_hours: 168 -> 12",
        ];
        assert_eq!(said(&changes), all);
    }

    #[test]
    fn rules_that_nobody_can_meet_are_refused_and_can_be_mended() {
        let none = || RulesChange {
            methods: Some(BTreeSet::new()),
            ..RulesChange::default()
        };
        let idle = RulesChange {
            idle_minutes: Some(0),
            ..RulesChange::default()
        };
        let time = RulesChange {
            longest_hours: Some(0),
            ..RulesChange::default()
        };
        for (change, fault) in [
            (none(), RulesFault::NoMethod),
            (idle, RulesFault::NoIdleTime),
            (time, RulesFault::NoTime),
        ] {
            let refused = Err(OrganizationFailure::RulesNobodyMeets(fault));
            assert_eq!(Rules::default().changed(&change), refused);
        }
        let broken = Rules {
            methods: BTreeSet::new(),
            ..Rules::default()
        };
        // What does not mend them is refused as well.
        let other = RulesChange {
            second_step: Some(false),
            ..RulesChange::default()
        };
        assert!(broken.changed(&other).is_err());
        let mend = RulesChange {
            methods: Some(BTreeSet::from([Method::Passkey])),
            ..RulesChange::default()
        };
        assert_eq!(broken.changed(&mend).unwrap().0.fault(), None);
    }

    #[test]
    fn rules_that_cannot_be_read_are_replaced_as_a_whole_or_not_at_all() {
        let stored = serde_json::json!({ "methods": ["passkey"], "only_from_the_office": true });
        let unread = Rules::read(&stored);
        let mut change = RulesChange {
            owners_with_passkey: None,
            methods: Some(BTreeSet::from([Method::Passkey])),
            second_step: Some(true),
            idle_minutes: Some(60),
            longest_hours: None,
        };
        let refused = Err(OrganizationFailure::RulesUnread);
        assert_eq!(unread.changed(&change), refused);
        change.longest_hours = Some(168);
        let (becomes, changes) = unread.changed(&change).unwrap();
        assert!(!becomes.are_unread() && becomes.fault().is_none());
        // Also when all four say what is there: something else goes.
        assert_eq!(changes.last().unwrap().field, "rules");
    }

    proptest! {
        /// No change leaves an organization with rules that nobody can meet, whatever they were.
        #[test]
        fn no_change_ends_in_rules_that_nobody_can_meet(
            was in (0_u16..3, 0_u16..3, 0_usize..3),
            becomes in (
                proptest::option::of(0_u16..3),
                proptest::option::of(0_u16..3),
                proptest::option::of(0_usize..3),
            ),
        ) {
            let some = |count: usize| -> BTreeSet<Method> {
                [Method::Passkey, Method::Password].into_iter().take(count).collect()
            };
            let rules = Rules {
                idle_minutes: was.0,
                longest_hours: was.1,
                methods: some(was.2),
                ..Rules::default()
            };
            let change = RulesChange {
            owners_with_passkey: None,
                idle_minutes: becomes.0,
                longest_hours: becomes.1,
                methods: becomes.2.map(some),
                second_step: None,
            };
            let expected = becomes.0.unwrap_or(was.0) > 0
                && becomes.1.unwrap_or(was.1) > 0
                && becomes.2.unwrap_or(was.2) > 0;
            prop_assert_eq!(rules.changed(&change).is_ok(), expected);
        }
    }

    #[test]
    fn whoever_makes_rules_is_told_what_they_lack_for_them() {
        use crate::{ProofRow, Proven, SignedInBy};
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(1);
        let session = SessionRow {
            person_disabled_at: None,
            revoked_at: None,
            expires_at: now + Duration::DAY,
            last_seen_at: now,
            idle: Duration::minutes(20),
            seen_in: Vec::new(),
            proofs: vec![ProofRow::new(
                Proven::SignIn(SignedInBy::Passkey),
                now - Duration::hours(3),
            )],
        };
        let asks = |rules: Rules| would_let_in(&session, OrganizationId::new(), &rules, now);
        assert_eq!(asks(Rules::default()), Ok(()));
        let password = Rules {
            methods: BTreeSet::from([Method::Password]),
            ..Rules::default()
        };
        assert!(matches!(asks(password), Err(Missing::Method(_))));
        for short in [
            Rules {
                idle_minutes: 20,
                ..Rules::default()
            },
            Rules {
                longest_hours: 3,
                ..Rules::default()
            },
        ] {
            assert!(asks(short).is_err());
        }
    }
}
