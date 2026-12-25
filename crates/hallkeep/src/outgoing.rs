//! What Hallkeep asks of apps by itself, without anybody's browser, and which addresses it may ask
//! at all.
//!
//! An admin of an organization writes these addresses, and Hallkeep often stands in a network where it
//! reaches more than they do. So it asks only public addresses, and others only where the operator
//! allows it. What counts is the address that is connected to: a name is looked up once, by
//! [`Resolver`], and what is not allowed is left out before anything is connected. A redirect is
//! never followed.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::Args;
use ipnet::{IpNet, Ipv4Net, Ipv6Net};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Client, StatusCode, header, redirect};
use tokio::net::lookup_host;
use url::{Host, Url};

use crate::config::{Faults, Setting};

/// How long an app has to answer, from the first moment on.
const LASTS: Duration = Duration::from_secs(10);
const CONNECTS_WITHIN: Duration = Duration::from_secs(5);

/// What the operator allows, such as an app in a private network.
#[derive(Args)]
pub struct OutgoingSettings {
    /// The networks that are not public in which Hallkeep may reach apps, to tell them that someone
    /// signed out, such as 10.20.0.0/16, with commas between them. Without it, it reaches only
    /// public addresses.
    #[arg(long, env = "HALLKEEP_OUTGOING_NETWORKS", value_name = "NETWORKS")]
    outgoing_networks: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_OUTGOING_NETWORKS_FILE", value_name = "FILE")]
    outgoing_networks_file: Option<PathBuf>,
}

impl OutgoingSettings {
    pub fn read(&self, faults: &mut Faults) -> Option<Outgoing> {
        let setting = Setting {
            name: "The networks that Hallkeep may reach apps in",
            variable: "HALLKEEP_OUTGOING_NETWORKS",
            example: "",
            given: self.outgoing_networks.as_deref(),
            file: self.outgoing_networks_file.as_deref(),
        };
        let text = match setting.read() {
            Ok(text) => text,
            Err(fault) => {
                faults.add(fault);
                return None;
            }
        };
        let Some(allowed) = networks(text.as_ref().map_or("", |text| text.as_str())) else {
            faults.add("HALLKEEP_OUTGOING_NETWORKS cannot be used. Give networks such as 10.20.0.0/16 or fd00::/8, or single addresses, with commas between them. [outgoing_networks_wrong]".to_owned());
            return None;
        };
        match Outgoing::new(allowed) {
            Ok(outgoing) => Some(outgoing),
            Err(error) => {
                faults.add(format!(
                    "Hallkeep cannot make ready to reach apps: {error}. Check the certificates that this machine trusts. [outgoing_failed]"
                ));
                None
            }
        }
    }
}

fn networks(text: &str) -> Option<Vec<IpNet>> {
    let pieces = text.split(',').map(str::trim);
    let pieces = pieces.filter(|piece| !piece.is_empty());
    let read = |piece: &str| {
        let network = piece.parse::<IpNet>().ok();
        network.or_else(|| piece.parse::<IpAddr>().ok().map(IpNet::from))
    };
    pieces.map(read).collect()
}

/// Networks of version 4 that are not public, or that nobody has.
const NOT_PUBLIC_4: [Ipv4Net; 15] = [
    v4([0, 0, 0, 0], 8),
    v4([10, 0, 0, 0], 8),
    v4([100, 64, 0, 0], 10),
    v4([127, 0, 0, 0], 8),
    v4([169, 254, 0, 0], 16),
    v4([172, 16, 0, 0], 12),
    v4([192, 0, 0, 0], 24),
    v4([192, 0, 2, 0], 24),
    v4([192, 88, 99, 0], 24),
    v4([192, 168, 0, 0], 16),
    v4([198, 18, 0, 0], 15),
    v4([198, 51, 100, 0], 24),
    v4([203, 0, 113, 0], 24),
    v4([224, 0, 0, 0], 4),
    v4([240, 0, 0, 0], 4),
];

/// All that is given out of version 6. What is not in it is not public.
const GIVEN_OUT_6: Ipv6Net = v6([0x2000, 0], 3);
/// What of that is for something else: tunnels, which lead to an address of version 4 that is not
/// looked at here, and examples.
const NOT_PUBLIC_6: [Ipv6Net; 4] = [
    v6([0x2001, 0], 23),
    v6([0x2001, 0xdb8], 32),
    v6([0x2002, 0], 16),
    v6([0x3fff, 0], 20),
];
/// Leads to the address of version 4 in its last part (RFC 6052).
const TRANSLATED: Ipv6Net = v6([0x64, 0xff9b], 96);

const fn v4([a, b, c, d]: [u8; 4], length: u8) -> Ipv4Net {
    Ipv4Net::new_assert(Ipv4Addr::new(a, b, c, d), length)
}

const fn v6([a, b]: [u16; 2], length: u8) -> Ipv6Net {
    Ipv6Net::new_assert(Ipv6Addr::new(a, b, 0, 0, 0, 0, 0, 0), length)
}

