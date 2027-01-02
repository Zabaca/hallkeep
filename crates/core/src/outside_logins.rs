//! An organization's outside logins as an admin sets them up, tries them (ticket 44, part 1) and turns them off
//! or on (part 2b).
//!
//! Whoever tries one is signed in already, and coming back by it makes no session,
//! connects nobody and lets nobody join: [`BegunTry`] names who tried, and there is no way from it to a sign-in.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::looks_like::reads_as;
use crate::manage::Setter;
use crate::saml_keys::{SAML_KEY_TOLD_AHEAD, shown_fingerprint};
use crate::{
    Acting, Agent, AgentId, AppId, Change, Known, Made, Maker, MembershipId, Mention, Named, Once,
    OrganizationId, OutsideLoginId, PersonId, Storage,
};

/// How many an organization can have. A sign-in page with more buttons than this helps nobody.
pub const MOST_OUTSIDE_LOGINS: u32 = 20;

/// How long somebody has to come back. The crate for outside logins holds them to it as well.
pub const BEGUN_LASTS: Duration = Duration::minutes(10);

/// The claim by which Google says whose accounts it is that a company manages there.
pub const GOOGLE_COMPANY: &str = "hd";

/// Where the other server sends people back to. **Each login has its own,** by which one server is told from
/// another. `origin` is the installation's.
pub fn outside_returns_to(origin: &str, login: OutsideLoginId) -> String {
    format!("{origin}/outside/back/{login}")
}

/// What we are called at a server that speaks SAML, which is also where our metadata is. **No two logins share it:**
/// an answer that one server made for one organization would count at another that uses the same server.
pub fn outside_saml_id(origin: &str, login: OutsideLoginId) -> String {
    format!("{origin}/outside/saml/{login}")
}

/// Where such a server has the browser post its answer.
pub fn outside_saml_answers_at(origin: &str, login: OutsideLoginId) -> String {
    format!("{}/answer", outside_saml_id(origin, login))
}

/// The page on which an admin tries a login.
pub fn outside_tried_at(
    origin: &str,
    organization: OrganizationId,
    login: OutsideLoginId,
) -> String {
    format!("{origin}/outside/try/{organization}/{login}")
}

/// Which server says who somebody is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutsideKind {
    /// Any that speaks OpenID Connect, by its issuer, letter for letter.
    OpenId {
        issuer: String,
    },
    Google,
    GitHub,
    /// The organization's own, which speaks SAML.
    Saml(TheirSaml),
}

impl OutsideKind {
    /// The name it is stored and set by.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OpenId { .. } => "open_id",
            Self::Google => "google",
            Self::GitHub => "github",
            Self::Saml(_) => "saml",
        }
    }

    /// What the other server calls itself, where that is not known by the kind. One that speaks SAML often says it
    /// only once it knows us.
    pub fn issuer(&self) -> Option<&str> {
        match self {
            Self::OpenId { issuer } => Some(issuer),
            Self::Saml(server) => server.issuer.as_deref(),
            Self::Google | Self::GitHub => None,
        }
    }

    pub fn saml(&self) -> Option<&TheirSaml> {
        match self {
            Self::Saml(server) => Some(server),
            _ => None,
        }
    }

    /// What it is called on the button, where nobody says.
    pub fn usual_title(&self) -> &str {
        match self {
            Self::Google => "Google",
            Self::GitHub => "GitHub",
            Self::Saml(_) => "SAML",
            Self::OpenId { issuer } => host_in(issuer),
        }
    }

    /// Where it is, unless it is one of those that everybody knows by their name.
    pub fn host(&self) -> Option<&str> {
        match self {
            Self::Google | Self::GitHub => None,
            Self::OpenId { issuer } => Some(host_in(issuer)),
            Self::Saml(server) => server.sign_in.as_deref().map(host_in),
        }
    }

    /// Whether a login of this kind may be called so. **The names Google and GitHub are theirs alone:** somebody who
    /// reads one on a button believes it.
    fn may_be_called(&self, title: &str) -> bool {
        let known = [Self::Google, Self::GitHub];
        title == self.usual_title()
            || !known
                .iter()
                .any(|known| known != self && reads_as(title, known.usual_title()))
    }
}

/// The host in an address, which says where it leads. Of one that a browser reads as it is written.
pub fn host_in(address: &str) -> &str {
    let at = address.split_once("://").map_or(address, |(_, at)| at);
    // One of numbers with colons stands in brackets, and ends there.
    if at.starts_with('[') {
        return at.split_inclusive(']').next().unwrap_or(at);
    }
    at.split(['/', ':', '?', '#']).next().unwrap_or(at)
}

/// The most certificates that a login takes answers by. A server changes between two.
pub const MOST_THEIR_CERTIFICATES: usize = 10;

/// A server that speaks SAML, as far as an admin has said how it is reached and what it signs with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TheirSaml {
    /// What it calls itself, letter for letter. **It is set once,** since people are known by it.
    pub issuer: Option<String>,
    /// Where people sign in there.
    pub sign_in: Option<String>,
    pub sign_in_set_at: Option<OffsetDateTime>,
    /// **Whoever has the key to one of them comes in as anybody who is known by this login.**
    pub certificates: Vec<TheirCertificate>,
    /// The attributes that hold the address and the name of a person.
    pub address_in: Option<String>,
    pub name_in: Option<String>,
    pub history: Box<SamlHistory>,
}

/// What whoever turns it on is told beside what it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SamlHistory {
    pub sign_in_set_by: Option<WhoSet>,
    /// What shows whose the certificates are. None until it was tried as it is now.
    pub last_try: Option<LastTry>,
    /// Since when it is on, or was the last time.
    pub turned_on_at: Option<OffsetDateTime>,
    /// Who is named in it, with their address and what they were called lately.
    pub people: Vec<Known>,
}

/// Who put something there that sign-ins rest on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhoSet {
    pub by: Maker,
    /// Of an agent: who said yes to it, or otherwise whose key it had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_word_of: Option<Named<MembershipId>>,
}

impl WhoSet {
    pub fn people(&self) -> impl Iterator<Item = &Named<MembershipId>> {
        let by = match &self.by {
            Maker::Person(one) => Some(one),
            _ => None,
        };
        by.into_iter().chain(&self.on_word_of)
    }
}

/// Somebody went there and came back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastTry {
    pub by: Option<Named<MembershipId>>,
    pub what: SignedTry,
}

/// What came of a try, as far as whoever turns the login on has to know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignedTry {
    /// The fingerprint of the certificate that signed.
    pub with: [u8; 32],
    /// Whether the server calls people by their email address. It can go to somebody else one day, who then comes in as
    /// the person before them.
    pub name_is_address: bool,
}

/// One that the other server signs with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TheirCertificate {
    pub der: Vec<u8>,
    /// SHA-256 over all of it.
    pub fingerprint: [u8; 32],
    /// SHA-256 over its public key. Two certificates can have one key, and whoever has that one signs for both.
    pub key: [u8; 32],
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
    /// None until it is saved.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub added_at: Option<OffsetDateTime>,
    pub added_by: Option<WhoSet>,
    /// When an answer was last taken by it.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_signed_at: Option<OffsetDateTime>,
    /// In whose try that was. None for somebody who came to sign in.
    pub last_tried_by: Option<Named<MembershipId>>,
    /// Whether that shows that it is the server's: somebody came in by it, or whoever is an owner now tried it. An
    /// admin's own try shows nothing, since they may have put it there themselves.
    pub signs_people_in: bool,
    /// Somebody said in this organization that others may have its key, when a certificate with it was taken away at
    /// another login. False until it is saved, and of one that a file is written from.
    #[serde(default)]
    pub key_may_be_known: bool,
}

