//! The key ring and the signing keys changed while people sign in, with two copies of the program and something in
//! front that sends each request to one that is there. Nobody notices (ticket 53b).

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;
#[path = "../src/mail/test_server.rs"]
mod test_server;
mod two_copies;

use hallkeep_keys::KeyRing;
use support::Server;
use test_server::{Answers, Security, TestServer};
use two_copies::Running;

/// Two copies that have this key ring.
async fn start(ring: &str) -> Running {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let mut server = Server::start_with(Some(mail.port)).await;
    server.stop();
    // Nothing was sealed yet but the mark of its ring key.
    server.database.run("DELETE FROM key_ring_checks").await;
    server.give_ring(ring);
    server.start_again();
    Running::start(server, mail, false).await
}

/// As `hallkeep key-ring new` says it: first above the last line in every copy, then at the end in every copy.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_newer_ring_key_comes_while_people_sign_in() {
    let (old, new) = (KeyRing::new_line().unwrap(), KeyRing::new_line().unwrap());
    let mut running = start(&old).await;
    let marks = "SELECT count(*) FROM key_ring_checks";
    running.restart_each(&format!("{}{}", *new, *old)).await;
    assert_eq!(running.value(marks).await, "1");
    running.restart_each(&format!("{}{}", *old, *new)).await;
    // From here on the newer one seals.
    assert_eq!(running.value(marks).await, "2");
    running.ends().await;
}

/// Its whole way: the next key is published, signs, and the one before is taken out. Each copy looks within the
/// hour and there are days between the steps, so here each step is brought near and both look.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn signing_keys_change_while_people_sign_in() {
    let ring = KeyRing::new_line().unwrap();
    let mut running = start(&ring).await;
    let keys = "SELECT string_agg(state, ' ' ORDER BY id) FROM signing_keys";
    assert_eq!(running.value(keys).await, "active");
    for (sooner, then) in [("83 days", "active next"), ("7 days", "retired active")] {
        let moved = format!("UPDATE signing_keys SET since = since - interval '{sooner}'");
        running.server.database.run(moved).await;
        running.restart_each(&ring).await;
        assert_eq!(running.value(keys).await, then);
    }
    running.ends().await;
}
