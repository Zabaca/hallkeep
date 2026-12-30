//! Changes from configuration files: planned first, then applied as planned (ticket 16).
//!
//! A file is read into a [`Wanted`], an organization as it is into a [`Setup`], and [`work_out`] says
//! what would make the one into the other. It is asked twice: when the plan is made, and again when it
//! is applied, in the transaction that does it. Only when both say the same is anything done, so what
//! is applied is what was read and agreed to.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::provisioning::{
    Changes, Closing, Connection, ConnectionChange, ExternalIds, FindsByAddress, Ways,
};
use crate::{
    AccessId, Acting, AgentId, App, AppChange, AppId, AppRole, AppRoleChange, AppRow, Change,
    ForGood, FrontCheck, FrontCheckChange, Group, GroupChange, GroupId, Holder, IdsMissing, KeyId,
    KeyLowered, LetsIn, Look, LookChange, MemberChange, MembershipId, Mention, Named, NewApp,
    NewAppRole, NewFrontCheck, NewGroup, NewOutsideLogin, NewSamlApp, NewSamlKey, OnlyIf,
    OrganizationId, OutsideKind, OutsideLoginChange, OutsideLoginFailure, OutsideLoginId,
    OutsideLoginSettings, Permission, PlanId, Role, RoleId, RolesTold, Rules, RulesChange,
    RulesFault, SamlAddress, SamlAttribute, SamlCertificate, SamlChange, SamlConnection, SamlDoes,
    SamlNamingChange, SamlSigned, Settings, SettingsChange, SignUpRulesChange, SignUpThere,
    Storage, TheirCertificate, TheirSaml,
};

mod effort;
mod opens;
mod work_out;

pub use effort::{Effort, Waits};
pub use work_out::work_out;

/// How long a plan can be applied.
pub const PLAN_LASTS: Duration = Duration::HOUR;

/// The most ways in to apps that one plan takes away: grants, places in groups, groups, and roles in apps.
/// Each has a lock in the database until the plan is done, so that nobody comes in by it meanwhile, and
/// Postgres has some 6,400 of those for everyone, unless it is told otherwise.
pub const MOST_WAYS: usize = 1000;

/// How many plans of one person or agent wait at once. One more takes the place of the oldest.
pub const MOST_PLANS: i64 = 20;

/// Where something stands in a file: its line and its column, counted from 1.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Spot {
    pub line: u32,
    pub column: u32,
}

/// Something in a file, with where it stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct At<T> {
    pub spot: Spot,
    pub is: T,
}

/// A person as a file names them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Who {
    /// In any mix of capitals.
    Address(String),
    /// For whom the address does not tell apart from someone else.
    Id(MembershipId),
}

/// What a file asks for. What is None in it is not in the file, and stays as it is. An address or an
/// outside id that is empty is taken away.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
    /// What the file is called, which is written beside all that it sets.
    pub file: String,
    /// Whether what this file set before and does not name any more is removed, and what is in a list
    /// and not in the file's.
    pub allow_remove: bool,
    /// The file whose place this one takes.
    pub takes_over: Option<String>,
    /// Whether what this file set before and does not name any more stays, and no file sets it from then
    /// on.
    #[serde(default)]
    pub let_go: bool,
    /// Whether this is a change for once and no file's. Then nothing is written beside what it sets, a later
    /// change by hand stays, and what a file sets is left to that file.
    #[serde(default)]
    pub once: bool,
    /// Whether an app gets its secret though it would know nobody again who came from another login server.
    #[serde(default)]
    pub without_ids: bool,
    pub organization: Option<WantedOrganization>,
    pub rules: Option<WantedRules>,
    /// Who is to have which role inside Hallkeep.
    pub roles: Vec<WantedRole>,
    pub groups: Vec<WantedGroup>,
    pub apps: Vec<WantedApp>,
    /// Apps of other organizations that are open to this one.
    pub opened_apps: Vec<WantedOpenedApp>,
    /// The first and last names of people who belong here.
    #[serde(default)]
    pub people: Vec<WantedPerson>,
    #[serde(default)]
    pub outside_logins: Vec<WantedOutsideLogin>,
}

impl Wanted {
    /// The same file with each app that `then` was to add said in full, as it would have been made. None when
    /// it was to add none that a template makes.
    ///
    /// A template says nothing of an app that is there. So a plan that was to add one is done already only
    /// when the app that is there by now is all that it would have made.
    pub fn as_made(&self, then: &Tells) -> Option<Self> {
        let added = then.changes.iter();
        let added = added.filter(|one| (one.does, one.kind) == (Does::Add, Kind::App));
        let added: BTreeSet<&str> = added.map(|one| one.name.as_str()).collect();
        let is_due =
            |app: &WantedApp| app.of_template.is_some() && added.contains(app.name.as_str());
        self.apps.iter().any(is_due).then(|| {
            let mut made = self.clone();
            for app in made.apps.iter_mut().filter(|app| is_due(app)) {
                *app = WantedApp {
                    of_template: None,
                    ..app.when_made().into_owned()
                };
            }
            made
        })
    }
}

/// What a file says of one person. It says their first and last name and nothing else of them, and makes
/// nobody.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedPerson {
    pub spot: Spot,
    pub who: Who,
    /// Empty text takes it away.
    pub given_name: Option<String>,
    pub family_name: Option<String>,
}

/// An outside login as a file names it. It has no short name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum LoginCalled {
    /// What stands on the button.
    Title(String),
    /// Of one whose title does not tell it apart from another.
    Id(OutsideLoginId),
}

impl LoginCalled {
    /// As it stands in a file, without quotes.
    pub fn text(&self) -> String {
        match self {
            Self::Title(title) => title.clone(),
            Self::Id(id) => id.to_string(),
        }
    }
}

/// Which server says who somebody is, without what that one calls itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginKind {
    Google,
    #[serde(rename = "github")]
    GitHub,
    OpenId,
    Saml,
}

impl LoginKind {
    pub const ALL: &'static [Self] = &[Self::Google, Self::GitHub, Self::OpenId, Self::Saml];

    /// As [`OutsideKind::as_str`].
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::GitHub => "github",
            Self::OpenId => "open_id",
            Self::Saml => "saml",
        }
    }

    /// The server itself. None where it is known only by what it calls itself and nobody said that.
    pub fn of(self, issuer: Option<&str>) -> Option<OutsideKind> {
        Some(match self {
            Self::Google => OutsideKind::Google,
            Self::GitHub => OutsideKind::GitHub,
            Self::OpenId => OutsideKind::OpenId {
                issuer: issuer?.to_owned(),
            },
            Self::Saml => OutsideKind::Saml(TheirSaml::default()),
        })
    }
}

