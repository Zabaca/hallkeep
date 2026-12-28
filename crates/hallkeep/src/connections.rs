//! How many connections are open, and which one goes when there is no room for another (ticket 10b).
//!
//! Anyone can open thousands and say nothing. A limit for each address would shut out an office, so
//! there is none: whoever has the most gives way, one that asks for nothing first. So a machine that
//! fills all there are is only in its own way.
//!
//! A proxy that is believed holds the connections of everyone behind it. While one of them works it is
//! the visitor's for whom it does, and otherwise the proxy's. So a visitor who has the proxy open
//! thousands gives way as they would without it, and a proxy that nobody named is as one visitor.

use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::{Duration, Instant};

use axum::BoxError;
use axum::body::{Body, Bytes, HttpBody};
use hyper::body::{Frame, SizeHint};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Notify;
use tokio::time::{Sleep, sleep};

/// How many can be open at most. One that asks for nothing takes some 20 KiB.
const MOST: u32 = 4000;
/// Open files for all else: the database, the log, what Hallkeep asks of others.
const KEPT: u32 = 256;
/// Bytes that are read from a connection at once. hyper begins with room for one more than that. Each time
/// that is filled, it takes twice the room for the next read and keeps it, up to the longest head, beside
/// all that is counted of a body.
const READ_AT_ONCE: usize = 8 * 1024 - 1;

/// How many connections can be open here, for which Hallkeep asks the system for as many open files
/// as it needs. Where it may have only a few, half of them are for connections.
pub fn most_open() -> usize {
    let wanted = u64::from(MOST + KEPT);
    let limit = getrlimit(Resource::Nofile);
    let most = limit.maximum.map_or(wanted, |most| most.min(wanted));
    let mut files = limit.current.unwrap_or(u64::MAX);
    if files < most {
        let more = Rlimit {
            current: Some(most),
            ..limit
        };
        if setrlimit(Resource::Nofile, more).is_ok() {
            files = most;
        }
    }
    let room = files.saturating_sub(KEPT.into()).max(files / 2);
    usize::try_from(room.min(MOST.into())).unwrap_or(usize::MAX)
}

/// The address, or the /64 network of an IPv6 one, which one customer has to themselves.
pub fn network(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(address) => IpAddr::V6((address.to_bits() >> 64 << 64).into()),
        address @ IpAddr::V4(_) => address,
    }
}

/// All that are open.
#[derive(Clone, Default)]
pub struct Connections(Arc<Mutex<Open>>);

#[derive(Default)]
struct Open {
    last: u64,
    of: HashMap<IpAddr, HashMap<u64, One>>,
    count: usize,
}

struct One {
    /// Whether it waits for an answer or is being given one.
    works: bool,
    /// Since when it does, or does not.
    since: Instant,
    close: Arc<Notify>,
}

/// A connection, which is open until this is dropped.
pub struct Connection {
    all: Connections,
    /// Where it was opened from.
    opened_from: IpAddr,
    /// Whose it is now.
    network: Mutex<IpAddr>,
    number: u64,
    close: Arc<Notify>,
}

impl Connections {
    fn open(&self) -> MutexGuard<'_, Open> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes one more, for which another is closed when there are `most`. None when it is this one that
    /// has to go: all that are open work, and most are of its own network.
    pub fn take(&self, from: IpAddr, most: usize) -> Option<Connection> {
        let network = network(from);
        let mut open = self.open();
        if open.count >= most && !open.close_one(Some(network)) {
            return None;
        }
        open.last += 1;
        open.count += 1;
        let (number, close) = (open.last, Arc::new(Notify::new()));
        let one = One {
            works: false,
            since: Instant::now(),
            close: close.clone(),
        };
        open.of.entry(network).or_default().insert(number, one);
        drop(open);
        Some(Connection {
            all: self.clone(),
            opened_from: network,
            network: Mutex::new(network),
            number,
            close,
        })
    }

    /// Closes one when the system has no more to give. Says whether there was one.
    pub fn close_one(&self) -> bool {
        self.open().close_one(None)
    }
}

