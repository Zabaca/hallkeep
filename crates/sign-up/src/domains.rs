//! Which addresses count as one where sign-ups are counted. Nothing of this changes the address that is kept.

use std::collections::BTreeSet;

use crate::throwaway::{WrongList, domain_on};

/// Whose addresses belong to people who have nothing to do with each other, so that nobody is held up for having the
/// same domain as others: the large mail services. An operator adds to them.
const SHARED: &[&str] = &[
    "126.com",
    "163.com",
    "aol.com",
    "att.net",
    "bol.com.br",
    "btinternet.com",
    "comcast.net",
    "daum.net",
    "duck.com",
    "fastmail.com",
    "free.fr",
    "freenet.de",
    "gmail.com",
    "gmx.at",
    "gmx.ch",
    "gmx.com",
    "gmx.de",
    "gmx.net",
    "googlemail.com",
    "hanmail.net",
    "hey.com",
    "hotmail.co.uk",
    "hotmail.com",
    "hotmail.de",
    "hotmail.es",
    "hotmail.fr",
    "hotmail.it",
    "icloud.com",
    "laposte.net",
    "libero.it",
    "live.co.uk",
    "live.com",
    "live.fr",
    "live.nl",
    "mac.com",
    "mail.com",
    "mail.ru",
    "me.com",
    "mozmail.com",
    "msn.com",
    "naver.com",
    "orange.fr",
    "outlook.com",
    "outlook.de",
    "outlook.es",
    "outlook.fr",
    "passmail.net",
    "pm.me",
    "privaterelay.appleid.com",
    "proton.me",
    "protonmail.com",
    "qq.com",
    "rediffmail.com",
    "sbcglobal.net",
    "sfr.fr",
    "simplelogin.com",
    "t-online.de",
    "tuta.com",
    "tutanota.com",
    "uol.com.br",
    "verizon.net",
    "virgilio.it",
    "wanadoo.fr",
    "web.de",
    "yahoo.co.in",
    "yahoo.co.jp",
    "yahoo.co.uk",
    "yahoo.com",
    "yahoo.com.br",
    "yahoo.de",
    "yahoo.es",
    "yahoo.fr",
    "yahoo.it",
    "yandex.com",
    "yandex.ru",
    "ymail.com",
    "zoho.com",
];

/// What stands before the last dot in the endings of countries under which others are sold, such as `co.uk`. The whole
/// list of endings has ten thousand and changes each week. What is not here counts as one domain, so people at a
/// rare ending wait for each other when hundreds of them come at once.
const BELOW_A_COUNTRY: &[&str] = &[
    "ac", "co", "com", "edu", "go", "gob", "gouv", "gov", "ltd", "mil", "ne", "net", "nom", "or",
    "org", "plc", "sch", "school",
];

/// The part of a domain that somebody has bought, since whoever has it makes any number below it. None where it is
/// an ending under which others are sold.
pub(crate) fn bought(domain: &str) -> Option<&str> {
    let (above, last) = domain.rsplit_once('.')?;
    let before = above.rsplit_once('.').map_or(above, |(_, before)| before);
    let is_below_a_country = last.len() == 2 && BELOW_A_COUNTRY.contains(&before);
    let rest = if is_below_a_country {
        above.rsplit_once('.')?.0
    } else {
        above
    };
    let begins = rest.rfind('.').map_or(0, |dot| dot + 1);
    domain.get(begins..)
}

/// The mailbox that an address is of, as far as anybody can see from outside. Many addresses lead to one: what follows
/// a `+` is for its owner to sort by, and Google takes no notice of dots.
pub fn mailbox(address: &str) -> String {
    let address = address.to_lowercase();
    let (name, domain) = address.rsplit_once('@').unwrap_or((&address, ""));
    let name = name.split_once('+').map_or(name, |(name, _)| name);
    match domain {
        "gmail.com" | "googlemail.com" => format!("{}@gmail.com", name.replace('.', "")),
        _ => format!("{name}@{domain}"),
    }
}

