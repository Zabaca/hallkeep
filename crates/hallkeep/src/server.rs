//! The server itself: its routes, the limits on what a request or a connection may take, and an end
//! that lets what is under way finish.

use std::any::Any;
use std::convert::Infallible;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, HttpBody};
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use hallkeep_core::{CameFrom, ConnectedFrom, Postbox};
use hallkeep_keys::{KeyRing, Keys, KeysNow, NoKeys};
use hallkeep_sign_up::Domains;
use hallkeep_signin::{Problem, PublicAddress};
use hallkeep_store::Store;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::{Service, service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use time::OffsetDateTime;
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::yield_now;
use tokio::time::{sleep, timeout};
use tower_http::catch_panic::CatchPanicLayer;

use crate::bodies::{self, Bodies};
use crate::connections::{Answer, Connections, Impatient};
use crate::outgoing::Outgoing;
use crate::pages::Drawn;
use crate::records::Records;
use crate::sockets::Socket;

#[derive(Clone, Copy)]
pub struct Limits {
    /// How long a request may take, with everything it waits for.
    pub request: Duration,
    /// How long a connection may take to say what it asks for, and how long one is kept that asks
    /// for nothing.
    pub header: Duration,
    /// How long a whole answer may wait to be read.
    pub answer: Duration,
    /// How many connections are open at most.
    pub open: usize,
    /// How long the end waits for what is under way.
    pub end: Duration,
}

pub const LIMITS: Limits = Limits {
    request: Duration::from_secs(20),
    header: Duration::from_secs(15),
    answer: Duration::from_secs(60),
    // `serve` sets what the system allows.
    open: 1000,
    // Kubernetes stops waiting after 30 seconds.
    end: Duration::from_secs(25),
};

/// The longest request without its body: an address of 16 KB, which is the most that an app can ask with,
/// and as much for cookies, as nginx takes too. Each connection can make Hallkeep keep that much.
const HEAD: usize = 32 * 1024;

/// Whether the database answers is asked often, and a slow answer is one too.
const READY_LIMIT: Duration = Duration::from_secs(2);

/// How long a page waits for a lost database. Someone is looking at it.
const PAGE_PATIENCE: Duration = Duration::from_secs(3);

/// By what Hallkeep reaches others, and whom it writes to when they sign up.
pub struct Outside {
    pub outgoing: Outgoing,
    pub post: Arc<dyn Postbox>,
    pub domains: Domains,
}

/// Everything Hallkeep answers.
pub fn router(
    store: &Store,
    address: PublicAddress,
    set_up: Arc<Notify>,
    keys: KeysNow,
    ring: Arc<KeyRing>,
    Outside {
        outgoing,
        post,
        domains,
    }: Outside,
    limits: Limits,
) -> Router {
    let store = &store.with_mail(post.has_server());
    let health = Router::new()
        .route("/healthz", get(async || health(StatusCode::OK, "ok\n")))
        .route("/readyz", get(ready))
        .with_state((store.clone(), keys.clone()));
    let saml = hallkeep_saml_sign_in::Setup {
        ring: ring.clone(),
        reads: outgoing.clone(),
    };
    let apps = hallkeep_scim::Setup {
        sends: outgoing.clone(),
    };
    let api = hallkeep_api::Api::new(
        store.clone(),
        ring.clone(),
        post.clone(),
        Arc::new(saml),
        Arc::new(Drawn),
        Arc::new(apps),
        Arc::new(Records::new(domains.clone())),
    );
    let mcp = hallkeep_mcp::routes(store.clone(), address.as_str(), api.routes());
    let pages = hallkeep_signin::routes(
        store.with_patience(PAGE_PATIENCE),
        address,
        set_up,
        keys.clone(),
        ring.clone(),
        post.has_server(),
        hallkeep_signin::Others {
            domains,
            approves: api.approver(),
            lets_in: hallkeep_mcp::letting_in(store.with_patience(PAGE_PATIENCE), outgoing.clone()),
            sends: outgoing,
        },
    );
    let apps = hallkeep_oidc::routes(store.with_patience(PAGE_PATIENCE), Drawn, keys.clone());
    let saml_apps = hallkeep_saml_sign_in::routes(store.with_patience(PAGE_PATIENCE), Drawn, ring);
    let front_check = hallkeep_front_check::routes(store.with_patience(PAGE_PATIENCE), keys, Drawn);
    let console = hallkeep_console::routes(store.with_patience(PAGE_PATIENCE), Drawn);
    let all = health
        .merge(pages)
        .merge(apps)
        .merge(saml_apps)
        .merge(console)
        .merge(api.routes())
        .merge(front_check)
        .merge(mcp);
    limited(all, limits.request)
}

fn limited(routes: Router, limit: Duration) -> Router {
    routes
        .layer(from_fn_with_state(Bodies::default(), bodies::keep))
        .layer(from_fn_with_state(limit, limit_time))
        .layer(CatchPanicLayer::custom(panicked))
        .layer(from_fn(note))
}

/// What `/readyz` says while nobody can sign in to an app. `hallkeep ready` knows it by this.
pub fn unready(why: NoKeys) -> &'static str {
    match why {
        NoKeys::NotYet => "starting: there is no signing key yet\n",
        NoKeys::Closed => "the signing key does not open: the log says what to do\n",
        NoKeys::Stale => "the signing keys were not read for hours: the log says why\n",
    }
}

