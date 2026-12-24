//! Making and checking passkeys. The library does both (ADR 0004); this decides what a browser is
//! asked for, and that someone without a passkey here is checked like someone with one.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{NewPasskey, PersonId};
use serde_json::{Value, json};
use url::Url;
use webauthn_rs::prelude::{
    DiscoverableAuthentication, Passkey, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential,
};
use webauthn_rs::{Webauthn, WebauthnBuilder};

use crate::problem::Problem;

/// A passkey whose private key nobody has. What is presented by nobody we know is held against it,
/// so that it takes as long as anyone's.
const NOBODYS: &str = include_str!("nobodys_passkey.json");

pub struct Passkeys(Webauthn);

/// What the browser is asked, and what its answer is checked against.
pub type Asked<T> = (Value, T);

impl Passkeys {
    pub fn of(issuer: &str, domain: &str) -> Result<Self, Problem> {
        let origin = Url::parse(issuer).map_err(Problem::failed)?;
        let builder = WebauthnBuilder::new(domain, &origin).map_err(Problem::failed)?;
        builder.build().map(Self).map_err(Problem::failed)
    }

    /// Asks for a new passkey. `have` are the ones the person has, so that a device does not make a
    /// second one.
    pub fn ask_new(
        &self,
        person: PersonId,
        name: &str,
        have: Vec<Vec<u8>>,
    ) -> Result<Asked<PasskeyRegistration>, Problem> {
        let have = have.into_iter().map(Into::into).collect();
        let (options, state) = self
            .0
            .start_passkey_registration(person.as_uuid(), name, name, Some(have))
            .map_err(Problem::failed)?;
        let mut options = public_key(options)?;
        // The library leaves it to the device whether the browser's picker will show the passkey.
        // Here it is the only way to it, because nobody types an address first.
        let selection = options.get_mut("authenticatorSelection");
        if let Some(selection) = selection.and_then(Value::as_object_mut) {
            selection.insert("residentKey".to_owned(), json!("required"));
            selection.insert("requireResidentKey".to_owned(), json!(true));
        }
        Ok((options, state))
    }

    /// The passkey, when the answer fits what was asked.
    pub fn read_new(
        &self,
        answer: &RegisterPublicKeyCredential,
        state: &PasskeyRegistration,
        name: String,
    ) -> Result<NewPasskey, Problem> {
        let made = self.0.finish_passkey_registration(answer, state);
        let passkey = made.map_err(|error| {
            tracing::info!("a new passkey was refused: {error:?}");
            Problem::PasskeyNotMade
        })?;
        Ok(NewPasskey {
            credential_id: passkey.cred_id().to_vec(),
            credential: serde_json::to_string(&passkey).map_err(Problem::failed)?,
            name,
        })
    }

    /// Asks for any passkey of this installation, which the person picks in their browser's window.
    pub fn ask(&self) -> Result<Asked<DiscoverableAuthentication>, Problem> {
        let started = self.0.start_discoverable_authentication();
        let (options, state) = started.map_err(Problem::failed)?;
        Ok((public_key(options)?, state))
    }

    /// Checks an answer against what is known of the passkey, and gives what is known of it now.
    /// None when it does not fit, or nobody has it.
    pub fn check(
        &self,
        answer: &PublicKeyCredential,
        state: DiscoverableAuthentication,
        known: Option<&str>,
    ) -> Result<Option<String>, Problem> {
        let mut passkey = match known {
            Some(known) => serde_json::from_str(known).map_err(Problem::failed)?,
            None => nobodys(&answer.raw_id)?,
        };
        let checked = self
            .0
            .finish_discoverable_authentication_v2(answer, state, &passkey);
        match checked {
            Ok(result) if known.is_some() => {
                passkey.update_credential(&result);
                let known = serde_json::to_string(&passkey);
                known.map(Some).map_err(Problem::failed)
            }
            Ok(_) => Ok(None),
            Err(error) => {
                // The kind of fault, which holds nothing of what was sent.
                tracing::info!("a passkey was refused: {error:?}");
                Ok(None)
            }
        }
    }
}

/// The part of the library's options that the browser is given.
fn public_key(options: impl serde::Serialize) -> Result<Value, Problem> {
    let mut options = serde_json::to_value(options).map_err(Problem::failed)?;
    Ok(options
        .get_mut("publicKey")
        .map(Value::take)
        .unwrap_or_default())
}

/// [`NOBODYS`] under the id that was presented, without which the check would end before the
/// signature.
fn nobodys(presented: &[u8]) -> Result<Passkey, Problem> {
    let mut passkey: Value = serde_json::from_str(NOBODYS).map_err(Problem::failed)?;
    if let Some(cred) = passkey.get_mut("cred").and_then(Value::as_object_mut) {
        let id = URL_SAFE_NO_PAD.encode(presented);
        cred.insert("cred_id".to_owned(), json!(id));
    }
    serde_json::from_value(passkey).map_err(Problem::failed)
}
