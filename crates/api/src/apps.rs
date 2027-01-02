//! Apps and how each is connected. Whoever adds one with OpenID Connect is told everything that the app's own
//! settings page asks for.

use std::collections::{BTreeMap, HashMap};

use axum::http::Method;
use hallkeep_config::templates::Own;
use hallkeep_core::{
    App, AppChange, AppConnection, AppId, AppSignIns, AppStanding, IdsMissing, Made, NewApp,
    NotKnown, OidcAddresses, OidcConnection, Permission, Pointed, Ref, Thing, Works,
};
use hallkeep_keys::TokenKind;
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::access::{LackingNames, lacking_names};
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{flag, wrong};
use crate::log::{GoneForGood, known_kinds};
use crate::plans::words::{count, named};
use crate::problem::{Problem, told};
use crate::route::{Answer, Call, Parameter, Route, SEARCH, Takes, page, search};
use crate::saml::{
    Basics, STAY_IN, SameSamlId, SamlSettings, SamlShown, SamlToAdd, SamlToChange, Sent,
};
use crate::saml_keys;
use crate::shown::{List, Note};
use crate::templates::{InTheApp, OfTemplate, from_template, own};
use crate::{Storage, rules, saml};

const SAML_ID: Parameter = Parameter {
    name: "saml_id",
    what: "Only those that call themselves exactly this with SAML (entity id). One that is added beside them counts as the same app, unless \"another_account\" says that it has people of its own.",
    example: "https://notes.example.com",
    takes: Takes::Text,
};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/apps",
            "list_apps",
            "Lists the apps that belong to the organization.",
            Permission::Read,
            Shape::list_of::<AppListed>(),
            list,
        )
        .lists(&[SEARCH, SAML_ID]),
        Route::inside(
            Method::POST,
            "/apps",
            "add_app",
            "Adds an app that signs people in with OpenID Connect, or with SAML.",
            Permission::ManageApps,
            Shape::of::<AppInFull>(),
            add,
        )
        .more("The answer has all that the app's own settings page asks for, and with OpenID Connect its secret, which is never shown again. Nobody can open the app until they are given access. With SAML, \"saml_settings\" is what the app has to be given, and the organization's first key for it is made if there is none.")
        .takes::<AppToAdd>()
        .creates()
        .tells_version(),
        Route::inside(
            Method::GET,
            "/apps/{app}",
            "get_app",
            "Shows one app, with what its own settings page asks for, but for the secret.",
            Permission::Read,
            Shape::of::<AppToShow>(),
            show,
        )
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/apps/{app}",
            "change_app",
            "Changes what is sent of an app, and leaves the rest as it is.",
            Permission::ManageApps,
            Shape::of::<AppToShow>(),
            change,
        )
        .more("A list that is sent takes the place of the whole list that is there. Its id, its client id and whether it is public never change. Send \"saml\" without anything beside it; \"apps/{app}/saml/check\" shows before what it would do.")
        .takes::<AppToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::DELETE,
            "/apps/{app}",
            "remove_app",
            "Removes an app, and with it all access to it.",
            Permission::ManageApps,
            Shape::of::<AppShown>(),
            remove,
        )
        .more("Nobody can sign in to it any more. One with OpenID Connect gets another client id and secret when it is added again. Whoever is in one with SAML stays in until it ends that itself. What goes, and nobody can make again, is in \"for_good\" of the app: read it first, and send the kinds of it that you read. With any of that the request of an agent that has to ask waits for a person. One that need not ask removes it at once. A person needs a sign-in from the last 15 minutes. To stop it for a while, set \"enabled\" to false instead. The answer is the app as it was.")
        .filtered(&[Parameter {
            name: "for_good",
            what: "The kinds of what goes for good that you know of, by the names of the fields that are not 0 or false in the app's `for_good`, with commas between them. When something of another kind goes too, nothing is removed, and the answer is `goes_for_good`. Empty when you know of none. Without it the app goes with whatever there is. An agent that has to ask waits for a person all the same.",
            example: "ids,saml",
            takes: Takes::Text,
        }])
        .versioned(),
        Route::inside(
            Method::POST,
            "/apps/{app}/secret",
            "new_app_secret",
            "Makes a new secret for an app, in place of the one it has.",
            Permission::ManageApps,
            Shape::of::<AppInFull>(),
            new_secret,
        )
        .more("The one before stops working at once, so nobody can sign in to the app until it has the new one. Where people came from another login server and no id is kept by which the app knows them, it is `ids_not_kept`, unless more of them have opened it from here than have not. When it would know only some of them again, the secret is made, and \"notes\" says how many. When it waits for a person, `secret` in that answer is the new one: it is good only once they have said yes, and the one before is good until then.")
        .filtered(&[Parameter {
            name: "without_ids",
            what: "Whether to make it all the same when no id is kept by which the app knows people who came from another login server: it never was there, or is to take everybody for somebody new. Without it, false.",
            example: "true",
            takes: Takes::Flag,
        }])
        .versioned()
        .tells_version(),
    ]
}

