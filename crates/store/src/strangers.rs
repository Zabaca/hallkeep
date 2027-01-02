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

use std::net::{IpAddr, Ipv4Addr};
use std::pin::Pin;

use hallkeep_core::{
    Accepted, AgentCode, AgentSignIns, AgentTokenRefused, AgentTokens, AppId, Attempt, CameFrom,
    CodeFor, Connections, CustomerLogins, FrontChecks, Invitations, JobId, JoinsBy, KeyStorage,
    MailedCode, MayJoin, MaySignUp, MayTry, Means, NewInstallation, NewJob, NewMeans, NewPasskey,
    NewPerson, OrganizationId, OutsideLogin, OutsideLoginId, OutsideNew, OutsidePeople,
    OutsideSaml, PendingRequest, PersonId, RequestId, SamlApps, SamlLogins, Sessions, ShownCode,
    SignInRefusal, SignIns, SignUps, StaysOut, StepId, Tokens, Tries, Try, Visitor, Waiting,
    WantsInto, Whose, WhoseLogins, Work,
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
    /// Only after a try that was counted, by whoever asks for it. And what is asked then.
    After(&'static [Try], &'static [Ask]),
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
const SAML_APP: Ask = |store, known| {
    let id = format!("https://{}.example.com", Uuid::now_v7());
    Box::pin(async move {
        let found = store.saml_apps_called(known.owner, &id).await;
        assert_eq!(found, Ok(Vec::new()));
    })
};
const SAML_APP_TO_OPEN: Ask = |store, known| {
    Box::pin(async move {
        let found = store.saml_app_to_open(known.owner, AppId::new()).await;
        assert_eq!(found, Ok(None));
    })
};
const SAML_KEYS: Ask = |store, _| {
    let organization = hallkeep_core::OrganizationId::new();
    Box::pin(async move { assert_eq!(store.saml_signing(organization).await, Ok(None)) })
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
/// The login of nobody, which is not there.
fn made_up_login() -> OutsideLogin {
    OutsideLogin::of(OrganizationId::new(), OutsideLoginId::new(), Uuid::now_v7())
}

const OUTSIDE_BUTTONS: Ask = |store, known| {
    Box::pin(async move {
        for of in [
            WhoseLogins::Organization(OrganizationId::new()),
            WhoseLogins::App(AppId::new()),
            WhoseLogins::TheOnlyOne,
        ] {
            assert_eq!(store.outside_buttons(of).await, Ok(Vec::new()));
        }
        let shown = store.outside_buttons(WhoseLogins::App(known.app)).await;
        assert!(!shown.unwrap().is_empty());
    })
};
const OUTSIDE_WAY: Ask = |store, _| {
    let login = OutsideLoginId::new();
    Box::pin(async move { assert_eq!(store.outside_way(login).await, Ok(None)) })
};
const BEGIN_OUTSIDE_SIGN_IN: Ask = |store, _| {
    Box::pin(async move {
        let begun = hallkeep_core::BegunSignIn {
            id: Uuid::now_v7(),
            state: made_up(),
            login: made_up_login(),
            sealed: vec![1],
        };
        let now = OffsetDateTime::now_utc();
        // Of no login. What is read before that is what counts here.
        let kept = store.begin_outside_sign_in(&begun, None, now).await;
        assert!(kept.is_err());
    })
};
const BEGIN_SAML_SIGN_IN: Ask = |store, _| {
    Box::pin(async move {
        let begun = hallkeep_core::BegunSignIn {
            id: Uuid::now_v7(),
            state: made_up(),
            login: made_up_login(),
            sealed: vec![1],
        };
        let now = OffsetDateTime::now_utc();
        let kept = store.begin_saml_sign_in(&begun, None, now).await;
        assert!(kept.is_err());
    })
};
const SAML_BEGUN: Ask = |store, _| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        let begun = store
            .saml_begun(OutsideLoginId::new(), made_up(), now)
            .await;
        assert_eq!(begun, Ok(None));
    })
};
const TAKE_SAML_ANSWER: Ask = |store, _| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        let counts = hallkeep_core::SamlCounts {
            assertion: made_up(),
            until: now,
            certificate: made_up(),
            tried_by: None,
        };
        let taken = store.take_saml_answer(made_up(), &counts, now).await;
        assert_eq!(taken, Ok(false));
    })
};
const TAKE_OUTSIDE_BEGUN: Ask = |store, _| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        assert_eq!(store.take_outside_begun(made_up(), now).await, Ok(None));
    })
};
const SAML_WAITS: Ask = |store, _| {
    let login = OutsideLoginId::new();
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        assert_eq!(store.saml_waits(login, now).await, Ok(None));
    })
};
const KEEP_SAML_ANSWER: Ask = |store, _| {
    Box::pin(async move {
        let answer = hallkeep_core::SamlAnswer {
            id: Uuid::now_v7(),
            value: made_up(),
            login: OutsideLoginId::new(),
            request: made_up(),
            sealed: vec![1],
        };
        let now = OffsetDateTime::now_utc();
        assert_eq!(store.keep_saml_answer(&answer, now).await, Ok(false));
    })
};
const SAML_ANSWER: Ask = |store, _| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        assert_eq!(store.saml_answer(made_up(), now).await, Ok(None));
    })
};
const PERSON_OF_ACCOUNT: Ask = |store, known| {
    Box::pin(async move {
        let login = OutsideLogin::of(known.owner, OutsideLoginId::new(), Uuid::now_v7());
        let account = hallkeep_core::OutsideAccount {
            issuer: "https://accounts.google.com".to_owned(),
            subject: Uuid::now_v7().to_string(),
            by_saml: false,
            signed_by: None,
        };
        let now = OffsetDateTime::now_utc();
        let found = store.person_of_account(login, &account, now).await;
        assert_eq!(found, Ok(None));
    })
};
const PERSON_AT_APP: Ask = |store, known| {
    Box::pin(async move {
        let login = OutsideLogin::of(known.owner, OutsideLoginId::new(), Uuid::now_v7());
        let account = hallkeep_core::OutsideAccount {
            issuer: "https://accounts.google.com".to_owned(),
            subject: Uuid::now_v7().to_string(),
            by_saml: false,
            signed_by: None,
        };
        let at = hallkeep_core::AtApp {
            app: known.app,
            named: None,
        };
        let now = OffsetDateTime::now_utc();
        let found = store.person_at_app(login, &account, at, now).await;
        assert_eq!(found, Ok(None));
    })
};
const KEEP_UNKNOWN_ACCOUNT: Ask = |store, _| {
    Box::pin(async move {
        let unknown = hallkeep_core::UnknownAccount {
            id: Uuid::now_v7(),
            browser: made_up(),
            login: made_up_login(),
            sealed: vec![1],
        };
        let now = OffsetDateTime::now_utc();
        let kept = store.keep_unknown_account(&unknown, None, now).await;
        assert!(kept.is_err());
    })
};
const UNKNOWN_ACCOUNT: Ask = |store, _| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        assert_eq!(store.unknown_account(Uuid::now_v7(), now).await, Ok(None));
    })
};
const TAKE_UNKNOWN_ACCOUNT: Ask = |store, known| {
    Box::pin(async move {
        let unknown = hallkeep_core::UnknownAccount {
            id: Uuid::now_v7(),
            browser: made_up(),
            login: OutsideLogin::of(known.owner, OutsideLoginId::new(), Uuid::now_v7()),
            sealed: vec![1],
        };
        let now = OffsetDateTime::now_utc();
        assert_eq!(store.take_unknown_account(&unknown, now).await, Ok(false));
    })
};
const JOIN_BY_ACCOUNT: Ask = |store, known| {
    Box::pin(async move {
        let unknown = hallkeep_core::UnknownAccount {
            id: Uuid::now_v7(),
            browser: made_up(),
            login: OutsideLogin::of(known.owner, OutsideLoginId::new(), Uuid::now_v7()),
            sealed: vec![1],
        };
        let account = hallkeep_core::OutsideAccount {
            issuer: "https://accounts.google.com".to_owned(),
            subject: Uuid::now_v7().to_string(),
            by_saml: false,
            signed_by: None,
        };
        let code = hallkeep_core::ShownCode {
            id: Uuid::now_v7(),
            browser: unknown.browser,
        };
        let now = OffsetDateTime::now_utc();
        let shown = store.digits_to_join_were_right(&unknown, code, now).await;
        assert_eq!(shown, Ok(None));
        let by = JoinsBy::Digits(code);
        let may = store.may_join_by_account(&unknown, &account, by, now).await;
        assert_eq!(may, Ok(MayJoin::No(StaysOut::Over)));
    })
};
const REQUEST: Ask = |store, _| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        let found = store.request(RequestId::new(), made_up(), now).await;
        assert_eq!(found, Ok(None));
    })
};
const APP_SHOWN: Ask = |store, known| {
    Box::pin(async move {
        assert!(store.of_app(known.app).await.unwrap().is_some());
        assert_eq!(store.of_app(AppId::new()).await, Ok(None));
    })
};
const ONLY_LOOK: Ask = |store, _| Box::pin(async move { assert!(store.only_look().await.is_ok()) });
const PICTURE: Ask = |store, _| {
    Box::pin(async move {
        let nobody = hallkeep_core::OrganizationId::new();
        assert_eq!(store.picture(nobody, &"0".repeat(64)).await, Ok(None));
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

const KEEP_REQUEST: Ask = |store, _| {
    Box::pin(async move {
        let request = PendingRequest {
            app: None,
            continue_at: "/oauth/continue".to_owned(),
            data: "{}".to_owned(),
        };
        let browser = made_up();
        let visitor = Visitor {
            browser,
            also: &[],
            from: SOMEWHERE,
            person: None,
        };
        let now = OffsetDateTime::now_utc();
        store.keep_request(visitor, &request, now).await.unwrap();
    })
};
const KEEP_STEP: Ask = |store, _| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        store
            .keep_step(made_up(), SOMEWHERE, "{}", now)
            .await
            .unwrap();
    })
};
const TAKE_STEP: Ask = |store, _| {
    Box::pin(async move {
        let now = OffsetDateTime::now_utc();
        assert_eq!(
            store.take_step(StepId::new(), made_up(), now).await,
            Ok(None)
        );
    })
};
const SETUP_LINK: Ask = |store, _| {
    let now = OffsetDateTime::now_utc();
    Box::pin(async move { assert_eq!(store.setup_link_works(made_up(), now).await, Ok(false)) })
};
const SET_UP: Ask = |store, _| {
    Box::pin(async move {
        let new = NewInstallation {
            issuer: "https://login.example.com".to_owned(),
            passkey_domain: "login.example.com".to_owned(),
            organization: "Other".to_owned(),
            person: PersonId::new(),
            name: "Somebody".to_owned(),
            address: "somebody@example.com".to_owned(),
            passkey: passkey(),
        };
        let now = OffsetDateTime::now_utc();
        assert_eq!(store.set_up(made_up(), &new, now).await, Ok(false));
    })
};
const RECOVERING: Ask = |store, _| {
    let now = OffsetDateTime::now_utc();
    Box::pin(async move {
        let found = store.recovering(made_up(), made_up(), now).await;
        assert_eq!(found, Ok(None));
    })
};
const NOBODYS: &str = "nobody@example.com";
const PASSWORD: Ask = |store, _| {
    Box::pin(async move {
        let kept = store.password_of(NOBODYS).await.unwrap();
        assert!(kept.person.is_none() && kept.hash.is_none());
    })
};
const PERSON_AT: Ask =
    |store, _| Box::pin(async move { assert_eq!(store.person_at(NOBODYS).await, Ok(None)) });
