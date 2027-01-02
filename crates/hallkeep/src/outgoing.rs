//! What Hallkeep asks of apps by itself, without anybody's browser, and of the program of an agent that
//! wants to be let in, and which addresses it may ask at all. The mail servers that organizations name
//! are reached through here too.
//!
//! An admin of an organization or such a program writes these addresses, and Hallkeep often stands in a network where it
//! reaches more than they do. So it asks only public addresses, and others only where the operator
//! allows it. What counts is the address that is connected to: a name is looked up once, by
//! [`Resolver`], and what is not allowed is left out before anything is connected. A redirect is
//! never followed.
//!
//! Whoever answers is not trusted either. The usual clients read as many answers of the kind that comes
//! before the real one (`103`) as they are sent, without an end. So this connects by itself, and
//! counts every byte that comes in.

use std::error::Error;
use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use clap::Args;
use hallkeep_mcp::ReadsAddresses;
use hallkeep_saml_sign_in::ReadsMetadata;
use hallkeep_scim::{Answer, LONGEST_ANSWER, Method, NotSent, Sends};
use http_body_util::BodyExt;
use hyper::client::conn::http1;
use hyper::header::HeaderValue;
use hyper::http::request::Builder;
use hyper::{Request, Response, StatusCode, Uri, header};
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::connect::dns::Name;
use hyper_util::rt::TokioIo;
use ipnet::{IpNet, Ipv4Net, Ipv6Net};
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpStream, lookup_host};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::client::Resumption;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{self, ClientConfig, crypto::aws_lc_rs};
use tower_service::Service;
use url::{Host, Url};
use zeroize::Zeroizing;

use crate::config::{Faults, Setting};

/// How long an app has to answer, from the first moment on.
const LASTS: Duration = Duration::from_secs(10);
/// The same where it looks after accounts. It can have thousands of them to look through.
const LASTS_FOR_ACCOUNTS: Duration = Duration::from_secs(30);
const CONNECTS_WITHIN: Duration = Duration::from_secs(5);
/// How much is read of whatever an app sends, its certificates included. All that is looked at is
/// whether it took what it was told.
const READS: usize = 256 * 1024;

/// What the operator allows, such as an app in a private network.
#[derive(Args)]
pub struct OutgoingSettings {
    /// The networks that are not public in which Hallkeep may reach apps, to tell them that someone
    /// signed out, to read the metadata of one with SAML or to look after the accounts in one, and mail
    /// servers and other login servers that organizations name, such as 10.20.0.0/16, with commas
    /// between them. An admin of any organization types these addresses. Without it, it reaches only
    /// public addresses.
    #[arg(long, env = "HALLKEEP_OUTGOING_NETWORKS", value_name = "NETWORKS")]
    outgoing_networks: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_OUTGOING_NETWORKS_FILE", value_name = "FILE")]
    outgoing_networks_file: Option<PathBuf>,
    /// The networks that are not public from which programs may be let in as agents. Whoever is signed
    /// in and follows a link has Hallkeep ask an address in there what the program is, so name only
    /// where such programs are. Without it, it asks only public addresses.
    #[arg(long, env = "HALLKEEP_PROGRAM_NETWORKS", value_name = "NETWORKS")]
    program_networks: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_PROGRAM_NETWORKS_FILE", value_name = "FILE")]
    program_networks_file: Option<PathBuf>,
}

impl OutgoingSettings {
    pub fn of(networks: &str) -> Self {
        Self {
            outgoing_networks: Some(networks.to_owned()),
            outgoing_networks_file: None,
            program_networks: None,
            program_networks_file: None,
        }
    }

    pub fn read(&self, faults: &mut Faults) -> Option<Outgoing> {
        let mut read = |setting: Setting<'_>, code| {
            let variable = setting.variable;
            let text = match setting.read() {
                Ok(text) => text,
                Err(fault) => {
                    faults.add(fault);
                    return None;
                }
            };
            let read = networks(text.as_ref().map_or("", |text| text.as_str()));
            if read.is_none() {
                faults.add(format!("{variable} cannot be used. Give networks such as 10.20.0.0/16 or fd00::/8, or single addresses, with commas between them. [{code}]"));
            }
            read
        };
        let allowed = read(
            Setting {
                name: "The networks that Hallkeep may reach apps in",
                variable: "HALLKEEP_OUTGOING_NETWORKS",
                example: "",
                given: self.outgoing_networks.as_deref(),
                file: self.outgoing_networks_file.as_deref(),
            },
            "outgoing_networks_wrong",
        );
        let programs = read(
            Setting {
                name: "The networks that programs may be let in from",
                variable: "HALLKEEP_PROGRAM_NETWORKS",
                example: "",
                given: self.program_networks.as_deref(),
                file: self.program_networks_file.as_deref(),
            },
            "program_networks_wrong",
        );
        match Outgoing::new(allowed?, programs?) {
            Ok(outgoing) => Some(outgoing),
            Err(error) => {
                faults.add(format!(
                    "Hallkeep cannot make ready to reach apps: {error}. Check the certificates that this machine trusts. [outgoing_failed]"
                ));
                None
            }
        }
    }
}

fn networks(text: &str) -> Option<Vec<IpNet>> {
    let pieces = text.split(',').map(str::trim);
    let pieces = pieces.filter(|piece| !piece.is_empty());
    let read = |piece: &str| {
        let network = piece.parse::<IpNet>().ok();
        network.or_else(|| piece.parse::<IpAddr>().ok().map(IpNet::from))
    };
    pieces.map(read).collect()
}

/// Networks of version 4 that are not public, or that nobody has.
const NOT_PUBLIC_4: [Ipv4Net; 15] = [
    v4([0, 0, 0, 0], 8),
    v4([10, 0, 0, 0], 8),
    v4([100, 64, 0, 0], 10),
    v4([127, 0, 0, 0], 8),
    v4([169, 254, 0, 0], 16),
    v4([172, 16, 0, 0], 12),
    v4([192, 0, 0, 0], 24),
    v4([192, 0, 2, 0], 24),
    v4([192, 88, 99, 0], 24),
    v4([192, 168, 0, 0], 16),
    v4([198, 18, 0, 0], 15),
    v4([198, 51, 100, 0], 24),
    v4([203, 0, 113, 0], 24),
    v4([224, 0, 0, 0], 4),
    v4([240, 0, 0, 0], 4),
];

