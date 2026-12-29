//! The roles inside Hallkeep, what each may do, and who may change them.

use std::collections::BTreeSet;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{Actor, AgentId, KeyId, OrganizationId, PersonId, Place, SessionId, Storage};

/// A role inside Hallkeep. The later in this list, the higher, and a higher one may do all that a
/// lower one may. Roles in an app are the app's own and have nothing to do with these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Opens the apps they were given access to, and sees nothing of the organization.
    Member,
    /// Reads everything and changes nothing.
    Auditor,
    /// Reads everything, and starts the recovery of someone who cannot sign in.
    Helper,
    /// Changes everything, but for who is an owner.
    Admin,
    /// An admin whom only another owner can change. There is always one.
    Owner,
}

/// One thing a role allows. What a person may do with their own sign-in methods and sessions is not
/// here, since it takes no role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// The organization, its people, groups, apps, access and agents.
    Read,
    ReadAuditLog,
    /// Starting a recovery for someone. Whoever does never sees the link.
    StartRecovery,
    /// The organization's settings, with its sign-in rules.
    ChangeOrganization,
    /// Invitations, memberships and the roles inside Hallkeep.
    ManagePeople,
    ManageGroups,
    /// Apps, their connections, and which organizations they are open to.
    ManageApps,
    ManageAccess,
    /// Agents and their keys.
    ManageAgents,
}

impl Role {
    pub const ALL: [Self; 5] = [
        Self::Member,
        Self::Auditor,
        Self::Helper,
        Self::Admin,
        Self::Owner,
    ];

    pub fn permissions(self) -> &'static [Permission] {
        use Permission::*;
        match self {
            Self::Member => &[],
            Self::Auditor => &[Read, ReadAuditLog],
            Self::Helper => &[Read, ReadAuditLog, StartRecovery],
            Self::Admin | Self::Owner => &[
                Read,
                ReadAuditLog,
                StartRecovery,
                ChangeOrganization,
                ManagePeople,
                ManageGroups,
                ManageApps,
                ManageAccess,
                ManageAgents,
            ],
        }
    }

    pub fn may(self, permission: Permission) -> bool {
        self.permissions().contains(&permission)
    }

    /// Whether someone with this role may hand out the other one, or take it away.
    pub fn reaches(self, other: Self) -> bool {
        other <= self
    }

    /// The key the role is stored under.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Auditor => "auditor",
            Self::Helper => "helper",
            Self::Admin => "admin",
            Self::Owner => "owner",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.as_str() == name)
    }
}

/// Someone acting in one organization, who was let in to do so: a person by
/// [`crate::decide_inside`], an agent by [`decide_key`], or the operator at the machine.
///
/// The role is the one held when it was made. It answers whether to go on with a request. The store
/// looks again in the transaction of each change whether they still stand here, and as what.
///
/// ```compile_fail,E0451
/// # use hallkeep_core::*;
/// fn pose_as_owner(organization: OrganizationId, actor: Actor, through: Through) -> Acting {
///     Acting { organization, actor, through, role: Role::Owner }
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct Acting {
    organization: OrganizationId,
    actor: Actor,
    through: Through,
    role: Role,
}

/// What let someone in to act, which has to be good still when they change something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Through {
    /// It never goes into a log that an organization reads: it names the person.
    Session {
        person: PersonId,
        session: SessionId,
    },
    Key(KeyId),
    /// The operator's place at the machine itself.
    Machine,
}

impl Acting {
    pub(crate) fn person(place: Place, through: Through, role: Role) -> Self {
        Self {
            organization: place.organization,
            actor: Actor::Person(place.membership),
            through,
            role,
        }
    }

    /// Whoever runs the installation, from the machine itself. Never for what came over the network:
    /// it may do everything. A test in the `hallkeep` crate allows it there only.
    pub fn operator(organization: OrganizationId) -> Self {
        Self {
            organization,
            actor: Actor::Operator,
            through: Through::Machine,
            role: Role::Owner,
        }
    }

    pub fn organization(&self) -> OrganizationId {
        self.organization
    }

    pub fn actor(&self) -> Actor {
        self.actor
    }

    pub fn through(&self) -> Through {
        self.through
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn may(&self, permission: Permission) -> bool {
        self.role.may(permission)
    }
}

/// A key as it is stored, with the agent it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyRow {
    pub id: KeyId,
    pub expires_at: OffsetDateTime,
    pub ended_at: Option<OffsetDateTime>,
    pub organization: OrganizationId,
    pub agent: AgentId,
    /// The agent's.
    pub role: Role,
    /// It reads and changes nothing, whatever its agent's role allows.
    pub read_only: bool,
    pub agent_ended_at: Option<OffsetDateTime>,
    /// Whoever it goes back to, with the highest role that each has now: the agent whose key made it,
    /// and the person who made it or the key before it. None for one who may do nothing here any more:
    /// an agent that ended, and a person who left or is disabled. Empty for a key that was made at the
    /// machine itself, which stands by itself.
    pub makers: Vec<Option<Role>>,
}

