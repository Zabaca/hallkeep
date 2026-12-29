//! Who wrote their own details there, out of its log. authentik writes down all that was on the page that somebody
//! saved, and not what of it was new. So a value is held against the others that the log has: those that were saved
//! at another time, those of a sign-in, and the name in an entry about them by somebody else.

use std::collections::{BTreeMap, BTreeSet};

use futures_util::{StreamExt, TryStreamExt, stream};
use serde_json::Value;
use time::OffsetDateTime;

use crate::client::{AT_ONCE, Authentik, PAGE};
use crate::theirs::{Event, Field, Oldest, Page};
use crate::{ByLog, Moving, NotRead, OwnChanges, Person, TheirPerson, Wrote};

/// Right before somebody's page is in the log, what it did to them is, with the new name.
const SAME_MOMENT: time::Duration = time::Duration::seconds(10);

/// A length of time as authentik writes it, such as `weeks=3;days=2`.
fn length(written: &str) -> Option<time::Duration> {
    let mut all = time::Duration::ZERO;
    for part in written.split([';', ',']) {
        let (what, many) = part.split_once('=')?;
        let many: f64 = many.trim().parse().ok()?;
        let one = match what.trim().to_ascii_lowercase().as_str() {
            "weeks" => 604_800.0,
            "days" => 86_400.0,
            "hours" => 3_600.0,
            "minutes" => 60.0,
            "seconds" => 1.0,
            _ => return None,
        };
        let seconds = time::Duration::checked_seconds_f64(many * one)?;
        all = all.checked_add(seconds)?;
    }
    Some(all)
}

/// One time that somebody saved something of their own.
#[derive(Debug)]
struct Save {
    at: OffsetDateTime,
    /// It made them, so whatever is in it they wrote as something new.
    made_them: bool,
    wrote: BTreeMap<Field, Value>,
}

/// What they had before they saved anything.
#[derive(Debug, Default)]
struct Before {
    login: Option<String>,
    address: Option<String>,
    name: Option<String>,
    /// When they signed in with `login`.
    login_at: Option<OffsetDateTime>,
}

impl Before {
    /// Nothing tells of an attribute what it was.
    fn of(&self, field: &Field) -> Option<&str> {
        match field {
            Field::Login => self.login.as_deref(),
            Field::Address => self.address.as_deref(),
            Field::Name => self.name.as_deref(),
            Field::Attribute(_) => None,
        }
    }
}

/// What they have now.
fn now<'a>(field: &Field, person: &'a Person) -> Option<&'a str> {
    match field {
        Field::Login => Some(&person.known_as.login),
        Field::Address => Some(&person.known_as.address),
        Field::Name => Some(&person.name),
        Field::Attribute(_) => None,
    }
}

fn by_log(field: &Field, saves: &[Save], before: &Before, person: &Person) -> ByLog {
    let mut made = saves.iter().filter(|save| save.made_them);
    if made.any(|save| save.wrote.get(field).is_some_and(|wrote| wrote != "")) {
        return ByLog::Changed;
    }
    let was = before.of(field);
    if was.is_some() && was == now(field, person) {
        // Also when they wrote something else in between, and it was put back.
        return ByLog::Same;
    }
    let mut wrote = saves.iter().filter_map(|save| save.wrote.get(field));
    let Some(one) = wrote.next() else {
        return ByLog::Same;
    };
    if wrote.any(|other| other != one) {
        return ByLog::Changed;
    }
    match was {
        Some(before) if one.as_str() == Some(before) => ByLog::Same,
        Some(_) => ByLog::Changed,
        None => ByLog::NobodyKnows,
    }
}

/// Whether they themselves wrote what they sign in as today: a page that they saved has it, right before that they had
/// another, and nobody else changed them in between. Each page has all that they are, so one that they saved for
/// something else has also what an admin gave them.
fn wrote_what_they_have(
    saves: &[Save],
    before: &Before,
    others: &[OffsetDateTime],
    person: &Person,
) -> bool {
    let is = &*person.known_as.login;
    let mut had: Vec<_> = saves
        .iter()
        .filter_map(|save| Some((save.at, save.wrote.get(&Field::Login)?.as_str()?)))
        .chain(before.login_at.zip(before.login.as_deref()))
        .collect();
    had.sort_by_key(|(at, _)| *at);
    let made = saves.iter().filter(|save| save.made_them);
    let mut made = made.filter_map(|save| save.wrote.get(&Field::Login));
    made.any(|login| login.as_str() == Some(is))
        || had.windows(2).any(|two| {
            let [(was_at, was), (at, wrote)] = two else {
                return false;
            };
            let between = |other: &OffsetDateTime| was_at < other && *other < *at - SAME_MOMENT;
            wrote == &is && was != &is && !others.iter().any(between)
        })
}

