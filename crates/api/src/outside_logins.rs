//! An organization's outside logins, as an admin sets them up and turns them off (ticket 44). None can be turned on
//! yet, and trying one is a page of its own: that takes a person with a browser.

use axum::http::Method;
use hallkeep_config::values::uuid;
use hallkeep_core::{
    AgentId, GOOGLE_COMPANY, LetsIn, MOST_OUTSIDE_LOGINS, MOST_SHOWN, Made, NewOutsideLogin,
    OnlyIf, OutsideKind, OutsideLetIn, OutsideLoginChange, OutsideLoginFailure, OutsideLoginId,
    OutsideLoginSettings, Permission, SealedOutsideSecret, outside_returns_to, outside_tried_at,
};
use hallkeep_keys::outside_secret_place;
use hallkeep_outside::{
    Fault as Unfit, Kind, Login, Secret, WHOEVER_RUNS_IT, found_at, they_learn, who_could_come,
};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use url::Url;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::approvals::AgentShown;
use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Fields, Read, each, text, wrong};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route};
use crate::shown::Note;
use crate::{Storage, rules};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[(
    "outside_login",
    "The id of one of the organization's outside logins, from `GET .../outside-logins`.",
)];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/outside-logins",
            "list_outside_logins",
            "Lists the organization's outside logins, and says of each kind what it brings before there is one.",
            Permission::Read,
            Shape::of::<OutsideLoginsShown>(),
            list,
        )
        .more("An outside login is another login server whose word for who somebody is the organization takes, such as Google. In this version one can be set up and tried, and nobody can sign in with it yet. The secret is never shown."),
        Route::inside(
            Method::POST,
            "/outside-logins",
            "add_outside_login",
            "Adds an outside login, which is turned off.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            add,
        )
        .more("The other server wants the return address before it gives out a client ID, so add the login without one, enter `return_address` there, and give `client_id` and `client_secret` with `PATCH`. Then a person with a role that may change the organization opens `try_address` in their browser and goes there and back with an account of their own. An agent cannot do that.")
        .takes::<OutsideLoginToAdd>()
        .creates()
        .tells_version(),
        Route::inside(
            Method::GET,
            "/outside-logins/{outside_login}",
            "get_outside_login",
            "Shows an outside login, without its secret.",
            Permission::Read,
            Shape::of::<OutsideLoginShown>(),
            one,
        )
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/outside-logins/{outside_login}",
            "change_outside_login",
            "Changes an outside login. Whatever changes who is believed or who may come has to be tried again.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            change,
        )
        .more("Which server it is never changes, since another one has other people: add another login for it. While people sign in by it, only its title changes.")
        .takes::<OutsideLoginToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::DELETE,
            "/outside-logins/{outside_login}",
            "remove_outside_login",
            "Removes an outside login, with its secret.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            remove,
        )
        .more("The answer is the login as it was. One that is made again has another return address. It is turned off first, and stays while somebody is connected to it or an agent that it let in goes on: by it they are found.")
        .versioned(),
        Route::inside(
            Method::POST,
            "/outside-logins/{outside_login}/turn-off",
            "turn_off_outside_login",
            "Turns an outside login off at once, for everybody.",
            Permission::ChangeOrganization,
            Shape::of::<OutsideLoginShown>(),
            turn_off,
        )
        .more("Whoever is signed in by it alone is asked to sign in again, and when no other is on, the sign-in rules take no outside login any more. Apps are told nothing: somebody who is in one stays there until it asks again. The agents that it let in go on, unless they are named in `end_agents`, which takes a role that may manage agents. `GET .../outside-logins/{outside_login}/let-in` lists them, before and afterwards. When the other server may have been broken into, turn it off first and read that then. One that is off stays off.")
        .takes::<TurnOffSent>(),
        Route::inside(
            Method::GET,
            "/outside-logins/{outside_login}/let-in",
            "get_outside_login_let_in",
            "Shows whom an outside login let in, and the agents that go on without it.",
            Permission::ChangeOrganization,
            Shape::of::<LetInShown>(),
            let_in,
        )
        .more("It says the same while the login is on and when it is off. What else somebody has to sign in with is theirs, and only counted here. Whoever came in by it may also have invited somebody or made them an admin: that is in the audit log."),
    ]
}

