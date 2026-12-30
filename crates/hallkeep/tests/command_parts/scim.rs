//! An app that has `Users` by SCIM 2.0, on this machine, as far as these tests need one.

#![allow(dead_code, reason = "each file of tests uses a part of it")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

pub const TOKEN: &str = "a-token-of-the-app";

pub struct ScimApp {
    pub address: String,
    accounts: Arc<Mutex<Vec<Value>>>,
    is_down: Arc<AtomicBool>,
    turned_away: Arc<AtomicUsize>,
}

impl ScimApp {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/scim/v2", listener.local_addr().unwrap());
        let accounts = Arc::<Mutex<Vec<Value>>>::default();
        let is_down = Arc::<AtomicBool>::default();
        let turned_away = Arc::<AtomicUsize>::default();
        let (theirs, down, away) = (accounts.clone(), is_down.clone(), turned_away.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (accounts, down, away) = (theirs.clone(), down.clone(), away.clone());
                std::thread::spawn(move || {
                    if down.load(Ordering::SeqCst) {
                        away.fetch_add(1, Ordering::SeqCst);
                    }
                    answer(&stream.unwrap(), &accounts, &down);
                });
            }
        });
        Self {
            address,
            accounts,
            is_down,
            turned_away,
        }
    }

    /// From then on it says of everything that it cannot, as an app that is down.
    pub fn goes_down(&self) {
        self.is_down.store(true, Ordering::SeqCst);
    }

    /// How often it was asked while it was down.
    pub fn turned_away(&self) -> usize {
        self.turned_away.load(Ordering::SeqCst)
    }

    /// The accounts as they stand in the app.
    pub fn accounts(&self) -> Vec<Value> {
        self.accounts.lock().unwrap().clone()
    }

    /// As somebody in the app makes it.
    pub fn has(&self, id: &str, user_name: &str, addresses: &[&str]) {
        let emails: Vec<_> = addresses
            .iter()
            .map(|one| json!({ "value": one }))
            .collect();
        self.accounts.lock().unwrap().push(json!({
            "id": id, "userName": user_name, "displayName": user_name, "active": true, "emails": emails,
        }));
    }
}

fn answer(mut stream: &TcpStream, accounts: &Mutex<Vec<Value>>, is_down: &AtomicBool) {
    let mut from = BufReader::new(stream);
    let mut first = String::new();
    if from.read_line(&mut first).unwrap_or_default() == 0 {
        return;
    }
    let (mut long, mut is_known) = (0, false);
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).unwrap_or_default() == 0 || line.trim().is_empty() {
            break;
        }
        let line = line.to_ascii_lowercase();
        let (name, value) = line.split_once(':').unwrap_or_default();
        match name {
            "content-length" => long = value.trim().parse().unwrap(),
            "authorization" => is_known = value.trim() == format!("bearer {TOKEN}"),
            _ => {}
        }
    }
    let mut body = vec![0; long];
    from.read_exact(&mut body).unwrap();
    let mut words = first.split(' ');
    let (method, path) = (words.next().unwrap(), words.next().unwrap());
    let (status, said) = if is_down.load(Ordering::SeqCst) {
        (503, json!({}))
    } else if is_known {
        does(method, path, &body, &mut accounts.lock().unwrap())
    } else {
        (401, json!({}))
    };
    let said = said.to_string();
    let _ = write!(
        stream,
        "HTTP/1.1 {status} OK\r\nContent-Type: application/scim+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}",
        said.len()
    );
}

fn does(method: &str, path: &str, body: &[u8], accounts: &mut Vec<Value>) -> (u16, Value) {
    let url = reqwest::Url::parse(&format!("http://app{path}")).unwrap();
    let id = url.path().strip_prefix("/scim/v2/Users").unwrap();
    let id = id.strip_prefix('/');
    let sent: Value = serde_json::from_slice(body).unwrap_or_default();
    let at = id.and_then(|id| accounts.iter().position(|one| one["id"] == id));
    match (method, id, at) {
        ("GET", None, _) => {
            let filter = url.query_pairs().find(|(name, _)| name == "filter");
            let found: Vec<_> = accounts
                .iter()
                .filter(|one| {
                    filter.as_ref().is_none_or(|(_, filter)| {
                        let (name, value) = filter.split_once(" eq ").unwrap();
                        let value = value.trim_matches('"').to_lowercase();
                        let is = |one: &Value| {
                            one.as_str().is_some_and(|one| one.to_lowercase() == value)
                        };
                        match name {
                            "emails.value" => one["emails"]
                                .as_array()
                                .is_some_and(|all| all.iter().any(|one| is(&one["value"]))),
                            name => is(&one[name]),
                        }
                    })
                })
                .collect();
            let list = json!({
                "schemas": ["urn:ietf:params:scim:api:messages:2.0:ListResponse"],
                "totalResults": found.len(), "startIndex": 1, "itemsPerPage": found.len(),
                "Resources": found,
            });
            (200, list)
        }
        ("POST", None, _) => {
            let mut made = sent;
            made["id"] = json!(format!("made-{}", accounts.len()));
            accounts.push(made.clone());
            (201, made)
        }
        ("GET", Some(_), Some(at)) => (200, accounts[at].clone()),
        ("PATCH", Some(_), Some(at)) => {
            for operation in sent["Operations"].as_array().unwrap() {
                if let Some(path) = operation["path"].as_str() {
                    let path = format!("/{}", path.replace('.', "/"));
                    if let Some(there) = accounts[at].pointer_mut(&path) {
                        *there = operation["value"].clone();
                    } else {
                        accounts[at][&path[1..]] = operation["value"].clone();
                    }
                }
            }
            (200, accounts[at].clone())
        }
        _ => (404, json!({ "status": "404" })),
    }
}
