#![cfg(test)]

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output, Stdio};

use hallkeep_keys::KeyRing;
use hallkeep_store::testing::TestDatabase;
use tempfile::TempDir;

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

/// An empty folder of a test's own, removed when the test ends.
fn folder() -> TempDir {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap()
}

fn files_in(folder: &TempDir) -> usize {
    std::fs::read_dir(folder).unwrap().count()
}

#[test]
fn a_new_key_ring_is_for_its_owner_only_and_never_overwritten() {
    let folder = folder();
    let file = folder.path().join("key-ring");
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
    assert_eq!(files_in(&folder), 1);
}

#[test]
fn a_key_ring_is_written_to_a_file_named_without_a_folder() {
    let folder = folder();
    let out = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .args(["key-ring", "new", "key-ring"])
        .current_dir(&folder)
        .output()
        .unwrap();
    assert!(out.status.success());
    KeyRing::load(Some(&folder.path().join("key-ring")), None).unwrap();
}

#[test]
fn a_folder_or_a_key_ring_given_as_the_file_is_refused() {
    let folder = folder();
    let path = folder.path().to_str().unwrap();
    let out = hallkeep(&["key-ring", "new", path]);
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("is a folder"), "{said}");

    let line = KeyRing::new_line().unwrap();
    let out = hallkeep(&["key-ring", "new", &format!("{path}/{}", line.trim())]);
    assert!(!out.status.success());
    let said = format!("{out:?}");
    assert!(said.contains("a key ring was given"), "{said}");
    assert!(!said.contains(line.trim()));
    assert_eq!(files_in(&folder), 0);
}

#[test]
fn a_key_ring_that_cannot_be_written_whole_leaves_nothing() {
    let folder = folder();
    // With its signal ignored, a limit on file size fails a write the way a full disk does.
    let out = Command::new("sh")
        .args([
            "-c",
            "trap '' XFSZ; ulimit -f 0; exec \"$0\" key-ring new \"$1\"",
        ])
        .arg(env!("CARGO_BIN_EXE_hallkeep"))
        .arg(folder.path().join("key-ring"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("could not be written"), "{said}");
    assert_eq!(files_in(&folder), 0);
}

#[test]
fn nobody_reading_the_output_is_no_failure() {
    let folder = folder();
    let file = folder.path().join("key-ring");
    let run = || {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        Command::new(env!("CARGO_BIN_EXE_hallkeep"))
            .args(["key-ring", "new"])
            .arg(&file)
            .stdout(writer.try_clone().unwrap())
            .stderr(writer)
            .status()
            .unwrap()
    };
    assert_eq!(run().code(), Some(0));
    KeyRing::load(Some(&file), None).unwrap();
    // The refusal that it exists cannot be read either, and still counts as one.
    assert_eq!(run().code(), Some(1));
}

fn migrate(arguments: &[&str], database_url: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .arg("migrate")
        .args(arguments)
        .env("HALLKEEP_DATABASE_URL", database_url)
        .output()
        .unwrap()
}

#[tokio::test]
async fn migrate_sets_up_a_database_once() {
    let database = TestDatabase::create().await;
    let first = migrate(&[], &database.url());
    let said = String::from_utf8_lossy(&first.stdout);
    assert!(first.status.success(), "{first:?}");
    assert!(said.trim().ends_with("applied."), "{said}");
    let again = migrate(&["--database-url", &database.url()], "not used");
    let said = String::from_utf8_lossy(&again.stdout);
    assert_eq!(said.trim(), "The database was up to date.");
}

#[test]
fn the_password_in_the_databases_address_is_never_shown() {
    for arguments in [[].as_slice(), &["--help"]] {
        let url = "postgres://hallkeep:hunter2@localhost:port/hallkeep";
        let said = format!("{:?}", migrate(arguments, url));
        assert!(said.contains("postgres://name:password@host"), "{said}");
        assert!(!said.contains("hunter2"), "{said}");
    }
}

/// `serve` with these as its key ring's variables, until it stops by itself.
fn serve_refused(database_url: &str, ring: &[(&str, &str)]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .arg("serve")
        .env("HALLKEEP_DATABASE_URL", database_url)
        .envs(ring.iter().copied())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    String::from_utf8(out.stderr).unwrap()
}

#[tokio::test]
async fn serve_starts_with_its_key_ring_and_stops_when_told() {
    let database = TestDatabase::create().await;
    let url = database.url();
    let said = serve_refused(&url, &[]);
    assert!(said.contains("[key_ring_not_given]"), "{said}");

    let ring = KeyRing::new_line().unwrap();
    let mut running = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .arg("serve")
        .env("HALLKEEP_DATABASE_URL", &url)
        .env(KeyRing::VARIABLE, ring.as_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(running.stderr.take().unwrap()).lines();
    let started = lines.next().unwrap().unwrap();
    assert!(started.contains("Hallkeep has started."), "{started}");
    let stopped = Command::new("kill")
        .arg(running.id().to_string())
        .status()
        .unwrap();
    assert!(stopped.success());
    let out = running.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "Hallkeep has stopped."
    );

    let other = KeyRing::new_line().unwrap();
    let said = serve_refused(&url, &[(KeyRing::VARIABLE, other.as_str())]);
    assert!(said.contains("[key_ring_wrong]"), "{said}");
    assert!(!said.contains(other.trim()) && !said.contains(ring.trim()));
}
