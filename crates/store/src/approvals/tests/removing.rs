//! What goes for good with an app, and who has to say yes to it.

use hallkeep_core::{ForGood, Plan, PlanFailure};

use super::*;

/// Apps that an agent has set up by a file of its own, and that nobody has.
struct Place {
    fixture: Fixture,
    by: Acting,
}

fn wanted(apps: &[&str]) -> Wanted {
    let app = |name: &&str| WantedApp {
        name: (*name).to_owned(),
        title: Some((*name).to_owned()),
        redirect_addresses: Some(at(vec![format!("https://{name}.example.com/back")])),
        ..WantedApp::default()
    };
    Wanted {
        file: "apps".to_owned(),
        allow_remove: true,
        apps: apps.iter().map(app).collect(),
        ..Wanted::default()
    }
}

impl Place {
    async fn with(apps: &[&str]) -> Self {
        let fixture = Fixture::create().await;
        let by = owners_agent(&fixture, "planner", 50).await;
        let place = Self { fixture, by };
        place.apply(&place.by, apps).await.unwrap();
        place
    }

    /// The file says that there are these apps and no other.
    async fn apply(&self, by: &Acting, apps: &[&str]) -> Result<()> {
        let store = &self.fixture.store;
        let plan = store.make_plan(by, &wanted(apps), now()).await.unwrap();
        store.apply_plan(by, plan.id, now()).await.map(drop)
    }

    async fn remove(&self, by: &Acting, app: &str) -> Result<()> {
        let app = Ref::Name(app.to_owned());
        let removed = self.fixture.store.remove_app(by, &app, None).await;
        removed.map(drop)
    }

    async fn keep(&self, app: &str, kept: &[Kept]) {
        for one in kept {
            let sql = one.sql(&self.fixture, app);
            let always = "SET session_replication_role = replica;";
            self.fixture.database.run(format!("{always}{sql}")).await;
        }
    }

    async fn is_there(&self, app: &str) -> bool {
        let sql = format!("SELECT count(*) FROM apps WHERE name = '{app}'");
        self.fixture.database.value(sql).await == "1"
    }
}

#[derive(Clone, Copy, Debug)]
enum Kept {
    Saml,
    /// The member of A came to it so.
    Came,
    /// The member of A has one, given by an admin.
    IdByHand,
    /// Hallkeep looks after the accounts in it.
    Accounts,
    /// It was told of the member of A, and it is not known which account is theirs.
    Told,
    /// The member of A is to be looked after, and nothing is known of them there.
    Wanted,
    /// It is known which account is that of each: of the member of A and of so many others.
    Known(usize),
    /// It was known which account is that of the member of A, and the app is connected no more.
    OnceKnown,
    /// The member of A and so many others had one before the app came here.
    Brought(usize),
}

