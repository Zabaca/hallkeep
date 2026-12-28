//! What is kept of requests that are not all there yet (refusal R55).
//!
//! What somebody sends is kept until the last of it has come, and mostly nobody knows by then who they
//! are. So there is an end to what is kept for all of them together. The first bytes of each count for
//! nothing: all that anyone sends to sign in fits into those, so nobody who signs in waits for room or is
//! ended for it.
//!
//! When there is no room, the request that kept the most for the longest is ended, and not the one that
//! came last: whoever fills it up is in their own way.

use std::collections::HashMap;
use std::future::poll_fn;
use std::mem;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use axum::BoxError;
use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use hallkeep_api::Code;
use hallkeep_core::CameFrom;
use hallkeep_signin::Problem;
use hyper::body::{Frame, SizeHint};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep};

use crate::connections::{Connection, network};

/// How much of a body counts for nothing. What a page or an app sends to sign somebody in has a few
/// thousand bytes at most.
const FREE: usize = 8 * 1024;
/// What is kept beyond that, of all requests together...
const MOST: usize = 32 * 1024 * 1024;
/// ...and of those from one network.
const OF_ONE_NETWORK: usize = MOST / 4;
/// Whoever sends more than is free sends at least `FREE` in this time, which the slowest phone does.
const LOOKS_AFTER: Duration = Duration::from_secs(5);

/// The room for all bodies.
#[derive(Clone, Default)]
pub struct Bodies(Arc<Mutex<Kept>>);

#[derive(Default)]
struct Kept {
    last: u64,
    bytes: usize,
    of: HashMap<IpAddr, Network>,
}

#[derive(Default)]
struct Network {
    bytes: usize,
    requests: HashMap<u64, One>,
}

/// A request that needs room.
struct One {
    bytes: usize,
    since: Instant,
    arriving: Arc<Arriving>,
}

/// What a request and its body know of each other.
#[derive(Default)]
struct Arriving {
    bytes: AtomicUsize,
    is_all_there: AtomicBool,
    is_ended: AtomicBool,
    ended: Notify,
}

/// The room of one request, until its answer is made.
struct Room {
    all: Bodies,
    network: IpAddr,
    number: u64,
    arriving: Arc<Arriving>,
}

impl Bodies {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn room(&self, from: IpAddr) -> Arc<Room> {
        let mut kept = self.kept();
        kept.last += 1;
        Arc::new(Room {
            all: self.clone(),
            network: network(from),
            number: kept.last,
            arriving: Arc::default(),
        })
    }
}

impl Kept {
    /// Ends the request that kept the most for the longest, of those that are not all there: of this
    /// network, or of the one that keeps the most. What is all there is worked on and ends by itself.
    fn end_one(&mut self, of: Option<IpAddr>) -> bool {
        let arrives = |one: &One| !one.arriving.is_all_there.load(Ordering::Relaxed);
        let networks = self.of.iter_mut().filter(|(network, kept)| {
            of.is_none_or(|of| of == **network) && kept.requests.values().any(arrives)
        });
        let Some((&network, kept)) = networks.max_by_key(|(_, kept)| kept.bytes) else {
            return false;
        };
        let requests = kept.requests.iter().filter(|(_, one)| arrives(one));
        let weighs = |one: &One| one.since.elapsed().as_millis().max(1) * one.bytes as u128;
        let Some(number) = requests.max_by_key(|(_, one)| weighs(one)).map(|(n, _)| *n) else {
            return false;
        };
        if let Some(one) = self.forget(network, number) {
            one.arriving.end();
        }
        true
    }

    fn forget(&mut self, network: IpAddr, number: u64) -> Option<One> {
        let kept = self.of.get_mut(&network)?;
        let one = kept.requests.remove(&number)?;
        kept.bytes -= one.bytes;
        self.bytes -= one.bytes;
        if kept.requests.is_empty() {
            self.of.remove(&network);
        }
        Some(one)
    }
}

