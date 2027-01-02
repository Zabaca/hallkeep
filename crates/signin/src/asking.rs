//! Asking for access to an app, on the page that turned somebody away and on the page of their apps (ticket
//! 25b).
//!
//! There are four reasons to be turned away by, and they are not told which it was. So nothing here depends on
//! it: the page has the same button for all four, a press does the same for all of them and leads back to the
//! same page, and that is made of what they did themselves ([`AskedFor`]). Whether an admin can say yes is found
//! out afterwards, by a job that nothing here waits for.

use axum::extract::State;
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{
    AppId, AskedFor, AskedId, AskedState, Decision, Home, Mention, Reason, Session, Try,
    decide_access, few_words, may_ask, standing, waits_for_most,
};
use serde::Deserialize;
use time::OffsetDateTime;

use crate::problem::Problem;
use crate::sign_in::Asked;
use crate::steps::Posted;
use crate::when::{When, day};
use crate::{App, Storage};

/// What the pages say of one app that somebody asked for, or can ask for.
pub struct Ask {
    /// What it was called when they asked, or is called where they are asking.
    pub title: String,
    pub state: AskedState,
    /// The day on which they asked, if they have.
    pub asked_on: Option<When>,
    /// The day of the no, and its reason in somebody's own words.
    pub no: Option<(When, Option<String>)>,
    /// The title of the organization that it was asked of by name, on the page of their apps, while it is one of
    /// theirs: two lines for one app are told apart by it.
    pub asked_at: Option<String>,
    /// Whether anybody can be asked. Nobody can where the app names an organization that is none of theirs, which
    /// is told of themselves and says nothing of that one.
    pub reaches: bool,
    /// Whether they can ask now.
    pub may: bool,
    /// Whether the page leads on to something else first.
    pub is_beside: bool,
    /// Whether it is only for the others that they wait for that they cannot.
    pub waits_for_most: bool,
    /// The form's hidden fields.
    pub fields: Vec<(&'static str, String)>,
    /// Where the app opens, once the answer is yes. None for an app that is opened at its own address.
    pub opens_at: Option<String>,
}

impl Ask {
    /// `before` is what they asked for already, among `all` of theirs.
    fn of(
        title: &str,
        before: Option<&AskedFor>,
        all: &[AskedFor],
        fields: Vec<(&'static str, String)>,
        now: OffsetDateTime,
    ) -> Self {
        let state = before.map_or(AskedState::Never, |one| one.state(now));
        let most = waits_for_most(all, now);
        let no = before.and_then(|one| one.no.as_ref());
        Self {
            title: before.map_or(title, |one| &one.title).to_owned(),
            asked_on: before.map(|one| day(&one.asked_at)),
            no: no.map(|no| (day(&no.at), no.reason.clone())),
            asked_at: None,
            reaches: true,
            may: state.is_open() && !most,
            is_beside: false,
            waits_for_most: state.is_open() && most,
            state,
            fields,
            opens_at: None,
        }
    }

    /// `reaches` is as in [`Ask::reaches`].
    pub fn that_reaches(self, reaches: bool) -> Self {
        Self {
            may: self.may && reaches,
            waits_for_most: self.waits_for_most && reaches,
            reaches,
            ..self
        }
    }

    /// Whether this is on the page of their apps, where the app is one of several.
    pub fn is_among_apps(&self) -> bool {
        self.fields.iter().any(|(name, _)| *name == "asked")
    }
}

impl<S: Storage> App<S> {
    /// For the app that turned them away. Nothing for someone who came through an outside login alone: whoever
    /// runs that login could ask in their name, and read what was answered.
    pub fn ask_for(
        session: &Session,
        all: &[AskedFor],
        app: &Mention<AppId>,
        asked: &Asked,
        now: OffsetDateTime,
    ) -> Option<Ask> {
        if !session.has_own_sign_in() {
            return None;
        }
        let before = standing(all, app.id, asked.named(), now);
        Some(Ask::of(&app.title, before, all, asked.fields(), now))
    }

    /// Nothing for someone who came through an outside login alone, as for [`App::ask_for`].
    pub async fn asked_by(&self, session: &Session) -> Result<Vec<AskedFor>, Problem> {
        if !session.has_own_sign_in() {
            return Ok(Vec::new());
        }
        let all = self.storage.asked_for(session.person).await;
        all.map_err(Problem::stored::<S>)
    }