impl Kept {
    fn sql(self, fixture: &Fixture, app: &str) -> String {
        let (here, member) = (fixture.a.organization, &fixture.a.member);
        let person = member.person.as_uuid();
        let id = format!("(SELECT id FROM apps WHERE name = '{app}')");
        match self {
            Self::Saml => format!(
                "INSERT INTO saml_connections (organization_id, app_id, entity_id, checks_requests,
                    name_format, name_from, signed)
                VALUES ('{here}', {id}, 'https://{app}.example.com', false, 'email', 'address', 'both')"
            ),
            Self::Came => format!(
                "INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id)
                VALUES ('{here}', {id}, 'https://{app}.example.com', pg_catalog.sha256('robin'::bytea), 1, '{person}')"
            ),
            Self::IdByHand => format!(
                "INSERT INTO saml_person_ids (organization_id, app_id, membership_id, called)
                VALUES ('{here}', {id}, '{}', 'robin')",
                member.membership
            ),
            Self::Accounts => format!(
                "INSERT INTO provisioning (organization_id, app_id, address, token, ways, closing, puts_right)
                VALUES ('{here}', {id}, 'https://{app}.example.com', 'sealed', '{{}}', 'deactivate', false)"
            ),
            Self::Told => format!(
                "INSERT INTO app_accounts (organization_id, app_id, membership_id, known_as)
                VALUES ('{here}', {id}, '{}', ARRAY['robin@example.com'])",
                member.membership
            ),
            Self::Wanted => format!(
                "INSERT INTO app_accounts (organization_id, app_id, membership_id, wanted)
                VALUES ('{here}', {id}, '{}', 1)",
                member.membership
            ),
            Self::Known(more) => format!(
                "INSERT INTO app_accounts (organization_id, app_id, membership_id, account_id)
                SELECT '{here}'::uuid, {id}, '{}'::uuid, 'robin'
                UNION ALL SELECT '{here}', {id}, md5('m' || n)::uuid, n::text
                    FROM generate_series(1, {more}) AS n
                ON CONFLICT (organization_id, app_id, membership_id)
                    DO UPDATE SET account_id = excluded.account_id",
                member.membership
            ),
            Self::OnceKnown => format!(
                "INSERT INTO accounts_once_known (organization_id, app_id, membership_id, account_id)
                VALUES ('{here}', {id}, '{}', 'before')",
                member.membership
            ),
            Self::Brought(more) => format!(
                "INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
                SELECT '{here}'::uuid, {id}, '{person}'::uuid, 'before'
                UNION ALL SELECT '{here}', {id}, md5('p' || n)::uuid, 'before ' || n
                    FROM generate_series(1, {more}) AS n
                ON CONFLICT DO NOTHING"
            ),
        }
    }
}

/// Refusal R26. An app that nobody used, and that holds nothing of the kind, goes at once: whoever set it up
/// wrongly takes it away again. With whatever nobody can make again it waits, by hand and by a file, however few
/// have it. A person does it with a sign-in from the last minutes.
#[tokio::test]
async fn an_app_with_what_nobody_can_make_again_is_removed_by_a_person() {
    let nothing = ForGood::default();
    let ids = |ids| ForGood { ids, ..nothing };
    let saml = |ids| ForGood {
        ids,
        saml: true,
        ..nothing
    };
    let told = ForGood {
        accounts: 1,
        ..nothing
    };
    let accounts = |accounts| ForGood {
        accounts,
        accounts_known: true,
        ..nothing
    };
    for (kept, for_good) in [
        (&[][..], nothing),
        // It is set up, and nobody has come to it yet.
        (&[Kept::Saml], nothing),
        // It had SAML once.
        (&[Kept::Came], nothing),
        (&[Kept::Saml, Kept::Came], saml(0)),
        (&[Kept::IdByHand], ids(1)),
        (&[Kept::Saml, Kept::IdByHand], saml(1)),
        (&[Kept::Brought(0)], ids(1)),
        (&[Kept::Saml, Kept::Brought(36)], saml(37)),
        // It is one person who has both.
        (&[Kept::IdByHand, Kept::Brought(2)], ids(3)),
        // Whoever connected it can do so again.
        (&[Kept::Accounts], nothing),
        // There can be an account with an address that it was told.
        (&[Kept::Accounts, Kept::Told], told),
        // It is connected no more, and whose the accounts there were is known.
        (&[Kept::OnceKnown], accounts(1)),
        // It is one person who has both.
        (
            &[Kept::Accounts, Kept::Known(0), Kept::OnceKnown],
            accounts(1),
        ),
        // Only that something is to be done is known.
        (&[Kept::Accounts, Kept::Wanted], nothing),
        (&[Kept::Accounts, Kept::Known(0)], accounts(1)),
        (&[Kept::Accounts, Kept::Known(2)], accounts(3)),
    ] {
        let place = Place::with(&["one", "two", "full"]).await;
        // What is kept with another app is that one's.
        let everything = [
            Kept::Saml,
            Kept::Came,
            Kept::IdByHand,
            Kept::Brought(5),
            Kept::Accounts,
            Kept::Known(5),
        ];
        place.keep("full", &everything).await;
        for app in ["one", "two"] {
            place.keep(app, kept).await;
        }
        let person = owner(&place.fixture).await;
        let store = &place.fixture.store;
        let app = Ref::Name("one".to_owned());
        let app = store.app(&place.by, &app).await.unwrap().id;
        let told = store.lost_with_app(&place.by, app).await;
        assert_eq!(told, Ok(for_good), "{kept:?}");
        signed_in_before(&place.fixture, 16).await;
        let by_hand = place.remove(&place.by, "one").await;
        let by_file = place.apply(&place.by, &["one", "full"]).await;
        if for_good == nothing {
            assert_eq!((by_hand, by_file), (Ok(()), Ok(())), "{kept:?}");
            assert!(!place.is_there("two").await);
            continue;
        }
        for (asked, name) in [(waits(by_hand), "one"), (waits(by_file), "two")] {
            assert_eq!(asked.risks, [Risk::LosesForGood].into(), "{kept:?}");
            assert_eq!(asked.needs, Role::Admin);
            let [
                Event::AppRemoved {
                    app,
                    for_good: goes,
                },
            ] = asked.events.as_slice()
            else {
                panic!("{kept:?}: {:?}", asked.events);
            };
            assert_eq!((app.name.as_str(), *goes), (name, for_good), "{kept:?}");
        }
        assert!(place.is_there("one").await && place.is_there("two").await);
        let late = Err(refused(ApprovalFailure::SignInAgain));
        assert_eq!(place.remove(&person, "one").await, late, "{kept:?}");
        signed_in_before(&place.fixture, 14).await;
        assert_eq!(place.remove(&person, "one").await, Ok(()), "{kept:?}");
        assert!(!place.is_there("one").await);
    }
}

