//! What someone can have Hallkeep ask the database who has not shown who they are (refusal R25).
//!
//! If each such question took a connection of its own, one machine that asks without a pause would keep
//! everyone else from signing in. So each is asked together with all others of that moment, or comes
//! after a try that was counted. What the program looks up before it knows who is there, it asks as
//! itself ([`System`](crate::System)), and every function that does so is named here, or this fails.
//!
//! The same is seen from outside, for every address there is, by `strangers` in the crate `hallkeep`.
//!
//! What this cannot see: a question in the scope of a person or an organization whose id a stranger
//! made up (`as_person`, `in_organization`). Whoever writes one looks up first whether there is such an id.

use std::pin::Pin;

use hallkeep_core::{
    AgentCode, AgentSignIns, AgentTokenRefused, AgentTokens, AppId, Connections, FrontChecks,
    Invitations, KeyStorage, RequestId, Sessions, SignIns, Tokens, Try, Waiting,
};
use time::OffsetDateTime;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::Store;
use crate::changes::{functions_with, in_all_files};
use crate::testing::{Fixture, begun};

/// What a stranger can ask with something that they made up, which is not there.
type Ask = fn(Store, Known) -> Pin<Box<dyn Future<Output = ()> + Send>>;

/// What anyone can know.
#[derive(Clone)]
struct Known {
    app: AppId,
    owner: hallkeep_core::OrganizationId,
    host: String,
}

/// Why nobody is kept busy with it.
enum Held {
    /// All that ask at one moment are one question.
    Together(&'static [Ask]),
    /// Only after a try that was counted, by whoever asks for it.
    After(&'static [Try]),
    /// Only for someone who has shown who they are, or for the program itself.
    Not(&'static str),
}

use Held::{After, Not, Together};

fn made_up() -> [u8; 32] {
    let mut hash = [0; 32];
    for half in hash.chunks_mut(16) {
        half.copy_from_slice(Uuid::now_v7().as_bytes());
    }
    hash
}

const KEY: Ask =
    |store, _| Box::pin(async move { assert_eq!(store.key_row(made_up()).await, Ok(None)) });
const SESSION: Ask = |store, _| {
    let now = OffsetDateTime::now_utc();
    Box::pin(async move { assert_eq!(store.session(made_up(), now).await, Ok(None)) })
};
const APP: Ask = |store, _| {
    let id = Uuid::now_v7().to_string();
    Box::pin(async move { assert_eq!(store.connected_app(&id).await, Ok(None)) })
};
const ORIGIN: Ask = |store, _| {
    let origin = format!("https://{}.example.com", Uuid::now_v7());
    Box::pin(async move { assert_eq!(store.is_origin_of_an_app(&origin).await, Ok(false)) })
};
const CODE: Ask = |store, known| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        let taken = store
            .take_code(known.app, known.owner, made_up(), now)
            .await;
        assert!(matches!(taken, Ok(hallkeep_core::CodeTaken::Unknown)));
    })
};
const CODE_OF: Ask = |store, known| {
    Box::pin(async move { assert_eq!(store.code_of(known.app, made_up()).await, Ok(None)) })
};
const REFRESH: Ask = |store, known| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        let next = |salt: &[u8; 32]| *salt;
        let refreshed = store
            .refresh(known.app, known.owner, made_up(), next, made_up(), now)
            .await;
        assert_eq!(refreshed, Ok(hallkeep_core::Refreshed::Unknown));
    })
};
const REFRESH_TOKEN: Ask =
    |store, _| Box::pin(async move { assert_eq!(store.refresh_token(made_up()).await, Ok(None)) });
const SIGN_IN: Ask = |store, known| {
    Box::pin(async move {
        let found = store.app_session(Uuid::now_v7(), known.owner).await;
        assert_eq!(found, Ok(None));
    })
};
const SIGN_OUT: Ask = |store, _| {
    let now = OffsetDateTime::now_utc();
    Box::pin(async move { assert_eq!(store.to_sign_out(made_up(), now).await, Ok(None)) })
};
const REQUEST: Ask = |store, _| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        let found = store.request(RequestId::new(), made_up(), now).await;
        assert_eq!(found, Ok(None));
    })
};
const INVITATION: Ask = |store, _| {
    let now = OffsetDateTime::now_utc();
    Box::pin(async move { assert_eq!(store.invited(made_up(), now).await, Ok(None)) })
};
const INSTALLATION: Ask =
    |store, _| Box::pin(async move { assert!(store.installation().await.unwrap().is_some()) });
const IS_SET_UP: Ask =
    |store, _| Box::pin(async move { assert_eq!(store.is_set_up().await, Ok(true)) });
