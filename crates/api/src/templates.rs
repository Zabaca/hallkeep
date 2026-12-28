//! The apps that Hallkeep knows how to connect, and adding one of them: what a template says stands
//! for whatever the sender left out, and then is read as anything else that was sent, so an app of a
//! template passes every check that one added by hand passes.

use std::collections::BTreeMap;

use axum::http::Method;
use hallkeep_config::templates::{self, Filled, FilledSaml, NotMade, Own, OwnSaml, Told};
use hallkeep_core::{Permission, SamlConnection, SamlUnfit};
use serde::Serialize;
use serde_json::{Map, Value, json};
use utoipa::ToSchema;

use crate::Storage;
use crate::description::Shape;
use crate::fields::{Fields, Read, shortened, text, wrong};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route};
use crate::saml_keys::{self, ToAnApp};
use crate::shown::Note;

/// The most blanks that are read. No template has nearly as many.
const MOST_BLANKS: usize = 20;

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[(
    "template",
    "The name of a template, from `GET .../templates`, or what people call its app.",
)];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/templates",
            "app_templates",
            "Lists the apps that Hallkeep knows how to connect, with what each asks for.",
            Permission::Read,
            Shape::of::<Templates>(),
            list,
        )
        .more("Give the name of one as \"template\" when an app is added, with what it asks for as \"blanks\"."),
        Route::inside(
            Method::GET,
            "/templates/{template}",
            "app_template",
            "Shows one app that Hallkeep knows how to connect, with what to do in it before it is added.",
            Permission::Read,
            Shape::of::<TemplateInFull>(),
            show,
        )
        .more("An app with SAML mostly wants the organization's values first and shows its own after, so its settings are here before it is added. They are the same for every app. Nothing is changed: where there is no key for SAML yet, \"notes\" says so, and making one is a request of its own."),
    ]
}

#[derive(Serialize, ToSchema)]
pub struct Templates {
    items: Vec<Template>,
}

/// An app that Hallkeep knows how to connect.
#[derive(Serialize, ToSchema)]
#[schema(as = AppTemplate)]
pub struct Template {
    /// Give this as "template" when the app is added.
    #[schema(example = "grafana")]
    name: &'static str,
    #[schema(example = "Grafana")]
    title: &'static str,
    /// Whether somebody signed in to it by what Hallkeep says of it, and did not only read its
    /// documentation.
    #[schema(example = true)]
    tried: bool,
    /// The version of the app that was tried or read about.
    #[schema(required = true, example = "13.4.1")]
    version: Option<&'static str>,
    plan: TemplatePlan,
    /// Why Hallkeep cannot connect it. Null when it can.
    #[schema(required = true, example = json!(null))]
    cannot: Option<String>,
    /// `oidc` or `saml`. Null when it cannot be connected.
    #[schema(required = true, example = "oidc")]
    connects_with: Option<&'static str>,
    /// What has to be given, when it can be connected.
    blanks: Vec<TemplateBlank>,
    /// What the template says of an app with OpenID Connect, so that it can be told before it is made.
    /// Null for any other.
    #[schema(required = true)]
    fills: Option<TemplateFills>,
}

/// What a template stands for when an app is added from it.
#[derive(Serialize, ToSchema)]
pub struct TemplateFills {
    /// With the name of a blank in braces where what was given goes.
    #[schema(example = json!(["{app_url}/login/generic_oauth"]))]
    redirect_addresses: &'static [String],
    #[schema(example = false)]
    public: bool,
    #[schema(example = true)]
    pkce_required: bool,
    #[schema(example = true)]
    groups_in_id_token: bool,
    #[schema(example = false)]
    profile_in_id_token: bool,
    #[schema(example = true)]
    offline_access: bool,
}

/// Whether the app has to be paid for before single sign-on works in it.
#[derive(Serialize, ToSchema)]
pub struct TemplatePlan {
    /// `free`, `paid` or `unknown`.
    #[schema(example = "free")]
    single_sign_on: &'static str,
    /// Which plans of the app have it.
    #[schema(required = true, example = json!(null))]
    needs: Option<&'static str>,
}

