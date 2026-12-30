//! Domains that an organization shows to be its own, by a record that only whoever holds the domain can set in
//! DNS (ticket 42g). Nothing here asks DNS or keeps anything: that is [`ReadsRecords`] and [`Domains`].

use crate::Storage;
use std::future::Future;
use std::pin::Pin;

use time::{Duration, OffsetDateTime};

use crate::Acting;

/// The name before the domain at which the record stands.
const LABEL: &str = "_hallkeep";
/// What the value of the record begins with.
const PREFIX: &str = "hallkeep-domain=";
/// A domain counts while its record was seen this long ago at most. So a name server that is away for a day
/// changes nothing, and a domain that was sold stops counting after three days.
pub const SEEN_WITHIN: Duration = Duration::hours(72);
/// How far apart two looks at one domain are.
pub const LOOKS_APART: Duration = Duration::minutes(1);
/// How many domains one organization has at most.
pub const MOST_DOMAINS: usize = 10;

/// A domain as it is kept: lower case, without the dot at the end, in the letters that DNS has.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DomainName(String);

impl DomainName {
    /// None for what is no domain of at least two labels: an address, a single label, a number, or letters that DNS
    /// writes in another way (`xn--…`).
    pub fn of(typed: &str) -> Option<Self> {
        let typed = typed.trim();
        let typed = typed.strip_suffix('.').unwrap_or(typed);
        let name = typed.to_ascii_lowercase();
        let labels: Vec<&str> = name.split('.').collect();
        let is_label = |label: &&str| {
            (1..=63).contains(&label.len())
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        };
        let ends_in_a_number = labels
            .last()
            .is_some_and(|last| last.bytes().all(|byte| byte.is_ascii_digit()));
        // With the label before it, the name of the record is still one that DNS can carry.
        let fits = name.len() + LABEL.len() < 253;
        (labels.len() > 1 && labels.iter().all(is_label) && !ends_in_a_number && fits)
            .then_some(Self(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Where the record stands, as a whole name.
    pub fn record(&self) -> String {
        format!("{LABEL}.{}", self.0)
    }
}

impl std::fmt::Display for DomainName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The value that the record of one organization has. It is no secret: it stands in DNS for anybody to read.
///
/// It names the server that asks for it, by the host of its address, so that whoever runs another cannot hand
/// somebody the value of an organization there and have it count there.
pub fn record_value(server: &str, random: u128) -> String {
    let host = server.split_once("://").map_or(server, |(_, rest)| rest);
    let host = host.split('/').next().unwrap_or(host).to_ascii_lowercase();
    format!("{PREFIX}{host}/{random:032x}")
}

/// What the last look at DNS found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// The record with this organization's value.
    Here,
    /// Nothing under that name.
    NoRecord,
    /// Records, none of them with this value.
    OtherValues,
    /// The name server did not answer in time, or what it sent could not be read.
    NoAnswer,
}

impl Found {
    /// What is there, of what was read at the name.
    pub fn among(read: Result<&[String], NotAnswered>, value: &str) -> Self {
        match read {
            Ok(all) if all.iter().any(|one| one == value) => Self::Here,
            Ok([]) => Self::NoRecord,
            Ok(_) => Self::OtherValues,
            Err(NotAnswered) => Self::NoAnswer,
        }
    }
}

/// One domain of one organization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnDomain {
    pub domain: DomainName,
    pub value: String,
    pub added_at: OffsetDateTime,
    pub looked_at: Option<OffsetDateTime>,
    pub found: Option<Found>,
    /// When the record was last there.
    pub seen_at: Option<OffsetDateTime>,
    /// People with an address there can join without being invited, while it is proven.
    pub joins: bool,
}

impl OwnDomain {
    pub fn is_proven(&self, now: OffsetDateTime) -> bool {
        self.seen_at.is_some_and(|seen| now - seen <= SEEN_WITHIN)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DomainFailure {
    #[error("this is no domain")]
    NotADomain,
    /// Addresses there belong to people who have nothing to do with each other, or to nobody for long.
    #[error("nobody can show that this domain is theirs alone")]
    ForAnybody,
    #[error("the organization has this domain already")]
    HasIt,
    #[error("the organization has as many domains as it can have")]
    TooMany,
    #[error("this domain was looked at just now")]
    LookedJustNow,
    #[error("the organization has had its domains looked at too often")]
    LookedOften,
    #[error("nobody joins by a domain that is not proven")]
    NotProven,
}

/// The domain of an address, as it would stand here. None where it is nothing that can be added.
pub fn domain_of(address: &str) -> Option<DomainName> {
    DomainName::of(address.rsplit_once('@')?.1)
}

/// What Hallkeep keeps of them.
pub trait Domains: Storage {
    fn domains(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<Vec<OwnDomain>, Self::Error>> + Send;

    fn add_domain(
        &self,
        by: &Acting,
        domain: &DomainName,
        value: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<OwnDomain, Self::Error>> + Send;

    /// Says that somebody is about to look, so that two at once, or one right after the other, are one. It refuses
    /// with [`DomainFailure::LookedJustNow`].
    fn begin_look(
        &self,
        by: &Acting,
        domain: &DomainName,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<OwnDomain, Self::Error>> + Send;

    /// Keeps what was found when `asked` was looked for. Nothing is kept where the domain has another value by
    /// now, having been removed and added again meanwhile.
    fn looked(
        &self,
        by: &Acting,
        domain: &DomainName,
        asked: &str,
        found: Found,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<OwnDomain, Self::Error>> + Send;

    /// Lets people with an address there join, or no longer. Turning it on takes a proven domain, and of whoever
    /// is signed in a sign-in from the last minutes.
    fn set_joins(
        &self,
        by: &Acting,
        domain: &DomainName,
        joins: bool,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<OwnDomain, Self::Error>> + Send;

    fn remove_domain(
        &self,
        by: &Acting,
        domain: &DomainName,
    ) -> impl Future<Output = Result<OwnDomain, Self::Error>> + Send;
}

/// The name server did not answer in time, or what it sent could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAnswered;

/// The look at DNS, and the domains that nobody can have for their own.
pub trait ReadsRecords: Send + Sync {
    /// The text of each `TXT` record at this whole name. No record at all is an empty list.
    fn texts<'a>(
        &'a self,
        name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, NotAnswered>> + Send + 'a>>;

    /// Whether this is a mail service for anybody, a domain whose addresses are thrown away, or one that whoever
    /// runs Hallkeep has named as either.
    fn is_for_anybody(&self, domain: &DomainName) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_domain_is_two_labels_or_more_in_the_letters_of_dns() {
        for (typed, kept) in [
            ("lakeside.example", "lakeside.example"),
            (" Lakeside.EXAMPLE. ", "lakeside.example"),
            ("mail.lake-side.co.uk", "mail.lake-side.co.uk"),
            ("xn--bcher-kva.example", "xn--bcher-kva.example"),
        ] {
            assert_eq!(DomainName::of(typed).unwrap().as_str(), kept, "{typed}");
        }
        let long_label = format!("{}.example", "a".repeat(64));
        let long_name = format!("{}example", "abcdefghi.".repeat(25));
        for typed in [
            "",
            "example",
            "kim@lakeside.example",
            "lakeside.example/path",
            "lake side.example",
            "-lakeside.example",
            "lakeside-.example",
            "lakeside..example",
            ".lakeside.example",
            "192.168.0.1",
            "bücher.example",
            "_hallkeep.lakeside.example",
            "*.lakeside.example",
            long_label.as_str(),
            long_name.as_str(),
        ] {
            assert_eq!(DomainName::of(typed), None, "{typed}");
        }
    }

    #[test]
    fn only_the_whole_value_counts() {
        let value = record_value("https://id.northwind.example", 7);
        assert_eq!(
            value,
            "hallkeep-domain=id.northwind.example/00000000000000000000000000000007"
        );
        let found = |all: &[&str]| {
            let all: Vec<String> = all.iter().map(|&one| one.to_owned()).collect();
            Found::among(Ok(&all), &value)
        };
        assert_eq!(found(&["v=spf1 -all", &value]), Found::Here);
        assert_eq!(found(&[]), Found::NoRecord);
        let longer = format!("{value}0");
        let upper = value.to_ascii_uppercase();
        let spaced = format!(" {value}");
        // The same number, as another server would ask for it.
        let elsewhere = record_value("https://id.lakeside.example", 7);
        let others = [&longer, &upper, &spaced, &elsewhere];
        for other in others.map(String::as_str).into_iter().chain([PREFIX]) {
            assert_eq!(found(&[other]), Found::OtherValues, "{other}");
        }
        assert_eq!(Found::among(Err(NotAnswered), &value), Found::NoAnswer);
    }

    #[test]
    fn it_counts_while_the_record_was_seen_within_three_days() {
        let at = OffsetDateTime::UNIX_EPOCH + Duration::days(20_000);
        let mut domain = OwnDomain {
            domain: DomainName::of("lakeside.example").unwrap(),
            value: record_value("https://id.northwind.example", 1),
            added_at: at,
            looked_at: None,
            found: None,
            seen_at: None,
            joins: false,
        };
        assert!(!domain.is_proven(at));
        domain.seen_at = Some(at);
        assert!(domain.is_proven(at + Duration::hours(72)));
        assert!(!domain.is_proven(at + Duration::hours(72) + Duration::SECOND));
    }
}
