//! Our crates may use each other only as listed here, for tests and builds too. That keeps the ways
//! in (`oidc`, `signin`, `api`) apart, and keeps them from the database except through `core`.
//! A new crate is added to the list with what it may use.

#![cfg(test)]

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
