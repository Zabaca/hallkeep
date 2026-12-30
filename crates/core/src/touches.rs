//! Whom a change of an organization's sign-in rules touches, in counts and never by name: what somebody
//! has set up is theirs (ticket 24).

use time::Duration;

use crate::{Has, Missing, Next, Rules, SetUp};

/// For how long somebody who joined, or came back, is only counted as that. Whoever is new has the one
/// thing that they joined with. If more were counted of them, it would tell whoever asks before and after
/// that they were here already, and so belong to another organization, which none may learn (ADR 0002).
pub const JOINED_LATELY: Duration = Duration::days(7);

/// What a change of the rules does to people.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touches {
    /// All who belong to the organization. Whom the operator disabled is among them: an organization is
    /// not told of that, and would see it here.
    pub people: u64,
    /// Of them, who joined or came back within [`JOINED_LATELY`]. They are in none of the counts below.
    pub joined_lately: u64,
    /// Of the others, who have not said here that their address is theirs: somebody else wrote it. They are
    /// in none of the counts below. What they can sign in with goes by whether they have shown an address
    /// elsewhere, and so would tell whether it is that one (refusal R43).
    pub address_not_said: u64,
    /// By the rules as they are.
    pub now: GetIn,
    /// By the rules as they would be.
    pub then: GetIn,
    pub worse: Worse,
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

/// Who gets in less easily than now, by where they would stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Worse {
    pub second_step: u64,
    pub another_way: u64,
    pub no_way: u64,
}

/// Where somebody stands with some rules, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stands {
    Ready,
    SecondStep,
    AnotherWay,
    NoWay,
}

impl Has {
    /// How they get in by the rules of the one organization that asks. What another of theirs takes is not
    /// known here, and not told.
    pub(crate) fn stands_with(&self, rules: &Rules) -> Stands {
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

impl Worse {
    fn add(&mut self, now: Stands, then: Stands, people: u64) {
        let count = match then {
            Stands::SecondStep => &mut self.second_step,
            Stands::AnotherWay => &mut self.another_way,
            Stands::NoWay => &mut self.no_way,
            Stands::Ready => return,
        };
        if then > now {
            *count += people;
        }
    }
}

/// Counts what a change from the rules `was` to `becomes` does.
#[derive(Clone, Debug)]
pub struct Weighing<'a> {
    was: &'a Rules,
    becomes: &'a Rules,
    touches: Touches,
}

impl<'a> Weighing<'a> {
    /// So many joined within [`JOINED_LATELY`], and so many of the others have not said that their address
    /// is theirs. Of neither is anything else asked.
    pub fn new(
        was: &'a Rules,
        becomes: &'a Rules,
        joined_lately: u64,
        address_not_said: u64,
    ) -> Self {
        let touches = Touches {
            people: joined_lately + address_not_said,
            joined_lately,
            address_not_said,
            ..Touches::default()
        };
        Self {
            was,
            becomes,
            touches,
        }
    }

    /// So many people have this. The numbers and times in it say no more than whether there is any.
    pub fn add_people(&mut self, has: &Has, people: u64) {
        self.add(has, false, people);
    }

    /// The same where everybody has to come through the outside login by one of the two rules, of people who come by
    /// it or do not. An owner who need not is counted as everybody else: whoever tries other names would otherwise
    /// see in the count which owner has a passkey.
    pub fn add_people_by_login(&mut self, has: &Has, comes_by_it: bool, people: u64) {
        self.add(has, comes_by_it, people);
    }

    /// Whether everybody has to come through the outside login, by the rules of now or then.
    pub fn asks_who_comes_by_it(&self) -> bool {
        self.was.take_only_outside() || self.becomes.take_only_outside()
    }

    fn add(&mut self, has: &Has, comes_by_it: bool, people: u64) {
        let stands = |rules: &Rules| match (rules.take_only_outside(), comes_by_it) {
            (true, true) => Stands::Ready,
            (true, false) => Stands::NoWay,
            (false, _) => has.stands_with(rules),
        };
        let (now, then) = (stands(self.was), stands(self.becomes));
        self.touches.people += people;
        self.touches.now.add(now, people);
        self.touches.then.add(then, people);
        self.touches.worse.add(now, then, people);
    }

    pub fn touches(self) -> Touches {
        self.touches
    }
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use super::*;
    use crate::Method;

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
            password_since: Some(OffsetDateTime::UNIX_EPOCH),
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
        let mut weighing = Weighing::new(&was, &becomes, 32, 64);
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
        // Those who are counted apart are in no other count.
        let apart = (touches.joined_lately, touches.address_not_said);
        assert_eq!((touches.people, apart), (127, (32, 64)));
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
        // Whoever had no way in before is not worse off.
        let worse = Worse {
            second_step: 4,
            ..Worse::default()
        };
        assert_eq!(touches.worse, worse);
    }

    #[test]
    fn only_who_stands_lower_than_before_is_worse_off() {
        use Stands::{AnotherWay, NoWay, Ready, SecondStep};
        let all = [Ready, SecondStep, AnotherWay, NoWay];
        for (was, now) in all.into_iter().enumerate() {
            for (becomes, then) in all.into_iter().enumerate() {
                let mut worse = Worse::default();
                worse.add(now, then, 3);
                let mut expected = [0; 4];
                expected[becomes] = if becomes > was { 3 } else { 0 };
                let counts = [0, worse.second_step, worse.another_way, worse.no_way];
                assert_eq!(counts, expected, "{now:?} {then:?}");
            }
        }
    }
}
