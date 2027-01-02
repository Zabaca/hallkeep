//! Inviting people, and changing and ending memberships (ticket 13).

use axum::http::Method;
use hallkeep_core::{
    Actor, AppId, FailedLetter, GroupId, HadMailbox, INVITATION_LASTS, Invitation,
    InvitationFailure, InvitationFilter, InvitationId, InvitationKind, InvitationState, JobId,
    LETTERS_TO_ONE_IN_A_DAY, Letter, Made, Mail, MailRoute, MemberChange, MembershipId,
    NewInvitation, NewLink, NotSentWhy, OPEN_INVITATIONS, Permission, Role, Sending, Thing,
    Through, Whose, could_be_a_link, cut_title, day_and_time,
};
use hallkeep_keys::{RandomToken, TokenKind, letter, own_letter};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Fields, Read, each, flag, text, wrong};
use crate::people::Person;
use crate::plans::words::{named, quoted};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Parameter, Route, Takes, a_reference, page, page_by_name};
use crate::shown::{ActorShown, List, Note, RoleShown, Short, SortedList};
use crate::{Storage, rules};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[(
    "invitation",
    "The invitation's id, from the list of invitations. It is not the link.",
)];

const GROUPS: usize = 50;

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/invitations",
            "list_invitations",
            "Lists the invitations, with what became of each and of its letter.",
            Permission::Read,
            Shape::sorted_list_of::<InvitationShown>(),
            list,
        )
        .more("One that was accepted, ended or has expired stays in the list for three weeks after its last day.")
        .lists(&[
            Parameter {
                name: "state",
                what: "Only those in this state. With open you also get the suspended ones.",
                example: "open",
                takes: Takes::OneOf(&["open", "accepted", "ended", "expired"]),
            },
            Parameter {
                name: "address",
                what: "Only those to this email address, in capitals or not.",
                example: "robin@example.com",
                takes: Takes::Text,
            },
        ]),
        Route::inside(
            Method::GET,
            "/invitations/{invitation}",
            "get_invitation",
            "Shows one invitation, with what became of it and of its letter.",
            Permission::Read,
            Shape::of::<InvitationShown>(),
            show,
        ),
        Route::inside(
            Method::POST,
            "/invitations",
            "invite",
            "Invites somebody into the organization by a link, which works once and for seven days.",
            Permission::ManagePeople,
            Shape::of::<InvitationMade>(),
            invite,
        )
        .more("The link is sent to the address when there is a mail server, and otherwise it is in this answer, to be passed on. Whoever has it can join with it, so pass it on only to the person it is for. An agent is not handed it unless a person allows that. Nobody invites as a role above their own. The link stops working when whoever made it may no longer give what it gives. Whether the address belongs to somebody in another organization is never said. An organization can have 500 open invitations. It can send 200 letters in a day, or as many as whoever runs Hallkeep sets, and 5 of those to one address. Links that are passed on by hand, and letters through a mail server of the organization's own that it has a login for, have no limit but the first. A customer of an app can name that app, which they can then open once they join.")
        .takes::<PersonToInvite>()
        .creates(),
        Route::inside(
            Method::POST,
            "/invitations/{invitation}/send-again",
            "invite_again",
            "Ends an invitation and makes another like it, with a new link and seven more days.",
            Permission::ManagePeople,
            Shape::of::<InvitationMade>(),
            invite_again,
        )
        .more("The link from before no longer works. The new one is from whoever sends this. Use it also when a link was lost: none can be shown again.")
        .takes::<LinkToMake>(),
        Route::inside(
            Method::DELETE,
            "/invitations/{invitation}",
            "end_invitation",
            "Ends an invitation, so that its link stops working.",
            Permission::ManagePeople,
            Shape::of::<InvitationShown>(),
            end,
        )
        .more("One that has ended or expired before stays as it was."),
        Route::inside(
            Method::PATCH,
            "/people/{person}",
            "change_person",
            "Changes what the organization calls a person, and leaves the rest as it is.",
            Permission::ManagePeople,
            Shape::of::<PersonChanged>(),
            change_person,
        )
        .more("The address is what this organization wrote down. They do not sign in by it, and it proves nothing about whose it is: apps are told of it only once the person has shown that it is theirs, and until then of none. Another organization that has the same person keeps its own.")
        .takes::<PersonToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::GET,
            "/mail/failed-letters",
            "list_failed_letters",
            "Lists the letters that did not go out lately, the newest first: to whom, why, and whether each is tried again.",
            Permission::Read,
            Shape::list_of::<FailedLetterShown>(),
            failed_letters,
        )
        .more("These are the letters with invitations, also of those that were accepted or ended since. One that was sent in the end is not among them, and each goes with its invitation, three weeks after its last day. To send one again, send its invitation again. What becomes of a recovery or a code by mail is told to nobody here: it would show what somebody did to sign in. That a mail server took a letter does not say that it arrived.")
        .lists(&[]),
    ]
}

