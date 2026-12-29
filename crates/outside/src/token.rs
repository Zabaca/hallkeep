//! What an ID token has to say before it says who somebody is (OpenID Connect Core, 3.1.3.7).

use hallkeep_core::has_marks;
use hallkeep_keys::token_half_hash;
use serde_json::Value;
use time::OffsetDateTime;

use crate::json::Object;
use crate::said::{How, LONGEST_SUBJECT, MOST_METHODS, Outsider, claimed};
use crate::{Begun, CLOCKS_APART, Fault, Login};

/// Who it was, when and how they signed in there, if all of it is right. The signature was checked.
pub(crate) fn judge(
    claims: &Object,
    login: &Login,
    begun: &Begun,
    access_token: &str,
    now: OffsetDateTime,
) -> Result<(Outsider, How, Option<OffsetDateTime>), Fault> {
    if !claims.text("iss").is_some_and(|iss| login.is_issuer(iss)) {
        return Err(Fault::AnotherName);
    }
    is_for(claims, login.client_id())?;
    if claims.text("nonce") != Some(begun.nonce.as_str()) {
        return Err(Fault::AnotherSignIn);
    }
    // Many leave it out, since the code was exchanged with them directly.
    let half = claims.get("at_hash").map(Value::as_str);
    if half.is_some_and(|half| half != Some(&token_half_hash(access_token))) {
        return Err(Fault::AnotherSignIn);
    }
    in_time(claims, now)?;

    let signed_in_at = second(claims, "auth_time")?;
    if signed_in_at.is_some_and(|at| at > now + CLOCKS_APART) {
        return Err(Fault::WrongTime);
    }
    if let Some(ago) = begun.asked.no_longer_ago {
        let at = signed_in_at.ok_or(Fault::NoTime)?;
        // Whoever has done so since they were sent there took as long as it takes them.
        let is_since = at >= begun.at - CLOCKS_APART;
        if !is_since && now - at > ago.saturating_add(CLOCKS_APART) {
            return Err(Fault::NotAsAsked);
        }
    }
    let ways = &begun.asked.in_one_of;
    let level = claims.text("acr");
    if !ways.is_empty() && !level.is_some_and(|acr| ways.iter().any(|way| way == acr)) {
        return Err(Fault::NotAsAsked);
    }
    if let Some(only) = &login.only
        && claims.text(&only.claim) != Some(&only.is)
    {
        return Err(Fault::NotForThisAccount);
    }
    let methods = claims.list("amr").unwrap_or_default().iter();
    let how = How {
        level: level.and_then(claimed),
        methods: methods
            .filter_map(Value::as_str)
            .filter_map(claimed)
            .take(MOST_METHODS)
            .collect(),
    };
    let who = Outsider {
        issuer: login.issuer().to_owned(),
        subject: subject(claims)?,
    };
    Ok((who, how, signed_in_at))
}

/// Their id for somebody, as it came: nothing is trimmed and no letter made small. One with something in it
/// that nobody sees would look like another's to an admin, and the standard has plain letters alone.
pub(crate) fn subject(claims: &Object) -> Result<String, Fault> {
    let subject = claims.text("sub").ok_or(Fault::Nobody)?;
    let breaks = |one: char| one.is_control() || matches!(one, '\u{2028}' | '\u{2029}');
    let fits = (1..=LONGEST_SUBJECT).contains(&subject.len())
        && !has_marks(subject)
        && !subject.chars().any(breaks);
    fits.then(|| subject.to_owned()).ok_or(Fault::Nobody)
}

/// For us alone, or for several of whom we are the one that asked (`azp`), as some servers write it. One
/// that somebody else asked for is not ours, also when we are the only one that it is for.
fn is_for(claims: &Object, us: &str) -> Result<(), Fault> {
    let asked_by_us = claims.get("azp").map(|azp| azp.as_str() == Some(us));
    let is_ours = match claims.get("aud") {
        Some(Value::String(aud)) => aud == us && asked_by_us != Some(false),
        Some(Value::Array(all)) => {
            let ours = all.iter().filter(|aud| aud.as_str() == Some(us)).count();
            let alone = ours == all.len();
            ours > 0 && asked_by_us.unwrap_or(alone)
        }
        _ => false,
    };
    is_ours.then_some(()).ok_or(Fault::ForAnother)
}

/// It may say that it is from before the sign-in began: Microsoft dates its tokens five minutes back. That it
/// was made for this sign-in is what the nonce shows.
fn in_time(claims: &Object, now: OffsetDateTime) -> Result<(), Fault> {
    let needed = |name| second(claims, name)?.ok_or(Fault::Unreadable);
    let (issued, ends) = (needed("iat")?, needed("exp")?);
    let from = second(claims, "nbf")?;
    let is_now = issued <= now + CLOCKS_APART
        && ends > now - CLOCKS_APART
        && from.is_none_or(|from| from <= now + CLOCKS_APART);
    is_now.then_some(()).ok_or(Fault::WrongTime)
}

/// A time as seconds since 1970, which may have a fraction. None where there is none.
fn second(claims: &Object, name: &str) -> Result<Option<OffsetDateTime>, Fault> {
    let Some(value) = claims.get(name) else {
        return Ok(None);
    };
    // A fraction of a second is cut off, and what is no second of a year that there is does not read.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "what does not fit becomes the largest there is"
    )]
    let whole = |fraction: f64| fraction as i64;
    let seconds = value.as_i64().or_else(|| value.as_f64().map(whole));
    let at = seconds.and_then(|at| OffsetDateTime::from_unix_timestamp(at).ok());
    at.map(Some).ok_or(Fault::Unreadable)
}
