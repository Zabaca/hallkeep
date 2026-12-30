//! Whether people whom nobody invited can sign up to an app (ticket 41).

use serde_json::{Map, Value, json};

use crate::run::{Done, Said, named, notes};
use crate::server::{Ask, Server};
use crate::shown::{flag, items, text, time};

/// What is said of it. What is not stays as it is.
pub(crate) struct To<'a> {
    pub owner: Option<&'a str>,
    /// With none in it, every address can sign up.
    pub domains: Option<&'a Vec<String>>,
    pub waits: Option<bool>,
    pub own: Option<bool>,
    /// The word that the app keeps its customers apart.
    pub keeps_apart: bool,
}

pub(crate) async fn set(server: &Server, app: &str, to: &To<'_>, off: bool) -> Done {
    let path = ["apps", named(app)?, "sign-up"];
    let mut body = Map::new();
    let mut says = |name: &str, value: Option<Value>| {
        body.extend(value.map(|value| (name.to_owned(), value)));
    };
    says("owner", to.owner.map(|owner| json!(owner)));
    says("domains", to.domains.map(|domains| json!(domains)));
    says("waits", to.waits.map(|waits| json!(waits)));
    says("own", to.own.map(|own| json!(own)));
    says("keeps_apart", to.keeps_apart.then_some(json!(true)));
    let ask = if off {
        Ask::delete(&path)
    } else if body.is_empty() {
        Ask::get(&path)
    } else {
        Ask::post(&path, Value::Object(body))
    };
    Ok(Said::new(server.ask(ask).await?, said))
}

fn said(set: &Value) -> String {
    let app = text(set, "/app/title");
    let into = set.get("organization").filter(|into| !into.is_null());
    let into = into.map(|into| text(into, "/title"));
    let mut said = match (flag(set, "/open"), into) {
        (true, _) if flag(set, "/own") => format!(
            "{} can sign up to {app} by themselves, since {}. Each makes an organization of their own then. {}",
            whose(set),
            time(set, "/since"),
            to_take(set, &app),
        ),
        (true, into) => format!(
            "{} can sign up to {app} by themselves, since {}. They belong to {} then{}.",
            whose(set),
            time(set, "/since"),
            into.unwrap_or_default(),
            match flag(set, "/waits") {
                true => ", and can open it once somebody there gives them access",
                false => "",
            }
        ),
        (false, _) if flag(set, "/own") => {
            format!("Nobody new can sign up to {app}. Whoever has signed up stays where they are.")
        }
        (false, Some(into)) => {
            format!("Nobody new can sign up to {app}. Whoever has signed up stays in {into}.")
        }
        (false, None) => format!(
            "Nobody can sign up to {app}. To let people, say who owns their organization with \"--owner ADDRESS\", or have each make their own with \"--own\"."
        ),
    };
    let waiting = set.pointer("/waiting").and_then(Value::as_u64);
    if let Some(waiting @ 1..) = waiting.filter(|_| flag(set, "/waits")) {
        said.push_str(&format!(" Waiting for that: {waiting}."));
    }
    said.push_str(&notes(set));
    said
}

/// What whoever turns it on by the word at once has read nowhere else.
fn to_take(set: &Value, app: &str) -> String {
    let titles = items(set, "/roles").iter().map(|role| text(role, "/title"));
    let mut roles: Vec<_> = titles.map(|title| format!("\"{title}\"")).collect();
    let more = set.pointer("/more_roles").and_then(Value::as_u64);
    if let Some(more @ 1..) = more {
        roles.push(format!("{more} more"));
    }
    let these = match roles.as_slice() {
        [] => String::new(),
        all => format!(" In {app} these are: {}.", all.join(", ")),
    };
    format!(
        "Whoever signs up owns their organization, and can give themselves every role that the app has.{these} So no role may open anything of another customer, or of yours. Your own people are those of your organization's id."
    )
}

fn whose(set: &Value) -> String {
    let domains = items(set, "/domains").iter().filter_map(Value::as_str);
    let domains: Vec<_> = domains.collect();
    match domains.as_slice() {
        [] => "Anybody".to_owned(),
        all => format!("Whoever has an address at {}", all.join(" or ")),
    }
}
