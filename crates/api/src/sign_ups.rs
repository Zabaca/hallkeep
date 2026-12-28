//! Letting people sign up to an app whom nobody invited, and stopping that (ticket 41).

use axum::http::Method;
use hallkeep_core::{
    AppId, INVITATION_LASTS, Letter, MailRoute, NewCustomer, NewLink, OrganizationId, Permission,
    Ref, SignUpSet, Thing, Whose, customers_of,
};
use hallkeep_keys::{RandomToken, TokenKind, letter};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::caller::failed;
use crate::description::Shape;
use crate::invitations::write;
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route};
use crate::shown::{Note, Short};
use crate::{Storage, rules};

const PATH: &str = "/apps/{app}/sign-up";

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            PATH,
            "get_sign_up",
            "Shows whether people can sign up to an app by themselves, and where they belong then.",
            Permission::Read,
            Shape::of::<SignUp>(),
            show,
        ),
        Route::inside(
            Method::POST,
            PATH,
            "let_people_sign_up",
            "Lets anybody sign up to an app by themselves, once they have shown an email address by a code.",
            Permission::ManageApps,
            Shape::of::<SignUp>(),
            turn_on,
        )
        .more("The first time it makes an organization for them, called \"Customers of\" and the app's title, whose owner is invited by a letter. Everybody who signs up is a plain member there and can open the app. That includes people whose membership in this organization was ended: they come as somebody new. The page to sign in to the app then has a link to sign up. This organization sees who uses the app, and the other one looks after its own people. An agent always waits for a person's word on this, whatever else it may do without one. It needs the mail server of whoever runs Hallkeep.")
        .takes::<SignUpToOpen>(),
        Route::inside(
            Method::DELETE,
            PATH,
            "stop_sign_up",
            "Lets nobody new sign up to an app.",
            Permission::ManageApps,
            Shape::of::<SignUp>(),
            turn_off,
        )
        .more("Whoever has signed up stays, and so does the organization that was made for them: turned on again, people go there as before. To close the app to all of them, use \"close_app\"."),
    ]
}

#[derive(ToSchema)]
#[schema(example = json!({ "owner": "robin@example.com" }))]
#[allow(dead_code, reason = "it describes what `turn_on` reads")]
pub struct SignUpToOpen {
    /// Who is to own the organization of those who sign up. They get a letter with an invitation. It is needed
    /// the first time, and later it changes nothing.
    #[schema(nullable = false)]
    owner: Option<String>,
}

/// Whether people can sign up to an app by themselves.
#[derive(Serialize, ToSchema)]
pub struct SignUp {
    app: Short,
    #[schema(example = true)]
    open: bool,
    /// Since when they can. Null while they cannot.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = "2026-08-23T09:30:00Z")]
    since: Option<OffsetDateTime>,
    /// Where whoever signs up belongs. Null until it was turned on for the first time.
    #[schema(required = true)]
    organization: Option<Short>,
    notes: Vec<Note>,
}

impl SignUp {
    fn of(set: SignUpSet) -> Self {
        Self {
            app: Short::of(set.app, AppId::as_uuid),
            open: set.on_since.is_some(),
            since: set.on_since,
            organization: set
                .into
                .map(|into| Short::of(into, OrganizationId::as_uuid)),
            notes: Vec::new(),
        }
    }
}

fn app<S>(call: &Call<S>) -> Result<Ref<AppId>, Problem> {
    call.reference("app", AppId::from_uuid, Thing::App)
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let set = call.storage.sign_up_set(&call.by, &app(&call)?).await;
    Ok(Answer::of(&SignUp::of(set.map_err(failed)?)))
}

fn needs_owner() -> Problem {
    Fault::new(
        "owner",
        Code::FieldMissing,
        "The first time, somebody has to own the organization of those who sign up. Nothing was changed.",
        "Add \"owner\" with the email address of who that is. It can be your own.",
    )
    .as_problem()
}

async fn turn_on<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let app = app(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let owner = body.may("owner", rules::mail_address);
    body.done(Some(()))?;
    if !call.post.has_server() {
        return Err(Problem::new(
            Code::NoMailServer,
            "Whoever runs Hallkeep has named no mail server, so nobody who signs up could show that their address is theirs. Nothing was changed. An organization's own mail server is never used for this, since an admin could read the codes there.",
            "Ask whoever runs Hallkeep to name a mail server with HALLKEEP_MAIL_HOST.",
        ));
    }
    let was = call.storage.sign_up_set(&call.by, &app).await;
    let was = was.map_err(failed)?;
    let new = match (&was.into, owner) {
        (Some(_), _) => None,
        (None, None) => return Err(needs_owner()),
        (None, Some(owner)) => Some(for_them(&call, &was, owner).await?),
    };
    let set = call
        .storage
        .let_people_sign_up(&call.by, &app, new.as_ref(), call.now);
    let set = set.await.map_err(failed)?.ok_or_else(needs_owner)?;
    let mut shown = SignUp::of(set);
    if let Some(new) = new {
        shown.notes.push(Note::new(
            "owner_is_invited",
            format!(
                "A letter with an invitation goes to {}, who owns \"{}\" once they accept it.",
                new.owner, new.title
            ),
            "Ask them to look at their email. People can sign up meanwhile.",
        ));
    }
    Ok(Answer::of(&shown))
}

/// The organization to make, with the letter to its owner. That goes out by the installation's mail server: the
/// new one has none, and this one has no business with its invitations.
async fn for_them<S: Storage>(
    call: &Call<S>,
    set: &SignUpSet,
    owner: String,
) -> Result<NewCustomer, Problem> {
    let id = OrganizationId::new();
    let title = customers_of(&set.app.title);
    let token = RandomToken::new(TokenKind::Invitation).map_err(Problem::failed)?;
    let address = format!("{}/invitation/{}", call.issuer, token.expose());
    let who = call.storage.whoami(&call.by).await.map_err(failed)?;
    let until = call.now + INVITATION_LASTS;
    let mail = write(call, &owner, &who.name, &title, address, until);
    let job = letter(&call.ring, Whose::Organization(id), None, &mail);
    let letter = Letter {
        job: job.map_err(Problem::failed)?,
        through: MailRoute::Installation,
    };
    Ok(NewCustomer {
        id,
        app: set.app.id,
        title,
        owner,
        link: NewLink {
            hash: *token.hash().as_bytes(),
            letter: Some(letter),
            handed: false,
        },
    })
}

async fn turn_off<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let set = call
        .storage
        .let_nobody_sign_up(&call.by, &app(&call)?)
        .await;
    Ok(Answer::of(&SignUp::of(set.map_err(failed)?)))
}
