//! What an organization, and each of its apps, shows of itself on the pages of the way in (ticket 43).

use std::future::Future;

use crate::{Acting, AppId, Change, Mention, Ref, Storage};

/// The parts of a look. None is a part that is not set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The one colour, written `#rrggbb`.
    pub colour: Option<String>,
    pub help_address: Option<String>,
    /// Where the terms stand. What somebody agreed to is kept by whoever asked them.
    pub terms_address: Option<String>,
    pub privacy_address: Option<String>,
}

impl Look {
    /// The name of the stylesheet that says the colour: its six digits.
    #[must_use]
    pub fn sheet(&self) -> Option<&str> {
        self.colour.as_deref()?.strip_prefix('#')
    }

    #[must_use]
    pub fn has_links(&self) -> bool {
        let links = [
            &self.help_address,
            &self.terms_address,
            &self.privacy_address,
        ];
        links.iter().any(|one| one.is_some())
    }

    /// Each part of this one, and of `under` where this one has none: an app's own over its
    /// organization's.
    #[must_use]
    pub fn over(self, under: Self) -> Self {
        Self {
            colour: self.colour.or(under.colour),
            help_address: self.help_address.or(under.help_address),
            terms_address: self.terms_address.or(under.terms_address),
            privacy_address: self.privacy_address.or(under.privacy_address),
        }
    }

    /// What it becomes, and each part that becomes another, with what it was. A part that is not set is
    /// written as nothing.
    pub fn changed(&self, change: &LookChange) -> (Self, Vec<Change>) {
        let mut changes = Vec::new();
        let mut part = |field: &str, was: &Option<String>, sent: &Option<Option<String>>| {
            let becomes = sent.clone().unwrap_or_else(|| was.clone());
            if *was != becomes {
                changes.push(Change {
                    field: field.to_owned(),
                    from: was.clone().unwrap_or_default(),
                    to: becomes.clone().unwrap_or_default(),
                });
            }
            becomes
        };
        let becomes = Self {
            colour: part("colour", &self.colour, &change.colour),
            help_address: part("help_address", &self.help_address, &change.help_address),
            terms_address: part("terms_address", &self.terms_address, &change.terms_address),
            privacy_address: part(
                "privacy_address",
                &self.privacy_address,
                &change.privacy_address,
            ),
        };
        (becomes, changes)
    }
}

/// What to make of each part: nothing where it is None, and no more set where it is `Some(None)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LookChange {
    pub colour: Option<Option<String>>,
    pub help_address: Option<Option<String>>,
    pub terms_address: Option<Option<String>>,
    pub privacy_address: Option<Option<String>>,
}

/// The look of an organization or of an app, as those who set it see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookNow {
    /// None for the organization's own.
    pub app: Option<Mention<AppId>>,
    /// What is set here.
    pub set: Look,
    /// What the pages show: for an app, its own part by part over its organization's.
    pub shown: Look,
    /// The app's, or the organization's.
    pub version: i64,
}

/// What a page of the way in shows of an app: whose it is, and how it looks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OfApp {
    /// The title of the organization that the app belongs to.
    pub owner: String,
    pub look: Look,
}

/// Setting looks. What a page of the way in shows is asked through [`Waiting`](crate::Waiting).
pub trait Looks: Storage {
    /// The organization's own where `app` is None.
    fn look(
        &self,
        by: &Acting,
        app: Option<&Ref<AppId>>,
    ) -> impl Future<Output = Result<LookNow, Self::Error>> + Send;

    fn change_look(
        &self,
        by: &Acting,
        app: Option<&Ref<AppId>>,
        version: Option<i64>,
        change: &LookChange,
    ) -> impl Future<Output = Result<LookNow, Self::Error>> + Send;
}
