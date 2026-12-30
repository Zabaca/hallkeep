//! The twenty lies of ticket 44. Each is told by a server that is honest in all else, and the same server
//! without the lie signs somebody in, so what is refused is the lie.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use aws_lc_rs::signature::KeyPair;
use hallkeep_outside::{
    Answer, Asked, Fault, Kind, LONGEST_ANSWER, Login, MOST_KEYS, NotSent, OnlyWith, Request,
    Returned, Sends,
};
use serde_json::{Value, json};
use time::Duration;
use tokio::task::JoinSet;

use crate::fake::{
    A_STRANGERS, BROWSER, Fake, ISSUER, NOW, OF_A_CURVE, OF_ANOTHER_CURVE, Signs, THEIRS, US, ago,
    in_base64, seconds, shown, shown_of_a_curve,
};
use crate::github::{github, person};

type Lie = fn(&mut Fake);

/// Has a server that is `honest` tell each of these lies, one at a time.
async fn refused(honest: fn() -> Fake, asked: Asked, lies: &[(&str, Lie, Fault)]) {
    let login = Fake::login();
    honest().signs_in(&login, asked.clone()).await.unwrap();
    for (what, lie, fault) in lies {
        let mut fake = honest();
        lie(&mut fake);
        let said = fake.signs_in(&login, asked.clone()).await;
        assert_eq!(said.err(), Some(*fault), "{what}");
    }
}

/// The same for a truth that looks like a lie.
async fn taken(truths: &[(&str, Lie)]) {
    for (what, truth) in truths {
        let mut fake = Fake::honest();
        truth(&mut fake);
        let said = fake.signs_in(&Fake::login(), Asked::default()).await;
        let who = said.unwrap_or_else(|fault| panic!("{what}: {fault:?}"));
        assert_eq!(who.who().subject(), "Robin-0042", "{what}");
    }
}

fn nothing() -> Asked {
    Asked::default()
}

fn instead(fake: &mut Fake, at: &'static str, status: u16, body: String) {
    fake.instead.insert(at, Ok((status, body)));
}

const DOCUMENT: &str = "https://login.example.com/of/northwind/.well-known/openid-configuration";
const KEYS: &str = "https://login.example.com/keys";
const TOKEN: &str = "https://login.example.com/token";
const USERINFO: &str = "https://login.example.com/userinfo";

/// Lies 1 to 3.
#[tokio::test]
async fn what_a_server_says_of_itself_is_held_against_where_it_was_asked() {
    let lies: &[(&str, Lie, Fault)] = &[
        (
            "1: another issuer",
            |fake| fake.document["issuer"] = json!("https://login.example.net"),
            Fault::AnotherIssuer,
        ),
        (
            "1: a slash more",
            |fake| fake.document["issuer"] = json!(format!("{ISSUER}/")),
            Fault::AnotherIssuer,
        ),
        (
            "1: a list with the right one",
            |fake| fake.document["issuer"] = json!([ISSUER]),
            Fault::NotOpenId,
        ),
        (
            "1: none",
            |fake| fake.document["issuer"] = Value::Null,
            Fault::NotOpenId,
        ),
        (
            "1: Microsoft's for everybody",
            |fake| {
                fake.document["issuer"] = json!("https://login.microsoftonline.com/{tenantid}/v2.0")
            },
            Fault::SharedAddress,
        ),
        (
            "2: without https",
            |fake| fake.document["token_endpoint"] = json!("http://login.example.com/token"),
            Fault::UnfitAddress,
        ),
        (
            "2: a script",
            |fake| fake.document["authorization_endpoint"] = json!("javascript:alert(1)//"),
            Fault::UnfitAddress,
        ),
        (
            "2: a name and a password",
            |fake| fake.document["jwks_uri"] = json!("https://a:b@login.example.com/keys"),
            Fault::UnfitAddress,
        ),
        (
            "2: a fragment",
            |fake| {
                fake.document["authorization_endpoint"] =
                    json!("https://login.example.com/authorize#")
            },
            Fault::UnfitAddress,
        ),
        (
            "2: a line's end",
            |fake| {
                fake.document["userinfo_endpoint"] = json!("https://login.example.com/user\ninfo")
            },
            Fault::UnfitAddress,
        ),
        (
            "2: no text",
            |fake| fake.document["userinfo_endpoint"] = json!(7),
            Fault::UnfitAddress,
        ),
        (
            "2: a return address of its own",
            |fake| {
                fake.document["authorization_endpoint"] =
                    json!("https://login.example.com/authorize?redirect_uri=https://a.example.net")
            },
            Fault::UnfitAddress,
        ),
        (
            "2: a state of its own",
            |fake| {
                fake.document["authorization_endpoint"] =
                    json!("https://login.example.com/authorize?st%61te=x")
            },
            Fault::UnfitAddress,
        ),
        (
            "2: no address",
            |fake| fake.document["token_endpoint"] = Value::Null,
            Fault::CannotDo,
        ),
        (
            "3: only `none` and HS256",
            |fake| {
                fake.document["id_token_signing_alg_values_supported"] = json!(["none", "HS256"])
            },
            Fault::CannotDo,
        ),
        (
            "3: says nothing of it",
            |fake| fake.document["id_token_signing_alg_values_supported"] = Value::Null,
            Fault::CannotDo,
        ),
        (
            "3: no code",
            |fake| fake.document["response_types_supported"] = json!(["id_token"]),
            Fault::CannotDo,
        ),
        (
            "3: PKCE only in plain",
            |fake| fake.document["code_challenge_methods_supported"] = json!(["plain"]),
            Fault::CannotDo,
        ),
        (
            "3: comes back in a fragment",
            |fake| fake.document["response_modes_supported"] = json!(["fragment"]),
            Fault::CannotDo,
        ),
        (
            "3: no such grant",
            |fake| fake.document["grant_types_supported"] = json!(["implicit"]),
            Fault::CannotDo,
        ),
        (
            "3: needs a key of ours",
            |fake| {
                fake.document["token_endpoint_auth_methods_supported"] = json!(["private_key_jwt"])
            },
            Fault::CannotDo,
        ),
        (
            "3: wants to be asked beforehand",
            |fake| fake.document["require_pushed_authorization_requests"] = json!(true),
            Fault::CannotDo,
        ),
        (
            "3: wants a signed request",
            |fake| fake.document["require_signed_request_object"] = json!(true),
            Fault::CannotDo,
        ),
        (
            "away",
            |fake| instead(fake, DOCUMENT, 503, String::new()),
            Fault::NoAnswer,
        ),
        (
            "no document",
            |fake| instead(fake, DOCUMENT, 200, "<html>".to_owned()),
            Fault::NotOpenId,
        ),
        (
            "not found",
            |fake| instead(fake, DOCUMENT, 404, "{}".to_owned()),
            Fault::NotOpenId,
        ),
        (
            "the document twice over",
            |fake| {
                let other = fake.document.to_string().replacen(
                    '{',
                    r#"{"issuer":"https://a.example.net","#,
                    1,
                );
                instead(fake, DOCUMENT, 200, other);
            },
            Fault::NotOpenId,
        ),
    ];
    refused(Fake::honest, nothing(), lies).await;
}