const HOST: Ask = |store, _| {
    let host = format!("{}.example.com", Uuid::now_v7());
    Box::pin(async move { assert_eq!(store.guarded(&host, Some(made_up())).await, Ok(None)) })
};
const FRONT_COOKIE: Ask = |store, known| {
    Box::pin(async move {
        let found = store.guarded(&known.host, Some(made_up())).await;
        assert!(found.unwrap().unwrap().1.is_none());
    })
};

const AGENT_TOKEN: Ask = |store, _| {
    let now = OffsetDateTime::now_utc();
    Box::pin(async move { assert_eq!(store.key_of_token(made_up(), now).await, Ok(None)) })
};
const AGENT_CODE: Ask = |store, _| {
    Box::pin(async move {
        let sent = AgentCode {
            code: made_up(),
            client_id: "https://agent.example.com/",
            redirect_address: "http://127.0.0.1/",
            code_challenge: "",
        };
        let tokens = AgentTokens {
            access: made_up(),
            refresh: made_up(),
        };
        let given = store.agent_code(sent, tokens, OffsetDateTime::now_utc());
        assert_eq!(given.await, Ok(Err(AgentTokenRefused::Unknown)));
    })
};
const AGENT_REFRESH: Ask = |store, _| {
    Box::pin(async move {
        let (now, next) = (OffsetDateTime::now_utc(), |salt: &[u8; 32]| *salt);
        let id = "https://agent.example.com/";
        let given = store.refresh_agent(made_up(), id, made_up(), made_up(), next, now);
        assert_eq!(given.await, Ok(Err(AgentTokenRefused::Unknown)));
    })
};

const HELD: &[(&str, Held)] = &[
    (
        "agent_sign_ins::found_by_agents",
        Together(&[AGENT_TOKEN, AGENT_CODE, AGENT_REFRESH]),
    ),
    // And one that works no more: the tests of `keys`.
    ("keys::unknown_keys", Together(&[KEY])),
    ("tries::owners", Together(&[SESSION])),
    ("sessions::session", Together(&[SESSION])),
    ("oidc::connected_apps", Together(&[APP])),
    ("oidc::origins", Together(&[ORIGIN])),
    ("oidc::codes", Together(&[CODE, CODE_OF])),
    ("oidc::take_code", Together(&[CODE])),
    ("oidc::issue_code", Not("someone who was let in, in turn")),
    ("oidc::app_sessions", Together(&[SIGN_IN])),
    ("tokens::refresh", Together(&[REFRESH])),
    ("tokens::refresh_rows", Together(&[REFRESH_TOKEN, REFRESH])),
    (
        "explain::works",
        Not("someone who may ask why, about an app of their organization, in turn"),
    ),
    ("tokens::forget_salts", Not("the program itself")),
    ("sessions::to_sign_out", Together(&[SIGN_OUT])),
    (
        "sessions::start_session_after",
        Not("someone whose passkey was good"),
    ),
    ("jobs::take_jobs", Not("the program itself")),
    ("jobs::told_now", Not("the program itself")),
    ("jobs::job_done", Not("the program itself")),
    ("jobs::job_failed", Not("the program itself")),
    ("jobs::note_given_up", Not("the program itself")),
    (
        "oidc::app_request_refused",
        Not(
            "so many for each network, app and organization, and then counted into one: `Memory::is_noted`. And one for each sign-in that it ended",
        ),
    ),
    (
        "access::access_rows",
        Not("someone who is signed in, in turn"),
    ),
    (
        "access::sign_in_rows",
        Not("someone who is signed in to an app, in turn"),
    ),
    ("front_check::guarded_at", Together(&[HOST])),
    ("front_check::front_cookies", Together(&[FRONT_COOKIE])),
    ("front_check::guarded", Together(&[HOST, FRONT_COOKIE])),
    ("front_check::who_has_host", Not("the machine itself")),
    ("front_check::keep_host", Not("the machine itself")),
    ("front_check::free_host", Not("the machine itself")),
    ("invitations::find_invitations", Together(&[INVITATION])),
    ("invitations::join_as_new", After(&[Try::Link])),
    ("mail::mail_server_of", Not("the program itself")),
    ("people::create_organization", Not("the machine itself")),
    ("people::vouch", Not("the machine itself")),
    ("people::record_of", Not("the machine itself")),
    ("people::take_back_address", Not("the machine itself")),
    ("waiting::requests", Together(&[REQUEST])),
    ("waiting::keep_request", After(&[Try::SignInBegun])),
    (
        "waiting::take_request",
        Not("someone who is signed in and may read what is here"),
    ),
    ("waiting::keep_step", After(&[Try::PasskeyAsked, Try::Link])),
    (
        "waiting::take_step",
        After(&[Try::PasskeyAnswered, Try::Link]),
    ),
    ("signin::installation", Together(&[INSTALLATION])),
    ("signin::is_set_up", Together(&[IS_SET_UP])),
    ("signin::setup_link_works", After(&[Try::Link])),
    ("signin::set_up", After(&[Try::Link])),
    ("signin::recovering", After(&[Try::Link])),
    ("signin::sign_in_refused", After(&[Try::PasskeyAnswered])),
    ("signin::add_setup_link", Not("the machine itself")),
    ("signin::add_recovery_link", Not("the machine itself")),
    ("signin::remove_expired", Not("the program itself")),
    ("signin::remove_kept_hosts", Not("the program itself")),
    ("audit::remove_old_entries", Not("the program itself")),
    (
        "tries::count_together",
        Not("the counting: what comes at once is one"),
    ),
    (
        "tries::count",
        Not("the counting, after the count of the network"),
    ),
    ("tries::put_right", Not("someone whose try was good")),
    ("tries::note_one", Not("the program itself")),
    ("manage::organizations", Not("the machine itself")),
    ("signing::check_key_ring", Not("the program itself")),
    ("signing::issuers", Not("the program itself")),
    ("signing::signing_keys", Not("the program itself")),
    ("signing::past_signing_keys", Not("the program itself")),
    ("signing::change_signing_keys", Not("the program itself")),
    ("setup::read", Not("the program itself, as it starts")),
];

