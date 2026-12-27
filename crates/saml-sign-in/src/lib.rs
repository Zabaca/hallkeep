//! Signing in to apps by SAML (ticket 32). `saml` reads and signs, `keys` opens what is sealed, `core`
//! judges, and here they come together. It knows no database: what is stored is an argument.
//!
//! So far it has the keys (32b), how an app is set up, and what waits while somebody signs in (32c). The pages
//! come with 32d.

mod app;
mod kept;
mod keys;

pub use app::{NoApp, Unfit, app, certificate, fits, from_which};
/// Whether an app can be told that somebody is called this.
pub use hallkeep_saml::is_name as is_person_id;
pub use kept::{KeptRequest, LONGEST_KEPT};
pub use keys::{Certificates, KeyError, certificates, metadata, new_key, open};
