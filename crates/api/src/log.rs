//! The audit log: who did what, and when.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::Method;
use futures_util::stream;
use hallkeep_core::provisioning::says_tried_again;
use hallkeep_core::provisioning::{Kind, Part, YesTo};
use hallkeep_core::{
    AccountDid, Actor, Answered, AppId, ApprovalId, Change, CodesGone, EmailTold, Entry,
    EntryFilter, EntryId, Event, FAULT_BY_SAML, ForGood, Gravest, GroupId, Holder, KeyId, Listed,
    Maker, MembershipId, Mention, Named, NotAllowed, NotKept, OrganizationId, OutsideLoginId,
    OutsideLoginNoted, Page, Permission, PlanId, Proven, RequestFault, SIGN_UP_DOMAINS,
    SIGN_UP_OWN, SIGN_UP_WAITS, SamlAccount, SamlIdHolder, SecondStep, SignInRefusal, Thing,
    Through, TickedLine, ToldApp, day_and_time, decide_inside, host_in,
};
use serde::Serialize;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};
use utoipa::ToSchema;
use utoipa::openapi::schema::{Object, Schema, Type};
use uuid::Uuid;

use crate::Storage;
use crate::approvals::words;
use crate::approvals::words::whose;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Fields, Read, each, text, wrong};
use crate::plans::words::{count, listed, quoted};
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Parameter, Route, Takes, an_id, page};
use crate::shown::{ActorKind, ActorShown, List, RoleShown, Short, Who};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/audit-log",
            "list_audit_log",
            "Lists what happened in the organization and who did it, the newest first.",
            Permission::ReadAuditLog,
            Shape::list_of::<EntryShown>(),
            list,
        )
        .more("That an app was opened means that a sign-in to it was allowed and handed out. Whether the app then took it, Hallkeep cannot see.")
        .lists(FILTERS),
        Route::inside(
            Method::GET,
            "/audit-log/{entry}",
            "get_audit_entry",
            "Shows one entry of the audit log.",
            Permission::ReadAuditLog,
            Shape::of::<EntryShown>(),
            show,
        )
        .more("An entry stays as long as the organization keeps its log, and never changes."),
        Route::inside(
            Method::GET,
            "/audit-log/export",
            "export_audit_log",
            "Gives the whole log, or all of it that the filters leave, with one entry on each line.",
            Permission::ReadAuditLog,
            Shape::of::<EntryShown>(),
            export,
        )
        .more("The newest first, as in the list, and to the end without pages. Each line is JSON. When something goes wrong in the middle, or the caller may not read the log any more, the connection is cut, so an answer that ends well is whole. A person or an agent can have two at once, and one that nobody reads for two minutes makes room for another.")
        .filtered(FILTERS)
        .in_lines(),
    ]
}

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[("entry", "The entry's id, from the audit log.")];

/// How many things an entry can be asked to name at once.
const MOST_ABOUT: usize = 2;

/// What the list and the export can be narrowed by.
const FILTERS: &[Parameter] = &[
    Parameter {
        name: "kind",
        what: "Only this kind of entry.",
        example: "access_given",
        takes: Takes::OneOf(Event::KINDS),
    },
    Parameter {
        name: "actor",
        what: "Only what this person or agent did. Their id.",
        example: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
        takes: Takes::Id,
    },
    Parameter {
        name: "about",
        what: "Only what names this app, group, person, agent or key. Its id. Given twice, only what names both, such as an app and the person who was let into it.",
        example: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
        takes: Takes::Ids(MOST_ABOUT),
    },
    Parameter {
        name: "reference",
        what: "Only what a person was shown this reference for, when something went wrong for them.",
        example: "7KQ2-M4XD",
        takes: Takes::Text,
    },
    Parameter {
        name: "from",
        what: "Only from this time on.",
        example: "2027-01-10T00:00:00Z",
        takes: Takes::Time,
    },
    Parameter {
        name: "until",
        what: "Only before this time.",
        example: "2027-01-11T00:00:00Z",
        takes: Takes::Time,
    },
];

/// Something that happened.
#[derive(Serialize, ToSchema)]
#[schema(as = AuditEntry, example = json!({
    "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
    "at": "2027-01-10T09:30:00Z",
    "kind": "app_added",
    "actor": {
        "kind": "agent",
        "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f",
        "name": "deploy-agent"
    },
    "sentence": "deploy-agent added the app Grafana.",
    "details": { "app": {
        "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d60",
        "name": "grafana-prod",
        "title": "Grafana"
    } },
    "reference": null,
    "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
    "on_word_of": { "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d62", "name": "Robin Vega" },
    "plan": null,
    "approval": null,
    "approved_by": null
}))]
pub struct EntryShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    at: OffsetDateTime,
    #[schema(schema_with = kinds)]
    kind: String,
    /// Who did it, with the name they had then.
    actor: ActorShown,
    /// What happened, for people to read. The words can change.
    #[schema(example = "deploy-agent added the app Grafana.")]
    sentence: String,
    #[schema(value_type = Details)]
    details: Value,
    /// What a person was shown to quote, when something went wrong for them.
    #[schema(required = true, example = json!(null))]
    reference: Option<String>,
    /// The key that the agent used. The list of keys says who made it.
    #[schema(required = true, example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61")]
    key: Option<Uuid>,
    /// The person that this key goes back to: who made it, or made the key that it was made with. Null
    /// for a key that was made at the machine itself.
    #[schema(required = true)]
    on_word_of: Option<Who>,
    /// The plan that this was a part of.
    #[schema(required = true, example = json!(null))]
    plan: Option<Uuid>,
    /// The approval that a person gave for it.
    #[schema(required = true, example = json!(null))]
    approval: Option<Uuid>,
    /// Who gave it, with the name they had then.
    #[schema(required = true, example = json!(null))]
    approved_by: Option<Who>,
}

fn kinds() -> Schema {
    let kinds = Object::builder()
        .schema_type(Type::String)
        .enum_values(Some(Event::KINDS.iter().copied()))
        .description(Some(
            "A kind never changes its name, so programs can decide by it. Later versions add others.",
        ))
        .examples([json!("app_added")]);
    kinds.into()
}

/// A date of leaving as it was.
#[derive(ToSchema)]
#[schema(as = DateBefore)]
#[allow(dead_code, reason = "it describes what the log holds")]
pub struct DateBefore {
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-31T17:00:00Z")]
    at: OffsetDateTime,
    by: ActorShown,
}

/// Which line of a report on somebody who left was ticked, by its id alone.
#[derive(ToSchema)]
#[schema(as = TickedLine)]
#[allow(dead_code, reason = "it describes what the log holds")]
pub struct TickedLineShown {
    /// `app`, `key`, `invitation`, `login` or `file`.
    #[schema(example = "app")]
    kind: String,
    #[schema(nullable = false)]
    app: Option<Uuid>,
    /// The key that was to be made anew.
    #[schema(nullable = false)]
    key: Option<Uuid>,
    /// The invitation that was to be sent again.
    #[schema(nullable = false)]
    invitation: Option<Uuid>,
    /// The login that rested on something that they put there.
    #[schema(nullable = false)]
    login: Option<Uuid>,
    /// The configuration file that named them.
    #[schema(nullable = false)]
    file: Option<String>,
}

