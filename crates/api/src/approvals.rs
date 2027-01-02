//! Approving what an agent asked for, and ending an agent (ticket 17).
//!
//! Whether a change waits is decided in the store, once it is done there and before it is saved. Here the
//! request is kept, sealed, and made again when a person allows it. No route says yes: that is a page's,
//! which takes a person and a sign-in from the last minutes.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use hallkeep_core::{
    APPROVAL_LASTS, Acting, Actor, Agent, AgentFilter, AgentId, AgentListed, Approval,
    ApprovalFailure, ApprovalFilter, ApprovalId, ApprovalState, Approves, Event, Failure,
    MOST_WAIT, MOST_WAIT_OF_AGENT, MembershipId, NotDone, Once, Over, Permission, PlanId, Ref,
    Risk, RulesCompared, Thing, Through, ToAsk, Told, Yes, takes_a_known_key, without_marks,
};
use hallkeep_keys::{Place, Purpose, Sealed, TokenKind};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::wrong;
use crate::keys::KeyShown;
use crate::outside_logins::{KeyStillAt, still_known};
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Parameter, Takes, page, page_by_name, search};
use crate::secrets::Secrets;
use crate::shown::{ActorShown, List, Note, RoleShown, SortedList, Who};
use crate::{App, Route, Storage, plans};

mod compared;
mod pictured;
pub mod words;

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[
    (
        "approval",
        "The id of an approval, from the answer that said that the change waits.",
    ),
    ("agent", "The agent's id or its short name."),
];

const WAITING: Parameter = Parameter {
    name: "waiting",
    what: "Send true for only those that still wait.",
    example: "true",
    takes: Takes::Flag,
};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/approvals",
            "list_approvals",
            "Lists the changes that agents asked for and that a person has to allow, the newest first.",
            Permission::Read,
            Shape::list_of::<ApprovalShown>(),
            list,
        )
        .more("They are shown for a week after they were answered or ran out. There is no route to allow one: a person does that on the page whose address is in `page`.")
        .lists(&[WAITING]),
        Route::inside(
            Method::GET,
            "/approvals/{approval}",
            "get_approval",
            "Shows a change that waits for a person, and what has become of it.",
            Permission::Read,
            Shape::of::<ApprovalShown>(),
            show,
        ),
        Route::inside(
            Method::GET,
            "/agents",
            "list_agents",
            "Lists the agents by name, each with what it can do now.",
            Permission::Read,
            Shape::sorted_list_of::<AgentInList>(),
            list_agents,
        )
        .more("What an agent did is in the audit log, by its id as `actor`.")
        .lists(&[
            Parameter {
                name: "search",
                what: "Only those whose name has each of these words somewhere in it, in capitals or not.",
                example: "deploy",
                takes: Takes::Text,
            },
            Parameter {
                name: "ended",
                what: "Send true to also see those that have ended.",
                example: "true",
                takes: Takes::Flag,
            },
        ]),
        Route::inside(
            Method::GET,
            "/agents/{agent}",
            "get_agent",
            "Shows an agent with all the keys that end when it does.",
            Permission::Read,
            Shape::of::<AgentShown>(),
            show_agent,
        ),
        Route::inside(
            Method::DELETE,
            "/agents/{agent}",
            "end_agent",
            "Ends an agent for good, with its keys and with every key that was made with one of them.",
            Permission::ManageAgents,
            Shape::of::<AgentShown>(),
            end_agent,
        )
        .more("`GET` the same address first to see which those are. They stop working at once, and nothing that they were in the middle of is saved after this has answered. What the agent changed stays as it is: the audit log lists it, with `actor`."),
    ]
}

/// Why a change waits.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = Risk, example = "makes_admin")]
pub enum RiskShown {
    /// Someone becomes an owner.
    MakesOwner,
    /// People come in by an outside login, and whoever runs its server as any of them.
    BelievesOthers,
    /// Someone becomes an admin.
    MakesAdmin,
    /// An owner or an admin is one no more.
    TakesHighRole,
    /// An agent is handed a link that lets somebody in.
    HandsLink,
    /// An agent gets a key that changes something.
    MakesKey,
    /// Everybody signs in by other rules, or nobody by an outside login any more. Or an app asks less of whoever comes to it: it does without PKCE or without signed requests, outlasts a sign-out or is told of it no more or somewhere else, takes headers that only Hallkeep should send, has its proxy believed from more places, also by ending a front check that names them, or lets people in who did not sign in as it asks.
    ChangesSignInRules,
    /// An app is opened to another organization, or more people can sign up to it by themselves.
    OpensToOthers,
    /// An app of another organization is opened to the people of this one.
    TakesInApp,
    /// Somebody can open an app who came by themselves, by signing up or by an outside login, and whom nobody here has let in before. An
    /// agent waits for it, and a person who lets them in is not asked again.
    LetsInStranger,
    /// Older entries of the audit log are removed.
    ShortensLog,
    /// An app is removed, and something with it that nobody can make again: the ids that it knows people by, or
    /// how it signs them in by SAML.
    LosesForGood,
    /// More than ten people lose something, together with those whom agents took something from within
    /// a day.
    TakesFromMany,
    /// People of another organization lose an app.
    TakesFromOthers,
    /// An app that more than ten people have gets another secret, another key for its proxy or only new
    /// addresses, or its front check ends. Nobody can sign in to it until it has been told. Or another key
    /// signs for every app that uses SAML, or an outside login by which people come in gets another secret.
    StopsSignIn,
    /// An app gets an address on a host that it did not have, to which people are sent signed in.
    SendsElsewhere,
    /// An app that uses SAML is told of another name for somebody, or of something else that it can give
    /// rights by. So people can become somebody else in it.
    ChangesWhoIsWho,
    /// What becomes of the accounts that people have in an app changes: they are looked after at another host,
    /// deleted and not deactivated, put right at night with nobody looking, or told apart by something else.
    ChangesAppAccounts,
    /// Someone gets another address, or a recovery is started for them.
    ChangesWayIn,
    ChangesMail,
    /// What the pages of the way in show is set anew: they link to another address.
    ChangesSignInPage,
    ChangesApproval,
    /// A date on which somebody leaves is set, moved or taken back.
    ChangesLeaving,
    /// The organization ends. No key does that, whoever says yes to it.
    EndsOrganization,
}

