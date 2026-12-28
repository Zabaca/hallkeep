//! Explaining a sign-in and trying one (ticket 18).
//!
//! What is told here was decided elsewhere: by the decision when somebody came, or by it now. This
//! puts it into words, says what mends it and who may do that. Each `match` over the reasons and the
//! faults names every one, so a new one does not compile before it has its words and its fix.
//!
//! Three things are kept apart, because each can be true without the others:
//!
//! - **What happened** is the entry in the log ([`Attempted`]) and its [`Cause`]. It never changes.
//! - **Whose it is known to be** is the person in the entry. A request that came without one is told as
//!   nobody's, and never as that of whoever is asked about. With a person it is known whose browser
//!   brought it, and still not who wrote it: any page can have a link that asks for something in the
//!   name of an app ([`Teller::could_be_anyones`]). So what an app is set to is not to be changed
//!   because of it as long as the app gets people in as it is set.
//! - **What stands in the way now** ([`InTheWay`]) is asked of the decision, now. What there is to do is
//!   for that, and not for what once was.

mod saml;

use std::collections::BTreeSet;

use axum::http::Method;
use hallkeep_core::{
    Acting, App, AppFound, AppId, AppState, AskedAt, Attempted, Cause, Compared, Difference,
    Differs, EndedBy, Event, ExplainFailure, Fetched, LEFT_OUT, MembershipId, Mention,
    Method as Way, Missing, OidcConnection, Permission, Reason, Ref, RequestFault, Role, Rules,
    SamlFault, SamlStop, SignInFound, SignInStep, Works, compare, could_be, is_as_sent,
    is_back_address, is_by_saml, may_return_to, to_register,
};
use serde::Serialize;
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::log::{ToldAppShown, proof, reference, way_in};
use crate::plans::words::named;
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Parameter, Route, Takes, a_reference, an_id};
use crate::rules;
use crate::shown::{Note, Short, Who};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

/// How long a code can be exchanged, as `oidc` has it. What an app asks for later is for tokens anew.
const CODE_LASTS: Duration = Duration::seconds(60);

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/explanation",
            "explain_sign_in",
            "Says what happened when somebody opened an app, or what would, and what to do about it.",
            Permission::ReadAuditLog,
            Shape::of::<Explanation>(),
            explain_sign_in,
        )
        .more("Ask with the \"reference\" from the page that somebody was shown, or from what the app was answered. Without one, ask with a \"person\" and an \"app\": that tells of the last time they came, or what would happen if they came now. Nothing is made and nobody is signed in. \"requests\" in the fix can be sent as they are.")
        .filtered(&[
            Parameter {
                name: "reference",
                what: "The reference that somebody was shown. Small letters and a missing hyphen do not matter.",
                example: "7F3K-20QX",
                takes: Takes::Text,
            },
            Parameter {
                name: "person",
                what: "Their id. It goes with \"app\", and not with \"reference\".",
                example: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                takes: Takes::Id,
            },
            Parameter {
                name: "app",
                what: "The app's id or its short name. It goes with \"person\".",
                example: "grafana-prod",
                takes: Takes::Text,
            },
        ]),
    ]
}

impl From<ExplainFailure> for Problem {
    fn from(why: ExplainFailure) -> Self {
        match why {}
    }
}

/// A sign-in to an app, from what the app asked for to its tokens.
#[derive(Serialize, ToSchema)]
pub struct Explanation {
    /// Why it stopped. It never changes, so programs can decide by it. When nothing stopped it, this is
    /// `opened`.
    #[schema(example = "no_access")]
    code: &'static str,
    outcome: Outcome,
    /// All of it in one sentence.
    #[schema(example = "Robin Vega did not get into Wiki.")]
    title: String,
    /// When it happened. Null when it is about what would happen.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(required = true, value_type = Option<String>, format = DateTime, example = "2027-01-10T09:30:00Z")]
    at: Option<OffsetDateTime>,
    /// What the person or the app was shown for it.
    #[schema(required = true, example = "7F3K-20QX")]
    reference: Option<String>,
    /// Null when it is not known which app it was.
    #[schema(required = true)]
    app: Option<Short>,
    /// Null when it is not known who it was, as when an app came with another one's code, or when they
    /// came through another organization.
    #[schema(required = true)]
    person: Option<Who>,
    /// Where on the way it stopped. Null when it did not.
    #[schema(required = true)]
    stopped_at: Option<StepName>,
    /// Why, in plain words.
    #[schema(example = "Neither Robin Vega nor a group they are in was given access to Wiki.")]
    why: String,
    /// What happened, in the order in which it did.
    steps: Vec<StepShown>,
    /// The address that the app sent beside the nearest one that it has. Null when it is not about one.
    #[schema(required = true)]
    compared: Option<ComparedShown>,
    /// What the app was answered. Null when it was told nothing, or that is not known.
    #[schema(required = true)]
    told_app: Option<ToldAppShown>,
    /// Of a request by SAML that was refused: which refusal it was, more closely than `code`. It never changes
    /// either. Null for everything else, and when the app is another organization's.
    #[schema(required = true, value_type = Option<String>, example = json!(null))]
    saml: Option<SamlFault>,
    /// Whether what stopped it is mended by now.
    #[schema(example = false)]
    mended: bool,
    /// What to do. Null when there is nothing to do.
    #[schema(required = true)]
    fix: Option<Fix>,
    /// What the decision says now, if the person proved all that they are asked for. Null when it is not
    /// known who it was, or when it says yes and something else kept them out that cannot be looked up here.
    #[schema(required = true)]
    now: Option<Now>,
    /// What else there is to know.
    notes: Vec<Note>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(example = "stopped")]
pub enum Outcome {
    /// The app was sent a code.
    Opened,
    /// Something was wrong on the way.
    Stopped,
    /// Nobody tried, and it would open.
    WouldOpen,
    /// It would not open now.
    WouldStop,
}

/// A step on the way to an app, or after it.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(example = "access")]
pub enum StepName {
    /// The app sends the person, and says what it wants.
    Request,
    /// They sign in.
    SignedIn,
    /// The app is turned on.
    App,
    /// They belong to an organization that the app is open to.
    Membership,
    /// They have access to it.
    Access,
    /// How and when they signed in is enough.
    Rules,
    /// The app is sent a code.
    Answered,
    /// The app exchanges the code for its tokens.
    Fetched,
    /// The app does something with a token that it has.
    Renewed,
    /// The app sends them to sign out.
    SignedOut,
}

impl From<SignInStep> for StepName {
    fn from(step: SignInStep) -> Self {
        match step {
            SignInStep::Request => Self::Request,
            SignInStep::SignedIn => Self::SignedIn,
            SignInStep::App => Self::App,
            SignInStep::Membership => Self::Membership,
            SignInStep::Access => Self::Access,
            SignInStep::Rules => Self::Rules,
            SignInStep::Answered => Self::Answered,
            SignInStep::Fetched => Self::Fetched,
            SignInStep::Renewed => Self::Renewed,
            SignInStep::SignedOut => Self::SignedOut,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(example = "done")]
pub enum State {
    Done,
    /// It ended here.
    Stopped,
    /// It ended before this.
    NotReached,
    /// It cannot be said.
    Unknown,
}

#[derive(Serialize, ToSchema)]
#[schema(as = SignInStep)]
pub struct StepShown {
    step: StepName,
    state: State,
    #[schema(example = "They signed in with a passkey.")]
    detail: String,
}

/// Two addresses that are not the same, with what differs.
#[derive(Serialize, ToSchema)]
#[schema(as = AddressCompared)]
pub struct ComparedShown {
    /// Without what could be a secret in it: `...` stands where something was left out.
    #[schema(example = "https://wiki.example.com/callback/")]
    sent: String,
    #[schema(example = "https://wiki.example.com/callback")]
    registered: String,
    /// In the order they are in an address.
    differences: Vec<DifferenceShown>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AddressDifference)]
pub struct DifferenceShown {
    /// A name for programs, which never changes: `encoded_twice`, `incomplete`, `scheme`, `before_host`,
    /// `host`, `port`, `path`, `slash_at_end`, `upper_case`, `encoded`, `query`, `fragment` or `hidden`.
    #[schema(value_type = String, example = "slash_at_end")]
    what: Differs,
    /// That part of what was sent.
    #[schema(example = "/callback/")]
    sent: String,
    /// The same part of what is registered.
    #[schema(example = "/callback")]
    registered: String,
    #[schema(
        example = "What was sent has a slash at the end, and the registered address has none."
    )]
    detail: String,
}

/// What mends it.
#[derive(Serialize, ToSchema)]
#[schema(as = SignInFix)]
pub struct Fix {
    #[schema(example = "Give them access, or put them in a group that has it.")]
    detail: String,
    who: WhoFixes,
    /// Whether the caller may send all of the requests.
    #[schema(example = true)]
    yours: bool,
    /// What does it, one after the other. Empty when it is not done in Hallkeep.
    requests: Vec<RequestShown>,
}

/// Who can do it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(example = "admin")]
pub enum WhoFixes {
    /// An admin or an owner of this organization.
    Admin,
    /// An admin of the organization that the app belongs to.
    OtherOrganization,
    /// Whoever looks after the app, in the app's own settings.
    AppKeeper,
    /// The person themselves.
    Person,
    /// Whoever runs this Hallkeep.
    Operator,
}

/// A request to this API.
#[derive(Serialize, ToSchema)]
#[schema(as = RequestToSend)]
pub struct RequestShown {
    #[schema(example = "POST")]
    method: &'static str,
    #[schema(example = "/api/v1/organizations/northwind/access")]
    path: String,
    /// Null when it takes none.
    #[schema(required = true, value_type = Option<Object>, example = json!({ "app": "wiki", "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e" }))]
    body: Option<Value>,
    /// What still has to be put in the place of a name in braces. Mostly there is nothing.
    fill_in: Vec<FillIn>,
}

#[derive(Serialize, ToSchema)]
pub struct FillIn {
    /// As it stands in the path or the body, in braces.
    #[schema(example = "offer")]
    name: &'static str,
    /// Where to find it.
    #[schema(example = "The \"id\" in the answer to the request before.")]
    detail: &'static str,
}

/// What would happen if they came now.
#[derive(Serialize, ToSchema)]
#[schema(as = SignInNow)]
pub struct Now {
    #[schema(example = false)]
    opens: bool,
    /// What the app would be told that they are.
    #[schema(example = json!([]))]
    roles: Vec<String>,
    /// The code of why not. Null when it opens.
    #[schema(required = true, example = "no_access")]
    reason: Option<&'static str>,
}

