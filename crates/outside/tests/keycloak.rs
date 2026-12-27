//! People come from a real Keycloak (`scripts/test-outside`), whose authors never heard of us.

#![cfg(test)]

use std::collections::BTreeMap;
use std::sync::LazyLock;

use hallkeep_outside::{
    Answer, Asked, Begun, Browser, Fault, Kind, Login, Method, NotSent, OnlyWith, Request,
    Returned, Said, Secret, Sends, Server,
};
use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder};
use time::{Duration, OffsetDateTime};
use url::Url;
use zeroize::Zeroizing;

const AT: &str = "https://keycloak.example.com";
const ISSUER: &str = "https://keycloak.example.com/realms/northwind";
const RETURNS_TO: &str = "https://id.example.org/outside/keycloak/back";
const ROBIN: &str = "0b0f6f0e-3c5b-4d0a-9a52-6f1d7a3f4c01";
const ANA: &str = "0b0f6f0e-3c5b-4d0a-9a52-6f1d7a3f4c02";
static BROWSER: LazyLock<Browser> = LazyLock::new(|| Browser::of("a cookie").unwrap());

/// Stands before Keycloak, at the address that it calls its own.
struct Keycloak {
    base: String,
    http: Client,
}

impl Keycloak {
    fn new() -> Self {
        let http = Client::builder().redirect(Policy::none());
        Self {
            base: std::env::var("HALLKEEP_KEYCLOAK").unwrap(),
            http: http.build().unwrap(),
        }
    }

    fn at(&self, address: &str) -> String {
        address.replacen(AT, &self.base, 1)
    }

    fn passed_on(request: RequestBuilder) -> RequestBuilder {
        request
            .header("x-forwarded-proto", "https")
            .header("x-forwarded-host", "keycloak.example.com")
            .header("x-forwarded-port", "443")
    }
}

impl Sends for Keycloak {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let address = self.at(request.address.as_str());
        let mut asks = match request.method {
            Method::Get => self.http.get(address),
            Method::Post => self.http.post(address),
        };
        asks = asks.header("accept", request.accept);
        if let Some(shown) = request.authorization() {
            asks = asks.header("authorization", shown.as_str());
        }
        if let Some(form) = &request.form {
            asks = asks
                .header("content-type", "application/x-www-form-urlencoded")
                .body(form.to_string());
        }
        let answer = Self::passed_on(asks).send().await.unwrap();
        Ok(Answer {
            status: answer.status().as_u16(),
            body: Zeroizing::new(answer.bytes().await.unwrap().to_vec()),
        })
    }
}

/// Somebody's browser, as far as Keycloak's pages need one.
#[derive(Default)]
struct Comes {
    cookies: BTreeMap<String, String>,
    /// How many times they typed their password.
    typed: usize,
}

impl Comes {
    /// What a page answered: where it sends them, or what is on it.
    async fn ask(&mut self, request: RequestBuilder) -> Result<String, String> {
        let cookies: Vec<_> = self
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        let request = Keycloak::passed_on(request).header("cookie", cookies.join("; "));
        let answer = request.send().await.unwrap();
        for cookie in answer.headers().get_all("set-cookie") {
            let cookie = cookie.to_str().unwrap().split(';').next().unwrap();
            let (name, value) = cookie.split_once('=').unwrap();
            self.cookies.insert(name.to_owned(), value.to_owned());
        }
        match answer.headers().get("location") {
            Some(to) => Ok(to.to_str().unwrap().to_owned()),
            None => Err(answer.text().await.unwrap()),
        }
    }

    /// Goes there, signs in where that is asked, and gives the query that they come back with.
    async fn goes(&mut self, keycloak: &Keycloak, address: &Url, name: &str) -> String {
        let mut to = address.to_string();
        for _ in 0..10 {
            if let Some(query) = to.strip_prefix(RETURNS_TO) {
                return query.strip_prefix('?').unwrap().to_owned();
            }
            to = match self.ask(keycloak.http.get(keycloak.at(&to))).await {
                Ok(to) => to,
                Err(page) => {
                    let (_, form) = page.split_once("id=\"kc-form-login\"").expect(&page);
                    let (_, action) = form.split_once("action=\"").unwrap();
                    let action = action.split('"').next().unwrap().replace("&amp;", "&");
                    let password = format!("password-of-{name}");
                    let form = url::form_urlencoded::Serializer::new(String::new())
                        .extend_pairs([("username", name), ("password", &password)])
                        .finish();
                    let form = keycloak
                        .http
                        .post(keycloak.at(&action))
                        .header("content-type", "application/x-www-form-urlencoded")
                        .body(form);
                    self.typed += 1;
                    self.ask(form).await.expect("the password is right")
                }
            };
        }
        panic!("Keycloak sends them on and on");
    }
}

fn login(app: &str, secret: &str, company: Option<&str>) -> Login {
    let kind = Kind::OpenId {
        issuer: ISSUER.to_owned(),
        only: company.map(|company| OnlyWith {
            claim: "company".to_owned(),
            is: company.to_owned(),
        }),
    };
    let returns_to = Url::parse(RETURNS_TO).unwrap();
    Login::new(kind, app, Secret::new(secret), returns_to).unwrap()
}