/// An app.
#[derive(Serialize, ToSchema)]
#[schema(as = App)]
pub struct AppShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "grafana-prod")]
    name: String,
    #[schema(example = "Grafana")]
    title: String,
    /// Whether anyone can sign in to it at all.
    #[schema(example = true)]
    enabled: bool,
    /// Goes up with each change. Send it as `If-Match` with a change that rests on what you read.
    #[schema(example = 3)]
    version: i64,
    /// How many times access to it was given, each to a person or a group. With 0, nobody can open
    /// it.
    #[schema(example = 0)]
    grants: i64,
    /// Where the page with a person's apps leads. Without one the app is named there and is no link, but for one
    /// with SAML: people come from there to where it takes answers.
    #[schema(required = true, example = "https://grafana.example.com/")]
    launch_address: Option<String>,
    /// Whether it needs a first and a last name of each person. Whoever lacks one is let in all the same,
    /// and is named where the app is shown and where access is given.
    #[schema(example = false)]
    needs_full_name: bool,
    /// The name of the template that it was made from. Null for an app that was written out. It changes nothing
    /// of what the app is or does.
    #[schema(required = true, example = "grafana")]
    template: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
    /// Null for an app that uses SAML.
    #[schema(required = true)]
    oidc: Option<Oidc>,
    /// Null for an app that uses OpenID Connect, or that has a front check.
    #[schema(required = true)]
    saml: Option<SamlShown>,
}

/// How an app is connected with OpenID Connect.
#[derive(Serialize, ToSchema)]
pub struct Oidc {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    client_id: String,
    /// Whether the app cannot keep a secret, as in a browser or on a phone, and so has none.
    #[schema(example = false)]
    public: bool,
    #[schema(example = true)]
    pkce_required: bool,
    /// Where people may be sent after they signed in. Compared exactly.
    #[schema(example = json!(["https://grafana.example.com/login/generic_oauth"]))]
    redirect_addresses: Vec<String>,
    /// Where the app's front check takes people back after they signed in, which is allowed beside the
    /// list. It comes and goes with the front check, and cannot be changed here.
    #[schema(required = true, example = json!(null))]
    front_check_address: Option<String>,
    /// Where people may be sent after they signed out.
    #[schema(example = json!([]))]
    logout_addresses: Vec<String>,
    /// Whether the ID token names the person's groups and roles too, for an app that reads them only
    /// there.
    #[schema(example = false)]
    groups_in_id_token: bool,
    /// Whether the ID token has the person's name and address too, as far as the app asks for them, for
    /// an app that reads them only there. A change counts from the next sign-in to the app: one that is
    /// signed in gets what it got before at each refresh, until that sign-in ends.
    #[schema(example = false)]
    profile_in_id_token: bool,
    /// Whether the app gets a refresh token when it asks for one (`offline_access`).
    #[schema(example = false)]
    offline_access: bool,
    /// Whether that token goes on working when the person signs out of Hallkeep.
    #[schema(example = false)]
    outlasts_sign_out: bool,
    /// Where the app is told that someone signed out, without their browser (back-channel logout).
    #[schema(required = true, example = json!(null))]
    tell_sign_out_address: Option<String>,
}

impl From<App> for AppShown {
    fn from(app: App) -> Self {
        let (oidc, saml) = match app.connection {
            AppConnection::Oidc(oidc) => (Some(oidc.into()), None),
            AppConnection::Saml(saml) => (None, Some((*saml).into())),
        };
        Self {
            id: app.id.as_uuid(),
            name: app.name,
            title: app.title,
            enabled: app.enabled,
            version: app.version,
            grants: app.grants,
            launch_address: app.launch_address,
            needs_full_name: app.needs_full_name,
            template: app.template,
            created_at: app.created_at,
            oidc,
            saml,
        }
    }
}

impl From<OidcConnection> for Oidc {
    fn from(oidc: OidcConnection) -> Self {
        Self {
            client_id: oidc.client_id,
            public: oidc.public,
            pkce_required: oidc.pkce_required,
            redirect_addresses: oidc.redirect_addresses,
            front_check_address: oidc.front_check_address,
            logout_addresses: oidc.logout_addresses,
            groups_in_id_token: oidc.groups_in_id_token,
            profile_in_id_token: oidc.profile_in_id_token,
            offline_access: oidc.offline_access,
            outlasts_sign_out: oidc.outlasts_sign_out,
            tell_sign_out_address: oidc.tell_sign_out_address,
        }
    }
}

/// An app, with how signing in to it goes.
#[derive(Serialize, ToSchema)]
pub struct AppListed {
    #[serde(flatten)]
    app: AppShown,
    /// Null for an app that uses SAML, which never says whether somebody got in, for a caller who may not read
    /// the audit log, and when it takes too long to find out.
    #[schema(required = true)]
    sign_ins: Option<SignIns>,
}

