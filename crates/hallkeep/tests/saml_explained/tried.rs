//! Trying an app with SAML: all of a sign-in but what comes of it (ticket 32f).

use super::super::support::helper::everything;
use super::*;
use hallkeep_store::testing::without_tokens;

/// Something that was signed, or that was made only to be measured (dated 1970), as it is or as it is sent.
const SIGNED: [&str; 6] = [
    "SignatureValue",
    "DigestValue",
    "PHNhbWw",
    "PD94bWwg",
    "1970-01-01",
    "_0101010101",
];

fn has_nothing_signed(text: &str) {
    for part in SIGNED {
        assert!(!text.contains(part), "{part}: {text}");
    }
}

/// What would let somebody in somewhere, or bring them to the app.
fn has_no_answer(page: &Page) {
    has_nothing_signed(&page.body);
    has_nothing_signed(&format!("{:?}", page.headers));
    for part in [
        "SAMLResponse",
        "<form",
        "Signature",
        "PHNhbWw",
        "saml2",
        "href=\"https://wiki",
        "_hallkeep_",
    ] {
        assert!(!page.body.contains(part), "{part}: {}", page.body);
    }
    // An answer is some thousand letters without a space.
    let longest = page.body.split([' ', '<', '>', '"']).map(str::len).max();
    assert!(longest < Some(600), "{}", page.body);
}

fn has(page: &Page, parts: &[&str]) {
    for part in parts {
        assert!(page.body.contains(part), "{part}: {}", page.body);
    }
}

impl World {
    /// The link that the command prints, as a path.
    pub(super) fn try_link(&self, more: &str) -> String {
        let said = self.helper.good(&format!("hallkeep try wiki {more}"));
        let link = said.lines().map(str::trim);
        let link = link.filter_map(|line| line.strip_prefix(ISSUER)).next();
        link.unwrap().to_owned()
    }

    /// Puts everybody into so many groups that have the app.
    pub(super) fn in_groups(&self, many: u32) -> String {
        format!(
            "SET session_replication_role = replica;
        WITH made AS (INSERT INTO groups (id, organization_id, name, title)
            SELECT gen_random_uuid(), o.id, 'group-' || n || repeat('x', 40), 'Group ' || n
            FROM organizations o, generate_series(1, {many}) n RETURNING id, organization_id),
        opened AS (INSERT INTO access (id, organization_id, app_id, group_id)
            SELECT gen_random_uuid(), organization_id, '{}', id FROM made)
        INSERT INTO group_members (organization_id, group_id, membership_id)
        SELECT g.organization_id, g.id, m.id FROM made g, memberships m",
            self.wiki.saml.app.id
        )
    }

    fn try_sent(&self, sent: &str) -> String {
        self.try_link(&format!("--sent '{ISSUER}{sent}'"))
    }

    /// Refusals R2 and R49. Whatever is tried, nothing is written down, and neither the page nor the program's own
    /// log has an answer in it.
    pub(super) async fn tries(&mut self, link: &str) -> Page {
        self.server.logged().await;
        let before = everything(&self.server).await;
        let page = self.browser.get(link).await;
        let log = self.server.logged().await;
        assert!(log.contains("try/{app}"), "{log}");
        has_nothing_signed(&log);
        println!("{}\n", page.body);
        assert_eq!(everything(&self.server).await, before);
        assert!(!page.body.contains('\u{2014}'));
        has_no_answer(&page);
        page
    }
}

fn in_code(value: &str) -> String {
    format!("<dd><code>{value}</code></dd>")
}

