//! What stands before a sign-up that anybody can make: a sum that the browser works out, and the list of domains
//! whose addresses are thrown away. It has no clock, no database and no pages; the time is an argument.
//!
//! # The sum
//!
//! ```text
//! let sum = Sum::new(&ring, app, from, now)?;              // the script asks for one, and gets it as JSON
//! match Sent::of(sum_field, answer_field) {                 // the form comes back
//!     Sent::Nothing => ..,                                  // no script: counted by network, see `WITHOUT`
//!     Sent::Answer(answer) => answer.judge(&ring, app, from, now)?.spend(&store).await?,
//! }
//! ```
//!
//! **It holds up nobody who means it.** Whoever writes a program for it pays some cents for ten thousand, or sends
//! the form as if there were no script, from many networks (ticket 41, "Result of 41a", has what was measured). It
//! stops programs that fill in any form they find. What holds up the others is that each sign-up needs a letter that
//! somebody can read, and the limits by network and by domain.
//!
//! What whoever uses it has to hold:
//!
//! - **It is good once, over all copies of the program.** [`Right`] is not enough: only [`Right::spend`] gives a
//!   [`Worked`], and whoever keeps what was spent does it in one statement ([`Spends`]).
//! - **A network without script gets [`WITHOUT`],** and is told what helps when that is used up.
//! - **Asking for a sum is counted by network too:** each costs the server 0.4 ms of a core, and nobody has shown
//!   anything yet. The answer that has it is `no-store`.
//! - The page has what [`SCRIPT`] looks for, which is said at its top. It needs `script-src 'self'` and
//!   `connect-src 'self'`, and nothing else.
//!
//! # Throwaway addresses
//!
//! [`Throwaway`] says whether an address is of a domain that is on the list. It is asked **before** it is looked up
//! whether anybody has the address, so that the answer says nothing of that (refusal R13).

mod sum;
mod throwaway;

pub use sum::{Answer, COUNTS_FOR, Fault, Right, SCRIPT, Sent, Spends, Sum, WITHOUT, Worked};
pub use throwaway::{MOST_LINES, Throwaway, WrongList};
