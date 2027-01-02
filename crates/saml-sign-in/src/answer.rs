//! What an app is told of somebody who was let in, from how it is set up and what there is to tell.

use std::collections::BTreeSet;

use hallkeep_core::{
    Granted, Mention, Profile, Proven, SamlApp, SamlConnection, SamlNameAsked, SamlNameFormat,
    SamlSigned, SamlSource, SignInTells, Tried,
};
use hallkeep_saml::{
    Answer, App, Attribute, Called, Ids, NameFormat, Posted, Refusal, Signed, Signer, WantedFormat,
    Way,
};
use time::OffsetDateTime;

use crate::app::app;
use crate::kept::KeptRequest;
use crate::ways::classes;

/// What groups and roles can take in an answer that surely fits, in bytes. An answer has 1 MiB, and all else in it takes
/// less than is left, also with as many attributes as there can be and the longest names. With more, it is found out
/// before the app counts as opened whether it fits.
const SURELY_FIT: usize = 768 * 1024;
/// Whoever has no more groups and roles than this was never measured before, and got in wherever the answer fitted. So
/// they are turned away only where it cannot, whatever they are called.
const ONCE_NOT_MEASURED: usize = 200;
/// The most that one byte of a text takes where it is written: a quotation mark.
const OF_A_BYTE: usize = 6;
/// The most that stands around a value.
const AROUND_A_VALUE: usize = 256;

/// How the standard calls a name that is new at each sign-in.
const TRANSIENT: &str = "urn:oasis:names:tc:SAML:2.0:nameid-format:transient";

/// What the decision found, which is over once the app counts as opened.
pub struct Decided {
    tells: SignInTells,
    taken: Vec<Proven>,
    /// How the app was set up in that moment: whether it is answered also where it does not get what it asks for.
    anyway: bool,
}

impl Decided {
    pub fn of(granted: &Granted, connection: &SamlConnection) -> Self {
        Self {
            tells: granted.tells().clone(),
            taken: granted.taken().to_vec(),
            anyway: connection.answers_anyway,
        }
    }

    /// None where it is not known what the app would be told.
    pub fn tried(tried: Tried, connection: &SamlConnection) -> Option<Self> {
        Some(Self {
            tells: tried.tells?,
            taken: tried.taken,
            anyway: connection.answers_anyway,
        })
    }

    /// Somebody with these groups and roles, of whom nothing else is known. There is an answer about them only
    /// to be measured.
    pub fn of_anybody(app: &SamlApp, groups: &BTreeSet<String>, roles: &BTreeSet<String>) -> Self {
        Self {
            tells: SignInTells {
                organization: Mention {
                    id: app.owner,
                    name: String::new(),
                    title: String::new(),
                },
                roles: roles.clone(),
                groups: Some(groups.clone()),
                auth_time: OffsetDateTime::UNIX_EPOCH,
                proofs: Vec::new(),
            },
            taken: Vec::new(),
            anyway: app.connection.answers_anyway,
        }
    }

    /// Whether they signed in as the app asked, by what the organization's own rules took.
    pub fn is_as_asked(&self, request: &KeptRequest) -> bool {
        as_asked(request, &classes(&self.taken)).class().is_some()
    }

