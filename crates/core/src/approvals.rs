//! What waits for a person's word before an agent's change is made (ticket 17).
//!
//! What counts as risky is said here and nowhere else, by what a change writes in the audit log. So
//! it is the same for each way that a change can be asked for, and for each line of a plan.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{
    Acting, AgentId, AppId, ApprovalId, Believed, ByName, Change, EntryActor, Event, Gravest,
    GroupId, HadBy, Holder, InUse, Key, KeyId, KnownServer, Listed, Maker, Management,
    MembershipId, Mention, Method, Named, OrganizationId, OutsideLetIn, Page, PlanId, Ref, Role,
    RolesToTake, Rules, SamlGiven, SessionRow, Sorted, Words, origin_of,
    provisioning::{self, AccountShown, decides_over_accounts},
    saml::{decides_otherwise, field as saml},
};

/// How long a change waits for a person's word.
pub const APPROVAL_LASTS: Duration = Duration::DAY;
/// How long after signing in a person may say yes, and make a risky change themselves.
pub const SIGNED_IN_LATELY: Duration = Duration::minutes(15);
/// So many people can lose their access within a day before a person is asked. It counts whomever the
/// agents of an organization took it from together, or ten changes with one person each would pass.
pub const MOST_LOSE_ACCESS: usize = 10;
/// How many changes wait at once, for one agent and for all of an organization. Nobody reads more, and
/// among a thousand the one that matters is not seen.
pub const MOST_WAIT_OF_AGENT: u32 = 20;
pub const MOST_WAIT: u32 = 100;

/// Why a change by an agent waits for a person, and takes a sign-in from the last minutes when a person
/// makes it. No setting changes this list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Someone becomes an owner.
    MakesOwner,
    /// People come in by an outside login from then on, and whoever runs its server as any of them, an owner too.
    BelievesOthers,
    /// Someone becomes an admin.
    MakesAdmin,
    /// An owner or an admin is one no more. Who can say no to agents is theirs to say.
    TakesHighRole,
    /// An agent is handed a link that lets somebody in. With it, it could be that person itself.
    HandsLink,
    /// Another agent, or the same one, gets a key that changes what an admin can change.
    MakesKey,
    /// Everybody signs in by other rules, or by an outside login no longer, or an app asks less of whoever comes to it:
    /// see [`Event::asks_less`].
    ChangesSignInRules,
    /// An app of the organization is opened to another one, or is on again there, or anybody can sign up to it.
    OpensToOthers,
    /// An app of another organization is opened to the people of this one. Its owner learns who they are.
    TakesInApp,
    /// Somebody can open an app who came by themselves, and whom nobody here has let in before.
    /// It waits for an agent's sake alone: a person who lets them in has looked at who that is.
    LetsInStranger,
    /// The entries of the audit log that are older go for good.
    ShortensLog,
    /// An app is removed, and something with it that nobody can make again.
    LosesForGood,
    /// More than [`MOST_LOSE_ACCESS`] people cannot open an app any more, counting whom agents took it
    /// from within a day.
    TakesFromMany,
    /// People of another organization cannot open an app any more. How many is not known here.
    TakesFromOthers,
    /// Nobody can sign in to an app that more than [`MOST_LOSE_ACCESS`] people have, or to any app that uses
    /// SAML, until something is changed at the app too.
    StopsSignIn,
    /// Whoever opens an app is sent, signed in, to a host that it did not have before.
    SendsElsewhere,
    /// An app that uses SAML is told of other names for people, or of something else by which it can give
    /// rights, or one is connected without the ids that another login server had for people. Everybody there becomes
    /// somebody else, or somebody can do more.
    ChangesWhoIsWho,
    /// What becomes of people's accounts in an app is said anew: they are looked after at another host, deleted
    /// and not closed, put right with nobody looking, or told apart by something else. Or somebody says yes to what
    /// would be done with them.
    ChangesAppAccounts,
    /// Another address is shown for someone, or a recovery begins: by the two together somebody else gets
    /// in as them.
    ChangesWayIn,
    /// Letters go out by another server, which reads the links in them.
    ChangesMail,
    /// The pages of the way in link to another address. Whoever signs in there trusts where it leads.
    ChangesSignInPage,
    /// Agents need no approval any more, or need it again. It is never an agent's to change.
    ChangesApproval,
    /// A date on which somebody leaves is set, moved or taken back. A hundred of them take nothing from
    /// anybody on the day on which they are set, so no other rule would stop an agent.
    ChangesLeaving,
    /// Nobody gets into the organization any more, and what it had is removed later. It is never an agent's either.
    EndsOrganization,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MakesOwner => "makes_owner",
            Self::BelievesOthers => "believes_others",
            Self::MakesAdmin => "makes_admin",
            Self::TakesHighRole => "takes_high_role",
            Self::HandsLink => "hands_link",
            Self::MakesKey => "makes_key",
            Self::ChangesSignInRules => "changes_sign_in_rules",
            Self::OpensToOthers => "opens_to_others",
            Self::TakesInApp => "takes_in_app",
            Self::LetsInStranger => "lets_in_stranger",
            Self::ShortensLog => "shortens_log",
            Self::LosesForGood => "loses_for_good",
            Self::TakesFromMany => "takes_from_many",
            Self::TakesFromOthers => "takes_from_others",
            Self::StopsSignIn => "stops_sign_in",
            Self::SendsElsewhere => "sends_elsewhere",
            Self::ChangesWhoIsWho => "changes_who_is_who",
            Self::ChangesAppAccounts => "changes_app_accounts",
            Self::ChangesWayIn => "changes_way_in",
            Self::ChangesMail => "changes_mail",
            Self::ChangesSignInPage => "changes_sign_in_page",
            Self::ChangesApproval => "changes_approval",
            Self::ChangesLeaving => "changes_leaving",
            Self::EndsOrganization => "ends_organization",
        }
    }
}

/// Where an app has people sent once they are signed in, with a space between two of them.
const REDIRECTS: &str = "oidc.redirect_addresses";

/// Whether an app has to prove that it began the sign-in itself.
pub(crate) const PKCE: &str = "oidc.pkce_required";
/// Whether an app's refresh token goes on working when the person signs out.
pub(crate) const OUTLASTS: &str = "oidc.outlasts_sign_out";
/// Whether a front check refuses a visitor who sends one of Hallkeep's own headers.
pub(crate) const REFUSES_HEADERS: &str = "refuse_sent_headers";
/// Where an app is told that somebody signed out. Empty when it is not told.
pub(crate) const TOLD_OF_SIGN_OUT: &str = "oidc.tell_sign_out_address";
/// From where a front check's proxy may ask.
pub(crate) const NETWORKS: &str = "proxy_networks";

/// Whether a proxy can ask from an address that it could not ask from. Each is a list of networks with a space between
/// two, and none listed is from anywhere. What cannot be read counts as further.
pub fn reaches_further(from: &str, to: &str) -> bool {
    let read = |one: &str| one.parse::<IpNet>().ok();
    let had: Vec<Option<IpNet>> = from.split_whitespace().map(read).collect();
    let within = |new: IpNet| had.iter().flatten().any(|had| had.contains(&new));
    !had.is_empty()
        && (to.trim().is_empty()
            || !to
                .split_whitespace()
                .all(|new| read(new).is_some_and(within)))
}

/// The settings of an app by which people are sent somewhere: after signing in, also by SAML, from the list
/// of their apps, and to where its front check stands. This is how each is called where a change is written
/// down.
pub const LEADS: [&str; 4] = [REDIRECTS, saml::ADDRESSES, "launch_address", "host"];

/// The host in an address with the way of asking and the port, all of which make another place of it. What
/// an app on a phone has is no host, and counts as a whole.
pub fn origin_in(address: &str) -> &str {
    let Some((way, rest)) = address.split_once("://") else {
        return address;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let length = way.len() + 3 + host.len();
    address.get(..length).unwrap_or(address)
}

/// Where a setting sends people. Nowhere, for one that sends nobody.
pub fn origins_in(field: &str, value: &str) -> BTreeSet<String> {
    let each = value.split(' ').filter(|address| !address.is_empty());
    match field {
        "host" => each.map(origin_of).collect(),
        field if LEADS.contains(&field) => each.map(|one| origin_in(one).to_owned()).collect(),
        _ => BTreeSet::new(),
    }
}

/// How the settings of signing up are called where a change is written down.
pub const SIGN_UP_DOMAINS: &str = "sign_up.domains";
pub const SIGN_UP_WAITS: &str = "sign_up.waits";
pub const SIGN_UP_OWN: &str = "sign_up.own";
/// Whether anybody can at all, as a plan says it. The log has entries of their own for that.
pub const SIGN_UP_OPEN: &str = "sign_up.open";

/// Whether anybody can sign up by this who could not, or gets in at once who waited. The last domain that is taken
/// off the list opens it to all. Of several changes one that lets in more is enough.
fn lets_more_sign_up(changes: &[Change]) -> bool {
    changes.iter().any(|change| match change.field.as_str() {
        SIGN_UP_DOMAINS => {
            let [from, to] = [&change.from, &change.to].map(|all| {
                let each = all.split(' ').filter(|one| !one.is_empty());
                each.collect::<BTreeSet<_>>()
            });
            !from.is_empty() && (to.is_empty() || !to.is_subset(&from))
        }
        SIGN_UP_WAITS => change.to != "true",
        // Whoever signs up is somebody else then: an owner, or one among the others.
        SIGN_UP_OWN => true,
        // Of what is not known here it is not known either.
        _ => true,
    })
}

/// The setting of an organization that says whether what its agents do waits.
pub const NEED_APPROVAL: &str = "agents_need_approval";

/// What goes with an app that is removed and that nobody can make again, also not by adding the app again. What
/// else goes, such as who has access, an admin or an agent can give again.
///
/// Whatever is kept with an app from now on and is lost with it gets a field here. Each place that takes this
/// apart names all of them, so none is forgotten where it is counted, asked about or told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ForGood {
    /// How many people the app knows by an id of their own: one that an admin gave them there, or that they had
    /// before the app came to Hallkeep.
    pub ids: usize,
    /// How it signs people in by SAML, its addresses and its certificates, once somebody came to it so or has an
    /// id of their own there. Before that, whoever set it up can do so again.
    pub saml: bool,
    /// Of how many people an account there is known, or was when it was connected before, or an address by which there
    /// can be one. People said yes to it, or it is found again only for those who are still here: nobody closes the
    /// account of whoever has left.
    pub accounts: usize,
    /// Whether one of these accounts is known by its id. A yes to a known account goes too then. A yes to what a
    /// preview showed is not counted, since a person can say it again.
    pub accounts_known: bool,
}

impl ForGood {
    pub fn is_nothing(&self) -> bool {
        let Self {
            ids,
            saml,
            accounts,
            accounts_known,
        } = *self;
        ids == 0 && !saml && accounts == 0 && !accounts_known
    }

    /// Whether something goes of a kind that is not among these. How much of each is no matter.
    pub fn has_more_than(&self, known: &Self) -> bool {
        let Self {
            ids,
            saml,
            accounts,
            accounts_known,
        } = known.kinds();
        let goes = self.kinds();
        goes.ids > ids
            || goes.saml && !saml
            || goes.accounts > accounts
            || goes.accounts_known && !accounts_known
    }

    /// Of what there is something, without how much.
    pub fn kinds(self) -> Self {
        let Self {
            ids,
            saml,
            accounts,
            accounts_known,
        } = self;
        Self {
            ids: ids.min(1),
            saml,
            accounts: accounts.min(1),
            accounts_known,
        }
    }
}