fn health(status: StatusCode, said: &'static str) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], said).into_response()
}

/// Before setup there is nothing to sign, and whoever sets it up has to reach it.
async fn ready(State((store, keys)): State<(Store, KeysNow)>) -> Response {
    let unavailable = StatusCode::SERVICE_UNAVAILABLE;
    let Ok(Ok(is_set_up)) = timeout(READY_LIMIT, store.is_set_up()).await else {
        return health(unavailable, "the database does not answer\n");
    };
    match Keys::now(&keys, OffsetDateTime::now_utc()) {
        Err(why) if is_set_up => health(unavailable, unready(why)),
        _ => health(StatusCode::OK, "ok\n"),
    }
}

/// What is dropped here lets go of its connection to the database, whatever state that is in.
async fn limit_time(State(limit): State<Duration>, request: Request, next: Next) -> Response {
    let asked = request.headers().clone();
    match timeout(limit, next.run(request)).await {
        Ok(response) => response,
        Err(_) => Problem::TookTooLong.answer(&asked),
    }
}

/// The panic itself has been written to the log by then.
fn panicked(_: Box<dyn Any + Send>) -> Response {
    Problem::failed("a request made Hallkeep panic").answer(&HeaderMap::new())
}

/// Writes down what was asked by the name of the route, because an address can hold a token.
async fn note(request: Request, next: Next) -> Response {
    let started = Instant::now();
    let method = request.method().clone();
    let route = request.extensions().get::<MatchedPath>().cloned();
    let route = route.as_ref().map_or("none", |route| route.as_str());
    let response = next.run(request).await;
    let status = response.status().as_u16();
    let ms = started.elapsed().as_millis();
    match route {
        "/healthz" | "/readyz" => {
            tracing::debug!(%method, route, status, ms, "answered");
        }
        _ => tracing::info!(%method, route, status, ms, "answered"),
    }
    response
}

/// Answers until `stop`, and then finishes what is under way. `came_from` says where a request comes
/// from, which a proxy may have a say in.
pub async fn run(
    listener: TcpListener,
    router: Router,
    limits: Limits,
    came_from: impl Fn(ConnectedFrom, &Request) -> CameFrom + Clone + Send + Sync + 'static,
    stop: impl Future<Output = ()>,
) {
    let mut server = http1::Builder::new();
    server
        .timer(TokioTimer::new())
        .header_read_timeout(limits.header)
        .max_buf_size(HEAD);
    // Made once: what is made for each connection is what thousands of them cost.
    let routes = TowerToHyperService::new(router);
    let open = Connections::default();
    let connections = GracefulShutdown::new();
    tokio::pin!(stop);
    loop {
        let (stream, from) = tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(accepted) => accepted,
                Err(error) => {
                    wait_out(&error, &open).await;
                    continue;
                }
            },
            () = &mut stop => break,
        };
        // Another makes room, or it is this one that has to go.
        let Some(open) = open.take(from.ip(), limits.open) else {
            continue;
        };
        let open = Arc::new(open);
        let reads = open.clone();
        let told_to_close = open.told_to_close();
        let connected_from = ConnectedFrom(from.ip().to_canonical());
        let (came_from, routes) = (came_from.clone(), routes.clone());
        let service = service_fn(move |request: hyper::Request<Incoming>| {
            let mut request = request.map(Body::new);
            let came_from = came_from(connected_from, &request);
            request.extensions_mut().insert(came_from);
            request.extensions_mut().insert(connected_from);
            let asks = open.asks(came_from.0);
            let has_body = !request.body().is_end_stream();
            if !has_body {
                open.works();
            } else {
                // `bodies` says when the last of it has come.
                request.extensions_mut().insert(open.clone());
            }
            let answer = routes.call(request);
            async move {
                let answer = answer.await?;
                // Nobody reads the body any more. hyper sees that only when it gets a turn before the answer: it
                // lets go of a short rest that is there already, and otherwise says `connection: close`.
                if has_body {
                    yield_now().await;
                }
                Ok::<_, Infallible>(answer.map(|body| Answer::new(body, asks)))
            }
        });
        let stream = Impatient::new(Socket::new(stream), Some(reads), limits.answer);
        let stream = TokioIo::new(stream);
        let connection = server.serve_connection(stream, service);
        let connection = connections.watch(connection);
        tokio::spawn(async move {
            tokio::select! {
                // A visitor who went away, or took too long. It is nothing to do anything about.
                ended = connection => if let Err(error) = ended {
                    tracing::debug!("a connection ended early: {error}");
                },
                () = told_to_close => tracing::debug!("a connection was closed to make room"),
            }
        });
    }
    drop(listener);
    if timeout(limits.end, connections.shutdown()).await.is_err() {
        tracing::warn!("some requests were not finished when Hallkeep stopped");
    }
}

