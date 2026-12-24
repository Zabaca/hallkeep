//! Our crates may use each other only as listed here, for tests and builds too. That keeps the ways
//! in (`oidc`, `signin`, `api`) apart, and keeps them from the database except through `core`.
//! A new crate is added to the list with what it may use.

#![cfg(test)]

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

const MAY_USE: &[(&str, &[&str])] = &[
    ("hallkeep-core", &[]),
    ("hallkeep-store", &["hallkeep-core"]),
    ("hallkeep-keys", &["hallkeep-core"]),
    ("hallkeep-oidc", &["hallkeep-core", "hallkeep-keys"]),
    ("hallkeep-signin", &["hallkeep-core", "hallkeep-keys"]),
    ("hallkeep-api", &["hallkeep-core", "hallkeep-keys"]),
    ("hallkeep-cli", &["hallkeep-core"]),
    (
        "hallkeep",
        &[
            "hallkeep-api",
            "hallkeep-cli",
            "hallkeep-core",
            "hallkeep-keys",
            "hallkeep-oidc",
            "hallkeep-signin",
            "hallkeep-store",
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

/// What the decisions in `core` read through. Whoever implements one of these could make up the rows
/// and with them a `Granted`, so only the store does.
const JUDGED: [&str; 2] = ["AccessStorage", "KeyStorage"];

/// The files under `folder` that implement one of [`JUDGED`].
fn implementing(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(implementing(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            let words: Vec<_> = text.split_whitespace().collect();
            // The trait's name can be written with the crate's before it.
            let implements = |pair: &[&str]| {
                pair[1] == "for" && JUDGED.iter().any(|name| pair[0].ends_with(name))
            };
            if words.windows(2).any(implements) {
                found.push(path.to_str().unwrap().to_owned());
            }
        }
    }
    found.sort();
    found
}

#[test]
fn only_the_store_gives_the_decisions_their_rows() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let store = crates.join("store/src");
    let expected =
        ["access.rs", "keys.rs"].map(|file| store.join(file).to_str().unwrap().to_owned());
    assert_eq!(implementing(crates), expected);
}
