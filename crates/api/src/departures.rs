//! Somebody leaves the organization: the end itself, the report on it, and the same report before it.

mod accounts;

use std::collections::BTreeSet;

use axum::http::Method;
use hallkeep_core::provisioning::AppSetup;
use hallkeep_core::{
    Actor, AgentId, AppId, AppLeft, ByThem, Departure, Failure, GroupId, KeyLowered,
    MOST_ENDED_AT_ONCE, MembershipId, Part, Permission, RefusedOne, ReportLine, Reported, Role,
    SignInsLeft, TOKEN_LASTS, Thing, Through, Tick, Ticking, day_and_time,
};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use self::accounts::Asks;

use crate::Storage;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Read, each, text, wrong};
use crate::organization::AccessThrough;
use crate::people::Person;
use crate::plans::words::named;
use crate::problem::{Code, Fault, MOST_FAULTS, Problem};
use crate::provisioning::AccountShown;
use crate::route::{Answer, Call, Parameter, Route, Takes, an_id};
use crate::shown::{ActorShown, Note, RoleShown, Short, Who};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::DELETE,
            "/people/{person}",
            "end_membership",
            "Ends a person's place in the organization, and answers with the report on it.",
            Permission::ManagePeople,
            Shape::of::<DepartureShown>(),
            end_membership,
        )
        .more("As a member of it they lose their roles, groups and access, every sign-in of theirs to its apps ends, and the keys that they made stop working. An app that does not listen for sign-outs, or uses SAML, is told nothing: if they are in it, they stay in until it ends that itself. What was asked for with those and still waits for a yes is over. What they said yes to themselves was done then, and stays. Look at `apps` for what is left to do by hand: Hallkeep sees no account inside an app. The report can be read again with \"GET .../departure\", where it also says whether each app has been told by then. The last owner cannot leave. To have them back, invite them again: they begin with nothing but what that invitation gives."),
        Route::inside(
            Method::POST,
            "/departures",
            "end_memberships",
            "Ends the places of several people in the organization at once, and answers with the report on each.",
            Permission::ManagePeople,
            Shape::of::<DeparturesShown>(),
            end_memberships,
        )
        .more("Each ends as with \"DELETE .../people/{person}\", and all of it is one change: all or none. Where one of them cannot be ended, because there is nobody with that id here, their role is above yours or they are the last owner, nothing is done and \"faults\" names each such. You are not in a list of others: leave on your own. An agent's request that needs a person waits for one yes for the whole list. What would end for each is told by \"GET .../departure?before=true\".")
        .takes::<PeopleToEnd>(),
        Route::inside(
            Method::GET,
            "/people/{person}/departure",
            "get_departure",
            "Shows the report on a person who left, or with \"before\" what would end if they did.",
            Permission::ReadAuditLog,
            Shape::of::<DepartureShown>(),
            departure,
        )
        .more("It was made when they left, and names everything as it was called then. What has become of telling the apps since, which files still name them, which apps anybody may sign up to, which logins rest on what they put there, and which lines are ticked, is as it is now. Whoever left twice has the report on the last time. With \"before=true\" nothing is changed, and it is refused with the same words as \"DELETE\" would be; that takes the right to manage people. An app that knows people by their address may give whoever gets that address next the old account: close it there before the address is invited again.")
        .filtered(&[Parameter {
            name: "before",
            what: "Send true for what would end if they left now.",
            example: "true",
            takes: Takes::Flag,
        }]),
        Route::inside(
            Method::PUT,
            "/people/{person}/departure/ticks",
            "tick_departure_line",
            "Ticks a line of the report on a person who left, as done.",
            Permission::ManagePeople,
            Shape::of::<DepartureLineShown>(),
            tick,
        )
        .more("The lines that can be ticked are those of the report that have a \"line\". A tick says who ticked it and when, and is written in the audit log. It changes nothing but the report: an account that has to be closed by hand is not closed by it. A line that is ticked already stays as it was ticked first. A question about an account is answered where it stands, not ticked.")
        .takes::<DepartureLineToTick>(),
        Route::inside(
            Method::DELETE,
            "/people/{person}/departure/ticks",
            "untick_departure_line",
            "Takes back the tick of a line of the report on a person who left.",
            Permission::ManagePeople,
            Shape::of::<DepartureLineShown>(),
            untick,
        )
        .filtered(&[Parameter {
            name: "line",
            what: "The line, as the report has it.",
            example: "app:0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
            takes: Takes::Text,
        }]),
        Route::inside(
            Method::GET,
            "/people/{person}/name",
            "get_name_kept",
            "Lists what stays of a person's name or address in each app once these are taken out.",
            Permission::ReadAuditLog,
            Shape::of::<NameKeptShown>(),
            name_kept,
        )
        .more("Read it before \"DELETE\", which keeps what apps call them, so that nobody new with the same name comes into their account there."),
        Route::inside(
            Method::DELETE,
            "/people/{person}/name",
            "remove_name",
            "Takes the name and address of somebody who left out of all that the organization keeps, for good.",
            Permission::ManagePeople,
            Shape::of::<Person>(),
            remove_name,
        )
        .more("Only an owner who is there may, with a sign-in from the last 15 minutes, or whoever runs Hallkeep: no key can. They have to have been gone 30 days, with no account in an app that waits or is still to be closed, and no invitation to their address open. Their membership, the invitations that they accepted or were asked back with, the log and the reports then say \"somebody who left\", with \"removed@invalid\" where their address was. What apps call them stays, an address among it, so that nobody new with the same name comes into their account there: \"GET\" lists it, app by app. Their ids stay. Where they changed something for others themselves, as an admin or a helper, the log keeps their name until it lets it go; where an agent of theirs did it, only their id stays. A plan, an approval or a move that names them is itself kept up to about 30 days more; what the audit log says of it stays as long as the log does. Invitations from before they left that they never accepted are not looked for, nor is what somebody typed, such as a reason. Accounts that apps keep by themselves are not reached. It cannot be taken back."),
    ]
}

