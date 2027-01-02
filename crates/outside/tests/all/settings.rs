//! What an admin types, and Google.

use hallkeep_outside::{Asked, Fault, Kind, Login, OnlyWith, Said, Secret};
use serde_json::{Value, json};
use time::Duration;
use url::Url;

use crate::fake::{Fake, ISSUER, OUR_SECRET, RETURNS_TO, US};

fn set_up(kind: Kind, client_id: &str, secret: &str) -> Result<Login, Fault> {
    let returns_to = Url::parse(RETURNS_TO).unwrap();
    Login::new(kind, client_id, Secret::new(secret), returns_to)
}

fn at(issuer: &str, only: Option<OnlyWith>) -> Kind {
    Kind::OpenId {
        issuer: issuer.to_owned(),
        only,
    }
}

#[test]
fn what_an_admin_types_is_looked_at_before_anybody_is_asked() {
    for good in [
        ISSUER,
        "https://login.example.com",
        "https://login.example.com:8443/a/",
    ] {
        assert_eq!(set_up(at(good, None), US, OUR_SECRET).err(), None, "{good}");
    }
    for unfit in [
        "",
        "login.example.com",
        "http://login.example.com",
        "https://",
        "https://a@login.example.com",
        "https://a:b@login.example.com",
        "https://login.example.com?",
        "https://login.example.com?a=b",
        "https://login.example.com#",
        "https://login.example.com#a",
        " https://login.example.com",
        "https://login.example.com/\u{430}",
        "https://login.example.com/a b",
        "file:///etc/passwd",
    ] {
        let fault = set_up(at(unfit, None), US, OUR_SECRET).err();
        assert_eq!(fault, Some(Fault::UnfitIssuer), "{unfit}");
    }
    for capitals in [
        "https://Login.example.com",
        "HTTPS://login.example.com",
        "Https://login.example.com/of/People",
        "https://LOGIN.EXAMPLE.COM:8443/of/People",
    ] {
        let fault = set_up(at(capitals, None), US, OUR_SECRET).err();
        assert_eq!(fault, Some(Fault::HostInCapitals), "{capitals}");
    }
    for known in [
        "https://accounts.google.com",
        "https://github.com/login/oauth",
        "https://github.com/login/oauth/",
    ] {
        let fault = set_up(at(known, None), US, OUR_SECRET).err();
        assert_eq!(fault, Some(Fault::KnownByName), "{known}");
    }
    let long = "a".repeat(2049);
    for (client_id, secret) in [
        ("", OUR_SECRET),
        (US, ""),
        ("a b", OUR_SECRET),
        (US, "a\nb"),
        (US, " pasted-with-a-space"),
        (long.as_str(), OUR_SECRET),
    ] {
        let fault = set_up(Kind::GitHub, client_id, secret).err();
        assert_eq!(fault, Some(Fault::UnfitClient));
    }
    for (claim, is) in [
        ("", "a"),
        ("a", ""),
        ("a b", "a"),
        ("a", "a\n"),
        ("a", long.as_str()),
    ] {
        let only = OnlyWith {
            claim: claim.to_owned(),
            is: is.to_owned(),
        };
        let fault = set_up(at(ISSUER, Some(only)), US, OUR_SECRET).err();
        assert_eq!(fault, Some(Fault::UnfitClaim));
    }
}

#[tokio::test]
async fn a_server_that_ends_in_a_slash_is_asked_at_one() {
    let mut fake = Fake::honest();
    fake.document["issuer"] = json!(format!("{ISSUER}/"));
    let login = set_up(at(&format!("{ISSUER}/"), None), US, OUR_SECRET).unwrap();
    let server = login.look_up(&fake, crate::fake::NOW).await.unwrap();
    assert_eq!(server.told().issuer, format!("{ISSUER}/"));
    let first = &fake.was_asked()[0];
    assert_eq!(first, "/of/northwind/.well-known/openid-configuration");
}

/// An admin who tries it sees whether that server says who it is when it sends somebody back.
#[tokio::test]
async fn an_admin_is_shown_what_a_server_says_of_itself() {
    let mut fake = Fake::honest();
    for names_itself in [true, false] {
        fake.document["authorization_response_iss_parameter_supported"] = json!(names_itself);
        let server = Fake::login()
            .look_up(&fake, crate::fake::NOW)
            .await
            .unwrap();
        assert_eq!(server.told().names_itself, names_itself);
        let algorithms: Vec<_> = server
            .told()
            .algorithms
            .iter()
            .map(|one| one.as_str())
            .collect();
        assert_eq!(algorithms, ["RS256", "PS256", "ES256"]);
    }
}

