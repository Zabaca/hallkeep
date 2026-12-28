//! A mail server for tests, which keeps what it is sent and delivers nothing. The tests that are
//! programs of their own take this file in too.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rcgen::{CertifiedKey, generate_simple_self_signed};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::rustls::crypto::aws_lc_rs;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::rustls::{ClientConfig, HandshakeKind, RootCertStore, ServerConfig};
use tokio_rustls::server::TlsStream;
use tokio_rustls::{TlsAcceptor, TlsConnector};

#[allow(dead_code, reason = "each program that takes this in uses some of it")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    Tls,
    Starttls,
    None,
}

/// In the place of an answer: it ends the connection.
#[allow(dead_code, reason = "each program that takes this in uses some of it")]
pub const HANGS_UP: &str = "(hangs up)";
/// In the place of the answer to a letter: it ends the connection after the first line of it.
#[allow(dead_code, reason = "each program that takes this in uses some of it")]
pub const HANGS_UP_IN_THE_LETTER: &str = "(hangs up in the letter)";

/// Whoever has an address there is refused in words that most servers use for whoever sends.
#[allow(dead_code, reason = "each program that takes this in uses some of it")]
pub const REFUSED: &str = "@refused.example.com";

/// And there nobody has a mailbox.
#[allow(dead_code, reason = "each program that takes this in uses some of it")]
pub const UNKNOWN: &str = "@unknown.example.com";

/// What it answers at each step.
#[derive(Clone, Copy, Debug)]
pub struct Answers {
    /// Nothing is said when it is empty.
    pub greeting: &'static str,
    pub starttls: &'static str,
    pub login: &'static str,
    pub sender: &'static str,
    pub recipient: &'static str,
    pub data: &'static str,
    pub letter: &'static str,
    /// How long it looks at a letter before it answers.
    pub takes: Duration,
    /// Nothing is said when it is empty.
    pub bye: &'static str,
    /// How many connections it takes. It turns away whoever comes while so many are open.
    pub at_once: usize,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            greeting: "220 mail.example.com",
            starttls: "220 go on",
            login: "235 yes",
            sender: "250 ok",
            recipient: "250 ok",
            data: "354 go on",
            letter: "250 taken",
            takes: Duration::ZERO,
            bye: "221 bye",
            at_once: usize::MAX,
        }
    }
}

/// A letter as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Letter {
    pub hello: String,
    pub from: String,
    pub to: String,
    pub under_tls: bool,
    pub logged_in: bool,
    /// With its headers, and no line of it broken in two any more.
    pub text: String,
}

#[derive(Default)]
struct Seen {
    letters: Mutex<Vec<Letter>>,
    given: AtomicUsize,
    connections: AtomicUsize,
    open: AtomicUsize,
    most_open: AtomicUsize,
    logins: AtomicUsize,
    resumed: AtomicUsize,
}

/// A connection, for as long as it is open.
struct Open(Arc<Seen>);

