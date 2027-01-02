//! Tests that make every change there is in an organization.
//!
//! Each module that has changes says in its own `every_change` how to make them, so that two
//! tickets do not meet here. A change that is missing there is found by its name.

use std::path::Path;
use std::pin::Pin;

use hallkeep_core::{Acting, Event, NotAllowed};

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::tests::{inside, two_who_ended};
use crate::testing::{Fixture, Side};

/// Goes through the changes one after the other, in one organization.
pub(crate) struct Walk<'a> {
    pub store: &'a Store,
    pub fixture: &'a Fixture,
    pub by: &'a Acting,
    pub side: &'a Side,
    done: Vec<Done>,
}

#[derive(Debug)]
struct Done {
    /// The function's name, and after a space what is special about this call.
    name: &'static str,
    result: Result<()>,
    noted: Noted,
}

/// What the database saw of one change.
#[derive(Debug)]
struct Noted {
    /// What was written in the audit log, of whichever organization.
    events: Vec<Event>,
    /// What of it stands in the log of the organization where the change was made, by whoever made it.
    /// The kinds, with a space between them.
    own: String,
    /// Whether the apps were told before one was closed to anyone. None when none was.
    told_first: Option<bool>,
    /// Who lost their access to an app with it, and whether that ended what their sign-ins rest on.
    lost: Vec<(String, bool)>,
    /// Who still has access, and yet lost what their sign-ins rest on.
    thrown_out: Vec<String>,
    /// Whose account in an app is to be made, changed or closed because of it, and whether that is looked for.
    differ: Vec<(String, bool)>,
}

/// Everybody who may open an app now, found by a look at all there is.
const MAY_OPEN: &str = "SELECT m.organization_id, m.id AS membership_id, m.person_id, o.app_id
    FROM memberships m JOIN people p ON p.id = m.person_id
    JOIN app_organizations o ON o.served_organization_id = m.organization_id
    JOIN apps a ON a.id = o.app_id
    WHERE m.ended_at IS NULL AND p.disabled_at IS NULL AND a.disabled_at IS NULL AND EXISTS (
        SELECT FROM access g LEFT JOIN group_members i
            ON i.organization_id = g.organization_id AND i.group_id = g.group_id
        WHERE g.organization_id = m.organization_id AND g.app_id = o.app_id
            AND m.id IN (g.membership_id, i.membership_id))";

/// Everybody who should have an account in an app that is connected, and what the app is told of them.
const SHOULD_HAVE: &str = "SELECT c.app_id, m.name || ' in ' || a.name AS who,
        concat_ws('|', m.id, m.name, m.given_name, m.family_name, m.address) AS told
    FROM provisioning c JOIN apps a ON a.id = c.app_id
    JOIN memberships m ON m.organization_id = c.organization_id
    JOIN app_organizations o ON o.app_id = c.app_id AND o.served_organization_id = m.organization_id
    WHERE m.ended_at IS NULL AND m.address_said AND EXISTS (
        SELECT FROM access g LEFT JOIN group_members i
            ON i.organization_id = g.organization_id AND i.group_id = g.group_id
        WHERE g.organization_id = m.organization_id AND g.app_id = c.app_id
            AND m.id IN (g.membership_id, i.membership_id))";

impl Noted {
    /// Whether the audit log says that it took something away.
    fn took_away(&self) -> bool {
        self.events.iter().any(Event::takes_away)
    }
}

