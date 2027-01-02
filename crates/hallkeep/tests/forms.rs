//! Where the answer to each form leads. Browsers hold `form-action` in a page's policy against every address
//! that the answer to its form redirects to, and stop at another site's without a word. So where a form can
//! lead on to an app, a page of ours goes on by itself, and a test in a real browser walks it. A new address
//! that takes a form is added here.

#![cfg(test)]

use std::path::{Path, PathBuf};

/// The walks, one for each way on to an app, or to the program that an agent works in. No browser can come back from
/// an outside login that says yes without a server on the net, so those are walked beside the pages.
const WALKS: &str = concat!(
    include_str!("../../../tests/browser/journeys/onward.spec.ts"),
    include_str!("../../../tests/browser/connect.spec.ts"),
    include_str!("../src/outside_coming.rs"),
    include_str!("../src/outside_new.rs"),
);

enum Leads {
    /// To a page of ours, and from there on only by a link or a button.
    Here,
    /// On to an app, when they were on the way to one, or to another login server. The name of the walk.
    On(&'static str),
    /// The page's script asks it, and goes where it is told by itself.
    Script,
    /// Pages and programs of others send to it, and none of ours.
    Others,
}

use Leads::{Here, On, Others, Script};

const FORMS: &[(&str, Leads)] = &[
    (
        "/address",
        On("saying that an address is theirs leads on to the app"),
    ),
    (
        "/address/not-now",
        On("going on without an address leads on to the app"),
    ),
    ("/approvals/{organization}/{approval}", Here),
    ("/moves/{organization}/{move}", Here),
    (
        "/outside/try/{organization}/{login}",
        On("trying an outside login leads on to the other server, and back"),
    ),
    ("/outside/saml/{login}/answer", Others),
    ("/outside/account/{id}/sign-in", Here),
    (
        "/outside/account/{id}/connect",
        On("connecting_an_account_leads_on_to_the_app"),
    ),
    (
        "/outside/account/{id}/instead",
        On("either_answer_leads_on_to_the_app"),
    ),
    (
        "/outside/account/{id}/stay",
        On("either_answer_leads_on_to_the_app"),
    ),
    ("/outside/account/{id}/new", Here),
    ("/outside/account/{id}/new/{code}", Here),
    ("/outside/account/{id}/join", Here),
    (
        "/outside/account/{id}/join/{code}",
        On("joining_by_a_login_leads_on_to_the_app"),
    ),
    ("/invitation/{link}", Here),
    ("/invitation/{link}/sign-in", Here),
    ("/invitation/{link}/join", Here),
    ("/invitation/{link}/password", Here),
    ("/invitation/{link}/start", Script),
    ("/invitation/{link}/finish", Script),
    (
        "/no-access/ask",
        On("asking for access leads on to an app that is open by then"),
    ),
    ("/apps/ask", Here),
    ("/sign-in", Here),
    ("/sign-in/start", Script),
    ("/sign-in/finish", Script),
    // Back to the app only by a link.
    ("/sign-out", Here),
    ("/passkeys/new", Here),
    ("/passkeys/new/start", Script),
    ("/passkeys/new/finish", Script),
    ("/recover", Here),
    ("/recover/{link}", Here),
    ("/recover/{link}/start", Script),
    ("/recover/{link}/finish", Script),
    ("/recover/{link}/second-step", Here),
    ("/recover/{link}/password", Here),
    ("/setup/{link}", Here),
    ("/setup/{link}/start", Script),
    ("/setup/{link}/finish", Script),
    (
        "/sign-in/password",
        On("a password leads on to the app, and going back sends nothing again"),
    ),
    ("/sign-in/code", Here),
    (
        "/sign-in/code/{id}",
        On("a code by mail leads on to the app"),
    ),
    ("/sign-up", Here),
    ("/sign-up/as-i-am", Here),
    ("/sign-up/as-i-am/show", Here),
    ("/sign-up/as-i-am/start", Script),
    ("/sign-up/as-i-am/finish", Script),
    (
        "/sign-up/as-i-am/join",
        On("somebody signed in signs up as who they are, and it leads on to the app"),
    ),
    ("/sign-up/{code}/name/start", Script),
    ("/sign-up/{code}/name/finish", Script),
    // Of somebody who is known already.
    (
        "/sign-up/{code}",
        On("signing up leads on to the app, and the digits alone do for whoever is known"),
    ),
    (
        "/sign-up/{code}/name",
        On("signing up leads on to the app, and the digits alone do for whoever is known"),
    ),
    (
        "/sign-in/second-step",
        On("a second step that is asked for later leads on to the app"),
    ),
    (
        "/sign-in/second-step/{id}",
        On("a second step leads on to the app, and so does a recovery code"),
    ),
    ("/ways-in/sessions/end", Here),
    ("/ways-in/sessions/end-others", Here),
    ("/ways-in/passkeys/{id}/name", Here),
    ("/ways-in/passkeys/{id}/remove", Here),
    ("/ways-in/accounts/{id}/remove", Here),
    (
        "/ways-in/password",
        On("a password that is set on the way leads on to the app"),
    ),
    ("/ways-in/password/remove", Here),
    // It shows the recovery codes, and goes on by a link.
    ("/ways-in/second-step", Here),
    ("/ways-in/second-step/remove", Here),
    ("/ways-in/recovery-codes", Here),
    ("/ways-in/addresses/{id}", Here),
    (
        "/ways-in/codes/{id}",
        On("showing an address leads on to an app that asks for no more"),
    ),
    // Proxies ask there, by whatever method the browser came with.
    ("ASKED_BY_NGINX", Others),
    ("ASKED_BY_CADDY", Others),
    ("ASKED_BY_TRAEFIK", Others),
    ("&format!(\"{ASKED_BY_ENVOY}/\")", Others),
    ("&format!(\"{ASKED_BY_ENVOY}/{{*path}}\")", Others),
    // `/connect/ask`, by a page of ours also after a no.
    (
        "PAGE",
        On("a person lets a program in with the keyboard alone, and it comes back by itself"),
    ),
    // On the app's own host, where none of our forms is.
    ("&format!(\"{OWN_PATH}sign-in\")", Others),
    ("&format!(\"{OWN_PATH}back\")", Others),
    // These two say to any other method that they do not take it.
    ("OidcAddresses::DISCOVERY", Others),
    ("OidcAddresses::KEYS", Others),
    ("OidcAddresses::AUTHORIZATION", Others),
    ("OidcAddresses::SIGN_OUT", Others),
    ("OidcAddresses::TOKEN", Others),
    ("OidcAddresses::REVOCATION", Others),
    ("OidcAddresses::USERINFO", Others),
    ("OidcAddresses::INTROSPECTION", Others),
    // From the app, for whoever is to sign in there. They come back to the app by a page whose policy is its own.
    (
        "/saml/{organization}/sign-in",
        On("an answer by SAML goes to the app, which leads on to another host"),
    ),
    // What there is not, on the pages.
    ("fallback async || Problem::NotFound", Here),
    ("method_not_allowed_fallback async || Problem::Method", Here),
];

/// What stands before the bracket that closes the one before it, and what comes after.
fn to_the_end(text: &str) -> (&str, &str) {
    let mut open = 1;
    let end = text.find(|one| {
        open += match one {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        open == 0
    });
    let (before, bracket) = text.split_at(end.unwrap());
    (before, bracket.strip_prefix(')').unwrap())
}

/// The methods of `get(one).post(two)`, or none for something else, such as a function that makes them.
fn methods(handlers: &str) -> Option<Vec<&str>> {
    let mut rest = handlers.trim().trim_start_matches("axum::routing::");
    let mut found = Vec::new();
    while let Some((method, after)) = rest.split_once('(') {
        let method = method.trim().trim_start_matches('.');
        let is_known = ["get", "post", "any", "head", "options", "fallback"].contains(&method);
        if !is_known {
            return None;
        }
        found.push(method);
        rest = to_the_end(after).1.trim();
    }
    (["", ","].contains(&rest) && !found.is_empty()).then_some(found)
}

/// The first argument of each `.route(..)` that can take a POST, and what else can answer one: a service, or
/// what is asked for every address that there is not. One whose handlers cannot be read here is among them, so
/// that whoever adds it says what it is.
fn forms_in(text: &str) -> Vec<String> {
    let code = text.split("#[cfg(test)]\nmod ").next().unwrap();
    let mut parts = code.split(".route(");
    let mut others = parts.next().unwrap().to_owned();
    let mut found = Vec::new();
    for after in parts {
        let (route, after) = to_the_end(after);
        others.push_str(after);
        let (address, handlers) = route.split_once(',').unwrap();
        let methods = methods(handlers);
        let only_reads = |all: Vec<_>| {
            all.iter()
                .all(|one| ["get", "head", "options"].contains(one))
        };
        if !methods.is_some_and(only_reads) {
            found.push(address.trim().trim_matches('"').to_owned());
        }
    }
    for way in [
        "route_service",
        "nest_service",
        "fallback",
        "fallback_service",
        "method_not_allowed_fallback",
    ] {
        for after in others.split(&format!(".{way}(")).skip(1) {
            found.push(format!("{way} {}", to_the_end(after).0.trim()));
        }
    }
    found
}

fn sources(folder: PathBuf, all: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for path in entries.map(|entry| entry.unwrap().path()) {
        if path.is_dir() {
            sources(path, all);
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            all.push(path);
        }
    }
}

#[test]
fn a_form_is_seen_however_it_is_added() {
    let text = "
        .route(\"/one\", get(one))
        .route(
            \"/two/{id}\",
            get(two::<S>).post(two_done::<S>),
        )
        .route(THREE, axum::routing::post(three))
        .route(\"/four\", any(four))
        .route(\"/five\", get(five).head(async || no(\"GET\")))
        .route(\"/six\", get(six).fallback(other))
        .route(\"/seven\", ask(Way::Seven))
        .route(\"/eight\", get(eight).merge(more))
        .route(\"/nine\", on(MethodFilter::POST, nine))
        .route_service(\"/ten\", ten)
        .fallback(eleven)
#[cfg(test)]
mod tests { fn twelve() { Router::new().route(\"/twelve\", post(twelve)) }";
    let found = [
        "/two/{id}",
        "THREE",
        "/four",
        "/six",
        "/seven",
        "/eight",
        "/nine",
        "route_service \"/ten\", ten",
        "fallback eleven",
    ];
    assert_eq!(forms_in(text), found);
}

/// The API and the MCP server take no forms: what they are sent is JSON.
#[test]
fn every_form_says_where_it_leads_and_each_way_to_an_app_is_walked() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut there = Vec::new();
    for one in std::fs::read_dir(crates).unwrap() {
        let one = one.unwrap().path();
        if one.ends_with("api") || one.ends_with("mcp") {
            continue;
        }
        let mut all = Vec::new();
        sources(one.join("src"), &mut all);
        // Only tests, the servers that they talk to, and the text that one is tried with.
        all.retain(|path| !path.ends_with("strangers.rs") && !path.ends_with("tests.rs"));
        for path in all {
            there.extend(forms_in(&std::fs::read_to_string(path).unwrap()));
        }
    }
    there.sort_unstable();
    let mut said: Vec<_> = FORMS
        .iter()
        .map(|(address, _)| (*address).to_owned())
        .collect();
    said.sort_unstable();
    assert_eq!(said, there);
    for (address, leads) in FORMS {
        if let On(walk) = leads {
            let is_walked = WALKS.contains(&format!("test(\"{walk}\""))
                || WALKS.contains(&format!("async fn {walk}()"));
            assert!(is_walked, "{address}: nothing walks \"{walk}\"");
        }
    }
}