const FIRST_STEP: Ask = |store, _| {
    Box::pin(async move {
        let (id, now) = (Uuid::now_v7(), OffsetDateTime::now_utc());
        assert_eq!(store.first_step(id, made_up(), now).await, Ok(None));
        assert_eq!(store.take_first_step(id, made_up(), now).await, Ok(false));
    })
};
const KEEP_CODE: Ask = |store, _| {
    Box::pin(async move {
        let id = Uuid::now_v7();
        let code = MailedCode {
            id,
            browser: made_up(),
            address: NOBODYS.to_owned(),
            purpose: CodeFor::SignIn,
            person: None,
            app: None,
            account: None,
            sealed: vec![1],
        };
        let job = job(Work::SendCode {
            code: id,
            signs_up: false,
        });
        let now = OffsetDateTime::now_utc();
        store.keep_code(&code, &job, None, now).await.unwrap();
    })
};
const TRY_CODE: Ask = |store, _| {
    Box::pin(async move {
        let (id, now) = (Uuid::now_v7(), OffsetDateTime::now_utc());
        let tried = store.try_code(id, made_up(), CodeFor::SignIn, now).await;
        assert!(tried.unwrap().is_none());
        assert_eq!(store.use_code(id, now).await, Ok(None));
    })
};
const TAKES_PEOPLE: Ask = |store, known| {
    Box::pin(async move {
        // The one that anyone can know, and one that is made up.
        assert_eq!(store.takes_people(known.app).await, Ok(None));
        assert_eq!(store.takes_people(AppId::new()).await, Ok(None));
    })
};
const SHOWN: Ask = |store, _| {
    Box::pin(async move {
        let (now, id) = (OffsetDateTime::now_utc(), Uuid::now_v7());
        let browser = made_up();
        let code = ShownCode { id, browser };
        assert_eq!(store.code_to_sign_up_was_right(code, now).await, Ok(None));
        assert_eq!(
            store.may_sign_up(code, WantsInto::Unsaid, now).await,
            Ok(MaySignUp::Over)
        );
    })
};
const ASK_RECOVERY: Ask = |store, _| {
    Box::pin(async move {
        let job = job(Work::SendRecovery { started: None });
        store.ask_recovery(&job, None).await.unwrap();
    })
};
const REFUSED: Ask = |store, _| {
    Box::pin(async move {
        let why = SignInRefusal::PasskeyUnknown;
        store.sign_in_refused(None, why, "abc").await.unwrap();
    })
};
const JOIN: Ask = |store, _| {
    Box::pin(async move {
        let person = NewPerson {
            id: PersonId::new(),
            name: "Somebody".to_owned(),
            parts: Default::default(),
            means: NewMeans::Passkey(passkey()),
        };
        let now = OffsetDateTime::now_utc();
        let joined = store.join_as_new(made_up(), &person, now).await;
        assert_eq!(joined, Ok(Accepted::LinkOver));
    })
};
const PASSKEY: Ask = |store, _| {
    Box::pin(async move {
        let (person, made_up) = (PersonId::new(), made_up());
        let found = store.passkey(person, "login.example.com", &made_up).await;
        assert_eq!(found, Ok(None));
    })
};
const TRY: Ask = |store, known| {
    Box::pin(async move {
        for what in [Try::SignInBegun, Try::AppSecret] {
            let attempt = Attempt {
                what,
                about: None,
                from: SOMEWHERE,
                at: Some((known.owner, known.app)),
                session: Some(made_up()),
            };
            let now = OffsetDateTime::now_utc();
            assert_eq!(store.may_try(attempt, now).await, Ok(MayTry::Now));
            store.it_worked(attempt).await;
        }
    })
};

