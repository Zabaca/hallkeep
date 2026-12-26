//! What a value has to be. The database holds to the same limits, and says less about them.

use std::net::Ipv4Addr;

use hallkeep_core::Ref;
use serde_json::Value;
use url::{Host, Url};
use uuid::Uuid;

use crate::fields::{Read, each, text, wrong};
use crate::problem::{Code, Fault};

const NAME_LENGTH: usize = 63;
const TITLE_LENGTH: usize = 200;
const MAIL_LENGTH: usize = 254;
const ADDRESS_LENGTH: usize = 2000;
const ADDRESSES: usize = 50;

/// The id or the short name in an address or a body. None when it can be neither, so that nothing
/// is there to be found.
pub fn reference<I>(sent: &str, id: fn(Uuid) -> I) -> Option<Ref<I>> {
    if let Some(uuid) = uuid(sent) {
        Some(Ref::Id(id(uuid)))
    } else if is_name(sent) {
        Some(Ref::Name(sent.to_owned()))
    } else {
        None
    }
}

/// An id as Hallkeep writes it, with its hyphens.
pub fn uuid(sent: &str) -> Option<Uuid> {
    (sent.len() == 36)
        .then(|| Uuid::try_parse(sent).ok())
        .flatten()
}

fn is_name(sent: &str) -> bool {
    (1..=NAME_LENGTH).contains(&sent.len())
        && sent
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && !sent.starts_with('-')
        && !sent.ends_with('-')
}

/// The nearest thing to `sent` that can be a short name.
fn as_name(sent: &str) -> Option<String> {
    let mut made = String::new();
    for letter in sent.chars().take(200) {
        if letter.is_ascii_alphanumeric() {
            made.push(letter.to_ascii_lowercase());
        } else if !made.is_empty() && !made.ends_with('-') {
            made.push('-');
        }
    }
    made.truncate(NAME_LENGTH);
    let made = made.trim_end_matches('-');
    (is_name(made) && Uuid::try_parse(made).is_err()).then(|| made.to_owned())
}

/// A new short name.
pub fn name(value: &Value) -> Read<String> {
    let sent = text(value)?;
    let such_as = as_name(sent).unwrap_or_else(|| "grafana-prod".to_owned());
    let fix = format!("Choose another, such as \"{such_as}\". The title can be anything.");
    if Uuid::try_parse(sent).is_ok() {
        return wrong("This looks like an id, and would be taken for one.", fix);
    }
    if !is_name(sent) {
        return wrong(
            format!(
                "A name has 1 to {NAME_LENGTH} characters, all of them small letters, digits or hyphens, and no hyphen at either end."
            ),
            fix,
        );
    }
    Ok(sent.to_owned())
}

