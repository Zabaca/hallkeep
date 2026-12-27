//! Whom a change of an organization's sign-in rules touches, in counts and never by name: what somebody
//! has set up is theirs (ticket 24).

use time::OffsetDateTime;

use crate::{Has, Missing, Next, OrganizationId, Rules, SessionRow, SetUp};

/// What a change of the rules does to people.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touches {
    /// All who belong to the organization. Whom the operator disabled is among them: an organization is
    /// not told of that, and would see it here.
    pub people: u64,
    /// By the rules as they are.
    pub now: GetIn,
    /// By the rules as they would be.
    pub then: GetIn,
    pub has: HasOnly,
    pub signed_in: StillIn,
}

/// How many people get in by some rules, with what they have. Each person is in one of these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GetIn {
    /// They have what the rules ask for.
    pub ready: u64,
    /// They are asked to set up a second step first.
    pub second_step: u64,
    /// They have to set up something else first, such as a passkey.
    pub another_way: u64,
    /// Nothing that they have helps them.
    pub no_way: u64,
}

/// How many people have little, whatever the rules ask for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HasOnly {
    /// Neither a second step nor a passkey, which is two steps by itself.
    pub no_second_step: u64,
    /// A passkey and no password.
    pub only_passkey: u64,
    /// A password, and neither a passkey nor a second step.
    pub only_password: u64,
}

/// What becomes of those who are signed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StillIn {
    /// Who has a session that opens the organization now.
    pub people: u64,
    /// Of them, who has one that would not any more. Why is in the other three: it can be several, and
    /// none where only all that changes ends it together.
    pub again: u64,
    /// They signed in longer ago than the new rules allow.
    pub too_long: u64,
    /// They were away for longer than the new rules allow.
    pub away_too_long: u64,
    /// They did not prove what the new rules ask for.
    pub proved_too_little: u64,
}

/// Where somebody stands with some rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    Ready,
    SecondStep,
    AnotherWay,
    NoWay,
}

impl Has {
    /// How they get in by the rules of the one organization that asks. What another of theirs takes is not
    /// known here, and not told.
    fn stands_with(&self, rules: &Rules) -> Stands {
        if rules.fault().is_some() {
            return Stands::NoWay;
        }
        if self.can_meet(rules) {
            return Stands::Ready;
        }
        // Whoever sets something up has to be signed in, and to show two things of theirs.
        if !self.signs_in_with_one_of(rules) || !self.shows_two_without_step() {
            return Stands::NoWay;
        }
        match self.next_for(rules, &Missing::SignIn) {
            Some(Next::SetUp(SetUp::SecondStep)) => Stands::SecondStep,
            Some(Next::SetUp(_)) => Stands::AnotherWay,
            Some(Next::Show(_)) | None => Stands::NoWay,
        }
    }
}

impl GetIn {
    fn add(&mut self, stands: Stands, people: u64) {
        *match stands {
            Stands::Ready => &mut self.ready,
            Stands::SecondStep => &mut self.second_step,
            Stands::AnotherWay => &mut self.another_way,
            Stands::NoWay => &mut self.no_way,
        } += people;
    }
}

/// Counts what a change from the rules `was` to `becomes` does.
#[derive(Clone, Debug)]
pub struct Weighing<'a> {
    organization: OrganizationId,
    was: &'a Rules,
    becomes: &'a Rules,
    now: OffsetDateTime,
    touches: Touches,
}

