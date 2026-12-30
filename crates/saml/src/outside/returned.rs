//! What a browser brings back from the other server.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::one_line;
use time::{Duration, OffsetDateTime};

use crate::library::{Name, Read, TRANSIENT, is_address_format};
use crate::outside::{
    Begun, Claimed, Claims, Fault, LONGEST_CLAIM, LONGEST_SUBJECT, Login, Outsider, Said, look,
};
use crate::request::is_id;
use crate::{CLOCKS_APART, COUNTS_FOR, Certificate, text};

/// Bytes of an answer as it is posted. The largest real one had 14 thousand.
pub const LONGEST_POSTED: usize = 256 * 1024;

/// An answer that holds in all but one thing: whether it is to a sign-in that waits. Until that is settled it
/// says nothing of whom it speaks of, to `Debug` neither.
///
/// ```compile_fail,E0616
/// fn too_early(returned: hallkeep_saml::outside::Returned) -> hallkeep_saml::outside::Said {
///     returned.said
/// }
/// ```
pub struct Returned {
    said: Said,
}

impl Returned {
    /// `posted` is the field `SAMLResponse` of the form.
    pub fn read(posted: &str, login: &Login, now: OffsetDateTime) -> Result<Self, Fault> {
        let document = decoded(posted)?;
        // Which request is asked for is read from the signed part. Without one the library refuses.
        let asked = login.reader.asked(&document).unwrap_or_default();
        let read = login.reader.read(&document, &asked, now);
        let read = read.map_err(|why| look::truer(why, &document))?;
        look::holds(&document, login, &read.id, &asked)?;
        // Ours are such, so nothing else can wait here. It is safe to look for by then.
        if !is_id(&asked) {
            return Err(Fault::AnotherRequest);
        }
        said(read, asked, login).map(|said| Self { said })
    }

    /// The request that the signed part answers. Whoever uses this looks for a sign-in that this login began with
    /// it, and that still waits.
    pub fn asked(&self) -> &str {
        &self.said.asked
    }

    /// Whom it speaks of, when `waits` is the sign-in that it answers.
    ///
    /// ```compile_fail,E0308
    /// use hallkeep_saml::outside::{Fault, Returned, Said};
    /// fn without_a_sign_in_that_waits(returned: Returned) -> Result<Said, Fault> {
    ///     let asked = returned.asked().to_owned();
    ///     returned.of(&asked)
    /// }
    /// ```
    pub fn of(self, waits: &Begun) -> Result<Said, Fault> {
        if self.said.asked == waits.request && self.said.who.login == waits.login {
            Ok(self.said)
        } else {
            Err(Fault::AnotherRequest)
        }
    }
}

/// The request that an answer says it is to, also one that was refused. **Anybody can have written it,** so it is good
/// for nothing but to find whom the refusal is told to.
pub fn seems_to_answer(posted: &str) -> Option<String> {
    let document = decoded(posted).ok()?;
    let mut named = document.split("InResponseTo=").skip(1);
    named.find_map(|rest| {
        let id = rest.strip_prefix(['"', '\''])?.split(['"', '\'']).next()?;
        is_id(id).then(|| id.to_owned())
    })
}

impl fmt::Debug for Returned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Returned")
    }
}

fn decoded(posted: &str) -> Result<String, Fault> {
    if posted.len() > LONGEST_POSTED {
        return Err(Fault::TooLong);
    }
    // Many servers write it in lines.
    let letters: String = posted.split_ascii_whitespace().collect();
    let document = STANDARD.decode(letters).map_err(|_| Fault::Unreadable)?;
    String::from_utf8(document).map_err(|_| Fault::Unreadable)
}

fn said(read: Read, asked: String, login: &Login) -> Result<Said, Fault> {
    if !text::is_plain(&read.id) || read.id.len() > crate::LONGEST_ID {
        return Err(Fault::Unreadable);
    }
    let name = name(read.name, login)?;
    let is_address = name.is_address;
    let format = name.format.as_deref().and_then(claimed);
    let mut addresses = values(&read.attributes, login.address_in.as_deref());
    let address = addresses.next();
    if addresses.next().is_some() {
        return Err(Fault::SeveralAddresses);
    }
    let address = address.or(is_address.then_some(name.value.as_str()));
    let mut names = values(&read.attributes, login.name_in.as_deref());
    // Nobody is known by it, so several are as good as none.
    let called = names.next().filter(|_| names.next().is_none());
    let claims = Claims {
        address: address.and_then(claimed),
        name: called.and_then(claimed),
    };
    // It is refused for its age after that, whatever end it gives itself.
    let too_old = read.issued.saturating_add(COUNTS_FOR + CLOCKS_APART);
    Ok(Said {
        claims,
        who: Outsider {
            login: login.id,
            issuer: login.them.clone(),
            name: name.value,
        },
        assertion: read.id,
        // The library compares whole seconds, so it takes one until the second is over.
        remember_until: read.until.min(too_old).saturating_add(Duration::SECOND),
        asked,
        signed_in_at: read.signed_in_at,
        session_ends: read.session_ends,
        way: read.way.as_deref().and_then(claimed),
        certificate: Certificate::of(read.certificate),
        format,
        is_address,
    })
}

/// All values of the attribute of this name, however often it is there.
fn values<'a>(
    attributes: &'a [(String, Vec<String>)],
    name: Option<&'a str>,
) -> impl Iterator<Item = &'a str> {
    let of_it = attributes
        .iter()
        .filter(move |(one, _)| Some(one.as_str()) == name);
    of_it.flat_map(|(_, values)| values).map(String::as_str)
}

fn claimed(text: &str) -> Option<Claimed<String>> {
    one_line(text, LONGEST_CLAIM).ok().map(Claimed)
}

struct Plain {
    value: String,
    format: Option<String>,
    is_address: bool,
}

fn name(name: Option<Name>, login: &Login) -> Result<Plain, Fault> {
    let name = name.ok_or(Fault::NoName)?;
    if !text::is_name(&name.value) || name.value.len() > LONGEST_SUBJECT {
        return Err(Fault::NoName);
    }
    let format = name.format.as_deref().map(str::trim);
    if format == Some(TRANSIENT) {
        return Err(Fault::PassingName);
    }
    // Two people can have one name in two places, and only these say so.
    let other = |place: Option<String>, ours: &str| {
        place.is_some_and(|place| !place.trim().is_empty() && place.trim() != ours)
    };
    if other(name.within, &login.them) || other(name.meant_for, &login.us) {
        return Err(Fault::NameOfAnother);
    }
    Ok(Plain {
        value: name.value,
        is_address: format.is_some_and(is_address_format),
        format: format.map(str::to_owned),
    })
}
