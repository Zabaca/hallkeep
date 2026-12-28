//! What stands before a sign-up that anybody can make: today the list of domains whose addresses are thrown away.
//! It has no clock, no database and no pages.
//!
//! [`Throwaway`] says whether an address is of a domain on the list. It is asked **before** it is looked up whether
//! anybody has the address, so that the answer says nothing of that (refusal R13).
//!
//! A sum that the browser works out before a sign-up was built, measured and left out, since it holds up no script
//! that means it: ticket 41, "Result of 41a".

mod throwaway;

pub use throwaway::{MOST_LINES, Throwaway, WrongList};
