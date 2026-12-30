//! Open sign-up: an app that takes in people whom nobody invited (ticket 41, refusal R57).
//!
//! It is off until somebody who manages the app turns it on, and then everybody who comes goes into one
//! organization that is made for them. They show an address first, by six digits that come back in the browser
//! that asked for them. Until then nobody is told anything about the address, whoever has it.
//!
//! Whoever turns it on can say of which domains the addresses have to be, and that somebody there says yes before
//! the app opens ([`SignUpRules`]). Or each of them makes an organization of their own and is its owner.

use std::collections::BTreeSet;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::title::TITLE_LENGTH;
use crate::{
    Acting, AppId, Change, FullySignedIn, Look, MeansVersion, Mention, NewCustomer, OrganizationId,
    PersonId, Ref, Role, RoleId, SIGN_UP_DOMAINS, SIGN_UP_OWN, SIGN_UP_WAITS, SignsUpTo, Storage,
    title,
};

/// So many domains an app can name.
pub const MOST_SIGN_UP_DOMAINS: usize = 100;

/// So many organizations one person makes for one app by signing up to it.
pub const MOST_OWN_CUSTOMERS: i64 = 10;

/// So many letters all organizations of one app that were made by signing up have sent in a day, through the mail
/// server of whoever runs Hallkeep. Nobody has looked at any of them, so each has a share of it, and those that have
/// sent few get theirs also when all together have used it up, until there are half as many more.
pub const LETTERS_OF_OWN_CUSTOMERS: u32 = 1000;
/// Of those one organization has so many.
pub const LETTERS_OF_ONE_OWN_CUSTOMER: i64 = 125;
/// So many are few.
pub const FEW_LETTERS_OF_OWN_CUSTOMER: i64 = 20;

/// Whom an app takes that people can sign up to, and how. An invitation that is open there goes before both.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignUpRules {
    /// What stands after the @ of an address, in small letters. Each is meant exactly, and nothing below it. None
    /// means every one.
    pub domains: BTreeSet<String>,
    /// They belong there, and the app opens to them once somebody who may give access there does.
    pub waits: bool,
    /// Each makes an organization of their own, which the app is opened to, and is its owner. Nobody is there then
    /// who could say yes, so `waits` holds only once this does not any more: see [`Self::waits_for_a_yes`].
    pub own: bool,
}

/// So many roles of an app are named where somebody reads what whoever signs up can give themselves.
pub const MOST_ROLES_TOLD: usize = 10;

/// The roles that an app has. Whoever makes an organization of their own by signing up to it owns that one, and can
/// give themselves each of them there, also one that is meant for the people of whoever made the app.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolesToTake {
    /// The first that were added.
    pub first: Vec<Mention<RoleId>>,
    pub more: usize,
}

impl RolesToTake {
    /// The same of all that an app has, in this order.
    pub fn of(mut all: Vec<Mention<RoleId>>) -> Self {
        let more = all.len().saturating_sub(MOST_ROLES_TOLD);
        all.truncate(MOST_ROLES_TOLD);
        Self { first: all, more }
    }

    /// What people read of them.
    pub fn told(&self) -> RolesTold {
        RolesTold {
            titles: self.first.iter().map(|role| role.title.clone()).collect(),
            more: self.more,
        }
    }
}

/// The titles of the first of them, and how many more there are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolesTold {
    pub titles: Vec<String>,
    pub more: usize,
}

/// Why sign-up is not set as it was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignUpFailure {
    /// Each would make an organization of their own, and nobody has said that the app keeps its customers apart. The
    /// app knows a person by the same id in all of them. So one that does not look at the organization gives
    /// whoever was ended at one customer back what they had, once they have made another. With the
    /// roles that there are for the taking.
    HasToKeepApart(Box<(Mention<AppId>, RolesToTake)>),
    /// Each does so already, and now somebody says that the app does not keep its customers apart. It goes on until it
    /// is turned off, so they are not told that all is well.
    DoesNotKeepApart,
    /// Each would make an organization of their own and wait there for a yes, which nobody but they could give.
    NobodySaysYes,
    /// The organization that the app belongs to was made by somebody who signed up, or by such an organization. Whoever
    /// signs up to its apps goes into one organization.
    MadeBySigningUp,
}

