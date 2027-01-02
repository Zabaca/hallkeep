//! Coming in by an outside login that speaks SAML (ticket 45, part e; refusal R68), through the pages and the database
//! that Hallkeep has, with the made-up server of `outside_saml_try`. No page and no address turns such a login on yet,
//! so these do it with SQL. What follows once it is known who came is 44's, and is tried in `outside_coming`.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::{
    Decision, Mention, Method, Organizations, OutsideLoginChange, OutsideLoginId, OutsideLogins,
    PendingRequest, Proven, RequestId, RulesChange, SessionId, Sessions, SignedInBy, TakenBecause,
    TheirCertificate, TheirSamlChange, Visitor, Waiting, decide_access, decide_inside,
};
use hallkeep_keys::{TokenHash, TokenKind};
use hallkeep_store::testing::end_membership;
use time::{Duration, OffsetDateTime};
use tokio::task::JoinSet;

use crate::outside_coming::{
    comes as comes_by_openid, connects, location, noted, on, on_the_way, press, session_of,
    stranger, unknown, way, who,
};
use crate::outside_new::{invited, joins};
use crate::outside_saml_try::{ELSEWHERE, Key, OVER, Saml, Says, form, key, sent_to};
use crate::outside_try::{Browser, ISSUER, Page, leads_nowhere};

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

    // Where somebody else is signed in, they say first whether this one may take their place.
    let admin = all.signed_in(a.admin.session).await;
    let came = comes(&saml, &admin).await;
    assert_eq!(who(all, &came).await, None);
    let (at, page) = unknown(all, &admin, &came).await;
    assert!(
        page.body.contains("You are signed in as admin-a"),
        "{}",
        page.body
    );
    let came = press(all, &admin, &at, &page.body, "instead").await;
    assert_eq!(
        who(all, &came).await,
        Some(a.member.person.as_uuid().to_string())
    );

    // Refusal R69: the log of the organization says by which certificate they came, each time and as they connected it.
    let signed = &saml.key.certificate.fingerprint;
    let signed = hallkeep_core::shown_fingerprint(signed);
    let by = format!(
        "SELECT string_agg(kind, ' ' ORDER BY id) FROM audit_log WHERE organization_id = '{}'
            AND actor_id = '{}' AND details->>'certificate' = '{signed}'",
        a.organization, a.member.membership
    );
    let by = all.fixture.database.value(by).await;
    assert_eq!(
        by,
        "outside_login_connected outside_login_used outside_login_used"
    );

    // They do not belong there any more.
    let ends = end_membership(&all.fixture.store, &all.by, a.member.membership);
    ends.await.unwrap();
    let page = comes(&saml, &stranger()).await;
    is_nobody(&page, 403, "You do not belong to Organization a any more");
}

