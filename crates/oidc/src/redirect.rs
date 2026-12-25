//! Where a person may be sent back to. An address of an app is compared as the text it is, and never
//! taken apart, because a browser and a server do not take every address apart in the same way.

use hallkeep_core::ConnectedApp;
use url::form_urlencoded;

/// This machine, as an app on it may name it. The name `localhost` is not here: it can be made to
/// mean another machine (RFC 8252, 8.3).
const THIS_MACHINE: [&str; 2] = ["http://127.0.0.1", "http://[::1]"];

/// Whether the app may have people sent there.
///
/// An app without a secret runs on the person's own machine, and takes whatever port is free, so for
/// it alone the port of [`THIS_MACHINE`] is not compared (RFC 8252, 7.3).
pub fn is_allowed(app: &ConnectedApp, sent: &str) -> bool {
    let own = |registered: &String| {
        registered == sent
            || app.secret.is_none()
                && without_port(registered).is_some_and(|one| without_port(sent) == Some(one))
    };
    app.redirect_addresses.iter().any(own)
}

/// The two sides of the port in an address on this machine. None for any other address.
fn without_port(address: &str) -> Option<(&str, &str)> {
    THIS_MACHINE.iter().find_map(|machine| {
        let rest = address.strip_prefix(machine)?;
        let after = match rest.strip_prefix(':') {
            Some(port) => {
                let after = port.trim_start_matches(|letter: char| letter.is_ascii_digit());
                port.strip_suffix(after)?.parse::<u16>().ok()?;
                after
            }
            None => rest,
        };
        (after.is_empty() || after.starts_with(['/', '?'])).then_some((*machine, after))
    })
}

/// The way back to an app, for an address that [`is_allowed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Back {
    pub address: String,
    /// The app's own, given back as it came.
    pub state: Option<String>,
    pub issuer: String,
}

impl Back {
    /// The address with an answer on it. Every answer says which issuer it is from, so that an app
    /// that uses several does not take one's for another's (RFC 9207).
    pub fn with(&self, answer: &[(&str, &str)]) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.extend_pairs(answer);
        if let Some(state) = &self.state {
            query.append_pair("state", state);
        }
        query.append_pair("iss", &self.issuer);
        joined(&self.address, &query.finish())
    }
}

fn joined(address: &str, query: &str) -> String {
    let joint = match address.split_once('?') {
        None => "?",
        Some((_, "")) => "",
        Some(_) => "&",
    };
    format!("{address}{joint}{query}")
}

