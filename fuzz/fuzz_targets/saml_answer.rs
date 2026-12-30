#![no_main]

use hallkeep_saml::fuzz::{answer, count};

libfuzzer_sys::fuzz_target!(|sent: &str| count(answer(sent)));
