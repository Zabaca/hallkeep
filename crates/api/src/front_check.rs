//! Setting up front checks (ticket 15).

use std::net::IpAddr;

use axum::http::Method;
use hallkeep_core::{
    ASKED_BY_CADDY, ASKED_BY_ENVOY, ASKED_BY_NGINX, ASKED_BY_TRAEFIK, AppId, FrontCheck,
    FrontCheckChange, FrontCheckFailure, Made, NewFrontCheck, OWN_PATH, Permission, Ref, Thing,
    origin_of,
};
use hallkeep_keys::{RandomToken, TokenKind};
use ipnet::IpNet;
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use url::Url;
use utoipa::ToSchema;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Read, each, flag, text, wrong};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route};
use crate::shown::{Note, Short};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

const MOST_NETWORKS: usize = 50;
const LONGEST_HOST: usize = 259;
/// A network that is wider than this is nearly everybody.
const WIDEST: u8 = 8;

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/apps/{app}/front-check",
            "get_front_check",
            "Shows the front check of an app, with what the proxy has to be told, but for its key.",
            Permission::Read,
            Shape::of::<FrontCheckShown>(),
            show,
        )
        .tells_version(),
        Route::inside(
            Method::POST,
            "/apps/{app}/front-check",
            "add_front_check",
            "Puts a front check before an app that knows nothing of sign-in: its proxy then asks Hallkeep about each request.",
            Permission::ManageApps,
            Shape::of::<FrontCheckShown>(),
            add,
        )
        .more("The answer has the key that the proxy shows, which is never shown again. The app is closed only once its proxy asks and nobody can reach it around the proxy: docs/front-check has a configuration for nginx, Caddy, Traefik and Envoy. People can be sent back to the host from signing in as soon as this is done.")
        .takes::<FrontCheckToAdd>()
        .creates()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/apps/{app}/front-check",
            "change_front_check",
            "Changes what is sent of a front check, and leaves the rest as it is.",
            Permission::ManageApps,
            Shape::of::<FrontCheckShown>(),
            change,
        )
        .more("A list that is sent takes the place of the whole list that is there. With another host, everyone signs in anew, also when it is one that the app had before.")
        .takes::<FrontCheckToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::DELETE,
            "/apps/{app}/front-check",
            "end_front_check",
            "Ends the front check of an app.",
            Permission::ManageApps,
            Shape::of::<FrontCheckShown>(),
            end,
        )
        .more("Its proxy is refused from then on, so nobody reaches the app through it. The answer is the front check as it was.")
        .versioned(),
        Route::inside(
            Method::POST,
            "/apps/{app}/front-check/proxy-key",
            "new_proxy_key",
            "Makes a new key for the proxy of an app, in place of the one it has.",
            Permission::ManageApps,
            Shape::of::<FrontCheckShown>(),
            new_key,
        )
        .more("The one before stops working at once, so nobody reaches the app until the proxy has the new one.")
        .versioned()
        .tells_version(),
    ]
}

/// The front check of an app.
#[derive(Serialize, ToSchema)]
#[schema(as = FrontCheck)]
pub struct FrontCheckShown {
    app: Short,
    /// Where people open the app. Its proxy asks for this host and no other.
    #[schema(example = "wiki.example.com")]
    host: String,
    /// What the proxy shows as `Hallkeep-Proxy-Key`. Only in the answer that made it. After that it is
    /// null, and `notes` says how to get another.
    #[schema(required = true, example = "hk_proxy_...")]
    proxy_key: Option<String>,
    /// From where the proxy has to ask, beside showing its key. Empty when that does not matter.
    #[schema(example = json!(["192.0.2.0/24"]))]
    proxy_networks: Vec<String>,
    /// Whether a request is refused that arrives with one of the headers in which Hallkeep says who
    /// someone is. The proxy ought to have removed it.
    #[schema(example = true)]
    refuse_sent_headers: bool,
    asks_at: AsksAt,
    /// The proxy sends everything under this path to Hallkeep, without asking, and nothing of it to the
    /// app.
    #[schema(example = "/_hallkeep/")]
    own_path: &'static str,
    /// The app's: it goes up with each change of either. Send it as `If-Match` with a change that rests
    /// on what you read.
    #[schema(example = 2)]
    version: i64,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
    /// What is still to be done, or to be known.
    notes: Vec<Note>,
}