impl SignUpRules {
    pub fn takes(&self, address: &str) -> bool {
        let domain = address.rsplit_once('@').map(|(_, domain)| domain);
        let is_named = |domain: &str| self.domains.contains(&domain.to_ascii_lowercase());
        self.domains.is_empty() || domain.is_some_and(is_named)
    }

    /// Whether whoever signs up waits, as it holds now.
    pub fn waits_for_a_yes(&self) -> bool {
        self.waits && !self.own
    }

    /// The domains as the log has them, with a space between two.
    fn named(&self) -> String {
        let all: Vec<_> = self.domains.iter().map(String::as_str).collect();
        all.join(" ")
    }

    /// What is another one afterwards. Where each begins to make their own, or does no more, it says of the waiting what
    /// that does to it.
    pub fn changes(&self, to: &Self) -> Vec<Change> {
        let change = |field: &str, from: String, to: String| Change {
            field: field.to_owned(),
            from,
            to,
        };
        let waits = |rules: &Self| match self.own == to.own {
            true => rules.waits.to_string(),
            false => rules.waits_for_a_yes().to_string(),
        };
        let mut changes = vec![
            change(SIGN_UP_DOMAINS, self.named(), to.named()),
            change(SIGN_UP_WAITS, waits(self), waits(to)),
            change(SIGN_UP_OWN, self.own.to_string(), to.own.to_string()),
        ];
        changes.retain(|one| one.from != one.to);
        changes
    }
}

/// What is said of them. What is not stays as it is, also from before it was turned off.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignUpRulesChange {
    pub domains: Option<BTreeSet<String>>,
    pub waits: Option<bool>,
    pub own: Option<bool>,
    /// The word of whoever sets it that the app keeps its customers apart, by the organization that it is told with
    /// each person. It is needed each time that `own` begins to hold.
    pub keeps_apart: Option<bool>,
    /// Of the app, as whoever says this has read it. With another one nothing is changed.
    pub version: Option<i64>,
}

impl SignUpRulesChange {
    /// What comes of these with it.
    pub fn rules(&self, was: &SignUpRules) -> SignUpRules {
        let domains = self.domains.as_ref().unwrap_or(&was.domains);
        SignUpRules {
            domains: domains.clone(),
            waits: self.waits.unwrap_or(was.waits),
            own: self.own.unwrap_or(was.own),
        }
    }

    /// Whether each makes an organization of their own by it, and nobody has said that the app keeps its customers
    /// apart. A file can set that while nobody can sign up, and says it then already: it goes on for whoever turns it on.
    pub fn lacks_word(&self, was: &SignUpRules, was_on: bool, is_on: bool) -> bool {
        let holds_already = was.own && (was_on || !is_on);
        self.rules(was).own && !holds_already && self.keeps_apart != Some(true)
    }

    /// What holds from then on, of an app that is set like this.
    pub fn of(&self, set: &SignUpSet) -> Result<SignUpRules, SignUpFailure> {
        let rules = self.rules(&set.rules);
        if rules.own && self.waits == Some(true) {
            return Err(SignUpFailure::NobodySaysYes);
        }
        if self.lacks_word(&set.rules, set.on_since.is_some(), true) {
            let of = (set.app.clone(), set.roles.clone());
            return Err(SignUpFailure::HasToKeepApart(Box::new(of)));
        }
        if rules.own && self.keeps_apart == Some(false) {
            return Err(SignUpFailure::DoesNotKeepApart);
        }
        Ok(rules)
    }
}

