#![no_main]

libfuzzer_sys::fuzz_target!(|sent: &[u8]| hallkeep_look::fuzz::picture(sent));
