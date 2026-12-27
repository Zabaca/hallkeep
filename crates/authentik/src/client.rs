//! Asks an authentik over its API. What it answers is input from outside: it can be broken or meant to
//! do harm, so there is an end to how much of it is read and how long that takes.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode};
use serde::de::DeserializeOwned;
use url::{Host, Url};

use crate::theirs::{Listed, Me, Page, Passing, Permission, Theirs, Version};
use crate::{Moving, NotRead, Said, Secret, judge, seen};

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
    pub whole: Duration,
}

pub(crate) const LIMITS: Limits = Limits {
    answer: 16 * 1024 * 1024,
    all: 256 * 1024 * 1024,
    things: 50_000,
    pairs: 500_000,
    one: Duration::from_secs(30),
    whole: Duration::from_secs(30 * 60),
};

const PAGE: usize = 100;
const AT_ONCE: usize = 8;

/// What a token has to be allowed for everything there, and not for single things. The apps' secrets are
/// shown only to whoever may change a connection too (`change_oauth2provider`), which is not asked for:
/// without it they are missing, and named.
pub const RIGHTS: &[&str] = &[
    "authentik_brands.view_brand",
    "authentik_core.view_application",
    "authentik_core.view_applicationentitlement",
    "authentik_core.view_group",
    "authentik_core.view_propertymapping",
    "authentik_core.view_provider",
    "authentik_core.view_source",
    "authentik_core.view_user",
    "authentik_flows.view_flow",
    "authentik_flows.view_flowstagebinding",
    "authentik_outposts.view_outpost",
    "authentik_policies.view_policy",
    "authentik_policies.view_policybinding",
    "authentik_providers_oauth2.view_oauth2provider",
    "authentik_providers_proxy.view_proxyprovider",
    "authentik_providers_saml.view_samlprovider",
    "authentik_stages_authenticator_validate.view_authenticatorvalidatestage",
];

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

    async fn each_pair(&self, moving: &Moving) -> Result<Said, NotRead> {
        if !self.me().await?.user.is_superuser {
            return Err(NotRead::NeedsSuperuser);
        }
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
        Ok(said)
    }

    async fn me(&self) -> Result<Me, NotRead> {
        // Whoever has any token at all can ask this.
        self.get(&["core", "users", "me"], &[])
            .await
            .map_err(|why| match why {
                NotRead::TooFewRights(_) => NotRead::TokenRefused,
                why => why,
            })
    }

    async fn all(&self) -> Result<Theirs, NotRead> {
        let me = self.me().await?;
        let version: Version = self.get(&["admin", "version"], &[]).await?;
        let version = version.version_current;
        match release(&version) {
            Some(Release::Lists) => {}
            // It counts all apps for everybody, and gives others only those that they can open.
            Some(Release::ListsForSuperusers) if me.user.is_superuser => {}
            Some(Release::ListsForSuperusers) => return Err(NotRead::NeedsSuperuser),
            None => return Err(NotRead::Version(seen(&version))),
        }
        if !me.user.is_superuser {
            self.sees_all(&me).await?;
        }
        Ok(Theirs {
            version,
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
            brands: self.list(&["core", "brands"], &[]).await?,
            entitlements: self
                .list(&["core", "application_entitlements"], &[])
                .await?,
            mappings: self.list(&["propertymappings", "all"], &[]).await?,
            sources: self.list(&["sources", "all"], &[]).await?,
            outposts: self.list(&["outposts", "instances"], &[]).await?,
        })
    }

    /// authentik leaves out of a list what a token may not see, without a word. So the token has to be
    /// allowed to see everything: a right to single things is no such right, and is not in this list.
    async fn sees_all(&self, me: &Me) -> Result<(), NotRead> {
        let mut has = BTreeSet::new();
        for role in me.user.roles.iter().take(PAGE) {
            let rights: Vec<Permission> = self
                .list(&["rbac", "permissions"], &[("role", role.pk.to_string())])
                .await?;
            has.extend(
                rights
                    .into_iter()
                    .map(|right| format!("{}.{}", right.app_label, right.codename)),
            );
        }
        let missing: Vec<_> = RIGHTS
            .iter()
            .filter(|right| !has.contains(**right))
            .map(|right| (*right).to_owned())
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        Err(NotRead::TooFewRights(missing))
    }

    /// Everything of one kind, page by page. It is all of it, or an error.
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
        let request = self.http.get(url).bearer_auth(self.token.show());
        let request = request.header(reqwest::header::ACCEPT, "application/json");
        let mut answer = request.send().await.map_err(|_| NotRead::Unreachable)?;
        match answer.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED => return Err(NotRead::TokenRefused),
            StatusCode::FORBIDDEN => return Err(NotRead::TooFewRights(vec![shown])),
            status if status.is_redirection() => return Err(NotRead::SendsOn),
            status if status.is_server_error() => return Err(NotRead::Unreachable),
            _ => return Err(NotRead::Unreadable(shown)),
        }
        let mut body = Vec::new();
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
        // Why it does not read is not told: the reason can quote what stands there, a secret too.
        serde_json::from_slice(&body).map_err(|_| NotRead::Unreadable(shown))
    }
}

enum Release {
    Lists,
    ListsForSuperusers,
}

/// The releases that were tried (scripts/test-authentik), by their number: 2026.11, and 2026.8 as it is
/// since its last patch.
fn release(version: &str) -> Option<Release> {
    let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
    let numbers = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() {
        return None;
    }
    match numbers {
        (2026, 11, _) => Some(Release::Lists),
        (2026, 8, 7..) => Some(Release::ListsForSuperusers),
        _ => None,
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
