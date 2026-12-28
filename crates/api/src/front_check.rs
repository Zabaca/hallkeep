//! Setting up front checks (ticket 15).

use axum::http::Method;
use hallkeep_config::values::{self, FEWER_NETWORKS, MOST_NETWORKS};
use hallkeep_core::{
    ASKED_BY_CADDY, ASKED_BY_ENVOY, ASKED_BY_NGINX, ASKED_BY_TRAEFIK, AppId, FrontCheck,
    FrontCheckChange, FrontCheckFailure, Made, NewFrontCheck, OWN_PATH, Permission, Ref, Thing,
};
use hallkeep_keys::{RandomToken, TokenKind};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Read, each, flag};
use crate::plans::words::named;
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Route};
use crate::shown::{Note, Short};
use crate::{Storage, rules};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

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
        let app = named(&front_check.app.name);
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
                "The proxy has a key. Hallkeep keeps only its hash, so nobody can be shown it again.",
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

/// The host of an app. `issuer` is where Hallkeep itself is.
fn host(value: &Value, issuer: &str) -> Read<String> {
    rules::held(value, |sent| values::host(sent, Some(issuer)))
}

/// The networks from which a proxy asks.
fn networks(value: &Value) -> Read<Vec<String>> {
    let list = each(value, MOST_NETWORKS, FEWER_NETWORKS, |value| {
        rules::held(value, values::network)
    })?;
    rules::no_twice(list, "This network is in the list before.")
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
                "Add one with \"POST /api/v1/organizations/{organization}/apps/{app}/front-check\". An app that uses SAML gets none: it signs people in itself.",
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

    #[test]
    fn a_network_that_is_there_twice_is_told_where() {
        let twice = networks(&json!(["192.0.2.7", "192.0.2.7/32"])).unwrap_err();
        assert_eq!(twice[0].field, "[1]");
        assert!(networks(&json!(["192.0.2.7", "192.0.2.8"])).is_ok());
    }
}
