//! Apps that sign people in by SAML, against the running program (ticket 32d). An app here writes its requests
//! by hand and looks at nothing but what the page posts to it. That what it gets is signed as others read it
//! is held in `crates/saml/tests`, and with an app that python3-saml makes in `scripts/test-saml`.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod saml_explained;
mod support;

use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::{
    Acting, NewSamlApp, NewSamlKey, OrganizationId, Ref, SamlAddress, SamlApp, SamlApps,
    SamlAttribute, SamlChange, SamlConnection, SamlLogins, SamlNameFormat, SamlNameFrom,
    SamlNaming, SamlSigned, SamlSignsFor, SamlSource,
};
use hallkeep_saml_sign_in::{certificate, new_key};
use hallkeep_store::testing::until;
use reqwest::Url;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Executor};
use support::{BROWSER, Browser, ISSUER, POLICY, Page, Passkey, Server};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

const STATE: &str = "the app's \"state\" & <more>";
const PROTECTED: &str = "urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport";
const PASSWORD: &str = "urn:oasis:names:tc:SAML:2.0:ac:classes:Password";
const SEVERAL: &str = "https://refeds.org/profile/mfa";
const KERBEROS: &str = "urn:oasis:names:tc:SAML:2.0:ac:classes:Kerberos";
/// The person's address is theirs, and they said that the organization may show it.
const IS_THEIRS: &str = "SET session_replication_role = replica;
    UPDATE person_emails SET verified_at = now(); UPDATE memberships SET address_said = true";
const NOT_SAID: &str =
    "SET session_replication_role = replica; UPDATE memberships SET address_said = false";

/// An app of the one organization, which everybody who is here now has access to.
struct App {
    saml: SamlApp,
    organization: OrganizationId,
    id: String,
    address: String,
}

/// What came back to the app.
struct Answer {
    said: String,
    state: Option<String>,
}

async fn connect(server: &Server, name: &str, change: impl FnOnce(&mut SamlConnection)) -> App {
    let organization = "SELECT id FROM organizations ORDER BY created_at LIMIT 1";
    let organization: OrganizationId = server.database.value(organization).await.parse().unwrap();
    let (by, now) = (Acting::operator(organization), OffsetDateTime::now_utc());
    let key = new_key(&server.key_ring(), organization, now).unwrap();
    let short = name.to_lowercase();
    let mut connection = SamlConnection {
        id: format!("https://{short}.example.com/metadata"),
        addresses: vec![SamlAddress {
            address: format!("https://{short}.example.com/acs?a=1&b=2"),
            number: Some(0),
        }],
        // Any will do for an app's own.
        certificates: vec![certificate(&key.certificate).unwrap()],
        checks_requests: false,
        naming: SamlNaming {
            format: SamlNameFormat::Persistent,
            from: SamlNameFrom::PermanentId,
            within: None,
            meant_for: None,
        },
        attributes: Vec::new(),
        signed: SamlSigned::Both,
        answers_anyway: false,
    };
    change(&mut connection);
    let id = connection.id.clone();
    let address = connection.addresses[0].address.clone();
    let new = NewSamlApp {
        name: short,
        title: name.to_owned(),
        launch_address: None,
        needs_full_name: false,
        template: None,
        connection,
        another_account: false,
    };
    let made = server.store.add_saml_app(&by, &new, &key, None, now).await;
    let saml = made.unwrap().into_inner();
    let access = format!(
        "INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), organization_id, '{}', id FROM memberships
        WHERE organization_id = '{organization}'",
        saml.app.id
    );
    server.database.run(access).await;
    App {
        saml,
        organization,
        id,
        address,
    }
}

/// It is told the first and the last name, each by itself.
fn by_both_names(connection: &mut SamlConnection) {
    let told = [
        ("first", SamlSource::GivenName),
        ("last", SamlSource::FamilyName),
    ];
    let told = told.map(|(name, from)| SamlAttribute {
        name: name.to_owned(),
        from,
    });
    connection.attributes = told.to_vec();
}

fn by_address(connection: &mut SamlConnection) {
    connection.naming.format = SamlNameFormat::Email;
    connection.naming.from = SamlNameFrom::Address;
}

/// How an app asks for one of these ways to sign in.
fn wants(classes: &[&str]) -> String {
    let class = |one| format!("<a:AuthnContextClassRef>{one}</a:AuthnContextClassRef>");
    let classes: String = classes.iter().map(class).collect();
    format!("<p:RequestedAuthnContext Comparison=\"exact\">{classes}</p:RequestedAuthnContext>")
}

fn at(when: OffsetDateTime) -> String {
    when.format(&Rfc3339).unwrap()
}

/// What stands in the first element of this name.
fn within<'a>(document: &'a str, name: &str) -> Option<&'a str> {
    let (_, after) = document.split_once(name)?;
    let (_, after) = after.split_once('>')?;
    Some(after.split_once("</")?.0)
}

fn attribute<'a>(document: &'a str, name: &str) -> Option<&'a str> {
    let (_, after) = document.split_once(&format!(" {name}=\""))?;
    Some(after.split_once('"')?.0)
}

/// What a browser makes of it.
fn read(escaped: &str) -> String {
    let mut text = escaped.to_owned();
    for (sign, plain) in [
        ("&#60;", "<"),
        ("&#62;", ">"),
        ("&#34;", "\""),
        ("&#39;", "'"),
        ("&#38;", "&"),
    ] {
        text = text.replace(sign, plain);
    }
    text
}

impl App {
    fn path(&self) -> String {
        format!("/saml/{}", self.organization)
    }

    /// Its request with an id, more attributes and more elements.
    fn request(&self, id: &str, attributes: &str, elements: &str) -> String {
        let (issuer, now) = (&self.id, at(OffsetDateTime::now_utc()));
        self.written(
            &format!("ID=\"{id}\" Version=\"2.0\" IssueInstant=\"{now}\" {attributes}"),
            issuer,
            elements,
        )
    }

    fn written(&self, attributes: &str, issuer: &str, elements: &str) -> String {
        format!(
            r#"<p:AuthnRequest xmlns:p="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:a="urn:oasis:names:tc:SAML:2.0:assertion" {attributes}><a:Issuer>{issuer}</a:Issuer>{elements}</p:AuthnRequest>"#
        )
    }

    /// Where the app sends someone with it. It is packed as one piece that is not made any shorter.
    fn sends(&self, request: &str) -> String {
        let length = u16::try_from(request.len()).unwrap();
        let (first, second) = (length.to_le_bytes(), (!length).to_le_bytes());
        let packed = [&[1], &first[..], &second, request.as_bytes()].concat();
        let mut url = Url::parse(ISSUER).unwrap();
        url.query_pairs_mut()
            .append_pair("SAMLRequest", &STANDARD.encode(packed))
            .append_pair("RelayState", STATE);
        format!("{}/sign-in?{}", self.path(), url.query().unwrap())
    }

    fn asking(&self, attributes: &str, elements: &str) -> String {
        let id = format!("_{}", Uuid::now_v7());
        self.sends(&self.request(&id, attributes, elements))
    }

    /// What the page brings to the app. It has to be the page for that, and to lead to the app's address.
    #[track_caller]
    fn answer(&self, page: &Page) -> Answer {
        assert_eq!(page.status, 200, "{}", page.body);
        // The one page whose form may lead to another site (ADR 0008).
        let policy = page.header("content-security-policy");
        assert_eq!(
            policy.replace("form-action https:;", "form-action 'self';"),
            POLICY
        );
        assert!(policy.contains("form-action https:;"), "{policy}");
        assert_eq!(page.header("x-frame-options"), "DENY");
        assert_eq!(page.header("cache-control"), "no-store");
        assert_eq!(page.body.matches("<form").count(), 1);
        let (_, form) = page.body.split_once("<form ").unwrap();
        assert_eq!(
            read(attribute(&format!(" {form}"), "action").unwrap()),
            self.address
        );
        let title = &self.saml.app.title;
        assert!(
            form.contains(&format!(">Go on to {title}</button>")),
            "{form}"
        );
        let field = |name: &str| {
            let (_, after) = form.split_once(&format!("name=\"{name}\" value=\""))?;
            Some(read(after.split_once('"')?.0))
        };
        let said = STANDARD.decode(field("SAMLResponse").unwrap()).unwrap();
        let said = String::from_utf8(said).unwrap();
        assert_eq!(
            read(attribute(&said, "Destination").unwrap()).replace("&amp;", "&"),
            self.address
        );
        assert!(said.contains(&format!("{ISSUER}{}", self.path())), "{said}");
        assert!(said.contains("SignatureValue"), "{said}");
        Answer {
            said,
            state: field("RelayState"),
        }
    }

    /// The same, when nobody is let in: the last word of the status.
    #[track_caller]
    fn error(&self, page: &Page) -> String {
        let answer = self.answer(page);
        assert!(!answer.said.contains("<saml2:Assertion"), "{}", answer.said);
        assert!(!answer.said.contains("status:Success"));
        assert_eq!(answer.state.as_deref(), Some(STATE));
        let (_, last) = answer.said.rsplit_once("SAML:2.0:status:").unwrap();
        last.split_once('"').unwrap().0.to_owned()
    }

    /// The class that the answer names.
    #[track_caller]
    fn class(&self, page: &Page) -> String {
        let said = self.answer(page).said;
        within(&said, "AuthnContextClassRef").unwrap().to_owned()
    }
}

impl Answer {
    fn name(&self) -> &str {
        within(&self.said, "NameID").unwrap()
    }
}

async fn through_sign_in(browser: &mut Browser, passkey: &mut Passkey, path: &str) -> Page {
    let sign_in = browser.get(path).await.onward();
    assert!(sign_in.starts_with("/sign-in?request="), "{sign_in}");
    let done = browser.sign_in(&sign_in, passkey).await.onward();
    assert!(done.starts_with("/saml/continue?request="), "{done}");
    browser.get(&done).await
}

