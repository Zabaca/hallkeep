//! Our crates may use each other only as listed here, for tests and builds too. That keeps the ways
//! in (`oidc`, `signin`, `api`) apart, and keeps them from the database except through `core`.
//! A new crate is added to the list with what it may use.

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

const MAY_USE: &[(&str, &[&str])] = &[
    ("hallkeep-core", &[]),
    ("hallkeep-store", &["hallkeep-core"]),
    ("hallkeep-keys", &["hallkeep-core"]),
    ("hallkeep-visits", &["hallkeep-core", "hallkeep-keys"]),
    (
        "hallkeep-oidc",
        &["hallkeep-core", "hallkeep-keys", "hallkeep-visits"],
    ),
    (
        "hallkeep-signin",
        &[
            "hallkeep-core",
            "hallkeep-keys",
            "hallkeep-look",
            "hallkeep-outside",
            "hallkeep-saml",
            "hallkeep-sign-up",
        ],
    ),
    ("hallkeep-front-check", &["hallkeep-core", "hallkeep-keys"]),
    ("hallkeep-mcp", &["hallkeep-core", "hallkeep-keys"]),
    ("hallkeep-outside", &["hallkeep-core", "hallkeep-keys"]),
    ("hallkeep-saml", &["hallkeep-core"]),
    (
        "hallkeep-saml-sign-in",
        &[
            "hallkeep-core",
            "hallkeep-keys",
            "hallkeep-saml",
            "hallkeep-visits",
        ],
    ),
    ("hallkeep-scim", &["hallkeep-core"]),
    ("hallkeep-look", &[]),
    (
        "hallkeep-config",
        &["hallkeep-core", "hallkeep-look", "hallkeep-sign-up"],
    ),
    (
        "hallkeep-authentik",
        &["hallkeep-config", "hallkeep-core", "hallkeep-keys"],
    ),
    ("hallkeep-sign-up", &["hallkeep-core"]),
    (
        "hallkeep-api",
        &[
            "hallkeep-config",
            "hallkeep-core",
            "hallkeep-keys",
            "hallkeep-look",
            "hallkeep-outside",
            "hallkeep-saml",
            "hallkeep-sign-up",
        ],
    ),
    (
        "hallkeep-cli",
        &[
            "hallkeep-authentik",
            "hallkeep-config",
            "hallkeep-core",
            "hallkeep-mcp",
        ],
    ),
    ("hallkeep-console", &["hallkeep-core", "hallkeep-keys"]),
    (
        "hallkeep",
        &[
            "hallkeep-api",
            "hallkeep-authentik",
            "hallkeep-cli",
            "hallkeep-console",
            "hallkeep-config",
            "hallkeep-core",
            "hallkeep-front-check",
            "hallkeep-keys",
            "hallkeep-look",
            "hallkeep-mcp",
            "hallkeep-oidc",
            "hallkeep-outside",
            "hallkeep-saml-sign-in",
            "hallkeep-scim",
            "hallkeep-sign-up",
            "hallkeep-signin",
            "hallkeep-store",
            "hallkeep-visits",
        ],
    ),
];

/// What breaks the list, in the output of `cargo metadata --no-deps`.
fn broken(metadata: &Value) -> Vec<String> {
    let packages = metadata["packages"].as_array().unwrap();
    let ours: Vec<&str> = packages
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    let mut broken = Vec::new();
    for package in packages {
        let name = package["name"].as_str().unwrap();
        let Some((_, may_use)) = MAY_USE.iter().find(|(listed, _)| *listed == name) else {
            broken.push(format!("{name} is not in MAY_USE"));
            continue;
        };
        for dependency in package["dependencies"].as_array().unwrap() {
            let used = dependency["name"].as_str().unwrap();
            if used != name && ours.contains(&used) && !may_use.contains(&used) {
                broken.push(format!("{name} may not use {used}"));
            }
        }
    }
    broken
}

#[test]
fn our_crates_use_only_what_they_may() {
    let out = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version=1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let metadata: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        metadata["packages"].as_array().unwrap().len(),
        MAY_USE.len()
    );
    assert_eq!(broken(&metadata), Vec::<String>::new());
}

