//! The keys for SAML (ticket 32b), and what apps are told of the organization's login.

use axum::http::Method;
use hallkeep_core::{
    AppId, Mention, NewSamlKey, Permission, SAML_APPS_NAMED, SamlGiven, SamlKeyFailure, SamlKeyId,
    SamlKeyState, SamlKeys, SamlSignsFor, saml_login_id, saml_signs_in_at,
};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::flag;
use crate::plans::words::{named, quoted};
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Route, a_reference};
use crate::rules;
use crate::saml::CertificateShown;
use crate::shown::{Note, Short};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[(
    "saml_key",
    "The id of one of the organization's keys for SAML, from `GET .../saml`.",
)];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/saml",
            "get_saml_login",
            "Shows what apps with SAML know the organization's login by, with its keys.",
            Permission::Read,
            Shape::of::<SamlLogin>(),
            show,
        )
        .more("The id and the addresses are the same before there is a key, and never change."),
        Route::inside(
            Method::POST,
            "/saml/keys",
            "add_saml_key",
            "Makes a key for SAML: the first one, which signs at once, or the next one beside it.",
            Permission::ManageApps,
            Shape::of::<SamlLogin>(),
            add,
        )
        .more("The first is also made with the first app that uses SAML. Make it before when the app wants the certificate first. The next one signs nothing until it is told to: give its certificate to each app, and then go over to it."),
        Route::inside(
            Method::POST,
            "/saml/keys/{saml_key}/sign",
            "sign_with_saml_key",
            "From then on this key signs what apps with SAML are told: every one, new ones, or one alone.",
            Permission::ManageApps,
            Shape::of::<SamlLogin>(),
            sign,
        )
        .more("An app that does not have its certificate by then lets nobody in. Most apps hold one certificate, so begin with \"apps_stay\", which changes nothing for the apps that are there. Then, for each: put the certificate into the app, and send the same request with \"app\". Without either, every app changes at once. The way back is the same request with the other key.")
        .takes::<SamlSignsForSent>(),
        Route::inside(
            Method::DELETE,
            "/saml/keys/{saml_key}",
            "end_saml_key",
            "Ends the key for SAML that does not sign, for good.",
            Permission::ManageApps,
            Shape::of::<SamlLogin>(),
            end,
        )
        .more("Apps are told of its certificate no longer. It does not end while an app stays with it. When somebody else may have it, have every app change at once and end it: until then the metadata names it. An app goes on trusting its certificate until that is taken out of the app itself."),
    ]
}

/// What apps know an organization's login by.
#[derive(Serialize, ToSchema)]
pub struct SamlLogin {
    /// Its entity id, or issuer.
    #[schema(example = "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: String,
    /// Where apps send people to sign in (single sign-on service), by redirect or by POST.
    #[schema(
        example = "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
    )]
    sign_in_address: String,
    /// Where its metadata is, once there is a key.
    #[schema(example = "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    metadata_address: String,
    /// None, one or two. The one that signs is the first.
    keys: Vec<SamlKeyShown>,
    /// The apps that are still answered with the key that signed before, by title. Every other app is answered with
    /// the one that signs.
    apps_staying: Vec<Short>,
    /// What is to be done. Often there is nothing.
    notes: Vec<Note>,
}

/// For whom the key signs from then on. Without any of it, for every app at once.
#[derive(ToSchema)]
#[schema(as = SamlSignsFor, example = json!({ "apps_stay": true }))]
#[allow(dead_code, reason = "it describes what `sign` reads")]
pub struct SamlSignsForSent {
    /// With true, for apps that are added after this. Each that is there stays with the key that it is answered
    /// with now, so nobody notices.
    #[schema(nullable = false)]
    apps_stay: Option<bool>,
    /// For this app alone, by its id or its short name, once it has the certificate. The key has to be the one that
    /// signs, or the one before for the way back.
    #[schema(nullable = false)]
    app: Option<String>,
}

