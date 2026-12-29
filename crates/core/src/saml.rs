//! Apps that sign people in with SAML: how each is set up, what people are called there, and what is kept of
//! a sign-in to one (ticket 32).
//!
//! An app tells people apart by what we call them, its name id. So whoever can change what somebody is called
//! can make them somebody else there, and no two people may have names that an app could take for one.

use std::future::Future;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use url::{Host, Url, form_urlencoded};
use uuid::Uuid;

use crate::{
    Acting, AppId, Change, Event, Granted, Listed, MembershipId, Mention, Named, NewSamlKey,
    NotKept, Once, OrganizationId, Page, PersonId, Profile, REQUEST_LASTS, Ref, RequestId,
    SamlDoes, SamlStop, SessionId, Storage, manage::Setter, shown_fingerprint,
};

/// How long the id of a request is remembered once it was answered. Somebody can have sent the same request
/// twice in the minutes in which it counts, and then sign in to the second an hour later.
pub const SAML_REQUEST_KEPT: Duration = Duration::seconds(REQUEST_LASTS.whole_seconds() + 10 * 60);

/// Bytes in an address of an app, in its id and in what its names are for. One index holds two of them.
pub const LONGEST_SAML_URI: usize = 1024;

/// Attributes that one app is told. Real ones take a handful.
pub const MOST_SAML_ATTRIBUTES: usize = 50;

/// Something with a few values, each with a word of its own in the database, the log and the API.
macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($(#[$of:meta])* $value:ident = $word:literal,)+ }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        $(#[$doc])*
        pub enum $name {
            $($(#[$of])* $value,)+
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$value,)+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$value => $word,)+
                }
            }

            pub fn from_word(word: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|one| one.as_str() == word)
            }
        }
    };
}
pub(crate) use words;

words!(
    /// What kind of name an app is told that it gets.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    SamlNameFormat {
        /// The app knows what to expect.
        Unspecified = "unspecified",
        Email = "email",
        /// It never changes and is never given to anybody else.
        Persistent = "persistent",
    }
);

words!(
    /// What kind of name an app asks for, in a request or in its metadata.
    SamlNameAsked {
        /// It leaves that to us.
        Unspecified = "unspecified",
        Email = "email",
        Persistent = "persistent",
        /// A new one at each sign-in. None is made here, nor any of the next.
        Transient = "transient",
        Other = "other",
    }
);

impl SamlNameFormat {
    /// How apps and their documentation call it, as the end of a long name.
    pub fn in_the_standard(self) -> &'static str {
        match self {
            Self::Unspecified => "unspecified",
            Self::Email => "emailAddress",
            Self::Persistent => "persistent",
        }
    }
}

impl SamlNameAsked {
    /// Whether an app that asks for this is content with what it is set up to get.
    pub fn is_met_by(self, format: SamlNameFormat) -> bool {
        match self {
            Self::Unspecified => true,
            Self::Email => format == SamlNameFormat::Email,
            Self::Persistent => format == SamlNameFormat::Persistent,
            Self::Transient | Self::Other => false,
        }
    }
}

words!(
    /// Where what people are called at an app comes from. For whoever has an id from elsewhere at the app, it
    /// is that one, whichever of these is set.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    SamlNameFrom {
        /// The address that the organization shows of them, once they have shown that it is theirs.
        Address = "address",
        /// The id that the owner of the app has for them, the same as with OpenID Connect.
        PermanentId = "permanent_id",
    }
);

words!(
    /// What an attribute is filled from. There is no fixed text among these: apps give rights by attributes,
    /// and such a text would be a way to give them to everybody.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    SamlSource {
        PermanentId = "permanent_id",
        /// As in [`SamlNameFrom::Address`].
        Address = "address",
        Name = "name",
        /// Their first name as the organization has it. An attribute of it is left out where there is none,
        /// and so with the last name.
        GivenName = "given_name",
        FamilyName = "family_name",
        /// The short names of their groups.
        Groups = "groups",
        /// The keys of their roles in the app.
        Roles = "roles",
    }
);

words!(
    /// Which parts of an answer are signed.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    SamlSigned {
        Both = "both",
        Answer = "answer",
        Assertion = "assertion",
    }
);

/// What people are called at an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlNaming {
    pub format: SamlNameFormat,
    pub from: SamlNameFrom,
    /// Within what the names are unique. Slack wants its workspace here.
    pub within: Option<String>,
    /// For whom they are. Slack wants `https://slack.com`.
    pub meant_for: Option<String>,
}

/// What was said of the names. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlNamingChange {
    pub format: Option<SamlNameFormat>,
    pub from: Option<SamlNameFrom>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "said")]
    pub within: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "said")]
    pub meant_for: Option<Option<String>>,
}

