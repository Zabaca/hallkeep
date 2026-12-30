//! Apps to talk to: stand-ins that behave as real ones say they do, and a server that others wrote.

#![cfg(test)]
#![allow(dead_code)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use hallkeep_core::provisioning::{EverybodyStorage, Somebody, Who};
use hallkeep_core::{AppId, MembershipId, OrganizationId, Outage, Storage};
use hallkeep_scim::{
    Answer, App, AppAccount, Changes, Closing, Everybody, ExternalIds, Fault, Listing, Method,
    NotSent, Person, Preview, Profile, Request, Sends, Should, Step, Token, Unclear, Ways,
};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::macros::datetime;
use tokio::sync::Notify;

pub const NOW: OffsetDateTime = datetime!(2026-12-27 12:00 UTC);
pub const TOKEN: &str = "a-token-that-nobody-sees";
const STANDS_AT: &str = "https://app.example.com/scim/v2";

/// An app that a test can also look into and put something in, past SCIM's rules.
pub trait Peer: Sends {
    fn address(&self) -> String;
    fn put_there(&self, account: Value) -> impl Future<Output = String> + Send;
    /// All that the app has, as it is.
    fn all(&self) -> impl Future<Output = Vec<Value>> + Send;
    /// Changes something as somebody in the app would.
    fn alter(&self, id: &str, to: Value) -> impl Future<Output = ()> + Send;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Deletes {
    Yes,
    /// Slack: it says yes and closes the account.
    OnlyCloses,
    No,
}

/// What a stand-in does differently from the standard.
#[derive(Clone, Copy)]
pub struct Quirks {
    /// What a filter can be about.
    pub filters: &'static [&'static str],
    pub needs_all_fields: bool,
    /// The most on one page.
    pub page: usize,
    pub patches: Option<Changes>,
    pub puts: bool,
    pub external_ids: ExternalIds,
    pub keeps_user_name: bool,
    /// An address is one account's alone.
    pub holds_addresses: bool,
    /// Also when that account is closed.
    pub closed_holds: bool,
    pub deletes: Deletes,
    pub ignores_filters: bool,
    pub ignores_pages: bool,
    /// It says yes to closing an account and leaves it open.
    pub closes_nothing: bool,
    /// It answers a change with 204.
    pub says_nothing: bool,
}

pub const STRICT: Quirks = Quirks {
    filters: &["userName", "externalId", "emails.value"],
    needs_all_fields: false,
    page: 100,
    patches: Some(Changes::Patch),
    puts: true,
    external_ids: ExternalIds::Kept,
    keeps_user_name: true,
    holds_addresses: true,
    closed_holds: true,
    deletes: Deletes::Yes,
    ignores_filters: false,
    ignores_pages: false,
    closes_nothing: false,
    says_nothing: false,
};

/// `docs/research/proving-it.md`, section 3, and what docs.slack.dev said on 2026-12-27: nobody is deleted,
/// a closed account holds its address, a user name is made out of what is sent, `externalId` stays as it was
/// and finds nobody, and a filter for the address is called `email`.
pub const LIKE_SLACK: Quirks = Quirks {
    filters: &["userName", "email"],
    page: 10,
    external_ids: ExternalIds::KeptAsMade,
    keeps_user_name: false,
    deletes: Deletes::OnlyCloses,
    ..STRICT
};

/// The same section, and docs.github.com on that day: every field is needed, `externalId` too, one filter
/// for each request and none by address, 30 on a page, PUT erases what is left out.
pub const LIKE_GITHUB: Quirks = Quirks {
    filters: &["userName", "externalId", "id", "displayName"],
    needs_all_fields: true,
    page: 30,
    ..STRICT
};

#[derive(Default)]
struct State {
    accounts: Vec<Map<String, Value>>,
    made: usize,
    writes: usize,
    asked: Vec<String>,
}

pub struct StandIn {
    pub quirks: Quirks,
    state: Mutex<State>,
}

