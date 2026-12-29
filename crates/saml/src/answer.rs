//! What an app is told of somebody who signed in, or why it is told nothing.

use std::collections::HashSet;
use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::library::{self, Told};
use crate::request::{Comparison, WantedWay, is_id};
use crate::{Refusal, Registered, Signer, text};

/// How long an app may take to read an answer.
pub const COUNTS_FOR: Duration = Duration::minutes(5);

/// An answer counts from a little before it is made, for an app whose clock is behind.
pub const CLOCKS_APART: Duration = Duration::minutes(1);

/// Two ids, each of 160 random bits that nothing else is made from. An app remembers them to notice
/// that an answer is shown to it twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ids {
    pub answer: [u8; 20],
    pub assertion: [u8; 20],
}

/// What kind of name somebody is called by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameFormat {
    /// The app knows what to expect.
    Unspecified,
    Email,
    /// It never changes and is never given to anybody else.
    Persistent,
}

/// What a person is called, which decides who they are at the app. It is told as it is or not at all:
/// what was changed on the way could be the name of somebody else.
#[derive(Clone, Copy, Debug)]
pub struct Called<'a> {
    pub name: &'a str,
    pub format: NameFormat,
    /// Within what the name is unique (`NameQualifier`). Slack wants its workspace here.
    pub within: Option<&'a str>,
    /// For whom it is (`SPNameQualifier`). Slack wants `https://slack.com`.
    pub meant_for: Option<&'a str>,
}

/// Something else that an app is told. What is in the values and breaks a signature is taken out, so
/// each is text to read, or an address or a short name, which never have any of it. An empty one is
/// left out.
#[derive(Clone, Debug)]
pub struct Attribute<'a> {
    pub name: &'a str,
    pub values: Vec<&'a str>,
}

impl Attribute<'_> {
    /// The values as the answer has them. With none, the attribute is left out.
    pub fn told(&self) -> Vec<String> {
        let values = self.values.iter().map(|value| text::cleaned(value));
        values.filter(|value| !value.is_empty()).collect()
    }
}

/// What a class of ways to sign in is called that says nothing.
pub const UNSPECIFIED: &str = "urn:oasis:names:tc:SAML:2.0:ac:classes:unspecified";

/// How somebody signed in, beside how the app asked them to. There is no answer without it, so nobody
/// answers an app that asked for a second factor as if it had not.
#[derive(Clone, Copy, Debug)]
pub struct Way<'a> {
    /// [`Wants::way`](crate::Wants::way). None for a sign-in that began here, or where the answer is not to say
    /// that it is what was asked for.
    pub asked: Option<&'a WantedWay>,
    /// The classes that what the person proved belongs to, each as an address.
    pub proven: &'a [&'a str],
}

impl<'a> Way<'a> {
    /// The class that the answer names. An app that asks for one takes no other name for it, so it is the
    /// very one, and never one that is stronger. None if the person did not sign in like that.
    ///
    /// Which way is stronger than one that the app names is not said by the standard, so no way counts as
    /// better, and for the others the app has to have named one that was proven.
    pub fn class(&self) -> Option<&'a str> {
        let Some(asked) = self.asked else {
            return Some(UNSPECIFIED);
        };
        if asked.comparison == Comparison::Better {
            return None;
        }
        let mut classes = asked.classes.iter().map(String::as_str);
        classes.find(|class| *class == UNSPECIFIED || self.proven.contains(class))
    }
}

/// Which parts are signed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Signed {
    /// The answer and what it says of the person, which suits every app that was tried.
    #[default]
    Both,
    Answer,
    Assertion,
}

/// An answer that says who somebody is.
#[derive(Clone, Debug)]
pub struct Answer<'a> {
    pub to: Registered<'a>,
    /// The id of the request. None for a sign-in that began here.
    pub answers: Option<&'a str>,
    pub ids: Ids,
    pub now: OffsetDateTime,
    pub signed_in_at: OffsetDateTime,
    pub way: Way<'a>,
    /// When the app should ask again, for the apps that heed it.
    pub until: Option<OffsetDateTime>,
    pub person: Called<'a>,
    pub attributes: Vec<Attribute<'a>>,
    pub signed: Signed,
}