async fn explain_sign_in<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let organization = call.organization().to_owned();
    let sent = call.query.may("reference", reference);
    let person = call.query.may("person", |value| {
        an_id(value, MembershipId::from_uuid, "the list of people")
    });
    let app = call
        .query
        .may("app", |value| a_reference(value, AppId::from_uuid));
    let asked = match (sent, person, app) {
        (Some(sent), None, None) => Some(Asked::Reference(sent)),
        (None, Some(person), Some(app)) => Some(Asked::Of(person, app)),
        (sent, person, app) => {
            const ONE: &str = "Give either a reference, or a person and an app.";
            // What was there and could not be read is told already.
            let missing = match (&sent, &person, &app) {
                (Some(_), ..) => {
                    Some(("reference", "This says already which person and which app."))
                }
                (None, Some(_), None) => Some(("app", "This says to which app the person came.")),
                (None, None, Some(_)) => Some(("person", "This says who came to the app.")),
                _ => Some(("reference", "This says which sign-in it is about.")),
            };
            if let Some((name, detail)) = missing
                && !call.query.has_fault()
            {
                call.query.fault(name, detail, ONE);
            }
            None
        }
    };
    let asked = call.query.done(asked)?;
    let (mut found, by_reference) = match &asked {
        Asked::Reference(sent) => {
            let found = call.storage.sign_in_by_reference(&call.by, sent, call.now);
            let found = found.await.map_err(failed)?;
            (found.ok_or_else(no_such_sign_in)?, true)
        }
        Asked::Of(person, app) => {
            let found = call.storage.sign_in_of(&call.by, *person, app, call.now);
            let found = found.await.map_err(|error| {
                let problem = failed(error);
                match problem.code {
                    Code::PersonNotFound => problem.at("person"),
                    Code::AppNotFound => problem.at("app"),
                    _ => problem,
                }
            })?;
            (found, false)
        }
    };
    let is_measured = saml::is_measured(&call.storage, &*call.saml, &call.by, &mut found).await;
    let teller = Teller {
        found: &found,
        is_measured,
        by: &call.by,
        organization: &organization,
        issuer: &call.issuer,
    };
    let told = teller.tell(by_reference).ok_or_else(no_such_sign_in)?;
    Ok(Answer::of(&told))
}

enum Asked {
    Reference(String),
    Of(MembershipId, Ref<AppId>),
}

/// The same for one that never was and for one that is another organization's, or nobody's.
fn no_such_sign_in() -> Problem {
    Problem::new(
        Code::SignInNotFound,
        "This organization's log has no sign-in with this reference.",
        "It can be one of many: what one person or one network causes over and over is only counted, and \"GET /api/v1/organizations/{organization}/audit-log?kind=tries_refused\" shows how often, at most ten minutes later. Then open the app once more in a minute, and use the new reference. Or ask by the person and the app: \"GET /api/v1/organizations/{organization}/explanation?person=PERSON&app=APP\". If the page said that Hallkeep does not know the app, the app was set up with another client_id than the one that \"GET /api/v1/organizations/{organization}/apps/APP\" shows: \"hallkeep try APP --sent ADDRESS\" compares them. If it was about signing out, the app sent neither its client_id nor an id_token_hint that says which app it is. If it said anything else, give the reference to whoever runs Hallkeep.",
    )
}

/// Puts what was found into words.
struct Teller<'a> {
    found: &'a SignInFound,
    /// Whether it is known that an app with SAML is not told too much.
    is_measured: bool,
    by: &'a Acting,
    /// As the caller wrote it.
    organization: &'a str,
    issuer: &'a str,
}

/// What would stop the person from the entry now, or the one who is asked about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum InTheWay<'a> {
    /// The organization removed its app. Another one can have its name now.
    Removed(Option<&'a Mention<AppId>>),
    /// The app is not here any more, and why is not known.
    Gone,
    /// The decision says no.
    Refused(&'a Reason),
    /// It says yes, and the app would take them for somebody else, or cannot be told who they are.
    Saml(&'a SamlStop),
}

impl InTheWay<'_> {
    fn code(&self) -> &'static str {
        match self {
            Self::Removed(_) => "app_removed",
            Self::Gone => "app_gone",
            Self::Refused(reason) => reason.code(),
            Self::Saml(stop) => Cause::from(*stop).code(),
        }
    }

    fn is_the_app_itself(&self) -> bool {
        matches!(self, Self::Removed(_) | Self::Gone)
    }

    /// Whether it is what stopped them then.
    fn is(&self, cause: &Cause) -> bool {
        match (self, cause) {
            (Self::Refused(now), Cause::Refused(then)) => now.code() == then.code(),
            (_, Cause::Refused(Reason::AppOff | Reason::NotAMember)) => true,
            (Self::Saml(now), then) => Cause::from(*now) == *then,
            _ => false,
        }
    }
}

impl<'a> Teller<'a> {
    /// None when the entry is about something else.
    fn tell(&self, by_reference: bool) -> Option<Explanation> {
        let (attempt, cause) = self.about(by_reference)?;
        let stopped = self.stopped_at(attempt, &cause);
        let mended = attempt.is_some() && self.is_mended(&cause, attempt);
        let mut why = self.why(&cause, attempt);
        if mended {
            why.push_str(" That is mended by now.");
        }
        let mut notes = Vec::new();
        let now = self.in_the_way();
        let fix = match now {
            // What the app does wrong has to be mended all the same, as long as there is an app.
            Some(now) if is_the_apps(&cause, attempt) && !mended && !now.is_the_app_itself() => {
                notes.push(self.also_in_the_way(now, &self.explained_by_person()));
                self.fix(&cause, attempt)
            }
            Some(now) => {
                if !now.is(&cause) {
                    notes.push(self.also_in_the_way(now, "What is said to do is for that."));
                }
                Some(self.fix_now(now))
            }
            None if mended => Some(elsewhere(
                WhoFixes::Person,
                "There is nothing left to do here. Ask them to open the app again.",
            )),
            None => self.fix(&cause, attempt),
        };
        notes.extend(self.notes(by_reference, attempt, &cause));
        // Whose code it was says nothing of who came here.
        let is_theirs = !attempt.is_some_and(is_of_another_app);
        let opens = self.found.opens.as_ref().filter(|_| is_theirs);
        let is_unsure = self.is_open_unsure(&cause);
        let is_about_now = attempt.is_none();
        let outcome = match (&cause, is_about_now) {
            (Cause::Opened, false) => Outcome::Opened,
            (Cause::Opened, true) => Outcome::WouldOpen,
            (_, false) => Outcome::Stopped,
            (_, true) => Outcome::WouldStop,
        };
        Some(Explanation {
            code: cause.code(),
            outcome,
            title: self.title(outcome, stopped, attempt),
            at: attempt.map(|attempt| attempt.at),
            reference: attempt.and_then(|attempt| attempt.reference.clone()),
            app: self
                .found
                .app
                .as_ref()
                .map(|app| Short::of(app.name.clone(), AppId::as_uuid)),
            person: self
                .found
                .person
                .clone()
                .filter(|_| is_theirs)
                .map(|person| Who::of(person, MembershipId::as_uuid)),
            stopped_at: stopped.map(StepName::from),
            steps: self.steps(attempt, &cause, stopped, &why),
            compared: self.compared(attempt).map(ComparedShown::from),
            told_app: attempt.and_then(|attempt| match &attempt.event {
                Event::AppRequestRefused { told_app, .. } => {
                    told_app.clone().map(ToldAppShown::from)
                }
                _ => None,
            }),
            saml: saml::fault(attempt),
            why,
            mended,
            fix,
            now: opens
                .filter(|opens| opens.is_err() || !is_unsure)
                .map(|opens| {
                    let stops = self.found.stops.as_ref();
                    let roles = opens.iter().flatten().filter(|_| stops.is_none());
                    Now {
                        opens: opens.is_ok() && stops.is_none(),
                        roles: roles.cloned().collect(),
                        reason: match opens {
                            Err(reason) => Some(reason.code()),
                            Ok(_) => stops.map(|stop| Cause::from(stop).code()),
                        },
                    }
                }),
            notes,
        })
    }

    /// Which of the things that are known answers the question.
    fn about(&self, by_reference: bool) -> Option<(Option<&Attempted>, Cause)> {
        let attempt = self.found.attempt.as_ref();
        let cause = attempt.and_then(|one| Cause::of(&one.event, one.fetched));
        if by_reference {
            return Some((attempt, cause?));
        }
        // What would stop them now comes before what once did.
        let now = match (&self.found.opens, &self.found.stops) {
            (Some(Err(now)), _) => Some(Cause::Refused(now.clone())),
            (_, Some(stop)) => Some(Cause::from(stop)),
            _ => None,
        };
        if let Some(now) = now {
            let is_same = |cause: &Cause| cause.code() == now.code();
            let attempt = attempt.filter(|_| cause.as_ref().is_some_and(is_same));
            return Some((attempt, now));
        }
        Some(match cause {
            Some(cause) => (attempt, cause),
            None => (None, Cause::Opened),
        })
    }

