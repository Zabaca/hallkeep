//! Coming in by an outside login (ticket 44, part 2a; refusal R60), through the pages and the database that Hallkeep
//! has, with the made-up server of `outside_try`. Most turn it on with SQL, since who may do so is a test of its own.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::{
    Acting, CameFrom, Failure, Invitations, Mention, NewInvitation, NewLink, NobodyCame,
    OrganizationId, Organizations, OutsideLogin, OutsideLoginChange, OutsideLoginFailure,
    OutsideLoginId, OutsideLogins, OutsidePeople, PendingRequest, RequestId, Role, SessionId,
    Sessions, SignedInBy, Visitor, Waiting,
};
use hallkeep_keys::{RandomToken, Sealed, TokenHash, TokenKind, outside_begun_place};
use hallkeep_store::testing::begun;
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::outside_try::{All, Browser, Does, ISSUER, Page, THEIRS, add, cookie, leads_nowhere};

/// Everybody here has this address there, whoever they are.
pub const ADDRESS: &str = "robin@northwind.example";

/// Turns it on for whoever may only be let in by it or by a passkey.
pub async fn on(all: &All, login: OutsideLoginId) {
    let of = all.fixture.a.organization;
    let on = format!(
        "UPDATE outside_logins SET disabled_at = NULL WHERE id = '{login}';
        UPDATE organizations SET rules = '{{\"methods\": [\"passkey\", \"outside_login\"]}}' WHERE id = '{of}'"
    );
    all.fixture.database.run(on).await;
}

pub async fn start() -> All {
    let all = All::start().await;
    on(&all, all.login.id).await;
    all
}

pub fn stranger() -> Browser {
    Browser {
        known_by: cookie(TokenKind::Browser).0,
        session: None,
    }
}

pub fn way(login: OutsideLoginId) -> String {
    format!("/outside/go/{login}")
}

pub fn location(page: &Page) -> &str {
    assert_eq!(page.status, 303, "{}", page.body);
    page.headers["location"].to_str().unwrap()
}

/// Leaves by the link on the sign-in page, and gives what the other server sends them back with.
pub async fn leaves(all: &All, browser: &Browser) -> String {
    leaves_by(all, browser, &way(all.login.id)).await
}

pub async fn leaves_by(all: &All, browser: &Browser, path: &str) -> String {
    let page = all.asks(browser, path, None).await;
    all.there(location(&page))
}

/// Goes there and comes back as this account.
pub async fn comes(all: &All, browser: &Browser, subject: &str, address: &str) -> Page {
    all.theirs.is(subject, address);
    let query = leaves(all, browser).await;
    all.returns(browser, &query).await
}

/// The cookie of the session that a page gave.
pub fn session_of(page: &Page) -> Option<String> {
    let name = cookie(TokenKind::Session).0;
    let name = name.split_once('=').unwrap().0;
    let set = page.headers.get_all("set-cookie").iter();
    let mut set = set.filter_map(|set| set.to_str().unwrap().split(';').next());
    let session = set.find(|set| set.split('=').next() == Some(name))?;
    Some(session.to_owned())
}

/// Who is signed in with it.
pub async fn who(all: &All, page: &Page) -> Option<String> {
    let session = session_of(page)?;
    let token = session.split_once('=').unwrap().1;
    let hash = TokenHash::of_presented(TokenKind::Session, token).unwrap();
    let hash = hash.as_bytes().iter().map(|byte| format!("{byte:02x}"));
    let who = format!(
        "SELECT person_id FROM sessions WHERE cookie_hash = decode('{}', 'hex') AND revoked_at IS NULL",
        hash.collect::<String>()
    );
    Some(all.fixture.database.value(who).await)
}

pub fn field(body: &str, name: &str) -> String {
    let (_, value) = body
        .split_once(&format!("name=\"{name}\" value=\""))
        .unwrap_or_else(|| panic!("{name}: {body}"));
    value.split('"').next().unwrap().to_owned()
}

/// Presses the button of a page about an account.
pub async fn press(all: &All, browser: &Browser, at: &str, body: &str, button: &str) -> Page {
    let mut form = format!("form={}", field(body, "form"));
    if button == "connect" {
        let [session, place] = ["session", "place"].map(|name| field(body, name));
        form += &format!("&session={session}&place={place}");
    }
    if button == "instead" {
        form += &format!("&session={}", field(body, "session"));
    }
    all.asks(browser, &format!("{at}/{button}"), Some(form))
        .await
}

/// The page of an account that nobody here is known by, and its address.
pub async fn unknown(all: &All, browser: &Browser, came: &Page) -> (String, Page) {
    leads_nowhere(came);
    let at = location(came).to_owned();
    assert!(
        at.starts_with(&format!("{ISSUER}/outside/account/")),
        "{at}"
    );
    let page = all.asks(browser, &at, None).await;
    assert_eq!(page.status, 200, "{}", page.body);
    (at, page)
}

/// Connects an account to whoever is signed in in this browser.
pub async fn connects(all: &All, browser: &Browser, subject: &str) -> Page {
    let came = comes(all, browser, subject, ADDRESS).await;
    let (at, page) = unknown(all, browser, &came).await;
    assert!(page.body.contains("Connect this People account to"));
    press(all, browser, &at, &page.body, "connect").await
}

pub async fn connected(all: &All) -> String {
    let all_of =
        "SELECT coalesce(string_agg(subject || ' ' || person_id, ', ' ORDER BY subject), '')
        FROM outside_people WHERE issuer = 'https://login.northwind.example/of/people'";
    all.fixture.database.value(all_of).await
}

/// How many entries of the log are of this kind.
pub async fn noted(all: &All, kind: &str) -> String {
    let count = format!("SELECT count(*) FROM audit_log WHERE kind = '{kind}'");
    all.fixture.database.value(count).await
}

/// Refusal R60: two people have one address at the other server. Neither gets the other's place, before and after each
/// connects an account, and a third one with that address, which is also somebody's here, is nobody.
#[tokio::test]
async fn an_account_signs_in_whoever_connected_it_and_no_address_does() {
    let all = start().await;
    let a = &all.fixture.a;
    let same = format!(
        "UPDATE person_emails SET address = '{ADDRESS}' WHERE person_id = '{}'",
        a.admin.person.as_uuid()
    );
    all.fixture.database.run(same).await;
    for subject in ["one", "two"] {
        let came = comes(&all, &stranger(), subject, ADDRESS).await;
        assert_eq!(who(&all, &came).await, None);
        location(&came);
    }
    let (one, two) = (
        all.signed_in(a.member.session).await,
        all.signed_in(a.shared.session).await,
    );
    let came = comes(&all, &one, "one", ADDRESS).await;
    let (at, page) = unknown(&all, &one, &came).await;
    // Both sides, before the yes.
    for told in [
        ADDRESS,
        "Robin &#60;Vega&#62;",
        "Connect this People account to member-a?",
    ] {
        assert!(page.body.contains(told), "{told}: {}", page.body);
    }
    assert_eq!(connected(&all).await, "");
    let done = press(&all, &one, &at, &page.body, "connect").await;
    assert_eq!(location(&done), format!("{ISSUER}/"));
    assert_eq!(noted(&all, "outside_login_connected").await, "1");
    // Its admins read which account it is, as the page said.
    assert!(
        page.body
            .contains("can read that you connected it, and this address"),
        "{}",
        page.body
    );
    let which = "SELECT details->>'address' FROM audit_log WHERE kind = 'outside_login_connected'";
    assert_eq!(all.fixture.database.value(which).await, ADDRESS);

    let came = comes(&all, &stranger(), "two", ADDRESS).await;
    assert_eq!(who(&all, &came).await, None);
    location(&connects(&all, &two, "two").await);

    for (subject, member) in [("one", &a.member), ("two", &a.shared)] {
        let came = comes(&all, &stranger(), subject, "another@example.com").await;
        let person = member.person.as_uuid().to_string();
        assert_eq!(who(&all, &came).await, Some(person), "{subject}");
        assert_eq!(location(&came), format!("{ISSUER}/"));
        assert_eq!(came.headers["referrer-policy"], "no-referrer");
    }
    // Letter for letter.
    for subject in ["three", "One", "one ", "on"] {
        let came = comes(&all, &stranger(), subject, ADDRESS).await;
        assert_eq!(who(&all, &came).await, None, "{subject}");
    }

    // Somebody else's account stays theirs, and the page says no more than that.
    let mine = connected(&all).await;
    let came = comes(&all, &two, "three", ADDRESS).await;
    let (at, page) = unknown(&all, &two, &came).await;
    location(&connects(&all, &one, "three").await);
    let taken = press(&all, &two, &at, &page.body, "connect").await;
    assert_eq!(taken.status, 409, "{}", taken.body);
    assert!(taken.body.contains("signs somebody else in"));
    assert!(!taken.body.contains("member-a"), "{}", taken.body);
    assert!(
        connected(&all)
            .await
            .starts_with(mine.split(',').next().unwrap())
    );
}

/// Whoever signs in by it in a browser where they are signed in already keeps the passkey that they showed there, with its
/// own time, and an app that asks for one from just now is content with both. Somebody else keeps nothing of it.
#[tokio::test]
async fn coming_by_it_leaves_what_they_showed_by_themselves() {
    let all = start().await;
    let a = &all.fixture.a;
    let browser = all.signed_in(a.member.session).await;
    location(&connects(&all, &browser, "members").await);
    let left = async |page: &Page| {
        let session = session_of(page).unwrap();
        let token = session.split_once('=').unwrap().1;
        let hash = TokenHash::of_presented(TokenKind::Session, token).unwrap();
        let now = OffsetDateTime::now_utc();
        let session = all.fixture.store.session(*hash.as_bytes(), now).await;
        let proofs = session.unwrap().unwrap().proofs.into_iter();
        let mut proofs: Vec<_> = proofs
            .map(|proof| (proof.proven.name(), now - proof.at < time::Duration::HOUR))
            .collect();
        proofs.sort_unstable();
        proofs
    };
    let lately = "UPDATE session_proofs SET proven_at = now() - interval '2 hours'";
    all.fixture.database.run(lately).await;
    let came = comes(&all, &browser, "members", ADDRESS).await;
    let both = [("outside_login", true), ("passkey", false)];
    assert_eq!(left(&came).await, both);
    // Once more by the same, which takes the place of its own older proof.
    let browser = Browser {
        session: session_of(&came),
        ..browser
    };
    let came = comes(&all, &browser, "members", ADDRESS).await;
    assert_eq!(left(&came).await, both);

    let admin = all.signed_in(a.admin.session).await;
    let came = comes(&all, &admin, "members", ADDRESS).await;
    let (at, page) = unknown(&all, &admin, &came).await;
    let came = press(&all, &admin, &at, &page.body, "instead").await;
    assert_eq!(left(&came).await, [("outside_login", true)]);
}

