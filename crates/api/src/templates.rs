//! The apps that Hallkeep knows how to connect, and adding one of them: what a template says stands
//! for whatever the sender left out, and then is read as anything else that was sent, so an app of a
//! template passes every check that one added by hand passes.

use std::collections::BTreeMap;

use axum::http::Method;
use hallkeep_config::templates::{self, Filled, NotMade, Own};
use hallkeep_core::Permission;
use serde::Serialize;
use serde_json::{Map, Value, json};
use utoipa::ToSchema;

use crate::Storage;
use crate::description::Shape;
use crate::fields::{Fields, Read, shortened, text, wrong};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route};

/// The most blanks that are read. No template has nearly as many.
const MOST_BLANKS: usize = 20;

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
    /// What has to be given, when it can be connected.
    blanks: Vec<TemplateBlank>,
    /// What the template says of the app, so that it can be told before it is made. Null when the
    /// app cannot be connected.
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
}

fn shown(template: &'static templates::Template) -> Template {
    let cannot = template.connect().err();
    let blanks = match cannot {
        Some(_) => Vec::new(),
        None => template.asks(),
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

/// What to put where in an app that a template made.
#[derive(Serialize, ToSchema)]
pub struct InTheApp {
    #[schema(example = "grafana")]
    template: &'static str,
    #[schema(example = "Grafana")]
    title: &'static str,
    /// Where in the app its settings for signing in are.
    r#where: PlaceInApp,
    /// In the order of doing it.
    settings: Vec<SettingInApp>,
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
    /// What to put there. Null when it holds the secret, which is shown only when it is made.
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
        let told = filled.told(own);
        let template = filled.template;
        Self {
            template: &template.name,
            title: &template.title,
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
            notes: template.notes.iter().map(|one| &*one.text).collect(),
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

/// Reads "template" and "blanks", and puts what the template says in the place of what was not sent.
pub(crate) fn from_template(body: &mut Fields) -> Result<Option<Filled<'static>>, Problem> {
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
    let fault =
        |field: &str, detail: &str, fix: &str| Fault::new(field, Code::ValueWrong, detail, fix);
    let Some(template) = templates::find(&named) else {
        let detail = format!("There is no template called \"{}\".", shortened(&named));
        let fix = "\"GET /api/v1/organizations/{organization}/templates\" lists them.";
        return Err(faulty(vec![fault("template", &detail, fix)]));
    };
    let filled = template.app(&sent.unwrap_or_default());
    let filled = filled.map_err(|why| match why {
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
    })?;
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
    body.unless_sent("name", template.name.clone().into());
    body.unless_sent("title", template.title.clone().into());
    if let Some(address) = &filled.launch_address {
        body.unless_sent("launch_address", address.clone().into());
    }
    body.unless_sent("needs_full_name", filled.needs_full_name.into());
    body.unless_sent("oidc", Value::Object(oidc));
    Ok(Some(filled))
}
