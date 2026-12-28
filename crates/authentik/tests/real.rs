//! Against a real authentik: scripts/test-authentik.
#![cfg(test)]

mod filled;

use std::collections::BTreeSet;

use filled::{APPS, Authentik, Person, company};
use hallkeep_authentik::{
    ByLog, Condition, Connection, Database, Differs, Digits, Form, Moving, NotOpened, NotRead,
    Said, SecondStep, Secret, TheirApp, TheirPerson, Why, Wrote,
};
use hallkeep_keys::{Checked, Password, Totp};
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection as _, PgConnection};
use time::{Duration, OffsetDateTime};

fn as_reader(authentik: &Authentik, token: &str) -> hallkeep_authentik::Authentik {
    let token = Secret::new(token.to_owned());
    hallkeep_authentik::Authentik::at(&authentik.at, token, false).unwrap()
}

fn comes(person: &Person) -> bool {
    !person.disabled && person.kind != "service_account"
}

fn who(moving: &Moving, app: &str) -> BTreeSet<TheirPerson> {
    let app = &moving.apps[&TheirApp(app.to_owned())];
    app.access.who(&moving.groups)
}

/// One after the other, since filling one takes longer than all that is asked of it.
#[tokio::test]
#[ignore = "needs the authentik of scripts/test-authentik"]
async fn a_real_one_is_read_and_nobody_gets_in_who_could_not() {
    let authentik = Authentik::started().await;
    let people = company();
    let ids = authentik.fill(&people).await;
    let ids: Vec<_> = people
        .iter()
        .zip(ids.into_iter().map(TheirPerson))
        .collect();
    let reader = as_reader(&authentik, &authentik.token);
    let moving = reader.read(&[]).await.unwrap();

    let said = access(&authentik, &reader, &moving, &ids).await;
    its_sign_in_page_lets_in_whoever_gets_in(&authentik, &moving);
    what_ends_is_for_nobody(&authentik, &reader, &moving).await;
    a_yes_to_one_flow(&reader, &ids).await;
    what_does_not_come(&moving, &ids);
    the_plan_reads_the_files(&moving, &said);
    each_app_knows_them_by_what_it_did(&authentik, &reader, &moving, &said).await;
    what_people_prove_themselves_with(&authentik, &reader, &moving, &ids).await;
    what_only_its_database_has(&authentik, &reader, &ids).await;
    who_changed_their_own_details(&authentik, &reader, &ids).await;
    who_can_change_an_address(&authentik, &reader, &ids).await;
    a_setting_closes_what_is_given_to_nobody(&authentik, &reader, &moving).await;
    let another = as_reader(&authentik, &authentik.token_of_another().await);
    let refused = another.read(&[]).await.unwrap_err();
    assert_eq!(refused, NotRead::NeedsSuperuser);
    // Late, since it closes nearly everything.
    a_condition_on_signing_in(&authentik, &reader).await;
    // Last, since nobody before it counts with one more person.
    who_signed_themselves_up(&authentik, &reader).await;
}

async fn access(
    authentik: &Authentik,
    reader: &hallkeep_authentik::Authentik,
    moving: &Moving,
    ids: &[(&Person, TheirPerson)],
) -> Said {
    // The filling is what all of this rests on, so authentik itself says whether it is as written down.
    let said = reader.says(moving).await.unwrap();
    let mut wrong = Vec::new();
    for app in &APPS {
        let id = TheirApp(app.name.to_owned());
        for (person, number) in ids {
            let says = if comes(person) {
                said.opens[&id].contains(number)
            } else {
                authentik.says(app.name, number.0).await
            };
            let is_written = (app.authentik_says)(person);
            let can = who(moving, app.name).contains(number);
            if says != is_written || can != (is_written && comes(person) && !app.for_nobody) {
                wrong.push((app.name, &person.login, says, can));
            }
        }
    }
    assert!(wrong.is_empty(), "{} are not so: {wrong:?}", wrong.len());

    let differences = moving.against(&said);
    assert!(!differences.is_empty());
    for one in differences {
        assert_eq!(one.is, Differs::Announced, "{one:?}");
        assert!(
            APPS.iter()
                .any(|app| app.name == one.app.0 && app.for_nobody)
        );
    }
    said
}

