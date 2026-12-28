//! A sum that costs a browser a moment and the server next to nothing.
//!
//! The server draws a number, and works out with PBKDF2 what comes of it. The browser gets the first half of that
//! and tries one number after the other until it has the same. It shows the second half, which only whoever has
//! come to the number can know. PBKDF2 is there because browsers have it built in: a phone then works nearly as
//! fast as its processor can, no cryptography of ours is sent to it, and the policy for scripts stays as it is.
//!
//! The number is drawn between two ends, so the longest that it can take is twice the usual. With a hash that has
//! to begin with so many zeros, which is the more common way, one person in fifty waits four times as long.

use std::future::Future;
use std::net::{IpAddr, Ipv6Addr};
use std::num::NonZeroU32;

use aws_lc_rs::{constant_time, pbkdf2, rand};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{AppId, CameFrom, Rate};
use hallkeep_keys::{KeyRing, LibraryFailed, Place, Purpose, Sealed};
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// The script that works it out.
pub const SCRIPT: &str = include_str!("../assets/sum.js");

/// For how long a sum can be shown. The script asks for it when somebody begins to fill in the form, and for
/// another when they took longer.
pub const COUNTS_FOR: Duration = Duration::minutes(5);

/// How many sign-ups a network may begin without a sum, for whoever has no script. In an office that is one person
/// now and then. More are told to allow scripts, or to come back later.
pub const WITHOUT: Rate = Rate {
    at_once: 5,
    every: Duration::hours(4),
};

/// How many numbers there are to try.
const NUMBERS: u32 = 1000;
/// The work for each. Together with [`NUMBERS`] this is what a sum costs: 2.5 million rounds in the middle.
/// Fewer rounds and more numbers cost the server less and the browser more time in between.
const ROUNDS: NonZeroU32 = NonZeroU32::new(5000).unwrap();

const HALF: usize = 16;
const NETWORK: usize = 16;
const ID: usize = 16;
/// More than any sum of ours has as text.
const LONGEST: usize = 256;

/// What the browser gets.
#[derive(Clone, Debug, Serialize)]
pub struct Sum {
    /// What comes back with the answer. It names the sum, and nobody but the server reads the rest.
    sum: String,
    /// The key that every number is tried with, in hex.
    key: String,
    /// The first half of what has to come out, in hex.
    wanted: String,
    numbers: u32,
    rounds: u32,
    /// In seconds.
    good_for: i64,
}

impl Sum {
    /// One for this app and this network.
    pub fn new(
        ring: &KeyRing,
        app: AppId,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> Result<Self, LibraryFailed> {
        let mut drawn = [0; 4];
        rand::fill(&mut drawn)?;
        let mut id = [0; ID];
        rand::fill(&mut id)?;
        let [wanted, answer] = worked_out(&id, u32::from_be_bytes(drawn) % NUMBERS);
        let until = (now + COUNTS_FOR).unix_timestamp();
        let mut kept = Vec::with_capacity(8 + NETWORK + HALF);
        kept.extend(until.to_be_bytes());
        kept.extend(network(from));
        kept.extend(answer);
        let id = Uuid::from_bytes(id);
        let sealed = ring.seal(&place(app, id), &kept)?;
        let mut sum = id.as_bytes().to_vec();
        sum.extend(sealed.as_bytes());
        Ok(Self {
            sum: URL_SAFE_NO_PAD.encode(sum),
            key: hex(id.as_bytes()),
            wanted: hex(&wanted),
            numbers: NUMBERS,
            rounds: ROUNDS.get(),
            good_for: COUNTS_FOR.whole_seconds(),
        })
    }
}

/// What came with a form.
#[derive(Clone, Copy, Debug)]
pub enum Sent<'a> {
    /// The browser runs no script, or something went wrong in it.
    Nothing,
    Answer(Answer<'a>),
}

#[derive(Clone, Copy, Debug)]
pub struct Answer<'a> {
    sum: &'a str,
    answer: &'a str,
}

impl<'a> Sent<'a> {
    pub fn of(sum: &'a str, answer: &'a str) -> Self {
        if sum.is_empty() && answer.is_empty() {
            Self::Nothing
        } else {
            Self::Answer(Answer { sum, answer })
        }
    }
}