/// Whether an app gets people in, as it is set now. The latest that counts says it. An explanation goes by
/// the same.
#[derive(Clone, Serialize, ToSchema)]
#[schema(as = AppSignIns)]
pub struct SignIns {
    state: SignInsState,
    /// Whether anybody ever got in, however it was set then and however long ago that was. With
    /// `stopped` it tells an app that was never set up right from one that worked.
    #[schema(example = true)]
    ever_worked: bool,
    /// When it last got somebody of this organization in. Null in every other state, and for an app that
    /// works and got only people of other organizations in.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-01-10T09:30:00Z")]
    last_at: Option<OffsetDateTime>,
    /// Since when nobody got in. Null in every other state.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    stopped_since: Option<OffsetDateTime>,
    /// Why it is not known. Null in every other state, and while somebody is on their way in for the first
    /// time.
    #[schema(required = true, example = json!(null))]
    why: Option<WhyNotKnown>,
    /// With `changed` when that was, and with `unfinished` when the first of them was. Otherwise null.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    why_since: Option<OffsetDateTime>,
    /// With `unfinished` how many sign-ins, of the last ones that are looked at. Otherwise null.
    #[schema(required = true, example = json!(null))]
    unfinished: Option<u32>,
    /// Of the last that went wrong, for `GET .../explanation?reference=`. Beside `works` and `not_known` it
    /// is something that anyone can have sent in the app's name, and says nothing against it. Null when
    /// nothing went wrong, and when the app was sent somebody and never came for them: then ask by the
    /// person.
    #[schema(required = true, example = json!(null))]
    reference: Option<String>,
}

/// `never_tried`: nobody has come to it yet. `works`: it got somebody in since it was last set in another
/// way, and nothing that counts went wrong since. `stopped`: an app that worked came with somebody's code
/// and could not use it, and nobody got in since. Without `ever_worked` nobody ever got in, and whatever
/// went wrong counts. `not_known`: nothing that counts is known since it was set in another way, or any more.
/// `why` says which.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AppSignInsState)]
enum SignInsState {
    NeverTried,
    Works,
    Stopped,
    NotKnown,
}

/// `changed`: nobody of this organization got in since the app was set in another way, which is usual.
/// `long_ago`: somebody may have, and nothing that is kept says it any more. `unfinished`: at least the last
/// three sign-ins were begun and nothing came of them, which wants a look.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = WhyAppSignInsNotKnown)]
enum WhyNotKnown {
    Changed,
    LongAgo,
    Unfinished,
}

impl From<AppSignIns> for SignIns {
    fn from(known: AppSignIns) -> Self {
        let (state, last_at, stopped_since) = match known.standing {
            AppStanding::NeverTried => (SignInsState::NeverTried, None, None),
            AppStanding::Works(Works::At(at)) => (SignInsState::Works, Some(at), None),
            AppStanding::Works(Works::ForOthers) => (SignInsState::Works, None, None),
            AppStanding::Stopped { since } => (SignInsState::Stopped, None, Some(since)),
            AppStanding::NotKnown(_) => (SignInsState::NotKnown, None, None),
        };
        let (why, why_since, unfinished) = match known.standing {
            AppStanding::NotKnown(Some(why)) => match why {
                NotKnown::Changed { at } => (Some(WhyNotKnown::Changed), Some(at), None),
                NotKnown::LongAgo => (Some(WhyNotKnown::LongAgo), None, None),
                NotKnown::Unfinished { times, since } => {
                    (Some(WhyNotKnown::Unfinished), Some(since), Some(times))
                }
            },
            _ => (None, None, None),
        };
        Self {
            state,
            ever_worked: known.ever_worked,
            last_at,
            stopped_since,
            why,
            why_since,
            unfinished,
            reference: known.reference,
        }
    }
}

/// How signing in goes at these apps. It is told beside them, so where it cannot be found out they are
/// shown all the same.
async fn sign_ins<S: Storage>(call: &Call<S>, apps: &[AppId]) -> HashMap<AppId, SignIns> {
    if !call.by.may(Permission::ReadAuditLog) {
        return HashMap::new();
    }
    match call.storage.app_standings(&call.by, apps, call.now).await {
        Ok(standings) => standings
            .into_iter()
            .map(|(app, standing)| (app, standing.into()))
            .collect(),
        Err(error) => {
            tracing::warn!(code = "sign_ins_not_read", %error, "Whether apps work could not be found out, so they are shown without it.");
            HashMap::new()
        }
    }
}

/// An app, with what to enter in its own settings.
#[derive(Serialize, ToSchema)]
pub struct AppInFull {
    #[serde(flatten)]
    app: AppShown,
    /// Null for an app that uses SAML.
    #[schema(required = true)]
    settings: Option<Settings>,
    /// The same for an app that uses SAML. Null for any other, and when it could not be read.
    #[schema(required = true)]
    saml_settings: Option<SamlSettings>,
    /// What is still to be done, or to be known.
    notes: Vec<Note>,
    /// What to put where in the app, when a template made it just now.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    in_the_app: Option<InTheApp>,
}

/// An app, with the configuration file that it comes from.
#[derive(Serialize, ToSchema)]
pub struct AppToShow {
    #[serde(flatten)]
    app: AppInFull,
    /// Null for an app that uses SAML, which never says whether somebody got in, for a caller who may not read
    /// the audit log, and when it takes too long to find out.
    #[schema(required = true)]
    sign_ins: Option<SignIns>,
    /// Who here lacks a first or a last name that the app needs. Null when it needs none, when nobody
    /// here who may open it lacks one, and when `lacking_names_not_looked_up` is true.
    #[schema(required = true)]
    lacking_names: Option<LackingNames>,
    /// The app needs the two, and who lacks one could not be looked up. So the answer says neither that
    /// somebody does nor that nobody does.
    #[schema(example = false)]
    lacking_names_not_looked_up: bool,
    /// The other apps here with the same `saml.id`. Null for an app that uses OpenID Connect, and when they could
    /// not be read.
    #[schema(required = true, example = json!(null))]
    same_saml_id: Option<Vec<SameSamlId>>,
    /// The configuration file that sets this. Null when none does.
    #[schema(required = true, example = "hallkeep.toml")]
    set_by_file: Option<String>,
    /// What goes with it when it is removed, and nobody can make again.
    for_good: GoneForGood,
}

