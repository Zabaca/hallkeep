//! The customers of an app: organizations that were made for it (ticket 40, refusal R52).
//!
//! A customer is an organization like any other, with walls of its own. Whoever made the app gets no way into
//! it but one narrow door, [`decide_for_customer`], and what goes through that is [`ForCustomer`] and nothing
//! else. The people of a customer come in by [`decide_access`](crate::decide_access) as everywhere.

use std::collections::BTreeSet;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{
    Accepted, Acting, Actor, AgentId, AppId, ByAccount, Failure, FullySignedIn, InvitedThere,
    InvitedTo, Keeps, KeyId, KeyRefused, KeyStorage, Listed, Look, Made, MembershipId, Mention,
    Method, NameParts, NewLink, NewMeans, NewPasskey, Once, OrganizationId, Page, Permission,
    PersonId, Ref, Role, RoleId, Rules, ShownCode, Through, ToJoin, decide_key,
};

/// What an app may do at a customer that was made for it. This is all of it: what is not here an app cannot do
/// there, so not the rules, not how somebody signs in, no role inside Hallkeep, no other app and not the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ForCustomer {
    /// Its title.
    SeeTitle,
    /// Who has access to this app there, and with which role in it.
    SeeAccess,
    /// As plain members. The first owner is invited when the customer is made, and nobody as an owner after that.
    InviteMembers,
    /// Access to this app, and roles in it.
    ChangeAccess,
}

impl ForCustomer {
    pub const ALL: [Self; 4] = [
        Self::SeeTitle,
        Self::SeeAccess,
        Self::InviteMembers,
        Self::ChangeAccess,
    ];

    /// What the key's own role has to allow, as it would in the organization that the app belongs to.
    pub fn needs(self) -> Permission {
        match self {
            Self::SeeTitle | Self::SeeAccess => Permission::Read,
            Self::InviteMembers => Permission::ManagePeople,
            Self::ChangeAccess => Permission::ManageAccess,
        }
    }
}

/// A key of an app, let in at one customer of that app by [`decide_for_customer`].
///
/// It is no [`Acting`], and nothing makes one of it. So whatever takes one, which is all that somebody of the
/// organization itself can do, does not take this:
///
/// ```compile_fail,E0308
/// # use hallkeep_core::*;
/// fn read_the_log(by: &Acting) {}
/// fn at_a_customer(by: &ActingForApp) {
///     read_the_log(by);
/// }
/// ```
///
/// Nor can it be made by hand:
///
/// ```compile_fail,E0451
/// # use hallkeep_core::*;
/// fn at_another_one(by: ActingForApp, customer: OrganizationId) -> ActingForApp {
///     ActingForApp { customer, ..by }
/// }
/// ```
///
/// What it says was true at one moment. Whoever changes something asks again in the transaction that changes it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct ActingForApp {
    app: AppId,
    owner: OrganizationId,
    customer: OrganizationId,
    agent: AgentId,
    key: KeyId,
    role: Role,
}

impl ActingForApp {
    pub fn app(&self) -> AppId {
        self.app
    }

    /// The organization that the app and the key belong to.
    pub fn owner(&self) -> OrganizationId {
        self.owner
    }

    pub fn customer(&self) -> OrganizationId {
        self.customer
    }

    pub fn agent(&self) -> AgentId {
        self.agent
    }

    pub fn key(&self) -> KeyId {
        self.key
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn may(&self, what: ForCustomer) -> bool {
        self.role.may(what.needs())
    }
}

/// What the owner of an app has written down about a key of theirs, the app and one other organization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomerRow {
    /// Whether the key is good for named apps alone, and this is one of them.
    pub names_app: bool,
    /// How the app is open to that organization. None when it is not, whether there is such an organization or
    /// not, and for an app that is not theirs.
    pub opening: Option<CustomerOpening>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomerOpening {
    /// Whether the organization was made for this app, and has kept it open since.
    pub made_for_app: bool,
    pub app_disabled_at: Option<OffsetDateTime>,
}

/// Why a key of an app does nothing at an organization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotForCustomer {
    #[error(transparent)]
    Key(#[from] KeyRefused),
    /// It says nothing of the organization: that is looked at only for the key of an app.
    #[error(
        "This key is not one for this app alone. Use a key that names the app, which an admin makes with \"hallkeep key create\"."
    )]
    NotOfApp,
    /// The same whether there is no such organization, it was not made for this app, or it has closed the app.
    #[error(
        "The app has no such customer. A key of an app reaches only organizations that were made for it, while they keep the app open."
    )]
    NoCustomer,
    /// Told only about a customer of the app.
    #[error("The app is turned off, so its keys do nothing for its customers. Turn it on first.")]
    AppOff,
}