/// None that was said is another one than nothing that was said, which is left out.
mod said {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[expect(clippy::ref_option, reason = "serde hands it over like this")]
    pub fn serialize<S: Serializer>(
        said: &Option<Option<String>>,
        to: S,
    ) -> Result<S::Ok, S::Error> {
        said.as_ref().and_then(Option::as_ref).serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<Option<Option<String>>, D::Error> {
        Option::deserialize(from).map(Some)
    }
}

impl SamlNaming {
    /// The names as they become. Where they come from somewhere else and nobody said of what kind they are, they
    /// are of the kind that goes with that.
    #[must_use]
    pub fn changed(&self, change: &SamlNamingChange) -> Self {
        let from = change.from.unwrap_or(self.from);
        let usual = match from {
            _ if from == self.from => self.format,
            SamlNameFrom::Address => SamlNameFormat::Email,
            SamlNameFrom::PermanentId => SamlNameFormat::Persistent,
        };
        let either = |said: &Option<Option<String>>, was: &Option<String>| {
            said.as_ref().unwrap_or(was).clone()
        };
        Self {
            format: change.format.unwrap_or(usual),
            from,
            within: either(&change.within, &self.within),
            meant_for: either(&change.meant_for, &self.meant_for),
        }
    }
}

/// Where an app takes answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlAddress {
    pub address: String,
    /// What its metadata calls it by.
    pub number: Option<u16>,
}

/// The server that an address is at, for whoever has to know whether an app can be in the place of another.
/// Paths are not compared: servers do not agree on which of them lead to the same page (`/saml;%2F..`,
/// `/x%5C../saml`, capitals), so whatever is held for two places is one somewhere. Encrypted or not is one
/// server, and so are all names of the machine itself.
///
/// It is only for this. An app is answered at the address as it was given, which it compares as a text.
pub fn saml_server(address: &str) -> String {
    let Ok(url) = Url::parse(address) else {
        return address.to_lowercase();
    };
    let host = match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            let is_own = name.ends_with(".localhost");
            if is_own { "localhost" } else { name }.to_owned()
        }
        Some(Host::Ipv4(ip)) => ip_server(ip.into()),
        Some(Host::Ipv6(ip)) => ip_server(ip.into()),
        None => String::new(),
    };
    match url.port() {
        None | Some(80 | 443) => host,
        Some(port) => format!("{host}:{port}"),
    }
}

/// Where at its server an address is, however it is written: without its query, the slash at its end and what
/// follows a `;`, and with capitals, percent signs, `\\` and dots as most servers read them. Of some that are
/// written strangely one server makes another place than the next, so of two that differ here it is not known
/// that they are two. An app that tells its organizations apart by the query is one place.
///
/// Like [`saml_server`], it is only for whether an app can be in the place of another.
pub fn saml_place(address: &str) -> String {
    let server = saml_server(address);
    let Ok(url) = Url::parse(address) else {
        return server;
    };
    let mut steps: Vec<String> = Vec::new();
    for raw in url.path().split('/') {
        let raw = raw.split(';').next().unwrap_or_default();
        for step in decoded(raw).to_lowercase().split(['/', '\\']) {
            match step.split(';').next().unwrap_or_default().trim() {
                "" | "." => {}
                ".." => drop(steps.pop()),
                step => steps.push(step.to_owned()),
            }
        }
    }
    format!("{server}/{}", steps.join("/"))
}

/// Without percent signs, also where they stand for others.
fn decoded(text: &str) -> String {
    const MOST: usize = 3;
    let mut text = text.to_owned();
    for _ in 0..MOST {
        // These three stand for themselves in a path.
        let plain = text.replace('+', "%2B").replace('&', "%26");
        let plain = plain.replace('=', "%3D");
        let once = form_urlencoded::parse(plain.as_bytes()).next();
        let once = once.map(|(name, _)| name.into_owned()).unwrap_or_default();
        if once == text {
            break;
        }
        text = once;
    }
    text
}

/// An IPv4 address can be written as one of IPv6 (`::ffff:192.0.2.7`), and a browser goes to the same server.
fn ip_server(ip: IpAddr) -> String {
    match ip.to_canonical() {
        ip if ip.is_loopback() || ip.is_unspecified() => "localhost".to_owned(),
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => format!("[{ip}]"),
    }
}

/// One that an app signs its requests with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlCertificate {
    pub der: Vec<u8>,
    /// SHA-256 over it, by which people tell one from another.
    pub fingerprint: [u8; 32],
}

/// What an app is told of a person beside their name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlAttribute {
    /// As the app wants it.
    pub name: String,
    pub from: SamlSource,
}

/// How an app that uses SAML is set up. `saml-sign-in` says whether it fits together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlConnection {
    /// What the app calls itself. Several apps of one organization can have the same: Slack calls each
    /// workspace `https://slack.com`.
    pub id: String,
    /// The first is for a sign-in that begins here, and for a request that names none. None of them is an
    /// address of another app with the same id in the organization.
    pub addresses: Vec<SamlAddress>,
    pub certificates: Vec<SamlCertificate>,
    /// Whether each request has to be signed with the key of one of the certificates.
    pub checks_requests: bool,
    pub naming: SamlNaming,
    pub attributes: Vec<SamlAttribute>,
    pub signed: SamlSigned,
    /// Whether it is answered also where it asks for a way to sign in, or for a kind of name, that it does not
    /// get. The answer says of both only what is so. Whom the organization's own rules let in is not touched.
    pub answers_anyway: bool,
}

