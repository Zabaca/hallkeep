use std::collections::{BTreeMap, BTreeSet};

use hallkeep_core::{SamlNameFormat, SamlNameFrom, SamlSigned, SamlSource};

use hallkeep_core::{SamlConnection, SamlUnfit};

use super::*;

fn given(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    let pairs = pairs.iter();
    pairs
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

fn template(name: &str) -> &'static Template {
    all().iter().find(|one| one.name == name).unwrap()
}

fn examples(template: &Template) -> BTreeMap<String, String> {
    let asks = template.asks().into_iter();
    asks.map(|one| (one.name.clone(), one.example.clone()))
        .collect()
}

const OWN: Own<'static> = Own {
    issuer: "https://login.example.com",
    client_id: "an-id",
    client_secret: Some("a-secret"),
};

#[test]
fn every_file_is_here_and_is_read() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../templates/apps");
    let there: BTreeSet<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|file| file.unwrap().path())
        .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
        .collect();
    for file in FILES {
        serde_json::from_str::<Template>(file).unwrap();
    }
    let here: BTreeSet<_> = all().iter().map(|one| one.name.clone()).collect();
    assert_eq!(here, there);
    for (_, name) in ALSO_CALLED {
        assert!(here.contains(*name), "{name}");
    }
    for blank in all().iter().flat_map(|one| &one.blanks) {
        if let Some(pattern) = &blank.pattern {
            let pattern = regex_lite::Regex::new(pattern).unwrap();
            let usual = blank.usual.as_deref();
            assert!(
                usual.is_none_or(|one| pattern.is_match(one)),
                "{}",
                blank.name
            );
        }
    }
}

/// As for other names, which one was probably meant is said, and nothing is taken for it.
#[test]
fn a_name_that_no_template_has_suggests_the_nearest() {
    for (called, meant) in [
        ("slak", Some("slack")),
        ("Nextclowd", Some("nextcloud")),
        ("home-asistant", Some("home-assistant")),
        ("nothing-of-ours", None),
        ("", None),
    ] {
        assert!(find(called).is_none(), "{called}");
        let said = meant_by(called, "See the list.");
        let expected =
            meant.map_or_else(String::new, |is| format!("You probably meant \"{is}\". "));
        assert_eq!(said, format!("{expected}See the list."));
    }
    let file = crate::read("[apps.chat]\ntemplate = \"slak\"\n", "a.toml", None);
    let wrong = file.err().unwrap();
    assert_eq!(wrong.count, 1);
    assert_eq!(
        wrong.first[0].fix,
        "You probably meant \"slack\". \"hallkeep app templates\" lists them."
    );
}

/// Before an app is here, what it gets of Hallkeep stands in braces, its secret too, and nothing is left out.
#[test]
fn what_to_put_where_is_told_before_an_app_is_here() {
    let told = template("grafana").told_of_any().unwrap();
    let values: Vec<_> = told.settings.iter().map(|one| one.value.clone()).collect();
    assert!(values.iter().all(Option::is_some), "{values:?}");
    for name in ["{client_id}", "{client_secret}"] {
        assert!(
            values.contains(&Some(name.to_owned())),
            "{name}: {values:?}"
        );
    }
    for name in ["slack", "1password"] {
        assert!(template(name).told_of_any().is_none(), "{name}");
    }
}

/// What a template says is data, and every one that is offered makes an app out of its own examples,
/// with every setting filled in.
#[test]
fn every_app_that_is_offered_is_made_of_its_examples() {
    let mut offered = 0;
    for template in all() {
        if template.connect().is_err() {
            continue;
        }
        offered += 1;
        let filled = template.app(&examples(template));
        let filled = filled.unwrap_or_else(|why| panic!("{}: {why:?}", template.name));
        let public = filled.add.public;
        for address in &filled.add.redirect_addresses {
            let read = values::redirect_address(address, public);
            assert!(read.is_ok(), "{}: {address}", template.name);
        }
        for address in filled.add.logout_addresses.iter().flatten() {
            assert!(values::address(address, public).is_ok(), "{address}");
        }
        if let Some(address) = &filled.add.tell_sign_out_address {
            assert!(values::web_address(address).is_ok(), "{address}");
        }
        assert!(!filled.needs_full_name, "{}", template.name);
        let told = filled.told(&OWN);
        for one in told.settings {
            let value = one
                .value
                .unwrap_or_else(|| panic!("{}: {}", template.name, one.field));
            let left = names(&value).next().is_some();
            assert!(!left, "{}: {value}", template.name);
        }
    }
    assert!(offered >= 14, "{offered}");
}

