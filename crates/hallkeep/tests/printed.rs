//! Every command that Hallkeep prints with something filled in. People copy these into a shell, so what is filled
//! in is one plain word there. `KNOWN` has all of them, by what makes sure of that. A new one goes there too.

#![cfg(test)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The file, and the command up to the last of what is filled in. One that is there twice stands here twice.
const KNOWN: &str = r#"
# Anything can be in these, so they go through `plain_or`, or in quotes with what is not the same to every shell
# left out (`one_word`, `in_quotes`, and `oneWord` in the console).
console/src/apps/as-text.ts: --launch ${shell(app.launch_address)}
console/src/apps/as-text.ts: --logout ${shell(address)}
console/src/apps/as-text.ts: --network ${shell(network)}
console/src/apps/as-text.ts: --redirect ${shell(address)}
console/src/apps/as-text.ts: --tell-sign-out ${shell(app.tell_sign_out_address)}
console/src/apps/as-text.ts: hallkeep app add ${app.name} --title ${shell(app.title)}
console/src/apps/as-text.ts: hallkeep app-role add ${app.name} ${role.name} --title ${shell(role.title)}
console/src/apps/as-text.ts: hallkeep front-check add ${app.name} --host ${shell(host)}
crates/cli/src/config_files.rs: --takes-over {word}
crates/cli/src/config_files.rs: hallkeep app templates {word}
crates/cli/src/config_files.rs: hallkeep plan {word}
crates/cli/src/import/check.rs: hallkeep access who {}
crates/cli/src/import/check.rs: hallkeep explain --person {} --app {}
crates/cli/src/import/check.rs: hallkeep group add-member {} --person {}
crates/cli/src/import/check.rs: hallkeep group add-member {group} --person {person}
crates/cli/src/import/check.rs: hallkeep group remove-member {} --person {}
crates/cli/src/import/check.rs: hallkeep group remove-member {group} --person {person}
crates/cli/src/import/check.rs: hallkeep person end {}
crates/cli/src/import/check.rs: hallkeep person invite {}
crates/cli/src/import/look.rs: hallkeep plan {}
crates/cli/src/problem.rs: --at-other-accounts {what}
crates/cli/src/problem.rs: hallkeep app templates {word}
crates/cli/src/run.rs: hallkeep outside-login turn-on {} --if-version {}
crates/cli/src/run.rs: hallkeep outside-login turn-on {} --if-version {}
crates/cli/src/run.rs: hallkeep person show {word}
crates/cli/src/saml.rs: --address={}
crates/cli/src/saml.rs: hallkeep saml add NAME --id={}
crates/cli/src/saml.rs: hallkeep saml change {app} --look{addresses}
crates/hallkeep/src/links.rs: hallkeep invitation send-again {word}
crates/hallkeep/src/links.rs: hallkeep vouch {word}
crates/hallkeep/src/links.rs: hallkeep vouch {word}
crates/hallkeep/src/links.rs: hallkeep vouch {word}
crates/hallkeep/src/moving.rs: --authentik-database {}
crates/hallkeep/src/lost_keys.rs: hallkeep key-ring lost {missing} --yes --key-ring-file {file}

# A host of a front check: letters, digits, dots, hyphens and a port (`values::host`).
crates/hallkeep/src/hosts.rs: hallkeep free-host {host} --from {name}
crates/hallkeep/src/hosts.rs: hallkeep front-check add APP --host {host}

# One of two words of ours.
crates/cli/src/import/check.rs: --noted {code}

# A flow of an authentik: letters, digits, hyphens and underscores (`is_slug`).
crates/cli/src/import/look.rs: --let-past {}
crates/signin/src/moves/words.rs: --let-past {flow}

# Names of ring keys: letters and digits, written from the bytes that a sealed value begins with.
crates/hallkeep/src/lost_keys.rs: hallkeep key-ring lost {missing}
crates/hallkeep/src/lost_keys.rs: hallkeep key-ring lost {missing}

# What whoever reads it has typed in the same command.
crates/cli/src/problem.rs: --blank {}
crates/cli/src/run.rs: --profile {name}

# No command.
crates/store/src/setup.rs: hallkeep in this database belongs to {owner}, and the login {login}