/// Where each kind of proxy asks, at the address by which it reaches Hallkeep.
#[derive(Serialize, ToSchema)]
pub struct AsksAt {
    #[schema(example = "/front-check/nginx")]
    nginx: &'static str,
    #[schema(example = "/front-check/caddy")]
    caddy: &'static str,
    #[schema(example = "/front-check/traefik")]
    traefik: &'static str,
    /// Envoy puts the visitor's path after it.
    #[schema(example = "/front-check/envoy")]
    envoy: &'static str,
}

/// A front check to add.
#[derive(ToSchema)]
#[schema(example = json!({ "host": "wiki.example.com" }))]
#[allow(dead_code, reason = "it describes what `add` reads")]
pub struct FrontCheckToAdd {
    /// Where people open the app, without `https://`, and with its port when that is not the usual
    /// one. Give each app a name of its own: a browser sends cookies to every port of a name.
    #[schema(max_length = 259)]
    host: String,
    /// From where the proxy has to ask, such as `192.0.2.0/24`. It is one more thing that has to be
    /// right, and never stands for the key.
    #[schema(max_items = 50, nullable = false)]
    proxy_networks: Option<Vec<String>>,
    /// Whether a request is refused that arrives with one of Hallkeep's own headers. Without this,
    /// true.
    #[schema(nullable = false)]
    refuse_sent_headers: Option<bool>,
}

/// What to change of a front check.
#[derive(ToSchema)]
#[schema(example = json!({ "proxy_networks": ["192.0.2.0/24"] }))]
#[allow(dead_code, reason = "it describes what `change` reads")]
pub struct FrontCheckToChange {
    #[schema(max_length = 259, nullable = false)]
    host: Option<String>,
    /// All of them: a proxy that asks from elsewhere is refused at once.
    #[schema(max_items = 50, nullable = false)]
    proxy_networks: Option<Vec<String>>,
    #[schema(nullable = false)]
    refuse_sent_headers: Option<bool>,
}

impl FrontCheckShown {
    fn of<S>(front_check: FrontCheck, call: &Call<S>, key: Option<&RandomToken>) -> Self {
        let organization = call.organization();
        let app = &front_check.app.name;
        let mut notes = Vec::new();
        if key.is_some() {
            notes.push(Note::new(
                "secret_shown_once",
                "The key for the proxy is in this answer and is never shown again.",
                "Put it in the proxy's configuration now, and nowhere that others can read.",
            ));
        } else {
            notes.push(Note::new(
                "secret_not_shown",
                "The proxy has a key. It was shown once, when it was made.",
                format!(
                    "If it is lost, make another: \"POST /api/v1/organizations/{organization}/apps/{app}/front-check/proxy-key\". The one before then stops working."
                ),
            ));
        }
        if !front_check.refuse_sent_headers {
            notes.push(Note::new(
                "sent_headers_not_refused",
                "Hallkeep does not look whether a visitor sent headers that say who they are.",
                "Make sure that the proxy removes them, or anyone can say to the app that they are somebody else. Change \"refuse_sent_headers\" to true to have it looked at.",
            ));
        }
        Self {
            app: Short::of(front_check.app, AppId::as_uuid),
            host: front_check.host,
            proxy_key: key.map(|key| key.expose().to_owned()),
            proxy_networks: front_check.proxy_networks,
            refuse_sent_headers: front_check.refuse_sent_headers,
            asks_at: AsksAt {
                nginx: ASKED_BY_NGINX,
                caddy: ASKED_BY_CADDY,
                traefik: ASKED_BY_TRAEFIK,
                envoy: ASKED_BY_ENVOY,
            },
            own_path: OWN_PATH,
            version: front_check.version,
            created_at: front_check.created_at,
            notes,
        }
    }
}