/// The domains whose addresses are not counted together.
#[derive(Clone, Debug, Default)]
pub struct Shared {
    own: BTreeSet<String>,
}

impl Shared {
    /// What an operator adds, a domain on each line. What follows a `#` is not read.
    pub fn with(text: &str) -> Result<Self, WrongList> {
        let mut own = BTreeSet::new();
        for (number, line) in crate::throwaway::lines(text) {
            let number = number?;
            own.insert(domain_on(line, number)?);
        }
        Ok(Self { own })
    }

    /// Whether this domain, or one above it, is a mail service for anybody.
    pub(crate) fn has(&self, domain: &str) -> bool {
        let mut above = Some(domain);
        while let Some(domain) = above {
            if SHARED.contains(&domain) || self.own.contains(domain) {
                return true;
            }
            above = domain.split_once('.').map(|(_, above)| above);
        }
        false
    }

    /// What the addresses at one domain are counted under together. None for those of a mail service that anybody can
    /// have an address at.
    pub fn counted<'a>(&self, address: &'a str) -> Option<&'a str> {
        let (_, domain) = address.rsplit_once('@')?;
        let mut above = Some(domain);
        while let Some(domain) = above {
            if SHARED.binary_search(&domain).is_ok() || self.own.contains(domain) {
                return None;
            }
            above = domain.split_once('.').map(|(_, above)| above);
        }
        Some(bought(domain).unwrap_or(domain))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Throwaway;

    #[test]
    fn many_spellings_of_one_mailbox_are_one() {
        for (address, is_of) in [
            ("robin@example.com", "robin@example.com"),
            ("Robin+notes@Example.com", "robin@example.com"),
            ("robin+a+b@example.com", "robin@example.com"),
            ("r.o.b.i.n+x@gmail.com", "robin@gmail.com"),
            ("ro.bin@googlemail.com", "robin@gmail.com"),
            // Elsewhere these are two people.
            ("ro.bin@example.com", "ro.bin@example.com"),
            ("+robin@example.com", "@example.com"),
        ] {
            assert_eq!(mailbox(address), is_of, "{address}");
        }
    }

    #[test]
    fn whoever_has_a_domain_has_all_below_it() {
        for (domain, counted) in [
            ("example.com", "example.com"),
            ("a.b.example.com", "example.com"),
            ("mail.example.co.uk", "example.co.uk"),
            ("example.co.uk", "example.co.uk"),
            ("a.example.de", "example.de"),
            // Three letters are a domain like any other.
            ("mail.abc.de", "abc.de"),
            ("co.example.com", "example.com"),
            ("co.uk", "co.uk"),
            ("localhost", "localhost"),
        ] {
            let address = format!("robin@{domain}");
            assert_eq!(Shared::default().counted(&address), Some(counted));
        }
        for ending in ["com", "co.uk", "com.br"] {
            assert_eq!(bought(ending), None, "{ending}");
        }
    }

    #[test]
    fn people_at_a_large_mail_service_are_not_counted_together() {
        assert!(SHARED.is_sorted());
        let throwaway = Throwaway::with("*").unwrap();
        for domain in SHARED {
            let address = format!("robin@{domain}");
            assert_eq!(Shared::default().counted(&address), None, "{domain}");
            assert!(!throwaway.has(&address), "{domain}");
        }
        let own = Shared::with("\u{feff}# ours\nUniversity.example\n").unwrap();
        for domain in ["university.example", "law.university.example", "gmail.com"] {
            assert_eq!(own.counted(&format!("robin@{domain}")), None, "{domain}");
        }
        assert_eq!(own.counted("robin@a.example"), Some("a.example"));
        assert_eq!(own.counted("robin@notgmail.com"), Some("notgmail.com"));
        assert_eq!(Shared::with("co.uk").unwrap_err(), WrongList::Ending(1));
        assert_eq!(Shared::with("*").unwrap_err(), WrongList::Line(1));
    }
}