/// One of the organization's keys for SAML.
#[derive(Serialize, ToSchema)]
#[schema(as = SamlKey)]
pub struct SamlKeyShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    state: SamlKeyStateShown,
    /// When it was made, or began or stopped to sign.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T12:00:00Z")]
    since: OffsetDateTime,
    /// Null when its private half does not open. Then it signs nothing, and apps are not told of it.
    #[schema(required = true)]
    certificate: Option<CertificateShown>,
}

/// `active`: it signs, but for the apps in `apps_staying`. `next`: it was made to sign after that. `former`: it did
/// sign, still does for those apps, and can again for the others.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = SamlKeyState)]
enum SamlKeyStateShown {
    Active,
    Next,
    Former,
}

/// What the organization's login is to an app with SAML that is not there yet, or was made just now.
pub struct ToAnApp {
    pub id: String,
    pub sign_in_address: String,
    /// Of the key that signs now, in PEM. None while there is no key, or it does not open.
    pub certificate: Option<String>,
    pub notes: Vec<Note>,
}

/// Reads what there is, and makes nothing: the first key stays a step of its own.
pub async fn to_an_app<S: Storage>(call: &Call<S>) -> Result<ToAnApp, Problem> {
    let keys = there(call).await?;
    let organization = call.organization();
    let id = saml_login_id(&call.issuer, call.by.organization());
    let mut notes = Vec::new();
    let mut certificate = None;
    match &keys {
        Some(keys) => {
            let told = call.saml.told(keys);
            let open: Vec<_> = told.iter().map(|(id, _)| *id).collect();
            let signs = told.iter().find(|(id, _)| *id == keys.active().id);
            certificate = signs.map(|(_, text)| text.pem.clone());
            if certificate.is_none() {
                notes.push(closed_active(keys, &open, organization));
            }
            notes.extend(two_keys(keys, organization));
        }
        None => notes.push(Note::new(
            "no_saml_key",
            "There is no key for SAML yet: no certificate to enter in the app, and nothing at the address of the metadata.",
            format!("Make it with \"POST /api/v1/organizations/{organization}/saml/keys\", and read this again. It is also made with the first app that uses SAML."),
        )),
    }
    Ok(ToAnApp {
        sign_in_address: saml_signs_in_at(&id),
        id,
        certificate,
        notes,
    })
}

/// Which of two certificates an app is told to take.
fn two_keys(keys: &SamlKeys, organization: &str) -> Option<Note> {
    let beside = keys.beside()?;
    let fix = match beside.state {
        SamlKeyState::Next => format!(
            "Give the app the other certificate too before you go over to it: \"GET /api/v1/organizations/{organization}/saml\" has both."
        ),
        // The metadata has the one from before first then.
        SamlKeyState::Active | SamlKeyState::Former if !keys.staying().is_empty() => {
            "If the app reads the metadata, look afterwards whether it kept this one: some keep only the first, which is the one from before until no app stays with that.".to_owned()
        }
        SamlKeyState::Active | SamlKeyState::Former => {
            "Nothing else is to be done for this app.".to_owned()
        }
    };
    Some(Note::new(
        "saml_two_keys",
        "There are two keys for SAML. The certificate here is that of the key that signs now, which is what an app that is added now gets.",
        fix,
    ))
}

/// Makes one where nothing else waits on the thread, since it can take a second.
pub async fn new_key<S: Storage>(call: &Call<S>) -> Result<NewSamlKey, Problem> {
    let (setup, organization, now) = (call.saml.clone(), call.by.organization(), call.now);
    let made = tokio::task::spawn_blocking(move || setup.new_key(organization, now)).await;
    made.map_err(Problem::failed)?.map_err(Problem::failed)
}

/// Some by name and the rest as a number.
pub fn these(given: &SamlGiven, name: impl FnMut(&Mention<AppId>) -> String) -> String {
    let named: Vec<_> = given.apps.iter().map(name).collect();
    let named = named.join(", ");
    match given.more {
        0 => named,
        more => format!("{named} and {more} more"),
    }
}

fn answer<S>(call: &Call<S>, keys: Option<&SamlKeys>) -> Answer {
    Answer::of(&login(call, keys))
}