/// The address that a connection to this one ends at.
fn meant(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(six) if TRANSLATED.contains(&six) => {
            let [.., a, b, c, d] = six.octets();
            Ipv4Addr::new(a, b, c, d).into()
        }
        other => other,
    }
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(four) => !NOT_PUBLIC_4.iter().any(|network| network.contains(&four)),
        IpAddr::V6(six) => {
            GIVEN_OUT_6.contains(&six) && !NOT_PUBLIC_6.iter().any(|network| network.contains(&six))
        }
    }
}

/// The networks that the operator allows beside all that is public.
#[derive(Clone)]
struct Allowed(Arc<[IpNet]>);

impl Allowed {
    fn takes(&self, address: IpAddr) -> bool {
        let meant = meant(address);
        is_public(meant) || self.0.iter().any(|network| network.contains(&meant))
    }
}

/// Looks names up for the client, and gives it nothing that it may not connect to.
struct Resolver(Allowed);

#[derive(Debug, thiserror::Error)]
#[error("the name leads to no address that is allowed")]
struct NotAllowed;

impl Resolve for Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        let allowed = self.0.clone();
        Box::pin(async move {
            let found = lookup_host((name.as_str(), 0)).await?;
            let found: Vec<SocketAddr> = found.collect();
            let some = !found.is_empty();
            let may = found.into_iter().filter(|one| allowed.takes(one.ip()));
            let may: Vec<SocketAddr> = may.collect();
            if some && may.is_empty() {
                return Err(NotAllowed.into());
            }
            Ok(Box::new(may.into_iter()) as Addrs)
        })
    }
}

/// Why an app did not take what it was sent, for the operator and for whoever looks after the app. It
/// does not say which address a name led to: that is not for everybody to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotTaken {
    #[error(
        "The address is none that Hallkeep can use. Give the app one that begins with https://."
    )]
    Address,
    #[error(
        "The address leads into a network that is not public. If the app belongs there, whoever runs Hallkeep can allow that network with HALLKEEP_OUTGOING_NETWORKS."
    )]
    NotPublic,
    #[error("The app did not answer within {} seconds.", LASTS.as_secs())]
    TooSlow,
    #[error(
        "The app could not be reached. Check that its name is right, that it is running, and that its certificate is one that Hallkeep's machine trusts."
    )]
    NotReached,
    #[error(
        "The app answered with a redirect ({0}), which Hallkeep does not follow. Give the app the address that it leads to."
    )]
    Redirect(StatusCode),
    #[error("The app answered with {0}, and not with 200.")]
    Refused(StatusCode),
}

#[derive(Clone)]
pub struct Outgoing {
    client: Client,
    allowed: Allowed,
}

impl Outgoing {
    fn new(allowed: Vec<IpNet>) -> Result<Self, reqwest::Error> {
        let allowed = Allowed(allowed.into());
        let client = Client::builder()
            .user_agent("Hallkeep")
            // A proxy that a variable of the machine names would look the name up itself.
            .no_proxy()
            .redirect(redirect::Policy::none())
            .referer(false)
            .dns_resolver(Arc::new(Resolver(allowed.clone())))
            .connect_timeout(CONNECTS_WITHIN)
            .timeout(LASTS)
            .build()?;
        Ok(Self { client, allowed })
    }

    /// Sends a form to an app, which has to answer that it took it. What else it answers is not read.
    pub async fn send_form(&self, address: &str, form: String) -> Result<(), NotTaken> {
        let address = Url::parse(address).map_err(|_| NotTaken::Address)?;
        if !matches!(address.scheme(), "https" | "http") {
            return Err(NotTaken::Address);
        }
        // An address that is no name is not looked up, so the client would just connect to it.
        let number = match address.host() {
            None => return Err(NotTaken::Address),
            Some(Host::Domain(_)) => None,
            Some(Host::Ipv4(four)) => Some(IpAddr::from(four)),
            Some(Host::Ipv6(six)) => Some(IpAddr::from(six)),
        };
        if number.is_some_and(|number| !self.allowed.takes(number)) {
            return Err(NotTaken::NotPublic);
        }
        let request = self
            .client
            .post(address)
            .body(form)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        let answer = request.send().await.map_err(|error| why(&error))?;
        match answer.status() {
            StatusCode::OK | StatusCode::NO_CONTENT => Ok(()),
            status if status.is_redirection() => Err(NotTaken::Redirect(status)),
            status => Err(NotTaken::Refused(status)),
        }
    }
}

