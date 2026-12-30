//! Signing up to an app that takes people whom nobody invited (ticket 41, refusal R57).
//!
//! Three pages: an address, the six digits that went to it, and what they are called. Until the digits are
//! right nothing says whether the address is known here. Each page is the same for every address, and what
//! differs stands in the letter alone. Whoever signs in here already is signed in by the same digits.

mod known;
mod place;
mod with_passkey;

use std::borrow::Cow;

use askama::Template;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use hallkeep_core::{
    Agreed, AppId, Attempt, ByDomain, CameTo, CodeFor, GoesInto, InvitedThere, JustShown,
    MaySignUp, MeansVersion, NameParts, NewMeans, NewPasskey, Offered, PersonId, Role, ShownCode,
    SignInRefusal, SignedInBy, SignedUp, SignsUp, SignsUpTo, TakesPeople, Try, WantsInto,
    WhoSignsUp, mailbox,
};
use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::coming::{self, Brought};
use crate::invitations::Typed;
use crate::means::NO_MAIL;
use crate::means::code::{Address, After, Digits, and_after, wrong_digits};
use crate::pages::{AskedBy, CodePage, Frame, Way, Wrong, show, show_as};
use crate::problem::{Held, Problem, Told};
use crate::setup::{typed_address, typed_title};
use crate::sign_in::Asked;
use crate::site::{Here, Part};
use crate::steps::Posted;
use crate::{App, Storage};

pub use place::SentPlace;
use place::{CHANGED, ChoosePage, Place, called, in_address, said_of_invited};

const NOT_OPEN: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "sign_up_not_open",
    title: "You cannot sign up here by yourself",
    detail: "This app takes nobody new whom no one invited. Ask whoever told you about it to invite you. If you have been here before, open the app again and sign in.",
};

/// The same whether there is such an organization or not, and whoever they are.
const NOT_THERE: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "sign_up_not_there",
    title: "Nobody gets in there by signing up",
    detail: "The app asked for one organization, and people get into that one by an invitation alone. Invited already? Open the link in that letter. If not, ask whoever told you about it to invite you. If you have been here before, open the app again and sign in.",
};

/// For the button for a passkey, whose page stays as it was.
const TERMS_MOVED: Told = Told {
    status: StatusCode::CONFLICT,
    code: "sign_up_terms_moved",
    title: "The terms or the privacy notice moved while this page was open",
    detail: "You have not signed up. Load this page again, read them, and press the button.",
};

/// The same of an app where each makes their own.
const NOT_THERE_BUT_OWN: Told = Told {
    detail: "The app asked for one organization that is there already, and people get into that one by an invitation alone. Invited already? Open the link in that letter. If not, ask somebody there to invite you. To start with an organization of your own, open the app from its first page and sign up from there. If you have been here before, open the app again and sign in.",
    ..NOT_THERE
};

const OVER: Told = Told {
    status: StatusCode::GONE,
    code: "sign_up_over",
    title: "These digits are over",
    detail: "They were used already, are more than an hour old, or were typed in another browser. If you have signed up, just sign in. If not, open the app again and sign up once more.",
};

/// Said before anybody looks whether the address is known. Some on the list pass letters on, so nothing is said of
/// what becomes of them.
const THROWN_AWAY: Told = Told {
    status: StatusCode::UNPROCESSABLE_ENTITY,
    code: "sign_up_throwaway_address",
    title: "This address is of a kind that is given up soon",
    detail: "Your address is how you get back in, so sign up with one that you keep. No letter was sent.",
};

/// Only for whoever has shown that the address is theirs.
const NOT_WITH_THIS: Told = Told {
    status: StatusCode::CONFLICT,
    code: "sign_up_not_with_this_address",
    title: "You cannot sign up with this address",
    detail: "Somebody belonged there with it before, or still does. If that is you, sign in, or ask an admin there to invite you. If not, they can invite you too, or use another address.",
};

const IS_KNOWN: Told = Told {
    status: StatusCode::CONFLICT,
    code: "signs_in_already",
    title: "Somebody signs in with this address already",
    detail: "Nothing was changed. If that is you, open the app again and sign in.",
};

