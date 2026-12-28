//! What the system keeps for an open connection: what has come and was not read yet, and what was sent and
//! not taken yet. Both have an end, which `connections` counts with (refusal R55).

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll, ready};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::net::sockopt::{set_socket_recv_buffer_size, set_socket_send_buffer_size};
use tokio::io::{AsyncRead, AsyncWrite, Interest, ReadBuf};
use tokio::net::TcpStream;

/// Bytes of what is sent. Linux doubles it, and goes beyond that by the last piece it takes: it was 48 KB.
const SENT: usize = 16 * 1024;
/// Bytes of what has come, which was 68 KB. Within one machine a piece has up to 64 KB, and with room for
/// less than one of those, somebody who sends a long file waits after each: with 16 KB here, 3 MB from a
/// proxy beside Hallkeep took 20 seconds.
const COME: usize = 32 * 1024;
/// What both come to at most.
pub const KEPT_BY_THE_SYSTEM: u64 = 128 * 1024;
/// Less than any system gives, so it gives its least.
const LEAST: usize = 2048;

/// A connection that somebody opened to Hallkeep. One that ends takes along what they did not take, so
/// that only what is counted is kept.
pub struct Socket(TcpStream);

impl Socket {
    pub fn new(stream: TcpStream) -> Self {
        // A system that does not do it keeps more, and that is no reason to turn somebody away.
        let _ = set_socket_send_buffer_size(&stream, SENT);
        let _ = set_socket_recv_buffer_size(&stream, COME);
        Self(stream)
    }

    /// Whether they have taken all that was sent, but for a last piece. After [`Self::sends_no_more`].
    fn is_taken(&self) -> bool {
        let mut asked = [PollFd::new(&self.0, PollFlags::OUT)];
        let now = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        !matches!(poll(&mut asked, Some(&now)), Ok(0))
    }

    /// With the least room, there is some only once nearly nothing waits to be taken.
    fn sends_no_more(&self) {
        let _ = set_socket_send_buffer_size(&self.0, LEAST);
    }

    fn poll_taken(&self, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        loop {
            ready!(self.0.poll_write_ready(context))?;
            let taken = self.0.try_io(Interest::WRITABLE, || {
                let taken = self.is_taken().then_some(());
                taken.ok_or_else(|| io::ErrorKind::WouldBlock.into())
            });
            match taken {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                taken => return Poll::Ready(taken),
            }
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.sends_no_more();
        if !self.is_taken() {
            let _ = self.0.set_zero_linger();
        }
    }
}

impl AsyncRead for Socket {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(context, buffer)
    }
}

impl AsyncWrite for Socket {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(context, data)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        data: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write_vectored(context, data)
    }

    fn is_write_vectored(&self) -> bool {
        self.0.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(context)
    }

    /// Ends when they have taken what was sent. Until then the connection is one of those that are open.
    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.sends_no_more();
        ready!(self.poll_taken(context))?;
        Pin::new(&mut self.0).poll_shutdown(context)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use rustix::net::sockopt::{socket_recv_buffer_size, socket_send_buffer_size};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::time::timeout;

    use super::*;
    use crate::connections::Impatient;

    /// Hallkeep's end and theirs.
    async fn opened() -> (Socket, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let theirs = TcpStream::connect(listener.local_addr().unwrap());
        let (theirs, ours) = tokio::join!(theirs, listener.accept());
        (Socket::new(ours.unwrap().0), theirs.unwrap())
    }

    /// Sends until they take no more, and says how much that was.
    async fn fill(ours: &mut Socket) -> usize {
        let (some, mut sent) = ([b'a'; 8 * 1024], 0);
        while let Ok(written) = timeout(Duration::from_millis(300), ours.write(&some)).await {
            sent += written.unwrap();
        }
        sent
    }

    /// Refusal R55.
    #[tokio::test]
    async fn the_system_keeps_little_of_a_connection() {
        let (ours, _theirs) = opened().await;
        // Linux tells twice what was asked for, which is what it goes by.
        assert!(socket_send_buffer_size(&ours.0).unwrap() <= 2 * SENT);
        assert!(socket_recv_buffer_size(&ours.0).unwrap() <= 2 * COME);
    }

    /// The other way round: a proxy on the same machine sends in pieces of 64 KB.
    #[tokio::test]
    async fn a_long_file_comes_without_waiting() {
        const LONG: usize = 3 * 1024 * 1024;
        let (mut ours, mut theirs) = opened().await;
        let sends = async {
            theirs.write_all(&vec![b'a'; LONG]).await.unwrap();
            theirs.shutdown().await.unwrap();
        };
        let mut read = Vec::new();
        let comes = async { tokio::join!(sends, ours.read_to_end(&mut read)).1 };
        let read = timeout(Duration::from_secs(5), comes).await;
        assert_eq!(read.expect("it waits after each piece").unwrap(), LONG);
    }

    /// Refusal R55.
    #[tokio::test]
    async fn what_nobody_took_goes_with_its_connection() {
        let (mut ours, mut theirs) = opened().await;
        fill(&mut ours).await;
        drop(ours);
        let ended = theirs.read_to_end(&mut Vec::new()).await;
        assert_eq!(ended.unwrap_err().kind(), io::ErrorKind::ConnectionReset);
        // What they have taken they can still read.
        let (mut ours, mut theirs) = opened().await;
        ours.write_all(b"an answer").await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(ours);
        let mut read = Vec::new();
        theirs.read_to_end(&mut read).await.unwrap();
        assert_eq!(read, b"an answer");
    }

    /// Refusal R55. It is among those that are open for so long, and whoever reads slowly gets all of it.
    #[tokio::test]
    async fn a_connection_ends_when_its_last_answer_is_taken() {
        let (mut ours, mut theirs) = opened().await;
        let sent = fill(&mut ours).await;
        let ends = ours.shutdown();
        tokio::pin!(ends);
        let early = timeout(Duration::from_millis(300), &mut ends).await;
        assert!(early.is_err());
        let mut read = Vec::new();
        let (ended, all) = tokio::join!(ends, theirs.read_to_end(&mut read));
        ended.unwrap();
        assert_eq!((all.unwrap(), read.len()), (sent, sent));
    }

    #[tokio::test]
    async fn a_last_answer_that_nobody_takes_is_given_up_on() {
        let (mut ours, _theirs) = opened().await;
        fill(&mut ours).await;
        let mut ours = Impatient::new(ours, None, Duration::from_millis(200));
        let ended = timeout(Duration::from_secs(10), ours.shutdown()).await;
        assert_eq!(ended.unwrap().unwrap_err().kind(), io::ErrorKind::TimedOut);
    }
}
