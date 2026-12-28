//! What a file says of an app that uses SAML, done by a plan (ticket 32e-4). It is held to all that the same is
//! held to by itself, and here is what a plan adds to that.

use hallkeep_core::{
    Acting, AppId, At, Holder, Management, Mention, Misfit, Plan, PlanFailure, Plans, Ref, Risk,
    SamlAddress, SamlApps, SamlChange, SamlDoes, SamlFailure, SamlLogins, SamlMove, Spot, Wanted,
    WantedApp, WantedSaml,
};

use super::tests::{ANSWERS, add, admin, connection, key, new, now, shown, waits};
use crate::Store;
use crate::error::{Error, Result};
use crate::manage::tests::agent;
use crate::testing::{Fixture, Side, patient};
use hallkeep_core::{Event, Failure, PlanFault, Role};
use sqlx::{AssertSqlSafe, Executor};

const ID: &str = "https://notes.example.com";

fn at<T>(is: T) -> At<T> {
    At {
        spot: Spot::default(),
        is,
    }
}

fn answers_at(to: &str) -> Option<At<Vec<SamlAddress>>> {
    Some(at(vec![SamlAddress {
        address: to.to_owned(),
        number: None,
    }]))
}

/// What the fixture's own file says of an app.
fn file(app: &str, saml: WantedSaml) -> Wanted {
    let app = WantedApp {
        name: app.to_owned(),
        title: Some(app.to_uppercase()),
        saml: Some(Box::new(saml)),
        ..WantedApp::default()
    };
    Wanted {
        file: "main".to_owned(),
        apps: vec![app],
        ..Wanted::default()
    }
}

/// A new app, which is answered here.
fn made(to: &str) -> Wanted {
    let saml = WantedSaml {
        id: Some(at(ID.to_owned())),
        addresses: answers_at(to),
        ..WantedSaml::default()
    };
    file("notes", saml)
}

/// A plan that moves the fixture's app.
pub(super) async fn moves(store: &Store, by: &Acting, side: &Side, to: &str) -> Plan {
    let app = store.app(by, &Ref::Id(side.app)).await.unwrap();
    let saml = WantedSaml {
        addresses: answers_at(to),
        ..WantedSaml::default()
    };
    let mut wanted = file(&app.name, saml);
    wanted.apps[0].title = Some(app.title);
    store.make_plan(by, &wanted, now()).await.unwrap()
}

async fn apply(store: &Store, by: &Acting, plan: &Plan) -> Result<Plan> {
    let key = key(by.organization());
    store.apply_plan_with_key(by, plan.id, &key, now()).await
}

/// All of the organization that a plan could leave something in.
async fn everything(fixture: &Fixture) -> String {
    let all = [
        "apps",
        "saml_connections",
        "saml_addresses",
        "saml_app_ids",
        "saml_other_accounts",
        "saml_keys",
        "audit_log",
        "managed",
    ];
    let all = all
        .map(|table| format!("(SELECT string_agg(t::text, ',' ORDER BY t::text) FROM {table} t)"));
    let sql = format!("SELECT md5(concat_ws('|', {}))", all.join(", "));
    fixture.database.value(sql).await
}

/// The app is there as the file says, and so is the key that signs what it is told. Without one nothing is.
#[tokio::test]
async fn an_app_comes_with_the_key_that_it_needs() {
    let fixture = shown().await;
    let (store, a) = (&fixture.store, &fixture.a);
    fixture.database.run("DELETE FROM saml_keys").await;
    let by = admin(&fixture, a).await;
    let plan = store.make_plan(&by, &made(ANSWERS), now()).await.unwrap();
    assert!(plan.tells.adds_saml());

    let before = everything(&fixture).await;
    let without = store.apply_plan(&by, plan.id, now()).await;
    assert!(matches!(without, Err(Error::Refused { .. })), "{without:?}");
    assert_eq!(everything(&fixture).await, before);

    let applied = apply(store, &by, &plan).await.unwrap();
    assert!(applied.applied_at.is_some());
    let notes = store.saml_app(&by, &Ref::Name("notes".to_owned())).await;
    let mut usual = connection(ID, ANSWERS);
    usual.attributes = Vec::new();
    assert_eq!(notes.unwrap().connection, usual);
    let signs = store.saml_keys(&by).await.unwrap().unwrap().active().id;

    // Another one is added with the key that is there.
    let mut other = made("https://notes.example.com/other");
    other.apps[0].name = "other".to_owned();
    let other = store.make_plan(&by, &other, now()).await.unwrap();
    apply(store, &by, &other).await.unwrap();
    let keys = store.saml_keys(&by).await.unwrap().unwrap();
    assert_eq!((keys.active().id, keys.beside().is_none()), (signs, true));
}

