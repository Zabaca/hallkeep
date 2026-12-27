//! Against a server that is broken or means harm.

use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::Instant;

use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::http::header::{AUTHORIZATION, LOCATION};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;

const TOKEN: &str = "open-sesame";

const SMALL: Limits = Limits {
    answer: 64 * 1024,
    all: 512 * 1024,
    things: 1000,
    pairs: 1000,
    one: Duration::from_millis(1500),
    whole: Duration::from_secs(4),
};

/// A server that answers by this, and how often it was asked. It goes with the test.
async fn server<A: Fn(&str, &str) -> Response + Send + Sync + 'static>(
    answer: A,
) -> (Authentik, Arc<AtomicU32>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(AtomicU32::new(0));
    let (count, answer) = (asked.clone(), Arc::new(answer));
    let app = Router::new().fallback(move |request: Request| {
        count.fetch_add(1, Ordering::Relaxed);
        let answer = answer.clone();
        async move {
            assert_eq!(request.headers()[AUTHORIZATION], format!("Bearer {TOKEN}"));
            let path = request
                .uri()
                .path()
                .trim_start_matches("/api/v3/")
                .to_owned();
            answer(&path, request.uri().query().unwrap_or_default())
        }
    });
    tokio::spawn(async move { axum::serve(listener, app).await });
    let token = Secret::new(TOKEN.to_owned());
    (Authentik::within(&at, token, false, SMALL).unwrap(), asked)
}

fn page(count: usize, results: Value) -> Response {
    Json(json!({ "pagination": { "count": count, "next": 0 }, "results": results })).into_response()
}

fn me(superuser: bool, roles: Value) -> Response {
    Json(json!({ "user": { "is_superuser": superuser, "roles": roles } })).into_response()
}

fn version(version: &str) -> Response {
    Json(json!({ "version_current": version })).into_response()
}

fn person(number: i64) -> Value {
    json!({
        "pk": number, "uuid": uuid::Uuid::nil(), "uid": "x", "username": format!("person{number}"), "name": "",
        "email": format!("person{number}@example.com"), "is_active": true, "type": "internal", "groups": [],
        "attributes": {},
    })
}

/// An authentik for a superuser with nothing in it, but for what `other` says.
fn empty_but(
    other: impl Fn(&str, &str) -> Option<Response> + Send + Sync + 'static,
) -> impl Fn(&str, &str) -> Response + Send + Sync + 'static {
    move |path, query| {
        other(path, query).unwrap_or_else(|| match path {
            "core/users/me/" => me(true, json!([])),
            "admin/version/" => version("2026.11.1"),
            _ => page(0, json!([])),
        })
    }
}

async fn refused(answer: impl Fn(&str, &str) -> Response + Send + Sync + 'static) -> NotRead {
    let (authentik, _) = server(answer).await;
    let refused = authentik.read(&[]).await.unwrap_err();
    // Not in any of them, whatever was answered.
    let told = format!(
        "{refused:?} {refused} {} {} {authentik:?}",
        refused.fix(),
        refused.code()
    );
    assert!(!told.contains(TOKEN), "{told}");
    refused
}

#[tokio::test]
async fn an_empty_authentik_is_read() {
    let (authentik, asked) = server(empty_but(|_, _| None)).await;
    let moving = authentik.read(&[]).await.unwrap();
    assert!(moving.people.is_empty() && moving.apps.is_empty());
    assert_eq!(moving.version, "2026.11.1");
    assert_eq!(asked.load(Ordering::Relaxed), 18);
}

