//! The organization's settings and rules, roles inside Hallkeep and in its apps, who can open what,
//! and opening an app to another organization (ticket 14).

use std::collections::BTreeSet;

use axum::http::Method;
use hallkeep_core::{
    AN_OWNER_CAN_SAY_SO, AUDIT_KEPT_DAYS, AgentId, AppId, AppRole, AppRoleChange,
    EndedOrganization, GetIn, Given, GroupId, KeyLowered, MOST_APP_ROLES, Made, Member,
    MembershipId, Method as Way, Missing, NewAppRole, OFFERS_TO_ONE, OFFERS_WAITING, Offer,
    OfferId, OnlyOutside, OpenedApp, Opening, OpeningFilter, OrganizationFailure, OrganizationId,
    Page, Permission, Pointed, Reason, Ref, Role, RoleId, RulesChange, RulesFault, RulesNow,
    Served, Settings, SettingsChange, Thing, Touches,
};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Fields, Read, each, flag, text, wrong};
use crate::groups::PEOPLE;
use crate::outside_logins::WITHOUT_A_SECOND_STEP;
use crate::people::Person;
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Parameter, Route, SEARCH, Takes, an_id, page, search};
use crate::settings::{NO_ROLE_OF_OTHERS, TAKES_THIS_ROLE};
use crate::shown::{List, Note, RoleShown, Short, Who};
use crate::{Storage, rules};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[
    (
        "app_role",
        "The id of the role in the app, or its short name.",
    ),
    (
        "inside_role",
        "The role inside Hallkeep: owner, admin, helper, auditor or member.",
    ),
    (
        "served",
        "The id of the organization that the app is open or offered to.",
    ),
    ("offer", "The offer's id, from the list of offers."),
    (
        "opened",
        "The app's id, from the list of apps from others. Its short name does not do.",
    ),
];

const OPENS: Parameter = Parameter {
    name: "opens",
    what: "Send true for only those that would be let in, or false for only those that would be refused.",
    example: "true",
    takes: Takes::Flag,
};

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    let mut all = of_the_organization();
    all.extend(of_roles());
    all.extend(of_opening());
    all.extend(of_others());
    all
}

fn of_the_organization<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "",
            "get_organization",
            "Shows the organization and its settings, but for its sign-in rules.",
            Permission::Read,
            Shape::of::<Organization>(),
            show,
        )
        .more("Its id is what another organization needs to offer an app to this one.")
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "",
            "change_organization",
            "Changes what is sent of the organization's settings, and leaves the rest as it is.",
            Permission::ChangeOrganization,
            Shape::of::<Organization>(),
            change,
        )
        .takes::<OrganizationToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::GET,
            "/rules",
            "get_rules",
            "Shows the sign-in rules: what people have to prove before they are let in, and for how long that counts.",
            Permission::Read,
            Shape::of::<SignInRules>(),
            show_rules,
        )
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/rules",
            "change_rules",
            "Changes what is sent of the sign-in rules, and leaves the rest as it is.",
            Permission::ChangeOrganization,
            Shape::of::<SignInRules>(),
            change_rules,
        )
        .more("They count at once, also for those who are signed in: whoever does not meet them has to sign in again. An agent and its keys go on, however whoever made them had signed in: end those that nobody should have. Rules that nobody can meet are refused, and so are rules that would shut out whoever sends this or every owner. An owner who joined or came back within the last seven days does not count there, unless they send this themselves, signed in, or are the first owner of an organization that is as new: otherwise the refusal would tell what somebody new has set up. Nor does an owner count by an address that they have not said to be theirs, unless they send this themselves: otherwise it would tell whether they have shown it elsewhere. The version is that of the organization.")
        .takes::<RulesToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::POST,
            "/rules/touches",
            "weigh_rules",
            "Says whom a change of the sign-in rules would touch, in counts, and changes nothing.",
            Permission::ChangeOrganization,
            Shape::of::<RulesTouches>(),
            weigh_rules,
        )
        .more("Send what you would send to change them. What would be refused then is refused here in the same words. Who it is that a count speaks of is never told: what somebody has set up is theirs. How many are signed in and would have to sign in again is not told either: it would show when somebody did. Ask again just before the change, since people come, go and set things up meanwhile.")
        .takes::<RulesToChange>()
        .versioned(),
        Route::inside(
            Method::POST,
            "/end",
            "end_organization",
            "Ends the organization: nobody gets into it any more, and its apps are turned off.",
            Permission::ChangeOrganization,
            Shape::of::<EndedShown>(),
            end,
        )
        .more("Only an owner who signed in within the last 15 minutes ends it, and never a key. From that moment nobody signs in through it or to an app of it, and every key and invitation of it stops. For 30 days whoever runs Hallkeep can bring it back. Then all that it had is removed for good, its audit log included. So take that out before, with \"GET /api/v1/organizations/{organization}/audit-log/export\" and \"hallkeep export\": nobody reads it here afterwards. Somebody who belongs only to this one can begin elsewhere as somebody new in those 30 days, when they sign up or accept an invitation with the same address and are not signed in to Hallkeep at that moment. They are then here as two people, and that address leads to the new one.")
        .takes::<OrganizationToEnd>(),
    ]
}

fn of_roles<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::POST,
            "/people/{person}/roles",
            "give_role",
            "Gives a person a role inside Hallkeep, beside those they have.",
            Permission::ManagePeople,
            Shape::of::<Person>(),
            give_role,
        )
        .more("Nobody gives a role above their own, nor any role to someone who has one above it. The highest role counts.")
        .takes::<RoleToGive>(),
        Route::inside(
            Method::DELETE,
            "/people/{person}/roles/{inside_role}",
            "take_role",
            "Takes a role inside Hallkeep from a person.",
            Permission::ManagePeople,
            Shape::of::<PersonLowered>(),
            take_role,
        )
        .more("They stay in the organization, and keep the apps they can open. The last owner cannot lose the role. The answer is the person as they are now, with the keys that do less because of it: a key never does more than whoever made it may."),
        Route::inside(
            Method::GET,
            "/apps/{app}/roles",
            "list_app_roles",
            "Lists the roles that an app knows. They are the app's own, and mean nothing inside Hallkeep.",
            Permission::Read,
            Shape::list_of::<AppRoleShown>(),
            app_roles,
        )
        .lists(&[]),
        Route::inside(
            Method::POST,
            "/apps/{app}/roles",
            "add_app_role",
            "Adds a role to an app, which access to it can then be given with.",
            Permission::ManageApps,
            Shape::of::<AppRoleSet>(),
            add_app_role,
        )
        .more("The app is told the short name, so give the one that the app knows. An app has at most 1000 roles.")
        .takes::<AppRoleToAdd>()
        .creates()
        .tells_version(),
        Route::inside(
            Method::GET,
            "/apps/{app}/roles/{app_role}",
            "get_app_role",
            "Shows one role of an app.",
            Permission::Read,
            Shape::of::<AppRoleShown>(),
            app_role,
        )
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/apps/{app}/roles/{app_role}",
            "change_app_role",
            "Changes what is sent of a role in an app, and leaves the rest as it is.",
            Permission::ManageApps,
            Shape::of::<AppRoleSet>(),
            change_app_role,
        )
        .takes::<AppRoleToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::DELETE,
            "/apps/{app}/roles/{app_role}",
            "remove_app_role",
            "Removes a role from an app, and with it all access that was given with it.",
            Permission::ManageApps,
            Shape::of::<AppRoleShown>(),
            remove_app_role,
        )
        .more("Whoever has access to the app only with this role can no longer open it, in every organization that the app is open to. To keep them, give them access without it first. The answer is the role as it was.")
        .versioned(),
    ]
}