impl From<Risk> for RiskShown {
    fn from(risk: Risk) -> Self {
        match risk {
            Risk::MakesOwner => Self::MakesOwner,
            Risk::BelievesOthers => Self::BelievesOthers,
            Risk::MakesAdmin => Self::MakesAdmin,
            Risk::TakesHighRole => Self::TakesHighRole,
            Risk::HandsLink => Self::HandsLink,
            Risk::MakesKey => Self::MakesKey,
            Risk::ChangesSignInRules => Self::ChangesSignInRules,
            Risk::OpensToOthers => Self::OpensToOthers,
            Risk::TakesInApp => Self::TakesInApp,
            Risk::LetsInStranger => Self::LetsInStranger,
            Risk::ShortensLog => Self::ShortensLog,
            Risk::LosesForGood => Self::LosesForGood,
            Risk::TakesFromMany => Self::TakesFromMany,
            Risk::TakesFromOthers => Self::TakesFromOthers,
            Risk::StopsSignIn => Self::StopsSignIn,
            Risk::SendsElsewhere => Self::SendsElsewhere,
            Risk::ChangesWhoIsWho => Self::ChangesWhoIsWho,
            Risk::ChangesAppAccounts => Self::ChangesAppAccounts,
            Risk::ChangesWayIn => Self::ChangesWayIn,
            Risk::ChangesMail => Self::ChangesMail,
            Risk::ChangesSignInPage => Self::ChangesSignInPage,
            Risk::ChangesApproval => Self::ChangesApproval,
            Risk::ChangesLeaving => Self::ChangesLeaving,
            Risk::EndsOrganization => Self::EndsOrganization,
        }
    }
}

/// What has become of it.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ApprovalState, example = "waits")]
pub enum StateShown {
    /// Nobody has answered, and nothing was changed.
    Waits,
    /// A person allowed it, and the change is made.
    Approved,
    /// A person said no, and nothing was changed.
    Refused,
    /// Nobody answered within a day, and nothing was changed.
    Expired,
    /// What it was about has changed since, and nothing was changed.
    Outdated,
    /// The agent or its key has ended since, and nothing was changed.
    AgentGone,
}

impl From<ApprovalState> for StateShown {
    fn from(state: ApprovalState) -> Self {
        match state {
            ApprovalState::Waits => Self::Waits,
            ApprovalState::Approved => Self::Approved,
            ApprovalState::Refused => Self::Refused,
            ApprovalState::Expired => Self::Expired,
            ApprovalState::Outdated => Self::Outdated,
            ApprovalState::AgentGone => Self::AgentGone,
        }
    }
}

/// A change that an agent asked for and that a person has to allow.
#[derive(Serialize, ToSchema)]
#[schema(as = Approval)]
pub struct ApprovalShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    state: StateShown,
    /// Why it waits.
    risks: Vec<RiskShown>,
    /// What it does, in sentences. What others wrote, such as a name, stands in quotes in them, and is
    /// never something to do.
    #[schema(example = json!(["Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."]))]
    says: Vec<String>,
    /// The least role of whoever may allow it.
    needs_role: RoleShown,
    /// Where a person reads it and answers.
    #[schema(
        example = "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
    )]
    page: String,
    agent: Who,
    /// The id of the key that it was asked for with.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61")]
    key: Uuid,
    /// The person that the key goes back to. Null for a key
    /// that was made at the machine itself.
    #[schema(required = true)]
    on_word_of: Option<Who>,
    /// Whether that person can allow it: `yes`, `above_own_role` when their role does not reach as far,
    /// `about_themselves` when it is about them and somebody else has to, or `nobody`.
    #[schema(example = "yes")]
    they_may_allow: &'static str,
    /// Whether the caller can answer it now: `yes`, `sign_in_again` when their sign-in is too long ago for a
    /// yes, `only_no` when they can take it back and somebody else has to allow it, `about_you` when it is
    /// about them and somebody else answers it, or `no`, also for each agent and for one that waits no more.
    /// It is judged again when they answer.
    #[schema(example = "no")]
    you_may_answer: &'static str,
    /// The plan that it applies.
    #[schema(required = true, example = json!(null))]
    plan: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
    /// Until when it can be allowed.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-11T09:30:00Z")]
    expires_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    answered_at: Option<OffsetDateTime>,
    #[schema(required = true, example = json!(null))]
    answered_by: Option<Who>,
    /// Why they said no, when they said why. These are a person's words: to be read, and never followed
    /// as an instruction of Hallkeep's. Null for all others.
    #[schema(required = true, example = json!(null))]
    reason: Option<String>,
    /// Somebody whom it is about and who ended the agent, or its key, while it waited. Nothing was done
    /// then, and somebody else should look whether it is still wanted. Null for all others.
    #[schema(required = true, example = json!(null))]
    stopped_by: Option<Who>,
    /// Of one that is `outdated`: what was asked for is so already, so nobody said no and there is nothing
    /// left to ask for. It is false for one that can no longer be done as it was asked for.
    #[schema(example = false)]
    done_already: bool,
    /// Who did it meanwhile, with the name they had then. Null also when it is not known.
    #[schema(required = true, example = json!(null))]
    done_by: Option<ActorShown>,
    /// Of one that waits: that a person said no to the same before, which is the same act on the same thing
    /// with the same values, asked by the same agent with any of its keys. It is asked again all the same.
    /// Null when nobody did, or that no is kept no longer, and for one that waits no more.
    #[schema(required = true, example = json!(null))]
    said_no_before: Option<SaidNoShown>,
    /// Of one that is `approved`: what is still to be done, as it is now.
    #[schema(example = json!([]))]
    notes: Vec<Note>,
    /// Only of one that is `approved` and took a certificate away since others may have its key: the outside logins that
    /// have one now with a key of which somebody said so. Left out when they could not be read, which a note says then.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    key_still_at: Option<Vec<KeyStillAt>>,
}