#[derive(Serialize, ToSchema)]
pub struct TemplateBlank {
    #[schema(example = "app_url")]
    name: &'static str,
    #[schema(example = "Grafana's address")]
    title: &'static str,
    /// Where to find it.
    #[schema(example = "The address at which people open Grafana.")]
    find: &'static str,
    #[schema(example = "https://grafana.example.com")]
    example: &'static str,
    /// What is taken when nothing is given. Null when it has to be given.
    #[schema(required = true, example = json!(null))]
    usual: Option<&'static str>,
    /// Whether it takes several addresses, with a space or a new line between them.
    #[schema(example = false)]
    several: bool,
}

fn shown(template: &'static templates::Template) -> Template {
    let cannot = template.cannot();
    let (connects_with, blanks) = match &cannot {
        Some(_) => (None, Vec::new()),
        None if template.is_by_saml() => (Some("saml"), template.saml_asks()),
        None => (Some("oidc"), template.asks()),
    };
    Template {
        name: &template.name,
        title: &template.title,
        tried: template.is_tried(),
        version: template.checked.version.as_deref(),
        plan: TemplatePlan {
            single_sign_on: &template.plan.single_sign_on,
            needs: template.plan.needs.as_deref(),
        },
        cannot,
        connects_with,
        fills: template.fills().map(|add| TemplateFills {
            redirect_addresses: &add.redirect_addresses,
            public: add.public,
            pkce_required: add.pkce_required,
            groups_in_id_token: add.groups_in_id_token.unwrap_or(false),
            profile_in_id_token: add.profile_in_id_token.unwrap_or(false),
            offline_access: add.offline_access.unwrap_or(false),
        }),
        blanks: blanks
            .into_iter()
            .map(|blank| TemplateBlank {
                name: &blank.name,
                title: &blank.title,
                find: &blank.find,
                example: &blank.example,
                usual: blank.usual.as_deref(),
                several: blank.several,
            })
            .collect(),
    }
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    std::mem::take(&mut call.query).done(Some(()))?;
    let items = templates::all().iter();
    let items = items.filter(|one| one.is_of_a_product()).map(shown);
    Ok(Answer::of(&Templates {
        items: items.collect(),
    }))
}

/// One app that Hallkeep knows how to connect, with what to do in it before it is added.
#[derive(Serialize, ToSchema)]
pub struct TemplateInFull {
    #[serde(flatten)]
    template: Template,
    /// What to read before anything is done in the app: what it costs there, and what else has to be so.
    #[schema(example = json!([]))]
    first: Vec<String>,
    /// For an app with SAML, what to put where in it. What waits for a blank stands with the blank's name
    /// in braces. Null for any other app.
    #[schema(required = true)]
    in_the_app: Option<InTheApp>,
    /// What to know of the organization's key for SAML.
    notes: Vec<Note>,
}

async fn show<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    std::mem::take(&mut call.query).done(Some(()))?;
    let named = call.name("template");
    let found = templates::find(named).filter(|one| one.is_of_a_product() || one.name == named);
    let template = found.ok_or_else(|| no_such(named))?;
    let mut notes = Vec::new();
    let mut in_the_app = None;
    if template.is_by_saml() {
        let login = saml_keys::to_an_app(&call).await?;
        let told = template.told_before(&own(&login));
        in_the_app = told.map(|told| InTheApp::new(template, told));
        notes = login.notes;
    }
    Ok(Answer::of(&TemplateInFull {
        template: shown(template),
        first: template.first(),
        in_the_app,
        notes,
    }))
}

fn no_such(named: &str) -> Problem {
    let detail = format!("There is no template called \"{}\".", shortened(named));
    let fix = "\"GET /api/v1/organizations/{organization}/templates\" lists them.";
    faulty(vec![Fault::new("template", Code::ValueWrong, detail, fix)])
}

/// The organization's values, as a template writes them into an app's settings.
pub(crate) fn own(login: &ToAnApp) -> OwnSaml<'_> {
    OwnSaml {
        id: &login.id,
        sign_in_address: &login.sign_in_address,
        metadata_address: &login.id,
        certificate: login.certificate.as_deref(),
    }
}

