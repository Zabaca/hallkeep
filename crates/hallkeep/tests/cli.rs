#![cfg(test)]

use std::process::{Command, Output};

use hallkeep_store::testing::TestDatabase;

fn hallkeep(arguments: &[&str], database_url: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hallkeep"));
    command.args(arguments).env_remove("HALLKEEP_DATABASE_URL");
    if let Some(url) = database_url {
        command.env("HALLKEEP_DATABASE_URL", url);
    }
    command.output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_owned()
}

#[test]
fn version_is_printed() {
    let out = hallkeep(&["--version"], None);
    assert!(out.status.success());
    let version = concat!("hallkeep ", env!("CARGO_PKG_VERSION"));
    assert_eq!(text(&out.stdout), version);
}

#[test]
fn without_a_command_it_fails_and_lists_them() {
    let out = hallkeep(&[], None);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("migrate"));
}

#[tokio::test]
async fn migrate_sets_up_a_database_once() {
    let database = TestDatabase::create().await;
    let first = hallkeep(&["migrate"], Some(&database.url()));
    assert!(first.status.success(), "{}", text(&first.stderr));
    assert!(text(&first.stdout).ends_with("applied."));
    let again = hallkeep(&["migrate", "--database-url", &database.url()], None);
    assert_eq!(text(&again.stdout), "The database was up to date.");
}

#[test]
fn the_password_in_the_address_is_never_shown() {
    let url = Some("postgres://hallkeep:hunter2@localhost:port/hallkeep");
    for arguments in [["migrate"].as_slice(), &["migrate", "--help"]] {
        let out = hallkeep(arguments, url);
        let said = text(&out.stdout) + &text(&out.stderr);
        assert!(said.contains("postgres://name:password@host"), "{said}");
        assert!(!said.contains("hunter2"), "{said}");
    }
}