/// The last thing in the organization's log of this kind, and none in the installation's own.
async fn logged(server: &Server, kind: &str) -> Value {
    let entry = format!(
        "SELECT details || jsonb_build_object('by', actor_name, 'reference', reference) FROM audit_log
        WHERE kind = '{kind}' AND organization_id IS NOT NULL ORDER BY id DESC LIMIT 1"
    );
    serde_json::from_str(&server.database.value(entry).await).unwrap()
}

async fn count(server: &Server, table: &str) -> String {
    let count = format!("SELECT count(*) FROM {table}");
    server.database.value(count).await
}

#[tokio::test]
async fn an_app_signs_someone_in_by_saml() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", |connection| {
        connection.attributes = vec![SamlAttribute {
            name: "displayName".to_owned(),
            from: SamlSource::Name,
        }];
    })
    .await;

    let metadata = server.browser().get(&app.path()).await;
    assert_eq!(metadata.status, 200);
    assert_eq!(
        metadata.header("content-type"),
        "application/samlmetadata+xml"
    );
    assert_eq!(
        attribute(&metadata.body, "entityID"),
        Some(&*format!("{ISSUER}{}", app.path()))
    );
    let sign_in = format!("Location=\"{ISSUER}{}/sign-in\"", app.path());
    assert_eq!(
        metadata.body.matches(&sign_in).count(),
        2,
        "{}",
        metadata.body
    );

    let mut browser = server.browser();
    let destination = format!("Destination=\"{ISSUER}{}/sign-in\"", app.path());
    let path = app.sends(&app.request("_one", &destination, ""));
    let page = through_sign_in(&mut browser, &mut passkey, &path).await;
    let first = app.answer(&page);
    assert_eq!(attribute(&first.said, "InResponseTo"), Some("_one"));
    assert_eq!(first.state.as_deref(), Some(STATE));
    assert_eq!(within(&first.said, "AttributeValue"), Some("Robin Vega"));
    assert!(
        first.said.contains(&format!(">{}<", app.id)),
        "{}",
        first.said
    );
    // It is not Hallkeep's own id, which an app could compare with another's.
    let own = server.database.value("SELECT id FROM people").await;
    assert_ne!(first.name(), own);
    // The request is over, and its cookie with it.
    assert!(
        !browser.cookies.keys().any(|name| name.starts_with(BROWSER)),
        "{:?}",
        browser.cookies
    );
    let opened = logged(&server, "app_opened").await;
    assert_eq!(
        (&opened["by"], &opened["app"]["title"]),
        (&json!("Robin Vega"), &json!("Wiki"))
    );

    // Refusal R35. The same request does not let anybody in twice, whoever sends it.
    let again = browser.get(&path).await;
    assert_eq!(again.status, 410, "{}", again.body);
    // Another does at once, and says the same of them.
    let page = browser.get(&app.asking("", "")).await;
    assert_eq!(app.answer(&page).name(), first.name());

    // As a form of the app's own page sends it, without any cookie of ours.
    let request = STANDARD.encode(app.request("_posted", &destination, ""));
    let sent = [("SAMLRequest", request.as_str()), ("RelayState", STATE)];
    let posted = format!("{}/sign-in", app.path());
    let mut without = server.browser();
    let to = without.send_form(&posted, &sent).await.onward();
    assert!(to.starts_with("/saml/continue?request="), "{to}");
    browser.cookies.append(&mut without.cookies);
    let page = browser.get(&to).await;
    let answer = app.answer(&page);
    assert_eq!(attribute(&answer.said, "InResponseTo"), Some("_posted"));
    assert_eq!(
        (answer.name(), answer.state.as_deref()),
        (first.name(), Some(STATE))
    );
    // And whoever has to sign in on the way.
    let request = STANDARD.encode(app.request("_later", "", ""));
    let mut browser = server.browser();
    let to = browser
        .send_form(&posted, &[("SAMLRequest", &request)])
        .await
        .onward();
    let page = through_sign_in(&mut browser, &mut passkey, &to).await;
    let answer = app.answer(&page);
    assert_eq!((answer.name(), &answer.state), (first.name(), &None));
}

/// The other server's admin needs it before anything is set up here, and nobody learns from it whether there is such a
/// login.
#[tokio::test]
async fn our_metadata_for_an_outside_login_says_the_same_of_any() {
    let server = Server::start().await;
    server.set_up().await;
    let id = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";
    let at = format!("/outside/saml/{id}");
    let said = server.browser().get(&at).await;
    assert_eq!(said.status, 200);
    assert_eq!(said.header("content-type"), "application/samlmetadata+xml");
    let ours = format!("{ISSUER}{at}");
    assert_eq!(attribute(&said.body, "entityID"), Some(&*ours));
    let answers = format!("Location=\"{ours}/answer\"");
    assert_eq!(said.body.matches(&answers).count(), 1, "{}", said.body);
    assert_eq!(
        server.browser().get("/outside/saml/northwind").await.status,
        404
    );
}

/// Refusal R61. Two apps that hold one certificate each. Each is answered with the key that it was given, by every
/// way in, before, between and after, and nobody notices that the other one changed.
#[tokio::test]
async fn each_app_is_answered_with_the_key_that_it_was_given() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let [wiki, notes] = [
        connect(&server, "Wiki", |_| ()).await,
        connect(&server, "Notes", |_| ()).await,
    ];
    let (store, by, now) = (
        &server.store,
        Acting::operator(wiki.organization),
        OffsetDateTime::now_utc(),
    );
    // The first was made with the first app, and only its certificate matters here.
    let one = store
        .saml_keys(&by)
        .await
        .unwrap()
        .unwrap()
        .active()
        .clone();
    let one = NewSamlKey {
        organization: wiki.organization,
        id: one.id,
        certificate: one.certificate,
        ends_at: one.ends_at,
        private_key: one.private_key,
    };
    let two = new_key(&server.key_ring(), wiki.organization, now).unwrap();
    store.add_next_saml_key(&by, &two, now).await.unwrap();
    let mut signs = async |app: &App, key: &NewSamlKey, other: &NewSamlKey| {
        let open = format!("{}/open/{}", app.path(), app.saml.app.id);
        for path in [app.asking("", ""), open] {
            let said = app.answer(&browser.get(&path).await).said;
            assert!(is_signed_by(&said, key) && !is_signed_by(&said, other));
        }
        // What is no answer to who they are is signed as well.
        let quiet = app.asking("IsPassive=\"true\"", "");
        let nobody = app.answer(&server.browser().get(&quiet).await).said;
        assert!(is_signed_by(&nobody, key) && !is_signed_by(&nobody, other));
    };
    // In which order the metadata names the two.
    let names = async || {
        let metadata = server.browser().get(&wiki.path()).await.body;
        let metadata: String = metadata.split_whitespace().collect();
        let mut all = [&one, &two].map(|key| metadata.find(&STANDARD.encode(&key.certificate)));
        let first = if all[0] < all[1] { one.id } else { two.id };
        all.sort();
        assert!(all[0].is_some());
        first
    };
    let sign = async |key: &NewSamlKey, signs_for: SamlSignsFor| {
        let keys = store.sign_with_saml_key(&by, key.id, &signs_for, now).await;
        keys.unwrap();
    };
    let alone = |app: &App| SamlSignsFor::App(Ref::Id(app.saml.app.id));

    signs(&wiki, &one, &two).await;
    signs(&notes, &one, &two).await;
    assert_eq!(names().await, one.id);
    sign(&two, SamlSignsFor::New).await;
    signs(&wiki, &one, &two).await;
    signs(&notes, &one, &two).await;
    let added = connect(&server, "Board", |_| ()).await;
    signs(&added, &two, &one).await;
    assert_eq!(names().await, one.id);

    sign(&two, alone(&notes)).await;
    signs(&wiki, &one, &two).await;
    signs(&notes, &two, &one).await;
    sign(&one, alone(&notes)).await;
    signs(&notes, &one, &two).await;
    sign(&two, alone(&notes)).await;
    assert_eq!(names().await, one.id);

    // The key that an app stays with is lost, and the other one is still not put in its place.
    let sealed = |with: &str| {
        format!(
            "SET session_replication_role = replica;
            UPDATE saml_keys SET private_key = {with} WHERE id = '{}'",
            one.id
        )
    };
    server.database.run(sealed("private_key || 'x'")).await;
    let page = server
        .browser()
        .get(&wiki.asking("IsPassive=\"true\"", ""))
        .await;
    assert_eq!(page.status, 500, "{}", page.body);
    signs(&notes, &two, &one).await;
    let whole = "substring(private_key FROM 1 FOR length(private_key) - 1)";
    server.database.run(sealed(whole)).await;
    signs(&wiki, &one, &two).await;

    sign(&two, alone(&wiki)).await;
    signs(&wiki, &two, &one).await;
    signs(&notes, &two, &one).await;
    assert_eq!(names().await, two.id);
    store.end_saml_key(&by, one.id).await.unwrap();
    signs(&wiki, &two, &one).await;
}

/// From the page of their apps, where nobody asked for it.
#[tokio::test]
async fn an_app_with_saml_opens_from_the_page_of_somebodys_apps() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", |_| ()).await;
    let path = format!("{}/open/{}", app.path(), app.saml.app.id);
    let apps = browser.get("/apps").await.body;
    assert!(
        apps.contains(&format!("<a href=\"{path}\">Wiki</a>")),
        "{apps}"
    );
    let answer = app.answer(&browser.get(&path).await);
    assert!(!answer.said.contains("InResponseTo"), "{}", answer.said);
    assert_eq!(answer.state, None);
    // By somebody who is not signed in too.
    let page = through_sign_in(&mut server.browser(), &mut passkey, &path).await;
    assert_eq!(app.answer(&page).name(), answer.name());
    // An app that has an address of its own begins there.
    let launch = "UPDATE apps SET launch_address = 'https://wiki.example.com/'";
    server.database.run(launch).await;
    let apps = browser.get("/apps").await.body;
    assert!(
        apps.contains("<a href=\"https://wiki.example.com/\">Wiki</a>"),
        "{apps}"
    );

    // Refusal R49. Nothing of it is anybody else's to open.
    for nobody in [
        format!("{}/open/{}", app.path(), Uuid::now_v7()),
        format!("/saml/{}/open/{}", Uuid::now_v7(), app.saml.app.id),
        format!("{}/open/wiki", app.path()),
        format!("/saml/{}", Uuid::now_v7()),
        "/saml/northwind-dental".to_owned(),
    ] {
        assert_eq!(browser.get(&nobody).await.status, 404, "{nobody}");
    }
    server.database.run("DELETE FROM access").await;
    let refused = browser.get(&path).await.onward();
    assert!(refused.starts_with("/no-access?request="), "{refused}");
    assert_eq!(count(&server, "app_sessions").await, "2");
}

