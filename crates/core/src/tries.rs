//! Limits on what anybody may try without having shown who they are (refusal R25, ticket 10b).
//!
//! Every place that takes such a try asks first, and says afterwards when it was a good one. What
//! is asked is counted at once, so that many tries at the same moment do not all get past.

use std::future::Future;
use std::net::IpAddr;

use time::{Duration, OffsetDateTime};

use crate::{AppId, OrganizationId, Storage};

/// Where a request comes from: the address of its connection, unless the operator has named a proxy
/// that may say otherwise. The program puts it with each request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CameFrom(pub IpAddr);

/// The address of the connection itself, whatever a proxy said: whoever is on the other end of it,
/// which is the proxy where there is one. Only for finding out whether that is a proxy of ours (15).
/// For who asks there is [`CameFrom`]. The program puts it with each request too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectedFrom(pub IpAddr);

/// What is tried. What only leaves something behind (a passkey asked for, a sign-in begun, the page
/// about access, a code sent, a password set) never "works": it is counted each time. A failure at one holds back
/// nothing else, so nobody loses their passkey to a stranger who guesses passwords.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Try {
    /// Asking for a passkey, which leaves a row until it is answered.
    PasskeyAsked,
    PasskeyAnswered,
    /// Opening a setup link or a recovery link.
    Link,
    /// Beginning a sign-in to an app or the console, which leaves a row until it is over.
    SignInBegun,
    /// An app with SAML asking, without a page, about somebody who is not signed in. It is answered with a signature and
    /// leaves no row. It is apart from [`Try::SignInBegun`]: an app that asks so before each sign-in would else use up
    /// what the people there have to sign in.
    AskedQuietly,
    /// Looking at the page that says why someone was not let in.
    NoAccessPage,
    /// A key that the API does not know.
    UnknownKey,
    /// An app showing a wrong secret. This, a key and what a proxy shows are secrets that we made, too
    /// long to guess, so they are looked at first and only a wrong one is counted. A right one is
    /// never held back, whatever comes from the same address.
    AppSecret,

    // 12
    Password,
    EmailCodeSent,
    EmailCode,
    SecondStep,
    RecoveryCode,
    /// Asking for a recovery link. It is a letter as [`Try::EmailCodeSent`] is, and counted by itself:
    /// whoever has used up somebody's codes has not taken their way back.
    RecoveryAsked,
    /// Setting a password. Whoever does has shown who they are, or has an invitation by which they join, so
    /// it is counted for the work: hashing costs the most of all that they can ask for.
    PasswordSet,

    // 15
    ProxyKey,

    // 25b
    /// Asking for access to an app. Whatever comes of it, they get the same page.
    AccessAsked,

    // 41. A letter to somebody who signs up counts under each of the next eight.
    /// To this address. Digits that were right give it back.
    SignUpLetter,
    /// From this network, whatever becomes of it: a script that reads its own mail types every code.
    SignUpFrom,
    /// For this app. Digits that were right give it back.
    SignUpOfApp,
    /// For this app from this network. Digits that were right give it back, so it counts the letters that nobody
    /// answered.
    SignUpShare,
    /// The same from this site, which holds one back while the app has few letters left. Whoever has a site of IPv6
    /// has 65,536 networks. It is asked after [`Try::SignUpOfApp`].
    SignUpSite,
    /// For all apps together, asked after [`Try::SignUpOfApp`] and about the app. Digits that were right give it back.
    SignUpOfAll,
    /// For all apps from this site, while all have few letters left. It is asked after [`Try::SignUpOfAll`].
    SignUpSiteOfAll,
    /// To addresses at this domain from this network, whatever becomes of it: whoever has a domain has any number of
    /// addresses there, and reads their mail.
    SignUpDomain,
    /// The last button, from this network and whatever becomes of it. All who sign up to one organization wait in
    /// one line, so this is counted before they do.
    SignUp,
    /// The same with an address at this domain, from everywhere. It is counted here and not with the letters, or a
    /// stranger could use up what a company has by naming addresses there.
    SignUpOfDomain,
    /// Somebody new with an address of this mailbox, from everywhere, counted there too. Right digits give back what
    /// the letter counted for, so else one mailbox with a sign behind its name would make any number of people.
    SignUpOfMailbox,
}

