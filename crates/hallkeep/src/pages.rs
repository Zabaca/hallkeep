//! The pages people see on the way from an app and back. `oidc` and `front-check` say what is the matter
//! and `signin` has the words; none of them knows of the others.

use axum::http::HeaderMap;
use axum::response::Response;
use hallkeep_oidc::{Choosing, PageProblem, Pages, SignedOut, Trial};
use hallkeep_signin::{ChoosePage, Problem, SignedOutPage, TrialFault, TrialPage};

#[derive(Clone, Copy)]
pub struct Drawn;

impl Pages for Drawn {
    fn problem(&self, problem: PageProblem, asked: &HeaderMap) -> Response {
        let problem = match problem {
            PageProblem::AppUnknown { reference } => Problem::AppUnknown { reference },
            PageProblem::RedirectAddress { app, reference } => {
                Problem::AppAddress { app, reference }
            }
            PageProblem::Unreadable { reference } => Problem::AppRequest { reference },
            PageProblem::SignOut { reference } => Problem::AppSignOut { reference },
            PageProblem::RequestOver => Problem::RequestOver,
            PageProblem::NotToTry => Problem::not_to_try(),
            PageProblem::TooManyTries { wait } => Problem::TooManyTries { wait },
            PageProblem::NotSetUp => Problem::NotSetUp,
            PageProblem::Failed {
                outage: Some(outage),
                reference,
            } => Problem::Outage { outage, reference },
            PageProblem::Failed {
                outage: None,
                reference,
            } => Problem::Failed { reference },
        };
        problem.answer(asked)
    }

    fn choose(&self, choosing: Choosing) -> Response {
        let choices = choosing.choices.into_iter();
        let choices = choices.map(|choice| (choice.title, choice.address));
        ChoosePage::answer(choosing.app, choices.collect())
    }

    fn signed_out(&self, signed_out: SignedOut) -> Response {
        SignedOutPage::answer(signed_out.back)
    }

    fn tried(&self, trial: Trial) -> Response {
        let fault = trial.fault.map(|fault| TrialFault {
            code: fault.why.code(),
            detail: fault.detail,
            sent: fault.sent,
            allowed: fault.allowed,
            compared: fault.compared,
        });
        let page = TrialPage {
            app: trial.app,
            name: trial.name,
            fault,
            refused: trial.refused,
            address: trial.address,
            id_token: trial.id_token,
            userinfo: trial.userinfo,
            is_without_address: trial.is_without_address,
            is_its_own: trial.is_its_own,
        };
        page.answer()
    }
}

impl hallkeep_front_check::Pages for Drawn {
    fn over(&self, asked: &HeaderMap) -> Response {
        Problem::RequestOver.answer(asked)
    }
}
