//! What a file is read as, and what is said of one that is wrong.

use hallkeep_core::provisioning::{
    Changes, Closing, Connection, ExternalIds, FindsByAddress, Ways,
};
use hallkeep_core::{
    At, Holder, LetsIn, LoginCalled, LoginKind, Method, OnlyIf, OutsideLoginId, Role, SamlAddress,
    SamlCertificate, SamlNameFormat, SamlNameFrom, SamlSigned, SamlSource, Spot, TheirCertificate,
    WantedApp, WantedSaml, Who,
};
use serde_json::Value;
use toml::de::{DeTable, DeValue};

use super::*;
use crate::read::{self, saml};
use crate::shape::{COVERED, LEFT_OUT, SECTIONS, Section};

const ISSUER: &str = "https://login.example.com";

fn good(text: &str) -> File {
    read(text, "hallkeep.toml", Some(ISSUER)).unwrap_or_else(|faults| panic!("{faults:#?}"))
}

fn faults(text: &str) -> Vec<Fault> {
    let faults = read(text, "hallkeep.toml", Some(ISSUER)).unwrap_err();
    assert_eq!(faults.count, faults.first.len(), "{faults:?}");
    faults.first
}

/// The one thing that is wrong, as `line:column setting code`, and what to do.
fn fault(text: &str) -> (String, String) {
    let mut all = faults(text);
    assert_eq!(all.len(), 1, "{all:#?}");
    let one = all.remove(0);
    let place = format!(
        "{}:{} {} {}",
        one.spot.line,
        one.spot.column,
        one.at,
        one.code.as_str()
    );
    (place, format!("{} {}", one.detail, one.fix))
}

#[test]
fn an_empty_file_asks_for_nothing() {
    for text in ["", "\n# Nothing yet.\n", "[apps]\n[groups]\n"] {
        let file = good(text);
        assert!(file.secrets.is_empty());
        let wanted = file.wanted;
        assert_eq!(wanted.file, "hallkeep.toml");
        assert!(wanted.organization.is_none() && wanted.rules.is_none());
        assert!(wanted.apps.is_empty() && wanted.groups.is_empty());
    }
}

/// Everything in the example is read, and it has every setting there is: whoever has only the command
/// learns from it what a file can say.
#[test]
fn the_example_is_good_and_has_every_setting() {
    let file = good(EXAMPLE);
    let there = DeTable::parse(EXAMPLE).unwrap();
    let mut has = std::collections::BTreeSet::new();
    fn walk(table: &DeTable<'_>, at: &str, has: &mut std::collections::BTreeSet<String>) {
        for (name, value) in table {
            let own = matches!(
                at,
                "groups" | "apps" | "opened_apps" | "people" | "outside_logins"
            );
            let name = if own { "*" } else { name.get_ref().as_ref() };
            let at = if at.is_empty() {
                name.to_owned()
            } else {
                format!("{at}.{name}")
            };
            has.insert(at.clone());
            if let DeValue::Table(table) = value.get_ref() {
                walk(table, &at, has);
            }
        }
    }
    walk(there.get_ref(), "", &mut has);
    for Section { at, settings, .. } in SECTIONS {
        for setting in *settings {
            let place = if at.is_empty() {
                setting.name.to_owned()
            } else {
                format!("{at}.{}", setting.name)
            };
            assert!(has.contains(&place), "{place} is not in example.toml");
        }
    }
    let app = &file.wanted.apps[0];
    assert_eq!(app.name, "grafana");
    assert_eq!(app.redirect_addresses.as_ref().unwrap().is.len(), 1);
    assert_eq!(app.tell_sign_out_address.as_deref(), Some(""));
    let roles = app.roles.as_ref().unwrap();
    assert_eq!((&*roles[1].name, &*roles[1].title), ("editor", "Editor"));
    assert_eq!(roles[1].renamed_from.as_ref().unwrap().is, "writer");
    let access = app.access.as_ref().unwrap();
    assert_eq!(access[0].to, Holder::Group("staff".to_owned()));
    let robin = Who::Address("robin@example.com".to_owned());
    assert_eq!(access[1].to, Holder::Person(robin));
    assert_eq!(access[2].role.as_deref(), Some("admin"));
    let secrets: Vec<_> = file
        .secrets
        .iter()
        .map(|one| (&*one.at, &one.from))
        .collect();
    let variable = Kept::Variable("GRAFANA_SECRET".to_owned());
    let path = Kept::File("/run/secrets/wiki-proxy-key".to_owned());
    assert_eq!(
        secrets,
        [
            ("apps.grafana.secret", &variable),
            ("apps.wiki.front_check.proxy_key", &path)
        ]
    );
    let rules = file.wanted.rules.unwrap().change;
    assert!(rules.methods.unwrap().contains(&Method::Passkey));
    assert_eq!(
        (rules.idle_minutes, rules.longest_hours),
        (Some(1440), Some(168))
    );
    let roles: Vec<_> = file.wanted.roles.iter().map(|one| one.role).collect();
    assert_eq!(
        roles,
        [Role::Owner, Role::Admin, Role::Helper, Role::Auditor]
    );
}

/// What a file says of SAML is told apart from what it does not say, down to that there is none.
#[test]
fn how_an_app_uses_saml_is_read() {
    let file = good(EXAMPLE);
    let app = file.wanted.apps.iter().find(|app| app.saml.is_some());
    let saml = app.unwrap().saml.as_deref().unwrap();
    assert_eq!(saml.id.as_ref().unwrap().is, "https://notes.example.com");
    let addresses = &saml.addresses.as_ref().unwrap().is;
    assert_eq!(
        addresses[..],
        [SamlAddress {
            address: "https://notes.example.com/saml".to_owned(),
            number: Some(0),
        }]
    );
    let naming = &saml.naming.as_ref().unwrap().is;
    assert_eq!(
        (&naming.within, &naming.meant_for),
        (&Some(None), &Some(None))
    );
    assert_eq!(
        (saml.signed, saml.answers_anyway),
        (Some(SamlSigned::Both), Some(false))
    );

    let pem = "-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----\n";
    let text = format!(
        "[apps.a.saml]\nnaming = {{ from = \"permanent_id\" }}\ncertificates = [\"\"\"\n{pem}\"\"\"]\n[apps.b.saml]\n"
    );
    let file = good(&text);
    let [a, b] = &file.wanted.apps[..] else {
        panic!()
    };
    let a = a.saml.as_deref().unwrap();
    let naming = &a.naming.as_ref().unwrap().is;
    assert_eq!((&naming.within, naming.format), (&None, None));
    assert_eq!((&a.id, a.signed, a.answers_anyway), (&None, None, None));
    let b = b.saml.as_deref().unwrap();
    assert_eq!(
        *b,
        WantedSaml {
            spot: b.spot,
            ..WantedSaml::default()
        }
    );
    let [one] = &file.certificates[..] else {
        panic!()
    };
    assert_eq!(
        (&*one.at, &*one.of, one.spot.line, &*one.text),
        ("apps.a.saml.certificates[0]", "a", 3, pem)
    );
    let certificate = SamlCertificate {
        der: vec![1, 2, 3],
        fingerprint: [9; 32],
    };
    let wanted = file.with_hashes(
        |_| None,
        |_| [0; 32],
        |_| Some(certificate.clone()),
        |_| None,
    );
    let certificates = |app: &hallkeep_core::WantedApp| {
        let saml = app.saml.as_deref().unwrap();
        saml.certificates.as_ref().map(|all| all.is.clone())
    };
    assert_eq!(certificates(&wanted.apps[0]), Some(vec![certificate]));
    assert_eq!(certificates(&wanted.apps[1]), None);
}

