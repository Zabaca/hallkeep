//! The second look, at the whole answer as it arrived. The library passes over all that nobody signed. **What is
//! found here can refuse and does nothing else:** no function gives a value of it back (ADR 0010).

use crate::library::{Element, SUCCESS};
use crate::outside::{Fault, Login};

/// Refuses an answer that says anything around the signed part that does not go with it. `assertion` is the id
/// of what was read, and `asked` the request that it answers.
pub(super) fn holds(
    document: &str,
    login: &Login,
    assertion: &str,
    asked: &str,
) -> Result<(), Fault> {
    let answer = Element::answer(document)?;
    if answer.count(&["EncryptedAssertion", "EncryptedID"]) > 0 {
        return Err(Fault::Encrypted);
    }
    // Wherever it stands, and also in the signed one.
    if answer.count(&["Assertion"]) != 1 {
        return Err(Fault::NotOneAssertion);
    }
    let mut inside = answer.children("Assertion");
    if !inside.any(|one| one.attribute("ID") == Some(assertion)) {
        return Err(Fault::NotOneAssertion);
    }
    match success(&answer) {
        Some(true) => {}
        Some(false) => return Err(Fault::TheyRefused),
        None => return Err(Fault::Unreadable),
    }
    let other = |said: Option<&str>, ours: &str| said.is_some_and(|said| said.trim() != ours);
    if other(answer.attribute("Destination"), &login.back_to) {
        return Err(Fault::AnotherAddress);
    }
    if other(answer.attribute("InResponseTo"), asked) {
        return Err(Fault::AnotherRequest);
    }
    if answer.children("Issuer").count() > 1 {
        return Err(Fault::Unreadable);
    }
    if other(
        answer.children("Issuer").next().map(Element::text),
        &login.them,
    ) {
        return Err(Fault::AnotherIssuer);
    }
    Ok(())
}

/// The reason to give for an answer that the library refused already, where the look knows a truer one. A server
/// that lets nobody in often does not sign that, and it is no fault of the certificate then.
pub(super) fn truer(why: Fault, document: &str) -> Fault {
    let Ok(answer) = Element::answer(document) else {
        return why;
    };
    let encrypted = answer.count(&["EncryptedAssertion"]);
    let all = answer.count(&["Assertion"]) + encrypted;
    match why {
        Fault::NotSigned if success(&answer) == Some(false) => Fault::TheyRefused,
        // Nothing that is signed names a request then.
        Fault::AnotherRequest if encrypted > 0 => Fault::Encrypted,
        Fault::AnotherRequest if all == 0 => Fault::NotOneAssertion,
        Fault::Unreadable if all > 1 => Fault::NotOneAssertion,
        Fault::Unreadable if answer.has_more_in("AttributeValue") => Fault::NoText,
        why => why,
    }
}

/// Whether it says that somebody signed in. None when it does not say one thing.
fn success(answer: &Element) -> Option<bool> {
    let code = only(only(answer, "Status")?, "StatusCode")?;
    Some(code.attribute("Value")?.trim() == SUCCESS)
}

fn only<'a>(of: &'a Element, name: &str) -> Option<&'a Element> {
    let mut all = of.children(name);
    all.next().filter(|_| all.next().is_none())
}
