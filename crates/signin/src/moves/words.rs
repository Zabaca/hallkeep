//! What the page says, in the order in which it is read. There are two readers: the owner, who alone knows whose
//! an address is and who still works there, and whoever runs the move, who knows authentik. The owner's part names
//! nothing that only the other one understands.

use std::collections::BTreeMap;

use hallkeep_core::{
    AppComes, CalledHere, CameBefore, ComesIn, FirstDay, HereAlready, IdsOf, KeptOtherwise,
    MoveList, OwnerWaits, PerhapsAnother, PersonComes, Rules, WhyLetter, WhyLoginStays, WhyNoId,
    WhyNoIds, WhyShut, WhyStays, day_and_time,
};
use time::{Duration, OffsetDateTime};

use super::{FOLDED, ON_A_PAGE};
use crate::when::{When, day};

/// Whoever changed their details longer ago is named in a list that is closed.
const LATELY: Duration = Duration::days(90);

/// What the page needs to know beside the list.
#[derive(Clone, Debug)]
pub(super) struct Around {
    /// The host of the server that they come from.
    pub old: String,
    /// The host of this one.
    pub new: String,
    pub sends_mail: bool,
    pub rules: Rules,
    pub now: OffsetDateTime,
}

/// Somebody in a list, or an app.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Line {
    pub name: String,
    pub address: String,
    /// What else there is to say of them here.
    pub more: Vec<String>,
    pub at: Option<OffsetDateTime>,
}

impl Line {
    /// With the address that counts here. What they sign in as there stands beside it wherever the address does not
    /// show it: an app can go on being told it.
    fn of(person: &PersonComes) -> Self {
        let mut more = Vec::new();
        more.extend(signs_in_as(&person.login, &person.address));
        if person.address_here.is_some() {
            more.push(format!("the old login has {} by now", person.address));
        }
        Self {
            name: person.name.clone(),
            address: person
                .address_here
                .as_ref()
                .unwrap_or(&person.address)
                .clone(),
            more,
            at: None,
        }
    }

    fn of_before(one: &CameBefore, more: Vec<String>) -> Self {
        Self {
            name: one.name.clone(),
            address: one.address.clone(),
            more,
            at: None,
        }
    }

    fn of_owner(owner: &OwnerWaits) -> Self {
        Self {
            name: owner.name.clone(),
            address: owner.address.clone(),
            ..Self::default()
        }
    }

    fn and(mut self, more: &str) -> Self {
        self.more.push(more.to_owned());
        self
    }

    pub fn day(&self) -> Option<When> {
        self.at.as_ref().map(day)
    }
}

/// None when the address shows it.
fn signs_in_as(login: &str, address: &str) -> Option<String> {
    let front = address.split('@').next().unwrap_or_default();
    let is_shown = [front, address]
        .iter()
        .any(|shown| shown.eq_ignore_ascii_case(login));
    (!is_shown).then(|| format!("signs in at the old login as {login}"))
}

/// One thing to read, with the names of those of whom it is so.
#[derive(Debug, Default)]
pub(super) struct Item {
    /// Its page, when it needs one.
    pub key: String,
    pub says: String,
    /// What it means and what to do about it.
    pub then: Vec<String>,
    pub names: Vec<Line>,
    pub is_open: bool,
    /// The page counts these beside the button, and leads to each from there.
    pub mark: Option<Mark>,
    /// By what the page leads to it. Only what is marked has one.
    pub anchor: Option<String>,
}

/// What stands beside the button of all that has one mark.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Marked<'a> {
    pub says: String,
    /// The anchor of each, and what it says.
    pub leads_to: Vec<(&'a str, &'a str)>,
}

/// Until when something has to be right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    /// By a yes an id is kept that may be another person's, and that is for good.
    BeforeYes,
    /// A yes makes it no worse. It would do harm once an app is switched.
    BeforeSwitch,
}

impl Mark {
    pub fn says(self) -> &'static str {
        match self {
            Self::BeforeYes => "Look at this before you say yes",
            Self::BeforeSwitch => "To put right before the switch",
        }
    }
}

impl Item {
    pub fn has_pages(&self) -> bool {
        self.names.len() > ON_A_PAGE
    }

    /// What is marked is never closed: on paper the names would be missing.
    pub fn opens(&self) -> bool {
        self.mark.is_some() || self.is_open && self.names.len() <= FOLDED
    }
}

#[derive(Debug, Default)]
pub(super) struct Chapter {
    pub title: &'static str,
    pub says: Vec<String>,
    pub items: Vec<Item>,
    pub after: Vec<String>,
}

/// The whole of it. What there is none of is not in it.
#[derive(Debug, Default)]
pub(super) struct Read {
    /// How many there are, how many come and how many do not.
    pub adds_up: String,
    /// Whether a password comes for anybody.
    pub copies_passwords: bool,
    pub first: Vec<Item>,
    /// What only an owner can say.
    pub owner: Vec<Chapter>,
    /// What whoever runs the move has to look at.
    pub helper: Vec<Item>,
}

impl Read {
    pub fn items(self) -> impl Iterator<Item = Item> {
        let owner = self.owner.into_iter().flat_map(|one| one.items);
        self.first.into_iter().chain(owner).chain(self.helper)
    }

    /// Beside the button: what a yes would do in spite of what is marked, and what of it can wait.
    pub fn marked(&self) -> Vec<Marked<'_>> {
        let all = |mark| {
            let owner = self.owner.iter().flat_map(|one| &one.items);
            let all = self.first.iter().chain(owner);
            let all = all.filter(|item| item.mark == Some(mark));
            let all = all.filter_map(|item| Some((item.anchor.as_deref()?, &*item.says)));
            all.collect::<Vec<_>>()
        };
        let (before_yes, before_switch) = (all(Mark::BeforeYes), all(Mark::BeforeSwitch));
        let (yes, switch) = (before_yes.len(), before_switch.len());
        let things = |count, mark: Mark| {
            format!(
                "{} marked \"{}\"",
                many(count, "thing", "things"),
                mark.says()
            )
        };
        let mut says = Vec::new();
        if yes > 0 {
            says.push(Marked {
                says: format!(
                    "First read the {}. Not all that a yes copies can be put right later.",
                    things(yes, Mark::BeforeYes)
                ),
                leads_to: before_yes,
            });
        }
        if switch > 0 {
            says.push(Marked {
                says: format!(
                    "The {} can wait until an app is switched, but no longer. A yes now makes {} no worse: it copies people and switches no app.",
                    things(switch, Mark::BeforeSwitch),
                    if switch == 1 { "it" } else { "them" }
                ),
                leads_to: before_switch,
            });
        }
        says
    }
}

/// One, or how many.
fn many(count: usize, one: &str, more: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {more}")
    }
}

pub(super) fn people(count: usize) -> String {
    many(count, "person", "people")
}

/// So many people, and what one of them does or what more of them do.
fn who(count: usize, does: &str, they_do: &str) -> String {
    many(
        count,
        &format!("person {does}"),
        &format!("people {they_do}"),
    )
}

fn titles(titles: &[&str]) -> String {
    match titles {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [all @ .., last] => format!("{} and {last}", all.join(", ")),
    }
}