/// Marks that turn the direction of writing, with which a title can look like another.
fn turns(letter: char) -> bool {
    matches!(letter, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// What takes room at most and shows nothing: spaces, and what Unicode says a reader may pass over
/// (`Default_Ignorable_Code_Point`), with the empty braille pattern.
fn unseen(letter: char) -> bool {
    letter.is_whitespace()
        || matches!(letter,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// What people read.
pub fn title(value: &Value) -> Read<String> {
    let sent = text(value)?;
    if sent.chars().all(unseen) {
        return wrong(
            "There is nothing in this that can be seen.",
            "Give what people should read, such as \"Grafana\".",
        );
    }
    if sent.chars().count() > TITLE_LENGTH {
        return wrong(
            format!("This is longer than {TITLE_LENGTH} characters."),
            "Make it shorter.",
        );
    }
    if sent
        .chars()
        .any(|letter| letter.is_control() || turns(letter))
    {
        return wrong(
            "This has a line break or another character in it that cannot be seen.",
            "Give one line of plain text.",
        );
    }
    Ok(sent.to_owned())
}

/// An email address. Whether there is such a mailbox, and whose it is, only a letter can show.
pub fn mail_address(value: &Value) -> Read<String> {
    let sent = text(value)?;
    let fix = "Give one address and nothing else, such as robin@example.com.";
    let host = |host: &str| match Host::parse(host) {
        Ok(Host::Domain(_)) => !host.starts_with('.') && !host.ends_with('.'),
        _ => false,
    };
    let is_plain = |letter: char| {
        letter.is_alphanumeric()
            || letter.is_ascii_punctuation() && !"\"(),:;<>@[\\]".contains(letter)
    };
    let fits = sent.split_once('@').is_some_and(|(name, at)| {
        (1..=64).contains(&name.len())
            && name.chars().all(is_plain)
            && !name.starts_with('.')
            && !name.ends_with('.')
            && !name.contains("..")
            && host(at)
    });
    if !fits {
        return wrong("This is not an email address.", fix);
    }
    if sent.len() > MAIL_LENGTH {
        return wrong(
            format!("This is longer than {MAIL_LENGTH} characters."),
            fix,
        );
    }
    Ok(sent.to_owned())
}

/// What another system calls something. It is compared exactly and shown to people.
pub fn outside_id(value: &Value) -> Read<String> {
    title(value)
}

/// Addresses at the app that Hallkeep may send people to. They are kept exactly as they are sent.
pub fn addresses(value: &Value, public: bool) -> Read<Vec<String>> {
    const FEWER: &str = "Leave out those that are not used. Different installations of an app are best added as apps of their own.";
    let list = each(value, ADDRESSES, FEWER, |value| {
        let sent = text(value)?;
        address(sent, public).map(|()| sent.to_owned())
    })?;
    let twice = list
        .iter()
        .enumerate()
        .filter(|(at, one)| list.iter().take(*at).any(|other| other == *one));
    let faults: Vec<_> = twice
        .map(|(at, _)| {
            Fault::new(
                format!("[{at}]"),
                Code::ValueWrong,
                "This address is in the list before.",
                "Leave it out here.",
            )
        })
        .collect();
    if faults.is_empty() {
        Ok(list)
    } else {
        Err(faults)
    }
}

pub fn some_addresses(value: &Value, public: bool) -> Read<Vec<String>> {
    let list = addresses(value, public)?;
    if list.is_empty() {
        return wrong(
            "There is no address, so nobody could be sent back to the app.",
            "Give at least one. The app's own documentation says which, often under \"redirect URI\" or \"callback URL\".",
        );
    }
    Ok(list)
}

/// One address that a browser opens, or that Hallkeep itself asks.
pub fn web_address(value: &Value) -> Read<String> {
    const SECURE: &str = "Give an address that begins with https://. Only one on the same machine, such as http://localhost:3000, may do without.";
    let sent = text(value)?;
    if let Ok(url) = Url::parse(sent) {
        match url.scheme() {
            "https" => {}
            "http" if is_this_machine(&url) => {}
            "http" => {
                return wrong(
                    "This begins with http://, so others on the way could read and change what goes there.",
                    SECURE,
                );
            }
            _ => return wrong("This is not an address of a website.", SECURE),
        }
    }
    address(sent, false).map(|()| sent.to_owned())
}

fn address(sent: &str, public: bool) -> Read<()> {
    const WHOLE: &str = "Give the whole address, such as \"https://wiki.example.com/callback\".";
    if sent.is_empty() {
        return wrong("This is empty.", WHOLE);
    }
    if sent.len() > ADDRESS_LENGTH {
        return wrong(
            format!("This is longer than {ADDRESS_LENGTH} characters."),
            "Give a shorter address.",
        );
    }
    if sent.contains('*') {
        return wrong(
            "An address is compared as a whole, and a * in it would only stand for itself.",
            "Give each address in full.",
        );
    }
    // A browser and a server can read each of these in another way than it looks.
    if !sent.bytes().all(|byte| byte.is_ascii_graphic()) || sent.contains('\\') {
        return wrong(
            "This has a space, a backslash or a character in it that an address cannot have.",
            "Write it as the browser's address bar gives it when it is copied, such as %20 for a space.",
        );
    }
    let Ok(url) = Url::parse(sent) else {
        return wrong("This is not a whole address.", WHOLE);
    };
    if url.fragment().is_some() {
        return wrong(
            "There is a # in this, and what comes after one never reaches a server.",
            "Leave out the # and what follows.",
        );
    }
    if !url.username().is_empty() || url.password().is_some() {
        return wrong(
            "There is a name or a password before an @ in this.",
            "Leave out everything between // and @, and the @.",
        );
    }
    let begins = |scheme: &str| {
        sent.strip_prefix(scheme)
            .is_some_and(|rest| !rest.starts_with(['/', '?', ':', '@']))
    };
    match url.scheme() {
        "https" if begins("https://") && url.host().is_some() => Ok(()),
        "http" if begins("http://") && is_this_machine(&url) => Ok(()),
        "http" => wrong(
            "This begins with http://, so a code sent there could be read on the way.",
            "Give an address that begins with https://. Only one on the same machine, such as http://localhost:3000, may do without.",
        ),
        "https" => wrong("This is not a whole address.", WHOLE),
        scheme if scheme.contains('.') && public => Ok(()),
        scheme if scheme.contains('.') => wrong(
            "Only an app without a secret, such as one on a phone, may have an address of its own kind.",
            "Give one that begins with https://. If this is an app on a phone or a computer, add it with \"public\": true.",
        ),
        _ => wrong(
            "This is not an address of a website, nor of an app on a phone.",
            "Give one that begins with https://. An app on a phone uses the reverse of its domain, such as com.example.app:/callback.",
        ),
    }
}

fn is_this_machine(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => domain == "localhost",
        Some(Host::Ipv4(address)) => address == Ipv4Addr::LOCALHOST,
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::GroupId;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_name_is_one_that_an_address_can_hold_and_no_id() {
        for good in ["a", "grafana-prod", "7", &"a".repeat(63)] {
            assert_eq!(name(&json!(good)), Ok(good.to_owned()));
        }
        for (bad, meant) in [
            ("", "grafana-prod"),
            ("Grafana Prod", "grafana-prod"),
            ("-wiki-", "wiki"),
            ("wiki_2", "wiki-2"),
            ("wiki\0", "wiki"),
            ("Ünï", "n"),
            ("日本", "grafana-prod"),
            (&"a".repeat(64), &"a".repeat(63)),
            ("0193e0a27b1c7c3e9f526a1d2b3c4d5e", "grafana-prod"),
            ("0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e", "grafana-prod"),
        ] {
            let fault = name(&json!(bad)).unwrap_err().remove(0);
            assert!(fault.fix.contains(&format!("\"{meant}\"")), "{fault:?}");
        }
        assert!(name(&json!(7)).is_err());
    }

    #[test]
    fn a_reference_is_an_id_or_a_name() {
        let id = GroupId::new();
        let read = |sent: &str| reference(sent, GroupId::from_uuid);
        assert_eq!(read(&id.to_string()), Some(Ref::Id(id)));
        assert_eq!(read("staff"), Some(Ref::Name("staff".to_owned())));
        for neither in ["", "Staff", "a b", "a\0", "../a", &"a".repeat(64)] {
            assert_eq!(read(neither), None, "{neither:?}");
        }
    }

    #[test]
    fn a_title_is_one_line_that_can_be_read() {
        assert_eq!(
            title(&json!("Künstler & Co")),
            Ok("Künstler & Co".to_owned())
        );
        for bad in ["", "  ", "a\nb", "a\0", "\u{202e}ikiw", &"ä".repeat(201)] {
            assert!(title(&json!(bad)).is_err(), "{bad:?}");
        }
        for unseen in [
            "\u{200b}",
            "\u{a0}\u{2060}",
            "\u{3164}",
            "\u{2800}",
            "\u{ad}\u{feff}",
        ] {
            assert!(title(&json!(unseen)).is_err(), "{unseen:?}");
        }
        // Such a character has its place in a word or a flag.
        for seen in ["نامه\u{200c}ها", "\u{2764}\u{fe0f}", "+"] {
            assert!(title(&json!(seen)).is_ok(), "{seen:?}");
        }
        assert!(title(&json!("ä".repeat(200))).is_ok());
    }

    #[test]
    fn a_letter_can_go_to_an_address() {
        for good in [
            "robin@example.com",
            "robin.vega+home@mail.example.com",
            "o'neil@example.com",
            "ro_bin@xn--bcher-kva.example",
            "Robin@Example.com",
        ] {
            assert_eq!(mail_address(&json!(good)), Ok(good.to_owned()));
        }
        for bad in [
            "",
            "robin",
            "@example.com",
            "robin@",
            "robin@a@b.example",
            "robin vega@example.com",
            "Robin <robin@example.com>",
            "robin@example.com,other@example.com",
            "robin@example.com\r\nBcc: other@example.com",
            "robin@example.com\0",
            ".robin@example.com",
            "robin..vega@example.com",
            "robin@127.0.0.1",
            "robin@[::1]",
            "robin@example.com.",
            &format!("{}@example.com", "a".repeat(65)),
            &format!("robin@{}example.com", "a.".repeat(130)),
        ] {
            assert!(mail_address(&json!(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_address_is_whole_and_safe_to_send_a_code_to() {
        let good = |sent: &str, public| address(sent, public).is_ok();
        for sent in [
            "https://wiki.example.com",
            "https://wiki.example.com:8443/callback?from=hallkeep",
            "http://localhost:3000/callback",
            "http://127.0.0.1/callback",
            "http://[::1]:8000/",
        ] {
            assert!(good(sent, false) && good(sent, true), "{sent}");
        }
        assert!(good("com.example.app:/callback", true));
        assert!(!good("com.example.app:/callback", false));
        for sent in [
            "",
            "wiki.example.com/callback",
            "/callback",
            "//wiki.example.com",
            "https:wiki.example.com",
            "https:///wiki.example.com",
            "https://",
            "HTTPS://wiki.example.com",
            "http://wiki.example.com",
            "http://localhost.example.com",
            "http://127.0.0.2",
            "https://*.example.com",
            "https://wiki.example.com/#here",
            "https://wiki.example.com#",
            "https://robin@wiki.example.com",
            "https://robin:secret@wiki.example.com",
            "https://@wiki.example.com",
            "https://wiki.example.com\\@other.example.com",
            "https://wiki.example.com/a b",
            "https://wiki.example.com/\n",
            "https://wíki.example.com",
            "javascript:alert(1)",
            "data:text/html,hello",
            "ftp://wiki.example.com",
            "app:/callback",
            &format!("https://wiki.example.com/{}", "a".repeat(2000)),
        ] {
            assert!(!good(sent, false) && !good(sent, true), "{sent}");
        }
    }

    #[test]
    fn an_address_that_is_opened_or_asked_is_a_websites() {
        let read = |sent: &str| web_address(&Value::from(sent));
        for good in ["https://wiki.example.com/start", "http://localhost:3000/"] {
            assert_eq!(read(good).unwrap(), good);
        }
        for bad in [
            "javascript:alert(1)",
            "data:text/html,x",
            "com.example.app:/start",
            "http://wiki.example.com/",
            "https://admin@wiki.example.com/",
            "//wiki.example.com/",
            "",
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_list_of_addresses_has_none_twice_and_not_too_many() {
        let some = |list: Value| some_addresses(&list, false);
        assert!(some(json!(["https://a.example.com"])).is_ok());
        assert!(some(json!([])).is_err());
        assert!(addresses(&json!([]), false).is_ok());
        let faults = some(json!(["https://a.example.com", "https://a.example.com"])).unwrap_err();
        assert_eq!(faults[0].field, "[1]");
        let many: Vec<_> = (0..51)
            .map(|at| format!("https://a.example.com/{at}"))
            .collect();
        assert!(some(json!(many)).is_err());
        assert!(some(json!(many[..50])).is_ok());
    }
}