fn login<S>(call: &Call<S>, keys: Option<&SamlKeys>) -> SamlLogin {
    let organization = call.organization();
    let id = saml_login_id(&call.issuer, call.by.organization());
    let mut notes = Vec::new();
    let mut shown = Vec::new();
    if let Some(keys) = keys {
        let mut told = call.saml.told(keys);
        let open: Vec<_> = told.iter().map(|(id, _)| *id).collect();
        for key in [Some(keys.active()), keys.beside()].into_iter().flatten() {
            let at = told.iter().position(|(id, _)| *id == key.id);
            let certificate = at.map(|at| told.remove(at).1.into());
            if certificate.is_none() {
                notes.push(
                    if key.state == SamlKeyState::Former && !keys.staying().is_empty() {
                        closed_for(&staying(keys))
                    } else if key.state == SamlKeyState::Active {
                        closed_active(keys, &open, organization)
                    } else {
                        closed(key.state)
                    },
                );
            }
            shown.push(SamlKeyShown {
                id: key.id.as_uuid(),
                state: match key.state {
                    SamlKeyState::Active => SamlKeyStateShown::Active,
                    SamlKeyState::Next => SamlKeyStateShown::Next,
                    SamlKeyState::Former => SamlKeyStateShown::Former,
                },
                since: key.since,
                certificate,
            });
        }
        if let Some(before) = keys.beside().filter(|_| !keys.staying().is_empty()) {
            notes.push(Note::new(
                "saml_apps_staying",
                format!(
                    "Still answered with the key from before, whose certificate ends on {}: {}.",
                    before.ends_at.date(),
                    staying(keys)
                ),
                if open.contains(&keys.active().id) {
                    format!("Give each the certificate of the key that signs, and then say so of it: \"POST /api/v1/organizations/{organization}/saml/keys/{}/sign\" with \"app\". The key from before can be ended when none is left.", keys.active().id)
                } else {
                    "Do not put them on the key that signs, which does not open. The note on that key says what to do.".to_owned()
                },
            ));
        }
        if keys.ends_soon(call.now) {
            let end = keys.active().ends_at.date();
            notes.push(Note::new(
                "saml_certificate_ends",
                format!("The certificate of the key that signs ends on {end}. Apps that look at it let nobody in from then on."),
                format!("Make the next key with \"POST /api/v1/organizations/{organization}/saml/keys\" if there is none, give its certificate to each app, and then go over to it."),
            ));
        }
    } else {
        notes.push(Note::new(
            "no_saml_key",
            "There is no key for SAML yet, and so no certificate. The first is made with the first app that uses SAML.",
            format!("If an app wants the certificate before that, make the key now: \"POST /api/v1/organizations/{organization}/saml/keys\"."),
        ));
    }
    SamlLogin {
        sign_in_address: saml_signs_in_at(&id),
        metadata_address: id.clone(),
        id,
        keys: shown,
        apps_staying: keys
            .map(SamlKeys::staying)
            .unwrap_or_default()
            .iter()
            .map(|app| Short::of(app.clone(), AppId::as_uuid))
            .collect(),
        notes,
    }
}

/// The apps that stay with the key from before, some by title and the rest as a number.
fn staying(keys: &SamlKeys) -> String {
    some_of(keys.staying().iter().map(|app| app.title.as_str()))
}

fn some_of<'a>(titles: impl ExactSizeIterator<Item = &'a str>) -> String {
    let all = titles.len();
    let named: Vec<_> = titles.take(SAML_APPS_NAMED).map(quoted).collect();
    let named = named.join(", ");
    match all.saturating_sub(SAML_APPS_NAMED) {
        0 => named,
        more => format!("{named} and {more} more"),
    }
}

/// Of the key that an app stays with. The other one is no way out by itself, since the app may not have it.
pub fn closed_for(apps: &str) -> Note {
    Note::new(
        "saml_key_closed",
        format!(
            "The key from before does not open, so nobody can sign in to the apps that stay with it: {apps}."
        ),
        "Whoever runs Hallkeep finds in its log what to do. If the key ring is lost, give the app the certificate of the key that signs, and say so of it.",
    )
}