/// The page that people meet, and not only what the API says of it.
fn its_sign_in_page_lets_in_whoever_gets_in(authentik: &Authentik, moving: &Moving) {
    let lets_in = authentik.lets_in();
    assert_eq!(lets_in.len(), 10, "{:?}", lets_in.keys());
    for (name, page) in &lets_in {
        let page: BTreeSet<_> = page.iter().copied().map(TheirPerson).collect();
        // Nobody else comes, a program for one.
        let page = page
            .into_iter()
            .filter(|person| moving.people.contains_key(person));
        let page: BTreeSet<_> = page.collect();
        let app = APPS.iter().find(|app| app.name == name).unwrap();
        let ours = who(moving, name);
        if app.for_nobody {
            assert!(ours.is_empty(), "{name}");
        } else {
            let differs: Vec<_> = ours.symmetric_difference(&page).collect();
            assert!(differs.is_empty(), "{name}: {differs:?}");
        }
        let turns_all_away = ["courier", "kiosk", "vault"].contains(&app.name);
        assert_eq!(page.is_empty(), turns_all_away, "{name}");
    }
}

async fn what_ends_is_for_nobody(
    authentik: &Authentik,
    reader: &hallkeep_authentik::Authentik,
    before: &Moving,
) {
    authentik.give_until_tomorrow("wiki", "Contractors");
    let moving = reader.read(&[]).await.unwrap();
    assert!(who(&moving, "wiki").is_empty());
    let named = |left: &hallkeep_authentik::Left| left.why == Why::ForNobody(Condition::Ends);
    assert_eq!(moving.left.iter().filter(|left| named(left)).count(), 1);
    authentik.take_what_ends();
    let moving = reader.read(&[]).await.unwrap();
    assert_eq!(who(&moving, "wiki"), who(before, "wiki"));
}

async fn a_yes_to_one_flow(reader: &hallkeep_authentik::Authentik, ids: &[(&Person, TheirPerson)]) {
    let before = reader.read(&[]).await.unwrap();
    // Named once, and the one to sign in with is not among them.
    assert_eq!(before.gates.len(), 1, "{:?}", before.gates);
    assert_eq!(before.gates[0].flow, "vault-closed");
    assert_eq!(before.gates[0].apps, [TheirApp("vault".to_owned())]);
    assert!(who(&before, "vault").is_empty());

    let moving = reader.read(&["vault-closed".to_owned()]).await.unwrap();
    let staff = ids
        .iter()
        .filter(|(person, _)| comes(person) && person.is_in("Staff"));
    assert_eq!(who(&moving, "vault"), staff.map(|(_, id)| *id).collect());
    for app in APPS.iter().filter(|app| app.name != "vault") {
        assert_eq!(who(&moving, app.name), who(&before, app.name));
    }
}

fn what_does_not_come(moving: &Moving, ids: &[(&Person, TheirPerson)]) {
    for (person, id) in ids {
        assert_eq!(
            moving.people.contains_key(id),
            comes(person),
            "{}",
            person.login
        );
    }
    let left = |called: &str, why: &dyn Fn(&Why) -> bool| {
        let found = moving
            .left
            .iter()
            .any(|left| left.called == called && why(&left.why));
        assert!(found, "{called} is not in {:#?}", moving.left);
    };
    left("person003", &|why| *why == Why::Disabled);
    left("person004", &|why| *why == Why::NoAddress);
    left("person006", &|why| *why == Why::Program);
    left("robin@example.com", &|why| {
        *why == Why::SameAddress(vec![ids[1].1, ids[2].1])
    });
    left("handbook", &|why| matches!(why, Why::Pattern(_)));
    left("scanner", &|why| matches!(why, Why::Connection(_)));
    left("ledger", &|why| *why == Why::Saml);
    left("lounge", &|why| *why == Why::Link);
    left(
        "Reception",
        &|why| matches!(why, Why::Below(above) if above.len() == 2),
    );
    // What every authentik has from the beginning is no news.
    let news = moving
        .left
        .iter()
        .filter(|left| matches!(left.why, Why::Flow | Why::ToldMore(_)));
    assert_eq!(news.count(), 0, "{:#?}", moving.left);
    let connection = |app: &str| &moving.apps[&TheirApp(app.to_owned())].connection;
    assert!(
        matches!(connection("rota"), Connection::FrontCheck { host } if host == "rota.example.com")
    );
}

