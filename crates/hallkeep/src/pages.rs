//! The pages people see on the way from an app or the console and back. `oidc`, `front-check` and
//! `console` say what is the matter and `signin` has the words; none of them knows of the others.

use axum::http::HeaderMap;
use axum::response::Response;
use hallkeep_core::{DrawsPreview, Outage, Preview, SamlFault, SamlNameFrom, day_and_time};
use hallkeep_oidc::{PageProblem, Pages, SignedOut, Trial};
use hallkeep_saml_sign_in::Posting;
use hallkeep_signin::{
    AnswerPage, ByRequest, ChoosePage, InAnswer, KeptOut, NotAsked, Problem, SignedOutPage,
    TrialFault, TrialPage, TrialTold,
};
use hallkeep_visits::Choosing;
use time::Duration;

#[derive(Clone, Copy)]
pub struct Drawn;

impl DrawsPreview for Drawn {
    fn sign_in(&self, of: &Preview) -> Result<String, String> {
        hallkeep_signin::preview(of).map_err(|failed| failed.to_string())
    }
}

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
        let Choosing {
            issuer,
            app,
            of,
            choices,
        } = choosing;
        let choices = choices.into_iter();
        let choices = choices.map(|choice| (choice.title, choice.address));
        ChoosePage::answer(&issuer, app, of, choices.collect())
    }

    fn signed_out(&self, signed_out: SignedOut) -> Response {
        SignedOutPage::answer(&signed_out.issuer, signed_out.back, signed_out.look)
    }

    fn tried(&self, trial: Trial) -> Response {
        let fault = trial.fault.map(|fault| TrialFault {
            code: Some(fault.why.code()),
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
            told: trial.address.map(|address| TrialTold::Oidc {
                address,
                id_token: trial.id_token,
                userinfo: trial.userinfo,
                is_without_address: trial.is_without_address,
            }),
            is_its_own: trial.is_its_own,
            is_named: trial.is_named,
            through: trial.through,
            not_asked: trial.is_not_asked.then_some(NotAsked {
                since: "prompt=none",
                told: "interaction_required",
            }),
            saml: None,
        };
        page.answer()
    }
}

impl hallkeep_saml_sign_in::Pages for Drawn {
    fn problem(&self, problem: hallkeep_saml_sign_in::PageProblem, asked: &HeaderMap) -> Response {
        use hallkeep_saml_sign_in::PageProblem;
        let problem = match problem {
            PageProblem::NotFound => Problem::NotFound,
            PageProblem::AppUnknown { reference } => Problem::AppUnknown { reference },
            PageProblem::Address {
                app: Some(app),
                reference,
            } => Problem::AppAddress { app, reference },
            PageProblem::Address {
                app: None,
                reference,
            } => Problem::some_app_address(reference),
            PageProblem::Request { reference } => Problem::app_request_refused(reference),
            PageProblem::RequestOver => Problem::RequestOver,
            PageProblem::NoAddress => Problem::app_needs_address(),
            PageProblem::AnothersName { reference } => Problem::app_knows_someone_else(reference),
            PageProblem::NotToTry => Problem::not_to_try(),
            PageProblem::TooMuchToSay { reference } => Problem::app_told_too_much(reference),
            PageProblem::ManySignIn => Problem::many_sign_in(),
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
        Pages::choose(self, choosing)
    }

    fn post(&self, posting: Posting) -> Response {
        let mut fields = vec![("SAMLResponse", posting.answer)];
        fields.extend(posting.relay_state.map(|state| ("RelayState", state)));
        AnswerPage::answer(
            &posting.issuer,
            posting.app,
            posting.of,
            posting.address,
            fields,
        )
    }

    fn tried(&self, trial: hallkeep_saml_sign_in::Trial) -> Response {
        use hallkeep_saml_sign_in::KeptOut as Found;
        let fault = trial.fault.map(|fault| TrialFault {
            code: fault.code.map(SamlFault::code),
            detail: fault.detail,
            sent: fault.sent,
            allowed: fault.allowed,
            compared: fault.compared,
        });
        let kept_out = trial.kept_out.map(|found| match found {
            Found::Way(what) => KeptOut::Way(what),
            Found::Stop(stop) => KeptOut::Stop(stop),
        });
        let naming = trial.told.as_ref().map(|told| &told.naming);
        let saml = ByRequest {
            kept_out,
            dated: trial.dated.map(day_and_time),
            is_answered_anyway: trial.is_answered_anyway,
            asks_for_way: trial.asks_for_way,
            is_by_address: naming.is_some_and(|naming| naming.from == SamlNameFrom::Address),
        };
        let told = trial.told.map(|told| InAnswer {
            address: told.address,
            name: told.name,
            naming: told.naming,
            attributes: told.attributes,
            way: told.way,
            signed: told.signed,
            certificate: told.certificate,
        });
        let page = TrialPage {
            app: trial.app,
            name: trial.name,
            fault,
            refused: trial.refused,
            told: told.map(|told| TrialTold::Saml(Box::new(told))),
            is_its_own: trial.is_its_own,
            is_named: false,
            through: trial.through,
            not_asked: trial.is_not_asked.then_some(NotAsked {
                since: "IsPassive",
                told: "NoPassive",
            }),
            saml: Some(saml),
        };
        page.answer()
    }
}

impl hallkeep_front_check::Pages for Drawn {
    fn over(&self, asked: &HeaderMap) -> Response {
        Problem::RequestOver.answer(asked)
    }
}

impl hallkeep_console::Pages for Drawn {
    fn too_many_tries(&self, wait: Duration, asked: &HeaderMap) -> Response {
        Problem::TooManyTries { wait }.answer(asked)
    }

    fn failed(
        &self,
        outage: Option<Outage>,
        reference: Option<String>,
        asked: &HeaderMap,
    ) -> Response {
        let problem = match outage {
            Some(outage) => Problem::Outage { outage, reference },
            None => Problem::Failed { reference },
        };
        problem.answer(asked)
    }
}
