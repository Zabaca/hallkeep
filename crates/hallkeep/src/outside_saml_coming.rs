//! Coming in by an outside login that speaks SAML (ticket 45, part e; refusal R68), through the pages and the database
//! that Hallkeep has, with the made-up server of `outside_saml_try`. No page and no address turns such a login on yet,
//! so these do it with SQL. What follows once it is known who came is 44's, and is tried in `outside_coming`.

use std::sync::Arc;

use hallkeep_core::{Mention, OutsideLoginId, PendingRequest, Visitor, Waiting};
use hallkeep_keys::{TokenHash, TokenKind};
use hallkeep_store::testing::end_membership;
use time::OffsetDateTime;
use tokio::task::JoinSet;

use crate::outside_coming::{
    connects, location, noted, on, press, session_of, stranger, unknown, way, who,
};
use crate::outside_saml_try::{ELSEWHERE, OVER, Saml, Says, form, key};
use crate::outside_try::{Browser, ISSUER, Log, Page, leads_nowhere};

const STEP: &str = "One more step";

async fn start() -> Saml {
    let saml = Saml::start().await;
    on(&saml.all, saml.login.id).await;
    saml
}

/// Leaves by this link of a sign-in page, and gives the id of the request.
async fn leaves_by(saml: &Saml, browser: &Browser, path: &str) -> String {
    let page = saml.all.asks(browser, path, None).await;
    saml.request_in(location(&page)).0
}

async fn leaves(saml: &Saml, browser: &Browser) -> String {
    leaves_by(saml, browser, &way(saml.login.id)).await
}

/// Goes there and comes back with what an honest server says.
async fn comes(saml: &Saml, browser: &Browser) -> Page {
    let asked = leaves(saml, browser).await;
    let to = saml.posted(&saml.says(&asked)).await;
    saml.all.asks(browser, &to, None).await
}

fn no(login: OutsideLoginId, why: &str) -> String {
    format!("/outside/saml/{login}/no?why={why}")
}

/// Nobody came in, and this is what they read.
fn is_nobody(page: &Page, status: u16, says: &str) {
    assert_eq!(page.status, status, "{says}: {}", page.body);
    assert!(page.body.contains(says), "{says}: {}", page.body);
    assert!(!page.body.contains("Robin"), "{says}: {}", page.body);
    assert_eq!(session_of(page), None);
}

/// Refusal R68: an account by SAML signs in whoever has said that it is theirs, and nobody is found by the address that
/// comes with it, nor by the same name at the same server by its other way.
#[tokio::test]
async fn an_account_by_saml_signs_in_whoever_connected_it_and_no_address_does() {
    let saml = start().await;
    let all = &saml.all;
    let a = &all.fixture.a;
    let theirs = "UPDATE memberships SET address = 'robin@northwind.example', address_said = true WHERE id =";
    let theirs = format!("SET session_replication_role = replica; {theirs}");
    let other = a.shared.membership;
    all.fixture
        .database
        .run(format!("{theirs} '{other}'"))
        .await;
    let same_name = format!(
        "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
        SELECT gen_random_uuid(), l.organization_id, '{}', l.id, '{}', 'Robin-0042', now()
        FROM outside_logins l WHERE l.id = '{}'",
        a.shared.person.as_uuid(),
        crate::outside_saml_try::THEM,
        all.login.id,
    );
    all.fixture.database.run(same_name).await;

    let browser = stranger();
    let came = comes(&saml, &browser).await;
    assert_eq!(who(all, &came).await, None);
    let (_, page) = unknown(all, &browser, &came).await;
    for told in [
        "Organization a does not know this Northwind account yet",
        "robin@northwind.example",
        "Robin &#60;Vega&#62;",
        "another=1",
    ] {
        assert!(page.body.contains(told), "{told}: {}", page.body);
    }
    assert!(!page.body.contains("verified"), "{}", page.body);

    let member = all.signed_in(a.member.session).await;
    let came = comes(&saml, &member).await;
    let (at, page) = unknown(all, &member, &came).await;
    assert!(
        page.body.contains("Connect this Northwind account to")
            && page.body.contains("at Organization a. From then on"),
        "{}",
        page.body
    );
    location(&press(all, &member, &at, &page.body, "connect").await);
    let came = comes(&saml, &stranger()).await;
    let is = a.member.person.as_uuid().to_string();
    assert_eq!(who(all, &came).await, Some(is));
    assert_eq!(location(&came), format!("{ISSUER}/"));

    // They do not belong there any more.
    let ends = end_membership(&all.fixture.store, &all.by, a.member.membership);
    ends.await.unwrap();
    let page = comes(&saml, &stranger()).await;
    is_nobody(&page, 403, "You do not belong to Organization a any more");
}