fn of_opening<S: Storage>() -> Vec<Route<S>> {
    const AS_THE_DECISION: &str = "This asks the same decision that a sign-in asks, as for someone who has just proven all that the sign-in rules want. What belongs to the person alone is not told here: that whoever runs Hallkeep has disabled them, or how they last signed in.";
    vec![
        Route::inside(
            Method::GET,
            "/apps/{app}/people",
            "who_can_open",
            "Lists the people with whether each can open an app, through which access, and why not.",
            Permission::Read,
            Shape::list_of::<PersonOpening>(),
            who_can_open,
        )
        .more(AS_THE_DECISION)
        .lists(&[
            Parameter {
                what: "Only who is called something like this. Every word has to be somewhere in their name or their address, in capitals or not.",
                example: "robin",
                ..SEARCH
            },
            Parameter {
                name: "person",
                what: "Only this person, by their id. Someone who has left is shown with `ended`.",
                example: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                takes: Takes::Text,
            },
            OPENS,
            Parameter {
                name: "ended",
                what: "Send true to also see those who have left.",
                example: "true",
                takes: Takes::Flag,
            },
        ]),
        Route::inside(
            Method::GET,
            "/people/{person}/apps",
            "what_opens",
            "Lists the apps with whether a person can open each, through which access, and why not.",
            Permission::Read,
            Shape::list_of::<AppOpening>(),
            what_opens,
        )
        .more(AS_THE_DECISION)
        .lists(&[SEARCH, OPENS]),
    ]
}

fn of_others<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/apps/{app}/organizations",
            "list_app_organizations",
            "Lists the organizations that an app is open or offered to, the own one among them.",
            Permission::Read,
            Shape::list_of::<ServedShown>(),
            served,
        )
        .lists(&[]),
        Route::inside(
            Method::POST,
            "/apps/{app}/offers",
            "offer_app",
            "Offers to open an app to another organization, which then decides.",
            Permission::ManageApps,
            Shape::of::<OfferShown>(),
            offer,
        )
        .more("Nothing comes of it until an admin there accepts it. From then on they give their own people access to the app. The app is told the roles that they give access with, and never the groups that people are in there, because another organization can call a group anything. Which organization someone came through it is told in the claim \"organization\", with its id and name. An organization that refuses one can be offered nothing more by this one for a day.")
        .takes::<AppToOffer>()
        .creates(),
        Route::inside(
            Method::DELETE,
            "/apps/{app}/organizations/{served}",
            "close_app",
            "Closes an app to an organization, or takes back the offer.",
            Permission::ManageApps,
            Shape::of::<ServedShown>(),
            close,
        )
        .more("The access that was given there is gone, and every sign-in to the app from there ends. An app that does not listen for sign-outs, or uses SAML, is told nothing: whoever is in it stays in until it ends that itself. The answer is how it was."),
        Route::inside(
            Method::GET,
            "/offers",
            "list_offers",
            "Lists the apps that other organizations offer to open to this one.",
            Permission::Read,
            Shape::list_of::<OfferShown>(),
            offers,
        )
        .lists(&[]),
        Route::inside(
            Method::POST,
            "/offers/{offer}/accept",
            "accept_offer",
            "Accepts an offer, which opens the app to this organization.",
            Permission::ManageApps,
            Shape::of::<OpenedShown>(),
            accept,
        )
        .more("Nobody can open the app until they are given access, as with an app of one's own. The organization that offered it learns the name of this one."),
        Route::inside(
            Method::DELETE,
            "/offers/{offer}",
            "refuse_offer",
            "Says no to an offer.",
            Permission::ManageApps,
            Shape::of::<OfferShown>(),
            refuse,
        )
        .more("The same organization's other offers here are refused with it, and it can make none here for a day. Accept first what you want of it. The answer is the offer as it was."),
        Route::inside(
            Method::GET,
            "/apps-from-others",
            "list_apps_from_others",
            "Lists the apps of other organizations that are open to this one.",
            Permission::Read,
            Shape::list_of::<OpenedShown>(),
            opened,
        )
        .lists(&[]),
        Route::inside(
            Method::DELETE,
            "/apps-from-others/{opened}",
            "give_up_app",
            "Gives up an app of another organization.",
            Permission::ManageApps,
            Shape::of::<OpenedShown>(),
            give_up,
        )
        .more("The access that was given to it here is gone, and every sign-in to it from here ends. An app that does not listen for sign-outs, or uses SAML, is told nothing: whoever is in it stays in until it ends that itself. To have it again, the other organization has to offer it again. The answer is how it was."),
    ]
}

/// An organization with its settings.
#[derive(Serialize, ToSchema)]
pub struct Organization {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "northwind")]
    name: String,
    #[schema(example = "Northwind Dental")]
    title: String,
    /// After how many days an entry of the audit log goes by itself.
    #[schema(example = 365)]
    audit_kept_days: u16,
    /// Whether a risky change that an agent asks for waits until a person allows it. It is so from the
    /// beginning, and only a person changes it.
    #[schema(example = true)]
    agents_need_approval: bool,
    /// Goes up with each change of this or of the sign-in rules. Send it as `If-Match` with a change
    /// that rests on what you read.
    #[schema(example = 3)]
    version: i64,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
    /// The configuration file that sets these. Null when none does.
    #[schema(required = true, example = "hallkeep.toml")]
    set_by_file: Option<String>,
}

impl Organization {
    fn of(settings: Settings, set_by_file: Option<String>) -> Self {
        Self {
            id: settings.organization.id.as_uuid(),
            name: settings.organization.name,
            title: settings.organization.title,
            audit_kept_days: settings.audit_kept_days,
            agents_need_approval: settings.agents_need_approval,
            version: settings.version,
            created_at: settings.created_at,
            set_by_file,
        }
    }
}

/// What to change of the organization.
#[derive(ToSchema)]
#[schema(example = json!({ "title": "Northwind Dental", "audit_kept_days": 730 }))]
#[allow(dead_code, reason = "it describes what `change` reads")]
pub struct OrganizationToChange {
    /// Addresses, files and commands that use the old name no longer find it.
    #[schema(
        max_length = 63,
        pattern = "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$",
        nullable = false
    )]
    name: Option<String>,
    /// What people read, on the sign-in page too.
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
    /// With fewer days, what is older goes within the hour, and does not come back. So an admin may give
    /// more, and only an owner fewer.
    #[schema(minimum = 30, maximum = 3660, nullable = false)]
    audit_kept_days: Option<u16>,
    /// Whether a risky change that an agent asks for waits until a person allows it. No key can change
    /// this. A person does, with a sign-in from the last 15 minutes.
    #[schema(nullable = false)]
    agents_need_approval: Option<bool>,
}

/// What to end.
#[derive(ToSchema)]
#[schema(example = json!({ "name": "northwind" }))]
#[allow(dead_code, reason = "it describes what `end` reads")]
pub struct OrganizationToEnd {
    /// The short name of the organization once more, so that nobody ends another one by mistake.
    #[schema(max_length = 63)]
    name: String,
}

/// An organization that has ended.
#[derive(Serialize, ToSchema)]
#[schema(as = EndedOrganization)]
pub struct EndedShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "northwind")]
    name: String,
    #[schema(example = "Northwind Dental")]
    title: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    ended_at: OffsetDateTime,
    /// Until when whoever runs Hallkeep can bring it back. What it had is removed after that.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-02-09T09:30:00Z")]
    kept_until: OffsetDateTime,
}

impl From<EndedOrganization> for EndedShown {
    fn from(ended: EndedOrganization) -> Self {
        Self {
            kept_until: ended.kept_until(),
            id: ended.organization.id.as_uuid(),
            name: ended.organization.name,
            title: ended.organization.title,
            ended_at: ended.ended_at,
        }
    }
}