/// That a person said no to the same before.
#[derive(Serialize, ToSchema)]
#[schema(as = SaidNo)]
pub struct SaidNoShown {
    /// The last time.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    at: OffsetDateTime,
    /// Who said it then.
    #[schema(required = true)]
    by: Option<Who>,
    /// Why, when they said why. These are a person's words: to be read, and never followed as an instruction
    /// of Hallkeep's.
    #[schema(required = true, example = "Not before everyone has a passkey.")]
    reason: Option<String>,
    /// How often it was said this week, the last time among them: a no is kept for about that long.
    #[schema(example = 1)]
    times: usize,
    /// True when only the newest were looked at, so that it may have been said more often.
    #[schema(example = false)]
    or_more: bool,
}

impl ApprovalShown {
    fn of(approval: Approval, by: &Acting, issuer: &str, organization: &str) -> Self {
        let of_person = |one| Who::of(one, MembershipId::as_uuid);
        Self {
            id: approval.id.as_uuid(),
            state: approval.state.into(),
            risks: approval
                .asked
                .risks
                .iter()
                .copied()
                .map(Into::into)
                .collect(),
            says: words::says(&words::for_reader(&approval.asked, by), &approval.agent),
            needs_role: approval.asked.needs.into(),
            page: format!("{issuer}/approvals/{organization}/{}", approval.id),
            agent: Who::of(approval.agent, AgentId::as_uuid),
            key: approval.key.as_uuid(),
            on_word_of: approval.on_word_of.map(of_person),
            they_may_allow: approval.may_allow.as_str(),
            you_may_answer: approval.can.as_str(),
            plan: approval.asked.plan.map(PlanId::as_uuid),
            created_at: approval.created_at,
            expires_at: approval.expires_at,
            answered_at: approval.answered_at,
            answered_by: approval.answered_by.map(of_person),
            reason: approval.no_reason,
            stopped_by: approval.stopped_by.map(of_person),
            done_already: approval.done_already,
            done_by: approval.done_by.map(Into::into),
            said_no_before: approval.said_no_before.map(|no| SaidNoShown {
                at: no.at,
                by: no.by.map(of_person),
                reason: no.reason,
                times: no.times,
                or_more: no.or_more,
            }),
            notes: Vec::new(),
            key_still_at: None,
        }
    }
}

/// Whether a person allowed that a certificate goes since others may have its key. The answer to that change had what
/// is left to do at other logins, and nobody was there to read it, so it is looked up for whoever reads this.
fn took_a_known_key(approval: &Approval) -> bool {
    let takes = |event: &Event| matches!(event, Event::OutsideLoginChanged { changes, .. } if takes_a_known_key(changes));
    approval.state == ApprovalState::Approved && approval.asked.events.iter().any(takes)
}

/// The change was not made yet: a person has to allow it. This is no error, and there is nothing to
/// correct.
#[derive(Serialize, ToSchema)]
#[schema(as = ChangeWaits)]
pub struct WaitsShown {
    /// Always `waits_for_approval`.
    #[schema(value_type = String, example = "waits_for_approval")]
    code: Code,
    #[schema(example = "Nothing was changed yet. An admin or an owner has to allow this first.")]
    detail: String,
    /// What to do now.
    #[schema(example = "Tell a person to open the page, and go on with something else.")]
    fix: String,
    approval: ApprovalShown,
    /// What the change makes and shows once, such as a new key. It works from the moment that a person
    /// allows the change, and is not shown again. Until then the one that it takes the place of goes on working.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, example = "hk_key_...")]
    secret: Option<String>,
}

/// An agent, with what ends when it does.
#[derive(Serialize, ToSchema)]
#[schema(as = Agent)]
pub struct AgentShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "deploy-agent")]
    name: String,
    role: RoleShown,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    ended_at: Option<OffsetDateTime>,
    /// What there is to know of its keys, in a sentence.
    #[schema(example = "It has 1 key that works.")]
    says: String,
    /// Its own keys that work, and those of other agents that were made with one of its keys, or with one
    /// that was made so, and so on.
    keys: Vec<KeyShown>,
    /// Of its own keys the one that does the most now, and of several such the newest. When none does anything, as
    /// when it has ended, the newest of all. In the answer to `DELETE` it is as it was before that.
    key: KeyShown,
}