/// All that is given out of version 6. What is not in it is not public.
const GIVEN_OUT_6: Ipv6Net = v6([0x2000, 0], 3);
/// What of that is for something else: tunnels, which lead to an address of version 4 that is not
/// looked at here, and examples.
const NOT_PUBLIC_6: [Ipv6Net; 4] = [
    v6([0x2001, 0], 23),
    v6([0x2001, 0xdb8], 32),
    v6([0x2002, 0], 16),
    v6([0x3fff, 0], 20),
];
/// Leads to the address of version 4 in its last part (RFC 6052).
const TRANSLATED: Ipv6Net = v6([0x64, 0xff9b], 96);

const fn v4([a, b, c, d]: [u8; 4], length: u8) -> Ipv4Net {
    Ipv4Net::new_assert(Ipv4Addr::new(a, b, c, d), length)
}

const fn v6([a, b]: [u16; 2], length: u8) -> Ipv6Net {
    Ipv6Net::new_assert(Ipv6Addr::new(a, b, 0, 0, 0, 0, 0, 0), length)
}

/// The address that a connection to this one ends at.
fn meant(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(six) if TRANSLATED.contains(&six) => {
            let [.., a, b, c, d] = six.octets();
            Ipv4Addr::new(a, b, c, d).into()
        }
        other => other,
    }
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(four) => !NOT_PUBLIC_4.iter().any(|network| network.contains(&four)),
        IpAddr::V6(six) => {
            GIVEN_OUT_6.contains(&six) && !NOT_PUBLIC_6.iter().any(|network| network.contains(&six))
        }
    }
}

/// The networks that the operator allows beside all that is public.
#[derive(Clone)]
struct Allowed(Arc<[IpNet]>);

impl Allowed {
    fn takes(&self, address: IpAddr) -> bool {
        let meant = meant(address);
        is_public(meant) || self.0.iter().any(|network| network.contains(&meant))
    }

    /// Whether nobody on the way can answer for whoever is at this address: it is asked by https, or by its
    /// number in one of these networks.
    fn is_safe(&self, address: &str) -> bool {
        let is_named = |address: &Url| {
            let number = match address.host() {
                Some(Host::Ipv4(four)) => IpAddr::from(four),
                Some(Host::Ipv6(six)) => IpAddr::from(six),
                Some(Host::Domain(_)) | None => return false,
            };
            let number = meant(number);
            self.0.iter().any(|network| network.contains(&number))
        };
        Url::parse(address).is_ok_and(|address| address.scheme() == "https" || is_named(&address))
    }
}

/// Looks names up for whoever connects, and gives them nothing that they may not connect to.
#[derive(Clone)]
struct Resolver(Allowed);

#[derive(Debug, thiserror::Error)]
#[error("the name leads to no address that is allowed")]
struct NotAllowed;

type Found<T> = Pin<Box<dyn Future<Output = Result<T, Box<dyn Error + Send + Sync>>> + Send>>;

impl Service<Name> for Resolver {
    type Response = std::vec::IntoIter<SocketAddr>;
    type Error = Box<dyn Error + Send + Sync>;
    type Future = Found<Self::Response>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, name: Name) -> Self::Future {
        let allowed = self.0.clone();
        Box::pin(async move {
            let found = lookup_host((name.as_str(), 0)).await?;
            let found: Vec<SocketAddr> = found.collect();
            let some = !found.is_empty();
            let may = found.into_iter().filter(|one| allowed.takes(one.ip()));
            let may: Vec<SocketAddr> = may.collect();
            if some && may.is_empty() {
                return Err(NotAllowed.into());
            }
            Ok(may.into_iter())
        })
    }
}

/// A connection of which no more than so much is read.
#[derive(Debug)]
pub struct Counted {
    stream: TcpStream,
    left: usize,
}

#[derive(Debug, thiserror::Error)]
#[error("more was sent than is read")]
struct TooMuch;

impl Counted {
    pub fn peer(&self) -> io::Result<SocketAddr> {
        self.stream.peer_addr()
    }
}

impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = into.filled().len();
        ready!(Pin::new(&mut self.stream).poll_read(context, into))?;
        let read = into.filled().len().saturating_sub(before);
        let Some(left) = self.left.checked_sub(read) else {
            return Poll::Ready(Err(io::Error::other(TooMuch)));
        };
        self.left = left;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Counted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        from: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(context, from)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(context)
    }
}

/// Why an app did not take what it was sent, for the operator and for whoever looks after the app. It
/// does not say which address a name led to: that is not for everybody to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotTaken {
    #[error(
        "The address is none that Hallkeep can use. Give the app one that begins with https://."
    )]
    Address,
    #[error(
        "The address leads into a network that is not public. If the app belongs there, whoever runs Hallkeep can allow that network with HALLKEEP_OUTGOING_NETWORKS."
    )]
    NotPublic,
    #[error("The app did not answer within {} seconds.", LASTS.as_secs())]
    TooSlow,
    #[error(
        "The app sent more than {} KiB and had not said yet whether it took this. Have it answer with 200 and nothing else.",
        READS / 1024
    )]
    TooMuch,
    #[error(
        "The app could not be reached. Check that its name is right, that it is running, and that its certificate is one that Hallkeep's machine trusts."
    )]
    NotReached,
    #[error(
        "The app answered with a redirect ({0}), which Hallkeep does not follow. Give the app the address that it leads to."
    )]
    Redirect(StatusCode),
    #[error("The app answered with {0}, and not with 200.")]
    Refused(StatusCode),
}

#[derive(Clone)]
pub struct Outgoing {
    connector: HttpConnector<Resolver>,
    tls: TlsConnector,
    tls_for_letters: TlsConnector,
    allowed: Allowed,
    /// The same for programs that want to be let in.
    programs: Allowed,
}