#[tokio::test]
async fn what_a_server_cannot_say_is_not_asked() {
    let fake = Fake::honest();
    let recent = Asked {
        no_longer_ago: Some(Duration::ZERO),
        ..Asked::default()
    };
    let way = |way: &str| Asked {
        in_one_of: vec![way.to_owned()],
        ..Asked::default()
    };
    let github = Fake::login_with(Kind::GitHub);
    for asked in [recent.clone(), way("two")] {
        let trip = fake.sets_off(&github, asked).await;
        assert_eq!(trip.err(), Some(Fault::CannotSay));
    }
    let before = Asked {
        no_longer_ago: Some(-Duration::SECOND),
        ..Asked::default()
    };
    // Two in one would be read as either.
    for asked in [way("two three"), way(""), before] {
        let trip = fake.sets_off(&Fake::login(), asked).await;
        assert_eq!(trip.err(), Some(Fault::CannotSay));
    }
    for (choose, both) in [(false, "login"), (true, "login+select_account")] {
        let anew = Asked {
            choose,
            ..recent.clone()
        };
        let trip = fake.sets_off(&Fake::login(), anew).await.unwrap();
        let both = format!("&prompt={both}&max_age=0");
        assert!(trip.address.as_str().contains(&both), "{}", trip.address);
    }
    let choose = Asked {
        choose: true,
        ..Asked::default()
    };
    let trip = fake.sets_off(&github, choose).await.unwrap();
    assert!(trip.address.as_str().contains("&prompt=select_account"));
}