impl<'a> Walk<'a> {
    async fn begin(fixture: &'a Fixture, by: &'a Acting) -> Self {
        // The log itself is never changed, so what was seen of it is kept beside it, when all of the
        // change is done.
        let beside = "CREATE TABLE IF NOT EXISTS public.walked (entry jsonb, organization uuid,
                actor text);
            CREATE TABLE IF NOT EXISTS public.removed (told boolean);
            CREATE TABLE IF NOT EXISTS public.were_in (admission uuid, who text);
            CREATE TABLE IF NOT EXISTS public.should_have (app_id uuid, who text, told text);
            CREATE TABLE IF NOT EXISTS public.were_looked_for (job uuid);
            CREATE OR REPLACE FUNCTION public.walk() RETURNS trigger LANGUAGE plpgsql
                SECURITY DEFINER AS $$ BEGIN
                    INSERT INTO public.walked
                    VALUES (NEW.details || jsonb_build_object('kind', NEW.kind),
                        NEW.organization_id, NEW.actor);
                    RETURN NULL;
                END $$;
            CREATE OR REPLACE FUNCTION public.remove() RETURNS trigger LANGUAGE plpgsql
                SECURITY DEFINER AS $$ BEGIN
                    INSERT INTO public.removed
                    VALUES (coalesce(current_setting('hallkeep.told', true) = 'true', false));
                    RETURN OLD;
                END $$;
            DROP TRIGGER IF EXISTS walk ON audit_log;
            CREATE CONSTRAINT TRIGGER walk AFTER INSERT ON audit_log
                DEFERRABLE INITIALLY DEFERRED
                FOR EACH ROW EXECUTE FUNCTION public.walk();
            CREATE OR REPLACE TRIGGER walk BEFORE DELETE ON app_organizations
                FOR EACH ROW EXECUTE FUNCTION public.remove()";
        fixture.database.run(beside).await;
        let walk = Self {
            store: &fixture.store,
            fixture,
            by,
            side: &fixture.a,
            done: Vec::new(),
        };
        walk.noted().await;
        walk
    }

    /// Notes a change that was just made: `walk.did("add_group", store.add_group(..).await).await`.
    pub async fn did<T>(&mut self, name: &'static str, result: Result<T>) {
        let noted = self.noted().await;
        self.done.push(Done {
            name,
            result: result.map(drop),
            noted,
        });
    }

    /// What happened since this was last asked.
    async fn noted(&self) -> Noted {
        let database = &self.fixture.database;
        let value = async |sql: &str| database.value(sql).await;
        let events = value("SELECT coalesce(json_agg(entry), '[]') FROM public.walked").await;
        let own = format!(
            "SELECT coalesce(string_agg(entry ->> 'kind', ' ' ORDER BY entry ->> 'kind'), '')
            FROM public.walked WHERE organization = '{}' AND actor <> 'system'",
            self.side.organization
        );
        let own = value(&own).await;
        let first = "SELECT coalesce(bool_and(told)::text, 'none') FROM public.removed";
        let first = value(first).await;
        // What the change found by itself, beside a look at everybody.
        let those = |which: &str, what: &str| {
            format!(
                "WITH may AS ({MAY_OPEN}), were AS (
                    SELECT w.who, stands(a) IS TRUE AS stands, m.app_id IS NOT NULL AS may
                    FROM public.were_in w LEFT JOIN admissions a ON a.id = w.admission
                    LEFT JOIN may m ON m.membership_id = a.membership_id AND m.app_id = a.app_id)
                SELECT coalesce(json_agg({what} ORDER BY who), '[]') FROM were WHERE {which}"
            )
        };
        let lost = those("NOT may", "json_build_array(who, NOT stands)");
        let lost = value(&lost).await;
        let thrown_out = value(&those("may AND NOT stands", "who")).await;
        // An app that is gone is told nothing any more.
        let differ = format!(
            "WITH now AS ({SHOULD_HAVE}), differ AS (
                SELECT app_id, coalesce(n.who, w.who) AS who
                FROM now n FULL JOIN public.should_have w USING (app_id, told)
                WHERE n.who IS NULL OR w.who IS NULL)
            SELECT coalesce(json_agg(json_build_array(who, EXISTS (SELECT FROM jobs j
                WHERE j.kind = 'find_accounts' AND j.app_id = d.app_id
                    AND j.id NOT IN (SELECT job FROM public.were_looked_for))) ORDER BY who), '[]')
            FROM differ d WHERE app_id IN (SELECT app_id FROM provisioning)"
        );
        let differ = value(&differ).await;
        self.sign_in().await;
        Noted {
            events: serde_json::from_str(&events).unwrap(),
            own,
            told_first: first.parse().ok(),
            lost: serde_json::from_str(&lost).unwrap(),
            thrown_out: serde_json::from_str(&thrown_out).unwrap(),
            differ: serde_json::from_str(&differ).unwrap(),
        }
    }

    /// Puts there what the next change needs.
    pub async fn prepare(&self, sql: String) {
        self.fixture.database.run(sql).await;
        // It can take access away, which by itself ends nothing.
        let anew = "UPDATE admissions SET ended_at = now() WHERE ended_at IS NULL";
        self.fixture.database.run(anew).await;
        self.sign_in().await;
    }

    /// Before the next change, everybody is signed in to all they may open, and nothing was seen yet.
    async fn sign_in(&self) {
        let sign_in = format!(
            "TRUNCATE public.walked, public.removed, public.were_in, public.should_have,
                public.were_looked_for;
            INSERT INTO public.should_have {SHOULD_HAVE};
            INSERT INTO public.were_looked_for SELECT id FROM jobs WHERE kind = 'find_accounts';
            UPDATE admissions a SET ended_at = now() WHERE ended_at IS NULL AND NOT stands(a);
            INSERT INTO admissions (id, organization_id, app_id, membership_id, person_id, ground)
                SELECT gen_random_uuid(), organization_id, app_id, membership_id, person_id,
                    ground(app_id, organization_id) FROM ({MAY_OPEN}) AS may
                ON CONFLICT DO NOTHING;
            INSERT INTO public.were_in SELECT a.id, m.name || ' at ' || p.name
                FROM admissions a JOIN memberships m ON m.id = a.membership_id
                JOIN apps p ON p.id = a.app_id WHERE stands(a)"
        );
        self.fixture.database.run(sign_in).await;
    }
}

