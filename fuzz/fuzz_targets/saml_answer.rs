#![no_main]

libfuzzer_sys::fuzz_target!(|sent: &str| {
    hallkeep_saml::fuzz::answer(sent);
});