impl NotForCustomer {
    /// A name for programs, which never changes.
    pub fn code(self) -> &'static str {
        match self {
            Self::Key(why) => why.code(),
            Self::NotOfApp => "key_not_of_app",
            Self::NoCustomer => "customer_not_found",
            Self::AppOff => "customer_app_off",
        }
    }
}

/// Whether the key with this hash may do something for an app at a customer of it. The fourth of the doors,
/// beside [`decide_access`](crate::decide_access), [`decide_inside`](crate::decide_inside) and [`decide_key`],
/// and the only one that leads into an organization that whoever comes does not belong to.
pub async fn decide_for_customer<S: Customers>(
    storage: &S,
    key: [u8; 32],
    app: AppId,
    customer: OrganizationId,
    now: OffsetDateTime,
) -> Result<Result<ActingForApp, NotForCustomer>, S::Error> {
    let by = match decide_key(storage, key, now).await? {
        Ok(by) => by,
        Err(refused) => return Ok(Err(refused.into())),
    };
    let_in_at_customer(storage, &by, app, customer).await
}

/// The same for a key that was found already, with what it may do then.
pub async fn let_in_at_customer<S: Customers>(
    storage: &S,
    by: &Acting,
    app: AppId,
    customer: OrganizationId,
) -> Result<Result<ActingForApp, NotForCustomer>, S::Error> {
    let (Actor::Agent(agent), Through::Key(key)) = (by.actor(), by.through()) else {
        return Ok(Err(KeyRefused::Unknown.into()));
    };
    let row = storage
        .customer_row(by.organization(), key, app, customer)
        .await?;
    Ok(judge_customer(row).map(|()| ActingForApp {
        app,
        owner: by.organization(),
        customer,
        agent,
        key,
        role: by.role(),
    }))
}

fn judge_customer(row: CustomerRow) -> Result<(), NotForCustomer> {
    if !row.names_app {
        return Err(NotForCustomer::NotOfApp);
    }
    let made = row.opening.filter(|opening| opening.made_for_app);
    let opening = made.ok_or(NotForCustomer::NoCustomer)?;
    if opening.app_disabled_at.is_some() {
        return Err(NotForCustomer::AppOff);
    }
    Ok(())
}

impl Rules {
    /// How the people of a new customer sign in until its owner says otherwise: with a passkey or a code by mail,
    /// and no second step. They are lighter than an organization's usual ones, and open nothing elsewhere.
    pub fn of_new_customer() -> Self {
        Self {
            methods: BTreeSet::from([Method::Passkey, Method::EmailCode]),
            second_step: false,
            ..Self::default()
        }
    }
}

/// An organization to make for an app, with a link for its first owner.
#[derive(Clone)]
pub struct NewCustomer {
    /// Made by whoever calls, because the letter names it.
    pub id: OrganizationId,
    pub app: AppId,
    pub title: String,
    pub owner: String,
    /// The owner's address as the letters of this app to it are counted: a mark that only this server can make.
    /// None for the organization that people sign up into, which no key makes and which is not counted.
    pub owner_mark: Option<[u8; 32]>,
    pub link: NewLink,
    /// The app's own id for it, one for each customer of the app.
    pub their_id: Option<String>,
    /// Whoever knows that another customer had that id says which, or nothing is made. An agent need not: it waits
    /// for a person.
    pub had_by: Option<OrganizationId>,
}

/// Whether an app's own key makes customers of it without asking anybody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerMaking {
    pub app: Mention<AppId>,
    pub on: bool,
}

/// The customer that the app called by an id before. What it is called is asked each time that it is shown, and
/// written down nowhere with the event: what somebody had removed is not kept under another name.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HadBy {
    pub customer: OrganizationId,
    /// What it was called when its yes was told (ADR 0002), and not what it calls itself now. None as it is
    /// written down, once it is removed for good, and when nothing here says it any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// It is removed for good.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

impl HadBy {
    #[must_use]
    pub const fn new(customer: OrganizationId) -> Self {
        Self {
            customer,
            title: None,
            gone: false,
        }
    }
}

