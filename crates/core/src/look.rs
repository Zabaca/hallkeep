//! What an organization, and each of its apps, shows of itself on the pages of the way in (ticket 43).

use std::future::Future;

use crate::{Acting, AppId, Change, Mention, OrganizationId, Ref, Storage};

/// The parts of a look. None is a part that is not set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The one colour, written `#rrggbb`.
    pub colour: Option<String>,
    /// One line of its own words, said under the name of whose it is.
    pub line: Option<String>,
    pub help_address: Option<String>,
    /// Where the terms stand. What somebody agreed to is kept by whoever asked them.
    pub terms_address: Option<String>,
    pub privacy_address: Option<String>,
    pub picture: Option<PictureOf>,
    /// For a dark screen. Without one the other is shown there too.
    pub picture_dark: Option<PictureOf>,
}

/// A picture that is kept, and that a look names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureOf {
    /// Whose it is.
    pub organization: OrganizationId,
    /// The hash of its bytes, in hex, which is its name.
    pub hash: String,
    pub width: u32,
    pub height: u32,
}

impl PictureOf {
    /// Where this server gives it out, to anybody who knows both.
    #[must_use]
    pub fn address(&self) -> String {
        format!("/look/picture/{}/{}.png", self.organization, self.hash)
    }
}

/// A picture that was made harmless and is to be kept: a PNG, and how large it is.
#[derive(Clone, PartialEq, Eq)]
pub struct NewPicture {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl std::fmt::Debug for NewPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NewPicture({} by {})", self.width, self.height)
    }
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
    /// organization's. The two pictures are one part: an app with a picture of its own never shows its
    /// organization's on a dark screen.
    #[must_use]
    pub fn over(self, under: Self) -> Self {
        let own_pictures = self.picture.is_some() || self.picture_dark.is_some();
        let (picture, picture_dark) = match own_pictures {
            true => (self.picture, self.picture_dark),
            false => (under.picture, under.picture_dark),
        };
        Self {
            picture,
            picture_dark,
            colour: self.colour.or(under.colour),
            line: self.line.or(under.line),
            help_address: self.help_address.or(under.help_address),
            terms_address: self.terms_address.or(under.terms_address),
            privacy_address: self.privacy_address.or(under.privacy_address),
        }
    }

    /// What it becomes, and each part that becomes another, with what it was. A part that is not set is
    /// written as nothing, and a picture as its hash. `kept` says how a new picture is kept.
    pub fn changed(
        &self,
        change: &LookChange,
        kept: impl Fn(&NewPicture) -> PictureOf,
    ) -> (Self, Vec<Change>) {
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
        let hash = |one: &Option<PictureOf>| one.as_ref().map(|one| one.hash.clone());
        let mut picture =
            |field: &str, was: &Option<PictureOf>, sent: &Option<Option<NewPicture>>| {
                let sent = sent.as_ref().map(|one| one.as_ref().map(&kept));
                part(field, &hash(was), &sent.as_ref().map(hash));
                sent.unwrap_or_else(|| was.clone())
            };
        let picture_light = picture("picture", &self.picture, &change.picture);
        let picture_dark = picture("picture_dark", &self.picture_dark, &change.picture_dark);
        let becomes = Self {
            picture: picture_light,
            picture_dark,
            colour: part("colour", &self.colour, &change.colour),
            line: part("line", &self.line, &change.line),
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
    pub line: Option<Option<String>>,
    pub help_address: Option<Option<String>>,
    pub terms_address: Option<Option<String>>,
    pub privacy_address: Option<Option<String>>,
    pub picture: Option<Option<NewPicture>>,
    pub picture_dark: Option<Option<NewPicture>>,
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

/// What the first page of a sign-in is drawn from, for whoever changes how it looks.
#[derive(Clone, Debug)]
pub struct Preview {
    /// This server's address as it was stored.
    pub issuer: String,
    /// What the pages call the place.
    pub place: String,
    /// The title of the app, when the page is one app's.
    pub app: Option<String>,
    /// The title of the organization whose look it is.
    pub owner: String,
    pub look: Look,
}

/// The sign-in pages are another part's. The API is handed this to draw one.
pub trait DrawsPreview: Send + Sync {
    /// A whole HTML page, with nobody's form and no script. What went wrong is for the log.
    fn sign_in(&self, of: &Preview) -> Result<String, String>;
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