/// A person as the organization shows them now.
#[derive(Serialize, ToSchema)]
pub struct PersonChanged {
    #[serde(flatten)]
    person: Person,
    /// What else to know. Often there is nothing.
    notes: Vec<Note>,
}

/// An invitation, without its link.
#[derive(Serialize, ToSchema)]
#[schema(as = Invitation)]
pub struct InvitationShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "robin@example.com")]
    address: String,
    /// What to call them until they say it themselves.
    #[schema(required = true, example = "Robin Vega")]
    name: Option<String>,
    /// What they become inside Hallkeep.
    role: RoleShown,
    groups: Vec<Short>,
    /// The app that they can open once they join, when the invitation itself gives one. Null otherwise. What the
    /// groups give is not said here.
    #[schema(required = true, example = json!(null))]
    app: Option<Short>,
    state: InvitationStateShown,
    /// Why its link does not work although nobody ended it, with what to do. Null for all but a suspended
    /// one.
    #[schema(required = true, example = json!(null))]
    why: Option<String>,
    /// When it was accepted or ended. Null for the others.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    over_at: Option<OffsetDateTime>,
    /// What came of the letter with the link. Null when there is none, and the link was passed on by
    /// hand.
    #[schema(required = true)]
    letter: Option<LetterShown>,
    /// Who invited, as they are called now. `system` when the key of an app did, which `by_app` names.
    made_by: ActorShown,
    /// The app whose key invited, where the organization is a customer of it. Null when somebody here did, and when
    /// the app is not open here any more.
    #[schema(required = true, example = json!(null))]
    by_app: Option<Short>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-17T09:30:00Z")]
    expires_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = InvitationState, example = "open")]
pub enum InvitationStateShown {
    /// Its link works.
    Open,
    /// Its link does not work, because whoever invited may not give this any more.
    Suspended,
    Accepted,
    /// Somebody ended it, or sent it again, which made another.
    Ended,
    Expired,
}

/// A letter on its way.
#[derive(Serialize, ToSchema)]
#[schema(as = Letter)]
pub struct LetterShown {
    state: LetterState,
    /// When the mail server took it. That it did does not say that it arrived.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-01-10T09:30:02Z")]
    sent_at: Option<OffsetDateTime>,
    /// What went wrong the last time, with what to do about it. Null when nothing did.
    #[schema(required = true, example = json!(null))]
    why: Option<String>,
}

impl LetterShown {
    /// None when there is none.
    fn of(sending: Sending) -> Option<Self> {
        let (state, sent_at, why) = match sending {
            Sending::ByHand => return None,
            Sending::Waiting { why } => (LetterState::Waiting, None, why),
            Sending::Sent(at) => (LetterState::Sent, Some(at), None),
            Sending::NotSent { why } => (LetterState::NotSent, None, why),
        };
        Some(Self {
            state,
            sent_at,
            why: why.map(said),
        })
    }
}