/// What was read to show it is no part of what happened, or of what was asked for.
impl PartialEq for HadBy {
    fn eq(&self, other: &Self) -> bool {
        self.customer == other.customer
    }
}

impl Eq for HadBy {}

/// A customer as whoever manages the app reads it. Nothing of its people is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Customer {
    pub organization: Mention<OrganizationId>,
    pub their_id: Option<String>,
    pub since: OffsetDateTime,
}

/// Somebody who signs up to an app.
#[derive(Clone)]
pub struct SignsUp<'a> {
    pub app: AppId,
    pub to: SignsUpTo,
    pub name: String,
    pub parts: NameParts,
    pub who: WhoSignsUp<'a>,
    /// What they agree to by it, where the app has terms. It is written down with the sign-up.
    pub agreed: Option<Agreed>,
}

/// Where the app's terms and privacy notice stood on the page on which somebody pressed the button to sign up. What
/// stood at those addresses that day is not known here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agreed {
    pub terms: String,
    pub privacy: Option<String>,
}

impl Agreed {
    /// What a page with this look asks them to agree to. Nothing without terms.
    #[must_use]
    pub fn to(look: &Look) -> Option<Self> {
        let terms = look.terms_address.clone()?;
        let privacy = look.privacy_address.clone();
        Some(Self { terms, privacy })
    }
}

/// Where whoever signs up belongs from then on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignsUpTo {
    /// The one that the app takes people into, which was made for it and has kept it open. They are a plain member
    /// there, or what an open invitation says.
    Customer(OrganizationId),
    /// Another customer of an app that has each make their own. Only by an invitation there that is open for the
    /// address and brings the app.
    Invited(OrganizationId),
    /// One that is made in the same step and has this title. They are its owner.
    New(String),
    /// A customer of the app that has proven the domain of their address and lets people there join (42g). They are a
    /// plain member there, or what an open invitation says, and nobody says yes first.
    ByDomain(OrganizationId),
}

impl SignsUpTo {
    /// The app that an invitation has to bring, where nothing else lets anybody in.
    pub fn brings(&self, app: AppId) -> Option<AppId> {
        matches!(self, Self::Invited(_)).then_some(app)
    }
}

#[derive(Clone)]
pub enum WhoSignsUp<'a> {
    /// Nobody whom Hallkeep knows. Without means of their own they sign in by a code to their address.
    New {
        person: PersonId,
        means: Option<NewMeans>,
        /// What shows their address, which is read from it. It is used up with this, and with nothing less.
        shown: ShownCode,
        /// The account elsewhere that signs them in from then on.
        account: Option<ByAccount<'a>>,
    },
    /// Somebody who is signed in. They are asked what is theirs as when they accept an invitation.
    Known {
        by: &'a FullySignedIn,
        /// It has to count as theirs already, and where the app names domains they have shown it in this browser
        /// a moment ago as well.
        address: &'a str,
        /// The hash of the browser's cookie.
        browser: [u8; 32],
        keeps: &'a Keeps,
        passkey: Option<&'a NewPasskey>,
    },
}

/// What signing up does to somebody who is signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToSignUp {
    pub joins: ToJoin,
    /// What an invitation says that is open there for the address, once that counts as theirs.
    pub invited: Option<InvitedThere>,
    /// Somebody there says yes before the app opens. Not for whoever is invited.
    pub waits: bool,
}

/// What came of signing up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignedUp {
    /// They belong there. Whether the app is open to them yet is for the settings of its sign-up to say.
    Joined(OrganizationId),
    /// The app takes nobody in there: nobody turned that on, it is off or gone, or the organization was not made
    /// for it or has closed it.
    NotOpen,
    /// They are signed in, and belong to the organization that the app is from, or did. That one alone opens it to
    /// them. The app knows them by one id there and as a customer, so this would give them back the account that
    /// they had, whatever an admin there has taken from them.
    GoesByOwner,
    /// No digits showed the address: they were not right yet, were used, are over, or are another browser's or
    /// another app's.
    NotShown,
    /// The address does not count as theirs.
    NotTheirAddress,
    /// The app takes addresses of some domains, and it was long ago that they showed this one. Nothing is said
    /// yet of whether it is of one.
    ShowAgain,
    /// The app takes addresses of other domains.
    WrongDomain,
    /// They would wait for a yes, and wait for as many answers as anybody can.
    WaitsForMost,
    /// They have made as many organizations of their own for this app as one person does.
    MadeMost,
    /// They belonged there and do not any more. An admin invites them, or they stay out.
    HasLeft,
    /// The account that they came with waits no more, or the organization does not take its login as it is now.
    AccountOver,
    /// The account that they came with is somebody's already, or was.
    AccountTaken,
    /// They stay out for one of the reasons for which nobody accepts an invitation. Nothing was changed.
    Not(Accepted),
}

