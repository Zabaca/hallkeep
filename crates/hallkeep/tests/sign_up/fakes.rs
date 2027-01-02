//! Signing up many times, as a script does and as an office does on the same morning (ticket 41, part 3).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::time::sleep;

use crate::known::press;
use crate::support::{Browser, Page};
use crate::{KIM, Place, THERE};

const FROM_HERE: &str = "Many are signing up from where you are";
const LETTERS: &str = "SELECT count(*) FROM jobs WHERE kind = 'send_code'";
/// How many belong there.
const IN: &str =
    "SELECT count(*) FROM memberships m JOIN organizations o ON o.id = m.organization_id
    WHERE o.title = 'Customers of Notes'";

impl Place {
    /// The same with these settings of the operator.
    async fn set(settings: &[(&'static str, &'static str)]) -> Self {
        let mut place = Self::open().await;
        place.server.stop();
        place.server.settings = settings.to_vec();
        place.server.start_again();
        place.owner.base.clone_from(&place.server.base);
        place
    }

    /// What the page to sign up says to this address.
    async fn asks_with(&self, browser: &mut Browser, to: &str, address: &str) -> Page {
        browser.fill_in(to, &[("address", address)]).await
    }

    /// Signs up as somebody new, and says whether the app opens then.
    async fn gets_in(&self, address: &str) -> bool {
        let mut browser = self.server.browser();
        let name = self.to_the_name(&mut browser, address, 0).await;
        let page = browser.fill_in(&name, &[("name", "Sam Ito")]).await;
        Self::is_opened(&mut browser, &page.onward()).await
    }
}

/// Refusal: whoever has a domain has any number of addresses there and reads all their mail, so typing the digits
/// makes no room for more. Somebody beside them, behind the same address, gets in all the while.
#[tokio::test(flavor = "multi_thread")]
async fn a_script_with_200_addresses_is_slowed_and_whoever_is_beside_it_gets_in() {
    let mut place = Place::open().await;
    place.with_letters_at_once(50);
    let mut script = place.server.browser();
    let to = place.signs_up(&mut script).await;
    let (mut sent, mut held) = (Vec::new(), Vec::new());
    for n in 0..200 {
        // Whatever stands before the domain that was bought.
        let address = format!("a{n}@m{n}.bot.example");
        let page = place.asks_with(&mut script, &to, &address).await;
        match page.status {
            303 => sent.push((address, page.onward())),
            429 => held.push(page),
            _ => panic!("{address}: {}", page.body),
        }
    }
    assert_eq!((sent.len(), held.len()), (120, 80));
    // The letters to a domain of their own do not come back with their digits, and another setting is about them.
    let logged = place.server.logged().await;
    assert!(
        logged.contains("HALLKEEP_SIGN_UP_SHARED_DOMAINS"),
        "{logged}"
    );
    assert!(!logged.contains("bot.example"), "{logged}");
    for page in &held {
        assert!(page.body.contains(FROM_HERE), "{}", page.body);
        let wait: u32 = page.header("retry-after").parse().unwrap();
        assert!((1..=600).contains(&wait), "{wait}");
    }
    assert_eq!(place.value(LETTERS).await, "120");
    for (address, digits_at) in &sent[..10] {
        let digits = place.digits(address, 0).await;
        let name = script.fill_in(digits_at, &[("code", &digits)]).await;
        assert!(name.onward().contains("/name?"));
    }
    let page = place.asks_with(&mut script, &to, "more@bot.example").await;
    assert_eq!(page.status, 429, "{}", page.body);

    assert!(place.gets_in("sam@example.com").await);
    assert_eq!(place.value(THERE).await, "sam@example.com true");
}

