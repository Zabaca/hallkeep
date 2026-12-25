//! The files that say how an organization is to be: reading them, finding what is wrong in them
//! without a server, writing what is there, and the JSON Schema for editors (ticket 16). It depends
//! on `core` alone, so `api` and `cli` read a file in the same way.

pub mod values;
