//! Somebody new who comes by an outside login (ticket 44, part 3; refusal R60), through the pages and the database that
//! Hallkeep has, with the made-up server of `outside_try`.

use hallkeep_core::{Acting, Invitations, NewInvitation, NewLink, Role};
use hallkeep_keys::{RandomToken, TokenKind, open_digits};
use time::OffsetDateTime;
use tokio::task::JoinSet;

use crate::outside_coming::{
    ADDRESS, comes, connected, connects, field, leaves_by, location, noted, on, on_the_way,
    stranger, unknown, way, who,
};
use crate::outside_try::{All, Browser, ISSUER, Page, leads_nowhere};

/// Nobody has this one here.
const NEW: &str = "kim@northwind.example";

/// With a mail server, and a login that lets in everybody who comes by it.
async fn start() -> All {
    let all = All::start_where(true).await;
    on(&all, all.login.id).await;
    lets_in(&all, "everybody").await;
    all
}

async fn lets_in(all: &All, whom: &str) {
    let id = all.login.id;
    let run = format!("UPDATE outside_logins SET lets_in = '{whom}' WHERE id = '{id}'");
    all.fixture.database.run(run).await;
}

/// Comes with an account that nobody is known by, and gives the address of its page.
async fn new(all: &All, browser: &Browser, subject: &str, address: &str) -> String {
    let came = comes(all, browser, subject, address).await;
    leads_nowhere(&came);
    location(&came).to_owned()
}

/// Asks for digits for this address, and gives the id of the code.
async fn asks_for(all: &All, browser: &Browser, at: &str, address: &str) -> String {
    let sent = sends(all, browser, at, address).await;
    location(&sent).rsplit('/').next().unwrap().to_owned()
}

async fn sends(all: &All, browser: &Browser, at: &str, address: &str) -> Page {
    let page = all.asks(browser, &format!("{at}/new"), None).await;
    assert_eq!(page.status, 200, "{}", page.body);
    let form = format!("form={}&address={address}", field(&page.body, "form"));
    all.asks(browser, &format!("{at}/new"), Some(form)).await
}

/// What the letter says.
pub async fn digits(all: &All, code: &str) -> String {
    let sealed = format!("SELECT encode(sealed, 'hex') FROM email_codes WHERE id = '{code}'");
    let sealed = all.fixture.database.value(sealed).await;
    let sealed = (0..sealed.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(sealed.get(at..at + 2).unwrap(), 16).unwrap())
        .collect();
    let opened = open_digits(&all.ring, code.parse().unwrap(), sealed).unwrap();
    String::from_utf8(opened.digits().to_vec()).unwrap()
}

async fn types(all: &All, browser: &Browser, at: &str, code: &str, digits: &str) -> Page {
    let to = format!("{at}/new/{code}");
    let page = all.asks(browser, &to, None).await;
    let form = format!("form={}&code={digits}", field(&page.body, "form"));
    all.asks(browser, &to, Some(form)).await
}

/// Shows that an address is theirs, and gives the last page's address.
async fn shows(all: &All, browser: &Browser, at: &str, address: &str) -> String {
    let code = asks_for(all, browser, at, address).await;
    let digits = digits(all, &code).await;
    let typed = types(all, browser, at, &code, &digits).await;
    let to = location(&typed).to_owned();
    assert_eq!(to, format!("{at}/join/{code}"));
    to
}

/// Opens the last page, or presses its button when `form` is there.
pub async fn joins(all: &All, browser: &Browser, to: &str) -> Page {
    let page = all.asks(browser, to, None).await;
    if page.status != 200 {
        return page;
    }
    let form = format!("form={}&name=Kim+Lind", field(&page.body, "form"));
    all.asks(browser, to, Some(form)).await
}

async fn people(all: &All) -> String {
    all.fixture
        .database
        .value("SELECT count(*) FROM people")
        .await
}

async fn change(all: &All, sql: &str) {
    all.fixture.database.run(sql.to_owned()).await;
}

/// The link of an invitation, sent by the installation's mail server or passed on by hand.
pub async fn invited(all: &All, address: &str, by_mail: bool) -> String {
    invited_by(all, &all.by, address, by_mail).await
}

async fn invited_by(all: &All, by: &Acting, address: &str, by_mail: bool) -> String {
    let link = RandomToken::new(TokenKind::Invitation).unwrap();
    let new = NewInvitation {
        address: address.to_owned(),
        name: None,
        role: Role::Auditor,
        groups: Vec::new(),
        link: NewLink {
            hash: *link.hash().as_bytes(),
            letter: None,
            handed: false,
        },
    };
    let now = OffsetDateTime::now_utc();
    let made = all.fixture.store.invite(by, &new, None, now);
    made.await.unwrap();
    let by = format!(
        "UPDATE invitations SET by_mail = {by_mail}, letter_id = gen_random_uuid() WHERE address = '{address}'"
    );
    change(all, &by).await;
    format!("/invitation/{}", link.expose())
}

