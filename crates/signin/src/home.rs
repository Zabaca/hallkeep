//! What someone who is signed in sees: their apps, why one does not open and what would open it, and
//! another passkey.

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{
    AppId, AsWhoTheyAre, AskedState, Decision, Home, HomePlace, JustShown, Mention, Method,
    Missing, Next, OrganizationId, OwnMeans, PendingRequest, PersonId, Proven, Reason, Refused,
    Role, RulesRow, Session, SetUp, Show, SignedInBy, Takes, TakesPeople, Try, decide_access,
    decide_inside_each, recovered_lately,
};
use hallkeep_keys::reference_of;
use serde::Deserialize;
use time::OffsetDateTime;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::asking::Ask;
use crate::means::{Said, fresh, fresh_to_change, next_shown, page_for};
use crate::pages::{AppsPage, Frame, NoAccess, NoAccessPage, PasskeyPage, ToThem, YesPage, show};
use crate::problem::{Problem, WrongField};
use crate::setup::typed_title;
use crate::sign_in::{Asked, Onward, Own, onward};
use crate::site::{Here, secret_value};
use crate::steps::{Answer, Posted, Sent, Step, go};
use crate::when::day;
use crate::{App, Storage};

/// The console for whoever does something in it, and everyone else's own apps.
pub async fn front<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
) -> Result<Response, Problem> {
    let to = match here.session(&app).await? {
        Some(session) => {
            let home = app.storage.home(&session).await;
            if looks_after_something(&home.map_err(Problem::stored::<S>)?) {
                app.before_the_console(&session)
                    .await?
                    .unwrap_or("/console")
            } else {
                "/apps"
            }
        }
        None => "/sign-in",
    };
    Ok(Redirect::to(&here.link(to)).into_response())
}

pub fn looks_after_something(home: &Home) -> bool {
    home.places.iter().any(|place| place.role != Role::Member)
}

/// What helps somebody on the page to sign in who is signed in already.
pub struct Offered {
    /// Which ways besides a passkey are enough where they are going.
    pub ways: Takes,
    /// What is asked for there, when the password that they have is not enough. Of whoever has neither a
    /// password nor a passkey, when a code by mail is not.
    pub instead: Option<Next>,
    pub has_passkey: bool,
    pub has_password: bool,
    /// Whether a passkey that they have yet to make would open it as well.
    pub or_new_passkey: bool,
}

/// Where someone shows or sets up what gets them further.
pub fn page_of(next: Next) -> &'static str {
    match next {
        Next::Show(show) => page_for(show),
        Next::SetUp(what) => Own::from(what).path(),
    }
}

impl<S: Storage> App<S> {
    /// What would open an organization that refused them for want of a proof. Nothing for someone who
    /// came through an outside login alone: it would tell whoever runs that login what they have.
    fn next(
        &self,
        session: &Session,
        means: &OwnMeans,
        organization: OrganizationId,
        missing: &Missing,
    ) -> Option<Next> {
        if !session.has_own_sign_in() {
            return None;
        }
        let mut belongs_to = means.belongs_to.iter();
        let there = belongs_to.find(|row| row.organization == organization)?;
        means.has.next_for(&there.rules, missing)
    }