/// Refusal R68: an answer that holds is worth nothing in another browser, and nothing is ended by whoever tries it
/// there. The one who set off comes in by it once.
#[tokio::test]
async fn a_sign_in_by_saml_counts_once_in_its_own_browser() {
    let saml = Arc::new(start().await);
    let all = &saml.all;
    let member = all.signed_in(all.fixture.a.member.session).await;
    let browser = stranger();
    let asked = leaves(&saml, &browser).await;
    let to = saml.posted(&saml.says(&asked)).await;
    let waits = saml.waiting().await;
    let no_cookie = Browser {
        known_by: "a=b".to_owned(),
        session: None,
    };
    for other in [&stranger(), &no_cookie, &member, &all.admin().await] {
        let page = all.asks(other, &to, None).await;
        is_nobody(&page, 400, ELSEWHERE);
        leads_nowhere(&page);
        assert_eq!(saml.waiting().await, waits);
    }
    let mut at_once = JoinSet::new();
    for _ in 0..20 {
        let (saml, browser, to) = (saml.clone(), browser.clone(), to.clone());
        at_once.spawn(async move { saml.all.asks(&browser, &to, None).await.status });
    }
    let told = at_once.join_all().await;
    let through = told.iter().filter(|status| **status == 303).count();
    assert_eq!(through, 1, "{told:?}");
    is_nobody(&all.asks(&browser, &to, None).await, 400, OVER);
    let again = form(&saml.says(&asked).signed(&saml.key));
    assert_eq!(saml.refused(again).await, "over");

    // One assertion for two requests, which no honest server makes.
    let (first, second) = (leaves(&saml, &browser).await, leaves(&saml, &browser).await);
    let to = saml.posted(&saml.says(&first)).await;
    location(&all.asks(&browser, &to, None).await);
    let again = Says {
        assertion: saml.says(&first).assertion,
        ..saml.says(&second)
    };
    let to = saml.posted(&again).await;
    is_nobody(&all.asks(&browser, &to, None).await, 400, OVER);
}

/// Refusal R68: what is changed while somebody is on the way counts. A login that is off or was changed lets nobody in,
/// and an answer is read with the certificates of the moment at which they are back.
#[tokio::test]
async fn a_login_by_saml_that_changes_on_the_way_lets_nobody_in() {
    let saml = start().await;
    let all = &saml.all;
    let id = saml.login.id;
    let browser = stranger();
    let changes = [
        "UPDATE outside_logins SET disabled_at = now()",
        "UPDATE outside_logins SET address_in = gen_random_uuid()::text",
    ];
    for change in changes {
        // Before the answer comes, and after it.
        for is_there in [false, true] {
            on(all, id).await;
            let asked = leaves(&saml, &browser).await;
            let says = saml.says(&asked);
            let to = if is_there {
                saml.posted(&says).await
            } else {
                String::new()
            };
            all.fixture
                .database
                .run(format!("{change} WHERE id = '{id}'"))
                .await;
            if is_there {
                is_nobody(&all.asks(&browser, &to, None).await, 400, OVER);
            } else {
                assert_eq!(saml.refused(form(&says.signed(&saml.key))).await, "over");
            }
        }
    }
    on(all, id).await;
    let asked = leaves(&saml, &browser).await;
    let to = saml.posted(&saml.says(&asked)).await;
    let signed = hallkeep_core::shown_fingerprint(&saml.key.certificate.fingerprint);
    let signed = signed.replace([':', ' '], "").to_lowercase();
    let gone = format!(
        "DELETE FROM outside_certificates WHERE login_id = '{id}' AND fingerprint = decode('{signed}', 'hex')"
    );
    all.fixture.database.run(gone).await;
    let page = all.asks(&browser, &to, None).await;
    is_nobody(
        &page,
        400,
        "set up wrong between Northwind and Organization a",
    );
    assert_eq!(last(&saml).await.0, "saml_not_signed ");
    assert_eq!(noted(all, "session_started").await, "0");
}

