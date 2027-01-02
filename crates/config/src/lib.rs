//! The files that say how an organization is to be: reading them, finding what is wrong in them
//! without a server, writing what is there, and the JSON Schema for editors (ticket 16). It depends
//! on `core` alone, so `api` and `cli` read a file in the same way.

pub mod names;
mod read;
mod schema;
pub mod shape;
pub mod templates;
pub mod values;
pub mod write;

pub use read::{
    CertificateText, Code, Doubt, Doubted, Fault, Faults, File, Kept, SecretKind, SecretRef, read,
    read_within,
};
pub use schema::schema;
pub use write::write;

/// A file with every setting in it, and what each is for.
pub const EXAMPLE: &str = include_str!("example.toml");

/// The longest file that is read, in bytes. One with 200 apps and 5000 people in groups is a third of
/// this.
pub const LONGEST: usize = 1024 * 1024;

/// The longest name of a file, as it is written beside what the file sets.
pub const LONGEST_NAME: usize = 200;

#[cfg(test)]
mod tests;
