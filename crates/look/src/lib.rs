//! What an organization or an app shows of itself on a sign-in page, made safe to show: pictures that
//! strangers cannot hide anything in, and one colour with text on it that can always be read.
//!
//! Nothing here reads a database or answers a request. Both are sums on what they are given.

pub mod colour;
pub mod picture;

#[cfg(feature = "fuzz")]
pub mod fuzz;
