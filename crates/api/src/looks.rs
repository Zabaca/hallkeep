//! What an organization, and each of its apps, shows of itself on the pages of the way in (ticket 43).

use std::future::Future;

use axum::http::Method;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_config::values;
use hallkeep_core::{
    Acting, AppId, Look, LookChange, LookNow, NewPicture, Permission, PictureOf, Preview, Ref,
    Thing,
};
use hallkeep_look::picture::{self, Picture, Refused, Screen};
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Read, text, wrong};
use crate::plans::{Desks, apart};
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Parameter, Route, Takes};
use crate::shown::{Note, Short};
use crate::{Storage, rules};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

const PICTURE: &str = "The body is the file itself, a still PNG, JPEG or WebP of at most 512 KB and 1024 pixels a side, with its Content-Type, or the JSON {\"picture\": the file in base64}. It is drawn anew, so that nothing but the dots is kept, at most 200 KB of them: one that would take more, as a photo does, is made smaller, and never smaller than it is shown. When it can hardly be seen on a light or a dark screen, `notes` in the answer says so. A picture waits for a person when an agent sends it.";

/// The bytes of a JSON body with the largest file that is taken, in base64.
const LONGEST_PICTURE: usize = 700 * 1024;

/// One white dot.
const SAMPLE: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEUaf2RUs9sEAAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg==";

/// A route that sets one of the two pictures of a look, from the file in the body.
fn put<S: Storage, F>(
    path: &'static str,
    id: &'static str,
    summary: &'static str,
    needs: Permission,
    run: fn(Call<S>) -> F,
) -> Route<S>
where
    F: Future<Output = Result<Answer, Problem>> + Send + 'static,
{
    Route::inside(
        Method::PUT,
        path,
        id,
        summary,
        needs,
        Shape::of::<LookShown>(),
        run,
    )
    .more(PICTURE)
    .takes::<PictureToKeep>()
    .takes_picture()
    .longest(LONGEST_PICTURE)
    .versioned()
    .tells_version()
}

/// A route that takes one of them away.
fn remove<S: Storage, F>(
    path: &'static str,
    id: &'static str,
    summary: &'static str,
    needs: Permission,
    run: fn(Call<S>) -> F,
) -> Route<S>
where
    F: Future<Output = Result<Answer, Problem>> + Send + 'static,
{
    Route::inside(
        Method::DELETE,
        path,
        id,
        summary,
        needs,
        Shape::of::<LookShown>(),
        run,
    )
    .versioned()
    .tells_version()
}

fn pictures<S: Storage>() -> [Route<S>; 8] {
    let own = Permission::ChangeOrganization;
    let apps = Permission::ManageApps;
    [
        put(
            "/look/picture",
            "put_look_picture",
            "Sets the picture that the organization's sign-in pages show.",
            own,
            keep_light,
        ),
        remove(
            "/look/picture",
            "remove_look_picture",
            "Takes away the picture of the organization's sign-in pages.",
            own,
            remove_light,
        ),
        put(
            "/look/picture-dark",
            "put_look_picture_dark",
            "Sets the picture that the organization's sign-in pages show on a dark screen.",
            own,
            keep_dark,
        ),
        remove(
            "/look/picture-dark",
            "remove_look_picture_dark",
            "Takes away the picture for dark screens of the organization's sign-in pages.",
            own,
            remove_dark,
        ),
        put(
            "/apps/{app}/look/picture",
            "put_app_look_picture",
            "Sets the picture that the sign-in pages of an app show in place of the organization's.",
            apps,
            keep_light,
        ),
        remove(
            "/apps/{app}/look/picture",
            "remove_app_look_picture",
            "Takes away the picture of an app's sign-in pages.",
            apps,
            remove_light,
        ),
        put(
            "/apps/{app}/look/picture-dark",
            "put_app_look_picture_dark",
            "Sets the picture that the sign-in pages of an app show on a dark screen.",
            apps,
            keep_dark,
        ),
        remove(
            "/apps/{app}/look/picture-dark",
            "remove_app_look_picture_dark",
            "Takes away the picture for dark screens of an app's sign-in pages.",
            apps,
            remove_dark,
        ),
    ]
}

const COLOUR: &str = "The colour fills the side of the page where people answer. What stands on it, buttons too, is drawn so that it can be read. An address that is set or changed waits for a person when an agent asks for it, since people are led there from the sign-in page.";

const COLOUR_TRIED: Parameter = Parameter {
    name: "colour",
    what: "A colour that is not saved, to see the page with it. Empty, to see the page without the colour that is set here.",
    example: "#1a7f64",
    takes: Takes::Text,
};

const PREVIEW: &str = "The page is a whole HTML document, drawn by the template of the sign-in page itself, with nobody's form and no script. Show it in a frame that runs no script and sends no form. Its styles and pictures are addresses on this server.";

