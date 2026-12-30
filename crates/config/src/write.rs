//! Writes an organization as a file. What it writes, read again, asks for just what is there.

use std::collections::BTreeMap;
use std::fmt::Write;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::provisioning::{Connection, Ways};
use hallkeep_core::{
    AppConnection, AppThere, GrantThere, GroupId, Holder, LoginCalled, Look, MembershipId,
    OutsideKind, OutsideLoginSettings, Role, SamlConnection, SamlSaid, Setup, SignUpThere,
};

use crate::LONGEST;

/// Longer lists have a line for each.
const ON_ONE_LINE: usize = 3;

/// The whole organization. Every setting is there, so that whatever is changed elsewhere from then on
/// shows in the next plan. No secret is: those are kept as hashes, and nobody can read them back. One that
/// is longer than a plan takes says so in its first lines, and how to have it planned all the same.
pub fn write(setup: &Setup) -> String {
    let writer = Writer {
        setup,
        people: named(setup),
    };
    let mut file = writer.beginning();
    let begun = file.len();
    writer.organization(&mut file);
    writer.outside_logins(&mut file);
    writer.roles(&mut file);
    writer.groups(&mut file);
    writer.apps(&mut file);
    writer.opened_apps(&mut file);
    writer.names(&mut file);
    if file.len() > LONGEST {
        file.insert_str(begun, &too_long());
    }
    file
}

/// What stands in the beginning of a file that no plan takes.
fn too_long() -> String {
    format!(
        "#\n# It is longer than the {} MiB that a plan takes, so it cannot be planned as it is. Split it into several\n# files, each with groups, apps or [people] of its own, and plan each under its own name. The list of one group\n# can be too long by itself: leave out its \"members\", and whoever is in it stays.\n",
        LONGEST / 1024 / 1024
    )
}

/// What each person is called in a file: their address, or their id when that says who they are and the
/// address does not.
fn named(setup: &Setup) -> BTreeMap<MembershipId, String> {
    let mut times: BTreeMap<String, usize> = BTreeMap::new();
    for person in setup.people.values() {
        *times
            .entry(person.address.to_ascii_lowercase())
            .or_default() += 1;
    }
    let names = setup.people.iter().map(|(id, person)| {
        let once = times.get(&person.address.to_ascii_lowercase()) == Some(&1);
        let plain = |letter: char| letter.is_ascii_graphic();
        let good = once && person.address.contains('@') && person.address.chars().all(plain);
        let name = if good {
            person.address.clone()
        } else {
            id.to_string()
        };
        (*id, name)
    });
    names.collect()
}

/// Text in quotes. What cannot be seen is written as its number, so whoever reads the file sees that it
/// is there.
pub fn quoted(text: &str) -> String {
    let mut quoted = String::from("\"");
    for letter in text.chars() {
        match letter {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            ' ' => quoted.push(' '),
            letter if letter.is_control() || hallkeep_core::is_unseen(letter) => {
                let _ = write!(quoted, "\\U{:08X}", u32::from(letter));
            }
            letter => quoted.push(letter),
        }
    }
    quoted.push('"');
    quoted
}

/// The same for a comment, which has no such way.
fn seen(text: &str) -> String {
    let seen = text.chars().map(|letter| {
        let hidden = letter != ' ' && (letter.is_control() || hallkeep_core::is_unseen(letter));
        if hidden { '\u{fffd}' } else { letter }
    });
    seen.collect()
}

/// A list of what is written already.
pub fn list(items: &[String]) -> String {
    if items.len() <= ON_ONE_LINE {
        return format!("[{}]", items.join(", "));
    }
    let lines: String = items.iter().map(|item| format!("    {item},\n")).collect();
    format!("[\n{lines}]")
}

fn texts(items: &[String]) -> String {
    let items: Vec<_> = items.iter().map(|item| quoted(item)).collect();
    list(&items)
}

/// A certificate in PEM, as openssl writes it.
fn pem(der: &[u8]) -> String {
    let text = STANDARD.encode(der);
    let mut pem = String::from("-----BEGIN CERTIFICATE-----\n");
    for (number, letter) in text.chars().enumerate() {
        if number > 0 && number % 64 == 0 {
            pem.push('\n');
        }
        pem.push(letter);
    }
    pem.push_str("\n-----END CERTIFICATE-----\n");
    pem
}