/// Refusal R60: a link from anywhere leads there and back. Where the other server knows somebody else than who is signed
/// in here, nothing changes before they say so, and they are not told who here has that account.
#[tokio::test]
async fn nobody_takes_the_place_of_whoever_is_signed_in_without_a_question() {
    let all = start().await;
    let a = &all.fixture.a;
    let member = all.signed_in(a.member.session).await;
    location(&connects(&all, &member, "members").await);
    let ended = async |session: SessionId| {
        let ended = format!(
            "SELECT revoked_at IS NOT NULL FROM sessions WHERE id = '{}'",
            session.as_uuid()
        );
        all.fixture.database.value(ended).await == "true"
    };
    let over = |page: &Page| {
        assert_eq!(page.status, 404, "{}", page.body);
        assert!(page.body.contains("This sign-in is over"), "{}", page.body);
    };
    // With nobody signed in there is nothing to ask.
    let came = comes(&all, &stranger(), "members", ADDRESS).await;
    assert!(session_of(&came).is_some());

    let admin = all.signed_in(a.admin.session).await;
    let asked = async || {
        let came = comes(&all, &admin, "members", ADDRESS).await;
        assert_eq!(session_of(&came), None);
        unknown(&all, &admin, &came).await
    };
    let (at, page) = asked().await;
    for told in ["You are signed in as admin-a", ADDRESS, "People"] {
        assert!(page.body.contains(told), "{told}: {}", page.body);
    }
    assert!(!page.body.contains("member-a"), "{}", page.body);
    assert!(!ended(a.admin.session).await);

    // Nobody else answers it, and no other page is made of it.
    let form = format!("form={}", field(&page.body, "form"));
    for other in [&stranger(), &member] {
        over(&all.asks(other, &at, None).await);
    }
    for (step, form) in [
        ("connect", Some(&form)),
        ("sign-in", Some(&form)),
        ("new", None),
        ("join", None),
    ] {
        over(
            &all.asks(&admin, &format!("{at}/{step}"), form.cloned())
                .await,
        );
    }
    // Somebody else has signed in since the page was shown.
    let elses = format!("{form}&session={}", a.member.session.as_uuid());
    let elses = all
        .asks(&admin, &format!("{at}/instead"), Some(elses))
        .await;
    assert_eq!((location(&elses), session_of(&elses)), (&*at, None));

    let stays = press(&all, &admin, &at, &page.body, "stay").await;
    assert_eq!(location(&stays), format!("{ISSUER}/"));
    over(&press(&all, &admin, &at, &page.body, "instead").await);
    assert!(!ended(a.admin.session).await);

    let (at, page) = asked().await;
    let changed = press(&all, &admin, &at, &page.body, "instead").await;
    let person = a.member.person.as_uuid().to_string();
    assert_eq!(who(&all, &changed).await, Some(person));
    assert!(ended(a.admin.session).await);
    // It counts once.
    over(&press(&all, &admin, &at, &page.body, "instead").await);

    // What was taken off while the page was open lets nobody in.
    let shared = all.signed_in(a.shared.session).await;
    let came = comes(&all, &shared, "members", ADDRESS).await;
    let (at, page) = unknown(&all, &shared, &came).await;
    all.fixture.database.run("DELETE FROM outside_people").await;
    let changed = press(&all, &shared, &at, &page.body, "instead").await;
    assert_eq!(session_of(&changed), None);
    let page = all.asks(&shared, location(&changed), None).await;
    assert!(page.body.contains("Connect this"), "{}", page.body);
    assert!(!ended(a.shared.session).await);
}

/// Refusal R60: of many answers at once one counts, none does once the question has waited too long, and an account that
/// nobody is known by takes nobody's place.
#[tokio::test]
async fn a_question_is_answered_once_and_in_time() {
    let all = start().await;
    let a = &all.fixture.a;
    let member = all.signed_in(a.member.session).await;
    location(&connects(&all, &member, "members").await);
    let admin = all.signed_in(a.admin.session).await;
    let asked = async |subject: &str| {
        let came = comes(&all, &admin, subject, ADDRESS).await;
        unknown(&all, &admin, &came).await
    };
    let is_over = |page: &Page| {
        assert_eq!(page.status, 404, "{}", page.body);
        assert!(page.body.contains("This sign-in is over"), "{}", page.body);
    };

    let (at, page) = asked("nobodys").await;
    let session = a.admin.session.as_uuid();
    let form = format!("form={}&session={session}", field(&page.body, "form"));
    for answer in ["instead", "stay"] {
        let to = format!("{at}/{answer}");
        is_over(&all.asks(&admin, &to, Some(form.clone())).await);
    }

    // As if it had been asked a while ago.
    let (at, page) = asked("members").await;
    let id: Uuid = at.rsplit('/').next().unwrap().parse().unwrap();
    let place = outside_begun_place(all.login.id, id);
    let sealed = format!("SELECT encode(sealed, 'base64') FROM outside_begun WHERE id = '{id}'");
    let sealed = all.fixture.database.value(sealed).await.replace('\n', "");
    let opened = Sealed::from_bytes(STANDARD.decode(sealed).unwrap());
    let opened = all.ring.open(&place, &opened).unwrap();
    let mut came: Value = serde_json::from_slice(opened.expose()).unwrap();
    came["instead"]["until"] = json!("2026-01-01T00:00:00Z");
    let sealed = all.ring.seal(&place, came.to_string().as_bytes()).unwrap();
    let sealed = STANDARD.encode(sealed.as_bytes());
    let old =
        format!("UPDATE outside_begun SET sealed = decode('{sealed}', 'base64') WHERE id = '{id}'");
    all.fixture.database.run(old).await;
    is_over(&all.asks(&admin, &at, None).await);
    for answer in ["instead", "stay"] {
        is_over(&press(&all, &admin, &at, &page.body, answer).await);
    }

    let (at, page) = asked("members").await;
    let form = format!("form={}&session={session}", field(&page.body, "form"));
    let (all, admin, at) = (&all, &admin, &format!("{at}/instead"));
    let press = || all.asks(admin, at, Some(form.clone()));
    let told = tokio::join!(press(), press(), press(), press(), press(), press());
    let told = [told.0, told.1, told.2, told.3, told.4, told.5];
    let is_in = told.iter().filter(|page| session_of(page).is_some());
    assert_eq!(is_in.count(), 1);
}

/// Refusal R60: on the way to an app that asks for a new sign-in, both answers lead on to it. What the other server said
/// of when they signed in there stands as it was said, however long the question was open.
#[tokio::test]
async fn either_answer_leads_on_to_the_app() {
    let all = start().await;
    let a = &all.fixture.a;
    let member = all.signed_in(a.member.session).await;
    location(&connects(&all, &member, "members").await);
    all.theirs.now(Does::SignsInAnew);
    let admin = all.signed_in(a.admin.session).await;
    let kept = on_the_way(&all, &admin).await;
    let link = format!("{}?request={kept}&again=1", way(all.login.id));
    let asked = async || {
        let query = leaves_by(&all, &admin, &link).await;
        let back = OffsetDateTime::now_utc();
        let came = all.returns(&admin, &query).await;
        let (at, page) = unknown(&all, &admin, &came).await;
        (at, page, back)
    };
    let on = format!("content=\"0;url={ISSUER}/oauth/authorize?request={kept}\"");
    let (at, page, _) = asked().await;
    let stays = press(&all, &admin, &at, &page.body, "stay").await;
    assert!(stays.body.contains(&on), "{}", stays.body);
    assert_eq!(session_of(&stays), None);

    let (at, page, back) = asked().await;
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let changed = press(&all, &admin, &at, &page.body, "instead").await;
    assert!(changed.body.contains(&on), "{}", changed.body);
    let person = a.member.person.as_uuid().to_string();
    assert_eq!(who(&all, &changed).await, Some(person));
    let anew = format!(
        "SELECT concat_ws(' ', is_anew, proven_at <= '{back}'::timestamptz + interval '1 second')
        FROM session_proofs WHERE method = 'outside_login' ORDER BY proven_at DESC LIMIT 1"
    );
    assert_eq!(all.fixture.database.value(anew).await, "t t");
}

/// Two organizations have the same title, and a login that is called alike. The host says which server a button leads
/// to, and no title says that it is Google's.
#[tokio::test]
async fn a_button_says_where_it_leads() {
    let all = start().await;
    let (a, b) = (&all.fixture.a, &all.fixture.b);
    let twin = Acting::operator(b.organization);
    let theirs = add(&all.fixture, &all.ring, &twin, "https://google.example/a").await;
    let named = OutsideLoginChange {
        title: Some("Google".to_owned()),
        ..OutsideLoginChange::default()
    };
    let store = &all.fixture.store;
    let refused = store
        .change_outside_login(&twin, theirs.id, None, &named)
        .await;
    let refused: Failure = refused.map(drop).unwrap_err().into();
    assert_eq!(
        refused,
        Failure::OutsideLogin(OutsideLoginFailure::NameOfAnother)
    );

    // As if it could be, in one of them.
    let same = format!(
        "UPDATE organizations SET title = 'Northwind Dental';
        DELETE FROM outside_logins WHERE id NOT IN ('{}', '{}');
        UPDATE outside_logins SET title = 'Google', disabled_at = NULL;",
        all.login.id, theirs.id
    );
    all.fixture.database.run(same).await;
    let button = async |of: OrganizationId| {
        let page = all
            .asks(&stranger(), &format!("/sign-in?through={of}"), None)
            .await;
        let (_, button) = page.body.split_once("Go on with ").unwrap();
        button.split("</a>").next().unwrap().to_owned()
    };
    let (ours, twins) = (button(a.organization).await, button(b.organization).await);
    assert_eq!(
        ours,
        "Google<small>At login.northwind.example, the login of Northwind Dental</small></span>"
    );
    assert_eq!(
        twins,
        "Google<small>At google.example, the login of Northwind Dental</small></span>"
    );
    // Google's own has a name that no other has.
    let own = "SET session_replication_role = replica;
        UPDATE outside_logins SET kind = 'google', issuer = NULL";
    all.fixture.database.run(own).await;
    assert_eq!(
        button(a.organization).await,
        "Google<small>The login of Northwind Dental</small></span>"
    );
}

