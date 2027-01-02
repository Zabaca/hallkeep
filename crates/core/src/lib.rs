//! What Hallkeep knows and the rules it holds to: the types for people, organizations, apps and
//! sessions, the one decision on whether someone gets in, the audit events, and the traits the
//! other crates reach storage through. It depends on no other crate of ours, and it does no input
//! or output, so every rule here can be tested without a database.
//!
//! # Letting someone in
//!
//! There are six doors, and each gives back a value that nothing else can make:
//!
//! | Who | Asks | Gets |
//! |---|---|---|
//! | a person, to open an app | [`decide_access`] | [`Granted`] |
//! | what an app was given earlier: a code, a token | [`decide_again`] | [`Granted`] |
//! | someone each of whose requests is seen, at a front check | [`decide_while_there`] | [`StillThere`], with a [`Granted`] |
//! | a person, to act in an organization | [`decide_inside`] | [`Acting`] |
//! | an agent, with its key | [`decide_key`] | [`Acting`] |
//! | a person, to change how they sign in | [`decide_fully_signed_in`] | [`FullySignedIn`] |
//!
//! [`decide_trying`] is no door. It tells someone who looks after an app what the first would say to
//! them, and the [`SignInTells`] in it open nothing.
//!
//! **Where the rows come from.** Each takes an id, or the hash of a key, and never rows. It asks
//! [`AccessStorage`] or [`KeyStorage`] for everything there is to judge, all of it from one moment,
//! each time it is called. So a caller cannot hand in something it read earlier, and cannot leave a check
//! out: it has no part in the judging but to be told the answer. The storage judges nothing either.
//! It hands over what it found, the ended and the disabled included, and a field it does not fill
//! in does not compile.
//!
//! **What an answer is worth.** Only `core` can make a [`Granted`] or, for a person, an
//! [`Acting`]. Whatever makes something that an app accepts (a code, a token, a SAML response, a
//! front check's yes) takes the `Granted` by value and asks for nothing less. It cannot be copied or
//! stored, so the next code exchange or refresh has to ask again, which is how someone who was
//! offboarded in between is turned away.
//!
//! The one way round this is another implementation of those two traits, which could invent rows. A
//! test in the `hallkeep` crate allows them in `store` only.
//!
//! ```
//! # use hallkeep_core::*;
//! # use time::OffsetDateTime;
//! # fn code_for(_: Granted) {}
//! async fn authorize<S: AccessStorage>(
//!     store: &S,
//!     app: AppId,
//!     session: &Session,
//!     now: OffsetDateTime,
//! ) -> Result<(), S::Error> {
//!     match decide_access(store, session.person, app, None, session.id, now).await? {
//!         Decision::Granted(granted) => code_for(granted),
//!         Decision::Choose(_) => { /* ask, and call this again with the one they chose */ }
//!         Decision::Refused(_) => { /* say why, and write it in the audit log */ }
//!     }
//!     Ok(())
//! }
//! ```
//!
//! Nothing outside `core` can make one:
//!
//! ```compile_fail,E0451
//! # use hallkeep_core::*;
//! fn let_in(app: Mention<AppId>, person: PersonId, session: SessionId, place: Place) -> Granted {
//!     Granted {
//!         app,
//!         app_owner: place.organization,
//!         person,
//!         session: Some(session),
//!         place,
//!         roles: Default::default(),
//!         auth_time: time::OffsetDateTime::now_utc(),
//!         groups: Default::default(),
//!         proofs: Vec::new(),
//!     }
//! }
//! ```
//!
//! nor use one twice:
//!
//! ```compile_fail,E0382
//! # use hallkeep_core::*;
//! # fn code_for(_: Granted) {}
//! fn twice(granted: Granted) {
//!     code_for(granted);
//!     code_for(granted);
//! }
//! ```
//!
//! # Storage
//!
//! What a crate needs of the database is a trait here that extends [`Storage`], and `store`
//! implements it. The trait comes with the first crate that calls it.
//!
//! What a ticket of stage 2 adds goes into its own module, all of which is re-exported, so that
//! this file is not changed for it.

mod access;
mod address;
mod agent_sign_in;
mod approvals;
mod asking;
mod audit;
mod customer_logins;
mod customers;
mod departure;
mod domains;
mod explain;
mod explain_saml;
mod front_check;
mod id;
mod invitations;
mod jobs;
mod json;
mod leave_dates;
mod look;
mod looks_like;
mod mail;
mod manage;
pub mod marks;
mod means;
mod move_held;
mod move_list;
mod moving;
mod not_come;
mod oidc;
mod organization;
mod outside_login;
mod outside_logins;
mod outside_new;
mod outside_people;
mod outside_saml;
mod plans;
mod printed;
pub mod provisioning;
mod record;
mod restored;
mod roles;
mod rules;
pub(crate) mod saml;
mod saml_keys;
mod saml_setup;
mod session;
mod sign_ups;
mod signin;
mod title;
mod tokens;
mod touches;
mod tries;
mod waiting;