impl Event {
    /// Why a change that writes this can be risky. Whom it is about is judged beside this, in
    /// [`Did::risk_of`], and so is how many people lose something.
    pub fn risk(&self) -> Option<Risk> {
        let gives = |role: Role| match role {
            Role::Owner => Some(Risk::MakesOwner),
            Role::Admin => Some(Risk::MakesAdmin),
            Role::Helper | Role::Auditor | Role::Member => None,
        };
        match self {
            Self::RoleGiven { role, .. } => gives(*role),
            Self::InvitationMade { role, handed, .. } => {
                gives(*role).or(handed.then_some(Risk::HandsLink))
            }
            Self::RoleTaken { role, .. } => (*role >= Role::Admin).then_some(Risk::TakesHighRole),
            Self::MembershipEnded { roles, .. } => {
                let high = roles.iter().any(|role| *role >= Role::Admin);
                high.then_some(Risk::TakesHighRole)
            }
            Self::KeyMade {
                role, read_only, ..
            } => {
                // One that was written before it said so is as good as the highest.
                let changes = role.is_none_or(|role| role >= Role::Admin) && !read_only;
                changes.then_some(Risk::MakesKey)
            }
            Self::SignInRulesChanged { .. } => Some(Risk::ChangesSignInRules),
            Self::OrganizationEnded { .. } => Some(Risk::EndsOrganization),
            // The app finds its customer by the id that it has for it, and with it all that it keeps of them. So
            // one that is changed or taken off, and one that another customer had, say who is who. A new
            // customer under such an id is left to open the app, as any other does: it waits all the same.
            Self::CustomerChanged { was: Some(_), .. }
            | Self::CustomerChanged {
                had_by: Some(_), ..
            } => Some(Risk::ChangesWhoIsWho),
            Self::AppOffered { .. }
            | Self::OrganizationMade {
                for_app: Some(_), ..
            }
            | Self::SignUpTurnedOn { .. }
            | Self::OutsideLoginOpened { .. }
            | Self::CustomerMakingTurnedOn { .. }
            | Self::DomainJoinsChanged { joins: true, .. } => Some(Risk::OpensToOthers),
            Self::SignUpChanged { changes, .. } => {
                lets_more_sign_up(changes).then_some(Risk::OpensToOthers)
            }
            Self::AppOfferAnswered { accepted: true, .. } => Some(Risk::TakesInApp),
            Self::MailSettingsChanged { .. } | Self::MailSettingsRemoved => Some(Risk::ChangesMail),
            Self::AppChanged { .. }
            | Self::AppSecretMade { .. }
            | Self::FrontCheckAdded { .. }
            | Self::FrontCheckChanged { .. }
            | Self::ProxyKeyMade { .. }
            | Self::FrontCheckEnded { .. } => {
                if self.decides_over_accounts() {
                    Some(Risk::ChangesAppAccounts)
                } else if !self.new_hosts().is_empty() {
                    Some(Risk::SendsElsewhere)
                } else if self.changes_who_is_who() {
                    Some(Risk::ChangesWhoIsWho)
                } else if self.asks_less() {
                    Some(Risk::ChangesSignInRules)
                } else {
                    self.stops_sign_in().then_some(Risk::StopsSignIn)
                }
            }
            Self::MemberChanged { changes, .. } => {
                let address = changes.iter().any(|change| change.field == "address");
                address.then_some(Risk::ChangesWayIn)
            }
            Self::RecoveryStarted { .. } => Some(Risk::ChangesWayIn),
            Self::LeaveDateSet { .. } | Self::LeaveDateTakenBack { .. } => {
                Some(Risk::ChangesLeaving)
            }
            Self::AppRemoved { for_good, .. } => {
                (!for_good.is_nothing()).then_some(Risk::LosesForGood)
            }
            // It can have been open to customers once. Whether their people connected anything is not known here.
            Self::OutsideLoginRemoved { set_up, let_in, .. } => {
                if KnownServer::from_kind(&set_up.kind).is_some() {
                    Some(Risk::LosesForGood)
                } else {
                    // What was let in by it can no longer be found, and whoever was connected has one way in fewer.
                    was_used(let_in.as_ref()).then_some(Risk::ChangesSignInRules)
                }
            }
            Self::SamlPersonIdChanged { .. } => Some(Risk::ChangesWhoIsWho),
            // Each app has the certificate, and not every one is known to have the next.
            Self::SamlKeyActivated { apps_stay, .. } => (!apps_stay).then_some(Risk::StopsSignIn),
            Self::SamlAppKeyChanged { .. } => Some(Risk::StopsSignIn),
            Self::OutsideLoginTurnedOff { .. } | Self::OutsideLoginClosed { .. } => {
                Some(Risk::ChangesSignInRules)
            }
            // Somebody's way in goes, and the account is free for another to connect.
            Self::OutsideAccountRemoved { .. } => Some(Risk::ChangesWhoIsWho),
            Self::OutsideLoginTurnedOn { .. } => Some(Risk::BelievesOthers),
            Self::OutsideLoginChanged { .. } => self.of_login_in_use().map(|does| match does {
                InUse::BelievesAnother => Risk::BelievesOthers,
                InUse::EndsWhatItProved => Risk::ChangesSignInRules,
                InUse::MayStop { .. } => Risk::StopsSignIn,
            }),
            // Accounts that are there become the people's whose address is in them.
            Self::AccountsAgreed { .. } => Some(Risk::ChangesAppAccounts),
            Self::AccountAnswered { .. } => Some(Risk::ChangesWhoIsWho),
            // Whoever the real app knew by the others, it knows by this one.
            Self::SamlIdShared { .. } => Some(Risk::ChangesWhoIsWho),
            Self::OrganizationChanged { changes } => {
                let shorter = |from: &str, to: &str| match (from.parse(), to.parse::<u32>()) {
                    (Ok(from), Ok(to)) => to < from,
                    _ => true,
                };
                if changes.iter().any(|change| change.field == NEED_APPROVAL) {
                    return Some(Risk::ChangesApproval);
                }
                let shortens = changes.iter().any(|change| {
                    change.field == "audit_kept_days" && shorter(&change.from, &change.to)
                });
                shortens.then_some(Risk::ShortensLog)
            }
            // A colour cannot say anything, and what is taken away leads and says nothing. A picture and
            // a line can say anything.
            Self::LookChanged { changes, .. } => {
                let says = |change: &Change| {
                    let speaks = change.field == "line" || change.field.starts_with("picture");
                    (speaks || change.field.ends_with("_address")) && !change.to.is_empty()
                };
                changes.iter().any(says).then_some(Risk::ChangesSignInPage)
            }
            // Each by its name, so that whoever adds a kind has to say whether it waits.
            Self::AppOfferAnswered {
                accepted: false, ..
            }
            | Self::SessionStarted { .. }
            | Self::SessionSteppedUp { .. }
            | Self::SessionEnded
            | Self::SignInRefused { .. }
            | Self::PasskeyAdded
            | Self::AppOpened { .. }
            | Self::AppRefused { .. }
            | Self::AppRequestRefused { .. }
            | Self::OrganizationBroughtBack { .. }
            | Self::DatabaseRestored { .. }
            // No agent asks for it: only an owner who is there knows it.
            | Self::RestoreLookedThrough
            | Self::OrganizationMade { for_app: None, .. }
            | Self::SignedUp { .. }
            | Self::JoinedByOutsideLogin { .. }
            // Only Hallkeep itself writes it.
            | Self::AccountDeletionSent { .. }
            // No agent asks for it: only an owner who is there takes out a name.
            | Self::NameRemoved { .. }
            // It changes nothing but the report.
            | Self::DepartureTicked { .. }
            | Self::DepartureUnticked { .. }
            | Self::AccountStays { .. }
            | Self::AccountWriteSent { .. }
            | Self::AccountWritten { .. }
            | Self::SignUpTurnedOff { .. }
            | Self::CustomerMakingTurnedOff { .. }
            | Self::CustomerChanged {
                was: None,
                had_by: None,
                ..
            }
            | Self::CustomerInvited { .. }
            | Self::RecoveryLinkMade { .. }
            | Self::GroupAdded { .. }
            | Self::GroupRemoved { .. }
            | Self::GroupMemberAdded { .. }
            | Self::GroupMemberRemoved { .. }
            | Self::AppAdded { .. }
            | Self::AccessGiven { .. }
            | Self::AccessTaken { .. }
            | Self::AgentAdded { .. }
            | Self::KeyEnded { .. }
            | Self::RingKeyAdded
            | Self::RingKeyLost { .. }
            | Self::SigningKeyAdded { .. }
            | Self::SigningKeyActivated { .. }
            | Self::SigningKeyRetired { .. }
            | Self::SigningKeyRemoved { .. }
            | Self::TriesRefused { .. }
            | Self::AppSignedOut { .. }
            | Self::RefreshReplayed { .. }
            | Self::SignOutNotTold { .. }
            | Self::PasskeyRemoved
            | Self::PasswordSet
            | Self::PasswordRemoved
            | Self::SecondStepSet
            | Self::SecondStepRemoved
            | Self::RecoveryCodesMade
            | Self::RecoveryCodesRemoved { .. }
            | Self::SignedOutElsewhere
            | Self::RecoveryStopped { .. }
            | Self::Recovered
            // The program's own, when a date has come.
            | Self::LeaveDateHeld { .. }
            // 42g. A domain of their own opens nothing by itself.
            | Self::DomainAdded { .. }
            | Self::DomainProven { .. }
            | Self::DomainLost { .. }
            | Self::DomainRemoved { .. }
            | Self::DomainJoinsChanged { joins: false, .. }
            | Self::InvitationEnded { .. }
            | Self::InvitationAccepted { .. }
            // Only whoever runs the machine does the last two, once an owner has said yes in person.
            | Self::MoveAgreed { .. }
            | Self::MemberBrought { .. }
            | Self::BroughtPasswordEnded { .. }
            | Self::BroughtNameChanged { .. }
            | Self::AppPersonIdKept { .. }
            // Only whoever runs the machine does these two.
            | Self::AddressTakenBack { .. }
            | Self::HostFreed { .. }
            | Self::AddressVouched { .. }
            | Self::AddressGivenUp { .. }
            | Self::GroupChanged { .. }
            | Self::AppRoleAdded { .. }
            | Self::AppRoleChanged { .. }
            | Self::AppRoleRemoved { .. }
            | Self::AppClosedTo { .. }
            | Self::PlanApplied { .. }
            // Whoever asks is a person, and a no leaves everything as it is.
            | Self::AccessAsked { .. }
            | Self::AccessDeclined { .. }
            | Self::ApprovalAsked { .. }
            | Self::ApprovalAnswered { .. }
            | Self::AgentEnded { .. }
            // Nothing is signed with either.
            | Self::SamlKeyAdded { .. }
            | Self::SamlKeyEnded { .. }
            // One that is off believes nobody and lets nobody in, and of one that is on only the title changes.
            // Whoever makes it possible to turn one on says here that it waits: see the ticket (44, section 4).
            | Self::OutsideLoginAdded { .. }
            | Self::OutsideLoginTried { .. }
            // Of somebody's own, who has shown who they are, and what did not happen.
            | Self::OutsideLoginConnected { .. }
            | Self::OutsideLoginUsed { .. }
            | Self::OutsideLoginRefused { .. }
            | Self::OutsideLoginDisconnected { .. }
            | Self::OutsideLoginFailed { .. }
            // It says what was not done.
            | Self::SamlNameRefused { .. }
            | Self::SamlAnswerTooLong { .. } => None,
        }
    }

    /// Where whoever opens an app can be sent with this and could not by the same setting before, as
    /// [`origin_in`] has it. The app can have it by another setting: see [`Did::risk_of`].
    pub fn new_hosts(&self) -> BTreeSet<String> {
        let changes = match self {
            Self::FrontCheckAdded { host, .. } => return BTreeSet::from([origin_of(host)]),
            Self::AppChanged { changes, .. } | Self::FrontCheckChanged { changes, .. } => changes,
            _ => return BTreeSet::new(),
        };
        let mut new = BTreeSet::new();
        for change in changes {
            let before = origins_in(&change.field, &change.from);
            let now = origins_in(&change.field, &change.to);
            new.extend(now.difference(&before).cloned());
        }
        new
    }

    /// Whether it says anew what becomes of the accounts that people have in the app.
    pub fn decides_over_accounts(&self) -> bool {
        matches!(self, Self::AppChanged { changes, .. } if decides_over_accounts(changes))
    }

    /// Whether somebody is another one at the app after this, or can do something else there.
    pub fn changes_who_is_who(&self) -> bool {
        let Self::AppChanged { changes, .. } = self else {
            return matches!(
                self,
                Self::SamlPersonIdChanged { .. }
                    | Self::AppSecretMade {
                        without_ids: true,
                        ..
                    }
            );
        };
        changes.iter().any(|change| {
            saml::NAMES.contains(&change.field.as_str())
                || change.field == saml::ATTRIBUTE && decides_otherwise(change)
        })
    }

    /// Whether an app lets people in from now on who did not sign in as it asks, or less is asked at the door to it, or
    /// it keeps somebody who has signed out.
    ///
    /// Whoever adds a setting to an app or its connection says here whether one of its values asks less.
    pub fn asks_less(&self) -> bool {
        let less = |one: &Change| match one.field.as_str() {
            saml::ANSWERS_ANYWAY | OUTLASTS => one.to == "true",
            PKCE | saml::CHECKS_REQUESTS | REFUSES_HEADERS => one.to == "false",
            NETWORKS => reaches_further(&one.from, &one.to),
            // Where it was told until now, it is told no more, whether or not another address stands there.
            TOLD_OF_SIGN_OUT => !one.from.is_empty(),
            _ => false,
        };
        match self {
            Self::AppChanged { changes, .. } | Self::FrontCheckChanged { changes, .. } => {
                changes.iter().any(less)
            }
            // One that was ended can be put back, and asks then what it is told to: headers can be let through from the
            // start, and no networks are named unless somebody names them again.
            Self::FrontCheckAdded {
                takes_sent_headers, ..
            } => *takes_sent_headers,
            Self::FrontCheckEnded { proxy_networks, .. } => !proxy_networks.is_empty(),
            _ => false,
        }
    }

    /// Whether it waits for a person also where agents do everything else at once. Somebody can open at an app what
    /// was somebody's: by the id that this one had there, or since it is another app that takes the place of the
    /// one they had, and whose it was is all that says whether that is right. Or strangers come in from then on,
    /// or a server that strangers reach makes organizations from then on.
    /// Or somebody is to leave on a date, or no longer is: that takes nothing on the day, however many.
    pub fn always_waits(&self) -> bool {
        match self {
            Self::SamlPersonIdChanged { was, .. } => !was.is_empty(),
            Self::CustomerChanged { was, had_by, .. } => was.is_some() || had_by.is_some(),
            Self::OrganizationMade { had_by, .. } => had_by.is_some(),
            // It is the first and only look at whose account is whose in the app, or at what is deleted.
            Self::SamlIdShared { .. }
            | Self::AccountsAgreed { .. }
            | Self::AccountAnswered { .. }
            | Self::SignUpTurnedOn { .. }
            | Self::OutsideLoginOpened { .. }
            | Self::CustomerMakingTurnedOn { .. }
            | Self::DomainJoinsChanged { joins: true, .. }
            | Self::LeaveDateSet { .. }
            | Self::LeaveDateTakenBack { .. }
            // Everybody who comes by it is out at that moment, or somebody else says who anybody is.
            | Self::OutsideLoginTurnedOff { .. }
            | Self::OutsideLoginClosed { .. }
            | Self::OutsideLoginTurnedOn { .. }
            | Self::OutsideAccountRemoved { .. } => true,
            Self::OutsideLoginRemoved { set_up, let_in, .. } => {
                was_used(let_in.as_ref()) || KnownServer::from_kind(&set_up.kind).is_some()
            }
            Self::OutsideLoginChanged { .. } => self.of_login_in_use().is_some(),
            // An owner had everybody come through the outside login, and from then on nobody has to.
            Self::SignInRulesChanged { changes } => changes
                .iter()
                .any(|one| one.field == "methods" && one.from == Method::OutsideLogin.as_str()),
            Self::SignUpChanged { changes, .. } => lets_more_sign_up(changes),
            // After that nobody is asked about whoever loses the app.
            Self::AppChanged { changes, .. } => provisioning::says_whose_workspace(changes),
            _ => false,
        }
    }

    /// What it does to an outside login by which people come in, or somebody is connected.
    fn of_login_in_use(&self) -> Option<InUse> {
        match self {
            Self::OutsideLoginChanged {
                changes, set_up, ..
            } => InUse::of(changes, set_up),
            _ => None,
        }
    }

    /// Whether somebody may be able to open an app by it who could open none before.
    pub fn lets_people_in(&self) -> bool {
        matches!(
            self,
            Self::AccessGiven { .. } | Self::GroupMemberAdded { .. }
        )
    }

    /// The one person that it does this for, where it is not for a whole group.
    pub fn whom_it_lets_in(&self) -> Option<&Named<MembershipId>> {
        match self {
            Self::AccessGiven {
                to: Holder::Person(one),
                ..
            }
            | Self::GroupMemberAdded { member: one, .. } => Some(one),
            _ => None,
        }
    }

    /// A date for an owner or an admin takes a sign-in from the last minutes, as their end now does. A date for
    /// anybody else takes none of a person, as their end takes none.
    pub fn is_date_of_an_admin(&self) -> bool {
        matches!(self, Self::LeaveDateSet { roles, .. } | Self::LeaveDateTakenBack { roles, .. }
            if roles.iter().any(|role| *role >= Role::Admin))
    }

