//! What a person shows beside a password: the six digits of an authenticator app, or one of the
//! recovery codes that they wrote down. And the six digits that Hallkeep sends by mail (ticket 12).

use std::fmt;

use aws_lc_rs::constant_time::verify_slices_are_equal;
use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand;
use time::OffsetDateTime;
use totp_rs::Builder;
use zeroize::Zeroizing;

use crate::LibraryFailed;
use crate::random::REFERENCE_LETTERS;

/// 160 bits, as the standard asks for (RFC 4226).
const SECRET_LENGTH: usize = 20;
/// How long the digits of an app stand. All apps know this and nothing else.
const EACH: i64 = 30;
/// How many letters a recovery code has, of five bits each: too many to guess for whoever has the
/// hashes.
const CODE_LETTERS: usize = 16;

/// The secret that an authenticator app and Hallkeep share.
pub struct Totp(Zeroizing<[u8; SECRET_LENGTH]>);

impl fmt::Debug for Totp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Totp(hidden)")
    }
}

impl Totp {
    pub fn new() -> Result<Self, LibraryFailed> {
        let mut secret = Zeroizing::new([0; SECRET_LENGTH]);
        rand::fill(secret.as_mut_slice())?;
        Ok(Self(secret))
    }

    /// One that was kept. None for what is none.
    pub fn kept(secret: &[u8]) -> Option<Self> {
        let secret = secret.try_into().ok()?;
        Some(Self(Zeroizing::new(secret)))
    }

    /// What to seal and keep.
    pub fn expose(&self) -> &[u8] {
        self.0.as_slice()
    }

    fn library(&self) -> Builder {
        Builder::new()
            .with_secret(totp_rs::Secret::new_stack(*self.0))
            .with_skew(1)
    }

    /// The address that an app reads out of a picture. `place` and `person` are what it calls this
    /// one by.
    pub fn address(&self, place: &str, person: &str) -> Result<Zeroizing<String>, LibraryFailed> {
        // The library refuses a colon, which stands between the two.
        let named = |text: &str| text.replace(':', " ");
        let library = self
            .library()
            .with_issuer(Some(named(place)))
            .with_account_name(named(person));
        let address = library.build().and_then(|totp| totp.to_url());
        address.map(Zeroizing::new).map_err(|_| LibraryFailed)
    }

    /// The same for someone who types it, in groups of four.
    pub fn to_type(&self) -> Zeroizing<String> {
        let whole = totp_rs::Secret::new_stack(*self.0).to_base32();
        let whole = Zeroizing::new(whole);
        let mut grouped = Zeroizing::new(String::with_capacity(2 * whole.len()));
        for (at, letter) in whole.chars().enumerate() {
            if at > 0 && at % 4 == 0 {
                grouped.push(' ');
            }
            grouped.push(letter);
        }
        grouped
    }

    /// Which half minute these digits are of: this one, the last or the next, since clocks differ. None
    /// when they are of none. Each counts once: whoever keeps the number takes only a later one.
    pub fn half_minute(&self, digits: &str, now: OffsetDateTime) -> Option<i64> {
        let digits = Zeroizing::new(only_digits(digits));
        let library = self.library().build().ok()?;
        let found = library.check(&digits, u64::try_from(now.unix_timestamp()).ok()?)?;
        i64::try_from(found).ok()
    }

    /// The digits that an app shows at this time, for whoever plays one in a test.
    #[doc(hidden)]
    pub fn digits_at(&self, at: OffsetDateTime) -> String {
        let at = u64::try_from(at.unix_timestamp()).unwrap_or_default();
        let library = self.library().build();
        library.map_or_else(|_| String::new(), |totp| totp.generate(at).to_string())
    }

    /// How long digits are good for, from the first moment to the last.
    pub const GOOD_FOR: time::Duration = time::Duration::seconds(3 * EACH);
}

/// Without the space in the middle that apps show, and people type.
fn only_digits(typed: &str) -> String {
    typed
        .chars()
        .filter(|letter| !letter.is_whitespace())
        .collect()
}

/// Six digits to send by mail. They are few enough to be tried one after the other, so whoever keeps
/// them seals them and counts the tries.
pub struct SixDigits(Zeroizing<String>);

impl fmt::Debug for SixDigits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SixDigits(hidden)")
    }
}

impl SixDigits {
    const ALL: u32 = 1_000_000;