/// Which server says who somebody is.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = OutsideLoginKind, example = "google")]
enum KindShown {
    Google,
    #[serde(rename = "github")]
    GitHub,
    /// Any other that speaks OpenID Connect, by its issuer.
    OpenId,
}

/// Whom it brings in.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = OutsideLoginLetsIn, example = "here_or_invited")]
enum LetsInShown {
    /// People who are here already, or who were invited.
    HereOrInvited,
    /// Whoever comes by it. Not for GitHub, nor for Google without `only_domain`: everybody has an account there.
    Everybody,
}

/// A claim that the other server has to have signed, with this text, or nobody comes in.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginOnlyWith)]
struct OnlyWithShown {
    /// One that only the admin of the other server sets. Those that people write themselves are refused.
    #[schema(max_length = 2048, example = "department")]
    claim: String,
    #[schema(max_length = 2048, example = "sales")]
    is: String,
}

/// The organization's outside logins.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLogins)]
struct OutsideLoginsShown {
    /// Oldest first.
    logins: Vec<OutsideLoginShown>,
    /// What to know of each kind before one is added.
    kinds: Vec<KindTold>,
}

/// What a kind of outside login brings, before there is one.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginKindTold)]
struct KindTold {
    kind: KindShown,
    /// What the other server learns by it.
    #[schema(example = "It learns when your people sign in with it, and from where.")]
    they_learn: String,
    /// Whose accounts can come as far as the door, unless it is narrowed.
    #[schema(example = "Everybody with a Google account.")]
    who_could_come: String,
    /// What whoever runs the other server can do.
    #[schema(example = "Whoever runs that server can come in as anybody here who uses it.")]
    whoever_runs_it: &'static str,
    /// Where the client ID and the secret come from.
    #[schema(example = "In the Google Cloud console, under Clients.")]
    found_at: &'static str,
}

/// An outside login, without its secret.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLogin)]
struct OutsideLoginShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    kind: KindShown,
    /// The other server by its own name for itself, letter for letter. Null for Google and GitHub.
    #[schema(required = true, example = json!(null))]
    issuer: Option<String>,
    /// What it is called on the button.
    #[schema(example = "Google")]
    title: String,
    /// What to enter at the other server before it gives out a client ID.
    #[schema(
        example = "https://login.example.com/outside/back/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
    )]
    return_address: String,
    /// The page on which a person tries it.
    #[schema(
        example = "https://login.example.com/outside/try/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
    )]
    try_address: String,
    /// Null until the other server has given one out.
    #[schema(required = true, example = "hallkeep")]
    client_id: Option<String>,
    #[schema(example = true)]
    has_secret: bool,
    /// Google only: the domain whose accounts alone come in. Null for everybody with a Google account.
    #[schema(required = true, example = "northwind.example")]
    only_domain: Option<String>,
    /// Another server only.
    #[schema(required = true)]
    only_with: Option<OnlyWithShown>,
    lets_in: LetsInShown,
    /// Whether people sign in by it.
    #[schema(example = false)]
    enabled: bool,
    /// Whose accounts can come as far as the door, in words.
    #[schema(example = "Everybody with an account of northwind.example at Google.")]
    who_could_come: String,
    /// When somebody went there and came back with all of it as it is now. Null when nobody did since it was last
    /// changed.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime, required = true, example = "2027-01-10T12:00:00Z")]
    tried_at: Option<OffsetDateTime>,
    /// Goes up with each change. Send it as `If-Match` with a change that rests on what you read.
    #[schema(example = 1)]
    version: i64,
    /// What is to be done.
    notes: Vec<Note>,
}

/// What to do beside turning it off.
#[derive(ToSchema)]
#[schema(as = OutsideLoginTurnOff, example = json!({}))]
#[allow(dead_code, reason = "it describes what `turn_off` reads")]
struct TurnOffSent {
    /// Agents to end in the same step, by their ids. When one of them cannot be ended, nothing is done, and the login
    /// stays on.
    #[schema(max_items = 100, nullable = false)]
    end_agents: Option<Vec<Uuid>>,
}

