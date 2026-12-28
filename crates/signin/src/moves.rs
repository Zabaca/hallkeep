//! The page on which an owner reads who would come from another login server, and says yes to it (ticket 36). It is
//! made of the list that the yes is to, and of nothing else. What there is none of is not on it, so that a small
//! firm with nothing odd has little to read.

use std::collections::BTreeMap;
use std::fmt::Display;

use askama::Template;
use axum::extract::rejection::FormRejection;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Extension, Form, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{
    Acting, AppComes, ApprovalFailure, ComesIn, Failure, HereAlready, Mention, Move, MoveId,
    MoveList, OrganizationId, OwnerWaits, PersonComes, WhyNoId,
};
use serde::Deserialize;
use time::{Duration, OffsetDateTime};

use crate::approvals::{ago, failed, long, path_of, stored_or_missing};
use crate::pages::{Frame, show};
use crate::problem::Problem;
use crate::site::{Here, Part};
use crate::when::{When, day, moment};
use crate::{App, Storage};

const AT: &str = "/moves";
/// From how many names on a list is closed until somebody opens it.
const FOLDED: usize = 200;
/// How many stand on one page. A longer list has pages of its own.
const ON_A_PAGE: usize = 500;
/// Whoever changed their details longer ago is named in a list that is closed.
const LATELY: Duration = Duration::days(90);

pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
        .route(
            "/moves/{organization}/{move}",
            get(page::<S>).post(answer::<S>),
        )
        .route("/moves/{organization}/{move}/sign-in", get(again::<S>))
        .route("/moves/{organization}/{move}/{names}", get(names::<S>))
}

/// Somebody in a list.
#[derive(Debug, Default, PartialEq, Eq)]
struct Line {
    name: String,
    address: String,
    /// What else there is to say of them here.
    more: String,
    at: Option<OffsetDateTime>,
}

impl Line {
    fn of(person: &PersonComes) -> Self {
        Self {
            name: person.name.clone(),
            address: person.address.clone(),
            ..Self::default()
        }
    }

    fn of_owner(owner: &OwnerWaits) -> Self {
        Self {
            name: owner.name.clone(),
            address: owner.address.clone(),
            ..Self::default()
        }
    }

    fn day(&self) -> Option<When> {
        self.at.as_ref().map(day)
    }
}

/// So many of whom the same is so, with their names.
#[derive(Debug, Default)]
struct Item {
    /// Its page, when it needs one.
    key: String,
    says: String,
    /// What to do about it, or what else to know.
    then: Vec<String>,
    names: Vec<Line>,
    is_open: bool,
}

impl Item {
    fn has_pages(&self) -> bool {
        self.names.len() > ON_A_PAGE
    }

    fn opens(&self) -> bool {
        self.is_open && self.names.len() <= FOLDED
    }
}

#[derive(Debug, Default)]
struct Chapter {
    title: &'static str,
    says: Vec<String>,
    items: Vec<Item>,
    after: Vec<String>,
}

impl Chapter {
    fn is_empty(&self) -> bool {
        self.items.is_empty() && self.says.is_empty()
    }
}

/// One, or how many.
fn many(count: usize, one: &str, more: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {more}")
    }
}

fn people(count: usize) -> String {
    many(count, "person", "people")
}

/// A length of time as authentik has it, `weeks=3;days=2`.
fn kept(for_: &str) -> String {
    let parts = for_.split([';', ',']);
    let parts = parts.map(|part| {
        part.split_once('=').map_or_else(
            || part.trim().to_owned(),
            |(what, many)| format!("{} {}", many.trim(), what.trim()),
        )
    });
    parts.collect::<Vec<_>>().join(" and ")
}

/// All that is on the page, in the order in which it is read.
fn chapters(list: &MoveList, sends_mail: bool, now: OffsetDateTime) -> Vec<Chapter> {
    let all = [
        look_first(list, now),
        who_comes(list),
        how_they_get_in(list, sends_mail),
        who_stays(list),
        let_past(list),
        apps(list),
    ];
    all.into_iter().filter(|one| !one.is_empty()).collect()
}

fn those(list: &MoveList, are: impl Fn(&PersonComes) -> bool) -> Vec<Line> {
    let people = list.people.values().filter(|one| are(one));
    let mut lines: Vec<_> = people.map(Line::of).collect();
    lines.sort_by_cached_key(|line| (line.name.to_lowercase(), line.address.clone()));
    lines
}