/// Keeps nothing of a connection that would make the next one quicker. Whoever has a letter sent to
/// themselves would see by it that one was sent just before, and so whether an address is known.
pub fn remembering_nothing(mut tls: ClientConfig) -> TlsConnector {
    tls.resumption = Resumption::disabled();
    TlsConnector::from(Arc::new(tls))
}

impl Outgoing {
    fn new(allowed: Vec<IpNet>, programs: Vec<IpNet>) -> Result<Self, rustls::Error> {
        let (allowed, programs) = (Allowed(allowed.into()), Allowed(programs.into()));
        let connector = connector(&allowed);
        let provider = Arc::new(aws_lc_rs::default_provider());
        let tls = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_platform_verifier()?
            .with_no_client_auth();
        Ok(Self {
            connector,
            tls_for_letters: remembering_nothing(tls.clone()),
            tls: TlsConnector::from(Arc::new(tls)),
            allowed,
            programs,
        })
    }

    /// The same to any address there is, for what the operator names and nobody else.
    pub fn to_anywhere(&self) -> Self {
        let all = [IpNet::from(v4([0; 4], 0)), IpNet::from(v6([0; 2], 0))];
        self.within(Allowed(all.into()))
    }

    fn within(&self, allowed: Allowed) -> Self {
        Self {
            connector: connector(&allowed),
            tls: self.tls.clone(),
            tls_for_letters: self.tls_for_letters.clone(),
            allowed,
            programs: self.programs.clone(),
        }
    }

    /// What shows by its certificate that it is whom it should be, or is not spoken to.
    pub fn tls_for_letters(&self) -> &TlsConnector {
        &self.tls_for_letters
    }

    /// Connects, to nothing but what is allowed. It takes [`CONNECTS_WITHIN`] at most, but for the
    /// look-up of the name.
    pub async fn connect(&self, host: &Host, port: u16) -> Result<Counted, NotTaken> {
        self.connect_to_read(host, port, READS).await
    }

    async fn connect_to_read(
        &self,
        host: &Host,
        port: u16,
        left: usize,
    ) -> Result<Counted, NotTaken> {
        // An address that is no name is not looked up, so it would just be connected to.
        let number = match host {
            Host::Domain(_) => None,
            Host::Ipv4(four) => Some(IpAddr::from(*four)),
            Host::Ipv6(six) => Some(IpAddr::from(*six)),
        };
        if number.is_some_and(|number| !self.allowed.takes(number)) {
            return Err(NotTaken::NotPublic);
        }
        let to = format!("http://{host}:{port}/").parse::<Uri>();
        let to = to.map_err(|_| NotTaken::Address)?;
        let stream = self.connector.clone().call(to).await;
        Ok(Counted {
            stream: stream.map_err(|error| why(&error))?.into_inner(),
            left,
        })
    }

    /// Sends a form to an app, which has to answer that it took it. What else it answers is not read.
    pub async fn send_form(&self, address: &str, form: String) -> Result<(), NotTaken> {
        let kind = "application/x-www-form-urlencoded";
        let request = Request::post("/").header(header::CONTENT_TYPE, kind);
        match self.ask(address, request, form, 0, LASTS).await?.status() {
            StatusCode::OK | StatusCode::NO_CONTENT => Ok(()),
            status if status.is_redirection() => Err(NotTaken::Redirect(status)),
            status => Err(NotTaken::Refused(status)),
        }
    }

    /// Sends to an address, and reads as much as `reads` of what the answer holds. All of it together has
    /// to come within `lasts`.
    async fn ask(
        &self,
        address: &str,
        request: Builder,
        body: String,
        reads: usize,
        lasts: Duration,
    ) -> Result<Response<Vec<u8>>, NotTaken> {
        let address = Url::parse(address).map_err(|_| NotTaken::Address)?;
        let is_https = match address.scheme() {
            "https" => true,
            "http" => false,
            _ => return Err(NotTaken::Address),
        };
        let to = address.host().ok_or(NotTaken::Address)?.to_owned();
        let port = address.port_or_known_default().ok_or(NotTaken::Address)?;
        let host = match address.port() {
            Some(port) => format!("{to}:{port}"),
            None => to.to_string(),
        };
        let query = address.query().map(|query| format!("?{query}"));
        let request = request
            .uri(format!("{}{}", address.path(), query.unwrap_or_default()))
            .header(header::HOST, host)
            .header(header::USER_AGENT, "Hallkeep")
            .body(body)
            .map_err(|_| NotTaken::Address)?;

        let asked = async {
            // What comes along with it is counted as well.
            let stream = self.connect_to_read(&to, port, READS + reads).await?;
            if !is_https {
                return ask(stream, request, reads).await;
            }
            let name = tls_name(&to).ok_or(NotTaken::Address)?;
            let stream = self.tls.connect(name, stream).await;
            ask(stream.map_err(|error| why(&error))?, request, reads).await
        };
        timeout(lasts, asked).await.map_err(|_| NotTaken::TooSlow)?
    }
}

/// The longest document that a program has about itself. Those there are have less than 2 KiB.
const LONGEST_DOCUMENT: usize = 32 * 1024;