/// Behind one address and with one domain, eight at the same moment. One in five does not find the first letter
/// and asks for another.
#[tokio::test(flavor = "multi_thread")]
async fn an_office_of_100_people_signs_up_on_the_same_morning() {
    let mut place = Place::open().await;
    place.with_letters_at_once(50);
    let place = std::sync::Arc::new(place);
    let busy = std::sync::Arc::new(AtomicUsize::new(0));
    let mut all = JoinSet::new();
    for desk in 0..8 {
        let (place, busy) = (place.clone(), busy.clone());
        all.spawn(async move {
            for n in (0..100).filter(|n| n % 8 == desk) {
                let address = format!("person{n}@office.example");
                let mut browser = place.server.browser();
                browser.when_busy = Some(busy.clone());
                let mut to = place.asks(&mut browser, &address).await;
                let asks_twice = n % 5 == 0;
                if asks_twice {
                    place.letter(&address, 0).await;
                    to = place.asks(&mut browser, &address).await;
                }
                let digits = place.digits(&address, usize::from(asks_twice)).await;
                let name = browser.fill_in(&to, &[("code", &digits)]).await.onward();
                let mut page = browser.fill_in(&name, &[("name", "Sam Ito")]).await;
                // Five in a second is more than one network has at the last button. They do what the page says.
                for _ in 0..20 {
                    if page.status != 429 {
                        break;
                    }
                    assert!(page.body.contains("Try again in a moment"), "{}", page.body);
                    sleep(Duration::from_secs(1)).await;
                    page = browser.fill_in(&name, &[("name", "Sam Ito")]).await;
                }
                let is_in = Place::is_opened(&mut browser, &page.onward()).await;
                assert!(is_in, "{address}");
            }
        });
    }
    while let Some(desk) = all.join_next().await {
        desk.unwrap();
    }
    // The machines that CI is set on have been green without one of them being told so, so there still none is.
    let told = busy.load(Ordering::Relaxed);
    println!("told that it was busy: {told} times");
    assert!(
        told == 0 || std::env::var_os("CI").is_none(),
        "told that it was busy {told} times"
    );
    // The invitation of the first owner is no membership yet.
    assert_eq!(place.value(IN).await, "100");
}

/// Refusal: whoever reads one mailbox is not any number of people, however they write its address. Right digits give
/// back what its letters counted for, and a mail service has no limit as a domain. Whoever does not get in, is
/// invited or has another mailbox there costs it nothing.
#[tokio::test]
async fn one_mailbox_does_not_make_any_number_of_people() {
    const SAYS: &str = "Several people have signed up with this mailbox";
    let mut place = Place::open().await;
    place.with_letters_at_once(50);
    for address in [
        "robin@gmail.com",
        "r.obin@gmail.com",
        "robin+2@gmail.com",
        "ro.bin+3@googlemail.com",
        "Robin+4@gmail.com",
    ] {
        assert!(place.gets_in(address).await, "{address}");
    }
    let mut robin = place.server.browser();
    let address = "robin+5@gmail.com";
    let name = place.to_the_name(&mut robin, address, 0).await;
    let held = robin.fill_in(&name, &[("name", "Robin")]).await;
    assert_eq!(held.status, 429, "{}", held.body);
    assert!(held.body.contains(SAYS), "{}", held.body);
    assert!(held.body.contains("in 24 hours"), "{}", held.body);
    assert_eq!(place.value(IN).await, "5");
    assert!(place.gets_in("kim@gmail.com").await);

    let invited = "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, created_at, expires_at)
        SELECT gen_random_uuid(), o.id, 'robin+5@gmail.com', r.id, sha256('robin'::bytea), now(), now() + interval '7 days'
        FROM organizations o JOIN roles r ON r.organization_id = o.id AND r.key = 'member' AND r.app_id IS NULL
        WHERE o.title = 'Customers of Notes'";
    let alone = format!("SET session_replication_role = replica; {invited}");
    place.run(&alone).await;
    let page = robin.fill_in(&name, &[("name", "Robin")]).await;
    assert!(Place::is_opened(&mut robin, &page.onward()).await);
}