impl KeyRow {
    /// What the key does now, unless it has ended. None when whoever it goes back to may do nothing here
    /// any more.
    pub fn role_now(&self) -> Option<Role> {
        within_makers(within_key(self.role, self.read_only), &self.makers)
    }
}

/// What a key may do of what its agent's role allows. One that only reads does as an auditor does, who
/// changes nothing.
pub fn within_key(role: Role, read_only: bool) -> Role {
    if read_only {
        role.min(Role::Auditor)
    } else {
        role
    }
}

/// The role that counts for whoever has these. Everyone in an organization is at least a member.
pub fn highest(held: &BTreeSet<Role>) -> Role {
    held.last().copied().unwrap_or(Role::Member)
}

/// What a key does now, which is never more than each of its makers may. None when one of them may do
/// nothing here any more.
pub fn within_makers(role: Role, makers: &[Option<Role>]) -> Option<Role> {
    makers
        .iter()
        .try_fold(role, |least, maker| maker.map(|maker| least.min(maker)))
}

pub trait KeyStorage: Storage {
    /// The key with this hash, also when it has ended.
    fn key_row(
        &self,
        hash: [u8; 32],
    ) -> impl Future<Output = Result<Option<KeyRow>, Self::Error>> + Send;
}

/// Why a key does not open anything. Whoever is told has shown the key itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyRefused {
    #[error(
        "There is no such key. Check that all of it was copied, and that it is for this server."
    )]
    Unknown,
    #[error("This key was ended. Ask an admin for a new one.")]
    Ended,
    #[error("This key has expired. Ask an admin for a new one.")]
    Expired,
    /// They left, are disabled, or are an agent that ended. Which of these is not said.
    #[error(
        "Whoever made this key may do nothing here any more, so the key does nothing either. Ask someone else, who is an admin, to make a new one."
    )]
    MakerGone,
}

impl KeyRefused {
    /// A name for programs, which never changes.
    pub fn code(self) -> &'static str {
        match self {
            Self::Unknown => "key_unknown",
            Self::Ended => "key_ended",
            Self::Expired => "key_expired",
            Self::MakerGone => "key_maker_gone",
        }
    }
}

/// Whether the agent that showed a key may act, and where. `hash` is that of the key.
pub async fn decide_key<S: KeyStorage>(
    storage: &S,
    hash: [u8; 32],
    now: OffsetDateTime,
) -> Result<Result<Acting, KeyRefused>, S::Error> {
    Ok(judge_key(storage.key_row(hash).await?, now))
}

/// The same from a key that was read already.
pub fn judge_key(row: Option<KeyRow>, now: OffsetDateTime) -> Result<Acting, KeyRefused> {
    let key = row.ok_or(KeyRefused::Unknown)?;
    if key.ended_at.is_some() || key.agent_ended_at.is_some() {
        return Err(KeyRefused::Ended);
    }
    if key.expires_at <= now {
        return Err(KeyRefused::Expired);
    }
    let role = key.role_now().ok_or(KeyRefused::MakerGone)?;
    Ok(Acting {
        organization: key.organization,
        actor: Actor::Agent(key.agent),
        through: Through::Key(key.id),
        role,
    })
}

/// A change to what a member may do inside Hallkeep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleChange {
    Give(Role),
    Take(Role),
    /// The membership ends, and every role goes with it.
    End,
}

/// What such a change is judged by. The store reads it in the transaction that makes the change,
/// with every other such change in the organization held back until then.
#[derive(Clone, Debug)]
pub struct Standing {
    /// The highest role of whoever makes the change, now. None when they no longer stand here: their
    /// membership, session or key has ended, or they are disabled.
    pub by: Option<Role>,
    /// The roles held by the member it is about.
    pub held: BTreeSet<Role>,
    /// Whether another member is an owner who can get in: one whose membership has not ended, who is not
    /// disabled, and who has what the sign-in rules ask for.
    pub other_owner: bool,
}

/// The way out where no owner is left to count on: an address that somebody else wrote for an owner does
/// not count until they have said that it is theirs, and no refusal says whether that is what happened.
pub const AN_OWNER_CAN_SAY_SO: &str = "An owner who has not yet said that an address is theirs does not count \
    by it. Where that is all that is missing, it is enough that they sign in and say so.";

