//! Somebody new who comes by an outside login (ticket 44, part 3, refusal R60).
//!
//! They hold the link of an invitation, or say that they are new where the login lets in everybody. **What the other
//! server says of an address is only filled in.** They show one by six digits of ours, and before that nothing says
//! whether an address is known here: each page is the same for every one. Only the link of a letter from this
//! installation has shown it already.
//!
//! As in [`super`], nothing here knows how the other server speaks.

use std::borrow::Cow;

use hallkeep_core::{
    CodeFor, Invited, InvitedThere, JoinedAs, JoinsBy, LetsIn, MayJoin, Method, NewByAccount,
    OutsideWay, PersonId, ShownCode, StaysOut,
};

use super::*;
use crate::invitations::{Typed, by_link_kept};
use crate::means::NO_MAIL;
use crate::means::code::{Address, After, Digits, and_after, wrong_digits};
use crate::pages::{CodePage, Wrong};
use crate::setup::{typed_address, typed_title};
use crate::sign_in::Onward;
use crate::steps::Posted;

static NOT_OPEN: Told = Told {
    status: StatusCode::FORBIDDEN,
    code: "outside_login_takes_nobody_new",
    title: "Nobody new gets in this way",
    detail: "This login lets in people who are here already or were invited. Ask whoever told you about it to invite you.",
};

static NOT_SHOWN: Told = Told {
    status: StatusCode::GONE,
    code: "digits_over",
    title: "These digits are over",
    detail: "They were not typed yet, are more than an hour old, or were sent for another sign-in. Nobody has joined. Go back and have another letter sent.",
};

static NOT_WITH_THIS: Told = Told {
    status: StatusCode::CONFLICT,
    code: "sign_up_not_with_this_address",
    title: "You cannot join with this address",
    detail: "Somebody belonged there with it before, or still does. If that is you, sign in, or ask an admin there to invite you. If not, they can invite you too, or use another address.",
};

static WRONG_DOMAIN: Told = Told {
    status: StatusCode::FORBIDDEN,
    code: "sign_up_wrong_domain",
    title: "You cannot join with this address",
    detail: "Only addresses of certain domains can join here. Use one that you have at work, or ask to be invited.",
};

pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
        .route("/outside/account/{id}/new", get(ask::<S>).post(asked::<S>))
        .route(
            "/outside/account/{id}/new/{code}",
            get(digits_page::<S>).post(typed::<S>),
        )
        .route(
            "/outside/account/{id}/join",
            get(join_page::<S>).post(join::<S>),
        )
        .route(
            "/outside/account/{id}/join/{code}",
            get(join_page_shown::<S>).post(join_shown::<S>),
        )
}

/// Which address they have. The one from there is filled in, and is theirs to change.
#[derive(Template)]
#[template(path = "outside_new.html")]
struct AskPage {
    frame: Frame,
    /// Where its form goes.
    at: String,
    /// Back to the page of the account.
    back: String,
    place: String,
    /// The one that an invitation was made for, which they cannot change.
    invited: Option<String>,
    address: String,
    wrong: Option<Cow<'static, str>>,
}

/// The last page: both sides, and what they are called.
#[derive(Template)]
#[template(path = "outside_join.html")]
struct JoinPage {
    frame: Frame,
    at: String,
    login: String,
    place: String,
    called: String,
    name_there: Option<String>,
    address: String,
    invited: Option<InvitedThere>,
    name: String,
    /// They belonged there before, and keep the name that they had, or get the invitation's.
    is_back: bool,
    wrong_name: Option<&'static str>,
    typed: Typed,
    /// Who is signed in here now, and is signed out with the yes.
    signed_in: Option<String>,
}

impl JoinPage {
    fn as_what(&self) -> Option<&'static str> {
        crate::sign_up::invited_as(self.invited.as_ref()?.role)
    }
}

/// Somebody signs in here with the address, or did with the account. They have shown that it is theirs.
#[derive(Template)]
#[template(path = "outside_known.html")]
struct KnownPage {
    frame: Frame,
    at: String,
    login: String,
    place: String,
    called: String,
}

/// Whether somebody whom no one invited gets in by it. They need a letter, and rules that take what they come by.
pub fn takes_new<S: Storage>(app: &App<S>, way: &OutsideWay) -> bool {
    app.sends_mail && way.login.settings.lets_in == LetsIn::Everybody
}

/// Where somebody goes who came with an account that nobody is known by and holds an invitation there.
pub async fn invited_way<S: Storage>(
    app: &App<S>,
    is: &Waiting,
) -> Result<Option<String>, Problem> {
    let Some(invited) = is.invited(app).await? else {
        return Ok(None);
    };
    let step = if invited.shows_first(app) {
        "new"
    } else {
        "join"
    };
    Ok(Some(is.here.link(&format!("{}/{step}", is.path()))))
}