/// For an address that is not in a list, by the clock of Greenwich.
fn date(at: OffsetDateTime) -> String {
    let at = at.to_offset(time::UtcOffset::UTC);
    format!("{} {} {}", at.day(), at.month(), at.year())
}

fn sorted(mut lines: Vec<Line>) -> Vec<Line> {
    lines.sort_by_cached_key(|line| (line.name.to_lowercase(), line.address.clone()));
    lines
}

fn those(list: &MoveList, are: impl Fn(&PersonComes) -> bool) -> Vec<Line> {
    let people = list.people.values().filter(|one| are(one));
    sorted(people.map(Line::of).collect())
}

fn named<'a>(list: &MoveList, ids: impl IntoIterator<Item = &'a String>) -> Vec<Line> {
    let people = ids.into_iter().filter_map(|id| list.people.get(id));
    sorted(people.map(Line::of).collect())
}

/// None when nobody is in it.
fn item(key: &str, names: Vec<Line>, says: impl FnOnce(usize) -> String) -> Option<Item> {
    (!names.is_empty()).then(|| Item {
        key: key.to_owned(),
        says: says(names.len()),
        names,
        ..Item::default()
    })
}

impl Item {
    fn then(mut self, more: impl Into<String>) -> Self {
        self.then.push(more.into());
        self
    }

    fn open(self) -> Self {
        Self {
            is_open: true,
            ..self
        }
    }

    fn mark(self, mark: Mark) -> Self {
        Self {
            mark: Some(mark),
            ..self
        }
    }
}

/// How somebody who comes gets in for the first time. None for whoever does so already.
fn first_day(person: &PersonComes, around: &Around) -> Option<FirstDay> {
    let is_new = matches!(person.here, HereAlready::No | HereAlready::Waits);
    is_new.then(|| person.comes_in.first_day(&around.rules, around.sends_mail))
}

pub(super) fn read(list: &MoveList, around: &Around) -> Read {
    let (come, stay) = (list.people.len(), list.stay.len());
    let there = people(come + stay);
    let are = if come + stay == 1 { "is" } else { "are" };
    let adds_up = if stay == 0 {
        format!("{there} {are} in the old login, and all of them come.")
    } else {
        let stays = if stay == 1 { "1 stays" } else { "" };
        let stays = if stays.is_empty() {
            format!("{stay} stay")
        } else {
            stays.to_owned()
        };
        let comes = if come == 1 { "comes" } else { "come" };
        format!("{there} {are} in the old login: {come} {comes}, {stays} behind.")
    };
    let owner = [
        whose_addresses(list, around),
        who_comes(list),
        who_stays(list),
        first_time(list, around),
        in_their_apps(list),
    ];
    let owner = owner.into_iter().filter(|one| !one.items.is_empty());
    let (mut first, mut owner) = (first(list, around), owner.collect::<Vec<_>>());
    let all = first
        .iter_mut()
        .chain(owner.iter_mut().flat_map(|one| &mut one.items));
    for (at, item) in all.filter(|one| one.mark.is_some()).enumerate() {
        item.anchor = Some(format!("look-{}", at + 1));
    }
    Read {
        adds_up,
        copies_passwords: list
            .people
            .values()
            .any(|one| !matches!(one.comes_in, ComesIn::Letter(_))),
        first,
        owner,
        helper: for_the_helper(list, around),
    }
}

/// Something has to be put right at the old login before anything more is copied for the app.
fn is_unsettled(why: WhyNoIds) -> bool {
    matches!(
        why,
        WhyNoIds::Fails | WhyNoIds::LoginCanChange | WhyNoIds::LoginNotTold
    )
}

/// Whether an app that is moved would know nobody, by what is known now.
fn knows_nobody(list: &MoveList, app: &AppComes) -> bool {
    match &app.ids {
        // Whoever has one from an earlier yes is among these, since nobody can hold it against one of today.
        IdsOf::Nobody(why) => is_unsettled(*why) && app.kept_otherwise.is_empty(),
        _ => app.open_there > 0 && list.who_loses(app).count() == app.open_there,
    }
}

/// The loudest: what would go wrong for many.
fn first(list: &MoveList, around: &Around) -> Vec<Item> {
    let apps = list.apps.iter().filter(|app| knows_nobody(list, app));
    let mut first: Vec<_> = apps
        .map(|app| {
            Item {
                says: format!("In {} everybody would start from nothing", app.title),
                ..Item::default()
            }
            .then("It would take each of them for somebody new. Nobody would find there what they have in it today. It must not be switched to the new login before this is put right: whoever runs the move finds below what to do.")
            .mark(Mark::BeforeSwitch)
        })
        .collect();
    let stuck = those(list, |one| {
        first_day(one, around) == Some(FirstDay::Nothing)
    });
    let stuck = item("stuck", stuck, |count| {
        format!("{} could open no app through the new login", people(count))
    });
    first.extend(stuck.map(|item| {
        let why = if around.rules.fault().is_some() {
            "The rules for signing in that are set here let nobody in."
        } else {
            "They need a code or a link by mail for their first time, and the new login cannot send mail yet."
        };
        item.then(why)
            .then("Have that put right before any app is switched. Until then the old login goes on working for them.")
            .open()
            .mark(Mark::BeforeSwitch)
    }));
    first
}

fn whose_addresses(list: &MoveList, around: &Around) -> Chapter {
    let changed = &list.changed;
    let since = changed.since.map(date);
    let lines = |all: &[hallkeep_core::ChangedOwn]| {
        let lines = all.iter().filter_map(|one| {
            Some(Line {
                at: Some(one.at),
                ..Line::of(list.people.get(&one.person)?)
            })
        });
        lines.collect::<Vec<_>>()
    };
    let signed_up = item("signed-up", lines(&changed.signed_up), |count| {
        format!(
            "{} at the old login and typed their own address",
            who(count, "signed themselves up", "signed themselves up")
        )
    });
    let before = item("before", named(list, &changed.before), |count| {
        if changed.signed_up.is_empty() {
            format!(
                "Of {} nobody can tell whether they typed their own address",
                people(count)
            )
        } else {
            format!(
                "Of {} nobody can tell whether they typed their own address too",
                many(count, "other person", "other people")
            )
        }
    });
    let (lately, longer): (Vec<_>, Vec<_>) = lines(&changed.people)
        .into_iter()
        .partition(|line| line.at.is_some_and(|at| around.now - at < LATELY));
    let is_known = since
        .as_ref()
        .map(|since| format!("The old login keeps no record of what happened before {since}."));
    let lately = item("changed", lately, |count| {
        format!(
            "{} their own details in the last 90 days",
            who(count, "changed", "changed")
        )
    });
    let longer = item("changed-before", longer, |count| {
        format!(
            "{} their own details, more than 90 days ago",
            who(count, "changed", "changed")
        )
    });
    let which = "It was their name, their address or the name that they sign in with: the old login does not say which. An admin who did it while signed in as them counts too.";
    let items = [
        signed_up.map(|item| {
            item.then("Nobody else wrote it there. If it is another person's address, an app could take them for that person.")
                .then("If you do not know somebody here, or an address is not theirs, have it put right at the old login first.")
                .mark(Mark::BeforeYes)
        }),
        before.map(|item| {
            item.then(format!(
                "They were added {}. Look through their addresses as well.",
                since.as_ref().map_or_else(
                    || "at a time that the old login has no record of".to_owned(),
                    |since| format!("before {since}, and the old login keeps no record from that time")
                )
            ))
            .mark(Mark::BeforeYes)
        }),
        lately.map(|item| item.then(which).mark(Mark::BeforeYes)),
        longer.map(|item| {
            let item = item.then(which).mark(Mark::BeforeYes);
            match is_known {
                Some(known) => item.then(known),
                None => item,
            }
        }),
    ];
    Chapter {
        title: "Are these addresses still theirs?",
        items: items.into_iter().flatten().collect(),
        ..Chapter::default()
    }
}

