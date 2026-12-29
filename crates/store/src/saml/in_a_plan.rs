//! What a file says of an app that uses SAML, done by a plan (ticket 32e-4). It is held to all that the same is
//! held to by itself, and here is what a plan adds to that.

use hallkeep_core::{
    Acting, AppId, At, Holder, Management, Mention, Misfit, NotAllowed, Plan, PlanFailure, Plans,
    Ref, Risk, SamlAccount, SamlAddress, SamlAppBefore, SamlApps, SamlChange, SamlDoes,
    SamlFailure, SamlLogins, SamlMove, SamlNameThere, Spot, Wanted, WantedApp, WantedSaml,
};

use super::names::remember;
use super::tests::{
    ANSWERS, add, admin, agent_of_owners, connection, is_owner, key, new, now, shown, waits,
};
use crate::Store;
use crate::error::{Error, Result};
use crate::manage::tests::{agent, inside};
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
    moves_app(store, by, &Ref::Id(side.app), to).await
}

/// A plan that moves this one.
pub(super) async fn moves_app(store: &Store, by: &Acting, app: &Ref<AppId>, to: &str) -> Plan {
    let app = store.app(by, app).await.unwrap();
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
        "saml_apps_staying",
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
    fixture
        .database
        .run("DELETE FROM saml_apps_staying; DELETE FROM saml_keys")
        .await;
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

/// Refusal R44. A plan is judged when it is done, by what all of its apps are then: whichever of them says that it is
/// another account, and whichever moves.
#[tokio::test]
async fn two_apps_come_to_one_place_in_a_plan_by_a_role_that_reaches_who_shares_a_name() {
    const FIRST: &str = "https://notes.example.com/first";
    const SECOND: &str = "https://notes.example.com/second";
    const OTHER: &str = "https://other.example.com";
    // The id that the second one has before and where, whether the first one says so, and what the second becomes.
    for (id, was_at, says, (gets, to)) in [
        (OTHER, SECOND, false, (ID, SECOND)),
        (OTHER, SECOND, true, (ID, SECOND)),
        (
            OTHER,
            "https://other.example.com/saml",
            false,
            (OTHER, "https://notes.example.com/first/"),
        ),
        (ID, SECOND, true, (ID, "https://notes.example.com/third")),
        (ID, SECOND, true, (ID, "https://notes.example.com/first/?x")),
    ] {
        let how = format!("{id} {says} {gets} {to}");
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let first = new("first", connection(ID, FIRST));
        let mut second = new("second", connection(id, was_at));
        second.another_account = id == ID;
        let first = add(store, &by, &first).await.unwrap().app.id;
        let second = add(store, &by, &second).await.unwrap().app.id;
        // Each knows one of them by the address of the member.
        let address = "SELECT address::text FROM memberships WHERE id = ";
        let address = format!("{address}'{}'", a.member.membership);
        let address = fixture.database.value(address).await;
        remember(&fixture, a, first, &address, 1, &a.member).await;
        remember(&fixture, a, second, &address, 1, &a.admin).await;
        for one in [&a.member, &a.shared] {
            is_owner(&fixture, one).await;
        }
        let owner = inside(store, a, &a.shared).await;
        let robot = agent_of_owners(store, a, "runs-it", [6; 32]).await;

        let mut wanted = made(FIRST);
        wanted.apps.extend(made(to).apps);
        for ((app, name), id) in wanted
            .apps
            .iter_mut()
            .zip(["first", "second"])
            .zip([ID, gets])
        {
            app.name = name.to_owned();
            app.title = Some(name.to_uppercase());
            app.saml.as_mut().unwrap().id = Some(at(id.to_owned()));
            app.saml.as_mut().unwrap().another_account = says && name == "first";
        }
        let plan = store.make_plan(&by, &wanted, now()).await.unwrap();
        let before = everything(&fixture).await;
        let refused = apply(store, &by, &plan).await;
        assert_eq!(refused, Err(NotAllowed::AboveOwnRole.into()), "{how}");
        assert_eq!(everything(&fixture).await, before, "{how}");
        let asks = store.make_plan(&robot, &wanted, now()).await.unwrap();
        let needs = store.would_wait(&robot, asks.id, now()).await;
        assert_eq!(needs, Ok(Some(Role::Owner)), "{how}");
        let plan = store.make_plan(&owner, &wanted, now()).await.unwrap();
        apply(store, &owner, &plan).await.unwrap();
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
        let set = store
            .set_saml_person_id(&by, &app, who, called, &[], None)
            .await;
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

/// Refusal R44. A plan does one app after the other, and either of two can say that they are two accounts: the one
/// that is made first too, and the one that is there and gets the id only now.
#[tokio::test]
async fn two_accounts_are_two_whichever_of_them_says_so() {
    const OTHER: &str = "https://other.example.com";
    // How each is there before, by its id, and then what the plan says of it.
    for (was, first_says, second_says) in [
        ([None, None], true, false),
        ([None, None], false, true),
        ([None, None], true, true),
        ([None, Some(OTHER)], true, false),
        ([None, Some(OTHER)], false, true),
        ([Some(OTHER), Some(OTHER)], true, false),
        ([Some(OTHER), Some(OTHER)], false, true),
        // It has the id, and moves to another address.
        ([None, Some(ID)], true, false),
        ([None, Some(ID)], false, true),
        ([Some(ID), Some(ID)], true, false),
        ([Some(ID), Some(ID)], false, true),
    ] {
        let how = format!("{was:?} {first_says} {second_says}");
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let mut wanted = made("https://first.example.com");
        wanted.apps.extend(made("https://second.example.com").apps);
        for (at, (id, says)) in was.into_iter().zip([first_says, second_says]).enumerate() {
            let name = ["first", "second"][at];
            if let Some(id) = id {
                let mut is = new(
                    name,
                    connection(id, &format!("https://{name}.example.com/was")),
                );
                is.another_account = at == 1;
                add(store, &by, &is).await.unwrap();
            }
            let app = &mut wanted.apps[at];
            app.name = name.to_owned();
            app.title = Some(name.to_owned());
            app.saml.as_mut().unwrap().another_account = says;
        }
        // What was said while they had another id is about that one.
        fixture
            .database
            .run(format!(
                "DELETE FROM saml_other_accounts WHERE entity_id = '{OTHER}'"
            ))
            .await;
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let plan = store.make_plan(&robot, &wanted, now()).await.unwrap();
        for one in &plan.tells.saml {
            assert_eq!(one.does, SamlDoes::default(), "{how}: {}", one.name);
        }
        let asked = waits(apply(store, &robot, &plan).await);
        let accounts = |events: &[Event]| -> Vec<SamlAccount> {
            let others = events.iter().filter_map(|event| match event {
                Event::SamlIdShared { others, .. } => Some(others),
                _ => None,
            });
            let others = others.flatten().filter(|one| one.saml_id == ID);
            others.map(|one| one.account).collect()
        };
        let told = accounts(&asked.events);
        assert!(!told.is_empty(), "{how}");
        assert!(
            told.iter().all(|one| *one == SamlAccount::Another),
            "{how}: {told:?}"
        );

        apply(store, &by, &plan).await.unwrap();
        let pairs = format!(
            "SELECT string_agg(DISTINCT least(a.name, b.name) || ' ' || greatest(a.name, b.name), ',')
            FROM saml_other_accounts o JOIN apps a ON a.id = o.app_id JOIN apps b ON b.id = o.other_app_id
            WHERE o.entity_id = '{ID}'"
        );
        assert_eq!(fixture.database.value(pairs).await, "first second", "{how}");
    }
}

/// What an app says under another id that it gets does not go on under the one that it gives up.
#[tokio::test]
async fn a_word_under_another_id_does_not_hold_the_one_from_before() {
    let fixture = shown().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = admin(&fixture, a).await;
    add(
        store,
        &by,
        &new("goes", connection(ID, "https://goes.example.com")),
    )
    .await
    .unwrap();
    let mut stays = new("stays", connection(ID, "https://stays.example.com"));
    stays.another_account = true;
    add(store, &by, &stays).await.unwrap();

    let mut wanted = made("https://goes.example.com");
    wanted
        .apps
        .extend(made("https://stays.example.com/new").apps);
    for (app, name) in wanted.apps.iter_mut().zip(["goes", "stays"]) {
        app.name = name.to_owned();
        app.title = Some(name.to_owned());
    }
    let goes = wanted.apps[0].saml.as_mut().unwrap();
    goes.id = Some(at("https://other.example.com".to_owned()));
    goes.another_account = true;
    let plan = store.make_plan(&by, &wanted, now()).await.unwrap();
    let moves = plan
        .tells
        .saml
        .iter()
        .map(|one| (&*one.name, one.does.moves.apps));
    assert_eq!(moves.collect::<Vec<_>>(), [("goes", 0), ("stays", 1)]);
}

/// Refusal R44. What one app says is said of itself alone, so two others that get the id with it are one.
#[tokio::test]
async fn a_word_of_one_app_in_a_plan_is_none_of_two_others() {
    let fixture = shown().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let mut wanted = Wanted::default();
    for name in ["first", "second", "third"] {
        let mut one = made(&format!("https://{name}.example.com"));
        one.apps[0].name = name.to_owned();
        one.apps[0].title = Some(name.to_owned());
        one.apps[0].saml.as_mut().unwrap().another_account = name == "first";
        wanted.file = one.file;
        wanted.apps.extend(one.apps);
    }
    let robot = agent(store, a, "caller", [5; 32]).await.0;
    let plan = store.make_plan(&robot, &wanted, now()).await.unwrap();
    let same = |name: &str| {
        let one = plan.tells.saml.iter().find(|one| one.name == name);
        one.unwrap().does.same_id.clone()
    };
    assert_eq!(same("first"), [""; 0]);
    assert_eq!(
        (same("second"), same("third")),
        (vec!["third".to_owned()], vec!["second".to_owned()])
    );
    // Each two of them are told once, at the later one.
    let asked = waits(apply(store, &robot, &plan).await);
    let told = asked.events.iter().filter_map(|event| match event {
        Event::SamlIdShared { app, others, .. } => Some((app, others)),
        _ => None,
    });
    let told = told.flat_map(|(app, others)| {
        let of = move |one: &SamlAppBefore| (app.name.clone(), one.app.name.clone(), one.account);
        others.iter().map(of)
    });
    let is = |app: &str, other: &str, account| (app.to_owned(), other.to_owned(), account);
    assert_eq!(
        told.collect::<Vec<_>>(),
        [
            is("second", "first", SamlAccount::Another),
            is("third", "first", SamlAccount::Another),
            is("third", "second", SamlAccount::Same)
        ]
    );
}

/// Whoever is on their way in holds the sign-ins of the app first and the app after that, so a plan that waits
/// for them holds nothing of the app yet. Otherwise each would wait for the other.
#[tokio::test]
async fn a_plan_that_waits_for_a_sign_in_holds_nothing_of_the_app() {
    for beside in [None, Some("is made"), Some("moves")] {
        waits_and_holds_nothing(beside).await;
    }
}

/// The app is connected otherwise by the plan, or another one gets to its place.
async fn waits_and_holds_nothing(beside: Option<&str>) {
    let fixture = shown().await;
    let (store, a) = (patient(&fixture.store), &fixture.a);
    let by = admin(&fixture, a).await;
    let to = beside.map_or("https://notes.example.com/aside", |_| ANSWERS);
    let mut wanted = made(to);
    let notes = new("notes", connection(ID, ANSWERS));
    let id = add(&store, &by, &notes).await.unwrap().app.id;
    // That is changed before how it is connected.
    wanted.apps[0].title = Some("Renamed".to_owned());
    if let Some(how) = beside {
        const OTHER: &str = "https://other.example.com";
        if how == "moves" {
            let second = new(
                "second",
                connection(OTHER, "https://other.example.com/saml"),
            );
            add(&store, &by, &second).await.unwrap();
        }
        let mut second = made(ANSWERS).apps.remove(0);
        second.name = "second".to_owned();
        second.title = Some("SECOND".to_owned());
        second.saml.as_mut().unwrap().id = Some(at(OTHER.to_owned()));
        wanted.apps.push(second);
    }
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
    let boss = async |app: AppId, who, was: &[_]| {
        let app = Ref::Id(app);
        let kept = Some(SamlNameThere::Kept);
        let set = store.set_saml_person_id(&by, &app, who, Some("boss"), was, kept);
        set.await.unwrap();
    };
    boss(first.id, a.member.membership, &[]).await;
    let wanted = made("https://notes.example.com/aside");
    let plan = store.make_plan(&by, &wanted, now()).await.unwrap();
    let told = |plan: &Plan| {
        let [one] = &plan.tells.saml[..] else {
            panic!("{:?}", plan.tells.saml)
        };
        assert_eq!((one.app, &*one.name), (Some(first.id), "notes"));
        one.does.clone()
    };
    let names = "SELECT string_agg(name, ',' ORDER BY name) FROM memberships WHERE id IN";
    let (sam, me) = (a.member.membership, a.admin.membership);
    let names = format!("{names} ('{sam}', '{me}')");
    let names = fixture.database.value(names).await;
    let names: Vec<_> = names.split(',').map(str::to_owned).collect();
    let moves = |people| SamlDoes {
        moves: SamlMove {
            apps: 1,
            people,
            who: names.clone().split_off(if people == 0 { 2 } else { 0 }),
            at: vec!["SECOND".to_owned(); usize::from(people > 0)],
            ..SamlMove::default()
        },
        ..SamlDoes::default()
    };
    assert_eq!(told(&plan), moves(0));
    boss(second, a.admin.membership, &[a.member.membership]).await;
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

/// Two apps that get to one place by the same plan meet there, and one that gets there by its id alone is counted too.
#[tokio::test]
async fn who_waits_by_a_plan_is_counted_as_it_leaves_all_of_its_apps() {
    const OTHER: &str = "https://other.example.com";
    const THIRD: &str = "https://third.example.com/saml";
    const SECOND: &str = "https://notes.example.com/second";
    for (to, id, says, who_waits) in [
        ([THIRD, "https://third.example.com/saml/"], OTHER, false, 2),
        ([ANSWERS, SECOND], ID, false, 1),
        ([ANSWERS, SECOND], ID, true, 1),
        ([THIRD, SECOND], OTHER, false, 0),
    ] {
        let how = format!("{to:?} {id} {says}");
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let first = new("first", connection(ID, ANSWERS));
        let second = new("second", connection(OTHER, SECOND));
        let first = add(store, &by, &first).await.unwrap().app.id;
        let second = add(store, &by, &second).await.unwrap().app.id;
        let address = "SELECT address::text FROM memberships WHERE id = ";
        let address = format!("{address}'{}'", a.member.membership);
        let address = fixture.database.value(address).await;
        remember(&fixture, a, first, &address, 1, &a.member).await;
        remember(&fixture, a, second, &address, 1, &a.admin).await;
        let mut wanted = made(to[0]);
        wanted.apps.extend(made(to[1]).apps);
        for (app, (name, id)) in wanted.apps.iter_mut().zip([("first", ID), ("second", id)]) {
            app.name = name.to_owned();
            app.title = Some(name.to_uppercase());
            app.saml.as_mut().unwrap().id = Some(at(id.to_owned()));
            app.saml.as_mut().unwrap().another_account = says && name == "second";
        }
        let plan = store.make_plan(&by, &wanted, now()).await.unwrap();
        let most = plan.tells.saml.iter().map(|one| one.does.moves.people);
        assert_eq!(most.max(), Some(who_waits), "{how}: {:?}", plan.tells.saml);
        let applied = apply(store, &by, &plan).await.unwrap();
        assert_eq!(applied.tells.saml, plan.tells.saml, "{how}");
    }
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