fn answer(status: u16, body: &Value) -> Answer {
    Answer {
        status,
        retry_after: None,
        body: if body.is_null() {
            Vec::new()
        } else {
            body.to_string().into_bytes()
        },
    }
}

fn error(status: u16, kind: &str) -> Answer {
    let schema = "urn:ietf:params:scim:api:messages:2.0:Error";
    let said = json!({ "schemas": [schema], "status": status.to_string(), "scimType": kind, "detail": TOKEN });
    answer(status, &said)
}

fn low(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_lowercase()
}

fn addresses(account: &Map<String, Value>) -> Vec<String> {
    let emails = account.get("emails").and_then(Value::as_array);
    let emails = emails.into_iter().flatten();
    emails.map(|one| low(&one["value"])).collect()
}

fn set(object: &mut Map<String, Value>, path: &str, value: Value) {
    match path.split_once('.') {
        None => _ = object.insert(path.to_owned(), value),
        Some((first, rest)) => {
            let inner = object.entry(first).or_insert_with(|| json!({}));
            set(inner.as_object_mut().unwrap(), rest, value);
        }
    }
}

impl StandIn {
    pub fn new(quirks: Quirks) -> Self {
        Self {
            quirks,
            state: Mutex::default(),
        }
    }

    /// As somebody in the app does it.
    pub fn removes(&self, id: &str) {
        let mut state = self.state.lock().unwrap();
        state.accounts.retain(|one| one["id"] != id);
    }