/// A route that shows the first page of a sign-in as it looks.
fn preview_route<S: Storage>(
    path: &'static str,
    id: &'static str,
    summary: &'static str,
) -> Route<S> {
    Route::inside(
        Method::GET,
        path,
        id,
        summary,
        Permission::Read,
        Shape::of::<PreviewShown>(),
        preview,
    )
    .more(PREVIEW)
    .filtered(&[COLOUR_TRIED])
}

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    let mut all = vec![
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
    ];
    all.extend(pictures());
    all.push(preview_route(
        "/look/preview",
        "preview_look",
        "Draws the sign-in page as it looks with the organization's look, which apps take that have none of their own.",
    ));
    all.push(preview_route(
        "/apps/{app}/look/preview",
        "preview_app_look",
        "Draws the sign-in page of an app as it looks.",
    ));
    all
}

/// The parts of a look. Each is null where it is not set.
#[derive(Serialize, ToSchema)]
pub struct LookParts {
    /// The one colour.
    #[schema(required = true, example = "#1a7f64")]
    colour: Option<String>,
    /// One line of their own words, shown under the name of whoever says it.
    #[schema(required = true, example = "Welcome back. Lost? Ask the front desk.")]
    line: Option<String>,
    /// Where somebody who cannot get in asks for help.
    #[schema(required = true, example = "https://example.com/help")]
    help_address: Option<String>,
    /// Where the terms of use stand.
    #[schema(required = true, example = "https://example.com/terms")]
    terms_address: Option<String>,
    /// Where it says what is done with what is known of somebody.
    #[schema(required = true, example = "https://example.com/privacy")]
    privacy_address: Option<String>,
    /// The picture that the pages show.
    #[schema(required = true)]
    picture: Option<PictureShown>,
    /// The one for a dark screen. Without it the other is shown there too.
    #[schema(required = true)]
    picture_dark: Option<PictureShown>,
}

/// A picture as it is kept: a PNG, which anybody can fetch who knows where.
#[derive(Serialize, ToSchema)]
pub struct PictureShown {
    /// From the root of this server.
    #[schema(
        example = "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png"
    )]
    address: String,
    #[schema(example = 240)]
    width: u32,
    #[schema(example = 72)]
    height: u32,
}

impl From<PictureOf> for PictureShown {
    fn from(picture: PictureOf) -> Self {
        Self {
            address: picture.address(),
            width: picture.width,
            height: picture.height,
        }
    }
}

impl From<Look> for LookParts {
    fn from(look: Look) -> Self {
        Self {
            colour: look.colour,
            line: look.line,
            help_address: look.help_address,
            terms_address: look.terms_address,
            privacy_address: look.privacy_address,
            picture: look.picture.map(Into::into),
            picture_dark: look.picture_dark.map(Into::into),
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
    /// What to know of a picture that was just set.
    notes: Vec<Note>,
    /// The app's, or the organization's. Send it as `If-Match` with a change that rests on what you
    /// read.
    #[schema(example = 2)]
    version: i64,
}

impl LookShown {
    fn answer(now: LookNow) -> Answer {
        Self::with(now, Vec::new())
    }

    fn with(now: LookNow, notes: Vec<Note>) -> Answer {
        let version = now.version;
        let shown = Self {
            app: now.app.map(|app| Short::of(app, AppId::as_uuid)),
            set: now.set.into(),
            shown: now.shown.into(),
            notes,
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
    /// One line of plain words, with nothing in it that could be read as a link, an email address or a
    /// number to call. It waits for a person when an agent sends it.
    #[schema(max_length = 120)]
    line: Option<String>,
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

fn words(value: &Value) -> Read<String> {
    rules::held(value, values::look_line)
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

/// The sign-in page as it looks.
#[derive(Serialize, ToSchema)]
#[schema(as = LookPreview)]
pub struct PreviewShown {
    /// A whole HTML document.
    #[schema(example = "<!doctype html>…")]
    page: String,
}

/// A colour that is tried, or none for a look without the one that is set here.
fn tried(value: &Value) -> Read<Option<String>> {
    if value.as_str() == Some("") {
        return Ok(None);
    }
    colour(value).map(Some)
}

async fn preview<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let app = wanted(&call)?;
    let mut query = std::mem::take(&mut call.query);
    let tried = query.may("colour", tried);
    query.done(Some(()))?;
    let storage = &call.storage;
    let mut now = storage.look(&call.by, app.as_ref()).await.map_err(failed)?;
    match tried {
        Some(Some(colour)) => now.shown.colour = Some(colour),
        // An app without one of its own takes the organization's.
        Some(None) if app.is_some() => {
            let theirs = storage.look(&call.by, None).await.map_err(failed)?;
            now.shown.colour = theirs.shown.colour;
        }
        Some(None) => now.shown.colour = None,
        None => {}
    }
    let installation = storage.installation().await.map_err(failed)?;
    let installation = installation.ok_or_else(|| Problem::failed("there is no installation"))?;
    let settings = storage.settings(&call.by).await.map_err(failed)?;
    let drawn = Preview {
        place: installation.place().to_owned(),
        issuer: installation.issuer,
        app: now.app.map(|app| app.title),
        owner: settings.organization.title,
        look: now.shown,
    };
    let page = call.draws.sign_in(&drawn).map_err(Problem::failed)?;
    Ok(Answer::of(&PreviewShown { page }))
}

/// What a picture is set from.
#[derive(ToSchema)]
#[schema(example = json!({ "picture": SAMPLE }))]
#[allow(dead_code, reason = "it describes what `keep` reads")]
pub struct PictureToKeep {
    /// The file in base64. The file itself can be the body instead.
    #[schema(max_length = 700_000)]
    picture: String,
}

fn file(value: &Value) -> Read<Vec<u8>> {
    STANDARD.decode(text(value)?).or_else(|_| {
        let fix = "Send the file in base64, or as the body itself.";
        wrong("This is not base64.", fix)
    })
}

async fn keep_light<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    keep(call, false).await
}

async fn keep_dark<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    keep(call, true).await
}

async fn remove_light<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let change = LookChange {
        picture: Some(None),
        ..LookChange::default()
    };
    Ok(LookShown::answer(made(call, change).await?))
}

async fn remove_dark<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let change = LookChange {
        picture_dark: Some(None),
        ..LookChange::default()
    };
    Ok(LookShown::answer(made(call, change).await?))
}

/// Draws anew what was sent, which alone is kept. Read one at a time for each organization before it
/// waits for the one turn of the program.
async fn keep<S: Storage>(mut call: Call<S>, dark: bool) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let sent = body.need("picture", "the file in base64", file);
    let sent = body.done(sent)?;
    call.desks
        .one_more_picture(call.by.organization(), call.now)?;
    let drawn = draw(&call.desks, &call.by, sent).await?;
    let new = Some(Some(NewPicture {
        png: drawn.png().to_vec(),
        width: drawn.width(),
        height: drawn.height(),
    }));
    let change = match dark {
        false => LookChange {
            picture: new,
            ..LookChange::default()
        },
        true => LookChange {
            picture_dark: new,
            ..LookChange::default()
        },
    };
    let now = made(call, change).await?;
    let notes = hard_to_see(&drawn, dark, &now);
    Ok(LookShown::with(now, notes))
}

