//! What a tool asks of Hallkeep. It is always a request of the API, so a tool can do nothing that the
//! API does not allow whoever calls it, and approval, limits and the audit log hold for it as for the
//! command.

use serde_json::{Value, json};

use crate::requests::{in_tools, with_tools};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Delete,
}

/// A request inside the caller's organization.
#[derive(Clone, Debug)]
pub struct Ask {
    pub method: Method,
    /// Each part as it is, not encoded.
    pub path: Vec<String>,
    pub query: Vec<(&'static str, String)>,
    pub body: Option<Value>,
}

impl Ask {
    fn new<const N: usize>(method: Method, path: [&str; N]) -> Self {
        Self {
            method,
            path: path.map(str::to_owned).to_vec(),
            query: Vec::new(),
            body: None,
        }
    }

    pub fn get<const N: usize>(path: [&str; N]) -> Self {
        Self::new(Method::Get, path)
    }

    pub fn post<const N: usize>(path: [&str; N], body: Value) -> Self {
        Self {
            body: Some(body),
            ..Self::new(Method::Post, path)
        }
    }

    pub fn delete<const N: usize>(path: [&str; N]) -> Self {
        Self::new(Method::Delete, path)
    }

    /// Without a value it is not sent.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: Option<impl Into<String>>) -> Self {
        self.query.extend(value.map(|value| (name, value.into())));
        self
    }
}

/// Why there is no answer to what was asked. Each is the API's own object.
#[derive(Clone, Debug, PartialEq)]
pub enum NotDone {
    /// A person has to allow it first.
    Waits(Value),
    /// With `code`, `detail`, `fix` and perhaps `faults`.
    Refused(Value),
}

impl NotDone {
    pub(crate) fn refused(code: &str, detail: impl Into<String>, fix: impl Into<String>) -> Self {
        Self::Refused(json!({ "code": code, "detail": detail.into(), "fix": fix.into() }))
    }
}

#[derive(Clone, Debug)]
pub struct Answer {
    pub said: Value,
    /// What Hallkeep says beside it, as that a file sets what was changed.
    pub warning: Option<String>,
}

pub trait Asks: Clone + Send + Sync + 'static {
    /// Who calls, as one of the `organizations` of `GET /api/v1/me`.
    fn me(&self) -> impl Future<Output = Result<Value, NotDone>> + Send;

    fn send(&self, ask: Ask) -> impl Future<Output = Result<Answer, NotDone>> + Send;
}

/// Sends what a tool asks. A name from a model becomes a part of an address, where `..` or nothing would
/// mean another one.
pub(crate) async fn change<A: Asks>(asks: &A, ask: Ask) -> Result<Answer, NotDone> {
    let is_name = |part: &String| {
        let mut letters = part.bytes();
        !part.is_empty() && letters.all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    if ask.path.iter().all(is_name) {
        let mut done = asks.send(ask).await;
        // Here, where every answer comes by, its sentences are put in the words of these tools.
        match &mut done {
            Ok(answer) => {
                in_tools(&mut answer.said);
                answer.warning = answer.warning.as_deref().map(with_tools);
            }
            Err(NotDone::Waits(said) | NotDone::Refused(said)) => in_tools(said),
        }
        done
    } else {
        // It is not repeated: it can be a secret, given in the wrong place.
        Err(NotDone::refused(
            "value_wrong",
            "What was given is neither a short name nor an id. Nothing was sent.",
            "Give one of the two, as what_is_here shows it. A title is not a short name.",
        ))
    }
}

pub(crate) async fn ask<A: Asks>(asks: &A, sent: Ask) -> Result<Value, NotDone> {
    change(asks, sent).await.map(|answer| answer.said)
}