    /// How often something was changed, or asked to be.
    pub fn writes(&self) -> usize {
        self.state.lock().unwrap().writes
    }

    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.state.lock().unwrap().asked)
    }

    fn answers(&self, request: &Request) -> Answer {
        assert_eq!(
            request.authorization().as_str(),
            format!("Bearer {TOKEN}").as_str()
        );
        let mut state = self.state.lock().unwrap();
        let path = request.address.path().to_owned();
        let query = request.address.query().unwrap_or_default();
        state
            .asked
            .push(format!("{:?} {path}?{query}", request.method));
        let rest = path.strip_prefix("/scim/v2/Users").unwrap();
        let id = rest.strip_prefix('/');
        let body = request.body.as_ref();
        let body = body.map(|body| serde_json::from_str::<Value>(body).unwrap());
        if request.method != Method::Get {
            state.writes += 1;
        }
        let Some(id) = id else {
            return match request.method {
                Method::Get => self.lists(&state, request),
                Method::Post => self.makes(&mut state, body.unwrap()),
                _ => error(405, ""),
            };
        };
        let Some(at) = state.accounts.iter().position(|one| one["id"] == id) else {
            return error(404, "");
        };
        let before = state.accounts[at].clone();
        let mut after = before.clone();
        match request.method {
            Method::Get => return answer(200, &Value::Object(before)),
            Method::Delete => match self.quirks.deletes {
                Deletes::Yes => {
                    state.accounts.remove(at);
                    return answer(204, &Value::Null);
                }
                Deletes::OnlyCloses => after.insert("active".into(), json!(false)),
                Deletes::No => return error(501, ""),
            },
            Method::Put if self.quirks.puts => {
                after = body.unwrap().as_object().unwrap().clone();
                after.insert("id".into(), before["id"].clone())
            }
            Method::Patch => {
                let Some(way) = self.quirks.patches else {
                    return error(501, "");
                };
                let body = body.unwrap();
                for operation in body["Operations"].as_array().unwrap() {
                    assert_eq!(operation["op"], "replace");
                    let value = operation["value"].clone();
                    match operation["path"].as_str() {
                        Some(path) if way == Changes::Patch => set(&mut after, path, value),
                        None if way == Changes::PatchTogether => {
                            after.extend(value.as_object().unwrap().clone());
                        }
                        _ => return error(400, "invalidPath"),
                    }
                }
                None
            }
            _ => return error(501, ""),
        };
        if self.quirks.external_ids != ExternalIds::Kept {
            match before.get("externalId") {
                Some(id) => _ = after.insert("externalId".into(), id.clone()),
                None => _ = after.remove("externalId"),
            }
        }
        if self.quirks.closes_nothing {
            after.insert("active".into(), json!(true));
        }
        if let Some(refused) = self.refuses(&state, &after, Some(at)) {
            return refused;
        }
        self.own_name(&mut after);
        state.accounts[at] = after.clone();
        if self.quirks.says_nothing {
            return answer(204, &Value::Null);
        }
        answer(200, &Value::Object(after))
    }

    fn own_name(&self, account: &mut Map<String, Value>) {
        if !self.quirks.keeps_user_name {
            let name = low(&account["userName"]);
            let name = name.chars().take(21);
            let name: String = name
                .map(|letter| {
                    if letter.is_ascii_alphanumeric() {
                        letter
                    } else {
                        '_'
                    }
                })
                .collect();
            account.insert("userName".into(), json!(name));
        }
    }

    fn refuses(
        &self,
        state: &State,
        account: &Map<String, Value>,
        but: Option<usize>,
    ) -> Option<Answer> {
        if account
            .get("userName")
            .is_none_or(|name| low(name).is_empty())
        {
            return Some(error(400, "invalidValue"));
        }
        if self.quirks.needs_all_fields {
            let needs = [
                "/externalId",
                "/displayName",
                "/name/givenName",
                "/name/familyName",
            ];
            let whole = Value::Object(account.clone());
            let has = |path: &&str| {
                whole
                    .pointer(path)
                    .is_some_and(|text| !low(text).is_empty())
            };
            let emails = account.get("emails").and_then(Value::as_array);
            let is_whole = |one: &Value| {
                one["value"].is_string() && one["type"].is_string() && one["primary"].is_boolean()
            };
            let emails = emails.is_some_and(|all| !all.is_empty() && all.iter().all(is_whole));
            let active = account.get("active").is_some_and(Value::is_boolean);
            if !needs.iter().all(has) || !emails || !active {
                return Some(error(400, "invalidValue"));
            }
        }
        let own = addresses(account);
        let taken = state.accounts.iter().enumerate().any(|(at, other)| {
            let counts = self.quirks.closed_holds || other["active"] != json!(false);
            let same_name =
                self.quirks.keeps_user_name && low(&other["userName"]) == low(&account["userName"]);
            let same_address = addresses(other).iter().any(|one| own.contains(one));
            Some(at) != but && counts && (same_name || self.quirks.holds_addresses && same_address)
        });
        taken.then(|| error(409, "uniqueness"))
    }

    fn makes(&self, state: &mut State, body: Value) -> Answer {
        let mut account = body.as_object().unwrap().clone();
        if let Some(refused) = self.refuses(state, &account, None) {
            return refused;
        }
        self.own_name(&mut account);
        if self.quirks.external_ids == ExternalIds::NotKept {
            account.remove("externalId");
        }
        state.made += 1;
        account.insert("id".into(), json!(format!("made-{}", state.made)));
        state.accounts.push(account.clone());
        answer(201, &Value::Object(account))
    }

    fn lists(&self, state: &State, request: &Request) -> Answer {
        let pairs: Vec<_> = request.address.query_pairs().into_owned().collect();
        let get = |name: &str| {
            let found = pairs.iter().find(|(key, _)| key == name);
            found.map(|(_, value)| value.clone())
        };
        let mut found = state.accounts.clone();
        if let Some(filter) = get("filter")
            && !self.quirks.ignores_filters
        {
            let (name, value) = filter.split_once(" eq ").unwrap();
            // More than one filter does not read as one text.
            let Ok(value) = serde_json::from_str::<String>(value) else {
                return error(400, "invalidFilter");
            };
            if !self.quirks.filters.contains(&name) {
                return error(400, "invalidFilter");
            }
            found.retain(|account| match name {
                "emails.value" | "email" => addresses(account).contains(&value.to_lowercase()),

                name => account
                    .get(name)
                    .is_some_and(|one| low(one) == value.to_lowercase()),
            });
        }
        let number = |name: &str| get(name).and_then(|text| text.parse::<usize>().ok());
        let total = found.len();
        let mut start = number("startIndex").unwrap_or(1);
        if self.quirks.ignores_pages {
            start = 1;
        }
        let count = number("count").unwrap_or(10).min(self.quirks.page);
        let page: Vec<_> = found.into_iter().skip(start - 1).take(count).collect();
        answer(
            200,
            &json!({
                "schemas": ["urn:ietf:params:scim:api:messages:2.0:ListResponse"],
                "totalResults": total,
                "startIndex": start,
                "itemsPerPage": page.len(),
                "Resources": page,
            }),
        )
    }
}