/// Of the key that signs, when it does not open. The apps that stay with the one before get their people in as long as
/// that one opens, and to have a key sign for every app at once would put those out too.
pub fn closed_active(keys: &SamlKeys, open: &[SamlKeyId], organization: &str) -> Note {
    let before = keys
        .beside()
        .filter(|before| !keys.staying().is_empty() && open.contains(&before.id));
    let Some(before) = before else {
        return closed(SamlKeyState::Active);
    };
    Note::new(
        "saml_key_closed",
        format!(
            "The key that signs does not open, so nobody can sign in to the apps with SAML that are answered with it, and to none that is added now. Those that stay with the key from before are not touched by it: {}.",
            staying(keys)
        ),
        format!(
            "Whoever runs Hallkeep finds in its log what to do. If the key ring is lost, give each app that is answered with this key the certificate of the key from before, and then say so of it: \"POST /api/v1/organizations/{organization}/saml/keys/{}/sign\" with \"app\". Once every app stays with that key, send the same with \"apps_stay\": true, and end this one.",
            before.id
        ),
    )
}

/// Of a key that signs nothing. What is wrong with it is in the log, for whoever runs Hallkeep.
pub fn closed(state: SamlKeyState) -> Note {
    if state == SamlKeyState::Active {
        Note::new(
            "saml_key_closed",
            "The key that signs does not open, so nobody can sign in to an app with SAML.",
            "Whoever runs Hallkeep finds in its log what to do. If the key ring is lost, go over to another key, whose certificate each app has to have.",
        )
    } else {
        Note::new(
            "saml_key_closed",
            "The key beside the one that signs does not open. It can sign nothing, and apps are not told of it.",
            "Whoever runs Hallkeep finds in its log what to do. If the key ring is lost, end this key and make another.",
        )
    }
}

fn wanted<S>(call: &Call<S>) -> Result<SamlKeyId, Problem> {
    let id = rules::uuid(call.name("saml_key")).map(SamlKeyId::from_uuid);
    id.ok_or_else(|| SamlKeyFailure::NotThere.into())
}

async fn there<S: Storage>(call: &Call<S>) -> Result<Option<SamlKeys>, Problem> {
    call.storage.saml_keys(&call.by).await.map_err(failed)
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let keys = there(&call).await?;
    Ok(answer(&call, keys.as_ref()))
}

async fn add<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let keys = there(&call).await?;
    // Before one is made, which takes a while.
    if keys.as_ref().is_some_and(|keys| keys.beside().is_some()) {
        return Err(SamlKeyFailure::AlreadyBeside.into());
    }
    let new = new_key(&call).await?;
    let keys = match keys {
        None => call.storage.begin_saml(&call.by, &new, call.now).await,
        Some(_) => {
            let next = call.storage.add_next_saml_key(&call.by, &new, call.now);
            next.await
        }
    };
    Ok(answer(&call, Some(&keys.map_err(failed)?)))
}