    /// The name of its kind, of those that are asked about for one reason and are not one thing.
    fn kind_to_tell(&self) -> Option<&'static str> {
        Some(match self {
            Self::OrganizationMade { .. } => "organization_made",
            Self::SignUpTurnedOn { .. } => "sign_up_turned_on",
            Self::SignUpChanged { .. } => "sign_up_changed",
            Self::CustomerMakingTurnedOn { .. } => "customer_making_turned_on",
            Self::DomainJoinsChanged { .. } => "domain_joins_changed",
            Self::AppOffered { .. } => "app_offered",
            Self::FrontCheckEnded { .. } => "front_check_ended",
            Self::OutsideLoginOpened { .. } => "outside_login_opened",
            Self::OutsideLoginClosed { .. } => "outside_login_closed",
            Self::OutsideLoginTurnedOff { .. } => "outside_login_turned_off",
            Self::OutsideLoginRemoved { .. } => "outside_login_removed",
            _ => return None,
        })
    }

    /// The same as the log has it: what is told of an outside login to whoever says yes is for nobody who reads the
    /// log.
    pub fn as_logged(&self) -> Cow<'_, Self> {
        match self {
            Self::OutsideLoginTurnedOff {
                let_in: Some(_), ..
            }
            | Self::OutsideLoginRemoved {
                let_in: Some(_), ..
            } => Cow::Owned(self.without_counts()),
            Self::OutsideLoginTurnedOn {
                login,
                set_up,
                kept,
                names_are_addresses,
                before: Some(_),
            } => Cow::Owned(Self::OutsideLoginTurnedOn {
                login: login.clone(),
                set_up: set_up.clone(),
                kept: kept.clone(),
                names_are_addresses: *names_are_addresses,
                before: None,
            }),
            _ => Cow::Borrowed(self),
        }
    }

    /// The same without what is another number from one hour to the next, for the hash of what a yes is for.
    pub fn without_counts(&self) -> Self {
        let mut same = self.clone();
        match &mut same {
            Self::SamlIdShared { others, .. } => {
                for one in others {
                    one.people = 0;
                }
            }
            // People come to the app until it goes, and the yes is to what it takes along.
            Self::AppRemoved { for_good, .. } => *for_good = for_good.kinds(),
            Self::SamlKeyActivated {
                given: Some(given), ..
            } => given.more = 0,
            // Whoever turns one off means it, however many come by it until then.
            Self::OutsideLoginTurnedOff { let_in, .. }
            | Self::OutsideLoginRemoved { let_in, .. } => *let_in = None,
            Self::OutsideLoginTurnedOn {
                before: Some(before),
                ..
            } => before.owners = None,
            _ => {}
        }
        if let Self::AppChanged { changes, .. } = &mut same {
            for change in changes.iter_mut().filter(|one| provisioning::is_count(one)) {
                change.from.clear();
            }
        }
        same
    }

    /// Whether an app takes sign-ins at none of the addresses where it did.
    pub fn replaces_every_address(&self) -> bool {
        let Self::AppChanged { changes, .. } = self else {
            return false;
        };
        changes.iter().any(|change| {
            let kept = |to| change.from.split(' ').any(|from| from == to);
            [REDIRECTS, saml::ADDRESSES].contains(&change.field.as_str())
                && !change.from.is_empty()
                && !change.to.split(' ').any(kept)
        })
    }

    /// Whether nobody can sign in to the app with this until something is changed at the app too: it has
    /// another secret or key, or none of the addresses that it had, or with SAML something else that the app
    /// holds an answer against, or it is held again to a wish that may not be met.
    pub fn stops_sign_in(&self) -> bool {
        match self {
            Self::AppSecretMade { .. }
            | Self::ProxyKeyMade { .. }
            | Self::FrontCheckEnded { .. } => true,
            Self::AppChanged { changes, .. } => {
                let held = |change: &Change| {
                    // Requests that are not looked at any more stop nobody.
                    let checks_no_more =
                        change.field == saml::CHECKS_REQUESTS && change.to == "false";
                    saml::HELD.contains(&change.field.as_str()) && !checks_no_more
                        || change.field == saml::ANSWERS_ANYWAY && change.to != "true"
                };
                self.replaces_every_address() || changes.iter().any(held)
            }
            _ => false,
        }
    }

    /// Each thing with a name in it that an agent can have changed: of which kind it is, its id, and the
    /// name. A role in an app has the id of the app.
    pub fn names(&self) -> Vec<(KnownKind, Uuid, &str)> {
        type Name<'a> = (KnownKind, Uuid, &'a str);
        fn person(who: &Named<MembershipId>) -> Name<'_> {
            (KnownKind::Person, who.id.as_uuid(), &who.name)
        }
        fn group(group: &Mention<GroupId>) -> Name<'_> {
            (KnownKind::Group, group.id.as_uuid(), &group.title)
        }
        fn app(app: &Mention<AppId>) -> Name<'_> {
            (KnownKind::App, app.id.as_uuid(), &app.title)
        }
        fn role_of<'a>(app: &Mention<AppId>, role: &'a str) -> Name<'a> {
            (KnownKind::AppRole, app.id.as_uuid(), role)
        }
        let mut names: Vec<Name<'_>> = self.about_app().map(app).into_iter().collect();
        match self {
            Self::RoleGiven { to: member, .. }
            | Self::RoleTaken { from: member, .. }
            | Self::MembershipEnded { member, .. }
            | Self::LeaveDateSet { member, .. }
            | Self::LeaveDateTakenBack { member, .. }
            | Self::LeaveDateHeld { member, .. }
            | Self::NameRemoved { member, .. }
            | Self::DepartureTicked { member, .. }
            | Self::DepartureUnticked { member, .. }
            | Self::MemberChanged { member, .. }
            | Self::AddressVouched { member }
            | Self::AddressTakenBack { member }
            | Self::InvitationAccepted { member, .. }
            | Self::MemberBrought { member, .. }
            | Self::BroughtPasswordEnded { member }
            | Self::BroughtNameChanged { member }
            | Self::AppPersonIdKept { member, .. }
            | Self::SignedUp { member, .. }
            | Self::JoinedByOutsideLogin { member, .. }
            | Self::OutsideAccountRemoved { member, .. }
            | Self::RecoveryStarted { member }
            | Self::RecoveryStopped { member }
            | Self::AccessAsked { member, .. }
            | Self::AccessDeclined { member, .. }
            | Self::AccountDeletionSent { member, .. }
            | Self::AccountStays { member, .. }
            | Self::AccountWriteSent { member, .. }
            | Self::AccountWritten { member, .. }
            | Self::RecoveryLinkMade { owner: member } => names.push(person(member)),
            Self::AccountsAgreed { not_theirs, .. } => {
                names.extend(not_theirs.first.iter().map(person));
            }
            Self::AccountAnswered {
                member,
                had_by,
                beside,
                ..
            } => {
                names.push(person(member));
                names.extend(had_by.iter().chain(beside).map(person));
            }
            Self::SamlPersonIdChanged {
                member, was, there, ..
            } => {
                names.push(person(member));
                names.extend(there.iter().map(|one| app(&one.app)));
                let was = was.iter().filter(|was| was.id != member.id);
                names.extend(
                    was.map(|was| (KnownKind::Person, was.id.as_uuid(), was.name.as_str())),
                );
            }
            Self::SamlIdShared { others, .. } => {
                names.extend(others.iter().map(|one| app(&one.app)))
            }
            Self::GroupAdded { group: one }
            | Self::GroupChanged { group: one, .. }
            | Self::GroupRemoved { group: one } => names.push(group(one)),
            Self::GroupMemberAdded { group: one, member }
            | Self::GroupMemberRemoved { group: one, member } => {
                names.extend([person(member), group(one)]);
            }
            Self::AccessGiven {
                app, to: who, role, ..
            }
            | Self::AccessTaken {
                app,
                from: who,
                role,
                ..
            } => {
                names.push(match who {
                    Holder::Person(member) => person(member),
                    Holder::Group(one) => group(one),
                });
                names.extend(role.iter().map(|role| role_of(app, role)));
            }
            Self::AppRoleAdded { app, role }
            | Self::AppRoleChanged { app, role, .. }
            | Self::AppRoleRemoved { app, role } => names.push(role_of(app, role)),
            Self::InvitationMade {
                groups,
                app: opens,
                app_role,
                ..
            } => {
                names.extend(groups.iter().map(group));
                names.extend(opens.iter().map(app));
                let role = opens.as_ref().zip(app_role.as_ref());
                names.extend(role.map(|(app, role)| role_of(app, role)));
            }
            Self::OutsideLoginTurnedOn {
                before: Some(before),
                ..
            } => names.extend(
                before
                    .believes
                    .iter()
                    .flat_map(Believed::people)
                    .map(person),
            ),
            Self::KeyMade {
                apps: Some(apps), ..
            } => names.extend(apps.iter().map(app)),
            Self::AppAdded { app: one }
            | Self::AppOfferAnswered { app: one, .. }
            | Self::LookChanged { app: Some(one), .. } => {
                names.push(app(one));
            }
            Self::ApprovalAsked { about, .. } => {
                names.extend(about.member.iter().map(person));
                names.extend(about.app.iter().map(app));
            }
            Self::ApprovalAnswered { of, .. } => {
                names.extend(of.about.member.iter().map(person));
                names.extend(of.about.app.iter().map(app));
            }
            _ => {}
        }
        names
    }

    /// The least role that may make this change, of those that may make any.
    fn needs(&self) -> Role {
        let owner = match self {
            Self::RoleGiven { role, .. }
            | Self::RoleTaken { role, .. }
            | Self::InvitationMade { role, .. }
            | Self::AgentAdded { role, .. } => *role == Role::Owner,
            Self::KeyMade { role, .. } => role.is_none_or(|role| role == Role::Owner),
            Self::MembershipEnded { roles, .. }
            | Self::LeaveDateSet { roles, .. }
            | Self::LeaveDateTakenBack { roles, .. } => roles.contains(&Role::Owner),
            Self::OrganizationChanged { .. } => self.risk() == Some(Risk::ShortensLog),
            Self::OrganizationEnded { .. } | Self::OutsideLoginTurnedOn { .. } => true,
            Self::OutsideLoginChanged { .. } => {
                self.of_login_in_use().is_some_and(InUse::takes_an_owner)
            }
            _ => false,
        };
        if owner { Role::Owner } else { Role::Admin }
    }

    /// Whom it changes, when that takes a role that reaches theirs. Whoever is given what somebody else was
    /// called at an app is them there, and so is whoever is given their account.
    pub fn changes_people(&self) -> Vec<MembershipId> {
        match self {
            Self::RoleGiven { to: member, .. }
            | Self::RoleTaken { from: member, .. }
            | Self::MemberChanged { member, .. }
            | Self::OutsideAccountRemoved { member, .. }
            | Self::RecoveryStarted { member } => vec![member.id],
            Self::SamlPersonIdChanged { member, was, .. } => {
                let was = was.iter().map(|was| was.id);
                was.chain([member.id]).collect()
            }
            Self::AccountAnswered {
                member,
                had_by,
                beside,
                ..
            } => {
                let others = had_by.iter().chain(beside);
                others.chain([member]).map(|one| one.id).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The customer that had an app's id before, so that whoever shows it can say what it is called.
    pub fn had_by_mut(&mut self) -> Option<&mut HadBy> {
        match self {
            Self::OrganizationMade { had_by, .. } | Self::CustomerChanged { had_by, .. } => {
                had_by.as_mut()
            }
            _ => None,
        }
    }

    /// The app that it is about, for a key that is good for named apps alone.
    pub fn app(&self) -> Option<AppId> {
        self.about_app().map(|app| app.id)
    }

    fn about_app(&self) -> Option<&Mention<AppId>> {
        match self {
            Self::AppChanged { app, .. }
            | Self::AppRemoved { app, .. }
            | Self::AppSecretMade { app, .. }
            | Self::AccessGiven { app, .. }
            | Self::AccessTaken { app, .. }
            | Self::AppRoleAdded { app, .. }
            | Self::AppRoleChanged { app, .. }
            | Self::AppRoleRemoved { app, .. }
            | Self::AppOffered { app, .. }
            | Self::AppClosedTo { app, .. }
            | Self::FrontCheckAdded { app, .. }
            | Self::FrontCheckChanged { app, .. }
            | Self::ProxyKeyMade { app }
            | Self::HostFreed { app, .. }
            | Self::AccessAsked { app, .. }
            | Self::AccessDeclined { app, .. }
            | Self::SamlPersonIdChanged { app, .. }
            | Self::SamlAppKeyChanged { app, .. }
            | Self::AppPersonIdKept { app, .. }
            | Self::SamlNameRefused { app, .. }
            | Self::SamlAnswerTooLong { app }
            | Self::SamlIdShared { app, .. }
            | Self::AccountsAgreed { app, .. }
            | Self::AccountAnswered { app, .. }
            | Self::AccountDeletionSent { app, .. }
            | Self::AccountStays { app, .. }
            | Self::AccountWriteSent { app, .. }
            | Self::AccountWritten { app, .. }
            | Self::SignedUp { app, .. }
            | Self::LookChanged { app: Some(app), .. }
            | Self::SignUpTurnedOn { app, .. }
            | Self::SignUpTurnedOff { app }
            | Self::CustomerMakingTurnedOn { app }
            | Self::CustomerMakingTurnedOff { app }
            | Self::SignUpChanged { app, .. }
            | Self::OutsideLoginOpened { app, .. }
            | Self::OutsideLoginClosed { app, .. }
            | Self::CustomerChanged { app, .. }
            | Self::CustomerInvited { app, .. }
            | Self::FrontCheckEnded { app, .. } => Some(app),
            Self::OrganizationMade { for_app, .. } => for_app.as_ref(),
            _ => None,
        }
    }

    /// Whether it says only that something was asked for or done, and changes nothing by itself.
    pub fn only_says(&self) -> bool {
        matches!(
            self,
            Self::PlanApplied { .. } | Self::ApprovalAsked { .. } | Self::ApprovalAnswered { .. }
        )
    }

    /// Whether a key that is good for these apps alone may write this.
    pub fn is_within(&self, apps: &BTreeSet<AppId>) -> bool {
        // The login is of the whole organization, whichever app it is opened to.
        let of_login = matches!(
            self,
            Self::OutsideLoginOpened { .. } | Self::OutsideLoginClosed { .. }
        );
        self.only_says() || !of_login && self.app().is_some_and(|app| apps.contains(&app))
    }

    /// What was made with this, whose id is another one each time that the same is asked for.
    pub fn made(&self) -> Option<Uuid> {
        match self {
            Self::AppAdded { app } => Some(app.id.as_uuid()),
            Self::GroupAdded { group } => Some(group.id.as_uuid()),
            Self::AgentAdded { agent, .. } => Some(agent.id.as_uuid()),
            Self::KeyMade { key, .. } => Some(key.as_uuid()),
            Self::InvitationMade { invitation, .. } => Some(invitation.as_uuid()),
            // The first one is made with the first app that uses SAML.
            Self::SamlKeyAdded { key } => Some(key.as_uuid()),
            Self::OutsideLoginAdded { login, .. } => Some(login.id.as_uuid()),
            Self::OrganizationMade { organization, .. } => Some(organization.id.as_uuid()),
            // Applying the same file again takes another plan.
            Self::PlanApplied { plan, .. } => Some(plan.as_uuid()),
            _ => None,
        }
    }
}

/// What a change did before it was undone, to be shown to whoever is asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Did {
    /// What it wrote in the organization's log.
    pub events: Vec<Event>,
    /// What it did to the people of other organizations, and whether they gain by it.
    pub elsewhere: Vec<(OrganizationId, Event, bool)>,
    /// Who of here cannot open an app any more that they could open before, or lost a role.
    pub lose: BTreeSet<MembershipId>,
    /// From whom else agents took something within a day, without having asked.
    pub lately: usize,
    /// Who has the apps that it is about.
    pub reach: BTreeMap<AppId, Reach>,
    /// What whoever it invites is to be called, where that was given. The log does not have it.
    pub names_given: Vec<String>,
    /// The accounts in an app that it says whose they are.
    pub accounts: Vec<AccountShown>,
    /// Who came by themselves and can open an app for the first time by it.
    pub strangers: Vec<Named<MembershipId>>,
    /// The role that reaches whoever it is about, where the log says how many they are and not who.
    pub takes: Option<Role>,
}

/// Who has an app, and where it sent them until now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// How many people of the organization can open it.
    pub people: usize,
    /// It is open to another organization too, whose people are not counted here.
    pub others: bool,
    /// Somebody was given it once, so that taking it from all and giving it back makes no new app of it.
    pub was_given: bool,
    /// Before the change, by any of its settings: see [`origin_in`].
    pub hosts: BTreeSet<String>,
}