/// Whom an outside login let in, and what goes on without it.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginLetIn)]
struct LetInShown {
    people: PeopleLetIn,
    /// Who is connected, the last one first, and no more than 100.
    connected: Vec<ConnectedShown>,
    /// How many agents go on of which a key was made by somebody who had come in by it, or with such a key.
    #[schema(example = 0)]
    agents_in_all: u64,
    /// Those, the newest first, and no more than 100.
    agents: Vec<AgentShown>,
}

/// Of those who are connected to an outside login, how many could sign in without it.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginPeople)]
struct PeopleLetIn {
    #[schema(example = 12)]
    connected: u64,
    /// Of them, who joined or came back within the last seven days. They are in none of the other counts, since what
    /// somebody new has set up would tell whether they were here before.
    #[schema(example = 1)]
    joined_lately: u64,
    /// Of the others, who have not said here that their address is theirs. They are in none of the counts below.
    #[schema(example = 0)]
    address_not_said: u64,
    /// They get in without it, and have to set something up first, such as a second step.
    #[schema(example = 3)]
    sets_up: u64,
    /// Nothing else that they have gets them in, so they need a recovery.
    #[schema(example = 2)]
    no_way: u64,
}

/// Somebody who is connected to an outside login.
#[derive(Serialize, ToSchema)]
#[schema(as = OutsideLoginConnected)]
struct ConnectedShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    member: Uuid,
    #[schema(example = "Robin Vega")]
    name: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T12:00:00Z")]
    connected_at: OffsetDateTime,
}

/// An outside login to add.
#[derive(ToSchema)]
#[schema(example = json!({ "kind": "google", "only_domain": "northwind.example" }))]
#[allow(dead_code, reason = "it describes what `add` reads")]
struct OutsideLoginToAdd {
    kind: KindShown,
    /// Needed for `open_id`, and for nothing else: what the other server calls itself, letter for letter.
    #[schema(max_length = 2048, nullable = false)]
    issuer: Option<String>,
    /// What it is called on the button. Without it, the server's name.
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
    #[schema(max_length = 2048, nullable = false)]
    client_id: Option<String>,
    /// It is kept sealed, and never shown again.
    #[schema(max_length = 2048, nullable = false)]
    client_secret: Option<String>,
    /// Google only: the domain of your company's accounts there. Without it, everybody with a Google account can
    /// come as far as the door.
    #[schema(max_length = 253, nullable = false)]
    only_domain: Option<String>,
    /// Another server only.
    #[schema(nullable = false)]
    only_with: Option<OnlyWithShown>,
    /// Without it, `here_or_invited`.
    #[schema(nullable = false)]
    lets_in: Option<LetsInShown>,
}

/// What to change of an outside login.
#[derive(ToSchema)]
#[schema(example = json!({ "client_id": "hallkeep", "client_secret": "..." }))]
#[allow(dead_code, reason = "it describes what `change` reads")]
struct OutsideLoginToChange {
    #[schema(max_length = 200, nullable = false)]
    title: Option<String>,
    #[schema(max_length = 2048, nullable = false)]
    client_id: Option<String>,
    /// It is kept sealed, and never shown again.
    #[schema(max_length = 2048, nullable = false)]
    client_secret: Option<String>,
    /// Google only. Null opens it to everybody with a Google account.
    #[schema(max_length = 253)]
    only_domain: Option<String>,
    /// Another server only. Null opens it to everybody with an account there.
    only_with: Option<OnlyWithShown>,
    #[schema(nullable = false)]
    lets_in: Option<LetsInShown>,
}

