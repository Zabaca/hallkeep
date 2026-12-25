//! Whether whoever asks is a proxy of the app.

use std::net::IpAddr;

use hallkeep_core::{ConnectedFrom, Guarded};
use hallkeep_keys::TokenHash;
use ipnet::IpNet;

/// By its key, by where it asks from, or by both where the app has both. An app that has neither has
/// no proxy (refusal R15).
///
/// `from` is the connection's own address and nothing that a header says.
pub fn is_of(guarded: &Guarded, key: Option<TokenHash>, from: Option<ConnectedFrom>) -> bool {
    let by_key = guarded
        .proxy_key
        .map(|hash| key.is_some_and(|key| *key.as_bytes() == hash));
    let networks = &guarded.proxy_networks;
    let by_network = (!networks.is_empty()).then(|| {
        from.is_some_and(|ConnectedFrom(from)| networks.iter().any(|one| holds(one, from)))
    });
    match (by_key, by_network) {
        (None, None) => false,
        (by_key, by_network) => by_key.unwrap_or(true) && by_network.unwrap_or(true),
    }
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
        let guarded = |key: Option<TokenHash>, networks: &[&str]| Guarded {
            app: AppId::new(),
            owner: OrganizationId::new(),
            client_id: String::new(),
            host: String::new(),
            proxy_key: key.map(|key| *key.as_bytes()),
            proxy_networks: networks.iter().map(|one| (*one).to_owned()).collect(),
            refuse_sent_headers: true,
            created_at: OffsetDateTime::UNIX_EPOCH,
        };
        let network = &["2001:db8::/32", "192.0.2.0/24"][..];
        for (what, guarded, key, from, may) in [
            ("neither", guarded(None, &[]), Some(right), there, false),
            (
                "key",
                guarded(Some(right), &[]),
                Some(right),
                elsewhere,
                true,
            ),
            (
                "wrong key",
                guarded(Some(right), &[]),
                Some(wrong),
                there,
                false,
            ),
            ("no key", guarded(Some(right), &[]), None, there, false),
            ("network", guarded(None, network), None, there, true),
            (
                "elsewhere",
                guarded(None, network),
                Some(right),
                elsewhere,
                false,
            ),
            ("nowhere", guarded(None, network), None, None, false),
            ("unreadable", guarded(None, &["all"]), None, there, false),
            (
                "both",
                guarded(Some(right), network),
                Some(right),
                there,
                true,
            ),
            (
                "only key",
                guarded(Some(right), network),
                Some(right),
                elsewhere,
                false,
            ),
            (
                "only network",
                guarded(Some(right), network),
                None,
                there,
                false,
            ),
        ] {
            assert_eq!(is_of(&guarded, key, from), may, "{what}");
        }
    }
}
