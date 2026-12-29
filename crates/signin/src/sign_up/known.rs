//! Signing up as somebody who is signed in here. They have shown who they are, so no digits are asked for: they
//! say as which address, and what of their own is theirs, as when they accept an invitation.

use askama::Template;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{
    Accepted, Agreed, AsWhoTheyAre, Decision, FullySignedIn, Keeps, NameParts, NewPasskey,
    OwnAddress, PersonId, Reason, Session, SignedUp, SignsUp, SignsUpTo, TakesPeople, ToSignUp,
    Try, WhoSignsUp, decide_access,
};
use serde::Deserialize;
use uuid::Uuid;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::invitations::{Joins, Theirs, Ticked, Typed, stops_page};
use crate::means::code::code_to_show;
use crate::means::{fresh_to_change, who_is_fresh};
use crate::pages::{Frame, show, show_as};
use crate::problem::{Problem, Told};
use crate::sign_in::{Asked, Onward, Own, onward};
use crate::site::Here;
use crate::steps::{Answer, Posted, Sent, Step, go};
use crate::{App, Storage};

use super::{
    IS_KNOWN, MADE_MOST, NOT_OPEN, NOT_WITH_THIS, SentAgreed, TERMS_MOVED, THROWN_AWAY,
    WAITS_FOR_MOST, frame_for, invited_as, now, only_the_way, way_to,
};

const AT: &str = "/sign-up/as-i-am";

/// As for whoever is new, who can sign up with another address. Whoever is signed in shows that one first, and nobody
/// puts one there by themselves.
const NONE_AT_THE_DOMAINS: Told = Told {
    status: StatusCode::FORBIDDEN,
    code: "sign_up_other_address",
    title: "This address cannot sign up",
    detail: "Only addresses at certain domains can sign up to this app, and yours is at none of them. If one that is stands under how you sign in, show there that it is yours, and open the app again. Otherwise ask whoever told you about the app to invite you.",
};

const SOMEONE_ELSE: Told = Told {
    status: StatusCode::CONFLICT,
    code: "signed_in_as_someone_else",
    title: "Who is signed in here has changed",
    detail: "Nothing was done. Open the app again and look at who would sign up.",
};

const UNSEEN: Told = Told {
    status: StatusCode::CONFLICT,
    code: "own_means_unseen",
    title: "Something new gets in as you",
    detail: "It was made while this page was open. You have not signed up, and nothing was changed. Open the app again and look at what is new.",
};

/// What the address of the page can say beside the way to the app.
#[derive(Default, Deserialize)]
pub struct As {
    /// The id of the address that they sign up with.
    #[serde(default)]
    with: Option<String>,
    /// They have never signed in here, and somebody else is signed in to the browser.
    #[serde(default)]
    new: Option<String>,
}

impl As {
    pub fn of(read: Result<Query<Self>, QueryRejection>) -> Self {
        read.map(|Query(read)| read).unwrap_or_default()
    }

    pub fn is_new(&self) -> bool {
        self.new.is_some()
    }
}

#[derive(Template)]
#[template(path = "sign_up_known.html")]
struct KnownPage {
    frame: Frame,
    asked: Asked,
    takes: TakesPeople,
    /// Who would sign up.
    name: String,
    session: String,
    /// Where they sign in again, when they did so too long ago. Nothing of their own is on the page then.
    signs_in_first: Option<String>,
    /// The one that they sign up with, and its id.
    address: Option<(Uuid, String)>,
    /// That an invitation is open to them there, and as what if that is more than a member.
    invited: Option<Option<&'static str>>,
    /// Somebody there says yes before the app opens.
    waits: bool,
    typed: Typed,
    theirs: Theirs,
    /// Something of it is new since they were asked.
    is_new: bool,
    /// The terms or the privacy notice moved since the page that they pressed on.
    terms_moved: bool,
}

/// Which address they sign up with, when several count as theirs or none does.
#[derive(Template)]
#[template(path = "sign_up_with.html")]
struct WithPage {
    frame: Frame,
    takes: TakesPeople,
    /// Each, and where choosing it leads.
    choices: Vec<(String, String)>,
    /// Where they show that one is theirs.
    shows: String,
}

/// For whoever showed the address long ago, where only some domains can sign up.
#[derive(Template)]
#[template(path = "sign_up_show.html")]
struct ShowPage {
    frame: Frame,
    asked: Asked,
    takes: TakesPeople,
    id: Uuid,
    address: String,
    /// Where an address is shown to be theirs. It leads back here.
    shows: String,
}

