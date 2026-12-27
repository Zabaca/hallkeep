//! What the targets in `fuzz/` call: the parsers of what an app sends, with what has to hold whatever
//! that is. Each panics when it does not.

use axum::http::HeaderValue;
use hallkeep_core::{AppId, ConnectedApp, Mention, OrganizationId};
use url::Url;

use crate::parameters::Parameters;
use crate::redirect::{Back, after_sign_out, is_allowed};
use crate::sign_out;
use crate::token::{self, Credentials};
use crate::wanted::{self, Wanted};

const REGISTERED: [&str; 3] = [
    "https://wiki.example.com/callback",
    "http://127.0.0.1/callback",
    "http://[::1]:8000?a=b",
];

fn app(secret: bool) -> ConnectedApp {
    ConnectedApp {
        app: Mention {
            id: AppId::new(),
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        },
        owner: OrganizationId::new(),
        client_id: "wiki".to_owned(),
        secret: secret.then_some([0; 32]),
        pkce_required: false,
        redirect_addresses: REGISTERED.map(str::to_owned).to_vec(),
        logout_addresses: REGISTERED.map(str::to_owned).to_vec(),
        groups_in_id_token: false,
        profile_in_id_token: false,
        offline_access: true,
    }
}

/// The query of an authorization request, or its form.
pub fn authorize(sent: &str) {
    let sent = Parameters::read(sent.as_bytes(), wanted::PARAMETERS);
    for app in [app(true), app(false)] {
        let address = sent.get("redirect_uri").unwrap_or_default();
        if is_allowed(&app, address) {
            let back = Back {
                address: address.to_owned(),
                state: sent.get("state").map(str::to_owned),
                issuer: "https://login.example.com".to_owned(),
            };
            let to = back.with(&[("code", "c")]);
            assert!(HeaderValue::from_str(&to).is_ok());
            let host = Url::parse(&to)
                .ok()
                .and_then(|to| to.host_str().map(str::to_owned));
            let host = host.unwrap_or_default();
            assert!(["wiki.example.com", "127.0.0.1", "[::1]"].contains(&host.as_str()));
        }
        match Wanted::read(&sent, &app) {
            Ok(mut wanted) => {
                assert!(wanted.scopes.iter().any(|scope| scope == "openid"));
                // What is kept while the person signs in is short, and read again as it was.
                wanted.hint = None;
                let kept = serde_json::to_string(&wanted).unwrap_or_default();
                assert!(kept.len() < 10 * 1024, "{}", kept.len());
                assert_eq!(
                    serde_json::from_str::<Wanted>(&kept).ok(),
                    Some(wanted.clone())
                );
                // Refusal R5.
                assert!(app.secret.is_some() || wanted.challenge.is_some());
            }
            Err(wrong) => fits_the_standard(&wrong.detail),
        }
    }
}

/// The header `Authorization` on the first line, and the form of a token request on the rest.
pub fn token(sent: &str) {
    let (header, form) = sent.split_once('\n').unwrap_or(("", sent));
    let form = Parameters::read(form.as_bytes(), token::PARAMETERS);
    let header = HeaderValue::from_str(header).ok();
    let header = header.filter(|header| !header.is_empty());
    if let Err(wrong) = Credentials::read(&header, &form) {
        fits_the_standard(&wrong.detail);
    }
}

/// The query of a request to sign out, or its form. Refusal R7.
pub fn sign_out(sent: &str) {
    let sent = Parameters::read(sent.as_bytes(), sign_out::PARAMETERS);
    let address = sent.get("post_logout_redirect_uri").unwrap_or_default();
    let state = sent.get("state");
    let to = after_sign_out(&app(true), address, state);
    assert_eq!(to.is_some(), REGISTERED.contains(&address));
    let Some(to) = to else { return };
    assert!(HeaderValue::from_str(&to).is_ok());
    let read = Url::parse(&to).ok().zip(Url::parse(address).ok());
    assert!(read.is_some(), "{to}");
    let Some((to, registered)) = read else { return };
    assert_eq!(to.origin(), registered.origin());
    assert_eq!(to.path(), registered.path());
    let back = to.query_pairs().find(|(name, _)| name == "state");
    assert_eq!(back.as_ref().map(|(_, state)| state.as_ref()), state);
}

/// What may be in an `error_description` (RFC 6749, 5.2).
fn fits_the_standard(detail: &str) {
    let fits = |letter: char| matches!(letter, ' '..='~') && !matches!(letter, '"' | '\\');
    assert!(!detail.is_empty() && detail.chars().all(fits), "{detail}");
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    /// Whole parameters, broken ones, and anything at all.
    fn sent(names: &'static [&'static str]) -> impl Strategy<Value = String> {
        let value = prop_oneof![
            prop::sample::select(super::REGISTERED.to_vec()).prop_map(str::to_owned),
            prop::sample::select(vec!["code", "openid", "S256", "none", "{}", "0"])
                .prop_map(str::to_owned),
            "[A-Za-z0-9_-]{43}",
            "http://127.0.0.1[:0-9/a-z@?#]{0,12}",
            "[ -~]{0,20}",
            "\\PC{0,8}",
            "(%[0-9a-f]{2}){0,4}",
        ];
        let pair = (prop::sample::select(names), "=|", value);
        let pair = pair.prop_map(|(name, equals, value)| format!("{name}{equals}{value}"));
        prop::collection::vec(pair, 0..12).prop_map(|pairs| pairs.join("&"))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(5000))]

        #[test]
        fn whatever_is_sent_to_authorize_is_read_or_refused(sent in sent(crate::wanted::PARAMETERS)) {
            super::authorize(&sent);
        }

        #[test]
        fn whatever_is_sent_to_sign_out_leads_only_to_the_app(
            sent in sent(crate::sign_out::PARAMETERS),
        ) {
            super::sign_out(&sent);
        }

        #[test]
        fn whatever_is_sent_to_token_is_read_or_refused(
            header in "(Basic |Bearer |)[A-Za-z0-9+/=:]{0,20}|\\PC{0,20}",
            form in sent(crate::token::PARAMETERS),
        ) {
            super::token(&format!("{header}\n{form}"));
        }
    }
}
