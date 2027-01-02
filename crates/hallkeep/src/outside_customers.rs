//! The customers of an app who come by the login of whoever makes it (ticket 44, part 6; refusals R51 and R60),
//! through the pages and the database that Hallkeep has, with the made-up server of `outside_try` in Google's place.

use hallkeep_core::{CustomerLogins, KnownServer, Ref, ToCustomers};

use crate::outside_coming::{
    ADDRESS, field, leaves_by, location, on, on_the_way, press, session_of, stranger, unknown, way,
    who,
};
use crate::outside_new::digits;
use crate::outside_try::{All, Browser, Does, GOOGLE, ISSUER, Page, add, leads_nowhere};

/// Organization B is a customer of A's app, which people can sign up to, and takes A's login at Google.
async fn start() -> All {
    let mut all = All::start_where(true).await;
    *all.theirs.is_called.lock().unwrap() = GOOGLE;
    all.login = add(&all.fixture, &all.ring, &all.by, GOOGLE).await;
    on(&all, all.login.id).await;
    let (a, b) = (&all.fixture.a, &all.fixture.b);
    all.fixture
        .open_app(a.app, a.organization, b.organization)
        .await;
    all.fixture
        .database
        .run(format!(
            "SET session_replication_role = replica;
            DELETE FROM customer_logins;
            UPDATE app_organizations SET made_for_app = true, owner_title = 'Organization a',
                served_name = 'org-b', served_title = 'Organization b'
                WHERE app_id = '{0}' AND served_organization_id = '{1}';
            INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), organization_id, '{0}', id FROM memberships WHERE organization_id = '{1}';
            DELETE FROM sign_ups;
            INSERT INTO sign_ups (organization_id, app_id, into_organization_id, on_since) VALUES ('{2}', '{0}', '{1}', now())",
            a.app, b.organization, a.organization
        ))
        .await;
    rules(&all, r#""passkey", "email_code", "outside_login_of_app""#).await;
    let app = Ref::Id(a.app);
    let open = ToCustomers::Open(&[KnownServer::Google]);
    let opened = all
        .fixture
        .store
        .open_to_customers(&all.by, all.login.id, &app, open);
    opened.await.unwrap();
    all
}

/// Which ways in the customer takes.
async fn rules(all: &All, methods: &str) {
    let rules = format!(
        "UPDATE organizations SET rules = '{{\"methods\": [{methods}], \"second_step\": false}}' WHERE id = '{}'",
        all.fixture.b.organization
    );
    all.fixture.database.run(rules).await;
}

/// Sets off on the way to the app, by the button of its sign-in page, and comes back as this account. `more` is what
/// the app asked for beside it.
async fn comes(all: &All, browser: &Browser, subject: &str, more: &str) -> (String, Page) {
    let request = on_the_way(all, browser).await;
    all.theirs.is(subject, ADDRESS);
    let to = format!("{}?request={request}{more}", way(all.login.id));
    let query = leaves_by(all, browser, &to).await;
    (request, all.returns(browser, &query).await)
}

fn b(all: &All) -> String {
    all.fixture.b.member.person.as_uuid().to_string()
}

/// Connects the account to somebody of the customer.
async fn connect(all: &All, subject: &str) -> Page {
    let member = all.signed_in(all.fixture.b.member.session).await;
    let (_, came) = comes(all, &member, subject, "").await;
    let (at, page) = unknown(all, &member, &came).await;
    press(all, &member, &at, &page.body, "connect").await
}