/// How many letters to people who sign up to one app can be without an answer at once, and as many more in a day. An
/// operator sets another number.
pub const SIGN_UP_LETTERS: u32 = 1000;

impl Try {
    /// The name it is counted under.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PasskeyAsked => "passkey_asked",
            Self::PasskeyAnswered => "passkey_answered",
            Self::Link => "link",
            Self::SignInBegun => "sign_in_begun",
            Self::AskedQuietly => "asked_quietly",
            Self::NoAccessPage => "no_access_page",
            Self::UnknownKey => "unknown_key",
            Self::AppSecret => "app_secret",
            Self::Password => "password",
            Self::EmailCodeSent => "email_code_sent",
            Self::EmailCode => "email_code",
            Self::SecondStep => "second_step",
            Self::RecoveryCode => "recovery_code",
            Self::RecoveryAsked => "recovery_asked",
            Self::PasswordSet => "password_set",
            Self::ProxyKey => "proxy_key",
            Self::AccessAsked => "access_asked",
            Self::SignUpLetter => "sign_up_letter",
            Self::SignUpFrom => "sign_up_from",
            Self::SignUpOfAll => "sign_up_of_all",
            Self::SignUpSiteOfAll => "sign_up_site_of_all",
            Self::SignUpOfApp => "sign_up_of_app",
            Self::SignUpShare => "sign_up_share",
            Self::SignUpSite => "sign_up_site",
            Self::SignUpDomain => "sign_up_domain",
            Self::SignUp => "sign_up",
            Self::SignUpOfDomain => "sign_up_of_domain",
            Self::SignUpOfMailbox => "sign_up_of_mailbox",
        }
    }
}

/// So many at once, and one more each time that `every` has passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    pub at_once: u32,
    pub every: Duration,
}

/// So many that do not work, and then each holds the next one back for twice as long as the one
/// before did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Growing {
    pub free: u32,
    pub first: Duration,
    pub longest: Duration,
    /// When nothing was tried for this long after a wait was over, it begins anew.
    pub forgotten: Duration,
}

/// How often something may be tried. All of these count at once, and one that is used up holds back
/// the try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TryLimits {
    /// From one network, whatever it is about. An office is one, so this is wide.
    pub of_network: Rate,
    /// Whether that is a whole site of IPv6, whose first 48 bits are the same.
    pub is_of_a_site: bool,
    /// Whether that is counted for each thing that it is about by itself.
    pub is_of_each: bool,
    /// So many at once from one network in its place, while more than half is used of what the last try before it in
    /// the same step that has something for everybody has. So whoever is there first with many networks leaves room
    /// for others.
    pub when_short: Option<u32>,
    /// Whoever has no more than so many open of what this has for everybody is not held back by one after it that
    /// [spares](Self::spares_few) them.
    pub are_few: Option<u32>,
    /// Whether it takes from everybody together, whatever it is about, and lets those that have few open take as much
    /// again as there is.
    pub spares_few: bool,
    /// About one person or thing from one network. Nobody elsewhere is held back by it.
    pub of_one: Option<Growing>,
    /// About one person from everywhere together, where strangers cannot use it up or where there has
    /// to be an end. It does not count in a browser in which that person signed in before.
    pub of_person: Option<Rate>,
}

/// What someone may do whose browser shows that they signed in there before. It is theirs alone, so
/// nobody at the same address takes it from them.
pub const OWN_TRIES: Rate = Rate {
    at_once: 100,
    every: Duration::seconds(5),
};

/// What one key or session may ask of the API, over all copies of the program.
pub const ASKS: Rate = Rate {
    at_once: 100,
    every: Duration::milliseconds(100),
};