/// The host of an app, as front checks have it: in small letters, and without the port that goes
/// without saying. `issuer` is where Hallkeep itself is.
fn host(value: &Value, issuer: &str) -> Read<String> {
    const SUCH_AS: &str = "Give the host alone, such as \"wiki.example.com\", or with its port, such as \"wiki.example.com:8443\".";
    let sent = text(value)?;
    if sent.contains('*') {
        return wrong(
            "One front check is for one app, and a * would only stand for itself.",
            "Give the app's own host in full, and add the other apps with front checks of their own.",
        );
    }
    if sent.contains("://") || sent.contains('/') {
        let meant = Url::parse(sent).ok().and_then(|url| canonical(&url));
        let fix = meant.map_or(SUCH_AS.to_owned(), |host| format!("Give \"{host}\"."));
        return wrong("This is an address, and only its host is needed.", fix);
    }
    let fits = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':');
    if sent.len() > LONGEST_HOST || !sent.bytes().all(fits) {
        return wrong(
            "This has a character in it that the host of an app cannot have, or is too long.",
            format!(
                "{SUCH_AS} Write a name with other letters as the browser sends it, beginning with \"xn--\"."
            ),
        );
    }
    let host = sent.to_ascii_lowercase();
    let url = Url::parse(&origin_of(&host)).ok();
    let name = host.split(':').next().unwrap_or_default();
    let ends = |byte: u8| byte.is_ascii_alphanumeric();
    let whole = name.bytes().next().is_some_and(ends) && name.bytes().last().is_some_and(ends);
    let read = url.filter(|url| whole && url.host_str() == Some(name));
    let Some((url, canonical)) = read.and_then(|url| canonical(&url).map(|host| (url, host)))
    else {
        return wrong("A browser cannot open an app at this host.", SUCH_AS);
    };
    // A browser sends the cookies of a name to each of its ports, so the app would get the session of
    // everyone who is signed in here. On one's own machine there is no other name to give.
    let ours = Url::parse(issuer).ok();
    let is_ours = ours.is_some_and(|ours| {
        let local = matches!(name, "localhost" | "127.0.0.1");
        ours.host_str() == Some(name)
            && (!local || ours.port_or_known_default() == url.port_or_known_default())
    });
    if is_ours {
        return wrong(
            "This is where Hallkeep itself is, and the app would be sent the sessions of everyone who is signed in here.",
            "Give the app a name of its own, such as \"wiki.example.com\".",
        );
    }
    Ok(canonical)
}