#[test]
fn grafana_is_made_of_its_address_alone() {
    let grafana = template("grafana");
    let asks: Vec<_> = grafana.asks().iter().map(|one| &*one.name).collect();
    assert_eq!(asks, ["app_url"]);
    // As somebody types it: without https, and with a slash at the end.
    let filled = grafana
        .app(&given(&[("app_url", " grafana.example.com/ ")]))
        .unwrap();
    assert_eq!(
        filled.add.redirect_addresses,
        ["https://grafana.example.com/login/generic_oauth"]
    );
    assert_eq!(
        filled.launch_address.as_deref(),
        Some("https://grafana.example.com")
    );
    assert!(filled.add.pkce_required && !filled.add.public);
    let told = filled.told(&OWN);
    let value = |field: &str| {
        let one = told.settings.iter().find(|one| one.field == field).unwrap();
        (one.value.clone().unwrap(), one.secret)
    };
    assert_eq!(value("root_url").0, "https://grafana.example.com");
    assert_eq!(value("client_secret"), ("a-secret".to_owned(), true));
    assert_eq!(
        value("token_url").0,
        "https://login.example.com/oauth/token"
    );
    let after = Own {
        client_secret: None,
        ..OWN
    };
    let told = filled.told(&after);
    let secret = told
        .settings
        .iter()
        .find(|one| one.field == "client_secret");
    assert_eq!(secret.unwrap().value, None);
}

fn refused(name: &str, sent: &[(&str, &str)]) -> Vec<String> {
    match template(name).app(&given(sent)) {
        Err(NotMade::Blanks(faults)) => faults.into_iter().map(|one| one.blank).collect(),
        other => panic!("{name} {sent:?}: {other:?}"),
    }
}

/// A value that goes into an address cannot name another host, nor add to the address what was not
/// asked for.
#[test]
fn what_does_not_fit_its_blank_is_refused() {
    for value in [
        "",
        "   ",
        "http://grafana.example.com",
        "ftp://grafana.example.com",
        "https://grafana.example.com?x=1",
        "https://grafana.example.com#x",
        "https://someone@grafana.example.com",
        "https://grafana.example.com/*",
        "https://grafana.example.com\\@other.example.com",
        "https:/grafana.example.com",
        "http:/grafana.example.com",
        "HTTPS:grafana.example.com",
        "https//grafana.example.com",
        "htps:/grafana.example.com",
        "//grafana.example.com",
        "https://grafana example.com",
        "https://grafana.example.com/\"x",
    ] {
        assert_eq!(
            refused("grafana", &[("app_url", value)]),
            ["app_url"],
            "{value}"
        );
    }
    for value in [
        "other.example.com/x",
        "northwind.cloudflareaccess.com",
        "other.example.com#",
        "a@b",
        "a:1",
    ] {
        assert_eq!(
            refused("cloudflare-dashboard", &[("team_name", value)]),
            ["team_name"],
            "{value}"
        );
    }
    assert_eq!(refused("grafana", &[]), ["app_url"]);
    let more = [("app_url", "https://grafana.example.com"), ("realm", "x")];
    assert_eq!(refused("grafana", &more), ["realm"]);
    for value in [
        "http://example.com/back",
        "com.example:/back",
        "not an address",
    ] {
        assert_eq!(
            refused("google-workspace", &[("redirect_uri", value)]),
            ["redirect_uri"],
            "{value}"
        );
    }
    // One that is copied from the app is taken letter for letter.
    let copied = "https://example.com/copied/";
    let filled = template("google-workspace").app(&given(&[("redirect_uri", copied)]));
    assert_eq!(filled.unwrap().add.redirect_addresses, [copied]);
}

