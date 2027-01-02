//! GitHub, as its published pages had it on 2026-12-27. Nobody has signed in to the real one.

use hallkeep_outside::{Asked, Fault, Kind, NotSent, Said};
use serde_json::{Value, json};

use crate::fake::{Fake, NOW, RETURNS_TO, US};

const PERSON: &str = "https://api.github.com/user";
const ADDRESSES: &str = "https://api.github.com/user/emails?per_page=100";

pub fn person() -> Value {
    json!({ "login": "robin-vega", "id": 5_000_042, "type": "User", "name": "Robin Vega", "email": null })
}

pub fn github(person: &Value) -> Fake {
    let mut fake = Fake::honest();
    fake.exchanged.1 =
        json!({ "access_token": "their-token", "scope": "user:email", "token_type": "bearer" });
    fake.instead.insert(PERSON, Ok((200, person.to_string())));
    let addresses = json!([
        { "email": "robin@example.com", "primary": true, "verified": true, "visibility": "private" },
        { "email": "vega@example.net", "primary": false, "verified": false, "visibility": null },
    ]);
    fake.instead
        .insert(ADDRESSES, Ok((200, addresses.to_string())));
    fake
}

async fn signs_in(fake: &Fake) -> Result<Said, Fault> {
    let login = Fake::login_with(Kind::GitHub);
    fake.signs_in(&login, Asked::default()).await
}

#[tokio::test]
async fn somebody_signs_in_with_github() {
    let fake = github(&person());
    let said = signs_in(&fake).await.unwrap();
    assert_eq!(said.who().subject(), "5000042");
    assert_eq!(said.who().issuer(), "https://github.com/login/oauth");
    assert_eq!(said.signed_in_at(), None);
    assert_eq!(said.came_back_to().as_str(), RETURNS_TO);
    let claims = said.claims().unwrap();
    assert_eq!(claims.name.as_ref().unwrap().as_they_say(), "Robin Vega");
    let addresses: Vec<_> = claims
        .addresses
        .iter()
        .map(|one| one.as_they_say())
        .collect();
    assert_eq!(addresses.len(), 2);
    assert!(addresses[0].they_call_it_verified && addresses[0].is_main);
    assert!(!addresses[1].they_call_it_verified && !addresses[1].is_main);

    let asked = fake.asked.lock().unwrap();
    let went: Vec<_> = asked.iter().map(|asks| asks.address.as_str()).collect();
    let exchange = "https://github.com/login/oauth/access_token";
    assert_eq!(went, [exchange, PERSON, ADDRESSES]);
    assert_eq!(asked[0].form["client_id"], US);
    assert_eq!(
        asked[1].authorization.as_deref(),
        Some("Bearer their-token")
    );

    let began = fake.began.lock().unwrap();
    assert_eq!(began["scope"], "user:email");
    assert_eq!(began["code_challenge_method"], "S256");
    assert!(!began.contains_key("nonce"));
}

/// A name that somebody gave up can be another's tomorrow. The number is theirs for good.
#[tokio::test]
async fn the_number_is_who_somebody_is_at_github_and_never_the_name() {
    let robin = signs_in(&github(&person())).await.unwrap();
    let mut renamed = person();
    renamed["login"] = json!("somebody-new");
    assert!(signs_in(&github(&renamed)).await.unwrap().who() == robin.who());
    let mut another = person();
    another["id"] = json!(6_000_000);
    assert!(signs_in(&github(&another)).await.unwrap().who() != robin.who());
    for no_number in [
        json!("5000042"),
        json!(0),
        json!(-1),
        json!(5000042.0),
        Value::Null,
    ] {
        let mut nobody = person();
        nobody["id"] = no_number.clone();
        let said = signs_in(&github(&nobody)).await;
        assert_eq!(said.err(), Some(Fault::Nobody), "{no_number}");
    }
}

#[tokio::test]
async fn a_no_from_github_comes_with_the_number_of_a_yes() {
    for (error, fault) in [
        ("bad_verification_code", Fault::Over),
        ("incorrect_client_credentials", Fault::ClientRefused),
        ("redirect_uri_mismatch", Fault::ReturnAddressRefused),
        ("unverified_user_email", Fault::TheyRefused),
    ] {
        let mut fake = github(&person());
        fake.exchanged = (
            200,
            json!({ "error": error, "error_description": "<b>No</b>" }),
        );
        assert_eq!(signs_in(&fake).await.err(), Some(fault), "{error}");
    }
}

/// Without the answer to whose the token is there is no sign-in. Without their addresses there is one.
#[tokio::test]
async fn what_github_does_not_say_is_told_apart() {
    for (answer, fault) in [
        (Err(NotSent::NoAnswer), Fault::NoAnswer),
        (Ok((503, String::new())), Fault::NoAnswer),
        (Ok((401, "{}".to_owned())), Fault::Unreadable),
        (Ok((200, "[]".to_owned())), Fault::Unreadable),
        (
            Ok((200, r#"{"id": 1, "id": 5000042}"#.to_owned())),
            Fault::Unreadable,
        ),
    ] {
        let mut fake = github(&person());
        fake.instead.insert(PERSON, answer);
        assert_eq!(signs_in(&fake).await.err(), Some(fault));
    }
    for (answer, fault) in [
        (Err(NotSent::NoAnswer), Fault::NoAnswer),
        // Somebody who did not let us see them.
        (
            Ok((404, r#"{"message": "Not Found"}"#.to_owned())),
            Fault::AddressesRefused,
        ),
        // A GitHub App that was not given the permission.
        (
            Ok((
                403,
                r#"{"message": "Resource not accessible by integration"}"#.to_owned(),
            )),
            Fault::AddressesRefused,
        ),
        (Ok((418, "{}".to_owned())), Fault::Unreadable),
        (Ok((200, "{}".to_owned())), Fault::Unreadable),
    ] {
        let mut fake = github(&person());
        fake.instead.insert(ADDRESSES, answer);
        let said = signs_in(&fake).await.unwrap();
        assert_eq!(said.who().subject(), "5000042");
        assert_eq!(said.claims().err(), Some(fault));
    }
    let mut fake = github(&person());
    let odd = r#"[7, {"email": 7}, {"email": ""}, {"email": "a@example.com", "verified": "true"}]"#;
    fake.instead.insert(ADDRESSES, Ok((200, odd.to_owned())));
    let said = signs_in(&fake).await.unwrap();
    let addresses = &said.claims().unwrap().addresses;
    assert_eq!(addresses.len(), 1);
    assert!(!addresses[0].as_they_say().they_call_it_verified);
}

/// GitHub is not asked what it is, and what is known of it is never old for long.
#[tokio::test]
async fn github_is_known_beforehand() {
    let fake = github(&person());
    let login = Fake::login_with(Kind::GitHub);
    let server = login.look_up(&fake, NOW).await.unwrap();
    assert!(fake.was_asked().is_empty());
    assert!(!server.told().names_itself);
    let address = server.told().authorization.as_str();
    assert_eq!(address, "https://github.com/login/oauth/authorize");
}