/// Refusal R49. Whatever is wrong with a request, no answer goes anywhere, and the page names nothing that was
/// sent. An admin finds in the log what it was.
#[tokio::test]
async fn a_request_that_does_not_hold_is_answered_nowhere() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", |_| ()).await;
    let strict = connect(&server, "Notes", |connection| {
        connection.checks_requests = true
    })
    .await;
    let now = OffsetDateTime::now_utc();
    let written = |attributes: &str, when, issuer: &str| {
        let attributes = format!(
            "ID=\"_{}\" IssueInstant=\"{}\" {attributes}",
            Uuid::now_v7(),
            at(when)
        );
        app.sends(&app.written(&attributes, issuer, ""))
    };
    let holds = "Version=\"2.0\"";
    let evil = "https://evil.example.com";
    let at_evil = format!("{holds} AssertionConsumerServiceURL=\"{evil}/acs\"");
    let to_evil = format!("{holds} Destination=\"{evil}/saml\"");
    let good = app.asking("", "");
    let twice = format!("{good}&{}", good.split_once('?').unwrap().1);
    let garbage = format!("{}/sign-in?SAMLRequest=evil.example.com", app.path());
    let none = format!("{}/sign-in", app.path());
    let hour = time::Duration::HOUR;
    for (what, path, status, why) in [
        ("another app", written(holds, now, evil), 400, "app_unknown"),
        (
            "another address",
            written(&at_evil, now, &app.id),
            400,
            "redirect_address",
        ),
        (
            "another server",
            written(&to_evil, now, &app.id),
            400,
            "unreadable",
        ),
        (
            "old",
            written(holds, now - hour, &app.id),
            410,
            "unreadable",
        ),
        (
            "early",
            written(holds, now + hour, &app.id),
            400,
            "unreadable",
        ),
        (
            "version",
            written("Version=\"1.1\"", now, &app.id),
            400,
            "not_supported",
        ),
        (
            "unsigned",
            written(holds, now, &strict.id),
            400,
            "app_not_proven",
        ),
        ("twice", twice, 400, "unreadable"),
        ("garbage", garbage, 400, "unreadable"),
        ("nothing", none, 400, "unreadable"),
    ] {
        let page = browser.get(&path).await;
        assert_eq!(page.status, status, "{what}: {}", page.body);
        assert!(
            !page.body.contains("evil") && !page.body.contains("<form"),
            "{what}: {}",
            page.body
        );
        assert_eq!(page.header("content-security-policy"), POLICY);
        let noted = logged(&server, "app_request_refused").await;
        assert_eq!(noted["why"], why, "{what}: {noted}");
        assert!(
            !noted.to_string().contains("evil") || what == "another address",
            "{noted}"
        );
        if status == 400 {
            let number = noted["reference"].as_str().unwrap();
            assert!(page.body.contains(number), "{what}: {}", page.body);
        }
    }
    // As a form, a field that is there twice is not read either.
    let request = STANDARD.encode(app.request("_1", "", ""));
    let fields = [
        ("SAMLRequest", request.as_str()),
        ("RelayState", "a"),
        ("RelayState", "b"),
    ];
    let page = server
        .browser()
        .send_form(&format!("{}/sign-in", app.path()), &fields)
        .await;
    assert_eq!(page.status, 400);
    let long = "a".repeat(1024 * 1024);
    let fields = [("SAMLRequest", long.as_str())];
    let page = server
        .browser()
        .send_form(&format!("{}/sign-in", app.path()), &fields)
        .await;
    assert_eq!(page.status, 400);
    // Something that looks first takes nothing up.
    assert_eq!(browser.head(&good).await.status, 405);
    assert_eq!(count(&server, "app_sessions").await, "0");
    assert_eq!(count(&server, "pending_requests").await, "0");
    app.answer(&browser.get(&good).await);
}

/// Refusal R49. What waited while somebody signed in is held against the app as it is when they are back.
#[tokio::test]
async fn an_app_that_was_changed_meanwhile_is_answered_as_it_is_now() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", |_| ()).await;
    for (change, back, status) in [
        (
            "UPDATE saml_connections SET checks_requests = true",
            "UPDATE saml_connections SET checks_requests = false",
            400,
        ),
        (
            "UPDATE saml_addresses SET address = 'https://wiki.example.com/new'",
            "UPDATE saml_addresses SET address = 'https://wiki.example.com/acs?a=1&b=2'",
            400,
        ),
    ] {
        let mut browser = server.browser();
        let sign_in = browser.get(&app.asking("", "")).await.onward();
        let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
        server.database.run(change).await;
        let page = browser.get(&done).await;
        assert_eq!(page.status, status, "{change}: {}", page.body);
        assert!(!page.body.contains("<form"), "{}", page.body);
        server.database.run(back).await;
        app.answer(&browser.get(&done).await);
    }
    // Nobody else can take up what waits for one browser.
    let mut browser = server.browser();
    let sign_in = browser.get(&app.asking("", "")).await.onward();
    let going_on = sign_in.replace("/sign-in", "/saml/continue");
    assert_eq!(server.browser().get(&going_on).await.status, 410);
    // Going on without signing in leads back.
    assert_eq!(browser.get(&going_on).await.onward(), sign_in);
}

/// Whether this very key signed the document, in each place where it is signed. Of all that is signed only the list of what is, which
/// names no space of its own: the others hold what a whole answer is.
fn is_signed_by(document: &str, key: &NewSamlKey) -> bool {
    let parts = document.split("<ds:SignedInfo").skip(1);
    let all = parts.map(|part| {
        let (list, after) = part.split_once("</ds:SignedInfo>").unwrap();
        // As it is written before it is signed: with its space, and no element without an end of its own.
        let mut whole = "<ds:SignedInfo".to_owned();
        if !list.split('>').next().unwrap().contains("xmlns:ds") {
            whole += " xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\"";
        }
        let mut rest = list;
        while let Some((before, after)) = rest.split_once("/>") {
            let name = before.rsplit_once('<').unwrap().1;
            let name = name.split_whitespace().next().unwrap();
            whole += &format!("{before}></{name}>");
            rest = after;
        }
        whole += &format!("{rest}</ds:SignedInfo>");
        let value: String = within(after, "<ds:SignatureValue")
            .unwrap()
            .split_whitespace()
            .collect();
        // An RSA key of 2048 bits as a certificate has it, which begins the same in each.
        const BEGINS: [u8; 19] = [
            0x30, 0x82, 0x01, 0x22, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d,
            0x01, 0x01, 0x01, 0x05, 0x00,
        ];
        let mut places = key.certificate.windows(BEGINS.len());
        let at = places.position(|some| some == BEGINS).unwrap();
        let public = &key.certificate[at..at + 0x122 + 4];
        let value = STANDARD.decode(value).unwrap();
        UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, public)
            .verify(whole.as_bytes(), &value)
            .is_ok()
    });
    let all: Vec<bool> = all.collect();
    assert!(!all.is_empty() && all.iter().all(|one| *one == all[0]));
    all[0]
}

/// What a page of ours still has to know is asked before the sign-in is saved. Whoever is told that it did not work can
/// send the same request again: once it is saved, that is over.
#[tokio::test]
async fn a_sign_in_that_a_page_could_not_be_made_for_can_be_tried_again() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", |_| ()).await;
    let mut browser = server.browser();
    let page = through_sign_in(&mut browser, &mut passkey, &app.asking("", "")).await;
    app.answer(&page);
    let before = count(&server, "app_sessions").await;

    // Only the question whose the app is cannot be answered.
    let fails = "CREATE FUNCTION fails() RETURNS boolean LANGUAGE plpgsql AS $$ BEGIN
            IF current_query() LIKE 'SELECT organization_id, id FROM apps WHERE id = ANY%' THEN
                RAISE EXCEPTION 'on purpose' USING ERRCODE = 'query_canceled';
            END IF;
            RETURN true;
        END $$;
        CREATE POLICY fails ON apps AS RESTRICTIVE FOR SELECT USING (fails())";
    server.database.run(fails).await;
    let asked = app.asking("", "");
    let quietly = app.asking("IsPassive=\"true\"", "");
    for path in [&asked, &quietly] {
        let page = browser.get(path).await;
        assert_eq!(page.status, 503, "{}", page.body);
    }
    assert_eq!(count(&server, "app_sessions").await, before);

    server.database.run("DROP POLICY fails ON apps").await;
    app.answer(&browser.get(&asked).await);
    app.answer(&browser.get(&quietly).await);
}

/// An app that asks for no page gets an answer whatever happens, and it is no name.
#[tokio::test]
async fn an_app_that_wants_no_page_is_told_that_nobody_came() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", |_| ()).await;
    let quiet = || app.asking("IsPassive=\"true\"", "");
    assert_eq!(
        app.error(&server.browser().get(&quiet()).await),
        "NoPassive"
    );
    app.answer(&browser.get(&quiet()).await);
    server.database.run("DELETE FROM access").await;
    assert_eq!(app.error(&browser.get(&quiet()).await), "RequestDenied");
    let refused = logged(&server, "app_refused").await;
    assert_eq!(refused["by"], "Robin Vega");

    // One that wants them to sign in again gets that, and once is enough.
    let access = "INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), a.organization_id, a.id, m.id FROM apps a, memberships m";
    server.database.run(access).await;
    let forced = "ForceAuthn=\"true\"";
    let page = through_sign_in(&mut browser, &mut passkey, &app.asking(forced, "")).await;
    app.answer(&page);
    let both = app.asking("ForceAuthn=\"true\" IsPassive=\"true\"", "");
    assert_eq!(app.error(&browser.get(&both).await), "NoPassive");
    // Refusal R60: an outside login says that a browser was open at that server, and not that they are here.
    let sign_in = browser.get(&app.asking(forced, "")).await.onward();
    server.comes_by_an_outside_login().await;
    let back = sign_in.replace("/sign-in", "/saml/continue");
    assert_eq!(browser.get(&back).await.onward(), sign_in);
    // Whoever is sent there reads whose login a button leads to.
    let page = server.browser().get(&sign_in).await;
    let button = "/outside/go/";
    assert!(page.body.contains(button) && page.body.contains("<small>The login of "));
}