/// What the entry is about, with the names of that time. Which of these are there depends on the kind.
#[derive(ToSchema)]
#[schema(as = AuditDetails)]
#[allow(dead_code, reason = "it describes what the log holds")]
pub struct Details {
    #[schema(nullable = false)]
    app: Option<Short>,
    #[schema(nullable = false)]
    group: Option<Short>,
    #[schema(nullable = false)]
    organization: Option<Short>,
    /// The organization that whoever signs up to the app becomes a member of.
    #[schema(nullable = false)]
    into: Option<Short>,
    /// Of which domains an address has to be to sign up. Not there when each could.
    #[schema(nullable = false, example = json!(["northwind.example"]))]
    domains: Option<Vec<String>>,
    /// The domain that the organization added, proved or removed, or by which somebody joined (42g).
    #[schema(nullable = false, example = "northwind.example")]
    domain: Option<String>,
    /// Whether people with an address at that domain can join without being invited.
    #[schema(nullable = false)]
    joins: Option<bool>,
    /// Whether whoever signs up waits for a yes. Not there when they did not.
    #[schema(nullable = false)]
    waits: Option<bool>,
    /// The organization that was made for the app, of which the app's own id changed, or to which its key invited.
    #[schema(nullable = false)]
    customer: Option<Short>,
    /// In a customer's log, the app whose key did it.
    #[schema(nullable = false)]
    by_app: Option<Short>,
    /// The app's own id for that customer. Left out when it has none any more.
    #[schema(nullable = false)]
    their_id: Option<String>,
    /// Who was put in the group or taken out of it, whose membership ended, or who it is about.
    #[schema(nullable = false)]
    member: Option<Who>,
    /// Who the link was made for.
    #[schema(nullable = false)]
    owner: Option<Who>,
    #[schema(nullable = false)]
    agent: Option<Who>,
    /// The outside login, by its title.
    #[schema(nullable = false)]
    login: Option<Who>,
    /// The id of the key.
    #[schema(nullable = false)]
    key: Option<Uuid>,
    /// Until when the key was made to work, or the certificate counts.
    #[schema(value_type = Option<String>, format = DateTime, nullable = false)]
    expires_at: Option<OffsetDateTime>,
    /// Who was given the role or the access.
    #[schema(nullable = false)]
    to: Option<Holding>,
    /// Who lost the role or the access.
    #[schema(nullable = false)]
    from: Option<Holding>,
    /// The role inside Hallkeep that was given or taken, or that the new agent or the invitation
    /// has. For what is done with an app's own roles, the name of that role.
    #[schema(nullable = false, example = "admin")]
    role: Option<String>,
    /// Those that the member had until then.
    #[schema(nullable = false)]
    roles: Option<Vec<RoleShown>>,
    /// The date of leaving that a new one took the place of.
    #[schema(nullable = false)]
    instead_of: Option<DateBefore>,
    /// Whoever had set the date of leaving that was taken back.
    #[schema(nullable = false)]
    set_by: Option<ActorShown>,
    #[schema(nullable = false)]
    changes: Option<Vec<Changed>>,
    /// Why the app was refused. Of a no to an agent, why, in the words of whoever said it.
    #[schema(nullable = false)]
    reason: Option<String>,
    /// What was wrong with what an app sent, or why nobody was signed in.
    #[schema(nullable = false, example = "redirect_address")]
    why: Option<String>,
    /// The sign-in to the app that it is about, as the app knows it: `sid` in its tokens. Everything that
    /// is in the log about the same one is found by it, with `about`.
    sign_in: Option<Uuid>,
    /// What the app sent that was wrong. It is cut, and never a secret, a code or a token.
    sent: Option<String>,
    /// What would have been right, when that is a list.
    #[schema(nullable = false)]
    allowed: Option<Vec<String>>,
    /// What the app asked to be told of the person.
    #[schema(nullable = false)]
    scopes: Option<Vec<String>>,
    /// What it was told of their address, when it asked for that: `told`, `not_shown` when they have not shown
    /// that the one they have here is theirs, or `not_said` when they have not said here that it is, whether or not they
    /// have shown it elsewhere: else whoever may write it could learn which addresses somebody has. An entry of an
    /// older version is `not_said` whatever the app was told.
    #[schema(nullable = false, example = "told")]
    email: Option<String>,
    /// How the person had signed in, as the app is told: `passkey`, `password`, `email_code`,
    /// `outside_login`, `totp` or `recovery_code`.
    #[schema(nullable = false, example = json!(["passkey"]))]
    with: Option<Vec<String>>,
    /// Where the app came with a wrong request: `sign_in`, `token`, `refresh`, `revocation`,
    /// `introspection` or `sign_out`.
    #[schema(nullable = false, example = "sign_in")]
    asked_at: Option<String>,
    #[schema(nullable = false)]
    told_app: Option<ToldAppShown>,
    // 10b
    /// What was tried too often, and how many of the tries were not looked at.
    #[schema(nullable = false, example = "password")]
    what: Option<String>,
    #[schema(nullable = false)]
    count: Option<u32>,
    // 13
    /// The id of the invitation, whom it is for, and what comes with it.
    #[schema(nullable = false)]
    invitation: Option<Uuid>,
    #[schema(nullable = false)]
    address: Option<String>,
    #[schema(nullable = false)]
    groups: Option<Vec<Short>>,
    /// The role in the app that an invitation brings.
    #[schema(nullable = false, example = "editor")]
    app_role: Option<String>,
    // 14
    /// The organization that answered an offer, and what it said.
    #[schema(nullable = false)]
    by: Option<Short>,
    #[schema(nullable = false)]
    accepted: Option<bool>,
    /// Whose app was offered, in the log of whoever answered.
    #[schema(nullable = false)]
    belongs_to: Option<Short>,
    // 13
    /// Whether no letter brings the link, and whether the agent that invited was handed it.
    #[schema(nullable = false)]
    by_hand: Option<bool>,
    #[schema(nullable = false)]
    handed: Option<bool>,
    // 15
    /// Where a front check was put, or where people opened the app until its host was freed for another
    /// organization.
    #[schema(nullable = false, example = "wiki.example.com")]
    host: Option<String>,
    /// That the front check which was put lets through a request that brings one of Hallkeep's own headers. Not there
    /// when it refuses one.
    #[schema(nullable = false)]
    takes_sent_headers: Option<bool>,
    /// From where the proxy of the front check which was ended had to ask. Not there when from anywhere.
    #[schema(nullable = false, example = json!(["192.0.2.0/24"]))]
    proxy_networks: Option<Vec<String>>,
    // 16
    /// The id of the plan, and the name of its file.
    #[schema(nullable = false)]
    plan: Option<Uuid>,
    #[schema(nullable = false)]
    file: Option<String>,
    // 34a
    /// Which line of a report on somebody who left was ticked, or lost its tick.
    #[schema(nullable = false)]
    line: Option<TickedLineShown>,
    // 17
    /// The address by which a program is known that a person let in as an agent.
    #[schema(nullable = false, example = "https://agent.example.com/client.json")]
    client_id: Option<String>,
    /// The id of the approval, and what was answered.
    #[schema(nullable = false)]
    approval: Option<Uuid>,
    #[schema(nullable = false)]
    approved: Option<bool>,
    /// The agent that had asked for what was answered. `what` and whom or what it is about are with it.
    #[schema(nullable = false)]
    asked_by: Option<Who>,
    /// Of what an agent asked for: the kind of the entry that it writes once it is done. Absent where `what` says enough.
    #[schema(nullable = false, example = "sign_up_turned_on")]
    kind_asked: Option<String>,
    /// How many more things an agent asked for at once than the one that is told of here.
    #[schema(nullable = false)]
    more: Option<usize>,
    // 32b
    /// The certificate that an organization signs with for SAML from then on: SHA-256 over it.
    #[schema(nullable = false, example = "3F:0A:99")]
    fingerprint: Option<String>,
    /// Whether its key signed before, so that this was the way back.
    #[schema(nullable = false)]
    back: Option<bool>,
    /// Since when that key had stood beside the one that signed.
    #[schema(value_type = Option<String>, format = DateTime, nullable = false)]
    since: Option<OffsetDateTime>,
    /// Whether the apps that were there stayed with the key that they were answered with, each until it goes over by
    /// itself.
    #[schema(nullable = false)]
    apps_stay: Option<bool>,
    // 32c
    /// Who was called so at the app before, the last one last. The member opens there what was theirs, and is
    /// among them when they got back what they were called. Of somebody who could not open the app, it is who
    /// is called there what they would be.
    #[schema(nullable = false)]
    was: Option<Vec<WasCalled>>,
    // 31
    /// The yes to what comes from another login server.
    #[serde(rename = "move")]
    #[schema(nullable = false)]
    a_move: Option<Uuid>,
    /// Whether whoever was brought from there was a member before. Then they keep all that they had.
    #[schema(nullable = false)]
    was_here: Option<bool>,
    /// Whether the password that they had there opens their place here.
    #[schema(nullable = false)]
    with_password: Option<bool>,
    // 32d
    /// Whether somebody of another organization is called so too, whom nobody here can see.
    #[schema(nullable = false)]
    elsewhere: Option<bool>,
    /// What an app calls itself that can be taken for another, where it has people sent after signing in, and
    /// what it is told of them, as `name=source`.
    #[schema(nullable = false, example = "https://wiki.example.com")]
    saml_id: Option<String>,
    #[schema(nullable = false)]
    answers_to: Option<Vec<String>>,
    #[schema(nullable = false, example = json!(["role=groups"]))]
    attributes: Option<Vec<String>>,
    /// Those others: they have or had the same id, which to the real app is the same app, or one of the
    /// addresses. This app itself is among them when it got another id than the one that it had people under.
    #[schema(nullable = false)]
    others: Option<Vec<AppBefore>>,
    // 33
    /// Which of an app's lists of accounts it was that somebody said yes to.
    #[schema(nullable = false)]
    preview: Option<Uuid>,
    /// `usual`, or `deletions` for the accounts that are deleted for good, which take a yes of their own.
    #[schema(nullable = false, example = "usual")]
    part: Option<String>,
    #[schema(nullable = false)]
    counts: Option<AgreedCounts>,
    /// What a yes to somebody's account in an app was: `theirs`, `take_over`, `hand_over`, `turn_off` or `delete`.
    #[schema(nullable = false, example = "theirs")]
    answer: Option<String>,
    /// Whose the account was here until then, and who has none in the app now. With `take_over` it is somebody who had
    /// left, and whose id was in it.
    #[schema(nullable = false)]
    had_by: Option<Who>,
    /// Which account the app was told to delete: SHA-256 over the app's own id for it.
    #[schema(nullable = false)]
    account: Option<String>,
    /// Whether somebody said yes to deleting this one, and not only to how the app is looked after.
    #[schema(nullable = false)]
    agreed: Option<bool>,
    /// Others here who had one of the addresses that were in the account.
    #[schema(nullable = false)]
    beside: Option<Vec<Who>>,
    // 40
    /// The app that an organization was made for, as a customer of whoever has the app.
    #[schema(nullable = false)]
    for_app: Option<Short>,
    /// What went with an app that was removed and that nobody can make again. Absent when there was nothing.
    #[schema(nullable = false)]
    for_good: Option<GoneForGood>,
    // 32f
    /// Of a request by SAML, which refusal it was, more closely than `why`. The explanation of the sign-in says
    /// what mends it.
    #[schema(nullable = false, example = "not_signed")]
    saml: Option<String>,
    /// The apps that let nobody in from then on without the certificate of the key that signs.
    #[schema(nullable = false)]
    given: Option<AppsGiven>,
    // 34c
    /// The date on which the member is to leave, was to, or did.
    #[schema(value_type = Option<String>, format = DateTime, nullable = false)]
    at: Option<OffsetDateTime>,
    /// The date on which they were to leave, when Hallkeep ended their membership by it.
    #[schema(value_type = Option<String>, format = DateTime, nullable = false)]
    on_date: Option<OffsetDateTime>,
    // 53
    /// The newest thing that the backup knew of, when the database was restored from one. What came after the backup
    /// is missing here.
    #[schema(value_type = Option<String>, format = DateTime, nullable = false)]
    known_until: Option<OffsetDateTime>,
    /// How many sign-ins to apps of this organization ended with that, as the next three.
    #[schema(nullable = false)]
    sign_ins: Option<u64>,
    /// How many keys of agents.
    #[schema(nullable = false)]
    keys: Option<u64>,
    /// How many open invitations.
    #[schema(nullable = false)]
    invitations: Option<u64>,
    /// How many approvals that waited.
    #[schema(nullable = false)]
    approvals: Option<u64>,
    // 44
    /// How the outside login is set up, after a change as it is with it. Of one that was removed, how it was.
    #[schema(nullable = false)]
    set_up: Option<OutsideLoginSetUp>,
    /// Of a login by SAML that was turned on: the fingerprints of the certificates that the last try showed nothing of,
    /// and that stayed by the word of whoever turned it on. Absent when there were none.
    #[schema(nullable = false)]
    kept: Option<Vec<String>>,
    /// Of the same: true when its server told people apart by their email address, and whoever turned it on took that.
    #[schema(nullable = false)]
    names_are_addresses: Option<bool>,
    /// Of somebody who came by a server that speaks SAML: the fingerprint of the certificate that signed for them.
    #[schema(nullable = false)]
    certificate: Option<String>,
}

/// How an outside login is set up. Its title is whatever somebody called it, and this is where it leads.
#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what the log holds")]
pub struct OutsideLoginSetUp {
    /// `google`, `github`, `open_id` or `saml`.
    #[schema(example = "open_id")]
    kind: String,
    /// Of `open_id` and `saml` alone: the other server by its own name for itself. Absent while that is not known.
    #[schema(nullable = false, example = "https://login.northwind.example")]
    issuer: Option<String>,
    /// Absent until the other server has given one out.
    #[schema(nullable = false, example = "hallkeep")]
    client_id: Option<String>,
    /// The claim that it is narrowed by, with what it has to say. Absent when it is open to everybody there.
    #[schema(nullable = false, example = "department: sales")]
    only: Option<String>,
    /// `here_or_invited` or `everybody`.
    #[schema(example = "here_or_invited")]
    lets_in: String,
    /// Of `saml` alone: where people sign in at the other server.
    #[schema(nullable = false, example = "https://sso.northwind.example/sign-in")]
    sign_in_address: Option<String>,
    /// Of `saml` alone: the fingerprints of the certificates that answers are taken by. Absent when there are none.
    #[schema(nullable = false)]
    certificates: Option<Vec<String>>,
    /// Of `saml` alone: those of them of which somebody had said that others may have the key. Absent when there are none.
    #[schema(nullable = false)]
    key_may_be_known: Option<Vec<String>>,
    /// True when people came in by it at that time. Absent when nobody could.
    #[schema(nullable = false)]
    on: Option<bool>,
    /// Of a change of one by `saml` that was off: true when somebody was connected to it, or an agent went on that it
    /// let in.
    #[schema(nullable = false)]
    connected: Option<bool>,
    /// Of a change that took certificates away: true when none of those that stayed had ever signed anything.
    #[schema(nullable = false)]
    none_signed: Option<bool>,
    /// The titles of the apps to whose customers it was open. Absent when there were none.
    #[schema(nullable = false)]
    customers_of: Option<Vec<String>>,
}

/// Apps that somebody has, or ever had.
#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what the log holds")]
pub struct AppsGiven {
    /// By title, and no more than ten.
    apps: Vec<Short>,
    /// How many there are beside them.
    #[schema(example = 0)]
    more: usize,
}

/// What goes for good with an app that is removed.
#[derive(Serialize, ToSchema)]
pub struct GoneForGood {
    /// How many people the app knows by an id of their own.
    #[schema(example = 37)]
    ids: usize,
    /// Whether what was set up in it for SAML goes too, its addresses and its certificates. It is false of an app
    /// that nobody came to so, and that knows nobody by an id of their own.
    #[schema(example = true)]
    saml: bool,
    /// Of how many people an account there is known, or an address by which there can be one.
    #[schema(example = 0)]
    accounts: usize,
    /// Whether one of these accounts is known by its id. A yes to a known account goes too then. A yes to what a
    /// preview showed is not counted, since a person can say it again.
    #[schema(example = false)]
    accounts_known: bool,
}

const IDS: &str = "ids";
const SAML: &str = "saml";
const ACCOUNTS: &str = "accounts";
const ACCOUNTS_KNOWN: &str = "accounts_known";

/// The kinds of what goes, by the names of their fields.
pub fn kinds_of(goes: &ForGood) -> String {
    let ForGood {
        ids,
        saml,
        accounts,
        accounts_known,
    } = *goes;
    let kinds = [
        (IDS, ids > 0),
        (SAML, saml),
        (ACCOUNTS, accounts > 0),
        (ACCOUNTS_KNOWN, accounts_known),
    ];
    let kinds = kinds.into_iter().filter(|(_, goes)| *goes);
    kinds.map(|(kind, _)| kind).collect::<Vec<_>>().join(",")
}

/// The same read. An empty text is none.
pub fn known_kinds(value: &Value) -> Read<ForGood> {
    let mut known = ForGood::default();
    let kinds = text(value)?.split(',').map(str::trim);
    for kind in kinds.filter(|kind| !kind.is_empty()) {
        match kind {
            IDS => known.ids = 1,
            SAML => known.saml = true,
            ACCOUNTS => known.accounts = 1,
            ACCOUNTS_KNOWN => known.accounts_known = true,
            _ => {
                return wrong(
                    "Nothing of this kind goes for good with an app.",
                    format!(
                        "Give those of \"{IDS}\", \"{SAML}\", \"{ACCOUNTS}\" and \"{ACCOUNTS_KNOWN}\" that you know of, with commas between them."
                    ),
                );
            }
        }
    }
    Ok(known)
}

impl From<ForGood> for GoneForGood {
    fn from(lost: ForGood) -> Self {
        let ForGood {
            ids,
            saml,
            accounts,
            accounts_known,
        } = lost;
        Self {
            ids,
            saml,
            accounts,
            accounts_known,
        }
    }
}

#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what the log holds")]
pub struct AppBefore {
    id: Uuid,
    name: String,
    title: String,
    /// `there`, `another_id` when it calls itself something else by now, or `removed`.
    #[schema(example = "there")]
    now: String,
    /// The id of which the rest is said. It can have another one by now.
    saml_id: String,
    /// How many people it was told a name of.
    people: u32,
    /// What it was told last while it had the id, and every address where it took answers then.
    attributes: Vec<String>,
    addresses: Vec<String>,
    /// `same` when its names count for the app too, `another` when a person said that the two are two accounts
    /// with people of their own, `same_again` when that is over because one of them got another address, or
    /// `another_id` when its id is another one, so that only an address is the same.
    #[schema(example = "same")]
    account: String,
}

