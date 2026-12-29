//! An organization's outside logins as an admin sets them up, tries them (ticket 44, part 1) and turns them off
//! (part 2b).
//!
//! Nothing here turns one on. Whoever tries one is signed in already, and coming back by it makes no session,
//! connects nobody and lets nobody join: [`BegunTry`] names who tried, and there is no way from it to a sign-in.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::looks_like::reads_as;
use crate::manage::Setter;
use crate::{
    Acting, Agent, AgentId, Change, Made, MembershipId, Named, Once, OrganizationId,
    OutsideLoginId, PersonId, Storage,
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
}

impl OutsideKind {
    /// The name it is stored and set by.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OpenId { .. } => "open_id",
            Self::Google => "google",
            Self::GitHub => "github",
        }
    }

    /// What it is called on the button, where nobody says.
    pub fn usual_title(&self) -> &str {
        match self {
            Self::Google => "Google",
            Self::GitHub => "GitHub",
            Self::OpenId { issuer } => host(issuer),
        }
    }

    /// Where it is, unless it is one of those that everybody knows by their name.
    pub fn host(&self) -> Option<&str> {
        match self {
            Self::Google | Self::GitHub => None,
            Self::OpenId { issuer } => Some(host(issuer)),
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

/// As it is written. No login is set up whose host a browser would read as another one.
fn host(issuer: &str) -> &str {
    let at = issuer.strip_prefix("https://").unwrap_or(issuer);
    at.split(['/', ':']).next().unwrap_or(at)
}

/// Whom a login brings in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlyIf {
    pub claim: String,
    pub is: String,
}

impl OnlyIf {
    fn in_a_line(&self) -> String {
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
    /// Whether people came in by it when this was done.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
}

impl From<&OutsideLoginSettings> for OutsideLoginNoted {
    fn from(login: &OutsideLoginSettings) -> Self {
        let issuer = match &login.kind {
            OutsideKind::OpenId { issuer } => Some(issuer.clone()),
            OutsideKind::Google | OutsideKind::GitHub => None,
        };
        Self {
            kind: login.kind.as_str().to_owned(),
            issuer,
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
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text("title", &mut self.title, &change.title);
        if change.title.is_some() && !self.kind.may_be_called(&self.title) {
            return Err(OutsideLoginFailure::NameOfAnother);
        }
        let client_id = change.client_id.clone().map(Some);
        set.maybe("client_id", &mut self.client_id, &client_id);
        set.set("only", &mut self.only, change.only.as_ref(), |only| {
            let only = only.as_ref();
            only.map_or_else(String::new, OnlyIf::in_a_line)
        });
        set.set(
            "lets_in",
            &mut self.lets_in,
            change.lets_in.as_ref(),
            |who| who.as_str().to_owned(),
        );
        // What else there is says who is believed and who may come, and what they proved would end with it.
        if self.on && (change.secret.is_some() || changes.iter().any(|one| one.field != "title")) {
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
            (OutsideKind::GitHub, Some(_)) => false,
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

    /// Whether only the people of somebody in particular can come by it. Anybody can have an account at Google or
    /// GitHub. Another server is one that the organization chose, and answers for.
    fn is_somebodys(&self) -> bool {
        matches!(self.kind, OutsideKind::OpenId { .. }) || self.only.is_some()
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
    /// GitHub signs nothing that could be asked for, and Google only whose accounts it is.
    CannotNarrow,
    /// It would be called as Google or GitHub is, and leads somewhere else.
    NameOfAnother,
    /// People come in by it, so it is turned off before anything but its title changes.
    IsOn,
    /// Somebody is connected by it, or an agent that it let in goes on.
    WasUsed,
    /// Without it no owner could come in any more.
    NoOwnerLeft,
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

    /// Turns one off, and ends these agents in the same step. What it proved counts for nothing from then on. One
    /// that is off already stays so, and the agents end all the same.
    fn turn_off_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        end: &[AgentId],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<OutsideLoginSettings, Self::Error>> + Send;

    /// What a login let in, while it is on and after it.
    fn who_came_by(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<WhoCameBy, Self::Error>> + Send;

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

    /// What changes who is believed waits until the login is off. Its title does not.
    #[test]
    fn of_one_that_is_on_only_the_title_changes() {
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
            (OutsideLoginChange { secret, ..none() }, is_on),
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