#[tokio::test]
async fn a_token_that_may_not_see_everything_is_refused() {
    // What the role may do for all objects. That it may see one single binding is in no list of these.
    let rights = |without: &'static str| {
        empty_but(move |path, _| match path {
            "core/users/me/" => Some(me(
                false,
                json!([{ "name": "Reader", "pk": uuid::Uuid::nil() }]),
            )),
            "rbac/permissions/" => {
                let has = RIGHTS.iter().filter(|right| **right != without).enumerate();
                let has: Vec<_> = has
                    .map(|(id, right)| {
                        let (app, name) = right.split_once('.').unwrap();
                        json!({ "id": id, "app_label": app, "codename": name })
                    })
                    .collect();
                Some(page(has.len(), json!(has)))
            }
            _ => None,
        })
    };
    for right in RIGHTS {
        let refused = refused(rights(right)).await;
        assert_eq!(refused, NotRead::TooFewRights(vec![(*right).to_owned()]));
        assert!(refused.to_string().contains(right));
        assert!(refused.fix().contains("superuser") && refused.fix().contains("role"));
    }
    let (authentik, _) = server(rights("")).await;
    authentik.read(&[]).await.unwrap();

    // Nor one with no role, or one that is refused on the way.
    let none = empty_but(|path, _| (path == "core/users/me/").then(|| me(false, json!([]))));
    assert_eq!(
        refused(none).await,
        NotRead::TooFewRights(RIGHTS.iter().map(|one| (*one).to_owned()).collect())
    );
    let forbidden = empty_but(|path, _| {
        (path == "policies/bindings/").then(|| StatusCode::FORBIDDEN.into_response())
    });
    assert_eq!(
        refused(forbidden).await,
        NotRead::TooFewRights(vec!["policies/bindings".to_owned()])
    );
    let not_taken = empty_but(|path, _| {
        (path == "core/users/me/").then(|| StatusCode::FORBIDDEN.into_response())
    });
    assert_eq!(refused(not_taken).await, NotRead::TokenRefused);
}

#[tokio::test]
async fn a_token_that_is_not_taken_is_called_that() {
    let not_taken = |status: StatusCode| empty_but(move |_, _| Some(status.into_response()));
    for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
        assert_eq!(refused(not_taken(status)).await, NotRead::TokenRefused);
    }
}

#[test]
fn what_is_read_at_most_is_more_than_a_company_has() {
    // 100 people take some 200 KB, and the largest page that was seen is under 1 MB.
    assert_eq!((LIMITS.answer, LIMITS.all), (16 << 20, 256 << 20));
    assert_eq!(LIMITS.whole.as_secs(), 1800);
}

/// 2026.8 counts all apps for everybody, and gives them out only to a superuser.
#[tokio::test]
async fn only_releases_that_were_tried_are_read() {
    let is = |number: &'static str, superuser| {
        empty_but(move |path, _| match path {
            "core/users/me/" => Some(me(superuser, json!([]))),
            "admin/version/" => Some(version(number)),
            _ => None,
        })
    };
    for number in ["2026.11.0", "2026.11.9", "2026.8.7", "2026.8.12"] {
        let (authentik, _) = server(is(number, true)).await;
        authentik.read(&[]).await.unwrap();
    }
    assert_eq!(
        refused(is("2026.8.7", false)).await,
        NotRead::NeedsSuperuser
    );
    let others = [
        "2026.8.6",
        "2026.5.10",
        "2026.12.0",
        "2027.2.0",
        "2026.11",
        "2026.11.0-rc3",
        "2026.11.1.1",
        "2026.11.x",
        "",
        "x",
    ];
    for number in others {
        assert_eq!(
            refused(is(number, true)).await,
            NotRead::Version(number.to_owned())
        );
    }
    let long = refused(empty_but(|path, _| {
        (path == "admin/version/").then(|| version(&"\u{202e}\n".repeat(9000)))
    }));
    assert!(long.await.to_string().chars().count() < 400);
}

/// The answers to a question for people, page by page.
fn people(
    pages: impl Fn(usize) -> Response + Send + Sync + 'static,
) -> impl Fn(&str, &str) -> Response + Send + Sync + 'static {
    empty_but(move |path, query| {
        let page = query.split('&').find_map(|part| part.strip_prefix("page="));
        (path == "core/users/").then(|| pages(page.unwrap().parse().unwrap()))
    })
}

