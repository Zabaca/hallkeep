#![cfg(test)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use hallkeep_keys::KeyRing;

fn hallkeep(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn version_is_printed() {
    let out = hallkeep(&["--version"]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        concat!("hallkeep ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn no_command_fails_and_says_what_there_is() {
    let out = hallkeep(&[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("key-ring"));
}

#[test]
fn a_new_key_ring_is_for_its_owner_only_and_never_overwritten() {
    let file =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("key-ring-{}", std::process::id()));
    let path = file.to_str().unwrap();

    let out = hallkeep(&["key-ring", "new", path]);
    assert!(out.status.success());
    let written = std::fs::read_to_string(&file).unwrap();
    KeyRing::load(Some(&file), None).unwrap();
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains(path) && !said.contains(written.trim()));

    let again = hallkeep(&["key-ring", "new", path]);
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("already exists"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
    std::fs::remove_file(&file).unwrap();
}