/// A way to sign in.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = SignInMethod, example = "passkey")]
pub enum WayShown {
    /// It counts as the second step too.
    Passkey,
    Password,
    /// A code sent to an address that they have shown to be theirs.
    EmailCode,
    /// The organization's own login elsewhere.
    OutsideLogin,
    /// Google or GitHub, where whoever makes the app that the organization was made for has opened its login there to
    /// the customers of that app. It is never the only way, and where a second step is asked for, that comes on top.
    OutsideLoginOfApp,
}

const WAYS: [Way; 5] = [
    Way::Passkey,
    Way::Password,
    Way::EmailCode,
    Way::OutsideLogin,
    Way::OutsideLoginOfApp,
];

impl From<Way> for WayShown {
    fn from(way: Way) -> Self {
        match way {
            Way::Passkey => Self::Passkey,
            Way::Password => Self::Password,
            Way::EmailCode => Self::EmailCode,
            Way::OutsideLogin => Self::OutsideLogin,
            Way::OutsideLoginOfApp => Self::OutsideLoginOfApp,
        }
    }
}

/// What people have to prove before the organization lets them in.
#[derive(Serialize, ToSchema)]
pub struct SignInRules {
    /// Any one of these will do. With `outside_login` alone, everybody has to come through the
    /// organization's outside login.
    methods: Vec<WayShown>,
    /// The ids of the owners who come in with a passkey as well, where `methods` is `outside_login` alone:
    /// its server can be away. Whoever is no owner any more comes in as everybody else.
    #[schema(example = json!([]))]
    owners_with_passkey: Vec<Uuid>,
    /// Whether a second step is asked for after a password, a code or an outside login.
    #[schema(example = true)]
    second_step: bool,
    /// After how many minutes without a sign of them they have to sign in again, or up to a minute
    /// sooner. Each request to an app behind a front check that they open through this organization is a
    /// sign of them, and what they do in another organization's apps is none. A page that asks by itself
    /// in an open tab counts too, so only `longest_hours` ends such a session.
    #[schema(example = 1440)]
    idle_minutes: u16,
    /// After how many hours they have to sign in again in any case.
    #[schema(example = 168)]
    longest_hours: u16,
    /// That of the organization, which goes up with each change of its settings too.
    #[schema(example = 3)]
    version: i64,
    /// What is wrong with them, if anything is.
    notes: Vec<Note>,
    /// The configuration file that sets these. Null when none does.
    #[schema(required = true, example = "hallkeep.toml")]
    set_by_file: Option<String>,
}

impl SignInRules {
    fn of(now: RulesNow, set_by_file: Option<String>) -> Self {
        let rules = now.rules;
        let mut notes = Vec::new();
        if rules.are_unread() {
            notes.push(Note::new(
                "rules_unreadable",
                "Something in the stored rules cannot be read, perhaps because a later version of Hallkeep wrote it. Until that is mended nobody gets in.",
                "Send all four rules at once, which replaces what is stored.",
            ));
        } else if let Some(fault) = rules.fault() {
            notes.push(Note::new(
                "rules_nobody_meets",
                format!("Nobody can meet these rules, so nobody gets in. {fault}"),
                format!("Change \"{}\". Until then nothing else of the organization's settings can be changed.", field_of(fault)),
            ));
        }
        Self {
            methods: rules.methods.into_iter().map(WayShown::from).collect(),
            owners_with_passkey: ids(&rules.owners_with_passkey),
            second_step: rules.second_step,
            idle_minutes: rules.idle_minutes,
            longest_hours: rules.longest_hours,
            version: now.version,
            notes,
            set_by_file,
        }
    }
}

fn ids(members: &BTreeSet<MembershipId>) -> Vec<Uuid> {
    members.iter().map(|id| id.as_uuid()).collect()
}

/// Whom a change of the sign-in rules would touch.
#[derive(Serialize, ToSchema)]
pub struct RulesTouches {
    /// All who belong to the organization.
    #[schema(example = 42)]
    people: u64,
    /// Of them, who joined or came back within the last seven days. They are in none of the other counts,
    /// since what somebody new has set up would tell whether they were here before.
    #[schema(example = 2)]
    joined_lately: u64,
    /// Of the others, who have not said here that their address is theirs, because somebody else wrote it.
    /// They are in none of the counts below: what they could do would tell whether they have shown it
    /// elsewhere.
    #[schema(example = 0)]
    address_not_said: u64,
    /// By the rules as they are now.
    now: PeopleByRules,
    /// By the rules as they would be.
    then: PeopleByRules,
    worse: PeopleWorseOff,
}

/// How many people get in by some rules. Each who did not join lately is in one of these four.
#[derive(Serialize, ToSchema)]
pub struct PeopleByRules {
    /// They have what the rules want.
    #[schema(example = 32)]
    ready: u64,
    /// They get in, and are asked to set up a second step first.
    #[schema(example = 4)]
    second_step: u64,
    /// They get in, and have to set up something else first, such as a passkey.
    #[schema(example = 1)]
    another_way: u64,
    /// Nothing that they have gets them in, so they need a recovery. Without a mail server that includes
    /// whoever has a password alone and is asked for a second step: they could show nothing else.
    #[schema(example = 3)]
    no_way: u64,
}

/// How many people get in less easily by the new rules than by those of now. Each is in one of these, by
/// where they would stand then.
#[derive(Serialize, ToSchema)]
pub struct PeopleWorseOff {
    /// They would be asked to set up a second step.
    #[schema(example = 4)]
    second_step: u64,
    /// They would have to set up something else first, such as a passkey.
    #[schema(example = 0)]
    another_way: u64,
    /// They would not get in any more, and need a recovery.
    #[schema(example = 0)]
    no_way: u64,
}

impl From<GetIn> for PeopleByRules {
    fn from(get_in: GetIn) -> Self {
        Self {
            ready: get_in.ready,
            second_step: get_in.second_step,
            another_way: get_in.another_way,
            no_way: get_in.no_way,
        }
    }
}

impl From<Touches> for RulesTouches {
    fn from(touches: Touches) -> Self {
        let worse = touches.worse;
        Self {
            people: touches.people,
            joined_lately: touches.joined_lately,
            address_not_said: touches.address_not_said,
            now: touches.now.into(),
            then: touches.then.into(),
            worse: PeopleWorseOff {
                second_step: worse.second_step,
                another_way: worse.another_way,
                no_way: worse.no_way,
            },
        }
    }
}

/// What to change of the sign-in rules.
#[derive(ToSchema)]
#[schema(example = json!({ "methods": ["passkey"], "longest_hours": 24 }))]
#[allow(dead_code, reason = "it describes what `change_rules` reads")]
pub struct RulesToChange {
    /// All of them: those that are left out no longer count.
    #[schema(min_items = 1, max_items = 5, nullable = false)]
    methods: Option<Vec<WayShown>>,
    /// The ids of the owners who may come in with a passkey as well, all of them. It goes with `outside_login`
    /// alone, which only an owner sets who is signed in: they name themselves, have a passkey and came by that
    /// login within the last 15 minutes. With any other method nobody is named.
    #[schema(max_items = 100, nullable = false)]
    owners_with_passkey: Option<Vec<Uuid>>,
    #[schema(nullable = false)]
    second_step: Option<bool>,
    /// A page behind a front check that asks by itself in an open tab counts as a sign of its person, so
    /// only `longest_hours` ends such a session.
    #[schema(minimum = 1, maximum = 44640, nullable = false)]
    idle_minutes: Option<u16>,
    #[schema(minimum = 1, maximum = 8760, nullable = false)]
    longest_hours: Option<u16>,
}