/// A line of a report to tick.
#[derive(ToSchema)]
#[schema(example = json!({ "line": "app:0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e" }))]
#[allow(dead_code, reason = "it describes what `tick` reads")]
pub struct DepartureLineToTick {
    /// As the report has it.
    line: String,
}

/// A line of a report, as it stands now.
#[derive(Serialize, ToSchema)]
#[schema(as = DepartureLine)]
pub struct DepartureLineShown {
    #[schema(example = "app:0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    line: String,
    /// Null when it is not ticked.
    #[schema(required = true)]
    ticked: Option<TickShown>,
}

/// Who ticked a line, and when.
#[derive(Serialize, ToSchema)]
#[schema(as = Tick)]
pub struct TickShown {
    by: ActorShown,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-11T09:00:00Z")]
    at: OffsetDateTime,
}

impl From<Tick> for TickShown {
    fn from(tick: Tick) -> Self {
        Self {
            by: tick.by.into(),
            at: tick.at,
        }
    }
}

/// What a line of the report can be ticked by, and whether it is. Both are null for what needs nobody.
#[derive(Serialize, ToSchema)]
pub struct TickableShown {
    /// What it is ticked by, when it needs a person. Null otherwise, and before they left.
    #[schema(required = true, example = "key:0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    line: Option<String>,
    /// Who ticked it. Null when nobody did.
    #[schema(required = true)]
    ticked: Option<TickShown>,
}

impl TickableShown {
    fn of(departure: &Departure, lines: &BTreeSet<ReportLine>, line: ReportLine) -> Self {
        let needed = lines.contains(&line);
        let ticked = departure.ticks.get(&line).filter(|_| needed);
        Self {
            ticked: ticked.cloned().map(TickShown::from),
            line: needed.then(|| line.to_string()),
        }
    }
}

/// Who goes on knowing somebody by what they were called.
#[derive(Serialize, ToSchema)]
#[schema(as = NameKept)]
pub struct NameKeptShown {
    apps: Vec<KeptByAppShown>,
    /// What they were called at the server that they were moved from, which is kept as well. Null where they
    /// were not moved.
    #[schema(required = true, example = "robin")]
    elsewhere: Option<String>,
}

/// What stays of what one app calls somebody.
#[derive(Serialize, ToSchema)]
#[schema(as = KeptByApp)]
pub struct KeptByAppShown {
    app: Short,
    /// What can be read. Empty where Hallkeep keeps only a print of a name, which cannot be read back.
    #[schema(example = json!(["robin@example.com"]))]
    names: Vec<String>,
    /// Somebody gave them an id there, which whoever may change the app can take away once the account is gone.
    #[schema(example = false)]
    given_id: bool,
}