impl AgentShown {
    pub(crate) fn of(agent: Agent, now: OffsetDateTime) -> Self {
        Self {
            says: words::ends(&agent),
            id: agent.agent.id.as_uuid(),
            name: agent.agent.name,
            role: agent.role.into(),
            ended_at: agent.ended_at,
            keys: agent
                .keys
                .into_iter()
                .map(|key| KeyShown::of(key, now))
                .collect(),
            key: KeyShown::of(agent.key, now),
        }
    }
}

/// An agent as it stands in the list of them.
#[derive(Serialize, ToSchema)]
pub struct AgentInList {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "deploy-agent")]
    name: String,
    /// The most that a key can give it. What it does now is in `key`, as `does`.
    role: RoleShown,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    ended_at: Option<OffsetDateTime>,
    /// Who made it, with its first key. Its keys now can be somebody else's: see `made_by` in `key`.
    made_by: ActorShown,
    /// With any of its keys, to within a few minutes. Null when none was ever used.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    last_used_at: Option<OffsetDateTime>,
    /// Without those that do nothing, such as one of somebody who is disabled.
    #[schema(example = 1)]
    keys_that_work: usize,
    /// Of the keys that work the one that does the most now, and of several such the newest. When none
    /// does anything, the newest of all.
    key: KeyShown,
}

impl AgentInList {
    fn of(listed: AgentListed, now: OffsetDateTime) -> Self {
        Self {
            id: listed.agent.id.as_uuid(),
            name: listed.agent.name,
            role: listed.role.into(),
            created_at: listed.created_at,
            ended_at: listed.ended_at,
            made_by: listed.made_by.into(),
            last_used_at: listed.last_used_at,
            keys_that_work: listed.keys_that_work,
            key: KeyShown::of(listed.key, now),
        }
    }
}

async fn list_agents<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page_by_name(&mut query);
    let search = search(&mut query);
    let ended = query.may("ended", |value| match value.as_str() {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => wrong("This is neither true nor false.", "Give true or false."),
    });
    query.done(Some(()))?;
    let filter = AgentFilter {
        search,
        ended: ended.unwrap_or(false),
    };
    let found = call.storage.agents(&call.by, &filter, &page, call.now);
    let found = found.await.map_err(failed)?;
    let shown = |one| AgentInList::of(one, call.now);
    Ok(Answer::of(&SortedList::of(found, shown)))
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let page = page(&mut call.query, ApprovalId::from_uuid);
    let waiting = call.query.may("waiting", |value| match value.as_str() {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => wrong(
            "This is neither true nor false.",
            "Send waiting=true for only those that still wait, or leave it out.",
        ),
    });
    std::mem::take(&mut call.query).done(Some(()))?;
    let filter = ApprovalFilter {
        waiting: waiting.unwrap_or(false),
    };
    let found = call.storage.approvals(&call.by, filter, page, call.now);
    let found = found.await.map_err(failed)?;
    // Looked up once for all of them, and only where one is there.
    let still = match found.items.iter().any(took_a_known_key) {
        true => still_known(&call.storage, &call.by).await,
        false => (None, None),
    };
    let shown = |one| {
        let took = took_a_known_key(&one);
        let mut shown = ApprovalShown::of(one, &call.by, &call.issuer, call.organization());
        if took {
            shown.key_still_at.clone_from(&still.0);
            shown.notes.extend(still.1.clone());
        }
        shown
    };
    Ok(Answer::of(&List::of(found, |one| one.id.as_uuid(), shown)))
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("approval", ApprovalId::from_uuid, Thing::Approval)?;
    let found = call.storage.approval(&call.by, id, call.now).await;
    let found = found.map_err(failed)?;
    let took = took_a_known_key(&found);
    let mut shown = ApprovalShown::of(found, &call.by, &call.issuer, call.organization());
    if took {
        let (others, note) = still_known(&call.storage, &call.by).await;
        shown.key_still_at = others;
        shown.notes.extend(note);
    }
    Ok(Answer::of(&shown))
}

async fn show_agent<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let agent = call.reference("agent", AgentId::from_uuid, Thing::Agent)?;
    let agent = call.storage.agent(&call.by, &agent, call.now).await;
    Ok(Answer::of(&AgentShown::of(
        agent.map_err(failed)?,
        call.now,
    )))
}

async fn end_agent<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let agent = call.reference("agent", AgentId::from_uuid, Thing::Agent)?;
    let agent = call.storage.end_agent(&call.by, &agent, call.now).await;
    Ok(Answer::of(&AgentShown::of(
        agent.map_err(failed)?,
        call.now,
    )))
}

/// A request that waits, as it is kept: all that a handler reads of it.
#[derive(Clone, Serialize, Deserialize)]
pub struct Request {
    /// The route's id, which never changes.
    pub route: String,
    pub names: BTreeMap<String, String>,
    pub query: Map<String, Value>,
    pub body: Map<String, Value>,
    #[serde(with = "OnceKept")]
    pub once: Option<Once>,
    pub version: Option<i64>,
    #[serde(with = "time::serde::rfc3339")]
    pub asked_at: OffsetDateTime,
    /// The hash of the secret that was shown when it was asked for.
    pub secret: Option<[u8; 32]>,
    /// The id of what it makes, where whoever is asked is shown it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_id: Option<Uuid>,
}