/// Refusals R2 and R49.
#[tokio::test]
async fn a_test_sign_in_shows_what_an_app_with_saml_would_be_told_and_makes_nothing() {
    let mut world = World::with(|connection| {
        by_address(connection);
        let told = [
            ("mail", SamlSource::Address),
            ("cn", SamlSource::Name),
            ("uid", SamlSource::PermanentId),
            ("nobody", SamlSource::Groups),
        ];
        connection.attributes = told
            .map(|(name, from)| SamlAttribute {
                name: name.to_owned(),
                from,
            })
            .to_vec();
    })
    .await;
    world.run(IS_THEIRS).await;
    world.run("DELETE FROM access").await;
    let link = world.try_link("");
    let path = format!("{}/try/{}", world.wiki.path(), world.wiki.saml.app.id);
    assert_eq!(link, path);
    let page = world.tries(&link).await;
    assert_eq!(page.status, 200);
    has(
        &page,
        &[
            "Wiki does not open for you yet",
            "you were not given access to it",
            "https://wiki.example.com/acs?a=1&#38;b=2",
            &in_code("robin@example.com"),
            &in_code("emailAddress"),
            &format!("<dt>cn</dt>{}", in_code("Robin Vega")),
            "<dt>uid</dt><dd>made when you first come</dd>",
            "<dt>nobody</dt><dd>left out, since there is nothing to tell</dd>",
            "ac:classes:unspecified",
            "and what it says of you once more by itself",
            "Whether Wiki has this certificate",
            "since Wiki knows people by it",
            "as a form (HTTP-POST)",
        ],
    );
    let at = format!("/api/v1/organizations/{}/saml", world.wiki.organization);
    let keys = world.browser.get(&at).await.json();
    let fingerprint = keys["keys"][0]["certificate"]["fingerprint"]
        .as_str()
        .unwrap()
        .to_owned();
    has(&page, &[&format!("<code>{fingerprint}</code>")]);

    // What it shows is what the app gets once they come.
    let told = world.helper.explain(ROBIN);
    world.helper.mends(&told);
    let asks = world.wiki.asking("", &wants(&[SEVERAL]));
    let shown = world.tries(&world.try_sent(&asks)).await;
    has(
        &shown,
        &["Wiki opens for you", "Nothing is wrong with it", SEVERAL],
    );
    // An id of a request is not used up by trying it.
    let page = world.browser.get(&asks).await;
    let answer = world.wiki.answer(&page);
    has(&shown, &[&in_code(answer.name())]);
    let shown = world.tries(&world.try_sent(&asks)).await;
    has(&shown, &["Whether it was answered before is not looked at"]);
    let uid = "SELECT subject::text FROM subjects";
    let uid = world.server.database.value(uid).await;
    assert!(answer.said.contains(&uid), "{}", answer.said);
    has(&shown, &[&format!("<dt>uid</dt>{}", in_code(&uid))]);

    let link = world.try_link("");
    assert_eq!(world.browser.head(&link).await.status, 405);
    // What that ends is cleared away in its own time, so nothing is counted here.
    world
        .helper
        .good("hallkeep app change wiki --enabled false");
    let page = world.browser.get(&link).await;
    has_no_answer(&page);
    has(
        &page,
        &["They read that Wiki is turned off", &in_code(&uid)],
    );
}

/// Refusal R61. While the apps go over to another key one by one, a test sign-in shows the certificate that this app
/// is answered with, and not that of the key that signs for the others.
#[tokio::test]
async fn a_test_sign_in_shows_the_certificate_of_the_key_that_the_app_is_answered_with() {
    let mut world = World::new().await;
    let both = world.helper.good("hallkeep saml new-key --json");
    let both: Value = serde_json::from_str(&both).unwrap();
    let [old, new] = [0, 1].map(|n| both["keys"][n].clone());
    let shown = |key: &Value| {
        let print = key["certificate"]["fingerprint"].as_str().unwrap();
        format!("<code>{print}</code>")
    };
    let sent = |key: &Value| {
        let pem = key["certificate"]["pem"].as_str().unwrap();
        let lines = pem.lines().filter(|line| !line.starts_with("---"));
        lines.collect::<String>()
    };
    let link = world.try_link("");
    for (key, more, is, other) in [
        (&new, "--apps-stay", &old, &new),
        (&new, "--app wiki", &new, &old),
        // And back.
        (&old, "--app wiki", &old, &new),
    ] {
        let id = key["id"].as_str().unwrap();
        let over = format!("hallkeep saml sign-with {id} {more}");
        world.helper.good(&over);
        let page = world.tries(&link).await;
        has(&page, &[&shown(is)]);
        assert!(!page.body.contains(&shown(other)), "{over}: {}", page.body);
        // The answer has it, as the page said.
        let page = world.browser.get(&world.wiki.asking("", "")).await;
        let said = world.wiki.answer(&page).said;
        assert!(said.contains(&sent(is)), "{over}: {said}");
        assert!(!said.contains(&sent(other)), "{over}: {said}");
    }
}