/// Why a change to someone's role is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotAllowed {
    #[error("Your role does not allow this. Ask an admin of the organization.")]
    Permission,
    #[error("This is about a role above yours. Ask someone who has that role.")]
    AboveOwnRole,
    #[error(
        "This is the last owner who counts as able to sign in by the organization's rules, and there is always one. Make someone else an owner first, who has what the rules ask for. {AN_OWNER_CAN_SAY_SO}"
    )]
    LastOwner,
    #[error(
        "Nobody starts their own recovery, because it says that someone else knows them. A key counts as whoever made it. Ask another admin of the organization, or have whoever runs Hallkeep make a link for an owner with \"hallkeep recover-owner\"."
    )]
    OwnRecovery,
}

impl NotAllowed {
    /// A name for programs, which never changes.
    pub fn code(self) -> &'static str {
        match self {
            Self::Permission => "not_permitted",
            Self::AboveOwnRole => "role_above_own",
            Self::LastOwner => "last_owner",
            Self::OwnRecovery => "own_recovery",
        }
    }
}

impl Standing {
    pub fn allows(&self, change: RoleChange) -> Result<(), NotAllowed> {
        let by = self
            .by
            .filter(|role| role.may(Permission::ManagePeople))
            .ok_or(NotAllowed::Permission)?;
        // Also a lower role of someone higher is out of reach.
        let changed = match change {
            RoleChange::Give(role) | RoleChange::Take(role) => Some(role),
            RoleChange::End => None,
        };
        if changed.max(self.held.last().copied()) > Some(by) {
            return Err(NotAllowed::AboveOwnRole);
        }
        let loses_owner = matches!(change, RoleChange::End | RoleChange::Take(Role::Owner))
            && self.held.contains(&Role::Owner);
        if loses_owner && !self.other_owner {
            return Err(NotAllowed::LastOwner);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;
    use time::macros::datetime;

    use super::*;
    use crate::MembershipId;

    /// What each permission is for, in the words of `docs/roles.md`.
    fn words(permission: Permission) -> &'static str {
        match permission {
            Permission::Read => {
                "See the organization, its people, groups, apps, access, agents and sign-in rules"
            }
            Permission::ReadAuditLog => {
                "Read and export the audit log, ask why somebody did not get into an app, and try an app"
            }
            Permission::StartRecovery => {
                "Start a recovery for someone who cannot sign in, without seeing the link"
            }
            Permission::ChangeOrganization => "Change the settings and the sign-in rules",
            Permission::ManagePeople => {
                "Invite people, end memberships, and give and take roles up to their own"
            }
            Permission::ManageGroups => "Add, change and remove groups and who is in them",
            Permission::ManageApps => {
                "Add, change and remove apps and their roles, and open them to other organizations"
            }
            Permission::ManageAccess => "Give and take access to apps",
            Permission::ManageAgents => "Make and end keys for agents, up to their own role",
        }
    }

    /// `docs/roles.md` is what the code allows. `HALLKEEP_WRITE=1` writes it.
    #[test]
    fn the_table_of_roles_is_committed() {
        let mut roles = Role::ALL;
        roles.reverse();
        let names: Vec<_> = roles.iter().map(|role| role.as_str()).collect();
        let mut made = format!(
            "# What each role may do

This is made from `crates/core/src/roles.rs` by `HALLKEEP_WRITE=1 cargo test -p hallkeep-core table_of_roles`.

These are the roles inside Hallkeep. A role in an app is the app's own and means nothing here, whatever it is called. Everyone in an organization is at least a member, who opens the apps they were given access to and sees nothing else. What people do with their own sign-in methods and sessions takes no role.

| | {} |
|---|{}
",
            names.join(" | "),
            "---|".repeat(names.len())
        );
        for permission in Role::Owner.permissions() {
            let marks = roles.map(|role| if role.may(*permission) { "yes" } else { "" });
            made += &format!("| {} | {} |\n", words(*permission), marks.join(" | "));
        }
        let up_to = roles.map(|role| {
            let all = Role::ALL.into_iter();
            let within =
                all.filter(|other| role.may(Permission::ManagePeople) && role.reaches(*other));
            let highest = within.max();
            highest.map_or(String::new(), |other| format!("up to {}", other.as_str()))
        });
        made += &format!(
            "| Give or take a role, end a membership, or make or end a key | {} |\n",
            up_to.join(" | ")
        );
        made += "\nNobody gives, takes or changes a role above their own, whoever it is about and by whichever way: directly, through a group, or with a key. What concerns someone with a higher role is out of reach as a whole. The last owner who can act cannot be removed, nor lose the role. Whoever has left holds no role any more, and what they had in an app is still theirs: to give it to somebody else takes a role that reaches the one they left with. Where the log does not go back that far, it takes an owner.\n\nA key never does more than whoever made it may do at that moment. When its maker loses a role, the key does as much less, and when they are given it back, as much more. When its maker leaves the organization or is disabled, the key is refused with `key_maker_gone`, and someone else has to make a new one; coming back does not wake it. A key that was made with a key goes back to the same person, however many keys lie between, and is not more than the agent whose key made it either. Taking a role answers with the keys that do less from then on. Only a key that was made at the machine, by whoever runs Hallkeep, has no maker to follow. Ending a key does not end those that were made with it, so that an agent can change its own key without a gap.\n";
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/roles.md");
        if std::env::var_os("HALLKEEP_WRITE").is_some() {
            std::fs::write(&file, &made).unwrap();
        }
        let committed = std::fs::read_to_string(&file).unwrap_or_default();
        assert!(
            committed == made,
            "docs/roles.md is not what the code allows. Run HALLKEEP_WRITE=1 cargo test -p hallkeep-core table_of_roles"
        );
    }

    #[test]
    fn a_higher_role_may_do_all_that_a_lower_one_may() {
        for pair in Role::ALL.windows(2) {
            let (lower, higher) = (pair[0], pair[1]);
            assert!(lower < higher);
            for permission in lower.permissions() {
                assert!(higher.may(*permission), "{higher:?} {permission:?}");
            }
        }
        for permission in Role::Owner.permissions() {
            let reads = matches!(permission, Permission::Read | Permission::ReadAuditLog);
            assert_eq!(Role::Auditor.may(*permission), reads, "{permission:?}");
            let helps = reads || *permission == Permission::StartRecovery;
            assert_eq!(Role::Helper.may(*permission), helps, "{permission:?}");
            assert!(!Role::Member.may(*permission));
            assert!(Role::Admin.may(*permission));
        }
    }

    #[test]
    fn a_role_reaches_those_up_to_itself() {
        assert!(Role::Admin.reaches(Role::Auditor));
        assert!(Role::Admin.reaches(Role::Admin));
        assert!(!Role::Admin.reaches(Role::Owner));
    }

    #[test]
    fn a_role_is_read_back_by_its_name() {
        for role in Role::ALL {
            assert_eq!(Role::from_name(role.as_str()), Some(role));
        }
        assert_eq!(Role::from_name("Owner"), None);
    }

    /// Every combination there is, against the rule said in another way.
    #[test]
    fn nobody_changes_a_role_above_their_own_and_an_owner_stays() {
        let mut allowed = 0;
        for by in Role::ALL {
            for held in 0..32_u8 {
                let held: BTreeSet<Role> = Role::ALL
                    .into_iter()
                    .filter(|role| held & (1 << *role as u8) != 0)
                    .collect();
                for other_owner in [false, true] {
                    let changes = Role::ALL
                        .into_iter()
                        .flat_map(|role| [RoleChange::Give(role), RoleChange::Take(role)])
                        .chain([RoleChange::End]);
                    for change in changes {
                        let standing = Standing {
                            by: Some(by),
                            held: held.clone(),
                            other_owner,
                        };
                        let mut touched: Vec<Role> = held.iter().copied().collect();
                        if let RoleChange::Give(role) | RoleChange::Take(role) = change {
                            touched.push(role);
                        }
                        let mut left = held.clone();
                        match change {
                            RoleChange::Give(_) => {}
                            RoleChange::Take(role) => drop(left.remove(&role)),
                            RoleChange::End => left.clear(),
                        }
                        let had_owner = other_owner || held.contains(&Role::Owner);
                        let has_owner = other_owner || left.contains(&Role::Owner);
                        let expected = if by < Role::Admin {
                            Err(NotAllowed::Permission)
                        } else if touched.iter().any(|role| *role > by) {
                            Err(NotAllowed::AboveOwnRole)
                        } else if had_owner && !has_owner {
                            Err(NotAllowed::LastOwner)
                        } else {
                            allowed += 1;
                            Ok(())
                        };
                        let answer = standing.allows(change);
                        assert_eq!(answer, expected, "{change:?} {standing:?}");
                    }
                }
            }
        }
        assert!(allowed > 0);
        let nobody = Standing {
            by: None,
            held: BTreeSet::new(),
            other_owner: true,
        };
        let refused = Err(NotAllowed::Permission);
        assert_eq!(nobody.allows(RoleChange::Give(Role::Member)), refused);
    }

    #[test]
    fn a_key_opens_until_it_ends() {
        let now = datetime!(2027-01-10 12:00 UTC);
        let key = KeyRow {
            id: KeyId::new(),
            expires_at: now + Duration::SECOND,
            ended_at: None,
            organization: OrganizationId::new(),
            agent: AgentId::new(),
            read_only: false,
            role: Role::Auditor,
            agent_ended_at: None,
            makers: Vec::new(),
        };
        let acting = judge_key(Some(key.clone()), now).unwrap();
        assert_eq!(acting.organization(), key.organization);
        assert_eq!(acting.actor(), Actor::Agent(key.agent));
        assert_eq!(acting.role(), Role::Auditor);
        assert_eq!(acting.through(), Through::Key(key.id));
        assert!(acting.may(Permission::Read) && !acting.may(Permission::ManageApps));

        let ended = KeyRow {
            ended_at: Some(now),
            ..key.clone()
        };
        let agent_ended = KeyRow {
            agent_ended_at: Some(now),
            ..key.clone()
        };
        for (row, at, refused) in [
            (None, now, KeyRefused::Unknown),
            (Some(ended), now, KeyRefused::Ended),
            (Some(agent_ended), now, KeyRefused::Ended),
            (Some(key.clone()), key.expires_at, KeyRefused::Expired),
        ] {
            assert_eq!(judge_key(row, at), Err(refused));
        }
    }

    #[test]
    fn a_key_that_only_reads_is_never_more_than_an_auditors() {
        for role in Role::ALL {
            assert_eq!(within_key(role, false), role);
            let reads = within_key(role, true);
            assert!(reads <= role && !reads.may(Permission::StartRecovery));
            assert_eq!(reads.may(Permission::Read), role.may(Permission::Read));
        }
    }

    /// Refusal R19, for each role of the agent and each that whoever made the key has now.
    #[test]
    fn a_key_does_no_more_than_the_least_of_its_makers() {
        let now = datetime!(2027-01-10 12:00 UTC);
        let judged = |role, makers| {
            let key = KeyRow {
                id: KeyId::new(),
                expires_at: now + Duration::SECOND,
                ended_at: None,
                organization: OrganizationId::new(),
                agent: AgentId::new(),
                read_only: false,
                role,
                agent_ended_at: None,
                makers,
            };
            judge_key(Some(key), now).map(|acting| acting.role())
        };
        for own in Role::ALL {
            assert_eq!(judged(own, vec![]), Ok(own));
            for person in Role::ALL {
                assert_eq!(judged(own, vec![Some(person)]), Ok(own.min(person)));
                for agent in Role::ALL {
                    let least = own.min(person).min(agent);
                    assert_eq!(judged(own, vec![Some(agent), Some(person)]), Ok(least));
                }
                for gone in [vec![None, Some(person)], vec![Some(person), None]] {
                    assert_eq!(judged(own, gone), Err(KeyRefused::MakerGone));
                }
            }
            assert_eq!(judged(own, vec![None]), Err(KeyRefused::MakerGone));
        }
    }

    #[test]
    fn each_refusal_has_a_code_of_its_own() {
        let keys = [
            KeyRefused::Unknown,
            KeyRefused::Ended,
            KeyRefused::Expired,
            KeyRefused::MakerGone,
        ];
        assert_eq!(
            keys.map(KeyRefused::code),
            ["key_unknown", "key_ended", "key_expired", "key_maker_gone"]
        );
        let changes = [
            NotAllowed::Permission,
            NotAllowed::AboveOwnRole,
            NotAllowed::LastOwner,
        ];
        assert_eq!(
            changes.map(NotAllowed::code),
            ["not_permitted", "role_above_own", "last_owner"]
        );
    }

    #[test]
    fn whoever_acts_is_named() {
        let place = Place {
            organization: OrganizationId::new(),
            membership: MembershipId::new(),
        };
        let through = Through::Session {
            person: PersonId::new(),
            session: SessionId::new(),
        };
        let person = Acting::person(place, through, Role::Admin);
        assert_eq!(person.through(), through);
        assert_eq!(person.actor(), Actor::Person(place.membership));
        assert_eq!(person.organization(), place.organization);
        let operator = Acting::operator(place.organization);
        assert_eq!(operator.actor(), Actor::Operator);
        assert_eq!(operator.through(), Through::Machine);
        assert_eq!(operator.role(), Role::Owner);
        assert_eq!(operator.organization(), place.organization);
    }
}
