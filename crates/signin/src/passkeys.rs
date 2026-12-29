//! Making and checking passkeys. The library does both (ADR 0004); this decides what a browser is
//! asked for, and that someone without a passkey here is checked like someone with one.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{NewPasskey, PersonId};
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use url::Url;
use webauthn_rs::prelude::{
    AuthenticationResult, DiscoverableAuthentication, Passkey, PasskeyRegistration,
    PublicKeyCredential, RegisterPublicKeyCredential, WebauthnError, WebauthnResult,
};
use webauthn_rs::{Webauthn, WebauthnBuilder};

use crate::problem::Problem;

/// A passkey whose private key nobody has. What is presented by nobody we know is held against it,
/// so that it takes as long as anyone's.
const NOBODYS: &str = include_str!("nobodys_passkey.json");

/// The most bytes that a passkey says of itself when it signs somebody in, of which it needs 37. Its
/// signature is not among them. The library reads all of each of these, whatever is in it, and what comes of
/// that can take many times its length (refusal R55).
const LONGEST_DATA: usize = 1024;
/// ...that a browser says beside it...
const LONGEST_BROWSER: usize = 4 * 1024;
/// ...and of a new passkey. Nobody is asked for a statement of its maker, and browsers mostly take it out. Should
/// one come all the same, it is no reason to turn somebody away: with that of Windows Hello, which has two
/// certificates, it was 4,416 bytes in all.
const LONGEST_NEW: usize = 8 * 1024;
/// How many new ones are read at once, since each may be so long.
const NEW_AT_ONCE: usize = 4;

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

    /// The passkey, when the answer fits what was asked. Goes by way of [`NewPasskeys`].
    fn read_new(
        &self,
        answer: &RegisterPublicKeyCredential,
        state: &PasskeyRegistration,
        name: String,
    ) -> Result<NewPasskey, Problem> {
        let said = &answer.response;
        if said.attestation_object.len() > LONGEST_NEW
            || said.client_data_json.len() > LONGEST_BROWSER
        {
            tracing::info!("a new passkey was refused: TooLong");
            return Err(Problem::PasskeyNotMade);
        }
        let made = self.0.finish_passkey_registration(answer, state);
        let passkey = made.map_err(|error| {
            tracing::info!("a new passkey was refused: {}", kind(&error));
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
    /// None when it does not fit, or nothing is known. Both take as long.
    pub fn check(
        &self,
        answer: &PublicKeyCredential,
        state: DiscoverableAuthentication,
        known: Option<&str>,
    ) -> Result<Option<String>, Problem> {
        let said = &answer.response;
        if said.authenticator_data.len() > LONGEST_DATA
            || said.client_data_json.len() > LONGEST_BROWSER
        {
            tracing::info!("a passkey was refused: TooLong");
            return Ok(None);
        }
        match self.verify(answer, state, known)? {
            (Some(mut passkey), Ok(result)) => {
                passkey.update_credential(&result);
                let known = serde_json::to_string(&passkey);
                known.map(Some).map_err(Problem::failed)
            }
            (_, Err(error)) => {
                tracing::info!("a passkey was refused: {}", kind(&error));
                Ok(None)
            }
            (None, Ok(_)) => Ok(None),
        }
    }

    /// Gives the passkey the answer was held against, unless that was [`NOBODYS`], and what the
    /// library says.
    ///
    /// The library refuses a passkey that says something else than before about whether it can be
    /// copied to other devices, and does so ahead of the signature, which is what takes time. So such
    /// an answer is held against nobody's passkey too, and that one says what the answer says.
    fn verify(
        &self,
        answer: &PublicKeyCredential,
        state: DiscoverableAuthentication,
        known: Option<&str>,
    ) -> Result<(Option<Passkey>, WebauthnResult<AuthenticationResult>), Problem> {
        let flags = answer.response.authenticator_data.get(FLAGS_AT);
        let can_be_copied = json!(flags.is_some_and(|flags| flags & CAN_BE_COPIED != 0));
        let known: Option<Value> = known
            .map(serde_json::from_str)
            .transpose()
            .map_err(Problem::failed)?;
        let known = known
            .filter(|known| known.pointer("/cred/backup_eligible") == Some(&can_be_copied))
            .map(serde_json::from_value)
            .transpose()
            .map_err(Problem::failed)?;
        let nobodys = nobodys(&answer.raw_id, can_be_copied)?;
        let held_against = known.as_ref().unwrap_or(&nobodys);
        let checked = self
            .0
            .finish_discoverable_authentication_v2(answer, state, held_against);
        Ok((known, checked))
    }
}

/// Where new passkeys are read, a few at a time.
#[derive(Clone)]
pub struct NewPasskeys(Arc<Semaphore>);

impl Default for NewPasskeys {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(NEW_AT_ONCE)))
    }
}

impl NewPasskeys {
    /// The passkey, when the answer fits what was asked.
    pub async fn read(
        &self,
        passkeys: &Passkeys,
        answer: &RegisterPublicKeyCredential,
        state: &PasskeyRegistration,
        name: String,
    ) -> Result<NewPasskey, Problem> {
        let _place = self.0.acquire().await.map_err(Problem::failed)?;
        passkeys.read_new(answer, state, name)
    }
}

