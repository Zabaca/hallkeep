//! How many connections are open, and which one goes when there is no room for another (ticket 10b).
//!
//! Anyone can open thousands and say nothing. A limit for each address would shut out an office, so
//! there is none: whoever has the most gives way, one that asks for nothing first. So a machine that
//! fills all there are is only in its own way. When nobody has many, it goes by how long each has kept
//! Hallkeep waiting, which nobody who signs in does for long.
//!
//! How many there can be goes by the memory there is, since each keeps something.
//!
//! A proxy that is believed holds the connections of everyone behind it. While one of them works it is
//! the visitor's for whom it does, and otherwise the proxy's. So a visitor who has the proxy open
//! thousands gives way as they would without it, and a proxy that nobody named is as one visitor.

use std::collections::HashMap;
use std::io;
use std::mem;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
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

use crate::memory;
use crate::sockets::KEPT_BY_THE_SYSTEM;

/// How many can be open at most, unless a setting says so.
const MOST: u32 = 4000;
/// How many can be open whatever the memory. With fewer there would be no room for people.
const FEWEST: u32 = 200;
/// Bytes that one can keep: the longest head there may be, what is free of a body (`bodies`), what is at
/// work for it, and what the system keeps of what comes and goes.
const OF_ONE: u64 = 100 * 1024 + KEPT_BY_THE_SYSTEM;
/// Bytes for all else: the program at rest, long requests (`bodies`) and four passwords at once.
const OF_ALL_ELSE: u64 = 130 * 1024 * 1024;
/// One of so many parts of all that are open is what a network can have before it makes room by itself.
const PARTS: usize = 16;
/// Whoever keeps Hallkeep waiting for a second makes room like one that it has worked for so many...
const WAITING_WEIGHS: u32 = 10;
/// ...beyond these, which somebody who signs in can need when very many do.
const MAY_WORK: Duration = Duration::from_secs(5);
/// Open files for all else: the database, the log, what Hallkeep asks of others.
const KEPT: u32 = 256;
/// Bytes that are read from a connection at once. hyper begins with room for one more than that. Each time
/// that is filled, it takes twice the room for the next read and keeps it, up to the longest head, beside
/// all that is counted of a body.
const READ_AT_ONCE: usize = 8 * 1024 - 1;

/// Where the rest of a request was not read, so much of it is let go of before the connection ends, or whoever is
/// still sending it could lose the answer. An answer to a photo that is too large is read.
const LETS_GO: usize = 8 * 1024 * 1024;
/// ...for so long at most. All the while the connection is one of those that make room first.
const LETS_GO_FOR: Duration = Duration::from_secs(2);

/// How many there is room for in so much memory, and whether that is enough.
fn room_in(memory: u64) -> (u32, bool) {
    let room = memory.saturating_sub(OF_ALL_ELSE) / OF_ONE;
    let room = u32::try_from(room).unwrap_or(MOST);
    (room.clamp(FEWEST, MOST), room >= FEWEST)
}

/// How many connections can be open here: what the setting says, or what there is memory for.
pub fn most_open(set: Option<u32>) -> usize {
    let wanted = set.unwrap_or_else(|| {
        let Some(memory) = memory::allowed() else {
            return MOST;
        };
        let (room, is_enough) = room_in(memory);
        if !is_enough {
            tracing::warn!(
                "Hallkeep may take {} MB of memory, which is too little when many connect at once: the system can end it then. Give it {} MB or more. [memory_too_little]",
                memory >> 20,
                (OF_ALL_ELSE + u64::from(FEWEST) * OF_ONE).div_ceil(64 << 20) * 64,
            );
        }
        room
    });
    let most = with_files_for(wanted);
    tracing::info!("Up to {most} connections can be open at once.");
    most
}

/// How many of these the system gives open files for, of which Hallkeep asks for as many as it needs. Where
/// it may have only a few, half of them are for connections.
fn with_files_for(connections: u32) -> usize {
    let wanted = u64::from(connections + KEPT);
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
    usize::try_from(room.min(connections.into())).unwrap_or(usize::MAX)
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
    is: Is,
    since: Instant,
    close: Arc<Notify>,
}