/// How often one organization can have an app asked with a token that somebody has typed: 30 in the first hour, and 15 in
/// each one after it. The address is typed as well, so this is what our program can be made to send to others.
pub const TRIES_OF_APPS: Rate = Rate {
    at_once: 15,
    every: Duration::minutes(4),
};

impl Try {
    /// As they are when the operator says nothing.
    pub fn limits(self) -> TryLimits {
        self.limits_with(SIGN_UP_LETTERS)
    }

    /// The numbers are for an office of 500 people behind one address, who all come at the same
    /// moment, each on the way to two apps. `letters` is what one app has as [`SIGN_UP_LETTERS`].
    pub fn limits_with(self, letters: u32) -> TryLimits {
        // In whole microseconds: the database counts no less, and refuses the rest.
        let a_day_for = |many: u32| Duration::microseconds(86_400_000_000 / i64::from(many.max(1)));
        let of_all = letters.saturating_mul(3);
        let rate = |at_once, every| Rate { at_once, every };
        let network = |at_once, every| TryLimits {
            of_network: rate(at_once, every),
            is_of_a_site: false,
            is_of_each: false,
            when_short: None,
            are_few: None,
            spares_few: false,
            of_one: None,
            of_person: None,
        };
        // A long random secret, which nobody guesses. This is against the work that a wrong one makes,
        // and keeps a program that has a wrong one from using up what its neighbours may do.
        let secret = |every| TryLimits {
            of_one: Some(Growing {
                free: 100,
                first: Duration::SECOND,
                longest: Duration::minutes(5),
                forgotten: Duration::minutes(10),
            }),
            ..network(300, every)
        };
        let guessed = TryLimits {
            of_one: Some(Growing {
                free: 10,
                first: Duration::seconds(10),
                longest: Duration::minutes(15),
                forgotten: Duration::DAY,
            }),
            ..network(500, Duration::seconds(20))
        };
        match self {
            Self::PasskeyAsked | Self::SignInBegun | Self::AskedQuietly => {
                network(1000, Duration::milliseconds(200))
            }
            Self::NoAccessPage | Self::AccessAsked => network(500, Duration::seconds(2)),
            // Each that does not work is an entry in the audit log.
            Self::PasskeyAnswered => network(500, Duration::seconds(10)),
            Self::Link => network(100, Duration::seconds(10)),
            Self::UnknownKey => secret(Duration::SECOND),
            Self::AppSecret | Self::ProxyKey => secret(Duration::seconds(10)),
            // A letter is work for others and a nuisance to whoever gets it, so this has an end for all
            // networks together. A stranger who has several can use it up, and then a new browser of
            // that person has to wait, or use a passkey.
            Self::EmailCodeSent | Self::RecoveryAsked => TryLimits {
                of_one: Some(Growing {
                    free: 5,
                    first: Duration::MINUTE,
                    longest: Duration::minutes(15),
                    forgotten: Duration::HOUR,
                }),
                of_person: Some(rate(40, Duration::minutes(14))),
                ..network(500, Duration::seconds(5))
            },
            // Only someone who has the first step gets here, so no stranger uses this up. It is six
            // digits, so all networks together have so many. One that never stops gets 96 a day, and
            // `of_person` takes in half as many again.
            Self::SecondStep => TryLimits {
                of_person: Some(rate(100, Duration::minutes(10))),
                ..guessed
            },
            // Anybody can try these about anybody, so there is no limit for all networks together: it
            // would shut out the person. A password is long, so is a recovery code, and of a code by
            // email each has its own few tries.
            Self::Password | Self::EmailCode | Self::RecoveryCode => guessed,
            // To whoever a stranger names, of whom Hallkeep knows nothing. Codes to sign in with are counted apart,
            // so whoever is known loses no way in by it.
            Self::SignUpLetter => TryLimits {
                of_one: Some(Growing {
                    free: 5,
                    first: Duration::MINUTE,
                    longest: Duration::minutes(15),
                    forgotten: Duration::HOUR,
                }),
                of_person: Some(rate(6, Duration::hours(4))),
                ..network(500, Duration::seconds(5))
            },
            // A hall of 300 people who sign up at once. After that a script gets 360 an hour.
            Self::SignUpFrom => network(300, Duration::seconds(10)),
            // It spares the operator's mail server, whose letters would land in spam for everybody. Whoever uses it
            // up keeps everybody new out of this app, and nobody who is here.
            Self::SignUpOfApp => TryLimits {
                of_person: Some(rate(letters, a_day_for(letters))),
                are_few: Some((letters / 10).max(1)),
                ..network(500, Duration::seconds(5))
            },
            // Three apps that are attacked use it up. Then each that has little open still gets a tenth of its own, so
            // nobody shuts the apps of others.
            Self::SignUpOfAll => TryLimits {
                of_person: Some(rate(of_all, a_day_for(of_all))),
                spares_few: true,
                ..network(500, Duration::seconds(5))
            },
            // An office of 100 people who sign up on the same morning, some of whom ask twice. Four networks use up
            // half of what an app has.
            Self::SignUpShare => TryLimits {
                is_of_each: true,
                ..network((letters / 8).max(1), a_day_for(letters) * 10)
            },
            // From then on it takes 25 sites for the other half. Before that a site is not looked at: the phones of
            // one company can be in a single one. It is counted all the while, and ten sites, each with all that they
            // can have again, take no more than comes back.
            Self::SignUpSite => TryLimits {
                is_of_a_site: true,
                is_of_each: true,
                when_short: Some((letters / 50).max(1)),
                ..network(letters, a_day_for(letters) * 10)
            },
            Self::SignUpSiteOfAll => TryLimits {
                is_of_a_site: true,
                when_short: Some((letters / 50).max(1)),
                ..network(of_all, a_day_for(of_all) * 10)
            },
            // The same office, with addresses at its own domain. A script with a domain of its own has 144 a day after
            // that, and leaves most of what its network has to the others there.
            Self::SignUpDomain => TryLimits {
                is_of_each: true,
                ..network(120, Duration::minutes(10))
            },
            // A large company on its first day.
            Self::SignUpOfDomain => TryLimits {
                of_person: Some(rate(500, Duration::MINUTE)),
                is_of_each: true,
                ..network(500, Duration::MINUTE)
            },
            // A family that shares one, or somebody who tries an app out under several names.
            Self::SignUpOfMailbox => TryLimits {
                of_person: Some(rate(5, Duration::DAY)),
                is_of_each: true,
                ..network(5, Duration::DAY)
            },
            // Half of the line that they wait in, which is done with two in a tenth of a second: no network fills
            // it, and none keeps up with it. A hall of 300 is through in two minutes.
            Self::SignUp => network(50, Duration::milliseconds(500)),
            // As many for whoever changes theirs as for whoever guesses it.
            Self::PasswordSet => guessed,
        }
    }