    fn in_the_way(&self) -> Option<InTheWay<'a>> {
        let app = self.found.app.as_ref();
        match app.map(|app| &app.state) {
            Some(AppState::Removed(now)) => Some(InTheWay::Removed(now.as_ref())),
            Some(AppState::Gone) => Some(InTheWay::Gone),
            Some(AppState::Own(_) | AppState::OfAnother) | None => {
                let refused = self.found.opens.as_ref()?.as_ref().err();
                let stops = self.found.stops.as_ref().map(InTheWay::Saml);
                refused.map(InTheWay::Refused).or(stops)
            }
        }
    }

    fn also_in_the_way(&self, now: InTheWay<'_>, fix: &str) -> Note {
        let (the_app, why) = (
            self.the_app(),
            "As things are now it would stop at something else.",
        );
        let why = match now {
            InTheWay::Removed(_) => format!("{the_app} was removed since."),
            InTheWay::Gone => format!("{the_app} is not here any more."),
            InTheWay::Refused(reason) => format!("{why} {}", self.why_refused(reason)),
            InTheWay::Saml(stop) => {
                format!("{why} {}", self.why_kept_out(&Cause::from(stop), None))
            }
        };
        Note::new(now.code(), why, fix)
    }

    /// Where it is said what stands in the way of the person now.
    fn explained_by_person(&self) -> String {
        let person = self.found.person.as_ref();
        person.map_or_else(String::new, |person| {
            format!(
                "\"GET {}/explanation?person={}&app={}\" says what to do about that.",
                self.at(),
                person.id,
                self.app_name()
            )
        })
    }

    /// What there is to do about it.
    fn fix_now(&self, now: InTheWay<'_>) -> Fix {
        match now {
            InTheWay::Refused(reason) => self.fix_refused(reason, None),
            InTheWay::Saml(stop) => self.fix_kept_out(&Cause::from(stop), None),
            InTheWay::Removed(Some(now)) => elsewhere(
                WhoFixes::AppKeeper,
                format!(
                    "{} was removed here, and there is another app with the name {} now. If that is the same one, added again, what it was given before is not good for it any more. \"GET {}/apps/{}\" shows what its settings have to have now.",
                    self.the_app(),
                    named(&now.name),
                    self.at(),
                    named(&now.name)
                ),
            ),
            InTheWay::Removed(None) => elsewhere(
                WhoFixes::Admin,
                format!(
                    "{} was removed here, and the audit log says by whom. If it is still needed, add it again. What it is given then has to go into its settings.",
                    self.the_app()
                ),
            ),
            InTheWay::Gone => elsewhere(
                WhoFixes::Admin,
                format!(
                    "{} was removed, or is not open to this organization any more. If it was yours and is still needed, add it again. If another organization offered it, ask there.",
                    self.the_app()
                ),
            ),
        }
    }

    /// Whether nothing but a new sign-in is needed. That is said only when the person may come in and the
    /// app got its tokens as it is set now: since its secret was made anew it may still have the old one.
    fn nothing_is_wrong(&self) -> &'static str {
        match (&self.found.opens, self.found.works) {
            (Some(Ok(_)), Some(_)) => " Nothing is set up wrong.",
            _ => "",
        }
    }

    /// To open the app again, and what to add when that is all there is to do. Where how they signed in
    /// before is not known to be enough by the rules of now, it is said what is.
    fn sign_in_again(&self, attempt: Option<&Attempted>) -> (String, &'static str) {
        let app = self.app();
        let before = attempt.and_then(|attempt| attempt.opened.as_ref());
        let before = before.map(|(_, with)| with);
        // Rules that nobody can meet are what is to be mended first.
        let rules = self.found.rules.as_ref();
        let Some(rules) = rules.filter(|rules| rules.fault().is_none()) else {
            return (format!("Open {app} again and sign in."), "");
        };
        let counts = before.map(|with| rules.take(self.by.organization(), with).is_ok());
        if counts == Some(true) {
            let again = format!("Open {app} again and sign in.");
            return (again, self.nothing_is_wrong());
        }
        let ways = |ways: &mut dyn Iterator<Item = &Way>| either(ways.map(|way| way_in(*way)));
        let mut again = format!(
            "Open {app} again and sign in with {}",
            ways(&mut rules.methods.iter())
        );
        let needs_more = |way: &&Way| rules.second_step && !way.is_enough_alone();
        if rules.methods.iter().all(|way| needs_more(&way)) {
            again.push_str(" and then a second step");
        } else if rules.methods.iter().any(|way| needs_more(&way)) {
            let after = ways(&mut rules.methods.iter().filter(needs_more));
            again.push_str(&format!(", and a second step after {after}"));
        }
        again.push('.');
        if counts.is_some() {
            again.push_str(" How they signed in before is not enough here any more.");
        }
        (again, "")
    }

    /// What had ended the sign-in that the app came for.
    fn what_ended(&self, attempt: Option<&Attempted>) -> String {
        let (app, the_app, who, them) = (self.app(), self.the_app(), self.who(), self.them());
        let Some((when, by)) = attempt.and_then(|attempt| attempt.ended) else {
            return format!(
                "What ended it is not known: this log does not say. It can be that {them} signed out of Hallkeep, which no organization is told, or that what let them in was taken away."
            );
        };
        let when = at(when);
        match by {
            EndedBy::TokenTwice => format!(
                "Hallkeep ended it at {when}, because {app} used a refresh token a second time, and one that is seen twice may have been stolen."
            ),
            EndedBy::Code(RequestFault::CodeUsed) => format!(
                "Hallkeep ended it at {when}, because {app} came twice with the same code, and one that is seen twice may have been stolen."
            ),
            EndedBy::Code(why) => format!(
                "Hallkeep ended it at {when}, because what {app} sent with its code was wrong ({}).",
                why.code()
            ),
            EndedBy::SignedOut => format!(
                "{who} was signed out of {app} at {when}: by signing out there, or because {app} gave its token back."
            ),
            EndedBy::AppOff => {
                format!(
                    "{the_app} was turned off at {when}, which ends every sign-in to an app with OpenID Connect."
                )
            }
            EndedBy::MembershipEnded => format!(
                "The membership of {who} ended at {when}, and with it every sign-in through this organization."
            ),
            EndedBy::AccessTaken => format!(
                "Access to {app} was taken from {them} at {when}, which ends a sign-in when nothing else lets them in."
            ),
        }
    }

    /// The app came for a sign-in that was over. What to do is for what ended it.
    fn fix_over(&self, attempt: Option<&Attempted>) -> Option<Fix> {
        let app = self.app();
        let (again, nothing_is_wrong) = self.sign_in_again(attempt);
        let more = match attempt.and_then(|attempt| attempt.ended) {
            Some((_, EndedBy::TokenTwice)) => return self.fix(&Cause::Replayed, attempt),
            Some((_, EndedBy::Code(why))) => {
                return self.fix(&Cause::Request(why, Some(AskedAt::Token)), attempt);
            }
            Some((_, EndedBy::SignedOut)) => format!(
                " If nobody signed out of it, look in the log of {app} at that time why it did."
            ),
            Some((_, EndedBy::AppOff | EndedBy::MembershipEnded | EndedBy::AccessTaken)) => {
                nothing_is_wrong.to_owned()
            }
            None => format!(
                " If it goes on and nobody signs out, look in the log of {app} what it did before."
            ),
        };
        Some(elsewhere(WhoFixes::Person, again + &more))
    }

    /// When the app got somebody in after this, which it could not have with what is wrong here.
    fn works_since(&self, attempt: Option<&Attempted>) -> Option<OffsetDateTime> {
        let since = attempt?.at;
        match self.found.works {
            Some(Works::At(at)) if at > since => Some(at),
            _ => None,
        }
    }

    fn app(&self) -> String {
        let app = self.found.app.as_ref();
        app.map_or_else(|| "the app".to_owned(), |app| named(&app.name.title))
    }

    /// The app at the beginning of a sentence.
    fn the_app(&self) -> String {
        let app = self.found.app.as_ref();
        app.map_or_else(|| "The app".to_owned(), |app| named(&app.name.title))
    }

    fn who(&self) -> String {
        let person = self.found.person.as_ref();
        person.map_or_else(|| "Someone".to_owned(), |person| named(&person.name))
    }

    /// The person in the middle of a sentence.
    fn them(&self) -> String {
        let person = self.found.person.as_ref();
        person.map_or_else(|| "the person".to_owned(), |person| named(&person.name))
    }

    /// The app with all its settings, when it is this organization's own.
    fn own_app(&self) -> Option<&App> {
        match &self.found.app {
            Some(AppFound {
                state: AppState::Own(app),
                ..
            }) => Some(app),
            _ => None,
        }
    }

    fn title(
        &self,
        outcome: Outcome,
        stopped: Option<SignInStep>,
        attempt: Option<&Attempted>,
    ) -> String {
        let app = self.app();
        let is_known = self.found.person.is_some() && !attempt.is_some_and(is_of_another_app);
        let who = if is_known {
            self.who()
        } else {
            "Someone".to_owned()
        };
        match outcome {
            Outcome::Opened => format!("{who} opened {app}."),
            Outcome::WouldOpen => format!("{who} can open {app}."),
            Outcome::WouldStop => format!("{who} cannot open {app}."),
            Outcome::Stopped => match stopped {
                // It is about the app, whoever comes.
                Some(SignInStep::Request) if !is_known => {
                    format!("Nobody gets into {app} this way.")
                }
                Some(SignInStep::Renewed) if !is_known => {
                    format!("{} could not go on with a sign-in.", self.the_app())
                }
                Some(SignInStep::Renewed) => {
                    format!("{who} was in {app}, and their sign-in there did not go on.")
                }
                Some(SignInStep::SignedOut) if !is_known => {
                    format!("Nobody gets back to {app} from signing out this way.")
                }
                Some(SignInStep::SignedOut) => {
                    format!("{who} did not get back to {app} from signing out.")
                }
                // They were in as well, and somebody else may have made this request.
                _ => match self.found.got_in {
                    Some(last)
                        if is_known && attempt.is_some_and(|one| self.could_be_anyones(one)) =>
                    {
                        let last = at(last);
                        // Whether an app with SAML took them, nobody knows here. Of another organization's
                        // it is not known which of the two it is.
                        let before = if self.has_saml() {
                            format!("{who} was last sent to {app} with an answer at {last}")
                        } else if self.own_oidc().is_some() {
                            format!("{who} got into {app}, last at {last}")
                        } else {
                            format!("{who} opened {app}, last at {last}")
                        };
                        format!("{before}, and not with this request.")
                    }
                    _ => format!("{who} did not get into {app}."),
                },
            },
        }
    }

    /// Where it stopped. Someone whom the decision turned away when the app came for tokens had got as
    /// far as that.
    fn stopped_at(&self, attempt: Option<&Attempted>, cause: &Cause) -> Option<SignInStep> {
        let opened = attempt.and_then(|one| Some((one.at, one.opened.as_ref()?.0)));
        match (cause, opened) {
            (Cause::Refused(_), Some((at, opened_at))) if at - opened_at > CODE_LASTS => {
                Some(SignInStep::Renewed)
            }
            (Cause::Refused(_), Some(_)) => Some(SignInStep::Fetched),
            _ => cause.step(),
        }
    }

    /// Whether what stopped it would not stop it now, as far as that can be known.
    fn is_mended(&self, cause: &Cause, attempt: Option<&Attempted>) -> bool {
        let own = self.own_app();
        // Of an address that is not stored as it was sent it cannot be said that it is there now.
        let sent = attempt.and_then(sent).filter(|sent| is_as_sent(sent));
        let oidc = self.own_oidc();
        let has = |addresses: fn(&OidcConnection) -> Vec<String>, public: bool| {
            let has = oidc.zip(sent);
            has.is_some_and(|(oidc, sent)| may_return_to(&addresses(oidc), public, sent))
        };
        if let Some(fault) = saml::fault(attempt) {
            return self.is_saml_mended(fault, sent);
        }
        match cause {
            Cause::Refused(reason) => match reason {
                Reason::AppOff => match &self.found.opens {
                    Some(opens) => opens.is_ok(),
                    None => own.is_some_and(|app| app.enabled),
                },
                Reason::NotAMember | Reason::Ended | Reason::NoAccess => {
                    matches!(self.found.opens, Some(Ok(_)))
                }
                // Neither is known before they sign in again.
                Reason::Disabled | Reason::ProofMissing(_) => false,
            },
            Cause::Request(why, _) => match why {
                RequestFault::RedirectAddress => has(all_redirects, self.is_public()),
                RequestFault::SignOutAddress => has(|oidc| oidc.logout_addresses.clone(), false),
                RequestFault::PkceMissing => oidc.is_some_and(|oidc| !oidc.pkce_required),
                RequestFault::RefreshNotAllowed => oidc.is_some_and(|oidc| oidc.offline_access),
                // What the app sends next is not known.
                RequestFault::AppUnknown
                | RequestFault::AppNotProven
                | RequestFault::Unreadable
                | RequestFault::NotSupported
                | RequestFault::Scope
                | RequestFault::PkceMethod
                | RequestFault::SomeoneElse
                | RequestFault::WayOfSignIn
                | RequestFault::CodeUnknown
                | RequestFault::CodeOfAnotherApp
                | RequestFault::CodeExpired
                | RequestFault::CodeUsed
                | RequestFault::CodeOver
                | RequestFault::CodeRedirectAddress
                | RequestFault::VerifierWrong
                | RequestFault::VerifierNotExpected
                | RequestFault::RefreshUnknown
                | RequestFault::RefreshOfAnotherApp
                | RequestFault::RefreshExpired
                | RequestFault::RefreshOver
                | RequestFault::RefreshScope
                | RequestFault::TokenOfAnotherApp
                | RequestFault::SignOutHint => false,
            },
            // Asked of the app as it is now. Of another organization's that cannot be.
            Cause::NameOfSomeoneElse | Cause::ToldTooMuch => {
                self.has_saml()
                    && !self.is_open_unsure(cause)
                    && matches!(self.found.opens, Some(Ok(_)))
                    && self.found.stops.is_none()
            }
            Cause::Replayed | Cause::Opened | Cause::NotFetched | Cause::AddressNeeded => false,
        }
    }

    /// The address that was sent beside the nearest that is registered now, or was when it is mended.
    fn compared(&self, attempt: Option<&Attempted>) -> Option<Compared> {
        let attempt = attempt?;
        let Event::AppRequestRefused { why, allowed, .. } = &attempt.event else {
            return None;
        };
        if saml::fault(Some(attempt)) == Some(SamlFault::Address) {
            return self.saml_compared(sent(attempt)?, allowed);
        }
        let own = self.own_oidc();
        let (now, public) = match why {
            RequestFault::RedirectAddress => (own.map(all_redirects), self.is_public()),
            RequestFault::SignOutAddress => (own.map(|oidc| oidc.logout_addresses.clone()), false),
            // This is held against the one that the code was sent to, port and all.
            RequestFault::CodeRedirectAddress => (None, false),
            _ => return None,
        };
        let sent = sent(attempt)?;
        let now = now.filter(|now| !may_return_to(now, public, sent));
        compare(sent, now.as_ref().unwrap_or(allowed), public)
    }

    fn has_saml(&self) -> bool {
        self.own_app().is_some_and(|app| app.saml().is_some())
    }

    /// Whether it is about SAML, as far as that shows: of an app that is not this organization's own, or not
    /// there any more, only by what it did.
    fn is_saml(&self, attempt: Option<&Attempted>) -> bool {
        self.has_saml()
            || attempt.is_some_and(|one| {
                let is_of_saml = matches!(
                    one.event,
                    Event::SamlNameRefused { .. }
                        | Event::SamlAnswerTooLong { .. }
                        | Event::AppRequestRefused {
                            why: RequestFault::AppUnknown,
                            ..
                        }
                        | Event::AppRequestRefused { saml: Some(_), .. }
                );
                is_of_saml || is_by_saml(&one.event)
            })
    }

    fn own_oidc(&self) -> Option<&OidcConnection> {
        self.own_app().and_then(App::oidc)
    }

    fn is_public(&self) -> bool {
        self.own_oidc().is_some_and(|oidc| oidc.public)
    }

    /// Whether the entry has all that is in the log of the organization that the app belongs to. Any
    /// other is not told what the app sent.
    fn is_all_told(&self) -> bool {
        let app = self.found.app.as_ref();
        app.is_none_or(|app| matches!(app.state, AppState::Own(_) | AppState::Removed(_)))
    }

    fn why(&self, cause: &Cause, attempt: Option<&Attempted>) -> String {
        let (app, the_app, who, them) = (self.app(), self.the_app(), self.who(), self.them());
        let sent = attempt.and_then(sent);
        if let (Cause::Request(why, _), Some(_)) = (cause, saml::fault(attempt))
            && let Some(why) = self.why_saml(*why, sent)
        {
            return why;
        }
        match cause {
            Cause::Refused(reason) => {
                let why = self.why_refused(reason);
                match attempt.and_then(|attempt| attempt.opened.as_ref()) {
                    Some(_) => format!(
                        "They had signed in, and by the time {app} came for its tokens they were not let in any more. {why}"
                    ),
                    None => why,
                }
            }
            Cause::Request(why, _) => match why {
                RequestFault::AppUnknown => {
                    "An app came with an id that Hallkeep does not have.".to_owned()
                }
                RequestFault::AppNotProven => format!(
                    "{the_app} came {}. So Hallkeep could not know that it was {app}, and gave it nothing.",
                    // In the words of `oidc`.
                    match sent {
                        Some(with) => format!("with {with}"),
                        None => "without showing that it was".to_owned(),
                    }
                ),
                RequestFault::RedirectAddress => match sent {
                    None if self.is_all_told() => format!(
                        "{the_app} did not say where to send people back to, or not in a way that can be read: once, and in UTF-8."
                    ),
                    _ => format!(
                        "{the_app} asked to have people sent back to an address that it does not have here."
                    ),
                },
                RequestFault::Unreadable => {
                    format!("Something in what {app} sent was missing or could not be read.")
                }
                // In the words of `saml-sign-in`: the one kind of name is done here as well as the other.
                RequestFault::NotSupported | RequestFault::WayOfSignIn
                    if self.has_saml() && sent.is_some() =>
                {
                    format!("{the_app} sent {}.", sent.unwrap_or_default())
                }
                RequestFault::NotSupported => {
                    format!("{the_app} asked for something that Hallkeep does not do.")
                }
                RequestFault::Scope => {
                    format!(
                        "{the_app} did not ask for the scope openid, without which there is no sign-in."
                    )
                }
                RequestFault::PkceMissing => format!(
                    "{the_app} has to use PKCE, which protects a sign-in on its way, and sent no code_challenge."
                ),
                RequestFault::PkceMethod => {
                    format!(
                        "{the_app} used PKCE with another method than S256, which protects nothing."
                    )
                }
                RequestFault::SomeoneElse => format!(
                    "{the_app} asked for the person who was signed in to it before, and in this browser {} is signed in.",
                    match self.found.person {
                        Some(_) => them,
                        None => "someone else".to_owned(),
                    }
                ),
                RequestFault::WayOfSignIn => format!(
                    "{the_app} asked for a stronger way to sign in than {them} had used, and they could not be asked for it."
                ),
                RequestFault::CodeUnknown => {
                    format!(
                        "{the_app} came with a code that Hallkeep never gave it, or that is long over."
                    )
                }
                RequestFault::CodeOfAnotherApp => {
                    format!(
                        "{the_app} came with a code that was given to another app, for a sign-in there."
                    )
                }
                RequestFault::CodeExpired => format!(
                    "{the_app} came for its tokens too late. A code can be exchanged for a minute."
                ),
                RequestFault::CodeUsed => format!(
                    "{the_app} came twice with the same code. A code that is seen twice may have been stolen, so Hallkeep ended the sign-in that came of it."
                ),
                RequestFault::CodeOver => format!(
                    "The sign-in had ended before {app} came for its tokens. {}",
                    self.what_ended(attempt)
                ),
                RequestFault::CodeRedirectAddress => format!(
                    "When it came for its tokens, {app} named another address than the one that the code was sent to."
                ),
                RequestFault::VerifierWrong => format!(
                    "The code_verifier that {app} sent for its tokens does not belong to the code_challenge that it began with."
                ),
                RequestFault::VerifierNotExpected => format!(
                    "{the_app} sent a code_verifier for its tokens, and had begun without a code_challenge."
                ),
                RequestFault::RefreshNotAllowed => format!(
                    "{the_app} came with a refresh token, to stay signed in without {them}, and is not set to get one."
                ),
                RequestFault::RefreshUnknown => format!(
                    "{the_app} came with a refresh token that Hallkeep never gave it, or that is long over."
                ),
                RequestFault::RefreshOfAnotherApp => {
                    format!(
                        "{the_app} came with a refresh token that was given to another app, for a sign-in there."
                    )
                }
                RequestFault::RefreshExpired => format!(
                    "{who} signed in to {app} longer ago than this organization takes, so {app} gets no new tokens for it."
                ),
                RequestFault::RefreshOver => format!(
                    "The sign-in to {app} has ended, so it gets no new tokens for it. {}",
                    self.what_ended(attempt)
                ),
                RequestFault::RefreshScope => format!(
                    "{the_app} asked for more with its refresh token than it was given when {them} signed in."
                ),
                RequestFault::TokenOfAnotherApp => {
                    format!("{the_app} tried to end a token that was given to another app.")
                }
                RequestFault::SignOutAddress => format!(
                    "{the_app} asked to have people sent back, after signing out, to an address that it does not have here."
                ),
                RequestFault::SignOutHint => format!(
                    "What {app} sent to say who is signing out is not a token that it got from this Hallkeep."
                ),
            },
            Cause::Replayed => format!(
                "{the_app} used a refresh token a second time. One that is seen twice may have been stolen, so Hallkeep ended the sign-in."
            ),
            Cause::Opened => match attempt {
                None => format!("Nothing here stands in the way of {them}."),
                Some(Attempted {
                    fetched: Fetched::Yes,
                    ..
                }) => format!("Hallkeep let {them} in, and {app} came for its tokens."),
                Some(_) if self.is_saml(attempt) => format!(
                    "Hallkeep let {them} in and sent them to {app} with an answer that says who they are. Whether {app} let them in is not known here."
                ),
                Some(_) => format!("Hallkeep let {them} in and sent them back to {app}."),
            },
            Cause::NameOfSomeoneElse | Cause::AddressNeeded | Cause::ToldTooMuch => {
                self.why_kept_out(cause, attempt)
            }
            Cause::NotFetched => format!(
                "Hallkeep let {who} in and sent them back to {app} with a code, and {app} never came to exchange it for its tokens."
            ),
        }
    }

    fn why_refused(&self, reason: &Reason) -> String {
        let (app, the_app, who) = (self.app(), self.the_app(), self.who());
        match reason {
            Reason::Disabled => format!("{who} is disabled in this whole Hallkeep."),
            Reason::AppOff => match self.found.app.as_ref().map(|app| &app.state) {
                Some(AppState::Removed(_) | AppState::Gone) => {
                    format!("{the_app} was turned off or removed, so nobody gets in.")
                }
                Some(AppState::OfAnother) => format!(
                    "{the_app} is turned off by the organization that it belongs to, so nobody gets in."
                ),
                Some(AppState::Own(_)) | None => {
                    format!("{the_app} was turned off, so nobody gets in.")
                }
            },
            Reason::NotAMember => match &self.found.person {
                Some(_) => format!("{the_app} is not open to the people of this organization."),
                None => format!("They do not belong to an organization that {app} is open to."),
            },
            Reason::Ended => format!("The membership of {who} in this organization has ended."),
            Reason::NoAccess => {
                format!("Neither {who} nor a group they are in was given access to {app}.")
            }
            Reason::ProofMissing(_) if self.nobody_gets_in() => {
                "Nobody can meet the sign-in rules of this organization, so nobody gets in."
                    .to_owned()
            }
            Reason::ProofMissing(missing) => match missing {
                Missing::SignIn => format!(
                    "{who} signed in longer ago than this organization takes, and did not sign in again."
                ),
                Missing::AnotherWay => format!(
                    "{who} came through the login of an organization, which counts there and nowhere else."
                ),
                Missing::Method(ways) => format!(
                    "This organization asked people to sign in with {}, and {who} signed in another way.",
                    either(ways.iter().map(|way| way_in(*way)))
                ),
                Missing::SecondStep => format!(
                    "This organization asks for a second step after a password or a code by email, and {who} has not done one."
                ),
            },
        }
    }

    /// Whether the decision says now that the rules can be met by nobody.
    fn nobody_gets_in(&self) -> bool {
        matches!(self.found.opens, Some(Err(Reason::ProofMissing(_))))
    }

    fn fix(&self, cause: &Cause, attempt: Option<&Attempted>) -> Option<Fix> {
        let (app, the_app, them) = (self.app(), self.the_app(), self.them());
        let keeper = |detail: String| Some(elsewhere(WhoFixes::AppKeeper, detail));
        let again = "Then open the app again, from its beginning.";
        match cause {
            Cause::Refused(reason) => Some(self.fix_refused(reason, attempt)),
            // Only the organization that the app belongs to sees what it sent, and can change it.
            Cause::Request(..) if self.is_anothers() => Some(elsewhere(
                WhoFixes::OtherOrganization,
                format!(
                    "Ask the organization that {app} belongs to. Under the same reference it sees what the app sent, and what to do."
                ),
            )),
            Cause::Request(..) if let Some(fault) = saml::fault(attempt) => {
                Some(self.fix_saml(fault, attempt))
            }
            Cause::Request(why, _) if self.has_saml() && *why != RequestFault::AppUnknown => {
                keeper(format!(
                    "What exactly was wrong is not in an entry as old as this. Open {app} again, and ask with the new reference."
                ))
            }
            Cause::Request(why, asked_at) => match why {
                // No organization has one of an app with OpenID Connect in its log.
                RequestFault::AppUnknown => Some(self.fix_saml(SamlFault::NoApp, attempt)),
                RequestFault::AppNotProven => Some(self.fix_secret(attempt)),
                RequestFault::RedirectAddress => {
                    let gone = attempt.and_then(sent).filter(|sent| is_back_address(sent));
                    Some(match gone {
                        Some(_) => self.fix_front_check(),
                        None => self.fix_address(attempt, REDIRECT, |oidc| &oidc.redirect_addresses),
                    })
                }
                RequestFault::SignOutAddress => {
                    Some(self.fix_address(attempt, "logout_addresses", |oidc| &oidc.logout_addresses))
                }
                RequestFault::Unreadable | RequestFault::NotSupported => {
                    let told = attempt.and_then(|attempt| match &attempt.event {
                        Event::AppRequestRefused { told_app, .. } => told_app.as_ref(),
                        _ => None,
                    });
                    let told = told.map_or("", |told| &told.detail);
                    keeper(format!("{told} This is set in {app} itself, or in the library it signs in with.").trim_start().to_owned())
                }
                RequestFault::Scope => keeper(format!(
                    "Set the scopes that {app} asks for to at least \"openid\". Most apps want \"openid profile email\"."
                )),
                RequestFault::PkceMissing => Some(self.fix_pkce()),
                RequestFault::PkceMethod => keeper(format!(
                    "Set the PKCE method in {app} to S256. {again}"
                )),
                RequestFault::SomeoneElse => Some(elsewhere(
                    WhoFixes::Person,
                    format!("Sign out of Hallkeep at {}, then open {app} again and sign in as who it should be.", self.issuer),
                )),
                RequestFault::WayOfSignIn => Some(elsewhere(
                    WhoFixes::Person,
                    format!("Sign in to {app} again with a passkey, or with a password and a second step. Whoever looks after {app} sets which it asks for, as acr_values."),
                )),
                RequestFault::CodeUnknown => keeper(format!(
                    "{the_app} has to send the code just as it came, once, and to the Hallkeep that gave it: {}. {again}", self.issuer
                )),
                RequestFault::CodeOfAnotherApp | RequestFault::RefreshOfAnotherApp | RequestFault::TokenOfAnotherApp => keeper(format!(
                    "Look whether {app} and another app share their settings or the place where they keep what they were given. Each needs its own client_id and its own place. {again}"
                )),
                RequestFault::CodeExpired => keeper(format!(
                    "{the_app} has to exchange the code as soon as it comes. Look what takes it so long, such as a server that has to start first. {again}"
                )),
                RequestFault::CodeUsed => keeper(format!(
                    "Open the app again, from its beginning. That is all when the page was loaded a second time. If it goes on, {app} sends each code twice: look for a request that is tried again, or for two servers that both answer."
                )),
                RequestFault::CodeOver | RequestFault::RefreshOver => self.fix_over(attempt),
                RequestFault::RefreshExpired => {
                    let (again, nothing_is_wrong) = self.sign_in_again(attempt);
                    Some(elsewhere(WhoFixes::Person, again + nothing_is_wrong))
                }
                RequestFault::CodeRedirectAddress => keeper(format!(
                    "{the_app} has to name the same address both times, letter for letter: when it sends people to sign in, and when it comes for its tokens. {again}"
                )),
                RequestFault::VerifierWrong => keeper(format!(
                    "{the_app} has to keep the code_verifier with the browser that it sent, and send that one. It is often lost when someone signs in from two tabs, or when {app} runs on several servers that do not share it. {again}"
                )),
                RequestFault::VerifierNotExpected => keeper(format!(
                    "{the_app} has to send its code_challenge at the beginning too, with code_challenge_method=S256. If it does, something took it out on the way. {again}"
                )),
                RequestFault::RefreshNotAllowed => Some(self.admin(
                    Permission::ManageApps,
                    format!("If {app} is meant to stay signed in without {them}, let it have refresh tokens. Then sign in to it again, because it gets one only with a new sign-in. If it is not, turn that off in {app}."),
                    self.change_app(json!({ "oidc": { "offline_access": true } })),
                )),
                RequestFault::RefreshUnknown => keeper(format!(
                    "{the_app} has to send the refresh token that it was given last, just as it came. Sign in to it again."
                )),
                RequestFault::RefreshScope => keeper(format!(
                    "Leave out the scope when {app} asks for new tokens, or ask for all of them when people sign in. Then sign in to it again."
                )),
                RequestFault::SignOutHint => keeper(match asked_at {
                    Some(AskedAt::SignOut) | None => format!(
                        "{the_app} has to send the id_token that it was given when they signed in, as id_token_hint, with its own client_id."
                    ),
                    Some(_) => format!("{the_app} has to send a token that it was given here."),
                }),
            },
            Cause::Replayed => keeper(format!(
                "Sign in to {app} again. If it goes on, {app} has to keep the new refresh token that comes with each answer and never use the old one, also when several of its servers ask at once."
            )),
            Cause::Opened if attempt.is_none() => None,
            Cause::Opened if attempt.is_some_and(|one| is_by_saml(&one.event)) => keeper(format!(
                "If {app} does not let them in, look in its own log at that time. What it makes of the answer is not known here."
            )),
            Cause::Opened => {
                let roles = match &self.found.opens {
                    Some(Ok(roles)) if !roles.is_empty() => {
                        format!(" It is told these roles: {}.", listed(roles.iter().map(|role| named(role))))
                    }
                    _ => " It is told no role, because none was given.".to_owned(),
                };
                keeper(format!("If {app} does not let them in, look in its own log at that time.{roles}"))
            }
            Cause::NameOfSomeoneElse | Cause::AddressNeeded | Cause::ToldTooMuch => {
                Some(self.fix_kept_out(cause, attempt))
            }
            Cause::NotFetched => keeper(format!(
                "Look in the log of {app} at that time. Most often its server cannot reach Hallkeep: from there, open {}/.well-known/openid-configuration. {again}",
                self.issuer
            )),
        }
    }

    fn is_anothers(&self) -> bool {
        let app = self.found.app.as_ref();
        app.is_some_and(|app| matches!(app.state, AppState::OfAnother))
    }

    fn fix_refused(&self, reason: &Reason, attempt: Option<&Attempted>) -> Fix {
        let (app, the_app, them) = (self.app(), self.the_app(), self.them());
        match reason {
            Reason::Disabled => elsewhere(
                WhoFixes::Operator,
                format!("Only whoever runs this Hallkeep can enable {them} again."),
            ),
            Reason::AppOff => match self.found.app.as_ref().map(|app| &app.state) {
                Some(AppState::Own(_)) => self.admin(
                    Permission::ManageApps,
                    format!("Turn {app} on. Someone turned it off, and the audit log says who."),
                    self.change_app(json!({ "enabled": true })),
                ),
                Some(AppState::OfAnother) => elsewhere(
                    WhoFixes::OtherOrganization,
                    format!("Ask the organization that {app} belongs to to turn it on."),
                ),
                Some(AppState::Removed(now)) => self.fix_now(InTheWay::Removed(now.as_ref())),
                Some(AppState::Gone) | None => self.fix_now(InTheWay::Gone),
            },
            Reason::NotAMember => self.fix_closed(),
            Reason::Ended => elsewhere(
                WhoFixes::Admin,
                format!(
                    "If {them} should be here, invite them again, with \"POST {}/invitations\" and their address.",
                    self.at()
                ),
            ),
            Reason::NoAccess => {
                let person = self.found.person.as_ref().map(|person| person.id.as_uuid());
                self.admin(
                    Permission::ManageAccess,
                    "Give them access, as here, or put them in a group that has it.".to_owned(),
                    vec![self.request(
                        "POST",
                        "/access",
                        Some(json!({ "app": self.app_name(), "person": person })),
                    )],
                )
            }
            Reason::ProofMissing(_) if self.nobody_gets_in() => {
                let usual = Rules::default();
                let rules = json!({
                    "methods": usual.methods, "second_step": usual.second_step,
                    "idle_minutes": usual.idle_minutes, "longest_hours": usual.longest_hours,
                });
                self.admin(
                    Permission::ChangeOrganization,
                    format!("Set rules that can be met. These are the usual ones, and \"GET {}/rules\" says what is wrong with the ones there are.", self.at()),
                    vec![self.request("PATCH", "/rules", Some(rules))],
                )
            }
            Reason::ProofMissing(missing) => {
                let detail = match &self.missing_now(missing) {
                    Missing::SignIn => {
                        let (again, nothing_is_wrong) = self.sign_in_again(attempt);
                        again + nothing_is_wrong
                    }
                    Missing::AnotherWay => format!(
                        "Open {app} again, choose to sign in as someone else, and use a passkey or a password of your own."
                    ),
                    Missing::Method(ways) => format!(
                        "Open {app} again, choose to sign in as someone else, and use {}.",
                        either(ways.iter().map(|way| way_in(*way)))
                    ),
                    Missing::SecondStep => format!(
                        "{the_app} opens after a second step: open it again and use an authenticator app or a recovery code, or sign in with a passkey, which needs no second step."
                    ),
                };
                elsewhere(WhoFixes::Person, detail)
            }
        }
    }

    /// The same by the rules that there are now, which can be others than those that it was held against.
    fn missing_now(&self, then: &Missing) -> Missing {
        let Some(now) = &self.found.rules else {
            return then.clone();
        };
        match then {
            Missing::Method(_) => Missing::Method(now.methods.clone()),
            // Someone who had used a password or a code, which may count no more, or be enough.
            Missing::SecondStep
                if [Way::Password, Way::EmailCode]
                    .iter()
                    .all(|way| !now.methods.contains(way)) =>
            {
                Missing::Method(now.methods.clone())
            }
            Missing::SecondStep if !now.second_step => Missing::SignIn,
            Missing::SecondStep | Missing::SignIn | Missing::AnotherWay => then.clone(),
        }
    }

    /// The app is not open to whoever came.
    fn fix_closed(&self) -> Fix {
        let app = self.app();
        let Some(own) = self.own_app() else {
            return elsewhere(
                WhoFixes::OtherOrganization,
                format!("Ask the organization that {app} belongs to to offer it to this one."),
            );
        };
        let offers = format!("/apps/{}/offers", named(&own.name));
        if self.found.person.is_none() {
            let to = FillIn {
                name: "to",
                detail: "The id of the organization that the person belongs to. \"GET /api/v1/me\" shows it to someone there.",
            };
            let offer = RequestShown {
                fill_in: vec![to],
                ..self.request("POST", &offers, Some(json!({ "to": "{to}" })))
            };
            return self.admin(
                Permission::ManageApps,
                format!("Only if they should be let in: invite them to an organization that {app} is open to, or offer {app} to the one they belong to, which has to accept it."),
                vec![offer],
            );
        }
        let offer = FillIn {
            name: "offer",
            detail: "The \"id\" in the answer to the request before.",
        };
        self.admin(
            Permission::ManageApps,
            format!("Open {app} to this organization: offer it, then accept the offer."),
            vec![
                self.request(
                    "POST",
                    &offers,
                    Some(json!({ "to": self.by.organization().as_uuid() })),
                ),
                RequestShown {
                    fill_in: vec![offer],
                    ..self.request("POST", "/offers/{offer}/accept", None)
                },
            ],
        )
    }

    fn fix_secret(&self, attempt: Option<&Attempted>) -> Fix {
        let app = self.app();
        if self.is_public() {
            return elsewhere(
                WhoFixes::AppKeeper,
                format!(
                    "Take the secret out of the settings of {app}. It was added as an app that cannot keep one, and sends its client_id alone."
                ),
            );
        }
        if let Some(last) = self.found.works {
            return elsewhere(
                WhoFixes::AppKeeper,
                format!(
                    "There is nothing to change here: {app} has shown the right secret{}, and a new one would stop it. If {app} did send this, copy the secret into its settings once more, in each of its parts. Only if nobody has it any more does it need a new one.",
                    when(last)
                ),
            );
        }
        let sent = attempt.and_then(sent).unwrap_or_default();
        let first = if sent == "no secret" {
            format!("Put the secret into the settings of {app}, where it goes with the client_id.")
        } else {
            format!(
                "Copy the secret into the settings of {app} once more, without a space or a line end."
            )
        };
        self.admin(
            Permission::ManageApps,
            format!("{first} Only if nobody has it, make a new one, as here. That stops the old one at once, and nobody gets into {app} until the new one is in its settings."),
            vec![self.request("POST", &format!("/apps/{}/secret", self.app_name()), None)],
        )
    }

    fn fix_pkce(&self) -> Fix {
        let app = self.app();
        if let Some(last) = self.found.works {
            return elsewhere(
                WhoFixes::AppKeeper,
                format!(
                    "There is nothing to change here: {app} has got people in with PKCE{}. If {app} did send this, turn on PKCE there again, with the method S256.",
                    when(last)
                ),
            );
        }
        let turn_on = format!("Turn on PKCE in {app}, with the method S256.");
        if self.own_oidc().is_none_or(|oidc| oidc.public) {
            return elsewhere(
                WhoFixes::AppKeeper,
                format!("{turn_on} An app without a secret cannot do without it."),
            );
        }
        self.admin(
            Permission::ManageApps,
            format!("{turn_on} Only if it has no such setting, let it do without, as here. That takes away what protects a code that somebody else gets hold of on its way, and leaves the secret of {app} alone to do it."),
            self.change_app(json!({ "oidc": { "pkce_required": false } })),
        )
    }

    /// An address is changed in the app itself, unless it is another one of the same app.
    /// An address that a front check brings, and that nobody can put in the list.
    fn fix_front_check(&self) -> Fix {
        let app = self.app();
        let now = self
            .own_oidc()
            .and_then(|oidc| oidc.front_check_address.as_deref());
        match now {
            Some(now) => elsewhere(
                WhoFixes::Person,
                format!(
                    "Open {app} anew at the place that its front check has now, and not by an old link or a page that was left open. People come back from signing in to {}.",
                    named(now)
                ),
            ),
            None => elsewhere(
                WhoFixes::AppKeeper,
                format!(
                    "{} has no front check, and only one can bring this address. If it is to have one: \"hallkeep front-check add {} --host ...\".",
                    self.the_app(),
                    self.app_name()
                ),
            ),
        }
    }

    /// `listed` are those that can be changed under the name `field`.
    fn fix_address(
        &self,
        attempt: Option<&Attempted>,
        field: &str,
        listed: fn(&OidcConnection) -> &Vec<String>,
    ) -> Fix {
        let app = self.app();
        let public = self.is_public();
        let listed = self.own_oidc().map(listed);
        let has = match self.own_oidc().filter(|_| field == REDIRECT) {
            Some(oidc) => Some(all_redirects(oidc)),
            None => listed.cloned(),
        };
        let has = has.as_deref();
        if let Some(like) = has.and_then(|has| added_since(attempt?, has)) {
            return elsewhere(
                WhoFixes::Person,
                format!(
                    "Open {app} again. An address like the one that was sent was added since: {}. Whether it is the very same cannot be told, because not all of what was sent is kept.",
                    named(like)
                ),
            );
        }
        let Some(compared) = self.compared(attempt) else {
            let has = has.filter(|has| !has.is_empty());
            return elsewhere(
                WhoFixes::AppKeeper,
                match has {
                    Some(has) => format!(
                        "Set the address to return to in {app} to {}.",
                        either(has.iter().map(|one| named(one)))
                    ),
                    None => format!(
                        "{} has no such address here. If the one that it sent is its own, change the app and give that one.",
                        self.the_app()
                    ),
                },
            );
        };
        let first = format!(
            "Set the address in {app} to {}, letter for letter.",
            named(&compared.registered)
        );
        let add = format!(
            "send it as \"{field}\" with \"PATCH {at}/apps/{name}\", together with every one that is there now, which \"GET {at}/apps/{name}\" shows. What is sent takes the place of all of them, and one that is left out stops working.",
            at = self.at(),
            name = self.app_name()
        );
        if let Some(last) = self.found.works.filter(|_| field == REDIRECT) {
            return elsewhere(
                WhoFixes::AppKeeper,
                format!(
                    "{} gets people in with an address that it has here{}, and the one that was sent is not among those. If {app} did send it by mistake, set the address there to {}, letter for letter. Only if {app} is to be reached at the one that was sent as well, look at that twice, because whoever answers there can sign in to {app} as your people. Then {add}",
                    self.the_app(),
                    when(last),
                    named(&compared.registered)
                ),
            );
        }
        let is_elsewhere = |one: &Difference| matches!(one.what, Differs::Host | Differs::Port);
        let is_elsewhere = compared.differences.iter().any(is_elsewhere);
        let is_added = listed.filter(|_| compared.is_at_the_same_place());
        let with_it =
            is_added.map(|has| [has.as_slice(), &[to_register(&compared.sent, public)]].concat());
        // Only what the API takes, or there would be a command that cannot work.
        let with_it = with_it.filter(|all| {
            let all = json!(all);
            match field {
                REDIRECT => rules::redirect_addresses(&all, public).is_ok(),
                _ => rules::addresses(&all, public).is_ok(),
            }
        });
        if let Some(all) = with_it {
            return self.admin(
                Permission::ManageApps,
                format!(
                    "{first} Only if {app} is meant to be reached at the one that it sent, let it have that one too, as here: people are sent there with a code that signs them in."
                ),
                self.change_app(json!({ "oidc": { field: all } })),
            );
        }
        let detail = if is_elsewhere {
            format!(
                "{first} If {app} is at the other place too, look at that address twice: whoever answers there can sign in to {app} as your people. Then {add}"
            )
        } else if compared.sent.contains(LEFT_OUT) {
            format!(
                "{first} If the one that it sent is right, take it from the settings of {app}, where it is whole, and {add}"
            )
        } else {
            first
        };
        elsewhere(WhoFixes::AppKeeper, detail)
    }

    fn app_name(&self) -> String {
        let app = self.found.app.as_ref();
        app.map_or_else(String::new, |app| named(&app.name.name))
    }

    /// Where the routes of the organization begin.
    fn at(&self) -> String {
        format!("/api/v1/organizations/{}", self.organization)
    }

    fn request(&self, method: &'static str, path: &str, body: Option<Value>) -> RequestShown {
        RequestShown {
            method,
            path: format!("{}{path}", self.at()),
            body,
            fill_in: Vec::new(),
        }
    }

    fn change_app(&self, body: Value) -> Vec<RequestShown> {
        vec![self.request("PATCH", &format!("/apps/{}", self.app_name()), Some(body))]
    }

    /// Something that takes a permission here. Whoever does not have it is told who does.
    fn admin(&self, needs: Permission, detail: String, requests: Vec<RequestShown>) -> Fix {
        let yours = self.by.may(needs);
        let detail = if yours {
            detail
        } else {
            let roles = Role::ALL.into_iter().filter(|role| role.may(needs));
            format!(
                "{detail} Your role here is {}, which may not do this. Ask someone who is {}.",
                self.by.role().as_str(),
                either(roles.map(Role::as_str))
            )
        };
        Fix {
            detail,
            who: WhoFixes::Admin,
            yours,
            requests,
        }
    }

    /// Each step on the way in, and the one after it where it stopped.
    fn steps(
        &self,
        attempt: Option<&Attempted>,
        cause: &Cause,
        stopped: Option<SignInStep>,
        why: &str,
    ) -> Vec<StepShown> {
        let shown = SignInStep::ALL
            .into_iter()
            .filter(|step| step.is_on_the_way_in() || stopped == Some(*step));
        shown
            .map(|step| {
                let (state, detail) = if stopped == Some(step) {
                    (State::Stopped, why.to_owned())
                } else if stopped.is_some_and(|stopped| stopped < step) {
                    (State::NotReached, String::new())
                } else {
                    self.step(step, attempt, cause)
                };
                let detail = if detail.is_empty() {
                    self.not_known(step, self.is_saml(attempt))
                } else {
                    detail
                };
                StepShown {
                    step: step.into(),
                    state,
                    detail,
                }
            })
            .collect()
    }

    /// A step before the one where it stopped. Nothing is said of what was not looked at.
    fn step(
        &self,
        step: SignInStep,
        attempt: Option<&Attempted>,
        cause: &Cause,
    ) -> (State, String) {
        let app = self.app();
        let own = attempt.filter(|attempt| !is_of_another_app(attempt));
        let opened = own.and_then(|attempt| attempt.opened.as_ref());
        // The decision was asked, and got as far as this.
        let was_decided = opened.is_some()
            || matches!(
                cause,
                Cause::Refused(_)
                    | Cause::Request(RequestFault::WayOfSignIn, _)
                    | Cause::NameOfSomeoneElse
                    | Cause::AddressNeeded
                    | Cause::ToldTooMuch
            );
        let done = |detail: String| (State::Done, detail);
        let unknown = (State::Unknown, String::new());
        match step {
            SignInStep::Request if attempt.is_none() => unknown,
            // What came to another address than that for signing in came from the app or from anybody, and
            // does not say that a person was ever sent here.
            SignInStep::Request if !self.has_come(attempt, was_decided) => unknown,
            SignInStep::Request => done(format!("{} sent them to Hallkeep.", self.the_app())),
            SignInStep::SignedIn => match opened.map(|(_, with)| with) {
                Some(with) if !with.is_empty() => done(format!(
                    "They signed in with {}.",
                    listed(with.iter().map(proof))
                )),
                _ if own.is_some() && (was_decided || self.found.person.is_some()) => {
                    done("They were signed in to Hallkeep.".to_owned())
                }
                _ => unknown,
            },
            SignInStep::App if was_decided || attempt.is_none() => {
                done(format!("{} is turned on.", self.the_app()))
            }
            SignInStep::Membership if was_decided || attempt.is_none() => done(format!(
                "They belong to an organization that {app} is open to."
            )),
            SignInStep::Access if was_decided || attempt.is_none() => {
                done(format!("They have access to {app}."))
            }
            SignInStep::Rules if was_decided => {
                done("How they signed in is enough for the organization.".to_owned())
            }
            SignInStep::Answered if opened.is_some() && self.is_saml(attempt) => done(format!(
                "Hallkeep sent them to {app} with an answer that says who they are."
            )),
            SignInStep::Answered if opened.is_some() => {
                done(format!("Hallkeep sent them back to {app} with a code."))
            }
            SignInStep::Fetched if self.is_saml(attempt) && opened.is_some() => unknown,
            SignInStep::Fetched if own.is_none() && attempt.is_some() => unknown,
            SignInStep::Fetched => match attempt.map(|attempt| attempt.fetched) {
                Some(Fetched::Yes) => done(format!(
                    "{} exchanged the code for its tokens.",
                    self.the_app()
                )),
                Some(Fetched::NotYet) => (
                    State::NotReached,
                    format!(
                        "{} has not come for its tokens yet. It has a minute.",
                        self.the_app()
                    ),
                ),
                None => (State::NotReached, String::new()),
                Some(Fetched::Never | Fetched::NotKnown) => unknown,
            },
            SignInStep::Answered if attempt.is_none() => (State::NotReached, String::new()),
            SignInStep::App
            | SignInStep::Membership
            | SignInStep::Access
            | SignInStep::Rules
            | SignInStep::Answered
            | SignInStep::Renewed
            | SignInStep::SignedOut => unknown,
        }
    }

    /// Whether a person is known to have come by the app.
    fn has_come(&self, attempt: Option<&Attempted>, was_decided: bool) -> bool {
        let at_sign_in = |one: &Attempted| match &one.event {
            Event::AppRequestRefused { asked_at, .. } => {
                matches!(asked_at, None | Some(AskedAt::SignIn))
            }
            _ => true,
        };
        was_decided || self.found.person.is_some() || attempt.is_some_and(at_sign_in)
    }

    /// What a step would tell, for one that was not reached or is not known.
    fn not_known(&self, step: SignInStep, by_saml: bool) -> String {
        let app = self.app();
        match step {
            SignInStep::Answered if by_saml => {
                format!("Hallkeep sends them to {app} with an answer that says who they are.")
            }
            SignInStep::Fetched if by_saml => {
                "The app has all that it is told in the answer, and fetches nothing. Whether it took the answer is not known here.".to_owned()
            }
            SignInStep::Request => format!("What {app} asks for."),
            SignInStep::SignedIn => "Who signs in, and how.".to_owned(),
            SignInStep::App => format!("Whether {app} is turned on."),
            SignInStep::Membership => {
                format!("Whether they belong to an organization that {app} is open to.")
            }
            SignInStep::Access => format!("Whether they have access to {app}."),
            SignInStep::Rules => {
                "Whether how they signed in is enough for the organization.".to_owned()
            }
            SignInStep::Answered => format!("Hallkeep sends them back to {app} with a code."),
            SignInStep::Fetched => format!("{} exchanges the code for its tokens.", self.the_app()),
            SignInStep::Renewed => format!("{} uses a token that it has.", self.the_app()),
            SignInStep::SignedOut => format!("{} sends them to sign out.", self.the_app()),
        }
    }

    /// Whether the app has its tokens and may still not know who came, for all that can be seen from here: it
    /// asked for the name or the address, never came to userinfo, and is not set to get them in the ID token.
    /// It can also have no need of them, which nobody here can know.
    fn may_miss_the_profile(&self, attempt: &Attempted) -> bool {
        let (Some(app), Event::AppOpened { scopes, .. }) = (&self.found.app, &attempt.event) else {
            return false;
        };
        let AppState::Own(app) = &app.state else {
            return false;
        };
        let asks = scopes.iter().any(|one| one == "profile" || one == "email");
        asks && app.oidc().is_some_and(|oidc| !oidc.profile_in_id_token)
            && attempt.fetched == Fetched::Yes
            && attempt.asked_userinfo == Some(false)
    }

    fn notes(&self, by_reference: bool, attempt: Option<&Attempted>, cause: &Cause) -> Vec<Note> {
        let mut notes = Vec::new();
        let app = self.app();
        let link = |one: &Attempted| match &one.reference {
            Some(reference) => format!(
                "\"GET {}/explanation?reference={reference}\" explains it.",
                self.at()
            ),
            None => String::new(),
        };
        if self.found.person.is_none()
            && let Some(attempt) = attempt
        {
            // The owner of an app is told that it turned someone away, and neither whom nor through which
            // organization they would have come.
            let untold = match &attempt.event {
                Event::AppRefused { .. } => Some((
                    "Who it was is not told, because they were turned away before it was looked at where they belong.",
                    format!(
                        "If you know who it was, ask about them: \"GET {}/explanation?person=PERSON&app={}\".",
                        self.at(),
                        self.app_name()
                    ),
                )),
                Event::RefreshReplayed { .. }
                | Event::AppRequestRefused {
                    sign_in: Some(_), ..
                } => Some((
                    "They came through another organization, so it is not told who they are.",
                    "Its admins find them under the same reference.".to_owned(),
                )),
                _ => None,
            };
            notes.extend(untold.map(|(detail, fix)| Note::new("person_not_told", detail, fix)));
        }
        if let Some(attempt) = attempt
            && self.could_be_anyones(attempt)
            && !self.is_mended(cause, Some(attempt))
        {
            let is_from_a_browser = cause.step().is_none_or(|step| {
                matches!(
                    step,
                    SignInStep::Request | SignInStep::Rules | SignInStep::SignedOut
                )
            });
            let mut detail = match &self.found.person {
                None => format!(
                    "It is not known who sent this. Anyone can send such a request in the name of {app}, so it need not be its own."
                ),
                Some(person) if is_from_a_browser => format!(
                    "This came with the browser of {}. That does not say that {app} sent them: a link on any page can ask for this in its name.",
                    named(&person.name)
                ),
                Some(person) => format!(
                    "This came with something that was given out for {}. Whoever has that can send it in the name of {app}, and so can they, so it need not be its own.",
                    named(&person.name)
                ),
            };
            // For these the fix says it.
            let is_said = matches!(
                cause,
                Cause::Request(
                    RequestFault::AppNotProven
                        | RequestFault::RedirectAddress
                        | RequestFault::PkceMissing,
                    _
                )
            );
            if let Some(last) = self.found.works.filter(|_| !is_said) {
                detail.push_str(&format!(
                    " {} gets people in as it is set now{}.",
                    self.the_app(),
                    when(last)
                ));
            }
            let answered = self.is_answered();
            if let Some(answered) =
                answered.filter(|_| !saml::fault(Some(attempt)).is_some_and(Self::is_said))
            {
                detail.push_str(&format!(" {answered}."));
            }
            notes.push(Note::new(
                "sender_not_known",
                detail,
                format!("Before you change anything, open {app} yourself and see whether the same happens."),
            ));
        }
        if self
            .compared(attempt)
            .is_some_and(|compared| compared.sent.contains(LEFT_OUT))
        {
            notes.push(Note::new(
                "left_out",
                "Where the address that was sent has \"...\", something was left out that could be a secret.",
                format!("The settings of {app} have all of it."),
            ));
        }
        if let Some(attempt) = attempt
            && *cause == Cause::Opened
            && self.may_miss_the_profile(attempt)
        {
            notes.push(Note::new(
                "userinfo_not_asked",
                format!(
                    "{} got its tokens and has not asked userinfo so far, which is where Hallkeep tells the name and the address.",
                    self.the_app()
                ),
                format!(
                    "Only if {app} says that it has no name or no address for them: some apps read these in the ID token alone. Then try the setting \"profile_in_id_token\", which \"PATCH {}/apps/{}\" changes, and let them sign in again.",
                    self.at(),
                    self.app_name()
                ),
            ));
        }
        if by_reference {
            return notes;
        }
        let is_told = |one: &Attempted| attempt.is_some_and(|told| std::ptr::eq(told, one));
        let last = self.found.attempt.as_ref().filter(|one| !is_told(one));
        if let Some(last) = last
            && let Some(cause) = Cause::of(&last.event, last.fetched)
        {
            notes.push(Note::new(
                "last_sign_in",
                match cause {
                    Cause::Opened => format!(
                        "The last time that {} came, {app} opened: {}.",
                        self.them(),
                        at(last.at)
                    ),
                    _ => format!(
                        "The last time that {} came, at {}, something else was wrong ({}).",
                        self.them(),
                        at(last.at),
                        cause.code()
                    ),
                },
                link(last),
            ));
        }
        if let Some(one) = &self.found.of_nobody
            && let Some(cause) = Cause::of(&one.event, one.fetched)
            && !self.is_mended(&cause, Some(one))
            && self.works_since(Some(one)).is_none()
            && could_stop_anyone(&cause)
        {
            notes.push(Note::new(
                "app_turned_away",
                format!(
                    "{} has also been turned away without it being known who came, at {} ({}).{}",
                    self.the_app(),
                    at(one.at),
                    cause.code(),
                    if self.could_be_anyones(one) {
                        " Anyone can send such a request in its name."
                    } else {
                        ""
                    }
                ),
                link(one),
            ));
        }
        if *cause == Cause::Opened {
            // An organization is not told that someone is disabled everywhere (ADR 0002).
            notes.push(Note::new(
                "not_seen_from_here",
                "What happens before they are signed in is not in this organization's log, and neither is whether they are disabled in the whole Hallkeep.",
                "If they were shown a page that says no, ask for the reference on it, and what it says.",
            ));
        }
        notes
    }

    /// Whether somebody else than the app can have written this request, whoever brought it. All that is
    /// in an address can be in a link on any page, and at the other places only the secret of the app
    /// shows that it is the app. One without a secret shows nothing of itself.
    fn could_be_anyones(&self, attempt: &Attempted) -> bool {
        let Event::AppRequestRefused { why, asked_at, .. } = &attempt.event else {
            return false;
        };
        match why {
            RequestFault::AppUnknown
            | RequestFault::AppNotProven
            | RequestFault::RedirectAddress
            | RequestFault::Unreadable
            | RequestFault::Scope
            | RequestFault::PkceMissing
            | RequestFault::PkceMethod
            | RequestFault::SomeoneElse
            | RequestFault::WayOfSignIn
            | RequestFault::SignOutAddress
            | RequestFault::SignOutHint => true,
            RequestFault::NotSupported => {
                matches!(asked_at, None | Some(AskedAt::SignIn)) || self.is_public()
            }
            RequestFault::CodeUnknown
            | RequestFault::CodeOfAnotherApp
            | RequestFault::CodeExpired
            | RequestFault::CodeUsed
            | RequestFault::CodeOver
            | RequestFault::CodeRedirectAddress
            | RequestFault::VerifierWrong
            | RequestFault::VerifierNotExpected
            | RequestFault::RefreshNotAllowed
            | RequestFault::RefreshUnknown
            | RequestFault::RefreshOfAnotherApp
            | RequestFault::RefreshExpired
            | RequestFault::RefreshOver
            | RequestFault::RefreshScope
            | RequestFault::TokenOfAnotherApp => self.is_public(),
        }
    }
}