/// Refusal R48. `decide_access` says yes first, by the organization's own rules, and only then is it looked at
/// what of that is what the app asks for.
#[tokio::test]
async fn an_app_that_asks_for_a_way_to_sign_in_gets_it_or_no_name() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", |_| ()).await;
    let set = async |methods: &str, second_step: bool, proofs: &[&str]| {
        let rules = format!(
            "UPDATE organizations SET rules = '{{\"methods\": [{methods}], \"second_step\": {second_step}}}'"
        );
        server.database.run(rules).await;
        let proofs: String = proofs
            .iter()
            .map(|method| {
                format!(
            "INSERT INTO session_proofs (id, session_id, person_id, method, proven_at, passkey_id)
            SELECT gen_random_uuid(), s.id, s.person_id, '{method}', now(),
                CASE '{method}' WHEN 'passkey' THEN (SELECT id FROM passkeys LIMIT 1) END
            FROM sessions s WHERE s.revoked_at IS NULL;"
        )
            })
            .collect();
        let proofs =
            format!("SET session_replication_role = replica; DELETE FROM session_proofs; {proofs}");
        server.database.run(proofs).await;
    };
    // What the person proved, and which of the three classes the app gets for it.
    let every = "\"passkey\", \"password\", \"email_code\"";
    for (second_step, proofs, met) in [
        (false, &["passkey"][..], [true, false, true]),
        (false, &["password"], [true, true, false]),
        (true, &["password", "totp"], [true, true, true]),
        // Whoever reads their mail can have a password sent there, so it is no second factor.
        (false, &["email_code"], [true, false, false]),
        (false, &["password", "email_code"], [true, true, false]),
    ] {
        for (class, is_met) in [PROTECTED, PASSWORD, SEVERAL].into_iter().zip(met) {
            set(every, second_step, proofs).await;
            // Without a page, so that nobody is sent to prove more.
            let page = browser
                .get(&app.asking("IsPassive=\"true\"", &wants(&[class])))
                .await;
            if is_met {
                assert_eq!(app.class(&page), class, "{proofs:?}");
            } else {
                assert_eq!(app.error(&page), "NoAuthnContext", "{proofs:?} {class}");
                let noted = logged(&server, "app_request_refused").await;
                assert_eq!(
                    (&noted["why"], &noted["by"]),
                    (&json!("way_of_sign_in"), &json!("Robin Vega"))
                );
            }
        }
    }
    // The organization's rules come first: what they do not take opens nothing, whatever the app would take.
    set("\"passkey\"", false, &["email_code"]).await;
    let page = browser
        .get(&app.asking("IsPassive=\"true\"", &wants(&[PROTECTED])))
        .await;
    assert_eq!(app.error(&page), "NoPassive");
    // What the rules did not need is not counted either.
    set("\"password\"", false, &["password", "email_code"]).await;
    let page = browser.get(&app.asking("", &wants(&[PASSWORD]))).await;
    assert_eq!(app.class(&page), PASSWORD);

    // Whoever can still do it is asked to, once.
    set(every, false, &["password"]).await;
    let asks = app.asking("", &wants(&[SEVERAL]));
    let page = through_sign_in(&mut browser, &mut passkey, &asks).await;
    assert_eq!(app.class(&page), SEVERAL);
    set(every, false, &["password"]).await;
    let sign_in = browser
        .get(&app.asking("", &wants(&[SEVERAL])))
        .await
        .onward();
    let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
    set(every, false, &["password"]).await;
    assert_eq!(app.error(&browser.get(&done).await), "NoAuthnContext");
    // And nobody for what there is not here.
    let page = browser.get(&app.asking("", &wants(&[KERBEROS]))).await;
    assert_eq!(app.error(&page), "NoAuthnContext");

    // The same for what they would be called: another kind of name than the app is set up to get.
    let policy = |format| {
        format!(
            "<p:NameIDPolicy Format=\"urn:oasis:names:tc:SAML:{format}\" AllowCreate=\"true\"/>"
        )
    };
    let email = policy("1.1:nameid-format:emailAddress");
    let page = browser.get(&app.asking("", &email)).await;
    assert_eq!(app.error(&page), "InvalidNameIDPolicy");
    assert_eq!(
        logged(&server, "app_request_refused").await["why"],
        "not_supported"
    );
    for good in [
        "2.0:nameid-format:persistent",
        "1.1:nameid-format:unspecified",
    ] {
        app.answer(&browser.get(&app.asking("", &policy(good))).await);
    }
}

/// Refusal R48. The app asks that they sign in anew. What opens the organization to them has to be from then on, and
/// not only the last thing that they showed.
#[tokio::test]
async fn a_fresh_sign_in_is_not_made_of_one_that_the_rules_do_not_take() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", |_| ()).await;
    let rules =
        "UPDATE organizations SET rules = '{\"methods\": [\"passkey\"], \"second_step\": false}'";
    server.database.run(rules).await;
    let asks = app.asking("ForceAuthn=\"true\"", "");
    let sign_in = browser.get(&asks).await.onward();
    let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
    // What they showed anew is a password, which is not taken here, and the passkey is from before.
    let proofs = "SET session_replication_role = replica;
        UPDATE session_proofs SET proven_at = proven_at - interval '1 hour';
        INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
            SELECT gen_random_uuid(), id, person_id, 'password', now() FROM sessions WHERE revoked_at IS NULL;
        SET session_replication_role = origin";
    server.database.run(proofs).await;
    let page = browser.get(&done).await;
    assert!(page.onward().starts_with("/sign-in?"), "{}", page.body);
}

/// The address that a request asks to be answered at is held against the app once more in the moment in which they
/// are let in.
#[tokio::test]
async fn an_address_that_is_taken_from_the_app_while_they_are_let_in_is_answered_no_more() {
    let server = Server::start().await;
    let (browser, _) = server.set_up().await;
    let other = "https://wiki.example.com/other";
    let app = connect(&server, "Wiki", |connection| {
        connection.addresses.push(SamlAddress {
            address: other.to_owned(),
            number: Some(1),
        });
    })
    .await;
    // Whoever changes the app holds this, and opening it waits for them.
    let mut holder = server.database.superuser().await;
    let holds = format!(
        "BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('saml app {}', 0))",
        app.saml.app.id
    );
    holder.execute(AssertSqlSafe(holds)).await.unwrap();
    let asks = app.asking(&format!("AssertionConsumerServiceURL=\"{other}\""), "");
    let mut theirs = browser.clone();
    let comes = tokio::spawn(async move { theirs.get(&asks).await });
    let waits = "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted
        AND database = (SELECT oid FROM pg_database WHERE datname = current_database())";
    let is_waiting = async || server.database.value(waits).await != "0";
    until("they wait to be let in", is_waiting).await;
    let takes = format!("DELETE FROM saml_addresses WHERE address = '{other}'; COMMIT");
    holder.execute(AssertSqlSafe(takes)).await.unwrap();
    let page = comes.await.unwrap();
    assert_eq!(page.status, 410, "{}", page.body);
    assert!(!page.body.contains("SAMLResponse"), "{}", page.body);
    let noted = "SELECT count(*) FROM audit_log WHERE kind = 'app_opened'";
    assert_eq!(server.database.value(noted).await, "0");
}

/// Refusal R60: an app wants them to sign in anew. An outside login is that only where its server was asked for it and
/// says so, and for its own organization alone.
#[tokio::test]
async fn an_outside_login_is_a_new_sign_in_where_its_server_says_so() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", |_| ()).await;
    let mut begun = Vec::new();
    for _ in 0..2 {
        let asks = app.asking("ForceAuthn=\"true\"", "");
        let sign_in = browser.get(&asks).await.onward();
        assert!(
            sign_in.starts_with("/sign-in?") && sign_in.ends_with("&again=1"),
            "{sign_in}"
        );
        begun.push((sign_in.replace("/sign-in", "/saml/continue"), sign_in));
    }
    server.comes_by_an_outside_login().await;
    assert_eq!(browser.get(&begun[0].0).await.onward(), begun[0].1);
    let anew = "UPDATE session_proofs SET is_anew = true WHERE method = 'outside_login'";
    server.database.run(anew).await;
    app.answer(&browser.get(&begun[0].0).await);
    // An app that asks after they signed in there asks for another.
    let asks = app.asking("ForceAuthn=\"true\"", "");
    let later = browser.get(&asks).await.onward();
    let back = later.replace("/sign-in", "/saml/continue");
    assert_eq!(browser.get(&back).await.onward(), later);
    server.came_by_anothers().await;
    assert_eq!(browser.get(&begun[1].0).await.onward(), begun[1].1);
}