/// For whoever has nothing to sign up for.
#[derive(Template)]
#[template(path = "sign_up_in.html")]
struct InAlreadyPage {
    frame: Frame,
    takes: TakesPeople,
    /// Where they open it.
    to: String,
}

/// Somebody who can sign up, and as what.
struct Known {
    takes: TakesPeople,
    session: Session,
    full: FullySignedIn,
    address: OwnAddress,
    asks: ToSignUp,
}

impl Known {
    fn page(self, here: &Here, asked: Asked, name: String, keeps: &Keeps) -> KnownPage {
        KnownPage {
            frame: frame_for(here, &self.takes),
            asked,
            name,
            session: self.session.id.as_uuid().to_string(),
            signs_in_first: None,
            address: Some((self.address.id, self.address.address)),
            invited: self.asks.invited.map(|one| invited_as(one.role)),
            waits: self.asks.waits,
            typed: Typed::default(),
            theirs: Theirs::of(&self.asks.joins, keeps),
            is_new: false,
            terms_moved: false,
            takes: self.takes,
        }
    }

    fn joins(&self, asked: &Asked) -> Joins {
        let mut fields = asked.fields();
        fields.push(("with", self.address.id.to_string()));
        if let Some(agreed) = Agreed::to(&self.takes.look) {
            fields.push(("terms", agreed.terms));
            fields.push(("privacy", agreed.privacy.unwrap_or_default()));
        }
        Joins {
            at: AT.to_owned(),
            to: self.takes.into_title.clone(),
            way: way_to(&self.takes),
            fields,
        }
    }
}

impl<S: Storage> App<S> {
    async fn name_of(&self, session: &Session) -> Result<String, Problem> {
        let home = self.storage.home(session).await;
        Ok(home.map_err(Problem::stored::<S>)?.name)
    }

    /// Whoever is signed in, with what they would sign up as, or the page that they get in its place.
    async fn known(
        &self,
        here: &Here,
        asked: &Asked,
        with: Option<&str>,
    ) -> Result<Result<Known, Response>, Problem> {
        let takes = self.signs_up_to(here, asked).await?;
        self.may_try(here.attempt(Try::NoAccessPage, None)).await?;
        // An outside login says who they are, and whoever runs it would read here what is theirs elsewhere.
        let session = here.session(self).await?;
        let Some(session) = session.filter(Session::has_own_sign_in) else {
            let to = here.link(&asked.by_way_of(Own::SignUp).at("/sign-in"));
            return Ok(Err(Redirect::to(&to).into_response()));
        };
        let (person, app) = (session.person, takes.app.id);
        let through = asked.named();
        let decided = decide_access(&self.storage, person, app, through, session.id, now()).await;
        let is_open = match decided.map_err(Problem::stored::<S>)? {
            Decision::Granted(_) | Decision::Choose(_) => true,
            // It is theirs, and on the way there they are asked for what is missing.
            Decision::Refused(refused) => matches!(refused.reason, Reason::ProofMissing(_)),
        };
        if is_open {
            return self.in_already(here, asked, takes).await.map(Err);
        }
        let stands = self.storage.as_who_they_are(person, app, takes.into).await;
        if stands.map_err(Problem::stored::<S>)? != AsWhoTheyAre::MaySignUp {
            return Ok(Err(no_access(here, asked)));
        }
        let full = match who_is_fresh(self, here).await? {
            Ok((_, full)) => full,
            Err(missing) => {
                let to = here.link(&asked.by_way_of(Own::SignUp).at(missing.page()?));
                let page = KnownPage {
                    frame: frame_for(here, &takes),
                    asked: asked.clone(),
                    takes,
                    name: self.name_of(&session).await?,
                    session: String::new(),
                    signs_in_first: Some(to),
                    address: None,
                    invited: None,
                    waits: false,
                    typed: Typed::default(),
                    theirs: Theirs::default(),
                    is_new: false,
                    terms_moved: false,
                };
                return show(&page).map(Err);
            }
        };
        let means = self.storage.own_means(person).await;
        let mut all = means.map_err(Problem::stored::<S>)?.addresses;
        all.retain(|one| one.is_verified);
        let named = all.iter().position(|one| match with {
            Some(id) => one.id.to_string() == id,
            None => all.len() == 1,
        });
        let Some(at) = named else {
            let to = |id| here.link(&format!("{}&with={id}", asked.at("/sign-up")));
            let page = WithPage {
                frame: frame_for(here, &takes),
                takes,
                choices: all
                    .into_iter()
                    .map(|one| (one.address, to(one.id)))
                    .collect(),
                shows: to_ways_in(here, asked),
            };
            return show(&page).map(Err);
        };
        let address = all.swap_remove(at);
        let to = SignsUpTo::Customer(takes.into);
        let asks =
            self.storage
                .asked_at_sign_up(&full, app, &to, &address.address, here.browser(), now());
        match asks.await.map_err(Problem::stored::<S>)? {
            // Not for whoever is invited: an admin has chosen that address.
            Ok(asks) if asks.invited.is_none() && self.domains.throwaway.has(&address.address) => {
                Err(Problem::from(&THROWN_AWAY))
            }
            Ok(asks) => Ok(Ok(Known {
                takes,
                session,
                full,
                address,
                asks,
            })),
            Err(SignedUp::GoesByOwner | SignedUp::Not(Accepted::MemberAlready)) => {
                Ok(Err(no_access(here, asked)))
            }
            Err(SignedUp::ShowAgain) => {
                let page = ShowPage {
                    frame: frame_for(here, &takes),
                    asked: asked.clone(),
                    takes,
                    id: address.id,
                    address: address.address,
                    shows: to_ways_in(here, asked),
                };
                show(&page).map(Err)
            }
            Err(why_not) => Err(refused(why_not)),
        }
    }

