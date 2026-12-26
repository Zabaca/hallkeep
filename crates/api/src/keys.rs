//! Keys, and the agents that hold them. An agent is made with its first key.

use axum::http::Method;
use hallkeep_core::{Key, KeyId, Made, NewKey, Permission, Role, Thing};
use hallkeep_keys::{RandomToken, TokenKind};
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{text, wrong};
use crate::problem::Problem;
use crate::route::{Answer, Call, Route, page};
use crate::shown::{ActorShown, List, Note, RoleShown, Who};
use crate::{Storage, rules};

const USUAL_DAYS: i64 = 90;
const LONGEST_DAYS: i64 = 365;

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/keys",
            "list_keys",
            "Lists the keys, also those that have ended, with the agents they are for.",
            Permission::Read,
            Shape::list_of::<KeyShown>(),
            list,
        )
        .lists(&[]),
        Route::inside(
            Method::POST,
            "/keys",
            "add_key",
            "Makes a key for an agent, and the agent too when it is not there yet.",
            Permission::ManageAgents,
            Shape::of::<KeyMade>(),
            add,
        )
        .more("The key itself is only in this answer. Nobody can make one with a role above their own, and a key cannot make one that works longer than itself. It never does more than whoever made it may do then: when they lose a role it does less, and when they leave it is refused with `key_maker_gone`, so someone else has to make a new one.")
        .takes::<KeyToAdd>()
        .creates(),
        Route::inside(
            Method::DELETE,
            "/keys/{key}",
            "end_key",
            "Ends a key, which stops working at once and stays in the list.",
            Permission::ManageAgents,
            Shape::of::<KeyShown>(),
            end,
        )
        .more("A key that ended before stays as it was. To change keys without a gap, make another for the same agent first."),
    ]
}

/// A key, without the secret itself.
#[derive(Serialize, ToSchema)]
#[schema(as = Key)]
pub struct KeyShown {
    /// It names the key, and opens nothing.
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    agent: Who,
    role: RoleShown,
    state: KeyState,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-04-10T09:30:00Z")]
    expires_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    ended_at: Option<OffsetDateTime>,
    /// To within a few minutes. Null when it was never used.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, required = true, format = DateTime, example = json!(null))]
    last_used_at: Option<OffsetDateTime>,
    /// Who made it, as they are called now.
    made_by: ActorShown,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(example = "works")]
pub enum KeyState {
    Works,
    /// Someone ended it, or its agent.
    Ended,
    Expired,
}

impl KeyShown {
    fn of(key: Key, now: OffsetDateTime) -> Self {
        let state = if key.ended_at.is_some() {
            KeyState::Ended
        } else if key.expires_at <= now {
            KeyState::Expired
        } else {
            KeyState::Works
        };
        Self {
            id: key.id.as_uuid(),
            agent: Who::of(key.agent, hallkeep_core::AgentId::as_uuid),
            role: key.role.into(),
            state,
            created_at: key.created_at,
            expires_at: key.expires_at,
            ended_at: key.ended_at,
            last_used_at: key.last_used_at,
            made_by: key.made_by.into(),
        }
    }
}

/// A key that was just made.
#[derive(Serialize, ToSchema)]
pub struct KeyMade {
    #[serde(flatten)]
    key: KeyShown,
    /// The key itself, for `Authorization: Bearer`. Only in the answer that made it. When the same
    /// request made it before, this is null.
    #[schema(required = true, example = "hk_key_...")]
    secret: Option<String>,
    notes: Vec<Note>,
}

/// A key to make.
#[derive(ToSchema)]
#[schema(example = json!({ "agent": "deploy-agent", "role": "admin", "expires_in_days": 90 }))]
#[allow(dead_code, reason = "it describes what `add` reads")]
pub struct KeyToAdd {
    /// The short name of the agent that will use it. One that is not there yet is made.
    #[schema(max_length = 63, pattern = "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$")]
    agent: String,
    /// `auditor` reads everything, `admin` changes everything but who is an owner. A new agent needs
    /// one. An agent that is there keeps the one it has.
    #[schema(nullable = false)]
    role: Option<AgentRole>,
    /// How long it works. Without this it is 90 days, or as long as the key that makes it when that
    /// is shorter.
    #[schema(minimum = 1, maximum = 365, nullable = false)]
    expires_in_days: Option<u16>,
}

/// What an agent can be.
#[derive(ToSchema)]
#[schema(rename_all = "snake_case")]
#[allow(dead_code, reason = "it describes what `add` reads")]
pub enum AgentRole {
    Auditor,
    Admin,
    Owner,
}

async fn list<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let page = page(&mut call.query, KeyId::from_uuid);
    call.query.done(Some(()))?;
    let keys = call.storage.keys(&call.by, page).await.map_err(failed)?;
    let shown = |key| KeyShown::of(key, call.now);
    let keys = List::of(keys, |one| one.id.as_uuid(), shown);
    Ok(Answer::of(&keys))
}

async fn add<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let agent = body.need("agent", "\"deploy-agent\"", rules::name);
    let role = body.may("role", |value| {
        let fix = "Give auditor, admin or owner.";
        match Role::from_name(text(value)?) {
            Some(Role::Member) => wrong(
                "The role member opens apps, and an agent with it could do nothing here.",
                fix,
            ),
            Some(role) => Ok(role),
            None => wrong("There is no such role.", fix),
        }
    });
    let days = body.may("expires_in_days", |value| {
        let days = value.as_i64();
        days.filter(|days| (1..=LONGEST_DAYS).contains(days))
            .map_or_else(
                || {
                    wrong(
                        format!("This has to be a whole number from 1 to {LONGEST_DAYS}."),
                        "Give one of those, without quotes. A key can be replaced before it ends.",
                    )
                },
                Ok,
            )
    });
    let secret = RandomToken::new(TokenKind::Key).map_err(Problem::failed)?;
    let new = agent.map(|agent| NewKey {
        agent,
        role,
        read_only: false,
        apps: None,
        expires_at: call.now + Duration::days(days.unwrap_or(USUAL_DAYS)),
        may_end_sooner: days.is_none(),
        hash: *secret.hash().as_bytes(),
    });
    let new = body.done(new)?;
    let once = call.once.as_ref();
    let made = call.storage.add_key(&call.by, &new, once, call.now).await;
    let made = made.map_err(failed)?;
    let before = matches!(made, Made::Before(_));
    let note = if before {
        Note::new(
            "secret_not_shown",
            "The same request made this key before, and it was shown then.",
            "If it is lost, end this key and make another with a new Idempotency-Key.",
        )
    } else {
        Note::new(
            "secret_shown_once",
            "The key is in this answer and is never shown again.",
            "Keep it where only the agent can read it, such as in HALLKEEP_KEY.",
        )
    };
    let made = KeyMade {
        key: KeyShown::of(made.into_inner(), call.now),
        secret: (!before).then(|| secret.expose().to_owned()),
        notes: vec![note],
    };
    Ok(Answer::made(&made, before))
}

async fn end<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("key", KeyId::from_uuid, Thing::Key)?;
    let key = call.storage.end_key(&call.by, id, call.now).await;
    Ok(Answer::of(&KeyShown::of(key.map_err(failed)?, call.now)))
}