fn look_first(list: &MoveList, now: OffsetDateTime) -> Chapter {
    let mut items = Vec::new();
    if let Some(login) = &list.login {
        let then = if login.has_no_end {
            "It does not end by itself."
        } else {
            "Until it ends, whoever has its password can do that too."
        };
        if !login.everybody_may.is_empty() || login.has_no_end {
            let may = login.everybody_may.join("; ");
            items.push(Item {
                says: if may.is_empty() {
                    "The login that reads authentik's database can read every password hash there.".to_owned()
                } else {
                    format!("The login that reads authentik's database can do more than read. Everybody may {may}.")
                },
                then: vec![format!("{then} Have it removed on the day of the move.")],
                ..Item::default()
            });
        }
    }
    let changed = list.changed.people.iter().filter_map(|one| {
        let person = list.people.get(&one.person)?;
        Some(Line {
            more: format!("signs in there as {}", person.login),
            at: Some(one.at),
            ..Line::of(person)
        })
    });
    let (lately, before): (Vec<_>, Vec<_>) =
        changed.partition(|line| line.at.is_some_and(|at| now - at < LATELY));
    let back = match &list.changed.back_to {
        Some(_) => "There were more than were read, so somebody may be missing here.".to_owned(),
        None => format!("authentik keeps this for {}.", kept(&list.changed.kept_for)),
    };
    let which = "Their name, their address or what they sign in as there: authentik does not say which. See that each address is still theirs.";
    for (key, names, is_open, says) in [
        (
            "changed",
            lately,
            true,
            "changed their own details there in the last 90 days.",
        ),
        ("changed-before", before, false, "changed them longer ago."),
    ] {
        if !names.is_empty() {
            items.push(Item {
                key: key.to_owned(),
                says: format!("{} {says}", people(names.len())),
                then: vec![which.to_owned(), back.clone()],
                names,
                is_open,
            });
        }
    }
    let owners: Vec<_> = list.owners_wait.iter().map(Line::of_owner).collect();
    if !owners.is_empty() {
        let verb = if owners.len() == 1 {
            "owner here came from there before and has"
        } else {
            "owners here came from there before and have"
        };
        items.push(Item {
            key: "owners".to_owned(),
            says: format!("{} {verb} not been here yet.", owners.len()),
            then: vec![format!(
                "While no other owner can get in, a password from there does not end after {}, though nobody has used it. See that they sign in, or take the role of an owner from them.",
                many(list.unused_days.into(), "day", "days")
            )],
            names: owners,
            is_open: true,
        });
    }
    let members = those(list, |one| one.here == HereAlready::Member);
    if !members.is_empty() {
        let (verb, whose) = if members.len() == 1 {
            ("is a member here already.", "They keep")
        } else {
            ("are members here already.", "Each keeps")
        };
        items.push(Item {
            key: "members".to_owned(),
            says: format!("{} {verb}", people(members.len())),
            then: vec![format!(
                "{whose} all that they have here, and nothing of it is replaced."
            )],
            names: members,
            is_open: true,
        });
    }
    items.extend(list.apps.iter().filter_map(|app| without(list, app)));
    Chapter {
        title: "Look at this first",
        items,
        ..Chapter::default()
    }
}

/// Those whom an app would not know again.
fn without(list: &MoveList, app: &AppComes) -> Option<Item> {
    let names = app.without.iter().filter_map(|(person, why)| {
        let person = list.people.get(person)?;
        let more = match why {
            WhyNoId::Alike => format!("signs in there as {}", person.login),
            WhyNoId::Invalid => "their id there has a letter that no app can be told".to_owned(),
        };
        Some(Line {
            more,
            ..Line::of(person)
        })
    });
    let names: Vec<_> = names.collect();
    (!names.is_empty()).then(|| Item {
        key: format!("without-{}", app.app),
        says: format!("\"{}\" would not know {} again.", app.title, people(names.len())),
        then: vec!["Two people have the same id for it, or ids that differ only in capitals, or one that cannot be told. Change that in authentik and look again, or it takes them for somebody new.".to_owned()],
        names,
        is_open: true,
    })
}

