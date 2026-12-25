//! Which proxies may say where a request comes from (ticket 10b).
//!
//! NO PROXY IS BELIEVED until then: a request comes from where its connection does, so behind a
//! proxy everyone comes from the same place.

use std::net::IpAddr;

use axum::extract::Request;
use clap::Args;
use hallkeep_core::CameFrom;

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
    /// Where this request comes from, whose connection is from `connection`.
    pub fn came_from(&self, connection: IpAddr, _: &Request) -> CameFrom {
        CameFrom(connection.to_canonical())
    }
}
