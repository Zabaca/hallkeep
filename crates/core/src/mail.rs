//! Letters, and how they are sent (ticket 13).

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use icu_properties::CodePointSetData;
use icu_properties::props::Dash;
use serde::{Deserialize, Serialize};
use time::macros::format_description;
use time::{OffsetDateTime, UtcOffset};

use crate::manage::Setter;
use crate::{Acting, Change, OrganizationId, Storage};

/// A letter. Every part of it is private: who it is for, and the link or the code in it. So it
/// waits sealed with the key ring, and shows itself in no log.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mail {
    pub to: String,
    pub subject: String,
    /// Plain text, with an empty line between two paragraphs. The HTML is made from it.
    pub text: String,
    /// Digits or letters to type over, which stand by themselves under the text.
    #[serde(default)]
    pub code: Option<String>,
    /// The one thing to press, with what it says. It stands last.
    pub link: Option<(String, String)>,
    /// When what is in it stops working. It is not sent after that.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub good_until: Option<OffsetDateTime>,
    /// Whose it is and in what colour, as the page that its link leads to. It is not kept with a waiting
    /// letter: it is read as that page reads it, when the letter is sent.
    #[serde(skip)]
    pub look: Option<LetterLook>,
}

/// A title as far as it is shown in a letter, so that what stands after it is still read.
#[must_use]
pub fn cut_title(title: &str, at: usize) -> String {
    if title.chars().count() <= at {
        return title.to_owned();
    }
    let start: String = title.chars().take(at).collect();
    format!("{}...", start.trim_end())
}

/// What a letter carries of a look: no picture, so that a mail program loads nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct LetterLook {
    /// The title of the organization whose look it is. None where it could be read as a link.
    pub title: Option<String>,
    /// `#rrggbb`
    pub colour: Option<String>,
}

impl fmt::Debug for Mail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Mail")
    }
}

/// Until when something works, as people read it: "17 January 2027 at 09:30 UTC".
pub fn day_and_time(at: OffsetDateTime) -> String {
    let form =
        format_description!("[day padding:none] [month repr:long] [year] at [hour]:[minute] UTC");
    at.to_offset(UtcOffset::UTC)
        .format(form)
        .unwrap_or_default()
}

/// The day of it: "17 January 2027".
pub fn day(at: OffsetDateTime) -> String {
    let form = format_description!("[day padding:none] [month repr:long] [year]");
    at.to_offset(UtcOffset::UTC)
        .format(form)
        .unwrap_or_default()
}

/// Whether a mail program could make a link of something in it, which it does with whatever looks like an
/// address: `https://...`, `mailto:robin`, `robin@example.com` and also `example.com` or `10.0.0.1` alone. A
/// telephone makes one of a number that it could call.
///
/// A name goes into a letter only when none can be made of it: a letter of Hallkeep's is believed, and
/// whoever chose the name can be somebody else than whoever gets it.
pub fn could_be_a_link(text: &str) -> bool {
    // Some programs take the others for a dot.
    let mut parts = text.split(DOTS);
    let mut before = parts.next().unwrap_or_default();
    let has_name = parts.any(|part| {
        let joined = before.ends_with(|last: char| !last.is_whitespace());
        before = part;
        joined
            && part
                .chars()
                .take(2)
                .filter(|one| one.is_alphabetic())
                .count()
                == 2
    });
    let opens = OPENS.iter().any(|scheme| follows_scheme(text, scheme));
    has_name || has_number(text) || opens || text.contains("://") || text.contains('@')
}

/// What is taken for the dot in a name or a number.
const DOTS: [char; 5] = ['.', '\u{2024}', '\u{3002}', '\u{ff0e}', '\u{ff61}'];

/// What begins an address without `//` that opens a program: a letter, a call, a message.
const OPENS: [&str; 9] = [
    "mailto", "tel", "sms", "callto", "sip", "sips", "facetime", "skype", "xmpp",
];

/// Whether `scheme:` stands in it as a word of its own with something right after it.
fn follows_scheme(text: &str, scheme: &str) -> bool {
    let mut parts = text.split(':');
    let mut before = parts.next().unwrap_or_default();
    parts.any(|part| {
        let word = before.rsplit(|one: char| !one.is_alphanumeric()).next();
        before = part;
        word.is_some_and(|word| word.eq_ignore_ascii_case(scheme))
            && part.starts_with(|first: char| !first.is_whitespace())
    })
}