/// Or it would take them for new ones.
async fn each_app_knows_them_by_what_it_did(
    authentik: &Authentik,
    reader: &hallkeep_authentik::Authentik,
    moving: &Moving,
    said: &Said,
) {
    let begun = std::time::Instant::now();
    let told = reader.told(moving, said).await.unwrap();
    let asked: usize = told.keys().map(|app| said.opens[app].len()).sum();
    println!("{asked} times what an app is told: {:?}", begun.elapsed());
    let mut ways = Vec::new();
    for (app, told) in &told {
        let told = told.as_ref().unwrap();
        assert!(
            told.otherwise.is_empty() && told.alike.is_empty(),
            "{app:?}: {told:?}"
        );
        assert_eq!(told.login, Some(false), "{app:?}");
        let known_by = moving.apps[app].known_by.unwrap();
        if !ways.contains(&known_by) {
            ways.push(known_by);
        }
    }
    assert_eq!((told.len(), ways.len()), (10, 6));

    // Code that somebody wrote decides instead, for all in one app.
    authentik.tell_by_code("wiki").await;
    let told = reader.told(moving, said).await.unwrap();
    for (app, told) in &told {
        let told = told.as_ref().unwrap();
        let is_changed = app.0 == "wiki";
        assert_eq!(told.login, Some(is_changed), "{app:?}");
        let opens = if is_changed {
            said.opens[app].clone()
        } else {
            BTreeSet::new()
        };
        assert_eq!(told.otherwise, opens, "{app:?}");
        assert_eq!(!told.alike.is_empty(), is_changed, "{app:?}");
    }
}

async fn what_people_prove_themselves_with(
    authentik: &Authentik,
    reader: &hallkeep_authentik::Authentik,
    moving: &Moving,
    ids: &[(&Person, TheirPerson)],
) {
    authentik.give_second_steps();
    let steps = reader.second_steps(moving).await.unwrap();
    assert_eq!(steps.len(), moving.people.len());
    let has = |at: usize| steps[&ids[at].1].iter().cloned().collect::<Vec<_>>();
    assert_eq!(has(10), [SecondStep::Digits, SecondStep::RecoveryCodes]);
    assert_eq!(has(11), [SecondStep::Passkey]);
    assert_eq!(has(12), [SecondStep::Other("EmailDevice".to_owned())]);
    // Begun and not finished.
    assert_eq!(has(13), []);
    let with = steps.values().filter(|steps| !steps.is_empty());
    assert_eq!(with.count(), 3);
}