/// Refusal R49. With many groups an answer is signed to see how long it is, with what is true of them and by the key
/// that the app trusts. An app that does not look at the clock would take it, so it is nowhere to be found.
#[tokio::test]
async fn an_answer_that_is_only_measured_stays_where_it_is_measured() {
    let mut world = World::with(|connection| {
        connection.attributes = vec![SamlAttribute {
            name: "groups".to_owned(),
            from: SamlSource::Groups,
        }];
    })
    .await;
    world.run(&world.in_groups(300)).await;
    let link = world.try_link("");
    let page = world.tries(&link).await;
    has(&page, &["Wiki opens for you", "group-300"]);
    world.server.logged().await;
    let told = world.helper.explain(ROBIN);
    assert_eq!(told.json["now"]["opens"], true, "{}", told.said);
    has_nothing_signed(&told.said);
    has_nothing_signed(&told.json.to_string());
    has_nothing_signed(&world.server.logged().await);

    // One is measured for a sign-in too, and the one that goes out is the other.
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    let said = world.wiki.answer(&page).said;
    assert!(said.contains("SignatureValue") && said.contains("group-300"));
    assert!(!said.contains("1970-01-01") && !said.contains("_0101010101"));
    has_nothing_signed(&world.server.logged().await);
}

/// It finds the same fault in the same request as when the app sends it. Refusals R2 and R49.
#[tokio::test]
async fn a_test_sign_in_finds_what_an_app_with_saml_sends_wrongly() {
    for some in SamlFault::ALL.chunks(7) {
        let mut world = World::new().await;
        for &fault in some {
            println!("== {fault:?}");
            // That one comes as a form, which cannot be tried.
            if fault == SamlFault::SignedInside {
                continue;
            }
            world.is_set_for(fault).await;
            let sent = world.sends(fault).await;
            world.browser.get(&sent).await;
            let entry = logged(&world.server, "app_request_refused").await;
            assert_eq!(entry["saml"], fault.code(), "{entry}");
            let page = world.tries(&world.try_sent(&sent)).await;
            assert_eq!(page.status, 200);
            match fault {
                // It is always old by the time that somebody has pasted it.
                SamlFault::TooOld => has(
                    &page,
                    &[
                        "<h1>Wiki opens for you if its clock is right</h1>",
                        "its clock is wrong, and nobody gets in",
                    ],
                ),
                // Others get in, and they do once they sign in like that.
                SamlFault::WayNotMet => has(
                    &page,
                    &[
                        "Wiki does not open for you yet",
                        "RequestedAuthnContext",
                        "there is no answer",
                        "gets in, if they sign in the way that Wiki asks for",
                    ],
                ),
                _ => {
                    has(
                        &page,
                        &[
                            "Wiki is not set up right yet",
                            &format!("The code of this fault is <code>{}</code>", fault.code()),
                            "Nobody gets in before it is mended",
                            "hallkeep explain REFERENCE",
                        ],
                    );
                    assert!(!page.body.contains("would be told of you"));
                }
            }
            world.checks(false).await;
            world.run("DELETE FROM apps WHERE name = 'notes'").await;
        }
    }
}

