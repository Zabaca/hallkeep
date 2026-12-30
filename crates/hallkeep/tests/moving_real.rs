//! "Done when" of ticket 36: a real authentik with 200 people and 14 apps comes to Hallkeep by the program alone,
//! as docs/moving says. Both servers are asked who can open what, and an app that worked there signs the same
//! person in to the same account: scripts/test-authentik.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

#[allow(dead_code)]
#[path = "../../authentik/tests/filled/mod.rs"]
mod filled;
mod support;

use std::collections::{BTreeMap, BTreeSet};

use filled::{APPS, Authentik, company};
use futures_util::{StreamExt, stream};
use hallkeep_core::{IdsOf, MoveList, WhyNoIds};
use hallkeep_keys::Totp;
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use support::authentik::an_app_is_told_of;
use support::{Browser, Passkey, Server};
use time::OffsetDateTime;

const PASSWORD: &str = "a blue bicycle by the river";

struct Both {
    server: Server,
    authentik: Authentik,
    database: String,
}

impl Both {
    fn types(&self, key: Option<&str>, words: &[&str]) -> Value {
        let done = self.tries(key, words);
        done.unwrap_or_else(|said| panic!("{words:?}: {said}"))
    }

    /// What `check` answers of some apps, which is on standard output also when it is not a yes.
    fn checks(&self, key: &str, apps: &[&str]) -> (bool, Value) {
        let check = ["import", "authentik", "check", &self.authentik.at];
        match self.tries(Some(key), &[&check[..], apps].concat()) {
            Ok(said) => (true, said),
            Err(said) => {
                let answer = serde_json::from_str(&said);
                (false, answer.unwrap_or_else(|_| panic!("{said}")))
            }
        }
    }

    /// What it answers, or with what it refuses.
    fn tries(&self, key: Option<&str>, words: &[&str]) -> Result<Value, String> {
        let mut command = support::command(&self.server.database, words);
        command
            .arg("--json")
            .env("AUTHENTIK_TOKEN", &self.authentik.token)
            .env("AUTHENTIK_DATABASE_PASSWORD", "not asked for");
        match key {
            Some(key) => command
                .env("HALLKEEP_SERVER", &self.server.base)
                .env("HALLKEEP_KEY", key),
            None => command.env("HALLKEEP_KEY_RING", self.server.ring()),
        };
        let done = command.output().unwrap();
        let said = [done.stdout, done.stderr].map(|said| String::from_utf8(said).unwrap());
        if !done.status.success() {
            return Err(said.concat());
        }
        Ok(serde_json::from_str(&said[0]).unwrap())
    }

    fn people(&self, more: &[&str]) -> Value {
        let done = self.tries_people(more);
        done.unwrap_or_else(|said| panic!("{more:?}: {said}"))
    }

    fn tries_people(&self, more: &[&str]) -> Result<Value, String> {
        let known = [
            "import",
            "authentik",
            "people",
            &self.authentik.at,
            "--authentik-database",
            &self.database,
        ];
        self.tries(None, &[&known, more].concat())
    }

    /// A page that an owner has said yes to: its id, and the list that they read.
    async fn agreed(&self, owner: &mut (Browser, Passkey)) -> (String, MoveList) {
        let asked = self.people(&[]);
        // A yes takes a sign-in from the last minutes, and an authentik can take longer than that for all before.
        let (owner, passkey) = owner;
        owner.sign_out().await;
        let signed_in = owner.sign_in("/sign-in", passkey).await;
        assert_eq!(signed_in.status, 200, "{}", signed_in.body);
        let link = asked["link"].as_str().unwrap();
        let path = &link[link.find("/moves/").unwrap()..];
        let page = owner.get(path).await;
        let seen = support::field(&page.body, "seen");
        let yes = format!("form={}&seen={seen}", page.form_token());
        owner.submit(path, yes).await;
        let id = asked["move"].as_str().unwrap().to_owned();
        let read =
            format!("SELECT shown::text FROM moves WHERE agreed_at IS NOT NULL AND id = '{id}'");
        let read = self.server.database.value(read).await;
        (id, serde_json::from_str(&read).unwrap())
    }

