//! The key ring, and what is encrypted with it.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use aws_lc_rs::aead::{AES_256_GCM, Aad, Nonce, RandomizedNonceKey};
use aws_lc_rs::{digest, hmac, rand};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{AppId, OrganizationId, PersonId};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::LibraryFailed;

const LINE_PREFIX: &str = "hk_ring_";

/// The first byte of every sealed value, so that another format can come later.
const FORMAT: u8 = 1;

/// The keys that open what the database holds encrypted. The last one encrypts, any opens.
///
/// As text it is one key on each line. Where several copies run, a newer key first goes in above the
/// last line of all of them, and moves to the end once every copy has restarted with it. Otherwise a
/// copy meets values it cannot open.
#[derive(Debug)]
pub struct KeyRing {
    older: Vec<RingKey>,
    newest: RingKey,
}

#[derive(Debug)]
struct RingKey {
    id: RingKeyId,
    key: RandomizedNonceKey,
    /// Made from the key, for [`KeyRing::mark`] alone.
    marks: hmac::Key,
}

/// Made from the key itself, so a key with a typing mistake in it is noticed when it is read.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RingKeyId([u8; 8]);

/// What a sealed value is. Every kind of column that holds one has its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The private half of a signing key. Its owner is the issuer.
    SigningKey,
    /// The secret of a second step. Its owner is the person.
    SecondStep,
    /// What a job needs that is a secret, such as a letter with a link in it. Its owner is the
    /// organization or the person whose work it is, and for nobody's work the job itself.
    Job,
    /// A code that was sent by email. Its owner is the code's own row, since it can be for an
    /// address that nobody has.
    EmailCode,
    /// The password of a mail server. Its owner is the organization, and so is its row.
    MailPassword,
    /// What an agent asked for, as it waits for a person's word. Its owner is the organization.
    Approval,
    /// What an organization signs with for SAML. Its owner is the organization.
    SamlKey,
    /// What an app lets Hallkeep in with, to look after the accounts there. Its owner is the organization, and
    /// its row the app.
    AppToken,
    /// What an organization shows another login server to be known there. Its owner is the organization, and its
    /// row the outside login.
    OutsideSecret,
    /// What is kept of somebody who was sent to another login server until they are back. Its owner is the
    /// outside login.
    OutsideBegun,
    /// Nothing sealed: the mark of an address that letters of an app went to, by which they are counted. Its owner
    /// is the organization of the app, and its row the app.
    LettersToAnAddress,
}

/// Where a sealed value belongs. It opens nowhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub purpose: Purpose,
    /// Whose row it is: the organization, or for what no organization owns, the person or issuer.
    pub owner: Uuid,
    pub row: Uuid,
}

impl Place {
    pub fn letters_to(organization: OrganizationId, app: AppId) -> Self {
        Self {
            purpose: Purpose::LettersToAnAddress,
            owner: organization.as_uuid(),
            row: app.as_uuid(),
        }
    }

    pub fn second_step(person: PersonId, step: Uuid) -> Self {
        Self {
            purpose: Purpose::SecondStep,
            owner: person.as_uuid(),
            row: step,
        }
    }
}

/// An encrypted value as the database keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sealed(Vec<u8>);

/// An opened value. It is wiped when dropped and does not show itself in `Debug`.
pub struct Secret(Zeroizing<Vec<u8>>);

/// What [`KeyRing::verify`] found. The ring opens this database either way.
#[derive(Debug)]
#[must_use = "a check value that is not stored leaves a later wrong key ring unnoticed"]
pub enum RingCheck {
    /// The database has a check value for every ring key it was used with.
    Known,
    /// Store this one too, before anything is encrypted.
    Store(Sealed),
}

/// Something to tell the operator about a key ring that is used all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[must_use = "the operator has to be told"]
pub enum RingWarning {
    #[error(
        "Everyone on this machine can read the key ring file. Take that away with `chmod o-r` on the file {file} names; in Kubernetes, set `defaultMode: 0440` on the secret's volume.",
        file = KeyRing::FILE_VARIABLE
    )]
    ReadableByEveryone,
}

impl RingWarning {
    pub fn code(self) -> &'static str {
        match self {
            Self::ReadableByEveryone => "key_ring_readable_by_everyone",
        }
    }
}