/// How many accounts in an app a yes is to, by what becomes of them. What there is none of is left out.
#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what the log holds")]
pub struct AgreedCounts {
    #[schema(nullable = false, example = 40)]
    make: Option<u32>,
    /// It was there, and becomes the one of whoever has its address.
    #[serde(rename = "match")]
    #[schema(nullable = false)]
    a_match: Option<u32>,
    #[schema(nullable = false)]
    change: Option<u32>,
    #[schema(nullable = false)]
    turn_off: Option<u32>,
    /// For good.
    #[schema(nullable = false)]
    delete: Option<u32>,
    /// It is as it should be.
    #[schema(nullable = false)]
    fits: Option<u32>,
}

#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what the log holds")]
pub struct WasCalled {
    id: Uuid,
    name: String,
    /// When they left the organization, if they were not in it.
    #[schema(value_type = Option<String>, format = DateTime, nullable = false)]
    left_at: Option<OffsetDateTime>,
}

/// What the app was answered.
#[derive(Serialize, ToSchema)]
#[schema(as = ToldApp)]
pub struct ToldAppShown {
    /// The standard's name for it.
    #[schema(example = "invalid_request")]
    error: String,
    #[schema(example = "This redirect_uri is not one of the app's.")]
    detail: String,
}

impl From<ToldApp> for ToldAppShown {
    fn from(told: ToldApp) -> Self {
        Self {
            error: told.error,
            detail: told.detail,
        }
    }
}

/// With a role it is the person, and with access it is one of the two others.
#[derive(ToSchema)]
#[serde(untagged)]
#[allow(dead_code, reason = "it describes what the log holds")]
pub enum Holding {
    Themselves(Who),
    Person {
        person: Who,
    },
    Group {
        group: Short,
    },
    /// The organization that an app was offered to.
    Organization(Short),
}

/// A setting as it was and as it became, as text.
#[derive(ToSchema)]
#[allow(dead_code, reason = "it describes what the log holds")]
pub struct Changed {
    #[schema(example = "oidc.redirect_addresses")]
    field: String,
    from: String,
    to: String,
}

impl From<Entry> for EntryShown {
    fn from(entry: Entry) -> Self {
        let mut details = serde_json::from_str(&entry.details).unwrap_or_else(|_| json!({}));
        if entry.kind == "app_opened" {
            tell_no_more_of_the_address(&mut details);
        }
        let actor = ActorShown::from(entry.actor);
        let event = event(&entry.kind, &details);
        let who = actor.name.as_deref().unwrap_or(match actor.kind {
            // Who it was there is not for this one to know.
            ActorKind::System
                if matches!(
                    event,
                    Some(
                        Event::AppOfferAnswered { .. }
                            | Event::AppChanged { .. }
                            | Event::AppClosedTo { .. }
                            | Event::AppRoleRemoved { .. }
                    )
                ) =>
            {
                "The other organization"
            }
            ActorKind::Operator => "Whoever runs Hallkeep",
            ActorKind::System => "Hallkeep",
            ActorKind::Agent => "An agent",
            ActorKind::Person => "Someone",
        });
        if let (Some(Event::AppRefused { reason, .. }), Some(details)) =
            (&event, details.as_object_mut())
        {
            // It is stored with what was missing, and one word is easier to decide by.
            details.insert("reason".to_owned(), reason.code().into());
        }
        if let (Some(Event::AppOpened { with, .. }), Some(details)) =
            (&event, details.as_object_mut())
            && !with.is_empty()
        {
            let with: Vec<_> = with.iter().map(|proven| proven.name()).collect();
            details.insert("with".to_owned(), with.into());
        }
        let mut sentence = sentence(who, &entry.kind, event.as_ref());
        if let Some(by) = &entry.allowed_by
            && entry.kind != "approval_answered"
        {
            sentence.push_str(&format!(" {} allowed it.", by.name));
        }
        let of_person = |one| Who::of(one, MembershipId::as_uuid);
        Self {
            sentence,
            id: entry.id.as_uuid(),
            at: entry.at,
            kind: entry.kind,
            actor,
            details,
            reference: entry.reference,
            key: entry.word.key.map(KeyId::as_uuid),
            plan: entry.word.plan.map(PlanId::as_uuid),
            approval: entry.word.approval.map(ApprovalId::as_uuid),
            on_word_of: entry.on_word_of.map(of_person),
            approved_by: entry.allowed_by.map(of_person),
        }
    }
}

/// An entry of an older version says whether the app was told the address, and nobody knows any more whether an
/// admin had changed that. So it says the same in both cases.
fn tell_no_more_of_the_address(details: &mut Value) {
    let Some(details) = details.as_object_mut() else {
        return;
    };
    details.remove("without");
    let scopes = details.get("scopes").and_then(Value::as_array);
    if scopes.is_some_and(|all| all.iter().any(|one| one == "email")) {
        details
            .entry("email")
            .or_insert_with(|| json!(EmailTold::NotSaid));
    }
}

/// None when it was written by a later version, before a way back to this one.
fn event(kind: &str, details: &Value) -> Option<Event> {
    let mut event = details.as_object().cloned().unwrap_or_default();
    event.insert("kind".to_owned(), kind.into());
    serde_json::from_value(Value::Object(event)).ok()
}

/// Which account at an outside login, by what its server says.
fn account(address: Option<&str>) -> String {
    address.map_or_else(String::new, |address| format!(" ({address})"))
}

/// What kind of line of a report on somebody who left it is. The entry has its id and no name.
fn ticked(line: &TickedLine) -> String {
    match line {
        TickedLine::App { .. } => "the line of an app".to_owned(),
        TickedLine::Key { .. } => "the line of an agent's key".to_owned(),
        TickedLine::Invitation { .. } => "the line of an invitation".to_owned(),
        TickedLine::Login { .. } => "the line of an outside login".to_owned(),
        TickedLine::File { file } => format!("the line of the file {file}"),
    }
}

fn sentence(who: &str, kind: &str, event: Option<&Event>) -> String {
    match event {
        Some(event) => format!("{who} {}.", did(event)),
        None => format!("{who}: {}.", kind.replace('_', " ")),
    }
}

/// Who had set a date of leaving.
fn who_set(by: &Maker) -> String {
    match by {
        Maker::Person(one) => one.name.clone(),
        Maker::Agent(one) => format!("the agent {}", one.name),
        Maker::Operator => "somebody at the machine".to_owned(),
    }
}

fn holder(holder: &Holder<Named<MembershipId>, Mention<GroupId>>) -> String {
    match holder {
        Holder::Person(person) => person.name.clone(),
        Holder::Group(group) => format!("the group {}", group.title),
    }
}

fn fields(changes: &[Change]) -> String {
    let word = |one: &Change| match one.field.as_str() {
        "given_name" => "first name".to_owned(),
        "family_name" => "last name".to_owned(),
        "needs_full_name" => "whether it needs a first and a last name".to_owned(),
        "colour" => "the colour".to_owned(),
        "line" => "the line of text".to_owned(),
        "picture" => "the picture".to_owned(),
        "picture_dark" => "the picture for dark screens".to_owned(),
        "help_address" => "the address for help".to_owned(),
        "terms_address" => "the address of the terms".to_owned(),
        "privacy_address" => "the address of the privacy notice".to_owned(),
        "sign_in_address" => "the address where people sign in".to_owned(),
        "address_attribute" => "the attribute with the email address".to_owned(),
        "name_attribute" => "the attribute with the name".to_owned(),
        "taken_because" => match one.to.as_str() {
            "key_may_be_known" => "since somebody else may have the key",
            _ => "since that server uses another certificate now",
        }
        .to_owned(),
        SIGN_UP_DOMAINS => "of which domains".to_owned(),
        SIGN_UP_WAITS => "whether they wait for a yes".to_owned(),
        SIGN_UP_OWN => "whether each makes an organization of their own".to_owned(),
        other => other.to_owned(),
    };
    let fields: Vec<_> = changes.iter().map(word).collect();
    fields.join(", ")
}

/// What an outside login is called, and where it leads whatever it is called.
fn leads_to(login: &Named<OutsideLoginId>, set_up: &OutsideLoginNoted) -> String {
    format!("{}, which leads to {}", login.name, where_to(set_up))
}

fn these_certificates(fingerprints: &[String]) -> String {
    let what = if fingerprints.len() == 1 {
        "the certificate"
    } else {
        "the certificates"
    };
    format!("{what} {}", listed(fingerprints))
}

pub(crate) fn where_to(set_up: &OutsideLoginNoted) -> &str {
    match (&set_up.issuer, set_up.kind.as_str()) {
        // Whoever sets it up writes the issuer as they like, and people are sent to the address.
        (_, "saml") => match &set_up.sign_in_address {
            Some(address) => host_in(address),
            None => "a server that is not named yet",
        },
        (Some(issuer), _) => issuer,
        (None, "github") => "GitHub",
        (None, _) => "Google",
    }
}

/// The role in an app that access came with.
fn with(role: &Option<String>) -> String {
    let role = role.as_ref();
    role.map_or_else(String::new, |role| format!(" with the role {role}"))
}

/// In a customer's log, that the app's key did it, which is no agent of that organization.
fn asked_by(by_app: &Option<Mention<AppId>>) -> String {
    let by_app = by_app.as_ref();
    by_app.map_or_else(String::new, |app| {
        format!(", by the key of the app {}", app.title)
    })
}

/// What an agent asked for, with whom or what it is about.
fn asked_for(what: &str, about: &Gravest) -> String {
    let Gravest {
        member,
        app,
        agent,
        address,
        role,
        outside_login,
        outside_field,
        kind_asked,
        ..
    } = about;
    let outside = outside_login.as_ref().map(|one| &one.name);
    let member = member.as_ref().map(|one| one.name.as_str());
    let app = app.as_ref().map(|one| format!("the app {}", one.title));
    let an_app = || app.clone().unwrap_or_else(|| "an app".to_owned());
    let login = || {
        outside.map_or_else(
            || "an outside login".to_owned(),
            |name| format!("the outside login {name}"),
        )
    };
    // One reason stands for several things, so the entry that it writes once it is done says which of them it is.
    let by_kind = match kind_asked.as_deref() {
        Some("organization_made") => Some(format!("open {} to a new customer", an_app())),
        Some("sign_up_turned_on") => Some(format!("let people sign up to {}", an_app())),
        Some("sign_up_changed") => Some(format!("let more people sign up to {}", an_app())),
        Some("customer_making_turned_on") => {
            Some(format!("let {} make its own customers", an_app()))
        }
        Some("domain_joins_changed") => {
            Some("let people with an address at a domain join by themselves".to_owned())
        }
        Some("app_offered") => Some(format!("open {} to another organization", an_app())),
        Some("front_check_ended") => Some(format!("end the front check of {}", an_app())),
        Some("outside_login_opened") => {
            Some(format!("open {} to the customers of {}", login(), an_app()))
        }
        Some("outside_login_closed") => Some(format!(
            "close {} to the customers of {}",
            login(),
            an_app()
        )),
        Some("outside_login_turned_off") => Some(format!("turn off {}", login())),
        Some("outside_login_removed") => Some(format!("remove {}", login())),
        _ => None,
    };
    let asked = by_kind.or_else(|| match (what, member, address, app.clone()) {
        ("makes_owner" | "makes_admin", Some(member), ..) => {
            let role = role.map_or("an admin", words::a);
            Some(format!("make {member} {role}"))
        }
        ("makes_owner" | "makes_admin", None, Some(address), _) => {
            let role = role.map_or("an admin", words::a);
            Some(format!("invite {address} as {role}"))
        }
        ("takes_high_role", Some(member), ..) => Some(match role {
            Some(role) => format!("make {member} no longer {}", words::a(*role)),
            None => format!("end the membership of {member}"),
        }),
        ("believes_others", ..) if outside_field.as_deref() == Some("sign_in_address") => outside
            .map(|name| {
                format!("send people to another address to sign in with the outside login {name}")
            }),
        ("believes_others", ..) if outside_field.is_some() => outside.map(|name| {
            format!("let people in by another certificate of the outside login {name}")
        }),
        ("stops_sign_in" | "changes_sign_in_rules", ..) if outside_field.is_some() => {
            outside.map(|name| format!("take a certificate away from the outside login {name}"))
        }
        ("believes_others", ..) => {
            outside.map(|name| format!("let people in by the outside login {name}"))
        }
        ("stops_sign_in", ..) if outside.is_some() => {
            outside.map(|name| format!("give the outside login {name} another secret"))
        }
        ("hands_link", _, Some(address), _) => {
            Some(format!("be handed a link to join as {address}"))
        }
        ("makes_key", ..) => {
            let agent = agent.as_ref();
            agent.map(|agent| format!("give the agent {} a key", agent.name))
        }
        ("changes_sign_in_rules", _, _, Some(app)) => {
            Some(format!("have less asked of whoever signs in to {app}"))
        }
        ("changes_sign_in_rules", ..) => Some("change how everyone signs in".to_owned()),
        // An entry from before does not say to whom.
        ("opens_to_others", ..) => Some(format!("open {} to others", an_app())),
        ("takes_in_app", _, _, Some(app)) => {
            Some(format!("take in {app} from another organization"))
        }
        ("lets_in_stranger", member, _, app) => {
            let who = member.unwrap_or("somebody");
            let to = app.unwrap_or_else(|| "an app".to_owned());
            Some(format!("let {who} into {to}, who came by themselves"))
        }
        ("shortens_log", ..) => Some("remove old entries of the audit log".to_owned()),
        ("loses_for_good", _, _, Some(app)) => {
            Some(format!("remove {app}, with what nobody can make again"))
        }
        ("loses_for_good", _, _, None) => {
            Some("remove an outside login, with what people connected".to_owned())
        }
        ("takes_from_many", ..) => about.count.map(|people| {
            let who = count(people, "person", "people");
            format!("take access from {who}")
        }),
        ("takes_from_others", ..) => Some("take access from another organization".to_owned()),
        ("stops_sign_in", _, _, Some(app)) => Some(format!(
            "change {app} so that nobody can sign in to it until something is changed there too"
        )),
        ("stops_sign_in", ..) if about.saml_key.is_some() => Some(
            "sign with another key for SAML, whose certificate each app has to have".to_owned(),
        ),
        ("sends_elsewhere", _, _, Some(app)) => {
            Some(format!("send people who open {app} elsewhere"))
        }
        ("changes_app_accounts", _, _, Some(app)) => {
            Some(format!("change what becomes of people's accounts in {app}"))
        }
        ("changes_way_in", Some(member), Some(address), _) => {
            Some(format!("give {member} the address {address}"))
        }
        ("changes_way_in", Some(member), None, _) => Some(format!("start a recovery for {member}")),
        ("changes_mail", ..) => Some("change how letters are sent".to_owned()),
        ("changes_leaving", Some(member), ..) => Some(format!(
            "set or take back the date on which {member} leaves"
        )),
        ("changes_sign_in_page", _, _, Some(app)) => {
            Some(format!("change what the sign-in page of {app} shows"))
        }
        ("changes_sign_in_page", ..) => Some("change what the sign-in page shows".to_owned()),
        // From before it was written down, or by a later version.
        _ => None,
    });
    let Some(asked) = asked else {
        return format!("asked for an approval ({})", what.replace('_', " "));
    };
    let more = about.more.map(|more| {
        let more = count(more, "more thing", "more things");
        format!(", and {more}")
    });
    format!("asked to {asked}{}", more.unwrap_or_default())
}