impl Arriving {
    /// What came of it is let go of, and [`Arriving::given_up`] says so.
    fn end(&self) {
        self.is_ended.store(true, Ordering::Relaxed);
        self.ended.notify_one();
    }

    /// Waits until it is ended, or comes too slowly.
    async fn given_up(&self) {
        let slow = async {
            let mut before = 0;
            loop {
                sleep(LOOKS_AFTER).await;
                let bytes = self.bytes.load(Ordering::Relaxed);
                let is_slow = bytes > FREE && bytes - before < FREE;
                if is_slow && !self.is_all_there.load(Ordering::Relaxed) {
                    return;
                }
                before = bytes;
            }
        };
        tokio::select! {
            () = self.ended.notified() => {}
            () = slow => {}
        }
    }
}

impl Room {
    /// Takes so many bytes more. Not when this request was ended for it.
    fn take(&self, more: usize) -> bool {
        let before = self.arriving.bytes.fetch_add(more, Ordering::Relaxed);
        let counts = (before + more).saturating_sub(FREE.max(before));
        if counts == 0 {
            return !self.arriving.is_ended.load(Ordering::Relaxed);
        }
        let mut kept = self.all.kept();
        // It is ended with this lock held, so nothing is counted for it afterwards.
        if self.arriving.is_ended.load(Ordering::Relaxed) {
            return false;
        }
        let network = kept.of.entry(self.network).or_default();
        let one = network.requests.entry(self.number).or_insert_with(|| One {
            bytes: 0,
            since: Instant::now(),
            arriving: self.arriving.clone(),
        });
        one.bytes += counts;
        network.bytes += counts;
        kept.bytes += counts;
        while kept
            .of
            .get(&self.network)
            .is_some_and(|network| network.bytes > OF_ONE_NETWORK)
            && kept.end_one(Some(self.network))
        {}
        while kept.bytes > MOST && kept.end_one(None) {}
        !self.arriving.is_ended.load(Ordering::Relaxed)
    }

    /// Says that the last of it came, so that it is worked on and not ended any more. Not when it was ended
    /// just before that.
    fn is_all_there(&self) -> bool {
        let _kept = self.all.kept();
        let is_ended = self.arriving.is_ended.load(Ordering::Relaxed);
        self.arriving
            .is_all_there
            .store(!is_ended, Ordering::Relaxed);
        !is_ended
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        self.all.kept().forget(self.network, self.number);
    }
}

/// A body of which all that came is counted. It is given on in pieces of a size of our own: one that comes a
/// letter at a time would take thirty times its length.
struct Counted {
    body: Body,
    room: Arc<Room>,
    connection: Option<Arc<Connection>>,
    piece: Vec<u8>,
    /// What came first, until it is given on.
    first: Option<Option<Result<Frame<Bytes>, BoxError>>>,
}

impl Counted {
    /// Waits until as much has come as is free, or all of it.
    async fn begins(&mut self) {
        self.first = Some(poll_fn(|context| Pin::new(&mut *self).poll_frame(context)).await);
    }
}

