//! What to do when a signing key or the key ring is lost for good (refusal R77), for whoever runs Hallkeep. Both work
//! while `serve` does not start, and without `--yes` both only look.
//!
//! Nobody is asked who they are: whoever has the address of the database and the key ring has all that is in there.
//! What is guarded against is a mistake, above all a key ring that is merely the wrong file.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use hallkeep_core::Acting;
use hallkeep_keys::{
    KeyRing, LibraryFailed, OpenError, Place, Purpose, RingCheck, Sealed, SigningKeyError, Totp,
};
use hallkeep_saml_sign_in::new_key;
use hallkeep_store::{Judged, LostSaml, LostSealed, SealedValue, SealedWhat, Store, TakeOut};
use serde_json::json;
use time::OffsetDateTime;
use tokio::task::spawn_blocking;

use crate::config::{DatabaseSetting, KeyRingSetting};
use crate::ending::coded;
use crate::keys::{read_one, read_past};

/// Takes the place of an app's token that is lost. No app gave it, and none takes it.
const NO_TOKEN: &[u8] = b"lost-with-its-ring-key";

/// What came of trying everything, beside the counts.
#[derive(Default)]
struct Tried {
    /// The ring keys that something was sealed with and that are not in the key ring.
    missing: BTreeSet<String>,
    /// The check values that open.
    checks: Vec<Sealed>,
}

fn judge(
    ring: &KeyRing,
    tried: &RefCell<Tried>,
    value: &SealedValue,
) -> Result<Judged, LibraryFailed> {
    let sealed = Sealed::from_bytes(value.sealed.clone());
    let place = place_of(value);
    let opened = match &place {
        Some(place) => ring.open(place, &sealed).map(drop),
        None => ring.open_check(&sealed),
    };
    let mut tried = tried.borrow_mut();
    Ok(match opened {
        Ok(()) => {
            if place.is_none() {
                tried.checks.push(sealed);
            }
            Judged::Opens
        }
        Err(OpenError::Damaged) => Judged::Other,
        Err(OpenError::MissingKey { missing }) => {
            tried.missing.insert(missing);
            let instead = match (value.what, &place) {
                (SealedWhat::SecondStep, Some(place)) => ring.seal(place, Totp::new()?.expose())?,
                (SealedWhat::AppToken, Some(place)) => ring.seal(place, NO_TOKEN)?,
                _ => Sealed::from_bytes(Vec::new()),
            };
            Judged::Lost {
                instead: instead.as_bytes().to_vec(),
            }
        }
    })
}

/// None for the check value of a ring key, which belongs to no row.
fn place_of(value: &SealedValue) -> Option<Place> {
    let purpose = match value.what {
        SealedWhat::RingCheck => return None,
        SealedWhat::SigningKey => Purpose::SigningKey,
        SealedWhat::SecondStep => Purpose::SecondStep,
        SealedWhat::Letter => Purpose::Job,
        SealedWhat::EmailCode => Purpose::EmailCode,
        SealedWhat::MailPassword => Purpose::MailPassword,
        SealedWhat::Approval => Purpose::Approval,
        SealedWhat::SamlKey => Purpose::SamlKey,
        SealedWhat::AppToken => Purpose::AppToken,
        SealedWhat::OutsideSecret => Purpose::OutsideSecret,
        SealedWhat::OutsideBegun => Purpose::OutsideBegun,
    };
    Some(Place {
        purpose,
        owner: value.owner,
        row: value.row,
    })
}

async fn open(database: &DatabaseSetting) -> Result<Store, String> {
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let opened = Store::open_as_it_is(&url).await;
    opened.map_err(|error| format!("{error} [{}]", error.code()))
}

fn library(error: LibraryFailed) -> String {
    format!("{error} [{}]", error.code())
}

async fn go_through(
    store: &Store,
    ring: &KeyRing,
    change: Option<&TakeOut>,
) -> Result<(LostSealed, Tried), String> {
    let tried = RefCell::default();
    let found = store.lost_sealed(|value| judge(ring, &tried, value), change);
    let found = found.await.map_err(coded)?.map_err(library)?;
    Ok((found, tried.into_inner()))
}

