//! The login at Google or GitHub of whoever makes an app, opened to the customers of that app (ticket 44, part 6,
//! refusals R51 and R60).
//!
//! It proves something to one customer at a time, which has said in its own rules that it takes it
//! ([`Method::OutsideLoginOfApp`](crate::Method)). Nobody can open one with an address that somebody typed: whoever
//! runs that server could come in as anybody at every customer.

use time::OffsetDateTime;

use crate::{
    Acting, AppId, Connected, FullySignedIn, KnownServer, MeansVersion, OrganizationId,
    OutsideAccount, OutsideLogin, OutsideLoginId, OutsideLoginSettings, PersonId, Ref, Storage,
    UnknownAccount,
};

/// The app that somebody is on the way to, to whose customers the login is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtApp {
    pub app: AppId,
    /// The customer that the app or they themselves named. Then no other counts.
    pub named: Option<OrganizationId>,
}

/// Whom an account is known as at the customers of an app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnownAtApp {
    pub person: PersonId,
    pub version: MeansVersion,
    /// The login as the customer takes it that they get in at. None where no customer of theirs does.
    pub takes: Option<OutsideLogin>,
}

/// The account that somebody new brings as they sign up, which goes in with them or keeps them out.
#[derive(Clone, Copy)]
pub struct ByAccount<'a> {
    pub unknown: &'a UnknownAccount,
    pub account: &'a OutsideAccount,
    /// What the other server says. It stands in the customer's log and nowhere else.
    pub address: Option<&'a str>,
}

/// What becomes of a login for the customers of an app.
#[derive(Clone, Copy, Debug)]
pub enum ToCustomers<'a> {
    /// Opened, if its server is one of these. Outside a test that is [`KnownServer::TRIED`].
    Open(&'a [KnownServer]),
    Closed,
}

pub trait CustomerLogins: Storage {
    /// Opens a login that is on to the customers of an app, or closes it again: then all that it proved to them is
    /// gone, until it is opened again. A customer that is made from then on begins with rules that take it.
    fn open_to_customers(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        app: &Ref<AppId>,
        to: ToCustomers<'_>,
    ) -> impl Future<Output = Result<OutsideLoginSettings, Self::Error>> + Send;

    /// Whose account this is at the customers of the login's apps. It notes that it was used where it gets them in.
    fn person_at_app(
        &self,
        login: OutsideLogin,
        account: &OutsideAccount,
        at: AtApp,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<KnownAtApp>, Self::Error>> + Send;

    /// The login as the customer takes it that this person belongs to: the one that was named, or the one that they
    /// opened the app through last, or have belonged to for the longest. With what that one is called.
    fn customer_of(
        &self,
        person: PersonId,
        login: OutsideLogin,
        at: AtApp,
    ) -> impl Future<Output = Result<Option<(String, OutsideLogin)>, Self::Error>> + Send;

    /// Whether this customer takes the login as it is now.
    fn customer_takes(
        &self,
        customer: OrganizationId,
        login: OutsideLogin,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// As [`OutsidePeople::connect_account`](crate::OutsidePeople), at the customer that
    /// [`Self::customer_of`] says.
    fn connect_at_customer(
        &self,
        by: &FullySignedIn,
        new: ByAccount<'_>,
        at: AtApp,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Connected, Self::Error>> + Send;
}
