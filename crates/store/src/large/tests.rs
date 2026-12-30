//! What the calls that are made most often read and take on a large database, for `scripts/large`, which makes
//! one. It runs by itself alone, and prints a line for each call.
//!
//! Each is made as the program makes it, behind the walls. The rows are those that Postgres says it went
//! through (`auto_explain`), also in the triggers and the functions of the walls. They are the same on every
//! machine, which the times are not.

use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use hallkeep_core::*;
use serde_json::Value;
use sqlx::postgres::PgPool;
use sqlx::{AssertSqlSafe, Executor, FromRow};
use time::{Duration, OffsetDateTime};
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::{Layer, Registry};
use uuid::Uuid;

use crate::{Store, testing};

const TIMES: u8 = 9;
/// What Postgres told of its plans.
static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Notices;

impl<S: tracing::Subscriber> Layer<S> for Notices {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        struct Message(String);
        impl Visit for Message {
            fn record_str(&mut self, field: &Field, value: &str) {
                if field.name() == "message" {
                    value.clone_into(&mut self.0);
                }
            }
            fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        if event.metadata().target() == "sqlx::postgres::notice" {
            let mut message = Message(String::new());
            event.record(&mut message);
            TOLD.lock().unwrap().push(message.0);
        }
    }
}

/// What was gone through in one statement.
struct Read {
    rows: f64,
    /// Where most of them were, and how.
    most: (f64, String),
    sql: String,
}

fn read_in(plan: &Value, all: &mut Read) {
    let number = |name: &str| plan[name].as_f64().unwrap_or_default();
    let kind = plan["Node Type"].as_str().unwrap_or_default();
    // The rows that a bitmap finds are counted where they are fetched, and a subquery's in itself.
    if kind.contains("Scan") && !["Bitmap Index Scan", "Subquery Scan"].contains(&kind) {
        let each = number("Actual Rows")
            + number("Rows Removed by Filter")
            + number("Rows Removed by Index Recheck");
        let rows = each * number("Actual Loops");
        all.rows += rows;
        if rows > all.most.0 {
            let of = ["Relation Name", "Function Name", "CTE Name"];
            let of = of
                .iter()
                .find_map(|name| plan[name].as_str())
                .unwrap_or_default();
            let index = plan["Index Name"]
                .as_str()
                .map(|name| format!(" by {name}"))
                .unwrap_or_default();
            all.most = (
                rows,
                format!("{kind} on {of}{index}, {} times", number("Actual Loops")),
            );
        }
    }
    let joined = number("Rows Removed by Join Filter") * number("Actual Loops");
    if joined > all.most.0 {
        all.most = (joined, format!("{kind} comparing rows"));
    }
    all.rows += joined;
    for inner in plan["Plans"].as_array().into_iter().flatten() {
        read_in(inner, all);
    }
}

fn read_by(told: &str) -> Option<Read> {
    let (_, plan) = told.split_once("plan:")?;
    let plan: Value = serde_json::from_str(plan).ok()?;
    let sql = plan["Query Text"].as_str().unwrap_or_default();
    let mut read = Read {
        rows: 0.0,
        most: (0.0, String::new()),
        sql: sql.split_whitespace().collect::<Vec<_>>().join(" "),
    };
    read_in(&plan["Plan"], &mut read);
    Some(read)
}

/// Whom and what the calls are about, looked up in the database as it is.
#[derive(Clone, FromRow)]
struct There {
    big: Uuid,
    /// Belongs to 300 organizations, and owns the big one.
    first: Uuid,
    /// Like most there.
    one: Uuid,
    member: Uuid,
    address: String,
    app: Uuid,
    client_id: String,
    /// The one that is open to 2,000 organizations, and somebody of another one than its own.
    shared_app: Uuid,
    shared_owner: Uuid,
    served: Uuid,
    everyone: Uuid,
    host: String,
    front_cookie: Vec<u8>,
    front_session: Uuid,
    front_person: Uuid,
    reference: String,
    keys: Vec<Vec<u8>>,
    middle_name: String,
    middle_address: String,
    middle_id: Uuid,
}

