//! Asks an authentik over its API. What it answers is input from outside: it can be broken or meant to
//! do harm, so there is an end to how much of it is read and how long that takes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode};
use serde::de::DeserializeOwned;
use time::OffsetDateTime;
use url::{Host, Url};

use crate::theirs::{
    Device, Event, Listed, Me, Oldest, Page, Passing, Preview, Settings, Theirs, Version, is_upn,
};
use crate::told::ToldOf;
use crate::{
    Connection, Moving, NotRead, OwnChanges, Said, SecondStep, Secret, TheirPerson, ToldTo, judge,
    seen,
};

/// What is read at most.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// Of one answer, in bytes.
    pub answer: usize,
    /// Of all answers together.
    pub all: usize,
    /// Of one kind of thing.
    pub things: usize,
    /// Of questions on who can open what.
    pub pairs: usize,
    pub one: Duration,
    /// Before a question is asked again, and twice as long each time.
    pub pause: Duration,
    pub whole: Duration,
}

pub(crate) const LIMITS: Limits = Limits {
    answer: 16 * 1024 * 1024,
    all: 256 * 1024 * 1024,
    things: 50_000,
    pairs: 500_000,
    one: Duration::from_secs(30),
    pause: Duration::from_millis(500),
    whole: Duration::from_secs(30 * 60),
};

const PAGE: usize = 100;
const AT_ONCE: usize = 8;
/// How often one question is asked at most.
const TRIES: u32 = 5;

/// A length of time as authentik writes it, such as `weeks=3;days=2`.
fn length(written: &str) -> Option<time::Duration> {
    let mut all = time::Duration::ZERO;
    for part in written.split([';', ',']) {
        let (what, many) = part.split_once('=')?;
        let many: f64 = many.trim().parse().ok()?;
        let one = match what.trim().to_ascii_lowercase().as_str() {
            "weeks" => 604_800.0,
            "days" => 86_400.0,
            "hours" => 3_600.0,
            "minutes" => 60.0,
            "seconds" => 1.0,
            _ => return None,
        };
        let seconds = time::Duration::checked_seconds_f64(many * one)?;
        all = all.checked_add(seconds)?;
    }
    Some(all)
}

/// An authentik somewhere, and a token that opens it. It is only ever asked, and nothing there is changed.
#[derive(Debug)]
pub struct Authentik {
    http: Client,
    at: Url,
    token: Secret,
    limits: Limits,
    /// Bytes read so far.
    read: AtomicUsize,
}

impl Authentik {
    /// `allow_http` is for a network that is the operator's alone: without it the token is sent over
    /// https, or to this machine, and nowhere else.
    pub fn at(address: &str, token: Secret, allow_http: bool) -> Result<Self, NotRead> {
        Self::within(address, token, allow_http, LIMITS)
    }