/// People get an id at an app while somebody makes up their mind, so the yes is to what kinds of things go, and
/// the log says how much went. What was not among them when it was shown is shown first.
#[tokio::test]
async fn a_yes_to_removing_an_app_is_to_what_kinds_of_things_go_with_it() {
    let place = Place::with(&["one", "two", "three", "four", "five"]).await;
    let store = &place.fixture.store;
    let person = owner(&place.fixture).await;
    let ask = async |app: &str| {
        let kept = [Kept::Saml, Kept::Brought(0), Kept::Accounts, Kept::Known(0)];
        place.keep(app, &kept).await;
        // Nobody has come to it by SAML, but with an id it is set up for somebody.
        let asked = waits(place.remove(&place.by, app).await);
        let waits = store.ask(&place.by, &to_ask(asked.clone()), now()).await;
        store.with_yes(Yes {
            approval: waits.unwrap().id,
            by: person.clone(),
            seen: asked.seen,
        })
    };
    let allowed = ask("one").await;
    place
        .keep("one", &[Kept::Brought(37), Kept::Known(4)])
        .await;
    let one = Ref::Name("one".to_owned());
    allowed.remove_app(&place.by, &one, None).await.unwrap();
    let went = "SELECT details ->> 'for_good' FROM audit_log WHERE kind = 'app_removed'";
    let went = place.fixture.database.value(went).await;
    assert_eq!(
        went,
        r#"{"ids": 38, "saml": true, "accounts": 5, "accounts_known": true}"#
    );

    let ids = &[Kept::Brought(0)][..];
    let accounts = &[Kept::Accounts, Kept::Known(0)][..];
    let told = &[Kept::Accounts, Kept::Told][..];
    for (app, shown, comes) in [
        ("two", ids, &[Kept::Saml][..]),
        ("three", ids, accounts),
        ("four", accounts, ids),
        // A yes can go with it from then on.
        ("five", told, &[Kept::Known(0)][..]),
    ] {
        place.keep(app, shown).await;
        let asked = waits(place.remove(&place.by, app).await);
        let waiting = store.ask(&place.by, &to_ask(asked.clone()), now()).await;
        let allowed = store.with_yes(Yes {
            approval: waiting.unwrap().id,
            by: person.clone(),
            seen: asked.seen,
        });
        place.keep(app, comes).await;
        let named = Ref::Name(app.to_owned());
        let changed = allowed.remove_app(&place.by, &named, None).await;
        let Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(now)))) = changed
        else {
            panic!("{app}: {changed:?}");
        };
        assert_ne!(now.events, asked.events, "{app}");
        assert!(place.is_there(app).await);
    }
}