fn who_comes(list: &MoveList) -> Chapter {
    let is = |here| those(list, |one| one.here == here);
    let new = is(HereAlready::No);
    let is_all = new.len() == list.people.len();
    let new = item("people", new, |count| {
        if is_all && count > 1 {
            format!("All {}", people(count))
        } else {
            if is_all {
                people(count)
            } else {
                format!("{} for the first time", people(count))
            }
        }
    });
    let members = item("members", is(HereAlready::Member), |count| {
        format!("{} the new login already", who(count, "uses", "use"))
    });
    let waits = item("waits", is(HereAlready::Waits), |count| {
        format!(
            "{} copied before and {} not signed in yet",
            who(count, "was", "were"),
            if count == 1 { "has" } else { "have" }
        )
    });
    let came = item("came", is(HereAlready::Came), |count| {
        format!(
            "{} copied before and {} the new login already",
            who(count, "was", "were"),
            if count == 1 { "uses" } else { "use" }
        )
    });
    // The list has the address from there beside the one here, where they are not the same.
    let addresses = |item: Item, here| {
        let is_other = |one: &PersonComes| one.here == here && one.address_here.is_some();
        if list.people.values().any(is_other) {
            item.then("Where the old login has another address by now, the one here stays. If the new one is right, change it here in the console, on the person's page.")
        } else {
            item
        }
    };
    let items = [
        new.map(Item::open),
        members.map(|item| {
            item.then("They keep all that they have here, and sign in as they do now.")
                .open()
        }),
        waits.map(|item| {
            addresses(
                item.then("The password that they have at the old login now takes the place of the one that was copied before."),
                HereAlready::Waits,
            )
        }),
        came.map(|item| {
            addresses(
                item.then("They keep what they have here. Nothing of theirs is copied again."),
                HereAlready::Came,
            )
        }),
    ];
    Chapter {
        title: "Who comes",
        says: vec!["With the address beside their name they will sign in at the new login. Your yes says that it is theirs. No app is told this address before the person has shown here that it is theirs.".to_owned()],
        items: items.into_iter().flatten().collect(),
        ..Chapter::default()
    }
}

/// Why somebody does not come, for whoever knows the person and not the server.
fn why_stays(why: WhyStays) -> (&'static str, &'static str, &'static str) {
    match why {
        WhyStays::WritesAddress => (
            "is allowed to change their own address there",
            "are allowed to change their own address there",
            "The old login takes whatever address they type, also another person's. So the one that it has does not show who they are.",
        ),
        WhyStays::Locked => (
            "is locked out",
            "are locked out",
            "The old login has locked their password, as it does after many wrong ones.",
        ),
        WhyStays::Disabled => (
            "is switched off",
            "are switched off",
            "They cannot sign in at the old login. If they have left, that is right.",
        ),
        WhyStays::NoAddress => (
            "has no address",
            "have no address",
            "The old login has none for them, or one that cannot be used.",
        ),
        WhyStays::UnseenLetters => (
            "has a hidden letter in the name that they sign in with",
            "have a hidden letter in the name that they sign in with",
            "Nobody could see on a page who they are.",
        ),
        WhyStays::SameLogin => (
            "signs in with a name that reads like another's",
            "sign in with a name that reads like another's",
            "An app could take one of them for the other. They need another name there, also if the other one has left here: the name stays taken.",
        ),
        WhyStays::AddressNotSaid => (
            "has not confirmed their address here",
            "have not confirmed their address here",
            "Somebody with this address uses the new login already, and it was never shown here that the address is theirs. That can be you. They sign in here and confirm it by a letter. If they typed it here themselves, whoever runs the move can vouch for it too. After that a new page has them come.",
        ),
        WhyStays::LeftHere => (
            "has the address of somebody who left",
            "have the address of somebody who left",
            "Somebody with this address was here before and has left. If they are back, or if somebody else has the address now, invite them here. An app may take them for somebody new, and one that knows people by their address for whoever had it before.",
        ),
        WhyStays::CameAndLeft => (
            "was copied before and has left here since",
            "were copied before and have left here since",
            "They are not copied again. If one of them is back, invite them here. An app may take them for somebody new.",
        ),
        WhyStays::CameAsAnother => (
            "has an address that was copied for somebody else",
            "have an address that was copied for somebody else",
            "The old login may have the same person twice.",
        ),
    }
}

fn who_stays(list: &MoveList) -> Chapter {
    let mut by_why = BTreeMap::new();
    for one in &list.stay {
        let address = one.address.clone().unwrap_or_default();
        let more = signs_in_as(&one.login, &address).filter(|_| one.login != one.name);
        by_why.entry(one.why).or_insert_with(Vec::new).push(Line {
            name: one.name.clone(),
            address,
            more: more.into_iter().collect(),
            at: None,
        });
    }
    let is_mended_there = by_why.keys().any(|why| why.is_mended_there());
    let items = by_why.into_iter().enumerate().map(|(at, (why, names))| {
        let (does, they_do, means) = why_stays(why);
        Item {
            key: format!("stays-{at}"),
            says: who(names.len(), does, they_do),
            then: vec![means.to_owned()],
            names,
            is_open: true,
            // Whoever is switched off is mostly gone, and a person here is asked, not mended.
            mark: (why.is_mended_there() && why != WhyStays::Disabled)
                .then_some(Mark::BeforeSwitch),
            ..Item::default()
        }
    });
    let warns = "If somebody else of these should come, have it put right at the old login and have the list read again. Do not invite them here by hand in place of that: their apps would take them for somebody new, and they would start from nothing.";
    Chapter {
        title: "Who stays behind",
        says: vec!["They go on at the old login as now, until it is switched off. Do they still work with you?".to_owned()],
        items: items.collect(),
        after: is_mended_there
            .then(|| warns.to_owned())
            .into_iter()
            .collect(),
    }
}

/// Why no password comes for somebody.
fn why_letter(why: Option<WhyLetter>) -> &'static str {
    match why {
        None => {
            "The rules for signing in that are set here do not take the password that they have."
        }
        Some(WhyLetter::DatabaseNotRead) => {
            "The passwords of the old login were not read, so none is copied."
        }
        Some(WhyLetter::NoPassword) => "They have no password at the old login.",
        Some(WhyLetter::HashNotKnown) => {
            "Their password is kept at the old login in a way that cannot be copied."
        }
        Some(WhyLetter::Beside) => {
            "At the old login they show something beside the password that cannot be copied, such as a passkey."
        }
        Some(WhyLetter::DigitsDiffer) => {
            "The app on their phone shows digits of a kind that does not work here."
        }
        Some(WhyLetter::SeveralDigits) => {
            "They have more than one app that shows digits, and only one can be copied."
        }
        Some(WhyLetter::Changed) => {
            "They changed something while the list was read. If it is read again, their password can come."
        }
    }
}