fn shown<S>(call: &Call<S>, login: OutsideLoginSettings) -> OutsideLoginShown {
    let organization = call.organization();
    let mut notes = Vec::new();
    if !login.on {
        notes.push(Note::new(
            "only_to_try",
            "Nobody can sign in with it: this version of Hallkeep can only try an outside login.",
            "Nothing is to be done about that.",
        ));
    }
    let at = format!(
        "\"PATCH /api/v1/organizations/{organization}/outside-logins/{}\"",
        login.id
    );
    if login.client_id.is_none() || !login.has_secret {
        notes.push(Note::new(
            "client_missing",
            "The client ID or the secret that the other server gives out is not here yet.",
            format!("{} Then give both with {at}.", found_at(&login.kind)),
        ));
    } else if login.tried_at.is_none() {
        notes.push(Note::new(
            "not_tried",
            "Nobody has tried it as it is now.",
            "An owner or an admin opens \"try_address\" in their browser, and goes there and back with an account of their own. An agent cannot.",
        ));
    }
    let only = login.only.as_ref();
    let who_could_come = who_could_come(&login.kind, only);
    let (kind, issuer) = match login.kind {
        OutsideKind::Google => (KindShown::Google, None),
        OutsideKind::GitHub => (KindShown::GitHub, None),
        OutsideKind::OpenId { issuer } => (KindShown::OpenId, Some(issuer)),
    };
    let (only_domain, only_with) = match (kind, login.only) {
        (KindShown::Google, Some(only)) => (Some(only.is), None),
        (_, only) => (
            None,
            only.map(|OnlyIf { claim, is }| OnlyWithShown { claim, is }),
        ),
    };
    OutsideLoginShown {
        id: login.id.as_uuid(),
        kind,
        issuer,
        title: login.title,
        return_address: outside_returns_to(&call.issuer, login.id),
        try_address: outside_tried_at(&call.issuer, call.by.organization(), login.id),
        client_id: login.client_id,
        has_secret: login.has_secret,
        only_domain,
        only_with,
        lets_in: match login.lets_in {
            LetsIn::HereOrInvited => LetsInShown::HereOrInvited,
            LetsIn::Everybody => LetsInShown::Everybody,
        },
        enabled: login.on,
        who_could_come,
        tried_at: login.tried_at,
        version: login.version,
        notes,
    }
}

async fn list<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let logins = call.storage.outside_logins(&call.by).await;
    let logins = logins.map_err(failed)?.into_iter();
    let another = OutsideKind::OpenId {
        issuer: String::new(),
    };
    let kinds = [
        (KindShown::Google, OutsideKind::Google),
        (KindShown::GitHub, OutsideKind::GitHub),
        (KindShown::OpenId, another),
    ];
    let told = |(shown, kind): (KindShown, OutsideKind)| KindTold {
        kind: shown,
        they_learn: they_learn(&kind),
        who_could_come: who_could_come(&kind, None),
        whoever_runs_it: WHOEVER_RUNS_IT,
        found_at: found_at(&kind),
    };
    Ok(Answer::of(&OutsideLoginsShown {
        logins: logins.map(|login| shown(&call, login)).collect(),
        kinds: kinds.into_iter().map(told).collect(),
    }))
}

/// Text that is judged by the crate for outside logins. What it is, is not repeated.
fn plain(value: &Value) -> Read<String> {
    text(value).map(str::to_owned)
}

fn lets_in(value: &Value) -> Read<LetsIn> {
    LetsIn::from_name(text(value)?).map_or_else(
        || {
            wrong(
                "There is no such way to let people in.",
                "Give here_or_invited or everybody.",
            )
        },
        Ok,
    )
}

fn domain(value: &Value) -> Read<String> {
    let domain = text(value)?.to_ascii_lowercase();
    let is_one = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    if domain.len() <= 253 && domain.contains('.') && domain.split('.').all(is_one) {
        Ok(domain)
    } else {
        wrong(
            "This is not the name of a domain.",
            "Give what stands after the @ in the addresses of your company at Google, such as northwind.example.",
        )
    }
}

/// Null takes it away, where there can be one already.
fn only_with(body: &mut Fields, is_new: bool) -> Option<Option<OnlyIf>> {
    const NAME: &str = "only_with";
    if !is_new && body.peek(NAME).is_some_and(Value::is_null) {
        return body.may_end(NAME, |_| wrong("This is null.", "Leave it out."));
    }
    let was_sent = body.has(NAME);
    body.part(NAME, |only| {
        if was_sent {
            only.has_to_be_there("claim", "\"department\"");
            only.has_to_be_there("is", "\"sales\"");
        }
        let claim = only.may("claim", plain);
        let is = only.may("is", plain);
        Some(Some(OnlyIf {
            claim: claim?,
            is: is?,
        }))
    })
}