/// Why the program cannot start with the key ring it was given. None shows what a variable holds,
/// not even a path, because it can be the key ring itself, put in the wrong variable.
#[derive(Debug, thiserror::Error)]
pub enum RingError {
    #[error(
        "No key ring was given. If this database was used before, give the key ring it was used with. For a new installation, make one with `hallkeep key-ring new <file>`. Then set {file} to the file's path, or {variable} to its content.",
        file = KeyRing::FILE_VARIABLE,
        variable = KeyRing::VARIABLE
    )]
    NotGiven,
    #[error(
        "Both {file} and {variable} are set, and they may hold different key rings. Remove one of them.",
        file = KeyRing::FILE_VARIABLE,
        variable = KeyRing::VARIABLE
    )]
    GivenTwice,
    #[error(
        "{file} holds a key ring where the path of a file belongs. Set {variable} to the key ring instead, or {file} to the path of a file that holds it.",
        file = KeyRing::FILE_VARIABLE,
        variable = KeyRing::VARIABLE
    )]
    ContentAsFile,
    #[error(
        "The file {file} names could not be read: {source}. Check that the path is right and that Hallkeep may read the file.",
        file = KeyRing::FILE_VARIABLE
    )]
    Unreadable { source: std::io::Error },
    #[error(
        "Line {line} of the key ring is not a complete ring key. A ring key begins with {LINE_PREFIX} and is one line. Restore the line from your copy of the key ring."
    )]
    BadLine { line: usize },
    #[error(
        "The key ring is empty. Restore it from your copy, or for a new installation make one with `hallkeep key-ring new <file>`."
    )]
    Empty,
    #[error(
        "This key ring does not open this database: ring key {missing} is not in it. Start Hallkeep with the key ring that holds {missing}, or connect it to the database this key ring belongs to. If that key ring is lost for good, `hallkeep key-ring lost` says what that costs, and docs/signing-key.md how to go on."
    )]
    WrongRing { missing: String },
    #[error(
        "What the database remembers about its key ring is damaged. Restore the database from a backup."
    )]
    DamagedCheck,
    #[error(transparent)]
    Library(#[from] LibraryFailed),
}

impl RingError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotGiven => "key_ring_not_given",
            Self::GivenTwice => "key_ring_given_twice",
            Self::ContentAsFile => "key_ring_content_as_file",
            Self::Unreadable { .. } => "key_ring_unreadable",
            Self::BadLine { .. } => "key_ring_bad_line",
            Self::Empty => "key_ring_empty",
            Self::WrongRing { .. } => "key_ring_wrong",
            Self::DamagedCheck => "key_ring_check_damaged",
            Self::Library(error) => error.code(),
        }
    }
}

/// Why a sealed value did not open.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    #[error(
        "An encrypted value needs ring key {missing}, which is not in the key ring. Add its line to the key ring and restart Hallkeep."
    )]
    MissingKey { missing: String },
    #[error(
        "An encrypted value was changed, or moved here from another row. Restore it from a backup, or enter the secret again."
    )]
    Damaged,
}

impl OpenError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingKey { .. } => "ring_key_missing",
            Self::Damaged => "encrypted_value_damaged",
        }
    }
}

impl KeyRing {
    /// The variable that names the key ring's file.
    pub const FILE_VARIABLE: &str = "HALLKEEP_KEY_RING_FILE";
    /// The variable that holds the key ring itself.
    pub const VARIABLE: &str = "HALLKEEP_KEY_RING";

    /// A new ring key, as a line of a key ring. One line is a whole key ring.
    pub fn new_line() -> Result<Zeroizing<String>, LibraryFailed> {
        let mut key = Zeroizing::new([0; 32]);
        rand::fill(key.as_mut_slice())?;
        let secret = Zeroizing::new(URL_SAFE_NO_PAD.encode(key.as_slice()));
        let id = RingKeyId::of(key.as_slice());
        Ok(Zeroizing::new(format!(
            "{LINE_PREFIX}{id}_{}\n",
            secret.as_str()
        )))
    }

    /// The key ring from whichever of the two variables is set: the file's path, or the content.
    pub fn load(
        file: Option<&Path>,
        content: Option<&str>,
    ) -> Result<(Self, Option<RingWarning>), RingError> {
        match (file, content) {
            (None, None) => Err(RingError::NotGiven),
            (Some(_), Some(_)) => Err(RingError::GivenTwice),
            (None, Some(content)) => Ok((Self::parse(content)?, None)),
            (Some(path), None) => {
                let (content, warning) = read(path).map_err(|source| {
                    if Self::is_in(path) {
                        RingError::ContentAsFile
                    } else {
                        RingError::Unreadable { source }
                    }
                })?;
                Ok((Self::parse(&content)?, warning))
            }
        }
    }