/// Only for whoever has just shown that they read the mail there. Which domains those are is not said.
const WRONG_DOMAIN: Told = Told {
    status: StatusCode::FORBIDDEN,
    code: "sign_up_wrong_domain",
    title: "This address cannot sign up",
    detail: "Only addresses at certain domains can sign up to this app, and yours is at none of them. If you have one that is, open the app again and sign up with it. Or ask whoever told you about the app to invite you.",
};

const WAITS_FOR_MOST: Told = Told {
    status: StatusCode::CONFLICT,
    code: "sign_up_waits_for_most",
    title: "You wait for ten answers already",
    detail: "Somebody has to say yes before this app opens to you, and nobody can wait for more than ten answers. You have not signed up. Open the app again when one has come, or when its 30 days are over.",
};

/// Who makes organizations of their own by signing up.
const MADE_MOST: Told = Told {
    status: StatusCode::CONFLICT,
    code: "sign_up_made_most",
    title: "You have made ten organizations already",
    detail: "Nobody makes more than ten for one app. You have not signed up. Use one of those that you have, or have the one that you no longer need ended. That one still counts for 30 days after its end.",
};

/// Where the domain of their address takes somebody, of the customers that let them in by it (42g).
enum ByTheirDomain<'a> {
    /// To none: they go where the app takes people in.
    Stays,
    Joins(&'a ByDomain),
    /// To one of several, which they say first.
    Chooses,
}

/// `into` is where the app takes people in.
fn by_their_domain<'a>(
    all: &'a [ByDomain],
    wants: WantsInto,
    into: &GoesInto,
) -> ByTheirDomain<'a> {
    if let WantsInto::Invited(id) = wants {
        // A button of a page that showed where the app takes people in sends that one.
        if into.there().is_some_and(|(for_all, _)| for_all == id) {
            return ByTheirDomain::Stays;
        }
        if let Some(one) = all.iter().find(|one| one.organization == id) {
            return ByTheirDomain::Joins(one);
        }
    }
    match all {
        [] => ByTheirDomain::Stays,
        // Where each makes their own, nothing is chosen for them.
        [one] if *into != GoesInto::TheirOwn => ByTheirDomain::Joins(one),
        _ => ByTheirDomain::Chooses,
    }
}

fn joins_by_domain(one: &ByDomain) -> GoesInto {
    GoesInto::ByDomain {
        id: one.organization,
        title: one.title.clone(),
    }
}

/// The page on which they say which, before the last one.
enum Choosing {
    /// Where each makes their own: one that others have made, or their own.
    OneOrOwn(Box<ChoosePage>),
    /// Where the app takes people into one for all: which of those of their domain.
    Which(Box<WhichPage>),
}

impl Choosing {
    fn answer(&self) -> Result<Response, Problem> {
        match self {
            Self::OneOrOwn(page) => page.answer(),
            Self::Which(page) => show(page.as_ref()),
        }
    }
}

/// For whoever can join one of several by their domain.
#[derive(Template)]
#[template(path = "sign_up_which.html")]
struct WhichPage {
    frame: Frame,
    /// What each is called, and where choosing it leads.
    choices: Vec<(String, String)>,
}

/// `to` gives where a choice leads.
fn which_page(
    here: &Here,
    takes: &TakesPeople,
    all: &[ByDomain],
    to: impl Fn(WantsInto) -> String,
) -> WhichPage {
    let choices = all
        .iter()
        .map(|one| (one.title.clone(), to(WantsInto::Invited(one.organization))));
    WhichPage {
        frame: frame_for(here, takes),
        choices: choices.collect(),
    }
}

pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
        .route("/sign-up", get(ask::<S>).post(asked::<S>))
        .route("/sign-up/as-i-am", post(known::page_again::<S>))
        .route("/sign-up/as-i-am/join", post(known::join::<S>))
        .route("/sign-up/as-i-am/show", post(known::show_again::<S>))
        .route("/sign-up/as-i-am/start", post(known::start::<S>))
        .route("/sign-up/as-i-am/finish", post(known::finish::<S>))
        .route("/sign-up/{code}", get(digits_page::<S>).post(typed::<S>))
        .route("/sign-up/{code}/name", get(name_page::<S>).post(join::<S>))
        .route("/sign-up/{code}/name/start", post(with_passkey::start::<S>))
        .route(
            "/sign-up/{code}/name/finish",
            post(with_passkey::finish::<S>),
        )
}