type Share = for<'a, 'b> fn(&'a mut Walk<'b>) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

/// What each ticket's part of the store can change.
const SHARES: [Share; 29] = [
    |walk| Box::pin(crate::manage::tests::every_change(walk)),
    |walk| Box::pin(crate::means::every_change(walk)),
    |walk| Box::pin(crate::not_come::every_change(walk)),
    |walk| Box::pin(crate::after_restore::every_change(walk)),
    |walk| Box::pin(crate::invitations::every_change(walk)),
    |walk| Box::pin(crate::mail::every_change(walk)),
    |walk| Box::pin(crate::organization::every_change(walk)),
    |walk| Box::pin(crate::front_check::every_change(walk)),
    |walk| Box::pin(crate::plans::every_change(walk)),
    |walk| Box::pin(crate::approvals::every_change(walk)),
    |walk| Box::pin(crate::agent_sign_ins::every_change(walk)),
    |walk| Box::pin(crate::asking::every_change(walk)),
    |walk| Box::pin(crate::saml_keys::every_change(walk)),
    |walk| Box::pin(crate::saml::every_change(walk)),
    |walk| Box::pin(crate::provisioning::every_change(walk)),
    |walk| Box::pin(crate::moving::every_change(walk)),
    |walk| Box::pin(crate::previews::every_change(walk)),
    |walk| Box::pin(crate::answers::every_change(walk)),
    |walk| Box::pin(crate::customers::every_change(walk)),
    |walk| Box::pin(crate::customer_logins::tests::every_change(walk)),
    |walk| Box::pin(crate::outside_settings::every_change(walk)),
    |walk| Box::pin(crate::outside_new::every_change(walk)),
    |walk| Box::pin(crate::looks::every_change(walk)),
    |walk| Box::pin(crate::ending::every_change(walk)),
    |walk| Box::pin(crate::sign_ups::every_change(walk)),
    |walk| Box::pin(crate::leave_dates::every_change(walk)),
    |walk| Box::pin(crate::forgetting::every_change(walk)),
    |walk| Box::pin(crate::departures::every_change(walk)),
    |walk| Box::pin(crate::domains::every_change(walk)),
];

/// How things are when the changes are made.
#[derive(Clone, Copy, PartialEq)]
enum When {
    Usual,
    /// So many changes wait in the organization that no other can.
    FullLine,
    /// What let the ones who make them act has ended.
    Ended,
}

/// Each share has two organizations of its own, so that none misses what another has removed.
async fn every_change(when: When) -> Vec<Done> {
    let mut done = Vec::new();
    for share in SHARES {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let who = if when == When::Ended {
            let (agent, person) = two_who_ended(&fixture).await;
            vec![agent, person]
        } else {
            vec![inside(store, a, &a.admin).await]
        };
        for by in &who {
            let mut walk = Walk::begin(&fixture, by).await;
            if when == When::FullLine {
                tokio::select! {
                    () = store.turns.keep_full(a.organization.as_uuid()) => unreachable!(),
                    () = share(&mut walk) => {}
                }
            } else {
                share(&mut walk).await;
            }
            done.append(&mut walk.done);
        }
    }
    done
}