/// What to change of such a server. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TheirSamlChange {
    pub issuer: Option<String>,
    pub sign_in: Option<String>,
    /// All that it is to have. One that is there already stays as it was added.
    pub certificates: Option<Vec<TheirCertificate>>,
    /// Why it takes some away, which a login in use has to be told.
    pub taken_because: Option<TakenBecause>,
    pub address_in: Option<Option<String>>,
    pub name_in: Option<Option<String>>,
}

/// Why a certificate is taken away. **Nobody is told which of the two is usual,** since one signs nobody out and the
/// other one everybody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakenBecause {
    /// Their server signs with another one now.
    Replaced,
    /// Somebody else may have its key. So each certificate with that key goes, and whoever came in by the login does so
    /// again.
    KeyMayBeKnown,
}

impl TakenBecause {
    pub const ALL: [Self; 2] = [Self::Replaced, Self::KeyMayBeKnown];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Replaced => "replaced",
            Self::KeyMayBeKnown => "key_may_be_known",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == name)
    }
}

/// What a change names as it, in the log and wherever else it is told.
const SIGN_IN: &str = "sign_in_address";
const CERTIFICATES: &str = "certificates";
const TAKEN_BECAUSE: &str = "taken_because";
const SECRET: &str = "client_secret";

impl TheirSaml {
    fn apply(
        &mut self,
        change: &TheirSamlChange,
        is_in_use: bool,
        set: &mut Setter<'_>,
    ) -> Result<(), OutsideLoginFailure> {
        if self.issuer.is_some() && change.issuer.is_some() && self.issuer != change.issuer {
            return Err(OutsideLoginFailure::AnotherServer);
        }
        set.maybe("issuer", &mut self.issuer, &change.issuer.clone().map(Some));
        set.maybe(
            SIGN_IN,
            &mut self.sign_in,
            &change.sign_in.clone().map(Some),
        );
        let because = change.taken_because;
        let all = change.certificates.as_ref();
        let certificates = all.map(|all| self.with(all));
        let goes = |one: &&TheirCertificate| {
            let becomes = certificates.as_ref();
            becomes.is_some_and(|becomes| !is_in(becomes, one))
        };
        let gone: Vec<_> = self.certificates.iter().filter(goes).cloned().collect();
        let certificates = match (gone.is_empty(), because) {
            (true, Some(_)) => return Err(OutsideLoginFailure::NoneTaken),
            (false, None) if is_in_use => return Err(OutsideLoginFailure::TakenWhy),
            (false, Some(TakenBecause::KeyMayBeKnown)) => {
                let is_known = |one: &TheirCertificate| gone.iter().any(|gone| gone.key == one.key);
                let mut becomes = certificates.unwrap_or_default();
                let mut new = becomes.iter().filter(|one| one.added_at.is_none());
                if let Some(back) = new.find(|one| is_known(one)) {
                    return Err(OutsideLoginFailure::KeyComesBack(back.fingerprint));
                }
                becomes.retain(|one| !is_known(one));
                Some(becomes)
            }
            _ => certificates,
        };
        set.set(
            CERTIFICATES,
            &mut self.certificates,
            certificates.as_ref(),
            |all| fingerprints(all).join(", "),
        );
        if let Some(because) = because {
            // It is no setting: the log says once why they went.
            set.0.push(Change {
                field: TAKEN_BECAUSE.to_owned(),
                from: String::new(),
                to: because.as_str().to_owned(),
            });
        }
        set.maybe(
            "address_attribute",
            &mut self.address_in,
            &change.address_in,
        );
        set.maybe("name_attribute", &mut self.name_in, &change.name_in);
        Ok(())
    }

    /// Which of the two this change makes another: by whom an answer has to be signed, or where people sign in. By name,
    /// as a setting.
    pub fn believes_another(&self, change: &TheirSamlChange) -> Option<&'static str> {
        let is_another = |all: &Vec<TheirCertificate>| {
            let comes = all.iter().any(|one| !is_in(&self.certificates, one));
            comes || self.certificates.iter().any(|one| !is_in(all, one))
        };
        if change.certificates.as_ref().is_some_and(is_another) {
            Some(CERTIFICATES)
        } else if change.sign_in.is_some() && change.sign_in != self.sign_in {
            Some(SIGN_IN)
        } else {
            None
        }
    }

    /// Whoever set its address or a certificate, or said yes to that.
    pub fn names(&self) -> impl Iterator<Item = Uuid> {
        let each = self
            .certificates
            .iter()
            .filter_map(|one| one.added_by.as_ref());
        let all = each.chain(&self.history.sign_in_set_by);
        all.flat_map(WhoSet::people).map(|one| one.id.as_uuid())
    }

    /// What whoever turns it on is shown. None until all of it is there and it was tried.
    pub fn believes(&self, authorities: &[[u8; 32]]) -> Option<Believed> {
        let put = |by: &Option<WhoSet>, at: Option<OffsetDateTime>| {
            let at = at?;
            Some(Put {
                who: by.clone()?,
                at,
                is_new: self.is_new(at),
            })
        };
        let each = self.certificates.iter().map(|one| {
            Some(BelievedCertificate {
                fingerprint: shown_fingerprint(&one.fingerprint),
                ends_at: one.ends_at,
                put: put(&one.added_by, one.added_at)?,
                in_try: self.in_last_try(one)?,
                is_authority: authorities.contains(&one.fingerprint),
            })
        });
        Some(Believed {
            sign_in_address: self.sign_in.clone()?,
            sign_in: put(&self.history.sign_in_set_by, self.sign_in_set_at)?,
            names_are_addresses: self.names_are_addresses(),
            certificates: each.collect::<Option<_>>()?,
        })
    }

    /// Whether the last try shows that the server calls people by their email address.
    pub fn names_are_addresses(&self) -> bool {
        let last = self.history.last_try.as_ref();
        last.is_some_and(|last| last.what.name_is_address)
    }

    /// Whether it came since the login was last turned on. All of it did where that never was.
    pub fn is_new(&self, at: OffsetDateTime) -> bool {
        self.history.turned_on_at.is_none_or(|on| at > on)
    }

    /// What the last try shows of a certificate.
    pub fn in_last_try(&self, one: &TheirCertificate) -> Option<InTry> {
        let with = self.history.last_try.as_ref()?.what.with;
        let signed = self
            .certificates
            .iter()
            .find(|one| one.fingerprint == with)?;
        Some(if one.fingerprint == with {
            InTry::Signed
        } else if one.key == signed.key {
            InTry::SameKey
        } else {
            InTry::Nothing
        })
    }

    /// Those of which the last try shows nothing, and that nobody said are to stay. **When it last signed says nothing
    /// for a certificate:** whoever put a false one there can sign with it in a try of their own.
    pub fn not_kept(&self, kept: &[[u8; 32]]) -> Vec<&TheirCertificate> {
        let all = self.certificates.iter();
        all.filter(|one| self.in_last_try(one).is_none_or(|is| is == InTry::Nothing))
            .filter(|one| !kept.contains(&one.fingerprint))
            .collect()
    }

    /// Those that stay by the word of whoever turns it on.
    pub fn kept_by_word(&self) -> Vec<String> {
        fingerprints(self.not_kept(&[]))
    }

    /// The one that ends last, when that is as soon as our own is told of. It goes on counting after that day, so it is
    /// told of until there is another.
    pub fn ends_soon(&self, now: OffsetDateTime) -> Option<&TheirCertificate> {
        let last = self.certificates.iter().max_by_key(|one| one.ends_at);
        last.filter(|one| one.ends_at - now <= SAML_KEY_TOLD_AHEAD)
    }

    /// Whether these name one as known that is not there any more. Somebody took it away meanwhile, and nobody puts it
    /// back who did not know that.
    pub fn lacks(&self, all: &[TheirCertificate]) -> bool {
        let there = fingerprints(&self.certificates);
        all.iter()
            .filter(|one| one.added_at.is_some())
            .any(|one| !there.contains(&shown_fingerprint(&one.fingerprint)))
    }

    /// These and no others, each once. Those that are there already come first, as they are.
    fn with(&self, all: &[TheirCertificate]) -> Vec<TheirCertificate> {
        let stay = self.certificates.iter().filter(|one| is_in(all, one));
        let mut becomes: Vec<_> = stay.cloned().collect();
        for one in all {
            if !is_in(&becomes, one) {
                becomes.push(one.clone());
            }
        }
        becomes
    }
}