impl Open {
    /// None when so many are open already.
    fn one_more(seen: &Arc<Seen>, at_once: usize) -> Option<Self> {
        let open = seen.open.fetch_add(1, Ordering::SeqCst) + 1;
        let one = Self(seen.clone());
        if open > at_once {
            return None;
        }
        seen.most_open.fetch_max(open, Ordering::SeqCst);
        Some(one)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Seen {
    fn note(&self, stream: &TlsStream<TcpStream>) {
        if stream.get_ref().1.handshake_kind() == Some(HandshakeKind::Resumed) {
            self.resumed.fetch_add(1, Ordering::SeqCst);
        }
    }
}

#[allow(dead_code, reason = "each program that takes this in uses some of it")]
pub struct TestServer {
    pub port: u16,
    /// What to trust to reach it. None without TLS.
    pub certificate: Option<CertificateDer<'static>>,
    seen: Arc<Seen>,
    /// So that a test can change its mind.
    answers: Arc<Mutex<Answers>>,
}

#[allow(dead_code, reason = "each program that takes this in uses some of it")]
impl TestServer {
    pub async fn start(security: Security, answers: Answers) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (certificate, acceptor) = match security {
            Security::None => (None, None),
            Security::Tls | Security::Starttls => {
                let (certificate, acceptor) = certified();
                (Some(certificate), Some(acceptor))
            }
        };
        let seen = Arc::new(Seen::default());
        let answers = Arc::new(Mutex::new(answers));
        let (all, now) = (seen.clone(), answers.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                all.connections.fetch_add(1, Ordering::SeqCst);
                let (seen, acceptor) = (all.clone(), acceptor.clone());
                let answers = *now.lock().unwrap();
                tokio::spawn(async move {
                    let Some(_open) = Open::one_more(&seen, answers.at_once) else {
                        let mut stream = BufReader::new(stream);
                        say(&mut stream, "421 4.7.0 Error: too many connections").await;
                        return;
                    };
                    let all = seen.clone();
                    let mut talk = Talk::new(seen, answers);
                    match (security, acceptor) {
                        (Security::Tls, Some(acceptor)) => {
                            if let Ok(stream) = acceptor.accept(stream).await {
                                all.note(&stream);
                                talk.under_tls = true;
                                talk.all(stream, true).await;
                            }
                        }
                        (Security::Starttls, Some(acceptor)) => {
                            talk.offers_tls = true;
                            let Some(stream) = talk.all(stream, true).await else {
                                return;
                            };
                            if let Ok(stream) = acceptor.accept(stream).await {
                                all.note(&stream);
                                (talk.offers_tls, talk.under_tls) = (false, true);
                                talk.all(stream, false).await;
                            }
                        }
                        _ => {
                            talk.all(stream, true).await;
                        }
                    }
                });
            }
        });
        Self {
            port,
            certificate,
            seen,
            answers,
        }
    }

    pub fn answer(&self, answers: Answers) {
        *self.answers.lock().unwrap() = answers;
    }

    pub fn letters(&self) -> Vec<Letter> {
        self.seen.letters.lock().unwrap().clone()
    }

    /// How many whole letters it was given, whatever it said to them.
    pub fn given(&self) -> usize {
        self.seen.given.load(Ordering::SeqCst)
    }

    pub fn connections(&self) -> usize {
        self.seen.connections.load(Ordering::SeqCst)
    }

    /// The most connections that it ever had at once.
    pub fn most_open(&self) -> usize {
        self.seen.most_open.load(Ordering::SeqCst)
    }

    /// Counts them anew, from those that are open now.
    pub fn forget_most_open(&self) {
        let open = self.seen.open.load(Ordering::SeqCst);
        self.seen.most_open.store(open, Ordering::SeqCst);
    }

    /// How many times TLS was begun with what was kept of an earlier connection.
    pub fn resumed(&self) -> usize {
        self.seen.resumed.load(Ordering::SeqCst)
    }

    /// How many times a password was sent.
    pub fn logins(&self) -> usize {
        self.seen.logins.load(Ordering::SeqCst)
    }
}

/// What one connection has come to.
struct Talk {
    seen: Arc<Seen>,
    answers: Answers,
    offers_tls: bool,
    under_tls: bool,
    logged_in: bool,
    hello: String,
    from: String,
    to: String,
}

impl Talk {
    fn new(seen: Arc<Seen>, answers: Answers) -> Self {
        Self {
            seen,
            answers,
            offers_tls: false,
            under_tls: false,
            logged_in: false,
            hello: String::new(),
            from: String::new(),
            to: String::new(),
        }
    }