    /// Every id that is kept is what authentik tells the app today. The people are given by their addresses.
    async fn every_id_is_as_told(&self, by_address: &BTreeMap<String, i64>) {
        let rows = "SELECT string_agg(a.name || ' ' || lower(m.address) || ' ' || i.called, E'\\n')
            FROM app_person_ids i JOIN apps a ON a.id = i.app_id
            JOIN memberships m ON m.organization_id = i.organization_id AND m.person_id = i.person_id";
        let rows = self.server.database.value(rows).await;
        let rows = rows.lines().filter_map(|line| {
            let mut parts = line.splitn(3, ' ');
            let (app, address, called) = (parts.next()?, parts.next()?, parts.next()?);
            // The admin whom every authentik has is none of the company.
            let number = by_address.get(address)?;
            Some((app.to_owned(), *number, called.to_owned()))
        });
        let rows: Vec<_> = rows.collect();
        assert!(rows.len() > 900, "{}", rows.len());
        println!("{} ids are kept", rows.len());
        for (app, kept, told) in self.tells(rows).await {
            assert_eq!(told, *kept, "{app}");
        }
    }

    /// As whom authentik tells each of its apps to know each of these people, by their numbers there.
    async fn tells(&self, asked: Vec<(String, i64, String)>) -> Vec<(String, String, Value)> {
        let mut providers = BTreeMap::new();
        for (app, _, _) in &asked {
            if !providers.contains_key(app) {
                let there = self
                    .authentik
                    .get(&format!("core/applications/{app}/"))
                    .await;
                providers.insert(app.clone(), there["provider"].clone());
            }
        }
        let providers = &providers;
        let all = asked.into_iter().map(|(app, number, kept)| async move {
            let path = format!(
                "providers/oauth2/{}/preview_user/?for_user={number}",
                providers[&app]
            );
            let told = self.authentik.get(&path).await["preview"]["sub"].clone();
            (app, kept, told)
        });
        stream::iter(all).buffer_unordered(8).collect().await
    }
}