/// Takes out what was sealed with the ring keys that are lost.
pub async fn ring_lost(
    database: &DatabaseSetting,
    key_ring: &KeyRingSetting,
    named: &[String],
    is_sure: bool,
    json: bool,
) -> Result<String, String> {
    // Not repeated: somebody can have given the whole line, which is the key itself.
    if named.iter().any(|name| !is_name(name)) {
        return Err("A ring key is named by the 16 letters and digits that follow hk_ring_ in its line, and never by the whole line, which is the key itself. Nothing was changed. [value_wrong]".to_owned());
    }
    let ring = Arc::new(key_ring.for_a_command()?);
    let store = open(database).await?;
    let (found, tried) = go_through(&store, &ring, None).await?;
    let others = left(found.others);
    if tried.missing.is_empty() {
        return Ok(format!(
            "No ring key is missing: this key ring has every one that this database was used with. Nothing was changed.{others}"
        ));
    }
    let missing = tried.missing.iter().cloned().collect::<Vec<_>>();
    if !is_sure {
        return Err(format!(
            "{}{}\n\n{}{others}\n\nNothing was changed. Only if that is lost for good, stop every copy of Hallkeep, make a backup of the database, and say so: \"hallkeep key-ring lost {} --yes\". [not_sure]",
            whether_it_is_the_wrong_one(&ring, &found, &missing),
            serving(&found),
            what_stops(&found),
            missing.join(" ")
        ));
    }
    let named: BTreeSet<_> = named.iter().cloned().collect();
    if named != tried.missing {
        return Err(format!(
            "What is lost has to be named, so that nothing goes that you do not mean. Not in this key ring, and used with this database: {}. Look first, with the same command without --yes. Nothing was changed. [ring_key_not_named]",
            missing.join(", ")
        ));
    }
    let now = OffsetDateTime::now_utc();
    let mut saml = HashMap::new();
    for one in found.saml.iter().filter(|one| one.needs_new) {
        let (ring, id) = (ring.clone(), one.organization);
        let made = spawn_blocking(move || new_key(&ring, id, now)).await;
        let made = made.map_err(|_| library(LibraryFailed))?;
        let made = made.map_err(|error| format!("{error} [{}]", error.code()))?;
        saml.insert(id.as_uuid(), (Acting::operator(id), made));
    }
    let check = ring.verify(&tried.checks);
    let check = match check.map_err(|error| format!("{error} [{}]", error.code()))? {
        RingCheck::Known => None,
        RingCheck::Store(check) => Some(check.as_bytes().to_vec()),
    };
    let change = TakeOut {
        ring_keys: missing.clone(),
        check,
        saml,
        now,
    };
    let (done, again) = go_through(&store, &ring, Some(&change)).await?;
    if done.serving > 0 {
        return Err(format!(
            "Nothing was changed.{} [hallkeep_serves]",
            serving(&done)
        ));
    }
    if done.is_outdated || again.missing != tried.missing {
        return Err("Something else was sealed in this database in this moment, so nothing was changed. Stop every copy of Hallkeep and look again. [changed_meanwhile]".to_owned());
    }
    if json {
        return Ok(format!("{:#}", as_json(&done, &missing)));
    }
    Ok(format!(
        "Done. Nothing is left in this database that was sealed with {}, and the audit log says so. It belongs to the key ring that you gave, and every copy of Hallkeep needs that one: copy it to a safe place that is not the database or its backups, and then start Hallkeep.\n\n{}{others}",
        missing.join(", "),
        what_stops(&done)
    ))
}

