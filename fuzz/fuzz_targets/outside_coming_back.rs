#![no_main]

libfuzzer_sys::fuzz_target!(|sent: &str| hallkeep_outside::fuzz::coming_back(sent));
