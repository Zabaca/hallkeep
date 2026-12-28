//! The mail server that the operator names, and how a letter is sent (ticket 13).
//!
//! An organization can name one of its own for its letters. An admin wrote that, so it is reached as an
//! app is: at public addresses, and at others only where the operator allows it ([`Outgoing`]). The
//! operator's own can stand anywhere.
//!
//! Every step is taken by itself, because what a mail server answers says something else at each: that
//! it does not take a recipient is about one letter, and that it does not take the login is about all.

use std::error::Error;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use clap::Args;
use hallkeep_core::{
    LETTERS_IN_A_DAY, MOST_LETTERS_IN_A_DAY, Mail, MailSecurity, MailServer, NoAddress,
    OrganizationId, OwnMailServer, Postbox, Undelivered, mail_address,
};
use hallkeep_keys::KeyRing;
use lettre::transport::smtp::Error as SmtpError;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{AsyncSmtpConnection, AsyncTokioStream};
use lettre::transport::smtp::commands;
use lettre::transport::smtp::extension::ClientId;
use lettre::transport::smtp::response::Severity;
use serde_json::json;
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls;
use url::Host;
use zeroize::Zeroizing;

use crate::config::{AddressSetting, Faults, Setting};
use crate::jobs::letters::opened;
use crate::links::typed_address;
use at_once::{AtOnce, Held};

use crate::outgoing::{Counted, NotTaken, Outgoing, OutgoingSettings, tls_name, why};

mod at_once;
mod letter;
#[cfg(test)]
pub mod test_server;

/// How long sending one letter takes at most.
#[derive(Clone, Copy, Debug)]
pub struct Patience {
    /// Until the mail server is ready for the letter. It may keep whoever is new to it waiting for a while
    /// before it says anything.
    ready: Duration,
    /// From then on, until it says that it took the letter. Whoever does not wait for that does not know
    /// whether it did, and some look at a letter for long.
    taken: Duration,
}

/// Together less than a job may take.
pub const PATIENT: Patience = Patience {
    ready: Duration::from_secs(45),
    taken: Duration::from_secs(60),
};
/// While someone waits to hear whether it works. Together less than a request may take.
const WHILE_SOMEONE_WAITS: Patience = Patience {
    ready: Duration::from_secs(9),
    taken: Duration::from_secs(8),
};
/// The letter is sent by then, whatever comes of saying goodbye.
const GOODBYE: Duration = Duration::from_secs(1);

/// How the operator names it.
#[derive(Args)]
pub struct MailSettings {
    /// The mail server that letters go through, such as smtp.example.com. Without it, Hallkeep sends
    /// none and shows each link to whoever is to pass it on.
    #[arg(long, env = "HALLKEEP_MAIL_HOST", value_name = "HOST")]
    mail_host: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_MAIL_HOST_FILE", value_name = "FILE")]
    mail_host_file: Option<PathBuf>,
    /// Its port. [default: 465 for tls, 587 for starttls, 25 for none]
    #[arg(long, env = "HALLKEEP_MAIL_PORT", value_name = "PORT")]
    mail_port: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_MAIL_PORT_FILE", value_name = "FILE")]
    mail_port_file: Option<PathBuf>,
    /// How letters are kept from others on the way there: tls, starttls, or none, which keeps them from
    /// nobody and is only for a mail server on the same machine or network. [default: tls]
    #[arg(long, env = "HALLKEEP_MAIL_SECURITY", value_name = "HOW")]
    mail_security: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_MAIL_SECURITY_FILE", value_name = "FILE")]
    mail_security_file: Option<PathBuf>,
    /// What the mail server knows Hallkeep by, if it asks for that.
    #[arg(long, env = "HALLKEEP_MAIL_LOGIN", value_name = "NAME")]
    mail_login: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_MAIL_LOGIN_FILE", value_name = "FILE")]
    mail_login_file: Option<PathBuf>,
    /// The password that belongs to it.
    #[arg(
        long,
        env = "HALLKEEP_MAIL_PASSWORD",
        hide_env_values = true,
        value_name = "PASSWORD"
    )]
    mail_password: Option<String>,
    /// A file with that in it.
    #[arg(
        long,
        env = "HALLKEEP_MAIL_PASSWORD_FILE",
        hide_env_values = true,
        value_name = "FILE"
    )]
    mail_password_file: Option<PathBuf>,
    /// The address that letters come from, such as login@example.com.
    #[arg(long, env = "HALLKEEP_MAIL_SENDER", value_name = "ADDRESS")]
    mail_sender: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_MAIL_SENDER_FILE", value_name = "FILE")]
    mail_sender_file: Option<PathBuf>,
    /// The name that letters come from. [default: Hallkeep]
    #[arg(long, env = "HALLKEEP_MAIL_SENDER_NAME", value_name = "NAME")]
    mail_sender_name: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_MAIL_SENDER_NAME_FILE", value_name = "FILE")]
    mail_sender_name_file: Option<PathBuf>,
    /// How many invitations each organization may send in a day through this mail server, or through one
    /// of its own that it has no login for, from 1 to 100000. To one address it is 5, whatever this says.
    /// [default: 200]
    #[arg(long, env = "HALLKEEP_MAIL_LETTERS_A_DAY", value_name = "NUMBER")]
    mail_letters_a_day: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_MAIL_LETTERS_A_DAY_FILE", value_name = "FILE")]
    mail_letters_a_day_file: Option<PathBuf>,
    /// How many letters each copy of the program has on their way at once, from 2 to 1000, and so how
    /// many connections the mail server sees from it. With several copies, divide what the mail server
    /// allows by their number. A fifth is for invitations and letters to admins, the rest for codes and
    /// recovery links. When the mail server turns some away, fewer go at once by themselves. [default: 50]
    #[arg(long, env = "HALLKEEP_LETTERS_AT_ONCE", value_name = "NUMBER")]
    letters_at_once: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_LETTERS_AT_ONCE_FILE", value_name = "FILE")]
    letters_at_once_file: Option<PathBuf>,
}

const LETTERS_AT_ONCE: usize = 50;
const MOST_LETTERS_AT_ONCE: usize = 1000;

/// A mail server with its password, so it has no `Debug`.
#[derive(Clone)]
pub struct Opened {
    pub server: MailServer,
    pub password: Option<Zeroizing<String>>,
}

impl MailSettings {
    /// None when it is wrong.
    pub fn letters_a_day(&self, faults: &mut Faults) -> Option<i64> {
        let setting = Setting {
            name: "How many invitations an organization may send in a day",
            variable: "HALLKEEP_MAIL_LETTERS_A_DAY",
            example: "",
            given: self.mail_letters_a_day.as_deref(),
            file: self.mail_letters_a_day_file.as_deref(),
        };
        let text = match setting.read() {
            Ok(Some(text)) => text,
            Ok(None) => return Some(LETTERS_IN_A_DAY),
            Err(fault) => {
                faults.add(fault);
                return None;
            }
        };
        let letters = text.parse().ok();
        let letters = letters.filter(|number| (1..=MOST_LETTERS_IN_A_DAY).contains(number));
        if letters.is_none() {
            faults.add(format!("HALLKEEP_MAIL_LETTERS_A_DAY cannot be used. Give a number from 1 to {MOST_LETTERS_IN_A_DAY}, or leave it out for {LETTERS_IN_A_DAY}. [mail_letters_a_day_wrong]"));
        }
        letters
    }

    /// None when it is wrong.
    pub fn letters_at_once(&self, faults: &mut Faults) -> Option<usize> {
        let setting = Setting {
            name: "How many letters are on their way at once",
            variable: "HALLKEEP_LETTERS_AT_ONCE",
            example: "",
            given: self.letters_at_once.as_deref(),
            file: self.letters_at_once_file.as_deref(),
        };
        let text = match setting.read() {
            Ok(Some(text)) => text,
            Ok(None) => return Some(LETTERS_AT_ONCE),
            Err(fault) => {
                faults.add(fault);
                return None;
            }
        };
        let letters = text.parse().ok();
        // One for codes and one for all other letters.
        let letters = letters.filter(|number| (2..=MOST_LETTERS_AT_ONCE).contains(number));
        if letters.is_none() {
            faults.add(format!("HALLKEEP_LETTERS_AT_ONCE cannot be used. Give a number from 2 to {MOST_LETTERS_AT_ONCE}, or leave it out for {LETTERS_AT_ONCE}. [letters_at_once_wrong]"));
        }
        letters
    }

