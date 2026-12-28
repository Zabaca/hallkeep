//! The keys for SAML (ticket 32b), and what apps are told of the organization's login.

use axum::http::Method;
use hallkeep_core::{
    AppId, Mention, NewSamlKey, Permission, SamlGiven, SamlKeyFailure, SamlKeyId, SamlKeyState,
    SamlKeys, saml_login_id, saml_signs_in_at,
};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::plans::words::named;
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Route};
use crate::rules;
use crate::saml::CertificateShown;
use crate::shown::Note;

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
            "From then on this key signs every answer to apps with SAML. The one that did stays beside it.",
            Permission::ManageApps,
            Shape::of::<SamlLogin>(),
            sign,
        )
        .more("An app that does not have its certificate by then lets nobody in. The way back is the same request with the other key."),
        Route::inside(
            Method::DELETE,
            "/saml/keys/{saml_key}",
            "end_saml_key",
            "Ends the key for SAML that does not sign, for good.",
            Permission::ManageApps,
            Shape::of::<SamlLogin>(),
            end,
        )
        .more("Apps are told of its certificate no longer. End one that somebody else may have at once: until then the metadata names it."),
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
    /// What is to be done. Often there is nothing.
    notes: Vec<Note>,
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

/// `active`: it signs. `next`: it was made to sign after that. `former`: it did sign, and can again.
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
            let told = call.saml.told(keys).into_iter();
            let mut signs = told.filter(|(id, _)| *id == keys.active().id);
            certificate = signs.next().map(|(_, text)| text.pem);
            if certificate.is_none() {
                notes.push(closed(SamlKeyState::Active));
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
        for key in [Some(keys.active()), keys.beside()].into_iter().flatten() {
            let at = told.iter().position(|(id, _)| *id == key.id);
            let certificate = at.map(|at| told.remove(at).1.into());
            if certificate.is_none() {
                notes.push(closed(key.state));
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
        notes,
    }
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

async fn sign<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    // Before anybody is asked for their word, too: what they are shown of the key is what its row says, and
    // one that does not open could be anybody's.
    if let Some(keys) = there(&call).await? {
        let is_there = [Some(keys.active()), keys.beside()]
            .into_iter()
            .flatten()
            .any(|key| key.id == wanted);
        if is_there && !call.saml.told(&keys).iter().any(|(id, _)| *id == wanted) {
            return Err(Problem::new(
                Code::SamlKeyClosed,
                "This key does not open, so it would sign nothing, and nobody could sign in to an app with SAML.",
                "Whoever runs Hallkeep finds in its log what to do. If the key ring is lost, end this key and make another.",
            ));
        }
    }
    let keys = call.storage.sign_with_saml_key(&call.by, wanted, call.now);
    let keys = keys.await.map_err(failed)?;
    let given = call.storage.saml_given(&call.by).await.map_err(failed)?;
    let mut login = login(&call, Some(&keys));
    if !given.apps.is_empty() {
        let apps = these(&given, |app| {
            format!("{} ({})", named(&app.title), app.name)
        });
        login.notes.push(Note::new(
            "saml_apps_need_certificate",
            format!("These apps need the certificate of the key that signs now: {apps}. One that was not given it lets nobody in until it is."),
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
            SamlKeyFailure::Over => Self::new(
                Code::SamlKeyOver,
                "The certificate of this key has ended, and apps that look at it would let nobody in.",
                "End this key and make another one ready.",
            ),
        }
    }
}
