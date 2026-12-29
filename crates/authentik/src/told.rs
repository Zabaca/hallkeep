use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::{App, KnownAs, KnownBy, Moving, Oidc, TheirApp, TheirPerson, seen};

/// What somebody has there beside a password.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SecondStep {
    /// The digits of an app on their phone.
    Digits,
    RecoveryCodes,
    Passkey,
    /// As authentik names it. One that is new is here too.
    Other(String),
}

impl SecondStep {
    pub(crate) fn of(kind: &str) -> Self {
        match kind {
            "authentik_stages_authenticator_totp.TOTPDevice" => Self::Digits,
            "authentik_stages_authenticator_static.StaticDevice" => Self::RecoveryCodes,
            "authentik_stages_authenticator_webauthn.WebAuthnDevice" => Self::Passkey,
            other => Self::Other(seen(other.rsplit('.').next().unwrap_or(other))),
        }
    }
}

/// What somebody can sign in with here, at most: whether they have a password there, and one that can
/// come, is only in authentik's database.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SignsIn {
    Password,
    PasswordAndDigits,
    /// What stood beside their password cannot come, and without it the password would open here what it
    /// did not open there.
    ByLetter,
}

impl SignsIn {
    pub fn with(steps: &BTreeSet<SecondStep>) -> Self {
        if steps.is_empty() {
            Self::Password
        } else if steps.contains(&SecondStep::Digits) {
            // Whatever else they have, these two were enough there.
            Self::PasswordAndDigits
        } else {
            Self::ByLetter
        }
    }
}

/// What authentik tells an app of those who can open it there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// Whom it knows by another id than [`App::known_by`] says, since somebody's code makes it.
    pub otherwise: BTreeSet<TheirPerson>,
    /// Those that it takes for one person.
    pub alike: Vec<BTreeSet<TheirPerson>>,
    /// Whether it is told what they are called there (`preferred_username`), by which it may know them.
    /// None when the ID token does not say.
    pub login: Option<bool>,
    /// The name that it is told so of each. A mapping of somebody's own can make it of anything.
    pub names: BTreeMap<TheirPerson, String>,
    /// The id of each whom authentik was asked about.
    pub ids: BTreeMap<TheirPerson, String>,
}

/// By app, those with OpenID Connect alone. None for one where authentik fails when it is asked.
pub type ToldTo = BTreeMap<TheirApp, Option<Told>>;

/// One answer: what an app is told of one person.
pub(crate) struct ToldOf {
    pub person: TheirPerson,
    pub id: String,
    pub login: Option<String>,
}

impl ToldOf {
    pub fn read(person: TheirPerson, claims: BTreeMap<String, Value>) -> Option<Self> {
        let id = match claims.get("sub")? {
            Value::String(id) => id.clone(),
            Value::Number(id) => id.to_string(),
            _ => return None,
        };
        Some(Self {
            person,
            id,
            login: claims.get("preferred_username").map(|name| match name {
                Value::String(name) => name.clone(),
                other => other.to_string(),
            }),
        })
    }
}

impl KnownAs {
    /// The id by which an app knows them.
    pub fn by(&self, known_by: KnownBy) -> String {
        match known_by {
            KnownBy::Hashed => self.hashed.clone(),
            KnownBy::Number => self.number.0.to_string(),
            KnownBy::Uuid => self.uuid.to_string(),
            KnownBy::Login => self.login.clone(),
            KnownBy::Address => self.address.clone(),
            KnownBy::Upn => self.upn.as_ref().unwrap_or(&self.hashed).clone(),
        }
    }
}

impl Moving {
    pub(crate) fn told(&self, app: &App, oidc: &Oidc, all: &[ToldOf]) -> Told {
        let mut by_id: BTreeMap<&str, BTreeSet<TheirPerson>> = BTreeMap::new();
        let mut otherwise = BTreeSet::new();
        for one in all {
            by_id.entry(&one.id).or_default().insert(one.person);
            let person = self.people.get(&one.person);
            let ours = person.zip(app.known_by);
            if ours.is_some_and(|(person, by)| person.known_as.by(by) != one.id) {
                otherwise.insert(one.person);
            }
        }
        Told {
            otherwise,
            alike: by_id.into_values().filter(|who| who.len() > 1).collect(),
            login: (oidc.told_in_id_token && !all.is_empty())
                .then(|| all.iter().any(|one| one.login.is_some())),
            names: all
                .iter()
                .filter_map(|one| Some((one.person, one.login.clone()?)))
                .collect(),
            ids: all.iter().map(|one| (one.person, one.id.clone())).collect(),
        }
    }
}
