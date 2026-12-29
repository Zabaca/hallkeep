//! The requests to a Hallkeep, and what comes back in the place of an answer.

use std::collections::HashSet;
use std::error::Error;
use std::io::Write;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use reqwest::header::{CONTENT_TYPE, HeaderName, HeaderValue, LOCATION, RETRY_AFTER};
use reqwest::redirect::Policy;
use reqwest::{Method, Response, StatusCode, Url};
use serde_json::{Value, json};

use crate::place::Found;
use crate::problem::{Exit, Problem};
use crate::run::ALL;
use crate::shown::{clean, text};

/// Longer than Hallkeep takes to give up by itself.
const PATIENCE: Duration = Duration::from_secs(30);
/// For an answer without an end that is known, such as the whole audit log.
const LONG_PATIENCE: Duration = Duration::from_secs(60 * 60);
const TO_CONNECT: Duration = Duration::from_secs(10);
/// How long to wait when there were too many requests, and how often. A refused one did nothing.
const LONGEST_WAIT: u64 = 10;
const TRIES: u8 = 4;

/// The most that one answer lists.
const PART: usize = 200;
/// The most that is read of one answer. The longest that Hallkeep gives, a full part of a list, is far
/// below it.
const LONGEST_ANSWER: usize = 32 * 1024 * 1024;

pub struct Server {
    http: reqwest::Client,
    base: Url,
    key: HeaderValue,
    /// Who the key is for, and in which organization.
    pub me: Value,
    organization: String,
    /// What it says beside an answer, as that a file sets what was changed.
    warning: OnceLock<String>,
    /// The changes that it has done for this command.
    done: Mutex<Vec<Value>>,
}

