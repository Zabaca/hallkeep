//! Moving in from authentik, the reading half (tickets 36a and 36b): what is there, in Hallkeep's words, a
//! list of what cannot come and why, and the files that bring the rest. Nothing is written, here or there.
//! It passes over the secret of an app: Hallkeep takes none but its own, so each app gets a new one.
//!
//! **Nobody gets into something they could not open before.** All of this follows from it:
//!
//! - An app whose access rests on anything that is not understood is for nobody ([`Access::Nobody`]).
//!   That holds for what this version does not know yet, too: a binding with a field that is new.
//! - An app that nothing is bound to is open to everybody there, unless a setting closes all such apps. It comes with a group made of those who
//!   can open it now ([`Access::Made`]), so whoever joins later is not in by themselves.
//! - authentik quietly leaves out of a list what a token may not see. An app whose binding is left out
//!   would look open to everybody, so only a superuser's token is taken ([`NotRead::NeedsSuperuser`]).
//! - An app is told the groups that somebody is in, and not those above them. So nobody is put into a group
//!   that they were not in. Access for a group above is given to each group below it instead.
//!
//! **authentik's own answer is not the whole truth** ([`Said`]). It is asked for every person and app, and
//! says yes for somebody disabled, who cannot sign in, and for an app whose flow lets nobody through. It
//! is the most that somebody could open, and what comes here is never more than that: without it there is
//! no file, nor when it says no to somebody who would get in here ([`NoFile::GetsIn`]). What it leaves out,
//! such as a connection that brings nobody in, is read and judged here.

mod changes;
mod client;
mod database;
mod file;
mod judge;
mod left;
mod list;
mod moving;
mod secret;
mod theirs;
mod told;

pub use client::Authentik;
pub use database::{Database, Digits, DigitsKey, Form, Hash, NotOpened, Password, Proofs};
pub use file::{File, Files, NoFile};
pub use left::{About, Condition, Gate, Left, NotRead, Turns, Why, seen};
pub use list::Reading;
pub use moving::{
    Access, App, ByLog, Connection, Difference, Differs, Frozen, Group, KnownAs, KnownBy, Moving,
    Oidc, OwnChanges, Person, Said, Saml, TheirApp, TheirGroup, TheirPerson, Wrote,
};
pub use secret::Secret;
pub use told::{SecondStep, SignsIn, Told, ToldTo};
