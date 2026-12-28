use std::collections::{BTreeMap, BTreeSet};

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
            regex_lite::Regex::new(pattern).unwrap();
        }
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
