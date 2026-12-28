//! A form with a sum before it, for the browser's tests and for trying it by hand. It is no part of the program.
//!
//! `cargo run -p hallkeep-sign-up --example page` says where it listens. What is sent is told as text.

use std::collections::HashSet;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{ConnectInfo, Form, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use hallkeep_core::{AppId, CameFrom};
use hallkeep_keys::KeyRing;
use hallkeep_sign_up::{SCRIPT, Sent, Spends, Sum};
use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;

/// The same as the sign-in pages have, in crates/signin/src/problem.rs.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

const PAGE: &str = r#"<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>Sign up</title>
<h1>Sign up</h1>
<form method="post" action="/sent" data-sum="/sum">
  <p><label>Email address <input name="address" type="email" required autocomplete="email"></label>
  <input type="hidden" name="sum"><input type="hidden" name="answer">
  <p><button>Continue</button>
  <p role="status" data-sum-says></p>
  <div data-sum-without>
    <p>Your browser could not do the small sum that keeps programs away. You can go on without it.
    <p><button name="without" value="yes">Continue without it</button>
  </div>
</form>
<script src="/sum.js"></script>"#;

struct Page {
    ring: KeyRing,
    app: AppId,
    spent: Mutex<HashSet<Uuid>>,
}

impl Spends for Page {
    type Error = Infallible;

    async fn spend(&self, sum: Uuid, _until: OffsetDateTime) -> Result<bool, Infallible> {
        let mut spent = self
            .spent
            .lock()
            .unwrap_or_else(|broken| broken.into_inner());
        Ok(spent.insert(sum))
    }
}

#[derive(Deserialize)]
struct SignUp {
    address: String,
    sum: String,
    answer: String,
}

async fn sent(
    State(page): State<Arc<Page>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    Form(form): Form<SignUp>,
) -> String {
    let answer = match Sent::of(&form.sum, &form.answer) {
        Sent::Nothing => return format!("without a sum: {}", form.address),
        Sent::Answer(answer) => answer,
    };
    let from = Some(CameFrom(from.ip()));
    let judged = match answer.judge(&page.ring, page.app, from, OffsetDateTime::now_utc()) {
        Ok(right) => {
            let Ok(spent) = right.spend(&*page).await;
            spent
        }
        Err(fault) => Err(fault),
    };
    match judged {
        Ok(_worked) => format!("worked out: {}", form.address),
        Err(fault) => format!("{}: {fault}", fault.code()),
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let page = Arc::new(Page {
        ring: KeyRing::parse(&KeyRing::new_line()?)?,
        app: AppId::from_uuid(Uuid::from_u128(1)),
        spent: Mutex::default(),
    });
    let sum = async |State(page): State<Arc<Page>>, ConnectInfo(from): ConnectInfo<SocketAddr>| {
        let from = Some(CameFrom(from.ip()));
        let sum = Sum::new(&page.ring, page.app, from, OffsetDateTime::now_utc());
        let sum = sum.map_err(|_| "no sum could be made")?;
        Ok::<_, &str>(([(CACHE_CONTROL, "no-store")], Json(sum)).into_response())
    };
    let form = async || ([(CONTENT_SECURITY_POLICY, POLICY)], Html(PAGE));
    let script = async || ([(CONTENT_TYPE, "text/javascript")], SCRIPT);
    let pages = Router::new()
        .route("/", get(form))
        .route("/sent", post(sent))
        .route("/sum", get(sum))
        .route("/sum.js", get(script))
        .with_state(page);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    println!("http://localhost:{}", listener.local_addr()?.port());
    axum::serve(
        listener,
        pages.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
