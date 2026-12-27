#![no_main]

libfuzzer_sys::fuzz_target!(|sent: &[u8]| hallkeep_saml::fuzz::bytes(sent));