    /// None when something is wrong, and None in it when there is no mail server.
    pub fn read(&self, faults: &mut Faults) -> Option<Option<Opened>> {
        let mut is_wrong = false;
        let mut text = |name, variable, given: &Option<String>, file: &Option<PathBuf>| {
            let setting = Setting {
                name,
                variable,
                example: "",
                given: given.as_deref(),
                file: file.as_deref(),
            };
            setting.read().unwrap_or_else(|fault| {
                faults.add(fault);
                is_wrong = true;
                None
            })
        };
        let host = text(
            "The mail server",
            "HALLKEEP_MAIL_HOST",
            &self.mail_host,
            &self.mail_host_file,
        );
        let port = text(
            "The mail server's port",
            "HALLKEEP_MAIL_PORT",
            &self.mail_port,
            &self.mail_port_file,
        );
        let security = text(
            "How letters are kept from others on the way",
            "HALLKEEP_MAIL_SECURITY",
            &self.mail_security,
            &self.mail_security_file,
        );
        let login = text(
            "The login at the mail server",
            "HALLKEEP_MAIL_LOGIN",
            &self.mail_login,
            &self.mail_login_file,
        );
        let password = text(
            "The password at the mail server",
            "HALLKEEP_MAIL_PASSWORD",
            &self.mail_password,
            &self.mail_password_file,
        );
        let sender = text(
            "The address that letters come from",
            "HALLKEEP_MAIL_SENDER",
            &self.mail_sender,
            &self.mail_sender_file,
        );
        let sender_name = text(
            "The name that letters come from",
            "HALLKEEP_MAIL_SENDER_NAME",
            &self.mail_sender_name,
            &self.mail_sender_name_file,
        );
        if is_wrong {
            return None;
        }
        let Some(host) = host else {
            let others = [&port, &security, &login, &password, &sender, &sender_name];
            if others.iter().any(|other| other.is_some()) {
                faults.add("Something is said about a mail server, and not which one it is. Set HALLKEEP_MAIL_HOST to it, such as smtp.example.com, or take the other settings that begin with HALLKEEP_MAIL_ out. [mail_host_missing]".to_owned());
                return None;
            }
            return Some(None);
        };
        let mut wrong = |fault: &str| {
            faults.add(fault.to_owned());
            is_wrong = true;
        };
        let security = match &security {
            None => MailSecurity::Tls,
            Some(name) => MailSecurity::from_name(name).unwrap_or_else(|| {
                wrong("HALLKEEP_MAIL_SECURITY cannot be used. Give tls, starttls or none. [mail_security_wrong]");
                MailSecurity::Tls
            }),
        };
        let port = match &port {
            None => security.usual_port(),
            Some(port) => port.parse().ok().filter(|port| *port > 0).unwrap_or_else(|| {
                wrong("HALLKEEP_MAIL_PORT cannot be used. Give a number, such as 465, or leave it out. [mail_port_wrong]");
                0
            }),
        };
        if Host::parse(&host).is_err() {
            wrong(
                "HALLKEEP_MAIL_HOST cannot be used. Give a name or an address and nothing else, such as smtp.example.com. The port goes in HALLKEEP_MAIL_PORT. [mail_host_wrong]",
            );
        }
        if login.is_some() != password.is_some() {
            wrong(
                "Only one of HALLKEEP_MAIL_LOGIN and HALLKEEP_MAIL_PASSWORD is given. Set both, or neither for a mail server that asks for none. [mail_login_incomplete]",
            );
        } else if login.is_some() && security == MailSecurity::None {
            wrong(
                "With HALLKEEP_MAIL_SECURITY=none anybody on the way could read the password at the mail server. Use tls or starttls, or take HALLKEEP_MAIL_LOGIN and HALLKEEP_MAIL_PASSWORD out. [mail_password_open]",
            );
        }
        let sender = sender.as_ref().map(|sender| mail_address(sender));
        match &sender {
            None => wrong(
                "The address that letters come from is not given. Set HALLKEEP_MAIL_SENDER to it, such as login@example.com. The mail server has to let Hallkeep send as it. [mail_sender_missing]",
            ),
            Some(Err(NoAddress::Malformed)) => wrong(
                "HALLKEEP_MAIL_SENDER cannot be used. Give one address and nothing else, such as login@example.com. The name goes in HALLKEEP_MAIL_SENDER_NAME. [mail_sender_wrong]",
            ),
            Some(Err(why)) => wrong(&format!(
                "HALLKEEP_MAIL_SENDER cannot be used. {why} {} [mail_sender_wrong]",
                why.fix()
            )),
            Some(Ok(_)) => {}
        }
        if is_wrong {
            return None;
        }
        let kept = |text: Zeroizing<String>| text.as_str().to_owned();
        Some(Some(Opened {
            server: MailServer {
                host: kept(host),
                port,
                security,
                login: login.map(kept),
                sender: sender?.ok()?,
                sender_name: sender_name.map_or_else(|| "Hallkeep".to_owned(), kept),
            },
            password,
        }))
    }
}

/// `hallkeep test-mail`: tries the installation's own mail server, for whoever is at the machine.
pub async fn test(
    settings: &MailSettings,
    address: &AddressSetting,
    to: &str,
    json: bool,
) -> Result<String, String> {
    let to = typed_address("The address", to)?;
    let mut faults = Faults::default();
    let own = settings.read(&mut faults);
    // Only organizations' mail servers are held to the networks that are allowed.
    let outgoing = OutgoingSettings::of("").read(&mut faults);
    let name = address.read(&mut faults);
    let (Some(own), Some(outgoing), Some(name)) = (own, outgoing, name) else {
        return Err(faults.to_string());
    };
    let mailer = Mailer::new(own, &outgoing, name.domain().to_owned());
    let mail = Mail {
        to,
        subject: "A test from Hallkeep".to_owned(),
        text: "The mail server works: this letter came through it.\n\nYou need not do anything."
            .to_owned(),
        code: None,
        link: None,
        good_until: None,
    };
    match mailer.send(&mail).await {
        Ok(()) if json => Ok(format!("{:#}", json!({ "address": mail.to, "sent": true }))),
        Ok(()) => Ok(format!(
            "The mail server took a letter for {}. Look whether it arrives, also where unwanted mail goes.",
            mail.to
        )),
        Err(why) => Err(format!("{why} [{}]", why.code())),
    }
}

/// One of the connections with which it is tried how many the mail server takes.
#[derive(Clone, Copy, Debug)]
pub struct Tried {
    /// When it is made. The server turns away whoever comes last, and who that is must not go by how long it took
    /// to look up whom a letter is for.
    pub from: Instant,
    /// Until when it is kept.
    pub until: Instant,
}

/// None when no more letters go than the server was seen to take.
pub type Trial = Option<Tried>;

/// Sends letters. What it is made with holds a password, so it has no `Debug`.
#[derive(Clone)]
pub struct Mailer {
    /// The installation's own.
    own: Option<Opened>,
    /// To that one.
    anywhere: Outgoing,
    /// To those that organizations name.
    outgoing: Outgoing,
    /// What Hallkeep calls itself: its own public name, and not what its machine is called inside.
    name: String,
    /// How many letters its own mail server takes at once.
    at_once: Arc<AtOnce>,
    /// Another authority than those that the machine trusts.
    #[cfg(test)]
    trusted: Option<tokio_rustls::TlsConnector>,
}