/// All of them, each in lines of its own.
fn certificates<'a>(all: impl Iterator<Item = &'a Vec<u8>>) -> String {
    let all: String = all
        .map(|der| format!("\"\"\"\n{}\"\"\", ", pem(der)))
        .collect();
    format!("[{}]", all.trim_end_matches(", "))
}

fn line(file: &mut String, name: &str, value: impl std::fmt::Display) {
    let _ = writeln!(file, "{name} = {value}");
}

/// Who can sign up to an app, once anything of that was ever set.
fn sign_up(file: &mut String, app: &str, there: &SignUpThere) {
    if *there == SignUpThere::default() {
        return;
    }
    let _ = write!(file, "\n[apps.{app}.sign_up]\n");
    line(file, "open", there.is_on);
    line(
        file,
        "domains",
        texts(&there.rules.domains.iter().cloned().collect::<Vec<_>>()),
    );
    // Whoever waits is of no concern then, and saying both is refused.
    if there.rules.own {
        file.push_str("# Each who signs up makes an organization of their own. To turn that on, say \"keeps_apart\" too.\n");
        line(file, "own", true);
    } else {
        line(file, "waits", there.rules.waits);
    }
}

/// What is set of a look, under the heading `at`. A file holds no pictures, so a look of pictures alone
/// is not written.
fn look(file: &mut String, at: &str, look: &Look) {
    let parts = [
        ("colour", &look.colour),
        ("line", &look.line),
        ("help_address", &look.help_address),
        ("terms_address", &look.terms_address),
        ("privacy_address", &look.privacy_address),
    ];
    if parts.iter().all(|(_, part)| part.is_none()) {
        return;
    }
    let _ = write!(file, "\n[{at}]\n");
    for (name, part) in parts {
        if let Some(part) = part {
            line(file, name, quoted(part));
        }
    }
}

/// The name of a variable for something of this app.
pub fn variable(app: &str, what: &str) -> String {
    let name = app.to_ascii_uppercase().replace('-', "_");
    let first = if name.starts_with(|letter: char| letter.is_ascii_digit()) {
        "APP_"
    } else {
        ""
    };
    format!("{first}{name}_{what}")
}

/// How an app uses SAML. A word that people said of it is in a comment: it was said of what was there then.
fn by_saml(file: &mut String, saml: &SamlConnection, said: SamlSaid) {
    line(file, "id", quoted(&saml.id));
    let addresses = saml.addresses.iter().map(|one| {
        let number = one.number.map(|number| format!(", number = {number}"));
        let number = number.unwrap_or_default();
        format!("{{ address = {}{number} }}", quoted(&one.address))
    });
    line(file, "addresses", list(&addresses.collect::<Vec<_>>()));
    let all = saml.certificates.iter().map(|one| &one.der);
    line(file, "certificates", certificates(all));
    line(file, "checks_requests", saml.checks_requests);
    let naming = &saml.naming;
    let or_none = |text: &Option<String>| quoted(text.as_deref().unwrap_or_default());
    line(
        file,
        "naming",
        format_args!(
            "{{ format = {}, from = {}, within = {}, meant_for = {} }}",
            quoted(naming.format.as_str()),
            quoted(naming.from.as_str()),
            or_none(&naming.within),
            or_none(&naming.meant_for)
        ),
    );
    let attributes = saml.attributes.iter().map(|one| {
        let (name, from) = (quoted(&one.name), quoted(one.from.as_str()));
        format!("{{ name = {name}, from = {from} }}")
    });
    line(file, "attributes", list(&attributes.collect::<Vec<_>>()));
    line(file, "signed", quoted(saml.signed.as_str()));
    line(file, "answers_anyway", saml.answers_anyway);
    if said.another_account {
        file.push_str("# It was said to be another account than other apps with its id. Where a file makes the app, that has to be\n# said again: another_account = true\n");
    }
    if said.another_says_so {
        file.push_str("# Another app with its id was said to be another account than this one. What says so is at that app.\n");
    }
    if said.has_own_ids {
        file.push_str("# Some people have an id of their own at it, which no file has: \"hallkeep saml people\" lists them.\n");
    }
}

