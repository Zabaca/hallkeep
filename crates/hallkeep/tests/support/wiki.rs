//! An app that signs in by OpenID Connect and stays signed in, for the tests of what comes after a restore.

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_core::AppId;

use super::{Browser, Page, Server, text};

const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CALLBACK: &str = "https://wiki.example.com/callback";

/// An app that everybody here has access to, and that can stay signed in.
pub async fn connect(server: &Server) -> String {
    let id = AppId::new();
    let app = format!(
        "INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT '{id}', o.id, i.id, 'wiki', 'Wiki' FROM organizations o, issuers i;
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT id, '{id}', id FROM organizations;
        INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses, offline_access)
            SELECT id, '{id}', '{id}', '{{{CALLBACK}}}', true FROM organizations;
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), organization_id, '{id}', id FROM memberships"
    );
    server.database.run(app).await;
    id.to_string()
}

/// Where the app's request for a code leads in this browser.
pub async fn code(browser: &mut Browser, app: &str) -> Page {
    let challenge = text(digest(&SHA256, VERIFIER.as_bytes()).as_ref());
    let asks = format!(
        "/oauth/authorize?client_id={app}&redirect_uri={CALLBACK}&response_type=code&state=1\
        &scope=openid+offline_access&code_challenge={challenge}&code_challenge_method=S256"
    );
    browser.get(&asks).await
}

pub fn code_in(page: &Page) -> String {
    let to = page.header("location");
    let (_, code) = to
        .split_once("code=")
        .unwrap_or_else(|| panic!("no code: {to}"));
    code.split('&').next().unwrap().to_owned()
}

pub async fn exchange(server: &Server, app: &str, code: &str) -> Page {
    let fields = [
        ("grant_type", "authorization_code"),
        ("client_id", app),
        ("code", code),
        ("redirect_uri", CALLBACK),
        ("code_verifier", VERIFIER),
    ];
    server.browser().send_form("/oauth/token", &fields).await
}

pub async fn refresh(server: &Server, app: &str, token: &str) -> Page {
    let fields = [
        ("grant_type", "refresh_token"),
        ("client_id", app),
        ("refresh_token", token),
    ];
    server.browser().send_form("/oauth/token", &fields).await
}