/// What a file says of an outside login. **It holds no secret, and turns none on.**
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedOutsideLogin {
    pub spot: Spot,
    pub called: LoginCalled,
    pub renamed_from: Option<At<LoginCalled>>,
    pub kind: At<LoginKind>,
    pub issuer: Option<At<String>>,
    pub client_id: Option<At<String>>,
    /// None in it takes the condition away.
    pub only: Option<At<Option<OnlyIf>>>,
    pub lets_in: Option<At<LetsIn>>,
    pub enabled: Option<At<bool>>,
    /// Of a server that speaks SAML alone.
    #[serde(default)]
    pub saml: WantedTheirSaml,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedTheirSaml {
    pub sign_in: Option<At<String>>,
    pub certificates: Option<At<Vec<TheirCertificate>>>,
    /// The attributes that hold the address and the name of a person. Empty text for none.
    pub address_in: Option<At<String>>,
    pub name_in: Option<At<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedOrganization {
    pub spot: Spot,
    /// Which organization the file is for. It renames nothing.
    pub name: Option<At<String>>,
    pub title: Option<String>,
    pub audit_kept_days: Option<u16>,
    #[serde(default)]
    pub look: Option<Box<WantedLook>>,
}

/// What a file says of a look: what is None stays as it is, and empty text takes the part away. A file
/// holds no pictures.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedLook {
    pub spot: Spot,
    pub colour: Option<String>,
    pub line: Option<String>,
    pub help_address: Option<String>,
    pub terms_address: Option<String>,
    pub privacy_address: Option<String>,
}

impl WantedLook {
    pub fn change(&self) -> LookChange {
        let part = |said: &Option<String>| {
            let said = said.as_ref();
            said.map(|said| Some(said.clone()).filter(|said| !said.is_empty()))
        };
        LookChange {
            colour: part(&self.colour),
            line: part(&self.line),
            help_address: part(&self.help_address),
            terms_address: part(&self.terms_address),
            privacy_address: part(&self.privacy_address),
            ..LookChange::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedRules {
    pub spot: Spot,
    pub change: RulesChange,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedRole {
    pub spot: Spot,
    pub role: Role,
    pub people: Vec<At<Who>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedGroup {
    pub spot: Spot,
    pub name: String,
    pub renamed_from: Option<At<String>>,
    pub title: Option<String>,
    pub external_id: Option<At<String>>,
    pub members: Option<Vec<At<Who>>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedApp {
    pub spot: Spot,
    pub name: String,
    pub renamed_from: Option<At<String>>,
    pub title: Option<String>,
    pub enabled: Option<bool>,
    pub launch_address: Option<String>,
    pub public: Option<At<bool>>,
    pub redirect_addresses: Option<At<Vec<String>>>,
    pub logout_addresses: Option<Vec<String>>,
    pub pkce_required: Option<At<bool>>,
    pub groups_in_id_token: Option<bool>,
    pub profile_in_id_token: Option<bool>,
    pub offline_access: Option<bool>,
    pub outlasts_sign_out: Option<bool>,
    pub tell_sign_out_address: Option<String>,
    #[serde(default)]
    pub needs_full_name: Option<bool>,
    /// The hash of the secret that the file refers to.
    pub secret: Option<At<[u8; 32]>>,
    /// The hash of a secret that nobody was shown, for an app that is new and has to have one while the
    /// file refers to none.
    pub unknown_secret: [u8; 32],
    pub roles: Option<Vec<WantedAppRole>>,
    pub access: Option<Vec<WantedAccess>>,
    pub front_check: Option<WantedFrontCheck>,
    /// How its sign-in pages look.
    #[serde(default)]
    pub look: Option<Box<WantedLook>>,
    #[serde(default)]
    pub sign_up: Option<WantedSignUp>,
    /// It uses SAML, and nothing of OpenID Connect is said beside this.
    #[serde(default)]
    pub saml: Option<Box<WantedSaml>>,
    /// How Hallkeep looks after the accounts that people have in it.
    #[serde(default)]
    pub provisioning: Option<Box<WantedProvisioning>>,
    /// What the template that the file names says of the app. It counts only when the app is made:
    /// for one that is there it changes nothing and is compared with nothing.
    #[serde(default)]
    pub of_template: Option<Box<WantedApp>>,
    /// The name of the template, in what a template says of an app.
    pub template: Option<String>,
}

/// What a file says of who can sign up to an app by themselves. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedSignUp {
    pub open: Option<At<bool>>,
    /// None in it means every one.
    pub domains: Option<BTreeSet<String>>,
    pub waits: Option<At<bool>>,
    /// Each makes an organization of their own.
    #[serde(default)]
    pub own: Option<At<bool>>,
    /// The word that the app keeps its customers apart. Nothing keeps it but the file.
    #[serde(default)]
    pub keeps_apart: Option<At<bool>>,
}

impl WantedApp {
    /// As it is made: what the template says stands for whatever the file does not.
    pub fn when_made(&self) -> Cow<'_, Self> {
        let Some(of) = self.of_template.as_deref() else {
            return Cow::Borrowed(self);
        };
        let mut made = self.clone();
        made.title = made.title.or_else(|| of.title.clone());
        made.launch_address = made.launch_address.or_else(|| of.launch_address.clone());
        made.public = made.public.or_else(|| of.public.clone());
        made.redirect_addresses = made
            .redirect_addresses
            .or_else(|| of.redirect_addresses.clone());
        made.logout_addresses = made
            .logout_addresses
            .or_else(|| of.logout_addresses.clone());
        made.pkce_required = made.pkce_required.or_else(|| of.pkce_required.clone());
        made.groups_in_id_token = made.groups_in_id_token.or(of.groups_in_id_token);
        made.profile_in_id_token = made.profile_in_id_token.or(of.profile_in_id_token);
        made.offline_access = made.offline_access.or(of.offline_access);
        made.tell_sign_out_address = made
            .tell_sign_out_address
            .or_else(|| of.tell_sign_out_address.clone());
        made.needs_full_name = made.needs_full_name.or(of.needs_full_name);
        made.saml = match (made.saml, &of.saml) {
            (Some(said), Some(of)) => Some(Box::new(said.over(of))),
            (said, of) => said.or_else(|| of.clone()),
        };
        Cow::Owned(made)
    }
}

/// How an app uses SAML. With it a new app is made.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedSaml {
    pub spot: Spot,
    pub id: Option<At<String>>,
    pub addresses: Option<At<Vec<SamlAddress>>>,
    pub certificates: Option<At<Vec<SamlCertificate>>>,
    pub checks_requests: Option<At<bool>>,
    pub naming: Option<At<SamlNamingChange>>,
    pub attributes: Option<At<Vec<SamlAttribute>>>,
    pub signed: Option<SamlSigned>,
    pub answers_anyway: Option<bool>,
    /// It is a word about one moment, so it counts only when the app is made or gets another id or address.
    pub another_account: bool,
}

impl WantedSaml {
    /// What is said here, and for whatever is not, what `of` a template says.
    fn over(self, of: &Self) -> Self {
        fn either<T: Clone>(said: Option<T>, of: &Option<T>) -> Option<T> {
            said.or_else(|| of.clone())
        }
        let Self {
            spot,
            id,
            addresses,
            certificates,
            checks_requests,
            naming,
            attributes,
            signed,
            answers_anyway,
            another_account,
        } = self;
        let naming = match (naming, &of.naming) {
            (Some(said), Some(of)) => Some(At {
                spot: said.spot,
                is: SamlNamingChange {
                    // Names that come from elsewhere are of the kind that goes with that, unless said.
                    format: said.is.format.or_else(|| {
                        let as_there = said.is.from.is_none_or(|from| Some(from) == of.is.from);
                        of.is.format.filter(|_| as_there)
                    }),
                    from: said.is.from.or(of.is.from),
                    within: either(said.is.within, &of.is.within),
                    meant_for: either(said.is.meant_for, &of.is.meant_for),
                },
            }),
            (said, of) => either(said, of),
        };
        Self {
            spot,
            id: either(id, &of.id),
            addresses: either(addresses, &of.addresses),
            certificates: either(certificates, &of.certificates),
            checks_requests: either(checks_requests, &of.checks_requests),
            naming,
            attributes: either(attributes, &of.attributes),
            signed: signed.or(of.signed),
            answers_anyway: answers_anyway.or(of.answers_anyway),
            // A word about this moment, which no template can say.
            another_account,
        }
    }

    /// What of it differs from how the app is connected.
    pub fn change(&self, was: &SamlConnection) -> SamlChange {
        fn differs<T: Clone + PartialEq>(said: Option<&T>, was: &T) -> Option<T> {
            said.filter(|said| *said != was).cloned()
        }
        fn is<T>(said: Option<&At<T>>) -> Option<&T> {
            said.map(|said| &said.is)
        }
        let naming = is(self.naming.as_ref()).map(|said| was.naming.changed(said));
        let id = differs(is(self.id.as_ref()), &was.id);
        let addresses = differs(is(self.addresses.as_ref()), &was.addresses);
        SamlChange {
            another_account: self.another_account && (id.is_some() || addresses.is_some()),
            id,
            addresses,
            certificates: differs(is(self.certificates.as_ref()), &was.certificates),
            checks_requests: differs(is(self.checks_requests.as_ref()), &was.checks_requests),
            naming: differs(naming.as_ref(), &was.naming),
            attributes: differs(is(self.attributes.as_ref()), &was.attributes),
            signed: differs(self.signed.as_ref(), &was.signed),
            answers_anyway: differs(self.answers_anyway.as_ref(), &was.answers_anyway),
        }
    }
}

/// What a file says of how Hallkeep looks after the accounts in an app. It connects none: that takes a token, which
/// Hallkeep tries before it keeps it, and no file has one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedProvisioning {
    pub spot: Spot,
    /// Where the app is connected. It moves nothing there: another one is refused.
    pub address: Option<At<String>>,
    pub closing: Option<Closing>,
    pub puts_right: Option<bool>,
    pub external_ids: Option<ExternalIds>,
    pub keeps_user_name: Option<bool>,
    pub finds_by_external_id: Option<bool>,
    pub finds_by_address: Option<FindsByAddress>,
    pub changes: Option<Changes>,
    pub closed_holds_address: Option<bool>,
    pub groups: Option<bool>,
    pub plain_json: Option<bool>,
}

impl WantedProvisioning {
    /// What it makes of the connection that there is. The address is held against that one before.
    pub fn change(&self, was: &Connection) -> ConnectionChange {
        let is = &was.ways;
        ConnectionChange {
            address: None,
            token: None,
            // Each by its name, or one that is added is in no file.
            ways: Some(Ways {
                external_ids: self.external_ids.unwrap_or(is.external_ids),
                keeps_user_name: self.keeps_user_name.unwrap_or(is.keeps_user_name),
                finds_by_external_id: self.finds_by_external_id.unwrap_or(is.finds_by_external_id),
                finds_by_address: self.finds_by_address.unwrap_or(is.finds_by_address),
                changes: self.changes.unwrap_or(is.changes),
                closed_holds_address: self.closed_holds_address.unwrap_or(is.closed_holds_address),
                groups: self.groups.unwrap_or(is.groups),
                plain_json: self.plain_json.unwrap_or(is.plain_json),
            }),
            closing: self.closing,
            puts_right: self.puts_right,
        }
    }
}

/// An app of the file that is there already, so that the template named at it changed nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateLeft {
    pub name: String,
    pub title: String,
    /// Where the blanks would have people sent back to, when the app sends them to none of it.
    pub elsewhere: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedAppRole {
    pub spot: Spot,
    pub name: String,
    pub renamed_from: Option<At<String>>,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedAccess {
    pub spot: Spot,
    /// A person, or a group by its short name.
    pub to: Holder<Who, String>,
    /// The role in the app that comes with it.
    pub role: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedFrontCheck {
    pub spot: Spot,
    pub host: Option<At<String>>,
    pub proxy_networks: Option<Vec<String>>,
    pub refuse_sent_headers: Option<bool>,
    /// The hash of the key that the file refers to.
    pub proxy_key: Option<At<[u8; 32]>>,
    /// As in [`WantedApp::unknown_secret`].
    pub unknown_key: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedOpenedApp {
    pub spot: Spot,
    pub app: AppId,
    pub access: Option<Vec<WantedAccess>>,
}

/// All of an organization that a file can set, as it is at one moment.
#[derive(Clone, Debug)]
pub struct Setup {
    pub settings: Settings,
    pub rules: Rules,
    /// Those whose membership has not ended.
    pub people: BTreeMap<MembershipId, PersonThere>,
    pub groups: BTreeMap<GroupId, GroupThere>,
    /// Its own, and those of others that are open to it.
    pub apps: BTreeMap<AppId, AppThere>,
    /// What nobody can make again if they are removed, of the apps that a file sets.
    pub for_good: BTreeMap<AppId, ForGood>,
    /// How the organization's sign-in pages look.
    pub look: Box<Look>,
    /// Which file sets what.
    pub marks: BTreeMap<Mark, String>,
    /// The keys that work and go back to a person.
    pub keys: Vec<KeyThere>,
    /// Whether it has a mail server of its own, which no file sets. An exported file says so.
    pub own_mail_server: bool,
    /// Whether somebody made it by signing up, or as a customer of such a one. Then nobody makes one of their own by
    /// signing up to its apps.
    pub made_by_signing_up: bool,
    pub outside_logins: BTreeMap<OutsideLoginId, OutsideLoginSettings>,
}

impl Setup {
    /// What a file calls this login: its title, unless another one has the same or it reads as an id.
    pub fn login_called(&self, login: &OutsideLoginSettings) -> LoginCalled {
        let mut others = self.outside_logins.values();
        let is_shared = others.any(|one| one.id != login.id && one.title == login.title);
        if is_shared || Uuid::try_parse(&login.title).is_ok() {
            LoginCalled::Id(login.id)
        } else {
            LoginCalled::Title(login.title.clone())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyThere {
    pub id: KeyId,
    pub agent: Named<AgentId>,
    /// The most it does, whatever role that person has.
    pub role: Role,
    pub goes_back_to: MembershipId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonThere {
    pub name: String,
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    pub address: String,
    pub roles: BTreeSet<Role>,
    /// When they left, for somebody who came back after that. Their id is the one from before.
    pub came_back: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupThere {
    pub group: Group,
    pub members: BTreeSet<MembershipId>,
}

#[derive(Clone, Debug)]
pub struct AppThere {
    /// As the decision on who gets in sees it.
    pub row: AppRow,
    /// What only the organization that it belongs to sees and sets.
    pub own: Option<OwnApp>,
    /// What the organization is called that it belongs to, for an app of another.
    pub owner_title: Option<String>,
    pub roles: BTreeMap<RoleId, AppRole>,
    /// The access that was given to it here.
    pub grants: BTreeMap<AccessId, GrantThere>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnApp {
    pub app: App,
    /// The hash of its secret.
    pub secret: Option<[u8; 32]>,
    pub front_check: Option<FrontCheckThere>,
    /// What is set for its own sign-in pages.
    pub look: Box<Look>,
    pub sign_up: SignUpThere,
    pub said: SamlSaid,
    /// How Hallkeep looks after the accounts in it, for one that is connected.
    pub provisioning: Option<Connection>,
    /// The other organizations that it is open to, as this one knows them. Who has access there is
    /// theirs to know.
    pub open_to: Vec<Mention<OrganizationId>>,
}

/// What people said of an app that uses SAML, of which no file says anything. With either of the first two it
/// keeps its id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SamlSaid {
    /// Somebody has an id of their own there.
    pub has_own_ids: bool,
    /// It is another account at its service than another app with its id.
    pub another_account: bool,
    /// That was said of another app with its id, which does not keep this one from getting another.
    pub another_says_so: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontCheckThere {
    pub check: FrontCheck,
    /// The hash of the proxy's key.
    pub proxy_key: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GrantThere {
    pub to: Holder<MembershipId, GroupId>,
    pub role: Option<RoleId>,
}

/// Something that a file sets, and that no other file can set as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mark {
    Organization,
    Rules,
    /// Who has this role inside Hallkeep.
    Role(Role),
    /// With its members, if the file names any.
    Group(GroupId),
    /// With its connection, its roles and who has access.
    App(AppId),
    FrontCheck(AppId),
    /// Who has access here to an app of another organization.
    OpenedApp(AppId),
    /// The first and last name of one person.
    Person(MembershipId),
    OutsideLogin(OutsideLoginId),
}

impl Mark {
    /// How it is stored: its kind, and the id of what it is about. What an organization has one of goes
    /// under the organization's own id.
    pub fn stored(self, organization: OrganizationId) -> (String, Uuid) {
        let own = organization.as_uuid();
        let (kind, id) = match self {
            Self::Organization => ("organization", own),
            Self::Rules => ("rules", own),
            Self::Role(role) => return (format!("role_{}", role.as_str()), own),
            Self::Group(id) => ("group", id.as_uuid()),
            Self::App(id) => ("app", id.as_uuid()),
            Self::FrontCheck(id) => ("front_check", id.as_uuid()),
            Self::OpenedApp(id) => ("opened_app", id.as_uuid()),
            Self::Person(id) => ("person", id.as_uuid()),
            Self::OutsideLogin(id) => ("outside_login", id.as_uuid()),
        };
        (kind.to_owned(), id)
    }

    /// None for a kind that this version does not know.
    pub fn read(kind: &str, id: Uuid) -> Option<Self> {
        Some(match kind {
            "organization" => Self::Organization,
            "rules" => Self::Rules,
            "group" => Self::Group(GroupId::from_uuid(id)),
            "app" => Self::App(AppId::from_uuid(id)),
            "front_check" => Self::FrontCheck(AppId::from_uuid(id)),
            "opened_app" => Self::OpenedApp(AppId::from_uuid(id)),
            "person" => Self::Person(MembershipId::from_uuid(id)),
            "outside_login" => Self::OutsideLogin(OutsideLoginId::from_uuid(id)),
            other => Self::Role(Role::from_name(other.strip_prefix("role_")?)?),
        })
    }
}

/// One thing to do, in the order in which they can be done. None is saved: they are worked out again
/// when the plan is applied.
#[derive(Clone, Debug)]
pub enum Step {
    ChangeSettings(SettingsChange),
    /// The organization's look where there is no app.
    ChangeLook(Option<AppId>, Box<LookChange>),
    /// Who can sign up to an app, and whether anybody can from then on who could not. Only what differs.
    ChangeSignUp(AppId, SignUpRulesChange, bool),
    StopSignUp(AppId),
    /// Keeps the audit log for fewer days, so that what is older goes for good.
    ShortenLog(u16),
    /// Takes the outside ids of these groups away, which another group is about to get.
    FreeOutsideIds(Vec<GroupId>),
    AddGroup(GroupId, NewGroup),
    ChangeGroup(GroupId, GroupChange),
    RemoveApp(AppId),
    EndFrontCheck(AppId),
    AddApp(AppId, NewApp),
    AddSamlApp(AppId, Box<NewSamlApp>),
    ChangeApp(AppId, AppChange),
    /// Only what differs.
    ChangeSaml(AppId, Box<SamlChange>),
    /// Of one that is connected, and neither its address nor its token.
    ChangeProvisioning(AppId, Box<ConnectionChange>),
    NewSecret(AppId, [u8; 32]),
    AddAppRole(AppId, RoleId, NewAppRole),
    ChangeAppRole(AppId, RoleId, AppRoleChange),
    ChangeFrontCheck(AppId, FrontCheckChange),
    AddFrontCheck(AppId, NewFrontCheck),
    NewProxyKey(AppId, [u8; 32]),
    AddMembers(GroupId, Vec<MembershipId>),
    GiveAccess(AppId, Vec<(AccessId, GrantThere)>),
    GiveRole(MembershipId, Role),
    TakeAccess(AppId, Vec<AccessId>),
    TakeMembers(GroupId, Vec<MembershipId>),
    RemoveAppRole(AppId, RoleId),
    RemoveGroup(GroupId),
    /// Before the rules, which the last of them that goes off changes. **There is none that turns one on.**
    TurnOffOutsideLogin(OutsideLoginId),
    RemoveOutsideLogin(OutsideLoginId),
    ChangeOutsideLogin(OutsideLoginId, Box<OutsideLoginChange>),
    AddOutsideLogin(Box<NewOutsideLogin>),
    /// Before a role is taken from anyone, and after it is given. So both are judged by the rules and the
    /// owners that there are in the end.
    ChangeRules(RulesChange),
    TakeRole(MembershipId, Role),
    /// Somebody's first and last name, and nothing else of them.
    ChangePerson(MembershipId, MemberChange),
}

impl Step {
    /// The permission that the same change takes by itself.
    pub fn needs(&self) -> Permission {
        match self {
            Self::ChangeSettings(_)
            | Self::ShortenLog(_)
            | Self::ChangeRules(_)
            | Self::TurnOffOutsideLogin(_)
            | Self::RemoveOutsideLogin(_)
            | Self::ChangeOutsideLogin(..)
            | Self::AddOutsideLogin(_)
            | Self::ChangeLook(None, _) => Permission::ChangeOrganization,
            Self::FreeOutsideIds(_)
            | Self::AddGroup(..)
            | Self::ChangeGroup(..)
            | Self::AddMembers(..)
            | Self::TakeMembers(..)
            | Self::RemoveGroup(_) => Permission::ManageGroups,
            Self::RemoveApp(_)
            | Self::EndFrontCheck(_)
            | Self::AddApp(..)
            | Self::AddSamlApp(..)
            | Self::ChangeApp(..)
            | Self::ChangeLook(Some(_), _)
            | Self::ChangeSignUp(..)
            | Self::StopSignUp(_)
            | Self::ChangeSaml(..)
            | Self::ChangeProvisioning(..)
            | Self::NewSecret(..)
            | Self::AddAppRole(..)
            | Self::ChangeAppRole(..)
            | Self::ChangeFrontCheck(..)
            | Self::AddFrontCheck(..)
            | Self::NewProxyKey(..)
            | Self::RemoveAppRole(..) => Permission::ManageApps,
            Self::GiveAccess(..) | Self::TakeAccess(..) => Permission::ManageAccess,
            Self::GiveRole(..) | Self::TakeRole(..) | Self::ChangePerson(..) => {
                Permission::ManagePeople
            }
        }
    }

    /// Whether the entry that it writes says so of itself: see [`crate::Event::takes_away`]. A test in
    /// `store` holds the two together. A shorter log is the exception: it keeps nobody out, and its entry
    /// does not say so, but what goes with it does not come back.
    pub fn takes_away(&self) -> bool {
        match self {
            Self::ChangeApp(_, change) => change.enabled == Some(false),
            Self::ChangeFrontCheck(_, change) => {
                change.host.is_some() || change.proxy_networks.is_some()
            }
            Self::ShortenLog(_)
            | Self::RemoveApp(_)
            | Self::EndFrontCheck(_)
            | Self::StopSignUp(_)
            | Self::NewSecret(..)
            | Self::NewProxyKey(..)
            | Self::TakeAccess(..)
            | Self::TakeMembers(..)
            | Self::RemoveAppRole(..)
            | Self::RemoveGroup(_)
            | Self::TakeRole(..)
            | Self::TurnOffOutsideLogin(_)
            | Self::RemoveOutsideLogin(_)
            | Self::ChangeRules(_) => true,
            Self::ChangeSettings(_)
            | Self::ChangeLook(..)
            | Self::ChangeSignUp(..)
            | Self::FreeOutsideIds(_)
            | Self::AddGroup(..)
            | Self::ChangeGroup(..)
            | Self::AddApp(..)
            | Self::AddSamlApp(..)
            | Self::ChangeSaml(..)
            | Self::ChangeProvisioning(..)
            | Self::AddAppRole(..)
            | Self::ChangeAppRole(..)
            | Self::AddFrontCheck(..)
            | Self::AddMembers(..)
            | Self::GiveAccess(..)
            | Self::GiveRole(..)
            | Self::ChangeOutsideLogin(..)
            | Self::AddOutsideLogin(_)
            | Self::ChangePerson(..) => false,
        }
    }

    /// How many ways in to apps it takes, each of which holds a lock until the plan is done.
    fn ways(&self) -> usize {
        match self {
            Self::TakeAccess(_, grants) => grants.len(),
            Self::TakeMembers(_, people) => people.len(),
            Self::RemoveAppRole(..) | Self::RemoveGroup(_) => 1,
            _ => 0,
        }
    }

    /// Where it comes among the others. Whatever gives comes before what takes, so nobody loses in the
    /// middle what they have at the end. What frees a name that is there once comes before what needs
    /// it.
    fn place(&self) -> u8 {
        match self {
            Self::ChangeSettings(_) | Self::ShortenLog(_) => 0,
            Self::FreeOutsideIds(_) => 1,
            Self::AddGroup(..) => 2,
            Self::ChangeGroup(..) => 3,
            Self::RemoveApp(_) => 4,
            Self::EndFrontCheck(_) => 5,
            Self::AddApp(..) => 6,
            Self::AddSamlApp(..) => 7,
            Self::ChangeApp(..) => 8,
            // Once the app that it may be of is there.
            Self::ChangeLook(..) => 9,
            // Before what it says for whoever turns it on after that: a rule that needs somebody to own an organization
            // for them, or that lets in more, is of no concern once nobody can sign up.
            Self::StopSignUp(_) => 10,
            Self::ChangeSignUp(..) => 11,
            Self::ChangeSaml(..) => 12,
            Self::ChangeProvisioning(..) => 13,
            Self::NewSecret(..) => 14,
            Self::AddAppRole(..) => 15,
            Self::ChangeAppRole(..) => 16,
            Self::ChangeFrontCheck(..) => 17,
            Self::AddFrontCheck(..) => 18,
            Self::NewProxyKey(..) => 19,
            Self::AddMembers(..) => 20,
            Self::GiveAccess(..) => 21,
            Self::GiveRole(..) => 22,
            // In the order in which a sign-in that begins looks at them (`let_in` in the migrations), or
            // the two could wait for each other.
            Self::TakeAccess(..) => 23,
            Self::RemoveAppRole(..) => 24,
            Self::RemoveGroup(_) => 25,
            Self::TakeMembers(..) => 26,
            Self::TurnOffOutsideLogin(_) => 27,
            Self::RemoveOutsideLogin(_) => 28,
            Self::ChangeOutsideLogin(..) => 29,
            Self::AddOutsideLogin(_) => 30,
            Self::ChangeRules(_) => 31,
            Self::TakeRole(..) => 32,
            Self::ChangePerson(..) => 33,
        }
    }
}

/// What a plan does to something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    Add,
    Change,
    Remove,
}

/// To what it does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Organization,
    SignInRules,
    /// Who has a role inside Hallkeep.
    Role,
    Group,
    GroupMembers,
    App,
    AppSecret,
    AppRole,
    Access,
    FrontCheck,
    ProxyKey,
    /// Somebody's first and last name.
    Person,
    /// By its title, and by its id where that does not tell it apart.
    OutsideLogin,
}

/// A person or a group that an entry of a plan is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum About {
    /// The title and the short name.
    Group {
        title: String,
        name: String,
    },
    Person {
        name: String,
        address: String,
    },
}

/// One thing that a plan does, as it is shown. It holds no secret: it says that one changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanEntry {
    pub does: Does,
    pub kind: Kind,
    /// Where it is set in the file, such as `apps.wiki.access`.
    pub at: String,
    /// What it is about: a group or an app, by its short name. The role for [`Kind::Role`], and the
    /// role in the app for [`Kind::AppRole`].
    pub name: String,
    pub title: String,
    /// The app that a role in it belongs to, by its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// The role in the app that access comes with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// What it was, and what it becomes. For something new, what is not the usual.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<Change>,
    /// Who is put in, taken out or given something.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub who: Vec<About>,
    /// What goes with an app that is removed and cannot be made again.
    #[serde(default, skip_serializing_if = "ForGood::is_nothing")]
    pub for_good: ForGood,
    /// Whether it is an app that uses SAML, for which turning it off and removing it mean something else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_saml: bool,
}

/// How many are named of those whom something happens to, where there is no room for all.
pub const MOST_NAMED: usize = 20;

/// What it brings with it that an app with SAML is made or connected in another way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlPlanned {
    /// None for a new one, which gets its id when it is made.
    pub app: Option<AppId>,
    pub name: String,
    pub title: String,
    /// The name of the template that a new one is made from.
    #[serde(default)]
    pub template: Option<String>,
    /// How many people it is about only the database knows, and that changes with everybody who signs in.
    pub does: SamlDoes,
}

/// Some people. All of them are named, unless a plan has more of them than there is room for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct People {
    pub count: usize,
    pub who: Vec<About>,
}

/// What a plan means for who can open an app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Effect {
    pub name: String,
    pub title: String,
    /// They can open it from then on.
    pub gain: People,
    /// They cannot open it any more.
    pub lose: People,
    /// They can open it before and after, with other roles in it.
    pub other_roles: People,
}

/// What a plan does to the people of other organizations that an app of this one is open to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum There {
    Lose,
    /// What they have with this role in it.
    LoseRole(String),
    /// Whoever was given access there can open it from then on, and could not. It is giving access, as
    /// [`Effect::gain`] is.
    Gain,
    /// They sign in to it in another way, or not until the app or its proxy was changed too.
    SignInChanges,
}

/// That, for one app. How many they are is theirs to know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Elsewhere {
    /// The app.
    pub name: String,
    pub title: String,
    pub what: There,
    /// How many organizations it is open to, and the titles of the first of them.
    pub count: usize,
    pub first: Vec<String>,
}

/// An app that a plan added, with what it has to know of Hallkeep.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppMade {
    pub name: String,
    pub client_id: String,
}

/// An app whose refresh tokens go on working from then on when someone signs out of Hallkeep, or do so no
/// more. Each sign-in to it keeps what counted when it began.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outlasting {
    pub name: String,
    pub title: String,
    pub from_now_on: bool,
}

/// What came of [`work_out`].
#[derive(Clone, Debug)]
pub struct Planned {
    /// In the order in which to do them.
    pub steps: Vec<Step>,
    pub tells: Tells,
    /// What goes into [`Tells::made`] when the steps are done.
    pub made: Vec<AppMade>,
    /// What this file sets from then on.
    pub marks: BTreeSet<Mark>,
    /// Whom it names.
    pub named: BTreeSet<MembershipId>,
    /// Everything that was looked at to work it out, by its place in the file, as it was. It can hold
    /// the hash of a secret, so it is saved as a hash itself.
    pub seen: BTreeMap<String, String>,
    /// The apps that are here and get a secret, with whoever can open each once the plan is done and it is on.
    pub get_secrets: BTreeMap<AppId, Vec<MembershipId>>,
}

impl Planned {
    /// The changes of apps with SAML that can mean something for people of whom only the database knows.
    pub fn to_count(&self) -> Vec<(AppId, SamlChange)> {
        let steps = self.steps.iter().filter_map(|step| match step {
            Step::ChangeSaml(id, change)
                if change.id.is_some() || change.addresses.is_some() || change.naming.is_some() =>
            {
                Some((*id, (**change).clone()))
            }
            _ => None,
        });
        steps.collect()
    }

    /// Those that say again, under the id that they have, that they are other accounts at their service. An app
    /// that moves in the same plan stays another one than they are.
    pub fn say_again(&self) -> Vec<AppId> {
        let steps = self.steps.iter().filter_map(|step| match step {
            Step::ChangeSaml(id, change) if change.another_account && change.id.is_none() => {
                Some(*id)
            }
            _ => None,
        });
        steps.collect()
    }
}

/// How those whom a text names stand to those of the text of that file that was applied last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamesThen {
    #[default]
    Same,
    Others,
    /// Hallkeep knows of none that was applied, as of a file from before it kept that.
    New,
}

