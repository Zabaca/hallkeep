//! The part of a template that is about SAML: what Hallkeep is told of the app, and what the app is told of the
//! organization's login.
//!
//! It tells Hallkeep what "saml" tells it when an app is added by hand, and no more: nothing here turns off a
//! check, and no template has an app told groups or roles, by which apps give rights.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_core::{
    SamlAddress, SamlAttribute, SamlConnection, SamlNameFormat, SamlNameFrom, SamlNaming,
    SamlSigned, SamlSource, SamlUnfit,
};
use serde::{Deserialize, Deserializer};

use super::{Blank, Enter, NotMade, Place, Setting, Template, Told, leads_astray, names, put};

#[derive(Debug, Deserialize)]
pub struct Saml {
    pub(super) hallkeep: String,
    why: Option<String>,
    /// What has to be so before somebody begins, beside what the app costs.
    #[serde(default)]
    pub first: Vec<String>,
    /// What is done in the app once it is added, and no earlier: until then every sign-in from it is
    /// refused.
    once_added: Option<String>,
    add: Option<Add>,
    metadata_address: Option<String>,
    #[serde(rename = "where")]
    place: Place,
    pub settings: Vec<Setting>,
}

/// What Hallkeep is told of the app. A template whose app cannot be connected may say less.
#[derive(Debug, Deserialize)]
struct Add {
    #[serde(default)]
    id: String,
    #[serde(default)]
    addresses: Vec<String>,
    naming: Option<Naming>,
    #[serde(default)]
    attributes: Vec<Attribute>,
    launch_address: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Naming {
    #[serde(deserialize_with = "format")]
    format: SamlNameFormat,
    #[serde(deserialize_with = "name_from")]
    from: SamlNameFrom,
    within: Option<String>,
    meant_for: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Attribute {
    name: String,
    #[serde(deserialize_with = "source")]
    from: SamlSource,
    /// Whether the app does not work without it.
    #[serde(default)]
    required: bool,
}

/// One of the words that core has for something.
fn word<'de, D: Deserializer<'de>, T>(
    from: D,
    read: impl Fn(&str) -> Option<T>,
) -> Result<T, D::Error> {
    let word = String::deserialize(from)?;
    let none = || serde::de::Error::custom(format!("\"{word}\" is no word for this"));
    read(&word).ok_or_else(none)
}

fn format<'de, D: Deserializer<'de>>(from: D) -> Result<SamlNameFormat, D::Error> {
    word(from, SamlNameFormat::from_word)
}

fn name_from<'de, D: Deserializer<'de>>(from: D) -> Result<SamlNameFrom, D::Error> {
    word(from, SamlNameFrom::from_word)
}

/// Groups and roles are no words here: whoever adds an app says that it is told them.
fn source<'de, D: Deserializer<'de>>(from: D) -> Result<SamlSource, D::Error> {
    word(from, |word| {
        SamlSource::from_word(word)
            .filter(|one| !matches!(one, SamlSource::Groups | SamlSource::Roles))
    })
}

/// The app with SAML that a template makes of what was filled in.
#[derive(Debug)]
pub struct FilledSaml<'a> {
    pub template: &'a Template,
    saml: &'a Saml,
    blanks: BTreeMap<&'a str, String>,
    /// Without a certificate of the app's, and with its requests unchecked, as when one is added by hand
    /// and nothing more is said.
    pub connection: SamlConnection,
    pub launch_address: Option<String>,
    pub needs_full_name: bool,
}

/// What the organization's login is to the app, for its settings. It is the same for every app.
pub struct OwnSaml<'a> {
    pub id: &'a str,
    pub sign_in_address: &'a str,
    pub metadata_address: &'a str,
    /// The one that signs, in PEM. None while the organization has no key.
    pub certificate: Option<&'a str>,
}

impl Saml {
    /// Why the app cannot be connected to Hallkeep as it is.
    pub fn cannot(&self) -> Option<&str> {
        let ready = self.hallkeep == "ready";
        (!ready).then(|| self.why.as_deref().unwrap_or_default())
    }

    /// Where in the app its settings for signing in are.
    pub fn place(&self) -> &str {
        &self.place.text
    }

    /// What to put where in the app, with the organization's own values and with what `blank` says was
    /// given.
    fn told<'a>(&'a self, own: &OwnSaml<'_>, blank: impl Fn(&str) -> Option<String>) -> Told<'a> {
        let value = |name: &str| {
            let of_hallkeep = match name {
                "saml_issuer" => own.id,
                "saml_sso_address" => own.sign_in_address,
                "saml_metadata_address" => own.metadata_address,
                "saml_certificate" => own.certificate?,
                "saml_certificate_base64" => return own.certificate.map(bare),
                other => return blank(other),
            };
            Some(of_hallkeep.to_owned())
        };
        let settings = self.settings.iter().map(|one| Enter {
            field: &one.field,
            value: put(&one.value, value),
            secret: false,
            optional: one.optional,
            note: one.note.as_deref(),
        });
        let address = self.place.address.as_deref();
        Told {
            place: self.place.text.clone(),
            place_address: address.and_then(|address| put(address, value)),
            settings: settings.collect(),
        }
    }

    /// Every text of it that can hold a blank.
    fn texts(&self) -> impl Iterator<Item = &String> {
        let add = self.add.iter().flat_map(|add| {
            let naming = add.naming.iter();
            let naming = naming.flat_map(|one| one.within.iter().chain(&one.meant_for));
            let own = std::iter::once(&add.id).chain(&add.addresses);
            own.chain(&add.launch_address).chain(naming)
        });
        let settings = self.settings.iter().map(|one| &one.value);
        add.chain(&self.metadata_address)
            .chain(&self.place.address)
            .chain(settings)
    }
}

