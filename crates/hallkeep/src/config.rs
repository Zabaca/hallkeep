//! What whoever runs Hallkeep sets, by flag, by variable, or in a file that either of those names.
//! Everything that is missing or wrong is said at once.

use std::fmt::{self, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use hallkeep_keys::{KeyRing, RingError, RingWarning};
use hallkeep_signin::PublicAddress;
use hallkeep_store::{FEWEST_CONNECTIONS, USUAL_CONNECTIONS};
use zeroize::Zeroizing;

use crate::mail::{MailSettings, Mailer};
use crate::outgoing::{Outgoing, OutgoingSettings};
use crate::proxies::{Proxies, ProxySettings};
use crate::sign_ups::{SignUpRules, SignUpSettings};

/// Far more than any Postgres is well with.
const MOST_CONNECTIONS: u32 = 1000;
/// Open connections of browsers, apps and agents.
const FEWEST_OPEN: u32 = 100;
const MOST_OPEN: u32 = 100_000;

#[derive(Args)]
pub struct DatabaseSetting {
    /// Where the database is, such as postgres://name:password@host:5432/database
    #[arg(long, env = "HALLKEEP_DATABASE_URL", hide_env_values = true)]
    database_url: Option<String>,
    /// A file with that in it.
    #[arg(
        long,
        env = "HALLKEEP_DATABASE_URL_FILE",
        hide_env_values = true,
        value_name = "FILE"
    )]
    database_url_file: Option<PathBuf>,
}

#[derive(Args)]
pub struct AddressSetting {
    /// Where people will reach Hallkeep, such as https://login.example.com. It is permanent once
    /// Hallkeep has been set up.
    #[arg(long, env = "HALLKEEP_PUBLIC_ADDRESS")]
    public_address: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_PUBLIC_ADDRESS_FILE", value_name = "FILE")]
    public_address_file: Option<PathBuf>,
}

#[derive(Args)]
pub struct ListenSetting {
    /// The address and port to listen on. A proxy that speaks https goes in front of it.
    /// [default: 127.0.0.1:8080]
    #[arg(long, env = "HALLKEEP_LISTEN")]
    listen: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_LISTEN_FILE", value_name = "FILE")]
    listen_file: Option<PathBuf>,
}

#[derive(Args)]
pub struct KeyRingSetting {
    /// The file that `hallkeep key-ring new` wrote. HALLKEEP_KEY_RING takes its content instead.
    #[arg(long, env = KeyRing::FILE_VARIABLE, hide_env_values = true, value_name = "FILE")]
    key_ring_file: Option<PathBuf>,
}

#[derive(Args)]
pub struct ServeSettings {
    #[command(flatten)]
    pub database: DatabaseSetting,
    /// How many connections to the database this copy opens at most, from 8 to 1000. Two fifths are
    /// kept for people who sign in. All copies together have to stay below what Postgres allows. [default: 20]
    #[arg(long, env = "HALLKEEP_DATABASE_CONNECTIONS", value_name = "NUMBER")]
    database_connections: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_DATABASE_CONNECTIONS_FILE", value_name = "FILE")]
    database_connections_file: Option<PathBuf>,
    /// How many browsers, apps and agents can be connected at once at most. When there are more, those that
    /// keep Hallkeep waiting make room. [default: as many as there is memory for, up to 4000]
    #[arg(long, env = "HALLKEEP_OPEN_CONNECTIONS", value_name = "NUMBER")]
    open_connections: Option<String>,
    /// A file with that in it.
    #[arg(long, env = "HALLKEEP_OPEN_CONNECTIONS_FILE", value_name = "FILE")]
    open_connections_file: Option<PathBuf>,
    #[command(flatten)]
    key_ring: KeyRingSetting,
    #[command(flatten)]
    pub address: AddressSetting,
    #[command(flatten)]
    listen: ListenSetting,
    #[command(flatten)]
    proxies: ProxySettings,
    #[command(flatten)]
    mail: MailSettings,
    #[command(flatten)]
    sign_ups: SignUpSettings,
    #[command(flatten)]
    outgoing: OutgoingSettings,
    /// How logs are written.
    #[arg(long, env = "HALLKEEP_LOG_FORMAT", default_value = "text")]
    pub log_format: LogFormat,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum LogFormat {
    /// For people.
    Text,
    /// One object on each line, for programs.
    Json,
}

pub struct ServeConfig {
    pub database_url: Zeroizing<String>,
    pub connections: u32,
    pub ring: KeyRing,
    pub ring_warning: Option<RingWarning>,
    pub address: PublicAddress,
    pub listen: SocketAddr,
    pub proxies: Proxies,
    pub mailer: Mailer,
    pub letters_a_day: i64,
    pub letters_at_once: usize,
    pub sign_ups: SignUpRules,
    pub open_connections: Option<u32>,
    pub outgoing: Outgoing,
}

/// Every setting that is missing or wrong. None of them is shown, since any of them can hold a
/// secret that was put in the wrong place.
#[derive(Debug, Default)]
pub struct Faults(Vec<String>);

impl fmt::Display for Faults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut said = String::new();
        for fault in &self.0 {
            write!(said, "\n  {fault}")?;
        }
        match self.0.len() {
            1 => write!(f, "one setting is missing or wrong.{said}"),
            count => write!(f, "{count} settings are missing or wrong.{said}"),
        }
    }
}

