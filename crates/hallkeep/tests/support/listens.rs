//! An app that is told when a sign-in to it ended.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;

/// Where an app is told that a sign-in to it ended.
pub struct Listens {
    pub address: String,
    pub told: Arc<Mutex<Vec<String>>>,
    pub is_down: Arc<AtomicBool>,
}

impl Listens {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/signed-out", listener.local_addr().unwrap());
        let told = Arc::<Mutex<Vec<String>>>::default();
        let is_down = Arc::<AtomicBool>::default();
        let (heard, down) = (told.clone(), is_down.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut from = BufReader::new(&stream);
                let mut long = 0;
                loop {
                    let mut line = String::new();
                    if from.read_line(&mut line).unwrap_or_default() == 0 || line.trim().is_empty()
                    {
                        break;
                    }
                    let line = line.to_ascii_lowercase();
                    if let Some(value) = line.strip_prefix("content-length:") {
                        long = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; long];
                from.read_exact(&mut body).unwrap();
                let status = if down.load(Ordering::SeqCst) {
                    503
                } else {
                    heard.lock().unwrap().push(String::from_utf8(body).unwrap());
                    200
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
        });
        Self {
            address,
            told,
            is_down,
        }
    }

    /// The sign-ins that it was told have ended.
    pub fn ended(&self) -> Vec<String> {
        let told = self.told.lock().unwrap();
        let tokens = told
            .iter()
            .map(|body| body.strip_prefix("logout_token=").unwrap());
        tokens.map(|token| claim(token, "sid")).collect()
    }
}

/// What a signed token says, as far as the app reads it. That it is signed is held elsewhere.
pub fn claim(token: &str, name: &str) -> String {
    let body = token.split('.').nth(1).unwrap();
    let body: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body).unwrap()).unwrap();
    body[name].as_str().unwrap().to_owned()
}