/// Refusal: however many strangers sign up, whoever signs in has three of four places for letters. So the letter of a
/// sign-up is marked as one, and whatever sends them goes by that. One letter goes each second here.
#[tokio::test(flavor = "multi_thread")]
async fn letters_to_strangers_hold_up_nobody_who_signs_in() {
    const STRANGERS: usize = 30;
    let mut place = Place::open().await;
    place.with_letters_at_once(2);
    let mut browser = place.server.browser();
    let to = place.signs_up(&mut browser).await;
    for n in 0..STRANGERS {
        let address = format!("stranger{n}@example.com");
        let page = place.asks_with(&mut browser, &to, &address).await;
        assert_eq!(page.status, 303, "{}", page.body);
    }
    let code = [("address", crate::OPS)];
    let page = browser.fill_in("/sign-in/code", &code).await;
    assert_eq!(page.status, 303, "{}", page.body);
    let left = async |marked: &str| {
        let of = "SELECT count(*) FROM jobs WHERE kind = 'send_code' AND done_at IS NULL";
        let left = place.value(&format!("{of} AND {marked}")).await;
        left.parse::<usize>().unwrap()
    };
    let is_marked = "data @> '{\"signs_up\": true}'";
    for _ in 0..1000 {
        if left(&format!("NOT {is_marked}")).await == 0 {
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }
    let waiting = left(is_marked).await;
    assert!(waiting >= 10, "only {waiting} strangers still wait");
}

/// Of most numbers a day has no whole part, and one that the program takes at its start has to work.
#[tokio::test]
async fn letters_go_out_with_any_number_that_an_operator_says() {
    for letters in ["1", "700", "100000"] {
        let place = Place::set(&[("HALLKEEP_SIGN_UP_LETTERS_A_DAY", letters)]).await;
        let mut browser = place.server.browser();
        let to = place.signs_up(&mut browser).await;
        let page = place.asks_with(&mut browser, &to, KIM).await;
        assert_eq!(page.status, 303, "{letters}: {}", page.body);
    }
}

/// Refusal: what nobody answered from one network at one app has an end, whatever the domains. Digits that are
/// typed make room again. The number is an eighth of what the operator says for each app.
#[tokio::test]
async fn one_network_has_a_share_of_the_letters_of_an_app() {
    let place = Place::set(&[("HALLKEEP_SIGN_UP_LETTERS_A_DAY", "16")]).await;
    let mut browser = place.server.browser();
    let to = place.signs_up(&mut browser).await;
    let first = place
        .asks_with(&mut browser, &to, "a@one.example")
        .await
        .onward();
    let more = async |browser: &mut Browser, address: &str| {
        let page = place.asks_with(browser, &to, address).await;
        assert!(
            page.status == 303 || page.body.contains(FROM_HERE),
            "{}",
            page.body
        );
        page.status == 303
    };
    assert!(more(&mut browser, "b@two.example").await);
    let mut other = browser.clone();
    place.server.logged().await;
    // Two letters wait for their digits, and there is room as soon as one of them is answered. Without that it is
    // fifteen hours.
    for address in ["c@three.example", "c@four.example"] {
        let held = place.asks_with(&mut other, &to, address).await;
        assert!(held.body.contains("in 2 minutes"), "{}", held.body);
        assert_eq!(held.header("retry-after"), "120");
    }
    // Whoever runs it reads so while it happens, once, with what to set and nobody's address.
    let logged = place.server.logged().await;
    let said: Vec<_> = logged
        .lines()
        .filter(|line| line.contains("sign_up_letters_used_up"))
        .collect();
    assert_eq!(said.len(), 1, "{logged}");
    assert!(
        said[0].contains("HALLKEEP_SIGN_UP_LETTERS_A_DAY"),
        "{said:?}"
    );
    for private in ["@", ".example", "127.0.0.1"] {
        assert!(!said[0].contains(private), "{said:?}");
    }
    let digits = place.digits("a@one.example", 0).await;
    browser.fill_in(&first, &[("code", &digits)]).await.onward();
    // What this copy of the program remembers of a refusal.
    sleep(Duration::from_secs(11)).await;
    assert!(more(&mut other, "c@three.example").await);
    assert!(!more(&mut other, "d@four.example").await);
    assert_eq!(place.value(LETTERS).await, "3");
}

/// Refusal: an address of the operator's list, before anybody looks whether it is known, and with no letter. It says
/// nothing about where letters to it go: some on the list pass them on.
#[tokio::test]
async fn nobody_signs_up_with_an_address_that_is_thrown_away_where_the_operator_says_so() {
    const SAYS: &str = "This address is of a kind that is given up soon";
    let place = Place::set(&[(
        "HALLKEEP_SIGN_UP_THROWAWAY_DOMAINS",
        "*,bad.example,!yopmail.com",
    )])
    .await;
    place
        .run(
            "SET session_replication_role = replica;
            UPDATE person_emails SET address = 'known@bad.example', verified_at = now()",
        )
        .await;
    let mut browser = place.server.browser();
    let to = place.signs_up(&mut browser).await;
    let mut pages = Vec::new();
    for address in [
        "known@bad.example",
        "nobody@bad.example",
        "Sam@A.Bad.Example",
        "sam@mailinator.com",
    ] {
        let page = place.asks_with(&mut browser, &to, address).await;
        assert_eq!(page.status, 422, "{address}: {}", page.body);
        assert!(page.body.contains(SAYS), "{}", page.body);
        // They mend it where they typed it.
        assert!(page.body.contains(&format!("value=\"{address}\"")));
        pages.push(page.body.replace(address, "ADDRESS"));
    }
    pages.dedup();
    assert_eq!(pages.len(), 1, "{pages:?}");
    assert_eq!(place.value(LETTERS).await, "0");
    let counted = "SELECT count(*) FROM tries WHERE kind LIKE 'sign_up%'";
    assert_eq!(place.value(counted).await, "0");
    for address in ["sam@yopmail.com", KIM] {
        assert!(place.gets_in(address).await, "{address}");
    }

    // Without the setting, which is how it comes, nobody is turned away.
    let place = Place::open().await;
    assert!(place.gets_in("sam@mailinator.com").await);
}

/// The same for whoever is signed in and gives an address of theirs. An invitation goes before it: an admin has
/// chosen that address.
#[tokio::test]
async fn whoever_is_signed_in_signs_up_with_no_address_that_is_thrown_away() {
    let mut place = Place::with_robin().await;
    place.server.stop();
    place.server.settings = vec![("HALLKEEP_SIGN_UP_THROWAWAY_DOMAINS", "example.com")];
    place.server.start_again();
    place.owner.base.clone_from(&place.server.base);
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    assert_eq!(page.status, 422, "{}", page.body);
    assert!(page.body.contains("given up soon"), "{}", page.body);
    let invited = "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, created_at, expires_at)
        SELECT gen_random_uuid(), o.id, 'robin@example.com', r.id, sha256('robin'::bytea), now(), now() + interval '7 days'
        FROM organizations o JOIN roles r ON r.organization_id = o.id AND r.key = 'member' AND r.app_id IS NULL
        WHERE o.title = 'Customers of Notes'";
    place
        .run(&format!(
            "SET session_replication_role = replica; {invited}"
        ))
        .await;
    let page = place.owner.get(&to).await;
    assert!(page.body.contains("as Robin Vega?"), "{}", page.body);
    let on = press(&mut place.owner, &page, |_| true).await.onward();
    assert!(Place::is_opened(&mut place.owner, &on).await, "{on}");
}

/// Refusal: a domain has so many who sign up, from wherever they come, and it is counted when they are signed up:
/// asking for letters uses up nothing of a company's. Whoever waits has lost nothing, and whoever is invited, has
/// another domain or is with a large mail service does not wait.
#[tokio::test]
async fn so_many_sign_up_with_addresses_at_one_domain() {
    const SAYS: &str = "Many are signing up with addresses like yours";
    let mut place = Place::with_robin().await;
    let counted = "SELECT count(*) FROM tries WHERE kind = 'sign_up_of_domain'";
    let mut late = place.server.browser();
    let name = place.to_the_name(&mut late, "late@example.com", 0).await;
    assert_eq!(place.value(counted).await, "0");
    assert!(place.gets_in("first@a.example.com").await);
    // By network and for everybody.
    assert_eq!(place.value(counted).await, "2");
    place
        .run(
            "UPDATE tries SET held_until = now() + interval '9 minutes 30 seconds'
            WHERE kind = 'sign_up_of_domain'",
        )
        .await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    for held in [
        late.fill_in(&name, &[("name", "Late")]).await,
        press(&mut place.owner, &page, |_| true).await,
    ] {
        assert_eq!(held.status, 429, "{}", held.body);
        assert!(held.body.contains(SAYS), "{}", held.body);
        assert!(held.body.contains("in 10 minutes"), "{}", held.body);
    }
    assert_eq!(place.value(IN).await, "1");
    for address in [crate::OPS, "sam@another.example", "sam@gmail.com"] {
        let before = usize::from(address == crate::OPS);
        let mut there = place.server.browser();
        let name = place.to_the_name(&mut there, address, before).await;
        let page = there.fill_in(&name, &[("name", "Sam Ito")]).await;
        let is_in = Place::is_opened(&mut there, &page.onward()).await;
        assert!(is_in, "{address}");
    }

    place
        .run("DELETE FROM tries WHERE kind = 'sign_up_of_domain'")
        .await;
    place.server.start_again();
    late.base.clone_from(&place.server.base);
    let page = late.fill_in(&name, &[("name", "Late")]).await;
    assert!(Place::is_opened(&mut late, &page.onward()).await);
}
