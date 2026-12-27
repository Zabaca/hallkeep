//! What can be swapped for another's: the sign-in, the browser, the login, the server. And what is asked
//! again, and what is not.

use hallkeep_outside::{
    Asked, BEGUN_COUNTS_FOR, Begun, Browser, Fault, Kind, Login, Returned, SERVER_COUNTS_FOR,
    Secret, Whose,
};
use serde_json::json;
use time::Duration;
use url::Url;

use crate::fake::{
    A_STRANGERS, BROWSER, Fake, ISSUER, NOW, OUR_SECRET, RETURNS_TO, Signs, THEIRS, US, shown,
};

fn nothing() -> Asked {
    Asked::default()
}

fn login(issuer: &str, client_id: &str, returns_to: &str) -> Login {
    let kind = Kind::OpenId {
        issuer: issuer.to_owned(),
        only: None,
    };
    let returns_to = Url::parse(returns_to).unwrap();
    Login::new(kind, client_id, Secret::new(OUR_SECRET), returns_to).unwrap()
}

/// Refusal R11, and lie 4.
#[tokio::test]
async fn a_sign_in_is_finished_in_the_browser_that_began_it() {
    let fake = Fake::honest();
    let login = Fake::login();
    let trip = fake.sets_off(&login, nothing()).await.unwrap();
    let returned = Returned::read(&trip.query()).unwrap();
    let another = Browser::of("another cookie").unwrap();
    let back = trip
        .begun
        .back(returned, &login, &trip.server, another, NOW);
    assert_eq!(back.err(), Some(Fault::AnotherBrowser));
    assert!(!fake.was_asked().contains(&"/token".to_owned()));
    // Two that show no cookie are not the same one.
    assert_eq!(Browser::of("").err(), Some(Fault::AnotherBrowser));
}

/// Somebody sends another the end of a sign-in of their own.
#[tokio::test]
async fn what_came_back_is_held_against_its_own_beginning() {
    let fake = Fake::honest();
    let login = Fake::login();
    let mine = fake.sets_off(&login, nothing()).await.unwrap();
    let theirs = fake.sets_off(&login, nothing()).await.unwrap();
    assert_ne!(mine.begun.by(), theirs.begun.by());
    let returned = Returned::read(&theirs.query()).unwrap();
    assert_eq!(returned.by(), theirs.begun.by());
    let back = mine
        .begun
        .back(returned, &login, &mine.server, *BROWSER, NOW);
    assert_eq!(back.err(), Some(Fault::Over));
}

#[tokio::test]
async fn everything_a_browser_is_sent_with_is_new_each_time() {
    let fake = Fake::honest();
    let login = Fake::login();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..3 {
        let trip = fake.sets_off(&login, nothing()).await.unwrap();
        for (name, value) in trip.address.query_pairs() {
            if ["state", "nonce", "code_challenge"].contains(&&*name) {
                assert_eq!(value.len(), 43);
                assert!(seen.insert(value.into_owned()), "{name}");
            }
        }
        let sent = trip.address.query().unwrap();
        let begins = "tenant=7&response_type=code&client_id=hallkeep-at-northwind&redirect_uri=";
        assert!(sent.starts_with(begins), "{sent}");
        assert!(sent.contains("&code_challenge_method=S256&scope=openid+profile+email&nonce="));
        assert!(!sent.contains("prompt") && !sent.contains("max_age"));
    }
    assert_eq!(seen.len(), 9);
}

#[tokio::test]
async fn a_sign_in_is_over_after_ten_minutes() {
    let fake = Fake::honest();
    let login = Fake::login();
    let just = BEGUN_COUNTS_FOR - Duration::SECOND;
    for (later, counts) in [
        (Duration::ZERO, true),
        (just, true),
        (BEGUN_COUNTS_FOR, false),
        (Duration::days(400), false),
        // Another copy of the program made it, whose clock is a little ahead, or far off.
        (-Duration::seconds(30), true),
        (-Duration::minutes(5), false),
    ] {
        let trip = fake.sets_off(&login, nothing()).await.unwrap();
        let returned = Returned::read(&trip.query()).unwrap();
        assert_eq!(trip.begun.is_over(NOW + later), !counts, "{later}");
        let now = NOW + later;
        let back = trip
            .begun
            .back(returned, &login, &trip.server, *BROWSER, now);
        assert_eq!(back.err(), (!counts).then_some(Fault::Over), "{later}");
    }
    // Also when it is over between the two steps.
    let mut trip = fake.sets_off(&login, nothing()).await.unwrap();
    let returned = Returned::read(&trip.query()).unwrap();
    let back = trip
        .begun
        .back(returned, &login, &trip.server, *BROWSER, NOW);
    let late = back
        .unwrap()
        .finish(&fake, &mut trip.server, NOW + BEGUN_COUNTS_FOR);
    assert_eq!(late.await.err(), Some(Fault::Over));
}

