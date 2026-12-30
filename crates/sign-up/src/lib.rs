//! What stands before a sign-up that anybody can make: the domains whose addresses are thrown away, and which
//! addresses are counted as one.
//! It has no clock, no database and no pages.
//!
//! [`Throwaway`] says whether an address is of a domain on the list. It is asked **before** it is looked up whether
//! anybody has the address, so that the answer says nothing of that (refusal R13).
//!
//! A sum that the browser works out before a sign-up was built, measured and left out, since it holds up no script
//! that means it: ticket 41, "Result of 41a".

mod domains;
mod throwaway;

pub use domains::{Shared, mailbox};
pub use throwaway::{MOST_LINES, Throwaway, WrongList, domain};

/// What an operator says of the domains of whoever signs up.
#[derive(Clone, Debug, Default)]
pub struct Domains {
    pub throwaway: Throwaway,
    pub shared: Shared,
}

impl Domains {
    /// Whether nobody can have this domain to themselves: an ending under which others are sold, a mail service for
    /// anybody, a domain whose addresses are thrown away, or what is below one of these. The list that ships counts
    /// here also where the operator did not turn it on for sign-ups, and a line of theirs that takes a domain back
    /// still does.
    pub fn is_for_anybody(&self, domain: &str) -> bool {
        domains::bought(domain).is_none()
            || self.shared.has(domain)
            || self.throwaway.with_what_ships().has(domain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_has_a_domain_for_anybody_to_themselves() {
        let own = Domains {
            throwaway: Throwaway::with("thrown.example\n!mailinator.com").unwrap(),
            shared: Shared::with("provider.example").unwrap(),
        };
        for domain in [
            "co.uk",
            "gmail.com",
            "mail.gmail.com",
            "provider.example",
            "home.provider.example",
            "thrown.example",
            "a.thrown.example",
            "yopmail.com",
        ] {
            assert!(own.is_for_anybody(domain), "{domain}");
        }
        for domain in [
            "lakeside.example",
            "lakeside.co.uk",
            "notgmail.com",
            "mailinator.com",
        ] {
            assert!(!own.is_for_anybody(domain), "{domain}");
        }
    }
}