    /// Where someone goes whom none of their organizations lets in yet, so that they do not stand
    /// before a console with nothing in it. None when one does.
    async fn before_the_console(&self, session: &Session) -> Result<Option<&'static str>, Problem> {
        let means = self.storage.own_means(session.person).await;
        let means = means.map_err(Problem::stored::<S>)?;
        let (person, now) = (session.person, OffsetDateTime::now_utc());
        let decided = decide_inside_each(&self.storage, person, session.id, now).await;
        let mut first = None;
        for (organization, decided) in decided.map_err(Problem::stored::<S>)? {
            match decided {
                Ok(_) => return Ok(None),
                Err(refused) => {
                    if let Reason::ProofMissing(missing) = &refused.reason {
                        let next = self.next(session, &means, organization, missing);
                        first = first.or(next);
                    }
                }
            }
        }
        // The sign-in page sends whoever is signed in back to the first page, which would send them
        // there again. The console's own way there says where they are going.
        Ok(first.map(|next| match next {
            Next::Show(Show::Passkey) => "/console/_sign-in",
            next => page_of(next),
        }))
    }

    /// What the page to sign in has for someone who is signed in already, and for whom that was not enough.
    /// None where it says to them what it says to everyone: nothing is told of what a person has to whoever
    /// came through an outside login alone, and where nothing of theirs is asked for there is nothing to
    /// tell.
    pub async fn offered(
        &self,
        session: &Session,
        means: &OwnMeans,
        asked: &Asked,
        request: Option<&PendingRequest>,
    ) -> Result<Option<Offered>, Problem> {
        if !session.has_own_sign_in() {
            return Ok(None);
        }
        let has = &means.has;
        let (has_passkey, has_password) = (has.passkeys > 0, has.password_since.is_some());
        let lacks = |ways: Takes| {
            if has_password {
                !ways.password
            } else {
                !has_passkey && !ways.email_code
            }
        };
        if asked.own().is_some() {
            let now = OffsetDateTime::now_utc();
            let mut ways = has.enough_for_own(&means.belongs_to, now);
            let mut instead = None;
            if has_passkey {
                instead = lacks(ways).then_some(Next::Show(Show::Passkey));
            } else {
                // Without a passkey it can take two of theirs, one after the other.
                match next_shown(session, means, now) {
                    Some(Show::EmailCode) if has_password && !ways.password => {
                        instead = Some(Next::Show(Show::EmailCode));
                    }
                    Some(Show::EmailCode) => ways.email_code = true,
                    Some(Show::Password) => ways.password = true,
                    _ => {}
                }
            }
            return Ok(Some(Offered {
                ways,
                instead,
                has_passkey,
                has_password,
                or_new_passkey: false,
            }));
        }
        let Some(request) = request else {
            return Ok(None);
        };
        let asking = self.asking(session, asked, request).await?;
        let belongs_to = means.belongs_to.iter();
        let there = belongs_to.filter(|row| asking.iter().any(|(of, _)| *of == row.organization));
        let ways = there
            .map(|row| has.enough_there(row))
            .reduce(|one, other| Takes {
                password: one.password || other.password,
                email_code: one.email_code || other.email_code,
            });
        Ok(ways.map(|ways| {
            let mut next = asking
                .iter()
                .filter_map(|(of, missing)| Some((*of, self.next(session, means, *of, missing)?)));
            let first = next.next().filter(|_| lacks(ways));
            let passkey = [Proven::SignIn(SignedInBy::Passkey)];
            let or_new_passkey = first.is_some_and(|(of, next)| {
                let mut there = means.belongs_to.iter();
                !has_passkey
                    && next != Next::SetUp(SetUp::Passkey)
                    && there
                        .any(|row| row.organization == of && row.rules.take(of, &passkey).is_ok())
            });
            Offered {
                ways,
                instead: first.map(|(_, next)| next),
                has_passkey,
                has_password,
                or_new_passkey,
            }
        }))
    }

    /// The organization that lets them into what they open by its outside login alone, whatever of their own they have
    /// shown since then.
    pub async fn wants_outside(
        &self,
        session: &Session,
        asked: &Asked,
        request: &PendingRequest,
        since: OffsetDateTime,
    ) -> Result<Option<OrganizationId>, Problem> {
        let means = self.storage.own_means(session.person).await;
        let means = means.map_err(Problem::stored::<S>)?;
        let proofs = session.proofs.iter();
        let own = proofs.filter(|proof| proof.at >= since && proof.proven.is_own());
        let own: Vec<Proven> = own.map(|proof| proof.proven).collect();
        let asking = self.asking(session, asked, request).await?;
        let wants = |row: &&RulesRow| {
            // Where something of their own would do as well, that is what the page has for them.
            let mut asking = asking.iter().filter(|(of, _)| *of == row.organization);
            asking.any(|(of, missing)| self.next(session, &means, *of, missing).is_none())
                && matches!(
                    row.rules.take(row.organization, &own),
                    Err(Missing::Method(some)) if some.contains(&Method::OutsideLogin)
                        || some.contains(&Method::OutsideLoginOfApp)
                )
        };
        let wants = means.belongs_to.iter().find(wants);
        Ok(wants.map(|row| row.organization))
    }

    /// Which of their organizations this request can be for, and what each asks for.
    ///
    /// Of one that is for no app it is not known. So it can be for any of theirs: those that turn them away
    /// come first, and then those that let them in, where a change can take a sign-in from the last minutes.
    async fn asking(
        &self,
        session: &Session,
        asked: &Asked,
        request: &PendingRequest,
    ) -> Result<Vec<(OrganizationId, Missing)>, Problem> {
        let (person, id, now) = (session.person, session.id, OffsetDateTime::now_utc());
        let anew = |organization| (organization, Missing::SignIn);
        if let Some(app) = &request.app {
            let decided = decide_access(&self.storage, person, app.id, asked.through(), id, now);
            return Ok(match decided.await.map_err(Problem::stored::<S>)? {
                Decision::Granted(granted) => vec![anew(granted.place().organization)],
                Decision::Choose(choices) => {
                    let choices = choices.iter();
                    choices.map(|one| anew(one.place.organization)).collect()
                }
                Decision::Refused(Refused {
                    reason: Reason::ProofMissing(missing),
                    places,
                    ..
                }) => {
                    let places = places.iter();
                    places
                        .map(|place| (place.organization, missing.clone()))
                        .collect()
                }
                Decision::Refused(_) => Vec::new(),
            });
        }
        let (mut asking, mut lets_in) = (Vec::new(), Vec::new());
        let decided = decide_inside_each(&self.storage, person, id, now).await;
        for (organization, decided) in decided.map_err(Problem::stored::<S>)? {
            match decided {
                Err(Refused {
                    reason: Reason::ProofMissing(missing),
                    ..
                }) => asking.push((organization, missing)),
                Err(_) => {}
                Ok(_) => lets_in.push(anew(organization)),
            }
        }
        asking.append(&mut lets_in);
        Ok(asking)
    }

    /// The same for an app, through whichever of their organizations it is nearest.
    async fn next_for_app(
        &self,
        session: &Session,
        refused: &Refused,
    ) -> Result<Option<Next>, Problem> {
        let Reason::ProofMissing(missing) = &refused.reason else {
            return Ok(None);
        };
        let means = self.storage.own_means(session.person).await;
        let means = means.map_err(Problem::stored::<S>)?;
        let places = refused.places.iter();
        let mut next =
            places.filter_map(|place| self.next(session, &means, place.organization, missing));
        Ok(next.next())
    }
}