/// The host as front checks have it, from what someone copied out of a browser or wrote by hand. None when
/// there is none in it.
pub fn host_of(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let rest = typed.split_once("://").map_or(typed, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next()?.to_lowercase();
    // `origin_of` looks at the name to know what goes without saying.
    let url = Url::parse(&origin_of(&host)).ok()?;
    let mut host = url.host_str()?.trim_end_matches('.').to_owned();
    if let Some(port) = url.port() {
        host = format!("{host}:{port}");
    }
    (!host.is_empty()).then_some(host)
}

/// The host with its port, if that is not the usual one.
fn canonical(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// The networks from which a proxy asks. One address stands for itself.
fn networks(value: &Value) -> Read<Vec<String>> {
    const FEWER: &str = "Give one network that holds several of them.";
    let list = each(value, MOST_NETWORKS, FEWER, network)?;
    let twice = list.iter().enumerate();
    let twice = twice.filter(|(at, one)| list.iter().take(*at).any(|other| other == *one));
    let faults: Vec<_> = twice
        .map(|(at, _)| {
            Fault::new(
                format!("[{at}]"),
                Code::ValueWrong,
                "This network is in the list before.",
                "Leave it out here.",
            )
        })
        .collect();
    if faults.is_empty() {
        Ok(list)
    } else {
        Err(faults)
    }
}

fn network(value: &Value) -> Read<String> {
    const SUCH_AS: &str = "Give the address of the proxy, such as \"192.0.2.7\", or the network that it is in, such as \"192.0.2.0/24\".";
    let sent = text(value)?;
    let address = sent.parse::<IpAddr>().ok().map(IpNet::from);
    let Some(network) = address.or_else(|| sent.parse().ok()) else {
        return wrong("This is not a network.", SUCH_AS);
    };
    if network.trunc() != network {
        return wrong(
            "The address in this is not the first one of its network, so one of the two is not what you mean.",
            format!(
                "Give \"{}\" for the network, or \"{}\" for the one address.",
                network.trunc(),
                network.addr()
            ),
        );
    }
    if network.prefix_len() < WIDEST {
        return wrong(
            "This network is so wide that nearly everyone is in it.",
            SUCH_AS,
        );
    }
    Ok(network.to_string())
}

fn wanted<S>(call: &Call<S>) -> Result<Ref<AppId>, Problem> {
    call.reference("app", AppId::from_uuid, Thing::App)
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let found = call.storage.front_check(&call.by, &wanted(&call)?).await;
    let found = found.map_err(failed)?;
    let version = found.version;
    Ok(Answer::of(&FrontCheckShown::of(found, &call, None)).at_version(version))
}

async fn add<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let issuer = call.issuer.to_string();
    let mut body = std::mem::take(&mut call.body);
    let host = body.need("host", "\"wiki.example.com\"", |value| host(value, &issuer));
    let proxy_networks = body.may("proxy_networks", networks).unwrap_or_default();
    let refuse_sent_headers = body.may("refuse_sent_headers", flag).unwrap_or(true);
    let key = RandomToken::new(TokenKind::ProxyKey).map_err(Problem::failed)?;
    let new = body.done(host.map(|host| NewFrontCheck {
        host,
        proxy_key: *key.hash().as_bytes(),
        proxy_networks,
        refuse_sent_headers,
    }))?;
    let once = call.once.as_ref();
    let made = call
        .storage
        .add_front_check(&call.by, &wanted, call.version, &new, once, call.now)
        .await;
    let made = made.map_err(failed)?;
    let before = matches!(made, Made::Before(_));
    let made = made.into_inner();
    let version = made.version;
    // The key made just now is nobody's when the front check was there before.
    let key = Some(&key).filter(|_| !before);
    let shown = FrontCheckShown::of(made, &call, key);
    Ok(Answer::made(&shown, before).at_version(version))
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let issuer = call.issuer.to_string();
    let mut body = std::mem::take(&mut call.body);
    let change = FrontCheckChange {
        host: body.may("host", |value| host(value, &issuer)),
        proxy_networks: body.may("proxy_networks", networks),
        refuse_sent_headers: body.may("refuse_sent_headers", flag),
    };
    body.done(Some(()))?;
    let changed = call
        .storage
        .change_front_check(&call.by, &wanted, call.version, &change)
        .await;
    let changed = changed.map_err(failed)?;
    let version = changed.version;
    Ok(Answer::of(&FrontCheckShown::of(changed, &call, None)).at_version(version))
}

async fn end<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let ended = call
        .storage
        .end_front_check(&call.by, &wanted, call.version)
        .await;
    let mut shown = FrontCheckShown::of(ended.map_err(failed)?, &call, None);
    // There is nothing left to do about it.
    shown.notes.clear();
    Ok(Answer::of(&shown))
}

async fn new_key<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let key = RandomToken::new(TokenKind::ProxyKey).map_err(Problem::failed)?;
    let hash = *key.hash().as_bytes();
    let made = call
        .storage
        .new_proxy_key(&call.by, &wanted, call.version, hash)
        .await;
    let made = made.map_err(failed)?;
    let version = made.version;
    Ok(Answer::of(&FrontCheckShown::of(made, &call, Some(&key))).at_version(version))
}