async fn name_kept<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let kept = call.storage.name_kept(&call.by, id).await.map_err(failed)?;
    let apps = kept.apps.into_iter();
    Ok(Answer::of(&NameKeptShown {
        apps: apps
            .map(|one| KeptByAppShown {
                app: Short::of(one.app, AppId::as_uuid),
                names: one.names,
                given_id: one.has_given_id,
            })
            .collect(),
        elsewhere: kept.elsewhere,
    }))
}

/// The report on somebody who left, or on what would end if they did.
#[derive(Serialize, ToSchema)]
#[schema(as = Departure)]
pub struct DepartureShown {
    person: PersonLeft,
    /// When they left. Null before that.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-01-10T14:03:11Z")]
    at: Option<OffsetDateTime>,
    /// Who ended it. Null before that.
    #[schema(required = true)]
    by: Option<ActorShown>,
    /// What they were inside Hallkeep. Empty for a member.
    roles: Vec<RoleShown>,
    groups: Vec<Short>,
    /// Every app that they could open, or that they opened as far as the audit log goes. Never a page of them.
    apps: Vec<AppLeftShown>,
    /// An app that checks tokens by itself may accept theirs until then. Null before they left.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-01-10T14:08:11Z")]
    tokens_until: Option<OffsetDateTime>,
    /// The keys that they made, or that were made with one of those, and that work no more.
    keys: Vec<KeyLeft>,
    /// What was asked for with those keys and still waited for a yes. It is over, and nothing of it was done.
    /// In a report from before Hallkeep kept these there are none.
    requests: Vec<RequestLeftShown>,
    /// The date that was set, when Hallkeep ended them by it: `at` says when it did. Null otherwise.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    due: Option<OffsetDateTime>,
    /// Whether the key that you ask with is one of them. It is known also when `unread` has `keys`.
    #[schema(example = false)]
    stops_your_key: bool,
    /// The open invitations that they sent, themselves or with a key of theirs. They do nothing until somebody
    /// sends them again.
    invitations: Vec<InvitationLeftShown>,
    /// The logins that are on and rest on something that they put there, themselves or through an agent. By SAML that is
    /// a certificate or the address where people sign in: ask whoever runs the other server whether each is that
    /// server's, and take away what is not. Whoever has the key to a certificate can come in as anybody who is
    /// connected. By OpenID Connect it is the server or the client: see `server`. Logins by Google and GitHub are not
    /// among them: nobody here runs those servers.
    logins: Vec<LoginLeftShown>,
    /// The configuration files that name them.
    files: Vec<FileNamesShown>,
    /// The files that set something here and of which no plan was applied since Hallkeep keeps whom they name.
    /// Look in each. While there is one, `unread` has `files`.
    #[schema(example = json!([]))]
    files_unknown: Vec<String>,
    /// From when on every sign-in to an app is known here. What they opened before that does not show. It is
    /// when the audit log begins. While `unread` has `apps_opened`, it is how far back the log has been read by
    /// now, and null when it could not be read at all.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2026-01-10T00:00:00Z")]
    log_since: Option<OffsetDateTime>,
    /// What is not known, and is missing here. Empty when the report is complete.
    unread: Vec<PartShown>,
    /// How long the report can be read: as long as the audit log is kept. Null before they left. Null as well
    /// when it could not be written down as they left: then this answer is the only one, so keep it.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2028-01-10T14:03:11Z")]
    kept_until: Option<OffsetDateTime>,
}

/// Whoever left, as the organization knew them.
#[derive(Serialize, ToSchema)]
pub struct PersonLeft {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "Robin Vega")]
    name: String,
    #[schema(example = "robin@example.com")]
    address: String,
    /// Whether it is you who asks. Then what ends is your own.
    #[schema(example = false)]
    is_you: bool,
    /// Whether they belong here now. Of somebody who came back, the rest is about the time before. They may use their
    /// accounts in the apps again, whatever `account` says: ask them before you remove one.
    #[schema(example = false)]
    is_here: bool,
    /// When they came back, if they had left before and belong here now. Null otherwise.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    back_since: Option<OffsetDateTime>,
}