impl std::error::Error for Faults {}

/// A setting that can be given as itself or in a file.
pub struct Setting<'a> {
    /// What it is, to begin a sentence with.
    pub name: &'a str,
    pub variable: &'a str,
    pub example: &'a str,
    pub given: Option<&'a str>,
    pub file: Option<&'a Path>,
}

impl Setting<'_> {
    /// Its text, or None when it is not given. An empty variable is one that is not set.
    pub fn read(&self) -> Result<Option<Zeroizing<String>>, String> {
        let text = self.read_whole()?;
        Ok(text.map(|text| Zeroizing::new(text.trim().to_owned())))
    }

    /// The same with every line where it stands.
    pub fn read_whole(&self) -> Result<Option<Zeroizing<String>>, String> {
        let Self { name, variable, .. } = self;
        let given = self.given.filter(|given| !given.trim().is_empty());
        let file = self.file.filter(|file| !file.as_os_str().is_empty());
        let text = match (given, file) {
            (None, None) => return Ok(None),
            (Some(_), Some(_)) => {
                return Err(format!(
                    "{name} is given twice. Set {variable} or {variable}_FILE, and not both. [setting_given_twice]"
                ));
            }
            (Some(given), None) => Zeroizing::new(given.to_owned()),
            (None, Some(file)) => {
                let read = std::fs::read_to_string(file);
                Zeroizing::new(read.map_err(|error| {
                    format!(
                        "{name} could not be read from the file that {variable}_FILE names ({}). Check that it is there and that Hallkeep may read it. [setting_unreadable]",
                        error.kind()
                    )
                })?)
            }
        };
        Ok(Some(text))
    }

    fn missing(&self) -> String {
        let Self {
            name,
            variable,
            example,
            ..
        } = self;
        let flag = variable
            .trim_start_matches("HALLKEEP_")
            .replace('_', "-")
            .to_lowercase();
        format!(
            "{name} is not given. Set {variable} to it, such as {example}, or {variable}_FILE to a file with it in, or use --{flag}. [setting_missing]"
        )
    }
}

impl Faults {
    pub fn add(&mut self, fault: String) {
        self.0.push(fault);
    }

    fn needed(&mut self, setting: &Setting<'_>) -> Option<Zeroizing<String>> {
        match setting.read() {
            Ok(Some(text)) => return Some(text),
            Ok(None) => self.add(setting.missing()),
            Err(fault) => self.add(fault),
        }
        None
    }
}

impl DatabaseSetting {
    fn read(&self, faults: &mut Faults) -> Option<Zeroizing<String>> {
        faults.needed(&Setting {
            name: "The database",
            variable: "HALLKEEP_DATABASE_URL",
            example: "postgres://name:password@host:5432/database",
            given: self.database_url.as_deref(),
            file: self.database_url_file.as_deref(),
        })
    }

    /// For a command that needs nothing else.
    pub fn alone(&self) -> Result<Zeroizing<String>, Faults> {
        let mut faults = Faults::default();
        self.read(&mut faults).ok_or(faults)
    }

    pub fn with(
        &self,
        address: &AddressSetting,
    ) -> Result<(Zeroizing<String>, PublicAddress), Faults> {
        let mut faults = Faults::default();
        let url = self.read(&mut faults);
        let address = address.read(&mut faults);
        url.zip(address).ok_or(faults)
    }
}

impl AddressSetting {
    pub fn read(&self, faults: &mut Faults) -> Option<PublicAddress> {
        let text = faults.needed(&Setting {
            name: "The public address",
            variable: "HALLKEEP_PUBLIC_ADDRESS",
            example: "https://login.example.com",
            given: self.public_address.as_deref(),
            file: self.public_address_file.as_deref(),
        })?;
        match text.parse() {
            Ok(address) => Some(address),
            Err(bad) => {
                faults.add(format!(
                    "HALLKEEP_PUBLIC_ADDRESS cannot be used. {bad} [public_address_wrong]"
                ));
                None
            }
        }
    }
}

impl KeyRingSetting {
    /// `content` is that of [`KeyRing::VARIABLE`], which is no flag: other people on the machine can read those.
    fn read(&self, content: Option<&str>) -> Result<(KeyRing, Option<RingWarning>), RingError> {
        KeyRing::load(self.file(), content.filter(|content| !content.is_empty()))
    }

    /// The file that was named, for a command that is to be given again.
    pub fn file(&self) -> Option<&Path> {
        let file = self.key_ring_file.as_deref();
        file.filter(|file| !file.as_os_str().is_empty())
    }

    pub fn for_a_command(&self) -> Result<KeyRing, String> {
        let content = std::env::var(KeyRing::VARIABLE).ok().map(Zeroizing::new);
        let ring = self.read(content.as_ref().map(|content| content.as_str()));
        let ring = ring.map_err(|error| format!("{error} [{}]", error.code()));
        Ok(ring?.0)
    }
}