/// A customer as the app's own key sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerSeen {
    pub id: OrganizationId,
    pub title: String,
    pub their_id: Option<String>,
}

/// Somebody who can open the app at a customer, as the app's key is told of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPerson {
    pub membership: MembershipId,
    pub name: String,
    /// What the app is told they are called by when they sign in. None until it has been.
    pub subject: Option<String>,
    /// Only one that they have shown to be theirs, by the rule by which a sign-in tells it (R43).
    pub address: Option<String>,
    /// The app's roles that they have by their own name, and through groups.
    pub roles: BTreeSet<String>,
    /// Whether some of their access is by their own name, which the key can take.
    pub by_name: bool,
    /// Whether some of it comes through a group, which only the organization changes.
    pub by_group: bool,
}

/// An invitation that waits and brings the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppInvitation {
    pub address: String,
    pub role: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPeople {
    pub people: Listed<AppPerson>,
    pub invitations: Vec<AppInvitation>,
}

/// An invitation that the app's key sends, or what gives the app to whoever belongs there already.
#[derive(Clone)]
pub struct InvitesToApp {
    pub address: String,
    /// The address as the letters of this app to it are counted, as in [`NewCustomer::owner_mark`].
    pub address_mark: [u8; 32],
    /// The app's role, by its name or id.
    pub role: Option<Ref<RoleId>>,
    /// Used only for somebody who does not belong there yet.
    pub link: NewLink,
}

/// What the store does for customers.
pub trait Customers: KeyStorage<Error: Into<Failure>> {
    fn customer_row(
        &self,
        owner: OrganizationId,
        key: KeyId,
        app: AppId,
        customer: OrganizationId,
    ) -> impl Future<Output = Result<CustomerRow, Self::Error>> + Send;