# Short names, ids, versions, references and words of Hallkeep's own.
console/src/apps/as-text.ts: --group ${to.group}
console/src/apps/as-text.ts: --person ${to.person}
console/src/apps/as-text.ts: --role ${role}
console/src/apps/as-text.ts: hallkeep access grant --app ${app.name} ${who}${as}
console/src/apps/as-text.ts: hallkeep app change ${app.name}
console/src/apps/Connect.tsx: hallkeep app add ${app.name}
console/src/apps/explaining.ts: --was ${one}
console/src/apps/explaining.ts: hallkeep saml give-id ${app} --person ${person} --id-there ID${had}
console/src/apps/FromOther.tsx: hallkeep access list --app ${app.id}
console/src/apps/saml/CalledBefore.tsx: hallkeep saml give-id ${app.name}
console/src/apps/saml/Change.tsx: hallkeep saml change {app} {by}
crates/cli/src/saml.rs: hallkeep saml change {app}
console/src/audit/Entry.tsx: hallkeep audit --reference ${reference}
console/src/groups/groups.words.ts: hallkeep group show ${name}
console/src/people/NameOut.tsx: hallkeep saml take-id ${app.name} --person ${person.id}
console/src/people/Person.words.ts: hallkeep person show ${id}
crates/api/src/apps.rs: hallkeep access grant --app {0}
crates/api/src/apps.rs: hallkeep app change {0}
crates/api/src/apps.rs: hallkeep app new-secret {0}
crates/api/src/apps.rs: hallkeep front-check add {0}
crates/api/src/explain.rs: hallkeep front-check add {}
crates/api/src/plans.rs: hallkeep new-secret {}
crates/api/src/plans/words.rs: hallkeep app sign-up {app}
crates/authentik/src/file.rs: hallkeep app new-secret {name}
crates/cli/src/config_files.rs: hallkeep apply {id}
crates/cli/src/departures.rs: hallkeep person departure {}
crates/cli/src/departures.rs: hallkeep person tick {id}
crates/cli/src/import/check.rs: hallkeep person invite {}
crates/cli/src/import/look.rs: hallkeep app change {name}
crates/cli/src/import/look.rs: hallkeep app new-secret {name}
crates/cli/src/organization.rs: hallkeep access grant --app {app} --role {name}
crates/cli/src/organization.rs: hallkeep access grant --app {name}
crates/cli/src/organization.rs: hallkeep app-role add {app}
crates/cli/src/organization.rs: hallkeep offer accept {}
crates/cli/src/outside.rs: hallkeep outside-login remove-certificate {} {one}
crates/cli/src/problem.rs: --if-version {version}{after}
crates/cli/src/problem.rs: hallkeep agent show {agent}
crates/cli/src/problem.rs: hallkeep app change {app}
crates/cli/src/problem.rs: hallkeep app close {app}
crates/cli/src/problem.rs: hallkeep app customers list {app}
crates/cli/src/problem.rs: hallkeep app customers list {app}
crates/cli/src/problem.rs: hallkeep app new-secret {app}
crates/cli/src/problem.rs: hallkeep app opened-to {app}
crates/cli/src/problem.rs: hallkeep app sign-up {app}
crates/cli/src/problem.rs: hallkeep app sign-up {app}
crates/cli/src/problem.rs: hallkeep app show {app}
crates/cli/src/problem.rs: hallkeep app-role list {app}
crates/cli/src/problem.rs: hallkeep approval show {approval}
crates/cli/src/problem.rs: hallkeep audit --about {}
crates/cli/src/problem.rs: hallkeep audit --kind {}
crates/cli/src/problem.rs: hallkeep explain --person {} --app {}
crates/cli/src/problem.rs: hallkeep explain {}
crates/cli/src/problem.rs: hallkeep front-check add {app}
crates/cli/src/problem.rs: hallkeep front-check new-key {app}
crates/cli/src/problem.rs: hallkeep look set --app {app}
crates/cli/src/problem.rs: hallkeep look show --app {app}
crates/cli/src/problem.rs: hallkeep group show {group}
crates/cli/src/problem.rs: hallkeep invitation send-again {id}
crates/cli/src/problem.rs: hallkeep invitation show {id}
crates/cli/src/problem.rs: hallkeep offer make {app}
crates/cli/src/problem.rs: hallkeep outside-login accounts {person}
crates/cli/src/problem.rs: hallkeep outside-login let-in {login}
crates/cli/src/problem.rs: hallkeep outside-login remove {login}
crates/cli/src/problem.rs: hallkeep outside-login remove-account {person} {account}
crates/cli/src/problem.rs: hallkeep outside-login set {login}
crates/cli/src/problem.rs: hallkeep outside-login show {login}
crates/cli/src/problem.rs: hallkeep outside-login turn-off {login}
crates/cli/src/problem.rs: hallkeep outside-login turn-on {login}
crates/cli/src/people.rs: hallkeep person stay {id}
crates/cli/src/problem.rs: hallkeep person departure {person}
crates/cli/src/problem.rs: hallkeep person end {person}
crates/cli/src/problem.rs: hallkeep person give-role {person}
crates/cli/src/problem.rs: hallkeep person show {person}
crates/cli/src/problem.rs: hallkeep provisioning agree {app}
crates/cli/src/problem.rs: hallkeep provisioning again {app}
crates/cli/src/problem.rs: hallkeep provisioning connect {app}
crates/cli/src/problem.rs: hallkeep provisioning preview {app}
crates/cli/src/problem.rs: hallkeep provisioning show {app}
crates/cli/src/problem.rs: hallkeep provisioning waiting {app}
crates/cli/src/problem.rs: hallkeep provisioning workspace {app}
crates/cli/src/problem.rs: hallkeep saml change {app} {flag} {value}
crates/cli/src/problem.rs: hallkeep saml give-id {app}
crates/cli/src/problem.rs: hallkeep saml sign-with {key}
crates/cli/src/provisioning.rs: --closes {closes}
crates/cli/src/provisioning.rs: hallkeep provisioning agree {app} --preview {id}
crates/cli/src/provisioning.rs: hallkeep provisioning agree {app} --preview {id}
crates/cli/src/provisioning.rs: hallkeep provisioning agree {app} --preview {id}
crates/cli/src/provisioning.rs: hallkeep provisioning agree {app} --preview {id}{part}
crates/cli/src/provisioning.rs: hallkeep provisioning answer {app}
crates/cli/src/provisioning.rs: hallkeep provisioning answer {app}
crates/cli/src/provisioning.rs: hallkeep provisioning answer {app} {people}
crates/cli/src/provisioning.rs: hallkeep provisioning change {app}
crates/cli/src/provisioning.rs: hallkeep provisioning connect {app}
crates/cli/src/provisioning.rs: hallkeep provisioning lines {app}
crates/cli/src/provisioning.rs: hallkeep provisioning lines {app}
crates/cli/src/provisioning.rs: hallkeep provisioning preview {app}
crates/cli/src/provisioning.rs: hallkeep provisioning preview {app}
crates/cli/src/provisioning.rs: hallkeep provisioning preview {app}
crates/cli/src/provisioning.rs: hallkeep provisioning preview {app}
crates/cli/src/provisioning.rs: hallkeep provisioning preview {app}
crates/cli/src/provisioning.rs: hallkeep provisioning preview {app}
crates/cli/src/provisioning.rs: hallkeep provisioning remove {app}
crates/cli/src/provisioning.rs: hallkeep provisioning show {app}
crates/cli/src/provisioning.rs: hallkeep provisioning waiting {app}
crates/cli/src/provisioning.rs: hallkeep provisioning waiting {app}
crates/cli/src/provisioning.rs: hallkeep provisioning waiting {app}
crates/cli/src/provisioning.rs: hallkeep provisioning waiting {app}
crates/cli/src/run.rs: --blank {blank_name}
crates/cli/src/run.rs: hallkeep access grant --app {name}
crates/cli/src/run.rs: hallkeep access grant --app {name}
crates/cli/src/run.rs: hallkeep app add --template {name}
crates/cli/src/run.rs: hallkeep access list --app {}
crates/cli/src/run.rs: hallkeep app change {name}
crates/cli/src/run.rs: hallkeep app change {name}
crates/cli/src/run.rs: hallkeep app new-secret {name}
crates/cli/src/run.rs: hallkeep explain {reference}
crates/cli/src/run.rs: hallkeep front-check add {name}
crates/cli/src/run.rs: hallkeep group add-member {name}
crates/cli/src/run.rs: hallkeep invitation send-again {}
crates/cli/src/run.rs: hallkeep invitation send-again {}
crates/cli/src/run.rs: hallkeep invitation show {}
crates/cli/src/run.rs: hallkeep outside-login add-certificate {0}
crates/cli/src/run.rs: hallkeep outside-login add-certificate {}
crates/cli/src/run.rs: hallkeep outside-login let-in {}
crates/cli/src/run.rs: hallkeep outside-login remove-certificate {0}
crates/cli/src/run.rs: hallkeep outside-login remove-certificate {0}
crates/cli/src/run.rs: hallkeep outside-login remove-certificate {}
crates/cli/src/run.rs: hallkeep outside-login set {0}
crates/cli/src/run.rs: hallkeep outside-login show {0}
crates/cli/src/run.rs: hallkeep outside-login show {0}
crates/cli/src/run.rs: hallkeep provisioning change {}
crates/config/src/templates.rs: hallkeep app add --template {}
crates/hallkeep/src/ending.rs: hallkeep end-organization {}
crates/hallkeep/src/hosts.rs: hallkeep free-host {host} --from {name}
crates/hallkeep/src/links.rs: --organization {}
crates/hallkeep/src/links.rs: hallkeep key create --owner --organization {name}
crates/hallkeep/src/moving.rs: --move {id}
crates/hallkeep/src/moving.rs: --organization {}
crates/mcp/src/requests.rs: hallkeep app close {app}
crates/mcp/src/requests.rs: hallkeep app new-secret {app}
crates/mcp/src/requests.rs: hallkeep app opened-to {app}
crates/mcp/src/requests.rs: hallkeep app sign-up {app}
crates/mcp/src/requests.rs: hallkeep app sign-up {app}
crates/mcp/src/requests.rs: hallkeep front-check new-key {app}
crates/mcp/src/requests.rs: hallkeep offer make {app}
crates/mcp/src/requests.rs: hallkeep outside-login accounts {person}
crates/mcp/src/requests.rs: hallkeep outside-login let-in {login}
crates/mcp/src/requests.rs: hallkeep outside-login remove {login}
crates/mcp/src/requests.rs: hallkeep outside-login remove-account {person} {account}
crates/mcp/src/requests.rs: hallkeep outside-login set {login}
crates/mcp/src/requests.rs: hallkeep outside-login show {login}
crates/mcp/src/requests.rs: hallkeep outside-login turn-off {login}
crates/mcp/src/requests.rs: hallkeep outside-login turn-on {login}
crates/mcp/src/requests.rs: hallkeep provisioning connect {app}
crates/mcp/src/requests.rs: hallkeep provisioning show {app}
crates/mcp/src/requests.rs: hallkeep provisioning workspace {app}
crates/mcp/src/requests.rs: hallkeep saml give-id {app}
crates/mcp/src/requests.rs: hallkeep saml sign-with {key}
crates/signin/src/moves/words.rs: hallkeep app change {name}
crates/signin/templates/trial.html: hallkeep access who {{ name }}
crates/signin/templates/trial.html: hallkeep app show {{ name }}
crates/signin/templates/trial.html: hallkeep explain --person YOUR-ADDRESS --app {{ name }}
crates/signin/templates/trial.html: hallkeep try {{ name }}
crates/hallkeep/src/forgetting.rs: hallkeep saml take-id {} --person {}
crates/hallkeep/src/restored.rs: hallkeep end-organization {name}
"#;