impl ReadsAddresses for Outgoing {
    async fn read(&self, address: &str) -> Result<Vec<u8>, String> {
        let request = Request::get("/").header(header::ACCEPT, "application/json");
        // Over plain http anybody on the way could answer for the program. So that is for the networks that
        // the operator named, and not for what is public.
        let is_safe = self.programs.is_safe(address);
        if !is_safe {
            return Err("Its address does not begin with https. Only in a network that whoever runs Hallkeep names with HALLKEEP_PROGRAM_NETWORKS it can be without.".to_owned());
        }
        // Whoever follows a link brings this about, so it goes nowhere on the word of another setting.
        let there = self.within(self.programs.clone());
        // One byte more, to see that there is more.
        let answer = there.ask(address, request, String::new(), LONGEST_DOCUMENT + 1, LASTS);
        let answer = answer.await.map_err(|error| {
            match error {
                NotTaken::Address => "Its address is none that Hallkeep can use.",
                NotTaken::NotPublic => "Its address leads into a network that is not public. If the program belongs there, whoever runs Hallkeep can allow that network with HALLKEEP_PROGRAM_NETWORKS.",
                NotTaken::TooSlow => "It did not answer in time.",
                NotTaken::TooMuch => "It sent more than Hallkeep reads.",
                _ => "It could not be reached, or its certificate is none that Hallkeep's machine trusts.",
            }
            .to_owned()
        })?;
        let status = answer.status();
        if status != StatusCode::OK {
            // What it said is for whoever runs Hallkeep: the page is read by whoever made the link.
            tracing::info!("a program that wants to be let in answered with {status} at {address}");
            return Err("What stands there is nothing that Hallkeep can read.".to_owned());
        }
        let document = answer.into_body();
        if document.len() > LONGEST_DOCUMENT {
            return Err("It sent more than Hallkeep reads.".to_owned());
        }
        Ok(document)
    }
}

/// The accounts that people have in an app.
impl Sends for Outgoing {
    async fn send(&self, request: hallkeep_scim::Request) -> Result<Answer, NotSent> {
        let asks = match request.method {
            Method::Get => Request::get("/"),
            Method::Post => Request::post("/"),
            Method::Put => Request::put("/"),
            Method::Patch => Request::patch("/"),
            Method::Delete => Request::delete("/"),
        };
        let token = HeaderValue::from_str(&request.authorization());
        let mut token = token.map_err(|_| NotSent::Address)?;
        token.set_sensitive(true);
        let mut asks = asks
            .header(header::AUTHORIZATION, token)
            .header(header::ACCEPT, request.media_type);
        if request.body.is_some() {
            asks = asks.header(header::CONTENT_TYPE, request.media_type);
        }
        let body = request.body.unwrap_or_default();
        let address = request.address.as_str();
        // One byte more, to see that there is more.
        let answer = self.ask(address, asks, body, LONGEST_ANSWER + 1, LASTS_FOR_ACCOUNTS);
        let answer = answer.await.map_err(|error| match error {
            NotTaken::Address | NotTaken::NotPublic => NotSent::Address,
            NotTaken::TooMuch => NotSent::TooMuch,
            _ => NotSent::NoAnswer,
        })?;
        if answer.body().len() > LONGEST_ANSWER {
            return Err(NotSent::TooMuch);
        }
        let retry_after = answer.headers().get(header::RETRY_AFTER);
        Ok(Answer {
            status: answer.status().as_u16(),
            retry_after: retry_after.and_then(|after| after.to_str().ok().map(str::to_owned)),
            body: answer.into_body(),
        })
    }
}

/// Another login server, for the outside logins of organizations.
impl hallkeep_outside::Sends for Outgoing {
    async fn send(
        &self,
        request: hallkeep_outside::Request,
    ) -> Result<hallkeep_outside::Answer, hallkeep_outside::NotSent> {
        use hallkeep_outside::{Answer, LONGEST_ANSWER, Method, NotSent};
        let mut asks = match request.method {
            Method::Get => Request::get("/"),
            Method::Post => Request::post("/"),
        }
        .header(header::ACCEPT, request.accept);
        if let Some(shown) = request.authorization() {
            let mut shown = HeaderValue::from_str(&shown).map_err(|_| NotSent::Address)?;
            shown.set_sensitive(true);
            asks = asks.header(header::AUTHORIZATION, shown);
        }
        if request.form.is_some() {
            asks = asks.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        }
        // Whoever answers says who somebody is, so nobody on the way may.
        if request.address.scheme() != "https" {
            return Err(NotSent::Address);
        }
        let form = request
            .form
            .map_or_else(String::new, |form| form.to_string());
        // One byte more, to see that there is more.
        let answer = self.ask(
            request.address.as_str(),
            asks,
            form,
            LONGEST_ANSWER + 1,
            LASTS,
        );
        let answer = answer.await.map_err(|error| match error {
            NotTaken::Address | NotTaken::NotPublic => NotSent::Address,
            NotTaken::TooMuch => NotSent::TooMuch,
            _ => NotSent::NoAnswer,
        })?;
        let status = answer.status().as_u16();
        let body = Zeroizing::new(answer.into_body());
        if body.len() > LONGEST_ANSWER {
            return Err(NotSent::TooMuch);
        }
        Ok(Answer { status, body })
    }
}

impl ReadsMetadata for Outgoing {
    fn metadata_at<'a>(
        &'a self,
        address: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(async move {
            // Whoever answers says where the app's people go, so it has to be the app.
            if !self.allowed.is_safe(address) {
                return Err("The address does not begin with https, so anybody on the way could answer for the app.".to_owned());
            }
            let request =
                Request::get("/").header(header::ACCEPT, "application/samlmetadata+xml, */*;q=0.5");
            // One byte more, to see that there is more.
            let answer = self.ask(address, request, String::new(), LONGEST_METADATA + 1, LASTS);
            let answer = answer.await.map_err(|why| match why {
                NotTaken::TooMuch => TOO_LONG.to_owned(),
                why => why.to_string(),
            })?;
            let (status, body) = (answer.status(), answer.into_body());
            if status.is_redirection() {
                return Err(format!(
                    "The address leads on to another one ({status}), and Hallkeep does not follow. Give the one that it leads to."
                ));
            }
            if status != StatusCode::OK {
                return Err(NotTaken::Refused(status).to_string());
            }
            if body.len() > LONGEST_METADATA {
                return Err(TOO_LONG.to_owned());
            }
            String::from_utf8(body).map_err(|_| "What stands there is no text in UTF-8.".to_owned())
        })
    }
}

/// Bytes of an app's metadata that are read. Real ones have a few thousand.
const LONGEST_METADATA: usize = 128 * 1024;
const TOO_LONG: &str = "What stands there is longer than Hallkeep reads.";

