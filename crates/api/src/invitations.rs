//! Inviting people, and changing and ending memberships (ticket 13).

use axum::http::Method;
use hallkeep_core::{
    Actor, GroupId, INVITATION_LASTS, Invitation, InvitationFailure, InvitationFilter,
    InvitationId, InvitationKind, InvitationState, LETTERS_TO_ONE_IN_A_DAY, Letter, Made, Mail,
    MailRoute, MemberChange, MembershipId, Named, NewInvitation, NewLink, NotSentWhy,
    OPEN_INVITATIONS, Permission, Role, Sending, Thing, Through, Whose, day_and_time,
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
use crate::organization::PersonLowered;
use crate::people::Person;
use crate::plans::words::{named, quoted};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Parameter, Route, Takes, a_reference, page};
use crate::shown::{ActorShown, List, Note, RoleShown, Short};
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
            Shape::list_of::<InvitationShown>(),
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
        .more("The link is sent to the address when there is a mail server, and otherwise it is in this answer, to be passed on. Whoever has it can join with it, so pass it on only to the person it is for. An agent is not handed it unless a person allows that. Nobody invites as a role above their own. The link stops working when whoever made it may no longer give what it gives. Whether the address belongs to somebody in another organization is never said. An organization can have 500 open invitations. It can send 200 letters in a day, or as many as whoever runs Hallkeep sets, and 5 of those to one address. Links that are passed on by hand, and letters through a mail server of the organization's own that it has a login for, have no limit but the first.")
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
            Method::DELETE,
            "/people/{person}",
            "end_membership",
            "Ends a person's place in the organization.",
            Permission::ManagePeople,
            Shape::of::<PersonLowered>(),
            end_membership,
        )
        .more("They are signed out of its apps, lose their roles, groups and access, and the keys that they made stop working. The answer lists those keys. The last owner cannot leave. To have them back, invite them again: they begin with nothing but what that invitation gives."),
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
    /// Who invited, as they are called now.
    made_by: ActorShown,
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
#[schema(example = json!({ "name": "Robin Vega" }))]
#[allow(dead_code, reason = "it describes what `change_person` reads")]
pub struct PersonToChange {
    /// It is what apps are told when somebody comes to them through this organization.
    #[schema(max_length = 200, nullable = false)]
    name: Option<String>,
    /// Apps are told it once the person has shown that it is theirs. Until then they are told the first
    /// address that the person has shown, or none.
    #[schema(max_length = 254, nullable = false)]
    address: Option<String>,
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
        let why = |why| {
            match why {
            NotSentWhy::Said(said) => said,
            NotSentWhy::Installation => "Something is wrong with the mail server of whoever runs Hallkeep. Tell them. Until it works, send the invitation again with \"hand_me_the_link\": true, and pass the link on.".to_owned(),
            NotSentWhy::InstallationUnsure => "The mail server of whoever runs Hallkeep was given this letter and did not say whether it took it, so it may have arrived. Ask the person before you send it again, and tell whoever runs Hallkeep.".to_owned(),
            NotSentWhy::InstallationRefused => "The mail server of whoever runs Hallkeep did not take this letter. Check the address. If it is right, tell them, or send the invitation again with \"hand_me_the_link\": true, and pass the link on.".to_owned(),
        }
        };
        let (letter, sent_at, why) = match one.sending {
            Sending::ByHand => (None, None, None),
            Sending::Waiting { why: said } => (Some(LetterState::Waiting), None, said.map(why)),
            Sending::Sent(at) => (Some(LetterState::Sent), Some(at), None),
            Sending::NotSent { why: said } => (Some(LetterState::NotSent), None, said.map(why)),
        };
        let suspended = "Whoever invited may not give this any more, so the link does not work. Send the invitation again, which makes it yours, or end it.";
        let is_suspended = one.state == InvitationState::Suspended;
        let groups = one.groups.into_iter();
        Self {
            id: one.id.as_uuid(),
            address: one.address,
            name: one.name,
            role: one.role.into(),
            groups: groups
                .map(|group| Short::of(group, GroupId::as_uuid))
                .collect(),
            state,
            why: is_suspended.then(|| suspended.to_owned()),
            over_at,
            letter: letter.map(|state| LetterShown {
                state,
                sent_at,
                why,
            }),
            made_by: one.made_by.into(),
            created_at: one.created_at,
            expires_at: one.expires_at,
        }
    }
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page(&mut query, InvitationId::from_uuid);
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
    let address = query.may("address", |value| {
        let address = text(value)?;
        if address.contains('\0') {
            return wrong(
                "This is not an address.",
                "Give one such as robin@example.com.",
            );
        }
        Ok(address.to_owned())
    });
    query.done(Some(()))?;
    let filter = InvitationFilter { state, address };
    let found = call.storage.invitations(&call.by, &filter, page, call.now);
    let found = found.await.map_err(failed)?;
    let shown = List::of(found, |one| one.id.as_uuid(), InvitationShown::from);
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
    let mail = write(call, to, &who, address, until);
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

