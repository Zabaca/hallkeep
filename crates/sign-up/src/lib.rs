//! What stands before a sign-up that anybody can make: the domains whose addresses are thrown away, and which
//! addresses are counted as one.
//! It has no clock, no database and no pages.
//!
//! [`Throwaway`] says whether an address is of a domain on the list. It is asked **before** it is looked up whether
//! anybody has the address, so that the answer says nothing of that (refusal R13).
//!
//! A sum that the browser works out before a sign-up was built, measured and left out, since it holds up no script
//! that means it: ticket 41, "Result of 41a".

mod domains;
mod throwaway;

pub use domains::{Shared, mailbox};
pub use throwaway::{MOST_LINES, Throwaway, WrongList, domain};

/// What an operator says of the domains of whoever signs up.
#[derive(Clone, Debug, Default)]
pub struct Domains {
    pub throwaway: Throwaway,
    pub shared: Shared,
}