fn is_name(text: &str) -> bool {
    text.len() == 16
        && text
            .bytes()
            .all(|one| matches!(one, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whoever gave the wrong file notices it here or nowhere.
fn whether_it_is_the_wrong_one(ring: &KeyRing, found: &LostSealed, missing: &[String]) -> String {
    let lost: u32 = found.lost.values().sum();
    let lines = missing.iter().map(|name| format!("hk_ring_{name}"));
    let lines = lines.collect::<Vec<_>>().join(", or with ");
    let looks = format!(
        "Look for the right one before anything else: it has a line that begins with {lines}. It is where the copy of the key ring was put when it was made, in the settings of every copy of Hallkeep, and in the backups of their machines. With it nothing is lost."
    );
    if found.opens == 0 {
        return format!(
            "Nothing in this database opens with this key ring, of {lost} secrets. That is so when the right one is lost, and just the same when this is the wrong file or the wrong database. This one has {}.\n\n{looks}",
            ring.names().join(", ")
        );
    }
    format!(
        "{lost} secrets in this database do not open with this key ring, and {} do: a line is missing in it.\n\n{looks}",
        found.opens
    )
}

fn serving(found: &LostSealed) -> String {
    if found.serving == 0 {
        return String::new();
    }
    " A Hallkeep is at work on this database now. It has the right key ring, or it would not have started, so look at the file that its HALLKEEP_KEY_RING_FILE names. If that is gone too, stop every copy, and then do this.".to_owned()
}

fn left(others: usize) -> String {
    match others {
        0 => String::new(),
        others => format!(
            "\n\n{others} more do not open although their ring key is there: somebody changed them, or a later version of Hallkeep wrote them. They stay as they are."
        ),
    }
}

/// What nobody can do any more, or what somebody has to do again, for each kind that is lost.
fn what_stops(found: &LostSealed) -> String {
    let mut lines = vec!["What stops, and what makes it go again:".to_owned()];
    for (what, count) in &found.lost {
        let line = match what {
            SealedWhat::RingCheck | SealedWhat::SamlKey => continue,
            SealedWhat::SigningKey => SIGNED.to_owned(),
            SealedWhat::SecondStep => format!(
                "Authenticator apps of people: {count}. Their digits are not taken any more. Whoever has one signs in with a passkey or with a recovery code, and sets it up again. Nobody is let in with a password alone instead. For whoever has neither, an admin starts a recovery, and \"hallkeep recover-owner\" makes a link for an owner."
            ),
            SealedWhat::Letter => format!(
                "Letters that wait to be sent: {count}. They are not sent. Invitations and recoveries among them have to be sent again."
            ),
            SealedWhat::EmailCode => format!(
                "Codes that were just sent by email: {count}. They do not work, and whoever waits with one asks for another."
            ),
            SealedWhat::MailPassword => format!(
                "Mail servers of organizations: {count}. They lose their login and password, and no letter goes out there until an admin enters both again."
            ),
            SealedWhat::Approval => format!(
                "Requests of agents that wait for a person's yes: {count}. They cannot be answered, and the agent has to ask again."
            ),
            SealedWhat::AppToken => format!(
                "Apps in which Hallkeep looks after the accounts: {count}. Until an admin enters a new token for each, nobody gets an account there, and nobody who leaves loses theirs."
            ),
            SealedWhat::OutsideSecret => format!(
                "Outside logins: {count}. Nobody signs in by them until an admin enters their secret again. An owner who has no other way gets a link with \"hallkeep recover-owner\"."
            ),
            SealedWhat::OutsideBegun => format!(
                "People who are signing in by an outside login just now: {count}. They begin again."
            ),
        };
        lines.push(format!("- {line}"));
    }
    lines.extend(found.saml.iter().map(saml_line));
    lines.push("Passwords, passkeys, recovery codes, sessions, the secrets of apps and the keys of agents need no key ring, and go on.".to_owned());
    lines.join("\n")
}

const SIGNED: &str = "Apps with OpenID Connect: whatever Hallkeep has signed for them so far is not taken any more, so people may have to sign in to them again. A new signing key is made when Hallkeep starts. Most apps fetch it as soon as they meet it. One that keeps a copy lets nobody in until it reads it, such as after a restart.";

fn saml_line(one: &LostSaml) -> String {
    let (title, name) = (&one.title, &one.name);
    let which = if one.needs_new {
        "gets a new certificate for SAML"
    } else {
        "signs with its other certificate for SAML"
    };
    if one.apps.is_empty() {
        return format!(
            "- {title} ({name}) {which}. No app is answered with another one than before."
        );
    }
    format!(
        "- {title} ({name}) {which}. Nobody signs in to these apps until somebody puts that one into the settings of each: {}. It stands in the console under Settings, \"The certificate that apps trust\", and \"hallkeep saml show\" prints it.",
        one.apps.join(", ")
    )
}

fn as_json(done: &LostSealed, missing: &[String]) -> serde_json::Value {
    let lost = done
        .lost
        .iter()
        .map(|(what, count)| (what.name().to_owned(), json!(count)));
    let saml = done.saml.iter().map(|one| {
        json!({ "organization": one.name, "new_certificate": one.needs_new, "apps": one.apps })
    });
    json!({
        "ring_keys": missing,
        "lost": lost.collect::<serde_json::Map<_, _>>(),
        "saml": saml.collect::<Vec<_>>(),
        "opens": done.opens,
        "others": done.others,
    })
}

/// Takes out the signing keys that do not open, so that Hallkeep makes another. The key ring has to be the right one.
pub async fn signing_key_new(
    database: &DatabaseSetting,
    key_ring: &KeyRingSetting,
    is_sure: bool,
    json: bool,
) -> Result<String, String> {
    let ring = key_ring.for_a_command()?;
    let store = open(database).await?;
    let verified = store.check_key_ring(|checks| {
        let checks: Vec<_> = checks.iter().cloned().map(Sealed::from_bytes).collect();
        // Whether there is one to store is for `serve`.
        ring.verify(&checks).map(|_| None)
    });
    let verified = verified.await.map_err(coded)?;
    verified.map_err(|error| format!("{error} Nothing was changed. [{}]", error.code()))?;

    let (mut past, mut unfit, mut signs) = (Vec::new(), Vec::new(), false);
    for issuer in store.issuers().await.map_err(coded)? {
        for row in store.signing_keys(issuer).await.map_err(coded)? {
            match read_one(&row).map(|key| key.opens(&ring)) {
                Some(Ok(())) => signs |= row.state == "active",
                Some(Err(SigningKeyError::Closed {
                    source: OpenError::MissingKey { .. },
                    ..
                })) => past.push(row.id),
                _ => unfit.push(row.id),
            }
        }
        let known = store.past_signing_keys(issuer).await.map_err(coded)?;
        unfit.extend(
            known
                .iter()
                .filter(|row| read_past(row).is_err())
                .map(|row| row.id),
        );
    }
    let count = past.len() + unfit.len();
    if count == 0 {
        return Ok("Every signing key that there is opens, so nothing was changed. Hallkeep makes a new one by itself every three months, and one at once when there is none.".to_owned());
    }
    let stops = if signs {
        "The one that signs now opens and goes on. What was signed with the others is not taken any more."
    } else {
        SIGNED
    };
    if !is_sure {
        return Err(format!(
            "Signing keys that do not open: {count}. Their ring key is there, so their rows were changed. Find out who can write to the database, and restore the rows from a backup if you can: then nothing stops.\n\nWithout that, they are taken out. {stops}\n\nNothing was changed. If you want that, make a backup of the database and say \"hallkeep signing-key new --yes\". [not_sure]"
        ));
    }
    let done = store.take_out_signing_keys(&past, &unfit).await;
    if !done.map_err(coded)? {
        return Err("The signing keys were changed in this moment, so nothing was done. Look again. [changed_meanwhile]".to_owned());
    }
    if json {
        return Ok(format!(
            "{:#}",
            json!({ "taken_out": count, "still_signs": signs })
        ));
    }
    Ok(format!(
        "Done. Signing keys that were taken out: {count}. The audit log says so. {stops} A Hallkeep that runs finds out within the hour: restart each copy, and it does at once."
    ))
}
