//! What someone is shown who tried an app that they look after (ticket 18). Whoever knows what came of
//! it has it drawn here, so that it looks like the rest.

use askama::Template;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use hallkeep_core::{Compared, Missing, Reason};

use crate::assets;
use crate::pages::show;
use crate::problem::{Problem, Told, protect};

/// Said alike of an app that is another organization's and of one that does not exist.
static NOT_TO_TRY: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "app_not_to_try",
    title: "There is no app here that you can try",
    detail: "An app is tried by an owner, admin, helper or auditor of the organization that it belongs to, signed in as that organization asks for. If you are one of them, look at the client_id: \"hallkeep try APP\" prints the right link.",
};

impl Problem {
    pub fn not_to_try() -> Self {
        Self::Told {
            told: &NOT_TO_TRY,
            reference: None,
        }
    }
}

#[derive(Template)]
#[template(path = "trial.html")]
pub struct TrialPage {
    /// The app's title, and its short name for commands.
    pub app: String,
    pub name: String,
    pub fault: Option<TrialFault>,
    /// Why the person would not get in as things are.
    pub refused: Option<Reason>,
    /// Where the app would be told.
    pub address: Option<String>,
    pub id_token: Vec<(String, String)>,
    pub userinfo: Vec<(String, String)>,
    /// Whether it asks for an email address and there is none to tell.
    pub is_without_address: bool,
    /// Whether this was the app's own request.
    pub is_its_own: bool,
    /// The request names an organization.
    pub is_named: bool,
}

/// What is wrong with what the app asks for.
pub struct TrialFault {
    pub code: &'static str,
    pub detail: String,
    pub sent: Option<String>,
    pub allowed: Vec<String>,
    pub compared: Option<Compared>,
}

impl TrialPage {
    pub fn answer(&self) -> Response {
        match show(self) {
            Ok(mut page) => {
                protect(page.headers_mut());
                page
            }
            Err(problem) => problem.answer(&HeaderMap::new()),
        }
    }

    /// Whether the app's organization has an id for them already.
    fn has_an_id(&self) -> bool {
        self.id_token.iter().any(|(name, _)| name == "sub")
    }

    fn assets(&self) -> &'static str {
        assets::version()
    }

    fn title(&self) -> String {
        let app = &self.app;
        match (&self.fault, &self.refused) {
            (Some(_), _) => format!("{app} is not set up right yet"),
            (None, Some(_)) => format!("{app} does not open for you yet"),
            (None, None) => format!("{app} opens for you"),
        }
    }

    /// Whether they would get in, and why not. A reason that is new does not compile before it has its
    /// words.
    fn you(&self) -> String {
        let app = &self.app;
        let Some(reason) = &self.refused else {
            let told = if self.fault.is_some() {
                "You are signed in, and nothing else is in your way."
            } else {
                "You are signed in, and you get in."
            };
            return told.to_owned();
        };
        match reason {
            Reason::Disabled => "You are disabled in this whole Hallkeep.".to_owned(),
            Reason::AppOff => format!("{app} is turned off."),
            Reason::NotAMember if self.is_named => {
                format!("{app} names an organization that is not yours, or that it is not open to.")
            }
            Reason::NotAMember => format!("{app} is not open to your organization."),
            Reason::Ended => "Your membership has ended.".to_owned(),
            Reason::NoAccess => {
                format!("You look after {app}, and you were not given access to it.")
            }
            Reason::ProofMissing(missing) => match missing {
                Missing::SignIn => "You signed in too long ago.".to_owned(),
                Missing::AnotherWay | Missing::Method(_) => {
                    "Your organization asks for another way to sign in.".to_owned()
                }
                Missing::SecondStep => "Your organization asks for a second step.".to_owned(),
            },
        }
    }

    /// What everyone else meets.
    fn others(&self) -> String {
        let app = &self.app;
        if self.fault.is_some() {
            return "They meet the same. Nobody gets in before it is mended.".to_owned();
        }
        match &self.refused {
            Some(Reason::AppOff) => {
                format!("Nobody gets in. They read that {app} is turned off.")
            }
            Some(Reason::NotAMember) => {
                "Nobody of your organization gets in. They read that they do not have access."
                    .to_owned()
            }
            Some(Reason::Disabled | Reason::Ended | Reason::NoAccess | Reason::ProofMissing(_))
            | None => format!(
                "Whoever was given access gets in. Everyone else reads that they do not have access to {app}."
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::compare;

    use super::*;

    fn page(fault: Option<TrialFault>, refused: Option<Reason>) -> String {
        let one = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let page = TrialPage {
            app: "Wiki <b>".to_owned(),
            name: "wiki".to_owned(),
            address: fault
                .is_none()
                .then(|| "https://wiki.example.com/callback".to_owned()),
            fault,
            refused,
            id_token: vec![one("sub", "0193")],
            userinfo: vec![one("name", "<script>")],
            is_without_address: false,
            is_its_own: false,
            is_named: false,
        };
        page.render().unwrap()
    }

    #[test]
    fn the_title_says_what_came_of_it() {
        let opens = page(None, None);
        assert!(
            opens.contains("<h1>Wiki &#60;b&#62; opens for you</h1>"),
            "{opens}"
        );
        assert!(opens.contains("&#60;script&#62;") && !opens.contains("<script>"));
        for reason in [
            Reason::Disabled,
            Reason::AppOff,
            Reason::NotAMember,
            Reason::Ended,
            Reason::NoAccess,
            Missing::SignIn.into(),
            Missing::AnotherWay.into(),
            Missing::SecondStep.into(),
        ] {
            let refused = page(None, Some(reason));
            assert!(refused.contains("does not open for you yet"));
            assert!(refused.contains("hallkeep explain --person"));
        }
    }

    #[test]
    fn two_addresses_stand_below_each_other() {
        let right = "https://wiki.example.com/callback".to_owned();
        let fault = TrialFault {
            code: "redirect_address",
            detail: "This redirect_uri is not one of the app's.".to_owned(),
            sent: Some("https://wiki.example.com/callback/".to_owned()),
            compared: compare(
                "https://wiki.example.com/callback/",
                std::slice::from_ref(&right),
                false,
            ),
            allowed: vec![right],
        };
        let said = page(Some(fault), Some(Reason::NoAccess));
        assert!(said.contains("is not set up right yet"));
        assert!(said.contains("a slash at the end"), "{said}");
        assert!(said.contains("Nobody gets in before it is mended"));
        assert!(!said.contains("would be told"), "{said}");
    }
}