/// A value in JSON has braces of its own, and only a name between them is one of ours.
#[test]
fn the_secret_is_not_shown_to_whoever_looks_inside() {
    let filled = template("grafana").app(&given(&[("app_url", "grafana.example.com")]));
    let filled = filled.unwrap();
    let told = filled.told(&OWN);
    let shown = format!("{told:?} {:?}", told.settings);
    assert!(
        shown.contains("client_secret") && !shown.contains("a-secret"),
        "{shown}"
    );
}

#[test]
fn braces_that_hold_no_name_are_left_as_they_are() {
    let value = |name: &str| (name == "a_1").then(|| "X".to_owned());
    let text = r#"{"providers": {"id": "{a_1}", "n": {}}, "u": "{A}"} {"#;
    let made = r#"{"providers": {"id": "X", "n": {}}, "u": "{A}"} {"#;
    assert_eq!(put(text, value).as_deref(), Some(made));
    assert_eq!(put("{b}", value), None);
    assert_eq!(put("{a_1}{a_1", value).as_deref(), Some("X{a_1"));
}

#[test]
fn what_hallkeep_cannot_connect_makes_no_app() {
    for name in ["slack", "1password"] {
        let made = template(name).app(&BTreeMap::new());
        let Err(NotMade::Cannot(why)) = made else {
            panic!("{name}: {made:?}")
        };
        assert!(!why.is_empty(), "{name}");
    }
}

#[test]
fn an_app_is_known_by_what_people_call_it() {
    let named = |called: &str| {
        let all = all().iter().filter(|one| one.is(called));
        all.map(|one| &*one.name).collect::<Vec<_>>()
    };
    for (called, name) in [
        ("grafana", "grafana"),
        ("Home Assistant", "home-assistant"),
        ("homeassistant", "home-assistant"),
        ("GitLab", "gitlab"),
        ("GitLab Self-Managed", "gitlab"),
        ("Paperless", "paperless-ngx"),
        ("Proxmox", "proxmox-ve"),
    ] {
        assert_eq!(named(called), [name], "{called}");
        assert_eq!(find(called).unwrap().name, name);
    }
    for called in ["", " - ", "Home", "wiki", "Grafana Loki", "any-oidcs"] {
        assert_eq!(named(called), [""; 0], "{called}");
        assert!(find(called).is_none());
    }
}

const PEM: &str = "-----BEGIN CERTIFICATE-----\nAAAA\nBBBB\n-----END CERTIFICATE-----\n";

const OWN_SAML: OwnSaml<'static> = OwnSaml {
    id: "https://login.example.com/saml/one",
    sign_in_address: "https://login.example.com/saml/one/sign-in",
    metadata_address: "https://login.example.com/saml/one",
    certificate: Some(PEM),
};

/// Takes any connection, for what is looked at here. The server's own check is asked in the server's tests.
fn any(_: &SamlConnection) -> Result<(), SamlUnfit> {
    Ok(())
}

fn saml_examples(template: &Template) -> BTreeMap<String, String> {
    let asks = template.saml_asks().into_iter();
    asks.map(|one| (one.name.clone(), one.example.clone()))
        .collect()
}

fn made(name: &str, sent: &[(&str, &str)]) -> FilledSaml<'static> {
    template(name)
        .saml_app(&given(sent), any)
        .unwrap_or_else(|why| panic!("{name}: {why:?}"))
}

/// The blanks that are refused when this is given for one of them, and examples for the rest.
fn refused_of_saml(name: &str, blank: &str, value: &str) -> Vec<String> {
    let mut sent = saml_examples(template(name));
    sent.insert(blank.to_owned(), value.to_owned());
    match template(name).saml_app(&sent, any) {
        Err(NotMade::Blanks(faults)) => faults.into_iter().map(|one| one.blank).collect(),
        other => panic!("{name} {blank} {value}: {other:?}"),
    }
}

