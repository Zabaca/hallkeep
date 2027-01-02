//! What a value has to be, wherever it is sent from: in a request, or in a file. The database holds to
//! the same limits, and says less about them.

use std::net::{IpAddr, Ipv4Addr};

use hallkeep_core::{
    NoTitle, OWN_PATH, TITLE_LENGTH, as_seen, could_be_a_link, one_line, origin_of,
};
use ipnet::IpNet;
use url::{Host, Url};
use uuid::Uuid;

const NAME_LENGTH: usize = 63;
const ADDRESS_LENGTH: usize = 2000;
const LONGEST_HOST: usize = 259;
/// A network that is wider than this is nearly everybody.
const WIDEST: u8 = 8;

/// How many addresses an app can have of one kind.
pub const MOST_ADDRESSES: usize = 50;
/// How many networks a proxy can ask from.
pub const MOST_NETWORKS: usize = 50;
/// The same for where an app that uses SAML takes answers.
pub const MOST_ANSWER_ADDRESSES: usize = 100;

/// What stands after the @ of an address. Not a whole ending, under which everybody buys theirs.
pub fn domain(sent: &str) -> Read<String> {
    hallkeep_sign_up::domain(sent).map_or_else(
        || {
            wrong(
                "This is no domain that somebody has, such as northwind.example. A whole ending like com is none.",
                "Give what stands after the @ in their addresses, without the @.",
            )
        },
        Ok,
    )
}

/// What to do when there are more than [`MOST_ADDRESSES`].
pub const FEWER_ADDRESSES: &str = "Leave out those that are not used. Different installations of an app are best added as apps of their own.";
/// The same for [`MOST_NETWORKS`].
pub const FEWER_NETWORKS: &str = "Give one network that holds several of them.";

/// What is wrong with a value, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub detail: String,
    pub fix: String,
}

pub type Read<T> = Result<T, Wrong>;

fn wrong<T>(detail: impl Into<String>, fix: impl Into<String>) -> Read<T> {
    Err(Wrong {
        detail: detail.into(),
        fix: fix.into(),
    })
}

/// Which of these are in the list before.
pub fn twice(list: &[String]) -> impl Iterator<Item = usize> {
    let mut seen = std::collections::HashSet::new();
    let twice = list.iter().enumerate();
    twice
        .filter(move |(_, one)| !seen.insert(*one))
        .map(|(at, _)| at)
}

/// An id as Hallkeep writes it, with its hyphens.
pub fn uuid(sent: &str) -> Option<Uuid> {
    (sent.len() == 36)
        .then(|| Uuid::try_parse(sent).ok())
        .flatten()
}

/// Whether something can be a short name. An id can look like one.
pub fn is_name(sent: &str) -> bool {
    (1..=NAME_LENGTH).contains(&sent.len())
        && sent
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && !sent.starts_with('-')
        && !sent.ends_with('-')
}

/// What to do for whoever wants to say it.
pub const NO_EVERYONE: &str = "There is no word for everyone: access is given to groups and to people. Make a group with all of them, such as [groups.everyone] with its members, and give access to that.";

/// Whether someone means the whole organization by this, as they can elsewhere.
pub fn means_everyone(sent: &str) -> bool {
    let words = ["*", "all", "anybody", "anyone", "everybody", "everyone"];
    words
        .iter()
        .any(|word| sent.trim().eq_ignore_ascii_case(word))
}

