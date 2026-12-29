//! A sign-in that was sent off to the other server.

use std::fmt;

use aws_lc_rs::rand;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::OutsideLoginId;
use serde::{Deserialize, Serialize};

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
    pub fn begin(&self) -> Result<Begun, Fault> {
        // 160 bits, as the standard would have it.
        let mut bytes = [0; 20];
        rand::fill(&mut bytes).map_err(|_| Fault::Library)?;
        Ok(Begun {
            login: self.id,
            // An id does not begin with a digit.
            request: format!("_{}", URL_SAFE_NO_PAD.encode(bytes)),
        })
    }
}
