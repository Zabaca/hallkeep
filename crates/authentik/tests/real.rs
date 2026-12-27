//! Against a real authentik: scripts/test-authentik.
#![cfg(test)]

mod filled;

use filled::{APPS, Authentik, company};

/// The filling is what the other tests rest on, so authentik itself says of each person and each app
/// whether it is as written down here.
#[tokio::test]
#[ignore = "needs the authentik of scripts/test-authentik"]
async fn a_company_is_there_as_it_is_written_down() {
    let authentik = Authentik::started().await;
    let people = company();
    let ids = authentik.fill(&people).await;
    let mut wrong = Vec::new();
    let mut open = 0;
    for app in &APPS {
        for (person, id) in people.iter().zip(&ids) {
            let said = authentik.says(app.name, *id).await;
            open += usize::from(said);
            if said != (app.authentik_says)(person) {
                wrong.push(format!("{} and {}: {said}", app.name, person.login));
            }
        }
    }
    assert!(wrong.is_empty(), "{} are not so: {wrong:#?}", wrong.len());
    println!(
        "{} people, {} apps, and {open} times a yes",
        people.len(),
        APPS.len()
    );
}