/// What went with an app and cannot be made again.
fn lost(for_good: &ForGood) -> String {
    let ForGood {
        ids,
        saml,
        accounts,
        // What it says is of how many. The entry itself has this.
        accounts_known: _,
    } = *for_good;
    let ids = (ids > 0).then(|| {
        let people = count(ids, "person", "people");
        format!("the ids of their own by which it knew {people}")
    });
    let saml = saml.then(|| "what was set up for SAML".to_owned());
    let accounts = (accounts > 0).then(|| {
        let people = count(accounts, "person", "people");
        format!("what was known of the accounts that {people} had or may have had in it")
    });
    let lost: Vec<_> = ids.into_iter().chain(saml).chain(accounts).collect();
    if lost.is_empty() {
        return String::new();
    }
    format!(", with {}", listed(&lost))
}

/// What a person answered an agent, with what it had asked for.
fn answered(approved: bool, of: &Answered) -> String {
    // An entry of an older version holds the answer alone.
    let (Some(agent), Some(what)) = (&of.asked_by, &of.what) else {
        let answer = if approved { "approved" } else { "refused" };
        return format!("{answer} what an agent asked for");
    };
    let answer = if approved { "yes" } else { "no" };
    let why = of.reason.as_deref();
    let why = why.map(|why| format!(", and said why: {}", quoted(why)));
    format!(
        "said {answer} to the agent {}, which {}{}",
        agent.name,
        asked_for(what, &of.about),
        why.unwrap_or_default()
    )
}

/// What a yes to the accounts in an app covers, as it is counted there.
pub fn accounts(counts: &BTreeMap<Kind, u32>) -> String {
    let each = counts.iter().map(|(kind, many)| {
        let (one, more) = match kind {
            Kind::Make => ("is made", "are made"),
            Kind::Match => (
                "is there and becomes theirs, opened again if it is closed",
                "are there and become theirs, opened again if they are closed",
            ),
            Kind::Change => ("is changed", "are changed"),
            Kind::TurnOff => ("is turned off", "are turned off"),
            Kind::Delete | Kind::DeleteAtOnce => ("is deleted for good", "are deleted for good"),
            Kind::Fits => ("stays as it is", "stay as they are"),
            Kind::Asks
            | Kind::AddressTaken
            | Kind::NotTold
            | Kind::Stays
            | Kind::OfOthers
            | Kind::OfNobody => ("is left alone", "are left alone"),
        };
        count(usize::try_from(*many).unwrap_or(usize::MAX), one, more)
    });
    let each: Vec<_> = each.collect();
    if each.is_empty() {
        "none so far".to_owned()
    } else {
        listed(&each)
    }
}

