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
    assert!(note(&login, "server_missing") && note(&login, "not_audited"));

    let read = json!({ "text": THEIR_METADATA });
    let read = api
        .post(&format!("{LOGINS}/metadata"), read, &admin)
        .await
        .good();
    assert_eq!(read["sign_in_host"], "sso.northwind.example");
    // It saves nothing.
    let at = format!("{LOGINS}/{id}");
    let mut now = api.get(&at, &admin).await.good();
    // Only read by itself does it say whose word it is.
    let by = now.as_object_mut().unwrap().remove("set_up_by");
    assert_eq!(by.unwrap()["name"], "admin");
    assert_eq!(now, login);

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

/// A certificate that stays is named by its fingerprint, in either case of its letters. Of one that the login does not
/// have it is said that the list was changed, and not that a certificate does not read.
#[tokio::test]
async fn a_certificate_that_stays_is_named_by_its_fingerprint() {
    let (api, admin) = start().await;
    let read = json!({ "text": THEIR_METADATA });
    let read = api.post(&format!("{LOGINS}/metadata"), read, &admin).await;
    let read = read.good();
    let new = json!({
        "kind": "saml", "title": "Northwind account",
        "saml": { "certificates": [read["certificates"][0]["pem"]] },
    });
    let login = api.post(LOGINS, new, &admin).await.good();
    let at = format!("{LOGINS}/{}", login["id"].as_str().unwrap());
    let there = login["saml"]["certificates"][0].clone();
    let small = there["fingerprint"].as_str().unwrap().to_lowercase();
    let kept = json!({ "saml": { "certificates": [format!(" {small} ")] } });
    let kept = api.patch(&at, kept, &admin).await.good();
    assert_eq!(kept["saml"]["certificates"], json!([there]));

    let of_none = ["AB"; 32].join(":");
    let gone = json!({ "saml": { "certificates": [of_none] } });
    let said = api.patch(&at, gone, &admin).await;
    assert_eq!(faults(&said)[0].0, "saml.certificates[0]", "{}", said.text);
    let is_said = "It was changed since you read it: this login has no certificate with that fingerprint now.";
    assert!(said.text.contains(is_said), "{}", said.text);
}

