//! An app's organization makes its customers and finds them again (ticket 42). What the app's own key then does
//! at one of them is no part of this.

use axum::http::Method;
use hallkeep_core::{
    Actor, AppId, CountedAddress, Customer, CustomerMaking, INVITATION_LASTS, Letter, Made,
    MailRoute, NewCustomer, NewLink, OrganizationId, Permission, Ref, Thing, Whose,
};
use hallkeep_keys::{KeyRing, Place, RandomToken, TokenKind, letter};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Read, wrong};
use crate::invitations::write;
use crate::problem::{Code, Problem};
use crate::route::{Answer, Call, Parameter, Route, Takes, a_reference, page};
use crate::shown::{List, Note, Short};
use crate::{Storage, rules};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[(
    "customer",
    "The id of the customer, which is an organization made for the app, from the list of its customers.",
)];

const PATH: &str = "/apps/{app}/customers";
const MAKING: &str = "/apps/{app}/customer-making";

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            PATH,
            "list_customers",
            "Lists the customers of an app: the organizations that were made for it and keep it open.",
            Permission::Read,
            Shape::list_of::<CustomerShown>(),
            list,
        )
        .more("Nothing of their people is here. One that closed the app is not listed.")
        .lists(&[Parameter {
            name: "their_id",
            what: "Only the one that the app calls this.",
            example: "shop-7",
            takes: Takes::Text,
        }]),
        Route::inside(
            Method::POST,
            PATH,
            "make_customer",
            "Makes a new organization for an app, opens the app to it and invites who is to own it.",
            Permission::ManageApps,
            Shape::of::<CustomerMade>(),
            make,
        )
        .more("The owner has a link that works once and for seven days, and by joining has the app. They can change everything in that organization, and this one can change nothing there. The link is sent by the mail server of whoever runs Hallkeep. Without one it is in the answer, to be passed on, and only a person is handed it: with it, one could join as the owner. An agent waits for a person's word on this where its organization has its agents wait. A key that names the app waits whatever its organization says, until a person has let the app do it (\"let_app_make_customers\"). As many are written to in a day as the organization can send letters, and one address five times a day about one app, and ten times about all apps of the organization.")
        .takes::<CustomerToMake>()
        .creates(),
        Route::inside(
            Method::PATCH,
            "/apps/{app}/customers/{customer}",
            "change_customer",
            "Writes down the app's own id for a customer of it, or takes it off.",
            Permission::ManageApps,
            Shape::of::<CustomerShown>(),
            change,
        )
        .more("The first one is written at once. To change one that is there, or to take it off, say in \"in_place_of\" which it is now, so that of two who change it at once the second does not take the first's. An id that another customer of the app had is no first one: whoever gives it says in \"had_by\" whose it was, and an agent waits for a person's word. An agent waits for a person's word on that, whatever else it may do without one: the app finds its customer by this id, and with it all that it keeps of them.")
        .takes::<CustomerToChange>(),
        Route::inside(
            Method::GET,
            MAKING,
            "get_customer_making",
            "Shows whether an app's own key makes customers of it without asking anybody.",
            Permission::Read,
            Shape::of::<CustomerMakingShown>(),
            making,
        ),
        Route::inside(
            Method::POST,
            MAKING,
            "let_app_make_customers",
            "Lets an app's own key make customers of it without asking anybody.",
            Permission::ManageApps,
            Shape::of::<CustomerMakingShown>(),
            let_it,
        )
        .more("From then on a key that names this app, with the role admin, makes a new organization and invites whoever it names as its owner, at once. Until then such a key waits for a person, whatever its organization says of its agents. The switch says nothing of any other agent. An id that another customer had still waits. A person says this who signed in just now. An agent always waits for such a person, whatever else it may do without one."),
        Route::inside(
            Method::DELETE,
            MAKING,
            "stop_app_making_customers",
            "Has an app's own key ask a person again before it makes a customer of the app.",
            Permission::ManageApps,
            Shape::of::<CustomerMakingShown>(),
            stop_it,
        )
        .more("Whatever was made stays, and the app's key goes on doing at those customers what it did. What waits for a yes goes on waiting."),
    ]
}

/// Whether an app's own key makes customers of it without asking anybody.
#[derive(Serialize, ToSchema)]
#[schema(as = CustomerMaking)]
pub struct CustomerMakingShown {
    app: Short,
    #[schema(example = true)]
    on: bool,
}

async fn making<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let is = call.storage.customer_making(&call.by, &app(&call)?).await;
    Ok(made_by(is.map_err(failed)?))
}

async fn let_it<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let is = call
        .storage
        .set_customer_making(&call.by, &app(&call)?, true)
        .await;
    Ok(made_by(is.map_err(failed)?))
}

