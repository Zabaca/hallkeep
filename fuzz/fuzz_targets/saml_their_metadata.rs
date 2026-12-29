#![no_main]

libfuzzer_sys::fuzz_target!(|sent: &str| {
    hallkeep_saml::fuzz::their_metadata(sent);
});