/// What to change of it. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SamlChange {
    pub id: Option<String>,
    pub addresses: Option<Vec<SamlAddress>>,
    pub certificates: Option<Vec<SamlCertificate>>,
    pub checks_requests: Option<bool>,
    pub naming: Option<SamlNaming>,
    pub attributes: Option<Vec<SamlAttribute>>,
    pub signed: Option<SamlSigned>,
    pub answers_anyway: Option<bool>,
    /// See [`NewSamlApp::another_account`]. It is said once, and never taken back.
    pub another_account: bool,
}

/// What the settings are called where a change is written down. What a change to one means is judged by these
/// in [`crate::approvals`].
pub(crate) mod field {
    pub const ID: &str = "saml.id";
    /// With a space between two of them, like every list of addresses.
    pub const ADDRESSES: &str = "saml.addresses";
    pub const NUMBERS: &str = "saml.address_numbers";
    pub const CERTIFICATES: &str = "saml.certificates";
    pub const CHECKS_REQUESTS: &str = "saml.checks_requests";
    pub const NAME_FORMAT: &str = "saml.name_format";
    pub const NAME_FROM: &str = "saml.name_from";
    pub const NAME_WITHIN: &str = "saml.name_within";
    pub const NAME_MEANT_FOR: &str = "saml.name_meant_for";
    /// One for each attribute that changes, as `name=source`. No source has a `=` in it.
    pub const ATTRIBUTE: &str = "saml.attribute";
    pub const SIGNED: &str = "saml.signed";
    pub const ANSWERS_ANYWAY: &str = "saml.answers_anyway";

    /// What nobody at the app is the same person without.
    pub const NAMES: [&str; 4] = [NAME_FORMAT, NAME_FROM, NAME_WITHIN, NAME_MEANT_FOR];
    /// What the app has to be told of, or it refuses everybody.
    pub const HELD: [&str; 4] = [ID, CERTIFICATES, CHECKS_REQUESTS, SIGNED];
}

impl SamlConnection {
    /// One of which nothing was said yet, with what is usual for the rest.
    pub fn unsaid() -> Self {
        Self {
            id: String::new(),
            addresses: Vec::new(),
            certificates: Vec::new(),
            checks_requests: false,
            naming: SamlNaming {
                format: SamlNameFormat::Email,
                from: SamlNameFrom::Address,
                within: None,
                meant_for: None,
            },
            attributes: Vec::new(),
            signed: SamlSigned::Both,
            answers_anyway: false,
        }
    }

    /// The connection as it becomes, and each setting that differs from what it is now.
    pub fn changed(&self, change: &SamlChange) -> (Self, Vec<Change>) {
        let mut becomes = self.clone();
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text(field::ID, &mut becomes.id, &change.id);
        let addresses = &mut becomes.addresses;
        if let Some(to) = &change.addresses {
            let [mut from, mut numbers] = both_of(addresses);
            let [to_addresses, to_numbers] = both_of(to);
            set.text(field::ADDRESSES, &mut from, &Some(to_addresses));
            set.text(field::NUMBERS, &mut numbers, &Some(to_numbers));
            addresses.clone_from(to);
        }
        let certificates = &change.certificates;
        set.set(
            field::CERTIFICATES,
            &mut becomes.certificates,
            certificates.as_ref(),
            |all| {
                let all: Vec<_> = all
                    .iter()
                    .map(|one| shown_fingerprint(&one.fingerprint))
                    .collect();
                all.join(" ")
            },
        );
        let checks = &mut becomes.checks_requests;
        set.switch(field::CHECKS_REQUESTS, checks, change.checks_requests);
        if let Some(to) = &change.naming {
            let naming = &mut becomes.naming;
            set.set(
                field::NAME_FORMAT,
                &mut naming.format,
                Some(&to.format),
                |format| format.as_str().to_owned(),
            );
            set.set(field::NAME_FROM, &mut naming.from, Some(&to.from), |from| {
                from.as_str().to_owned()
            });
            let within = &mut naming.within;
            set.maybe(field::NAME_WITHIN, within, &Some(to.within.clone()));
            let meant_for = &mut naming.meant_for;
            set.maybe(
                field::NAME_MEANT_FOR,
                meant_for,
                &Some(to.meant_for.clone()),
            );
        }
        if let Some(to) = &change.attributes {
            // Each by its name, so that whoever is asked reads what one that they know is filled from.
            let find = |all: &[SamlAttribute], name: &str| {
                let one = all.iter().find(|one| one.name == name);
                one.map(SamlAttribute::shown).unwrap_or_default()
            };
            let gone = becomes.attributes.iter();
            let gone = gone.filter(|was| to.iter().all(|is| is.name != was.name));
            for attribute in to.iter().chain(gone) {
                let mut was = find(&becomes.attributes, &attribute.name);
                let is = find(to, &attribute.name);
                set.text(field::ATTRIBUTE, &mut was, &Some(is));
            }
            becomes.attributes.clone_from(to);
        }
        set.set(
            field::SIGNED,
            &mut becomes.signed,
            change.signed.as_ref(),
            |signed| signed.as_str().to_owned(),
        );
        let anyway = &mut becomes.answers_anyway;
        set.switch(field::ANSWERS_ANYWAY, anyway, change.answers_anyway);
        (becomes, changes)
    }