/// A role to give.
#[derive(ToSchema)]
#[schema(example = json!({ "role": "auditor" }))]
#[allow(dead_code, reason = "it describes what `give_role` reads")]
pub struct RoleToGive {
    role: RoleShown,
}

/// A role in an app.
#[derive(Serialize, ToSchema)]
#[schema(as = AppRole)]
pub struct AppRoleShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    /// What the app is told.
    #[schema(example = "editor")]
    name: String,
    #[schema(example = "Editor")]
    title: String,
    /// How many times this organization gave access with it.
    #[schema(example = 0)]
    grants: i64,
    /// Goes up with each change.
    #[schema(example = 3)]
    version: i64,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
}

impl From<AppRole> for AppRoleShown {
    fn from(role: AppRole) -> Self {
        Self {
            id: role.id.as_uuid(),
            name: role.name,
            title: role.title,
            grants: role.grants,
            version: role.version,
            created_at: role.created_at,
        }
    }
}

/// The role as it is from now on, and what that means.
#[derive(Serialize, ToSchema)]
#[schema(as = AppRoleSet)]
pub struct AppRoleSet {
    #[serde(flatten)]
    role: AppRoleShown,
    notes: Vec<Note>,
}

impl AppRoleSet {
    /// Where each who signs up to the app makes an organization of their own, they have the role for the taking.
    async fn of<S: Storage>(
        call: &Call<S>,
        app: &Ref<AppId>,
        role: AppRole,
    ) -> Result<Self, Problem> {
        let set = call.storage.sign_up_set(&call.by, app).await;
        let set = set.map_err(failed)?;
        let notes = match set.on_since.is_some() && set.rules.own {
            true => vec![Note::new(
                "role_for_the_taking",
                TAKES_THIS_ROLE,
                NO_ROLE_OF_OTHERS,
            )],
            false => Vec::new(),
        };
        Ok(Self {
            role: role.into(),
            notes,
        })
    }
}

/// A role to add to an app.
#[derive(ToSchema)]
#[schema(example = json!({ "name": "viewer", "title": "Viewer" }))]
#[allow(dead_code, reason = "it describes what `add_app_role` reads")]
pub struct AppRoleToAdd {
    /// What the app is told. Unique among the roles of the app: small letters, digits and hyphens.
    #[schema(max_length = 63, pattern = "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$")]
    name: String,
    /// What people read. Without it, the name.
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
}

/// What to change of a role in an app.
#[derive(ToSchema)]
#[schema(example = json!({ "title": "Can edit" }))]
#[allow(dead_code, reason = "it describes what `change_app_role` reads")]
pub struct AppRoleToChange {
    /// The app is told the new one from the next sign-in on.
    #[schema(
        max_length = 63,
        pattern = "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$",
        nullable = false
    )]
    name: Option<String>,
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
}

/// Access that someone has to an app.
#[derive(Serialize, ToSchema)]
pub struct AccessThrough {
    /// Of the access. Removing that takes it away.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    /// The group that they have it through. Null when it was given to them directly.
    #[schema(required = true)]
    group: Option<Short>,
    /// The role in the app that comes with it.
    #[schema(required = true, example = json!(null))]
    role: Option<String>,
}

/// A person who lost a role, as they are now.
#[derive(Serialize, ToSchema)]
pub struct PersonLowered {
    #[serde(flatten)]
    person: Person,
    /// The working keys that they made, or that were made with one of those, and that do less from now on.
    keys: Vec<KeyLessShown>,
}

impl PersonLowered {
    pub fn of(person: Member, keys: Vec<KeyLowered>) -> Self {
        Self {
            person: person.into(),
            keys: keys.into_iter().map(KeyLessShown::from).collect(),
        }
    }
}

/// A key that does less than it did.
#[derive(Serialize, ToSchema)]
#[schema(as = KeyLowered)]
pub struct KeyLessShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    agent: Who,
    /// What it does from now on, whatever role its agent has. With `member` it does nothing here. Null
    /// when it is refused.
    #[schema(required = true)]
    role: Option<RoleShown>,
}

impl From<KeyLowered> for KeyLessShown {
    fn from(key: KeyLowered) -> Self {
        Self {
            id: key.id.as_uuid(),
            agent: Who::of(key.agent, AgentId::as_uuid),
            role: key.role.map(RoleShown::from),
        }
    }
}

impl From<Given> for AccessThrough {
    fn from(given: Given) -> Self {
        Self {
            id: given.id.as_uuid(),
            group: given.group.map(|group| Short::of(group, GroupId::as_uuid)),
            role: given.role,
        }
    }
}

/// Whether a person can open an app.
#[derive(Serialize, ToSchema)]
pub struct PersonOpening {
    person: Who,
    /// Whether the app knew them before it came here, by an id from another login server that is kept for them.
    /// It takes whoever has none for somebody new when they first come from here.
    #[schema(example = false)]
    known_before: bool,
    #[serde(flatten)]
    answer: OpeningShown,
}

/// Whether an app can be opened by a person.
#[derive(Serialize, ToSchema)]
pub struct AppOpening {
    app: Short,
    #[serde(flatten)]
    answer: OpeningShown,
}

/// What the decision says.
#[derive(Serialize, ToSchema)]
#[schema(as = OpeningAnswer)]
pub struct OpeningShown {
    #[schema(example = true)]
    opens: bool,
    /// What the app would be told that they are. Empty when they would be refused.
    #[schema(example = json!(["editor"]))]
    roles: Vec<String>,
    /// Why they would be refused. Null when they would be let in.
    #[schema(required = true)]
    reason: Option<Note>,
    /// Each access that they have to it, also when they would be refused for something else.
    access: Vec<AccessThrough>,
}

impl OpeningShown {
    fn of<W>(opening: Opening<W>, organization: &str) -> (W, Self) {
        let (roles, reason) = match opening.opens {
            Ok(roles) => (roles.into_iter().collect(), None),
            Err(reason) => (Vec::new(), Some(why(&reason, organization))),
        };
        let grants = opening.grants.into_iter();
        let shown = Self {
            opens: reason.is_none(),
            roles,
            reason,
            access: grants.map(AccessThrough::from).collect(),
        };
        (opening.what, shown)
    }
}

/// Why someone would be refused, for whoever looks after the organization.
fn why(reason: &Reason, organization: &str) -> Note {
    let at = format!("/api/v1/organizations/{organization}");
    let (detail, fix) = match reason {
        Reason::AppOff => (
            "The app is turned off.".to_owned(),
            format!(
                "Turn it on with \"PATCH {at}/apps/...\" and {{\"enabled\": true}}. If it belongs to another organization, ask there."
            ),
        ),
        Reason::NotAMember => (
            "The app is not open to the people of this organization.".to_owned(),
            format!(
                "Offer it to this organization with \"POST {at}/apps/.../offers\", then accept that."
            ),
        ),
        Reason::Ended => (
            "Their membership has ended.".to_owned(),
            "Invite them again, if they should be here.".to_owned(),
        ),
        Reason::NoAccess => (
            "Neither they nor a group they are in was given access to the app.".to_owned(),
            format!("Give it with \"POST {at}/access\"."),
        ),
        Reason::ProofMissing(_) => (
            "Nobody can meet the sign-in rules of this organization, so nobody gets in.".to_owned(),
            format!("Look at \"GET {at}/rules\", which says what is wrong with them."),
        ),
        Reason::Disabled => (reason.to_string(), "Ask whoever runs Hallkeep.".to_owned()),
    };
    Note::new(reason.code(), detail, fix)
}