/// What both a new login and a change can say.
struct Sent {
    title: Option<String>,
    client_id: Option<String>,
    secret: Option<String>,
    only: Option<Option<OnlyIf>>,
    lets_in: Option<LetsIn>,
}

/// Reads all of it, whatever the kind is, so that whoever sent something for another kind learns that and not that
/// there is no such field. Null takes a condition away, where there can be one already.
fn read(body: &mut Fields, kind: Option<&OutsideKind>, is_new: bool) -> Sent {
    let of_company = |is: String| OnlyIf {
        claim: GOOGLE_COMPANY.to_owned(),
        is,
    };
    let title = body.may("title", rules::title);
    let client_id = body.may("client_id", plain);
    let secret = body.may("client_secret", plain);
    let (has_domain, has_with) = (body.has("only_domain"), body.has("only_with"));
    let domain = if is_new {
        body.may("only_domain", domain).map(Some)
    } else {
        body.may_end("only_domain", domain)
    };
    let with = only_with(body, is_new);
    let is_google = matches!(kind, Some(OutsideKind::Google));
    if has_domain && kind.is_some() && !is_google {
        let fix = "Leave it out. Another server that speaks OpenID Connect is narrowed with \"only_with\", and GitHub cannot be.";
        body.fault(
            "only_domain",
            "Only Google says of which company an account is.",
            fix,
        );
    }
    if has_with && matches!(kind, Some(OutsideKind::Google | OutsideKind::GitHub)) {
        let fix = "Leave it out. Google is narrowed with \"only_domain\", and GitHub cannot be.";
        body.fault(
            "only_with",
            "This server signs nothing that could be asked for.",
            fix,
        );
    }
    Sent {
        title,
        client_id,
        secret,
        only: if is_google {
            domain.map(|is| is.map(of_company))
        } else {
            with
        },
        lets_in: body.may("lets_in", lets_in),
    }
}

/// Holds it against the rules of whoever will use it, a field at a time, so that each fault has its place. Nothing is
/// asked of the other server here.
fn judge(kind: &OutsideKind, sent: &Sent, returns_to: &str) -> Vec<Fault> {
    let Ok(returns_to) = Url::parse(returns_to) else {
        return Vec::new();
    };
    // What stands in where nothing was sent.
    const FITS: &str = "a";
    let whole = |only: Option<&OnlyIf>, id: &str, secret: &str| {
        Login::new(
            Kind::of(kind, only),
            id,
            Secret::new(secret),
            returns_to.clone(),
        )
        .err()
    };
    let only = sent.only.as_ref().and_then(Option::as_ref);
    let of_only = match kind {
        OutsideKind::Google => "only_domain",
        _ => "only_with",
    };
    let id = sent.client_id.as_deref().unwrap_or(FITS);
    let secret = sent.secret.as_deref().unwrap_or(FITS);
    // Without a server there is nothing else to judge.
    if let Some(why) = whole(None, FITS, FITS) {
        return vec![unfit("issuer", why)];
    }
    [
        (of_only, whole(only, FITS, FITS)),
        ("client_id", whole(None, id, FITS)),
        ("client_secret", whole(None, FITS, secret)),
    ]
    .into_iter()
    .filter_map(|(field, why)| why.map(|why| unfit(field, why)))
    .collect()
}

/// The crate's own words are for whoever set it up already: what is wrong, and then what to do.
fn unfit(field: &str, why: Unfit) -> Fault {
    let said = why.to_string();
    let (detail, fix) = said.split_once(". ").unwrap_or((&said, "Give another."));
    let detail = format!("{}.", detail.trim_end_matches('.'));
    Fault::new(field, Code::ValueWrong, detail, fix)
}