    /// That an app which is connected so can be taken for `others`.
    pub fn shares_id(
        &self,
        app: Mention<AppId>,
        others: Vec<SamlAppBefore>,
        set_up: Option<SamlSetUp>,
    ) -> Event {
        Event::SamlIdShared {
            app,
            saml_id: self.id.clone(),
            answers_to: self
                .addresses
                .iter()
                .map(|one| one.address.clone())
                .collect(),
            attributes: self.attributes.iter().map(SamlAttribute::shown).collect(),
            others,
            set_up: set_up.map(Box::new),
        }
    }

    /// Whether the app has this address, as the text it is.
    pub fn has_address(&self, address: &str) -> bool {
        self.addresses.iter().any(|one| one.address == address)
    }
}

/// The addresses, and what they are numbered.
fn both_of(addresses: &[SamlAddress]) -> [String; 2] {
    let text = addresses.iter().map(|one| one.address.clone());
    let number = |one: &SamlAddress| one.number.map_or("-".to_owned(), |n| n.to_string());
    let numbers = addresses.iter().map(number);
    [
        text.collect::<Vec<_>>().join(" "),
        numbers.collect::<Vec<_>>().join(" "),
    ]
}

impl SamlAttribute {
    pub fn shown(&self) -> String {
        format!("{}={}", self.name, self.from.as_str())
    }
}

/// Whether an app decides something else about people after an attribute was changed like this. By which it
/// gives rights only the app knows, so any that is new to it can be one, and so can any that is filled from
/// something else. One that is taken away can only have given rights if it had groups or roles.
pub(crate) fn decides_otherwise(change: &Change) -> bool {
    let source = change.from.rsplit_once('=').map(|(_, source)| source);
    let source = source.and_then(SamlSource::from_word);
    !change.to.is_empty() || matches!(source, None | Some(SamlSource::Groups | SamlSource::Roles))
}

/// An app that uses SAML, with the organization that it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlApp {
    pub app: Mention<AppId>,
    pub owner: OrganizationId,
    /// Counts the changes to the app and its connection.
    pub version: i64,
    pub connection: SamlConnection,
}

/// What an app was set up as when it was added, beside what [`Event::SamlIdShared`] says by itself. Whoever is
/// asked to allow it reads all of this, and their yes is to no other.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlSetUp {
    pub launch_address: Option<String>,
    pub needs_full_name: bool,
    /// Of the addresses, in their order.
    pub numbers: Vec<Option<u16>>,
    /// The fingerprints of the certificates that it signs its requests with.
    pub certificates: Vec<String>,
    pub checks_requests: bool,
    pub name_format: String,
    pub name_from: String,
    pub name_within: Option<String>,
    pub name_meant_for: Option<String>,
    pub signed: String,
    pub answers_anyway: bool,
}

impl SamlSetUp {
    pub fn of(new: &NewSamlApp) -> Self {
        // Each by its name, so that a setting which comes later cannot be left out here unseen. The ones
        // that are not taken stand in the event itself, or in the entry that the app was added, but for the name
        // of its template, which is no setting of the connection.
        let NewSamlApp {
            name: _,
            title: _,
            launch_address,
            needs_full_name,
            connection,
            another_account: _,
            template: _,
        } = new;
        let SamlConnection {
            id: _,
            addresses,
            certificates,
            checks_requests,
            naming,
            attributes: _,
            signed,
            answers_anyway,
        } = connection;
        let SamlNaming {
            format,
            from,
            within,
            meant_for,
        } = naming;
        let certificates = certificates.iter();
        Self {
            launch_address: launch_address.clone(),
            needs_full_name: *needs_full_name,
            numbers: addresses.iter().map(|one| one.number).collect(),
            certificates: certificates
                .map(|one| shown_fingerprint(&one.fingerprint))
                .collect(),
            checks_requests: *checks_requests,
            name_format: format.as_str().to_owned(),
            name_from: from.as_str().to_owned(),
            name_within: within.clone(),
            name_meant_for: meant_for.clone(),
            signed: signed.as_str().to_owned(),
            answers_anyway: *answers_anyway,
        }
    }
}