    pub fn new() -> Result<Self, LibraryFailed> {
        loop {
            let mut random = [0; 4];
            rand::fill(&mut random)?;
            let random = u32::from_be_bytes(random);
            // The last few of all numbers would make some digits likelier than others.
            if random < u32::MAX - u32::MAX % Self::ALL {
                let digits = format!("{:06}", random % Self::ALL);
                return Ok(Self(Zeroizing::new(digits)));
            }
        }
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Whether these are the ones that were kept. It takes as long whichever digit is wrong.
    pub fn are(typed: &str, kept: &[u8]) -> bool {
        let typed = Zeroizing::new(only_digits(typed));
        !kept.is_empty() && verify_slices_are_equal(typed.as_bytes(), kept).is_ok()
    }
}

/// A code to write down, which counts once in place of the digits of an app. Only its hash is kept.
pub struct RecoveryCode(Zeroizing<String>);

impl fmt::Debug for RecoveryCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryCode(hidden)")
    }
}

impl RecoveryCode {
    /// How many a person is given at once.
    pub const EACH_TIME: usize = 10;

    pub fn new() -> Result<Self, LibraryFailed> {
        let mut random = Zeroizing::new([0; CODE_LETTERS]);
        rand::fill(random.as_mut_slice())?;
        let letters = random.iter().filter_map(|byte| {
            let letter = REFERENCE_LETTERS.get(usize::from(byte % 32))?;
            Some(char::from(*letter))
        });
        Ok(Self(Zeroizing::new(letters.collect())))
    }

    /// As it was typed, with or without its lines, in small letters or capitals. None for what cannot
    /// be one.
    pub fn typed(text: &str) -> Option<Self> {
        let mut letters = Zeroizing::new(String::with_capacity(CODE_LETTERS));
        for letter in text.chars() {
            let letter = match letter.to_ascii_uppercase() {
                '-' | ' ' | '\t' => continue,
                // Those that are not among them are taken for the ones that they look like.
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            };
            let is_one = u8::try_from(letter).is_ok_and(|it| REFERENCE_LETTERS.contains(&it));
            if !is_one || letters.len() == CODE_LETTERS {
                return None;
            }
            letters.push(letter);
        }
        (letters.len() == CODE_LETTERS).then_some(Self(letters))
    }

    /// For the person, in groups of four with lines between them.
    pub fn to_write_down(&self) -> Zeroizing<String> {
        let mut grouped = Zeroizing::new(String::with_capacity(2 * CODE_LETTERS));
        for (at, letter) in self.0.chars().enumerate() {
            if at > 0 && at % 4 == 0 {
                grouped.push('-');
            }
            grouped.push(letter);
        }
        grouped
    }

    /// What is kept of it.
    pub fn hash(&self) -> [u8; 32] {
        let mut hash = [0; 32];
        hash.copy_from_slice(digest(&SHA256, self.0.as_bytes()).as_ref());
        hash
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use proptest::prelude::*;
    use time::Duration;
    use time::macros::datetime;

    use super::*;

    /// The secret of the examples in RFC 6238, appendix B.
    fn of_the_standard() -> Totp {
        Totp::kept(b"12345678901234567890").unwrap()
    }

    /// The last six digits of the eight that stand there.
    #[test]
    fn digits_are_as_the_standard_says() {
        for (at, digits) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_111_111_111, "050471"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
        ] {
            let now = OffsetDateTime::from_unix_timestamp(at).unwrap();
            let totp = of_the_standard();
            assert_eq!(totp.digits_at(now), digits);
            assert_eq!(totp.half_minute(digits, now), Some(at / 30));
        }
    }

    #[test]
    fn digits_are_good_a_half_minute_before_and_after_and_no_longer() {
        let totp = Totp::new().unwrap();
        let now = datetime!(2027-01-10 12:00:10 UTC);
        let each = Duration::seconds(EACH);
        let of = |at: i64| now.unix_timestamp() / EACH + at;
        for (from, good) in [(-2, false), (-1, true), (0, true), (1, true), (2, false)] {
            let digits = totp.digits_at(now + each * from);
            let found = totp.half_minute(&digits, now);
            // Digits of another half minute can be the same by chance, and then that one is found.
            if good {
                assert!(
                    found.is_some_and(|found| found <= of(from.into())),
                    "{from}"
                );
            } else {
                assert_ne!(found, Some(of(from.into())), "{from}");
            }
        }
        assert_eq!(Totp::GOOD_FOR, each * 3);
    }