fn is_in(all: &[TheirCertificate], one: &TheirCertificate) -> bool {
    all.iter().any(|other| other.fingerprint == one.fingerprint)
}

fn fingerprints<'a>(all: impl IntoIterator<Item = &'a TheirCertificate>) -> Vec<String> {
    let each = all.into_iter();
    each.map(|one| shown_fingerprint(&one.fingerprint))
        .collect()
}

/// Whether one of these changes would let somebody come in as whoever is connected, or have them type their password
/// at another place. A certificate that goes lets nobody in.
pub fn could_bring_in_another(changes: &[Change]) -> bool {
    changes.iter().any(|one| match one.field.as_str() {
        SIGN_IN => true,
        CERTIFICATES => {
            let mut was = one.from.split(", ");
            one.to
                .split(", ")
                .any(|is| !is.is_empty() && !was.any(|was| was == is))
        }
        _ => false,
    })
}

pub fn takes_a_certificate(changes: &[Change]) -> bool {
    changes.iter().any(|one| one.field == TAKEN_BECAUSE)
}

/// Whether these take a certificate away since somebody else may have its key.
pub fn takes_a_known_key(changes: &[Change]) -> bool {
    let known = TakenBecause::KeyMayBeKnown.as_str();
    changes
        .iter()
        .any(|one| one.field == TAKEN_BECAUSE && one.to == known)
}

/// What a change does to a login by which people come in, or could since they are connected to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InUse {
    /// Somebody else can say who anybody is.
    BelievesAnother,
    /// Everybody who came in by it does so again.
    EndsWhatItProved,
    /// Whoever comes by it may come no more: by another secret, or without a certificate that signs.
    MayStop { by_owner: bool },
}

impl InUse {
    /// None for what does none of these, and where nobody is connected to a login that is off.
    pub fn of(changes: &[Change], set_up: &OutsideLoginNoted) -> Option<Self> {
        if !set_up.on && !set_up.connected {
            return None;
        }
        if could_bring_in_another(changes) {
            return Some(Self::BelievesAnother);
        }
        if takes_a_known_key(changes) {
            return Some(Self::EndsWhatItProved);
        }
        let has = |field: &str| changes.iter().any(|one| one.field == field);
        if set_up.on && has(SECRET) {
            return Some(Self::MayStop { by_owner: true });
        }
        has(CERTIFICATES).then_some(Self::MayStop { by_owner: false })
    }

    /// Whoever could say who somebody is reaches the owners too, so only they may.
    pub fn takes_an_owner(self) -> bool {
        matches!(
            self,
            Self::BelievesAnother | Self::MayStop { by_owner: true }
        )
    }
}

/// Whom a login brings in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LetsIn {
    /// People who are here already, or who were invited.
    #[default]
    HereOrInvited,
    /// Whoever comes by it, also somebody that nobody here has heard of.
    Everybody,
}

impl LetsIn {
    pub const ALL: [Self; 2] = [Self::HereOrInvited, Self::Everybody];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::HereOrInvited => "here_or_invited",
            Self::Everybody => "everybody",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == name)
    }
}

/// A claim that the other server has to have signed, with this text, or nobody comes in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlyIf {
    pub claim: String,
    pub is: String,
}

impl OnlyIf {
    pub fn in_a_line(&self) -> String {
        format!("{}: {}", self.claim, self.is)
    }
}

/// A login as it is set up. Its secret is not among this, only that there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideLoginSettings {
    pub id: OutsideLoginId,
    pub kind: OutsideKind,
    /// What it is called on the button.
    pub title: String,
    /// None until the other server has given one out.
    pub client_id: Option<String>,
    pub has_secret: bool,
    pub only: Option<OnlyIf>,
    pub lets_in: LetsIn,
    /// Whether people come in by it.
    pub on: bool,
    /// The apps to whose customers it is open, oldest first.
    pub customers_of: Vec<Mention<AppId>>,
    /// When somebody went there and came back with all of it as it is now.
    pub tried_at: Option<OffsetDateTime>,
    pub version: i64,
    pub created_at: OffsetDateTime,
}

/// How a login is set up, as the log keeps it. Its title says nothing: whoever adds one makes it up, and once the login is
/// removed the log is all that is left of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideLoginNoted {
    /// By the name it is set by.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// The claim that it is narrowed by, with what it has to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<String>,
    pub lets_in: String,
    /// Of a server that speaks SAML, where it has people sign in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in_address: Option<String>,
    /// Of the same, the fingerprint of each certificate that answers are taken by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub certificates: Vec<String>,
    /// Those of them of which somebody said before that others may have the key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub key_may_be_known: Vec<String>,
    /// Whether people came in by it when this was done.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
    /// Whether somebody was connected to one by SAML that was off when it was changed, or an agent that it let in went
    /// on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub connected: bool,
    /// Whether none of the certificates that stayed when others went had ever signed anything.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub none_signed: bool,
    /// The apps to whose customers it was open, as they were called.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub customers_of: Vec<String>,
}

impl OutsideLoginNoted {
    /// The same after a change.
    pub fn after(login: &OutsideLoginSettings, changes: &[Change], is_connected: bool) -> Self {
        let signed = |server: &TheirSaml| {
            let mut all = server.certificates.iter();
            all.any(|one| one.last_signed_at.is_some())
        };
        Self {
            connected: is_connected && !login.on,
            none_signed: takes_a_certificate(changes) && !login.kind.saml().is_some_and(signed),
            ..login.into()
        }
    }
}

impl From<&OutsideLoginSettings> for OutsideLoginNoted {
    fn from(login: &OutsideLoginSettings) -> Self {
        let saml = login.kind.saml();
        Self {
            kind: login.kind.as_str().to_owned(),
            issuer: login.kind.issuer().map(str::to_owned),
            sign_in_address: saml.and_then(|server| server.sign_in.clone()),
            certificates: saml.map_or_else(Vec::new, |server| fingerprints(&server.certificates)),
            key_may_be_known: saml.map_or_else(Vec::new, |server| {
                let known = server
                    .certificates
                    .iter()
                    .filter(|one| one.key_may_be_known);
                fingerprints(known)
            }),
            client_id: login.client_id.clone(),
            only: login.only.as_ref().map(OnlyIf::in_a_line),
            lets_in: login.lets_in.as_str().to_owned(),
            on: login.on,
            connected: false,
            none_signed: false,
            customers_of: login
                .customers_of
                .iter()
                .map(|app| app.title.clone())
                .collect(),
        }
    }
}

/// The secret of a login, sealed with the key ring.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedOutsideSecret(pub Vec<u8>);

