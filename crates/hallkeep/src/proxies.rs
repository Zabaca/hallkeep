//! Which proxies may say where a request comes from (ticket 10b).
//!
//! Anyone can send a header, so nobody is believed whom the operator has not named. A proxy adds the
//! address it was asked from at the end of `X-Forwarded-For`, and what stands before that is what it
//! was told. So the header is read from its end, for as long as it names proxies that are believed: the
//! first address that is none is the visitor's, whatever they wrote before it.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::Request;
use axum::http::HeaderMap;
use clap::Args;
use hallkeep_core::{CameFrom, ConnectedFrom};
use ipnet::IpNet;

use crate::config::{Faults, Setting};

const FORWARDED_FOR: &str = "x-forwarded-for";

/// How the operator names them.
#[derive(Args)]
pub struct ProxySettings {
    /// The proxies in front of Hallkeep, by address or network, such as 10.0.0.5 or 10.0.0.0/24, with
    /// commas between them. What they add to X-Forwarded-For is believed about where a request comes
    /// from, which limits how often something can be tried. Anyone inside a network named here can
    /// say they are anywhere. Without it nobody is believed, and all who come through a proxy count
    /// as one.
    #[arg(long, env = "HALLKEEP_PROXIES", value_name = "ADDRESSES")]
    proxies: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_PROXIES_FILE", value_name = "FILE")]
    proxies_file: Option<PathBuf>,
}

#[derive(Clone, Default)]
pub struct Proxies {
    believed: Arc<[IpNet]>,
    /// Whether it was said already that one who is not believed says where requests come from.
    warned: Arc<AtomicBool>,
}

impl ProxySettings {
    pub fn read(&self, faults: &mut Faults) -> Option<Proxies> {
        let setting = Setting {
            name: "The list of proxies",
            variable: "HALLKEEP_PROXIES",
            example: "",
            given: self.proxies.as_deref(),
            file: self.proxies_file.as_deref(),
        };
        let text = match setting.read() {
            Ok(text) => text.unwrap_or_default(),
            Err(fault) => {
                faults.add(fault);
                return None;
            }
        };
        let believed = networks(&text);
        if believed.is_none() {
            faults.add("HALLKEEP_PROXIES cannot be used. Give the address or network of each proxy in front of Hallkeep, with commas between them, such as 10.0.0.5 or 10.0.0.0/24, and none that is everyone. Leave it out when there is no proxy. [proxies_wrong]".to_owned());
        }
        Some(Proxies {
            believed: believed?.into(),
            ..Proxies::default()
        })
    }
}

/// None when one of them is no address and no network, or is all there are.
fn networks(text: &str) -> Option<Vec<IpNet>> {
    let named = text.split([',', ' ', '\n', '\r', '\t']);
    let named = named.filter(|one| !one.is_empty()).map(|one| {
        let address = one.parse::<IpAddr>().ok();
        let network = address.map(|address| address.to_canonical().into());
        network.or_else(|| one.parse::<IpNet>().ok().filter(|net| net.prefix_len() > 0))
    });
    named.collect()
}

/// An address as proxies write it, some of them with the port.
fn address(text: &str) -> Option<IpAddr> {
    let text = text.trim();
    let alone = text.trim_start_matches('[').trim_end_matches(']');
    let address = alone.parse().ok();
    let address = address.or_else(|| Some(text.parse::<SocketAddr>().ok()?.ip()));
    address.map(|address: IpAddr| address.to_canonical())
}

/// What was said of where a request comes from, the last first.
fn said(headers: &HeaderMap) -> impl Iterator<Item = Option<IpAddr>> {
    let lines = headers.get_all(FORWARDED_FOR).into_iter().rev();
    lines.flat_map(|line| {
        let line = line.to_str().unwrap_or("not text");
        line.rsplit(',').map(address)
    })
}

impl Proxies {
    #[cfg(test)]
    pub fn believing(text: &str) -> Self {
        Self {
            believed: networks(text).unwrap().into(),
            ..Self::default()
        }
    }

    fn believes(&self, address: IpAddr) -> bool {
        self.believed.iter().any(|named| named.contains(&address))
    }

    /// Where this request comes from, by a connection from `address`.
    pub fn came_from(&self, ConnectedFrom(address): ConnectedFrom, request: &Request) -> CameFrom {
        let mut from = address.to_canonical();
        if !self.believes(from) {
            if request.headers().contains_key(FORWARDED_FOR)
                && !self.warned.swap(true, Ordering::Relaxed)
            {
                tracing::warn!(
                    code = "proxy_not_named",
                    "A request came from {from} with the header X-Forwarded-For, which is not believed. If that is your proxy, set HALLKEEP_PROXIES to its address, or everyone behind it counts as one. This is said once."
                );
            }
            return CameFrom(from);
        }
        // What cannot be read was written by whoever is behind the last one that can.
        for before in said(request.headers()).map_while(|one| one) {
            from = before;
            if !self.believes(from) {
                break;
            }
        }
        CameFrom(from)
    }
}

