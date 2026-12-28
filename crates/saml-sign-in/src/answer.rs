//! What an app is told of somebody who was let in, from how it is set up and what there is to tell.

use hallkeep_core::{
    Granted, Profile, Proven, SamlApp, SamlConnection, SamlNameFormat, SamlSigned, SamlSource,
    SignInTells,
};
use hallkeep_saml::{
    Answer, App, Attribute, Called, Ids, NameFormat, Posted, Refusal, Signed, Signer, WantedFormat,
    Way,
};
use time::OffsetDateTime;

use crate::app::app;
use crate::kept::KeptRequest;
use crate::ways::classes;

/// So many groups and roles fit into every answer. With more, it is found out before the app counts as
/// opened whether they do.
const SURELY_FIT: usize = 200;

/// What the decision found, which is over once the app counts as opened.
pub struct Decided {
    tells: SignInTells,
    taken: Vec<Proven>,
}

impl Decided {
    pub fn of(granted: &Granted) -> Self {
        Self {
            tells: granted.tells().clone(),
            taken: granted.taken().to_vec(),
        }
    }

    /// Whether they signed in as the app asked, by what the organization's own rules took.
    pub fn is_as_asked(&self, request: &KeptRequest) -> bool {
        self.way(request, &classes(&self.taken)).class().is_some()
    }

    fn way<'a>(&self, request: &'a KeptRequest, proven: &'a [&'a str]) -> Way<'a> {
        Way {
            asked: request.wants.way.as_ref(),
            proven,
        }
    }

    /// Whether the app would take it all. The person is anybody here, whose name is as long as any can be.
    pub fn is_too_much(
        &self,
        saved: &SamlApp,
        request: &KeptRequest,
        signer: &Signer,
        now: OffsetDateTime,
    ) -> Result<bool, Refusal> {
        let mut attributes = saved.connection.attributes.iter();
        let groups = self.tells.groups.as_ref().map_or(0, |all| all.len());
        let many = groups.max(self.tells.roles.len()) > SURELY_FIT;
        let is_told = |from| matches!(from, SamlSource::Groups | SamlSource::Roles);
        if !(many && attributes.any(|one| is_told(one.from))) {
            return Ok(false);
        }
        let longest = "a".repeat(hallkeep_saml::LONGEST_NAME);
        let anybody = Profile {
            subject: None,
            name: longest.clone(),
            given_name: Some(longest.clone()),
            family_name: Some(longest.clone()),
            address: Some(longest.clone()),
        };
        let ids = Ids {
            answer: [0; 20],
            assertion: [1; 20],
        };
        match self.answer(saved, request, (&longest, &anybody), ids, signer, now) {
            Err(Refusal::TooMuchToSay) => Ok(true),
            tried => tried.map(|_| false),
        }
    }

    /// The signed answer. `saved` is the app from the moment in which it was opened, and so is who they are:
    /// what they are called there, and the rest.
    pub fn answer(
        &self,
        saved: &SamlApp,
        request: &KeptRequest,
        (name, profile): (&str, &Profile),
        ids: Ids,
        signer: &Signer,
        now: OffsetDateTime,
    ) -> Result<Posted, Refusal> {
        let connection = &saved.connection;
        let app: App = app(connection)?;
        let subject = profile.subject.map(|subject| subject.to_string());
        let attributes = connection.attributes.iter().map(|one| Attribute {
            name: &one.name,
            values: match one.from {
                SamlSource::PermanentId => subject.as_deref().into_iter().collect(),
                SamlSource::Address => profile.address.as_deref().into_iter().collect(),
                SamlSource::Name => vec![profile.name.as_str()],
                SamlSource::GivenName => profile.given_name.as_deref().into_iter().collect(),
                SamlSource::FamilyName => profile.family_name.as_deref().into_iter().collect(),
                SamlSource::Groups => {
                    let groups = self.tells.groups.iter().flatten();
                    groups.map(String::as_str).collect()
                }
                SamlSource::Roles => self.tells.roles.iter().map(String::as_str).collect(),
            },
        });
        let proven = classes(&self.taken);
        let answer = Answer {
            to: request.to(&app)?,
            answers: request.id.as_deref(),
            ids,
            now,
            signed_in_at: self.tells.auth_time,
            way: self.way(request, &proven),
            until: None,
            person: Called {
                name,
                format: match connection.naming.format {
                    SamlNameFormat::Unspecified => NameFormat::Unspecified,
                    SamlNameFormat::Email => NameFormat::Email,
                    SamlNameFormat::Persistent => NameFormat::Persistent,
                },
                within: connection.naming.within.as_deref(),
                meant_for: connection.naming.meant_for.as_deref(),
            },
            attributes: attributes.collect(),
            signed: match connection.signed {
                SamlSigned::Both => Signed::Both,
                SamlSigned::Answer => Signed::Answer,
                SamlSigned::Assertion => Signed::Assertion,
            },
        };
        answer.sign(signer)
    }
}

/// Whether the app is set up to get the kind of name that it asks for (refusal R48).
pub fn is_name_as_asked(connection: &SamlConnection, request: &KeptRequest) -> bool {
    let Some(wanted) = &request.wants.name else {
        return true;
    };
    let naming = &connection.naming;
    let is_format = match &wanted.format {
        // `unspecified` leaves it to us as well.
        WantedFormat::Any | WantedFormat::One(NameFormat::Unspecified) => true,
        WantedFormat::One(NameFormat::Email) => naming.format == SamlNameFormat::Email,
        WantedFormat::One(NameFormat::Persistent) => naming.format == SamlNameFormat::Persistent,
        WantedFormat::Another(_) => false,
    };
    is_format && (wanted.meant_for.is_none() || wanted.meant_for == naming.meant_for)
}