/// An app that takes people in, as whoever is not signed in may know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakesPeople {
    pub app: Mention<AppId>,
    /// What the organization is called that the app belongs to. It sees who uses the app.
    pub owner_title: String,
    /// Where they belong from then on.
    pub into: GoesInto,
    /// Only addresses of some domains can sign up. Which is told to nobody here: they are the companies that use
    /// the app.
    pub is_for_some: bool,
    /// See [`SignUpRules::waits`].
    pub waits: bool,
    /// How the app looks: its links are on every page of signing up, and what they agree to is taken from it.
    /// Whoever draws a page asks for it, as for every page of the way in, and whatever else reads this leaves it
    /// empty.
    pub look: Look,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoesInto {
    /// The one that the app takes everybody into.
    OneForAll { id: OrganizationId, title: String },
    /// Another customer of an app that has each make their own. An invitation there is open for their address.
    Invited { id: OrganizationId, title: String },
    /// One that they make, as its owner.
    TheirOwn,
    /// A customer of the app that lets them in by the domain of their address, in place of the one for all (42g).
    ByDomain { id: OrganizationId, title: String },
}

impl GoesInto {
    /// The organization, where there is one already.
    pub fn there(&self) -> Option<(OrganizationId, &str)> {
        match self {
            Self::OneForAll { id, title }
            | Self::Invited { id, title }
            | Self::ByDomain { id, title } => Some((*id, title)),
            Self::TheirOwn => None,
        }
    }

    /// The same for the change that signs them up. The title is for one that they make.
    pub fn with(&self, title: &str) -> SignsUpTo {
        match self {
            Self::OneForAll { id, .. } => SignsUpTo::Customer(*id),
            Self::Invited { id, .. } => SignsUpTo::Invited(*id),
            Self::ByDomain { id, .. } => SignsUpTo::ByDomain(*id),
            Self::TheirOwn => SignsUpTo::New(title.to_owned()),
        }
    }
}

/// What whoever signs up has said of where they go, to an app that has each make their own. For any other it says
/// nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WantsInto {
    /// Nothing yet, so whoever is invited is asked.
    Unsaid,
    TheirOwn,
    /// The customer that has this id, where an invitation is open to them, or that lets them in by the domain of
    /// their address.
    Invited(OrganizationId),
}

/// Whether people can sign up to an app, as whoever looks after it reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignUpSet {
    pub app: Mention<AppId>,
    /// Since when it is on. None while it is off.
    pub on_since: Option<OffsetDateTime>,
    /// The organization that was made for them, which stays when it is turned off and while each makes their own.
    pub into: Option<Mention<OrganizationId>>,
    /// These stay as well.
    pub rules: SignUpRules,
    /// Those of the app.
    pub roles: RolesToTake,
    /// How many have signed up there and wait for a yes, also when nobody new does.
    pub waiting: u64,
    /// The app's, which goes up with each change of this as well.
    pub version: i64,
}

/// As much of it as a file can say, so nothing that changes by itself when somebody signs up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignUpThere {
    pub is_on: bool,
    /// Whether there is an organization that everybody goes into. No file makes one.
    pub has_organization: bool,
    pub rules: SignUpRules,
}

/// What the organization is called that is made for whoever signs up to an app.
pub fn customers_of(app_title: &str) -> String {
    let all = format!("Customers of {app_title}");
    let short: String = all.chars().take(TITLE_LENGTH).collect();
    title(&short).unwrap_or(short)
}

/// Digits that came back, by the browser that they were typed in. Whatever takes one looks it up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShownCode {
    pub id: Uuid,
    /// The hash of the browser's cookie.
    pub browser: [u8; 32],
}

/// Whom right digits bring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameTo {
    /// Nobody whom Hallkeep knows. The digits are kept until they have said what they are called, and can be typed
    /// again until then: only the first time says that a letter was answered.
    SignUp { is_first: bool },
    /// Somebody who signs in here already. The digits are used up, and sign them in as a code does.
    SignIn(PersonId, MeansVersion),
}