impl ServeSettings {
    /// `ring` is as for [`KeyRingSetting::read`].
    pub fn read(&self, ring: Option<&str>) -> Result<ServeConfig, Faults> {
        let mut faults = Faults::default();
        let database_url = self.database.read(&mut faults);
        let connections = self.connections(&mut faults);
        let ring = self
            .key_ring
            .read(ring)
            .map_err(|error| faults.add(format!("{error} [{}]", error.code())))
            .ok();
        let address = self.address.read(&mut faults);
        let listen = self.listen.read(&mut faults);
        let proxies = self.proxies.read(&mut faults);
        let mail = self.mail.read(&mut faults);
        let letters_a_day = self.mail.letters_a_day(&mut faults);
        let letters_at_once = self.mail.letters_at_once(&mut faults);
        let sign_ups = self.sign_ups.read(&mut faults);
        let outgoing = self.outgoing.read(&mut faults);
        let open_connections = self.open_connections(&mut faults);
        if let (
            Some(database_url),
            Some(connections),
            Some((ring, ring_warning)),
            Some(address),
            Some(listen),
            Some(proxies),
            Some(mail),
            Some(letters_a_day),
            Some(letters_at_once),
            Some(sign_ups),
            Some(outgoing),
            Some(open_connections),
        ) = (
            database_url,
            connections,
            ring,
            address,
            listen,
            proxies,
            mail,
            letters_a_day,
            letters_at_once,
            sign_ups,
            outgoing,
            open_connections,
        ) {
            let name = address.domain().to_owned();
            let mailer = Mailer::new(mail, &outgoing, name);
            Ok(ServeConfig {
                database_url,
                connections,
                ring,
                ring_warning,
                address,
                listen,
                proxies,
                mailer,
                letters_a_day,
                letters_at_once,
                sign_ups,
                open_connections,
                outgoing,
            })
        } else {
            Err(faults)
        }
    }

    fn connections(&self, faults: &mut Faults) -> Option<u32> {
        let setting = Setting {
            name: "The number of connections to the database",
            variable: "HALLKEEP_DATABASE_CONNECTIONS",
            example: "",
            given: self.database_connections.as_deref(),
            file: self.database_connections_file.as_deref(),
        };
        let text = match setting.read() {
            Ok(Some(text)) => text,
            Ok(None) => return Some(USUAL_CONNECTIONS),
            Err(fault) => {
                faults.add(fault);
                return None;
            }
        };
        let connections = text.parse().ok();
        let connections =
            connections.filter(|number| (FEWEST_CONNECTIONS..=MOST_CONNECTIONS).contains(number));
        if connections.is_none() {
            faults.add(format!("HALLKEEP_DATABASE_CONNECTIONS cannot be used. Give a number from {FEWEST_CONNECTIONS} to {MOST_CONNECTIONS}, or leave it out for {USUAL_CONNECTIONS}. [database_connections_wrong]"));
        }
        connections
    }

    /// None in it when that is left to Hallkeep.
    #[expect(
        clippy::option_option,
        reason = "the outer one is None when it is wrong"
    )]
    fn open_connections(&self, faults: &mut Faults) -> Option<Option<u32>> {
        let setting = Setting {
            name: "The number of open connections",
            variable: "HALLKEEP_OPEN_CONNECTIONS",
            example: "",
            given: self.open_connections.as_deref(),
            file: self.open_connections_file.as_deref(),
        };
        let text = match setting.read() {
            Ok(Some(text)) => text,
            Ok(None) => return Some(None),
            Err(fault) => {
                faults.add(fault);
                return None;
            }
        };
        let number = text.parse().ok();
        let number = number.filter(|number| (FEWEST_OPEN..=MOST_OPEN).contains(number));
        if number.is_none() {
            faults.add(format!("HALLKEEP_OPEN_CONNECTIONS cannot be used. Give a number from {FEWEST_OPEN} to {MOST_OPEN}, or leave it out for as many as there is memory for. [open_connections_wrong]"));
        }
        number.map(Some)
    }
}

impl ListenSetting {
    /// For a command that needs nothing else.
    pub fn alone(&self) -> Result<SocketAddr, Faults> {
        let mut faults = Faults::default();
        self.read(&mut faults).ok_or(faults)
    }

    fn read(&self, faults: &mut Faults) -> Option<SocketAddr> {
        let setting = Setting {
            name: "The address to listen on",
            variable: "HALLKEEP_LISTEN",
            example: "",
            given: self.listen.as_deref(),
            file: self.listen_file.as_deref(),
        };
        let text = match setting.read() {
            Ok(text) => text,
            Err(fault) => {
                faults.add(fault);
                return None;
            }
        };
        let text = text.as_ref().map_or("127.0.0.1:8080", |text| text.as_str());
        let listen = text.parse().ok();
        if listen.is_none() {
            faults.add("HALLKEEP_LISTEN cannot be used. Give a number and a port, such as 127.0.0.1:8080, or 0.0.0.0:8080 for every network of this machine. [listen_wrong]".to_owned());
        }
        listen
    }
}