/// Lies 4 to 6.
#[tokio::test]
async fn what_a_browser_brings_back_is_held_against_what_it_was_sent_with() {
    let lies: &[(&str, Lie, Fault)] = &[
        (
            "4: no state",
            |fake| fake.sends_back = |brings| brings.retain(|(name, _)| name != "state"),
            Fault::Over,
        ),
        (
            "5: another server's name",
            |fake| {
                fake.sends_back =
                    |brings| brings.last_mut().unwrap().1 = "https://a.example.net".to_owned()
            },
            Fault::AnotherName,
        ),
        (
            "5: without the name that it promised",
            |fake| {
                fake.sends_back = |brings| {
                    brings.pop();
                }
            },
            Fault::AnotherName,
        ),
        (
            "5: another server's no",
            |fake| {
                fake.sends_back = |brings| {
                    brings[0] = ("error".to_owned(), "access_denied".to_owned());
                    brings.last_mut().unwrap().1 = "https://a.example.net".to_owned();
                }
            },
            Fault::AnotherName,
        ),
        (
            "5: a name that it did not promise, and another",
            |fake| {
                fake.document["authorization_response_iss_parameter_supported"] = json!(false);
                fake.sends_back =
                    |brings| brings.push(("iss".to_owned(), "https://a.example.net".to_owned()));
            },
            Fault::AnotherName,
        ),
        (
            "6: a code and an error",
            |fake| {
                fake.sends_back =
                    |brings| brings.push(("error".to_owned(), "access_denied".to_owned()))
            },
            Fault::Unreadable,
        ),
        (
            "6: neither",
            |fake| {
                fake.sends_back = |brings| {
                    brings.remove(0);
                }
            },
            Fault::Unreadable,
        ),
        (
            "6: an empty code",
            |fake| fake.sends_back = |brings| brings[0].1.clear(),
            Fault::Unreadable,
        ),
        (
            "6: two codes",
            |fake| {
                fake.sends_back = |brings| brings.push(("code".to_owned(), "another".to_owned()))
            },
            Fault::Unreadable,
        ),
        (
            "6: two states",
            |fake| fake.sends_back = |brings| brings.push(brings[1].clone()),
            Fault::Unreadable,
        ),
        (
            "6: two names",
            |fake| fake.sends_back = |brings| brings.push(("iss".to_owned(), ISSUER.to_owned())),
            Fault::Unreadable,
        ),
        (
            "more than is read",
            |fake| fake.sends_back = |brings| brings[0].1 = "a".repeat(9000),
            Fault::TooMuch,
        ),
    ];
    refused(Fake::honest, nothing(), lies).await;
}

#[tokio::test]
async fn a_no_of_theirs_is_said_in_our_words() {
    let answers: &[(&str, Lie, Fault)] = &[
        (
            "they said no",
            |fake| {
                fake.sends_back =
                    |brings| brings[0] = ("error".to_owned(), "access_denied".to_owned())
            },
            Fault::NotAgreed,
        ),
        (
            "away",
            |fake| {
                fake.sends_back =
                    |brings| brings[0] = ("error".to_owned(), "temporarily_unavailable".to_owned())
            },
            Fault::NoAnswer,
        ),
        (
            "an address it does not know",
            |fake| {
                fake.sends_back =
                    |brings| brings[0] = ("error".to_owned(), "redirect_uri_mismatch".to_owned())
            },
            Fault::ReturnAddressRefused,
        ),
        (
            "blocked",
            |fake| {
                fake.sends_back =
                    |brings| brings[0] = ("error".to_owned(), "application_suspended".to_owned())
            },
            Fault::ClientRefused,
        ),
        (
            "anything else",
            |fake| {
                fake.sends_back =
                    |brings| brings[0] = ("error".to_owned(), "<b>login_required".to_owned())
            },
            Fault::TheyRefused,
        ),
        (
            "another secret",
            |fake| fake.exchanged = (401, json!({ "error": "invalid_client" })),
            Fault::ClientRefused,
        ),
        (
            "another secret, without a word",
            |fake| instead(fake, TOKEN, 401, String::new()),
            Fault::ClientRefused,
        ),
        (
            "a code that counts no more",
            |fake| fake.exchanged = (400, json!({ "error": "invalid_grant" })),
            Fault::Over,
        ),
        (
            "another no",
            |fake| fake.exchanged = (400, json!({ "error": "invalid_scope" })),
            Fault::TheyRefused,
        ),
        (
            "a no with a token beside it",
            |fake| fake.exchanged.1["error"] = json!("server_error"),
            Fault::TheyRefused,
        ),
        (
            "broken",
            |fake| fake.exchanged = (503, json!({ "error": "invalid_grant" })),
            Fault::NoAnswer,
        ),
        (
            "asked too much",
            |fake| fake.exchanged = (429, json!({})),
            Fault::NoAnswer,
        ),
        (
            "no number that means yes",
            |fake| fake.exchanged.0 = 201,
            Fault::Unreadable,
        ),
    ];
    refused(Fake::honest, nothing(), answers).await;
}

