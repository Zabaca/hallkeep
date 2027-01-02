//! Hashing passwords with argon2id, and checking the hashes that came from elsewhere (ticket 12).
//!
//! Both take long on purpose, and a hash takes 19 MiB while it is made. So whoever calls them does it
//! away from the web threads, and only a few at once.

use std::fmt;
use std::num::NonZeroU32;

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Algorithm, Argon2, Params, Version};
use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::{pbkdf2, rand};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use crate::LibraryFailed;

/// The shortest password that is taken, in characters. There are no rules on which: they make people
/// choose worse ones (NIST SP 800-63B-4).
pub const SHORTEST: usize = 12;
/// The longest. A sentence fits, and nobody can have a book hashed.
pub const LONGEST: usize = 256;

/// The first five bytes of the SHA-256 of each password that people choose most, sorted. See
/// `scripts/common-passwords`.
const COMMON: &[u8] = include_bytes!("../data/common_passwords.bin");
const COMMON_LENGTH: usize = 5;

/// What each hash of ours begins with: the library's own numbers, which are those that OWASP names.
const OURS: &str = "$argon2id$v=19$m=19456,t=2,p=1$";
/// A hash of a password that nobody knows. Whoever has none is checked against it, which takes as long
/// as against one of ours.
const NOBODYS: &str = "$argon2id$v=19$m=19456,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

/// The most that checking a hash from elsewhere may cost. It takes other time than one of ours, so it
/// has to be done before whoever was wrong is told so, on a small server too. Whoever has one that
/// costs more comes back by a recovery.
const MOST_ROUNDS: u32 = 1_500_000;
const MOST_BCRYPT: u32 = 12;
const MOST_MEMORY: u32 = 64 * 1024;
const MOST_PASSES: u32 = 4;

/// A password as someone typed it. It is wiped when dropped, and shows itself in no log.
pub struct Password(Zeroizing<String>);

/// Why a new password is not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    TooShort,
    TooLong,
    /// It is one of those that are tried first.
    Common,
    /// It is little more than their own name or address, or that of the place.
    AboutThem,
}

/// What came of checking a password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Checked {
    Wrong,
    Right,
    /// It is right, and its hash is from elsewhere or from before. Keep a new one in its place.
    RightAndOld,
    /// The hash cannot be read, or costs too much to check. Nobody gets in with it.
    Unreadable,
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(hidden)")
    }
}

impl Password {
    pub fn typed(text: String) -> Self {
        Self(Zeroizing::new(text))
    }

    /// The same whichever way a keyboard writes an accent: as one character or as two.
    fn plain(&self) -> Zeroizing<String> {
        Zeroizing::new(self.0.nfc().collect())
    }

    /// Whether it may be somebody's new one. `about` is what anyone would try first about them: their
    /// name, their address, what the place is called.
    pub fn is_fit(&self, about: &[&str]) -> Result<(), Unfit> {
        let plain = self.plain();
        let length = plain.chars().count();
        if length < SHORTEST {
            return Err(Unfit::TooShort);
        }
        if length > LONGEST {
            return Err(Unfit::TooLong);
        }
        let small = Zeroizing::new(plain.to_lowercase());
        if is_common(&small) {
            return Err(Unfit::Common);
        }
        let mut rest = small;
        for word in words(about) {
            rest = Zeroizing::new(rest.replace(&word, ""));
        }
        // What is left has to be some work to guess by itself.
        if rest.chars().count() < SHORTEST / 2 {
            return Err(Unfit::AboutThem);
        }
        Ok(())
    }

    /// The hash to keep.
    pub fn hash(&self) -> Result<String, LibraryFailed> {
        let mut salt = [0; 16];
        rand::fill(&mut salt)?;
        let hash = argon2().hash_password_with_salt(self.plain().as_bytes(), &salt);
        hash.map(|hash| hash.to_string()).map_err(|_| LibraryFailed)
    }