/// A password and an app that shows digits work here as they do there, read by the login that docs/moving
/// makes, and that login is refused once it is removed.
async fn what_only_its_database_has(
    authentik: &Authentik,
    reader: &hallkeep_authentik::Authentik,
    ids: &[(&Person, TheirPerson)],
) {
    let address = std::env::var("HALLKEEP_TEST_AUTHENTIK_DATABASE").expect("the script sets this");
    // As on most managed databases: no superuser, but one that may make logins and has authentik's rights.
    let admin = address.replace("//authentik@", "//database_admin@");
    let run = async |address: &str, statements: &str| {
        let mut connection = PgConnection::connect(address).await.unwrap();
        let ran = sqlx::raw_sql(AssertSqlSafe(statements.to_owned()));
        ran.execute(&mut connection).await.unwrap();
        connection.close().await.unwrap();
    };
    let database = |address: &str| {
        let password = Secret::new("not asked for".to_owned());
        Database::at(address, password).unwrap()
    };
    let password = "a blue bicycle by the river";
    let ours = [10, 14].map(|at| ids[at].1);
    for person in ours {
        authentik.give_password(person.0, password).await;
    }
    let moving = reader.read(&[]).await.unwrap();
    let statements = if moving.version.starts_with("2026.11.") {
        include_str!("../../../docs/moving/login-2026.11.sql")
    } else {
        include_str!("../../../docs/moving/login-2026.8.sql")
    };
    run(
        &address,
        "CREATE ROLE database_admin LOGIN CREATEROLE IN ROLE authentik",
    )
    .await;
    run(&admin, statements).await;
    let login = database(&address.replace("//authentik@", "//hallkeep_import@"));
    let read = login.read(&moving).await.unwrap();

    assert!(read.changed.is_empty(), "{:?}", read.changed);
    assert!(
        read.locked.is_empty() && read.everybody_may.is_empty() && !read.has_no_end,
        "{read:?}"
    );
    // Theirs, and that of the admin whom every authentik has from the beginning.
    let forms: Vec<_> = read.passwords.values().map(|one| one.form).collect();
    assert_eq!(forms, [Form::Pbkdf2Sha256 { rounds: 1_000_000 }; 3]);
    for person in ours {
        let theirs = &read.passwords[&person];
        let check = |typed: &str| Password::typed(typed.to_owned()).check(Some(theirs.hash.show()));
        assert_eq!(check(password), Checked::RightAndOld);
        assert_eq!(check("a green bicycle by the river"), Checked::Wrong);
    }

    // Whoever has not finished with theirs is not among them.
    assert!(read.digits.keys().eq([&ids[10].1]), "{:?}", read.digits);
    let [Digits::Come { key, .. }] = read.digits[&ids[10].1].as_slice() else {
        panic!("{:?}", read.digits);
    };
    let digits = Totp::kept(key.show())
        .unwrap()
        .digits_at(OffsetDateTime::now_utc());
    assert!(authentik.takes_digits("person010", &digits));

    // authentik's own login, which is what somebody has at hand.
    let refused = database(&address).read(&moving).await.unwrap_err();
    assert_eq!(
        refused,
        NotOpened::CanDoMore(vec!["it is a superuser".to_owned()])
    );
    run(
        &admin,
        include_str!("../../../docs/moving/login-remove.sql"),
    )
    .await;
    let mut connection = PgConnection::connect(&address).await.unwrap();
    let left = "SELECT count(*) FROM pg_roles WHERE rolname = 'hallkeep_import'";
    let left = sqlx::query_scalar::<_, i64>(left);
    assert_eq!(left.fetch_one(&mut connection).await.unwrap(), 0);
    connection.close().await.unwrap();
    let refused = login.read(&moving).await.unwrap_err();
    assert_eq!(refused, NotOpened::LoginRefused);
}

