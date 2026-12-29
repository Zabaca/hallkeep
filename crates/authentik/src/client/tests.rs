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
use time::OffsetDateTime;
use tokio::net::TcpListener;

use super::*;
use crate::{ByLog, SignsIn, Told, Wrote};

const TOKEN: &str = "open-sesame";

const SMALL: Limits = Limits {
    answer: 64 * 1024,
    all: 512 * 1024,
    things: 1000,
    pairs: 1000,
    one: Duration::from_millis(1500),
    pause: Duration::from_millis(5),
    whole: Duration::from_secs(6),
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

fn me(superuser: bool) -> Response {
    Json(json!({ "user": { "is_superuser": superuser } })).into_response()
}

fn version(version: &str) -> Response {
    Json(json!({ "version_current": version })).into_response()
}

fn settings() -> Response {
    Json(json!({ "avatars": "initials", "default_user_change_email": false, "default_user_change_username": false, "default_user_change_name": false, "event_retention": "days=365", "flags": { "core_default_app_access": true } }))
        .into_response()
}

fn person(number: i64) -> Value {
    json!({
        "pk": number, "uuid": uuid::Uuid::nil(), "uid": "x", "username": format!("person{number}"), "name": "",
        "email": format!("person{number}@example.com"), "is_active": true, "date_joined": "2026-01-01T09:00:00Z", "type": "internal", "groups": [],
        "attributes": {},
    })
}

/// An authentik for a superuser with nothing in it, but for what `other` says.
fn empty_but(
    other: impl Fn(&str, &str) -> Option<Response> + Send + Sync + 'static,
) -> impl Fn(&str, &str) -> Response + Send + Sync + 'static {
    move |path, query| {
        other(path, query).unwrap_or_else(|| match path {
            "core/users/me/" => me(true),
            "admin/version/" => version("2026.11.1"),
            "admin/settings/" => settings(),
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
    assert_eq!(asked.load(Ordering::Relaxed), 26);
}

/// Whatever rights it has: they do not say what is left out.
#[tokio::test]
async fn only_a_superusers_token_is_taken() {
    let other = empty_but(|path, _| (path == "core/users/me/").then(|| me(false)));
    let (authentik, asked) = server(other).await;
    let refused = authentik.read(&[]).await.unwrap_err();
    assert_eq!(refused, NotRead::NeedsSuperuser);
    assert!(refused.fix().contains("superuser"));
    // Before anything else is asked.
    assert_eq!(asked.load(Ordering::Relaxed), 2);
    // One who is none any more, on the way.
    let forbidden = empty_but(|path, _| {
        (path == "policies/bindings/").then(|| StatusCode::FORBIDDEN.into_response())
    });
    assert_eq!(self::refused(forbidden).await, NotRead::NeedsSuperuser);
}

/// The first version did not ask for it, and an app that nothing was bound to was open to everybody.
#[tokio::test]
async fn a_setting_that_is_not_there_or_new_stops_it() {
    let with = |flags: Value| {
        empty_but(move |path, _| {
            (path == "admin/settings/").then(|| {
                Json(json!({ "flags": flags, "default_user_change_email": false, "default_user_change_username": false, "default_user_change_name": false, "event_retention": "days=365" })).into_response()
            })
        })
    };
    let (authentik, _) = server(with(
        json!({ "core_default_app_access": false, "rbac_custom_permissions": true }),
    ))
    .await;
    authentik.read(&[]).await.unwrap();
    let unreadable = NotRead::Unreadable("admin/settings".to_owned());
    for flags in [
        json!({}),
        json!({ "core_default_app_access": null }),
        json!(null),
    ] {
        assert_eq!(refused(with(flags)).await, unreadable);
    }
    let new = json!({ "core_default_app_access": true, "core_mondays_off": false });
    assert_eq!(
        refused(with(new)).await,
        NotRead::Setting("core_mondays_off".to_owned())
    );
}

/// Between two pages one goes and one comes: the number fits, no key comes twice, and one was on no page.
#[tokio::test]
async fn what_closes_an_app_is_read_twice() {
    let binding = |number: usize| {
        json!({
            "pk": uuid::Uuid::from_u128(number as u128), "target": uuid::Uuid::nil(), "policy": null, "group": null,
            "user": 1, "negate": false, "enabled": true, "expiring": false, "expires": null,
        })
    };
    let asked = AtomicU32::new(0);
    let moves = empty_but(move |path, query| {
        if path != "policies/bindings/" {
            return None;
        }
        // Number 1 goes and number 102 comes after the first page was sent.
        let from = if asked.fetch_add(1, Ordering::Relaxed) == 0 {
            1
        } else {
            2
        };
        let first = if query.contains("&page=1") {
            from
        } else {
            from + 100
        };
        let all = (first..=100 + from).take(100).map(binding);
        Some(page(101, all.collect()))
    });
    assert_eq!(refused(moves).await, NotRead::Changed);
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

#[tokio::test]
async fn only_releases_that_were_tried_are_read() {
    let is = |number: &'static str| {
        empty_but(move |path, _| match path {
            "admin/version/" => Some(version(number)),
            _ => None,
        })
    };
    for number in ["2026.11.0", "2026.11.9", "2026.8.7", "2026.8.12"] {
        let (authentik, _) = server(is(number)).await;
        authentik.read(&[]).await.unwrap();
    }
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
            refused(is(number)).await,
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
    assert_eq!(asked.load(Ordering::Relaxed), 5);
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
            return me(true);
        }
        if path.ends_with("/version/") {
            return version("2026.11.1");
        }
        if path.ends_with("/settings/") {
            return settings();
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
    assert!(began.elapsed() < Duration::from_secs(10));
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

/// From then on it leaves out what the token may not see, twice alike, and says nothing of it.
#[tokio::test]
async fn whoever_is_no_superuser_any_more_at_the_end_has_read_nothing() {
    // For the first so many times that it is asked.
    let for_the_first = |times: u32| {
        let asked = AtomicU32::new(0);
        empty_but(move |path, _| match path {
            "core/users/me/" => Some(me(asked.fetch_add(1, Ordering::Relaxed) < times)),
            _ => None,
        })
    };
    assert_eq!(refused(for_the_first(1)).await, NotRead::NeedsSuperuser);
    let (authentik, _) = server(for_the_first(3)).await;
    let moving = authentik.read(&[]).await.unwrap();
    assert_eq!(authentik.says(&moving).await, Err(NotRead::NeedsSuperuser));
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
            "core/users/me/" => Some(me(superuser)),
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

/// An app that knows people by what somebody's code makes, one that has no such thing, and one whose code
/// is broken.
#[tokio::test]
async fn what_an_app_is_told_is_held_against_what_it_would_be_told_here() {
    let app = |number: u32, name: &str| {
        let id = uuid::Uuid::from_u128(number.into());
        let connection = json!({
            "pk": number, "verbose_name": "OAuth2/OpenID Provider", "property_mappings": [],
            "meta_model_name": "authentik_providers_oauth2.oauth2provider",
            "authentication_flow": null, "authorization_flow": uuid::Uuid::nil(),
        });
        json!({
            "pk": id, "pbm_uuid": id, "name": name, "slug": name, "policy_engine_mode": "any",
            "meta_launch_url": "", "provider_obj": connection, "backchannel_providers_obj": [],
        })
    };
    let connection = |number: u32| {
        json!({
            "pk": number, "client_type": "confidential", "client_id": "app", "redirect_uris": [],
            "sub_mode": "user_username", "logout_uri": "", "logout_method": "backchannel",
            "include_claims_in_id_token": number != 2, "grant_types": [], "signing_key": null,
            "encryption_key": null, "issuer_mode": "per_provider", "jwt_federation_sources": [],
            "jwt_federation_providers": [],
        })
    };
    let flow = json!({
        "pk": uuid::Uuid::nil(), "policybindingmodel_ptr_id": uuid::Uuid::from_u128(9), "name": "In",
        "slug": "in", "designation": "authentication", "authentication": "none", "policies": [],
    });
    let answer = move |superuser_for: u32| {
        let me_asked = AtomicU32::new(0);
        let (app, connection, flow) = (app, connection, flow.clone());
        empty_but(move |path, query| {
            let number = query.trim_start_matches("for_user=");
            let told = |claims: Value| Some(Json(json!({ "preview": claims })).into_response());
            match path {
                "core/users/me/" => {
                    let asked = me_asked.fetch_add(1, Ordering::Relaxed);
                    Some(me(asked < superuser_for))
                }
                "core/users/" => Some(page(3, json!([person(1), person(2), person(3)]))),
                "core/applications/" => {
                    let apps = json!([app(1, "by-code"), app(2, "plain"), app(3, "broken")]);
                    Some(page(3, apps))
                }
                "providers/oauth2/" => Some(page(
                    3,
                    json!([connection(1), connection(2), connection(3)]),
                )),
                "flows/instances/" => Some(page(1, json!([flow]))),
                "providers/oauth2/1/preview_user/" if number == "1" => {
                    told(json!({ "sub": "person1", "preferred_username": "person1" }))
                }
                "providers/oauth2/1/preview_user/" => told(json!({ "sub": 7 })),
                "providers/oauth2/2/preview_user/" => {
                    told(json!({ "sub": format!("person{number}") }))
                }
                "providers/oauth2/3/preview_user/" => {
                    Some(StatusCode::INTERNAL_SERVER_ERROR.into_response())
                }
                _ if path.ends_with("/check_access/") => {
                    let passing = json!({ "passing": number != "3" });
                    Some(Json(passing).into_response())
                }
                _ => None,
            }
        })
    };
    let (authentik, _) = server(answer(u32::MAX)).await;
    let moving = authentik.read(&[]).await.unwrap();
    let said = authentik.says(&moving).await.unwrap();
    let told = authentik.told(&moving, &said).await.unwrap();
    let of = |app: &str| &told[&crate::TheirApp(app.to_owned())];
    let by_code = of("by-code").as_ref().unwrap();
    // It is asked about those alone who can open it.
    assert_eq!(by_code.otherwise, BTreeSet::from([TheirPerson(2)]));
    assert!(by_code.alike.is_empty() && by_code.login == Some(true));
    let ids = [1, 2].map(|number| (TheirPerson(number), format!("person{number}")));
    let plain = Told {
        ids: ids.into(),
        ..Told::default()
    };
    assert_eq!(of("plain"), &Some(plain));
    assert_eq!(of("broken"), &None);

    // Two that it cannot tell apart.
    let mut all = said.clone();
    let by_code = crate::TheirApp("by-code".to_owned());
    all.opens.get_mut(&by_code).unwrap().insert(TheirPerson(3));
    let told = authentik.told(&moving, &all).await.unwrap();
    let alike = &told[&by_code].as_ref().unwrap().alike;
    assert_eq!(alike, &[BTreeSet::from([TheirPerson(2), TheirPerson(3)])]);

    // Whoever is no superuser any more is told of themselves.
    let (authentik, _) = server(answer(1)).await;
    let refused = authentik.told(&moving, &said).await;
    assert_eq!(refused, Err(NotRead::NeedsSuperuser));
}

#[tokio::test]
async fn what_people_have_beside_a_password_is_read() {
    let device = |kind: &str, confirmed: bool| json!({ "pk": "1", "name": "", "type": kind, "confirmed": confirmed });
    let digits = "authentik_stages_authenticator_totp.TOTPDevice";
    let answer = move |superuser_for: u32| {
        let me_asked = AtomicU32::new(0);
        empty_but(move |path, query| match path {
            "core/users/me/" => {
                let asked = me_asked.fetch_add(1, Ordering::Relaxed);
                Some(me(asked < superuser_for))
            }
            "core/users/" => Some(page(3, json!([person(1), person(2), person(3)]))),
            "authenticators/admin/all/" => {
                let has = match query {
                    "user=1" => json!([
                        device(digits, true),
                        device(
                            "authentik_stages_authenticator_webauthn.WebAuthnDevice",
                            false
                        ),
                    ]),
                    "user=2" => json!([
                        device("authentik_stages_authenticator_static.StaticDevice", true),
                        device("authentik_stages_new.\u{202e}Shoe", true),
                    ]),
                    _ => json!([]),
                };
                Some(Json(has).into_response())
            }
            _ => None,
        })
    };
    let (authentik, _) = server(answer(u32::MAX)).await;
    let moving = authentik.read(&[]).await.unwrap();
    let steps = authentik.second_steps(&moving).await.unwrap();
    let has = |number: i64| {
        steps[&TheirPerson(number)]
            .iter()
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(has(1), [SecondStep::Digits]);
    let other = SecondStep::Other("\u{fffd}Shoe".to_owned());
    assert_eq!(has(2), [SecondStep::RecoveryCodes, other]);
    assert_eq!(has(3), []);
    let signs_in = |number: i64| SignsIn::with(&steps[&TheirPerson(number)]);
    assert_eq!(signs_in(1), SignsIn::PasswordAndDigits);
    assert_eq!(signs_in(2), SignsIn::ByLetter);
    assert_eq!(signs_in(3), SignsIn::Password);

    let (authentik, _) = server(answer(1)).await;
    let refused = authentik.second_steps(&moving).await;
    assert_eq!(refused, Err(NotRead::NeedsSuperuser));
}

#[tokio::test]
async fn a_moment_without_an_answer_does_not_end_it() {
    // How often a list is asked for when the first so many answers are this one.
    let asked = |status: StatusCode, times: u32| async move {
        let groups = Arc::new(AtomicU32::new(0));
        let count = groups.clone();
        let answer = empty_but(move |path, _| {
            let is_one = path == "core/groups/";
            (is_one && count.fetch_add(1, Ordering::Relaxed) < times)
                .then(|| status.into_response())
        });
        let (authentik, _) = server(answer).await;
        let read = authentik.read(&[]).await.map(|_| ());
        (read, groups.load(Ordering::Relaxed))
    };
    let starting = StatusCode::SERVICE_UNAVAILABLE;
    assert_eq!(asked(starting, 4).await, (Ok(()), 5));
    assert_eq!(asked(starting, 5).await, (Err(NotRead::Unreachable), 5));
    // One that ends in the middle is asked once more.
    let breaks_off = |times: u32| async move {
        let asked = AtomicU32::new(0);
        let answer = empty_but(move |path, _| {
            let breaks = path == "core/groups/" && asked.fetch_add(1, Ordering::Relaxed) < times;
            let parts = [
                Ok(Bytes::from_static(b"{")),
                Err(std::io::Error::other("gone")),
            ];
            breaks.then(|| Body::from_stream(futures_util::stream::iter(parts)).into_response())
        });
        server(answer).await.0.read(&[]).await.map(|_| ())
    };
    assert_eq!(breaks_off(1).await, Ok(()));
    assert_eq!(breaks_off(2).await, Err(NotRead::Unreachable));
    // So is one that failed: a busy authentik does that too.
    let broken = StatusCode::INTERNAL_SERVER_ERROR;
    let fails = Err(NotRead::Fails("core/groups".to_owned()));
    assert_eq!(asked(broken, 1).await, (Ok(()), 2));
    assert_eq!(asked(broken, 9).await, (fails, 2));
    // Something that is wrong stays so.
    let wrong = Err(NotRead::Unreadable("core/groups".to_owned()));
    assert_eq!(asked(StatusCode::BAD_REQUEST, 1).await, (wrong, 1));
}

/// Its log has all that was on the page, a password alone as well, and whoever was just made.
#[tokio::test]
async fn whoever_changed_their_own_details_is_known_with_the_last_time() {
    let event = |id: u128, person: Value, day: u32, context: Value| {
        json!({
            "pk": uuid::Uuid::from_u128(id), "action": "user_write", "app": "x", "context": context,
            "user": person, "created": format!("2026-12-{day:02}T09:00:00.123456Z"),
        })
    };
    let own = json!({ "email": "a@example.com", "username": "a", "name": "A", "created": false });
    let whose = |number: i64| json!({ "pk": number, "username": "x" });
    let mut other = event(8, whose(2), 1, own.clone());
    other["action"] = json!("user_writes");
    let mut all = vec![
        event(1, whose(1), 20, own.clone()),
        event(
            2,
            whose(2),
            19,
            json!({ "password": "***", "created": false }),
        ),
        event(
            3,
            whose(3),
            18,
            json!({ "email": "c@example.com", "created": true }),
        ),
        // An admin who acts as somebody, and a program that somebody has.
        event(
            10,
            json!({ "pk": 9, "on_behalf_of": { "pk": 4, "username": "x" } }),
            17,
            own.clone(),
        ),
        event(
            11,
            json!({ "pk": 8, "is_agent": true, "on_behalf_of": { "pk": 5 } }),
            17,
            own.clone(),
        ),
        // More than who they are. The language that they read is none of it.
        event(
            12,
            whose(5),
            14,
            json!({ "attributes": { "settings": { "locale": "de" } } }),
        ),
        event(
            13,
            whose(4),
            13,
            json!({ "attributes.upn": "d@corp", "password": "***" }),
        ),
        event(
            14,
            whose(2),
            12,
            json!({ "attributes": { "phone": "1", "upn": "b@corp" } }),
        ),
        // Somebody who is not among those who come, and nobody.
        event(4, whose(9), 17, own.clone()),
        event(5, json!({}), 16, own.clone()),
        event(6, whose(1), 15, own.clone()),
        other,
    ];
    let old = 2000_u128..2150;
    all.extend(old.map(|id| event(id, whose(1), 2, own.clone())));
    all.push(event(7, whose(3), 1, json!({ "name": "C" })));
    all.push(event(15, whose(3), 1, json!({ "name": "D" })));
    let answer = move |superuser_for: u32| {
        let me_asked = AtomicU32::new(0);
        let all = all.clone();
        empty_but(move |path, query| match path {
            "core/users/me/" => Some(me(me_asked.fetch_add(1, Ordering::Relaxed) < superuser_for)),
            "core/users/" => Some(page(5, (1..6).map(person).collect())),
            "events/events/" if query == "ordering=created&page_size=1" => {
                Some(page(9, json!([{ "created": "2026-11-05T09:00:00Z" }])))
            }
            "events/events/" => {
                if !query.contains("action=user_write") {
                    return None;
                }
                assert!(query.contains("ordering=-created"));
                let number: usize = query.rsplit("&page=").next().unwrap().parse().unwrap();
                // One that came after the first page moves the rest along.
                let from = (number - 1) * 100 - usize::from(number > 1);
                let some: Vec<_> = all.iter().skip(from).take(100).cloned().collect();
                Some(page(all.len(), json!(some)))
            }
            _ => None,
        })
    };
    let (authentik, _) = server(answer(u32::MAX)).await;
    let moving = authentik.read(&[]).await.unwrap();
    let changed = authentik.changed_own(&moving).await.unwrap();
    let last: Vec<_> = changed
        .last
        .iter()
        .map(|(who, at)| (who.0, at.day()))
        .collect();
    let expected = vec![(1, 20), (4, 17)];
    assert_eq!(last, expected);
    // One saved time alone does not say whether it was so before.
    let (same, nobody, changes) = (ByLog::Same, ByLog::NobodyKnows, ByLog::Changed);
    let wrote = |login, upn, any| Wrote {
        login,
        has_login_they_wrote: false,
        // Whoever saved the one in this test saved the other with it.
        address: login,
        upn,
        any,
    };
    let expected = [
        (TheirPerson(1), wrote(nobody, same, nobody)),
        (TheirPerson(2), wrote(same, nobody, nobody)),
        (
            TheirPerson(3),
            Wrote {
                address: changes,
                ..wrote(same, same, changes)
            },
        ),
        (TheirPerson(4), wrote(nobody, nobody, nobody)),
    ];
    assert_eq!(changed.wrote, BTreeMap::from(expected));
    let signed_up: Vec<_> = changed.signed_up.iter().collect();
    assert_eq!(signed_up.len(), 1);
    assert_eq!(
        (*signed_up[0].0, signed_up[0].1.day()),
        (TheirPerson(3), 18)
    );
    // Its log is kept for longer than it goes back.
    assert_eq!(changed.since.unwrap().date().to_string(), "2026-11-05");

    // As far as it goes, and it says that there was more.
    let few = Limits {
        things: 100,
        ..SMALL
    };
    let at = authentik.at.to_string();
    let limited = Authentik::within(&at, Secret::new(TOKEN.to_owned()), false, few).unwrap();
    let changed = limited.changed_own(&moving).await.unwrap();
    let last: Vec<_> = changed.last.keys().map(|who| who.0).collect();
    assert_eq!((last, changed.since.unwrap().day()), (vec![1, 4], 2));

    // Whoever is no superuser any more may be shown less of it.
    let (authentik, _) = server(answer(0)).await;
    let refused = authentik.changed_own(&moving).await;
    assert_eq!(refused, Err(NotRead::NeedsSuperuser));
}

/// Whoever saved the page for their language is held against what they were before: at a sign-in, and in an entry
/// about them by somebody else.
#[tokio::test]
async fn whether_somebody_changed_what_they_saved_is_told_by_what_was_before() {
    let at = |minute: u32| format!("2026-12-01T09:{minute:02}:00Z");
    // Of person 1, who is called `person1` and has `person1@example.com` today.
    let entry = |id: u128, action: &str, by: i64, login: &str, minute, context: Value| {
        json!({
            "pk": uuid::Uuid::from_u128(id), "action": action, "app": "x", "context": context,
            "user": { "pk": by, "username": login, "email": "person1@example.com" }, "created": at(minute),
        })
    };
    let save = |id, minute, login: &str, name: &str| {
        let language = json!({ "settings": { "locale": "de" } });
        let wrote = json!({
            "username": login, "name": name, "email": "person1@example.com", "attributes": language,
        });
        entry(id, "user_write", 1, login, minute, wrote)
    };
    let signs_in = |id, by, login: &str, minute| entry(id, "login", by, login, minute, json!({}));
    let named = |id, by, name: &str, minute| {
        let model = json!({ "app": "authentik_core", "model_name": "user", "pk": 1, "name": name });
        entry(
            id,
            "model_updated",
            by,
            "x",
            minute,
            json!({ "model": model }),
        )
    };
    let all_known = async |all: Vec<Value>| {
        let all_of_them = json!(all).to_string();
        let (authentik, _) = server(empty_but(move |path, query| {
            let has = |part: &str| query.contains(part);
            match path {
                "core/users/" => Some(page(1, json!([person(1)]))),
                "events/events/" => {
                    let is_asked = |event: &Value| {
                        let action = event["action"].as_str().unwrap();
                        let login = event["user"]["username"].as_str().unwrap();
                        if has("context_model_pk=1") {
                            action.starts_with("model_")
                        } else if has("action=login") {
                            // More than was asked for, as another release could answer.
                            action.starts_with("login")
                                && (has("search=") || has(&format!("username={login}&")))
                        } else {
                            !has("action=user_write") || action == "user_write"
                        }
                    };
                    let mut some: Vec<_> =
                        all.iter().filter(|one| is_asked(one)).cloned().collect();
                    some.sort_by_key(|event| event["created"].as_str().unwrap().to_owned());
                    if has("ordering=-created") {
                        some.reverse();
                    }
                    Some(page(some.len(), json!(some)))
                }
                _ => None,
            }
        }))
        .await;
        let moving = authentik.read(&[]).await.unwrap();
        let changed = authentik.changed_own(&moving).await.unwrap();
        let wrote = changed.wrote[&TheirPerson(1)];
        // Nothing is said of whoever changed nothing.
        let is_named = !changed.last.is_empty() || !changed.signed_up.is_empty();
        // An attribute is in no list of who changed their details, and counts at the apps alone.
        let has_attribute = all_of_them.contains("badge");
        assert_eq!(is_named, wrote.any != ByLog::Same && !has_attribute);
        wrote
    };
    let known = async |all| {
        let wrote = all_known(all).await;
        (wrote.login, wrote.any)
    };
    let (same, nobody, changes) = (ByLog::Same, ByLog::NobodyKnows, ByLog::Changed);
    let made = || named(1, 9, "Kim", 1);
    let all_the_same = vec![made(), signs_in(2, 1, "kim", 2), save(3, 3, "kim", "Kim")];
    assert_eq!(known(all_the_same).await, (same, same));
    // They wrote another, and it was put back: what they have was not theirs to write.
    let put_back = || {
        vec![
            made(),
            signs_in(2, 1, "person1", 2),
            save(3, 3, "boss", "Kim"),
        ]
    };
    assert_eq!(known(put_back()).await, (same, same));
    let mut both = put_back();
    both[2]["context"]["email"] = json!("boss@example.com");
    assert_eq!(known(both).await, (same, same));
    // Somebody typed that name and did not get in. It says nothing of who they were.
    let mut failed = signs_in(2, 1, "kim", 2);
    failed["action"] = json!("login_failed");
    let failed = vec![made(), failed, save(3, 3, "kim", "Kim")];
    assert_eq!(known(failed).await, (nobody, nobody));
    // What stands beside the language is none of it.
    let mut beside = save(3, 3, "kim", "Kim");
    beside["context"]["attributes"]["settings"]["badge"] = json!("7");
    let beside = vec![made(), signs_in(2, 1, "kim", 2), beside];
    assert_eq!(known(beside).await, (same, nobody));
    // Whoever made themselves wrote all of it, also when they saved the same later.
    let mut signs_up = save(2, 2, "kim", "Kim");
    signs_up["context"]["created"] = json!(true);
    let twice = vec![signs_up, save(3, 3, "kim", "Kim")];
    assert_eq!(known(twice).await, (changes, changes));
    // Two that were saved differ, whatever was before.
    let twice = vec![save(3, 3, "kim", "Kim"), save(4, 4, "boss", "Kim")];
    assert_eq!(known(twice).await, (changes, changes));
    // Once, and they signed in as something else before. It is found by their address.
    let once = vec![made(), signs_in(2, 1, "kim", 2), save(3, 3, "boss", "Kim")];
    assert_eq!(known(once).await, (changes, changes));
    // Only the name that they have today can be theirs. An admin can have given it to them since.
    for (saved, is_theirs) in [("boss", false), ("person1", true)] {
        let since = vec![signs_in(2, 1, "kim", 2), save(3, 3, saved, "Kim")];
        let wrote = all_known(since).await;
        assert_eq!(
            (wrote.login, wrote.has_login_they_wrote),
            (changes, is_theirs)
        );
    }
    // Each page has all that they are: one that was saved for the language also has the name that an admin gave.
    let kim = || signs_in(2, 1, "kim", 2);
    let up = |login: &str| {
        let mut up = save(2, 2, login, "Kim");
        up["context"]["created"] = json!(true);
        up
    };
    let own = |id, minute, login: &str| save(id, minute, login, "Kim");
    let admin = |id, minute| named(id, 9, "Kim", minute);
    for (all, is_known) in [
        (vec![kim(), own(3, 3, "person1")], true),
        (vec![kim(), own(3, 3, "boss"), own(4, 4, "person1")], true),
        (vec![own(3, 3, "boss"), own(4, 4, "person1")], true),
        (vec![up("person1")], true),
        (vec![up("person1"), own(5, 5, "person1")], true),
        (
            vec![signs_in(2, 1, "Person1", 2), own(3, 3, "person1")],
            true,
        ),
        (vec![kim(), own(3, 3, "PERSON1")], false),
        (vec![kim(), own(3, 3, "boss"), admin(4, 4)], false),
        (
            vec![kim(), own(3, 3, "boss"), admin(4, 4), own(5, 5, "person1")],
            false,
        ),
        // The log begins after they first had it.
        (
            vec![own(3, 3, "person1"), own(4, 4, "boss"), admin(5, 5)],
            false,
        ),
        // Still signed in with the one from before.
        (vec![kim(), admin(3, 3), own(4, 4, "person1")], false),
        (vec![up("boss"), admin(4, 4), own(5, 5, "person1")], false),
    ] {
        let what = json!(all).to_string();
        assert_eq!(
            all_known(all).await.has_login_they_wrote,
            is_known,
            "{what}"
        );
    }
    let nobody_knows = all_known(vec![save(3, 3, "person1", "Kim")]).await;
    assert_eq!(
        (nobody_knows.login, nobody_knows.has_login_they_wrote),
        (nobody, false)
    );
    // It was somebody else who signed in so before, or it was after.
    let others = vec![made(), signs_in(2, 7, "boss", 2), save(3, 3, "boss", "Kim")];
    assert_eq!(known(others).await, (nobody, nobody));
    let after = vec![made(), save(3, 3, "boss", "Kim"), signs_in(4, 1, "boss", 4)];
    assert_eq!(known(after).await, (nobody, nobody));
    // The name alone, which no sign-in has.
    let name = vec![
        made(),
        signs_in(2, 1, "kim", 2),
        save(3, 3, "kim", "The Boss"),
    ];
    assert_eq!(known(name).await, (same, changes));
    // The entry that their own page made of it says nothing of before, nor does one of the same moment.
    let own = vec![
        signs_in(2, 1, "kim", 2),
        named(5, 1, "The Boss", 2),
        save(3, 3, "kim", "The Boss"),
    ];
    assert_eq!(known(own).await, (same, nobody));
    let mut right_before = named(5, 9, "The Boss", 2);
    right_before["created"] = json!("2026-12-01T09:02:58Z");
    let moment = vec![
        signs_in(2, 1, "kim", 2),
        right_before,
        save(3, 3, "kim", "The Boss"),
    ];
    assert_eq!(known(moment).await, (same, nobody));
}

/// Its log can hold an old entry though the others of that time are gone.
#[tokio::test]
async fn a_log_begins_where_it_is_kept_from() {
    for (kept, oldest, days) in [
        ("days=30", Some("2020-01-01T09:00:00Z"), Some(30)),
        ("weeks=1;hours=48", None, None),
        ("weeks=1;hours=48", Some("2020-01-01T09:00:00Z"), Some(9)),
        ("some=1", None, None),
    ] {
        let set = json!({
            "default_user_change_email": false, "default_user_change_username": false,
            "default_user_change_name": false, "event_retention": kept,
            "flags": { "core_default_app_access": true },
        });
        let (authentik, _) = server(empty_but(move |path, query| match path {
            "admin/settings/" => Some(Json(set.clone()).into_response()),
            "events/events/" if query.starts_with("ordering=created") => {
                let all: Vec<_> = oldest.iter().map(|at| json!({ "created": at })).collect();
                Some(page(all.len(), json!(all)))
            }
            _ => None,
        }))
        .await;
        let moving = authentik.read(&[]).await.unwrap();
        let since = authentik.changed_own(&moving).await.unwrap().since;
        let ago = since.map(|since| (OffsetDateTime::now_utc() - since).whole_days());
        assert_eq!(ago, days, "{kept}");
    }
}

#[tokio::test]
async fn a_page_where_people_write_more_than_who_they_are_is_known() {
    for (field, writes) in [
        ("attributes.settings.locale", (false, false)),
        ("email", (false, false)),
        ("attributes.phone", (true, false)),
        ("attributes.upn", (true, true)),
        ("attributes_upn", (true, true)),
    ] {
        let field = json!([{ "pk": uuid::Uuid::nil(), "field_key": field, "label": "x" }]);
        let (authentik, _) = server(empty_but(move |path, _| {
            (path == "stages/prompt/prompts/").then(|| page(1, field.clone()))
        }))
        .await;
        let moving = authentik.read(&[]).await.unwrap();
        assert_eq!((moving.writes_attributes, moving.writes_upn), writes);
    }
}