/// Lies 7 to 11.
#[tokio::test]
async fn only_what_the_servers_own_key_signed_is_believed() {
    let lies: &[(&str, Lie, Fault)] = &[
        (
            "7: a stranger's key, by the name of theirs",
            |fake| fake.signs = Signs::BY_A_STRANGER,
            Fault::NotSigned,
        ),
        (
            "7: a key that is not shown",
            |fake| {
                fake.signs = Signs::BY_A_STRANGER;
                fake.header["kid"] = json!("second");
            },
            Fault::NotSigned,
        ),
        (
            "7: a key for something else",
            |fake| fake.keys["keys"][0]["use"] = json!("enc"),
            Fault::NotSigned,
        ),
        (
            "7: a key that may only encrypt",
            |fake| {
                fake.keys["keys"][0]["use"] = Value::Null;
                fake.keys["keys"][0]["key_ops"] = json!(["encrypt"]);
            },
            Fault::NotSigned,
        ),
        (
            "7: a key for another algorithm",
            |fake| fake.keys["keys"][0]["alg"] = json!("PS256"),
            Fault::NotSigned,
        ),
        (
            "7: two keys, and it does not say which",
            |fake| {
                fake.keys["keys"]
                    .as_array_mut()
                    .unwrap()
                    .push(shown(&A_STRANGERS, "second"));
                fake.header["kid"] = Value::Null;
            },
            Fault::NotSigned,
        ),
        (
            "7: two keys with one name",
            |fake| {
                fake.keys["keys"]
                    .as_array_mut()
                    .unwrap()
                    .push(shown(&A_STRANGERS, "first"))
            },
            Fault::NotSigned,
        ),
        (
            "8: `none`",
            |fake| {
                fake.header["alg"] = json!("none");
                fake.signs = Signs::Not;
            },
            Fault::NotSigned,
        ),
        (
            "8: `none`, with a signature",
            |fake| fake.header["alg"] = json!("none"),
            Fault::NotSigned,
        ),
        (
            "8: no signature",
            |fake| fake.signs = Signs::Not,
            Fault::NotSigned,
        ),
        (
            "8: not even its dot",
            |fake| fake.alters = |token| token.rsplit_once('.').unwrap().0.to_owned(),
            Fault::NotSigned,
        ),
        (
            "9: HS256 with the public key",
            |fake| {
                fake.header["alg"] = json!("HS256");
                fake.signs = Signs::WithASecret(THEIRS.public_key().as_ref().to_vec());
            },
            Fault::NotSigned,
        ),
        (
            "9: HS256 with a secret that everybody is shown",
            |fake| {
                fake.header["alg"] = json!("HS256");
                fake.signs = Signs::WithASecret(b"known to all".to_vec());
                fake.keys["keys"] = json!([{ "kty": "oct", "kid": "first", "alg": "HS256", "k": "a25vd24gdG8gYWxs" }]);
            },
            Fault::NotSigned,
        ),
        (
            "10: the key is in the token",
            |fake| {
                fake.signs = Signs::BY_A_STRANGER;
                fake.header["jwk"] = shown(&A_STRANGERS, "first");
            },
            Fault::NotSigned,
        ),
        (
            "10: the token says where the key is",
            |fake| {
                fake.signs = Signs::BY_A_STRANGER;
                fake.header["jku"] = json!("https://a.example.net/keys");
                fake.header["x5u"] = json!("https://a.example.net/certificate");
            },
            Fault::NotSigned,
        ),
        (
            "11: a letter is changed",
            |fake| {
                fake.alters = |token| {
                    let (header, rest) = token.split_once('.').unwrap();
                    let (claims, signature) = rest.split_once('.').unwrap();
                    let other = if claims.contains('Q') {
                        claims.replacen('Q', "R", 1)
                    } else {
                        claims.replacen('A', "B", 1)
                    };
                    assert_ne!(claims, other);
                    format!("{header}.{other}.{signature}")
                }
            },
            Fault::NotSigned,
        ),
        (
            "11: something at its end",
            |fake| fake.alters = |token| token + ".e30",
            Fault::NotSigned,
        ),
        (
            "an algorithm that is not in our list",
            |fake| {
                fake.signs = Signs::RS512;
                fake.header["alg"] = json!("RS512");
            },
            Fault::NotSigned,
        ),
        (
            "an algorithm that is not in its document",
            |fake| {
                fake.document["id_token_signing_alg_values_supported"] = json!(["ES256"]);
            },
            Fault::NotSigned,
        ),
        (
            "something that has to be understood and is not",
            |fake| {
                fake.header["crit"] = json!(["b64"]);
                fake.header["b64"] = json!(false);
            },
            Fault::NotSigned,
        ),
        (
            "an access token in its place",
            |fake| fake.header["typ"] = json!("at+jwt"),
            Fault::NotSigned,
        ),
        (
            "a curve that it calls another",
            |fake| {
                fake.signs = Signs::OfACurve(&OF_A_CURVE);
                fake.header["alg"] = json!("ES256");
                fake.keys["keys"] = json!([shown_of_a_curve(&OF_A_CURVE, "P-384", "first")]);
            },
            Fault::NotSigned,
        ),
        (
            "a curve's key for another algorithm",
            |fake| {
                fake.signs = Signs::OfACurve(&OF_A_CURVE);
                fake.header["alg"] = json!("ES256");
                fake.keys["keys"] = json!([shown_of_a_curve(&OF_A_CURVE, "P-256", "first")]);
                fake.keys["keys"][0]["alg"] = json!("ES384");
            },
            Fault::NotSigned,
        ),
        (
            "a curve by another name",
            |fake| {
                fake.signs = Signs::OfACurve(&OF_ANOTHER_CURVE);
                fake.header["alg"] = json!("ES256");
                fake.keys["keys"] = json!([shown_of_a_curve(&OF_ANOTHER_CURVE, "P-384", "first")]);
            },
            Fault::NotSigned,
        ),
    ];
    refused(Fake::honest, nothing(), lies).await;
}