/// Every app with SAML that is ready makes of its examples a connection with every setting filled in, and
/// with nothing that turns a check off or gives rights. Whether Hallkeep takes it, the server's tests say.
#[test]
fn every_app_with_saml_that_is_ready_is_made_of_its_examples() {
    let mut ready = Vec::new();
    for template in all() {
        if template.saml().is_none_or(|one| one.cannot().is_some()) {
            continue;
        }
        let name = &*template.name;
        ready.push(name);
        let filled = template.saml_app(&saml_examples(template), any);
        let filled = filled.unwrap_or_else(|why| panic!("{name}: {why:?}"));
        let connection = &filled.connection;
        assert!(connection.certificates.is_empty(), "{name}");
        assert!(
            !connection.checks_requests && !connection.answers_anyway,
            "{name}"
        );
        assert_eq!(connection.signed, SamlSigned::Both, "{name}");
        assert!(!connection.attributes.is_empty(), "{name}");
        let rights = [SamlSource::Groups, SamlSource::Roles];
        let none = connection
            .attributes
            .iter()
            .all(|one| !rights.contains(&one.from));
        assert!(none, "{name}");
        // A name that never changes is said to be one, and no other is.
        let forever = connection.naming.from == SamlNameFrom::PermanentId;
        let said = connection.naming.format == SamlNameFormat::Persistent;
        assert_eq!(forever, said, "{name}");
        assert!(!filled.needs_full_name, "{name}");
        if let Some(address) = &filled.launch_address {
            assert!(values::web_address(address).is_ok(), "{name}: {address}");
        }
        assert_eq!(
            template.opened_unchecked().is_some(),
            filled.launch_address.is_none(),
            "{name}"
        );
        let told = filled.told(&OWN_SAML);
        for one in told.settings {
            let value = one.value.unwrap_or_else(|| panic!("{name}: {}", one.field));
            assert!(names(&value).next().is_none(), "{name}: {value}");
        }
    }
    ready.sort_unstable();
    assert_eq!(
        ready,
        [
            "any-saml",
            "atlassian",
            "aws-iam-identity-center",
            "figma",
            "github",
            "gitlab",
            "hubspot",
            "linear",
            "notion",
            "slack",
            "zoom"
        ]
    );
}

#[test]
fn slack_is_made_of_its_workspace_alone() {
    let filled = made("slack", &[("workspace", " Northwind-Dental ")]);
    let connection = &filled.connection;
    assert_eq!(connection.id, "https://slack.com");
    let addresses: Vec<_> = connection
        .addresses
        .iter()
        .map(|one| &*one.address)
        .collect();
    assert_eq!(addresses, ["https://Northwind-Dental.slack.com/sso/saml"]);
    let within = connection.naming.within.as_deref();
    assert_eq!(within, Some("Northwind-Dental.slack.com"));
    let meant_for = connection.naming.meant_for.as_deref();
    assert_eq!(meant_for, Some("https://slack.com"));
    let attributes = connection.attributes.iter();
    let attributes: Vec<_> = attributes.map(|one| one.shown()).collect();
    assert_eq!(
        attributes,
        [
            "User.Email=address",
            "first_name=given_name",
            "last_name=family_name"
        ]
    );
    assert_eq!(
        filled.launch_address.as_deref(),
        Some("https://Northwind-Dental.slack.com")
    );
}

#[test]
fn what_the_app_shows_is_taken_as_it_stands() {
    // Notion's id is the usual one unless another is given.
    let acs = ("acs_address", "https://api.example.com/sso/acs/one?x=1");
    let filled = made("notion", &[acs]);
    assert_eq!(filled.connection.id, "https://notion.com/sso/saml");
    assert_eq!(filled.connection.addresses[0].address, acs.1);
    let other = ("entity_id", "https://www.notion.com/sso/saml");
    assert_eq!(made("notion", &[acs, other]).connection.id, other.1);
    // AWS gives several, and an id that is no address.
    let filled = made(
        "aws-iam-identity-center",
        &[
            ("entity_id", "urn:example:aws"),
            (
                "acs_addresses",
                " https://one.example.com/acs\n https://two.example.com/acs ",
            ),
        ],
    );
    assert_eq!(filled.connection.id, "urn:example:aws");
    let addresses = filled.connection.addresses.iter();
    let addresses: Vec<_> = addresses.map(|one| &*one.address).collect();
    assert_eq!(
        addresses,
        ["https://one.example.com/acs", "https://two.example.com/acs"]
    );
}