/// Two servers, and one of them passes on what the other gave (RFC 9700, 4.4). And a login that was set up
/// otherwise meanwhile.
#[tokio::test]
async fn a_sign_in_ends_at_the_login_that_it_began_with() {
    let fake = Fake::honest();
    let began = Fake::login();
    for (what, other) in [
        ("our id there", login(ISSUER, "another", RETURNS_TO)),
        (
            "where they come back to",
            login(ISSUER, US, "https://id.example.org/outside/southwind/back"),
        ),
    ] {
        let trip = fake.sets_off(&began, nothing()).await.unwrap();
        let returned = Returned::read(&trip.query()).unwrap();
        let back = trip
            .begun
            .back(returned, &other, &trip.server, *BROWSER, NOW);
        assert_eq!(back.err(), Some(Fault::Over), "{what}");
    }
    let elsewhere = login("https://login.example.net", US, RETURNS_TO);
    let trip = fake.sets_off(&began, nothing()).await.unwrap();
    let returned = Returned::read(&trip.query()).unwrap();
    let back = trip
        .begun
        .back(returned, &elsewhere, &trip.server, *BROWSER, NOW);
    assert_eq!(back.err(), Some(Fault::Over), "the server");
}

/// What is known of one server is never used for another.
#[tokio::test]
async fn a_server_is_known_by_its_own_login_alone() {
    let fake = Fake::honest();
    let ours = Fake::login();
    let elsewhere = login("https://login.example.net", US, RETURNS_TO);
    let another = Some(Fault::AnotherIssuer);

    let server = ours.look_up(&fake, NOW).await.unwrap();
    let begun = elsewhere.begin(&server, nothing(), *BROWSER, NOW);
    assert_eq!(begun.err(), another);

    let mut github = Fake::login_with(Kind::GitHub)
        .look_up(&fake, NOW)
        .await
        .unwrap();
    let trip = fake.sets_off(&ours, nothing()).await.unwrap();
    let returned = Returned::read(&trip.query()).unwrap();
    let back = trip.begun.back(returned, &ours, &github, *BROWSER, NOW);
    assert_eq!(back.err(), another);

    let trip = fake.sets_off(&ours, nothing()).await.unwrap();
    let returned = Returned::read(&trip.query()).unwrap();
    let back = trip
        .begun
        .back(returned, &ours, &trip.server, *BROWSER, NOW)
        .unwrap();
    assert_eq!(back.finish(&fake, &mut github, NOW).await.err(), another);
    assert!(!fake.was_asked().contains(&"/token".to_owned()));
}

