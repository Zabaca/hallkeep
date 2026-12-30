//! The domains of addresses that anybody can have for ten minutes.
//!
//! The list is `data/throwaway.txt`, and its head says where it comes from. `scripts/throwaway-domains` makes it
//! anew. It names services that give an address to whoever opens a page. Those of Apple, Firefox and DuckDuckGo, which
//! pass letters on to an address that somebody keeps, are not on it. A few smaller ones are, such as `e4ward.com`, so
//! nobody may be told that letters to their address reach nobody.
//!
//! It stops whoever does not think about it. A domain of one's own costs a few dollars and takes letters for any
//! number of addresses, and no list has it: that is what the limit by domain is for.

use std::collections::BTreeMap;

use hallkeep_core::mail_address;

use crate::domains::bought;

/// Sorted by their bytes, one on each line, after lines that begin with `#`.
const SHIPPED: &str = include_str!("../data/throwaway.txt");

/// How many lines an operator's own list may have.
pub const MOST_LINES: usize = 100_000;

/// Which domains are taken for throwaway ones: none, until the operator says so.
#[derive(Clone, Debug, Default)]
pub struct Throwaway {
    ships: bool,
    /// What the operator says of a domain, and of all below it.
    own: BTreeMap<String, bool>,
}

/// An operator's list that cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WrongList {
    #[error(
        "Line {0} is no domain. Write one on each line, such as example.com. Among throwaway domains, !example.com is one that is taken after all, and a line with * alone takes in the list that comes with Hallkeep."
    )]
    Line(usize),
    #[error(
        "Line {0} names a domain that another line says the opposite of. Take one of them out."
    )]
    Both(usize),
    #[error(
        "Line {0} is an ending under which domains are sold, such as com or co.uk. It would count for everybody there. Name the domains themselves."
    )]
    Ending(usize),
    #[error("It has more than {MOST_LINES} lines. Hallkeep reads no more.")]
    TooLong,
}

impl WrongList {
    pub fn code(self) -> &'static str {
        match self {
            Self::Line(_) => "domain_line_wrong",
            Self::Both(_) => "domain_line_twice",
            Self::Ending(_) => "domain_line_ending",
            Self::TooLong => "domain_list_too_long",
        }
    }
}

/// The lines of an operator's list that say something, each with its number.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = (Result<usize, WrongList>, &str)> {
    // Some editors write a mark before the first line that nobody sees.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let all = text.lines().zip(1..=MOST_LINES + 1);
    all.filter_map(|(line, number)| {
        if number > MOST_LINES {
            return Some((Err(WrongList::TooLong), line));
        }
        let line = line.split('#').next().unwrap_or_default().trim();
        (!line.is_empty()).then_some((Ok(number), line))
    })
}

/// A domain as it stands in an address, or None when it is none, or a whole ending under which others buy theirs.
pub fn domain(text: &str) -> Option<String> {
    domain_on(text.trim(), 0).ok()
}

/// Written as in an address, so that both are found alike.
pub(crate) fn domain_on(line: &str, number: usize) -> Result<String, WrongList> {
    let domain = mail_address(&format!("a@{line}")).map_err(|_| WrongList::Line(number))?;
    let domain = domain.strip_prefix("a@").unwrap_or_default().to_owned();
    match bought(&domain) {
        Some(_) => Ok(domain),
        None => Err(WrongList::Ending(number)),
    }
}

impl Throwaway {
    /// What an operator writes, one on each line: `*` for the list that comes with the program, a domain to add, or
    /// `!` and a domain that is taken after all. In any order, since the operator's word on a domain goes before the
    /// list's. What follows a `#` is not read.
    pub fn with(text: &str) -> Result<Self, WrongList> {
        let mut list = Self::default();
        for (number, line) in lines(text) {
            let number = number?;
            if line == "*" {
                list.ships = true;
                continue;
            }
            let (named, is_throwaway) = line
                .strip_prefix('!')
                .map_or((line, true), |of| (of, false));
            let domain = domain_on(named.trim(), number)?;
            if list.own.insert(domain, is_throwaway) == Some(!is_throwaway) {
                return Err(WrongList::Both(number));
            }
        }
        Ok(list)
    }

    /// The same, with the list that comes with the program taken in.
    pub(crate) fn with_what_ships(&self) -> Self {
        Self {
            ships: true,
            ..self.clone()
        }
    }

    /// Whether an address, as [`mail_address`] gives it, is of such a domain or of one below it. What is said of the
    /// nearest counts, and the operator's word before the list's.
    pub fn has(&self, address: &str) -> bool {
        let domain = address
            .rsplit_once('@')
            .map_or(address, |(_, domain)| domain);
        let mut above = Some(domain);
        while let Some(domain) = above {
            if let Some(is_throwaway) = self.own.get(domain) {
                return *is_throwaway;
            }
            if self.ships && is_shipped(domain) {
                return true;
            }
            above = domain.split_once('.').map(|(_, above)| above);
        }
        false
    }
}