/// An app of somebody who left.
#[derive(Serialize, ToSchema)]
pub struct AppLeftShown {
    #[serde(flatten)]
    app: Short,
    /// Whether the app was open to this organization. If not, it is called what it was called when they last
    /// opened it. Null when `unread` has `access`.
    #[schema(required = true, example = true)]
    is_here: Option<bool>,
    /// Where people start it.
    #[schema(required = true, example = "https://wiki.example.com")]
    launch_address: Option<String>,
    /// Each access that they had. Empty when it was taken from them before, unless `unread` has `access`.
    access: Vec<AccessThrough>,
    /// When they last signed in to it from here. Null when the log has no sign-in since `log_since`,
    /// or when `unread` has `apps_opened`.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-01-08T09:30:00Z")]
    last_opened_at: Option<OffsetDateTime>,
    sign_ins: SignInsShown,
    /// Whether a proxy asks Hallkeep about each request to the app. Then it turns away the sign-ins that ended at
    /// the next request, whatever `sign_ins` says. Null when `unread` has `sign_ins`.
    #[schema(required = true, example = false)]
    front_check: Option<bool>,
    /// What becomes of their account inside the app.
    account: AccountLeft,
    /// When the app was read that showed it closed. Null unless `account` is "closed".
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    account_closed_at: Option<OffsetDateTime>,
    /// What there is to know beside `account`, and what to do about it.
    account_notes: Vec<Note>,
    /// The account that the app has, where somebody has to say yes or look. Null for an agent and for whoever may not
    /// manage apps, and where none is known.
    #[schema(required = true)]
    account_in_app: Option<AccountShown>,
    /// Whether anybody may sign up to it. Then whoever left can come in again as somebody new, and an app that
    /// knows people by their address gives them their old account.
    #[schema(example = false)]
    anybody_may_sign_up: bool,
    #[serde(flatten)]
    tick: TickableShown,
}

/// What became of the person's sign-ins to an app, and of nobody else's.
#[derive(Serialize, ToSchema)]
pub struct SignInsShown {
    state: SignInsState,
    /// When the app was told, or when telling it was given up.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-01-10T14:03:14Z")]
    at: Option<OffsetDateTime>,
    /// Why the app could not be told, so far or for good.
    #[schema(required = true, example = json!(null))]
    why: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(example = "told")]
pub enum SignInsState {
    /// Not read, or not yet: `unread` has `sign_ins`.
    Unknown,
    /// They never signed in to it since `log_since`.
    None,
    /// They are signed in to it. Only before they leave.
    Open,
    /// For Hallkeep they are over, now or since before, and the app was not told, because it does not want to
    /// be. So its own session goes on until it ends it.
    Ended,
    /// Hallkeep ended them, now or before, and is telling the app.
    Telling,
    /// Hallkeep ended them, now or before. The app took the last one that it was told of, and Hallkeep knows of
    /// none that it could not tell it. It does not know of one from a time when the app wanted to be told of
    /// nothing, nor of one that nobody ended and that was removed after 30 days or more.
    Told,
    /// Hallkeep ended them, now or before, and could not tell the app of one, which is not tried again. They can
    /// still be in the app by that one, also when it was told of another since. That is known for as long as the
    /// audit log is kept.
    NotTold,
}

impl From<SignInsLeft> for SignInsShown {
    fn from(left: SignInsLeft) -> Self {
        let (state, at, why) = match left {
            SignInsLeft::Unknown => (SignInsState::Unknown, None, None),
            SignInsLeft::None => (SignInsState::None, None, None),
            SignInsLeft::Open => (SignInsState::Open, None, None),
            SignInsLeft::Ended => (SignInsState::Ended, None, None),
            SignInsLeft::Telling { why } => (SignInsState::Telling, None, why),
            SignInsLeft::Told { at } => (SignInsState::Told, Some(at), None),
            SignInsLeft::NotTold { at, why } => (SignInsState::NotTold, Some(at), Some(why)),
        };
        Self { state, at, why }
    }
}