#[derive(Template)]
#[template(path = "sign_up.html")]
struct SignUpPage {
    frame: Frame,
    asked: Asked,
    takes: TakesPeople,
    brought: Option<Brought>,
    address: String,
    wrong: Option<Cow<'static, str>>,
}

#[derive(Template)]
#[template(path = "sign_up_name.html")]
struct NamePage {
    frame: Frame,
    asked: Asked,
    send_to: String,
    /// The one that they have shown.
    address: String,
    takes: TakesPeople,
    invited: Option<InvitedThere>,
    /// Somebody there says yes before the app opens.
    waits: bool,
    brought: Option<Brought>,
    /// The terms or the privacy notice moved since the page that they pressed on.
    terms_moved: bool,
    comes_into: Place,
    name: String,
    wrong_name: Option<&'static str>,
    typed: Typed,
}

impl NamePage {
    fn called(&self) -> &str {
        called(&self.takes.into)
    }

    /// The same page again, with what they have typed.
    fn after(self, asked: Asked, typed: &Named, parts: Typed) -> Self {
        Self {
            asked,
            comes_into: self.comes_into.after(&typed.place, &self.takes.into),
            name: typed.name.trim().to_owned(),
            typed: parts,
            ..self
        }
    }

    fn as_what(&self) -> Option<&'static str> {
        invited_as(self.invited.as_ref()?.role)
    }

    /// Of an invitation to a customer that others have made.
    fn says_who(&self) -> Option<String> {
        let there = self.invited.as_ref().filter(|_| self.comes_into.is_invited);
        there.map(|there| said_of_invited(there, &self.takes.app.title))
    }
}

/// What somebody is there with this role, where that is more than belonging to it.
pub fn invited_as(role: Role) -> Option<&'static str> {
    match role {
        Role::Member => None,
        Role::Auditor => Some("an auditor"),
        Role::Helper => Some("a helper"),
        Role::Admin => Some("an admin"),
        Role::Owner => Some("its owner"),
    }
}

/// What they are on the way to, with the organization that the app named, and nothing else that can stand in an
/// address.
pub fn only_the_way(asked: &Asked) -> Asked {
    let named = asked.named().is_some();
    Asked {
        request: asked.request.clone(),
        through: asked.through.clone().filter(|_| named),
        only: asked.only.clone().filter(|_| named),
        account: asked.account,
        ..Asked::default()
    }
}

impl<S: Storage> App<S> {
    /// The app that they are on the way to, when it takes them.
    async fn signs_up_to(&self, here: &Here, asked: &Asked) -> Result<TakesPeople, Problem> {
        if !self.sends_mail {
            return Err(Problem::from(&NO_MAIL));
        }
        let request = self.request(here, asked.request.as_deref()).await?;
        let (_, request) = request.ok_or(Problem::RequestOver)?;
        let app = request.app.ok_or(Problem::from(&NOT_OPEN))?;
        let takes = self.storage.takes_people(app.id).await;
        let takes = takes.map_err(Problem::stored::<S>)?;
        let takes = takes.ok_or(Problem::from(&NOT_OPEN))?;
        // Before anybody signs up: the app's own request would turn them away after it.
        match (asked.lets_in_through(&takes.into), &takes.into) {
            (true, _) => self.looking(takes).await,
            (false, GoesInto::TheirOwn) => Err(Problem::from(&NOT_THERE_BUT_OWN)),
            (false, _) => Err(Problem::from(&NOT_THERE)),
        }
    }

    /// With how the app looks.
    async fn looking(&self, mut takes: TakesPeople) -> Result<TakesPeople, Problem> {
        let of = self.storage.of_app(takes.app.id).await;
        takes.look = of.map_err(Problem::stored::<S>)?.unwrap_or_default().look;
        Ok(takes)
    }