    /// Whether what it is about is a person, by their address or id, or by the invitation that they have.
    pub fn is_about_a_person(self) -> bool {
        matches!(
            self,
            Self::Password
                | Self::EmailCodeSent
                | Self::EmailCode
                | Self::SecondStep
                | Self::RecoveryCode
                | Self::RecoveryAsked
                | Self::PasswordSet
                | Self::SignUpLetter
        )
    }
}

/// One try. It has no `Debug`, because `about` can be somebody's address.
#[derive(Clone, Copy)]
pub struct Attempt<'a> {
    pub what: Try,
    /// Whom or what it is about, as it was sent: an address, a person's id, a client id, the hash of
    /// a key. The same whether that exists or not. Only its hash is kept, and small and capital
    /// letters are the same.
    pub about: Option<&'a [u8]>,
    /// None where it is not known, as in a test without a connection.
    pub from: Option<CameFrom>,
    /// The app that it is about, and the organization that it belongs to, whose log says how often this
    /// was refused.
    pub at: Option<(OrganizationId, AppId)>,
    /// The hash of the cookie of a session that the browser shows, whether that is still open or
    /// not. Someone signed in there, so they are not counted with strangers at the same address.
    pub session: Option<[u8; 32]>,
}

/// No longer than this has whoever made a try to wait when there was no turn to count it, which comes of what others
/// do. So a wait as short as this is told as that alone, and never as too many tries.
pub const A_MOMENT: Duration = Duration::seconds(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "a try that has to wait must not be looked at"]
pub enum MayTry {
    Now,
    /// Not before this has passed. Say so, and look at nothing.
    After(Duration),
}