/// Refusal R60: the page is the same for an address that is known here, that was invited, whose person was ended, and
/// that nobody has. No more is asked of the database for one than for another.
#[tokio::test]
async fn the_page_of_an_unknown_account_says_nothing_of_its_address() {
    let all = start().await;
    let store = &all.fixture.store;
    let mut told = Vec::new();
    for (n, address) in [
        "member-a@example.com",
        "invited@example.com",
        "ended-a@example.com",
        "nobody-a@example.com",
    ]
    .into_iter()
    .enumerate()
    {
        let browser = stranger();
        all.theirs.is(&format!("new-{n}"), address);
        let query = leaves(&all, &browser).await;
        let before = begun(store);
        let came = all.returns(&browser, &query).await;
        let (at, page) = unknown(&all, &browser, &came).await;
        let sent = press(&all, &browser, &at, &page.body, "sign-in").await;
        let asked = begun(store) - before;
        assert!(page.body.contains(address), "{}", page.body);
        let id = at.rsplit('/').next().unwrap();
        let body = page.body.replace(address, "ADDRESS").replace(id, "ID");
        let body = body.replace(&field(&page.body, "form"), "FORM");
        let to = location(&sent).split("request=").next().unwrap().to_owned();
        assert_eq!(to, format!("{ISSUER}/sign-in?"));
        told.push((body, to, asked));
    }
    let first = &told[0];
    assert!(first.0.contains("I sign in here already"));
    assert!(told.iter().all(|one| one == first), "{told:?}");
}

/// An account is known by the login that it was connected by last, also once that one is removed, as its removal says.
#[tokio::test]
async fn an_account_that_went_over_to_another_login_is_connected_again_when_that_one_goes() {
    let mut all = start().await;
    let first = all.login.id;
    let second = add(&all.fixture, &all.ring, &all.by, THEIRS).await.id;
    on(&all, second).await;
    let member = all.fixture.a.member.person.as_uuid().to_string();
    let browser = all.signed_in(all.fixture.a.member.session).await;
    location(&connects(&all, &browser, "theirs").await);
    all.login.id = second;
    location(&connects(&all, &browser, "theirs").await);
    all.login.id = first;
    let came = comes(&all, &stranger(), "theirs", ADDRESS).await;
    assert_eq!(who(&all, &came).await, None);
    let off = format!("UPDATE outside_logins SET disabled_at = now() WHERE id = '{second}'");
    all.fixture.database.run(off).await;
    let removed = all
        .fixture
        .store
        .remove_outside_login(&all.by, second, None)
        .await;
    removed.unwrap();
    let came = comes(&all, &stranger(), "theirs", ADDRESS).await;
    assert_eq!(who(&all, &came).await, None);
    location(&connects(&all, &browser, "theirs").await);
    let came = comes(&all, &stranger(), "theirs", ADDRESS).await;
    assert_eq!(who(&all, &came).await, Some(member));
}

/// Refusal R60: whoever was ended there is known by the subject, whatever address they come with, also after the login
/// was made again. The page says so only to that account.
#[tokio::test]
async fn whoever_was_ended_is_not_brought_back() {
    let all = start().await;
    let a = &all.fixture.a;
    let ended = a.member.person.as_uuid();
    let browser = all.signed_in(a.member.session).await;
    let key = all.key_as("reads", Role::Auditor).await;
    location(&connects(&all, &browser, "theirs").await);
    let end = format!(
        "UPDATE memberships SET ended_at = now() WHERE id = '{}'",
        a.member.membership
    );
    all.fixture.database.run(end).await;
    for address in [ADDRESS, "another@example.com"] {
        let came = comes(&all, &stranger(), "theirs", address).await;
        assert_eq!(came.status, 403, "{}", came.body);
        leads_nowhere(&came);
        assert!(came.body.contains("You do not belong to"), "{}", came.body);
        // Whoever they ask there finds what they read, with their name and the login, and with nothing of where else
        // they are.
        let number = "SELECT concat_ws(' ', reference, actor_id, details->'login'->>'name', details - 'login')
            FROM audit_log WHERE kind = 'outside_login_refused' ORDER BY id DESC LIMIT 1";
        let told = all.fixture.database.value(number).await;
        let (reference, rest) = told.split_once(' ').unwrap();
        assert!(came.body.contains(reference), "{told}: {}", came.body);
        assert_eq!(rest, format!("{} People {{}}", a.member.membership));
        let (_, found) = all
            .asks_of(
                &key,
                &format!("audit-log?reference={reference}"),
                Value::Null,
            )
            .await;
        let sentence = found["items"][0]["sentence"].as_str().unwrap_or_default();
        assert!(
            sentence.contains("came by the outside login People, and was not let in"),
            "{found}"
        );
    }
    // Another account with the same address is only nobody's.
    let browser = stranger();
    let came = comes(&all, &browser, "another", ADDRESS).await;
    unknown(&all, &browser, &came).await;

    // As they themselves they are told that they do not belong there, and no button connects anything.
    let browser = all.signed_in(a.member.session).await;
    let came = comes(&all, &browser, "another", ADDRESS).await;
    let (at, page) = unknown(&all, &browser, &came).await;
    assert!(page.body.contains("You do not belong to"), "{}", page.body);
    assert!(!page.body.contains("/connect\""), "{}", page.body);
    let session = format!(
        "SELECT id FROM sessions WHERE person_id = '{ended}' AND revoked_at IS NULL LIMIT 1"
    );
    let session = all.fixture.database.value(session).await;
    let form = format!("form={}&session={session}", field(&page.body, "form"));
    let pressed = all
        .asks(&browser, &format!("{at}/connect"), Some(form))
        .await;
    assert_eq!(location(&pressed), at);
    assert_eq!(connected(&all).await, format!("theirs {ended}"));
}

/// The member is an owner, who comes back by a link alone, and a password is taken.
async fn is_an_owner_with_a_password(all: &All) {
    let a = &all.fixture.a;
    let own = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id)
        SELECT organization_id, '{}', id FROM roles WHERE organization_id = '{}' AND key = 'owner';
        UPDATE organizations SET rules = '{{\"methods\": [\"passkey\", \"password\", \"outside_login\"]}}'",
        a.member.membership, a.organization
    );
    all.fixture.database.run(own).await;
}

/// Whoever has an account at the other server and is nobody here is no reason to ask more for their network. Somebody
/// who is let in is.
#[tokio::test]
async fn an_account_there_alone_makes_no_network_known() {
    let all = Arc::new(start().await);
    let member = all.signed_in(all.fixture.a.member.session).await;
    location(&connects(&all, &member, "theirs").await);
    let from = [198, 51, 100, 7];
    let back = async |subject: &str| {
        all.theirs.is(subject, ADDRESS);
        let browser = stranger();
        let to = way(all.login.id);
        let page = all.asks_from(from, &browser, &to, None).await;
        let query = all.there(location(&page));
        (browser, format!("/outside/back/{}?{query}", all.login.id))
    };
    for (subject, at_once) in [("nobodys", 3), ("theirs", 5)] {
        let (browser, at) = back(subject).await;
        let came = all.asks_from(from, &browser, &at, None).await;
        assert_eq!(session_of(&came).is_some(), subject == "theirs");
        let mut ready = Vec::new();
        for _ in 0..5 {
            ready.push(back("nobodys").await);
        }
        all.theirs.most.store(0, Ordering::Relaxed);
        all.theirs.takes.store(500, Ordering::Relaxed);
        let mut five = JoinSet::new();
        for (browser, at) in ready {
            let all = all.clone();
            five.spawn(async move { all.asks_from(from, &browser, &at, None).await.status });
        }
        assert_eq!(five.join_all().await, [303; 5]);
        all.theirs.takes.store(0, Ordering::Relaxed);
        assert_eq!(
            all.theirs.most.load(Ordering::Relaxed),
            at_once,
            "{subject}"
        );
    }
}