/// Why a letter was not sent. It holds no secret, and nothing of who the letter is for. Whoever looks
/// after the mail server reads it, who can be an admin of one organization: it does not say what a
/// name led to, nor what the server answered but for its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotSent {
    #[error(
        "Hallkeep has no mail server. Whoever runs it can name one with HALLKEEP_MAIL_HOST. Until then, links are passed on by hand."
    )]
    NoServer,
    #[error(
        "The mail server's name cannot be used. Give a name or an address and nothing else, such as smtp.example.com."
    )]
    Host,
    #[error(
        "The mail server is in a network that is not public. If it belongs there, whoever runs Hallkeep can allow that network with HALLKEEP_OUTGOING_NETWORKS."
    )]
    NotPublic,
    #[error(
        "The mail server could not be reached. Check its name and its port, and that it takes connections from this machine: many networks close port 25, and some the others too."
    )]
    NotReached,
    #[error(
        "The mail server took too long to answer. Check its name and its port. One that expects TLS from the start says nothing on a connection without it, and the other way round: port 465 usually goes with tls, and port 587 with starttls."
    )]
    TooSlow,
    #[error(
        "The mail server's certificate is not one that this machine trusts for that name. Use the name that the certificate is for, or have this machine trust the authority that made it."
    )]
    Certificate,
    #[error(
        "The mail server does not speak TLS in this way on this port. Port 465 usually goes with tls, and port 587 with starttls."
    )]
    NoTls,
    #[error(
        "The mail server does not offer STARTTLS on this port, so letters would go there open to everybody on the way. Try tls, usually with port 465."
    )]
    NoStarttls,
    #[error("What answered is not a mail server, or one that Hallkeep cannot understand.")]
    NotUnderstood,
    #[error(
        "The mail server ended the connection before it was given the letter. Look in its own log for why: it may not take mail from this machine, or not in this way on this port."
    )]
    HungUp,
    #[error(
        "The mail server turned Hallkeep away before anything was sent ({0}). It may not take mail from this machine."
    )]
    TurnedAway(u16),
    /// Said in so many words. Any other step can bring it.
    #[error(
        "The mail server takes no more connections at once from Hallkeep ({0}). Letters wait and are tried again. If it goes on, have the mail server allow more, or let fewer letters go at once."
    )]
    TooMany(u16),
    #[error(
        "The mail server asks for no login on this connection. Take the login and the password out, or check the port."
    )]
    NoLogin,
    #[error("There is a login for the mail server, and no password. Give both again.")]
    NoPassword,
    #[error(
        "The mail server did not take the login ({0}). Check the name and the password. Some servers want a password made for programs."
    )]
    Login(u16),
    #[error(
        "The mail server does not let Hallkeep send as the address that letters come from ({0}). Use an address that belongs to its login, or give it a login if it has none."
    )]
    Sender(u16),
    #[error(
        "The mail server does not pass letters on for Hallkeep ({0}). Give it a login if it has none, or have the mail server take letters for others from this machine."
    )]
    Relay(u16),
    #[error("The mail server does not take letters for this recipient ({0}).")]
    Recipient(u16),
    /// Said in so many words, or by a number that means nothing else.
    #[error(
        "The mail server says that there is no such recipient ({0}). Look for a mistake in the address, or ask the person for another one."
    )]
    NoRecipient(u16),
    #[error("The mail server did not take the letter ({0}).")]
    Letter(u16),
    /// It may have gone out, so it is not sent again and again.
    #[error(
        "The mail server was given the letter and did not say whether it took it. Look whether it arrived before you send it again, and in the mail server's own log for what went wrong."
    )]
    NotConfirmed,
    /// The letter itself is at fault, and no server would take it.
    #[error("The letter is for something that is no address, or that no mail server takes.")]
    NoAddress,
}

impl NotSent {
    /// A name for programs, which never changes.
    pub fn code(self) -> &'static str {
        match self {
            Self::NoServer => "mail_not_set_up",
            Self::Host => "mail_host_wrong",
            Self::NotPublic => "mail_not_public",
            Self::NotReached => "mail_not_reached",
            Self::TooSlow => "mail_too_slow",
            Self::Certificate => "mail_certificate_not_trusted",
            Self::NoTls => "mail_no_tls",
            Self::NoStarttls => "mail_no_starttls",
            Self::NotUnderstood => "mail_not_understood",
            Self::HungUp => "mail_hung_up",
            Self::TurnedAway(_) => "mail_turned_away",
            Self::TooMany(_) => "mail_too_many_connections",
            Self::NoLogin => "mail_no_login",
            Self::NoPassword => "mail_no_password",
            Self::Login(_) => "mail_login_refused",
            Self::Sender(_) => "mail_sender_refused",
            Self::Relay(_) => "mail_relay_refused",
            Self::Recipient(_) => "mail_recipient_refused",
            Self::NoRecipient(_) => "mail_recipient_unknown",
            Self::Letter(_) => "mail_letter_refused",
            Self::NotConfirmed => "mail_not_confirmed",
            Self::NoAddress => "mail_no_address",
        }
    }

    /// Whether it is about this letter alone, and says nothing of any other: an answer for good
    /// (5xx) to its recipient or to what is in it.
    pub fn is_refusal(self) -> bool {
        match self {
            Self::Recipient(answer) | Self::Letter(answer) => answer >= 500,
            Self::NoRecipient(_) | Self::NoAddress => true,
            _ => false,
        }
    }

    /// Whether another try would only get the same answer.
    pub fn is_final(self) -> bool {
        matches!(self, Self::NoRecipient(_) | Self::NoAddress)
    }

    /// Whether it can be about this letter or about whoever sends. Servers say no in many ways once they know
    /// whom a letter is from and for. With 421 a server ends the talk, whatever it was about.
    pub fn is_in_doubt(self) -> bool {
        match self {
            Self::Sender(answer)
            | Self::Relay(answer)
            | Self::Recipient(answer)
            | Self::Letter(answer) => answer != 421 && !self.is_refusal(),
            _ => false,
        }
    }

    /// Whether the server may have had enough connections. Many say so with 421 and in no words that all use,
    /// and it is also what one says that is about to stop.
    fn may_be_too_many(self) -> bool {
        match self {
            Self::TooMany(_) => true,
            Self::TurnedAway(answer)
            | Self::Login(answer)
            | Self::Sender(answer)
            | Self::Relay(answer)
            | Self::Recipient(answer)
            | Self::Letter(answer) => answer == 421,
            _ => false,
        }
    }
}

impl From<NotSent> for Undelivered {
    fn from(why: NotSent) -> Self {
        let said = why.to_string();
        let (detail, fix) = match said.split_once(". ") {
            Some((detail, fix)) => (format!("{detail}."), fix.to_owned()),
            None => (
                said,
                "Look in the mail server's own log for why, or ask whoever runs it.".to_owned(),
            ),
        };
        Self {
            code: why.code(),
            detail,
            fix,
        }
    }
}

/// The mailer, for the API, where somebody waits for what comes of a letter.
pub struct Post {
    pub mailer: Mailer,
    pub ring: Arc<KeyRing>,
}

/// Of an installation without a mail server.
#[cfg(test)]
pub fn no_post(ring: Arc<KeyRing>) -> Arc<Post> {
    let outgoing = OutgoingSettings::of("").read(&mut Faults::default());
    let name = "login.example.com".to_owned();
    let mailer = Mailer::new(None, &outgoing.unwrap(), name);
    Arc::new(Post { mailer, ring })
}

impl Postbox for Post {
    fn has_server(&self) -> bool {
        self.mailer.has_server()
    }

    fn send_through<'a>(
        &'a self,
        organization: OrganizationId,
        server: OwnMailServer,
        mail: &'a Mail,
    ) -> Pin<Box<dyn Future<Output = Result<(), Undelivered>> + Send + 'a>> {
        Box::pin(async move {
            let opened = opened(&self.ring, organization, server).map_err(|error| {
                tracing::error!(code = error.code(), "{error}");
                Undelivered {
                    code: error.code(),
                    detail: "The password for the mail server cannot be opened with Hallkeep's key ring.".to_owned(),
                    fix: "Give the login and the password again. If that does not help, tell whoever runs Hallkeep.".to_owned(),
                }
            })?;
            let patience = WHILE_SOMEONE_WAITS;
            Ok(self.mailer.send_through(&opened, mail, patience).await?)
        })
    }
}

impl Mailer {
    pub fn new(own: Option<Opened>, outgoing: &Outgoing, name: String) -> Self {
        Self {
            own,
            anywhere: outgoing.to_anywhere(),
            outgoing: outgoing.clone(),
            name,
            at_once: Arc::new(AtOnce::new(LETTERS_AT_ONCE)),
            #[cfg(test)]
            trusted: None,
        }
    }

    pub fn with_letters_at_once(self, letters: usize) -> Self {
        Self {
            at_once: Arc::new(AtOnce::new(letters)),
            ..self
        }
    }

    pub fn at_once(&self) -> &AtOnce {
        &self.at_once
    }

    /// Whether the installation has a mail server. Without one, whatever would be sent is shown to
    /// whoever may pass it on, or is not offered.
    pub fn has_server(&self) -> bool {
        self.own.is_some()
    }

    /// Sends a letter through the installation's own mail server.
    pub async fn send(&self, mail: &Mail) -> Result<(), NotSent> {
        self.send_by_clock(mail, None).await
    }

    /// The same for one that goes by the clock, in a trial or not ([`at_once`]). Then its connection is kept until
    /// the trial is over. It says before that what came of the letter.
    pub async fn send_by_clock(&self, mail: &Mail, trial: Trial) -> Result<(), NotSent> {
        let own = self.own.as_ref().ok_or(NotSent::NoServer)?;
        let ours = Some((&self.at_once, trial));
        self.through(&self.anywhere, own, mail, PATIENT, ours).await
    }

    /// Writes a letter to an address that nobody has, and throws it away. The mail server hears nothing of it but
    /// in a trial: somebody could have it turn Hallkeep away by asking for thousands that are not there.
    pub async fn write_for_nobody(&self, mail: &Mail, trial: Trial) -> Result<(), NotSent> {
        let own = self.own.as_ref().ok_or(NotSent::NoServer)?;
        let message = letter::write(&own.server, mail).ok_or(NotSent::NoAddress)?;
        let Some(tried) = trial else {
            return Ok(());
        };
        sleep_until(tried.from).await;
        let ours = Some((&self.at_once, trial));
        let begun = self.begin(&self.anywhere, own, &message, ours);
        let begun = timeout(PATIENT.ready, begun).await;
        let (connection, held) = begun.map_err(|_| NotSent::TooSlow)??;
        leave(connection, held, trial).await;
        Ok(())
    }

