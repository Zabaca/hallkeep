//! What is kept of a request while the person signs in (ticket 32c). The signature was checked when it came
//! in, and is not looked at again.

use std::fmt;

use hallkeep_core::{AppId, OrganizationId, SamlApp};
use hallkeep_saml::{App, Refusal, Registered, Request, Wants};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Bytes that are kept of one request. Real ones have a few hundred. What an app gives to be sent back
/// (`RelayState`) has up to 4096, and each of them can take six.
pub const LONGEST_KEPT: usize = 32 * 1024;

/// A request that held against its app. A field that this version does not know is a fault: a newer one may
/// have kept something with it that has to be heeded.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptRequest {
    pub owner: OrganizationId,
    pub app: AppId,
    /// The app's own id for it. None for a sign-in that began here.
    pub id: Option<String>,
    /// Where the answer goes. It is held against the app again when it does. None where the app did not ask:
    /// to the first that it has by then.
    pub address: Option<String>,
    pub relay_state: Option<String>,
    pub again: bool,
    pub quietly: bool,
    pub proven: bool,
    pub wants: Wants,
    /// When it came. Whoever has to sign in again does so after this.
    #[serde(with = "time::serde::timestamp::microseconds")]
    pub at: OffsetDateTime,
}

impl KeptRequest {
    /// Somebody opens the app from here, and it asked for nothing.
    pub fn begun_here(app: &SamlApp, now: OffsetDateTime) -> Self {
        Self {
            owner: app.owner,
            app: app.app.id,
            id: None,
            address: None,
            relay_state: None,
            again: false,
            quietly: false,
            proven: false,
            wants: Wants::default(),
            at: now,
        }
    }

    pub fn of(app: &SamlApp, request: Request<'_>, now: OffsetDateTime) -> Self {
        let Request {
            id,
            to,
            relay_state,
            again,
            quietly,
            proven,
            wants,
        } = request;
        Self {
            owner: app.owner,
            app: app.app.id,
            id: Some(id),
            address: Some(to.address().to_owned()),
            relay_state,
            again,
            quietly,
            proven,
            wants,
            at: now,
        }
    }

    /// As a [`PendingRequest`](hallkeep_core::PendingRequest) has it.
    pub fn data(&self) -> Result<String, Refusal> {
        let data = serde_json::to_string(self).map_err(|_| Refusal::NotMade)?;
        if data.len() > LONGEST_KEPT {
            return Err(Refusal::TooLong);
        }
        Ok(data)
    }

    /// None for what waits here for something else, or was kept by a version that knows more.
    pub fn read(data: &str) -> Option<Self> {
        serde_json::from_str(data).ok()
    }

    /// Where the answer goes, if the app still has the address.
    pub fn to<'a>(&self, app: &'a App) -> Result<Registered<'a>, Refusal> {
        match &self.address {
            Some(address) => app.address(address),
            None => app.first_address(),
        }
    }

    /// Whether a sign-in is recent enough for it. `is_back` is whether they were sent to sign in for it, and
    /// are back: nothing else shows that somebody did so again.
    pub fn takes(&self, signed_in_at: OffsetDateTime, is_back: bool) -> bool {
        !self.again || is_back && signed_in_at >= self.at
    }
}