/// The nearest thing to `sent` that can be a short name.
pub fn as_name(sent: &str) -> Option<String> {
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
pub fn name(sent: &str) -> Read<String> {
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

fn piled() -> Wrong {
    Wrong {
        detail: "One letter in this has more marks over or under it than any writing has, and they would be drawn over the lines beside it.".to_owned(),
        fix: "Take some of its marks away. The accents, vowels and tones that a name is written with all stay.".to_owned(),
    }
}

/// A value as it is kept, and why it is not taken when it is new. What is stored from before is no change.
pub type Kept = (String, Option<Wrong>);

/// For one that is new.
fn as_new((kept, doubt): Kept) -> Read<String> {
    doubt.map_or(Ok(kept), Err)
}

/// What people read, as it is kept: `hallkeep_core::title` says what is left out of it.
pub fn title(sent: &str) -> Read<String> {
    title_kept(sent).and_then(as_new)
}

/// The same for one that can be there already.
pub fn title_kept(sent: &str) -> Read<Kept> {
    let kept = hallkeep_core::title(sent).map(|kept| (kept, None));
    kept.or_else(|why| match why {
        NoTitle::Nothing => wrong(
            "There is nothing in this that can be seen.",
            "Give what people should read, such as \"Grafana\".",
        ),
        NoTitle::TooLong => wrong(
            format!("This is longer than {TITLE_LENGTH} characters."),
            "Make it shorter.",
        ),
        NoTitle::Hidden => wrong(
            "This has a line break in it, a mark that cannot be seen and turns the direction of writing, or a character that not every device can show.",
            "Give one line of plain text. Letters that are read from right to left need no such mark.",
        ),
        NoTitle::Piled => Ok((as_seen(sent), Some(piled()))),
    })
}

/// What another system calls something. It is compared exactly, so nothing is left out of it: what would be
/// is refused.
pub fn outside_id(sent: &str) -> Read<String> {
    outside_id_kept(sent).and_then(as_new)
}

/// The same for one that can be there already.
pub fn outside_id_kept(sent: &str) -> Read<Kept> {
    let (kept, doubt) = title_kept(sent)?;
    if kept == sent {
        return Ok((kept, doubt));
    }
    wrong(
        "This has something in it that cannot be seen, or a space too many.",
        "Give it as the other system shows it.",
    )
}

/// An email address, as Hallkeep writes it.
pub fn mail_address(sent: &str) -> Read<String> {
    hallkeep_core::mail_address(sent).or_else(|why| wrong(why.to_string(), why.fix()))
}

/// One address that a browser opens, or that Hallkeep itself asks.
pub fn web_address(sent: &str) -> Read<String> {
    const SECURE: &str = "Give an address that begins with https://. Only one on the same machine, such as http://localhost:3000, may do without.";
    // What is too long is told as that, and not read first.
    let url = (sent.len() <= ADDRESS_LENGTH).then(|| Url::parse(sent).ok());
    if let Some(url) = url.flatten() {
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
    address(sent, false)
}

/// The domain of a company's accounts at Google, in small letters.
pub fn company_domain(sent: &str) -> Read<String> {
    let domain = sent.to_ascii_lowercase();
    let is_one = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    if domain.len() <= 253 && domain.contains('.') && domain.split('.').all(is_one) {
        return Ok(domain);
    }
    wrong(
        "This is not the name of a domain.",
        "Give what stands after the @ in the addresses of your company at Google, such as northwind.example.",
    )
}

/// The one colour of a look, as it is kept: `#rrggbb`.
pub fn colour(sent: &str) -> Read<String> {
    match hallkeep_look::colour::accent_for(sent) {
        Ok(shades) => Ok(shades.accent.to_string()),
        Err(why) => wrong(why.to_string(), "Give a colour such as \"#1a7f64\"."),
    }
}

/// How long the line of a look is at most.
pub const LINE_LENGTH: usize = 120;

/// The line of its own words that a look has. It stands on the sign-in page, where what is written is
/// believed, so nothing is taken that looks as if it could be followed or called.
pub fn look_line(sent: &str) -> Read<String> {
    look_line_kept(sent).and_then(as_new)
}

/// The same for one that can be there already.
pub fn look_line_kept(sent: &str) -> Read<Kept> {
    const PLAIN: &str =
        "Give one line of plain words, such as \"Welcome back. Lost? Ask the front desk.\".";
    let line = one_line(sent, LINE_LENGTH).map(|line| (line, None));
    let (line, doubt) = line.or_else(|why| match why {
        NoTitle::Nothing => wrong("There is nothing in this that can be seen.", PLAIN),
        NoTitle::TooLong => wrong(
            format!("This is longer than {LINE_LENGTH} characters."),
            "Make it shorter.",
        ),
        NoTitle::Hidden => wrong(
            "This has a line break in it, a mark that cannot be seen and turns the direction of writing, or a character that not every device can show.",
            PLAIN,
        ),
        NoTitle::Piled => Ok((as_seen(sent), Some(piled()))),
    })?;
    let link = could_be_a_link(&line).then(|| Wrong {
        detail: "Something in this looks like a link, an email address or a number to call.".to_owned(),
        fix: "Leave that out, or write it in words, such as \"from 9.30 to 17.30\" or \"from 2026 to 2027\". The links for help, terms and privacy have places of their own.".to_owned(),
    });
    Ok((line, doubt.or(link)))
}

/// An address that a page of the way in links to. It is kept exactly as it is sent, and whoever is asked
/// to agree to it reads it as it is.
pub fn link_address(sent: &str) -> Read<String> {
    const WHOLE: &str = "Give the whole address, such as \"https://example.com/terms\".";
    if sent.len() > ADDRESS_LENGTH {
        return wrong(
            format!("This is longer than {ADDRESS_LENGTH} characters."),
            "Give a shorter address.",
        );
    }
    let Some(after) = sent.strip_prefix("https://") else {
        return wrong("This does not begin with https://.", WHOLE);
    };
    // A browser and a server can read each of these in another way than it looks.
    if !sent.bytes().all(|byte| byte.is_ascii_graphic()) || sent.contains('\\') {
        return wrong(
            "This has a space, a backslash or a character in it that an address cannot have.",
            "Write it as the browser's address bar gives it when it is copied, such as %20 for a space.",
        );
    }
    let authority = after.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return wrong(
            "There is a name or a password in this address, which every visitor of the page would be shown.",
            "Leave out what is before the @.",
        );
    }
    let (false, Ok(url)) = (authority.is_empty(), Url::parse(sent)) else {
        return wrong("This is not a whole address.", WHOLE);
    };
    // Whoever agrees to a link reads it as it is written, so a browser has to read it the same: not
    // "%2e" for a dot, and no capital i that looks like an l.
    let written = match authority.split_inclusive(']').next() {
        Some(bracketed) if bracketed.ends_with(']') => bracketed,
        _ => authority.split(':').next().unwrap_or_default(),
    };
    let read = url.host_str().unwrap_or_default();
    if written != read {
        return wrong(
            format!(
                "A browser reads the host of this as \"{read}\", which is not how it is written."
            ),
            "Write the host as a browser reads it, so that whoever agrees to the link sees where it leads.",
        );
    }
    Ok(sent.to_owned())
}

/// An address at an app that Hallkeep may send people to. It is kept exactly as it is sent. `public` is
/// whether the app cannot keep a secret.
pub fn address(sent: &str, public: bool) -> Read<String> {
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
        "https" if begins("https://") && url.host().is_some() => Ok(sent.to_owned()),
        "http" if begins("http://") && is_this_machine(&url) => Ok(sent.to_owned()),
        "http" => wrong(
            "This begins with http://, so a code sent there could be read on the way.",
            "Give an address that begins with https://. Only one on the same machine, such as http://localhost:3000, may do without.",
        ),
        "https" => wrong("This is not a whole address.", WHOLE),
        scheme if scheme.contains('.') && public => Ok(sent.to_owned()),
        scheme if scheme.contains('.') => wrong(
            "Only an app without a secret, such as one on a phone, may have an address of its own kind.",
            "Give one that begins with https://. If this is an app on a phone or a computer, add it with \"public\" set to true.",
        ),
        _ => wrong(
            "This is not an address of a website, nor of an app on a phone.",
            "Give one that begins with https://. An app on a phone uses the reverse of its domain, such as com.example.app:/callback.",
        ),
    }
}

/// One of an app's redirect addresses. The front check's own is none of them: it would be lost with the next
/// change of the list, or stay when the front check goes.
pub fn redirect_address(sent: &str, public: bool) -> Read<String> {
    let sent = address(sent, public)?;
    let is_own = Url::parse(&sent).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https") && url.path().starts_with(OWN_PATH)
    });
    if is_own {
        return wrong(
            format!("Addresses under {OWN_PATH} belong to an app's front check."),
            "Leave it out: a front check brings its own address, which is allowed for as long as there is one.",
        );
    }
    Ok(sent)
}