/// The invitation whose link they hold, and its hash.
pub struct ByLink {
    link: [u8; 32],
    invited: Invited,
}

impl ByLink {
    /// The link was passed on by hand, and whoever has it can be asked to show the address.
    fn shows_first<S: Storage>(&self, app: &App<S>) -> bool {
        !self.invited.by_mail && app.sends_mail
    }
}

/// None where they came by no invitation, and where it is of another organization than the login.
pub async fn invited_to<S: Storage>(
    app: &App<S>,
    here: &Here,
    way: &OutsideWay,
    going: &Going,
) -> Result<Option<ByLink>, Problem> {
    let Some(there) = here.as_browser(going.browser) else {
        return Ok(None);
    };
    let kept = by_link_kept(app, &there, &going.asked).await?;
    let kept = kept.filter(|(_, invited)| invited.organization == way.organization);
    let takes = |(link, invited): ([u8; 32], Invited)| {
        let takes = invited.takes.contains(&Method::OutsideLogin);
        takes.then_some(ByLink { link, invited })
    };
    Ok(kept.and_then(takes))
}

impl Waiting {
    fn step(&self, step: &str) -> String {
        self.here.link(&format!("{}/{step}", self.path()))
    }

    async fn invited<S: Storage>(&self, app: &App<S>) -> Result<Option<ByLink>, Problem> {
        invited_to(app, &self.here, &self.way, &self.came.going).await
    }

    /// The same, or None for somebody new where the login lets in everybody.
    async fn may_be_new<S: Storage>(&self, app: &App<S>) -> Result<Option<ByLink>, Problem> {
        let invited = self.invited(app).await?;
        if invited.is_none() && !takes_new(app, &self.way) {
            return Err((&NOT_OPEN).into());
        }
        Ok(invited)
    }

    fn shown(&self, code: Uuid) -> ShownCode {
        ShownCode {
            id: code,
            browser: self.here.browser(),
        }
    }

    /// The page that says why somebody does not join. All of it is said only of what they have shown to be theirs.
    async fn stays_out<S: Storage>(
        &self,
        app: &App<S>,
        why: StaysOut,
    ) -> Result<Response, Problem> {
        let told = match why {
            StaysOut::Over => &ACCOUNT_OVER,
            StaysOut::NotShown => &NOT_SHOWN,
            StaysOut::LinkOver => return Err(crate::invitations::OVER),
            StaysOut::WasThere => &NOT_WITH_THIS,
            StaysOut::NotOpen => &NOT_OPEN,
            StaysOut::WrongDomain => &WRONG_DOMAIN,
            StaysOut::IsKnown => {
                let page = KnownPage {
                    frame: Frame::of(&self.here),
                    at: self.here.link(&self.path()),
                    login: self.way.login.settings.title.clone(),
                    place: self.way.place.clone(),
                    called: self.came.called.clone(),
                };
                return show_as(StatusCode::CONFLICT, &page);
            }
            StaysOut::HasLeft => {
                let (login, account) = (self.unknown.login, self.came.account(&self.way));
                let now = OffsetDateTime::now_utc();
                let known = app.storage.person_of_account(login, &account, now).await;
                // Nobody's where they took it off, and then their log has nothing of them.
                let reference = match known.map_err(Problem::stored::<S>)? {
                    Some((person, _)) => Some(noted(app, login, person).await?),
                    None => None,
                };
                let page = belongs_no_more(
                    &self.here,
                    &self.way.place,
                    &self.came.going,
                    without_the_account(app, &self.here, &self.way.login.settings.title),
                    reference,
                );
                return show_as(StatusCode::FORBIDDEN, &page);
            }
        };
        Err(told.into())
    }
}

/// Counted by network and not yet by an address, since the page is opened and not yet sent.
async fn ask<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<String>,
    after: Result<Query<After>, QueryRejection>,
) -> Result<Response, Problem> {
    let is = waiting(&app, here, &id).await?;
    let invited = is.may_be_new(&app).await?;
    let typed = After::address(after, &is.here);
    let from_there = is.came.address.clone().unwrap_or_default();
    let address = if typed.is_empty() { from_there } else { typed };
    show(&ask_page(&is, invited, address, None))
}

fn ask_page(
    is: &Waiting,
    invited: Option<ByLink>,
    address: String,
    wrong: Option<Cow<'static, str>>,
) -> AskPage {
    AskPage {
        frame: Frame::of(&is.here),
        at: is.step("new"),
        back: is.here.link(&is.path()),
        place: is.way.place.clone(),
        invited: invited.map(|one| one.invited.address),
        address,
        wrong,
    }
}