    #[test]
    fn what_is_no_six_digits_is_not_taken() {
        let (totp, now) = (
            of_the_standard(),
            OffsetDateTime::UNIX_EPOCH + Duration::seconds(59),
        );
        assert_eq!(totp.half_minute(" 287 082 ", now), Some(1));
        for wrong in [
            "",
            "287083",
            "28708",
            "2870820",
            "+87082",
            "28708x",
            "２８７０８２",
        ] {
            assert_eq!(totp.half_minute(wrong, now), None, "{wrong}");
        }
        assert_eq!(
            Totp::new()
                .unwrap()
                .half_minute("287082", now - Duration::DAY),
            None
        );
        assert!(Totp::kept(b"short").is_none());
        assert!(Totp::kept(&[0; 21]).is_none());
    }

    #[test]
    fn an_app_reads_whose_it_is_and_what_for() {
        let totp = of_the_standard();
        let address = totp
            .address("Northwind: Dental", "robin@example.com")
            .unwrap();
        assert_eq!(
            address.as_str(),
            "otpauth://totp/Northwind%20%20Dental:robin%40example.com?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=Northwind%20%20Dental"
        );
        assert_eq!(
            totp.to_type().as_str(),
            "GEZD GNBV GY3T QOJQ GEZD GNBV GY3T QOJQ"
        );
        assert_ne!(Totp::new().unwrap().expose(), Totp::new().unwrap().expose());
        assert_eq!(Totp::kept(totp.expose()).unwrap().expose(), totp.expose());
    }

    #[test]
    fn six_digits_are_six_and_only_themselves() {
        let mut seen = BTreeSet::new();
        for _ in 0..200 {
            let digits = SixDigits::new().unwrap();
            let shown = digits.expose().to_owned();
            assert!(shown.len() == 6 && shown.bytes().all(|it| it.is_ascii_digit()));
            assert!(SixDigits::are(&shown, shown.as_bytes()));
            assert!(SixDigits::are(&format!(" {shown} "), shown.as_bytes()));
            seen.insert(shown);
        }
        assert!(seen.len() > 190);
        for (typed, kept) in [
            ("", ""),
            ("123456", "123457"),
            ("12345", "123456"),
            ("", "123456"),
        ] {
            assert!(!SixDigits::are(typed, kept.as_bytes()), "{typed} {kept}");
        }
    }

    #[test]
    fn a_recovery_code_is_read_however_it_is_typed() {
        let code = RecoveryCode::new().unwrap();
        let shown = code.to_write_down().to_string();
        let groups: Vec<_> = shown.split('-').map(str::len).collect();
        assert_eq!(groups, [4; CODE_LETTERS / 4]);
        assert_ne!(shown, *RecoveryCode::new().unwrap().to_write_down());
        for typed in [
            shown.clone(),
            shown.to_lowercase(),
            shown.replace('-', ""),
            shown.replace('-', " ").replace('0', "o").replace('1', "l"),
            format!("  {shown} "),
        ] {
            let read = RecoveryCode::typed(&typed).unwrap();
            assert_eq!(read.hash(), code.hash(), "{typed}");
        }
        let longer = format!("{shown}A");
        let foreign = shown.replacen(|_| true, "U", 1);
        for wrong in ["", "287082", &longer, &foreign, "ÄÄÄÄ-ÄÄÄÄ-ÄÄÄÄ-ÄÄÄÄ"] {
            assert!(RecoveryCode::typed(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn none_of_them_shows_itself() {
        assert_eq!(format!("{:?}", Totp::new().unwrap()), "Totp(hidden)");
        assert_eq!(
            format!("{:?}", SixDigits::new().unwrap()),
            "SixDigits(hidden)"
        );
        let code = RecoveryCode::new().unwrap();
        assert_eq!(format!("{code:?}"), "RecoveryCode(hidden)");
    }

    proptest! {
        #[test]
        fn nothing_that_is_typed_stops_the_program(text in ".{0,40}", at in any::<i64>()) {
            let at = OffsetDateTime::from_unix_timestamp(at % 4_000_000_000);
            let _ = of_the_standard().half_minute(&text, at.unwrap());
            let _ = SixDigits::are(&text, b"123456");
            let _ = RecoveryCode::typed(&text);
        }
    }
}
