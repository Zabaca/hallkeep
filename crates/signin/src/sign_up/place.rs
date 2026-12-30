//! Where whoever signs up belongs from then on: what a page says of it, and what its button sends back. The setting
//! and an invitation can change while a page is open, and nobody is to come into another organization than the one
//! that they have read of.

use askama::Template;
use axum::http::StatusCode;
use axum::response::Response;
use hallkeep_core::{
    ByDomain, GoesInto, InvitedThere, Offered, OrganizationId, SignsUpTo, TakesPeople, WantsInto,
    WhoInvited, could_be_a_link,
};
use serde::{Deserialize, Serialize};

use crate::pages::{Frame, show_as};
use crate::problem::{Problem, Told};
use crate::setup::typed_title;

use super::invited_as;

/// What stands in the place of an organization's id for whoever makes one.
const THEIR_OWN: &str = "own";

/// What stands before the id of one that they join by the domain of their address: the last step of a passkey has
/// nothing else to know it by.
const BY_DOMAIN: &str = "domain:";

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

/// Who invited them and as what, for a page that says where to. Whoever invited chose their own name, so one that a
/// letter leaves out is left out here.
pub fn said_of_invited(there: &InvitedThere, app: &str) -> String {
    let who = match &there.by {
        WhoInvited::Person(name) if !could_be_a_link(name) => format!("{name} invited you"),
        WhoInvited::App => format!("You are invited through {app}"),
        WhoInvited::Person(_) | WhoInvited::Unsaid => "You are invited".to_owned(),
    };
    match invited_as(there.role) {
        Some(what) => format!("{who}, as {what}."),
        None => format!("{who}."),
    }
}

/// Of an app where each makes their own, for whoever is invited to customers of it, or can join some by the domain of
/// their address. Anybody can have made those and called them what they like, so each stands there as the others do,
/// and as one of their own.
#[derive(Template)]
#[template(path = "sign_up_choose.html")]
pub struct ChoosePage {
    frame: Frame,
    takes: TakesPeople,
    choices: Vec<Choice>,
    /// Where they make their own.
    own: String,
    are_more: bool,
    /// The one that they have pressed a button for is open to them no more.
    has_changed: bool,
}

struct Choice {
    title: String,
    /// Why it is offered.
    says: String,
    to: String,
}

impl ChoosePage {
    /// `to` gives where a choice leads.
    pub fn of(
        frame: Frame,
        takes: TakesPeople,
        offered: Offered,
        by_domain: Vec<ByDomain>,
        to: impl Fn(WantsInto) -> String,
    ) -> Self {
        let invited = offered.all.into_iter().map(|one| Choice {
            says: said_of_invited(&one.there, &takes.app.title),
            title: one.title,
            to: to(WantsInto::Invited(one.id)),
        });
        let theirs = by_domain.into_iter().map(|one| Choice {
            says: "Your address is at a domain of theirs.".to_owned(),
            title: one.title,
            to: to(WantsInto::Invited(one.organization)),
        });
        Self {
            choices: invited.chain(theirs).collect(),
            own: to(WantsInto::TheirOwn),
            are_more: offered.are_more,
            has_changed: false,
            frame,
            takes,
        }
    }

    /// For whoever has said which it is to be, and that one is not among them.
    pub fn after(self, wants: WantsInto) -> Self {
        Self {
            has_changed: wants != WantsInto::Unsaid,
            ..self
        }
    }

    pub fn answer(&self) -> Result<Response, Problem> {
        let status = match self.has_changed {
            true => StatusCode::CONFLICT,
            false => StatusCode::OK,
        };
        show_as(status, self)
    }
}

/// What the address of a page says of it.
pub fn in_address(wants: WantsInto) -> String {
    match wants {
        WantsInto::Unsaid => String::new(),
        WantsInto::TheirOwn => "&own".to_owned(),
        WantsInto::Invited(id) => format!("&to={}", id.as_uuid()),
    }
}

/// An id that is none says nothing.
pub fn wants_into(id: &str) -> WantsInto {
    id.parse().map_or(WantsInto::Unsaid, |id| {
        WantsInto::Invited(OrganizationId::from_uuid(id))
    })
}

fn said_of(into: &GoesInto) -> String {
    match into {
        GoesInto::ByDomain { id, .. } => format!("{BY_DOMAIN}{}", id.as_uuid()),
        GoesInto::OneForAll { id, .. } | GoesInto::Invited { id, .. } => id.as_uuid().to_string(),
        GoesInto::TheirOwn => THEIR_OWN.to_owned(),
    }
}

/// What a page says of it beside a form.
pub struct Place {
    pub said: String,
    pub makes_own: bool,
    /// It is a customer of the app that others have made.
    pub is_invited: bool,
    /// It lets them in by the domain of their address.
    pub by_domain: bool,
    /// What theirs is to be called.
    pub title: String,
    pub wrong_title: Option<&'static str>,
    /// For whoever is invited to it: where they choose again.
    pub chooses: Option<String>,
    /// It is another one than the page said that they have pressed a button on.
    pub has_changed: bool,
}

impl Place {
    pub fn of(into: &GoesInto) -> Self {
        Self {
            said: said_of(into),
            makes_own: *into == GoesInto::TheirOwn,
            is_invited: matches!(into, GoesInto::Invited { .. }),
            by_domain: matches!(into, GoesInto::ByDomain { .. }),
            title: String::new(),
            wrong_title: None,
            chooses: None,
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
    pub fn wants(&self) -> WantsInto {
        match self.into.as_str() {
            THEIR_OWN => WantsInto::TheirOwn,
            id => wants_into(id.strip_prefix(BY_DOMAIN).unwrap_or(id)),
        }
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
        if let WantsInto::Invited(id) = self.wants() {
            // What the store looks at again says whether they still may.
            if self.into.starts_with(BY_DOMAIN) {
                return Ok(SignsUpTo::ByDomain(id));
            }
            if *into == GoesInto::TheirOwn {
                return Ok(SignsUpTo::Invited(id));
            }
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