/// A server has a new key now and then, and one that it no longer shows stops counting.
#[tokio::test]
async fn keys_are_asked_for_again_when_they_are_old_or_not_known() {
    let login = Fake::login();
    let keys = |fake: &Fake| {
        fake.was_asked()
            .iter()
            .filter(|path| *path == "/keys")
            .count()
    };
    for (what, later, new_key, asked) in [
        ("known", Duration::minutes(9), false, 1),
        ("a new one", Duration::minutes(9), true, 2),
        ("a new one, at once", Duration::ZERO, true, 2),
    ] {
        let mut fake = Fake::honest();
        let mut trip = fake.sets_off(&login, nothing()).await.unwrap();
        if new_key {
            fake.keys["keys"] = json!([shown(&A_STRANGERS, "second")]);
            fake.header["kid"] = json!("second");
            fake.signs = Signs::BY_A_STRANGER;
        }
        let returned = Returned::read(&trip.query()).unwrap();
        let back = trip
            .begun
            .back(returned, &login, &trip.server, *BROWSER, NOW)
            .unwrap();
        for claim in ["iat", "exp"] {
            let at = fake.claims[claim].as_i64().unwrap() + later.whole_seconds();
            fake.claims[claim] = json!(at);
        }
        let said = back.finish(&fake, &mut trip.server, NOW + later).await;
        assert_eq!(said.err(), None, "{what}");
        assert_eq!(keys(&fake), asked, "{what}");
    }

    // A new one can also go by the name of the old one, or by none.
    for kid in [json!("first"), json!(null)] {
        let mut fake = Fake::honest();
        let mut trip = fake.sets_off(&login, nothing()).await.unwrap();
        fake.keys["keys"] = json!([shown(&A_STRANGERS, "first")]);
        fake.keys["keys"][0]["kid"] = kid.clone();
        fake.header["kid"] = kid.clone();
        fake.signs = Signs::BY_A_STRANGER;
        let returned = Returned::read(&trip.query()).unwrap();
        let back = trip
            .begun
            .back(returned, &login, &trip.server, *BROWSER, NOW)
            .unwrap();
        let said = back.finish(&fake, &mut trip.server, NOW).await;
        assert_eq!(said.err(), None, "{kid}");
        assert_eq!(keys(&fake), 2, "{kid}");
    }

    // Keycloak makes two keys when two people come at once to where there is none yet. The second can come to
    // light only after the first was asked for.
    let mut fake = Fake::honest();
    fake.keys["keys"] = json!([]);
    let mut server = login.look_up(&fake, NOW).await.unwrap();
    for (key, id, signs) in [
        (&THEIRS, "one", Signs::RS256),
        (&A_STRANGERS, "two", Signs::BY_A_STRANGER),
    ] {
        let all = fake.keys["keys"].as_array_mut().unwrap();
        all.push(shown(key, id));
        fake.header["kid"] = json!(id);
        fake.signs = signs;
        let trip = fake.goes(&login, server.clone(), nothing()).unwrap();
        let returned = Returned::read(&trip.query()).unwrap();
        let back = trip
            .begun
            .back(returned, &login, &server, *BROWSER, NOW)
            .unwrap();
        let said = back.finish(&fake, &mut server, NOW).await;
        assert_eq!(said.err(), None, "{id}");
    }

    // Whoever makes up names of keys, or signatures, does not have us ask for each.
    let mut fake = Fake::honest();
    fake.signs = Signs::BY_A_STRANGER;
    let mut server = login.look_up(&fake, NOW).await.unwrap();
    for (later, asked) in [(0, 2), (1, 3), (2, 4), (3, 4), (59, 4), (60, 5)] {
        let by_name = later % 2 == 0;
        fake.header["kid"] = json!(if by_name { "made up" } else { "first" });
        let trip = fake.goes(&login, server.clone(), nothing()).unwrap();
        let returned = Returned::read(&trip.query()).unwrap();
        let back = trip
            .begun
            .back(returned, &login, &server, *BROWSER, NOW)
            .unwrap();
        let later = NOW + Duration::seconds(later);
        let said = back.finish(&fake, &mut server, later).await;
        assert_eq!(said.err(), Some(Fault::NotSigned));
        assert_eq!(keys(&fake), asked, "{later}");
    }

    // They were sent off just before the hour was over, and are back after it: the old key is gone by then,
    // and one that nobody knows is not asked for a second time.
    let nearly = SERVER_COUNTS_FOR - Duration::SECOND;
    for kid in ["first", "made up"] {
        let mut fake = Fake::honest();
        let server = login.look_up(&fake, NOW - nearly).await.unwrap();
        let mut trip = fake.goes(&login, server, nothing()).unwrap();
        fake.keys["keys"] = json!([shown(&A_STRANGERS, "first")]);
        fake.header["kid"] = json!(kid);
        let returned = Returned::read(&trip.query()).unwrap();
        let back = trip
            .begun
            .back(returned, &login, &trip.server, *BROWSER, NOW)
            .unwrap();
        let later = NOW + Duration::SECOND;
        let said = back.finish(&fake, &mut trip.server, later).await;
        assert_eq!(said.err(), Some(Fault::NotSigned));
        assert_eq!(keys(&fake), 2, "{kid}");
    }
}

/// Where a server is asked may have changed since.
#[tokio::test]
async fn nobody_is_sent_off_by_what_was_known_an_hour_ago() {
    let fake = Fake::honest();
    let login = Fake::login();
    let server = login.look_up(&fake, NOW - SERVER_COUNTS_FOR).await.unwrap();
    assert!(server.is_stale(NOW) && !server.is_stale(NOW - Duration::SECOND));
    assert!(server.is_stale(NOW - SERVER_COUNTS_FOR - Duration::SECOND));
    let trip = fake.goes(&login, server, nothing());
    assert_eq!(trip.err(), Some(Fault::OldServer));
}