/// Refusal R40. The token of an app is told by its place alone, and stands in no answer.
#[test]
fn how_accounts_are_looked_after_is_read_and_no_token() {
    let file = good(EXAMPLE);
    let mut apps = file.wanted.apps.iter();
    let wanted = apps.find_map(|app| app.provisioning.as_deref()).unwrap();
    assert_eq!(wanted.closing, Some(Closing::Deactivate));
    assert_eq!(wanted.changes, Some(Changes::Patch));
    // The example is as most apps are.
    let other = Connection {
        address: String::new(),
        ways: Ways {
            external_ids: ExternalIds::NotKept,
            keeps_user_name: false,
            finds_by_external_id: false,
            finds_by_address: FindsByAddress::Never,
            changes: Changes::Put,
            closed_holds_address: false,
            groups: false,
            plain_json: true,
        },
        closing: Closing::Delete,
        puts_right: true,
    };
    let change = wanted.change(&other);
    assert_eq!(change.ways, Some(Ways::default()));
    assert_eq!((change.address, change.token), (None, None));

    let file = good("[apps.a.provisioning]\n");
    let wanted = file.wanted.apps[0].provisioning.as_deref().unwrap();
    assert_eq!(wanted.change(&other).ways, Some(other.ways));

    let at = |name: &str| format!("apps.a.provisioning.{name}");
    for (text, name, code) in [
        ("token = \"not-for-anybody\"", "token", Code::SecretInFile),
        ("token = { variable = \"A\" }", "token", Code::SecretInFile),
        ("closing = \"keep\"", "closing", Code::ValueWrong),
        ("external_ids = true", "external_ids", Code::ValueWrong),
        (
            "finds_by_address = \"\"",
            "finds_by_address",
            Code::ValueWrong,
        ),
        ("changes = \"post\"", "changes", Code::ValueWrong),
        ("puts_right = \"true\"", "puts_right", Code::ValueWrong),
        ("address = 7", "address", Code::ValueWrong),
        (
            "own_workspace = true",
            "own_workspace",
            Code::SettingUnknown,
        ),
    ] {
        let told = read(&format!("[apps.a.provisioning]\n{text}"), "a.toml", None);
        let told = told.unwrap_err();
        assert!(!format!("{told:?}").contains("not-for-anybody"));
        let [one] = &told.first[..] else {
            panic!("{told:?}");
        };
        assert_eq!((&one.at, one.code, one.spot.line), (&at(name), code, 2));
    }
}

