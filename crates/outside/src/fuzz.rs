//! What the targets in `fuzz/` call: the readers of what a browser brings back and of what a server says,
//! with what has to hold whatever that is. Each panics when it does not.

use hallkeep_keys::token_half_hash;
use time::OffsetDateTime;
use url::Url;

use crate::json::Object;
use crate::said::{Claims, claimed};
use crate::{
    Algorithm, Asked, Begun, Browser, Fault, Kind, LONGEST_CLAIM, LONGEST_SUBJECT, Login,
    MOST_ADDRESSES, MOST_KEYS, Returned, Secret, Server, signature, token,
};

const ISSUER: &str = "https://login.example.com";
const US: &str = "hallkeep";
const ACCESS_TOKEN: &str = "their-token";
const DOCUMENT: &str = r#"{"issuer":"https://login.example.com","authorization_endpoint":"https://login.example.com/authorize?a=b","token_endpoint":"https://login.example.com/token","userinfo_endpoint":"https://login.example.com/userinfo","jwks_uri":"https://login.example.com/keys","id_token_signing_alg_values_supported":["RS256","ES256"],"authorization_response_iss_parameter_supported":true}"#;
/// The one of RFC 7515, A.3. Its other half is published, and no token here was signed with it.
const KEYS: &str = r#"{"keys":[{"kty":"EC","crv":"P-256","kid":"first","x":"f83OJ3D2xF1Bg8vub9tLe1gHMzV76e8Tus9uPHvRVEU","y":"x_FEzRu9m36HLN_tue659LNpXW6pCyStikYjKIWI5a0"}]}"#;

fn now() -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + time::Duration::days(20_000)
}

struct Began {
    login: Login,
    server: Server,
    begun: Begun,
    browser: Browser,
    state: String,
}

fn began() -> Result<Began, Fault> {
    let returns_to = Url::parse("https://id.example.org/back").map_err(|_| Fault::UnfitAddress)?;
    let kind = Kind::OpenId {
        issuer: ISSUER.to_owned(),
        only: None,
    };
    let login = Login::new(kind, US, Secret::new("a-secret"), returns_to)?;
    let document = Object::read(DOCUMENT.as_bytes()).ok_or(Fault::NotOpenId)?;
    let server = Server::read(&document, ISSUER, now())?;
    let browser = Browser::of("a cookie")?;
    let (address, begun) = login.begin(&server, Asked::default(), browser, now())?;
    let state = address.query_pairs().find(|(name, _)| name == "state");
    let state = state.ok_or(Fault::Library)?.1.into_owned();
    Ok(Began {
        login,
        server,
        begun,
        browser,
        state,
    })
}

/// The query that somebody comes back with. `STATE` in it stands for what they were sent with.
pub fn coming_back(sent: &str) {
    let began = began();
    assert!(began.is_ok());
    let Ok(began) = began else { return };
    let Ok(returned) = Returned::read(&sent.replace("STATE", &began.state)) else {
        return;
    };
    let is_ours = returned.by() == began.begun.by();
    let back = began
        .begun
        .back(returned, &began.login, &began.server, began.browser, now());
    match back {
        Ok(back) => assert!(is_ours && sent.contains("STATE") && !back.code.is_empty()),
        Err(fault) => assert!(is_ours || fault == Fault::Over),
    }
}

/// What a server says of itself, and its keys.
pub fn told(sent: &str) {
    let Some(read) = Object::read(sent.as_bytes()) else {
        return;
    };
    if let Ok(keys) = signature::keys(&read, &Algorithm::ALL) {
        assert!(keys.len() <= MOST_KEYS);
    }
    let Ok(server) = Server::read(&read, ISSUER, now()) else {
        return;
    };
    let told = server.told();
    assert_eq!(told.issuer, ISSUER);
    assert!(!told.algorithms.is_empty());
    let addresses = [told.authorization, told.token].into_iter();
    for address in addresses.chain(told.userinfo) {
        assert_eq!(address.scheme(), "https");
        assert!(address.username().is_empty() && address.password().is_none());
        assert!(address.fragment().is_none());
    }
    // Whatever stands in it already, what we send is there once.
    let began = began();
    assert!(began.is_ok());
    let Ok(began) = began else { return };
    let sent_to = began
        .login
        .begin(&server, Asked::default(), began.browser, now());
    assert!(sent_to.is_ok());
    let Ok((address, _)) = sent_to else { return };
    for name in [
        "state",
        "nonce",
        "redirect_uri",
        "client_id",
        "scope",
        "code_challenge",
    ] {
        let ours = address.query_pairs().filter(|(is, _)| is == name);
        assert_eq!(ours.count(), 1, "{name}");
    }
}