    /// Whether this is the password of that hash. None is of someone who has no password, or of nobody,
    /// and takes as long as one of ours.
    pub fn check(&self, stored: Option<&str>) -> Checked {
        let is_ours = |right: bool| {
            if right {
                Checked::Right
            } else {
                Checked::Wrong
            }
        };
        let is_old = |right: bool| {
            if right {
                Checked::RightAndOld
            } else {
                Checked::Wrong
            }
        };
        match Stored::read(stored.unwrap_or(NOBODYS)) {
            Some(Stored::Argon2(hash)) => {
                let checked = argon2().verify_password(self.plain().as_bytes(), &*hash);
                // Nobody's is no one's password, whatever is typed.
                let right = checked.is_ok() && stored.is_some();
                if !stored.is_some_and(is_from_elsewhere) {
                    is_ours(right)
                } else {
                    is_old(right)
                }
            }
            // Whoever made these hashed what was typed.
            Some(Stored::Pbkdf2 { rounds, salt, hash }) => {
                let algorithm = pbkdf2::PBKDF2_HMAC_SHA256;
                let salt = salt.as_bytes();
                is_old(pbkdf2::verify(algorithm, rounds, salt, self.0.as_bytes(), &hash).is_ok())
            }
            Some(Stored::Bcrypt(hash)) => {
                bcrypt::verify(self.0.as_bytes(), hash).map_or(Checked::Unreadable, is_old)
            }
            None => Checked::Unreadable,
        }
    }
}

/// Whether this is anything but a whole hash of ours. Checking it takes another time than one of ours.
pub fn is_from_elsewhere(stored: &str) -> bool {
    !stored.starts_with(OURS) || PasswordHash::new(stored).is_err()
}

/// Whether a hash is one that a password is ever checked against here. It says nothing of the password.
pub fn can_check(stored: &str) -> bool {
    Stored::read(stored).is_some()
}

fn argon2() -> Argon2<'static> {
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::DEFAULT)
}

/// A hash as the database keeps it, by who made it.
enum Stored<'a> {
    Argon2(Box<PasswordHash>),
    /// Django's, which authentik keeps: `pbkdf2_sha256$<rounds>$<salt>$<hash in base64>`.
    Pbkdf2 {
        rounds: NonZeroU32,
        salt: &'a str,
        hash: Vec<u8>,
    },
    Bcrypt(&'a str),
}

impl<'a> Stored<'a> {
    /// None for what nobody here knows, or what costs too much.
    fn read(stored: &'a str) -> Option<Self> {
        if stored.starts_with("$argon2") {
            let hash = PasswordHash::new(stored).ok()?;
            let params = Params::try_from(&hash).ok()?;
            let may = params.m_cost() <= MOST_MEMORY && params.t_cost() <= MOST_PASSES;
            return may.then_some(Self::Argon2(Box::new(hash)));
        }
        if let Some(rest) = stored.strip_prefix("pbkdf2_sha256$") {
            let mut parts = rest.split('$');
            let (rounds, salt, hash) = (parts.next()?, parts.next()?, parts.next()?);
            let rounds: u32 = rounds
                .parse()
                .ok()
                .filter(|rounds| *rounds <= MOST_ROUNDS)?;
            let hash = STANDARD.decode(hash).ok()?;
            let whole = parts.next().is_none() && hash.len() == 32;
            let rounds = NonZeroU32::new(rounds)?;
            return whole.then_some(Self::Pbkdf2 { rounds, salt, hash });
        }
        let bcrypt = ["$2a$", "$2b$", "$2y$"].iter();
        let cost = bcrypt
            .filter_map(|made| stored.strip_prefix(*made))
            .next()?;
        let cost: u32 = cost.split('$').next()?.parse().ok()?;
        (cost <= MOST_BCRYPT).then_some(Self::Bcrypt(stored))
    }
}

fn is_common(small: &str) -> bool {
    let hash = digest(&SHA256, small.as_bytes());
    let Some(hash) = hash.as_ref().get(..COMMON_LENGTH) else {
        return false;
    };
    let (all, _) = COMMON.as_chunks::<COMMON_LENGTH>();
    all.binary_search_by(|one| one.as_slice().cmp(hash)).is_ok()
}