fn who_comes(list: &MoveList) -> Chapter {
    let is_first = !list
        .people
        .values()
        .any(|one| matches!(one.here, HereAlready::Waits | HereAlready::Came));
    let new = those(list, |one| {
        matches!(one.here, HereAlready::No | HereAlready::Member)
    });
    let waits = those(list, |one| one.here == HereAlready::Waits);
    let came = those(list, |one| one.here == HereAlready::Came);
    let mut items = Vec::new();
    let mut add = |key: &str, says: String, then: &str, names: Vec<Line>, is_open| {
        if !names.is_empty() {
            items.push(Item {
                key: key.to_owned(),
                says,
                then: Some(then.to_owned())
                    .filter(|then| !then.is_empty())
                    .into_iter()
                    .collect(),
                names,
                is_open,
            });
        }
    };
    let says = if is_first {
        format!("All {}", new.len())
    } else {
        format!("{} for the first time", new.len())
    };
    add("people", says, "", new, true);
    add(
        "waits",
        format!("{} came before and have not been here yet", waits.len()),
        "They get in with the password that they have there now.",
        waits,
        false,
    );
    add(
        "came",
        format!("{} came before and have been here", came.len()),
        "Nothing of theirs is replaced.",
        came,
        false,
    );
    Chapter {
        title: "Who comes",
        says: vec!["Each of them signs in here with this address, and with your yes you say that it is theirs. No app is told it before they say so themselves.".to_owned()],
        items,
        ..Chapter::default()
    }
}

fn how_they_get_in(list: &MoveList, sends_mail: bool) -> Chapter {
    // Whoever is here already gets in as they do now.
    let comes = |one: &PersonComes| matches!(one.here, HereAlready::No | HereAlready::Waits);
    let mut items = Vec::new();
    let with_password = those(list, |one| {
        comes(one) && matches!(one.comes_in, ComesIn::Password(_))
    });
    let with_digits = those(list, |one| {
        comes(one) && matches!(one.comes_in, ComesIn::PasswordAndDigits(_))
    });
    let has_password = !with_password.is_empty() || !with_digits.is_empty();
    for (key, names, says) in [
        (
            "password",
            with_password,
            "with the password that they have there.",
        ),
        (
            "digits",
            with_digits,
            "with the password that they have there and the digits of their app.",
        ),
    ] {
        if !names.is_empty() {
            items.push(Item {
                key: key.to_owned(),
                says: format!("{} {says}", people(names.len())),
                names,
                ..Item::default()
            });
        }
    }
    let mut letters = BTreeMap::new();
    for person in list.people.values().filter(|one| comes(one)) {
        if let ComesIn::Letter(why) = person.comes_in {
            letters
                .entry(why)
                .or_insert_with(Vec::new)
                .push(Line::of(person));
        }
    }
    let needs_letter = !letters.is_empty();
    for (at, (why, names)) in letters.into_iter().enumerate() {
        items.push(Item {
            key: format!("letter-{at}"),
            says: format!(
                "{} by a letter that an admin here has to start. {}",
                people(names.len()),
                why.says()
            ),
            names,
            ..Item::default()
        });
    }
    let mut after = Vec::new();
    if needs_letter && !sends_mail {
        after.push(
            "This Hallkeep sends no mail. Whoever needs a letter does not get in until it does."
                .to_owned(),
        );
    }
    if has_password {
        after.push(format!(
            "A password that nobody has used here within {} ends.",
            many(list.unused_days.into(), "day", "days")
        ));
    }
    Chapter {
        title: "How they get in",
        items,
        after,
        ..Chapter::default()
    }
}

fn who_stays(list: &MoveList) -> Chapter {
    let mut by_why = BTreeMap::new();
    for one in &list.stay {
        by_why.entry(one.why).or_insert_with(Vec::new).push(Line {
            name: one.name.clone(),
            address: one.address.clone().unwrap_or_default(),
            more: if one.login == one.name {
                String::new()
            } else {
                format!("signs in there as {}", one.login)
            },
            at: None,
        });
    }
    let is_mended_there = by_why.keys().any(|why| why.is_mended_there());
    let items = by_why
        .into_iter()
        .enumerate()
        .map(|(at, (why, names))| Item {
            key: format!("stays-{at}"),
            says: format!("{}: {}", people(names.len()), why.says()),
            then: vec![why.fix().to_owned()],
            names,
            is_open: true,
        });
    let warns = "Do not invite whoever stays behind for something in authentik: an app would take them for somebody new. Mend it there, and look again.";
    Chapter {
        title: "Who stays behind",
        items: items.collect(),
        after: is_mended_there
            .then(|| warns.to_owned())
            .into_iter()
            .collect(),
        ..Chapter::default()
    }
}