/// An organization that an app is open or offered to.
#[derive(Serialize, ToSchema)]
#[schema(as = AppOrganization)]
pub struct ServedShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    /// As it was called when it accepted. Null until then.
    #[schema(required = true, example = "northwind")]
    name: Option<String>,
    #[schema(required = true, example = "Northwind Dental")]
    title: Option<String>,
    /// Whether it has accepted. Until then the app is only offered to it.
    #[schema(example = true)]
    open: bool,
    /// Since when the app is open or offered to it.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    since: OffsetDateTime,
}

impl From<Served> for ServedShown {
    fn from(served: Served) -> Self {
        let (name, title) = served.called.unzip();
        Self {
            id: served.organization.as_uuid(),
            name,
            title,
            open: served.open,
            since: served.since,
        }
    }
}

/// Whom to offer an app to.
#[derive(ToSchema)]
#[schema(example = json!({ "to": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e" }))]
#[allow(dead_code, reason = "it describes what `offer` reads")]
pub struct AppToOffer {
    /// The other organization's id. Someone there has to give it to you: `GET /api/v1/me` shows it
    /// to them.
    to: Uuid,
}

/// An app that an organization offers to another.
#[derive(Serialize, ToSchema)]
#[schema(as = Offer)]
pub struct OfferShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    app: OfferedApp,
    /// What the organization is called that the app belongs to.
    #[schema(example = "Northwind Dental")]
    from: String,
    /// The id of the organization that it is offered to.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f")]
    to: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
}

/// What an offer says of the app.
#[derive(Serialize, ToSchema)]
pub struct OfferedApp {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "Wiki")]
    title: String,
}

impl From<Offer> for OfferShown {
    fn from(offer: Offer) -> Self {
        Self {
            id: offer.id.as_uuid(),
            app: OfferedApp {
                id: offer.app.as_uuid(),
                title: offer.app_title,
            },
            from: offer.owner_title,
            to: offer.to.as_uuid(),
            created_at: offer.created_at,
        }
    }
}

/// An app of another organization that is open to this one.
#[derive(Serialize, ToSchema)]
#[schema(as = AppFromOther)]
pub struct OpenedShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "wiki")]
    name: String,
    #[schema(example = "Wiki")]
    title: String,
    /// What the organization is called that the app belongs to, as it was in the offer.
    #[schema(required = true, example = "Northwind Dental")]
    from: Option<String>,
    /// Whether anyone can sign in to it at all, which the other organization decides.
    #[schema(example = true)]
    enabled: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    since: OffsetDateTime,
}

impl From<OpenedApp> for OpenedShown {
    fn from(opened: OpenedApp) -> Self {
        Self {
            id: opened.app.id.as_uuid(),
            name: opened.app.name,
            title: opened.app.title,
            from: opened.owner_title,
            enabled: opened.enabled,
            since: opened.since,
        }
    }
}

fn app<S>(call: &Call<S>) -> Result<Ref<AppId>, Problem> {
    call.reference("app", AppId::from_uuid, Thing::App)
}

fn role_of_app<S>(call: &Call<S>) -> Result<Ref<RoleId>, Problem> {
    call.reference("app_role", RoleId::from_uuid, Thing::Role)
}

fn person<S>(call: &Call<S>) -> Result<MembershipId, Problem> {
    call.id("person", MembershipId::from_uuid, Thing::Person)
}

fn offered<S>(call: &Call<S>) -> Result<OfferId, Problem> {
    call.id("offer", OfferId::from_uuid, Thing::Offer)
}

/// A whole number that counts something. Nought is taken where the rules themselves say why not.
fn count(value: &Value, from: u16, to: u16, what: &str) -> Read<u16> {
    let sent = value.as_u64().and_then(|sent| u16::try_from(sent).ok());
    match sent {
        Some(sent) if (from..=to).contains(&sent) => Ok(sent),
        _ => wrong(
            format!(
                "This has to be a whole number of {what}, from {} to {to}.",
                from.max(1)
            ),
            "Give one of those, without quotes.",
        ),
    }
}

fn way(value: &Value) -> Read<Way> {
    let sent = text(value)?;
    let known = WAYS.into_iter().find(|way| way.as_str() == sent);
    known.map_or_else(
        || {
            wrong(
                "There is no such way to sign in.",
                format!("Give one of: {}.", WAYS.map(Way::as_str).join(", ")),
            )
        },
        Ok,
    )
}

/// A switch in the address.
fn switch(value: &Value) -> Read<bool> {
    match value.as_str() {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => wrong("This is neither true nor false.", "Give true or false."),
    }
}

/// How many owners can be named at once.
const MOST_NAMED: usize = 100;

/// Why not everybody has to come through the outside login. It says of no other owner what they have.
fn only_outside(why: OnlyOutside) -> Problem {
    let about_names = |detail: String, fix: &str| {
        let code = Code::OnlyOutsideNotReady;
        Fault::new("owners_with_passkey", code, detail, fix).as_problem()
    };
    match why {
        OnlyOutside::ByOwner => Problem::new(
            Code::OnlyOutsideByOwner,
            "Whoever has everybody come through the outside login has to get in without it, and shows that themselves. So an owner does it, signed in, and no key, file or command. Nothing was changed.",
            "Ask an owner to do it, or leave another method beside \"outside_login\".",
        ),
        OnlyOutside::NameYourself => about_names(
            "When the other server is away, only the owners who are named here get in, and you are not among them. Nothing was changed.".to_owned(),
            "Add your own id, from \"GET /api/v1/organizations/{organization}/people\", or leave another method beside \"outside_login\".",
        ),
        OnlyOutside::NoOwner(id) => about_names(
            format!("{} is no owner here, and only owners can be named. Nothing was changed.", id.as_uuid()),
            "Leave this one out, or make them an owner first.",
        ),
        OnlyOutside::NotTheRule => about_names(
            "Owners are named only where the rules take nothing but an outside login. With any other method they come in by that. Nothing was changed.".to_owned(),
            "Leave \"owners_with_passkey\" out, or send \"methods\" with \"outside_login\" alone.",
        ),
        OnlyOutside::NoPasskey => Problem::new(
            Code::OnlyOutsideNotReady,
            "You have no passkey, so you would not get in either when the other server is away. Nothing was changed.",
            "Set up a passkey on your page of ways to sign in, and send this again.",
        ),
        OnlyOutside::ComeByItFirst => Problem::new(
            Code::OnlyOutsideNotReady,
            "You did not sign in by the organization's own outside login within the last 15 minutes, so nobody knows whether it lets you in. Nothing was changed.",
            "Sign in by its button, and send this again.",
        ),
    }
}

fn nothing_more(query: Fields) -> Result<(), Problem> {
    query.done(Some(()))
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let settings = call.storage.settings(&call.by).await.map_err(failed)?;
    settings_shown(settings, &call).await
}

/// Which file sets something of the organization's own.
async fn file_of<S: Storage>(what: Pointed, call: &Call<S>) -> Result<Option<String>, Problem> {
    call.storage.set_by(&call.by, &what).await.map_err(failed)
}

async fn settings_shown<S: Storage>(settings: Settings, call: &Call<S>) -> Result<Answer, Problem> {
    let version = settings.version;
    let set_by_file = file_of(Pointed::Organization, call).await?;
    Ok(Answer::of(&Organization::of(settings, set_by_file)).at_version(version))
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let change = SettingsChange {
        name: body.may("name", rules::name),
        title: body.may("title", rules::title),
        audit_kept_days: body.may("audit_kept_days", |value| {
            count(
                value,
                *AUDIT_KEPT_DAYS.start(),
                *AUDIT_KEPT_DAYS.end(),
                "days",
            )
        }),
        agents_need_approval: body.may("agents_need_approval", flag),
    };
    body.done(Some(()))?;
    let settings = call
        .storage
        .change_settings(&call.by, call.version, &change)
        .await;
    settings_shown(settings.map_err(failed)?, &call).await
}