/// What the app's own settings page asks for. Many apps need only `issuer`, `client_id` and
/// `client_secret`, and find the rest themselves.
#[derive(Serialize, ToSchema)]
pub struct Settings {
    #[schema(example = "https://login.example.com")]
    issuer: String,
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    client_id: String,
    /// Only in the answer that made it. After that it is null, and `notes` says how to get another.
    #[schema(required = true, example = "hk_app_...")]
    client_secret: Option<String>,
    /// How the app proves itself: with its secret, by either of the two usual ways, or not at all.
    #[schema(example = json!(["client_secret_basic", "client_secret_post"]))]
    client_authentication: Vec<&'static str>,
    #[schema(example = "code")]
    response_type: &'static str,
    #[schema(example = "S256")]
    pkce_method: &'static str,
    /// The first is always needed. With `groups` or `roles` the app is told those of the person.
    #[schema(example = json!(["openid", "profile", "email", "groups", "roles"]))]
    scopes: Vec<&'static str>,
    #[schema(example = "https://login.example.com/.well-known/openid-configuration")]
    discovery_address: String,
    #[schema(example = "https://login.example.com/oauth/authorize")]
    authorization_address: String,
    #[schema(example = "https://login.example.com/oauth/token")]
    token_address: String,
    #[schema(example = "https://login.example.com/oauth/userinfo")]
    userinfo_address: String,
    #[schema(example = "https://login.example.com/oauth/keys")]
    keys_address: String,
    #[schema(example = "https://login.example.com/oauth/sign-out")]
    sign_out_address: String,
}

impl AppInFull {
    async fn of<S: Storage>(app: App, call: &Call<S>, secret: Option<&str>) -> Self {
        let organization = call.organization();
        let oidc = app.oidc();
        let name = named(&app.name);
        let mut notes = Vec::new();
        if app.grants == 0 {
            notes.push(Note::new(
                "nobody_has_access",
                "Nobody can open this app yet, not even an owner.",
                format!(
                    "Give a person or a group access: \"POST /api/v1/organizations/{organization}/access\" with {{\"app\": \"{0}\", \"group\": \"...\"}}, or \"hallkeep access grant --app {0} --group ...\".",
                    name
                ),
            ));
        }
        if oidc.is_some_and(|oidc| {
            oidc.redirect_addresses.is_empty() && oidc.front_check_address.is_none()
        }) {
            notes.push(Note::new(
                "no_redirect_address",
                "Nobody can sign in to this app yet: it has neither a front check nor an address to send people back to.",
                format!(
                    "Put a front check before it: \"POST /api/v1/organizations/{organization}/apps/{0}/front-check\", or \"hallkeep front-check add {0} --host ...\". If the app signs people in by itself, give its \"oidc.redirect_addresses\", or \"hallkeep app change {0} --redirect ...\".",
                    name
                ),
            ));
        }
        if !app.enabled {
            let stay_in = match oidc {
                Some(_) => String::new(),
                None => format!(" {STAY_IN}"),
            };
            notes.push(Note::new(
                "app_is_off",
                format!("The app is turned off, so nobody can open it, whatever access they have.{stay_in}"),
                "Change \"enabled\" to true when it should work again.",
            ));
        }
        if secret.is_some() {
            notes.push(Note::new(
                "secret_shown_once",
                "The client secret is in this answer and is never shown again. Nobody can sign in to the app until it has it.",
                "Put it in the app's settings now, and nowhere that others can read.",
            ));
        } else if oidc.is_some_and(|oidc| !oidc.public) {
            notes.push(Note::new(
                "secret_not_shown",
                "The app has a client secret. Hallkeep keeps only its hash, so nobody can be shown it again.",
                format!(
                    "If it is lost, make another: \"POST /api/v1/organizations/{organization}/apps/{0}/secret\", or \"hallkeep app new-secret {0}\". The one before then stops working.",
                    name
                ),
            ));
        }
        let (saml_settings, about_key) = saml::settings(call, &app).await.unzip();
        if app.saml().is_some_and(|one| one.checks_requests) {
            notes.push(Note::new(
                "saml_requests_checked",
                "Each request of this app has to be signed, and has to come by redirect: one that is posted lets nobody in.",
                "If the app posts its requests, change \"saml.checks_requests\" to false.",
            ));
        }
        if app.saml().is_some_and(|one| one.answers_anyway) {
            notes.push(saml::answered_anyway(&app.title));
        }
        notes.extend(about_key.into_iter().flatten());
        let settings = oidc.map(|oidc| Settings::of(oidc, call, secret));
        Self {
            app: app.into(),
            settings,
            saml_settings,
            notes,
            in_the_app: None,
        }
    }
}