    /// Whether what was given as a path has a ring key in it, so that it must not be shown.
    pub fn is_in(path: &Path) -> bool {
        path.to_string_lossy().contains(LINE_PREFIX)
    }

    pub fn parse(content: &str) -> Result<Self, RingError> {
        let mut keys = Vec::new();
        for (line, number) in content.lines().zip(1..) {
            let line = line.trim();
            if !line.is_empty() {
                keys.push(RingKey::parse(line).ok_or(RingError::BadLine { line: number })?);
            }
        }
        let newest = keys.pop().ok_or(RingError::Empty)?;
        Ok(Self {
            older: keys,
            newest,
        })
    }

    pub fn seal(&self, place: &Place, value: &[u8]) -> Result<Sealed, LibraryFailed> {
        self.seal_as(&place.context(), value)
    }

    pub fn open(&self, place: &Place, sealed: &Sealed) -> Result<Secret, OpenError> {
        self.open_as(&place.context(), sealed)
    }

    /// The same for the same value in the same place, so that it is found again, and nothing that
    /// whoever reads the database could try guesses against. With another ring key last, it is another.
    pub fn mark(&self, place: &Place, value: &[u8]) -> [u8; 32] {
        let mut mark = hmac::Context::with_key(&self.newest.marks);
        // Of the same length for each purpose, or the end of one would be the beginning of a value.
        mark.update(digest::digest(&digest::SHA256, &place.context()).as_ref());
        mark.update(value);
        let mut bytes = [0; 32];
        for (to, from) in bytes.iter_mut().zip(mark.sign().as_ref()) {
            *to = *from;
        }
        bytes
    }

    /// Refuses a key ring that lacks a ring key this database was used with. `checks` are all the
    /// check values the database remembers, none on the first start.
    ///
    /// Read the check values and store the new one under one lock that every starting copy takes.
    /// Without it, two copies first started with different key rings each store a value, and from
    /// then on neither ring opens the database alone.
    pub fn verify(&self, checks: &[Sealed]) -> Result<RingCheck, RingError> {
        for check in checks {
            self.open_as(CHECK, check).map_err(|error| match error {
                OpenError::MissingKey { missing } => RingError::WrongRing { missing },
                OpenError::Damaged => RingError::DamagedCheck,
            })?;
        }
        let known = |check: &Sealed| check.key_id() == Some(self.newest.id);
        if checks.iter().any(known) {
            return Ok(RingCheck::Known);
        }
        Ok(RingCheck::Store(self.seal_as(CHECK, &[])?))
    }

    /// Whether this is the check value of a ring key that is in the key ring.
    pub fn open_check(&self, check: &Sealed) -> Result<(), OpenError> {
        self.open_as(CHECK, check).map(drop)
    }

    /// What the ring keys are called in messages, the last one last. It is no secret.
    pub fn names(&self) -> Vec<String> {
        let all = self.older.iter().chain(std::iter::once(&self.newest));
        all.map(|key| key.id.to_string()).collect()
    }

    fn seal_as(&self, context: &[u8], value: &[u8]) -> Result<Sealed, LibraryFailed> {
        let mut body = Zeroizing::new(value.to_vec());
        let (nonce, tag) = self
            .newest
            .key
            .seal_in_place_separate_tag(Aad::from(context), &mut body)?;
        let mut sealed = vec![FORMAT];
        sealed.extend_from_slice(&self.newest.id.0);
        sealed.extend_from_slice(nonce.as_ref());
        sealed.extend_from_slice(&body);
        sealed.extend_from_slice(tag.as_ref());
        Ok(Sealed(sealed))
    }

    fn open_as(&self, context: &[u8], sealed: &Sealed) -> Result<Secret, OpenError> {
        let (id, nonce, body) = sealed.parts().ok_or(OpenError::Damaged)?;
        let key = std::iter::once(&self.newest)
            .chain(&self.older)
            .find(|key| key.id == id)
            .ok_or_else(|| OpenError::MissingKey {
                missing: id.to_string(),
            })?;
        open(&key.key, nonce, context, body).ok_or(OpenError::Damaged)
    }
}