/// Refusal R69: which of the two reasons it is decides who is signed out, so nobody is given one.
#[tokio::test]
async fn a_certificate_of_a_login_in_use_goes_with_a_word_of_why() {
    let (api, admin) = start().await;
    let read = json!({ "text": THEIR_METADATA });
    let read = api.post(&format!("{LOGINS}/metadata"), read, &admin).await;
    let read = read.good();
    let said = read.clone();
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
    // One with the same key goes with it, so each says which that is.
    let twin = format!(
        "INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at)
        SELECT organization_id, login_id, 'twin', key_hash, ends_at FROM outside_certificates
        WHERE login_id = '{id}'"
    );
    api.fixture.database.run(twin).await;
    let signs = "UPDATE outside_certificates SET last_signed_at = now() WHERE certificate = 'twin'";
    api.fixture.database.run(signs.to_owned()).await;
    let two = api.get(&at, &admin).await.good();
    let two = two["saml"]["certificates"].as_array().unwrap();
    let twins: Vec<_> = two.iter().map(|one| &one["fingerprint"]).collect();
    assert_eq!(two[0]["same_key_as"], json!([twins[1]]));
    assert_eq!(two[1]["same_key_as"], json!([twins[0]]));
    let by_time = two
        .iter()
        .all(|one| one["signs_people_in"] == !one["last_signed_at"].is_null());
    let signing = two.iter().filter(|one| one["signs_people_in"] == true);
    assert!(by_time && signing.count() == 1, "{two:?}");
    // Another login of the same organization has one with that key, and goes on as it was: it is named.
    let other = json!({
        "kind": "saml", "title": "Dentists", "issuer": "https://other.example.com",
        "saml": { "certificates": [said["certificates"][0]["pem"]] },
    });
    let other = api.post(LOGINS, other, &admin).await.good();
    // It is another certificate there, as a server makes one anew for the key that it has.
    let anew = "INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at)
        SELECT c.organization_id, c.login_id, 'anew', c.key_hash, c.ends_at
            FROM outside_certificates c JOIN outside_logins l ON l.id = c.login_id WHERE l.title = 'Dentists';
        DELETE FROM outside_certificates c USING outside_logins l
            WHERE l.id = c.login_id AND l.title = 'Dentists' AND c.certificate <> 'anew'";
    api.fixture.database.run(anew.to_owned()).await;
    let dentists = format!("{LOGINS}/{}", other["id"].as_str().unwrap());
    let before = api.get(&dentists, &admin).await.good();
    let anew = before["saml"]["certificates"][0]["fingerprint"]
        .as_str()
        .unwrap();
    assert!(before["saml"]["certificates"][0]["key_may_be_known"] == false);
    assert!(anew != is_there && !note(&before, "known_key_here"));
    let known = json!({ "saml": { "certificates": [], "taken_because": "key_may_be_known" } });
    let gone = api.patch(&at, known, &admin).await.good();
    let mut notes = gone["notes"].as_array().unwrap().iter();
    let told = notes.find(|one| one["code"] == "key_at_others").unwrap();
    let detail = told["detail"].as_str().unwrap();
    assert!(
        detail.contains(&format!("is still at \"Dentists\" ({anew}), where nobody")),
        "{detail}"
    );
    assert!(!detail.contains("Northwind account"), "{detail}");
    let still = json!([{ "id": other["id"], "title": "Dentists", "enabled": false, "certificates": [anew] }]);
    assert_eq!(gone["key_still_at"], still);
    assert!(
        api.get(&at, &admin)
            .await
            .good()
            .get("key_still_at")
            .is_none()
    );
    // That login says it of itself from then on, in the list of them too.
    let marked = api.get(&dentists, &admin).await.good();
    assert_eq!(marked["saml"]["certificates"][0]["key_may_be_known"], true);
    assert!(note(&marked, "known_key_here"), "{marked}");
    let all = api.get(LOGINS, &admin).await.good();
    let mut all = all["logins"].as_array().unwrap().iter();
    let listed = all.find(|one| one["title"] == "Dentists").unwrap();
    assert_eq!(listed["saml"], marked["saml"]);
    // Whoever takes another one away for that reason reads that this one is still there.
    let good = "INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at)
        SELECT organization_id, id, 'good', sha256('good'::bytea), now() + interval '1 year'
            FROM outside_logins WHERE title = 'Dentists'";
    api.fixture.database.run(good.to_owned()).await;
    let wrong = json!({ "saml": { "certificates": [anew], "taken_because": "key_may_be_known" } });
    let wrong = api.patch(&dentists, wrong, &admin).await.good();
    assert_eq!(wrong["saml"]["certificates"].as_array().unwrap().len(), 1);
    let mut notes = wrong["notes"].as_array().unwrap().iter();
    let still = notes.find(|one| one["code"] == "known_key_here").unwrap();
    let detail = still["detail"].as_str().unwrap();
    assert!(
        detail.starts_with(&format!("Still there: {anew}.")),
        "{detail}"
    );
    assert_eq!(gone["saml"]["certificates"], json!([]));
    assert!(note(&gone, "key_was_known") && note(&gone, "server_missing"));

    // The server goes on naming it, and then it is marked, so that it can be left out.
    assert_eq!(said["certificates"][0]["key_may_be_known"], false);
    let again = json!({ "text": THEIR_METADATA });
    let again = api.post(&format!("{LOGINS}/metadata"), again, &admin).await;
    assert_eq!(again.good()["certificates"][0]["key_may_be_known"], true);
    let back = json!({ "saml": { "certificates": [said["certificates"][0]["pem"]] } });
    let refused = api.patch(&at, back, &admin).await;
    assert_eq!(
        faults(&refused)[0].0,
        "saml.certificates",
        "{}",
        refused.text
    );
    assert!(
        refused.text.contains("make another key")
            && refused
                .text
                .contains(said["certificates"][0]["fingerprint"].as_str().unwrap()),
        "{}",
        refused.text
    );
}

