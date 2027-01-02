//! What is left to look at once the database was restored from a backup (ticket 53): what came back with it and only
//! somebody who knows what happened since can judge. `docs/backups.md` says how each is looked at.

use time::OffsetDateTime;

use crate::{Acting, Management};

/// That the database was restored, for as long as no owner has said that all was looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToLookThrough {
    pub restored_at: OffsetDateTime,
    /// The newest thing that the backup knew of. It can have been made later than that.
    pub known_until: Option<OffsetDateTime>,
    /// From when on the audit log no longer keeps the restore, by how long it is kept today. It is not said after that.
    pub said_until: OffsetDateTime,
    pub items: Vec<CameAlong>,
}

/// One thing that came along with a backup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameAlong {
    People,
    Access,
    WaysIn,
    Rules,
    Apps,
    OutsideLogins,
    SamlCertificate,
    SamlNames,
    Names,
    Invitations,
    Agents,
    Accounts,
}

/// Who can see to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhoSeesToIt {
    Admins,
    /// What an owner has is out of an admin's reach.
    AdminsButForOwners,
    Owners,
    EachPerson,
}

impl WhoSeesToIt {
    pub fn says(self) -> &'static str {
        match self {
            Self::Admins => "An admin or an owner can change it.",
            Self::AdminsButForOwners => {
                "An admin or an owner can change it. Where it is about an owner, only an owner can."
            }
            Self::EachPerson => "Each person looks at their own. Ask everybody, and owners first.",
            Self::Owners => "An owner takes it out again, on the page of that person.",
        }
    }
}

impl CameAlong {
    /// In the order in which to look at them: whoever should not be here goes first.
    pub const ALL: [Self; 12] = [
        Self::People,
        Self::WaysIn,
        Self::Access,
        Self::Rules,
        Self::Apps,
        Self::SamlCertificate,
        Self::SamlNames,
        Self::OutsideLogins,
        Self::Accounts,
        Self::Agents,
        Self::Invitations,
        Self::Names,
    ];

    /// A name for programs, which never changes.
    pub fn code(self) -> &'static str {
        match self {
            Self::People => "people",
            Self::Access => "access",
            Self::WaysIn => "ways_in",
            Self::Rules => "rules",
            Self::Apps => "apps",
            Self::OutsideLogins => "outside_logins",
            Self::SamlCertificate => "saml_certificate",
            Self::SamlNames => "saml_names",
            Self::Names => "names",
            Self::Invitations => "invitations",
            Self::Agents => "agents",
            Self::Accounts => "accounts",
        }
    }

    /// Whether it works again as it did in the backup. The others ended, or wait,
    /// or `hallkeep restored` says more of them than this.
    pub fn is_back(self) -> bool {
        !matches!(
            self,
            Self::SamlNames | Self::Invitations | Self::Agents | Self::Accounts
        )
    }

    /// What is so now.
    pub fn says(self) -> &'static str {
        match self {
            Self::People => {
                "Whoever has left since the backup is a member again, with their roles and apps."
            }
            Self::Access => "A role, a group or an app that was taken away since is given again.",
            Self::WaysIn => {
                "A passkey, a second step or a password that was removed or changed since works again."
            }
            Self::Rules => {
                "The sign-in rules, and the domains whose people join by themselves, are those of the backup."
            }
            Self::Apps => {
                "Apps are as they were, also to whom they are offered, and a secret that was replaced since is the old one."
            }
            Self::OutsideLogins => {
                "Outside logins are as they were, and one that was turned off since is on again."
            }
            Self::SamlCertificate => {
                "If the certificate that signs for apps with SAML was replaced since, the old one signs again."
            }
            Self::SamlNames => {
                "Apps with SAML know each person by a name or an address, and which Hallkeep told them since is forgotten. Whoever gets one that was somebody else's gets into that account, so look in the app first."
            }
            Self::Names => "A name or an address that was removed since is there again.",
            Self::Invitations => {
                "Open invitations have ended, and whoever joined since is not here. Invite again whoever is still wanted: \"hallkeep invitation list\" names those whose invitation ended."
            }
            Self::Agents => {
                "Some agents have no key that works. Each of them that is still wanted needs a new one."
            }
            Self::Accounts => {
                "Hallkeep changes no account in an app until somebody has read what it would change there, and agreed."
            }
        }
    }

    pub fn who(self) -> WhoSeesToIt {
        match self {
            Self::People | Self::Access => WhoSeesToIt::AdminsButForOwners,
            Self::WaysIn => WhoSeesToIt::EachPerson,
            Self::Names => WhoSeesToIt::Owners,
            _ => WhoSeesToIt::Admins,
        }
    }

    /// The page where it is looked at, of the Hallkeep at this address and in the organization with this name.
    pub fn page(self, issuer: &str, organization: &str) -> String {
        let within = match self {
            Self::WaysIn => return format!("{issuer}/ways-in"),
            // A person's own page has their roles, groups and apps.
            Self::People | Self::Access | Self::Invitations => "people",
            // Most of them have left.
            Self::Names => "people?ended=true",
            Self::Apps | Self::SamlNames | Self::Accounts => "apps",
            Self::Rules => "settings?open=setting.signin",
            Self::OutsideLogins => "settings?open=outside-logins",
            Self::SamlCertificate => "settings?open=setting.certificate",
            Self::Agents => "agents",
        };
        format!("{issuer}/console/{organization}/{within}")
    }
}

pub trait AfterRestore: Management {
    /// What is left to look at. None when the database was never restored, or an owner has said that it is done.
    fn to_look_through(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<Option<ToLookThrough>, Self::Error>> + Send;

    /// An owner says that all was looked at. Only a person can: no agent knows what happened since the backup. Once it
    /// was said, saying it again changes nothing.
    fn looked_through(&self, by: &Acting) -> impl Future<Output = Result<(), Self::Error>> + Send;
}