fn read(path: &Path) -> std::io::Result<(Zeroizing<String>, Option<RingWarning>)> {
    let mut file = File::open(path)?;
    let everyone = file.metadata()?.permissions().mode() & 0o004 != 0;
    let mut content = Zeroizing::new(String::new());
    file.read_to_string(&mut content)?;
    Ok((content, everyone.then_some(RingWarning::ReadableByEveryone)))
}

/// `body` is the encrypted value followed by its tag.
fn open(key: &RandomizedNonceKey, nonce: &[u8; 12], context: &[u8], body: &[u8]) -> Option<Secret> {
    let mut value = Zeroizing::new(body.to_vec());
    let length = key
        .open_in_place(Nonce::from(nonce), Aad::from(context), &mut value)
        .ok()?
        .len();
    value.truncate(length);
    Some(Secret(value))
}

/// What the key that marks values is made with.
const MARKS: &[u8] = b"hallkeep key for marks";

/// What a check value is bound to. No place's context begins like it.
const CHECK: &[u8] = b"hallkeep key ring check";

impl Place {
    /// Only the last part varies in length, so two places never have the same context.
    fn context(&self) -> Vec<u8> {
        let mut context = b"hallkeep sealed value".to_vec();
        context.extend_from_slice(self.owner.as_bytes());
        context.extend_from_slice(self.row.as_bytes());
        context.extend_from_slice(self.purpose.name().as_bytes());
        context
    }
}

impl Purpose {
    /// Bound into what is already encrypted, so a name never changes.
    fn name(self) -> &'static str {
        match self {
            Self::SigningKey => "signing key",
            Self::SecondStep => "second step",
            Self::Job => "job",
            Self::EmailCode => "email code",
            Self::MailPassword => "mail password",
            Self::Approval => "approval",
            Self::SamlKey => "saml key",
            Self::AppToken => "app token",
            Self::OutsideSecret => "outside secret",
            Self::OutsideBegun => "outside begun",
            Self::LettersToAnAddress => "letters to an address",
        }
    }
}

impl RingKey {
    fn parse(line: &str) -> Option<Self> {
        let (id, secret) = line.strip_prefix(LINE_PREFIX)?.split_once('_')?;
        let secret = Zeroizing::new(URL_SAFE_NO_PAD.decode(secret).ok()?);
        let expected = RingKeyId::of(&secret);
        if expected.to_string() != id {
            return None;
        }
        let marks = hmac::Key::new(hmac::HMAC_SHA256, &secret);
        let marks = hmac::sign(&marks, MARKS);
        Some(Self {
            id: expected,
            marks: hmac::Key::new(hmac::HMAC_SHA256, marks.as_ref()),
            key: RandomizedNonceKey::new(&AES_256_GCM, &secret).ok()?,
        })
    }
}

impl RingKeyId {
    fn of(key: &[u8]) -> Self {
        let mut context = digest::Context::new(&digest::SHA256);
        context.update(b"hallkeep ring key id");
        context.update(key);
        let mut id = [0; 8];
        for (to, from) in id.iter_mut().zip(context.finish().as_ref()) {
            *to = *from;
        }
        Self(id)
    }
}

impl fmt::Display for RingKeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", u64::from_be_bytes(self.0))
    }
}

impl fmt::Debug for RingKeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Sealed {
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    fn parts(&self) -> Option<(RingKeyId, &[u8; 12], &[u8])> {
        let rest = self.0.strip_prefix(&[FORMAT])?;
        let (id, rest) = rest.split_first_chunk()?;
        let (nonce, body) = rest.split_first_chunk()?;
        Some((RingKeyId(*id), nonce, body))
    }

    fn key_id(&self) -> Option<RingKeyId> {
        self.parts().map(|(id, _, _)| id)
    }
}