/// What someone did, after their name.
pub fn did(event: &Event) -> String {
    let app = |app: &Mention<AppId>| format!("the app {}", app.title);
    match event {
        Event::SessionStarted { by } => format!("signed in with {}", way_in(by.method())),
        Event::SessionSteppedUp { with } => {
            format!("also proved who they are with {}", proof(with))
        }
        Event::SessionEnded => "signed out".to_owned(),
        Event::SignInRefused { why } => format!(
            "was not signed in: {}",
            match why {
                SignInRefusal::PasskeyUnknown => "the passkey is not known",
                SignInRefusal::PasskeyFailed => "the passkey's answer was wrong",
                SignInRefusal::PasswordWrong => "the password was wrong",
                SignInRefusal::EmailCodeWrong => "the code from the email was wrong or had run out",
                SignInRefusal::SecondStepWrong => "the code of the second step was wrong",
                SignInRefusal::PersonDisabled => "their sign-in is turned off",
                SignInRefusal::NotAMember =>
                    "they are no member of the organization whose login it was",
                SignInRefusal::OutsideLoginChanged =>
                    "the outside login was removed, turned off or changed while they signed in",
            }
        ),
        Event::PasskeyAdded => "added a passkey".to_owned(),
        Event::AppOpened {
            app: one,
            email,
            not_kept,
            login,
            ..
        } => {
            let by = login.as_ref().map_or_else(String::new, |login| {
                format!(", by the outside login {}", login.name)
            });
            let more = match email {
                None | Some(EmailTold::Told) => "",
                Some(EmailTold::NotShown) => {
                    ", which asked for their address and was told none: they have not shown that the one they have here is theirs"
                }
                Some(EmailTold::NotSaid) => {
                    ", which asked for their address. Whether it was told one is not said here, since that can show which addresses somebody has elsewhere"
                }
            };
            let not_kept: Vec<_> = not_kept
                .iter()
                .map(|one| match one {
                    NotKept::Limits => "limits on the answer",
                    NotKept::AttributeSet => "one set of attributes of several",
                    NotKept::Way => "another way to sign in",
                    NotKept::Name => "another kind of name",
                })
                .collect();
            let not_kept = if not_kept.is_empty() {
                String::new()
            } else {
                let asked = not_kept.join(" and ");
                format!(". It asked for {asked}, which Hallkeep does not keep to")
            };
            format!("was signed in to {}{by}{more}{not_kept}", app(one))
        }
        Event::AppRequestRefused {
            app: one,
            why: fault,
            sent,
            allowed,
            ..
        } => {
            let of = one
                .as_ref()
                .map_or("an app that is not known".to_owned(), app);
            let why = match fault {
                RequestFault::SomeoneElse => "it asked for someone else".to_owned(),
                RequestFault::WayOfSignIn => "it insists on another way of signing in".to_owned(),
                other => {
                    let code = json!(other);
                    let code = code.as_str().unwrap_or_default().replace('_', " ");
                    format!("what it sent was wrong ({code})")
                }
            };
            let not = match fault {
                RequestFault::SignOutAddress | RequestFault::SignOutHint => "signed out by",
                _ => "signed in to",
            };
            let mut said = format!("was not {not} {of}: {why}");
            if let Some(sent) = sent {
                said.push_str(&format!(". It sent \"{sent}\""));
                if !allowed.is_empty() {
                    said.push_str(&format!(", and may send \"{}\"", allowed.join("\", \"")));
                }
            }
            said
        }
        Event::AppRefused {
            app: one, reason, ..
        } => format!(
            "was not let in to {} ({})",
            app(one),
            reason.code().replace('_', " ")
        ),
        Event::OrganizationMade {
            organization,
            for_app: None,
            ..
        } => format!("made the organization {}", organization.title),
        Event::OrganizationMade {
            organization,
            for_app: Some(one),
            their_id,
            had_by,
            had_app,
        } => {
            let before = match had_app {
                true => ", by somebody who belonged to another customer of it before",
                false => "",
            };
            let theirs = their_id.as_ref().map_or_else(String::new, |theirs| {
                let before = had_by.as_ref().map_or_else(String::new, |had| {
                    format!(", as it called {} before", whose(had, str::to_owned))
                });
                format!(", which calls it {}{before}", quoted(theirs))
            });
            format!(
                "made the organization {} as a customer of {}{theirs}{before}",
                organization.title,
                app(one)
            )
        }
        Event::OrganizationEnded { organization } => {
            format!("ended the organization {}", organization.title)
        }
        Event::OrganizationBroughtBack { organization } => {
            format!("brought the organization {} back", organization.title)
        }
        Event::DatabaseRestored { known_until, .. } => match known_until {
            Some(at) => format!(
                "restored the database from a backup that knows of nothing after {}",
                day_and_time(*at)
            ),
            None => "restored the database from a backup".to_owned(),
        },
        Event::RestoreLookedThrough => {
            "said that all was looked at after the database was restored".to_owned()
        }
        // Whoever did it is who joined.
        Event::SignedUp {
            app: one, domain, ..
        } => {
            let by = domain
                .as_ref()
                .map_or_else(String::new, |domain| format!(" by the domain {domain}"));
            format!("signed up to {} and joined{by}", app(one))
        }
        Event::JoinedByOutsideLogin { login, .. } => {
            format!("came by the outside login {} and joined", login.name)
        }
        Event::RecoveryLinkMade { owner } => {
            format!("made a link for {} to add a new passkey", owner.name)
        }
        Event::RoleGiven { to, role } => format!("gave {} the role {}", to.name, role.as_str()),
        Event::RoleTaken { from, role } => {
            format!("took the role {} from {}", role.as_str(), from.name)
        }
        Event::MembershipEnded {
            member, on_date, ..
        } => {
            let on = on_date.map_or("", |_| ", on the date that was set");
            format!("ended the membership of {}{on}", member.name)
        }
        Event::LeaveDateSet {
            member,
            at,
            instead_of,
            ..
        } => {
            let instead = instead_of.as_ref().map_or_else(String::new, |was| {
                let by = who_set(&was.by);
                format!(", instead of {}, which {by} set", day_and_time(was.at))
            });
            format!(
                "set {} to leave on {}{instead}",
                member.name,
                day_and_time(*at)
            )
        }
        Event::LeaveDateTakenBack {
            member, at, set_by, ..
        } => format!(
            "took back the date on which {} was to leave, {}, which {} set",
            member.name,
            day_and_time(*at),
            who_set(set_by)
        ),
        Event::LeaveDateHeld { member, at } => format!(
            "did not end the membership of {} on the date set, {}, since they are the only owner",
            member.name,
            day_and_time(*at)
        ),
        Event::DepartureTicked { member, line } => format!(
            "ticked {} as done on the report on {}",
            ticked(line),
            member.name
        ),
        Event::DepartureUnticked { member, line } => format!(
            "took back the tick at {} on the report on {}",
            ticked(line),
            member.name
        ),
        Event::DomainAdded { domain } => format!("added the domain {domain}"),
        Event::DomainProven { domain } => {
            format!("found the record of the domain {domain}, which is proven by it")
        }
        Event::DomainLost { domain } => format!(
            "has not seen the record of the domain {domain} for three days, so it is not proven any more"
        ),
        Event::DomainRemoved { domain } => format!("removed the domain {domain}"),
        Event::DomainJoinsChanged { domain, joins } => {
            let now = if *joins { "can" } else { "can no longer" };
            format!("changed who joins: people with an address at {domain} {now} join without being invited")
        }
        Event::NameRemoved { member, stays } => {
            let stays = if *stays {
                ", and what apps call them stays"
            } else {
                ""
            };
            format!("took out the name and address of {}{stays}", member.name)
        }
        Event::GroupAdded { group } => format!("added the group {}", group.title),
        Event::GroupRemoved { group } => {
            format!("removed the group {} and the access it had", group.title)
        }
        Event::GroupMemberAdded { group, member } => {
            format!("put {} in the group {}", member.name, group.title)
        }
        Event::GroupMemberRemoved { group, member } => {
            format!("took {} out of the group {}", member.name, group.title)
        }
        Event::AppAdded { app: one } => format!("added {}", app(one)),
        Event::AppChanged { app: one, changes } if says_tried_again(changes) => format!(
            "had Hallkeep try again what it could not do with accounts in {}",
            app(one)
        ),
        Event::AppChanged { app: one, changes } => match changes.as_slice() {
            [only] if only.field == "enabled" => {
                let how = if only.to == "true" { "on" } else { "off" };
                format!("turned {how} {}", app(one))
            }
            _ => format!("changed {} of {}", fields(changes), app(one)),
        },
        Event::AppRemoved { app: one, for_good } => {
            format!(
                "removed {} and all access to it{}",
                app(one),
                lost(for_good)
            )
        }
        Event::AppSecretMade {
            app: one,
            without_ids,
        } => {
            let without = if *without_ids {
                ", though no id of another login server was kept for it"
            } else {
                ""
            };
            format!(
                "made a new secret for {}, in place of the one before{without}",
                app(one)
            )
        }
        Event::AccessGiven {
            app: one,
            to,
            role,
            by_app,
        } => {
            let gave = format!("gave {} access to {}{}", holder(to), app(one), with(role));
            format!("{gave}{}", asked_by(by_app))
        }
        Event::AccessTaken {
            app: one,
            from,
            role,
            by_app,
        } => {
            let took = format!(
                "took access to {}{} from {}",
                app(one),
                with(role),
                holder(from)
            );
            format!("{took}{}", asked_by(by_app))
        }
        Event::AgentAdded {
            agent,
            role,
            client_id,
        } => {
            let (name, role) = (&agent.name, role.as_str());
            match client_id {
                Some(program) => {
                    format!(
                        "let in the program at {program} as the agent {name} with the role {role}"
                    )
                }
                None => format!("added the agent {name} with the role {role}"),
            }
        }
        Event::KeyMade { agent, .. } => format!("made a key for the agent {}", agent.name),
        Event::KeyEnded { agent, .. } => format!("ended a key of the agent {}", agent.name),
        Event::RingKeyAdded => "began to use a new ring key".to_owned(),
        Event::RingKeyLost { lost, .. } => {
            let lost: Vec<_> = lost.iter().map(|(what, count)| secret(what, *count)).collect();
            format!(
                "took out what was encrypted with a ring key that is lost: {}",
                lost.join(", ")
            )
        }
        Event::SigningKeyAdded { .. } => "added a signing key".to_owned(),
        Event::SigningKeyActivated { .. } => "began to sign with another signing key".to_owned(),
        Event::SigningKeyRetired { .. } => "stopped signing with a signing key".to_owned(),
        Event::SigningKeyRemoved { .. } => "removed a signing key".to_owned(),
        // 32b
        Event::SamlKeyAdded { .. } => "added a key for SAML".to_owned(),
        Event::SamlKeyActivated { back: true, .. } => {
            "went back to the key for SAML that signed before".to_owned()
        }
        Event::SamlKeyActivated {
            apps_stay: true, ..
        } => "began to sign with another key for SAML, while each app that was there stayed with its own"
            .to_owned(),
        Event::SamlKeyActivated { .. } => "began to sign with another key for SAML".to_owned(),
        Event::SamlAppKeyChanged { app, back, .. } => format!(
            "had {} answered with the {} key for SAML",
            app.title,
            if *back { "former" } else { "new" }
        ),
        Event::SamlKeyEnded { .. } => "ended a key for SAML".to_owned(),
        // 44
        Event::OutsideLoginAdded { login, set_up } => {
            format!("added the outside login {}", leads_to(login, set_up))
        }
        Event::OutsideLoginChanged {
            login,
            changes,
            set_up,
        } => {
            let known = &set_up.key_may_be_known;
            let stays = if hallkeep_core::takes_a_known_key(changes) && !known.is_empty() {
                format!(
                    ". It goes on believing {}, whose key others may have",
                    these_certificates(known)
                )
            } else {
                String::new()
            };
            format!(
                "changed the outside login {}: {}{stays}",
                leads_to(login, set_up),
                fields(changes)
            )
        }
        Event::OutsideLoginTried { login } => {
            format!("tried the outside login {}", login.name)
        }
        // Whose the account is stays unsaid: it is not theirs, and the log is kept longer than it was.
        Event::OutsideAccountRemoved { member, login } => format!(
            "removed an account{} that was not {}'s",
            login
                .as_ref()
                .map_or_else(String::new, |login| format!(" at {}", login.name)),
            member.name
        ),
        Event::OutsideLoginRemoved { login, set_up, .. } => {
            format!("removed the outside login {}", leads_to(login, set_up))
        }
        Event::OutsideLoginTurnedOn {
            login,
            set_up,
            kept,
            names_are_addresses,
            ..
        } => {
            let mut said = format!("turned on the outside login {}", leads_to(login, set_up));
            if !kept.is_empty() {
                said.push_str(&format!(
                    ", and kept {}, of which the last try shows nothing",
                    these_certificates(kept)
                ));
            }
            if *names_are_addresses {
                said.push_str(", and took it that its server tells people apart by their email address");
            }
            said
        }
        Event::OutsideLoginTurnedOff { login, set_up, .. } => {
            format!("turned off the outside login {}", leads_to(login, set_up))
        }
        Event::OutsideLoginOpened { login, app: one } => format!(
            "opened the outside login {} to the customers of {}",
            login.name,
            app(one)
        ),
        Event::OutsideLoginClosed { login, app: one } => format!(
            "closed the outside login {} to the customers of {}",
            login.name,
            app(one)
        ),
        Event::OutsideLoginConnected {
            login,
            address,
            certificate,
        } => {
            let signed = certificate.as_ref().map(|one| format!(", signed by the certificate {one}"));
            format!(
                "connected an account of theirs at {}{}{}",
                login.name,
                account(address.as_deref()),
                signed.unwrap_or_default()
            )
        }
        Event::OutsideLoginUsed { login, certificate } => format!(
            "signed in by the outside login {}, signed by the certificate {certificate}",
            login.name
        ),
        Event::OutsideLoginDisconnected { login, address } => format!(
            "took off the account that they had at {}{}",
            login.name,
            account(address.as_deref())
        ),
        Event::OutsideLoginRefused { login } => format!(
            "came by the outside login {}, and was not let in: they do not belong here any more",
            login.name
        ),
        Event::OutsideLoginFailed {
            login,
            why,
            brought_by_browser,
        } => {
            let says = match why.strip_prefix(FAULT_BY_SAML) {
                Some(why) => hallkeep_saml::outside::Fault::named(why).map(|fault| fault.to_string()),
                None => hallkeep_outside::Fault::named(why).map(|fault| fault.to_string()),
            };
            // The sentence that it stands in has its own full stop.
            let says = says.map(|says| says.trim_end_matches('.').to_owned());
            let why = says.unwrap_or_else(|| why.clone());
            let login = &login.name;
            if *brought_by_browser {
                format!(
                    "could not come in by the outside login {login}. Only the browser says why, and anybody can write that: try the login before you change anything. It says: {why}"
                )
            } else {
                format!("could not come in by the outside login {login}. {why}")
            }
        }
        // 32c
        Event::SamlPersonIdChanged {
            app,
            member,
            was,
            there,
            kept,
            ..
        } => {
            let others = was.iter().filter(|was| was.id != member.id);
            // Whoever has it at another account still is told after this.
            let stays = |one: &SamlIdHolder| {
                *kept && one.at.is_some() && there.iter().any(|held| held.person.id == one.id)
            };
            let others: Vec<_> = others.filter(|was| !stays(was)).collect();
            let elsewhere = others.iter().any(|was| was.at.is_some());
            let others: Vec<_> = others
                .into_iter()
                .map(|was| match &was.at {
                    Some(at) => format!("{} was in the app {at}", was.name),
                    None if elsewhere => format!("{} was there", was.name),
                    None => was.name.clone(),
                })
                .collect();
            let was = if was.is_empty() {
                String::new()
            } else if others.is_empty() {
                // They had it themselves, or nobody but whoever keeps it had it.
                if was.iter().any(|one| one.id == member.id) {
                    ", back to who they were there".to_owned()
                } else {
                    String::new()
                }
            } else if elsewhere {
                format!(", to who {}", others.join(" and then "))
            } else {
                format!(", to who {} was there", others.join(" and then "))
            };
            let there = there.iter().filter(|_| *kept).map(|held| {
                let (who, at) = (&held.person.name, &held.app.title);
                format!(", and {who} is called the same in the app {at}")
            });
            let there: String = there.collect();
            format!(
                "changed who {} is in the app {}{was}{there}",
                member.name, app.title
            )
        }
        // 31
        Event::MoveAgreed { .. } => "said yes to what comes from another login server".to_owned(),
        Event::MemberBrought {
            member,
            was_here,
            with_password,
        } => {
            let more = match (was_here, with_password) {
                (true, _) => ", who was here already",
                (false, true) => ", with the password that they had there",
                (false, false) => "",
            };
            format!("brought {} from another login server{more}", member.name)
        }
        Event::BroughtPasswordEnded { member } => format!(
            "ended the password that came with {} from another login server, since nobody used it in time",
            member.name
        ),
        Event::BroughtNameChanged { member } => format!(
            "changed the sign-in name that came with {} from another login server to the one that they have there by now",
            member.name
        ),
        Event::AppPersonIdKept { app, member } => format!(
            "kept who {} is in the app {}, as another login server had it",
            member.name, app.title
        ),
        // 32d
        Event::SamlNameRefused {
            app: one,
            was,
            elsewhere,
        } => {
            let mut whose: Vec<_> = was.iter().map(|was| was.name.as_str()).collect();
            if *elsewhere {
                whose.push("somebody of another organization");
            }
            let whose = if whose.is_empty() {
                "somebody else".to_owned()
            } else {
                whose.join(" and ")
            };
            format!(
                "could not open {}, which knows {whose} by what they would be called there",
                app(one)
            )
        }
        Event::SamlAnswerTooLong { app: one } => format!(
            "could not open {}: with all their groups and roles, what it is told of them is longer than an app takes. Have it told fewer of them",
            app(one)
        ),
        Event::SamlIdShared {
            app: one, others, ..
        } => {
            let each = others.iter().filter(|other| other.app.id != one.id);
            let each = each.map(|other| {
                let other_account = match other.account {
                    SamlAccount::Same => "",
                    SamlAccount::Another => ", as another account there",
                    SamlAccount::SameAgain => ", no longer as another account there",
                    SamlAccount::AnotherId => ", which has another id",
                };
                app(&other.app) + other_account
            });
            let each: Vec<_> = each.collect();
            if each.is_empty() {
                format!(
                    "gave {} another id than the one that it had people under",
                    app(one)
                )
            } else {
                let mut accounts = others.iter().map(|other| other.account);
                let how = if accounts.all(|one| one == SamlAccount::AnotherId) {
                    "gets its answers at the same server as"
                } else {
                    "can be taken for"
                };
                format!("set up {}, which {how} {}", app(one), each.join(" and "))
            }
        }
        // 33
        Event::AccountsAgreed {
            app: one,
            part,
            counts,
            ..
        } => match part {
            Part::Usual => format!(
                "had the accounts in {} looked after: {}",
                app(one),
                accounts(counts)
            ),
            Part::Deletions => {
                format!("had accounts in {} deleted: {}", app(one), accounts(counts))
            }
        },
        Event::AccountDeletionSent {
            app: one,
            member,
            agreed,
            ..
        } => {
            let since = if *agreed {
                ", as somebody had said yes to"
            } else {
                ", who can open it no more"
            };
            format!(
                "told {} to delete the account of {}{since}",
                app(one),
                member.name
            )
        }
        Event::AccountWriteSent {
            app: one,
            member,
            did,
        } => {
            let does = match did {
                AccountDid::Made => "make an account for",
                AccountDid::Changed => "change the account of",
                AccountDid::TurnedOff => "turn off the account of",
                AccountDid::Deleted => "delete the account of",
            };
            format!("asks {} to {does} {}", app(one), member.name)
        }
        Event::AccountWritten {
            app: one,
            member,
            did,
        } => {
            let (name, app) = (&member.name, app(one));
            match did {
                AccountDid::Made => format!("makes an account for {name} in {app}"),
                AccountDid::Changed => format!("changes the account of {name} in {app}"),
                AccountDid::TurnedOff => format!("turns off the account of {name} in {app}"),
                AccountDid::Deleted => format!("deletes the account of {name} in {app}"),
            }
        }
        Event::AccountStays { app: one, member } => format!(
            "leaves the account of {} in {} as it is, because they still have this app",
            member.name,
            app(one)
        ),
        Event::AccountAnswered {
            app: one,
            member,
            answer,
            had_by,
            ..
        } => {
            let (app, whose) = (app(one), member.name.as_str());
            match answer {
                YesTo::Theirs => format!("said which account in {app} is that of {whose}"),
                YesTo::TakeOver if let Some(had) = had_by => format!(
                    "gave {whose} an account in {app} that had the id of {}, who had left",
                    had.name
                ),
                YesTo::TakeOver => format!(
                    "gave {whose} an account in {app} that another system looked after, or that was somebody else's"
                ),
                YesTo::HandOver => match had_by {
                    Some(had) => format!(
                        "said that an account in {app} is that of {whose} now, and not of {} any more",
                        had.name
                    ),
                    None => format!("gave {whose} an account in {app} that was somebody else's"),
                },
                YesTo::TurnOff => format!("had the account of {whose} in {app} closed"),
                YesTo::Delete => format!("had the account of {whose} in {app} deleted"),
                YesTo::NotTheirs => {
                    format!("said that an account in {app} is not that of {whose}")
                }
            }
        }
        // 10b
        Event::TriesRefused {
            what,
            count,
            app: one,
        } => {
            let at = one.as_ref().map(|one| format!(" at {}", app(one)));
            let did = match what.as_str() {
                // Each of them was looked at, and has no entry of its own.
                "app_request" | "app_refused" | "saml_name" => {
                    format!("counted {count} more refusals")
                }
                _ => format!("did not look at {count} tries"),
            };
            let what = what.replace('_', " ");
            format!("{did}{} ({what})", at.unwrap_or_default())
        }
        // 11
        Event::AppSignedOut { app: one, .. } => format!("was signed out of {}", app(one)),
        Event::RefreshReplayed { app: one, .. } => format!(
            "was signed out of {}, which sent a refresh token that had been replaced, so it may be stolen",
            app(one)
        ),
        Event::SignOutNotTold {
            app: one,
            why,
            since,
            given_up,
        } => {
            let since = since.format(&Rfc3339).unwrap_or_default();
            let then = match given_up {
                0 => "It is tried again for a day".to_owned(),
                1 => "One that it was to be told of is given up".to_owned(),
                count => format!("{count} that it was to be told of are given up"),
            };
            format!(
                "could not tell {} that people signed out, since {since}. {then}. {why}",
                app(one)
            )
        }
        // 12
        Event::PasskeyRemoved => "removed a passkey".to_owned(),
        Event::PasswordSet => "set a password".to_owned(),
        Event::PasswordRemoved => "removed their password".to_owned(),
        Event::SecondStepSet => "set up a second step".to_owned(),
        Event::SecondStepRemoved => "removed their second step".to_owned(),
        Event::RecoveryCodesMade => "made new recovery codes".to_owned(),
        Event::RecoveryCodesRemoved { why } => {
            let why = match why {
                CodesGone::StepRemoved => "removed their second step",
                CodesGone::Recovered => "came back by a recovery",
                CodesGone::Joined => {
                    "joined another organization and did not say that they are theirs"
                }
            };
            format!("lost their recovery codes, because they {why}")
        }
        Event::SignedOutElsewhere => {
            "was signed out on their other devices, because they joined another organization"
                .to_owned()
        }
        Event::RecoveryStarted { member } => format!("started a recovery for {}", member.name),
        Event::RecoveryStopped { member } => format!("stopped the recovery of {}", member.name),
        Event::Recovered => "came back by a recovery".to_owned(),
        // 13
        Event::InvitationMade {
            address,
            role,
            app,
            app_role,
            by_app,
            ..
        } => {
            let role = role.as_str();
            let in_it = app_role.as_ref().map_or_else(String::new, |role| {
                format!(" with the role {role}")
            });
            let opens = app.as_ref().map_or_else(String::new, |app| {
                format!(", to open {}{in_it} once they join", app.title)
            });
            format!(
                "invited {address} with the role {role}{opens}{}",
                asked_by(by_app)
            )
        }
        Event::InvitationEnded { address, .. } => format!("ended the invitation of {address}"),
        // Whoever did it is who joined.
        Event::InvitationAccepted { .. } => "accepted an invitation and joined".to_owned(),
        Event::MemberChanged { member, changes } => {
            format!("changed {} of {}", fields(changes), member.name)
        }
        Event::AddressVouched { member } => {
            format!("vouched for the address of {}", member.name)
        }
        Event::AddressTakenBack { member } => {
            format!("took back that the address is {}'s", member.name)
        }
        Event::AddressGivenUp { address } => {
            format!("said that {address} is not theirs any more")
        }
        Event::MailSettingsChanged { changes } => {
            format!("changed {} of the mail settings", fields(changes))
        }
        Event::MailSettingsRemoved => "removed the mail settings".to_owned(),
        Event::LookChanged { app: one, changes } => {
            let whose = one
                .as_ref()
                .map_or_else(|| "the organization".to_owned(), app);
            format!("changed {} of the look of {whose}", fields(changes))
        }
        // 14
        Event::OrganizationChanged { changes } => {
            format!("changed {} of the organization", fields(changes))
        }
        Event::SignInRulesChanged { changes } => {
            format!("changed {} of the sign-in rules", fields(changes))
        }
        Event::GroupChanged { group, changes } => {
            format!("changed {} of the group {}", fields(changes), group.title)
        }
        Event::AppRoleAdded { app: one, role } => {
            format!("added the role {role} to {}", app(one))
        }
        Event::AppRoleChanged {
            app: one,
            role,
            changes,
        } => format!(
            "changed {} of the role {role} in {}",
            fields(changes),
            app(one)
        ),
        Event::AppRoleRemoved { app: one, role } => {
            format!("removed the role {role} from {}", app(one))
        }
        Event::AppOffered { app: one, to } => {
            format!("offered {} to the organization {}", app(one), to.title)
        }
        Event::SignUpTurnedOn {
            app: one,
            into,
            domains,
            waits,
        } => {
            let who = if domains.is_empty() {
                String::new()
            } else {
                format!(" with an address at {}", domains.join(", "))
            };
            let waits = if *waits {
                ", and wait there for a yes"
            } else {
                ""
            };
            let into = match into {
                Some(into) => format!("then belong to the organization {}", into.title),
                None => "each make an organization of their own".to_owned(),
            };
            format!("let people{who} sign up to {}, who {into}{waits}", app(one))
        }
        Event::SignUpChanged { app: one, changes } => {
            format!(
                "changed who can sign up to {}: {}",
                app(one),
                fields(changes)
            )
        }
        Event::SignUpTurnedOff { app: one } => {
            format!("let nobody new sign up to {}", app(one))
        }
        Event::CustomerMakingTurnedOn { app: one } => format!(
            "let the app's own key make customers of {} without asking anybody",
            app(one)
        ),
        Event::CustomerMakingTurnedOff { app: one } => format!(
            "had the app's own key ask a person again before it makes a customer of {}",
            app(one)
        ),
        Event::CustomerInvited { app: one, customer } => format!(
            "invited somebody to the customer {} of {}",
            customer.title,
            app(one)
        ),
        Event::CustomerChanged {
            app: one,
            customer,
            their_id,
            was,
            had_by,
        } => {
            let was = was.as_ref().map(|was| quoted(was));
            match their_id {
                Some(theirs) => {
                    let mut before =
                        was.map_or_else(String::new, |was| format!(", in place of {was}"));
                    if let Some(had) = had_by {
                        before += &format!(", as it called {} before", whose(had, str::to_owned));
                    }
                    format!(
                        "wrote down that {} calls the customer {} {}{before}",
                        app(one),
                        customer.title,
                        quoted(theirs)
                    )
                }
                None => format!(
                    "took off the id {} that {} had for the customer {}",
                    was.unwrap_or_default(),
                    app(one),
                    customer.title
                ),
            }
        }
        Event::AppOfferAnswered {
            app: one,
            by,
            accepted,
            ..
        } => format!(
            "{} {} for the organization {}",
            if *accepted {
                "accepted the offer of"
            } else {
                "declined the offer of"
            },
            app(one),
            by.title
        ),
        Event::AppClosedTo {
            app: one,
            organization,
        } => format!(
            "closed {} to the organization {}",
            app(one),
            organization.title
        ),
        // 15
        Event::FrontCheckAdded { app: one, .. } => format!("put a front check before {}", app(one)),
        Event::ProxyKeyMade { app: one } => format!(
            "made a new key for the proxy of {}, in place of the one before",
            app(one)
        ),
        Event::FrontCheckEnded { app: one, .. } => format!("ended the front check of {}", app(one)),
        Event::HostFreed { app: one, host } => format!(
            "freed the host {host} for others, which ended the front check of {}",
            app(one)
        ),
        Event::FrontCheckChanged { app: one, changes } => {
            format!(
                "changed {} of the front check of {}",
                fields(changes),
                app(one)
            )
        }
        // 16
        Event::PlanApplied { file, .. } if file.is_empty() => "applied a plan".to_owned(),
        Event::PlanApplied { file, .. } => format!("applied a plan from the file {file}"),
        // 17
        Event::ApprovalAsked { what, about, .. } => asked_for(what, about),
        Event::ApprovalAnswered { approved, of, .. } => answered(*approved, of),
        Event::AgentEnded { agent } => format!("ended the agent {} and its keys", agent.name),
        // 25b
        // Whoever did it is who asked.
        Event::AccessAsked { app: one, .. } => format!("asked for access to {}", app(one)),
        Event::AccessDeclined { member, app: one } => {
            format!(
                "said no to {}, who asked for access to {}",
                member.name,
                app(one)
            )
        }
    }
}