impl HttpBody for Counted {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        let this = self.get_mut();
        if let Some(first) = this.first.take() {
            return Poll::Ready(first);
        }
        loop {
            match ready!(Pin::new(&mut this.body).poll_frame(context)) {
                Some(Ok(frame)) => {
                    let Ok(data) = frame.into_data() else {
                        continue;
                    };
                    if !this.room.take(data.len()) {
                        // Whoever waits for `Arriving::given_up` answers.
                        this.piece = Vec::new();
                        return Poll::Pending;
                    }
                    this.piece.extend_from_slice(&data);
                    if this.piece.len() >= FREE {
                        let piece = mem::take(&mut this.piece).into();
                        return Poll::Ready(Some(Ok(Frame::data(piece))));
                    }
                }
                Some(Err(error)) => return Poll::Ready(Some(Err(error.into()))),
                None => {
                    if !this.room.is_all_there() {
                        return Poll::Pending;
                    }
                    if let Some(connection) = this.connection.take() {
                        connection.works();
                    }
                    let piece = mem::take(&mut this.piece);
                    let last = (!piece.is_empty()).then(|| Ok(Frame::data(piece.into())));
                    return Poll::Ready(last);
                }
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.first.is_none() && self.piece.is_empty() && self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        let first = self.first.iter().flatten().flatten();
        let first = first.filter_map(Frame::data_ref).map(Bytes::len);
        let here = (self.piece.len() + first.sum::<usize>()) as u64;
        let comes = self.body.size_hint();
        let mut hint = SizeHint::new();
        hint.set_lower(comes.lower() + here);
        if let Some(upper) = comes.upper() {
            hint.set_upper(upper + here);
        }
        hint
    }
}

/// Lets a request in as far as there is room for what it sends.
pub async fn keep(State(bodies): State<Bodies>, request: Request, next: Next) -> Response {
    let from = request.extensions().get::<CameFrom>().copied();
    let (Some(CameFrom(from)), false) = (from, request.body().is_end_stream()) else {
        return next.run(request).await;
    };
    let room = bodies.room(from);
    let connection = request.extensions().get::<Arc<Connection>>().cloned();
    let arriving = room.arriving.clone();
    let path = request.uri().path();
    let is_api = path.starts_with("/api/");
    let has_key = is_api || path == "/mcp";
    let asked = request.headers().clone();
    let (parts, body) = request.into_parts();
    // The room is kept here too, since what was read counts until the answer is made.
    let mut body = Counted {
        body,
        room: room.clone(),
        connection,
        piece: Vec::new(),
        first: None,
    };
    // What works on a request takes 20 KB by itself, so that begins when there is something to work on. A key
    // is judged before, and who has none that is right is told without a word of the body.
    let answers = async {
        if !has_key {
            body.begins().await;
        }
        next.run(Request::from_parts(parts, Body::new(body))).await
    };
    tokio::select! {
        biased;
        () = arriving.given_up() => given_up_on(is_api, &asked),
        answer = answers => answer,
    }
}

fn given_up_on(is_api: bool, asked: &HeaderMap) -> Response {
    let mut answer = if is_api {
        hallkeep_api::Problem::new(
            Code::TookTooLong,
            "This was sent too slowly, or too much is being sent to Hallkeep at the moment. Nothing was changed.",
            "Send it again in a moment, one after another when there are several.",
        )
        .into_response()
    } else {
        Problem::TookTooLong.answer(asked)
    };
    let headers = answer.headers_mut();
    headers.insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
    // The rest of it is not read any more.
    headers.insert(header::CONNECTION, HeaderValue::from_static("close"));
    answer
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::http::StatusCode;
    use axum::middleware::from_fn_with_state;
    use axum::routing::post;
    use tokio::sync::mpsc::{Receiver, Sender, channel};
    use tokio::task::{JoinHandle, yield_now};
    use tower_service::Service;

    use super::*;

    /// A body that comes as a test sends it.
    struct Comes(Receiver<Bytes>);

    impl HttpBody for Comes {
        type Data = Bytes;
        type Error = BoxError;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            context: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
            let next = ready!(self.0.poll_recv(context));
            Poll::Ready(next.map(|data| Ok(Frame::data(data))))
        }
    }

    struct Sends {
        body: Option<Sender<Bytes>>,
        answer: JoinHandle<Response>,
    }

    impl Sends {
        async fn send(&self, bytes: usize) {
            // Nobody takes it any more when the request was ended.
            let _ = self
                .body
                .as_ref()
                .unwrap()
                .send(vec![b'a'; bytes].into())
                .await;
            settled().await;
        }

        fn is_ended(&self) -> bool {
            self.answer.is_finished()
        }

        /// Sends no more, and gives the answer.
        async fn end(mut self) -> (StatusCode, Bytes) {
            self.body = None;
            let answer = self.answer.await.unwrap();
            let status = answer.status();
            let said = axum::body::to_bytes(answer.into_body(), usize::MAX).await;
            (status, said.unwrap())
        }
    }

    async fn settled() {
        for _ in 0..20 {
            yield_now().await;
        }
    }

    struct Server {
        bodies: Bodies,
        routes: Router,
    }