impl Authentik {
    /// Who signed themselves up there, and who changed their own details, as far back as its log goes. A password
    /// alone is none of them, nor is the language of its pages.
    pub async fn changed_own(&self, moving: &Moving) -> Result<OwnChanges, NotRead> {
        tokio::time::timeout(self.limits.whole, self.each_change(moving))
            .await
            .map_err(|_| NotRead::TooLong)?
    }

    async fn each_change(&self, moving: &Moving) -> Result<OwnChanges, NotRead> {
        let mut changed = OwnChanges {
            since: self.log_begins(&moving.log_kept).await?,
            ..OwnChanges::default()
        };
        let mut saves: BTreeMap<TheirPerson, Vec<Save>> = BTreeMap::new();
        let query = [("action", "user_write"), ("ordering", "-created")];
        let more = self.each_event(&query, |event| {
            let person = event.user.whose().map(TheirPerson);
            let person = person.filter(|person| moving.people.contains_key(person));
            let Some(person) = person.filter(|_| event.action == "user_write") else {
                return true;
            };
            if event.context.created() {
                let last = changed.signed_up.entry(person).or_insert(event.created);
                *last = event.created.max(*last);
            }
            let wrote = event.context.wrote();
            if !wrote.is_empty() {
                let at = event.created;
                let made_them = event.context.created();
                saves.entry(person).or_default().push(Save {
                    at,
                    made_them,
                    wrote,
                });
            }
            true
        });
        // Whatever is older than the last that was read is not known.
        let back_to = more.await?;
        changed.since = changed.since.max(back_to);
        let asked = saves.iter().map(|(person, saves)| async {
            let before = if changed.signed_up.contains_key(person) {
                Before::default()
            } else {
                let login = moving.people.get(person);
                let login = login.map(|one| one.known_as.login.as_str());
                self.had_before(*person, login, saves).await?
            };
            let others = self.changed_by_others(*person).await?;
            Ok::<_, NotRead>((*person, before, others))
        });
        let before: Vec<_> = stream::iter(asked)
            .buffer_unordered(AT_ONCE)
            .try_collect()
            .await?;
        for (person, before, others) in &before {
            let (Some(saves), Some(is)) = (saves.get(person), moving.people.get(person)) else {
                continue;
            };
            let of = |field| by_log(&field, saves, before, is);
            let login = of(Field::Login);
            let address = of(Field::Address);
            let details = login.max(of(Field::Name)).max(address);
            let last = saves.iter().map(|save| save.at).max();
            if let Some(last) = last.filter(|_| details != ByLog::Same)
                && !changed.signed_up.contains_key(person)
            {
                changed.last.insert(*person, last);
            }
            let fields: BTreeSet<_> = saves.iter().flat_map(|save| save.wrote.keys()).collect();
            let any = fields.iter().map(|field| by_log(field, saves, before, is));
            let wrote = Wrote {
                login,
                has_login_they_wrote: login == ByLog::Changed
                    && wrote_what_they_have(saves, before, others, is),
                address,
                upn: of(Field::upn()),
                any: any.max().unwrap_or_default(),
            };
            changed.wrote.insert(*person, wrote);
        }
        self.as_superuser().await?;
        Ok(changed)
    }

    /// When somebody else changed them.
    async fn changed_by_others(&self, person: TheirPerson) -> Result<Vec<OffsetDateTime>, NotRead> {
        let number = person.0.to_string();
        let query = [
            ("context_model_app", "authentik_core"),
            ("context_model_name", "user"),
            ("context_model_pk", &*number),
            ("ordering", "created"),
        ];
        let mut all = Vec::new();
        let more = self.each_event(&query, |event| {
            if event.user.whose().is_some_and(|by| by != person.0) {
                all.push(event.created);
            }
            true
        });
        more.await?;
        Ok(all)
    }