fn why(error: &reqwest::Error) -> NotTaken {
    let mut source = std::error::Error::source(error);
    while let Some(inner) = source {
        if inner.is::<NotAllowed>() {
            return NotTaken::NotPublic;
        }
        source = inner.source();
    }
    if error.is_timeout() {
        NotTaken::TooSlow
    } else {
        NotTaken::NotReached
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    fn outgoing(allowed: &str) -> Outgoing {
        Outgoing::new(networks(allowed).unwrap()).unwrap()
    }

    /// Refusal R7.
    #[test]
    fn only_public_addresses_are_reached() {
        let nothing = Allowed(Arc::new([]));
        for public in [
            "1.1.1.1",
            "9.255.255.255",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.167.255.255",
            "192.169.0.0",
            "223.255.255.255",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
            "::ffff:1.1.1.1",
            "64:ff9b::101:101",
        ] {
            assert!(nothing.takes(public.parse().unwrap()), "{public}");
        }
        for inside in [
            "0.0.0.0",
            "10.0.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "127.255.255.254",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.1",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.0.1",
            "198.18.0.1",
            "198.19.255.255",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            // The same, as version 6 writes them.
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::127.0.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b:1::7f00:1",
            "2002:7f00:1::",
            "2001:0:7f00:1::",
            "2001:db8::1",
            "3fff::1",
            "100::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
        ] {
            assert!(!nothing.takes(inside.parse().unwrap()), "{inside}");
        }
    }

    #[test]
    fn the_operator_allows_a_network_and_nothing_beside_it() {
        let allowed = Allowed(
            networks(" 10.20.0.0/16, fd12::/16 ,192.168.1.5")
                .unwrap()
                .into(),
        );
        for inside in [
            "10.20.0.1",
            "::ffff:10.20.0.1",
            "64:ff9b::a14:1",
            "fd12::1",
            "192.168.1.5",
        ] {
            assert!(allowed.takes(inside.parse().unwrap()), "{inside}");
        }
        for outside in ["10.21.0.1", "192.168.1.6", "fd13::1", "127.0.0.1"] {
            assert!(!allowed.takes(outside.parse().unwrap()), "{outside}");
        }
        assert_eq!(networks("").unwrap(), []);
        for wrong in [
            "10.20.0.0/33",
            "ten",
            "10.20",
            "a.example.com",
            "10.0.0.0/8;::1",
        ] {
            assert!(networks(wrong).is_none(), "{wrong}");
        }
    }

    /// Refusal R7: each way to write an address of this machine, none of which is connected to.
    #[tokio::test]
    async fn an_address_inside_is_refused_before_anything_is_connected() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        for host in [
            "127.0.0.1",
            "127.1",
            "2130706433",
            "0x7f000001",
            "0177.0.0.1",
            "0.0.0.0",
            "[::1]",
            "[::ffff:127.0.0.1]",
            "[64:ff9b::7f00:1]",
            // A name, which only the look-up tells.
            "localhost",
        ] {
            let address = format!("http://{host}:{port}/");
            let sent = outgoing("").send_form(&address, String::new()).await;
            assert_eq!(sent, Err(NotTaken::NotPublic), "{host}");
        }
        for none in [
            "",
            "ftp://a.example.com",
            "file:///etc/passwd",
            "a.example.com",
        ] {
            let sent = outgoing("").send_form(none, String::new()).await;
            assert_eq!(sent, Err(NotTaken::Address), "{none}");
        }
        // Not even one connection waits to be taken.
        let nobody = futures_free(&listener);
        assert!(nobody, "something was connected");
    }

    /// Whether nobody has connected.
    fn futures_free(listener: &TcpListener) -> bool {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        listener.poll_accept(&mut context).is_pending()
    }

    /// Answers each request with this, and gives what it was sent.
    async fn answers(listener: &TcpListener, answer: &str) -> String {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut read = Vec::new();
        while !String::from_utf8_lossy(&read).ends_with("token=abc") {
            assert_ne!(stream.read_buf(&mut read).await.unwrap(), 0);
        }
        stream.write_all(answer.as_bytes()).await.unwrap();
        String::from_utf8(read).unwrap()
    }

    #[tokio::test]
    async fn an_app_has_to_say_that_it_took_it_and_is_followed_nowhere() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let elsewhere = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!(
            "http://localhost:{}/ended",
            listener.local_addr().unwrap().port()
        );
        let there = elsewhere.local_addr().unwrap();
        let outgoing = outgoing("127.0.0.0/8, ::1");
        for (answer, expected) in [
            ("200 OK".to_owned(), Ok(())),
            ("204 No Content".to_owned(), Ok(())),
            (
                "201 Created".to_owned(),
                Err(NotTaken::Refused(StatusCode::CREATED)),
            ),
            (
                "400 Bad Request".to_owned(),
                Err(NotTaken::Refused(StatusCode::BAD_REQUEST)),
            ),
            (
                format!("307 Temporary Redirect\r\nLocation: http://{there}/"),
                Err(NotTaken::Redirect(StatusCode::TEMPORARY_REDIRECT)),
            ),
        ] {
            let answer =
                format!("HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let sent = outgoing.send_form(&address, "token=abc".to_owned());
            let (sent, read) = tokio::join!(sent, answers(&listener, &answer));
            assert_eq!(sent, expected);
            assert!(read.starts_with("POST /ended HTTP/1.1\r\n"), "{read}");
            assert!(read.contains("application/x-www-form-urlencoded"), "{read}");
        }
        assert!(futures_free(&elsewhere));
        drop(listener);
        let sent = outgoing.send_form(&address, "token=abc".to_owned()).await;
        assert_eq!(sent, Err(NotTaken::NotReached));
    }
}