/// One to add.
#[derive(Clone, Debug)]
pub struct NewSamlApp {
    pub name: String,
    pub title: String,
    pub launch_address: Option<String>,
    pub needs_full_name: bool,
    pub connection: SamlConnection,
    /// Whether it is another account at the same service than every app with its id that there is or was, with
    /// people of its own. Until a person says so, all of them count as one app, and ask about each other's
    /// names. It is said of those and of the addresses that all of them have, so it is over when one gets
    /// another address, and says nothing of an app that comes later.
    pub another_account: bool,
    /// The name of the template that it was made from. It is told and never decides anything.
    pub template: Option<String>,
}

/// An app that somebody could take another one for: one that has or had its id, which to the real app is the
/// same one, or that has or had one of its addresses with another id. Also what an app was itself until it got
/// another id, when it was told of people by then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlAppBefore {
    #[serde(flatten)]
    pub app: Mention<AppId>,
    pub now: SamlAppNow,
    /// The id that it had, or has, of which the rest is said.
    pub saml_id: String,
    /// How many people it was told a name of.
    pub people: u32,
    /// What it was told last of people beside that, while it had the id, each as `name=source`.
    pub attributes: Vec<String>,
    /// Every address where it ever took answers while it had the id.
    pub addresses: Vec<String>,
    pub account: SamlAccount,
}

/// Whose people the names of two apps with one id are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SamlAccount {
    /// The same people's, since nobody said otherwise.
    Same,
    /// A person said that they are two accounts, or says so with this.
    Another,
    /// A person had said so, and one of the two gets an address of which it was not said.
    SameAgain,
    /// Nobody's of the other one, since the two have two ids. Only an app that does not look at whom an answer
    /// is for takes the one for the other.
    AnotherId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SamlAppNow {
    There,
    /// It is there and calls itself something else by now.
    AnotherId,
    Removed,
}

/// What a person is called at one app because they were called so there before Hallkeep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlPersonId {
    pub member: Named<MembershipId>,
    pub id: String,
}

/// Who was called at an app what somebody is to be called there now, when it was taken from them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlIdHolder {
    pub id: MembershipId,
    pub name: String,
    /// When they left the organization, if they are not in it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub left_at: Option<OffsetDateTime>,
    /// Where they had it last, by its title, if it was never at this app but at one of the same place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

/// An id at an app that belonged to somebody: whoever has it opens there what was theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlIdWas {
    pub app: Mention<AppId>,
    /// Who is to have it.
    pub member: MembershipId,
    pub id: String,
    /// Everybody who had it, the last one last. The same person can be among them.
    pub was: Vec<SamlIdHolder>,
    /// Who of them has it at another account of the service, so that whoever gives it has to say what becomes of
    /// that.
    pub there: Vec<SamlNameHeld>,
}

/// Somebody who has a name at another app with the same id, of which a person said that it is another account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlNameHeld {
    pub app: Mention<AppId>,
    pub person: Named<MembershipId>,
}

/// What becomes of the name that they have there. Nothing is taken for it that was not said: if both apps are one
/// account after all, two people of one name are one person there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SamlNameThere {
    /// Both have it, each at their own.
    Kept,
    /// They are no more called so there.
    GivenUp,
}

impl SamlNameThere {
    pub const ALL: [Self; 2] = [Self::Kept, Self::GivenUp];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Kept => "kept",
            Self::GivenUp => "given_up",
        }
    }
}

impl SamlPersonId {
    /// As it is written down. Whoever has none of their own is called nothing here.
    pub fn change(from: Option<String>, to: Option<&str>) -> Change {
        Change {
            field: "saml.person_id".to_owned(),
            from: from.unwrap_or_default(),
            to: to.unwrap_or_default().to_owned(),
        }
    }
}

/// Why something was not done with an app that uses SAML. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SamlFailure {
    /// The app does not use SAML.
    AnotherWay,
    /// Another app of the organization has the same id and one of these addresses, or this one has an address
    /// twice.
    AddressTaken,
    /// Somebody else is called so at the app, or could be, by what an app might take for the same letters.
    PersonIdTaken,
    /// Others were called so at the app before, or are at another account of the service, and whoever asks did not say
    /// that they know who, or what becomes of it there.
    PersonIdWas(Box<SamlIdWas>),
    /// The app was told this of somebody of another organization, whom nobody here can see. More is not said,
    /// to nobody, and nothing that is said back changes it. Whoever runs the app is told by it who signs in,
    /// so they learn nothing new. It is never said of what somebody elsewhere merely has.
    PersonIdElsewhere,
    /// The app gets no other id, since what an admin said of its people would come along: which ids they have
    /// there, or that it is another account.
    IdFixed,
    /// Nobody can be called so.
    PersonIdUnfit,
}

/// A sign-in that is to be answered.
#[derive(Clone, Copy, Debug)]
pub struct SamlOpening<'a> {
    /// What waited here while the person signed in, and the hash of the browser's cookie.
    pub answers: Option<(RequestId, [u8; 32])>,
    /// The id that the app gave its request. None for a sign-in that began here.
    pub request: Option<&'a str>,
    /// Where the answer goes, when the request said so.
    pub address: Option<&'a str>,
    /// What the person is shown if they are not let in, by which the log is found.
    pub reference: &'a str,
    /// Whether a page can ask them if an address is theirs.
    pub may_ask: bool,
    /// What the app asked for and does not get, for the log.
    pub not_kept: &'a [NotKept],
}