    async fn in_already(
        &self,
        here: &Here,
        asked: &Asked,
        takes: TakesPeople,
    ) -> Result<Response, Problem> {
        let request = self.request(here, asked.request.as_deref()).await?;
        let (id, request) = request.ok_or(Problem::RequestOver)?;
        let to = onward(&request.continue_at, id, None);
        show(&InAlreadyPage {
            frame: frame_for(here, &takes),
            takes,
            to: here.link(&to),
        })
    }

    /// Signs them up, and gives where they go on to. None where something of theirs has changed in this moment:
    /// they look at the page again.
    async fn signs_up_as_known(
        &self,
        here: &Here,
        asked: &Asked,
        full: &FullySignedIn,
        new: &SaysKnown<'_>,
    ) -> Result<Option<Onward>, Problem> {
        let signs_up = SignsUp {
            app: new.takes.app.id,
            to: SignsUpTo::Customer(new.takes.into),
            name: new.name.to_owned(),
            parts: new.parts.clone(),
            agreed: new.agreed.clone(),
            who: WhoSignsUp::Known {
                by: full,
                address: new.address,
                browser: here.browser(),
                keeps: new.keeps,
                passkey: new.passkey,
            },
        };
        let (address, is_invited) = (new.address, new.is_invited);
        let done = self.signs_up(here, &signs_up, address, is_invited).await?;
        match done {
            SignedUp::Joined(_) => self.goes_to(here, asked).await.map(Some),
            SignedUp::GoesByOwner
            | SignedUp::NotTheirAddress
            | SignedUp::ShowAgain
            | SignedUp::Not(
                Accepted::NeedsPasskey
                | Accepted::SignedOut
                | Accepted::Unseen
                | Accepted::MemberAlready,
            ) => Ok(None),
            why_not => Err(refused(why_not)),
        }
    }
}

struct SaysKnown<'a> {
    takes: &'a TakesPeople,
    name: &'a str,
    parts: &'a NameParts,
    address: &'a str,
    is_invited: bool,
    keeps: &'a Keeps,
    passkey: Option<&'a NewPasskey>,
    agreed: Option<Agreed>,
}

/// Where whoever is signed in has an address shown to be theirs, and comes back to signing up.
fn to_ways_in(here: &Here, asked: &Asked) -> String {
    here.link(&asked.by_way_of(Own::SignUp).at(Own::WaysIn.path()))
}

/// Where it is said who opens the app to them.
fn no_access(here: &Here, asked: &Asked) -> Response {
    Redirect::to(&here.link(&asked.at("/no-access"))).into_response()
}

/// What no other page of these can put right.
fn refused(why_not: SignedUp) -> Problem {
    Problem::from(match why_not {
        SignedUp::HasLeft | SignedUp::NotTheirAddress => &NOT_WITH_THIS,
        SignedUp::Not(_) => &IS_KNOWN,
        SignedUp::WrongDomain | SignedUp::ShowAgain => &NONE_AT_THE_DOMAINS,
        SignedUp::WaitsForMost => &WAITS_FOR_MOST,
        SignedUp::MadeMost => &MADE_MOST,
        SignedUp::NotOpen | SignedUp::GoesByOwner | SignedUp::NotShown | SignedUp::Joined(_) => {
            &NOT_OPEN
        }
    })
}