const THERE: &str = "SELECT o.id AS big, me.person_id AS first, a.person_id AS one,
        a.membership_id AS member, m.address::text, a.app_id AS app, c.client_id, s.app_id AS shared_app,
        s.organization_id AS shared_owner, s.person_id AS served, g.id AS everyone,
        ARRAY(SELECT hash::bytea FROM hallkeep.keys k WHERE k.organization_id = o.id ORDER BY k.id LIMIT 20) AS keys, f.*, l.*, mid.*
    FROM hallkeep.organizations o
    JOIN hallkeep.membership_roles h ON h.organization_id = o.id
    JOIN hallkeep.roles r ON r.id = h.role_id AND r.key = 'owner'
    JOIN hallkeep.memberships me ON me.id = h.membership_id
    JOIN hallkeep.groups g ON g.organization_id = o.id AND g.name = 'everyone'
    CROSS JOIN LATERAL (SELECT * FROM hallkeep.admissions a WHERE a.organization_id = o.id AND a.person_id <> me.person_id
        AND EXISTS (SELECT FROM hallkeep.oidc_connections c WHERE c.app_id = a.app_id AND c.organization_id = o.id)
        AND NOT EXISTS (SELECT FROM hallkeep.people p WHERE p.id = a.person_id AND p.disabled_at IS NOT NULL)
        ORDER BY a.id OFFSET 40 LIMIT 1) a
    JOIN hallkeep.memberships m ON m.id = a.membership_id
    JOIN hallkeep.oidc_connections c ON c.app_id = a.app_id
    CROSS JOIN LATERAL (SELECT s.person_id, s.app_id, b.organization_id FROM hallkeep.apps b
        JOIN hallkeep.organizations w ON w.id = b.organization_id AND w.name = 'org-2'
        JOIN hallkeep.admissions s ON s.app_id = b.id AND s.organization_id <> w.id
        WHERE b.name = 'app-1' AND s.person_id <> me.person_id
            AND NOT EXISTS (SELECT FROM hallkeep.people p WHERE p.id = s.person_id AND p.disabled_at IS NOT NULL)
        ORDER BY s.id LIMIT 1) s
    CROSS JOIN LATERAL (SELECT f.host, f.cookie_hash::bytea AS front_cookie, f.app_session_id AS front_session,
            f.person_id AS front_person
        FROM hallkeep.front_sessions f JOIN hallkeep.app_sessions w ON w.id = f.app_session_id
        JOIN hallkeep.session_presence p ON p.session_id = w.session_id AND p.organization_id = w.organization_id
        WHERE w.ended_at IS NULL ORDER BY p.last_seen_at DESC LIMIT 1) f
    CROSS JOIN LATERAL (SELECT reference FROM hallkeep.audit_log l WHERE l.organization_id = o.id
        AND reference IS NOT NULL ORDER BY at LIMIT 1) l
    CROSS JOIN LATERAL (SELECT name_key AS middle_name, address_key AS middle_address, id AS middle_id
        FROM hallkeep.memberships n WHERE n.organization_id = o.id ORDER BY name_key, address_key, id
        OFFSET (SELECT count(*) / 2 FROM hallkeep.memberships n WHERE n.organization_id = o.id) LIMIT 1) mid
    WHERE o.name = 'org-1'";

/// The same, with what has to be there before a call and is not part of it.
#[derive(Clone)]
struct Ready {
    there: There,
    now: OffsetDateTime,
    cookie: [u8; 32],
    first: Session,
    one: Session,
    served: Session,
    codes: Vec<[u8; 32]>,
    /// Refresh tokens that work, each with its app and the organization that owns that.
    tokens: Vec<(Vec<u8>, Uuid, Uuid)>,
    /// People, grants and groups that something is done to once.
    leaving: Vec<Uuid>,
    grants: Vec<Uuid>,
    groups: Vec<Uuid>,
}

async fn get_ready(store: &Store, admin: &PgPool) -> Ready {
    let there: There = sqlx::query_as(THERE).fetch_one(admin).await.unwrap();
    let now = OffsetDateTime::now_utc();
    let begin = async |person: Uuid| {
        let cookie = hash("cookie", 0);
        let start = store.start_session(
            PersonId::from_uuid(person),
            SignedInBy::Passkey,
            cookie,
            now,
        );
        start.await.unwrap().unwrap();
        (cookie, store.session(cookie, now).await.unwrap().unwrap())
    };
    let (_, first) = begin(there.first).await;
    let (cookie, one) = begin(there.one).await;
    let (_, served) = begin(there.served).await;
    let mut codes = Vec::new();
    for i in 0..=TIMES {
        let code = hash("code", i);
        let granted = granted(store, &one, there.app, now).await.unwrap();
        store
            .issue_code(granted, &new_code(code, now), now)
            .await
            .unwrap();
        codes.push(code);
    }
    let tokens = "SELECT t.hash::bytea, t.app_id, a.organization_id FROM hallkeep.refresh_tokens t
        JOIN hallkeep.app_sessions s ON s.id = t.app_session_id JOIN hallkeep.apps a ON a.id = t.app_id
        JOIN hallkeep.people p ON p.id = t.person_id
        WHERE t.used_at IS NULL AND t.revoked_at IS NULL AND s.ended_at IS NULL AND p.disabled_at IS NULL
        ORDER BY s.created_at DESC, t.hash LIMIT 20";
    let some = async |sql: &str| {
        let sql = sqlx::query_scalar(AssertSqlSafe(
            sql.replace("$1", &format!("'{}'", there.big)),
        ));
        sql.fetch_all(admin).await.unwrap()
    };
    Ready {
        tokens: sqlx::query_as(tokens).fetch_all(admin).await.unwrap(),
        leaving: some(
            "SELECT membership_id FROM hallkeep.group_members WHERE organization_id = $1
            GROUP BY 1 ORDER BY count(*) DESC, membership_id OFFSET 3 LIMIT 20",
        )
        .await,
        grants: some(
            "SELECT a.id FROM hallkeep.access a JOIN hallkeep.groups g ON g.id = a.group_id
            WHERE a.organization_id = $1 AND g.name = 'everyone' ORDER BY a.id DESC LIMIT 20",
        )
        .await,
        groups: some(
            "SELECT id FROM hallkeep.groups WHERE organization_id = $1 AND name <> 'everyone'
            ORDER BY id LIMIT 20",
        )
        .await,
        there,
        now,
        cookie,
        first,
        one,
        served,
        codes,
    }
}