fn sealed<S>(
    call: &Call<S>,
    login: OutsideLoginId,
    sent: Sent,
) -> Result<OutsideLoginChange, Problem> {
    let place = outside_secret_place(call.by.organization(), login);
    let seal = |secret: String| {
        let sealed = call.ring.seal(&place, secret.as_bytes());
        let sealed = sealed.map_err(Problem::failed)?;
        Ok::<_, Problem>(SealedOutsideSecret(sealed.as_bytes().to_vec()))
    };
    Ok(OutsideLoginChange {
        title: sent.title,
        client_id: sent.client_id,
        secret: sent.secret.map(seal).transpose()?,
        only: sent.only,
        lets_in: sent.lets_in,
    })
}

fn refused(faults: Vec<Fault>) -> Result<(), Problem> {
    let count = faults.len();
    if count == 0 {
        Ok(())
    } else {
        Err(Problem::first_faults(faults, count))
    }
}

async fn add<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let kind = body.need("kind", "\"google\"", |value| match text(value)? {
        "google" => Ok(KindShown::Google),
        "github" => Ok(KindShown::GitHub),
        "open_id" => Ok(KindShown::OpenId),
        _ => wrong(
            "There is no such kind of outside login.",
            "Give google, github, or open_id for any other that speaks OpenID Connect.",
        ),
    });
    if matches!(kind, Some(KindShown::OpenId)) {
        body.has_to_be_there("issuer", "\"https://login.example.com\"");
    }
    let issuer = body.may("issuer", plain);
    if issuer.is_some() && matches!(kind, Some(KindShown::Google | KindShown::GitHub)) {
        body.fault(
            "issuer",
            "Google and GitHub are known by their names.",
            "Leave it out, or give open_id as the kind for another server.",
        );
    }
    let kind = match (kind, issuer) {
        (Some(KindShown::Google), _) => Some(OutsideKind::Google),
        (Some(KindShown::GitHub), _) => Some(OutsideKind::GitHub),
        (Some(KindShown::OpenId), Some(issuer)) => Some(OutsideKind::OpenId { issuer }),
        _ => None,
    };
    let sent = read(&mut body, kind.as_ref(), true);
    let (sent, kind) = body.done(kind.map(|kind| (sent, kind)))?;
    let id = OutsideLoginId::new();
    refused(judge(&kind, &sent, &outside_returns_to(&call.issuer, id)))?;
    let new = NewOutsideLogin {
        id,
        set: sealed(&call, id, sent)?,
        kind,
    };
    let once = call.once.take();
    let made = call
        .storage
        .add_outside_login(&call.by, &new, once.as_ref(), call.now);
    let made = made.await.map_err(failed)?;
    let before = matches!(made, Made::Before(_));
    let login = made.into_inner();
    let version = login.version;
    Ok(Answer::made(&shown(&call, login), before).at_version(version))
}

fn wanted<S>(call: &Call<S>) -> Result<OutsideLoginId, Problem> {
    let id = uuid(call.name("outside_login")).map(OutsideLoginId::from_uuid);
    id.ok_or_else(|| OutsideLoginFailure::NotThere.into())
}

async fn there<S: Storage>(call: &Call<S>) -> Result<OutsideLoginSettings, Problem> {
    let wanted = wanted(call)?;
    let logins = call.storage.outside_logins(&call.by).await;
    let mut logins = logins.map_err(failed)?.into_iter();
    let login = logins.find(|login| login.id == wanted);
    login.ok_or_else(|| OutsideLoginFailure::NotThere.into())
}

async fn one<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let login = there(&call).await?;
    let version = login.version;
    Ok(Answer::of(&shown(&call, login)).at_version(version))
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    // Which server it is never changes, so it is the same when the change is made.
    let OutsideLoginSettings { id, kind, .. } = there(&call).await?;
    let mut body = std::mem::take(&mut call.body);
    let sent = read(&mut body, Some(&kind), false);
    let sent = body.done(Some(sent))?;
    refused(judge(&kind, &sent, &outside_returns_to(&call.issuer, id)))?;
    let change = sealed(&call, id, sent)?;
    let done = call
        .storage
        .change_outside_login(&call.by, id, call.version, &change);
    let login = done.await.map_err(failed)?;
    let version = login.version;
    Ok(Answer::of(&shown(&call, login)).at_version(version))
}