/// Refusal R48. An app that cannot be told to ask for less is answered with what is so, and with nothing that it
/// asked for in vain. Nothing else is let through by that: not what the organization's rules do not take, and
/// not what does not hold against the app.
#[tokio::test]
async fn an_app_that_is_answered_anyway_is_told_what_is_so_and_nothing_else_is_let_through() {
    const UNSPECIFIED: &str = "urn:oasis:names:tc:SAML:2.0:ac:classes:unspecified";
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", |connection| {
        connection.answers_anyway = true;
    })
    .await;
    let run = async |sql: &str| server.database.run(sql).await;
    let by_password = "SET session_replication_role = replica; UPDATE organizations SET rules =
            '{\"methods\": [\"passkey\", \"password\"], \"second_step\": false}';
        UPDATE session_proofs SET method = 'password', passkey_id = NULL, proven_at = now()";
    let policy =
        |format: &str| format!("<p:NameIDPolicy Format=\"urn:oasis:names:tc:SAML:{format}\"/>");
    let email = policy("1.1:nameid-format:emailAddress");

    run(by_password).await;
    for (asks, class, not_kept) in [
        (wants(&[PASSWORD]), PASSWORD, None),
        // Nobody is sent to prove more, whether they could or not.
        (wants(&[SEVERAL]), UNSPECIFIED, Some(json!(["way"]))),
        (wants(&[KERBEROS]), UNSPECIFIED, Some(json!(["way"]))),
        (email.clone(), UNSPECIFIED, Some(json!(["name"]))),
        (
            policy("2.0:nameid-format:transient"),
            UNSPECIFIED,
            Some(json!(["name"])),
        ),
        (
            format!("{email}{}", wants(&[SEVERAL])),
            UNSPECIFIED,
            Some(json!(["way", "name"])),
        ),
        (
            format!("{email}{}", wants(&[PASSWORD])),
            PASSWORD,
            Some(json!(["name"])),
        ),
    ] {
        let page = browser.get(&app.asking("", &asks)).await;
        assert_eq!(app.class(&page), class, "{asks}");
        let said = app.answer(&page).said;
        assert!(
            !said.contains(SEVERAL) && !said.contains(KERBEROS),
            "{said}"
        );
        // The true kind of name, whichever it asked for.
        let name = said.split_once("<saml2:NameID ").unwrap().1;
        let name = name.split_once('>').unwrap().0;
        assert!(name.contains("nameid-format:persistent"), "{said}");
        let opened = logged(&server, "app_opened").await;
        assert_eq!(opened.get("not_kept").cloned(), not_kept, "{opened}");
    }

    // What it asks beside these two is heeded as before.
    let again = browser.get(&app.asking("ForceAuthn=\"true\"", "")).await;
    assert!(again.onward().starts_with("/sign-in?"), "{}", again.body);
    let quiet = app.asking("IsPassive=\"true\"", &wants(&[SEVERAL]));
    let nobody = server.browser().get(&quiet).await;
    assert_eq!(app.error(&nobody), "NoPassive");

    // The organization's own rules.
    run("UPDATE organizations SET rules = '{\"methods\": [\"passkey\"], \"second_step\": false}'")
        .await;
    assert_eq!(app.error(&browser.get(&quiet).await), "NoPassive");
    run("UPDATE organizations SET rules =
        '{\"methods\": [\"passkey\", \"password\"], \"second_step\": true}'")
    .await;
    assert_eq!(app.error(&browser.get(&quiet).await), "NoPassive");
    run(by_password).await;
    app.answer(&browser.get(&quiet).await);

    // Another address, and a signature that the app has to have.
    let elsewhere = "AssertionConsumerServiceURL=\"https://wiki.example.com/other\"";
    let page = browser.get(&app.asking(elsewhere, &email)).await;
    assert_eq!(page.status, 400, "{}", page.body);
    let checks = |checks: bool| format!("UPDATE saml_connections SET checks_requests = {checks}");
    run(&checks(true)).await;
    let page = browser.get(&app.asking("", &email)).await;
    assert_eq!(page.status, 400, "{}", page.body);
    run(&checks(false)).await;

    // Another organization, where they belong too and which does not have the app; and whoever has no access.
    const THERE: &str = "00000000-0000-7000-8000-0000000000b0";
    run(&format!(
        "INSERT INTO organizations (id, name, title) VALUES ('{THERE}', 'there', 'There');
        INSERT INTO memberships (id, organization_id, person_id, address, name)
            SELECT '{THERE}', '{THERE}', person_id, address, name FROM memberships;
        DELETE FROM access"
    ))
    .await;
    assert_eq!(app.error(&browser.get(&quiet).await), "RequestDenied");
    let access = "INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), a.organization_id, a.id, m.id FROM apps a
        JOIN memberships m ON m.organization_id = a.organization_id";
    run(access).await;

    // Turned off, it is held to what it asks for from the next sign-in on, also one that has begun.
    let sign_in = server.browser().get(&app.asking("", &email)).await.onward();
    assert!(sign_in.starts_with("/sign-in?"));
    let mut waits = server.browser();
    let sign_in = waits.get(&app.asking("", &email)).await.onward();
    let off = SamlChange {
        answers_anyway: Some(false),
        ..SamlChange::default()
    };
    let (by, which) = (Acting::operator(app.organization), Ref::Id(app.saml.app.id));
    let changed = server.store.change_saml_app(&by, &which, None, &off);
    changed.await.unwrap();
    let done = waits.sign_in(&sign_in, &mut passkey).await.onward();
    assert_eq!(app.error(&waits.get(&done).await), "InvalidNameIDPolicy");
    assert_eq!(app.error(&browser.get(&quiet).await), "NoAuthnContext");
    let page = browser.get(&app.asking("", &email)).await;
    assert_eq!(app.error(&page), "InvalidNameIDPolicy");
}

/// What the standard leaves to us is not kept, and whoever looks after the app can read that.
#[tokio::test]
async fn what_is_not_kept_of_a_request_is_in_the_log() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", |_| ()).await;
    app.answer(&browser.get(&app.asking("", "")).await);
    let opened = logged(&server, "app_opened").await;
    assert_eq!(opened.get("not_kept"), None, "{opened}");
    let limits = "<a:Conditions NotOnOrAfter=\"2027-01-01T00:00:00Z\"/>";
    let asks = app.asking("AttributeConsumingServiceIndex=\"3\"", limits);
    app.answer(&browser.get(&asks).await);
    let opened = logged(&server, "app_opened").await;
    assert_eq!(opened["not_kept"], json!(["limits", "attribute_set"]));
}

/// Someone with a first and a last name, with one of them, and with none (ticket 35c). What there is not is left
/// out, and is no empty value.
#[tokio::test]
async fn an_app_reads_the_first_and_the_last_name_that_are_there() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", by_both_names).await;
    for (given, family) in [
        (Some("Robin"), Some("Vega")),
        (None, Some("Vega")),
        (Some("Robin"), None),
        (None, None),
    ] {
        let sql = |name: Option<&str>| name.map_or("NULL".to_owned(), |name| format!("'{name}'"));
        let (first, last) = (sql(given), sql(family));
        let set = format!("UPDATE memberships SET given_name = {first}, family_name = {last}");
        server.database.run(set).await;
        let said = app.answer(&browser.get(&app.asking("", "")).await).said;
        for (name, value) in [("first", given), ("last", family)] {
            let attribute = said.split_once(&format!("Name=\"{name}\""));
            let there = attribute.map(|(_, after)| within(after, "AttributeValue").unwrap());
            assert_eq!(there, value, "{said}");
        }
    }
}

/// Nobody here has a GitHub Enterprise, so what its pages ask of an answer is asked here, of what our template has
/// it told. The first page is for the cloud, whose organizations the template is for; the second, for a server of
/// one's own, asks the same and has two attributes more.
///
/// - <https://docs.github.com/en/enterprise-cloud@latest/admin/managing-iam/iam-configuration-reference/saml-configuration-reference>
/// - <https://docs.github.com/en/enterprise-server@latest/admin/managing-iam/iam-configuration-reference/saml-configuration-reference>
#[tokio::test]
async fn github_is_told_what_its_pages_ask_for() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    server.database.run(IS_THEIRS).await;
    let template = hallkeep_config::templates::find("github").unwrap();
    let given = [("organization".to_owned(), "example-org".to_owned())];
    // That it fits is held for every template in `templates.rs`.
    let filled = template.saml_app(&given.into(), |_| Ok(())).unwrap();
    let app = connect(&server, "GitHub", |connection| {
        *connection = filled.connection;
    })
    .await;
    let first = app.answer(&browser.get(&app.asking("", "")).await).said;

    // "SAML metadata": what an organization calls itself, and where it takes answers.
    let organization = "https://github.com/orgs/example-org";
    let consume = format!("{organization}/saml/consume");
    assert_eq!((&*app.id, &*app.address), (organization, &*consume));

    // "SAML response requirements", one after the other. That both signatures hold as well is for the judges
    // (`scripts/test-saml`).
    let (_, root) = first.split_once("<saml2p:Response").unwrap();
    let (root, inside) = root.split_once('>').unwrap();
    assert_eq!(attribute(root, "Destination"), Some(&*consume));
    let restriction = within(inside, "<saml2:AudienceRestriction").unwrap();
    assert_eq!(restriction, format!("<saml2:Audience>{organization}"));
    assert_eq!(inside.matches("<saml2:Assertion ").count(), 1);
    assert_eq!(inside.matches("<ds:SignatureValue").count(), 2, "{first}");
    let (_, subject) = inside.split_once("<saml2:Subject ").unwrap();
    let (subject, _) = subject.split_once("</saml2:Subject>").unwrap();
    assert_eq!(attribute(subject, "Recipient"), Some(&*consume));

    // "SAML attributes": the name is of a kind that lasts, and the same the next time.
    let persistent = "urn:oasis:names:tc:SAML:2.0:nameid-format:persistent";
    assert_eq!(attribute(subject, "Format"), Some(persistent));
    let again = app.answer(&browser.get(&app.asking("", "")).await);
    assert_eq!(within(subject, "NameID"), Some(again.name()));
    // A server of one's own makes an admin of whoever has `administrator` with "true", and takes that from whoever
    // has another value. `public_keys` and `gpg_keys` let somebody in without signing in. None of them is told
    // without somebody saying so.
    let told: Vec<_> = inside.split("<saml2:Attribute ").skip(1).collect();
    assert_eq!(told.len(), 1, "{first}");
    assert_eq!(attribute(told[0], "Name"), Some("emails"));
    let emails = within(told[0], "<saml2:AttributeValue");
    assert_eq!(emails, Some("robin@example.com"));
    // With this GitHub has somebody come back by then, and advises four hours at least. Without it that is after a
    // day, or a week on a server of one's own.
    assert!(!inside.contains("SessionNotOnOrAfter"), "{first}");
}

