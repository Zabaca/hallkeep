//! What a sum turns away (refusal R46), against whoever makes one up, alters one, or shows one twice.

#![cfg(test)]

use std::collections::HashSet;
use std::convert::Infallible;
use std::num::NonZeroU32;
use std::sync::Mutex;

use aws_lc_rs::pbkdf2;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{AppId, CameFrom};
use hallkeep_keys::KeyRing;
use hallkeep_sign_up::{COUNTS_FOR, Fault, Right, Sent, Spends, Sum};
use serde_json::Value;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

fn ring() -> KeyRing {
    KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap()
}

fn app(number: u128) -> AppId {
    AppId::from_uuid(Uuid::from_u128(number))
}

fn from(address: &str) -> Option<CameFrom> {
    Some(CameFrom(address.parse().unwrap()))
}

/// What the script does, told only what the browser is told.
fn work_out(sum: &Value) -> String {
    let key = sum["key"].as_str().unwrap();
    let key: Vec<u8> = (0..key.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(key.get(at..at + 2).unwrap(), 16).unwrap())
        .collect();
    let rounds = u32::try_from(sum["rounds"].as_u64().unwrap()).unwrap();
    let numbers = u32::try_from(sum["numbers"].as_u64().unwrap()).unwrap();
    let wanted = sum["wanted"].as_str().unwrap();
    (0..numbers)
        .find_map(|number| {
            let mut out = [0; 32];
            pbkdf2::derive(
                pbkdf2::PBKDF2_HMAC_SHA256,
                NonZeroU32::new(rounds).unwrap(),
                &number.to_be_bytes(),
                &key,
                &mut out,
            );
            let out: String = out.iter().map(|byte| format!("{byte:02x}")).collect();
            out.strip_prefix(wanted).map(str::to_owned)
        })
        .expect("one of the numbers fits")
}

/// A sum for app 1, and its answer.
fn worked(ring: &KeyRing, address: &str) -> (String, String) {
    let sum = Sum::new(ring, app(1), from(address), NOW).unwrap();
    let sum = serde_json::to_value(sum).unwrap();
    (sum["sum"].as_str().unwrap().to_owned(), work_out(&sum))
}

fn judge(
    ring: &KeyRing,
    (sum, answer): (&str, &str),
    app: AppId,
    address: Option<CameFrom>,
    now: OffsetDateTime,
) -> Result<Right, Fault> {
    match Sent::of(sum, answer) {
        Sent::Answer(answer) => answer.judge(ring, app, address, now),
        Sent::Nothing => panic!("something was sent"),
    }
}

#[derive(Default)]
struct Memory(Mutex<HashSet<Uuid>>);

impl Spends for Memory {
    type Error = Infallible;

    async fn spend(&self, sum: Uuid, _until: OffsetDateTime) -> Result<bool, Infallible> {
        Ok(self.0.lock().unwrap().insert(sum))
    }
}

#[test]
fn a_sum_is_for_one_app_one_network_and_a_few_minutes() {
    let ring = ring();
    let (sum, answer) = worked(&ring, "192.0.2.7");
    let sent = (sum.as_str(), answer.as_str());
    let here = from("192.0.2.7");
    let last = NOW + COUNTS_FOR - Duration::SECOND;
    assert!(judge(&ring, sent, app(1), here, last).is_ok());
    // The same address, as a server that listens on IPv6 sees it.
    assert!(judge(&ring, sent, app(1), from("::ffff:192.0.2.7"), NOW).is_ok());
    for (what, app, address, now, fault) in [
        ("another app", app(2), here, NOW, Fault::NotOurs),
        ("too late", app(1), here, NOW + COUNTS_FOR, Fault::TooLate),
        (
            "another address",
            app(1),
            from("192.0.2.8"),
            NOW,
            Fault::AnotherNetwork,
        ),
        ("no address", app(1), None, NOW, Fault::AnotherNetwork),
    ] {
        let judged = judge(&ring, sent, app, address, now);
        assert_eq!(judged.unwrap_err(), fault, "{what}");
    }
    assert_eq!(
        judge(&self::ring(), sent, app(1), here, NOW).unwrap_err(),
        Fault::NotOurs,
        "another Hallkeep"
    );
}

/// A phone changes the second half of its address by itself.
#[test]
fn a_customer_with_ipv6_is_one_network() {
    let ring = ring();
    let (sum, answer) = worked(&ring, "2001:db8:1:2::3");
    let judged = |address| judge(&ring, (&sum, &answer), app(1), from(address), NOW);
    assert!(judged("2001:db8:1:2:ffff::9").is_ok());
    assert_eq!(
        judged("2001:db8:1:3::3").unwrap_err(),
        Fault::AnotherNetwork
    );
}