/// What somebody proved who they are with.
pub(crate) fn proof(with: &Proven) -> &'static str {
    match with {
        Proven::SignIn(by) => way_in(by.method()),
        Proven::SecondStep(SecondStep::Totp) => "a code from their phone",
        Proven::SecondStep(SecondStep::RecoveryCode) => "a recovery code",
    }
}

pub(crate) fn way_in(by: hallkeep_core::Method) -> &'static str {
    use hallkeep_core::Method;
    match by {
        Method::Passkey => "a passkey",
        Method::Password => "a password",
        Method::EmailCode => "a code from an email",
        Method::OutsideLogin => "an outside login",
        Method::OutsideLoginOfApp => "the app's login at Google or GitHub",
    }
}

/// One of the kinds there are.
fn kind(value: &Value) -> Read<String> {
    let sent = text(value)?;
    if Event::KINDS.contains(&sent) {
        return Ok(sent.to_owned());
    }
    wrong(
        "There is no such kind of entry.",
        format!("Give one of: {}.", Event::KINDS.join(", ")),
    )
}

/// As somebody types it who was told it: in small letters, without the hyphen, or with one of the
/// letters that a reference never has because they look like a digit.
pub(crate) fn reference(value: &Value) -> Read<String> {
    let sent = text(value)?.trim().replace('-', "").to_ascii_uppercase();
    let mut sent = sent.replace('O', "0").replace(['I', 'L'], "1");
    if sent.len() == 8 && sent.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        sent.insert(4, '-');
        return Ok(sent);
    }
    wrong(
        "This is not a reference.",
        "Give the one that the person was shown, such as 7KQ2-M4XD.",
    )
}

pub(crate) fn moment(value: &Value) -> Read<OffsetDateTime> {
    // A plus that is not written %2B arrives as a space.
    let sent = text(value)?.replace(' ', "+");
    let time = OffsetDateTime::parse(&sent, &Rfc3339).ok();
    // The last hours of the year 9999 are past the end of the calendar somewhere else.
    let time = time.and_then(|time| time.checked_to_offset(UtcOffset::UTC));
    time.map_or_else(
        || {
            wrong(
                "This is not a time with its date and time zone.",
                "Give one such as 2027-01-10T09:30:00Z.",
            )
        },
        Ok,
    )
}

/// What was asked for, in what is left of the query.
fn filter(mut query: Fields) -> Result<EntryFilter, Problem> {
    const WHO: &str = "the list it is in, or from \"actor\" and \"details\" of an entry";
    let about = query.may("about", |value| {
        let fewer = "Give two of them, and look for the others in what comes.";
        let read = |value: &Value| an_id(value, |id| id, WHO);
        if let Some([one]) = value.as_array().map(Vec::as_slice) {
            return Ok(vec![read(one)?]);
        }
        each(value, MOST_ABOUT, fewer, read)
    });
    let mut about = about.into_iter().flatten();
    let one = about.next();
    let filter = EntryFilter {
        kind: query.may("kind", kind),
        actor: query.may("actor", |value| an_id(value, |id| id, WHO)),
        about: one,
        also_about: about.next().filter(|other| Some(*other) != one),
        reference: query.may("reference", reference),
        from: query.may("from", moment),
        until: query.may("until", moment),
    };
    if let (Some(from), Some(until)) = (filter.from, filter.until)
        && from >= until
    {
        query.fault(
            "until",
            "This is not after \"from\", so nothing could be between them.",
            "Give a later time here, or an earlier one there.",
        );
    }
    query.done(Some(filter))
}

/// How many entries are read at once for an export.
const AT_ONCE: u16 = 1000;
/// How many exports a person or an agent can have at once, whatever keys it has...
const EXPORTS_OF_ONE: usize = 2;
/// ...how many all agents of an organization together, because one person can have any number of them...
const EXPORTS_OF_AGENTS: usize = 2;
/// ...how many an organization, so that one person with all agents leaves the others some...
const EXPORTS_OF_ORGANIZATION: usize = 6;
/// ...and how many there can be in one copy of the program. What is sent and not yet read is held in
/// memory, which for each is up to a megabyte.
const EXPORTS: usize = 16;
/// An export of which nothing was taken for so long is given up as soon as another one asks for its place.
const UNREAD_FOR: Duration = Duration::from_secs(120);