/// Goes from the page of an invitation to the other server and comes back, up to where that leads.
async fn comes_invited(all: &All, browser: &Browser, link: &str, subject: &str) -> (String, Page) {
    let page = all.asks(browser, link, None).await;
    let by = format!("{link}/by/{}", all.login.id);
    assert!(
        page.body.contains(&format!("{ISSUER}{by}\"")),
        "{}",
        page.body
    );
    goes_invited(all, browser, link, subject).await
}

async fn goes_invited(all: &All, browser: &Browser, link: &str, subject: &str) -> (String, Page) {
    let by = format!("{link}/by/{}", all.login.id);
    all.theirs.is(subject, "whoever@elsewhere.example");
    let out = all.asks(browser, &by, None).await;
    let token = link.rsplit('/').next().unwrap();
    assert!(!location(&out).contains(token));
    let there = all.asks(browser, location(&out), None).await;
    let query = all.there(location(&there));
    let came = all.returns(browser, &query).await;
    let at = location(&came).to_owned();
    (at.clone(), all.asks(browser, &at, None).await)
}

/// Refusal R60: what the other server says of an address brings nobody in. Somebody new shows one by our digits, is a
/// plain member then, and the account signs them in from there on.
#[tokio::test]
async fn somebody_new_shows_an_address_and_is_a_plain_member() {
    let all = start().await;
    let before = people(&all).await;
    let browser = stranger();
    let came = comes(&all, &browser, "kims", ADDRESS).await;
    let (at, page) = unknown(&all, &browser, &came).await;
    assert!(page.body.contains(&format!("{at}/new\"")), "{}", page.body);
    let heading = "<h1>Organization a does not know this People account yet</h1>";
    assert!(page.body.contains(heading), "{}", page.body);
    let page = all.asks(&browser, &format!("{at}/new"), None).await;
    assert!(page.body.contains(&format!("value=\"{ADDRESS}\"")));
    let thrown_away = sends(&all, &browser, &at, "kim@thrown-away.example").await;
    assert_eq!(thrown_away.status, 422, "{}", thrown_away.body);
    // Without digits, and with digits that were not typed.
    let page = all.asks(&browser, &format!("{at}/join"), None).await;
    assert_eq!(page.status, 410, "{}", page.body);
    let code = asks_for(&all, &browser, &at, NEW).await;
    let page = all.asks(&browser, &format!("{at}/join/{code}"), None).await;
    assert_eq!(page.status, 410, "{}", page.body);
    assert_eq!(people(&all).await, before);

    let right = digits(&all, &code).await;
    let wrong = if right == "000000" {
        "000001"
    } else {
        "000000"
    };
    let page = types(&all, &browser, &at, &code, wrong).await;
    assert_eq!(page.status, 403, "{}", page.body);
    let typed = types(&all, &browser, &at, &code, &right).await;
    let to = location(&typed).to_owned();
    let page = all.asks(&browser, &to, None).await;
    // Both sides, before the yes.
    for told in [
        NEW,
        ADDRESS,
        "<h1>Join Organization a</h1>",
        "signs you in at Organization a",
    ] {
        assert!(page.body.contains(told), "{told}: {}", page.body);
    }
    assert_eq!(people(&all).await, before);
    let done = joins(&all, &browser, &to).await;
    let kim = who(&all, &done).await.expect("a session");
    let is = format!(
        "SELECT concat_ws(' ', m.address, m.is_stranger, m.name,
            (SELECT count(*) FROM membership_roles r WHERE r.membership_id = m.id),
            (SELECT count(*) FROM person_emails e WHERE e.person_id = m.person_id
                AND e.address = '{NEW}' AND e.verified_at IS NOT NULL))
        FROM memberships m WHERE m.person_id = '{kim}'"
    );
    let is = all.fixture.database.value(is).await;
    assert!(is.starts_with(&format!("{NEW} t Kim Lind ")), "{is}");
    assert!(is.ends_with(" 1"), "{is}");
    assert_eq!(noted(&all, "joined_by_outside_login").await, "1");
    // And which account, as whoever connects one is told of.
    let account = "SELECT string_agg(details ->> 'address', ' ') FROM audit_log WHERE kind = 'outside_login_connected'";
    assert_eq!(all.fixture.database.value(account).await, ADDRESS);
    let came = comes(&all, &stranger(), "kims", "another@example.com").await;
    assert_eq!(who(&all, &came).await, Some(kim));
    // What waited is used up.
    let again = all.asks(&browser, &to, None).await;
    assert_eq!(again.status, 404, "{}", again.body);
}