/// What somebody is called at another organization is never told to an app, also where the one that they came
/// through has nothing to say.
#[tokio::test]
async fn no_app_reads_what_somebody_is_called_at_another_organization() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", by_both_names).await;
    const THERE: &str = "00000000-0000-7000-8000-0000000000b0";
    let also_there = format!(
        "INSERT INTO organizations (id, name, title) VALUES ('{THERE}', 'there', 'There');
        INSERT INTO memberships (id, organization_id, person_id, address, name, given_name, family_name)
            SELECT '{THERE}', '{THERE}', person_id, address, 'Roberta Elsewhere', 'Roberta',
                'Elsewhere' FROM memberships;
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            VALUES ('{}', '{}', '{THERE}')",
        app.organization, app.saml.app.id
    );
    server.database.run(also_there).await;
    let here = format!(
        "UPDATE memberships SET name = 'Robin Here', given_name = NULL, family_name = 'Here'
        WHERE organization_id = '{}'",
        app.organization
    );
    server.database.run(here).await;

    let said = app.answer(&browser.get(&app.asking("", "")).await).said;
    assert!(said.contains(">Here<"), "{said}");
    for not in ["Roberta", "Elsewhere", ">Robin", "Name=\"first\""] {
        assert!(!said.contains(not), "{not}: {said}");
    }

    // The other way round: the app is this organization's, and they come through the other one.
    let through = format!(
        "DELETE FROM access;
        INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES ('{THERE}', '{THERE}', '{}', '{THERE}');
        UPDATE memberships SET given_name = NULL WHERE id = '{THERE}';
        UPDATE memberships SET given_name = 'Robin' WHERE id <> '{THERE}'",
        app.saml.app.id
    );
    server.database.run(through).await;
    let said = app.answer(&browser.get(&app.asking("", "")).await).said;
    assert!(said.contains(">Elsewhere<"), "{said}");
    for not in [">Robin", ">Here<", "Roberta", "Name=\"first\""] {
        assert!(!said.contains(not), "{not}: {said}");
    }
}

/// Refusal R43. Everybody whose address is not said is asked before the app hears of them, and an app that calls
/// people by it lets nobody in without one.
#[tokio::test]
async fn an_app_that_goes_by_the_address_gets_the_persons_own_or_nobody() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", by_address).await;
    server
        .database
        .run("UPDATE person_emails SET verified_at = now()")
        .await;
    server.database.run(NOT_SAID).await;

    // Quietly, nobody can be asked.
    let quiet = browser.get(&app.asking("IsPassive=\"true\"", "")).await;
    assert_eq!(app.error(&quiet), "RequestDenied");
    let to = browser.get(&app.asking("", "")).await.onward();
    assert!(to.starts_with("/address?request="), "{to}");
    let page = browser.get(&to).await;
    assert!(page.body.contains("robin@example.com"), "{}", page.body);
    assert!(page.body.contains("Yes, it is mine"), "{}", page.body);
    let (_, on) = to.split_once('?').unwrap();

    // "Not now" cannot lead on to this one, so the page says what then.
    let not_now = format!("/address/not-now?{on}");
    let gone_on = browser
        .send_in(&not_now, &page.form_token(), &[])
        .await
        .onward();
    assert_eq!(gone_on, format!("/saml/continue?{on}"));
    let page = browser.get(&gone_on).await;
    assert_eq!(page.status, 403, "{}", page.body);
    assert!(
        page.body.contains("needs to know your email address"),
        "{}",
        page.body
    );
    assert!(page.body.contains("href=\"/apps\""), "{}", page.body);
    assert!(!page.body.contains("robin@"), "{}", page.body);
    assert_eq!(count(&server, "app_sessions").await, "0");
    // They are not asked at each opening, for this session and app. The page of their apps goes on saying it.
    assert_eq!(browser.get(&app.asking("", "")).await.status, 403);
    assert!(browser.get("/apps").await.body.contains("Is it yours?"));

    let forgotten = "UPDATE sessions SET address_left_out = '{}'";
    server.database.run(forgotten).await;
    let to = browser.get(&app.asking("", "")).await.onward();
    let (path, on) = to.split_once('?').unwrap();
    let form = browser.get(&to).await.form_token();
    let yes = format!("form={form}&address=robin@example.com&{on}");
    let done = browser.submit(path, yes).await.onward();
    assert_eq!(done, format!("/saml/continue?{on}"));
    let answer = app.answer(&browser.get(&done).await);
    assert_eq!(answer.name(), "robin@example.com");
    assert!(answer.said.contains("nameid-format:emailAddress"));

    // One that nothing has shown to be theirs goes to no app.
    server
        .database
        .run("UPDATE person_emails SET verified_at = NULL")
        .await;
    let page = browser.get(&app.asking("", "")).await;
    assert_ne!(page.status, 200, "{}", page.body);
}

/// Refusal R43. Whoever runs an outside login could sign in as them: they are neither asked whether an address is
/// theirs nor shown it on the way to an app.
#[tokio::test]
async fn whoever_came_by_an_outside_login_alone_is_not_asked_for_an_address() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let by_name = connect(&server, "Wiki", by_address).await;
    let told = connect(&server, "Notes", |connection| {
        connection.attributes = vec![SamlAttribute {
            name: "mail".to_owned(),
            from: SamlSource::Address,
        }];
    })
    .await;
    let outside = "SET session_replication_role = replica;
        UPDATE person_emails SET verified_at = now();
        UPDATE memberships SET address_said = false;
        UPDATE organizations SET rules = '{\"methods\": [\"passkey\", \"outside_login\"], \"second_step\": false}';
        DELETE FROM session_proofs;
        INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
                outside_login_id, outside_edition)
            SELECT gen_random_uuid(), s.id, s.person_id, 'outside_login', o.organization_id, now(),
                o.login_id, o.edition
            FROM sessions s, outside_editions o";
    let own = server.database.value("SELECT id FROM organizations").await;
    server.database.outside_login(own.parse().unwrap()).await;
    server.database.run(outside).await;
    let page = browser.get(&by_name.asking("", "")).await;
    assert_eq!(page.status, 403, "{}", page.header("location"));
    assert!(!page.body.contains("robin@"), "{}", page.body);
    let page = browser.get(&told.asking("", "")).await;
    assert!(!told.answer(&page).said.contains("robin@example.com"));
}

/// The same where an app is told the address beside a name of ours. It goes on without it when they say so.
#[tokio::test]
async fn an_app_that_is_only_told_the_address_opens_without_it() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", |connection| {
        connection.attributes = vec![SamlAttribute {
            name: "mail".to_owned(),
            from: SamlSource::Address,
        }];
    })
    .await;
    server
        .database
        .run("UPDATE person_emails SET verified_at = now()")
        .await;
    server.database.run(NOT_SAID).await;
    let to = browser.get(&app.asking("", "")).await.onward();
    assert!(to.starts_with("/address?request="), "{to}");
    let form = browser.get(&to).await.form_token();
    let not_now = to.replace("/address", "/address/not-now");
    let gone_on = browser.send_in(&not_now, &form, &[]).await.onward();
    let answer = app.answer(&browser.get(&gone_on).await);
    assert!(
        !answer.said.contains("robin@example.com"),
        "{}",
        answer.said
    );
    server.database.run(IS_THEIRS).await;
    let told = app.answer(&browser.get(&app.asking("", "")).await);
    assert_eq!(
        within(&told.said, "AttributeValue"),
        Some("robin@example.com")
    );
    assert_eq!(told.name(), answer.name());
}

/// Refusal R40. An address goes to an app by SAML as what it calls them by, or beside it. Either way it is written down that
/// it was told, and where neither is so, nothing is.
#[tokio::test]
async fn an_address_is_kept_as_told_when_an_answer_has_it() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let beside = |connection: &mut SamlConnection| {
        connection.attributes = vec![SamlAttribute {
            name: "mail".to_owned(),
            from: SamlSource::Address,
        }];
    };
    server.database.run(IS_THEIRS).await;
    let kept = "SELECT concat_ws(' ', count(*), max(CASE address WHEN told_address(app_id, 'robin@example.com') THEN 'theirs'
        WHEN told_address(app_id, 'old@example.com') THEN 'old' ELSE 'another' END)) FROM told_addresses";
    let own_id = connect(&server, "Own", |_| {}).await;
    let told = connect(&server, "Notes", beside).await;
    let by_name = connect(&server, "Wiki", by_address).await;
    let before = connect(&server, "Memos", |_| {}).await;
    // It called them by an address that they had then, and goes on doing so.
    let called = "INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
        SELECT organization_id, id, (SELECT id FROM people), 'Old@example.com' FROM apps WHERE name = 'memos'";
    server.database.run(called).await;
    for (app, name, expected) in [
        (&own_id, None, "0"),
        (&told, None, "1 theirs"),
        (&by_name, Some("robin@example.com"), "1 theirs"),
        (&before, Some("Old@example.com"), "1 old"),
    ] {
        for _ in 0..2 {
            let answer = app.answer(&browser.get(&app.asking("", "")).await);
            if let Some(name) = name {
                assert_eq!(answer.name(), name);
            }
        }
        assert_eq!(server.database.value(kept).await, expected);
        server.database.run("DELETE FROM told_addresses").await;
    }
}

/// Refusal R35. The app knows somebody else by this address, so an admin says first whose it is.
#[tokio::test]
async fn nobody_is_let_in_as_somebody_whom_the_app_knew_before() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", by_address).await;
    server.database.run(IS_THEIRS).await;
    app.answer(&browser.get(&app.asking("", "")).await);
    // As if it had been a colleague's who left.
    let anothers = "SET session_replication_role = replica;
        INSERT INTO people (id, name) VALUES (gen_random_uuid(), 'Kim');
        UPDATE saml_names SET person_id = (SELECT id FROM people WHERE name = 'Kim')";
    server.database.run(anothers).await;
    let page = browser.get(&app.asking("", "")).await;
    assert_eq!(page.status, 403, "{}", page.body);
    assert!(
        page.body.contains("may take you for someone else"),
        "{}",
        page.body
    );
    assert!(!page.body.contains("robin@"), "{}", page.body);
    let quiet = browser.get(&app.asking("IsPassive=\"true\"", "")).await;
    assert_eq!(app.error(&quiet), "RequestDenied");
}

