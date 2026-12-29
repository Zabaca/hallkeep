//! A sign-in that was sent off to the other server.

use std::fmt;

use aws_lc_rs::rand;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::OutsideLoginId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::library::{self, Request};
use crate::outside::{Fault, Login};

/// What is kept from the moment that a browser is sent off until it is back, to be looked for by
/// [`Returned::asked`](super::Returned::asked). For how long it waits is up to whoever keeps it.
///
/// There are two ways to one: [`Login::begin`], whose request nobody has answered yet, and what was kept.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Begun {
    pub(crate) login: OutsideLoginId,
    pub(crate) request: String,
}

impl Begun {
    /// The id of the request that the other server is sent.
    pub fn request(&self) -> &str {
        &self.request
    }
}

impl fmt::Debug for Begun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Begun")
    }
}

impl Login {
    /// What is kept, and the address that the browser is sent to. They come together, so nobody is sent off with a
    /// request that is not kept, and none is kept in another login's name. The address is for this one browser.
    ///
    /// With `again` the other server is to ask who it is, also when somebody is signed in there: that is how
    /// somebody takes another account.
    pub fn begin(&self, now: OffsetDateTime, again: bool) -> Result<(Begun, String), Fault> {
        // 160 bits, as the standard would have it.
        let mut bytes = [0; 20];
        rand::fill(&mut bytes).map_err(|_| Fault::Library)?;
        let begun = Begun {
            login: self.id,
            // An id does not begin with a digit.
            request: format!("_{}", URL_SAFE_NO_PAD.encode(bytes)),
        };
        let address = library::sent_off(&Request {
            id: &begun.request,
            to: &self.sign_in,
            from: &self.us,
            back_to: &self.back_to,
            now,
            again,
        })?;
        Ok((begun, address))
    }
}
