//! What a sum costs: the server to make one and to check one, and whoever writes a program to work them out.
//!
//! `cargo run --release -p hallkeep-sign-up --example cost [threads]`

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use aws_lc_rs::pbkdf2;
use hallkeep_core::{AppId, CameFrom};
use hallkeep_keys::KeyRing;
use hallkeep_sign_up::{Sent, Sum};
use time::OffsetDateTime;
use uuid::Uuid;

const FOR: Duration = Duration::from_secs(5);

fn a_second(mut one: impl FnMut()) -> f64 {
    let (begun, mut times) = (Instant::now(), 0_u32);
    while begun.elapsed() < FOR {
        one();
        times += 1;
    }
    f64::from(times) / begun.elapsed().as_secs_f64()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ring = KeyRing::parse(&KeyRing::new_line()?)?;
    let app = AppId::from_uuid(Uuid::from_u128(1));
    let from = Some(CameFrom("192.0.2.7".parse()?));
    let now = OffsetDateTime::now_utc();
    let make = || Sum::new(&ring, app, from, now);
    println!(
        "made, a second on one core: {:.0}",
        a_second(|| drop(make()))
    );

    let sum = serde_json::to_value(make()?)?;
    let of = |name| sum.get(name).ok_or(name);
    let text = of("sum")?.as_str().unwrap_or_default();
    // A wrong answer takes all that a right one does.
    let check = || {
        if let Sent::Answer(answer) = Sent::of(text, "00000000000000000000000000000000") {
            let _ = answer.judge(&ring, app, from, now);
        }
    };
    println!("checked, a second on one core: {:.0}", a_second(check));

    let [numbers, rounds] = [of("numbers")?, of("rounds")?]
        .map(|value| value.as_u64().and_then(|value| u32::try_from(value).ok()));
    let numbers = numbers.ok_or("no numbers")?;
    let rounds = rounds.and_then(NonZeroU32::new).ok_or("no rounds")?;
    let threads = std::env::args()
        .nth(1)
        .map_or(Ok(1), |given| given.parse())?;
    let tried: f64 = std::thread::scope(|scope| {
        let all: Vec<_> = (0_u32..threads)
            .map(|thread| {
                scope.spawn(move || {
                    let mut out = [0; 32];
                    let kind = pbkdf2::PBKDF2_HMAC_SHA256;
                    a_second(|| {
                        pbkdf2::derive(kind, rounds, &thread.to_be_bytes(), b"key", &mut out)
                    })
                })
            })
            .collect();
        all.into_iter().filter_map(|one| one.join().ok()).sum()
    });
    // Half of the numbers, as it comes out on average.
    println!(
        "worked out, a second on {threads} threads: {:.2}",
        tried / f64::from(numbers) * 2.0
    );
    Ok(())
}