/// The files that say something, without tests and what is made of the API's description.
fn files(folder: &Path, into: &mut Vec<PathBuf>) {
    for one in fs::read_dir(folder).unwrap() {
        let path = one.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let ends = |end: &str| name.ends_with(end);
        if path.is_dir() {
            if !["tests", "target", "node_modules", "examples", "dist"].contains(&name) {
                files(&path, into);
            }
        } else if [".rs", ".ts", ".tsx", ".html", ".txt"]
            .into_iter()
            .any(ends)
            && !["tests.rs", ".test.ts", "schema.ts"].into_iter().any(ends)
        {
            into.push(path);
        }
    }
}

/// The commands with something filled in, and the options that stand outside of one, each up to the last of it.
fn filled_in(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    // Up to where the text ends, or a line of it.
    for part in line.split(['"', '`', '\u{201d}', '<', '\\']) {
        let mut commands = part.split("hallkeep ").skip(1);
        let command =
            commands.find(|one| one.starts_with(|first: char| first.is_ascii_lowercase()));
        // With its value right after the name, or it is a sentence about the option.
        let mut options = part.split("--").skip(1);
        let option = options.find(|one| {
            let value = one.split_once([' ', '=']);
            value.is_some_and(|(_, value)| value.trim_start_matches('$').starts_with('{'))
        });
        let command = command.map(|one| ("hallkeep ", one));
        let whole = command.or_else(|| option.map(|one| ("--", one)));
        let filled = whole.and_then(|(sign, one)| Some((sign, one.rsplit_once('}')?.0)));
        found.extend(filled.map(|(sign, one)| format!("{sign}{one}}}")));
    }
    found
}

#[test]
fn what_is_filled_into_a_printed_command_is_known() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut all = Vec::new();
    files(&root.join("crates"), &mut all);
    files(&root.join("console/src"), &mut all);
    let mut found = BTreeMap::<String, usize>::new();
    for path in all {
        let text = fs::read_to_string(&path).unwrap();
        // A module of tests stands last in its file.
        let text = text.split("\nmod tests {").next().unwrap();
        let shown = path.strip_prefix(&root).unwrap().display();
        for line in text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
        {
            for one in filled_in(line) {
                *found.entry(format!("{shown}: {one}")).or_default() += 1;
            }
        }
    }
    let mut known = BTreeMap::<String, usize>::new();
    for one in KNOWN
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
    {
        *known.entry(one.to_owned()).or_default() += 1;
    }
    let new: Vec<_> = found
        .iter()
        .filter(|(one, much)| known.get(*one) != Some(much))
        .collect();
    let gone: Vec<_> = known
        .keys()
        .filter(|one| !found.contains_key(*one))
        .collect();
    assert!(
        new.is_empty() && gone.is_empty(),
        "In KNOWN these are not, or not as often: {new:#?}\nand these are printed no more: {gone:#?}"
    );
}