impl<'a> Weighing<'a> {
    pub fn new(
        organization: OrganizationId,
        was: &'a Rules,
        becomes: &'a Rules,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            organization,
            was,
            becomes,
            now,
            touches: Touches::default(),
        }
    }

    /// So many people have this. The numbers and times in it say no more than whether there is any.
    pub fn add_people(&mut self, has: &Has, people: u64) {
        let touches = &mut self.touches;
        touches.people += people;
        touches.now.add(has.stands_with(self.was), people);
        touches.then.add(has.stands_with(self.becomes), people);
        let (passkey, password) = (has.passkeys > 0, has.password_since.is_some());
        for (is_so, count) in [
            (
                !passkey && !has.second_step,
                &mut touches.has.no_second_step,
            ),
            (passkey && !password, &mut touches.has.only_passkey),
            (
                password && !passkey && !has.second_step,
                &mut touches.has.only_password,
            ),
        ] {
            if is_so {
                *count += people;
            }
        }
    }

    /// The sessions of one person.
    pub fn add_sessions(&mut self, sessions: &[SessionRow]) {
        let opens = |session: &&SessionRow, rules: &Rules| {
            let proofs = session.proofs_for(self.organization, rules, self.now);
            !session.is_over(self.now) && proofs.is_ok()
        };
        let open: Vec<_> = sessions
            .iter()
            .filter(|session| opens(session, self.was))
            .collect();
        // Whether one of them is lost when only this much of the rules changes.
        let lost = |rules: &Rules| open.iter().any(|session| !opens(session, rules));
        let (is_lost, becomes) = (lost(self.becomes), self.becomes);
        let because = |rules: Rules| is_lost && lost(&rules);
        let too_long = because(Rules {
            longest_hours: becomes.longest_hours,
            ..self.was.clone()
        });
        let away_too_long = because(Rules {
            idle_minutes: becomes.idle_minutes,
            ..self.was.clone()
        });
        let proved_too_little = because(Rules {
            methods: becomes.methods.clone(),
            second_step: becomes.second_step,
            ..self.was.clone()
        });
        let still = &mut self.touches.signed_in;
        for (is_so, count) in [
            (!open.is_empty(), &mut still.people),
            (is_lost, &mut still.again),
            (too_long, &mut still.too_long),
            (away_too_long, &mut still.away_too_long),
            (proved_too_little, &mut still.proved_too_little),
        ] {
            *count += u64::from(is_so);
        }
    }

    pub fn touches(self) -> Touches {
        self.touches
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use time::Duration;

    use super::*;
    use crate::{Method, ProofRow, Proven, SecondStep, SignedInBy};

    const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
    const PASSKEY: Proven = Proven::SignIn(SignedInBy::Passkey);
    const PASSWORD: Proven = Proven::SignIn(SignedInBy::Password);

    fn rules(methods: &[Method], second_step: bool) -> Rules {
        Rules {
            methods: methods.iter().copied().collect(),
            second_step,
            ..Rules::default()
        }
    }

    fn passkey() -> Has {
        Has {
            passkeys: 1,
            address: true,
            ..Has::default()
        }
    }

    fn password() -> Has {
        Has {
            password_since: Some(NOW),
            address: true,
            ..Has::default()
        }
    }

    fn with_mail(has: Has) -> Has {
        Has {
            gets_codes: has.address,
            ..has
        }
    }

    fn with_step(has: Has) -> Has {
        Has {
            second_step: true,
            ..has
        }
    }

    #[test]
    fn whoever_lacks_something_can_set_it_up_or_has_no_way_in() {
        use Method::{EmailCode, OutsideLogin, Passkey, Password};
        use Stands::{AnotherWay, NoWay, Ready, SecondStep};
        let nothing = Has {
            address: true,
            ..Has::default()
        };
        let both = [Passkey, Password];
        for (has, methods, second_step, stands) in [
            (passkey(), &both[..], true, Ready),
            (passkey(), &[Password], true, AnotherWay),
            (passkey(), &[EmailCode], false, NoWay),
            (with_step(password()), &both, true, Ready),
            (password(), &both, false, Ready),
            // A code by mail is the second thing that it takes to set one up.
            (with_mail(password()), &both, true, SecondStep),
            (password(), &both, true, NoWay),
            // Nobody is asked for a password any more where no rules take one.
            (with_mail(password()), &[Passkey], true, NoWay),
            (with_step(password()), &[Passkey], true, NoWay),
            (with_mail(password()), &[Passkey, EmailCode], false, Ready),
            (
                with_mail(password()),
                &[Passkey, EmailCode],
                true,
                SecondStep,
            ),
            (with_mail(nothing), &[Passkey, EmailCode], false, Ready),
            (with_mail(nothing), &[Passkey, EmailCode], true, NoWay),
            (with_mail(nothing), &both, true, NoWay),
            (
                with_step(with_mail(nothing)),
                &[Passkey, EmailCode],
                true,
                Ready,
            ),
            (nothing, &both, true, NoWay),
            (passkey(), &[OutsideLogin], true, NoWay),
            (passkey(), &[], true, NoWay),
        ] {
            let rules = rules(methods, second_step);
            assert_eq!(has.stands_with(&rules), stands, "{has:?} {rules:?}");
        }
        assert_eq!(passkey().stands_with(&Rules::unreadable()), NoWay);
    }

    #[test]
    fn people_are_counted_by_what_they_have() {
        use Method::{Passkey, Password};
        let (was, becomes) = (
            rules(&[Passkey, Password], false),
            rules(&[Passkey, Password], true),
        );
        let mut weighing = Weighing::new(OrganizationId::new(), &was, &becomes, NOW);
        let all = with_step(Has {
            passkeys: 2,
            ..password()
        });
        for (has, people) in [
            (all, 1),
            (passkey(), 2),
            (with_mail(password()), 4),
            (with_step(password()), 8),
            (Has::default(), 16),
        ] {
            weighing.add_people(&has, people);
        }
        let touches = weighing.touches();
        assert_eq!(touches.people, 31);
        let now = GetIn {
            ready: 15,
            no_way: 16,
            ..GetIn::default()
        };
        assert_eq!(touches.now, now);
        let then = GetIn {
            ready: 11,
            second_step: 4,
            another_way: 0,
            no_way: 16,
        };
        assert_eq!(touches.then, then);
        let has = HasOnly {
            no_second_step: 20,
            only_passkey: 2,
            only_password: 4,
        };
        assert_eq!(touches.has, has);
    }

    /// Signed in `hours` ago, and away for so many minutes until now.
    fn session(proven: &[Proven], hours: i64, away: i64) -> SessionRow {
        let at = NOW - Duration::hours(hours);
        SessionRow {
            person_disabled_at: None,
            revoked_at: None,
            expires_at: NOW + Duration::DAY,
            last_seen_at: NOW - Duration::minutes(away),
            idle: Duration::ZERO,
            seen_in: vec![],
            proofs: proven
                .iter()
                .map(|proven| ProofRow::new(*proven, at))
                .collect(),
        }
    }

    #[test]
    fn whoever_is_signed_in_is_counted_with_why_they_would_not_be() {
        use Method::{Passkey, Password};
        let was = rules(&[Passkey, Password], false);
        let becomes = Rules {
            methods: BTreeSet::from([Passkey, Password]),
            second_step: true,
            idle_minutes: 60,
            longest_hours: 12,
            ..was.clone()
        };
        let totp = Proven::SecondStep(SecondStep::Totp);
        let over = SessionRow {
            revoked_at: Some(NOW),
            ..session(&[PASSKEY], 20, 90)
        };
        let still = |again, too_long, away_too_long, proved_too_little| StillIn {
            people: 1,
            again,
            too_long,
            away_too_long,
            proved_too_little,
        };
        for (sessions, expected) in [
            (vec![], StillIn::default()),
            (vec![session(&[PASSKEY], 1, 1)], still(0, 0, 0, 0)),
            (vec![session(&[PASSWORD, totp], 1, 1)], still(0, 0, 0, 0)),
            (vec![session(&[PASSKEY], 20, 1)], still(1, 1, 0, 0)),
            (vec![session(&[PASSKEY], 2, 90)], still(1, 0, 1, 0)),
            (vec![session(&[PASSWORD], 1, 1)], still(1, 0, 0, 1)),
            (vec![session(&[PASSWORD], 20, 90)], still(1, 1, 1, 1)),
            // One of theirs is lost and another is not.
            (
                vec![session(&[PASSKEY], 1, 1), session(&[PASSKEY], 20, 1)],
                still(1, 1, 0, 0),
            ),
            // What does not open the organization now is not lost.
            (vec![session(&[PASSKEY], 200, 1)], StillIn::default()),
            (vec![over], StillIn::default()),
        ] {
            let mut weighing = Weighing::new(OrganizationId::new(), &was, &becomes, NOW);
            weighing.add_sessions(&sessions);
            assert_eq!(weighing.touches().signed_in, expected, "{sessions:?}");
            let mut same = Weighing::new(OrganizationId::new(), &was, &was, NOW);
            same.add_sessions(&sessions);
            let people = expected.people;
            let none = StillIn {
                people,
                ..StillIn::default()
            };
            assert_eq!(same.touches().signed_in, none);
        }
        // Either change alone leaves them one that is enough.
        let mut mixed = session(&[PASSKEY], 20, 1);
        mixed.proofs.push(ProofRow::new(PASSWORD, NOW));
        let passkey_soon = Rules {
            methods: BTreeSet::from([Passkey]),
            longest_hours: 12,
            ..was.clone()
        };
        let mut weighing = Weighing::new(OrganizationId::new(), &was, &passkey_soon, NOW);
        weighing.add_sessions(&[mixed]);
        assert_eq!(weighing.touches().signed_in, still(1, 0, 0, 0));
    }
}
