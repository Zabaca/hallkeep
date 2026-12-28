//! Apps that sign people in with SAML: how each is set up, what people are called there, and what is kept of
//! a sign-in to one (ticket 32).
//!
//! An app tells people apart by what we call them, its name id. So whoever can change what somebody is called
//! can make them somebody else there, and no two people may have names that an app could take for one.

use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use url::{Host, Url};
use uuid::Uuid;

use crate::{
    Acting, AppId, Change, Granted, Listed, MembershipId, Mention, Named, NewSamlKey, NotKept,
    Once, OrganizationId, Page, Profile, REQUEST_LASTS, Ref, RequestId, Storage, manage::Setter,
    shown_fingerprint,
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
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

words!(
    /// What kind of name an app is told that it gets.
    SamlNameFormat {
        /// The app knows what to expect.
        Unspecified = "unspecified",
        Email = "email",
        /// It never changes and is never given to anybody else.
        Persistent = "persistent",
    }
);

words!(
    /// Where what people are called at an app comes from. For whoever has an id from elsewhere at the app, it
    /// is that one, whichever of these is set.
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

/// Where an app takes answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlAddress {
    pub address: String,
    /// What its metadata calls it by.
    pub number: Option<u16>,
}

/// The address as everybody writes it who means it, where that can be said. Two that a browser and a server
/// take for one have the same: in small letters up to the path, without the port that goes without saying, a
/// dot at the end of the host, a path that leads back, two strokes in a row, or a letter as its number.
///
/// Apps are answered at no other form ([`SamlFailure::AddressForm`]). Otherwise one could be put at the address
/// of another, and nobody would be asked because the two differ.
pub fn usual_form(address: &str) -> Option<String> {
    let mut url = Url::parse(address).ok()?;
    if let Some(Host::Domain(host)) = url.host() {
        let host = host.trim_end_matches('.').to_owned();
        url.set_host(Some(&host)).ok()?;
    }
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    url.set_fragment(None);
    let mut path = in_letters(url.path());
    while path.contains("//") {
        path = path.replace("//", "/");
    }
    url.set_path(&path);
    let query = url.query().map(in_letters);
    url.set_query(query.as_deref());
    Some(url.into())
}

/// Without a number for a letter that needs none, and the others in capitals.
fn in_letters(text: &str) -> String {
    let mut parts = text.split('%');
    let mut written = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let number = part.get(..2).zip(part.get(2..));
        let letter = number
            .and_then(|(number, rest)| Some((u8::from_str_radix(number, 16).ok()?, number, rest)));
        match letter {
            Some((letter, _, rest))
                if letter.is_ascii_alphanumeric() || b"-._~".contains(&letter) =>
            {
                written.push(char::from(letter));
                written.push_str(rest);
            }
            Some((_, number, rest)) => {
                written.push('%');
                written.push_str(&number.to_ascii_uppercase());
                written.push_str(rest);
            }
            None => {
                written.push('%');
                written.push_str(part);
            }
        }
    }
    written
}

/// One that an app signs its requests with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlCertificate {
    pub der: Vec<u8>,
    /// SHA-256 over it, by which people tell one from another.
    pub fingerprint: [u8; 32],
}

/// What an app is told of a person beside their name.
#[derive(Clone, Debug, PartialEq, Eq)]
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

    /// What nobody at the app is the same person without.
    pub const NAMES: [&str; 4] = [NAME_FORMAT, NAME_FROM, NAME_WITHIN, NAME_MEANT_FOR];
    /// What the app has to be told of, or it refuses everybody.
    pub const HELD: [&str; 4] = [ID, CERTIFICATES, CHECKS_REQUESTS, SIGNED];
}