impl fmt::Debug for SealedOutsideSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SealedOutsideSecret")
    }
}

/// What to change of a login. What is None stays as it is. **The server is not among it:** another one has
/// other people, so it is another login.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutsideLoginChange {
    pub title: Option<String>,
    pub client_id: Option<String>,
    pub secret: Option<SealedOutsideSecret>,
    /// `Some(None)` takes the condition away.
    pub only: Option<Option<OnlyIf>>,
    pub lets_in: Option<LetsIn>,
    /// Of a server that speaks SAML alone.
    pub saml: TheirSamlChange,
}

/// A new login, with the id that its secret is sealed for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewOutsideLogin {
    pub id: OutsideLoginId,
    pub kind: OutsideKind,
    pub set: OutsideLoginChange,
}

impl OutsideLoginSettings {
    /// One that nothing is known of yet but which server it is.
    pub fn new(id: OutsideLoginId, kind: OutsideKind, now: OffsetDateTime) -> Self {
        Self {
            title: kind.usual_title().to_owned(),
            id,
            kind,
            client_id: None,
            has_secret: false,
            only: None,
            lets_in: LetsIn::default(),
            on: false,
            customers_of: Vec::new(),
            tried_at: None,
            version: 0,
            created_at: now,
        }
    }

    /// Makes the change of one that nobody is connected to, and gives each setting that differs from what it was.
    pub fn apply(
        &mut self,
        change: &OutsideLoginChange,
    ) -> Result<Vec<Change>, OutsideLoginFailure> {
        self.apply_in_use(change, false)
    }

    /// The same, where it may be that somebody is connected.
    pub fn apply_in_use(
        &mut self,
        change: &OutsideLoginChange,
        is_connected: bool,
    ) -> Result<Vec<Change>, OutsideLoginFailure> {
        let is_saml = self.kind.saml().is_some();
        let has_client = change.client_id.is_some() || change.secret.is_some();
        if is_saml && has_client || !is_saml && change.saml != TheirSamlChange::default() {
            return Err(OutsideLoginFailure::OfAnotherKind);
        }
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text("title", &mut self.title, &change.title);
        if change.title.is_some() && !self.kind.may_be_called(&self.title) {
            return Err(OutsideLoginFailure::NameOfAnother);
        }
        // Some servers call the same person otherwise for each client. So whoever was ended would come as somebody that
        // nobody knows, and everybody who comes is let in only once somebody has said so again.
        let is_another = change.client_id.is_some()
            && self.client_id.is_some()
            && self.client_id != change.client_id
            && matches!(self.kind, OutsideKind::OpenId { .. });
        let lets_in = change
            .lets_in
            .or(is_another.then_some(LetsIn::HereOrInvited));
        if let OutsideKind::Saml(server) = &mut self.kind {
            server.apply(&change.saml, self.on || is_connected, &mut set)?;
            if self.on && server.certificates.is_empty() {
                return Err(OutsideLoginFailure::LastCertificate);
            }
        }
        let client_id = change.client_id.clone().map(Some);
        set.maybe("client_id", &mut self.client_id, &client_id);
        set.set("only", &mut self.only, change.only.as_ref(), |only| {
            let only = only.as_ref();
            only.map_or_else(String::new, OnlyIf::in_a_line)
        });
        set.set("lets_in", &mut self.lets_in, lets_in.as_ref(), |who| {
            who.as_str().to_owned()
        });
        // What else there is says who may come. By another secret the same server knows us, and one that speaks SAML has
        // other certificates every few years: that cannot wait until nobody comes.
        let waits = |one: &Change| ["client_id", "only", "lets_in"].contains(&one.field.as_str());
        if self.on && changes.iter().any(waits) {
            return Err(OutsideLoginFailure::IsOn);
        }
        if change.secret.is_some() {
            // What it is does not go into a log, only that it was given.
            changes.push(Change {
                field: SECRET.to_owned(),
                from: String::new(),
                to: "given".to_owned(),
            });
            self.has_secret = true;
        }
        let fits = match (&self.kind, &self.only) {
            (OutsideKind::GitHub | OutsideKind::Saml(_), Some(_)) => false,
            (OutsideKind::Google, Some(only)) => only.claim == GOOGLE_COMPANY,
            _ => true,
        };
        if !fits {
            return Err(OutsideLoginFailure::CannotNarrow);
        }
        if self.lets_in == LetsIn::Everybody && !self.is_somebodys() {
            return Err(OutsideLoginFailure::OpenToTheWorld);
        }
        Ok(changes)
    }

    /// Why it cannot be turned on as it is, whoever wants it. Its title may be from before there was a rule for it.
    pub fn keeps_off(&self) -> Option<OutsideLoginFailure> {
        if !self.kind.may_be_called(&self.title) {
            Some(OutsideLoginFailure::NameOfAnother)
        } else if self.tried_at.is_none() || !self.has_what_it_takes() {
            Some(OutsideLoginFailure::NotTried)
        } else {
            None
        }
    }

    fn has_what_it_takes(&self) -> bool {
        match self.kind.saml() {
            None => self.client_id.is_some() && self.has_secret,
            Some(server) => {
                let is_there = server.issuer.is_some() && server.sign_in.is_some();
                is_there && server.history.last_try.is_some()
            }
        }
    }

    /// Whether only the people of somebody in particular can come by it. Anybody can have an account at Google or
    /// GitHub. Another server is one that the organization chose, and answers for.
    fn is_somebodys(&self) -> bool {
        let is_chosen = matches!(self.kind, OutsideKind::OpenId { .. } | OutsideKind::Saml(_));
        is_chosen || self.only.is_some()
    }
}

/// Why something was not done with an outside login. Its words are in `api`'s module of the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutsideLoginFailure {
    /// It has no such login, or no more.
    NotThere,
    /// There are [`MOST_OUTSIDE_LOGINS`].
    TooMany,
    /// "Everybody who comes by it" would be everybody there is.
    OpenToTheWorld,
    /// GitHub signs nothing that could be asked for, Google only whose accounts it is, and whoever has SAML has a
    /// server of their own.
    CannotNarrow,
    /// It would be called as Google or GitHub is, and leads somewhere else.
    NameOfAnother,
    /// Only a server that speaks SAML has certificates here, and it alone has no client ID and no secret.
    OfAnotherKind,
    /// What a server calls itself was said once. Another one has other people, so it is another login.
    AnotherServer,
    /// Another login of the organization leads to this server by SAML already.
    SameServer,
    /// People come in by it, so it is turned off before it is changed who may.
    IsOn,
    /// The member has no such account, or no more.
    NoSuchAccount,
    /// Somebody's own is theirs to take off, on their own page.
    OwnAccount,
    /// Only an owner turns one on, gives one that is on another secret, or says by which certificate and at which address
    /// a server is believed that somebody is connected to.
    ByOwner,
    /// Nobody went there and came back with all of it as it is now.
    NotTried,
    /// The sign-in rules ask for a second step, which nobody is asked for who comes by it.
    SecondStep,
    /// A certificate is taken away from a login in use, and nobody says why.
    TakenWhy,
    /// It says why, and takes none away.
    NoneTaken,
    /// Another certificate is to come with the key that somebody else may have.
    KeyComesBack([u8; 32]),
    /// It is on, and would take no answers any more.
    LastCertificate,
    /// Without it no owner could come in any more.
    NoOwnerLeft,
    /// Its address was typed, so it is not opened to the customers of an app: whoever runs that server could come in
    /// as anybody there.
    NotForCustomers,
    /// Nobody has tried yet what its server does with a code that was given out for another address.
    KindNotTried,
    /// It is off, and opened to nobody before it is on.
    IsOff,
    /// It is open to the customers of an app. What their people connected would go with it.
    IsOpen,
    /// Whoever turns it on has not tried it themselves, or no owner has of those who could say yes.
    TriedByAnother,
    /// It has certificates that did not sign the last try, and nobody said that they are to stay.
    NotKept,
    /// The server calls people by their email address, and nobody said that they know what that means.
    NamesAreAddresses,
    /// Its certificates change while it is on, and nobody said which version of it was read.
    VersionWanted,
    /// People come in by it, or are connected to it, and a file would say anew whom it believes.
    NotByFile,
}