/// Whether there is a number in it that a telephone could call, however it is set apart, or the number of a
/// machine, which a browser opens as it does a name.
fn has_number(text: &str) -> bool {
    let dash = CodePointSetData::new::<Dash>();
    let is_number = |run: &str| {
        let digits = run.chars().filter(|one| one.is_numeric()).count();
        (digits >= 7 && !is_from_to(run)) || has_machine(run)
    };
    let mut run = String::new();
    let mut letters = text.chars().peekable();
    while let Some(one) = letters.next() {
        let goes_on = match one {
            // With a space after it, it ends a number, as in any sentence.
            ',' | '\u{ff0c}' => {
                let next = letters.peek().is_some_and(|next| next.is_numeric());
                next && run.ends_with(char::is_numeric)
            }
            '(' | ')' | '+' | '/' | '\u{ff08}' | '\u{ff09}' | '\u{ff0b}' | '\u{ff0f}' => true,
            _ => {
                one.is_numeric() || one.is_whitespace() || DOTS.contains(&one) || dash.contains(one)
            }
        };
        if goes_on {
            run.push(one);
        } else if is_number(&std::mem::take(&mut run)) {
            return true;
        }
    }
    is_number(&run)
}

/// Opening hours, as in 9.30-17.30, or a year and the next. No telephone calls those.
fn is_from_to(run: &str) -> bool {
    let dash = CodePointSetData::new::<Dash>();
    let run = run.trim_matches(|one: char| !one.is_numeric());
    let Some((from, to)) = run.split_once(|one| dash.contains(one)) else {
        return false;
    };
    let (from, to) = (from.trim(), to.trim());
    let number = |text: &str| {
        let is_plain = text.bytes().all(|one| one.is_ascii_digit());
        is_plain.then(|| text.parse::<u16>().ok()).flatten()
    };
    let is_hour = |text: &str| {
        text.split_once('.').is_some_and(|(hour, minute)| {
            let is_short = hour.len() <= 2 && minute.len() == 2;
            let fits = |one: Option<u16>, most| one.is_some_and(|one| one <= most);
            is_short && fits(number(hour), 24) && fits(number(minute), 59)
        })
    };
    let year = |text: &str| number(text).filter(|year| (1900..2100).contains(year));
    let is_next = year(from)
        .zip(year(to))
        .is_some_and(|(from, to)| from + 1 == to);
    (is_hour(from) && is_hour(to)) || is_next
}

/// Four numbers of at most 255 with a dot between them.
fn has_machine(run: &str) -> bool {
    run.split(|one: char| !one.is_ascii_digit() && !DOTS.contains(&one))
        .any(|one| {
            let parts: Vec<_> = one.trim_matches(DOTS).split(DOTS).collect();
            parts.len() == 4 && parts.iter().all(|part| part.parse::<u8>().is_ok())
        })
}

/// How a letter begins. An admin can have chosen what they are called.
pub fn greeting(name: &str) -> String {
    if could_be_a_link(name) {
        "Hello,".to_owned()
    } else {
        format!("Hello {name},")
    }
}

/// How what is said to a mail server is kept from others on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailSecurity {
    /// TLS from the first moment on.
    Tls,
    /// TLS that is asked for first. A server that does not offer it is not used.
    Starttls,
    /// Nothing is kept from anybody. Only for whoever chose it by this name.
    None,
}

impl MailSecurity {
    pub const ALL: [Self; 3] = [Self::Tls, Self::Starttls, Self::None];

    /// The name it is stored and set by.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tls => "tls",
            Self::Starttls => "starttls",
            Self::None => "none",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == name)
    }

    /// The port that a mail server takes this on, unless it says otherwise.
    pub fn usual_port(self) -> u16 {
        match self {
            Self::Tls => 465,
            Self::Starttls => 587,
            Self::None => 25,
        }
    }
}

/// Where mail is taken. An organization's mail server is reached on no other port, so that nobody uses
/// it to talk to something else.
pub const MAIL_PORTS: [u16; 4] = [25, 465, 587, 2525];

/// A mail server, and as whom Hallkeep sends through it. Its password is not among this, so that
/// nothing which shows this can show that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailServer {
    pub host: String,
    pub port: u16,
    pub security: MailSecurity,
    /// What it knows Hallkeep by. A login comes with a password, and none without.
    pub login: Option<String>,
    /// The address that letters come from.
    pub sender: String,
    pub sender_name: String,
}

/// The password for a mail server, sealed with the key ring.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedPassword(pub Vec<u8>);

impl fmt::Debug for SealedPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SealedPassword")
    }
}