/// Of an app where each who signs up makes an organization of their own from then on: the roles that they can give
/// themselves there, and that whoever applies the plan has not read of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToTake {
    /// The app's title.
    pub app: String,
    /// They do so only by this plan, and these are all roles that the app has. Otherwise those that come with it.
    pub begins: bool,
    pub roles: RolesTold,
}

/// What a plan says of itself, which is saved, and has to be the same again when it is applied.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tells {
    pub changes: Vec<PlanEntry>,
    pub effects: Vec<Effect>,
    /// The same for other organizations.
    #[serde(default)]
    pub elsewhere: Vec<Elsewhere>,
    /// What would go if removing were allowed, and stays. The file goes on setting it.
    pub left: Vec<PlanEntry>,
    #[serde(default)]
    pub templates_left: Vec<TemplateLeft>,
    /// How many things the file sets that no file set until now.
    pub takes_up: usize,
    /// The file that this one takes the place of, and how many things it set that this one sets now.
    #[serde(default)]
    pub takes_from: Option<(String, usize)>,
    /// What the file set before and does not name, which no file sets from then on.
    pub lets_go: Vec<String>,
    /// Keys that do less from then on, because whoever they go back to loses a role.
    #[serde(default)]
    pub keys: Vec<KeyLowered>,
    /// The new apps that sign people in themselves. Only an applied plan has them, since an app gets its
    /// id when it is made.
    #[serde(default)]
    pub made: Vec<AppMade>,
    #[serde(default)]
    pub outlasting: Vec<Outlasting>,
    #[serde(default)]
    pub to_take: Vec<ToTake>,
    #[serde(default)]
    pub saml: Vec<SamlPlanned>,
    /// New apps that nobody can open yet, though they are on.
    #[serde(default)]
    pub without_access: Vec<String>,
    /// Apps that get a secret which nobody knows, and their front checks a key.
    pub without_secret: Vec<String>,
    pub without_proxy_key: Vec<String>,
    /// New apps that get the secret that the file refers to.
    #[serde(default)]
    pub with_secret: Vec<String>,
    /// Whether there are people here who came from another login server, so that a new app can be one that they had
    /// there. Only the database knows this, and the next.
    #[serde(default)]
    pub some_came: bool,
    /// The apps that are here, get a secret and would not know all of those again.
    #[serde(default)]
    pub ids_missing: Vec<(String, IdsMissing)>,
    /// Whether whom the file names is written down only once this is applied. It has nothing to do with what the
    /// plan changes.
    #[serde(default)]
    pub names: NamesThen,
    /// Whether only an owner can apply it.
    pub needs_owner: bool,
    /// Whether it takes something away from someone, or something that an app could do before stops.
    pub takes_away: bool,
}

