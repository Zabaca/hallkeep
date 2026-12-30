//! One type for each kind of id, so that a group's id cannot be used where an app's belongs.
//!
//! Hallkeep makes every id itself. An id read from a request only ever looks something up: what
//! creates a record ([`crate::NewGroup`] and its like) has no field for one, and the store makes it.
//! A customer's own id for something goes in its `external_id`.

use time::OffsetDateTime;
use uuid::Uuid;

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(Uuid);

        impl $name {
            /// A new id (UUIDv7, so ids made later sort later).
            #[allow(clippy::new_without_default, reason = "each call gives another value")]
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }

            /// An id that already exists, to look something up by.
            pub fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            pub fn as_uuid(self) -> Uuid {
                self.0
            }
        }
    };
}

/// Ids an organization's admins may see. They are written as plain UUIDs.
macro_rules! shown_id {
    ($(#[$doc:meta])* $name:ident) => {
        id!($(#[$doc])* #[derive(serde::Serialize, serde::Deserialize)] #[serde(transparent)] $name);

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }

        impl std::str::FromStr for $name {
            type Err = uuid::Error;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                text.parse().map(Self)
            }
        }
    };
}

id!(
    /// A person, in the whole installation.
    ///
    /// Two organizations that were both shown it could find out that they share the person
    /// (ADR 0002), so it cannot be serialized. An organization is shown the [`MembershipId`], and
    /// an app is given the person's id in `subjects`.
    ///
    /// ```compile_fail
    /// fn shown<T: serde::Serialize>() {}
    /// shown::<hallkeep_core::PersonId>();
    /// ```
    ///
    /// ```
    /// fn shown<T: serde::Serialize>() {}
    /// shown::<hallkeep_core::MembershipId>();
    /// ```
    PersonId
);
id!(
    /// A person's session with Hallkeep. It is not the secret in the cookie.
    SessionId
);
shown_id!(OrganizationId);
shown_id!(IssuerId);
shown_id!(MembershipId);
shown_id!(GroupId);
shown_id!(RoleId);
shown_id!(AppId);
shown_id!(
    /// An app that is offered to another organization.
    OfferId
);
shown_id!(AppSessionId);
shown_id!(AgentId);
shown_id!(
    /// Access that was given once, to a person or a group.
    AccessId
);
shown_id!(
    /// An entry of the audit log.
    EntryId
);
shown_id!(
    /// What is kept between asking for a passkey and its answer. It is worth nothing in another
    /// browser.
    StepId
);
shown_id!(
    /// What someone was on their way to when they were asked to sign in. It is worth nothing in
    /// another browser.
    RequestId
);
impl RequestId {
    /// When it was kept, to the millisecond.
    pub fn made_at(self) -> OffsetDateTime {
        made_at(self.0)
    }
}

/// When an id of ours was made, to the millisecond.
pub(crate) fn made_at(id: Uuid) -> OffsetDateTime {
    let at = id.get_timestamp().map(|at| at.to_unix());
    let at = at.map(|(seconds, nanos)| i128::from(seconds) * 1_000_000_000 + i128::from(nanos));
    let at = at.and_then(|at| OffsetDateTime::from_unix_timestamp_nanos(at).ok());
    at.unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

shown_id!(
    /// A login at another server, as an organization set it up.
    OutsideLoginId
);
shown_id!(
    /// A key's own id. It is not the secret that an agent sends.
    KeyId
);

// Tickets 11 to 17, each with its own.
shown_id!(
    /// Work that waits to be done. What is sealed for it is sealed for this id.
    JobId
);
id!(
    /// Six digits that were sent to an address.
    EmailCodeId
);
id!(
    /// What someone has proven while they are asked for the second step.
    FirstStepId
);
shown_id!(InvitationId);
shown_id!(
    /// What a person asked for, as they see it themselves. No organization is shown it.
    AskedId
);
shown_id!(
    /// Somebody who waits for an app, in one organization.
    AccessRequestId
);
shown_id!(PlanId);
shown_id!(ApprovalId);
shown_id!(
    /// What an organization signs with for SAML.
    SamlKeyId
);
shown_id!(
    /// What would come from another login server, as an owner is asked about it.
    MoveId
);
shown_id!(
    /// What would be done with the accounts in an app, as somebody is asked about it.
    PreviewId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_id_sorts_later() {
        let (first, second) = (GroupId::new(), GroupId::new());
        assert!(first < second);
        assert_eq!(first.as_uuid().get_version_num(), 7);
    }

    #[test]
    fn a_request_says_when_it_was_kept() {
        let before = OffsetDateTime::now_utc() - time::Duration::MILLISECOND;
        let at = RequestId::new().made_at();
        assert!((before..=OffsetDateTime::now_utc()).contains(&at), "{at}");
    }

    #[test]
    fn an_id_reads_back_what_it_writes() {
        let id = AppId::new();
        assert_eq!(id.to_string().parse::<AppId>().unwrap(), id);
        assert_eq!(id.to_string(), id.as_uuid().to_string());
        assert_eq!(AppId::from_uuid(id.as_uuid()), id);
        assert!("not an id".parse::<AppId>().is_err());
    }
}