    /// What the answer says of how they signed in. What was asked for is named only where it was met.
    fn way<'a>(&self, request: &'a KeptRequest, proven: &'a [&'a str]) -> Way<'a> {
        let way = as_asked(request, proven);
        let is_left_open = self.anyway && way.class().is_none();
        Way {
            asked: way.asked.filter(|_| !is_left_open),
            ..way
        }
    }

    /// The class that the answer names. None where there would be no answer.
    pub fn class(&self, request: &KeptRequest) -> Option<String> {
        let proven = classes(&self.taken);
        self.way(request, &proven).class().map(str::to_owned)
    }

    /// What the app is told beside a name, in the order of its settings.
    pub fn attributes<'a>(
        &'a self,
        connection: &'a SamlConnection,
        profile: &'a Profile,
    ) -> Vec<Attribute<'a>> {
        let attributes = connection.attributes.iter().map(|one| Attribute {
            name: &one.name,
            values: match one.from {
                SamlSource::PermanentId => profile.subject.as_deref().into_iter().collect(),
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
        attributes.collect()
    }

    /// By the letters of all that is told, in each attribute that tells it. Few groups can be too much as well, where an
    /// app is told them under many names.
    pub fn can_be_too_much(&self, connection: &SamlConnection) -> bool {
        let takes = |values: &BTreeSet<String>| -> usize {
            let each = values.iter();
            each.map(|one| one.len() * OF_A_BYTE + AROUND_A_VALUE).sum()
        };
        let groups = self.tells.groups.as_ref().map_or(0, takes);
        let roles = takes(&self.tells.roles);
        let all = connection.attributes.iter().map(|one| match one.from {
            SamlSource::Groups => groups,
            SamlSource::Roles => roles,
            _ => 0,
        });
        all.sum::<usize>() > SURELY_FIT
    }

    /// Whether the app would take it all. The person is anybody here, whose name is as long as any can be, or as short for
    /// whoever is in few groups.
    pub fn is_too_much(
        &self,
        saved: &SamlApp,
        request: &KeptRequest,
        signer: &Signer,
        now: OffsetDateTime,
    ) -> Result<bool, Refusal> {
        if !self.can_be_too_much(&saved.connection) {
            return Ok(false);
        }
        let groups = self.tells.groups.as_ref().map_or(0, BTreeSet::len);
        let are_few = groups.max(self.tells.roles.len()) <= ONCE_NOT_MEASURED;
        let called = match are_few {
            true => "a".to_owned(),
            // The letter that takes the most room where it is written.
            false => "\"".repeat(hallkeep_saml::LONGEST_NAME),
        };
        let known = (!are_few).then(|| called.clone());
        let anybody = Profile {
            subject: known.clone(),
            name: called.clone(),
            given_name: known.clone(),
            family_name: known.clone(),
            address: known,
            name_there: None,
        };
        let ids = Ids {
            answer: [0; 20],
            assertion: [1; 20],
        };
        match self.answer(saved, request, (&called, &anybody), ids, signer, now) {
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
            attributes: self.attributes(connection, profile),
            signed: match connection.signed {
                SamlSigned::Both => Signed::Both,
                SamlSigned::Answer => Signed::Answer,
                SamlSigned::Assertion => Signed::Assertion,
            },
        };
        answer.sign(signer)
    }
}

fn as_asked<'a>(request: &'a KeptRequest, proven: &'a [&'a str]) -> Way<'a> {
    Way {
        asked: request.wants.way.as_ref(),
        proven,
    }
}

/// In our own words. What an app calls a kind that is not made here is told to nobody.
pub fn kind_of(asked: &WantedFormat) -> SamlNameAsked {
    match asked {
        WantedFormat::Any | WantedFormat::One(NameFormat::Unspecified) => {
            SamlNameAsked::Unspecified
        }
        WantedFormat::One(NameFormat::Email) => SamlNameAsked::Email,
        WantedFormat::One(NameFormat::Persistent) => SamlNameAsked::Persistent,
        WantedFormat::Another(kind) if kind == TRANSIENT => SamlNameAsked::Transient,
        WantedFormat::Another(_) => SamlNameAsked::Other,
    }
}