/// What an outside login let in and what rests on it, in counts. **Of nobody it says by name what else they have to
/// sign in with:** that is theirs (ticket 24).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideLetIn {
    /// Who has connected an account to come in by it, and belongs to the organization.
    pub people: u64,
    /// Of them, who joined or came back within [`crate::JOINED_LATELY`]. They are in none of the two below.
    pub joined_lately: u64,
    /// Of the others, who have not said here that their address is theirs. They are in none of the two below.
    pub address_not_said: u64,
    /// Who has to set something up first once it is off.
    pub sets_up: u64,
    /// Who has nothing left that lets them in once it is off.
    pub no_way: u64,
    /// The agents of which a key was made by somebody who had come by it, or with such a key, and that go on.
    pub agents: u64,
}

/// What whoever says yes to an agent reads before a login is on. The log has who did what by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideBefore {
    /// Who last changed what counts of it. None where the log goes back no further.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_up_by: Option<Maker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tried_by: Option<Maker>,
    #[serde(with = "time::serde::rfc3339")]
    pub tried_at: OffsetDateTime,
    /// The owners who are connected to it from before, as [`OutsideLetIn`] counts people. None for whoever may not
    /// read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owners: Option<OutsideLetIn>,
    /// Of a login by SAML.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub believes: Option<Believed>,
    /// Who reads this, and is "you" in it.
    #[serde(skip)]
    pub reader: Option<MembershipId>,
}

/// What a login by SAML believes, with who put it there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Believed {
    /// Where people sign in there.
    pub sign_in_address: String,
    pub sign_in: Put,
    /// Whether the server calls people by their email address: see [`SignedTry`].
    pub names_are_addresses: bool,
    pub certificates: Vec<BelievedCertificate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Put {
    pub who: WhoSet,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Since the login was last turned on, or that never was.
    pub is_new: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BelievedCertificate {
    pub fingerprint: String,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
    pub put: Put,
    pub in_try: InTry,
    /// It says that it may sign other certificates.
    pub is_authority: bool,
}

/// What a try shows of a certificate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InTry {
    Signed,
    /// Another one with its key did.
    SameKey,
    Nothing,
}

impl Believed {
    pub fn people(&self) -> impl Iterator<Item = &Named<MembershipId>> {
        let each = self.certificates.iter().map(|one| &one.put);
        each.chain([&self.sign_in]).flat_map(|put| put.who.people())
    }
}

/// How whoever turns a login on has read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnOnOutside {
    pub version: i64,
    /// The certificates that stay though they did not sign the last try, by their fingerprints.
    pub kept: Vec<[u8; 32]>,
    /// They know that the server calls people by their email address: see [`SignedTry`].
    pub names_are_addresses: bool,
    /// Those that say that they may sign others, which the store does not read.
    pub authorities: Vec<[u8; 32]>,
}

impl TurnOnOutside {
    pub fn at(version: i64) -> Self {
        Self {
            version,
            ..Self::default()
        }
    }
}

/// The same with whom and which. As many as [`MOST_SHOWN`] of each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhoCameBy {
    pub counts: OutsideLetIn,
    /// Who is connected and since when, the newest first.
    pub people: Vec<(Named<MembershipId>, OffsetDateTime)>,
    /// Each with all that ends when it does, the newest first.
    pub agents: Vec<Agent>,
}

/// How many people and how many agents are named of those that a login let in. The counts are of all.
pub const MOST_SHOWN: u16 = 100;

/// What it takes to send somebody there and to believe them when they are back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideLoginToTry {
    pub settings: OutsideLoginSettings,
    pub secret: Option<SealedOutsideSecret>,
}

/// Somebody who is signed in, and was sent to an outside login to try it.
#[derive(Clone, PartialEq, Eq)]
pub struct BegunTry {
    /// What the sealed part is sealed for.
    pub id: Uuid,
    /// The SHA-256 of the `state` that comes back.
    pub state: [u8; 32],
    pub organization: OrganizationId,
    pub login: OutsideLoginId,
    /// As the login was then.
    pub version: i64,
    pub person: PersonId,
    pub sealed: Vec<u8>,
}

impl fmt::Debug for BegunTry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BegunTry of {}", self.login)
    }
}

/// An account at another server that somebody here is known by, and whoever may change the organization reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberAccount {
    pub id: Uuid,
    /// None once they took it off, or the login was removed. It lets nobody in then, and nobody else can connect it.
    pub login: Option<Named<OutsideLoginId>>,
    /// It has no login because that was removed, and not because they took it off.
    pub login_removed: bool,
    pub issuer: String,
    pub address: Option<String>,
    pub connected_at: OffsetDateTime,
}

/// An organization's outside logins, as the store keeps them. All of it takes the right to change the
/// organization, but for reading the settings.
pub trait OutsideLogins: Storage {
    /// Oldest first.
    fn outside_logins(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<Vec<OutsideLoginSettings>, Self::Error>> + Send;

    /// Which of these keys somebody here said that others may have: no login takes a certificate with one anew.
    fn known_keys(
        &self,
        by: &Acting,
        keys: Vec<[u8; 32]>,
    ) -> impl Future<Output = Result<Vec<[u8; 32]>, Self::Error>> + Send;

    /// Makes one that is turned off.
    fn add_outside_login(
        &self,
        by: &Acting,
        new: &NewOutsideLogin,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<OutsideLoginSettings>, Self::Error>> + Send;

    /// `version` is the one that the change was made for: without it, any will do.
    fn change_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        version: Option<i64>,
        change: &OutsideLoginChange,
    ) -> impl Future<Output = Result<OutsideLoginSettings, Self::Error>> + Send;

    fn remove_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        version: Option<i64>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Turns one on, and has the sign-in rules take it. It takes an owner, whoever asked for it, who answers for the
    /// version that they read. One that is on already stays so.
    fn turn_on_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        read: &TurnOnOutside,
    ) -> impl Future<Output = Result<OutsideLoginSettings, Self::Error>> + Send;

    /// Turns one off, and ends these agents in the same step. What it proved counts for nothing from then on. One
    /// that is off already stays so, and the agents end all the same.
    fn turn_off_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        end: &[AgentId],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<OutsideLoginSettings, Self::Error>> + Send;