/// Lies 12 to 15.
#[tokio::test]
async fn a_token_is_theirs_for_us_and_for_this_sign_in() {
    let lies: &[(&str, Lie, Fault)] = &[
        (
            "12: another issuer",
            |fake| fake.claims["iss"] = json!("https://a.example.net"),
            Fault::AnotherName,
        ),
        (
            "12: a list with the right one",
            |fake| fake.claims["iss"] = json!([ISSUER]),
            Fault::AnotherName,
        ),
        (
            "12: Google's short way",
            |fake| fake.claims["iss"] = json!("login.example.com/of/northwind"),
            Fault::AnotherName,
        ),
        (
            "12: none",
            |fake| fake.claims["iss"] = Value::Null,
            Fault::AnotherName,
        ),
        (
            "13: another app",
            |fake| fake.claims["aud"] = json!("wiki"),
            Fault::ForAnother,
        ),
        (
            "13: others, and not us",
            |fake| fake.claims["aud"] = json!(["wiki", "chat"]),
            Fault::ForAnother,
        ),
        (
            "13: nobody",
            |fake| fake.claims["aud"] = json!([]),
            Fault::ForAnother,
        ),
        (
            "13: none",
            |fake| fake.claims["aud"] = Value::Null,
            Fault::ForAnother,
        ),
        (
            "13: us in other letters",
            |fake| fake.claims["aud"] = json!(US.to_uppercase()),
            Fault::ForAnother,
        ),
        (
            "14: several, asked for by another",
            |fake| {
                fake.claims["aud"] = json!([US, "wiki"]);
                fake.claims["azp"] = json!("wiki");
            },
            Fault::ForAnother,
        ),
        (
            "14: several, and it does not say who asked",
            |fake| fake.claims["aud"] = json!([US, "wiki"]),
            Fault::ForAnother,
        ),
        (
            "14: us alone, asked for by another",
            |fake| fake.claims["azp"] = json!("wiki"),
            Fault::ForAnother,
        ),
        (
            "14: us alone in a list, asked for by another",
            |fake| {
                fake.claims["aud"] = json!([US]);
                fake.claims["azp"] = json!("wiki");
            },
            Fault::ForAnother,
        ),
        (
            "14: us and something that is no text",
            |fake| fake.claims["aud"] = json!([US, 7]),
            Fault::ForAnother,
        ),
        (
            "15: another sign-in's",
            |fake| fake.claims["nonce"] = json!("of another"),
            Fault::AnotherSignIn,
        ),
        (
            "15: none",
            |fake| fake.claims["nonce"] = Value::Null,
            Fault::AnotherSignIn,
        ),
        (
            "the access token of another",
            |fake| fake.claims["at_hash"] = json!("AAAAAAAAAAAAAAAAAAAAAA"),
            Fault::AnotherSignIn,
        ),
        (
            "no text for the access token",
            |fake| fake.claims["at_hash"] = json!(7),
            Fault::AnotherSignIn,
        ),
    ];
    refused(Fake::honest, nothing(), lies).await;
    taken(&[
        ("several, asked for by us", |fake| {
            fake.claims["aud"] = json!(["project", US, "wiki"]);
            fake.claims["azp"] = json!(US);
        }),
        ("us alone in a list", |fake| {
            fake.claims["aud"] = json!([US])
        }),
        ("us, asked for by us", |fake| fake.claims["azp"] = json!(US)),
        ("nothing of the access token", |fake| {
            fake.claims["at_hash"] = Value::Null
        }),
    ])
    .await;
}