/// What went wrong with a letter, and what to do about it.
fn said(why: NotSentWhy) -> String {
    match why {
            NotSentWhy::Said(said) => said,
            NotSentWhy::Installation => "Something is wrong with the mail server of whoever runs Hallkeep. Tell them. Until it works, send the invitation again with \"hand_me_the_link\": true, and pass the link on.".to_owned(),
            NotSentWhy::InstallationUnsure => "The mail server of whoever runs Hallkeep was given this letter and did not say whether it took it, so it may have arrived. Ask the person before you send it again, and tell whoever runs Hallkeep.".to_owned(),
            NotSentWhy::InstallationRefused => "The mail server of whoever runs Hallkeep did not take this letter. Check the address. If it is right, tell them, or send the invitation again with \"hand_me_the_link\": true, and pass the link on.".to_owned(),
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(example = "sent")]
pub enum LetterState {
    /// It is sent within seconds, or tried again when something went wrong.
    Waiting,
    Sent,
    /// It was given up.
    NotSent,
}

/// A letter that did not go out the last time that it was tried.
#[derive(Serialize, ToSchema)]
#[schema(as = FailedLetter)]
pub struct FailedLetterShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    /// The invitation whose link it brings.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f")]
    invitation: Uuid,
    #[schema(example = "robin@example.com")]
    address: String,
    /// Null when the invitation names nobody.
    #[schema(required = true, example = "Robin Vega")]
    name: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    written_at: OffsetDateTime,
    /// Whether it is tried again by itself.
    #[schema(example = true)]
    is_tried_again: bool,
    /// When. Null when it is not, and when it waits for the mail server to answer at all, which is asked
    /// again every quarter of an hour at least.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2027-01-10T10:30:00Z")]
    again_at: Option<OffsetDateTime>,
    /// When it was given up. Null while it is tried again.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    given_up_at: Option<OffsetDateTime>,
    /// What went wrong the last time, with what to do about it. What the organization's own mail server
    /// answered is in its words.
    #[schema(example = "The mail server answered 550: no such mailbox.")]
    why: String,
}

impl From<FailedLetter> for FailedLetterShown {
    fn from(letter: FailedLetter) -> Self {
        let why = LetterShown::of(letter.sending).and_then(|letter| letter.why);
        Self {
            id: letter.id.as_uuid(),
            invitation: letter.invitation.as_uuid(),
            address: letter.address,
            name: letter.name,
            written_at: letter.written_at,
            is_tried_again: letter.given_up_at.is_none(),
            again_at: letter.again_at,
            given_up_at: letter.given_up_at,
            why: why.unwrap_or_default(),
        }
    }
}

/// An invitation that was just made.
#[derive(Serialize, ToSchema)]
pub struct InvitationMade {
    #[serde(flatten)]
    invitation: InvitationShown,
    /// The link to pass on. Only in the answer that made it, and only when no letter brings it.
    #[schema(
        required = true,
        example = "https://login.example.com/invitation/hk_invite_..."
    )]
    link: Option<String>,
    notes: Vec<Note>,
}

/// Whom to invite.
#[derive(ToSchema)]
#[schema(example = json!({ "address": "robin@example.com", "name": "Robin Vega", "groups": ["staff"] }))]
#[allow(dead_code, reason = "it describes what `invite` reads")]
pub struct PersonToInvite {
    /// Plain letters before the @. A domain in another alphabet is kept and shown as `xn--`, so that no
    /// address looks like somebody else's. Look at the answer for the one that was taken.
    #[schema(max_length = 254)]
    address: String,
    /// What to call them until they say it themselves.
    #[schema(max_length = 200, nullable = false)]
    name: Option<String>,
    /// What they become inside Hallkeep. Without this, a member: they open apps and change nothing here.
    #[schema(nullable = false)]
    role: Option<RoleShown>,
    /// The ids or short names of the groups that they come into, which give them access to apps.
    #[schema(max_items = 50, nullable = false)]
    groups: Option<Vec<String>>,
    /// An app that they can open once they join, by its id or short name. Only for a customer of an app, and only
    /// that app: the one that the organization was made for. It takes the permission `manage_access` too.
    /// Without this the invitation itself gives no app.
    #[schema(nullable = false)]
    app: Option<String>,
    /// Whether to send the link. With false it is in the answer, to be passed on by hand. Without this
    /// it is sent when there is a mail server.
    #[schema(nullable = false)]
    send: Option<bool>,
    /// For an agent, which is otherwise not handed the link: true to get it and pass it on. Whoever has it
    /// can join, so that waits until a person allows it.
    #[schema(nullable = false)]
    hand_me_the_link: Option<bool>,
}

/// How the new link gets to them.
#[derive(ToSchema)]
#[schema(example = json!({}))]
#[allow(dead_code, reason = "it describes what `invite_again` reads")]
pub struct LinkToMake {
    /// Whether to send the link. With false it is in the answer, to be passed on by hand. Without this
    /// it is sent when there is a mail server.
    #[schema(nullable = false)]
    send: Option<bool>,
    /// For an agent, which is otherwise not handed the link: true to get it and pass it on. Whoever has it
    /// can join, so that waits until a person allows it.
    #[schema(nullable = false)]
    hand_me_the_link: Option<bool>,
}