/// The page to sign up, for whoever is signed in.
pub async fn page<S: Storage>(
    app: &App<S>,
    here: &Here,
    asked: Asked,
    who: As,
) -> Result<Response, Problem> {
    let known = match app.known(here, &asked, who.with.as_deref()).await? {
        Ok(known) => known,
        Err(instead) => return Ok(instead),
    };
    let name = app.name_of(&known.session).await?;
    show(&known.page(here, asked, name, &Keeps::default()))
}

#[derive(Deserialize)]
pub struct Again {
    #[serde(default)]
    with: String,
}

/// Sends a code to an address of theirs that they showed before. They come back to the page to sign up with it.
pub async fn show_again<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, sent): Posted<Again>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&asked);
    app.signs_up_to(&here, &asked).await?;
    let full = fresh_to_change(&app, &here).await?;
    let means = app.storage.own_means(full.person()).await;
    let own = means.map_err(Problem::stored::<S>)?.addresses;
    let mut own = own.into_iter().filter(|one| one.is_verified);
    let own = own.find(|one| one.id.to_string() == sent.with);
    let own = own.ok_or(Problem::from(&NOT_WITH_THIS))?;
    let asked = asked.by_way_of(Own::SignUp);
    code_to_show(&app, &here, &full, &own.address, &asked, &[]).await
}

/// What the button sends.
#[derive(Deserialize)]
pub struct Pressed {
    #[serde(default)]
    session: String,
    #[serde(default)]
    with: String,
    #[serde(default)]
    given_name: String,
    #[serde(default)]
    family_name: String,
    #[serde(flatten)]
    agreed: SentAgreed,
    #[serde(flatten)]
    ticked: Ticked,
}

fn is_same(session: &Session, named: &str) -> Result<(), Problem> {
    match session.id.as_uuid().to_string() == named {
        true => Ok(()),
        false => Err(Problem::from(&SOMEONE_ELSE)),
    }
}

/// The button for a passkey was pressed on a page that had lost its script.
pub async fn page_again<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, sent): Posted<Pressed>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&asked);
    let known = match app.known(&here, &asked, Some(&sent.with)).await? {
        Ok(known) => known,
        Err(instead) => return Ok(instead),
    };
    is_same(&known.session, &sent.session)?;
    let frame = Frame::without_script(&here).on(way_to(&known.takes));
    let keeps = sent.ticked.keeps();
    let (typed, _) = Typed::read(&sent.given_name, &sent.family_name);
    let terms_moved = sent.agreed.read(&known.takes).is_none();
    if !terms_moved && !known.asks.joins.opens.is_empty() && !known.asks.joins.is_unseen(&keeps) {
        let (to, joins) = (known.joins(&asked), &known.asks.joins);
        return show(&stops_page(
            &app,
            frame,
            to,
            &known.session,
            joins,
            &keeps,
            typed,
        ));
    }
    let name = app.name_of(&known.session).await?;
    let page = known.page(&here, asked, name, &keeps);
    show(&KnownPage {
        frame,
        typed,
        terms_moved,
        ..page
    })
}