/// Someone with a stolen key can fill the line, and does not stay in by it. So whatever takes
/// something away goes through [`Store::take_away`], and nothing else does. But for joining: whoever is
/// signed out by that does not belong there yet, so they cannot fill that line, and an invitation alone
/// lets nobody go before the others.
#[tokio::test]
async fn what_takes_something_away_goes_past_a_full_line() {
    // Which these are is said by what each of them writes down.
    let known = every_change(When::Usual).await;
    for Done {
        name,
        result,
        noted,
    } in &known
    {
        assert_eq!(result, &Ok(()), "{name}");
        assert_ne!(
            noted.told_first,
            Some(false),
            "{name}: apps are told before they are closed, or nobody knows whom to tell"
        );
    }
    let removes = |change: &&Done| change.noted.told_first.is_some();
    assert_eq!(
        known.iter().find(removes).unwrap().name,
        "remove_app_knowing"
    );

    let done = every_change(When::FullLine).await;
    assert_eq!(done.len(), known.len());
    for (change, known) in done.iter().zip(&known) {
        let expected = if known.noted.took_away() && change.name != "join" {
            Ok(())
        } else {
            Err(Error::Busy)
        };
        assert_eq!(
            change.result, expected,
            "{}: what takes something away goes through `take_away`, and nothing else does",
            change.name
        );
    }
}

/// A change ends the sign-ins of those it touches and looks at nobody else. So here somebody does: all
/// who lost access to an app are out of it, and nobody else is.
#[tokio::test]
async fn whoever_loses_access_is_signed_out_and_nobody_else_is() {
    let mut takes_access = Vec::new();
    for Done { name, noted, .. } in every_change(When::Usual).await {
        for (who, is_out) in &noted.lost {
            assert!(is_out, "{name}: {who} lost access and is still signed in");
        }
        // Whose account was somebody else's is out of the apps too, though they may still open them: whoever came in
        // by it may be the one who is in them.
        if name == "remove_account" {
            assert_ne!(noted.thrown_out, [""; 0], "{name}: nobody is out");
        } else {
            assert_eq!(noted.thrown_out, [""; 0], "{name}: they still have access");
        }
        if !noted.lost.is_empty() {
            takes_access.push(name);
        }
    }
    let known = [
        "change_app off",
        "remove_grant",
        "remove_from_group",
        "remove_group",
        "remove_app_knowing",
        "end_membership",
        "remove_app_role",
        "give_up_app",
        "close_app to another",
        "close_app to its own",
        "apply_or_try takes access",
        "apply_or_try takes a member",
        "apply_or_try removes a role in an app",
        "apply_or_try turns an app off",
        "apply_or_try removes a group",
        "apply_or_try removes an app",
        "take_app",
        "end_by",
        "end_by_date",
        "end_memberships",
    ];
    assert_eq!(
        takes_access, known,
        "the ones that take access from somebody"
    );
}

/// Whatever changes who should have an account in an app, or what the app is told of them, has it looked for. The
/// hour would find it as well, and somebody who has left could get in there until then.
#[tokio::test]
async fn whatever_an_app_has_to_be_told_of_is_looked_for() {
    let mut followed = Vec::new();
    for Done { name, noted, .. } in every_change(When::Usual).await {
        for (who, is_looked_for) in &noted.differ {
            assert!(is_looked_for, "{name}: nobody looks after {who}");
        }
        if !noted.differ.is_empty() {
            followed.push(name);
        }
    }
    let known = [
        "remove_grant",
        "grant",
        "remove_from_group",
        "add_to_group",
        "remove_group",
        "change_person",
        "end_membership",
        "remove_app_role",
        "close_app to its own",
        "apply_or_try takes access",
        "apply_or_try takes a member",
        "apply_or_try removes a role in an app",
        "apply_or_try removes a group",
        "end_by_date",
        "end_memberships",
    ];
    assert_eq!(followed, known, "the ones that an app is told of");
}