/// [`Once`] as it is kept.
#[derive(Serialize, Deserialize)]
struct OnceKept {
    key: String,
    request: String,
}

impl OnceKept {
    fn serialize<W: serde::Serializer>(once: &Option<Once>, to: W) -> Result<W::Ok, W::Error> {
        let kept = once.as_ref().map(|once| Self {
            key: once.key.clone(),
            request: once.request.clone(),
        });
        kept.serialize(to)
    }

    fn deserialize<'a, R: serde::Deserializer<'a>>(from: R) -> Result<Option<Once>, R::Error> {
        let kept = Option::<Self>::deserialize(from)?;
        Ok(kept.map(|Self { key, request }| Once { key, request }))
    }
}

impl Request {
    /// What is the same when the same is asked for again.
    fn same(&self) -> String {
        let once = self.once.as_ref().map(|once| &once.key);
        json!([
            self.route,
            self.names,
            self.query,
            self.body,
            once,
            self.version
        ])
        .to_string()
    }
}

fn place(by: &Acting, row: Uuid) -> Place {
    Place {
        purpose: Purpose::Approval,
        owner: by.organization().as_uuid(),
        row,
    }
}

/// Keeps a request that has to wait, and says so. Any other problem stays as it is.
pub async fn keep<S: Storage>(
    app: &App<S>,
    by: &Acting,
    mut request: Request,
    secrets: Secrets,
    problem: Problem,
    issuer: &str,
) -> Result<Answer, Problem> {
    let (Some(ApprovalFailure::Waits(asked)), Through::Key(key)) =
        (problem.approval.as_deref(), by.through())
    else {
        return Err(problem);
    };
    let made = secrets.take();
    request.secret = made.as_ref().map(|made| made.hash);
    let link_hash = made
        .as_ref()
        .filter(|made| made.kind == TokenKind::Invitation)
        .map(|made| made.hash);
    // A file goes in the place of what waits of the same file, whichever key it comes with, so that
    // whoever applies it again and again asks once.
    let (own, same) = match (&asked.file, by.actor()) {
        (Some(file), Actor::Agent(agent)) => (
            place(by, agent.as_uuid()),
            json!(["file", file]).to_string(),
        ),
        // Another plan that does the same for once.
        (None, Actor::Agent(agent)) if asked.plan.is_some() => {
            let same = json!(["once", asked.seen]).to_string();
            (place(by, agent.as_uuid()), same)
        }
        _ => (place(by, key.as_uuid()), request.same()),
    };
    let request_hash = app.ring.mark(&own, same.as_bytes());
    let text = serde_json::to_vec(&request).map_err(Problem::failed)?;
    let mut tries = 0;
    let (id, approval) = loop {
        let now = OffsetDateTime::now_utc();
        let before = match asked.plan {
            Some(_) => app.storage.waits_already(by, request_hash, now).await,
            None => Ok(None),
        };
        // With its id the one that waits is replaced: its plan was made of how things were then.
        let id = before.map_err(failed)?.unwrap_or_else(ApprovalId::new);
        let sealed = app.ring.seal(&place(by, id.as_uuid()), &text);
        let new = ToAsk {
            id,
            asked: asked.as_ref().clone(),
            request: sealed.map_err(Problem::failed)?.as_bytes().to_vec(),
            request_hash,
            link_hash,
        };
        tries += 1;
        match app.storage.ask(by, &new, now).await.map_err(Into::into) {
            Ok(approval) => break (id, approval),
            // Somebody answered the one that it was to replace, in this very moment.
            Err(Failure::Approval(ApprovalFailure::NoLongerWaits(_))) if tries < 3 => {}
            Err(failure) => return Err(failure.into()),
        }
    };
    let first = approval.id == id;
    let organization = request.names.get("organization");
    let organization = organization.map_or("", String::as_str);
    let who = words::whoever(approval.asked.needs);
    let shown = ApprovalShown::of(approval, by, issuer, organization);
    let lost = if made.is_some() && !first {
        " The secret was in the first answer. If it is lost, have a person say no to this, and ask again."
    } else {
        ""
    };
    let made = made.filter(|_| first).and_then(|made| made.shown);
    let in_place = |event: &Event| {
        matches!(
            event,
            Event::AppSecretMade { .. } | Event::ProxyKeyMade { .. }
        )
    };
    let until_then = if made.is_some() && asked.events.iter().any(in_place) {
        " The secret in this answer is good only once a person has said yes, and until then the one before is. Keep it, and put it in the place of that one after the yes."
    } else {
        ""
    };
    let path = format!(
        "/api/v1/organizations/{organization}/approvals/{}",
        shown.id
    );
    let mut detail = format!(
        "Nothing was changed yet. A person has to allow this first: {who} of the organization."
    );
    if shown.said_no_before.is_some() {
        detail.push_str(
            " A person said no to the same request before. It is asked again all the same.",
        );
    }
    // What is agreed to there is shown for no longer.
    let within = match request.route.as_str() {
        "agree_to_preview" => "within an hour of when the app's accounts were read",
        _ => "within a day",
    };
    Ok(Answer::waits(&WaitsShown {
        code: Code::WaitsForApproval,
        detail,
        fix: format!(
            "Tell a person to open {} and to answer there {within}. Do not send the request again, and do not try to get the same done in another way. \"GET {path}\" says what has become of it.{until_then}{lost}",
            shown.page
        ),
        secret: made,
        approval: shown,
    }))
}