/// Refusal R60: digits count for the browser and the account that they were asked for with, for an hour.
#[tokio::test]
async fn digits_bring_in_no_other_account_and_no_other_browser() {
    let all = start().await;
    let before = people(&all).await;
    let browser = stranger();
    // The account that comes later takes the place of the one before it in this browser.
    let mine = new(&all, &browser, "mine", ADDRESS).await;
    let to = shows(&all, &browser, &mine, NEW).await;
    let other = new(&all, &browser, "other", ADDRESS).await;
    let code = to.rsplit('/').next().unwrap();
    for (at, status) in [(&to, 404), (&format!("{other}/join/{code}"), 410)] {
        let page = joins(&all, &browser, at).await;
        assert_eq!(page.status, status, "{}", page.body);
    }
    // Digits of another browser's account, brought here by hand.
    let elsewhere = stranger();
    let theirs = new(&all, &elsewhere, "theirs", ADDRESS).await;
    let to = shows(&all, &elsewhere, &theirs, NEW).await;
    let code = to.rsplit('/').next().unwrap();
    let page = joins(&all, &browser, &format!("{other}/join/{code}")).await;
    assert_eq!(page.status, 410, "{}", page.body);
    let browser = elsewhere;
    let page = joins(&all, &stranger(), &to).await;
    assert_eq!(page.status, 404, "{}", page.body);
    let past =
        "UPDATE email_codes SET shown_until = now() - interval '1 minute' WHERE purpose = 'join'";
    change(&all, past).await;
    let page = joins(&all, &browser, &to).await;
    assert_eq!(page.status, 410, "{}", page.body);
    assert_eq!(
        (people(&all).await, connected(&all).await),
        (before, String::new())
    );
}

/// Refusal R60: until the digits are right each page is the same for an address that is known, was ended or is nobody's.
/// After that whoever is here signs in with what they have, and whoever has left is told so.
#[tokio::test]
async fn who_has_an_address_is_said_only_to_whoever_shows_it() {
    let all = start().await;
    let before = people(&all).await;
    let mut told = Vec::new();
    for (address, status, says) in [
        ("member-a@example.com", 409, "You sign in here already"),
        (
            "ended-a@example.com",
            409,
            "You cannot join with this address",
        ),
        ("nobody-a@example.com", 200, "Join Organization a"),
    ] {
        let browser = stranger();
        let at = new(&all, &browser, address, ADDRESS).await;
        let code = asks_for(&all, &browser, &at, address).await;
        let page = all.asks(&browser, &format!("{at}/new/{code}"), None).await;
        let id = at.rsplit('/').next().unwrap();
        let body = page.body.replace(id, "ID").replace(&code, "CODE");
        told.push(body.replace(&field(&page.body, "form"), "FORM"));
        let right = digits(&all, &code).await;
        let typed = types(&all, &browser, &at, &code, &right).await;
        let page = all.asks(&browser, location(&typed), None).await;
        assert_eq!(page.status, status, "{address}: {}", page.body);
        assert!(page.body.contains(says), "{address}: {}", page.body);
        assert!(!page.body.contains("member-a<"), "{}", page.body);
    }
    assert!(told.iter().all(|one| one == &told[0]), "{told:?}");
    assert_eq!(
        (people(&all).await, connected(&all).await),
        (before, String::new())
    );
}

/// Refusal R60: whoever was ended stays out by the account, with another address there and back, and also after the
/// login was removed and made again.
#[tokio::test]
async fn whoever_was_ended_does_not_join_as_somebody_new() {
    let all = start().await;
    let member = &all.fixture.a.member;
    let browser = all.signed_in(member.session).await;
    location(&connects(&all, &browser, "theirs").await);
    // It waits in a browser from before the end, and from before it was connected.
    let waits = stranger();
    let id = all.login.id;
    let hides = "UPDATE outside_people SET subject = subject || '-hidden'";
    change(&all, hides).await;
    let at = new(&all, &waits, "theirs", ADDRESS).await;
    let to = shows(&all, &waits, &at, NEW).await;
    change(
        &all,
        "UPDATE outside_people SET subject = 'theirs' WHERE subject = 'theirs-hidden'",
    )
    .await;
    let page = joins(&all, &waits, &to).await;
    assert_eq!(page.status, 409, "{}", page.body);
    let end = hallkeep_store::testing::end_membership;
    end(&all.fixture.store, &all.by, member.membership)
        .await
        .unwrap();
    let page = joins(&all, &waits, &to).await;
    assert_eq!(page.status, 403, "{}", page.body);
    for address in [NEW, ADDRESS] {
        let came = comes(&all, &stranger(), "theirs", address).await;
        assert_eq!(came.status, 403, "{}", came.body);
    }
    // As a login that was made again leaves the row: with the subject, and no login.
    let gone = format!("UPDATE outside_people SET login_id = NULL WHERE login_id = '{id}'");
    change(&all, &gone).await;
    let page = joins(&all, &waits, &to).await;
    assert_eq!(page.status, 403, "{}", page.body);
    // Another account, with the address that they had here.
    let browser = stranger();
    let at = new(&all, &browser, "another", ADDRESS).await;
    let to = shows(&all, &browser, &at, "member-a@example.com").await;
    let page = joins(&all, &browser, &to).await;
    assert_eq!(page.status, 409, "{}", page.body);
}