/// A request inside the organization.
pub struct Ask<'a> {
    method: Method,
    path: Vec<&'a str>,
    query: Vec<(&'a str, String)>,
    headers: Vec<(&'static str, String)>,
    body: Option<Value>,
    /// What to do when it is not known whether it was done.
    if_lost: &'static str,
}

impl<'a> Ask<'a> {
    fn new(method: Method, path: &[&'a str]) -> Self {
        Self {
            method,
            path: path.to_vec(),
            query: Vec::new(),
            headers: Vec::new(),
            body: None,
            if_lost: "Look whether it was done before you try again.",
        }
    }

    pub fn get(path: &[&'a str]) -> Self {
        Self::new(Method::GET, path)
    }

    pub fn post(path: &[&'a str], body: Value) -> Self {
        Self {
            body: Some(body),
            ..Self::new(Method::POST, path)
        }
    }

    pub fn put(path: &[&'a str], body: Value) -> Self {
        Self {
            body: Some(body),
            ..Self::new(Method::PUT, path)
        }
    }

    pub fn patch(path: &[&'a str], body: Value) -> Self {
        Self {
            body: Some(body),
            ..Self::new(Method::PATCH, path)
        }
    }

    pub fn delete(path: &[&'a str]) -> Self {
        Self::new(Method::DELETE, path)
    }

    fn changes(&self) -> bool {
        self.method != Method::GET
    }

    /// For what can be sent again without harm, with what to say about it.
    pub fn again(mut self, if_lost: &'static str) -> Self {
        self.if_lost = if_lost;
        self
    }

    /// Without a value it is not sent.
    pub fn with(mut self, name: &'a str, value: Option<impl Into<String>>) -> Self {
        self.query.extend(value.map(|value| (name, value.into())));
        self
    }

    /// For what goes on to a model: what others chose is marked in the sentences of the answer.
    pub fn keeping_marks(mut self) -> Self {
        self.headers
            .push((hallkeep_mcp::KEEPS_MARKS, "1".to_owned()));
        self
    }

    /// For what the server does only once for each key, whether one is given or not.
    pub fn once(mut self, key: Option<&str>) -> Self {
        self.if_lost = match key {
            Some(_) => {
                "Send the same again, with the same --idempotency-key. If it was done, it is not done twice."
            }
            None => {
                "Look whether it was done before you try again. With an --idempotency-key from the start, sending the same again is safe."
            }
        };
        let key = key.map(|key| ("idempotency-key", key.to_owned()));
        self.headers.extend(key);
        self
    }

    pub fn if_version(mut self, version: Option<i64>) -> Self {
        let version = version.map(|version| ("if-match", format!("\"{version}\"")));
        self.headers.extend(version);
        self
    }
}

impl Server {
    /// Finds out who the key is for, which also says whether a Hallkeep is there at all.
    pub async fn meet(found: &Found) -> Result<Self, Problem> {
        let mut http = reqwest::Client::builder()
            // The key goes to the server that was named, and nowhere it sends us on to.
            .redirect(Policy::none())
            .timeout(PATIENCE)
            .connect_timeout(TO_CONNECT)
            .user_agent(concat!("hallkeep/", env!("CARGO_PKG_VERSION")));
        if found.server.scheme() == "http" {
            // A proxy would read it.
            http = http.no_proxy();
        }
        let http = http.build().map_err(|error| {
            Problem::new(
                Exit::Failed,
                "http_failed",
                format!(
                    "This machine cannot make a secure connection: {}.",
                    cause(&error)
                ),
                "Check that it has the certificates of the usual authorities installed.",
            )
        })?;
        let mut key = HeaderValue::from_str(&format!("Bearer {}", found.key)).map_err(|_| {
            Problem::new(
                Exit::Key,
                "key_malformed",
                "The key has characters in it that no key has.",
                "Copy it again, from hk_key_ to its end.",
            )
        })?;
        key.set_sensitive(true);
        let server = Self {
            http,
            base: found.server.clone(),
            key,
            me: Value::Null,
            organization: String::new(),
            warning: OnceLock::new(),
            done: Mutex::default(),
        };
        server.met_again().await
    }

    /// The same server for another command: nothing was done yet, and it said nothing.
    pub fn anew(&self) -> Self {
        Self {
            http: self.http.clone(),
            base: self.base.clone(),
            key: self.key.clone(),
            me: self.me.clone(),
            organization: self.organization.clone(),
            warning: OnceLock::new(),
            done: Mutex::default(),
        }
    }

    /// With who the key is for now.
    pub async fn met_again(&self) -> Result<Self, Problem> {
        let mut server = self.anew();
        let me = server.send(server.at(&["me"]), &Ask::get(&[])).await?;
        let mine = me.pointer("/organizations/0").cloned();
        let mine = mine.ok_or_else(|| server.not_hallkeep("something else"))?;
        server.organization = text(&mine, "/id");
        server.me = mine;
        Ok(server)
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.get().map(String::as_str)
    }

    /// What it answers to a request inside the organization.
    pub async fn ask(&self, ask: Ask<'_>) -> Result<Value, Problem> {
        let answer = self.send(self.url(&ask), &ask).await;
        answer.map_err(|problem| {
            let done = self.done.lock().unwrap_or_else(PoisonError::into_inner);
            problem.after(&done, self.warning())
        })
    }

    /// Where something inside the organization is.
    fn url(&self, ask: &Ask<'_>) -> Url {
        let mut path = vec!["organizations", &self.organization];
        path.extend(&ask.path);
        let mut url = self.at(&path);
        if !ask.query.is_empty() {
            url.query_pairs_mut().extend_pairs(&ask.query);
        }
        url
    }

    /// Writes an answer in lines as it comes, and gives how many there were. When it does not come
    /// whole that is an error.
    pub async fn lines(&self, ask: Ask<'_>, to: &mut impl Write) -> Result<usize, Problem> {
        let mut response = self.answer(self.url(&ask), &ask, LONG_PATIENCE).await?;
        let kind = response.headers().get(CONTENT_TYPE);
        let in_lines = kind.is_some_and(|kind| kind == "application/x-ndjson");
        if !in_lines {
            // A problem, or something that is no Hallkeep.
            self.read(response, &ask).await?;
            return Err(self.not_hallkeep("something that is not in lines"));
        }
        let mut lines = 0;
        while let Some(part) = response.chunk().await.transpose() {
            let part = part.map_err(|error| self.no_answer(&error, &ask))?;
            lines += part.iter().filter(|byte| **byte == b'\n').count();
            to.write_all(&part).map_err(|error| {
                Problem::new(
                    Exit::Failed,
                    "file_not_written",
                    format!("The file could not be written: {error}."),
                    "Make room, or name a file elsewhere, then do this again.",
                )
            })?;
        }
        Ok(lines)
    }

    /// The whole of a list, or its first `most`, in the form of one answer.
    pub async fn list<'a>(&self, ask: impl Fn() -> Ask<'a>, most: usize) -> Result<Value, Problem> {
        let mut items = Vec::new();
        let mut next: Option<String> = None;
        let mut seen = HashSet::new();
        loop {
            let part = (most - items.len()).min(PART);
            let ask = ask()
                .with("limit", Some(part.to_string()))
                .with("after", next.take());
            let answer = self.ask(ask).await;
            let mut answer = answer.map_err(|problem| match most {
                ALL => problem.without_a_limit(),
                _ => problem,
            })?;
            let Some(Value::Array(some)) = answer.get_mut("items").map(Value::take) else {
                return Err(self.not_hallkeep("something that is no list"));
            };
            let nothing = some.is_empty();
            items.extend(some);
            next = answer
                .get("next")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if next.is_none() || nothing || items.len() >= most {
                return Ok(json!({ "items": items, "next": next }));
            }
            if !next.iter().all(|next| seen.insert(next.clone())) {
                return Err(self.not_hallkeep("a list that goes round in a circle"));
            }
        }
    }

    fn at(&self, path: &[&str]) -> Url {
        let mut url = self.base.clone();
        if let Ok(mut parts) = url.path_segments_mut() {
            parts.clear().extend(["api", "v1"]).extend(path);
        }
        url
    }

    async fn send(&self, url: Url, ask: &Ask<'_>) -> Result<Value, Problem> {
        let response = self.answer(url, ask, PATIENCE).await?;
        self.read(response, ask).await
    }

    async fn answer(
        &self,
        url: Url,
        ask: &Ask<'_>,
        patience: Duration,
    ) -> Result<Response, Problem> {
        let mut tries = 1;
        loop {
            let mut request = self
                .http
                .request(ask.method.clone(), url.clone())
                .timeout(patience)
                .header("authorization", self.key.clone())
                .header("accept", "application/json, application/problem+json");
            for (name, value) in &ask.headers {
                // Anything else is for the server to refuse, with the reason.
                let value = HeaderValue::from_bytes(value.as_bytes());
                request = request.header(*name, value.unwrap_or(HeaderValue::from_static("")));
            }
            if let Some(body) = &ask.body {
                request = request.json(body);
            }
            let sent = request.send().await;
            let response = sent.map_err(|error| self.no_answer(&error, ask))?;
            if response.status() == StatusCode::TOO_MANY_REQUESTS
                && tries < TRIES
                && let Some(wait) = wait(&response)
            {
                tries += 1;
                tokio::time::sleep(wait).await;
                continue;
            }
            return Ok(response);
        }
    }

    async fn read(&self, mut response: Response, ask: &Ask<'_>) -> Result<Value, Problem> {
        let status = response.status();
        let header = |name| {
            let value = response.headers().get(name);
            value.and_then(|value| value.to_str().ok()).map(clean)
        };
        if status.is_redirection() {
            let to = header(LOCATION).unwrap_or_else(|| "another address".to_owned());
            return Err(Problem::new(
                Exit::Failed,
                "server_sends_on",
                format!(
                    "{} sends on to {to}, and the key does not follow.",
                    self.shown()
                ),
                "If Hallkeep is there, give that address as the server.",
            ));
        }
        if let Some(warning) = header(HeaderName::from_static("hallkeep-warning")) {
            // A command that changes several things changes them of one thing, so the first says it all.
            self.warning.get_or_init(|| warning);
        }
        let kind = header(CONTENT_TYPE).unwrap_or_else(|| "nothing it names".to_owned());
        let mut body = Vec::new();
        while let Some(part) = response.chunk().await.transpose() {
            body.extend(part.map_err(|error| {
                if !(status.is_success() && kind == "application/json" && ask.changes()) {
                    return self.no_answer(&error, ask);
                }
                self.was_done(ask);
                Problem::new(
                    Exit::Failed,
                    "answer_lost",
                    format!(
                        "This was done, and the answer of {} broke off: {}.",
                        self.shown(),
                        cause(&error)
                    ),
                    "Do not send it again. Look at what is there now. A new key or secret that was in the answer is lost: make another.",
                )
            })?);
            if body.len() > LONGEST_ANSWER {
                return Err(self.not_hallkeep("more than any answer of Hallkeep has"));
            }
        }
        let answer = serde_json::from_slice(&body).ok();
        if status == StatusCode::ACCEPTED {
            let waits = answer.filter(|said: &Value| said.get("approval").is_some());
            return Err(match waits {
                Some(said) => Problem::waits(said),
                None => self.not_hallkeep(&format!("{kind}, with the status 202")),
            });
        }
        if status.is_success() {
            let answer = answer.filter(Value::is_object);
            if answer.is_some() && ask.changes() {
                self.was_done(ask);
            }
            answer
        } else {
            if let Some(problem) =
                answer.and_then(|said| Problem::from_server(status.as_u16(), said))
            {
                return Err(problem);
            }
            None
        }
        .ok_or_else(|| self.not_hallkeep(&format!("{kind}, with the status {}", status.as_u16())))
    }

    fn was_done(&self, ask: &Ask<'_>) {
        let one = json!({ "method": ask.method.as_str(), "path": self.url(ask).path() });
        let mut done = self.done.lock().unwrap_or_else(PoisonError::into_inner);
        done.push(one);
    }

    fn shown(&self) -> String {
        self.base.origin().ascii_serialization()
    }

    fn not_hallkeep(&self, what: &str) -> Problem {
        Problem::new(
            Exit::Failed,
            "not_hallkeep",
            format!(
                "{} answers, and not as Hallkeep does. It sent {what}.",
                self.shown()
            ),
            "Check the server's address. If Hallkeep is behind a proxy, the proxy may have answered: it has to pass on everything under /api.",
        )
    }

    fn no_answer(&self, error: &reqwest::Error, ask: &Ask<'_>) -> Problem {
        let shown = self.shown();
        if error.is_connect() {
            return Problem::new(
                Exit::Later,
                "server_unreachable",
                format!("{shown} could not be reached: {}.", cause(error)),
                "Nothing was done. Check the address, and whether Hallkeep runs there.",
            );
        }
        if !ask.changes() {
            return Problem::new(
                Exit::Later,
                "answer_lost",
                format!("The answer of {shown} did not arrive: {}.", cause(error)),
                "This was only a question, so ask it again.",
            );
        }
        Problem::new(
            Exit::Failed,
            "answer_lost",
            format!(
                "The answer of {shown} did not arrive ({}), so this may or may not have been done.",
                cause(error)
            ),
            ask.if_lost,
        )
    }
}

fn wait(response: &Response) -> Option<Duration> {
    let after = response.headers().get(RETRY_AFTER)?.to_str().ok()?;
    let after: u64 = after.parse().ok()?;
    if after > LONGEST_WAIT {
        return None;
    }
    Some(Duration::from_secs(after.max(1)))
}

/// What lies at the bottom of an error, which is what someone can do something about.
fn cause(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        return "it took too long".to_owned();
    }
    let mut cause: &dyn Error = error;
    while let Some(deeper) = cause.source() {
        cause = deeper;
    }
    clean(cause.to_string().trim_end_matches('.'))
}
