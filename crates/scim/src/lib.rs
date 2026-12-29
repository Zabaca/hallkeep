//! SCIM 2.0 (RFC 7643 and 7644), from the side that sends: looking up what accounts an app has, saying
//! beforehand what would be done, and making, changing and closing them. It depends on `core` alone. It
//! has no clock, no database and no network: the time is an argument, and whoever uses it does the
//! sending, through [`Sends`].
//!
//! # From a list of people to accounts
//!
//! 1. [`App::check`] says whether the address and the token are good.
//! 2. [`App::read_on`] reads the app's list page by page. A page that did not come is asked for again, and
//!    those before it are kept.
//! 3. [`App::ask_for`] asks for the accounts that are known to be somebody's and that the list leaves out.
//! 4. That list, the [`Person`]s who should have an account, or no longer, and [`Everybody`] make a [`Preview`],
//!    with [`App::preview`]. It is worked out without sending anything: one [`Step`] for each person, and the
//!    accounts that are nobody's here, which are only shown.
//! 5. Somebody says yes to the preview, by its [`Print`].
//! 6. [`App::take`] takes each step by itself. What it is about is read once more first, and when the step
//!    would be another one by now, nothing is sent.
//!
//! Later, when one person changes, [`App::look_up`] says what is to be done for that person alone, the same as
//! a preview would. Nobody looks at such a step, so whoever takes it asks [`Step::waits_for_a_person`] first.
//!
//! Whoever takes a step that is older than a moment asks [`App::beside`] right before, whether somebody here has
//! come between it and the account since. For one that waited for a person and got a yes that is
//! [`App::is_agreed`].
//!
//! What stopped is a [`Fault`]. Whether it is worth trying again, and when, is in [`Fault::again`].
//!
//! **What an app answers to a change is what it says.** How things are is read once more afterwards, by the
//! app's id, and only that is told. What cannot be read is [`Fault::NotSure`], never done. That an account is
//! gone is believed only when the app says so in SCIM's own form and does not show it in another way either.
//!
//! **Whose an account is** is asked again before each write and each taking over, from what it says itself.
//! In an app that takes our id, one with that id is theirs, one with none is new to us, and one with another
//! is touched by [`App::take_over`] alone, which is for a person's yes to that account. The app's id that was
//! kept says only where to look. In an app that does not take ours, it counts while the account still has
//! something of theirs ([`Person::known_as`]).
//!
//! **Nobody else's address is written over by itself,** whatever id is in the account. One that is not known
//! as theirs is a [`StrangeAddress`], and the step waits. That has to be in the step to which the yes was, or
//! nothing is sent.
//!
//! **No second account.** Before one is made it is looked up, by our id first and by address after. When
//! the answer to making one is lost, it is looked up and never sent a second time.
//!
//! **Nobody else's account.** What is there and not known here is in no step, so nothing can be sent about
//! it. An address leads to an account only for somebody who should have one, so none is closed by it.
//!
//! **Nothing is deleted** unless the app is set up with [`Closing::Delete`], which is not among its
//! [`Ways`], so no template can bring it along.

mod account;
mod app;
mod fault;
#[cfg(any(test, feature = "fuzz"))]
pub mod fuzz;
mod matching;
mod preview;
mod reading;
mod sending;
mod setup;
mod taking;

pub use account::{AccountId, AppAccount, Person, Profile, Should, UnfitId};
pub use app::{App, List, Listing, MOST_ACCOUNTS};
pub use fault::{Again, Fault};
/// How an app is set up, which `core` has, since what waits for a person is judged there.
pub use hallkeep_core::provisioning::{Changes, Closing, ExternalIds, FindsByAddress, Ways};
/// Whom an account can belong to. Only the store can make one, so that nobody is left out by mistake.
pub use hallkeep_core::provisioning::{Everybody, Who};
pub use preview::{
    By, Difference, Field, Preview, Print, Step, StrangeAddress, Unclear, Undone, Waits,
};
pub use sending::{Answer, LONGEST_ANSWER, Method, NotSent, Request, Sends, Token};
pub use setup::Setup;
pub use taking::Taken;