/// What became of their account inside the app. More of these may come. Take one that you do not know for a reason
/// to look in the app. It says "closed" only where the app has shown it. Where Hallkeep does not look after the
/// accounts in the app it is "by_hand", or "stays".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(example = "by_hand")]
pub enum AccountLeft {
    /// If they have one, somebody has to remove it there. Hallkeep does nothing there. If they have the app through
    /// another organization too, it is the same account: ask them before you remove it.
    ByHand,
    /// Hallkeep closed it, and then read in the app that it is closed or gone.
    Closed,
    /// Hallkeep has yet to do it, or tries again. Before they leave: it will, if they then have the app by no other
    /// way.
    BeingClosed,
    /// Somebody has to say yes first. Until then it stays as it is, which the note says. Before they leave: somebody will
    /// be asked.
    WaitsForPerson,
    /// Look in the app. It may still be open.
    NotSure,
    /// Hallkeep looks after the accounts in this app, and knows of none of theirs.
    NoneKnown,
    /// They still have the app, as a customer of it or otherwise: leave the account that they have there.
    Stays,
}

/// A configuration file that names them.
#[derive(Serialize, ToSchema)]
#[schema(as = FileNames)]
pub struct FileNamesShown {
    #[schema(example = "hallkeep.toml")]
    file: String,
    /// Whether the plan of it that was applied last names them. Then the next plan is refused as a whole until
    /// they are out of it. If not, a text of it names them that was planned since and not applied.
    #[schema(example = true)]
    in_effect: bool,
    /// When a text that names them was last planned, if none is in effect. Null if one is.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    planned_at: Option<OffsetDateTime>,
    #[serde(flatten)]
    tick: TickableShown,
}

/// A key that works no more.
#[derive(Serialize, ToSchema)]
pub struct KeyLeft {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    agent: Who,
    /// Whether you ask with this one. Then it is the last that you do with it.
    #[schema(example = false)]
    is_yours: bool,
    #[serde(flatten)]
    tick: TickableShown,
}

/// What an agent asked for and nobody has answered.
#[derive(Serialize, ToSchema)]
#[schema(as = RequestLeft)]
pub struct RequestLeftShown {
    /// With it "GET .../approvals/{approval}" says what it was, for about a week.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    agent: Who,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    asked_at: OffsetDateTime,
}

/// An invitation that does nothing until it is sent again.
#[derive(Serialize, ToSchema)]
#[schema(as = InvitationLeft)]
pub struct InvitationLeftShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "sam@example.com")]
    address: String,
    #[serde(flatten)]
    tick: TickableShown,
}

/// A login that is on and rests on something that they put there, or may do so.
#[derive(Serialize, ToSchema)]
#[schema(as = LoginLeft)]
pub struct LoginLeftShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "Northwind")]
    title: String,
    /// Where people sign in there, when they chose that. Null when somebody else did.
    #[schema(required = true, example = "https://sso.northwind.example/in")]
    sign_in_address: Option<String>,
    /// The fingerprints of the certificates that they added and that are still there.
    #[schema(example = json!(["3F:0A:5C"]))]
    certificates: Vec<String>,
    /// The other server of a login by OpenID Connect. Null for one by SAML.
    #[schema(required = true)]
    server: Option<ServerLeftShown>,
    #[serde(flatten)]
    tick: TickableShown,
}

/// The server that a login by OpenID Connect leads to. Whoever runs it decides who comes in by the login, so find out
/// whose it is. If it is theirs, or nobody can say, turn the login off with
/// `POST /api/v1/organizations/{organization}/outside-logins/{outside_login}/turn-off`: another client secret does not
/// keep them out. If it is the organization's own, have another client secret made there and give it to the login:
/// whoever set the login up or chose its client may know the one it has.
#[derive(Serialize, ToSchema)]
#[schema(as = ServerLeft)]
pub struct ServerLeftShown {
    /// The address by which it names itself.
    #[schema(example = "https://login.northwind.example")]
    issuer: String,
    /// Who set the login up, and with that chose the server.
    set_up: ByThemShown,
    /// Who chose the client ID.
    client_set: ByThemShown,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ByThem, example = "by_them")]
pub enum ByThemShown {
    ByThem,
    BySomebodyElse,
    /// A version of Hallkeep wrote it that did not keep who it was, and the log did not say it. Take it as if it were
    /// them.
    NotKnown,
}

impl From<ByThem> for ByThemShown {
    fn from(by: ByThem) -> Self {
        match by {
            ByThem::Yes => Self::ByThem,
            ByThem::No => Self::BySomebodyElse,
            ByThem::NotKnown => Self::NotKnown,
        }
    }
}

