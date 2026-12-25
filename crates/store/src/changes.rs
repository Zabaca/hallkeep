//! Tests that make every change there is in an organization.
//!
//! Each module that has changes says in its own `every_change` how to make them, so that two
//! tickets do not meet here. A change that is missing there is found by its name.

use std::path::Path;

use hallkeep_core::{Acting, Event, NotAllowed};

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::tests::inside;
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
    /// Whether the audit log says that it took something away.
    took_away: bool,
    /// Whether the apps were told of what it ended.
    told: bool,
}

impl Walk<'_> {
    /// Notes a change that was just made: `walk.did("add_group", store.add_group(..).await).await`.
    pub async fn did<T>(&mut self, name: &'static str, result: Result<T>) {
        let (events, told) = self.new_events().await;
        self.done.push(Done {
            name,
            result: result.map(drop),
            took_away: events.iter().any(Event::takes_away),
            told,
        });
    }

    /// What was written in the audit log since this was last asked, and whether the apps were told.
    async fn new_events(&self) -> (Vec<Event>, bool) {
        let database = &self.fixture.database;
        let told = "SELECT coalesce(bool_or(told), false) FROM public.walked";
        let told = database.value(told).await == "true";
        let sql = "SELECT coalesce(json_agg(entry), '[]') FROM public.walked";
        let events = database.value(sql).await;
        database.run("TRUNCATE public.walked").await;
        (serde_json::from_str(&events).unwrap(), told)
    }
}

async fn every_change(store: &Store, fixture: &Fixture, by: &Acting, side: &Side) -> Vec<Done> {
    // The log itself is never changed, so what was seen of it is kept beside it, when all of the change
    // is done.
    let beside = "CREATE TABLE IF NOT EXISTS public.walked (entry jsonb, told boolean);
        CREATE OR REPLACE FUNCTION public.walk() RETURNS trigger LANGUAGE plpgsql
            SECURITY DEFINER AS $$ BEGIN
                INSERT INTO public.walked
                VALUES (NEW.details || jsonb_build_object('kind', NEW.kind),
                    current_setting('hallkeep.told', true) = 'true');
                RETURN NULL;
            END $$;
        DROP TRIGGER IF EXISTS walk ON audit_log;
        CREATE CONSTRAINT TRIGGER walk AFTER INSERT ON audit_log
            DEFERRABLE INITIALLY DEFERRED
            FOR EACH ROW EXECUTE FUNCTION public.walk()";
    fixture.database.run(beside).await;
    let mut walk = Walk {
        store,
        fixture,
        by,
        side,
        done: Vec::new(),
    };
    walk.new_events().await;
    crate::manage::tests::every_change(&mut walk).await;
    crate::invitations::every_change(&mut walk).await;
    crate::mail::every_change(&mut walk).await;
    crate::organization::every_change(&mut walk).await;
    crate::front_check::every_change(&mut walk).await;
    crate::plans::every_change(&mut walk).await;
    crate::approvals::every_change(&mut walk).await;
    walk.done
}

/// Someone with a stolen key can fill the line, and does not stay in by it. So whatever takes
/// something away goes through [`Store::take_away`], and nothing else does.
#[tokio::test]
async fn what_takes_something_away_goes_past_a_full_line() {
    let fixture = Fixture::create().await;
    let by = inside(&fixture.store, &fixture.a, &fixture.a.admin).await;
    // Which these are is said by what each of them writes down.
    let known = every_change(&fixture.store, &fixture, &by, &fixture.a).await;
    for change in &known {
        assert_eq!(change.result, Ok(()), "{}", change.name);
        assert_eq!(change.told, change.took_away, "{}: told", change.name);
    }

    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = inside(store, a, &a.admin).await;
    let full = store.turns.keep_full(a.organization.as_uuid());
    let done = tokio::select! {
        () = full => unreachable!(),
        done = every_change(store, &fixture, &by, a) => done,
    };
    assert_eq!(done.len(), known.len());
    for (change, known) in done.iter().zip(&known) {
        let expected = if known.took_away {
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

/// Whoever was let in a moment before changes nothing once that has ended, by any way there is.
#[tokio::test]
async fn no_change_is_made_by_someone_who_stands_there_no_more() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (agent, person) = crate::manage::tests::two_who_ended(&fixture).await;
    let log = "SELECT count(*) FROM audit_log";
    let before = fixture.database.value(log).await;
    for by in [&agent, &person] {
        for change in every_change(store, &fixture, by, a).await {
            let refused = Err(Error::NotAllowed(NotAllowed::Permission));
            assert_eq!(change.result, refused, "{}", change.name);
        }
    }
    assert_eq!(fixture.database.value(log).await, before);
}

/// The functions in a file that change something in an organization for someone who asks.
fn changes_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut function = "";
    for line in text.lines() {
        if let Some((_, rest)) = line.split_once("async fn ") {
            let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_');
            function = rest.split_at(end.unwrap_or(rest.len())).0;
        }
        let changes = ["change(", "take_away("].iter().any(|call| {
            // A long one goes on in the next line.
            let after = line.split_once("self.").map(|(_, after)| after);
            let after = after.or_else(|| line.trim_start().strip_prefix('.'));
            after.is_some_and(|after| after.starts_with(call))
        });
        // These two are what the others are made with.
        if changes && !["change", "take_away"].contains(&function) {
            found.push(function.to_owned());
        }
    }
    found
}

#[tokio::test]
async fn every_change_there_is_is_among_them() {
    let mut there = Vec::new();
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(folder) = folders.pop() {
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if !["changes.rs", "testing.rs"]
                .iter()
                .any(|own| path.ends_with(own))
            {
                there.extend(changes_in(&std::fs::read_to_string(path).unwrap()));
            }
        }
    }
    there.sort();
    there.dedup();
    assert!(there.len() > 10, "{there:?}");

    let fixture = Fixture::create().await;
    let by = inside(&fixture.store, &fixture.a, &fixture.a.admin).await;
    let done = every_change(&fixture.store, &fixture, &by, &fixture.a).await;
    let mut made: Vec<_> = done
        .iter()
        .filter_map(|change| change.name.split(' ').next())
        .collect();
    made.sort_unstable();
    made.dedup();
    assert_eq!(made, there);
}