/// Where agents do what they do without asking, whoever says what they know of removes an app with that and with
/// nothing else, however much of it there is by then. Where they ask, a person reads all of it.
#[tokio::test]
async fn an_app_goes_only_with_what_is_known_to_go_for_good() {
    let nothing = ForGood::default();
    let ids = ForGood { ids: 1, ..nothing };
    let saml = ForGood {
        saml: true,
        ..nothing
    };
    let told = ForGood {
        accounts: 1,
        ..nothing
    };
    let accounts = ForGood {
        accounts_known: true,
        ..told
    };
    let place = Place::with(&["app"]).await;
    let store = &place.fixture.store;
    place.fixture.agents_need_no_approval().await;
    let app = Ref::Name("app".to_owned());
    let remove = async |known: &ForGood| {
        let removed = store.remove_app_knowing(&place.by, &app, None, Some(known));
        removed.await.map(drop)
    };
    let refused = |goes| Err(Failure::GoesForGood(goes).into());
    let both = ForGood { saml: true, ..ids };
    for (kept, goes, too_little) in [
        (&[Kept::Brought(0)][..], ids, &[nothing, saml, accounts][..]),
        (&[Kept::Saml], both, &[nothing, ids, saml]),
    ] {
        place.keep("app", kept).await;
        for known in too_little {
            assert_eq!(remove(known).await, refused(goes), "{known:?}");
        }
    }
    place.keep("app", &[Kept::Brought(37)]).await;
    assert!(place.is_there("app").await);
    assert_eq!(remove(&both).await, Ok(()));
    assert!(!place.is_there("app").await);

    // An account that is known is more than an address that was told, and not the other way round.
    let again = Place::with(&["one", "two", "three"]).await;
    again.fixture.agents_need_no_approval().await;
    let remove = async |app: &str, known: Option<&ForGood>| {
        let app = Ref::Name(app.to_owned());
        let store = &again.fixture.store;
        let removed = store.remove_app_knowing(&again.by, &app, None, known);
        removed.await.map(drop)
    };
    again.keep("one", &[Kept::Accounts, Kept::Told]).await;
    again.keep("two", &[Kept::Accounts, Kept::Known(0)]).await;
    assert_eq!(remove("one", Some(&nothing)).await, refused(told));
    assert_eq!(remove("one", Some(&accounts)).await, Ok(()));
    assert_eq!(remove("two", Some(&told)).await, refused(accounts));
    // Whoever says nothing of it is not stopped, and neither is whoever has nothing to know.
    assert_eq!(remove("two", None).await, Ok(()));
    assert_eq!(remove("three", Some(&nothing)).await, Ok(()));

    let asks = Place::with(&["app"]).await;
    let store = &asks.fixture.store;
    let person = owner(&asks.fixture).await;
    asks.keep("app", &[Kept::Brought(0)]).await;
    for known in [nothing, ids] {
        let removed = store.remove_app_knowing(&asks.by, &app, None, Some(&known));
        let asked = waits(removed.await.map(drop));
        assert_eq!(asked.risks, [Risk::LosesForGood].into());
    }
    let asked = waits(asks.remove(&asks.by, "app").await);
    let waiting = store.ask(&asks.by, &to_ask(asked.clone()), now()).await;
    let allowed = store.with_yes(Yes {
        approval: waiting.unwrap().id,
        by: person,
        seen: asked.seen,
    });
    let removed = allowed.remove_app_knowing(&asks.by, &app, None, Some(&nothing));
    assert!(removed.await.is_ok());
}