/// Google as its published pages and its document have it, on 2026-12-27.
pub async fn at_google(fake: &mut Fake, only_domain: Option<&str>) -> Result<Said, Fault> {
    let document = json!({
        "issuer": "https://accounts.google.com",
        "authorization_endpoint": "https://accounts.google.com/o/oauth2/v2/auth",
        "token_endpoint": "https://login.example.com/token",
        "userinfo_endpoint": "https://openidconnect.googleapis.com/v1/userinfo",
        "jwks_uri": "https://login.example.com/keys",
        "response_types_supported": ["code", "token", "id_token", "none"],
        "response_modes_supported": ["query", "fragment", "form_post"],
        "id_token_signing_alg_values_supported": ["RS256"],
        "token_endpoint_auth_methods_supported": ["client_secret_post", "client_secret_basic"],
        "code_challenge_methods_supported": ["plain", "S256"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "authorization_response_iss_parameter_supported": true,
    });
    let at = "https://accounts.google.com/.well-known/openid-configuration";
    fake.instead.insert(at, Ok((200, document.to_string())));
    let login = Fake::login_with(Kind::Google {
        only_domain: only_domain.map(str::to_owned),
    });
    fake.signs_in(&login, Asked::default()).await
}

fn google() -> Fake {
    let mut fake = Fake::honest();
    fake.claims["iss"] = json!("https://accounts.google.com");
    fake.claims["azp"] = json!(US);
    fake.claims["email_verified"] = json!("true");
    fake
}

#[tokio::test]
async fn google_writes_its_name_in_two_ways_and_is_one() {
    for name in ["https://accounts.google.com", "accounts.google.com"] {
        let mut fake = google();
        fake.claims["iss"] = json!(name);
        let said = at_google(&mut fake, None).await.unwrap();
        assert_eq!(said.who().issuer(), "https://accounts.google.com");
        let address = said.claims().unwrap().addresses[0].as_they_say();
        assert!(address.they_call_it_verified);
    }
    for name in [
        "http://accounts.google.com",
        "accounts.google.com.example.net",
        ISSUER,
    ] {
        let mut fake = google();
        fake.claims["iss"] = json!(name);
        let said = at_google(&mut fake, None).await;
        assert_eq!(said.err(), Some(Fault::AnotherName), "{name}");
    }
    // Any other server has one name.
    let mut fake = Fake::honest();
    fake.claims["iss"] = json!("accounts.google.com");
    let said = fake.signs_in(&Fake::login(), Asked::default()).await;
    assert_eq!(said.err(), Some(Fault::AnotherName));
}

#[tokio::test]
async fn a_company_at_google_is_told_by_what_google_signed() {
    let mut fake = google();
    fake.claims["hd"] = json!("example.com");
    at_google(&mut fake, Some("Example.com")).await.unwrap();
    assert_eq!(fake.began.lock().unwrap()["hd"], "example.com");
    for other in [json!("example.net"), json!(["example.com"]), Value::Null] {
        // Their address is of that domain all the same.
        let mut fake = google();
        fake.claims["hd"] = other.clone();
        let said = at_google(&mut fake, Some("example.com")).await;
        assert_eq!(said.err(), Some(Fault::NotForThisAccount), "{other}");
    }
    at_google(&mut google(), None).await.unwrap();
}

/// An admin sees what to type in place of what they typed.
#[tokio::test]
async fn a_server_that_is_another_issuer_is_shown_by_the_name_it_gives() {
    for (named, shown) in [
        (json!(format!("{ISSUER}/")), Some(format!("{ISSUER}/"))),
        (
            json!("https://a.example.net"),
            Some("https://a.example.net".to_owned()),
        ),
        (json!("https://a.example.net/\u{202e}moc"), None),
        (json!("a".repeat(400)), None),
    ] {
        let mut fake = Fake::honest();
        fake.document["issuer"] = named;
        let why = Fake::login()
            .look_up(&fake, crate::fake::NOW)
            .await
            .unwrap_err();
        assert_eq!(why.fault, Fault::AnotherIssuer);
        assert_eq!(why.names.map(|names| names.as_they_say().clone()), shown);
    }
    // Only then: a document with another fault is not quoted.
    let mut fake = Fake::honest();
    fake.document["token_endpoint"] = Value::Null;
    let why = Fake::login()
        .look_up(&fake, crate::fake::NOW)
        .await
        .unwrap_err();
    assert_eq!((why.fault, why.names.is_none()), (Fault::CannotDo, true));
}

/// Anybody can write the one kind there themselves, and every token of that server has the other.
#[test]
fn a_condition_that_strangers_meet_is_refused() {
    for claim in [
        "email",
        "email_verified",
        "name",
        "given_name",
        "nickname",
        "preferred_username",
        "picture",
        "profile",
        "website",
        "phone_number",
        "address",
        "zoneinfo",
        "locale",
        "updated_at",
        "iss",
        "aud",
        "azp",
        "sub",
        "exp",
        "iat",
        "nonce",
        "acr",
        "amr",
        "sid",
        "ver",
    ] {
        let only = OnlyWith {
            claim: claim.to_owned(),
            is: "northwind".to_owned(),
        };
        let fault = set_up(at(ISSUER, Some(only)), US, OUR_SECRET).err();
        assert_eq!(fault, Some(Fault::UnfitClaim), "{claim}");
    }
    for claim in ["hd", "tid", "company", "https://example.com/company"] {
        let only = OnlyWith {
            claim: claim.to_owned(),
            is: "northwind".to_owned(),
        };
        let fault = set_up(at(ISSUER, Some(only)), US, OUR_SECRET).err();
        assert_eq!(fault, None, "{claim}");
    }
}

#[test]
fn an_address_of_microsofts_for_everybody_is_refused() {
    for shared in [
        "common/v2.0",
        "organizations/v2.0",
        "consumers/v2.0",
        "Common/v2.0/",
        "/common",
        "9188040d-6c67-4c5b-b112-36a304b66dad/v2.0",
        "9188040D-6C67-4C5B-B112-36A304B66DAD/v2.0/",
    ] {
        let issuer = format!("https://login.microsoftonline.com/{shared}");
        let fault = set_up(at(&issuer, None), US, OUR_SECRET).err();
        assert_eq!(fault, Some(Fault::SharedAddress), "{shared}");
    }
    for own in [
        "https://sts.windows.net/9188040d-6c67-4c5b-b112-36a304b66dad/",
        "https://LOGIN.microsoftonline.com/common",
    ] {
        let fault = set_up(at(own, None), US, OUR_SECRET).err();
        assert_eq!(fault, Some(Fault::SharedAddress), "{own}");
    }
    for fits in [
        "https://login.microsoftonline.com/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d09/v2.0",
        "https://login.example.com/common",
    ] {
        assert_eq!(set_up(at(fits, None), US, OUR_SECRET).err(), None, "{fits}");
    }
}