/// Somebody new who was invited joins by their account by SAML, and from then on comes in by it as who they are.
#[tokio::test]
async fn somebody_invited_joins_by_saml_and_comes_back_as_themselves() {
    let saml = start().await;
    let all = &saml.all;
    let browser = stranger();
    let link = invited(all, "kim@northwind.example", true).await;
    let page = all.asks(&browser, &link, None).await;
    let by = format!("{link}/by/{}", saml.login.id);
    assert!(
        page.body.contains(&format!("{ISSUER}{by}\"")),
        "{}",
        page.body
    );
    let out = all.asks(&browser, &by, None).await;
    let asked = leaves_by(&saml, &browser, location(&out)).await;
    let to = saml.posted(&saml.says(&asked)).await;
    let came = all.asks(&browser, &to, None).await;
    assert_eq!(who(all, &came).await, None);
    let last = all.asks(&browser, location(&came), None).await;
    let last = location(&last).to_owned();
    let page = all.asks(&browser, &last, None).await;
    assert!(
        page.body.contains("value=\"Robin &#60;Vega&#62;\""),
        "{}",
        page.body
    );
    let in_there = joins(all, &browser, &last).await;
    let kim = who(all, &in_there).await;
    let kim = kim.expect("they are signed in");
    let row = "SELECT concat_ws(' ', subject, by_saml) FROM outside_people WHERE person_id =";
    let row = format!("{row} '{kim}'");
    assert_eq!(all.fixture.database.value(row).await, "Robin-0042 t");
    assert_eq!(who(all, &comes(&saml, &stranger()).await).await, Some(kim));
    let by =
        "SELECT string_agg(kind, ' ' ORDER BY id) FROM audit_log WHERE details ? 'certificate'";
    let by = all.fixture.database.value(by).await;
    assert_eq!(by, "outside_login_connected outside_login_used");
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
        "UPDATE outside_logins SET sign_in = 'https://sso.northwind.example/' || gen_random_uuid()",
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

/// Refusal R69: a server goes over to another certificate while people come in by it. That signs nobody out, and from the
/// moment on at which one is taken away nothing counts that it signed, a kept answer neither. When somebody else may
/// have its key, whoever came in by the login is out as well.
#[tokio::test]
async fn a_certificate_changes_while_people_come_in_by_it() {
    let saml = start().await;
    let all = &saml.all;
    let (a, store) = (&all.fixture.a, &all.fixture.store);
    let owner = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{}', '{}')",
        a.organization, a.admin.membership, a.roles.owner
    );
    all.fixture.database.run(owner).await;
    let now = OffsetDateTime::now_utc();
    let owner = decide_inside(store, a.admin.person, a.organization, a.admin.session, now);
    let owner = owner.await.unwrap().unwrap();
    let has = async |keys: &[&Key], taken_because| {
        let is = store.outside_logins(&owner).await.unwrap();
        let is = is.into_iter().find(|one| one.id == saml.login.id).unwrap();
        let there = &is.kind.saml().unwrap().certificates;
        let each = keys.iter().map(|key| {
            let same = |one: &&TheirCertificate| one.fingerprint == key.certificate.fingerprint;
            there.iter().find(same).unwrap_or(&key.certificate).clone()
        });
        let change = OutsideLoginChange {
            saml: TheirSamlChange {
                certificates: Some(each.collect()),
                taken_because,
                ..TheirSamlChange::default()
            },
            ..OutsideLoginChange::default()
        };
        let changed = store.change_outside_login(&owner, saml.login.id, Some(is.version), &change);
        assert!(changed.await.unwrap().on);
    };
    // Somebody who is there by the login alone.
    let member = all.signed_in(a.member.session).await;
    let came = comes(&saml, &member).await;
    let (at, page) = unknown(all, &member, &came).await;
    location(&press(all, &member, &at, &page.body, "connect").await);
    let came = comes(&saml, &stranger()).await;
    let session = session_of(&came).unwrap();
    let is_in = async || {
        let token = session.split_once('=').unwrap().1;
        let hash = TokenHash::of_presented(TokenKind::Session, token).unwrap();
        let person = a.member.person;
        let session = store.session(*hash.as_bytes(), OffsetDateTime::now_utc());
        let Some(session) = session.await.unwrap() else {
            return false;
        };
        let now = OffsetDateTime::now_utc();
        let inside = decide_inside(store, person, a.organization, session.id, now);
        inside.await.unwrap().is_ok()
    };
    assert!(is_in().await);

    let (next, third) = (key(all), key(all));
    let browser = stranger();
    let by = async |key: &Key| {
        let says = saml.says(&leaves(&saml, &browser).await);
        saml.posted_by(&says, key).await
    };
    let lets_in = async |to: String| {
        let page = all.asks(&browser, &to, None).await;
        who(all, &page).await.is_some()
    };
    let is_refused = async |key: &Key| {
        let says = saml.says(&leaves(&saml, &browser).await);
        saml.refused(form(&says.signed(key))).await == "not_signed"
    };
    assert!(is_refused(&next).await);
    has(&[&saml.key, &saml.unused, &next], None).await;
    assert!(is_in().await);
    for key in [&saml.key, &next] {
        assert!(lets_in(by(key).await).await);
    }

    let kept = by(&saml.key).await;
    has(&[&next], Some(TakenBecause::Replaced)).await;
    assert!(!lets_in(kept).await);
    assert!(is_refused(&saml.key).await);
    assert!(is_in().await);
    assert!(lets_in(by(&next).await).await);

    let kept = by(&next).await;
    has(&[&third], Some(TakenBecause::KeyMayBeKnown)).await;
    is_nobody(&all.asks(&browser, &kept, None).await, 400, OVER);
    assert!(is_refused(&next).await);
    assert!(!is_in().await);
    assert!(lets_in(by(&third).await).await);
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
/// with the word that anybody can have written it. The answer itself is used for nothing.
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
    let turned_away = STANDARD.encode(format!(
        r#"<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" InResponseTo="{asked}" ID="_a" Version="2.0"><samlp:Status><samlp:StatusCode Value="urn:oasis:names:tc:SAML:2.0:status:Responder"/></samlp:Status></samlp:Response>"#
    ));
    let set_up_wrong = "Something is set up wrong between Northwind and Organization a";
    let refusals = [
        (honest.signed(&key(all)), "not_signed", set_up_wrong),
        (another.signed(&saml.key), "another_issuer", set_up_wrong),
        (
            turned_away,
            "they_refused",
            "The other server let nobody in.",
        ),
        (
            "bm8gYW5zd2Vy".to_owned(),
            "unreadable",
            "Northwind did not answer as it should",
        ),
    ];
    for (lines, (posted, why, says)) in refusals.into_iter().enumerate() {
        assert_eq!(saml.refused(form(&posted)).await, why);
        let to = saml.refusal(form(&posted)).await;
        // Nobody else reads it, nor makes a line of it.
        if why != "unreadable" {
            for other in [&stranger(), &all.admin().await] {
                let page = all.asks(other, &to, None).await;
                is_nobody(&page, 400, ELSEWHERE);
                assert!(!page.body.contains("Northwind"), "{}", page.body);
            }
        }
        assert_eq!(noted(all, "outside_login_failed").await, lines.to_string());
        let page = all.asks(&browser, &to, None).await;
        is_nobody(&page, 400, says);
        let (written, number) = last(&saml).await;
        assert_eq!(written, format!("saml_{why} true"));
        assert!(page.body.contains(&number), "{number}: {}", page.body);
        // Of one that names no request it is not known where they were going.
        let knows = !page
            .body
            .contains("Begin again in the app that you came from.");
        assert_eq!(knows, why != "unreadable", "{}", page.body);
    }
    // Whoever waits still waits.
    let to = saml.posted(&honest).await;
    location(&all.asks(&browser, &to, None).await);
}