/// Refusals R26 and R44. A plan is no way round a person's word on who counts as whom, whatever agents may do
/// alone, and whoever only asks whether it would wait leaves nothing behind.
#[tokio::test]
async fn an_agent_waits_with_a_plan_as_with_the_change_alone() {
    for act_alone in [false, true] {
        for how in ["the id of another", "another account", "another address"] {
            let fixture = shown().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let by = admin(&fixture, a).await;
            let first = new("first", connection(ID, ANSWERS));
            add(store, &by, &first).await.unwrap();
            let to = "https://notes.example.com/other";
            if how == "another address" {
                let mut second = new("notes", connection(ID, to));
                second.another_account = true;
                add(store, &by, &second).await.unwrap();
            }
            let alone = format!(
                "UPDATE organizations SET agents_need_approval = {}",
                !act_alone
            );
            fixture.database.run(alone).await;
            let robot = agent(store, a, "caller", [5; 32]).await.0;
            let mut wanted = match how {
                "another address" => made("https://notes.example.com/new"),
                _ => made(to),
            };
            wanted.apps[0].saml.as_mut().unwrap().another_account = how == "another account";
            let plan = store.make_plan(&robot, &wanted, now()).await.unwrap();
            let before = everything(&fixture).await;
            let needs = store.would_wait(&robot, plan.id, now()).await;
            assert_eq!(needs, Ok(Some(Role::Admin)), "{how}");
            assert_eq!(everything(&fixture).await, before, "{how}");

            let asked = waits(apply(store, &robot, &plan).await);
            assert!(
                asked.risks.contains(&Risk::ChangesWhoIsWho),
                "{how}: {asked:?}"
            );
            let shared = |event: &Event| matches!(event, Event::SamlIdShared { .. });
            assert!(asked.events.iter().any(shared), "{how}: {asked:?}");
            assert_eq!(everything(&fixture).await, before, "{how}");
            apply(store, &by, &plan).await.unwrap();
        }
    }
}

/// Refusal R44. What was said of the people of an app holds its id also against a plan, before it is made and
/// when it is said after that.
#[tokio::test]
async fn an_app_with_ids_given_by_hand_keeps_its_own_in_a_plan() {
    let fixture = shown().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = admin(&fixture, a).await;
    let notes = new("notes", connection(ID, ANSWERS));
    let app = Ref::Id(add(store, &by, &notes).await.unwrap().app.id);
    let mut other = made(ANSWERS);
    other.apps[0].saml.as_mut().unwrap().id = Some(at("https://other.example.com".to_owned()));
    let plan = store.make_plan(&by, &other, now()).await.unwrap();

    let who = a.member.membership;
    let to = Holder::Person(who);
    let given = store.grant(&by, &app, &to, None, None, now()).await;
    given.unwrap();
    let set = async |called| {
        let set = store.set_saml_person_id(&by, &app, who, called, &[]).await;
        set.unwrap();
    };
    set(Some("boss")).await;
    let changed = apply(store, &by, &plan).await;
    let is_changed = matches!(
        &changed,
        Err(Error::Management(Failure::Plan(PlanFailure::Changed(_))))
    );
    assert!(is_changed, "{changed:?}");
    let refused = store.make_plan(&by, &other, now()).await;
    let Err(Error::Management(Failure::Plan(PlanFailure::Misfits(faults)))) = refused else {
        panic!("{refused:?}");
    };
    assert!(matches!(
        faults.first[..],
        [PlanFault {
            why: Misfit::SamlIdFixed,
            ..
        }]
    ));
    // By itself it is refused in the same words.
    let alone = SamlChange {
        id: Some("https://other.example.com".to_owned()),
        ..SamlChange::default()
    };
    let alone = store.change_saml_app(&by, &app, None, &alone).await;
    assert_eq!(alone, Err(SamlFailure::IdFixed.into()));

    set(None).await;
    let plan = store.make_plan(&by, &other, now()).await.unwrap();
    apply(store, &by, &plan).await.unwrap();
}

/// Refusal R44. So does a word of two accounts, which a plan says at its line before anything is done.
#[tokio::test]
async fn an_app_that_is_another_account_keeps_its_id_in_a_plan() {
    let fixture = shown().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = admin(&fixture, a).await;
    let mut notes = new("notes", connection(ID, ANSWERS));
    let second = new("second", connection(ID, "https://notes.example.com/second"));
    add(store, &by, &second).await.unwrap();
    notes.another_account = true;
    add(store, &by, &notes).await.unwrap();
    let mut other = made(ANSWERS);
    other.apps[0].saml.as_mut().unwrap().id = Some(at("https://other.example.com".to_owned()));
    let refused = store.make_plan(&by, &other, now()).await;
    let Err(Error::Management(Failure::Plan(PlanFailure::Misfits(faults)))) = refused else {
        panic!("{refused:?}");
    };
    let why: Vec<_> = faults.first.iter().map(|fault| &fault.why).collect();
    assert_eq!(why, [&Misfit::SamlIdFixed]);
}