impl Open {
    fn close_one(&mut self, room_for: Option<IpAddr>) -> bool {
        let most = self
            .of
            .iter()
            .max_by_key(|(_, connections)| connections.len());
        let Some((&network, connections)) = most else {
            return false;
        };
        let first = connections
            .iter()
            .filter(|(_, one)| !one.works || room_for != Some(network))
            .min_by_key(|(_, one)| (one.works, one.since));
        let Some((&number, one)) = first else {
            return false;
        };
        one.close.notify_one();
        // Not when it has gone: the next one would close it again.
        self.remove(network, number);
        true
    }

    fn remove(&mut self, network: IpAddr, number: u64) -> Option<One> {
        let connections = self.of.get_mut(&network)?;
        let one = connections.remove(&number)?;
        self.count -= 1;
        if connections.is_empty() {
            self.of.remove(&network);
        }
        Some(one)
    }
}

impl Connection {
    /// Waits until this one has to go.
    pub fn told_to_close(&self) -> impl Future<Output = ()> + use<> {
        let close = self.close.clone();
        async move { close.notified().await }
    }

    /// From here on it works for whoever asks from there, until this is dropped.
    pub fn works(self: &Arc<Self>, asks_from: IpAddr) -> Works {
        self.note(true, network(asks_from));
        Works(self.clone())
    }

    fn network(&self) -> MutexGuard<'_, IpAddr> {
        self.network.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn note(&self, works: bool, whose: IpAddr) {
        let mut open = self.all.open();
        let mut network = self.network();
        // One that was told to go is not among them any more.
        if let Some(mut one) = open.remove(*network, self.number) {
            (one.works, one.since) = (works, Instant::now());
            open.of.entry(whose).or_default().insert(self.number, one);
            open.count += 1;
            *network = whose;
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let mut open = self.all.open();
        open.remove(*self.network(), self.number);
    }
}

pub struct Works(Arc<Connection>);

impl Drop for Works {
    fn drop(&mut self) {
        self.0.note(false, self.0.opened_from);
    }
}

/// An answer, and that its connection works until all of it was taken over to be sent.
pub struct Answer {
    body: Body,
    _works: Works,
}

impl Answer {
    pub fn new(body: Body, works: Works) -> Self {
        Self {
            body,
            _works: works,
        }
    }
}

impl HttpBody for Answer {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        Pin::new(&mut self.body)
            .poll_frame(context)
            .map_err(Into::into)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// A connection that ends when what is written to it is not read for so long. The time counts from
/// when the other side takes no more until all is written, so reading one letter now and then does
/// not help.
pub struct Impatient<T> {
    inner: T,
    limit: Duration,
    waits: Option<Pin<Box<Sleep>>>,
}

impl<T: AsyncWrite + Unpin> Impatient<T> {
    pub fn new(inner: T, limit: Duration) -> Self {
        Self {
            inner,
            limit,
            waits: None,
        }
    }