/// The exports that are being read.
#[derive(Default)]
pub struct Exports(Mutex<Vec<Reading>>);

struct Reading {
    id: Uuid,
    by: (OrganizationId, Actor),
    /// When something of it was last asked for.
    at: Instant,
}

/// An export's place among the others. It ends with this.
struct Place {
    id: Uuid,
    exports: Arc<Exports>,
}

impl Exports {
    fn reading(&self) -> MutexGuard<'_, Vec<Reading>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A place for one more, or None when there are too many.
    fn begin(self: &Arc<Self>, by: (OrganizationId, Actor), now: Instant) -> Option<Place> {
        let mut reading = self.reading();
        reading.retain(|one| now.saturating_duration_since(one.at) < UNREAD_FOR);
        let of_organization = reading.iter().filter(|one| one.by.0 == by.0).count();
        let own = reading.iter().filter(|one| one.by == by).count();
        let agent = |actor: &Actor| matches!(actor, Actor::Agent(_));
        let agents = reading.iter();
        let agents = agents.filter(|one| one.by.0 == by.0 && agent(&one.by.1));
        if own >= EXPORTS_OF_ONE
            || agent(&by.1) && agents.count() >= EXPORTS_OF_AGENTS
            || of_organization >= EXPORTS_OF_ORGANIZATION
            || reading.len() >= EXPORTS
        {
            return None;
        }
        let id = Uuid::now_v7();
        reading.push(Reading { id, by, at: now });
        Some(Place {
            id,
            exports: self.clone(),
        })
    }
}

impl Place {
    /// Something of it is asked for. False when it was given up meanwhile.
    fn goes_on(&self, now: Instant) -> bool {
        let mut reading = self.exports.reading();
        let own = reading.iter_mut().find(|one| one.id == self.id);
        own.map(|own| own.at = now).is_some()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.exports.reading().retain(|one| one.id != self.id);
    }
}

/// Where an export has come to.
struct Export<S> {
    call: Call<S>,
    filter: EntryFilter,
    place: Place,
    /// What was read before the answer began.
    first: Option<Listed<Entry>>,
    after: Option<EntryId>,
    done: bool,
}

impl<S: Storage> Export<S> {
    /// The next lines. Nothing is read before somebody asks for it, so a slow reader holds nothing here.
    async fn lines(&mut self) -> Result<String, Problem> {
        if !self.place.goes_on(Instant::now()) {
            return Err(Problem::new(
                Code::TooManyExports,
                "Nothing of this export was read for too long, and another one took its place.",
                "Begin it again, and read it without a pause.",
            ));
        }
        let page = if let Some(first) = self.first.take() {
            first
        } else {
            let page = Page {
                after: self.after,
                limit: AT_ONCE,
            };
            let (storage, by) = (&self.call.storage, &self.call.by);
            let page = storage.entries(by, &self.filter, page).await;
            page.map_err(failed)?
        };
        // After it was read and before it is sent, so nothing leaves that was read by someone who may not.
        if !self.may_go_on().await? {
            return Err(NotAllowed::Permission.into());
        }
        self.after = page.items.last().map(|entry| entry.id);
        self.done = !page.more;
        let mut lines = String::new();
        for entry in page.items {
            lines += &serde_json::to_string(&EntryShown::from(entry)).map_err(Problem::failed)?;
            lines.push('\n');
        }
        Ok(lines)
    }

    /// Whether the caller would still be let in to read this, if they asked now.
    async fn may_go_on(&self) -> Result<bool, Problem> {
        let (storage, by) = (&self.call.storage, &self.call.by);
        let role = match by.through() {
            Through::Session { person, session } => {
                let now = OffsetDateTime::now_utc();
                let decision = decide_inside(storage, person, by.organization(), session, now);
                let decision = decision.await.map_err(failed)?;
                decision.ok().map(|by| by.role())
            }
            Through::Key(_) => storage.key_role(by).await.map_err(failed)?,
            Through::Machine => Some(by.role()),
        };
        Ok(role.is_some_and(|role| role.may(Permission::ReadAuditLog)))
    }
}

async fn export<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let filter = filter(std::mem::take(&mut call.query))?;
    let place = call
        .exports
        .begin((call.by.organization(), call.by.actor()), Instant::now());
    let place = place.ok_or_else(|| Problem {
        retry_after: Some(30),
        ..Problem::new(
            Code::TooManyExports,
            format!(
                "A person can have {EXPORTS_OF_ONE} exports at once, all agents of an organization together {EXPORTS_OF_AGENTS}, an organization {EXPORTS_OF_ORGANIZATION}, and Hallkeep {EXPORTS}."
            ),
            "Wait until one is done, or stop one that nobody reads. Then try again.",
        )
    })?;
    // The first one before the answer begins, because what is wrong can still be said then.
    let page = Page {
        after: None,
        limit: AT_ONCE,
    };
    let first = call.storage.entries(&call.by, &filter, page).await;
    let begin = Export {
        first: Some(first.map_err(failed)?),
        call,
        filter,
        place,
        after: None,
        done: false,
    };
    let lines = stream::try_unfold(begin, async |mut export| {
        if export.done {
            return Ok(None);
        }
        match export.lines().await {
            Ok(lines) => Ok(Some((lines, export))),
            Err(problem) => {
                let code = problem.code.as_str();
                tracing::warn!(code, "an export of the log was cut off");
                Err(std::io::Error::other(code))
            }
        }
    });
    Ok(Answer::lines(Body::from_stream(lines)))
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("entry", EntryId::from_uuid, Thing::Entry)?;
    let entry = call.storage.entry(&call.by, id).await.map_err(failed)?;
    Ok(Answer::of(&EntryShown::from(entry)))
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page(&mut query, EntryId::from_uuid);
    let filter = filter(query)?;
    let entries = call.storage.entries(&call.by, &filter, page).await;
    let entries = entries.map_err(failed)?;
    let entries = List::of(entries, |one| one.id.as_uuid(), EntryShown::from);
    Ok(Answer::of(&entries))
}

