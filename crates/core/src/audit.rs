//! What the audit log can say.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    AgentId, AppId, EntryId, GroupId, Holder, KeyId, MembershipId, Mention, OrganizationId, Proven,
    Reason, Role, SignInRefusal, SignedInBy,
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

/// A person or an agent with what they were called at the time, because the entry can outlive them.
/// What has a short name and a title is a [`Mention`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named<I> {
    pub id: I,
    pub name: String,
}

/// A setting that was changed, as text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub field: String,
    pub from: String,
    pub to: String,
}

/// An entry of the audit log as an organization reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: EntryId,
    pub at: OffsetDateTime,
    /// One of [`Event::KINDS`].
    pub kind: String,
    pub actor: EntryActor,
    /// What the person was shown to quote.
    pub reference: Option<String>,
    /// The rest of the [`Event`], as JSON.
    pub details: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryActor {
    /// `person`, `agent`, `operator` or `system`.
    pub kind: String,
    /// A membership or an agent.
    pub id: Option<Uuid>,
    /// What they were called at the time.
    pub name: Option<String>,
}

/// Which entries to read. What is None leaves nothing out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryFilter {
    pub kind: Option<String>,
    /// The id of the membership or the agent that did it.
    pub actor: Option<Uuid>,
    /// The id of anything that the entry names, such as an app.
    pub about: Option<Uuid>,
    /// What a person was shown to quote.
    pub reference: Option<String>,
    pub from: Option<OffsetDateTime>,
    /// Not itself in it.
    pub until: Option<OffsetDateTime>,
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
        app: Mention<AppId>,
        /// What the app asked to be told, of what there is.
        scopes: Vec<String>,
        /// The claims among it that there is nothing to tell for: `email`, when the person has
        /// shown no address to be theirs.
        without: Vec<String>,
    },
    AppRefused {
        app: Mention<AppId>,
        reason: Reason,
    },
    /// An app asked for a sign-in, or for what came of one, in a way that is wrong or that cannot be
    /// met. `app` is None when it is not known.
    AppRequestRefused {
        app: Option<Mention<AppId>>,
        why: RequestFault,
        /// The sign-in that it was about, as the app knows it (`sid` in its tokens).
        sign_in: Option<Uuid>,
        /// What was wrong, cut and cleaned. Never a secret, a code or a verifier.
        sent: Option<String>,
        /// What would have been right, when that is a list.
        allowed: Vec<String>,
    },

    OrganizationMade {
        organization: Mention<OrganizationId>,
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

    GroupAdded {
        group: Mention<GroupId>,
    },
    /// The access that was given to it went with it.
    GroupRemoved {
        group: Mention<GroupId>,
    },
    GroupMemberAdded {
        group: Mention<GroupId>,
        member: Named<MembershipId>,
    },
    GroupMemberRemoved {
        group: Mention<GroupId>,
        member: Named<MembershipId>,
    },

    AppAdded {
        app: Mention<AppId>,
    },
    AppChanged {
        app: Mention<AppId>,
        changes: Vec<Change>,
    },
    /// All access to it went with it.
    AppRemoved {
        app: Mention<AppId>,
    },
    /// The one before stopped working.
    AppSecretMade {
        app: Mention<AppId>,
    },
    AccessGiven {
        app: Mention<AppId>,
        to: Holder<Named<MembershipId>, Mention<GroupId>>,
    },
    AccessTaken {
        app: Mention<AppId>,
        from: Holder<Named<MembershipId>, Mention<GroupId>>,
    },

    AgentAdded {
        agent: Named<AgentId>,
        role: Role,
    },
    KeyMade {
        agent: Named<AgentId>,
        key: KeyId,
        #[serde(with = "time::serde::rfc3339")]
        expires_at: OffsetDateTime,
    },
    KeyEnded {
        agent: Named<AgentId>,
        key: KeyId,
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

/// What is wrong with what an app sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestFault {
    /// No app has this client id.
    AppUnknown,
    /// It did not prove that it is the app: its secret is missing or wrong, or it has none.
    AppNotProven,
    /// To send the person back to, and not one of the app's.
    RedirectAddress,
    /// Something is missing, there twice, too long, or cannot be read.
    Unreadable,
    /// A part of the standard that Hallkeep does not do.
    NotSupported,
    /// Without the scope `openid`.
    Scope,
    /// The app has to use PKCE and did not.
    PkceMissing,
    /// PKCE that is not S256.
    PkceMethod,
    /// The app named whom it means, and someone else signed in.
    SomeoneElse,
    /// The app insists on a way of signing in that is not the one the person used.
    WayOfSignIn,
    CodeUnknown,
    CodeOfAnotherApp,
    CodeExpired,
    /// For the second time. What came of the first has ended.
    CodeUsed,
    /// The sign-in that the code was for had ended.
    CodeOver,
    /// Another one than the code was sent to.
    CodeRedirectAddress,
    /// PKCE's verifier is missing, or does not belong to what was sent at the start.
    VerifierWrong,
    /// PKCE's verifier came although nothing was sent for it at the start.
    VerifierNotExpected,
}

impl Event {
    /// The name of every kind there is.
    pub const KINDS: &[&str] = &[
        "session_started",
        "session_stepped_up",
        "session_ended",
        "sign_in_refused",
        "passkey_added",
        "organization_made",
        "recovery_link_made",
        "app_opened",
        "app_refused",
        "app_request_refused",
        "role_given",
        "role_taken",
        "membership_ended",
        "group_added",
        "group_removed",
        "group_member_added",
        "group_member_removed",
        "app_added",
        "app_changed",
        "app_removed",
        "app_secret_made",
        "access_given",
        "access_taken",
        "agent_added",
        "key_made",
        "key_ended",
        "ring_key_added",
        "signing_key_added",
        "signing_key_activated",
        "signing_key_retired",
        "signing_key_removed",
    ];
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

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
        let app = Mention {
            id: AppId::from_uuid(id),
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        };
        let robin = json!({ "id": id, "name": "Robin" });
        let wiki = json!({ "id": id, "name": "wiki", "title": "Wiki" });
        let refused = |reason| Event::AppRefused {
            app: app.clone(),
            reason,
        };
        let outside = SignedInBy::OutsideLogin(OrganizationId::from_uuid(id));
        let totp = Proven::SecondStep(SecondStep::Totp);
        let group = Mention {
            id: GroupId::from_uuid(id),
            name: "staff".to_owned(),
            title: "Staff".to_owned(),
        };
        let agent = Named {
            id: AgentId::from_uuid(id),
            name: "ops".to_owned(),
        };
        let key = KeyId::from_uuid(id);
        let staff = json!({ "id": id, "name": "staff", "title": "Staff" });
        let ops = json!({ "id": id, "name": "ops" });
        let mut kinds = Vec::new();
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
                    organization: Mention {
                        id: OrganizationId::from_uuid(id),
                        name: "northwind".to_owned(),
                        title: "Northwind".to_owned(),
                    },
                },
                json!({ "kind": "organization_made",
                    "organization": { "id": id, "name": "northwind", "title": "Northwind" } }),
            ),
            (
                Event::RecoveryLinkMade {
                    owner: member.clone(),
                },
                json!({ "kind": "recovery_link_made", "owner": robin }),
            ),
            (
                Event::AppOpened {
                    app: app.clone(),
                    scopes: vec!["openid".to_owned()],
                    without: vec!["email".to_owned()],
                },
                json!({ "kind": "app_opened", "app": wiki, "scopes": ["openid"],
                    "without": ["email"] }),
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
                Event::AppRequestRefused {
                    app: Some(app.clone()),
                    why: RequestFault::RedirectAddress,
                    sign_in: Some(id),
                    sent: Some("https://other.example.com".to_owned()),
                    allowed: vec!["https://wiki.example.com".to_owned()],
                },
                json!({
                    "kind": "app_request_refused",
                    "app": wiki,
                    "why": "redirect_address",
                    "sign_in": id,
                    "sent": "https://other.example.com",
                    "allowed": ["https://wiki.example.com"],
                }),
            ),
            (
                Event::AppRequestRefused {
                    app: None,
                    why: RequestFault::AppUnknown,
                    sign_in: None,
                    sent: None,
                    allowed: Vec::new(),
                },
                json!({
                    "kind": "app_request_refused",
                    "app": null,
                    "why": "app_unknown",
                    "sign_in": null,
                    "sent": null,
                    "allowed": [],
                }),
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
                    member: member.clone(),
                    roles: BTreeSet::from([Role::Member]),
                },
                json!({ "kind": "membership_ended", "member": robin, "roles": ["member"] }),
            ),
            (
                Event::GroupAdded {
                    group: group.clone(),
                },
                json!({ "kind": "group_added", "group": staff }),
            ),
            (
                Event::GroupRemoved {
                    group: group.clone(),
                },
                json!({ "kind": "group_removed", "group": staff }),
            ),
            (
                Event::GroupMemberAdded {
                    group: group.clone(),
                    member: member.clone(),
                },
                json!({ "kind": "group_member_added", "group": staff, "member": robin }),
            ),
            (
                Event::GroupMemberRemoved {
                    group: group.clone(),
                    member: member.clone(),
                },
                json!({ "kind": "group_member_removed", "group": staff, "member": robin }),
            ),
            (
                Event::AppAdded { app: app.clone() },
                json!({ "kind": "app_added", "app": wiki }),
            ),
            (
                Event::AppChanged {
                    app: app.clone(),
                    changes: vec![Change {
                        field: "enabled".to_owned(),
                        from: "true".to_owned(),
                        to: "false".to_owned(),
                    }],
                },
                json!({ "kind": "app_changed", "app": wiki,
                    "changes": [{ "field": "enabled", "from": "true", "to": "false" }] }),
            ),
            (
                Event::AppRemoved { app: app.clone() },
                json!({ "kind": "app_removed", "app": wiki }),
            ),
            (
                Event::AppSecretMade { app: app.clone() },
                json!({ "kind": "app_secret_made", "app": wiki }),
            ),
            (
                Event::AccessGiven {
                    app: app.clone(),
                    to: Holder::Group(group.clone()),
                },
                json!({ "kind": "access_given", "app": wiki, "to": { "group": staff } }),
            ),
            (
                Event::AccessTaken {
                    app: app.clone(),
                    from: Holder::Person(member.clone()),
                },
                json!({ "kind": "access_taken", "app": wiki, "from": { "person": robin } }),
            ),
            (
                Event::AgentAdded {
                    agent: agent.clone(),
                    role: Role::Admin,
                },
                json!({ "kind": "agent_added", "agent": ops, "role": "admin" }),
            ),
            (
                Event::KeyMade {
                    agent: agent.clone(),
                    key,
                    expires_at: datetime!(2027-01-10 12:00 UTC),
                },
                json!({ "kind": "key_made", "agent": ops, "key": id,
                    "expires_at": "2027-01-10T12:00:00Z" }),
            ),
            (
                Event::KeyEnded { agent, key },
                json!({ "kind": "key_ended", "agent": ops, "key": id }),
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
            kinds.push(stored["kind"].as_str().unwrap().to_owned());
            assert_eq!(serde_json::from_value::<Event>(stored).unwrap(), event);
        }
        kinds.dedup();
        assert_eq!(kinds, Event::KINDS);
        assert!(serde_json::from_value::<Event>(Value::Null).is_err());
    }
}