fn let_past(list: &MoveList) -> Chapter {
    let items = list.let_past.iter().map(|one| Item {
        says: format!("{} (\"{}\")", one.flow, one.called),
        then: one
            .turns_away
            .iter()
            .cloned()
            .chain([format!("Before {}.", one.apps.join(", "))])
            .collect(),
        ..Item::default()
    });
    Chapter {
        title: "What people had to pass there, and do not here",
        items: items.collect(),
        ..Chapter::default()
    }
}

fn apps(list: &MoveList) -> Chapter {
    if list.apps.is_empty() {
        return Chapter::default();
    }
    let mut kept = Vec::new();
    let mut items = Vec::new();
    for app in &list.apps {
        let opens = format!(
            "{} could open it there, and {} can here.",
            people(app.open_there),
            app.open_here
        );
        let ids = list.ids_of(app).len();
        let trouble = match &app.ids {
            hallkeep_core::IdsOf::Nobody(why) => why.says(),
            _ => None,
        };
        let login = if ids > 0 && app.tells_login {
            " It goes on being told what they signed in as there."
        } else {
            ""
        };
        let is_whole = app.without.is_empty() && app.open_here >= app.open_there;
        if ids > 0 && is_whole {
            kept.push(Line {
                name: app.title.clone(),
                more: format!("{opens}{login}"),
                ..Line::default()
            });
            continue;
        }
        let mut then = vec![opens];
        if let Some((says, fix)) = trouble {
            then.push(format!("It takes them for somebody new. {says} {fix}"));
        } else if ids > 0 {
            let but = if app.without.is_empty() {
                ""
            } else {
                ", but for those named at the top"
            };
            then.push(format!("It knows those who come again{but}.{login}"));
        }
        items.push(Item {
            says: format!("\"{}\"", app.title),
            then,
            ..Item::default()
        });
    }
    if !kept.is_empty() {
        let says = many(
            kept.len(),
            "app knows everybody again",
            "apps know everybody again",
        );
        items.insert(
            0,
            Item {
                key: "apps".to_owned(),
                says,
                names: kept,
                ..Item::default()
            },
        );
    }
    Chapter {
        title: "The apps",
        items,
        after: vec!["Nobody gets an app by this yes. Each comes with its own file.".to_owned()],
        ..Chapter::default()
    }
}

#[derive(Template)]
#[template(path = "move.html")]
struct MovePage {
    frame: Frame,
    /// The address of the page itself.
    here: String,
    organization: String,
    host: String,
    list: MoveList,
    shown: Move,
    print: String,
    /// Whether they signed in lately enough to say yes.
    lately: bool,
    chapters: Vec<Chapter>,
    now: OffsetDateTime,
}

impl MovePage {
    fn title(&self) -> String {
        let (count, host, to) = (
            people(self.list.people.len()),
            &self.host,
            &self.organization,
        );
        match &self.shown.agreed {
            None => format!("Bring {count} from {host} to {to}?"),
            Some(_) => format!("{count} may come from {host} to {to}"),
        }
    }

    fn yes(&self) -> String {
        format!("Yes, bring {}", people(self.list.people.len()))
    }

    fn left(&self) -> String {
        long(self.shown.expires_at - self.now)
    }

    fn read_at(&self) -> impl Display {
        moment(&self.shown.made_at)
    }
}

/// One of its lists, when it is too long for the page.
#[derive(Template)]
#[template(path = "move_names.html")]
struct NamesPage {
    frame: Frame,
    /// The address of the page that it belongs to.
    back: String,
    item: Item,
    at: usize,
}

impl NamesPage {
    fn count(&self) -> usize {
        self.item.names.len().div_ceil(ON_A_PAGE)
    }

    fn lines(&self) -> impl Iterator<Item = &Line> {
        self.item
            .names
            .iter()
            .skip((self.at - 1) * ON_A_PAGE)
            .take(ON_A_PAGE)
    }
}

/// Who looks, and at what.
struct Seen {
    by: Acting,
    organization: Mention<OrganizationId>,
    id: MoveId,
    path: String,
}