/// Refusal R60: whoever is signed in here while somebody else joins is named before the yes that signs them out.
#[tokio::test]
async fn the_last_page_names_whoever_is_signed_in_here() {
    let all = start().await;
    let admin = all.signed_in(all.fixture.a.admin.session).await;
    for (browser, is_told) in [(admin, true), (stranger(), false)] {
        let at = new(&all, &browser, "fresh", NEW).await;
        let to = shows(&all, &browser, &at, NEW).await;
        let page = all.asks(&browser, &to, None).await.body;
        assert!(page.contains("Nobody has joined yet."), "{page}");
        let told =
            "<b><bdi>admin-a</bdi></b> is signed in now, and is signed out here when you join";
        assert_eq!(page.contains(told), is_told, "{page}");
        assert_eq!(page.contains("signed out here"), is_told, "{page}");
    }
}

/// Refusal R60: the login and the rules are looked at again with each step, up to the last button.
#[tokio::test]
async fn a_login_that_changes_before_the_last_button_brings_nobody_in() {
    let all = start().await;
    let before = people(&all).await;
    let id = all.login.id;
    let was = all.login.client_id.clone().unwrap();
    let off = format!("UPDATE outside_logins SET disabled_at = now() WHERE id = '{id}'");
    let another = format!("UPDATE outside_logins SET client_id = 'another' WHERE id = '{id}'");
    let invited =
        format!("UPDATE outside_logins SET lets_in = 'here_or_invited' WHERE id = '{id}'");
    let rules = "UPDATE organizations SET rules = '{\"methods\": [\"passkey\"]}'".to_owned();
    for (sql, statuses) in [
        (off, [404, 404]),
        (another, [404, 404]),
        (invited, [403, 404]),
        (rules, [403, 403]),
    ] {
        let browser = stranger();
        let at = new(&all, &browser, "kims", ADDRESS).await;
        let to = shows(&all, &browser, &at, NEW).await;
        let page = all.asks(&browser, &to, None).await;
        let form = format!("form={}&name=Kim", field(&page.body, "form"));
        change(&all, &sql).await;
        let done = all.asks(&browser, &to, Some(form)).await;
        assert!(statuses.contains(&done.status), "{sql}: {}", done.body);
        assert_eq!(who(&all, &done).await, None, "{sql}");
        let as_it_was = format!(
            "UPDATE outside_logins SET disabled_at = NULL, client_id = '{was}', lets_in = 'everybody' WHERE id = '{id}'"
        );
        change(&all, &as_it_was).await;
        on(&all, id).await;
    }
    assert_eq!(
        (people(&all).await, connected(&all).await),
        (before, String::new())
    );
}

/// Refusal R60: where a login lets in only who is here or invited, and where no letter can be sent, nothing offers to
/// join and nothing joins.
#[tokio::test]
async fn nobody_new_joins_where_a_login_does_not_let_everybody_in() {
    for sends_mail in [true, false] {
        let all = All::start_where(sends_mail).await;
        on(&all, all.login.id).await;
        if !sends_mail {
            lets_in(&all, "everybody").await;
        }
        let browser = stranger();
        let came = comes(&all, &browser, "kims", ADDRESS).await;
        let (at, page) = unknown(&all, &browser, &came).await;
        assert!(!page.body.contains("I am new here"), "{}", page.body);
        for step in ["new", "join"] {
            let page = all.asks(&browser, &format!("{at}/{step}"), None).await;
            assert_eq!(page.status, 403, "{}", page.body);
        }
    }
}

/// Refusal R60: one account that joins fifty times at once is one person.
#[tokio::test]
async fn an_account_that_joins_many_times_at_once_is_one_person() {
    let all = std::sync::Arc::new(start().await);
    let before: u32 = people(&all).await.parse().unwrap();
    let browser = stranger();
    let at = new(&all, &browser, "kims", ADDRESS).await;
    let to = shows(&all, &browser, &at, NEW).await;
    let page = all.asks(&browser, &to, None).await;
    let form = format!("form={}&name=Kim", field(&page.body, "form"));
    let mut at_once = JoinSet::new();
    for _ in 0..50 {
        let (all, browser, to, form) = (all.clone(), browser.clone(), to.clone(), form.clone());
        at_once.spawn(async move {
            let done = all.asks(&browser, &to, Some(form)).await;
            who(&all, &done).await
        });
    }
    let done = at_once.join_all().await;
    assert_eq!(done.iter().flatten().count(), 1, "{done:?}");
    assert_eq!(people(&all).await, (before + 1).to_string());
    assert_eq!(noted(&all, "joined_by_outside_login").await, "1");
}