async fn remove<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let was = there(&call).await?;
    let removed = call
        .storage
        .remove_outside_login(&call.by, was.id, call.version);
    removed.await.map_err(failed)?;
    let was = OutsideLoginShown {
        notes: Vec::new(),
        ..shown(&call, was)
    };
    Ok(Answer::of(&was))
}

async fn turn_off<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let login = wanted(&call)?;
    let mut body = std::mem::take(&mut call.body);
    let end = body.may("end_agents", |value| {
        let fewer = "Turn it off with no more than 100, and end the others by themselves.";
        each(value, usize::from(MOST_SHOWN), fewer, |agent| {
            let id = uuid(text(agent)?).map(AgentId::from_uuid);
            id.map_or_else(
                || {
                    wrong(
                        "This is not the id of an agent.",
                        "Give the \"id\" of each, as the list of whom the login let in has it.",
                    )
                },
                Ok,
            )
        })
    });
    let end = body.done(Some(end))?.unwrap_or_default();
    let off = call
        .storage
        .turn_off_outside_login(&call.by, login, &end, call.now);
    let login = off.await.map_err(|why| match failed(why) {
        // Whoever comes by the login alone could sign in again by it for ever.
        again if again.code == Code::SignInAgain => Problem {
            fix: "Sign in again by something of your own, such as a passkey, then turn it off. An outside login does not count for this. If you have nothing else, ask an owner or another admin to do it.".to_owned(),
            ..again
        },
        problem => problem,
    })?;
    Ok(Answer::of(&shown(&call, login)))
}

async fn let_in<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let came = call
        .storage
        .who_came_by(&call.by, wanted(&call)?, call.now)
        .await
        .map_err(failed)?;
    let OutsideLetIn {
        people,
        joined_lately,
        address_not_said,
        sets_up,
        no_way,
        agents,
    } = came.counts;
    let connected = came.people.into_iter();
    let connected = connected.map(|(member, connected_at)| ConnectedShown {
        member: member.id.as_uuid(),
        name: member.name,
        connected_at,
    });
    let each = came.agents.into_iter();
    Ok(Answer::of(&LetInShown {
        people: PeopleLetIn {
            connected: people,
            joined_lately,
            address_not_said,
            sets_up,
            no_way,
        },
        connected: connected.collect(),
        agents_in_all: agents,
        agents: each.map(|agent| AgentShown::of(agent, call.now)).collect(),
    }))
}