    /// Whoever saves something has got in before, and that is in the log with what they signed in as and with
    /// their address. What they were called stands where somebody else made or changed them.
    async fn had_before(
        &self,
        person: TheirPerson,
        login: Option<&str>,
        saves: &[Save],
    ) -> Result<Before, NotRead> {
        let mut had = Before::default();
        let Some(first) = saves.iter().min_by_key(|save| save.at) else {
            return Ok(had);
        };
        let theirs = |event: &Event| {
            event.action == "login"
                && event.user.whose() == Some(person.0)
                && event.created < first.at
        };
        let wrote = |field: &Field| first.wrote.get(field).and_then(Value::as_str);
        // By what they wrote. If there is none, they were called something else: what they are called now, or
        // it is looked for by their address.
        let mut asked = None;
        for (by, value) in [
            ("username", wrote(&Field::Login)),
            ("username", login),
            ("search", wrote(&Field::Address)),
        ] {
            let Some(value) = value.filter(|value| !value.is_empty() && asked != Some(*value))
            else {
                continue;
            };
            asked = Some(value);
            // Of a sign-in that failed the name is what somebody typed, whoever that was.
            let query = [("action", "login"), (by, value), ("ordering", "created")];
            let all = self.each_event(&query, |event| {
                if theirs(event) {
                    had.login.clone_from(&event.user.username);
                    had.address.clone_from(&event.user.email);
                    had.login_at = Some(event.created);
                }
                event.created < first.at
            });
            all.await?;
            if had.login.is_some() {
                break;
            }
        }
        let number = person.0.to_string();
        let query = [
            ("context_model_app", "authentik_core"),
            ("context_model_name", "user"),
            ("context_model_pk", &*number),
            ("ordering", "created"),
        ];
        let all = self.each_event(&query, |event| {
            let is_before = event.created < first.at - SAME_MOMENT;
            if is_before
                && event.user.whose() != Some(person.0)
                && let Some(name) = event.context.name_of(person.0)
            {
                had.name = Some(name.to_owned());
            }
            is_before
        });
        all.await?;
        Ok(had)
    }

    /// Goes through its log until `goes_on` says no. When there is more than is read, it says how far it came.
    async fn each_event(
        &self,
        query: &[(&str, &str)],
        mut goes_on: impl FnMut(&Event) -> bool,
    ) -> Result<Option<OffsetDateTime>, NotRead> {
        // From the newest on, what comes meanwhile only moves the rest along, and nothing is passed over.
        let mut seen = BTreeSet::new();
        let mut last = None;
        for number in 1_usize.. {
            let query = query.iter().map(|(of, is)| (*of, (*is).to_owned()));
            let which = [
                ("page_size", PAGE.to_string()),
                ("page", number.to_string()),
            ];
            let query: Vec<_> = query.chain(which).collect();
            let page: Page<Event> = self.get(&["events", "events"], &query).await?;
            let before = seen.len();
            for event in page.results {
                if !seen.insert(event.pk) {
                    continue;
                }
                last = Some(event.created);
                if !goes_on(&event) {
                    return Ok(None);
                }
            }
            if number.saturating_mul(PAGE) >= page.pagination.count || seen.len() == before {
                break;
            }
            if seen.len() >= self.limits.things {
                return Ok(last);
            }
        }
        Ok(None)
    }

    /// Before this its log tells nothing. An entry can be older than it is kept for now, and then others of its
    /// time are gone already. None when there is no entry: somebody emptied it, and nobody can say when.
    async fn log_begins(&self, kept: &str) -> Result<Option<OffsetDateTime>, NotRead> {
        let query = [
            ("ordering", "created".to_owned()),
            ("page_size", "1".to_owned()),
        ];
        let page: Page<Oldest> = self.get(&["events", "events"], &query).await?;
        let Some(oldest) = page.results.first().map(|event| event.created) else {
            return Ok(None);
        };
        let kept = length(kept);
        let kept = kept.and_then(|kept| OffsetDateTime::now_utc().checked_sub(kept));
        Ok(Some(oldest).max(kept))
    }
}