/// What was written down last for the admins, and under which number.
async fn last(saml: &Saml) -> (String, String) {
    let last = "SELECT concat(details->>'why', ' ', details->>'brought_by_browser', ' ', reference)
        FROM audit_log WHERE kind = 'outside_login_failed' ORDER BY id DESC LIMIT 1";
    let last = saml.all.fixture.database.value(last).await;
    let (why, number) = last.rsplit_once(' ').unwrap();
    (why.to_owned(), number.to_owned())
}

/// Refusal R68: somebody whose sign-in came to nothing reads whose it is to mend, and an admin finds it by its number,
/// with the word that anybody can write it. The answer itself is used for nothing.
#[tokio::test]
async fn why_nobody_came_in_by_saml_is_told_to_them_and_found_by_the_admins() {
    let saml = start().await;
    let all = &saml.all;
    let browser = stranger();
    let asked = leaves(&saml, &browser).await;
    let honest = saml.says(&asked);
    let another = Says {
        them: "https://another.example".to_owned(),
        ..honest.clone()
    };
    for (posted, why, says) in [
        (
            honest.signed(&key(all)),
            "not_signed",
            "Something is set up wrong between Northwind and Organization a",
        ),
        (
            another.signed(&saml.key),
            "another_issuer",
            "Something is set up wrong between Northwind and Organization a",
        ),
        (
            "bm8gYW5zd2Vy".to_owned(),
            "unreadable",
            "Northwind did not answer as it should",
        ),
    ] {
        assert_eq!(saml.refused(form(&posted)).await, why);
        let page = all.asks(&browser, &no(saml.login.id, why), None).await;
        is_nobody(&page, 400, says);
        assert!(
            page.body
                .contains("Begin again in the app that you came from.")
        );
        let (written, number) = last(&saml).await;
        assert_eq!(written, format!("saml_{why} true"));
        assert!(page.body.contains(&number), "{number}: {}", page.body);
    }
    // They were turned away there, which can be how it is set up.
    let page = all
        .asks(&browser, &no(saml.login.id, "they_refused"), None)
        .await;
    is_nobody(&page, 400, "The other server let nobody in.");
    assert_eq!(last(&saml).await.0, "saml_they_refused true");

    // What anybody types makes no fault of ours, and no line for the admins.
    let written = noted(all, "outside_login_failed").await;
    let log = Log::default();
    let writes = log.clone();
    let listens = tracing_subscriber::fmt()
        .with_writer(move || writes.clone())
        .finish();
    let listens = tracing::subscriber::set_default(listens);
    for typed in ["library", "unfit_own", "Call+0800", ""] {
        let page = all.asks(&browser, &no(saml.login.id, typed), None).await;
        is_nobody(&page, 400, OVER);
        assert!(!page.body.contains("Northwind"), "{}", page.body);
    }
    drop(listens);
    let logged = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(!logged.contains("ERROR"), "{logged}");
    assert_eq!(noted(all, "outside_login_failed").await, written);
    // Whoever waits still waits.
    let to = saml.posted(&honest).await;
    location(&all.asks(&browser, &to, None).await);
}