#[test]
fn what_nobody_worked_out_is_refused() {
    let ring = ring();
    let here = from("192.0.2.7");
    let sum = Sum::new(&ring, app(1), here, NOW).unwrap();
    let sum = serde_json::to_value(sum).unwrap();
    let text = sum["sum"].as_str().unwrap();
    let (other, others_answer) = worked(&ring, "192.0.2.7");
    let answer = work_out(&sum);
    let shown = sum["wanted"].as_str().unwrap();
    for (what, answer) in [
        ("nothing", ""),
        ("what the page was shown", shown),
        ("the answer to another", &others_answer),
        ("a part of it", answer.split_at(31).0),
        ("more than it", &format!("{answer}0")),
        ("other letters", &"G".repeat(32)),
    ] {
        let judged = judge(&ring, (text, answer), app(1), here, NOW);
        assert_eq!(judged.unwrap_err(), Fault::Wrong, "{what}");
    }
    let begun_with_other = format!("{}{}", other.split_at(20).0, text.split_at(20).1);
    let long = "A".repeat(100_000);
    for sum in [
        "",
        "A",
        "not base64!",
        text.split_at(40).0,
        &begun_with_other,
        &long,
    ] {
        let judged = judge(&ring, (sum, &answer), app(1), here, NOW);
        assert_eq!(judged.unwrap_err(), Fault::NotOurs, "{sum:.60}");
    }
}

#[test]
fn a_sum_with_any_bit_of_it_changed_is_not_ours() {
    let ring = ring();
    let (sum, answer) = worked(&ring, "192.0.2.7");
    let bytes = URL_SAFE_NO_PAD.decode(&sum).unwrap();
    for bit in 0..bytes.len() * 8 {
        let mut changed = bytes.clone();
        changed[bit / 8] ^= 1 << (bit % 8);
        let changed = URL_SAFE_NO_PAD.encode(changed);
        let judged = judge(&ring, (&changed, &answer), app(1), from("192.0.2.7"), NOW);
        assert_eq!(judged.unwrap_err(), Fault::NotOurs, "bit {bit}");
    }
}

/// Fifty forms with the same sum at the same moment are one sign-up.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sum_is_good_once() {
    let ring = ring();
    let (sum, answer) = worked(&ring, "192.0.2.7");
    let store = std::sync::Arc::new(Memory::default());
    let sent = (0..50).map(|_| {
        let right = judge(&ring, (&sum, &answer), app(1), from("192.0.2.7"), NOW).unwrap();
        let store = store.clone();
        tokio::spawn(async move { right.spend(&*store).await.unwrap().map(drop) })
    });
    let sent: Vec<_> = sent.collect();
    let mut worked = 0;
    for one in sent {
        match one.await.unwrap() {
            Ok(()) => worked += 1,
            Err(fault) => assert_eq!(fault, Fault::Spent),
        }
    }
    assert_eq!(worked, 1);
}

/// Whoever has the sum in front of them learns nothing of the number, the network or the time from it.
#[test]
fn a_sum_tells_the_browser_only_what_it_needs() {
    let sum = Sum::new(&ring(), app(1), from("192.0.2.7"), NOW).unwrap();
    let sum = serde_json::to_value(sum).unwrap();
    let names: Vec<_> = sum.as_object().unwrap().keys().collect();
    assert_eq!(
        names,
        ["good_for", "key", "numbers", "rounds", "sum", "wanted"]
    );
    // The half that is asked for is in none of it.
    assert!(!sum.to_string().contains(&work_out(&sum)));
}

#[test]
fn a_form_without_either_is_from_somebody_without_script() {
    assert!(matches!(Sent::of("", ""), Sent::Nothing));
    for half in [("x", ""), ("", "x")] {
        assert!(matches!(Sent::of(half.0, half.1), Sent::Answer(_)));
    }
}

/// Every refusal tells a real person what to do.
#[test]
fn every_fault_says_what_to_do_and_blames_nobody() {
    let all = [
        Fault::NotOurs,
        Fault::Wrong,
        Fault::TooLate,
        Fault::AnotherNetwork,
        Fault::Spent,
    ];
    let codes: HashSet<_> = all.iter().map(|fault| fault.code()).collect();
    assert_eq!(codes.len(), all.len());
    for fault in all {
        let said = fault.to_string();
        assert!(
            said.contains("end the form again") || said.contains("send it again"),
            "{said}"
        );
    }
}