/// Refusal R69: whoever turns it on is told what it believes and who put that there, and is refused with the same when
/// they had not said it.
#[tokio::test]
async fn a_login_by_saml_is_turned_on_for_the_list_that_was_read() {
    let (api, admin) = start().await;
    let (database, a) = (&api.fixture.database, &api.fixture.a);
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
    let (id, at) = (
        login["id"].as_str().unwrap(),
        format!("{LOGINS}/{}", login["id"].as_str().unwrap()),
    );
    let theirs = login["saml"]["certificates"][0]["fingerprint"].clone();
    assert_eq!(login["saml"]["last_try"], json!(null));
    let by_hex = theirs.as_str().unwrap().replace(':', "");
    let ready = format!(
        "INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at,
            added_by_membership) VALUES ('{0}', '{id}', 'another', sha256('another'::bytea),
            now() + interval '900 days', '{1}');
        INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, '{2}', id FROM roles WHERE organization_id = '{0}' AND key = 'owner';
        UPDATE organizations SET rules = '{{\"methods\": [\"passkey\"], \"second_step\": false}}' WHERE id = '{0}';
        UPDATE outside_logins SET tried_at = now(), tried_by = '{2}', tried_with = '\\x{by_hex}',
            tried_name_is_address = true WHERE id = '{id}'",
        a.organization, a.member.membership, a.admin.membership
    );
    database.run(ready).await;

    let is = api.get(&at, &admin).await.good();
    let saml = &is["saml"];
    let all = saml["certificates"].as_array().unwrap();
    let other = all.iter().find(|one| one["fingerprint"] != theirs).unwrap();
    let signed = all.iter().find(|one| one["fingerprint"] == theirs).unwrap();
    assert_eq!(signed["in_last_try"], "signed");
    assert_eq!(other["in_last_try"], "nothing");
    // The one of the made-up server is an authority's, and `another` is nothing that could be read.
    assert_eq!(signed["is_authority"], true);
    assert_eq!(other["is_authority"], false);
    assert_eq!(other["same_key_as"], json!([]));
    let member = a.member.membership.to_string();
    assert_eq!(other["added_by"]["id"], member);
    assert_eq!(saml["last_try"]["certificate"], theirs);
    let people = saml["people"].as_array().unwrap();
    let you: Vec<_> = people
        .iter()
        .map(|one| (&one["id"], &one["is_you"]))
        .collect();
    assert_eq!(you.len(), 2, "{people:?}");
    assert!(you.contains(&(&json!(member), &json!(false))));

    let on = format!("{at}/turn-on");
    let version = is["version"].as_i64().unwrap();
    let turns_on = async |sent: Value, version: i64| {
        let asked = Asked {
            path: on.clone(),
            body: Some(sent),
            version: Some(etag(version)),
        };
        api.ask(&Method::POST, &asked, &admin).await
    };
    let doubt = "did not sign the last try, so nothing shows that it is that server's";
    for (sent, version, code) in [
        (json!({}), version, "outside_login_certificate_doubted"),
        (
            json!({ "kept_certificates": [theirs] }),
            version,
            "outside_login_certificate_doubted",
        ),
        (
            json!({ "kept_certificates": [other["fingerprint"]] }),
            version - 1,
            "version_old",
        ),
    ] {
        let said = turns_on(sent, version).await;
        assert_eq!(said.problem(), code, "{}", said.text);
        let detail = said.json()["detail"].as_str().unwrap().to_owned();
        for told in [
            doubt,
            "signed the last try. It was added by you on ",
            "It says that it may sign other certificates.",
            "\"https://sso.northwind.example/sign-in?a=b\"",
            "tells people apart by their email address",
            "\"member\" has the address \"",
        ] {
            assert!(detail.contains(told), "{told}: {detail}");
        }
    }
    let unknown = turns_on(json!({ "kept_certificates": ["AB:CD"] }), version).await;
    assert_eq!(faults(&unknown)[0].0, "kept_certificates[0]");
    assert_eq!(saml["last_try"]["name_is_address"], true);
    let small = other["fingerprint"].as_str().unwrap().to_lowercase();
    let kept = json!({ "kept_certificates": [small] });
    let said = turns_on(kept, version).await;
    assert_eq!(said.problem(), "outside_login_names_are_addresses");
    let told = said
        .text
        .contains("make sure that an address never goes to somebody else");
    assert!(told, "{}", said.text);
    assert!(said.text.contains("added by you on "), "{}", said.text);
    let kept = json!({
        "kept_certificates": [other["fingerprint"]],
        "names_are_addresses": true,
    });

    // An agent waits for an owner, who reads the same.
    let asked = Asked {
        path: on.clone(),
        body: Some(kept.clone()),
        version: Some(etag(version)),
    };
    let key = api.admin(a).await;
    let waits = api.ask(&Method::POST, &asked, &key).await;
    assert_eq!(waits.status, 202, "{}", waits.text);
    let waits = "/api/v1/organizations/org-a/approvals?waiting=true";
    let waits = api.get(waits, &admin).await;
    for told in [
        doubt,
        "added by you on ",
        "and tried by you on ",
        "Say no if you do not know",
        "New, not audited.",
        "tells people apart by their email address",
        "https://sso.northwind.example/sign-in?a=b",
    ] {
        assert!(waits.text.contains(told), "{told}: {}", waits.text);
    }

    let is_on = turns_on(kept, version).await.good();
    assert_eq!(is_on["enabled"], true);
    assert!(!note(&is_on, "not_audited") && !note(&is_on, "is_off"));
    // The log keeps what they gave their word on.
    let log = "/api/v1/organizations/org-a/audit-log?kind=outside_login_turned_on";
    let entry = api.get(log, &admin).await.good()["items"][0].clone();
    assert_eq!(entry["details"]["kept"], json!([other["fingerprint"]]));
    let sentence = entry["sentence"].as_str().unwrap();
    let kept = format!(
        "and kept the certificate {}, of which the last try shows nothing, and took it that its server tells people apart by their email address",
        other["fingerprint"].as_str().unwrap()
    );
    assert!(sentence.contains(&kept), "{sentence}");
    assert_eq!(is_on["saml"]["certificates"][0]["is_new"], false);

    // What the guide has to copy turns on one of which nothing is to be said, and gives no word for whoever copies it.
    let guide = include_str!("../../../../docs/saml-login/README.md");
    let mut lines = guide.lines();
    let line = lines.find(|line| line.starts_with("api ") && line.contains("/turn-on\""));
    let sent = line.unwrap().split_once(" -d '").unwrap().1;
    let sent: Value = serde_json::from_str(sent.split_once('\'').unwrap().0).unwrap();
    assert_eq!(sent, json!({}));
    let nothing_to_say = format!(
        "DELETE FROM outside_certificates WHERE login_id = '{id}' AND certificate = 'another';
        UPDATE outside_logins SET disabled_at = now(), tried_at = now(), tried_by = '{}',
            tried_with = '\\x{by_hex}', tried_name_is_address = false WHERE id = '{id}'",
        a.admin.membership
    );
    database.run(nothing_to_say).await;
    let version = api.get(&at, &admin).await.good()["version"]
        .as_i64()
        .unwrap();
    let is_on = turns_on(sent, version).await.good();
    assert_eq!(is_on["enabled"], true);
}
