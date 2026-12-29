//! What each side has to know of the other, in a file, so that nobody has to type it.

use crate::app::MOST_CERTIFICATES;
use crate::outside::Fault;
use crate::outside::login::is_own;
use crate::{Certificate, LONGEST_METADATA, library, text};

/// What the other server has to know of us for one login. It can be written before anything is known of that server,
/// since many show their own only afterwards.
#[derive(Clone, Copy, Debug)]
pub struct Ours<'a> {
    /// The same as [`SetUp::us`](super::SetUp::us).
    pub id: &'a str,
    /// Where the answers come to.
    pub back_to: &'a str,
}

impl Ours<'_> {
    /// It has no key and no end. We sign no request, and read nothing that is encrypted.
    pub fn write(&self) -> Result<String, Fault> {
        if !is_own(self.id, self.back_to) {
            return Err(Fault::UnfitOwn);
        }
        library::write_our_metadata(self.id, self.back_to)
    }
}

/// The three things that are read of the other server's metadata. **Nothing shows that the file is that server's:**
/// whoever pastes it sees them before they are saved, the address above all. What else it says is passed over, also
/// until when it counts, since what is saved is a copy.
#[derive(Clone, Debug)]
pub struct Theirs {
    pub id: String,
    /// Where people sign in there, by redirect.
    pub sign_in: String,
    /// Those that it signs with, one at least.
    pub certificates: Vec<Certificate>,
}

impl Theirs {
    pub fn read(sent: &str) -> Result<Self, NotRead> {
        if sent.len() > LONGEST_METADATA {
            return Err(NotRead::TooLong);
        }
        let read = library::read_their_metadata(sent, LONGEST_METADATA)?;
        if !text::is_their_id(&read.id) {
            return Err(NotRead::UnfitIssuer);
        }
        if !library::takes_requests(&read.sign_in) {
            return Err(NotRead::UnfitSignIn);
        }
        if read.certificates.is_empty() {
            return Err(NotRead::NoCertificate);
        }
        if read.certificates.len() > MOST_CERTIFICATES {
            return Err(NotRead::TooManyCertificates);
        }
        Ok(read)
    }
}

/// Why the other server's metadata was not taken, for whoever pasted it. None of them repeats what was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotRead {
    #[error("This is longer than Hallkeep reads. Give it the file of this one server alone.")]
    TooLong,
    #[error(
        "This is not SAML metadata, or a part of it is missing. It is a file in XML that begins with EntityDescriptor."
    )]
    Unreadable,
    #[error(
        "This has a DOCTYPE, which nothing in SAML needs and which can make a reader do harm. Take the file from the server itself."
    )]
    Doctype,
    #[error(
        "This is not the metadata of a login server that speaks SAML 2.0. It may be an app's, or Hallkeep's own."
    )]
    NotAServer,
    #[error(
        "This describes several login servers. Give the file of yours alone, or type its id, its address and its certificate."
    )]
    SeveralServers,
    #[error(
        "What it calls itself is empty, too long, or has letters that an id cannot have. With {{ and }} in it, this describes the server for everybody: take the file of your own company."
    )]
    UnfitIssuer,
    #[error("It does not say where people sign in.")]
    NoSignIn,
    #[error(
        "It takes sign-ins only by POST, which Hallkeep does not send. Look for an address with HTTP-Redirect."
    )]
    OnlyByPost,
    #[error(
        "Its address where people sign in is no whole address that starts with https://, is too long, or has something in it that Hallkeep adds itself, such as SAMLRequest."
    )]
    UnfitSignIn,
    #[error("It names no certificate that it signs with, so nobody could tell its answers.")]
    NoCertificate,
    #[error(
        "One of its certificates does not read, or its key is too short or of a kind that is not used."
    )]
    UnfitCertificate,
    #[error(
        "It names more than {MOST_CERTIFICATES} certificates. Type its id and its address, and add only those that it signs with now."
    )]
    TooManyCertificates,
}
