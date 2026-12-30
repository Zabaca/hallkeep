//! What an app's own key does at a customer of it (ticket 42, refusal R58). `core` judges the key, the app and
//! the customer before any of these runs, and the store looks again where something is changed.

use axum::http::Method;
use hallkeep_core::{
    AppInvitation, AppPerson, CustomerSeen, ForCustomer, InvitesToApp, MembershipId, Ref, RoleId,
    Thing,
};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::failed;
use crate::customers::{counted_address, letter_to_owner};
use crate::description::Shape;
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Route, a_reference, page};
use crate::{Storage, rules};

const SEE: &[ForCustomer] = &[ForCustomer::SeeTitle];
const SEE_PEOPLE: &[ForCustomer] = &[ForCustomer::SeeAccess];
const INVITE: &[ForCustomer] = &[ForCustomer::InviteMembers, ForCustomer::ChangeAccess];
const CHANGE: &[ForCustomer] = &[ForCustomer::ChangeAccess];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::at_customer(
            Method::GET,
            "/apps/{app}/customers/{customer}",
            "see_customer",
            "Shows a customer as its app sees it.",
            SEE,
            Shape::of::<CustomerSeenShown>(),
            see,
        )
        .more("For a key of the app alone: one made with \"only these apps\", which names it. A person's session is refused, also the owner's."),
        Route::at_customer(
            Method::GET,
            "/apps/{app}/customers/{customer}/people",
            "list_customer_people",
            "Lists who can open the app at a customer, and the invitations that bring it and wait.",
            SEE_PEOPLE,
            Shape::of::<CustomerPeople>(),
            people,
        )
        .more("For a key of the app alone. Somebody's address is told only when they have shown that it is theirs, and not the one that the organization wrote down for them. Of the invitations, those that somebody of the customer made are not listed, so one of the key's that an admin there sends again is theirs from then on.")
        .lists(&[]),
        Route::at_customer(
            Method::POST,
            "/apps/{app}/customers/{customer}/invitations",
            "invite_to_customer_app",
            "Invites somebody to a customer as a plain member who has the app.",
            INVITE,
            Shape::of::<CustomerInvitation>(),
            invite,
        )
        .more("For a key of the app alone. The invitation is sent by the mail server of whoever runs Hallkeep, so without one this is refused. Whoever belongs there already has the app from then on, and no letter goes to them. Somebody who left, from whom an admin there took the app, who was told no to it or has asked for it without an answer yet, whose invitation was ended there and no admin there has invited again since (for as long as the ended invitation is kept, which is 21 days after its time), or who signed up there and waits for a yes, is not let in by this: an admin there has to. While new people wait there for that yes, nobody new is invited either. The letters count with those of the customers that the app's organization makes in a day.")
        .takes::<CustomerToInvite>(),
        Route::at_customer(
            Method::PUT,
            "/apps/{app}/customers/{customer}/people/{person}",
            "give_customer_access",
            "Gives a member of a customer the app, with this role and no other by their own name.",
            CHANGE,
            Shape::of::<CustomerPerson>(),
            give,
        )
        .more("For a key of the app alone. What they have through a group of the customer stays. It is refused for somebody from whom an admin there took the app, who was told no to it or has asked for it without an answer yet, or who signed up there and waits for a yes: an admin there has to say.")
        .takes::<CustomerAccessToGive>(),
        Route::at_customer(
            Method::DELETE,
            "/apps/{app}/customers/{customer}/people/{person}",
            "take_customer_access",
            "Takes the app from a member of a customer, and ends their sign-ins to it that rest on that.",
            CHANGE,
            Shape::of::<CustomerPerson>(),
            take,
        )
        .more("For a key of the app alone. Somebody who has the app through a group of the customer is not touched: only an admin there changes that. What the key took, it may give back.")
        .answers_nothing(),
    ]
}

/// A customer, as the app's own key sees it.
#[derive(Serialize, ToSchema)]
pub struct CustomerSeenShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "Lakeside Bakery")]
    title: String,
    /// The app's own id for it. Null when none was given.
    #[schema(required = true, example = "shop-7")]
    their_id: Option<String>,
}

/// Somebody who can open the app at a customer.
#[derive(Serialize, ToSchema)]
pub struct CustomerPerson {
    /// The id of their place in the customer.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    membership: Uuid,
    #[schema(example = "Robin Baker")]
    name: String,
    /// The `sub` that the app is told when they sign in. Null until there is one.
    #[schema(required = true, example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    subject: Option<String>,
    /// An address that they have shown to be theirs, by the rule by which a sign-in tells it. Otherwise null.
    #[schema(required = true, example = "robin@example.com")]
    address: Option<String>,
    /// The app's roles that they have there.
    #[schema(example = json!(["editor"]))]
    roles: Vec<String>,
    /// Some of it is given to them by name, which the key can take.
    #[schema(example = true)]
    by_name: bool,
    /// Some of it comes through a group, which only the customer changes.
    #[schema(example = false)]
    by_group: bool,
}