const SOMEWHERE: Option<CameFrom> = Some(CameFrom(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))));

fn job(work: Work) -> NewJob {
    let id = JobId::new();
    NewJob {
        id,
        whose: Whose::Nobody,
        app: None,
        key: id.to_string(),
        work,
        sealed: None,
    }
}

fn passkey() -> NewPasskey {
    NewPasskey {
        credential_id: made_up().to_vec(),
        credential: "{}".to_owned(),
        name: "First passkey".to_owned(),
    }
}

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
    ("saml::saml_apps", Together(&[SAML_APP])),
    ("saml::saml_apps_by_id", Together(&[SAML_APP_TO_OPEN])),
    (
        "saml::owners_of_saml_apps",
        Not("somebody's own page of apps"),
    ),
    ("saml_keys::keys_of", Together(&[SAML_KEYS])),
    ("saml::open_by_saml", Not("someone who was let in, in turn")),
    ("oidc::codes", Together(&[CODE, CODE_OF])),
    ("oidc::take_code", Together(&[CODE])),
    ("oidc::issue_code", Not("someone who was let in, in turn")),
    ("oidc::app_sessions", Together(&[SIGN_IN])),
    ("tokens::refresh", Together(&[REFRESH])),
    ("tokens::refresh_rows", Together(&[REFRESH_TOKEN, REFRESH])),
    (
        "explain::last_came",
        Not("someone who may ask why, about an app of their organization, in turn"),
    ),
    (
        "explain::last_answered",
        Not("someone who may ask why, about an app of their organization, in turn"),
    ),
    ("tokens::forget_salts", Not("the program itself")),
    ("sessions::to_sign_out", Together(&[SIGN_OUT])),
    (
        "sessions::start_session_after",
        Not("someone whose passkey was good"),
    ),
    ("jobs::take_jobs", Not("the program itself")),
    ("jobs::take_letters", Not("the program itself")),
    ("jobs::letters_done", Not("the program itself")),
    ("jobs::told_now", Not("the program itself")),
    ("jobs::job_done", Not("the program itself")),
    ("jobs::job_failed", Not("the program itself")),
    ("jobs::note_given_up", Not("the program itself")),
    ("jobs::hold_job", Not("the program itself")),
    ("leave_dates::due_to_leave", Not("the program itself")),
    ("leave_dates::end_who_is_due", Not("the program itself")),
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
    ("invitations::holder", Together(&[INVITATION])),
    ("invitations::new_person", After(&[Try::Link], &[JOIN])),
    (
        "customers::asked_at_sign_up",
        Not("someone who is signed in, in turn"),
    ),
    (
        "customers::had_app_before",
        Not("someone who has shown that an address is theirs"),
    ),
    (
        "customers::keeps_out",
        Not("someone who is signed in, in turn"),
    ),
    (
        "customers::made_most",
        Not("someone who is signed in, or has shown that an address is theirs"),
    ),
    (
        "customers::sign_up",
        Not("someone who has shown that an address is theirs"),
    ),
    (
        "customers::brought_by",
        Not("someone who has shown that an address is theirs"),
    ),
    (
        "customers::app_of_a_customer",
        Not("someone who has shown that an address is theirs"),
    ),
    (
        "customers::invited_to_customers",
        Not("someone who has shown that an address is theirs"),
    ),
    (
        "customers::takes_shown",
        Not("someone whose digits were right"),
    ),
    ("domains::domains_due", Not("the machine itself")),
    ("sign_ups::who_takes_people", Together(&[TAKES_PEOPLE])),
    ("sign_ups::as_who_they_are", Not("someone who is signed in")),
    ("sign_ups::joins_by_domain", Not("someone who is signed in")),
    (
        "sign_ups::lets_in",
        Not("someone who has shown that an address is theirs"),
    ),
    (
        "customers::app_by_domain",
        Not("someone who has shown that an address is theirs"),
    ),
    (
        "sign_ups::code_to_sign_up_was_right",
        After(&[Try::EmailCode], &[SHOWN]),
    ),
    (
        "sign_ups::may_make_own",
        Not("someone who has shown that an address is theirs"),
    ),
    ("sign_ups::may_sign_up", After(&[Try::EmailCode], &[SHOWN])),
    (
        "customers::new_customer",
        Not("whoever manages the app, or signs up to it"),
    ),
    (
        "invitations::let_go",
        Not("someone who joins by a link that works"),
    ),
    (
        "invitations::takes_in_new",
        Not("someone who joins by a link that works"),
    ),
    (
        "invitations::take_back",
        Not("someone who joins by a link that works, and the machine itself"),
    ),
    ("looks::apps_shown", Together(&[APP_SHOWN])),
    ("looks::only_looks", Together(&[ONLY_LOOK])),
    ("looks::pictures", Together(&[PICTURE])),
    ("mail::mail_server_of", Not("the program itself")),
    ("people::create_organization", Not("the machine itself")),
    ("people::vouch", Not("the machine itself")),
    ("ending::ended_organizations", Not("the machine itself")),
    ("ending::bring_back", Not("the machine itself")),
    ("ending::who_may_be_two_people", Not("the machine itself")),
    ("ending::remove_ended_within", Not("the program itself")),
    ("ending::remove_one", Not("the program itself")),
    (
        "connected::who_else_is_connected",
        Not("the machine itself"),
    ),
    ("lost_keys::lost_sealed", Not("the machine itself")),
    ("lost_keys::go", Not("the machine itself")),
    ("lost_keys::second_steps_of", Not("the machine itself")),
    (
        "lost_keys::take_out_signing_keys",
        Not("the machine itself"),
    ),
    ("restored::restored", Not("the machine itself")),
    ("restored::end_what_came_back", Not("the machine itself")),
    (
        "restored::end_what_was_under_way",
        Not("the machine itself"),
    ),
    ("restored::end_signing_keys", Not("the machine itself")),
    ("moving::bring", Not("the machine itself")),
    ("moving::end_unused_passwords", Not("the program itself")),
    ("moving::who_has_shown_theirs", Not("the machine itself")),
    ("people::record_of", Not("the machine itself")),
    ("people::take_back_address", Not("the machine itself")),
    (
        "outside_answers::saml_waits",
        After(&[Try::SignInBegun], &[SAML_WAITS]),
    ),
    (
        "outside_answers::keep_saml_answer",
        After(&[Try::SignInBegun], &[KEEP_SAML_ANSWER]),
    ),
    (
        "outside_answers::saml_answer",
        After(&[Try::SignInBegun], &[SAML_ANSWER]),
    ),
    (
        "outside_answers::saml_begun",
        After(&[Try::SignInBegun], &[SAML_BEGUN]),
    ),
    (
        "outside_answers::take_saml_answer",
        After(&[Try::SignInBegun], &[TAKE_SAML_ANSWER]),
    ),
    (
        "outside_settings::begin_try",
        Not("an owner or an admin who is signed in"),
    ),
    (
        "outside_people::begin_sign_in",
        After(
            &[Try::SignInBegun],
            &[BEGIN_OUTSIDE_SIGN_IN, BEGIN_SAML_SIGN_IN],
        ),
    ),
    ("outside_people::buttons", Together(&[OUTSIDE_BUTTONS])),
    (
        "outside_people::connect_account",
        Not("someone who showed just now who they are"),
    ),
    (
        "outside_people::keep_unknown_account",
        After(&[Try::SignInBegun], &[KEEP_UNKNOWN_ACCOUNT]),
    ),
    (
        "outside_people::outside_way",
        After(&[Try::SignInBegun], &[OUTSIDE_WAY]),
    ),
    (
        "outside_people::person_of_account",
        After(&[Try::SignInBegun], &[PERSON_OF_ACCOUNT]),
    ),
    (
        "customer_logins::person_at_app",
        After(&[Try::SignInBegun], &[PERSON_AT_APP]),
    ),
    (
        "customer_logins::connect_at_customer",
        Not("someone who showed just now who they are"),
    ),
    (
        "customer_logins::uses_up",
        Not("someone who showed just now who they are, or that an address is theirs"),
    ),
    (
        "outside_people::take_outside_begun",
        After(&[Try::SignInBegun], &[TAKE_OUTSIDE_BEGUN]),
    ),
    (
        "outside_people::take_unknown_account",
        After(&[Try::SignInBegun], &[TAKE_UNKNOWN_ACCOUNT]),
    ),
    (
        "outside_people::unknown_account",
        After(&[Try::SignInBegun], &[UNKNOWN_ACCOUNT]),
    ),
    (
        "outside_new::digits_to_join_were_right",
        After(&[Try::EmailCode], &[JOIN_BY_ACCOUNT]),
    ),
    (
        "outside_new::brought_by_account",
        After(&[Try::EmailCode], &[JOIN_BY_ACCOUNT]),
    ),
    (
        "outside_new::joins_by_account",
        Not("someone who came with an account, and was looked at first"),
    ),
    (
        "outside_new::may_come_back",
        Not("someone whose account was somebody's who left, with a link that was looked at first"),
    ),
    (
        "outside_new::whose_account",
        Not("someone who came with an account that waits here"),
    ),
    ("waiting::requests", Together(&[REQUEST])),
    (
        "waiting::keep_request",
        After(&[Try::SignInBegun], &[KEEP_REQUEST]),
    ),
    (
        "waiting::take_request",
        Not("someone who is signed in and may read what is here"),
    ),
    (
        "waiting::keep_step",
        After(&[Try::PasskeyAsked, Try::Link], &[KEEP_STEP]),
    ),
    (
        "waiting::take_step",
        After(&[Try::PasskeyAnswered, Try::Link], &[TAKE_STEP]),
    ),
    ("signin::installation", Together(&[INSTALLATION])),
    ("signin::is_set_up", Together(&[IS_SET_UP])),
    (
        "signin::setup_link_works",
        After(&[Try::Link], &[SETUP_LINK]),
    ),
    ("signin::set_up", After(&[Try::Link], &[SET_UP])),
    (
        "signin::sign_in_refused",
        After(
            &[Try::PasskeyAnswered, Try::Password, Try::SecondStep],
            &[REFUSED, PASSKEY],
        ),
    ),
    ("means::password_of", After(&[Try::Password], &[PASSWORD])),
    ("means::person_at", After(&[Try::EmailCode], &[PERSON_AT])),
    (
        "means::keep_first_step",
        Not("someone whose password or code by mail was right"),
    ),
    (
        "means::first_step",
        After(&[Try::SecondStep], &[FIRST_STEP]),
    ),
    (
        "means::take_first_step",
        After(&[Try::SecondStep], &[FIRST_STEP]),
    ),
    (
        "means::keep_code",
        After(
            &[
                Try::EmailCodeSent,
                Try::SignUpFrom,
                Try::SignUpLetter,
                Try::SignUpOfApp,
            ],
            &[KEEP_CODE],
        ),
    ),
    ("means::try_code", After(&[Try::EmailCode], &[TRY_CODE])),
    ("means::use_code", After(&[Try::EmailCode], &[TRY_CODE])),
    (
        "means::ask_recovery",
        After(&[Try::RecoveryAsked], &[ASK_RECOVERY]),
    ),
    ("means::recovering", After(&[Try::Link], &[RECOVERING])),
    ("means::code_to_send", Not("the program itself")),
    ("means::to_recover", Not("the program itself")),
    (
        "means::stop_recovery",
        Not("someone who may start one, in turn"),
    ),
    ("means::add_link_to_send", Not("the program itself")),
    ("means::add_no_link", Not("the program itself")),
    ("signin::app_refused", Not("someone who is signed in")),
    ("signin::app_opens", Not("someone who is signed in")),
    ("signin::add_setup_link", Not("the machine itself")),
    ("signin::add_recovery_link", Not("the machine itself")),
    ("signin::remove_all", Not("the program itself")),
    ("signin::remove_kept_hosts", Not("the program itself")),
    ("audit::remove_old_entries", Not("the program itself")),
    ("audit::who_has_old", Not("the program itself")),
    ("audit::read_logs_further", Not("the program itself")),
    ("audit::read_told_before", Not("the program itself")),
    (
        "tries::count_together",
        Not("the counting: what comes at once is one. How much it reads: `TRY`"),
    ),
    (
        "tries::count",
        Not("the counting, after the count of the network"),
    ),
    (
        "tries::counts_with_all_own",
        Not("an admin of a customer, with each letter"),
    ),
    ("tries::put_right", Not("someone whose try was good")),
    ("tries::note_one", Not("the program itself")),
    ("manage::organizations", Not("the machine itself")),
    (
        "asking::with_verified",
        Not("someone who may read who asks for access, or the program itself"),
    ),
    (
        "previews::ask_for_preview",
        Not("someone who manages the app"),
    ),
    (
        "previews::only_shown",
        Not("someone who manages the app, or the program itself"),
    ),
    (
        "settling::or_used_by_an_address",
        Not("someone who manages the app, or the program itself"),
    ),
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
    let but = [
        "scope.rs",
        "strangers.rs",
        "walls.rs",
        "testing.rs",
        "ending/tests.rs",
    ];
    let there = in_all_files(&but, |file, text| {
        let names = asks_in(text).into_iter();
        names.map(|name| format!("{file}::{name}")).collect()
    });
    let mut said: Vec<_> = HELD.iter().map(|(name, _)| *name).collect();
    said.sort_unstable();
    assert_eq!(said, there);
}