    /// Who last changed what counts of a login, and who tried it since, as far as the audit log goes back. It takes
    /// the right to read that log.
    fn who_set_up_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
    ) -> impl Future<Output = Result<(Option<Maker>, Option<Maker>), Self::Error>> + Send;

    /// What a login let in, while it is on and after it.
    fn who_came_by(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<WhoCameBy, Self::Error>> + Send;

    /// The accounts of somebody who belongs here, also those that are taken off.
    fn outside_accounts_of(
        &self,
        by: &Acting,
        member: MembershipId,
    ) -> impl Future<Output = Result<Vec<MemberAccount>, Self::Error>> + Send;

    /// For one that was somebody else's all along. It belongs to nobody from then on, and whoever signed in by it
    /// as this person is out. Only of somebody who belongs here: of whoever was ended it stays, or they would come
    /// back as somebody new.
    fn remove_outside_account(
        &self,
        by: &Acting,
        member: MembershipId,
        account: Uuid,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<MemberAccount, Self::Error>> + Send;

    /// The login with its secret, for somebody who may change it.
    fn outside_login_to_try(
        &self,
        by: &Acting,
        login: OutsideLoginId,
    ) -> impl Future<Output = Result<OutsideLoginToTry, Self::Error>> + Send;

    /// Keeps a try for [`BEGUN_LASTS`].
    fn begin_outside_try(
        &self,
        begun: &BegunTry,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Writes down that a try went well, and what came of it where the other server signed. False
    /// when the login was changed on the way: then it was another one that was tried.
    fn outside_login_tried(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        version: i64,
        what: Option<SignedTry>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever looks at it alone knows which server it is.
    #[test]
    fn the_host_in_an_address_is_whole() {
        for (address, host) in [
            ("https://sso.northwind.example/in", "sso.northwind.example"),
            (
                "https://evil.example:8443?sso.northwind.example",
                "evil.example",
            ),
            (
                "https://evil.example/https://sso.northwind.example",
                "evil.example",
            ),
            ("https://203.0.113.7/in", "203.0.113.7"),
            ("https://[2001:db8::1]/in", "[2001:db8::1]"),
            ("https://[2001:db8::1]:8443/in", "[2001:db8::1]"),
        ] {
            assert_eq!(host_in(address), host);
        }
    }

    fn login(kind: OutsideKind) -> OutsideLoginSettings {
        OutsideLoginSettings::new(OutsideLoginId::new(), kind, OffsetDateTime::UNIX_EPOCH)
    }

    fn other() -> OutsideKind {
        OutsideKind::OpenId {
            issuer: "https://login.example.com:8443/realms/northwind".to_owned(),
        }
    }

    fn only(claim: &str) -> Option<Option<OnlyIf>> {
        Some(Some(OnlyIf {
            claim: claim.to_owned(),
            is: "northwind.example".to_owned(),
        }))
    }

    #[test]
    fn a_new_login_is_called_after_its_server_and_lets_nobody_new_in() {
        for (kind, title) in [
            (OutsideKind::Google, "Google"),
            (OutsideKind::GitHub, "GitHub"),
            (other(), "login.example.com"),
        ] {
            let login = login(kind);
            assert_eq!(
                (login.title.as_str(), login.lets_in),
                (title, LetsIn::HereOrInvited)
            );
            assert!(login.tried_at.is_none() && !login.has_secret);
        }
    }

    /// What changes who is believed waits until the login is off. Its title and its secret do not.
    #[test]
    fn of_one_that_is_on_only_the_title_and_the_secret_change() {
        let secret = Some(SealedOutsideSecret(b"new".to_vec()));
        let none = OutsideLoginChange::default;
        let is_on = Err(OutsideLoginFailure::IsOn);
        for (change, expected) in [
            (
                OutsideLoginChange {
                    title: Some("Work".to_owned()),
                    ..none()
                },
                Ok(1),
            ),
            (OutsideLoginChange { secret, ..none() }, Ok(1)),
            (
                OutsideLoginChange {
                    client_id: Some("another".to_owned()),
                    ..none()
                },
                is_on,
            ),
            (
                OutsideLoginChange {
                    only: only("team"),
                    ..none()
                },
                is_on,
            ),
            (
                OutsideLoginChange {
                    lets_in: Some(LetsIn::Everybody),
                    ..none()
                },
                is_on,
            ),
        ] {
            let mut login = OutsideLoginSettings {
                on: true,
                ..login(other())
            };
            let changed = login.apply(&change).map(|changes| changes.len());
            assert_eq!(changed, expected, "{change:?}");
        }
    }

    /// Refusal R69: one that is taken away from a login in use goes with a word of why, and by that word alone go those
    /// that have its key.
    #[test]
    fn a_certificate_goes_from_a_login_in_use_with_a_word_of_why() {
        use OutsideLoginFailure::{KeyComesBack, LastCertificate, NoneTaken, TakenWhy};
        use TakenBecause::{KeyMayBeKnown, Replaced};
        let there = |of: u8, key: u8, signed: bool| TheirCertificate {
            added_at: Some(OffsetDateTime::UNIX_EPOCH),
            last_signed_at: signed.then_some(OffsetDateTime::UNIX_EPOCH),
            ..certificate(of, key)
        };
        let [one, twin, two] = [there(1, 1, true), there(2, 1, false), there(3, 3, false)];
        let all = [&one, &twin, &two].map(Clone::clone).to_vec();
        let (new, same_key) = (certificate(4, 4), certificate(5, 1));
        for (then, because, expected) in [
            (vec![&twin, &two], None, Err(TakenWhy)),
            (vec![], None, Err(TakenWhy)),
            (vec![&twin, &two, &new], None, Err(TakenWhy)),
            (vec![&twin, &two], Some(Replaced), Ok(vec![2, 3])),
            // Its twin goes with it, whether it is named or not.
            (vec![&twin, &two], Some(KeyMayBeKnown), Ok(vec![3])),
            (vec![&two], Some(KeyMayBeKnown), Ok(vec![3])),
            (
                vec![&two, &same_key],
                Some(KeyMayBeKnown),
                Err(KeyComesBack([5; 32])),
            ),
            (vec![&two, &same_key], Some(Replaced), Ok(vec![3, 5])),
            (vec![&new], Some(KeyMayBeKnown), Ok(vec![4])),
            (vec![], Some(Replaced), Err(LastCertificate)),
            (vec![&twin], Some(KeyMayBeKnown), Err(LastCertificate)),
            (vec![&one, &twin, &two, &new], None, Ok(vec![1, 2, 3, 4])),
            (vec![&one, &twin, &two], Some(Replaced), Err(NoneTaken)),
            (
                vec![&one, &twin, &two, &new],
                Some(KeyMayBeKnown),
                Err(NoneTaken),
            ),
        ] {
            let mut login = OutsideLoginSettings {
                on: true,
                ..login(OutsideKind::Saml(TheirSaml {
                    certificates: all.clone(),
                    ..TheirSaml::default()
                }))
            };
            let change = by_saml(TheirSamlChange {
                certificates: Some(then.into_iter().cloned().collect()),
                taken_because: because,
                ..TheirSamlChange::default()
            });
            let of_one_that_is_off = |is_connected| {
                let mut login = OutsideLoginSettings {
                    on: false,
                    ..login.clone()
                };
                login.apply_in_use(&change, is_connected).map(|_| {
                    let left = &login.kind.saml().unwrap().certificates;
                    left.iter().map(|one| one.der[0]).collect::<Vec<_>>()
                })
            };
            // Whoever is connected comes in by it once it is on again. Only the last one may go, since it is off.
            let connected = of_one_that_is_off(true);
            match expected {
                Err(LastCertificate) => assert_eq!(connected, Ok(Vec::new())),
                _ => assert_eq!(connected, expected, "{change:?}"),
            }
            if because.is_none() {
                assert!(of_one_that_is_off(false).is_ok(), "{change:?}");
            }
            let changed = login.apply(&change);
            let is = login.kind.saml().unwrap().certificates.iter();
            let is = is.map(|one| one.der[0]).collect::<Vec<_>>();
            assert_eq!(changed.clone().map(|_| is.clone()), expected, "{change:?}");
            let Ok(changes) = changed else { continue };
            assert_eq!(takes_a_known_key(&changes), because == Some(KeyMayBeKnown));
            let is_new = is.iter().any(|one| *one > 3);
            assert_eq!(could_bring_in_another(&changes), is_new, "{changes:?}");
            let noted = OutsideLoginNoted::after(&login, &changes, true);
            assert!(!noted.connected);
            assert_eq!(noted.none_signed, because.is_some());
        }
    }

    #[test]
    fn a_certificate_is_told_of_before_it_ends_until_there_is_another() {
        let end = OffsetDateTime::UNIX_EPOCH + Duration::days(1000);
        let ends = |of: u8, ends_at| TheirCertificate {
            ends_at,
            ..certificate(of, of)
        };
        let with = |certificates: &[&TheirCertificate]| TheirSaml {
            certificates: certificates.iter().copied().cloned().collect(),
            ..TheirSaml::default()
        };
        let [one, next] = [ends(1, end), ends(2, end + Duration::days(900))];
        let first = end - SAML_KEY_TOLD_AHEAD;
        let alone = with(&[&one]);
        assert_eq!(alone.ends_soon(first - Duration::SECOND), None);
        for now in [first, end, end + Duration::days(300)] {
            assert_eq!(alone.ends_soon(now), Some(&one));
            assert_eq!(with(&[&next, &one]).ends_soon(now), None);
        }
        assert_eq!(with(&[]).ends_soon(end), None);
    }

    /// Refusal R69: who may do what to a login by which people come in, or by which somebody is known who is connected.
    #[test]
    fn what_is_changed_of_a_login_in_use_says_who_may() {
        let of = |field: &str, from: &str, to: &str| Change {
            field: field.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
        };
        let because = |why: TakenBecause| of("taken_because", "", why.as_str());
        let owner = Some(InUse::BelievesAnother);
        let stops = |by_owner| Some(InUse::MayStop { by_owner });
        let known = Some(InUse::EndsWhatItProved);
        for (changes, on, connected) in [
            (vec![of("certificates", "", "A")], owner, owner),
            (vec![of("certificates", "A", "A, B")], owner, owner),
            (vec![of("certificates", "A, B", "B, C")], owner, owner),
            (vec![of("sign_in_address", "a", "b")], owner, owner),
            (
                vec![
                    of("certificates", "A, B", "C"),
                    because(TakenBecause::KeyMayBeKnown),
                ],
                owner,
                owner,
            ),
            (
                vec![
                    of("certificates", "A, B", "B"),
                    because(TakenBecause::KeyMayBeKnown),
                ],
                known,
                known,
            ),
            (
                vec![
                    of("certificates", "A, B", "A"),
                    because(TakenBecause::Replaced),
                ],
                stops(false),
                stops(false),
            ),
            (vec![of("client_secret", "", "given")], stops(true), None),
            (vec![of("title", "a", "b")], None, None),
            (vec![of("address_attribute", "", "mail")], None, None),
        ] {
            let set_up = |on, connected| OutsideLoginNoted {
                on,
                connected,
                ..OutsideLoginNoted::from(&login(OutsideKind::Google))
            };
            assert_eq!(InUse::of(&changes, &set_up(true, false)), on, "{changes:?}");
            let is = InUse::of(&changes, &set_up(false, true));
            assert_eq!(is, connected, "{changes:?}");
            assert_eq!(InUse::of(&changes, &set_up(false, false)), None);
            let takes = is.is_some_and(InUse::takes_an_owner);
            assert_eq!(takes, connected == owner, "{changes:?}");
        }
        assert!(InUse::MayStop { by_owner: true }.takes_an_owner());
        for why in TakenBecause::ALL {
            assert_eq!(TakenBecause::from_name(why.as_str()), Some(why));
        }
    }

    /// Refusal R60: nothing is on that nobody came back by, nor under a name from before that is another's.
    #[test]
    fn it_stays_off_until_it_was_tried_with_all_that_it_takes() {
        let whole = OutsideLoginSettings {
            client_id: Some("hallkeep".to_owned()),
            has_secret: true,
            tried_at: Some(OffsetDateTime::UNIX_EPOCH),
            ..login(other())
        };
        assert_eq!(whole.keeps_off(), None);
        let not_tried = Some(OutsideLoginFailure::NotTried);
        let mut lacks = [whole.clone(), whole.clone(), whole.clone()];
        lacks[0].client_id = None;
        lacks[1].has_secret = false;
        lacks[2].tried_at = None;
        for one in lacks {
            assert_eq!(one.keeps_off(), not_tried, "{one:?}");
        }
        // Nor is one by SAML, which has no secret and cannot be tried yet (R68).
        let by_saml = login(OutsideKind::Saml(TheirSaml::default()));
        assert_eq!(by_saml.keeps_off(), not_tried);
        let another = OutsideLoginSettings {
            title: "Google".to_owned(),
            ..whole
        };
        assert_eq!(
            another.keeps_off(),
            Some(OutsideLoginFailure::NameOfAnother)
        );
    }

    /// Nobody is led elsewhere by a name that they know, however it is written.
    #[test]
    fn no_other_login_is_called_google_or_github() {
        let called = |kind: OutsideKind, title: &str| {
            let change = OutsideLoginChange {
                title: Some(title.to_owned()),
                ..OutsideLoginChange::default()
            };
            login(kind).apply(&change).map(drop)
        };
        let refused = Err(OutsideLoginFailure::NameOfAnother);
        for title in [
            "Google",
            "google",
            "GOOGLE",
            "Google Workspace",
            "Sign in with Google",
            "G o o g l e",
            "G\u{f6}ogle",
            "G\u{43e}\u{43e}gle",
            "\u{50c}\u{43e}\u{3bf}\u{261}\u{4cf}\u{435}",
            "\u{ff27}\u{ff4f}\u{ff4f}\u{ff47}\u{ff4c}\u{ff45}",
            "GoogIe",
            "Goog|e",
            "G00gle",
            "Go\u{1d0f}gle",
            "GitHub",
            "Git Hub",
            "G\u{456}tHub",
            "GitH\u{fc}b",
        ] {
            assert_eq!(called(other(), title), refused, "{title}");
        }
        for title in [
            "Northwind",
            "Work account",
            "Good people",
            "Git server",
            "Digit Hub",
            "\u{412}\u{445}\u{43e}\u{434} \u{434}\u{43b}\u{44f} \u{441}\u{43e}\u{442}\u{440}\u{443}\u{434}\u{43d}\u{438}\u{43a}\u{43e}\u{432}",
            "\u{793e}\u{54e1}\u{30ed}\u{30b0}\u{30a4}\u{30f3}",
        ] {
            assert_eq!(called(other(), title), Ok(()), "{title}");
        }
        // Each has its own name, and not the other's.
        assert_eq!(called(OutsideKind::Google, "Google at work"), Ok(()));
        assert_eq!(called(OutsideKind::Google, "GitHub"), refused);
        // A server of one's own is called by its host, which says where it is.
        let own = OutsideKind::OpenId {
            issuer: "https://github.northwind.example/of/people".to_owned(),
        };
        assert_eq!(own.host(), Some("github.northwind.example"));
        assert_eq!(called(own.clone(), "github.northwind.example"), Ok(()));
        assert_eq!(called(own, "GitHub"), refused);
    }

    /// Refusal R60: an account at Google or GitHub is something that everybody has.
    #[test]
    fn everybody_comes_in_only_where_everybody_is_somebodys() {
        let everybody = |only| OutsideLoginChange {
            lets_in: Some(LetsIn::Everybody),
            only,
            ..OutsideLoginChange::default()
        };
        let world = Err(OutsideLoginFailure::OpenToTheWorld);
        let cannot = Err(OutsideLoginFailure::CannotNarrow);
        for (kind, narrowed, expected) in [
            (OutsideKind::Google, None, world),
            (OutsideKind::Google, only("hd"), Ok(2)),
            (OutsideKind::Google, only("team"), cannot),
            (OutsideKind::GitHub, None, world),
            (OutsideKind::GitHub, only("hd"), cannot),
            (other(), None, Ok(1)),
            (other(), only("team"), Ok(2)),
        ] {
            let changed = login(kind.clone()).apply(&everybody(narrowed));
            assert_eq!(changed.map(|changes| changes.len()), expected, "{kind:?}");
        }
        // Nor by taking away afterwards what narrowed it.
        let mut google = login(OutsideKind::Google);
        google.apply(&everybody(only("hd"))).unwrap();
        let wider = OutsideLoginChange {
            only: Some(None),
            ..OutsideLoginChange::default()
        };
        assert_eq!(google.apply(&wider).map(|_| 0), world);
    }

    /// Refusal R60: some servers call the same person otherwise for each client, so whoever was ended would come as
    /// somebody new.
    #[test]
    fn another_client_id_lets_in_nobody_new_until_somebody_says_so() {
        let with = |client_id: &str, lets_in| OutsideLoginChange {
            client_id: Some(client_id.to_owned()),
            lets_in,
            ..OutsideLoginChange::default()
        };
        let everybody = Some(LetsIn::Everybody);
        let mut login = login(other());
        for (client_id, says, expected, changes) in [
            ("first", everybody, LetsIn::Everybody, 2),
            ("first", None, LetsIn::Everybody, 0),
            ("second", None, LetsIn::HereOrInvited, 2),
            ("third", everybody, LetsIn::Everybody, 2),
            ("fourth", everybody, LetsIn::Everybody, 1),
        ] {
            let changed = login.apply(&with(client_id, says)).unwrap();
            assert_eq!(
                (login.lets_in, changed.len()),
                (expected, changes),
                "{client_id}"
            );
        }
    }

    fn certificate(of: u8, key: u8) -> TheirCertificate {
        TheirCertificate {
            der: vec![of],
            fingerprint: [of; 32],
            key: [key; 32],
            ends_at: OffsetDateTime::UNIX_EPOCH,
            added_at: None,
            last_signed_at: None,
            last_tried_by: None,
            signs_people_in: false,
            key_may_be_known: false,
            added_by: None,
        }
    }

    fn by_saml(saml: TheirSamlChange) -> OutsideLoginChange {
        OutsideLoginChange {
            saml,
            ..OutsideLoginChange::default()
        }
    }

    /// Refusal R68: whoever could say later what the server calls itself would take over whoever is known by it.
    #[test]
    fn what_a_server_by_saml_calls_itself_is_said_once() {
        let called = |name: &str| {
            by_saml(TheirSamlChange {
                issuer: Some(name.to_owned()),
                ..TheirSamlChange::default()
            })
        };
        let mut login = login(OutsideKind::Saml(TheirSaml::default()));
        assert_eq!(login.kind.issuer(), None);
        for (name, expected) in [
            ("https://sso.example.com", Ok(1)),
            ("https://sso.example.com", Ok(0)),
            (
                "https://sso.example.com/",
                Err(OutsideLoginFailure::AnotherServer),
            ),
        ] {
            let changed = login.apply(&called(name)).map(|changes| changes.len());
            assert_eq!(changed, expected, "{name}");
        }
        assert_eq!(login.kind.issuer(), Some("https://sso.example.com"));
    }

    #[test]
    fn no_kind_takes_what_is_anothers() {
        let saml = OutsideKind::Saml(TheirSaml::default());
        let another = OutsideLoginFailure::OfAnotherKind;
        let text = || Some("a".to_owned());
        let certificates = by_saml(TheirSamlChange {
            certificates: Some(Vec::new()),
            ..TheirSamlChange::default()
        });
        for (kind, change, why) in [
            (OutsideKind::Google, certificates.clone(), another),
            (other(), certificates, another),
            (
                saml.clone(),
                OutsideLoginChange {
                    client_id: text(),
                    ..OutsideLoginChange::default()
                },
                another,
            ),
            (
                saml.clone(),
                OutsideLoginChange {
                    secret: Some(SealedOutsideSecret(b"a".to_vec())),
                    ..OutsideLoginChange::default()
                },
                another,
            ),
            (
                saml.clone(),
                OutsideLoginChange {
                    only: only("team"),
                    ..OutsideLoginChange::default()
                },
                OutsideLoginFailure::CannotNarrow,
            ),
        ] {
            assert_eq!(login(kind).apply(&change), Err(why), "{change:?}");
        }
        // Whoever comes by it is theirs.
        let everybody = OutsideLoginChange {
            lets_in: Some(LetsIn::Everybody),
            ..OutsideLoginChange::default()
        };
        assert!(login(saml).apply(&everybody).is_ok());
    }

    /// One that is there stays as it was added, whoever sends it again, and the log has each by its fingerprint.
    #[test]
    fn certificates_are_told_by_fingerprint_and_stay_as_they_were_added() {
        let there = TheirCertificate {
            added_at: Some(OffsetDateTime::UNIX_EPOCH),
            ..certificate(1, 1)
        };
        let mut login = login(OutsideKind::Saml(TheirSaml {
            certificates: vec![there.clone()],
            ..TheirSaml::default()
        }));
        let mut set = |all: Vec<TheirCertificate>| {
            let changes = login.apply(&by_saml(TheirSamlChange {
                certificates: Some(all),
                ..TheirSamlChange::default()
            }));
            let is = login.kind.saml().unwrap().certificates.clone();
            (changes.unwrap(), is)
        };
        let (one, two) = (certificate(1, 1), certificate(2, 1));
        assert_eq!(set(vec![one.clone()]), (Vec::new(), vec![there.clone()]));
        let (changes, is) = set(vec![two.clone(), one, two.clone()]);
        assert_eq!(is, [there, two.clone()]);
        let [first, second] = ["01", "02"].map(|byte| [byte; 32].join(":"));
        assert_eq!(changes[0].to, format!("{first}, {second}"));
        assert!(could_bring_in_another(&changes));
        assert_eq!(set(vec![two.clone()]).1, [two]);

        let noted = OutsideLoginNoted::from(&login);
        assert_eq!(noted.certificates, [second]);
        login.on = true;
        let sent = by_saml(TheirSamlChange {
            sign_in: Some("https://sso.example.com/in".to_owned()),
            ..TheirSamlChange::default()
        });
        assert_eq!(login.apply(&sent).unwrap().len(), 1);
    }

    #[test]
    fn a_secret_is_told_of_and_never_told() {
        let mut login = login(OutsideKind::Google);
        let change = OutsideLoginChange {
            client_id: Some("hallkeep".to_owned()),
            secret: Some(SealedOutsideSecret(b"hunter2".to_vec())),
            ..OutsideLoginChange::default()
        };
        assert!(!format!("{change:?}").contains("104"), "{change:?}");
        let changes = login.apply(&change).unwrap();
        let told: Vec<_> = changes
            .iter()
            .map(|change| (change.field.as_str(), change.to.as_str()))
            .collect();
        assert_eq!(
            told,
            [("client_id", "hallkeep"), ("client_secret", "given")]
        );
        assert!(login.has_secret);
        // The same once more is a new secret, and nothing else.
        assert_eq!(login.apply(&change).unwrap().len(), 1);
    }
}
