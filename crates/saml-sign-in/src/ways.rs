//! What an app that asks for a way to sign in is told of the one that somebody took (refusal R48).

use hallkeep_core::{Proven, SecondStep, SignedInBy};
use hallkeep_saml::{WantedWay, Way};

const PASSWORD: &str = "urn:oasis:names:tc:SAML:2.0:ac:classes:Password";

/// What most libraries ask for unless they are told not to. Decided for the owner's list: whatever opens an
/// organization by its own rules meets it, but for its own login elsewhere, of which nothing is known here.
const PROTECTED: &str = "urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport";

/// More than one thing that shows who it is, as schools and as Microsoft call it.
const SEVERAL: [&str; 2] = [
    "https://refeds.org/profile/mfa",
    "http://schemas.microsoft.com/claims/multipleauthn",
];

/// The classes that this belongs to. `taken` is what the organization's own rules took
/// ([`Granted::taken`](hallkeep_core::Granted::taken)), and not whatever is in the session.
pub fn classes(taken: &[Proven]) -> Vec<&'static str> {
    let has = |by| taken.contains(&Proven::SignIn(by));
    let (passkey, password) = (has(SignedInBy::Passkey), has(SignedInBy::Password));
    let mut steps = [SecondStep::Totp, SecondStep::RecoveryCode].into_iter();
    let second_step = steps.any(|step| taken.contains(&Proven::SecondStep(step)));

    let mut classes = Vec::new();
    if passkey || password || has(SignedInBy::EmailCode) {
        classes.push(PROTECTED);
    }
    if password {
        classes.push(PASSWORD);
    }
    // A passkey is something they have, and it asked for their finger, face or PIN. A code by email is no
    // factor, with whatever else: whoever has the mailbox has it, and can have a password sent there.
    if passkey || password && second_step {
        classes.extend(SEVERAL);
    }
    classes
}

/// Whether anybody could sign in here as the app asks. If not, nobody is asked to try.
pub fn is_possible(asked: &WantedWay) -> bool {
    let every = [PROTECTED, PASSWORD, SEVERAL[0], SEVERAL[1]];
    let way = Way {
        asked: Some(asked),
        proven: &every,
    };
    way.class().is_some()
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{OrganizationId, OutsideLogin, OutsideLoginId};
    use hallkeep_saml::Comparison;

    use super::*;

    const PASSKEY: Proven = Proven::SignIn(SignedInBy::Passkey);
    const BY_PASSWORD: Proven = Proven::SignIn(SignedInBy::Password);
    const CODE: Proven = Proven::SignIn(SignedInBy::EmailCode);
    const TOTP: Proven = Proven::SecondStep(SecondStep::Totp);
    const RECOVERY: Proven = Proven::SecondStep(SecondStep::RecoveryCode);

    /// Refusal R48.
    #[test]
    fn only_what_was_proven_meets_what_an_app_asks_for() {
        let elsewhere = Proven::SignIn(SignedInBy::OutsideLogin(OutsideLogin::of(
            OrganizationId::new(),
            OutsideLoginId::new(),
            OrganizationId::new().as_uuid(),
        )));
        // Whether it meets the protected password, the password, and several factors.
        for (taken, met) in [
            (vec![], [false, false, false]),
            (vec![PASSKEY], [true, false, true]),
            (vec![BY_PASSWORD], [true, true, false]),
            (vec![BY_PASSWORD, TOTP], [true, true, true]),
            (vec![BY_PASSWORD, RECOVERY], [true, true, true]),
            (vec![CODE], [true, false, false]),
            // Never towards a second factor, whatever stands beside it.
            (vec![CODE, BY_PASSWORD], [true, true, false]),
            (vec![CODE, TOTP], [true, false, false]),
            (vec![TOTP], [false, false, false]),
            (vec![elsewhere], [false, false, false]),
            (vec![elsewhere, TOTP], [false, false, false]),
        ] {
            let classes = classes(&taken);
            let is = |class| classes.contains(&class);
            assert_eq!([is(PROTECTED), is(PASSWORD), is(SEVERAL[0])], met);
            assert_eq!(is(SEVERAL[0]), is(SEVERAL[1]));
        }
    }

    #[test]
    fn nobody_is_asked_to_try_what_cannot_be_done_here() {
        for (class, comparison, possible) in [
            (PROTECTED, Comparison::Exact, true),
            (SEVERAL[1], Comparison::Minimum, true),
            (PROTECTED, Comparison::Better, false),
            ("urn:x", Comparison::Exact, false),
        ] {
            let classes = vec![class.to_owned()];
            let asked = WantedWay {
                classes,
                comparison,
            };
            assert_eq!(is_possible(&asked), possible, "{asked:?}");
        }
    }
}
