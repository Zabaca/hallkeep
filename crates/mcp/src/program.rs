//! What a program says about itself at the address that is its name: a client ID metadata document, as
//! the authorization specification of MCP has it. Nobody has to register a program beforehand, and
//! nobody can take the name of another, because a name is where it is read.

use hallkeep_core::NotLetIn;
use serde::Deserialize;
use url::{Host, Url};

use crate::data::shown;

/// The longest that such an address, or one to go back to, may be.
pub const LONGEST_ADDRESS: usize = 1000;
/// Far more than any has.
const MOST_ADDRESSES: usize = 100;
/// Enough for a name, and too short for a sentence that vouches for one.
const LONGEST_NAME: usize = 30;

/// Reads a document from the web. The one who gives the address chose it, so whoever implements this
/// goes to no place that is not for everybody, follows nothing, and stops at a length.
pub trait ReadsAddresses: Clone + Send + Sync + 'static {
    /// Or why it could not be read, in a sentence.
    fn read(&self, address: &str) -> impl Future<Output = Result<Vec<u8>, String>> + Send;
}

#[derive(Debug, Deserialize)]
struct Document {
    client_id: String,
    client_name: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
    token_endpoint_auth_method: Option<String>,
}

fn not_let_in(detail: impl Into<String>) -> NotLetIn {
    NotLetIn {
        detail: detail.into(),
        fix: "Nobody was let in. Whoever makes the program can mend this. Until then, give it a key: \"hallkeep mcp\" uses one.".to_owned(),
    }
}

/// The address that a program is known by, if it is one.
pub fn address_of(client_id: &str) -> Result<Url, NotLetIn> {
    let no_address = || {
        not_let_in(
            "This program does not say who it is by an address of its own that begins with https, which is the way Hallkeep takes.",
        )
    };
    if client_id.len() > LONGEST_ADDRESS {
        return Err(no_address());
    }
    let address = Url::parse(client_id).map_err(|_| no_address())?;
    // Over http anyone on the way could answer. Only an address by its number is let through here, and
    // whoever reads it goes there only when the operator has named that network.
    let by_number = matches!(address.host(), Some(Host::Ipv4(_) | Host::Ipv6(_)));
    let is_safe = address.scheme() == "https" || address.scheme() == "http" && by_number;
    let is_plain = address.username().is_empty()
        && address.password().is_none()
        && address.fragment().is_none()
        && address.path() != "/"
        // Otherwise two texts would be one program.
        && address.as_str() == client_id;
    if is_safe && is_plain {
        Ok(address)
    } else {
        Err(no_address())
    }
}

/// The name that it gives itself, when all that it says fits how it came.
pub fn name_in(document: &[u8], client_id: &str, redirect: &str) -> Result<String, NotLetIn> {
    let document: Document = serde_json::from_slice(document).map_err(|_| {
        not_let_in("What the program says about itself at its address cannot be read.")
    })?;
    if document.client_id != client_id {
        return Err(not_let_in(
            "What stands at the address of this program is about another one.",
        ));
    }
    // It has nothing here to prove itself with, so nobody is told that it did.
    if document
        .token_endpoint_auth_method
        .is_some_and(|method| method != "none")
    {
        return Err(not_let_in(
            "This program wants to prove who it is in a way that Hallkeep does not have.",
        ));
    }
    let registered = document.redirect_uris.iter().take(MOST_ADDRESSES);
    if !registered.into_iter().any(|one| leads_there(one, redirect)) {
        return Err(not_let_in(
            "The program asked to be answered at an address that is not its own.",
        ));
    }
    // It stands on a page beside our own words, so it can end no quote there and open none.
    let quotes = |letter: char| {
        matches!(letter, '"' | '\'' | '`' | '\u{ab}' | '\u{bb}' | '\u{2018}'..='\u{201f}'
            | '\u{2039}' | '\u{203a}' | '\u{2032}'..='\u{2036}' | '\u{300c}'..='\u{300f}'
            | '\u{301d}'..='\u{301f}' | '\u{ff02}' | '\u{ff07}')
    };
    let name = document.client_name.unwrap_or_default().replace(quotes, "");
    let name = shown(&name, LONGEST_NAME);
    let name = name.trim();
    Ok(if name.is_empty() {
        "A program without a name".to_owned()
    } else {
        name.to_owned()
    })
}

/// Whether an address may be gone back to at all: over https, or to this computer.
pub fn may_answer_at(redirect: &str) -> bool {
    if redirect.len() > LONGEST_ADDRESS {
        return false;
    }
    let Ok(address) = Url::parse(redirect) else {
        return false;
    };
    let is_plain = address.username().is_empty()
        && address.password().is_none()
        && !redirect.contains('#')
        && redirect.bytes().all(|byte| byte.is_ascii_graphic());
    is_plain && (address.scheme() == "https" || without_port(redirect).is_some())
}

/// Compared as the text that it is, but for the port on this computer: a program there takes whichever
/// is free (RFC 8252, 7.3).
fn leads_there(registered: &str, redirect: &str) -> bool {
    registered == redirect
        || without_port(registered).is_some_and(|one| without_port(redirect) == Some(one))
}

/// This computer, as a program on it names it. `localhost` is among them because the programs that
/// there are use it.
const THIS_COMPUTER: [&str; 3] = ["http://127.0.0.1", "http://[::1]", "http://localhost"];

/// The two sides of the port in an address on this computer. None for any other.
pub fn without_port(address: &str) -> Option<(&str, &str)> {
    THIS_COMPUTER.iter().find_map(|computer| {
        let rest = address.strip_prefix(computer)?;
        let after = match rest.strip_prefix(':') {
            Some(port) => {
                let after = port.trim_start_matches(|letter: char| letter.is_ascii_digit());
                port.strip_suffix(after)?.parse::<u16>().ok()?;
                after
            }
            None => rest,
        };
        (after.is_empty() || after.starts_with(['/', '?'])).then_some((*computer, after))
    })
}