/// Refusal R60: one change turns an outside login on, which takes an owner. No other does, by whichever way it is made:
/// a page, the API, a plan, a yes to an agent or people who are brought.
#[tokio::test]
async fn one_change_turns_an_outside_login_on() {
    let mut turned_on = 0;
    for share in SHARES {
        let fixture = Fixture::create().await;
        let off = "UPDATE outside_logins SET disabled_at = now();
            CREATE TABLE public.turned_on (login uuid);
            CREATE FUNCTION public.turned_on() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$ BEGIN
                INSERT INTO public.turned_on VALUES (NEW.id);
                RETURN NULL;
            END $$;
            CREATE TRIGGER turned_on AFTER UPDATE ON outside_logins FOR EACH ROW
                WHEN (NEW.disabled_at IS NULL AND OLD.disabled_at IS NOT NULL) EXECUTE FUNCTION public.turned_on();
            CREATE TRIGGER made_on AFTER INSERT ON outside_logins FOR EACH ROW
                WHEN (NEW.disabled_at IS NULL) EXECUTE FUNCTION public.turned_on()";
        fixture.database.run(off).await;
        let by = inside(&fixture.store, &fixture.a, &fixture.a.admin).await;
        let mut walk = Walk::begin(&fixture, &by).await;
        share(&mut walk).await;
        for change in &walk.done {
            assert_eq!(change.result, Ok(()), "{}", change.name);
        }
        let count = |name: &str| walk.done.iter().filter(|done| done.name == name).count();
        let does = count("turn_on");
        let on = "SELECT count(*) FROM public.turned_on";
        // For somebody to join by one, that share has turned it on before, by the same change.
        let in_all = does + count("join_by_account");
        assert_eq!(fixture.database.value(on).await, in_all.to_string());
        turned_on += does;
    }
    assert_eq!(turned_on, 1);
}

/// Nothing is changed in an organization that its own log does not tell of, with who did it.
#[tokio::test]
async fn every_change_is_in_the_log_of_its_organization() {
    let done = every_change(When::Usual).await;
    assert!(done.len() > 20);
    for change in done {
        let kinds = change.noted.own.split_whitespace().count();
        let expected = match change.name {
            // An agent with its key, and an invitation in the place of another.
            // What an app's key does at a customer is in the customer's log, where the app is named and no agent,
            // and its letters are in the log of the app's organization.
            "invite_to_app" | "give_app" | "take_app" => 0,
            // That a domain was looked at is told only when it begins or ceases to count.
            "begin_look" | "domain_value" | "looked_daily" => 0,
            // The organization that people go into who sign up.
            "add_key" | "let_agent_in" | "invite_again" | "let_people_sign_up" => 2,
            // And its app that is turned off. The sign-in rules take an outside login from then on.
            "end_by" | "turn_on" => 2,
            // And the account that they came with.
            "join_by_account" => 2,
            // One for each thing that it does, and one for the plan.
            name if name.starts_with("apply_or_try") => 2,
            _ => 1,
        };
        assert_eq!(kinds, expected, "{change:?}");
    }
}

/// Whoever was let in a moment before changes nothing once that has ended, by any way there is.
#[tokio::test]
async fn no_change_is_made_by_someone_who_stands_there_no_more() {
    for change in every_change(When::Ended).await {
        // Nobody asks for these: the end was decided, and whoever decided it may have gone since, and the
        // program looks at the domains by itself each day.
        if ["end_by_date", "domain_value", "looked_daily"].contains(&change.name) {
            continue;
        }
        let refused = Err(Error::NotAllowed(NotAllowed::Permission));
        assert_eq!(change.result, refused, "{}", change.name);
        assert_eq!(change.noted.events, [], "{}", change.name);
    }
}

/// The functions in a file that change something in an organization for someone who asks.
fn changes_in(text: &str) -> Vec<String> {
    let changes = |code: &str| {
        let changes = [
            ".change(",
            ".take_away(",
            ".change_in(",
            ".change_for_app(",
            ".do_plan(",
        ];
        changes.iter().any(|call| code.contains(call))
    };
    let mut found = functions_with(text, changes);
    // These two are what the others are made with.
    found
        .retain(|function| !["change", "take_away", "change_for_app"].contains(&function.as_str()));
    found
}