impl Tells {
    /// Whether the organization stays just as it is.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// The same but for how much goes with an app. People get an id there while a plan waits, so it is held to the
    /// kinds of things alone, as a yes to it is, and to nothing of an app that stays.
    pub fn without_counts(mut self) -> Self {
        for entry in &mut self.changes {
            entry.for_good = entry.for_good.kinds();
        }
        for entry in &mut self.left {
            entry.for_good = ForGood::default();
        }
        self.some_came = false;
        self.ids_missing.clear();
        self
    }

    /// Whether nothing is left to do of it, for other organizations neither.
    pub fn is_nothing(&self) -> bool {
        self.changes.is_empty() && self.elsewhere.is_empty()
    }

    /// Whether it makes an app that uses SAML, for which the organization has to have a key.
    pub fn adds_saml(&self) -> bool {
        let mut changes = self.changes.iter();
        changes.any(|entry| (entry.does, entry.kind, entry.by_saml) == (Does::Add, Kind::App, true))
    }

    /// The same with how many people it was about when `then` was made, which makes it no other plan.
    pub fn counted_as(&mut self, then: &Self) {
        for (one, then) in self.saml.iter_mut().zip(&then.saml) {
            one.does.moves = then.does.moves.clone();
            one.does.renamed = then.does.renamed;
        }
    }