#[test]
fn the_certificate_is_given_as_the_app_takes_it() {
    let zoom = template("zoom");
    let filled = zoom.saml_app(&saml_examples(zoom), any).unwrap();
    let value = |told: &Told<'_>, field: &str| {
        let one = told.settings.iter().find(|one| one.field == field);
        one.unwrap().value.clone()
    };
    let told = filled.told(&OWN_SAML);
    let field = "Identity Provider Certificate";
    assert_eq!(value(&told, field).as_deref(), Some("AAAABBBB"));
    // While there is no key, there is nothing to put there, and the rest is said all the same.
    let told = filled.told(&OwnSaml {
        certificate: None,
        ..OWN_SAML
    });
    assert_eq!(value(&told, field), None);
    assert_eq!(
        value(&told, "Sign-in page URL").as_deref(),
        Some(OWN_SAML.sign_in_address)
    );
}

/// A blank that stands in an address decides where people's sign-ins are sent.
#[test]
fn what_would_send_a_sign_in_elsewhere_is_refused() {
    let long = "a".repeat(64);
    for value in [
        "",
        "evil.example.net/",
        "evil.example.net#",
        "evil.example.net?",
        "evil.example.net\\",
        "a.b",
        "a/b",
        "a@b",
        "a:1",
        "a#b",
        "a%2eb",
        "a b",
        "-a",
        "a-",
        // Cyrillic letters that only look like the Latin ones.
        "\u{430}cme",
        "n\u{43e}rthwind",
        "xn--a.b",
        // A label that no name in a host begins so: the finished address is not one.
        "xn--a",
        "a.enterprise.b",
        "a.b.enterprise",
        ".enterprise",
        "enterprise.a",
        "a.Enterprise",
        &long,
    ] {
        assert_eq!(
            refused_of_saml("slack", "workspace", value),
            ["workspace"],
            "{value}"
        );
        assert_eq!(
            refused_of_saml("zoom", "vanity", value),
            ["vanity"],
            "{value}"
        );
    }
    for value in ["a/b", "..", ".", "a?b", "a#b", "a.b", "a%2fb", "a@b", "a b"] {
        assert_eq!(
            refused_of_saml("github", "organization", value),
            ["organization"],
            "{value}"
        );
    }
    for value in [
        "http://app.example.com/acs",
        "https://app.example.com/acs#x",
        "https://someone@app.example.com/acs",
        "https://app.example.com/*",
        "app.example.com/acs",
    ] {
        assert_eq!(
            refused_of_saml("figma", "acs_address", value),
            ["acs_address"],
            "{value}"
        );
        let several = format!("https://app.example.com/acs {value}");
        assert_eq!(
            refused_of_saml("aws-iam-identity-center", "acs_addresses", &several),
            ["acs_addresses"],
            "{value}"
        );
    }
    for between in [",", ", ", ";"] {
        let two = ["https://app.example.com/acs", "https://two.example.com/acs"].join(between);
        assert_eq!(
            refused_of_saml("aws-iam-identity-center", "acs_addresses", &two),
            ["acs_addresses"],
            "{two}"
        );
    }
    let many = "https://app.example.com/acs ".repeat(values::MOST_ADDRESSES + 1);
    assert_eq!(
        refused_of_saml("aws-iam-identity-center", "acs_addresses", &many),
        ["acs_addresses"]
    );
    assert_eq!(refused_of_saml("figma", "entity_id", "a b"), ["entity_id"]);
    assert_eq!(refused_of_saml("figma", "other", "x"), ["other"]);
}

/// Each pattern lets this through, and only the reading of the finished address refuses it.
#[test]
fn a_name_that_no_host_has_is_refused_when_the_address_is_made() {
    assert_eq!(
        refused_of_saml("slack", "workspace", "xn--a"),
        ["workspace"]
    );
    assert_eq!(
        refused("cloudflare-dashboard", &[("team_name", "xn--a")]),
        ["team_name"]
    );
}

#[test]
fn slack_takes_the_address_of_an_enterprise_organization() {
    let filled = made("slack", &[("workspace", "northwind-dental.enterprise")]);
    let address = "https://northwind-dental.enterprise.slack.com/sso/saml";
    assert_eq!(filled.connection.addresses[0].address, address);
    assert_eq!(
        filled.launch_address.as_deref(),
        Some("https://northwind-dental.enterprise.slack.com")
    );
}