#[tokio::test]
async fn a_list_is_whole_or_it_is_an_error() {
    let (authentik, _) = server(people(|number| {
        let first = (number as i64 - 1) * 2;
        page(6, json!([person(first), person(first + 1)]))
    }))
    .await;
    assert_eq!(authentik.read(&[]).await.unwrap().people.len(), 6);

    // It says that there are three and gives one, as 2026.8 does for apps.
    let short = people(|number| {
        page(
            3,
            if number == 1 {
                json!([person(1)])
            } else {
                json!([])
            },
        )
    });
    assert_eq!(refused(short).await, NotRead::Changed);
    let more = people(|_| page(1, json!([person(1), person(2)])));
    assert_eq!(refused(more).await, NotRead::Changed);
    let other_count = people(|number| page(4 - number, json!([person(number as i64)])));
    assert_eq!(refused(other_count).await, NotRead::Changed);
}

#[tokio::test]
async fn a_server_that_never_ends_is_left() {
    let began = Instant::now();
    // The same page for ever.
    let (authentik, asked) = server(people(|_| page(900, json!([person(1)])))).await;
    assert_eq!(authentik.read(&[]).await.unwrap_err(), NotRead::Changed);
    assert_eq!(asked.load(Ordering::Relaxed), 4);
    // More than anybody has.
    let many = people(|number| page(usize::MAX, json!([person(number as i64)])));
    assert_eq!(refused(many).await, NotRead::TooMuch("users"));
    // One answer without an end, and none of it is kept.
    let endless = empty_but(|path, _| {
        let without_end = futures_util::stream::repeat_with(|| {
            Ok::<_, std::io::Error>(Bytes::from_static(&[b'['; 4000]))
        });
        (path == "core/groups/").then(|| Body::from_stream(without_end).into_response())
    });
    assert_eq!(
        refused(endless).await,
        NotRead::TooMuch("bytes in one answer")
    );
    // Many answers, each just short enough.
    let filled = people(|number| {
        let mut one = person(number as i64);
        one["name"] = json!("x".repeat(60 * 1024));
        page(900, json!([one]))
    });
    assert_eq!(refused(filled).await, NotRead::TooMuch("bytes"));
    // A byte now and then.
    let dripping = empty_but(|path, _| {
        let drops = futures_util::stream::repeat(()).then(|()| async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            Ok::<_, std::io::Error>(Bytes::from_static(b" "))
        });
        (path == "core/groups/").then(|| Body::from_stream(drops).into_response())
    });
    assert_eq!(refused(dripping).await, NotRead::Unreachable);
    assert!(
        began.elapsed() < Duration::from_secs(20),
        "{:?}",
        began.elapsed()
    );
}

#[tokio::test]
async fn all_of_it_together_has_an_end() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    // Each answer comes in time, and there are a thousand.
    let app = Router::new().fallback(|request: Request| async move {
        let path = request.uri().path();
        if path.ends_with("/me/") {
            return me(true, json!([]));
        }
        if path.ends_with("/version/") {
            return version("2026.11.1");
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        let number = request
            .uri()
            .query()
            .unwrap()
            .rsplit_once("page=")
            .unwrap()
            .1;
        page(1000, json!([person(number.parse().unwrap())]))
    });
    tokio::spawn(async move { axum::serve(listener, app).await });
    let token = Secret::new(TOKEN.to_owned());
    let authentik = Authentik::within(&at, token, false, SMALL).unwrap();
    let began = Instant::now();
    assert_eq!(authentik.read(&[]).await.unwrap_err(), NotRead::TooLong);
    assert!(began.elapsed() < Duration::from_secs(8));
}

#[tokio::test]
async fn the_token_goes_to_no_other_server() {
    let (elsewhere, asked) = server(empty_but(|_, _| None)).await;
    let to = elsewhere.at.to_string();
    let sends_on = empty_but(move |path, _| {
        (path == "core/users/")
            .then(|| (StatusCode::FOUND, [(LOCATION, to.clone())]).into_response())
    });
    assert_eq!(refused(sends_on).await, NotRead::SendsOn);
    assert_eq!(asked.load(Ordering::Relaxed), 0);

    let at = |address: &str, allow_http| {
        let token = Secret::new(TOKEN.to_owned());
        Authentik::at(address, token, allow_http).map(|authentik| authentik.at.to_string())
    };
    assert_eq!(
        at("http://authentik.example.com", false),
        Err(NotRead::NotHttps)
    );
    assert_eq!(
        at("http://localhost.example.com", false),
        Err(NotRead::NotHttps)
    );
    assert_eq!(
        at("http://authentik.example.com", true).unwrap(),
        "http://authentik.example.com/"
    );
    assert_eq!(
        at("https://example.com/sso", false).unwrap(),
        "https://example.com/sso/"
    );
    for wrong in [
        "",
        "authentik.example.com",
        "ftp://a.example.com",
        "https://a:b@example.com",
        "https://example.com/?a",
        TOKEN,
    ] {
        assert_eq!(at(wrong, true), Err(NotRead::NoAddress), "{wrong}");
    }
}