/// An outside login, with all that a file can say of it. No secret is: it cannot be read back.
fn outside_login(file: &mut String, called: &LoginCalled, login: &OutsideLoginSettings) {
    let heading = format!("outside_logins.{}", quoted(&called.text()));
    file.push('\n');
    if let LoginCalled::Id(_) = called {
        let title = seen(&login.title);
        let _ = writeln!(
            file,
            "# {title}, by its id since its title does not tell it apart"
        );
    }
    let _ = writeln!(file, "[{heading}]");
    let or_none = |text: Option<&String>| quoted(text.map_or("", String::as_str));
    line(file, "kind", quoted(login.kind.as_str()));
    if let Some(issuer) = login.kind.issuer() {
        line(file, "issuer", quoted(issuer));
    }
    if let Some(client_id) = &login.client_id {
        line(file, "client_id", quoted(client_id));
    }
    let only = login.only.as_ref();
    match &login.kind {
        OutsideKind::Google => {
            line(file, "only_domain", or_none(only.map(|only| &only.is)));
        }
        OutsideKind::OpenId { .. } => {
            let claim = or_none(only.map(|only| &only.claim));
            let is = or_none(only.map(|only| &only.is));
            let only = format_args!("{{ claim = {claim}, is = {is} }}");
            line(file, "only_with", only);
        }
        OutsideKind::GitHub | OutsideKind::Saml(_) => {}
    }
    line(file, "lets_in", quoted(login.lets_in.as_str()));
    line(file, "enabled", login.on);
    let Some(server) = login.kind.saml() else {
        file.push_str("# Its secret cannot be read back, and no file sets it: \"hallkeep outside-login set\" does.\n");
        return;
    };
    let _ = write!(file, "\n[{heading}.saml]\n");
    if let Some(sign_in) = &server.sign_in {
        line(file, "sign_in_address", quoted(sign_in));
    }
    let all = server.certificates.iter().map(|one| &one.der);
    line(file, "certificates", certificates(all));
    line(
        file,
        "address_attribute",
        or_none(server.address_in.as_ref()),
    );
    line(file, "name_attribute", or_none(server.name_in.as_ref()));
}

/// How the accounts in an app are looked after. The token that lets Hallkeep in there is nowhere to be read.
fn provisioned(file: &mut String, app: &str, is: &Connection) {
    // Each by its name, or one that is added is in no file.
    let Connection {
        address,
        ways,
        closing,
        puts_right,
    } = is;
    let Ways {
        external_ids,
        keeps_user_name,
        finds_by_external_id,
        finds_by_address,
        changes,
        closed_holds_address,
        groups,
        plain_json,
    } = ways;
    let _ = write!(file, "\n[apps.{app}.provisioning]\n");
    file.push_str("# No file connects an app, since that takes its token. Where it is not connected yet, apply this file without\n# this table, connect the app with the token, and then apply the file with it.\n");
    line(file, "address", quoted(address));
    line(file, "closing", quoted(closing.as_str()));
    line(file, "puts_right", puts_right);
    line(file, "external_ids", quoted(external_ids.as_str()));
    line(file, "keeps_user_name", keeps_user_name);
    line(file, "finds_by_external_id", finds_by_external_id);
    line(file, "finds_by_address", quoted(finds_by_address.as_str()));
    line(file, "changes", quoted(changes.as_str()));
    line(file, "closed_holds_address", closed_holds_address);
    line(file, "groups", groups);
    line(file, "plain_json", plain_json);
}

struct Writer<'a> {
    setup: &'a Setup,
    people: BTreeMap<MembershipId, String>,
}

