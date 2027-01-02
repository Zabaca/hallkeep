//! What `templates/` says of well-known apps, and the app that one of them makes of what was filled in.
//!
//! [`Template::app`] is the one place where that happens: the API asks it for the command, the agents'
//! tools and the console, and a file of settings asks it too. What it makes is then held to what any new
//! app is held to. A file of `templates/` is data: nothing in it is run.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::LazyLock;

use hallkeep_core::OidcAddresses;
use serde::Deserialize;
use url::{Position, Url};

use crate::names::nearest;
use crate::values;

mod saml;

pub use saml::{FilledSaml, OwnSaml, Saml};

const FILES: &[&str] = &[
    include_str!("../../../templates/apps/1password.json"),
    include_str!("../../../templates/apps/any-oidc.json"),
    include_str!("../../../templates/apps/any-saml.json"),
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

/// The blank for the address at which people open the app. It may be given without `https://`, and it
/// is where the page with a person's apps leads.
const APP_ADDRESS: &str = "app_url";

#[derive(Debug, Deserialize)]
pub struct Template {
    pub name: String,
    pub title: String,
    pub plan: Plan,
    blanks: Vec<Blank>,
    connections: Vec<Connection>,
    #[serde(default)]
    pub notes: Vec<Note>,
    pub checked: Checked,
}

#[derive(Debug, Deserialize)]
pub struct Plan {
    /// `free`, `paid` or `unknown`.
    pub single_sign_on: String,
    pub needs: Option<String>,
}

/// What the admin fills in.
#[derive(Debug, Deserialize)]
pub struct Blank {
    pub name: String,
    pub title: String,
    pub find: String,
    pub example: String,
    /// What it is when nothing is given.
    pub usual: Option<String>,
    /// Whether it takes several addresses.
    #[serde(default)]
    pub several: bool,
    pattern: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Note {
    pub text: String,
}

#[derive(Debug, Deserialize)]
pub struct Checked {
    /// `read` or `tried`.
    pub kind: String,
    pub version: Option<String>,
}

/// A front check has other fields, and nothing here asks for them yet.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Connection {
    Oidc(Box<Oidc>),
    Saml(Box<Saml>),
    FrontCheck,
}

#[derive(Debug, Deserialize)]
pub struct Oidc {
    hallkeep: String,
    why: Option<String>,
    /// What has to be so before somebody begins, beside what the app costs.
    #[serde(default)]
    first: Vec<String>,
    add: Add,
    #[serde(rename = "where")]
    place: Place,
    pub settings: Vec<Setting>,
    reads: Vec<Claim>,
    /// How somebody gets a role there.
    roles: Option<String>,
    /// What has to change in the app beside its settings when it moves here with the ids of its people kept.
    moving: Option<String>,
}

/// What Hallkeep is told of the app: the fields of "oidc" when the API adds one.
#[derive(Clone, Debug, Deserialize)]
pub struct Add {
    pub redirect_addresses: Vec<String>,
    pub logout_addresses: Option<Vec<String>>,
    pub public: bool,
    pub pkce_required: bool,
    pub groups_in_id_token: Option<bool>,
    pub profile_in_id_token: Option<bool>,
    pub offline_access: Option<bool>,
    pub tell_sign_out_address: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Place {
    text: String,
    address: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Setting {
    pub field: String,
    pub value: String,
    #[serde(default)]
    pub optional: bool,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Claim {
    claim: String,
    required: bool,
}

/// Something that is wrong with what was filled in.
#[derive(Debug, PartialEq, Eq)]
pub struct Fault {
    pub blank: String,
    pub detail: String,
    pub fix: String,
}

/// Why a template made no app.
#[derive(Debug, PartialEq, Eq)]
pub enum NotMade {
    /// Hallkeep cannot connect this app yet, and why.
    Cannot(String),
    Blanks(Vec<Fault>),
}

/// The app that a template makes of what was filled in.
#[derive(Debug)]
pub struct Filled<'a> {
    pub template: &'a Template,
    oidc: &'a Oidc,
    blanks: BTreeMap<&'a str, String>,
    pub add: Add,
    pub launch_address: Option<String>,
    pub needs_full_name: bool,
}

/// Hallkeep's own values for one app, which stand in its settings.
pub struct Own<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    /// Only when it was just made. Nobody can be shown it later.
    pub client_secret: Option<&'a str>,
}

/// What to put where in the app.
#[derive(PartialEq, Eq)]
pub struct Told<'a> {
    pub place: String,
    pub place_address: Option<String>,
    pub settings: Vec<Enter<'a>>,
}

#[derive(PartialEq, Eq)]
pub struct Enter<'a> {
    /// As the app calls it.
    pub field: &'a str,
    /// Not there when it holds the secret and the secret is not known any more.
    pub value: Option<String>,
    /// Whether the value holds the secret.
    pub secret: bool,
    pub optional: bool,
    pub note: Option<&'a str>,
}

