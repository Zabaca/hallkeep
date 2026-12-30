//! A customer's own login server that speaks SAML: here Hallkeep is the app. What that server signed goes in,
//! and whom it speaks of comes out, or one [`Fault`].
//!
//! # From a posted answer to a person
//!
//! 1. A [`Login`] is what an admin set up, judged: their id, where people sign in there, the certificates that they
//!    sign with, our id and our address for this login. [`Theirs`] reads the first three out of what that server
//!    says of itself, and [`Ours`] writes what it has to know of us, which may be before anything of theirs is
//!    known.
//! 2. [`Returned::read`] takes what the browser posted. Signature, times, issuer, audience and address are
//!    checked by then, and the name is fit to know somebody by. It gives out one thing, the request that the
//!    signed part says it answers ([`Returned::asked`]), to look for the sign-in that waits.
//! 3. [`Returned::of`] holds it against that sign-in, the [`Begun`] that was kept, and [`Said`] is what is left.
//!    There is no other way to a [`Said`].
//!
//! ```text
//! Login::new(SetUp { .. })                       what an admin typed
//! login.begin(now, false)                        a sign-in to keep, and the address to send the browser to
//! Returned::read(posted, &login, now)            a stranger's rubbish ends here, before the database is asked
//! returned.asked()                               finds the sign-in that this login began and that still waits
//! returned.of(&begun)                            who it is
//! ```
//!
//! # Where the values come from
//!
//! **Each comes from the bytes that the signature is over** (ADR 0010). The library gives back the text that it
//! hashed, and everything in a [`Said`] was read from that text. The document as it arrived is read a second
//! time, in `look.rs`, and that can only refuse.
//!
//! # What whoever uses it has to hold
//!
//! - **Each assertion counts once.** Nothing is remembered here: the same answer is taken twice. The login and
//!   [`Said::assertion`] are kept until [`Said::remember_until`], written in the transaction of the sign-in.
//! - **Whoever sets a login up decides who comes in by it.** Nothing shows that a file of metadata is that server's
//!   own, and it is read once: whoever could change it later would come in as anybody.
//! - **Which browser it is, is not known here.** The post comes without our cookie. What was posted is kept for a
//!   few minutes under a random value, the browser is sent on with 303, and there [`Said::asked`] is compared with
//!   the request that its cookie names. A missing cookie refuses. To keep the posted text and to read it again is
//!   the way to keep it, since nothing else makes a [`Said`].
//! - **A refused answer ends nothing.** Anybody can post one.
//! - **Only so many are read at once.** Anybody can post the longest one, and a hundred of the worst together took
//!   1.2 to 1.5 seconds and 327 to 622 MiB. Nothing here limits that.
//! - Somebody is known again by all of [`Said::who`], the login included, and letter for letter in the database
//!   too. What is [`Claimed`] links nobody to anybody.
//! - A certificate goes on counting after its last day, as the certificates of apps do: SAML uses one only to
//!   carry a key, and what counts is whether an admin still trusts that key. So the admin is warned in time,
//!   by [`Certificate::ends`](crate::Certificate::ends), and nobody is locked out on that day.

mod begun;
mod fault;
mod login;
mod look;
mod metadata;
mod returned;
mod said;
#[cfg(test)]
mod tests;

pub use begun::Begun;
pub use fault::{Fault, Whose};
pub use login::{Login, SetUp};
pub use metadata::{NotRead, Ours, Theirs};
pub use returned::{LONGEST_POSTED, Returned, seems_to_answer};
pub use said::{Claimed, Claims, LONGEST_CLAIM, LONGEST_SUBJECT, Outsider, Said};
