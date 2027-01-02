//! The page on which an owner reads who would come from another login server, and says yes to it (ticket 36). It is
//! made of the list that the yes is to, and of nothing else. What there is none of is not on it, so that a small
//! firm with nothing odd has little to read.

use std::fmt::Display;

use askama::Template;
use axum::extract::rejection::FormRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Extension, Form, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{
    Acting, ApprovalFailure, Failure, Mention, Move, MoveId, MoveList, MoveShown, OrganizationId,
};
use serde::Deserialize;
use time::OffsetDateTime;

use crate::approvals::{ago, failed, long, path_of, stored_or_missing};
use crate::pages::{Frame, show};
use crate::problem::{Problem, Told};
use crate::site::{Here, Part};
use crate::when::moment;
use crate::{App, Storage};

use self::words::{Around, Item, Line, Read, people, read};

mod words;

const AT: &str = "/moves";
/// From how many names on a list is closed until somebody opens it.
const FOLDED: usize = 200;
/// How many stand on one page. A longer list has pages of its own.
const ON_A_PAGE: usize = 500;

/// For its owner, and nobody else.
const OF_ANOTHER_VERSION: Told = Told {
    status: StatusCode::GONE,
    code: "move_of_another_version",
    title: "Hallkeep was updated since this page was made",
    detail: "The page now tells you more than it did then, so the old one counts no longer, also if you said yes to it. Nobody is copied by it. Ask whoever runs the move to have the list read again: you then get a new page.",
};

pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
        .route(
            "/moves/{organization}/{move}",
            get(page::<S>).post(answer::<S>),
        )
        .route("/moves/{organization}/{move}/sign-in", get(again::<S>))
        .route("/moves/{organization}/{move}/{names}", get(names::<S>))
}

#[derive(Template)]
#[template(path = "move.html")]
struct MovePage {
    frame: Frame,
    /// The address of the page itself.
    here: String,
    organization: String,
    /// The two servers, each by its host.
    old: String,
    new: String,
    list: MoveList,
    shown: Move,
    print: String,
    /// Whether they signed in lately enough to say yes, or what they are to do first.
    lately: Result<(), ApprovalFailure>,
    read: Read,
    now: OffsetDateTime,
}

impl MovePage {
    /// Whether they came by an outside login alone, which is no yes of theirs.
    fn takes_own(&self) -> bool {
        self.lately == Err(ApprovalFailure::SignInByOwnMeans)
    }

    fn title(&self) -> String {
        let count = people(self.list.people.len());
        match &self.shown.agreed {
            None => format!("Copy {count} from your old login to the new one?"),
            Some(_) => format!("{count} may be copied to the new login"),
        }
    }

    fn yes(&self) -> String {
        format!("Yes, copy {}", people(self.list.people.len()))
    }

    /// With more links than these beside it the yes would be below the edge of the screen, so they are closed.
    fn has_many_to_look_at(&self) -> bool {
        let marked = self.read.marked();
        marked.iter().map(|one| one.leads_to.len()).sum::<usize>() > 4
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
        let MoveShown {
            of: shown,
            lately,
            rules,
        } = shown.map_err(stored_or_missing::<S>)?;
        // Another version made it. It is asked for anew, since a yes to it brings nobody.
        let list = serde_json::from_str(&shown.shown).ok();
        let list: MoveList = list
            .filter(|list: &MoveList| list.page == MoveList::PAGE)
            .ok_or(&OF_ANOTHER_VERSION)?;
        let frame = Frame::of(here);
        let around = Around {
            old: host(&list.from).to_owned(),
            new: host(&frame.issuer).to_owned(),
            sends_mail: self.sends_mail,
            rules,
            now,
        };
        Ok(MovePage {
            frame,
            here: here.link(&seen.path),
            read: read(&list, &around),
            organization: seen.organization.title,
            old: around.old,
            new: around.new,
            print: URL_SAFE_NO_PAD.encode(shown.print),
            list,
            shown,
            lately,
            now,
        })
    }
}

/// An address without what stands before its host.
fn host(address: &str) -> &str {
    let host = address.split_once("://").map_or(address, |(_, host)| host);
    host.trim_end_matches('/')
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
    let mut items = page.read.items();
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
            Failure::Approval(
                ApprovalFailure::SignInAgain
                | ApprovalFailure::SignInByOwnMeans
                | ApprovalFailure::NoLongerWaits(_),
            ) => {}
            other => return Err(failed(other)),
        }
    }
    // So that loading the page again sends nothing again (refusal R8).
    Ok(Redirect::to(&here.link(&seen.path)).into_response())
}

#[cfg(test)]
mod tests;