/// What is told of the request that somebody pasted, beside what would be right.
#[tokio::test]
async fn what_an_app_with_saml_sent_stands_beside_what_is_right() {
    let mut world = World::new().await;
    let id = world.wiki.id.clone();
    let sent = world.sends(SamlFault::NoApp).await;
    let page = world.tries(&world.try_sent(&sent)).await;
    has(
        &page,
        &[&format!(
            "Sent</dt><dd><code>https://evil.example.com</code></dd><dt>Right</dt><dd><code>{id}</code>"
        )],
    );
    let slash = answer_to(&format!("{}/", world.wiki.address.replace('&', "&amp;")));
    let sent = world.wiki.asking(&slash, "");
    let page = world.tries(&world.try_sent(&sent)).await;
    has(&page, &["<dt>Registered</dt>", "&#38;b=2/</code>"]);

    // Another app's request, and one of an app that shares its id.
    let notes = connect(&world.server, "Notes", |_| ()).await;
    let page = world.tries(&world.try_sent(&notes.asking("", ""))).await;
    has(&page, &["The request is from Notes.", "no_app"]);
    world.one_id_for_all().await;
    let theirs = answer_to(&notes.address.replace('&', "&amp;"));
    let sent = world.wiki.asking(&theirs, "");
    let page = world.tries(&world.try_sent(&sent)).await;
    has(
        &page,
        &["Another app here has the same id", "is from Notes"],
    );
    let own = answer_to(&world.wiki.address.replace('&', "&amp;"));
    let page = world
        .tries(&world.try_sent(&world.wiki.asking(&own, "")))
        .await;
    has(&page, &["Wiki opens for you"]);
    world.run("DELETE FROM apps WHERE name = 'notes'").await;

    // It does not get what it asks for, and is answered all the same.
    world
        .run("UPDATE saml_connections SET answers_anyway = true")
        .await;
    let sent = world.sends(SamlFault::WayNotThere).await;
    let page = world.tries(&world.try_sent(&sent)).await;
    has(&page, &["Wiki opens for you", "is answered all the same"]);
}

/// The app asks for no page and for a new sign-in at once: right by itself, and there is only one answer to it.
#[tokio::test]
async fn a_request_that_nobody_ever_gets_in_with_is_not_said_to_be_right() {
    let mut world = World::new().await;
    let both = "IsPassive=\"true\" ForceAuthn=\"true\"";
    let sent = world.wiki.asking(both, "");
    let page = world.tries(&world.try_sent(&sent)).await;
    has(
        &page,
        &[
            "Wiki is not set up right yet",
            "(ForceAuthn)",
            "(NoPassive)",
            "Nobody gets in before it is mended",
        ],
    );
    // No page of a sign-in has a reference for it.
    assert!(!page.body.contains("explain REFERENCE") && !page.body.contains("Nothing is wrong"));
    let told = world.browser.get(&sent).await;
    assert_eq!(world.wiki.error(&told), "NoPassive");
    for one in ["IsPassive=\"true\"", "ForceAuthn=\"true\""] {
        let sent = world.wiki.asking(one, "");
        let page = world.tries(&world.try_sent(&sent)).await;
        has(
            &page,
            &["Wiki opens for you</h1>", "Nothing is wrong with it"],
        );
    }
}

/// It says when the app dated its request, since an app whose clock is behind gets nobody in.
#[tokio::test]
async fn an_old_request_is_said_with_its_time() {
    let mut world = World::new().await;
    let then = OffsetDateTime::now_utc() - time::Duration::HOUR;
    let sent = world.at("ID=\"_1\" Version=\"2.0\"", then);
    let page = world.tries(&world.try_sent(&sent)).await;
    let dated = format!("Wiki dated it {}", hallkeep_core::day_and_time(then));
    has(&page, &["Wiki opens for you if its clock is right", &dated]);
    assert_ne!(world.browser.get(&sent).await.status, 200);
}

