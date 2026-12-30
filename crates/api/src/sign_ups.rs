//! Letting people sign up to an app whom nobody invited, and stopping that (ticket 41).

use axum::http::Method;
use hallkeep_core::{
    AppId, MOST_SIGN_UP_DOMAINS, NewCustomer, OrganizationId, Permission, Ref, RoleId,
    SignUpFailure, SignUpRulesChange, SignUpSet, Thing, customers_of,
};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::caller::failed;
use crate::customers::letter_to_owner;
use crate::description::Shape;
use crate::fields::{each, flag};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route};
use crate::settings::every_role;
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
        )
        .tells_version(),
        Route::inside(
            Method::POST,
            PATH,
            "let_people_sign_up",
            "Lets anybody sign up to an app by themselves, once they have shown an email address by a code.",
            Permission::ManageApps,
            Shape::of::<SignUp>(),
            turn_on,
        )
        .more("The first time it makes an organization for them, called \"Customers of\" and the app's title, whose owner is invited by a letter. Everybody who signs up is a plain member there and can open the app. That includes people whose membership in this organization was ended: they come as somebody new. The page to sign in to the app then has a link to sign up. This organization sees who uses the app, and the other one looks after its own people. An agent always waits for a person's word on this, whatever else it may do without one. It needs the mail server of whoever runs Hallkeep. With \"domains\" only addresses there can sign up: the page says that some can and not which, and whoever is known here shows the address by a code again. With \"waits\" they belong there and cannot open the app until somebody in that organization gives them access, who gets a letter and finds them among those who asked for it. Whoever is invited there comes in by both. With \"own\" there is no such organization: whoever signs up says what theirs is called, and is its owner. It is a customer of the app like one that \"make_customer\" makes, and this organization sees what it is called and who there uses the app. That needs \"keeps_apart\", which is somebody's word on the app and nothing that is looked up: say it only once you know that the app keeps what it has by \"organization\". Whoever is new can give themselves every role that the app has, which are in \"roles\": none of them may open anything of another customer, or of this organization. Whoever the app's key invited to a customer, or was invited to own one, is offered that one first. Whoever a colleague invited is not, and opens the link in that letter. While it is on, the same changes both: an agent waits for a person's word when more people get in by it than before, and not when fewer do.")
        .takes::<SignUpToOpen>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::DELETE,
            PATH,
            "stop_sign_up",
            "Lets nobody new sign up to an app.",
            Permission::ManageApps,
            Shape::of::<SignUp>(),
            turn_off,
        )
        .more("Whoever has signed up stays, and so does the organization that was made for them: turned on again, people go there as before. To close the app to all of them, use \"close_app\".")
        .tells_version(),
    ]
}

