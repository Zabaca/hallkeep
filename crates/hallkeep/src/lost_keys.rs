//! What to do when a signing key or the key ring is lost for good (refusal R77), for whoever runs Hallkeep. Both work
//! while `serve` does not start, and without `--yes` both only look.
//!
//! Nobody is asked who they are: whoever has the address of the database and the key ring has all that is in there.
//! What is guarded against is a mistake, above all a key ring that is merely the wrong file.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use hallkeep_cli::one_word;
use hallkeep_core::Acting;
use hallkeep_keys::{
    KeyRing, LibraryFailed, OpenError, Place, Purpose, RingCheck, Sealed, SigningKeyError, Totp,
};
use hallkeep_saml_sign_in::new_key;
use hallkeep_store::{
    Connected, Judged, LostSaml, LostSealed, SealedValue, SealedWhat, Store, TakeOut,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::task::spawn_blocking;

use crate::config::{DatabaseSetting, KeyRingSetting};
use crate::ending::coded;
use crate::keys::{read_one, read_past};

/// Takes the place of an app's token that is lost. No app gave it, and none takes it.
const NO_TOKEN: &[u8] = b"lost-with-its-ring-key";

/// `marks` gets the check values that open.
fn judge(
    ring: &KeyRing,
    marks: &RefCell<Vec<Sealed>>,
    value: &SealedValue,
) -> Result<Judged, LibraryFailed> {
    let sealed = Sealed::from_bytes(value.sealed.clone());
    let place = place_of(value);
    let opened = match &place {
        Some(place) => ring.open(place, &sealed).map(drop),
        None => ring.open_check(&sealed),
    };
    Ok(match opened {
        Ok(()) => {
            if place.is_none() {
                marks.borrow_mut().push(sealed);
            }
            Judged::Opens
        }
        Err(OpenError::Damaged) => Judged::Other,
        Err(OpenError::MissingKey { missing }) => {
            let instead = match (value.what, &place) {
                (SealedWhat::SecondStep | SealedWhat::SecondStepBegun, Some(place)) => {
                    ring.seal(place, Totp::new()?.expose())?
                }
                (SealedWhat::AppToken, Some(place)) => ring.seal(place, NO_TOKEN)?,
                _ => Sealed::from_bytes(Vec::new()),
            };
            Judged::Lost {
                ring_key: missing,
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
        SealedWhat::SecondStep | SealedWhat::SecondStepBegun => Purpose::SecondStep,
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

/// Also gives the marks that open.
async fn go_through(
    store: &Store,
    ring: &KeyRing,
    change: Option<&TakeOut>,
) -> Result<(LostSealed, Vec<Sealed>), String> {
    let marks = RefCell::default();
    let found = store.lost_sealed(|value| judge(ring, &marks, value), change);
    let found = found.await.map_err(coded)?.map_err(library)?;
    Ok((found, marks.into_inner()))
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
    let (found, marks) = go_through(&store, &ring, None).await?;
    if found.missing.is_empty() {
        if json {
            return Ok(format!("{:#}", as_json(&found, false)));
        }
        return Ok(format!(
            "No ring key is missing: this key ring has every one that this database was used with. Nothing was changed.{}",
            left(&found)
        ));
    }
    if !is_sure {
        let command = command(&found, key_ring);
        if json {
            return Err(not_sure(
                as_json(&found, false),
                "Ring keys that this database was used with are not in this key ring.",
                &format!("{} {command}", last_look(&found)),
            ));
        }
        return Err(format!(
            "{}{}\n\n{}{}\n\nNothing was changed.\n\n{} {command} [not_sure]",
            whether_it_is_the_wrong_one(&ring, &found),
            at_work(&found.connected),
            what_stops(&found),
            left(&found),
            last_look(&found)
        ));
    }
    let named: BTreeSet<_> = named.iter().cloned().collect();
    if named != found.missing {
        // They are not told here, or the next yes would be given without a look at what it costs.
        return Err("The ring keys that you named are not the ones that are missing in this key ring. Nothing was changed. Give the same command without them and without --yes: it says which are missing, and what it costs to go on without them. [ring_key_not_named]".to_owned());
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
    let check = ring.verify(&marks);
    let check = match check.map_err(|error| format!("{error} [{}]", error.code()))? {
        RingCheck::Known => None,
        RingCheck::Store(check) => Some(check.as_bytes().to_vec()),
    };
    let change = TakeOut {
        ring_keys: named,
        check,
        saml,
        now,
    };
    let (done, _) = go_through(&store, &ring, Some(&change)).await?;
    if !done.connected.is_empty() {
        return Err(format!(
            "Nothing was changed.{} [database_in_use]",
            at_work(&done.connected)
        ));
    }
    if done.is_outdated {
        return Err("Something else was sealed in this database since this command began, so nothing was changed. Stop whatever writes to it and look again. [changed_meanwhile]".to_owned());
    }
    if json {
        return Ok(format!("{:#}", as_json(&done, true)));
    }
    Ok(format!(
        "Done. Hallkeep needs nothing any more that was sealed with {}, and the audit log says so. The database belongs to the key ring that you gave, and every copy of Hallkeep needs that one: copy it to a safe place that is not the database or its backups, and then start Hallkeep.\n\n{}{}",
        names(&done.missing),
        what_stops(&done),
        left(&done)
    ))
}

fn names(missing: &BTreeSet<String>) -> String {
    missing.iter().cloned().collect::<Vec<_>>().join(", ")
}

/// What is to be given, with the same key ring as now.
fn command(found: &LostSealed, key_ring: &KeyRingSetting) -> String {
    let missing = found.missing.iter().cloned().collect::<Vec<_>>().join(" ");
    let Some(file) = key_ring.file() else {
        return format!("\"hallkeep key-ring lost {missing} --yes\".");
    };
    match file.to_str().and_then(one_word) {
        Some(file) => format!("\"hallkeep key-ring lost {missing} --yes --key-ring-file {file}\"."),
        None => format!(
            "\"hallkeep key-ring lost {missing} --yes\", with the same --key-ring-file as now."
        ),
    }
}

/// Right beside the command, for whoever reads nothing else.
fn last_look(found: &LostSealed) -> String {
    format!(
        "Before you say yes: if a line with {} still exists anywhere, it opens all of this, and nothing has to go. Look in the place where the key ring was copied to, in the settings of every copy of Hallkeep, also one that is stopped, and in the backups of their machines. After a yes only a backup of the database has what is taken out. If the line is nowhere, stop every copy of Hallkeep, make that backup, and say:",
        prefixed(&found.missing)
    )
}

fn prefixed(missing: &BTreeSet<String>) -> String {
    let lines = missing.iter().map(|name| format!("hk_ring_{name}"));
    lines.collect::<Vec<_>>().join(" or ")
}

fn is_name(text: &str) -> bool {
    text.len() == 16
        && text
            .bytes()
            .all(|one| matches!(one, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whoever gave the wrong file notices it here or nowhere.
fn whether_it_is_the_wrong_one(ring: &KeyRing, found: &LostSealed) -> String {
    let lost: u32 = found.lost.values().sum();
    let missing = prefixed(&found.missing);
    if found.opens == 0 {
        return format!(
            "Nothing in this database opens with this key ring, of {lost} secrets. That is so when the right one is lost, and just the same when this is the wrong file or the wrong database. This one has {}. The right one has a line that begins with {missing}, and with it nothing is lost.",
            ring.names().join(", ")
        );
    }
    format!(
        "{lost} secrets in this database do not open with this key ring, and {} do: a line is missing in it, which begins with {missing}. With that nothing is lost.",
        found.opens
    )
}

/// A copy that runs can be the last place where the right key ring is.
fn at_work(connected: &[Connected]) -> String {
    if connected.is_empty() {
        return String::new();
    }
    let who = connected.iter().map(|one| {
        let address = one.address.as_ref();
        let address = address.map_or(String::new(), |address| format!(" from {address}"));
        let since = one.since.and_then(|at| at.replace_nanosecond(0).ok());
        let since = since.and_then(|at| at.format(&Rfc3339).ok());
        let since = since.map_or(String::new(), |since| format!(" since {since}"));
        format!("{}{address}{since}", one.name)
    });
    format!(
        " Something else is connected to this database now: {}. If that is a Hallkeep, do not stop it yet: it has the right key ring, or it would not have started. Get that out of it first. Where it was given HALLKEEP_KEY_RING_FILE, copy that file from its machine or container. Where it was given HALLKEEP_KEY_RING, it is in the environment that it was started with. docs/signing-key.md says how, under \"The key ring of a copy that runs\". Only when it is in neither, stop every copy, and whatever keeps connections open for it, such as a connection pooler.",
        who.collect::<Vec<_>>().join("; ")
    )
}

/// What does not open though its ring key is there.
fn left(found: &LostSealed) -> String {
    let others: u32 = found.others.values().sum();
    if others == 0 {
        return String::new();
    }
    let mut said = format!(
        "\n\n{others} more do not open although their ring key is there: somebody changed them, or a later version of Hallkeep wrote them. They stay as they are."
    );
    for (what, count) in &found.others {
        said.push_str(&match what {
            SealedWhat::SigningKey => format!("\n- Signing keys: {count}. \"hallkeep signing-key new\" takes those out."),
            SealedWhat::SamlKey => format!("\n- Keys for SAML: {count}. \"hallkeep saml show\" says which, and docs/signing-key.md how to go on."),
            what => format!("\n- {}: {count}.", what.name()),
        });
    }
    said
}

/// So many of a kind are named, and the rest is counted.
const NAMED: usize = 20;

/// Where somebody has to enter something again.
fn where_it_is(found: &LostSealed, what: SealedWhat) -> String {
    let all: Vec<_> = found.things.iter().filter(|one| one.what == what).collect();
    let named = all.iter().take(NAMED).map(|one| {
        let (name, title) = &one.organization;
        let organization = format!("{title} ({name})");
        match &one.title {
            Some(title) => format!("{title} of {organization}"),
            None => organization,
        }
    });
    let mut said = named.collect::<Vec<_>>().join(", ");
    if all.len() > NAMED {
        said.push_str(&format!(", and {} more", all.len() - NAMED));
    }
    said
}

/// What nobody can do any more, or what somebody has to do again, for each kind that is lost.
fn what_stops(found: &LostSealed) -> String {
    let mut lines = vec!["What stops, and what makes it go again:".to_owned()];
    for (what, count) in &found.lost {
        let places = || where_it_is(found, *what);
        let line = match what {
            SealedWhat::RingCheck | SealedWhat::SamlKey => continue,
            SealedWhat::SigningKey => SIGNED.to_owned(),
            SealedWhat::SecondStep => format!(
                "Authenticator apps of people: {count}. Their digits are not taken any more. Whoever has one signs in with a passkey or with a recovery code, and sets it up again. Nobody is let in with a password alone instead. For whoever has neither, an admin starts a recovery, and \"hallkeep recover-owner\" makes a link for an owner."
            ),
            SealedWhat::SecondStepBegun => format!(
                "Authenticator apps that somebody was only setting up: {count}. They begin again."
            ),
            SealedWhat::Letter => format!(
                "Letters that wait to be sent: {count}. They are not sent. Invitations and recoveries among them have to be sent again."
            ),
            SealedWhat::EmailCode => format!(
                "Codes that were just sent by email: {count}. They do not work, and whoever waits with one asks for another."
            ),
            SealedWhat::MailPassword => format!(
                "Mail servers of organizations: {count}. They lose their login and password, and no letter goes out there until an admin enters both again: {}.",
                places()
            ),
            SealedWhat::Approval => format!(
                "Requests of agents that wait for a person's yes: {count}. They cannot be answered, and the agent has to ask again."
            ),
            SealedWhat::AppToken => format!(
                "Apps in which Hallkeep looks after the accounts: {count}. Until an admin enters a new token for each, nobody gets an account there, and nobody who leaves loses theirs: {}.",
                places()
            ),
            SealedWhat::OutsideSecret => format!(
                "Outside logins: {count}. Nobody signs in by them until an admin enters their secret again: {}. An owner who has no other way gets a link with \"hallkeep recover-owner\".",
                places()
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

/// What was found, with what every error has.
fn not_sure(mut found: Value, detail: &str, fix: &str) -> String {
    if let Some(found) = found.as_object_mut() {
        for (name, said) in [("code", "not_sure"), ("detail", detail), ("fix", fix)] {
            found.insert(name.to_owned(), json!(said));
        }
    }
    format!("{found:#} [not_sure]")
}

/// The same whether it was done or not.
fn as_json(found: &LostSealed, is_done: bool) -> Value {
    let counts = |all: &BTreeMap<SealedWhat, u32>| {
        let all = all
            .iter()
            .map(|(what, count)| (what.name().to_owned(), json!(count)));
        all.collect::<serde_json::Map<_, _>>()
    };
    let things = found.things.iter().map(|one| {
        json!({ "kind": one.what.name(), "organization": one.organization.0, "title": one.title })
    });
    let saml = found.saml.iter().map(|one| {
        json!({ "organization": one.name, "new_certificate": one.needs_new, "apps": one.apps })
    });
    let connected = found.connected.iter().map(|one| {
        let since = one.since.and_then(|at| at.format(&Rfc3339).ok());
        json!({ "name": one.name, "address": one.address, "since": since })
    });
    json!({
        "done": is_done,
        "ring_keys": found.missing,
        "lost": counts(&found.lost),
        "to_enter_again": things.collect::<Vec<_>>(),
        "saml": saml.collect::<Vec<_>>(),
        "opens": found.opens,
        "others": counts(&found.others),
        "connected": connected.collect::<Vec<_>>(),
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
    let as_json = |is_done| json!({ "done": is_done, "do_not_open": count, "still_signs": signs });
    if count == 0 {
        if json {
            return Ok(format!("{:#}", as_json(false)));
        }
        return Ok("Every signing key that there is opens, so nothing was changed. Hallkeep makes a new one by itself every three months, and one at once when there is none.".to_owned());
    }
    let stops = if signs {
        "The one that signs now opens and goes on. What was signed with the others is not taken any more."
    } else {
        SIGNED
    };
    if !is_sure && json {
        return Err(not_sure(
            as_json(false),
            "There are signing keys that do not open though their ring key is there.",
            &format!(
                "Restore their rows from a backup if you can. Otherwise make one and say \"hallkeep signing-key new --yes\". {stops}"
            ),
        ));
    }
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
        return Ok(format!("{:#}", as_json(true)));
    }
    Ok(format!(
        "Done. Signing keys that were taken out: {count}. The audit log says so. {stops} A Hallkeep that runs finds out within the hour: restart each copy, and it does at once."
    ))
}