/// A token that nobody signed, and one that says this and was signed. `NONCE` in it stands for what belongs
/// there, and `HALF` too.
pub fn id_token(sent: &str) {
    let keys = Object::read(KEYS.as_bytes()).ok_or(Fault::Library);
    let keys = keys.and_then(|keys| signature::keys(&keys, &Algorithm::ALL));
    assert_eq!(keys.as_ref().map(Vec::len), Ok(1));
    let keys = keys.unwrap_or_default();
    assert!(signature::claims(sent, &keys).is_err());

    let began = began();
    assert!(began.is_ok());
    let Ok(began) = began else { return };
    let half = token_half_hash(ACCESS_TOKEN);
    let nonce = &began.begun.nonce;
    let says = sent.replace("NONCE", nonce).replace("HALF", &half);
    let Some(says) = Object::read(says.as_bytes()) else {
        return;
    };
    let claims = Claims::of(&says);
    assert!(claims.addresses.len() <= MOST_ADDRESSES);
    let name = claims.name.as_ref().map(|name| name.as_they_say());
    assert!(name.is_none_or(|name| (1..=LONGEST_CLAIM).contains(&name.chars().count())));
    let judged = token::judge(&says, &began.login, &began.begun, ACCESS_TOKEN, now());
    if let Ok((who, how, _)) = judged {
        assert!(sent.contains("NONCE"));
        assert_eq!(who.issuer(), ISSUER);
        assert!((1..=LONGEST_SUBJECT).contains(&who.subject().len()));
        assert_eq!(says.text("sub"), Some(who.subject()));
        let level = says.text("acr").and_then(claimed);
        assert_eq!(how.level.is_some(), level.is_some());
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::sample::{Index, select};

    use super::*;

    const RETURN: &str = "code=abc&state=STATE&iss=https%3A%2F%2Flogin.example.com";
    const TOKEN: &str = r#"{"iss":"https://login.example.com","sub":"Robin-0042","aud":["hallkeep","wiki"],"azp":"hallkeep","nonce":"NONCE","at_hash":"HALF","iat":1728000000,"exp":1728000300,"auth_time":1727999000,"acr":"two","amr":["pwd"],"name":"Robin Vega","email":"robin@example.com","email_verified":true}"#;

    type Changes = Vec<(Index, usize, String)>;

    fn changes() -> impl Strategy<Value = Changes> {
        let parts = vec![
            "",
            "\"",
            "\\",
            "{",
            "}",
            "[",
            "]",
            ",",
            ":",
            "null",
            "true",
            "-1",
            "1e999",
            "\\u0000",
            "\\ud800",
            "\"iss\":",
            "\"sub\":",
            "\"a\":1,",
            "%",
            "%00",
            "&",
            "=",
            "&iss=",
            "&code=",
            "&error=",
            "http:",
            "javascript:",
            "//",
            "@",
            "#",
            "?state=",
            "\0",
            "\u{202e}",
        ];
        let put_in = prop_oneof![select(parts).prop_map(str::to_owned), any::<String>()];
        prop::collection::vec((any::<Index>(), 0..12_usize, put_in), 0..4)
    }

    fn altered(document: &str, changes: &Changes) -> String {
        let mut letters: Vec<char> = document.chars().collect();
        for (at, length, put_in) in changes {
            let from = at.index(letters.len().max(1)).min(letters.len());
            let to = (from + length).min(letters.len());
            letters.splice(from..to, put_in.chars());
        }
        letters.into_iter().collect()
    }

    #[test]
    fn what_is_altered_here_is_taken_as_it_is() {
        let began = began().unwrap();
        let returned = Returned::read(&RETURN.replace("STATE", &began.state)).unwrap();
        let (login, server) = (&began.login, &began.server);
        let token = TOKEN.replace("NONCE", &began.begun.nonce);
        let token = token.replace("HALF", &token_half_hash(ACCESS_TOKEN));
        let says = Object::read(token.as_bytes()).unwrap();
        let judged = token::judge(&says, login, &began.begun, ACCESS_TOKEN, now());
        assert_eq!(judged.err(), None);
        let back = began
            .begun
            .back(returned, login, server, began.browser, now());
        assert_eq!(back.err(), None);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(5000))]

        #[test]
        fn an_altered_return_is_read_or_refused(changes in changes()) {
            coming_back(&altered(RETURN, &changes));
        }

        #[test]
        fn what_a_server_alters_of_itself_is_read_or_refused(changes in changes()) {
            told(&altered(DOCUMENT, &changes));
            told(&altered(KEYS, &changes));
        }

        #[test]
        fn an_altered_token_is_read_or_refused(changes in changes()) {
            id_token(&altered(TOKEN, &changes));
        }

        #[test]
        fn whatever_is_sent_is_read_or_refused(sent in any::<String>()) {
            coming_back(&sent);
            told(&sent);
            id_token(&sent);
        }
    }
}