    pub(crate) fn within(
        address: &str,
        token: Secret,
        allow_http: bool,
        limits: Limits,
    ) -> Result<Self, NotRead> {
        let mut at = Url::parse(address.trim()).map_err(|_| NotRead::NoAddress)?;
        let plain = at.username().is_empty()
            && at.password().is_none()
            && at.query().is_none()
            && at.fragment().is_none();
        if !plain || !matches!(at.scheme(), "http" | "https") {
            return Err(NotRead::NoAddress);
        }
        if at.scheme() == "http" && !allow_http && !is_this_machine(&at) {
            return Err(NotRead::NotHttps);
        }
        // It can be under a path of its own.
        if !at.path().ends_with('/') {
            at.set_path(&format!("{}/", at.path()));
        }
        let http = Client::builder()
            // The token goes to the server that was named, and nowhere it sends us on to.
            .redirect(Policy::none())
            .timeout(limits.one)
            .user_agent(concat!("hallkeep/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| NotRead::Unreachable)?;
        Ok(Self {
            http,
            at,
            token,
            limits,
            read: AtomicUsize::new(0),
        })
    }

    /// All that is there, judged. `yes` names the flows that whoever imports has looked at and lets
    /// people past, by their short names: [`crate::Gate`].
    pub async fn read(&self, yes: &[String]) -> Result<Moving, NotRead> {
        let theirs = tokio::time::timeout(self.limits.whole, self.all());
        judge::judge(&theirs.await.map_err(|_| NotRead::TooLong)??, yes)
    }

    /// What authentik itself says on who can open what, for each person and each app that come. It takes a
    /// superuser's token: for any other it answers about the token's own person, without a word.
    pub async fn says(&self, moving: &Moving) -> Result<Said, NotRead> {
        tokio::time::timeout(self.limits.whole, self.each_pair(moving))
            .await
            .map_err(|_| NotRead::TooLong)?
    }

    /// What each person who comes has there beside a password, and has tried once.
    pub async fn second_steps(
        &self,
        moving: &Moving,
    ) -> Result<BTreeMap<TheirPerson, BTreeSet<SecondStep>>, NotRead> {
        let asked = async {
            self.as_superuser().await?;
            let people = stream::iter(moving.people.keys().map(|person| async {
                let asked = [("user", person.0.to_string())];
                let all: Vec<Device> = self
                    .get(&["authenticators", "admin", "all"], &asked)
                    .await?;
                let steps = all.iter().filter(|one| one.confirmed);
                let steps = steps.map(|one| SecondStep::of(&one.kind));
                Ok::<_, NotRead>((*person, steps.collect()))
            }));
            let people = people.buffer_unordered(AT_ONCE).try_collect().await?;
            self.as_superuser().await?;
            Ok(people)
        };
        tokio::time::timeout(self.limits.whole, asked)
            .await
            .map_err(|_| NotRead::TooLong)?
    }

    /// Who signed themselves up there, and who changed their own details, as far back as its log goes. A password
    /// alone is none of them. Which of their details it was, authentik does not say: it writes down all that its
    /// page had on it.
    pub async fn changed_own(&self, moving: &Moving) -> Result<OwnChanges, NotRead> {
        tokio::time::timeout(self.limits.whole, self.each_change(moving))
            .await
            .map_err(|_| NotRead::TooLong)?
    }

    async fn each_change(&self, moving: &Moving) -> Result<OwnChanges, NotRead> {
        let mut changed = OwnChanges {
            since: self.log_begins(&moving.log_kept).await?,
            ..OwnChanges::default()
        };
        let mut back_to = None;
        // From the newest on, so what comes meanwhile only moves the rest along, and nothing is passed over.
        let mut seen = BTreeSet::new();
        for number in 1_usize.. {
            let query = [
                ("action", "user_write".to_owned()),
                ("ordering", "-created".to_owned()),
                ("page_size", PAGE.to_string()),
                ("page", number.to_string()),
            ];
            let page: Page<Event> = self.get(&["events", "events"], &query).await?;
            let before = seen.len();
            for event in page.results {
                if !seen.insert(event.pk) {
                    continue;
                }
                back_to = Some(event.created);
                let wrote = &event.context;
                let login = wrote.has("username");
                let is_detail = login || wrote.has("name") || wrote.has("email");
                let mut attributes = wrote.attributes().peekable();
                let is_more = attributes.peek().is_some();
                let upn = attributes.any(is_upn);
                let person = event.user.whose().map(TheirPerson);
                let person = person.filter(|person| moving.people.contains_key(person));
                let Some(person) = person.filter(|_| event.action == "user_write") else {
                    continue;
                };
                if is_detail || is_more {
                    let all = changed.wrote.entry(person).or_default();
                    all.login |= login;
                    all.upn |= upn;
                }
                if is_detail || wrote.created() {
                    let of = if wrote.created() {
                        &mut changed.signed_up
                    } else {
                        &mut changed.last
                    };
                    let last = of.entry(person).or_insert(event.created);
                    *last = event.created.max(*last);
                }
            }
            if number.saturating_mul(PAGE) >= page.pagination.count || seen.len() == before {
                // Nothing is older than this.
                back_to = None;
                break;
            }
            if seen.len() >= self.limits.things {
                break;
            }
        }
        changed.since = changed.since.max(back_to);
        self.as_superuser().await?;
        Ok(changed)
    }

    /// Before this its log tells nothing. An entry can be older than it is kept for now, and then others of its
    /// time are gone already. None when there is no entry: somebody emptied it, and nobody can say when.
    async fn log_begins(&self, kept: &str) -> Result<Option<OffsetDateTime>, NotRead> {
        let query = [
            ("ordering", "created".to_owned()),
            ("page_size", "1".to_owned()),
        ];
        let page: Page<Oldest> = self.get(&["events", "events"], &query).await?;
        let Some(oldest) = page.results.first().map(|event| event.created) else {
            return Ok(None);
        };
        let kept = length(kept);
        let kept = kept.and_then(|kept| OffsetDateTime::now_utc().checked_sub(kept));
        Ok(Some(oldest).max(kept))
    }

    /// What each app with OpenID Connect is told of those who can open it there. authentik makes it as when
    /// they sign in, with whatever code somebody wrote for it.
    pub async fn told(&self, moving: &Moving, said: &Said) -> Result<ToldTo, NotRead> {
        tokio::time::timeout(self.limits.whole, self.each_told(moving, said))
            .await
            .map_err(|_| NotRead::TooLong)?
    }

    async fn each_told(&self, moving: &Moving, said: &Said) -> Result<ToldTo, NotRead> {
        self.as_superuser().await?;
        let mut told = ToldTo::new();
        let mut asked = 0_usize;
        for (id, app) in &moving.apps {
            let Connection::Oidc(oidc) = &app.connection else {
                continue;
            };
            let people = said.opens.get(id).into_iter().flatten().copied();
            let people: Vec<_> = people
                .filter(|person| moving.people.contains_key(person))
                .collect();
            asked = asked.saturating_add(people.len());
            if asked > self.limits.pairs {
                return Err(NotRead::TooMuch("people and apps"));
            }
            let answers = people
                .into_iter()
                .map(|person| self.told_of(oidc.number, person));
            let mut answers = stream::iter(answers).buffer_unordered(AT_ONCE);
            let mut all = Some(Vec::new());
            while let Some(answer) = answers.try_next().await? {
                let Some(one) = answer else {
                    // It is that app's own mistake there, and fails for the next person as well.
                    all = None;
                    break;
                };
                if let Some(all) = &mut all {
                    all.push(one);
                }
            }
            told.insert(id.clone(), all.map(|all| moving.told(app, oidc, &all)));
        }
        self.as_superuser().await?;
        Ok(told)
    }

    /// None when authentik answers, and not with that.
    async fn told_of(&self, app: i64, person: TheirPerson) -> Result<Option<ToldOf>, NotRead> {
        let path = ["providers", "oauth2", &app.to_string(), "preview_user"];
        let asked = [("for_user", person.0.to_string())];
        let answer: Preview = match self.get(&path, &asked).await {
            Ok(answer) => answer,
            Err(NotRead::Fails(_) | NotRead::Unreadable(_)) => return Ok(None),
            Err(why) => return Err(why),
        };
        Ok(ToldOf::read(person, answer.preview))
    }

    async fn each_pair(&self, moving: &Moving) -> Result<Said, NotRead> {
        self.as_superuser().await?;
        if moving.apps.len().saturating_mul(moving.people.len()) > self.limits.pairs {
            return Err(NotRead::TooMuch("people and apps"));
        }
        let pairs = moving
            .apps
            .keys()
            .flat_map(|app| moving.people.keys().map(move |person| (app, *person)));
        let answers = stream::iter(pairs.map(|(app, person)| async move {
            let path = ["core", "applications", &app.0, "check_access"];
            let person_asked = [("for_user", person.0.to_string())];
            let answer: Passing = self.get(&path, &person_asked).await?;
            Ok::<_, NotRead>((app, person, answer.passing))
        }));
        let mut said = Said::default();
        for app in moving.apps.keys() {
            said.opens.insert(app.clone(), BTreeSet::new());
        }
        let mut answers = answers.buffer_unordered(AT_ONCE);
        while let Some((app, person, passing)) = answers.try_next().await? {
            if passing && let Some(who) = said.opens.get_mut(app) {
                who.insert(person);
            }
        }
        self.as_superuser().await?;
        Ok(said)
    }

    /// Before the first question and after the last. Whoever is made less than a superuser in between is
    /// shown less from then on, or is answered about themselves, and is not told so.
    async fn as_superuser(&self) -> Result<(), NotRead> {
        if self.me().await?.user.is_superuser {
            Ok(())
        } else {
            Err(NotRead::NeedsSuperuser)
        }
    }

    async fn me(&self) -> Result<Me, NotRead> {
        // Whoever has any token at all can ask this.
        self.get(&["core", "users", "me"], &[])
            .await
            .map_err(|why| match why {
                NotRead::NeedsSuperuser => NotRead::TokenRefused,
                why => why,
            })
    }

    async fn all(&self) -> Result<Theirs, NotRead> {
        let me = self.me().await?;
        let version: Version = self.get(&["admin", "version"], &[]).await?;
        let version = version.version_current;
        if !is_read(&version) {
            return Err(NotRead::Version(seen(&version)));
        }
        // authentik leaves out of a list what a token may not see, without a word, and an app whose binding is
        // left out looks open to everybody. No list of rights says that a token sees all: 2026.8 hides apps
        // from others whatever they may do, and in 2026.11 an installation can narrow any list by code. A
        // superuser alone is shown everything.
        if !me.user.is_superuser {
            return Err(NotRead::NeedsSuperuser);
        }
        let settings: Settings = self.get(&["admin", "settings"], &[]).await?;
        if let Some(flag) = settings.flags.unknown().next() {
            return Err(NotRead::Setting(seen(flag)));
        }
        let theirs = Theirs {
            version,
            settings,
            users: self.list(&["core", "users"], &[]).await?,
            groups: self
                .list(
                    &["core", "groups"],
                    &[("include_users", "false".to_owned())],
                )
                .await?,
            applications: self
                .list(
                    &["core", "applications"],
                    &[("superuser_full_list", "true".to_owned())],
                )
                .await?,
            bindings: self.list(&["policies", "bindings"], &[]).await?,
            policies: self.list(&["policies", "all"], &[]).await?,
            oauth2: self.list(&["providers", "oauth2"], &[]).await?,
            saml: self.list(&["providers", "saml"], &[]).await?,
            proxies: self.list(&["providers", "proxy"], &[]).await?,
            flows: self.list(&["flows", "instances"], &[]).await?,
            stages: self.list(&["flows", "bindings"], &[]).await?,
            validate: self
                .list(&["stages", "authenticator", "validate"], &[])
                .await?,
            prompts: self.list(&["stages", "prompt", "prompts"], &[]).await?,
            brands: self.list(&["core", "brands"], &[]).await?,
            entitlements: self
                .list(&["core", "application_entitlements"], &[])
                .await?,
            mappings: self.list(&["propertymappings", "all"], &[]).await?,
            sources: self.list(&["sources", "all"], &[]).await?,
            outposts: self.list(&["outposts", "instances"], &[]).await?,
        };
        // Something that goes from the first page and something that comes on the last leave the number as it
        // was, and what moved up between them is on no page. So what closes an app is read twice.
        let same = theirs.settings == self.get(&["admin", "settings"], &[]).await?
            && theirs.bindings == self.list(&["policies", "bindings"], &[]).await?
            && theirs.flows == self.list(&["flows", "instances"], &[]).await?
            && theirs.stages == self.list(&["flows", "bindings"], &[]).await?
            && theirs.brands == self.list(&["core", "brands"], &[]).await?;
        if !same {
            return Err(NotRead::Changed);
        }
        self.as_superuser().await?;
        Ok(theirs)
    }

    /// Everything of one kind, page by page: as many as there are said to be, or an error.
    async fn list<T: Listed + DeserializeOwned>(
        &self,
        path: &[&'static str],
        query: &[(&str, String)],
    ) -> Result<Vec<T>, NotRead> {
        let mut listed = Vec::new();
        let mut keys = BTreeSet::new();
        let mut count = None;
        for page in 1.. {
            let mut query = query.to_vec();
            query.push(("ordering", "pk".to_owned()));
            query.push(("page_size", PAGE.to_string()));
            query.push(("page", page.to_string()));
            let page: Page<T> = self.get(path, &query).await?;
            let all = *count.get_or_insert(page.pagination.count);
            if all > self.limits.things {
                return Err(NotRead::TooMuch(path.last().copied().unwrap_or_default()));
            }
            // A page that brings nothing new would go on for ever.
            let more = !page.results.is_empty();
            for one in page.results {
                if !keys.insert(one.key()) {
                    return Err(NotRead::Changed);
                }
                listed.push(one);
            }
            if page.pagination.count != all || listed.len() > all {
                return Err(NotRead::Changed);
            }
            if listed.len() == all {
                break;
            }
            if !more {
                return Err(NotRead::Changed);
            }
        }
        Ok(listed)
    }

    /// Under load authentik changes its workers every few hundred answers, and says 503 for a moment
    /// meanwhile: 3 times in 20,000. A question changes nothing there, so it is asked again. One that got no
    /// answer at all is asked once more, and not again and again: each time can take as long as the first. So is
    /// one that failed (500), which can be the load as well as somebody's code that fails each time.
    async fn ask(&self, url: &Url) -> Result<(StatusCode, Vec<u8>), NotRead> {
        let mut pause = self.limits.pause;
        let mut tries = 1;
        let mut broke_off = false;
        let mut failed = false;
        loop {
            match self.once(url).await {
                Ok((status, _)) if matches!(status.as_u16(), 502..=504) && tries < TRIES => {}
                Ok((StatusCode::INTERNAL_SERVER_ERROR, _)) if !failed => failed = true,
                Err(NotRead::Unreachable) if !broke_off => broke_off = true,
                answer => return answer,
            }
            tokio::time::sleep(pause).await;
            pause *= 2;
            tries += 1;
        }
    }

    /// The body only of an answer that is one.
    async fn once(&self, url: &Url) -> Result<(StatusCode, Vec<u8>), NotRead> {
        let request = self.http.get(url.clone()).bearer_auth(self.token.show());
        let request = request.header(reqwest::header::ACCEPT, "application/json");
        let mut answer = request.send().await.map_err(|_| NotRead::Unreachable)?;
        let status = answer.status();
        let mut body = Vec::new();
        if status != StatusCode::OK {
            return Ok((status, body));
        }
        while let Some(part) = answer.chunk().await.map_err(|_| NotRead::Unreachable)? {
            let all = self.read.fetch_add(part.len(), Ordering::Relaxed);
            if body.len().saturating_add(part.len()) > self.limits.answer {
                return Err(NotRead::TooMuch("bytes in one answer"));
            }
            if all.saturating_add(part.len()) > self.limits.all {
                return Err(NotRead::TooMuch("bytes"));
            }
            body.extend_from_slice(&part);
        }
        Ok((status, body))
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, String)],
    ) -> Result<T, NotRead> {
        let shown = seen(&path.join("/"));
        let mut url = self.at.clone();
        // Each part by itself, so that no name from outside leads to another place.
        url.path_segments_mut()
            .map_err(|()| NotRead::NoAddress)?
            .pop_if_empty()
            .extend(["api", "v3"])
            .extend(path)
            .push("");
        url.query_pairs_mut().extend_pairs(query);
        if query.is_empty() {
            url.set_query(None);
        }
        let (status, body) = self.ask(&url).await?;
        match status {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED => return Err(NotRead::TokenRefused),
            StatusCode::FORBIDDEN => return Err(NotRead::NeedsSuperuser),
            status if status.is_redirection() => return Err(NotRead::SendsOn),
            StatusCode::INTERNAL_SERVER_ERROR => return Err(NotRead::Fails(shown)),
            status if status.is_server_error() => return Err(NotRead::Unreachable),
            _ => return Err(NotRead::Unreadable(shown)),
        }
        // Why it does not read is not told: the reason can quote what stands there, a secret too.
        serde_json::from_slice(&body).map_err(|_| NotRead::Unreadable(shown))
    }
}

/// Whether this release was tried (scripts/test-authentik): 2026.11, and 2026.8 as it is since its last
/// patch.
fn is_read(version: &str) -> bool {
    let parts = version.split('.').map(|part| part.parse::<u32>().ok());
    let numbers: Option<Vec<_>> = parts.collect();
    match numbers.as_deref() {
        Some([2026, 11, _]) => true,
        Some([2026, 8, patch]) => *patch >= 7,
        _ => false,
    }
}

fn is_this_machine(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => domain == "localhost",
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

#[cfg(test)]
mod tests;