impl Settings {
    fn of<S>(oidc: &OidcConnection, call: &Call<S>, secret: Option<&str>) -> Self {
        let addresses = OidcAddresses::of(&call.issuer);
        Self {
            issuer: call.issuer.to_string(),
            client_id: oidc.client_id.clone(),
            client_secret: secret.map(str::to_owned),
            client_authentication: if oidc.public {
                vec!["none"]
            } else {
                vec!["client_secret_basic", "client_secret_post"]
            },
            response_type: "code",
            pkce_method: "S256",
            scopes: vec!["openid", "profile", "email", "groups", "roles"],
            discovery_address: addresses.discovery,
            authorization_address: addresses.authorization,
            token_address: addresses.token,
            userinfo_address: addresses.userinfo,
            keys_address: addresses.keys,
            sign_out_address: addresses.sign_out,
        }
    }
}

/// An app to add.
#[derive(ToSchema)]
#[schema(example = json!({
    "name": "grafana-prod",
    "title": "Grafana",
    "oidc": { "redirect_addresses": ["https://grafana.example.com/login/generic_oauth"] }
}))]
#[allow(dead_code, reason = "it describes what `add` reads")]
pub struct AppToAdd {
    /// The name of a template (`GET .../templates`). What it says of the app stands for whatever is
    /// left out here, and the answer says what to put where in the app.
    #[schema(nullable = false, example = "grafana")]
    template: Option<String>,
    /// What the template asks for, by name, such as {"app_url": "https://grafana.example.com"}.
    #[schema(nullable = false, example = json!({"app_url": "https://grafana.example.com"}))]
    blanks: Option<BTreeMap<String, String>>,
    /// Unique among the apps, for addresses, files and commands: small letters, digits and hyphens.
    /// Has to be there without a template.
    #[schema(
        max_length = 63,
        pattern = "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$",
        nullable = false
    )]
    name: Option<String>,
    /// What people read. Without it, the name.
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
    /// Where the page with a person's apps leads. Without one the app is named there and is no link, but for one
    /// with SAML: people come from there to where it takes answers.
    #[schema(max_length = 2000, nullable = false)]
    launch_address: Option<String>,
    /// Whether it needs a first and a last name of each person, so that whoever lacks one is named.
    /// Without this, false.
    #[schema(nullable = false)]
    needs_full_name: Option<bool>,
    /// For an app that uses OpenID Connect, and for one that gets a front check. Every app has
    /// this or `saml`, or a template that says it.
    #[schema(nullable = false)]
    oidc: Option<OidcToAdd>,
    /// For an app that uses SAML.
    #[schema(nullable = false)]
    saml: Option<SamlToAdd>,
}

/// How to connect it.
#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what `add` reads")]
pub struct OidcToAdd {
    /// Where people may be sent after they signed in, which the app's documentation calls its
    /// redirect URI or callback URL. Compared exactly. `https`, or `http` on the same machine. Leave it
    /// out for an app that knows nothing of sign-in and gets a front check, which brings its own.
    #[schema(min_items = 1, max_items = 50, nullable = false)]
    redirect_addresses: Option<Vec<String>>,
    /// Where people may be sent after they signed out.
    #[schema(max_items = 50, nullable = false)]
    logout_addresses: Option<Vec<String>>,
    /// Whether the app cannot keep a secret, as in a browser or on a phone. It then gets none, and
    /// has to use PKCE. Without this, false.
    #[schema(nullable = false)]
    public: Option<bool>,
    /// Turn it off only for an app that cannot do PKCE. Without this, true.
    #[schema(nullable = false)]
    pkce_required: Option<bool>,
    /// Whether the ID token names the person's groups and roles too, for an app that reads them only
    /// there. Without this, false.
    #[schema(nullable = false)]
    groups_in_id_token: Option<bool>,
    /// Whether the ID token has the person's name and address too, as far as the app asks for them, for
    /// an app that reads them only there. Without this, false.
    #[schema(nullable = false)]
    profile_in_id_token: Option<bool>,
    /// Whether it gets a refresh token when it asks for one. Without this, false.
    #[schema(nullable = false)]
    offline_access: Option<bool>,
    /// Whether that token goes on working when the person signs out of Hallkeep. Without this,
    /// false.
    #[schema(nullable = false)]
    outlasts_sign_out: Option<bool>,
    /// Where it is told that someone signed out, which its documentation calls back-channel logout.
    #[schema(max_length = 2000, nullable = false)]
    tell_sign_out_address: Option<String>,
}

/// What to change of an app.
#[derive(ToSchema)]
#[schema(example = json!({ "title": "Grafana (production)", "oidc": { "groups_in_id_token": true } }))]
#[allow(dead_code, reason = "it describes what `change` reads")]
pub struct AppToChange {
    /// Files and commands that use the old name no longer find it.
    #[schema(
        max_length = 63,
        pattern = "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$",
        nullable = false
    )]
    name: Option<String>,
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
    /// With false, nobody can sign in to it, and nothing else about it is lost. Sign-ins to an app with
    /// OpenID Connect end. Whoever is in one with SAML stays in until it ends that itself.
    #[schema(nullable = false)]
    enabled: Option<bool>,
    /// With null the page with a person's apps names the app and does not lead there.
    #[schema(max_length = 2000)]
    launch_address: Option<String>,
    /// Whether it needs a first and a last name of each person, so that whoever lacks one is named.
    #[schema(nullable = false)]
    needs_full_name: Option<bool>,
    #[schema(nullable = false)]
    oidc: Option<OidcToChange>,
    /// By itself: with something beside it, it is refused.
    #[schema(nullable = false)]
    saml: Option<SamlToChange>,
}