impl From<FrontCheckFailure> for Problem {
    fn from(why: FrontCheckFailure) -> Self {
        match why {
            FrontCheckFailure::NotThere => Self::new(
                Code::FrontCheckNotFound,
                "The app has no front check, so no proxy may ask for it.",
                "Add one with \"POST /api/v1/organizations/{organization}/apps/{app}/front-check\".",
            ),
            FrontCheckFailure::AlreadyThere => Self::new(
                Code::FrontCheckExists,
                "The app has a front check already, and an app has only one.",
                "Change the one it has. For another host, add another app.",
            ),
            FrontCheckFailure::HostTaken => Self::new(
                Code::HostTaken,
                "This host belongs to another app, or is kept for one, here or in another organization.",
                "Give another host, or end the other front check first if it is one of yours. If the host is yours and the front check is not, ask whoever runs this Hallkeep: they can free it for you on its server with \"hallkeep free-host HOST\".",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ISSUER: &str = "https://login.example.com";

    #[test]
    fn a_host_is_one_that_a_browser_can_open_and_not_our_own() {
        for (sent, kept) in [
            ("wiki.example.com", "wiki.example.com"),
            ("Wiki.Example.com:443", "wiki.example.com"),
            ("wiki.example.com:", "wiki.example.com"),
            ("wiki.example.com:8443", "wiki.example.com:8443"),
            ("localhost:3000", "localhost:3000"),
            ("localhost:80", "localhost"),
            ("192.0.2.7", "192.0.2.7"),
            ("xn--bcher-kva.example.com", "xn--bcher-kva.example.com"),
        ] {
            assert_eq!(host(&json!(sent), ISSUER), Ok(kept.to_owned()));
        }
        for (bad, says) in [
            ("https://wiki.example.com/a", "Give \"wiki.example.com\""),
            ("wiki.example.com/", "the host alone"),
            ("*.example.com", "in full"),
            ("", "the host alone"),
            (":8443", "the host alone"),
            ("wiki.example.com.", "the host alone"),
            ("-wiki.example.com", "the host alone"),
            ("wiki.example.com:99999", "the host alone"),
            ("wiki.example.com:80:80", "the host alone"),
            ("192.0.2", "the host alone"),
            ("0x7f.1", "the host alone"),
            ("bücher.example.com", "xn--"),
            ("robin@wiki.example.com", "xn--"),
            ("wiki.example.com?", "xn--"),
            ("[::1]", "xn--"),
            ("login.example.com", "a name of its own"),
            ("LOGIN.example.com:8443", "a name of its own"),
        ] {
            let fault = host(&json!(bad), ISSUER);
            let fault = fault.map_err(|mut faults| faults.remove(0)).unwrap_err();
            assert!(fault.fix.contains(says), "{bad}: {fault:?}");
        }
        let local = |sent: &str| host(&json!(sent), "http://localhost:8080").is_ok();
        assert!(local("localhost:3000") && !local("localhost:8080"));
    }

    /// Whatever the API keeps is found by the same words, and what it would refuse as it is written too.
    #[test]
    fn a_host_is_found_however_it_is_typed() {
        for (typed, kept) in [
            ("wiki.example.com", "wiki.example.com"),
            (" Wiki.Example.com ", "wiki.example.com"),
            ("https://wiki.example.com/", "wiki.example.com"),
            ("https://wiki.example.com/a/b?c://d", "wiki.example.com"),
            ("wiki.example.com:443", "wiki.example.com"),
            ("wiki.example.com:", "wiki.example.com"),
            ("wiki.example.com.", "wiki.example.com"),
            ("wiki.example.com.:8443", "wiki.example.com:8443"),
            ("wiki.example.com:8443", "wiki.example.com:8443"),
            ("localhost:80", "localhost"),
            ("localhost:3000", "localhost:3000"),
            ("b\u{fc}cher.example.com", "xn--bcher-kva.example.com"),
            ("B\u{dc}CHER.example.com", "xn--bcher-kva.example.com"),
            ("192.0.2.7", "192.0.2.7"),
        ] {
            assert_eq!(host_of(typed).as_deref(), Some(kept), "{typed}");
            if let Ok(by_the_api) = host(&json!(typed), ISSUER) {
                assert_eq!(by_the_api, kept);
            }
        }
        for none in [
            "",
            ".",
            ":8443",
            "https://",
            "wiki.example.com:99999",
            "a b",
        ] {
            assert_eq!(host_of(none), None, "{none}");
        }
    }

    #[test]
    fn a_network_is_whole_and_not_everybody() {
        for (sent, kept) in [
            ("192.0.2.7", "192.0.2.7/32"),
            ("192.0.2.0/24", "192.0.2.0/24"),
            ("10.0.0.0/8", "10.0.0.0/8"),
            ("2001:db8::/32", "2001:db8::/32"),
            ("::1", "::1/128"),
        ] {
            assert_eq!(network(&json!(sent)), Ok(kept.to_owned()));
        }
        for (bad, says) in [
            ("0.0.0.0/0", "192.0.2.7"),
            ("::/0", "192.0.2.7"),
            ("0.0.0.0/7", "192.0.2.7"),
            ("192.0.2.7/24", "\"192.0.2.0/24\""),
            ("wiki.example.com", "192.0.2.7"),
            ("", "192.0.2.7"),
        ] {
            let fault = network(&json!(bad)).unwrap_err().remove(0);
            assert!(fault.fix.contains(says), "{bad}: {fault:?}");
        }
        let twice = networks(&json!(["192.0.2.7", "192.0.2.7/32"])).unwrap_err();
        assert_eq!(twice[0].field, "[1]");
    }
}