#[derive(ToSchema)]
#[schema(example = json!({ "owner": "robin@example.com", "domains": ["northwind.example"], "waits": true }))]
#[allow(dead_code, reason = "it describes what `turn_on` reads")]
pub struct SignUpToOpen {
    /// Who is to own the organization of those who sign up. They get a letter with an invitation. It is needed
    /// the first time, and later it changes nothing. With `own` nobody is needed, and it changes nothing either.
    #[schema(nullable = false)]
    owner: Option<String>,
    /// Only addresses at these domains can sign up, each meant exactly and nothing below it. An empty list means
    /// every address. Left out, it stays as it is, also from before it was turned off.
    #[schema(nullable = false, max_items = 100)]
    domains: Option<Vec<String>>,
    /// Whether whoever signs up waits until somebody there gives them access. Left out, it stays as it is. It
    /// cannot be true with `own`, since nobody else is there.
    #[schema(nullable = false)]
    waits: Option<bool>,
    /// Whether each who signs up makes an organization of their own, and is its owner. Left out, it stays as it is.
    #[schema(nullable = false)]
    own: Option<bool>,
    /// Your word that the app keeps its customers apart: all that it has is kept by the `organization` that it is told
    /// with each sign-in, and is found by that. An app that asks the library for a session at an organization, and
    /// keeps what it has by the id of that, does so. It has to be true each time that `own` begins to hold, also when
    /// it is turned on again, and is not kept. Whoever says yes to an agent reads it. False while each makes their own is
    /// refused: that goes on until it is turned off.
    #[schema(nullable = false)]
    keeps_apart: Option<bool>,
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
    /// The organization that whoever signs up goes into. It stays while each makes their own, and nobody new goes into
    /// it then. Null until there is one.
    #[schema(required = true)]
    organization: Option<Short>,
    /// Of which domains an address has to be. Empty when each can sign up.
    #[schema(example = json!(["northwind.example"]))]
    domains: Vec<String>,
    /// Whether whoever signs up waits until somebody there gives them access.
    #[schema(example = true)]
    waits: bool,
    /// Whether each who signs up makes an organization of their own, and is its owner.
    #[schema(example = false)]
    own: bool,
    /// The first ten roles that the app has, by when they were added. With `own`, whoever signs up can give themselves
    /// each of them in their own organization, and `more_roles` as well. So none may open anything of another customer
    /// or of this organization.
    roles: Vec<Short>,
    /// How many more it has. "list_app_roles" names them all.
    #[schema(example = 0)]
    more_roles: usize,
    /// How many have signed up and wait for that.
    #[schema(example = 3)]
    waiting: u64,
    /// The app's: it goes up with each change of either. Send it as `If-Match` with a change that rests on what you
    /// read. Somebody else can have turned this off meanwhile, and a change would turn it on again.
    #[schema(example = 2)]
    version: i64,
    notes: Vec<Note>,
}

impl SignUp {
    fn of(set: SignUpSet) -> Self {
        let is_over = set.on_since.is_none() || !set.rules.waits_for_a_yes();
        let notes = match &set.into {
            Some(into) if is_over && set.waiting > 0 => vec![still_wait(set.waiting, &into.title)],
            _ => Vec::new(),
        };
        Self {
            app: Short::of(set.app, AppId::as_uuid),
            open: set.on_since.is_some(),
            since: set.on_since,
            organization: set
                .into
                .map(|into| Short::of(into, OrganizationId::as_uuid)),
            roles: set
                .roles
                .first
                .into_iter()
                .map(|role| Short::of(role, RoleId::as_uuid))
                .collect(),
            more_roles: set.roles.more,
            waits: set.rules.waits_for_a_yes(),
            own: set.rules.own,
            domains: set.rules.domains.into_iter().collect(),
            waiting: set.waiting,
            version: set.version,
            notes,
        }
    }

    fn answer(&self) -> Answer {
        Answer::of(self).at_version(self.version)
    }
}

/// Nobody is let in by another setting: whoever looks after those people says so of each.
fn still_wait(waiting: u64, into: &str) -> Note {
    let who = match waiting {
        1 => "1 person who has signed up still waits".to_owned(),
        more => format!("{more} people who have signed up still wait"),
    };
    Note::new(
        "still_wait",
        format!("{who} for a yes in \"{into}\". This lets none of them in."),
        "Somebody who gives access there says yes or no to each. They are among those who asked for it.",
    )
}

fn app<S>(call: &Call<S>) -> Result<Ref<AppId>, Problem> {
    call.reference("app", AppId::from_uuid, Thing::App)
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let set = call.storage.sign_up_set(&call.by, &app(&call)?).await;
    Ok(SignUp::of(set.map_err(failed)?).answer())
}