/// More than an app reads is no answer: it would only say that it could not.
#[tokio::test]
async fn whoever_is_in_too_many_groups_is_told_so_and_not_sent_on() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", |connection| {
        connection.attributes = vec![SamlAttribute {
            name: "groups".to_owned(),
            from: SamlSource::Groups,
        }];
    })
    .await;
    let groups = |from: u32, to: u32| {
        format!(
            "WITH made AS (INSERT INTO groups (id, organization_id, name, title)
                SELECT gen_random_uuid(), o.id, 'group-' || n || repeat('x', 40), 'Group ' || n
                FROM organizations o, generate_series({from}, {to}) n RETURNING id, organization_id),
            opened AS (INSERT INTO access (id, organization_id, app_id, group_id)
                SELECT gen_random_uuid(), organization_id, '{}', id FROM made)
            INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT g.organization_id, g.id, m.id FROM made g, memberships m",
            app.saml.app.id
        )
    };
    let member = "SET session_replication_role = replica;";
    server
        .database
        .run(format!("{member} {}", groups(1, 300)))
        .await;
    app.answer(&browser.get(&app.asking("", "")).await);
    server
        .database
        .run(format!("{member} {}", groups(301, 6000)))
        .await;
    let page = browser.get(&app.asking("", "")).await;
    assert_eq!(page.status, 403, "{}", page.body);
    let noted = logged(&server, "saml_answer_too_long").await;
    assert_eq!(
        (&noted["by"], &noted["app"]["title"]),
        (&json!("Robin Vega"), &json!("Wiki"))
    );
    assert!(
        page.body.contains(noted["reference"].as_str().unwrap()),
        "{}",
        page.body
    );
    assert_eq!(count(&server, "app_sessions").await, "1");
}

/// The same of few groups, where the app is told them under many names. Nothing is written down as opened, and an app
/// that asked quietly is told only that it did not work.
#[tokio::test]
async fn few_groups_under_many_names_are_too_much_as_well() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", |connection| {
        let groups = |n: u32| SamlAttribute {
            name: format!("groups{n}"),
            from: SamlSource::Groups,
        };
        connection.attributes = (1..=50).map(groups).collect();
    })
    .await;
    let groups = format!(
        "SET session_replication_role = replica;
        WITH made AS (INSERT INTO groups (id, organization_id, name, title)
            SELECT gen_random_uuid(), o.id, 'group-' || n || repeat('x', 40), 'Group ' || n
            FROM organizations o, generate_series(1, 200) n RETURNING id, organization_id),
        opened AS (INSERT INTO access (id, organization_id, app_id, group_id)
            SELECT gen_random_uuid(), organization_id, '{}', id FROM made)
        INSERT INTO group_members (organization_id, group_id, membership_id)
        SELECT g.organization_id, g.id, m.id FROM made g, memberships m",
        app.saml.app.id
    );
    server.database.run(groups).await;
    let page = browser.get(&app.asking("", "")).await;
    assert_eq!(page.status, 403, "{}", page.body);
    let noted = logged(&server, "saml_answer_too_long").await;
    let reference = noted["reference"].as_str().unwrap();
    assert!(page.body.contains(reference), "{}", page.body);
    let quiet = browser.get(&app.asking("IsPassive=\"true\"", "")).await;
    assert_eq!(app.error(&quiet), "Responder");
    assert_eq!(count(&server, "app_sessions").await, "0");
    // With fewer names it fits.
    let fewer = "UPDATE saml_connections SET attributes = attributes[1:5], sources = sources[1:5]";
    server.database.run(fewer).await;
    let told = app.answer(&browser.get(&app.asking("", "")).await).said;
    assert_eq!(told.matches("group-200x").count(), 5);
}

/// Somebody whom two organizations let in says through which, and the app hears of that one.
#[tokio::test]
async fn someone_in_two_organizations_chooses_and_comes_to_the_app() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", |_| ()).await;
    let south = OrganizationId::new();
    let second = format!(
        "INSERT INTO organizations (id, name, title) VALUES ('{south}', 'south', 'Southwind');
        INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT gen_random_uuid(), '{south}', person_id, name, address, true FROM memberships;
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT organization_id, id, '{south}' FROM apps;
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), '{south}', a.id, m.id FROM apps a, memberships m
            WHERE m.organization_id = '{south}'"
    );
    server.database.run(second).await;
    // The request is kept first, so that the choice belongs to it.
    let to = browser.get(&app.asking("", "")).await.onward();
    let page = browser.get(&to).await;
    let choice = format!("{to}&through={south}");
    assert!(
        page.body
            .contains(&format!("{ISSUER}{choice}").replace('&', "&#38;")),
        "{}",
        page.body
    );
    let quiet = browser.get(&app.asking("IsPassive=\"true\"", "")).await;
    assert_eq!(app.error(&quiet), "NoPassive");
    // The page that carries the answer says whose sign-in it was, as the one that asked did.
    let line = "This is the sign-in at <bdi>login.example.com</bdi>. It is for <bdi>Wiki</bdi>, an app \
        of <bdi>Northwind Dental</bdi>.";
    assert!(page.body.contains(line), "{}", page.body);
    let answer = browser.get(&choice).await;
    assert!(answer.body.contains(line), "{}", answer.body);
    app.answer(&answer);
    let opened = "SELECT o.name FROM app_sessions s
        JOIN memberships m ON m.id = s.membership_id JOIN organizations o ON o.id = m.organization_id";
    assert_eq!(server.database.value(opened).await, "south");
}

/// One whole sign-in with an app that python3-saml makes: it reads our metadata, signs what it asks, and takes
/// the answer only when all of it is right.
#[tokio::test]
#[ignore = "scripts/test-saml runs it, and says where the app is"]
async fn somebody_signs_in_to_an_app_that_python3_saml_makes() {
    let there = std::env::var("HALLKEEP_SAML_APP").unwrap();
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none());
    let http = http.build().unwrap();
    let own = http
        .get(format!("{there}/certificate"))
        .send()
        .await
        .unwrap();
    let own = own.text().await.unwrap();
    let pem: String = own
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    let own = certificate(&STANDARD.decode(pem).unwrap()).unwrap();

    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    server.database.run(IS_THEIRS).await;
    let app = connect(&server, "Wiki", |connection| {
        by_address(connection);
        connection.id = format!("{there}/metadata");
        connection.addresses[0].address = format!("{there}/acs");
        connection.certificates = vec![own];
        connection.checks_requests = true;
        connection.attributes = vec![SamlAttribute {
            name: "displayName".to_owned(),
            from: SamlSource::Name,
        }];
    })
    .await;
    let metadata = server.browser().get(&app.path()).await.body;
    let set_up = http.post(format!("{there}/set-up")).body(metadata);
    assert_eq!(set_up.send().await.unwrap().status(), 200);

    let begin = async || {
        let sent_on = http.get(&there).send().await.unwrap();
        let to = sent_on.headers()["location"].to_str().unwrap().to_owned();
        to.strip_prefix(ISSUER).unwrap().to_owned()
    };
    let mut browser = server.browser();
    let page = through_sign_in(&mut browser, &mut passkey, &begin().await).await;
    let (_, form) = page.body.split_once("<form ").unwrap();
    assert!(form.contains(&format!("action=\"{there}/acs\"")), "{form}");
    let fields =
        ["SAMLResponse", "RelayState"].map(|name| (name, read(&support::field(form, name))));
    let mut body = Url::parse(ISSUER).unwrap();
    body.query_pairs_mut().extend_pairs(&fields);
    let sends = async || {
        let sent = http.post(format!("{there}/acs"));
        let sent = sent.header("content-type", "application/x-www-form-urlencoded");
        let sent = sent
            .body(body.query().unwrap().to_owned())
            .send()
            .await
            .unwrap();
        (sent.status().as_u16(), sent.text().await.unwrap())
    };
    let hello = format!("Robin Vega is robin@example.com, on {there}/first?page=1&more=<2>");
    assert_eq!(sends().await, (200, hello));
    assert_eq!(sends().await.0, 403);

    // Refusal R49. A request that somebody changed on the way does not hold against the app's certificate.
    let changed = begin().await.replace("RelayState=", "RelayState=a");
    let page = browser.get(&changed).await;
    assert_eq!(page.status, 400, "{}", page.body);
    assert_eq!(
        logged(&server, "app_request_refused").await["why"],
        "app_not_proven"
    );
}