/// What to put where in an app that a template makes.
#[derive(Serialize, ToSchema)]
pub struct InTheApp {
    #[schema(example = "grafana")]
    template: &'static str,
    #[schema(example = "Grafana")]
    title: &'static str,
    /// What to read before the first setting: what it costs in the app, and what else has to be so there.
    #[schema(example = json!([]))]
    first: Vec<String>,
    /// Where in the app its settings for signing in are.
    r#where: PlaceInApp,
    /// In the order of doing it.
    settings: Vec<SettingInApp>,
    /// What to do in the app once it is added, and no earlier: testing it, confirming it, turning it
    /// on. Null when nothing has to wait for that.
    #[schema(required = true, example = json!(null))]
    once_added: Option<&'static str>,
    /// What costs an hour if nobody says it.
    #[schema(example = json!([]))]
    notes: Vec<&'static str>,
    #[schema(example = true)]
    tried: bool,
    #[schema(required = true, example = "13.4.1")]
    version: Option<&'static str>,
}

#[derive(Serialize, ToSchema)]
pub struct PlaceInApp {
    #[schema(example = "In the settings, under Authentication, Generic OAuth.")]
    text: String,
    /// The page of the app, when it has one address.
    #[schema(required = true, example = json!(null))]
    address: Option<String>,
}

/// One setting of the app.
#[derive(Serialize, ToSchema)]
pub struct SettingInApp {
    /// As the app calls it.
    #[schema(example = "client_id")]
    field: &'static str,
    /// What to put there. Null when it holds the secret, which is shown only when it is made, or the
    /// certificate for SAML while there is no key.
    #[schema(required = true, example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    value: Option<String>,
    /// Whether it holds the secret.
    #[schema(example = false)]
    secret: bool,
    /// The app works without it.
    #[schema(example = false)]
    optional: bool,
    #[schema(required = true, example = json!(null))]
    note: Option<&'static str>,
}

impl InTheApp {
    pub(crate) fn of(filled: &Filled<'static>, own: &Own<'_>) -> Self {
        Self::new(filled.template, filled.told(own))
    }

    pub(crate) fn new(template: &'static templates::Template, told: Told<'static>) -> Self {
        let unchecked = template
            .opened_unchecked()
            .filter(|_| template.is_by_saml());
        let notes = template.notes.iter().map(|one| &*one.text);
        Self {
            template: &template.name,
            title: &template.title,
            first: template.first(),
            r#where: PlaceInApp {
                text: told.place,
                address: told.place_address,
            },
            settings: told
                .settings
                .into_iter()
                .map(|one| SettingInApp {
                    field: one.field,
                    value: one.value,
                    secret: one.secret,
                    optional: one.optional,
                    note: one.note,
                })
                .collect(),
            once_added: template.once_added(),
            notes: unchecked.into_iter().chain(notes).collect(),
            tried: template.is_tried(),
            version: template.checked.version.as_deref(),
        }
    }
}

fn blanks(value: &Value) -> Read<BTreeMap<String, String>> {
    let Value::Object(sent) = value else {
        return wrong(
            "This has to be an object, with a text for each blank.",
            "Give each blank by its name, with its text.",
        );
    };
    if sent.len() > MOST_BLANKS {
        let fix = "Give only what the template asks for.";
        return wrong("No template asks for this much.", fix);
    }
    let mut blanks = BTreeMap::new();
    for (name, value) in sent {
        blanks.insert(name.clone(), text(value)?.to_owned());
    }
    Ok(blanks)
}

/// The problem with what was sent for a template, and with nothing else: without what the template
/// stands for, much else would be told as missing.
fn faulty(faults: Vec<Fault>) -> Problem {
    let count = faults.len();
    Problem::first_faults(faults, count)
}