    fn write(
        &mut self,
        context: &mut Context<'_>,
        write: impl FnOnce(Pin<&mut T>, &mut Context<'_>) -> Poll<io::Result<usize>>,
    ) -> Poll<io::Result<usize>> {
        let written = write(Pin::new(&mut self.inner), context);
        if written.is_pending() && self.waits.is_none() {
            self.waits = Some(Box::pin(sleep(self.limit)));
        }
        if let Some(waits) = &mut self.waits
            && waits.as_mut().poll(context).is_ready()
        {
            return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
        }
        written
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Impatient<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let most = buffer.remaining().min(READ_AT_ONCE);
        let mut some = ReadBuf::new(buffer.initialize_unfilled_to(most));
        ready!(Pin::new(&mut self.inner).poll_read(context, &mut some))?;
        let read = some.filled().len();
        buffer.advance(read);
        Poll::Ready(Ok(()))
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Impatient<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.write(context, |inner, context| inner.poll_write(context, data))
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        data: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        self.write(context, |inner, context| {
            inner.poll_write_vectored(context, data)
        })
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    /// Asked for when all has been written.
    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        ready!(Pin::new(&mut self.inner).poll_flush(context))?;
        self.waits = None;
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    /// Whether each of these is open.
    fn open(connections: &[&Arc<Connection>]) -> Vec<bool> {
        let there = connections.iter().map(|one| {
            let all = one.all.open();
            let of = all.of.get(&one.network());
            of.is_some_and(|of| of.contains_key(&one.number))
        });
        there.collect()
    }

    /// Refusal R55. hyper keeps the room that its longest read took, for each connection.
    #[tokio::test]
    async fn a_connection_is_read_a_little_at_a_time() {
        let sent = vec![b'a'; 3 * READ_AT_ONCE];
        let (mut sends, comes) = tokio::io::duplex(sent.len());
        tokio::io::AsyncWriteExt::write_all(&mut sends, &sent)
            .await
            .unwrap();
        drop(sends);
        let mut reads = Impatient::new(comes, Duration::from_secs(1));
        let (mut all, mut times) = (Vec::new(), 0);
        for _ in 0..10 {
            let mut some = vec![0; 64 * 1024];
            let read = tokio::io::AsyncReadExt::read(&mut reads, &mut some).await;
            let read = read.unwrap();
            assert!(read <= READ_AT_ONCE);
            all.extend_from_slice(&some[..read]);
            times += usize::from(read > 0);
        }
        assert_eq!((all, times), (sent, 3));
    }

    #[test]
    fn whoever_has_the_most_makes_room() {
        let all = Connections::default();
        let take = |from: &str| all.take(at(from), 5).map(Arc::new);
        let other = take("192.0.2.1").unwrap();
        // One customer, with an address for each.
        let [first, second, third, fourth] =
            [1, 2, 3, 4].map(|last| take(&format!("2001:db8::{last}")).unwrap());
        // The one that has asked for nothing for longest, which is not the one opened first.
        let works = |one: &Arc<Connection>| one.works(one.opened_from);
        drop(works(&first));
        let new = take("192.0.2.2").unwrap();
        assert_eq!(open(&[&other, &first, &third, &fourth, &new]), [true; 5]);
        assert_eq!(open(&[&second]), [false]);
        // Ones that work go last, and never for another of the same network.
        let working = [&first, &third, &fourth].map(works);
        assert!(take("2001:db8::5").is_none());
        let newer = take("192.0.2.3").unwrap();
        assert_eq!(open(&[&first, &third, &fourth]), [false, true, true]);
        drop(working);
        // What was closed is not counted twice when it has gone.
        drop((first, second));
        assert_eq!(all.open().count, 5);
        drop((other, third, fourth, new, newer));
        assert_eq!(all.open().count, 0);
        assert!(all.open().of.is_empty());
        assert!(!all.close_one());
    }

    /// A proxy opens all of them, and only one visitor is behind most.
    #[test]
    fn a_visitor_behind_a_proxy_makes_room_for_the_others_behind_it() {
        let all = Connections::default();
        let (proxy, many, few) = (at("10.0.0.5"), at("203.0.113.9"), at("192.0.2.1"));
        let take = || all.take(proxy, 4).map(Arc::new);
        let [first, second, third, other] = [(); 4].map(|()| take().unwrap());
        let theirs = [&first, &second, &third].map(|one| one.works(many));
        let work = other.works(few);
        let new = take().unwrap();
        assert_eq!(
            open(&[&first, &second, &third, &other, &new]),
            [false, true, true, true, true]
        );
        // When it is done it is the proxy's again, and goes first as one that asks for nothing.
        drop(work);
        assert_eq!(all.open().of.get(&proxy).unwrap().len(), 2);
        let _new = new.works(few);
        drop(theirs);
        assert_eq!(all.open().of.len(), 2);
        assert_eq!(all.open().count, 4);
        drop((second, third));
        assert_eq!(all.open().count, 2);
    }

    #[tokio::test]
    async fn one_that_has_to_go_is_told() {
        let all = Connections::default();
        let one = all.take(at("192.0.2.1"), 1).unwrap();
        assert!(all.close_one());
        one.told_to_close().await;
    }

    #[test]
    fn there_is_room_for_more_than_connections() {
        let most = most_open();
        assert!((1..=4000).contains(&most), "{most}");
        let files = getrlimit(Resource::Nofile).current.unwrap_or(u64::MAX);
        assert!(files > most as u64);
    }
}