/// Refusal R12: what somebody is known by, and what is only claimed.
#[tokio::test]
async fn somebody_is_known_by_the_issuer_and_their_id_there_alone() {
    let login = Fake::login();
    let robin = Fake::honest().signs_in(&login, nothing()).await.unwrap();
    assert_eq!(robin.who().issuer(), ISSUER);
    assert_eq!(robin.came_back_to(), login.returns_to());
    assert_eq!(robin.who().subject(), "Robin-0042");
    assert_eq!(robin.signed_in_at(), Some(NOW - Duration::hours(1)));
    let claims = robin.claims().unwrap();
    assert_eq!(claims.name.as_ref().unwrap().as_they_say(), "Robin Vega");
    let address = claims.addresses[0].as_they_say();
    assert_eq!(address.address, "robin@example.com");
    assert!(address.they_call_it_verified && address.is_main);

    // With another name and address it is the same person.
    let mut fake = Fake::honest();
    fake.claims["email"] = json!("vega@example.com");
    fake.claims["name"] = json!("R. Vega");
    let renamed = fake.signs_in(&login, nothing()).await.unwrap();
    assert!(renamed.who() == robin.who());
    // With the same ones and another id, or one in other letters, it is not.
    for other in ["Ana-0001", "robin-0042", "Robin-0042 ", " Robin-0042"] {
        let mut fake = Fake::honest();
        fake.claims["sub"] = json!(other);
        let said = fake.signs_in(&login, nothing()).await.unwrap();
        assert!(said.who() != robin.who(), "{other}");
        assert_eq!(said.who().subject(), other);
    }
    // Nor is the same id at another server.
    let mut google = Fake::honest();
    google.claims["iss"] = json!("https://accounts.google.com");
    let elsewhere = crate::settings::at_google(&mut google, None).await.unwrap();
    assert_eq!(elsewhere.who().subject(), robin.who().subject());
    assert!(elsewhere.who() != robin.who());
}

/// Nothing that came from outside, no secret, and nobody's address is in what a log would hold.
#[tokio::test]
async fn nothing_of_a_sign_in_is_in_a_log() {
    let fake = Fake::strict();
    let login = Fake::login();
    let trip = fake.sets_off(&login, nothing()).await.unwrap();
    let kept = trip.begun.text().unwrap();
    let returned = Returned::read(&trip.query()).unwrap();
    let mut shown = format!("{login:?} {:?} {returned:?} {:?}", trip.begun, trip.server);
    let names = "Login https://login.example.com/of/northwind Begun Returned";
    assert!(shown.starts_with(names), "{shown}");
    assert!(shown.contains("Key [Rs256]"), "{shown}");
    let begun = Begun::read(&kept).unwrap();
    let back = begun
        .back(returned, &login, &trip.server, *BROWSER, NOW)
        .unwrap();
    let coming = format!("{back:?} {:?}", *BROWSER);
    assert_eq!(
        coming,
        "Back from https://login.example.com/of/northwind Browser"
    );
    shown += &coming;
    let said = fake.signs_in(&login, nothing()).await.unwrap();
    let said = format!("{said:?}");
    assert!(said.contains("Outsider of https://login.example.com/of/northwind"));
    assert!(said.contains("name: Some(Claimed)"), "{said}");
    shown += &said;
    let sent = trip.address.query_pairs();
    let secrets = sent.filter(|(name, _)| ["state", "nonce", "code_challenge"].contains(&&**name));
    let mut secrets: Vec<String> = secrets.map(|(_, value)| value.into_owned()).collect();
    assert_eq!(secrets.len(), 3);
    secrets.extend(["Robin", "robin", "theirs", "a+secret", "their-token"].map(str::to_owned));
    for secret in secrets {
        assert!(!shown.contains(&secret), "{secret} is in {shown}");
    }
    assert!(Begun::read("{}").is_err() && Begun::read("").is_err());
}

#[test]
fn as_much_is_read_of_what_came_back_as_there_may_be() {
    let query = |length: usize| {
        let begins = "state=a&code=";
        begins.to_owned() + &"b".repeat(length - begins.len())
    };
    assert!(Returned::read(&query(8192)).is_ok());
    assert_eq!(Returned::read(&query(8193)).err(), Some(Fault::TooMuch));
}

#[test]
fn a_fault_says_whose_it_is_to_mend() {
    for (fault, whose) in [
        (Fault::ClientRefused, Whose::Admin),
        (Fault::SharedAddress, Whose::Admin),
        (Fault::NoAnswer, Whose::Theirs),
        (Fault::NotSigned, Whose::Theirs),
        (Fault::AnotherBrowser, Whose::Person),
        (Fault::NotForThisAccount, Whose::Person),
        (Fault::KnownByName, Whose::Admin),
        (Fault::OldServer, Whose::Ours),
        (Fault::Library, Whose::Ours),
    ] {
        assert_eq!(fault.whose(), whose, "{fault:?}");
        assert!(fault.to_string().ends_with('.'));
    }
}