/// What to change of its connection.
#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what `change` reads")]
pub struct OidcToChange {
    /// All of them: those that are left out stop working. That of the app's front check is not among
    /// them and stays. Only with a front check can the list be empty.
    #[schema(max_items = 50, nullable = false)]
    redirect_addresses: Option<Vec<String>>,
    /// All of them.
    #[schema(max_items = 50, nullable = false)]
    logout_addresses: Option<Vec<String>>,
    #[schema(nullable = false)]
    pkce_required: Option<bool>,
    #[schema(nullable = false)]
    groups_in_id_token: Option<bool>,
    /// Counts from the next sign-in to the app: one that is signed in gets what it got before at each
    /// refresh, until that sign-in ends.
    #[schema(nullable = false)]
    profile_in_id_token: Option<bool>,
    #[schema(nullable = false)]
    offline_access: Option<bool>,
    /// For those who sign in to the app from then on. Whoever signed in before keeps what counted then.
    #[schema(nullable = false)]
    outlasts_sign_out: Option<bool>,
    /// With null it is no longer told.
    #[schema(max_length = 2000)]
    tell_sign_out_address: Option<String>,
}

fn wanted<S>(call: &Call<S>) -> Result<Ref<AppId>, Problem> {
    call.reference("app", AppId::from_uuid, Thing::App)
}

async fn file_of<S: Storage>(app: &App, call: &Call<S>) -> Result<Option<String>, Problem> {
    let what = Pointed::App(Ref::Id(app.id));
    call.storage.set_by(&call.by, &what).await.map_err(failed)
}

async fn lost_with<S: Storage>(app: &App, call: &Call<S>) -> Result<GoneForGood, Problem> {
    let lost = call.storage.lost_with_app(&call.by, app.id).await;
    Ok(lost.map_err(failed)?.into())
}

/// `note` is of what a change did beside what it was asked.
async fn answer<S: Storage>(
    app: App,
    call: &Call<S>,
    set_by_file: Option<String>,
    notes: Vec<Note>,
    for_good: GoneForGood,
) -> Answer {
    let (id, version) = (app.id, app.version);
    let (lacking_names, lacking_names_not_looked_up) = if app.needs_full_name {
        lacking_names(call, id).await
    } else {
        (None, false)
    };
    let sign_ins = sign_ins(call, &[id]).await.remove(&id);
    let same_saml_id = saml::same_id(call, &app).await;
    let mut app = AppInFull::of(app, call, None).await;
    app.notes.extend(notes);
    let shown = AppToShow {
        lacking_names,
        lacking_names_not_looked_up,
        sign_ins,
        same_saml_id,
        app,
        set_by_file,
        for_good,
    };
    Answer::of(&shown).at_version(version)
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let page = page(&mut call.query, AppId::from_uuid);
    let search = search(&mut call.query);
    let saml_id = call.query.may("saml_id", saml::id_to_find);
    std::mem::take(&mut call.query).done(Some(()))?;
    let apps = call
        .storage
        .apps(&call.by, search.as_ref(), saml_id.as_deref(), page)
        .await;
    let apps = apps.map_err(failed)?;
    let ids: Vec<_> = apps.items.iter().map(|app| app.id).collect();
    let sign_ins = sign_ins(&call, &ids).await;
    let shown = |app: App| AppListed {
        sign_ins: sign_ins.get(&app.id).cloned(),
        app: app.into(),
    };
    let apps = List::of(apps, |one| one.id.as_uuid(), shown);
    Ok(Answer::of(&apps))
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let app = call.storage.app(&call.by, &wanted(&call)?).await;
    let app = app.map_err(failed)?;
    let file = file_of(&app, &call).await?;
    let for_good = lost_with(&app, &call).await?;
    let ids = call.storage.app_lacks_ids(&call.by, app.id, call.now).await;
    let ids = ids.map_err(failed)?;
    let notes = ids.map(|ids| ids_missing(None, ids)).into_iter().collect();
    Ok(answer(app, &call, file, notes, for_good).await)
}

/// How many who came from another login server an app would not know again: the same as `check` says, but for whoever
/// has another id there by now. `app` where the answer is about several.
pub(crate) fn ids_missing(app: Option<&str>, ids: IdsMissing) -> Note {
    let app = app.map_or_else(|| "this app".to_owned(), named);
    let none = match ids.missing {
        0 => String::new(),
        missing => {
            format!(
                " No id is kept for {missing}, and it would take each of these for somebody new."
            )
        }
    };
    Note::new(
        "ids_missing",
        format!(
            "Of {} from another login server{}, it would know {} again.{none}{}",
            count(ids.of, "person who came", "people who came"),
            match ids {
                ids if ids.before_access => format!(", before anybody has access to {app}"),
                ids if ids.of == 1 => format!(" and has access to {app}"),
                _ => format!(" and have access to {app}"),
            },
            ids.known(),
            told(ids),
        ),
        "If the app was there, do not switch it, and let nobody open it from here, before \"hallkeep import authentik check\" says yes: it names them, with what to do for each. If it never was there, there is nothing to keep.",
    )
}