/// Whether a mail program could make a link of something in it, which it does with whatever looks like an
/// address: `https://...`, `robin@example.com` and also `example.com` alone. A telephone makes one of a
/// number that it could call.
fn could_be_a_link(text: &str) -> bool {
    // Some programs take the others for a dot.
    let mut parts = text.split(['.', '\u{2024}', '\u{3002}', '\u{ff0e}', '\u{ff61}']);
    let mut before = parts.next().unwrap_or_default();
    let has_name = parts.any(|part| {
        let joined = before.ends_with(|last: char| !last.is_whitespace());
        before = part;
        joined
            && part
                .chars()
                .take(2)
                .filter(|one| one.is_alphabetic())
                .count()
                == 2
    });
    let numbers = text.split(|one: char| !one.is_numeric() && !" -().+/".contains(one));
    let mut long = numbers.map(|part| part.chars().filter(|one| one.is_numeric()).count());
    let has_number = long.any(|digits| digits >= 7);
    has_name || has_number || text.contains("://") || text.contains('@')
}

fn write<S>(
    call: &Call<S>,
    to: &str,
    who: &hallkeep_core::Whoami,
    address: String,
    until: OffsetDateTime,
) -> Mail {
    // What they are called was chosen by whoever invites, and the letter comes from Hallkeep.
    let title = Some(who.organization.title.as_str()).filter(|title| !could_be_a_link(title));
    let name = Some(who.name.as_str()).filter(|name| !could_be_a_link(name));
    let invites = match (call.by.through(), name, title) {
        (Through::Session { .. }, Some(name), title) => {
            let title = title.unwrap_or("an organization");
            format!("{name} invites you to join {title}.")
        }
        // The name of a program says nothing to whoever gets this.
        (_, _, Some(title)) => format!("{title} invites you to join."),
        _ => "You are invited to join an organization.".to_owned(),
    };
    let title = title.unwrap_or("an organization");
    let until_when = day_and_time(until);
    Mail {
        to: to.to_owned(),
        subject: format!("Join {title}"),
        text: format!(
            "{invites}\n\nThe link below works once, until {until_when}. Whoever has it can join in your place, so do not pass it on.\n\nIf you do not know what this is about, you need not do anything."
        ),
        code: None,
        link: Some((format!("Join {title}"), address)),
        good_until: Some(until),
    }
}

/// `left` is whoever belonged here with this address before.
fn made(
    one: Invitation,
    link: Link,
    before: bool,
    left: Option<Named<MembershipId>>,
) -> InvitationMade {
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
        Note::new(
            "begins_again",
            format!("{} belonged here with this address and has left. If they sign in as they did then, that place begins again, with nothing but what this invitation gives.", quoted(&left.name)),
            "Tell them to sign in with the passkey that they had. If they make a new one, your apps take them for somebody new, and whoever runs Hallkeep has to say again whose the address is.",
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
) -> Result<Option<Named<MembershipId>>, Problem> {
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
    let done = call.storage.invite(&call.by, &new, once, call.now).await;
    // Nothing else that this names can be missing.
    let done = done.map_err(|error| failed(error).at("groups"))?;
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
    };
    body.done(Some(()))?;
    let person = call
        .storage
        .change_person(&call.by, id, call.version, &change);
    let person = person.await.map_err(failed)?;
    // Said of every address: whether it is known to be theirs is not the organization's to learn here.
    let shown = change.address.map(|address| {
        Note::new(
            "address_to_be_shown",
            format!("Apps are told {} once they have shown that it is theirs, and see no address of them until then.", named(&address)),
            "Whoever runs Hallkeep can say that it is with \"hallkeep vouch\", if they belong to no other organization. Anybody else has to accept an invitation to it first.",
        )
    });
    let version = person.version;
    let changed = PersonChanged {
        person: person.into(),
        notes: shown.into_iter().collect(),
    };
    Ok(Answer::of(&changed).at_version(version))
}

async fn end_membership<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("person", MembershipId::from_uuid, Thing::Person)?;
    let ended = call.storage.end_membership(&call.by, id, call.now).await;
    let (person, keys) = ended.map_err(failed)?;
    Ok(Answer::of(&PersonLowered::of(person, keys)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_mail_program_makes_a_link_of_is_known() {
        for link in [
            "https://evil.example.com",
            "ftp://x",
            "Pay at evil.example",
            "evil.example/pay",
            "Northwind (evil.example)",
            "www.evil",
            "robin@localhost",
            "Call 1 800 555 0100",
            "evil\u{3002}example",
        ] {
            assert!(could_be_a_link(link), "{link}");
        }
        for name in [
            "Northwind Dental",
            "Dr. Vega & Co.",
            "J.R. Vega",
            "No. 5",
            "Open 9.30 to 17.00",
            "\u{6771}\u{4eac}",
            "...",
            "",
        ] {
            assert!(!could_be_a_link(name), "{name}");
        }
    }
}
