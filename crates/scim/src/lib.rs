//! SCIM 2.0 (RFC 7643 and 7644), from the side that sends: looking up what accounts an app has, saying
//! beforehand what would be done, and making, changing and closing them. It depends on `core` alone. It
//! has no clock, no database and no network: the time is an argument, and whoever uses it does the
//! sending, through [`Sends`].
//!
//! # From a list of people to accounts
//!
//! 1. The app's list is read page by page. A page that did not come is asked for again, and those before
//!    it are kept.
//! 2. That list and the [`Person`]s who should have an account, or no longer, make a [`Preview`]. It is
//!    worked out without sending anything: one [`Step`] for each person, and the accounts that nobody
//!    here belongs to, which are only shown.
//! 3. Somebody says yes to the preview, by its [`Print`].
//! 4. Each step is taken by itself. What it is about is read once more first, and when the step would be
//!    another one by now, nothing is sent.
//!
//! Later, when one person changes, 2 is done for that person alone: their account is looked up by the
//! app's own id for it, then by ours, then by their address.
//!
//! **No second account.** Before one is made it is looked up, by our id first and by address after. When
//! the answer to making one is lost, it is looked up and never sent a second time.
//!
//! **Nobody else's account.** What is there and not known here is in no step, so nothing can be sent about
//! it. An address leads to an account only for somebody who should have one: an account is closed only when
//! it is known by the app's id or by ours.
//!
//! **Nothing is deleted** unless the app is set up with [`Closing::Delete`], which is not among its
//! [`Ways`], so no template can bring it along.
//!
//! # What is still to come
//!
//! ```text
//! App::new(address, token, ways, closing)                        -> Result<App, Fault>
//! app.check(&sends, now)                                         -> Result<(), Fault>
//! app.read_on(&sends, &mut Listing, now)                         -> Result<(), Fault>
//! app.preview(&[Person], &Listing)                               -> Preview          sends nothing
//! app.look_up(&sends, &Person, now)                              -> Result<Step, Fault>
//! app.take(&sends, &Person, &Step, now)                          -> Result<Option<AppAccount>, Fault>
//! ```

mod account;
mod fault;
mod preview;
mod sending;
mod ways;

pub use account::{AccountId, AppAccount, Person, Profile, Should};
pub use fault::{Again, Fault};
pub use preview::{By, Difference, Field, Preview, Print, Step, Unclear};
pub use sending::{Answer, LONGEST_ANSWER, Method, NotSent, Request, Sends, Token};
pub use ways::{Changes, Closing, Names, Ways};