async fn granted(
    store: &Store,
    session: &Session,
    app: Uuid,
    now: OffsetDateTime,
) -> Result<Granted, String> {
    let decided = decide_access(
        store,
        session.person,
        AppId::from_uuid(app),
        None,
        session.id,
        now,
    )
    .await;
    match decided {
        Ok(Decision::Granted(granted)) => Ok(granted),
        other => Err(format!("{other:?}").chars().take(200).collect()),
    }
}

fn new_code(hash: [u8; 32], now: OffsetDateTime) -> NewCode {
    NewCode {
        may_ask: false,
        hash,
        expires_at: now + Duration::minutes(1),
        redirect_address: "https://app.example.com/callback".to_owned(),
        code_challenge: None,
        nonce: None,
        scopes: vec!["openid".to_owned(), "email".to_owned()],
        claims: ClaimsAsked {
            id_token: vec!["email".to_owned()],
            userinfo: Vec::new(),
        },
        answers: None,
    }
}

/// Something that no run before had.
fn hash(of: &str, i: u8) -> [u8; 32] {
    let text = format!("{of} {i} {}", Uuid::now_v7());
    let made = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, text.as_bytes());
    made.as_ref().try_into().unwrap()
}

/// The beginning of an answer, to see that it is the one that was meant, or why there is none.
fn short<T: fmt::Debug>(answer: crate::Result<T>) -> String {
    match answer {
        Ok(answer) => format!("{answer:?}").chars().take(90).collect(),
        Err(error) => format!("ERROR {}: {error}", error.code()),
    }
}

fn listed<T>(answer: crate::Result<Listed<T>>) -> String {
    short(answer.map(|found| (found.items.len(), found.more)))
}

fn sorted<T>(answer: crate::Result<Sorted<T>>) -> String {
    short(answer.map(|found| (found.items.len(), found.total)))
}

type Said = Pin<Box<dyn Future<Output = String>>>;

struct Case {
    name: &'static str,
    /// What changes something that is there once is timed once.
    times: u8,
    call: Box<dyn Fn(Store, u8) -> Said>,
}