async fn asked<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<String>,
    Posted(here, _, typed): Posted<Address>,
) -> Result<Response, Problem> {
    let is = waiting(&app, here, &id).await?;
    let invited = is.may_be_new(&app).await?;
    if !app.sends_mail {
        return Err((&NO_MAIL).into());
    }
    let address = match &invited {
        // Whatever they sent: the link was made for this one.
        Some(one) => one.invited.address.clone(),
        None => {
            let address = typed_address(&typed.address);
            let address = address.and_then(|address| app.is_kept(address));
            match address {
                Ok(address) => address,
                Err(message) => {
                    let typed = typed.address.trim().to_owned();
                    let page = ask_page(&is, None, typed, Some(message));
                    return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
                }
            }
        }
    };
    let login = is.unknown.login.id.as_uuid();
    app.may_be_written_to(&is.here, &address, login).await?;
    let code = app.send_code_to_join(&is.here, &address, is.unknown.id);
    let code = code.await?;
    let to = is.step(&format!("new/{code}"));
    let mut response = Redirect::to(&to).into_response();
    is.here.keep(code.as_bytes(), &address, &mut response)?;
    Ok(response)
}

fn digits_page_of(is: &Waiting, code: Uuid, wrong: Option<Wrong>) -> CodePage {
    let path = is.path();
    CodePage {
        frame: Frame::of(&is.here),
        purpose: CodeFor::Join,
        to: is.here.typed_by(code.as_bytes()),
        send_to: format!("{path}/new/{code}"),
        again: and_after(&format!("{path}/new"), code),
        asked: Asked::default(),
        wrong,
    }
}

async fn digits_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part((id, code)): Part<(String, Uuid)>,
) -> Result<Response, Problem> {
    let is = waiting(&app, here, &id).await?;
    show(&digits_page_of(&is, code, None))
}

async fn typed<S: Storage>(
    State(app): State<App<S>>,
    Part((id, code)): Part<(String, Uuid)>,
    Posted(here, _, typed): Posted<Digits>,
) -> Result<Response, Problem> {
    let is = waiting(&app, here, &id).await?;
    let attempt = is.here.attempt(Try::EmailCode, Some(code.as_bytes()));
    app.may_try(attempt).await?;
    let tried = app.digits_are(&is.here, code, CodeFor::Join, &typed.code);
    let (tried, right) = tried.await?;
    let now = OffsetDateTime::now_utc();
    let first = match (&tried, right) {
        (Some(_), Some(_)) => {
            let shown = is.shown(code);
            let first = app
                .storage
                .digits_to_join_were_right(&is.unknown, shown, now);
            first.await.map_err(Problem::stored::<S>)?
        }
        _ => None,
    };
    let (Some(tried), Some(is_first)) = (tried, first) else {
        let why = SignInRefusal::EmailCodeWrong;
        let reference = app.refused(None, why).await?;
        let page = digits_page_of(&is, code, Some(wrong_digits(Some(reference))));
        return show_as(StatusCode::FORBIDDEN, &page);
    };
    app.storage.it_worked(attempt).await;
    if is_first {
        let login = is.unknown.login.id.as_uuid();
        app.letter_was_wanted(&is.here, &tried.address, login).await;
    }
    Ok(Redirect::to(&is.step(&format!("join/{code}"))).into_response())
}

/// How they join, by what they have shown until now.
async fn joins_by<S: Storage>(
    app: &App<S>,
    is: &Waiting,
    code: Option<Uuid>,
) -> Result<JoinsBy, Problem> {
    let invited = is.may_be_new(app).await?;
    let shown = code.map(|code| is.shown(code));
    Ok(match (&invited, shown) {
        (Some(one), None) if one.shows_first(app) => return Err((&NOT_SHOWN).into()),
        (Some(one), shown) => JoinsBy::Link {
            link: one.link,
            shown,
        },
        (None, Some(shown)) => JoinsBy::Digits(shown),
        (None, None) => return Err((&NOT_SHOWN).into()),
    })
}