/// Refusal R60: the link of a letter has shown the address already, and one that was passed on by hand has not.
#[tokio::test]
async fn an_invitation_brings_in_whoever_comes_by_the_login() {
    let all = start().await;
    lets_in(&all, "here_or_invited").await;
    for by_mail in [true, false] {
        let address = format!("invited-{by_mail}@example.com");
        let link = invited(&all, &address, by_mail).await;
        let browser = stranger();
        // Whose it is, and where: whoever set it up chose what it is called.
        let page = all.asks(&browser, &link, None).await;
        let whose = "<small>At login.northwind.example, the login of Organization a</small>";
        assert!(page.body.contains(whose), "{}", page.body);
        let (at, page) = comes_invited(&all, &browser, &link, &address).await;
        let to = if by_mail {
            assert_eq!(location(&page), format!("{at}/join"));
            location(&page).to_owned()
        } else {
            assert_eq!(location(&page), format!("{at}/new"));
            let refused = joins(&all, &browser, &format!("{at}/join")).await;
            assert_eq!(refused.status, 410, "{}", refused.body);
            // Whatever address they send, the digits go to the one that was invited.
            let code = asks_for(&all, &browser, &at, NEW).await;
            let to = format!("SELECT address FROM email_codes WHERE id = '{code}'");
            assert_eq!(all.fixture.database.value(to).await, address);
            let right = digits(&all, &code).await;
            let typed = types(&all, &browser, &at, &code, &right).await;
            location(&typed).to_owned()
        };
        let page = all.asks(&browser, &to, None).await;
        assert!(page.body.contains("as an auditor"), "{}", page.body);
        let done = joins(&all, &browser, &to).await;
        assert_eq!(location(&done), format!("{ISSUER}/"));
        let person = who(&all, &done).await.expect("a session");
        let is = format!(
            "SELECT concat_ws(' ', address, is_stranger) FROM memberships WHERE person_id = '{person}'"
        );
        assert_eq!(all.fixture.database.value(is).await, format!("{address} f"));
        let used = all.asks(&stranger(), &link, None).await;
        assert_ne!(used.status, 200, "{}", used.body);
    }
    assert_eq!(noted(&all, "joined_by_outside_login").await, "0");
}

/// Whoever is known and has an invitation signs in once, and is not sent round to where somebody new joins.
#[tokio::test]
async fn whoever_is_known_and_invited_joins_as_who_they_are() {
    let all = start().await;
    let member = &all.fixture.b.member;
    let address = format!(
        "SELECT address FROM person_emails WHERE person_id = '{}' AND verified_at IS NOT NULL LIMIT 1",
        member.person.as_uuid()
    );
    let address = all.fixture.database.value(address).await;
    let link = invited(&all, &address, true).await;
    let browser = stranger();
    // The page behind the link has them sign in. They were nobody yet when they opened it.
    let (at, page) = goes_invited(&all, &browser, &link, "theirs").await;
    let page = joins(&all, &browser, location(&page)).await;
    assert_eq!(page.status, 409, "{}", page.body);
    assert!(page.body.contains("You sign in here already"));
    let form = format!("form={}", field(&page.body, "form"));
    let sign_in = format!("{at}/sign-in");
    let sent = all.asks(&browser, &sign_in, Some(form)).await;
    let request = location(&sent).split_once("request=").unwrap().1;
    let signed_in = Browser {
        session: all.signed_in(member.session).await.session,
        ..browser
    };
    let back = format!("{at}?request={request}");
    let page = all.asks(&signed_in, &back, None).await;
    let to = location(&page);
    assert!(
        to.starts_with(&format!("{ISSUER}/invitation?request=")),
        "{to}"
    );
    let mut page = all.asks(&signed_in, to, None).await;
    if page.status == 303 {
        page = all.asks(&signed_in, location(&page), None).await;
    }
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(page.body.contains("Join Organization a"), "{}", page.body);
}

fn form_of(page: &Page) -> String {
    format!("form={}", field(&page.body, "form"))
}