/// One visitor who gives up is passed over. Anything else, such as no more open files, is there for
/// the next one too, so one is closed and it is given a moment.
async fn wait_out(error: &io::Error, open: &Connections) {
    if !matches!(
        error.kind(),
        io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset
    ) {
        tracing::error!("no connection can be taken at the moment: {error}");
        let wait = if open.close_one() { 10 } else { 1000 };
        sleep(Duration::from_millis(wait)).await;
    }
}

#[cfg(test)]
mod tests {
    use axum::Extension;
    use hallkeep_keys::READ_AGAIN_WITHIN;
    use hallkeep_store::testing::{Fixture, TestDatabase};
    use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
    use tokio::net::TcpStream;
    use tokio::sync::oneshot;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::keys::Opened;
    use crate::proxies::Proxies;

    /// For what is given up on. A machine that is busy with other things takes longer than this for an answer that is
    /// right, so a test of what is said has [`LIMITS`].
    const SHORT: Limits = Limits {
        request: Duration::from_millis(400),
        header: Duration::from_millis(400),
        answer: Duration::from_millis(400),
        open: 100,
        end: Duration::from_millis(1500),
    };

    /// Whoever asks again in time finds the salt there, however long that waits.
    #[test]
    fn a_salt_outlasts_every_request_that_can_need_it() {
        let kept = hallkeep_core::SALT_KEPT_FOR - hallkeep_core::ASKED_TWICE_WITHIN;
        assert!(kept >= LIMITS.request);
    }

    struct Running {
        address: String,
        stop: oneshot::Sender<()>,
        ended: JoinHandle<()>,
    }

    async fn serve(router: Router) -> Running {
        let proxies = Proxies::default();
        serve_behind(router, move |from, request| {
            proxies.came_from(from, request)
        })
        .await
    }

    async fn serve_behind(
        router: Router,
        came_from: impl Fn(ConnectedFrom, &Request) -> CameFrom + Clone + Send + Sync + 'static,
    ) -> Running {
        serve_within(router, SHORT, came_from).await
    }

    async fn serve_within(
        router: Router,
        limits: Limits,
        came_from: impl Fn(ConnectedFrom, &Request) -> CameFrom + Clone + Send + Sync + 'static,
    ) -> Running {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (stop, stopped) = oneshot::channel::<()>();
        let told = async { stopped.await.unwrap_or_default() };
        let ended = tokio::spawn(run(listener, router, limits, came_from, told));
        Running {
            address,
            stop,
            ended,
        }
    }

    impl Running {
        async fn send(&self, text: &str) -> TcpStream {
            let mut stream = TcpStream::connect(&self.address).await.unwrap();
            stream.write_all(text.as_bytes()).await.unwrap();
            stream
        }

        async fn get(&self, path: &str) -> String {
            let request =
                format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
            all(self.send(&request).await).await
        }
    }

    async fn all(mut stream: TcpStream) -> String {
        let mut said = String::new();
        stream.read_to_string(&mut said).await.unwrap();
        said
    }

    fn address() -> PublicAddress {
        "https://login.example.com".parse().unwrap()
    }

    /// Everything, before there are any signing keys.
    fn whole(store: &Store, limits: Limits) -> Router {
        without_keys(store, limits, NoKeys::NotYet)
    }

    fn without_keys(store: &Store, limits: Limits, why: NoKeys) -> Router {
        let (_, keys) = tokio::sync::watch::channel(Err(why));
        let ring = Arc::new(KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap());
        let outside = Outside {
            outgoing: crate::outgoing::outgoing(""),
            post: crate::mail::no_post(ring.clone()),
            domains: Domains::default(),
        };
        router(
            store,
            address(),
            Arc::default(),
            keys,
            ring,
            outside,
            limits,
        )
    }