/// The field of an app's settings with the addresses that people come back to from signing in.
const REDIRECT: &str = "redirect_addresses";

/// Whether it is the app that has to do something else, whoever comes. The rest is between the person and
/// the organization, and what is to be done about it is what stands in the way now.
fn is_the_apps(cause: &Cause, attempt: Option<&Attempted>) -> bool {
    match cause {
        Cause::Refused(_)
        | Cause::Opened
        | Cause::NameOfSomeoneElse
        | Cause::AddressNeeded
        | Cause::ToldTooMuch => false,
        Cause::Replayed | Cause::NotFetched => true,
        Cause::Request(why, _) => match why {
            RequestFault::SomeoneElse
            | RequestFault::WayOfSignIn
            | RequestFault::RefreshExpired => false,
            RequestFault::CodeOver | RequestFault::RefreshOver => {
                match attempt.and_then(|attempt| attempt.ended) {
                    Some((_, EndedBy::TokenTwice | EndedBy::Code(_))) => true,
                    Some((
                        _,
                        EndedBy::SignedOut
                        | EndedBy::AppOff
                        | EndedBy::MembershipEnded
                        | EndedBy::AccessTaken,
                    ))
                    | None => false,
                }
            }
            RequestFault::AppUnknown
            | RequestFault::AppNotProven
            | RequestFault::RedirectAddress
            | RequestFault::Unreadable
            | RequestFault::NotSupported
            | RequestFault::Scope
            | RequestFault::PkceMissing
            | RequestFault::PkceMethod
            | RequestFault::CodeUnknown
            | RequestFault::CodeOfAnotherApp
            | RequestFault::CodeExpired
            | RequestFault::CodeUsed
            | RequestFault::CodeRedirectAddress
            | RequestFault::VerifierWrong
            | RequestFault::VerifierNotExpected
            | RequestFault::RefreshNotAllowed
            | RequestFault::RefreshUnknown
            | RequestFault::RefreshOfAnotherApp
            | RequestFault::RefreshScope
            | RequestFault::TokenOfAnotherApp
            | RequestFault::SignOutAddress
            | RequestFault::SignOutHint => true,
        },
    }
}

