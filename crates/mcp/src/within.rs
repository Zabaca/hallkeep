//! The tools' way to the API when both are one program: the API's own routes, called with who it is that
//! asks. Nothing is skipped by it, because it goes in at the same door as a request from outside.

use std::fmt::Write;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use hallkeep_core::marks::KEEPS_MARKS;
use hallkeep_core::{CameFrom, WithKey};
use serde_json::Value;
use tower_service::Service;

use crate::asks::{Answer, Ask, Asks, Method, NotDone};

/// Far more than the API answers with at once.
const LONGEST: usize = 16 * 1024 * 1024;

#[derive(Clone)]
pub struct Within {
    pub api: Router,
    pub key: WithKey,
    pub from: Option<CameFrom>,
}

/// As a part of an address or a value in it.
fn encoded(into: &mut String, text: &str) {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            into.push(char::from(byte));
        } else {
            let _ = write!(into, "%{byte:02X}");
        }
    }
}

fn failed() -> NotDone {
    NotDone::refused(
        "not_answered",
        "Hallkeep could not answer this, and it is not known whether it was done.",
        "Look with what_is_here or search_log whether it was done, before you try again.",
    )
}

impl Within {
    async fn call(
        &self,
        method: Method,
        at: String,
        body: Option<&Value>,
    ) -> Result<Answer, NotDone> {
        let method = match method {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
        };
        let mut request = Request::builder()
            .method(method)
            .uri(at)
            .header(KEEPS_MARKS, "1")
            .extension(self.key);
        if let Some(from) = self.from {
            request = request.extension(from);
        }
        if body.is_some() {
            request = request.header(header::CONTENT_TYPE, "application/json");
        }
        let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
        let request = request.body(body).map_err(|_| failed())?;
        let Ok(answer) = self.api.clone().call(request).await;
        let status = answer.status();
        let warning = answer.headers().get("hallkeep-warning");
        let warning = warning
            .and_then(|warning| warning.to_str().ok())
            .map(str::to_owned);
        let body = to_bytes(answer.into_body(), LONGEST).await;
        let body = body.map_err(|_| failed())?;
        let said = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).map_err(|_| failed())?
        };
        match status {
            StatusCode::ACCEPTED => Err(NotDone::Waits(said)),
            status if status.is_success() => Ok(Answer { said, warning }),
            _ => Err(NotDone::Refused(said)),
        }
    }
}

impl Asks for Within {
    async fn me(&self) -> Result<Value, NotDone> {
        let me = self
            .call(Method::Get, "/api/v1/me".to_owned(), None)
            .await?;
        me.said
            .pointer("/organizations/0")
            .cloned()
            .ok_or_else(failed)
    }

    async fn send(&self, ask: Ask) -> Result<Answer, NotDone> {
        let me = self.me().await?;
        let organization = me
            .pointer("/id")
            .and_then(Value::as_str)
            .ok_or_else(failed)?;
        let mut at = format!("/api/v1/organizations/{organization}");
        for part in &ask.path {
            at.push('/');
            encoded(&mut at, part);
        }
        for (place, (name, value)) in ask.query.iter().enumerate() {
            let _ = write!(at, "{}{name}=", if place == 0 { '?' } else { '&' });
            encoded(&mut at, value);
        }
        self.call(ask.method, at, ask.body.as_ref()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_in_a_value_changes_the_address() {
        let mut at = String::new();
        encoded(&mut at, "a/../b?c=d&e#f é%2F\r\n");
        assert_eq!(at, "a%2F..%2Fb%3Fc%3Dd%26e%23f%20%C3%A9%252F%0D%0A");
    }
}
