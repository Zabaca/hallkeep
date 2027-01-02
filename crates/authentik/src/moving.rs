use std::collections::{BTreeMap, BTreeSet};

use hallkeep_core::{Holder, IdsOf, SignsInBy};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{Condition, Gate, Left, Why};

/// The number that authentik has for somebody.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TheirPerson(pub i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TheirGroup(pub Uuid);

/// The short name of an app there, which is in its addresses.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TheirApp(pub String);

/// All that comes across, and all that does not.
#[derive(Clone, Debug)]
pub struct Moving {
    /// Which authentik it was read from, such as 2026.11.1.
    pub version: String,
    /// Those who can sign in there. Somebody disabled, and a program, is in `left`.
    pub people: BTreeMap<TheirPerson, Person>,
    /// The addresses of those who are disabled there, unless somebody who comes has it now.
    pub disabled: BTreeMap<TheirPerson, String>,
    pub groups: BTreeMap<TheirGroup, Group>,
    pub apps: BTreeMap<TheirApp, App>,
    /// The flows that can turn people away, each once, with the apps that are behind it.
    pub gates: Vec<Gate>,
    pub left: Vec<Left>,
    /// How long authentik keeps its log, as it writes that.
    pub log_kept: String,
    /// Whether a page there has people write something of their own that somebody's code may make an id of.
    pub writes_attributes: bool,
    /// The same of the attribute `upn`, of which authentik itself can make one.
    pub writes_upn: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    /// As Hallkeep writes it. None when there is none, or none that Hallkeep takes, which is in `left`.
    /// Nobody has verified it here, whatever authentik says of it.
    pub address: Option<String>,
    /// Whether authentik's settings let them write another address there for themselves. Then it says
    /// nothing of whose it is.
    pub changes_address: bool,
    /// The same of what they sign in as there, by which an app may know them.
    pub changes_login: bool,
    /// The same of what they are called.
    pub changes_name: bool,
    pub made_at: OffsetDateTime,
    /// Whether their password is locked there. 2026.8 locks none.
    pub locked: bool,
    /// When their password was set there, or they were made when they have none. In the database it is
    /// beside the hash, and shows that the two are of the same person.
    pub password_set_at: Option<OffsetDateTime>,
    pub known_as: KnownAs,
}

/// Every id that an app there can know somebody by. Which one it is, the app says: [`App::known_by`].
/// The app has to get the same one from Hallkeep, or it makes them a second account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownAs {
    pub hashed: String,
    pub number: TheirPerson,
    pub uuid: Uuid,
    pub login: String,
    /// The address as it is written there, which can differ from the one that Hallkeep keeps.
    pub address: String,
    /// authentik tells `hashed` for whoever has none.
    pub upn: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum KnownBy {
    Hashed,
    Number,
    Uuid,
    Login,
    Address,
    Upn,
}

impl KnownBy {
    /// As authentik names it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Hashed => "hashed_user_id",
            Self::Number => "user_id",
            Self::Uuid => "user_uuid",
            Self::Login => IdsOf::LOGIN,
            Self::Address => "user_email",
            Self::Upn => "user_upn",
        }
    }
}

/// A group with those who are in it themselves. Who is only in a group below it is not in it, as for an
/// app there that asks for somebody's groups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub members: BTreeSet<TheirPerson>,
}

