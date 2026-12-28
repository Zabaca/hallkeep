//! Adds an app with SAML to the one organization of an installation, for the tests in a browser. Nothing in
//! Hallkeep can make one yet (ticket 32e), and this goes when something can.
//!
//! `add_saml_app <name> <title> <its id> <its address>`, with the database, the key ring and `ORGANIZATION` in the environment
//! as `hallkeep` has them. It prints where the organization signs people in.

#![allow(clippy::unwrap_used, reason = "it is only for tests, and may panic")]

use hallkeep_core::{
    Acting, NewSamlApp, SamlAddress, SamlApps, SamlConnection, SamlNameFormat, SamlNameFrom,
    SamlNaming, SamlSigned,
};
use hallkeep_keys::KeyRing;
use hallkeep_saml_sign_in::new_key;
use hallkeep_store::testing::open;
use time::OffsetDateTime;

#[tokio::main]
async fn main() {
    let mut given = std::env::args().skip(1);
    let mut next = || given.next().unwrap();
    let (name, title, id, address) = (next(), next(), next(), next());
    let ring = KeyRing::parse(&std::env::var(KeyRing::VARIABLE).unwrap()).unwrap();
    let store = open(&std::env::var("HALLKEEP_DATABASE_URL").unwrap()).await;
    let organization = std::env::var("ORGANIZATION").unwrap().parse().unwrap();
    let now = OffsetDateTime::now_utc();
    let key = new_key(&ring, organization, now).unwrap();
    let new = NewSamlApp {
        name,
        title,
        launch_address: None,
        needs_full_name: false,
        connection: SamlConnection {
            id,
            addresses: vec![SamlAddress {
                address,
                number: None,
            }],
            certificates: Vec::new(),
            checks_requests: false,
            naming: SamlNaming {
                format: SamlNameFormat::Email,
                from: SamlNameFrom::Address,
                within: None,
                meant_for: None,
            },
            attributes: Vec::new(),
            signed: SamlSigned::Both,
        },
        another_account: false,
    };
    let by = Acting::operator(organization);
    let made = store.add_saml_app(&by, &new, &key, None, now).await;
    made.unwrap();
    println!("/saml/{organization}/sign-in");
}
