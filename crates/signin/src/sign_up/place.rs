//! Where whoever signs up belongs from then on: what a page says of it, and what its button sends back. The setting
//! and an invitation can change while a page is open, and nobody is to come into another organization than the one
//! that they have read of.

use axum::http::StatusCode;
use hallkeep_core::{GoesInto, OrganizationId, SignsUpTo};
use serde::{Deserialize, Serialize};

use crate::problem::{Problem, Told};
use crate::setup::typed_title;

/// What stands in the place of an organization's id for whoever makes one.
const THEIR_OWN: &str = "own";

pub const CHANGED: Told = Told {
    status: StatusCode::CONFLICT,
    code: "sign_up_changed",
    title: "Where you would come into has changed",
    detail: "Nothing was done. Open the app again and look at what it says now.",
};

/// What an organization that is not there yet is called, before anybody has said it.
pub fn called(into: &GoesInto) -> &str {
    into.there().map_or("Your organization", |(_, title)| title)
}

fn said_of(into: &GoesInto) -> String {
    match into.there() {
        Some((id, _)) => id.as_uuid().to_string(),
        None => THEIR_OWN.to_owned(),
    }
}

/// What a page says of it beside a form.
pub struct Place {
    pub said: String,
    pub makes_own: bool,
    /// What theirs is to be called.
    pub title: String,
    pub wrong_title: Option<&'static str>,
    /// For whoever is invited to one: where they make their own in place of it.
    pub own_instead: Option<String>,
    /// It is another one than the page said that they have pressed a button on.
    pub has_changed: bool,
}

impl Place {
    pub fn of(into: &GoesInto) -> Self {
        Self {
            said: said_of(into),
            makes_own: *into == GoesInto::TheirOwn,
            title: String::new(),
            wrong_title: None,
            own_instead: None,
            has_changed: false,
        }
    }

    /// The same again for whoever has pressed a button, with what they have typed.
    pub fn after(self, sent: &SentPlace, into: &GoesInto) -> Self {
        Self {
            title: sent.organization.trim().to_owned(),
            has_changed: !sent.saw(into),
            ..self
        }
    }
}

/// What the button sends of it.
#[derive(Clone, Default, Deserialize, Serialize)]
pub struct SentPlace {
    #[serde(default)]
    pub into: String,
    #[serde(default)]
    pub organization: String,
}

impl SentPlace {
    pub fn wants_own(&self) -> bool {
        self.into == THEIR_OWN
    }

    /// Whether this is the one that they have read of. A page from before an update says nothing of it, and knew only
    /// the one for all.
    pub fn saw(&self, into: &GoesInto) -> bool {
        let is_for_all = matches!(into, GoesInto::OneForAll { .. });
        self.into == said_of(into) || (is_for_all && self.into.is_empty())
    }

    /// The same for a script, which shows no page again where it is another one.
    pub fn to_go_to(&self, into: &GoesInto) -> Result<Result<SignsUpTo, &'static str>, Problem> {
        match self.saw(into) {
            true => Ok(self.goes_to(into)),
            false => Err(Problem::from(&CHANGED)),
        }
    }

    /// The same for the last step of somebody known, who read of an invitation before the first. The store looks for
    /// it again, and lets them in by nothing else.
    pub fn known_to_go_to(&self, into: &GoesInto) -> Result<SignsUpTo, Problem> {
        if *into == GoesInto::TheirOwn
            && let Ok(id) = self.into.parse()
        {
            return Ok(SignsUpTo::Invited(OrganizationId::from_uuid(id)));
        }
        self.to_go_to(into)?.map_err(|_| Problem::StepOver)
    }

    /// Where they go, or what to say beside the title of the one that they make.
    pub fn goes_to(&self, into: &GoesInto) -> Result<SignsUpTo, &'static str> {
        let title = match into {
            GoesInto::TheirOwn => typed_title(&self.organization)?,
            _ => String::new(),
        };
        Ok(into.with(&title))
    }
}