impl Writer<'_> {
    fn beginning(&self) -> String {
        let mut beginning = String::from(
            "# Written by \"hallkeep export\". Change it, then see what that would do with \"hallkeep plan\".\n# What each setting is: \"hallkeep check --example\".\n# Not in it, since no file sets them: people and their invitations, agents and keys (also the one for\n# SAML), offers to other organizations, the mail server, the secrets of outside logins and who is\n# connected to them, and the tokens with which Hallkeep looks after accounts in apps. Of the people here\n# only their first and last names are in it.\n",
        );
        if self.setup.own_mail_server {
            beginning.push_str(
                "# This organization has a mail server of its own: \"hallkeep mail show\".\n",
            );
        }
        beginning
    }

    fn organization(&self, file: &mut String) {
        let settings = &self.setup.settings;
        file.push_str("\n[organization]\n");
        line(file, "name", quoted(&settings.organization.name));
        line(file, "title", quoted(&settings.organization.title));
        line(file, "audit_kept_days", settings.audit_kept_days);
        look(file, "organization.look", &self.setup.look);
        let rules = &self.setup.rules;
        if rules.fault().is_some() {
            file.push_str("\n# The sign-in rules that are stored cannot be read or met, so nobody gets in.\n# Give all of them here, in [rules].\n");
            return;
        }
        file.push_str("\n[rules]\n");
        let methods: Vec<_> = rules
            .methods
            .iter()
            .map(|way| way.as_str().to_owned())
            .collect();
        line(file, "methods", texts(&methods));
        if rules.take_only_outside() {
            file.push_str("# Some owners come in with a passkey as well. An owner sets this and names them, signed in, in the console.\n# No file does.\n");
        }
        line(file, "second_step", rules.second_step);
        line(file, "idle_minutes", rules.idle_minutes);
        line(file, "longest_hours", rules.longest_hours);
    }

    fn outside_logins(&self, file: &mut String) {
        let all = self.setup.outside_logins.values();
        let mut all: Vec<_> = all
            .map(|login| (self.setup.login_called(login), login))
            .collect();
        all.sort_by(|one, other| one.0.cmp(&other.0));
        for (called, login) in all {
            outside_login(file, &called, login);
        }
    }

    fn person(&self, id: MembershipId) -> String {
        let name = self.people.get(&id).cloned();
        name.unwrap_or_else(|| id.to_string())
    }

    fn listed(&self, people: impl Iterator<Item = MembershipId>) -> String {
        let mut names: Vec<_> = people.map(|id| self.person(id)).collect();
        names.sort();
        texts(&names)
    }

    /// The first and last names that are there, and of people who have neither nothing.
    fn names(&self, file: &mut String) {
        let people = self.setup.people.iter();
        let has = |part: &Option<String>| part.is_some();
        let mut named: Vec<_> = people
            .filter(|(_, person)| has(&person.given_name) || has(&person.family_name))
            .map(|(id, person)| (self.person(*id), person))
            .collect();
        named.sort_by(|one, other| one.0.cmp(&other.0));
        for (who, person) in named {
            let _ = write!(file, "\n[people.{}]\n", quoted(&who));
            let part = |part: &Option<String>| quoted(part.as_deref().unwrap_or_default());
            line(file, "given_name", part(&person.given_name));
            line(file, "family_name", part(&person.family_name));
        }
    }

    fn roles(&self, file: &mut String) {
        file.push_str("\n[roles]\n");
        for role in [Role::Owner, Role::Admin, Role::Helper, Role::Auditor] {
            let people = self.setup.people.iter();
            let have = people.filter(|(_, person)| person.roles.contains(&role));
            line(file, role.as_str(), self.listed(have.map(|(id, _)| *id)));
        }
    }

    fn groups(&self, file: &mut String) {
        let mut groups: Vec<_> = self.setup.groups.values().collect();
        groups.sort_by(|one, other| one.group.name.cmp(&other.group.name));
        for there in groups {
            let group = &there.group;
            let _ = write!(file, "\n[groups.{}]\n", group.name);
            line(file, "title", quoted(&group.title));
            let external_id = group.external_id.as_deref().unwrap_or_default();
            line(file, "external_id", quoted(external_id));
            line(file, "members", self.listed(there.members.iter().copied()));
        }
    }

    fn group_name(&self, id: GroupId) -> &str {
        let there = self.setup.groups.get(&id);
        there.map_or("", |there| there.group.name.as_str())
    }

    fn access(&self, file: &mut String, there: &AppThere) {
        let written = |grant: &GrantThere| {
            // Groups first, and then people.
            let (kind, to) = match grant.to {
                Holder::Group(id) => (0, self.group_name(id).to_owned()),
                Holder::Person(id) => (1, self.person(id)),
            };
            let role = grant.role.and_then(|role| there.roles.get(&role));
            let role = role.map(|role| role.name.clone());
            let text = match &role {
                Some(role) => format!("{{ to = {}, role = {} }}", quoted(&to), quoted(role)),
                None => quoted(&to),
            };
            (kind, to, role, text)
        };
        let mut all: Vec<_> = there.grants.values().map(written).collect();
        all.sort();
        let all: Vec<_> = all.into_iter().map(|(.., text)| text).collect();
        line(file, "access", list(&all));
    }

    fn apps(&self, file: &mut String) {
        let own = self.setup.apps.values();
        let own = own.filter_map(|there| Some((there, there.own.as_ref()?)));
        let mut own: Vec<_> = own.collect();
        own.sort_by(|one, other| one.0.row.name.name.cmp(&other.0.row.name.name));
        for (there, own) in own {
            let app = &own.app;
            let _ = write!(file, "\n[apps.{}]\n", app.name);
            // As words for whoever reads it, and not as the key: a file that names a template needs its blanks, which
            // are not kept, and lets it fill in what is left out. Every setting is written here.
            if let Some(template) = &app.template {
                let template = quoted(template);
                let _ = writeln!(file, "# Made from the template {template}.");
            }
            line(file, "title", quoted(&app.title));
            line(file, "enabled", app.enabled);
            let or_none = |address: &Option<String>| quoted(address.as_deref().unwrap_or_default());
            line(file, "launch_address", or_none(&app.launch_address));
            line(file, "needs_full_name", app.needs_full_name);
            match &app.connection {
                AppConnection::Oidc(oidc) => {
                    line(file, "public", oidc.public);
                    line(file, "redirect_addresses", texts(&oidc.redirect_addresses));
                    line(file, "logout_addresses", texts(&oidc.logout_addresses));
                    line(file, "pkce_required", oidc.pkce_required);
                    line(file, "groups_in_id_token", oidc.groups_in_id_token);
                    line(file, "profile_in_id_token", oidc.profile_in_id_token);
                    line(file, "offline_access", oidc.offline_access);
                    line(file, "outlasts_sign_out", oidc.outlasts_sign_out);
                    let tell = or_none(&oidc.tell_sign_out_address);
                    line(file, "tell_sign_out_address", tell);
                    if !oidc.public {
                        let _ = writeln!(
                            file,
                            "# Its secret cannot be read back. To set one from here: secret = {{ variable = \"{}\" }}",
                            variable(&app.name, "SECRET")
                        );
                    }
                }
                AppConnection::Saml(_) => {}
            }
            self.access(file, there);
            if !there.roles.is_empty() {
                let _ = write!(file, "\n[apps.{}.roles]\n", app.name);
                let mut roles: Vec<_> = there.roles.values().collect();
                roles.sort_by(|one, other| one.name.cmp(&other.name));
                for role in roles {
                    line(file, &role.name, quoted(&role.title));
                }
            }
            if let AppConnection::Saml(saml) = &app.connection {
                let _ = write!(file, "\n[apps.{}.saml]\n", app.name);
                by_saml(file, saml, own.said);
            }
            if let Some(is) = &own.provisioning {
                provisioned(file, &app.name, is);
            }
            look(file, &format!("apps.{}.look", app.name), &own.look);
            sign_up(file, &app.name, &own.sign_up);
            if let Some(there) = &own.front_check {
                let check = &there.check;
                let _ = write!(file, "\n[apps.{}.front_check]\n", app.name);
                line(file, "host", quoted(&check.host));
                line(file, "proxy_networks", texts(&check.proxy_networks));
                line(file, "refuse_sent_headers", check.refuse_sent_headers);
                let _ = writeln!(
                    file,
                    "# The proxy's key cannot be read back. To set one from here: proxy_key = {{ variable = \"{}\" }}",
                    variable(&app.name, "PROXY_KEY")
                );
            }
        }
    }

    fn opened_apps(&self, file: &mut String) {
        for (id, there) in &self.setup.apps {
            if there.own.is_some() {
                continue;
            }
            let of = there.owner_title.as_deref().map(seen);
            let of = of.map(|of| format!(", an app of {of}")).unwrap_or_default();
            let title = seen(&there.row.name.title);
            let _ = write!(file, "\n# {title}{of}\n[opened_apps.{id}]\n");
            self.access(file, there);
        }
    }
}