    /// Makes an organization with its roles, opens the app to it and invites its first owner, all in one step. For
    /// whoever manages the apps of the organization that the app belongs to. It opens an app of theirs to people
    /// outside, as an offer does, so an agent waits for a person's word, whatever its key may do. One that is handed
    /// the link could be that owner, and a key for named apps is refused that. Says which organization it is: with
    /// the same `once` again, the one that was made then.
    fn make_customer(
        &self,
        by: &Acting,
        new: &NewCustomer,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<OrganizationId>, Self::Error>> + Send;

    /// The organizations that were made for an app of this one and keep it open, or the one that it calls
    /// `their_id`.
    fn customers(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        their_id: Option<&str>,
        page: Page<OrganizationId>,
    ) -> impl Future<Output = Result<Listed<Customer>, Self::Error>> + Send;

    fn customer(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        id: OrganizationId,
    ) -> impl Future<Output = Result<Customer, Self::Error>> + Send;

    /// The app that the caller's organization was made for, as a customer, and whose it is.
    fn whose_customer(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<Option<InvitedTo>, Self::Error>> + Send;

    /// The app that the organization is a customer of: it was made for that one, and has it open still.
    fn app_of_customer(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<Option<AppId>, Self::Error>> + Send;

    /// Whether the app's own key makes customers of it without asking anybody. For whoever may read in the
    /// organization that the app belongs to.
    fn customer_making(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<CustomerMaking, Self::Error>> + Send;

    /// Lets it, which a person does who signed in just now, or an agent once such a person says yes. Stopping it
    /// is for whoever manages the app, agents too, and changes nothing at the customers that are there.
    fn set_customer_making(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        on: bool,
    ) -> impl Future<Output = Result<CustomerMaking, Self::Error>> + Send;

    /// Writes down the app's own id for a customer of it, or none. `in_place_of` is the one that it has now, and
    /// none when it has none: otherwise nothing is changed. Of one that another customer had, a person says which
    /// it was with `had_by`, and an agent waits for a person.
    fn set_their_id(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        id: OrganizationId,
        their_id: Option<&str>,
        in_place_of: Option<&str>,
        had_by: Option<OrganizationId>,
    ) -> impl Future<Output = Result<Customer, Self::Error>> + Send;

    /// The app that this names, when this key of the organization is one for named apps and names it.
    fn app_the_key_names(
        &self,
        owner: OrganizationId,
        key: KeyId,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<Option<AppId>, Self::Error>> + Send;

    /// The customer as the app's key sees it.
    fn seen_by_app(
        &self,
        by: &ActingForApp,
    ) -> impl Future<Output = Result<CustomerSeen, Self::Error>> + Send;

    /// Who can open the app there, and the invitations that wait and bring it.
    fn people_of_app(
        &self,
        by: &ActingForApp,
        page: Page<MembershipId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<AppPeople, Self::Error>> + Send;

    /// Invites an address as a plain member who has the app. Whoever belongs there with it already has the app from
    /// then on, and the answer is the same. Refused for an address that somebody left with, and for whoever had the
    /// app taken from them by the organization.
    fn invite_to_app(
        &self,
        by: &ActingForApp,
        new: &InvitesToApp,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<AppInvitation, Self::Error>> + Send;

    /// Gives the app to a member by their own name, with this role and no other by their name.
    fn give_app(
        &self,
        by: &ActingForApp,
        to: MembershipId,
        role: Option<&Ref<RoleId>>,
    ) -> impl Future<Output = Result<AppPerson, Self::Error>> + Send;

    /// Takes what a member has of the app by their own name, and ends the sign-ins that rest on it.
    fn take_app(
        &self,
        by: &ActingForApp,
        from: MembershipId,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// What somebody who is signed in is asked before they sign up, or why they cannot. Nothing is changed.
    fn asked_at_sign_up(
        &self,
        by: &FullySignedIn,
        app: AppId,
        to: &SignsUpTo,
        address: &str,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Result<ToSignUp, SignedUp>, Self::Error>> + Send;

    /// Has somebody belong to a customer and gives them access to the app, all in one step.
    fn sign_up(
        &self,
        new: &SignsUp<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<SignedUp, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_acts_only_at_a_customer_made_for_its_app() {
        let now = OffsetDateTime::now_utc();
        let good = CustomerRow {
            names_app: true,
            opening: Some(CustomerOpening {
                made_for_app: true,
                app_disabled_at: None,
            }),
        };
        let opened = |made_for_app, app_disabled_at| CustomerRow {
            opening: Some(CustomerOpening {
                made_for_app,
                app_disabled_at,
            }),
            ..good
        };
        let nowhere = CustomerRow {
            opening: None,
            ..good
        };
        let not_named = |row| CustomerRow {
            names_app: false,
            ..row
        };
        for (row, answer) in [
            (good, Ok(())),
            (nowhere, Err(NotForCustomer::NoCustomer)),
            (opened(false, None), Err(NotForCustomer::NoCustomer)),
            // Whoever may not know of an organization is not told that the app is off there either.
            (opened(false, Some(now)), Err(NotForCustomer::NoCustomer)),
            (opened(true, Some(now)), Err(NotForCustomer::AppOff)),
            // The key is looked at first, and says nothing of the organization.
            (not_named(good), Err(NotForCustomer::NotOfApp)),
            (not_named(nowhere), Err(NotForCustomer::NotOfApp)),
            (
                not_named(opened(false, None)),
                Err(NotForCustomer::NotOfApp),
            ),
        ] {
            assert_eq!(judge_customer(row), answer, "{row:?}");
        }
    }

    /// This is what the owner decided (ticket 40, choice 5). More of it is theirs to decide.
    #[test]
    fn an_app_does_no_more_at_a_customer_than_this() {
        let may = |role: Role| ForCustomer::ALL.map(|what| role.may(what.needs()));
        assert_eq!(may(Role::Owner), [true; 4]);
        assert_eq!(may(Role::Admin), [true; 4]);
        assert_eq!(may(Role::Auditor), [true, true, false, false]);
        assert_eq!(may(Role::Member), [false; 4]);
    }

    #[test]
    fn each_refusal_has_a_code_that_stays() {
        let all = [
            NotForCustomer::Key(KeyRefused::Unknown),
            NotForCustomer::NotOfApp,
            NotForCustomer::NoCustomer,
            NotForCustomer::AppOff,
        ];
        assert_eq!(
            all.map(NotForCustomer::code),
            [
                "key_unknown",
                "key_not_of_app",
                "customer_not_found",
                "customer_app_off"
            ]
        );
    }
}