fn is_this_machine(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => domain == "localhost",
        Some(Host::Ipv4(address)) => address == Ipv4Addr::LOCALHOST,
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

/// The host of an app, as front checks have it: in small letters, and without the port that goes
/// without saying. `issuer` is where Hallkeep itself is, when
/// that is known.
pub fn host(sent: &str, issuer: Option<&str>) -> Read<String> {
    const SUCH_AS: &str = "Give the host alone, such as \"wiki.example.com\", or with its port, such as \"wiki.example.com:8443\".";
    if sent.contains('*') {
        return wrong(
            "One front check is for one app, and a * would only stand for itself.",
            "Give the app's own host in full, and add the other apps with front checks of their own.",
        );
    }
    if sent.contains("://") || sent.contains('/') {
        let short = Some(sent).filter(|sent| sent.len() <= ADDRESS_LENGTH);
        let meant = short.and_then(|sent| canonical(&Url::parse(sent).ok()?));
        let fix = meant.map_or(SUCH_AS.to_owned(), |host| format!("Give \"{host}\"."));
        return wrong("This is an address, and only its host is needed.", fix);
    }
    let fits = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':');
    if sent.len() > LONGEST_HOST || !sent.bytes().all(fits) {
        return wrong(
            "This has a character in it that the host of an app cannot have, or is too long.",
            format!(
                "{SUCH_AS} Write a name with other letters as the browser sends it, beginning with \"xn--\"."
            ),
        );
    }
    let host = sent.to_ascii_lowercase();
    let url = Url::parse(&origin_of(&host)).ok();
    let name = host.split(':').next().unwrap_or_default();
    let ends = |byte: u8| byte.is_ascii_alphanumeric();
    let whole = name.bytes().next().is_some_and(ends) && name.bytes().last().is_some_and(ends);
    let read = url.filter(|url| whole && url.host_str() == Some(name));
    let Some((url, canonical)) = read.and_then(|url| canonical(&url).map(|host| (url, host)))
    else {
        return wrong("A browser cannot open an app at this host.", SUCH_AS);
    };
    // A browser sends the cookies of a name to each of its ports, so the app would get the session of
    // everyone who is signed in here. On one's own machine there is no other name to give.
    let ours = issuer.and_then(|issuer| Url::parse(issuer).ok());
    let is_ours = ours.is_some_and(|ours| {
        let local = matches!(name, "localhost" | "127.0.0.1");
        ours.host_str() == Some(name)
            && (!local || ours.port_or_known_default() == url.port_or_known_default())
    });
    if is_ours {
        return wrong(
            "This is where Hallkeep itself is, and the app would be sent the sessions of everyone who is signed in here.",
            "Give the app a name of its own, such as \"wiki.example.com\".",
        );
    }
    Ok(canonical)
}