/// The last page as it is now, or why there is none.
async fn may_join<S: Storage>(
    app: &App<S>,
    is: &Waiting,
    code: Option<Uuid>,
) -> Result<Result<(JoinsBy, JoinPage), StaysOut>, Problem> {
    let attempt = is
        .here
        .attempt(Try::EmailCode, Some(is.unknown.id.as_bytes()));
    app.may_try(attempt).await?;
    let by = joins_by(app, is, code).await?;
    let now = OffsetDateTime::now_utc();
    let account = is.came.account(&is.way);
    let may = app
        .storage
        .may_join_by_account(&is.unknown, &account, by, now);
    let (address, invited, is_back) = match may.await.map_err(Problem::stored::<S>)? {
        MayJoin::Yes {
            address,
            invited,
            is_back,
        } => (address, invited, is_back),
        MayJoin::No(why) => return Ok(Err(why)),
    };
    app.storage.it_worked(attempt).await;
    let name = invited.as_ref().and_then(|one| one.name.clone());
    let name = name.or_else(|| is.came.name_there.clone());
    let step = code.map_or("join".to_owned(), |code| format!("join/{code}"));
    let signed_in = match is.here.session(app).await? {
        Some(session) => {
            let means = app.storage.own_means(session.person).await;
            Some(means.map_err(Problem::stored::<S>)?.name)
        }
        None => None,
    };
    let page = JoinPage {
        frame: Frame::of(&is.here),
        at: is.step(&step),
        login: is.way.login.settings.title.clone(),
        place: is.way.place.clone(),
        called: is.came.called.clone(),
        name_there: is.came.name.clone(),
        address,
        invited,
        name: name.unwrap_or_default(),
        is_back,
        wrong_name: None,
        typed: Typed::default(),
        signed_in,
    };
    Ok(Ok((by, page)))
}

async fn join_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<String>,
) -> Result<Response, Problem> {
    page_to_join(&app, here, &id, None).await
}

async fn join_page_shown<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part((id, code)): Part<(String, Uuid)>,
) -> Result<Response, Problem> {
    page_to_join(&app, here, &id, Some(code)).await
}

async fn page_to_join<S: Storage>(
    app: &App<S>,
    here: Here,
    id: &str,
    code: Option<Uuid>,
) -> Result<Response, Problem> {
    let is = waiting(app, here, id).await?;
    match may_join(app, &is, code).await? {
        Ok((_, page)) => show(&page),
        Err(why) => is.stays_out(app, why).await,
    }
}

#[derive(Deserialize)]
struct Named {
    #[serde(default)]
    name: String,
    #[serde(default)]
    given_name: String,
    #[serde(default)]
    family_name: String,
}

async fn join<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<String>,
    Posted(here, _, typed): Posted<Named>,
) -> Result<Response, Problem> {
    joins(&app, here, &id, None, typed).await
}

async fn join_shown<S: Storage>(
    State(app): State<App<S>>,
    Part((id, code)): Part<(String, Uuid)>,
    Posted(here, _, typed): Posted<Named>,
) -> Result<Response, Problem> {
    joins(&app, here, &id, Some(code), typed).await
}

async fn joins<S: Storage>(
    app: &App<S>,
    here: Here,
    id: &str,
    code: Option<Uuid>,
    typed: Named,
) -> Result<Response, Problem> {
    let is = waiting(app, here, id).await?;
    let (by, page) = match may_join(app, &is, code).await? {
        Ok(may) => may,
        Err(why) => return is.stays_out(app, why).await,
    };
    let name = match page.is_back {
        true => Ok(page.name.clone()),
        false => typed_title(&typed.name),
    };
    let (parts_typed, parts) = Typed::read(&typed.given_name, &typed.family_name);
    let (Ok(name), Some(parts)) = (&name, parts) else {
        let page = JoinPage {
            name: typed.name.trim().to_owned(),
            wrong_name: name.err(),
            typed: parts_typed,
            ..page
        };
        return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
    };
    let account = is.came.account(&is.way);
    let new = NewByAccount {
        person: PersonId::new(),
        name: name.clone(),
        parts,
        account: &account,
        their_address: is.came.address.as_deref(),
        by,
    };
    let now = OffsetDateTime::now_utc();
    let done = app.storage.join_by_account(&is.unknown, &new, now);
    let is_invited = page.invited.is_some();
    let done = app
        .takes_a_place(
            &is.here,
            &page.address,
            true,
            is_invited,
            done,
            Result::is_ok,
        )
        .await?;
    let JoinedAs { person, version } = match done {
        Ok(joined) => joined,
        Err(why) => return is.stays_out(app, why).await,
    };
    let by = SignedInBy::OutsideLogin(is.unknown.login);
    let going = &is.came.going;
    let there = is.here.as_browser(going.browser);
    let there = there.as_ref().unwrap_or(&is.here);
    let by = JustShown::new(by, version);
    let cookie = match there.shown(app, person, by, None, now).await? {
        Ok(cookie) => cookie,
        // They belong there now, and the login was changed in this very moment.
        Err(_) => return over(&is.here, Fault::Over),
    };
    // An invitation is used up, so its page has nothing for them any more.
    let onward = match new.by {
        JoinsBy::Link { .. } => Onward::here(there.link("/")),
        JoinsBy::Digits(_) => app.goes_to(there, &going.asked).await?,
    };
    onward.answer_with(app, there, cookie).await
}