/// An organization's own mail server, which its invitations go through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailSettings {
    pub server: MailServer,
    /// Counts the changes.
    pub version: i64,
    pub created_at: OffsetDateTime,
}

/// What to change of it. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MailChange {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub security: Option<MailSecurity>,
    /// The login with its password. `Some(None)` takes both away.
    pub login: Option<Option<(String, SealedPassword)>>,
    pub sender: Option<String>,
    pub sender_name: Option<String>,
}

impl MailChange {
    /// The server as it becomes, and each setting that differs from what it `was`. The password goes with
    /// the server that it was given for: with another host or port, or with less to keep it from
    /// others on the way, it has to be given again. Otherwise whoever may change this could have it sent
    /// to a server of theirs.
    pub fn apply(
        &self,
        was: Option<&MailServer>,
    ) -> Result<(MailServer, Vec<Change>), MailFailure> {
        let security = self
            .security
            .or(was.map(|was| was.security))
            .unwrap_or(MailSecurity::Tls);
        let missing = |what| MailFailure::Missing(what);
        // For new settings, all that is given is a change from nothing.
        let mut becomes = was.cloned().unwrap_or(MailServer {
            host: String::new(),
            port: 0,
            security,
            login: None,
            sender: String::new(),
            sender_name: String::new(),
        });
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text("host", &mut becomes.host, &self.host);
        let port = self.port.or(was.is_none().then(|| security.usual_port()));
        set.number("port", &mut becomes.port, port);
        set.text("sender", &mut becomes.sender, &self.sender);
        set.text("sender_name", &mut becomes.sender_name, &self.sender_name);
        let login = self.login.as_ref();
        let login = login.map(|login| login.as_ref().map(|(login, _)| login.clone()));
        set.maybe("login", &mut becomes.login, &login);
        if was.is_none_or(|was| was.security != security) {
            changes.push(Change {
                field: "security".to_owned(),
                from: was.map_or("", |was| was.security.as_str()).to_owned(),
                to: security.as_str().to_owned(),
            });
        }
        becomes.security = security;
        if becomes.host.is_empty() {
            return Err(missing("host"));
        }
        if becomes.sender.is_empty() {
            return Err(missing("sender"));
        }
        if !MAIL_PORTS.contains(&becomes.port) {
            return Err(MailFailure::Port);
        }
        let is_elsewhere = was.is_some_and(|was| {
            was.host != becomes.host || was.port != becomes.port || was.security != security
        });
        if becomes.login.is_some() && is_elsewhere && self.login.is_none() {
            return Err(MailFailure::PasswordAgain);
        }
        if becomes.login.is_some() && security == MailSecurity::None {
            return Err(MailFailure::PasswordOpen);
        }
        if let Some(Some(_)) = self.login {
            // What it is does not go into a log, only that it was given.
            changes.push(Change {
                field: "password".to_owned(),
                from: String::new(),
                to: "given".to_owned(),
            });
        }
        Ok((becomes, changes))
    }
}

/// What is said of a letter that waited for an organization's own mail server when that was removed. It
/// goes no other way: the installation's server has limits that it was not held against, and is taken
/// for proof of whose an address is.
pub const OWN_SERVER_GONE: &str = "The organization's own mail server was removed before this letter went out. Send the invitation again.";

/// What is said of a letter that waited for an organization's own mail server when the login for that was
/// taken out. It was not counted, and whatever goes without a login is.
pub const OWN_LOGIN_GONE: &str = "The login for the organization's own mail server was taken out before this letter went out, and letters without one are counted. Send the invitation again.";

/// How an organization sends its mail, as the store keeps it.
pub trait Mailing: Storage {
    /// None when it has no mail server of its own.
    fn mail_settings(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<Option<MailSettings>, Self::Error>> + Send;

    /// Changes the settings, or makes them. `version` is the one that the change was made for: without
    /// it, any will do.
    fn change_mail_settings(
        &self,
        by: &Acting,
        version: Option<i64>,
        change: &MailChange,
    ) -> impl Future<Output = Result<MailSettings, Self::Error>> + Send;

    /// Removes them, so that new letters go through the installation's server again, if there is one.
    /// Those that wait are not sent any more ([`OWN_SERVER_GONE`]). Gives the settings as they were.
    fn remove_mail_settings(
        &self,
        by: &Acting,
        version: Option<i64>,
    ) -> impl Future<Output = Result<MailSettings, Self::Error>> + Send;

    /// The server with its password, for someone who may change it and wants to see whether it works.
    fn mail_server_to_test(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<OwnMailServer, Self::Error>> + Send;

    /// The server that letters of this organization go through at this moment, for whatever sends them.
    fn mail_server_of(
        &self,
        organization: OrganizationId,
    ) -> impl Future<Output = Result<Option<OwnMailServer>, Self::Error>> + Send;
}

/// An organization's mail server with what it takes to sign in to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnMailServer {
    pub server: MailServer,
    pub password: Option<SealedPassword>,
}

/// What sends letters, for whoever waits to hear what comes of one.
pub trait Postbox: Send + Sync {
    /// Whether the installation has a mail server of its own.
    fn has_server(&self) -> bool;