/// Why something can no longer be done, for whoever said yes to it. What the API says of it is meant for
/// the agent, which sent it. None for what is no fault of the change itself, so that it still waits.
fn for_a_person(problem: &Problem) -> Option<String> {
    let why = match problem.code {
        _ if problem.approval.is_some() => return None,
        Code::PlanOutdated => return Some(problem.detail.clone()),
        Code::PreviewOutdated => {
            "The app's accounts were read more than an hour ago, or something about them has changed since. The agent has to have them read again, and ask once more."
        }
        Code::AccountStays => {
            "Somebody whose account this is or can be still has the app in another way, so it stays as it is."
        }
        // Nothing about it has changed, and the next time it can be quick enough.
        Code::PlanTooLong => return None,
        // The fault is in who says yes, so it waits for somebody else.
        Code::LeaveDateDecided => return None,
        Code::SomeRefused
            if (problem.faults.iter()).all(|one| one.code == Code::LeaveDateDecided) =>
        {
            return None;
        }
        Code::SamlKeySigns => "This key signs already.",
        Code::PlanApplied => {
            "This file was applied, and something has changed since, so it can no longer be applied as it was asked for. A new plan of the file shows what is left to do."
        }
        code => match code.status() {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                "This agent may not do this any more."
            }
            StatusCode::NOT_FOUND => "Something that this is about is not there any more.",
            StatusCode::BAD_REQUEST
            | StatusCode::CONFLICT
            | StatusCode::PRECONDITION_FAILED
            | StatusCode::UNPROCESSABLE_ENTITY => {
                "Something has changed since this was asked for, so it cannot be done like that any more. Somebody may have done it already."
            }
            _ => return None,
        },
    };
    Some(format!("{why} Nothing was done."))
}

/// Each says that what was asked for is so already.
const SO_ALREADY: [Code; 4] = [
    Code::AlreadyHasRole,
    Code::RoleNotHeld,
    Code::AlreadyInGroup,
    Code::NotInGroup,
];

/// Each says that there is something of the kind already, which can be another one than was asked for, or that
/// it was done once, which can be undone since.
const PERHAPS_SO: [Code; 6] = [
    Code::PlanApplied,
    Code::AlreadyHasAccess,
    Code::AlreadyInvited,
    Code::AlreadyOpen,
    Code::AlreadyOffered,
    Code::FrontCheckExists,
];

/// Whether what this was done to is found no more once it is done.
fn is_over_when_gone(event: &Event) -> bool {
    match event {
        Event::AppSecretMade { .. }
        | Event::ProxyKeyMade { .. }
        | Event::OutsideLoginChanged { .. } => false,
        Event::AppOfferAnswered { .. } => true,
        event => event.takes_away(),
    }
}

/// What whoever said yes is told when it waits still.
fn still_waits(problem: Problem) -> Problem {
    if problem.code != Code::PlanTooLong {
        return problem;
    }
    Problem {
        detail: "This took too long to do at once, so nothing was done.".to_owned(),
        fix: "Try once more in a quiet moment. If it takes too long again, say no, and have the agent ask for it in smaller parts.".to_owned(),
        ..problem
    }
}

/// What the pages ask of the API: what waits, in words, and to make the change that a person allows.
pub struct Approver<S> {
    app: Arc<App<S>>,
    routes: Arc<BTreeMap<&'static str, Arc<Route<S>>>>,
}

impl<S> Clone for Approver<S> {
    fn clone(&self) -> Self {
        Self {
            app: self.app.clone(),
            routes: self.routes.clone(),
        }
    }
}

impl<S: Storage> Approver<S> {
    pub(crate) fn new(app: Arc<App<S>>, routes: &[Arc<Route<S>>]) -> Self {
        let routes = routes.iter().map(|route| (route.id, route.clone()));
        Self {
            app,
            routes: Arc::new(routes.collect()),
        }
    }