    impl Server {
        /// It answers with how many bytes came, after as long as the address says.
        fn new() -> Self {
            let bodies = Bodies::default();
            let answer = async |sent: Bytes| sent.len().to_string();
            let works = async |sent: Bytes| {
                sleep(Duration::from_secs(60)).await;
                sent.len().to_string()
            };
            let routes = Router::new()
                .route("/", post(answer))
                .route("/works", post(works))
                .route("/at-once", post(async || "at once"))
                .route("/api/v1/at-once", post(async || "at once"))
                .route("/api/v1/any", post(answer))
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(from_fn_with_state(bodies.clone(), keep));
            Self { bodies, routes }
        }

        async fn asks(&self, path: &str, from: &str) -> Sends {
            let (body, comes) = channel(1);
            let mut request = Request::post(path).body(Body::new(Comes(comes))).unwrap();
            let from = CameFrom(from.parse().unwrap());
            request.extensions_mut().insert(from);
            let mut routes = self.routes.clone();
            let answer = tokio::spawn(async move { routes.call(request).await.unwrap() });
            settled().await;
            Sends {
                body: Some(body),
                answer,
            }
        }

        fn kept(&self) -> usize {
            let kept = self.bodies.kept();
            let networks = kept.of.values().map(|network| network.bytes);
            assert_eq!(networks.sum::<usize>(), kept.bytes);
            for network in kept.of.values() {
                let requests = network.requests.values().map(|one| one.bytes);
                assert_eq!(requests.sum::<usize>(), network.bytes);
            }
            kept.bytes
        }
    }

    const LARGE: usize = 1024 * 1024;