/// The name of a fault, for the log. What the library puts beside some of the names can hold what a
/// stranger sent.
fn kind(error: &WebauthnError) -> String {
    let told = format!("{error:?}");
    told.chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

/// Where a passkey's answer has its flags, after the hash of the domain.
const FLAGS_AT: usize = 32;
/// The flag of a passkey that can be on several devices, as those of phones are.
const CAN_BE_COPIED: u8 = 8;

/// The part of the library's options that the browser is given.
fn public_key(options: impl serde::Serialize) -> Result<Value, Problem> {
    let mut options = serde_json::to_value(options).map_err(Problem::failed)?;
    Ok(options
        .get_mut("publicKey")
        .map(Value::take)
        .unwrap_or_default())
}

/// [`NOBODYS`] under the id that was presented and with the same flag, without which the check would
/// end before the signature.
fn nobodys(presented: &[u8], can_be_copied: Value) -> Result<Passkey, Problem> {
    let mut passkey: Value = serde_json::from_str(NOBODYS).map_err(Problem::failed)?;
    if let Some(cred) = passkey.get_mut("cred").and_then(Value::as_object_mut) {
        let id = URL_SAFE_NO_PAD.encode(presented);
        cred.insert("cred_id".to_owned(), json!(id));
        cred.insert("backup_eligible".to_owned(), can_be_copied);
    }
    serde_json::from_value(passkey).map_err(Problem::failed)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Refusal R13. Whatever is known of a passkey, and whatever it says of itself, only the
    /// signature can refuse it, so all of them take as long.
    #[test]
    fn every_passkey_is_checked_as_far_as_its_signature() {
        let passkeys = Passkeys::of("https://login.example.com", "login.example.com").unwrap();
        let known = |copied: bool| {
            let passkey = nobodys(&[7; 32], json!(copied)).unwrap();
            serde_json::to_string(&passkey).unwrap()
        };
        for flags in [1 | 4, 1 | 4 | CAN_BE_COPIED, 1 | 4 | CAN_BE_COPIED | 16] {
            let copied = flags & CAN_BE_COPIED != 0;
            for (known, is_held_against) in [
                (None, false),
                (Some(known(copied)), true),
                (Some(known(!copied)), false),
            ] {
                let (options, state) = passkeys.ask().unwrap();
                let client = json!({
                    "type": "webauthn.get",
                    "challenge": options["challenge"],
                    "origin": "https://login.example.com",
                });
                let mut data = DOMAIN_HASH.to_vec();
                data.extend([flags, 0, 0, 0, 1]);
                // Well formed, and wrong.
                let signature = [0x30, 6, 2, 1, 1, 2, 1, 1];
                let text = |bytes: &[u8]| URL_SAFE_NO_PAD.encode(bytes);
                let answer = serde_json::from_value(json!({
                    "id": text(&[7; 32]),
                    "rawId": text(&[7; 32]),
                    "type": "public-key",
                    "response": {
                        "authenticatorData": text(&data),
                        "clientDataJSON": text(client.to_string().as_bytes()),
                        "signature": text(&signature),
                    },
                }))
                .unwrap();
                let (held_against, checked) =
                    passkeys.verify(&answer, state, known.as_deref()).unwrap();
                assert_eq!(held_against.is_some(), is_held_against, "{flags} {known:?}");
                assert!(
                    matches!(checked, Err(WebauthnError::AuthenticationFailure)),
                    "{flags} {known:?} {checked:?}"
                );
            }
        }
    }

    /// Refusal R55.
    #[tokio::test]
    async fn new_passkeys_are_read_a_few_at_a_time() {
        let passkeys = Passkeys::of("https://login.example.com", "login.example.com").unwrap();
        let (_, state) = passkeys
            .ask_new(PersonId::new(), "Robin Vega", Vec::new())
            .unwrap();
        let answer = serde_json::from_value(json!({
            "id": "AAAA",
            "rawId": "AAAA",
            "type": "public-key",
            "response": { "attestationObject": "AAAA", "clientDataJSON": "AAAA" },
        }));
        let (answer, new) = (answer.unwrap(), NewPasskeys::default());
        let read = || new.read(&passkeys, &answer, &state, "It".to_owned());
        let places = u32::try_from(NEW_AT_ONCE).unwrap();
        let others = new.0.acquire_many(places).await.unwrap();
        let waits = tokio::time::timeout(Duration::from_millis(50), read()).await;
        assert!(waits.is_err());
        drop(others);
        assert!(matches!(read().await, Err(Problem::PasskeyNotMade)));
    }

    /// The SHA-256 of `login.example.com`.
    const DOMAIN_HASH: [u8; 32] = [
        0x0c, 0x6c, 0xa0, 0x83, 0x9c, 0x3a, 0x56, 0x83, 0x55, 0x78, 0x33, 0xf6, 0x18, 0xa2, 0x55,
        0x66, 0x65, 0xdf, 0x2a, 0x08, 0x89, 0x64, 0x78, 0x7d, 0x53, 0x85, 0x0b, 0x4a, 0xd4, 0xd3,
        0xbe, 0xdc,
    ];
}