/// Refusal R68: an answer to nothing signs nobody in, whoever sent it. Whoever comes by it is led to where a sign-in
/// begins, at a login that is on alone, and reads no reason that somebody else can have sent them.
#[tokio::test]
async fn whoever_comes_from_their_side_is_asked_to_begin_here() {
    let saml = start().await;
    let all = &saml.all;
    let browser = stranger();
    let on_to = format!("href=\"{ISSUER}{}\"", way(saml.login.id));
    let is_led = async |to: &str| {
        let page = all.asks(&browser, to, None).await;
        is_nobody(&page, 400, STEP);
        for told in [
            &on_to,
            "Go on with Northwind",
            "Organization a signs in only",
        ] {
            assert!(page.body.contains(told), "{told}: {}", page.body);
        }
        assert_eq!(noted(all, "outside_login_failed").await, "0");
    };
    let unasked = |asked: &str| form(&saml.says(asked).signed(&saml.key));
    // Nobody waits there, so it is not read.
    let to = saml.refusal(unasked("_nobody")).await;
    assert!(to.ends_with("/no"), "{to}");
    is_led(&to).await;
    is_led(&format!("{to}?why=not_signed")).await;
    // Somebody else does.
    leaves(&saml, &stranger()).await;
    let waits = saml.waiting().await;
    for asked in ["", "_nobody"] {
        is_led(&saml.refusal(unasked(asked)).await).await;
        let made_up = form(&saml.says(asked).signed(&key(all)));
        is_led(&saml.refusal(made_up).await).await;
    }
    // It is their server's to mend, but nobody here asked it.
    let early = Says {
        issued: OffsetDateTime::now_utc() + Duration::HOUR,
        ..saml.says("_nobody")
    };
    let early = saml.refusal(form(&early.signed(&saml.key))).await;
    assert!(saml.why(&early).starts_with("not_yet"), "{early}");
    is_led(&early).await;
    assert_eq!(saml.waiting().await, waits);

    let off = "UPDATE outside_logins SET disabled_at = now()".to_owned();
    all.fixture.database.run(off).await;
    let page = all.asks(&browser, &to, None).await;
    is_nobody(&page, 400, OVER);
    let nothing = to.replace(
        &saml.login.id.to_string(),
        &OutsideLoginId::new().to_string(),
    );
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
    let shown = format!(
        "href=\"{ISSUER}{link}\"><span>Go on with Northwind<small>At sso.northwind.example, the login of Organization a"
    );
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

/// Refusal R60: an app asks for a new sign-in. The other server is asked for one with `ForceAuthn`, and it counts from when
/// it says that they signed in there, between setting off and coming back. One that signed them in before they set off
/// lets nobody in, since not every server heeds it.
#[tokio::test]
async fn a_new_sign_in_by_saml_is_one_only_from_when_they_signed_in_there() {
    let saml = start().await;
    let all = &saml.all;
    let member = all.signed_in(all.fixture.a.member.session).await;
    let came = comes(&saml, &member).await;
    let (at, page) = unknown(all, &member, &came).await;
    location(&press(all, &member, &at, &page.body, "connect").await);
    let database = &all.fixture.database;
    let forget = "DELETE FROM session_proofs WHERE method = 'outside_login'";
    let pause = async |ms| tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
    let seconds = |at: OffsetDateTime| at.unix_timestamp_nanos() as f64 / 1e9;
    let kept = "SELECT coalesce(string_agg(concat_ws(' ', is_anew, extract(epoch FROM proven_at)), ';'), 'none')
        FROM session_proofs WHERE method = 'outside_login'";
    let page = |request: &str| format!("/sign-in?request={request}&again=1");
    let asks = async |browser: &Browser| {
        let request = on_the_way(all, browser).await;
        let link = format!("{}?request={request}&again=1", way(saml.login.id));
        let off = all.asks(browser, &link, None).await;
        let (asked, to_them) = saml.request_in(location(&off));
        assert!(to_them.contains("ForceAuthn=\"true\""), "{to_them}");
        (request, asked)
    };

    // Their clock is right, 40 s behind and 40 s ahead.
    for off in [0, -40, 40] {
        database.run(forget).await;
        let browser = stranger();
        let (first, asked) = asks(&browser).await;
        let asked_at = first.parse::<RequestId>().unwrap().made_at();
        pause(1100).await;
        let there = OffsetDateTime::now_utc().replace_nanosecond(0).unwrap();
        let says = Says {
            signed_in: Some(there + Duration::seconds(off)),
            ..saml.says(&asked)
        };
        let to = saml.posted(&says).await;
        pause(50).await;
        let second = on_the_way(all, &browser).await;
        pause(50).await;
        let came = all.asks(&browser, &to, None).await;
        let back = OffsetDateTime::now_utc();

        let proof = database.value(kept).await;
        let (is_anew, at) = proof.split_once(' ').unwrap();
        let at: f64 = at.parse().unwrap();
        assert_eq!(is_anew, "t", "{off}");
        assert!(
            at >= seconds(asked_at) && at <= seconds(back),
            "{off}: {at}"
        );
        if off == 0 {
            assert_eq!(at, seconds(there));
        }
        let browser = Browser {
            session: session_of(&came),
            ..browser
        };
        for (request, is_done) in [(&first, true), (&second, off > 0)] {
            let page = all.asks(&browser, &page(request), None).await.body;
            assert_eq!(
                !page.contains(&way(saml.login.id)),
                is_done,
                "{off}: {page}"
            );
        }
    }

    // It signed them in before they set off, whoever the account is.
    database.run(forget).await;
    for (off, name) in [
        (-75, "Robin-0042"),
        (-3600, "Robin-0042"),
        (-75, "Kim-0007"),
    ] {
        let browser = stranger();
        let (_, asked) = asks(&browser).await;
        let honest = saml.says(&asked);
        let says = Says {
            signed_in: Some(OffsetDateTime::now_utc() + Duration::seconds(off)),
            name: honest.name.replace("Robin-0042", name),
            ..honest
        };
        let to = saml.posted(&says).await;
        let came = all.asks(&browser, &to, None).await;
        assert!(
            came.body.contains("did not sign you in anew"),
            "{off} {name}: {}",
            came.body
        );
        assert_eq!(session_of(&came), None, "{off} {name}");
        assert_eq!(database.value(kept).await, "none", "{off} {name}");
    }

    // Where nobody asks for a new one, such an answer signs in as it ever did, and is no new sign-in.
    let browser = stranger();
    let asked = leaves(&saml, &browser).await;
    let says = Says {
        signed_in: Some(OffsetDateTime::now_utc() - Duration::hours(1)),
        ..saml.says(&asked)
    };
    let before = OffsetDateTime::now_utc();
    let to = saml.posted(&says).await;
    let came = all.asks(&browser, &to, None).await;
    assert_ne!(session_of(&came), None, "{}", came.body);
    let proof = database.value(kept).await;
    let (is_anew, at) = proof.split_once(' ').unwrap();
    assert_eq!(is_anew, "f");
    assert!(at.parse::<f64>().unwrap() >= seconds(before), "{at}");
}

/// Refusals R19 and R60: a login that speaks SAML is one of the organization's own like any other. An owner who came by it
/// a moment ago has everybody come through it, and from then on it opens what a passkey does not.
#[tokio::test]
async fn everybody_can_be_made_to_come_through_a_login_by_saml() {
    let saml = start().await;
    let all = &saml.all;
    let (store, a) = (&all.fixture.store, &all.fixture.a);
    let database = &all.fixture.database;
    let owner = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{0}', '{1}', '{2}');
        UPDATE organizations SET rules = '{{\"methods\": [\"passkey\", \"outside_login\"], \"second_step\": false}}'
            WHERE id = '{0}'",
        a.organization, a.admin.membership, a.roles.owner
    );
    database.run(owner).await;
    let admin = all.signed_in(a.admin.session).await;
    let came = comes(&saml, &admin).await;
    let (at, page) = unknown(all, &admin, &came).await;
    location(&press(all, &admin, &at, &page.body, "connect").await);

    let person = a.admin.person;
    let now = OffsetDateTime::now_utc;
    let inside = async |session| {
        let by = decide_inside(store, person, a.organization, session, now()).await;
        by.unwrap().unwrap()
    };
    let alone = RulesChange {
        methods: Some([Method::OutsideLogin].into()),
        owners_with_passkey: Some([a.admin.membership].into()),
        ..RulesChange::default()
    };
    let passkey = SignedInBy::Passkey;
    let begun = store.start_session(person, passkey, [91; 32], now()).await;
    let by = inside(begun.unwrap().unwrap()).await;
    let refused = store.change_rules(&by, None, &alone, now()).await;
    let refused = format!("{:?}", refused.unwrap_err());
    assert!(refused.contains("ComeByItFirst"), "{refused}");

    let came = comes(&saml, &stranger()).await;
    let is = person.as_uuid().to_string();
    assert_eq!(who(all, &came).await, Some(is));
    let by_saml = "SELECT s.id FROM sessions s JOIN session_proofs p ON p.session_id = s.id
        WHERE p.method = 'outside_login' ORDER BY s.created_at DESC LIMIT 1";
    let session = SessionId::from_uuid(database.value(by_saml).await.parse().unwrap());
    let more = Proven::SignIn(passkey);
    let both = store.step_up(person, session, more, [92; 32], now()).await;
    let by = inside(both.unwrap().unwrap()).await;
    let is = store.change_rules(&by, None, &alone, now()).await;
    assert!(is.unwrap().rules.take_only_outside());

    let member = a.member.person;
    let begun = store.start_session(member, passkey, [93; 32], now()).await;
    let opens = async |person, session| {
        let through = Some(a.organization);
        let opens = decide_access(store, person, a.app, through, session, now()).await;
        matches!(opens.unwrap(), Decision::Granted(_))
    };
    assert!(!opens(member, begun.unwrap().unwrap()).await);
    let came = comes(&saml, &stranger()).await;
    assert!(session_of(&came).is_some());
    let session = SessionId::from_uuid(database.value(by_saml).await.parse().unwrap());
    assert!(opens(person, session).await);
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

/// During an update a newer version adds a column while this one runs, and what a connection has prepared then has to
/// fit still. Else whoever comes back by an outside login, of either way, reads that Hallkeep failed.
#[tokio::test]
async fn whoever_comes_back_while_a_column_is_added_is_not_turned_away() {
    let saml = start().await;
    let all = &saml.all;
    on(all, all.login.id).await;
    let browser = stranger();
    let comes = async || {
        let by_openid = comes_by_openid(all, &browser, "one", "robin@example.com").await;
        let by_saml = comes(&saml, &browser).await;
        // Why an answer was refused is read of what was begun as well.
        let asked = leaves(&saml, &browser).await;
        let to = saml
            .refusal(form(&saml.says(&asked).signed(&key(all))))
            .await;
        let told = all.asks(&browser, &to, None).await;
        assert!(told.status >= 500 || told.body.contains("is set up wrong"));
        [by_openid, by_saml, told].map(|page| page.status)
    };
    let mut before = comes().await;
    // Until each connection of the pool has prepared them.
    for _ in 0..5 {
        before = comes().await;
    }
    assert!(before.iter().all(|status| *status < 500), "{before:?}");
    let later = "ALTER TABLE outside_begun ADD COLUMN later text";
    all.fixture.database.run(later.to_owned()).await;
    for _ in 0..6 {
        assert_eq!(comes().await, before);
    }
}

/// Many answers are read at once. Whoever has no turn is told so with a way on, and where they were going only in the
/// browser that set off.
#[test]
fn an_answer_that_had_no_turn_has_a_way_on() {
    // One thread reads answers, and it is held up.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let saml = Arc::new(start().await);
        let all = &saml.all;
        let (id, admin) = (saml.login.id, all.admin().await);
        let on_the_way = format!("?request={}", RequestId::new());
        let to = format!("{}{on_the_way}&another=1", way(id));
        let (first, second, third) = (stranger(), stranger(), stranger());
        let asked = leaves_by(&saml, &first, &to).await;
        let kept = saml.posted(&saml.says(&asked)).await;
        let asked = leaves_by(&saml, &second, &to).await;
        let posts = form(&saml.says(&asked).signed(&saml.key));
        let tried = saml.goes(&admin).await;
        let tried = saml.posted(&saml.says(&tried)).await;
        let tries = saml.goes(&admin).await;
        let tries = form(&saml.says(&tries).signed(&saml.key));
        let asked = leaves(&saml, &third).await;

        let (lets_go, held) = std::sync::mpsc::channel::<()>();
        tokio::task::spawn_blocking(move || held.recv());
        // Two come at once, and the one that is told something had no turn. So the other has it.
        let mut both = JoinSet::new();
        for _ in 0..2 {
            let (saml, answer) = (saml.clone(), form(&saml.says(&asked).signed(&saml.key)));
            both.spawn(async move { sent_to(&saml.posts(answer).await) });
        }
        let without = both.join_next().await.unwrap().unwrap();
        assert!(without.contains("/no?why="), "{without}");
        let unasked = form("PHNhbWxwOlJlc3BvbnNlLz4=");
        let (back, back_tried, posted, posted_tried, of_none) = tokio::join!(
            all.asks(&first, &kept, None),
            all.asks(&admin, &tried, None),
            saml.posts(posts),
            saml.posts(tries),
            saml.posts(unasked),
        );
        lets_go.send(()).unwrap();
        let with = both.join_next().await.unwrap().unwrap();
        assert!(with.starts_with("/outside/answer/"), "{with}");

        let (posted, posted_tried) = (sent_to(&posted), sent_to(&posted_tried));
        let told = all.asks(&second, &posted, None).await;
        for page in [&back, &told] {
            is_nobody(
                page,
                503,
                "Many are signing in through other servers just now",
            );
            for way_on in [
                format!("{ISSUER}{}\">Try again", to.replace('&', "&#38;")),
                format!("{ISSUER}/sign-in{on_the_way}\">Sign in another way"),
            ] {
                assert!(page.body.contains(&way_on), "{way_on}: {}", page.body);
            }
            leads_nowhere(page);
        }
        let told = all.asks(&admin, &posted_tried, None).await;
        for page in [&back_tried, &told] {
            is_nobody(
                page,
                503,
                "Many are signing in through other servers just now",
            );
            let again = format!("{ISSUER}{}\">Try again", saml.page());
            assert!(page.body.contains(&again), "{again}: {}", page.body);
            assert!(!page.body.contains("another way"), "{}", page.body);
        }
        for (browser, at) in [
            (&first, &posted),
            (&admin, &posted),
            (&first, &posted_tried),
        ] {
            let page = all.asks(browser, at, None).await;
            is_nobody(&page, 400, ELSEWHERE);
            assert!(!page.body.contains("request="), "{}", page.body);
        }
        // One that names no request is told to begin here.
        let page = all.asks(&stranger(), &sent_to(&of_none), None).await;
        is_nobody(
            &page,
            503,
            "Many are signing in through other servers just now",
        );
        let again = format!("{ISSUER}{}\">Try again", way(id));
        assert!(page.body.contains(&again), "{}", page.body);
    });
}