fn calls(ready: &Ready) -> Vec<Case> {
    let mut all = Vec::new();
    macro_rules! case {
        ($times:expr, $name:literal, |$store:ident, $i:ident, $r:ident, $by:ident| $done:expr) => {
            let ready = ready.clone();
            all.push(Case {
                name: $name,
                times: $times,
                call: Box::new(move |$store: Store, $i: u8| {
                    let $r = ready.clone();
                    let $by = Acting::operator(OrganizationId::from_uuid($r.there.big));
                    Box::pin(async move {
                        let _ = (&$by, $i);
                        $done
                    })
                }),
            });
        };
    }
    macro_rules! people {
        ($name:literal, $filter:expr, $after:expr) => {
            case!(TIMES, $name, |store, i, r, by| {
                let after: fn(&There) -> Option<ByName> = $after;
                let filter: fn(&There) -> MemberFilter = $filter;
                sorted(
                    store
                        .people(
                            &by,
                            &filter(&r.there),
                            &Page {
                                after: after(&r.there),
                                limit: 50,
                            },
                        )
                        .await,
                )
            });
        };
    }
    macro_rules! entries {
        ($name:literal, |$r:ident| $filter:expr) => {
            case!(TIMES, $name, |store, i, $r, by| {
                listed(
                    store
                        .entries(
                            &by,
                            &$filter,
                            Page {
                                after: None,
                                limit: 50,
                            },
                        )
                        .await,
                )
            });
        };
    }

    // Signing in.
    case!(TIMES, "sign in: a try is counted", |store, i, r, by| short(
        store
            .may_try(
                Attempt {
                    what: Try::Password,
                    about: Some(r.there.address.as_bytes()),
                    from: Some(CameFrom([192, 0, 2, i].into())),
                    at: None,
                    session: None,
                },
                r.now
            )
            .await
    ));
    case!(
        TIMES,
        "sign in: password of an address",
        |store, i, r, by| {
            short(
                store
                    .password_of(&r.there.address)
                    .await
                    .map(|kept| kept.person.is_some()),
            )
        }
    );
    case!(TIMES, "sign in: password of nobody", |store, i, r, by| {
        short(
            store
                .password_of("nobody@example.com")
                .await
                .map(|kept| kept.person.is_some()),
        )
    });
    case!(TIMES, "sign in: passkeys of a person", |store, i, r, by| {
        short(
            store
                .passkey_ids(r.one.person, "login.example.com")
                .await
                .map(|all| all.len()),
        )
    });
    case!(TIMES, "sign in: a session begins", |store, i, r, by| {
        short(
            store
                .start_session(r.one.person, SignedInBy::Passkey, hash("one", i), r.now)
                .await,
        )
    });
    case!(
        TIMES,
        "sign in: a session begins, 300 organizations",
        |store, i, r, by| {
            short(
                store
                    .start_session(r.first.person, SignedInBy::Passkey, hash("first", i), r.now)
                    .await,
            )
        }
    );

    // Whoever is signed in opens an app.
    case!(TIMES, "session by its cookie", |store, i, r, by| {
        short(
            store
                .session(r.cookie, r.now)
                .await
                .map(|session| session.is_some()),
        )
    });
    case!(TIMES, "decide_access", |store, i, r, by| {
        granted(&store, &r.one, r.there.app, r.now)
            .await
            .map_or_else(|why| why, |_| "granted".to_owned())
    });
    case!(
        TIMES,
        "decide_access, 300 organizations",
        |store, i, r, by| {
            granted(&store, &r.first, r.there.app, r.now)
                .await
                .map_or_else(|why| why, |_| "granted".to_owned())
        }
    );
    case!(
        TIMES,
        "decide_access, app of 2,000 organizations",
        |store, i, r, by| {
            granted(&store, &r.served, r.there.shared_app, r.now)
                .await
                .map_or_else(|why| why, |_| "granted".to_owned())
        }
    );
    case!(
        TIMES,
        "open an app: app by its client id",
        |store, i, r, by| {
            short(
                store
                    .connected_app(&r.there.client_id)
                    .await
                    .map(|app| app.is_some()),
            )
        }
    );
    case!(
        TIMES,
        "open an app: decide and give a code",
        |store, i, r, by| {
            match granted(&store, &r.one, r.there.app, r.now).await {
                Ok(granted) => short(
                    store
                        .issue_code(granted, &new_code(hash("new", i), r.now), r.now)
                        .await,
                ),
                Err(why) => why,
            }
        }
    );
    case!(TIMES, "open an app: code taken", |store, i, r, by| {
        let (app, owner) = (AppId::from_uuid(r.there.app), by.organization());
        short(
            store
                .take_code(app, owner, r.codes[usize::from(i)], r.now)
                .await,
        )
    });
    case!(TIMES, "refresh", |store, i, r, by| {
        let (token, app, owner) = &r.tokens[usize::from(i)];
        let token: [u8; 32] = token.as_slice().try_into().unwrap();
        let next = move |salt: &[u8; 32]| *salt;
        let owner = OrganizationId::from_uuid(*owner);
        short(
            store
                .refresh(
                    AppId::from_uuid(*app),
                    owner,
                    token,
                    next,
                    hash("salt", i),
                    r.now,
                )
                .await,
        )
    });
    case!(TIMES, "front check: each request", |store, i, r, by| {
        let cookie: [u8; 32] = r.there.front_cookie.as_slice().try_into().unwrap();
        let guarded = store.guarded(&r.there.host, Some(cookie)).await;
        let (person, session) = (
            PersonId::from_uuid(r.there.front_person),
            AppSessionId::from_uuid(r.there.front_session),
        );
        let there = decide_while_there(&store, person, session, r.now).await;
        format!(
            "{} {}",
            short(guarded.map(|found| found.map(|(_, session)| session.is_some()))),
            short(there.map(|one| one.map(|_| "there").map_err(|no| no.reason)))
        )
    });

    case!(TIMES, "a request with an agent's key", |store, i, r, by| {
        let key: [u8; 32] = r.there.keys[usize::from(i)].as_slice().try_into().unwrap();
        // The second time as every later one: the program knows whose it is.
        let _ = store.key_row(key).await;
        short(store.key_row(key).await.map(|found| found.is_some()))
    });

    // Pages for a person.
    case!(TIMES, "home", |store, i, r, by| short(
        store.home(&r.one).await.map(|home| home.apps.len())
    ));
    case!(TIMES, "home, 300 organizations", |store, i, r, by| short(
        store.home(&r.first).await.map(|home| home.apps.len())
    ));
    case!(TIMES, "own sessions", |store, i, r, by| short(
        store.own_sessions(r.one.person, r.now).await
    ));
    case!(
        TIMES,
        "own sessions of somebody with many",
        |store, i, r, by| short(store.own_sessions(r.first.person, r.now).await)
    );

    // Lists in the console.
    people!("people: first page", |_| MemberFilter::default(), |_| None);
    people!(
        "people: page in the middle",
        |_| MemberFilter::default(),
        |there| Some(ByName {
            name: there.middle_name.clone(),
            address: there.middle_address.clone(),
            id: there.middle_id,
        })
    );
    people!(
        "people: a name",
        |_| MemberFilter {
            search: Some(Words(vec!["ana".to_owned(), "duarte".to_owned()])),
            ..MemberFilter::default()
        },
        |_| None
    );
    people!(
        "people: one letter",
        |_| MemberFilter {
            search: Some(Words(vec!["a".to_owned()])),
            ..MemberFilter::default()
        },
        |_| None
    );
    people!(
        "people: nobody of that name",
        |_| MemberFilter {
            search: Some(Words(vec!["qqq".to_owned()])),
            ..MemberFilter::default()
        },
        |_| None
    );
    people!(
        "people: by address",
        |there| MemberFilter {
            address: Some(there.address.clone()),
            ..MemberFilter::default()
        },
        |_| None
    );
    people!(
        "people: of a group of everybody",
        |there| MemberFilter {
            group: Some(GroupId::from_uuid(there.everyone)),
            ..MemberFilter::default()
        },
        |_| None
    );
    people!(
        "people: the owners",
        |_| MemberFilter {
            role: Some(Role::Owner),
            ..MemberFilter::default()
        },
        |_| None
    );
    people!(
        "people: those who are members",
        |_| MemberFilter {
            role: Some(Role::Member),
            ..MemberFilter::default()
        },
        |_| None
    );
    case!(TIMES, "a person", |store, i, r, by| short(
        store
            .person(&by, MembershipId::from_uuid(r.there.member))
            .await
            .map(|_| "found")
    ));
    case!(
        TIMES,
        "a person, with what is known of them",
        |store, i, r, by| short(
            store
                .person_known(&by, MembershipId::from_uuid(r.there.member), r.now)
                .await
                .map(|_| "found")
        )
    );
    case!(TIMES, "what somebody can open", |store, i, r, by| listed(
        store
            .what_opens(
                &by,
                MembershipId::from_uuid(r.there.member),
                &OpeningFilter::default(),
                Page {
                    after: None,
                    limit: 50
                },
                r.now
            )
            .await
    ));
    case!(
        TIMES,
        "who can open an app of everybody",
        |store, i, r, by| listed(
            store
                .who_can_open(
                    &by,
                    &Ref::Name("app-1".to_owned()),
                    &OpeningFilter::default(),
                    Page {
                        after: None,
                        limit: 50
                    },
                    r.now
                )
                .await
        )
    );
    case!(
        TIMES,
        "who cannot open an app of everybody",
        |store, i, r, by| listed(
            store
                .who_can_open(
                    &by,
                    &Ref::Name("app-1".to_owned()),
                    &OpeningFilter {
                        opens: Some(false),
                        ..OpeningFilter::default()
                    },
                    Page {
                        after: None,
                        limit: 50
                    },
                    r.now
                )
                .await
        )
    );
    case!(TIMES, "groups: first page", |store, i, r, by| listed(
        store
            .groups(
                &by,
                None,
                Page {
                    after: None,
                    limit: 50
                }
            )
            .await
    ));
    case!(TIMES, "apps: first page", |store, i, r, by| listed(
        store
            .apps(
                &by,
                None,
                None,
                Page {
                    after: None,
                    limit: 50
                }
            )
            .await
    ));
    case!(TIMES, "apps: a name", |store, i, r, by| listed(
        store
            .apps(
                &by,
                Some(&Words(vec!["app-29".to_owned()])),
                None,
                Page {
                    after: None,
                    limit: 50
                }
            )
            .await
    ));
    case!(
        TIMES,
        "apps: how sign-ins to them went",
        |store, i, r, by| {
            let apps = store
                .apps(
                    &by,
                    None,
                    None,
                    Page {
                        after: None,
                        limit: 50,
                    },
                )
                .await
                .unwrap();
            let ids: Vec<AppId> = apps.items.iter().map(|app| app.id).collect();
            short(
                store
                    .app_standings(&by, &ids, r.now)
                    .await
                    .map(|all| all.len()),
            )
        }
    );
    case!(
        TIMES,
        "app served to 2,000: first page",
        |store, i, r, by| {
            let by = Acting::operator(OrganizationId::from_uuid(r.there.shared_owner));
            listed(
                store
                    .served(
                        &by,
                        &Ref::Id(AppId::from_uuid(r.there.shared_app)),
                        Page {
                            after: None,
                            limit: 50,
                        },
                    )
                    .await,
            )
        }
    );
    case!(TIMES, "access: first page", |store, i, r, by| listed(
        store
            .grants(
                &by,
                &GrantFilter::default(),
                Page {
                    after: None,
                    limit: 50
                }
            )
            .await
    ));
    case!(TIMES, "access: of an app", |store, i, r, by| listed(
        store
            .grants(
                &by,
                &GrantFilter {
                    app: Some(AppId::from_uuid(r.there.app)),
                    ..GrantFilter::default()
                },
                Page {
                    after: None,
                    limit: 50
                }
            )
            .await
    ));
    case!(TIMES, "invitations: first page", |store, i, r, by| sorted(
        store
            .invitations(
                &by,
                &InvitationFilter::default(),
                &Page {
                    after: None,
                    limit: 50
                },
                r.now
            )
            .await
    ));
    case!(TIMES, "access requests: first page", |store, i, r, by| {
        listed(
            store
                .access_requests(
                    &by,
                    &AccessRequestFilter::default(),
                    Page {
                        after: None,
                        limit: 50,
                    },
                    r.now,
                )
                .await,
        )
    });
    case!(TIMES, "what waits for a yes", |store, i, r, by| listed(
        store
            .approvals(
                &by,
                ApprovalFilter::default(),
                Page {
                    after: None,
                    limit: 50
                },
                r.now
            )
            .await
    ));
    case!(TIMES, "agents: first page", |store, i, r, by| sorted(
        store
            .agents(
                &by,
                &AgentFilter::default(),
                &Page {
                    after: None,
                    limit: 50
                },
                r.now
            )
            .await
    ));
    case!(TIMES, "keys: first page", |store, i, r, by| listed(
        store
            .keys(
                &by,
                Page {
                    after: None,
                    limit: 50
                }
            )
            .await
    ));
    entries!("log: first page", |r| EntryFilter::default());
    entries!("log: of a kind", |r| EntryFilter {
        kind: Some("app_refused".to_owned()),
        ..EntryFilter::default()
    });
    entries!("log: of a kind that there is none of", |r| EntryFilter {
        kind: Some("app_removed".to_owned()),
        ..EntryFilter::default()
    });
    entries!("log: about a person", |r| EntryFilter {
        about: Some(r.there.member),
        ..EntryFilter::default()
    });
    entries!("log: about an app", |r| EntryFilter {
        about: Some(r.there.app),
        ..EntryFilter::default()
    });
    entries!("log: about a group and a person", |r| EntryFilter {
        about: Some(r.there.everyone),
        also_about: Some(r.there.member),
        ..EntryFilter::default()
    });
    entries!("log: about an app by a person", |r| EntryFilter {
        about: Some(r.there.app),
        actor: Some(r.there.member),
        ..EntryFilter::default()
    });
    entries!("log: about an app of a kind that there is none of", |r| {
        EntryFilter {
            about: Some(r.there.app),
            kind: Some("app_removed".to_owned()),
            ..EntryFilter::default()
        }
    });
    entries!("log: by a reference", |r| EntryFilter {
        reference: Some(r.there.reference.clone()),
        ..EntryFilter::default()
    });
    entries!("log: 200 days ago", |r| EntryFilter {
        until: Some(r.now - Duration::days(200)),
        ..EntryFilter::default()
    });
    case!(TIMES, "why somebody did not get in", |store, i, r, by| {
        short(
            store
                .sign_in_of(
                    &by,
                    MembershipId::from_uuid(r.there.member),
                    &Ref::Id(AppId::from_uuid(r.there.app)),
                    r.now,
                )
                .await
                .map(|_| "found"),
        )
    });

    // Changes, and what is reckoned for them.
    case!(
        TIMES,
        "rules: whom a second step touches",
        |store, i, r, by| short(
            store
                .weigh_rules(
                    &by,
                    None,
                    &RulesChange {
                        second_step: Some(true),
                        ..RulesChange::default()
                    },
                    r.now
                )
                .await
        )
    );
    case!(
        3,
        "the whole organization, for a file",
        |store, i, r, by| short(
            store
                .setup(&by)
                .await
                .map(|setup| (setup.people.len(), setup.apps.len()))
        )
    );
    case!(
        3,
        "what goes with somebody who leaves",
        |store, i, r, by| short(
            store
                .before_leaving(&by, MembershipId::from_uuid(r.leaving[0]), r.now)
                .await
                .map(|_| "told")
        )
    );
    case!(5, "somebody leaves", |store, i, r, by| short(
        store
            .end_membership(
                &by,
                MembershipId::from_uuid(r.leaving[(1 + usize::from(i)) % r.leaving.len()]),
                r.now
            )
            .await
            .map(|_| "ended")
    ));
    case!(
        5,
        "an app is taken from everybody",
        |store, i, r, by| short(
            store
                .remove_grant(
                    &by,
                    AccessId::from_uuid(r.grants[usize::from(i) % r.grants.len()])
                )
                .await
                .map(|_| "taken")
        )
    );
    case!(5, "an app is given to a group", |store, i, r, by| short(
        store
            .grant(
                &by,
                &Ref::Name(format!("app-{}", 3 + 5 * (i / 9))),
                &Holder::Group(Ref::Id(GroupId::from_uuid(
                    r.groups[usize::from(i) % r.groups.len()]
                ))),
                None,
                None,
                r.now
            )
            .await
            .map(|_| "given")
    ));
    case!(5, "a group is removed", |store, i, r, by| short(
        store
            .remove_group(
                &by,
                &Ref::Id(GroupId::from_uuid(
                    r.groups[(10 + usize::from(i)) % r.groups.len()]
                ))
            )
            .await
            .map(|_| "removed")
    ));

    // What the program does by itself. The first time there is something to do, and then nothing.
    case!(TIMES, "work that waits", |store, i, r, by| short(
        store
            .take_jobs(&Doing::default(), OffsetDateTime::now_utc())
            .await
            .map(|all| all.len())
    ));
    case!(1, "sweep: what is over, first", |store, i, r, by| short(
        store.remove_expired().await
    ));
    case!(3, "sweep: what is over, again", |store, i, r, by| short(
        store.remove_expired().await
    ));
    case!(1, "sweep: the log, first", |store, i, r, by| short(
        store.remove_old_entries().await
    ));
    case!(1, "sweep: the log, again", |store, i, r, by| short(
        store.remove_old_entries().await
    ));
    case!(1, "sweep: the log read further", |store, i, r, by| short(
        store.read_logs_further().await
    ));
    case!(3, "sweep: salts", |store, i, r, by| short(
        store.forget_salts(r.now).await
    ));
    all
}