/// What to change of a person.
#[derive(ToSchema)]
#[schema(example = json!({ "name": "Robin Vega", "given_name": "Robin", "family_name": "Vega" }))]
#[allow(dead_code, reason = "it describes what `change_person` reads")]
pub struct PersonToChange {
    /// It is what apps are told when somebody comes to them through this organization.
    #[schema(max_length = 200, nullable = false)]
    name: Option<String>,
    /// Apps are told it once the person has shown that it is theirs, and until then they are told none.
    /// A domain in another alphabet is kept and shown as `xn--`.
    #[schema(max_length = 254, nullable = false)]
    address: Option<String>,
    /// Their first name, for apps that take the first and the last name apart. With null or empty text
    /// they have none.
    #[schema(max_length = 200)]
    given_name: Option<String>,
    /// Their last name, as the first.
    #[schema(max_length = 200)]
    family_name: Option<String>,
}

impl From<Invitation> for InvitationShown {
    fn from(one: Invitation) -> Self {
        let (state, over_at) = match one.state {
            InvitationState::Open => (InvitationStateShown::Open, None),
            InvitationState::Suspended => (InvitationStateShown::Suspended, None),
            InvitationState::Accepted(at) => (InvitationStateShown::Accepted, Some(at)),
            InvitationState::Ended(at) => (InvitationStateShown::Ended, Some(at)),
            InvitationState::Expired => (InvitationStateShown::Expired, None),
        };
        let letter = LetterShown::of(one.sending);
        let suspended = "Whoever invited may not give this any more, so the link does not work. Send the invitation again, which makes it yours, or end it.";
        let is_suspended = one.state == InvitationState::Suspended;
        let groups = one.groups.into_iter();
        let app = one.app.map(|app| Short::of(app, AppId::as_uuid));
        let made_by = match one.is_by_app {
            true => ActorShown::system(),
            false => one.made_by.into(),
        };
        Self {
            id: one.id.as_uuid(),
            address: one.address,
            name: one.name,
            role: one.role.into(),
            groups: groups
                .map(|group| Short::of(group, GroupId::as_uuid))
                .collect(),
            by_app: app.clone().filter(|_| one.is_by_app),
            app,
            state,
            why: is_suspended.then(|| suspended.to_owned()),
            over_at,
            letter,
            made_by,
            created_at: one.created_at,
            expires_at: one.expires_at,
        }
    }
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page_by_name(&mut query);
    let state = query.may("state", |value| {
        InvitationKind::from_name(text(value)?).map_or_else(
            || {
                wrong(
                    "An invitation has no such state to look for.",
                    "Give open, accepted, ended or expired.",
                )
            },
            Ok,
        )
    });
    let address = query.may("address", rules::mail_address);
    query.done(Some(()))?;
    let filter = InvitationFilter { state, address };
    let found = call.storage.invitations(&call.by, &filter, &page, call.now);
    let found = found.await.map_err(failed)?;
    let shown = SortedList::of(found, InvitationShown::from);
    Ok(Answer::of(&shown))
}

async fn failed_letters<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page(&mut query, JobId::from_uuid);
    query.done(Some(()))?;
    let found = call.storage.failed_letters(&call.by, page, call.now).await;
    let found = found.map_err(failed)?;
    let shown = List::of(found, |one| one.id.as_uuid(), FailedLetterShown::from);
    Ok(Answer::of(&shown))
}

fn invitation<S>(call: &Call<S>) -> Result<InvitationId, Problem> {
    call.id("invitation", InvitationId::from_uuid, Thing::Invitation)
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = invitation(&call)?;
    let one = call.storage.invitation(&call.by, id, call.now).await;
    Ok(Answer::of(&InvitationShown::from(one.map_err(failed)?)))
}

/// The role somebody is invited as.
fn invited_role(value: &Value) -> Read<Role> {
    Role::from_name(text(value)?).map_or_else(
        || {
            wrong(
                "There is no such role inside Hallkeep.",
                "Give member, auditor, helper, admin or owner. What they are in an app comes from the groups and the access they are given.",
            )
        },
        Ok,
    )
}