    /// What a letter to somebody who signs up counts under, for whoever types its digits gives most of it back.
    fn letter_of<'a>(here: &Here, mailbox: &'a str, app: &'a Uuid) -> [Attempt<'a>; 6] {
        let app = Some(app.as_bytes().as_slice());
        [
            here.attempt_of_nobody(Try::SignUpLetter, Some(mailbox.as_bytes())),
            here.attempt_of_nobody(Try::SignUpOfApp, app),
            here.attempt_of_nobody(Try::SignUpShare, app),
            here.attempt_of_nobody(Try::SignUpSite, app),
            here.attempt_of_nobody(Try::SignUpOfAll, app),
            here.attempt_of_nobody(Try::SignUpSiteOfAll, None),
        ]
    }

    /// Whether an organization can have the domain of this address to itself.
    fn has_to_itself(&self, address: &str) -> bool {
        hallkeep_core::domain_of(address)
            .is_some_and(|domain| !self.domains.is_for_anybody(domain.as_str()))
    }

    /// Whether those of the domain of their address are offered to them. Where the app named the organization that
    /// they go through, it is that one. And a list of the domains that anybody can have an address at can have grown
    /// since one was proven.
    fn offers_by_domain(&self, asked: &Asked, address: &str) -> bool {
        asked.named().is_none() && self.has_to_itself(address)
    }

    /// Refuses an address that is thrown away.
    pub fn is_kept(&self, address: String) -> Result<String, Cow<'static, str>> {
        match self.domains.throwaway.has(&address) {
            true => Err(format!("{}. {}", THROWN_AWAY.title, THROWN_AWAY.detail).into()),
            false => Ok(address),
        }
    }

    /// The letter came to somebody who wanted it, which is told once.
    pub async fn letter_was_wanted(&self, here: &Here, address: &str, app: Uuid) {
        let mailbox = mailbox(address);
        for attempt in Self::letter_of(here, &mailbox, &app) {
            self.storage.it_worked(attempt).await;
        }
    }

    /// Counted before the address is looked at, and for every address alike. As all of them or none: whoever is told
    /// that no letter goes out has used up none of theirs. Not by session: whoever signs up has
    /// none, and one that is there makes no difference.
    pub async fn may_be_written_to(
        &self,
        here: &Here,
        address: &str,
        app: Uuid,
    ) -> Result<(), Problem> {
        let mailbox = mailbox(address);
        let mut attempts = vec![here.attempt_of_nobody(Try::SignUpFrom, None)];
        if let Some(domain) = self.domains.shared.counted(address) {
            attempts.push(here.attempt_of_nobody(Try::SignUpDomain, Some(domain.as_bytes())));
        }
        attempts.extend(Self::letter_of(here, &mailbox, &app));
        self.may_all(&attempts).await
    }

    async fn may_all(&self, attempts: &[Attempt<'_>]) -> Result<(), Problem> {
        let may = self.storage.may_try_all(attempts, now()).await;
        may.map_err(Problem::stored::<S>)?.map_err(|(at, wait)| {
            let by = match attempts.get(at).map(|one| one.what) {
                Some(Try::SignUpLetter) => Held::Address,
                Some(Try::SignUpOfApp | Try::SignUpOfAll) => Held::App,
                Some(Try::SignUpOfDomain) => Held::Domain,
                Some(Try::SignUpOfMailbox) => Held::Mailbox,
                _ => Held::Network,
            };
            Problem::SignUpHeld { by, wait }
        })
    }

    /// The last button, which is counted by network before the line in which all wait who sign up there. Nothing
    /// gives that back: whoever has one code that is good could otherwise fill that line with it, and everybody else
    /// would be told to try again. Their domain is counted when they are signed up, and the mailbox of whoever is new,
    /// unless they are invited.
    async fn signs_up(
        &self,
        here: &Here,
        signs_up: &SignsUp<'_>,
        address: &str,
        is_invited: bool,
    ) -> Result<SignedUp, Problem> {
        let is_new = matches!(signs_up.who, WhoSignsUp::New { .. });
        let done = self.storage.sign_up(signs_up, now());
        let is_in = |done: &SignedUp| matches!(done, SignedUp::Joined(_));
        self.takes_a_place(here, address, is_new, is_invited, done, is_in)
            .await
    }

    /// The same for whatever makes them belong there, which `done` does and `is_in` says of.
    pub async fn takes_a_place<T>(
        &self,
        here: &Here,
        address: &str,
        is_new: bool,
        is_invited: bool,
        done: impl Future<Output = Result<T, S::Error>>,
        is_in: impl Fn(&T) -> bool,
    ) -> Result<T, Problem> {
        self.may_try(here.attempt_of_nobody(Try::SignUp, None))
            .await?;
        let (domain, mailbox) = (self.domains.shared.counted(address), mailbox(address));
        let mailbox = is_new.then_some(mailbox.as_str());
        let of_them = [
            (Try::SignUpOfDomain, domain),
            (Try::SignUpOfMailbox, mailbox),
        ];
        let of_them = of_them.into_iter().filter(|_| !is_invited);
        let of_them: Vec<_> = of_them
            .filter_map(|(what, of)| Some(here.attempt_of_nobody(what, Some(of?.as_bytes()))))
            .collect();
        self.may_all(&of_them).await?;
        let done = done.await;
        if !done.as_ref().is_ok_and(is_in) {
            for one in of_them {
                self.storage.it_worked(one).await;
            }
        }
        done.map_err(Problem::stored::<S>)
    }

    /// What the digits that they have typed are good for by now: the last page, or the one on which they choose first.
    async fn may_go_on(
        &self,
        here: &Here,
        id: Uuid,
        asked: &Asked,
        wants: WantsInto,
    ) -> Result<Result<NamePage, Choosing>, Problem> {
        self.counts_digits(here, id).await?;
        self.goes_on(here, id, asked, wants).await
    }

    /// Before anything is looked up for whoever comes with an id of digits: anybody can write one.
    async fn counts_digits(&self, here: &Here, id: Uuid) -> Result<(), Problem> {
        self.may_try(here.attempt(Try::EmailCode, Some(id.as_bytes())))
            .await
    }

    /// The same once that was counted, which is given back where the digits are good.
    async fn goes_on(
        &self,
        here: &Here,
        id: Uuid,
        asked: &Asked,
        wants: WantsInto,
    ) -> Result<Result<NamePage, Choosing>, Problem> {
        let attempt = here.attempt(Try::EmailCode, Some(id.as_bytes()));
        let may = self.storage.may_sign_up(shown(here, id), wants, now());
        let may = may.await;
        let send_to = format!("/sign-up/{id}/name");
        let to = |wants| here.link(&format!("{}{}", asked.at(&send_to), in_address(wants)));
        let may = may.map_err(Problem::stored::<S>)?;
        let (address, takes, invited, mut waits, by_domain) = match may {
            MaySignUp::Yes {
                address,
                takes,
                invited,
                waits,
                by_domain,
            } => (address, *takes, invited, waits, by_domain),
            MaySignUp::Choose {
                address,
                takes,
                offered,
                by_domain,
            } => {
                self.storage.it_worked(attempt).await;
                let takes = self.looking(*takes).await?;
                let by_domain = match self.offers_by_domain(asked, &address) {
                    true => by_domain,
                    false => Vec::new(),
                };
                let page = ChoosePage::of(frame_for(here, &takes), takes, offered, by_domain, to);
                return Ok(Err(Choosing::OneOrOwn(Box::new(page.after(wants)))));
            }
            MaySignUp::WrongDomain => return Err(Problem::from(&WRONG_DOMAIN)),
            MaySignUp::NotOpen => return Err(Problem::from(&NOT_OPEN)),
            MaySignUp::NotWithThis => return Err(Problem::from(&NOT_WITH_THIS)),
            MaySignUp::Over => return Err(Problem::from(&OVER)),
        };
        self.storage.it_worked(attempt).await;
        let mut takes = self.looking(takes).await?;
        let makes_own = takes.into == GoesInto::TheirOwn;
        if self.offers_by_domain(asked, &address) {
            match by_their_domain(&by_domain, wants, &takes.into) {
                ByTheirDomain::Stays => {}
                ByTheirDomain::Joins(one) => {
                    takes.into = joins_by_domain(one);
                    waits = false;
                }
                ByTheirDomain::Chooses if makes_own => {
                    let none = Offered::default();
                    let page = ChoosePage::of(frame_for(here, &takes), takes, none, by_domain, to);
                    return Ok(Err(Choosing::OneOrOwn(Box::new(page.after(wants)))));
                }
                ByTheirDomain::Chooses => {
                    let page = which_page(here, &takes, &by_domain, to);
                    return Ok(Err(Choosing::Which(Box::new(page))));
                }
            }
        }
        let name = invited.as_ref().and_then(|one| one.name.clone());
        let mut comes_into = Place::of(&takes.into);
        let chose = comes_into.is_invited || (makes_own && comes_into.by_domain);
        comes_into.chooses = chose.then(|| to(WantsInto::Unsaid));
        Ok(Ok(NamePage {
            frame: frame_for(here, &takes),
            asked: Asked::default(),
            send_to,
            address,
            comes_into,
            takes,
            name: name.unwrap_or_default(),
            invited,
            waits,
            brought: None,
            terms_moved: false,
            wrong_name: None,
            typed: Typed::default(),
        }))
    }
}