/// What a ring key was lost for, as whoever has to enter it again knows it.
fn secret(what: &str, count: u32) -> String {
    let (one, more) = match what {
        "mail_password" => (
            "the password of the mail server",
            "passwords of mail servers",
        ),
        "app_token" => (
            "the token of an app for accounts",
            "tokens of apps for accounts",
        ),
        "outside_secret" => (
            "the secret of an outside login",
            "secrets of outside logins",
        ),
        "saml_key" => ("a key for SAML", "keys for SAML"),
        "approval" => (
            "a request that waited for a yes",
            "requests that waited for a yes",
        ),
        "second_step" => ("an authenticator app", "authenticator apps"),
        "letter" => ("a letter that waited", "letters that waited"),
        "signing_key" => ("a signing key", "signing keys"),
        "ring_check" => ("the mark of the ring key", "marks of ring keys"),
        _ => (
            "something that somebody was in the middle of",
            "things that people were in the middle of",
        ),
    };
    if count == 1 {
        one.to_owned()
    } else {
        format!("{count} {more}")
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{AgentId, SamlNameHeld};

    use super::*;

    /// Two crates have a fault of this name, and each says something else.
    #[test]
    fn why_nobody_came_in_is_told_in_the_words_of_the_way_they_came() {
        let told = |why: &str| {
            let login =
                json!({ "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e", "name": "Northwind" });
            let details = json!({ "login": login, "why": why });
            did(&event("outside_login_failed", &details).unwrap())
        };
        for (why, says) in [
            (
                "saml_not_signed",
                "The answer is not signed as Hallkeep needs it",
            ),
            ("saml_too_old-437", "The answer counted until 7 minutes ago"),
            (
                "not_signed",
                hallkeep_outside::Fault::NotSigned
                    .to_string()
                    .trim_end_matches('.'),
            ),
            // Of a later version.
            ("saml_of_a_later_version", "saml_of_a_later_version"),
            ("another_of_a_later_version", "another_of_a_later_version"),
        ] {
            let told = told(why);
            let begins = format!("could not come in by the outside login Northwind. {says}");
            assert!(told.starts_with(&begins), "{told}");
            assert!(!told.ends_with('.'), "{told}");
        }
    }

    /// What was written down before the log had whom it is about, or by a later version, is still told.
    #[test]
    fn what_an_agent_asked_for_is_told_with_what_there_is_to_tell() {
        let told = |details: Value| did(&event("approval_asked", &details).unwrap());
        let id = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";
        let ana = json!({ "id": id, "name": "Ana Duarte" });
        let northwind = json!({ "id": id, "name": "Northwind" });
        for (details, says) in [
            (
                json!({ "approval": id, "what": "makes_admin" }),
                "asked for an approval (makes admin)",
            ),
            (
                json!({ "approval": id, "what": "stops_sign_in" }),
                "asked for an approval (stops sign in)",
            ),
            (
                json!({ "approval": id, "what": "stops_sign_in", "saml_key": id }),
                "asked to sign with another key for SAML, whose certificate each app has to have",
            ),
            (
                json!({ "approval": id, "what": "of_tomorrow", "member": ana, "more": 2 }),
                "asked for an approval (of tomorrow)",
            ),
            (
                json!({ "approval": id, "what": "makes_admin", "member": ana, "role": "admin", "more": 1 }),
                "asked to make Ana Duarte an admin, and 1 more thing",
            ),
            (
                json!({ "approval": id, "what": "takes_high_role", "member": ana, "role": "owner" }),
                "asked to make Ana Duarte no longer an owner",
            ),
            (
                json!({ "approval": id, "what": "changes_way_in", "member": ana }),
                "asked to start a recovery for Ana Duarte",
            ),
            (
                json!({ "approval": id, "what": "hands_link", "address": "ana@example.com", "role": "member" }),
                "asked to be handed a link to join as ana@example.com",
            ),
            (
                json!({ "approval": id, "what": "makes_key", "agent": { "id": id, "name": "deploy" } }),
                "asked to give the agent deploy a key",
            ),
            (
                json!({ "approval": id, "what": "opens_to_others", "kind_asked": "sign_up_changed" }),
                "asked to let more people sign up to an app",
            ),
            (
                json!({ "approval": id, "what": "opens_to_others", "kind_asked": "customer_making_turned_on" }),
                "asked to let an app make its own customers",
            ),
            (
                json!({ "approval": id, "what": "opens_to_others", "kind_asked": "app_offered" }),
                "asked to open an app to another organization",
            ),
            (
                json!({ "approval": id, "what": "opens_to_others", "kind_asked": "organization_made" }),
                "asked to open an app to a new customer",
            ),
            (
                json!({ "approval": id, "what": "opens_to_others", "kind_asked": "domain_joins_changed" }),
                "asked to let people with an address at a domain join by themselves",
            ),
            (
                json!({ "approval": id, "what": "opens_to_others", "outside_login": northwind, "kind_asked": "outside_login_opened" }),
                "asked to open the outside login Northwind to the customers of an app",
            ),
            (
                json!({ "approval": id, "what": "changes_sign_in_rules", "outside_login": northwind, "kind_asked": "outside_login_turned_off" }),
                "asked to turn off the outside login Northwind",
            ),
            (
                json!({ "approval": id, "what": "changes_sign_in_rules", "outside_login": northwind, "kind_asked": "outside_login_closed" }),
                "asked to close the outside login Northwind to the customers of an app",
            ),
            (
                json!({ "approval": id, "what": "loses_for_good", "outside_login": northwind, "kind_asked": "outside_login_removed" }),
                "asked to remove the outside login Northwind",
            ),
            (
                json!({ "approval": id, "what": "changes_sign_in_rules", "kind_asked": "front_check_ended" }),
                "asked to end the front check of an app",
            ),
            (
                json!({ "approval": id, "what": "stops_sign_in", "outside_login": northwind }),
                "asked to give the outside login Northwind another secret",
            ),
            (
                json!({ "approval": id, "what": "stops_sign_in", "outside_login": northwind, "outside_field": "certificates" }),
                "asked to take a certificate away from the outside login Northwind",
            ),
            (
                json!({ "approval": id, "what": "changes_sign_in_rules", "outside_login": northwind, "outside_field": "certificates" }),
                "asked to take a certificate away from the outside login Northwind",
            ),
            (
                json!({ "approval": id, "what": "believes_others", "outside_login": northwind, "outside_field": "certificates" }),
                "asked to let people in by another certificate of the outside login Northwind",
            ),
            (
                json!({ "approval": id, "what": "believes_others", "outside_login": northwind, "outside_field": "sign_in_address" }),
                "asked to send people to another address to sign in with the outside login Northwind",
            ),
            (
                json!({ "approval": id, "what": "believes_others", "outside_login": northwind }),
                "asked to let people in by the outside login Northwind",
            ),
        ] {
            assert_eq!(told(details), says);
        }
    }

    /// What the login is called stands before the reason, or both read as one name.
    #[test]
    fn a_certificate_that_goes_is_told_with_the_reason_last() {
        let id = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";
        for (because, reason) in [
            ("key_may_be_known", "since somebody else may have the key"),
            ("replaced", "since that server uses another certificate now"),
        ] {
            let details = json!({
                "login": { "id": id, "name": "Northwind" },
                "changes": [
                    { "field": "certificates", "from": "AB:CD, EF:01", "to": "EF:01" },
                    { "field": "taken_because", "from": "", "to": because },
                ],
                "set_up": {
                    "kind": "saml", "sign_in_address": "https://sso.northwind.example/in", "lets_in": "here_or_invited",
                    "on": true,
                },
            });
            assert_eq!(
                did(&event("outside_login_changed", &details).unwrap()),
                format!(
                    "changed the outside login Northwind, which leads to sso.northwind.example: certificates, {reason}"
                )
            );
        }
    }

    /// Whether it was told or not cannot be read from what an older version wrote.
    #[test]
    fn an_old_entry_says_the_same_whether_an_app_was_told_the_address() {
        let shown = |scopes: Value, without: Value| {
            let mut details = json!({ "scopes": scopes, "without": without });
            tell_no_more_of_the_address(&mut details);
            details
        };
        let asked = json!(["openid", "email"]);
        for without in [json!([]), json!(["email"])] {
            assert_eq!(
                shown(asked.clone(), without.clone()),
                json!({ "scopes": asked, "email": "not_said" })
            );
            // It can be asked for in another way, which was not written down.
            assert_eq!(
                shown(json!(["openid"]), without),
                json!({ "scopes": ["openid"] })
            );
        }
        let mut new = json!({ "scopes": asked, "email": "told" });
        let same = new.clone();
        tell_no_more_of_the_address(&mut new);
        assert_eq!(new, same);
    }

    /// Whoever reads it is told whose name it was only where they can see them.
    #[test]
    fn a_name_that_was_refused_says_whose_it_was() {
        let kim = SamlIdHolder {
            id: MembershipId::new(),
            name: "Kim Park".to_owned(),
            left_at: None,
            at: None,
        };
        for (was, elsewhere, whose) in [
            (vec![], false, "somebody else"),
            (vec![kim.clone()], false, "Kim Park"),
            (vec![], true, "somebody of another organization"),
            (
                vec![kim],
                true,
                "Kim Park and somebody of another organization",
            ),
        ] {
            let app = Mention {
                id: AppId::new(),
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            };
            let refused = Event::SamlNameRefused {
                app,
                was,
                elsewhere,
            };
            let words = format!(
                "could not open the app Wiki, which knows {whose} by what they would be called there"
            );
            assert_eq!(did(&refused), words);
        }
    }

    /// Whoever had the name elsewhere was nobody at this app, and whoever keeps it is told once.
    #[test]
    fn a_name_that_was_somebodys_elsewhere_is_told_with_where() {
        let app = |title: &str| Mention {
            id: AppId::new(),
            name: title.to_lowercase(),
            title: title.to_owned(),
        };
        let had = |name: &str, at: Option<&str>| SamlIdHolder {
            id: MembershipId::new(),
            name: name.to_owned(),
            left_at: None,
            at: at.map(str::to_owned),
        };
        let (kim, sam) = (had("Kim Park", Some("Notes")), had("Sam Lind", None));
        let held = SamlNameHeld {
            app: app("Notes"),
            person: Named {
                id: kim.id,
                name: kim.name.clone(),
            },
        };
        let both = vec![kim.clone(), sam.clone()];
        for (was, kept, ends) in [
            (vec![sam.clone()], false, ", to who Sam Lind was there"),
            (
                vec![kim.clone()],
                false,
                ", to who Kim Park was in the app Notes",
            ),
            (
                both.clone(),
                false,
                ", to who Kim Park was in the app Notes and then Sam Lind was there",
            ),
            (
                vec![kim],
                true,
                ", and Kim Park is called the same in the app Notes",
            ),
            (
                both,
                true,
                ", to who Sam Lind was there, and Kim Park is called the same in the app Notes",
            ),
        ] {
            let changed = Event::SamlPersonIdChanged {
                app: app("Wiki"),
                member: Named {
                    id: MembershipId::new(),
                    name: "Robin".to_owned(),
                },
                was,
                there: vec![held.clone()],
                kept,
                changes: Vec::new(),
            };
            let words = format!("changed who Robin is in the app Wiki{ends}");
            assert_eq!(did(&changed), words);
        }
    }

    #[test]
    fn only_so_many_exports_run_and_one_that_nobody_reads_makes_room() {
        let exports = Arc::new(Exports::default());
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let one = (OrganizationId::new(), Actor::Operator);
        let first = exports.begin(one, start).unwrap();
        let second = exports.begin(one, start).unwrap();
        assert!(exports.begin(one, start).is_none());
        // One that is done makes room, and one that is read keeps its place.
        drop(second);
        let second = exports.begin(one, after(60)).unwrap();
        assert!(first.goes_on(after(100)));
        assert!(exports.begin(one, after(179)).is_none());
        assert!(second.goes_on(after(179)));
        let third = exports.begin(one, after(220)).unwrap();
        assert!(!first.goes_on(after(220)), "nobody read it");
        assert!(second.goes_on(after(220)) && third.goes_on(after(220)));
        // The end of one that was given up takes nobody else's place.
        drop(first);
        assert!(exports.begin(one, after(220)).is_none());

        let mut others = Vec::new();
        for _ in 0..(EXPORTS - 2) / 2 {
            let other = (OrganizationId::new(), Actor::Operator);
            others.push(exports.begin(other, after(220)).unwrap());
            others.push(exports.begin(other, after(220)).unwrap());
        }
        let last = (OrganizationId::new(), Actor::Operator);
        assert!(exports.begin(last, after(220)).is_none(), "in all");
        others.pop();
        assert!(exports.begin(last, after(220)).is_some());
    }

    /// Someone can have as many agents as they like, and another admin still gets the log.
    #[test]
    fn one_person_with_agents_leaves_exports_for_others() {
        let exports = Arc::new(Exports::default());
        let (now, here) = (Instant::now(), OrganizationId::new());
        let agent = || (here, Actor::Agent(AgentId::new()));
        let person = || (here, Actor::Person(MembershipId::new()));
        let mut reading = Vec::new();
        let greedy = person();
        for by in [greedy, greedy, agent(), agent()] {
            reading.push(exports.begin(by, now).unwrap());
        }
        assert!(exports.begin(greedy, now).is_none());
        assert!(exports.begin(agent(), now).is_none());
        let other = person();
        for by in [other, other] {
            reading.push(exports.begin(by, now).unwrap());
        }
        assert!(exports.begin(person(), now).is_none());
    }

    #[test]
    fn an_entry_is_told_in_a_sentence() {
        let app = Mention {
            id: AppId::new(),
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        };
        let group = Mention {
            id: GroupId::new(),
            name: "staff".to_owned(),
            title: "Staff".to_owned(),
        };
        let change = |field: &str| Change {
            field: field.to_owned(),
            from: "a".to_owned(),
            to: "b".to_owned(),
        };
        let refused = |app| Event::AppRequestRefused {
            app,
            why: RequestFault::CodeUsed,
            sign_in: None,
            sent: None,
            allowed: Vec::new(),
            asked_at: None,
            told_app: None,
            saml: None,
        };
        let sent = |allowed: &[&str]| Event::AppRequestRefused {
            app: Some(app.clone()),
            why: RequestFault::RedirectAddress,
            sign_in: None,
            sent: Some("https://b.example.com".to_owned()),
            allowed: allowed.iter().map(|one| (*one).to_owned()).collect(),
            asked_at: None,
            told_app: None,
            saml: None,
        };
        let opened = |email| Event::AppOpened {
            app: app.clone(),
            scopes: vec!["openid".to_owned()],
            email,
            sign_in: None,
            with: Vec::new(),
            not_kept: Vec::new(),
            login: None,
        };
        for (event, said) in [
            (
                Event::AccessGiven {
                    app: app.clone(),
                    to: Holder::Group(group.clone()),
                    role: None,
                    by_app: None,
                },
                "ops gave the group Staff access to the app Wiki.",
            ),
            (
                Event::AccessTaken {
                    app: app.clone(),
                    from: Holder::Group(group),
                    role: Some("editor".to_owned()),
                    by_app: None,
                },
                "ops took access to the app Wiki with the role editor from the group Staff.",
            ),
            (
                refused(Some(app.clone())),
                "ops was not signed in to the app Wiki: what it sent was wrong (code used).",
            ),
            (
                refused(None),
                "ops was not signed in to an app that is not known: what it sent was wrong (code used).",
            ),
            (
                sent(&["https://a.example.com", "https://c.example.com"]),
                "ops was not signed in to the app Wiki: what it sent was wrong (redirect address). It sent \"https://b.example.com\", and may send \"https://a.example.com\", \"https://c.example.com\".",
            ),
            (
                sent(&[]),
                "ops was not signed in to the app Wiki: what it sent was wrong (redirect address). It sent \"https://b.example.com\".",
            ),
            (
                Event::AppRequestRefused {
                    app: Some(app.clone()),
                    why: RequestFault::SomeoneElse,
                    sign_in: None,
                    sent: None,
                    allowed: Vec::new(),
                    asked_at: None,
                    told_app: None,
                    saml: None,
                },
                "ops was not signed in to the app Wiki: it asked for someone else.",
            ),
            (
                Event::AppRequestRefused {
                    app: Some(app.clone()),
                    why: RequestFault::WayOfSignIn,
                    sign_in: None,
                    sent: Some("mfa".to_owned()),
                    allowed: vec!["phr".to_owned()],
                    asked_at: None,
                    told_app: None,
                    saml: None,
                },
                "ops was not signed in to the app Wiki: it insists on another way of signing in. It sent \"mfa\", and may send \"phr\".",
            ),
            (
                Event::AppRequestRefused {
                    app: Some(app.clone()),
                    why: RequestFault::SignOutHint,
                    sign_in: None,
                    sent: None,
                    allowed: Vec::new(),
                    asked_at: None,
                    told_app: None,
                    saml: None,
                },
                "ops was not signed out by the app Wiki: what it sent was wrong (sign out hint).",
            ),
            (opened(None), "ops was signed in to the app Wiki."),
            (
                opened(Some(EmailTold::Told)),
                "ops was signed in to the app Wiki.",
            ),
            (
                opened(Some(EmailTold::NotShown)),
                "ops was signed in to the app Wiki, which asked for their address and was told none: they have not shown that the one they have here is theirs.",
            ),
            (
                opened(Some(EmailTold::NotSaid)),
                "ops was signed in to the app Wiki, which asked for their address. Whether it was told one is not said here, since that can show which addresses somebody has elsewhere.",
            ),
            (
                Event::AppChanged {
                    app,
                    changes: vec![change("name"), change("enabled")],
                },
                "ops changed name, enabled of the app Wiki.",
            ),
        ] {
            let Value::Object(mut details) = serde_json::to_value(&event).unwrap() else {
                panic!("an event is an object");
            };
            let kind = details.remove("kind").unwrap();
            let kind = kind.as_str().unwrap();
            let event = super::event(kind, &Value::Object(details));
            assert_eq!(sentence("ops", kind, event.as_ref()), said);
        }
        for (kind, details, said) in [
            ("moon_seen", json!({}), "ops: moon seen."),
            ("app_added", json!([1]), "ops: app added."),
        ] {
            let event = super::event(kind, &details);
            assert_eq!(sentence("ops", kind, event.as_ref()), said);
        }
    }

    /// Whoever reads what goes for good can say each kind of it back, by the name that it has there.
    #[test]
    fn each_kind_that_goes_for_good_can_be_said_back() {
        let all = ForGood {
            ids: 37,
            saml: true,
            accounts: 3,
            accounts_known: true,
        };
        let shown = serde_json::to_value(GoneForGood::from(all)).unwrap();
        let mut names: Vec<_> = shown.as_object().unwrap().keys().cloned().collect();
        let kinds = kinds_of(&all);
        let mut said: Vec<_> = kinds.split(',').collect();
        names.sort();
        said.sort_unstable();
        assert_eq!(names, said);
        assert_eq!(known_kinds(&json!(kinds)).unwrap(), all.kinds());
        for name in &names {
            let one = known_kinds(&json!(name)).unwrap();
            assert_eq!(&kinds_of(&one), name);
            assert!(all.has_more_than(&one) && !one.has_more_than(&all));
        }
        for none in ["", " ", ","] {
            assert_eq!(known_kinds(&json!(none)).unwrap(), ForGood::default());
        }
        assert!(known_kinds(&json!("ids,of_tomorrow")).is_err());
    }

    #[test]
    fn a_time_can_be_written_with_its_zone() {
        let read = |sent: &str| moment(&json!(sent)).is_ok();
        assert!(read("2027-01-10T09:30:00Z"));
        assert!(read("2027-01-10T09:30:00+01:00"));
        assert!(read("2027-01-10T09:30:00 01:00"));
        assert!(read("9999-12-31T23:59:59Z") && read("0000-01-01T00:00:00Z"));
        for bad in [
            "",
            "yesterday",
            "2027-01-10",
            "2027-01-10T09:30:00",
            "9999-12-31T23:59:59-23:59",
        ] {
            assert!(!read(bad), "{bad}");
        }
    }
}