/// Everybody who comes is in one of these.
fn first_time(list: &MoveList, around: &Around) -> Chapter {
    let is = |day| move |one: &PersonComes| first_day(one, around) == Some(day);
    let has_digits = |one: &PersonComes| matches!(one.comes_in, ComesIn::PasswordAndDigits { .. });
    let opens = is(FirstDay::Opens);
    let password = item(
        "password",
        those(list, |one| opens(one) && !has_digits(one)),
        |count| {
            format!(
                "{} with the password that they have now",
                who(count, "signs in", "sign in")
            )
        },
    );
    let digits = item(
        "digits",
        those(list, |one| opens(one) && has_digits(one)),
        |count| {
            format!(
                "{} with the password and the app on their phone that they have now",
                who(count, "signs in", "sign in")
            )
        },
    );
    let sets_up = |key, day, what: &str| {
        item(key, those(list, is(day)), |count| {
            format!(
                "{} in with the password that they have now, and then {} up {what}",
                who(count, "signs", "sign"),
                if count == 1 { "sets" } else { "set" }
            )
        })
    };
    let step = sets_up(
        "step",
        FirstDay::SetsUpStep,
        "a second step, such as an app on their phone",
    );
    let another = sets_up("another", FirstDay::SetsUpAnother, "another way to sign in");
    let by_code = item("code", those(list, is(FirstDay::ByCode)), |count| {
        format!(
            "{} with a code that is sent to their address",
            who(count, "signs in", "sign in")
        )
    });
    let outside = item(
        "outside",
        those(list, is(FirstDay::OutsideLogin)),
        |count| {
            format!(
                "{} through the other login that your rules name",
                who(count, "signs in", "sign in")
            )
        },
    );
    let needs = list.people.values().filter(|one| is(FirstDay::Letter)(one));
    let needs = needs.map(|person| {
        let why = match person.comes_in {
            ComesIn::Letter(why) => Some(why),
            _ => None,
        };
        (why_letter(why), person)
    });
    let needs: Vec<_> = needs.collect();
    // Said once when it is the same for all of them.
    let first = needs.first().map(|(why, _)| *why);
    let one_why = first.filter(|first| needs.iter().all(|(why, _)| why == first));
    let needs = needs.into_iter().map(|(why, person)| match one_why {
        Some(_) => Line::of(person),
        None => Line::of(person).and(why),
    });
    let letter = item("letter", sorted(needs.collect()), |count| {
        format!("{} a link by mail first", who(count, "needs", "need"))
    });
    let letter = letter.map(|item| {
        let item = match one_why {
            Some(why) => item.then(why),
            None => item,
        };
        item.then("With the link they choose how they sign in. An admin has it sent from the person's page here, once they are copied.")
    });
    let as_now = those(list, |one| first_day(one, around).is_none());
    let as_now = item("as-now", as_now, |count| {
        format!(
            "{} the new login already, and {} on signing in to it as now",
            who(count, "uses", "use"),
            if count == 1 { "goes" } else { "go" }
        )
    });
    let stuck = those(list, is(FirstDay::Nothing));
    let stuck = item("stuck-too", stuck, |count| {
        format!(
            "{} open nothing yet, for the reason at the top",
            who(count, "can", "can")
        )
    });
    let takes_minutes = "Your rules ask for more than a password. They show a code that is sent to their address and then follow the page: it takes some minutes, once. Tell them before their first app is switched.";
    let items = [
        password,
        digits.map(|item| item.then("In that app it is the same entry as for the old login. Recovery codes from the old login do not work here.")),
        step.map(|item| item.then(takes_minutes)),
        another.map(|item| item.then(takes_minutes)),
        by_code.map(|item| item.then("Your rules take no password.")),
        outside,
    ];
    let has_password = items
        .iter()
        .flatten()
        .any(|item| ["password", "digits", "step", "another"].contains(&item.key.as_str()));
    let mut after = Vec::new();
    if has_password {
        after.push(format!(
            "Whoever has not signed in here within {} cannot use the copied password any more. An admin can then send them a link by mail.",
            many(list.unused_days.into(), "day", "days")
        ));
        after.push("From the day on which they are copied there are two passwords. Whoever changes theirs at the old login still has the old one here, and so has anybody else who knows it. So have the list read and the people copied again shortly before the first app is switched. Whoever has signed in here by then changes it here.".to_owned());
    }
    let owners = item(
        "owners",
        list.owners_wait.iter().map(Line::of_owner).collect(),
        |count| {
            format!(
                "{} copied before and {} not signed in here yet",
                many(count, "owner was", "owners were"),
                if count == 1 { "has" } else { "have" }
            )
        },
    );
    let owners = owners.map(|item| {
        item.then("An owner can change everything here. A copied password that nobody uses stops working after a time. Theirs does not, because without it there might be no owner left who can get in. So ask them or another owner to sign in here and to confirm their address, or have their role as owner taken away.")
            .open()
    });
    let items = items.into_iter().chain([letter]).flatten();
    Chapter {
        title: "How they get in the first time",
        says: vec!["Nobody has to do anything before their first app is switched.".to_owned()],
        items: items.chain(as_now).chain(stuck).chain(owners).collect(),
        after,
    }
}

fn who_may(count: usize) -> String {
    who(count, "may have", "may have")
}

fn why_no_id(why: WhyNoId) -> &'static str {
    match why {
        WhyNoId::Alike => {
            "it knows somebody else by the same name or number, or by nearly the same"
        }
        WhyNoId::Invalid => "what it knows them by has a letter that it cannot be told",
        WhyNoId::Written => {
            "what it knows them by is something that they wrote themselves, or can write"
        }
        WhyNoId::CameWithAnotherLogin => {
            "it is told what they sign in as, and they were copied before with another sign-in name, which stays"
        }
        WhyNoId::KeptForAnother => {
            "what it knows them by was copied for somebody else, before it was theirs"
        }
    }
}