/// What somebody new says of themselves.
struct SaysNew {
    person: PersonId,
    to: SignsUpTo,
    name: String,
    parts: NameParts,
    passkey: Option<NewPasskey>,
    agreed: Option<Agreed>,
}

impl<S: Storage> App<S> {
    async fn signs_up_as_new(
        &self,
        here: &Here,
        id: Uuid,
        page: &NamePage,
        brought: Option<&Brought>,
        new: SaysNew,
    ) -> Result<(), Problem> {
        let signs_up = SignsUp {
            app: page.takes.app.id,
            to: new.to,
            name: new.name,
            parts: new.parts,
            agreed: new.agreed,
            who: WhoSignsUp::New {
                person: new.person,
                means: new.passkey.map(NewMeans::Passkey),
                shown: shown(here, id),
                account: brought.map(Brought::brings),
            },
        };
        let (address, is_invited) = (&page.address, page.invited.is_some());
        let is_elsewhere = matches!(
            page.takes.into,
            GoesInto::Invited { .. } | GoesInto::ByDomain { .. }
        );
        let done = self.signs_up(here, &signs_up, address, is_invited).await?;
        Err(Problem::from(match done {
            SignedUp::Joined(_) => return Ok(()),
            SignedUp::NotShown => &OVER,
            SignedUp::HasLeft | SignedUp::NotTheirAddress | SignedUp::GoesByOwner => &NOT_WITH_THIS,
            SignedUp::Not(_) => &IS_KNOWN,
            // The invitation is over, or the domain counts no more, since they read of it.
            SignedUp::NotOpen if is_elsewhere => &CHANGED,
            SignedUp::NotOpen => &NOT_OPEN,
            // Whoever is new has just shown it, and waits for nothing.
            SignedUp::WrongDomain | SignedUp::ShowAgain => &WRONG_DOMAIN,
            SignedUp::WaitsForMost => &WAITS_FOR_MOST,
            SignedUp::MadeMost => &MADE_MOST,
            SignedUp::AccountOver => &coming::ACCOUNT_OVER,
            SignedUp::AccountTaken => &coming::SOMEBODY_ELSES_AT_APP,
        }))
    }
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn shown(here: &Here, id: Uuid) -> ShownCode {
    ShownCode {
        id,
        browser: here.browser(),
    }
}

async fn ask<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
    after: Result<Query<After>, QueryRejection>,
    who: Result<Query<known::As>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&Asked::of(asked));
    let who = known::As::of(who);
    // Whoever brings an account has said on its page that they are new.
    if !who.is_new() && asked.account.is_none() && here.session(&app).await?.is_some() {
        return known::page(&app, &here, asked, who).await;
    }
    let takes = app.signs_up_to(&here, &asked).await?;
    let brought = Brought::of(&app, &here, &asked).await?;
    let typed = After::address(after, &here);
    let from_there = brought.as_ref().map(Brought::address);
    show(&SignUpPage {
        frame: frame_for(&here, &takes),
        asked,
        takes,
        address: match typed.is_empty() {
            true => from_there.unwrap_or_default(),
            false => typed,
        },
        brought,
        wrong: None,
    })
}

