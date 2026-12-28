//! What `templates/` says of well-known apps, as far as a command needs it: where in the app the values
//! stand that Hallkeep gives it.

use serde::Deserialize;

/// Those for one product each. The two general ones say nothing of where something stands.
const FILES: &[&str] = &[
    include_str!("../../../templates/apps/1password.json"),
    include_str!("../../../templates/apps/atlassian.json"),
    include_str!("../../../templates/apps/aws-iam-identity-center.json"),
    include_str!("../../../templates/apps/cloudflare-dashboard.json"),
    include_str!("../../../templates/apps/figma.json"),
    include_str!("../../../templates/apps/forgejo.json"),
    include_str!("../../../templates/apps/gitea.json"),
    include_str!("../../../templates/apps/github.json"),
    include_str!("../../../templates/apps/gitlab.json"),
    include_str!("../../../templates/apps/google-workspace.json"),
    include_str!("../../../templates/apps/grafana.json"),
    include_str!("../../../templates/apps/home-assistant.json"),
    include_str!("../../../templates/apps/hubspot.json"),
    include_str!("../../../templates/apps/immich.json"),
    include_str!("../../../templates/apps/jellyfin.json"),
    include_str!("../../../templates/apps/linear.json"),
    include_str!("../../../templates/apps/microsoft-365.json"),
    include_str!("../../../templates/apps/nextcloud.json"),
    include_str!("../../../templates/apps/notion.json"),
    include_str!("../../../templates/apps/paperless-ngx.json"),
    include_str!("../../../templates/apps/portainer.json"),
    include_str!("../../../templates/apps/proxmox-ve.json"),
    include_str!("../../../templates/apps/slack.json"),
    include_str!("../../../templates/apps/tailscale.json"),
    include_str!("../../../templates/apps/vaultwarden.json"),
    include_str!("../../../templates/apps/zoom.json"),
];

/// What people call some of them, where it is neither the file's name nor its title.
const ALSO_CALLED: &[(&str, &str)] = &[("paperless", "paperless-ngx"), ("proxmox", "proxmox-ve")];

#[derive(Debug, Deserialize)]
pub struct Template {
    pub name: String,
    pub title: String,
    connections: Vec<Connection>,
    checked: Checked,
}

#[derive(Debug, Deserialize)]
struct Checked {
    kind: String,
}

/// SAML and a front check have other fields, and nothing here asks for them.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Connection {
    Oidc(Oidc),
    Saml,
    FrontCheck,
}

#[derive(Debug, Deserialize)]
pub struct Oidc {
    hallkeep: String,
    why: Option<String>,
    #[serde(rename = "where")]
    place: Place,
    settings: Vec<Setting>,
}

#[derive(Debug, Deserialize)]
struct Place {
    text: String,
}

#[derive(Debug, Deserialize)]
struct Setting {
    field: String,
    value: String,
    #[serde(default)]
    optional: bool,
}

/// One of the three that an app has of its login server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// Its address. Some apps want it in pieces.
    Issuer,
    ClientId,
    Secret,
}

/// Hallkeep's own values, as a template writes them, and what `hallkeep app new-secret` calls them.
const VALUES: &[(&str, &str, Which)] = &[
    ("{issuer}", "Issuer", Which::Issuer),
    ("{discovery_address}", "Discovery address", Which::Issuer),
    (
        "{authorization_address}",
        "Authorization address",
        Which::Issuer,
    ),
    ("{token_address}", "Token address", Which::Issuer),
    ("{userinfo_address}", "Userinfo address", Which::Issuer),
    ("{keys_address}", "Keys address", Which::Issuer),
    ("{sign_out_address}", "Sign-out address", Which::Issuer),
    ("{client_id}", "Client ID", Which::ClientId),
    ("{client_secret}", "Client secret", Which::Secret),
];