/// The functions that ask as the program itself. Under another name that would not be seen, so whatever
/// gives it one counts as well.
fn asks_in(text: &str) -> Vec<String> {
    functions_with(text, |code| {
        let mut after = code.split("System::").skip(1);
        after.any(|name| name.starts_with(|first: char| first.is_ascii_uppercase() || first == '*'))
            || code.contains("System as ")
            || code.contains("= System;")
            || code.contains("<System>::")
    })
}

#[test]
fn whoever_asks_as_the_program_itself_is_seen() {
    let text = "
impl Store {
    async fn one(&self) {
        self.run(
            Mode::OneMoment,
            System::FindApp,
            work,
        )
    }
    async fn two(&self) {
        // Not System::FindApp.
        self.as_person(id, |tx| async { tx.enter(System::FindApp) }).await
    }
    fn none(&self) {
        let name = System::name;
    }
}
";
    assert_eq!(asks_in(text), ["one", "two"]);
    for other in [
        "use crate::scope::{System as Us, Tx};",
        "use crate::scope::System::*;",
        "type Us = System;",
        "let us = <System>::FindApp;",
    ] {
        assert_eq!(asks_in(other).len(), 1, "{other}");
    }
}

/// A new one is looked up with [`Store::together`], or counted before with
/// [`may_try`](hallkeep_core::Tries::may_try). Say here which.
#[test]
fn every_question_that_a_stranger_can_ask_is_among_them() {
    let but = ["scope.rs", "strangers.rs", "walls.rs", "testing.rs"];
    let there = in_all_files(&but, |file, text| {
        let names = asks_in(text).into_iter();
        names.map(|name| format!("{file}::{name}")).collect()
    });
    let mut said: Vec<_> = HELD.iter().map(|(name, _)| *name).collect();
    said.sort_unstable();
    assert_eq!(said, there);
}

/// What strangers ask at one moment is a few questions, and not one for each of them.
#[tokio::test]
async fn what_strangers_ask_at_once_is_asked_together() {
    const AT_ONCE: u32 = 200;
    let fixture = Fixture::create().await;
    let host = "SELECT host FROM front_checks WHERE app_id = ";
    let host = format!("{host}'{}'", fixture.a.app);
    let known = Known {
        app: fixture.a.app,
        owner: fixture.a.organization,
        host: fixture.database.value(host).await,
    };
    for (name, held) in HELD {
        let asks = match held {
            Together(asks) => asks,
            // Each of these holds, once a network has used it up.
            After(tries) => {
                assert!(
                    tries
                        .iter()
                        .all(|what| what.limits().of_network.at_once > 0)
                );
                continue;
            }
            Not(why) => {
                assert!(!why.is_empty());
                continue;
            }
        };
        for ask in *asks {
            let before = begun(&fixture.store);
            let mut all = JoinSet::new();
            for _ in 0..AT_ONCE {
                all.spawn(ask(fixture.store.clone(), known.clone()));
            }
            all.join_all().await;
            let asked = begun(&fixture.store) - before;
            assert!(asked < AT_ONCE / 2, "{name}: {asked} for {AT_ONCE}");
            // Otherwise this counts nothing.
            assert!(asked > 0, "{name}");
        }
    }
}