    /// More requests than there are connections to the database, all of them given up on, and
    /// afterwards the next one is answered.
    #[tokio::test]
    async fn a_request_that_waits_for_the_database_ends_and_leaves_nothing_behind() {
        let fixture = Fixture::create().await;
        let server = serve(whole(&fixture.store, LIMITS)).await;
        // Without keys nothing is signed, and an app is told that it passes.
        let keys = server.get("/oauth/keys").await;
        assert!(keys.starts_with("HTTP/1.1 503"), "{keys}");
        assert!(keys.contains("temporarily_unavailable"), "{keys}");
        assert!(server.get("/sign-in").await.starts_with("HTTP/1.1 200"));
        let server = serve(whole(&fixture.store, SHORT)).await;
        fixture
            .database
            .run(
                "CREATE FUNCTION wait() RETURNS boolean LANGUAGE sql VOLATILE
                AS 'SELECT pg_sleep(600) IS NULL';
                CREATE POLICY slow ON issuers AS RESTRICTIVE FOR SELECT USING (wait())",
            )
            .await;
        let started = Instant::now();
        let mut asked = tokio::task::JoinSet::new();
        for _ in 0..30 {
            let request = "GET /sign-in HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n";
            asked.spawn(all(server.send(request).await));
        }
        for answer in asked.join_all().await {
            assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
            assert!(answer.contains("could not answer in time"));
        }
        assert!(started.elapsed() < Duration::from_secs(3));
        fixture
            .database
            .run(
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
                WHERE datname = current_database() AND query LIKE '%issuers%'
                    AND pid <> pg_backend_pid();
                DROP POLICY slow ON issuers",
            )
            .await;
        let mut answer = String::new();
        for _ in 0..20 {
            answer = server.get("/sign-in").await;
            if answer.starts_with("HTTP/1.1 200") {
                return;
            }
        }
        panic!("{answer}");
    }

    #[tokio::test]
    async fn health_says_whether_the_database_answers() {
        let database = TestDatabase::create().await;
        let store = Store::open(&database.url()).await.unwrap();
        let server = serve(whole(&store, LIMITS)).await;
        for path in ["/healthz", "/readyz"] {
            let answer = server.get(path).await;
            assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
            assert!(answer.contains("cache-control: no-store"));
        }
        let keys = server.get("/oauth/keys").await;
        assert!(keys.starts_with("HTTP/1.1 503"), "{keys}");
        assert!(keys.contains("Hallkeep is not set up yet"), "{keys}");
        drop(database);
        assert!(server.get("/healthz").await.starts_with("HTTP/1.1 200"));
        let answer = server.get("/readyz").await;
        assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
        assert!(answer.ends_with("the database does not answer\n"));
    }

    /// Between setup and the first signing key. Nobody is sent to look for a fault.
    #[tokio::test]
    async fn without_a_signing_key_hallkeep_says_that_it_is_starting() {
        let fixture = Fixture::create().await;
        let server = serve(whole(&fixture.store, LIMITS)).await;
        let page = "/oauth/sign-out?id_token_hint=hint";
        for (path, says) in [
            ("/readyz", unready(NoKeys::NotYet)),
            ("/oauth/keys", "Hallkeep is still starting. Try again"),
            (page, "<h1>Hallkeep is still starting"),
        ] {
            let answer = server.get(path).await;
            assert!(answer.starts_with("HTTP/1.1 503"), "{path}: {answer}");
            assert!(answer.contains(says), "{path}: {answer}");
            assert!(!answer.to_lowercase().contains("reference"), "{answer}");
            // A program that watches over it asks at its own pace.
            let again = answer.contains("retry-after: 3\r\n");
            assert_eq!(again, path != "/readyz", "{answer}");
        }
        // The program is well, and what needs no key goes on.
        for path in ["/healthz", "/sign-in"] {
            assert!(server.get(path).await.starts_with("HTTP/1.1 200"));
        }
    }

    /// That does not pass, so nobody is told to wait.
    #[tokio::test]
    async fn a_signing_key_that_does_not_open_is_for_whoever_runs_hallkeep() {
        let fixture = Fixture::create().await;
        let routes = without_keys(&fixture.store, LIMITS, NoKeys::Closed);
        let server = serve(routes).await;
        let page = "/oauth/sign-out?id_token_hint=hint";
        for (path, says) in [
            ("/readyz", unready(NoKeys::Closed)),
            ("/oauth/keys", "Whoever runs Hallkeep has to look at it"),
            (page, "<h1>Hallkeep cannot sign anyone in to an app"),
        ] {
            let answer = server.get(path).await;
            assert!(answer.starts_with("HTTP/1.1 503"), "{path}: {answer}");
            assert!(answer.contains(says), "{path}: {answer}");
            for wrong in ["starting", "in a moment", "temporarily", "retry-after"] {
                assert!(!answer.contains(wrong), "{path}: {answer}");
            }
        }
    }