/// What whoever has shown an address is told before they press the last button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MaySignUp {
    /// As a plain member, or as an invitation there says that is open for the address.
    Yes {
        /// The one that they have shown.
        address: String,
        takes: Box<TakesPeople>,
        invited: Option<InvitedThere>,
        /// Somebody there says yes before the app opens. Not for whoever is invited.
        waits: bool,
        /// The customers of the app that let them in by the domain of their address, in place of `takes`. None for
        /// whoever is invited.
        by_domain: Vec<ByDomain>,
    },
    /// Of an app where each makes their own: they are invited to others already, and say first which it is to be,
    /// or that they make their own.
    Choose {
        /// The one that they have shown.
        address: String,
        takes: Box<TakesPeople>,
        offered: Offered,
        /// Those that let them in by the domain of their address as well, and have not invited them.
        by_domain: Vec<ByDomain>,
    },
    /// The app takes nobody any more.
    NotOpen,
    /// It takes addresses of other domains.
    WrongDomain,
    /// Somebody belonged there with the address, or has shown since that it is theirs.
    NotWithThis,
    /// Those digits are over, were used, or are another browser's.
    Over,
}

/// A customer of the app that has proven the domain of an address, and lets people there join (42g).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByDomain {
    pub organization: OrganizationId,
    pub title: String,
}

/// Where somebody who is signed in would join by the domain of an address of theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JoinsByDomain {
    Nowhere,
    /// Somewhere, once they have shown the address again. Which organizations is not said before.
    ShowAgain,
    To(Vec<ByDomain>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitedThere {
    pub role: Role,
    /// As whoever invited them wrote it.
    pub name: Option<String>,
    pub by: WhoInvited,
}

/// Who invited somebody, as far as the letter says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhoInvited {
    /// What they are called there.
    Person(String),
    /// The server of the app, by its key.
    App,
    Unsaid,
}

/// The customers of an app where an invitation is open to somebody. Anybody can make one, call it what they like and
/// invite whom they like, so none of them goes before another, or before one of their own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    /// The oldest first, so that no newer one takes its place.
    pub all: Vec<InvitedInto>,
    /// There are more than are told of here.
    pub are_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitedInto {
    pub id: OrganizationId,
    pub title: String,
    pub there: InvitedThere,
}

impl Offered {
    /// The one that they have chosen, while it is open.
    pub fn chosen(&self, wants: WantsInto) -> Option<&InvitedInto> {
        self.all
            .iter()
            .find(|one| wants == WantsInto::Invited(one.id))
    }
}

impl InvitedInto {
    pub fn into(&self) -> GoesInto {
        GoesInto::Invited {
            id: self.id,
            title: self.title.clone(),
        }
    }
}

/// What stands between somebody who is known and signing up to an app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsWhoTheyAre {
    MaySignUp,
    /// See [`crate::SignedUp::GoesByOwner`].
    GoesByOwner,
    /// They belong there already.
    BelongsThere,
    /// They did, and an admin there invites them, or they stay out.
    WasThere,
}

/// What the store does for sign-up. That somebody belongs to an organization in the end is
/// [`Customers::sign_up`](crate::Customers::sign_up).
pub trait SignUps: Storage {
    /// None for an app that takes nobody, whether there is such an app or not.
    fn takes_people(
        &self,
        app: AppId,
    ) -> impl Future<Output = Result<Option<TakesPeople>, Self::Error>> + Send;

    /// Whether somebody can sign up to an app as who they are, where people come into this organization. To be
    /// asked only for a session with a sign-in of its own
    /// ([`Session::has_own_sign_in`](crate::Session::has_own_sign_in)). None for `into` where they make their own.
    fn as_who_they_are(
        &self,
        person: PersonId,
        app: AppId,
        into: Option<OrganizationId>,
    ) -> impl Future<Output = Result<AsWhoTheyAre, Self::Error>> + Send;