fn in_their_apps(list: &MoveList) -> Chapter {
    let come = list.people.len();
    let mut good = Vec::new();
    let mut not_in_it = Vec::new();
    let mut items = Vec::new();
    // By the same people, so that they are named once for all apps that are told the same.
    let mut logins: BTreeMap<Vec<&str>, Vec<&str>> = BTreeMap::new();
    // Nothing is settled for these yet, but what somebody signs in as is copied with them all the same.
    let mut can_be_told: Vec<&str> = Vec::new();
    for app in &list.apps {
        let title = &app.title;
        let ids = list.ids_of(app);
        if !ids.is_empty() && app.tells_login {
            let who = ids.keys().copied().collect();
            logins.entry(who).or_default().push(title);
        }
        if matches!(
            app.ids,
            IdsOf::Nobody(WhyNoIds::LoginCanChange | WhyNoIds::LoginNotTold)
        ) {
            can_be_told.push(title);
        }
        // Where code makes the ids, only those are kept that it made, and it was asked for whoever can open it.
        let is_opened_by_none = match &app.ids {
            IdsOf::Nobody(why) => *why == WhyNoIds::NobodyOpensIt,
            _ => {
                ids.is_empty()
                    && list.who_loses(app).next().is_none()
                    && list.knows_by_the_one_here(app).next().is_none()
                    && (app.open_here == 0 || !list.is_told_another_login(app))
            }
        };
        items.extend(
            app.perhaps_another
                .as_ref()
                .map(|one| perhaps_another(app, one)),
        );
        let called_here = app.called_here.as_ref().map(called_here);
        let left_out = if is_opened_by_none {
            Some("nobody who comes can open it today")
        } else if app.ids == IdsOf::Nobody(WhyNoIds::NotConnected) {
            Some("it is only a link, or signs people in by a way that does not work here")
        } else {
            None
        };
        if let Some(why) = left_out {
            not_in_it.push(Line {
                name: title.clone(),
                more: [why.to_owned()].into_iter().chain(called_here).collect(),
                ..Line::default()
            });
            continue;
        }
        let closed_to: Vec<_> = named(list, &app.closed_to)
            .into_iter()
            .map(|line| line.name)
            .collect();
        let closed_to: Vec<_> = closed_to.iter().map(String::as_str).collect();
        let opens = match (come - app.open_here.min(come), &closed_to[..]) {
            (0, _) => "everybody who comes can open it".to_owned(),
            (_, []) => format!("{} of the {come} who come can open it", app.open_here),
            (_, but) => format!(
                "{} of the {come} who come can open it, all but {}",
                app.open_here,
                titles(but)
            ),
        };
        let loses_nobody = !list.is_told_another_login(app)
            && list.who_loses(app).next().is_none()
            && list.knows_by_the_one_here(app).next().is_none()
            && app.no_ids_until.is_none()
            && !app.open_to_others
            && app.perhaps_another.is_none();
        // Of one that nobody can open yet it would sound as if they could.
        if !ids.is_empty() && loses_nobody && !is_in_doubt(list, app) && app.open_here > 0 {
            good.push(Line {
                name: title.clone(),
                more: [opens.clone()].into_iter().chain(called_here).collect(),
                ..Line::default()
            });
        } else if let Some(called) = called_here {
            items.push(Item {
                says: format!("{title} {called}"),
                ..Item::default()
            });
        }
        items.extend(
            app.no_ids_until
                .map(|until| no_ids_before(app, ids.len(), until)),
        );
        items.extend(
            app.open_to_others
                .then(|| no_ids_while_open(app, ids.len())),
        );
        items.extend(no_more_ids(app));
        items.extend(kept_otherwise(app));
        items.extend(without(list, app));
        items.extend(nobody_knows(list, app));
        if matches!(app.ids, IdsOf::Nobody(WhyNoIds::Proxy | WhyNoIds::Saml)) {
            items.push(
                Item {
                    says: format!("It is not settled whether {title} knows people again"),
                    ..Item::default()
                }
                .then("It is connected by hand, and whoever runs the move has to see then by what it knows each person. Until that is done, it must not be switched: people could start from nothing in it."),
            );
        }
        items.extend(cannot_open(list, app));
        if !app.shut.is_empty() {
            continue;
        }
        let past = list.let_past.iter().filter(|one| one.apps.contains(title));
        let past: Vec<_> = past.map(|one| one.called.as_str()).collect();
        if !past.is_empty() {
            items.push(
                Item {
                    says: format!("More people than today may be able to open {title}"),
                    ..Item::default()
                }
                .then(format!(
                    "Before somebody gets to {title}, the old login makes a check of its own ({}), and it can turn them away. The new login has no such check: {opens}.",
                    titles(&past)
                ))
                .then("If that is too many, have whoever runs the move close it to the others before it is switched.")
                .mark(Mark::BeforeSwitch),
            );
        }
    }
    let good = item("apps", good, |count| {
        format!(
            "In {} everybody will find their own things again",
            many(count, "app", "apps")
        )
    });
    let logins = logins.into_iter().enumerate().filter_map(|(at, (who, apps))| {
        let lines = who.iter().filter_map(|id| {
            let one = list.people.get(*id)?;
            let line = Line {
                name: one.name.clone(),
                more: vec![format!("is still called {} in {}", one.login, titles(&apps))],
                ..Line::default()
            };
            Some((*id, line))
        });
        let (lines, wrote) = by_who_wrote(list, lines.collect());
        let is = if apps.len() == 1 { "is" } else { "are" };
        let item = item(&format!("logins-{at}"), lines, |_| {
            format!("{} {is} also told a sign-in name", titles(&apps))
        })?;
        let item = item.then("For each person it stays the one from the old login, and never changes again once the app was told it. An app can know people by it, so it has to be their own.");
        Some(match wrote {
            None => item,
            Some(wrote) => item
                .then(format!(
                    "{wrote} Look whether it is another person's: with that they could find that person's things."
                ))
                .mark(Mark::BeforeYes),
        })
    });
    let wrote = list.changed.logins.iter().filter_map(|id| {
        // Of whoever keeps another one here it is said what stays.
        let keeps = |one: &&PersonComes| {
            one.login_here
                .as_ref()
                .is_some_and(|here| here.stays.is_some())
        };
        let one = list.people.get(id).filter(|one| !keeps(one))?;
        let line = Line::of(one).and(&format!("is {} at the old login", one.login));
        Some((id.as_str(), line))
    });
    let wrote = (!can_be_told.is_empty()).then(|| wrote.collect());
    let (wrote, who_wrote) = by_who_wrote(list, wrote.unwrap_or_default());
    let wrote = item("logins-unsettled", wrote, |count| {
        format!(
            "The sign-in name of {} may be one that they wrote themselves",
            people(count)
        )
    });
    let wrote = wrote.map(|item| {
        item.then(format!(
            "An app can know people by it, and so may {}. It is copied with this yes, and never changes again once an app was told it.",
            titles(&can_be_told)
        ))
        .then(format!(
            "{} Look whether it is another person's: with that they could find that person's things. If it is, do not say yes, and tell whoever runs the move.",
            who_wrote.unwrap_or_default()
        ))
        .mark(Mark::BeforeYes)
    });
    let others = logins_put_right(list).into_iter();
    let others = others.chain(logins_that_stay(list));
    let not_in_it = item("not-in-it", not_in_it, |count| {
        format!(
            "For {} nothing is copied",
            many(count, "other app", "other apps")
        )
    });
    let all = good.into_iter().map(Item::open);
    Chapter {
        title: "What they find in their apps",
        says: vec!["This yes switches no app and lets nobody into one. It settles which person's things each of them finds in an app, from the day on which that app is switched.".to_owned()],
        items: all
            .chain(items)
            .chain(others)
            .chain(logins_of_the_gone(list))
            .chain(logins)
            .chain(wrote)
            .chain(not_in_it)
            .collect(),
        ..Chapter::default()
    }
}