/// Lie 16. The clocks may be a minute apart, and no more.
#[tokio::test]
async fn a_token_is_of_now() {
    let lies: &[(&str, Lie, Fault)] = &[
        (
            "16: over",
            |fake| fake.claims["exp"] = json!(ago(1)),
            Fault::WrongTime,
        ),
        (
            "16: from the future",
            |fake| fake.claims["iat"] = json!(seconds(NOW) + 61),
            Fault::WrongTime,
        ),
        (
            "16: not yet",
            |fake| fake.claims["nbf"] = json!(seconds(NOW) + 61),
            Fault::WrongTime,
        ),
        (
            "16: signed in in the future",
            |fake| fake.claims["auth_time"] = json!(seconds(NOW) + 61),
            Fault::WrongTime,
        ),
        (
            "16: without an end",
            |fake| fake.claims["exp"] = Value::Null,
            Fault::Unreadable,
        ),
        (
            "16: without a beginning",
            |fake| fake.claims["iat"] = Value::Null,
            Fault::Unreadable,
        ),
        (
            "16: an end in words",
            |fake| fake.claims["exp"] = json!("9999999999"),
            Fault::Unreadable,
        ),
        (
            "16: an end beyond every year",
            |fake| fake.claims["exp"] = json!(1e300),
            Fault::Unreadable,
        ),
        (
            "16: a beginning far below",
            |fake| fake.claims["iat"] = json!(i64::MIN),
            Fault::Unreadable,
        ),
    ];
    refused(Fake::honest, nothing(), lies).await;
    taken(&[
        ("over for less than a minute", |fake| {
            fake.claims["exp"] = json!(ago(1) + 1)
        }),
        ("a minute ahead", |fake| {
            fake.claims["iat"] = json!(seconds(NOW) + 60)
        }),
        // The published tokens of Microsoft are, by all three.
        ("dated back by five minutes", |fake| {
            fake.claims["iat"] = json!(ago(5));
            fake.claims["nbf"] = json!(ago(5));
            fake.claims["auth_time"] = json!(seconds(NOW));
        }),
        ("a minute ahead, from then on", |fake| {
            fake.claims["nbf"] = json!(seconds(NOW) + 60)
        }),
        ("signed in a minute ahead", |fake| {
            fake.claims["auth_time"] = json!(seconds(NOW) + 60);
        }),
        ("a fraction", |fake| {
            fake.claims["exp"] = json!(seconds(NOW) as f64 + 0.5)
        }),
    ])
    .await;
}

/// Lie 17.
#[tokio::test]
async fn what_was_asked_for_has_to_come_back() {
    fn answers() -> Fake {
        let mut fake = Fake::honest();
        fake.claims["auth_time"] = json!(ago(4));
        fake.claims["acr"] = json!("two");
        fake
    }
    let asked = Asked {
        no_longer_ago: Some(Duration::minutes(5)),
        in_one_of: vec!["two".to_owned(), "three".to_owned()],
        choose: false,
    };
    let lies: &[(&str, Lie, Fault)] = &[
        (
            "17: does not say when",
            |fake| fake.claims["auth_time"] = Value::Null,
            Fault::NoTime,
        ),
        (
            "17: too long ago",
            |fake| fake.claims["auth_time"] = json!(ago(6) - 1),
            Fault::NotAsAsked,
        ),
        (
            "17: does not say how",
            |fake| fake.claims["acr"] = Value::Null,
            Fault::NotAsAsked,
        ),
        (
            "17: in another way",
            |fake| fake.claims["acr"] = json!("one"),
            Fault::NotAsAsked,
        ),
        (
            "17: a list with the right one",
            |fake| fake.claims["acr"] = json!(["two"]),
            Fault::NotAsAsked,
        ),
        (
            "17: two ways in one",
            |fake| fake.claims["acr"] = json!("two three"),
            Fault::NotAsAsked,
        ),
    ];
    refused(answers, asked.clone(), lies).await;
    let trip = answers().sets_off(&Fake::login(), asked).await.unwrap();
    let sent = trip.address.query().unwrap();
    assert!(sent.contains("max_age=300&acr_values=two+three"), "{sent}");
}

/// Whoever is asked to sign in anew there may take their time over it, before or after they did. Whoever was signed in
/// there before they left has not done so.
#[tokio::test]
async fn a_new_sign_in_is_one_from_after_they_left() {
    let anew = Asked {
        no_longer_ago: Some(Duration::ZERO),
        ..Asked::default()
    };
    let after = Duration::minutes(8);
    for (at, is_one) in [
        (Duration::ZERO, true),
        (Duration::minutes(4), true),
        (after, true),
        // As far as clocks may be apart.
        (-Duration::MINUTE, true),
        (-Duration::seconds(61), false),
    ] {
        let mut fake = Fake::honest();
        fake.claims["iat"] = json!(seconds(NOW + after));
        fake.claims["exp"] = json!(seconds(NOW + after + Duration::minutes(5)));
        fake.claims["auth_time"] = json!(seconds(NOW + at));
        let login = Fake::login();
        let mut trip = fake.sets_off(&login, anew.clone()).await.unwrap();
        let returned = Returned::read(&trip.query()).unwrap();
        let back = trip
            .begun
            .back(returned, &login, &trip.server, *BROWSER, NOW + after);
        let said = back
            .unwrap()
            .finish(&fake, &mut trip.server, NOW + after)
            .await;
        assert_eq!(said.err(), (!is_one).then_some(Fault::NotAsAsked), "{at}");
    }
}

/// Lie 18.
#[tokio::test]
async fn somebody_has_one_id_that_can_be_kept() {
    let lies: &[(&str, Lie, Fault)] = &[
        (
            "18: none",
            |fake| fake.claims["sub"] = Value::Null,
            Fault::Nobody,
        ),
        (
            "18: empty",
            |fake| fake.claims["sub"] = json!(""),
            Fault::Nobody,
        ),
        (
            "18: too long",
            |fake| fake.claims["sub"] = json!("a".repeat(256)),
            Fault::Nobody,
        ),
        (
            "18: a number",
            |fake| fake.claims["sub"] = json!(42),
            Fault::Nobody,
        ),
        (
            "18: a list",
            |fake| fake.claims["sub"] = json!(["Robin-0042"]),
            Fault::Unreadable,
        ),
        (
            "18: a letter nobody sees",
            |fake| fake.claims["sub"] = json!("Robin-0042\u{0}"),
            Fault::Nobody,
        ),
        (
            "18: a mark that turns what follows",
            |fake| fake.claims["sub"] = json!("Robin\u{202e}-0042"),
            Fault::Nobody,
        ),
        (
            "18: a space without width",
            |fake| fake.claims["sub"] = json!("Robin\u{200b}-0042"),
            Fault::Nobody,
        ),
        (
            "18: the end of a line",
            |fake| fake.claims["sub"] = json!("Robin\u{2028}-0042"),
            Fault::Nobody,
        ),
        (
            "18: twice",
            |fake| {
                fake.claims_written = Some(fake.claims.to_string().replacen(
                    '{',
                    r#"{"sub":"Ana-0001","#,
                    1,
                ))
            },
            Fault::Unreadable,
        ),
        (
            "no ID token",
            |fake| fake.exchanged.1["id_token"] = Value::Null,
            Fault::Nobody,
        ),
        (
            "no access token",
            |fake| fake.exchanged.1["access_token"] = Value::Null,
            Fault::Unreadable,
        ),
        (
            "an access token without an end",
            |fake| fake.exchanged.1["access_token"] = json!("a".repeat(16 * 1024 + 1)),
            Fault::Unreadable,
        ),
        (
            "a line's end in the access token",
            |fake| fake.exchanged.1["access_token"] = json!("a\r\nHost: b"),
            Fault::Unreadable,
        ),
        (
            "a token of another kind",
            |fake| fake.exchanged.1["token_type"] = json!("DPoP"),
            Fault::Unreadable,
        ),
        (
            "a token of no kind",
            |fake| fake.exchanged.1["token_type"] = Value::Null,
            Fault::Unreadable,
        ),
    ];
    refused(Fake::honest, nothing(), lies).await;
}