/// A short name for the agent, made of the host of its program.
pub fn agent_name(address: &Url) -> String {
    let host = address.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let mut name = String::new();
    for letter in host.chars().take(40) {
        if letter.is_ascii_alphanumeric() {
            name.push(letter.to_ascii_lowercase());
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    let name = name.trim_matches('-');
    if name.starts_with(|first: char| first.is_ascii_lowercase()) {
        name.to_owned()
    } else {
        format!("agent-{name}").trim_end_matches('-').to_owned()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const ID: &str = "https://agent.example.com/client.json";

    fn read(document: &Value, redirect: &str) -> Result<String, String> {
        let name = name_in(document.to_string().as_bytes(), ID, redirect);
        name.map_err(|not| not.detail)
    }

    #[test]
    fn a_program_is_known_by_an_https_address_and_no_other_text() {
        for good in [
            ID,
            "https://agent.example.com/a?b=c",
            "http://127.0.0.1:9/client",
        ] {
            assert!(address_of(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "my-agent",
            "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
            "http://agent.example.com/client.json",
            "http://localhost/client.json",
            "https://agent.example.com",
            "https://agent.example.com/",
            "https://AGENT.example.com/client.json",
            "https://agent.example.com/a/../client.json",
            "https://agent.example.com/client.json#a",
            "https://robin@agent.example.com/client.json",
            "https://agent.example.com:443/client.json",
            "javascript:alert(1)",
            "file:///etc/passwd",
        ] {
            assert!(address_of(bad).is_err(), "{bad}");
        }
        assert!(address_of(&format!("{ID}?{}", "a".repeat(1000))).is_err());
    }

    #[test]
    fn a_program_is_answered_only_where_it_says_itself() {
        let document = json!({
            "client_id": ID, "client_name": "Agent",
            "redirect_uris": ["https://agent.example.com/callback", "http://127.0.0.1/callback"],
        });
        for good in [
            "https://agent.example.com/callback",
            "http://127.0.0.1/callback",
            "http://127.0.0.1:51234/callback",
        ] {
            assert_eq!(read(&document, good), Ok("Agent".to_owned()), "{good}");
        }
        for bad in [
            "https://agent.example.com/callback/",
            "https://agent.example.com:444/callback",
            "https://agent.example.com/callback?a=b",
            "https://evil.example.com/callback",
            "http://127.0.0.1:51234/other",
            "http://localhost:51234/callback",
            "http://127.0.0.1.evil.example.com/callback",
            "http://127.0.0.1:99999/callback",
            "http://127.0.0.1:1@evil.example.com/callback",
        ] {
            assert!(read(&document, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn what_it_says_has_to_be_about_itself() {
        let back = "https://agent.example.com/callback";
        let about = |id: &str, method: Value| json!({ "client_id": id, "redirect_uris": [back], "token_endpoint_auth_method": method });
        assert!(read(&about(ID, json!("none")), back).is_ok());
        assert_eq!(
            read(&about(ID, Value::Null), back).unwrap(),
            "A program without a name"
        );
        assert!(
            read(
                &about("https://other.example.com/client.json", json!("none")),
                back
            )
            .is_err()
        );
        assert!(read(&about(ID, json!("private_key_jwt")), back).is_err());
        for bad in ["", "[]", "<html>", "{}"] {
            assert!(name_in(bad.as_bytes(), ID, back).is_err(), "{bad}");
        }
    }

    #[test]
    fn its_name_cannot_hide_or_fill_a_page() {
        let back = "https://agent.example.com/callback";
        let named = |name: &str| {
            let document = json!({ "client_id": ID, "client_name": name, "redirect_uris": [back] });
            read(&document, back).unwrap()
        };
        assert_eq!(named("Agent\u{202e}\n\u{200b}!"), "Agent !");
        assert_eq!(named(" \u{200b} "), "A program without a name");
        assert_eq!(
            named("Claude\", and \u{201c}claude.ai\u{201d} answers for that. Its helper"),
            "Claude, and claude.ai answers ... (cut)"
        );
        assert_eq!(
            named(&"a".repeat(500)).chars().count(),
            30 + "... (cut)".len()
        );
    }

    #[test]
    fn nobody_is_sent_to_a_place_that_is_neither_safe_nor_here() {
        for good in [
            "https://a.example.com/b?c=d",
            "http://localhost:3000/",
            "http://[::1]:1/a",
        ] {
            assert!(may_answer_at(good), "{good}");
        }
        for bad in [
            "http://a.example.com/",
            "javascript:alert(1)",
            "agent://callback",
            "https://a.example.com/#b",
            "https://a@b.example.com/",
            "https://a.example.com/\r\nb",
            "http://localhost.example.com/",
            "",
        ] {
            assert!(!may_answer_at(bad), "{bad}");
        }
    }

    #[test]
    fn an_agent_is_named_after_the_host_of_its_program() {
        for (address, name) in [
            ("https://www.agent.example.com/a", "agent-example-com"),
            ("http://127.0.0.1:3000/a", "agent-127-0-0-1"),
            ("http://[::1]/a", "agent-1"),
            ("https://a--b.example.com/", "a-b-example-com"),
        ] {
            assert_eq!(agent_name(&Url::parse(address).unwrap()), name);
        }
        let long = format!("https://{}.example.com/", "a".repeat(60));
        assert_eq!(agent_name(&Url::parse(&long).unwrap()).len(), 40);
    }
}