pub async fn apps<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
) -> Result<Response, Problem> {
    let Some(session) = here.session(&app).await? else {
        return Ok(Redirect::to(&here.link("/sign-in")).into_response());
    };
    let home = app.storage.home(&session).await;
    let home = home.map_err(Problem::stored::<S>)?;
    let now = OffsetDateTime::now_utc();
    // Not for someone who came through an outside login, which the recovery is none of.
    let recovered = home.recovered_at.filter(|_| session.has_own_sign_in());
    let recovered = recovered_lately(recovered, now);
    let asks = app.own_asks(&session, &home, now).await?;
    let mut frame = Frame::of(&here);
    frame.look = home.look.clone();
    show(&AppsPage {
        frame,
        asks,
        can_ask: session.has_own_sign_in(),
        recovered: recovered.as_ref().map(day),
        sends_mail: app.sends_mail,
        home,
    })
}

/// Says why the app of a pending request does not open. It decides again itself, so that nobody is
/// refused by an address, and what has changed meanwhile counts.
///
/// Where all that is wrong is a proof, it offers the one that is missing: to show it, or to set it up.
pub async fn no_access<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let to = |path: &str| Ok(Redirect::to(&here.link(path)).into_response());
    app.may_try(here.attempt(Try::NoAccessPage, None)).await?;
    let asked = Asked::of(asked);
    let Some((id, request)) = app.request(&here, asked.request.as_deref()).await? else {
        return to("/apps");
    };
    let Some(wanted) = request.app.clone() else {
        return to("/apps");
    };
    let through = asked.through();
    let asked = Asked {
        then: None,
        ..asked
    };
    let sign_in = asked.at("/sign-in");
    let Some(session) = here.session(&app).await? else {
        return to(&sign_in);
    };
    let (person, now) = (session.person, OffsetDateTime::now_utc());
    let decided = decide_access(&app.storage, person, wanted.id, through, session.id, now).await;
    let decided = decided.map_err(Problem::stored::<S>)?;
    let all = app.asked_by(&session).await?;
    let said_yes = all
        .iter()
        .any(|one| one.app == wanted.id && one.yes.is_some());
    let refused = match decided {
        Decision::Granted(_) | Decision::Choose(_) => {
            app.storage
                .app_opens(id)
                .await
                .map_err(Problem::stored::<S>)?;
            if !said_yes {
                let onward = Onward::with(&here, id, request, through);
                return onward.answer(&app, &here).await;
            }
            // This page promised the answer.
            let onward = onward(&request.continue_at, id, through);
            return yes_page(&app, &here, &session, wanted, &onward).await;
        }
        Decision::Refused(refused) => refused,
    };
    let why = match refused.reason {
        Reason::ProofMissing(Missing::SignIn) => return to(&sign_in),
        Reason::ProofMissing(_) => match app.next_for_app(&session, &refused).await? {
            // They are in the middle of signing in, and not refused.
            Some(Next::Show(Show::SecondStep)) => return to(&asked.at(page_for(Show::SecondStep))),
            Some(next) => NoAccess::Next(next, here.link(&asked.at(page_of(next)))),
            None => NoAccess::AnotherProof,
        },
        Reason::AppOff if refused.is_of_removed_app() => NoAccess::AppGone,
        Reason::AppOff => NoAccess::AppOff,
        Reason::Disabled | Reason::NotAMember | Reason::Ended | Reason::NoAccess => {
            NoAccess::NotGiven
        }
    };
    let outside = match why {
        NoAccess::AnotherProof => {
            let ever = OffsetDateTime::UNIX_EPOCH;
            let wanted_by = app.wants_outside(&session, &asked, &request, ever).await?;
            if wanted_by.is_some() {
                let (request, session) = (Some(&request), Some(&session));
                app.outside_ways(&here, &asked, request, session, wanted_by)
                    .await?
                    .lead
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };
    let is_not_given = why == NoAccess::NotGiven;
    // Also where the login that they came in by opens nothing here: signing in in a way of their own is the way
    // on from both.
    let has_no_own = why == NoAccess::AnotherProof && !session.has_own_sign_in();
    let takes = match is_not_given || has_no_own {
        true => app.takes_new(wanted.id, &asked).await?,
        false => None,
    };
    let why = match takes {
        Some(_) => NoAccess::NotGiven,
        None => why,
    };
    let takes_people = match takes {
        Some(takes) => Some(app.is_to_them(&here, &session, &asked, takes).await?),
        None => None,
    };
    // The app names the organization. That it is open to them through another is then neither a yes to say
    // here nor a way on.
    let said_yes = said_yes && !(is_not_given && asked.named().is_some());
    if is_not_given && said_yes {
        // It is open to them through another organization than the one that they came through.
        let onward = onward(&request.continue_at, id, None);
        return yes_page(&app, &here, &session, wanted, &onward).await;
    }
    let ask = is_not_given.then(|| App::<S>::ask_for(&session, &all, &wanted, &asked, now));
    // One visit has one number and one entry, however often this page is loaded, as it is after they asked. It
    // is the same whatever the reason: another one would tell them that the reason has changed.
    let reference = reference_of(&format!("{id} {}", person.as_uuid()));
    let noted = app
        .storage
        .app_refused(person, &wanted, &refused, None, Some(id), &reference);
    noted.await.map_err(Problem::stored::<S>)?;
    let home = app
        .storage
        .home(&session)
        .await
        .map_err(Problem::stored::<S>)?;
    // Asking goes to those whom they belong to, or to the one that the app named alone. Where that one is not theirs
    // there is no button for it. Where nothing is named, only the page of an app that takes people says by it that they
    // belong nowhere: on the other they would read which of the reasons it was (refusal R33).
    let is_asked = |place: &HomePlace| asked.named().is_none_or(|named| named == place.id);
    let reaches =
        (takes_people.is_none() && asked.named().is_none()) || home.places.iter().any(is_asked);
    let ask = ask.flatten().map(|ask| Ask {
        is_beside: takes_people.as_ref().is_some_and(ToThem::leads_on),
        ..ask.that_reaches(reaches)
    });
    // An app that takes people has said already what they can do, and has nothing to add where they never asked.
    let ask =
        ask.filter(|ask| ask.reaches || takes_people.is_none() || ask.state != AskedState::Never);
    // Where an address is what is missing, that is said already.
    let is_next = matches!(&why, NoAccess::Next(next, _) if *next != Next::SetUp(SetUp::Address));
    let mut to_show = home.to_show.into_iter();
    let asks_in = home.places.into_iter().map(|place| place.organization);
    let asks_in = asks_in.filter(|_| asked.named().is_none()).collect();
    let way = app.named(Some(&wanted)).await?;
    show(&NoAccessPage {
        frame: Frame::of(&here).on(way),
        name: home.name,
        app: wanted.title,
        said_yes,
        why,
        takes_people,
        asks_in,
        to_show: to_show.next().filter(|_| is_next),
        outside,
        asks: ask.into_iter().collect(),
        request: id.to_string(),
        reference,
    })
}

impl<S: Storage> App<S> {
    async fn is_to_them(
        &self,
        here: &Here,
        session: &Session,
        asked: &Asked,
        takes: TakesPeople,
    ) -> Result<ToThem, Problem> {
        let at = here.link(&asked.at("/sign-up"));
        // The page without access says the same to every session that has no sign-in of its own.
        if !session.has_own_sign_in() {
            return Ok(ToThem::InTheirOwnWay { at });
        }
        let (into, title) = match takes.into.there() {
            Some((id, title)) => (Some(id), title.to_owned()),
            None => (None, String::new()),
        };
        let stands = self
            .storage
            .as_who_they_are(session.person, takes.app.id, into);
        Ok(match stands.await.map_err(Problem::stored::<S>)? {
            AsWhoTheyAre::MaySignUp => ToThem::SignUp { at },
            AsWhoTheyAre::GoesByOwner => ToThem::ByOwner {
                title: takes.owner_title,
            },
            AsWhoTheyAre::BelongsThere => ToThem::BelongsThere { title },
            AsWhoTheyAre::WasThere => ToThem::WasThere { title },
        })
    }
}

async fn yes_page<S: Storage>(
    app: &App<S>,
    here: &Here,
    session: &Session,
    wanted: Mention<AppId>,
    onward: &str,
) -> Result<Response, Problem> {
    let home = app.storage.home(session).await;
    let home = home.map_err(Problem::stored::<S>)?;
    let way = app.named(Some(&wanted)).await?;
    show(&YesPage {
        frame: Frame::of(here).on(way),
        name: home.name,
        app: wanted.title,
        opens_at: here.link(onward),
    })
}

pub async fn passkey_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = Asked::of(asked);
    passkey_shown(&app, &here, Frame::of(&here), asked, String::new()).await
}