/// It asks no proxy that a variable of the machine names, which would look the name up itself.
fn connector(allowed: &Allowed) -> HttpConnector<Resolver> {
    let mut connector = HttpConnector::new_with_resolver(Resolver(allowed.clone()));
    connector.set_connect_timeout(Some(CONNECTS_WITHIN));
    connector
}

/// What a certificate has to be for. None for a name that no certificate can have.
pub fn tls_name(host: &Host) -> Option<ServerName<'static>> {
    match host {
        Host::Domain(name) => ServerName::try_from(name.clone()).ok(),
        Host::Ipv4(four) => Some(IpAddr::from(*four).into()),
        Host::Ipv6(six) => Some(IpAddr::from(*six).into()),
    }
}

/// Sends the request, and leaves when so much of the answer was read.
async fn ask(
    stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
    request: Request<String>,
    reads: usize,
) -> Result<Response<Vec<u8>>, NotTaken> {
    let (mut sender, connection) = http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|error| why(&error))?;
    let asked = async {
        let mut answer = sender.send_request(request).await?;
        let mut body = Vec::new();
        while body.len() < reads
            && let Some(part) = answer.frame().await
        {
            if let Ok(data) = part?.into_data() {
                body.extend_from_slice(data.get(..reads - body.len()).unwrap_or(&data));
            }
        }
        Ok::<_, hyper::Error>(answer.map(|_| body))
    };
    let mut asked = pin!(asked);
    let answer = tokio::select! {
        answer = &mut asked => answer,
        ended = connection => match ended {
            Ok(()) => asked.await,
            Err(error) => Err(error),
        },
    };
    answer.map_err(|error| why(&error))
}