    /// A copy that has lost its database for hours. `/readyz` says the same as the ways in.
    #[tokio::test]
    async fn signing_keys_that_were_not_read_for_hours_are_not_used() {
        let fixture = Fixture::create().await;
        // The fixture's own are no real ones.
        let real = "DELETE FROM key_ring_checks; DELETE FROM signing_keys";
        fixture.database.run(real).await;
        let ring = KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap();
        let opened = Opened::open(&fixture.database.url(), ring).await.unwrap();
        let (store, keys, ring) = (opened.store(), opened.keys(), opened.ring());
        let post = crate::mail::no_post(ring.clone());
        let outside = Outside {
            outgoing: crate::outgoing::outgoing(""),
            post,
            domains: Domains::default(),
        };
        let routes = router(
            store,
            address(),
            Arc::default(),
            keys,
            ring,
            outside,
            LIMITS,
        );
        let server = serve(routes).await;
        let now = OffsetDateTime::now_utc();
        for (read, status) in [(now - READ_AGAIN_WITHIN, 503), (now, 200)] {
            opened.rotate_signing_keys(read).await.unwrap();
            let answer = server.get("/oauth/keys").await;
            assert!(
                answer.starts_with(&format!("HTTP/1.1 {status}")),
                "{answer}"
            );
            assert!(!answer.contains("starting"), "{answer}");
            let ready = server.get("/readyz").await;
            assert!(ready.starts_with(&format!("HTTP/1.1 {status}")), "{ready}");
            assert_eq!(ready.ends_with(unready(NoKeys::Stale)), status == 503);
        }
    }

    /// Passes on what is said to the database, until it is stopped.
    async fn between(database: &TestDatabase) -> (JoinHandle<()>, String) {
        let url = database.url();
        let (before, rest) = url.rsplit_once('@').unwrap();
        let (server, name) = rest.split_once('/').unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let through = format!("{before}@{}/{name}", listener.local_addr().unwrap());
        let server = server.to_owned();
        let passing = tokio::spawn(async move {
            let mut open = tokio::task::JoinSet::new();
            loop {
                let (mut here, _) = listener.accept().await.unwrap();
                let server = server.clone();
                open.spawn(async move {
                    let mut there = TcpStream::connect(server).await.unwrap();
                    let _ = copy_bidirectional(&mut here, &mut there).await;
                });
            }
        });
        (passing, through)
    }

    #[tokio::test]
    async fn a_page_says_that_the_database_is_away_and_soon() {
        let database = TestDatabase::create().await;
        let (passing, url) = between(&database).await;
        let store = Store::open(&url).await.unwrap();
        // The API waits as long as the store does.
        let store = store.with_patience(Duration::from_secs(1));
        let server = serve(whole(&store, LIMITS)).await;
        assert!(server.get("/sign-in").await.contains("not set up yet"));
        passing.abort();
        let started = Instant::now();
        let answer = server.get("/sign-in").await;
        assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
        assert!(answer.contains("Hallkeep cannot reach its database"));
        let answer = server.get("/api/v1/me").await;
        assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
        assert!(answer.contains("application/problem+json"));
        assert!(answer.contains("database_unavailable"), "{answer}");
        assert!(started.elapsed() < Duration::from_secs(5));
        let started = Instant::now();
        let answer = server.get("/oauth/authorize").await;
        assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
        assert!(answer.contains("Hallkeep cannot reach its database"));
        let answer = server.get("/oauth/userinfo").await;
        assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
        let discovery = "/.well-known/openid-configuration";
        let answer = server.get(discovery).await;
        assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
        assert!(answer.contains("temporarily_unavailable"), "{answer}");
        // Both wait for it as long as a page does.
        assert!(started.elapsed() < 3 * PAGE_PATIENCE);
    }

    /// Whatever the request itself says of it.
    #[tokio::test]
    async fn a_request_comes_from_where_its_connection_does() {
        async fn says(Extension(CameFrom(from)): Extension<CameFrom>) -> String {
            from.to_string()
        }
        let server = serve(Router::new().route("/", get(says))).await;
        let request = "GET / HTTP/1.1\r\nHost: a\r\nX-Forwarded-For: 192.0.2.1\r\nForwarded: for=192.0.2.1\r\nConnection: close\r\n\r\n";
        let answer = all(server.send(request).await).await;
        assert!(answer.ends_with("127.0.0.1"), "{answer}");
    }

    /// The front check has to know which proxy asks, also when that proxy is believed about where the
    /// visitor is.
    #[tokio::test]
    async fn the_connection_is_known_whatever_a_proxy_is_believed_about() {
        async fn says(
            Extension(CameFrom(visitor)): Extension<CameFrom>,
            Extension(ConnectedFrom(proxy)): Extension<ConnectedFrom>,
        ) -> String {
            format!("{visitor} by {proxy}")
        }
        let proxies = Proxies::believing("127.0.0.1");
        let server = serve_behind(Router::new().route("/", get(says)), move |from, request| {
            proxies.came_from(from, request)
        });
        let server = server.await;
        let request =
            "GET / HTTP/1.1\r\nHost: a\r\nX-Forwarded-For: 192.0.2.1\r\nConnection: close\r\n\r\n";
        let answer = all(server.send(request).await).await;
        assert!(answer.ends_with("192.0.2.1 by 127.0.0.1"), "{answer}");
        // Whatever the visitor sent before it, as far as such a request is read at all.
        let long = [b',', 0xff].repeat(HEAD / 2 - 200);
        for written in [&b"\xff"[..], &long] {
            let before = &b"GET / HTTP/1.1\r\nHost: a\r\nX-Forwarded-For: "[..];
            let after = &b", 192.0.2.1\r\nConnection: close\r\n\r\n"[..];
            let mut stream = TcpStream::connect(&server.address).await.unwrap();
            let request = [before, written, after].concat();
            stream.write_all(&request).await.unwrap();
            let answer = all(stream).await;
            assert!(answer.ends_with("192.0.2.1 by 127.0.0.1"), "{answer}");
        }
    }