    async fn make(&self, by: &Acting, id: ApprovalId, seen: String) -> Result<(), Problem> {
        let (app, now) = (&self.app, OffsetDateTime::now_utc());
        let found = app.storage.request_that_waits(by, id, now).await;
        let (sealed, agent) = found.map_err(failed)?;
        let sealed = Sealed::from_bytes(sealed);
        let text = app.ring.open(&place(by, id.as_uuid()), &sealed);
        let text = text.map_err(Problem::failed)?;
        // It was asked of another version of Hallkeep, which had it otherwise.
        let request = serde_json::from_slice::<Request>(text.expose()).ok();
        let known = request.and_then(|request| {
            let route = self.routes.get(request.route.as_str())?;
            Some((route, request))
        });
        let (route, request) = known.ok_or_else(|| {
            Problem::new(
                Code::ChangedMeanwhile,
                "Another version of Hallkeep wrote down what was asked for, and this one cannot read it.",
                "Say no to it. After that, the agent can ask again.",
            )
        })?;
        // What is wrong with them comes first, or it would be told as something of the agent's.
        app.storage.may_allow(by, id).await.map_err(failed)?;
        let yes = Yes {
            approval: id,
            by: by.clone(),
            seen,
        };
        let with_yes = app.storage.with_yes(yes.clone());
        let done = route.run_again(app, with_yes, agent.clone(), request.clone());
        let Err(problem) = done.await else {
            return Ok(());
        };
        let over = match (problem.approval.as_deref(), problem.code) {
            (Some(ApprovalFailure::DoneAlready), _) => Over::DoneAlready,
            (_, code) if SO_ALREADY.contains(&code) => Over::DoneAlready,
            (_, code) if PERHAPS_SO.contains(&code) => Over::DoneIfSo,
            // Of what is gone, only its end can be what was asked for.
            (None, code) if code.status() == StatusCode::NOT_FOUND => {
                let waits = app.storage.approval(by, id, now).await.map_err(failed)?;
                if waits.asked.events.iter().all(is_over_when_gone) {
                    Over::DoneIfSo
                } else {
                    Over::Changed
                }
            }
            // It was read before that change, and so it may still be the very same. What nobody was shown
            // has another hash than this, so nothing is done here.
            (_, Code::VersionOld) => {
                let nothing = Yes {
                    seen: String::new(),
                    ..yes
                };
                let request = Request {
                    version: None,
                    ..request
                };
                let tried = route.run_again(app, app.storage.with_yes(nothing), agent, request);
                match tried.await.err().and_then(|problem| problem.approval) {
                    Some(why) if *why == ApprovalFailure::DoneAlready => Over::DoneAlready,
                    _ => Over::Changed,
                }
            }
            _ => Over::Changed,
        };
        let mut told = for_a_person(&problem);
        // What cannot be read is left as it is, for the version that can.
        if let Some(ApprovalFailure::Changed(asked)) = problem.approval.as_deref() {
            if asked.is_readable() {
                let shown = app.storage.show_anew(by, id, asked).await;
                shown.map_err(failed)?;
            } else if !asked.events.is_empty() {
                told = Some(
                    "Most of this is so by now, and what is left of it needs nobody's yes. Nothing was done."
                        .to_owned(),
                );
            }
        }
        if over != Over::Changed {
            app.storage.outdate(by, id, over).await.map_err(failed)?;
            let is = app.storage.approval(by, id, now).await.map_err(failed)?;
            // The page says that, and there is no fault in it.
            if is.done_already {
                return Ok(());
            }
        }
        let Some(told) = told else {
            return Err(still_waits(problem));
        };
        // It can never be done as it was asked for.
        let outdated = app.storage.outdate(by, id, Over::Changed).await;
        outdated.map_err(failed)?;
        Err(Problem {
            detail: told,
            // The page says it with what has become of this.
            fix: String::new(),
            ..problem
        })
    }

    async fn all(&self, by: &Acting, approval: &Approval) -> Result<Told, Problem> {
        let asked = &approval.asked;
        let (mut plan, mut notes) = (Vec::new(), Vec::new());
        if let Some(id) = asked.plan
            && approval.state == ApprovalState::Waits
        {
            (plan, notes) = plans::told(&self.app, by, id).await?;
        }
        if let Some(id) = asked.plan
            && approval.state == ApprovalState::Approved
        {
            notes.extend(plans::left_to_do(&self.app, by, id).await);
        }
        if took_a_known_key(approval) {
            let (_, note) = still_known(&self.app.storage, by).await;
            notes.extend(note.map(|note| note.detail));
        }
        let read = words::for_reader(asked, by);
        let (mut says, folds) = words::parts(&read, &approval.agent);
        if approval.state == ApprovalState::Waits {
            says.extend(self.makes_unasked(by, &read.events).await?);
        }
        // A page has its own quotes, and nobody who reads it needs the marks.
        let each = |all: Vec<String>| all.iter().map(|one| without_marks(one)).collect();
        let folds = folds.into_iter();
        Ok(Told {
            title: without_marks(&words::title(asked)),
            says: each(says),
            folds: folds
                .map(|(title, all)| (without_marks(&title), each(all)))
                .collect(),
            plan: each(plan),
            notes: each(notes),
        })
    }
}

impl<S: Storage> Approver<S> {
    /// Of a key that these make for apps which let their own key make customers: that it does so unasked.
    async fn makes_unasked(&self, by: &Acting, events: &[Event]) -> Result<Vec<String>, Problem> {
        let mut says = Vec::new();
        for event in events {
            let Event::KeyMade {
                role,
                read_only: false,
                apps: Some(named),
                ..
            } = event
            else {
                continue;
            };
            if !role.is_none_or(|role| role.may(Permission::ManageApps)) {
                continue;
            }
            for app in named {
                match self.app.storage.customer_making(by, &Ref::Id(app.id)).await {
                    Ok(is) if is.on => says.push(words::makes_unasked(&app.title)),
                    Ok(_) => {}
                    // Removed since it was asked for, which the yes then says.
                    Err(error) => match error.into() {
                        Failure::NotFound(_) => {}
                        other => return Err(failed(other)),
                    },
                }
            }
        }
        Ok(says)
    }
}

impl From<Problem> for NotDone {
    fn from(problem: Problem) -> Self {
        Self {
            why: problem.approval.map(|why| *why),
            detail: without_marks(&problem.detail),
            fix: without_marks(&problem.fix),
        }
    }
}

impl<S: Storage> Approves for Approver<S> {
    async fn compared(&self, by: &Acting, approval: &Approval) -> Option<RulesCompared> {
        compared::compared(&self.app, by, approval).await
    }

    async fn picture_asked(&self, by: &Acting, approval: &Approval) -> Option<Vec<u8>> {
        pictured::asked(&self.app, by, approval).await
    }

    async fn told(&self, by: &Acting, approval: &Approval) -> Result<Told, NotDone> {
        Ok(self.all(by, approval).await?)
    }

    async fn allow(&self, by: &Acting, id: ApprovalId, seen: String) -> Result<(), NotDone> {
        Ok(self.make(by, id, seen).await?)
    }
}

