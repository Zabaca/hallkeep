//! Apps that know nothing of sign-ins, and are closed by the proxy before them (ticket 15).

use std::future::Future;

use time::{Duration, OffsetDateTime};

use crate::approvals::{NETWORKS, REFUSES_HEADERS};
use crate::manage::Setter;
use crate::{
    Acting, AppId, AppSessionId, Change, Granted, Made, Mention, Once, OrganizationId, PersonId,
    Profile, Ref, Storage,
};

/// What is under this on an app's own host is ours, and the proxy sends it to Hallkeep and never to
/// the app.
pub const OWN_PATH: &str = "/_hallkeep/";

/// Where each proxy asks. They are paths alone, because a proxy asks from inside, and not where people
/// come in.
pub const ASKED_BY_NGINX: &str = "/front-check/nginx";
pub const ASKED_BY_CADDY: &str = "/front-check/caddy";
pub const ASKED_BY_TRAEFIK: &str = "/front-check/traefik";
/// The visitor's path comes after it.
pub const ASKED_BY_ENVOY: &str = "/front-check/envoy";

/// How long the cookie on an app's own host is good for, at the longest. Whoever is still signed in to
/// Hallkeep then gets another without noticing, and whoever is not signs in again.
pub const FRONT_SESSION_LASTS: Duration = Duration::DAY;

/// Where an app with this host is, as a browser says it. It is `https`, but on the machine itself,
/// as for every address that people are sent back to.
pub fn origin_of(host: &str) -> String {
    let name = host.split(':').next().unwrap_or_default();
    let scheme = match name {
        "localhost" | "127.0.0.1" => "http",
        _ => "https",
    };
    format!("{scheme}://{host}")
}

/// Where people come back to from signing in, which is the redirect address that the app's connection
/// has for its front check.
pub fn back_address(host: &str) -> String {
    format!("{}{OWN_PATH}back", origin_of(host))
}

/// Whether an address in an app's list is such a one, of whatever host. It is ignored there: an older
/// version of the program kept it in the list, and one that still runs beside this can write it again.
pub fn is_back_address(address: &str) -> bool {
    let rest = ["https://", "http://"].map(|scheme| address.strip_prefix(scheme));
    let path = rest.into_iter().flatten().next().and_then(|rest| {
        let at = rest.find('/').filter(|at| *at > 0)?;
        rest.get(at..)
    });
    path.and_then(|path| path.strip_prefix(OWN_PATH)) == Some("back")
}

/// How long a host is kept for the organization it was freed for, at the longest.
pub const HOST_KEPT_FOR: Duration = Duration::days(7);

/// Who has a host, for whoever runs the installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostHolder {
    pub organization: OrganizationId,
    /// None when an app of theirs has a front check there. Otherwise nobody's has, and the host is kept
    /// for them until then.
    pub kept_until: Option<OffsetDateTime>,
}

/// The front check of an app, as those who set it up see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontCheck {
    pub app: Mention<AppId>,
    /// In small letters, and with its port when that is not the usual one.
    pub host: String,
    /// From where a proxy has to ask, beside showing its key. Empty when that does not matter.
    pub proxy_networks: Vec<String>,
    /// Whether a request is refused that arrives with one of our own headers.
    pub refuse_sent_headers: bool,
    /// The app's.
    pub version: i64,
    pub created_at: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFrontCheck {
    pub host: String,
    /// The hash of the key that the proxy will show.
    pub proxy_key: [u8; 32],
    pub proxy_networks: Vec<String>,
    pub refuse_sent_headers: bool,
}

/// What is given changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontCheckChange {
    pub host: Option<String>,
    pub proxy_networks: Option<Vec<String>>,
    pub refuse_sent_headers: Option<bool>,
}

impl FrontCheck {
    /// It as it becomes, and each setting that differs from what it is now.
    pub fn changed(&self, change: &FrontCheckChange) -> (Self, Vec<Change>) {
        let mut becomes = self.clone();
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text("host", &mut becomes.host, &change.host);
        let networks = &mut becomes.proxy_networks;
        set.list(NETWORKS, networks, &change.proxy_networks);
        let refuse = &mut becomes.refuse_sent_headers;
        set.switch(REFUSES_HEADERS, refuse, change.refuse_sent_headers);
        (becomes, changes)
    }
}

/// An app behind a front check, as a proxy's question finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guarded {
    pub app: AppId,
    /// The organization that the app belongs to.
    pub owner: OrganizationId,
    pub client_id: String,
    pub host: String,
    /// The hash of the key that a proxy has to show. There always is one: a visitor can choose the host
    /// by which this was found, and only the key says that the proxy means this app.
    pub proxy_key: [u8; 32],
    /// Where a proxy has to ask from as well, if that matters.
    pub proxy_networks: Vec<String>,
    pub refuse_sent_headers: bool,
    /// Since when the front check is there with this host.
    pub host_since: OffsetDateTime,
}

/// What a cookie on an app's own host stands for. It says who it was made for, and not that they may
/// come in: that is for [`crate::decide_while_there`] to say, each time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontSession {
    pub person: PersonId,
    pub app: AppId,
    pub app_session: AppSessionId,
    /// The only host it is good for.
    pub host: String,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    /// What the app's owner is told of the person.
    pub profile: Profile,
    /// What of [`Profile::addresses`] the app was not told yet, as far as it is written down.
    pub untold: Vec<String>,
}