const PKCE_NEEDED: (&str, &str) = (
    "An app without a secret has nothing but PKCE to show that it is the one that asked.",
    "Leave this out, or make it true.",
);

async fn add<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let filled = from_template(&mut body, |one| call.saml.fits(one))?;
    let template = filled.as_ref().map(|one| match one {
        OfTemplate::Oidc(filled) => filled.template.name.clone(),
        OfTemplate::Saml(filled) => filled.template.name.clone(),
    });
    let name = body.need("name", "\"grafana-prod\"", rules::name);
    let title = body.may("title", rules::title);
    let launch_address = body.may("launch_address", rules::web_address);
    let needs_full_name = body.may("needs_full_name", flag).unwrap_or(false);
    let such_as = "{\"redirect_addresses\": [\"https://grafana.example.com/login/generic_oauth\"]}";
    let by_saml = body.has("saml");
    if by_saml && body.has("oidc") {
        let (detail, fix) = match &filled {
            Some(OfTemplate::Oidc(_)) => (
                "The template connects the app with OpenID Connect, and SAML was sent too.",
                "Leave \"saml\" out, or the template with its blanks.",
            ),
            Some(OfTemplate::Saml(_)) => (
                "The template connects the app with SAML, and OpenID Connect was sent too.",
                "Leave \"oidc\" out, or the template with its blanks.",
            ),
            None => (
                "An app signs people in with OpenID Connect or with SAML, and both were sent.",
                "Send the one that the app is to use. OpenID Connect is the better one where it takes both.",
            ),
        };
        body.fault("saml", detail, fix);
    } else if !by_saml {
        body.has_to_be_there("oidc", such_as);
    }
    let saml = body.part("saml", |saml| {
        if by_saml {
            saml.has_to_be_there("id", "\"https://notes.example.com\"");
            let address = "[{\"address\": \"https://notes.example.com/saml\"}]";
            saml.has_to_be_there("addresses", address);
        }
        Sent::read(saml, &[], &*call.saml)
    });
    let oidc = body.part("oidc", |oidc| {
        let public = oidc.may("public", flag).unwrap_or(false);
        let redirect = oidc.may("redirect_addresses", |value| {
            rules::some_redirect_addresses(value, public)
        });
        let logout = oidc.may("logout_addresses", |value| rules::addresses(value, public));
        let pkce_required = oidc.may("pkce_required", flag).unwrap_or(true);
        let groups_in_id_token = oidc.may("groups_in_id_token", flag).unwrap_or(false);
        let profile_in_id_token = oidc.may("profile_in_id_token", flag).unwrap_or(false);
        let offline_access = oidc.may("offline_access", flag).unwrap_or(false);
        let outlasts_sign_out = oidc.may("outlasts_sign_out", flag).unwrap_or(false);
        let tell_sign_out_address = oidc.may("tell_sign_out_address", rules::web_address);
        if public && !pkce_required {
            oidc.fault("pkce_required", PKCE_NEEDED.0, PKCE_NEEDED.1);
        }
        let new = NewApp {
            name: String::new(),
            title: String::new(),
            secret: None,
            pkce_required,
            redirect_addresses: redirect.unwrap_or_default(),
            logout_addresses: logout.unwrap_or_default(),
            groups_in_id_token,
            profile_in_id_token,
            launch_address: None,
            offline_access,
            outlasts_sign_out,
            tell_sign_out_address,
            needs_full_name: false,
            template: None,
        };
        Some((new, public))
    });
    if by_saml {
        let name = body.done(name)?;
        let basics = Basics {
            title: title.unwrap_or_else(|| name.clone()),
            name,
            launch_address,
            needs_full_name,
            template,
        };
        let (app, before, note) = saml::add(&call, basics, saml).await?;
        let version = app.version;
        let mut app = AppInFull::of(app, &call, None).await;
        app.notes.extend(note);
        if let Some(OfTemplate::Saml(filled)) = filled {
            // The app is there, so what cannot be read now is left out, and is asked for again.
            match saml_keys::to_an_app(&call).await {
                Ok(login) => {
                    let told = filled.told(&own(&login));
                    app.in_the_app = Some(InTheApp::new(filled.template, told));
                    let known = |note: &Note| app.notes.iter().any(|one| one.code == note.code);
                    let new: Vec<_> = login.notes.into_iter().filter(|one| !known(one)).collect();
                    app.notes.extend(new);
                }
                Err(_) => {
                    tracing::warn!(
                        code = "saml_keys_not_read",
                        "An app was added from a template, and what to put where in it could not be read."
                    );
                }
            }
        }
        return Ok(Answer::made(&app, before).at_version(version));
    }
    let new = name.zip(oidc).map(|(name, (oidc, public))| {
        let new = NewApp {
            title: title.unwrap_or_else(|| name.clone()),
            name,
            launch_address,
            needs_full_name,
            template,
            ..oidc
        };
        (new, public)
    });
    let (mut new, public) = body.done(new)?;
    let secret = match public {
        true => None,
        false => Some(call.secrets.make(TokenKind::AppSecret)?),
    };
    new.secret = secret.as_ref().map(|secret| secret.hash);
    let once = call.once.as_ref();
    let made = call.storage.add_app(&call.by, &new, once, call.now).await;
    let made = made.map_err(failed)?;
    let before = matches!(made, Made::Before(_));
    let app = made.into_inner();
    let version = app.version;
    // The secret made just now is nobody's when the app was there before.
    let secret = secret.and_then(|made| made.shown).filter(|_| !before);
    let ids = call.storage.app_lacks_ids(&call.by, app.id, call.now).await;
    let mut app = AppInFull::of(app, &call, secret.as_deref()).await;
    match ids {
        Ok(ids) => app.notes.extend(ids.map(|ids| ids_missing(None, ids))),
        // The app is there, and its secret is in this answer alone. The note is asked for again with the app.
        Err(_) => tracing::warn!(
            code = "app_ids_not_read",
            "An app was added, and how many people it would not know again could not be read."
        ),
    }
    let filled = filled.and_then(|one| match one {
        OfTemplate::Oidc(filled) => Some(filled),
        OfTemplate::Saml(_) => None,
    });
    app.in_the_app = filled.zip(app.settings.as_ref()).map(|(filled, settings)| {
        let own = Own {
            issuer: &settings.issuer,
            client_id: &settings.client_id,
            client_secret: settings.client_secret.as_deref(),
        };
        InTheApp::of(&filled, &own)
    });
    Ok(Answer::made(&app, before).at_version(version))
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let app = call.storage.app(&call.by, &wanted).await.map_err(failed)?;
    // Asked before, so that a change that was done is not answered with an error.
    let file = file_of(&app, &call).await?;
    let for_good = lost_with(&app, &call).await?;
    // This never changes, and decides which addresses the app may have.
    let oidc = app.oidc();
    let public = oidc.is_some_and(|oidc| oidc.public);
    let has_front_check = oidc.is_some_and(|oidc| oidc.front_check_address.is_some());
    let mut body = std::mem::take(&mut call.body);
    let mut change = AppChange {
        name: body.may("name", rules::name),
        title: body.may("title", rules::title),
        enabled: body.may("enabled", flag),
        launch_address: body.may_end("launch_address", rules::web_address),
        needs_full_name: body.may("needs_full_name", flag),
        ..AppChange::default()
    };
    body.part("oidc", |oidc| {
        change.redirect_addresses = oidc.may("redirect_addresses", |value| {
            if has_front_check {
                rules::redirect_addresses(value, public)
            } else {
                rules::some_redirect_addresses(value, public)
            }
        });
        change.logout_addresses =
            oidc.may("logout_addresses", |value| rules::addresses(value, public));
        change.pkce_required = oidc.may("pkce_required", flag);
        change.groups_in_id_token = oidc.may("groups_in_id_token", flag);
        change.profile_in_id_token = oidc.may("profile_in_id_token", flag);
        change.offline_access = oidc.may("offline_access", flag);
        change.outlasts_sign_out = oidc.may("outlasts_sign_out", flag);
        change.tell_sign_out_address = oidc.may_end("tell_sign_out_address", rules::web_address);
    });
    let by_saml = body.has("saml");
    let had = app.saml().map(|saml| saml.certificates.as_slice());
    let saml = body.part("saml", |saml| {
        Sent::read(saml, had.unwrap_or_default(), &*call.saml)
    });
    body.done(Some(()))?;
    if by_saml {
        let (app, notes) = saml::change(&call, app, &change, saml).await?;
        return Ok(answer(app, &call, file, notes, for_good).await);
    }
    let id = Ref::Id(app.id);
    let app = call
        .storage
        .change_app(&call.by, &id, call.version, &change, call.now)
        .await;
    Ok(answer(app.map_err(failed)?, &call, file, Vec::new(), for_good).await)
}

async fn remove<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let known = call.query.may("for_good", known_kinds);
    std::mem::take(&mut call.query).done(Some(()))?;
    let app = call
        .storage
        .remove_app_knowing(&call.by, &wanted, call.version, known.as_ref());
    Ok(Answer::of(&AppShown::from(app.await.map_err(failed)?)))
}

async fn new_secret<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let wanted = wanted(&call)?;
    let without_ids = call.query.may("without_ids", |value| match value.as_str() {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => wrong(
            "This is neither true nor false.",
            "Send without_ids=true to have the secret all the same, or leave it out.",
        ),
    });
    let without_ids = without_ids.unwrap_or(false);
    std::mem::take(&mut call.query).done(Some(()))?;
    let secret = call.secrets.make(TokenKind::AppSecret)?;
    let app = call
        .storage
        .new_app_secret(
            &call.by,
            &wanted,
            call.version,
            secret.hash,
            without_ids,
            call.now,
        )
        .await;
    let (app, ids) = app.map_err(failed)?;
    let version = app.version;
    let mut app = AppInFull::of(app, &call, secret.shown.as_deref()).await;
    app.notes.extend(ids.map(|ids| ids_missing(None, ids)));
    Ok(Answer::of(&app).at_version(version))
}