async fn sign<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let apps_stay = body.may("apps_stay", flag).unwrap_or(false);
    let app = body.may("app", |value| a_reference(value, AppId::from_uuid));
    if apps_stay && app.is_some() {
        body.fault(
            "app",
            "It is either for one app, or for new ones while those that are there stay.",
            "Send \"apps_stay\" first, and then \"app\" once for each app that has the certificate.",
        );
    }
    body.done(Some(()))?;
    let signs_for = match app {
        Some(app) => SamlSignsFor::App(app),
        None if apps_stay => SamlSignsFor::New,
        None => SamlSignsFor::Every,
    };
    let wanted = wanted(&call)?;
    // Before anybody is asked for their word, too: what they are shown of the key is what its row says, and
    // one that does not open could be anybody's.
    if let Some(keys) = there(&call).await? {
        let is_there = [Some(keys.active()), keys.beside()]
            .into_iter()
            .flatten()
            .any(|key| key.id == wanted);
        let open = call.saml.told(&keys);
        // When none opens nobody gets in anyway, and a key ends only once no app stays with it: without this
        // there would be no way to another one.
        let is_way_out = open.is_empty()
            && keys.active().id == wanted
            && matches!(signs_for, SamlSignsFor::Every);
        if is_there && !is_way_out && !open.iter().any(|(id, _)| *id == wanted) {
            return Err(Problem::new(
                Code::SamlKeyClosed,
                "This key does not open, so it would sign nothing, and nobody could sign in to an app with SAML.",
                "Whoever runs Hallkeep finds in its log what to do. If the key ring is lost, end this key and make another.",
            ));
        }
    }
    // Whoever reads it opens these, so it is those that change by this and no others.
    let of_the_app = |problem: Problem| match problem.code {
        Code::AppNotFound => problem.at("app"),
        _ => problem,
    };
    let given = call.storage.saml_given(&call.by, wanted, &signs_for).await;
    let given = given.map_err(|error| of_the_app(failed(error)))?;
    let keys = call
        .storage
        .sign_with_saml_key(&call.by, wanted, &signs_for, call.now);
    let keys = keys.await.map_err(|error| of_the_app(failed(error)))?;
    let mut login = login(&call, Some(&keys));
    if !given.apps.is_empty() {
        let apps = these(&given, |app| {
            format!("{} ({})", named(&app.title), app.name)
        });
        login.notes.push(Note::new(
            "saml_apps_need_certificate",
            format!("These apps are answered with this key now and need its certificate: {apps}. One that was not given it lets nobody in until it is."),
            "Open each of them once. The way back is the same request with the other key.",
        ));
    }
    Ok(Answer::of(&login))
}

async fn end<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let keys = call.storage.end_saml_key(&call.by, wanted(&call)?).await;
    Ok(answer(&call, Some(&keys.map_err(failed)?)))
}

impl From<SamlKeyFailure> for Problem {
    fn from(why: SamlKeyFailure) -> Self {
        match why {
            SamlKeyFailure::NoneYet => Self::new(
                Code::SamlKeyNotFound,
                "The organization has no key for SAML yet.",
                "Add an app that uses SAML, with which it is made, or make it with \"POST /api/v1/organizations/{organization}/saml/keys\".",
            ),
            SamlKeyFailure::NotThere => Self::new(
                Code::SamlKeyNotFound,
                "The organization has no such key for SAML, or has it no more.",
                "Read which keys there are now with \"GET /api/v1/organizations/{organization}/saml\", then decide again.",
            ),
            SamlKeyFailure::AlreadyBeside => Self::new(
                Code::SamlKeyExists,
                "There is a second key beside the one that signs, and there can be only one. No key was made.",
                "\"GET /api/v1/organizations/{organization}/saml\" says which one it is. Go over to it if it is the next one. If it is the one before, end it once every app has the new certificate, and then make another.",
            ),
            SamlKeyFailure::Signs => Self::new(
                Code::SamlKeySigns,
                "This key signs every answer to apps that use SAML, so it cannot be ended.",
                "Make another key ready, add its certificate at each app and go over to it. Then end this one.",
            ),
            SamlKeyFailure::SignsFor(titles) => Self::new(
                Code::SamlKeySigns,
                format!(
                    "This key still signs for {}, so it cannot be ended: nobody could sign in there.",
                    some_of(titles.iter().map(String::as_str))
                ),
                "Give each of them the certificate of the key that signs now, and say so of it: \"POST /api/v1/organizations/{organization}/saml/keys/KEY/sign\" with \"app\", where KEY is the id of the one that signs. When somebody else may have this key, have the other one sign for every app at once, and then end this one: nobody gets in to those until each has the new certificate.",
            ),
            SamlKeyFailure::NotBegun => Self::new(
                Code::SamlKeyNotBegun,
                "This key has signed nothing yet, so no app by itself can go over to it.",
                "Have it sign for new apps first, while those that are there stay: the same request with \"apps_stay\": true. Then say it of each app that has the certificate.",
            ),
            SamlKeyFailure::Over => Self::new(
                Code::SamlKeyOver,
                "The certificate of this key has ended, and apps that look at it would let nobody in.",
                "End this key and make another one ready.",
            ),
        }
    }
}
