//! What authentik sends, as far as it is read: names of its own, and nothing judged yet. A field that is
//! missing here and has no default stops the reading, since nobody can say what its absence means.

use std::collections::BTreeMap;
use std::fmt;

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

/// Fields that stand there beside those that are read.
pub type Rest = BTreeMap<String, IgnoredAny>;

/// For what may be null and has to be there: without this, a field that is missing reads as null.
fn there<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(from)
}

/// Something in a list, by what tells it apart from the others.
pub trait Listed {
    type Key: Ord;
    fn key(&self) -> Self::Key;
}

macro_rules! listed {
    ($($what:ident by $field:ident: $key:ty),* $(,)?) => {$(
        impl Listed for $what {
            type Key = $key;
            fn key(&self) -> $key { self.$field }
        }
    )*};
}

listed!(
    User by pk: i64,
    Group by pk: Uuid,
    Application by pk: Uuid,
    Binding by pk: Uuid,
    Policy by pk: Uuid,
    OAuth2 by pk: i64,
    Saml by pk: i64,
    Proxy by pk: i64,
    Flow by pk: Uuid,
    StageBinding by pk: Uuid,
    ValidateStage by pk: Uuid,
    Prompt by pk: Uuid,
    Brand by brand_uuid: Uuid,
    Entitlement by pbm_uuid: Uuid,
    Mapping by pk: Uuid,
    Source by pk: Uuid,
    Outpost by pk: Uuid,
);

#[derive(Debug, Deserialize)]
pub struct Page<T> {
    pub pagination: Pagination,
    pub results: Vec<T>,
}

#[derive(Debug, Deserialize)]
pub struct Pagination {
    pub count: usize,
}

#[derive(Debug, Deserialize)]
pub struct Me {
    pub user: MeUser,
}

#[derive(Debug, Deserialize)]
pub struct MeUser {
    pub is_superuser: bool,
}

#[derive(Debug, Deserialize)]
pub struct Version {
    pub version_current: String,
}

#[derive(Debug, Default, PartialEq, Deserialize)]
pub struct Settings {
    pub flags: Flags,
    /// Whether people can write another address there for themselves.
    pub default_user_change_email: bool,
    /// And another name to sign in with.
    pub default_user_change_username: bool,
    /// And what they are called.
    pub default_user_change_name: bool,
    /// How long its log is kept, such as `days=365`.
    pub event_retention: String,
}

/// What changes how the whole of it works.
#[derive(Debug, PartialEq, Deserialize)]
pub struct Flags {
    /// Whether an app is open to everybody when no binding of it counts. Otherwise it is for nobody.
    pub core_default_app_access: bool,
    #[serde(flatten)]
    pub rest: Rest,
}

/// As authentik has them from the beginning.
impl Default for Flags {
    fn default() -> Self {
        Self {
            core_default_app_access: true,
            rest: Rest::new(),
        }
    }
}

/// Something that somebody can prove themselves with, beside a password.
#[derive(Debug, Deserialize)]
pub struct Device {
    #[serde(rename = "type")]
    pub kind: String,
    /// Whether it was tried once. Without that it is not asked for.
    pub confirmed: bool,
}

/// What an app would be told of somebody.
#[derive(Debug, Deserialize)]
pub struct Preview {
    pub preview: BTreeMap<String, serde_json::Value>,
}

/// An entry of its log. What was written is in it too, a password as stars.
#[derive(Debug, Deserialize)]
pub struct Event {
    pub pk: Uuid,
    pub action: String,
    pub user: EventUser,
    pub context: EventContext,
    #[serde(with = "time::serde::rfc3339")]
    pub created: OffsetDateTime,
}

/// The first of its log, whatever it tells of.
#[derive(Debug, Deserialize)]
pub struct Oldest {
    #[serde(with = "time::serde::rfc3339")]
    pub created: OffsetDateTime,
}

/// Whose details they were, but for an admin who acts as somebody. Then it is the admin, with the other beside
/// them. A program has the person beside it to whom it belongs, and changes nothing of theirs.
#[derive(Debug, Deserialize)]
pub struct EventUser {
    #[serde(default)]
    pub pk: Option<i64>,
    #[serde(default)]
    pub is_agent: bool,
    #[serde(default)]
    pub on_behalf_of: Option<Behind>,
    /// What they signed in as at that time, and their address.
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Behind {
    #[serde(default)]
    pub pk: Option<i64>,
}

impl EventUser {
    pub fn whose(&self) -> Option<i64> {
        match &self.on_behalf_of {
            Some(behind) if !self.is_agent => behind.pk,
            _ => self.pk,
        }
    }
}

/// The fields of the page, each by its key as a [`Prompt`] has it, and what else authentik puts beside them.
#[derive(Deserialize)]
#[serde(transparent)]
pub struct EventContext(BTreeMap<String, Value>);

impl fmt::Debug for EventContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EventContext")
    }
}

