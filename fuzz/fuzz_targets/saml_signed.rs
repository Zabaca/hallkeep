#![no_main]

use hallkeep_saml::fuzz::{count, signed};

libfuzzer_sys::fuzz_target!(|sent: &str| count(signed(sent)));