#[cfg(test)]
mod tests {
    use axum::body::Body;

    use super::*;

    fn from(proxies: &Proxies, connected: &str, headers: &[&[u8]]) -> String {
        let mut request = Request::new(Body::empty());
        for header in headers {
            let value = axum::http::HeaderValue::from_bytes(header).unwrap();
            request.headers_mut().append(FORWARDED_FOR, value);
        }
        let forged = "for=203.0.113.9".parse().unwrap();
        request.headers_mut().insert("forwarded", forged);
        let forged = "203.0.113.9".parse().unwrap();
        request.headers_mut().insert("x-real-ip", forged);
        let connected = ConnectedFrom(connected.parse().unwrap());
        let CameFrom(address) = proxies.came_from(connected, &request);
        address.to_string()
    }

    #[test]
    fn a_visitor_does_not_choose_where_they_come_from() {
        let forged: &[&[u8]] = &[b"203.0.113.9"];
        // Nobody is believed unless they were named, and then nobody else is.
        assert_eq!(from(&Proxies::default(), "10.0.0.5", forged), "10.0.0.5");
        let named = Proxies::believing("10.0.0.5, 10.1.0.0/16 2001:db8::/48");
        for other in ["10.0.0.6", "192.0.2.1", "2001:db9::1"] {
            assert_eq!(from(&named, other, forged), other);
        }
        // What the proxy adds comes after what the visitor sent, on the same line or on its own.
        let same: &[u8] = b"203.0.113.9, 10.0.0.5, 192.0.2.1";
        let lines: &[&[u8]] = &[b"203.0.113.9", b"10.1.2.3", b"192.0.2.1"];
        for headers in [&[same], lines] {
            assert_eq!(from(&named, "10.0.0.5", headers), "192.0.2.1");
        }
        // Through two of them, of which the first was told something.
        let two: &[&[u8]] = &[b"203.0.113.9, 192.0.2.1, 10.1.2.3"];
        assert_eq!(from(&named, "10.0.0.5", two), "192.0.2.1");
        // What is no address ends it, so nothing before it counts.
        for said in [
            &b"203.0.113.9, unknown"[..],
            b"203.0.113.9,",
            b"203.0.113.9, 192.0.2.1 192.0.2.2",
            b"203.0.113.9, \xff",
            b"",
        ] {
            assert_eq!(from(&named, "10.0.0.5", &[said]), "10.0.0.5");
        }
        let unknown: &[&[u8]] = &[b"203.0.113.9, unknown, 10.1.2.3"];
        assert_eq!(from(&named, "10.0.0.5", unknown), "10.1.2.3");
        // The proxy itself, such as when it asks whether Hallkeep is there.
        assert_eq!(from(&named, "10.0.0.5", &[]), "10.0.0.5");
        assert_eq!(from(&named, "10.0.0.5", &[b"10.1.2.3"]), "10.1.2.3");
    }

    #[test]
    fn an_address_is_read_in_each_way_that_proxies_write_it() {
        let named = Proxies::believing("10.0.0.5");
        for (written, meant) in [
            ("192.0.2.1:4711", "192.0.2.1"),
            ("::ffff:192.0.2.1", "192.0.2.1"),
            ("2001:db8::1", "2001:db8::1"),
            ("[2001:db8::1]", "2001:db8::1"),
            ("[2001:db8::1]:4711", "2001:db8::1"),
        ] {
            let read = from(&named, "::ffff:10.0.0.5", &[written.as_bytes()]);
            assert_eq!(read, meant);
        }
    }

    #[test]
    fn only_addresses_and_networks_can_be_named() {
        assert_eq!(networks(" \n").unwrap(), []);
        assert_eq!(networks("::ffff:10.0.0.5,\n10.0.0.0/8 ").unwrap().len(), 2);
        assert!(Proxies::believing("::ffff:10.0.0.5").believes("10.0.0.5".parse().unwrap()));
        for wrong in [
            "proxy",
            "10.0.0.0/33",
            "0.0.0.0/0",
            "10.0.0.5, ::/0",
            "10.0.0.5:80",
        ] {
            assert_eq!(networks(wrong), None, "{wrong}");
        }
    }
}
