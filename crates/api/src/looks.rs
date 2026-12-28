//! What an organization, and each of its apps, shows of itself on the pages of the way in (ticket 43).

use axum::http::Method;
use hallkeep_config::values;
use hallkeep_core::{AppId, Look, LookChange, LookNow, Permission, Ref, Thing};
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::Read;
use crate::problem::Problem;
use crate::route::{Answer, Call, Route};
use crate::shown::Short;
use crate::{Storage, rules};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

const COLOUR: &str = "The colour fills the side of the page where people answer. What stands on it, buttons too, is drawn so that it can be read. An address that is set or changed waits for a person when an agent asks for it, since people are led there from the sign-in page.";

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/look",
            "get_look",
            "Shows what the sign-in pages show of the organization: its colour, and where they link to.",
            Permission::Read,
            Shape::of::<LookShown>(),
            show,
        )
        .more("An app shows its own part by part, and the organization's where it has none.")
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/look",
            "change_look",
            "Changes what is sent of the organization's look, and leaves the rest as it is.",
            Permission::ChangeOrganization,
            Shape::of::<LookShown>(),
            change,
        )
        .more(COLOUR)
        .takes::<LookToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::GET,
            "/apps/{app}/look",
            "get_app_look",
            "Shows what the sign-in pages of an app show: what is set for it, and what that comes to over the organization's.",
            Permission::Read,
            Shape::of::<LookShown>(),
            show,
        )
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/apps/{app}/look",
            "change_app_look",
            "Changes what is sent of the look of an app, and leaves the rest as it is.",
            Permission::ManageApps,
            Shape::of::<LookShown>(),
            change,
        )
        .more(COLOUR)
        .takes::<LookToChange>()
        .versioned()
        .tells_version(),
    ]
}

/// The parts of a look. Each is null where it is not set.
#[derive(Serialize, ToSchema)]
pub struct LookParts {
    /// The one colour.
    #[schema(required = true, example = "#1a7f64")]
    colour: Option<String>,
    /// Where somebody who cannot get in asks for help.
    #[schema(required = true, example = "https://example.com/help")]
    help_address: Option<String>,
    /// Where the terms of use stand.
    #[schema(required = true, example = "https://example.com/terms")]
    terms_address: Option<String>,
    /// Where it says what is done with what is known of somebody.
    #[schema(required = true, example = "https://example.com/privacy")]
    privacy_address: Option<String>,
}

impl From<Look> for LookParts {
    fn from(look: Look) -> Self {
        Self {
            colour: look.colour,
            help_address: look.help_address,
            terms_address: look.terms_address,
            privacy_address: look.privacy_address,
        }
    }
}

/// What the sign-in pages show of an organization, or of one of its apps.
#[derive(Serialize, ToSchema)]
#[schema(as = Look)]
pub struct LookShown {
    /// The app whose look this is. Null for the organization's own.
    #[schema(required = true)]
    app: Option<Short>,
    /// What is set here.
    set: LookParts,
    /// What the pages show. For an app this is what is set for it, and the organization's where
    /// nothing is.
    shown: LookParts,
    /// The app's, or the organization's. Send it as `If-Match` with a change that rests on what you
    /// read.
    #[schema(example = 2)]
    version: i64,
}

impl LookShown {
    fn answer(now: LookNow) -> Answer {
        let version = now.version;
        let shown = Self {
            app: now.app.map(|app| Short::of(app, AppId::as_uuid)),
            set: now.set.into(),
            shown: now.shown.into(),
            version,
        };
        Answer::of(&shown).at_version(version)
    }
}

/// What to change of a look. What is sent as null is set no more, and what is left out stays.
#[derive(ToSchema)]
#[schema(example = json!({ "colour": "#1a7f64", "terms_address": "https://example.com/terms" }))]
#[allow(dead_code, reason = "it describes what `change` reads")]
pub struct LookToChange {
    /// Written `#rgb`, `#rrggbb`, `rgb()`, `hsl()` or `oklch()`, and kept as `#rrggbb`.
    #[schema(max_length = 100)]
    colour: Option<String>,
    /// Each address begins with https:// and has no name or password in it.
    #[schema(max_length = 2000)]
    help_address: Option<String>,
    #[schema(max_length = 2000)]
    terms_address: Option<String>,
    #[schema(max_length = 2000)]
    privacy_address: Option<String>,
}

fn colour(value: &Value) -> Read<String> {
    rules::held(value, values::colour)
}

fn link(value: &Value) -> Read<String> {
    rules::held(value, values::link_address)
}

/// The app that the path names. None on the paths of the organization's own.
fn wanted<S>(call: &Call<S>) -> Result<Option<Ref<AppId>>, Problem> {
    if call.name("app").is_empty() {
        return Ok(None);
    }
    call.reference("app", AppId::from_uuid, Thing::App)
        .map(Some)
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let app = wanted(&call)?;
    let found = call.storage.look(&call.by, app.as_ref()).await;
    Ok(LookShown::answer(found.map_err(failed)?))
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let app = wanted(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let change = LookChange {
        colour: body.may_end("colour", colour),
        help_address: body.may_end("help_address", link),
        terms_address: body.may_end("terms_address", link),
        privacy_address: body.may_end("privacy_address", link),
    };
    body.done(Some(()))?;
    let changed = call
        .storage
        .change_look(&call.by, app.as_ref(), call.version, &change)
        .await;
    Ok(LookShown::answer(changed.map_err(failed)?))
}