/// A link that was just made, and how it gets to them.
struct Link {
    new: NewLink,
    /// None when a letter brings it.
    shown: Option<String>,
    /// None also for an agent, which is told so.
    kept_back: bool,
}

/// What the caller said of how the link gets to them.
#[derive(Clone, Copy)]
struct Delivery {
    send: Option<bool>,
    /// An agent wants to pass it on itself.
    hand_over: bool,
}

impl Delivery {
    fn of(body: &mut Fields) -> Self {
        Self {
            send: body.may("send", flag),
            hand_over: body.may("hand_me_the_link", flag) == Some(true),
        }
    }
}

async fn link<S: Storage>(
    call: &Call<S>,
    to: &str,
    Delivery { send, hand_over }: Delivery,
) -> Result<Link, Problem> {
    let address = |token: &str| format!("{}/invitation/{token}", call.issuer);
    let is_agent = matches!(call.by.actor(), Actor::Agent(_));
    if hand_over && send == Some(true) {
        return Err(Fault::new(
            "hand_me_the_link",
            Code::ValueWrong,
            "A link that goes out by letter is handed to nobody. Nobody was invited.",
            "Leave out \"send\", or leave out this.",
        )
        .as_problem());
    }
    // When this waits for a person, whoever asked has the link already.
    let by_hand = || {
        let kind = TokenKind::Invitation;
        let link = call.secrets.door(&call.by, kind, hand_over, address)?;
        Ok(Link {
            new: NewLink {
                hash: link.hash,
                letter: None,
                handed: hand_over && is_agent,
            },
            shown: link.shown,
            kept_back: is_agent && !hand_over,
        })
    };
    if send == Some(false) || hand_over {
        return by_hand();
    }
    let own = call.storage.mail_settings(&call.by).await.map_err(failed)?;
    let through = if own.is_some() {
        MailRoute::Organization
    } else if call.post.has_server() {
        MailRoute::Installation
    } else if send == Some(true) {
        return Err(Fault::new(
            "send",
            Code::NoMailServer,
            "Neither the organization nor whoever runs Hallkeep has named a mail server. Nobody was invited.",
            "Leave this out to get the link in the answer and pass it on by hand, or name a mail server with \"PATCH /api/v1/organizations/{organization}/mail\".",
        )
        .as_problem());
    } else {
        return by_hand();
    };
    let token = RandomToken::new(TokenKind::Invitation).map_err(Problem::failed)?;
    let (address, hash) = (address(token.expose()), *token.hash().as_bytes());
    let who = call.storage.whoami(&call.by).await.map_err(failed)?;
    let until = call.now + INVITATION_LASTS;
    let customer_of = call
        .storage
        .whose_customer(&call.by)
        .await
        .map_err(failed)?;
    let customer_of = customer_of.as_ref();
    let customer_of = customer_of.map(|of| (of.owner_title.as_str(), of.title.as_str()));
    let mail = write(
        call,
        to,
        &who.name,
        &who.organization.title,
        customer_of,
        address,
        until,
    );
    let organization = call.by.organization();
    let job = match through {
        MailRoute::Organization => own_letter(&call.ring, organization, &mail),
        MailRoute::Installation => {
            letter(&call.ring, Whose::Organization(organization), None, &mail)
        }
    };
    let job = job.map_err(Problem::failed)?;
    let letter = Some(Letter { job, through });
    Ok(Link {
        new: NewLink {
            hash,
            letter,
            handed: false,
        },
        shown: None,
        kept_back: false,
    })
}

/// So many characters of a title in a subject leave the address after it in sight.
const IN_A_SUBJECT: usize = 60;

