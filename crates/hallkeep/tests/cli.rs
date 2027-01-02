#![cfg(test)]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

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

/// As compose.yaml starts it each time.
#[test]
fn a_key_ring_that_is_there_can_be_kept_without_a_failure() {
    let folder = folder();
    let file = folder.path().join("key-ring");
    let new = || {
        let out = hallkeep(&["key-ring", "new", "--if-missing", file.to_str().unwrap()]);
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(new().contains("Wrote a new key ring"));
    KeyRing::load(Some(&file), None).unwrap();
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(new().contains("left as it is"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
    assert_eq!(files_in(&folder), 1);
}

/// A damaged key ring can still be the only one there is, and part of it may be saved.
#[test]
fn a_file_that_is_no_key_ring_is_kept_too() {
    let folder = folder();
    let file = folder.path().join("key-ring");
    for content in ["", "hk_ring_12", "hello"] {
        std::fs::write(&file, content).unwrap();
        for (arguments, code) in [
            (["key-ring", "new", "--if-missing"].as_slice(), 0),
            (&["key-ring", "new"], 1),
        ] {
            let out = hallkeep(&[arguments, &[file.to_str().unwrap()]].concat());
            assert_eq!(out.status.code(), Some(code), "{content:?} {out:?}");
            let said = [out.stdout, out.stderr].concat();
            let said = String::from_utf8(said).unwrap();
            assert!(said.contains("left as it is"), "{content:?} {said}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), content);
            assert_eq!(files_in(&folder), 1);
        }
    }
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

const ADDRESS: (&str, &str) = ("HALLKEEP_PUBLIC_ADDRESS", "https://login.example.com");
const LISTEN: (&str, &str) = ("HALLKEEP_LISTEN", "127.0.0.1:0");

/// `serve` with these variables, until it stops by itself.
fn serve_refused(variables: &[(&str, &str)]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .arg("serve")
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    String::from_utf8(out.stderr).unwrap()
}

/// Its log until it has started, and what it says when it is stopped.
fn serve_and_stop(command: &mut Command) -> (String, String) {
    let mut running = command
        .arg("serve")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(running.stderr.take().unwrap()).lines();
    // On a busy machine a line about a slow query can come first.
    let mut log = String::new();
    while !log.contains("Hallkeep has started.") {
        let line = lines.next().unwrap_or_else(|| panic!("{log}")).unwrap();
        log += &(line + "\n");
    }
    let stopped = Command::new("kill")
        .arg(running.id().to_string())
        .status()
        .unwrap();
    assert!(stopped.success());
    let out = running.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let rest: Vec<_> = lines.map(Result::unwrap).collect();
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(said.trim().ends_with("Hallkeep has stopped."), "{said}");
    (log + &rest.join("\n"), said)
}

#[tokio::test]
async fn serve_starts_with_its_key_ring_and_stops_when_told() {
    let database = TestDatabase::create().await;
    let url = database.url();
    let settings = [("HALLKEEP_DATABASE_URL", url.as_str()), ADDRESS, LISTEN];
    let said = serve_refused(&settings);
    assert!(said.contains("[key_ring_not_given]"), "{said}");
    // Without the ring the database is not even set up.
    let schema = "SELECT to_regnamespace('hallkeep') IS NULL";
    assert_eq!(database.value(schema).await, "true");

    let ring = KeyRing::new_line().unwrap();
    let mut serve = Command::new(env!("CARGO_BIN_EXE_hallkeep"));
    serve.envs(settings).env(KeyRing::VARIABLE, ring.as_str());
    let (log, said) = serve_and_stop(&mut serve);
    // The setup link is printed, and kept out of the log.
    assert!(said.contains("https://login.example.com/setup/hk_setup_"));
    assert!(!log.contains("hk_setup_"), "{log}");

    let other = KeyRing::new_line().unwrap();
    let ring_given = [(KeyRing::VARIABLE, other.as_str())];
    let said = serve_refused(&[settings.as_slice(), &ring_given].concat());
    assert!(said.contains("[key_ring_wrong]"), "{said}");
    assert!(!said.contains(other.trim()) && !said.contains(ring.trim()));
}

/// Runs `hallkeep ready` against a server that answers with `status`, or against none.
fn ready(status: Option<&str>) -> Output {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let answering = status.map(|status| {
        let (status, body) = status.split_once("\r\n\r\n").unwrap_or((status, ""));
        let answer = format!("HTTP/1.1 {status}\r\nconnection: close\r\n\r\n{body}");
        std::thread::spawn(move || {
            let (mut asked, _) = server.accept().unwrap();
            let mut first = String::new();
            let mut lines = BufReader::new(asked.try_clone().unwrap());
            lines.read_line(&mut first).unwrap();
            while lines.read_line(&mut String::new()).unwrap() > 2 {}
            asked.write_all(answer.as_bytes()).unwrap();
            first
        })
    });
    // As a container has it, where the server listens on every network.
    let out = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .arg("ready")
        .env("HALLKEEP_LISTEN", format!("0.0.0.0:{port}"))
        .output()
        .unwrap();
    if let Some(answering) = answering {
        // Had the command asked nothing, the server would wait for ever.
        let _ = TcpStream::connect(("127.0.0.1", port));
        assert_eq!(answering.join().unwrap(), "GET /readyz HTTP/1.1\r\n");
    }
    out
}

#[test]
fn ready_says_whether_the_server_on_this_machine_is() {
    let good = ready(Some("200 OK"));
    assert!(good.status.success(), "{good:?}");
    for (status, code) in [
        (
            Some("503 Service Unavailable\r\n\r\nstarting: there is no signing key yet\n"),
            "[starting]",
        ),
        (
            Some(
                "503 Service Unavailable\r\n\r\nthe signing key does not open: the log says what to do\n",
            ),
            "[signing_key_closed]",
        ),
        (
            Some(
                "503 Service Unavailable\r\n\r\nthe signing keys were not read for hours: the log says why\n",
            ),
            "[signing_keys_stale]",
        ),
        (Some("503 Service Unavailable"), "[not_ready]"),
        (Some("404 Not Found"), "[not_ready]"),
        (None, "[not_running]"),
    ] {
        let bad = ready(status);
        assert!(!bad.status.success(), "{status:?}");
        let said = String::from_utf8(bad.stderr).unwrap();
        assert!(said.contains(code), "{said}");
    }
}

#[test]
fn serve_stops_at_once_while_it_waits_for_the_database() {
    // It takes connections and says nothing.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("postgres://x@{}/x", silent.local_addr().unwrap());
    let ring = KeyRing::new_line().unwrap();
    let running = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .arg("serve")
        .envs([("HALLKEEP_DATABASE_URL", url.as_str()), ADDRESS, LISTEN])
        .env(KeyRing::VARIABLE, ring.as_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _connection = silent.accept().unwrap();
    let told = Instant::now();
    let kill = Command::new("kill").arg(running.id().to_string()).status();
    assert!(kill.unwrap().success());
    let out = running.wait_with_output().unwrap();
    assert!(told.elapsed() < Duration::from_secs(2));
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8(out.stdout).unwrap();
    assert_eq!(said.trim(), "Hallkeep has stopped.");
}

/// On a slow machine the first start sets the database up for many seconds.
#[test]
fn serve_says_that_it_is_setting_up_the_database_when_that_takes_long() {
    // It takes connections and says nothing.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("postgres://x@{}/x", silent.local_addr().unwrap());
    let ring = KeyRing::new_line().unwrap();
    let mut running = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
        .arg("serve")
        .envs([("HALLKEEP_DATABASE_URL", url.as_str()), ADDRESS, LISTEN])
        .env(KeyRing::VARIABLE, ring.as_str())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _connection = silent.accept().unwrap();
    let lines = BufReader::new(running.stderr.take().unwrap()).lines();
    let mut lines = lines.map(Result::unwrap);
    // It gives up on the database after some seconds, and then the lines end.
    let said = lines.any(|line| line.contains("Setting up the database"));
    running.kill().unwrap();
    running.wait().unwrap();
    assert!(said);
}

#[test]
fn serve_says_all_that_is_missing_or_wrong_at_once() {
    let said = serve_refused(&[]);
    assert!(said.contains("3 settings are missing or wrong"), "{said}");
    for setting in ["DATABASE_URL", "KEY_RING", "PUBLIC_ADDRESS"] {
        assert!(
            said.contains(&format!("Set HALLKEEP_{setting}"))
                || said.contains("set HALLKEEP_KEY_RING_FILE")
        );
        assert!(said.contains(&format!("HALLKEEP_{setting}_FILE")), "{said}");
    }
    // What is given and wrong is not shown: it can be a secret in the wrong place.
    let said = serve_refused(&[
        ("HALLKEEP_DATABASE_URL", "postgres://hunter2@localhost/a"),
        ("HALLKEEP_DATABASE_URL_FILE", "/hunter2"),
        ("HALLKEEP_KEY_RING", "hunter2"),
        ("HALLKEEP_PUBLIC_ADDRESS", "http://hunter2.example.com"),
        ("HALLKEEP_LISTEN", "hunter2"),
        ("HALLKEEP_DATABASE_CONNECTIONS", "hunter2"),
        ("HALLKEEP_OPEN_CONNECTIONS", "hunter2"),
        ("HALLKEEP_PROXIES", "10.0.0.5, hunter2"),
        ("HALLKEEP_OUTGOING_NETWORKS", "10.0.0.0/8,hunter2"),
        ("HALLKEEP_PROGRAM_NETWORKS", "hunter2"),
    ]);
    for code in [
        "9 settings",
        "[proxies_wrong]",
        "[outgoing_networks_wrong]",
        "[program_networks_wrong]",
        "[database_connections_wrong]",
        "[open_connections_wrong]",
        "[setting_given_twice]",
        "[key_ring_",
        "[public_address_wrong]",
        "[listen_wrong]",
    ] {
        assert!(said.contains(code), "{code} {said}");
    }
    assert!(!said.contains("hunter2"), "{said}");
    let said = serve_refused(&[
        ("HALLKEEP_DATABASE_URL_FILE", "/none/hunter2"),
        ("HALLKEEP_LISTEN_FILE", "/none"),
    ]);
    assert_eq!(said.matches("[setting_unreadable]").count(), 2, "{said}");
    assert!(!said.contains("hunter2"), "{said}");
    for (number, taken) in [("7", false), ("8", true), ("1000", true), ("1001", false)] {
        let said = serve_refused(&[("HALLKEEP_DATABASE_CONNECTIONS", number)]);
        let wrong = said.contains("Give a number from 8 to 1000, or leave it out for 20.");
        assert_eq!(wrong, !taken, "{said}");
    }
}

#[tokio::test]
async fn every_setting_is_read_from_a_file_or_a_flag() {
    let database = TestDatabase::create().await;
    let folder = folder();
    let ring = KeyRing::new_line().unwrap();
    let url = database.url();
    let mut serve = Command::new(env!("CARGO_BIN_EXE_hallkeep"));
    for (name, content) in [
        ("HALLKEEP_DATABASE_URL", url.as_str()),
        ("HALLKEEP_KEY_RING", ring.as_str()),
        ("HALLKEEP_DATABASE_CONNECTIONS", "8"),
        ("HALLKEEP_OPEN_CONNECTIONS", "150"),
        ("HALLKEEP_PROXIES", "10.0.0.5\n10.1.0.0/16"),
        ("HALLKEEP_OUTGOING_NETWORKS", "10.20.0.0/16"),
        ("HALLKEEP_PROGRAM_NETWORKS", "10.21.0.0/16"),
        ADDRESS,
        LISTEN,
    ] {
        let file = folder.path().join(name);
        // As an editor leaves it, with a line break at the end.
        std::fs::write(&file, format!("{content}\n")).unwrap();
        std::fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
        serve.env(format!("{name}_FILE"), file);
        // What compose files make of a variable that is not set.
        serve.env(name, "");
    }
    serve.env("HALLKEEP_LOG_FORMAT", "json");
    let (log, _) = serve_and_stop(&mut serve);
    assert!(
        log.contains("Up to 150 connections can be open at once"),
        "{log}"
    );
    for line in log.lines() {
        let line: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(line["level"].is_string(), "{line}");
    }

    let mut serve = Command::new(env!("CARGO_BIN_EXE_hallkeep"));
    serve.env(KeyRing::VARIABLE, ring.as_str());
    let out = serve
        .args(["serve", "--database-url", &url, "--listen", "192.0.2.1:1"])
        .args(["--public-address", ADDRESS.1])
        .output()
        .unwrap();
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(said.contains("[listen_failed]"), "{said}");
}

#[tokio::test]
async fn an_installation_does_not_start_at_another_address() {
    let database = TestDatabase::create().await;
    let url = database.url();
    assert!(migrate(&[], &url).status.success());
    database
        .run("INSERT INTO issuers (id, origin, passkey_domain) VALUES (gen_random_uuid(), 'https://first.example.com', 'first.example.com')")
        .await;
    let ring = KeyRing::new_line().unwrap();
    let mut settings = [
        ("HALLKEEP_DATABASE_URL", url.as_str()),
        (KeyRing::VARIABLE, ring.as_str()),
        ADDRESS,
        LISTEN,
    ];
    let said = serve_refused(&settings);
    assert!(said.contains("[public_address_changed]"), "{said}");
    assert!(said.contains("https://first.example.com"));
    settings[2].1 = "https://first.example.com/";
    let mut serve = Command::new(env!("CARGO_BIN_EXE_hallkeep"));
    let (_, said) = serve_and_stop(serve.envs(settings));
    assert_eq!(said.trim(), "Hallkeep has stopped.");
}

/// The server is another program, and its log has nothing of what a command at the machine ran into.
#[tokio::test]
async fn a_fault_in_a_command_at_the_machine_is_told_with_what_was_logged_of_it() {
    let database = TestDatabase::create().await;
    let mut migrates = Command::new(env!("CARGO_BIN_EXE_hallkeep"));
    let migrates = migrates
        .arg("migrate")
        .env("HALLKEEP_DATABASE_URL", database.url());
    assert!(migrates.status().unwrap().success());
    database
        .run("ALTER TABLE organization_ends RENAME COLUMN taken_back_at TO gone")
        .await;
    let ended = |more: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hallkeep"));
        command.arg("end-organization").args(more);
        let out = command
            .env("HALLKEEP_DATABASE_URL", database.url())
            .output();
        String::from_utf8(out.unwrap().stderr).unwrap()
    };
    let said = ended(&[]);
    let (error, log) = said.split_once("\nThe log:\n").expect(&said);
    assert!(error.contains("[database_refused]"), "{said}");
    assert!(log.contains("state=\"42703\"") && log.contains("at=crates/store/src/"));
    let said: serde_json::Value = serde_json::from_str(&ended(&["--json"])).unwrap();
    assert_eq!(said["code"], "database_refused");
    assert!(said["log"][0].as_str().unwrap().contains("42703"), "{said}");
}