/// The app that a template made of what was sent, by the way it is connected.
pub(crate) enum OfTemplate {
    Oidc(Box<Filled<'static>>),
    Saml(Box<FilledSaml<'static>>),
}

/// Why no app was made, for the caller.
fn not_made(template: &templates::Template, why: NotMade) -> Problem {
    let fault =
        |field: &str, detail: &str, fix: &str| Fault::new(field, Code::ValueWrong, detail, fix);
    match why {
        NotMade::Cannot(why) => {
            let detail = format!("Hallkeep cannot connect {} yet. {why}", template.title);
            let fix =
                "Leave \"template\" out, if the app can also do OpenID Connect in another way.";
            faulty(vec![fault("template", &detail, fix)])
        }
        NotMade::Blanks(faults) => {
            let faults = faults
                .into_iter()
                .map(|one| fault(&format!("blanks.{}", one.blank), &one.detail, &one.fix));
            faulty(faults.collect())
        }
    }
}

/// Reads "template" and "blanks", and puts what the template says in the place of what was not sent.
pub(crate) fn from_template(
    body: &mut Fields,
    fits: impl Fn(&SamlConnection) -> Result<(), SamlUnfit>,
) -> Result<Option<OfTemplate>, Problem> {
    let named = body.may("template", |value| text(value).map(str::to_owned));
    let sent = body.may("blanks", blanks);
    body.stop()?;
    let Some(named) = named else {
        if sent.is_some() {
            body.fault(
                "blanks",
                "This says what to fill a template's blanks with, and no template is named.",
                "Name one as \"template\", or leave this out.",
            );
            body.stop()?;
        }
        return Ok(None);
    };
    let Some(template) = templates::find(&named) else {
        return Err(no_such(&named));
    };
    let sent = sent.unwrap_or_default();
    body.unless_sent("name", template.name.clone().into());
    body.unless_sent("title", template.title.clone().into());
    let made = match template.is_by_saml() {
        true => {
            let filled = template.saml_app(&sent, fits);
            let filled = filled.map_err(|why| not_made(template, why))?;
            saml_as_sent(body, &filled);
            OfTemplate::Saml(Box::new(filled))
        }
        false => {
            let filled = template.app(&sent);
            let filled = filled.map_err(|why| not_made(template, why))?;
            oidc_as_sent(body, &filled);
            OfTemplate::Oidc(Box::new(filled))
        }
    };
    Ok(Some(made))
}

/// The "saml" that a template stands for.
fn saml_as_sent(body: &mut Fields, filled: &FilledSaml<'_>) {
    let connection = &filled.connection;
    let addresses = connection.addresses.iter();
    let addresses: Vec<_> = addresses
        .map(|one| json!({ "address": one.address }))
        .collect();
    let attributes = connection.attributes.iter();
    let attributes: Vec<_> = attributes
        .map(|one| json!({ "name": one.name, "from": one.from.as_str() }))
        .collect();
    let naming = &connection.naming;
    let mut name = Map::new();
    name.insert("format".to_owned(), naming.format.as_str().into());
    name.insert("from".to_owned(), naming.from.as_str().into());
    for (field, qualifier) in [("within", &naming.within), ("meant_for", &naming.meant_for)] {
        if let Some(qualifier) = qualifier {
            name.insert(field.to_owned(), qualifier.clone().into());
        }
    }
    if let Some(address) = &filled.launch_address {
        body.unless_sent("launch_address", address.clone().into());
    }
    body.unless_sent("needs_full_name", filled.needs_full_name.into());
    body.unless_sent(
        "saml",
        json!({
            "id": connection.id,
            "addresses": addresses,
            "naming": name,
            "attributes": attributes,
        }),
    );
}

/// The "oidc" that a template stands for.
fn oidc_as_sent(body: &mut Fields, filled: &Filled<'_>) {
    let add = &filled.add;
    let mut oidc = Map::new();
    let mut put = |name: &str, value: Option<Value>| {
        if let Some(value) = value {
            oidc.insert(name.to_owned(), value);
        }
    };
    put("redirect_addresses", Some(json!(add.redirect_addresses)));
    put(
        "logout_addresses",
        add.logout_addresses.as_ref().map(|list| json!(list)),
    );
    put("public", Some(add.public.into()));
    put("pkce_required", Some(add.pkce_required.into()));
    put(
        "groups_in_id_token",
        add.groups_in_id_token.map(Value::from),
    );
    put(
        "profile_in_id_token",
        add.profile_in_id_token.map(Value::from),
    );
    put("offline_access", add.offline_access.map(Value::from));
    put(
        "tell_sign_out_address",
        add.tell_sign_out_address.clone().map(Value::from),
    );
    if let Some(address) = &filled.launch_address {
        body.unless_sent("launch_address", address.clone().into());
    }
    body.unless_sent("needs_full_name", filled.needs_full_name.into());
    body.unless_sent("oidc", Value::Object(oidc));
}