impl Did {
    /// Why this part of it is risky, with whom it is about. An app that nobody has yet can be set up
    /// without a word, and one of which it is not known who has it cannot.
    pub fn risk_of(&self, event: &Event) -> Option<Risk> {
        // Of whoever is named and came by an invitation it is not said that they came from outside.
        let is_stranger = |one: &Named<MembershipId>| self.strangers.iter().any(|s| s.id == one.id);
        if !self.strangers.is_empty()
            && event.lets_people_in()
            && event.whom_it_lets_in().is_none_or(is_stranger)
        {
            return Some(Risk::LetsInStranger);
        }
        let risk = event.risk()?;
        // Nobody signs in with a key while nobody has an app that knows it.
        let nobody = SamlGiven::default();
        if matches!(event, Event::SamlKeyActivated { given: Some(given), .. } if *given == nobody) {
            return None;
        }
        // Whether anybody had the others is not known of those that are gone, and this one is often new.
        if matches!(event, Event::SamlIdShared { .. }) {
            return Some(risk);
        }
        let Some(app) = event.app() else {
            return Some(risk);
        };
        // Who somebody is at an app is asked about before anybody has it, too. So is what becomes of their
        // accounts, which can be there for longer than anybody here has had the app.
        if risk == Risk::ChangesAppAccounts
            || !matches!(
                event,
                Event::AppChanged { .. }
                    | Event::FrontCheckChanged { .. }
                    | Event::FrontCheckEnded { .. }
            ) && !matches!(risk, Risk::SendsElsewhere | Risk::StopsSignIn)
        {
            return Some(risk);
        }
        let is_new = |event: &Event| matches!(event, Event::AppAdded { app: new } if new.id == app);
        if self.events.iter().any(is_new) {
            return None;
        }
        let reach = self.reach.get(&app);
        let given = reach.is_none_or(|reach| reach.people > 0 || reach.others || reach.was_given);
        let is_new = |reach: &Reach| !event.new_hosts().is_subset(&reach.hosts);
        let sends = given && reach.is_none_or(is_new);
        let stops = reach.is_none_or(|reach| reach.people > MOST_LOSE_ACCESS || reach.others);
        if risk == Risk::SendsElsewhere && sends {
            Some(Risk::SendsElsewhere)
        } else if matches!(event, Event::SamlAppKeyChanged { .. }) {
            // However few have it: the app has the certificate, or lets nobody in.
            given.then_some(Risk::StopsSignIn)
        } else if event.changes_who_is_who() && given {
            Some(Risk::ChangesWhoIsWho)
        } else if event.asks_less() && given {
            Some(Risk::ChangesSignInRules)
        } else {
            (event.stops_sign_in() && stops).then_some(Risk::StopsSignIn)
        }
    }

    /// Why it is risky. Nothing when it is not.
    pub fn risks(&self) -> BTreeSet<Risk> {
        let risks = self.events.iter().filter_map(|event| self.risk_of(event));
        let mut risks: BTreeSet<_> = risks.collect();
        for (_, _, gain) in &self.elsewhere {
            risks.insert(if *gain {
                Risk::OpensToOthers
            } else {
                Risk::TakesFromOthers
            });
        }
        // Whichever part of it let them in, and also where none can be named for it.
        if !self.strangers.is_empty() {
            risks.insert(Risk::LetsInStranger);
        }
        if !self.lose.is_empty() && self.lose.len() + self.lately > MOST_LOSE_ACCESS {
            risks.insert(Risk::TakesFromMany);
        }
        risks
    }

    /// The least role of whoever may allow it.
    pub fn needs(&self) -> Role {
        let needs = self.events.iter().map(Event::needs);
        needs.chain(self.takes).fold(Role::Admin, Role::max)
    }
}

/// For so long it is told what a thing was called before.
pub const NAMES_TOLD: Duration = Duration::days(30);

/// What stands behind a name in a change. An agent can call an app or a person something harmless and
/// ask about them then, so whoever is asked is told what it is by what no agent changes alone, and what
/// it was called before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    /// Of a role in an app, that of the app.
    pub id: Uuid,
    pub kind: KnownKind,
    pub name: String,
    /// What it was called within [`NAMES_TOLD`], the last first. What it was called at the beginning is
    /// always among them, however often it got another name since.
    pub before: Vec<Before>,
    /// Of an app the hosts that it sends people to, and of a person their address.
    pub at: Vec<String>,
    /// The addresses that a person had, in the same way.
    pub was_at: Vec<Before>,
    /// How many people here have an app. It is told, and is no part of what they say yes to.
    pub people: Option<usize>,
    /// Of a person, how they came to be here. None of whoever left.
    pub came: Option<Came>,
    /// Of a person who had left before this change. Where their name was taken out since, there is no address.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub left_at: Option<OffsetDateTime>,
}

impl Known {
    /// Whether it had another name or address lately, or is a person. Of the others there is little to say.
    pub fn is_told(&self) -> bool {
        !self.before.is_empty() || !self.was_at.is_empty() || self.kind == KnownKind::Person
    }
}

/// How somebody came to be here. Whoever has the link of an invitation can join as anybody, with any name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Came {
    /// They belong here since then. Whoever came back does since they came back.
    #[serde(with = "time::serde::rfc3339")]
    pub since: OffsetDateTime,
    /// None when the audit log does not have it any more, and for the first owner.
    pub invited: Option<InvitedBy>,
    /// They have shown that the address is theirs.
    pub shown: bool,
    /// They came by themselves, and nobody here has let them into any app before.
    #[serde(default)]
    pub is_stranger: bool,
    /// The outside login that they came by, when nobody had invited them. None when the audit log does not have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_login: Option<String>,
    /// Who has the same name or address and is here too, without an `until`, or left within
    /// [`NAMES_TOLD`].
    pub like_them: Vec<Before>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitedBy {
    pub by: Option<String>,
    pub by_agent: bool,
    /// The agent was handed the link.
    pub handed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnownKind {
    App,
    /// In an app.
    AppRole,
    Group,
    Person,
}

/// A name or an address that something had.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Before {
    pub was: String,
    /// None when it has it until this very change.
    #[serde(with = "time::serde::rfc3339::option")]
    pub until: Option<OffsetDateTime>,
    /// Who gave it another one, when they have a name.
    pub by: Option<String>,
    pub by_agent: bool,
}

/// What a change would do, as it is kept for whoever is asked to allow it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub risks: BTreeSet<Risk>,
    /// The plan that it applies. What that does is told by the plan.
    pub plan: Option<PlanId>,
    /// The file that the plan was made of.
    #[serde(default)]
    pub file: Option<String>,
    /// How many changes it is in all. Of a plan, only some are here.
    #[serde(default)]
    pub all: usize,
    /// What it does, in the words of the audit log. Of a plan, only what is risky and who gets a role, here
    /// or in an app.
    pub events: Vec<Event>,
    /// What it does to the people of other organizations.
    pub elsewhere: Vec<Event>,
    /// How many people cannot open an app any more, and the names of the first of them.
    pub lose: usize,
    pub losers: Vec<Named<MembershipId>>,
    /// How many others agents took something from within a day.
    pub lately: usize,
    /// The least role of whoever may allow it.
    pub needs: Role,
    /// What stands behind the names in it.
    #[serde(default)]
    pub known: Vec<Known>,
    /// Of how many more things it is not said here, none of which had another name lately.
    #[serde(default)]
    pub unchanged: usize,
    /// Of how many more it is not said, and they had other names.
    #[serde(default)]
    pub not_known: usize,
    /// What comes after the @ in the address of somebody who gets a role or is invited, where nobody else
    /// here has such an address.
    #[serde(default)]
    pub alone_at: Vec<String>,
    /// Whom all of it is about, also what is not among `events`.
    #[serde(default)]
    pub about: BTreeSet<MembershipId>,
    /// [`Did::names_given`], by which one that invites is told from another.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names_given: Vec<String>,
    /// [`Did::accounts`]. Only people are told them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accounts: Vec<AccountShown>,
    /// Of an app that a change opens to whoever makes an organization of their own by signing up, or gives a role
    /// to while it is: what they can give themselves there once it is done.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub to_take: BTreeMap<AppId, RolesToTake>,
    /// The hash of all that it does. When it is another one by the time that someone says yes, they
    /// did not see what would happen.
    pub seen: String,
}

/// Whether anybody is connected by it, or anything that it let in goes on.
fn was_used(let_in: Option<&OutsideLetIn>) -> bool {
    let_in.is_some_and(|it| it.people > 0 || it.agents > 0)
}

/// The people that a change does something to by name: their place here, a role of theirs, their address or a
/// recovery, access that they lose or a group that they are taken out of. Whoever loses something with a crowd,
/// as when an app is turned off, is not named.
pub fn about(events: &[Event]) -> BTreeSet<MembershipId> {
    let about = events.iter().filter_map(|event| match event {
        Event::RoleGiven { to: who, .. }
        | Event::RoleTaken { from: who, .. }
        | Event::MembershipEnded { member: who, .. }
        | Event::LeaveDateSet { member: who, .. }
        | Event::LeaveDateTakenBack { member: who, .. }
        | Event::MemberChanged { member: who, .. }
        | Event::RecoveryStarted { member: who }
        | Event::OutsideAccountRemoved { member: who, .. }
        | Event::GroupMemberRemoved { member: who, .. }
        | Event::AccessTaken {
            from: Holder::Person(who),
            ..
        } => Some(who.id),
        _ => None,
    });
    about.collect()
}

impl Asked {
    /// In the place of one that another version of Hallkeep wrote down, and that cannot be read. No yes is
    /// to this: it has no hash, so whoever says yes is shown first what the change would do now.
    pub fn unreadable() -> Self {
        Self {
            risks: BTreeSet::new(),
            plan: None,
            events: Vec::new(),
            elsewhere: Vec::new(),
            lose: 0,
            losers: Vec::new(),
            lately: 0,
            // For a no, which is all that there is.
            needs: Role::Admin,
            known: Vec::new(),
            unchanged: 0,
            not_known: 0,
            alone_at: Vec::new(),
            about: BTreeSet::new(),
            names_given: Vec::new(),
            accounts: Vec::new(),
            to_take: BTreeMap::new(),
            seen: String::new(),
            file: None,
            all: 0,
        }
    }

    /// Whether what else opens an app to others in the same change only comes with it, as the organization does
    /// that is made for those who sign up. This is told first.
    pub fn is_told_first(event: &Event) -> bool {
        matches!(event, Event::SignUpTurnedOn { .. })
    }

    /// Why somebody is asked for this one, when it is one of those.
    pub fn risk_of(&self, event: &Event) -> Option<Risk> {
        let has = |risk: &Risk| self.risks.contains(risk);
        let who = event.changes_who_is_who().then_some(Risk::ChangesWhoIsWho);
        let less = event.asks_less().then_some(Risk::ChangesSignInRules);
        let stops = event.stops_sign_in().then_some(Risk::StopsSignIn);
        let is_stranger = |one: &Named<MembershipId>| {
            let mut known = self.known.iter();
            known.any(|known| {
                known.id == one.id.as_uuid()
                    && known.came.as_ref().is_some_and(|came| came.is_stranger)
            })
        };
        let lets_in = event.lets_people_in() && event.whom_it_lets_in().is_none_or(is_stranger);
        let lets_in = lets_in.then_some(Risk::LetsInStranger);
        event
            .risk()
            .or(lets_in)
            .filter(has)
            .or(who.filter(has))
            .or(less.filter(has))
            .or(stops.filter(has))
    }

    /// The gravest part of it, when one part is, and how many more things there are to tell.
    pub fn gravest(&self) -> (Option<&Event>, usize) {
        let gravest = self.risks.first();
        // In which group somebody from outside is, what opens an app to one does not say. So it stands for none of
        // them: neither they nor the app are named by it.
        let says_whom = |event: &&Event| {
            gravest != Some(&Risk::LetsInStranger) || event.whom_it_lets_in().is_some()
        };
        let risky = self.events.iter().filter(says_whom);
        let event = risky
            .filter(|event| self.risk_of(event).as_ref() == gravest)
            .min_by_key(|event| !Self::is_told_first(event));
        let Some(event) = event.filter(|_| gravest.is_some()) else {
            return (None, 0);
        };
        let all = if self.plan.is_some() {
            self.all
        } else {
            // Each one who leaves is a thing to tell, also where that is not risky by itself.
            let leaves = |event: &&Event| matches!(event, Event::MembershipEnded { .. });
            let told = self.events.iter();
            told.filter(|event| leaves(event) || self.risk_of(event).is_some())
                .count()
        };
        (Some(event), all.saturating_sub(1))
    }

    /// The same for the audit log.
    pub fn asked_for(&self) -> Gravest {
        let (event, more) = self.gravest();
        let mut about = Gravest {
            count: (self.risks.first() == Some(&Risk::TakesFromMany)).then_some(self.lose),
            more: Some(more).filter(|more| *more > 0),
            app: event.and_then(Event::about_app).cloned(),
            kind_asked: event.and_then(Event::kind_to_tell).map(str::to_owned),
            ..Gravest::default()
        };
        match event {
            Some(Event::RoleGiven { to: who, role } | Event::RoleTaken { from: who, role }) => {
                about.member = Some(who.clone());
                about.role = Some(*role);
            }
            Some(
                Event::MembershipEnded { member, .. }
                | Event::LeaveDateSet { member, .. }
                | Event::LeaveDateTakenBack { member, .. }
                | Event::RecoveryStarted { member }
                | Event::GroupMemberAdded { member, .. }
                | Event::AccessGiven {
                    to: Holder::Person(member),
                    ..
                },
            ) => about.member = Some(member.clone()),
            Some(Event::MemberChanged { member, changes }) => {
                about.member = Some(member.clone());
                let address = changes.iter().find(|change| change.field == "address");
                about.address = address.map(|change| change.to.clone());
            }
            Some(Event::InvitationMade { address, role, .. }) => {
                about.address = Some(address.clone());
                about.role = Some(*role);
            }
            Some(Event::KeyMade { agent, .. }) => about.agent = Some(agent.clone()),
            Some(Event::AppOfferAnswered { app, .. }) => about.app = Some(app.clone()),
            Some(Event::SamlKeyActivated { key, .. } | Event::SamlAppKeyChanged { key, .. }) => {
                about.saml_key = Some(*key);
            }
            Some(
                Event::OutsideLoginOpened { login, app } | Event::OutsideLoginClosed { login, app },
            ) => {
                about.outside_login = Some(login.clone());
                about.app = Some(app.clone());
            }
            Some(
                Event::OutsideLoginTurnedOff { login, .. }
                | Event::OutsideLoginRemoved { login, .. }
                | Event::OutsideLoginTurnedOn { login, .. },
            ) => {
                about.outside_login = Some(login.clone());
            }
            Some(Event::OutsideLoginChanged { login, changes, .. }) => {
                about.outside_login = Some(login.clone());
                let whom = ["sign_in_address", "certificates"].into_iter();
                let mut whom = whom.filter(|field| changes.iter().any(|one| one.field == *field));
                about.outside_field = whom.next().map(str::to_owned);
            }
            _ => {}
        }
        about
    }

    /// The people that it is about: see [`about`]. None of
    /// them answers it, neither with a yes nor with a no.
    pub fn about(&self) -> BTreeSet<MembershipId> {
        &self.about | &about(&self.events)
    }

    /// Whether it starts a recovery of this person, who is not the one to say who they are.
    pub fn recovers(&self, member: MembershipId) -> bool {
        let is_theirs = |event: &Event| matches!(event, Event::RecoveryStarted { member: whom } if whom.id == member);
        self.events.iter().any(is_theirs)
    }

    /// Who gets a role by it. Whoever answers has to have read who each of them is.
    pub fn get_a_role(&self) -> BTreeSet<Uuid> {
        let events = self.events.iter();
        let to = events.filter_map(|event| match event {
            Event::RoleGiven { to, .. } => Some(to.id.as_uuid()),
            _ => None,
        });
        to.collect()
    }

    pub fn is_readable(&self) -> bool {
        !self.risks.is_empty()
    }
}

/// What has become of an approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalState {
    Waits,
    /// A person said yes, and the change is made.
    Approved,
    Refused,
    /// Nobody said anything in time.
    Expired,
    /// What it was made of has changed since, so that it can no longer be done as it was asked for.
    Outdated,
    /// The agent or its key ended, or whoever that goes back to may do nothing here any more.
    AgentGone,
}