    /// Why it was not done when it took too long. A plan that only takes away has no part to do first
    /// without that, so whoever has one needs to hear something else.
    pub fn took_too_long(&self) -> PlanFailure {
        if self.is_empty() || self.changes.iter().any(|entry| entry.does != Does::Remove) {
            return PlanFailure::TooLong;
        }
        let ways = self.changes.iter().map(|entry| match entry.kind {
            Kind::GroupMembers | Kind::Access => entry.who.len(),
            Kind::Group | Kind::AppRole => 1,
            _ => 0,
        });
        let lose = self.effects.iter().map(|effect| effect.lose.count);
        PlanFailure::TakesTooLong {
            ways: ways.sum(),
            lose: lose.max().unwrap_or_default(),
        }
    }
}

/// A saved plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: PlanId,
    pub file: String,
    /// See [`Wanted::once`].
    pub once: bool,
    pub tells: Tells,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub applied_at: Option<OffsetDateTime>,
}

/// What does not fit in a file: the first of it, and how much there is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Misfits {
    pub first: Vec<PlanFault>,
    pub count: usize,
}

/// Something in a file that does not fit what is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanFault {
    pub spot: Spot,
    /// Its place in the file, such as `apps.wiki.access`.
    pub at: String,
    pub why: Misfit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Misfit {
    /// The file is for another organization than this one, which has this short name.
    OtherOrganization(String),
    RulesNobodyMeets(RulesFault),
    /// The stored rules cannot be read, so the file has to give all of them.
    RulesUnread,
    /// They would leave the organization without an owner.
    NoOwnerLeft,
    /// Nobody here has this address or id.
    NobodyHere(String),
    /// Several people here have this address.
    SeveralHere(String),
    /// It would make this person an owner, whom it names by their address. An admin decides which address
    /// somebody is shown with, and may not make an owner.
    OwnerByAddress(MembershipId, String),
    /// It would make this person an owner, who left at this time and came back.
    OwnerCameBack(MembershipId, String, OffsetDateTime),
    /// There is no group with this name, and there are those.
    NoGroup(String, Vec<String>),
    /// This plan removes the group, because the file does not name it any more.
    GroupGoes,
    /// The app has no role with this name, and has those.
    NoAppRole(String, Vec<String>),
    /// It would have so many, which is more than [`crate::MOST_APP_ROLES`].
    TooManyAppRoles(usize),
    /// Another file sets it.
    SetByFile(String),
    /// The file says the names of this person before, by the same or another way of naming them.
    PersonTwice(String),
    /// It would be changed for once, and the next plan of the file that sets it would change it back.
    KeptByFile(String),
    /// There is nothing with the name before.
    NothingToRename,
    /// Both the name before and the new one are in use.
    BothNamesThere,
    /// The outside id belongs to this other group.
    OutsideIdTaken(String),
    /// Another app here has a front check at this host.
    HostTaken(String),
    /// A new app, or one that loses its front check, needs an address to send people back to.
    NoAddress,
    /// It is something of OpenID Connect, and the app uses SAML.
    UsesSaml,
    /// The other way round.
    UsesOidc,
    /// A new app that uses SAML has to have this.
    NeededForSaml,
    /// Requests are to be signed, and there is no certificate to hold them against.
    NoSamlCertificate,
    /// See [`crate::SamlFailure::IdFixed`].
    SamlIdFixed,
    /// This other app has the same id and one of these addresses, before the plan or after it.
    SamlAddressTaken(String),
    /// Whether an app is public is decided when it is added.
    PublicNeverChanges,
    PublicHasNoSecret,
    PublicNeedsPkce,
    /// Hallkeep does not look after the accounts in the app, and a file cannot connect it.
    NotProvisioned,
    /// It does at this address, and a file cannot move it to another.
    ProvisionedElsewhere(String),
    /// The app is closed to its own organization.
    NotOpenHere,
    /// There is no such app of another organization here.
    NoOpenedApp,
    /// A new front check needs a host.
    NoHost,
    /// Somebody turns on by hand that people sign up: it makes an organization for them and invites its owner.
    SignUpBegunByHand(String),
    /// Each of them would make an organization of their own, and the file does not say that the app keeps its customers
    /// apart. With the app's title and roles.
    HasToKeepApart(Box<(String, RolesTold)>),
    /// They do so already, and the file says that it does not.
    DoesNotKeepApart,
    /// The organization was made by somebody who signed up.
    MadeBySigningUp,
    /// Each of them makes an organization of their own, so nobody is there to say yes to them.
    NobodySaysYes,
    /// No outside login here has this id.
    NoOutsideLogin,
    /// Several outside logins here are called so.
    SeveralLogins(String),
    /// There is none with this title, and this file set these, of the same kind, which it does not name now: somebody
    /// gave one another title. A new one would be empty, and whoever is connected would lose the old one.
    LoginRenamed(Vec<LoginCalled>),
    /// The file has this outside login before, by its title or by its id.
    LoginTwice,
    /// It is there and of this kind. Another server has other people, so it is another login.
    LoginOfKind(LoginKind),
    /// A new login needs it: there is no knowing which server is meant.
    NeededForLogin,
    /// **Only an owner turns one on, who is there and reads what it does.** None for one that is not there yet.
    LoginOnByOwner(Option<OutsideLoginId>),
    /// Why the login cannot be so, as when it is set by hand.
    OutsideLogin(OutsideLoginFailure),
    /// The rules would have everybody come through the outside login, or change that. An owner does it who is there and
    /// shows that they get in without it.
    OnlyOutsideByOwner,
    /// The rules would take nothing but the login of an app, which whoever makes the app can close.
    OnlyLoginOfApp,
    /// The login is open to the customers of this app, which stays, and what their people connected would go with it.
    LoginOpenTo(OutsideLoginId, Mention<AppId>),
    /// Nobody who comes by an outside login is asked for a second step, and one is on.
    SecondStepWithOutside,
    /// The rules would not take outside logins any more, and one is on.
    OutsideStillOn,
    /// The rules would take outside logins, and the plan turns off the last one.
    OutsideGoesOff,
}