/// Looked up in the text as it is, so that it takes no memory of its own.
fn is_shipped(domain: &str) -> bool {
    let mut rest = SHIPPED;
    while !rest.is_empty() {
        // From the middle to the beginning of its line.
        let middle = rest.floor_char_boundary(rest.len() / 2);
        let (before, _) = rest.split_at(middle);
        let begins = before.rfind('\n').map_or(0, |end| end + 1);
        let (before, from) = rest.split_at(begins);
        let (line, after) = from.split_once('\n').unwrap_or((from, ""));
        rest = match domain.cmp(line) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => before,
            std::cmp::Ordering::Greater => after,
        };
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(domain: &str) -> String {
        mail_address(&format!("mary.smith@{domain}")).unwrap()
    }

    /// Or a domain would stand there and not be found.
    #[test]
    fn every_domain_that_is_shipped_is_found() {
        let lines: Vec<_> = SHIPPED.lines().collect();
        assert!(lines.is_sorted_by(|one, next| one < next || one.starts_with('#')));
        let domains = lines.iter().filter(|line| !line.starts_with('#'));
        let mut count = 0;
        for domain in domains {
            assert!(is_shipped(domain), "{domain}");
            // Kept as an address has it, or it would never be the same as one.
            assert_eq!(of(domain), format!("mary.smith@{domain}"));
            // Or everybody under it would be turned away. These two only look like an ending of a country.
            let is_one = bought(domain).is_none() && !["co.cc", "gob.re"].contains(domain);
            assert!(!is_one, "{domain} is an ending");
            count += 1;
        }
        assert!(count > 10_000, "{count}");
        for not in [
            "",
            "#",
            "0",
            "zzz",
            "example.com",
            "mailinator.co",
            "ailinator.com",
        ] {
            assert!(!is_shipped(not), "{not}");
        }
    }

    /// Refusal R46.
    #[test]
    fn a_throwaway_address_is_known_by_its_domain_and_by_all_above_it() {
        let list = Throwaway::with("*").unwrap();
        for domain in [
            "mailinator.com",
            "MAILINATOR.com",
            "a.b.mailinator.com",
            "yopmail.com",
        ] {
            assert!(list.has(&of(domain)), "{domain}");
        }
        for domain in [
            "example.com",
            "examplemailinator.com",
            "mailinator.com.example.com",
            "com",
        ] {
            assert!(!list.has(&of(domain)), "{domain}");
        }
        assert!(!list.has("mailinator.com@example.com"));
    }

    /// Whoever hides their address behind one of these has another one, and reads what comes.
    #[test]
    fn nobody_is_turned_away_for_an_address_that_passes_letters_on() {
        let list = Throwaway::with("*").unwrap();
        for domain in [
            "privaterelay.appleid.com",
            "icloud.com",
            "mozmail.com",
            "duck.com",
            "simplelogin.com",
            "aleeas.com",
            "anonaddy.com",
            "passmail.net",
            "gmail.com",
            "googlemail.com",
            "outlook.com",
            "hotmail.com",
            "live.com",
            "yahoo.com",
            "proton.me",
            "protonmail.com",
            "tuta.com",
            "fastmail.com",
            "gmx.de",
            "web.de",
            "mail.ru",
            "qq.com",
            "163.com",
        ] {
            assert!(!list.has(&of(domain)), "{domain}");
        }
    }

    #[test]
    fn nobody_is_turned_away_until_the_operator_says_so() {
        for list in [Throwaway::default(), Throwaway::with("# *\n").unwrap()] {
            assert!(!list.has(&of("mailinator.com")));
        }
    }

    #[test]
    fn an_operator_adds_to_the_list_and_takes_out_of_it() {
        let list = Throwaway::with(
            "\u{feff}bad.example\n# ours\n\n*\nworse.example\r\n !mailinator.com # a customer tests with it\nx.mailinator.com\nBÜCHER.example",
        )
        .unwrap();
        for (domain, is_throwaway) in [
            ("bad.example", true),
            ("a.bad.example", true),
            ("mailinator.com", false),
            ("a.mailinator.com", false),
            ("x.mailinator.com", true),
            ("bücher.example", true),
            ("yopmail.com", true),
        ] {
            assert_eq!(list.has(&of(domain)), is_throwaway, "{domain}");
        }
        let own_alone = Throwaway::with("bad.example").unwrap();
        assert!(own_alone.has(&of("bad.example")));
        assert!(!own_alone.has(&of("mailinator.com")));
    }

    #[test]
    fn a_list_that_cannot_be_read_is_told_by_its_line() {
        for (text, wrong) in [
            ("good.example\nno domain", WrongList::Line(2)),
            ("!*", WrongList::Line(1)),
            ("*.example.com", WrongList::Line(1)),
            ("someone@example.com", WrongList::Line(1)),
            ("!", WrongList::Line(1)),
            ("a.example\n\n!a.example", WrongList::Both(3)),
            ("a.example\nco.uk", WrongList::Ending(2)),
            ("!com", WrongList::Ending(1)),
        ] {
            assert_eq!(Throwaway::with(text).unwrap_err(), wrong, "{text:?}");
            let code = match wrong {
                WrongList::Line(_) => "domain_line_wrong",
                WrongList::Both(_) => "domain_line_twice",
                WrongList::Ending(_) => "domain_line_ending",
                WrongList::TooLong => "domain_list_too_long",
            };
            assert_eq!(wrong.code(), code);
        }
        assert!(Throwaway::with(&"\n".repeat(MOST_LINES)).is_ok());
        let long = "\n".repeat(MOST_LINES + 1);
        assert_eq!(Throwaway::with(&long).unwrap_err(), WrongList::TooLong);
    }
}