    /// Sends a letter now through the server that an organization named.
    fn send_through<'a>(
        &'a self,
        organization: OrganizationId,
        server: OwnMailServer,
        mail: &'a Mail,
    ) -> Pin<Box<dyn Future<Output = std::result::Result<(), Undelivered>> + Send + 'a>>;
}

/// Why a letter was not sent. It holds no secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undelivered {
    /// It never changes, so programs can decide by it.
    pub code: &'static str,
    pub detail: String,
    /// What to do about it.
    pub fix: String,
}

/// Why a change to it was not made. Its words for the API are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MailFailure {
    /// New settings need this field.
    Missing(&'static str),
    /// It is none of [`MAIL_PORTS`].
    Port,
    /// The password was given for another server, or for a safer way there.
    PasswordAgain,
    /// Nothing would keep the password from others on the way.
    PasswordOpen,
    /// The organization has no mail server of its own.
    NoSettings,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_mail_program_makes_a_link_of_is_known() {
        for link in [
            "https://evil.example.com",
            "ftp://x",
            "Pay at evil.example",
            "evil.example/pay",
            "Northwind (evil.example)",
            "www.evil",
            "robin@localhost",
            "Call 1 800 555 0100",
            "evil\u{3002}example",
            // A number with something else between its digits than a telephone has.
            "1\u{2013}800\u{2013}555\u{2013}0100",
            "1\u{2011}800\u{2011}555\u{2011}0100",
            "1\u{2212}800\u{2212}555\u{2212}0100",
            "800 \u{2014} 555 \u{2014} 0100",
            "1,800,555,0100",
            "800\u{ff0c}555\u{ff0c}0100",
            "800\u{a0}555\u{2009}0100",
            "\u{ff0b}1\u{ff08}800\u{ff09}5550100",
            "800\u{3002}555\u{3002}0100",
            "Call 9.30-17.305",
            "Call 25.00-17.30",
            "2026-2028",
            "2026-2027-1",
            "10.0.0.1/login",
            "http 10.0.0.1:8080",
            "At 192.168.1.20.",
            "10\u{3002}0\u{3002}0\u{3002}1",
            "mailto:desk",
            "Write to MAILTO:desk",
            "(tel:12)",
            "a:b sms:12",
        ] {
            assert!(could_be_a_link(link), "{link}");
            assert_eq!(greeting(link), "Hello,");
        }
        for name in [
            "Northwind Dental",
            "Dr. Vega & Co.",
            "J.R. Vega",
            "No. 5",
            "Open 9.30 to 17.00",
            "Open 9.30\u{2013}17.30, Sat 10.00 - 14.00.",
            "Class of 2026\u{2013}2027",
            "In 2026, 2027, 2028 and 2029",
            "Floor 3, room 12, desk 4, 2nd door",
            "Lot 1,250 \u{2013} 3",
            "Version 1.2.3",
            "1.2.3.4.5",
            "1.2.3.400",
            "Hotel: front desk",
            "Motel:12",
            "Tel: ask the desk",
            "Skype",
            "\u{6771}\u{4eac}",
            "...",
            "",
        ] {
            assert!(!could_be_a_link(name), "{name}");
            assert_eq!(greeting(name), format!("Hello {name},"));
        }
    }

    #[test]
    fn a_sealed_password_shows_nothing_of_itself() {
        let sealed = SealedPassword(vec![7, 9]);
        assert_eq!(format!("{sealed:?}"), "SealedPassword");
    }

    #[test]
    fn a_letter_does_not_show_itself() {
        let mail = Mail {
            to: "robin@example.com".to_owned(),
            subject: "Your code".to_owned(),
            text: "Type this code.".to_owned(),
            code: Some("123456".to_owned()),
            link: None,
            good_until: None,
            look: None,
        };
        assert_eq!(format!("{mail:?}"), "Mail");
    }

    #[test]
    fn people_read_until_when_something_works() {
        let at = time::macros::datetime!(2027-01-07 01:30 +02:00);
        assert_eq!(day_and_time(at), "6 January 2027 at 23:30 UTC");
    }

    fn server() -> MailServer {
        MailServer {
            host: "mail.example.com".to_owned(),
            port: 587,
            security: MailSecurity::Starttls,
            login: Some("hallkeep".to_owned()),
            sender: "login@example.com".to_owned(),
            sender_name: "Northwind Dental".to_owned(),
        }
    }

    fn said(changes: &[Change]) -> Vec<String> {
        changes
            .iter()
            .map(|change| format!("{}: {} -> {}", change.field, change.from, change.to))
            .collect()
    }

    #[test]
    fn a_password_goes_to_no_server_but_the_one_it_was_given_for() {
        let was = server();
        let nothing = MailChange::default();
        for change in [
            MailChange {
                host: Some("evil.example.com".to_owned()),
                ..nothing.clone()
            },
            MailChange {
                port: Some(2525),
                ..nothing.clone()
            },
            MailChange {
                security: Some(MailSecurity::None),
                ..nothing.clone()
            },
        ] {
            let refused = change.apply(Some(&was));
            assert_eq!(refused, Err(MailFailure::PasswordAgain));
            let given = Some(("hallkeep".to_owned(), SealedPassword(vec![1])));
            let open = MailChange {
                login: Some(given.clone()),
                security: Some(MailSecurity::None),
                ..change.clone()
            };
            assert_eq!(open.apply(Some(&was)), Err(MailFailure::PasswordOpen));
            let is_open = change.security == Some(MailSecurity::None);
            for login in [None, given.filter(|_| !is_open)] {
                let again = MailChange {
                    login: Some(login.clone()),
                    ..change.clone()
                };
                let (becomes, changes) = again.apply(Some(&was)).unwrap();
                assert_eq!(becomes.login, login.map(|(login, _)| login));
                assert!(!format!("{changes:?} {again:?}").contains("[1]"));
            }
        }
        let sender = MailChange {
            sender: Some("other@example.com".to_owned()),
            host: Some(was.host.clone()),
            ..nothing.clone()
        };
        let (becomes, changes) = sender.apply(Some(&was)).unwrap();
        assert_eq!(becomes.login, was.login);
        assert_eq!(
            said(&changes),
            ["sender: login@example.com -> other@example.com"]
        );
        assert_eq!(nothing.apply(Some(&was)), Ok((was, vec![])));
    }

    #[test]
    fn new_settings_need_a_server_and_a_sender_and_use_tls() {
        let mut change = MailChange::default();
        assert_eq!(change.apply(None), Err(MailFailure::Missing("host")));
        change.host = Some("mail.example.com".to_owned());
        assert_eq!(change.apply(None), Err(MailFailure::Missing("sender")));
        change.sender = Some("login@example.com".to_owned());
        let (made, changes) = change.apply(None).unwrap();
        assert_eq!((made.port, made.security), (465, MailSecurity::Tls));
        assert_eq!(
            said(&changes),
            [
                "host:  -> mail.example.com",
                "port: 0 -> 465",
                "sender:  -> login@example.com",
                "security:  -> tls",
            ]
        );
        change.security = Some(MailSecurity::Starttls);
        assert_eq!(change.apply(None).unwrap().0.port, 587);
        change.port = Some(2525);
        let same = MailChange {
            login: Some(Some(("hallkeep".to_owned(), SealedPassword(vec![1])))),
            ..change
        };
        let (made, changes) = same.apply(None).unwrap();
        assert_eq!(made.port, 2525);
        assert_eq!(changes.last().unwrap().field, "password");
        // Nothing else that listens somewhere is talked to.
        for port in [0, 22, 80, 5432, 6379] {
            let other = MailChange {
                port: Some(port),
                ..same.clone()
            };
            assert_eq!(other.apply(None), Err(MailFailure::Port), "{port}");
        }
    }

    /// One that waits while Hallkeep is replaced by a newer one.
    #[test]
    fn a_letter_is_read_as_it_was_kept() {
        let kept = r#"{"to":"robin@example.com","subject":"a","text":"b","link":["c","d"]}"#;
        let mail: Mail = serde_json::from_str(kept).unwrap();
        assert_eq!(mail.link, Some(("c".to_owned(), "d".to_owned())));
        let again = serde_json::to_string(&mail).unwrap();
        assert_eq!(serde_json::from_str::<Mail>(&again).unwrap(), mail);
    }
}