/// Refusal R60: an account signs in whoever connected it, at the customer that takes it, and the pages name the server
/// and the customer. What the login and its organization are called there is on none of them.
#[tokio::test]
async fn a_customers_account_signs_them_in_at_the_customer() {
    let all = start().await;
    let member = all.signed_in(all.fixture.b.member.session).await;
    let request = on_the_way(&all, &stranger()).await;
    let to = format!("/sign-in?request={request}");
    let page = all.asks(&stranger(), &to, None).await;
    // Nobody else's request says anything.
    assert!(!page.body.contains("/outside/go/"));
    let request = on_the_way(&all, &member).await;
    let through = format!("&through={}&only=1", all.fixture.b.organization);
    for more in ["", through.as_str()] {
        let to = format!("/sign-in?request={request}{more}");
        let page = all.asks(&member, &to, None).await.body;
        let button = "<span>Go on with Google<small>Your own Google account</small></span>";
        assert_eq!(page.matches(button).count(), 1, "{more}: {page}");
        assert!(!page.contains("Go on with Ours"), "{page}");
    }

    let (_, came) = comes(&all, &member, "0042", "").await;
    let (at, page) = unknown(&all, &member, &came).await;
    for told in [
        "Connect this Google account to",
        "at Organization b",
        ADDRESS,
    ] {
        assert!(page.body.contains(told), "{told}: {}", page.body);
    }
    assert!(!page.body.contains("Organization a"), "{}", page.body);
    let done = press(&all, &member, &at, &page.body, "connect").await;
    assert_eq!(done.status, 200, "{}", done.body);

    let (request, came) = comes(&all, &stranger(), "0042", "").await;
    assert_eq!(
        location(&came),
        format!("{ISSUER}/oauth/authorize?request={request}")
    );
    assert_eq!(who(&all, &came).await, Some(b(&all)));
    // Not on the way to the app it says nothing, and neither does another account with the same address.
    all.theirs.is("0042", ADDRESS);
    let browser = stranger();
    let query = leaves_by(&all, &browser, &way(all.login.id)).await;
    leads_nowhere(&all.returns(&browser, &query).await);
    let browser = stranger();
    let (_, came) = comes(&all, &browser, "0043", "").await;
    let (_, page) = unknown(&all, &browser, &came).await;
    let heading = "<h1>Wiki does not know this Google account yet</h1>";
    assert!(page.body.contains(heading), "{}", page.body);
    assert!(!page.body.contains("Organization"), "{}", page.body);
}

/// Refusal R60: somebody else is signed in, and says yes. Whoever has the account goes on to the app that they were
/// on the way to, at the customer.
#[tokio::test]
async fn whoever_takes_the_place_of_another_goes_on_to_the_app() {
    let all = start().await;
    assert_eq!(connect(&all, "0042").await.status, 200);
    let admin = all.signed_in(all.fixture.b.admin.session).await;
    let (request, came) = comes(&all, &admin, "0042", "").await;
    let (at, page) = unknown(&all, &admin, &came).await;
    let done = press(&all, &admin, &at, &page.body, "instead").await;
    assert_eq!(done.status, 200, "{}", done.body);
    let on = format!("content=\"0;url={ISSUER}/oauth/authorize?request={request}\"");
    assert!(done.body.contains(&on), "{}", done.body);
    assert_eq!(who(&all, &done).await, Some(b(&all)));
}

