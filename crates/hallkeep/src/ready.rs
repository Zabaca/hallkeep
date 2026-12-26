//! `hallkeep ready`: asks the server that runs on this machine, as a container's health check does.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use hallkeep_keys::NoKeys;

use crate::config::ListenSetting;
use crate::server::unready;

/// Longer than the server itself waits for its database before it says no.
const PATIENCE: Duration = Duration::from_secs(5);
/// More than the server says, whoever it is that answers there.
const LONGEST: u64 = 4096;

pub fn ready(listen: &ListenSetting) -> Result<String, String> {
    let address = listen.alone().map_err(|faults| faults.to_string())?;
    let answer = ask(address).map_err(|error| {
        format!(
            "nothing answers at {address} ({}). Start it with \"hallkeep serve\", and give this command the same HALLKEEP_LISTEN. [not_running]",
            error.kind()
        )
    })?;
    let says = |why| answer.ends_with(unready(why).as_bytes());
    if answer.starts_with(b"HTTP/1.1 200 ") {
        Ok("Hallkeep is ready.".to_owned())
    } else if says(NoKeys::NotYet) {
        Err("Hallkeep is still starting: it makes the key that it signs with, which takes some seconds. If this goes on for a minute, read its log. [starting]".to_owned())
    } else if says(NoKeys::Closed) {
        Err("Hallkeep cannot sign anyone in to an app, because its signing key does not open. Its log says why. When the key ring that the key was sealed with is missing here, put it back and restart Hallkeep. When it is lost for good, see docs/signing-key.md. [signing_key_closed]".to_owned())
    } else if says(NoKeys::Stale) {
        Err("Hallkeep cannot sign anyone in to an app, because it could not read its signing keys for hours. Its log says why. Check that it reaches its database, or restart it. [signing_keys_stale]".to_owned())
    } else {
        Err(format!(
            "what answers at {address} does not say that it is ready. When that is Hallkeep, its database does not answer: see that Postgres runs, and read Hallkeep's log. [not_ready]"
        ))
    }
}

/// An address that stands for every network of this machine leads to this machine too.
fn ask(address: SocketAddr) -> io::Result<Vec<u8>> {
    let mut server = TcpStream::connect_timeout(&address, PATIENCE)?;
    server.set_read_timeout(Some(PATIENCE))?;
    server.write_all(b"GET /readyz HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")?;
    let mut answer = Vec::new();
    server.take(LONGEST).read_to_end(&mut answer)?;
    Ok(answer)
}