impl From<OutsideLoginFailure> for Problem {
    fn from(why: OutsideLoginFailure) -> Self {
        match why {
            OutsideLoginFailure::NotThere => Self::new(
                Code::OutsideLoginNotFound,
                "The organization has no such outside login, or has it no more.",
                "\"GET /api/v1/organizations/{organization}/outside-logins\" lists those there are.",
            ),
            OutsideLoginFailure::TooMany => Self::new(
                Code::TooManyOutsideLogins,
                format!("The organization has {MOST_OUTSIDE_LOGINS} outside logins, which is the most there can be. Nothing was added."),
                "Remove one that nobody needs with \"DELETE /api/v1/organizations/{organization}/outside-logins/{outside_login}\".",
            ),
            OutsideLoginFailure::IsOn => Self::new(
                Code::OutsideLoginIsOn,
                "People sign in by it, so only its title can be changed. Nothing was changed.",
                "Turn it off first with \"POST /api/v1/organizations/{organization}/outside-logins/{outside_login}/turn-off\". Everybody who is signed in by it alone is out then.",
            ),
            OutsideLoginFailure::WasUsed => Self::new(
                Code::OutsideLoginWasUsed,
                "Somebody is connected to it, or an agent that it let in goes on, and they are found by it. Nothing was removed.",
                "It is off and lets nobody in, so it can stay. \"GET /api/v1/organizations/{organization}/outside-logins/{outside_login}/let-in\" lists them.",
            ),
            OutsideLoginFailure::NoOwnerLeft => Self::new(
                Code::NoOwnerLeft,
                "No owner who counts here has what the sign-in rules want without it. A password alone is not enough where they want a second step. One who joined or came back within the last seven days, or has not said yet that their address is theirs, does not count, unless they send this themselves, signed in. It stays on.",
                "An owner sets up a passkey, or a second step beside their password, whichever the sign-in rules want, on their own page at /ways-in, and then turns it off themselves, signed in. When none can do that, whoever runs Hallkeep makes one of them a link with \"hallkeep recover-owner\", and that owner turns it off.",
            ),
            OutsideLoginFailure::NameOfAnother => Fault::new(
                "title",
                Code::ValueWrong,
                "It reads as Google or GitHub, and leads somewhere else. Nobody else's login is called so.",
                "Give the name that your people know this server by. For Google or GitHub itself, add a login of that kind.",
            )
            .into(),
            OutsideLoginFailure::OpenToTheWorld => Fault::new(
                "lets_in",
                Code::ValueWrong,
                "Everybody can have an account there, so everybody who comes by it would be everybody there is.",
                "For Google, name your company's domain in \"only_domain\". For GitHub, give here_or_invited.",
            )
            .into(),
            OutsideLoginFailure::CannotNarrow => Fault::new(
                "only_with",
                Code::ValueWrong,
                "This server signs nothing that could be asked for.",
                "For Google, name your company's domain in \"only_domain\". GitHub cannot be narrowed.",
            )
            .into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const BACK: &str = "https://login.example.com/outside/back/a";

    fn faults(kind: OutsideKind, sent: Value) -> Vec<String> {
        let mut body = Fields::of(sent.as_object().unwrap().clone());
        let sent = read(&mut body, Some(&kind), true);
        let faults = match body.done(Some(sent)) {
            Ok(sent) => judge(&kind, &sent, BACK),
            Err(problem) => problem.faults,
        };
        assert!(!format!("{faults:?}").contains("hunter2"), "{faults:?}");
        faults.into_iter().map(|fault| fault.field).collect()
    }

    fn at(issuer: &str) -> OutsideKind {
        OutsideKind::OpenId {
            issuer: issuer.to_owned(),
        }
    }

    /// Refusal R60: what would believe too many is refused before it is kept, and no secret is said again.
    #[test]
    fn each_fault_of_a_login_is_told_at_its_field() {
        let good = "https://login.northwind.example";
        let nothing: [&str; 0] = [];
        assert_eq!(faults(at(good), json!({})), nothing);
        for bad in [
            "",
            "login.northwind.example",
            "http://login.northwind.example",
            "https://login.microsoftonline.com/common/v2.0",
            "https://accounts.google.com",
        ] {
            assert_eq!(
                faults(at(bad), json!({ "client_id": "" })),
                ["issuer"],
                "{bad}"
            );
        }
        let sent = json!({
            "client_id": "a b",
            "client_secret": "hunter2\n",
            "only_with": { "claim": "email", "is": "robin@northwind.example" },
        });
        let expected = ["only_with", "client_id", "client_secret"];
        assert_eq!(faults(at(good), sent), expected);
        for (kind, sent, field) in [
            (
                OutsideKind::Google,
                json!({ "only_domain": "robin@northwind.example" }),
                "only_domain",
            ),
            (
                OutsideKind::Google,
                json!({ "only_domain": null }),
                "only_domain",
            ),
            (
                OutsideKind::Google,
                json!({ "only_with": { "claim": "a", "is": "b" } }),
                "only_with",
            ),
            (
                OutsideKind::GitHub,
                json!({ "only_domain": "northwind.example" }),
                "only_domain",
            ),
            (
                at(good),
                json!({ "only_domain": "northwind.example" }),
                "only_domain",
            ),
            (
                OutsideKind::Google,
                json!({ "lets_in": "nobody" }),
                "lets_in",
            ),
            (OutsideKind::Google, json!({ "enabled": true }), "enabled"),
        ] {
            assert_eq!(faults(kind, sent.clone()), [field], "{sent}");
        }
        let company = json!({ "only_domain": "Northwind.Example", "lets_in": "everybody" });
        assert_eq!(faults(OutsideKind::Google, company), nothing);
    }

    #[test]
    fn the_words_of_a_fault_are_in_two() {
        let fault = unfit("issuer", Unfit::KnownByName);
        assert!(fault.detail.ends_with("knows already."), "{}", fault.detail);
        assert!(fault.fix.starts_with("Choose it by name"), "{}", fault.fix);
    }
}