async fn asked<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, typed): Posted<Address>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&asked);
    let takes = app.signs_up_to(&here, &asked).await?;
    let address = typed_address(&typed.address);
    let address = address.and_then(|address| app.is_kept(address));
    let address = match address {
        Ok(address) => address,
        Err(message) => {
            let page = SignUpPage {
                frame: frame_for(&here, &takes),
                brought: Brought::of(&app, &here, &asked).await?,
                asked,
                takes,
                address: typed.address.trim().to_owned(),
                wrong: Some(message),
            };
            return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
        }
    };
    app.may_be_written_to(&here, &address, takes.app.id.as_uuid())
        .await?;
    let to = CodeFor::SignUp;
    let id = app.send_code(&here, &address, to, None, Some(takes.app.id), &[]);
    let id = id.await?;
    let to = asked.at(&format!("/sign-up/{id}"));
    let mut response = Redirect::to(&here.link(&to)).into_response();
    // For whoever asks for another from the next page.
    here.keep(id.as_bytes(), &address, &mut response)?;
    Ok(response)
}

/// Its last line says what they sign up to, and whose it is.
fn frame_for(here: &Here, takes: &TakesPeople) -> Frame {
    Frame::of(here).on(way_to(takes))
}

fn way_to(takes: &TakesPeople) -> Way {
    Way {
        by: Some(AskedBy {
            app: takes.app.title.clone(),
            owner: takes.owner_title.clone(),
        }),
        look: takes.look.clone(),
        owner: takes.owner_title.clone(),
    }
}

