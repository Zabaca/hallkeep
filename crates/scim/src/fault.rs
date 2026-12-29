//! Why something was not done, in our words.

use std::time::Duration;

/// Why an app did not do what it was asked. None of them repeats what the app wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    // It can work later as it is.
    #[error("The app asks to wait, because it was asked too much or is busy.")]
    Busy {
        /// As long as the app says, from a second to a day.
        wait: Option<Duration>,
    },
    #[error("The app did not answer, or has a fault of its own.")]
    NoAnswer,
    #[error(
        "It could not be made sure how the account is now. Look in the app whether it is as it should be."
    )]
    NotSure,
    #[error(
        "The app was told to close the account, and it is still open. Close it in the app by hand."
    )]
    StillOpen,

    // Somebody has to do something first.
    #[error("The app refuses the token. Make a new one in the app and save it here.")]
    TokenRefused,
    #[error(
        "The token may not do this. Give it the right to manage people's accounts in the app, or make one that has it."
    )]
    NotAllowed,
    #[error("This is no token. Copy it from the app once more, whole and without a space.")]
    UnfitToken,
    #[error("Hallkeep does not send to this address. Check it, and that it begins with https://.")]
    UnfitAddress,
    #[error(
        "The address leads elsewhere, and Hallkeep does not follow. Give the one that it leads to."
    )]
    Redirect,
    #[error("Nothing at this address speaks SCIM 2.0. Check the address in the app's settings.")]
    NotScim,
    #[error("The app answers with more than Hallkeep reads.")]
    TooMuch,
    #[error("The app's list does not end, or has more accounts than Hallkeep reads.")]
    Endless,
    #[error(
        "The app says that this address or user name is taken, by an account that it does not show. Free it in the app."
    )]
    AddressTaken,
    #[error(
        "The app does not take what it was sent about this person. Check how the app is set up."
    )]
    NotTaken,
    #[error("The app cannot delete an account. Set it to deactivate accounts instead.")]
    CannotDelete,

    #[error(
        "It cannot be told whose account it is in the app, so nothing was done. Look at the preview."
    )]
    Unclear,

    // What was seen beforehand no longer holds.
    #[error("The account, or the person, is no longer as the preview shows. Look at a new one.")]
    Different,
}

/// Whether the same is worth trying again without anybody doing something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    /// Not before this long.
    After(Duration),
    /// When whoever asks sees fit.
    Later,
    Never,
}

impl Fault {
    pub fn again(&self) -> Again {
        match self {
            Self::Busy { wait: Some(wait) } => Again::After(*wait),
            Self::Busy { wait: None } | Self::NoAnswer | Self::NotSure | Self::StillOpen => {
                Again::Later
            }
            _ => Again::Never,
        }
    }
}