#[derive(Clone, Debug)]
pub struct App {
    pub title: String,
    pub launch_address: Option<String>,
    pub connection: Connection,
    /// None when it is told of nobody, as an app without a connection.
    pub known_by: Option<KnownBy>,
    pub access: Access,
    /// The flows that can turn people away on their way to it there, and that somebody said yes to. Who can
    /// open it here may be more than could there by as many as those flows turned away.
    pub let_past: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum Connection {
    Oidc(Oidc),
    /// For the host where people open the app.
    FrontCheck {
        host: String,
    },
    Saml(Saml),
    /// It is a mere link there, or is connected in a way that Hallkeep has not. `left` says which.
    None,
}

impl Connection {
    /// To hold it against an app here. None of one that is not connected.
    pub fn signs_in_by(&self) -> Option<SignsInBy> {
        match self {
            Self::Oidc(oidc) => Some(SignsInBy::Oidc(oidc.redirect_addresses.clone())),
            Self::FrontCheck { host } => Some(SignsInBy::FrontCheck(host.clone())),
            Self::Saml(_) => Some(SignsInBy::Saml),
            Self::None => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Oidc {
    /// The number that authentik has for the connection.
    pub number: i64,
    pub client_id: String,
    /// Whether it cannot keep a secret, as in a browser or on a phone.
    pub public: bool,
    /// Those that are written out there. A pattern is in `left`, and never becomes an address.
    pub redirect_addresses: Vec<String>,
    pub logout_addresses: Vec<String>,
    /// Where it is told that someone signed out.
    pub tell_sign_out_address: Option<String>,
    pub offline_access: bool,
    /// Whether the ID token says who somebody is, and not only their id.
    pub told_in_id_token: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saml {
    /// What the app calls itself.
    pub app_id: Option<String>,
    pub answer_at: String,
}

/// Who can open an app once it is here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Access {
    /// Just those it was given to there, each group with all the groups below it.
    To(BTreeSet<Holder<TheirPerson, TheirGroup>>),
    /// For a group made of those who could open it when it was read, for a look: Hallkeep has no word for
    /// the rule that was there.
    Made {
        who: BTreeSet<TheirPerson>,
        from: Frozen,
    },
    /// Its access rests on something that does not come across.
    Nobody {
        /// Never empty.
        because: Vec<Condition>,
        /// Whoever could open it whatever these conditions say, for whoever looks at it to begin with.
        /// They are not let in by this.
        surely: BTreeSet<Holder<TheirPerson, TheirGroup>>,
    },
}

/// The rule there that became a list of people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frozen {
    /// Nothing was bound to it, so it was open to everybody.
    OpenToAll,
    /// Everybody but some.
    AllBut,
    /// Those who are in each of several groups.
    InAllOf,
}

impl Access {
    /// Everyone who can open the app by this.
    pub fn who(&self, groups: &BTreeMap<TheirGroup, Group>) -> BTreeSet<TheirPerson> {
        let to = match self {
            Self::To(to) => to,
            Self::Made { who, .. } => return who.clone(),
            Self::Nobody { .. } => return BTreeSet::new(),
        };
        let mut who = BTreeSet::new();
        for holder in to {
            match holder {
                Holder::Person(person) => {
                    who.insert(*person);
                }
                Holder::Group(group) => {
                    who.extend(
                        groups
                            .get(group)
                            .into_iter()
                            .flat_map(|group| &group.members),
                    );
                }
            }
        }
        who
    }
}

/// Who signed themselves up there, and who changed their own details.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnChanges {
    /// Each with the last time.
    pub last: BTreeMap<TheirPerson, OffsetDateTime>,
    /// Those who were made by a page there, and wrote on it who they are.
    pub signed_up: BTreeMap<TheirPerson, OffsetDateTime>,
    /// Whoever saved something of their own that an app can know them by, also when it is long ago and nobody can
    /// write it any more.
    pub wrote: BTreeMap<TheirPerson, Wrote>,
    /// Nothing is known of what was before. None when its log is empty, and then nothing is known at all.
    pub since: Option<OffsetDateTime>,
}

/// Whether somebody changed something of their own, as far as the log tells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ByLog {
    /// It was so before they saved it, or they never did.
    #[default]
    Same,
    /// They saved it, and nothing tells what it was before.
    NobodyKnows,
    Changed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wrote {
    /// What they sign in as there.
    pub login: ByLog,
    /// Whether the one that they have now is one that they saved. Somebody else can have put it right since.
    pub has_login_they_wrote: bool,
    pub address: ByLog,
    /// The attribute `upn`.
    pub upn: ByLog,
    /// The most of all that somebody's code can read, these two among it.
    pub any: ByLog,
}

/// What authentik itself answered, for every person who comes and every app: who can open it. It asks
/// neither whether they can sign in nor what the app's flow does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub opens: BTreeMap<TheirApp, BTreeSet<TheirPerson>>,
}

/// Where Hallkeep and authentik say different things about one person and one app.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Difference {
    pub app: TheirApp,
    pub person: TheirPerson,
    pub is: Differs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Differs {
    /// They could open it here, and authentik says no. It must never be: nothing is applied then.
    GetsIn,
    /// They could open it there, and cannot here, since nobody can. The report says why.
    Announced,
    /// The same, and nothing says why. Somebody changed something there, or this is a fault of Hallkeep.
    LosesIt,
}

impl Moving {
    /// Each pair on which authentik's own answer is another one.
    pub fn against(&self, said: &Said) -> Vec<Difference> {
        let nobody = BTreeSet::new();
        let mut differences = Vec::new();
        for (id, app) in &self.apps {
            let ours = app.access.who(&self.groups);
            let theirs = said.opens.get(id).unwrap_or(&nobody);
            let announced = matches!(app.access, Access::Nobody { .. });
            let loses = if announced {
                Differs::Announced
            } else {
                Differs::LosesIt
            };
            let gets = ours.difference(theirs).map(|who| (*who, Differs::GetsIn));
            let lost = theirs.difference(&ours).map(|who| (*who, loses));
            differences.extend(gets.chain(lost).map(|(person, is)| Difference {
                app: id.clone(),
                person,
                is,
            }));
        }
        differences
    }

    /// What somebody has to settle in authentik before anything can come: two people with one address, and
    /// groups that would have one name.
    pub fn stopped_by(&self) -> impl Iterator<Item = &Left> {
        let left = self.left.iter();
        left.filter(|left| matches!(left.why, Why::SameAddress(_) | Why::SameName(_)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROBIN: TheirPerson = TheirPerson(1);
    const SAM: TheirPerson = TheirPerson(2);
    const CLINIC: TheirGroup = TheirGroup(Uuid::from_u128(1));

    fn groups() -> BTreeMap<TheirGroup, Group> {
        let clinic = Group {
            title: "Clinic".to_owned(),
            members: BTreeSet::from([ROBIN]),
        };
        BTreeMap::from([(CLINIC, clinic)])
    }

    #[test]
    fn whoever_is_named_can_open_it_and_nobody_else() {
        let clinic = Access::To(BTreeSet::from([Holder::Group(CLINIC)]));
        assert_eq!(clinic.who(&groups()), BTreeSet::from([ROBIN]));
        let sam = Access::To(BTreeSet::from([Holder::Person(SAM)]));
        assert_eq!(sam.who(&groups()), BTreeSet::from([SAM]));
        // A group that did not come across opens nothing.
        assert_eq!(clinic.who(&BTreeMap::new()), BTreeSet::new());
        assert_eq!(Access::To(BTreeSet::new()).who(&groups()), BTreeSet::new());
    }

    #[test]
    fn an_app_for_nobody_lets_in_not_even_those_who_surely_could() {
        let access = Access::Nobody {
            because: vec![Condition::Ends],
            surely: BTreeSet::from([Holder::Person(SAM), Holder::Group(CLINIC)]),
        };
        assert_eq!(access.who(&groups()), BTreeSet::new());
    }
}