/// The words in these that are long enough to be somebody's, the longest first.
fn words(about: &[&str]) -> Vec<String> {
    let small = about
        .iter()
        .map(|text| text.nfc().collect::<String>().to_lowercase());
    let mut words: Vec<String> = small
        .flat_map(|text| {
            let parts = text.split(|letter: char| !letter.is_alphanumeric());
            let parts: Vec<_> = parts.map(str::to_owned).collect();
            parts.into_iter().chain([text])
        })
        .filter(|word| word.chars().count() >= 4)
        .collect();
    words.sort_by_key(|word| std::cmp::Reverse(word.len()));
    words
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn typed(text: &str) -> Password {
        Password::typed(text.to_owned())
    }

    const GOOD: &str = "correct horse battery staple";

    #[test]
    fn a_password_opens_its_own_hash_and_no_other() {
        let hash = typed(GOOD).hash().unwrap();
        assert!(
            hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
            "{hash}"
        );
        assert_ne!(hash, typed(GOOD).hash().unwrap());
        assert_eq!(typed(GOOD).check(Some(&hash)), Checked::Right);
        for wrong in [
            "",
            "correct horse battery stapl",
            "Correct horse battery staple",
        ] {
            assert_eq!(typed(wrong).check(Some(&hash)), Checked::Wrong, "{wrong}");
        }
        assert_eq!(typed(GOOD).check(None), Checked::Wrong);
        assert_eq!(typed("").check(None), Checked::Wrong);
    }

    /// Or it would tell by the time it takes that nobody is there (refusal R13).
    #[test]
    fn nobodys_hash_costs_what_ours_cost() {
        assert!(PasswordHash::new(NOBODYS).is_ok() && NOBODYS.starts_with(OURS));
        let ours = typed(GOOD).hash().unwrap();
        let length = |text: &str| text.split('$').map(str::len).collect::<Vec<_>>();
        assert_eq!(length(&ours), length(NOBODYS));
        assert!(!is_from_elsewhere(&ours) && !is_from_elsewhere(NOBODYS));
        // By the clock. The two in turns, so that both meet the same machine whatever it does meanwhile, and the
        // fastest of each, which a busy machine does not make slower.
        let mut fastest = [f64::MAX; 2];
        for _ in 0..32 {
            for (fastest, stored) in fastest.iter_mut().zip([None, Some(ours.as_str())]) {
                let began = std::time::Instant::now();
                assert_eq!(typed("another").check(stored), Checked::Wrong);
                *fastest = fastest.min(began.elapsed().as_secs_f64());
            }
        }
        // Half the work, or twice, is about a factor of two by the clock, so what is allowed stays well within that.
        let [nobodys, ours] = fastest;
        assert!(
            nobodys < ours * 1.5 && ours < nobodys * 1.5,
            "{nobodys} {ours}"
        );
    }

    /// An accent is one character on one keyboard and two on another.
    #[test]
    fn the_same_password_from_another_keyboard_is_the_same() {
        let (one, two) = ("caf\u{e9} au lait, two", "cafe\u{301} au lait, two");
        assert_ne!(one, two);
        let hash = typed(one).hash().unwrap();
        assert_eq!(typed(two).check(Some(&hash)), Checked::Right);
    }

    #[test]
    fn hashes_from_elsewhere_are_checked_and_replaced() {
        let rounds = NonZeroU32::new(1000).unwrap();
        let mut made = [0; 32];
        let algorithm = pbkdf2::PBKDF2_HMAC_SHA256;
        pbkdf2::derive(algorithm, rounds, b"salt", GOOD.as_bytes(), &mut made);
        let django = format!("pbkdf2_sha256$1000$salt${}", STANDARD.encode(made));
        let bcrypt = bcrypt::hash(GOOD, 4).unwrap();
        let weak = Params::new(1024, 1, 1, None).unwrap();
        let weak = Argon2::new(Algorithm::Argon2id, Version::V0x13, weak);
        let weak = weak.hash_password_with_salt(GOOD.as_bytes(), &[7; 16]);
        let weak = weak.unwrap().to_string();
        let other = Argon2::new(Algorithm::Argon2i, Version::V0x13, Params::DEFAULT);
        let other = other.hash_password_with_salt(GOOD.as_bytes(), &[7; 16]);
        let other = other.unwrap().to_string();
        for stored in [&django, &bcrypt, &weak, &other] {
            assert!(is_from_elsewhere(stored), "{stored}");
            let good = typed(GOOD).check(Some(stored));
            assert_eq!(good, Checked::RightAndOld, "{stored}");
            let bad = typed("correct horse battery").check(Some(stored));
            assert_eq!(bad, Checked::Wrong, "{stored}");
        }
    }

    /// With as many rounds as Django 5.2 makes, worked out with Python's `hashlib`.
    #[test]
    fn a_hash_as_django_makes_it_is_checked() {
        let django = "pbkdf2_sha256$1000000$Jm2sQ0dVbT7xYp4cRk9LwA$LCIqolhHUvuyW9ecXmNkmXeMiTXI+sttKJPOtTUlcnk=";
        assert_eq!(typed(GOOD).check(Some(django)), Checked::RightAndOld);
        assert_eq!(typed("correct horse").check(Some(django)), Checked::Wrong);
    }

    #[test]
    fn a_hash_that_cannot_be_read_or_costs_too_much_lets_nobody_in() {
        let hash = "x".repeat(43);
        for stored in [
            "",
            GOOD,
            "!",
            "md5$salt$0123456789abcdef0123456789abcdef",
            "pbkdf2_sha256$1000$salt",
            "pbkdf2_sha256$0$salt$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            "pbkdf2_sha256$1500001$salt$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            "pbkdf2_sha256$1000$salt$AAAA",
            "pbkdf2_sha256$1000$salt$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=$x",
            "$2b$13$L6Bc/AlTQHyd9liGgGEZyOFLPHNgyxeEPfgYfBCVxJ7JIlwxyVU3u",
            "$2b$04$short",
            "$argon2id$v=19$m=65537,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAA",
            "$argon2id$v=19$m=19456,t=5,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAA",
            &format!("$argon2id${hash}"),
        ] {
            let checked = typed(GOOD).check(Some(stored));
            assert_eq!(checked, Checked::Unreadable, "{stored}");
            assert!(is_from_elsewhere(stored), "{stored}");
        }
        assert!(is_from_elsewhere(&format!("{OURS}cut")));
    }

    #[test]
    fn a_new_password_is_long_and_not_one_that_is_tried_first() {
        let about = [
            "Robin Vega",
            "robin@example.com",
            "Northwind Dental",
            "login.example.com",
        ];
        let fit = |text: &str| typed(text).is_fit(&about);
        for good in [
            GOOD,
            "            x           y",
            "twelve chars",
            "\u{1f511}\u{1f98a}\u{1f332}\u{1f3d4}\u{1f511}\u{1f98a}\u{1f332}\u{1f3d4}\u{1f30a}\u{1f98a}\u{1f332}\u{1f3d4}",
            "Robin likes their old bicycle",
            &format!("{}!", "long ".repeat(LONGEST / 5)),
            // Six characters beside their name.
            "RobinVega7qwzkm",
        ] {
            assert_eq!(fit(good), Ok(()), "{good}");
        }
        for (short, why) in [
            ("", Unfit::TooShort),
            ("elevenchars", Unfit::TooShort),
            // Two characters each as this keyboard sends them, and eleven in all.
            (&"e\u{301}".repeat(11), Unfit::TooShort),
            (&"x".repeat(LONGEST + 1), Unfit::TooLong),
            ("qwertyuiopasdfghjkl", Unfit::Common),
            ("1q2w3e4r5t6y", Unfit::Common),
            ("1Q2W3E4R5T6Y", Unfit::Common),
            ("123456789012", Unfit::Common),
            ("robin@example.com", Unfit::AboutThem),
            ("RobinVega2027", Unfit::AboutThem),
            ("RobinVega7qwzk", Unfit::AboutThem),
            ("Northwind2027!", Unfit::AboutThem),
        ] {
            assert_eq!(fit(short), Err(why), "{short}");
        }
        assert_eq!(typed("RobinVega2027").is_fit(&[]), Ok(()));
    }

    #[test]
    fn the_list_of_common_ones_is_sorted_and_whole() {
        let (all, rest) = COMMON.as_chunks::<COMMON_LENGTH>();
        assert!(rest.is_empty() && all.len() > 50_000);
        assert!(all.is_sorted_by(|one, next| one < next));
    }

    #[test]
    fn a_password_does_not_show_itself() {
        assert_eq!(format!("{:?}", typed(GOOD)), "Password(hidden)");
    }

    proptest! {
        #[test]
        fn nothing_that_is_stored_or_typed_stops_the_program(
            stored in r"(\$argon2id|\$2b|pbkdf2_sha256)?[$a-z0-9=,+/]{0,60}", text in ".{0,300}"
        ) {
            let _ = typed(&text).is_fit(&[&stored]);
            // What could be read would take its time.
            if Stored::read(&stored).is_none() {
                prop_assert_eq!(typed(&text).check(Some(&stored)), Checked::Unreadable);
            }
        }
    }
}