/// A part of the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = DeparturePart, example = "apps_opened")]
pub enum PartShown {
    /// Which apps they opened: before `log_since`, or at all when that is null. `apps` can lack some that they
    /// have no access to any more.
    AppsOpened,
    /// Their groups and their access. `apps` has only those that they opened.
    Access,
    /// What became of their sign-ins to each app whose state is `unknown`, or in the time since.
    SignIns,
    Keys,
    Requests,
    Invitations,
    /// Which logins rest on something that they put there.
    Logins,
    /// Whom every file names: see `files_unknown`.
    Files,
    /// Which of the apps they are a customer of as well. No `account` says "stays" for that then: ask before you
    /// remove one.
    Customers,
    /// What became of their accounts where Hallkeep looks after them. `account` says "by_hand" then, also where it
    /// stays: look in each, and ask before you remove one.
    Accounts,
}

impl From<Part> for PartShown {
    fn from(part: Part) -> Self {
        match part {
            Part::AppsOpened => Self::AppsOpened,
            Part::Access => Self::Access,
            Part::SignIns => Self::SignIns,
            Part::Keys => Self::Keys,
            Part::Requests => Self::Requests,
            Part::Invitations => Self::Invitations,
            Part::Logins => Self::Logins,
            Part::Files => Self::Files,
            Part::Customers => Self::Customers,
            Part::Accounts => Self::Accounts,
        }
    }
}

impl AppLeftShown {
    fn of(left: AppLeft, tick: TickableShown, asks: &Asks<'_>) -> Self {
        let said = accounts::said(&left, asks);
        let access = left.access.into_iter();
        Self {
            app: Short::of(left.app, AppId::as_uuid),
            is_here: left.is_here,
            launch_address: left.launch_address,
            access: access.map(AccessThrough::from).collect(),
            last_opened_at: left.last_opened_at,
            sign_ins: left.sign_ins.into(),
            front_check: left.has_front_check,
            account: said.account,
            account_closed_at: said.closed_at,
            account_notes: said.notes,
            account_in_app: said.in_app,
            anybody_may_sign_up: left.open_sign_up,
            tick,
        }
    }
}

impl DepartureShown {
    /// As it is shown to whoever asks.
    fn to<S: Storage>(call: &Call<S>, departure: Departure) -> Self {
        let by = &call.by;
        let is_agent = matches!(by.actor(), Actor::Agent(_));
        let told: &dyn AppSetup = &*call.provisioning;
        let asks = Asks {
            told,
            sees_accounts: !is_agent && by.role().may(Permission::ManageApps),
            organization: call.organization().to_string(),
            of_owner: departure.roles.contains(&Role::Owner),
        };
        let with = match by.through() {
            Through::Key(key) => Some(key),
            Through::Session { .. } | Through::Machine => None,
        };
        let lines = departure.lines();
        let tick = |line| TickableShown::of(&departure, &lines, line);
        let apps = departure
            .apps
            .iter()
            .map(|app| AppLeftShown::of(app.clone(), tick(ReportLine::App(app.app.id)), &asks));
        let apps: Vec<_> = apps.collect();
        let keys = departure.keys.iter().map(|key: &KeyLowered| KeyLeft {
            id: key.id.as_uuid(),
            agent: Who::of(key.agent.clone(), AgentId::as_uuid),
            is_yours: with == Some(key.id),
            tick: tick(ReportLine::Key(key.id)),
        });
        let keys: Vec<_> = keys.collect();
        let invitations = departure.invitations.iter().map(|one| InvitationLeftShown {
            id: one.id.as_uuid(),
            address: one.address.clone(),
            tick: tick(ReportLine::Invitation(one.id)),
        });
        let invitations: Vec<_> = invitations.collect();
        let logins = departure.logins.iter().map(|one| LoginLeftShown {
            id: one.login.id.as_uuid(),
            title: one.login.name.clone(),
            sign_in_address: one.sign_in_address.clone(),
            certificates: one.certificates.clone(),
            server: one.server.as_ref().map(|server| ServerLeftShown {
                issuer: server.issuer.clone(),
                set_up: server.set_up.into(),
                client_set: server.client.into(),
            }),
            tick: tick(ReportLine::Login(one.login.id)),
        });
        let logins: Vec<_> = logins.collect();
        let files = departure.files.iter().map(|names| FileNamesShown {
            tick: tick(ReportLine::File(names.file.clone())),
            file: names.file.clone(),
            in_effect: names.only_planned_at.is_none(),
            planned_at: names.only_planned_at,
        });
        let files: Vec<_> = files.collect();
        let left = departure.left;
        let at = left.as_ref().map(|left| left.at);
        let requests = departure.requests.into_iter();
        let groups = departure.groups.into_iter();
        Self {
            person: PersonLeft {
                is_you: by.actor() == Actor::Person(departure.person.id),
                id: departure.person.id.as_uuid(),
                name: departure.person.name,
                address: departure.address,
                is_here: departure.is_here,
                back_since: departure.back_since,
            },
            at,
            tokens_until: at.map(|at| at + TOKEN_LASTS),
            kept_until: left.as_ref().and_then(|left| left.kept_until),
            due: left.as_ref().and_then(|left| left.due),
            by: left.map(|left| left.by.into()),
            roles: departure.roles.into_iter().map(RoleShown::from).collect(),
            groups: groups
                .map(|group| Short::of(group, GroupId::as_uuid))
                .collect(),
            apps,
            keys,
            requests: requests
                .map(|one| RequestLeftShown {
                    id: one.id.as_uuid(),
                    agent: Who::of(one.agent, AgentId::as_uuid),
                    asked_at: one.asked_at,
                })
                .collect(),
            stops_your_key: departure.stops_asking_key,
            invitations,
            logins,
            files,
            files_unknown: departure.files_unknown,
            log_since: departure.log_since,
            unread: departure.unread.into_iter().map(PartShown::from).collect(),
        }
    }
}