/// Lie 19. That nothing can be read beside the token is no lie: who it is stands, and that no name and no
/// address came is told apart from there being none.
#[tokio::test]
async fn more_about_the_person_is_about_the_same_one_or_ends_it() {
    let lies: &[(&str, Lie, Fault)] = &[
        (
            "19: somebody else",
            |fake| fake.userinfo.1["sub"] = json!("Ana-0001"),
            Fault::TwoPeople,
        ),
        (
            "19: in other letters",
            |fake| fake.userinfo.1["sub"] = json!("robin-0042"),
            Fault::TwoPeople,
        ),
    ];
    refused(Fake::strict, nothing(), lies).await;

    let could_not_be_read: &[(&str, Lie, Fault)] = &[
        (
            "away",
            |fake| {
                fake.instead.insert(USERINFO, Err(NotSent::NoAnswer));
            },
            Fault::NoAnswer,
        ),
        ("broken", |fake| fake.userinfo.0 = 502, Fault::NoAnswer),
        (
            "the token does not count",
            |fake| fake.userinfo.0 = 401,
            Fault::Unreadable,
        ),
        (
            "too much",
            |fake| {
                fake.instead.insert(USERINFO, Err(NotSent::TooMuch));
            },
            Fault::TooMuch,
        ),
        (
            "signed, which is not read",
            |fake| instead(fake, USERINFO, 200, "a.b.c".to_owned()),
            Fault::Unreadable,
        ),
        (
            "does not say of whom",
            |fake| fake.userinfo.1["sub"] = Value::Null,
            Fault::Nobody,
        ),
    ];
    for (what, truth, fault) in could_not_be_read {
        let mut fake = Fake::strict();
        truth(&mut fake);
        let said = fake.signs_in(&Fake::login(), nothing()).await.unwrap();
        assert_eq!(said.who().subject(), "Robin-0042", "{what}");
        assert_eq!(said.claims().err(), Some(*fault), "{what}");
    }

    let mut silent = Fake::strict();
    silent.userinfo.1 = json!({ "sub": "Robin-0042" });
    let said = silent.signs_in(&Fake::login(), nothing()).await.unwrap();
    let claims = said.claims().unwrap();
    assert!(claims.name.is_none() && claims.addresses.is_empty());
}

/// The server is asked for more only when something is missing, and what is signed goes first.
#[tokio::test]
async fn more_is_asked_only_for_what_the_token_has_not() {
    for (missing, name, address, asked) in [
        (&[][..], "Robin Vega", "robin@example.com", 0),
        (&["name"], "Robin of userinfo", "robin@example.com", 1),
        (&["email"], "Robin Vega", "robin@elsewhere.example", 1),
        (
            &["name", "email"],
            "Robin of userinfo",
            "robin@elsewhere.example",
            1,
        ),
    ] {
        let mut fake = Fake::honest();
        for name in missing {
            fake.claims[name] = Value::Null;
        }
        let said = fake.signs_in(&Fake::login(), nothing()).await.unwrap();
        let claims = said.claims().unwrap();
        assert_eq!(claims.name.as_ref().unwrap().as_they_say(), name);
        assert_eq!(claims.addresses[0].as_they_say().address, address);
        let went = fake.was_asked();
        let more = went.iter().filter(|path| *path == "/userinfo").count();
        assert_eq!(more, asked, "{missing:?}");
    }
    // What nobody sees is left out, and what turns the direction of writing is no name.
    for (sent, shown) in [
        ("Robin\u{200b} Vega", "Robin Vega"),
        ("Robin \u{202e}ageV", "Robin of userinfo"),
    ] {
        let mut fake = Fake::honest();
        fake.claims["name"] = json!(sent);
        let said = fake.signs_in(&Fake::login(), nothing()).await.unwrap();
        let name = said.claims().unwrap().name.as_ref().unwrap();
        assert_eq!(name.as_they_say(), shown);
    }
    // What is no name to show is none.
    let mut fake = Fake::honest();
    fake.claims["name"] = json!("Robin\u{1b}[2J");
    fake.claims["email"] = json!("a".repeat(321));
    let said = fake.signs_in(&Fake::login(), nothing()).await.unwrap();
    let address = said.claims().unwrap().addresses[0].as_they_say();
    assert_eq!(address.address, "robin@elsewhere.example");
}