impl Sends for StandIn {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        Ok(self.answers(&request))
    }
}

impl Peer for StandIn {
    fn address(&self) -> String {
        STANDS_AT.to_owned()
    }

    async fn put_there(&self, account: Value) -> String {
        let mut state = self.state.lock().unwrap();
        state.made += 1;
        let id = format!("there-{}", state.made);
        let mut account = account.as_object().unwrap().clone();
        account.insert("id".into(), json!(id));
        state.accounts.push(account);
        id
    }

    async fn all(&self) -> Vec<Value> {
        let state = self.state.lock().unwrap();
        state.accounts.iter().cloned().map(Value::Object).collect()
    }

    async fn alter(&self, id: &str, to: Value) {
        let mut state = self.state.lock().unwrap();
        let mut all = state.accounts.iter_mut();
        let account = all.find(|one| one["id"] == id).unwrap();
        account.extend(to.as_object().unwrap().clone());
    }
}

/// `scim2-server`, which others wrote. There is one, so one test at a time has it.
pub struct Theirs {
    client: reqwest::Client,
    address: String,
}

impl Theirs {
    /// With nobody in it.
    pub async fn new() -> Self {
        let address = std::env::var("HALLKEEP_SCIM_SERVER");
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(20));
        let theirs = Self {
            client: client.build().unwrap(),
            address: address.expect("scripts/test-scim starts the server and runs this"),
        };
        for account in theirs.all().await {
            let id = account["id"].as_str().unwrap();
            let path = format!("/{id}");
            theirs.asks(reqwest::Method::DELETE, &path, None).await;
        }
        theirs
    }

    async fn asks(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Value {
        let mut request = self
            .client
            .request(method, format!("{}/Users{path}", self.address))
            .bearer_auth(TOKEN)
            .header("content-type", "application/scim+json");
        if let Some(body) = body {
            request = request.body(body.to_string());
        }
        let answer = request.send().await.unwrap();
        let status = answer.status();
        let body = answer.text().await.unwrap();
        assert!(status.is_success(), "{status} {body}");
        serde_json::from_str(&body).unwrap_or_default()
    }
}

impl Sends for Theirs {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let method = match request.method {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
            Method::Put => reqwest::Method::PUT,
            Method::Patch => reqwest::Method::PATCH,
            Method::Delete => reqwest::Method::DELETE,
        };
        let mut asked = self
            .client
            .request(method, request.address.as_str())
            .header("authorization", request.authorization().as_str())
            .header("accept", request.media_type);
        if let Some(body) = request.body {
            asked = asked.header("content-type", request.media_type).body(body);
        }
        let answer = asked.send().await.map_err(|_| NotSent::NoAnswer)?;
        Ok(Answer {
            status: answer.status().as_u16(),
            retry_after: None,
            body: answer.bytes().await.unwrap().to_vec(),
        })
    }
}

impl Peer for Theirs {
    fn address(&self) -> String {
        self.address.clone()
    }

    async fn put_there(&self, account: Value) -> String {
        let made = self.asks(reqwest::Method::POST, "", Some(account)).await;
        made["id"].as_str().unwrap().to_owned()
    }