/// authentik writes it down when somebody does so themselves, and neither what an admin writes for them nor
/// all that was filled in here looks like it.
async fn who_changed_their_own_details(
    authentik: &Authentik,
    reader: &hallkeep_authentik::Authentik,
    ids: &[(&Person, TheirPerson)],
) {
    let moving = reader.read(&[]).await.unwrap();
    authentik.rename(ids[15].1.0, "Written by an admin").await;
    let changed = reader.changed_own(&moving).await.unwrap();
    assert!(
        changed.last.is_empty() && changed.signed_up.is_empty(),
        "{changed:?}"
    );
    // Somebody who chooses a language saves their name with it, and has changed nothing that counts.
    let as_before = &moving.people[&ids[18].1].name;
    authentik.renames_themselves("person018", as_before, "");
    let changed = reader.changed_own(&moving).await.unwrap();
    assert_eq!(changed.wrote[&ids[18].1], Wrote::default());
    assert!(changed.last.is_empty(), "{changed:?}");
    let before = OffsetDateTime::now_utc() - Duration::MINUTE;
    let its_name = &moving.people[&ids[16].1].name;
    authentik.renames_themselves("person016", "Written by themselves", "");
    let with_it = reader.read(&[]).await.unwrap();
    let changed = reader.changed_own(&with_it).await.unwrap();
    assert!(changed.last.keys().eq([&ids[16].1]), "{changed:?}");
    // An admin gives them back what they had, and then it is nothing that they wrote.
    authentik.rename(ids[16].1.0, its_name).await;
    let put_back = reader.read(&[]).await.unwrap();
    let changed = reader.changed_own(&put_back).await.unwrap();
    assert_eq!(changed.wrote[&ids[16].1], Wrote::default());
    authentik.rename(ids[16].1.0, "Written by themselves").await;
    let moving = reader.read(&[]).await.unwrap();
    let changed = reader.changed_own(&moving).await.unwrap();
    assert!(changed.last.keys().eq([&ids[16].1]), "{changed:?}");
    assert!(changed.last[&ids[16].1] > before, "{changed:?}");
    // Their page has all of it. They signed in as the same before, and an admin made them with another name.
    let wrote = changed.wrote[&ids[16].1];
    assert_eq!(
        (wrote.login, wrote.upn, wrote.any),
        (ByLog::Same, ByLog::Same, ByLog::Changed)
    );
    assert!(!moving.writes_attributes);
    assert_eq!(moving.log_kept, "days=365");

    // The one it was done to, and not the admin who did it.
    authentik.renames_themselves("person017", "Written as them", "akadmin");
    let moving = reader.read(&[]).await.unwrap();
    let changed = reader.changed_own(&moving).await.unwrap();
    let last: Vec<_> = changed.last.keys().collect();
    assert_eq!(last, [&ids[16].1, &ids[17].1], "{changed:?}");
    assert!(changed.signed_up.is_empty(), "{changed:?}");
}

async fn who_signed_themselves_up(authentik: &Authentik, reader: &hallkeep_authentik::Authentik) {
    let signed_up = TheirPerson(authentik.signs_up("herself"));
    let moving = reader.read(&[]).await.unwrap();
    assert!(moving.people.contains_key(&signed_up), "{:?}", moving.left);
    // Its page has the attribute, and the log says that they wrote it.
    assert!(moving.writes_attributes && moving.writes_upn);
    assert!(moving.people[&signed_up].known_as.upn.is_some());
    let changed = reader.changed_own(&moving).await.unwrap();
    assert_eq!(changed.wrote[&signed_up].upn, ByLog::Changed);
    assert!(changed.signed_up.keys().eq([&signed_up]), "{changed:?}");
    assert!(!changed.last.contains_key(&signed_up), "{changed:?}");
    // Its log begins with itself: everybody here was made after that, but for the one that it has from the start.
    let since = changed.since.unwrap();
    let older = moving.people.values().filter(|one| one.made_at < since);
    assert!(older.count() <= 1, "{since}");
}

async fn who_can_change_an_address(
    authentik: &Authentik,
    reader: &hallkeep_authentik::Authentik,
    ids: &[(&Person, TheirPerson)],
) {
    let can = |moving: &Moving| {
        let people = moving.people.iter().filter(|(_, one)| one.changes_address);
        people.map(|(id, _)| *id).collect::<BTreeSet<_>>()
    };
    assert_eq!(can(&reader.read(&[]).await.unwrap()), BTreeSet::new());
    let may = json!({ "goauthentik.io/user/can-change-email": true });
    authentik.set_attributes("Office", may).await;
    let office = ids
        .iter()
        .filter(|(person, _)| comes(person) && person.is_in("Office"));
    let moving = reader.read(&[]).await.unwrap();
    assert_eq!(can(&moving), office.map(|(_, id)| *id).collect());
}