pub async fn passkey_page_again<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, typed): Posted<Fields>,
) -> Result<Response, Problem> {
    let frame = Frame::without_script(&here);
    passkey_shown(&app, &here, frame, asked, typed.name).await
}

/// Keeps what they typed for a page of theirs, until they have signed in again and are back at it.
async fn keeping<S: Storage>(
    app: &App<S>,
    here: &Here,
    typed: &str,
    mut response: Response,
) -> Result<Response, Problem> {
    // Whose it is has to be known: nobody else is to be shown it.
    if let Some(session) = here.session(app).await? {
        here.keep(session.person.as_uuid().as_bytes(), typed, &mut response)?;
    }
    Ok(response)
}

async fn passkey_shown<S: Storage>(
    app: &App<S>,
    here: &Here,
    frame: Frame,
    asked: Asked,
    name: String,
) -> Result<Response, Problem> {
    let full = match fresh(app, here, Own::Passkey, &asked).await? {
        Ok(full) => full,
        Err(show_first) => return keeping(app, here, &name, show_first).await,
    };
    let frame = frame.on(app.on_the_way(here, &asked).await?);
    let kept = here.typed_by(full.person().as_uuid().as_bytes());
    let had_kept = kept.is_some();
    let name = if name.is_empty() {
        kept.unwrap_or_default()
    } else {
        name
    };
    let mut response = show(&PasskeyPage { frame, asked, name })?;
    if had_kept {
        let cookie = secret_value(&here.site.cookies.forget_typed())?;
        response.headers_mut().append(SET_COOKIE, cookie);
    }
    Ok(response)
}