    #[tokio::test]
    async fn a_connection_that_says_nothing_is_closed() {
        let server = serve(Router::new()).await;
        let started = Instant::now();
        for said in ["", "GET / HTTP/1.1\r\nHost: a\r\n"] {
            let answer = all(server.send(said).await).await;
            assert!(!answer.contains("200"), "{answer}");
        }
        // One that has had its answer and asks for nothing more.
        let kept = "GET / HTTP/1.1\r\nHost: a\r\n\r\n";
        assert!(all(server.send(kept).await).await.contains("404"));
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    /// Refusal R25: more connections than can be open, and none of them says anything.
    #[tokio::test]
    async fn connections_that_say_nothing_keep_nobody_out() {
        let limits = Limits {
            header: Duration::from_secs(60),
            ..SHORT
        };
        let server = serve_within(Router::new(), limits, |ConnectedFrom(from), _: &_| {
            CameFrom(from)
        })
        .await;
        let mut idle = Vec::new();
        for _ in 0..120 {
            idle.push(TcpStream::connect(&server.address).await.unwrap());
        }
        assert!(server.get("/").await.starts_with("HTTP/1.1 404"));
        // The first made room, and the last is still there.
        let first = timeout(Duration::from_secs(5), idle[0].read_u8()).await;
        assert!(first.unwrap().is_err());
        let last = idle.pop().unwrap();
        assert!(
            last.try_read(&mut [0])
                .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
        );
    }

    /// Refusal R25: a visitor has the proxy hold all connections there are with requests that never
    /// end, and the next visitor behind it is answered.
    #[tokio::test]
    async fn a_visitor_does_not_fill_the_connections_of_a_proxy() {
        let limits = Limits {
            request: Duration::from_secs(60),
            ..SHORT
        };
        let proxies = Proxies::believing("127.0.0.1");
        let routes = Router::new().route("/", axum::routing::post(async |_: String| "read"));
        let server = serve_within(routes, limits, move |from, request| {
            proxies.came_from(from, request)
        });
        let server = server.await;
        let asks = |from: &str, body: &str| {
            format!(
                "POST / HTTP/1.1\r\nHost: a\r\nX-Forwarded-For: {from}\r\nContent-Length: 4\r\nConnection: close\r\n\r\n{body}"
            )
        };
        let mut held = Vec::new();
        for _ in 0..limits.open + 20 {
            held.push(server.send(&asks("203.0.113.9", "")).await);
        }
        for last in 1..=20 {
            let from = format!("192.0.2.{last}");
            let mut stream = server.send(&asks(&from, "body")).await;
            let mut said = String::new();
            let read = stream.read_to_string(&mut said).await;
            assert!(said.ends_with("read"), "{last}: {read:?} {said}");
        }
    }

    /// Refusal R55: strangers who each come from elsewhere fill all there are and send nothing more, and who
    /// was there before them is answered.
    #[tokio::test]
    async fn who_is_being_answered_does_not_make_room_for_who_keeps_it_waiting() {
        let limits = Limits {
            request: Duration::from_secs(60),
            header: Duration::from_secs(60),
            open: 20,
            ..SHORT
        };
        let (let_go, waits) = tokio::sync::watch::channel(false);
        let answers = async move || {
            let _ = waits.clone().wait_for(|go| *go).await;
            "answered"
        };
        let reads = answers.clone();
        let reads = axum::routing::post(async move |_: String| reads().await);
        let routes = Router::new().route("/", reads.get(answers));
        let from = |_, request: &Request| {
            CameFrom(request.headers()["from"].to_str().unwrap().parse().unwrap())
        };
        let server = serve_within(limited(routes, limits.request), limits, from).await;
        let asks = |from: &str, body: &str| {
            format!(
                "POST / HTTP/1.1\r\nHost: a\r\nFrom: {from}\r\nContent-Length: 4\r\nConnection: close\r\n\r\n{body}"
            )
        };
        let sent = server.send(&asks("192.0.2.1", "body")).await;
        let asked = "GET / HTTP/1.1\r\nHost: a\r\nFrom: 192.0.2.2\r\nConnection: close\r\n\r\n";
        let asked = server.send(asked).await;
        sleep(Duration::from_millis(50)).await;
        let mut strangers = Vec::new();
        for last in 1..=60 {
            let from = format!("203.0.113.{last}");
            strangers.push(server.send(&asks(&from, "")).await);
            // So that it is seen where this one is from before the next one comes.
            sleep(Duration::from_millis(5)).await;
        }
        let first = timeout(Duration::from_secs(5), strangers[0].read_u8()).await;
        assert!(first.unwrap().is_err());
        let_go.send(true).unwrap();
        for good in [sent, asked] {
            assert!(all(good).await.ends_with("answered"));
        }
    }

    /// Refusal R55: each connection can make Hallkeep keep that much.
    #[tokio::test]
    async fn a_head_has_room_for_long_cookies_and_an_end() {
        let from = |ConnectedFrom(from), _: &_| CameFrom(from);
        let server = serve_within(Router::new(), SHORT, from).await;
        for (length, says) in [(30_000, "HTTP/1.1 404"), (40_000, "HTTP/1.1 431")] {
            let cookies = "a".repeat(length);
            let request = format!(
                "GET / HTTP/1.1\r\nHost: a\r\nCookie: {cookies}\r\nConnection: close\r\n\r\n"
            );
            let mut stream = server.send(&request).await;
            let mut said = [0; 12];
            stream.read_exact(&mut said).await.unwrap();
            assert_eq!(str::from_utf8(&said).unwrap(), says);
        }
    }

    /// Refusal R55, over connections as they are. How room is made is tried in `bodies`.
    #[tokio::test]
    async fn requests_that_are_not_all_there_have_an_end_together() {
        const LONG: usize = 2 * 1024 * 1024;
        let limits = Limits {
            request: Duration::from_secs(60),
            ..SHORT
        };
        let reads = async |body: Body| {
            let read = axum::body::to_bytes(body, usize::MAX).await;
            read.map_or(0, |read| read.len()).to_string()
        };
        let routes = Router::new().route("/", axum::routing::post(reads));
        let routes = limited(routes, limits.request);
        let from = |ConnectedFrom(from), _: &_| CameFrom(from);
        let server = serve_within(routes, limits, from).await;
        let asks = |length: usize, sent: usize| {
            let body = "a".repeat(sent);
            format!(
                "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            )
        };
        // One more than there is room for from one network.
        let mut ended = tokio::task::JoinSet::new();
        for _ in 0..5 {
            let mut one = server.send(&asks(LONG, LONG - 1)).await;
            ended.spawn(async move {
                let mut said = [0; 12];
                one.read_exact(&mut said).await.map(|_| said)
            });
        }
        let said = timeout(Duration::from_secs(4), ended.join_next()).await;
        assert_eq!(&said.unwrap().unwrap().unwrap().unwrap(), b"HTTP/1.1 503");
        // What is short is answered all the while.
        let mut short = server.send(&asks(4, 4)).await;
        let mut said = String::new();
        short.read_to_string(&mut said).await.unwrap();
        assert!(said.ends_with("\r\n\r\n4"), "{said}");
    }

    /// Refusal R55, the other way round. What is too long is answered before the last of it has come, and that
    /// answer says that the connection goes, so whoever keeps connections does not ask the next thing on it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn who_sends_too_much_loses_neither_the_answer_nor_what_they_ask_next() {
        let routes = Router::new().route("/", axum::routing::post(async |sent: String| sent));
        let routes = routes.layer(axum::extract::DefaultBodyLimit::max(16 * 1024));
        let routes = limited(routes, LIMITS.request);
        let from = |ConnectedFrom(from), _: &_| CameFrom(from);
        let server = serve_within(routes, LIMITS, from).await;
        let to = format!("http://{}/", server.address);
        for length in [20_000, 100_000, 800_000, 3_000_000] {
            let program = reqwest::Client::new();
            for round in 0..100 {
                for (length, says) in [(length, 413), (4, 200)] {
                    let answer = program.post(&to).body("a".repeat(length)).send().await;
                    let answer =
                        answer.unwrap_or_else(|error| panic!("{round}, {length}: {error:?}"));
                    assert_eq!(answer.status().as_u16(), says);
                }
            }
        }
    }

    /// Of a body that nobody reads.
    #[tokio::test]
    async fn an_answer_says_that_the_connection_goes_when_the_rest_is_not_read() {
        let routes = Router::new().route("/", axum::routing::post(async || "not read"));
        let from = |ConnectedFrom(from), _: &_| CameFrom(from);
        let server = serve_within(routes, LIMITS, from).await;
        let asks = |length: usize, sent: &str| {
            format!("POST / HTTP/1.1\r\nHost: a\r\nContent-Length: {length}\r\n\r\n{sent}")
        };
        let mut long = server.send(&asks(100_000, "aaaa")).await;
        let mut said = vec![0; 1000];
        let read = long.read(&mut said).await.unwrap();
        let said = String::from_utf8_lossy(&said[..read]).into_owned();
        assert!(said.contains("\r\nconnection: close\r\n"), "{said}");
        // One that is there already is let go of, and the connection stays.
        let twice = format!("{}{}", asks(4, "aaaa"), asks(100_000, "aaaa"));
        let mut short = server.send(&twice).await;
        let mut said = String::new();
        while said.matches("not read").count() < 2 {
            let mut some = [0; 1000];
            let read = timeout(Duration::from_secs(5), short.read(&mut some)).await;
            let read = read.unwrap().unwrap();
            assert!(read > 0, "{said}");
            said += str::from_utf8(&some[..read]).unwrap();
        }
        assert_eq!(said.matches("connection: close").count(), 1, "{said}");
    }

    /// An answer without end, which says when nobody sends it any more.
    struct Endless {
        _gone: oneshot::Sender<()>,
    }

    impl axum::body::HttpBody for Endless {
        type Data = axum::body::Bytes;
        type Error = io::Error;

        fn poll_frame(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Option<io::Result<hyper::body::Frame<Self::Data>>>> {
            let some = axum::body::Bytes::from_static(&[b'a'; 100_000]);
            std::task::Poll::Ready(Some(Ok(hyper::body::Frame::data(some))))
        }
    }

    /// Refusal R55.
    #[tokio::test]
    async fn what_nobody_reads_goes_with_its_connection() {
        const LONG: usize = 8 * 1024 * 1024;
        let long = async || vec![b'a'; LONG];
        let server = serve(Router::new().route("/", get(long))).await;
        let mut stream = server.send("GET / HTTP/1.1\r\nHost: a\r\n\r\n").await;
        sleep(4 * SHORT.answer).await;
        let ended = stream.read_to_end(&mut Vec::new()).await;
        assert_eq!(ended.unwrap_err().kind(), io::ErrorKind::ConnectionReset);
    }

    #[tokio::test]
    async fn an_answer_that_nobody_reads_is_given_up_on() {
        for reads in [false, true] {
            let (gone, given_up) = oneshot::channel();
            let gone = Arc::new(std::sync::Mutex::new(Some(gone)));
            let endless = async move || {
                let _gone = gone.lock().unwrap().take().unwrap();
                Body::new(Endless { _gone })
            };
            let server = serve(Router::new().route("/", get(endless))).await;
            let mut stream = server.send("GET / HTTP/1.1\r\nHost: a\r\n\r\n").await;
            // One letter now and then is as good as none.
            let reading = async {
                loop {
                    sleep(Duration::from_millis(20)).await;
                    if reads {
                        let _ = stream.read_u8().await;
                    }
                }
            };
            tokio::select! {
                gone = timeout(Duration::from_secs(10), given_up) => {
                    assert!(gone.unwrap().is_err());
                }
                () = reading => {}
            }
        }
    }

    #[tokio::test]
    async fn a_request_that_never_stops_saying_what_it_is_is_refused() {
        let server = serve(Router::new()).await;
        let long = format!(
            "GET / HTTP/1.1\r\nHost: a\r\nX-Long: {}\r\n\r\n",
            "a".repeat(3 * HEAD)
        );
        let mut stream = TcpStream::connect(&server.address).await.unwrap();
        // It can have been refused before all of it was sent.
        let _ = stream.write_all(long.as_bytes()).await;
        let mut said = [0; 12];
        stream.read_exact(&mut said).await.unwrap();
        assert_eq!(&said, b"HTTP/1.1 431");
    }

    #[tokio::test]
    async fn a_panic_ends_its_own_request_only() {
        async fn breaks() -> Response {
            panic!("on purpose")
        }
        let routes = Router::new().route("/", get(breaks));
        let server = serve(limited(routes, SHORT.request)).await;
        for _ in 0..2 {
            let answer = server.get("/").await;
            assert!(answer.starts_with("HTTP/1.1 500"), "{answer}");
            assert!(answer.contains("Something went wrong here"));
            assert!(!answer.contains("on purpose"));
        }
    }

    #[tokio::test]
    async fn the_end_waits_for_what_is_under_way_and_not_forever() {
        for (takes, finished) in [(700, true), (60_000, false)] {
            let slow = async move || {
                sleep(Duration::from_millis(takes)).await;
                "done"
            };
            let server = serve(Router::new().route("/", get(slow))).await;
            let request = "GET / HTTP/1.1\r\nHost: a\r\n\r\n";
            let waiting = tokio::spawn(all(server.send(request).await));
            sleep(Duration::from_millis(100)).await;
            server.stop.send(()).unwrap();
            sleep(Duration::from_millis(100)).await;
            assert!(TcpStream::connect(&server.address).await.is_err());
            let ended = timeout(Duration::from_secs(3), server.ended).await;
            ended.unwrap().unwrap();
            if finished {
                assert!(waiting.await.unwrap().ends_with("done"));
            }
        }
    }
}