#[test]
fn what_no_app_is_saved_with_is_told_at_the_blank_that_it_comes_from() {
    let at = |name: &str, field: &'static str| {
        let template = template(name);
        let refuses = |_: &SamlConnection| {
            let detail = "Not so.".to_owned();
            Err(SamlUnfit { field, detail })
        };
        match template.saml_app(&saml_examples(template), refuses) {
            Err(NotMade::Blanks(faults)) => faults.into_iter().map(|one| one.blank).collect(),
            Err(NotMade::Cannot(why)) => vec![why],
            Ok(_) => Vec::new(),
        }
    };
    let aws = "aws-iam-identity-center";
    assert_eq!(at(aws, "addresses"), ["acs_addresses"]);
    assert_eq!(at(aws, "id"), ["entity_id"]);
    assert_eq!(at("slack", "naming"), ["workspace"]);
    assert_eq!(at("slack", "attributes"), ["Not so."]);
}

/// The finished address is read again, so that a template whose pattern lets too much through sends nobody
/// elsewhere all the same.
#[test]
fn the_finished_address_is_read_again() {
    let astray_with =
        |text: &str, value: &str| astray(text, |_| Some(value.to_owned())).map(str::to_owned);
    let in_host = "https://{team}.example.com/sso";
    let in_path = "https://example.com/orgs/{team}/sso";
    assert_eq!(astray_with(in_host, "northwind"), None);
    assert_eq!(astray_with(in_host, "Northwind"), None);
    assert_eq!(astray_with(in_path, "northwind"), None);
    assert_eq!(astray_with("https://{team}", "northwind.example.com"), None);
    for value in [
        "evil.example.net/",
        "evil.example.net#",
        "evil.example.net?",
        "evil.example.net\\",
        "evil.example.net/x?y=",
        "a@evil.example.net",
        "evil.example.net:444/",
        "a%2eexample%2enet",
        "a b",
        "\u{430}cme",
        "[::1]/",
    ] {
        let of = astray_with(in_host, value);
        assert_eq!(of.as_deref(), Some("team"), "{value}");
    }
    for value in [
        "..", ".", "a/b", "../..", "a?b", "a#b", "a\\b", "%2e%2e", "a b",
    ] {
        let of = astray_with(in_path, value);
        assert_eq!(of.as_deref(), Some("team"), "{value}");
    }
    // What begins with a blank of its own is read where the blank is.
    assert_eq!(astray_with("{app_url}/saml", "anything"), None);
    assert_eq!(astray_with("https://example.com/sso", "anything"), None);
}

#[test]
fn microsoft_365_is_not_offered_and_says_why() {
    let microsoft = template("microsoft-365");
    let Err(why) = microsoft.connect() else {
        panic!("it is offered")
    };
    assert!(why.contains("SHA-1") && why.contains("SHA-256"), "{why}");
    let filled = microsoft.saml_app(&given(&[("domain", "example.com")]), any);
    assert!(matches!(filled, Err(NotMade::Cannot(said)) if said == why));
    assert_eq!(microsoft.opened_unchecked(), None);
}

/// A template of a login server says nothing of groups, roles or checks, whatever a file says.
#[test]
fn a_file_cannot_have_an_app_told_groups_or_roles() {
    for source in ["groups", "roles", "password"] {
        let file = format!(
            r#"{{"type": "saml", "hallkeep": "ready", "where": {{"text": "x"}}, "settings": [],
                "add": {{"id": "x", "attributes": [{{"name": "a", "from": "{source}"}}]}}}}"#
        );
        assert!(serde_json::from_str::<Saml>(&file).is_err(), "{source}");
    }
}

/// What gives an account to whoever has its address next is read before any setting is.
#[test]
fn gitlab_says_before_any_setting_that_joining_by_address_is_left_out() {
    let first = template("gitlab").first().join(" ");
    let out = "Leave omniauth_auto_link_user out unless people move over";
    assert!(first.starts_with(out), "{first}");
}