async fn stop_it<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let is = call
        .storage
        .set_customer_making(&call.by, &app(&call)?, false)
        .await;
    Ok(made_by(is.map_err(failed)?))
}

fn made_by(is: CustomerMaking) -> Answer {
    Answer::of(&CustomerMakingShown {
        app: Short::of(is.app, AppId::as_uuid),
        on: is.on,
    })
}

/// A customer of an app.
#[derive(Serialize, ToSchema)]
#[schema(as = Customer)]
pub struct CustomerShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    #[schema(example = "customer-6a1d2b3c4d5e")]
    name: String,
    #[schema(example = "Lakeside Bakery")]
    title: String,
    /// The app's own id for it. Null when none was given.
    #[schema(required = true, example = "shop-7")]
    their_id: Option<String>,
    /// Since when the app is open to it.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    since: OffsetDateTime,
}

impl From<Customer> for CustomerShown {
    fn from(one: Customer) -> Self {
        Self {
            id: one.organization.id.as_uuid(),
            name: one.organization.name,
            title: one.organization.title,
            their_id: one.their_id,
            since: one.since,
        }
    }
}

/// A customer that was just made.
#[derive(Serialize, ToSchema)]
pub struct CustomerMade {
    #[serde(flatten)]
    customer: CustomerShown,
    /// The owner's link to pass on. Only in the answer that made it, and only when no letter brings it.
    #[schema(
        required = true,
        example = "https://login.example.com/invitation/hk_invite_..."
    )]
    link: Option<String>,
    notes: Vec<Note>,
}

#[derive(ToSchema)]
#[schema(example = json!({ "title": "Lakeside Bakery", "owner": "robin@example.com", "their_id": "shop-7" }))]
#[allow(dead_code, reason = "it describes what `make` reads")]
pub struct CustomerToMake {
    /// What the organization is called.
    #[schema(max_length = 200)]
    title: String,
    /// The email address of who is to own it.
    #[schema(max_length = 254)]
    owner: String,
    /// What the app calls it, such as the id it has there. One for each customer of the app.
    #[schema(max_length = 200, nullable = false)]
    their_id: Option<String>,
    /// The customer that had that id before, when the app gave it to another. A person says which, or nothing is
    /// made, and the refusal says which it is.
    #[schema(nullable = false)]
    had_by: Option<Uuid>,
}

#[derive(ToSchema)]
#[schema(example = json!({ "their_id": "shop-7" }))]
#[allow(dead_code, reason = "it describes what `change` reads")]
pub struct CustomerToChange {
    /// What the app calls it from now on. Null takes it off.
    #[schema(required = true, max_length = 200)]
    their_id: Option<String>,
    /// What the app calls it until now. Left out, or null, when it has none.
    #[schema(max_length = 200)]
    in_place_of: Option<String>,
    /// The customer that had the new one before, when the app gave it to another. A person says which, or nothing
    /// is changed, and the refusal says which it is.
    #[schema(nullable = false)]
    had_by: Option<Uuid>,
}

fn app<S>(call: &Call<S>) -> Result<Ref<AppId>, Problem> {
    call.reference("app", AppId::from_uuid, Thing::App)
}

/// The id of a customer, as a refusal says it.
fn a_customer(value: &Value) -> Read<OrganizationId> {
    match a_reference(value, OrganizationId::from_uuid)? {
        Ref::Id(id) => Ok(id),
        Ref::Name(_) => wrong(
            "This is not an id.",
            "Give the id of the customer, as the refusal says it.",
        ),
    }
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut query = std::mem::take(&mut call.query);
    let page = page(&mut query, OrganizationId::from_uuid);
    let their_id = query.may("their_id", rules::outside_id);
    query.done(Some(()))?;
    let app = app(&call)?;
    let found = call
        .storage
        .customers(&call.by, &app, their_id.as_deref(), page);
    let found = found.await.map_err(failed)?;
    let found = List::of(
        found,
        |one| one.organization.id.as_uuid(),
        CustomerShown::from,
    );
    Ok(Answer::of(&found))
}

/// An address as letters to it about the customers of apps are counted: marks that only this server can make, so
/// that whoever reads the database cannot try addresses against them.
pub(crate) fn counted_address(
    ring: &KeyRing,
    organization: OrganizationId,
    app: AppId,
    address: &str,
) -> CountedAddress {
    // The same address however it is typed, as the database takes it elsewhere.
    let address = address.to_ascii_lowercase();
    let mark = |place| ring.mark(&place, address.as_bytes());
    CountedAddress {
        of_app: mark(Place::letters_to(organization, app)),
        over_all: mark(Place::letters_over_apps(organization)),
    }
}