/// The functions in a file that have such a line, but for those in a module of tests. That one ends at
/// the bracket below its first letter, as `cargo fmt` writes it.
pub(crate) fn functions_with(text: &str, such: impl Fn(&str) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    let mut function = "";
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let code = line.trim_start();
        let opens = |next: &&str| {
            let next = next.trim_start().trim_start_matches("pub(crate) ");
            next.starts_with("mod ") && next.ends_with('{')
        };
        if code == "#[cfg(test)]" && lines.next_if(opens).is_some() {
            let end = format!("{}}}", line.split_at(line.len() - code.len()).0);
            lines.find(|line| *line == end);
            continue;
        }
        if code.starts_with("//") {
            continue;
        }
        let mut words = code.split(' ');
        if words.any(|word| word == "fn") {
            let rest = words.next().unwrap_or_default();
            let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_');
            function = rest.split_at(end.unwrap_or(rest.len())).0;
        }
        if such(code) {
            found.push(function.to_owned());
        }
    }
    found
}

#[test]
fn a_change_is_seen_however_it_is_made() {
    let text = "
impl Store {
    async fn read(&self) {
        // Not by self.change(by).
        self.in_organization(id, work).await
    }
    pub(crate) async fn change<T>(&self) {
        self.change_in(id, None, work).await
    }
    async fn one(&self) {
        self.change(by, may, work).await
    }
    pub async fn two<T>(&self) {
        let long = self
            .take_away(by, may, work);
        long.await
    }
    fn three(&self) -> impl Future<Output = ()> {
        store.change_in(id, None, work)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    async fn four(store: &Store) {
        store.change(by, may, work).await
    }
}

async fn five(store: &Store) {
    store.change_in(id, None, work).await
}
";
    assert_eq!(changes_in(text), ["one", "two", "three", "five"]);
}

/// What `find` finds in the files of this crate, each given with its name, in order and once. Those of
/// `but` are left out.
pub(crate) fn in_all_files(but: &[&str], find: impl Fn(&str, &str) -> Vec<String>) -> Vec<String> {
    let mut there = Vec::new();
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(folder) = folders.pop() {
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if !but.iter().any(|own| path.ends_with(own)) {
                let name = path.file_stem().unwrap().to_str().unwrap();
                there.extend(find(name, &std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    there.sort();
    there.dedup();
    there
}

#[tokio::test]
async fn every_change_there_is_is_among_them() {
    let there = in_all_files(
        &["changes.rs", "testing.rs", "ending/tests.rs"],
        |_, text| changes_in(text),
    );
    assert!(there.len() > 10, "{there:?}");

    let done = every_change(When::Usual).await;
    let mut made: Vec<_> = done
        .iter()
        .filter_map(|change| change.name.split(' ').next())
        .collect();
    made.sort_unstable();
    made.dedup();
    assert_eq!(made, there);
}

/// What a change finds first is an array, `WHERE id = ANY (ARRAY(SELECT ...))`. With `WHERE id IN (SELECT`
/// Postgres can ask that again for each row, when it counted few of them last. That took 15 seconds, and
/// where it finds only so many it changed more: each time it asks, those that it has are passed over.
#[test]
fn no_change_finds_its_rows_with_in() {
    let finds = |code: &str| {
        let is_name = |word: &&str| word.chars().all(|c| c.is_ascii_lowercase() || c == '_');
        let mut parts = code.split(" IN (").peekable();
        while let Some(before) = parts.next() {
            let name = before.trim_end_matches(" NOT").rsplit(' ').next();
            // What it is asked of stands on the next line, if it is a long one.
            let asks = |next: &&str| next.is_empty() || next.starts_with("SELECT");
            if parts.peek().is_some_and(asks) && name.is_some_and(|name| is_name(&name)) {
                return true;
            }
        }
        false
    };
    let text = "
fn one() {
    \"DELETE FROM jobs WHERE id IN (
        SELECT\"
}
fn two() {
    \"DELETE FROM jobs WHERE done_at < now() AND id NOT IN (SELECT id FROM kept)\"
}
fn three() {
    \"WHERE id = ANY (ARRAY(SELECT id FROM jobs WHERE (id, a) IN (SELECT\"
}
";
    assert_eq!(functions_with(text, finds), ["one", "two"]);
    let there = in_all_files(&["changes.rs", "walls.rs", "tests.rs"], |file, text| {
        let names = functions_with(text, finds).into_iter();
        names.map(|name| format!("{file}::{name}")).collect()
    });
    assert_eq!(there, [""; 0]);
}