    /// Where each makes their own: the customers of the app that an open invitation brings them into, by an address
    /// that counts as theirs.
    fn invited_elsewhere(
        &self,
        by: &FullySignedIn,
        app: AppId,
        address: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Offered, Self::Error>> + Send;

    /// To be called once the digits were right, and only then. None when the code does not count any more.
    fn code_to_sign_up_was_right(
        &self,
        code: ShownCode,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<CameTo>, Self::Error>> + Send;

    /// Nothing is changed.
    fn may_sign_up(
        &self,
        code: ShownCode,
        wants: WantsInto,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<MaySignUp, Self::Error>> + Send;

    /// Which customers of the app would let this person in by the domain of an address that counts as theirs.
    /// Those that they belong to, or did, are not among them.
    fn joins_by_domain(
        &self,
        person: PersonId,
        app: AppId,
        address: &str,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<JoinsByDomain, Self::Error>> + Send;

    fn sign_up_set(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<SignUpSet, Self::Error>> + Send;

    /// Lets people sign up, or changes whom it lets while it is on. The first time that takes an organization to make,
    /// whose first owner is invited: None for `new` says that there is none, which is refused when it is needed. An
    /// agent waits for a person's word, whatever its organization lets agents do, unless fewer get in by it than
    /// before.
    fn let_people_sign_up(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        new: Option<&NewCustomer>,
        rules: &SignUpRulesChange,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<SignUpSet>, Self::Error>> + Send;

    /// Nobody new gets in from then on. Whoever is in stays.
    fn let_nobody_sign_up(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<SignUpSet, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(domains: &[&str], waits: bool) -> SignUpRules {
        SignUpRules {
            domains: domains.iter().map(|one| (*one).to_owned()).collect(),
            waits,
            own: false,
        }
    }

    fn own(rules: SignUpRules) -> SignUpRules {
        SignUpRules { own: true, ..rules }
    }

    fn wiki() -> Mention<AppId> {
        Mention {
            id: AppId::new(),
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        }
    }

    /// Each time that it begins to hold somebody says that the app keeps its customers apart, and not by what was
    /// said before it was turned off.
    #[test]
    fn nobody_makes_a_customer_of_their_own_of_an_app_that_mixes_them_up() {
        use SignUpFailure::{DoesNotKeepApart, NobodySaysYes};
        let roles = RolesToTake {
            first: Vec::new(),
            more: 3,
        };
        let app = wiki();
        let needs_it = || {
            let of = (app.clone(), roles.clone());
            Err(SignUpFailure::HasToKeepApart(Box::new(of)))
        };
        let (yes, no) = (Some(true), Some(false));
        let one = || rules(&["a.example"], false);
        let said = |own, keeps_apart| SignUpRulesChange {
            own,
            keeps_apart,
            ..SignUpRulesChange::default()
        };
        for (is_on, is, change, comes) in [
            (false, one(), said(yes, None), needs_it()),
            (true, one(), said(yes, None), needs_it()),
            (false, one(), said(yes, yes), Ok(own(one()))),
            (true, one(), said(yes, yes), Ok(own(one()))),
            (true, own(one()), said(None, None), Ok(own(one()))),
            (true, own(one()), said(yes, None), Ok(own(one()))),
            (false, own(one()), said(None, None), needs_it()),
            (false, own(one()), said(None, yes), Ok(own(one()))),
            (true, own(one()), said(no, None), Ok(one())),
            // Whoever says that it does not is told how it is turned off, and turns it off with that or without.
            (false, one(), said(yes, no), needs_it()),
            (false, own(one()), said(None, no), needs_it()),
            (true, own(one()), said(None, no), Err(DoesNotKeepApart)),
            (true, own(one()), said(yes, no), Err(DoesNotKeepApart)),
            (true, own(one()), said(None, yes), Ok(own(one()))),
            (true, own(one()), said(no, no), Ok(one())),
            (true, one(), said(None, no), Ok(one())),
            (
                true,
                rules(&[], true),
                said(yes, yes),
                Ok(own(rules(&[], true))),
            ),
            (
                true,
                own(rules(&[], true)),
                said(no, None),
                Ok(rules(&[], true)),
            ),
            (true, one(), said(None, yes), Ok(one())),
        ] {
            let set = SignUpSet {
                app: app.clone(),
                roles: roles.clone(),
                on_since: is_on.then_some(OffsetDateTime::UNIX_EPOCH),
                into: None,
                rules: is,
                waiting: 0,
                version: 1,
            };
            assert_eq!(change.of(&set), comes, "{set:?} {change:?}");
        }
        let waits = SignUpRulesChange {
            waits: Some(true),
            ..SignUpRulesChange::default()
        };
        let set = SignUpSet {
            app: app.clone(),
            roles: roles.clone(),
            on_since: Some(OffsetDateTime::UNIX_EPOCH),
            into: None,
            rules: own(one()),
            waiting: 0,
            version: 1,
        };
        assert_eq!(waits.of(&set), Err(NobodySaysYes));

        // What was set of the waiting before is not lost, and each time it is said what holds from then on.
        let (one, each) = (rules(&[], true), own(rules(&[], true)));
        assert!(one.waits_for_a_yes() && !each.waits_for_a_yes());
        let said = |from: &SignUpRules, to: &SignUpRules| {
            let changes = from.changes(to).into_iter();
            changes
                .map(|one| (one.field, one.from, one.to))
                .collect::<Vec<_>>()
        };
        let change = |field: &str, from: bool| {
            let to = !from;
            (field.to_owned(), from.to_string(), to.to_string())
        };
        let on = [change(SIGN_UP_WAITS, true), change(SIGN_UP_OWN, false)];
        assert_eq!(said(&one, &each), on);
        let back = [change(SIGN_UP_WAITS, false), change(SIGN_UP_OWN, true)];
        assert_eq!(said(&each, &one), back);
        let not_waiting = own(rules(&[], false));
        assert_eq!(said(&each, &not_waiting), [change(SIGN_UP_WAITS, true)]);
    }

    #[test]
    fn a_domain_is_meant_exactly() {
        let some = rules(&["northwind.example"], false);
        for (address, is_taken) in [
            ("robin@northwind.example", true),
            ("robin@NorthWind.Example", true),
            ("\"a@b\"@northwind.example", true),
            ("robin@mail.northwind.example", false),
            ("robin@northwind.example.com", false),
            ("robin@notnorthwind.example", false),
            ("northwind.example@example.com", false),
            ("northwind.example", false),
            ("", false),
        ] {
            assert_eq!(some.takes(address), is_taken, "{address}");
        }
        assert!(rules(&[], false).takes("robin@example.com"));
    }

    /// The last domain that is taken off opens it to all, and one that lets in more is enough beside one that does
    /// not.
    #[test]
    fn whatever_lets_in_more_waits_for_a_person() {
        const A: &str = "a.example";
        const B: &str = "b.example";
        for (from, to, is_more) in [
            (rules(&[], false), rules(&[A], false), false),
            (rules(&[], false), rules(&[], true), false),
            (rules(&[A, B], false), rules(&[A], false), false),
            (rules(&[A, B], false), rules(&[A], true), false),
            (rules(&[A], false), rules(&[], false), true),
            (rules(&[A], false), rules(&[A, B], false), true),
            (rules(&[A], false), rules(&[B], false), true),
            (rules(&[A], true), rules(&[A], false), true),
            (rules(&[A], false), rules(&[], true), true),
            (rules(&[], true), rules(&[A], false), true),
            // An owner may more than a member. The other way round they come into one that others are in.
            (rules(&[A], false), own(rules(&[A], false)), true),
            (own(rules(&[A], false)), rules(&[A], false), true),
            (own(rules(&[], false)), own(rules(&[A], false)), false),
        ] {
            let app = wiki();
            let changes = from.changes(&to);
            assert!(!changes.is_empty());
            let event = crate::Event::SignUpChanged { app, changes };
            let risk = is_more.then_some(crate::Risk::OpensToOthers);
            assert_eq!(event.risk(), risk, "{from:?} to {to:?}");
            assert_eq!(event.always_waits(), is_more, "{from:?} to {to:?}");
        }
        assert!(rules(&[A], true).changes(&rules(&[A], true)).is_empty());
    }

    #[test]
    fn what_is_made_for_them_is_called_after_the_app_and_never_too_long() {
        assert_eq!(customers_of("Notes"), "Customers of Notes");
        let long = customers_of(&"n".repeat(200));
        assert_eq!(long.chars().count(), 200);
        assert!(title(&long).is_ok());
    }
}