async fn show_rules<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let rules = call.storage.sign_in_rules(&call.by).await;
    rules_shown(rules.map_err(failed)?, &call).await
}

async fn rules_shown<S: Storage>(rules: RulesNow, call: &Call<S>) -> Result<Answer, Problem> {
    let version = rules.version;
    let set_by_file = file_of(Pointed::Rules, call).await?;
    Ok(Answer::of(&SignInRules::of(rules, set_by_file)).at_version(version))
}

fn rules_change<S>(call: &mut Call<S>) -> Result<RulesChange, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let change = RulesChange {
        methods: body.may("methods", |value| {
            let ways = each(value, WAYS.len(), "Name each way once.", way)?;
            Ok(ways.into_iter().collect())
        }),
        owners_with_passkey: body.may("owners_with_passkey", |value| {
            let owners = each(value, MOST_NAMED, "Name fewer owners.", |value| {
                an_id(value, MembershipId::from_uuid, PEOPLE)
            })?;
            Ok(owners.into_iter().collect())
        }),
        second_step: body.may("second_step", flag),
        idle_minutes: body.may("idle_minutes", |value| count(value, 0, 44640, "minutes")),
        longest_hours: body.may("longest_hours", |value| count(value, 0, 8760, "hours")),
    };
    body.done(Some(change))
}

async fn end<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let name = body.need("name", "\"northwind\"", |value| Ok(text(value)?.to_owned()));
    let name = body.done(name)?;
    let ended = call.storage.end_organization(&call.by, &name);
    Ok(Answer::of(&EndedShown::from(ended.await.map_err(failed)?)))
}

async fn weigh_rules<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let change = rules_change(&mut call)?;
    let touches = call
        .storage
        .weigh_rules(&call.by, call.version, &change, call.now)
        .await;
    Ok(Answer::of(&RulesTouches::from(touches.map_err(failed)?)))
}

async fn change_rules<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let change = rules_change(&mut call)?;
    let rules = call
        .storage
        .change_rules(&call.by, call.version, &change, call.now)
        .await;
    rules_shown(rules.map_err(failed)?, &call).await
}

async fn give_role<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let person = person(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let role = body.need("role", "\"auditor\"", |value| {
        Role::from_name(text(value)?).map_or_else(
            || {
                wrong(
                    "There is no such role inside Hallkeep.",
                    format!(
                        "Give one of: {}. A role in an app is given with access to the app.",
                        names_of_roles()
                    ),
                )
            },
            Ok,
        )
    });
    let role = body.done(role)?;
    let person = call.storage.give_role(&call.by, person, role).await;
    Ok(Answer::of(&Person::from(person.map_err(failed)?)))
}

fn names_of_roles() -> String {
    Role::ALL.map(Role::as_str).join(", ")
}

async fn take_role<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let person = person(&call)?;
    let sent = call.reference("inside_role", |id| id, Thing::Role).ok();
    let role = match sent {
        Some(Ref::Name(name)) => Role::from_name(&name),
        _ => None,
    };
    let Some(role) = role else {
        // Whoever is not there is told of first, whatever the role is.
        let there = call.storage.person(&call.by, person).await;
        there.map_err(failed)?;
        return Err(Problem::new(
            Code::RoleNotHeld,
            "There is no such role inside Hallkeep, so nobody has it.",
            format!("Give one of: {}.", names_of_roles()),
        ));
    };
    let taken = call.storage.take_role(&call.by, person, role).await;
    let (person, keys) = taken.map_err(failed)?;
    Ok(Answer::of(&PersonLowered::of(person, keys)))
}

async fn app_roles<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let page = page(&mut call.query, RoleId::from_uuid);
    nothing_more(std::mem::take(&mut call.query))?;
    let roles = call.storage.app_roles(&call.by, &app(&call)?, page).await;
    let roles = roles.map_err(failed)?;
    let roles = List::of(roles, |one| one.id.as_uuid(), AppRoleShown::from);
    Ok(Answer::of(&roles))
}

async fn app_role<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let (app, role) = (app(&call)?, role_of_app(&call)?);
    let role = call.storage.app_role(&call.by, &app, &role).await;
    let role = role.map_err(failed)?;
    let version = role.version;
    Ok(Answer::of(&AppRoleShown::from(role)).at_version(version))
}

async fn add_app_role<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let app = app(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let name = body.need("name", "\"viewer\"", rules::name);
    let title = body.may("title", rules::title);
    let new = name.map(|name| NewAppRole {
        title: title.unwrap_or_else(|| name.clone()),
        name,
    });
    let new = body.done(new)?;
    let made = call
        .storage
        .add_app_role(&call.by, &app, &new, call.once.as_ref(), call.now)
        .await;
    let made = made.map_err(failed)?;
    let before = matches!(made, Made::Before(_));
    let role = made.into_inner();
    let version = role.version;
    let shown = AppRoleSet::of(&call, &app, role).await?;
    Ok(Answer::made(&shown, before).at_version(version))
}

async fn change_app_role<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let (app, role) = (app(&call)?, role_of_app(&call)?);
    let mut body = std::mem::take(&mut call.body);
    let change = AppRoleChange {
        name: body.may("name", rules::name),
        title: body.may("title", rules::title),
    };
    body.done(Some(()))?;
    let role = call
        .storage
        .change_app_role(&call.by, &app, &role, call.version, &change)
        .await;
    let role = role.map_err(failed)?;
    let version = role.version;
    let shown = AppRoleSet::of(&call, &app, role).await?;
    Ok(Answer::of(&shown).at_version(version))
}

async fn remove_app_role<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let (app, role) = (app(&call)?, role_of_app(&call)?);
    let role = call
        .storage
        .remove_app_role(&call.by, &app, &role, call.version)
        .await;
    Ok(Answer::of(&AppRoleShown::from(role.map_err(failed)?)))
}

async fn who_can_open<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page: Page<MembershipId> = page(&mut query, MembershipId::from_uuid);
    let filter = OpeningFilter {
        search: search(&mut query),
        person: query.may("person", |value| {
            an_id(
                value,
                MembershipId::from_uuid,
                "\"GET /api/v1/organizations/{organization}/people\"",
            )
        }),
        opens: query.may("opens", switch),
        ended: query.may("ended", switch).unwrap_or(false),
    };
    nothing_more(query)?;
    if let Some(person) = filter.person {
        // Somebody of another organization is not there, as everywhere.
        let found = call.storage.person(&call.by, person).await;
        found.map_err(|error| failed(error).at("person"))?;
    }
    let who = call
        .storage
        .who_can_open(&call.by, &app(&call)?, &filter, page, call.now)
        .await;
    let who = who.map_err(failed)?;
    let who = List::of(
        who,
        |one| one.what.id.as_uuid(),
        |one| {
            let (person, answer) = OpeningShown::of(one, call.organization());
            let known_before = person.known_before;
            let person = hallkeep_core::Named {
                id: person.id,
                name: person.name,
            };
            PersonOpening {
                known_before,
                person: Who::of(person, MembershipId::as_uuid),
                answer,
            }
        },
    );
    Ok(Answer::of(&who))
}

async fn what_opens<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page: Page<AppId> = page(&mut query, AppId::from_uuid);
    let filter = OpeningFilter {
        search: search(&mut query),
        person: None,
        opens: query.may("opens", switch),
        ended: false,
    };
    nothing_more(query)?;
    let what = call
        .storage
        .what_opens(&call.by, person(&call)?, &filter, page, call.now)
        .await;
    let what = what.map_err(failed)?;
    let what = List::of(
        what,
        |one| one.what.id.as_uuid(),
        |one| {
            let (app, answer) = OpeningShown::of(one, call.organization());
            AppOpening {
                app: Short::of(app, AppId::as_uuid),
                answer,
            }
        },
    );
    Ok(Answer::of(&what))
}