    /// A connection on which the server took from whom the letter is, and whether it did is noted when it is the
    /// installation's own.
    async fn begin(
        &self,
        outgoing: &Outgoing,
        opened: &Opened,
        message: &lettre::Message,
        ours: Option<(&Arc<AtOnce>, Trial)>,
    ) -> Result<(AsyncSmtpConnection, Option<Held>), NotSent> {
        let until = ours.and_then(|(_, trial)| trial).map(|tried| tried.until);
        if let (Some((at_once, _)), Some(until)) = (ours, until) {
            at_once.tries(until);
        }
        let begun = async {
            let mut connection = self.connect(outgoing, opened).await?;
            let taken = say_from_whom(&mut connection, message).await;
            if taken.is_err() {
                // What it said is known, whatever it still says.
                let _ = timeout(GOODBYE, connection.abort()).await;
            }
            taken.map(|()| connection)
        };
        match (begun.await, ours) {
            (Ok(connection), ours) => {
                let held = ours.map(|(at_once, _)| at_once.took(until, Instant::now()));
                Ok((connection, held))
            }
            (Err(why), ours) => {
                if let Some((at_once, _)) = ours {
                    at_once.refused(until, why.may_be_too_many(), Instant::now());
                }
                Err(why)
            }
        }
    }

    /// The same through the one that an organization named.
    pub async fn send_through(
        &self,
        opened: &Opened,
        mail: &Mail,
        patience: Patience,
    ) -> Result<(), NotSent> {
        self.through(&self.outgoing, opened, mail, patience, None)
            .await
    }

    async fn through(
        &self,
        outgoing: &Outgoing,
        opened: &Opened,
        mail: &Mail,
        patience: Patience,
        ours: Option<(&Arc<AtOnce>, Trial)>,
    ) -> Result<(), NotSent> {
        let is_over = |until| until <= OffsetDateTime::now_utc();
        if mail.good_until.is_some_and(is_over) {
            // Whoever gets it could do nothing with it.
            tracing::info!("A letter was not sent, because what is in it has expired.");
            return Ok(());
        }
        let message = letter::write(&opened.server, mail).ok_or(NotSent::NoAddress)?;
        let trial = ours.and_then(|(_, trial)| trial);
        // A server that has enough can also say so only here.
        let said_later = |why: NotSent| {
            if let Some((at_once, _)) = ours {
                at_once.refused(None, why.may_be_too_many(), Instant::now());
            }
        };
        if let Some(tried) = trial {
            sleep_until(tried.from).await;
        }
        let ready = async {
            let begun = self.begin(outgoing, opened, &message, ours).await?;
            let (mut connection, held) = begun;
            match say_for_whom(&mut connection, &message).await {
                Ok(()) => Ok((connection, held)),
                Err(why) => {
                    said_later(why);
                    leave(connection, held, trial).await;
                    Err(why)
                }
            }
        };
        let ready = timeout(patience.ready, ready).await;
        let (mut connection, held) = ready.map_err(|_| NotSent::TooSlow)??;
        let taken = timeout(patience.taken, hand_over(&mut connection, &message)).await;
        taken
            .unwrap_or(Err(NotSent::NotConfirmed))
            .inspect_err(|why| said_later(*why))?;
        leave(connection, held, trial).await;
        Ok(())
    }

    /// A connection that is kept from others as it was asked for, and logged in.
    async fn connect(
        &self,
        outgoing: &Outgoing,
        opened: &Opened,
    ) -> Result<AsyncSmtpConnection, NotSent> {
        let server = &opened.server;
        let host = Host::parse(&server.host).map_err(|_| NotSent::Host)?;
        let stream = outgoing.connect(&host, server.port).await;
        let stream = stream.map_err(not_reached)?;
        let mut connection = match server.security {
            MailSecurity::None => self.hello(Open::new(stream)).await?,
            MailSecurity::Tls => {
                let stream = self.secure(outgoing, &host, stream).await?;
                self.hello(Secured { first: b"", stream }).await?
            }
            MailSecurity::Starttls => {
                let open = Open::new(stream);
                let mut connection = self.hello(open.clone()).await?;
                if !connection.can_starttls() {
                    connection.abort().await;
                    return Err(NotSent::NoStarttls);
                }
                let begins = connection.command(commands::Starttls).await;
                begins.map_err(|error| match error.status() {
                    Some(_) => NotSent::NoStarttls,
                    None => not_secured(&error),
                })?;
                // The mail library would secure it with sessions that it remembers. And nothing that was said
                // in the clear counts any more: it goes with this, also what came after the last answer.
                drop(connection);
                let stream = open.take().ok_or(NotSent::HungUp)?;
                let stream = self.secure(outgoing, &host, stream).await?;
                let first = b"220 \r\n";
                self.hello(Secured { first, stream }).await?
            }
        };
        if let Some(login) = &server.login {
            // Never without it in silence: letters that go without a login are counted.
            let Some(password) = &opened.password else {
                connection.abort().await;
                return Err(NotSent::NoPassword);
            };
            let credentials = Credentials::new(login.clone(), password.as_str().to_owned());
            const WAYS: [Mechanism; 2] = [Mechanism::Plain, Mechanism::Login];
            if connection.server_info().get_auth_mechanism(&WAYS).is_none() {
                connection.abort().await;
                return Err(NotSent::NoLogin);
            }
            let taken = connection.auth(&WAYS, &credentials).await;
            taken.map_err(|error| at(&error, NotSent::Login))?;
        }
        Ok(connection)
    }

    async fn hello(
        &self,
        stream: impl AsyncTokioStream + 'static,
    ) -> Result<AsyncSmtpConnection, NotSent> {
        let me = ClientId::Domain(self.name.clone());
        let connection = AsyncSmtpConnection::connect_with_transport(Box::new(stream), &me).await;
        connection.map_err(|error| at(&error, NotSent::TurnedAway))
    }

    async fn secure(
        &self,
        outgoing: &Outgoing,
        host: &Host,
        stream: Counted,
    ) -> Result<TlsStream<Counted>, NotSent> {
        let tls = outgoing.tls_for_letters();
        #[cfg(test)]
        let tls = self.trusted.as_ref().unwrap_or(tls);
        let name = tls_name(host).ok_or(NotSent::Host)?;
        let secured = tls.connect(name, stream).await;
        secured.map_err(|error| not_secured(&error))
    }
}

/// Says goodbye, in a trial only when that is over. Nobody waits for it then, also not whoever writes down what
/// came of the letter when the program stops.
async fn leave(mut connection: AsyncSmtpConnection, held: Option<Held>, trial: Trial) {
    let goodbye = async move {
        if let (Some(tried), Some(_)) = (trial, &held) {
            sleep_until(tried.until).await;
        }
        let _ = timeout(GOODBYE, connection.abort()).await;
        drop(held);
    };
    if trial.is_some() {
        tokio::spawn(goodbye);
    } else {
        goodbye.await;
    }
}

/// Says from whom a letter is. Some servers count connections only here.
async fn say_from_whom(
    connection: &mut AsyncSmtpConnection,
    message: &lettre::Message,
) -> Result<(), NotSent> {
    let envelope = message.envelope();
    let sender = commands::Mail::new(envelope.from().cloned(), Vec::new());
    let taken = connection.command(sender).await;
    taken.map_err(|error| at(&error, NotSent::Sender))?;
    Ok(())
}

/// And for whom, until the server is ready for it.
async fn say_for_whom(
    connection: &mut AsyncSmtpConnection,
    message: &lettre::Message,
) -> Result<(), NotSent> {
    for to in message.envelope().to() {
        let taken = connection.command(commands::Rcpt::new(to.clone(), Vec::new()));
        taken.await.map_err(|error| match error.status() {
            Some(answer) => at_recipient(answer.into(), &words_of(&error)),
            None => at(&error, NotSent::Recipient),
        })?;
    }
    // An answer of another kind than the one that belongs here is to something else.
    let ready = connection.command(commands::Data).await;
    let ready = ready.map_err(|error| at(&error, NotSent::Letter))?;
    if ready.code().severity != Severity::PositiveIntermediate {
        return Err(NotSent::NotUnderstood);
    }
    Ok(())
}

/// Gives a letter to a server that is ready for it. From the first line on nobody but the server can know
/// whether it has the letter, so only a clear answer is taken for a yes or a no.
async fn hand_over(
    connection: &mut AsyncSmtpConnection,
    message: &lettre::Message,
) -> Result<(), NotSent> {
    let taken = connection.message(&message.formatted()).await;
    match taken {
        Ok(answer) if answer.code().severity == Severity::PositiveCompletion => Ok(()),
        Ok(_) => Err(NotSent::NotConfirmed),
        Err(error) if error.status().is_some() => Err(at(&error, NotSent::Letter)),
        Err(_) => Err(NotSent::NotConfirmed),
    }
}

