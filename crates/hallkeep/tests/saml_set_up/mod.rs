//! Apps with SAML by the API: what is refused of them, and what an app is told.

use hallkeep_store::testing::{hold_changes, until_changes_wait};

use super::*;

mod theirs;

/// What an organization's own login server says of itself.
pub const THEIR_METADATA: &str = include_str!("../../../../tests/saml/metadata/northwind.xml");

/// What an app says of itself.
pub const METADATA: &str = r#"<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="https://notes.example.com">
<md:SPSSODescriptor AuthnRequestsSigned="true" protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol">
<md:AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" Location="https://notes.example.com/saml" index="3"/>
</md:SPSSODescriptor></md:EntityDescriptor>"#;

const SAML: &str = "/api/v1/organizations/org-a/saml";

/// Without a key and an app, and as a person, since an agent often waits for one.
async fn start() -> (Api, As) {
    let api = Api::start().await;
    let none = "DELETE FROM saml_connections; DELETE FROM saml_keys";
    api.fixture.database.run(none).await;
    let admin = api.console(api.fixture.a.admin.person).await;
    (api, admin)
}

fn notes() -> Value {
    json!({ "name": "notes", "title": "Notes", "saml": {
        "id": "https://notes.example.com",
        "addresses": [{ "address": "https://notes.example.com/saml" }],
    } })
}

/// The fields and codes of what was wrong.
fn faults(said: &Said) -> Vec<(String, String)> {
    assert_eq!(said.status, 422, "{}", said.text);
    said.problem();
    let said = said.json();
    let word = |fault: &Value, name: &str| fault[name].as_str().unwrap().to_owned();
    let faults = said["faults"].as_array().unwrap().iter();
    faults
        .map(|fault| (word(fault, "field"), word(fault, "code")))
        .collect()
}

/// Refusal R49.
#[tokio::test]
async fn an_app_with_saml_that_cannot_be_is_refused_and_makes_no_key() {
    let (api, admin) = start().await;
    let with = |change: &dyn Fn(&mut Value)| {
        let mut new = notes();
        change(&mut new);
        new
    };
    for (new, field, code) in [
        (
            with(&|new| new["saml"] = json!({ "id": "https://notes.example.com" })),
            "saml.addresses",
            "field_missing",
        ),
        (
            with(&|new| new["saml"] = json!({ "addresses": new["saml"]["addresses"] })),
            "saml.id",
            "field_missing",
        ),
        (
            with(&|new| new["saml"]["addresses"][0]["address"] = json!("javascript:alert(1)")),
            "saml.addresses[0]",
            "value_wrong",
        ),
        (
            with(&|new| new["saml"]["addresses"][0]["number"] = json!(65536)),
            "saml.addresses[0].number",
            "value_wrong",
        ),
        (
            with(&|new| new["saml"]["addresses"][0]["binding"] = json!("artifact")),
            "saml.addresses[0].binding",
            "field_unknown",
        ),
        (
            with(&|new| new["saml"]["certificates"] = json!(["AB:CD"])),
            "saml.certificates[0]",
            "value_wrong",
        ),
        (
            with(&|new| new["saml"]["checks_requests"] = json!(true)),
            "saml.certificates",
            "value_wrong",
        ),
        (
            with(&|new| new["saml"]["naming"] = json!({ "from": "groups" })),
            "saml.naming.from",
            "value_wrong",
        ),
        (
            with(&|new| new["saml"]["signed"] = json!("nothing")),
            "saml.signed",
            "value_wrong",
        ),
        (
            with(&|new| new["oidc"] = json!({ "public": true })),
            "saml",
            "value_wrong",
        ),
        (
            with(&|new| {
                new["template"] = json!("grafana");
                new["blanks"] = json!({ "app_url": "grafana.example.com" });
            }),
            "saml",
            "value_wrong",
        ),
    ] {
        let said = api.post(APPS, new, &admin).await;
        assert_eq!(faults(&said), [(field.to_owned(), code.to_owned())]);
    }
    let login = api.get(SAML, &admin).await.good();
    assert_eq!(login["keys"], json!([]));
    assert_eq!(login["notes"][0]["code"], "no_saml_key");
}

/// Of several addresses it is said which, of a new app and of one that is there.
#[tokio::test]
async fn an_address_in_a_list_that_cannot_be_is_told_with_its_place() {
    let (api, admin) = start().await;
    api.post(APPS, notes(), &admin).await.good();
    let at = |name: &str| json!({ "address": format!("https://notes.example.com/{name}") });
    let bad = json!({ "address": "javascript:alert(1)" });
    let long = at(&"a".repeat(3000));
    let numbered = |name: &str, number: u16| {
        let mut one = at(name);
        one["number"] = json!(number);
        one
    };
    for (list, told) in [
        (json!([at("a"), bad]), vec!["saml.addresses[1]"]),
        (
            json!([bad, at("a"), long]),
            vec!["saml.addresses[0]", "saml.addresses[2]"],
        ),
        (
            json!([at("a"), at("b"), at("a")]),
            vec!["saml.addresses[2]"],
        ),
        (
            json!([numbered("a", 1), at("b"), numbered("c", 1)]),
            vec!["saml.addresses[2]"],
        ),
        (json!([]), vec!["saml.addresses"]),
    ] {
        let mut new = notes();
        new["name"] = json!("other");
        new["saml"]["addresses"] = list.clone();
        let change = json!({ "saml": { "addresses": list } });
        let expected: Vec<_> = told
            .iter()
            .map(|field| ((*field).to_owned(), "value_wrong".to_owned()))
            .collect();
        assert_eq!(faults(&api.post(APPS, new, &admin).await), expected);
        let said = api.patch(&format!("{APPS}/notes"), change, &admin).await;
        assert_eq!(faults(&said), expected);
    }
}

