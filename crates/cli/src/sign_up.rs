//! Whether people whom nobody invited can sign up to an app (ticket 41).

use serde_json::{Value, json};

use crate::run::{Done, Said, named, notes};
use crate::server::{Ask, Server};
use crate::shown::{flag, text, time};

pub(crate) async fn set(server: &Server, app: &str, owner: Option<&str>, off: bool) -> Done {
    let path = ["apps", named(app)?, "sign-up"];
    let ask = match owner {
        Some(owner) => Ask::post(&path, json!({ "owner": owner })),
        None if off => Ask::delete(&path),
        None => Ask::get(&path),
    };
    Ok(Said::new(server.ask(ask).await?, said))
}

fn said(set: &Value) -> String {
    let app = text(set, "/app/title");
    let into = set.get("organization").filter(|into| !into.is_null());
    let into = into.map(|into| text(into, "/title"));
    let mut said = match (flag(set, "/open"), into) {
        (true, into) => format!(
            "Anybody can sign up to {app} by themselves, since {}. They belong to {} then.",
            time(set, "/since"),
            into.unwrap_or_default()
        ),
        (false, Some(into)) => {
            format!("Nobody new can sign up to {app}. Whoever has signed up stays in {into}.")
        }
        (false, None) => format!(
            "Nobody can sign up to {app}. To let people, say who owns their organization with \"--owner ADDRESS\"."
        ),
    };
    said.push_str(&notes(set));
    said
}
