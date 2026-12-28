//! What each side says of itself in a file, so that nobody has to type it.

use crate::{Address, Certificate, Refusal, WantedFormat, app, library, text};

/// Bytes that are read of an app's metadata. Real ones have a few thousand.
pub const LONGEST_METADATA: usize = 256 * 1024;

/// What an organization's own login says of itself to apps.
#[derive(Clone, Copy, Debug)]
pub struct OurMetadata<'a> {
    pub id: &'a str,
    /// Where apps send people to, by redirect and by POST.
    pub sign_in: &'a str,
    /// The one that signs now.
    pub certificate: &'a Certificate,
    /// The one that is to sign after it. An app that reads both goes on working through the change.
    pub next: Option<&'a Certificate>,
}

impl OurMetadata<'_> {
    pub fn write(&self) -> Result<String, Refusal> {
        if !text::is_entity_id(self.id) {
            return Err(Refusal::UnfitIssuer);
        }
        if !library::is_address(self.sign_in) {
            return Err(Refusal::UnfitAddress);
        }
        let mut certificates = vec![self.certificate.inner()];
        certificates.extend(self.next.map(Certificate::inner));
        certificates.dedup();
        library::write_metadata(self.id, self.sign_in, &certificates)
    }
}

/// The five things that are read of an app's metadata. Whoever pastes it sees them before they are
/// saved. Nothing shows that the file is the app's, and what else it says is passed over, also until
/// when it counts: what is saved is a copy.
#[derive(Clone, Debug)]
pub struct AppMetadata {
    pub id: String,
    /// Those that take an answer by POST. The app's own default is the first.
    pub addresses: Vec<Address>,
    /// Those that the app signs with. There can be none.
    pub certificates: Vec<Certificate>,
    /// Whether the app says that it signs its requests.
    pub signs: bool,
    /// The kinds of name that it says it takes, in its order. Some apps ask for the first in each request, and
    /// some that say none ask for one all the same.
    pub names: Vec<WantedFormat>,
}

impl AppMetadata {
    pub fn read(sent: &str) -> Result<Self, Refusal> {
        if sent.len() > LONGEST_METADATA {
            return Err(Refusal::TooLong);
        }
        let read = library::read_metadata(sent, LONGEST_METADATA)?;
        if !text::is_entity_id(&read.id) {
            return Err(Refusal::UnfitAppId);
        }
        app::fit(&read.addresses)?;
        app::few(&read.certificates)?;
        Ok(read)
    }
}