    /// All that they asked for and have not opened. `home` has what is open to them, and where they belong.
    pub async fn own_asks(
        &self,
        session: &Session,
        home: &Home,
        now: OffsetDateTime,
    ) -> Result<Vec<Ask>, Problem> {
        let all = self.asked_by(session).await?;
        let of = |one: &AskedFor| {
            let fields = vec![("asked", one.id.to_string())];
            let ask = Ask::of(&one.title, Some(one), &all, fields, now);
            // Not while another asking for it holds them back.
            let may = ask.may && may_ask(&all, one.app, one.named, now);
            let opens = home.apps.iter().find(|app| app.id == one.app);
            let mut places = home.places.iter();
            let named = one
                .named
                .map(|named| places.find(|place| place.id == named));
            let ask = Ask {
                asked_at: named.flatten().map(|place| place.organization.clone()),
                opens_at: opens.and_then(|app| app.launch_address.clone()),
                may,
                ..ask
            };
            ask.that_reaches(named != Some(None))
        };
        Ok(all.iter().map(of).collect())
    }
}

#[derive(Deserialize)]
pub struct Why {
    #[serde(default)]
    why: String,
}

/// On the page that turned them away. It is decided again whether they are: somebody who has access by now, or
/// is asked for another proof, asks for nothing.
pub async fn ask<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, Why { why }): Posted<Why>,
) -> Result<Response, Problem> {
    app.may_try(here.attempt(Try::AccessAsked, None)).await?;
    let asked = Asked {
        then: None,
        ..asked
    };
    let back = Redirect::to(&here.link(&asked.at("/no-access"))).into_response();
    let Some(session) = here.session(&app).await? else {
        return Ok(back);
    };
    let request = app.request(&here, asked.request.as_deref()).await?;
    let Some(wanted) = request.and_then(|(_, request)| request.app) else {
        return Ok(back);
    };
    let (person, through, now) = (session.person, asked.through(), OffsetDateTime::now_utc());
    let decided = decide_access(&app.storage, person, wanted.id, through, session.id, now).await;
    let is_turned_away = match decided.map_err(Problem::stored::<S>)? {
        Decision::Refused(refused) => matches!(
            refused.reason,
            Reason::Disabled | Reason::NotAMember | Reason::Ended | Reason::NoAccess
        ),
        Decision::Granted(_) | Decision::Choose(_) => false,
    };
    if is_turned_away && session.has_own_sign_in() {
        let why = few_words(&why);
        let noted = app
            .storage
            .ask_for_access(
                person,
                wanted.id,
                &wanted.title,
                why.as_deref(),
                asked.named(),
                now,
            )
            .await;
        noted.map_err(Problem::stored::<S>)?;
    }
    Ok(back)
}

#[derive(Deserialize)]
pub struct Again {
    /// It is text here, so that one that is no id is none.
    #[serde(default)]
    asked: String,
}

/// On the page of their apps, for one that they asked for before. Whether it could be theirs is not looked at,
/// and it keeps the name by which they know it: a newer one would tell them that it is there.
pub async fn ask_again<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, _, Again { asked }): Posted<Again>,
) -> Result<Response, Problem> {
    app.may_try(here.attempt(Try::AccessAsked, None)).await?;
    let back = Redirect::to(&here.link("/apps")).into_response();
    let id: Option<AskedId> = asked.parse().ok();
    let session = here.session(&app).await?;
    let session = session.filter(Session::has_own_sign_in);
    let Some((session, id)) = session.zip(id) else {
        return Ok(back);
    };
    let (person, now) = (session.person, OffsetDateTime::now_utc());
    let all = app.storage.asked_for(person).await;
    let all = all.map_err(Problem::stored::<S>)?;
    let before = all.iter().find(|one| one.id == id);
    if let Some(before) = before.filter(|one| may_ask(&all, one.app, one.named, now)) {
        let noted =
            app.storage
                .ask_for_access(person, before.app, &before.title, None, before.named, now);
        noted.await.map_err(Problem::stored::<S>)?;
    }
    Ok(back)
}