async fn end_membership<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let ended = call.storage.end_membership(&call.by, id, call.now).await;
    Ok(Answer::of(&DepartureShown::to(
        &call,
        ended.map_err(failed)?,
    )))
}

/// Whom to end.
#[derive(ToSchema)]
#[schema(example = json!({ "people": ["0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"] }))]
#[allow(dead_code, reason = "it describes what `end_memberships` reads")]
pub struct PeopleToEnd {
    /// Their ids. Whoever is named twice is ended once.
    #[schema(min_items = 1, max_items = 50)]
    people: Vec<Uuid>,
}

/// The reports on those who were ended at once, in the order in which they were named.
#[derive(Serialize, ToSchema)]
#[schema(as = Departures)]
pub struct DeparturesShown {
    departures: Vec<DepartureShown>,
}

/// The ids in "people", as many as are taken at once.
pub(crate) fn named_people(value: &Value) -> Read<Vec<MembershipId>> {
    let fewer = "Send fewer at once, and the rest after that.";
    let people = each(value, MOST_ENDED_AT_ONCE, fewer, |one| {
        an_id(one, MembershipId::from_uuid, "the list of people")
    })?;
    if people.is_empty() {
        return wrong("This names nobody.", "Name at least one person.");
    }
    Ok(people)
}

/// What is said where some of a list are refused: a fault for each, at its place in the list.
pub(crate) fn refused_of(asked: &[MembershipId], failure: Failure) -> Problem {
    match failure {
        Failure::NotAll(refused) => some_refused(asked, refused),
        other => other.into(),
    }
}

pub(crate) fn some_refused(asked: &[MembershipId], refused: Vec<RefusedOne>) -> Problem {
    let count = refused.len();
    // Who is not here is not found, as where one is named. Anything else is about what stands.
    let missing = Failure::NotFound(Thing::Person);
    let all_missing = refused.iter().all(|one| one.why == missing);
    let faults = refused.into_iter().take(MOST_FAULTS).map(|one| {
        let why = Problem::from(one.why);
        let at = asked.iter().position(|id| *id == one.id);
        let field = at.map_or_else(|| "people".to_owned(), |at| format!("people[{at}]"));
        // A name is somebody's own words, and is marked as that for whoever reads with a model.
        let detail = match one.name {
            Some(name) => format!("{}: {}", named(&name), why.detail),
            None => why.detail,
        };
        Fault::new(field, why.code, detail, why.fix)
    });
    let faults: Vec<_> = faults.collect();
    let detail = if count == 1 {
        "One of them is refused, so nothing was done with any.".to_owned()
    } else {
        format!("{count} of them are refused, so nothing was done with any.")
    };
    let code = if all_missing && count > 0 {
        Code::PersonNotFound
    } else {
        Code::SomeRefused
    };
    Problem {
        faults,
        ..Problem::new(
            code,
            detail,
            "See \"faults\". Leave those out or see to each, then send the list again.",
        )
    }
}