pub fn why(error: &(dyn Error + 'static)) -> NotTaken {
    let mut next = Some(error);
    while let Some(error) = next {
        if error.is::<NotAllowed>() {
            return NotTaken::NotPublic;
        }
        if let Some(error) = error.downcast_ref::<io::Error>() {
            // What it holds is not among its sources.
            if error.get_ref().is_some_and(|held| held.is::<TooMuch>()) {
                return NotTaken::TooMuch;
            }
            if error.kind() == io::ErrorKind::TimedOut {
                return NotTaken::TooSlow;
            }
        }
        next = error.source();
    }
    NotTaken::NotReached
}

/// One that reaches these networks beside all that is public.
#[cfg(test)]
pub fn outgoing(allowed: &str) -> Outgoing {
    let allowed = networks(allowed).unwrap();
    Outgoing::new(allowed.clone(), allowed).unwrap()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use hallkeep_scim::{App, Closing, Listing, Token, Ways};
    use time::OffsetDateTime;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// Refusal R7, for the address by which a program says who it is.
    #[tokio::test]
    async fn no_document_is_read_inside_the_network() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        for host in ["127.0.0.1", "localhost", "[::ffff:127.0.0.1]"] {
            let address = format!("https://{host}:{port}/client.json");
            let why = outgoing("").read(&address).await.unwrap_err();
            assert!(why.contains("not public"), "{host}: {why}");
        }
    }

    /// Refusal R7, for the server of an outside login. It is asked by https alone, also where a network is allowed.
    #[tokio::test]
    async fn another_login_server_is_asked_only_where_it_may_be() {
        use hallkeep_outside::{Fault, Kind, Login, Secret};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        for (allowed, fault) in [
            ("", Fault::AddressNotAllowed),
            // Nobody there shows a certificate.
            ("127.0.0.1", Fault::NoAnswer),
        ] {
            let kind = Kind::OpenId {
                issuer: format!("https://127.0.0.1:{port}"),
                only: None,
            };
            let returns_to = Url::parse("https://login.example.com/outside/back/a").unwrap();
            let login = Login::new(kind, "hallkeep", Secret::new("secret"), returns_to).unwrap();
            let sends = outgoing(allowed);
            let looks = login.look_up(&sends, OffsetDateTime::now_utc());
            let hangs_up = async {
                if !allowed.is_empty() {
                    drop(listener.accept().await.unwrap());
                }
            };
            let (found, ()) = tokio::join!(looks, hangs_up);
            assert_eq!(found.unwrap_err().fault, fault, "{allowed}");
        }
    }

    /// Refusal R7.
    #[test]
    fn only_public_addresses_are_reached() {
        let nothing = Allowed(Arc::new([]));
        for public in [
            "1.1.1.1",
            "9.255.255.255",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.167.255.255",
            "192.169.0.0",
            "223.255.255.255",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
            "::ffff:1.1.1.1",
            "64:ff9b::101:101",
        ] {
            assert!(nothing.takes(public.parse().unwrap()), "{public}");
        }
        for inside in [
            "0.0.0.0",
            "10.0.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "127.255.255.254",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.1",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.0.1",
            "198.18.0.1",
            "198.19.255.255",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            // The same, as version 6 writes them.
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::127.0.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b:1::7f00:1",
            "2002:7f00:1::",
            "2001:0:7f00:1::",
            "2001:db8::1",
            "3fff::1",
            "100::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
        ] {
            assert!(!nothing.takes(inside.parse().unwrap()), "{inside}");
        }
    }

    #[test]
    fn the_operator_allows_a_network_and_nothing_beside_it() {
        let allowed = Allowed(
            networks(" 10.20.0.0/16, fd12::/16 ,192.168.1.5")
                .unwrap()
                .into(),
        );
        for inside in [
            "10.20.0.1",
            "::ffff:10.20.0.1",
            "64:ff9b::a14:1",
            "fd12::1",
            "192.168.1.5",
        ] {
            assert!(allowed.takes(inside.parse().unwrap()), "{inside}");
        }
        for outside in ["10.21.0.1", "192.168.1.6", "fd13::1", "127.0.0.1"] {
            assert!(!allowed.takes(outside.parse().unwrap()), "{outside}");
        }
        assert_eq!(networks("").unwrap(), []);
        for wrong in [
            "10.20.0.0/33",
            "ten",
            "10.20",
            "a.example.com",
            "10.0.0.0/8;::1",
        ] {
            assert!(networks(wrong).is_none(), "{wrong}");
        }
    }

    /// Refusal R7: each way to write an address of this machine, none of which is connected to.
    #[tokio::test]
    async fn an_address_inside_is_refused_before_anything_is_connected() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        for host in [
            "127.0.0.1",
            "127.1",
            "2130706433",
            "0x7f000001",
            "0177.0.0.1",
            "0.0.0.0",
            "[::1]",
            "[::ffff:127.0.0.1]",
            "[64:ff9b::7f00:1]",
            // A name, which only the look-up tells.
            "localhost",
        ] {
            let address = format!("http://{host}:{port}/");
            let sent = outgoing("").send_form(&address, String::new()).await;
            assert_eq!(sent, Err(NotTaken::NotPublic), "{host}");
        }
        for none in [
            "",
            "ftp://a.example.com",
            "file:///etc/passwd",
            "a.example.com",
        ] {
            let sent = outgoing("").send_form(none, String::new()).await;
            assert_eq!(sent, Err(NotTaken::Address), "{none}");
        }
        // Not even one connection waits to be taken.
        let nobody = futures_free(&listener);
        assert!(nobody, "something was connected");
    }

    /// Whether nobody has connected.
    fn futures_free(listener: &TcpListener) -> bool {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        listener.poll_accept(&mut context).is_pending()
    }

    /// Answers each request with this, and gives what it was sent.
    async fn answers(listener: &TcpListener, answer: &str) -> String {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut read = Vec::new();
        // The last of what a form has, or of a request without a body.
        while !(read.ends_with(b"token=abc")
            || read.starts_with(b"GET") && read.ends_with(b"\r\n\r\n"))
        {
            assert_ne!(stream.read_buf(&mut read).await.unwrap(), 0);
        }
        stream.write_all(answer.as_bytes()).await.unwrap();
        String::from_utf8(read).unwrap()
    }

    /// Refusal R7: an answer without an end, of the kind that comes before the real one.
    #[tokio::test]
    async fn no_more_is_read_than_an_answer_takes() {
        const HINT: &str = "HTTP/1.1 103 Early Hints\r\nLink: </a.css>; rel=preload\r\n\r\n";
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/ended", listener.local_addr().unwrap());
        let outgoing = outgoing("127.0.0.0/8");
        let some = HINT.repeat(9) + "HTTP/1.1 200 OK\r\n\r\n";
        let sent = outgoing.send_form(&address, "token=abc".to_owned());
        let (sent, _) = tokio::join!(sent, answers(&listener, &some));
        assert_eq!(sent, Ok(()));

        let endless = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            // What comes before anything was asked is no answer.
            assert_ne!(stream.read(&mut [0; 1000]).await.unwrap(), 0);
            let hints = HINT.repeat(100);
            let mut written = 0;
            // Until nobody reads it any more.
            while stream.write_all(hints.as_bytes()).await.is_ok() {
                written += hints.len();
                assert!(written < 1 << 30, "it reads for ever");
            }
            written
        };
        let sent = outgoing.send_form(&address, "token=abc".to_owned());
        let (sent, written) = tokio::join!(sent, endless);
        assert_eq!(sent, Err(NotTaken::TooMuch));
        // What the machine itself takes in before anybody reads is a few megabytes at most.
        assert!(written < 20 * 1024 * 1024, "{written}");
    }

    /// All that is read counts, in however many pieces it comes.
    #[tokio::test]
    async fn what_is_read_in_pieces_is_counted_together() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stream, accepted) = tokio::join!(TcpStream::connect(address), listener.accept());
        let mut sending = accepted.unwrap().0;
        let sends = async move { sending.write_all(&[0; 5000]).await };
        let reads = async move {
            let left = 4500;
            let mut stream = Counted {
                stream: stream.unwrap(),
                left,
            };
            let mut read = 0;
            loop {
                match stream.read(&mut [0; 100]).await {
                    Ok(0) => return (read, None),
                    Ok(more) => read += more,
                    Err(error) => return (read, Some(why(&error))),
                }
            }
        };
        let (sent, read) = tokio::join!(sends, reads);
        sent.unwrap();
        assert_eq!(read, (4500, Some(NotTaken::TooMuch)));
    }

    /// An app that keeps no secret from whoever listens is one with a certificate nobody vouches for.
    #[tokio::test]
    async fn an_app_shows_a_certificate_before_it_is_told_anything() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let address = format!("https://localhost:{port}/ended");
        let outgoing = outgoing("127.0.0.0/8, ::1");
        let sent = outgoing.send_form(&address, "token=abc".to_owned());
        let app = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut hello = vec![0; 4096];
            let read = stream.read(&mut hello).await.unwrap();
            hello.truncate(read);
            stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
            hello
        };
        let (sent, hello) = tokio::join!(sent, app);
        assert_eq!(sent, Err(NotTaken::NotReached));
        // The first message of TLS, which says whom it wants to reach.
        assert_eq!(hello.first(), Some(&0x16));
        assert!(hello.windows(9).any(|piece| piece == b"localhost"));
        assert!(!hello.windows(5).any(|piece| piece == b"token"));
    }

    #[tokio::test]
    async fn an_app_is_asked_for_by_the_whole_address_that_it_gave() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let outgoing = outgoing("127.0.0.0/8, ::1");
        let address = format!("http://localhost:{port}/a%20b/ended?of=wiki&x=%2F");
        let sent = outgoing.send_form(&address, "token=abc".to_owned());
        let answer = "HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\n";
        let (sent, read) = tokio::join!(sent, answers(&listener, answer));
        assert_eq!(sent, Ok(()));
        let first = "POST /a%20b/ended?of=wiki&x=%2F HTTP/1.1\r\n";
        assert!(read.starts_with(first), "{read}");
        let read = read.to_lowercase();
        assert!(read.contains(&format!("\r\nhost: localhost:{port}\r\n")));
        assert!(read.contains("\r\ncontent-length: 9\r\n"), "{read}");
    }

    #[tokio::test]
    async fn an_app_has_to_say_that_it_took_it_and_is_followed_nowhere() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let elsewhere = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!(
            "http://localhost:{}/ended",
            listener.local_addr().unwrap().port()
        );
        let there = elsewhere.local_addr().unwrap();
        let outgoing = outgoing("127.0.0.0/8, ::1");
        for (answer, expected) in [
            ("200 OK".to_owned(), Ok(())),
            ("204 No Content".to_owned(), Ok(())),
            (
                "201 Created".to_owned(),
                Err(NotTaken::Refused(StatusCode::CREATED)),
            ),
            (
                "400 Bad Request".to_owned(),
                Err(NotTaken::Refused(StatusCode::BAD_REQUEST)),
            ),
            (
                format!("307 Temporary Redirect\r\nLocation: http://{there}/"),
                Err(NotTaken::Redirect(StatusCode::TEMPORARY_REDIRECT)),
            ),
        ] {
            let answer =
                format!("HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let sent = outgoing.send_form(&address, "token=abc".to_owned());
            let (sent, read) = tokio::join!(sent, answers(&listener, &answer));
            assert_eq!(sent, expected);
            assert!(read.starts_with("POST /ended HTTP/1.1\r\n"), "{read}");
            assert!(read.contains("application/x-www-form-urlencoded"), "{read}");
        }
        assert!(futures_free(&elsewhere));
        drop(listener);
        let sent = outgoing.send_form(&address, "token=abc".to_owned()).await;
        assert_eq!(sent, Err(NotTaken::NotReached));
    }

    /// Refusal: a program known by an address over plain http, but in a network that is named for that.
    #[tokio::test]
    async fn a_program_is_asked_over_https_or_in_a_named_network() {
        for (address, named) in [
            ("http://203.0.114.9/client.json", ""),
            ("http://203.0.114.9/client.json", "10.0.0.0/8"),
            ("http://agent.example.com/client.json", "10.0.0.0/8"),
        ] {
            let why = outgoing(named).read(address).await.unwrap_err();
            assert!(
                why.contains("does not begin with https"),
                "{address}: {why}"
            );
        }
    }

    /// Keeps what it is given to send.
    struct Keeps(Mutex<Option<hallkeep_scim::Request>>);

    impl Sends for Keeps {
        async fn send(&self, request: hallkeep_scim::Request) -> Result<Answer, NotSent> {
            *self.0.lock().unwrap() = Some(request);
            Err(NotSent::NoAnswer)
        }
    }

    /// The first request to an app at this address, with the token `sesame-opens`.
    async fn first(address: &str) -> hallkeep_scim::Request {
        let token = Token::new("sesame-opens").unwrap();
        let app = App::new(address, token, Ways::default(), Closing::Deactivate, false).unwrap();
        let keeps = Keeps(Mutex::new(None));
        let now = OffsetDateTime::now_utc();
        app.read_on(&keeps, &mut Listing::new(), now)
            .await
            .unwrap_err();
        keeps.0.into_inner().unwrap().unwrap()
    }

    /// Takes one request whole, answers it with this and is gone. It gives what it was sent.
    async fn takes(listener: &TcpListener, answer: &[u8]) -> String {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut read = Vec::new();
        loop {
            let text = String::from_utf8_lossy(&read).to_lowercase();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = head.split_once("content-length: ");
                let length = length.map_or("0", |(_, after)| after.lines().next().unwrap());
                if body.len() >= length.parse().unwrap() {
                    break;
                }
            }
            assert_ne!(stream.read_buf(&mut read).await.unwrap(), 0);
        }
        // Whoever has read enough goes, and then the rest cannot be written.
        drop(stream.write_all(answer).await);
        String::from_utf8(read).unwrap()
    }

    /// Refusals R7 and R40: an app's address inside the network gets no token.
    #[tokio::test]
    async fn no_token_for_accounts_goes_inside_the_network() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        for host in ["127.0.0.1", "localhost", "[::ffff:127.0.0.1]"] {
            let request = first(&format!("https://{host}:{port}/scim")).await;
            let sent = outgoing("").send(request).await;
            assert_eq!(sent.unwrap_err(), NotSent::Address, "{host}");
        }
        assert!(futures_free(&listener), "something was connected");
    }

    #[tokio::test]
    async fn an_app_is_asked_about_accounts_as_the_request_says() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/scim/v2", listener.local_addr().unwrap());
        let outgoing = outgoing("127.0.0.0/8");
        let request = first(&address).await;
        for (method, name, body) in [
            (Method::Get, "GET", None),
            (Method::Post, "POST", Some("{\"a\":\"é\"}")),
            (Method::Put, "PUT", Some("{}")),
            (Method::Patch, "PATCH", Some("{}")),
            (Method::Delete, "DELETE", None),
        ] {
            let mut request = request.clone();
            request.method = method;
            request.body = body.map(str::to_owned);
            let (path, query) = (request.address.path(), request.address.query().unwrap());
            let line = format!("{name} {path}?{query} HTTP/1.1\r\n");
            let media_type = request.media_type;
            let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
            let (sent, read) = tokio::join!(outgoing.send(request), takes(&listener, answer));
            let sent = sent.unwrap();
            assert_eq!((sent.status, sent.body.as_slice()), (200, &b"{}"[..]));
            assert_eq!(sent.retry_after, None);
            assert!(read.starts_with(&line), "{read}");
            assert!(read.contains("\r\nauthorization: Bearer sesame-opens\r\n"));
            assert!(read.contains(&format!("\r\naccept: {media_type}\r\n")));
            let says_type = read.contains(&format!("\r\ncontent-type: {media_type}\r\n"));
            assert_eq!(says_type, body.is_some(), "{read}");
            assert!(read.ends_with(&format!("\r\n\r\n{}", body.unwrap_or_default())));
        }
    }

    /// Refusal R40: the token follows no redirect. What an app says is given back whatever its number is, and
    /// one that says nothing whole is not asked again.
    #[tokio::test]
    async fn an_app_is_heard_out_and_asked_once() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let elsewhere = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let there = elsewhere.local_addr().unwrap();
        let address = format!("http://{}/scim", listener.local_addr().unwrap());
        let outgoing = outgoing("127.0.0.0/8");
        let request = first(&address).await;
        for (status, header, after) in [
            ("302 Found", format!("Location: http://{there}/"), None),
            (
                "307 Temporary Redirect",
                format!("Location: http://{there}/"),
                None,
            ),
            ("401 Unauthorized", "X: y".to_owned(), None),
            (
                "429 Too Many Requests",
                "Retry-After: 120".to_owned(),
                Some("120"),
            ),
            (
                "503 Service Unavailable",
                "Retry-After: \u{e9}".to_owned(),
                None,
            ),
        ] {
            let answer = format!("HTTP/1.1 {status}\r\n{header}\r\nContent-Length: 3\r\n\r\nwhy");
            let asked = outgoing.send(request.clone());
            let (sent, _) = tokio::join!(asked, takes(&listener, answer.as_bytes()));
            let sent = sent.unwrap();
            assert!(status.starts_with(&sent.status.to_string()), "{status}");
            assert_eq!(sent.retry_after.as_deref(), after, "{status}");
            assert_eq!(sent.body, b"why", "{status}");
        }
        for broken in [
            "",
            "HTTP/1.1 200 OK\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nwh",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nwhy\r\n",
            "nothing of the kind\r\n\r\n",
        ] {
            let asked = outgoing.send(request.clone());
            let (sent, _) = tokio::join!(asked, takes(&listener, broken.as_bytes()));
            assert_eq!(sent.unwrap_err(), NotSent::NoAnswer, "{broken}");
        }
        assert!(futures_free(&listener), "it was asked again");
        assert!(futures_free(&elsewhere), "it was followed");
        drop(listener);
        let sent = outgoing.send(request).await;
        assert_eq!(sent.unwrap_err(), NotSent::NoAnswer);
    }

    #[tokio::test]
    async fn a_whole_page_of_accounts_is_read_and_no_more() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/scim", listener.local_addr().unwrap());
        let outgoing = outgoing("127.0.0.0/8");
        let request = first(&address).await;
        let sized = |length: usize| {
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n");
            [head.into_bytes(), vec![b'a'; length]].concat()
        };
        for (length, read) in [
            (LONGEST_ANSWER, Ok(LONGEST_ANSWER)),
            (LONGEST_ANSWER + 1, Err(NotSent::TooMuch)),
            (3 * LONGEST_ANSWER, Err(NotSent::TooMuch)),
        ] {
            let answer = sized(length);
            let asked = outgoing.send(request.clone());
            let (sent, _) = tokio::join!(asked, takes(&listener, &answer));
            assert_eq!(sent.map(|answer| answer.body.len()), read);
        }
        // Nor when it comes before the answer.
        let hints = "HTTP/1.1 103 Early Hints\r\nLink: </a.css>\r\n\r\n".repeat(50_000);
        let asked = outgoing.send(request);
        let (sent, _) = tokio::join!(asked, takes(&listener, hints.as_bytes()));
        assert_eq!(sent.unwrap_err(), NotSent::TooMuch);
    }

    /// Also one that goes on saying a little.
    #[tokio::test]
    async fn an_app_has_so_long_for_all_of_its_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        let outgoing = outgoing("127.0.0.0/8");
        let lasts = Duration::from_millis(200);
        let asked = outgoing.ask(&address, Request::get("/"), String::new(), 1000, lasts);
        let drips = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            // What comes before anything was asked is no answer.
            assert_ne!(stream.read(&mut [0; 1000]).await.unwrap(), 0);
            let head = b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n";
            stream.write_all(head).await.unwrap();
            while stream.write_all(b"a").await.is_ok() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let (sent, ()) = tokio::join!(asked, drips);
        assert_eq!(sent.unwrap_err(), NotTaken::TooSlow);
    }

    /// Refusal: an app's metadata that somebody on the way could have written, that is inside the network, that
    /// is somewhere else than was said, or that has no end.
    #[tokio::test]
    async fn metadata_is_read_from_the_address_that_was_given_and_no_other() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let elsewhere = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let address = format!("http://127.0.0.1:{port}/metadata?of=wiki");
        for (address, allowed, why) in [
            ("http://203.0.114.9/", "", "does not begin with https"),
            (
                "http://wiki.example.com/",
                "10.0.0.0/8",
                "does not begin with https",
            ),
            ("ftp://203.0.114.9/", "", "does not begin with https"),
            (&address, "", "does not begin with https"),
            (&address.replace("http", "https"), "", "not public"),
            ("wiki", "", "does not begin with https"),
        ] {
            let said = outgoing(allowed).metadata_at(address).await.unwrap_err();
            assert!(said.contains(why), "{address}: {said}");
        }
        assert!(futures_free(&listener));

        let there = elsewhere.local_addr().unwrap();
        let long = "a".repeat(LONGEST_METADATA);
        for (status, body, expected) in [
            ("200 OK", "<wiki/>", Ok("<wiki/>")),
            ("200 OK", long.as_str(), Ok(long.as_str())),
            ("200 OK", &format!("{long}a"), Err("longer than Hallkeep")),
            ("404 Not Found", "secret", Err("404")),
            (
                &format!("302 Found\r\nLocation: http://{there}/"),
                "",
                Err("leads on to another"),
            ),
        ] {
            let length = body.len();
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            );
            let outgoing = outgoing("127.0.0.0/8");
            let (said, read) =
                tokio::join!(outgoing.metadata_at(&address), answers(&listener, &answer));
            assert!(
                read.starts_with("GET /metadata?of=wiki HTTP/1.1\r\n"),
                "{read}"
            );
            match (said, expected) {
                (Ok(said), Ok(expected)) => assert_eq!(said, expected),
                (Err(said), Err(expected)) => {
                    assert!(said.contains(expected), "{said}");
                    assert!(!said.contains("secret"), "{said}");
                }
                (said, expected) => panic!("{said:?} {expected:?}"),
            }
        }
        assert!(futures_free(&elsewhere));
    }
}