    async fn all(&self) -> Vec<Value> {
        let list = self.asks(reqwest::Method::GET, "?count=1000", None).await;
        list["Resources"].as_array().cloned().unwrap_or_default()
    }

    async fn alter(&self, id: &str, to: Value) {
        let mut now = self
            .asks(reqwest::Method::GET, &format!("/{id}"), None)
            .await;
        let account = now.as_object_mut().unwrap();
        account.extend(to.as_object().unwrap().clone());
        let path = format!("/{id}");
        self.asks(reqwest::Method::PUT, &path, Some(now)).await;
    }
}

/// How something between us and the app stops, or our own program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// The app did it, and nobody hears of it.
    Lost,
    /// It never got there.
    NotThere,
    /// The app did it, and says that something went wrong.
    FailsAfter,
    FailsBefore,
    /// Our program ends right after the app did it.
    Dies,
}

pub const EVERY_WAY: [How; 5] = [
    How::Lost,
    How::NotThere,
    How::FailsAfter,
    How::FailsBefore,
    How::Dies,
];

/// The way to an app that works for so many requests, and never again after.
pub struct Breaks<'a, P> {
    pub peer: &'a P,
    pub how: How,
    /// How many get through.
    pub after: usize,
    pub asked: AtomicUsize,
    pub died: Notify,
}

impl<P: Peer> Sends for Breaks<'_, P> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let before = self.asked.fetch_add(1, Ordering::Relaxed);
        if before < self.after {
            return self.peer.send(request).await;
        }
        let gets_there = !matches!(self.how, How::NotThere | How::FailsBefore);
        if before == self.after && gets_there {
            self.peer.send(request).await?;
        }
        match self.how {
            How::Lost | How::NotThere => Err(NotSent::NoAnswer),
            How::FailsAfter | How::FailsBefore => Ok(error(500, "")),
            How::Dies => {
                self.died.notify_one();
                std::future::pending().await
            }
        }
    }
}

/// Runs one job over a way that breaks. Gives how many requests it asked, and what became of it.
pub async fn broken<P: Peer>(
    peer: &P,
    app: &App,
    person: &Person,
    how: How,
    after: usize,
) -> (usize, Option<Result<Step, Fault>>) {
    let way = Breaks {
        peer,
        how,
        after,
        asked: AtomicUsize::new(0),
        died: Notify::new(),
    };
    let done = tokio::select! {
        done = job(app, &way, person) => Some(done),
        () = way.died.notified() => None,
    };
    (way.asked.load(Ordering::Relaxed), done)
}

/// Takes a step, and gives the account that there is afterwards.
pub async fn take(
    app: &App,
    sends: &impl Sends,
    person: &Person,
    step: &Step,
) -> Result<Option<AppAccount>, Fault> {
    let taken = app.take(sends, person, step, NOW).await?;
    Ok(taken.account)
}

/// What 33 does for one person when something about them changed.
pub async fn job(app: &App, sends: &impl Sends, person: &Person) -> Result<Step, Fault> {
    let step = app.look_up(sends, person, &nobody(), NOW).await?;
    take(app, sends, person, &step).await?;
    Ok(step)
}

pub fn app(peer: &impl Peer, ways: &Ways, closing: Closing) -> App {
    let token = Token::new(TOKEN).unwrap();
    App::new(&peer.address(), token, ways.clone(), closing, false).unwrap()
}

pub fn has(address: &str, name: &str) -> Person {
    Person {
        id: MembershipId::new(),
        account: None,
        known_as: Vec::new(),
        other_id: None,
        turned_off: None,
        not_theirs: Vec::new(),
        should: Should::Have(Profile {
            address: address.to_owned(),
            user_name: None,
            name: name.to_owned(),
            given_name: None,
            family_name: None,
        }),
    }
}