#[tokio::test]
async fn an_app_with_saml_is_told_what_to_enter_and_changed_by_parts() {
    let (api, admin) = start().await;
    let login = api.get(SAML, &admin).await.good();
    let id = format!("{ISSUER}/saml/{}", api.fixture.a.organization);
    assert_eq!(login["id"], id);
    assert_eq!(login["sign_in_address"], format!("{id}/sign-in"));

    let mut new = notes();
    new["needs_full_name"] = json!(true);
    let said = api.post(APPS, new, &admin).await;
    assert_eq!(said.status, 201, "{}", said.text);
    let app = said.good();
    assert_eq!(app["needs_full_name"], true);
    let settings = &app["saml_settings"];
    assert_eq!(
        (&settings["id"], &app["settings"]),
        (&json!(id), &Value::Null)
    );
    assert_eq!(settings["sign_in_address"], login["sign_in_address"]);
    let certificate = &settings["certificates"][0];
    assert!(
        certificate["pem"]
            .as_str()
            .unwrap()
            .starts_with("-----BEGIN CERTIFICATE-----")
    );
    let naming = |app: &Value| {
        let naming = &app["saml"]["naming"];
        (naming["from"].clone(), naming["format"].clone())
    };
    assert_eq!(naming(&app), (json!("address"), json!("email")));
    let login = api.get(SAML, &admin).await.good();
    assert_eq!(&login["keys"][0]["certificate"], certificate);

    // A part that is not named stays, and the way a name is written goes with where it comes from.
    let at = format!("{APPS}/notes");
    let own = certificate["pem"].clone();
    let change = json!({ "saml": { "naming": { "from": "permanent_id" }, "certificates": [own] } });
    let app = api.patch(&at, change, &admin).await.good();
    assert_eq!(naming(&app), (json!("permanent_id"), json!("persistent")));
    assert_eq!(
        app["saml"]["addresses"][0]["address"],
        "https://notes.example.com/saml"
    );
    // One that the app has is known by its fingerprint.
    let change = json!({ "saml": { "certificates": [certificate["fingerprint"]], "checks_requests": true } });
    let app = api.patch(&at, change, &admin).await.good();
    let version = app["version"].clone();
    let codes: Vec<_> = app["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| &note["code"])
        .collect();
    assert!(codes.contains(&&json!("saml_requests_checked")), "{app}");

    // What changes the app beside it is a request of its own, and nothing of it is done.
    let both = json!({ "title": "Other", "saml": { "signed": "answer" } });
    let said = api.patch(&at, both, &admin).await;
    assert_eq!(
        faults(&said),
        [("saml".to_owned(), "value_wrong".to_owned())]
    );
    let none = json!({ "saml": { "certificates": [] } });
    let said = api.patch(&at, none.clone(), &admin).await;
    assert_eq!(
        faults(&said),
        [("saml.certificates".to_owned(), "value_wrong".to_owned())]
    );
    let said = api
        .post(&format!("{at}/saml/check"), none.clone(), &admin)
        .await;
    assert_eq!(
        faults(&said),
        [("saml.certificates".to_owned(), "value_wrong".to_owned())]
    );
    let checked = json!({ "saml": { "signed": "answer" } });
    let checked = api
        .post(&format!("{at}/saml/check"), checked, &admin)
        .await
        .good();
    assert_eq!(
        (&checked["saml"]["signed"], &checked["accounts_over"]),
        (&json!("answer"), &json!(0))
    );
    let app = api.get(&at, &admin).await.good();
    assert_eq!(
        (&app["version"], &app["saml"]["signed"]),
        (&version, &json!("both"))
    );

    // An app that uses the other way has nothing of this.
    api.post(
        APPS,
        json!({ "name": "closed", "oidc": { "public": true } }),
        &admin,
    )
    .await
    .good();
    for said in [
        api.patch(
            &format!("{APPS}/closed"),
            json!({ "saml": { "signed": "both" } }),
            &admin,
        )
        .await,
        api.post(
            &format!("{APPS}/closed/saml/check"),
            json!({ "saml": {} }),
            &admin,
        )
        .await,
        api.get(&format!("{APPS}/closed/saml/people"), &admin).await,
    ] {
        assert_eq!(
            (said.status, said.problem().as_str()),
            (409, "app_not_saml")
        );
    }
}

#[tokio::test]
async fn an_address_that_ends_a_word_says_so_before_and_after() {
    let (api, admin) = start().await;
    api.post(APPS, notes(), &admin).await.good();
    let mut second = notes();
    second["name"] = json!("notes-2");
    second["saml"]["addresses"][0]["address"] = json!("https://notes.example.com/2");
    second["saml"]["another_account"] = json!(true);
    api.post(APPS, second, &admin).await.good();
    let to = json!({ "saml": { "addresses": [{ "address": "https://notes.example.com/3" }] } });
    let at = format!("{APPS}/notes-2");
    let checked = api
        .post(&format!("{at}/saml/check"), to.clone(), &admin)
        .await
        .good();
    assert_eq!(
        (&checked["accounts_over"], &checked["people_who_would_wait"]),
        (&json!(1), &json!(0))
    );
    let told = |of: &Value| {
        let notes = of["notes"].as_array().unwrap().iter();
        let of: Vec<_> = notes
            .filter(|note| note["code"] == "another_account_over")
            .collect();
        assert!(of.len() < 2);
        of.first()
            .map(|note| note["detail"].as_str().unwrap().to_owned())
    };
    assert!(
        told(&checked)
            .unwrap()
            .starts_with("With this address the word ends that 1 other app")
    );
    // Said again in the same breath, it goes on.
    let mut again = to.clone();
    again["saml"]["another_account"] = json!(true);
    let kept = api
        .post(&format!("{at}/saml/check"), again, &admin)
        .await
        .good();
    assert_eq!(told(&kept), None);
    let changed = api.patch(&at, to, &admin).await.good();
    assert!(
        told(&changed)
            .unwrap()
            .starts_with("With this address the word ended")
    );
    assert_eq!(told(&api.get(&at, &admin).await.good()), None);
}

#[tokio::test]
async fn whoever_adds_an_app_with_the_id_of_others_is_told() {
    let (api, admin) = start().await;
    let shared = |app: &Value| {
        let mut notes = app["notes"].as_array().unwrap().iter();
        let shared = notes.find(|note| note["code"] == "saml_id_shared");
        shared.map(|note| note["detail"].as_str().unwrap().to_owned())
    };
    for (at, told) in [
        (1, None),
        (2, Some("that of \"Notes 1\".")),
        (5, Some("\"Notes 1\", \"Notes 2\".")),
        (6, Some("and 1 more.")),
    ] {
        let mut new = notes();
        new["name"] = json!(format!("notes-{at}"));
        new["title"] = json!(format!("Notes {at}"));
        new["saml"]["addresses"][0]["address"] = json!(format!("https://notes.example.com/{at}"));
        let app = api.post(APPS, new.clone(), &admin).await.good();
        let said = shared(&app);
        match told {
            None => assert_eq!(said, None),
            Some(told) => assert!(
                said.as_ref().is_some_and(|said| said.contains(told)),
                "{said:?}"
            ),
        }
        // Whoever said that it is another one knows of the others.
        if at == 5 {
            new["name"] = json!("notes-7");
            new["saml"]["addresses"][0]["address"] = json!("https://notes.example.com/7");
            new["saml"]["another_account"] = json!(true);
            let app = api.post(APPS, new, &admin).await.good();
            assert_eq!(shared(&app), None);
        }
    }

    // Asked before one is added, it is each that has the very id, and of this organization alone.
    let called = async |id: &str, by: &As| -> Vec<String> {
        let found = api.get(&format!("{APPS}?saml_id={id}"), by).await.good();
        let apps = found["items"].as_array().unwrap().iter();
        let names = apps.map(|app| app["name"].as_str().unwrap().to_owned());
        names.collect()
    };
    let all = called("https://notes.example.com", &admin).await;
    assert_eq!(all, ["notes-1", "notes-2", "notes-5", "notes-7", "notes-6"]);
    for near in [
        "https://Notes.example.com",
        "https://notes.example.com/",
        "%25",
    ] {
        assert_eq!(called(near, &admin).await, [""; 0]);
    }
    let theirs = api.console(api.fixture.b.admin.person).await;
    let found = "/api/v1/organizations/org-b/apps?saml_id=https://notes.example.com";
    assert_eq!(api.get(found, &theirs).await.good()["items"], json!([]));
    let both = format!("{APPS}?saml_id=https://notes.example.com&search=7&limit=1");
    assert_eq!(
        api.get(&both, &admin).await.good()["items"][0]["name"],
        "notes-7"
    );

    // Each of them says which others have it, and of which a person said that they are two accounts.
    let same = async |name: &str| -> Vec<(String, bool)> {
        let app = api.get(&format!("{APPS}/{name}"), &admin).await.good();
        let same = app["same_saml_id"].as_array().unwrap().iter();
        let read = |one: &Value| {
            (
                one["name"].as_str().unwrap().to_owned(),
                one["another_account"] == true,
            )
        };
        same.map(read).collect()
    };
    let named = |all: &[(&str, bool)]| -> Vec<_> {
        all.iter()
            .map(|(name, apart)| ((*name).to_owned(), *apart))
            .collect()
    };
    let others = [
        ("notes-1", false),
        ("notes-2", false),
        ("notes-5", false),
        ("notes-7", true),
    ];
    assert_eq!(same("notes-6").await.len(), 4);
    let of_7 = [
        ("notes-1", true),
        ("notes-2", true),
        ("notes-5", true),
        ("notes-6", false),
    ];
    assert_eq!(same("notes-7").await, named(&of_7));
    assert_eq!(
        same("notes-1").await,
        named(&[others[1], others[2], others[3], ("notes-6", false)])
    );

    // So is whoever gives an app such an id later, and nobody for a change of something else.
    let mut other = notes();
    other["name"] = json!("other");
    other["saml"] = json!({ "id": "https://other.example.com",
        "addresses": [{ "address": "https://other.example.com/saml" }] });
    assert_eq!(shared(&api.post(APPS, other, &admin).await.good()), None);
    assert_eq!(same("other").await, named(&[]));
    let at = format!("{APPS}/other");
    let same = json!({ "saml": { "id": "https://notes.example.com" } });
    let app = api.patch(&at, same, &admin).await.good();
    assert!(shared(&app).unwrap().contains("and 2 more."), "{app}");
    let signed = json!({ "saml": { "signed": "answer" } });
    assert_eq!(shared(&api.patch(&at, signed, &admin).await.good()), None);
}

/// Refusal R37.
#[tokio::test]
async fn a_key_that_does_not_open_is_not_let_sign() {
    let (api, admin) = start().await;
    let keys = format!("{SAML}/keys");
    let ids = |login: &Value| -> Vec<(String, String)> {
        let word = |key: &Value, name: &str| key[name].as_str().unwrap().to_owned();
        let keys = login["keys"].as_array().unwrap().iter();
        keys.map(|key| (word(key, "id"), word(key, "state")))
            .collect()
    };
    let first = ids(&api.post(&keys, json!({}), &admin).await.good());
    assert_eq!(first[0].1, "active");
    let both = ids(&api.post(&keys, json!({}), &admin).await.good());
    assert_eq!((&both[0], both[1].1.as_str()), (&first[0], "next"));
    let third = api.post(&keys, json!({}), &admin).await;
    assert_eq!(
        (third.status, third.problem().as_str()),
        (409, "saml_key_exists")
    );
    let sign = |id: &str| format!("{keys}/{id}/sign");
    let login = api.post(&sign(&both[1].0), json!({}), &admin).await.good();
    let states: Vec<_> = ids(&login).into_iter().map(|(_, state)| state).collect();
    assert_eq!(states, ["active", "former"]);
    let signs = api.delete(&format!("{keys}/{}", both[1].0), &admin).await;
    assert_eq!(
        (signs.status, signs.problem().as_str()),
        (409, "saml_key_signs")
    );

    // As after the ring was lost.
    let lost = format!(
        "SET session_replication_role = replica;
        UPDATE saml_keys SET private_key = 'sealed' WHERE id = '{}'",
        both[0].0
    );
    api.fixture.database.run(lost).await;
    let closed = api.post(&sign(&both[0].0), json!({}), &admin).await;
    assert_eq!(
        (closed.status, closed.problem().as_str()),
        (409, "saml_key_closed")
    );
    let login = api.get(SAML, &admin).await.good();
    assert_eq!(login["keys"][1]["certificate"], Value::Null);
    assert_eq!(login["notes"][0]["code"], "saml_key_closed");
    let closed = |of: &Value| {
        let notes = of["notes"].as_array().unwrap().iter();
        let closed = notes.filter(|note| note["code"] == "saml_key_closed");
        closed.cloned().collect::<Vec<_>>()
    };
    // The one that signs is whole, and what is beside it is nothing to an app.
    api.post(APPS, notes(), &admin).await.good();
    let app = format!("{APPS}/notes");
    assert_eq!(
        closed(&api.get(&app, &admin).await.good()),
        Vec::<Value>::new()
    );
    for other in ["wiki", &KeyId::new().to_string()] {
        let said = api.post(&sign(other), json!({}), &admin).await;
        assert_eq!(
            (said.status, said.problem().as_str()),
            (404, "saml_key_not_found")
        );
    }
    let ended = api
        .delete(&format!("{keys}/{}", both[0].0), &admin)
        .await
        .good();
    assert_eq!(ids(&ended).len(), 1);

    // When the one that signs is lost, an app is shown the next one's certificate, which signs nothing yet.
    // The app says the same of it as the login does.
    api.post(&keys, json!({}), &admin).await.good();
    let lost = "SET session_replication_role = replica;
        UPDATE saml_keys SET private_key = 'sealed' WHERE id = 'ACTIVE'"
        .replace("ACTIVE", &both[1].0);
    api.fixture.database.run(lost).await;
    let shown = api.get(&app, &admin).await.good();
    let certificates = &shown["saml_settings"]["certificates"];
    assert_eq!(certificates.as_array().unwrap().len(), 1);
    let login = api.get(SAML, &admin).await.good();
    assert_eq!(login["keys"][0]["certificate"], Value::Null);
    let said = closed(&shown);
    assert_eq!((said.len(), &said), (1, &closed(&login)));
    assert!(
        said[0]["detail"]
            .as_str()
            .unwrap()
            .contains("The key that signs does not open")
    );
}

/// Refusal R61. What an app is told to take is the key that it is answered with, and what is left to do is said of the
/// app, of the login and of the key that cannot be ended yet.
#[tokio::test]
async fn an_app_that_stays_with_a_key_says_so_until_it_goes_over() {
    let (api, admin) = start().await;
    let keys = format!("{SAML}/keys");
    api.post(APPS, notes(), &admin).await.good();
    let given = "UPDATE apps SET given_at = now() WHERE name = 'notes'";
    api.fixture.database.run(given).await;
    let both = api.post(&keys, json!({}), &admin).await.good();
    let [one, two] = [0, 1].map(|at| {
        let key = &both["keys"][at];
        let fingerprint = key["certificate"]["fingerprint"].clone();
        (key["id"].as_str().unwrap().to_owned(), fingerprint)
    });
    let sign = |id: &str| format!("{keys}/{id}/sign");
    let codes = |of: &Value| -> Vec<String> {
        let notes = of["notes"].as_array().unwrap().iter();
        let codes = notes.map(|note| note["code"].as_str().unwrap().to_owned());
        codes.filter(|code| code.starts_with("saml")).collect()
    };
    let to_take = async || {
        let app = api.get(&format!("{APPS}/notes"), &admin).await.good();
        let first = app["saml_settings"]["certificates"][0]["fingerprint"].clone();
        (first, codes(&app))
    };

    let wrong = json!({ "apps_stay": true, "app": "notes" });
    assert_eq!(
        faults(&api.post(&sign(&two.0), wrong, &admin).await),
        [("app".to_owned(), "value_wrong".to_owned())]
    );
    let app = |name: &str| json!({ "app": name });
    let early = api.post(&sign(&two.0), app("notes"), &admin).await;
    assert_eq!(
        (early.status, early.problem().as_str()),
        (409, "saml_key_not_begun")
    );
    assert_eq!(to_take().await, (one.1.clone(), Vec::new()));

    let stay = json!({ "apps_stay": true });
    let begun = api.post(&sign(&two.0), stay, &admin).await.good();
    assert_eq!(begun["keys"][0]["id"], two.0.as_str());
    assert_eq!(begun["apps_staying"][0]["name"], "notes");
    // Nothing changes for it, so it needs nothing yet.
    assert_eq!(codes(&begun), ["saml_apps_staying"]);
    assert_eq!(
        to_take().await,
        (one.1.clone(), vec!["saml_app_stays".to_owned()])
    );
    let ends = api.delete(&format!("{keys}/{}", one.0), &admin).await;
    assert_eq!(
        (ends.status, ends.problem().as_str()),
        (409, "saml_key_signs")
    );
    assert!(ends.text.contains("Notes"), "{}", ends.text);

    let unknown = api.post(&sign(&two.0), app("nothing"), &admin).await;
    assert_eq!(
        (unknown.status, unknown.problem().as_str()),
        (404, "app_not_found")
    );
    assert_eq!(unknown.json()["field"], "app");
    let done = api.post(&sign(&two.0), app("notes"), &admin).await.good();
    assert_eq!(done["apps_staying"], json!([]));
    assert_eq!(codes(&done), ["saml_apps_need_certificate"]);
    let detail = done["notes"][0]["detail"].as_str().unwrap();
    assert!(
        detail.contains(" its certificate: Notes (notes). "),
        "{detail}"
    );
    // It is said of what changed, and not again.
    let again = api.post(&sign(&two.0), app("notes"), &admin).await.good();
    assert_eq!(codes(&again), Vec::<String>::new());
    assert_eq!(to_take().await, (two.1.clone(), Vec::new()));

    // Back, and then the key is lost: only the app that stays with it is out, and it is told so.
    api.post(&sign(&one.0), app("notes"), &admin).await.good();
    let lost = format!(
        "SET session_replication_role = replica;
        UPDATE saml_keys SET private_key = 'sealed' WHERE id = '{}'",
        one.0
    );
    api.fixture.database.run(lost).await;
    let (shown, said) = to_take().await;
    assert_eq!(shown, two.1);
    assert_eq!(said, ["saml_key_closed", "saml_app_stays"]);
    let login = api.get(SAML, &admin).await.good();
    assert_eq!(codes(&login), ["saml_key_closed", "saml_apps_staying"]);
    let detail = login["notes"][0]["detail"].as_str().unwrap();
    assert!(detail.contains("Notes"), "{detail}");
    // The other one is lost too, as with the whole key ring. None can be made while there are two, and the old one
    // does not end while an app stays with it: at once for all is the way out, as after a theft.
    let lost =
        "SET session_replication_role = replica; UPDATE saml_keys SET private_key = 'sealed'";
    api.fixture.database.run(lost).await;
    for (body, code) in [
        (app("notes"), "saml_key_closed"),
        (json!({ "apps_stay": true }), "saml_key_closed"),
    ] {
        let said = api.post(&sign(&two.0), body, &admin).await;
        assert_eq!((said.status, said.problem().as_str()), (409, code));
    }
    let other = api.post(&sign(&one.0), json!({}), &admin).await;
    assert_eq!(other.problem(), "saml_key_closed");
    api.post(&sign(&two.0), json!({}), &admin).await.good();
    api.delete(&format!("{keys}/{}", one.0), &admin)
        .await
        .good();
    let third = api.post(&keys, json!({}), &admin).await.good();
    let third = third["keys"].as_array().unwrap().iter();
    let third = third.clone().find(|key| key["state"] == "next").unwrap();
    let id = third["id"].as_str().unwrap();
    api.post(&sign(id), json!({}), &admin).await.good();
    let shown = third["certificate"]["fingerprint"].clone();
    assert_eq!(to_take().await, (shown, Vec::new()));
}

/// When the key that signs does not open, whoever stays with the one before gets in as before. An agent has only the note to
/// go by, so what it says to do leads out, and puts no app on the lost key.
#[tokio::test]
async fn a_lost_key_that_signs_is_not_told_as_if_it_kept_everybody_out() {
    let (api, admin) = start().await;
    let keys = format!("{SAML}/keys");
    let sign = |id: &str| format!("{keys}/{id}/sign");
    api.post(APPS, notes(), &admin).await.good();
    let both = api.post(&keys, json!({}), &admin).await.good();
    let [one, two] = [0, 1].map(|at| both["keys"][at]["id"].as_str().unwrap().to_owned());
    let stay = json!({ "apps_stay": true });
    api.post(&sign(&two), stay.clone(), &admin).await.good();
    let mut other = notes();
    other["name"] = json!("other");
    other["title"] = json!("Other");
    other["saml"]["id"] = json!("https://other.example.com");
    api.post(APPS, other, &admin).await.good();
    let lost = format!(
        "SET session_replication_role = replica;
        UPDATE saml_keys SET private_key = 'sealed' WHERE id = '{two}'"
    );
    api.fixture.database.run(lost).await;

    let closed = |of: &Value| {
        let notes = of["notes"].as_array().unwrap().iter();
        let closed = notes.filter(|note| note["code"] == "saml_key_closed");
        closed.cloned().collect::<Vec<_>>()
    };
    let login = api.get(SAML, &admin).await.good();
    let app = api.get(&format!("{APPS}/other"), &admin).await.good();
    for said in [closed(&login), closed(&app)] {
        let [note] = said.as_slice() else {
            panic!("{said:?}")
        };
        let detail = note["detail"].as_str().unwrap();
        assert!(!detail.contains("sign in to an app with SAML"), "{detail}");
        assert!(
            detail.contains("before are not touched by it: ") && detail.contains("Notes"),
            "{detail}"
        );
        let fix = note["fix"].as_str().unwrap();
        assert!(fix.contains(&sign(&one)), "{fix}");
    }
    let notes = api.get(&format!("{APPS}/notes"), &admin).await.good();
    assert_eq!(closed(&notes), Vec::<Value>::new());
    // Nor does any other note send an app to the lost one.
    for (of, code) in [(&login, "saml_apps_staying"), (&notes, "saml_app_stays")] {
        let mut all = of["notes"].as_array().unwrap().iter();
        let note = all.find(|note| note["code"] == code).unwrap();
        assert!(!note["fix"].as_str().unwrap().contains(&two), "{note}");
        assert!(
            note["fix"].as_str().unwrap().contains("Do not put"),
            "{note}"
        );
        assert!(
            !note["detail"].as_str().unwrap().contains("the last here"),
            "{note}"
        );
    }

    let app = json!({ "app": "other" });
    api.post(&sign(&one), app, &admin).await.good();
    api.post(&sign(&one), stay, &admin).await.good();
    let left = api.delete(&format!("{keys}/{two}"), &admin).await.good();
    assert_eq!(left["apps_staying"], json!([]));
    assert_eq!(left["keys"][0]["id"], one.as_str());
    assert_eq!(closed(&left), Vec::<Value>::new());

    // Where no app stays with the one before, or that one does not open either, everybody is out, and that is said.
    let next = api.post(&keys, json!({}), &admin).await.good();
    let next = next["keys"][1]["id"].as_str().unwrap().to_owned();
    api.post(&sign(&next), json!({}), &admin).await.good();
    let lost = async |which: &str| {
        let lost = format!(
            "SET session_replication_role = replica;
            UPDATE saml_keys SET private_key = 'sealed' WHERE {which}"
        );
        api.fixture.database.run(lost).await;
        let login = api.get(SAML, &admin).await.good();
        closed(&login)[0]["detail"].as_str().unwrap().to_owned()
    };
    let everybody = "nobody can sign in to an app with SAML";
    let one_lost = lost("signs").await;
    assert!(one_lost.contains(everybody), "{one_lost}");
    let app = json!({ "app": "notes" });
    api.post(&sign(&one), app, &admin).await.good();
    let both_lost = lost("true").await;
    assert!(both_lost.contains(everybody), "{both_lost}");
}

/// Whatever is known of a change is said before it as it is said after, and one that is refused is refused
/// before too.
#[tokio::test]
async fn a_check_says_what_the_change_itself_does() {
    let (api, admin) = start().await;
    let made = api.post(APPS, notes(), &admin).await.good();
    let mut other = notes();
    other["name"] = json!("other");
    other["title"] = json!("Other");
    other["saml"]["id"] = json!("https://other.example.com");
    api.post(APPS, other, &admin).await.good();
    let at = format!("{APPS}/notes");
    let known = format!(
        "INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id)
        SELECT '{0}', '{1}', 'https://notes.example.com', pg_catalog.sha256('one'::bytea), 1, '{2}'",
        api.fixture.a.organization,
        made["id"].as_str().unwrap(),
        api.fixture.a.member.person.as_uuid(),
    );
    let codes = |of: &Value| {
        let notes = of["notes"].as_array().unwrap().iter();
        let about = [
            "another_account_over",
            "saml_id_shared",
            "saml_names_changed",
            "saml_names_meet",
        ];
        let notes = notes.map(|note| note["code"].as_str().unwrap().to_owned());
        notes
            .filter(|code| about.contains(&code.as_str()))
            .collect::<Vec<_>>()
    };
    let both = async |change: Value| {
        let change = json!({ "saml": change });
        let was = api.get(&at, &admin).await.good()["saml"].clone();
        let checked = api
            .post(&format!("{at}/saml/check"), change.clone(), &admin)
            .await;
        // Asking changes nothing.
        assert_eq!(api.get(&at, &admin).await.good()["saml"], was);
        let changed = api.patch(&at, change, &admin).await;
        if changed.status != 200 {
            assert_eq!(
                (checked.status, checked.problem()),
                (changed.status, changed.problem())
            );
            return vec![changed.problem()];
        }
        let (checked, changed) = (checked.good(), changed.good());
        assert_eq!(checked["saml"], changed["saml"]);
        assert_eq!(codes(&checked), codes(&changed));
        codes(&changed)
    };
    let none = Vec::<String>::new();
    let id = |id: &str| json!({ "id": id });
    let named = |from: &str| json!({ "naming": { "from": from } });

    // Nobody is known to it yet, so nobody is called something else.
    assert_eq!(both(named("permanent_id")).await, none);
    assert_eq!(both(named("address")).await, none);
    api.fixture.database.run(known).await;
    assert_eq!(both(named("permanent_id")).await, ["saml_names_changed"]);
    assert_eq!(both(named("permanent_id")).await, none);
    assert_eq!(both(json!({ "signed": "answer" })).await, none);

    // The other one has this id, and with it an address that this one has too.
    let shared = "https://other.example.com";
    assert_eq!(both(id(shared)).await, ["saml_address_taken"]);
    let aside = json!({ "id": shared,
        "addresses": [{ "address": "https://notes.example.com/aside" }] });
    assert_eq!(both(aside).await, ["saml_id_shared"]);
    let taken = json!({ "addresses": [{ "address": "https://notes.example.com/saml" }] });
    assert_eq!(both(taken).await, ["saml_address_taken"]);

    // Once somebody was given an id of their own, it is fixed.
    let own = format!(
        "INSERT INTO saml_person_ids (organization_id, app_id, membership_id, called)
        SELECT '{}', '{}', '{}', 'boss'",
        api.fixture.a.organization,
        made["id"].as_str().unwrap(),
        api.fixture.a.member.membership,
    );
    api.fixture.database.run(own).await;
    assert_eq!(both(id("https://new.example.com")).await, ["saml_id_fixed"]);
}

/// Each is right with what it read, and the two together would be an app that checks requests and has nothing to
/// check them with. The database does not take that. Whoever comes second is told that it was changed meanwhile,
/// which they can do something about.
#[tokio::test]
async fn of_two_changes_at_once_the_second_is_told_of_the_first() {
    let (api, admin) = start().await;
    let made = api.post(APPS, notes(), &admin).await.good();
    let own = made["saml_settings"]["certificates"][0]["pem"].clone();
    let at = format!("{APPS}/notes");
    let with = json!({ "saml": { "certificates": [own] } });
    api.patch(&at, with, &admin).await.good();

    let (store, here) = (&api.fixture.store, api.fixture.a.organization);
    let held = hold_changes(store, here).await;
    let none = json!({ "saml": { "certificates": [] } });
    let checks = json!({ "saml": { "checks_requests": true } });
    let ((), none, checks) = tokio::join!(
        async {
            // Both have read the app by then.
            until_changes_wait(store, here, 2).await;
            drop(held);
        },
        api.patch(&at, none, &admin),
        api.patch(&at, checks, &admin),
    );
    let mut said = [none.status, checks.status];
    said.sort_unstable();
    assert_eq!(said, [200, 412], "{} {}", none.text, checks.text);
    let saml = api.get(&at, &admin).await.good()["saml"].clone();
    let has_none = saml["certificates"] == json!([]);
    assert!(!(has_none && saml["checks_requests"] == true), "{saml}");
}

/// Refusal R49.
#[tokio::test]
async fn metadata_is_shown_and_saves_nothing() {
    let (api, admin) = start().await;
    let at = format!("{SAML}/metadata");
    for (sent, field) in [
        (json!({}), "text"),
        (
            json!({ "text": METADATA, "address": "https://notes.example.com/metadata" }),
            "text",
        ),
        (json!({ "text": "<a/>" }), "text"),
        (
            json!({ "address": "https://notes.example.com/other" }),
            "address",
        ),
    ] {
        let said = api.post(&at, sent, &admin).await;
        assert_eq!(
            faults(&said),
            [(field.to_owned(), "value_wrong".to_owned())]
        );
    }
    for sent in [
        json!({ "text": METADATA }),
        json!({ "address": "https://notes.example.com/metadata" }),
    ] {
        let said = api.post(&at, sent, &admin).await.good();
        assert_eq!(said["id"], "https://notes.example.com");
        assert_eq!(
            said["addresses"],
            json!([{ "address": "https://notes.example.com/saml", "number": 3 }])
        );
        assert_eq!(
            (&said["signs_requests"], &said["same_id"]),
            (&json!(true), &json!([]))
        );
    }
    let apps = api.get(&format!("{APPS}?name=notes"), &admin).await;
    assert!(!apps.text.contains("notes.example.com"), "{}", apps.text);
    let app = api.post(APPS, notes(), &admin).await.good();
    let said = api
        .post(&at, json!({ "text": METADATA }), &admin)
        .await
        .good();
    assert_eq!(said["same_id"][0]["id"], app["id"]);
}

/// What kind of name an app asks for decides whether anybody gets in, so it is said before the app is added.
#[tokio::test]
async fn metadata_says_what_to_add_the_app_with_for_the_names_that_it_asks_for() {
    let (api, admin) = start().await;
    let at = format!("{SAML}/metadata");
    let (address, id) = (("email", "address"), ("persistent", "permanent_id"));
    let (not_said, not_made) = ("saml_name_format_not_said", "saml_name_format_not_made");
    for (kinds, shown, (format, from), note) in [
        (
            &["1.1:nameid-format:emailAddress"][..],
            &["email"][..],
            address,
            None,
        ),
        (
            &["1.1:nameid-format:unspecified"],
            &["unspecified"],
            address,
            None,
        ),
        (&["2.0:nameid-format:persistent"], &["persistent"], id, None),
        (&[], &[], address, Some(not_said)),
        (
            &["2.0:nameid-format:transient"],
            &["transient"],
            address,
            Some(not_made),
        ),
        (
            &["1.1:nameid-format:X509SubjectName"],
            &["other"],
            address,
            Some(not_made),
        ),
        // It may ask for the first, and gets one of the others if it does not.
        (
            &[
                "2.0:nameid-format:transient",
                "2.0:nameid-format:persistent",
            ],
            &["transient", "persistent"],
            id,
            Some(not_made),
        ),
        (
            &[
                "1.1:nameid-format:emailAddress",
                "2.0:nameid-format:persistent",
                "2.0:nameid-format:entity",
                "2.0:nameid-format:encrypted",
            ],
            &["email", "persistent", "other"],
            address,
            None,
        ),
    ] {
        let kind = |one: &&str| {
            format!("<md:NameIDFormat>urn:oasis:names:tc:SAML:{one}</md:NameIDFormat>")
        };
        let kinds: String = kinds.iter().map(kind).collect();
        let service = "<md:AssertionConsumerService ";
        let text = METADATA.replace(service, &format!("{kinds}{service}"));
        let said = api.post(&at, json!({ "text": text }), &admin).await.good();
        assert_eq!(said["name_formats"], json!(shown));
        assert_eq!(said["naming"], json!({ "format": format, "from": from }));
        let notes = said["notes"].as_array().unwrap().iter();
        let codes: Vec<_> = notes.map(|one| one["code"].as_str().unwrap()).collect();
        assert_eq!(codes, note.into_iter().collect::<Vec<_>>(), "{kinds}");
        // It is taken as it stands.
        let mut new = notes_as(&said["naming"]);
        new["name"] = json!(format!("notes-{}", KeyId::new()));
        new["saml"]["another_account"] = json!(true);
        new["saml"]["addresses"][0]["address"] =
            json!(format!("https://notes.example.com/{}", KeyId::new()));
        let app = api.post(APPS, new, &admin).await.good();
        assert_eq!(app["saml"]["naming"]["format"], format);
    }
}

fn notes_as(naming: &Value) -> Value {
    let mut new = notes();
    new["saml"]["naming"] = naming.clone();
    new
}

/// Whoever turns it on reads what the app does not get any more: before, in the answer, and on the page where
/// somebody allows it. An agent waits for that as soon as somebody was given the app.
#[tokio::test]
async fn an_app_that_is_answered_anyway_says_so_wherever_it_is_turned_on() {
    let (api, admin) = start().await;
    let agent = api.admin(&api.fixture.a).await;
    let ask = "UPDATE organizations SET agents_need_approval = true";
    api.fixture.database.run(ask).await;
    let words = "If \"Notes\" asks for a second step, for another way to sign in or for another kind of name, people get in without that, unless your own rules ask for it.";
    let said = |of: &Value| {
        let notes = of["notes"].as_array().unwrap().iter();
        let notes = notes.filter(|note| note["code"] == "saml_answered_anyway");
        let notes: Vec<_> = notes.map(|note| note["detail"].clone()).collect();
        assert!(notes.iter().all(|one| one == words), "{notes:?}");
        !notes.is_empty()
    };
    let app = api.post(APPS, notes(), &admin).await.good();
    assert_eq!(app["saml"]["answers_anyway"], false);
    assert!(!said(&app));
    let at = format!("{APPS}/notes");
    let set = |on: bool| json!({ "saml": { "answers_anyway": on } });
    let check = format!("{at}/saml/check");
    assert!(said(&api.post(&check, set(true), &admin).await.good()));
    assert!(!said(&api.post(&check, set(false), &admin).await.good()));
    assert_eq!(
        api.get(&at, &admin).await.good()["saml"]["answers_anyway"],
        false
    );

    // Nobody has it yet.
    let on = api.patch(&at, set(true), &agent).await.good();
    assert!(said(&on) && on["saml"]["answers_anyway"] == true, "{on}");
    assert!(said(&api.get(&at, &admin).await.good()));
    assert!(!said(&api.post(&check, set(true), &admin).await.good()));
    // What is not named stays.
    let signed = json!({ "saml": { "signed": "answer" } });
    assert!(said(&api.patch(&at, signed, &admin).await.good()));
    assert!(!said(&api.patch(&at, set(false), &agent).await.good()));

    let person = api.fixture.a.member.membership.to_string();
    let access = json!({ "app": app["id"], "person": person });
    let given = format!("{}/access", APPS.trim_end_matches("/apps"));
    api.post(&given, access, &admin).await.good();
    let waits = api.patch(&at, set(true), &agent).await;
    assert_eq!(waits.status, 202, "{}", waits.text);
    let asked = waits.json()["approval"].clone();
    assert_eq!(asked["risks"], json!(["changes_sign_in_rules"]));
    let told = asked["says"][0].as_str().unwrap();
    assert!(told.contains("people get in without that"), "{told}");
    assert_eq!(
        api.get(&at, &admin).await.good()["saml"]["answers_anyway"],
        false
    );
    let mut new = notes();
    new["name"] = json!("notes-2");
    new["saml"]["id"] = json!("https://notes.example.org");
    new["saml"]["addresses"][0]["address"] = json!("https://notes.example.org/saml");
    new["saml"]["answers_anyway"] = json!(true);
    assert!(said(&api.post(APPS, new, &admin).await.good()));
}

/// Refusals R36 and R44.
#[tokio::test]
async fn somebody_is_given_the_id_that_the_app_knows() {
    let (api, admin) = start().await;
    api.post(APPS, notes(), &admin).await.good();
    let at = format!("{APPS}/notes/saml/people");
    let (robin, sam) = (
        api.fixture.a.admin.membership,
        api.fixture.a.member.membership,
    );
    let give = |person: hallkeep_core::MembershipId, id: &str| json!({ "person": person.to_string(), "id_there": id });
    let unfit = api.post(&at, give(robin, "a\u{202e}b"), &admin).await;
    assert_eq!(
        (unfit.status, unfit.problem().as_str()),
        (422, "saml_person_id_unfit")
    );
    let given = api.post(&at, give(robin, "robin-7"), &admin).await.good();
    let listed = api.get(&at, &admin).await.good();
    assert_eq!(listed["items"], json!([given]));
    assert_eq!(
        (&given["person"]["id"], &given["id_there"]),
        (&json!(robin.to_string()), &json!("robin-7"))
    );
    let taken = api.post(&at, give(sam, "robin-7"), &admin).await;
    assert_eq!(
        (taken.status, taken.problem().as_str()),
        (409, "saml_person_id_taken")
    );
    let gone = api.delete(&format!("{at}/{robin}"), &admin).await.good();
    assert_eq!(gone, given["person"]);
    let was = api.post(&at, give(sam, "robin-7"), &admin).await;
    assert_eq!(
        (was.status, was.problem().as_str()),
        (409, "saml_person_id_was_taken")
    );
    let mut knowing = give(sam, "robin-7");
    knowing["was"] = json!([robin.to_string()]);
    api.post(&at, knowing, &admin).await.good();

    // At another account of the service it is said what becomes of it there, and the answer says both ways.
    let mut other = notes();
    other["name"] = json!("notes-2");
    other["title"] = json!("Notes 2");
    other["saml"]["addresses"][0]["address"] = json!("https://notes.example.com/second");
    other["saml"]["another_account"] = json!(true);
    api.post(APPS, other, &admin).await.good();
    let there = format!("{APPS}/notes-2/saml/people");
    let mut knowing = give(robin, "robin-7");
    knowing["was"] = json!([robin.to_string(), sam.to_string()]);
    let open = api.post(&there, knowing.clone(), &admin).await;
    assert_eq!(
        (open.status, open.problem().as_str()),
        (409, "saml_person_id_was_taken")
    );
    for said in [
        "is also called \\\"robin-7\\\" at \\\"Notes\\\", which has the same id. If both are one account, both would be the same person there.",
        "\\\"at_other_accounts\\\": \\\"kept\\\"",
        "\\\"at_other_accounts\\\": \\\"given_up\\\"",
    ] {
        assert!(open.text.contains(said), "{}", open.text);
    }
    // They never had it at this one.
    assert!(!open.text.contains("this id belonged"), "{}", open.text);
    knowing["at_other_accounts"] = json!("both");
    let unfit = api.post(&there, knowing.clone(), &admin).await;
    assert_eq!(unfit.status, 422, "{}", unfit.text);
    knowing["at_other_accounts"] = json!("kept");
    api.post(&there, knowing, &admin).await.good();
}

/// Two people have one name, each at an app of their own, and one app gets to the place of the other. Whoever looks at
/// it before reads who waits then, as does whoever makes a plan of it, and the answer says it too.
#[tokio::test]
async fn who_waits_where_two_apps_meet_is_told_before_and_after() {
    for (is_said, says) in [(false, false), (true, false), (true, true)] {
        let how = format!("{is_said} {says}");
        let (api, admin) = start().await;
        api.post(APPS, notes(), &admin).await.good();
        let mut other = notes();
        other["name"] = json!("notes-2");
        other["title"] = json!("Notes 2");
        other["saml"]["addresses"][0]["address"] = json!("https://notes.example.com/second");
        let id = if is_said {
            other["saml"]["another_account"] = json!(true);
            "https://notes.example.com"
        } else {
            "https://notes-2.example.com"
        };
        other["saml"]["id"] = json!(id);
        api.post(APPS, other, &admin).await.good();
        let (robin, sam) = (
            api.fixture.a.admin.membership.to_string(),
            api.fixture.a.member.membership.to_string(),
        );
        let first = json!({ "person": sam, "id_there": "boss" });
        api.post(&format!("{APPS}/notes/saml/people"), first, &admin)
            .await
            .good();
        let mut second = json!({ "person": robin, "id_there": "boss", "was": [sam] });
        if is_said {
            second["at_other_accounts"] = json!("kept");
        }
        api.post(&format!("{APPS}/notes-2/saml/people"), second, &admin)
            .await
            .good();

        let to = "https://notes.example.com/saml/";
        let mut change = json!({ "saml": { "addresses": [{ "address": to }] } });
        if says {
            change["saml"]["another_account"] = json!(true);
        }
        let is_over = is_said && !says;
        let code = if is_over {
            "another_account_over"
        } else {
            "saml_names_meet"
        };
        let told = |of: &Value, begins: &str| {
            let notes = of["notes"].as_array().unwrap().iter();
            let [note] = &notes.filter(|one| one["code"] == code).collect::<Vec<_>>()[..] else {
                panic!("{how}: {of}")
            };
            let (detail, fix) = (note["detail"].as_str().unwrap(), note["fix"].as_str());
            assert!(detail.starts_with(begins), "{how}: {detail}");
            let waits = "This app and \"Notes\" know different people by one name: ";
            assert!(detail.contains(waits), "{how}: {detail}");
            for who in ["member", "admin"] {
                assert!(detail.contains(who), "{how}: {detail}");
            }
            let fix = fix.unwrap().to_owned();
            assert!(
                fix.contains("/apps/notes-2/saml/people\" gives it"),
                "{how}: {fix}"
            );
            assert!(
                fix.contains("at one address a name is one person's"),
                "{how}: {fix}"
            );
            assert!(!fix.contains("{organization}"), "{how}: {fix}");
        };
        let begins = if is_over {
            "With this address the word ends"
        } else {
            "With this it is in one place with \"Notes\"."
        };
        let at = format!("{APPS}/notes-2");
        let checked = api
            .post(&format!("{at}/saml/check"), change.clone(), &admin)
            .await
            .good();
        let counts = (&checked["accounts_over"], &checked["people_who_would_wait"]);
        assert_eq!(counts, (&json!(u32::from(is_over)), &json!(2)), "{how}");
        told(&checked, begins);
        let file = format!(
            "[apps.notes-2]\ntitle = \"Notes 2\"\n[apps.notes-2.saml]\nid = \"{id}\"\naddresses = [{{ address = \"{to}\" }}]\nanother_account = {says}\n"
        );
        let plan = json!({ "file": "main", "text": file });
        let plans = "/api/v1/organizations/org-a/plans";
        let plan = api.post(plans, plan, &admin).await.good();
        told(
            &plan,
            &format!("About the app \"Notes 2\" (notes-2): {begins}"),
        );
        let done = api.patch(&at, change, &admin).await.good();
        told(&done, begins.trim_end_matches("ends"));
    }
}