/// The host as front checks have it, from what someone copied out of a browser or wrote by hand. None when
/// there is none in it.
pub fn host_of(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let rest = typed.split_once("://").map_or(typed, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next()?.to_lowercase();
    // `origin_of` looks at the name to know what goes without saying.
    let url = Url::parse(&origin_of(&host)).ok()?;
    let mut host = url.host_str()?.trim_end_matches('.').to_owned();
    if let Some(port) = url.port() {
        host = format!("{host}:{port}");
    }
    (!host.is_empty()).then_some(host)
}

/// The host with its port, if that is not the usual one.
fn canonical(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// A network from which a proxy asks. One address stands for itself.
pub fn network(sent: &str) -> Read<String> {
    const SUCH_AS: &str = "Give the address of the proxy, such as \"192.0.2.7\", or the network that it is in, such as \"192.0.2.0/24\".";
    let address = sent.parse::<IpAddr>().ok().map(IpNet::from);
    let Some(network) = address.or_else(|| sent.parse().ok()) else {
        return wrong("This is not a network.", SUCH_AS);
    };
    if network.trunc() != network {
        return wrong(
            "The address in this is not the first one of its network, so one of the two is not what you mean.",
            format!(
                "Give \"{}\" for the network, or \"{}\" for the one address.",
                network.trunc(),
                network.addr()
            ),
        );
    }
    if network.prefix_len() < WIDEST {
        return wrong(
            "This network is so wide that nearly everyone is in it.",
            SUCH_AS,
        );
    }
    Ok(network.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISSUER: &str = "https://login.example.com";

    #[test]
    fn a_name_is_one_that_an_address_can_hold_and_no_id() {
        for good in ["a", "grafana-prod", "7", &"a".repeat(63)] {
            assert_eq!(name(good), Ok(good.to_owned()));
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
            let fault = name(bad).unwrap_err();
            assert!(fault.fix.contains(&format!("\"{meant}\"")), "{fault:?}");
        }
    }

    #[test]
    fn a_title_is_one_line_that_can_be_read() {
        assert_eq!(title("Künstler & Co"), Ok("Künstler & Co".to_owned()));
        for bad in ["", "  ", "a\nb", "a\0", "\u{202e}ikiw", &"ä".repeat(201)] {
            assert!(title(bad).is_err(), "{bad:?}");
        }
        let piled = title(&format!("a{}", "\u{301}".repeat(4))).unwrap_err();
        assert!(piled.detail.contains("more marks"), "{piled:?}");
        assert!(piled.fix.contains("Take some"), "{piled:?}");
        assert_eq!(title(" Pay\u{200b}roll\u{200e}").as_deref(), Ok("Payroll"));
        assert_eq!(outside_id("e-1042").as_deref(), Ok("e-1042"));
        for other in ["e-1042\u{200b}", " e-1042", "e-\u{202e}1042", ""] {
            assert!(outside_id(other).is_err(), "{other:?}");
        }
        for unseen in [
            "\u{200b}",
            "\u{a0}\u{2060}",
            "\u{3164}",
            "\u{2800}",
            "\u{ad}\u{feff}",
        ] {
            assert!(title(unseen).is_err(), "{unseen:?}");
        }
        // Such a character has its place in a word or a flag.
        for seen in ["نامه\u{200c}ها", "\u{2764}\u{fe0f}", "+"] {
            assert!(title(seen).is_ok(), "{seen:?}");
        }
        assert!(title(&"ä".repeat(200)).is_ok());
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
        let read = |sent: &str| web_address(sent);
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
    fn a_host_is_one_that_a_browser_can_open_and_not_our_own() {
        for (sent, kept) in [
            ("wiki.example.com", "wiki.example.com"),
            ("Wiki.Example.com:443", "wiki.example.com"),
            ("wiki.example.com:", "wiki.example.com"),
            ("wiki.example.com:8443", "wiki.example.com:8443"),
            ("localhost:3000", "localhost:3000"),
            ("localhost:80", "localhost"),
            ("192.0.2.7", "192.0.2.7"),
            ("xn--bcher-kva.example.com", "xn--bcher-kva.example.com"),
        ] {
            assert_eq!(host(sent, Some(ISSUER)), Ok(kept.to_owned()));
        }
        for (bad, says) in [
            ("https://wiki.example.com/a", "Give \"wiki.example.com\""),
            ("wiki.example.com/", "the host alone"),
            ("*.example.com", "in full"),
            ("", "the host alone"),
            (":8443", "the host alone"),
            ("wiki.example.com.", "the host alone"),
            ("-wiki.example.com", "the host alone"),
            ("wiki.example.com:99999", "the host alone"),
            ("wiki.example.com:80:80", "the host alone"),
            ("192.0.2", "the host alone"),
            ("0x7f.1", "the host alone"),
            ("bücher.example.com", "xn--"),
            ("robin@wiki.example.com", "xn--"),
            ("wiki.example.com?", "xn--"),
            ("[::1]", "xn--"),
            ("login.example.com", "a name of its own"),
            ("LOGIN.example.com:8443", "a name of its own"),
        ] {
            let fault = host(bad, Some(ISSUER));
            let fault = fault.unwrap_err();
            assert!(fault.fix.contains(says), "{bad}: {fault:?}");
        }
        let local = |sent: &str| host(sent, Some("http://localhost:8080")).is_ok();
        assert!(local("localhost:3000") && !local("localhost:8080"));
    }

    /// Whatever is kept is found by the same words, and what would be refused as it is written too.
    #[test]
    fn a_host_is_found_however_it_is_typed() {
        for (typed, kept) in [
            ("wiki.example.com", "wiki.example.com"),
            (" Wiki.Example.com ", "wiki.example.com"),
            ("https://wiki.example.com/", "wiki.example.com"),
            ("https://wiki.example.com/a/b?c://d", "wiki.example.com"),
            ("wiki.example.com:443", "wiki.example.com"),
            ("wiki.example.com:", "wiki.example.com"),
            ("wiki.example.com.", "wiki.example.com"),
            ("wiki.example.com.:8443", "wiki.example.com:8443"),
            ("wiki.example.com:8443", "wiki.example.com:8443"),
            ("localhost:80", "localhost"),
            ("localhost:3000", "localhost:3000"),
            ("b\u{fc}cher.example.com", "xn--bcher-kva.example.com"),
            ("B\u{dc}CHER.example.com", "xn--bcher-kva.example.com"),
            ("192.0.2.7", "192.0.2.7"),
        ] {
            assert_eq!(host_of(typed).as_deref(), Some(kept), "{typed}");
            if let Ok(as_sent) = host(typed, None) {
                assert_eq!(as_sent, kept);
            }
        }
        for none in [
            "",
            ".",
            ":8443",
            "https://",
            "wiki.example.com:99999",
            "a b",
        ] {
            assert_eq!(host_of(none), None, "{none}");
        }
    }

    #[test]
    fn a_network_is_whole_and_not_everybody() {
        for (sent, kept) in [
            ("192.0.2.7", "192.0.2.7/32"),
            ("192.0.2.0/24", "192.0.2.0/24"),
            ("10.0.0.0/8", "10.0.0.0/8"),
            ("2001:db8::/32", "2001:db8::/32"),
            ("::1", "::1/128"),
        ] {
            assert_eq!(network(sent), Ok(kept.to_owned()));
        }
        for (bad, says) in [
            ("0.0.0.0/0", "192.0.2.7"),
            ("::/0", "192.0.2.7"),
            ("0.0.0.0/7", "192.0.2.7"),
            ("192.0.2.7/24", "\"192.0.2.0/24\""),
            ("wiki.example.com", "192.0.2.7"),
            ("", "192.0.2.7"),
        ] {
            let fault = network(bad).unwrap_err();
            assert!(fault.fix.contains(says), "{bad}: {fault:?}");
        }
    }

    #[test]
    fn what_is_there_twice_is_found() {
        let list = ["a", "b", "a", "a"].map(str::to_owned);
        assert_eq!(twice(&list).collect::<Vec<_>>(), [2, 3]);
    }
}