#[tokio::test]
async fn how_somebody_signed_in_there_is_told_as_their_word() {
    let mut fake = Fake::honest();
    fake.claims["acr"] = json!("two");
    fake.claims["amr"] = json!(["pwd", 7, "mfa"]);
    let said = fake.signs_in(&Fake::login(), nothing()).await.unwrap();
    assert_eq!(said.how().level.as_ref().unwrap().as_they_say(), "two");
    let methods: Vec<_> = said
        .how()
        .methods
        .iter()
        .map(|one| one.as_they_say())
        .collect();
    assert_eq!(methods, ["pwd", "mfa"]);
    fake.claims["amr"] = json!(vec!["pwd"; 20_000]);
    let said = fake.signs_in(&Fake::login(), nothing()).await.unwrap();
    assert_eq!(said.how().methods.len(), 20);
}

/// Refusal R54: a key that is longer than any that can sign is none.
#[tokio::test]
async fn a_key_that_is_too_long_is_passed_over() {
    let long = |letters: usize| "k".repeat(letters);
    let named = |id: String| {
        let mut fake = Fake::honest();
        fake.header["kid"] = id.clone().into();
        fake.keys = json!({ "keys": [shown(&THEIRS, &id)] });
        fake
    };
    let login = Fake::login();
    assert!(named(long(1400)).signs_in(&login, nothing()).await.is_ok());
    let said = named(long(1401)).signs_in(&login, nothing()).await;
    assert_eq!(said.unwrap_err(), Fault::NotSigned);
    let mut fake = Fake::honest();
    let mut another = shown(&THEIRS, "first");
    another["n"] = "A".repeat(1404).into();
    fake.keys["keys"].as_array_mut().unwrap().push(another);
    // With both, the token would not say which of them it means.
    assert!(fake.signs_in(&login, nothing()).await.is_ok());
}

/// How much more memory there is at most while fifty at once ask this server, and each of them waits for all.
async fn held_by_fifty(fake: Fake, login: fn() -> Login, ends: Option<Fault>) -> u64 {
    /// Answers when all fifty have asked, and measures just before it does.
    struct Slow {
        fake: Fake,
        most: AtomicU64,
    }
    impl Sends for Slow {
        async fn send(&self, request: Request) -> Result<Answer, NotSent> {
            for _ in 0..100 {
                tokio::task::yield_now().await;
            }
            self.most.fetch_max(mebibytes(), Ordering::Relaxed);
            self.fake.send(request).await
        }
    }
    let slow = Arc::new(Slow {
        fake,
        most: AtomicU64::new(0),
    });
    let before = mebibytes();
    let mut all = JoinSet::new();
    for _ in 0..50 {
        let slow = slow.clone();
        all.spawn(async move {
            let login = login();
            let server = login.look_up(&*slow, NOW).await.unwrap();
            let mut trip = slow.fake.goes(&login, server, nothing()).unwrap();
            let returned = Returned::read(&trip.query()).unwrap();
            let back = trip
                .begun
                .back(returned, &login, &trip.server, *BROWSER, NOW);
            let said = back.unwrap().finish(&*slow, &mut trip.server, NOW).await;
            assert_eq!(said.err(), ends);
        });
    }
    all.join_all().await;
    slow.most.load(Ordering::Relaxed).saturating_sub(before)
}

/// As much as an answer may hold, of what takes the most room once it is read.
fn much() -> Value {
    json!([vec![json!({ "": 0 }); 6_000], "a".repeat(180_000)])
}

/// Refusal R54: what a server sent is let go before it is asked for more.
#[tokio::test]
async fn whoever_waits_for_a_server_holds_nothing_of_what_it_sent() {
    let mut fake = Fake::honest();
    fake.document["more"] = much();
    // No key is known that signed this, so the keys are asked for once more while the answer is there.
    let part = |part: Value| in_base64(part.to_string());
    let token = format!(
        "{}.{}.AAAA",
        part(json!({ "alg": "RS256", "kid": "new" })),
        part(json!({}))
    );
    let mut told = fake.exchanged.1.clone();
    told["id_token"] = token.into();
    told["more"] = much();
    assert!(told.to_string().len() < LONGEST_ANSWER);
    instead(&mut fake, TOKEN, 200, told.to_string());
    let more = held_by_fifty(fake, Fake::login, Some(Fault::NotSigned)).await;
    assert!(more < 60, "{more} MiB");
}

/// The same at GitHub, which is asked for the addresses after it said who it is.
#[tokio::test]
async fn whoever_waits_for_github_holds_nothing_of_what_it_sent() {
    let mut told = person();
    told["more"] = much();
    assert!(told.to_string().len() < LONGEST_ANSWER);
    let mut fake = github(&told);
    // Outright: it knows only the last one who set off, and these are fifty.
    let token = fake.exchanged.1.to_string();
    let exchange = "https://github.com/login/oauth/access_token";
    instead(&mut fake, exchange, 200, token);
    let more = held_by_fifty(fake, || Fake::login_with(Kind::GitHub), None).await;
    assert!(more < 60, "{more} MiB");
}

/// What this program has of the machine's memory.
fn mebibytes() -> u64 {
    let id = std::process::id().to_string();
    let said = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &id])
        .output();
    let said = String::from_utf8(said.unwrap().stdout).unwrap();
    said.trim().parse::<u64>().unwrap() / 1024
}