/// What came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SamlOpened {
    /// They are in, and it is in the log. All of this is from one moment.
    Opened(Box<SamlSignIn>),
    /// The session was over by then.
    SessionOver,
    /// It was answered already, or waited too long.
    RequestOver,
    /// The app's request was answered before. Somebody may have sent it again.
    SentAgain,
    /// The app does not use SAML any more, or not at this address.
    AddressGone,
    /// The app is to be told their address, and they have not said to the organization that the one which it
    /// shows is theirs, nor that they go on without it. They are to be asked.
    AddressNotSaid,
    /// They are to be called by their address, and have not shown that they have one, or not said to the
    /// organization that the one which it shows is theirs. Which of the two it is, is told to nobody.
    NoAddress,
    /// What they would be called at the app was somebody else's there. It is in the log for whoever can say
    /// that it is theirs now, and they are told only that somebody has to.
    AnothersName,
    /// What they came by was taken away meanwhile.
    Changed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlSignIn {
    pub app: SamlApp,
    pub profile: Profile,
    /// What the app is told that they are called.
    pub name: String,
    /// The sign-in to the app, by which the log is found.
    pub sign_in: Uuid,
}

/// What an app would be told of somebody who tries it, all of it from one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlWouldTell {
    pub profile: Profile,
    /// What they would be called there. None where they get an id of ours as they first come, or have no
    /// address to be called by.
    pub name: Option<String>,
    pub stop: Option<SamlStop>,
}

/// The apps that use SAML, as the store keeps them.
pub trait SamlApps: Storage {
    /// Those of this organization that call themselves so. Anybody can ask.
    fn saml_apps_called(
        &self,
        owner: OrganizationId,
        id: &str,
    ) -> impl Future<Output = Result<Vec<SamlApp>, Self::Error>> + Send;

    /// One by its id, if it is this organization's and uses SAML. Anybody can ask.
    fn saml_app_to_open(
        &self,
        owner: OrganizationId,
        app: AppId,
    ) -> impl Future<Output = Result<Option<SamlApp>, Self::Error>> + Send;

    fn saml_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<SamlApp, Self::Error>> + Send;

    /// With the organization's first key for SAML, if there is none yet. Otherwise `key` is dropped.
    fn add_saml_app(
        &self,
        by: &Acting,
        new: &NewSamlApp,
        key: &NewSamlKey,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<crate::Made<SamlApp>, Self::Error>> + Send;

    fn change_saml_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &SamlChange,
    ) -> impl Future<Output = Result<SamlApp, Self::Error>> + Send;

    /// What a change would bring with it. It is refused as the change itself is, and changes nothing.
    fn saml_would(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        change: &SamlChange,
    ) -> impl Future<Output = Result<SamlDoes, Self::Error>> + Send;

    /// The other apps here that call themselves the same now, each with whether a person said of the two that they
    /// are two accounts. None for an app that does not use SAML.
    fn saml_same_id(
        &self,
        by: &Acting,
        app: AppId,
    ) -> impl Future<Output = Result<Vec<(Mention<AppId>, bool)>, Self::Error>> + Send;

    /// Who is called at the app what they were called there before.
    fn saml_person_ids(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        page: Page<MembershipId>,
    ) -> impl Future<Output = Result<Listed<SamlPersonId>, Self::Error>> + Send;