#[derive(Clone, Copy, PartialEq)]
enum Is {
    /// Opened, asked or answered just now. What comes next can be there already, and Hallkeep was too busy
    /// to look.
    New,
    /// Hallkeep has looked, and waits for more of a request, or for the next one. Or they do not take what
    /// it answers.
    Waited,
    /// All of a request is there. It waits for an answer or is being given one.
    Works,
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
    /// Not all of what it asked last was read.
    is_unread: AtomicBool,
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
            is: Is::New,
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
            is_unread: AtomicBool::new(false),
        })
    }

    /// Closes one when the system has no more to give. Says whether there was one.
    pub fn close_one(&self) -> bool {
        self.open().close_one(None)
    }
}

impl Open {
    /// Closes one of the network that has the most. When not even that has many, everybody can be somebody
    /// else, and it is one of all.
    fn close_one(&mut self, room_for: Option<IpAddr>) -> bool {
        let most = self
            .of
            .iter()
            .max_by_key(|(_, connections)| connections.len());
        let largest =
            most.filter(|(_, connections)| connections.len() > (self.count / PARTS).max(1));
        let largest = largest.map(|(&network, _)| network);
        let now = Instant::now();
        let weighs = |one: &One| {
            let time = now.duration_since(one.since);
            match one.is {
                // In a network that has the most, what works goes last.
                _ if largest.is_some() => (one.is != Is::Works, time),
                Is::Waited => (true, time * WAITING_WEIGHS),
                Is::New | Is::Works => (true, time.saturating_sub(MAY_WORK)),
            }
        };
        let first = self
            .of
            .iter()
            .filter(|(network, _)| largest.is_none_or(|largest| largest == **network))
            .flat_map(|(network, connections)| connections.iter().map(move |one| (network, one)))
            .filter(|(network, (_, one))| one.is != Is::Works || room_for != Some(**network))
            .max_by_key(|(_, (_, one))| weighs(one));
        let Some((&network, (&number, one))) = first else {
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

    /// From here on it is there for whoever asks from there, until this is dropped.
    pub fn asks(self: &Arc<Self>, asks_from: IpAddr) -> Asks {
        self.is_unread.store(true, Ordering::Relaxed);
        self.note(Is::New, network(asks_from));
        Asks(self.clone())
    }

    /// All of what it asks is there.
    pub fn works(&self) {
        self.is_unread.store(false, Ordering::Relaxed);
        let whose = *self.network();
        self.note(Is::Works, whose);
    }

    /// There is nothing to read. Whoever sends a letter now and then has kept it waiting since the first
    /// time all the same.
    fn waited(&self) {
        let mut open = self.all.open();
        let network = self.network();
        let one = open.of.get_mut(&network);
        if let Some(one) = one.and_then(|connections| connections.get_mut(&self.number))
            && one.is == Is::New
        {
            (one.is, one.since) = (Is::Waited, Instant::now());
        }
    }

    /// They take no more of an answer, however far it is. Gives what it was, unless it was that before.
    fn is_not_taken(&self) -> Option<Is> {
        let mut open = self.all.open();
        let network = self.network();
        let one = open.of.get_mut(&network)?.get_mut(&self.number)?;
        if one.is == Is::Waited {
            return None;
        }
        one.since = Instant::now();
        Some(mem::replace(&mut one.is, Is::Waited))
    }

    /// They have taken all there was, so that it is again what it was.
    fn is_taken(&self, was: Is) {
        let mut open = self.all.open();
        let network = self.network();
        let one = open.of.get_mut(&network);
        if let Some(one) = one.and_then(|connections| connections.get_mut(&self.number))
            && one.is == Is::Waited
        {
            (one.is, one.since) = (was, Instant::now());
        }
    }

    fn network(&self) -> MutexGuard<'_, IpAddr> {
        self.network.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn note(&self, is: Is, whose: IpAddr) {
        let mut open = self.all.open();
        let mut network = self.network();
        // One that was told to go is not among them any more.
        if let Some(mut one) = open.remove(*network, self.number) {
            (one.is, one.since) = (is, Instant::now());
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

pub struct Asks(Arc<Connection>);

impl Drop for Asks {
    fn drop(&mut self) {
        self.0.note(Is::New, self.0.opened_from);
    }
}

/// An answer, and that its connection works until all of it was taken over to be sent.
pub struct Answer {
    body: Body,
    _asks: Asks,
}

impl Answer {
    pub fn new(body: Body, asks: Asks) -> Self {
        Self { body, _asks: asks }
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
    /// Is told when there is nothing to read, and when nobody takes what is written.
    connection: Option<Arc<Connection>>,
    limit: Duration,
    waits: Option<Waits>,
    rest: Option<Rest>,
}

/// What still comes when the last answer was given.
struct Rest {
    until: Pin<Box<Sleep>>,
    bytes: usize,
}

/// The other side takes no more.
struct Waits {
    until: Pin<Box<Sleep>>,
    was: Option<Is>,
}

impl<T: AsyncWrite + Unpin> Impatient<T> {
    pub fn new(inner: T, connection: Option<Arc<Connection>>, limit: Duration) -> Self {
        Self {
            inner,
            connection,
            limit,
            waits: None,
            rest: None,
        }
    }

    fn within<A>(
        &mut self,
        context: &mut Context<'_>,
        done: Poll<io::Result<A>>,
    ) -> Poll<io::Result<A>> {
        if done.is_pending() && self.waits.is_none() {
            self.waits = Some(Waits {
                until: Box::pin(sleep(self.limit)),
                was: self.connection.as_ref().and_then(|one| one.is_not_taken()),
            });
        }
        if let Some(waits) = &mut self.waits
            && waits.until.as_mut().poll(context).is_ready()
        {
            return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
        }
        done
    }
}

impl<T: AsyncRead + Unpin> Impatient<T> {
    /// Ends when they send no more, or have had their time.
    fn let_go(&mut self, context: &mut Context<'_>) -> Poll<()> {
        let rest = self.rest.get_or_insert_with(|| Rest {
            until: Box::pin(sleep(LETS_GO_FOR)),
            bytes: 0,
        });
        let mut some = [0; READ_AT_ONCE];
        while rest.bytes < LETS_GO && rest.until.as_mut().poll(context).is_pending() {
            let mut some = ReadBuf::new(&mut some);
            let read = ready!(Pin::new(&mut self.inner).poll_read(context, &mut some));
            if read.is_err() || some.filled().is_empty() {
                break;
            }
            rest.bytes += some.filled().len();
        }
        Poll::Ready(())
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
        let read = Pin::new(&mut self.inner).poll_read(context, &mut some);
        if read.is_pending()
            && let Some(connection) = &self.connection
        {
            connection.waited();
        }
        ready!(read)?;
        let read = some.filled().len();
        buffer.advance(read);
        Poll::Ready(Ok(()))
    }
}

impl<T: AsyncRead + AsyncWrite + Unpin> AsyncWrite for Impatient<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.inner).poll_write(context, data);
        self.within(context, written)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        data: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.inner).poll_write_vectored(context, data);
        self.within(context, written)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    /// Asked for when all has been written.
    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        ready!(Pin::new(&mut self.inner).poll_flush(context))?;
        if let Some(was) = self.waits.take().and_then(|waits| waits.was)
            && let Some(connection) = &self.connection
        {
            connection.is_taken(was);
        }
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.rest.is_none() {
            let ended = Pin::new(&mut self.inner).poll_shutdown(context);
            ready!(self.within(context, ended))?;
            let connection = self.connection.as_ref();
            let unread = connection.filter(|one| one.is_unread.load(Ordering::Relaxed));
            let Some(connection) = unread else {
                return Poll::Ready(Ok(()));
            };
            connection.waited();
        }
        self.let_go(context).map(Ok)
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
        let mut reads = Impatient::new(comes, None, Duration::from_secs(1));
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

    /// All of a request from where it was opened.
    fn works(one: &Arc<Connection>) -> Asks {
        works_for(one, one.opened_from)
    }

    fn works_for(one: &Arc<Connection>, from: IpAddr) -> Asks {
        let asks = one.asks(from);
        one.works();
        asks
    }

    /// As if this one had been like that for so long already.
    fn for_long(one: &Connection, seconds: u64) {
        let mut open = one.all.open();
        let there = open.of.get_mut(&one.network()).unwrap();
        let there = there.get_mut(&one.number).unwrap();
        there.since -= Duration::from_secs(seconds);
    }

    /// Refusal R55. Each is from a network of its own, as somebody can have who wants to be in the way.
    #[test]
    fn when_nobody_has_many_whoever_keeps_it_waiting_longest_makes_room() {
        let all = Connections::default();
        let take = |last: u8| all.take(at(&format!("192.0.2.{last}")), 5).map(Arc::new);
        let [says_nothing, sends_slowly, signs_in, reads_slowly, comes] =
            [1, 2, 3, 4, 5].map(|last| take(last).unwrap());
        says_nothing.waited();
        for_long(&says_nothing, 10);
        let _sends = sends_slowly.asks(sends_slowly.opened_from);
        sends_slowly.waited();
        for_long(&sends_slowly, 5);
        let _signs_in = works(&signs_in);
        for_long(&signs_in, 6);
        for_long(&comes, 4);
        let _reads = works(&reads_slowly);
        for_long(&reads_slowly, 30);
        let mut new = Vec::new();
        for goes in [&says_nothing, &sends_slowly, &reads_slowly] {
            assert_eq!(open(&[goes]), [true]);
            new.push(take(10 + u8::try_from(new.len()).unwrap()).unwrap());
            assert_eq!(open(&[goes, &signs_in, &comes]), [false, true, true]);
        }
        // In a network that has many, one that works goes last, however long it does.
        let many = Connections::default();
        let take = |from: &str| many.take(at(from), 3).map(Arc::new).unwrap();
        let (works_long, idle, other) = (take("192.0.2.1"), take("192.0.2.1"), take("192.0.2.2"));
        let _works = works(&works_long);
        for_long(&works_long, 30);
        let _new = take("192.0.2.3");
        assert_eq!(open(&[&works_long, &idle, &other]), [true, false, true]);
        // Not one that works, for another of its own network.
        drop((new, comes, says_nothing, sends_slowly, reads_slowly));
        let alone = Connections::default();
        let one = Arc::new(alone.take(at("192.0.2.1"), 1).unwrap());
        let _works = works(&one);
        assert!(alone.take(at("192.0.2.1"), 1).is_none());
    }

    /// Refusal R55. All of their request is there, so by that alone they would go last.
    #[tokio::test]
    async fn whoever_does_not_take_an_answer_makes_room_before_whoever_sends_slowly() {
        for from in [["192.0.2.1", "192.0.2.2", "192.0.2.3"], ["192.0.2.1"; 3]] {
            let all = Connections::default();
            let take = |from: &str| all.take(at(from), 3).map(Arc::new).unwrap();
            let [reads_nothing, sends_slowly, signs_in] = from.map(take);
            let _works = [&reads_nothing, &signs_in].map(works);
            let (mut writes, _nobody_reads) = tokio::io::duplex(10);
            writes = {
                let mut answers =
                    Impatient::new(writes, Some(reads_nothing.clone()), Duration::from_mins(1));
                let sent = tokio::io::AsyncWriteExt::write_all(&mut answers, &[b'a'; 100]);
                let sent = tokio::time::timeout(Duration::from_millis(20), sent).await;
                assert!(sent.is_err());
                answers.inner
            };
            for_long(&reads_nothing, 5);
            let _sends = sends_slowly.asks(sends_slowly.opened_from);
            sends_slowly.waited();
            for_long(&sends_slowly, 3);
            let _new = take("192.0.2.9");
            assert_eq!(
                open(&[&reads_nothing, &sends_slowly, &signs_in]),
                [false, true, true]
            );
            drop(writes);
        }
    }

    #[tokio::test]
    async fn an_answer_that_was_taken_late_is_worked_on_as_before() {
        let all = Connections::default();
        let one = Arc::new(all.take(at("192.0.2.1"), 3).unwrap());
        let is = || all.open().of[&at("192.0.2.1")][&one.number].is;
        let _works = works(&one);
        let (writes, mut reads) = tokio::io::duplex(10);
        let mut answers = Impatient::new(writes, Some(one.clone()), Duration::from_mins(1));
        let sends = async {
            tokio::io::AsyncWriteExt::write_all(&mut answers, &[b'a'; 100]).await?;
            tokio::io::AsyncWriteExt::flush(&mut answers).await
        };
        let takes = async {
            sleep(Duration::from_millis(20)).await;
            assert!(is() == Is::Waited);
            tokio::io::AsyncReadExt::read_exact(&mut reads, &mut [0; 100]).await
        };
        let (sent, taken) = tokio::join!(sends, takes);
        sent.unwrap();
        taken.unwrap();
        assert!(is() == Is::Works);
    }

    /// Refusal R55. One sends without end, one sends nothing more and does not go either, and of the last all was read.
    #[tokio::test(start_paused = true)]
    async fn what_nobody_reads_is_let_go_of_for_a_while() {
        let all = Connections::default();
        let as_they_send = [
            (true, false, LETS_GO, 0),
            (false, false, 0, 2),
            (false, true, 0, 0),
        ];
        for (sends, is_read, bytes, seconds) in as_they_send {
            let one = Arc::new(all.take(at("192.0.2.1"), 3).unwrap());
            let asks = one.asks(one.opened_from);
            if is_read {
                one.works();
            }
            drop(asks);
            let (comes, mut theirs) = tokio::io::duplex(READ_AT_ONCE);
            let mut comes = Impatient::new(comes, Some(one.clone()), Duration::from_mins(1));
            let mut sent = 0;
            let sending = async {
                while sends && sent < 2 * LETS_GO {
                    let some = tokio::io::AsyncWriteExt::write(&mut theirs, &[b'a'; 1000]).await;
                    sent += some.unwrap();
                }
                std::future::pending().await
            };
            let started = tokio::time::Instant::now();
            tokio::select! {
                () = sending => {}
                ended = tokio::io::AsyncWriteExt::shutdown(&mut comes) => ended.unwrap(),
            }
            assert_eq!(started.elapsed().as_secs(), seconds);
            let is = all.open().of[&at("192.0.2.1")][&one.number].is;
            assert!(is_read || is == Is::Waited);
            assert!((bytes..=bytes + 2 * READ_AT_ONCE).contains(&sent), "{sent}");
        }
    }

    #[test]
    fn there_are_as_many_as_there_is_memory_for() {
        let room = |megabytes: u64| room_in(megabytes << 20);
        assert_eq!(room(0), (FEWEST, false));
        assert_eq!(room(128), (FEWEST, false));
        assert_eq!(room(192), (278, true));
        assert_eq!(room(256), (565, true));
        assert_eq!(room(512), (1715, true));
        assert_eq!(room(1024), (MOST, true));
        assert_eq!(room_in(u64::MAX), (MOST, true));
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
        let theirs = [&first, &second, &third].map(|one| works_for(one, many));
        let work = works_for(&other, few);
        let new = take().unwrap();
        assert_eq!(
            open(&[&first, &second, &third, &other, &new]),
            [false, true, true, true, true]
        );
        // When it is done it is the proxy's again, and goes first as one that asks for nothing.
        drop(work);
        assert_eq!(all.open().of.get(&proxy).unwrap().len(), 2);
        let _new = works_for(&new, few);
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
        let most = most_open(None);
        assert!((1..=4000).contains(&most), "{most}");
        assert_eq!(most_open(Some(50)), 50);
        let most = most_open(None).max(50);
        let files = getrlimit(Resource::Nofile).current.unwrap_or(u64::MAX);
        assert!(files > most as u64);
    }
}