/// First whoever wrote what they sign in as there themselves, then those of whom nobody can say, then all others. The
/// text says it of the first by name, since that is known.
fn by_who_wrote(list: &MoveList, lines: Vec<(&str, Line)>) -> (Vec<Line>, Option<String>) {
    let (mut wrote, mut may, mut others) = (Vec::new(), Vec::new(), Vec::new());
    for (id, mut line) in lines {
        let (more, all) = if list.changed.wrote_logins.contains(id) {
            (Some("wrote this sign-in name themselves"), &mut wrote)
        } else if list.changed.logins.contains(id) {
            (Some("may have written that themselves"), &mut may)
        } else {
            (None, &mut others)
        };
        line.more.extend(more.map(ToOwned::to_owned));
        all.push(line);
    }
    let (wrote, may) = (sorted(wrote), sorted(may));
    let names: Vec<_> = wrote.iter().map(|line| line.name.as_str()).collect();
    let known = match &names[..] {
        [] => None,
        [one] => Some(format!("{one} wrote this sign-in name themselves.")),
        [_, _] | [_, _, _] => Some(format!("{} wrote theirs themselves.", titles(&names))),
        all => Some(format!("{} people wrote theirs themselves.", all.len())),
    };
    let unknown = (!may.is_empty()).then(|| {
        let who = who_may(may.len());
        format!("{who} written it themselves, and nobody can say whether they did.")
    });
    let says: Vec<_> = known.into_iter().chain(unknown).collect();
    let says = (!says.is_empty()).then(|| says.join(" "));
    let lines = wrote.into_iter().chain(may).chain(sorted(others));
    (lines.collect(), says)
}

fn both_logins(here: &str, there: &str) -> String {
    format!("is {here} here, and {there} at the old login by now")
}

/// Those who came before with another sign-in name than they have there by now, and get that one by this yes.
fn logins_put_right(list: &MoveList) -> Option<Item> {
    let names = list.people.iter().filter_map(|(id, one)| {
        let here = one
            .login_here
            .as_ref()
            .filter(|here| here.stays.is_none())?;
        let line = Line {
            more: vec![both_logins(&here.login, &one.login)],
            ..Line::of(one)
        };
        Some((id.as_str(), line))
    });
    let (names, wrote) = by_who_wrote(list, names.collect());
    let item = item("logins-right", names, |count| {
        format!("{} another sign-in name here", who(count, "gets", "get"))
    })?;
    let item = item
        .then("They were copied before with another one. With your yes the one from the old login takes its place here. No app was told the one here yet.")
        .then("If the one here is the right one, do not say yes. Have it given back to them at the old login, and the list read again.");
    let told: Vec<_> = list.told_logins().map(|app| app.title.as_str()).collect();
    if told.is_empty() {
        return Some(item);
    }
    let look = format!(
        "{} can know people by it: with another person's sign-in name they could find that person's things.",
        titles(&told)
    );
    let look = wrote.into_iter().chain([look]).collect::<Vec<_>>();
    Some(item.then(look.join(" ")).mark(Mark::BeforeYes))
}

/// Those who came before with another sign-in name than they have there by now, and keep it, when some app is told
/// one, or can be. What stands here is what such an app would be told, whatever the list says of today.
fn logins_that_stay(list: &MoveList) -> Option<Item> {
    let told: Vec<_> = list.told_logins().map(|app| app.title.as_str()).collect();
    if told.is_empty() {
        return None;
    }
    let names = list.people.values().filter_map(|one| {
        let here = one.login_here.as_ref()?;
        let why = match here.stays.as_ref()? {
            WhyLoginStays::Told(apps) => {
                let apps: Vec<_> = apps.iter().map(|app| app.title.as_str()).collect();
                let was = if apps.len() == 1 { "was" } else { "were" };
                format!(
                    "{} {was} told the one here already, or can have been",
                    titles(&apps)
                )
            }
            WhyLoginStays::Taken => {
                "somebody else has the one from the old login, or nearly the same, or had it here and left: then only another name at the old login helps".to_owned()
            }
            WhyLoginStays::TheyWriteIt => {
                "can change the one at the old login themselves".to_owned()
            }
        };
        Some(Line {
            more: vec![both_logins(&here.login, &one.login), why],
            ..Line::of(one)
        })
    });
    let behind = list.came_before.iter().filter_map(|one| {
        let both = both_logins(&one.login_here, one.login.as_ref()?);
        Some(Line::of_before(
            one,
            vec![both, "stays behind this time".to_owned()],
        ))
    });
    let item = item(
        "logins-here",
        sorted(names.chain(behind).collect()),
        |count| {
            who(
                count,
                "keeps another sign-in name here",
                "keep another sign-in name here",
            )
        },
    )?;
    let apps = titles(&told);
    Some(
        item.then(format!(
            "They were copied before with it. This yes does not change it, and {apps} can know people by it."
        ))
        .then("If the one here is their own, have it given back to them at the old login, and the list read again.")
        .then(format!(
            "If the one here is not their own, do not switch {apps}: with another person's sign-in name they could find that person's things. Once what stands beside them is settled at the old login, a new list can put it right, but not where an app was told it already."
        ))
        .then("An app that is open to another organization, or ever was, can have been told it of anybody. So there it stays for everybody.")
        .mark(Mark::BeforeYes),
    )
}

/// Those who came before and are there no more, with what an app is told of them all the same.
fn logins_of_the_gone(list: &MoveList) -> Option<Item> {
    let told: Vec<_> = list.told_logins().map(|app| app.title.as_str()).collect();
    if told.is_empty() {
        return None;
    }
    let gone = list.came_before.iter().filter(|one| one.login.is_none());
    let names = gone.map(|one| Line::of_before(one, vec![format!("is {} here", one.login_here)]));
    let item = item("logins-gone", sorted(names.collect()), |count| {
        format!(
            "{} copied before, and the old login has switched them off or does not have them any more",
            who(count, "was", "were")
        )
    })?;
    let apps = titles(&told);
    Some(
        item.then("If they have left, have them removed here too, on their page.")
            .then(format!(
                "If they still work with you, look at the sign-in name beside theirs: it stays, and {apps} can know people by it. If it is another person's, do not switch {apps}: they could find that person's things."
            ))
            .mark(Mark::BeforeSwitch),
    )
}

/// Whether an app may find another person's things for somebody, by the id that it has of them or by what it is told
/// that they sign in as.
fn is_in_doubt(list: &MoveList, app: &AppComes) -> bool {
    let ids = list.ids_of(app);
    let mut wrote = list.changed.logins.iter();
    !app.nobody_knows.is_empty()
        || app.kept_otherwise.iter().any(|one| !one.put_right)
        || app.tells_login && wrote.any(|id| ids.contains_key(&**id))
}