impl<S: Storage> App<S> {
    /// None when they have to sign in first.
    async fn move_seen(
        &self,
        here: &Here,
        names: &(String, String),
    ) -> Result<Option<Seen>, Problem> {
        let path = path_of(AT, names).ok_or(Problem::NotFound)?;
        let id = names.1.parse().map_err(|_| Problem::NotFound)?;
        let seen = self.in_organization(here, &names.0).await?;
        Ok(seen.map(|(by, organization)| Seen {
            by,
            organization,
            id,
            path,
        }))
    }

    /// For an owner. To everybody else it is not there.
    async fn move_page(&self, here: &Here, seen: Seen) -> Result<MovePage, Problem> {
        let now = OffsetDateTime::now_utc();
        let shown = self.storage.move_shown(&seen.by, seen.id, now).await;
        let (shown, lately) = shown.map_err(stored_or_missing::<S>)?;
        let list: MoveList = serde_json::from_str(&shown.shown).map_err(Problem::failed)?;
        let host = list
            .from
            .split_once("://")
            .map_or(&*list.from, |(_, host)| host);
        Ok(MovePage {
            frame: Frame::of(here),
            here: here.link(&seen.path),
            organization: seen.organization.title,
            host: host.trim_end_matches('/').to_owned(),
            chapters: chapters(&list, self.sends_mail, now),
            print: URL_SAFE_NO_PAD.encode(shown.print),
            list,
            shown,
            lately,
            now,
        })
    }
}

async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(names): Part<(String, String)>,
) -> Result<Response, Problem> {
    let Some(seen) = app.move_seen(&here, &names).await? else {
        let to = path_of(AT, &names).ok_or(Problem::NotFound)?;
        return app.sign_in_first(&here, &to).await;
    };
    show(&app.move_page(&here, seen).await?)
}

/// For a yes, which takes a sign-in from the last minutes. It leads back to the page.
async fn again<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(names): Part<(String, String)>,
) -> Result<Response, Problem> {
    let to = path_of(AT, &names).ok_or(Problem::NotFound)?;
    app.sign_in_first(&here, &to).await
}

#[derive(Deserialize)]
struct Which {
    #[serde(default = "first")]
    page: usize,
}

fn first() -> usize {
    1
}

async fn names<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part((organization, id, key)): Part<(String, String, String)>,
    which: Query<Which>,
) -> Result<Response, Problem> {
    let names = (organization, id);
    let Some(seen) = app.move_seen(&here, &names).await? else {
        let to = path_of(AT, &names).ok_or(Problem::NotFound)?;
        return app.sign_in_first(&here, &to).await;
    };
    let page = app.move_page(&here, seen).await?;
    let mut items = page.chapters.into_iter().flat_map(|one| one.items);
    let item = items.find(|item| item.key == key && item.has_pages());
    let names = NamesPage {
        frame: page.frame,
        back: page.here,
        item: item.ok_or(Problem::NotFound)?,
        at: which.page,
    };
    if !(1..=names.count()).contains(&names.at) {
        return Err(Problem::NotFound);
    }
    show(&names)
}

#[derive(Deserialize)]
struct Answered {
    form: String,
    /// The print of what they were shown.
    #[serde(default)]
    seen: String,
}

async fn answer<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(names): Part<(String, String)>,
    sent: Result<Form<Answered>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let seen = app.move_seen(&here, &names).await?;
    let seen = seen.ok_or(Problem::PageOver)?;
    let print = URL_SAFE_NO_PAD.decode(&sent.seen).ok();
    let print = print.and_then(|print| <[u8; 32]>::try_from(print).ok());
    let print = print.ok_or(Problem::Unreadable)?;
    let now = OffsetDateTime::now_utc();
    let agreed = app
        .storage
        .agree_to_move(&seen.by, seen.id, print, now)
        .await;
    if let Err(error) = agreed {
        if S::outage(&error).is_some() {
            return Err(Problem::stored::<S>(error));
        }
        match error.into() {
            Failure::NotFound(_) | Failure::NotAllowed(_) => return Err(Problem::NotFound),
            // The page says that they have to sign in again, or who said yes before them.
            Failure::Approval(ApprovalFailure::SignInAgain | ApprovalFailure::NoLongerWaits(_)) => {
            }
            other => return Err(failed(other)),
        }
    }
    // So that loading the page again sends nothing again (refusal R8).
    Ok(Redirect::to(&here.link(&seen.path)).into_response())
}

#[cfg(test)]
mod tests;