#[test]
fn the_schema_has_every_word_that_there_is_for_accounts() {
    fn words<T: Copy>(all: &[T], as_str: fn(T) -> &'static str) -> Vec<&'static str> {
        all.iter().map(|one| as_str(*one)).collect()
    }
    assert_eq!(shape::CLOSINGS, words(Closing::ALL, Closing::as_str));
    assert_eq!(
        shape::EXTERNAL_IDS,
        words(ExternalIds::ALL, ExternalIds::as_str)
    );
    assert_eq!(
        shape::FINDS_BY_ADDRESS,
        words(FindsByAddress::ALL, FindsByAddress::as_str)
    );
    assert_eq!(shape::CHANGES, words(Changes::ALL, Changes::as_str));
}

#[test]
fn the_schema_has_every_word_that_there_is_for_saml() {
    fn words<T: Copy>(all: &[T], as_str: fn(T) -> &'static str) -> Vec<&'static str> {
        all.iter().map(|one| as_str(*one)).collect()
    }
    assert_eq!(shape::SOURCES, words(SamlSource::ALL, SamlSource::as_str));
    assert_eq!(shape::SIGNED, words(SamlSigned::ALL, SamlSigned::as_str));
    assert_eq!(
        shape::NAME_FORMATS,
        words(SamlNameFormat::ALL, SamlNameFormat::as_str)
    );
    assert_eq!(
        shape::NAMES_FROM,
        words(SamlNameFrom::ALL, SamlNameFrom::as_str)
    );
}

#[test]
fn what_does_not_go_with_saml_is_told_where_it_stands() {
    let saml = |lines: &str| format!("[apps.a.saml]\n{lines}\n");
    let pem = |text: &str| saml(&format!("certificates = [\"\"\"{text}\"\"\"]"));
    for (text, at, code) in [
        (
            saml("acs_url = \"https://a.example.com\""),
            "acs_url",
            Code::SettingUnknown,
        ),
        (saml("id = \"\""), "id", Code::ValueWrong),
        (saml("id = 7"), "id", Code::ValueWrong),
        (saml("addresses = []"), "addresses", Code::ValueWrong),
        (
            saml("addresses = [\"https://a.example.com\"]"),
            "addresses[0]",
            Code::ValueWrong,
        ),
        (
            saml("addresses = [{ number = 1 }]"),
            "addresses[0].address",
            Code::SettingMissing,
        ),
        (
            saml("addresses = [{ address = \"https://a.example.com\", number = 65536 }]"),
            "addresses[0].number",
            Code::ValueWrong,
        ),
        (
            saml("addresses = [{ address = \"https://a.example.com\", index = 1 }]"),
            "addresses[0].index",
            Code::SettingUnknown,
        ),
        (
            saml("addresses = [{ address = \"a\" }, { address = \"a\", number = 2 }]"),
            "addresses[1]",
            Code::NamedTwice,
        ),
        (
            saml("naming = { from = \"mail\" }"),
            "naming.from",
            Code::ValueWrong,
        ),
        (
            saml("naming = { format = \"transient\" }"),
            "naming.format",
            Code::ValueWrong,
        ),
        (saml("signed = \"none\""), "signed", Code::ValueWrong),
        (
            saml("attributes = [{ name = \"a\" }]"),
            "attributes[0].from",
            Code::SettingMissing,
        ),
        (
            saml("attributes = [{ name = \"a\", from = \"phone\" }]"),
            "attributes[0].from",
            Code::ValueWrong,
        ),
        (pem("AB:CD"), "certificates[0]", Code::ValueWrong),
        (
            pem("-----BEGIN PRIVATE KEY-----\nAQID"),
            "certificates[0]",
            Code::SecretInFile,
        ),
        (
            pem(
                "-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----\n-----BEGIN RSA PRIVATE KEY-----",
            ),
            "certificates[0]",
            Code::SecretInFile,
        ),
    ] {
        let faults = read(&text, "a.toml", None).unwrap_err();
        let told: Vec<_> = faults
            .first
            .iter()
            .map(|one| (&*one.at, one.code))
            .collect();
        assert_eq!(told, [(&*format!("apps.a.saml.{at}"), code)], "{text}");
        // What stands in the file is never repeated.
        assert!(!format!("{:?}", faults.first).contains("AQID"));
    }
    for line in [
        "public = true",
        "redirect_addresses = [\"https://a.example.com/b\"]",
        "logout_addresses = []",
        "pkce_required = true",
        "groups_in_id_token = true",
        "profile_in_id_token = true",
        "offline_access = false",
        "outlasts_sign_out = false",
        "tell_sign_out_address = \"\"",
        "secret = { variable = \"A\" }",
        "template = \"grafana\"",
        "front_check = { host = \"a.example.com\" }",
    ] {
        let faults = read(&format!("[apps.a]\n{line}\nsaml = {{}}"), "a.toml", None).unwrap_err();
        let told: Vec<_> = faults.first.iter().map(|one| &*one.at).collect();
        let name = line.split(' ').next().unwrap();
        assert_eq!(told, [format!("apps.a.{name}")], "{line}");
        assert_eq!(faults.first[0].spot.line, 2);
    }
    // All that a file could say for an app that uses OpenID Connect is in the list above.
    let of_every = [
        "renamed_from",
        "title",
        "enabled",
        "launch_address",
        "needs_full_name",
        "roles",
        "access",
        "look",
        "sign_up",
        "saml",
        "provisioning",
        // What a template is by decides it, and is told at "template" when it does not fit.
        "template",
        "blanks",
    ];
    for setting in shape::settings("apps.*") {
        let refused = saml::OF_OTHERS.contains(&setting.name);
        assert_eq!(
            refused,
            !of_every.contains(&setting.name),
            "{}",
            setting.name
        );
    }
}

/// Only the hash of a secret goes into what is planned, under the app that it is for.
#[test]
fn a_secret_is_put_where_the_file_refers_to_it() {
    let hash = |secret: &SecretRef| match (&*secret.app, secret.kind) {
        ("grafana", SecretKind::App) => Some([1; 32]),
        ("wiki", SecretKind::ProxyKey) => Some([2; 32]),
        _ => None,
    };
    let mut next = 100;
    let new = |_| {
        next += 1;
        [next; 32]
    };
    let wanted = good(EXAMPLE).with_hashes(hash, new, |_| None, |_| None);
    let [grafana, _, wiki, _] = wanted.apps.as_slice() else {
        panic!()
    };
    assert_eq!(grafana.secret.as_ref().unwrap().is, [1; 32]);
    assert_eq!(wiki.secret, None);
    let check = wiki.front_check.as_ref().unwrap();
    assert_eq!(check.proxy_key.as_ref().unwrap().is, [2; 32]);
    let unknown = [
        grafana.unknown_secret,
        wiki.unknown_secret,
        check.unknown_key,
    ];
    assert_eq!(unknown, [[101; 32], [103; 32], [104; 32]]);
}

/// A template is a shorter way to say the same app, and what is said beside it counts before it.
#[test]
fn an_app_of_a_template_is_the_app_that_hand_would_write() {
    let app = |text: &str| {
        let app = good(text).wanted.apps.remove(0);
        let mut app = app.when_made().into_owned();
        app.of_template = None;
        // Where it was said is all that differs.
        app.spot = Default::default();
        app.public
            .iter_mut()
            .for_each(|one| one.spot = Default::default());
        app.redirect_addresses
            .iter_mut()
            .for_each(|one| one.spot = Default::default());
        app.pkce_required
            .iter_mut()
            .for_each(|one| one.spot = Default::default());
        app
    };
    let short =
        "[apps.grafana]\ntemplate = \"grafana\"\nblanks = { app_url = \"grafana.example.com\" }\n";
    let long = r#"[apps.grafana]
title = "Grafana"
launch_address = "https://grafana.example.com"
public = false
redirect_addresses = ["https://grafana.example.com/login/generic_oauth"]
pkce_required = true
groups_in_id_token = true
offline_access = true
"#;
    assert_eq!(app(short), app(long));
    // What the template says is kept apart from what the file says, which is nothing here: for an
    // app that is there it counts for nothing.
    let read = good(short).wanted.apps.remove(0);
    let of_template = read.of_template.clone();
    let nothing = WantedApp {
        spot: read.spot,
        name: "grafana".to_owned(),
        of_template,
        ..WantedApp::default()
    };
    assert_eq!(read, nothing);
    let own = "title = \"Graphs\"\nredirect_addresses = [\"https://graphs.example.com/back\"]\n";
    let own = app(&format!("{short}{own}"));
    assert_eq!(own.title.as_deref(), Some("Graphs"));
    let list = own.redirect_addresses.unwrap().is;
    assert_eq!(list, ["https://graphs.example.com/back"]);
    assert_eq!(own.offline_access, Some(true));
    assert_eq!(own.needs_full_name, None);
}

#[test]
fn what_a_template_cannot_be_made_of_is_told_with_its_line() {
    for (text, at) in [
        ("template = \"nothing-of-ours\"\n", "2:12 apps.a.template"),
        ("template = \"slack\"\n", "2:12 apps.a.blanks.workspace"),
        ("template = \"microsoft-365\"\n", "2:12 apps.a.template"),
        ("template = 1\n", "2:12 apps.a.template"),
        ("template = \"grafana\"\n", "2:12 apps.a.blanks.app_url"),
        (
            "template = \"grafana\"\nblanks = { app_url = \"http://a.example.com\" }\n",
            "3:22 apps.a.blanks.app_url",
        ),
        (
            "template = \"grafana\"\nblanks = { app_url = \"a.example.com\", team = \"x\" }\n",
            "3:46 apps.a.blanks.team",
        ),
        (
            "template = \"grafana\"\nblanks = \"x\"\n",
            "3:10 apps.a.blanks",
        ),
        (
            "template = \"grafana\"\nblanks = { app_url = 1 }\n",
            "3:22 apps.a.blanks.app_url",
        ),
        (
            "blanks = { app_url = \"a.example.com\" }\n",
            "2:10 apps.a.blanks",
        ),
    ] {
        let (place, _) = fault(&format!("[apps.a]\n{text}"));
        assert_eq!(place, format!("{at} value_wrong"), "{text}");
    }
    let text = "[apps.a]\ntemplate = \"grafana\"\nblanks = { app_url = \"a.example.com\" }\npublic = true\npkce_required = false\n";
    assert_eq!(fault(text).0, "5:17 apps.a.pkce_required value_wrong");
}

#[test]
fn a_fault_says_its_line_its_column_and_what_was_meant() {
    for (text, place, says) in [
        (
            "[app.wiki]\n",
            "1:2 app setting_unknown",
            "\"apps\", as in [apps.NAME]",
        ),
        (
            "[apps.wiki]\ntitel = \"Wiki\"\n",
            "2:1 apps.wiki.titel setting_unknown",
            "meant \"title\"",
        ),
        (
            "[apps.wiki]\n  redirect_uris = []\n",
            "2:3 apps.wiki.redirect_uris setting_unknown",
            "meant \"redirect_addresses\"",
        ),
        (
            "[apps.wiki]\nmailer = 1\n",
            "2:1 apps.wiki.mailer setting_unknown",
            "In [apps.wiki] there can be: renamed_from, title",
        ),
        ("[apps.Wiki]\n", "1:7 apps.Wiki value_wrong", "\"wiki\""),
        (
            "[apps]\ntitle = \"Wiki\"\n",
            "2:1 apps.title value_wrong",
            "[apps.NAME]",
        ),
        (
            "[apps]\nwiki = \"Wiki\"\n",
            "2:1 apps.wiki value_wrong",
            "[apps.wiki]",
        ),
        ("apps = []\n", "1:1 apps value_wrong", "[apps.NAME]"),
        ("rules = 1\n", "1:1 rules value_wrong", "[rules]"),
        (
            "[apps.wiki]\ntitle = 1\n",
            "2:9 apps.wiki.title value_wrong",
            "a number, and it has to be text",
        ),
        (
            "[apps.wiki]\nenabled = \"yes\"\n",
            "2:11 apps.wiki.enabled value_wrong",
            "without quotes",
        ),
        (
            "[apps.wiki]\ntitle = \"\"\n",
            "2:9 apps.wiki.title value_wrong",
            "nothing in this",
        ),
        (
            "[rules]\nidle_minutes = 0\n",
            "2:16 rules.idle_minutes value_wrong",
            "from 1 to 44640",
        ),
        (
            "[rules]\nidle_minutes = 0x10\n",
            "2:16 rules.idle_minutes value_wrong",
            "whole number",
        ),
        (
            "[rules]\nidle_minutes = 1.5\n",
            "2:16 rules.idle_minutes value_wrong",
            "whole number",
        ),
        (
            "[organization]\naudit_kept_days = 29\n",
            "2:19 organization.audit_kept_days value_wrong",
            "from 30 to 3660",
        ),
        (
            "[rules]\nmethods = [\"passkeys\"]\n",
            "2:12 rules.methods[0] value_wrong",
            "meant \"passkey\"",
        ),
        (
            "[rules]\nmethods = []\n",
            "2:11 rules.methods value_wrong",
            "at least one",
        ),
        (
            "[rules]\nmethods = \"passkey\"\n",
            "2:11 rules.methods value_wrong",
            "square brackets",
        ),
        (
            "[roles]\nmember = []\n",
            "2:1 roles.member setting_unknown",
            "owner, admin, helper, auditor",
        ),
        (
            "[roles]\nadmin = [\"ada\"]\n",
            "2:10 roles.admin[0] value_wrong",
            "email address",
        ),
        (
            "[groups.staff]\nmembers = [\n  \"ada@example.com\",\n  \"Ada@Example.com\",\n]\n",
            "4:3 groups.staff.members[1] named_twice",
            "Leave it out",
        ),
        (
            "[groups.staff]\nmembers = [\"ops\"]\n",
            "2:12 groups.staff.members[0] value_wrong",
            "person",
        ),
        (
            "[groups.staff]\nrenamed_from = \"staff\"\n",
            "2:16 groups.staff.renamed_from value_wrong",
            "before",
        ),
        (
            "[groups.a]\nrenamed_from = \"c\"\n[groups.b]\nrenamed_from = \"c\"\n",
            "4:16 groups.b.renamed_from value_wrong",
            "one cannot become two",
        ),
        (
            "[apps.a]\nrenamed_from = \"b\"\n[apps.b]\n",
            "2:16 apps.a.renamed_from value_wrong",
            "something else by this name",
        ),
        (
            "[apps.a.roles]\nr = \"R\"\ns = { renamed_from = \"r\" }\n",
            "3:22 apps.a.roles.s.renamed_from value_wrong",
            "something else by this name",
        ),
        (
            "[apps.wiki]\naccess = [\"All Staff\"]\n",
            "2:11 apps.wiki.access[0] value_wrong",
            "A title is not a name",
        ),
        (
            "[apps.wiki]\naccess = [1]\n",
            "2:11 apps.wiki.access[0] value_wrong",
            "a number, and says nobody",
        ),
        (
            "[apps.wiki]\naccess = [\"a\", \"a\"]\n",
            "2:16 apps.wiki.access[1] named_twice",
            "before",
        ),
        (
            "[apps.wiki]\naccess = [{ role = \"admin\" }]\n",
            "2:11 apps.wiki.access[0].to setting_missing",
            "who has access",
        ),
        (
            "[apps.wiki]\naccess = [{ to = \"a\", as = \"b\" }]\n",
            "2:23 apps.wiki.access[0].as setting_unknown",
            "\"role\"",
        ),
        (
            "[apps.wiki]\nredirect_addresses = []\n",
            "2:22 apps.wiki.redirect_addresses value_wrong",
            "at least one",
        ),
        (
            "[apps.wiki]\nredirect_addresses = [\"http://wiki.example.com/\"]\n",
            "2:23 apps.wiki.redirect_addresses[0] value_wrong",
            "begins with https://",
        ),
        (
            "[apps.wiki]\nredirect_addresses = [\"https://wiki.example.com/_hallkeep/back\"]\n[apps.wiki.front_check]\nhost = \"wiki.example.com\"\n",
            "2:23 apps.wiki.redirect_addresses[0] value_wrong",
            "brings its own address",
        ),
        (
            "[apps.wiki]\npublic = true\npkce_required = false\n",
            "3:17 apps.wiki.pkce_required value_wrong",
            "make it true",
        ),
        (
            "[apps.wiki]\npublic = true\nsecret = { variable = \"A\" }\n",
            "3:10 apps.wiki.secret value_wrong",
            "The app is public",
        ),
        (
            "[apps.wiki]\nsecret = { variable = \"$A\" }\n",
            "2:23 apps.wiki.secret.variable value_wrong",
            "without a $",
        ),
        (
            "[apps.wiki]\nsecret = { file = \"\" }\n",
            "2:19 apps.wiki.secret.file value_wrong",
            "wiki.secret",
        ),
        (
            "[apps.wiki]\nsecret = {}\n",
            "2:10 apps.wiki.secret value_wrong",
            "{ file = \"PATH\" }",
        ),
        (
            "[apps.wiki]\nsecret = { file = \"a\", variable = \"A\" }\n",
            "2:10 apps.wiki.secret value_wrong",
            "one place",
        ),
        (
            "[apps.wiki]\nsecret = { file = \"a\", env = \"A\" }\n",
            "2:10 apps.wiki.secret value_wrong",
            "one place",
        ),
        (
            "[apps.wiki.roles]\nAdmin = \"Admin\"\n",
            "2:1 apps.wiki.roles.Admin value_wrong",
            "\"admin\"",
        ),
        (
            "[apps.wiki]\nroles = [\"admin\"]\n",
            "2:9 apps.wiki.roles value_wrong",
            "admin = \"Admin\"",
        ),
        (
            "[apps.wiki.roles]\na = { titel = \"A\" }\n",
            "2:7 apps.wiki.roles.a.titel setting_unknown",
            "renamed_from",
        ),
        (
            "[apps.wiki.front_check]\nhost = \"login.example.com\"\n",
            "2:8 apps.wiki.front_check.host value_wrong",
            "a name of its own",
        ),
        (
            "[opened_apps.wiki]\n",
            "1:14 opened_apps.wiki value_wrong",
            "by its id",
        ),
        (
            "[apps.wiki]\ntitle \"Wiki\"\n",
            "2:7  file_not_toml",
            "in quotes",
        ),
        (
            "[apps.wiki]\ntitle = \"a\"\ntitle = \"b\"\n",
            "3:1  file_not_toml",
            "duplicate key",
        ),
    ] {
        let (told, words) = fault(text);
        assert_eq!(told, place, "{text}\n{words}");
        assert!(words.contains(says), "{text}\n{words}");
    }
}

/// A column counts letters and not bytes, as an editor does.
#[test]
fn a_column_is_the_one_an_editor_shows() {
    let (told, _) = fault("[groups.a]\nmembers = [\"ada@ünï.example\", \"x\"]\n");
    assert!(told.starts_with("2:31 "), "{told}");
}

#[test]
fn everything_that_is_wrong_is_told_from_the_top_and_the_rest_is_counted() {
    let text = "[rules]\nidle = 1\n[apps.wiki]\ntitel = 1\n[groups.a]\nx = 1\n";
    let lines: Vec<_> = faults(text).iter().map(|one| one.spot.line).collect();
    assert_eq!(lines, [2, 4, 6]);
    let many: String = (0..5000).map(|at| format!("x{at} = 1\n")).collect();
    let faults = read(&many, "hallkeep.toml", None).unwrap_err();
    assert_eq!((faults.count, faults.first.len()), (5000, 20));
}

/// Refusal: a secret in the file itself, wherever it stands, and it is not said again.
#[test]
fn a_secret_in_the_file_is_refused_and_never_repeated() {
    const SECRET: &str = "hk_app_0123456789012345678901234567890123456789abc";
    for text in [
        format!("[apps.wiki]\nsecret = \"{SECRET}\"\n"),
        "[apps.wiki]\nsecret = \"correct horse\"\n".to_owned(),
        format!("[apps.wiki]\nsecret = {{ variable = \"{SECRET}\" }}\n"),
        format!("[apps.wiki]\nsecret = {{ file = \"{SECRET}\" }}\n"),
        format!("[apps.wiki]\ntitle = \"{SECRET}\"\n"),
        format!("[apps.wiki.front_check]\nproxy_key = \"hk_proxy_{SECRET}\"\n"),
    ] {
        let told = faults(&text);
        assert_eq!(told[0].code, Code::SecretInFile, "{text}");
        let words = format!("{told:?}");
        assert!(
            !words.contains("hk_") && !words.contains("horse"),
            "{words}"
        );
    }
    // What stands where no text belongs is not shown either.
    let odd = format!("[apps.wiki]\nenabled = \"{SECRET}\"\nname = \"{SECRET}\"\n");
    assert!(!format!("{:?}", faults(&odd)).contains("hk_app"));
    // Nor by the parser, for a file that is none.
    let odd = format!("[apps.wiki]\nsecret = {SECRET}\n");
    assert!(!format!("{:?}", faults(&odd)).contains("hk_app"));
}

#[test]
fn a_file_has_a_name_and_an_end() {
    for name in ["", "a\nb", &"a".repeat(201), "hk_key_1"] {
        assert!(read("", name, None).is_err(), "{name:?}");
    }
    let long = "#".repeat(LONGEST + 1);
    let told = read(&long, "a.toml", None).unwrap_err();
    assert_eq!(told.first[0].code, Code::TooLong);
}

/// What someone else wrote is not shown to a terminal as it stands.
#[test]
fn a_name_that_moves_the_cursor_is_not_shown_as_it_is() {
    for text in [
        "\"\\u001b[31m\" = 1\n",
        "[apps.\"a\\nb\"]\n",
        "[apps.\"\\u202eikiw\"]\n",
        "[apps.wiki.roles]\n\"\\u0007\" = \"A\"\n",
        "[apps.wiki]\naccess = [{ to = \"a\", \"\\u001b\" = 1 }]\n",
    ] {
        for fault in faults(text) {
            let words = format!("{}{}{}", fault.at, fault.detail, fault.fix);
            assert!(
                !words
                    .chars()
                    .any(|one| one.is_control() || one == '\u{202e}'),
                "{words:?}"
            );
        }
    }
}

/// Deep nesting, odd numbers and halves of things are refused and never a panic.
#[test]
fn nothing_that_is_sent_panics() {
    let deep = format!("a = {}1{}", "[".repeat(100_000), "]".repeat(100_000));
    for text in [
        &deep,
        "\u{feff}[apps.wiki]\n",
        "[",
        "a.b.c.d = 1",
        "[[apps]]\n",
        "[[apps.wiki]]\n",
        "apps.wiki.access.to = 1",
        "[apps.\"\"]\n",
        "[rules]\nidle_minutes = 99999999999999999999999\n",
        "[rules]\nidle_minutes = 1979-05-27\n",
        "\r\n\r\n[x]\r\n",
        "\0",
    ] {
        let _ = read(text, "hallkeep.toml", None);
    }
    for end in 0..EXAMPLE.len() {
        if let Some(part) = EXAMPLE.get(..end) {
            let _ = read(part, "hallkeep.toml", None);
        }
    }
}

#[test]
fn the_schema_has_every_setting_and_knows_the_example() {
    let schema = schema();
    let example: Value = toml::from_str(EXAMPLE).unwrap();
    assert_eq!(unknown(&example, &schema), Vec::<String>::new());
    let odd: Value = toml::from_str("[apps.wiki]\ntitel = 1\n[apps.Wiki]\n").unwrap();
    assert_eq!(unknown(&odd, &schema), ["Wiki", "titel"]);
    let app = &schema["properties"]["apps"]["patternProperties"];
    let app = app.as_object().unwrap().values().next().unwrap();
    for setting in shape::settings("apps.*") {
        let what = &app["properties"][setting.name]["description"];
        assert_eq!(what, setting.what);
    }
}

/// The names in a file that a schema does not have. It knows of a schema what ours says.
fn unknown(value: &Value, schema: &Value) -> Vec<String> {
    let Value::Object(fields) = value else {
        return Vec::new();
    };
    // Of several forms the one whose required names are there.
    let has = |form: &&Value| {
        let mut needs = form["required"].as_array().into_iter().flatten();
        form["type"] == "object" && needs.all(|name| fields.contains_key(name.as_str().unwrap()))
    };
    let mut forms = schema["oneOf"].as_array().into_iter().flatten();
    let schema = forms.find(has).unwrap_or(schema);
    let mut names = Vec::new();
    for (name, value) in fields {
        let own = schema["patternProperties"].as_object();
        let own = own.and_then(|own| own.iter().next());
        // A person is named by their address, and an outside login by its title.
        let fits = |by: &str| values::is_name(name) || name.contains('@') || by.starts_with("^.{");
        let own = own.filter(|(by, _)| fits(by)).map(|(_, own)| own);
        // What a table of blanks holds, each by its name.
        let other = schema
            .get("additionalProperties")
            .filter(|one| one.is_object());
        match schema["properties"].get(name).or(own).or(other) {
            Some(schema) => names.extend(unknown(value, schema)),
            None => names.push(name.clone()),
        }
    }
    names
}

/// What the lists for the API name is there in a file, and each setting of a file sets something.
#[test]
fn what_covers_a_setting_of_the_api_is_a_setting_of_a_file() {
    let mut places = std::collections::BTreeSet::new();
    for Section { at, settings, .. } in SECTIONS {
        places.insert((*at).to_owned());
        for setting in *settings {
            places.insert(if at.is_empty() {
                setting.name.to_owned()
            } else {
                format!("{at}.{}", setting.name)
            });
        }
    }
    for (setting, place) in COVERED {
        assert!(
            places.contains(*place),
            "{setting} is said to be set by {place}, and no file has that"
        );
    }
    let without = [
        "organization.name",
        "roles.owner",
        "roles.helper",
        "roles.auditor",
        // Tables, whose own settings are looked at by themselves.
        "apps.*.provisioning",
        "apps.*.saml",
        "apps.*.saml.naming",
        "organization.look",
        "apps.*.look",
        "apps.*.sign_up",
        "outside_logins.*.saml",
    ];
    for Section { at, settings, .. } in SECTIONS.iter().filter(|section| !section.at.is_empty()) {
        for setting in *settings {
            let place = format!("{at}.{}", setting.name);
            let covers = COVERED.iter().any(|(_, covers)| *covers == place);
            assert!(
                covers || without.contains(&&*place),
                "{place} sets nothing of the API"
            );
        }
    }
    for (setting, why) in LEFT_OUT {
        assert!(why.ends_with('.'), "{setting}");
        assert!(
            COVERED.iter().all(|(covered, _)| covered != setting),
            "{setting} is in both lists"
        );
    }
}

const BY_SLACK: &str =
    "[apps.chat]\ntemplate = \"slack\"\nblanks = { workspace = \"northwind-dental\" }\n";

#[test]
fn an_app_of_a_saml_template_is_the_app_that_hand_would_write() {
    let long = r#"[apps.chat]
title = "Slack"
launch_address = "https://northwind-dental.slack.com"
needs_full_name = false

[apps.chat.saml]
id = "https://slack.com"
addresses = [{ address = "https://northwind-dental.slack.com/sso/saml" }]
naming = { format = "persistent", from = "permanent_id", within = "northwind-dental.slack.com", meant_for = "https://slack.com" }
attributes = [
    { name = "User.Email", from = "address" },
    { name = "first_name", from = "given_name" },
    { name = "last_name", from = "family_name" },
]
"#;
    // All but where each thing was said, which is all that differs.
    let app = |text: &str| {
        let app = good(text).wanted.apps.remove(0);
        let app = app.when_made().into_owned();
        let saml = app.saml.unwrap();
        (
            (
                app.title,
                app.launch_address,
                app.needs_full_name == Some(true),
            ),
            (saml.id.unwrap().is, saml.addresses.unwrap().is),
            (saml.naming.unwrap().is, saml.attributes.unwrap().is),
            (
                saml.certificates,
                saml.checks_requests,
                saml.signed,
                saml.answers_anyway,
            ),
        )
    };
    assert_eq!(app(BY_SLACK), app(long));
    // For an app that is there the template counts for nothing: the file says no SAML of it.
    assert_eq!(good(BY_SLACK).wanted.apps.remove(0).saml, None);
}

/// What the file says beside a template counts before it, setting by setting.
#[test]
fn what_is_said_beside_a_saml_template_counts_before_it() {
    let own = r#"
[apps.chat.saml]
id = "https://chat.example.com"
naming = { within = "other.example.com" }
signed = "assertion"
answers_anyway = true
another_account = true
checks_requests = false
"#;
    let made = |text: &str| {
        let app = good(text).wanted.apps.remove(0);
        *app.when_made().into_owned().saml.unwrap()
    };
    let (template, both) = (made(BY_SLACK), made(&format!("{BY_SLACK}{own}")));
    assert_eq!(both.id.unwrap().is, "https://chat.example.com");
    let (naming, of) = (both.naming.unwrap().is, template.naming.unwrap().is);
    assert_eq!(naming.within, Some(Some("other.example.com".to_owned())));
    assert_eq!(
        (naming.format, naming.from, naming.meant_for),
        (of.format, of.from, of.meant_for)
    );
    assert_eq!(
        (
            both.answers_anyway,
            both.another_account,
            both.signed.is_some()
        ),
        (Some(true), true, true)
    );
    assert_eq!(both.checks_requests.map(|one| one.is), Some(false));
    let addresses = |one: Option<At<Vec<SamlAddress>>>| one.map(|one| one.is);
    assert_eq!(addresses(both.addresses), addresses(template.addresses));
    assert_eq!(
        both.attributes.map(|one| one.is),
        template.attributes.map(|one| one.is)
    );
}

/// What a template says stands for what a file leaves unsaid, also in a table that says a part.
#[test]
fn what_a_file_leaves_unsaid_of_a_saml_template_is_as_the_template_says() {
    let own = "[apps.chat.saml]\nnaming = { meant_for = \"https://chat.example.com\" }\n";
    let app = good(&format!("{BY_SLACK}{own}")).wanted.apps.remove(0);
    let naming = app
        .when_made()
        .into_owned()
        .saml
        .unwrap()
        .naming
        .unwrap()
        .is;
    assert_eq!(
        naming.within,
        Some(Some("northwind-dental.slack.com".to_owned()))
    );

    // No template asks for both names today.
    let given = [
        ("entity_id", "https://a.example.com"),
        ("acs_address", "https://a.example.com/acs"),
    ];
    let given = given.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let template = templates::find("any-saml").unwrap();
    let mut filled = template
        .saml_app(&given.into_iter().collect(), |_| Ok(()))
        .unwrap();
    filled.needs_full_name = true;
    let of_template = Some(read::of_saml_template(Spot::default(), &filled));
    let mut app = WantedApp {
        of_template,
        ..WantedApp::default()
    };
    assert_eq!(app.when_made().needs_full_name, Some(true));
    app.needs_full_name = Some(false);
    assert_eq!(app.when_made().needs_full_name, Some(false));
}

/// Refusal: something of OpenID Connect beside a template of an app that uses SAML, or a table of
/// SAML beside one of an app that does not.
#[test]
fn what_does_not_go_with_a_saml_template_is_told_where_it_stands() {
    let told = |text: &str| {
        let faults = read(text, "a.toml", None).unwrap_err();
        let told: Vec<_> = faults.first.iter().map(|one| one.at.clone()).collect();
        told
    };
    for line in [
        "public = false",
        "redirect_addresses = [\"https://a.example.com/back\"]",
        "pkce_required = true",
        "secret = { variable = \"A\" }",
        "front_check = { host = \"a.example.com\" }",
    ] {
        let name = line.split(' ').next().unwrap();
        let at = format!("apps.chat.{name}");
        assert_eq!(told(&format!("{BY_SLACK}{line}\n")), [at], "{line}");
    }
    let oidc = "[apps.a]\ntemplate = \"grafana\"\nblanks = { app_url = \"a.example.com\" }\n";
    assert_eq!(told(&format!("{oidc}[apps.a.saml]\n")), ["apps.a.template"]);
}

/// What a file says of an outside login, each kind with its own settings.
#[test]
fn how_an_outside_login_is_set_up_is_read() {
    let all = good(EXAMPLE).wanted.outside_logins;
    let [google, other, saml] = all.as_slice() else {
        panic!("{all:?}")
    };
    let title = |title: &str| LoginCalled::Title(title.to_owned());
    assert_eq!(
        (&google.called, google.kind.is),
        (&title("Google"), LoginKind::Google)
    );
    let narrowed = OnlyIf {
        claim: "hd".to_owned(),
        is: "example.com".to_owned(),
    };
    assert_eq!(google.only.as_ref().unwrap().is, Some(narrowed));
    assert_eq!(google.lets_in.as_ref().unwrap().is, LetsIn::HereOrInvited);
    assert!(!google.enabled.as_ref().unwrap().is && google.issuer.is_none());
    assert_eq!(other.renamed_from.as_ref().unwrap().is, title("Work"));
    assert_eq!(
        other.issuer.as_ref().unwrap().is,
        "https://login.example.com"
    );
    let only = other.only.as_ref().unwrap().is.as_ref().unwrap();
    assert_eq!(only.in_a_line(), "department: sales");
    // What is not said is told apart from what is empty.
    assert!(other.client_id.is_none() && other.enabled.is_none());
    let their = &saml.saml;
    assert_eq!(
        their.sign_in.as_ref().unwrap().is,
        "https://sso.example.com/sign-in"
    );
    assert_eq!(their.name_in.as_ref().unwrap().is, "displayName");
    let none = "[outside_logins.A]\nkind = \"google\"\nonly_domain = \"\"\n[outside_logins.B]\nkind = \"open_id\"\nonly_with = { claim = \"\", is = \"\" }\n";
    for one in good(none).wanted.outside_logins {
        assert_eq!(one.only.unwrap().is, None);
    }
    // By its id, for one whose title does not tell it apart.
    let id = OutsideLoginId::new();
    let file = good(&format!("[outside_logins.{id}]\nkind = \"github\"\n"));
    assert_eq!(file.wanted.outside_logins[0].called, LoginCalled::Id(id));
}

/// Each certificate goes to the login that has it, and none to an app of the same name.
#[test]
fn certificates_of_the_other_server_go_to_their_login() {
    let pem = |text: &str| {
        format!("\"\"\"\n-----BEGIN CERTIFICATE-----\n{text}\n-----END CERTIFICATE-----\n\"\"\"")
    };
    let (one, two) = (pem("AQID"), pem("BAUG"));
    let file = good(&format!(
        "[apps.wiki.saml]\ncertificates = [{one}]\n[outside_logins.wiki]\nkind = \"saml\"\n[outside_logins.wiki.saml]\ncertificates = [{two}, {one}]\n[outside_logins.other]\nkind = \"saml\"\nsaml.certificates = [{one}]\n"
    ));
    let of_app = |one: &CertificateText| {
        Some(SamlCertificate {
            der: one.text.clone().into_bytes(),
            fingerprint: [0; 32],
        })
    };
    let theirs = |one: &CertificateText| {
        Some(TheirCertificate {
            der: one.text.clone().into_bytes(),
            fingerprint: [0; 32],
            key: [0; 32],
            ends_at: time::OffsetDateTime::UNIX_EPOCH,
            added_at: None,
            added_by: None,
            last_signed_at: None,
            last_tried_by: None,
            signs_people_in: false,
            key_may_be_known: false,
        })
    };
    let wanted = file.with_hashes(|_| None, |_| [0; 32], of_app, theirs);
    let app = wanted.apps[0].saml.as_ref().unwrap();
    assert_eq!(app.certificates.as_ref().unwrap().is.len(), 1);
    let counts = wanted.outside_logins.iter().map(|login| {
        let all = &login.saml.certificates.as_ref().unwrap().is;
        (login.called.text(), all.len())
    });
    let counts: Vec<_> = counts.collect();
    assert_eq!(counts, [("wiki".to_owned(), 2), ("other".to_owned(), 1)]);
}

/// Refusal: neither the secret nor where it is kept, whatever stands there, and it is not said again.
#[test]
fn no_file_says_the_secret_of_an_outside_login() {
    for name in ["client_secret", "secret"] {
        for value in [
            "\"correct horse\"",
            "{ variable = \"HORSE\" }",
            "{ file = \"horse\" }",
            "7",
        ] {
            let text = format!("[outside_logins.Google]\nkind = \"google\"\n{name} = {value}\n");
            let (told, fix) = fault(&text);
            let expected = format!("3:1 outside_logins.Google.{name} secret_in_file");
            assert_eq!(told, expected);
            assert!(fix.contains("--secret-file") && !fix.to_lowercase().contains("horse"));
        }
    }
    let key = "[outside_logins.A]\nkind = \"saml\"\nsaml.certificates = [\"-----BEGIN PRIVATE KEY-----horse\"]\n";
    let (told, words) = fault(key);
    assert!(
        told.ends_with("saml.certificates[0] secret_in_file"),
        "{told}"
    );
    assert!(words.contains("at the other server") && !words.contains("horse"));
}

#[test]
fn what_does_not_go_with_an_outside_login_is_told_where_it_stands() {
    let id = OutsideLoginId::new();
    let with = |kind: &str, line: &str| {
        format!("[outside_logins.\"The login\"]\nkind = \"{kind}\"\n{line}\n")
    };
    let at = |of: &str| format!("outside_logins.\"The login\".{of}");
    for (text, expected) in [
        (
            "[outside_logins.\"The login\"]\n".to_owned(),
            format!("1:17 {} setting_missing", at("kind")),
        ),
        (
            with("okta", ""),
            format!("2:8 {} value_wrong", at("kind")),
        ),
        (
            with("google", "issuer = \"https://a.example\""),
            format!("3:1 {} value_wrong", at("issuer")),
        ),
        (
            with("saml", "client_id = \"a\""),
            format!("3:1 {} value_wrong", at("client_id")),
        ),
        (
            with("open_id", "only_domain = \"a.example\""),
            format!("3:1 {} value_wrong", at("only_domain")),
        ),
        (
            with("google", "only_domain = \"ada@a.example\""),
            format!("3:15 {} value_wrong", at("only_domain")),
        ),
        (
            with("google", "only_with = { claim = \"a\", is = \"b\" }"),
            format!("3:1 {} value_wrong", at("only_with")),
        ),
        (
            with("open_id", "only_with = { claim = \"a\", is = \"\" }"),
            format!("3:13 {} value_wrong", at("only_with")),
        ),
        (
            with("open_id", "only_with = { claim = \"a\" }"),
            format!("3:13 {} setting_missing", at("only_with.is")),
        ),
        (
            with("github", "saml.name_attribute = \"a\""),
            format!("3:1 {} value_wrong", at("saml")),
        ),
        (
            with("google", "client_id = \"\""),
            format!("3:13 {} value_wrong", at("client_id")),
        ),
        (
            with("google", "lets_in = \"anybody\""),
            format!("3:11 {} value_wrong", at("lets_in")),
        ),
        (
            with("saml", "saml.sign_in_address = \"http://a.example\""),
            format!("3:24 {} value_wrong", at("saml.sign_in_address")),
        ),
        (
            with("google", "on = true"),
            format!("3:1 {} setting_unknown", at("on")),
        ),
        (
            with("google", "title = \"Google\""),
            format!("3:1 {} setting_unknown", at("title")),
        ),
        (
            with("google", "renamed_from = \"The login\""),
            format!("3:16 {} value_wrong", at("renamed_from")),
        ),
        (
            format!("[outside_logins.{id}]\nkind = \"google\"\nrenamed_from = \"A\"\n"),
            format!("3:16 outside_logins.{id}.renamed_from value_wrong"),
        ),
        (
            "[outside_logins.\"\"]\nkind = \"google\"\n".to_owned(),
            "1:17 outside_logins.\"\" value_wrong".to_owned(),
        ),
        (
            "[outside_logins]\nkind = \"google\"\n".to_owned(),
            "2:1 outside_logins.kind value_wrong".to_owned(),
        ),
        (
            // One title, once with a space too many.
            "[outside_logins.\"A b\"]\nkind = \"google\"\n[outside_logins.\"A b \"]\nkind = \"google\"\n"
                .to_owned(),
            "3:17 outside_logins.\"A b \" named_twice".to_owned(),
        ),
    ] {
        assert_eq!(fault(&text).0, expected, "{text}");
    }
    let one = "\"\"\"\n-----BEGIN CERTIFICATE-----\n";
    let many: Vec<_> = (0..11)
        .map(|number| format!("{one}{number}\"\"\""))
        .collect();
    let (told, _) = fault(&with(
        "saml",
        &format!("saml.certificates = [{}]", many.join(", ")),
    ));
    assert_eq!(
        told,
        format!("3:21 {} value_wrong", at("saml.certificates"))
    );
}

/// Nothing becomes two logins, or takes the title of one that is here as well.
#[test]
fn an_outside_login_has_one_title_before() {
    for text in [
        "[outside_logins.A]\nkind = \"google\"\nrenamed_from = \"C\"\n[outside_logins.B]\nkind = \"google\"\nrenamed_from = \"C\"\n",
        "[outside_logins.B]\nkind = \"google\"\n[outside_logins.A]\nkind = \"google\"\nrenamed_from = \"B\"\n",
    ] {
        assert!(
            fault(text).0.ends_with(".renamed_from value_wrong"),
            "{text}"
        );
    }
}