/// A value can hold the secret, so none is shown.
impl fmt::Debug for Told<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = out.debug_struct("Told");
        shown
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Enter<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = out.debug_struct("Enter");
        shown.field("field", &self.field).finish_non_exhaustive()
    }
}

static ALL: LazyLock<Vec<Template>> = LazyLock::new(|| {
    let all = FILES.iter();
    // A test reads each, so none is left out.
    let mut all: Vec<Template> = all
        .filter_map(|file| serde_json::from_str(file).ok())
        .collect();
    all.sort_by_key(|one| one.title.to_lowercase());
    all
});

/// What to do about a template by which its app cannot be connected.
pub const NOT_BY_IT: &str = "There is nothing to correct here. Until a later version of Hallkeep can, people go on signing in to it as they do now. Leave \"template\" out only if the app can be connected in another way than this.";

/// Every template, by its title.
pub fn all() -> &'static [Template] {
    &ALL
}

/// The one with this short name, or that people call this.
pub fn find(called: &str) -> Option<&'static Template> {
    let exact = all().iter().find(|one| one.name == called);
    exact.or_else(|| all().iter().find(|one| one.is(called)))
}

/// What to do about a name that no template has: which one was probably meant, and then `listed`, which says
/// where they all are.
pub fn meant_by(called: &str, listed: &str) -> String {
    let known: Vec<_> = all().iter().map(|one| &*one.name).collect();
    match nearest(called, &known) {
        Some(meant) => format!("You probably meant \"{meant}\". {listed}"),
        None => listed.to_owned(),
    }
}