#[test]
fn a_forbidden_or_unlisted_crate_is_reported() {
    let metadata = json!({ "packages": [
        { "name": "hallkeep-core", "dependencies": [{ "name": "serde", "kind": null }] },
        { "name": "hallkeep-store", "dependencies": [{ "name": "hallkeep-core", "kind": null }] },
        { "name": "hallkeep-oidc", "dependencies": [{ "name": "hallkeep-store", "kind": "dev" }] },
        { "name": "hallkeep-new", "dependencies": [] },
    ]});
    assert_eq!(
        broken(&metadata),
        [
            "hallkeep-oidc may not use hallkeep-store",
            "hallkeep-new is not in MAY_USE"
        ]
    );
}

/// What a lock file has: each package by its name, with its version and what it hashes to.
fn locked(text: &str) -> Vec<(&str, [&str; 2])> {
    let packages = text.split("[[package]]\n").skip(1);
    packages
        .map(|package| {
            let value = |name: &str| {
                let mut lines = package.lines();
                let value = lines.find_map(|line| line.strip_prefix(name)?.strip_prefix(" = "));
                value.unwrap_or_default().trim_matches('"')
            };
            (value("name"), [value("version"), value("checksum")])
        })
        .collect()
}

/// Those that both have, and the fuzzers in another version than the program.
fn tried_otherwise(program: &str, fuzzers: &str) -> Vec<String> {
    let program = locked(program);
    let is_known = |name: &str| program.iter().any(|(known, _)| *known == name);
    let others = locked(fuzzers).into_iter();
    others
        .filter(|one| is_known(one.0) && !program.contains(one))
        .map(|(name, [version, _])| format!("{name} {version}"))
        .collect()
}

/// `fuzz/` is a workspace of its own with a lock file of its own. What a night found nothing in says something of the
/// program only when both are built of the same. Set one right with `cargo update --manifest-path fuzz/Cargo.toml
/// <name> --precise <version>`.
#[test]
fn the_nights_try_the_versions_that_the_program_has() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
    let (program, fuzzers) = (read("Cargo.lock"), read("fuzz/Cargo.lock"));
    assert!(locked(&fuzzers).iter().any(|(name, _)| *name == "samael"));
    assert_eq!(tried_otherwise(&program, &fuzzers), Vec::<String>::new());

    let package = |name: &str, version: &str| {
        format!(
            "[[package]]\nname = \"{name}\"\nversion = \"{version}\"\nchecksum = \"{version}\"\n\n"
        )
    };
    let program =
        package("samael", "0.1.0") + &package("rand", "0.8.6") + &package("rand", "0.9.4");
    let fuzzers =
        package("samael", "0.1.1") + &package("rand", "0.9.4") + &package("arbitrary", "1.0.0");
    assert_eq!(tried_otherwise(&program, &fuzzers), ["samael 0.1.1"]);
}

/// What the decisions in `core` read through. Whoever implements one of these could make up the rows
/// and with them a `Granted`, or an `Everybody` with somebody missing, so only the store does.
const JUDGED: [&str; 3] = ["AccessStorage", "EverybodyStorage", "KeyStorage"];

/// The Rust files under `folder` whose text is as `is` says.
fn files(folder: &Path, is: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path, is));
        } else if path.extension().is_some_and(|extension| extension == "rs")
            && is(&std::fs::read_to_string(&path).unwrap())
        {
            found.push(path.to_str().unwrap().to_owned());
        }
    }
    found.sort();
    found
}

fn implements_judged(text: &str) -> bool {
    let words: Vec<_> = text.split_whitespace().collect();
    // The trait's name can be written with the crate's before it.
    let implements =
        |pair: &[&str]| pair[1] == "for" && JUDGED.iter().any(|name| pair[0].ends_with(name));
    words.windows(2).any(implements)
}

