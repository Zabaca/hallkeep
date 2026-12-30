//! What the API is handed to connect an app with (ticket 33e).

use std::pin::Pin;

use hallkeep_core::provisioning::{
    AccountTold, AppSetup, Connection, Differs, Puzzle, StepTold, Stopped, StrangeTold, Untried,
};
use serde::Deserialize;
use time::OffsetDateTime;

use crate::{App, AppAccount, By, Fault, Field, Profile, Sends, Step, Token, Unclear, Waits, Who};

pub struct Setup<S> {
    pub sends: S,
}

fn app(is: &Connection, token: &str) -> Result<App, Untried> {
    let token = Token::new(token).map_err(|_| Untried::Token)?;
    let app = App::new(&is.address, token, is.ways.clone(), is.closing, false);
    app.map_err(|_| Untried::Address)
}

impl<S: Sends + Send + Sync> AppSetup for Setup<S> {
    fn fits(&self, connection: &Connection) -> bool {
        app(connection, "any").is_ok()
    }

    fn try_out<'a>(
        &'a self,
        connection: &'a Connection,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), Untried>> + Send + 'a>> {
        Box::pin(async move {
            let app = app(connection, token)?;
            let tried = app.check(&self.sends, OffsetDateTime::now_utc()).await;
            tried.map_err(untried)
        })
    }

    fn step(&self, kept: &str) -> Option<StepTold> {
        if let Ok(kept) = serde_json::from_str(kept) {
            return Some(step(&kept));
        }
        // An account that is in nobody's step.
        #[derive(Deserialize)]
        struct There {
            account: AppAccount,
        }
        let there: There = serde_json::from_str(kept).ok()?;
        Some(StepTold {
            account: Some(account(&there.account)),
            ..StepTold::default()
        })
    }

    fn waits(&self, kept: &str) -> Option<StepTold> {
        let waits: Waits = serde_json::from_str(kept).ok()?;
        let told = waits.step().map(step).unwrap_or_default();
        Some(match &waits {
            Waits::Step(_) | Waits::Agreed { .. } => told,
            // Nothing of the step is to come, so nothing of it is told.
            Waits::NotTold { .. } => StepTold {
                why: Some(Puzzle::NotTold),
                ..StepTold::default()
            },
            Waits::MayBeThere(there) => StepTold {
                account: there.as_ref().map(account),
                why: Some(Puzzle::MayBeThere),
                ..told
            },
            Waits::Refused(undone) | Waits::GivenUp(undone) => StepTold {
                trouble: Some(undone.why.clone()),
                ..told
            },
        })
    }
}

fn untried(fault: Fault) -> Untried {
    match fault {
        Fault::UnfitAddress => Untried::Stops(Stopped::AddressRefused),
        Fault::TokenRefused | Fault::UnfitToken => Untried::Stops(Stopped::TokenRefused),
        Fault::NotAllowed => Untried::Stops(Stopped::NotAllowed),
        Fault::Redirect => Untried::Stops(Stopped::Redirect),
        Fault::Busy { .. } => Untried::Busy,
        Fault::NoAnswer => Untried::Silent,
        // Whatever else an app says to a question for one account is no answer of this protocol.
        _ => Untried::Stops(Stopped::NotScim),
    }
}

fn account(one: &AppAccount) -> AccountTold {
    AccountTold {
        id: one.id.as_str().to_owned(),
        external_id: one.external_id.clone(),
        name: one.name.clone(),
        user_name: one.user_name.clone(),
        addresses: one.addresses.clone(),
        is_open: one.is_open,
    }
}

fn step(step: &Step) -> StepTold {
    let differs = |field, from, to: &str| Differs {
        field,
        from,
        to: to.to_owned(),
    };
    let changes = match step {
        Step::Make(profile) => {
            let Profile { address, name, .. } = profile;
            vec![
                differs("name", None, name),
                differs("address", None, address),
                differs("user_name", None, profile.called()),
            ]
        }
        Step::Change { differences, .. } => {
            let each = differences.iter();
            each.map(|one| differs(called(one.field), one.from.clone(), &one.to))
                .collect()
        }
        _ => Vec::new(),
    };
    let strange = step.strange().iter().map(|one| StrangeTold {
        address: one.address.clone(),
        of: one
            .of
            .iter()
            .filter_map(|who| match who {
                Who::Member(id) => Some(*id),
                Who::Invited(_) => None,
            })
            .collect(),
        is_invited: one.of.iter().any(|who| matches!(who, Who::Invited(_))),
    });
    StepTold {
        account: step.asks_about().map(account),
        changes,
        strange: strange.collect(),
        why: why(step),
        trouble: None,
    }
}

fn called(field: Field) -> &'static str {
    match field {
        Field::ExternalId => "external_id",
        Field::UserName => "user_name",
        Field::Address => "address",
        Field::Name => "name",
        Field::GivenName => "given_name",
        Field::FamilyName => "family_name",
        Field::Active => "open",
    }
}

fn why(step: &Step) -> Option<Puzzle> {
    Some(match step {
        Step::Unclear(unclear) => match unclear {
            Unclear::SeveralAccounts(all) => Puzzle::SeveralAccounts(all.len()),
            Unclear::SeveralPeople { .. } => Puzzle::SeveralPeople,
            Unclear::SomebodyElses { .. } => Puzzle::SomebodyElses,
            Unclear::AnotherId(_) => Puzzle::AnotherId,
            Unclear::NoLongerFits(_) => Puzzle::NoLongerFits,
            Unclear::LeftOut => Puzzle::LeftOut,
            Unclear::NoFullName => Puzzle::NoFullName,
        },
        _ if !step.strange().is_empty() => Puzzle::Strange,
        Step::Matched { by, .. } | Step::Change { by, .. } | Step::Close { by, .. }
            if *by == By::Address =>
        {
            Puzzle::ByAddress
        }
        Step::NotTheirs(_) => Puzzle::NotTheirs,
        _ => return None,
    })
}