/// `name` is what whoever invites is called, and `title` where to.
pub fn write<S>(
    call: &Call<S>,
    to: &str,
    name: &str,
    title: &str,
    customer_of: Option<(&str, &str)>,
    address: String,
    until: OffsetDateTime,
) -> Mail {
    // What they are called was chosen by whoever invites, and the letter comes from Hallkeep.
    let title = Some(title).filter(|title| !could_be_a_link(title));
    let name = Some(name).filter(|name| !could_be_a_link(name));
    let invites = match (call.by.through(), name, title) {
        (Through::Session { .. }, Some(name), title) => {
            let title = title.unwrap_or("an organization");
            format!("{name} invites you to join {title}.")
        }
        // The customer has not asked for it.
        _ if call.is_by_app() => {
            let app = customer_of.map(|(_, app)| app);
            let app = app.filter(|app| !could_be_a_link(app));
            let app = app.map_or_else(|| "An app".to_owned(), |app| format!("The app {app}"));
            let title = title.unwrap_or("an organization");
            format!("{app} invites you to join {title}.")
        }
        // The name of a program says nothing to whoever gets this.
        (_, _, Some(title)) => format!("{title} invites you to join."),
        _ => "You are invited to join an organization.".to_owned(),
    };
    // A customer can call itself like any other organization, so the letter says whose customer it is.
    let invites = match customer_of {
        Some((owner, app)) => {
            let it = title.unwrap_or("The organization");
            let owner = Some(owner).filter(|owner| !could_be_a_link(owner));
            let app = Some(app).filter(|app| !could_be_a_link(app));
            let of = match (owner, app) {
                (Some(owner), Some(app)) => format!("of {owner}'s app {app}"),
                (Some(owner), None) => format!("of an app of {owner}"),
                (None, Some(app)) => format!("of the app {app} of another organization"),
                (None, None) => "of another organization's app".to_owned(),
            };
            format!("{invites} {it} is a customer {of}.")
        }
        None => invites,
    };
    let title = title.unwrap_or("an organization");
    let until_when = day_and_time(until);
    // Where the sign-in is, which no title can be: it stands last in the letter and beside the title in the
    // subject, and a long title is cut there so that it is still read.
    let at = call.issuer.split_once("://");
    let at = at.map_or(&*call.issuer, |(_, host)| host);
    Mail {
        to: to.to_owned(),
        subject: format!("Join {} at {at}", cut_title(title, IN_A_SUBJECT)),
        text: format!(
            "{invites}\n\nThe link below works once, until {until_when}. Whoever has it can join in your place, so do not pass it on.\n\nIf you do not know what this is about, you need not do anything.\n\nThis is the sign-in at {at}."
        ),
        code: None,
        link: Some((format!("Join {title}"), address)),
        good_until: Some(until),
        look: None,
    }
}

/// `left` is whoever belonged here with this address before, or with one of the same mailbox.
fn made(one: Invitation, link: Link, before: bool, left: Option<HadMailbox>) -> InvitationMade {
    let is_by_hand = one.sending == Sending::ByHand;
    let note = match (is_by_hand, before) {
        (true, _) if link.kept_back => Note::new(
            "link_not_handed",
            "The invitation is made, and nobody has its link. An agent is not handed what lets somebody in: with it, it could join in their place.",
            "Send it again with \"hand_me_the_link\": true, which waits until a person allows it, and pass the link on then. With a mail server the link goes out by itself.",
        ),
        (true, false) => Note::new(
            "link_shown_once",
            "The link is in this answer and is never shown again. No letter was sent.",
            "Pass it on to the person it is for, and to nobody else: whoever has it can join with it.",
        ),
        (true, true) => Note::new(
            "link_not_shown",
            "The same request made this invitation before, and its link was shown then.",
            "If it is lost, make a new one with \"send-again\".",
        ),
        (false, _) => Note::new(
            "link_is_sent",
            "The link goes to the address in a letter.",
            "Read the invitation again to see in \"letter\" whether the mail server took it.",
        ),
    };
    let begins_again = left.map(|left| {
        let with = if left.address.eq_ignore_ascii_case(&one.address) {
            "with this address".to_owned()
        } else {
            format!("with {}, whose mail comes to the same mailbox,", quoted(&left.address))
        };
        Note::new(
            "begins_again",
            format!("{} belonged here {with} and has left. If they sign in as they did then, that place begins again, with nothing but what this invitation gives.", quoted(&left.who.name)),
            if is_by_hand {
                "If it is the same person, tell them to sign in as they did then. Otherwise close the old account in each app that knows people by their address before they join: it may give it to them. Other apps take them for somebody new, and whoever runs Hallkeep has to say again whose the address is."
            } else {
                "If it is the same person, tell them to sign in as they did then. Otherwise close the old account in each app that knows people by their address before they join: it may give it to them. Other apps take them for somebody new."
            },
        )
    });
    InvitationMade {
        invitation: one.into(),
        link: link.shown.filter(|_| is_by_hand && !before),
        notes: [note].into_iter().chain(begins_again).collect(),
    }
}