/// Something of theirs that an app can know somebody by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    Login,
    Name,
    Address,
    /// By the first part of its key, which stands for all that is in it.
    Attribute(String),
}

impl Field {
    pub fn upn() -> Self {
        Self::Attribute("upn".to_owned())
    }
}

impl EventContext {
    /// Whether they were made by it.
    pub fn created(&self) -> bool {
        self.0.get("created") == Some(&Value::Bool(true))
    }

    /// What somebody wrote that counts. authentik puts the attributes into one, whichever way their fields are
    /// written, and the language of its pages is in it on every one of its own.
    pub fn wrote(&self) -> BTreeMap<Field, Value> {
        let mut all = BTreeMap::new();
        for (key, value) in &self.0 {
            match (key.as_str(), value) {
                ("username", value) => {
                    all.insert(Field::Login, value.clone());
                }
                ("name", value) => {
                    all.insert(Field::Name, value.clone());
                }
                ("email", value) => {
                    all.insert(Field::Address, value.clone());
                }
                ("attributes", Value::Object(attributes)) => {
                    for (key, value) in attributes {
                        let mut value = value.clone();
                        if let ("settings", Value::Object(settings)) = (key.as_str(), &mut value) {
                            settings.remove("locale");
                            if settings.is_empty() {
                                continue;
                            }
                        }
                        all.insert(Field::Attribute(key.clone()), value);
                    }
                }
                (key, value) => {
                    if let Some(attribute) = attribute(key) {
                        let first = attribute.split('.').next().unwrap_or_default();
                        all.insert(Field::Attribute(first.to_owned()), value.clone());
                    }
                }
            }
        }
        all
    }

    /// What this person was called, when it is an entry about them.
    pub fn name_of(&self, person: i64) -> Option<&str> {
        let model = self.0.get("model")?;
        let is_theirs =
            model.get("model_name")? == "user" && model.get("pk")?.as_i64() == Some(person);
        model.get("name").filter(|_| is_theirs)?.as_str()
    }
}

/// Which attribute a field is written to, when somebody's code may make an id of it. authentik takes both ways of
/// writing it. The language of its pages is a field of every authentik.
fn attribute(field: &str) -> Option<&str> {
    let field = field
        .strip_prefix("attributes.")
        .or_else(|| field.strip_prefix("attributes_"))?;
    (field != "settings.locale").then_some(field)
}

/// authentik itself can make an id of this one.
pub fn is_upn(attribute: &str) -> bool {
    attribute.split('.').next() == Some("upn")
}