/// Refusal R26. Whoever applies a plan was told what goes for good. When something of another kind goes too by then, the plan is
/// to be read again. How much it is changes all the time, and an app that stays loses nothing.
#[tokio::test]
async fn a_plan_says_what_goes_for_good_and_is_held_to_the_kinds() {
    let place = Place::with(&["one", "two"]).await;
    let store = &place.fixture.store;
    let person = owner(&place.fixture).await;
    place.keep("two", &[Kept::Brought(0)]).await;
    let plan = async |wanted: Wanted| store.make_plan(&person, &wanted, now()).await.unwrap();
    let apply = async |plan: &Plan| store.apply_plan(&person, plan.id, now()).await.map(drop);
    let only_one = || wanted(&["one"]);
    let without_removing = || Wanted {
        allow_remove: false,
        ..only_one()
    };

    // It stays, with whatever comes.
    let stays = plan(without_removing()).await;
    let ids = |ids| ForGood {
        ids,
        ..ForGood::default()
    };
    assert_eq!(stays.tells.left[0].for_good, ids(1));
    let goes = plan(only_one()).await;
    assert_eq!(goes.tells.changes[0].for_good, ids(1));
    place.keep("two", &[Kept::Saml]).await;
    assert_eq!(apply(&stays).await, Ok(()));
    let what = vec!["what goes with apps.two".to_owned()];
    let changed = Err(PlanFailure::Changed(what).into());
    assert_eq!(apply(&goes).await, changed);
    assert!(place.is_there("two").await);

    let goes = plan(only_one()).await;
    let both = ForGood {
        saml: true,
        ..ids(1)
    };
    assert_eq!(goes.tells.changes[0].for_good, both);
    place.keep("two", &[Kept::Brought(4)]).await;
    assert_eq!(apply(&goes).await, Ok(()));
    assert!(!place.is_there("two").await);
}

/// Refusal R26. Whose an account is can be written down while the app is being removed. That is waited for, and it
/// counts.
#[tokio::test]
async fn an_account_that_becomes_known_meanwhile_is_asked_about_too() {
    let place = Place::with(&["one"]).await;
    place.keep("one", &[Kept::Accounts]).await;
    let mut keeps = place.fixture.database.superuser().await;
    let known = Kept::Known(0).sql(&place.fixture, "one");
    let begins = format!(
        "SET session_replication_role = replica; BEGIN;
        SELECT FROM provisioning FOR NO KEY UPDATE; {known}"
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(begins))
        .execute(&mut keeps)
        .await
        .unwrap();
    let kept = async {
        place.fixture.database.until_one_waits().await;
        sqlx::raw_sql("COMMIT").execute(&mut keeps).await.unwrap();
    };
    let (removed, ()) = tokio::join!(place.remove(&place.by, "one"), kept);
    let asked = waits(removed);
    let [Event::AppRemoved { for_good, .. }] = asked.events.as_slice() else {
        panic!("{:?}", asked.events);
    };
    assert_eq!(for_good.accounts, 1);
    assert!(place.is_there("one").await);
}

/// What becomes of a table's rows when an app of theirs is removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// They go, at once or when all that waited for the app was told, and nobody can make them again. So they are
    /// counted in [`ForGood`], and removing the app waits.
    ForGood,
    /// They go with it, and somebody can make the same again, or they are of no use without it.
    Again,
    /// They stay, or go in their own time.
    Stay,
}