/// Asked before anything is made, so that a link which was made is always shown.
async fn who_left<S: Storage>(
    call: &Call<S>,
    address: &str,
) -> Result<Option<HadMailbox>, Problem> {
    let left = call.storage.who_left(&call.by, address).await;
    left.map_err(failed)
}

async fn invite<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let address = body.need("address", "\"robin@example.com\"", rules::mail_address);
    let name = body.may("name", rules::title);
    let role = body.may("role", invited_role).unwrap_or(Role::Member);
    let groups = body.may("groups", |value| {
        let fewer = "Name fewer, and add them to the rest when they have joined.";
        each(value, GROUPS, fewer, |one| {
            a_reference(one, GroupId::from_uuid)
        })
    });
    let app = body.may("app", |value| a_reference(value, AppId::from_uuid));
    let delivery = Delivery::of(&mut body);
    let address = body.done(address)?;
    let left = who_left(&call, &address).await?;
    let link = link(&call, &address, delivery).await?;
    let new = NewInvitation {
        address,
        name,
        role,
        groups: groups.unwrap_or_default(),
        link: link.new.clone(),
    };
    let once = call.once.as_ref();
    let done = match &app {
        Some(app) => {
            let invited = call
                .storage
                .invite_with_app(&call.by, &new, app, once, call.now);
            invited.await
        }
        None => call.storage.invite(&call.by, &new, once, call.now).await,
    };
    // What this names beside the address can be missing: a group, or the app.
    let done = done.map_err(|error| {
        let problem = failed(error);
        let field = if problem.code == Code::AppNotFound {
            "app"
        } else {
            "groups"
        };
        problem.at(field)
    })?;
    let before = matches!(done, Made::Before(_));
    let shown = made(done.into_inner(), link, before, left);
    Ok(Answer::made(&shown, before))
}

async fn invite_again<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let id = invitation(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let delivery = Delivery::of(&mut body);
    body.done(Some(()))?;
    let was = call.storage.invitation(&call.by, id, call.now).await;
    let was = was.map_err(failed)?;
    let left = who_left(&call, &was.address).await?;
    let link = link(&call, &was.address, delivery).await?;
    let again = call.storage.invite_again(&call.by, id, &link.new, call.now);
    let again = again.await.map_err(failed)?;
    Ok(Answer::of(&made(again, link, false, left)))
}

async fn end<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = invitation(&call)?;
    let ended = call.storage.end_invitation(&call.by, id, call.now).await;
    Ok(Answer::of(&InvitationShown::from(ended.map_err(failed)?)))
}

async fn change_person<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let mut body: Fields = std::mem::take(&mut call.body);
    let change = MemberChange {
        name: body.may("name", rules::title),
        address: body.may("address", rules::mail_address),
        given_name: body
            .may_end("given_name", rules::name_part)
            .map(Option::flatten),
        family_name: body
            .may_end("family_name", rules::name_part)
            .map(Option::flatten),
    };
    body.done(Some(()))?;
    let person = call
        .storage
        .change_person(&call.by, id, call.version, &change);
    let person = person.await.map_err(failed)?;
    // Said of every address: whether it is known to be theirs is not the organization's to learn here.
    let fix = if call.post.has_server() {
        "They are asked when they next open an app that uses it, or on the page of their apps."
    } else {
        "They are asked when they next open an app that uses it, or on the page of their apps. This Hallkeep sends no mail, so they can say yes only to an address that is shown to be theirs already. Whoever runs Hallkeep can say that it is with \"hallkeep vouch\", if they belong to no other organization. Anybody else has to accept an invitation to it first."
    };
    let shown = change.address.map(|address| {
        Note::new(
            "address_to_be_shown",
            format!("Apps are told {} once they have said here that it is theirs, and see no address of them until then.", named(&address)),
            fix,
        )
    });
    let version = person.version;
    let changed = PersonChanged {
        person: person.into(),
        notes: shown.into_iter().collect(),
    };
    Ok(Answer::of(&changed).at_version(version))
}

/// What is left to an organization that somebody made by signing up and that has no letter left.
const PASS_IT_ON: &str = "Try again later, pass the link on yourself with \"hand_me_the_link\": true, or name a mail server of your own with a login, which has no such limit.";