async fn known(fixture: &Fixture) -> Known {
    let host = "SELECT host FROM front_checks WHERE app_id = ";
    let host = format!("{host}'{}'", fixture.a.app);
    Known {
        app: fixture.a.app,
        owner: fixture.a.organization,
        host: fixture.database.value(host).await,
    }
}

/// What strangers ask at one moment is a few questions, and not one for each of them.
#[tokio::test]
async fn what_strangers_ask_at_once_is_asked_together() {
    const AT_ONCE: u32 = 200;
    let fixture = Fixture::create().await;
    let known = known(&fixture).await;
    for (name, held) in HELD {
        let asks = match held {
            Together(asks) => asks,
            // Each of these holds, once a network has used it up.
            After(tries, _) => {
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

/// Postgres chooses how it finds something by how many rows it counted last, which can be long over:
/// none on the first day, and thousands on the next. A loop in a loop seems as good as any other way
/// then. It once read a table again for each row in it, and nobody could sign in meanwhile.
///
/// So whatever was counted, each question reads no more than a few times what is there. That is counted
/// here too, since time says more of the machine. What is found in one table to be changed there is an
/// array for this, `= ANY (ARRAY(SELECT ...))`, and no `IN`.
#[tokio::test]
async fn what_strangers_ask_reads_no_table_again_and_again() {
    const MANY: u32 = 3_000;
    let mut fixture = Fixture::create().await;
    let known = known(&fixture).await;
    let asks = HELD.iter().flat_map(|(name, held)| match held {
        Together(asks) | After(_, asks) => asks.iter().map(|ask| (*name, *ask)).collect(),
        Not(_) => Vec::new(),
    });
    let asks: Vec<_> = asks.chain([("tries::may_try", TRY)]).collect();
    // Rows, and pages of the tables and of the indexes. The first when there are few by now.
    let counted = [(200_000, 10_000, 2_000), (0, 0, 2), (0, 500, 200)];
    for (rows, pages, of_indexes) in counted {
        if rows == 0 && pages == 0 {
            fixture.fill_all(MANY).await;
        }
        fixture.count_as(rows, pages, of_indexes).await;
        // What it reads to open the store again and to count.
        let before = fixture.all_read().await;
        let beside = fixture.all_read().await - before;
        for (name, ask) in &asks {
            let before = fixture.all_read().await;
            ask(fixture.store.clone(), known.clone()).await;
            let read = fixture.all_read().await - before - beside;
            assert!(
                read < 10 * MANY as usize,
                "{name} reads {read}, where Postgres counted {rows} rows on {pages} pages"
            );
        }
    }
}