/// A letter with the link by which somebody owns an organization that is being made. It goes by the
/// installation's mail server: the new one has none, and the one that makes it has no business with its
/// invitations.
pub(crate) async fn letter_to_owner<S: Storage>(
    call: &Call<S>,
    of: OrganizationId,
    title: &str,
    app_title: &str,
    owner: &str,
) -> Result<NewLink, Problem> {
    let token = RandomToken::new(TokenKind::Invitation).map_err(Problem::failed)?;
    let address = format!("{}/invitation/{}", call.issuer, token.expose());
    let who = call.storage.whoami(&call.by).await.map_err(failed)?;
    let until = call.now + INVITATION_LASTS;
    let customer_of = Some((who.organization.title.as_str(), app_title));
    let mail = write(call, owner, &who.name, title, customer_of, address, until);
    let job = letter(&call.ring, Whose::Organization(of), None, &mail);
    let letter = Letter {
        job: job.map_err(Problem::failed)?,
        through: MailRoute::Installation,
    };
    Ok(NewLink {
        hash: *token.hash().as_bytes(),
        letter: Some(letter),
        handed: false,
    })
}

async fn make<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let app = app(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let title = body.need("title", "\"Lakeside Bakery\"", rules::title);
    let owner = body.need("owner", "\"robin@example.com\"", rules::mail_address);
    let their_id = body.may("their_id", rules::outside_id);
    let had_by = body.may("had_by", a_customer);
    let (title, owner) = body.done(title.zip(owner))?;
    let app = call.storage.app(&call.by, &app).await.map_err(failed)?;
    let (app, app_title) = (app.id, app.title);

    let id = OrganizationId::from_uuid(call.new_id.or(OrganizationId::new().as_uuid()));
    let (link, shown) = if call.post.has_server() {
        let link = letter_to_owner(&call, id, &title, &app_title, &owner).await?;
        (link, None)
    } else if matches!(call.by.actor(), Actor::Agent(_)) {
        return Err(Problem::new(
            Code::NoMailServer,
            "Whoever runs Hallkeep has named no mail server, so the owner's link would have to be handed to whoever asks, and an agent with it could be the owner. Nothing was changed.",
            "Have a person make the customer, or ask whoever runs Hallkeep to name a mail server with HALLKEEP_MAIL_HOST.",
        ));
    } else {
        let address = |token: &str| format!("{}/invitation/{token}", call.issuer);
        let made = call
            .secrets
            .door(&call.by, TokenKind::Invitation, false, address)?;
        let link = NewLink {
            hash: made.hash,
            letter: None,
            handed: false,
        };
        (link, made.shown)
    };
    let counted = counted_address(&call.ring, call.by.organization(), app, &owner);
    let new = NewCustomer {
        id,
        app,
        title,
        owner,
        owner_counted: Some(counted),
        link,
        their_id,
        had_by,
    };
    let done = call
        .storage
        .make_customer(&call.by, &new, call.once.as_ref(), call.now);
    let done = done.await.map_err(failed)?;
    let before = matches!(done, Made::Before(_));
    let by_id = Ref::Id(app);
    let customer = call.storage.customer(&call.by, &by_id, done.into_inner());
    let customer = CustomerShown::from(customer.await.map_err(failed)?);
    let (link, note) = match (shown, before) {
        (_, true) => (
            None,
            Note::new(
                "made_before",
                "The same request made this customer before.",
                "If the owner's link is lost, somebody who runs Hallkeep can help them.",
            ),
        ),
        (Some(link), false) => (
            Some(link),
            Note::new(
                "link_shown_once",
                "The owner's link is in this answer and is never shown again. No letter was sent.",
                "Pass it on to who is to own the organization, and to nobody else: whoever has it can join as the owner.",
            ),
        ),
        (None, false) => (
            None,
            Note::new(
                "owner_is_invited",
                format!(
                    "A letter with an invitation goes to {}, who owns the organization once they accept it.",
                    new.owner
                ),
                "Ask them to look at their email.",
            ),
        ),
    };
    let made = CustomerMade {
        customer,
        link,
        notes: vec![note],
    };
    Ok(Answer::made(&made, before))
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let app = app(&call)?;
    let id = call.id("customer", OrganizationId::from_uuid, Thing::Customer)?;
    let mut body = std::mem::take(&mut call.body);
    body.has_to_be_there("their_id", "\"shop-7\", or null");
    let their_id = body.may_end("their_id", rules::outside_id);
    let in_place_of = body.may_end("in_place_of", rules::outside_id).flatten();
    let had_by = body.may("had_by", a_customer);
    let their_id = body.done(their_id)?;
    let done = call.storage.set_their_id(
        &call.by,
        &app,
        id,
        their_id.as_deref(),
        in_place_of.as_deref(),
        had_by,
    );
    Ok(Answer::of(&CustomerShown::from(
        done.await.map_err(failed)?,
    )))
}