/// An invitation that brings the app and waits, or the answer to one that was asked for.
#[derive(Serialize, ToSchema)]
pub struct CustomerInvitation {
    #[schema(example = "robin@example.com")]
    address: String,
    /// The app's role that it brings. Null for none.
    #[schema(required = true, example = "editor")]
    role: Option<String>,
}

/// Those who have the app at a customer.
#[derive(Serialize, ToSchema)]
pub struct CustomerPeople {
    items: Vec<CustomerPerson>,
    /// Send this as `after`, just as it is, to go on. Null when there is nothing after these.
    #[schema(required = true, example = json!(null))]
    next: Option<String>,
    /// Invitations that bring the app and wait. On the first page only.
    invitations: Vec<CustomerInvitation>,
}

#[derive(ToSchema)]
#[schema(example = json!({ "address": "robin@example.com", "role": "editor" }))]
#[allow(dead_code, reason = "it describes what `invite` reads")]
pub struct CustomerToInvite {
    /// Where the invitation goes.
    #[schema(max_length = 254)]
    address: String,
    /// A role of the app, by its id or short name. Left out for none.
    #[schema(nullable = false)]
    role: Option<String>,
}

#[derive(ToSchema)]
#[schema(example = json!({ "role": "editor" }))]
#[allow(dead_code, reason = "it describes what `give` reads")]
pub struct CustomerAccessToGive {
    /// A role of the app, by its id or short name. Left out for none.
    #[schema(nullable = false)]
    role: Option<String>,
}

impl From<CustomerSeen> for CustomerSeenShown {
    fn from(one: CustomerSeen) -> Self {
        Self {
            id: one.id.as_uuid(),
            title: one.title,
            their_id: one.their_id,
        }
    }
}

impl From<AppPerson> for CustomerPerson {
    fn from(one: AppPerson) -> Self {
        Self {
            membership: one.membership.as_uuid(),
            name: one.name,
            subject: one.subject,
            address: one.address,
            roles: one.roles.into_iter().collect(),
            by_name: one.by_name,
            by_group: one.by_group,
        }
    }
}

impl From<AppInvitation> for CustomerInvitation {
    fn from(one: AppInvitation) -> Self {
        Self {
            address: one.address,
            role: one.role,
        }
    }
}

fn member<S>(call: &Call<S>) -> Result<MembershipId, Problem> {
    call.id("person", MembershipId::from_uuid, Thing::Person)
}

async fn see<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let seen = call.storage.seen_by_app(call.at_customer()?);
    let seen = CustomerSeenShown::from(seen.await.map_err(failed)?);
    Ok(Answer::of(&seen))
}

async fn people<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page(&mut query, MembershipId::from_uuid);
    query.done(Some(()))?;
    let found = call
        .storage
        .people_of_app(call.at_customer()?, page, call.now);
    let found = found.await.map_err(failed)?;
    let last = found.people.items.last().map(|one| one.membership);
    let shown = CustomerPeople {
        next: last
            .filter(|_| found.people.more)
            .map(|id| id.as_uuid().to_string()),
        items: found.people.items.into_iter().map(Into::into).collect(),
        invitations: found.invitations.into_iter().map(Into::into).collect(),
    };
    Ok(Answer::of(&shown))
}

async fn invite<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let address = body.need("address", "\"robin@example.com\"", rules::mail_address);
    let role = body.may("role", |value| a_reference(value, RoleId::from_uuid));
    let address = body.done(address)?;
    // The key is handed no link: with it, it could join as whoever it invites.
    if !call.post.has_server() {
        return Err(Problem::new(
            Code::NoMailServer,
            "Whoever runs Hallkeep has named no mail server, and an app's key is not handed the link of an invitation. Nothing was changed.",
            "Ask whoever runs Hallkeep to name a mail server with HALLKEEP_MAIL_HOST, or have an admin of the customer invite them.",
        ));
    }
    let by = call.at_customer()?;
    let seen = call.storage.seen_by_app(by).await.map_err(failed)?;
    let app = Ref::Id(by.app());
    let app = call.storage.app(&call.by, &app).await.map_err(failed)?;
    let (of, title) = (by.customer(), seen.title);
    let link = letter_to_owner(&call, of, &title, &app.title, &address).await?;
    let address_mark = counted_address(&call.ring, by.owner(), by.app(), &address);
    let new = InvitesToApp {
        address,
        address_mark,
        role,
        link,
    };
    let invited = call.storage.invite_to_app(by, &new, call.now);
    let invited = CustomerInvitation::from(invited.await.map_err(failed)?);
    Ok(Answer::of(&invited))
}

async fn give<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let to = member(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let role = body.may("role", |value| a_reference(value, RoleId::from_uuid));
    body.done(Some(()))?;
    let given = call
        .storage
        .give_app(call.at_customer()?, to, role.as_ref());
    let given = CustomerPerson::from(given.await.map_err(failed)?);
    Ok(Answer::of(&given))
}

async fn take<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let from = member(&call)?;
    let taken = call.storage.take_app(call.at_customer()?, from);
    taken.await.map_err(failed)?;
    Ok(Answer::nothing())
}