async fn signs_in(
    keycloak: &Keycloak,
    login: &Login,
    server: &mut Server,
    asked: Asked,
    (browser, name): (&mut Comes, &str),
) -> Result<Said, Fault> {
    let now = OffsetDateTime::now_utc;
    let (address, begun) = login.begin(server, asked, *BROWSER, now())?;
    let query = browser.goes(keycloak, &address, name).await;
    let begun = Begun::read(&begun.text()?)?;
    let back = begun.back(Returned::read(&query)?, login, server, *BROWSER, now())?;
    back.finish(keycloak, server, now()).await
}

#[tokio::test]
#[ignore = "scripts/test-outside runs it, and says where Keycloak is"]
async fn people_come_from_keycloak() {
    let keycloak = Keycloak::new();
    // Each has a key of its own there, which Keycloak makes when it first needs it.
    for (app, secret) in [
        ("hallkeep-rs256", "secret-of-rs256"),
        ("hallkeep-ps256", "secret-of-ps256"),
        ("hallkeep-es256", "secret-of-es256"),
    ] {
        let login = login(app, secret, None);
        let now = OffsetDateTime::now_utc();
        let mut server = login.look_up(&keycloak, now).await.unwrap();
        assert!(server.told().names_itself);
        for (name, id, shown, verified) in [
            ("robin", ROBIN, "Robin Vega", true),
            ("ana", ANA, "Ana Costa", false),
        ] {
            let comes = (&mut Comes::default(), name);
            let said = signs_in(&keycloak, &login, &mut server, Asked::default(), comes).await;
            let said = said.unwrap_or_else(|fault| panic!("{app}, {name}: {fault:?}"));
            assert_eq!((said.who().issuer(), said.who().subject()), (ISSUER, id));
            let claims = said.claims().unwrap();
            assert_eq!(claims.name.as_ref().unwrap().as_they_say(), shown);
            let address = claims.addresses[0].as_they_say();
            assert_eq!(address.address, format!("{name}@example.com"));
            assert_eq!(address.they_call_it_verified, verified);
        }
    }
}

#[tokio::test]
#[ignore = "scripts/test-outside runs it, and says where Keycloak is"]
async fn keycloak_is_asked_for_more_and_held_to_it() {
    let keycloak = Keycloak::new();
    let login = login("hallkeep-rs256", "secret-of-rs256", None);
    let now = OffsetDateTime::now_utc();
    let mut server = login.look_up(&keycloak, now).await.unwrap();
    let mut browser = Comes::default();
    let recent = Asked {
        no_longer_ago: Some(Duration::ZERO),
        ..Asked::default()
    };
    // Signed in there already, they type nothing, unless we want it to be now.
    for (asked, typed) in [(Asked::default(), 1), (Asked::default(), 1), (recent, 2)] {
        // It counts in whole seconds, so what was in this one is recent enough.
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let comes = (&mut browser, "robin");
        let began = OffsetDateTime::now_utc();
        let asks_when = asked.no_longer_ago.is_some();
        let said = signs_in(&keycloak, &login, &mut server, asked, comes).await;
        let signed_in_at = said.unwrap().signed_in_at();
        assert_eq!(browser.typed, typed);
        if asks_when {
            assert!(signed_in_at.unwrap() >= began - Duration::SECOND);
        }
    }
    // Keycloak lets somebody in who did not do what we asked for, and says so.
    let in_a_way = Asked {
        in_one_of: vec!["gold".to_owned()],
        ..Asked::default()
    };
    let comes = (&mut browser, "robin");
    let said = signs_in(&keycloak, &login, &mut server, in_a_way, comes).await;
    assert_eq!(said.err(), Some(Fault::NotAsAsked));
}

#[tokio::test]
#[ignore = "scripts/test-outside runs it, and says where Keycloak is"]
async fn who_is_not_meant_does_not_come_in_from_keycloak() {
    let keycloak = Keycloak::new();
    for (app, secret, company, fault) in [
        ("hallkeep-ps256", "secret-of-ps256", Some("northwind"), None),
        (
            "hallkeep-ps256",
            "secret-of-ps256",
            Some("southwind"),
            Some(Fault::NotForThisAccount),
        ),
        (
            "hallkeep-rs256",
            "secret-of-rs256",
            Some("northwind"),
            Some(Fault::NotForThisAccount),
        ),
        (
            "hallkeep-rs256",
            "secret-of-ps256",
            None,
            Some(Fault::ClientRefused),
        ),
    ] {
        let login = login(app, secret, company);
        let now = OffsetDateTime::now_utc();
        let mut server = login.look_up(&keycloak, now).await.unwrap();
        let comes = (&mut Comes::default(), "robin");
        let said = signs_in(&keycloak, &login, &mut server, Asked::default(), comes).await;
        assert_eq!(said.err(), fault, "{app}, {company:?}");
    }

    // A code counts once.
    let login = login("hallkeep-rs256", "secret-of-rs256", None);
    let now = OffsetDateTime::now_utc;
    let mut server = login.look_up(&keycloak, now()).await.unwrap();
    let begins = login.begin(&server, Asked::default(), *BROWSER, now());
    let (address, begun) = begins.unwrap();
    let query = Comes::default().goes(&keycloak, &address, "robin").await;
    let kept = begun.text().unwrap();
    for fault in [None, Some(Fault::Over)] {
        let begun = Begun::read(&kept).unwrap();
        let returned = Returned::read(&query).unwrap();
        let back = begun
            .back(returned, &login, &server, *BROWSER, now())
            .unwrap();
        let said = back.finish(&keycloak, &mut server, now()).await;
        assert_eq!(said.err(), fault);
    }
}