pub use access::{
    AccessRows, AccessStorage, AppRow, AppSessionRows, Choice, Decision, FullySignedIn, Granted,
    MembershipRow, Missing, OrganizationRow, Place, Reason, Refused, SignInTells, StillThere,
    ThereRows, Tried, TriedThrough, decide_access, decide_again, decide_fully_signed_in,
    decide_inside, decide_inside_each, decide_trying, decide_while_there, judge_opening,
};
pub use audit::{
    AccountDid, Actor, Answered, Change, CodesGone, DateBefore, EmailTold, Entry, EntryActor,
    EntryFilter, Event, Gravest, Named, NotKept, RequestFault, SaidNotTheirs, TickedLine, ToldApp,
    Word,
};
pub use id::*;
pub use manage::{
    App, AppChange, AppConnection, ByName, Failure, Grant, GrantFilter, Holder, Key, KeyLowered,
    Lacking, Listed, MOST_KEYS, MOST_KEYS_OF_AGENT, MOST_LACKING_NAMED, Made, Maker, Management,
    Member, MemberChanged, MemberFilter, MemberKnown, Mention, NewApp, NewKey, ONCE_LASTS,
    OidcConnection, Once, Page, RecoveryUnderWay, Ref, RefusedOne, Sorted, Thing, Whoami, Words,
};
pub use oidc::{
    AppSignIn, CameAs, ClaimsAsked, CodeIssued, CodeOf, CodeRow, CodeTaken, ConnectedApp,
    Connections, KnownSignIn, NewCode, OidcAddresses, Profile, may_return_to, to_register,
};
pub use record::{Group, NewGroup};
pub use roles::{
    AN_OWNER_CAN_SAY_SO, Acting, KeyRefused, KeyRow, KeyStorage, NotAllowed, Permission, Role,
    RoleChange, Standing, Through, decide_key, highest, judge_key, within_key, within_makers,
};
pub use rules::{Rules, RulesFault};
pub use session::{
    AppSessionRow, JustShown, MeansVersion, Method, OwnSession, OwnSessions, ProofRow, Proven,
    RulesRow, SecondStep, SeenRow, Session, SessionRow, Sessions, SignedInApp, SignedInBy,
    ToSignOut, session_ends_at,
};
pub use signin::{
    FIRST_LINK_LASTS, Home, HomeApp, HomePlace, Installation, LINK_LASTS, NewInstallation,
    NewPasskey, SignInRefusal, SignIns, ToShow,
};

pub use address::*;
pub use agent_sign_in::*;
pub use approvals::*;
pub use asking::*;
pub use customer_logins::*;
pub use customers::*;
pub use departure::*;
pub use domains::*;
pub use explain::*;
pub use explain_saml::*;
pub use front_check::*;
pub use invitations::*;
pub use jobs::*;
pub use json::json_takes;
pub use leave_dates::*;
pub use look::*;
pub use mail::*;
pub use marks::{by_others, without_marks};
pub use means::*;
pub use move_held::*;
pub use move_list::*;
pub use moving::*;
pub use not_come::*;
pub use organization::*;
pub use outside_login::*;
pub use outside_logins::*;
pub use outside_new::*;
pub use outside_people::*;
pub use outside_saml::*;
pub use plans::*;
pub use printed::*;
pub use restored::*;
pub use saml::*;
pub use saml_keys::*;
pub use saml_setup::*;
pub use sign_ups::*;
pub use title::{
    NAMELESS, NoTitle, TITLE_LENGTH, as_seen, has_marks, name_part, name_part_shown, one_line,
    title, title_shown, turns_writing,
};
pub use tokens::*;
pub use touches::{GetIn, JOINED_LATELY, Touches, Weighing, Worse};
pub use tries::*;
pub use waiting::*;

/// The database, to a crate that does not know it.
pub trait Storage: Send + Sync {
    type Error: std::error::Error + Send + Sync + 'static;

    /// Whether an error is the database's, and passes. None when it is a fault.
    fn outage(error: &Self::Error) -> Option<Outage>;
}

/// Why Hallkeep could not do its work this time, where that is no fault in the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outage {
    /// The database cannot be reached, or went away in the middle.
    Away,
    /// The database has as much to do as it can.
    Busy,
    /// There is no signing key yet. It is made as soon as Hallkeep is set up.
    Starting,
    /// The signing key does not open, which only whoever runs Hallkeep can put right.
    KeyClosed,
}

impl Outage {
    /// After how many seconds it is worth trying again, where that is known.
    pub fn retry_after(self) -> Option<u32> {
        (self == Self::Starting).then_some(3)
    }
}
