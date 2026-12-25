//! Which proxies may say where a request comes from (ticket 10b).
//!
//! NO PROXY IS BELIEVED until then: a request comes from where its connection does, so behind a
//! proxy everyone comes from the same place.

use axum::extract::Request;
use clap::Args;
use hallkeep_core::{CameFrom, ConnectedFrom};

use crate::config::Faults;

/// How the operator names them.
#[derive(Args)]
pub struct ProxySettings {}

#[derive(Clone, Default)]
pub struct Proxies {}

impl ProxySettings {
    pub fn read(&self, _: &mut Faults) -> Option<Proxies> {
        Some(Proxies {})
    }
}

impl Proxies {
    /// Where this request comes from, by a connection from `address`.
    pub fn came_from(&self, ConnectedFrom(address): ConnectedFrom, _: &Request) -> CameFrom {
        CameFrom(address)
    }
}