#[derive(Deserialize)]
pub struct Fields {
    #[serde(default)]
    name: String,
    #[serde(flatten)]
    asked: Asked,
}

pub async fn passkey_start<S: Storage>(
    State(app): State<App<S>>,
    Sent(here, fields): Sent<Fields>,
) -> Result<Response, Problem> {
    let name = fields.name.trim().to_owned();
    let person = match fresh_to_change(&app, &here).await {
        Ok(full) => full.person(),
        Err(Problem::SignInAgain) => {
            let refused = Problem::SignInAgain.into_response();
            return keeping(&app, &here, &name, refused).await;
        }
        Err(other) => return Err(other),
    };
    let name = typed_title(&name).map_err(|message| {
        let (name, message) = ("name", message.into());
        Problem::Fields(vec![WrongField { name, message }])
    })?;
    let means = app.storage.own_means(person).await;
    let means = means.map_err(Problem::stored::<S>)?;
    let have = app.storage.passkey_ids(person, &here.site.domain);
    let have = have.await.map_err(Problem::stored::<S>)?;
    let (options, state) = here.site.passkeys.ask_new(person, &means.name, have)?;
    let step = Step::Add {
        state,
        person: person.as_uuid(),
        name,
        request: fields.asked.request,
        through: fields.asked.through,
    };
    app.ask(&here, &step, options).await
}