/// The letters and digits alone, so that no capital, space or hyphen makes another name.
fn letters(name: &str) -> String {
    let letters = name.chars().filter(|one| one.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// A part of a text: as it stands, or a name that was in braces there.
enum Piece<'a> {
    Text(&'a str),
    Name(&'a str),
}

/// The text cut at each `{name}`. Braces round anything else, such as those of a value in JSON, are
/// text like any other.
fn pieces(text: &str) -> impl Iterator<Item = Piece<'_>> {
    let is_name = |name: &str| {
        let fits = |one: u8| one.is_ascii_lowercase() || one.is_ascii_digit() || one == b'_';
        !name.is_empty() && name.bytes().all(fits)
    };
    let mut parts = text.split('{');
    let first = parts.next().unwrap_or_default();
    let rest = parts.flat_map(move |part| match part.split_once('}') {
        Some((name, rest)) if is_name(name) => [Piece::Name(name), Piece::Text(rest)],
        _ => [Piece::Text("{"), Piece::Text(part)],
    });
    std::iter::once(Piece::Text(first)).chain(rest)
}

/// The names in braces in `text`.
fn names(text: &str) -> impl Iterator<Item = &str> {
    pieces(text).filter_map(|piece| match piece {
        Piece::Name(name) => Some(name),
        Piece::Text(_) => None,
    })
}

/// `text` with each `{name}` replaced by what `value` says of it. None when it says nothing of one.
fn put(text: &str, value: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut made = String::new();
    for piece in pieces(text) {
        match piece {
            Piece::Text(text) => made.push_str(text),
            Piece::Name(name) => made.push_str(&value(name)?),
        }
    }
    Some(made)
}

impl Blank {
    fn missing(&self) -> Fault {
        Fault {
            blank: self.name.clone(),
            detail: format!("{} is not given.", self.title),
            fix: format!("{} Such as {}.", self.find, self.example),
        }
    }

    fn wrong(&self, detail: impl Into<String>) -> Fault {
        Fault {
            blank: self.name.clone(),
            detail: detail.into(),
            fix: format!("{} Such as {}.", self.find, self.example),
        }
    }

    /// What was sent, as it goes into the app and its settings. Several addresses are one space apart.
    fn value(&self, sent: &str, public: bool) -> Result<String, Fault> {
        let sent = sent.trim();
        let usual = self.usual.as_deref().filter(|_| sent.is_empty());
        let sent = usual.unwrap_or(sent);
        if sent.is_empty() {
            return Err(self.missing());
        }
        if !self.several {
            return self.one(sent, public);
        }
        // An address may have a comma in it, so two with one between them would be taken as one.
        if sent.contains([',', ';']) {
            return Err(self.wrong(
                "There is a comma or a semicolon in this. Put a space or a new line between two addresses.",
            ));
        }
        if sent.split_whitespace().count() > values::MOST_ADDRESSES {
            let most = values::MOST_ADDRESSES;
            return Err(self.wrong(format!("These are more than {most} addresses.")));
        }
        let each = sent.split_whitespace().map(|one| self.one(one, public));
        Ok(each.collect::<Result<Vec<_>, _>>()?.join(" "))
    }

    fn one(&self, sent: &str, public: bool) -> Result<String, Fault> {
        if let Some(pattern) = &self.pattern {
            // One that does not compile lets nothing through, and a test compiles each.
            let fits = regex_lite::Regex::new(pattern).is_ok_and(|one| one.is_match(sent));
            return if fits {
                Ok(sent.to_owned())
            } else {
                let title = &self.title;
                Err(self.wrong(format!(
                    "This does not look like what \"{title}\" asks for."
                )))
            };
        }
        // Copied from the app, it is taken letter for letter: it is compared so.
        if self.name != APP_ADDRESS {
            let read = values::redirect_address(sent, public);
            return read.map_err(|why| self.wrong(why.detail));
        }
        // With "https://" put before it, a half-written one would be an app at the host "https".
        let host = sent.split(['/', ':']).next().unwrap_or_default();
        let half = ["http", "https"]
            .iter()
            .any(|one| host.eq_ignore_ascii_case(one));
        let whole = match sent.contains("://") {
            true => sent.trim_end_matches('/').to_owned(),
            false if half || sent.contains(":/") || sent.contains("//") => {
                return Err(self.wrong(
                    "This is not a whole address. Write it as https://, then the address.",
                ));
            }
            false => format!("https://{}", sent.trim_end_matches('/')),
        };
        // They stand in the app's settings, which are often a file that such a character would break.
        if whole.contains(['"', '\'', '`', '<', '>', '{', '}', '|', '^', '\\']) {
            return Err(self.wrong("There is a character in this that no address of an app has."));
        }
        if whole.contains(['?', '#']) {
            return Err(self.wrong(
                "There is a ? or a # in this, and what the app's own paths are added to has neither.",
            ));
        }
        values::web_address(&whole).map_err(|why| self.wrong(why.detail))
    }
}

impl Template {
    pub fn oidc(&self) -> Option<&Oidc> {
        self.connections.iter().find_map(|one| match one {
            Connection::Oidc(oidc) => Some(&**oidc),
            Connection::Saml(_) | Connection::FrontCheck => None,
        })
    }

    pub fn saml(&self) -> Option<&Saml> {
        self.connections.iter().find_map(|one| match one {
            Connection::Saml(saml) => Some(&**saml),
            Connection::Oidc(_) | Connection::FrontCheck => None,
        })
    }

    /// The way it is connected with OpenID Connect, or why there is none.
    pub fn connect(&self) -> Result<&Oidc, String> {
        match self.oidc() {
            Some(oidc) => oidc.cannot().map_or(Ok(oidc), |why| Err(why.to_owned())),
            None => {
                Err(self.saml().and_then(Saml::cannot).map_or_else(
                    || format!(
                        "{} signs people in by SAML: it is added with \"hallkeep app add --template {}\", or named as \"template\" in a file of settings.",
                        self.title, self.name
                    ),
                    str::to_owned,
                ))
            }
        }
    }

    /// Whether it is connected with SAML: that way is ready, and none with OpenID Connect is.
    pub fn is_by_saml(&self) -> bool {
        self.connect().is_err() && self.saml().is_some_and(|one| one.cannot().is_none())
    }

    /// Why Hallkeep cannot connect it, by one way or the other. None when it can.
    pub fn cannot(&self) -> Option<String> {
        self.connect().err().filter(|_| !self.is_by_saml())
    }

    /// What somebody reads before the first setting: what it costs in the app, and what else has to be so
    /// there.
    pub fn first(&self) -> Vec<String> {
        let needs = self.plan.needs.as_deref();
        let costs = match &*self.plan.single_sign_on {
            "paid" => needs.map(|needs| format!("Single sign-on there is paid for: {needs}")),
            "free" => None,
            _ => needs.map(str::to_owned),
        };
        let so = match (self.connect(), self.saml()) {
            (Ok(oidc), _) => oidc.first.clone(),
            (Err(_), Some(saml)) if self.is_by_saml() => saml.first.clone(),
            _ => Vec::new(),
        };
        costs.into_iter().chain(so).collect()
    }

    /// Whether it stands for one product, and not for any app of a kind.
    pub fn is_of_a_product(&self) -> bool {
        !self.name.starts_with("any-")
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

    /// What Hallkeep is told of an app of it, with the blanks still in their places. None when it
    /// cannot be connected.
    pub fn fills(&self) -> Option<&Add> {
        self.connect().ok().map(|oidc| &oidc.add)
    }

    /// What to put where in the app before it is known which one it is, where it is connected by OpenID
    /// Connect: what waits for that stands with its name in braces, as in the file of the template.
    pub fn told_of_any(&self) -> Option<Told<'_>> {
        let oidc = self.connect().ok()?;
        Some(oidc.told(|name| Some(format!("{{{name}}}"))))
    }

    /// The blanks that connecting it by OpenID Connect takes. Others are for other ways.
    pub fn asks(&self) -> Vec<&Blank> {
        let Some(oidc) = self.oidc() else {
            return Vec::new();
        };
        let add = &oidc.add;
        let lists = add.redirect_addresses.iter();
        let lists = lists.chain(add.logout_addresses.iter().flatten());
        let texts = lists
            .chain(&add.tell_sign_out_address)
            .chain(oidc.settings.iter().map(|one| &one.value))
            .chain(&oidc.place.address);
        let used: BTreeSet<&str> = texts.flat_map(|text| names(text)).collect();
        let blanks = self.blanks.iter();
        blanks.filter(|one| used.contains(&*one.name)).collect()
    }

    /// The app that this template makes of what was filled in, by the names of its blanks.
    pub fn app(&self, given: &BTreeMap<String, String>) -> Result<Filled<'_>, NotMade> {
        let oidc = self.connect().map_err(NotMade::Cannot)?;
        let blanks = self.filled(&self.asks(), given, oidc.add.public)?;
        let lists = oidc.add.redirect_addresses.iter();
        let lists = lists.chain(oidc.add.logout_addresses.iter().flatten());
        leads_astray(self, lists.chain(&oidc.add.tell_sign_out_address), &blanks)?;
        let fill = |text: &str| put(text, |name| blanks.get(name).cloned()).unwrap_or_default();
        let each = |list: &[String]| list.iter().map(|one| fill(one)).collect::<Vec<_>>();
        let add = Add {
            redirect_addresses: each(&oidc.add.redirect_addresses),
            logout_addresses: oidc.add.logout_addresses.as_deref().map(each),
            tell_sign_out_address: oidc.add.tell_sign_out_address.as_deref().map(fill),
            ..oidc.add.clone()
        };
        let needs_full_name = oidc
            .reads
            .iter()
            .any(|one| one.required && matches!(&*one.claim, "given_name" | "family_name"));
        Ok(Filled {
            template: self,
            oidc,
            launch_address: blanks.get(APP_ADDRESS).cloned(),
            blanks,
            add,
            needs_full_name,
        })
    }
}

impl Template {
    /// What was given for the blanks in `asks`, as it goes into the app.
    fn filled<'a>(
        &'a self,
        asks: &[&'a Blank],
        given: &BTreeMap<String, String>,
        public: bool,
    ) -> Result<BTreeMap<&'a str, String>, NotMade> {
        let mut faults = Vec::new();
        for name in given.keys() {
            if !self.blanks.iter().any(|one| one.name == *name) {
                let asks: Vec<_> = asks.iter().map(|one| &*one.name).collect();
                faults.push(Fault {
                    blank: name.chars().take(100).collect(),
                    detail: format!("{} asks for nothing of this name.", self.title),
                    fix: format!("It asks for: {}.", asks.join(", ")),
                });
            }
        }
        let mut blanks = BTreeMap::new();
        for blank in asks {
            let sent = given.get(&blank.name).map_or("", String::as_str);
            match blank.value(sent, public) {
                Ok(value) => {
                    blanks.insert(&*blank.name, value);
                }
                Err(fault) => faults.push(fault),
            }
        }
        match faults.is_empty() {
            true => Ok(blanks),
            false => Err(NotMade::Blanks(faults)),
        }
    }
}

