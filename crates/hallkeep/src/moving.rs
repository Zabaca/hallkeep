//! `hallkeep import authentik people`: an owner is asked whether these people may come from an authentik (ticket
//! 36d). It is done at the machine itself, since it takes the word of whoever runs Hallkeep for what it read. An
//! owner says yes to it on their page (`signin`), and nobody is brought before ([`bring`]).

mod bring;
mod ids;

use std::collections::BTreeMap;

use hallkeep_authentik::{Connection, Reading, Why};
use hallkeep_cli::{Exit, PeopleToBring, Problem, SHELLS, Source, one_word};
use hallkeep_core::{
    ComesIn, HereAlready, KeptId, MOVE_LASTS, Mention, MoveId, MoveList, NewMove, OrganizationId,
    SignIns, SignsInBy, day_and_time,
};
use hallkeep_keys::text_print;
use hallkeep_store::{SetupError, Store};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::config::DatabaseSetting;
use crate::links::open;

/// The list as it is kept, and its print. The text is the same from the same list each time, so the print is
/// worked out anew from what is kept, whatever the database made of the text.
pub fn written(list: &MoveList) -> Result<(String, [u8; 32]), Problem> {
    let text = serde_json::to_string(list).map_err(|_| {
        Problem::new(
            Exit::Failed,
            "list_not_written",
            "The list of who would come could not be written.",
            "This is a fault of Hallkeep. Tell us of it.",
        )
    })?;
    let print = text_print(&text);
    Ok((text, print))
}

pub async fn ask(
    asked: &PeopleToBring<DatabaseSetting>,
    source: &Source,
    json: bool,
) -> Result<String, Problem> {
    let url = asked.machine.alone();
    let url = url.map_err(|faults| at_the_machine(faults.to_string()))?;
    let store = open(&url).await.map_err(not_opened)?;
    let Some(installation) = store.installation().await.map_err(stored)? else {
        return Err(Problem::new(
            Exit::Failed,
            "not_set_up",
            "Hallkeep has not been set up, so nobody can come to it.",
            "Make a link to set it up with: \"hallkeep setup-link\".",
        ));
    };
    let all = store.organizations().await.map_err(stored)?;
    let to = the_one(&all, asked.organization.as_deref())?;
    if let Some(id) = &asked.agreed {
        let brought = bring::bring(id, asked, source, &url, to, json).await;
        return brought.map_err(|problem| reminded(problem, source));
    }
    let read = read(asked, source, &store, to).await;
    let (reading, list) = read.map_err(|problem| reminded(problem, source))?;
    let (shown, print) = written(&list)?;
    let new = NewMove {
        id: MoveId::new(),
        print,
        shown,
    };
    let now = OffsetDateTime::now_utc();
    let kept = store.ask_for_move(to.id, &new, now).await;
    kept.map_err(|error| reminded(stored(error), source))?;
    let link = format!("{}/moves/{}/{}", installation.issuer, to.name, new.id);
    let until = now + MOVE_LASTS;
    // Whoever is here already gets in as they do now.
    let by_letter = list.people.values().filter(|one| {
        matches!(one.here, HereAlready::No | HereAlready::Waits)
            && matches!(one.comes_in, ComesIn::Letter(_))
    });
    let by_letter = by_letter.count();
    let reminder = source.has_database().then(|| reminder(&reading));
    let programs = programs(&reading);
    let next = next(asked, source, to, new.id);
    if json {
        let asked = json!({
            "move": new.id,
            "link": link,
            "expires_at": until.format(&Rfc3339).unwrap_or_default(),
            "come": list.people.len(),
            "stay": list.stay.len(),
            "need_a_letter": by_letter,
            "programs": programs,
            "then": next,
            "reminder": reminder,
        });
        return Ok(format!("{asked:#}"));
    }
    let mut said = vec![
        format!(
            "{} from {} to {}, and {} behind. {} a letter to get in.",
            many(list.people.len(), "person can come", "people can come"),
            list.from,
            to.title,
            many(list.stay.len(), "stays", "stay"),
            many(by_letter, "needs", "need"),
        ),
        format!(
            "Nobody has been brought. An owner of {} reads here who comes and how, and says yes. The page is there until {}:\n\n  {link}",
            to.title,
            day_and_time(until),
        ),
        format!("Once they have said yes, this brings them, until then too:\n\n  {next}"),
    ];
    said.extend(about(&next));
    said.extend(programs_said(&programs));
    said.extend(reminder);
    Ok(said.join("\n\n"))
}

/// The service accounts there, which are neither among those who come nor among those who stay.
fn programs(reading: &Reading) -> Vec<&str> {
    let left = reading.moving.left.iter();
    let left = left.filter(|one| one.why == Why::Program);
    left.map(|one| one.called.as_str()).collect()
}

