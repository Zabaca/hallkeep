//! Whether whoever asks is a proxy of the app.

use std::net::IpAddr;

use hallkeep_core::{ConnectedFrom, Guarded};
use hallkeep_keys::TokenHash;
use ipnet::IpNet;

/// By its key, and by where it asks from as well where the app says from where (refusal R15).
///
/// The key is never left out. The app was found by a host, and with some proxies that is what the
/// visitor wrote, so it can be another organization's app than the one behind this proxy.
///
/// `from` is the connection's own address and nothing that a header says.
pub fn is_of(guarded: &Guarded, key: Option<TokenHash>, from: Option<ConnectedFrom>) -> bool {
    let by_key = key.is_some_and(|key| *key.as_bytes() == guarded.proxy_key);
    let networks = &guarded.proxy_networks;
    let by_network = networks.is_empty()
        || from.is_some_and(|ConnectedFrom(from)| networks.iter().any(|one| holds(one, from)));
    by_key && by_network
}

/// One that cannot be read holds nobody.
fn holds(network: &str, address: IpAddr) -> bool {
    let network = network.parse::<IpNet>();
    network.is_ok_and(|network| network.contains(&address))
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{AppId, OrganizationId};
    use hallkeep_keys::{RandomToken, TokenKind};
    use time::OffsetDateTime;

    use super::*;

    /// Refusal R15: a proxy that is not one of the app's.
    #[test]
    fn a_proxy_is_known_by_all_that_the_app_asks_of_it() {
        let new = || RandomToken::new(TokenKind::ProxyKey).unwrap().hash();
        let (right, wrong) = (new(), new());
        let there = Some(ConnectedFrom("192.0.2.7".parse().unwrap()));
        let elsewhere = Some(ConnectedFrom("198.51.100.7".parse().unwrap()));
        let guarded = |networks: &[&str]| Guarded {
            app: AppId::new(),
            owner: OrganizationId::new(),
            client_id: String::new(),
            host: String::new(),
            proxy_key: *right.as_bytes(),
            proxy_networks: networks.iter().map(|one| (*one).to_owned()).collect(),
            refuse_sent_headers: true,
            host_since: OffsetDateTime::UNIX_EPOCH,
        };
        let network = &["2001:db8::/32", "192.0.2.0/24"][..];
        for (what, networks, key, from, may) in [
            ("key", &[][..], Some(right), elsewhere, true),
            ("wrong key", &[], Some(wrong), there, false),
            ("no key", &[], None, there, false),
            ("both", network, Some(right), there, true),
            ("only key", network, Some(right), elsewhere, false),
            ("only network", network, None, there, false),
            ("network, wrong key", network, Some(wrong), there, false),
            ("nowhere", network, Some(right), None, false),
            ("unreadable", &["all"], Some(right), there, false),
        ] {
            assert_eq!(is_of(&guarded(networks), key, from), may, "{what}");
        }
    }
}