/// Where the terms and the privacy notice stood on the page that sends this: what its hidden fields hold.
#[derive(Default, Deserialize)]
struct SentAgreed {
    #[serde(default)]
    terms: String,
    #[serde(default)]
    privacy: String,
}

impl SentAgreed {
    /// What the page asks to agree to as it stands now, which is what whoever sends this has read. None where it
    /// has moved since: they look again.
    fn read(&self, takes: &TakesPeople) -> Option<Option<Agreed>> {
        let now = Agreed::to(&takes.look);
        let (terms, privacy) = match &now {
            Some(now) => (now.terms.as_str(), now.privacy.as_deref().unwrap_or("")),
            None => ("", ""),
        };
        (self.terms == terms && self.privacy == privacy).then_some(now)
    }
}

fn digits_page_of(here: &Here, way: Way, asked: Asked, id: Uuid, wrong: Option<Wrong>) -> CodePage {
    CodePage {
        frame: Frame::of(here).on(way),
        purpose: CodeFor::SignUp,
        to: here.typed_by(id.as_bytes()),
        send_to: format!("/sign-up/{id}"),
        again: and_after(&asked.at("/sign-up"), id),
        asked,
        wrong,
    }
}

/// The same for whoever opens it: that digits were asked for says nothing of anyone.
async fn digits_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<Uuid>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&Asked::of(asked));
    let way = app.on_the_way(&here, &asked).await?;
    show(&digits_page_of(&here, way, asked, id, None))
}

async fn typed<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Posted(here, asked, typed): Posted<Digits>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&asked);
    let attempt = here.attempt(Try::EmailCode, Some(id.as_bytes()));
    app.may_try(attempt).await?;
    let tried = app.digits_are(&here, id, CodeFor::SignUp, &typed.code);
    let (tried, right) = tried.await?;
    let came = match (&tried, right) {
        (Some(_), Some(_)) => {
            let came = app
                .storage
                .code_to_sign_up_was_right(shown(&here, id), now());
            came.await.map_err(Problem::stored::<S>)?
        }
        _ => None,
    };
    let (Some(tried), Some(came)) = (&tried, came) else {
        // Looked up in any case, as for a code to sign in with: whoever is known finds it in their log.
        let whose = match &tried {
            Some(tried) => {
                let whose = app.storage.person_at(&tried.address).await;
                whose.map_err(Problem::stored::<S>)?
            }
            None => None,
        };
        let whose = whose.map(|(person, _)| person);
        let reference = app.refused(whose, SignInRefusal::EmailCodeWrong).await?;
        let wrong = Some(wrong_digits(Some(reference)));
        let way = app.on_the_way(&here, &asked).await?;
        let page = digits_page_of(&here, way, asked, id, wrong);
        return show_as(StatusCode::FORBIDDEN, &page);
    };
    app.storage.it_worked(attempt).await;
    // What the network has used stays used.
    if came != (CameTo::SignUp { is_first: false })
        && let Some(app_id) = tried.app.map(AppId::as_uuid)
    {
        app.letter_was_wanted(&here, &tried.address, app_id).await;
    }
    match came {
        CameTo::SignIn(person, version) => {
            let by = JustShown::new(SignedInBy::EmailCode, version);
            // They are not new after all, and are asked whether the account is theirs before they go on.
            let asked = match asked.account {
                Some(account) => {
                    let to = coming::account_at(account);
                    let back = app.comes_back(&here, &to, "{}".to_owned()).await?;
                    Asked {
                        request: Some(back.to_string()),
                        ..Asked::default()
                    }
                }
                None => asked,
            };
            app.first_shown(&here, person, by, &asked).await
        }
        CameTo::SignUp { .. } => {
            let to = here.link(&asked.at(&format!("/sign-up/{id}/name")));
            Ok(Redirect::to(&to).into_response())
        }
    }
}