/// Those of whom an earlier yes copied something else than the old login tells the app today. This one puts right
/// what the app was not told yet.
fn kept_otherwise(app: &AppComes) -> impl Iterator<Item = Item> {
    let title = &app.title;
    let all = app.kept_otherwise.iter();
    let (right, stay): (Vec<_>, Vec<_>) = all.partition(|one| one.put_right);
    let (wrong, open): (Vec<_>, Vec<_>) = stay.into_iter().partition(|one| one.is_wrong());
    let lines = |of: Vec<&KeptOtherwise>| {
        let lines = of.into_iter().map(|one| {
            let now = one.now_of.as_ref();
            Line {
                name: one.name.clone(),
                address: one.address.clone(),
                more: now
                    .map(|now| format!("has what is {now}'s by now"))
                    .into_iter()
                    .collect(),
                ..Line::default()
            }
        });
        sorted(lines.collect())
    };
    let wrong = item(&format!("kept-{}", app.app), lines(wrong), |count| {
        format!(
            "What was copied for {title} is not right any more for {}",
            people(count)
        )
    });
    let wrong = wrong.map(|item| {
        item.then("An earlier yes copied what the app knows them by, and it was changed at the old login since. Through the new login they could find another person's things in it, or none.")
            .then(format!("This yes does not change that. {title} must not be switched until it is put right. Tell whoever runs the move."))
    });
    let right = item(&format!("kept-right-{}", app.app), lines(right), |count| {
        format!(
            "What was copied for {title} is put right for {}",
            people(count)
        )
    });
    let right = right.map(|item| {
        item.then("An earlier yes copied what the app knows them by, and it was changed at the old login since. This yes takes the one of today. The app was told of none of them yet.")
    });
    let open = item(&format!("kept-open-{}", app.app), lines(open), |count| {
        format!(
            "Nobody can tell whether what was copied for {title} is still right for {}",
            people(count)
        )
    });
    let open = open.map(|item| {
        item.then("An earlier yes copied what the app knows them by. What the old login tells it today could not be read.")
            .then(format!("Before {title} is switched, whoever runs the move has to look in the app itself."))
    });
    let both = wrong.into_iter().chain(open);
    let both = both.map(|item| item.open().mark(Mark::BeforeSwitch));
    both.chain(right)
}

/// Both have an address in common, so nothing is asked. The title is another, and an owner can see by it that the one
/// here is not what they think.
fn called_here(one: &CalledHere) -> String {
    match &one.at {
        Some(at) => format!("is called {} here, at {at}", one.title),
        None => format!("is called {} here", one.title),
    }
}

/// An app was here before under the short name of this one, and shares no address with it.
fn perhaps_another(app: &AppComes, one: &PerhapsAnother) -> Item {
    let title = &app.title;
    let name = app.name.as_deref().unwrap_or(&app.app);
    let item = Item {
        says: format!("Is {title} at the old login the same app as {} here?", one.title),
        ..Item::default()
    }
    .then(format!(
        "Both have the short name \"{name}\", and nothing shows that they are one app. The one at the old login {}. The one here {}.",
        one.there.says(),
        one.here.says()
    ));
    if !one.is_asked() {
        return item.then("This yes copies nothing for it, so it makes nobody somebody else there. Tell whoever runs the move if these are two apps.");
    }
    let item = item.then("It is the same app if people find the same things in it at both addresses: it moved, or somebody added it here by hand for this move. Then there is nothing to do about it.");
    let harm = "could be taken for somebody else there and see that person's things, or find none of their own.";
    let item = if one.kept == 0 {
        item.then(format!(
            "If they are two apps, do not say yes. The one here would be told of up to {} by what the other app knows them by. Whoever opens it {harm} Whoever opened it from here before stays who they are.",
            people(one.get_ids)
        ))
        .then("In that case have whoever runs the move give the one here another short name, and have the list read again.")
    } else {
        let more = match one.get_ids {
            0 => String::new(),
            more => format!(
                " This yes would do the same for up to {} more.",
                many(more, "person", "people")
            ),
        };
        item.then(format!(
            "If they are two apps, do not say yes, and tell whoever runs the move at once. An earlier yes copied for the one here what the other app knows {} by. Whoever of them opens it {harm} Whoever opened it from here before that yes stays who they are.{more}",
            people(one.kept)
        ))
        .then("In that case nobody may open the one here until it was added anew under another short name. Whoever runs the move finds below how.")
    };
    item.mark(Mark::BeforeYes)
}

/// It goes by the closing alone, and says so of the app whoever came from there.
fn no_ids_before(app: &AppComes, all: usize, until: OffsetDateTime) -> Item {
    let (title, until) = (&app.title, day_and_time(until));
    Item {
        says: format!("{} is not copied before {until}", what_it_knows(app, all)),
        ..Item::default()
    }
    .then("It was open to another organization a short while ago, and who opened it from there cannot be seen here.")
    .then(format!(
        "This yes does not change that. {title} must not be switched before it is copied: people could start from nothing in it. Whoever runs the move gives the command again after that time, and needs a new yes if this one is over by then."
    ))
    .open()
    .mark(Mark::BeforeSwitch)
}

/// It is so for everybody alike, and says nothing of who came from there.
fn no_ids_while_open(app: &AppComes, all: usize) -> Item {
    let title = &app.title;
    Item {
        says: format!("{} is not copied while it is open to another organization", what_it_knows(app, all)),
        ..Item::default()
    }
    .then("Who opened it from there cannot be seen here.")
    .then(format!(
        "This yes does not change that. {title} must not be switched before it is copied: people could start from nothing in it. If the others do not need it, have whoever runs the move close it to them and give the command again a day later, but not if any of your own people can have used it from there: it knows them by another id. Otherwise leave it with the old login."
    ))
    .open()
    .mark(Mark::BeforeSwitch)
}

/// Of an app for which an earlier yes copied something, and this one nothing.
fn no_more_ids(app: &AppComes) -> Option<Item> {
    let IdsOf::Nobody(why) = &app.ids else {
        return None;
    };
    let title = &app.title;
    (is_unsettled(*why) && !app.kept_otherwise.is_empty()).then(|| {
        Item {
            says: format!("For {title} nothing more is copied than an earlier yes did"),
            ..Item::default()
        }
        .then(format!("It would take whoever came since then for somebody new. {title} must not be switched before this is put right: whoever runs the move finds below what to do."))
        .mark(Mark::BeforeSwitch)
    })
}

/// What an app knows them by, or some of them.
fn what_it_knows(app: &AppComes, all: usize) -> String {
    let who = if app.lack_ids < all {
        people(app.lack_ids)
    } else {
        "people".to_owned()
    };
    format!("What {} knows {who} by", app.title)
}

/// Those whom an app would not know again, when it knows others.
fn without(list: &MoveList, app: &AppComes) -> Option<Item> {
    if knows_nobody(list, app) {
        return None;
    }
    let names = list.who_loses(app);
    let names = names.map(|(person, why)| Line::of(person).and(why_no_id(why)));
    let item = item(
        &format!("without-{}", app.app),
        sorted(names.collect()),
        |count| {
            format!(
                "In {} {} start from nothing",
                app.title,
                who(count, "would", "would")
            )
        },
    )?;
    let item = item.then("The app would take them for somebody new, and they would not find there what they have in it today.");
    // Of whoever is named beside them nobody can say it yet.
    let is_in_doubt = is_in_doubt(list, app) || app.perhaps_another.is_some();
    let item = if is_in_doubt || app.no_ids_until.is_some() || app.open_to_others {
        item
    } else {
        item.then("Everybody else will find their own things again.")
    };
    Some(item.open().mark(Mark::BeforeSwitch))
}

