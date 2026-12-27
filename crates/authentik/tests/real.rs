//! Against a real authentik: scripts/test-authentik.
#![cfg(test)]

mod filled;

use std::collections::BTreeSet;

use filled::{APPS, Authentik, Person, company};
use hallkeep_authentik::{
    Condition, Connection, Differs, KnownBy, Moving, NotRead, Secret, TheirApp, TheirPerson, Why,
};
use serde_json::json;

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

    access(&authentik, &reader, &moving, &ids).await;
    its_sign_in_page_lets_in_whoever_gets_in(&authentik, &moving);
    what_ends_is_for_nobody(&authentik, &reader, &moving).await;
    a_yes_to_one_flow(&reader, &ids).await;
    what_does_not_come(&moving, &ids);
    each_app_knows_them_by_what_it_did(&authentik, &moving, &ids).await;
    the_plan_reads_the_file(&reader, &moving).await;
    a_setting_closes_what_is_given_to_nobody(&authentik, &reader, &moving).await;
    let another = as_reader(&authentik, &authentik.token_of_another().await);
    let refused = another.read(&[]).await.unwrap_err();
    assert_eq!(refused, NotRead::NeedsSuperuser);
    // Last, since it closes nearly everything.
    a_condition_on_signing_in(&authentik, &reader).await;
}

async fn access(
    authentik: &Authentik,
    reader: &hallkeep_authentik::Authentik,
    moving: &Moving,
    ids: &[(&Person, TheirPerson)],
) {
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

/// Or they would get a second account in it.
async fn each_app_knows_them_by_what_it_did(
    authentik: &Authentik,
    moving: &Moving,
    ids: &[(&Person, TheirPerson)],
) {
    let mut ways = Vec::new();
    for (name, app) in &moving.apps {
        let Some(known_by) = app.known_by else {
            continue;
        };
        for (_, id) in ids.iter().skip(1).step_by(37) {
            let Some(person) = moving.people.get(id) else {
                continue;
            };
            let known_as = &person.known_as;
            let ours = match known_by {
                KnownBy::Hashed => known_as.hashed.clone(),
                KnownBy::Number => known_as.number.0.to_string(),
                KnownBy::Uuid => known_as.uuid.to_string(),
                KnownBy::Login => known_as.login.clone(),
                KnownBy::Address => known_as.address.clone(),
                KnownBy::Upn => known_as.upn.clone().unwrap_or(known_as.hashed.clone()),
            };
            assert_eq!(ours, authentik.told(&name.0, id.0).await, "{name:?}");
        }
        if !ways.contains(&known_by) {
            ways.push(known_by);
        }
    }
    assert_eq!(ways.len(), 6);
}

async fn the_plan_reads_the_file(reader: &hallkeep_authentik::Authentik, moving: &Moving) {
    let said = reader.says(moving).await.unwrap();
    let file = moving.file("northwind", &said).unwrap();
    let read = hallkeep_config::read(&file.text, "authentik.toml", None);
    let read = read.unwrap_or_else(|faults| panic!("{faults:?}\n{}", file.text));
    let without: Vec<_> = file.without.iter().map(|app| app.0.as_str()).collect();
    assert_eq!(without, ["ledger", "lounge", "scanner"]);
    assert_eq!(read.wanted.apps.len(), 11);
    assert_eq!(read.secrets.len(), file.secrets.len());
    assert_eq!(file.secrets.len(), 10);
    for (name, secret) in &file.secrets {
        assert!(secret.show().len() > 20, "{name} is empty");
        assert!(!file.text.contains(secret.show()));
    }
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