/// What a server said with the number of its answer.
fn words_of(error: &SmtpError) -> String {
    let said = error.source().map(ToString::to_string);
    said.unwrap_or_default().to_lowercase()
}

/// Whether a server says that it has enough connections. Most do so with 421, and Exchange Online with 432.
fn is_too_many(answer: u16, said: &str) -> bool {
    const WORDS: [&str; 5] = [
        "too many connections",
        "too many concurrent",
        "concurrent connection",
        "connection limit",
        "thread limit exceeded",
    ];
    (400..500).contains(&answer) && WORDS.iter().any(|words| said.contains(words))
}

/// Whom a refusal of a recipient seems to be about. Many servers say only here that they do not let Hallkeep
/// send, or not as this sender. They tell it by a second number (RFC 3463) or in words, and some by neither:
/// then it is about the recipient. Some say the same of one address that they refuse, so no other letter
/// waits because of it ([`NotSent::is_in_doubt`]).
fn at_recipient(answer: u16, said: &str) -> NotSent {
    if is_too_many(answer, said) {
        return NotSent::TooMany(answer);
    }
    // An address in it can hold any word.
    let words: Vec<_> = said
        .split_whitespace()
        .filter(|word| !word.contains('@'))
        .collect();
    let second = words.first().copied().unwrap_or_default();
    let words = words.join(" ");
    let has = |some: &[&str]| some.iter().any(|one| words.contains(one));
    let is_of = |some: &[&str]| some.iter().any(|one| second.starts_with(one));
    if has(&["sender address rejected"]) || matches!(second, "5.1.7" | "5.1.8") {
        NotSent::Sender(answer)
    } else if answer >= 500
        && (has(&["user unknown", "no such user"])
            || matches!(second, "5.1.1" | "5.1.2" | "5.1.3" | "5.1.6" | "5.1.10"))
    {
        NotSent::NoRecipient(answer)
    } else if has(&["recipient address rejected", "user unknown"]) || is_of(&["5.1.", "5.2."]) {
        NotSent::Recipient(answer)
    } else if has(&["relay", "authentication required"])
        || is_of(&["5.7."])
        || matches!(answer, 530 | 535 | 554)
    {
        NotSent::Relay(answer)
    } else {
        NotSent::Recipient(answer)
    }
}

/// What went wrong at a step, whose name takes the number that the server answered.
fn at(error: &SmtpError, step: fn(u16) -> NotSent) -> NotSent {
    if let Some(answer) = error.status().map(u16::from) {
        let is_too_many = is_too_many(answer, &words_of(error));
        return if is_too_many {
            NotSent::TooMany(answer)
        } else {
            step(answer)
        };
    }
    if error.is_response() && words_of(error) == "incomplete response" {
        return NotSent::HungUp;
    }
    if error.is_response() || error.is_client() {
        return NotSent::NotUnderstood;
    }
    match not_reached(why(error)) {
        // It was, since there is a connection.
        NotSent::NotReached => NotSent::HungUp,
        other => other,
    }
}

fn not_reached(why: NotTaken) -> NotSent {
    match why {
        NotTaken::NotPublic => NotSent::NotPublic,
        NotTaken::TooSlow => NotSent::TooSlow,
        NotTaken::TooMuch => NotSent::NotUnderstood,
        NotTaken::Address => NotSent::Host,
        NotTaken::NotReached | NotTaken::Redirect(_) | NotTaken::Refused(_) => NotSent::NotReached,
    }
}

/// Why there is no TLS on a connection that was there.
fn not_secured(error: &(dyn Error + 'static)) -> NotSent {
    let mut next = Some(error);
    while let Some(error) = next {
        let held = error.downcast_ref::<io::Error>();
        let held = held.and_then(io::Error::get_ref);
        let held = held.and_then(|held| held.downcast_ref::<rustls::Error>());
        if let Some(rustls::Error::InvalidCertificate(_)) =
            held.or_else(|| error.downcast_ref::<rustls::Error>())
        {
            return NotSent::Certificate;
        }
        next = error.source();
    }
    match not_reached(why(error)) {
        NotSent::NotReached => NotSent::NoTls,
        other => other,
    }
}

/// A connection as the mail library takes one. It can be taken back, to go on with it under TLS.
#[derive(Clone, Debug)]
struct Open(Arc<Mutex<Option<Counted>>>);

impl Open {
    fn new(stream: Counted) -> Self {
        Self(Arc::new(Mutex::new(Some(stream))))
    }

    fn take(&self) -> Option<Counted> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    fn with<T>(&self, what: impl FnOnce(Pin<&mut Counted>) -> T) -> io::Result<T> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let stream = held.as_mut().ok_or(io::ErrorKind::NotConnected)?;
        Ok(what(Pin::new(stream)))
    }
}

#[derive(Debug)]
struct Secured {
    /// Read before all else. The mail library waits for the server's first word, and after STARTTLS a
    /// server says none.
    first: &'static [u8],
    stream: TlsStream<Counted>,
}

impl AsyncTokioStream for Open {
    fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.with(|stream| stream.peer())?
    }
}

impl AsyncTokioStream for Secured {
    fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.stream.get_ref().0.peer()
    }
}

impl AsyncRead for Open {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.with(|stream| stream.poll_read(context, into))?
    }
}

impl AsyncRead for Secured {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.first.is_empty() {
            return Pin::new(&mut self.stream).poll_read(context, into);
        }
        let (now, later) = self.first.split_at(self.first.len().min(into.remaining()));
        into.put_slice(now);
        self.first = later;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Open {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        from: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.with(|stream| stream.poll_write(context, from))?
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.with(|stream| stream.poll_flush(context))?
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.with(|stream| stream.poll_shutdown(context))?
    }
}

impl AsyncWrite for Secured {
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

#[cfg(test)]
mod tests {
    use hallkeep_core::Mail;
    use time::Duration as Span;

    use super::test_server::{Answers, HANGS_UP, HANGS_UP_IN_THE_LETTER, Security, TestServer};
    use super::*;
    use crate::outgoing::{OutgoingSettings, remembering_nothing};
    use tokio_rustls::TlsConnector;

    fn mail() -> Mail {
        Mail {
            to: "robin@example.com".to_owned(),
            subject: "Join Northwind Dental".to_owned(),
            text: "Sam invites you.".to_owned(),
            code: None,
            link: Some((
                "Join".to_owned(),
                "https://login.example.com/invitation/hk_invite_abc".to_owned(),
            )),
            good_until: None,
        }
    }

    fn opened(server: &TestServer, security: MailSecurity) -> Opened {
        Opened {
            server: MailServer {
                host: "localhost".to_owned(),
                port: server.port,
                security,
                login: None,
                sender: "login@example.com".to_owned(),
                sender_name: "Hallkeep".to_owned(),
            },
            password: None,
        }
    }

    fn with_login(opened: Opened) -> Opened {
        Opened {
            server: MailServer {
                login: Some("hallkeep".to_owned()),
                ..opened.server
            },
            password: Some(Zeroizing::new("correct horse".to_owned())),
        }
    }

    fn trusting(certificate: &rustls::pki_types::CertificateDer<'static>) -> TlsConnector {
        remembering_nothing(test_server::trusting(certificate).config().as_ref().clone())
    }

    fn mailer(own: Option<Opened>, trusted: Option<&TestServer>) -> Mailer {
        let outgoing = OutgoingSettings::of("").read(&mut Faults::default());
        let mut mailer = Mailer::new(own, &outgoing.unwrap(), "login.example.com".to_owned());
        let certificate = trusted.and_then(|server| server.certificate.as_ref());
        mailer.trusted = certificate.map(trusting);
        mailer
    }

    #[tokio::test]
    async fn a_letter_goes_out_in_each_way_and_the_password_only_under_tls() {
        for (security, how) in [
            (MailSecurity::Tls, Security::Tls),
            (MailSecurity::Starttls, Security::Starttls),
            (MailSecurity::None, Security::None),
        ] {
            let server = TestServer::start(how, Answers::default()).await;
            let mut own = opened(&server, security);
            if security != MailSecurity::None {
                own = with_login(own);
            }
            let has_login = own.password.is_some();
            let mailer = mailer(Some(own), Some(&server));
            assert_eq!(mailer.send(&mail()).await, Ok(()), "{how:?}");
            let letters = server.letters();
            let [letter] = letters.as_slice() else {
                panic!("{} letters", letters.len());
            };
            assert_eq!(letter.to, "robin@example.com");
            assert_eq!(letter.from, "login@example.com");
            assert_eq!(letter.under_tls, security != MailSecurity::None);
            assert_eq!(letter.logged_in, has_login);
            assert_eq!(letter.hello, "login.example.com");
        }
    }