/// Somebody who joined by the login with `kims` and nothing else, and was ended. Gives who they are.
async fn ended(all: &All, takes_codes: bool) -> Option<String> {
    let methods = if takes_codes { r#", "email_code""# } else { "" };
    let rules = format!(
        r#"UPDATE organizations SET rules = '{{"methods": ["passkey", "outside_login"{methods}], "second_step": false}}'"#
    );
    change(all, &rules).await;
    let browser = stranger();
    let at = new(all, &browser, "kims", ADDRESS).await;
    let to = shows(all, &browser, &at, NEW).await;
    let kim = who(all, &joins(all, &browser, &to).await).await;
    let member = format!("SELECT id FROM memberships WHERE address = '{NEW}'");
    let member = all.fixture.database.value(member).await.parse().unwrap();
    let member = hallkeep_core::MembershipId::from_uuid(member);
    let end = hallkeep_store::testing::end_membership;
    end(&all.fixture.store, &all.by, member).await.unwrap();
    kim
}

/// Whoever had nothing but the login, was ended and is invited again opens the invitation with it and is who they
/// were. By a link that was passed on by hand they show the
/// address first.
#[tokio::test]
async fn whoever_is_invited_back_opens_the_invitation_with_their_account() {
    for by_mail in [true, false] {
        let all = start().await;
        let kim = ended(&all, false).await;
        let came = comes(&all, &stranger(), "kims", ADDRESS).await;
        assert_eq!(came.status, 403, "{}", came.body);
        let says = "Join with People";
        assert!(came.body.contains(says), "{}", came.body);

        let link = invited(&all, NEW, by_mail).await;
        let browser = stranger();
        let page = all.asks(&browser, &link, None).await;
        assert!(page.body.contains("If that was you"), "{}", page.body);
        assert!(page.body.contains(says), "{}", page.body);
        let (at, page) = comes_invited(&all, &browser, &link, "kims").await;
        let to = if by_mail {
            location(&page).to_owned()
        } else {
            shows(&all, &browser, &at, NEW).await
        };
        let page = all.asks(&browser, &to, None).await;
        assert_eq!(page.status, 200, "{}", page.body);
        assert!(
            page.body.contains("come back as who you were"),
            "{}",
            page.body
        );
        assert!(!page.body.contains("Your name"), "{}", page.body);
        let before = people(&all).await;
        let form = form_of(&page);
        let done = all.asks(&browser, &to, Some(form)).await;
        assert_eq!(who(&all, &done).await, kim, "{}", done.body);
        assert_eq!(people(&all).await, before);
        let is = format!(
            "SELECT string_agg(r.key || ' ' || m.name, ',') FROM memberships m
            JOIN membership_roles mr ON mr.membership_id = m.id JOIN roles r ON r.id = mr.role_id
            WHERE m.address = '{NEW}' AND m.ended_at IS NULL"
        );
        assert_eq!(all.fixture.database.value(is).await, "auditor Kim Lind");
        // And from then on without an invitation.
        let again = comes(&all, &stranger(), "kims", ADDRESS).await;
        assert_eq!(who(&all, &again).await, kim, "{}", again.body);
    }
}

/// The same by the way there that the invitation's own "Sign in to join" begins, which names the request and no link.
#[tokio::test]
async fn whoever_is_invited_back_comes_in_by_the_request_of_a_sign_in_too() {
    let all = start().await;
    let kim = ended(&all, false).await;
    let link = invited(&all, NEW, true).await;
    let browser = stranger();
    let page = all.asks(&browser, &link, None).await;
    let sent = format!("{link}/sign-in");
    let sent = all.asks(&browser, &sent, Some(form_of(&page))).await;
    let (_, request) = location(&sent).split_once("request=").unwrap();
    all.theirs.is("kims", ADDRESS);
    let out = format!("{}?request={request}", way(all.login.id));
    let query = leaves_by(&all, &browser, &out).await;
    let came = all.returns(&browser, &query).await;
    assert_eq!(came.status, 303, "{}", came.body);
    let page = all.asks(&browser, location(&came), None).await;
    let to = location(&page).to_owned();
    let page = all.asks(&browser, &to, None).await;
    assert_eq!(page.status, 200, "{}", page.body);
    let done = all.asks(&browser, &to, Some(form_of(&page))).await;
    assert_eq!(who(&all, &done).await, kim, "{}", done.body);
}

/// Refusal R60: an invitation that is not for them, or that is over, brings back nobody by their account. The page says
/// what does, and that works: as who they were by a code to their address, where somebody here takes codes, and as
/// somebody new by the link anywhere.
#[tokio::test]
async fn whoever_is_not_brought_back_by_the_account_reads_what_does_it() {
    for takes_codes in [true, false] {
        let all = start().await;
        let kim = ended(&all, takes_codes).await;
        let link = invited(&all, "robin@example.com", true).await;
        let browser = stranger();
        let (_, page) = goes_invited(&all, &browser, &link, "kims").await;
        let to = location(&page).to_owned();
        let page = all.asks(&browser, &to, None).await;
        assert_eq!(page.status, 403, "{}", page.body);
        let done = all.asks(&browser, &to, Some("form=".to_owned())).await;
        assert!(done.status >= 400, "{}", done.body);
        let says = "ask an admin there to invite you at the address that you had there";
        assert!(page.body.contains(says), "{}", page.body);
        let by_code = " or by a code to your email address";
        assert_eq!(page.body.contains(by_code), takes_codes, "{}", page.body);
        // An admin finds it in the log by the number on the page.
        let number = "SELECT reference FROM audit_log WHERE kind = 'outside_login_refused' ORDER BY id DESC LIMIT 1";
        let number = all.fixture.database.value(number).await;
        assert!(page.body.contains(&number), "{number}: {}", page.body);

        let link = invited(&all, NEW, true).await;
        let browser = stranger();
        let page = all.asks(&browser, &link, None).await;
        let says = "I am new here, or cannot sign in that way any more";
        let new = format!("{link}?new\">{says}</a>");
        assert!(page.body.contains(&new), "{}", page.body);
        let new = all.asks(&browser, &format!("{link}?new"), None).await;
        assert!(new.body.contains("Make your passkey"), "{}", new.body);

        // What the first button leads to has no outside login, and a code only where somebody here takes one.
        let sent = format!("{link}/sign-in");
        let sent = all.asks(&browser, &sent, Some(form_of(&page))).await;
        let page = all.asks(&browser, location(&sent), None).await;
        assert!(!page.body.contains("/outside/go/"), "{}", page.body);
        let offers = page.body.contains("/sign-in/code?");
        assert_eq!(offers, takes_codes, "{}", page.body);
        let (_, request) = location(&sent).split_once("request=").unwrap();
        if takes_codes {
            let form = format!("{}&request={request}&address={NEW}", form_of(&page));
            let asked = all.asks(&browser, "/sign-in/code", Some(form)).await;
            let (to, _) = location(&asked).split_once('?').unwrap();
            // The letter is written by a job.
            let right = digits(&all, to.rsplit('/').next().unwrap()).await;
            let form = format!("{}&request={request}&code={right}", form_of(&page));
            let shown = all.asks(&browser, to, Some(form)).await;
            assert_eq!(who(&all, &shown).await, kim, "{}", shown.body);
        }

        // Taken back while they were on their way there.
        let browser = stranger();
        let out = format!("{link}/by/{}", all.login.id);
        let out = all.asks(&browser, &out, None).await;
        all.theirs.is("kims", ADDRESS);
        let query = leaves_by(&all, &browser, location(&out)).await;
        change(&all, "UPDATE invitations SET revoked_at = now()").await;
        let came = all.returns(&browser, &query).await;
        assert!(came.status >= 400, "{}: {}", came.status, came.body);
        let is_out = format!(
            "SELECT count(*) FROM memberships WHERE address = '{NEW}' AND ended_at IS NULL"
        );
        assert_eq!(all.fixture.database.value(is_out).await, "0");
    }
}

/// Refusal R60: what the page tells them to choose is on the page of the invitation that they have, also where it is to
/// another address than they had, and whatever else is taken.
#[tokio::test]
async fn whoever_is_turned_away_reads_of_what_the_invitation_has() {
    for other in ["passkey", "password"] {
        let all = start().await;
        ended(&all, false).await;
        let rules = format!(
            r#"UPDATE organizations SET rules = '{{"methods": ["{other}", "outside_login"], "second_step": false}}'"#
        );
        change(&all, &rules).await;
        let link = invited(&all, "kim.new@example.com", true).await;
        let browser = stranger();
        let invitation = all.asks(&browser, &link, None).await.body;
        let (_, page) = goes_invited(&all, &browser, &link, "kims").await;
        let page = all.asks(&browser, location(&page), None).await;
        assert_eq!(page.status, 403, "{}", page.body);
        for (told, there) in [
            ("I am new here", "I am new here"),
            ("make a passkey", "Make your passkey"),
        ] {
            let is_so = !page.body.contains(told) || invitation.contains(there);
            assert!(is_so, "{other}: {}\n{invitation}", page.body);
        }
        assert!(
            page.body
                .contains("invite you at the address that you had there"),
            "{}",
            page.body
        );
    }
}

/// Where nothing but the login is taken, whoever does not come back by their account joins by another one, as the page
/// says.
#[tokio::test]
async fn where_only_the_login_is_taken_another_account_joins_as_somebody_new() {
    let all = start().await;
    let kim = ended(&all, false).await;
    let only = r#"UPDATE organizations SET rules = '{"methods": ["outside_login"]}'"#;
    change(&all, only).await;
    let link = invited(&all, "kim.new@example.com", true).await;
    let browser = stranger();
    let (_, page) = goes_invited(&all, &browser, &link, "kims").await;
    let page = all.asks(&browser, location(&page), None).await;
    assert_eq!(page.status, 403, "{}", page.body);
    for says in [
        "use another People account",
        "an admin there can change that",
    ] {
        assert!(page.body.contains(says), "{says}: {}", page.body);
    }
    let (_, page) = goes_invited(&all, &browser, &link, "kims-other").await;
    let to = location(&page).to_owned();
    let is = who(&all, &joins(&all, &browser, &to).await).await;
    assert!(is.is_some() && is != kim, "{is:?}");
}

/// Refusal R60: an invitation counts at its own organization's login, once, and not after it was taken back.
#[tokio::test]
async fn an_invitation_that_is_over_brings_nobody_in() {
    let all = start().await;
    lets_in(&all, "here_or_invited").await;
    let link = invited(&all, "invited-1@example.com", true).await;
    let browser = stranger();
    let (_, page) = comes_invited(&all, &browser, &link, "kims").await;
    let to = location(&page).to_owned();
    let page = all.asks(&browser, &to, None).await;
    let form = format!("form={}&name=Kim", field(&page.body, "form"));
    change(
        &all,
        "UPDATE invitations SET expires_at = now() - interval '1 minute'",
    )
    .await;
    let done = all.asks(&browser, &to, Some(form)).await;
    assert_eq!(done.status, 404, "{}", done.body);
    assert_eq!(connected(&all).await, "");
    // One to another organization brings nobody in here, by this one's login.
    let theirs = Acting::operator(all.fixture.b.organization);
    let takes_it =
        "UPDATE organizations SET rules = '{\"methods\": [\"passkey\", \"outside_login\"]}'";
    change(&all, takes_it).await;
    let link = invited_by(&all, &theirs, "invited-2@example.com", true).await;
    let browser = stranger();
    let out = format!("{link}/by/{}", all.login.id);
    let out = all.asks(&browser, &out, None).await;
    let there = all.asks(&browser, location(&out), None).await;
    let query = all.there(location(&there));
    let came = all.returns(&browser, &query).await;
    let (at, page) = unknown(&all, &browser, &came).await;
    assert!(page.body.contains("I sign in here already"));
    let page = all.asks(&browser, &format!("{at}/join"), None).await;
    assert_eq!(page.status, 403, "{}", page.body);
}

/// An open invitation is taken in place of joining beside it, once its address was shown.
#[tokio::test]
async fn an_open_invitation_is_taken_with_the_digits() {
    let all = start().await;
    invited(&all, NEW, false).await;
    let browser = stranger();
    let at = new(&all, &browser, "kims", ADDRESS).await;
    let to = shows(&all, &browser, &at, NEW).await;
    let page = all.asks(&browser, &to, None).await;
    assert!(page.body.contains("as an auditor"), "{}", page.body);
    // With a first name that is too long, the cursor is there and not in the name that is right.
    let form = field(&page.body, "form");
    let long = format!("form={form}&name=Kim+Lind&given_name={}", "a".repeat(201));
    let wrong = all.asks(&browser, &to, Some(long)).await;
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    let marked = wrong.body.split(" data-focus").count() - 1;
    let (before, _) = wrong.body.split_once(" data-focus").unwrap();
    let (_, field) = before.rsplit_once("<input ").unwrap();
    assert!(
        marked == 1 && field.contains("name=\"given_name\""),
        "{field}"
    );
    let done = joins(&all, &browser, &to).await;
    assert!(who(&all, &done).await.is_some(), "{}", done.body);
    assert_eq!(noted(&all, "invitation_accepted").await, "1");
    assert_eq!(noted(&all, "outside_login_connected").await, "1");
    assert_eq!(noted(&all, "joined_by_outside_login").await, "0");
}

/// Where an app signs people up into the organization, its domains hold for whoever comes by the login.
#[tokio::test]
async fn the_domains_of_an_app_hold_for_whoever_comes_by_a_login() {
    let all = start().await;
    let a = &all.fixture.a;
    let of = a.organization;
    let opens = format!(
        "DELETE FROM sign_ups WHERE organization_id = '{of}';
        INSERT INTO sign_ups (organization_id, app_id, into_organization_id, on_since, domains)
        SELECT '{of}', id, '{of}', now(), '{{northwind.example}}' FROM apps WHERE organization_id = '{of}' LIMIT 1"
    );
    change(&all, &opens).await;
    for (address, status) in [("kim@elsewhere.example", 403), (NEW, 303)] {
        let browser = stranger();
        let at = new(&all, &browser, address, ADDRESS).await;
        let to = shows(&all, &browser, &at, address).await;
        let done = joins(&all, &browser, &to).await;
        assert_eq!(done.status, status, "{address}: {}", done.body);
    }
}

/// Whoever was on the way to an app goes on to it once they have joined.
#[tokio::test]
async fn joining_by_a_login_leads_on_to_the_app() {
    let all = start().await;
    let browser = stranger();
    let kept = on_the_way(&all, &browser).await;
    all.theirs.is("kims", ADDRESS);
    let by = format!("{}?request={kept}", way(all.login.id));
    let query = leaves_by(&all, &browser, &by).await;
    let came = all.returns(&browser, &query).await;
    let at = location(&came).to_owned();
    let to = shows(&all, &browser, &at, NEW).await;
    let done = joins(&all, &browser, &to).await;
    assert_eq!(done.status, 200, "{}", done.body);
    let going = format!("content=\"0;url={ISSUER}/oauth/authorize?request={kept}\"");
    assert!(done.body.contains(&going), "{}", done.body);
    assert!(who(&all, &done).await.is_some());
}