impl SamlConnection {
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
        (becomes, changes)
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

/// One to add.
#[derive(Clone, Debug)]
pub struct NewSamlApp {
    pub name: String,
    pub title: String,
    pub launch_address: Option<String>,
    pub connection: SamlConnection,
    /// Whether it is another account at the same service than every app with its id that there is or was, with
    /// people of its own. Until a person says so, all of them count as one app, and ask about each other's
    /// names. It is said of those and of the addresses that all of them have, so it is over when one gets
    /// another address, and says nothing of an app that comes later.
    pub another_account: bool,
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
}

/// An id at an app that belonged to somebody: whoever has it opens there what was theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlIdWas {
    pub app: Mention<AppId>,
    /// Who is to have it.
    pub member: MembershipId,
    /// Everybody who had it, the last one last. The same person can be among them.
    pub was: Vec<SamlIdHolder>,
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
    /// One of the addresses can be written in another way, which is this one: see [`usual_form`]. None when it
    /// is no address.
    AddressForm(Option<String>),
    /// Somebody else is called so at the app, or could be, by what an app might take for the same letters.
    PersonIdTaken,
    /// Others were called so at the app before, and whoever asks did not say that they know who.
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

    /// Who is called at the app what they were called there before.
    fn saml_person_ids(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        page: Page<MembershipId>,
    ) -> impl Future<Output = Result<Listed<SamlPersonId>, Self::Error>> + Send;

    /// From now on the person is called this at the app, or again what everybody is called. `id` is one that
    /// `saml-sign-in` finds fit. When others were called so there before, whoever asks has to name all of them
    /// in `was`, also when one of them is the same person: whoever has it opens there what was theirs.
    fn set_saml_person_id(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        member: MembershipId,
        id: Option<&str>,
        was: &[MembershipId],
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
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refusal R44. Whatever leads to the same place is written in one way, and what is written so stays.
    #[test]
    fn an_address_has_one_form() {
        const USUAL: &str = "https://notes.example.com/saml";
        for other in [
            "https://NOTES.example.com/saml",
            "HTTPS://notes.example.com/saml",
            "https://notes.example.com:443/saml",
            "https://notes.example.com./saml",
            "https://NOTES.example.com.:443/saml",
            "https://notes.example.com/x/../saml",
            "https://notes.example.com/x/%2e%2E/saml",
            "https://notes.example.com/./saml",
            "https://notes.example.com//saml",
            "https://notes.example.com/%2e//./saml",
            "https://notes.example.com/s%61ml",
            "https://notes.example.com\\saml",
            "https://notes.example.com/sa\tml",
            "https:notes.example.com/saml",
            " https://notes.example.com/saml ",
            "https://robin@notes.example.com/saml",
            "https://robin:x@notes.example.com/saml",
            "https://notes.example.com/saml#here",
            "https://\u{ff4e}otes.example.com/saml",
        ] {
            assert_eq!(usual_form(other).as_deref(), Some(USUAL), "{other}");
        }
        for (other, usual) in [
            (
                "https://notes.example.com/a%2fb",
                "https://notes.example.com/a%2Fb",
            ),
            (
                "https://notes.example.com/?a=%41",
                "https://notes.example.com/?a=A",
            ),
            ("https://notes.example.com", "https://notes.example.com/"),
            ("https://0x7f.1/saml", "https://127.0.0.1/saml"),
            ("http://localhost:80/saml", "http://localhost/saml"),
        ] {
            assert_eq!(usual_form(other).as_deref(), Some(usual), "{other}");
        }
        for stays in [
            USUAL,
            "https://notes.example.com:8443/saml?a=1&b=%2F",
            "https://notes.example.com/a%252Fb/%25",
            "https://notes.example.com/SAML/",
            "https://[2001:db8::1]/saml",
            "https://xn--mller-kva.example/saml",
        ] {
            assert_eq!(usual_form(stays).as_deref(), Some(stays));
        }
        for none in ["", "saml", "/saml", "https://", "https://a b/"] {
            assert_eq!(usual_form(none), None, "{none}");
        }
    }

    proptest::proptest! {
        /// Whatever was written, its form has no other form.
        #[test]
        fn the_usual_form_of_an_address_is_its_own(rest in "[a-zA-Z0-9%./?#;:@\\\\ é-]{0,24}") {
            for address in [format!("https://notes.example.com/{rest}"), format!("https://{rest}")] {
                if let Some(usual) = usual_form(&address) {
                    proptest::prop_assert_eq!(usual_form(&usual), Some(usual));
                }
            }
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