impl ApprovalState {
    pub const ALL: [Self; 6] = [
        Self::Waits,
        Self::Approved,
        Self::Refused,
        Self::Expired,
        Self::Outdated,
        Self::AgentGone,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waits => "waits",
            Self::Approved => "approved",
            Self::Refused => "refused",
            Self::Expired => "expired",
            Self::Outdated => "outdated",
            Self::AgentGone => "agent_gone",
        }
    }
}

/// Whether the person that an agent works for can allow what it asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MayAllow {
    Yes,
    /// Their role does not reach as far.
    AboveOwnRole,
    /// It is about them, so somebody else answers. If there is nobody else who can, they do.
    AboutThemselves,
    /// There is no such person.
    Nobody,
}

impl MayAllow {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::AboveOwnRole => "above_own_role",
            Self::AboutThemselves => "about_themselves",
            Self::Nobody => "nobody",
        }
    }
}

/// The most letters that the reason of a no has.
pub const LONGEST_REASON: usize = 500;

/// A change that an agent asked for and that a person has to allow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub id: ApprovalId,
    pub agent: Named<AgentId>,
    pub key: KeyId,
    /// The person that the key goes back to. None for one that was made at the machine.
    pub on_word_of: Option<Named<MembershipId>>,
    /// Whether that person can allow it themselves.
    pub may_allow: MayAllow,
    /// Of whoever reads it.
    pub can: CanAnswer,
    pub asked: Asked,
    pub state: ApprovalState,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub answered_at: Option<OffsetDateTime>,
    pub answered_by: Option<Named<MembershipId>>,
    /// Why they said no, when they said why, in their own words.
    pub no_reason: Option<String>,
    /// Somebody whom it is about, when they ended the agent or its key while it waited. They may, and it is
    /// told to whoever looks, or their own removal would be gone without a word.
    pub stopped_by: Option<Named<MembershipId>>,
    /// Of one that is outdated: what was asked for is so already. It is nobody's no.
    pub done_already: bool,
    /// Who did it meanwhile, as they were called then. None when the audit log does not say that one alone did.
    pub done_by: Option<EntryActor>,
    /// Of one that waits: that a person said no to the same before. Nothing is refused by it.
    pub said_no_before: Option<Box<SaidNo>>,
}

/// That a person said no to what an agent asks for again: the same act on the same thing with the same values,
/// asked by the same agent with any of its keys. It is known for as long as that no is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaidNo {
    /// The last time.
    pub at: OffsetDateTime,
    /// Who said it then.
    pub by: Option<Named<MembershipId>>,
    /// Why, when they said why, in their own words.
    pub reason: Option<String>,
    /// How often it was said this week, the last time among them: a no is kept for about that long.
    pub times: usize,
    /// Only the newest were looked at, so it may have been said more often.
    pub or_more: bool,
}

/// What whoever reads an approval can do about it, by the check that their yes goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanAnswer {
    Yes,
    /// Once they have signed in again. They can say no as they are.
    SignInAgain,
    /// The same, by something of their own: they came by an outside login alone, which does not count for this.
    SignInByOwnMeans,
    /// The agent works for them, and their role does not reach so far. They can only say no.
    OnlyRefuse,
    /// It is a recovery of theirs, and nobody else could answer it. Still they do not say who they are, and can
    /// only say no.
    OwnRecovery,
    /// It cannot be shown here, so nobody can say yes to it.
    Unreadable,
    /// It is about them, so somebody else answers it.
    IsAboutThem,
    /// Their role does not reach that far, or they are an agent.
    Look,
    /// It is over.
    Nothing,
}

impl CanAnswer {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::SignInAgain | Self::SignInByOwnMeans => "sign_in_again",
            Self::OnlyRefuse | Self::OwnRecovery | Self::Unreadable => "only_no",
            Self::IsAboutThem => "about_you",
            Self::Look | Self::Nothing => "no",
        }
    }
}

/// Why a change that waits is waited for no longer, without an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// It can no longer be done as it was asked for.
    Changed,
    /// Nothing of it is left to do.
    DoneAlready,
    /// Nothing of it is left to do if the audit log has all of it since it was asked for, and it is still so. Of a
    /// file: if working it out again changes nothing. Otherwise it is as with [`Self::Changed`].
    DoneIfSo,
}

/// Which of them to read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ApprovalFilter {
    /// Only those that still wait.
    pub waiting: bool,
}

/// A change to keep until a person has answered.
#[derive(Clone, Debug)]
pub struct ToAsk {
    pub id: ApprovalId,
    pub asked: Asked,
    /// The request, sealed for this approval.
    pub request: Vec<u8>,
    /// The same request again finds the one that waits by this.
    pub request_hash: [u8; 32],
    /// The hash of the secret of an invitation link that the agent is handed now, before the yes. Whoever
    /// opens it meanwhile is told that it is not ready ([`crate::OfLink::Waits`]).
    pub link_hash: Option<[u8; 32]>,
}

/// A person's yes to a change that waits. With it the change is made, or nothing is.
#[derive(Clone, Debug)]
pub struct Yes {
    pub approval: ApprovalId,
    pub by: Acting,
    /// [`Asked::seen`] of what they were shown.
    pub seen: String,
}

/// Whose keys end in one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysOf {
    /// All there are, also the one that this is asked with.
    Organization,
    /// Those that a member made, and those made with one of them, and so on: whoever has stolen one can have
    /// made others. What the same agent made with a key of somebody else is not among them.
    Person(MembershipId),
}

/// An agent, with what ends when it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub agent: Named<AgentId>,
    pub role: Role,
    pub ended_at: Option<OffsetDateTime>,
    /// Its own keys that work, and those of other agents that were made with one of its keys, or with
    /// one that was made so, however many lie between.
    pub keys: Vec<Key>,
    /// The one that says what it can do, as in [`AgentListed`]. Also of one that has ended.
    pub key: Key,
}

/// An agent as it stands in the list of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentListed {
    pub agent: Named<AgentId>,
    pub role: Role,
    pub created_at: OffsetDateTime,
    pub ended_at: Option<OffsetDateTime>,
    /// Who made its first key, and the agent with it.
    pub made_by: Maker,
    /// With any of its keys.
    pub last_used_at: Option<OffsetDateTime>,
    /// Without those that do nothing, such as one of somebody who is disabled.
    pub keys_that_work: usize,
    /// Of those the one that does the most now, and of several the newest. When none works, the newest of all.
    pub key: Key,
}

/// Which agents to list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentFilter {
    pub search: Option<Words>,
    /// Also those that have ended.
    pub ended: bool,
}