pub async fn join<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, sent): Posted<Pressed>,
) -> Result<Response, Problem> {
    let asked = only_the_way(&asked);
    let known = match app.known(&here, &asked, Some(&sent.with)).await? {
        Ok(known) => known,
        Err(instead) => return Ok(instead),
    };
    is_same(&known.session, &sent.session)?;
    let name = app.name_of(&known.session).await?;
    let keeps = sent.ticked.keeps();
    let (typed, parts) = Typed::read(&sent.given_name, &sent.family_name);
    let joins = &known.asks.joins;
    let is_new = joins.is_unseen(&keeps);
    let agreed = sent.agreed.read(&known.takes);
    let terms_moved = agreed.is_none();
    if is_new || terms_moved || sent.ticked.goes_back() {
        // Of what is new they have said nothing yet, so they look at all of it again.
        let nothing = Keeps::default();
        let keeps = if is_new { &nothing } else { &keeps };
        let page = KnownPage {
            typed,
            is_new,
            terms_moved,
            ..known.page(&here, asked, name, keeps)
        };
        let status = if is_new || terms_moved {
            StatusCode::CONFLICT
        } else {
            StatusCode::OK
        };
        return show_as(status, &page);
    }
    let Some(parts) = parts else {
        let page = known.page(&here, asked, name, &keeps);
        let page = KnownPage { typed, ..page };
        return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
    };
    let loses = !joins.lost(&keeps).is_empty() && !sent.ticked.is_sure();
    if joins.needs_passkey(&keeps) || loses {
        let (frame, to) = (frame_for(&here, &known.takes), known.joins(&asked));
        return show(&stops_page(
            &app,
            frame,
            to,
            &known.session,
            joins,
            &keeps,
            typed,
        ));
    }
    let new = SaysKnown {
        takes: &known.takes,
        name: &name,
        parts: &parts,
        address: &known.address.address,
        is_invited: known.asks.invited.is_some(),
        keeps: &keeps,
        passkey: None,
        agreed: agreed.flatten(),
    };
    match app
        .signs_up_as_known(&here, &asked, &known.full, &new)
        .await?
    {
        Some(to) => to.answer(&app, &here).await,
        None => Ok(Redirect::to(&here.link(&asked.at("/sign-up"))).into_response()),
    }
}

/// What the script sends, which has the way to the app among the fields.
#[derive(Deserialize)]
pub struct Fields {
    #[serde(default)]
    request: Option<String>,
    #[serde(flatten)]
    sent: Pressed,
}

pub async fn start<S: Storage>(
    State(app): State<App<S>>,
    Sent(here, Fields { request, sent }): Sent<Fields>,
) -> Result<Response, Problem> {
    let asked = Asked {
        request,
        ..Asked::default()
    };
    // Whatever is shown in its place, they load the page again for it.
    let known = app.known(&here, &asked, Some(&sent.with)).await?;
    let known = known.map_err(|_| Problem::SignInAgain)?;
    is_same(&known.session, &sent.session)?;
    let keeps = sent.ticked.keeps();
    if known.asks.joins.is_unseen(&keeps) {
        return Err(Problem::from(&UNSEEN));
    }
    let agreed = sent.agreed.read(&known.takes);
    let agreed = agreed.ok_or(Problem::from(&TERMS_MOVED))?;
    let (typed, parts) = Typed::read(&sent.given_name, &sent.family_name);
    let parts = parts.ok_or_else(|| Problem::Fields(typed.faults()))?;
    let (person, name) = (known.full.person(), app.name_of(&known.session).await?);
    let have = app.storage.passkey_ids(person, &here.site.domain).await;
    let have = have.map_err(Problem::stored::<S>)?;
    let (options, state) = here.site.passkeys.ask_new(person, &name, have)?;
    let step = Step::SignUp {
        state,
        request: asked.request,
        code: None,
        person: person.as_uuid(),
        name,
        parts,
        address: known.address.address,
        is_invited: known.asks.invited.is_some(),
        keeps,
        agreed,
    };
    app.ask(&here, &step, options).await
}

pub async fn finish<S: Storage>(
    State(app): State<App<S>>,
    Sent(here, answer): Sent<Answer<RegisterPublicKeyCredential>>,
) -> Result<Response, Problem> {
    let full = fresh_to_change(&app, &here).await?;
    let Step::SignUp {
        state,
        request,
        code: None,
        person,
        name,
        parts,
        address,
        is_invited,
        keeps,
        agreed,
    } = app.step(&here, answer.step).await?
    else {
        return Err(Problem::StepOver);
    };
    let asked = Asked {
        request,
        ..Asked::default()
    };
    let takes = app.signs_up_to(&here, &asked).await?;
    let passkeys = &here.site.passkeys;
    let title = "First passkey".to_owned();
    let passkey = app
        .new_passkeys
        .read(passkeys, &answer.credential, &state, title);
    let passkey = passkey.await?;
    // The browser can have changed hands between the two steps.
    if PersonId::from_uuid(person) != full.person() {
        return Err(Problem::from(&SOMEONE_ELSE));
    }
    let new = SaysKnown {
        takes: &takes,
        name: &name,
        parts: &parts,
        address: &address,
        is_invited,
        keeps: &keeps,
        passkey: Some(&passkey),
        agreed,
    };
    let to = app.signs_up_as_known(&here, &asked, &full, &new).await?;
    Ok(go(&to.ok_or(Problem::SignInAgain)?.to, None))
}