const SIDES: [(&str, Side); 52] = [
    ("access", Side::Again),
    ("access_lost", Side::Stay),
    ("access_requests", Side::Again),
    ("accounts_once_known", Side::ForGood),
    ("admissions", Side::Stay),
    // That somebody agreed stays so.
    ("agreements", Side::Stay),
    // It is about an app at a customer, and goes with the opening.
    ("app_access_taken", Side::Again),
    ("app_accounts", Side::ForGood),
    ("app_offers", Side::Again),
    ("app_organizations", Side::Again),
    ("app_person_ids", Side::ForGood),
    ("app_sessions", Side::Stay),
    ("app_their_ids", Side::Again),
    ("apps_that_worked", Side::Again),
    ("asked_access", Side::Stay),
    ("auth_codes", Side::Stay),
    // It is opened to the customers of another app by hand.
    ("customer_logins", Side::Again),
    // The organizations stay, and so does how many letters they have together.
    ("customers_by_sign_up", Side::Stay),
    ("departure_apps", Side::Stay),
    // Digits for signing up to it, which are over in an hour.
    ("email_codes", Side::Again),
    ("front_checks", Side::Again),
    ("front_sessions", Side::Stay),
    // It brings no app that is gone, and whoever was invited is still invited.
    ("invitations", Side::Stay),
    ("jobs", Side::Stay),
    ("key_apps", Side::Again),
    ("keys", Side::Stay),
    // It puts nothing first once the app is gone.
    ("last_chosen", Side::Stay),
    ("last_opened", Side::Stay),
    ("last_told", Side::Stay),
    ("looks", Side::Again),
    ("not_told", Side::Stay),
    // A no to one of them still counts.
    ("offers_taken_back", Side::Stay),
    ("oidc_connections", Side::Again),
    // A customer of it stays, and from then on is nobody's customer.
    ("organizations", Side::Stay),
    ("pending_requests", Side::Stay),
    ("provisioning", Side::Again),
    // What was shown is worked out anew. Whose an account is by a yes to it is in `app_accounts`.
    ("provisioning_previews", Side::Again),
    ("provisioning_steps", Side::Again),
    ("refresh_tokens", Side::Stay),
    ("removed_apps", Side::Stay),
    ("roles", Side::Again),
    // The next page asks an owner anew.
    ("said_to_be_one", Side::Again),
    ("saml_addresses", Side::ForGood),
    // To the app, one that is added again is the same, and it is held to what the first was told.
    ("saml_app_ids", Side::Stay),
    ("saml_apps_staying", Side::Again),
    ("saml_connections", Side::ForGood),
    ("saml_names", Side::Stay),
    ("saml_other_accounts", Side::Stay),
    ("saml_person_ids", Side::ForGood),
    ("saml_requests", Side::Again),
    // The organization that people went into stays, with all of them.
    ("sign_ups", Side::Again),
    ("told_addresses", Side::Stay),
];

/// Refusal R26. A new table that says something of an app is red here until it is said on which side it is.
#[tokio::test]
async fn whatever_is_kept_with_an_app_is_on_one_side() {
    let fixture = Fixture::create().await;
    // What goes with an app by its foreign keys, however many lie between, and what has an app in it.
    let found = "WITH RECURSIVE goes AS (
            SELECT 'hallkeep.apps'::regclass::oid AS id
            UNION SELECT c.conrelid FROM pg_constraint c JOIN goes g ON g.id = c.confrelid
            WHERE c.contype = 'f' AND c.confdeltype = 'c')
        SELECT string_agg(concat_ws(' ', c.relname, CASE WHEN g.id IS NULL THEN 'stays' ELSE 'goes' END),
            ', ' ORDER BY c.relname)
        FROM pg_class c LEFT JOIN goes g ON g.id = c.oid
        WHERE c.relnamespace = 'hallkeep'::regnamespace AND c.relkind IN ('r', 'p')
            AND c.relname <> 'apps' AND (g.id IS NOT NULL OR EXISTS (
                SELECT FROM pg_attribute a WHERE a.attrelid = c.oid AND a.attnum > 0
                    AND NOT a.attisdropped AND a.attname ~ '(^|_)apps?(_|$)'))";
    let found = fixture.database.value(found).await;
    let found = found.split(", ").map(|one| one.split_once(' ').unwrap());
    let (found, become_of): (Vec<_>, Vec<_>) = found.unzip();
    assert_eq!(found, SIDES.map(|(table, _)| table));
    for ((table, side), becomes) in SIDES.into_iter().zip(become_of) {
        let is_so = match side {
            Side::ForGood => true,
            Side::Again => becomes == "goes",
            Side::Stay => becomes == "stays",
        };
        assert!(
            is_so,
            "{table} {becomes}, and is said to be on the side {side:?}"
        );
    }
}