impl Template {
    /// What to put where in the app before anything is given for it: most apps want Hallkeep's values
    /// first and show their own after. What waits for a blank stands with the blank's name in braces.
    pub fn told_before(&self, own: &OwnSaml<'_>) -> Option<Told<'_>> {
        let saml = self.saml().filter(|_| self.is_by_saml())?;
        Some(saml.told(own, |blank| Some(format!("{{{blank}}}"))))
    }

    /// The blanks that connecting it by SAML takes.
    pub fn saml_asks(&self) -> Vec<&Blank> {
        let Some(saml) = self.saml() else {
            return Vec::new();
        };
        let used: BTreeSet<&str> = saml.texts().flat_map(|text| names(text)).collect();
        let blanks = self.blanks.iter();
        blanks.filter(|one| used.contains(&*one.name)).collect()
    }

    /// What is done in the app once it is added to Hallkeep, where it is connected by SAML.
    pub fn once_added(&self) -> Option<&str> {
        let saml = self.saml().filter(|_| self.is_by_saml())?;
        saml.once_added.as_deref()
    }

    /// What is said to whoever adds the app, where it has no page of its own that begins signing in. "My
    /// apps" then sends it an answer that it did not ask for, and none of what was read says that it takes
    /// one.
    pub fn opened_unchecked(&self) -> Option<&'static str> {
        let saml = self.saml().filter(|one| one.cannot().is_none())?;
        let begins = saml.add.as_ref()?.launch_address.is_some();
        (!begins).then_some(
            "\"My apps\" opens it by sending an answer that it did not ask for. Whether it takes one was not checked. Signing in that begins at the app does not depend on it.",
        )
    }

    /// The app with SAML that this template makes of what was filled in, by the names of its blanks.
    /// `fits` is the check of any app with SAML, which is asked here so that no caller leaves it out: what
    /// it refuses is told at the blank that it comes from.
    pub fn saml_app(
        &self,
        given: &BTreeMap<String, String>,
        fits: impl Fn(&SamlConnection) -> Result<(), SamlUnfit>,
    ) -> Result<FilledSaml<'_>, NotMade> {
        let not_by_saml = || NotMade::Cannot(format!("{} is not connected by SAML.", self.title));
        let saml = self.saml().ok_or_else(not_by_saml)?;
        if let Some(why) = saml.cannot() {
            return Err(NotMade::Cannot(why.to_owned()));
        }
        let add = saml.add.as_ref().ok_or_else(not_by_saml)?;
        let naming = add.naming.as_ref().ok_or_else(not_by_saml)?;
        let blanks = self.filled(&self.saml_asks(), given, false)?;
        let fill = |text: &str| put(text, |name| blanks.get(name).cloned()).unwrap_or_default();
        let led = std::iter::once(&add.id)
            .chain(&add.addresses)
            .chain(&add.launch_address)
            .chain(&saml.metadata_address);
        leads_astray(self, led, &blanks)?;
        let mut addresses = Vec::new();
        for text in &add.addresses {
            let several = self
                .blanks
                .iter()
                .any(|one| one.several && *text == format!("{{{}}}", one.name));
            let made = fill(text);
            let made = match several {
                true => made.split_whitespace().map(str::to_owned).collect(),
                false => vec![made],
            };
            addresses.extend(made.into_iter().map(|address| SamlAddress {
                address,
                number: None,
            }));
        }
        let attributes = add.attributes.iter().map(|one| SamlAttribute {
            name: one.name.clone(),
            from: one.from,
        });
        let needs_full_name = add.attributes.iter().any(|one| {
            one.required && matches!(one.from, SamlSource::GivenName | SamlSource::FamilyName)
        });
        let connection = SamlConnection {
            id: fill(&add.id),
            addresses,
            certificates: Vec::new(),
            checks_requests: false,
            naming: SamlNaming {
                format: naming.format,
                from: naming.from,
                within: naming.within.as_deref().map(fill),
                meant_for: naming.meant_for.as_deref().map(fill),
            },
            attributes: attributes.collect(),
            signed: SamlSigned::Both,
            answers_anyway: false,
        };
        if let Err(why) = fits(&connection) {
            return Err(self.unfit(add, why));
        }
        Ok(FilledSaml {
            template: self,
            saml,
            launch_address: add.launch_address.as_deref().map(fill),
            blanks,
            connection,
            needs_full_name,
        })
    }
}

impl Template {
    /// A connection that is not taken, told at the blank that the setting is made of.
    fn unfit(&self, add: &Add, why: SamlUnfit) -> NotMade {
        let naming = add.naming.iter();
        let naming = naming.flat_map(|one| one.within.iter().chain(&one.meant_for));
        let texts: Vec<&String> = match why.field {
            "id" => vec![&add.id],
            "addresses" => add.addresses.iter().collect(),
            "naming" => naming.collect(),
            _ => Vec::new(),
        };
        let mut used = texts.into_iter().flat_map(|text| names(text));
        let blank = used.find_map(|name| self.blanks.iter().find(|one| one.name == name));
        match blank {
            Some(blank) => NotMade::Blanks(vec![blank.wrong(why.detail)]),
            None => NotMade::Cannot(why.detail),
        }
    }
}

/// A certificate without the lines that begin and end it, for an app that wants it so.
fn bare(pem: &str) -> String {
    let lines = pem.lines().filter(|line| !line.starts_with("-----"));
    lines.map(str::trim).collect()
}

impl<'a> FilledSaml<'a> {
    /// What to put where in the app, with what was given and with the organization's own values.
    pub fn told(&self, own: &OwnSaml<'_>) -> Told<'a> {
        let given = |name: &str| self.blanks.get(name).cloned();
        self.saml.told(own, given)
    }
}