/// Everywhere that people may come back to: beside the list, where its front check takes them.
fn all_redirects(oidc: &OidcConnection) -> Vec<String> {
    let listed = oidc.redirect_addresses.iter();
    listed.chain(&oidc.front_check_address).cloned().collect()
}

/// An address that the app has now and did not have then, which can be the one that it sent. Only for one
/// of which not everything is kept: any other is either there or it is not.
fn added_since<'a>(attempt: &Attempted, has: &'a [String]) -> Option<&'a String> {
    let Event::AppRequestRefused { allowed, .. } = &attempt.event else {
        return None;
    };
    let sent = sent(attempt).filter(|sent| !is_as_sent(sent))?;
    let mut added = has.iter().filter(|one| !allowed.contains(one));
    added.find(|one| could_be(sent, one))
}

/// Something that is not done with a request here, or not by whoever asks.
fn elsewhere(who: WhoFixes, detail: impl Into<String>) -> Fix {
    Fix {
        detail: detail.into(),
        who,
        yours: false,
        requests: Vec::new(),
    }
}

/// Whether the sign-in that it is about was one to another app, whose code or token this one sent.
/// Whether it can be what somebody met who was told no and is not known. What was wrong with one code or
/// one token stops nobody else.
fn could_stop_anyone(cause: &Cause) -> bool {
    match cause {
        Cause::Refused(_) | Cause::Opened | Cause::NotFetched => true,
        // Between the app and one person.
        Cause::Replayed | Cause::NameOfSomeoneElse | Cause::AddressNeeded | Cause::ToldTooMuch => {
            false
        }
        Cause::Request(why, _) => match why {
            RequestFault::AppUnknown
            | RequestFault::AppNotProven
            | RequestFault::RedirectAddress
            | RequestFault::Unreadable
            | RequestFault::NotSupported
            | RequestFault::Scope
            | RequestFault::PkceMissing
            | RequestFault::PkceMethod
            | RequestFault::SomeoneElse
            | RequestFault::WayOfSignIn
            | RequestFault::CodeRedirectAddress
            | RequestFault::VerifierWrong
            | RequestFault::VerifierNotExpected
            | RequestFault::RefreshNotAllowed => true,
            RequestFault::CodeUnknown
            | RequestFault::CodeOfAnotherApp
            | RequestFault::CodeExpired
            | RequestFault::CodeUsed
            | RequestFault::CodeOver
            | RequestFault::RefreshUnknown
            | RequestFault::RefreshOfAnotherApp
            | RequestFault::RefreshExpired
            | RequestFault::RefreshOver
            | RequestFault::RefreshScope
            | RequestFault::TokenOfAnotherApp
            | RequestFault::SignOutAddress
            | RequestFault::SignOutHint => false,
        },
    }
}

