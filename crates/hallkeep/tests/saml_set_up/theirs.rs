//! An organization's own login server that speaks SAML, set up by the API (ticket 45, part d, refusal R68).

use super::*;

const LOGINS: &str = "/api/v1/organizations/org-a/outside-logins";

fn note(login: &Value, code: &str) -> bool {
    let notes = login["notes"].as_array().unwrap();
    notes.iter().any(|note| note["code"] == code)
}

/// Our side is there first, then theirs is read from what it says of itself, looked at and saved.
#[tokio::test]
async fn a_login_by_saml_is_set_up_from_what_the_other_server_says() {
    let (api, admin) = start().await;
    let new = json!({ "kind": "saml", "title": "Northwind account" });
    let login = api.post(LOGINS, new, &admin).await.good();
    let id = login["id"].as_str().unwrap();
    let ours = format!("https://login.example.com/outside/saml/{id}");
    assert_eq!(login["saml"]["our_id"], ours);
    assert_eq!(login["return_address"], format!("{ours}/answer"));
    assert_eq!(
        (&login["issuer"], &login["enabled"]),
        (&json!(null), &json!(false))
    );
    assert!(note(&login, "server_missing") && note(&login, "only_to_try"));

    let read = json!({ "text": THEIR_METADATA });
    let read = api
        .post(&format!("{LOGINS}/metadata"), read, &admin)
        .await
        .good();
    assert_eq!(read["sign_in_host"], "sso.northwind.example");
    // It saves nothing.
    let at = format!("{LOGINS}/{id}");
    assert_eq!(api.get(&at, &admin).await.good(), login);

    let pem = &read["certificates"][0]["pem"];
    let sent = json!({
        "issuer": read["issuer"],
        "saml": {
            "sign_in_address": read["sign_in_address"],
            "certificates": [pem],
            "address_attribute": "mail",
        },
    });
    let set = api.patch(&at, sent, &admin).await.good();
    assert!(
        !note(&set, "server_missing") && !note(&set, "same_key"),
        "{set}"
    );
    let saml = &set["saml"];
    assert_eq!(
        saml["sign_in_address"],
        "https://sso.northwind.example/sign-in?a=b"
    );
    assert_eq!(saml["address_attribute"], "mail");
    let there = saml["certificates"][0].clone();
    assert_eq!(there["fingerprint"], read["certificates"][0]["fingerprint"]);
    assert_eq!(there["last_signed_at"], json!(null));

    // One that is there is known by its fingerprint, and what is not said stays.
    let same =
        json!({ "saml": { "certificates": [there["fingerprint"]], "address_attribute": null } });
    let set = api.patch(&at, same, &admin).await.good();
    assert_eq!(set["saml"]["certificates"], json!([there]));
    assert_eq!(set["saml"]["address_attribute"], json!(null));
    assert_eq!(set["issuer"], read["issuer"]);

    // The log has whose word is taken, by the certificate and the address.
    let log = api
        .get("/api/v1/organizations/org-a/audit-log?limit=5", &admin)
        .await;
    for part in [
        "sso.northwind.example/sign-in",
        there["fingerprint"].as_str().unwrap(),
    ] {
        assert!(log.text.contains(part), "{}", log.text);
    }
}