async fn plans(admin: &PgPool, on: bool) {
    // The statements of the triggers and of the walls' functions are told by themselves.
    let settings = [
        ("session_preload_libraries", "'auto_explain'"),
        ("auto_explain.log_min_duration", "0"),
        ("auto_explain.log_analyze", "on"),
        ("auto_explain.log_timing", "off"),
        ("auto_explain.log_nested_statements", "on"),
        ("auto_explain.log_format", "'json'"),
        ("auto_explain.log_level", "'notice'"),
    ];
    let name: String = sqlx::query_scalar("SELECT current_database()::text")
        .fetch_one(admin)
        .await
        .unwrap();
    for (setting, value) in settings {
        let sql = if on {
            format!("ALTER DATABASE \"{name}\" SET {setting} = {value}")
        } else {
            format!("ALTER DATABASE \"{name}\" RESET {setting}")
        };
        admin.execute(AssertSqlSafe(sql)).await.unwrap();
    }
}

/// `HALLKEEP_LARGE_DATABASE_URL` is a superuser's, for the settings that show the plans.
#[tokio::test]
#[ignore = "scripts/large runs it, on a database that it makes"]
async fn what_each_call_reads() {
    let url =
        std::env::var("HALLKEEP_LARGE_DATABASE_URL").expect("HALLKEEP_LARGE_DATABASE_URL is set");
    let only = std::env::var("HALLKEEP_LARGE_ONLY").unwrap_or_default();
    tracing::subscriber::set_global_default(Registry::default().with(Notices)).unwrap();
    let admin = PgPool::connect(&url).await.unwrap();
    plans(&admin, false).await;
    let store = testing::open(&url).await;
    let cases = calls(&get_ready(&store, &admin).await);
    plans(&admin, true).await;
    // Its connections are those that tell their plans.
    let telling = testing::open(&url).await;
    for case in cases.iter().filter(|case| case.name.contains(&only)) {
        let mut took = Vec::new();
        let mut answer = String::new();
        for i in 0..case.times {
            let begun = Instant::now();
            answer = (case.call)(store.clone(), i).await;
            took.push(begun.elapsed().as_secs_f64() * 1000.0);
        }
        let first = took[0];
        took.sort_by(f64::total_cmp);
        TOLD.lock().unwrap().clear();
        let told_too = (case.call)(telling.clone(), case.times).await;
        let told = std::mem::take(&mut *TOLD.lock().unwrap());
        let mut read: Vec<Read> = told.iter().filter_map(|told| read_by(told)).collect();
        let rows: f64 = read
            .iter()
            .map(|one| one.rows)
            .fold(0.0, |all, one| all + one);
        read.sort_by(|one, other| other.rows.total_cmp(&one.rows));
        let most = read.iter().take(2).map(|one| {
            let sql: String = one.sql.chars().take(160).collect();
            format!("{:.0} by {} of {sql}", one.rows, one.most.1)
        });
        let most = most.collect::<Vec<_>>().join("; ");
        // An error either time is told.
        let answer = if told_too.starts_with("ERROR") {
            told_too
        } else {
            answer
        };
        let (ms, statements) = (took[took.len() / 2], read.len());
        let known = [
            case.name.to_owned(),
            format!("{first:.1}"),
            format!("{ms:.1}"),
            format!("{rows:.0}"),
            format!("{statements}"),
            answer,
            most,
        ];
        println!(
            "{}",
            known.map(|one| one.replace(['\t', '\n'], " ")).join("\t")
        );
    }
    plans(&admin, false).await;
}