/// The lines of code outside of tests. A module of tests ends at the bracket below its first letter, as
/// `cargo fmt` writes it, and what comes after it is read again.
fn outside_tests(text: &str) -> Vec<&str> {
    let mut code_lines = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let code = line.trim_start();
        let opens = |next: &&str| {
            let next = next.trim_start().trim_start_matches("pub(crate) ");
            next.starts_with("mod ") && next.ends_with('{')
        };
        if code == "#[cfg(test)]" && lines.next_if(opens).is_some() {
            let end = format!("{}}}", line.split_at(line.len() - code.len()).0);
            lines.find(|line| *line == end);
        } else if !code.starts_with("//") {
            code_lines.push(code);
        }
    }
    code_lines
}

/// Whether anything outside of tests poses as the operator, under whatever name the type goes there.
fn makes_an_operator(text: &str) -> bool {
    let code = outside_tests(text);
    code.iter().any(|line| line.contains("::operator"))
}

/// Whether anything outside of tests reads the certificate of a key for SAML as its row has it.
fn reads_a_certificate(text: &str) -> bool {
    let code = outside_tests(text);
    let of_a_key = ["SamlKey", ".active()", ".beside()"];
    let has_a_key = code
        .iter()
        .any(|line| of_a_key.iter().any(|name| line.contains(name)));
    let reads = |line: &&str| {
        let after = line.split(".certificate").skip(1);
        let mut next = after.map(|rest| rest.chars().next());
        next.any(|next| next.is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '('))
    };
    has_a_key && code.iter().any(reads)
}

/// Whether this is the file `x/tests.rs`, which `x.rs` has in builds for tests alone.
fn only_for_tests(file: &Path) -> bool {
    let folder = file.parent().unwrap();
    let has_it = std::fs::read_to_string(folder.with_extension("rs"));
    file.ends_with("tests.rs")
        && has_it.is_ok_and(|text| text.ends_with("\n#[cfg(test)]\nmod tests;\n"))
}

#[test]
fn only_the_store_gives_the_decisions_their_rows() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let store = crates.join("store/src");
    let own = ["access.rs", "keys.rs", "provisioning.rs"].map(|file| store.join(file));
    // The crate for SCIM is tried without a database. Neither of these is in the program.
    let tries = ["src/fuzz.rs", "tests/common/mod.rs"].map(|file| crates.join("scim").join(file));
    let expected = tries.into_iter().chain(own);
    let expected: Vec<_> = expected
        .map(|file| file.to_str().unwrap().to_owned())
        .collect();
    assert_eq!(files(crates, &implements_judged), expected);
    let scim = std::fs::read_to_string(crates.join("scim/src/lib.rs")).unwrap();
    assert!(scim.contains("#[cfg(any(test, feature = \"fuzz\"))]\npub mod fuzz;"));
}

/// What a `Cargo.lock` names: each package with its versions, and with the hash that a version was taken by.
fn locked(text: &str) -> BTreeMap<String, BTreeSet<[String; 2]>> {
    let mut all = BTreeMap::<_, BTreeSet<_>>::new();
    for package in text.split("[[package]]").skip(1) {
        let is = |name: &str| {
            let mut lines = package.lines();
            let value = lines.find_map(|line| line.strip_prefix(name)?.strip_prefix(" = "));
            value.unwrap_or_default().trim_matches('"').to_owned()
        };
        let versions = all.entry(is("name")).or_default();
        versions.insert([is("version"), is("checksum")]);
    }
    all
}

/// What the fuzz targets are built with and the program has otherwise.
fn fuzzed_otherwise(program: &str, fuzz: &str) -> Vec<String> {
    let has = locked(program);
    let mut otherwise = Vec::new();
    for (name, versions) in locked(fuzz) {
        let Some(has) = has.get(&name) else {
            continue;
        };
        let others = versions.difference(has);
        otherwise.extend(others.map(|[version, _]| format!("{name} {version}")));
    }
    otherwise
}