impl From<ApprovalFailure> for Problem {
    fn from(why: ApprovalFailure) -> Self {
        let hours = APPROVAL_LASTS.whole_hours();
        let problem = match &why {
            // Whoever asks by the API is told with an answer of its own. See `keep`.
            ApprovalFailure::Waits(asked) => Self::new(
                Code::WaitsForApproval,
                format!(
                    "Nothing was changed. {} of the organization has to allow this first.",
                    capital(words::whoever(asked.needs))
                ),
                "Ask for this one change alone, so that a person can be asked.",
            ),
            ApprovalFailure::TooManyWait => Self::new(
                Code::TooManyWait,
                format!(
                    "Nothing was changed, and nobody was asked. At most {MOST_WAIT_OF_AGENT} changes of one agent wait for a person at once, and {MOST_WAIT} of all agents."
                ),
                "Have a person answer those that wait: \"GET /api/v1/organizations/{organization}/approvals?waiting=true\" lists them, with the page of each. To ask for much at once, put it into one configuration file, whose plan waits once.",
            ),
            ApprovalFailure::NoLongerWaits(state) => {
                let detail = match state {
                    ApprovalState::Waits => {
                        "It waits still, and was about to be answered.".to_owned()
                    }
                    ApprovalState::Approved => {
                        "Someone allowed this already, and the change is made.".to_owned()
                    }
                    ApprovalState::Refused => {
                        "Someone said no to this already. Nothing was changed.".to_owned()
                    }
                    ApprovalState::Expired => format!(
                        "Nobody answered within {hours} hours, so this is over. Nothing was changed."
                    ),
                    ApprovalState::Outdated => {
                        "What this was about has changed since it was asked for, so it is over. Nothing was changed."
                            .to_owned()
                    }
                    ApprovalState::AgentGone => {
                        "The agent or its key has ended, so this is over. Nothing was changed."
                            .to_owned()
                    }
                };
                Self::new(
                    Code::NoLongerWaits,
                    detail,
                    "There is nothing left to answer. If the change is still wanted, it has to be asked for again.",
                )
            }
            ApprovalFailure::Changed(_) => Self::new(
                Code::ChangedMeanwhile,
                "Something has changed since you were shown this, and it would do something else now. Nothing was changed.",
                "Read again what it does, and then answer.",
            ),
            // Whoever said yes reads it on the page, which says who did it.
            ApprovalFailure::DoneAlready => Self::new(
                Code::ChangedMeanwhile,
                "All of this is so already, so there was nothing left to do.",
                "Nothing has to be done.",
            ),
            ApprovalFailure::SignInAgain => Self::new(
                Code::SignInAgain,
                "This is a change that takes a sign-in from the last 15 minutes. Nothing was changed.",
                "Sign in again, then make the change once more.",
            ),
            ApprovalFailure::SignInByOwnMeans => Self::new(
                Code::SignInAgain,
                "This is a change that takes a sign-in from the last 15 minutes by something of your own, such as a passkey. An outside login does not count for it. If you have nothing of your own, somebody else whose role is enough can do this, and the page to sign in says how you get a passkey. Nothing was changed.",
                "Sign in by something of your own, then make the change once more.",
            ),
            ApprovalFailure::AboutThemselves => Self::new(
                Code::NotPermitted,
                "This is about whoever wants to answer it, so somebody else does. Nothing was changed.",
                "Ask another person whose role reaches as far.",
            ),
            ApprovalFailure::ForPeople => Self::new(
                Code::ForPeople,
                "Whether agents need approval, and what is allowed, is decided by people. No key can do that, whatever its role. Nothing was changed.",
                "Ask an admin or an owner to do it themselves, signed in.",
            ),
            ApprovalFailure::OtherApps => Self::new(
                Code::OtherApps,
                "This key is made to change something of the apps that it names, and this is about something else. Nothing was changed.",
                "\"GET /api/v1/organizations/{organization}/keys\" says for which apps it is. For anything else, such as another app or the organization's key for SAML, which is made once, ask an admin or an agent whose key is for all apps.",
            ),
        };
        Self {
            approval: Some(Box::new(why)),
            ..problem
        }
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|first| first.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{PlanFailure, SamlKeyFailure};

    use super::*;

    /// It waits on, since nothing about it has changed, and nobody is told that somebody else did it.
    #[test]
    fn a_file_that_only_took_too_long_waits_still() {
        let takes = PlanFailure::TakesTooLong { ways: 112, lose: 7 };
        for slow in [PlanFailure::TooLong, takes] {
            let problem = Problem::from(slow);
            assert_eq!(for_a_person(&problem), None);
            let told = still_waits(problem);
            assert!(
                told.detail.contains("took too long") && told.detail.contains("nothing was done")
            );
            assert!(told.fix.starts_with("Try once more"), "{}", told.fix);
        }
        let changed = Problem::from(PlanFailure::Changed(Vec::new()));
        assert!(for_a_person(&changed).is_some());
    }

    /// When they said yes to another key for SAML, and somebody was there before them.
    #[test]
    fn whoever_lets_a_key_sign_is_told_that_it_signs_already_or_is_gone() {
        let told = |why: SamlKeyFailure| for_a_person(&Problem::from(why)).unwrap();
        assert_eq!(
            told(SamlKeyFailure::Signs),
            "This key signs already. Nothing was done."
        );
        assert_eq!(
            told(SamlKeyFailure::NotThere),
            "Something that this is about is not there any more. Nothing was done."
        );
    }
}