/// The same from the base64 of a request that was kept.
pub(crate) async fn drawn(desks: &Desks, by: &Acting, sent: &str) -> Result<Picture, Problem> {
    let sent = STANDARD.decode(sent).map_err(Problem::failed)?;
    draw(desks, by, sent).await
}

async fn draw(desks: &Desks, by: &Acting, sent: Vec<u8>) -> Result<Picture, Problem> {
    let place = desks.drawing.place(by).await?;
    let (_, drawn) = apart(place, move || picture::clean(&sent)).await?;
    drawn.map_err(|refused| {
        let to_do = to_do(refused);
        Problem::new(
            Code::PictureRefused,
            format!("{refused} Nothing was changed."),
            to_do,
        )
    })
}

/// What to do about a file that is not taken. The limits of a file are said only to one that may be
/// over them.
pub(crate) fn to_do(refused: Refused) -> &'static str {
    match refused {
        Refused::TooManyBytes | Refused::TooWide => {
            "Send a still PNG, JPEG or WebP picture of at most 512 KB and 1024 pixels a side. A photo from a phone has to be saved smaller first."
        }
        Refused::TooManyWebpBytes => "Save it as PNG and send that.",
        Refused::OtherKind | Refused::Animated => "Send a still PNG, JPEG or WebP picture.",
        Refused::Broken => "Save it again and send that.",
    }
}

/// Where the picture that was just set is shown and cannot be seen. One for light screens is shown on dark
/// ones too, as long as there is none for those.
fn hard_to_see(picture: &Picture, dark: bool, now: &LookNow) -> Vec<Note> {
    let mut notes = Vec::new();
    if !dark && !picture.is_seen_on(Screen::Light) {
        notes.push(Note::new(
            "picture_unseen_on_light",
            "This picture can hardly be seen on a light screen: nearly all of it has the shade of the page there.",
            "Set a darker one. One that is made for dark screens is set as the picture for dark screens.",
        ));
    }
    if (dark || now.set.picture_dark.is_none()) && !picture.is_seen_on(Screen::Dark) {
        let fix = match dark {
            true => "Set a lighter one.",
            false => {
                "Set a lighter one as the picture for dark screens. This one then stays for light screens."
            }
        };
        notes.push(Note::new(
            "picture_unseen_on_dark",
            "This picture can hardly be seen on a dark screen: nearly all of it has the shade of the page there.",
            fix,
        ));
    }
    notes
}

async fn made<S: Storage>(call: Call<S>, change: LookChange) -> Result<LookNow, Problem> {
    let app = wanted(&call)?;
    let changed = call
        .storage
        .change_look(&call.by, app.as_ref(), call.version, &change)
        .await;
    changed.map_err(failed)
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let app = wanted(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let change = LookChange {
        colour: body.may_end("colour", colour),
        line: body.may_end("line", words),
        help_address: body.may_end("help_address", link),
        terms_address: body.may_end("terms_address", link),
        privacy_address: body.may_end("privacy_address", link),
        ..LookChange::default()
    };
    body.done(Some(()))?;
    let changed = call
        .storage
        .change_look(&call.by, app.as_ref(), call.version, &change)
        .await;
    Ok(LookShown::answer(changed.map_err(failed)?))
}