    /// Refusal R55. What works on a request takes more than its first bytes, and a key is judged without them.
    #[tokio::test]
    async fn work_begins_when_there_is_something_to_work_on() {
        let server = Server::new();
        let page = server.asks("/at-once", "192.0.2.1").await;
        page.send(FREE - 1).await;
        assert!(!page.is_ended());
        page.send(1).await;
        assert!(page.is_ended());
        let short = server.asks("/", "192.0.2.1").await;
        short.send(100).await;
        assert_eq!(short.end().await, (StatusCode::OK, "100".into()));
        assert!(server.asks("/api/v1/at-once", "192.0.2.1").await.is_ended());
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_fills_it_up_makes_room_and_not_who_comes_last() {
        let server = Server::new();
        let mut held = Vec::new();
        // Each of four networks has its quarter, and more is at its own cost.
        for network in 1..=4 {
            for number in 0..10 {
                // The last of them has an address for each.
                let from = match network {
                    4 => format!("2001:db8::{number}"),
                    _ => format!("192.0.2.{network}"),
                };
                let one = server.asks("/", &from).await;
                one.send(FREE + LARGE).await;
                assert!(server.kept() <= MOST);
                held.push((network, number, one));
                tokio::time::advance(Duration::from_millis(10)).await;
            }
        }
        let is_ended = |held: &[(i32, i32, Sends)]| -> Vec<_> {
            let ended = held.iter().filter(|(.., one)| one.is_ended());
            ended
                .map(|(network, number, _)| (*network, *number))
                .collect()
        };
        // The first two of each made room for its last two.
        let first: Vec<_> = (1..=4).flat_map(|of| [(of, 0), (of, 1)]).collect();
        assert_eq!(is_ended(&held), first);
        assert_eq!(server.kept(), MOST);

        // Now there is no room, and someone else gets some.
        let other = server.asks("/", "203.0.113.9").await;
        other.send(FREE + 3 * LARGE).await;
        assert!(!other.is_ended() && server.kept() <= MOST);
        assert_eq!(is_ended(&held).len(), first.len() + 3);
        let (status, said) = other.end().await;
        assert_eq!(
            (status, &*said),
            (StatusCode::OK, (FREE + 3 * LARGE).to_string().as_bytes())
        );

        // Those that were not ended are taken as they came, and leave nothing behind.
        for (.., one) in held {
            let is_ended = one.is_ended();
            let (status, _) = one.end().await;
            let expected = if is_ended {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::OK
            };
            assert_eq!(status, expected);
        }
        assert_eq!(server.kept(), 0);
        assert!(server.bodies.kept().of.is_empty());
    }

    /// All that is sent to sign in fits into what is free.
    #[tokio::test(start_paused = true)]
    async fn what_is_free_is_never_counted_or_ended() {
        let server = Server::new();
        let small = server.asks("/", "192.0.2.1").await;
        small.send(FREE).await;
        assert_eq!(server.kept(), 0);
        let mut held = Vec::new();
        for _ in 0..20 {
            let one = server.asks("/", "192.0.2.1").await;
            one.send(FREE + LARGE).await;
            held.push(one);
        }
        let late = server.asks("/", "192.0.2.1").await;
        late.send(FREE).await;
        // Neither to make room nor for its time, for which the server has another limit.
        sleep(3 * LOOKS_AFTER).await;
        for one in [small, late] {
            assert_eq!(one.end().await.0, StatusCode::OK);
        }
        assert!(held.iter().all(Sends::is_ended));
    }

    #[tokio::test(start_paused = true)]
    async fn who_sends_too_slowly_is_ended() {
        let server = Server::new();
        let (slow, enough) = (
            server.asks("/", "192.0.2.1").await,
            server.asks("/api/v1/any", "192.0.2.1").await,
        );
        for one in [&slow, &enough] {
            one.send(FREE + 1).await;
        }
        for _ in 0..3 {
            sleep(LOOKS_AFTER / 2).await;
            slow.send(FREE / 4).await;
            enough.send(FREE / 2).await;
            sleep(LOOKS_AFTER / 2).await;
            enough.send(FREE / 2).await;
        }
        assert!(slow.is_ended() && !enough.is_ended());
        assert_eq!(slow.answer.await.unwrap().headers()["retry-after"], "5");
        // Then it says nothing more, and is told in the words of the API.
        sleep(2 * LOOKS_AFTER).await;
        assert!(enough.is_ended());
        let (status, said) = enough.end().await;
        let said: serde_json::Value = serde_json::from_slice(&said).unwrap();
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(said["code"], "took_too_long");
        assert_eq!(server.kept(), 0);
    }

    /// What is worked on can have changed something already.
    #[tokio::test(start_paused = true)]
    async fn what_is_all_there_counts_and_is_not_ended() {
        let server = Server::new();
        let mut works = Vec::new();
        for _ in 0..8 {
            let mut one = server.asks("/works", "192.0.2.1").await;
            one.send(FREE + LARGE).await;
            one.body = None;
            settled().await;
            works.push(one);
        }
        assert_eq!(server.kept(), OF_ONE_NETWORK);
        // The next of theirs has to go, and somebody else's has not.
        let (next, other) = (
            server.asks("/", "192.0.2.1").await,
            server.asks("/", "192.0.2.2").await,
        );
        next.send(FREE + 1).await;
        other.send(FREE + LARGE).await;
        assert!(next.is_ended() && !other.is_ended());
        for one in works {
            assert_eq!(one.end().await.0, StatusCode::OK);
        }
    }

    /// One letter at a time, each would be kept in a place of its own.
    #[tokio::test]
    async fn what_comes_in_letters_is_kept_in_pieces() {
        let (body, comes) = channel(FREE + 10);
        for _ in 0..FREE + 10 {
            body.send(Bytes::from_static(b"a")).await.unwrap();
        }
        drop(body);
        let room = Bodies::default().room("192.0.2.1".parse().unwrap());
        let mut counted = Counted {
            body: Body::new(Comes(comes)),
            room,
            connection: None,
            piece: Vec::new(),
            first: None,
        };
        let mut pieces = Vec::new();
        while let Some(piece) =
            std::future::poll_fn(|context| Pin::new(&mut counted).poll_frame(context)).await
        {
            pieces.push(piece.unwrap().into_data().unwrap().len());
        }
        assert_eq!(pieces, [FREE, 10]);
    }
}
