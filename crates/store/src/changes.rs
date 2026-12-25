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
    /// Whether the apps were told of what it ended.
    told: bool,
    /// Whether they were told before any sign-in was removed. None when none was.
    told_first: Option<bool>,
}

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
        let beside = "CREATE TABLE IF NOT EXISTS public.walked (entry jsonb, told boolean,
                organization uuid, actor text);
            CREATE TABLE IF NOT EXISTS public.removed (told boolean);
            CREATE OR REPLACE FUNCTION public.walk() RETURNS trigger LANGUAGE plpgsql
                SECURITY DEFINER AS $$ BEGIN
                    INSERT INTO public.walked
                    VALUES (NEW.details || jsonb_build_object('kind', NEW.kind),
                        coalesce(current_setting('hallkeep.told', true) = 'true', false),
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
            CREATE OR REPLACE TRIGGER walk BEFORE DELETE ON app_sessions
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
        let told = value("SELECT coalesce(bool_or(told), false) FROM public.walked").await;
        let first = "SELECT coalesce(bool_and(told)::text, 'none') FROM public.removed";
        let first = value(first).await;
        database.run("TRUNCATE public.walked, public.removed").await;
        Noted {
            events: serde_json::from_str(&events).unwrap(),
            own,
            told: told == "true",
            told_first: first.parse().ok(),
        }
    }
}

type Share = for<'a, 'b> fn(&'a mut Walk<'b>) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

/// What each ticket's part of the store can change.
const SHARES: [Share; 7] = [
    |walk| Box::pin(crate::manage::tests::every_change(walk)),
    |walk| Box::pin(crate::invitations::every_change(walk)),
    |walk| Box::pin(crate::mail::every_change(walk)),
    |walk| Box::pin(crate::organization::every_change(walk)),
    |walk| Box::pin(crate::front_check::every_change(walk)),
    |walk| Box::pin(crate::plans::every_change(walk)),
    |walk| Box::pin(crate::approvals::every_change(walk)),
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
/// something away goes through [`Store::take_away`], and nothing else does.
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
        assert_eq!(noted.told, noted.took_away(), "{name}: told");
        assert_ne!(
            noted.told_first,
            Some(false),
            "{name}: apps are told before the sign-ins are removed, or nobody knows whom to tell"
        );
    }
    let removes = |change: &&Done| change.noted.told_first.is_some();
    assert_eq!(known.iter().find(removes).unwrap().name, "remove_app");

    let done = every_change(When::FullLine).await;
    assert_eq!(done.len(), known.len());
    for (change, known) in done.iter().zip(&known) {
        let expected = if known.noted.took_away() {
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

/// Nothing is changed in an organization that its own log does not tell of, with who did it.
#[tokio::test]
async fn every_change_is_in_the_log_of_its_organization() {
    let done = every_change(When::Usual).await;
    assert!(done.len() > 20);
    for change in done {
        let two = change.name == "add_key";
        let kinds = change.noted.own.split_whitespace().count();
        assert_eq!(kinds, if two { 2 } else { 1 }, "{change:?}");
    }
}

/// Whoever was let in a moment before changes nothing once that has ended, by any way there is.
#[tokio::test]
async fn no_change_is_made_by_someone_who_stands_there_no_more() {
    for change in every_change(When::Ended).await {
        let refused = Err(Error::NotAllowed(NotAllowed::Permission));
        assert_eq!(change.result, refused, "{}", change.name);
        assert_eq!(change.noted.events, [], "{}", change.name);
    }
}

/// The functions in a file that change something in an organization for someone who asks.
fn changes_in(text: &str) -> Vec<String> {
    let changes = |code: &str| {
        let changes = [".change(", ".take_away(", ".change_in("];
        changes.iter().any(|call| code.contains(call))
    };
    let mut found = functions_with(text, changes);
    // These two are what the others are made with.
    found.retain(|function| !["change", "take_away"].contains(&function.as_str()));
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
    let there = in_all_files(&["changes.rs", "testing.rs"], |_, text| changes_in(text));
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