/// Whoever is on their way in holds the sign-ins of the app first and the app after that, so a plan that waits
/// for them holds nothing of the app yet. Otherwise each would wait for the other.
#[tokio::test]
async fn a_plan_that_waits_for_a_sign_in_holds_nothing_of_the_app() {
    let fixture = shown().await;
    let (store, a) = (patient(&fixture.store), &fixture.a);
    let by = admin(&fixture, a).await;
    let mut wanted = made("https://notes.example.com/aside");
    let notes = new("notes", connection(ID, ANSWERS));
    let id = add(&store, &by, &notes).await.unwrap().app.id;
    // That is changed before how it is connected.
    wanted.apps[0].title = Some("Renamed".to_owned());
    let plan = store.make_plan(&by, &wanted, now()).await.unwrap();

    let mut comes = fixture.database.superuser().await;
    let holds =
        format!("BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('saml app {id}', 0))");
    comes.execute(AssertSqlSafe(holds)).await.unwrap();
    let applied = tokio::spawn({
        let (store, by, plan) = (store.clone(), by.clone(), plan.clone());
        async move { apply(&store, &by, &plan).await }
    });
    fixture.database.until_one_waits().await;
    let app = format!("SELECT FROM apps WHERE id = '{id}' FOR UPDATE NOWAIT; COMMIT");
    comes.execute(AssertSqlSafe(app)).await.unwrap();
    applied.await.unwrap().unwrap();
    let is = store.app(&by, &Ref::Id(id)).await.unwrap();
    assert_eq!(is.title, "Renamed");
}

/// How many people it is about changes with everybody who signs in, so a plan says it as it is when it is done,
/// and is not refused for it.
#[tokio::test]
async fn how_many_wait_is_counted_when_the_plan_is_made_and_when_it_is_done() {
    let fixture = shown().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = admin(&fixture, a).await;
    let first = new("notes", connection(ID, ANSWERS));
    let mut second = new("second", connection(ID, "https://notes.example.com/second"));
    second.another_account = true;
    let first = add(store, &by, &first).await.unwrap().app;
    let second = add(store, &by, &second).await.unwrap().app.id;
    let boss = async |app: AppId, who| {
        let app = Ref::Id(app);
        let set = store.set_saml_person_id(&by, &app, who, Some("boss"), &[]);
        set.await.unwrap();
    };
    boss(first.id, a.member.membership).await;
    let wanted = made("https://notes.example.com/aside");
    let plan = store.make_plan(&by, &wanted, now()).await.unwrap();
    let told = |plan: &Plan| {
        let [one] = &plan.tells.saml[..] else {
            panic!("{:?}", plan.tells.saml)
        };
        assert_eq!((one.app, &*one.name), (Some(first.id), "notes"));
        one.does.clone()
    };
    let moves = |people| SamlDoes {
        moves: SamlMove {
            apps: 1,
            people,
            of_others: false,
        },
        ..SamlDoes::default()
    };
    assert_eq!(told(&plan), moves(0));
    boss(second, a.admin.membership).await;
    // Whoever looks at the plan sees what was so then.
    let shown = store.plan(&by, plan.id, now()).await.unwrap();
    assert_eq!(told(&shown), moves(0));
    let alone = SamlChange {
        addresses: answers_at("https://notes.example.com/aside").map(|one| one.is),
        ..SamlChange::default()
    };
    let alone = store.saml_would(&by, &Ref::Id(first.id), &alone).await;
    assert_eq!(alone, Ok(moves(2)));
    let applied = apply(store, &by, &plan).await.unwrap();
    assert_eq!(told(&applied), moves(2));
    let shown = store.plan(&by, plan.id, now()).await.unwrap();
    assert_eq!(told(&shown), moves(2));
}

/// Refusal R44. An address that another app got in the meantime is told before anything is done.
#[tokio::test]
async fn an_address_that_was_taken_since_ends_the_plan() {
    let fixture = shown().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = admin(&fixture, a).await;
    let plan = store.make_plan(&by, &made(ANSWERS), now()).await.unwrap();
    let first = new("first", connection(ID, ANSWERS));
    let first: Mention<AppId> = add(store, &by, &first).await.unwrap().app;
    let before = everything(&fixture).await;
    let refused = apply(store, &by, &plan).await;
    let Err(Error::Management(Failure::Plan(why))) = refused else {
        panic!("{refused:?}");
    };
    match why {
        PlanFailure::Changed(_) => {}
        PlanFailure::Misfits(faults) => {
            assert_eq!(faults.first[0].why, Misfit::SamlAddressTaken(first.name))
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(everything(&fixture).await, before);
}
