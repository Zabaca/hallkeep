//! What the targets in `fuzz/` call: the readers of what strangers send, with what has to hold
//! whatever that is. Each panics when it does not.

use std::sync::LazyLock;

use time::OffsetDateTime;

use crate::{Address, App, AppMetadata, Asked, NewKey, Refusal, Requests, Sent};

const AT: &str = "https://login.example.com/saml";
const REGISTERED: [&str; 2] = ["https://wiki.example.com/saml", "http://wiki:8080/?a=b"];

/// The same app twice: its signature is checked, or not.
static APPS: LazyLock<Result<[App; 2], Refusal>> = LazyLock::new(|| {
    let certificate = NewKey::make(OffsetDateTime::UNIX_EPOCH)?.certificate;
    let app = |requests| {
        let address = |(address, number): (&str, u16)| Address {
            address: address.to_owned(),
            number: Some(number),
        };
        let addresses = REGISTERED.into_iter().zip(0..).map(address).collect();
        App::new("https://wiki.example.com", addresses, requests)
    };
    Ok([
        app(Requests::Signed(vec![certificate]))?,
        app(Requests::Unchecked)?,
    ])
});

/// A request, by redirect and by POST.
pub fn request(sent: &str) {
    held(Sent::Redirect { query: sent });
    held(Sent::Post {
        request: sent,
        relay_state: None,
    });
}

/// Holds a request against an app, at the time that it says it is from.
pub fn held(sent: Sent<'_>) {
    let apps = APPS.as_ref();
    assert!(apps.is_ok());
    for app in apps.into_iter().flatten() {
        let Ok(asked) = Asked::read(sent) else {
            return;
        };
        let now = asked.sent_at().unwrap_or(OffsetDateTime::UNIX_EPOCH);
        if let Ok(request) = asked.of(app, AT, now) {
            assert!(REGISTERED.contains(&request.to.address()));
            assert!(crate::request::is_id(&request.id));
            // Nobody has the key.
            assert!(!request.proven);
        }
    }
}

/// The metadata of an app.
pub fn metadata(sent: &str) {
    let Ok(read) = AppMetadata::read(sent) else {
        return;
    };
    assert!(!read.addresses.is_empty());
    let requests = Requests::Unchecked;
    match App::new(read.id, read.addresses, requests) {
        Ok(app) => assert!(app.first_address().is_ok()),
        Err(why) => assert_eq!(why, Refusal::NumberTwice),
    }
}
