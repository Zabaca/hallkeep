//! Whether what a template makes of an app with SAML is one that Hallkeep takes, as it takes one that is
//! typed. It is here since it needs both what reads the files and what signs in, and neither may use the other.

use hallkeep_config::templates;
use hallkeep_core::SamlUnfit;

#[test]
fn every_app_with_saml_that_a_template_makes_is_one_that_is_taken() {
    let mut ready = 0;
    for template in templates::all() {
        if template.saml().is_none_or(|one| one.cannot().is_some()) {
            continue;
        }
        ready += 1;
        let asks = template.saml_asks().into_iter();
        let examples = asks
            .map(|one| (one.name.clone(), one.example.clone()))
            .collect();
        let name = &template.name;
        let filled = template.saml_app(&examples, |connection| {
            let fits = hallkeep_saml_sign_in::fits(connection);
            fits.map_err(|why| SamlUnfit {
                field: "addresses",
                detail: why.to_string(),
            })
        });
        assert!(filled.is_ok(), "{name}: {:?}", filled.err());
    }
    assert!(ready >= 10, "{ready}");
}