fn addresses(all: &Value) -> BTreeSet<String> {
    let all = all.as_array().unwrap().iter();
    all.map(|one| one.as_str().unwrap().to_lowercase())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the authentik of scripts/test-authentik"]
async fn a_whole_company_comes_over_and_every_app_knows_them_again() {
    let authentik = Authentik::started().await;
    let mut company = company();
    let numbers = authentik.fill(&company).await;
    // What docs/moving asks for before the look.
    authentik.nobody_writes_their_own().await;
    authentik.give_second_steps();
    authentik.give_password(numbers[10], PASSWORD).await;
    let superuser =
        std::env::var("HALLKEEP_TEST_AUTHENTIK_DATABASE").expect("the script sets this");
    let version = authentik.get("admin/version/").await["version_current"].clone();
    let makes_login = if version.as_str().unwrap().starts_with("2026.11.") {
        include_str!("../../../docs/moving/login-2026.11.sql")
    } else {
        include_str!("../../../docs/moving/login-2026.8.sql")
    };
    let mut there = PgConnection::connect(&superuser).await.unwrap();
    let made = sqlx::raw_sql(AssertSqlSafe(makes_login.to_owned()));
    made.execute(&mut there).await.unwrap();
    let digits = "SELECT key FROM authentik_stages_authenticator_totp_totpdevice WHERE confirmed";
    let digits: String = sqlx::query_scalar(digits)
        .fetch_one(&mut there)
        .await
        .unwrap();
    let digits: Vec<u8> = (0..digits.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).unwrap())
        .collect();

    let server = Server::start().await;
    let mut owner = server.set_up().await;
    let both = Both {
        server,
        authentik,
        database: superuser.replace("//authentik@", "//hallkeep_import@"),
    };
    // Two there have one address, and the program says what to do.
    let refused = both.tries_people(&[]).unwrap_err();
    assert!(refused.contains("authentik_same_address"), "{refused}");
    // Each gets their own, since Hallkeep's owner has that one here.
    for who in [1, 2] {
        let address = format!("{}@example.com", company[who].login);
        both.authentik.change_address(numbers[who], &address).await;
        company[who].address = address;
    }
    // An owner reads the page and says yes.
    let begun = std::time::Instant::now();
    let (id, read) = both.agreed(&mut owner).await;
    println!("the look and the yes: {:?}", begun.elapsed());

    // The people, the files, and then the ids.
    let begun = std::time::Instant::now();
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("from-authentik");
    let into = folder.display().to_string();
    let moves = ["--move", &id, "--into", &into];
    let brought = both.people(&moves);
    assert_eq!(brought["brought"], read.people.len(), "{brought:#}");
    assert_eq!(brought["not_brought"].as_array().unwrap().len(), 0);
    println!("the people: {:?}", begun.elapsed());
    let alone = "UPDATE organizations SET agents_need_approval = false";
    both.server.database.run(alone).await;
    let (_, key) = support::run(&both.server.database, &["key", "create", "--owner"]);
    let mut lines = key.lines().map(str::trim);
    let key = lines.find(|line| line.starts_with("hk_key_")).unwrap();
    let files = brought["files"].as_array().unwrap().iter();
    let files = files.map(|file| file.as_str().unwrap());
    let (groups, apps): (Vec<_>, Vec<_>) = files
        .filter(|file| file.ends_with(".toml"))
        .partition(|file| file.starts_with("groups"));
    assert!(!groups.is_empty() && apps.len() > 5, "{brought:#}");
    for file in groups.iter().chain(&apps) {
        let file = folder.join(file).display().to_string();
        let plan = both.types(Some(key), &["plan", &file]);
        both.types(Some(key), &["apply", plan["id"].as_str().unwrap()]);
    }
    let begun = std::time::Instant::now();
    let kept = both.people(&moves[..2]);
    println!("the ids: {:?}", begun.elapsed());
    let mut kinds = BTreeSet::new();
    for app in &read.apps {
        let name = app.name.as_deref().unwrap();
        let of = read.ids_of(app).len();
        if of == 0 || !apps.contains(&&*format!("app-{name}.toml")) {
            continue;
        }
        let mut all = kept["apps"].as_array().unwrap().iter();
        let said = all.find(|one| one["name"] == name).unwrap();
        assert_eq!(
            (&said["of"], &said["kept"]),
            (&of.into(), &of.into()),
            "{said:#}"
        );
        if let IdsOf::Kind(kind) = &app.ids {
            kinds.insert(kind.clone());
        }
    }
    assert!(
        kinds.contains(IdsOf::LOGIN) && kinds.len() >= 5,
        "{kinds:?}"
    );

    // Every id that is kept is what authentik tells the app today.
    let by_address: BTreeMap<_, _> = company
        .iter()
        .zip(&numbers)
        .map(|(person, number)| (person.address.to_lowercase(), *number))
        .collect();
    both.every_id_is_as_told(&by_address).await;

    // Who can open what, asked of both for every pair. Each difference is one that the owner read.
    let (_, check) = both.checks(key, &[]);
    let checked = check["apps"].as_array().unwrap();
    let shown = |who: &str| read.people[who].address.to_lowercase();
    // A program is nobody who signs in.
    for person in company.iter().filter(|one| one.kind != "service_account") {
        let comes = read.people.values().any(|one| one.login == person.login);
        let stays = read.stay.iter().any(|one| one.login == person.login);
        assert!(comes != stays, "{} is not said", person.login);
    }
    let (mut pairs, mut differ, mut not_here) = (0, 0, Vec::new());
    let mut switches = BTreeMap::new();
    for of in &APPS {
        let announced = read.apps.iter().find(|one| one.app == of.name).unwrap();
        let said = checked.iter().find(|one| one["app"] == of.name);
        let mut opens = BTreeSet::new();
        if let Some(said) = said.filter(|said| said["is_here"] == true) {
            // Nobody gets in here who could not there.
            assert_eq!(said["only_here"].as_array().unwrap().len(), 0, "{said:#}");
            let who = ["access", "who", said["name"].as_str().unwrap()];
            let who = both.types(Some(key), &[&who[..], &["--opens", "true"]].concat());
            assert!(who["next"].is_null(), "{who:#}");
            let who = who["items"].as_array().unwrap().iter();
            opens = who
                .map(|one| one["person"]["name"].as_str().unwrap().to_owned())
                .collect();
            // Nobody who can open it starts from nothing there, but where the page said so.
            let without: BTreeSet<_> = announced.without.keys().map(|who| shown(who)).collect();
            if !read.ids_of(announced).is_empty() {
                let new = ["another", "none_kept", "told_already"].map(|at| addresses(&said[at]));
                let new: BTreeSet<_> = new.into_iter().flatten().collect();
                assert!(new.is_subset(&without), "{said:#}");
                // Whether to switch it is said by today's ids, and never without looking at somebody.
                let looked_at = said["known_again"].as_u64().unwrap() > 0;
                let opens_in_both = said["both"].as_u64().unwrap() > 0;
                // A group can have another name here. Who is in it is the same.
                let needs = said["needs"].as_array().into_iter().flatten();
                let needs: Vec<_> = needs.map(|one| one["code"].as_str().unwrap()).collect();
                assert!(!needs.contains(&"members"), "{said:#}");
                let switch = match new.is_empty() {
                    false => "no",
                    true if looked_at && opens_in_both && needs.is_empty() => "yes",
                    true if looked_at && opens_in_both => "needs_more",
                    true => "not_known",
                };
                assert_eq!(said["switch"], switch, "{said:#}");
                let (is_yes, one) = both.checks(key, &[of.name]);
                assert_eq!((is_yes, &one["apps"][0]), (switch == "yes", said));
                if switch == "needs_more" {
                    // Once somebody has noted all that it needs, it is a yes.
                    let mut typed = vec![of.name];
                    typed.extend(needs.iter().flat_map(|code| ["--noted", code]));
                    let (is_yes, one) = both.checks(key, &typed);
                    assert!(is_yes && one["apps"][0]["switch"] == "yes", "{one:#}");
                }
                *switches.entry(switch).or_insert(0) += 1;
            } else {
                assert_ne!(said["switch"], "yes", "{said:#}");
            }
        } else {
            // One that nobody could open, or that the page says is set by hand.
            let by_hand = [WhyNoIds::Saml, WhyNoIds::NotConnected].map(IdsOf::Nobody);
            let is_said = !announced.shut.is_empty() || by_hand.contains(&announced.ids);
            assert!(is_said, "{announced:?}");
            not_here.push(of.name);
        }
        for person in &company {
            pairs += 1;
            let can = opens.contains(&person.login);
            let could = (of.authentik_says)(person);
            assert!(could || !can, "{} {}", of.name, person.login);
            let comes = read
                .people
                .iter()
                .find(|(_, one)| one.login == person.login);
            if let (Some((id, _)), true) = (comes, could != can) {
                differ += 1;
                let is_said = not_here.contains(&of.name) || announced.only_there.contains(id);
                assert!(is_said, "{} {}", of.name, person.login);
            }
        }
    }
    println!(
        "{pairs} pairs of a person and an app: {differ} differ as announced, not here: {not_here:?}"
    );
    println!("Whether to switch them: {switches:?}");
    let known_again = ["yes", "needs_more"].map(|one| switches.get(one).copied().unwrap_or(0));
    assert!(known_again.iter().sum::<i32>() > 0, "{switches:?}");

    // Two have each other's sign-in names by now. The next yes puts both right, and the ids that are made of them.
    let two = [20, 21].map(|at| (numbers[at], company[at].login.clone()));
    let [(one, one_login), (other, other_login)] = &two;
    for (who, login) in [
        (one, "for-a-moment"),
        (other, one_login),
        (one, other_login),
    ] {
        let login = serde_json::json!({ "username": login });
        let path = format!("core/users/{who}/");
        both.authentik.change(&path, login).await;
    }
    let (id, _) = both.agreed(&mut owner).await;
    let done = both.people(&["--move", &id]);
    assert_eq!(done["sign_in_names_put_right"], 2, "{done:#}");
    assert_eq!(done["other_sign_in_name"], serde_json::json!([]));
    for app in done["apps"].as_array().unwrap() {
        let not = app["not_kept"].as_array().is_none_or(Vec::is_empty);
        assert!(not, "{app:#}");
    }
    both.every_id_is_as_told(&by_address).await;

    // Somebody signs in here with what they had there, and each app takes them for who they were.
    let mut browser = both.server.browser();
    let sent = [("address", "person010@example.com"), ("password", PASSWORD)];
    let page = browser.fill_in("/sign-in/password", &sent).await;
    let digits = Totp::kept(&digits).unwrap();
    let digits = digits.digits_at(OffsetDateTime::now_utc());
    let page = browser.fill_in(&page.onward(), &[("code", &digits)]).await;
    assert_eq!(page.onward(), "/", "{}", page.body);
    let theirs =
        ["wiki", "handbook", "archive"].map(|app| (app.to_owned(), numbers[10], String::new()));
    for (app, _, told) in both.tells(theirs.to_vec()).await {
        let here = an_app_is_told_of(&both.server, &mut browser, &app).await;
        assert_eq!(here["sub"], told, "{app}");
        println!("person010 is {told} in {app}, there and here");
    }
    there.close().await.unwrap();
}
