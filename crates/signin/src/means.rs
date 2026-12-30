//! The other ways to sign in, the second step, recovery codes, and a person's page about their own
//! (ticket 12). What can go wrong on these pages is a [`Told`](crate::problem::Told) of this module's
//! own.
//!
//! All of it works without a script. A page that a form leads back to says beside the field what was
//! wrong, and the pages between two steps say the same whoever is there: nothing is looked up for them.

use axum::Router;
use axum::http::StatusCode;
use axum::routing::{get, post};
use hallkeep_core::SetUp;

use crate::problem::{Problem, Told};
use crate::sign_in::Own;
use crate::site::Here;
use crate::{App, Storage};

pub mod code;
mod own;
mod password;
mod said;
mod second_step;

pub use own::{
    FRESH_FOR, NotFresh, Said, fresh, fresh_to_change, next_shown, page_for, who_is_fresh,
};
pub use password::{New, new_password};
pub use second_step::{check, in_form, wrong_code};

/// What was kept for the second step is not there: it is too old, was used, or is another browser's. Or
/// what they showed was taken away or replaced while they were at it.
const FIRST_STEP_OVER: Told = Told {
    status: StatusCode::CONFLICT,
    code: "first_step_over",
    title: "That took too long, or does not work any more",
    detail: "You were not signed in. Go back to the sign-in page and begin again.",
};

/// The same for someone who is signed in here already, as themselves or as someone else.
const FIRST_STEP_OVER_INSIDE: Told = Told {
    detail: "This page did nothing, and you are signed in as you were before. To sign in as someone else, sign out first and begin again.",
    ..FIRST_STEP_OVER
};

impl<S: Storage> App<S> {
    pub async fn first_step_over(&self, here: &Here) -> Result<Problem, Problem> {
        let is_in = here.session(self).await?.is_some();
        Ok(Problem::from(if is_in {
            &FIRST_STEP_OVER_INSIDE
        } else {
            &FIRST_STEP_OVER
        }))
    }
}

/// They have nothing more to show, and what they showed is not enough.
const NOT_ENOUGH: Told = Told {
    status: StatusCode::FORBIDDEN,
    code: "means_not_enough",
    title: "You need someone's help to go on",
    detail: "This takes two things that show it is you, and you have only one of them here. Ask an admin of your organization to start a recovery for you, and if you belong to several, an admin of each. You then get a link by email. If nobody there can, or no mail is sent here, ask whoever runs Hallkeep: with the command \"hallkeep recover-owner\" they let an owner back in, who can then help you.",
};

const LAST_WAY_IN: Told = Told {
    status: StatusCode::CONFLICT,
    code: "last_way_in",
    title: "This is your last way in",
    detail: "Nothing was removed. Without it you could not sign in any more, or not to every organization of yours. Add another way first, such as a passkey, and then remove this one.",
};

const LAST_NAMED_OWNER: Told = Told {
    status: StatusCode::CONFLICT,
    code: "last_named_owner",
    title: "Without this passkey no owner gets in when the outside login is away",
    detail: "Nothing was removed. Everybody in one of your organizations comes through its outside login, and you are the last owner who can come in with a passkey instead. Add another passkey first. Or name another owner in the sign-in rules there, one who has a passkey. Then remove this one.",
};

const GONE: Told = Told {
    status: StatusCode::CONFLICT,
    code: "means_gone",
    title: "That is not there any more",
    detail: "Nothing was changed. It was removed or replaced since you opened the page. Open the page about how you sign in again.",
};

const TAKEN: Told = Told {
    status: StatusCode::CONFLICT,
    code: "address_taken",
    title: "This address belongs to someone else here",
    detail: "Your code was right, but somebody has shown before that this address is theirs. Was that you? Then sign in as you did that time. If not, ask an admin of your organization to show another address of yours.",
};

pub const NO_MAIL: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "mail_not_sent_here",
    title: "This Hallkeep sends no mail",
    detail: "So it cannot send you a code. Sign in another way, or ask whoever runs Hallkeep.",
};

/// A password needs an address to be typed with.
const NO_ADDRESS: Told = Told {
    status: StatusCode::CONFLICT,
    code: "address_not_shown",
    title: "First show that your address is yours",
    detail: "You sign in with your address and your password, so Hallkeep has to know that the address is yours. Open the page about how you sign in, and have a code sent to it.",
};

impl From<SetUp> for Own {
    fn from(what: SetUp) -> Self {
        match what {
            SetUp::Passkey => Self::Passkey,
            SetUp::Password => Self::Password,
            SetUp::SecondStep => Self::SecondStep,
            SetUp::Address => Self::WaysIn,
        }
    }
}

pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
        .route(
            "/sign-in/password",
            get(password::page::<S>).post(password::typed::<S>),
        )
        .route("/sign-in/code", get(code::ask::<S>).post(code::asked::<S>))
        .route(
            "/sign-in/code/{id}",
            get(code::page::<S>).post(code::typed::<S>),
        )
        .route(
            "/sign-in/second-step",
            get(second_step::page::<S>).post(second_step::typed::<S>),
        )
        .route(
            "/sign-in/second-step/{id}",
            get(second_step::page_after::<S>).post(second_step::typed_after::<S>),
        )
        .route("/ways-in", get(own::page::<S>))
        .route("/address", get(said::page::<S>).post(said::yes::<S>))
        .route("/address/not-now", post(said::not_now::<S>))
        .route("/ways-in/sessions/end", post(own::end_session::<S>))
        .route("/ways-in/sessions/end-others", post(own::end_others::<S>))
        .route("/ways-in/passkeys/{id}/name", post(own::rename::<S>))
        .route("/ways-in/passkeys/{id}/remove", post(own::remove::<S>))
        .route(
            "/ways-in/accounts/{id}/remove",
            post(own::take_account_off::<S>),
        )
        .route(
            "/ways-in/password",
            get(password::set_page::<S>).post(password::set::<S>),
        )
        .route("/ways-in/password/remove", post(password::remove::<S>))
        .route(
            "/ways-in/second-step",
            get(second_step::set_page::<S>).post(second_step::set::<S>),
        )
        .route(
            "/ways-in/second-step/remove",
            post(second_step::remove::<S>),
        )
        .route("/ways-in/recovery-codes", post(second_step::new_codes::<S>))
        .route("/ways-in/addresses/{id}", post(code::verify::<S>))
        .route(
            "/ways-in/codes/{id}",
            get(code::verify_page::<S>).post(code::verified::<S>),
        )
}