    /// From now on the person is called this at the app, or again what everybody is called. `id` is one that
    /// `saml-sign-in` finds fit. When others were called so there before, whoever asks has to name all of them
    /// in `was`, also when one of them is the same person: whoever has it opens there what was theirs. When somebody
    /// has it at another account of the service, `there` says whether they keep it.
    fn set_saml_person_id(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        member: MembershipId,
        id: Option<&str>,
        was: &[MembershipId],
        there: Option<SamlNameThere>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Writes down that somebody could not open the app, since what it is told of them is longer than one takes.
    fn saml_answer_too_long(
        &self,
        granted: &Granted,
        reference: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Writes down that somebody who was let in opens the app, and says what it is to be told of them. Of any
    /// number of answers to one request, one is given.
    fn open_by_saml(
        &self,
        granted: Granted,
        opening: SamlOpening<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<SamlOpened, Self::Error>> + Send;

    /// What an app would be told of somebody by [`open_by_saml`](Self::open_by_saml) who comes `through` this
    /// organization, and who is a member of the one that the app belongs to as well.
    /// Nothing is written down, and they get no id. None if there is no such app any more. It names whose name
    /// they would have, so whoever asks has seen that they may know ([`decide_trying`](crate::decide_trying)).
    fn saml_would_tell(
        &self,
        person: PersonId,
        session: SessionId,
        owner: OrganizationId,
        app: AppId,
        through: OrganizationId,
    ) -> impl Future<Output = Result<Option<SamlWouldTell>, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refusal R44. An app at the server of another one is seen, however its address is written.
    #[test]
    fn one_server_has_many_addresses() {
        const NOTES: &str = "https://notes.example.com/saml";
        for other in [
            "https://notes.example.com/other",
            "https://notes.example.com",
            "https://NOTES.example.com/saml",
            "HTTPS://notes.example.com:443/saml",
            "http://notes.example.com/saml",
            "http://notes.example.com:80/saml",
            "https://notes.example.com./saml",
            "https://notes.example.com\\saml",
            "https://robin:x@notes.example.com/saml",
            "https://notes.example.com?acs=1",
            "https://notes.example.com#here",
            "https://%6eotes.example.com/saml",
            "https://\u{ff4e}otes.example.com/saml",
        ] {
            assert_eq!(saml_server(other), saml_server(NOTES), "{other}");
        }
        let four = saml_server("http://192.0.2.7:8000/saml");
        for same in [
            "192.0.519",
            "0xc0000207",
            "[::ffff:192.0.2.7]",
            "[::ffff:c000:207]",
        ] {
            assert_eq!(saml_server(&format!("http://{same}:8000/")), four, "{same}");
        }
        let own = [
            "localhost",
            "app.localhost",
            "127.0.0.1",
            "127.1",
            "0.0.0.0",
            "[::1]",
            "[::ffff:127.0.0.1]",
        ];
        let own = own.map(|host| saml_server(&format!("http://{host}:3000/saml")));
        assert_eq!(own, ["localhost:3000"; 7].map(str::to_owned));
        for another in [
            "https://notes.example.com:8443/saml",
            "https://other.example.com/saml",
            "https://example.com/notes.example.com",
            "https://notes.example.com@example.com/saml",
            "https://192.0.2.7/saml",
            "saml",
            "",
        ] {
            assert_ne!(saml_server(another), saml_server(NOTES), "{another}");
        }
    }

    #[test]
    fn one_place_is_written_in_many_ways() {
        const NOTES: &str = "https://notes.example.com/sso/saml";
        for same in [
            "https://notes.example.com/sso/saml/",
            "https://notes.example.com/sso/saml?x=1",
            "https://notes.example.com/sso/saml#here",
            "https://notes.example.com:443/sso/saml",
            "http://NOTES.example.com./SSO/Saml",
            "https://notes.example.com//sso//saml",
            "https://notes.example.com/sso/x/../saml",
            "https://notes.example.com/sso/x/%2e%2e/./saml",
            "https://notes.example.com/sso/s%61ml",
            "https://notes.example.com/sso/s%2561ml",
            "https://notes.example.com/sso%2Fsaml",
            "https://notes.example.com/sso%5Csaml",
            "https://notes.example.com\\sso\\saml",
            "https://notes.example.com/sso;x=1/saml;y",
            "https://notes.example.com/sso/saml%3By",
            "https://notes.example.com/sso/saml%20",
        ] {
            assert_eq!(saml_place(same), saml_place(NOTES), "{same}");
        }
        for another in [
            "https://notes.example.com/sso",
            "https://notes.example.com/saml",
            "https://notes.example.com/sso/saml/2",
            "https://notes.example.com/sso/sam+l",
            "https://notes.example.com/sso/saml&",
            "https://notes.example.com/sso/saml=1",
            "https://notes.example.com:8443/sso/saml",
            "https://other.example.com/sso/saml",
            "saml",
        ] {
            assert_ne!(saml_place(another), saml_place(NOTES), "{another}");
        }
    }

    fn connection() -> SamlConnection {
        SamlConnection {
            id: "https://wiki.example.com".to_owned(),
            addresses: vec![SamlAddress {
                address: "https://wiki.example.com/saml".to_owned(),
                number: None,
            }],
            certificates: Vec::new(),
            checks_requests: false,
            naming: SamlNaming {
                format: SamlNameFormat::Email,
                from: SamlNameFrom::Address,
                within: None,
                meant_for: None,
            },
            attributes: [
                ("name", SamlSource::Name),
                ("urn:a=b", SamlSource::Groups),
                ("mail", SamlSource::Address),
            ]
            .map(|(name, from)| SamlAttribute {
                name: name.to_owned(),
                from,
            })
            .to_vec(),
            signed: SamlSigned::Both,
            answers_anyway: false,
        }
    }

    fn told(changes: &[Change]) -> Vec<(&str, &str, &str)> {
        let each = changes.iter();
        each.map(|one| (one.field.as_str(), one.from.as_str(), one.to.as_str()))
            .collect()
    }

    #[test]
    fn a_word_stands_for_one_thing() {
        for one in SamlSource::ALL {
            assert_eq!(SamlSource::from_word(one.as_str()), Some(*one));
        }
        assert_eq!(SamlNameFrom::from_word("name"), None);
        assert_eq!(SamlNameFormat::from_word("Email"), None);
        assert_eq!(SamlSigned::from_word(""), None);
    }

    /// Whoever is asked for their word sees each setting, so none may change without one.
    #[test]
    fn each_setting_that_changes_is_told() {
        let was = connection();
        assert_eq!(was.changed(&SamlChange::default()), (was.clone(), vec![]));
        let same = SamlChange {
            another_account: false,
            id: Some(was.id.clone()),
            addresses: Some(was.addresses.clone()),
            certificates: Some(Vec::new()),
            checks_requests: Some(false),
            naming: Some(was.naming.clone()),
            attributes: Some(was.attributes.clone()),
            signed: Some(SamlSigned::Both),
            answers_anyway: Some(false),
        };
        assert_eq!(was.changed(&same), (was.clone(), vec![]));

        let [name, groups, _] = was.attributes.clone().try_into().unwrap();
        let becomes = SamlConnection {
            id: "wiki".to_owned(),
            addresses: vec![
                was.addresses[0].clone(),
                SamlAddress {
                    address: "https://two.example.com/saml".to_owned(),
                    number: Some(7),
                },
            ],
            certificates: vec![SamlCertificate {
                der: vec![1],
                fingerprint: [0xab; 32],
            }],
            checks_requests: true,
            naming: SamlNaming {
                format: SamlNameFormat::Persistent,
                from: SamlNameFrom::PermanentId,
                within: Some("T1".to_owned()),
                meant_for: Some("https://slack.com".to_owned()),
            },
            attributes: vec![
                name,
                SamlAttribute {
                    from: SamlSource::Roles,
                    ..groups
                },
                SamlAttribute {
                    name: "id".to_owned(),
                    from: SamlSource::PermanentId,
                },
            ],
            signed: SamlSigned::Assertion,
            answers_anyway: true,
        };
        let change = SamlChange {
            another_account: false,
            id: Some(becomes.id.clone()),
            addresses: Some(becomes.addresses.clone()),
            certificates: Some(becomes.certificates.clone()),
            checks_requests: Some(true),
            naming: Some(becomes.naming.clone()),
            attributes: Some(becomes.attributes.clone()),
            signed: Some(becomes.signed),
            answers_anyway: Some(true),
        };
        let (is, changes) = was.changed(&change);
        assert_eq!(is, becomes);
        let fingerprint = ["AB"; 32].join(":");
        let one = "https://wiki.example.com/saml";
        let both = format!("{one} https://two.example.com/saml");
        assert_eq!(
            told(&changes),
            [
                (field::ID, "https://wiki.example.com", "wiki"),
                (field::ADDRESSES, one, both.as_str()),
                (field::NUMBERS, "-", "- 7"),
                (field::CERTIFICATES, "", fingerprint.as_str()),
                (field::CHECKS_REQUESTS, "false", "true"),
                (field::NAME_FORMAT, "email", "persistent"),
                (field::NAME_FROM, "address", "permanent_id"),
                (field::NAME_WITHIN, "", "T1"),
                (field::NAME_MEANT_FOR, "", "https://slack.com"),
                (field::ATTRIBUTE, "urn:a=b=groups", "urn:a=b=roles"),
                (field::ATTRIBUTE, "", "id=permanent_id"),
                (field::ATTRIBUTE, "mail=address", ""),
                (field::SIGNED, "both", "assertion"),
                (field::ANSWERS_ANYWAY, "false", "true"),
            ]
        );
    }

    /// The order of the addresses says where an answer goes that nobody asked for.
    #[test]
    fn another_order_is_a_change() {
        let mut was = connection();
        was.addresses.push(SamlAddress {
            address: "https://two.example.com/saml".to_owned(),
            number: None,
        });
        let mut addresses = was.addresses.clone();
        addresses.reverse();
        let change = SamlChange {
            addresses: Some(addresses.clone()),
            ..SamlChange::default()
        };
        let (is, changes) = was.changed(&change);
        assert_eq!((is.addresses, changes.len()), (addresses, 1));
        // An attribute's place says nothing.
        let mut attributes = was.attributes.clone();
        attributes.reverse();
        let change = SamlChange {
            attributes: Some(attributes),
            ..SamlChange::default()
        };
        assert_eq!(was.changed(&change).1, []);
    }

    #[test]
    fn an_attribute_decides_what_somebody_may_do_unless_it_only_goes() {
        for (from, to, decides) in [
            ("", "groups=name", true),
            ("", "a=address", true),
            ("a=name", "a=address", true),
            ("a=name", "", false),
            ("a=permanent_id", "", false),
            ("a=groups", "", true),
            ("a=roles", "", true),
            // What cannot be read is taken for the worse.
            ("a=color", "", true),
            ("a", "", true),
        ] {
            let change = Change {
                field: field::ATTRIBUTE.to_owned(),
                from: from.to_owned(),
                to: to.to_owned(),
            };
            assert_eq!(decides_otherwise(&change), decides, "{from} {to}");
        }
    }
}