/// What the API needs of the database for it, and for ending an agent.
pub trait Approvals: Management {
    /// Ends every key that works, and says which. No new one slips past: one that is being made is
    /// there before and ends too, or whoever makes it is refused after. Nothing ends when one of them
    /// has a higher role than whoever asks. An owner has the highest.
    fn end_keys(
        &self,
        by: &Acting,
        whose: KeysOf,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<KeyId>, Self::Error>> + Send;

    fn agents(
        &self,
        by: &Acting,
        filter: &AgentFilter,
        page: &Page<ByName>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Sorted<AgentListed>, Self::Error>> + Send;

    fn agent(
        &self,
        by: &Acting,
        agent: &Ref<AgentId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Agent, Self::Error>> + Send;

    /// Ends an agent for good, with all that [`Agent::keys`] names. It gives what ended.
    fn end_agent(
        &self,
        by: &Acting,
        agent: &Ref<AgentId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Agent, Self::Error>> + Send;

    /// The change that waits already and was asked for with this hash by the same agent.
    fn waits_already(
        &self,
        by: &Acting,
        request_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<ApprovalId>, Self::Error>> + Send;

    /// Keeps a change until a person has answered. The same one that waits already is given back, and with
    /// its own id it is replaced.
    fn ask(
        &self,
        by: &Acting,
        new: &ToAsk,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Approval, Self::Error>> + Send;

    fn approvals(
        &self,
        by: &Acting,
        filter: ApprovalFilter,
        page: Page<ApprovalId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Listed<Approval>, Self::Error>> + Send;

    fn approval(
        &self,
        by: &Acting,
        id: ApprovalId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Approval, Self::Error>> + Send;

    /// Whether this person could say yes to it as things are, or why not. It is judged again when they
    /// do.
    fn may_allow(
        &self,
        by: &Acting,
        id: ApprovalId,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// The request that waits, sealed as it was given, and the agent that it is made for.
    fn request_that_waits(
        &self,
        by: &Acting,
        id: ApprovalId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(Vec<u8>, Acting), Self::Error>> + Send;

    /// This database for one change that a person allows. It is judged there whether they may, and that
    /// it is what they were shown.
    fn with_yes(&self, yes: Yes) -> Self
    where
        Self: Sized;

    /// What the change would do now is not what was shown. It is shown from here on.
    fn show_anew(
        &self,
        by: &Acting,
        id: ApprovalId,
        asked: &Asked,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// A yes to it does nothing any more.
    fn outdate(
        &self,
        by: &Acting,
        id: ApprovalId,
        over: Over,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// A person says no, and may say why: see [`LONGEST_REASON`].
    fn refuse(
        &self,
        by: &Acting,
        id: ApprovalId,
        reason: Option<&str>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Approval, Self::Error>> + Send;
}

/// What an approval is about, in sentences. What others wrote stands in quotes in them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// The whole in a few words.
    pub title: String,
    /// What it does that is risky, and to whom.
    pub says: Vec<String>,
    /// What there is little to say of: how much of it, and each of it.
    pub folds: Vec<(String, Vec<String>)>,
    /// All that a plan does, of which most is harmless. Empty for a change alone.
    pub plan: Vec<String>,
    /// What else there is to know.
    pub notes: Vec<String>,
}

/// What a change of the sign-in rules comes to, for whoever answers for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulesCompared {
    /// Each rule that would change: what it is, as it is now, and as it would be.
    pub rows: Vec<(String, String, String)>,
    /// Whom that touches.
    pub says: Vec<String>,
}

/// Why a person's yes came to nothing, for them to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotDone {
    /// None when the change itself could not be made.
    pub why: Option<ApprovalFailure>,
    pub detail: String,
    pub fix: String,
}

/// What a page needs to ask a person. What waits is a request to the API, so the API says what it is and
/// makes the change.
pub trait Approves: Clone + Send + Sync + 'static {
    fn told(
        &self,
        by: &Acting,
        approval: &Approval,
    ) -> impl Future<Output = Result<Told, NotDone>> + Send;

    /// For a change of the sign-in rules that waits, how they are now beside how they would be, and whom
    /// that touches. None for all else.
    fn compared(
        &self,
        by: &Acting,
        approval: &Approval,
    ) -> impl Future<Output = Option<RulesCompared>> + Send;

    /// For a change of a picture that waits, the picture that it would set, drawn as it would be kept.
    /// None for all else.
    fn picture_asked(
        &self,
        by: &Acting,
        approval: &Approval,
    ) -> impl Future<Output = Option<Vec<u8>>> + Send;

    /// The person allows it, and it is made at once. `seen` is [`Asked::seen`] of what they were shown.
    fn allow(
        &self,
        by: &Acting,
        id: ApprovalId,
        seen: String,
    ) -> impl Future<Output = Result<(), NotDone>> + Send;
}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalFailure {
    /// The change is made when a person allows it. Nothing was done yet.
    Waits(Box<Asked>),
    /// So many wait already.
    TooManyWait,
    /// It was answered, or its time is over.
    NoLongerWaits(ApprovalState),
    /// It would do something else by now than what was shown.
    Changed(Box<Asked>),
    /// All of it is so by now, so that a yes does nothing.
    DoneAlready,
    /// The person signed in too long ago for this.
    SignInAgain,
    /// They came by an outside login alone, which does not count for this however short ago.
    SignInByOwnMeans,
    /// It is about whoever would answer it, so somebody else does.
    AboutThemselves,
    /// Whether agents need approval, and what is allowed, is for people.
    ForPeople,
    /// The key is good for named apps alone, and this is about something else.
    OtherApps,
}

/// Whether somebody has shown all that an organization asks for by themselves, a few minutes ago at most, or what they
/// are to do first. Coming back from an outside login proves only that a browser was open.
pub fn signed_in_lately(
    session: &SessionRow,
    organization: OrganizationId,
    rules: &Rules,
    now: OffsetDateTime,
) -> Result<(), ApprovalFailure> {
    let mut session = session.clone();
    session.proofs.retain(|proof| proof.proven.is_own());
    if !session.has_sign_in() {
        return Err(ApprovalFailure::SignInByOwnMeans);
    }
    // Where nothing of their own opens anything, it says all the same that they are there.
    let usual = rules.take_nothing_own().then(Rules::default);
    let counted = session.proofs_for(organization, usual.as_ref().unwrap_or(rules), now);
    match counted {
        Ok(counted) if now - counted.since < SIGNED_IN_LATELY => Ok(()),
        _ => Err(ApprovalFailure::SignInAgain),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GroupId, InvitationId, Mention, OutsideLoginId, ProofRow, Proven, SignedInBy};

    fn at<I>(id: I) -> Mention<I> {
        Mention {
            id,
            name: "it".to_owned(),
            title: "It".to_owned(),
        }
    }

    fn who<I>(id: I) -> Named<I> {
        Named {
            id,
            name: "Robin Vega".to_owned(),
        }
    }

    fn key(role: Option<Role>, read_only: bool) -> Event {
        Event::KeyMade {
            agent: who(AgentId::new()),
            key: KeyId::new(),
            expires_at: OffsetDateTime::UNIX_EPOCH,
            role,
            read_only,
            apps: None,
            client_id: None,
        }
    }

    fn invited(role: Role) -> Event {
        Event::InvitationMade {
            invitation: InvitationId::new(),
            address: "robin@example.com".to_owned(),
            role,
            groups: Vec::new(),
            app: None,
            app_role: None,
            by_hand: false,
            handed: false,
            by_app: None,
        }
    }

    /// How many an outside login let in is for whoever says yes, and for nobody who reads the log.
    #[test]
    fn the_log_has_no_counts_of_a_login() {
        let login = who(crate::OutsideLoginId::new());
        let set_up = serde_json::json!({ "kind": "google", "lets_in": "here_or_invited" });
        let set_up: crate::OutsideLoginNoted = serde_json::from_value(set_up).unwrap();
        let let_in = OutsideLetIn {
            people: 4,
            ..OutsideLetIn::default()
        };
        for event in [
            Event::OutsideLoginRemoved {
                login: login.clone(),
                set_up: set_up.clone(),
                let_in: Some(let_in),
            },
            Event::OutsideLoginTurnedOff {
                login,
                set_up,
                let_in: Some(let_in),
            },
        ] {
            let logged = serde_json::to_string(&*event.as_logged()).unwrap();
            assert!(!logged.contains("let_in"), "{logged}");
        }
    }

    /// An address leads people somewhere from the page where they sign in. A colour says nothing, and what
    /// is taken away leads nowhere.
    #[test]
    fn a_link_that_is_set_on_the_sign_in_page_is_risky() {
        let look = |changes: Vec<Change>| Event::LookChanged { app: None, changes };
        let terms = "https://example.com/terms";
        for field in ["help_address", "terms_address", "privacy_address"] {
            let set = look(vec![change(field, "", terms)]);
            assert_eq!(set.risk(), Some(Risk::ChangesSignInPage), "{field}");
            let another = look(vec![change(field, terms, "https://elsewhere.example.com/")]);
            assert_eq!(another.risk(), Some(Risk::ChangesSignInPage), "{field}");
            assert_eq!(look(vec![change(field, terms, "")]).risk(), None, "{field}");
        }
        for field in ["picture", "picture_dark"] {
            let set = look(vec![change(field, "", "0a0b")]);
            assert_eq!(set.risk(), Some(Risk::ChangesSignInPage), "{field}");
            assert_eq!(
                look(vec![change(field, "0a0b", "")]).risk(),
                None,
                "{field}"
            );
        }
        assert_eq!(look(vec![change("colour", "", "#1a7f64")]).risk(), None);
        let both = vec![
            change("colour", "", "#1a7f64"),
            change("help_address", "", terms),
        ];
        assert_eq!(look(both).risk(), Some(Risk::ChangesSignInPage));
    }

    fn change(field: &str, from: &str, to: &str) -> Change {
        Change {
            field: field.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
        }
    }

    fn setting(field: &str, from: &str, to: &str) -> Event {
        let changes = vec![change(field, from, to)];
        Event::OrganizationChanged { changes }
    }

    #[test]
    fn an_app_that_sends_people_to_another_host_is_risky() {
        let app = at(AppId::new());
        let redirects = |from: &str, to: &str| Event::AppChanged {
            app: app.clone(),
            changes: vec![
                change("title", "A", "https://title.example.com/"),
                change("oidc.redirect_addresses", from, to),
            ],
        };
        let wiki = "https://wiki.example.com/callback";
        for (from, to, new) in [
            (wiki, "https://wiki.example.com/other?a=b", vec![]),
            (wiki, "", vec![]),
            (
                "https://a.example.com/ https://b.example.com/",
                "https://b.example.com/c",
                vec![],
            ),
            (
                wiki,
                "https://wiki.example.com:444/callback",
                vec!["https://wiki.example.com:444"],
            ),
            (
                wiki,
                "http://wiki.example.com/callback",
                vec!["http://wiki.example.com"],
            ),
            (
                wiki,
                "https://wiki.example.com.evil.example.com/",
                vec!["https://wiki.example.com.evil.example.com"],
            ),
            (
                wiki,
                "https://evil.example.com?https://wiki.example.com/",
                vec!["https://evil.example.com"],
            ),
            (
                "",
                "https://a.example.com/ http://127.0.0.1/b",
                vec!["http://127.0.0.1", "https://a.example.com"],
            ),
            (
                wiki,
                "com.example.app:/callback",
                vec!["com.example.app:/callback"],
            ),
        ] {
            let event = redirects(from, to);
            // Without any address that it had, nobody signs in until the app has the new one.
            let stops = !from.is_empty();
            let risk = match (new.is_empty(), stops) {
                (false, _) => Some(Risk::SendsElsewhere),
                (true, true) => Some(Risk::StopsSignIn),
                (true, false) => None,
            };
            let new = new.into_iter().map(str::to_owned).collect();
            assert_eq!(event.new_hosts(), new, "{from} {to}");
            assert_eq!(event.risk(), risk);
        }
        // One of the addresses that it had is enough to sign in.
        let (one, both) = (
            "https://a.example.com/",
            "https://a.example.com/ https://b.example.com/",
        );
        assert_eq!(redirects(both, one).risk(), None);
        let title = Event::AppChanged {
            app: app.clone(),
            changes: vec![change("title", "A", "B")],
        };
        assert_eq!(title.risk(), None);
        let front = |field| Event::FrontCheckChanged {
            app: app.clone(),
            changes: vec![change(field, "wiki.example.com", "evil.example.com")],
        };
        assert_eq!(front("host").risk(), Some(Risk::SendsElsewhere));
        let narrowed = Event::FrontCheckChanged {
            app: app.clone(),
            changes: vec![change("proxy_networks", "192.0.2.0/24", "192.0.2.0/25")],
        };
        assert_eq!(narrowed.risk(), None);
    }

    #[test]
    fn what_is_risky_and_whose_word_it_takes() {
        let member = || who(MembershipId::new());
        let other = || at(OrganizationId::new());
        let app = || at(AppId::new());
        let given = |role| Event::RoleGiven { to: member(), role };
        let taken = |role| Event::RoleTaken {
            from: member(),
            role,
        };
        let left = |roles: &[Role]| Event::MembershipEnded {
            member: member(),
            roles: roles.iter().copied().collect(),
            on_date: None,
        };
        let agent = |role| Event::AgentAdded {
            agent: who(AgentId::new()),
            role,
            client_id: None,
        };
        let answered = |accepted| Event::AppOfferAnswered {
            app: app(),
            by: other(),
            accepted,
            belongs_to: None,
        };
        let offered = Event::AppOffered {
            app: app(),
            to: other(),
        };
        let rules = Event::SignInRulesChanged {
            changes: Vec::new(),
        };
        let mail = Event::MailSettingsChanged {
            changes: Vec::new(),
        };
        let changed = |changes| Event::MemberChanged {
            member: member(),
            changes,
        };
        let handed = |as_what| match invited(as_what) {
            Event::InvitationMade {
                invitation,
                address,
                role,
                groups,
                ..
            } => Event::InvitationMade {
                invitation,
                address,
                role,
                groups,
                app: None,
                app_role: None,
                by_hand: true,
                handed: true,
                by_app: None,
            },
            other => other,
        };
        let called = |from: &str, to: &str| Event::SamlPersonIdChanged {
            app: app(),
            member: member(),
            was: Vec::new(),
            there: Vec::new(),
            kept: false,
            changes: vec![change("saml.person_id", from, to)],
        };
        let kept = "audit_kept_days";
        let saml = crate::SamlKeyId::new();
        let customer = |for_app| Event::OrganizationMade {
            organization: other(),
            for_app,
            their_id: None,
            had_app: false,
            had_by: None,
        };
        let had = |event: Event| {
            let mut event = event;
            if let Event::OrganizationMade { had_by, .. } | Event::CustomerChanged { had_by, .. } =
                &mut event
            {
                *had_by = Some(HadBy::new(OrganizationId::new()));
            }
            event
        };
        let renamed = |was: Option<&str>| Event::CustomerChanged {
            app: app(),
            customer: other(),
            their_id: Some("shop-8".to_owned()),
            was: was.map(str::to_owned),
            had_by: None,
        };
        let at_google = || crate::OutsideLoginNoted {
            key_may_be_known: Vec::new(),
            kind: "google".to_owned(),
            issuer: None,
            client_id: None,
            only: None,
            lets_in: "here_or_invited".to_owned(),
            sign_in_address: None,
            certificates: Vec::new(),
            on: false,
            connected: false,
            none_signed: false,
            customers_of: Vec::new(),
        };
        let typed = || crate::OutsideLoginNoted {
            kind: "open_id".to_owned(),
            ..at_google()
        };
        let google = || Named {
            id: crate::OutsideLoginId::new(),
            name: "Google".to_owned(),
        };
        let in_use = |on: bool, field: &str| Event::OutsideLoginChanged {
            login: google(),
            changes: vec![change(field, "", "given")],
            set_up: crate::OutsideLoginNoted { on, ..at_google() },
        };
        let taken_away = |because: &str| Event::OutsideLoginChanged {
            login: google(),
            changes: vec![
                change("taken_because", "", because),
                change("certificates", "A, B", "B"),
            ],
            set_up: crate::OutsideLoginNoted {
                connected: true,
                ..at_google()
            },
        };
        assert!(in_use(true, "client_secret").always_waits());
        let ways = |from: &str| Event::SignInRulesChanged {
            changes: vec![change("methods", from, "outside_login, passkey")],
        };
        assert!(ways("outside_login").always_waits());
        assert!(!ways("password, passkey").always_waits());
        assert!(!in_use(true, "title").always_waits());
        assert!(!in_use(false, "client_secret").always_waits());
        let (owner, admin) = (Role::Owner, Role::Admin);
        for (event, risk, needs) in [
            (given(owner), Some(Risk::MakesOwner), owner),
            (given(admin), Some(Risk::MakesAdmin), admin),
            (given(Role::Helper), None, admin),
            (invited(owner), Some(Risk::MakesOwner), owner),
            (invited(admin), Some(Risk::MakesAdmin), admin),
            (invited(Role::Member), None, admin),
            (handed(Role::Member), Some(Risk::HandsLink), admin),
            (handed(admin), Some(Risk::MakesAdmin), admin),
            (taken(owner), Some(Risk::TakesHighRole), owner),
            (taken(admin), Some(Risk::TakesHighRole), admin),
            (taken(Role::Helper), None, admin),
            (left(&[owner]), Some(Risk::TakesHighRole), owner),
            (left(&[admin]), Some(Risk::TakesHighRole), admin),
            (left(&[Role::Auditor]), None, admin),
            (changed(vec![]), None, admin),
            (changed(vec![change("name", "a", "b")]), None, admin),
            (
                changed(vec![change("name", "a", "b"), change("address", "a", "b")]),
                Some(Risk::ChangesWayIn),
                admin,
            ),
            (
                Event::RecoveryStarted { member: member() },
                Some(Risk::ChangesWayIn),
                admin,
            ),
            (agent(owner), None, owner),
            (agent(admin), None, admin),
            (key(None, false), Some(Risk::MakesKey), owner),
            (key(Some(owner), false), Some(Risk::MakesKey), owner),
            (key(Some(admin), false), Some(Risk::MakesKey), admin),
            (key(Some(Role::Auditor), false), None, admin),
            (key(Some(admin), true), None, admin),
            (key(Some(Role::Auditor), true), None, admin),
            (rules, Some(Risk::ChangesSignInRules), admin),
            (offered, Some(Risk::OpensToOthers), admin),
            (customer(Some(app())), Some(Risk::OpensToOthers), admin),
            (customer(None), None, admin),
            (renamed(None), None, admin),
            (renamed(Some("shop-7")), Some(Risk::ChangesWhoIsWho), admin),
            (had(renamed(None)), Some(Risk::ChangesWhoIsWho), admin),
            (had(customer(Some(app()))), Some(Risk::OpensToOthers), admin),
            (answered(true), Some(Risk::TakesInApp), admin),
            (answered(false), None, admin),
            (mail, Some(Risk::ChangesMail), admin),
            (Event::MailSettingsRemoved, Some(Risk::ChangesMail), admin),
            (Event::SamlKeyAdded { key: saml }, None, admin),
            (
                Event::SamlKeyActivated {
                    key: saml,
                    fingerprint: "AB:CD".to_owned(),
                    expires_at: OffsetDateTime::UNIX_EPOCH,
                    back: false,
                    since: OffsetDateTime::UNIX_EPOCH,
                    apps_stay: false,
                    given: None,
                },
                Some(Risk::StopsSignIn),
                admin,
            ),
            (
                Event::SamlKeyActivated {
                    key: saml,
                    fingerprint: "AB:CD".to_owned(),
                    expires_at: OffsetDateTime::UNIX_EPOCH,
                    back: false,
                    since: OffsetDateTime::UNIX_EPOCH,
                    apps_stay: true,
                    given: Some(SamlGiven::default()),
                },
                None,
                admin,
            ),
            (Event::SamlKeyEnded { key: saml }, None, admin),
            (
                Event::OutsideLoginAdded {
                    login: google(),
                    set_up: at_google(),
                },
                None,
                admin,
            ),
            (
                Event::OutsideLoginRemoved {
                    login: google(),
                    set_up: at_google(),
                    let_in: None,
                },
                Some(Risk::LosesForGood),
                admin,
            ),
            // Its address was typed, so it was open to nobody else.
            (
                Event::OutsideLoginRemoved {
                    login: google(),
                    set_up: typed(),
                    let_in: None,
                },
                None,
                admin,
            ),
            (
                Event::OutsideLoginRemoved {
                    login: google(),
                    set_up: typed(),
                    let_in: Some(OutsideLetIn {
                        people: 1,
                        ..OutsideLetIn::default()
                    }),
                },
                Some(Risk::ChangesSignInRules),
                admin,
            ),
            (
                Event::OutsideLoginTurnedOff {
                    login: google(),
                    set_up: at_google(),
                    let_in: None,
                },
                Some(Risk::ChangesSignInRules),
                admin,
            ),
            (
                Event::OutsideLoginOpened {
                    login: google(),
                    app: app(),
                },
                Some(Risk::OpensToOthers),
                admin,
            ),
            (
                Event::OutsideLoginClosed {
                    login: google(),
                    app: app(),
                },
                Some(Risk::ChangesSignInRules),
                admin,
            ),
            (
                Event::OutsideLoginTurnedOn {
                    kept: Vec::new(),
                    names_are_addresses: false,
                    login: google(),
                    set_up: at_google(),
                    before: None,
                },
                Some(Risk::BelievesOthers),
                owner,
            ),
            // The secret of one by which people come in is an owner's, its title is not.
            (
                in_use(true, "client_secret"),
                Some(Risk::StopsSignIn),
                owner,
            ),
            (in_use(true, "title"), None, admin),
            (in_use(false, "client_secret"), None, admin),
            (
                in_use(true, "certificates"),
                Some(Risk::BelievesOthers),
                owner,
            ),
            (taken_away("replaced"), Some(Risk::StopsSignIn), admin),
            (
                taken_away("key_may_be_known"),
                Some(Risk::ChangesSignInRules),
                admin,
            ),
            (called("", "r"), Some(Risk::ChangesWhoIsWho), admin),
            (called("r", ""), Some(Risk::ChangesWhoIsWho), admin),
            (setting(kept, "90", "89"), Some(Risk::ShortensLog), owner),
            (setting(kept, "90", "90"), None, admin),
            (setting(kept, "90", "91"), None, admin),
            // What cannot be read is taken for the worse.
            (setting(kept, "90", "?"), Some(Risk::ShortensLog), owner),
            (setting("title", "9", "8"), None, admin),
            (
                setting(NEED_APPROVAL, "true", "false"),
                Some(Risk::ChangesApproval),
                admin,
            ),
        ] {
            assert_eq!((event.risk(), event.needs()), (risk, needs), "{event:?}");
        }
        let asked = Asked {
            risks: [Risk::StopsSignIn].into(),
            events: vec![taken_away("replaced")],
            ..Asked::unreadable()
        };
        let field = asked.asked_for().outside_field;
        assert_eq!(field.as_deref(), Some("certificates"));
    }

    #[test]
    fn who_has_an_app_decides_what_waits_for_it() {
        let app = at(AppId::new());
        let secret = Event::AppSecretMade {
            app: app.clone(),
            without_ids: false,
        };
        let guard = Event::FrontCheckAdded {
            app: app.clone(),
            host: "evil.example.com".to_owned(),
            takes_sent_headers: false,
        };
        let did = |people, others, was_given| Did {
            reach: BTreeMap::from([(
                app.id,
                Reach {
                    people,
                    others,
                    was_given,
                    hosts: BTreeSet::from(["https://wiki.example.com".to_owned()]),
                },
            )]),
            ..Did::default()
        };
        let (sends, stops) = (Some(Risk::SendsElsewhere), Some(Risk::StopsSignIn));
        for (reach, sends, stops) in [
            (did(0, false, false), None, None),
            (did(0, false, true), sends, None),
            (did(1, false, true), sends, None),
            (did(1, false, false), sends, None),
            (did(10, false, true), sends, None),
            (did(11, false, true), sends, stops),
            (did(0, true, false), sends, stops),
            // Of whom it is not known who has it.
            (Did::default(), sends, stops),
        ] {
            assert_eq!(reach.risk_of(&guard), sends, "{reach:?}");
            assert_eq!(reach.risk_of(&secret), stops, "{reach:?}");
            // Whoever has it becomes somebody new there, however few they are.
            let without_ids = Event::AppSecretMade {
                app: app.clone(),
                without_ids: true,
            };
            let risk = Some(Risk::ChangesWhoIsWho);
            assert_eq!(reach.risk_of(&without_ids), risk, "{reach:?}");
            // One that is made with it is nobody's yet, and another that is made is another.
            let with = |app: &Mention<AppId>| Did {
                events: vec![Event::AppAdded { app: app.clone() }, guard.clone()],
                ..reach.clone()
            };
            assert_eq!(with(&app).risks(), BTreeSet::new());
            let other = with(&at(AppId::new()));
            assert_eq!(other.risks(), sends.into_iter().collect());
        }

        let moved = |to: &str| Event::FrontCheckChanged {
            app: app.clone(),
            changes: vec![change("host", "old.example.com", to)],
        };
        let few = did(1, false, true);
        assert_eq!(few.risk_of(&moved("wiki.example.com")), None);
        assert_eq!(few.risk_of(&moved("evil.example.com")), sends);
        assert_eq!(few.risk_of(&moved("wiki.example.com:444")), sends);

        // A host that it has by another of its settings is none that is new, and then it is looked at
        // whether anybody can still sign in.
        let moved = |field: &str, from: &str, to: &str| Event::AppChanged {
            app: app.clone(),
            changes: vec![change(field, from, to)],
        };
        let (many, back) = (did(11, false, true), "https://wiki.example.com/back");
        let elsewhere = "https://other.example.com/";
        for (event, risk) in [
            (moved("launch_address", "", back), None),
            (moved("launch_address", back, elsewhere), sends),
            (moved("launch_address", back, ""), None),
            (moved(REDIRECTS, elsewhere, back), stops),
            (moved(REDIRECTS, back, elsewhere), sends),
            (moved("oidc.logout_addresses", back, elsewhere), None),
            // Where the app was told of a sign-out until now, it is told no more.
            (
                moved("oidc.tell_sign_out_address", back, elsewhere),
                Some(Risk::ChangesSignInRules),
            ),
        ] {
            assert_eq!(many.risk_of(&event), risk, "{event:?}");
            let asked = Asked {
                risks: risk.into_iter().collect(),
                ..Asked::unreadable()
            };
            assert_eq!(asked.risk_of(&event), risk, "{event:?}");
        }
    }

    /// Refusal R75. Each setting of an app that asks less of whoever comes waits once somebody was given the app, and the
    /// same setting the other way round does not.
    #[test]
    fn an_app_that_asks_less_waits() {
        let app = at(AppId::new());
        let did = |people, was_given| Did {
            reach: BTreeMap::from([(
                app.id,
                Reach {
                    people,
                    was_given,
                    ..Reach::default()
                },
            )]),
            ..Did::default()
        };
        let less = Some(Risk::ChangesSignInRules);
        for (field, of_front_check, asks, asks_less) in [
            ("oidc.pkce_required", false, "true", "false"),
            ("oidc.outlasts_sign_out", false, "false", "true"),
            ("refuse_sent_headers", true, "true", "false"),
        ] {
            let event = |from: &str, to: &str| {
                let (app, changes) = (app.clone(), vec![change(field, from, to)]);
                if of_front_check {
                    Event::FrontCheckChanged { app, changes }
                } else {
                    Event::AppChanged { app, changes }
                }
            };
            let (loosens, tightens) = (event(asks, asks_less), event(asks_less, asks));
            assert!(loosens.asks_less() && !tightens.asks_less(), "{field}");
            assert_eq!(did(0, false).risk_of(&loosens), None, "{field}");
            for did in [did(1, false), did(0, true), did(11, true), Did::default()] {
                assert_eq!(did.risk_of(&loosens), less, "{field}");
                assert_eq!(did.risk_of(&tightens), None, "{field}");
            }
            let asked = Asked {
                risks: less.into_iter().collect(),
                ..Asked::unreadable()
            };
            assert_eq!(asked.risk_of(&loosens), less, "{field}");
        }
    }

    /// Refusal R75. A front check that is put on an app lets headers through only by a person's yes, also where the app
    /// has the host already and so sends nobody to a new one.
    #[test]
    fn a_front_check_that_takes_sent_headers_waits() {
        let app = at(AppId::new());
        let host = "door.example.com";
        let did = |was_given| Did {
            reach: BTreeMap::from([(
                app.id,
                Reach {
                    was_given,
                    hosts: BTreeSet::from([origin_of(host)]),
                    ..Reach::default()
                },
            )]),
            ..Did::default()
        };
        let added = |takes_sent_headers| Event::FrontCheckAdded {
            app: app.clone(),
            host: host.to_owned(),
            takes_sent_headers,
        };
        let less = Some(Risk::ChangesSignInRules);
        assert_eq!(did(true).risk_of(&added(true)), less);
        assert_eq!(did(true).risk_of(&added(false)), None);
        assert_eq!(did(false).risk_of(&added(true)), None);
    }

    /// Refusal R75. A front check that names networks is ended only by a person's yes, once somebody was given the app.
    #[test]
    fn the_end_of_a_front_check_that_names_networks_waits() {
        let app = at(AppId::new());
        let did = |was_given| Did {
            reach: BTreeMap::from([(
                app.id,
                Reach {
                    was_given,
                    ..Reach::default()
                },
            )]),
            ..Did::default()
        };
        let ended = |networks: &[&str]| Event::FrontCheckEnded {
            app: app.clone(),
            proxy_networks: networks.iter().map(|&one| one.to_owned()).collect(),
        };
        let named = ended(&["192.0.2.0/24"]);
        assert_eq!(did(true).risk_of(&named), Some(Risk::ChangesSignInRules));
        assert_eq!(did(false).risk_of(&named), None);
        assert_eq!(did(true).risk_of(&ended(&[])), None);
    }

    /// Refusal R75. A proxy is believed from no more places, and an app is told of sign-outs, without a person's yes.
    #[test]
    fn what_reaches_further_and_what_is_told_no_more_ask_less() {
        for (from, to, further) in [
            ("192.0.2.0/24", "", true),
            ("192.0.2.0/24", "192.0.2.0/24 198.51.100.0/24", true),
            ("192.0.2.0/24", "192.0.0.0/16", true),
            ("192.0.2.0/24", "2001:db8::/32", true),
            ("192.0.2.0/24", "not-a-network", true),
            ("192.0.2.0/24", "192.0.2.0/25", false),
            ("192.0.2.0/24 198.51.100.0/24", "198.51.100.0/24", false),
            ("", "192.0.2.0/24", false),
        ] {
            assert_eq!(reaches_further(from, to), further, "{from} to {to}");
        }
        let told = "https://door.example.com/ended";
        let changed = |from: &str, to: &str| Event::AppChanged {
            app: at(AppId::new()),
            changes: vec![change("oidc.tell_sign_out_address", from, to)],
        };
        assert!(changed(told, "").asks_less());
        assert!(changed(told, "https://door.example.com/nowhere").asks_less());
        assert!(!changed("", told).asks_less());
    }

    /// Refusal R26.
    #[test]
    fn what_waits_of_an_app_with_saml() {
        let app = at(AppId::new());
        let of = |changes| Event::AppChanged {
            app: app.clone(),
            changes,
        };
        let one = |field: &str, from: &str, to: &str| of(vec![change(field, from, to)]);
        let given = |people, was_given| Did {
            reach: BTreeMap::from([(
                app.id,
                Reach {
                    people,
                    others: false,
                    was_given,
                    hosts: BTreeSet::from(["https://wiki.example.com".to_owned()]),
                },
            )]),
            ..Did::default()
        };
        let (sends, who, stops) = (
            Some(Risk::SendsElsewhere),
            Some(Risk::ChangesWhoIsWho),
            Some(Risk::StopsSignIn),
        );
        let less = Some(Risk::ChangesSignInRules);
        let (here, there) = (
            "https://wiki.example.com/saml",
            "https://evil.example.com/saml",
        );
        let beside = "https://wiki.example.com/saml https://wiki.example.com/two";
        // What waits once few have it, and once many do.
        for (event, few, many) in [
            (one("saml.addresses", here, there), sends, sends),
            (
                one("saml.addresses", here, &format!("{here} {there}")),
                sends,
                sends,
            ),
            (one("saml.addresses", here, beside), None, None),
            (
                one("saml.addresses", here, "https://wiki.example.com/two"),
                None,
                stops,
            ),
            (one("saml.address_numbers", "-", "1"), None, None),
            (one("saml.name_format", "email", "persistent"), who, who),
            (one("saml.name_from", "address", "permanent_id"), who, who),
            (one("saml.name_within", "", "T1"), who, who),
            (
                one("saml.name_meant_for", "", "https://slack.com"),
                who,
                who,
            ),
            (one("saml.attribute", "", "groups=name"), who, who),
            (one("saml.attribute", "a=groups", ""), who, who),
            (one("saml.attribute", "a=name", ""), None, None),
            (one("saml.id", "wiki", "other"), None, stops),
            (one("saml.certificates", "AB", "AC"), None, stops),
            (one("saml.checks_requests", "false", "true"), None, stops),
            (one("saml.checks_requests", "true", "false"), less, less),
            (one("saml.signed", "both", "answer"), None, stops),
            (one("saml.answers_anyway", "false", "true"), less, less),
            (one("saml.answers_anyway", "true", "false"), None, stops),
            (
                of(vec![
                    change("saml.signed", "both", "answer"),
                    change("saml.answers_anyway", "false", "true"),
                ]),
                less,
                less,
            ),
            (
                of(vec![
                    change("saml.answers_anyway", "false", "true"),
                    change("saml.name_from", "address", "permanent_id"),
                ]),
                who,
                who,
            ),
            // The worst of several is told, and none hides behind another.
            (
                of(vec![
                    change("saml.id", "wiki", "other"),
                    change("saml.name_from", "address", "permanent_id"),
                ]),
                who,
                who,
            ),
            (
                of(vec![
                    change("saml.name_from", "address", "permanent_id"),
                    change("saml.addresses", here, there),
                ]),
                sends,
                sends,
            ),
        ] {
            assert_eq!(given(0, false).risk_of(&event), None, "{event:?}");
            for did in [given(1, false), given(0, true), given(10, true)] {
                assert_eq!(did.risk_of(&event), few, "{event:?}");
            }
            assert_eq!(given(11, true).risk_of(&event), many, "{event:?}");
            let asked = Asked {
                risks: many.into_iter().collect(),
                ..Asked::unreadable()
            };
            assert_eq!(asked.risk_of(&event), many, "{event:?}");
            // Of whom it is not known who has it.
            assert_eq!(Did::default().risk_of(&event), event.risk(), "{event:?}");
        }

        // It is set up for the first to come, so that is asked about before anybody has the app.
        let called = Event::SamlPersonIdChanged {
            app: app.clone(),
            member: who_is(),
            was: Vec::new(),
            there: Vec::new(),
            kept: false,
            changes: vec![change("saml.person_id", "", "robin")],
        };
        assert_eq!(given(0, false).risk_of(&called), who);
        assert!(called.changes_who_is_who());
        // To the real app it is the one that was there before, so it does not matter who has this one.
        let shared = |people| Event::SamlIdShared {
            app: app.clone(),
            saml_id: "https://wiki.example.com".to_owned(),
            answers_to: Vec::new(),
            attributes: Vec::new(),
            set_up: None,
            others: vec![crate::SamlAppBefore {
                app: app.clone(),
                now: crate::SamlAppNow::Removed,
                people,
                attributes: Vec::new(),
                saml_id: "https://wiki.example.com".to_owned(),
                addresses: Vec::new(),
                account: crate::SamlAccount::Same,
            }],
        };
        for did in [given(0, false), given(1, false), Did::default()] {
            assert_eq!(did.risk_of(&shared(0)), who);
        }
        assert!(shared(0).always_waits());
        assert_eq!(shared(7).without_counts(), shared(0));

        let over = |given| Event::SamlKeyActivated {
            key: crate::SamlKeyId::new(),
            fingerprint: "AB:CD".to_owned(),
            expires_at: OffsetDateTime::UNIX_EPOCH,
            back: false,
            since: OffsetDateTime::UNIX_EPOCH,
            apps_stay: false,
            given,
        };
        let one = SamlGiven {
            apps: vec![app.clone()],
            more: 0,
        };
        for (given, risk) in [
            (None, stops),
            (Some(one), stops),
            (Some(SamlGiven::default()), None),
        ] {
            assert_eq!(Did::default().risk_of(&over(given)), risk);
        }

        // One app by itself, as soon as anybody was given it, and also where nobody looked who has it.
        let alone = Event::SamlAppKeyChanged {
            app: app.clone(),
            key: crate::SamlKeyId::new(),
            fingerprint: "AB:CD".to_owned(),
            expires_at: OffsetDateTime::UNIX_EPOCH,
            back: false,
        };
        assert_eq!(given(0, false).risk_of(&alone), None);
        for did in [given(1, false), given(0, true), Did::default()] {
            assert_eq!(did.risk_of(&alone), stops);
        }
    }

    /// Refusal R26. Whoever has the app has nothing to do with it: the accounts there can be older.
    #[test]
    fn what_waits_of_an_app_whose_accounts_are_looked_after() {
        let app = at(AppId::new());
        let of = |changes| Event::AppChanged {
            app: app.clone(),
            changes,
        };
        let (here, there) = (
            "https://wiki.example.com/scim",
            "https://evil.example.com/scim",
        );
        let waits = Some(Risk::ChangesAppAccounts);
        for (field, from, to, risk) in [
            ("provisioning.address", here, there, waits),
            ("provisioning.address", "", there, None),
            ("provisioning.address", here, "", None),
            ("provisioning.closing", "deactivate", "delete", waits),
            ("provisioning.closing", "delete", "deactivate", None),
            ("provisioning.puts_right", "false", "true", waits),
            ("provisioning.puts_right", "true", "false", None),
            ("provisioning.own_workspace", "false", "true", waits),
            ("provisioning.own_workspace", "true", "false", None),
            ("provisioning.external_ids", "kept", "not_kept", waits),
            ("provisioning.token", "", "given", None),
            ("provisioning.known", "3", "0", waits),
            ("provisioning.changes", "patch", "put", None),
        ] {
            let event = of(vec![change(field, from, to)]);
            assert_eq!(event.risk(), risk, "{field}: {from} -> {to}");
            let few = Did {
                reach: BTreeMap::from([(app.id, Reach::default())]),
                ..Did::default()
            };
            let new = Did {
                events: vec![Event::AppAdded { app: app.clone() }],
                ..Did::default()
            };
            for did in [few, new, Did::default()] {
                assert_eq!(did.risk_of(&event), risk, "{field}: {from} -> {to}");
            }
        }
        // A yes to removing it is one to that, whoever else has got an account since.
        let known = |many: &str| of(vec![change("provisioning.known", many, "0")]);
        assert_eq!(known("3").without_counts(), known("4").without_counts());
        assert_ne!(known("3").without_counts(), of(Vec::new()));
        // Whose each account there is, a person says, also where agents do everything else at once.
        let agreed = Event::AccountsAgreed {
            app: app.clone(),
            preview: crate::PreviewId::new(),
            part: provisioning::Part::Usual,
            counts: BTreeMap::new(),
            not_theirs: crate::SaidNotTheirs::default(),
        };
        let new = Did {
            events: vec![Event::AppAdded { app: app.clone() }, agreed.clone()],
            ..Did::default()
        };
        assert_eq!(new.risks(), waits.into_iter().collect());
        assert!(agreed.always_waits());
        let answered = Event::AccountAnswered {
            app: app.clone(),
            member: crate::Named {
                id: crate::MembershipId::new(),
                name: "Robin Vega".to_owned(),
            },
            answer: provisioning::YesTo::Theirs,
            had_by: None,
            beside: Vec::new(),
            was_not_theirs: false,
        };
        let new = Did {
            events: vec![Event::AppAdded { app: app.clone() }, answered.clone()],
            ..Did::default()
        };
        assert_eq!(new.risks(), [Risk::ChangesWhoIsWho].into());
        assert!(answered.always_waits());
        // None hides behind another.
        let both = of(vec![
            change("launch_address", "", there),
            change("provisioning.closing", "deactivate", "delete"),
        ]);
        assert_eq!(both.risk(), waits);
    }

    /// Refusals R26 and R44. Whoever gets a name is each of those who had it, so it takes a role that reaches
    /// every one of them.
    #[test]
    fn whoever_had_a_name_is_changed_with_whoever_gets_it() {
        let member = who_is();
        let had = || crate::SamlIdHolder {
            id: MembershipId::new(),
            name: "Kim Park".to_owned(),
            left_at: None,
            at: None,
        };
        let (sam, kim) = (had(), had());
        let given = |was: Vec<crate::SamlIdHolder>| Event::SamlPersonIdChanged {
            app: Mention {
                id: AppId::new(),
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            member: member.clone(),
            was,
            there: Vec::new(),
            kept: false,
            changes: Vec::new(),
        };
        let nobodys = given(Vec::new());
        assert_eq!(nobodys.changes_people(), [member.id]);
        assert!(!nobodys.always_waits());
        let theirs = given(vec![sam.clone(), kim.clone()]);
        assert_eq!(theirs.changes_people(), [sam.id, kim.id, member.id]);
        assert!(theirs.always_waits());
        let names = theirs.names().into_iter();
        let people = names.filter(|(kind, ..)| *kind == KnownKind::Person);
        assert_eq!(people.count(), 3);
    }

    fn who_is() -> Named<MembershipId> {
        who(MembershipId::new())
    }

    #[test]
    fn a_person_and_whatever_had_another_name_is_told_of() {
        let known = |kind, before: usize, was_at: usize| {
            let one = Before {
                was: "Payroll".to_owned(),
                until: None,
                by: None,
                by_agent: true,
            };
            Known {
                id: Uuid::nil(),
                kind,
                name: "Test".to_owned(),
                before: vec![one.clone(); before],
                at: Vec::new(),
                was_at: vec![one; was_at],
                people: None,
                came: None,
                left_at: None,
            }
        };
        assert!(!known(KnownKind::App, 0, 0).is_told());
        assert!(known(KnownKind::App, 1, 0).is_told());
        assert!(known(KnownKind::App, 0, 1).is_told());
        assert!(known(KnownKind::Person, 0, 0).is_told());
    }

    #[test]
    fn ten_people_may_lose_something_and_eleven_not() {
        let lose = |now: usize, lately| Did {
            lose: (0..now).map(|_| MembershipId::new()).collect(),
            lately,
            ..Did::default()
        };
        let none = BTreeSet::new();
        let many = BTreeSet::from([Risk::TakesFromMany]);
        for (now, lately, risks) in [
            (0, 0, &none),
            (10, 0, &none),
            (11, 0, &many),
            (1, 9, &none),
            (1, 10, &many),
            // Whoever takes nothing from anyone is not asked for what was taken before.
            (0, 40, &none),
        ] {
            assert_eq!(&lose(now, lately).risks(), risks, "{now} and {lately}");
        }
        let there = |gain| Did {
            elsewhere: vec![(OrganizationId::new(), Event::SessionEnded, gain)],
            ..Did::default()
        };
        assert_eq!(there(true).risks(), BTreeSet::from([Risk::OpensToOthers]));
        assert_eq!(
            there(false).risks(),
            BTreeSet::from([Risk::TakesFromOthers])
        );

        // One line of many decides.
        let mut did = Did {
            events: vec![invited(Role::Member), invited(Role::Owner)],
            ..Did::default()
        };
        did.events.push(invited(Role::Member));
        assert_eq!(did.risks(), BTreeSet::from([Risk::MakesOwner]));
        assert_eq!(did.needs(), Role::Owner);
        assert_eq!(Did::default().needs(), Role::Admin);
    }

    #[test]
    fn a_key_for_named_apps_writes_of_nothing_else() {
        let (mine, other) = (at(AppId::new()), at(AppId::new()));
        let apps = BTreeSet::from([mine.id]);
        let secret = |app: &Mention<AppId>| Event::AppSecretMade {
            app: app.clone(),
            without_ids: false,
        };
        assert!(secret(&mine).is_within(&apps));
        assert!(!secret(&other).is_within(&apps));
        assert!(!secret(&mine).is_within(&BTreeSet::new()));
        // Whoever may say yes to somebody who asks for an app may say no as well.
        let declined = |app: &Mention<AppId>| Event::AccessDeclined {
            member: who(MembershipId::new()),
            app: app.clone(),
        };
        assert!(declined(&mine).is_within(&apps));
        assert!(!declined(&other).is_within(&apps));
        let plan = Event::PlanApplied {
            plan: PlanId::new(),
            file: "main".to_owned(),
        };
        assert!(plan.is_within(&apps));
        // A login is the whole organization's, whichever app it is opened to.
        let login = Named {
            id: OutsideLoginId::new(),
            name: "Google".to_owned(),
        };
        let (app, closed) = (mine.clone(), login.clone());
        assert!(!Event::OutsideLoginOpened { login, app }.is_within(&apps));
        let app = mine.clone();
        assert!(!Event::OutsideLoginClosed { login: closed, app }.is_within(&apps));
        // Not even one that it would make itself.
        assert!(!Event::AppAdded { app: mine.clone() }.is_within(&apps));
        let group = at(GroupId::new());
        assert!(!Event::GroupAdded { group }.is_within(&apps));
        assert!(!key(Some(Role::Auditor), true).is_within(&apps));
    }

    #[test]
    fn what_was_made_is_found_by_its_id() {
        let (app, group) = (at(AppId::new()), at(GroupId::new()));
        let (agent, invitation) = (who(AgentId::new()), InvitationId::new());
        let new = key(None, false);
        let Event::KeyMade { key, .. } = &new else {
            panic!("{new:?}")
        };
        let ids = [
            app.id.as_uuid(),
            group.id.as_uuid(),
            agent.id.as_uuid(),
            key.as_uuid(),
            invitation.as_uuid(),
        ];
        let made = [
            Event::AppAdded { app: app.clone() },
            Event::GroupAdded { group },
            Event::AgentAdded {
                agent,
                role: Role::Admin,
                client_id: None,
            },
            new,
            Event::InvitationMade {
                invitation,
                address: "robin@example.com".to_owned(),
                role: Role::Member,
                groups: Vec::new(),
                app: None,
                app_role: None,
                by_hand: false,
                handed: false,
                by_app: None,
            },
        ];
        assert_eq!(made.map(|event| event.made()), ids.map(Some));
        let (plan, file) = (PlanId::new(), "main".to_owned());
        let applied = Event::PlanApplied { plan, file };
        assert_eq!(applied.made(), Some(plan.as_uuid()));
        let key = crate::SamlKeyId::new();
        assert_eq!(Event::SamlKeyAdded { key }.made(), Some(key.as_uuid()));
        let login = Named {
            id: crate::OutsideLoginId::new(),
            name: "Google".to_owned(),
        };
        let id = login.id.as_uuid();
        let set_up = crate::OutsideLoginNoted {
            key_may_be_known: Vec::new(),
            kind: "google".to_owned(),
            issuer: None,
            client_id: None,
            only: None,
            lets_in: "here_or_invited".to_owned(),
            sign_in_address: None,
            certificates: Vec::new(),
            on: false,
            connected: false,
            none_signed: false,
            customers_of: Vec::new(),
        };
        assert_eq!(Event::OutsideLoginAdded { login, set_up }.made(), Some(id));
        let removed = Event::AppRemoved {
            app,
            for_good: ForGood::default(),
        };
        assert_eq!(removed.made(), None);
    }

    /// Refusal: of whoever is named and did not sign up from outside no change says so, whatever else is in it.
    #[test]
    fn only_whoever_signed_up_is_said_to_come_from_outside() {
        let [colleague, kim] = [who(MembershipId::new()), who(MembershipId::new())];
        let put_in = |member: &Named<MembershipId>| Event::GroupMemberAdded {
            group: at(GroupId::new()),
            member: member.clone(),
        };
        let given = |to| Event::AccessGiven {
            app: at(AppId::new()),
            to,
            role: None,
            by_app: None,
        };
        let person = |member: &Named<MembershipId>| given(Holder::Person(member.clone()));
        let to_group = given(Holder::Group(at(GroupId::new())));
        let outside = Some(Risk::LetsInStranger);
        let put_in_kim = put_in(&kim);
        let of = [
            (put_in(&colleague), None),
            (person(&colleague), None),
            (to_group.clone(), outside),
            (put_in_kim.clone(), outside),
            (person(&kim), outside),
        ];
        let mut did = Did {
            events: of.iter().map(|(event, _)| event.clone()).collect(),
            ..Did::default()
        };
        assert_eq!(did.risks(), BTreeSet::new());
        did.strangers = vec![kim.clone()];
        let known = |member: &Named<MembershipId>, is_stranger| Known {
            id: member.id.as_uuid(),
            kind: KnownKind::Person,
            name: member.name.clone(),
            before: Vec::new(),
            at: Vec::new(),
            was_at: Vec::new(),
            people: None,
            came: Some(Came {
                since: OffsetDateTime::UNIX_EPOCH,
                invited: None,
                shown: true,
                is_stranger,
                by_login: None,
                like_them: Vec::new(),
            }),
            left_at: None,
        };
        let asked = Asked {
            risks: did.risks(),
            plan: None,
            file: None,
            all: 0,
            events: did.events.clone(),
            elsewhere: Vec::new(),
            lose: 0,
            losers: Vec::new(),
            lately: 0,
            needs: Role::Admin,
            known: vec![known(&colleague, false), known(&kim, true)],
            unchanged: 0,
            not_known: 0,
            alone_at: Vec::new(),
            about: BTreeSet::new(),
            names_given: Vec::new(),
            accounts: Vec::new(),
            to_take: BTreeMap::new(),
            seen: String::new(),
        };
        for (event, risk) in &of {
            assert_eq!(did.risk_of(event), *risk, "{event:?}");
            assert_eq!(asked.risk_of(event), *risk, "{event:?}");
        }
        assert_eq!(asked.gravest(), (Some(&put_in_kim), 2));
        // Which of these groups they are in is not said, so no app is named that they may not get.
        let to_groups = Asked {
            events: vec![put_in(&colleague), to_group],
            ..asked
        };
        assert_eq!(to_groups.gravest(), (None, 0));
        assert_eq!(to_groups.asked_for().app, None);

        // Where nobody can be named for it, it is asked about all the same.
        did.events = vec![put_in(&colleague)];
        assert_eq!(did.risks(), [Risk::LetsInStranger].into());
    }

    /// An agent that asks to end an admin and others is not asked about the admin alone.
    #[test]
    fn each_who_leaves_is_a_thing_to_tell() {
        let ends = |roles: &[Role]| Event::MembershipEnded {
            member: Named {
                id: MembershipId::new(),
                name: "Kim Lind".to_owned(),
            },
            roles: roles.iter().copied().collect(),
            on_date: None,
        };
        let mut events: Vec<_> = (0..12).map(|_| ends(&[Role::Member])).collect();
        events.push(ends(&[Role::Admin]));
        let did = Did {
            events,
            ..Did::default()
        };
        let asked = Asked {
            risks: did.risks(),
            events: did.events,
            ..Asked::unreadable()
        };
        let admin = asked.events.last();
        assert_eq!(asked.gravest(), (admin, 12));
        assert_eq!(asked.asked_for().more, Some(12));
    }

    #[test]
    fn a_sign_in_is_fresh_for_less_than_fifteen_minutes() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(365);
        let here = OrganizationId::new();
        let rules = Rules {
            methods: [Method::Passkey, Method::OutsideLogin].into(),
            ..Rules::default()
        };
        let only_outside = Rules {
            methods: [Method::OutsideLogin].into(),
            ..Rules::default()
        };
        let shown_to = |rules: &Rules, proofs: &[(SignedInBy, Duration)]| {
            // Also where its server says that they signed in anew: that is for an app.
            let proof = |(by, ago): &(SignedInBy, Duration)| ProofRow {
                is_anew: matches!(by, SignedInBy::OutsideLogin(_)),
                ..ProofRow::new(Proven::SignIn(*by), now - *ago)
            };
            let session = SessionRow {
                person_disabled_at: None,
                revoked_at: None,
                expires_at: now + Duration::HOUR,
                last_seen_at: now,
                idle: Duration::ZERO,
                seen_in: Vec::new(),
                proofs: proofs.iter().map(proof).collect(),
            };
            signed_in_lately(&session, here, rules, now)
        };
        let shown = |proofs: &[_]| shown_to(&rules, proofs);
        let ago = |ago| shown(&[(SignedInBy::Passkey, ago)]);
        let again = Err(ApprovalFailure::SignInAgain);
        assert_eq!(ago(Duration::ZERO), Ok(()));
        assert_eq!(ago(Duration::minutes(15) - Duration::SECOND), Ok(()));
        assert_eq!(ago(Duration::minutes(15)), again);
        assert_eq!(ago(Duration::HOUR), again);
        // Refusal R60: by an outside login never, however short ago, nor does it make an old passkey younger. Whoever
        // came by that alone is told so, or they would sign in again by it for ever.
        let outside = SignedInBy::OutsideLogin(crate::OutsideLogin::only(here));
        let own = Err(ApprovalFailure::SignInByOwnMeans);
        assert_eq!(shown(&[(outside, Duration::ZERO)]), own);
        let both = |ago| shown(&[(SignedInBy::Passkey, ago), (outside, Duration::ZERO)]);
        assert_eq!(both(Duration::HOUR), again);
        assert_eq!(both(Duration::MINUTE), Ok(()));
        // Nor for an app that asks for a sign-in from just now.
        let at = |ago: Duration| now - ago;
        let mut session = crate::Session {
            id: crate::SessionId::new(),
            person: crate::PersonId::new(),
            proofs: vec![
                ProofRow::new(Proven::SignIn(SignedInBy::Passkey), at(Duration::HOUR)),
                ProofRow::new(Proven::SignIn(outside), at(Duration::ZERO)),
            ],
        };
        assert_eq!(session.last_shown(true), Some(at(Duration::HOUR)));
        assert_eq!(session.last_shown(false), Some(now));
        // Only its own organization has that server's word that they signed in anew.
        let anew = |of| {
            let proof = ProofRow::new(
                Proven::SignIn(SignedInBy::OutsideLogin(crate::OutsideLogin::only(of))),
                now,
            );
            ProofRow {
                is_anew: true,
                ..proof
            }
        };
        let elsewhere = OrganizationId::new();
        session.proofs = vec![session.proofs[1].clone(), anew(elsewhere)];
        assert_eq!(session.last_shown_to(here, true), None);
        assert_eq!(session.last_shown_to(here, false), Some(now));
        assert_eq!(session.last_shown_to(elsewhere, true), Some(now));
        assert_eq!(shown_to(&only_outside, &[(outside, Duration::ZERO)]), own);
        let by_passkey = [(SignedInBy::Passkey, Duration::ZERO)];
        assert_eq!(shown_to(&only_outside, &by_passkey), Ok(()));
    }
}