async fn name_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<Uuid>,
    asked: Result<Query<Asked>, QueryRejection>,
    who: Result<Query<known::As>, QueryRejection>,
) -> Result<Response, Problem> {
    let mut asked = only_the_way(&Asked::of(asked));
    let wants = known::As::of(who).wants();
    let page = match app.may_go_on(&here, id, &asked, wants).await? {
        Ok(page) => page,
        Err(choose) => return choose.answer(),
    };
    let mut brought = Brought::of(&app, &here, &asked).await?;
    if let Some(one) = &brought
        && !one.is_taken(&app, &page.takes.into).await?
    {
        // Where they have chosen to go does not take it, so it does not go along.
        (asked.account, brought) = (None, None);
    }
    let from_there = brought.as_ref().and_then(|one| one.name.clone());
    show(&NamePage {
        asked,
        name: match page.name.is_empty() {
            true => from_there.unwrap_or_default(),
            false => page.name,
        },
        brought,
        ..page
    })
}

#[derive(Deserialize)]
struct Named {
    /// Sent by the button for a passkey when the page had lost its script.
    #[serde(default)]
    passkey: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    given_name: String,
    #[serde(default)]
    family_name: String,
    #[serde(flatten)]
    agreed: SentAgreed,
    #[serde(flatten)]
    place: SentPlace,
}

async fn join<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Posted(here, asked, typed): Posted<Named>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&asked);
    let wants = typed.place.wants();
    let page = match app.may_go_on(&here, id, &asked, wants).await? {
        Ok(page) => NamePage {
            brought: Brought::of(&app, &here, &asked).await?,
            ..page
        },
        Err(choose) => return choose.answer(),
    };
    let name = typed_title(&typed.name);
    let (parts_typed, parts) = Typed::read(&typed.given_name, &typed.family_name);
    // However the page is shown again, it says so where the terms have moved since.
    let agreed = typed.agreed.read(&page.takes);
    let page = NamePage {
        terms_moved: agreed.is_none(),
        ..page
    };
    if !typed.place.saw(&page.takes.into) {
        let page = page.after(asked, &typed, parts_typed);
        return show_as(StatusCode::CONFLICT, &page);
    }
    let to = typed.place.goes_to(&page.takes.into);
    let (Ok(name), Some(parts), Ok(to)) = (&name, parts, to.clone()) else {
        let mut page = page.after(asked, &typed, parts_typed);
        page.wrong_name = name.err();
        page.comes_into.wrong_title = to.err();
        return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
    };
    if typed.passkey.is_some() {
        return show(&NamePage {
            frame: Frame::without_script(&here).on(way_to(&page.takes)),
            ..page.after(asked, &typed, parts_typed)
        });
    }
    let Some(agreed) = agreed else {
        let page = page.after(asked, &typed, parts_typed);
        return show_as(StatusCode::CONFLICT, &page);
    };
    let person = PersonId::new();
    let new = SaysNew {
        person,
        to,
        name: name.clone(),
        parts,
        passkey: None,
        agreed,
    };
    app.signs_up_as_new(&here, id, &page, page.brought.as_ref(), new)
        .await?;
    // Nobody new has lost anything.
    let by = JustShown::new(SignedInBy::EmailCode, MeansVersion::default());
    app.first_shown(&here, person, by, &asked).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_but_the_way_to_the_app_goes_along() {
        let asked = Asked {
            request: Some("0190a5c0-0000-7000-8000-000000000000".to_owned()),
            through: Some("0190a5c0-0000-7000-8000-000000000001".to_owned()),
            only: Some("1".to_owned()),
            then: Some("ways-in".to_owned()),
            again: Some("1".to_owned()),
            signed_out: Some(String::new()),
            account: Some(Uuid::nil()),
        };
        let only = only_the_way(&asked);
        assert_eq!(
            only.at("/sign-up"),
            "/sign-up?request=0190a5c0-0000-7000-8000-000000000000\
            &through=0190a5c0-0000-7000-8000-000000000001&only=1\
            &account=00000000-0000-0000-0000-000000000000"
        );
        // One that they chose is not one that the app named.
        let chosen = only_the_way(&Asked {
            only: None,
            account: None,
            ..asked
        });
        assert_eq!(
            chosen.at("/sign-up"),
            "/sign-up?request=0190a5c0-0000-7000-8000-000000000000"
        );
        assert!(only.signed_out.is_none());
    }
}