/// Why a sum does not count. Nobody did anything wrong by any of them, so the page shows the form again with what
/// was typed, and the browser works out another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    /// Made up, altered, for another app or from another Hallkeep, which look the same.
    #[error("What your browser worked out does not belong to this page. Send the form again.")]
    NotOurs,
    #[error("What your browser worked out is not right. Send the form again.")]
    Wrong,
    #[error("The page was open for a while. Send the form again.")]
    TooLate,
    #[error("Your device has changed to another network meanwhile. Send the form again.")]
    AnotherNetwork,
    #[error("This form was sent already. If you see no answer to it, send it again.")]
    Spent,
}

impl Fault {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotOurs => "sum_not_ours",
            Self::Wrong => "sum_wrong",
            Self::TooLate => "sum_too_late",
            Self::AnotherNetwork => "sum_another_network",
            Self::Spent => "sum_spent",
        }
    }
}

impl Answer<'_> {
    /// Costs the opening of a few bytes, whatever was sent.
    pub fn judge(
        self,
        ring: &KeyRing,
        app: AppId,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> Result<Right, Fault> {
        if self.sum.len() > LONGEST {
            return Err(Fault::NotOurs);
        }
        let sum = URL_SAFE_NO_PAD.decode(self.sum);
        let sum = sum.map_err(|_| Fault::NotOurs)?;
        let (id, sealed) = sum.split_first_chunk::<ID>().ok_or(Fault::NotOurs)?;
        let id = Uuid::from_bytes(*id);
        let kept = ring.open(&place(app, id), &Sealed::from_bytes(sealed.to_vec()));
        let kept = kept.map_err(|_| Fault::NotOurs)?;
        let (until, kept) = kept.expose().split_first_chunk().ok_or(Fault::NotOurs)?;
        let (wanted_from, answer) = kept.split_first_chunk::<NETWORK>().ok_or(Fault::NotOurs)?;
        // A wrong answer uses nothing up: nobody comes to the right one by trying, since it has 128 bits.
        constant_time::verify_slices_are_equal(hex(answer).as_bytes(), self.answer.as_bytes())
            .map_err(|_| Fault::Wrong)?;
        let until = OffsetDateTime::from_unix_timestamp(i64::from_be_bytes(*until));
        let until = until.map_err(|_| Fault::NotOurs)?;
        if now >= until {
            return Err(Fault::TooLate);
        }
        if *wanted_from != network(from) {
            return Err(Fault::AnotherNetwork);
        }
        Ok(Right { id, until })
    }
}

/// The answer is right, and nobody knows yet whether it was shown before.
#[derive(Debug)]
#[must_use = "it counts once, which only `spend` finds out"]
pub struct Right {
    id: Uuid,
    until: OffsetDateTime,
}

/// Somebody's browser has worked out a sum of ours, for this app and this network, and nobody has shown it before.
#[derive(Debug)]
pub struct Worked(());

/// Keeps which sums were spent, for all copies of the program.
pub trait Spends {
    type Error;

    /// Whether this is the first time. It is written down by the same statement that looks, or two at the same
    /// moment both are. After `until` it may be forgotten.
    fn spend(
        &self,
        sum: Uuid,
        until: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}

impl Right {
    /// The outer error is the store's.
    pub async fn spend<S: Spends>(self, store: &S) -> Result<Result<Worked, Fault>, S::Error> {
        let is_first = store.spend(self.id, self.until).await?;
        Ok(if is_first {
            Ok(Worked(()))
        } else {
            Err(Fault::Spent)
        })
    }
}

/// The half that is shown, and the half that has to be found.
fn worked_out(key: &[u8; ID], number: u32) -> [[u8; HALF]; 2] {
    let mut out = [[0; HALF]; 2];
    let salt = number.to_be_bytes();
    let kind = pbkdf2::PBKDF2_HMAC_SHA256;
    pbkdf2::derive(kind, ROUNDS, &salt, key, out.as_flattened_mut());
    out
}

/// An address of IPv4, or the first half of one of IPv6, which is one customer's. The same that tries are counted
/// by.
fn network(from: Option<CameFrom>) -> [u8; NETWORK] {
    let address = from.map(|CameFrom(address)| match address.to_canonical() {
        IpAddr::V4(address) => address.to_ipv6_mapped(),
        IpAddr::V6(address) => Ipv6Addr::from_bits(address.to_bits() >> 64 << 64),
    });
    address.map_or([0; NETWORK], |address| address.octets())
}

fn place(app: AppId, id: Uuid) -> Place {
    Place {
        purpose: Purpose::Sum,
        owner: app.as_uuid(),
        row: id,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