fn is_of_another_app(attempt: &Attempted) -> bool {
    matches!(
        attempt.event,
        Event::AppRequestRefused {
            why: RequestFault::CodeOfAnotherApp
                | RequestFault::RefreshOfAnotherApp
                | RequestFault::TokenOfAnotherApp,
            ..
        }
    )
}

/// What the app sent that was wrong, when it sent something.
fn sent(attempt: &Attempted) -> Option<&str> {
    match &attempt.event {
        Event::AppRequestRefused { sent, .. } => sent.as_deref().filter(|sent| !sent.is_empty()),
        _ => None,
    }
}

/// To the minute, in UTC.
fn at(time: OffsetDateTime) -> String {
    let time = time.to_offset(time::UtcOffset::UTC);
    let (hour, minute) = (time.hour(), time.minute());
    format!("{} {hour:02}:{minute:02} UTC", time.date())
}

/// After what is said of an app that works.
fn when(works: Works) -> String {
    match works {
        Works::At(time) => format!(", last at {}", at(time)),
        Works::ForOthers => String::new(),
    }
}

/// `a, b and c`.
fn listed(all: impl Iterator<Item = impl Into<String>>) -> String {
    with_word(all, "and")
}

/// `a, b or c`.
fn either(all: impl Iterator<Item = impl Into<String>>) -> String {
    with_word(all, "or")
}

fn with_word(all: impl Iterator<Item = impl Into<String>>, word: &str) -> String {
    let all: BTreeSet<String> = all.map(Into::into).collect();
    let mut all: Vec<_> = all.into_iter().collect();
    let last = all.pop().unwrap_or_else(|| "nothing".to_owned());
    if all.is_empty() {
        last
    } else {
        format!("{} {word} {last}", all.join(", "))
    }
}

impl From<Compared> for ComparedShown {
    fn from(compared: Compared) -> Self {
        let differences = compared.differences.into_iter();
        Self {
            sent: compared.sent,
            registered: compared.registered,
            differences: differences
                .map(|one| DifferenceShown {
                    detail: one.detail(),
                    what: one.what,
                    sent: one.sent,
                    registered: one.registered,
                })
                .collect(),
        }
    }
}