/// Nobody reads through a hundred: authentik makes one for each outpost.
fn programs_said(all: &[&str]) -> Option<String> {
    const NAMED: usize = 8;
    let more = match all.len().saturating_sub(NAMED) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    let named: Vec<_> = all.iter().take(NAMED).copied().collect();
    (!all.is_empty()).then(|| {
        format!(
            "{} there, in neither number, since nobody signs in with one: {}{more}. {}",
            many(all.len(), "service account is", "service accounts are"),
            named.join(", "),
            Why::Program.fix()
        )
    })
}

/// What to type after the yes. Neither the token nor a password is in it.
fn next(
    asked: &PeopleToBring<DatabaseSetting>,
    source: &Source,
    to: &Mention<OrganizationId>,
    id: MoveId,
) -> String {
    let mut words = vec![
        "hallkeep import authentik people".to_owned(),
        typed(asked.address.trim()),
    ];
    if let Some(database) = &asked.authentik_database {
        words.push(format!("--authentik-database {}", typed(database)));
    }
    if asked.organization.is_some() {
        words.push(format!("--organization {}", to.name));
    }
    if source.allow_http {
        words.push("--allow-http".to_owned());
    }
    words.push(format!("--move {id} --into from-authentik"));
    words.join(" ")
}

/// Stands for an address that shells do not read the same.
const TYPED: &str = "ADDRESS";

/// What somebody has to know who copies the command.
fn about(next: &str) -> impl Iterator<Item = String> {
    let by_hand = next.contains(TYPED).then(|| {
        format!("{TYPED} is an address that you gave in this command. Not every shell reads it the same: type it there by hand, quoted as yours wants it.")
    });
    let quoted = next.contains('\'').then(|| SHELLS.to_owned());
    quoted.into_iter().chain(by_hand)
}

/// What was typed in this command, as every shell reads it.
fn typed(word: &str) -> String {
    one_word(word).unwrap_or_else(|| TYPED.to_owned())
}

async fn read(
    asked: &PeopleToBring<DatabaseSetting>,
    source: &Source,
    store: &Store,
    to: &Mention<OrganizationId>,
) -> Result<(Reading, MoveList), Problem> {
    let reading = source.read(&asked.let_past).await?;
    let meets = store.who_meets(to.id, &reading.asks_about()).await;
    let meets: BTreeMap<_, _> = meets.map_err(stored)?;
    let mut list = reading.list(asked.address.trim(), &meets, asked.unused_days);
    list.owners_wait = store.owners_who_wait(to.id).await.map_err(stored)?;
    list.set_came_before(store.who_came_from_there(to.id).await.map_err(stored)?);
    let kept = store.ids_kept(to.id).await.map_err(stored)?;
    list.set_ids_here(&kept);
    let until = store.no_ids_until(to.id).await.map_err(stored)?;
    list.set_no_ids_until(&until, &kept);
    held_against_those_here(&mut list, &reading, store, to, &kept).await?;
    if list.people.is_empty() {
        let mut why: Vec<_> = list.stay.iter().map(|one| one.why).collect();
        why.dedup();
        let why: Vec<_> = why
            .iter()
            .map(|why| format!("{} {}", why.says(), why.fix()))
            .collect();
        return Err(Problem::new(
            Exit::Refused,
            "nobody_to_bring",
            format!(
                "Nobody can come from there: {}. No owner was asked.",
                many(list.stay.len(), "stays behind", "stay behind")
            ),
            why.join(" "),
        ));
    }
    Ok((reading, list))
}

/// Whether an app there has the short name of another one here.
async fn held_against_those_here(
    list: &mut MoveList,
    reading: &Reading,
    store: &Store,
    to: &Mention<OrganizationId>,
    kept: &[KeptId],
) -> Result<(), Problem> {
    let there = reading.moving.apps.iter().filter_map(|(id, app)| {
        let by = match &app.connection {
            Connection::Oidc(oidc) => SignsInBy::Oidc(oidc.redirect_addresses.clone()),
            Connection::FrontCheck { host } => SignsInBy::FrontCheck(host.clone()),
            Connection::Saml(_) => SignsInBy::Saml,
            Connection::None => return None,
        };
        Some((id.0.clone(), by))
    });
    let here = store.how_apps_sign_in(to.id).await.map_err(stored)?;
    list.set_perhaps_another(&here, &there.collect(), kept);
    Ok(())
}

/// The login is there until somebody removes it, also when this failed on the way.
fn reminded(problem: Problem, source: &Source) -> Problem {
    if source.has_database() {
        problem.and(REMOVE)
    } else {
        problem
    }
}

const REMOVE: &str = "The login that you gave can read every password hash in authentik's database, and is there until it is removed: run docs/moving/login-remove.sql on the day of the move, and end the token in authentik too.";

fn reminder(reading: &Reading) -> String {
    let can_do_more = reading
        .proofs
        .as_ref()
        .is_some_and(|proofs| !proofs.everybody_may.is_empty());
    let more = if can_do_more {
        " Until then, whoever has its password can do in that database whatever authentik can."
    } else {
        ""
    };
    format!("{REMOVE}{more}")
}

fn many(count: usize, one: &str, more: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {more}")
    }
}