const SOUTH: &str = "00000000-0000-7000-8000-0000000000b0";
/// Whom they are there. Organizations are listed by this, so it comes after the one of today that they are here.
const IN_THE_SOUTH: &str = "f0000000-0000-7000-8000-0000000000b1";

impl World {
    /// Another organization that the app is open to, where they are called something else and have access.
    async fn has_a_south(&self) {
        self.run(IS_THEIRS).await;
        self.run(&format!(
            "SET session_replication_role = replica;
            INSERT INTO organizations (id, name, title) VALUES ('{SOUTH}', 'south', 'Southwind');
            INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT gen_random_uuid(), id, 'robin@south.example.com', now() FROM people WHERE name = 'Robin Vega';
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
                SELECT '{IN_THE_SOUTH}', '{SOUTH}', id, 'Robin of the South', 'robin@south.example.com', true
                FROM people WHERE name = 'Robin Vega';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT organization_id, id, '{SOUTH}' FROM apps;
            INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), '{SOUTH}', a.id, m.id FROM apps a, memberships m
                WHERE m.organization_id = '{SOUTH}'"
        ))
        .await;
    }

    async fn is_said(&self, here: bool, south: bool) {
        self.run(&format!(
            "SET session_replication_role = replica; UPDATE person_emails SET verified_at = now();
            UPDATE memberships SET address_said = CASE organization_id WHEN '{SOUTH}' THEN {south} ELSE {here} END"
        ))
        .await;
    }
}

/// Refusal R49. Somebody can look after an app here and have it through another organization, by whose rules they get
/// in and as whom the app knows them. What is said is held against what comes of the request.
#[tokio::test]
async fn a_test_sign_in_goes_through_the_organization_that_they_have_access_in() {
    let mut world = World::with(|connection| {
        by_address(connection);
        connection.attributes = vec![SamlAttribute {
            name: "cn".to_owned(),
            from: SamlSource::Name,
        }];
    })
    .await;
    let _kim = world.colleague().await;
    world.has_a_south().await;
    world
        .run(&format!(
            "DELETE FROM access WHERE organization_id <> '{SOUTH}'"
        ))
        .await;
    let as_south = "This is said of you as somebody of Southwind.";

    // It opens, whatever they have said of their address here.
    for here in [true, false] {
        world.is_said(here, true).await;
        let sent = world.wiki.asking("", "");
        let page = world.tries(&world.try_sent(&sent)).await;
        let name = in_code("robin@south.example.com");
        has(
            &page,
            &[
                "Wiki opens for you</h1>",
                as_south,
                &name,
                "Robin of the South",
            ],
        );
        assert!(!page.body.contains("robin@example.com") && !page.body.contains("Robin Vega"));
        let answer = world.wiki.answer(&world.browser.get(&sent).await);
        assert_eq!(answer.name(), "robin@south.example.com");
        assert!(answer.said.contains("Robin of the South"));
    }

    // And not where the address there is not theirs to tell, though the one here is.
    let not_shown = "SET session_replication_role = replica;
        UPDATE person_emails SET verified_at = NULL WHERE address = 'robin@south.example.com'";
    for is_said in [true, false] {
        world.is_said(true, is_said).await;
        if is_said {
            world.run(not_shown).await;
        }
        let sent = world.wiki.asking("", "");
        let page = world.tries(&world.try_sent(&sent)).await;
        has(
            &page,
            &[
                "does not open for you yet",
                as_south,
                "the address which Southwind has of you",
            ],
        );
        assert!(!page.body.contains("robin@example.com"), "{}", page.body);
        assert!(!page.body.contains("hallkeep explain --person"));
        let real = world.browser.get(&sent).await;
        assert!(!real.body.contains("SAMLResponse"), "{}", real.body);
    }

    // The name there is somebody else's.
    world.is_said(true, true).await;
    let kims = "SET session_replication_role = replica;
        UPDATE saml_names SET person_id = (SELECT id FROM people WHERE name = 'Kim Aziz')";
    world.run(kims).await;
    let sent = world.wiki.asking("", "");
    let page = world.tries(&world.try_sent(&sent)).await;
    has(
        &page,
        &[
            "does not open for you yet",
            as_south,
            "is what it calls Kim Aziz",
        ],
    );
    assert_eq!(world.browser.get(&sent).await.status, 403);
    world
        .run("SET session_replication_role = replica; DELETE FROM saml_names")
        .await;

    // What each takes is what counts there: a password in the south, and a passkey here.
    world.proven("password").await;
    let takes = |methods: &str| {
        format!(
            "UPDATE organizations SET rules = '{{\"methods\": [\"{methods}\"], \"second_step\": false}}'
            WHERE id = '{SOUTH}'"
        )
    };
    world.run(&takes("passkey")).await;
    let sent = world.wiki.asking("", "");
    let page = world.tries(&world.try_sent(&sent)).await;
    has(
        &page,
        &[
            "does not open for you yet",
            as_south,
            "Southwind asks for another way to sign in",
        ],
    );
    // An explanation is of this organization, and would say to give them access here.
    assert!(!page.body.contains("hallkeep explain --person"));
    assert!(!page.body.contains("would be told of you"), "{}", page.body);
    let to = world.browser.get(&sent).await.onward();
    assert!(to.starts_with("/no-access"), "{to}");
    world.run(&takes("password")).await;
    let sent = world.wiki.asking("", "");
    let page = world.tries(&world.try_sent(&sent)).await;
    let answer = world.wiki.answer(&world.browser.get(&sent).await);
    let class = within(&answer.said, "AuthnContextClassRef").unwrap();
    has(&page, &["Wiki opens for you</h1>", as_south, class]);
}