/// Lie 20.
#[tokio::test]
async fn an_answer_has_an_end() {
    let lies: &[(&str, Lie, Fault)] = &[
        (
            "20: a document without an end",
            |fake| instead(fake, DOCUMENT, 200, " ".repeat(LONGEST_ANSWER + 1)),
            Fault::TooMuch,
        ),
        (
            "20: a token without an end",
            |fake| {
                fake.instead.insert(TOKEN, Err(NotSent::TooMuch));
            },
            Fault::TooMuch,
        ),
        (
            "20: nested a thousand deep",
            |fake| instead(fake, TOKEN, 200, "[".repeat(100_000)),
            Fault::Unreadable,
        ),
        (
            "20: nested deep where nobody looks",
            |fake| {
                instead(
                    fake,
                    KEYS,
                    200,
                    format!(r#"{{"keys":[],"a":{}{}}}"#, "[".repeat(99), "]".repeat(99)),
                )
            },
            Fault::Unreadable,
        ),
        (
            "20: more keys than anybody has",
            |fake| fake.keys["keys"] = json!(vec![shown(&THEIRS, "first"); 101]),
            Fault::TooMuch,
        ),
        (
            "20: a redirect",
            |fake| instead(fake, TOKEN, 307, String::new()),
            Fault::Unreadable,
        ),
        (
            "20: a redirect for the document",
            |fake| instead(fake, DOCUMENT, 302, String::new()),
            Fault::NotOpenId,
        ),
        (
            "20: a redirect for the keys",
            |fake| instead(fake, KEYS, 302, String::new()),
            Fault::NoAnswer,
        ),
        (
            "20: no answer",
            |fake| {
                fake.instead.insert(TOKEN, Err(NotSent::NoAnswer));
            },
            Fault::NoAnswer,
        ),
        (
            "20: an address inside",
            |fake| {
                fake.instead.insert(KEYS, Err(NotSent::Address));
            },
            Fault::AddressNotAllowed,
        ),
        (
            "20: keys that are none",
            |fake| fake.keys = json!({}),
            Fault::Unreadable,
        ),
    ];
    refused(Fake::honest, nothing(), lies).await;
}

#[tokio::test]
async fn what_an_honest_server_may_do_is_taken() {
    taken(&[
        ("PS256", |fake| {
            fake.signs = Signs::PS256;
            fake.header["alg"] = json!("PS256");
            fake.keys["keys"][0]["alg"] = Value::Null;
        }),
        ("ES256", |fake| {
            fake.signs = Signs::OfACurve(&OF_A_CURVE);
            fake.header["alg"] = json!("ES256");
            fake.keys["keys"] = json!([shown_of_a_curve(&OF_A_CURVE, "P-256", "first")]);
        }),
        ("a curve's key that says its algorithm", |fake| {
            fake.signs = Signs::OfACurve(&OF_A_CURVE);
            fake.header["alg"] = json!("ES256");
            fake.keys["keys"] = json!([shown_of_a_curve(&OF_A_CURVE, "P-256", "first")]);
            fake.keys["keys"][0]["alg"] = json!("ES256");
        }),
        ("PS256 by a key that says so", |fake| {
            fake.signs = Signs::PS256;
            fake.header["alg"] = json!("PS256");
            fake.keys["keys"][0]["alg"] = json!("PS256");
        }),
        ("as many keys as are read", |fake| {
            let keys = fake.keys["keys"].as_array_mut().unwrap();
            keys.resize(MOST_KEYS, json!({ "kty": "something new" }));
        }),
        ("an access token as long as can be", |fake| {
            fake.document["userinfo_endpoint"] = Value::Null;
            fake.claims["at_hash"] = Value::Null;
            fake.exchanged.1["access_token"] = json!("a".repeat(16 * 1024));
        }),
        ("a key that does not say its algorithm", |fake| {
            fake.keys["keys"][0]["alg"] = Value::Null
        }),
        ("one key, and a token that does not name it", |fake| {
            fake.header["kid"] = Value::Null
        }),
        ("a token that does not say what it is", |fake| {
            fake.header["typ"] = Value::Null
        }),
        ("keys for something else beside it", |fake| {
            let keys = fake.keys["keys"].as_array_mut().unwrap();
            keys.push(json!({ "kty": "OKP", "crv": "X25519", "x": "AA", "use": "enc" }));
            keys.push(json!({ "kty": "something new" }));
            keys.push(json!(7));
        }),
        ("the secret in the form", |fake| {
            fake.document["token_endpoint_auth_methods_supported"] = json!(["client_secret_post"])
        }),
        ("either, and then not in the form", |fake| {
            fake.document["token_endpoint_auth_methods_supported"] =
                json!(["client_secret_post", "client_secret_basic"])
        }),
        ("no name for itself, and it says so", |fake| {
            fake.document["authorization_response_iss_parameter_supported"] = json!(false)
        }),
        ("an answer as long as is read", |fake| {
            let document = fake.document.to_string();
            let room = LONGEST_ANSWER - document.len();
            instead(fake, DOCUMENT, 200, document + &" ".repeat(room));
        }),
        ("no more than the token has", |fake| {
            fake.document["userinfo_endpoint"] = Value::Null
        }),
    ])
    .await;
}

/// `hd` at Google, and what other servers have in its place.
#[tokio::test]
async fn a_claim_that_everybody_must_have_is_in_the_signed_token() {
    let login: Login = Fake::login_with(hallkeep_outside::Kind::OpenId {
        issuer: ISSUER.to_owned(),
        only: Some(OnlyWith {
            claim: "company".to_owned(),
            is: "northwind".to_owned(),
        }),
    });
    let mut fake = Fake::strict();
    fake.claims["company"] = json!("northwind");
    fake.signs_in(&login, nothing()).await.unwrap();
    for other in [
        json!("southwind"),
        json!("Northwind"),
        json!(["northwind"]),
        json!(true),
        Value::Null,
    ] {
        fake.claims["company"] = other.clone();
        // What is not signed does not count.
        fake.userinfo.1["company"] = json!("northwind");
        let said = fake.signs_in(&login, nothing()).await;
        assert_eq!(said.err(), Some(Fault::NotForThisAccount), "{other}");
    }
}
