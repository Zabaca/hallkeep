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
use crate::saml_keys::shown_fingerprint;
use crate::{
    Acting, Agent, AgentId, AppId, Change, Made, Maker, MembershipId, Mention, Named, Once,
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
    /// When an answer was last taken by it.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_signed_at: Option<OffsetDateTime>,
}

/// What to change of such a server. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TheirSamlChange {
    pub issuer: Option<String>,
    pub sign_in: Option<String>,
    /// All that it is to have. One that is there already stays as it was added.
    pub certificates: Option<Vec<TheirCertificate>>,
    pub address_in: Option<Option<String>>,
    pub name_in: Option<Option<String>>,
}

/// What a change names as it, in the log and wherever else it is told.
const SIGN_IN: &str = "sign_in_address";
const CERTIFICATES: &str = "certificates";

impl TheirSaml {
    fn apply(
        &mut self,
        change: &TheirSamlChange,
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
        let certificates = change.certificates.as_ref().map(|all| self.with(all));
        set.set(
            CERTIFICATES,
            &mut self.certificates,
            certificates.as_ref(),
            |all| fingerprints(all).join(", "),
        );
        set.maybe(
            "address_attribute",
            &mut self.address_in,
            &change.address_in,
        );
        set.maybe("name_attribute", &mut self.name_in, &change.name_in);
        Ok(())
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
        let is_in = |all: &[TheirCertificate], one: &TheirCertificate| {
            all.iter().any(|other| other.fingerprint == one.fingerprint)
        };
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

fn fingerprints(certificates: &[TheirCertificate]) -> Vec<String> {
    let each = certificates.iter();
    each.map(|one| shown_fingerprint(&one.fingerprint))
        .collect()
}

/// Whether one of these changes would let somebody come in as whoever is connected, or have them type their password
/// at another place.
pub fn could_bring_in_another(changes: &[Change]) -> bool {
    changes
        .iter()
        .any(|one| [SIGN_IN, CERTIFICATES].contains(&one.field.as_str()))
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
    /// Whether people came in by it when this was done.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
}

impl From<&OutsideLoginSettings> for OutsideLoginNoted {
    fn from(login: &OutsideLoginSettings) -> Self {
        let saml = login.kind.saml();
        Self {
            kind: login.kind.as_str().to_owned(),
            issuer: login.kind.issuer().map(str::to_owned),
            sign_in_address: saml.and_then(|server| server.sign_in.clone()),
            certificates: saml.map_or_else(Vec::new, |server| fingerprints(&server.certificates)),
            client_id: login.client_id.clone(),
            only: login.only.as_ref().map(OnlyIf::in_a_line),
            lets_in: login.lets_in.as_str().to_owned(),
            on: login.on,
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

    /// Makes the change, and gives each setting that differs from what it was.
    pub fn apply(
        &mut self,
        change: &OutsideLoginChange,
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
            server.apply(&change.saml, &mut set)?;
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
        // What else there is says who is believed and who may come, and what they proved would end with it. By another
        // secret the same server knows us, so it ends nothing.
        if self.on && changes.iter().any(|one| one.field != "title") {
            return Err(OutsideLoginFailure::IsOn);
        }
        if change.secret.is_some() {
            // What it is does not go into a log, only that it was given.
            changes.push(Change {
                field: "client_secret".to_owned(),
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
        } else if self.client_id.is_none() || !self.has_secret || self.tried_at.is_none() {
            Some(OutsideLoginFailure::NotTried)
        } else {
            None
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
    /// People come in by it, so it is turned off before anything but its title or its secret changes.
    IsOn,
    /// The member has no such account, or no more.
    NoSuchAccount,
    /// Somebody's own is theirs to take off, on their own page.
    OwnAccount,
    /// Only an owner turns one on, or gives one that is on another secret.
    ByOwner,
    /// Nobody went there and came back with all of it as it is now.
    NotTried,
    /// The sign-in rules ask for a second step, which nobody is asked for who comes by it.
    SecondStep,
    /// Somebody is connected by it, so whoever could sign for its server could come in as them.
    IsConnected,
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
        version: i64,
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

    /// Writes down that a try went well. False when the login was changed on the way: then it was another one
    /// that was tried.
    fn outside_login_tried(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        version: i64,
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
        assert_eq!(login.apply(&sent), Err(OutsideLoginFailure::IsOn));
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