/// Refusals R49 and R53. A trial knows no more of an organization that has ended than a sign-in does: neither of the one
/// that they came through, nor of the one that the app belongs to.
#[tokio::test]
async fn an_app_is_not_tried_in_or_through_an_organization_that_has_ended() {
    let mut world = World::with(by_address).await;
    world.has_a_south().await;
    world
        .run(&format!(
            "DELETE FROM access WHERE organization_id <> '{SOUTH}'"
        ))
        .await;
    let sent = world.wiki.asking("", "");
    let (link, tried) = (world.try_link(""), world.try_sent(&sent));
    let end = |world: &World, more: &[&str]| {
        let (good, said) = run(
            &world.server.database,
            &[&["end-organization"], more].concat(),
        );
        assert!(good, "{said}");
    };
    has(
        &world.tries(&tried).await,
        &["Wiki opens for you</h1>", "somebody of Southwind."],
    );

    // The one that they come through: they have no access any more, and nothing is said of it.
    end(&world, &["south", "--yes"]);
    for link in [&link, &tried] {
        let page = world.tries(link).await;
        has(
            &page,
            &[
                "does not open for you yet",
                "you were not given access",
                "somebody of Northwind Dental.",
            ],
        );
        assert!(!page.body.contains("outh"), "{}", page.body);
    }
    let real = world.browser.get(&sent).await;
    assert!(!real.body.contains("SAMLResponse"), "{}", real.body);
    end(&world, &["south", "--take-back"]);
    has(&world.tries(&tried).await, &["Wiki opens for you</h1>"]);

    // The one that the app belongs to: as an app that never was, though they still have it through the other.
    let own = world.wiki.path();
    let never = format!("{own}/try/{}", Uuid::now_v7());
    let never = world.browser.get(&never).await;
    assert_eq!(never.status, 404);
    end(&world, &["northwind-dental", "--yes"]);
    let before = everything(&world.server).await;
    for link in [&link, &tried] {
        let page = world.browser.get(link).await;
        assert_eq!((page.status, &page.body), (404, &never.body), "{link}");
    }
    assert_eq!(everything(&world.server).await, before);
    let real = world.browser.get(&sent).await;
    assert!(!real.body.contains("SAMLResponse"), "{}", real.body);
}