/// Whoever gets no turn can press once more and be on the way to the same app, or sign in another way, both as they set
/// off and as they come back. In a browser that did not set off nothing is said of where that was going.
#[tokio::test]
async fn whoever_finds_many_there_has_a_way_on() {
    let all = Arc::new(start().await);
    let from = [198, 51, 100, 8];
    let admin = all.admin().await;
    let tried = format!("/outside/back/{}?{}", all.login.id, all.goes(&admin).await);
    all.theirs.is("nobodys", ADDRESS);
    let on_the_way = format!("?request={}", Uuid::now_v7());
    // They asked to choose the account there.
    let to = format!("{}{on_the_way}&another=1", way(all.login.id));
    let mut ready = Vec::new();
    for _ in 0..5 {
        let browser = stranger();
        let page = all.asks_from(from, &browser, &to, None).await;
        let query = all.there(location(&page));
        ready.push((browser, format!("/outside/back/{}?{query}", all.login.id)));
    }
    let (last, last_at) = ready.pop().unwrap();
    let (_, of_another) = ready.pop().unwrap();
    // This one's server is not known yet, so that it has to be asked before anybody goes there.
    let other = add(&all.fixture, &all.ring, &all.by, THEIRS).await;
    on(&all, other.id).await;
    let to_other = format!("{}{on_the_way}", way(other.id));
    // And one that an admin looks at, whose server nobody else asks for.
    let looked_at = add(&all.fixture, &all.ring, &all.by, THEIRS).await;
    let other_page = all.page_of(&all.fixture.a, looked_at.id);

    // Longer than anybody waits for a turn.
    all.theirs.most.store(0, Ordering::Relaxed);
    all.theirs.takes.store(9000, Ordering::Relaxed);
    let mut first = JoinSet::new();
    for (browser, at) in ready {
        let all = all.clone();
        first.spawn(async move { all.asks_from(from, &browser, &at, None).await.status });
    }
    while all.theirs.most.load(Ordering::Relaxed) < 3 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(!first.is_empty());
    }
    let new = stranger();
    let (back, off, lost, back_tried, looks) = tokio::join!(
        all.asks_from(from, &last, &last_at, None),
        all.asks_from(from, &new, &to_other, None),
        all.asks_from(from, &new, &of_another, None),
        all.asks_from(from, &admin, &tried, None),
        all.asks_from(from, &admin, &other_page, None),
    );
    // In a browser that did not set off nothing is said of where somebody was going.
    assert_eq!(lost.status, 400, "{}", lost.body);
    assert!(!lost.body.contains("request="), "{}", lost.body);
    // Whoever tries a login did not come to sign in.
    let its_page = all.page_of(&all.fixture.a, all.login.id);
    for (page, again) in [(&back_tried, &its_page), (&looks, &other_page)] {
        assert_eq!(page.status, 503, "{}", page.body);
        let again = format!(r#"href="{ISSUER}{again}">Try again</a>"#);
        assert!(page.body.contains(&again), "{again}: {}", page.body);
        assert!(!page.body.contains("another way"), "{}", page.body);
    }
    leads_nowhere(&back_tried);
    for (page, again) in [(&back, &to), (&off, &to_other)] {
        assert_eq!(page.status, 503, "{}", page.body);
        for told in [
            "Many are signing in through other servers just now".to_owned(),
            format!(
                r#"href="{ISSUER}{}">Try again</a>"#,
                again.replace('&', "&#38;")
            ),
            format!(r#"href="{ISSUER}/sign-in{on_the_way}">Sign in another way</a>"#),
        ] {
            assert!(page.body.contains(&told), "{told}: {}", page.body);
        }
        assert!(!page.body.contains(ADDRESS), "{}", page.body);
    }
    leads_nowhere(&back);
    assert_eq!(first.join_all().await, [303; 3]);
}

/// Refusal R60: somebody had a person's sign-in for a moment, and connected an account of their own. The person finds
/// it among what gets somebody in as them, and takes it off.
#[tokio::test]
async fn an_account_of_somebody_elses_is_found_and_taken_off() {
    let all = start().await;
    let member = &all.fixture.a.member;
    let person = member.person.as_uuid().to_string();
    let browser = all.signed_in(member.session).await;
    all.fixture.database.run("DELETE FROM outside_people").await;
    let page = all.asks(&browser, "/ways-in", None).await;
    assert!(!page.body.contains("Accounts elsewhere"), "{}", page.body);
    location(&connects(&all, &browser, "mallorys").await);
    let page = all.asks(&browser, "/ways-in", None).await;
    for says in [
        ADDRESS,
        "Through People at Organization a.",
        "not used since",
    ] {
        assert!(page.body.contains(says), "{says}: {}", page.body);
    }
    let came = comes(&all, &stranger(), "mallorys", ADDRESS).await;
    assert_eq!(who(&all, &came).await, Some(person));
    let theirs = Browser {
        session: session_of(&came),
        ..stranger()
    };
    let page = all.asks(&browser, "/ways-in", None).await;
    assert!(page.body.contains(", last used on "), "{}", page.body);

    let at = page.body.split_once("/ways-in/accounts/").unwrap().1;
    let at = format!("/ways-in/accounts/{}", at.split('"').next().unwrap());
    let form = format!("form={}", field(&page.body, "form"));
    let done = all.asks(&browser, &at, Some(form)).await;
    let said = format!("{ISSUER}/ways-in?said=account-taken-off");
    assert_eq!(location(&done), said);
    let page = all
        .asks(&browser, "/ways-in?said=account-taken-off", None)
        .await;
    assert!(page.body.contains("signs you in no more"), "{}", page.body);
    assert!(!page.body.contains("Accounts elsewhere"), "{}", page.body);
    let page = all.asks(&theirs, "/ways-in", None).await;
    assert!(location(&page).contains("/sign-in"));
    let came = comes(&all, &stranger(), "mallorys", ADDRESS).await;
    assert_eq!(who(&all, &came).await, None);
    location(&came);
    assert_eq!(noted(&all, "outside_login_disconnected").await, "1");
}

/// Refusal R60: whoever comes back by a recovery and has what was there before removed is rid of every account that
/// somebody connected, and one that they keep goes on. The page names each before it asks.
#[tokio::test]
async fn a_recovery_takes_off_every_account_unless_all_is_kept() {
    for keeps in [false, true] {
        let all = start().await;
        let member = &all.fixture.a.member;
        let store = &all.fixture.store;
        all.fixture.database.run("DELETE FROM outside_people").await;
        let browser = all.signed_in(member.session).await;
        location(&connects(&all, &browser, "mallorys").await);
        is_an_owner_with_a_password(&all).await;
        let link = RandomToken::new(TokenKind::Recovery).unwrap();
        let address = "SELECT address FROM memberships WHERE id = ";
        let address = format!("{address}'{}'", member.membership);
        let address = all.fixture.database.value(address).await;
        let hash = *link.hash().as_bytes();
        let made = store.add_recovery_link(Some(&address), None, hash, OffsetDateTime::now_utc());
        made.await.unwrap();
        let browser = stranger();
        let at = format!("/recover/{}/password", link.expose());
        let page = all.asks(&browser, &at, None).await;
        let named = format!("{ADDRESS} through People at Organization a");
        assert!(page.body.contains(&named), "{}", page.body);
        let old = if keeps { "keep" } else { "remove" };
        let form = field(&page.body, "form");
        let form = format!("form={form}&old={old}&password=quite-another-long-word-7");
        let done = all.asks(&browser, &at, Some(form)).await;
        assert!(who(&all, &done).await.is_some(), "{}", done.body);
        let came = comes(&all, &stranger(), "mallorys", ADDRESS).await;
        assert_eq!(who(&all, &came).await.is_some(), keeps);
        let gone = u8::from(!keeps).to_string();
        assert_eq!(noted(&all, "outside_login_disconnected").await, gone);
    }
}

/// Where everybody comes through the outside login, whoever has nothing yet gets something of their own by a recovery that
/// an admin there starts, and by none that they ask for themselves.
#[tokio::test]
async fn a_recovery_by_an_admin_ends_where_only_the_login_is_taken() {
    let all = start().await;
    let (a, database) = (&all.fixture.a, &all.fixture.database);
    let person = a.member.person.as_uuid();
    let nothing = format!(
        r#"UPDATE organizations SET rules = '{{"methods": ["outside_login"]}}' WHERE id = '{}';
        DELETE FROM outside_people; DELETE FROM passkeys WHERE person_id = '{person}';
        DELETE FROM passwords WHERE person_id = '{person}'; DELETE FROM second_steps WHERE person_id = '{person}'"#,
        a.organization
    );
    database.run(nothing).await;
    // A letter goes to an address that they showed is theirs.
    let shown = format!(
        "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{person}', 'robin@example.org', now())"
    );
    database.run(shown).await;
    let started = format!("'{}'", a.organization);
    for (by, ends_well) in [("NULL", false), (started.as_str(), true)] {
        let link = RandomToken::new(TokenKind::Recovery).unwrap();
        let hash = link
            .hash()
            .as_bytes()
            .map(|byte| format!("{byte:02x}"))
            .concat();
        // As a letter brings it, and not whoever runs Hallkeep.
        let sent = format!(
            "INSERT INTO recovery_links (token_hash, person_id, expires_at, sent_to, started_in)
                VALUES ('\\x{hash}', '{person}', now() + interval '1 hour', 'robin@example.org', {by})"
        );
        database.run(sent).await;
        let browser = stranger();
        let at = format!("/recover/{}", link.expose());
        let page = all.asks(&browser, &at, None).await;
        assert_eq!(page.status, 200, "{}", page.body);
        assert_eq!(
            page.body.contains("data-passkey=\"new\""),
            ends_well,
            "{}",
            page.body
        );
    }
}

/// Refusal R60: whoever was ended and joins again is asked about each account, and one that they do not say is theirs
/// gets nobody in.
#[tokio::test]
async fn whoever_joins_again_is_asked_about_each_account() {
    let all = start().await;
    let a = &all.fixture.a;
    let store = &all.fixture.store;
    let browser = all.signed_in(a.member.session).await;
    for subject in ["robins", "mallorys"] {
        location(&connects(&all, &browser, subject).await);
    }
    let end = hallkeep_store::testing::end_membership(store, &all.by, a.member.membership);
    end.await.unwrap();
    let link = RandomToken::new(TokenKind::Invitation).unwrap();
    let new = NewInvitation {
        address: "member-a@example.com".to_owned(),
        name: None,
        role: Role::Member,
        groups: Vec::new(),
        link: NewLink {
            hash: *link.hash().as_bytes(),
            letter: None,
            handed: false,
        },
    };
    let now = OffsetDateTime::now_utc();
    store.invite(&all.by, &new, None, now).await.unwrap();
    let session = store.start_session(a.member.person, SignedInBy::Passkey, [77; 32], now);
    let browser = all.signed_in(session.await.unwrap().unwrap()).await;
    let at = format!("/invitation/{}", link.expose());
    let page = all.asks(&browser, &at, None).await;
    let named = format!("{ADDRESS} through People at Organization a");
    assert_eq!(page.body.matches(&named).count(), 2, "{}", page.body);

    let theirs = "SELECT id FROM outside_people WHERE subject = 'robins'";
    let theirs = format!("account-{}", all.fixture.database.value(theirs).await);
    let (form, session) = (field(&page.body, "form"), field(&page.body, "session"));
    let mut form = format!("form={form}&session={session}&sure=yes");
    for asked in page.body.split("name=\"asked-").skip(1) {
        let key = asked.split('"').next().unwrap();
        form += &format!("&asked-{key}=yes");
        if key.starts_with("passkey") || key.starts_with(&theirs) {
            form += &format!("&mine-{key}=yes");
        }
    }
    let done = all.asks(&browser, &format!("{at}/join"), Some(form)).await;
    location(&done);
    for (subject, comes_in) in [("robins", true), ("mallorys", false)] {
        let came = comes(&all, &stranger(), subject, ADDRESS).await;
        assert_eq!(who(&all, &came).await.is_some(), comes_in, "{subject}");
    }
}

/// Whoever is about to connect an account reads that its server does not call the address verified.
#[tokio::test]
async fn an_address_that_is_not_verified_there_is_said_to_be_so() {
    let all = start().await;
    let member = all.signed_in(all.fixture.a.member.session).await;
    for does in [Does::AllRight, Does::HasNotVerifiedIt] {
        all.theirs.now(does);
        for browser in [&member, &stranger()] {
            let came = comes(&all, browser, "robins", ADDRESS).await;
            let (_, page) = unknown(&all, browser, &came).await;
            let says = page.body.contains("was verified there");
            assert_eq!(says, does == Does::HasNotVerifiedIt, "{}", page.body);
        }
    }
}

/// Refusal R60: fifty who come back with one state are one; nobody comes back in another browser or to another login's
/// address; and a try never lets in, nor does a sign-in count as a try.
#[tokio::test]
async fn a_sign_in_counts_once_in_its_browser_and_at_its_own_address() {
    let all = Arc::new(start().await);
    let a = &all.fixture.a;
    let member = all.signed_in(a.member.session).await;
    location(&connects(&all, &member, "theirs").await);
    let over = "This sign-in is over";

    let browser = stranger();
    let second = add(&all.fixture, &all.ring, &all.by, THEIRS).await.id;
    on(&all, second).await;
    for (who_comes, at, says) in [
        (stranger(), all.login.id, "begun in another browser"),
        (browser.clone(), second, over),
        (browser.clone(), all.fixture.b.outside.id, over),
    ] {
        let query = leaves(&all, &browser).await;
        for (browser, at, says) in [(&who_comes, at, says), (&browser, all.login.id, over)] {
            let path = format!("/outside/back/{at}?{query}");
            let page = all.asks(browser, &path, None).await;
            assert_eq!(page.status, 400, "{}", page.body);
            assert!(page.body.contains(says), "{says}: {}", page.body);
            leads_nowhere(&page);
        }
    }

    let query = leaves(&all, &browser).await;
    let mut at_once = JoinSet::new();
    for _ in 0..50 {
        let (all, browser, query) = (all.clone(), browser.clone(), query.clone());
        at_once.spawn(async move { session_of(&all.returns(&browser, &query).await) });
    }
    let let_in = at_once.join_all().await.into_iter().flatten().count();
    assert_eq!(let_in, 1);

    // The try of an admin, who comes back with an account that is connected.
    let admin = all.admin().await;
    let tried = async || {
        let tried = format!(
            "SELECT coalesce(tried_at::text, 'never') FROM outside_logins WHERE id = '{}'",
            all.login.id
        );
        all.fixture.database.value(tried).await
    };
    assert_eq!(tried().await, "never");
    let query = all.goes(&admin).await;
    let page = all.returns(&admin, &query).await;
    assert_eq!(page.status, 200, "{}", page.body);
    leads_nowhere(&page);
    assert!(page.body.contains("This was a try."), "{}", page.body);
    assert_ne!(tried().await, "never");
}

/// Refusal R60: a login that is off or was changed on the way lets nobody in, and connects nobody.
#[tokio::test]
async fn a_login_that_changes_on_the_way_lets_nobody_in() {
    let all = start().await;
    let (a, id) = (&all.fixture.a, all.login.id);
    let member = all.signed_in(a.member.session).await;
    location(&connects(&all, &member, "theirs").await);
    let off = format!("UPDATE outside_logins SET disabled_at = now() WHERE id = '{id}'");
    // Whoever turns it off and on again makes another one of it.
    let again = format!("{off}; UPDATE outside_logins SET disabled_at = NULL WHERE id = '{id}'");
    let narrowed = format!("UPDATE outside_logins SET client_id = 'another' WHERE id = '{id}'");
    let as_it_was = format!(
        "UPDATE outside_logins SET disabled_at = NULL, client_id = '{}' WHERE id = '{id}'",
        all.login.client_id.as_ref().unwrap()
    );
    for change in [&off, &again, &narrowed] {
        let browser = stranger();
        all.theirs.is("theirs", ADDRESS);
        let query = leaves(&all, &browser).await;
        all.fixture.database.run(change.clone()).await;
        let page = all.returns(&browser, &query).await;
        assert_eq!(page.status, 400, "{change}: {}", page.body);
        assert!(page.body.contains("This sign-in is over"), "{change}");
        leads_nowhere(&page);
        all.fixture.database.run(as_it_was.clone()).await;

        // Between coming back and "Connect", and with the page open.
        let member = all.signed_in(a.member.session).await;
        let came = comes(&all, &member, "new", ADDRESS).await;
        let (at, page) = unknown(&all, &member, &came).await;
        all.fixture.database.run(change.clone()).await;
        let gone = all.asks(&member, &at, None).await;
        assert_eq!(gone.status, 404, "{change}: {}", gone.body);
        let pressed = press(&all, &member, &at, &page.body, "connect").await;
        assert_eq!((pressed.status, pressed.body), (404, gone.body), "{change}");
        all.fixture.database.run(as_it_was.clone()).await;
    }
    assert!(!connected(&all).await.contains("new"));

    // One that is off is like one that never was.
    all.fixture.database.run(off).await;
    let nobody = all
        .asks(&stranger(), &way(OutsideLoginId::new()), None)
        .await;
    let is_off = all.asks(&stranger(), &way(id), None).await;
    assert_eq!((is_off.status, &is_off.body), (404, &nobody.body));
}

/// Refusals R26 and R60: an agent that turns one on waits for an owner, who reads where it leads, who set it up and
/// who tried it, and that strangers join by it. The page of a try says whether it is on. An owner who came by an outside login alone is told what counts, and where to get it.
#[tokio::test]
async fn an_agent_turns_one_on_by_an_owners_yes_alone() {
    let all = All::start().await;
    let a = &all.fixture.a;
    let ready = format!(
        r#"DELETE FROM outside_people;
        UPDATE memberships SET created_at = now() - interval '30 days';
        UPDATE organizations SET rules = '{{"methods": ["passkey", "outside_login"], "second_step": false}}',
            agents_need_approval = false;
        UPDATE outside_logins SET lets_in = 'everybody' WHERE id = '{}';
        INSERT INTO membership_roles (organization_id, membership_id, role_id)
        SELECT organization_id, '{}', id FROM roles
        WHERE organization_id = '{}' AND key = 'owner'"#,
        all.login.id, a.member.membership, a.organization
    );
    all.fixture.database.run(ready).await;
    let (key, id) = (all.key().await, all.login.id);
    let turns_on = async || {
        let (_, is) = all.asks_api(&key, &format!("/{id}"), Value::Null).await;
        let on = format!("outside-logins/{id}/turn-on");
        all.asks_at(&key, &on, json!({}), Some(&is["version"]))
            .await
    };
    let (status, said) = turns_on().await;
    assert_eq!(
        (status, &said["code"]),
        (409, &json!("outside_login_not_tried")),
        "{said}"
    );
    let admin = all.admin().await;
    let tries = async || {
        let query = all.goes(&admin).await;
        let page = all.returns(&admin, &query).await;
        assert_eq!(page.status, 200, "{}", page.body);
        page.body
    };
    let tried = tries().await;
    for told in [
        "It is off, so nobody signs in by it yet. An owner can turn it on now",
        "somebody new would join as a plain member, with no role, group or app",
    ] {
        assert!(tried.contains(told), "{told}: {tried}");
    }
    let (status, said) = turns_on().await;
    assert_eq!(
        (status, &said["code"]),
        (202, &json!("waits_for_approval")),
        "{said}"
    );

    let page = said["approval"]["page"].as_str().unwrap();
    let owner = all.signed_in(a.member.session).await;
    let asked = all.asks(&owner, page, None).await;
    for told in [
        "Let people in by the outside login",
        "which leads to",
        "as anybody who is connected, owners too",
        "is asked for no second step",
        "It was set up as it is by",
        "and tried by",
        "anybody with an account there joins by it without an invitation, as a plain member: with no role, no group and no app",
    ] {
        assert!(asked.body.contains(told), "{told}: {}", asked.body);
    }
    // An admin finds out who can answer it, and answers it by no form of their own.
    let theirs = all.asks(&admin, page, None).await;
    assert!(!theirs.body.contains(r#"value="yes""#), "{}", theirs.body);
    // Who reads the log alone reads no count of owners.
    let waits = format!("approvals/{}", said["approval"]["id"].as_str().unwrap());
    let reader = all.key_as("reader", Role::Auditor).await;
    let (_, of_it) = all.asks_of(&reader, &waits, Value::Null).await;
    let says = of_it["says"].to_string();
    assert!(says.contains("is told to an admin"), "{says}");

    let answer = |asked: &Page| {
        let form = field(&asked.body, "form");
        format!("form={form}&seen={}&answer=yes", field(&asked.body, "seen"))
    };
    let form = answer(&asked);
    // By another one, which is on.
    let by_outside = format!(
        "SET session_replication_role = replica;
        UPDATE session_proofs SET method = 'outside_login', outside_login_id = '{other}',
            organization_id = '{}', outside_edition = (SELECT edition FROM outside_editions WHERE login_id = '{other}')
        WHERE session_id = '{}'",
        a.organization,
        a.member.session.as_uuid(),
        other = a.outside.id
    );
    all.fixture.database.run(by_outside).await;
    let told = all.asks(&owner, page, None).await;
    assert!(
        told.body
            .contains("Your outside login does not count for this"),
        "{}",
        told.body
    );
    let refused = all.asks(&owner, page, Some(form)).await;
    assert!(
        refused.body.contains("Nothing was changed"),
        "{}",
        refused.body
    );
    let (_, still) = all.asks_api(&key, &format!("/{id}"), Value::Null).await;
    assert_eq!(still["enabled"], false);
    // The way on is a page that has one also for whoever has nothing else.
    let again = all.asks(&owner, &format!("{page}/sign-in"), None).await;
    let to = location(&again).trim_start_matches(ISSUER).to_owned();
    let sign_in = all.asks(&owner, &to, None).await;
    for told in [
        "sign in by something of your own",
        "See how you get a passkey",
        "/recover",
    ] {
        assert!(sign_in.body.contains(told), "{told}: {}", sign_in.body);
    }

    let by_passkey = format!(
        "SET session_replication_role = replica;
        UPDATE session_proofs SET method = 'passkey', outside_login_id = NULL, organization_id = NULL,
            outside_edition = NULL WHERE session_id = '{}'",
        a.member.session.as_uuid()
    );
    all.fixture.database.run(by_passkey).await;
    let asked = all.asks(&owner, page, None).await;
    let done = all.asks(&owner, page, Some(answer(&asked))).await;
    assert!(done.status < 400, "{}: {}", done.status, done.body);
    let (_, now) = all.asks_api(&key, &format!("/{id}"), Value::Null).await;
    assert_eq!(now["enabled"], true, "{now}");
    let mut notes = now["notes"].as_array().unwrap().iter();
    let joins = notes.find(|note| note["code"] == "who_joins").unwrap();
    assert!(
        joins["detail"]
            .as_str()
            .unwrap()
            .contains("as a plain member"),
        "{joins}"
    );
    let tried = tries().await;
    assert!(
        tried.contains("It is on, and people sign in by it."),
        "{tried}"
    );
    assert_eq!(noted(&all, "outside_login_turned_on").await, "1");
    // And it lets in whoever is connected.
    location(&connects(&all, &owner, "theirs").await);
    let came = comes(&all, &stranger(), "theirs", ADDRESS).await;
    let person = a.member.person.as_uuid().to_string();
    assert_eq!(who(&all, &came).await, Some(person));
}

/// Whoever gets in by one account elsewhere alone reads so where they see it, with the way to a passkey.
#[tokio::test]
async fn whoever_has_one_way_in_alone_is_told_so() {
    let all = start().await;
    let a = &all.fixture.a;
    let browser = all.signed_in(a.member.session).await;
    location(&connects(&all, &browser, "theirs").await);
    let only = "Nothing else of yours gets you in at";
    let page = all.asks(&browser, "/ways-in", None).await;
    assert!(!page.body.contains(only), "{}", page.body);
    let nothing_else = format!(
        "DELETE FROM passkeys WHERE person_id = '{0}'; DELETE FROM passwords WHERE person_id = '{0}'",
        a.member.person.as_uuid()
    );
    all.fixture.database.run(nothing_else).await;
    // By another login they get in all the same.
    let page = all.asks(&browser, "/ways-in", None).await;
    assert!(!page.body.contains(only), "{}", page.body);
    let off = format!(
        "UPDATE outside_logins SET disabled_at = now() WHERE id <> '{}'",
        all.login.id
    );
    all.fixture.database.run(off).await;
    let page = all.asks(&browser, "/ways-in", None).await;
    assert_eq!(page.body.matches(only).count(), 1, "{}", page.body);
    assert!(page.body.contains("/passkeys/new"), "{}", page.body);
}

/// Refusals R26 and R51: an agent that turns one off waits for a person, who reads whom it shuts out. From their yes on
/// nobody comes in by it, and whoever had come has to sign in again.
#[tokio::test]
async fn an_agent_turns_one_off_by_a_persons_yes_alone() {
    let all = start().await;
    let a = &all.fixture.a;
    let new_here = r#"DELETE FROM outside_people;
        UPDATE memberships SET created_at = now() - interval '30 days';
        UPDATE organizations SET rules = '{"methods": ["outside_login", "passkey"], "second_step": true}'"#;
    all.fixture.database.run(new_here).await;
    // It is the only one that is on, so the rules lose it with it.
    let others = format!(
        "UPDATE outside_logins SET disabled_at = now() WHERE id <> '{}'",
        all.login.id
    );
    all.fixture.database.run(others).await;
    let member = all.signed_in(a.member.session).await;
    location(&connects(&all, &member, "theirs").await);
    let mut browser = stranger();
    browser.session = session_of(&comes(&all, &browser, "theirs", ADDRESS).await);
    let is_in = async || all.asks(&browser, "/apps", None).await.status == 200;
    assert!(is_in().await);
    let nothing_else = format!(
        "DELETE FROM passkeys WHERE person_id = '{0}'; DELETE FROM passwords WHERE person_id = '{0}'",
        a.member.person.as_uuid()
    );
    all.fixture.database.run(nothing_else).await;

    let (key, id) = (all.key().await, all.login.id);
    let (status, said) = all
        .asks_api(&key, &format!("/{id}/turn-off"), json!({}))
        .await;
    assert_eq!((status, &said["code"]), (202, &json!("waits_for_approval")));
    assert!(is_in().await);
    let page = said["approval"]["page"].as_str().unwrap();
    let admin = all.admin().await;
    let asked = all.asks(&admin, page, None).await;
    for told in [
        "Turn off the outside login",
        "which leads to",
        "1 person here is connected to it",
        "1 of them has nothing else that gets them in",
        "It counts at once",
    ] {
        assert!(asked.body.contains(told), "{told}: {}", asked.body);
    }
    // The rules change with it, and to them nobody has it. That says nothing beside the counts of those who do.
    let of_the_rules = "obody has to set anything up";
    assert!(!asked.body.contains(of_the_rules), "{}", asked.body);
    // Counts are for whoever may ask for them.
    for (role, reads) in [(Role::Auditor, false), (Role::Admin, true)] {
        let reader = all.key_as(role.as_str(), role).await;
        let waits = format!("approvals/{}", said["approval"]["id"].as_str().unwrap());
        let (_, of_it) = all.asks_of(&reader, &waits, Value::Null).await;
        let says = of_it["says"].to_string();
        assert!(says.contains("Turn off the outside login"), "{of_it}");
        assert_eq!(says.contains("1 person here is connected"), reads, "{says}");
        assert_eq!(says.contains("is told to an admin"), !reads, "{says}");
        let let_in = format!("/{id}/let-in");
        let (status, _) = all.asks_api(&reader, &let_in, Value::Null).await;
        assert_eq!(status, if reads { 200 } else { 403 });
    }
    let form = field(&asked.body, "form");
    let form = format!("form={form}&seen={}&answer=yes", field(&asked.body, "seen"));
    let done = all.asks(&admin, page, Some(form)).await;
    assert!(done.status < 400, "{}: {}", done.status, done.body);

    assert!(!is_in().await);
    let is_off = all.asks(&stranger(), &way(id), None).await;
    assert_eq!(is_off.status, 404);
    let (_, said) = all.asks_api(&key, &format!("/{id}"), Value::Null).await;
    assert_eq!(said["enabled"], false);
    let (_, said) = all
        .asks_api(&key, &format!("/{id}/let-in"), Value::Null)
        .await;
    assert_eq!(said["people"]["connected"], 1, "{said}");
    assert_eq!(
        said["connected"][0]["member"],
        a.member.membership.to_string()
    );
}

/// Refusal R60: an account is connected only by whoever is there now, by means of their own, in the browser that it
/// came to, and to whom the page named.
#[tokio::test]
async fn only_whoever_is_there_now_connects_an_account() {
    let all = start().await;
    let (a, b) = (&all.fixture.a, &all.fixture.b);
    let member = all.signed_in(a.member.session).await;
    let came = comes(&all, &member, "new", ADDRESS).await;
    let (at, page) = unknown(&all, &member, &came).await;
    let with = |session: Option<String>| Browser {
        session,
        ..member.clone()
    };

    // Somebody else sits there by now.
    let admin = all.signed_in(a.admin.session).await;
    let swapped = press(&all, &with(admin.session), &at, &page.body, "connect").await;
    assert_eq!(swapped.status, 409, "{}", swapped.body);
    let nobody = press(&all, &with(None), &at, &page.body, "connect").await;
    assert_eq!(nobody.status, 409, "{}", nobody.body);

    // Another browser, with the address of the page.
    let elsewhere = Browser {
        known_by: cookie(TokenKind::Browser).0,
        ..member.clone()
    };
    assert_eq!(all.asks(&elsewhere, &at, None).await.status, 404);
    let pressed = press(&all, &elsewhere, &at, &page.body, "connect").await;
    assert_eq!(pressed.status, 403, "{}", pressed.body);

    // They showed it too long ago, or came by the outside login a moment ago, which is not enough.
    let proofs = |set: &str| {
        format!(
            "UPDATE session_proofs SET {set} WHERE session_id = '{}' AND method <> 'outside_login'",
            a.member.session.as_uuid()
        )
    };
    let old = proofs("proven_at = now() - interval '16 minutes'");
    let outside = format!(
        "INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at, outside_login_id,
            outside_edition)
        SELECT gen_random_uuid(), '{}', '{}', 'outside_login', organization_id, now(), login_id, edition
        FROM outside_editions WHERE login_id = '{}'",
        a.member.session.as_uuid(), a.member.person.as_uuid(), all.login.id
    );
    all.fixture.database.run(format!("{old}; {outside}")).await;
    let asks = all.asks(&member, &at, None).await;
    assert!(
        asks.body.contains("I sign in here already"),
        "{}",
        asks.body
    );
    let pressed = press(&all, &member, &at, &page.body, "connect").await;
    let to = location(&pressed);
    assert!(
        to.starts_with(&format!("{ISSUER}/sign-in?request=")),
        "{to}"
    );
    // Nor is a passkey added so: whoever runs the other server would have a way in that lasts.
    let own = all.asks(&member, "/passkeys/new", None).await;
    assert!(location(&own).starts_with(&format!("{ISSUER}/sign-in")));
    assert_eq!(connected(&all).await, "");

    // On the way there no outside login is offered, which would lead round in a circle.
    let named = format!("{to}&through={}", a.organization);
    let page_to_sign_in = all.asks(&member, &named, None).await.body;
    assert!(!page_to_sign_in.contains("Go on with"), "{page_to_sign_in}");

    // Somebody who belongs only elsewhere.
    let of_b = all.signed_in(b.member.session).await;
    let browser = with(of_b.session);
    let page = all.asks(&browser, &at, None).await;
    assert!(page.body.contains("You do not belong to"), "{}", page.body);

    all.fixture.database.run(proofs("proven_at = now()")).await;
    let page = all.asks(&member, &at, None).await;
    location(&press(&all, &member, &at, &page.body, "connect").await);
    assert_eq!(
        connected(&all).await,
        format!("new {}", a.member.person.as_uuid())
    );
    // Once.
    assert_eq!(all.asks(&member, &at, None).await.status, 404);
}

/// Refusal R60: somebody belongs to two organizations. One takes a code by mail alone, and in the other everybody comes
/// through its login. What the first takes is not enough to connect an account that opens the second.
#[tokio::test]
async fn another_organizations_weaker_rules_connect_no_account() {
    let all = start().await;
    let (a, b) = (&all.fixture.a, &all.fixture.b);
    let database = &all.fixture.database;
    let rules = format!(
        r#"UPDATE organizations SET rules = '{{"methods": ["outside_login"]}}' WHERE id = '{}';
        UPDATE organizations SET rules = '{{"methods": ["passkey", "email_code"], "second_step": false}}'
            WHERE id = '{}'"#,
        a.organization, b.organization
    );
    database.run(rules).await;
    let shared = all.signed_in(a.shared.session).await;
    let proven = |method: &str| {
        format!(
            "SET session_replication_role = replica;
            DELETE FROM session_proofs WHERE session_id = '{0}' AND method = 'outside_login';
            UPDATE session_proofs SET method = '{method}', passkey_id = NULL, proven_at = now() WHERE session_id = '{0}'",
            a.shared.session.as_uuid()
        )
    };
    let first = format!("first {}", a.shared.person.as_uuid());
    let digits = r#"["passkey", "email_code"]"#;
    let password = r#"["passkey", "password"]"#;
    // Whether they have connected an account there already or not, and whether they have a passkey or not.
    for has_one in [false, true] {
        if has_one {
            database.run(proven("passkey")).await;
            location(&connects(&all, &shared, "first").await);
        }
        let is_there = if has_one { first.as_str() } else { "" };
        for (method, takes) in [("email_code", digits), ("password", password)] {
            let takes = format!(
                "UPDATE organizations SET rules = jsonb_set(rules, '{{methods}}', '{takes}') WHERE id = '{}'",
                b.organization
            );
            // The page is there from before, and what they have shown by now is less.
            database.run(proven("passkey")).await;
            let came = comes(&all, &shared, "somebody", ADDRESS).await;
            let (at, page) = unknown(&all, &shared, &came).await;
            database.run(format!("{}; {takes}", proven(method))).await;
            let again = all.asks(&shared, &at, None).await;
            assert!(!again.body.contains("/connect\""), "{}", again.body);
            let pressed = press(&all, &shared, &at, &page.body, "connect").await;
            let to = location(&pressed);
            assert!(
                to.starts_with(&format!("{ISSUER}/sign-in?request=")),
                "{to}"
            );
            assert_eq!(connected(&all).await, is_there, "{method}");
        }
    }
    // Whoever gets digits by mail and has nothing else reads what helps, and is not sent round.
    let kept = format!(
        "CREATE TABLE kept AS SELECT * FROM passkeys WHERE person_id = '{0}'; DELETE FROM passkeys WHERE person_id = '{0}';
        DELETE FROM second_steps WHERE person_id = '{0}';
        DELETE FROM passwords WHERE person_id = '{0}'",
        a.shared.person.as_uuid()
    );
    database
        .run(format!("{}; {kept}", proven("email_code")))
        .await;
    let own = all.asks(&shared, "/ways-in", None).await;
    assert_eq!(
        own.status,
        403,
        "{:?} {}",
        own.headers.get("location"),
        own.body
    );
    assert!(
        own.body
            .contains("if you belong to several, an admin of each"),
        "{}",
        own.body
    );
    database
        .run("INSERT INTO passkeys SELECT * FROM kept")
        .await;
    database.run(proven("passkey")).await;
    location(&connects(&all, &shared, "somebody").await);
    let theirs = format!("{first}, somebody {}", a.shared.person.as_uuid());
    assert_eq!(connected(&all).await, theirs);
}

/// Somebody is on the way to an app in this browser. Gives the request that says so.
pub async fn on_the_way(all: &All, browser: &Browser) -> String {
    let (_, token) = browser.known_by.split_once('=').unwrap();
    let hash = TokenHash::of_presented(TokenKind::Browser, token).unwrap();
    let request = PendingRequest {
        app: Some(Mention {
            id: all.fixture.a.app,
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
    let kept = all.fixture.store.keep_request(visitor, &request, now).await;
    kept.unwrap().to_string()
}

/// Somebody was on the way to an app when they left, in a browser that has a cookie of its own for that.
#[tokio::test]
async fn connecting_an_account_leads_on_to_the_app() {
    let all = start().await;
    let member = all.signed_in(all.fixture.a.member.session).await;
    let kept = on_the_way(&all, &member).await;
    let page = format!("/sign-in?request={kept}");
    let page = all.asks(&member, &page, None).await.body;
    let (_, link) = page
        .split_once(&format!("href=\"{ISSUER}/outside/go/{}", all.login.id))
        .unwrap_or_else(|| panic!("no link: {page}"));
    let link = format!("{}{}", way(all.login.id), link.split('"').next().unwrap());
    assert!(link.ends_with(&format!("?request={kept}")), "{link}");
    // Those of the organization that the app belongs to, and of no other.
    assert_eq!(page.matches("/outside/go/").count(), 2, "{page}");

    all.theirs.is("theirs", ADDRESS);
    let query = leaves_by(&all, &member, &link).await;
    let came = all.returns(&member, &query).await;
    let (at, page) = unknown(&all, &member, &came).await;
    let to_app = format!("{ISSUER}/oauth/authorize?request={kept}");
    let done = press(&all, &member, &at, &page.body, "connect").await;
    assert_eq!(done.status, 200, "{}", done.body);
    let going = format!("content=\"0;url={to_app}\"");
    assert!(done.body.contains(&going), "{}", done.body);

    let query = leaves_by(&all, &member, &link).await;
    let came = all.returns(&member, &query).await;
    assert_eq!(location(&came), to_app);
    // They came by it just now, so the page does not offer it again to whom that was not enough.
    let session = session_of(&came).unwrap();
    let member = Browser {
        session: Some(session),
        ..member
    };
    let page = format!("/sign-in?request={kept}");
    let page = all.asks(&member, &page, None).await.body;
    assert_eq!(page.matches("/outside/go/").count(), 1, "{page}");
}

/// Refusal R60: an app asks for a new sign-in. The other server is asked for one, and only where it says that there was one
/// just now, it counts as that. Whoever takes the question out of the address has a sign-in like any other.
#[tokio::test]
async fn a_new_sign_in_there_is_one_only_where_that_server_says_so() {
    let all = start().await;
    let member = all.signed_in(all.fixture.a.member.session).await;
    location(&connects(&all, &member, "theirs").await);
    let is_anew = "SELECT coalesce(string_agg(is_anew::text, ' '), 'none') FROM session_proofs WHERE method = 'outside_login'";
    let database = &all.fixture.database;
    let begin = async || {
        database
            .run("DELETE FROM session_proofs WHERE method = 'outside_login'")
            .await;
    };
    // The link of the sign-in page has the question in it.
    let browser = stranger();
    let kept = on_the_way(&all, &browser).await;
    let page = format!("/sign-in?request={kept}&again=1");
    let shown = all.asks(&browser, &page, None).await.body;
    let link = format!("{}?request={kept}&#38;again=1", way(all.login.id));
    assert!(shown.contains(&link), "{link}: {shown}");
    let link = link.replace("&#38;", "&");

    for (does, asks, counts) in [
        (Does::AllRight, true, None),
        (Does::KeepsWhoIsThere, true, None),
        (Does::SignsInAnew, true, Some("true")),
        (Does::SignsInAnew, false, Some("false")),
        (Does::AllRight, false, Some("false")),
    ] {
        begin().await;
        all.theirs.now(does);
        all.theirs.is("theirs", ADDRESS);
        let path = match asks {
            true => link.clone(),
            false => link.replace("&again=1", ""),
        };
        let page = all.asks(&browser, &path, None).await;
        let to = location(&page);
        assert_eq!(to.contains("max_age=0"), asks, "{to}");
        let query = all.there(to);
        let came = all.returns(&browser, &query).await;
        match counts {
            Some(counts) => {
                assert_eq!(came.status, 303, "{does:?}: {}", came.body);
                assert_eq!(database.value(is_anew).await, counts, "{does:?}");
                // It is not offered again to whoever has done it, and to whoever has not, it is.
                let there = Browser {
                    session: session_of(&came),
                    known_by: browser.known_by.clone(),
                };
                let page = format!("/sign-in?request={kept}&again=1");
                let page = all.asks(&there, &page, None).await.body;
                let is_offered = page.contains(&way(all.login.id));
                assert_eq!(is_offered, counts == "false", "{does:?}: {page}");
            }
            None => {
                assert_eq!(came.status, 400, "{does:?}: {}", came.body);
                assert_eq!(database.value(is_anew).await, "none", "{does:?}");
                let says = match does {
                    Does::AllRight => "People does not say when you signed in",
                    _ => "You signed in there too long ago",
                };
                assert!(came.body.contains(says), "{does:?}: {}", came.body);
            }
        }
    }
    // An admin reads what to set there.
    let page = all
        .fixture
        .database
        .value("SELECT details->>'why' FROM audit_log WHERE kind = 'outside_login_failed'");
    assert_eq!(page.await, "no_time");

    // One that never says it has no button there, and the page says why.
    let google = "SET session_replication_role = replica;
        UPDATE outside_logins SET kind = 'google', issuer = NULL, title = 'Google' WHERE NOT by_saml";
    database.run(google).await;
    let page = format!("/sign-in?request={kept}&again=1");
    let page = all.asks(&browser, &page, None).await.body;
    assert!(!page.contains("/outside/go/"), "{page}");
    assert!(
        page.contains("does not say when you signed in there"),
        "{page}"
    );
}

/// Refusal R60: they signed in there, and the answer lies in its tab while another app asks for a new sign-in. That one is
/// not told that there was one since. What counts is when they signed in there, between setting off and coming back.
#[tokio::test]
async fn an_answer_that_waited_is_no_new_sign_in_for_whoever_asked_meanwhile() {
    let all = start().await;
    let member = all.signed_in(all.fixture.a.member.session).await;
    location(&connects(&all, &member, "theirs").await);
    all.theirs.is("theirs", ADDRESS);
    let database = &all.fixture.database;
    let pause = async |ms| tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
    let kept_at = "SELECT extract(epoch FROM proven_at) FROM session_proofs WHERE method = 'outside_login' AND is_anew
        ORDER BY proven_at DESC LIMIT 1";

    // Their clock is right, 40 s behind and 40 s ahead.
    for off in [0, -40, 40] {
        database
            .run("DELETE FROM session_proofs WHERE method = 'outside_login'")
            .await;
        let browser = stranger();
        // Early in a second, so that they set off in the same one: whole seconds would be before the request.
        let into = u64::from(OffsetDateTime::now_utc().millisecond());
        pause(1100 - into).await;
        let first = on_the_way(&all, &browser).await;
        let page = |request: &str| format!("/sign-in?request={request}&again=1");
        let link = format!("{}?request={first}&again=1", way(all.login.id));
        let asked = first.parse::<RequestId>().unwrap().made_at();
        let query = leaves_by(&all, &browser, &link).await;
        pause(1100).await;
        let there = OffsetDateTime::now_utc().unix_timestamp();
        all.theirs.now(Does::SignedInAt(there + off));
        pause(50).await;
        let second = on_the_way(&all, &browser).await;
        pause(50).await;
        let came = all.returns(&browser, &query).await;
        let back = OffsetDateTime::now_utc();

        let at: f64 = database.value(kept_at).await.parse().unwrap();
        let seconds = |at: OffsetDateTime| at.unix_timestamp_nanos() as f64 / 1e9;
        assert!(at >= seconds(asked) && at <= seconds(back), "{off}: {at}");
        if off == 0 {
            assert_eq!(at, there as f64);
        }
        let browser = Browser {
            session: session_of(&came),
            ..browser
        };
        for (request, is_done) in [(&first, true), (&second, off > 0)] {
            let page = all.asks(&browser, &page(request), None).await.body;
            assert_eq!(!page.contains(&way(all.login.id)), is_done, "{off}: {page}");
        }
    }
}

/// A sign-in page shows the logins of an organization that is named, and nothing to whoever names none where there are
/// several.
#[tokio::test]
async fn a_sign_in_page_shows_the_logins_of_one_organization() {
    let all = start().await;
    let (a, b) = (&all.fixture.a, &all.fixture.b);
    let page = async |query: &str| {
        let page = format!("/sign-in{query}");
        all.asks(&stranger(), &page, None).await.body
    };
    assert!(!page("").await.contains("/outside/go/"));
    let of_a = page(&format!("?through={}", a.organization)).await;
    let button = |login, of| format!("<span>Go on with {login}<small>{of}</small></span></a>");
    assert!(
        of_a.contains(&button(
            "People",
            "At login.northwind.example, the login of Organization a"
        )),
        "{of_a}"
    );
    let of_b = page(&format!("?through={}", b.organization)).await;
    assert!(!of_b.contains("People"), "{of_b}");
    assert!(
        of_b.contains(&button("Google", "The login of Organization b")),
        "{of_b}"
    );
    // Not where somebody changes how they sign in.
    let own = format!("?through={}&then=passkey", a.organization);
    assert!(!page(&own).await.contains("/outside/go/"));
    let off = "UPDATE outside_logins SET disabled_at = now()".to_owned();
    all.fixture.database.run(off).await;
    assert!(
        !page(&format!("?through={}", a.organization))
            .await
            .contains("/outside/go/")
    );
}

/// What is wrong is told with whose it is to mend. An admin finds theirs in the log by its number, and nobody's own no
/// is written down.
#[tokio::test]
async fn what_goes_wrong_is_told_and_the_admins_find_it() {
    let all = start().await;
    let browser = stranger();
    let mut entries = 0;
    for (does, says, is_admins) in [
        (
            Does::SignsWithAnotherKey,
            "People did not answer as it should",
            false,
        ),
        (
            Does::AnswersAnotherSignIn,
            "People did not answer as it should",
            false,
        ),
        (Does::AnswersNothing, "People did not answer<", false),
        (
            Does::RefusesOurSecret,
            "Something is set up wrong between People and",
            true,
        ),
    ] {
        all.theirs.now(does);
        let page = comes(&all, &browser, "theirs", ADDRESS).await;
        assert_eq!(page.status, 400, "{}", page.body);
        leads_nowhere(&page);
        entries += 1;
        let ways = [
            "Try again",
            "Sign in another way",
            "Your account is fine.",
            says,
        ];
        for told in ways {
            assert!(page.body.contains(told), "{told}: {}", page.body);
        }
        assert_eq!(page.body.contains("An admin can mend it."), is_admins);
        let count = noted(&all, "outside_login_failed").await;
        assert_eq!(count, entries.to_string(), "{does:?}");
        let number = "SELECT reference FROM audit_log WHERE kind = 'outside_login_failed' ORDER BY id DESC LIMIT 1";
        let number = all.fixture.database.value(number).await;
        assert!(page.body.contains(&number), "{number}: {}", page.body);
    }
    // One that is not whole says so on the way there already.
    let bare = all
        .asks(&browser, &way(all.fixture.a.outside.id), None)
        .await;
    assert_eq!(bare.status, 400);
    assert!(bare.body.contains("set up wrong between Google and"));
    entries += 1;

    all.theirs.now(Does::AllRight);
    let query = leaves(&all, &browser).await;
    let (_, state) = query.split_once("state=").unwrap();
    let no = format!("error=access_denied&state={state}");
    let page = all.returns(&browser, &no).await;
    assert!(
        page.body.contains("Nothing was sent from People"),
        "{}",
        page.body
    );
    assert!(page.body.contains("You said no there"), "{}", page.body);
    let count = noted(&all, "outside_login_failed").await;
    assert_eq!(count, entries.to_string());

    // Without an address or a name they are called by what there is.
    all.theirs.now(Does::KeepsTheAddress);
    let came = comes(&all, &browser, "theirs", ADDRESS).await;
    let (_, page) = unknown(&all, &browser, &came).await;
    assert!(page.body.contains("Robin &#60;Vega&#62;"), "{}", page.body);
}

/// Somebody whom the other server turns away does not read that they said no, and an admin finds it. What a browser says
/// that the server answered is written down as that, since anybody can write it.
#[tokio::test]
async fn whoever_is_turned_away_there_does_not_read_that_they_said_no() {
    let all = start().await;
    let browser = stranger();
    let last = async || {
        let last =
            "SELECT concat(details->>'why', ' ', details->>'brought_by_browser', ' ', reference)
            FROM audit_log WHERE kind = 'outside_login_failed' ORDER BY id DESC LIMIT 1";
        all.fixture.database.value(last).await
    };
    let holds = async |page: &Page, expected: &str| {
        assert_eq!(page.status, 400, "{}", page.body);
        assert!(!page.body.contains("You said no"), "{}", page.body);
        let last = last().await;
        let (is, number) = last.rsplit_once(' ').unwrap();
        assert_eq!(is, expected);
        assert!(page.body.contains(number), "{number}: {}", page.body);
    };
    all.theirs.now(Does::RefusesWhatWeAsk);
    let page = comes(&all, &browser, "theirs", ADDRESS).await;
    holds(&page, "they_refused ").await;
    for (error, fault) in [
        ("invalid_scope", "they_refused"),
        ("unauthorized_client", "client_refused"),
    ] {
        let query = leaves(&all, &browser).await;
        let (_, state) = query.split_once("state=").unwrap();
        let page = all
            .returns(&browser, &format!("error={error}&state={state}"))
            .await;
        holds(&page, &format!("{fault} true")).await;
    }
    // Nor is another server's name in the address that server's own word.
    let query = leaves(&all, &browser).await;
    let query = query.replace("login.northwind", "another");
    let page = all.returns(&browser, &query).await;
    holds(&page, "another_name true").await;
}

/// However often somebody goes round, what the admins read has an end.
#[tokio::test]
async fn only_so_many_faults_of_a_server_are_written_down() {
    const MOST: usize = 300;
    let all = Arc::new(start().await);
    all.theirs.now(Does::AnswersNothing);
    let mut told = JoinSet::new();
    for n in 0..MOST + 40 {
        let all = all.clone();
        told.spawn(async move {
            let login = &all.login;
            let why = NobodyCame {
                fault: "no_answer".to_owned(),
                brought_by_browser: false,
            };
            let login = OutsideLogin::of(all.by.organization(), login.id, Uuid::nil());
            let from = CameFrom([192, 0, 2, 1].into());
            let store = &all.fixture.store;
            let reference = format!("{n:08}");
            let noted = store.outside_login_failed(login, &why, &reference, Some(from));
            noted.await.unwrap();
        });
    }
    told.join_all().await;
    let count = noted(&all, "outside_login_failed").await;
    let count: usize = count.parse().unwrap();
    // One more has room every ten seconds.
    assert!((MOST..MOST + 10).contains(&count), "{count}");
}

/// Refusal R60: whoever comes by it has shown nothing of their own just now, and their proof goes with the login.
#[tokio::test]
async fn a_session_by_an_outside_login_ends_with_it() {
    let all = start().await;
    let a = &all.fixture.a;
    let member = all.signed_in(a.member.session).await;
    location(&connects(&all, &member, "theirs").await);
    let browser = stranger();
    let came = comes(&all, &browser, "theirs", ADDRESS).await;
    let browser = Browser {
        session: session_of(&came),
        ..browser
    };
    let own = all.asks(&browser, "/ways-in", None).await;
    assert!(location(&own).starts_with(&format!("{ISSUER}/sign-in")));
    let session = async || {
        let token = browser.session.as_ref().unwrap();
        let token = token.split_once('=').unwrap().1;
        let hash = TokenHash::of_presented(TokenKind::Session, token).unwrap();
        let now = OffsetDateTime::now_utc();
        let store = &all.fixture.store;
        store.session(*hash.as_bytes(), now).await.unwrap()
    };
    let proofs = session().await.unwrap().proofs;
    let proofs: Vec<_> = proofs.iter().map(|proof| proof.proven.name()).collect();
    assert_eq!(proofs, ["outside_login"]);
    let off = "UPDATE outside_logins SET disabled_at = now()".to_owned();
    all.fixture.database.run(off).await;
    let left = session().await.map(|session| session.proofs.len());
    assert!(matches!(left, None | Some(0)), "{left:?}");
}

/// Refusals R53 and R60: when an organization has ended, nobody comes in by its logins, neither whoever sets off nor
/// whoever is on the way, and nobody connects an account. What it knew of accounts is removed with it.
#[tokio::test]
async fn nobody_comes_in_to_an_organization_that_has_ended() {
    let all = start().await;
    let (a, database) = (&all.fixture.a, &all.fixture.database);
    let member = all.signed_in(a.member.session).await;
    location(&connects(&all, &member, "theirs").await);
    let browser = stranger();
    let came = comes(&all, &member, "another", ADDRESS).await;
    let (waits, _) = unknown(&all, &member, &came).await;
    all.theirs.is("theirs", ADDRESS);
    let query = leaves(&all, &browser).await;

    // It is on the page before, or that it is not there after says nothing.
    let through = format!("/sign-in?through={}", a.organization);
    let page = all.asks(&browser, &through, None).await;
    assert!(page.body.contains(&way(all.login.id)), "{}", page.body);

    let name = format!(
        "SELECT name FROM organizations WHERE id = '{}'",
        a.organization
    );
    let name = database.value(name).await;
    let store = &all.fixture.store;
    store.end_organization(&all.by, &name).await.unwrap();

    let page = all.returns(&browser, &query).await;
    assert_eq!(page.status, 400, "{}", page.body);
    assert_eq!(session_of(&page), None);
    for (browser, path) in [(&browser, &way(all.login.id)), (&member, &waits)] {
        let page = all.asks(browser, path, None).await;
        assert_eq!(page.status, 404, "{path}: {}", page.body);
    }
    for path in ["/sign-in", &through] {
        let page = all.asks(&browser, path, None).await;
        assert_eq!(page.status, 200, "{path}: {}", page.body);
        assert!(!page.body.contains(&way(all.login.id)), "{}", page.body);
    }
    assert!(connected(&all).await.starts_with("theirs "));

    // Offers that were taken back are kept for a day, and gone by then.
    let long_ago = "SET session_replication_role = replica;
        UPDATE organization_ends SET ended_at = now() - interval '31 days';
        DELETE FROM offers_taken_back";
    database.run(long_ago).await;
    assert_eq!(store.remove_ended().await.unwrap().len(), 1);
    assert_eq!(connected(&all).await, "");
}
