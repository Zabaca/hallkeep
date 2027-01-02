//! What the tests that walk the API have to be told of the routes of each ticket. A ticket fills in
//! its own part, so that two of them do not meet in one list.

mod approvals;
mod asking;
mod customers;
mod domains;
mod explain;
mod front_check;
mod look;
mod mail_and_invitations;
mod not_come;
mod of_nobody;
mod organization;
mod outside_logins;
mod plans;
pub mod provisioning;
mod restored;
mod saml_keys;

pub struct Part {
    /// Each route with the permission it needs, in the order in which the API lists them.
    pub needs: &'static str,
    /// What the fixture lacks, as SQL that can be run more than once. `{organization}` in it becomes
    /// the organization's id.
    pub lacks: &'static [&'static str],
    /// What a name in an address, a parameter or a body stands for, with the SQL that finds its id
    /// in the fixture. `{organization}` in it becomes the organization's id.
    pub ids: &'static [(&'static str, &'static str)],
    /// The routes whose example says something the fixture has already: route, field, other text.
    pub instead: &'static [(&'static str, &'static str, &'static str)],
    /// What a route has to be asked with after the `?`, with names in braces as in a path.
    pub queries: &'static [(&'static str, &'static str)],
    /// How many of its routes name something by its id, in the address or in the body.
    pub held: usize,
    /// The routes that take a header, with its name.
    pub headers: &'static [&'static str],
    /// The routes that take away what others name, the smaller things before what holds them.
    pub last: &'static [&'static str],
    /// The codes that its changes may end with when all are made one after the other.
    pub left: &'static [&'static str],
    /// An entry of each kind that it writes to an organization's log. `{id}` becomes an id.
    pub entries: &'static [(&'static str, &'static str)],
}

impl Part {
    const NONE: Self = Self {
        needs: "",
        lacks: &[],
        ids: &[],
        instead: &[],
        queries: &[],
        held: 0,
        headers: &[],
        last: &[],
        left: &[],
        entries: &[],
    };
}

/// In the order of the API's own list.
pub const PARTS: &[Part] = &[
    mail_and_invitations::PART,
    organization::PART,
    customers::PART,
    front_check::PART,
    look::PART,
    plans::PART,
    approvals::PART,
    explain::PART,
    not_come::PART,
    restored::PART,
    of_nobody::PART,
    asking::PART,
    saml_keys::PART,
    outside_logins::PART,
    provisioning::PART,
    domains::PART,
];