/// Those whose id is kept, though it may be one that they chose. The id stands beside each, for whoever knows them.
fn nobody_knows(list: &MoveList, app: &AppComes) -> Option<Item> {
    let ids = list.ids_of(app);
    let names = app.nobody_knows.iter().filter_map(|person| {
        let id = ids.get(person.as_str())?;
        let line = Line::of(list.people.get(person)?);
        Some(line.and(&format!("is {id} in {}", app.title)))
    });
    let item = item(
        &format!("nobody-knows-{}", app.app),
        sorted(names.collect()),
        |count| {
            format!(
                "What {} knows {} by may be something that they wrote themselves",
                app.title,
                people(count)
            )
        },
    )?;
    Some(
        item.then("The old login's record says that they did, or does not say. Whoever wrote another person's there would find that person's things in this app. That can be put right only until the app was told it.")
            .then("Look whether what stands beside each name is their own. If one is not, do not say yes, and tell whoever runs the move.")
            .mark(Mark::BeforeYes),
    )
}

/// Those who open it today and could not here.
fn cannot_open(list: &MoveList, app: &AppComes) -> Option<Item> {
    let title = &app.title;
    let names = named(list, &app.only_there);
    if app.shut.is_empty() {
        let item = item(&format!("closed-{}", app.app), names, |count| {
            format!(
                "{} open {title} today and could not through the new login",
                who(count, "can", "can")
            )
        })?;
        return Some(
            item.then("Should they? Whoever runs the move can give it to them.")
                .open()
                .mark(Mark::BeforeSwitch),
        );
    }
    let is_flow = |why: &WhyShut| matches!(why, WhyShut::Flow(_));
    let why = if app.shut.iter().all(is_flow) {
        "Before somebody gets to it, the old login makes a check that the new one does not have. So it stays closed until somebody decides that this check may be left out."
    } else {
        "The old login decides by a rule that the new one does not have. So it stays closed until somebody decides who may open it."
    };
    let count = names.len();
    Some(
        Item {
            key: format!("closed-{}", app.app),
            says: format!("Nobody could open {title} through the new login yet"),
            names,
            ..Item::default()
        }
        .then(format!("{} of those who come can open it today.", count))
        .then(why)
        .mark(Mark::BeforeSwitch),
    )
}

/// What whoever runs the move has to do or to know, in the words of authentik.
fn for_the_helper(list: &MoveList, around: &Around) -> Vec<Item> {
    let mut items = Vec::new();
    let mut add = |says: String, then: Vec<String>| {
        items.push(Item {
            says,
            then,
            ..Item::default()
        });
    };
    if let Some(login) = &list.login
        && (!login.everybody_may.is_empty() || login.has_no_end)
    {
        let may = login.everybody_may.join("; ");
        let says = if may.is_empty() {
            "The login that reads authentik's database can read every password hash there"
                .to_owned()
        } else {
            format!(
                "The login that reads authentik's database can do more than read: everybody there may {may}"
            )
        };
        let ends = if login.has_no_end {
            "It does not end by itself."
        } else {
            "Until it ends, whoever has its password can do that too."
        };
        add(
            says,
            vec![format!("{ends} Remove it on the day of the move.")],
        );
    }
    let days = list.people.values();
    let is_stuck = days
        .filter_map(|one| first_day(one, around))
        .any(|day| day == FirstDay::Nothing);
    if is_stuck && around.rules.fault().is_none() {
        add(
            "Hallkeep has no mail server".to_owned(),
            vec!["Name one with HALLKEEP_MAIL_HOST and the settings beside it, and start Hallkeep again.".to_owned()],
        );
    }
    let mut stays: BTreeMap<WhyStays, usize> = BTreeMap::new();
    for one in list.stay.iter().filter(|one| one.why.is_mended_there()) {
        *stays.entry(one.why).or_default() += 1;
    }
    for (why, count) in stays {
        add(
            format!(
                "{} for this: {}",
                who(count, "stays behind", "stay behind"),
                why.says()
            ),
            vec![why.fix().to_owned()],
        );
    }
    for app in &list.apps {
        let title = &app.title;
        if let IdsOf::Nobody(why) = &app.ids
            && let Some((says, fix)) = why.says()
        {
            add(format!("{title}: {says}"), vec![fix.to_owned()]);
        }
        let has = |why| app.without.values().any(|one| *one == why);
        if has(WhyNoId::Alike) || has(WhyNoId::Invalid) {
            add(
                format!("{title}: no id is kept for some people"),
                vec!["Two people have the same id for it, or ids that differ only in capitals, or an id has a letter that no app can be told. Change that in authentik.".to_owned()],
            );
        }
        if let Some(one) = &app.perhaps_another
            && let Some(name) = &app.name
        {
            let fix = if one.kept > 0 {
                "If they are two apps, another short name is not enough: an earlier yes kept ids of the other at the one here. Let nobody open it, and do what docs/moving says under \"Two apps with one short name\" for ids that were kept already. Then have the list read again.".to_owned()
            } else {
                format!(
                    "If they are two apps, give the one here another short name with \"hallkeep app change {name} --name\" and the new one, before you apply any file: app-{name}.toml would give the one here the addresses of the other. Then have the list read again. Files that name the old one have to be changed too."
                )
            };
            add(
                format!("{title}: another app may have its short name here"),
                vec![fix],
            );
        }
        let mut lose = list.who_loses(app);
        if lose.any(|(_, why)| why == WhyNoId::CameWithAnotherLogin) {
            add(
                format!("{title}: somebody came before with another username"),
                vec!["The app is told the username, and Hallkeep goes on telling the one with which somebody came, since an app was told it already, somebody else has the new one, or they can change theirs themselves. If it is their own, give it to them again in authentik and have the list read again, or they start from nothing in it. If it is not, do not switch the app. What the page says beside their names can be settled in authentik, and the next yes puts it right, but not where an app was told it, or can have been.".to_owned()],
            );
        }
        if has(WhyNoId::Written) {
            add(
                format!("{title}: its ids are made out of something that people can write"),
                vec!["Somebody's code there makes them, or they are the username or the attribute upn. Whoever changed theirs, by authentik's log, or chose it when they signed themselves up, starts from nothing in it, and turning anything off does not change that: it could be another person's id. Whoever only could write it keeps theirs once they cannot. So turn off under System, Settings that people change their name and their username, take fields that write to attributes off the pages there, and have the list read again.".to_owned()],
            );
        }
        for why in &app.shut {
            match why {
                WhyShut::Flow(flow) => add(
                    format!("{title}: the flow {flow} can turn people away on their way to it"),
                    vec![format!(
                        "Hallkeep does not ask what that flow asks. If that is right, have the list read again with --let-past {flow}."
                    )],
                ),
                WhyShut::Other(because) => add(
                    format!("{title}: nobody can open it here, because {because}"),
                    vec![
                        "Give it to people or groups in authentik, or here once it is there."
                            .to_owned(),
                    ],
                ),
            }
        }
    }
    for one in &list.let_past {
        let mut then = one.turns_away.clone();
        let apps: Vec<_> = one.apps.iter().map(String::as_str).collect();
        then.push(format!(
            "It stands before {}. Hallkeep asks nothing in its place: whoever had the list read said so with --let-past.",
            titles(&apps)
        ));
        add(
            format!("The flow {} (\"{}\") is left out", one.flow, one.called),
            then,
        );
    }
    items
}