/// What is of another organization or over is not found, and the two are not told apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanFailure {
    /// The file does not fit what is there. There is at least one.
    Misfits(Misfits),
    /// It takes more work than one file may, or says more than there is room for.
    TooMuch,
    /// It takes away more grants, places in groups, groups and roles in apps than [`MOST_WAYS`]: so many.
    TakesTooMuch(usize),
    /// It was applied before, at this time.
    AlreadyApplied(OffsetDateTime),
    /// These were changed since the plan was made. Empty when it is only that this version of Hallkeep
    /// makes something else of the same file.
    Changed(Vec<String>),
    /// It was not done after a time that an organization can be held for.
    TooLong,
    /// The same of one that only takes away: so many grants, places in groups, groups and roles in apps,
    /// and one app alone is lost by so many people.
    TakesTooLong { ways: usize, lose: usize },
}

/// What the API needs of the database for them.
pub trait Plans: Storage {
    /// All of the organization that a file can set.
    fn setup(&self, by: &Acting) -> impl Future<Output = Result<Setup, Self::Error>> + Send;

    /// Works out what a file would change, and saves that and nothing else.
    fn make_plan(
        &self,
        by: &Acting,
        wanted: &Wanted,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Plan, Self::Error>> + Send;

    fn plan(
        &self,
        by: &Acting,
        plan: PlanId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Plan, Self::Error>> + Send;

    /// Does all of a plan or nothing. Each step is judged as the same change by itself is, by the role
    /// that whoever applies it has at that moment. Refused when anything that the plan read has changed.
    fn apply_plan(
        &self,
        by: &Acting,
        plan: PlanId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Plan, Self::Error>> + Send;

    /// The same for a plan that [adds an app with SAML](Tells::adds_saml), with the organization's first key for
    /// that. It is dropped if there is one.
    fn apply_plan_with_key(
        &self,
        by: &Acting,
        plan: PlanId,
        key: &NewSamlKey,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Plan, Self::Error>> + Send;

    /// Whether the plan would wait for a person if it were applied now, and then the least role of whoever may
    /// allow it. It is applied for that and taken back, so nothing else can say otherwise. Nobody when
    /// applying it would be refused, which is told then.
    fn would_wait(
        &self,
        by: &Acting,
        plan: PlanId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<Role>, Self::Error>> + Send;

    /// Which file sets something here, if one does. An app and a group can be named by their short
    /// names.
    fn set_by(
        &self,
        by: &Acting,
        what: &Pointed,
    ) -> impl Future<Output = Result<Option<String>, Self::Error>> + Send;
}

/// What a change that did not come from a file is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pointed {
    Organization,
    Rules,
    Role(Role),
    Group(crate::Ref<GroupId>),
    App(crate::Ref<AppId>),
    FrontCheck(crate::Ref<AppId>),
    /// The app that this access is to.
    AppOfAccess(AccessId),
    /// Somebody's first and last name.
    Person(MembershipId),
    OutsideLogin(OutsideLoginId),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever only takes something away is told how much. With anything else in it, that would be half of it.
    #[test]
    fn what_a_plan_that_took_too_long_takes_is_counted() {
        let entry = |does, kind, who: usize| {
            let one = About::Person {
                name: "Robin".to_owned(),
                address: "robin@example.com".to_owned(),
            };
            PlanEntry {
                does,
                kind,
                at: String::new(),
                name: String::new(),
                title: String::new(),
                of: None,
                role: None,
                changes: Vec::new(),
                who: vec![one; who],
                for_good: ForGood::default(),
                by_saml: false,
            }
        };
        let lost_by = |count| {
            let people = |count| People {
                count,
                who: Vec::new(),
            };
            Effect {
                name: String::new(),
                title: String::new(),
                gain: people(0),
                lose: people(count),
                other_roles: people(0),
            }
        };
        let mut tells = Tells {
            changes: vec![
                entry(Does::Remove, Kind::Access, 100),
                entry(Does::Remove, Kind::GroupMembers, 10),
                entry(Does::Remove, Kind::Group, 0),
                entry(Does::Remove, Kind::AppRole, 0),
                entry(Does::Remove, Kind::App, 0),
            ],
            effects: vec![lost_by(3), lost_by(7), lost_by(5)],
            ..Tells::default()
        };
        let takes = PlanFailure::TakesTooLong { ways: 112, lose: 7 };
        assert_eq!(tells.took_too_long(), takes);
        for does in [Does::Add, Does::Change] {
            tells.changes[4].does = does;
            assert_eq!(tells.took_too_long(), PlanFailure::TooLong);
        }
        assert_eq!(Tells::default().took_too_long(), PlanFailure::TooLong);
    }

    /// A sign-in looks at a grant, its role, its group and the place in that, and waits at each for whoever
    /// takes it. A plan with another order could wait for something that the sign-in has.
    #[test]
    fn ways_in_are_taken_in_the_order_in_which_a_sign_in_looks_at_them() {
        let (app, group) = (AppId::new(), GroupId::new());
        let mut steps = [
            Step::TakeMembers(group, vec![MembershipId::new(); 3]),
            Step::RemoveGroup(group),
            Step::RemoveAppRole(app, RoleId::new()),
            Step::TakeAccess(app, vec![AccessId::new(); 2]),
        ];
        steps.sort_by_key(Step::place);
        assert_eq!(steps.each_ref().map(Step::ways), [2, 1, 1, 3]);
        assert!(matches!(steps[1], Step::RemoveAppRole(..)));
        assert_eq!(Step::RemoveApp(app).ways(), 0);
    }
}