    /// Refusal R13: whoever has a letter sent to themselves would see by a quicker one that another went out
    /// just before, and so that its address is known.
    #[tokio::test]
    async fn no_letter_makes_the_next_one_quicker() {
        for (security, how) in [
            (MailSecurity::Tls, Security::Tls),
            (MailSecurity::Starttls, Security::Starttls),
        ] {
            let server = TestServer::start(how, Answers::default()).await;
            let mailer = mailer(Some(opened(&server, security)), Some(&server));
            for _ in 0..3 {
                assert_eq!(mailer.send(&mail()).await, Ok(()), "{how:?}");
            }
            assert_eq!((server.connections(), server.resumed()), (3, 0), "{how:?}");
        }
    }

    /// Refusal R13: it holds a place for as long as a letter to somebody does, and only while it is tried how many
    /// there are.
    #[tokio::test]
    async fn a_letter_for_nobody_makes_a_connection_in_a_trial_only() {
        let answers = Answers {
            at_once: 1,
            ..Answers::default()
        };
        let server = TestServer::start(Security::None, answers).await;
        let mailer = mailer(Some(opened(&server, MailSecurity::None)), None);
        assert_eq!(mailer.write_for_nobody(&mail(), None).await, Ok(()));
        assert_eq!(server.connections(), 0);
        let until = Instant::now() + Duration::from_secs(2);
        let from = until - Duration::from_millis(1500);
        let trial = Some(Tried { from, until });
        assert_eq!(mailer.write_for_nobody(&mail(), trial).await, Ok(()));
        for _ in 0..2 {
            // Whichever of the two comes second.
            let away = Err(NotSent::TooMany(421));
            assert_eq!(mailer.write_for_nobody(&mail(), trial).await, away);
            assert_eq!(mailer.send_by_clock(&mail(), trial).await, away);
        }
        assert!(Instant::now() >= from, "it did not wait for its moment");
        assert_eq!((server.connections(), server.turned_away()), (5, 4));
        // It is over by itself, and one to somebody keeps its place too.
        let patience = Instant::now() + Duration::from_secs(30);
        while mailer.send_by_clock(&mail(), None).await.is_err() {
            assert!(Instant::now() < patience, "it was never let go");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(Instant::now() >= until, "it was let go too soon");
        let from = Instant::now();
        let until = from + Duration::from_secs(20);
        let trial = Some(Tried { from, until });
        assert_eq!(mailer.send_by_clock(&mail(), trial).await, Ok(()));
        let away = Err(NotSent::TooMany(421));
        assert_eq!(mailer.write_for_nobody(&mail(), trial).await, away);
        assert_eq!(server.letters().len(), 2);
    }

    /// Refusal R13: nobody can have many connections or logins made by asking for addresses that are not there.
    #[tokio::test]
    async fn a_server_that_takes_none_hears_little_of_letters_for_nobody() {
        for (security, answers) in [
            (
                Security::Tls,
                Answers {
                    login: "535 5.7.8 no",
                    ..Answers::default()
                },
            ),
            (
                Security::Tls,
                Answers {
                    sender: "550 5.7.1 not as this one",
                    ..Answers::default()
                },
            ),
        ] {
            let server = TestServer::start(security, answers).await;
            let own = with_login(opened(&server, MailSecurity::Tls));
            let mailer = mailer(Some(own), Some(&server));
            for _ in 0..200 {
                let now = Instant::now();
                mailer.at_once().look(now, 1);
                let trial = mailer.at_once().is_trial(1, now).then_some(Tried {
                    from: now,
                    until: now,
                });
                let _ = mailer.write_for_nobody(&mail(), trial).await;
            }
            assert!(
                server.logins() < 20,
                "{} logins, {answers:?}",
                server.logins()
            );
        }
    }

    /// At each step, with the number of most servers and with that of Exchange Online.
    #[tokio::test]
    async fn a_server_that_has_enough_connections_is_understood() {
        const ENOUGH: &str = "432 4.3.2 Concurrent connections limit exceeded.";
        let usual = Answers::default();
        for answers in [
            Answers {
                greeting: ENOUGH,
                ..usual
            },
            Answers {
                sender: ENOUGH,
                ..usual
            },
            Answers {
                recipient: ENOUGH,
                ..usual
            },
            Answers {
                data: ENOUGH,
                ..usual
            },
            Answers {
                letter: ENOUGH,
                ..usual
            },
        ] {
            let server = TestServer::start(Security::None, answers).await;
            let mailer = mailer(Some(opened(&server, MailSecurity::None)), None);
            let sent = mailer.send(&mail()).await;
            assert_eq!(sent, Err(NotSent::TooMany(432)), "{answers:?}");
        }
        for (why, may_be) in [
            (NotSent::TurnedAway(421), true),
            (NotSent::Sender(421), true),
            (NotSent::TurnedAway(554), false),
            (NotSent::Login(432), false),
            (NotSent::HungUp, false),
        ] {
            assert_eq!(why.may_be_too_many(), may_be, "{why}");
        }
    }

    /// Whoever is on the way can add to what is said in the clear, and none of it counts under TLS.
    #[tokio::test]
    async fn what_was_said_before_tls_does_not_count() {
        let answers = Answers {
            starttls: "220 go on\r\n220 mail.example.com\r\n250 mail.example.com",
            ..Answers::default()
        };
        let server = TestServer::start(Security::Starttls, answers).await;
        let own = with_login(opened(&server, MailSecurity::Starttls));
        let sent = mailer(Some(own), Some(&server)).send(&mail()).await;
        assert_eq!(sent, Ok(()));
        assert!(
            server
                .letters()
                .iter()
                .all(|one| one.under_tls && one.logged_in)
        );
        // It thinks better of it.
        server.answer(Answers {
            starttls: "454 not now",
            ..Answers::default()
        });
        let own = with_login(opened(&server, MailSecurity::Starttls));
        let sent = mailer(Some(own), Some(&server)).send(&mail()).await;
        assert_eq!(sent, Err(NotSent::NoStarttls));
        assert_eq!((server.letters().len(), server.logins()), (1, 1));
    }

    /// Nothing of a letter is given to whoever is not known to be the mail server.
    #[tokio::test]
    async fn a_letter_goes_nowhere_without_the_tls_that_was_asked_for() {
        // Nobody trusts its certificate.
        for (security, how) in [
            (MailSecurity::Tls, Security::Tls),
            (MailSecurity::Starttls, Security::Starttls),
        ] {
            let server = TestServer::start(how, Answers::default()).await;
            let own = with_login(opened(&server, security));
            let sent = mailer(Some(own), None).send(&mail()).await;
            assert_eq!(sent, Err(NotSent::Certificate));
            assert_eq!((server.letters(), server.logins()), (Vec::new(), 0));
        }
        // It offers none, as one does when somebody on the way takes the offer out.
        let server = TestServer::start(Security::None, Answers::default()).await;
        let own = with_login(opened(&server, MailSecurity::Starttls));
        let sent = mailer(Some(own), None).send(&mail()).await;
        assert_eq!(sent, Err(NotSent::NoStarttls));
        let own = with_login(opened(&server, MailSecurity::Tls));
        let sent = mailer(Some(own), None).send(&mail()).await;
        assert_eq!(sent, Err(NotSent::NoTls));
        assert_eq!((server.letters(), server.logins()), (Vec::new(), 0));
    }

    /// Letters without a login are counted, so none goes without the one that it was to have.
    #[tokio::test]
    async fn a_login_that_cannot_be_used_is_never_left_out_in_silence() {
        let server = TestServer::start(Security::None, Answers::default()).await;
        // The server asks for none.
        let own = with_login(opened(&server, MailSecurity::None));
        let sent = mailer(Some(own), None).send(&mail()).await;
        assert_eq!(sent, Err(NotSent::NoLogin));
        let server = TestServer::start(Security::Tls, Answers::default()).await;
        let mut own = with_login(opened(&server, MailSecurity::Tls));
        own.password = None;
        let sent = mailer(Some(own), Some(&server)).send(&mail()).await;
        assert_eq!(sent, Err(NotSent::NoPassword));
        assert_eq!((server.letters(), server.logins()), (Vec::new(), 0));
    }

    /// What is about one letter, and what is about all that go there.
    #[tokio::test]
    async fn each_answer_is_said_as_what_it_is() {
        let usual = Answers::default;
        for (answers, expected, is_refusal) in [
            (
                Answers {
                    greeting: "554 no",
                    ..usual()
                },
                NotSent::TurnedAway(554),
                false,
            ),
            (
                Answers {
                    login: "535 no",
                    ..usual()
                },
                NotSent::Login(535),
                false,
            ),
            (
                Answers {
                    sender: "553 no",
                    ..usual()
                },
                NotSent::Sender(553),
                false,
            ),
            (
                Answers {
                    recipient: "550 no",
                    ..usual()
                },
                NotSent::Recipient(550),
                true,
            ),
            (
                Answers {
                    recipient: "554 5.7.1 <robin@example.com>: Relay access denied",
                    ..usual()
                },
                NotSent::Relay(554),
                false,
            ),
            (
                Answers {
                    recipient: "450 later",
                    ..usual()
                },
                NotSent::Recipient(450),
                false,
            ),
            (
                Answers {
                    data: "554 no",
                    ..usual()
                },
                NotSent::Letter(554),
                true,
            ),
            (
                Answers {
                    letter: "552 no",
                    ..usual()
                },
                NotSent::Letter(552),
                true,
            ),
            (
                Answers {
                    letter: "451 later",
                    ..usual()
                },
                NotSent::Letter(451),
                false,
            ),
            (
                Answers {
                    greeting: "HTTP/1.1 400 Bad Request",
                    ..usual()
                },
                NotSent::NotUnderstood,
                false,
            ),
            // The answer to something else, which is not to be taken for a yes.
            (
                Answers {
                    data: "250 ok",
                    ..usual()
                },
                NotSent::NotUnderstood,
                false,
            ),
        ] {
            let server = TestServer::start(Security::Tls, answers).await;
            let own = with_login(opened(&server, MailSecurity::Tls));
            let sent = mailer(Some(own), Some(&server)).send(&mail()).await;
            assert_eq!(sent, Err(expected));
            assert_eq!(expected.is_refusal(), is_refusal, "{expected}");
            assert!(server.letters().is_empty());
        }
        let server = TestServer::start(Security::None, Answers::default()).await;
        let nobody = Mail {
            to: "robin".to_owned(),
            ..mail()
        };
        let own = opened(&server, MailSecurity::None);
        let sent = mailer(Some(own), None).send(&nobody).await;
        assert_eq!(sent, Err(NotSent::NoAddress));
        assert!(NotSent::NoAddress.is_refusal());
        assert_eq!(
            mailer(None, None).send(&mail()).await,
            Err(NotSent::NoServer)
        );
    }

    /// Refusal R7: an admin names a mail server, and the operator names theirs.
    #[tokio::test]
    async fn an_organization_reaches_nothing_inside_by_its_mail_server() {
        let server = TestServer::start(Security::None, Answers::default()).await;
        let mailer = mailer(None, None);
        for host in ["localhost", "127.0.0.1", "[::ffff:127.0.0.1]", "2130706433"] {
            let mut theirs = opened(&server, MailSecurity::None);
            theirs.server.host = host.to_owned();
            let sent = mailer.send_through(&theirs, &mail(), PATIENT).await;
            assert_eq!(sent, Err(NotSent::NotPublic), "{host}");
        }
        assert_eq!(server.connections(), 0);
    }

    #[tokio::test]
    async fn what_has_expired_is_not_sent() {
        let server = TestServer::start(Security::None, Answers::default()).await;
        let mailer = mailer(Some(opened(&server, MailSecurity::None)), None);
        let until = |from_now| Mail {
            good_until: Some(OffsetDateTime::now_utc() + from_now),
            ..mail()
        };
        assert_eq!(mailer.send(&until(Span::seconds(-1))).await, Ok(()));
        assert_eq!(server.connections(), 0);
        assert_eq!(mailer.send(&until(Span::minutes(1))).await, Ok(()));
        assert_eq!(server.letters().len(), 1);
    }

    #[test]
    fn what_went_wrong_is_told_with_what_to_do_about_it() {
        let told = |why: NotSent| Undelivered::from(why);
        let login = told(NotSent::Login(535));
        assert_eq!(login.code, "mail_login_refused");
        assert_eq!(
            login.detail,
            "The mail server did not take the login (535)."
        );
        assert!(login.fix.starts_with("Check the name and the password."));
        for why in [
            NotSent::Host,
            NotSent::NotPublic,
            NotSent::NotReached,
            NotSent::TooSlow,
            NotSent::Certificate,
            NotSent::NoTls,
            NotSent::NoStarttls,
            NotSent::NotUnderstood,
            NotSent::TurnedAway(554),
            NotSent::NoLogin,
            NotSent::NoPassword,
            NotSent::Sender(550),
            NotSent::HungUp,
            NotSent::Relay(554),
            NotSent::Recipient(550),
            NotSent::NoRecipient(550),
            NotSent::Letter(552),
            NotSent::NotConfirmed,
            NotSent::NoAddress,
        ] {
            let told = told(why);
            assert!(
                told.detail.ends_with('.') && told.fix.ends_with('.'),
                "{told:?}"
            );
            assert!(told.fix.starts_with(char::is_uppercase), "{told:?}");
        }
    }

    /// The API reaches an organization's mail server with the password that was sealed for it, and only
    /// that one's.
    #[tokio::test]
    async fn a_test_letter_goes_out_with_the_password_that_was_kept() {
        let server = TestServer::start(Security::Tls, Answers::default()).await;
        let ring = Arc::new(KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap());
        let outgoing = OutgoingSettings::of("127.0.0.0/8, ::1").read(&mut Faults::default());
        let name = "login.example.com".to_owned();
        let mut mailer = Mailer::new(None, &outgoing.unwrap(), name);
        mailer.trusted = server.certificate.as_ref().map(trusting);
        let post = Post {
            mailer,
            ring: ring.clone(),
        };
        let organization = OrganizationId::new();
        let place = hallkeep_keys::mail_password_place(organization);
        let sealed = ring.seal(&place, b"correct horse").unwrap();
        let own = OwnMailServer {
            server: with_login(opened(&server, MailSecurity::Tls)).server,
            password: Some(hallkeep_core::SealedPassword(sealed.as_bytes().to_vec())),
        };
        let mail = mail();
        let sent = post.send_through(organization, own.clone(), &mail).await;
        assert_eq!(sent, Ok(()));
        assert!(server.letters().iter().all(|letter| letter.logged_in));
        let other = post.send_through(OrganizationId::new(), own, &mail).await;
        assert!(other.unwrap_err().fix.contains("Give the login"));
        assert_eq!(server.letters().len(), 1);
    }

    /// One that keeps the line open, and one that never stops talking.
    #[tokio::test]
    async fn a_mail_server_that_goes_on_forever_is_left() {
        let answers = Answers {
            greeting: "",
            ..Answers::default()
        };
        let silent = TestServer::start(Security::None, answers).await;
        let own = opened(&silent, MailSecurity::None);
        let allowed = OutgoingSettings::of("127.0.0.0/8, ::1").read(&mut Faults::default());
        let mailer = Mailer::new(None, &allowed.unwrap(), "login.example.com".to_owned());
        let patience = Patience {
            ready: Duration::from_millis(300),
            ..PATIENT
        };
        let sent = mailer.send_through(&own, &mail(), patience).await;
        assert_eq!(sent, Err(NotSent::TooSlow));

        let line = format!("220-{}\r\n", "a".repeat(70));
        let answers = Answers {
            greeting: Box::leak(line.repeat(20_000).into_boxed_str()),
            ..Answers::default()
        };
        let endless = TestServer::start(Security::None, answers).await;
        let own = opened(&endless, MailSecurity::None);
        let sent = mailer.send_through(&own, &mail(), PATIENT).await;
        assert_eq!(sent, Err(NotSent::NotUnderstood));
    }

    /// It may have sent the letter on, so that is neither a no nor a silence.
    #[tokio::test]
    async fn a_letter_that_was_given_and_not_confirmed_may_have_gone() {
        for (letter, takes, given) in [
            (HANGS_UP, 0, 1),
            (HANGS_UP_IN_THE_LETTER, 0, 0),
            ("250 taken", 3000, 1),
            ("354 go on", 0, 1),
            ("what", 0, 1),
        ] {
            let answers = Answers {
                letter,
                takes: Duration::from_millis(takes),
                ..Answers::default()
            };
            let server = TestServer::start(Security::None, answers).await;
            let own = opened(&server, MailSecurity::None);
            let patience = Patience {
                ready: Duration::from_secs(20),
                taken: Duration::from_millis(500),
            };
            let (mailer, mail) = (mailer(None, None), mail());
            let sent = mailer.through(&mailer.anywhere, &own, &mail, patience, None);
            assert_eq!(sent.await, Err(NotSent::NotConfirmed), "{letter} {takes}");
            assert_eq!(server.given(), given, "{letter} {takes}");
        }
        assert!(!NotSent::NotConfirmed.is_refusal());
    }

    /// What it said counts, also when it says nothing more.
    #[tokio::test]
    async fn a_mail_server_that_hangs_up_or_falls_silent_after_a_no_is_understood() {
        for (answers, expected) in [
            (
                Answers {
                    greeting: HANGS_UP,
                    ..Answers::default()
                },
                NotSent::HungUp,
            ),
            (
                Answers {
                    sender: HANGS_UP,
                    ..Answers::default()
                },
                NotSent::HungUp,
            ),
            (
                Answers {
                    data: HANGS_UP,
                    ..Answers::default()
                },
                NotSent::HungUp,
            ),
            (
                Answers {
                    recipient: "550 no",
                    bye: "",
                    ..Answers::default()
                },
                NotSent::Recipient(550),
            ),
        ] {
            let server = TestServer::start(Security::None, answers).await;
            let own = opened(&server, MailSecurity::None);
            let patience = Patience {
                ready: Duration::from_secs(10),
                ..PATIENT
            };
            let (mailer, mail) = (mailer(None, None), mail());
            let sent = mailer.through(&mailer.anywhere, &own, &mail, patience, None);
            assert_eq!(sent.await, Err(expected), "{answers:?}");
        }
    }

    #[test]
    fn a_refusal_at_the_recipient_is_about_whom_it_says() {
        for (answer, said, expected) in [
            // As Postfix, Exim, Sendmail and Exchange say it.
            (
                454,
                "4.7.1 <robin@example.com>: Relay access denied",
                NotSent::Relay(454),
            ),
            (
                554,
                "5.7.1 <robin@example.com>: Relay access denied",
                NotSent::Relay(554),
            ),
            (
                554,
                "5.7.1 <host[10.0.0.5]>: Client host rejected: Access denied",
                NotSent::Relay(554),
            ),
            (550, "relay not permitted", NotSent::Relay(550)),
            (
                550,
                "5.7.1 <robin@example.com>... Relaying denied",
                NotSent::Relay(550),
            ),
            (
                550,
                "5.7.54 SMTP; Unable to relay recipient in non-accepted domain",
                NotSent::Relay(550),
            ),
            (530, "Authentication required", NotSent::Relay(530)),
            (554, "no", NotSent::Relay(554)),
            (
                553,
                "5.7.1 <a@example.com>: Sender address rejected: not owned by user",
                NotSent::Sender(553),
            ),
            (
                550,
                "5.1.8 <a@example.com>: Sender address rejected: Domain not found",
                NotSent::Sender(550),
            ),
            (550, "5.1.8 bad sender", NotSent::Sender(550)),
            (
                550,
                "5.1.1 <robin@relay.example.com>: Recipient address rejected: User unknown",
                NotSent::NoRecipient(550),
            ),
            (550, "5.1.10 null mx", NotSent::NoRecipient(550)),
            (550, "No such user here", NotSent::NoRecipient(550)),
            (550, "<user@example.com> 5.1.1", NotSent::NoRecipient(550)),
            (450, "4.1.1 user unknown", NotSent::Recipient(450)),
            (550, "5.1.0 rejected", NotSent::Recipient(550)),
            (
                554,
                "5.7.1 <robin@example.com>: Recipient address rejected: Access denied",
                NotSent::Recipient(554),
            ),
            (
                450,
                "4.2.0 <robin@example.com>: Recipient address rejected: Greylisted",
                NotSent::Recipient(450),
            ),
            (552, "5.2.2 mailbox full", NotSent::Recipient(552)),
            (
                550,
                "<robin@relay.example.com> is not here",
                NotSent::Recipient(550),
            ),
            (550, "", NotSent::Recipient(550)),
        ] {
            assert_eq!(
                at_recipient(answer, &said.to_lowercase()),
                expected,
                "{said}"
            );
        }
        // And which of them hold up no other letter, and are asked again soon.
        for (why, is_in_doubt) in [
            (NotSent::Relay(554), true),
            (NotSent::Sender(550), true),
            (NotSent::Recipient(450), true),
            (NotSent::Letter(451), true),
            (NotSent::Recipient(421), false),
            (NotSent::Letter(552), false),
            (NotSent::Recipient(550), false),
            (NotSent::Login(535), false),
            (NotSent::TurnedAway(554), false),
            (NotSent::NotConfirmed, false),
        ] {
            assert_eq!(why.is_in_doubt(), is_in_doubt, "{why}");
            assert!(!why.is_final(), "{why}");
        }
        for why in [NotSent::NoRecipient(550), NotSent::NoAddress] {
            assert!(why.is_final() && why.is_refusal() && !why.is_in_doubt());
        }
    }

    fn settings(given: &[(&str, &str)]) -> MailSettings {
        let given = |name: &str| {
            let found = given.iter().find(|(one, _)| *one == name);
            found.map(|(_, value)| (*value).to_owned())
        };
        MailSettings {
            mail_host: given("host"),
            mail_host_file: None,
            mail_port: given("port"),
            mail_port_file: None,
            mail_security: given("security"),
            mail_security_file: None,
            mail_login: given("login"),
            mail_login_file: None,
            mail_password: given("password"),
            mail_password_file: None,
            mail_sender: given("sender"),
            mail_sender_file: None,
            mail_sender_name: given("sender_name"),
            mail_sender_name_file: None,
            mail_letters_a_day: given("letters"),
            mail_letters_a_day_file: None,
            letters_at_once: given("at_once"),
            letters_at_once_file: None,
        }
    }

    #[test]
    fn whoever_runs_it_says_how_many_letters_an_organization_sends() {
        for (given, expected) in [
            (vec![], Some(200)),
            (vec![("letters", " ")], Some(200)),
            (vec![("letters", "1")], Some(1)),
            (vec![("letters", "100000")], Some(100_000)),
            (vec![("letters", "0")], None),
            (vec![("letters", "100001")], None),
            (vec![("letters", "many")], None),
        ] {
            let mut faults = Faults::default();
            let read = settings(&given).letters_a_day(&mut faults);
            assert_eq!(read, expected, "{given:?}");
            let said = faults.to_string();
            assert_eq!(
                said.contains("[mail_letters_a_day_wrong]"),
                expected.is_none()
            );
        }
    }

    #[test]
    fn whoever_runs_it_says_how_many_letters_are_on_their_way() {
        for (given, expected) in [
            (vec![], Some(50)),
            (vec![("at_once", "2")], Some(2)),
            (vec![("at_once", "1000")], Some(1000)),
            (vec![("at_once", "1")], None),
            (vec![("at_once", "1001")], None),
            (vec![("at_once", "many")], None),
        ] {
            let mut faults = Faults::default();
            let read = settings(&given).letters_at_once(&mut faults);
            assert_eq!(read, expected, "{given:?}");
            let said = faults.to_string().contains("[letters_at_once_wrong]");
            assert_eq!(said, expected.is_none());
        }
    }

    #[test]
    fn a_mail_server_is_read_from_the_settings() {
        let mut faults = Faults::default();
        assert!(settings(&[]).read(&mut faults).unwrap().is_none());
        let (host, sender) = (
            ("host", "smtp.example.com"),
            ("sender", "login@example.com"),
        );
        for (security, port) in [(None, 465), (Some("starttls"), 587), (Some("none"), 25)] {
            let mut given = vec![host, sender];
            given.extend(security.map(|name| ("security", name)));
            let read = settings(&given).read(&mut faults).unwrap().unwrap();
            assert_eq!(read.server.port, port);
            assert_eq!(read.server.security.as_str(), security.unwrap_or("tls"));
            assert_eq!(read.server.sender_name, "Hallkeep");
        }
        let typed = settings(&[host, ("sender", "login@m\u{fc}ller.example")]);
        let read = typed.read(&mut faults).unwrap().unwrap();
        assert_eq!(read.server.sender, "login@xn--mller-kva.example");
        let typed = settings(&[host, ("sender", "log\u{456}n@example.com")]);
        let mut faults = Faults::default();
        assert!(typed.read(&mut faults).is_none());
        let said = faults.to_string();
        assert!(
            said.contains("looks like \"i\"") && said.contains("[mail_sender_wrong]"),
            "{said}"
        );
        for (given, code) in [
            (vec![("port", "25")], "mail_host_missing"),
            (vec![host], "mail_sender_missing"),
            (
                vec![host, ("sender", "Robin <r@example.com>")],
                "mail_sender_wrong",
            ),
            (
                vec![("host", "a.example.com:25"), sender],
                "mail_host_wrong",
            ),
            (vec![host, sender, ("port", "0")], "mail_port_wrong"),
            (
                vec![host, sender, ("security", "ssl")],
                "mail_security_wrong",
            ),
            (vec![host, sender, ("login", "a")], "mail_login_incomplete"),
            (
                vec![
                    host,
                    sender,
                    ("security", "none"),
                    ("login", "a"),
                    ("password", "hunter"),
                ],
                "mail_password_open",
            ),
        ] {
            let mut faults = Faults::default();
            assert!(settings(&given).read(&mut faults).is_none(), "{code}");
            let said = faults.to_string();
            assert!(said.contains(&format!("[{code}]")), "{said}");
            assert!(!said.contains("hunter"));
        }
    }
}