fn in_minutes(seconds: u64) -> String {
    match seconds.div_ceil(60) {
        1 => "a minute".to_owned(),
        more => format!("{more} minutes"),
    }
}

impl From<InvitationFailure> for Problem {
    fn from(why: InvitationFailure) -> Self {
        match why {
            InvitationFailure::MemberAlready(id) => Fault::new(
                "address",
                Code::AlreadyMember,
                "Somebody who belongs to the organization has this address. Nobody was invited.",
                format!(
                    "Look at \"GET /api/v1/organizations/{{organization}}/people/{id}\". To give them more, give them a role, a group or access."
                ),
            )
            .as_problem(),
            InvitationFailure::InvitedAlready(id) => Fault::new(
                "address",
                Code::AlreadyInvited,
                "There is an open invitation to this address. No other was made.",
                format!(
                    "To get a new link, use \"POST /api/v1/organizations/{{organization}}/invitations/{id}/send-again\". To invite them as something else, end that one first."
                ),
            )
            .as_problem(),
            InvitationFailure::NotCustomersApp => Fault::new(
                "app",
                Code::NotTheCustomersApp,
                "An invitation can give only the app that this organization was made for, while it is open to it. Nobody was invited.",
                "Leave \"app\" out, and give them what they are to have when they have joined: by a group, or with \"POST /api/v1/organizations/{organization}/access\".",
            )
            .as_problem(),
            InvitationFailure::AcceptedAlready => Self::new(
                Code::InvitationAccepted,
                "They have joined with it, so there is nothing left to end or to send. Nothing was changed.",
                "To take them out of the organization, use \"DELETE /api/v1/organizations/{organization}/people/{person}\" with their id from the list of people.",
            ),
            InvitationFailure::TooManyOpen => Self::new(
                Code::TooManyInvitations,
                format!("The organization has {OPEN_INVITATIONS} open invitations, which is the most there can be. Nobody was invited."),
                "End those that nobody waits for. \"GET /api/v1/organizations/{organization}/invitations?state=open\" lists them.",
            ),
            InvitationFailure::TooManyLetters(most) => Self {
                retry_after: Some(60 * 60),
                ..Self::new(
                    Code::TooManyLetters,
                    format!("The organization has had {most} letters sent within a day, which is the most there can be. Nobody was invited."),
                    "Go on tomorrow, pass the link on yourself with \"hand_me_the_link\": true, or name a mail server of your own with a login, which has no such limit. Whoever runs Hallkeep can allow more with HALLKEEP_MAIL_LETTERS_A_DAY.",
                )
            },
            InvitationFailure::TooManyLettersToOneForApps => Self {
                retry_after: Some(60 * 60),
                ..Self::new(
                    Code::TooManyLetters,
                    format!("This address was written to {LETTERS_TO_ONE_IN_A_DAY} times within a day about customers of this app. Nothing was changed."),
                    "Go on tomorrow, and ask them to look where unwanted mail goes meanwhile.",
                )
            },
            InvitationFailure::TooManyLettersOfOwn(most) => Self {
                retry_after: Some(60 * 60),
                ..Self::new(
                    Code::TooManyLetters,
                    format!("The organization has had {most} letters sent within a day, which is the most for one that somebody made by signing up. Nobody was invited."),
                    PASS_IT_ON,
                )
            },
            InvitationFailure::TooManyLettersOfAll(wait) => {
                let wait = wait.whole_seconds().max(0).unsigned_abs() + 1;
                Self {
                    retry_after: Some(wait),
                    ..Self::new(
                        Code::TooManyLetters,
                        format!("Many who signed up to the same app are inviting people just now, and together they have only so many letters a day. Nothing is wrong with this organization. Nobody was invited. There is room for another letter in {}.", in_minutes(wait)),
                        PASS_IT_ON,
                    )
                }
            }
            InvitationFailure::TooManyLettersToOne => Self {
                retry_after: Some(60 * 60),
                ..Self::new(
                    Code::TooManyLetters,
                    format!("This address was sent {LETTERS_TO_ONE_IN_A_DAY} letters within a day. No other was sent."),
                    "Ask them to look where unwanted mail goes. To pass the link on yourself, use \"hand_me_the_link\": true.",
                )
            },
        }
    }
}