/// Whoever has access through several is asked each time, and an app that wants nobody to be asked gets no name.
#[tokio::test]
async fn a_test_sign_in_says_when_they_have_to_choose_an_organization() {
    let mut world = World::with(by_address).await;
    world.has_a_south().await;
    let sent = world.wiki.asking("", "");
    let page = world.tries(&world.try_sent(&sent)).await;
    has(
        &page,
        &[
            "Wiki opens for you</h1>",
            "(Northwind Dental, Southwind), and are asked each time",
            "is so for Northwind Dental.",
            &in_code("robin@example.com"),
        ],
    );
    let to = world.browser.get(&sent).await.onward();
    let asked = world.browser.get(&to).await;
    assert!(
        asked.body.contains("Where do you want to open Wiki?"),
        "{}",
        asked.body
    );

    let quiet = world.wiki.asking("IsPassive=\"true\"", "");
    let page = world.tries(&world.try_sent(&quiet)).await;
    has(
        &page,
        &[
            "does not open for you yet",
            "you are not asked",
            "(NoPassive)",
        ],
    );
    assert_eq!(
        world.wiki.error(&world.browser.get(&quiet).await),
        "NoPassive"
    );

    // With access here alone nobody is asked, and it is said of this one.
    world
        .run(&format!(
            "DELETE FROM access WHERE organization_id = '{SOUTH}'"
        ))
        .await;
    let page = world.tries(&world.try_sent(&quiet)).await;
    has(
        &page,
        &[
            "Wiki opens for you</h1>",
            "as somebody of Northwind Dental.",
        ],
    );
    assert!(!page.body.contains("Southwind"), "{}", page.body);
    world.wiki.answer(&world.browser.get(&quiet).await);
}

/// Refusal R35. Who has access and would not get in all the same reads why.
#[tokio::test]
async fn a_test_sign_in_says_what_else_is_in_the_way_with_saml() {
    let mut world = World::with(by_address).await;
    let link = world.try_link("");
    world.run(NOT_SAID).await;
    let page = world.tries(&link).await;
    has(
        &page,
        &[
            "Wiki does not open for you yet",
            "knows people by their address, and has none of yours",
            "nothing, since there is no address of yours to tell",
            "hallkeep explain --person",
        ],
    );
    world.run(IS_THEIRS).await;
    let page = world.tries(&link).await;
    has(&page, &["Wiki opens for you"]);
    let _kim = world.colleague().await;
    let page = world.browser.get(&world.wiki.asking("", "")).await;
    world.wiki.answer(&page);
    let goes = "SET session_replication_role = replica;
        UPDATE saml_names SET person_id = (SELECT id FROM people WHERE name = 'Kim Aziz')";
    world.run(goes).await;
    let page = world.tries(&link).await;
    has(
        &page,
        &[
            "Wiki does not open for you yet",
            "is what it calls Kim Aziz",
            "hallkeep explain --person",
        ],
    );
}