/// Whether the app is set up to get the kind of name that it asks for (refusal R48).
pub fn is_name_as_asked(connection: &SamlConnection, request: &KeptRequest) -> bool {
    let Some(wanted) = &request.wants.name else {
        return true;
    };
    let naming = &connection.naming;
    kind_of(&wanted.format).is_met_by(naming.format)
        && (wanted.meant_for.is_none() || wanted.meant_for == naming.meant_for)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use hallkeep_core::{
        AppId, Mention, OrganizationId, SamlAddress, SamlAttribute, SamlNameFrom, SamlNaming,
    };
    use hallkeep_saml::{LONGEST_NAME, NewKey};
    use time::macros::datetime;

    use super::*;

    const NOW: OffsetDateTime = datetime!(2027-01-10 12:00 UTC);

    fn app_told_groups() -> SamlApp {
        SamlApp {
            app: Mention {
                id: AppId::new(),
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            owner: OrganizationId::new(),
            version: 1,
            connection: SamlConnection {
                id: "https://wiki.example.com".to_owned(),
                addresses: vec![SamlAddress {
                    address: "https://wiki.example.com/saml".to_owned(),
                    number: None,
                }],
                certificates: Vec::new(),
                checks_requests: false,
                naming: SamlNaming {
                    format: SamlNameFormat::Unspecified,
                    from: SamlNameFrom::PermanentId,
                    within: None,
                    meant_for: None,
                },
                attributes: vec![SamlAttribute {
                    name: "groups".to_owned(),
                    from: SamlSource::Groups,
                }],
                signed: SamlSigned::Assertion,
                answers_anyway: false,
            },
        }
    }

    fn in_groups(many: usize) -> Decided {
        let group = |at: usize| format!("{at:0>200}");
        Decided {
            tells: SignInTells {
                organization: Mention {
                    id: OrganizationId::new(),
                    name: "northwind".to_owned(),
                    title: "Northwind".to_owned(),
                },
                roles: BTreeSet::new(),
                groups: Some((0..many).map(group).collect()),
                auth_time: NOW,
                proofs: Vec::new(),
            },
            taken: Vec::new(),
            anyway: false,
        }
    }

    /// Somebody whose id at the app takes the most room that one can is refused before the app counts as
    /// opened, and not by a fault once it does.
    #[test]
    fn the_longest_id_is_measured_with_the_letter_that_takes_the_most_room() {
        let app = app_told_groups();
        let request = KeptRequest::begun_here(&app, NOW);
        let key = NewKey::make("ours", NOW).unwrap();
        let signer = Signer::open(
            "https://login.example.com/saml",
            key.private_key.expose(),
            &key.certificate,
        )
        .unwrap();
        let length = |many: usize, letter: &str| {
            let name = letter.repeat(LONGEST_NAME);
            let profile = Profile {
                subject: Some(name.clone()),
                name: name.clone(),
                given_name: None,
                family_name: None,
                address: None,
                name_there: None,
            };
            let ids = Ids {
                answer: [0; 20],
                assertion: [1; 20],
            };
            let made = in_groups(many).answer(&app, &request, (&name, &profile), ids, &signer, NOW);
            match made {
                Ok(posted) => Some(posted.document().len()),
                Err(Refusal::TooMuchToSay) => None,
                Err(other) => panic!("{other}"),
            }
        };
        // Each group takes the same room, so the number that only just does not fit can be reckoned.
        let (some, more) = (length(300, "\"").unwrap(), length(301, "\"").unwrap());
        let first_over = 300 + (1024 * 1024 - some) / (more - some) + 1;
        assert!(length(first_over - 1, "\"").is_some());
        assert_eq!(length(first_over, "\""), None);
        // With any plain letter it still fits, so that one measures too little.
        assert!(length(first_over, "a").is_some());
        for (many, is_too_much) in [(first_over - 1, false), (first_over, true)] {
            let measured = in_groups(many).is_too_much(&app, &request, &signer, NOW);
            assert_eq!(measured.unwrap(), is_too_much, "{many}");
        }
    }

    /// The most groups of which an answer can be made. Of `over` there is none.
    fn most_that_fit(mut over: usize, fits: impl Fn(usize) -> bool) -> usize {
        let mut most = 1;
        while over - most > 1 {
            let between = most.midpoint(over);
            match fits(between) {
                true => most = between,
                false => over = between,
            }
        }
        most
    }

    /// What is not measured fits, whatever it is made of: the most that is taken for sure is made here, with the letter
    /// that takes the most room or the shortest values, in one attribute or in all there can be. What is over that is
    /// measured, also of few groups.
    #[test]
    fn whatever_is_not_measured_fits() {
        let key = NewKey::make("ours", NOW).unwrap();
        let signer = Signer::open(
            "https://login.example.com/saml",
            key.private_key.expose(),
            &key.certificate,
        )
        .unwrap();
        let longest = "\"".repeat(LONGEST_NAME);
        let profile = Profile {
            subject: Some(longest.clone()),
            name: longest.clone(),
            given_name: Some(longest.clone()),
            family_name: Some(longest.clone()),
            address: Some(longest.clone()),
            name_there: None,
        };
        let ids = Ids {
            answer: [0; 20],
            assertion: [1; 20],
        };
        // The rest of the 50 attributes have a name of theirs, each as long as one can be.
        for (of_groups, letter, length, not_measured) in [
            (1, "\"", 200, 500),
            (1, "a", 6, 2500),
            (1, "\u{1f511}", 50, 500),
            (50, "\"", 200, 10),
            (50, "a", 6, 50),
        ] {
            let mut app = app_told_groups();
            app.connection.signed = SamlSigned::Both;
            app.connection.attributes = (0..50)
                .map(|at| SamlAttribute {
                    name: format!("{at:\"<LONGEST_NAME$}"),
                    from: match at < of_groups {
                        true => SamlSource::Groups,
                        false => SamlSource::Name,
                    },
                })
                .collect();
            let told = |many: usize| {
                let mut decided = in_groups(0);
                let group = |at: usize| format!("{at:0>6}{}", letter.repeat(length - 6));
                decided.tells.groups = Some((0..many).map(group).collect());
                decided
            };
            let is_measured = |many: &usize| told(*many).can_be_too_much(&app.connection);
            let first = (0..10_000).find(is_measured).unwrap();
            let what = format!("{first} groups of {length} under {of_groups} names");
            assert!(first > not_measured, "{what}");
            let request = KeptRequest::begun_here(&app, NOW);
            let most = told(first - 1);
            let made = most.answer(&app, &request, (&longest, &profile), ids, &signer, NOW);
            assert!(made.is_ok(), "{what}: {:?}", made.err());
            let is_too_much = most.is_too_much(&app, &request, &signer, NOW);
            assert!(!is_too_much.unwrap(), "{what}");
        }

        // So few under so many names were never measured, and were too much only after the app counted as opened.
        let mut app = app_told_groups();
        app.connection.attributes = (0..50)
            .map(|at| SamlAttribute {
                name: at.to_string(),
                from: SamlSource::Groups,
            })
            .collect();
        let request = KeptRequest::begun_here(&app, NOW);
        for (many, is_too_much) in [(200, true), (1, false)] {
            let measured = in_groups(many).is_too_much(&app, &request, &signer, NOW);
            assert_eq!(measured.unwrap(), is_too_much);
        }
        // Whoever is in few groups and got in before still does, although with a longer name it would be too much.
        app.connection.attributes = (0..50)
            .map(|at| SamlAttribute {
                name: at.to_string(),
                from: match at < 46 {
                    true => SamlSource::Groups,
                    false => SamlSource::Name,
                },
            })
            .collect();
        let of = |letter: &str| {
            let name = letter.repeat(LONGEST_NAME);
            let profile = Profile {
                subject: None,
                name: name.clone(),
                given_name: None,
                family_name: None,
                address: None,
                name_there: None,
            };
            most_that_fit(ONCE_NOT_MEASURED, |many| {
                let made = in_groups(many);
                let made = made.answer(&app, &request, (&name, &profile), ids, &signer, NOW);
                made.is_ok()
            })
        };
        let (most, with_the_longest) = (of("a"), of("\""));
        assert!(with_the_longest < most, "there is a band between the two");
        let measured = in_groups(most).is_too_much(&app, &request, &signer, NOW);
        assert!(!measured.unwrap(), "{most}");
        // Whoever is in many is measured with all that an app can be told of somebody, each as long as it can be.
        for one in &mut app.connection.attributes[1..] {
            one.from = SamlSource::GivenName;
        }
        let nobody = Profile {
            subject: None,
            name: "a".to_owned(),
            given_name: None,
            family_name: None,
            address: None,
            name_there: None,
        };
        let most = most_that_fit(10_000, |many| {
            let made = in_groups(many);
            let made = made.answer(&app, &request, (&longest, &nobody), ids, &signer, NOW);
            made.is_ok()
        });
        assert!(most > ONCE_NOT_MEASURED);
        let many = in_groups(most);
        assert!(many.is_too_much(&app, &request, &signer, NOW).unwrap());
        // Who is told of none is not measured, however many there are.
        app.connection.attributes[0].from = SamlSource::Name;
        app.connection.attributes.truncate(1);
        assert!(!in_groups(10_000).can_be_too_much(&app.connection));
        // Roles count as groups do.
        app.connection.attributes[0].from = SamlSource::Roles;
        let mut roles = in_groups(10_000);
        roles.tells.roles = roles.tells.groups.take().unwrap();
        assert!(roles.can_be_too_much(&app.connection));
    }
}