/// Where someone goes back to who signed out by way of an app, if the app has registered it: compared
/// as the text it is, for every app. The app gets its `state` back and nothing else.
pub fn after_sign_out(app: &ConnectedApp, sent: &str, state: Option<&str>) -> Option<String> {
    let address = app.logout_addresses.iter().find(|own| *own == sent)?;
    let Some(state) = state else {
        return Some(address.clone());
    };
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.append_pair("state", state);
    Some(joined(address, &query.finish()))
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{AppId, Mention, OrganizationId};
    use proptest::prelude::*;
    use url::Url;

    use super::*;

    fn app(registered: &[&str], public: bool) -> ConnectedApp {
        ConnectedApp {
            app: Mention {
                id: AppId::new(),
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            owner: OrganizationId::new(),
            client_id: "wiki".to_owned(),
            secret: (!public).then_some([0; 32]),
            pkce_required: true,
            redirect_addresses: registered.iter().map(|one| (*one).to_owned()).collect(),
            logout_addresses: Vec::new(),
            groups_in_id_token: false,
            offline_access: false,
        }
    }

    const REGISTERED: &str = "https://wiki.example.com/callback";

    /// Refusal R1. Each differs from what is registered in one thing.
    #[test]
    fn an_address_that_is_not_exactly_registered_is_refused() {
        for public in [false, true] {
            let app = app(&[REGISTERED, "https://wiki.example.com/other?a=b"], public);
            assert!(is_allowed(&app, REGISTERED));
            assert!(is_allowed(&app, "https://wiki.example.com/other?a=b"));
            for sent in [
                "",
                "https://wiki.example.com",
                "https://wiki.example.com/",
                "https://wiki.example.com/callback/",
                "https://wiki.example.com/callback?",
                "https://wiki.example.com/callback?a=b",
                "https://wiki.example.com/callback#",
                "https://wiki.example.com/callback/../other",
                "https://wiki.example.com/Callback",
                "https://wiki.example.com/%63allback",
                "https://wiki.example.com//callback",
                "https://WIKI.example.com/callback",
                "https://wiki.example.com:443/callback",
                "https://wiki.example.com:8443/callback",
                "https://wiki.example.com./callback",
                "http://wiki.example.com/callback",
                "//wiki.example.com/callback",
                "/callback",
                "https:wiki.example.com/callback",
                "https:///wiki.example.com/callback",
                "https:\\\\wiki.example.com\\callback",
                "https://other.example.com/callback",
                "https://wiki.example.com@other.example.com/callback",
                "https://robin@wiki.example.com/callback",
                "https://other.example.com\\@wiki.example.com/callback",
                "https://wiki.example.com.other.example.com/callback",
                "https://notwiki.example.com/callback",
                " https://wiki.example.com/callback",
                "https://wiki.example.com/callback ",
                "https://wiki.example.com/callback\n",
                "https://wiki.example.com/other",
                "https://wiki.example.com/other?a=c",
                "javascript:alert(1)",
            ] {
                assert!(!is_allowed(&app, sent), "{sent:?}");
            }
        }
    }

    #[test]
    fn only_the_port_on_this_machine_and_only_of_an_app_there_is_free() {
        let registered = [
            "http://127.0.0.1/callback",
            "http://[::1]:8000?a",
            "http://localhost:3000/",
        ];
        let native = app(&registered, true);
        for sent in [
            "http://127.0.0.1/callback",
            "http://127.0.0.1:1/callback",
            "http://127.0.0.1:65535/callback",
            "http://[::1]?a",
            "http://[::1]:49152?a",
        ] {
            assert!(is_allowed(&native, sent), "{sent}");
        }
        for sent in [
            "http://127.0.0.1:65536/callback",
            "http://127.0.0.1:/callback",
            "http://127.0.0.1:+80/callback",
            "http://127.0.0.1:80",
            "http://127.0.0.1:80/other",
            "http://127.0.0.1:80callback",
            "http://127.0.0.1:80@other.example.com/callback",
            "http://127.0.0.1.example.com/callback",
            "http://127.0.0.1@other.example.com/callback",
            "http://127.0.0.2:80/callback",
            "https://127.0.0.1:80/callback",
            "http://[::1]:80/callback",
            "http://[::2]:80?a",
            "http://localhost:3001/",
            "http://localhost/",
        ] {
            assert!(!is_allowed(&native, sent), "{sent}");
        }
        let with_secret = app(&registered, false);
        assert!(is_allowed(&with_secret, "http://127.0.0.1/callback"));
        assert!(!is_allowed(&with_secret, "http://127.0.0.1:1/callback"));
    }

    /// Refusal R7. Each differs from what is registered in one thing.
    #[test]
    fn after_signing_out_someone_goes_only_to_an_address_that_is_registered_for_it() {
        for public in [false, true] {
            let app = ConnectedApp {
                logout_addresses: vec![
                    "https://wiki.example.com/bye".to_owned(),
                    "https://wiki.example.com/bye?a=b".to_owned(),
                    "http://127.0.0.1/bye".to_owned(),
                ],
                ..app(&[REGISTERED], public)
            };
            let back = |sent, state| after_sign_out(&app, sent, state);
            for (sent, state, whole) in [
                (
                    "https://wiki.example.com/bye",
                    None,
                    "https://wiki.example.com/bye",
                ),
                (
                    "https://wiki.example.com/bye",
                    Some("a&b=c#"),
                    "https://wiki.example.com/bye?state=a%26b%3Dc%23",
                ),
                (
                    "https://wiki.example.com/bye?a=b",
                    Some("x"),
                    "https://wiki.example.com/bye?a=b&state=x",
                ),
            ] {
                assert_eq!(back(sent, state).as_deref(), Some(whole));
            }
            for sent in [
                "",
                // Where a sign-in goes back to is another list.
                REGISTERED,
                "https://wiki.example.com/bye/",
                "https://wiki.example.com/bye?",
                "https://wiki.example.com/bye?a=c",
                "https://wiki.example.com/bye#",
                "https://wiki.example.com/Bye",
                "https://WIKI.example.com/bye",
                "http://wiki.example.com/bye",
                "https://wiki.example.com:443/bye",
                "https://other.example.com/bye",
                "https://wiki.example.com@other.example.com/bye",
                // Nor is the port free, not even for an app without a secret.
                "http://127.0.0.1:8000/bye",
                "//wiki.example.com/bye",
                " https://wiki.example.com/bye",
            ] {
                assert_eq!(back(sent, None), None, "{sent:?}");
                assert_eq!(back(sent, Some("x")), None, "{sent:?}");
            }
        }
    }

    #[test]
    fn an_answer_is_added_to_the_address_and_names_the_issuer() {
        let back = |address: &str, state: Option<&str>| Back {
            address: address.to_owned(),
            state: state.map(str::to_owned),
            issuer: "https://login.example.com".to_owned(),
        };
        let iss = "iss=https%3A%2F%2Flogin.example.com";
        let answer = [("code", "a b")];
        for (address, state, whole) in [
            (REGISTERED, None, format!("{REGISTERED}?code=a+b&{iss}")),
            (
                REGISTERED,
                Some("x&code=y#"),
                format!("{REGISTERED}?code=a+b&state=x%26code%3Dy%23&{iss}"),
            ),
            (
                "https://a.example.com?b=c",
                None,
                format!("https://a.example.com?b=c&code=a+b&{iss}"),
            ),
            (
                "https://a.example.com?",
                None,
                format!("https://a.example.com?code=a+b&{iss}"),
            ),
            (
                "com.example.app:/callback",
                None,
                format!("com.example.app:/callback?code=a+b&{iss}"),
            ),
        ] {
            assert_eq!(back(address, state).with(&answer), whole);
        }
    }

    /// Pieces that addresses are made of and that have fooled others.
    fn piece() -> impl Strategy<Value = &'static str> {
        prop::sample::select(vec![
            "http://",
            "https://",
            "127.0.0.1",
            "[::1]",
            "localhost",
            "wiki.example.com",
            "other.example.com",
            ":",
            ":80",
            ":8080",
            ":0",
            "/",
            "//",
            "/callback",
            "?",
            "?a=b",
            "#",
            "@",
            "\\",
            ".",
            "..",
            "%2f",
            "%00",
            " ",
            "\t",
            "\n",
            "é",
        ])
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4000))]

        /// Whatever is allowed goes to the same place as what was registered, by the rules that
        /// browsers read addresses with.
        #[test]
        fn what_is_allowed_leads_to_where_it_is_registered(
            pieces in prop::collection::vec(piece(), 0..7),
            public in any::<bool>(),
        ) {
            let sent = pieces.concat();
            let registered = [
                "http://127.0.0.1/callback", "http://[::1]:80?a=b", "https://wiki.example.com/callback",
            ];
            if is_allowed(&app(&registered, public), &sent) {
                let there = Url::parse(&sent).unwrap();
                let same = registered.iter().any(|one| {
                    let one = Url::parse(one).unwrap();
                    one.scheme() == there.scheme() && one.host() == there.host()
                        && one.path() == there.path() && one.query() == there.query()
                        && (one.port() == there.port() || public && one.scheme() == "http")
                });
                prop_assert!(same && there.username().is_empty() && there.fragment().is_none());
            }
        }

        /// Without the exception for an app on this machine, only the very same text is allowed.
        #[test]
        fn an_app_with_a_secret_gets_nothing_but_what_is_registered(
            registered in prop::collection::vec(piece(), 1..5),
            sent in prop::collection::vec(piece(), 1..5),
        ) {
            let (registered, sent) = (registered.concat(), sent.concat());
            let allowed = is_allowed(&app(&[&registered], false), &sent);
            prop_assert_eq!(allowed, registered == sent);
        }

        #[test]
        fn every_port_is_free_for_an_app_on_this_machine(port in any::<u16>(), before in any::<u16>()) {
            let registered = format!("http://127.0.0.1:{before}/callback");
            let sent = format!("http://127.0.0.1:{port}/callback");
            prop_assert!(is_allowed(&app(&[&registered], true), &sent));
            let elsewhere = format!("http://127.0.0.1:{port}/callback2");
            prop_assert!(!is_allowed(&app(&[&registered], true), &elsewhere));
        }

        /// An app reads back exactly what it sent, and nothing in it becomes another parameter.
        #[test]
        fn a_state_comes_back_as_it_was_sent(state in "\\PC{1,40}") {
            let back = Back {
                address: "https://wiki.example.com/callback?a=b".to_owned(),
                state: Some(state.clone()),
                issuer: "https://login.example.com".to_owned(),
            };
            let there = Url::parse(&back.with(&[("code", "c")])).unwrap();
            let read: Vec<(String, String)> = there.query_pairs().into_owned().collect();
            let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
            prop_assert_eq!(read, vec![
                pair("a", "b"), pair("code", "c"), pair("state", &state),
                pair("iss", "https://login.example.com"),
            ]);
        }
    }
}