/// Refusal R49. Everyone else gets one answer, and learns nothing of whether there is such an app.
#[tokio::test]
async fn an_app_with_saml_is_tried_by_those_who_look_after_it() {
    let mut world = World::new().await;
    let link = world.try_link("");
    let sent = world.try_sent(&world.wiki.asking("", ""));
    let at = world.wiki.path();
    let nowhere = format!("{at}/try/{}", Uuid::now_v7());
    let elsewhere = link.replace(&at, &format!("/saml/{}", Uuid::now_v7()));
    let member = world.colleague().await;
    let session = RandomToken::new(TokenKind::Session).unwrap();
    let sql = include_str!("../../../../tests/front-check/another-organization.sql");
    let sql = sql.replace("{session}", session.expose());
    world
        .run(&format!(
            "{sql}; INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
            WHERE a.name = 'wiki' AND o.name = 'southwind';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT m.organization_id, m.id, r.id FROM memberships m
            JOIN roles r ON r.organization_id = m.organization_id AND r.key = 'owner'
            WHERE m.name = 'Sam Ito' AND r.app_id IS NULL"
        ))
        .await;
    let mut sam = world.server.browser();
    let cookie = session.expose().to_owned();
    sam.cookies.insert(SESSION.to_owned(), cookie);
    let own = world.browser.clone();
    let mut answers = Vec::new();
    let before = everything(&world.server).await;
    for (browser, link) in [
        (&member, &link),
        (&member, &sent),
        (&sam, &link),
        (&sam, &sent),
        (&own, &nowhere),
        (&own, &elsewhere),
        (&own, &format!("{at}/try/wiki")),
    ] {
        let page = browser.clone().get(link).await;
        assert_eq!(page.status, 404, "{link}: {}", page.body);
        answers.push(page.body);
    }
    answers.dedup();
    assert_eq!(answers.len(), 1, "{answers:#?}");
    assert_eq!(everything(&world.server).await, before);

    // Someone who is not signed in signs in first, and is told nothing before that. What the app signed still
    // holds afterwards.
    world.checks(true).await;
    let signed = world.key.signs(&world.to_be_signed(), RSA_SHA256);
    let signed = world.try_sent(&signed);
    for (link, status) in [(&signed, 200), (&nowhere, 404), (&elsewhere, 404)] {
        let mut new = world.server.browser();
        let sign_in = new.get(link).await.onward();
        assert!(sign_in.starts_with("/sign-in?request="), "{sign_in}");
        let read = without_tokens(&new.get(&sign_in).await.body);
        assert!(!read.contains("Wiki"), "{read}");
        let done = new.sign_in(&sign_in, &mut world.passkey).await.onward();
        assert!(done.starts_with("/saml/tried?request="), "{done}");
        let page = new.get(&done).await;
        assert_eq!(page.status, status, "{}", page.body);
        assert_eq!(page.body.contains("Wiki opens for you"), status == 200);
        has_no_answer(&page);
    }
    // One that is too long to be kept can be opened again.
    let long = format!("{link}?SAMLRequest={}", "a".repeat(9000));
    assert_eq!(world.server.browser().get(&long).await.onward(), "/sign-in");
}

/// Refusal R49: what is kept for somebody who tries an app is not opened where a sign-in is kept, nor the other way
/// round.
#[tokio::test]
async fn a_request_kept_for_a_trial_is_no_sign_in_and_a_sign_in_is_no_trial() {
    let mut world = World::new().await;
    let asks = world.wiki.asking("", "");
    let number = |to: &str| to.split_once("request=").unwrap().1.to_owned();
    let trial_of = world.try_sent(&asks);

    // A trial, by somebody who signs in for it.
    let mut new = world.server.browser();
    let sign_in = new.get(&trial_of).await.onward();
    let trial = number(&sign_in);
    let done = new.sign_in(&sign_in, &mut world.passkey).await.onward();
    assert_eq!(done, format!("/saml/tried?request={trial}"));
    let page = new.get(&format!("/saml/continue?request={trial}")).await;
    assert_eq!(page.status, 410, "{}", page.body);
    has_no_answer(&page);

    // A sign-in, by somebody who signs in for it.
    let mut new = world.server.browser();
    let sign_in = new.get(&asks).await.onward();
    let real = number(&sign_in);
    let done = new.sign_in(&sign_in, &mut world.passkey).await.onward();
    assert_eq!(done, format!("/saml/continue?request={real}"));
    let page = new.get(&format!("/saml/tried?request={real}")).await;
    assert_eq!(page.status, 410, "{}", page.body);
    has_no_answer(&page);
    assert!(!page.body.contains("opens for you"), "{}", page.body);
    // It is still good where it was kept for.
    let page = new.get(&done).await;
    world.wiki.answer(&page);
}