/// What the commands at the machine say of themselves: what is wrong, what to do, and its code at the end.
fn at_the_machine(said: String) -> Problem {
    let (said, code) = said
        .strip_suffix(']')
        .and_then(|said| said.rsplit_once(" ["))
        .unwrap_or((&said, "failed"));
    match said.split_once(". ") {
        Some((detail, fix)) => Problem::new(Exit::Failed, code, format!("{detail}."), fix),
        None => Problem::new(Exit::Failed, code, said, "Try again."),
    }
}

/// The words for a Hallkeep that starts are not those for a command, which is given once more.
fn not_opened(said: String) -> Problem {
    let interrupted = SetupError::Interrupted;
    if said.ends_with(&format!("[{}]", interrupted.code())) {
        return Problem::new(
            Exit::Failed,
            interrupted.code(),
            "The database went away before this command had begun, and nobody was brought by it.",
            "Give the same command again once the database is back. Whoever was brought before is here whole and stays.",
        );
    }
    at_the_machine(said)
}

fn stored(error: hallkeep_store::Error) -> Problem {
    at_the_machine(format!("{error} [{}]", error.code()))
}

fn the_one<'a>(
    all: &'a [Mention<OrganizationId>],
    named: Option<&str>,
) -> Result<&'a Mention<OrganizationId>, Problem> {
    let found = match (named, all) {
        (None, [one]) => Some(one),
        (None, _) => None,
        (Some(named), all) => all.iter().find(|one| one.name == named),
    };
    found.ok_or_else(|| {
        let names: Vec<_> = all.iter().map(|one| one.name.as_str()).collect();
        Problem::new(
            Exit::Usage,
            "organization_unclear",
            "It is not clear to which organization they are to come. Nothing was done.",
            format!(
                "Say so with --organization and one of these: {}.",
                names.join(", ")
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use hallkeep_core::{AppComes, CameFromThere, ChangedThere, IdsOf, WhyNoId};

    use super::*;

    /// Refusal: a yes is to what the page marks as well. To a page that marks less it is no yes to this one.
    #[test]
    fn whatever_the_page_marks_is_in_the_print() {
        let list = || MoveList {
            page: MoveList::PAGE,
            from: "https://authentik.example.com".to_owned(),
            release: "2026.11.1".to_owned(),
            people: BTreeMap::new(),
            stay: Vec::new(),
            owners_wait: Vec::new(),
            came_before: Vec::new(),
            changed: ChangedThere::default(),
            apps: vec![AppComes {
                app: "wiki".to_owned(),
                name: None,
                title: "Wiki".to_owned(),
                open_there: 1,
                open_here: 1,
                only_there: Vec::new(),
                closed_to: Vec::new(),
                shut: Vec::new(),
                ids: IdsOf::Kind("user_username".to_owned()),
                tells_login: false,
                without: BTreeMap::new(),
                lose_nothing: BTreeSet::new(),
                kept_otherwise: Vec::new(),
                nobody_knows: Vec::new(),
                no_ids_until: None,
                open_to_others: false,
                lack_ids: 0,
                perhaps_another: None,
            }],
            let_past: Vec::new(),
            unused_days: 90,
            login: None,
        };
        let who = || "7".to_owned();
        let before = CameFromThere {
            id_there: who(),
            name: "Kim".to_owned(),
            address: "kim@example.com".to_owned(),
            login: "kim".to_owned(),
        };
        let changes: [&dyn Fn(&mut MoveList); 7] = [
            &|list| list.set_came_before(vec![before.clone()]),
            &|_| {},
            &|list| list.page += 1,
            &|list| list.changed.logins = [who()].into(),
            &|list| list.apps[0].tells_login = true,
            &|list| list.apps[0].nobody_knows = vec![who()],
            &|list| list.apps[0].without = [(who(), WhyNoId::Written)].into(),
        ];
        let prints = changes.iter().map(|change| {
            let mut list = list();
            change(&mut list);
            written(&list).unwrap().1
        });
        let prints: BTreeSet<_> = prints.collect();
        assert_eq!(prints.len(), changes.len());
    }

    #[test]
    fn an_address_is_one_word_to_every_shell_or_is_typed_by_hand() {
        for (address, stands, much) in [
            ("https://authentik.example.com:9443", None, 0),
            (
                "postgres://it%20@example.com/a",
                Some("'postgres://it%20@example.com/a'"),
                1,
            ),
            (
                "postgres://it@example.com/a;b",
                Some("'postgres://it@example.com/a;b'"),
                1,
            ),
            ("postgres://it@example.com/a'b", Some("ADDRESS"), 1),
            ("postgres://it@example.com/a\u{202e}b", Some("ADDRESS"), 1),
        ] {
            let word = typed(address);
            assert_eq!(word, stands.unwrap_or(address));
            assert_eq!(about(&word).count(), much, "{address}");
        }
        assert_eq!(about(&format!("'a%b' {TYPED}")).count(), 2);
    }
}