fn the_plan_reads_the_files(moving: &Moving, said: &Said) {
    let files = moving.files("northwind", said, moving.reached()).unwrap();
    let without: Vec<_> = files.without.iter().map(|app| app.0.as_str()).collect();
    assert_eq!(without, ["ledger", "lounge", "scanner"]);
    let (mut groups, mut apps) = (0, 0);
    for file in &files.all {
        let read = hallkeep_config::read(&file.text, &file.name, None);
        let read = read.unwrap_or_else(|faults| panic!("{faults:?}\n{}", file.text));
        assert!(read.secrets.is_empty());
        groups += read.wanted.groups.len();
        apps += read.wanted.apps.len();
    }
    // Two are made: one for the apps that are open to all, and one for the front desk.
    assert_eq!((files.all.len(), apps), (12, 11));
    assert_eq!(groups, moving.groups.len() + 2);
}

/// A setting of the whole installation decides on apps that nothing counts for.
async fn a_setting_closes_what_is_given_to_nobody(
    authentik: &Authentik,
    reader: &hallkeep_authentik::Authentik,
    before: &Moving,
) {
    let person = before.people.keys().next().unwrap().0;
    let open = ["archive", "handbook"];
    // 2026.8 has no dry runs, so `archive` has other bindings there, and none that count.
    for app in open {
        assert!(!who(before, app).is_empty());
    }
    authentik.open_without_bindings(false).await;
    authentik.settles_on(false, "handbook", person).await;
    let moving = reader.read(&[]).await.unwrap();
    for app in &APPS {
        if open.contains(&app.name) {
            assert!(who(&moving, app.name).is_empty(), "{}", app.name);
        } else {
            assert_eq!(who(&moving, app.name), who(before, app.name));
        }
    }
    // A process of authentik that nobody asked for a while gives its first answers by the setting that it
    // had then, however long ago, and only then reads it anew. So all of them are asked once before.
    reader.says(&moving).await.unwrap();
    let said = reader.says(&moving).await.unwrap();
    for app in open {
        assert!(said.opens[&TheirApp(app.to_owned())].is_empty());
    }
    let differences = moving.against(&said);
    assert!(differences.iter().all(|one| one.is == Differs::Announced));
    authentik.open_without_bindings(true).await;
}

/// Whoever is not in this group is not signed in any more, so no app behind it is as it was.
async fn a_condition_on_signing_in(authentik: &Authentik, reader: &hallkeep_authentik::Authentik) {
    let flow = "default-authentication-flow";
    let signs_in = authentik.get(&format!("flows/instances/{flow}/")).await;
    // Another flow has the same stage, and either can come first.
    let stages = authentik.get("flows/bindings/?page_size=100").await;
    let login = stages["results"].as_array().unwrap().iter().find(|stage| {
        stage["target"] == signs_in["pk"]
            && stage["stage_obj"]["name"] == "default-authentication-login"
    });
    let group = authentik.get("core/groups/?name=Staff").await["results"][0]["pk"].clone();
    let bound = json!({ "target": login.unwrap()["policybindingmodel_ptr_id"], "order": 0, "group": group });
    authentik.make("policies/bindings/", bound).await;
    let moving = reader.read(&[]).await.unwrap();
    let gate = moving.gates.iter().find(|gate| gate.flow == flow).unwrap();
    assert!(
        gate.turns_away[0]
            .to_string()
            .contains("the group \"Staff\""),
        "{gate:?}"
    );
    for app in &APPS {
        // A link asks nobody to sign in.
        if app.name != "lounge" {
            assert!(who(&moving, app.name).is_empty(), "{}", app.name);
            assert!(
                gate.apps.contains(&TheirApp(app.name.to_owned())),
                "{}",
                app.name
            );
        }
    }
    let moving = reader.read(&[flow.to_owned()]).await.unwrap();
    assert!(!who(&moving, "wiki").is_empty() && who(&moving, "vault").is_empty());
    // authentik goes on with this flow when no brand names it.
    authentik.remove_brands().await;
    let moving = reader.read(&[]).await.unwrap();
    assert!(moving.gates.iter().any(|gate| gate.flow == flow));
    assert!(who(&moving, "wiki").is_empty());
}
