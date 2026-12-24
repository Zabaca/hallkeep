//! What the audit log can say.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    AgentId, AppId, MembershipId, OrganizationId, Proven, Reason, Role, SignInRefusal, SignedInBy,
};

/// Who did something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    /// A person, as a member of the organization the entry is for.
    Person(MembershipId),
    Agent(AgentId),
    /// Whoever runs the installation, at the machine itself.
    Operator,
    /// Hallkeep on its own, such as when a time has come.
    System,
}

/// Something with what it was called at the time, because the entry can outlive it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named<I> {
    pub id: I,
    pub name: String,
}

/// Something that happened. The list is closed: what is not here is not written down, and each kind
/// says what is told of it. None can hold a secret, and none a [`crate::PersonId`], which would show
/// that two organizations share someone.
///
/// The kind and its details are stored, so a name here never changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    // A person's session is their own and not an organization's business: it would show when they
    // are busy elsewhere. An organization sees its apps and its console being opened.
    SessionStarted {
        by: SignedInBy,
    },
    SessionSteppedUp {
        with: Proven,
    },
    SessionEnded,
    SignInRefused {
        why: SignInRefusal,
    },
    /// To the person's own sign-in methods.
    PasskeyAdded,

    /// A sign-in to an app was allowed and issued. Whether the app took it, nobody tells us.
    AppOpened {
        app: Named<AppId>,
    },
    AppRefused {
        app: Named<AppId>,
        reason: Reason,
    },

    OrganizationMade {
        organization: Named<OrganizationId>,
    },
    /// Someone at the machine itself made a link with which this owner can add a passkey.
    RecoveryLinkMade {
        owner: Named<MembershipId>,
    },
    RoleGiven {
        to: Named<MembershipId>,
        role: Role,
    },
    RoleTaken {
        from: Named<MembershipId>,
        role: Role,
    },
    /// `roles` are those the member had, which went with it.
    MembershipEnded {
        member: Named<MembershipId>,
        roles: BTreeSet<Role>,
    },

    /// The database was used with a ring key for the first time.
    RingKeyAdded,
    SigningKeyAdded {
        key: Uuid,
    },
    SigningKeyActivated {
        key: Uuid,
    },
    SigningKeyRetired {
        key: Uuid,
    },
    SigningKeyRemoved {
        key: Uuid,
    },
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{Missing, SecondStep};

    /// These names are in every audit log there is.
    #[test]
    fn a_kind_and_its_details_are_stored_like_this() {
        let id = Uuid::from_u128(7);
        let member = Named {
            id: MembershipId::from_uuid(id),
            name: "Robin".to_owned(),
        };
        let app = Named {
            id: AppId::from_uuid(id),
            name: "Wiki".to_owned(),
        };
        let robin = json!({ "id": id, "name": "Robin" });
        let wiki = json!({ "id": id, "name": "Wiki" });
        let refused = |reason| Event::AppRefused {
            app: app.clone(),
            reason,
        };
        let outside = SignedInBy::OutsideLogin(OrganizationId::from_uuid(id));
        let totp = Proven::SecondStep(SecondStep::Totp);
        for (event, stored) in [
            (
                Event::SessionStarted {
                    by: SignedInBy::Passkey,
                },
                json!({ "kind": "session_started", "by": "passkey" }),
            ),
            (
                Event::SessionStarted { by: outside },
                json!({ "kind": "session_started", "by": { "outside_login": id } }),
            ),
            (
                Event::SessionSteppedUp { with: totp },
                json!({ "kind": "session_stepped_up", "with": { "second_step": "totp" } }),
            ),
            (Event::SessionEnded, json!({ "kind": "session_ended" })),
            (
                Event::SignInRefused {
                    why: SignInRefusal::PasskeyUnknown,
                },
                json!({ "kind": "sign_in_refused", "why": "passkey_unknown" }),
            ),
            (
                Event::SignInRefused {
                    why: SignInRefusal::PasskeyFailed,
                },
                json!({ "kind": "sign_in_refused", "why": "passkey_failed" }),
            ),
            (
                Event::SignInRefused {
                    why: SignInRefusal::PersonDisabled,
                },
                json!({ "kind": "sign_in_refused", "why": "person_disabled" }),
            ),
            (Event::PasskeyAdded, json!({ "kind": "passkey_added" })),
            (
                Event::OrganizationMade {
                    organization: Named {
                        id: OrganizationId::from_uuid(id),
                        name: "Robin".to_owned(),
                    },
                },
                json!({ "kind": "organization_made", "organization": robin }),
            ),
            (
                Event::RecoveryLinkMade {
                    owner: member.clone(),
                },
                json!({ "kind": "recovery_link_made", "owner": robin }),
            ),
            (
                Event::AppOpened { app: app.clone() },
                json!({ "kind": "app_opened", "app": wiki }),
            ),
            (
                refused(Reason::NoAccess),
                json!({ "kind": "app_refused", "app": wiki, "reason": "no_access" }),
            ),
            (
                refused(Missing::SecondStep.into()),
                json!({ "kind": "app_refused", "app": wiki, "reason": { "proof_missing": "second_step" } }),
            ),
            (
                Event::RoleGiven {
                    to: member.clone(),
                    role: Role::Admin,
                },
                json!({ "kind": "role_given", "to": robin, "role": "admin" }),
            ),
            (
                Event::RoleTaken {
                    from: member.clone(),
                    role: Role::Admin,
                },
                json!({ "kind": "role_taken", "from": robin, "role": "admin" }),
            ),
            (
                Event::MembershipEnded {
                    member,
                    roles: BTreeSet::from([Role::Member]),
                },
                json!({ "kind": "membership_ended", "member": robin, "roles": ["member"] }),
            ),
            (Event::RingKeyAdded, json!({ "kind": "ring_key_added" })),
            (
                Event::SigningKeyAdded { key: id },
                json!({ "kind": "signing_key_added", "key": id }),
            ),
            (
                Event::SigningKeyActivated { key: id },
                json!({ "kind": "signing_key_activated", "key": id }),
            ),
            (
                Event::SigningKeyRetired { key: id },
                json!({ "kind": "signing_key_retired", "key": id }),
            ),
            (
                Event::SigningKeyRemoved { key: id },
                json!({ "kind": "signing_key_removed", "key": id }),
            ),
        ] {
            assert_eq!(serde_json::to_value(&event).unwrap(), stored);
            assert_eq!(serde_json::from_value::<Event>(stored).unwrap(), event);
        }
        assert!(serde_json::from_value::<Event>(Value::Null).is_err());
    }
}