async fn end_memberships<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let people = body.need(
        "people",
        "[\"0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e\"]",
        named_people,
    );
    let people = body.done(people)?;
    let ended = call.storage.end_memberships(&call.by, &people, call.now);
    let ended = ended
        .await
        .map_err(|error| refused_of(&people, error.into()))?;
    let departures = ended.into_iter();
    Ok(Answer::of(&DeparturesShown {
        departures: departures
            .map(|one| DepartureShown::to(&call, one))
            .collect(),
    }))
}

async fn remove_name<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let removed = call.storage.remove_name(&call.by, id).await;
    removed.map_err(failed)?;
    let person = call.storage.person(&call.by, id).await.map_err(failed)?;
    Ok(Answer::of(&Person::from(person)))
}

async fn departure<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let before = query.may("before", |value| match value.as_str() {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => wrong("This is neither true nor false.", "Give true or false."),
    });
    query.done(Some(()))?;
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    if before == Some(true) {
        let would = call.storage.before_leaving(&call.by, id, call.now).await;
        return Ok(Answer::of(&DepartureShown::to(
            &call,
            would.map_err(failed)?,
        )));
    }
    let left = call.storage.departure(&call.by, id, call.now).await;
    match left.map_err(failed)? {
        Reported::Of(left) => Ok(Answer::of(&DepartureShown::to(&call, *left))),
        none => Err(no_report(none)),
    }
}

/// Why there is no report on somebody.
fn no_report(none: Reported) -> Problem {
    const BEFORE: &str = "For what would end if they left now, use \"GET /api/v1/organizations/{organization}/people/{person}/departure?before=true\".";
    let (code, detail, fix) = match none {
        // No caller hands a report here: who has one reads it.
        Reported::Of(_) | Reported::NeverLeft => (
            Code::DepartureNotFound,
            "There is no report on this person, because they have not left.".to_owned(),
            BEFORE,
        ),
        Reported::TooLongAgo => (
            Code::DepartureNotFound,
            "There is no report on this person any more. They left longer ago than the audit log is kept.".to_owned(),
            "\"GET /api/v1/organizations/{organization}/people/{person}\" says when they left.",
        ),
        Reported::NotWritten(at) => (
            Code::DepartureNotWritten,
            format!(
                "They left on {}, and there is no report on it. Either it could not be written down at that moment, or they left before Hallkeep wrote any.",
                day_and_time(at)
            ),
            "\"GET /api/v1/organizations/{organization}/audit-log?actor={person}&kind=app_opened\" has which apps they opened, and \"GET /api/v1/organizations/{organization}/audit-log?about={person}\" what they were given and what was taken from them.",
        ),
    };
    Problem::new(code, detail, fix)
}

async fn tick<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let mut body = std::mem::take(&mut call.body);
    let line = body.need(
        "line",
        "\"app:0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e\"",
        a_line,
    );
    let line = body.done(line)?;
    ticked(&call, id, line, true).await
}

async fn untick<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let mut query = std::mem::take(&mut call.query);
    let line = query.need(
        "line",
        "\"app:0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e\"",
        a_line,
    );
    let line = query.done(line)?;
    ticked(&call, id, line, false).await
}

fn a_line(value: &Value) -> Read<ReportLine> {
    let said = text(value)?;
    ReportLine::read(said).map_or_else(
        || {
            wrong(
                "This is no line of a report.",
                "Give a line as the report has it, in the field \"line\".",
            )
        },
        Ok,
    )
}

async fn ticked<S: Storage>(
    call: &Call<S>,
    id: MembershipId,
    line: ReportLine,
    done: bool,
) -> Result<Answer, Problem> {
    let came = call.storage.tick(&call.by, id, &line, done).await;
    match came.map_err(failed)? {
        Ticking::Is(tick) => Ok(Answer::of(&DepartureLineShown {
            line: line.to_string(),
            ticked: tick.map(TickShown::from),
        })),
        Ticking::NoSuchLine => Err(Problem::new(
            Code::DepartureLineNotFound,
            "The report has no such line that needs a person.".to_owned(),
            "\"GET /api/v1/organizations/{organization}/people/{person}/departure\" gives each line that can be ticked, in \"line\".",
        )),
        Ticking::NoReport(none) => Err(no_report(none)),
    }
}
