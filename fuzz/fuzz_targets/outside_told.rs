#![no_main]

libfuzzer_sys::fuzz_target!(|sent: &str| hallkeep_outside::fuzz::told(sent));