/// An app with SAML is in the list, is changed, turned off and removed like any other, and nothing
/// of OpenID Connect can be set for it.
#[tokio::test]
async fn an_app_with_saml_stands_wherever_apps_do() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Notes", |connection| {
        by_address(connection);
        connection.naming.within = Some("T1".to_owned());
        connection.attributes = vec![SamlAttribute {
            name: "team".to_owned(),
            from: SamlSource::Groups,
        }];
    })
    .await;
    let all = format!("/api/v1/organizations/{}", app.organization);
    let one = format!("{all}/apps/notes");

    let listed = browser.get(&format!("{all}/apps")).await.json();
    let listed = &listed["items"][0];
    let shown = browser.get(&one).await.json();
    let fingerprint = shown["saml"]["certificates"][0].as_str().unwrap();
    assert_eq!(fingerprint.len(), 32 * 3 - 1);
    let saml = json!({
        "id": app.id, "addresses": [{ "address": app.address, "number": 0 }],
        "certificates": [fingerprint], "checks_requests": false,
        "naming": { "format": "email", "from": "address", "within": "T1", "meant_for": null },
        "attributes": [{ "name": "team", "from": "groups" }], "signed": "both",
        "answers_anyway": false,
    });
    for said in [listed, &shown] {
        assert_eq!(said["title"], "Notes");
        assert_eq!((&said["oidc"], &said["saml"]), (&Value::Null, &saml));
        // It never says whether somebody got in.
        assert_eq!(said["sign_ins"], Value::Null);
    }
    assert_eq!(
        (&shown["settings"], &shown["notes"]),
        (&Value::Null, &json!([]))
    );

    for change in [
        json!({ "redirect_addresses": ["https://notes.example.com/back"] }),
        json!({ "logout_addresses": [] }),
        json!({ "pkce_required": true }),
        json!({ "groups_in_id_token": false }),
        json!({ "profile_in_id_token": false }),
        json!({ "offline_access": false }),
        json!({ "outlasts_sign_out": false }),
        json!({ "tell_sign_out_address": null }),
    ] {
        let change = json!({ "title": "Other", "oidc": change });
        let refused = browser.patch(&one, &change).await;
        assert_eq!(
            (refused.status, &*refused.code()),
            (409, "app_not_oidc"),
            "{change}"
        );
    }
    let host = json!({ "host": "notes.example.com" });
    for (path, body) in [("secret", json!({})), ("front-check", host)] {
        let refused = browser.post(&format!("{one}/{path}"), &body).await;
        assert_eq!(
            (refused.status, &*refused.code()),
            (409, "app_not_oidc"),
            "{path}"
        );
    }
    let file = json!({ "file": "notes.toml", "text": "[apps.notes]\npublic = true" });
    let refused = browser.post(&format!("{all}/plans"), &file).await;
    let fault = &refused.json()["faults"][0];
    assert_eq!(
        (refused.status, &fault["code"]),
        (422, &json!("app_not_oidc"))
    );
    assert_eq!(browser.get(&one).await.json(), shown);

    let change = json!({ "name": "memos", "title": "Memos", "launch_address": "https://notes.example.com/",
        "needs_full_name": true, "enabled": false });
    let changed = browser.patch(&one, &change).await;
    assert_eq!(changed.status, 200, "{}", changed.body);
    let (changed, one) = (changed.json(), format!("{all}/apps/memos"));
    for (name, value) in change.as_object().unwrap() {
        assert_eq!(&changed[name], value, "{name}");
    }
    assert_eq!(changed["saml"], saml);
    // Nothing reaches the app, so nobody is out of it by this.
    let note = &changed["notes"][0];
    assert_eq!(note["code"], "app_is_off");
    assert!(
        note["detail"]
            .as_str()
            .unwrap()
            .contains("stays in until it ends that itself"),
        "{note}"
    );
    // A plan says so too, and what goes for good.
    let plan = async |browser: &mut Browser, text: &str| {
        let file = json!({ "file": "notes.toml", "allow_remove": true, "text": text });
        browser.post(&format!("{all}/plans"), &file).await
    };
    browser.patch(&one, &json!({ "enabled": true })).await;
    let off = plan(&mut browser, "[apps.memos]\nenabled = false").await;
    assert!(
        off.body.contains("stays in until it ends that itself"),
        "{}",
        off.body
    );
    let id = off.json()["id"].as_str().unwrap().to_owned();
    let apply = format!("{all}/plans/{id}/apply");
    let applied = browser.post(&apply, &json!({})).await;
    assert_eq!(applied.status, 200, "{}", applied.body);
    let nothing = json!({ "ids": 0, "saml": false, "accounts": 0, "accounts_known": false });
    assert_eq!(browser.get(&one).await.json()["for_good"], nothing);
    let gone = plan(&mut browser, "").await;
    let says = "Added again, its addresses and its certificates have to be set up anew. Whoever is in it already stays in";
    assert!(gone.body.contains(says), "{}", gone.body);
    assert!(!gone.body.contains("client id"), "{}", gone.body);
    // Off, it lets nobody in, and on it does again.
    server.database.run(IS_THEIRS).await;
    let off = browser.get(&app.asking("", "")).await.onward();
    assert!(off.starts_with("/no-access?request="), "{off}");
    browser.patch(&one, &json!({ "enabled": true })).await;
    let on = browser.get(&app.asking("", "")).await;
    assert!(on.body.contains(">Go on to Memos</button>"), "{}", on.body);
    // Somebody came to it by what was set up, so that goes for good now.
    let goes = json!({ "ids": 0, "saml": true, "accounts": 0, "accounts_known": false });
    assert_eq!(browser.get(&one).await.json()["for_good"], goes);
    let gone = plan(&mut browser, "").await;
    let says = "What was set up in it for SAML goes for good: its addresses and its certificates. Whoever is in it already stays in";
    assert!(gone.body.contains(says), "{}", gone.body);
    assert!(!gone.body.contains("set up anew"), "{}", gone.body);

    let export = browser.get(&format!("{all}/export")).await;
    assert!(
        export
            .body
            .contains("[apps.memos.saml]\\nid = \\\"https://notes.example.com/metadata\\\""),
        "{}",
        export.body
    );
    let removed = browser.delete(&one).await;
    assert_eq!((removed.status, &removed.json()["saml"]), (200, &saml));
    assert_eq!(browser.get(&one).await.status, 404);
    let gone = browser.get(&app.asking("", "")).await;
    assert_eq!(gone.status, 400, "{}", gone.body);
}

/// Nothing is said of an app with SAML that goes for OpenID Connect alone. That what is said mends it is held in
/// `saml_explained`.
#[tokio::test]
async fn nothing_false_is_said_of_a_sign_in_by_saml() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Notes", |connection| {
        connection.checks_requests = true;
    })
    .await;
    server.database.run(IS_THEIRS).await;
    let all = format!("/api/v1/organizations/{}", app.organization);
    let person = "SELECT id FROM memberships LIMIT 1";
    let person = server.database.value(person).await;
    let explained = async |browser: &mut Browser, asked: &str| {
        let said = browser.get(&format!("{all}/explanation?{asked}")).await;
        assert_eq!(said.status, 200, "{}", said.body);
        for word in [
            "client_id",
            "secret",
            "tokens",
            "token",
            "code_",
            "a code",
            "redirect_addresses",
            "acr_values",
            "userinfo",
            "exchange",
        ] {
            assert!(!said.body.contains(word), "{word}: {}", said.body);
        }
        said.json()
    };
    let last = async |kind| {
        let entry = logged(&server, kind).await;
        format!("reference={}", entry["reference"].as_str().unwrap())
    };
    let fix = |told: &Value| told["fix"]["detail"].as_str().unwrap().to_owned();

    // Not signed, and it has to be.
    assert_eq!(browser.get(&app.asking("", "")).await.status, 400);
    let told = explained(&mut browser, &last("app_request_refused").await).await;
    assert_eq!(told["code"], "app_not_proven");
    assert!(
        told["why"]
            .as_str()
            .unwrap()
            .contains("a request that is not signed")
    );
    assert_eq!(told["saml"], "not_signed");
    let stops = json!({ "saml": { "checks_requests": false } });
    assert_eq!(told["fix"]["requests"][0]["body"], stops, "{told}");

    let free = "UPDATE saml_connections SET checks_requests = false";
    server.database.run(free).await;
    let elsewhere = "AssertionConsumerServiceURL=\"https://notes.example.com/other\"";
    browser.get(&app.asking(elsewhere, "")).await;
    let told = explained(&mut browser, &last("app_request_refused").await).await;
    assert_eq!(told["code"], "redirect_address");
    assert_eq!(told["saml"], "address");

    let stranger = App {
        id: "https://other.example.com".to_owned(),
        saml: app.saml.clone(),
        address: app.address.clone(),
        ..app
    };
    browser.get(&stranger.asking("", "")).await;
    let told = explained(&mut browser, &last("app_request_refused").await).await;
    assert_eq!(told["code"], "app_unknown");
    assert!(fix(&told).contains("\"saml.id\""), "{told}");

    browser.get(&app.asking("", &wants(&[KERBEROS]))).await;
    let told = explained(&mut browser, &last("app_request_refused").await).await;
    assert_eq!(told["code"], "way_of_sign_in");
    let anyway = "\"saml.answers_anyway\": true";
    let said = fix(&told);
    assert!(
        said.contains("a way to sign in that there is not here") && said.contains(anyway),
        "{told}"
    );
    // Which kind of name it asked for, which it is set up to get, and what to change.
    for (kind, words) in [
        (
            "1.1:nameid-format:emailAddress",
            [
                "names that are emailAddress",
                "\"saml.naming.from\": \"address\" in \"PATCH",
            ],
        ),
        (
            "2.0:nameid-format:transient",
            [
                "new at each sign-in (transient)",
                "have it ask for emailAddress or persistent",
            ],
        ),
        (
            "1.1:nameid-format:X509SubjectName",
            [
                "of a kind that is not made here",
                "have it ask for emailAddress or persistent",
            ],
        ),
    ] {
        let asks = format!("<p:NameIDPolicy Format=\"urn:oasis:names:tc:SAML:{kind}\"/>");
        browser.get(&app.asking("", &asks)).await;
        let told = explained(&mut browser, &last("app_request_refused").await).await;
        assert_eq!(told["code"], "not_supported");
        let said = fix(&told);
        for words in words {
            assert!(said.contains(words), "{words}: {told}");
        }
        assert!(said.contains("was set up here to get persistent"), "{told}");
        assert!(said.contains(anyway), "{told}");
        assert!(!said.contains("X509"), "{told}");
        assert!(told["why"].as_str().unwrap().contains(words[0]), "{told}");
        let noted = logged(&server, "app_request_refused").await;
        let sent = noted["sent"].as_str().unwrap();
        assert!(
            sent.contains(words[0]) && sent.contains("to get persistent"),
            "{noted}"
        );
    }

    // Somebody who got in, whom the app fetches nothing for.
    app.answer(&browser.get(&app.asking("", "")).await);
    let told = explained(&mut browser, &format!("person={person}&app=notes")).await;
    assert_eq!(
        (&told["code"], &told["outcome"]),
        (&json!("opened"), &json!("opened"))
    );
    let steps = told["steps"].as_array().unwrap();
    let fetched = steps.iter().find(|one| one["step"] == "fetched").unwrap();
    assert_eq!(fetched["state"], "unknown");
}