/// The blank by which an address would lead elsewhere than the template says, once it is filled in. Of an
/// address that the template begins, the finished one is read as a browser reads it: its host is the one that
/// stands in the template with what was given in it, and each thing given in its path is one step of it and no
/// more. An address that is all one blank's is as that blank was read.
fn astray(text: &str, value: impl Fn(&str) -> Option<String>) -> Option<&str> {
    let rest = text.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let first = names(text).next()?;
    let is_a_step =
        |step: String| !matches!(&*step, "." | "..") && !step.contains(['/', '\\', '?', '#', '%']);
    if let Some(name) = names(path).find(|name| !value(name).is_some_and(is_a_step)) {
        return Some(name);
    }
    let holds = put(host, &value)
        .zip(put(path, &value))
        .is_some_and(|(host, path)| {
            let path = if path.is_empty() { "/" } else { &path };
            Url::parse(&format!("https://{host}{path}")).is_ok_and(|url| {
                url[Position::BeforeHost..Position::BeforePath] == host.to_ascii_lowercase()
                    && url[Position::BeforePath..] == *path
            })
        });
    (!holds).then(|| names(host).next().unwrap_or(first))
}

/// Refuses what was given when one of these addresses of the template would lead elsewhere with it.
fn leads_astray<'a>(
    template: &Template,
    texts: impl Iterator<Item = &'a String>,
    blanks: &BTreeMap<&str, String>,
) -> Result<(), NotMade> {
    for text in texts {
        let Some(name) = astray(text, |name| blanks.get(name).cloned()) else {
            continue;
        };
        let blank = template.blanks.iter().find(|one| one.name == name);
        let fault = blank.map(|one| {
            one.wrong("With this, the address would lead elsewhere than where the template says.")
        });
        return Err(NotMade::Blanks(fault.into_iter().collect()));
    }
    Ok(())
}