/// The longest of each statement, and how often it was made.
#[derive(Clone, Default)]
struct Longest(Arc<Mutex<BTreeMap<String, (f64, usize)>>>);

impl<S: tracing::Subscriber> Layer<S> for Longest {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        #[derive(Default)]
        struct Told {
            what: String,
            took: f64,
        }
        impl Visit for Told {
            fn record_str(&mut self, field: &Field, value: &str) {
                if field.name() == "summary" {
                    value.clone_into(&mut self.what);
                }
            }
            fn record_f64(&mut self, field: &Field, value: f64) {
                if field.name() == "elapsed_secs" {
                    self.took = value;
                }
            }
            fn record_debug(&mut self, _: &Field, _: &dyn fmt::Debug) {}
        }
        if event.metadata().target() == "sqlx::query" {
            let mut told = Told::default();
            event.record(&mut told);
            let mut all = self.0.lock().unwrap();
            let one = all.entry(told.what).or_default();
            *one = (one.0.max(told.took), one.1 + 1);
        }
    }
}

/// An organization with 100,000 people that ended long ago: all of it goes, and no portion comes near the 15 seconds
/// after which a statement is ended (refusal R53).
#[tokio::test]
#[ignore = "scripts/large runs it, on a database that it makes"]
async fn how_long_the_largest_takes_to_go() {
    let url =
        std::env::var("HALLKEEP_LARGE_DATABASE_URL").expect("HALLKEEP_LARGE_DATABASE_URL is set");
    let longest = Longest::default();
    tracing::subscriber::set_global_default(Registry::default().with(longest.clone())).unwrap();
    let admin = PgPool::connect(&url).await.unwrap();
    let find = "SELECT organization_id FROM hallkeep.memberships
        GROUP BY organization_id ORDER BY count(*) DESC LIMIT 1";
    let largest: Uuid = sqlx::query_scalar(find).fetch_one(&admin).await.unwrap();
    // Each was changed by another, for which Postgres looks with each that goes.
    let more = format!(
        "SET search_path = hallkeep; SET session_replication_role = replica;
        INSERT INTO people (id, name)
            SELECT md5('more ' || n)::uuid, 'Person ' || n FROM generate_series(1, 100000
                - (SELECT count(*) FROM memberships WHERE organization_id = '{largest}')) n;
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT gen_random_uuid(), '{largest}', id, name, 'more-' || id || '@example.com' FROM people p
            WHERE id IN (SELECT md5('more ' || n)::uuid FROM generate_series(1, 100000) n);
        WITH each AS (SELECT id, lag(id) OVER (ORDER BY id) AS before FROM memberships
            WHERE organization_id = '{largest}')
        UPDATE memberships m SET changed_at = now(), changed_by_agent = NULL, changed_by_membership = each.before
            FROM each WHERE each.id = m.id;
        ANALYZE"
    );
    admin.execute(AssertSqlSafe(more)).await.unwrap();
    let store = testing::open(&url).await;
    let organization = OrganizationId::from_uuid(largest);
    let by = Acting::operator(organization);
    let named = store.settings(&by).await.unwrap().organization;
    let begun = Instant::now();
    store.end_organization(&by, &named.name).await.unwrap();
    println!("ended in {:.1} s", begun.elapsed().as_secs_f64());
    let ago = "SET session_replication_role = replica; UPDATE hallkeep.organization_ends
        SET ended_at = now() - interval '31 days' WHERE taken_back_at IS NULL";
    admin.execute(ago).await.unwrap();
    longest.0.lock().unwrap().clear();
    let mut gone = Vec::new();
    for go in 1..=10 {
        let begun = Instant::now();
        gone = store.remove_ended().await.unwrap();
        println!("go {go}: {:.0} s", begun.elapsed().as_secs_f64());
        if !gone.is_empty() {
            break;
        }
    }
    let mut all: Vec<_> = longest.0.lock().unwrap().clone().into_iter().collect();
    all.sort_by(|(_, one), (_, next)| next.0.total_cmp(&one.0));
    for (what, (took, times)) in all.iter().take(8) {
        println!("at most {took:.1} s, {times} times: {what}");
    }
    assert_eq!(gone, [organization]);
    // Saving waits for the disk, and nothing ends that.
    let slowest = all.iter().find(|(what, _)| what != "COMMIT").unwrap();
    assert!(slowest.1.0 < 10.0, "a slower server would end {slowest:?}");
}