/// Without the `RelayState`, which can hold anything of the app's.
impl fmt::Debug for KeptRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeptRequest")
            .field("app", &self.app)
            .field("id", &self.id)
            .field("address", &self.address)
            .field("again", &self.again)
            .field("quietly", &self.quietly)
            .field("proven", &self.proven)
            .field("wants", &self.wants)
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::Mention;
    use hallkeep_saml::{
        Address, Comparison, NameFormat, Requests, WantedFormat, WantedName, WantedWay,
    };

    use time::Duration;

    use super::*;

    const HERE: &str = "https://wiki.example.com/saml";

    fn app(address: &str) -> App {
        let addresses = vec![Address {
            address: address.to_owned(),
            number: None,
        }];
        App::new("https://wiki.example.com", addresses, Requests::Unchecked).unwrap()
    }

    fn kept(wants: Wants, relay_state: Option<&str>) -> KeptRequest {
        KeptRequest {
            owner: OrganizationId::new(),
            app: AppId::new(),
            id: Some("_1".to_owned()),
            address: Some(HERE.to_owned()),
            relay_state: relay_state.map(str::to_owned),
            again: true,
            quietly: false,
            proven: true,
            wants,
            at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    fn wants_all() -> Wants {
        Wants {
            way: Some(WantedWay {
                classes: vec!["urn:oasis:names:tc:SAML:2.0:ac:classes:X509".to_owned()],
                comparison: Comparison::Minimum,
            }),
            name: Some(WantedName {
                format: WantedFormat::One(NameFormat::Persistent),
                meant_for: Some("https://other.example.com".to_owned()),
            }),
            conditions: true,
            attributes: Some(3),
        }
    }

    #[test]
    fn what_the_app_asked_for_is_there_when_the_person_comes_back() {
        for wants in [
            Wants::default(),
            wants_all(),
            Wants {
                name: Some(WantedName {
                    format: WantedFormat::Another("urn:x".to_owned()),
                    meant_for: None,
                }),
                ..Wants::default()
            },
        ] {
            let was = kept(wants, Some("a \"b\" \u{1}\u{2028} ü"));
            let data = was.data().unwrap();
            assert_eq!(KeptRequest::read(&data), Some(was));
        }
    }

    #[test]
    fn all_of_a_request_is_kept() {
        let app = app(HERE);
        let saved = SamlApp {
            app: Mention {
                id: AppId::new(),
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            owner: OrganizationId::new(),
            version: 1,
            connection: hallkeep_core::SamlConnection {
                id: app.id().to_owned(),
                addresses: Vec::new(),
                certificates: Vec::new(),
                checks_requests: false,
                naming: hallkeep_core::SamlNaming {
                    format: hallkeep_core::SamlNameFormat::Email,
                    from: hallkeep_core::SamlNameFrom::Address,
                    within: None,
                    meant_for: None,
                },
                attributes: Vec::new(),
                signed: hallkeep_core::SamlSigned::Both,
                answers_anyway: false,
            },
        };
        let request = Request {
            id: "_1".to_owned(),
            to: app.first_address().unwrap(),
            relay_state: Some("back".to_owned()),
            again: true,
            quietly: false,
            proven: true,
            wants: wants_all(),
        };
        let expected = KeptRequest {
            owner: saved.owner,
            app: saved.app.id,
            ..kept(wants_all(), Some("back"))
        };
        assert_eq!(
            KeptRequest::of(&saved, request, OffsetDateTime::UNIX_EPOCH),
            expected
        );
        assert!(!format!("{expected:?}").contains("back"));
    }

    #[test]
    fn what_cannot_be_heeded_is_not_read() {
        let was = kept(Wants::default(), None);
        let data = was.data().unwrap();
        for broken in [
            "{}".to_owned(),
            data.replacen('{', r#"{"with_a_key": true,"#, 1),
            data.replace(r#""conditions":false"#, r#""conditions":false,"scoping":1"#),
            data.replace(r#""again":true,"#, ""),
            data.replace(r#","at":0"#, ""),
        ] {
            assert_ne!(broken, data);
            assert_eq!(KeptRequest::read(&broken), None, "{broken}");
        }
        // The app was set up to take answers somewhere else since.
        assert!(was.to(&app("https://wiki.example.com/other")).is_err());
        assert_eq!(was.to(&app(HERE)).unwrap().address(), HERE);
        // Nobody asked for one, so it is the one that there is by then.
        let begun_here = KeptRequest {
            address: None,
            ..was
        };
        let other = app("https://wiki.example.com/other");
        let to = begun_here.to(&other).unwrap();
        assert_eq!(to.address(), "https://wiki.example.com/other");
    }

    /// Refusal R49.
    #[test]
    fn who_has_to_sign_in_again_did_so_for_this() {
        let was = kept(Wants::default(), None);
        let (before, after) = (was.at - Duration::SECOND, was.at + Duration::SECOND);
        assert!(was.takes(after, true) && was.takes(was.at, true));
        assert!(!was.takes(before, true));
        // They came with a request that was made just before, by somebody who has the clock ahead.
        assert!(!was.takes(after, false));
        let usual = KeptRequest {
            again: false,
            ..was
        };
        assert!(usual.takes(before, false) && usual.takes(before, true));
    }

    #[test]
    fn the_longest_that_an_app_can_ask_to_have_back_is_kept_and_no_more() {
        let longest = "\u{1}".repeat(hallkeep_saml::LONGEST_RELAY_STATE);
        assert!(kept(wants_all(), Some(&longest)).data().is_ok());
        let mut much = wants_all();
        if let Some(way) = &mut much.way {
            way.classes = vec!["urn:x".to_owned(); 8 * 1024];
        }
        assert_eq!(kept(much, None).data(), Err(Refusal::TooLong));
    }
}
