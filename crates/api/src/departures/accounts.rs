//! What the report on somebody who leaves says of their account inside an app. It says "closed" only where the app
//! has shown it.

use hallkeep_core::provisioning::AppSetup;
use hallkeep_core::{AccountState, AppLeft};
use time::OffsetDateTime;

use super::AccountLeft;
use crate::provisioning::{AccountShown, stopped, why};
use crate::shown::Note;

/// Whoever asks, as far as it says what is told of the apps.
pub(super) struct Asks<'a> {
    pub told: &'a dyn AppSetup,
    /// Only a person who may manage apps is told what an app says of somebody.
    pub sees_accounts: bool,
    pub organization: String,
    /// Whether whoever leaves is or was an owner: only an owner answers about their account.
    pub of_owner: bool,
}

pub(super) struct Said {
    pub account: AccountLeft,
    pub closed_at: Option<OffsetDateTime>,
    pub notes: Vec<Note>,
    pub in_app: Option<AccountShown>,
}

pub(super) fn said(app: &AppLeft, asks: &Asks<'_>) -> Said {
    let state = app.account_state();
    let account = match state {
        AccountState::ByHand => AccountLeft::ByHand,
        AccountState::Closed => AccountLeft::Closed,
        AccountState::BeingClosed => AccountLeft::BeingClosed,
        AccountState::Waits => AccountLeft::WaitsForPerson,
        AccountState::NotSure => AccountLeft::NotSure,
        AccountState::NoneKnown => AccountLeft::NoneKnown,
        AccountState::Stays => AccountLeft::Stays,
    };
    let mut said = Said {
        account,
        closed_at: None,
        notes: Vec::new(),
        in_app: None,
    };
    // One sentence for whoever keeps it, however they have the app.
    if state == AccountState::Stays {
        said.notes.push(Note::new(
            "still_have_app",
            "They still have this app, so their account there stays.",
            "Leave it there.",
        ));
        return said;
    }
    if app.accounts_then > 1 {
        said.notes.push(Note::new(
            "several_accounts",
            format!(
                "{} accounts in the app were theirs when they left.",
                app.accounts_then
            ),
            "Look in the app that none of them is open.",
        ));
    }
    let Some(is) = &app.account else {
        return said;
    };
    said.closed_at = is.at;
    let step = is.waits.as_deref().and_then(|kept| asks.told.waits(kept));
    if is.asks_first {
        let (detail, who) = if asks.of_owner {
            (
                "For the account of an owner only an owner's word counts, and no owner has said that the workspace at the app is this organization's alone. So an owner is asked before their account there is turned off, and it is not deleted.",
                "An owner says yes when it asks. If the workspace is this organization's alone, an owner can say so first",
            )
        } else {
            (
                "Nobody has said that the workspace at the app is this organization's alone. So somebody is asked before their account there is turned off, and it is not deleted.",
                "Say yes when it asks. If the workspace is this organization's alone, say so first",
            )
        };
        let fix = format!(
            "{who} with \"POST /api/v1/organizations/{}/apps/{}/provisioning/workspace\".",
            asks.organization, app.app.name
        );
        said.notes.push(Note::new("will_wait_for_yes", detail, fix));
    } else if state == AccountState::Waits {
        let at = format!(
            "/api/v1/organizations/{}/apps/{}/provisioning",
            asks.organization, app.app.name
        );
        let account = step.as_ref().and_then(|step| step.account.as_ref());
        let detail = if account.is_some_and(|one| !one.is_open) {
            "Their account there is turned off, and somebody is asked whether it is deleted."
        } else {
            "Their account there is open until somebody says yes."
        };
        said.notes.push(Note::new(
            "waits_for_yes",
            detail,
            if asks.of_owner {
                format!("They were an owner, so an owner has to answer. See who waits with \"GET {at}/waiting\".")
            } else {
                format!("Look at who waits with \"GET {at}/waiting\", and answer there.")
            },
        ));
    }
    if let Some(step) = step {
        let takes_a_yes = state == AccountState::Waits;
        said.notes
            .extend(step.why.map(|puzzle| why(puzzle, takes_a_yes)));
        said.notes.extend(
            step.trouble
                .map(|trouble| Note::new("not_done", trouble, "Look in the app.")),
        );
        said.in_app = step
            .account
            .filter(|_| asks.sees_accounts)
            .map(AccountShown::from);
    }
    if asks.sees_accounts && is.ids.len() > 1 {
        said.notes.push(Note::new(
            "their_ids",
            format!("Their ids in the app are {}.", is.ids.join(", ")),
            "Look there for each.",
        ));
    }
    if let Some(address) = &is.sought {
        said.notes.push(Note::new(
            "sought_address",
            format!("It would have the address {address}."),
            "Look for it in the app.",
        ));
    }
    if is.is_stopped && state == AccountState::NotSure {
        let (why, fix) = is.stopped_by.map_or(
            (
                "Nothing more is asked of the app.",
                "Put its connection right.",
            ),
            stopped,
        );
        let open = if is.was_open {
            "Their account there is still open, as far as Hallkeep knows."
        } else {
            "Their account there may still be open."
        };
        said.notes.push(Note::new(
            "app_provisioning_stopped",
            format!("{why} {open}"),
            format!("{fix} Until then, look in the app."),
        ));
    }
    if is.was_looked_after {
        // By what the connection of now has found.
        let (detail, fix) = match state {
            AccountState::NoneKnown => (
                "Hallkeep looked after their account there before the app was connected anew. Where the app is connected now, it finds none of theirs that is open.",
                "If the app had another address before, look there.",
            ),
            AccountState::NotSure if !is.is_stopped => (
                "Hallkeep looked after their account there before the app was connected anew, and has not looked for it again yet.",
                "It does so within an hour or so. If this still stands here then, close it in the app.",
            ),
            _ => (
                "Hallkeep looked after their account there before the app was connected anew or no more.",
                "Close it in the app.",
            ),
        };
        said.notes
            .push(Note::new("looked_after_before", detail, fix));
    }
    if is.is_only_off {
        said.notes.push(Note::new(
            "turned_off_only",
            "Their account there was turned off and not deleted, though this app deletes.",
            "Delete it in the app, if it is to be gone.",
        ));
    }
    if is.keeps_no_id {
        said.notes.push(Note::new(
            "second_account_unseen",
            "This app does not keep Hallkeep's id, so a second account there with the same address would not be seen.",
            "Look for one in the app.",
        ));
    }
    said
}
