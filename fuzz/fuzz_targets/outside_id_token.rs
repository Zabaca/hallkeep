#![no_main]

libfuzzer_sys::fuzz_target!(|sent: &str| hallkeep_outside::fuzz::id_token(sent));
