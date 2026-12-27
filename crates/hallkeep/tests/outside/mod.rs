//! An outside login that is a Hallkeep too, which gives nothing away that it does not have to.

use hallkeep_outside::{
    Answer, Asked, Back, Begun, Browser as Comes, Fault, Kind, Login, Method, NotSent, Request,
    Returned, Said, Secret, Sends, Server as Theirs,
};
use time::Duration;
use url::form_urlencoded;
use zeroize::Zeroizing;

use super::*;

fn comes_in() -> Comes {
    Comes::of("a cookie").unwrap()
}

/// Sends requests to the server, whose address nobody else could reach.
struct Sender<'a>(&'a Server);

impl Sends for Sender<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let path = request.address.as_str().strip_prefix(ISSUER).unwrap();
        let caller = || match request.authorization() {
            Some(shown) => self.0.browser().with("authorization", &shown),
            None => self.0.browser(),
        };
        let form = request.form.as_ref().map_or("", |form| form.as_str());
        let form: Vec<_> = form_urlencoded::parse(form.as_bytes())
            .into_owned()
            .collect();
        let page = answered(|| async {
            match request.method {
                Method::Get => caller().get(path).await,
                Method::Post => send(&mut caller(), path, &form).await,
            }
        });
        let page = page.await;
        Ok(Answer {
            status: page.status,
            body: Zeroizing::new(page.body.into_bytes()),
        })
    }
}

fn login(app: &App, secret: &str) -> Login {
    let kind = Kind::OpenId {
        issuer: ISSUER.to_owned(),
        only: None,
    };
    let returns_to = Url::parse(&app.redirect).unwrap();
    Login::new(kind, &app.client_id, Secret::new(secret), returns_to).unwrap()
}

/// Sends somebody there, who signs in with their passkey.
async fn sets_off(
    login: &Login,
    theirs: &Theirs,
    asked: Asked,
    (browser, passkey): (&mut Browser, &mut Passkey),
) -> (Begun, String) {
    let now = OffsetDateTime::now_utc();
    let (address, begun) = login.begin(theirs, asked, comes_in(), now).unwrap();
    let path = address.as_str().strip_prefix(ISSUER).unwrap();
    let page = through_sign_in(browser, passkey, path).await;
    assert_eq!(page.status, 303, "{}", page.body);
    let (_, query) = page.header("location").split_once('?').unwrap();
    (begun, query.to_owned())
}

fn back<'a>(
    login: &'a Login,
    theirs: &Theirs,
    begun: Begun,
    query: &str,
) -> Result<Back<'a>, Fault> {
    let returned = Returned::read(query).unwrap();
    begun.back(
        returned,
        login,
        theirs,
        comes_in(),
        OffsetDateTime::now_utc(),
    )
}

async fn finish(server: &Server, theirs: &mut Theirs, back: Back<'_>) -> Result<Said, Fault> {
    let now = OffsetDateTime::now_utc();
    back.finish(&Sender(server), theirs, now).await
}

#[tokio::test]
async fn somebody_comes_from_another_hallkeep() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let login = login(&app, app.secret.as_ref().unwrap());
    let sender = Sender(&server);
    let now = OffsetDateTime::now_utc();
    let mut theirs = login.look_up(&sender, now).await.unwrap();
    assert!(theirs.told().names_itself);

    let mut browser = server.browser();
    let comes = (&mut browser, &mut passkey);
    let (begun, query) = sets_off(&login, &theirs, Asked::default(), comes).await;
    let came = back(&login, &theirs, begun, &query).unwrap();
    let first = finish(&server, &mut theirs, came).await.unwrap();
    assert_eq!(first.who().issuer(), ISSUER);
    let robin = server.database.value("SELECT subject FROM subjects").await;
    assert_eq!(first.who().subject(), robin);
    let name = first.claims().unwrap().name.as_ref().unwrap();
    assert_eq!(name.as_they_say(), "Robin Vega");

    // Whoever is signed in there already is asked again, when we want that.
    let asked = Asked {
        no_longer_ago: Some(Duration::ZERO),
        in_one_of: ["phr", "mfa"].map(str::to_owned).to_vec(),
        choose: false,
    };
    let began = OffsetDateTime::now_utc();
    let comes = (&mut browser, &mut passkey);
    let (begun, query) = sets_off(&login, &theirs, asked, comes).await;
    let came = back(&login, &theirs, begun, &query).unwrap();
    let again = finish(&server, &mut theirs, came).await.unwrap();
    assert!(again.who() == first.who());
    assert!(again.signed_in_at().unwrap() >= began - Duration::SECOND);
    let level = again.how().level.as_ref().unwrap();
    assert_eq!(level.as_they_say(), "phr");
}

/// Two logins at one server, as two organizations would have them.
#[tokio::test]
async fn what_another_hallkeep_refuses_ends_the_sign_in() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let wiki = connect(&server, "Wiki", true).await;
    let chat = connect(&server, "Chat", true).await;
    let ours = login(&wiki, wiki.secret.as_ref().unwrap());
    let others = login(&chat, chat.secret.as_ref().unwrap());
    let sender = Sender(&server);
    let now = OffsetDateTime::now_utc();
    let mut theirs = ours.look_up(&sender, now).await.unwrap();
    let nothing = Asked::default;

    // The other login's secret does not open this one.
    let mistyped = login(&wiki, chat.secret.as_ref().unwrap());
    let comes = (&mut server.browser(), &mut passkey);
    let (begun, query) = sets_off(&mistyped, &theirs, nothing(), comes).await;
    let came = back(&mistyped, &theirs, begun, &query).unwrap();
    let said = finish(&server, &mut theirs, came).await;
    assert_eq!(said.err(), Some(Fault::ClientRefused));

    // A code that was given to the other login, with the state of this one.
    let comes = (&mut server.browser(), &mut passkey);
    let (_, of_others) = sets_off(&others, &theirs, nothing(), comes).await;
    let comes = (&mut server.browser(), &mut passkey);
    let (begun, query) = sets_off(&ours, &theirs, nothing(), comes).await;
    let read = |query: &str| -> BTreeMap<String, String> {
        form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect()
    };
    let mut mixed = read(&query);
    mixed.insert("code".to_owned(), read(&of_others)["code"].clone());
    let mixed = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(mixed)
        .finish();
    let came = back(&ours, &theirs, begun, &mixed).unwrap();
    let said = finish(&server, &mut theirs, came).await;
    assert_eq!(said.err(), Some(Fault::Over));

    // Its whole answer, at this one.
    let comes = (&mut server.browser(), &mut passkey);
    let (begun, _) = sets_off(&ours, &theirs, nothing(), comes).await;
    let came = back(&ours, &theirs, begun, &of_others);
    assert_eq!(came.err(), Some(Fault::Over));

    // A code counts once, whatever we kept.
    let comes = (&mut server.browser(), &mut passkey);
    let (begun, query) = sets_off(&ours, &theirs, nothing(), comes).await;
    let kept = begun.text().unwrap();
    for refused in [None, Some(Fault::Over)] {
        let begun = Begun::read(&kept).unwrap();
        let came = back(&ours, &theirs, begun, &query).unwrap();
        let said = finish(&server, &mut theirs, came).await;
        assert_eq!(said.err(), refused);
    }
}
