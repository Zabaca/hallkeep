//! Outside logins: where Hallkeep is the app, and another login server says who somebody is. OpenID Connect
//! by its code flow, Google, and GitHub, which has steps of its own. It has no clock, no database and no
//! network: the time is an argument, and whoever uses it does the sending, through [`Sends`].
//!
//! # From a click and back
//!
//! 1. A [`Login`] is what an admin set up, judged. [`Server`] is what that server says of itself.
//! 2. The browser is sent off with a `state`, a `nonce` and a PKCE challenge that are made for this one
//!    sign-in. [`Begun`] is what is kept meanwhile, tied to the [`Browser`].
//! 3. It comes back. [`Returned`] is what it brought, read and not believed; its `state` says which [`Begun`]
//!    it is held against, and that one is used up by it. What passes is [`Back`].
//! 4. The code is exchanged, what comes is judged, and [`Said`] is what is left.
//!
//! Each of these is made only by the one before, so no step can be left out: there is no other way to a
//! [`Said`] than all of them. **The tokens are used within the last step and are not in what it gives.**
//!
//! ```text
//! Login::new(Kind, client_id, Secret, returns_to)       what an admin typed
//! login.look_up(&sends, now)                            kept for an hour, for everybody
//! Browser::of(cookie)                                   which one it is
//! login.begin(&server, Asked, browser, now)             gives the address, and what to keep
//! Returned::read(query)                                 its `by` finds what was kept
//! Begun::read(text)
//! begun.back(returned, &login, &server, browser, now)
//! back.finish(&sends, &mut server, now)
//! ```
//!
//! The last sends three requests at most: the code, more about the person where the ID token has no name or no
//! address, and the keys once more where the token's is not among them, or they are an hour old.
//!
//! **Somebody is known again by the [`Outsider`] alone,** the issuer and that server's own id for them. All else
//! is [`Claimed`], also an address that they call verified.
//!
//! # What whoever uses it has to hold
//!
//! - **What is kept is taken out as it is looked up,** in one statement, so that it counts once.
//! - **The [`Server`] that [`Back::finish`] was given is kept afterwards, also when it gives a fault.** It knows
//!   when it was last asked for its keys, or whoever makes up tokens has it asked each time.
//! - **Each login has a return address of its own,** and the login that is given to [`Begun::back`] is the one
//!   whose address the browser came to. Where a server does not say who it is ([`Told::names_itself`]), nothing
//!   else tells it from another.
//! - **The browser is sent off with a 303, never a 307,** which would take a password along that was posted just
//!   before. **The page that it comes back to sends no referrer** and leads on at once, since the code is in its
//!   address. A page that shows what came of a try stays: the code is used up by then, or is none without the
//!   verifier, which is gone.
//! - **What is proven, is proven to the organization whose login it is** ([`Said::came_back_to`]). `core` holds that.
//!
//! # Whose judgement
//!
//! What a token says is judged here, and its signature by `jsonwebtoken` (ADR 0004). That library takes an
//! issuer that is a list, does not look at `iat`, makes a key of a secret that is shown to everybody, and reads
//! the clock itself, so it is asked about nothing but the signature.
//!
//! Nobody has signed in to Google or GitHub with this yet. Both are built to their published pages as they were
//! on 2026-12-27.

mod begun;
mod fault;
mod finish;
#[cfg(any(test, feature = "fuzz"))]
pub mod fuzz;
mod json;
mod login;
mod said;
mod sending;
mod signature;
mod token;
mod words;

pub use begun::{
    BEGUN_COUNTS_FOR, Back, Begun, Browser, CLOCKS_APART, Found, LONGEST_RETURN, Returned,
};
pub use fault::{Fault, NotFound, Whose};
pub use login::{
    Algorithm, Asked, Kind, LONGEST_SETTING, Login, MOST_KEYS, OnlyWith, SERVER_COUNTS_FOR, Server,
    Told,
};
pub use said::{
    Claimed, Claims, How, LONGEST_CLAIM, LONGEST_SUBJECT, MOST_ADDRESSES, MOST_METHODS, Outsider,
    Said, TheirAddress,
};
pub use sending::{Answer, LONGEST_ANSWER, Method, NotSent, Request, Secret, Sends};
pub use words::{WHOEVER_RUNS_IT, found_at, they_learn, who_could_come, who_joins};