    /// Gives the connection back when it is to go on under TLS.
    async fn all<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        stream: S,
        greets: bool,
    ) -> Option<S> {
        let mut stream = BufReader::new(stream);
        if greets && !self.answers.greeting.is_empty() {
            say(&mut stream, self.answers.greeting).await?;
        }
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.ok()? == 0 {
                return None;
            }
            let line = line.trim_end();
            let (command, rest) = line.split_once(' ').unwrap_or((line, ""));
            let answer = match command.to_uppercase().as_str() {
                "EHLO" => {
                    self.hello = rest.to_owned();
                    if self.offers_tls {
                        "250-mail.example.com\r\n250 STARTTLS"
                    } else if self.under_tls {
                        "250-mail.example.com\r\n250 AUTH PLAIN LOGIN"
                    } else {
                        "250 mail.example.com"
                    }
                }
                "STARTTLS" if self.offers_tls => {
                    say(&mut stream, self.answers.starttls).await?;
                    if self.answers.starttls.starts_with('2') {
                        return Some(stream.into_inner());
                    }
                    continue;
                }
                "AUTH" => {
                    self.seen.logins.fetch_add(1, Ordering::SeqCst);
                    self.logged_in = self.answers.login.starts_with('2');
                    self.answers.login
                }
                "MAIL" => {
                    self.from = between(rest);
                    self.answers.sender
                }
                "RCPT" => {
                    self.to = between(rest);
                    if self.to.ends_with(REFUSED) {
                        "554 5.7.1 Relay access denied"
                    } else if self.to.ends_with(UNKNOWN) {
                        "550 5.1.1 User unknown"
                    } else {
                        self.answers.recipient
                    }
                }
                "DATA" => {
                    say(&mut stream, self.answers.data).await?;
                    if self.answers.data.starts_with('3') {
                        if self.answers.letter == HANGS_UP_IN_THE_LETTER {
                            stream.read_line(&mut String::new()).await.ok()?;
                            return None;
                        }
                        let text = read_letter(&mut stream).await?;
                        self.seen.given.fetch_add(1, Ordering::SeqCst);
                        if self.answers.letter.starts_with('2') {
                            self.keep(&text);
                        }
                        tokio::time::sleep(self.answers.takes).await;
                        say(&mut stream, self.answers.letter).await?;
                    }
                    continue;
                }
                "QUIT" if self.answers.bye.is_empty() => continue,
                "QUIT" => {
                    say(&mut stream, self.answers.bye).await?;
                    return None;
                }
                _ => "500 what",
            };
            say(&mut stream, answer).await?;
        }
    }

    fn keep(&self, text: &str) {
        self.seen.letters.lock().unwrap().push(Letter {
            hello: self.hello.clone(),
            from: self.from.clone(),
            to: self.to.clone(),
            under_tls: self.under_tls,
            logged_in: self.logged_in,
            text: text.replace("=\r\n", "").replace("=3D", "="),
        });
    }
}

async fn say<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut BufReader<S>,
    what: &str,
) -> Option<()> {
    if what == HANGS_UP {
        return None;
    }
    let line = format!("{what}\r\n");
    stream.write_all(line.as_bytes()).await.ok()?;
    stream.flush().await.ok()
}

async fn read_letter<S: AsyncRead + Unpin>(stream: &mut BufReader<S>) -> Option<String> {
    let mut text = String::new();
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).await.ok()? == 0 {
            return None;
        }
        if line == ".\r\n" {
            return Some(text);
        }
        text.push_str(line.strip_prefix('.').unwrap_or(&line));
    }
}

/// The address between `<` and `>`.
fn between(text: &str) -> String {
    let after = text.split_once('<').map_or("", |(_, after)| after);
    let address = after.split_once('>').map_or("", |(address, _)| address);
    address.to_owned()
}

fn certified() -> (CertificateDer<'static>, TlsAcceptor) {
    let names = ["localhost".to_owned()];
    let CertifiedKey { cert, signing_key } = generate_simple_self_signed(names).unwrap();
    let key = PrivateKeyDer::Pkcs8(signing_key.serialize_der().into());
    let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], key)
        .unwrap();
    (cert.der().clone(), TlsAcceptor::from(Arc::new(config)))
}

/// Trusts nothing else.
#[allow(dead_code, reason = "the same")]
pub fn trusting(certificate: &CertificateDer<'static>) -> TlsConnector {
    let mut roots = RootCertStore::empty();
    roots.add(certificate.clone()).unwrap();
    let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
}