/// Refusal R68: an answer to nothing signs nobody in, whoever sent it. Whoever comes by it is led to where a sign-in
/// begins, at a login that is on alone.
#[tokio::test]
async fn whoever_comes_from_their_side_is_asked_to_begin_here() {
    let saml = start().await;
    let all = &saml.all;
    let browser = stranger();
    let unasked = || form(&saml.says("_nobody").signed(&saml.key));
    let on_to = format!("href=\"{ISSUER}{}\"", way(saml.login.id));
    let is_led = async |why: &str| {
        let page = all.asks(&browser, &no(saml.login.id, why), None).await;
        is_nobody(&page, 400, STEP);
        assert!(page.body.contains(&on_to), "{}", page.body);
        assert!(page.body.contains("Go on with Northwind"), "{}", page.body);
        assert!(page.body.contains("Organization a signs in only"));
    };
    // Nobody waits there, so it is not read.
    assert_eq!(saml.refused(unasked()).await, "over");
    is_led("over").await;
    // Nor does anything else count then that somebody types.
    is_led("not_signed").await;
    // Somebody else does.
    leaves(&saml, &stranger()).await;
    let waits = saml.waiting().await;
    assert_eq!(saml.refused(unasked()).await, "another_request");
    is_led("another_request").await;
    assert_eq!(saml.waiting().await, waits);
    assert_eq!(noted(all, "outside_login_failed").await, "0");

    let off = "UPDATE outside_logins SET disabled_at = now()".to_owned();
    all.fixture.database.run(off).await;
    let page = all.asks(&browser, &no(saml.login.id, "over"), None).await;
    is_nobody(&page, 400, OVER);
    let nothing = no(OutsideLoginId::new(), "over");
    assert_eq!(all.asks(&browser, &nothing, None).await.body, page.body);
}

/// Whoever comes from an app goes on there, and whoever wants another account is asked there who they are.
#[tokio::test]
async fn a_sign_in_by_saml_leads_on_to_the_app_and_can_ask_for_another_account() {
    let saml = start().await;
    let all = &saml.all;
    let a = &all.fixture.a;
    let member = all.signed_in(a.member.session).await;
    let came = comes(&saml, &member).await;
    let (at, page) = unknown(all, &member, &came).await;
    location(&press(all, &member, &at, &page.body, "connect").await);

    let browser = stranger();
    let (_, token) = browser.known_by.split_once('=').unwrap();
    let hash = TokenHash::of_presented(TokenKind::Browser, token).unwrap();
    let request = PendingRequest {
        app: Some(Mention {
            id: a.app,
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        }),
        continue_at: "/oauth/authorize".to_owned(),
        data: "{}".to_owned(),
    };
    let visitor = Visitor {
        browser: *hash.as_bytes(),
        also: &[],
        from: None,
        person: None,
    };
    let now = OffsetDateTime::now_utc();
    let kept = all.fixture.store.keep_request(visitor, &request, now);
    let kept = kept.await.unwrap();
    let page = format!("/sign-in?request={kept}");
    let page = all.asks(&browser, &page, None).await.body;
    let link = format!("{}?request={kept}", way(saml.login.id));
    let shown = format!("href=\"{ISSUER}{link}\"");
    assert!(page.contains(&shown), "{page}");
    for (path, asks_again) in [(link.clone(), false), (format!("{link}&another=1"), true)] {
        let page = all.asks(&browser, &path, None).await;
        let (asked, request) = saml.request_in(location(&page));
        assert_eq!(
            request.contains("ForceAuthn=\"true\""),
            asks_again,
            "{request}"
        );
        let to = saml.posted(&saml.says(&asked)).await;
        let came = all.asks(&browser, &to, None).await;
        let on_the_way = format!("{ISSUER}/oauth/authorize?request={kept}");
        assert_eq!(location(&came), on_the_way);
    }
    // Two that speak in another way each are beside each other.
    on(all, all.login.id).await;
    location(&connects(all, &member, "theirs").await);
}

/// Refusal R53: nobody comes in to an organization that has ended, not either whoever is on the way.
#[tokio::test]
async fn nobody_comes_in_by_saml_to_an_organization_that_has_ended() {
    let saml = start().await;
    let all = &saml.all;
    let browser = stranger();
    let (first, second) = (leaves(&saml, &browser).await, leaves(&saml, &browser).await);
    let to = saml.posted(&saml.says(&first)).await;
    let ends = format!(
        "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{}', now())",
        all.fixture.a.organization
    );
    all.fixture.database.run(ends).await;
    is_nobody(&all.asks(&browser, &to, None).await, 400, OVER);
    let late = form(&saml.says(&second).signed(&saml.key));
    assert_eq!(saml.refused(late).await, "over");
    let page = all.asks(&browser, &way(saml.login.id), None).await;
    assert_eq!(page.status, 404, "{}", page.body);
}
