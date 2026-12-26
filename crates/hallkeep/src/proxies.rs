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
use ipnet::{IpNet, Ipv4Net};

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
        let believed = believed?;
        for network in believed.iter().filter(|network| is_wide(network)) {
            tracing::warn!(
                code = "proxies_wide",
                "HALLKEEP_PROXIES names {network}, which is more than anyone has to themselves. Whoever is in it can say that they come from anywhere, so that no limit on tries holds them. Name your proxies alone."
            );
        }
        Some(Proxies {
            believed: believed.into(),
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
        let network = network.or_else(|| Some(canonical(one.parse().ok()?)));
        network.filter(|network| network.prefix_len() > 0)
    });
    named.collect()
}

/// An IPv4 network that is written as one of IPv6 is what it is, as each address is.
fn canonical(network: IpNet) -> IpNet {
    let IpAddr::V4(address) = network.network().to_canonical() else {
        return network;
    };
    let inside = network.prefix_len().checked_sub(96);
    let inside = inside.and_then(|length| Ipv4Net::new(address, length).ok());
    inside.map_or(network, IpNet::V4)
}

/// Whether it is larger than any network that is for private use.
fn is_wide(network: &IpNet) -> bool {
    network.prefix_len() < if network.addr().is_ipv4() { 8 } else { 7 }
}

/// An address as proxies write it, some of them with the port, or with the name of their own network
/// card behind it.
fn address(text: &[u8]) -> Option<IpAddr> {
    let text = std::str::from_utf8(text).ok()?.trim();
    let alone = text.trim_start_matches('[').trim_end_matches(']');
    let alone = alone.split_once('%').map_or(alone, |(address, _)| address);
    let address = alone.parse().ok();
    let address = address.or_else(|| Some(text.parse::<SocketAddr>().ok()?.ip()));
    address.map(|address: IpAddr| address.to_canonical())
}

/// What was said of where a request comes from, the last first.
fn said(headers: &HeaderMap) -> impl Iterator<Item = Option<IpAddr>> {
    let lines = headers.get_all(FORWARDED_FOR).into_iter().rev();
    // Letter by letter, because what a visitor wrote before it must not spoil what the proxy added.
    lines.flat_map(|line| {
        line.as_bytes()
            .rsplit(|letter| *letter == b',')
            .map(address)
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

    /// Whatever they write, they are not taken for the proxy: then they would use up the tries of all
    /// that is asked by the proxy's own machine.
    #[test]
    fn nothing_a_visitor_writes_spoils_what_the_proxy_adds() {
        let named = Proxies::believing("10.0.0.5, 10.1.0.0/16");
        let long = "a".repeat(50_000);
        let commas = ",".repeat(100);
        let believed = "10.1.2.3, ".repeat(5_000);
        for written in [
            &b"\xff"[..],
            b"\xff\xfe, \xc3",
            b"203.0.113.9, \xff",
            b"",
            b" ",
            b"\t",
            b",",
            b"unknown",
            b"_hidden",
            b"\"",
            b"\"203.0.113.9",
            b"for=\"[2001:db8::1]:4711\";by=10.0.0.5, for=",
            b"[",
            b"[2001:db8::1",
            b"203.0.113.9:4711",
            b"203.0.113.9:",
            b"fe80::1%eth0",
            b"%",
            b"203.0.113.9;",
            b"203.0.113.9\\",
            long.as_bytes(),
            commas.as_bytes(),
            believed.as_bytes(),
        ] {
            for added in ["192.0.2.1", "2001:db8:1::1"] {
                let same = [written, b", ", added.as_bytes()].concat();
                let close = [written, b",", added.as_bytes()].concat();
                let shown = String::from_utf8_lossy(written);
                for headers in [&[&same[..]][..], &[&close], &[written, added.as_bytes()]] {
                    assert_eq!(from(&named, "10.0.0.5", headers), added, "{shown}");
                }
                // And by a second proxy, on its own line.
                let two: &[&[u8]] = &[&same, b"10.1.2.3"];
                assert_eq!(from(&named, "10.0.0.5", two), added, "{shown}");
            }
        }
        let many = vec![&b"\xff"[..]; 90];
        let many = [&many[..], &[b"192.0.2.1"]].concat();
        assert_eq!(from(&named, "10.0.0.5", &many), "192.0.2.1");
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
            ("fe80::1%eth0", "fe80::1"),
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
        // Written as one of IPv6, it is the same network, and everyone is.
        let mapped = Proxies::believing("::ffff:172.16.0.0/108");
        assert_eq!(*mapped.believed, networks("172.16.0.0/12").unwrap());
        assert!(mapped.believes("172.31.0.1".parse().unwrap()));
        assert!(!mapped.believes("172.32.0.1".parse().unwrap()));
        for wrong in [
            "::ffff:0.0.0.0/96",
            "proxy",
            "10.0.0.0/33",
            "0.0.0.0/0",
            "10.0.0.5, ::/0",
            "10.0.0.5:80",
        ] {
            assert_eq!(networks(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_network_that_nobody_has_to_themselves_is_warned_of() {
        let wide = |text: &str| networks(text).unwrap().iter().any(is_wide);
        for one in ["10.0.0.0/8", "10.0.0.5", "fc00::/7", "::ffff:10.0.0.0/104"] {
            assert!(!wide(one), "{one}");
        }
        for one in ["0.0.0.0/1", "8.0.0.0/7", "2000::/3", "::ffff:128.0.0.0/97"] {
            assert!(wide(one), "{one}");
        }
    }
}