pub async fn passkey_finish<S: Storage>(
    State(app): State<App<S>>,
    Sent(here, answer): Sent<Answer<RegisterPublicKeyCredential>>,
) -> Result<Response, Problem> {
    let full = fresh_to_change(&app, &here).await?;
    let step = app.step(&here, answer.step).await?;
    let Step::Add {
        state,
        person,
        name,
        request,
        through,
    } = step
    else {
        return Err(Problem::StepOver);
    };
    // The browser can have changed hands between the two steps.
    if PersonId::from_uuid(person) != full.person() {
        return Err(Problem::StepOver);
    }
    let passkeys = &here.site.passkeys;
    let passkey = app
        .new_passkeys
        .read(passkeys, &answer.credential, &state, name);
    let passkey = passkey.await?;
    let now = OffsetDateTime::now_utc();
    let domain = &here.site.domain;
    let added = app.storage.add_passkey(&full, domain, &passkey, now);
    let added = added.await.map_err(Problem::stored::<S>)?;
    let version = added.ok_or(Problem::SignInAgain)?;
    // It was used a moment ago, with their finger or PIN, so nobody is asked for it again at once.
    let proven = Proven::SignIn(SignedInBy::Passkey);
    let proven = JustShown::with(proven, version, &passkey.credential_id);
    let (person, session) = (full.person(), full.session());
    let whole = here.step_up(&app, person, session, proven, now).await?;
    let asked = Asked {
        request,
        through,
        ..Asked::default()
    };
    let to = Said::PasskeyAdded.then_on(&app, &here, &asked).await?;
    Ok(go(&to.to, whole.map(|(_, cookie)| cookie)))
}

/// What a page says of what is missing.
pub struct Words {
    /// What is asked for.
    pub asks: &'static str,
    /// Whether they are told that they can make or set it now, and that it is enough then.
    pub is_made_now: bool,
    /// What the button says.
    pub button: &'static str,
}

impl NoAccess {
    pub fn words(next: &Next) -> Words {
        let (asks, button) = match *next {
            Next::Show(Show::Passkey) => ("a sign-in with your passkey", "Use your passkey"),
            Next::Show(Show::Password) => ("your password as well", "Type your password"),
            Next::Show(Show::EmailCode) => {
                ("a code from your email as well", "Get a code by email")
            }
            Next::Show(Show::SecondStep) => ("your second step", "Type the digits of your app"),
            Next::SetUp(SetUp::Passkey) => (
                "a passkey, and you have none yet. You can make one now",
                "Make a passkey",
            ),
            Next::SetUp(SetUp::Password) => (
                "a password, and you have none yet. You can set one now",
                "Set a password",
            ),
            Next::SetUp(SetUp::SecondStep) => (
                "a second step beside your sign-in, and you have none yet. You can set one up now",
                "Set up a second step",
            ),
            Next::SetUp(SetUp::Address) => (
                "an address that is shown to be yours, and none is yet. You can have a code sent to it now",
                "Show that it is yours",
            ),
        };
        Words {
            asks,
            is_made_now: matches!(next, Next::SetUp(what) if *what != SetUp::Address),
            button,
        }
    }
}