pub trait Tries: Storage {
    /// Whether to look at this try, which counts it as one that failed.
    fn may_try(
        &self,
        attempt: Attempt<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<MayTry, Self::Error>> + Send;

    /// The same for something that counts as several tries: as all of them, or as none when one has to wait.
    /// Which one that is, and for how long. No more than one of them can have a wait that grows
    /// ([`TryLimits::of_one`]).
    fn may_try_all(
        &self,
        attempts: &[Attempt<'_>],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Result<(), (usize, Duration)>, Self::Error>> + Send;

    /// The try was a good one, so it does not count against anybody. Whoever made it goes on whatever
    /// becomes of this: what cannot be put right now is put right a little later.
    fn it_worked(&self, attempt: Attempt<'_>) -> impl Future<Output = ()> + Send;
}

pub trait Asking: Storage {
    /// Takes one from [`ASKS`] of a key or session that was let in, by its hash.
    fn may_ask(
        &self,
        caller: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<MayTry, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failure at one would hold back another that is counted under the same name.
    #[test]
    fn each_try_is_counted_under_a_name_of_its_own() {
        let all = [
            Try::PasskeyAsked,
            Try::PasskeyAnswered,
            Try::Link,
            Try::SignInBegun,
            Try::AskedQuietly,
            Try::NoAccessPage,
            Try::UnknownKey,
            Try::AppSecret,
            Try::Password,
            Try::EmailCodeSent,
            Try::EmailCode,
            Try::SecondStep,
            Try::RecoveryCode,
            Try::RecoveryAsked,
            Try::PasswordSet,
            Try::ProxyKey,
            Try::AccessAsked,
            Try::SignUpLetter,
            Try::SignUpFrom,
            Try::SignUpOfApp,
            Try::SignUpShare,
            Try::SignUpSite,
            Try::SignUpOfAll,
            Try::SignUpSiteOfAll,
            Try::SignUpDomain,
            Try::SignUp,
            Try::SignUpOfDomain,
            Try::SignUpOfMailbox,
        ];
        let mut names = all.map(Try::as_str);
        names.sort_unstable();
        assert!(names.is_sorted_by(|one, next| one < next), "{names:?}");
    }

    /// What a stranger can try about somebody has no end for all networks together, but for letters.
    #[test]
    fn no_stranger_uses_up_the_tries_of_a_person() {
        use Try::{EmailCode, EmailCodeSent, Password, RecoveryAsked, RecoveryCode, SecondStep};
        for what in [Password, EmailCode, RecoveryCode] {
            assert_eq!(what.limits().of_person, None);
        }
        let with_an_end = [SecondStep, EmailCodeSent, RecoveryAsked];
        for what in [Password, EmailCode, RecoveryCode]
            .iter()
            .chain(&with_an_end)
        {
            assert!(what.is_about_a_person());
            assert!(what.limits().of_one.is_some());
        }
        // One network alone does not use up what there is an end to.
        for what in with_an_end {
            let limits = what.limits();
            let (of_one, of_person) = (limits.of_one.unwrap(), limits.of_person.unwrap());
            assert!(of_one.free * 4 <= of_person.at_once);
            assert!(of_one.longest > of_person.every);
        }
        // What one letter costs is written down in ticket 41, with whom each number hits by mistake.
        let letter = Try::SignUpLetter.limits();
        assert_eq!(
            letter.of_person,
            Some(Rate {
                at_once: 6,
                every: Duration::hours(4)
            })
        );
        assert_eq!(letter.of_one.unwrap().free, 5);
        let from = Try::SignUpFrom.limits();
        assert_eq!(
            from.of_network,
            Rate {
                at_once: 300,
                every: Duration::seconds(10)
            }
        );
        assert_eq!((from.of_one, from.of_person), (None, None));
        let app = Try::SignUpOfApp.limits();
        assert_eq!(
            app.of_person,
            Some(Rate {
                at_once: 1000,
                every: Duration::milliseconds(86_400)
            })
        );
        let all = Try::SignUpOfAll.limits();
        assert_eq!(
            all.of_person,
            Some(Rate {
                at_once: 3000,
                every: Duration::milliseconds(28_800)
            })
        );
        // An office of 100 has room for all of them at once. No network has much of an app, and ten of them, each with
        // all that it can have again, take no more than comes back.
        let share = Try::SignUpShare.limits();
        let domain = Try::SignUpDomain.limits();
        assert!(share.is_of_each && domain.is_of_each);
        assert_eq!((share.of_network.at_once, share.when_short), (125, None));
        assert_eq!(share.of_network.every, app.of_person.unwrap().every * 10);
        assert_eq!(domain.of_network.at_once, 120);
        assert_eq!(domain.when_short, None);
        assert_eq!(Try::SignUpOfDomain.limits().of_person.unwrap().at_once, 500);
        // A site alone is never held back before everybody is, but where there is little left.
        for (site, everybody) in [(Try::SignUpSite, app), (Try::SignUpSiteOfAll, all)] {
            let (site, everybody) = (site.limits(), everybody.of_person.unwrap());
            assert!(site.is_of_a_site);
            assert_eq!(site.when_short, Some(20));
            assert_eq!(site.of_network.at_once, everybody.at_once);
            assert_eq!(site.of_network.every, everybody.every * 10);
        }
        assert_eq!((app.are_few, all.spares_few), (Some(100), true));
        // Whatever an operator says, the database can count it.
        let of_letters = [
            Try::SignUpOfApp,
            Try::SignUpShare,
            Try::SignUpSite,
            Try::SignUpOfAll,
            Try::SignUpSiteOfAll,
        ];
        for letters in (1..=2000).chain([99_999, 100_000]) {
            for what in of_letters {
                let limits = what.limits_with(letters);
                for rate in [Some(limits.of_network), limits.of_person]
                    .into_iter()
                    .flatten()
                {
                    assert_eq!(rate.every.whole_nanoseconds() % 1000, 0, "{letters}");
                    assert!(rate.every.is_positive());
                }
            }
        }
        // However few an operator allows, there is one.
        for what in of_letters {
            let fewest = what.limits_with(1);
            assert!(fewest.of_network.at_once >= 1 && fewest.when_short != Some(0));
            assert_ne!(fewest.are_few, Some(0));
            assert!(fewest.of_person.is_none_or(|rate| rate.at_once >= 1));
        }
        // Fewer than the 100 that wait for one organization at most.
        let last = Try::SignUp.limits();
        assert_eq!(
            last.of_network,
            Rate {
                at_once: 50,
                every: Duration::milliseconds(500)
            }
        );
        assert_eq!((last.of_one, last.of_person), (None, None));
        // Neither is held back by the network before what is meant to hold it back.
        for what in [letter, app, all] {
            assert!(what.of_network.at_once > from.of_network.at_once);
            assert!(what.of_network.every < from.of_network.every);
        }
        for what in [Try::PasskeyAsked, Try::PasskeyAnswered, Try::UnknownKey] {
            assert!(!what.is_about_a_person());
            assert_eq!(what.limits().of_person, None);
        }
    }
}