/// `fuzz` has a `Cargo.lock` of its own. With other versions in it, a night would try what nobody runs.
#[test]
fn what_is_fuzzed_is_what_the_program_has() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
    let (program, fuzz) = (read("Cargo.lock"), read("fuzz/Cargo.lock"));
    assert!(locked(&fuzz).contains_key("samael"));
    assert_eq!(
        fuzzed_otherwise(&program, &fuzz),
        Vec::<String>::new(),
        "give fuzz/Cargo.lock the versions of Cargo.lock: cargo update --manifest-path fuzz/Cargo.toml --precise <version> <package>"
    );

    let one = |name: &str, version: &str, checksum: &str| {
        format!(
            "[[package]]\nname = \"{name}\"\nversion = \"{version}\"\nchecksum = \"{checksum}\"\n\n"
        )
    };
    let program = [one("a", "1.0.0", "x"), one("a", "2.0.0", "y")].concat();
    for (fuzz, otherwise) in [
        (one("a", "2.0.0", "y"), None),
        (one("only-to-fuzz", "1.0.0", "z"), None),
        (one("a", "2.0.1", "y"), Some("a 2.0.1")),
        (one("a", "2.0.0", "z"), Some("a 2.0.0")),
    ] {
        let found = fuzzed_otherwise(&program, &fuzz);
        assert_eq!(found.first().map(String::as_str), otherwise, "{fuzz}");
    }
}

/// So that another library can take its place (ADR 0009).
#[test]
fn one_module_touches_the_library_for_saml() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let uses = |text: &str| text.contains(concat!("samael", "::"));
    let only = crates.join("saml/src/library.rs");
    assert_eq!(files(crates, &uses), [only.to_str().unwrap()]);
}

/// Whoever can write to the database can put another certificate there. So it is shown and told only by what
/// holds it against the private half: `certificates` in `saml-sign-in`. The store reads it for the
/// fingerprint in an approval, until the key is opened before anybody is asked (32e).
#[test]
fn one_module_takes_the_certificate_of_a_saml_key_from_its_row() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut found = files(crates, &reads_a_certificate);
    found.retain(|file| {
        !Path::new(file)
            .components()
            .any(|part| part.as_os_str() == "tests")
    });
    let only = ["saml-sign-in/src/keys.rs", "store/src/saml_keys.rs"];
    let only = only.map(|file| crates.join(file).to_str().unwrap().to_owned());
    assert_eq!(found, only);

    for reads in [
        "let shown = keys.active().certificate.clone();\n",
        "let one = keys\n    .beside()?;\nshow(&one.certificate);\n",
        "fn show(key: &SamlKey) -> &[u8] {\n    &key.certificate\n}\n",
    ] {
        assert!(reads_a_certificate(reads), "{reads}");
    }
    for other in [
        "let own = server.certificate.as_ref();\n",
        "fn told(keys: &SamlKeys) {\n    app.certificates.len();\n    signer.certificate();\n}\n",
        "// keys.active().certificate\n",
    ] {
        assert!(!reads_a_certificate(other), "{other}");
    }
}

/// The operator may do everything, so what stands for one is made only where a command was typed at
/// the machine itself, and never where a request comes in.
#[test]
fn only_the_program_itself_acts_as_the_operator() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let elsewhere: Vec<_> = files(crates, &makes_an_operator)
        .into_iter()
        .filter(|file| !Path::new(file).starts_with(crates.join("hallkeep")))
        .filter(|file| !only_for_tests(Path::new(file)))
        .collect();
    assert_eq!(elsewhere, Vec::<String>::new());

    let tests = "#[cfg(test)]\nmod tests {\n    fn f() {\n        Acting::operator(id)\n    }\n}\n";
    let commented = format!("/// Not `Acting::operator`.\n{tests}");
    assert!(!makes_an_operator(&commented));
    let code = "let by = Acting::operator(id);\n";
    for found in [
        format!("{code}{tests}"),
        format!("{tests}{code}"),
        format!("{tests}{tests}{code}"),
        format!("#[cfg(test)]\nmod tests;\n{code}"),
        format!("#[cfg(test)]\nuse a::b;\n{code}"),
        format!("mod inner {{\n    #[cfg(test)]\n    mod tests {{\n    }}\n    {code}}}\n"),
    ] {
        assert!(makes_an_operator(&found), "{found}");
    }
    let store = crates.join("store/src");
    assert!(only_for_tests(&store.join("plans/tests.rs")));
    // One that nobody has for tests alone, and one that is no such file.
    assert!(!only_for_tests(&store.join("tests.rs")));
    assert!(!only_for_tests(&store.join("plans/work.rs")));
}