/// The same person, who should no longer have an account.
pub fn left(person: &Person) -> Person {
    let mut left = person.clone();
    if let Should::Have(profile) = &person.should {
        left.known_as.push(profile.address.clone());
    }
    left.should = Should::HaveNone;
    left
}

pub fn id(person: &Person) -> String {
    person.id.as_uuid().to_string()
}

pub async fn preview(app: &App, peer: &impl Peer, people: &[Person]) -> Preview {
    let mut listing = Listing::new();
    app.read_on(peer, &mut listing, NOW).await.unwrap();
    app.ask_for(peer, people, &mut listing, NOW).await.unwrap();
    app.preview(people, &here(people), &listing).unwrap()
}

/// The same person, of whom the organization has said both names.
pub fn named(mut person: Person, given: &str, family: &str) -> Person {
    if let Should::Have(profile) = &mut person.should {
        profile.given_name = Some(given.to_owned());
        profile.family_name = Some(family.to_owned());
    }
    person
}

/// The same person, whom the app hears by this name at sign-in and not by their address.
pub fn called(mut person: Person, name: &str) -> Person {
    if let Should::Have(profile) = &mut person.should {
        profile.user_name = Some(name.to_owned());
    }
    person
}

/// An account as the app's own people would have made it.
pub fn account(address: &str, name: &str) -> Value {
    let (given, family) = name.rsplit_once(' ').unwrap();
    json!({
        "schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"],
        "userName": address,
        "name": { "formatted": name, "givenName": given, "familyName": family },
        "displayName": name,
        "emails": [{ "value": address, "type": "work", "primary": true }],
        "active": true,
    })
}

/// With this instead, or beside it.
pub fn with(mut account: Value, more: Value) -> Value {
    let account_too = account.as_object_mut().unwrap();
    account_too.extend(more.as_object().unwrap().clone());
    account
}

/// What the store has of these people. Whoever should have no account has left.
struct Here(Vec<Somebody>);

impl Storage for Here {
    type Error = std::io::Error;

    fn outage(_: &std::io::Error) -> Option<Outage> {
        None
    }
}

impl EverybodyStorage for Here {
    async fn everybody_rows(
        &self,
        _: OrganizationId,
        _: AppId,
    ) -> Result<Vec<Somebody>, std::io::Error> {
        Ok(self.0.clone())
    }
}

/// These are all the people that there are.
pub fn here(people: &[Person]) -> Everybody {
    everybody(people.iter().map(somebody).collect())
}

/// Whom a question names, and the one account that it is about: of several people, or of somebody else.
pub fn whose(step: &Step) -> (&'static str, Vec<Who>, Option<&str>) {
    match step {
        Step::Unclear(Unclear::SeveralPeople { who, account }) => (
            "several",
            who.clone(),
            account.as_ref().map(|one| one.id.as_str()),
        ),
        Step::Unclear(Unclear::SomebodyElses { who, account }) => {
            ("another", vec![*who], Some(account.id.as_str()))
        }
        step => panic!("{step:?}"),
    }
}

pub fn nobody() -> Everybody {
    here(&[])
}

pub fn somebody(person: &Person) -> Somebody {
    let (address, called) = match &person.should {
        Should::Have(profile) => (Some(profile.address.clone()), profile.user_name.clone()),
        Should::HaveNone => (None, None),
    };
    Somebody {
        who: person.id.into(),
        address,
        called,
        account: person.account.clone().map(String::from),
        known_as: person.known_as.clone(),
        other_id: person.other_id.clone(),
        not_theirs: person.not_theirs.clone(),
        had: Vec::new(),
        gets_from: None,
    }
}

pub fn everybody(all: Vec<Somebody>) -> Everybody {
    let here = Here(all);
    let read = Everybody::read(&here, OrganizationId::new(), AppId::new());
    // Nothing in it waits.
    match std::pin::pin!(read).poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
        std::task::Poll::Ready(read) => read.unwrap(),
        std::task::Poll::Pending => panic!("it waits"),
    }
}