/// Its answer on whether somebody can open an app.
#[derive(Debug, Deserialize)]
pub struct Passing {
    pub passing: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct User {
    pub pk: i64,
    pub uuid: Uuid,
    pub uid: String,
    pub username: String,
    pub name: String,
    pub email: String,
    pub is_active: bool,
    /// When they were made.
    #[serde(with = "time::serde::rfc3339")]
    pub date_joined: OffsetDateTime,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub password_change_date: Option<OffsetDateTime>,
    /// Since 2026.11.
    #[serde(default)]
    pub password_locked: bool,
    #[serde(rename = "type")]
    pub kind: String,
    /// The groups they are in themselves.
    pub groups: Vec<Uuid>,
    pub attributes: Attributes,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Attributes {
    #[serde(default)]
    pub upn: Option<serde_json::Value>,
    /// Counts before the setting. A group's is for those in it, and somebody's own counts before that.
    #[serde(default, rename = "goauthentik.io/user/can-change-email")]
    pub can_change_email: Option<serde_json::Value>,
    #[serde(default, rename = "goauthentik.io/user/can-change-username")]
    pub can_change_username: Option<serde_json::Value>,
    #[serde(default, rename = "goauthentik.io/user/can-change-name")]
    pub can_change_name: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Group {
    pub pk: Uuid,
    pub name: String,
    pub is_superuser: bool,
    pub parents: Vec<Uuid>,
    pub attributes: Attributes,
}

#[derive(Debug, Deserialize)]
pub struct Application {
    pub pk: Uuid,
    /// Its other id, by which bindings are listed.
    pub pbm_uuid: Uuid,
    pub name: String,
    pub slug: String,
    pub policy_engine_mode: String,
    pub meta_launch_url: String,
    pub provider_obj: Option<Provider>,
    pub backchannel_providers_obj: Vec<Provider>,
    #[serde(flatten)]
    pub rest: Rest,
}

#[derive(Debug, Deserialize)]
pub struct Provider {
    pub pk: i64,
    pub verbose_name: String,
    /// Such as `authentik_providers_oauth2.oauth2provider`.
    pub meta_model_name: String,
    #[serde(deserialize_with = "there")]
    pub authentication_flow: Option<Uuid>,
    #[serde(deserialize_with = "there")]
    pub authorization_flow: Option<Uuid>,
    pub property_mappings: Vec<Uuid>,
}

#[derive(Debug, PartialEq, Deserialize)]
pub struct Binding {
    pub pk: Uuid,
    pub target: Uuid,
    pub policy: Option<Uuid>,
    pub group: Option<Uuid>,
    pub user: Option<i64>,
    pub negate: bool,
    pub enabled: bool,
    /// Since 2026.11.
    #[serde(default)]
    pub dry_run: bool,
    pub expiring: bool,
    #[serde(deserialize_with = "there")]
    pub expires: Option<IgnoredAny>,
    #[serde(flatten)]
    pub rest: Rest,
}

#[derive(Debug, Deserialize)]
pub struct Policy {
    pub pk: Uuid,
    pub name: String,
    pub verbose_name: String,
}

#[derive(Debug, Deserialize)]
pub struct OAuth2 {
    pub pk: i64,
    pub client_type: String,
    /// What it may ask for. Its sign-in page refuses everybody when that is not in here.
    pub grant_types: Vec<String>,
    pub client_id: String,
    pub redirect_uris: Vec<RedirectUri>,
    pub sub_mode: String,
    pub logout_uri: Option<String>,
    pub logout_method: String,
    pub include_claims_in_id_token: bool,
    #[serde(deserialize_with = "there")]
    pub signing_key: Option<Uuid>,
    #[serde(deserialize_with = "there")]
    pub encryption_key: Option<Uuid>,
    pub issuer_mode: String,
    pub jwt_federation_sources: Vec<IgnoredAny>,
    pub jwt_federation_providers: Vec<IgnoredAny>,
}

#[derive(Debug, Deserialize)]
pub struct RedirectUri {
    pub matching_mode: String,
    pub url: String,
    pub redirect_uri_type: String,
}

#[derive(Debug, Deserialize)]
pub struct Saml {
    pub pk: i64,
    pub acs_url: String,
    pub audience: String,
    #[serde(deserialize_with = "there")]
    pub signing_kp: Option<Uuid>,
    #[serde(deserialize_with = "there")]
    pub verification_kp: Option<Uuid>,
    #[serde(deserialize_with = "there")]
    pub encryption_kp: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct Proxy {
    pub pk: i64,
    pub mode: String,
    pub external_host: String,
    pub skip_path_regex: String,
    pub basic_auth_enabled: bool,
    /// The outposts that serve it.
    pub outpost_set: Vec<IgnoredAny>,
}

#[derive(Debug, PartialEq, Deserialize)]
pub struct Flow {
    pub pk: Uuid,
    /// Its other id, which a binding takes too.
    pub policybindingmodel_ptr_id: Uuid,
    pub name: String,
    pub slug: String,
    pub designation: String,
    pub authentication: String,
    /// Those that are bound to it.
    pub policies: Vec<Uuid>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A stage at its place in a flow.
#[derive(Debug, PartialEq, Deserialize)]
pub struct StageBinding {
    pub pk: Uuid,
    /// Its other id, which a binding takes too.
    pub policybindingmodel_ptr_id: Uuid,
    pub target: Uuid,
    pub stage: Uuid,
    pub stage_obj: Stage,
    #[serde(flatten)]
    pub rest: Rest,
}

#[derive(Debug, PartialEq, Deserialize)]
pub struct Stage {
    pub name: String,
    pub verbose_name: String,
    /// Such as `authentik_stages_deny.denystage`.
    pub meta_model_name: String,
}

/// The stage that asks for a second step.
#[derive(Debug, Deserialize)]
pub struct ValidateStage {
    pub pk: Uuid,
    pub not_configured_action: String,
}

/// A field on a page of authentik's own.
#[derive(Debug, Deserialize)]
pub struct Prompt {
    pub pk: Uuid,
    /// What of somebody it is written to, such as `email` or `attributes.phone`.
    pub field_key: String,
}

impl Prompt {
    /// None when somebody's code can make no id of it.
    pub fn attribute(&self) -> Option<&str> {
        attribute(&self.field_key)
    }
}

#[derive(Debug, PartialEq, Deserialize)]
pub struct Brand {
    pub brand_uuid: Uuid,
    /// The one for every address that no other is for.
    pub default: bool,
    #[serde(deserialize_with = "there")]
    pub flow_authentication: Option<Uuid>,
    /// For everybody who comes by its address.
    pub attributes: Attributes,
}

#[derive(Debug, Deserialize)]
pub struct Entitlement {
    pub pbm_uuid: Uuid,
    pub name: String,
    pub app: Uuid,
}

#[derive(Debug, Deserialize)]
pub struct Mapping {
    pub pk: Uuid,
    pub name: String,
    pub managed: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Source {
    pub pk: Uuid,
    pub name: String,
    pub enabled: bool,
    pub managed: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Outpost {
    pub pk: Uuid,
    pub name: String,
}

/// All of it, as it was sent.
#[derive(Debug, Default)]
pub struct Theirs {
    pub version: String,
    pub settings: Settings,
    pub users: Vec<User>,
    pub groups: Vec<Group>,
    pub applications: Vec<Application>,
    pub bindings: Vec<Binding>,
    pub policies: Vec<Policy>,
    pub oauth2: Vec<OAuth2>,
    pub saml: Vec<Saml>,
    pub proxies: Vec<Proxy>,
    pub flows: Vec<Flow>,
    pub stages: Vec<StageBinding>,
    pub validate: Vec<ValidateStage>,
    pub prompts: Vec<Prompt>,
    pub brands: Vec<Brand>,
    pub entitlements: Vec<Entitlement>,
    pub mappings: Vec<Mapping>,
    pub sources: Vec<Source>,
    pub outposts: Vec<Outpost>,
}

/// The fields that these versions have and that do not bear on who gets in. One that is not here is new,
/// and nobody can say yet what it does.
const APPLICATION: &[&str] = &[
    "backchannel_providers",
    "group",
    "launch_url",
    "meta_description",
    "meta_hide",
    "meta_icon",
    "meta_icon_themed_urls",
    "meta_icon_url",
    "meta_publisher",
    "open_in_new_tab",
    "provider",
];
/// How long a policy may take and what counts when it fails bear on it, and a policy is never judged here.
const BINDING: &[&str] = &[
    "failure_result",
    "group_obj",
    "order",
    "policy_obj",
    "timeout",
    "user_obj",
];
const FLOW: &[&str] = &[
    "background",
    "background_themed_urls",
    "background_url",
    "cache_count",
    "compatibility_mode",
    "denied_action",
    "export_url",
    "layout",
    "policy_engine_mode",
    "stages",
    "title",
];
const STAGE_BINDING: &[&str] = &[
    "evaluate_on_plan",
    "invalid_response_action",
    "order",
    "policy_engine_mode",
    "re_evaluate_policies",
];

/// `rbac_custom_permissions` narrows what a token sees, but for a superuser's. The others are about pages.
const FLAGS: &[&str] = &[
    "enterprise_audit_include_expanded_diff",
    "flows_continuous_login",
    "flows_refresh_others",
    "rbac_custom_permissions",
];

fn unknown<'a>(rest: &'a Rest, known: &'a [&str]) -> impl Iterator<Item = &'a str> {
    let names = rest.keys().map(String::as_str);
    names.filter(move |name| !known.contains(name))
}

impl Flags {
    pub fn unknown(&self) -> impl Iterator<Item = &str> {
        unknown(&self.rest, FLAGS)
    }
}

impl Application {
    pub fn unknown(&self) -> impl Iterator<Item = &str> {
        unknown(&self.rest, APPLICATION)
    }
}

impl Binding {
    /// Whether it counts at all.
    pub fn in_force(&self) -> bool {
        self.enabled && !self.dry_run
    }

    pub fn ends(&self) -> bool {
        self.expiring || self.expires.is_some()
    }

    pub fn unknown(&self) -> impl Iterator<Item = &str> {
        unknown(&self.rest, BINDING)
    }
}

impl Flow {
    pub fn unknown(&self) -> impl Iterator<Item = &str> {
        unknown(&self.rest, FLOW)
    }
}

impl StageBinding {
    pub fn unknown(&self) -> impl Iterator<Item = &str> {
        unknown(&self.rest, STAGE_BINDING)
    }
}