async fn served<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let page = page(&mut call.query, OrganizationId::from_uuid);
    nothing_more(std::mem::take(&mut call.query))?;
    let served = call.storage.served(&call.by, &app(&call)?, page).await;
    let served = served.map_err(failed)?;
    let served = List::of(served, |one| one.organization.as_uuid(), ServedShown::from);
    Ok(Answer::of(&served))
}

async fn offer<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let app = app(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let such_as = "\"0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e\"";
    let to = body.need("to", such_as, |value| {
        an_id(
            value,
            OrganizationId::from_uuid,
            "\"GET /api/v1/me\", which someone in the other organization has to ask",
        )
    });
    let to = body.done(to)?;
    let made = call
        .storage
        .offer_app(&call.by, &app, to, call.once.as_ref(), call.now)
        .await;
    let made = made.map_err(failed)?;
    let before = matches!(made, Made::Before(_));
    let offer = OfferShown::from(made.into_inner());
    Ok(Answer::made(&offer, before))
}

async fn close<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let app = app(&call)?;
    let to = call.id("served", OrganizationId::from_uuid, Thing::App);
    let to = to.map_err(|_| Problem::from(OrganizationFailure::NotOpenThere))?;
    let served = call.storage.close_app(&call.by, &app, to).await;
    Ok(Answer::of(&ServedShown::from(served.map_err(failed)?)))
}

async fn offers<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let page = page(&mut call.query, OfferId::from_uuid);
    nothing_more(call.query)?;
    let offers = call.storage.offers(&call.by, page).await.map_err(failed)?;
    let offers = List::of(offers, |one| one.id.as_uuid(), OfferShown::from);
    Ok(Answer::of(&offers))
}

async fn accept<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let opened = call.storage.accept_offer(&call.by, offered(&call)?).await;
    Ok(Answer::of(&OpenedShown::from(opened.map_err(failed)?)))
}

async fn refuse<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let offer = call.storage.refuse_offer(&call.by, offered(&call)?).await;
    Ok(Answer::of(&OfferShown::from(offer.map_err(failed)?)))
}

async fn opened<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let page = page(&mut call.query, AppId::from_uuid);
    nothing_more(call.query)?;
    let opened = call.storage.opened_apps(&call.by, page).await;
    let opened = opened.map_err(failed)?;
    let opened = List::of(opened, |one| one.app.id.as_uuid(), OpenedShown::from);
    Ok(Answer::of(&opened))
}

async fn give_up<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let app = call.id("opened", AppId::from_uuid, Thing::App);
    let given_up = call
        .storage
        .give_up_app(&call.by, app.map_err(|_| not_from_others())?)
        .await;
    let given_up = given_up.map_err(|error| match failed(error) {
        wrong if wrong.code == Code::AppNotFound => not_from_others(),
        other => other,
    })?;
    Ok(Answer::of(&OpenedShown::from(given_up)))
}

fn not_from_others() -> Problem {
    Problem::new(
        Code::AppNotFound,
        "No app of another organization with this id is open to this one.",
        "List them with \"GET /api/v1/organizations/{organization}/apps-from-others\", and use the id from there. An app of one's own cannot be given up, only removed.",
    )
}

fn field_of(fault: RulesFault) -> &'static str {
    match fault {
        RulesFault::NoMethod => "methods",
        RulesFault::NoIdleTime => "idle_minutes",
        RulesFault::NoTime => "longest_hours",
    }
}

/// A way to sign in, as a sentence names it.
fn called(way: Way) -> &'static str {
    match way {
        Way::Passkey => "a passkey",
        Way::Password => "a password",
        Way::EmailCode => "a code by mail",
        Way::OutsideLogin => "another login",
        Way::OutsideLoginOfApp => "the app's login at Google or GitHub",
    }
}

/// What someone has to do before they make rules that ask for this.
fn first(missing: &Missing) -> (String, String) {
    match missing {
        Missing::Method(ways) => {
            let ways: Vec<_> = ways.iter().map(|way| called(*way)).collect();
            let ways = ways.join(" or ");
            (
                format!("These rules ask for {ways}, and you did not sign in that way."),
                format!(
                    "Sign in with {ways} first, so that it is sure that you can, then save again."
                ),
            )
        }
        Missing::SecondStep => (
            "These rules want a second step, and you signed in without one.".to_owned(),
            "Set up a second step, sign in with it, then save again.".to_owned(),
        ),
        Missing::SignIn => (
            "By these rules your own sign-in is over already.".to_owned(),
            "Sign in again and save straight after that, or allow more time.".to_owned(),
        ),
        Missing::AnotherWay => (
            "You signed in with the login of another organization, which counts for nothing here."
                .to_owned(),
            "Sign in another way, then save again.".to_owned(),
        ),
    }
}