/// Why an app is told nothing. These are the standard's words, and an app may show them to nobody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyNot {
    /// Nobody is signed in, and the app wanted no page shown.
    NotSignedIn,
    /// The person may not open the app.
    Denied,
    /// The person did not sign in the way that the app asked for, such as with a second factor.
    AnotherWay,
    /// The app asked for another kind of name than the one it is set up to get.
    AnotherName,
    /// Something failed here.
    Failed,
}

/// An answer that says only that there is none. It is signed too.
#[derive(Clone, Copy, Debug)]
pub struct NoAnswer<'a> {
    pub to: Registered<'a>,
    pub answers: Option<&'a str>,
    /// One id, as in [`Ids`].
    pub id: [u8; 20],
    pub now: OffsetDateTime,
    pub why: WhyNot,
}

/// What the browser posts, and where. `Debug` does not show the document.
#[derive(Clone, PartialEq, Eq)]
pub struct Posted {
    address: String,
    document: String,
}

impl Posted {
    /// The address that the app registered.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The field `SAMLResponse`.
    pub fn field(&self) -> String {
        STANDARD.encode(&self.document)
    }

    /// The signed document itself. Whoever posts it within [`COUNTS_FOR`] is signed in, so it goes
    /// into no log.
    pub fn document(&self) -> &str {
        &self.document
    }
}

impl fmt::Debug for Posted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Posted({})", self.address)
    }
}

impl Answer<'_> {
    pub fn sign(&self, signer: &Signer) -> Result<Posted, Refusal> {
        fits(self.answers)?;
        if self.ids.answer == self.ids.assertion {
            return Err(Refusal::SameIds);
        }
        let class = self.way.class().ok_or(Refusal::AnotherWay)?;
        let person = &self.person;
        if !text::is_name(person.name) {
            return Err(Refusal::UnfitName);
        }
        let mut qualifiers = person.within.iter().chain(&person.meant_for);
        if !qualifiers.all(|one| text::is_entity_id(one)) {
            return Err(Refusal::UnfitName);
        }
        if self.until.is_some_and(|until| until <= self.now) {
            return Err(Refusal::AlreadyOver);
        }
        let mut names = HashSet::new();
        let mut attributes = Vec::new();
        for attribute in &self.attributes {
            let name = attribute.name;
            if !text::is_name(name) {
                return Err(Refusal::UnfitAttribute);
            }
            // An app would take the first or the last, and nobody knows which.
            if !names.insert(name) {
                return Err(Refusal::AttributeTwice);
            }
            let values = attribute.told();
            if !values.is_empty() {
                attributes.push((name.to_owned(), values));
            }
        }
        let id = written(&self.ids.answer);
        let told = Told {
            assertion_id: written(&self.ids.assertion),
            not_before: self.now - CLOCKS_APART,
            ends: self.now + COUNTS_FOR,
            // Two clocks may have written the two.
            signed_in_at: self.signed_in_at.min(self.now),
            class,
            until: self.until,
            person: *person,
            attributes,
            signed: self.signed,
        };
        let document = library::Outer {
            id,
            issuer: signer.id(),
            to: self.to,
            answers: self.answers,
            now: self.now,
        }
        .answer(told, signer.key())?;
        Ok(posted(self.to, document))
    }
}

impl NoAnswer<'_> {
    pub fn sign(&self, signer: &Signer) -> Result<Posted, Refusal> {
        fits(self.answers)?;
        let document = library::Outer {
            id: written(&self.id),
            issuer: signer.id(),
            to: self.to,
            answers: self.answers,
            now: self.now,
        }
        .no_answer(self.why, signer.key())?;
        Ok(posted(self.to, document))
    }
}

fn fits(answers: Option<&str>) -> Result<(), Refusal> {
    if !answers.is_none_or(is_id) {
        return Err(Refusal::UnfitId);
    }
    Ok(())
}

fn posted(to: Registered<'_>, document: String) -> Posted {
    Posted {
        address: to.address().to_owned(),
        document,
    }
}

/// An id may not begin with a digit.
fn written(id: &[u8; 20]) -> String {
    let mut written = String::from("_");
    for byte in id {
        written.push_str(&format!("{byte:02x}"));
    }
    written
}