impl FrontSession {
    /// Whether it was made for this app at this host, since the app is there, and is not
    /// over (refusal R16). Whether the person is still signed in at Hallkeep is not asked here:
    /// [`crate::decide_while_there`] judges that session.
    pub fn is_for(&self, guarded: &Guarded, now: OffsetDateTime) -> bool {
        self.app == guarded.app
            && self.host == guarded.host
            && self.created_at >= guarded.host_since
            && self.expires_at > now
    }
}

/// A cookie to make for whoever has just signed in to an app.
#[derive(Clone, Copy, Debug)]
pub struct NewFrontSession<'a> {
    pub person: PersonId,
    /// The one they came through.
    pub organization: OrganizationId,
    pub app: AppId,
    pub app_session: AppSessionId,
    pub host: &'a str,
    pub cookie_hash: [u8; 32],
    pub expires_at: OffsetDateTime,
}

/// What the front check needs of the database, and the API to set one up.
pub trait FrontChecks: Storage {
    fn front_check(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<FrontCheck, Self::Error>> + Send;

    /// Puts one before an app that has none, and lets people be sent back to its host from signing in.
    /// `version` is the one that the app is expected to have, if any.
    fn add_front_check(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        new: &NewFrontCheck,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<FrontCheck>, Self::Error>> + Send;

    fn change_front_check(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &FrontCheckChange,
    ) -> impl Future<Output = Result<FrontCheck, Self::Error>> + Send;

    /// The key before it stops working at once.
    fn new_proxy_key(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        hash: [u8; 32],
    ) -> impl Future<Output = Result<FrontCheck, Self::Error>> + Send;

    /// Takes it away. The proxy is refused from then on, so nobody reaches the app through it.
    fn end_front_check(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
    ) -> impl Future<Output = Result<FrontCheck, Self::Error>> + Send;

    /// The app that is asked for at `host`, and what the cookie with this hash stands for, whatever
    /// app that is of.
    fn guarded(
        &self,
        host: &str,
        cookie_hash: Option<[u8; 32]>,
    ) -> impl Future<Output = Result<Option<(Guarded, Option<FrontSession>)>, Self::Error>> + Send;

    /// Notes that a person is there, who was let through just now: whoever was refused has no
    /// [`Granted`]. It counts for the organization that they came through and for no other, and with it is
    /// kept how long they had been away.
    ///
    /// `last_seen` is from [`StillThere`](crate::StillThere). Of many requests at once, also at several copies of
    /// the program, one writes, and none waits: while something else holds the session, it is left to
    /// the next request. A few are written at once, so that most connections are left to who signs in, and
    /// nobody has a place among those while they wait behind other requests of their own.
    fn note_there(
        &self,
        granted: &Granted,
        last_seen: OffsetDateTime,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Whether it was made. It is not when the sign-in to the app has ended since.
    fn start_front_session(
        &self,
        new: &NewFrontSession<'_>,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrontCheckFailure {
    /// The app has none.
    NotThere,
    /// The app has one.
    AlreadyThere,
    /// Another app is asked for at this host, which can be another organization's.
    HostTaken,
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    const NOW: OffsetDateTime = datetime!(2027-01-10 12:00 UTC);

    #[test]
    fn an_app_is_asked_for_over_https_but_on_the_machine_itself() {
        for (host, back) in [
            (
                "wiki.example.com",
                "https://wiki.example.com/_hallkeep/back",
            ),
            (
                "wiki.example.com:8443",
                "https://wiki.example.com:8443/_hallkeep/back",
            ),
            ("localhost:3000", "http://localhost:3000/_hallkeep/back"),
            ("127.0.0.1", "http://127.0.0.1/_hallkeep/back"),
            (
                "localhost.example.com",
                "https://localhost.example.com/_hallkeep/back",
            ),
        ] {
            assert_eq!(back_address(host), back);
            assert!(is_back_address(back));
        }
        for other in [
            "https://wiki.example.com/callback",
            "https://wiki.example.com/_hallkeep/back/2",
            "https://wiki.example.com/_hallkeep/back?a=b",
            "https://wiki.example.com/a/_hallkeep/back",
            "https:///_hallkeep/back",
            "com.example.app:/_hallkeep/back",
            "",
        ] {
            assert!(!is_back_address(other), "{other}");
        }
    }

    /// Refusal R16.
    #[test]
    fn a_cookie_counts_for_one_app_at_one_host_while_it_lasts() {
        let guarded = Guarded {
            app: AppId::new(),
            owner: OrganizationId::new(),
            client_id: "wiki".to_owned(),
            host: "wiki.example.com".to_owned(),
            proxy_key: [1; 32],
            proxy_networks: Vec::new(),
            refuse_sent_headers: true,
            host_since: NOW - Duration::HOUR,
        };
        let session = FrontSession {
            person: PersonId::new(),
            app: guarded.app,
            app_session: AppSessionId::new(),
            host: guarded.host.clone(),
            created_at: NOW - Duration::HOUR,
            expires_at: NOW + Duration::SECOND,
            profile: Profile {
                subject: None,
                name: "Robin".to_owned(),
                given_name: None,
                family_name: None,
                address: None,
                name_there: None,
            },
            untold: Vec::new(),
        };
        assert!(session.is_for(&guarded, NOW));
        type Spoil = fn(&mut FrontSession);
        let spoiled: [(&str, Spoil); 4] = [
            ("app", |session| session.app = AppId::new()),
            ("host", |session| {
                session.host = "notes.example.com".to_owned();
            }),
            ("before the app was at this host", |session| {
                session.created_at -= Duration::SECOND;
            }),
            ("over", |session| session.expires_at = NOW),
        ];
        for (what, spoil) in spoiled {
            let mut other = session.clone();
            spoil(&mut other);
            assert!(!other.is_for(&guarded, NOW), "{what}");
        }
    }
}
