//! Open sign-up: an app that takes in people whom nobody invited (ticket 41, refusal R57).
//!
//! It is off until somebody who manages the app turns it on, and then everybody who comes goes into one
//! organization that is made for them. They show an address first, by six digits that come back in the browser
//! that asked for them. Until then nobody is told anything about the address, whoever has it.

use std::future::Future;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::title::TITLE_LENGTH;
use crate::{
    Acting, AppId, MeansVersion, Mention, NewCustomer, OrganizationId, PersonId, Ref, Role,
    Storage, title,
};

/// An app that takes people in, as whoever is not signed in may know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakesPeople {
    pub app: Mention<AppId>,
    /// What the organization is called that the app belongs to. It sees who uses the app.
    pub owner_title: String,
    /// Where they belong from then on.
    pub into: OrganizationId,
    pub into_title: String,
}

/// Whether people can sign up to an app, as whoever looks after it reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignUpSet {
    pub app: Mention<AppId>,
    /// Since when it is on. None while it is off.
    pub on_since: Option<OffsetDateTime>,
    /// The organization that was made for them, which stays when it is turned off.
    pub into: Option<Mention<OrganizationId>>,
}

/// What the organization is called that is made for whoever signs up to an app.
pub fn customers_of(app_title: &str) -> String {
    let all = format!("Customers of {app_title}");
    let short: String = all.chars().take(TITLE_LENGTH).collect();
    title(&short).unwrap_or(short)
}

/// Digits that came back, by the browser that they were typed in. Whatever takes one looks it up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShownCode {
    pub id: Uuid,
    /// The hash of the browser's cookie.
    pub browser: [u8; 32],
}

/// Whom right digits bring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameTo {
    /// Nobody whom Hallkeep knows. The digits are kept until they have said what they are called, and can be typed
    /// again until then: only the first time says that a letter was answered.
    SignUp { is_first: bool },
    /// Somebody who signs in here already. The digits are used up, and sign them in as a code does.
    SignIn(PersonId, MeansVersion),
}

/// What whoever has shown an address is told before they press the last button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MaySignUp {
    /// As a plain member, or as an invitation there says that is open for the address.
    Yes {
        /// The one that they have shown.
        address: String,
        takes: TakesPeople,
        invited: Option<InvitedThere>,
    },
    /// The app takes nobody any more.
    NotOpen,
    /// Somebody belonged there with the address, or has shown since that it is theirs.
    NotWithThis,
    /// Those digits are over, were used, or are another browser's.
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitedThere {
    pub role: Role,
    /// As whoever invited them wrote it.
    pub name: Option<String>,
}

/// What stands between somebody who is known and signing up to an app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsWhoTheyAre {
    MaySignUp,
    /// See [`crate::SignedUp::GoesByOwner`].
    GoesByOwner,
    /// They belong there already.
    BelongsThere,
    /// They did, and an admin there invites them, or they stay out.
    WasThere,
}

/// What the store does for sign-up. That somebody belongs to an organization in the end is
/// [`Customers::sign_up`](crate::Customers::sign_up).
pub trait SignUps: Storage {
    /// None for an app that takes nobody, whether there is such an app or not.
    fn takes_people(
        &self,
        app: AppId,
    ) -> impl Future<Output = Result<Option<TakesPeople>, Self::Error>> + Send;

    /// Whether somebody can sign up to an app as who they are, where people come into this organization. To be
    /// asked only for a session with a sign-in of its own
    /// ([`Session::has_own_sign_in`](crate::Session::has_own_sign_in)).
    fn as_who_they_are(
        &self,
        person: PersonId,
        app: AppId,
        into: OrganizationId,
    ) -> impl Future<Output = Result<AsWhoTheyAre, Self::Error>> + Send;

    /// To be called once the digits were right, and only then. None when the code does not count any more.
    fn code_to_sign_up_was_right(
        &self,
        code: ShownCode,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<CameTo>, Self::Error>> + Send;

    /// Nothing is changed.
    fn may_sign_up(
        &self,
        code: ShownCode,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<MaySignUp, Self::Error>> + Send;

    fn sign_up_set(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<SignUpSet, Self::Error>> + Send;

    /// Lets people sign up. The first time that takes an organization to make, whose first owner is invited: None
    /// for `new` says that there is none, which is refused when it is needed. An agent waits for a person's word,
    /// whatever its organization lets agents do.
    fn let_people_sign_up(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        new: Option<&NewCustomer>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<SignUpSet>, Self::Error>> + Send;

    /// Nobody new gets in from then on. Whoever is in stays.
    fn let_nobody_sign_up(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<SignUpSet, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_made_for_them_is_called_after_the_app_and_never_too_long() {
        assert_eq!(customers_of("Notes"), "Customers of Notes");
        let long = customers_of(&"n".repeat(200));
        assert_eq!(long.chars().count(), 200);
        assert!(title(&long).is_ok());
    }
}
