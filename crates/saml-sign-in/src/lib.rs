//! Signing in to apps by SAML (ticket 32). `saml` reads and signs, `keys` opens what is sealed, `core`
//! judges, and here they come together. It knows no database: what is stored is an argument.
//!
//! So far it has the keys alone (32b). The pages come with 32d.

mod keys;

pub use keys::{KeyError, metadata, new_key, open};