#[tokio::test]
async fn what_a_login_by_saml_cannot_have_is_refused_at_its_field() {
    let (api, admin) = start().await;
    let refused = async |method: &str, at: &str, sent: Value| {
        let said = match method {
            "POST" => api.post(at, sent, &admin).await,
            _ => api.patch(at, sent, &admin).await,
        };
        let fields = faults(&said).into_iter().map(|(field, _)| field);
        fields.collect::<Vec<_>>()
    };
    assert_eq!(
        refused("POST", LOGINS, json!({ "kind": "saml" })).await,
        ["title"]
    );
    let certificate = json!({
        "kind": "saml", "title": "Northwind account", "client_id": "hallkeep",
        "saml": { "certificates": ["a key"] },
    });
    let both = refused("POST", LOGINS, certificate).await;
    assert_eq!(both, ["client_id", "saml.certificates[0]"]);

    let new = json!({ "kind": "saml", "title": "Northwind account", "issuer": "https://sso.northwind.example" });
    let login = api.post(LOGINS, new.clone(), &admin).await.good();
    let at = format!("{LOGINS}/{}", login["id"].as_str().unwrap());
    // Two logins to one server, and another server by the same login.
    assert_eq!(refused("POST", LOGINS, new).await, ["issuer"]);
    let another = json!({ "issuer": "https://sso.evil.example" });
    assert_eq!(refused("PATCH", &at, another.clone()).await, ["issuer"]);
    // The crate that will use it has the last word on what it is.
    let unfit =
        json!({ "saml": { "sign_in_address": "https://sso.northwind.example/in?SAMLRequest=a" } });
    assert_eq!(refused("PATCH", &at, unfit).await, ["saml.sign_in_address"]);
    // No other kind has a server that is set later.
    let google = json!({ "kind": "google" });
    let google = api.post(LOGINS, google, &admin).await.good();
    let at = format!("{LOGINS}/{}", google["id"].as_str().unwrap());
    assert_eq!(refused("PATCH", &at, another).await, ["issuer"]);

    // Of metadata only what could be saved is shown.
    let at = format!("{LOGINS}/metadata");
    let numbers = THEIR_METADATA.replace(
        "https://sso.northwind.example/sign-in",
        "https://3405803783/sign-in",
    );
    for sent in [json!({ "text": METADATA }), json!({ "text": numbers })] {
        assert_eq!(refused("POST", &at, sent).await, ["text"]);
    }
    let address = json!({ "address": "https://notes.example.com/metadata" });
    assert_eq!(refused("POST", &at, address).await, ["address"]);
}

/// Refusal R69: which of the two reasons it is decides who is signed out, so nobody is given one.
#[tokio::test]
async fn a_certificate_of_a_login_in_use_goes_with_a_word_of_why() {
    let (api, admin) = start().await;
    let read = json!({ "text": THEIR_METADATA });
    let read = api.post(&format!("{LOGINS}/metadata"), read, &admin).await;
    let read = read.good();
    let new = json!({
        "kind": "saml", "title": "Northwind account", "issuer": read["issuer"],
        "saml": {
            "sign_in_address": read["sign_in_address"],
            "certificates": [read["certificates"][0]["pem"]],
        },
    });
    let login = api.post(LOGINS, new, &admin).await.good();
    let id = login["id"].as_str().unwrap();
    let at = format!("{LOGINS}/{id}");
    let is_there = &login["saml"]["certificates"][0]["fingerprint"];
    let turn = async |to: &str| {
        let sql = format!("UPDATE outside_logins SET disabled_at = {to} WHERE id = '{id}'");
        api.fixture.database.run(sql).await;
    };
    turn("NULL").await;
    assert!(note(
        &api.get(&at, &admin).await.good(),
        "certificate_not_used"
    ));
    // The list takes the place of what is there, so it is for what was read.
    let one = json!({ "saml": { "certificates": [is_there], "taken_because": "replaced" } });
    let blind = api.patch(&at, one, &admin).await;
    assert_eq!(faults(&blind)[0].0, "If-Match", "{}", blind.text);
    let read = etag(login["version"].as_i64().unwrap());
    for (sent, field) in [
        (json!({ "certificates": [] }), "taken_because"),
        (
            json!({ "certificates": [], "taken_because": "old" }),
            "taken_because",
        ),
        (
            json!({ "certificates": [], "taken_because": "replaced" }),
            "certificates",
        ),
        (
            json!({ "certificates": [is_there], "taken_because": "replaced" }),
            "taken_because",
        ),
        (json!({ "taken_because": "replaced" }), "taken_because"),
    ] {
        let asked = Asked {
            path: at.clone(),
            body: Some(json!({ "saml": sent })),
            version: Some(read.clone()),
        };
        let said = api.ask(&Method::PATCH, &asked, &admin).await;
        let fields = faults(&said).into_iter().map(|(field, _)| field);
        assert_eq!(
            fields.collect::<Vec<_>>(),
            [format!("saml.{field}")],
            "{sent}"
        );
    }
    turn("now()").await;
    let known = json!({ "saml": { "certificates": [], "taken_because": "key_may_be_known" } });
    let gone = api.patch(&at, known, &admin).await.good();
    assert_eq!(gone["saml"]["certificates"], json!([]));
    assert!(note(&gone, "key_was_known") && note(&gone, "server_missing"));
}
