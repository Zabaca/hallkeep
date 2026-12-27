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
//! **Somebody is known again by the [`Outsider`] alone,** the issuer and that server's own id for them. All else
//! is [`Claimed`], also an address that they call verified.
//!
//! **What a token says is judged here, and its signature by `jsonwebtoken`** (ADR 0004). That library takes an
//! issuer that is a list, does not look at `iat`, takes any curve's key, and reads the clock itself, so it is
//! asked about nothing but the signature.
//!
//! # What is still to come
//!
//! ```text
//! Login::new(Kind, client_id, Secret, returns_to)          -> Result<Login, Fault>
//! login.look_up(&sends, now)                               -> Result<Server, Fault>       GitHub: asks nothing
//! login.begin(&server, Asked, Browser, now)                -> Result<(Url, Begun), Fault>
//! Returned::read(query)                                    -> Result<Returned, Fault>
//! Begun::read(text)                                        -> Result<Begun, Fault>
//! begun.back(returned, &login, &server, Browser, now)      -> Result<Back, Fault>         uses both up
//! back.finish(&sends, &mut server, now)                    -> Result<Said, Fault>         uses it up
//! ```
//!
//! `finish` sends three requests at most: the code, more about the person where the ID token has no name or no
//! address, and once more the keys where the token's is not among them and they are older than a minute.

mod begun;
mod fault;
mod login;
mod said;
mod sending;

pub use begun::{
    BEGUN_COUNTS_FOR, Back, Begun, Browser, CLOCKS_APART, Found, LONGEST_RETURN, Returned,
};
pub use fault::{Fault, Whose};
pub use login::{Algorithm, Asked, Kind, Login, MOST_KEYS, SERVER_COUNTS_FOR, Server, Told};
pub use said::{
    Claimed, Claims, How, LONGEST_CLAIM, LONGEST_SUBJECT, Outsider, Said, TheirAddress,
};
pub use sending::{Answer, LONGEST_ANSWER, Method, NotSent, Request, Secret, Sends};