impl Oidc {
    /// Where in the app its settings for signing in are.
    pub fn place(&self) -> &str {
        &self.place.text
    }

    /// Its settings, each with what `value` says of the names in it.
    fn told(&self, value: impl Fn(&str) -> Option<String>) -> Told<'_> {
        let settings = self.settings.iter().map(|one| Enter {
            field: &one.field,
            value: put(&one.value, &value),
            secret: one.value.contains("{client_secret}"),
            optional: one.optional,
            note: one.note.as_deref(),
        });
        let address = self.place.address.as_deref();
        Told {
            place: self.place.text.clone(),
            place_address: address.and_then(|address| put(address, &value)),
            settings: settings.collect(),
        }
    }

    /// Why the app cannot be connected to Hallkeep as it is.
    pub fn cannot(&self) -> Option<&str> {
        let ready = self.hallkeep == "ready";
        (!ready).then(|| self.why.as_deref().unwrap_or_default())
    }

    /// How somebody gets rights there by the groups that it is told, if it reads any.
    pub fn rights_by_groups(&self) -> Option<&str> {
        let reads = self.reads.iter().any(|one| one.claim == "groups");
        let roles = self.roles.as_deref();
        roles.filter(|roles| reads || roles.contains("groups"))
    }

    /// What it needs beside its settings when it moves here from another login server.
    pub fn moving(&self) -> Option<&str> {
        self.moving.as_deref()
    }

    /// Whether the app does without PKCE, since it cannot use it.
    pub fn is_without_pkce(&self) -> bool {
        !self.add.pkce_required
    }
}

impl<'a> Filled<'a> {
    /// The settings of the app, filled in with what was given and with Hallkeep's own values.
    pub fn told(&self, own: &Own<'_>) -> Told<'a> {
        let addresses = OidcAddresses::of(own.issuer);
        let value = |name: &str| {
            let of_hallkeep = match name {
                "issuer" => own.issuer,
                "client_id" => own.client_id,
                "client_secret" => own.client_secret?,
                "discovery_address" => &addresses.discovery,
                "authorization_address" => &addresses.authorization,
                "token_address" => &addresses.token,
                "userinfo_address" => &addresses.userinfo,
                "keys_address" => &addresses.keys,
                "sign_out_address" => &addresses.sign_out,
                blank => return self.blanks.get(blank).cloned(),
            };
            Some(of_hallkeep.to_owned())
        };
        self.oidc.told(value)
    }
}

#[cfg(test)]
mod tests;