impl Secret {
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(hidden)")
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::string_slice, reason = "a test may panic")]

    use proptest::prelude::*;
    use serde::Deserialize;

    use super::*;

    fn line() -> String {
        KeyRing::new_line().unwrap().to_string()
    }

    fn ring(lines: &[&String]) -> KeyRing {
        KeyRing::parse(&lines.iter().map(|line| line.as_str()).collect::<String>()).unwrap()
    }

    fn place() -> Place {
        Place {
            purpose: Purpose::SecondStep,
            owner: Uuid::from_u128(1),
            row: Uuid::from_u128(2),
        }
    }

    fn id(line: &str) -> &str {
        &line[LINE_PREFIX.len()..][..16]
    }

    fn secret(line: &str) -> &str {
        &line.trim_end()[LINE_PREFIX.len() + 17..]
    }

    fn to_store(check: RingCheck) -> Option<Sealed> {
        match check {
            RingCheck::Known => None,
            RingCheck::Store(check) => Some(check),
        }
    }

    /// A file of this test's own, removed when the test ends.
    struct TestFile(std::path::PathBuf);

    impl TestFile {
        fn new(content: &str, mode: u32) -> Self {
            let file = Self(std::env::temp_dir().join(format!("hallkeep-ring-{}", Uuid::now_v7())));
            std::fs::write(&file.0, content).unwrap();
            std::fs::set_permissions(&file.0, std::fs::Permissions::from_mode(mode)).unwrap();
            file
        }
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn a_sealed_value_opens_in_its_place() {
        let ring = ring(&[&line()]);
        for value in [&b""[..], b"the secret of a second step"] {
            let sealed = ring.seal(&place(), value).unwrap();
            let stored = Sealed::from_bytes(sealed.as_bytes().to_vec());
            assert_eq!(ring.open(&place(), &stored).unwrap().expose(), value);
        }
    }

    #[test]
    fn the_same_value_is_never_sealed_the_same_way_twice() {
        let ring = ring(&[&line()]);
        let sealed = || ring.seal(&place(), b"value").unwrap();
        assert_ne!(sealed(), sealed());
    }

    #[test]
    fn a_mark_is_the_same_only_for_the_same_value_in_the_same_place() {
        let (first, second) = (line(), line());
        let this = ring(&[&first]);
        let mark = this.mark(&place(), b"value");
        assert_eq!(mark, ring(&[&second, &first]).mark(&place(), b"value"));
        let row = Uuid::from_u128(3);
        for other in [
            this.mark(&place(), b"valu"),
            this.mark(&Place { row, ..place() }, b"value"),
            ring(&[&second]).mark(&place(), b"value"),
        ] {
            assert_ne!(mark, other);
        }
    }

    #[test]
    fn a_sealed_value_moved_elsewhere_does_not_open() {
        let ring = ring(&[&line()]);
        let sealed = ring.seal(&place(), b"value").unwrap();
        let elsewhere = Uuid::from_u128(3);
        let moved = [
            (
                "another row",
                Place {
                    row: elsewhere,
                    ..place()
                },
            ),
            (
                "another organization",
                Place {
                    owner: elsewhere,
                    ..place()
                },
            ),
            (
                "another purpose",
                Place {
                    purpose: Purpose::SigningKey,
                    ..place()
                },
            ),
            (
                "row and owner swapped",
                Place {
                    owner: place().row,
                    row: place().owner,
                    ..place()
                },
            ),
        ];
        for (what, place) in moved {
            let refused = ring.open(&place, &sealed).unwrap_err();
            assert_eq!(refused, OpenError::Damaged, "{what}");
        }
    }

    #[test]
    fn a_sealed_value_with_any_bit_flipped_does_not_open() {
        let ring = ring(&[&line(), &line()]);
        let sealed = ring.seal(&place(), b"value").unwrap();
        for bit in 0..sealed.as_bytes().len() * 8 {
            let mut bytes = sealed.as_bytes().to_vec();
            bytes[bit / 8] ^= 1 << (bit % 8);
            assert!(ring.open(&place(), &Sealed(bytes)).is_err(), "bit {bit}");
        }
    }

    #[test]
    fn a_sealed_value_cut_short_does_not_open() {
        let ring = ring(&[&line()]);
        let sealed = ring.seal(&place(), b"value").unwrap();
        for length in 0..sealed.as_bytes().len() {
            let cut = Sealed(sealed.as_bytes()[..length].to_vec());
            assert_eq!(ring.open(&place(), &cut).unwrap_err(), OpenError::Damaged);
        }
    }

    #[test]
    fn another_ring_does_not_open_a_sealed_value() {
        let (mine, other) = (line(), line());
        let sealed = ring(&[&mine]).seal(&place(), b"value").unwrap();
        let refused = ring(&[&other]).open(&place(), &sealed).unwrap_err();
        let missing = id(&mine).to_owned();
        assert_eq!(refused, OpenError::MissingKey { missing });

        // Also when the value claims to be from a key the ring has.
        let mut bytes = sealed.as_bytes().to_vec();
        bytes[1..9].copy_from_slice(&ring(&[&other]).newest.id.0);
        let refused = ring(&[&other]).open(&place(), &Sealed(bytes)).unwrap_err();
        assert_eq!(refused, OpenError::Damaged);
    }

    #[test]
    fn the_last_key_encrypts_and_any_opens() {
        let (old, new) = (line(), line());
        let (before, both) = (ring(&[&old]), ring(&[&old, &new]));
        let first = before.seal(&place(), b"first").unwrap();
        assert_eq!(both.open(&place(), &first).unwrap().expose(), b"first");

        let second = both.seal(&place(), b"second").unwrap();
        assert_eq!(both.open(&place(), &second).unwrap().expose(), b"second");
        assert!(before.open(&place(), &second).is_err());
        assert!(ring(&[&new]).open(&place(), &second).is_ok());
    }

    #[test]
    fn the_database_notices_a_wrong_ring() {
        let (old, new, other) = (line(), line(), line());
        let first = ring(&[&old]);
        let check = to_store(first.verify(&[]).unwrap()).unwrap();
        let checks = [check];
        assert!(to_store(first.verify(&checks).unwrap()).is_none());

        let refused = ring(&[&other]).verify(&checks).unwrap_err();
        assert_eq!(refused.code(), "key_ring_wrong");
        assert!(refused.to_string().contains(id(&old)), "{refused}");

        // A newer key adds a check of its own, and from then on neither may be missing.
        let both = ring(&[&old, &new]);
        let second = to_store(both.verify(&checks).unwrap()).unwrap();
        let checks = [checks[0].clone(), second];
        assert!(to_store(both.verify(&checks).unwrap()).is_none());
        for (ring, missing) in [(first, &new), (ring(&[&new]), &old)] {
            let refused = ring.verify(&checks).unwrap_err();
            assert_eq!(refused.code(), "key_ring_wrong");
            assert!(refused.to_string().contains(id(missing)), "{refused}");
        }
    }

    #[test]
    fn a_damaged_check_value_is_refused() {
        let ring = ring(&[&line()]);
        let sealed = ring.seal(&place(), b"").unwrap();
        for check in [sealed, Sealed(vec![])] {
            let refused = ring.verify(&[check]).unwrap_err();
            assert_eq!(refused.code(), "key_ring_check_damaged");
        }
    }

    #[test]
    fn a_missing_ring_is_refused_and_says_what_to_do() {
        let refused = KeyRing::load(None, None).unwrap_err();
        assert_eq!(refused.code(), "key_ring_not_given");
        let message = refused.to_string();
        for part in [
            "hallkeep key-ring new",
            KeyRing::FILE_VARIABLE,
            KeyRing::VARIABLE,
        ] {
            assert!(message.contains(part), "{message}");
        }

        let nowhere = Path::new("/nowhere/key-ring");
        let refused = KeyRing::load(Some(nowhere), None).unwrap_err();
        assert_eq!(refused.code(), "key_ring_unreadable");
        assert!(refused.to_string().contains(KeyRing::FILE_VARIABLE));

        let refused = KeyRing::load(Some(nowhere), Some(&line())).unwrap_err();
        assert_eq!(refused.code(), "key_ring_given_twice");
    }

    #[test]
    fn a_ring_is_read_from_a_file_or_a_variable() {
        let line = line();
        let sealed = ring(&[&line]).seal(&place(), b"value").unwrap();
        let file = TestFile::new(&line, 0o600);
        for loaded in [
            KeyRing::load(Some(&file.0), None),
            KeyRing::load(None, Some(line.trim())),
        ] {
            let (ring, warning) = loaded.unwrap();
            assert!(ring.open(&place(), &sealed).is_ok());
            assert_eq!(warning, None);
        }
    }

    #[test]
    fn a_ring_in_the_variable_for_its_path_is_refused_without_showing_it() {
        let (one, two) = (line(), line());
        let several = format!("{one}{two}");
        for content in [one.as_str(), one.trim(), &several, &format!("./{one}")] {
            let refused = KeyRing::load(Some(Path::new(content)), None).unwrap_err();
            assert_eq!(refused.code(), "key_ring_content_as_file");
            let shown = format!("{refused} {refused:?} {refused:#?}");
            assert!(shown.contains(&format!("Set {} to", KeyRing::VARIABLE)));
            for line in [&one, &two] {
                assert!(!shown.contains(id(line)) && !shown.contains(secret(line)));
            }
        }

        // Also when the beginning was lost, so that it does not look like a ring key.
        let refused = KeyRing::load(Some(Path::new(secret(&one))), None).unwrap_err();
        assert_eq!(refused.code(), "key_ring_unreadable");
        assert!(!format!("{refused} {refused:?}").contains(secret(&one)));
    }

    #[test]
    fn a_ring_file_everyone_can_read_brings_a_warning() {
        for (mode, warned) in [(0o600, false), (0o640, false), (0o644, true), (0o604, true)] {
            let file = TestFile::new(&line(), mode);
            let (_, warning) = KeyRing::load(Some(&file.0), None).unwrap();
            let expected = warned.then_some(RingWarning::ReadableByEveryone);
            assert_eq!(warning, expected, "{mode:o}");
        }
        let warning = RingWarning::ReadableByEveryone;
        assert_eq!(warning.code(), "key_ring_readable_by_everyone");
        assert!(warning.to_string().contains("chmod o-r"));
    }

    #[test]
    fn a_ring_with_a_bad_line_is_refused_without_showing_it() {
        assert_eq!(
            KeyRing::parse(" \n\n").unwrap_err().code(),
            "key_ring_empty"
        );

        let good = line();
        let changed = good.trim_end().replace(secret(&good), secret(&line()));
        let short = URL_SAFE_NO_PAD.encode([7; 16]);
        let short = format!("{LINE_PREFIX}{}_{short}", RingKeyId::of(&[7; 16]));
        for bad in ["hello", &good[1..], &good[..40], &changed, &short] {
            let refused = KeyRing::parse(&format!("{good}\n{bad}\n")).unwrap_err();
            assert!(
                matches!(refused, RingError::BadLine { line: 3 }),
                "{refused}"
            );
            assert_eq!(refused.code(), "key_ring_bad_line");
            assert!(!format!("{refused} {refused:?}").contains(bad));
        }
    }

    #[test]
    fn debug_shows_no_secret() {
        let line = line();
        let ring = ring(&[&line]);
        let shown = format!("{ring:?} {ring:#?}");
        assert!(shown.contains(id(&line)));
        assert!(!shown.contains(secret(&line)));
        let bytes = URL_SAFE_NO_PAD.decode(secret(&line)).unwrap();
        assert!(!shown.contains(&format!("{}, {}", bytes[0], bytes[1])));

        let sealed = ring.seal(&place(), b"value").unwrap();
        let opened = ring.open(&place(), &sealed).unwrap();
        assert_eq!(format!("{opened:?}"), "Secret(hidden)");
    }

    #[test]
    fn every_error_has_a_code_of_its_own() {
        assert_eq!(LibraryFailed.code(), "cryptography_failed");
        assert_eq!(RingError::from(LibraryFailed).code(), "cryptography_failed");
        let missing = String::new();
        assert_eq!(OpenError::MissingKey { missing }.code(), "ring_key_missing");
        assert_eq!(OpenError::Damaged.code(), "encrypted_value_damaged");
    }

    #[test]
    fn opening_agrees_with_wycheproof() {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Case {
            tc_id: u32,
            key: String,
            iv: String,
            aad: String,
            msg: String,
            ct: String,
            tag: String,
            result: String,
        }
        fn hex(text: &str) -> Vec<u8> {
            (0..text.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
                .collect()
        }

        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../vectors/aes_256_gcm.json")).unwrap();
        assert_eq!(cases.len(), 66);
        for case in cases {
            let key = RandomizedNonceKey::new(&AES_256_GCM, &hex(&case.key)).unwrap();
            let nonce = hex(&case.iv).try_into().unwrap();
            let body = [hex(&case.ct), hex(&case.tag)].concat();
            let opened = open(&key, &nonce, &hex(&case.aad), &body);
            let expected = (case.result == "valid").then(|| hex(&case.msg));
            assert_eq!(
                opened.map(|value| value.expose().to_vec()),
                expected,
                "case {}",
                case.tc_id
            );
        }
    }

    proptest! {
        #[test]
        fn reading_anything_does_not_panic(text in ".*", bytes: Vec<u8>) {
            let _ = KeyRing::parse(&format!("{LINE_PREFIX}{text}"));
            let _ = KeyRing::parse(&text);
            let ring = ring(&[&line()]);
            prop_assert!(ring.open(&place(), &Sealed(bytes)).is_err());
        }
    }
}