#[tokio::test]
async fn what_does_not_read_is_not_repeated() {
    let bad = [
        "",
        "<html>open-sesame</html>",
        "[]",
        "{}",
        "null",
        r#"{"pagination":{"count":-1},"results":[]}"#,
        r#"{"pagination":{"count":1},"results":[{"pk":"open-sesame"}]}"#,
        r#"{"pagination":{"count":1},"results":[{"pk":1}]}"#,
    ];
    let deep = "[".repeat(60_000);
    for bad in bad.into_iter().chain([deep.as_str()]) {
        let bad = bad.to_owned();
        let answer =
            empty_but(move |path, _| (path == "core/users/").then(|| bad.clone().into_response()));
        assert_eq!(
            refused(answer).await,
            NotRead::Unreadable("core/users".to_owned())
        );
    }
    let gone = empty_but(|path, _| {
        (path == "core/users/").then(|| StatusCode::BAD_GATEWAY.into_response())
    });
    assert_eq!(refused(gone).await, NotRead::Unreachable);
    let missing =
        empty_but(|path, _| (path == "core/users/").then(|| StatusCode::NOT_FOUND.into_response()));
    assert_eq!(
        refused(missing).await,
        NotRead::Unreadable("core/users".to_owned())
    );
}

/// It answers whoever is no superuser about themselves, as if that were the question.
#[tokio::test]
async fn who_opens_what_is_asked_by_a_superuser_alone() {
    let app = json!({
        "pk": uuid::Uuid::nil(), "pbm_uuid": uuid::Uuid::nil(), "name": "Wiki", "slug": "wiki",
        "policy_engine_mode": "any", "meta_launch_url": "", "provider_obj": null, "backchannel_providers_obj": [],
    });
    let answer = move |superuser| {
        let app = app.clone();
        empty_but(move |path, query| match path {
            "core/users/me/" => Some(me(superuser, json!([]))),
            "core/users/" => Some(page(3, json!([person(1), person(2), person(3)]))),
            "core/applications/" => Some(page(1, json!([app]))),
            "core/applications/wiki/check_access/" => Some(
                Json(json!({ "passing": query != "for_user=2", "messages": [] })).into_response(),
            ),
            _ => None,
        })
    };
    let (authentik, _) = server(answer(true)).await;
    let moving = authentik.read(&[]).await.unwrap();
    let said = authentik.says(&moving).await.unwrap();
    let who: Vec<_> = said
        .opens
        .values()
        .flatten()
        .map(|person| person.0)
        .collect();
    assert_eq!(who, [1, 3]);
    // It is open to all here, and to one less there: that must never be.
    let differs = moving.against(&said);
    assert_eq!(differs.len(), 1);
    assert_eq!(
        (differs[0].person.0, differs[0].is),
        (2, crate::Differs::GetsIn)
    );

    // More questions than are asked.
    let few = Limits { pairs: 2, ..SMALL };
    let token = || Secret::new(TOKEN.to_owned());
    let at = authentik.at.to_string();
    let limited = Authentik::within(&at, token(), false, few).unwrap();
    assert_eq!(
        limited.says(&moving).await,
        Err(NotRead::TooMuch("people and apps"))
    );
    let enough = Limits { pairs: 3, ..SMALL };
    let enough = Authentik::within(&at, token(), false, enough).unwrap();
    assert_eq!(enough.says(&moving).await, Ok(said));

    let (other, _) = server(answer(false)).await;
    assert_eq!(other.says(&moving).await, Err(NotRead::NeedsSuperuser));
}
