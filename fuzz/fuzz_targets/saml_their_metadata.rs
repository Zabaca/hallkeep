#![no_main]

use hallkeep_saml::fuzz::{count, their_metadata};

libfuzzer_sys::fuzz_target!(|sent: &str| count(their_metadata(sent)));
