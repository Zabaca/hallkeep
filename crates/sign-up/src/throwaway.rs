//! The domains of addresses that anybody can have for ten minutes.
//!
//! The list is `data/throwaway.txt`, and its head says where it comes from. `scripts/throwaway-domains` makes it
//! anew. It names services that give an address to whoever opens a page. Services that pass letters on to an address
//! that somebody keeps, such as those of Apple, Firefox and DuckDuckGo, are not on it and do not belong there.
//!
//! It stops whoever does not think about it. A domain of one's own costs a few dollars and takes letters for any
//! number of addresses, and no list has it: that is what the limit by domain is for.

use std::collections::BTreeMap;

use hallkeep_core::mail_address;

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
        "Line {0} of the list of throwaway domains is no domain. Write one on each line, such as example.com, or !example.com for one that is to be taken after all. A line with * alone takes in the list that comes with Hallkeep."
    )]
    Line(usize),
    #[error(
        "Line {0} of the list of throwaway domains names a domain that another line says the opposite of. Take one of them out."
    )]
    Both(usize),
    #[error(
        "The list of throwaway domains has more than {MOST_LINES} lines. Hallkeep reads no more."
    )]
    TooLong,
}

impl WrongList {
    pub fn code(self) -> &'static str {
        match self {
            Self::Line(_) => "throwaway_line_wrong",
            Self::Both(_) => "throwaway_line_twice",
            Self::TooLong => "throwaway_too_long",
        }
    }
}

impl Throwaway {
    /// What an operator writes, one on each line: `*` for the list that comes with the program, a domain to add, or
    /// `!` and a domain that is taken after all. In any order, since the operator's word on a domain goes before the
    /// list's. What follows a `#` is not read.
    pub fn with(text: &str) -> Result<Self, WrongList> {
        let mut list = Self::default();
        for (line, number) in text.lines().zip(1..) {
            if number > MOST_LINES {
                return Err(WrongList::TooLong);
            }
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            if line == "*" {
                list.ships = true;
                continue;
            }
            let (named, is_throwaway) = line
                .strip_prefix('!')
                .map_or((line, true), |of| (of, false));
            // Written as in an address, so that both are found alike.
            let domain = mail_address(&format!("a@{}", named.trim()));
            let domain = domain.map_err(|_| WrongList::Line(number))?;
            let domain = domain.strip_prefix("a@").unwrap_or_default().to_owned();
            if list.own.insert(domain, is_throwaway) == Some(!is_throwaway) {
                return Err(WrongList::Both(number));
            }
        }
        Ok(list)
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
            "# ours\n\n*\nbad.example\r\n !mailinator.com # a customer tests with it\nx.mailinator.com\nBÜCHER.example",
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
        ] {
            assert_eq!(Throwaway::with(text).unwrap_err(), wrong, "{text:?}");
            let code = match wrong {
                WrongList::Line(_) => "throwaway_line_wrong",
                WrongList::Both(_) => "throwaway_line_twice",
                WrongList::TooLong => "throwaway_too_long",
            };
            assert_eq!(wrong.code(), code);
        }
        assert!(Throwaway::with(&"\n".repeat(MOST_LINES)).is_ok());
        let long = "\n".repeat(MOST_LINES + 1);
        assert_eq!(Throwaway::with(&long).unwrap_err(), WrongList::TooLong);
    }
}