impl From<SignUpFailure> for Problem {
    fn from(why: SignUpFailure) -> Self {
        match why {
            SignUpFailure::HasToKeepApart(of) => Fault::new(
                "keeps_apart",
                Code::HasToKeepApart,
                format!(
                    "Whoever signs up would make an organization of their own, and nobody has said that the app keeps its customers apart. The app knows a person by the same id in each of them. If it does not keep them apart, whoever signs up can see or change what other customers have there, and whoever was ended gets back what they had. {} Nothing was changed.",
                    every_role(&of.0.title, Some(&of.1))
                ),
                "Have the app keep what it has by \"organization\", which it is told with each person who signs in. The library for apps shows how. Then say so with \"keeps_apart\".",
            )
            .as_problem(),
            SignUpFailure::DoesNotKeepApart => Fault::new(
                "keeps_apart",
                Code::HasToKeepApart,
                "Whoever signs up makes an organization of their own now, and goes on doing so: saying that the app does not keep its customers apart does not stop it. Nothing was changed.",
                "Turn it off with \"stop_sign_up\", and nobody new signs up. Or send \"own\" as false, and whoever signs up from then on goes into one organization with all others. Whoever has signed up stays in the app either way, until \"close_app\" closes it to their organization.",
            )
            .as_problem(),
            SignUpFailure::NobodySaysYes => Self::new(
                Code::NobodySaysYes,
                "Whoever signs up would make an organization of their own and wait there for a yes, and nobody else is there to say it. Nothing was changed.",
                "Choose one of the two: an organization for each, or one for all in which they wait. With one for each, leave \"waits\" out.",
            ),
            SignUpFailure::MadeBySigningUp => Self::new(
                Code::MadeBySigningUp,
                "This organization was made by somebody who signed up, or as a customer of such an organization. Whoever signs up to one of its apps cannot make an organization of their own. Nothing was changed.",
                "Have everybody who signs up go into one organization, which is made for them, or make each customer yourself.",
            ),
        }
    }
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

pub(crate) fn no_mail_server() -> Problem {
    Problem::new(
        Code::NoMailServer,
        "Whoever runs Hallkeep has named no mail server, so nobody who signs up could show that their address is theirs. Nothing was changed. An organization's own mail server is never used for this, since an admin could read the codes there.",
        "Ask whoever runs Hallkeep to name a mail server with HALLKEEP_MAIL_HOST.",
    )
}

async fn turn_on<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let app = app(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let owner = body.may("owner", rules::mail_address);
    let domains = body.may("domains", |value| {
        let fewer = "Name fewer, or leave the list empty and let whoever signs up wait for a yes.";
        each(value, MOST_SIGN_UP_DOMAINS, fewer, rules::domain)
    });
    let change = SignUpRulesChange {
        domains: domains.map(|all| all.into_iter().collect()),
        waits: body.may("waits", flag),
        own: body.may("own", flag),
        keeps_apart: body.may("keeps_apart", flag),
        version: call.version,
    };
    body.done(Some(()))?;
    if !call.post.has_server() {
        return Err(no_mail_server());
    }
    let was = call.storage.sign_up_set(&call.by, &app).await;
    let was = was.map_err(failed)?;
    // Whoever makes one of their own is its owner, so there is none to make here.
    let has_one = was.into.is_some() || change.own.unwrap_or(was.rules.own);
    let new = match (has_one, owner) {
        (true, _) => None,
        (false, None) => return Err(needs_owner()),
        (false, Some(owner)) => Some(for_them(&call, &was, owner).await?),
    };
    let set = call
        .storage
        .let_people_sign_up(&call.by, &app, new.as_ref(), &change, call.now);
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
    Ok(shown.answer())
}

/// The organization to make, with the letter to its owner.
async fn for_them<S: Storage>(
    call: &Call<S>,
    set: &SignUpSet,
    owner: String,
) -> Result<NewCustomer, Problem> {
    let id = OrganizationId::new();
    let title = customers_of(&set.app.title);
    let link = letter_to_owner(call, id, &title, &set.app.title, &owner).await?;
    Ok(NewCustomer {
        id,
        app: set.app.id,
        title,
        owner,
        // Nobody's key makes this one, and the letters of an app's keys are not counted with it.
        owner_mark: None,
        link,
        their_id: None,
        had_by: None,
    })
}

async fn turn_off<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let set = call
        .storage
        .let_nobody_sign_up(&call.by, &app(&call)?)
        .await;
    Ok(SignUp::of(set.map_err(failed)?).answer())
}