/// A setting of the app, as the app calls it, that has one of Hallkeep's values in it.
#[derive(Debug, PartialEq, Eq)]
pub struct Stands<'a> {
    pub setting: &'a str,
    pub which: Which,
    /// What `hallkeep app new-secret` calls the value.
    pub value: &'static str,
    /// The app works without it. Where it is set, it has the old value.
    pub optional: bool,
}

impl Oidc {
    pub fn stands(&self) -> Vec<Stands<'_>> {
        let values = VALUES.iter().flat_map(|(written, value, which)| {
            let settings = self.settings.iter();
            let settings = settings.filter(move |setting| setting.value.contains(written));
            settings.map(move |setting| Stands {
                setting: &setting.field,
                which: *which,
                value,
                optional: setting.optional,
            })
        });
        values.collect()
    }

    /// Where in the app its settings for signing in are.
    pub fn place(&self) -> &str {
        &self.place.text
    }

    /// Why the app cannot be connected to Hallkeep as it is.
    pub fn cannot(&self) -> Option<&str> {
        let ready = self.hallkeep == "ready";
        (!ready).then(|| self.why.as_deref().unwrap_or_default())
    }
}

impl Template {
    pub fn oidc(&self) -> Option<&Oidc> {
        self.connections.iter().find_map(|one| match one {
            Connection::Oidc(oidc) => Some(oidc),
            Connection::Saml | Connection::FrontCheck => None,
        })
    }

    /// Whether somebody signed in to the app by what it says, and did not only read it.
    pub fn is_tried(&self) -> bool {
        self.checked.kind == "tried"
    }

    /// Whether it is about the app that somebody calls this. "Home Assistant" is home-assistant, and
    /// "Home" is not: a wrong one sends people to settings that are not there.
    pub fn is(&self, called: &str) -> bool {
        let called = letters(called);
        let mut names = vec![&*self.name, &*self.title];
        let also = ALSO_CALLED.iter().filter(|(_, name)| *name == self.name);
        names.extend(also.map(|(called, _)| *called));
        !called.is_empty() && names.into_iter().any(|name| letters(name) == called)
    }
}

/// The letters and digits alone, so that no capital, space or hyphen makes another name.
fn letters(name: &str) -> String {
    let letters = name.chars().filter(|one| one.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

pub fn all() -> Vec<Template> {
    let all = FILES.iter();
    // A test reads each, so none is left out.
    all.filter_map(|file| serde_json::from_str(file).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_file_is_here_and_is_read() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../templates/apps");
        let there: BTreeSet<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|file| file.unwrap().path())
            .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
            .filter(|name| !name.starts_with("any-"))
            .collect();
        for file in FILES {
            serde_json::from_str::<Template>(file).unwrap();
        }
        let here: BTreeSet<_> = all().into_iter().map(|one| one.name).collect();
        assert_eq!(here, there);
        for (_, name) in ALSO_CALLED {
            assert!(here.contains(*name), "{name}");
        }
    }

    #[test]
    fn each_app_says_where_the_three_stand() {
        let mut without = Vec::new();
        for template in all() {
            let Some(oidc) = template.oidc() else {
                continue;
            };
            assert!(!oidc.place().is_empty());
            let stands = oidc.stands();
            for which in [Which::Issuer, Which::ClientId, Which::Secret] {
                let mut of = stands.iter().filter(|one| one.which == which);
                if !of.any(|one| !one.optional) {
                    without.push((template.name.clone(), which));
                }
            }
        }
        // These two take none.
        let none = ["1password", "home-assistant"].map(|name| (name.to_owned(), Which::Secret));
        assert_eq!(without, none);
    }

    #[test]
    fn an_app_is_known_by_what_people_call_it() {
        let named = |called: &str| {
            let all = all().into_iter().filter(|one| one.is(called));
            all.map(|one| one.name).collect::<Vec<_>>()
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
        }
        for called in ["", " - ", "Home", "wiki", "Grafana Loki", "any-oidc"] {
            assert_eq!(named(called), [""; 0], "{called}");
        }
    }
}