/// Refusal R60: where somebody else is signed in there is a question first, and a yes to it leads on to the app, in
/// through the customer. Somebody whom it does not sign in signs nobody out.
#[tokio::test]
async fn a_customers_account_goes_on_to_the_app_after_the_question() {
    let all = start().await;
    assert_eq!(connect(&all, "0042").await.status, 200);
    let admin = &all.fixture.a.admin;
    let browser = all.signed_in(admin.session).await;
    let ended = format!(
        "SELECT revoked_at IS NOT NULL FROM sessions WHERE id = '{}'",
        admin.session.as_uuid()
    );
    let (_, came) = comes(&all, &browser, "0042", "").await;
    let (at, page) = unknown(&all, &browser, &came).await;
    for told in [
        "You are signed in as admin-a",
        "Google knows the account above",
        "If you go on and it signs you in, admin-a is signed out here.",
    ] {
        assert!(page.body.contains(told), "{told}: {}", page.body);
    }
    rules(&all, r#""passkey""#).await;
    let none = press(&all, &browser, &at, &page.body, "instead").await;
    assert_eq!(session_of(&none), None, "{}", none.body);
    assert_eq!(all.fixture.database.value(ended.clone()).await, "false");

    rules(&all, r#""passkey", "outside_login_of_app""#).await;
    let (request, came) = comes(&all, &browser, "0042", "").await;
    let (at, page) = unknown(&all, &browser, &came).await;
    let done = press(&all, &browser, &at, &page.body, "instead").await;
    let on = format!("href=\"{ISSUER}/oauth/authorize?request={request}\">Go on to Wiki");
    assert!(done.body.contains(&on), "{}", done.body);
    assert_eq!(who(&all, &done).await, Some(b(&all)));
    assert_eq!(all.fixture.database.value(ended).await, "true");
}

/// Refusal R60: an app asks for a new sign-in, and Google never says when somebody signed in there. So its button is
/// not offered for that, the page says why, and whoever goes there by the address comes back with nothing.
#[tokio::test]
async fn a_customers_account_is_no_new_sign_in() {
    let all = start().await;
    assert_eq!(connect(&all, "0042").await.status, 200);
    all.theirs.now(Does::SignsInAnew);
    let member = all.signed_in(all.fixture.b.member.session).await;
    let request = on_the_way(&all, &member).await;
    let page = format!("/sign-in?request={request}&again=1");
    let page = all.asks(&member, &page, None).await.body;
    assert!(!page.contains("/outside/go/"), "{page}");
    let says = "Google does not say when you signed in there, so it does not count for a new sign-in. Sign in by something of your own.";
    assert_eq!(page.matches(says).count(), 1, "{page}");

    let browser = stranger();
    let request = on_the_way(&all, &browser).await;
    let to = format!("{}?request={request}&again=1", way(all.login.id));
    let page = all.asks(&browser, &to, None).await;
    assert_eq!(page.status, 400, "{}", page.body);
    let says = "Google does not say when you signed in";
    assert!(page.body.contains(says), "{}", page.body);
    assert!(session_of(&page).is_none());
    // Without that question it signs them in, and is new to nobody, whatever that server says.
    let (_, came) = comes(&all, &browser, "0042", "").await;
    assert_eq!(who(&all, &came).await, Some(b(&all)));
    let is_anew = "SELECT bool_or(is_anew)::text FROM session_proofs WHERE taken_from IS NOT NULL";
    assert_eq!(all.fixture.database.value(is_anew).await, "false");
}

/// Refusal R60: the customer's own rules say whether it takes the login. One that does not is not opened by it, to
/// whoever is known there either, and they read what to do.
#[tokio::test]
async fn a_customer_that_does_not_take_it_is_not_opened_by_it() {
    let all = start().await;
    assert_eq!(connect(&all, "0042").await.status, 200);
    let elsewhere = format!("&through={}&only=1", hallkeep_core::OrganizationId::new());
    let refused = async |more: &str| {
        let (_, came) = comes(&all, &stranger(), "0042", more).await;
        assert_eq!(came.status, 403, "{}", came.body);
        assert!(session_of(&came).is_none());
        let told = "<h1>Google does not sign you in there</h1>";
        assert!(came.body.contains(told), "{}", came.body);
        assert!(!came.body.contains("Organization"), "{}", came.body);
    };
    refused(&elsewhere).await;
    // A login of the customer's own is another one.
    rules(&all, r#""passkey", "outside_login""#).await;
    refused("").await;
    let member = all.signed_in(all.fixture.b.admin.session).await;
    let (_, came) = comes(&all, &member, "0044", "").await;
    let (_, page) = unknown(&all, &member, &came).await;
    assert!(
        page.body.contains("lets its people in by Google"),
        "{}",
        page.body
    );
    assert!(!page.body.contains("/connect\""), "{}", page.body);
}

/// Types the digits that went to this address, and gives where that leads.
async fn shows(all: &All, browser: &Browser, at: &str, address: &str) -> (String, Page) {
    let page = all.asks(browser, at.trim_start_matches(ISSUER), None).await;
    assert_eq!(page.status, 200, "{}", page.body);
    let along = |page: &Page| {
        let [form, request, account] =
            ["form", "request", "account"].map(|name| field(&page.body, name));
        format!("form={form}&request={request}&account={account}")
    };
    let form = format!("{}&address={address}", along(&page));
    let sent = all.asks(browser, "/sign-up", Some(form)).await;
    let to = location(&sent).trim_start_matches(ISSUER).to_owned();
    let code = to.split(['/', '?']).nth(2).unwrap().to_owned();
    let page = all.asks(browser, &to, None).await;
    let form = format!("{}&code={}", along(&page), digits(all, &code).await);
    let typed = all
        .asks(browser, &format!("/sign-up/{code}"), Some(form))
        .await;
    (
        location(&typed).trim_start_matches(ISSUER).to_owned(),
        typed,
    )
}

/// Where "I am new here" leads.
async fn new(all: &All, browser: &Browser, subject: &str) -> String {
    let (_, came) = comes(all, browser, subject, "").await;
    let (_, page) = unknown(all, browser, &came).await;
    let (before, _) = page
        .body
        .split_once("\">I am new here</a>")
        .expect("a link");
    let to = before.rsplit('"').next().unwrap();
    to.replace("&#38;", "&").replace("&amp;", "&")
}

/// Refusals R57 and R60: somebody new signs up to the app with an address that they show, and the account that they
/// came with signs them in from then on. It goes along in their browser alone.
#[tokio::test]
async fn somebody_new_signs_up_and_brings_the_account() {
    let all = start().await;
    let browser = stranger();
    let at = new(&all, &browser, "0042").await;
    assert!(
        at.starts_with(&format!("{ISSUER}/sign-up?request=")),
        "{at}"
    );
    let path = at.trim_start_matches(ISSUER);
    let page = all.asks(&browser, path, None).await;
    for told in [&format!("value=\"{ADDRESS}\""), "Your Google account"] {
        assert!(page.body.contains(told), "{told}: {}", page.body);
    }
    // In another browser, and the account of another browser with a request of one's own.
    let other = stranger();
    let account = at.split("account=").nth(1).unwrap();
    let request = on_the_way(&all, &other).await;
    let to = format!("/sign-up?request={request}&account={account}");
    let page = all.asks(&other, &to, None).await;
    assert_eq!(page.status, 404, "{}", page.body);

    // Nor one that came on another way than to an app.
    let astray = stranger();
    all.theirs.is("0043", ADDRESS);
    let query = leaves_by(&all, &astray, &way(all.login.id)).await;
    let (path, _) = unknown(&all, &astray, &all.returns(&astray, &query).await).await;
    let account = path.rsplit('/').next().unwrap();
    let request = on_the_way(&all, &astray).await;
    let to = format!("/sign-up?request={request}&account={account}");
    let page = all.asks(&astray, &to, None).await;
    assert_eq!(page.status, 404, "{}", page.body);

    let (to, _) = shows(&all, &browser, &at, "kim@northwind.example").await;
    assert!(to.contains("/name?"), "{to}");
    let page = all.asks(&browser, &to, None).await;
    assert!(page.body.contains("your Google account"), "{}", page.body);
    let [form, request, account] =
        ["form", "request", "account"].map(|name| field(&page.body, name));
    let form = format!("form={form}&request={request}&account={account}&name=Kim+Lind");
    let path = to.split('?').next().unwrap();
    let done = all.asks(&browser, path, Some(form)).await;
    let kim = who(&all, &done).await.expect("a session");
    let place = format!("SELECT organization_id FROM memberships WHERE person_id = '{kim}'");
    let place = all.fixture.database.value(place).await;
    assert_eq!(place, all.fixture.b.organization.to_string());
    let (_, came) = comes(&all, &stranger(), "0042", "").await;
    assert_eq!(who(&all, &came).await, Some(kim));
}

/// Refusals R57 and R60: the organization that somebody new makes for themselves takes the login from its first moment,
/// so the account goes in with its owner. An app that has each make their own says no less of it.
#[tokio::test]
async fn somebody_new_brings_the_account_into_an_organization_of_their_own() {
    let all = start().await;
    let own = "UPDATE sign_ups SET own = true, waits = false";
    all.fixture.database.run(own).await;
    let browser = stranger();
    let at = new(&all, &browser, "0042").await;
    let (to, _) = shows(&all, &browser, &at, "kim@northwind.example").await;
    let page = all.asks(&browser, &to, None).await;
    assert!(page.body.contains("your Google account"), "{}", page.body);
    let [form, request, account, into] =
        ["form", "request", "account", "into"].map(|name| field(&page.body, name));
    let form = format!(
        "form={form}&request={request}&account={account}&into={into}&name=Kim+Lind&organization=Lind"
    );
    let done = all.asks(&browser, to.split('?').next().unwrap(), Some(form));
    let done = done.await;
    let kim = who(&all, &done).await.expect("a session");
    let is = format!(
        "SELECT o.title::text || ' ' || (t.organization_id = o.id) FROM memberships m
        JOIN organizations o ON o.id = m.organization_id
        JOIN taken_accounts t ON t.person_id = m.person_id WHERE m.person_id = '{kim}'"
    );
    assert_eq!(all.fixture.database.value(is).await, "Lind true");
    let (_, came) = comes(&all, &stranger(), "0042", "").await;
    assert_eq!(who(&all, &came).await, Some(kim));
}

/// Refusal R60: an account that somebody took off is nobody else's to connect, and they read what would help.
#[tokio::test]
async fn an_account_stays_with_whoever_connected_it_first() {
    let all = start().await;
    assert_eq!(connect(&all, "0042").await.status, 200);
    let off = "UPDATE taken_accounts SET is_off = true";
    all.fixture.database.run(off).await;
    let admin = all.signed_in(all.fixture.b.admin.session).await;
    let (_, came) = comes(&all, &admin, "0042", "").await;
    let (at, page) = unknown(&all, &admin, &came).await;
    let done = press(&all, &admin, &at, &page.body, "connect").await;
    assert_eq!(done.status, 409, "{}", done.body);
    // No admin can help, so none is named.
    let told = "also after they took it off. If that was you, sign in as you did then.";
    assert!(done.body.contains(told), "{}", done.body);
    let theirs = "SELECT count(*) FROM taken_accounts WHERE NOT is_off";
    assert_eq!(all.fixture.database.value(theirs).await, "0");
}

/// Refusal R60: whoever says that they are new, and shows an address that somebody signs in with, is asked whether the
/// account is theirs, as everybody who is known. Nothing is connected before their yes.
#[tokio::test]
async fn whoever_turns_out_to_be_known_is_asked_first() {
    let all = start().await;
    let browser = stranger();
    let at = new(&all, &browser, "0042").await;
    let (to, typed) = shows(&all, &browser, &at, "member-b@example.com").await;
    assert!(to.contains("/outside/account/"), "{to}");
    let none = "SELECT count(*) FROM taken_accounts WHERE NOT is_off";
    assert_eq!(all.fixture.database.value(none).await, "0");
    let browser = Browser {
        session: session_of(&typed),
        ..browser
    };
    let page = all.asks(&browser, &to, None).await;
    assert!(page.body.contains("at Organization b"), "{}", page.body);
    let at = to.split('?').next().unwrap();
    let done = press(&all, &browser, at, &page.body, "connect").await;
    assert_eq!(done.status, 200, "{}", done.body);
    let (_, came) = comes(&all, &stranger(), "0042", "").await;
    assert_eq!(who(&all, &came).await, Some(b(&all)));
}

/// Refusal R60: what somebody pressed was to connect it at the customer that the page named. When that customer does not
/// count any more, it is connected nowhere: not at the maker, where they belong as well.
#[tokio::test]
async fn an_account_is_connected_where_the_page_said_or_nowhere() {
    for (how, what) in [
        (
            "the customer takes it no more",
            r#"UPDATE organizations SET rules = '{"methods": ["passkey"]}' WHERE id = 'ID'"#,
        ),
        ("it was closed", "DELETE FROM customer_logins"),
        (
            "they were ended there",
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = now() WHERE organization_id = 'ID'",
        ),
    ] {
        let all = start().await;
        let customer = all.fixture.b.organization;
        let browser = all.signed_in(all.fixture.shared_session).await;
        let named = format!("&through={customer}&only=1");
        let (_, came) = comes(&all, &browser, "0042", &named).await;
        let (at, page) = unknown(&all, &browser, &came).await;
        assert!(page.body.contains("at Organization b"), "{}", page.body);
        let what = what.replace("ID", &customer.to_string());
        all.fixture.database.run(what).await;
        let done = press(&all, &browser, &at, &page.body, "connect").await;
        assert_eq!(location(&done), at, "{how}");
        let anywhere = "SELECT (SELECT count(*) FROM outside_people WHERE subject = '0042')
            + (SELECT count(*) FROM taken_accounts WHERE subject = '0042')";
        assert_eq!(all.fixture.database.value(anywhere).await, "0", "{how}");
    }
}

/// Refusal R60: what an account says at the maker says nothing at a customer that the app names, and the other way
/// round. Whoever was ended at the one comes in at the other, and there alone.
#[tokio::test]
async fn an_account_says_nothing_at_the_maker_of_a_customer_and_the_other_way_round() {
    let all = start().await;
    let (maker, customer) = (all.fixture.a.organization, all.fixture.b.organization);
    let shared = all.fixture.shared.as_uuid().to_string();
    let named = format!("&through={customer}&only=1");
    let ends = async |at: hallkeep_core::OrganizationId| {
        let sql = format!(
            "SET session_replication_role = replica; UPDATE memberships SET ended_at = now()
            WHERE person_id = '{shared}' AND organization_id = '{at}'"
        );
        all.fixture.database.run(sql).await;
    };
    for (more, place) in [("", "at Organization a"), (&named, "at Organization b")] {
        // Connected at the maker it is still not known at the customer.
        let browser = all.signed_in(all.fixture.shared_session).await;
        let (_, came) = comes(&all, &browser, "0042", more).await;
        let (at, page) = unknown(&all, &browser, &came).await;
        assert!(page.body.contains(place), "{}", page.body);
        let done = press(&all, &browser, &at, &page.body, "connect").await;
        assert_eq!(done.status, 200, "{}", done.body);
        let (_, came) = comes(&all, &stranger(), "0042", more).await;
        assert_eq!(who(&all, &came).await, Some(shared.clone()));
    }
    ends(maker).await;
    let (_, came) = comes(&all, &stranger(), "0042", &named).await;
    assert_eq!(who(&all, &came).await, Some(shared.clone()));
    ends(customer).await;
    let (_, came) = comes(&all, &stranger(), "0042", &named).await;
    assert_eq!(came.status, 403, "{}", came.body);
    let why = "or you do not belong to it any more";
    assert!(came.body.contains(why), "{}", came.body);
    assert!(session_of(&came).is_none());
}