impl From<OrganizationFailure> for Problem {
    fn from(why: OrganizationFailure) -> Self {
        match why {
            OrganizationFailure::NameTaken => Fault::new(
                "name",
                Code::NameTaken,
                "This short name cannot be had: it is in use in this Hallkeep.",
                "Choose another name.",
            )
            .as_problem(),
            OrganizationFailure::ExternalIdTaken => Fault::new(
                "external_id",
                Code::ExternalIdTaken,
                "Another group in the organization has this outside id, so the other system could not tell them apart.",
                "Take it from the other group first, with null, or give another.",
            )
            .as_problem(),
            OrganizationFailure::AlreadyHasRole => Self::new(
                Code::AlreadyHasRole,
                "The person has this role already. Nothing was changed.",
                "There is nothing left to do.",
            ),
            OrganizationFailure::NoLeaveDate => Self::new(
                Code::NoLeaveDate,
                "No date is set on which this person leaves. Nothing was changed.",
                "There is nothing to take back. \"GET /api/v1/organizations/{organization}/people/{person}\" says whether there is one.",
            ),
            OrganizationFailure::LeaveDatePassed => Self::new(
                Code::LeaveDatePassed,
                "This time has come already. Nothing was changed.",
                "Give a time that is still to come, or end their membership now with \"DELETE /api/v1/organizations/{organization}/people/{person}\".",
            ),
            OrganizationFailure::OwnAmongOthers => Self::new(
                Code::OwnAmongOthers,
                "You are one of them, and you leave by yourself, not in a list of others. Nothing was changed.",
                "Leave yourself out of the list. To leave, do that by itself, on your own page.",
            ),
            OrganizationFailure::LeaveDateDecided => Self::new(
                Code::LeaveDateDecided,
                "Somebody else set the date on which you leave, so you cannot take it back or move it. Nothing was changed.",
                "Ask another person who may end your membership: an owner, or an admin if you are not an owner.",
            ),
            OrganizationFailure::RoleNotHeld => Self::new(
                Code::RoleNotHeld,
                "The person does not have this role. Nothing was changed.",
                "There is nothing to take. \"GET /api/v1/organizations/{organization}/people/{person}\" shows the roles they have.",
            ),
            OrganizationFailure::RulesNobodyMeets(fault) => Fault::new(
                field_of(fault),
                Code::RulesNobodyMeets,
                format!("With this nobody could sign in. Nothing was changed. {fault}"),
                format!("Send \"{}\" with a value that can be met.", field_of(fault)),
            )
            .as_problem(),
            OrganizationFailure::RulesUnread => Self::new(
                Code::RulesUnreadable,
                "Something in the stored rules cannot be read, so changing only a part would lose the rest without a word. Nothing was changed.",
                "Send all four at once: \"methods\", \"second_step\", \"idle_minutes\" and \"longest_hours\".",
            ),
            OrganizationFailure::RulesShutOutMaker(missing) => {
                let (detail, fix) = first(&missing);
                Self::new(
                    Code::RulesShutOutMaker,
                    format!("{detail} You would shut yourself out. Nothing was changed."),
                    fix,
                )
            }
            OrganizationFailure::RulesShutOutOwners => Self::new(
                Code::RulesShutOutOwners,
                "No owner who counts here has what these rules want. One who joined or came back within the last seven days does not count yet, unless they send this themselves, signed in, or are the first owner of an organization that is as new. Nothing was changed.",
                format!(
                    "Have an owner set up a passkey, or a second step beside their password, whichever these rules want. A code by mail counts only while Hallkeep has a mail server, and an outside login does not count: it is not theirs, and with its server away nobody would come in, so leave another method beside it. {AN_OWNER_CAN_SAY_SO} Then send this again."
                ),
            ),
            OrganizationFailure::OnlyOutside(why) => only_outside(why),
            OrganizationFailure::SecondStepWithOutside => Self::new(
                Code::OutsideLoginSecondStep,
                "People sign in by an outside login, and nobody is asked for a second step who comes by it. So these rules would promise what does not hold. Nothing was changed.",
                format!("{WITHOUT_A_SECOND_STEP} Or turn the login off first."),
            ),
            OrganizationFailure::OutsideStillOn => Self::new(
                Code::OutsideLoginIsOn,
                "An outside login is on, and its button would lead to a page that lets nobody in. Nothing was changed.",
                "Leave \"outside_login\" among the methods. To have nobody come by it any more, turn it off with \"POST /api/v1/organizations/{organization}/outside-logins/{outside_login}/turn-off\": the rules follow by themselves.",
            ),
            OrganizationFailure::LogShortenedByOwner => Self::new(
                Code::LogShortenedByOwner,
                "With fewer days, what is older is removed from the audit log for good, so only an owner may set them. Nothing was changed.",
                "Leave the days as they are or give more, or ask an owner of the organization to do it.",
            ),
            OrganizationFailure::EndedByOwner => Self::new(
                Code::EndedByOwner,
                "Only an owner of the organization ends it, signed in, and no key. Nothing was changed.",
                "Ask an owner of the organization to do it. Whoever runs Hallkeep can too, with \"hallkeep end-organization\".",
            ),
            OrganizationFailure::RestoreDoneByOwner => Self::new(
                Code::RestoreDoneByOwner,
                "Only an owner of the organization says that all was looked at after the restore, signed in, and no key. Nothing was changed.",
                "See to what is on the list, and ask an owner of the organization to say that it is done.",
            ),
            OrganizationFailure::NameRemovedByOwner => Self::new(
                Code::NameRemovedByOwner,
                "Only an owner of the organization takes out somebody's name, signed in, and no key. Nothing was changed.",
                "Ask an owner of the organization to do it. Whoever runs Hallkeep can too, with \"hallkeep remove-name\".",
            ),
            OrganizationFailure::NotLeftLongEnough => Self::new(
                Code::NotLeftLongEnough,
                "Their name can be taken out once they have been gone 30 days. Nothing was changed.",
                "End their membership first if they are still here, and ask again 30 days after they left.",
            ),
            OrganizationFailure::AccountStillOpen => Self::new(
                Code::AccountStillOpen,
                "An account of theirs in an app waits for a person, or is still to be closed, and what is known of them is needed for that. Nothing was changed.",
                "Look at their report and at the apps with provisioning. Ask again when each account is closed.",
            ),
            OrganizationFailure::InvitedAgain => Self::new(
                Code::InvitedAgain,
                "An invitation to their address can still be accepted, so they may be coming back. Nothing was changed.",
                "End the invitation first if they are not.",
            ),
            OrganizationFailure::EndsAnother => Fault::new(
                "name",
                Code::NotItsName,
                "This is not the short name of the organization that would end. Nothing was changed.",
                "Look at which organization this is. If it is the right one, send its short name. \"GET /api/v1/me\" shows it.",
            )
            .as_problem(),
            OrganizationFailure::Ended => Self::new(
                Code::OrganizationEnded,
                "The organization has ended, and nothing was changed.",
                "Ask whoever runs Hallkeep, who can bring it back for 30 days after its end.",
            ),
            OrganizationFailure::RulesFirst => Self::new(
                Code::RulesFirst,
                "The organization has sign-in rules that nobody can meet, and nothing else of its settings can be changed until those are mended.",
                "Look at \"GET /api/v1/organizations/{organization}/rules\", which says what is wrong. Mend that with \"PATCH /api/v1/organizations/{organization}/rules\", then send this again.",
            ),
            OrganizationFailure::NobodyToOffer => Fault::new(
                "to",
                Code::NobodyToOffer,
                "There is no organization with this id.",
                "Ask someone in the other organization for its id. \"GET /api/v1/me\" shows it to them.",
            )
            .as_problem(),
            OrganizationFailure::AlreadyOffered => Self::new(
                Code::AlreadyOffered,
                "The app was offered to this organization before, and it has not answered. Nothing was changed.",
                "Wait for its answer. To take the offer back, use \"DELETE /api/v1/organizations/{organization}/apps/{app}/organizations/\" with its id.",
            ),
            OrganizationFailure::OfferRefusedLately(from) => Self::new(
                Code::OfferRefusedLately,
                "The organization refused an app of yours less than a day ago, and is offered nothing more until that day is over. Nothing was changed.",
                format!(
                    "Ask someone there first whether they want this one. It can be offered from {} on.",
                    from.format(&Rfc3339).unwrap_or_default()
                ),
            ),
            OrganizationFailure::TooManyAppRoles => Self::new(
                Code::TooManyAppRoles,
                format!("The app has {MOST_APP_ROLES} roles, which is the most there can be. No role was added."),
                "Remove a role that nobody needs. \"GET /api/v1/organizations/{organization}/apps/{app}/roles\" lists them, with how often each was given.",
            ),
            OrganizationFailure::TooManyOffersToOne => Self::new(
                Code::TooManyOffers,
                format!("{OFFERS_TO_ONE} offers of yours wait for the answer of this organization, and there can be no more. Nothing was changed."),
                "Wait until it answers one, or take one back with \"DELETE /api/v1/organizations/{organization}/apps/{app}/organizations/\" and its id.",
            ),
            OrganizationFailure::TooManyOffersThere => Self::new(
                Code::TooManyOffers,
                format!("{OFFERS_WAITING} offers wait for the answer of this organization, and there can be no more. Nothing was changed."),
                "Only they can make room. Ask someone who manages the apps there to accept or refuse some of what waits for them, and then send this again.",
            ),
            OrganizationFailure::AlreadyOpen => Self::new(
                Code::AlreadyOpen,
                "The app is open to this organization already. Nothing was changed.",
                "There is nothing left to do.",
            ),
            OrganizationFailure::NotOpenHere => Self::new(
                Code::NotOpenHere,
                "The app is closed to the people of its own organization, so access to it would open nothing. Nothing was changed.",
                "Open it again: offer it to this organization with \"POST /api/v1/organizations/{organization}/apps/.../offers\" and the organization's own id, then accept that.",
            ),
            OrganizationFailure::NotOpenThere => Self::new(
                Code::OpeningNotFound,
                "The app is neither open nor offered to an organization with this id. Nothing was changed.",
                "List those it is open or offered to with \"GET /api/v1/organizations/{organization}/apps/{app}/organizations\", and use the id from there.",
            ),
            OrganizationFailure::SeveralApps => Self::new(
                Code::SeveralApps,
                "More than one organization has opened an app with this short name to this one.",
                "Use the app's id. \"GET /api/v1/organizations/{organization}/apps-from-others\" lists them.",
            ),
        }
    }
}
