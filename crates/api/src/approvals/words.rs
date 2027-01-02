//! What waits for a person's word, in sentences that someone understands who never heard of keys and
//! roles. What others wrote stands in quotes.

use std::borrow::Cow;
use std::collections::BTreeSet;

use hallkeep_core::provisioning::{AccountShown, Part, YesTo};
use hallkeep_core::{
    Acting, Actor, Agent, AgentId, AppId, Asked, Before, Believed, BelievedCertificate, Came,
    Change, Event, ForGood, HadBy, Holder, InTry, InUse, InvitedBy, Key, Known, KnownKind,
    KnownServer, Maker, MembershipId, Mention, Named, OrganizationId, OutsideBefore, OutsideLetIn,
    OutsideLoginNoted, Permission, Put, Risk, Role, RolesToTake, SIGN_UP_OWN, SamlAccount,
    SamlAppBefore, SamlAppNow, SamlIdHolder, SamlNameHeld, SamlSetUp, by_others, day_and_time,
    host_in, saml_place,
};
use hallkeep_outside::who_joins;
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::log;
use crate::plans::words::{NAMED, called, count, first_of, listed, quoted};
use crate::saml::STAY_IN;
use crate::saml_keys::these;
use crate::settings::{self, NO_ROLE_OF_OTHERS, TAKES_THIS_ROLE};

/// Who had set the date that a change is about.
fn which_was_set(by: &Maker, named: fn(&str) -> String) -> String {
    match by {
        Maker::Person(one) => format!("which {} set", named(&one.name)),
        Maker::Agent(one) => format!("which the agent {} set", named(&one.name)),
        Maker::Operator => "which was set at the machine".to_owned(),
    }
}

/// Whoever has a role here reads people and the log, so also their own date.
fn seen_by(member: &Named<MembershipId>, roles: &BTreeSet<Role>) -> String {
    match roles
        .iter()
        .copied()
        .filter(|role| *role != Role::Member)
        .max()
    {
        Some(role) => format!(
            " {} is {} here and can see this date.",
            quoted(&member.name),
            a(role)
        ),
        None => String::new(),
    }
}

/// How much of a name stands in a title. The sentences below have all of it.
const LONGEST_IN_TITLE: usize = 40;

fn short(name: &str) -> String {
    if name.chars().count() <= LONGEST_IN_TITLE {
        return quoted(name);
    }
    let cut: String = name.chars().take(LONGEST_IN_TITLE).collect();
    quoted(&format!("{}...", cut.trim_end()))
}

/// The gravest of it in a few words, which go on after "Yes," as well, and how much more there is.
pub fn title(asked: &Asked) -> String {
    let Some(gravest) = asked.risks.first() else {
        return "Do something that this version of Hallkeep cannot show".to_owned();
    };
    let (Some(event), more) = asked.gravest() else {
        // No part of it by itself, but all together.
        let title = match gravest {
            Risk::TakesFromMany => {
                let who = count(asked.lose, "person", "people");
                format!("Take access from {who}")
            }
            Risk::LetsInStranger => "Let somebody in who came by themselves".to_owned(),
            _ if asked.events.iter().any(opens) => "Open an app to another organization".to_owned(),
            _ => "Take access from another organization".to_owned(),
        };
        let more = asked.risks.len() > 1 || (asked.plan.is_some() && asked.all > 1);
        return title + if more { ", and more" } else { "" };
    };
    match more {
        0 => in_short(event, *gravest, &asked.known),
        more => {
            let more = count(more, "more thing", "more things");
            format!("{}, and {more}", in_short(event, *gravest, &asked.known))
        }
    }
}

/// Whether it turns an app on.
fn opens(event: &Event) -> bool {
    let on = |change: &Change| change.field == "enabled" && change.to == "true";
    matches!(event, Event::AppChanged { changes, .. } if changes.iter().any(on))
}

/// One risky change.
fn in_short(event: &Event, risk: Risk, known: &[Known]) -> String {
    let member = |one: &Named<MembershipId>| with_address(short(&one.name), one, known);
    match event {
        Event::RoleGiven { to, role } => format!("Make {} {}", member(to), a(*role)),
        Event::RoleTaken { from, role } => {
            format!("Make {} no longer {}", member(from), a(*role))
        }
        Event::MembershipEnded { member: one, .. } => {
            format!("End the membership of {}", member(one))
        }
        Event::LeaveDateSet {
            member: one,
            at,
            instead_of,
            ..
        } => {
            let on = day_and_time(*at);
            let instead = instead_of.as_ref().map_or_else(String::new, |was| {
                let set = which_was_set(&was.by, short);
                format!(", instead of {}, {set}", day_and_time(was.at))
            });
            format!("End the membership of {} on {on}{instead}", member(one))
        }
        Event::LeaveDateTakenBack {
            member: one,
            at,
            set_by,
            ..
        } => {
            let (on, set) = (day_and_time(*at), which_was_set(set_by, short));
            format!("Let {} stay, who was to leave on {on}, {set}", member(one))
        }
        Event::KeyMade { agent, .. } => format!("Give the agent {} a key", short(&agent.name)),
        Event::InvitationMade { address, .. } if risk == Risk::HandsLink => {
            format!("Hand the agent a link to join as {}", short(address))
        }
        Event::InvitationMade { address, role, .. } => {
            format!("Invite {} as {}", short(address), a(*role))
        }
        Event::SignInRulesChanged { .. } => "Change how everyone signs in".to_owned(),
        Event::OutsideLoginTurnedOff { login, .. } => {
            format!("Turn off the outside login {}", short(&login.name))
        }
        Event::OutsideLoginRemoved { login, .. } => {
            let for_good = if risk == Risk::LosesForGood {
                " for good"
            } else {
                ""
            };
            format!("Remove the outside login {}{for_good}", short(&login.name))
        }
        Event::OutsideAccountRemoved { member: one, login } => {
            let at = login.as_ref();
            let at = at.map_or_else(String::new, |login| format!(" at {}", short(&login.name)));
            format!("Remove an account{at} from {}", member(one))
        }
        Event::OutsideLoginTurnedOn { login, .. } => {
            format!("Let people in by the outside login {}", short(&login.name))
        }
        Event::OutsideLoginChanged { login, changes, .. } => {
            let login = short(&login.name);
            let has = |field: &str| changes.iter().any(|change| change.field == field);
            match risk {
                Risk::BelievesOthers if has("sign_in_address") => {
                    format!("Send people to another address to sign in with {login}")
                }
                Risk::BelievesOthers => {
                    format!("Let people in by another certificate of the outside login {login}")
                }
                _ if has("certificates") => {
                    format!("Take a certificate away from the outside login {login}")
                }
                _ => format!("Give the outside login {login} another secret"),
            }
        }
        Event::OutsideLoginOpened { app, .. } => {
            format!("Let customers of {} sign in elsewhere", short(&app.title))
        }
        Event::OutsideLoginClosed { app, .. } => {
            format!("Stop a way in for customers of {}", short(&app.title))
        }
        Event::AppOffered { app, .. } => {
            format!("Open {} to another organization", short(&app.title))
        }
        Event::AppOfferAnswered { app, .. } => {
            format!("Take in {} from another organization", short(&app.title))
        }
        Event::SignUpTurnedOn { app, domains, .. } if !domains.is_empty() => {
            format!(
                "Let people of some domains sign up to {}",
                short(&app.title)
            )
        }
        Event::SignUpTurnedOn { app, .. } => {
            format!("Let anybody sign up to {}", short(&app.title))
        }
        Event::CustomerMakingTurnedOn { app } => {
            format!("Let {} make its own customers", short(&app.title))
        }
        Event::DomainJoinsChanged { domain, .. } => {
            format!("Let people with an address at {} join", short(domain))
        }
        Event::OrganizationMade {
            organization,
            for_app: Some(app),
            their_id,
            had_by,
            had_app: _,
        } => {
            // By it the app finds its customer, so the list of what waits says it as well.
            let theirs = their_id.as_ref();
            let theirs = theirs.map_or_else(String::new, |id| match had_by {
                Some(had) => format!(", by the id {} that {} had", short(id), whose(had, short)),
                None => format!(", which it calls {}", short(id)),
            });
            format!(
                "Open {} to a new customer, {}{theirs}",
                short(&app.title),
                short(&organization.title)
            )
        }
        Event::AppChanged { app, .. }
        | Event::FrontCheckAdded { app, .. }
        | Event::FrontCheckChanged { app, .. }
            if risk == Risk::SendsElsewhere =>
        {
            format!("Send people who open {} elsewhere", short(&app.title))
        }
        Event::AppSecretMade { app, .. } => format!("Give {} another secret", short(&app.title)),
        Event::AppRemoved { app, .. } => format!("Remove {} for good", short(&app.title)),
        Event::ProxyKeyMade { app } => {
            format!("Give the proxy of {} another key", short(&app.title))
        }
        Event::FrontCheckEnded { app, .. } => {
            format!("End the front check of {}", short(&app.title))
        }
        // By these the app finds its customer, so the list of what waits says them.
        Event::CustomerChanged {
            app,
            customer,
            their_id,
            was,
            had_by,
        } => {
            let (app, customer) = (short(&app.title), short(&customer.title));
            let what = match (was, their_id) {
                (Some(was), Some(to)) => format!(
                    "Change what {app} calls the customer {customer} from {} to {}",
                    short(was),
                    short(to)
                ),
                (Some(was), None) => format!(
                    "Take off the id {}, by which {app} finds the customer {customer}",
                    short(was)
                ),
                (None, to) => format!(
                    "Write down that {app} calls the customer {customer} {}",
                    short(to.as_deref().unwrap_or_default())
                ),
            };
            match had_by {
                Some(had) => format!("{what}, as it called {} before", whose(had, short)),
                None => what,
            }
        }
        Event::AppChanged { app, .. } if risk == Risk::ChangesWhoIsWho => {
            format!("Change who people are in {}", short(&app.title))
        }
        Event::AppChanged { app, .. } if risk == Risk::ChangesAppAccounts => {
            format!("Change what becomes of accounts in {}", short(&app.title))
        }
        Event::AppChanged { app, .. } if event.replaces_every_address() => {
            format!("Replace every address of {}", short(&app.title))
        }
        Event::AppChanged { app, .. } | Event::FrontCheckChanged { app, .. } => {
            format!("Change how people sign in to {}", short(&app.title))
        }
        Event::AccountsAgreed { app, part, .. } => match part {
            Part::Usual => format!("Look after the accounts in {}", short(&app.title)),
            Part::Deletions => format!("Delete accounts in {}", short(&app.title)),
        },
        Event::AccountAnswered {
            app,
            member: one,
            answer,
            ..
        } => {
            let (app, whose) = (short(&app.title), member(one));
            match answer {
                YesTo::Theirs => format!("Say which account is that of {whose} in {app}"),
                YesTo::TakeOver => format!("Give {whose} an account in {app} that is there"),
                YesTo::HandOver => format!("Give {whose} the account of somebody else in {app}"),
                YesTo::TurnOff => format!("Close the account of {whose} in {app}"),
                YesTo::Delete => format!("Delete the account of {whose} in {app}"),
                YesTo::NotTheirs => format!("Say which account is not that of {whose} in {app}"),
            }
        }
        Event::SamlPersonIdChanged {
            app, member: one, ..
        } => format!("Change who {} is in {}", member(one), short(&app.title)),
        Event::SamlIdShared { app, others, .. } => {
            let app = short(&app.title);
            let is = |account| others.iter().any(|one| one.account == account);
            if is(SamlAccount::Same) || is(SamlAccount::SameAgain) {
                format!("Let {app} be the same as an app before it")
            } else if is(SamlAccount::Another) {
                format!("Let {app} have the id of an app before it, as another account")
            } else {
                format!("Let {app} get its answers at the server of another app")
            }
        }
        Event::MemberChanged { member: one, .. } => {
            format!("Change the address of {}", member(one))
        }
        Event::RecoveryStarted { member: one } => {
            format!("Start a recovery for {}", member(one))
        }
        Event::MailSettingsChanged { .. } | Event::MailSettingsRemoved => {
            "Change how letters are sent".to_owned()
        }
        Event::LookChanged { app, changes } => {
            let shows = changes
                .iter()
                .any(|one| one.field == "line" || one.field.starts_with("picture"));
            match (app, shows) {
                (Some(app), false) => {
                    format!(
                        "Change where {} links to when signing in",
                        short(&app.title)
                    )
                }
                (Some(app), true) => {
                    format!("Change what {} shows when signing in", short(&app.title))
                }
                (None, false) => "Change where the sign-in page links to".to_owned(),
                (None, true) => "Change what the sign-in page shows".to_owned(),
            }
        }
        Event::OrganizationChanged { .. } if risk == Risk::ShortensLog => {
            "Remove old entries of the audit log".to_owned()
        }
        Event::OrganizationChanged { .. } => "Change what agents may do alone".to_owned(),
        Event::SamlKeyActivated { back: true, .. } => {
            "Go back to the certificate for SAML from before".to_owned()
        }
        Event::SamlKeyActivated { .. } => "Change the certificate for SAML".to_owned(),
        Event::SignUpChanged { app, .. } => {
            format!("Let more people sign up to {}", short(&app.title))
        }
        Event::AccessGiven {
            app,
            to: Holder::Person(one),
            ..
        } => format!(
            "Let {} into {}, who came by themselves",
            member(one),
            short(&app.title)
        ),
        Event::GroupMemberAdded { group, member: one } => format!(
            "Put {} into the group {}, who came by themselves",
            member(one),
            short(&group.title)
        ),
        Event::SamlAppKeyChanged {
            app, back: true, ..
        } => format!(
            "Go back to the certificate from before for the app {}",
            quoted(&app.title)
        ),
        Event::SamlAppKeyChanged { app, .. } => format!(
            "Change the certificate for SAML of the app {}",
            quoted(&app.title)
        ),
        // None of these is risky by itself.
        _ => "Change something".to_owned(),
    }
}

/// The apps to whose customers it is open, if there are any.
fn open_to(set_up: &OutsideLoginNoted) -> Option<String> {
    let apps = set_up.customers_of.iter().map(|title| quoted(title));
    let apps = apps.collect::<Vec<_>>().join(" and ");
    (!apps.is_empty()).then_some(apps)
}

/// What an outside login let in, for whoever turns it off. Of nobody by name (ticket 24).
fn it_let_in(let_in: &OutsideLetIn) -> Vec<String> {
    let people = |people, one: &str, many: &str| match people {
        1 => format!("1 {one}"),
        _ => format!("{people} {many}"),
    };
    if let_in.people == 0 && let_in.agents == 0 {
        return vec!["Nobody here is connected to it.".to_owned()];
    }
    let mut says = Vec::new();
    for (count, one, many) in [
        (
            let_in.people,
            "person here is connected to it.",
            "people here are connected to it.",
        ),
        (
            let_in.no_way,
            "of them has nothing else that gets them in, and needs a recovery.",
            "of them have nothing else that gets them in, and need a recovery.",
        ),
        (
            let_in.sets_up,
            "of them has to set something up first, such as a second step.",
            "of them have to set something up first, such as a second step.",
        ),
        (
            let_in.joined_lately,
            "of them joined in the last seven days, and what else they have is not told.",
            "of them joined in the last seven days, and what else they have is not told.",
        ),
        (
            let_in.address_not_said,
            "of them has not said yet that their address is theirs, and what else they have is not told.",
            "of them have not said yet that their addresses are theirs, and what else they have is not told.",
        ),
        (
            let_in.agents,
            "agent has a key that was made by somebody who had come in by it, and goes on.",
            "agents have a key that was made by somebody who had come in by it, and go on.",
        ),
    ] {
        if count > 0 {
            says.push(people(count, one, many));
        }
    }
    says
}

/// What a new app with SAML is set up as, beside what is said with its id. Each setting is named, so that
/// whoever says yes has read all that the yes makes.
fn set_up_as(set_up: &SamlSetUp) -> String {
    // Each by its name: one that is added has to be told of here.
    let SamlSetUp {
        launch_address,
        needs_full_name,
        numbers,
        certificates,
        checks_requests,
        name_format,
        name_from,
        name_within,
        name_meant_for,
        signed,
        answers_anyway,
    } = set_up;
    let opens = match launch_address {
        Some(address) => format!(
            "From the list of their apps, people open it at {}.",
            quoted(address)
        ),
        None => "It has no address that people open it at from the list of their apps.".to_owned(),
    };
    let format = match name_format.as_str() {
        "email" => "an email address",
        "persistent" => "a name that stays",
        _ => "a name of no stated kind",
    };
    let mut says = vec![
        opens,
        format!(
            "It knows people by {}, told to it as {format}.",
            settings::source(name_from)
        ),
    ];
    if let Some(within) = name_within {
        says.push(format!(
            "Such a name is one person's within {}.",
            quoted(within)
        ));
    }
    if let Some(meant_for) = name_meant_for {
        says.push(format!("The names are meant for {}.", quoted(meant_for)));
    }
    says.push(format!(
        "What it is told is signed: {}.",
        settings::signed(signed)
    ));
    says.push(settings::say(&[Change {
        field: "saml.answers_anyway".to_owned(),
        from: String::new(),
        to: answers_anyway.to_string(),
    }]));
    says.push(
        if *checks_requests {
            "A request that it did not sign is refused."
        } else {
            "A request to sign in to it does not have to be signed."
        }
        .to_owned(),
    );
    if !certificates.is_empty() {
        let each: Vec<_> = certificates.iter().map(|one| quoted(one)).collect();
        says.push(format!(
            "The certificates that it signs its requests with: {}.",
            each.join(" and ")
        ));
    }
    if numbers.iter().any(Option::is_some) {
        let each = numbers.iter();
        let each = each.map(|one| one.map_or_else(|| "none".to_owned(), |one| one.to_string()));
        says.push(format!(
            "The numbers of these addresses: {}.",
            each.collect::<Vec<_>>().join(" and ")
        ));
    }
    if *needs_full_name {
        says.push("It needs a first and a last name of each person.".to_owned());
    }
    says.join(" ")
}

/// Said of a key that is for an app which lets its own key make customers (ticket 42).
pub fn makes_unasked(app: &str) -> String {
    format!(
        "With this key, the server of {} makes new organizations and invites whoever it names as their owner, without asking anybody: that is turned on at the app.",
        quoted(app)
    )
}

/// The same for whoever reads it. How many an outside login let in, and what they have besides, is for whoever may
/// ask for it (`let-in`).
pub fn for_reader<'a>(asked: &'a Asked, by: &Acting) -> Cow<'a, Asked> {
    let is_told = by.may(Permission::ChangeOrganization);
    let is_named = |event: &Event| {
        matches!(event, Event::OutsideLoginTurnedOn { before: Some(before), .. }
            if before.believes.is_some())
    };
    if is_told && !asked.events.iter().any(is_named) {
        return Cow::Borrowed(asked);
    }
    let mut asked = asked.clone();
    for event in &mut asked.events {
        match event {
            Event::OutsideLoginTurnedOff { let_in, .. }
            | Event::OutsideLoginRemoved { let_in, .. }
                if !is_told =>
            {
                *let_in = None
            }
            Event::OutsideLoginTurnedOn {
                before: Some(before),
                ..
            } => {
                before.owners = before.owners.filter(|_| is_told);
                before.reader = match by.actor() {
                    Actor::Person(member) => Some(member),
                    _ => None,
                };
            }
            _ => {}
        }
    }
    Cow::Owned(asked)
}

/// Until somebody from outside has looked at how Hallkeep reads SAML.
pub const NOT_AUDITED: &str = "New, not audited. Reading SAML is where login servers have been broken most often. This was tried against the known attacks, and by AI agents that its makers set on breaking it. Nobody from outside has audited it yet.";

/// What a login by SAML believes and who put it there, for whoever turns it on. What the last try shows nothing of
/// comes first. `people` are those who are named in it.
pub fn who_is_believed(
    believed: &Believed,
    reader: Option<MembershipId>,
    people: &[Known],
) -> Vec<String> {
    let left = |one: &Named<MembershipId>| {
        let mut people = people.iter();
        let one = people.find(|known| known.id == one.id.as_uuid())?;
        one.left_at.map(|at| (day(at), one.at.is_empty()))
    };
    let name = |one: &Named<MembershipId>| match left(one) {
        _ if reader == Some(one.id) => "you".to_owned(),
        None => quoted(&one.name),
        Some((day, false)) => format!("{}, who left on {day}", quoted(&one.name)),
        Some((day, true)) => {
            format!("somebody who left on {day} and whose name was taken out since")
        }
    };
    let has_left = |put: &Put| {
        let by = match &put.who.by {
            Maker::Person(one) => Some(one),
            _ => put.who.on_word_of.as_ref(),
        };
        by.and_then(left).is_some()
    };
    let puts = believed.certificates.iter().map(|one| &one.put);
    let is_all_new = puts.chain([&believed.sign_in]).all(|put| put.is_new);
    let put = |put: &Put| {
        let by = match &put.who.by {
            Maker::Person(one) => name(one),
            Maker::Agent(one) => format!("the agent {}", quoted(&one.name)),
            Maker::Operator => "somebody at the machine".to_owned(),
        };
        let word = put.who.on_word_of.as_ref();
        let word = word.map_or_else(String::new, |one| format!(", on the word of {}", name(one)));
        let comma = if put.who.on_word_of.is_some() || has_left(put) {
            ","
        } else {
            ""
        };
        let new = if put.is_new && !is_all_new {
            ", after the login was last turned on"
        } else {
            ""
        };
        format!("by {by}{word}{comma} on {}{new}", day_and_time(put.at))
    };
    let mut says = Vec::new();
    let mut all: Vec<_> = believed.certificates.iter().collect();
    all.sort_by_key(|one| match one.in_try {
        InTry::Nothing => 0,
        InTry::SameKey => 1,
        InTry::Signed => 2,
    });
    for one in all {
        let tried = match one.in_try {
            InTry::Signed => "signed the last try",
            InTry::SameKey => "has the same key as the one that signed the last try",
            InTry::Nothing => {
                "did not sign the last try, so nothing shows that it is that server's, and whoever has its key can come in as anybody who is connected"
            }
        };
        says.push(format!(
            "The certificate {} {tried}. It was added {}, and ends on {}.",
            one.fingerprint,
            put(&one.put),
            day(one.ends_at)
        ));
        if has_left(&one.put) {
            // Of one that did not sign, the sentence before says what its key can do.
            says.push(match one.in_try {
                InTry::Nothing => "Whoever left may still have its key.".to_owned(),
                _ => "Whoever left may still have its key, and whoever has it can come in as anybody who is connected.".to_owned(),
            });
        }
        if one.is_authority {
            says.push("It says that it may sign other certificates. Many servers say so of their own, but if it is an authority's, whoever has the authority's key can come in too.".to_owned());
        }
    }
    says.push(format!(
        "The address where people sign in, {}, was set {}.",
        quoted(&believed.sign_in_address),
        put(&believed.sign_in)
    ));
    if has_left(&believed.sign_in) {
        says.push("Whoever left chose it, so see that it is still that server's.".to_owned());
    }
    if believed.names_are_addresses {
        says.push("That server tells people apart by their email address. When an address goes to somebody else there, they come in as the person before them.".to_owned());
    }
    if is_all_new {
        says.push("All of this was set since the login was last on, or it never was.".to_owned());
    }
    says
}

/// Who set an outside login up and tried it, and which owners it lets in at once, in counts.
fn what_was_before(before: &OutsideBefore, known: &[Known]) -> String {
    let by = |who: &Option<Maker>| match who {
        Some(Maker::Person(one)) if before.reader == Some(one.id) => "you".to_owned(),
        Some(Maker::Person(one)) => quoted(&one.name),
        Some(Maker::Agent(one)) => format!("the agent {}", quoted(&one.name)),
        Some(Maker::Operator) => "somebody at the machine".to_owned(),
        None => "somebody whom the audit log does not have any more".to_owned(),
    };
    let mut says = vec![format!(
        "It was set up as it is by {}, and tried by {} on {}.",
        by(&before.set_up_by),
        by(&before.tried_by),
        day_and_time(before.tried_at)
    )];
    if let Some(believed) = &before.believes {
        says.push(NOT_AUDITED.to_owned());
        says.extend(who_is_believed(believed, before.reader, known));
        let is_doubted = |one: &BelievedCertificate| one.in_try == InTry::Nothing;
        if believed.certificates.iter().any(is_doubted) {
            says.push("Say no if you do not know each certificate that did not sign, and have it taken out.".to_owned());
        }
    }
    let Some(owners) = before.owners else {
        says.push("How many owners come in by it is told to an admin.".to_owned());
        return says.join(" ");
    };
    let count = |count: u64, one: &str, many: &str| {
        (count > 0).then(|| match count {
            1 => format!("1 {one}"),
            _ => format!("{count} {many}"),
        })
    };
    says.extend(count(
        owners.people,
        "owner is connected to it from before, and it signs them in at once.",
        "owners are connected to it from before, and it signs them in at once.",
    ));
    says.extend(count(
        owners.no_way,
        "owner can come in only by this login.",
        "owners can come in only by this login.",
    ));
    says.extend(count(
        owners.joined_lately,
        "of them joined lately and is not counted.",
        "of them joined lately and are not counted.",
    ));
    says.extend(count(
        owners.address_not_said,
        "of them has not said yet that their address is theirs, and is not counted.",
        "of them have not said yet that their addresses are theirs, and are not counted.",
    ));
    says.join(" ")
}

/// So many that there is little to say of are told one by one, and more are put together.
const FEW: usize = 5;

/// All that it does, what matters most first. The agent is the one that asks.
pub fn says(asked: &Asked, agent: &Named<AgentId>) -> Vec<String> {
    let (mut says, folds) = parts(asked, agent);
    says.extend(folds.into_iter().map(|(title, _)| title));
    says
}

/// The same with what there is little to say of apart, under a line about all of it.
pub fn parts(asked: &Asked, agent: &Named<AgentId>) -> (Vec<String>, Vec<(String, Vec<String>)>) {
    if !asked.is_readable() {
        return (
            vec![
                "Another version of Hallkeep wrote down what it does, and this one cannot show it. So nobody can say yes to it here, only no. After a no, the agent can ask again.".to_owned(),
            ],
            Vec::new(),
        );
    }
    let (mut risky, others): (Vec<_>, Vec<_>) = asked
        .events
        .iter()
        .partition(|event| asked.risk_of(event).is_some());
    // Among those who get a role, whoever there is something to say of comes first.
    let person = |id: Uuid| {
        let mut people = asked.known.iter();
        people.find(|one| one.kind == KnownKind::Person && one.id == id)
    };
    let gets = |event: &Event| match event {
        Event::RoleGiven { to, .. } => person(to.id.as_uuid()),
        _ => None,
    };
    let order = |event: &&Event| {
        (
            asked.risk_of(event),
            !Asked::is_told_first(event),
            !gets(event).is_some_and(stands_out),
        )
    };
    risky.sort_by_key(order);
    let get_a_role = asked.get_a_role();
    let (mut told, plain): (Vec<_>, Vec<_>) = asked
        .known
        .iter()
        .partition(|one| get_a_role.contains(&one.id) || stands_out(one));
    told.sort_by_key(|one| !stands_out(one));
    let mut says: Vec<_> = to_look_at(&told).into_iter().collect();
    // Who they are stands beside what they get.
    let mut said = BTreeSet::new();
    for event in &risky {
        says.push(shall(event, asked));
        if let Event::SamlIdShared {
            set_up: Some(set_up),
            ..
        } = event
        {
            says.push(set_up_as(set_up));
        }
        if let Some(one) = gets(event).filter(|one| said.insert(one.id)) {
            says.extend(is(one));
        }
    }
    told.retain(|one| !said.contains(&one.id));
    if !asked.alone_at.is_empty() {
        let at: Vec<_> = asked.alone_at.iter().map(|at| quoted(at)).collect();
        says.push(format!(
            "Nobody else here has an address at {}.",
            first_of(&at)
        ));
    }
    if risky
        .iter()
        .any(|event| matches!(event, Event::KeyMade { .. }))
    {
        says.push(format!(
            "Whoever has the key can use it. The agent {}, which asks for it, is handed it.",
            who(agent)
        ));
    }
    for event in &risky {
        if let Event::InvitationMade {
            address,
            handed: true,
            ..
        } = event
        {
            says.push(format!(
                "The agent {} is handed the link. Whoever has it can join as {}.",
                who(agent),
                quoted(address)
            ));
        }
    }
    if asked.not_known > 0 {
        let more = count(asked.not_known, "more name", "more names");
        says.push(format!(
            "There are {more} in this that stood for something else lately, and it is not told what. Say yes only if you know all of it."
        ));
    }
    says.extend(told.into_iter().filter_map(is));
    let mut folds = Vec::new();
    for kind in [KnownKind::Person, KnownKind::App] {
        let some: Vec<_> = plain
            .iter()
            .filter(|one| one.kind == kind)
            .copied()
            .collect();
        let lines: Vec<_> = some.iter().filter_map(|one| is(one)).collect();
        if some.len() <= FEW {
            says.extend(lines);
        } else {
            folds.push((together(kind, &some), lines));
        }
    }
    if asked.unchanged > 0 {
        let more = count(asked.unchanged, "more thing is", "more things are");
        says.push(format!(
            "{more} named in this. None had another name lately."
        ));
    }
    if asked.lose > 0 {
        says.push(losers(asked));
    }
    says.extend(asked.elsewhere.iter().filter_map(elsewhere));
    // Who leaves is said by name, however many they are.
    let (leave, others): (Vec<_>, Vec<_>) = others
        .into_iter()
        .partition(|event| matches!(event, Event::MembershipEnded { .. }));
    says.extend(leave.into_iter().map(|event| shall(event, asked)));
    let others: Vec<_> = others
        .into_iter()
        .map(|event| shall(event, asked))
        .collect();
    if others.len() <= FEW {
        says.extend(others);
    } else {
        let title = format!(
            "{} more changes, none of which waits by itself.",
            others.len()
        );
        folds.push((title, others));
    }
    if let Some(file) = &asked.file {
        let all = count(asked.all, "change", "changes");
        says.push(format!(
            "It comes from the configuration file {}, with {all} in all.",
            quoted(file)
        ));
    }
    (says, folds)
}

/// Where there are many people, how many of them to look at first.
fn to_look_at(told: &[&Known]) -> Option<String> {
    let is_person = |one: &&&Known| one.kind == KnownKind::Person;
    let people = told.iter().filter(is_person).count();
    if people <= FEW {
        return None;
    }
    let came: Vec<_> = told.iter().filter_map(|one| one.came.as_ref()).collect();
    let of_agents = |came: &&&Came| came.invited.as_ref().is_some_and(|by| by.by_agent);
    let by_agent = came.iter().filter(of_agents).count();
    let not_shown = came.iter().filter(|came| !came.shown).count();
    let mut to_look_at = Vec::new();
    if by_agent > 0 {
        to_look_at.push(format!("{} invited by an agent", were(by_agent)));
    }
    let left = told.iter().filter(|one| one.left_at.is_some()).count();
    if left > 0 {
        let have = if left == 1 { "has" } else { "have" };
        to_look_at.push(format!("{left} {have} left"));
    }
    if not_shown > 0 {
        let have = if not_shown == 1 { "has" } else { "have" };
        to_look_at.push(format!(
            "{not_shown} {have} an address which nothing here shows to be theirs"
        ));
    }
    (!to_look_at.is_empty()).then(|| {
        format!(
            "Of the {people} people told of here, {}. They stand first.",
            listed(&to_look_at)
        )
    })
}

fn were(number: usize) -> String {
    if number == 1 {
        "1 was".to_owned()
    } else {
        format!("{number} were")
    }
}

/// Whether there is something to say of it that whoever answers has to have read.
fn stands_out(known: &Known) -> bool {
    let came = known.came.as_ref().is_some_and(|came| {
        let by_agent = |by: &InvitedBy| by.by_agent || by.handed;
        !came.shown
            || came.is_stranger
            || came.invited.as_ref().is_some_and(by_agent)
            || !came.like_them.is_empty()
    });
    came || known.left_at.is_some() || !known.before.is_empty() || !known.was_at.is_empty()
}

/// Many of a kind in one line, of which nothing stands out.
fn together(kind: KnownKind, some: &[&Known]) -> String {
    if kind == KnownKind::Person {
        let people = count(some.len(), "more person", "more people");
        return format!(
            "{people}, who all have shown that their address is theirs. None had another name lately."
        );
    }
    let apps = count(some.len(), "more app", "more apps");
    let most = some.iter().filter_map(|one| one.people).max();
    let open = match most.unwrap_or_default() {
        0 => "all open to nobody here yet".to_owned(),
        most => format!("open to at most {} here", count(most, "person", "people")),
    };
    format!("{apps}, none of them renamed lately, {open}.")
}

/// How somebody came to be here.
fn came(came: &Came) -> Vec<String> {
    let mut said = Vec::new();
    let since = format!("belongs here since {}", day(came.since));
    said.push(match &came.invited {
        Some(invited) => {
            let by = match &invited.by {
                Some(by) if invited.by_agent => format!("the agent {}", quoted(by)),
                Some(by) => quoted(by),
                None => "whoever runs Hallkeep".to_owned(),
            };
            let handed = if invited.handed {
                ", which was handed the link and could have joined itself"
            } else {
                ""
            };
            format!("{since}, invited by {by}{handed}")
        }
        None if came.is_stranger => match &came.by_login {
            Some(login) => format!("{since}, came by themselves, by {}", quoted(login)),
            None => format!("{since}, came by themselves"),
        },
        None => since,
    });
    if came.is_stranger {
        if came.shown {
            said.push("has shown that this address is theirs".to_owned());
        }
        said.push("is somebody new, whom nobody here has let into an app yet".to_owned());
    }
    said.extend(came.like_them.iter().map(|one| {
        let name = quoted(&one.was);
        match one.until {
            Some(until) => format!(
                "is not {name}, who had the same name or address and left on {}",
                day(until)
            ),
            None => {
                format!("is not the other {name}, who is here too with the same name or address")
            }
        }
    }));
    said
}

/// What a name stands for: what it is by what no agent changes without a person, who has it, and what
/// it was called before. This is the one place that says it, for everything that a change names.
fn is(known: &Known) -> Option<String> {
    let name = quoted(&known.name);
    let what = match known.kind {
        KnownKind::App => format!("The app {name}"),
        KnownKind::AppRole => format!("The role {name}"),
        KnownKind::Group => format!("The group {name}"),
        KnownKind::Person => name,
    };
    let at: Vec<_> = known.at.iter().map(|at| quoted(at)).collect();
    let mut said = Vec::new();
    match known.kind {
        KnownKind::App if !at.is_empty() => said.push(format!("leads to {}", listed(&at))),
        KnownKind::Person if !at.is_empty() && known.left_at.is_none() => {
            said.push(format!("has the address {}", listed(&at)));
        }
        _ => {}
    }
    if let Some(left_at) = known.left_at {
        said.push(format!("left on {}", day(left_at)));
        said.push(if at.is_empty() {
            "had their name taken out since".to_owned()
        } else {
            format!("had the address {} here", listed(&at))
        });
    }
    match known.people {
        Some(0) => said.push("is open to nobody here yet".to_owned()),
        Some(people) => said.push(format!(
            "is open to {} here",
            count(people, "person", "people")
        )),
        None => {}
    }
    let had = |verb: &str, before: &Before| {
        let was = quoted(&before.was);
        let Some(until) = before.until else {
            return format!("{verb} {was} until this very change");
        };
        let by = match &before.by {
            Some(by) if before.by_agent => format!(" (the agent {} changed that)", quoted(by)),
            Some(by) => format!(" ({} changed that)", quoted(by)),
            None => String::new(),
        };
        format!("{verb} {was} until {}{by}", day(until))
    };
    said.extend(known.before.iter().map(|one| had("was called", one)));
    said.extend(known.was_at.iter().map(|one| had("had the address", one)));
    said.extend(known.came.iter().flat_map(came));
    // A sentence of its own, after all that is said of them: it is what to stop at.
    let shown = known.came.as_ref().is_none_or(|came| came.shown);
    let doubt = if known.kind == KnownKind::Person && !at.is_empty() && !shown {
        " Nothing here shows that this address is theirs, so it does not prove who they are."
    } else {
        ""
    };
    (!said.is_empty()).then(|| format!("{what} {}.{doubt}", listed(&said)))
}

/// Of which domains an address has to be, where that is said.
fn at_one_of(domains: &[String]) -> String {
    if domains.is_empty() {
        return String::new();
    }
    let all: Vec<_> = domains.iter().map(|one| quoted(one)).collect();
    format!(" at {}", settings::either(&all))
}

fn losers(asked: &Asked) -> String {
    let names = asked.losers.iter().take(NAMED);
    let mut names: Vec<_> = names
        .map(|loser| with_address(who(loser), loser, &asked.known))
        .collect();
    let more = asked.lose.saturating_sub(names.len());
    if more > 0 {
        names.push(format!("{more} more"));
    }
    let who = count(asked.lose, "person loses", "people lose");
    let mut said = format!("{who} a way into an app, or a role: {}.", listed(&names));
    if asked.lately > 0 {
        let before = count(asked.lately, "other person", "other people");
        said.push_str(&format!(
            " Within the last day agents took something from {before} already, without asking."
        ));
    }
    said
}

/// What it does to the people of another organization. They are not counted here, because how many they
/// are is theirs to know.
fn elsewhere(event: &Event) -> Option<String> {
    let said = match event {
        // It is in the log of both, and is told once.
        Event::AppOfferAnswered { .. } => return None,
        Event::InvitationMade {
            address,
            role: Role::Owner,
            ..
        } => format!(
            "{} is invited to be the owner of the new organization. Whoever accepts that can change everything there, and nothing here.",
            quoted(address)
        ),
        Event::AppClosedTo { app, organization } => format!(
            "Everyone of the organization {} loses the app {}.",
            of(organization),
            of(app)
        ),
        Event::AppRemoved { app, .. } => format!(
            "The other organizations that use the app {} lose it too.",
            of(app)
        ),
        Event::AppRoleRemoved { app, role } => format!(
            "In other organizations, whoever has the app {} with the role {} loses that.",
            of(app),
            quoted(role)
        ),
        Event::AppChanged { app, changes } => {
            let on = changes
                .iter()
                .any(|change| change.field == "enabled" && change.to == "true");
            if on {
                format!(
                    "People of other organizations can open the app {} again.",
                    of(app)
                )
            } else {
                format!(
                    "People of other organizations cannot open the app {} any more.",
                    of(app)
                )
            }
        }
        other => format!("In another organization: {}", will(other, &[])),
    };
    Some(said)
}

fn of<I>(one: &Mention<I>) -> String {
    called(&one.title, &one.name)
}

/// Another organization. Whoever offers it something knows no more than its id.
fn is_by_id(one: &Mention<OrganizationId>) -> bool {
    one.title == one.id.to_string()
}

fn other_one(one: &Mention<OrganizationId>) -> String {
    if is_by_id(one) {
        format!("with the id {}", one.id)
    } else {
        of(one)
    }
}

fn who<I>(one: &Named<I>) -> String {
    quoted(&one.name)
}

/// A person as whoever answers has to know them: whoever joins types their own name, and can type somebody
/// else's. It is the address from before the change, whole.
fn with_address(called: String, one: &Named<MembershipId>, known: &[Known]) -> String {
    let id = one.id.as_uuid();
    let mut known = known.iter();
    let known = known.find(|known| known.kind == KnownKind::Person && known.id == id);
    match known.and_then(|known| known.at.first()) {
        Some(address) if !address.is_empty() => format!("{called} ({})", quoted(address)),
        _ => called,
    }
}

fn with(role: Option<&String>) -> String {
    role.map_or_else(String::new, |role| {
        format!(" with the role {}", quoted(role))
    })
}

/// What whoever has a role can do, for someone who does not know the words.
pub fn can(role: Role) -> &'static str {
    match role {
        Role::Owner => "change everything, also who the owners and admins are",
        Role::Admin => "change everything but who the owners are",
        Role::Helper => "see everything, and help people who cannot sign in",
        Role::Auditor => "see everything and change nothing",
        Role::Member => "open their own apps",
    }
}

/// Of an id at an app that was somebody's before. Whoever is asked reads it, and whoever gives the id by hand.
pub fn whose_it_was(
    app: &str,
    member: MembershipId,
    was: &[SamlIdHolder],
    there: &[SamlNameHeld],
    called: impl Fn(&SamlIdHolder) -> String,
) -> String {
    let has_it_there =
        |one: &SamlIdHolder| one.at.is_some() && there.iter().any(|held| held.person.id == one.id);
    let was: Vec<_> = was.iter().filter(|one| !has_it_there(one)).collect();
    if was.is_empty() {
        return String::new();
    }
    // Where all of them had it here, that is said once.
    let is_here = was.iter().all(|one| one.at.is_none());
    let at = |one: &SamlIdHolder| one.at.as_deref().map_or_else(|| app.to_owned(), quoted);
    let begins = if is_here {
        format!("At {app} this id")
    } else {
        "This id".to_owned()
    };
    let others = was.iter().filter(|was| was.id != member);
    let others: Vec<_> = others
        .map(|was| {
            let left = was
                .left_at
                .map_or_else(String::new, |at| format!(", who left on {}", day(at)));
            let at = if is_here {
                String::new()
            } else {
                format!(" at {}", at(was))
            };
            called(was) + &at + &left
        })
        .collect();
    let back = was.iter().find(|was| was.id == member);
    match (others.as_slice(), back) {
        ([], Some(back)) if !is_here => {
            format!("This id was theirs before, at {}.", at(back))
        }
        ([], _) => format!(
            "{begins} was theirs before, and is theirs again. They open what they had there."
        ),
        ([one], None) => {
            format!("{begins} belonged to {one}. Whoever has it opens what was theirs.")
        }
        (some, back) => format!(
            "{begins} belonged to {}{}. Whoever has it opens what belonged to any of them.",
            some.join(", then to "),
            if back.is_some() {
                ", and to them before"
            } else {
                ""
            }
        ),
    }
}

/// Of an id that somebody has at another account of the service too.
pub fn who_has_it_there(
    id: &str,
    there: &[SamlNameHeld],
    called: impl Fn(&Named<MembershipId>) -> String,
) -> String {
    let one = |held: &SamlNameHeld| {
        let (who, app) = (called(&held.person), quoted(&held.app.title));
        format!("{who} is also called {id} at {app}, which has the same id.")
    };
    there.iter().map(one).collect::<Vec<_>>().join(" ")
}

/// What it can come to that two people have one name at two apps with one id.
pub const ONE_ACCOUNT: &str = "If both are one account, both would be the same person there.";

/// Where a day is not enough to tell one from another.
fn minute(at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    format!("{} at {:02}:{:02} UTC", day(at), at.hour(), at.minute())
}

fn day(at: OffsetDateTime) -> String {
    let (year, month, day) = at.to_calendar_date();
    format!("{day} {month} {year}")
}

/// Who had an id before, with the title as `name` writes it.
pub(crate) fn whose(had: &HadBy, name: impl Fn(&str) -> String) -> String {
    match &had.title {
        Some(title) => format!("the customer {}", name(title)),
        None if had.gone => "a customer that is gone for good".to_owned(),
        None => "a customer from before".to_owned(),
    }
}

fn apps(apps: &[Mention<AppId>]) -> String {
    let apps: Vec<_> = apps.iter().map(of).collect();
    if apps.is_empty() {
        "no app".to_owned()
    } else {
        listed(&apps)
    }
}

/// What whoever signs up can give themselves by it, where each makes an organization of their own.
fn to_take(event: &Event, asked: &Asked) -> Option<String> {
    let of = |app: &Mention<AppId>| asked.to_take.get(&app.id);
    let all = |app: &Mention<AppId>| {
        let roles = of(app).map(RolesToTake::told).unwrap_or_default();
        settings::every_role(&app.title, &roles)
    };
    match event {
        Event::SignUpTurnedOn {
            app, into: None, ..
        } => Some(all(app)),
        Event::SignUpChanged { app, changes } => {
            let own = |one: &Change| one.field == SIGN_UP_OWN && one.to == "true";
            let each = changes.iter().any(own);
            each.then(|| all(app))
        }
        // Called something else it may be meant for somebody else, whatever the app is told of it.
        Event::AppRoleAdded { app, .. } | Event::AppRoleChanged { app, .. } => {
            of(app).map(|_| format!("{TAKES_THIS_ROLE} {NO_ROLE_OF_OTHERS}"))
        }
        _ => None,
    }
}

/// Of whom in a yes somebody had said that the account is not theirs: whoever gives it has to know, since nothing brings
/// back what is deleted.
fn said_not_theirs(many: u32, mut named: Vec<String>) -> String {
    let more = usize::try_from(many).unwrap_or(usize::MAX);
    let more = more.saturating_sub(named.len());
    if more > 0 {
        named.push(format!("{more} more"));
    }
    if named.is_empty() {
        return String::new();
    }
    let named = listed(&named);
    format!(" Somebody had said of {named} that the account is not theirs.")
}

/// What the agent calls somebody whom it invites. The log does not have it, so it stands beside the change, and only where
/// each has one is it known whose it is.
fn name_given<'a>(event: &Event, asked: &'a Asked) -> Option<&'a str> {
    let invites = |event: &&Event| matches!(event, Event::InvitationMade { .. });
    let mut all = asked.events.iter().filter(invites);
    if all.clone().count() != asked.names_given.len() {
        return None;
    }
    let at = all.position(|one| one == event)?;
    asked.names_given.get(at).map(String::as_str)
}

/// The same with where people are sent from then on, when that is a new place for them.
fn shall(event: &Event, asked: &Asked) -> String {
    // Whoever signs up can open the app, and no owner has to say so first.
    if let Event::OrganizationMade {
        organization,
        for_app: Some(app),
        ..
    } = event
        && asked.events.iter().any(
            |event| matches!(event, Event::SignUpTurnedOn { into, .. } if into.as_ref().is_some_and(|into| into.id == organization.id)),
        )
    {
        return format!(
            "Make the organization {} for those who sign up, and open the app {} to it.",
            quoted(&organization.title),
            of(app)
        );
    }
    let mut will = will(event, &asked.known);
    if let Some(name) = name_given(event, asked) {
        will.push_str(&format!(" The agent calls them {}.", quoted(name)));
    }
    if let Some(to_take) = to_take(event, asked) {
        return format!("{will} {to_take}");
    }
    if let Event::AccountAnswered { member, .. } = event {
        let mut accounts = asked.accounts.iter();
        return match accounts.find(|account| account.member == member.id) {
            Some(account) => format!("{will} {}", which(account)),
            None => format!(
                "{will} Only what the app has shown says which account that is. Look at it there first."
            ),
        };
    }
    if asked.risk_of(event) != Some(Risk::SendsElsewhere) {
        return will;
    }
    let app = event.app().map(|app| app.as_uuid());
    let had = asked
        .known
        .iter()
        .find(|one| one.kind == KnownKind::App && Some(one.id) == app);
    let had = had.map_or(&[][..], |one| &one.at);
    let is_new = |origin: &String| {
        let host = origin
            .split_once("://")
            .map_or(origin.as_str(), |(_, host)| host);
        !had.iter().any(|one| one == host)
    };
    let mut hosts: Vec<_> = event.new_hosts().into_iter().filter(is_new).collect();
    if hosts.is_empty() {
        // The same host by another way of asking.
        hosts.extend(event.new_hosts());
    }
    let hosts: Vec<_> = hosts.iter().map(|host| quoted(host)).collect();
    format!(
        "{will} Whoever opens the app can then be sent to {}, which it did not have before. Whoever has that place can act there as them.",
        listed(&hosts)
    )
}

/// Which account it is, by all that tells it from the others that the app shows. An app can have two that are called
/// alike and have the same address, and never two with one id. What is not known as theirs is marked and comes first, since
/// of many addresses only some are told.
fn which(account: &AccountShown) -> String {
    let is_strange = |one: &String| account.strange.contains(one);
    let marked = |one: &String| {
        let mark = if is_strange(one) {
            " (not known as theirs)"
        } else {
            ""
        };
        quoted(one) + mark
    };
    let mut says = Vec::new();
    if let Some(name) = account.name.as_ref().filter(|name| !name.is_empty()) {
        says.push(format!("the name {}", marked(name)));
    }
    let is_said = account.addresses.contains(&account.user_name);
    if !account.user_name.is_empty() && !is_said {
        says.push(format!("the user name {}", marked(&account.user_name)));
    }
    let mut addresses: Vec<_> = account.addresses.iter().collect();
    addresses.sort_by_key(|one| !is_strange(one));
    let addresses: Vec<_> = addresses.into_iter().map(marked).collect();
    if !addresses.is_empty() {
        let are = if addresses.len() == 1 {
            "address"
        } else {
            "addresses"
        };
        says.push(format!("the {are} {}", first_of(&addresses)));
    }
    says.push(format!("the id {}", quoted(&account.id)));
    format!("The app shows it with {}.", listed(&says))
}

/// What nobody can make again once the app is gone.
pub fn lost(for_good: &ForGood) -> String {
    let ForGood {
        ids,
        saml,
        accounts,
        accounts_known,
    } = *for_good;
    let mut said = String::new();
    if ids > 0 {
        let known = count(ids, "person is", "people are");
        said.push_str(&format!(
            " {known} known there by an id of their own, which nobody can make again. Added again, the app may take them for somebody new."
        ));
    }
    if saml {
        said.push_str(
            " What was set up in it for SAML goes for good: its addresses and its certificates.",
        );
    }
    if accounts > 0 {
        let have = count(accounts, "person has", "people have");
        let yeses = if accounts_known {
            ", with any yes that was given to one of them"
        } else {
            ""
        };
        said.push_str(&format!(
            " What is known of the accounts that {have} or may have in it goes for good{yeses}. Hallkeep closes none of them after that, also not for people who have left."
        ));
    }
    said
}

/// What a change does, before it is done.
fn will(event: &Event, known: &[Known]) -> String {
    let person = |one: &Named<MembershipId>| with_address(who(one), one, known);
    let holder = |holder: &Holder<_, _>| match holder {
        Holder::Person(one) => person(one),
        Holder::Group(group) => format!("everyone in the group {}", of(group)),
    };
    match event {
        Event::RoleGiven { to, role } => format!(
            "Make {} {} of this organization, who can {}.",
            person(to),
            a(*role),
            can(*role)
        ),
        Event::RoleTaken { from, role } => {
            format!(
                "Take the role {} from {}, who can then no longer {}.",
                role.as_str(),
                person(from),
                can(*role)
            )
        }
        Event::MembershipEnded { member, .. } => format!(
            "End the membership of {}, who loses everything here.",
            person(member)
        ),
        Event::LeaveDateSet {
            member,
            roles,
            at,
            instead_of,
        } => {
            let instead = instead_of.as_ref().map_or_else(String::new, |was| {
                let set = which_was_set(&was.by, quoted);
                format!(", instead of {}, {set}", day_and_time(was.at))
            });
            let sees = seen_by(member, roles);
            format!(
                "End the membership of {} on {}{instead}. Nothing changes until then. Then the end begins, and they lose everything here, also what they get until then. Where many leave at one moment it takes longer.{sees}",
                person(member),
                day_and_time(*at)
            )
        }
        Event::LeaveDateTakenBack {
            member, at, set_by, ..
        } => format!(
            "Take back the date on which {} was to leave, {}, {}. They stay.",
            person(member),
            day_and_time(*at),
            which_was_set(set_by, quoted)
        ),
        Event::GroupAdded { group } => format!("Add the group {}.", of(group)),
        Event::GroupRemoved { group } => {
            format!("Remove the group {}, with all that it gives.", of(group))
        }
        Event::GroupChanged { group, changes } => {
            format!("Change the group {}. {}", of(group), settings::say(changes))
        }
        Event::GroupMemberAdded { group, member } => {
            format!("Put {} into the group {}.", person(member), of(group))
        }
        Event::GroupMemberRemoved { group, member } => {
            format!("Take {} out of the group {}.", person(member), of(group))
        }
        Event::AppAdded { app } => format!("Add the app {}.", of(app)),
        Event::AppRemoved { app, for_good } => {
            // Nobody is in one that nobody came to yet.
            let stays = if for_good.saml {
                format!(" {STAY_IN}")
            } else {
                String::new()
            };
            format!(
                "Remove the app {}, with all access to it.{}{stays}",
                of(app),
                lost(for_good)
            )
        }
        Event::AppChanged { app, changes } => match changes.as_slice() {
            [only] if only.field == "enabled" && only.to == "false" => {
                format!("Turn off the app {}, so nobody can open it.", of(app))
            }
            [only] if only.field == "enabled" => format!("Turn on the app {} again.", of(app)),
            _ => {
                let stops = if event.replaces_every_address() {
                    " None of the addresses that it had is left, so nobody can sign in to it until it uses one of the new ones."
                } else if event.stops_sign_in() {
                    " Nobody may be able to sign in to it until the same is changed at the app."
                } else {
                    ""
                };
                let who = if event.changes_who_is_who() {
                    " Whoever opens it can be somebody else there after this, or be allowed something else."
                } else {
                    ""
                };
                format!(
                    "Change the app {}. {}{who}{stops}",
                    of(app),
                    settings::say(changes)
                )
            }
        },
        Event::AccountsAgreed {
            app,
            part,
            counts,
            not_theirs,
            ..
        } => {
            let app = of(app);
            let accounts = log::accounts(counts);
            let will = match part {
                Part::Usual => format!(
                    "Look after the accounts that people have in the app {app}, from now on: {accounts}. Whose each account is that is there already, only what the app has shown says. Look at it there first."
                ),
                Part::Deletions => format!(
                    "Delete accounts in the app {app}, with whatever the app deletes along with them: {accounts}. Nothing brings them back."
                ),
            };
            let first = not_theirs.first.iter().map(person).collect();
            format!("{will}{}", said_not_theirs(not_theirs.many, first))
        }
        Event::AccountAnswered {
            app,
            member: one,
            answer,
            had_by,
            beside,
            was_not_theirs,
        } => {
            let (app, whose) = (of(app), person(one));
            let had = had_by.as_ref().map(person);
            let had = had.unwrap_or_else(|| "somebody else".to_owned());
            let will = match answer {
                YesTo::Theirs => format!(
                    "Say that an account in the app {app} is that of {whose}, and keep it as it should be from now on."
                ),
                YesTo::TakeOver if had_by.is_some() => format!(
                    "Give {whose} an account in the app {app} that has the id of {had}, who has left, with all that is in it."
                ),
                YesTo::TakeOver => format!(
                    "Give {whose} an account in the app {app} that another system looks after, or that was somebody else's, with all that is in it."
                ),
                YesTo::HandOver => format!(
                    "Give {whose} the account in the app {app} that is that of {had} here, with all that is in it. {had} loses it, and gets a new one if they can still open the app."
                ),
                YesTo::TurnOff => format!("Close the account of {whose} in the app {app}."),
                YesTo::Delete => format!(
                    "Delete the account of {whose} in the app {app}, with whatever the app deletes along with it. Nothing brings it back."
                ),
                YesTo::NotTheirs => format!(
                    "Say that an account in the app {app} is not that of {whose}. It stays there as it is, also when {whose} leaves."
                ),
            };
            let will = if *was_not_theirs {
                format!("{will} Somebody had said that it is not that of {whose}.")
            } else {
                will
            };
            if beside.is_empty() {
                return will;
            }
            let beside: Vec<_> = beside.iter().map(person).collect();
            format!(
                "{will} It has an address in it that is that of {} here.",
                first_of(&beside)
            )
        }
        Event::AppSecretMade { app, without_ids } => format!(
            "Give the app {} another secret. The one it has stops working, and nobody can sign in to it until it has the new one. The agent that asked has that already.{}",
            of(app),
            if *without_ids {
                " It is asked for without the ids by which the app knows people who came from another login server. If the app was there, it takes each of them for somebody new, and they do not find what is theirs."
            } else {
                ""
            }
        ),
        Event::AccessGiven { app, to, role, .. } => format!(
            "Give {} access to the app {}{}.",
            holder(to),
            of(app),
            with(role.as_ref())
        ),
        Event::AccessTaken {
            app, from, role, ..
        } => format!(
            "Take access to the app {}{} from {}.",
            of(app),
            with(role.as_ref()),
            holder(from)
        ),
        Event::AgentAdded { agent, role, .. } => format!(
            "Add the agent {}. Whatever key it gets later, it can never do more than {}.",
            who(agent),
            can(*role)
        ),
        Event::KeyMade {
            agent,
            expires_at,
            role,
            read_only,
            apps: named,
            ..
        } => {
            let does = match (role, named) {
                _ if *read_only => "see everything and change nothing".to_owned(),
                (_, Some(named)) => {
                    format!("see everything, and change only {}", apps(named))
                }
                (Some(role), None) => can(*role).to_owned(),
                (None, None) => can(Role::Owner).to_owned(),
            };
            format!(
                "Give the agent {} a key. With it, it can {does}, until {}.",
                who(agent),
                day(*expires_at)
            )
        }
        Event::KeyEnded { agent, .. } => format!("End a key of the agent {}.", who(agent)),
        Event::AgentEnded { agent } => {
            format!("End the agent {} and its keys.", who(agent))
        }
        Event::InvitationMade {
            address,
            role,
            groups,
            app,
            app_role,
            ..
        } => {
            let groups: Vec<_> = groups.iter().map(of).collect();
            let into = if groups.is_empty() {
                String::new()
            } else {
                format!(" They join the groups {}.", listed(&groups))
            };
            let opens = app.as_ref().map_or_else(String::new, |app| {
                let role = with(app_role.as_ref());
                format!(" They can open the app {}{role} once they join.", of(app))
            });
            let nothing = if groups.is_empty() && app.is_none() {
                " They are put in no group, so no app is open to them at first."
            } else {
                ""
            };
            format!(
                "Invite {} as {}, who can {}.{into}{opens}{nothing}",
                quoted(address),
                a(*role),
                can(*role)
            )
        }
        Event::InvitationEnded { address, .. } => {
            format!("End the invitation of {}.", quoted(address))
        }
        Event::MemberChanged { member, changes } => {
            format!("Change {}. {}", person(member), settings::say(changes))
        }
        Event::RecoveryStarted { member } => format!(
            "Send {} a link with which whoever reads it gets in as them, also without what they sign in with now.",
            person(member)
        ),
        Event::MailSettingsChanged { changes } => format!(
            "Change the server that sends this organization's letters, which can read the links in them. {}",
            settings::say(changes)
        ),
        Event::MailSettingsRemoved => {
            "Remove the mail settings, so letters go out by the server that everyone here shares."
                .to_owned()
        }
        Event::LookChanged {
            app: Some(app),
            changes,
        } => format!(
            "Change what the sign-in pages of the app {} show. {}",
            of(app),
            settings::say(changes)
        ),
        Event::LookChanged { app: None, changes } => format!(
            "Change what the sign-in pages of the organization show, and those of its apps where \
             they set nothing of their own. {}",
            settings::say(changes)
        ),
        Event::OrganizationChanged { changes } => {
            let shorter = event.risk() == Some(Risk::ShortensLog);
            let gone = if shorter {
                " Older entries of the audit log are removed for good."
            } else {
                ""
            };
            format!(
                "Change the settings of the organization. {}{gone}",
                settings::say(changes)
            )
        }
        Event::SignInRulesChanged { changes } => {
            let mut says = vec![format!(
                "Change what everyone here needs to sign in. {}",
                settings::say(changes)
            )];
            says.extend(settings::what_rules_mean(changes));
            says.join(" ")
        }
        // Whoever says yes says whose word is taken for who somebody is.
        Event::OutsideLoginAdded { login, set_up } if set_up.kind == "saml" => format!(
            "Add the outside login {} by SAML, turned off. {}",
            quoted(&login.name),
            by_saml(set_up)
        ),
        Event::OutsideLoginChanged {
            login,
            changes,
            set_up,
        } if set_up.kind == "saml" => {
            let mut says = vec![format!(
                "Change the outside login {}. {} After that: {}",
                quoted(&login.name),
                settings::say(changes),
                by_saml(set_up)
            )];
            says.extend(still_marked(set_up));
            if hallkeep_core::takes_a_known_key(changes) && !set_up.key_may_be_known.is_empty() {
                says.push(
                    "What goes by this is another one, so say no if that one was meant.".to_owned(),
                );
            }
            says.extend(to_one_in_use(changes, set_up).map(str::to_owned));
            says.join(" ")
        }
        Event::OutsideLoginTurnedOff {
            login,
            set_up,
            let_in,
        } => {
            let whole = format!(
                "Turn off the outside login {}, which leads to {}. Nobody comes in by it from then on, and whoever is signed in by it alone is asked to sign in again. Apps are told nothing: somebody who is in one stays there until it asks again.",
                quoted(&login.name),
                quoted(log::where_to(set_up))
            );
            let let_in = let_in.as_ref().map_or_else(
                || vec!["How many come in by it is told to an admin.".to_owned()],
                it_let_in,
            );
            let customers = open_to(set_up).map(|them| {
                format!("The customers of {them} come in by it too, and do not while it is off. How many that are is not known here.")
            });
            [vec![whole], let_in, Vec::from_iter(customers)]
                .concat()
                .join(" ")
        }
        Event::OutsideLoginOpened { login, app } => format!(
            "Open the outside login {} to the customers of the app {}. Their people can connect an account of their own at its server and sign in by it, and whoever signs up can bring one. A customer that is made from then on takes it, and can refuse it in its own rules. Where it was open to them before, what they connected then counts again, also in sessions that have not ended since. You are not told who comes by it.",
            quoted(&login.name),
            of(app)
        ),
        Event::OutsideLoginClosed { login, app } => format!(
            "Close the outside login {} to the customers of the app {}. Nobody there comes in by it from then on, and whoever is signed in by it alone is asked to sign in again, by something of their own. How many that are is not known here. What they connected stays, and counts again if it is opened again, until the login is removed.",
            quoted(&login.name),
            of(app)
        ),
        Event::OutsideLoginRemoved {
            login,
            set_up,
            let_in,
        } => {
            let whole = format!(
                "Remove the outside login {}, which leads to {}, with its settings and its secret.",
                quoted(&login.name),
                quoted(log::where_to(set_up))
            );
            let mut says = vec![whole];
            if let Some(let_in) = let_in {
                if let_in.people > 0 {
                    says.push("Whoever is connected to it loses this way in.".to_owned());
                }
                says.extend(it_let_in(let_in));
                if let_in.agents > 0 {
                    says.push("No agent that it let in can be found by it any more.".to_owned());
                }
            } else {
                says.push("How many come in by it is told to an admin.".to_owned());
            }
            if KnownServer::from_kind(&set_up.kind).is_some() {
                says.push("If it was ever open to the customers of an app, every account that their people connected goes with it for good, also for a login like it that is made later. Whether there are any is not known here.".to_owned());
            }
            says.join(" ")
        }
        Event::OutsideAccountRemoved { member, login } => {
            let at = login.as_ref();
            let at = at.map_or_else(String::new, |login| format!(" at {}", quoted(&login.name)));
            let who = person(member);
            format!(
                "Remove an account{at} from {who}, as it was not theirs. Whoever had signed in by it as them is signed out of Hallkeep, and their sign-ins to apps end. An app may keep somebody signed in until they sign out there too. The account is free for another to connect."
            )
        }
        Event::OutsideLoginTurnedOn {
            login,
            set_up,
            before,
            // Said of each certificate and of the addresses by what is believed.
            kept: _,
            names_are_addresses: _,
        } => {
            let leads_to = quoted(log::where_to(set_up));
            let mut says = vec![format!(
                "Let people in by the outside login {}, which leads to {leads_to}. From then on, whoever connects their account there signs in by it, and is asked for no second step. Whoever runs that server can come in as anybody who is connected, owners too, and do all that they can.",
                quoted(&login.name)
            )];
            if let Some(only) = &set_up.only {
                says.push(format!("Only accounts with {} are believed.", quoted(only)));
            }
            let only = set_up.only.as_deref().map(quoted);
            says.push(who_joins(&set_up.lets_in, only.as_deref()));
            says.extend(still_marked(set_up));
            says.extend(before.iter().map(|before| what_was_before(before, known)));
            says.extend(open_to(set_up).map(|them| {
                format!("It is open to the customers of {them}, so their people come in by it again too. How many that are is not known here.")
            }));
            says.join(" ")
        }
        Event::OutsideLoginChanged {
            login,
            set_up,
            changes,
        } if set_up.on => {
            let titled = changes.iter().find(|change| change.field == "title");
            let titled = titled.map_or_else(String::new, |title| {
                format!(" It is called {} then.", quoted(&title.to))
            });
            format!(
                "Give the outside login {}, by which people sign in at {}, another secret. If that server does not know the new one, nobody comes in by it until it is put right.{titled}",
                quoted(&login.name),
                quoted(log::where_to(set_up))
            )
        }
        Event::AppRoleAdded { app, role } => {
            format!("Add the role {} to the app {}.", quoted(role), of(app))
        }
        Event::AppRoleChanged { app, role, changes } => format!(
            "Change the role {} of the app {}. {}",
            quoted(role),
            of(app),
            settings::say(changes)
        ),
        Event::AppRoleRemoved { app, role } => format!(
            "Remove the role {} of the app {}, with the access that was given with it.",
            quoted(role),
            of(app)
        ),
        Event::AppOffered { app, to } => format!(
            "Offer the app {} to the organization {}. Once it accepts, that organization decides who of its people can open it.{}",
            of(app),
            other_one(to),
            if is_by_id(to) {
                " Hallkeep does not tell you what it is called: compare this id with the one that they gave you."
            } else {
                ""
            }
        ),
        Event::SignUpTurnedOn {
            app,
            into: None,
            domains,
            ..
        } => format!(
            "Let anybody who has an email address{} sign up to the app {}, whom nobody here has invited. Each makes an organization of their own, a new customer of the app, and is its owner. That includes people whose membership here or at another customer was ended.{}",
            at_one_of(domains),
            of(app),
            settings::APART
        ),
        Event::SignUpTurnedOn {
            app,
            into: Some(into),
            domains,
            waits,
        } => format!(
            "Let anybody who has an email address{} sign up to the app {}, whom nobody here has invited. They become members of the organization {} and can open the app {}. That includes people whose membership here you ended. They come as somebody new.",
            at_one_of(domains),
            of(app),
            quoted(&into.title),
            if *waits {
                "once somebody there gives them access"
            } else {
                "at once"
            }
        ),
        Event::SignUpChanged { app, changes } => format!(
            "Change who can sign up to the app {}. {}",
            of(app),
            settings::say(changes)
        ),
        Event::SignUpTurnedOff { app } => format!("Let nobody new sign up to the app {}.", of(app)),
        Event::CustomerMakingTurnedOn { app } => format!(
            "From then on the server of {} makes new organizations and invites whoever it names as their owner, without asking you.",
            of(app)
        ),
        Event::DomainJoinsChanged {
            domain,
            joins: true,
        } => format!(
            "From then on whoever can receive a letter at any address of {}, also former staff whose address still works, can join without being invited, where an app that this organization is a customer of takes people.",
            quoted(domain)
        ),
        Event::CustomerMakingTurnedOff { app } => format!(
            "Have the key of the app {} ask a person again before it makes a customer of it.",
            of(app)
        ),
        Event::OrganizationMade {
            organization,
            for_app: Some(app),
            their_id,
            had_by,
            had_app: _,
        } => {
            let theirs = their_id.as_ref().map_or_else(String::new, |theirs| {
                let theirs = quoted(theirs);
                match had_by {
                    Some(had) => format!(
                        " The app will call it {theirs}, which is what it called {} before: whatever it keeps under {theirs} is this new customer's from then on.",
                        whose(had, quoted)
                    ),
                    None => format!(
                        " The app will call it {theirs}, and finds with it whatever it keeps under that id."
                    ),
                }
            });
            format!(
                "Make the organization {} and open the app {} to it, as a customer. It is not made yet. Its owner can change everything there and nothing here, and can open the app once they join.{theirs}",
                quoted(&organization.title),
                of(app)
            )
        }
        Event::CustomerChanged {
            app,
            customer,
            their_id,
            was,
            had_by,
        } => {
            let (app, customer) = (of(app), quoted(&customer.title));
            let before = had_by.as_ref().map(|had| whose(had, quoted));
            match (was, their_id) {
                (Some(was), Some(theirs)) => {
                    let (was, theirs) = (quoted(was), quoted(theirs));
                    let before = before.map_or_else(String::new, |before| {
                        format!(" It called {before} so before.")
                    });
                    format!(
                        "Let the app {app} call the customer {customer} {theirs} and no more {was}. The app finds its customer by this id: whatever it keeps under {theirs} is this customer's from then on.{before}"
                    )
                }
                (Some(was), None) => format!(
                    "Take off the id {}, by which the app {app} finds the customer {customer} and all that it keeps of them.",
                    quoted(was)
                ),
                (None, theirs) => {
                    let theirs = quoted(theirs.as_deref().unwrap_or_default());
                    match before {
                        Some(before) => format!(
                            "Let the app {app} call the customer {customer} {theirs}, which is what it called {before} before: whatever it keeps under {theirs} is {customer}'s from then on."
                        ),
                        None => format!(
                            "Write down that the app {app} calls the customer {customer} {theirs}."
                        ),
                    }
                }
            }
        }
        Event::AppOfferAnswered {
            app,
            accepted: true,
            belongs_to,
            ..
        } => format!(
            "Take in the app {}, which belongs to {}. Whoever of you opens it is made known to that organization, by name and address.",
            quoted(&app.title),
            belongs_to.as_ref().map_or_else(
                || "another organization".to_owned(),
                |owner| format!("the organization {}", quoted(&owner.title))
            )
        ),
        Event::AppOfferAnswered { app, .. } => format!("Decline the offer of the app {}.", of(app)),
        Event::AppClosedTo { app, organization } => format!(
            "Close the app {} to the organization {}.",
            of(app),
            of(organization)
        ),
        Event::FrontCheckAdded {
            app,
            host,
            takes_sent_headers,
        } => {
            let headers = if *takes_sent_headers {
                format!(" {}", settings::SENT_HEADERS_TAKEN)
            } else {
                String::new()
            };
            format!(
                "Put a front check before the app {} at {}.{headers}",
                of(app),
                quoted(host)
            )
        }
        Event::FrontCheckChanged { app, changes } => format!(
            "Change the front check of the app {}. {}",
            of(app),
            settings::say(changes)
        ),
        Event::ProxyKeyMade { app } => format!(
            "Give the proxy of the app {} another key. The one it has stops working, and nobody gets to the app until the proxy has the new one. The agent that asked has that already.",
            of(app)
        ),
        Event::FrontCheckEnded {
            app,
            proxy_networks,
        } => {
            let networks = if proxy_networks.is_empty() {
                String::new()
            } else {
                format!(
                    " Its proxy is believed only from {}, and one that is put there again is believed from anywhere unless it names them.",
                    proxy_networks.join(", ")
                )
            };
            format!(
                "End the front check of the app {}. Its proxy is refused from then on, and nobody reaches the app through it.{networks}",
                of(app)
            )
        }
        Event::SamlKeyActivated {
            fingerprint,
            expires_at,
            back,
            since,
            apps_stay: false,
            given,
            ..
        } => {
            let (since, ends) = (minute(*since), day(*expires_at));
            let which = if *back {
                format!(
                    "Go back to the certificate that signed people in to every app that uses SAML until {since}."
                )
            } else {
                format!(
                    "Sign in to every app that uses SAML with the next certificate, which was made on {since}."
                )
            };
            let apps = given.as_ref().filter(|given| !given.apps.is_empty());
            let apps = apps.map_or_else(String::new, |given| {
                format!(" The apps that need it: {}.", these(given, of))
            });
            format!(
                "{which} Its fingerprint (SHA-256) is {fingerprint}, and it ends on {ends}. An app that was not given this very one lets nobody in until it is.{apps}"
            )
        }
        // It waits for nobody by itself, and stands beside what does.
        Event::SamlKeyActivated {
            fingerprint,
            expires_at,
            ..
        } => format!(
            "Sign in to apps that are added from now on with another certificate for SAML. Its fingerprint (SHA-256) is {fingerprint}, and it ends on {}. Each app that is there stays with the one that it has.",
            day(*expires_at)
        ),
        Event::SamlAppKeyChanged {
            app,
            fingerprint,
            expires_at,
            back,
            ..
        } => format!(
            "Sign in to the app {} with {}. Its fingerprint (SHA-256) is {fingerprint}, and it ends on {}. An app that was not given this very one lets nobody in until it is.",
            of(app),
            if *back {
                "the certificate from before"
            } else {
                "the certificate that new apps get"
            },
            day(*expires_at)
        ),
        Event::SamlPersonIdChanged {
            app,
            member,
            was,
            there,
            kept,
            changes,
        } => {
            let called = |one: &Named<MembershipId>| with_address(who(one), one, known);
            let was = if was.is_empty() {
                String::new()
            } else {
                let one = |was: &SamlIdHolder| {
                    called(&Named {
                        id: was.id,
                        name: was.name.clone(),
                    })
                };
                match whose_it_was(&quoted(&app.title), member.id, was, there, one) {
                    whose if whose.is_empty() => whose,
                    whose => format!(" {whose}"),
                }
            };
            let (app, who) = (of(app), called(member));
            let each = changes.iter().map(|change| {
                let before = if change.from.is_empty() {
                    String::new()
                } else {
                    format!(" Until now they were {} there.", quoted(&change.from))
                };
                if change.to.is_empty() {
                    format!("Let the app {app} know {who} by what it knows everybody by.{before} What belongs to that name there is theirs no more.")
                } else {
                    let to = quoted(&change.to);
                    let there = if there.is_empty() {
                        String::new()
                    } else {
                        let have = who_has_it_there(&to, there, called);
                        if *kept {
                            format!(" {have} They keep it there. {ONE_ACCOUNT}")
                        } else {
                            format!(" {have} They have it there no more.")
                        }
                    };
                    format!("Let the app {app} take {who} for {to}.{before} Whatever belongs to that name there is theirs from then on.{was}{there}")
                }
            });
            each.collect::<Vec<_>>().join(" ")
        }
        Event::SamlIdShared {
            app,
            saml_id,
            answers_to,
            attributes,
            others,
            // Said after this, by itself.
            set_up: _,
        } => {
            let told = |attributes: &[String]| {
                if attributes.is_empty() {
                    "nothing more of people".to_owned()
                } else {
                    let each = attributes.iter().map(|one| settings::attribute(one));
                    each.collect::<Vec<_>>().join(" and ")
                }
            };
            let takes = answers_to;
            let answers_to = takes.iter().map(|one| quoted(one));
            let answers_to = answers_to.collect::<Vec<_>>().join(" and ");
            let is_same = |one: &SamlAppBefore| one.account != SamlAccount::AnotherId;
            let had = if others.iter().any(is_same) {
                ", which others have or had"
            } else {
                ""
            };
            let mut text = format!(
                "Let the app {} use the id {}{had}. It sends people to {answers_to} and tells {}.",
                of(app),
                quoted(saml_id),
                told(attributes)
            );
            for one in others {
                let people = match one.people {
                    0 => "nobody yet".to_owned(),
                    1 => "1 person".to_owned(),
                    some => format!("{some} people"),
                };
                let id = quoted(&one.saml_id);
                if one.app.id == app.id {
                    text += &format!(
                        " Its id was {id} until now, and it knew {people} under that. With another id it can be another app, with people of its own."
                    );
                    continue;
                }
                let (now, knows) = match one.now {
                    SamlAppNow::There => ("is still there", "knows"),
                    SamlAppNow::AnotherId => ("is still there with another id", "knew"),
                    SamlAppNow::Removed => ("was removed", "knew"),
                };
                let with_id = match (is_same(one), one.now) {
                    (true, _) => String::new(),
                    (false, SamlAppNow::There) => format!(" with the id {id}"),
                    (false, _) => format!(", had the id {id}"),
                };
                let tells = if one.now == SamlAppNow::There {
                    "tells"
                } else {
                    "told"
                };
                let list = |addresses: &[&String]| {
                    let each = addresses.iter().map(|one| quoted(one));
                    each.collect::<Vec<_>>().join(" and ")
                };
                let all: Vec<_> = one.addresses.iter().collect();
                let places: Vec<_> = takes.iter().map(|one| saml_place(one)).collect();
                let is_both = |one: &&String| places.contains(&saml_place(one));
                let both: Vec<_> = one.addresses.iter().filter(is_both).collect();
                let gets = if both.is_empty() {
                    String::new()
                } else {
                    format!(", of which this one has {} now", list(&both))
                };
                let account = match one.account {
                    SamlAccount::Another if !both.is_empty() => {
                        "The two are said to be two accounts, but at one address a name is one person's: whoever is given one that somebody else has there takes it from them, and only whoever may change both can give it."
                    }
                    SamlAccount::Another => {
                        "The two count as two accounts, each with people of its own: a name from one can then be somebody else's at the other as well, once a person who may change both says that both keep it."
                    }
                    SamlAccount::Same => "Whoever has a name there is the same person at this one.",
                    SamlAccount::SameAgain => {
                        "The two counted as two accounts, and do not with this address: whoever has a name there is the same person at this one."
                    }
                    SamlAccount::AnotherId => {
                        "Where one service is behind both and does not look at whom an answer is for, it takes whoever comes from here for the one with that name there."
                    }
                };
                let whose = match (is_same(one), one.now) {
                    (true, _) => of(&one.app),
                    (false, SamlAppNow::Removed) => {
                        format!(
                            "Another app, {}, got its answers at the same server. It",
                            of(&one.app)
                        )
                    }
                    (false, _) => {
                        format!(
                            "Another app, {}, gets or got its answers at the same server. It",
                            of(&one.app)
                        )
                    }
                };
                text += &format!(
                    " {whose} {now}{with_id}, {knows} {people} and {tells} {}. It has sent people to {}{gets}. {account}",
                    told(&one.attributes),
                    list(&all)
                );
            }
            if others
                .iter()
                .any(|one| is_same(one) && one.now == SamlAppNow::There)
            {
                text += " While two have the id, a request to sign in that does not say where its answer goes is refused.";
            }
            text
        }
        Event::PlanApplied { file, .. } if !file.is_empty() => {
            format!("Apply the configuration file {}.", quoted(file))
        }
        // Nobody asks for these, and one that comes later is still told.
        other => format!("It {}.", by_others(&log::did(other))),
    }
}

/// Of which certificates that stay somebody said that others may have the key.
fn still_marked(set_up: &OutsideLoginNoted) -> Option<String> {
    let known = &set_up.key_may_be_known;
    (!known.is_empty()).then(|| {
        format!(
            "Somebody said here that others may have the key to {}, and this login goes on believing {}.",
            listed(known),
            if known.len() == 1 { "it" } else { "them" }
        )
    })
}

/// What whoever says yes to a change of a login by SAML has to know, where people come in by it or could.
fn to_one_in_use(
    changes: &[Change],
    set_up: &OutsideLoginNoted,
) -> impl Iterator<Item = &'static str> {
    let does = InUse::of(changes, set_up);
    let has = |field: &str| changes.iter().any(|change| change.field == field);
    let believes = does == Some(InUse::BelievesAnother);
    [
        (
            believes && set_up.on,
            "People sign in by it, so this counts at once, for everybody who is connected, owners too.",
        ),
        (
            believes && !set_up.on,
            "It is off, and somebody is connected: once it is on, this counts for them, owners too.",
        ),
        (
            believes && has("certificates"),
            "Nobody can try a new certificate before that server uses it, so compare its fingerprint with the one that the server shows.",
        ),
        (
            set_up.on && has("sign_in_address"),
            "Whoever is signed in by it alone is asked to sign in again. Apps are told nothing: somebody who is in one stays there until it asks again.",
        ),
        (
            hallkeep_core::takes_a_known_key(changes),
            "No login here ever takes a certificate with that key anew, and nobody can undo that. Another login that has one already keeps it until it is taken away there too.",
        ),
        (
            does.is_some() && set_up.none_signed,
            "None of the certificates that stay has ever signed anything here, so it may be that nobody comes in by it from then on.",
        ),
    ]
    .into_iter()
    .filter_map(|(is_so, says)| is_so.then_some(says))
}

/// Where a login by SAML sends people, and whoever has which keys comes in by it.
fn by_saml(set_up: &OutsideLoginNoted) -> String {
    let leads = set_up.sign_in_address.as_ref().map_or_else(
        || "It sends nobody anywhere yet.".to_owned(),
        |address| {
            format!(
                "It sends people to {} to sign in, to the address {}.",
                quoted(host_in(address)),
                quoted(address)
            )
        },
    );
    if set_up.certificates.is_empty() {
        return format!("{leads} It takes no answers yet.");
    }
    format!(
        "{leads} Whoever has the key to one of these certificates could come in as anybody who uses it: {}.",
        set_up.certificates.join(", ")
    )
}

pub(crate) fn a(role: Role) -> &'static str {
    match role {
        Role::Owner => "an owner",
        Role::Admin => "an admin",
        Role::Helper => "a helper",
        Role::Auditor => "an auditor",
        Role::Member => "a member",
    }
}

/// Who may allow it, with the word for it.
pub fn whoever(needs: Role) -> &'static str {
    if needs == Role::Owner {
        "an owner"
    } else {
        "an admin or an owner"
    }
}

/// What ending an agent takes with it.
pub fn ends(agent: &Agent) -> String {
    let is_own = |key: &&Key| key.agent.id == agent.agent.id;
    let others = agent.keys.iter().filter(|key| !is_own(key)).count();
    // One of somebody who is disabled does nothing, and is among them because it may again.
    let works = |key: &&Key| is_own(key) && key.does.is_some();
    let own = agent.keys.iter().filter(works).count();
    let own = count(own, "key that works", "keys that work");
    if others == 0 {
        format!("It has {own}.")
    } else {
        let others = count(others, "key", "keys");
        format!(
            "It has {own}, and with them {others} of other agents were made. All of them end with it."
        )
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use hallkeep_core::provisioning::Kind;
    use hallkeep_core::{KeyId, RolesToTake, SamlGiven, without_marks};
    use time::macros::datetime;

    use hallkeep_core::WhoSet;

    use super::*;

    // As everybody but a model reads them.
    fn title(asked: &Asked) -> String {
        without_marks(&super::title(asked))
    }

    fn says(asked: &Asked, agent: &Named<AgentId>) -> Vec<String> {
        let says = super::says(asked, agent);
        says.iter().map(|one| without_marks(one)).collect()
    }

    fn will(event: &Event, known: &[Known]) -> String {
        without_marks(&super::will(event, known))
    }

    fn in_short(event: &Event, risk: Risk, known: &[Known]) -> String {
        without_marks(&super::in_short(event, risk, known))
    }

    /// Whatever somebody chose is marked in each sentence, also in one that is only for the log.
    #[test]
    fn what_others_chose_is_marked() {
        let to = Named {
            id: MembershipId::new(),
            name: "Ada".to_owned(),
        };
        let given = Event::RoleGiven {
            to,
            role: Role::Admin,
        };
        for says in [
            &super::will(&given, &[]),
            &super::title(&asked(vec![given])),
        ] {
            let parts = hallkeep_core::marks::parts(says);
            let theirs = hallkeep_core::marks::Part::ByOthers("\"Ada\"");
            assert_eq!(parts[1], theirs, "{says}");
        }
    }

    fn asked(events: Vec<Event>) -> Asked {
        Asked {
            risks: events.iter().filter_map(Event::risk).collect(),
            plan: None,
            events,
            elsewhere: Vec::new(),
            lose: 0,
            losers: Vec::new(),
            lately: 0,
            needs: Role::Admin,
            known: Vec::new(),
            unchanged: 0,
            not_known: 0,
            alone_at: Vec::new(),
            about: BTreeSet::new(),
            names_given: Vec::new(),
            accounts: Vec::new(),
            to_take: BTreeMap::new(),
            seen: String::new(),
            file: None,
            all: 0,
        }
    }

    fn ops() -> Named<AgentId> {
        Named {
            id: AgentId::new(),
            name: "ops".to_owned(),
        }
    }

    fn app(title: &str) -> Mention<AppId> {
        Mention {
            id: AppId::new(),
            name: "wiki".to_owned(),
            title: title.to_owned(),
        }
    }

    fn known(kind: KnownKind) -> Known {
        Known {
            kind,
            name: "Empty test page".to_owned(),
            before: vec![Before {
                was: "Wiki".to_owned(),
                until: Some(OffsetDateTime::UNIX_EPOCH),
                by: Some("office-helper".to_owned()),
                by_agent: true,
            }],
            at: Vec::new(),
            was_at: Vec::new(),
            people: None,
            id: AppId::new().as_uuid(),
            came: None,
            left_at: None,
        }
    }

    /// However many leave at once, each is named where it is read without opening anything.
    #[test]
    fn who_leaves_is_never_folded_away() {
        let ends = |name: String, role| Event::MembershipEnded {
            member: Named {
                id: MembershipId::new(),
                name,
            },
            roles: [role].into(),
            on_date: None,
        };
        let mut events: Vec<_> = (0..12)
            .map(|n| ends(format!("Plain {n}"), Role::Member))
            .collect();
        events.push(ends("Kim Lind".to_owned(), Role::Admin));
        let asked = asked(events);
        assert_eq!(
            title(&asked),
            "End the membership of \"Kim Lind\", and 12 more things"
        );
        let (says, folds) = super::parts(&asked, &ops());
        assert!(folds.is_empty(), "{folds:?}");
        let says = without_marks(&says.concat());
        for n in 0..12 {
            assert!(says.contains(&format!("\"Plain {n}\"")), "{says}");
        }
    }

    /// Whatever has another name since is said to have had one, of each kind that there is.
    #[test]
    fn what_a_name_stands_for_is_said() {
        let of = |known| {
            let offered = Event::AppOffered {
                app: app("Empty test page"),
                to: Mention {
                    id: OrganizationId::new(),
                    name: "b".to_owned(),
                    title: "B".to_owned(),
                },
            };
            let asked = Asked {
                known: vec![known],
                ..asked(vec![offered])
            };
            says(&asked, &ops())[1].clone()
        };
        let app = Known {
            at: vec!["wiki.example.com".to_owned()],
            people: Some(214),
            ..known(KnownKind::App)
        };
        assert_eq!(
            of(app),
            "The app \"Empty test page\" leads to \"wiki.example.com\", is open to 214 people here and was called \"Wiki\" until 1 January 1970 (the agent \"office-helper\" changed that)."
        );
        let person = Known {
            at: vec!["now@example.com".to_owned()],
            was_at: vec![Before {
                was: "old@example.com".to_owned(),
                until: Some(OffsetDateTime::UNIX_EPOCH),
                by: None,
                by_agent: false,
            }],
            before: Vec::new(),
            ..known(KnownKind::Person)
        };
        assert_eq!(
            of(person),
            "\"Empty test page\" has the address \"now@example.com\" and had the address \"old@example.com\" until 1 January 1970."
        );
        for kind in [KnownKind::AppRole, KnownKind::Group] {
            assert!(of(known(kind)).contains("was called \"Wiki\" until 1 January 1970"));
        }
        let mut with_it = known(KnownKind::Group);
        with_it.before[0].until = None;
        assert!(of(with_it).contains("was called \"Wiki\" until this very change."));
        // What there is nothing to say of takes no line.
        let plain = Known {
            before: Vec::new(),
            ..known(KnownKind::Group)
        };
        assert_eq!(is(&plain), None);
    }

    /// Many who lose a role are put together, but for those whom an agent brought or of whom nothing
    /// here shows that their address is theirs.
    #[test]
    fn whoever_an_agent_brought_is_told_by_themselves() {
        let person = |by_agent, shown| Known {
            before: Vec::new(),
            at: vec!["sam@example.com".to_owned()],
            came: Some(Came {
                since: OffsetDateTime::UNIX_EPOCH,
                invited: Some(InvitedBy {
                    by: Some("ops".to_owned()),
                    by_agent,
                    handed: false,
                }),
                shown,
                is_stranger: false,
                by_login: None,
                like_them: Vec::new(),
            }),
            ..known(KnownKind::Person)
        };
        let mut all: Vec<_> = (0..7).map(|_| person(false, true)).collect();
        all.extend([person(true, true), person(false, false)]);
        let asked = Asked {
            known: all,
            ..asked(vec![Event::SignInRulesChanged {
                changes: Vec::new(),
            }])
        };
        let (says, folds) = parts(&asked, &ops());
        assert_eq!(folds.len(), 1);
        assert_eq!(folds[0].1.len(), 7);
        assert!(says[1].contains("invited by the agent"), "{says:?}");
        assert!(
            says[2].contains("Nothing here shows that this address"),
            "{says:?}"
        );
    }

    /// They typed their own name, so the address that they have shown is what there is to go by.
    #[test]
    fn whoever_came_by_themselves_is_told_of_with_the_address_that_they_showed() {
        for (by_login, how) in [(None, ""), (Some("Google".to_owned()), ", by \"Google\"")] {
            let new = Known {
                before: Vec::new(),
                at: vec!["robin@northwind.example".to_owned()],
                came: Some(Came {
                    since: OffsetDateTime::UNIX_EPOCH,
                    invited: None,
                    shown: true,
                    is_stranger: true,
                    by_login,
                    like_them: Vec::new(),
                }),
                name: "Robin Vega".to_owned(),
                ..known(KnownKind::Person)
            };
            assert!(stands_out(&new));
            let one = Named {
                id: MembershipId::from_uuid(new.id),
                name: new.name.clone(),
            };
            let lets_in = Asked {
                known: vec![new],
                risks: [Risk::LetsInStranger].into(),
                ..asked(vec![Event::AccessGiven {
                    app: app("Wiki"),
                    to: Holder::Person(one),
                    role: None,
                    by_app: None,
                }])
            };
            assert_eq!(
                title(&lets_in),
                "Let \"Robin Vega\" (\"robin@northwind.example\") into \"Wiki\", who came by themselves"
            );
            let said = says(&lets_in, &ops());
            let who = format!(
                "\"Robin Vega\" has the address \"robin@northwind.example\", belongs here since 1 January 1970, came by themselves{how}, has shown that this address is theirs and is somebody new, whom nobody here has let into an app yet."
            );
            assert!(said.contains(&who), "{said:?}");
        }
    }

    #[test]
    fn a_yes_to_strangers_says_of_which_domains_and_whether_they_wait() {
        let into = Mention {
            id: OrganizationId::new(),
            name: "customer-1a2b".to_owned(),
            title: "Customers of Wiki".to_owned(),
        };
        let mut on = asked(vec![Event::SignUpTurnedOn {
            app: app("Wiki"),
            into: Some(into),
            domains: vec!["a.example".to_owned(), "b.example".to_owned()],
            waits: true,
        }]);
        on.risks = [Risk::OpensToOthers].into();
        assert_eq!(title(&on), "Let people of some domains sign up to \"Wiki\"");
        let said = says(&on, &ops());
        assert!(
            said[0].contains(" who has an email address at \"a.example\" or \"b.example\" sign up")
        );
        assert!(said[0].contains("can open the app once somebody there gives them access."));
        assert!(!said[0].contains("at once"));

        let change = |field: &str, from: &str, to: &str| Change {
            field: field.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
        };
        let mut more = asked(vec![Event::SignUpChanged {
            app: app("Wiki"),
            changes: vec![
                change(hallkeep_core::SIGN_UP_DOMAINS, "a.example", ""),
                change(hallkeep_core::SIGN_UP_WAITS, "true", "false"),
            ],
        }]);
        more.risks = [Risk::OpensToOthers].into();
        assert_eq!(title(&more), "Let more people sign up to \"Wiki\"");
        assert_eq!(
            says(&more, &ops()),
            [
                "Change who can sign up to the app \"Wiki\" (wiki). Whoever has any address can sign up. Before: Only whoever has an address at \"a.example\". Whoever signs up can open it at once. Before: waits for a yes there before they can open it."
            ]
        );
    }

    fn to_take(app: &Mention<AppId>) -> BTreeMap<AppId, RolesToTake> {
        let role = |title: &str| Mention {
            id: hallkeep_core::RoleId::new(),
            name: "staff".to_owned(),
            title: title.to_owned(),
        };
        let roles = RolesToTake {
            first: vec![role("Staff of Northwind Dental"), role("Editor")],
            more: 3,
        };
        [(app.id, roles)].into()
    }

    /// All of it rests on the word of whoever asks, so whoever says yes reads it, however it is turned on.
    #[test]
    fn whoever_says_yes_to_customers_of_their_own_reads_what_was_said_of_the_app() {
        let wiki = app("Wiki");
        let on = Event::SignUpTurnedOn {
            app: wiki.clone(),
            into: None,
            domains: vec!["a.example".to_owned()],
            waits: false,
        };
        let changed = Event::SignUpChanged {
            app: wiki.clone(),
            changes: vec![Change {
                field: hallkeep_core::SIGN_UP_OWN.to_owned(),
                from: "false".to_owned(),
                to: "true".to_owned(),
            }],
        };
        for event in [on, changed] {
            let mut asked = asked(vec![event]);
            asked.risks = [Risk::OpensToOthers].into();
            asked.to_take = to_take(&wiki);
            let said = says(&asked, &ops()).concat();
            for part in [
                "makes an organization of their own",
                "Whoever asks for this says that the app keeps its customers apart by \"organization\".",
                "whoever signs up can see or change what other customers have there, and whoever was ended gets back what they had.",
                "Whoever signs up owns their organization, and can give themselves every role that the app has. In \"Wiki\" these are: \"Staff of Northwind Dental\", \"Editor\" and 3 more. So no role may open anything of another customer, or of yours. Your own people are those of your organization's id.",
            ] {
                assert!(said.contains(part), "{part}: {said}");
            }
            asked.to_take.clear();
            let said = says(&asked, &ops()).concat();
            assert!(
                said.contains("every role that the app has. So no role may"),
                "{said}"
            );
        }
    }

    /// Nobody waits for a yes to a role alone, so it is told where it comes with something else. Also one
    /// that is only called something else, and only where whoever signs up can take it.
    #[test]
    fn a_role_that_whoever_signs_up_can_take_is_told_as_one() {
        let wiki = app("Wiki");
        let role = |field: &str| Event::AppRoleChanged {
            app: wiki.clone(),
            role: "staff".to_owned(),
            changes: vec![Change {
                field: field.to_owned(),
                from: "a".to_owned(),
                to: "b".to_owned(),
            }],
        };
        let added = Event::AppRoleAdded {
            app: wiki.clone(),
            role: "staff".to_owned(),
        };
        for (event, is_told) in [(added, true), (role("name"), true), (role("title"), true)] {
            let mut asked = asked(vec![event]);
            asked.risks = [Risk::SendsElsewhere].into();
            let says_so = |asked: &Asked| says(asked, &ops()).concat().contains(TAKES_THIS_ROLE);
            assert!(!says_so(&asked));
            asked.to_take = to_take(&wiki);
            assert_eq!(says_so(&asked), is_told, "{:?}", asked.events);
        }
    }

    #[test]
    fn of_many_it_is_said_whom_to_look_at_first() {
        let person = |shown| Known {
            came: Some(Came {
                since: OffsetDateTime::UNIX_EPOCH,
                invited: None,
                shown,
                is_stranger: false,
                by_login: None,
                like_them: Vec::new(),
            }),
            ..known(KnownKind::Person)
        };
        let said = |not_shown| {
            let all: Vec<_> = (0..FEW + 1).map(|n| person(n >= not_shown)).collect();
            to_look_at(&all.iter().collect::<Vec<_>>())
        };
        let all = FEW + 1;
        assert_eq!(said(0), None);
        // Whether they have shown it elsewhere is not known here, and so not said.
        assert_eq!(
            said(1).unwrap(),
            format!(
                "Of the {all} people told of here, 1 has an address which nothing here shows to be theirs. They stand first."
            )
        );
        assert_eq!(
            said(2).unwrap(),
            format!(
                "Of the {all} people told of here, 2 have an address which nothing here shows to be theirs. They stand first."
            )
        );
    }

    #[test]
    fn a_title_names_the_gravest_and_counts_the_rest() {
        let rules = || Event::SignInRulesChanged {
            changes: vec![Change {
                field: "idle_minutes".to_owned(),
                from: "1440".to_owned(),
                to: "45".to_owned(),
            }],
        };
        let secret = || Event::AppSecretMade {
            app: app("Wiki"),
            without_ids: false,
        };
        assert_eq!(title(&asked(vec![rules()])), "Change how everyone signs in");
        let two = asked(vec![secret(), rules()]);
        assert_eq!(
            title(&two),
            "Change how everyone signs in, and 1 more thing"
        );
        let file = Asked {
            plan: Some(hallkeep_core::PlanId::new()),
            file: Some("main".to_owned()),
            all: 4,
            ..two
        };
        assert_eq!(
            title(&file),
            "Change how everyone signs in, and 3 more things"
        );
        let says = says(&file, &ops());
        assert_eq!(
            says[0],
            "Change what everyone here needs to sign in. Whoever is away for 45 minutes signs in again. Before: 1 day."
        );
        assert_eq!(
            says.last().unwrap(),
            "It comes from the configuration file \"main\", with 4 changes in all."
        );
        let many = Asked {
            risks: [Risk::TakesFromMany].into(),
            lose: 12,
            all: 2,
            events: Vec::new(),
            ..file
        };
        assert_eq!(title(&many), "Take access from 12 people, and more");
        let alone = Asked { plan: None, ..many };
        assert_eq!(title(&alone), "Take access from 12 people");
        assert_eq!(
            title(&Asked::unreadable()),
            "Do something that this version of Hallkeep cannot show"
        );
    }

    #[test]
    fn another_key_for_saml_is_told_by_what_stops() {
        let of = |back, given| {
            asked(vec![Event::SamlKeyActivated {
                key: hallkeep_core::SamlKeyId::new(),
                fingerprint: "AB:CD".to_owned(),
                expires_at: datetime!(2032-01-09 12:00 UTC),
                back,
                since: datetime!(2027-01-10 01:05 +2),
                apps_stay: false,
                given,
            }])
        };
        assert_eq!(title(&of(false, None)), "Change the certificate for SAML");
        assert_eq!(
            says(&of(false, None), &ops()),
            [
                "Sign in to every app that uses SAML with the next certificate, which was made on 9 January 2027 at 23:05 UTC. Its fingerprint (SHA-256) is AB:CD, and it ends on 9 January 2032. An app that was not given this very one lets nobody in until it is."
            ]
        );
        assert_eq!(
            title(&of(true, None)),
            "Go back to the certificate for SAML from before"
        );
        assert_eq!(
            says(&of(true, None), &ops()),
            [
                "Go back to the certificate that signed people in to every app that uses SAML until 9 January 2027 at 23:05 UTC. Its fingerprint (SHA-256) is AB:CD, and it ends on 9 January 2032. An app that was not given this very one lets nobody in until it is."
            ]
        );
        let app = |title: &str| Mention {
            id: AppId::new(),
            name: title.to_lowercase(),
            title: title.to_owned(),
        };
        for (apps, more, says_it) in [
            (vec![], 0, "lets nobody in until it is."),
            (
                vec![app("Notes"), app("Wiki")],
                0,
                " The apps that need it: \"Notes\" (notes), \"Wiki\" (wiki).",
            ),
            (vec![app("Wiki")], 3, ": \"Wiki\" (wiki) and 3 more."),
        ] {
            let said = says(&of(false, Some(SamlGiven { apps, more })), &ops());
            assert!(said[0].ends_with(says_it), "{said:?}");
        }
    }

    #[test]
    fn another_key_for_one_app_names_the_app() {
        let of = |back| {
            asked(vec![Event::SamlAppKeyChanged {
                app: hallkeep_core::Mention {
                    id: hallkeep_core::AppId::new(),
                    name: "wiki".to_owned(),
                    title: "Wiki".to_owned(),
                },
                key: hallkeep_core::SamlKeyId::new(),
                fingerprint: "AB:CD".to_owned(),
                expires_at: datetime!(2032-01-09 12:00 UTC),
                back,
            }])
        };
        for (back, called, with) in [
            (
                false,
                "Change the certificate for SAML of the app \"Wiki\"",
                "the certificate that new apps get",
            ),
            (
                true,
                "Go back to the certificate from before for the app \"Wiki\"",
                "the certificate from before",
            ),
        ] {
            assert_eq!(title(&of(back)), called);
            let said = says(&of(back), &ops());
            assert_eq!(said.len(), 1);
            assert!(
                said[0].starts_with("Sign in to the app \"Wiki\""),
                "{}",
                said[0]
            );
            let ends = format!(
                " with {with}. Its fingerprint (SHA-256) is AB:CD, and it ends on 9 January 2032. An app that was not given this very one lets nobody in until it is."
            );
            assert!(said[0].ends_with(&ends), "{}", said[0]);
        }
    }

    #[test]
    fn who_somebody_is_in_an_app_is_told_by_what_they_get() {
        let robin = || Named {
            id: MembershipId::new(),
            name: "Robin".to_owned(),
        };
        let called = |from: Option<&str>, to: Option<&str>| Event::SamlPersonIdChanged {
            app: app("Wiki"),
            member: robin(),
            was: Vec::new(),
            there: Vec::new(),
            kept: false,
            changes: vec![hallkeep_core::SamlPersonId::change(
                from.map(str::to_owned),
                to,
            )],
        };
        let first = asked(vec![called(None, Some("boss"))]);
        assert_eq!(title(&first), "Change who \"Robin\" is in \"Wiki\"");
        for (event, words) in [
            (
                called(None, Some("boss")),
                "Let the app \"Wiki\" (wiki) take \"Robin\" for \"boss\". Whatever belongs to that name there is theirs from then on.",
            ),
            (
                called(Some("r"), Some("boss")),
                "Let the app \"Wiki\" (wiki) take \"Robin\" for \"boss\". Until now they were \"r\" there. Whatever belongs to that name there is theirs from then on.",
            ),
            (
                called(Some("r"), None),
                "Let the app \"Wiki\" (wiki) know \"Robin\" by what it knows everybody by. Until now they were \"r\" there. What belongs to that name there is theirs no more.",
            ),
        ] {
            assert_eq!(will(&event, &[]), words);
        }
        // Whose it was. The same is told to whoever does it by hand.
        let from = |all: &[(Option<MembershipId>, &str, Option<OffsetDateTime>)]| {
            let mut event = called(None, Some("boss"));
            if let Event::SamlPersonIdChanged { member, was, .. } = &mut event {
                let all = all.iter().map(|(id, name, left_at)| SamlIdHolder {
                    id: id.unwrap_or(member.id),
                    name: (*name).to_owned(),
                    left_at: *left_at,
                    at: None,
                });
                *was = all.collect();
            }
            will(&event, &[])
        };
        let takes = "Let the app \"Wiki\" (wiki) take \"Robin\" for \"boss\". Whatever belongs to that name there is theirs from then on.";
        let left = datetime!(2026-03-03 12:00 UTC);
        let (kim, sam) = (Some(MembershipId::new()), Some(MembershipId::new()));
        for (told, words) in [
            (
                from(&[(kim, "Kim Park", Some(left))]),
                "At \"Wiki\" this id belonged to \"Kim Park\", who left on 3 March 2026. Whoever has it opens what was theirs.",
            ),
            (
                from(&[(kim, "Kim Park", None)]),
                "At \"Wiki\" this id belonged to \"Kim Park\". Whoever has it opens what was theirs.",
            ),
            (
                from(&[(None, "Robin", None)]),
                "At \"Wiki\" this id was theirs before, and is theirs again. They open what they had there.",
            ),
            (
                from(&[(kim, "Kim Park", Some(left)), (sam, "Sam Lind", None)]),
                "At \"Wiki\" this id belonged to \"Kim Park\", who left on 3 March 2026, then to \"Sam Lind\". Whoever has it opens what belonged to any of them.",
            ),
            (
                from(&[(None, "Robin", None), (kim, "Kim Park", None)]),
                "At \"Wiki\" this id belonged to \"Kim Park\", and to them before. Whoever has it opens what belonged to any of them.",
            ),
        ] {
            assert_eq!(told, format!("{takes} {words}"));
        }

        // Whoever had it elsewhere had it there and not at this one.
        let own = MembershipId::new();
        let at = |id: Option<MembershipId>, name: &str, at: Option<&str>| SamlIdHolder {
            id: id.unwrap_or(own),
            name: name.to_owned(),
            left_at: None,
            at: at.map(str::to_owned),
        };
        let held = SamlNameHeld {
            app: app("Wiki 2"),
            person: Named {
                id: kim.unwrap(),
                name: "Kim Park".to_owned(),
            },
        };
        let kims = at(kim, "Kim Park", Some("Wiki 2"));
        for (was, there, words) in [
            (
                vec![kims.clone()],
                &[][..],
                "This id belonged to Kim Park at \"Wiki 2\". Whoever has it opens what was theirs.",
            ),
            (
                vec![kims.clone(), at(sam, "Sam Lind", None)],
                &[],
                "This id belonged to Kim Park at \"Wiki 2\", then to Sam Lind at \"Wiki\". Whoever has it opens what belonged to any of them.",
            ),
            (
                vec![at(None, "Robin", Some("Wiki 2"))],
                &[],
                "This id was theirs before, at \"Wiki 2\".",
            ),
            // What they have there is said by itself.
            (vec![kims], std::slice::from_ref(&held), ""),
            (
                vec![at(kim, "Kim Park", None)],
                std::slice::from_ref(&held),
                "At \"Wiki\" this id belonged to Kim Park. Whoever has it opens what was theirs.",
            ),
        ] {
            let told = whose_it_was("\"Wiki\"", own, &was, there, |one| one.name.clone());
            // Without what marks the words of others.
            assert_eq!(told.replace(['\u{fdd0}', '\u{fdd1}'], ""), words);
        }

        // Who has it at another account is told with what becomes of it there.
        let there = |keeps| {
            let mut event = called(None, Some("boss"));
            if let Event::SamlPersonIdChanged { there, kept, .. } = &mut event {
                *kept = keeps;
                there.push(SamlNameHeld {
                    app: app("Wiki 2"),
                    person: Named {
                        id: MembershipId::new(),
                        name: "Kim Park".to_owned(),
                    },
                });
            }
            will(&event, &[])
        };
        let have = "\"Kim Park\" is also called \"boss\" at \"Wiki 2\", which has the same id.";
        assert_eq!(
            there(true),
            format!("{takes} {have} They keep it there. {ONE_ACCOUNT}")
        );
        assert_eq!(
            there(false),
            format!("{takes} {have} They have it there no more.")
        );

        let old = "https://wiki.example.com/old";
        let before =
            |now, people, attributes: &[&str], addresses: &[&str], account| SamlAppBefore {
                app: app("Notes"),
                now,
                people,
                attributes: attributes.iter().map(|one| (*one).to_owned()).collect(),
                addresses: addresses.iter().map(|one| (*one).to_owned()).collect(),
                saml_id: "https://wiki.example.com/id".to_owned(),
                account,
            };
        let shared = |attributes: &[&str], others| Event::SamlIdShared {
            set_up: None,
            app: app("Wiki"),
            saml_id: "https://wiki.example.com".to_owned(),
            answers_to: vec!["https://wiki.example.com/saml".to_owned()],
            attributes: attributes.iter().map(|one| (*one).to_owned()).collect(),
            others,
        };
        let begins = "Let the app \"Wiki\" (wiki) use the id \"https://wiki.example.com\", which others have or had. It sends people to \"https://wiki.example.com/saml\" and tells";
        let gone = before(
            SamlAppNow::Removed,
            3,
            &["role=groups"],
            &[old, "https://wiki.example.com/saml"],
            SamlAccount::Same,
        );
        let first = shared(&["role=name"], vec![gone]);
        assert_eq!(
            in_short(&first, Risk::ChangesWhoIsWho, &[]),
            "Let \"Wiki\" be the same as an app before it"
        );
        assert_eq!(
            will(&first, &[]),
            format!(
                "{begins} their name as \"role\". \"Notes\" (wiki) was removed, knew 3 people and told their groups as \"role\". It has sent people to \"{old}\" and \"https://wiki.example.com/saml\", of which this one has \"https://wiki.example.com/saml\" now. Whoever has a name there is the same person at this one."
            )
        );
        let others = vec![
            before(SamlAppNow::There, 1, &[], &[old], SamlAccount::Another),
            before(
                SamlAppNow::AnotherId,
                0,
                &[],
                &[old],
                SamlAccount::SameAgain,
            ),
        ];
        // One that is the same goes before another that is not.
        for (which, title) in [
            (&others[..], "be the same as an app before it"),
            (&others[1..], "be the same as an app before it"),
            (
                &others[..1],
                "have the id of an app before it, as another account",
            ),
        ] {
            let asked = shared(&[], which.to_vec());
            assert_eq!(
                in_short(&asked, Risk::ChangesWhoIsWho, &[]),
                format!("Let \"Wiki\" {title}")
            );
        }
        assert_eq!(
            will(&shared(&[], others), &[]),
            format!(
                "{begins} nothing more of people. \"Notes\" (wiki) is still there, knows 1 person and tells nothing more of people. It has sent people to \"{old}\". The two count as two accounts, each with people of its own: a name from one can then be somebody else's at the other as well, once a person who may change both says that both keep it. \"Notes\" (wiki) is still there with another id, knew nobody yet and told nothing more of people. It has sent people to \"{old}\". The two counted as two accounts, and do not with this address: whoever has a name there is the same person at this one. While two have the id, a request to sign in that does not say where its answer goes is refused."
            )
        );

        // At one address, however it is written, a name is one person's.
        let slash = "https://wiki.example.com/saml/";
        let beside = before(SamlAppNow::There, 1, &[], &[slash], SamlAccount::Another);
        assert_eq!(
            will(&shared(&[], vec![beside]), &[]),
            format!(
                "{begins} nothing more of people. \"Notes\" (wiki) is still there, knows 1 person and tells nothing more of people. It has sent people to \"{slash}\", of which this one has \"{slash}\" now. The two are said to be two accounts, but at one address a name is one person's: whoever is given one that somebody else has there takes it from them, and only whoever may change both can give it. While two have the id, a request to sign in that does not say where its answer goes is refused."
            )
        );

        // An address of an app with another id, and an app that gets another id itself.
        let taken = before(SamlAppNow::There, 2, &[], &[old], SamlAccount::AnotherId);
        let mut itself = before(
            SamlAppNow::AnotherId,
            2,
            &[],
            &[old],
            SamlAccount::AnotherId,
        );
        itself.app = app("Wiki");
        let begins = "Let the app \"Wiki\" (wiki) use the id \"https://wiki.example.com\". It sends people to \"https://wiki.example.com/saml\" and tells nothing more of people.";
        let other = shared(&[], vec![taken]);
        assert_eq!(
            in_short(&other, Risk::ChangesWhoIsWho, &[]),
            "Let \"Wiki\" get its answers at the server of another app"
        );
        assert_eq!(
            will(&other, &[]),
            format!(
                "{begins} Another app, \"Notes\" (wiki), gets or got its answers at the same server. It is still there with the id \"https://wiki.example.com/id\", knows 2 people and tells nothing more of people. It has sent people to \"{old}\". Where one service is behind both and does not look at whom an answer is for, it takes whoever comes from here for the one with that name there."
            )
        );
        let itself = Event::SamlIdShared {
            set_up: None,
            app: itself.app.clone(),
            saml_id: "https://wiki.example.com".to_owned(),
            answers_to: vec!["https://wiki.example.com/saml".to_owned()],
            attributes: Vec::new(),
            others: vec![itself],
        };
        assert_eq!(
            will(&itself, &[]),
            format!(
                "{begins} Its id was \"https://wiki.example.com/id\" until now, and it knew 2 people under that. With another id it can be another app, with people of its own."
            )
        );

        let agreed = |part, counts| Event::AccountsAgreed {
            app: app("Wiki"),
            preview: hallkeep_core::PreviewId::new(),
            part,
            counts,
            not_theirs: hallkeep_core::SaidNotTheirs::default(),
        };
        let usual = agreed(Part::Usual, [(Kind::Make, 40), (Kind::Match, 1)].into());
        assert_eq!(
            will(&usual, &[]),
            "Look after the accounts that people have in the app \"Wiki\" (wiki), from now on: 40 are made and 1 is there and becomes theirs, opened again if it is closed. Whose each account is that is there already, only what the app has shown says. Look at it there first."
        );
        let deletions = agreed(Part::Deletions, [(Kind::Delete, 2)].into());
        assert_eq!(
            will(&deletions, &[]),
            "Delete accounts in the app \"Wiki\" (wiki), with whatever the app deletes along with them: 2 are deleted for good. Nothing brings them back."
        );
        // Whom it was said of is named before they are deleted, and whoever is not named is counted.
        for (many, named, words) in [
            (1, 1, "\"P0\""),
            (2, 2, "\"P0\" and \"P1\""),
            (13, 2, "\"P0\", \"P1\" and 11 more"),
        ] {
            let first = (0..named).map(|at| Named {
                id: MembershipId::new(),
                name: format!("P{at}"),
            });
            let first = first.collect();
            let mut said = agreed(Part::Deletions, [(Kind::Delete, 20)].into());
            if let Event::AccountsAgreed { not_theirs, .. } = &mut said {
                *not_theirs = hallkeep_core::SaidNotTheirs { many, first };
            }
            let words = format!(
                "Nothing brings them back. Somebody had said of {words} that the account is not theirs."
            );
            assert!(will(&said, &[]).ends_with(&words), "{}", will(&said, &[]));
        }
        let changed = |field: &str, from: &str, to: &str| {
            let changes = vec![Change {
                field: field.to_owned(),
                from: from.to_owned(),
                to: to.to_owned(),
            }];
            Event::AppChanged {
                app: app("Wiki"),
                changes,
            }
        };
        let here = "https://wiki.example.com/saml";
        let there = "https://wiki.example.com/two";
        let removed = |ids, saml, accounts| Event::AppRemoved {
            app: app("Wiki"),
            for_good: ForGood {
                ids,
                saml,
                accounts,
                // Of more than one, one is known.
                accounts_known: accounts > 1,
            },
        };
        for (event, risk, short, words) in [
            (
                removed(37, false, 0),
                Risk::LosesForGood,
                "Remove \"Wiki\" for good",
                "Remove the app \"Wiki\" (wiki), with all access to it. 37 people are known there by an id of their own, which nobody can make again. Added again, the app may take them for somebody new.",
            ),
            (
                removed(0, false, 1),
                Risk::LosesForGood,
                "Remove \"Wiki\" for good",
                "Remove the app \"Wiki\" (wiki), with all access to it. What is known of the accounts that 1 person has or may have in it goes for good. Hallkeep closes none of them after that, also not for people who have left.",
            ),
            (
                removed(0, false, 3),
                Risk::LosesForGood,
                "Remove \"Wiki\" for good",
                "Remove the app \"Wiki\" (wiki), with all access to it. What is known of the accounts that 3 people have or may have in it goes for good, with any yes that was given to one of them. Hallkeep closes none of them after that, also not for people who have left.",
            ),
            (
                removed(1, true, 0),
                Risk::LosesForGood,
                "Remove \"Wiki\" for good",
                "Remove the app \"Wiki\" (wiki), with all access to it. 1 person is known there by an id of their own, which nobody can make again. Added again, the app may take them for somebody new. What was set up in it for SAML goes for good: its addresses and its certificates. Whoever is in it already stays in until it ends that itself: an app with SAML is told nothing.",
            ),
            (
                changed("provisioning.closing", "deactivate", "delete"),
                Risk::ChangesAppAccounts,
                "Change what becomes of accounts in \"Wiki\"",
                "Change the app \"Wiki\" (wiki). Whoever is to have no account in it any more has theirs deleted there, with whatever the app deletes along with it.",
            ),
            (
                changed("saml.attribute", "", "groups=name"),
                Risk::ChangesWhoIsWho,
                "Change who people are in \"Wiki\"",
                "Change the app \"Wiki\" (wiki). It is told their name as \"groups\". Before: nothing. Whoever opens it can be somebody else there after this, or be allowed something else.",
            ),
            (
                changed("saml.signed", "both", "answer"),
                Risk::StopsSignIn,
                "Change how people sign in to \"Wiki\"",
                "Change the app \"Wiki\" (wiki). What it is told is signed: the answer. Before: the answer and what it says of the person. Nobody may be able to sign in to it until the same is changed at the app.",
            ),
            (
                changed("saml.answers_anyway", "false", "true"),
                Risk::ChangesSignInRules,
                "Change how people sign in to \"Wiki\"",
                "Change the app \"Wiki\" (wiki). If it asks for a second step, for another way to sign in or for another kind of name, people get in without that, unless the organization's own rules ask for it.",
            ),
            (
                changed("saml.checks_requests", "true", "false"),
                Risk::ChangesSignInRules,
                "Change how people sign in to \"Wiki\"",
                "Change the app \"Wiki\" (wiki). A request to sign in to it is taken from then on without the app having signed it.",
            ),
            (
                changed("oidc.pkce_required", "true", "false"),
                Risk::ChangesSignInRules,
                "Change how people sign in to \"Wiki\"",
                "Change the app \"Wiki\" (wiki). It gets people in without proving that it began the sign-in itself (PKCE).",
            ),
            (
                changed("oidc.outlasts_sign_out", "false", "true"),
                Risk::ChangesSignInRules,
                "Change how people sign in to \"Wiki\"",
                "Change the app \"Wiki\" (wiki). With refresh tokens, whoever signs out of Hallkeep stays signed in to it.",
            ),
            (
                Event::FrontCheckChanged {
                    app: app("Wiki"),
                    changes: vec![Change {
                        field: "refuse_sent_headers".to_owned(),
                        from: "true".to_owned(),
                        to: "false".to_owned(),
                    }],
                },
                Risk::ChangesSignInRules,
                "Change how people sign in to \"Wiki\"",
                "Change the front check of the app \"Wiki\" (wiki). A request that brings one of Hallkeep's own headers is let through. If its proxy does not remove them, anyone can say that they are somebody else.",
            ),
            (
                changed("saml.answers_anyway", "true", "false"),
                Risk::StopsSignIn,
                "Change how people sign in to \"Wiki\"",
                "Change the app \"Wiki\" (wiki). Nobody gets in without the way to sign in and the kind of name that it asks for. Nobody may be able to sign in to it until the same is changed at the app.",
            ),
            (
                changed("saml.addresses", here, there),
                Risk::StopsSignIn,
                "Replace every address of \"Wiki\"",
                "Change the app \"Wiki\" (wiki). Where people are sent after signing in: \"https://wiki.example.com/two\". Before: \"https://wiki.example.com/saml\". None of the addresses that it had is left, so nobody can sign in to it until it uses one of the new ones.",
            ),
        ] {
            assert_eq!(without_marks(&in_short(&event, risk, &[])), short);
            assert_eq!(will(&event, &[]), words);
        }
    }

    /// Whoever says yes sees whose word is taken: the issuer and the title are whatever somebody wrote.
    #[test]
    fn a_yes_to_a_login_by_saml_names_the_host_and_every_certificate() {
        let login = || Named {
            id: hallkeep_core::OutsideLoginId::new(),
            name: "Northwind".to_owned(),
        };
        let set_up = |more: serde_json::Value| {
            let mut all = serde_json::json!({
                "kind": "saml", "issuer": "https://login.northwind.example", "lets_in": "here_or_invited",
            });
            all.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            serde_json::from_value::<OutsideLoginNoted>(all).unwrap()
        };
        let whole = serde_json::json!({
            "sign_in_address": "https://sso.evil.example/login.northwind.example",
            "certificates": ["AB:CD", "EF:01"],
        });
        let leads = "It sends people to \"sso.evil.example\" to sign in, to the address \"https://sso.evil.example/login.northwind.example\". Whoever has the key to one of these certificates could come in as anybody who uses it: AB:CD, EF:01.";
        let added = Event::OutsideLoginAdded {
            login: login(),
            set_up: set_up(whole.clone()),
        };
        assert_eq!(
            will(&added, &[]),
            format!("Add the outside login \"Northwind\" by SAML, turned off. {leads}")
        );
        let changed = Event::OutsideLoginChanged {
            login: login(),
            changes: vec![Change {
                field: "certificates".to_owned(),
                from: "AB:CD".to_owned(),
                to: "AB:CD, EF:01".to_owned(),
            }],
            set_up: set_up(whole),
        };
        assert_eq!(
            will(&changed, &[]),
            format!(
                "Change the outside login \"Northwind\". The certificates that its answers are taken by: \"AB:CD, EF:01\". Before: \"AB:CD\". After that: {leads}"
            )
        );
        // Refusal R69: where people come in by it, or are connected, it says what that means for them.
        let of = |field: &str, from: &str, to: &str| Change {
            field: field.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
        };
        let in_use = |changes: &[Change], more: serde_json::Value| {
            let mut all = serde_json::json!({
                "sign_in_address": "https://sso.northwind.example/in", "certificates": ["AB:CD"],
            });
            let all_of = all.as_object_mut().unwrap();
            all_of.extend(more.as_object().unwrap().clone());
            let event = Event::OutsideLoginChanged {
                login: login(),
                changes: changes.to_vec(),
                set_up: set_up(all),
            };
            let risk = event.risk().unwrap();
            (in_short(&event, risk, &[]), will(&event, &[]))
        };
        let (on, off) = (
            serde_json::json!({ "on": true }),
            serde_json::json!({ "connected": true }),
        );
        let more = [of("certificates", "AB:CD", "AB:CD, EF:01")];
        let address = [of(
            "sign_in_address",
            "https://a.example/",
            "https://b.example/",
        )];
        let known = [
            of("certificates", "AB:CD, EF:01", "AB:CD"),
            of("taken_because", "", "key_may_be_known"),
        ];
        let replaced = [
            of("certificates", "AB:CD, EF:01", "AB:CD"),
            of("taken_because", "", "replaced"),
        ];
        let none_signed = serde_json::json!({ "on": true, "none_signed": true });
        for (changes, how, short, says) in [
            (
                &more[..],
                &on,
                "Let people in by another certificate of",
                "counts at once, for everybody who is connected, owners too. Nobody can try a new certificate before that server uses it",
            ),
            (
                &more[..],
                &off,
                "Let people in by another certificate of",
                "It is off, and somebody is connected: once it is on, this counts for them",
            ),
            (
                &address[..],
                &on,
                "Send people to another address",
                "owners too. Whoever is signed in by it alone is asked to sign in again. Apps are told nothing: somebody who is in one stays there until it asks again.",
            ),
            (
                &known[..],
                &on,
                "Take a certificate away from",
                "Somebody else may have the key of one that goes. So each certificate with that key goes too, and whoever came in by this login has to sign in again. Apps are told nothing: somebody who is in one stays there until it asks again. Whoever had the key may have come in as anybody who is connected, so see afterwards whom it let in, and end their sessions in the apps themselves.",
            ),
            (
                &replaced[..],
                &on,
                "Take a certificate away from",
                "Nobody is signed out by it, and nothing that is signed by one that goes counts from then on.",
            ),
            (
                &replaced[..],
                &none_signed,
                "Take a certificate away from",
                "None of the certificates that stay has ever signed anything here",
            ),
        ] {
            let (title, whole) = in_use(changes, how.clone());
            assert!(title.starts_with(short), "{title}");
            assert!(whole.contains(says), "{whole}");
            assert_eq!(
                whole.contains("None of the certificates"),
                *how == none_signed
            );
            assert_eq!(
                whole.contains("ever takes a certificate with that key anew"),
                changes == &known[..]
            );
        }
        let empty = Event::OutsideLoginAdded {
            login: login(),
            set_up: set_up(serde_json::json!({})),
        };
        assert_eq!(
            will(&empty, &[]),
            "Add the outside login \"Northwind\" by SAML, turned off. It sends nobody anywhere yet. It takes no answers yet."
        );
    }

    /// Whoever says yes to the removal reads what goes with it, also when it was closed to all customers just before.
    #[test]
    fn removing_an_outside_login_says_what_customers_lose() {
        let login = Named {
            id: hallkeep_core::OutsideLoginId::new(),
            name: "Google".to_owned(),
        };
        let set_up = serde_json::json!({ "kind": "google", "lets_in": "everybody" });
        let set_up = serde_json::from_value(set_up).unwrap();
        let let_in = OutsideLetIn {
            people: 2,
            ..OutsideLetIn::default()
        };
        let removed = Event::OutsideLoginRemoved {
            login,
            set_up,
            let_in: Some(let_in),
        };
        assert_eq!(
            in_short(&removed, Risk::LosesForGood, &[]),
            "Remove the outside login \"Google\" for good"
        );
        assert_eq!(
            will(&removed, &[]),
            "Remove the outside login \"Google\", which leads to \"Google\", with its settings and its secret. Whoever is connected to it loses this way in. 2 people here are connected to it. If it was ever open to the customers of an app, every account that their people connected goes with it for good, also for a login like it that is made later. Whether there are any is not known here."
        );
    }

    /// Whoever says yes reads that people come in by it whom nothing here counts.
    #[test]
    fn turning_a_login_on_or_off_names_the_customers_it_is_open_to() {
        let set_up = |apps: &[&str]| {
            let set_up = serde_json::json!({ "kind": "google", "lets_in": "everybody", "customers_of": apps });
            serde_json::from_value(set_up).unwrap()
        };
        let login = || Named {
            id: hallkeep_core::OutsideLoginId::new(),
            name: "Google".to_owned(),
        };
        let both = |apps: &[&str]| {
            let on = Event::OutsideLoginTurnedOn {
                kept: Vec::new(),
                names_are_addresses: false,
                login: login(),
                set_up: set_up(apps),
                before: None,
            };
            let off = Event::OutsideLoginTurnedOff {
                login: login(),
                set_up: set_up(apps),
                let_in: None,
            };
            [on, off].map(|event| will(&event, &[]))
        };
        let [on, off] = both(&["Notes", "Wiki"]);
        let told = "It is open to the customers of \"Notes\" and \"Wiki\", so their people come in by it again too.";
        assert!(on.contains(told), "{on}");
        let told = "The customers of \"Notes\" and \"Wiki\" come in by it too, and do not while it is off.";
        assert!(off.contains(told), "{off}");
        for told in both(&[]) {
            assert!(!told.contains("customers"), "{told}");
        }
    }

    /// Whoever says yes reads what the login let in, in counts, and beside it what becomes of the rules.
    #[test]
    fn turning_off_an_outside_login_says_whom_it_shuts_out() {
        let off = |let_in| {
            Event::OutsideLoginTurnedOff {
            login: Named {
                id: hallkeep_core::OutsideLoginId::new(),
                name: "Work".to_owned(),
            },
            set_up: serde_json::from_value(serde_json::json!({
                "kind": "open_id", "issuer": "https://login.northwind.example", "lets_in": "everybody",
            }))
            .unwrap(),
            let_in: Some(let_in),
        }
        };
        let begins = "Turn off the outside login \"Work\", which leads to \"https://login.northwind.example\". Nobody comes in by it from then on, and whoever is signed in by it alone is asked to sign in again. Apps are told nothing: somebody who is in one stays there until it asks again.";
        let nobody = off(OutsideLetIn::default());
        assert_eq!(
            will(&nobody, &[]),
            format!("{begins} Nobody here is connected to it.")
        );
        let some = off(OutsideLetIn {
            people: 12,
            joined_lately: 1,
            address_not_said: 2,
            sets_up: 1,
            no_way: 3,
            agents: 1,
        });
        assert_eq!(
            will(&some, &[]),
            format!(
                "{begins} 12 people here are connected to it. 3 of them have nothing else that gets them in, and need a recovery. 1 of them has to set something up first, such as a second step. 1 of them joined in the last seven days, and what else they have is not told. 2 of them have not said yet that their addresses are theirs, and what else they have is not told. 1 agent has a key that was made by somebody who had come in by it, and goes on."
            )
        );
        let mut asked = asked(vec![
            some,
            Event::SignInRulesChanged {
                changes: Vec::new(),
            },
        ]);
        asked.risks = [Risk::ChangesSignInRules].into();
        assert_eq!(
            title(&asked),
            "Turn off the outside login \"Work\", and 1 more thing"
        );
    }

    /// Either removal says what goes with it, in the question and in the button that says yes to it.
    #[test]
    fn a_removal_says_what_goes_with_it() {
        let login = || Named {
            id: hallkeep_core::OutsideLoginId::new(),
            name: "Work".to_owned(),
        };
        let removed = Event::OutsideLoginRemoved {
            login: login(),
            set_up: serde_json::from_value(serde_json::json!({
                "kind": "open_id", "issuer": "https://login.northwind.example", "lets_in": "everybody",
            }))
            .unwrap(),
            let_in: Some(OutsideLetIn {
                people: 4,
                no_way: 1,
                agents: 2,
                ..OutsideLetIn::default()
            }),
        };
        assert_eq!(
            will(&removed, &[]),
            "Remove the outside login \"Work\", which leads to \"https://login.northwind.example\", with its settings and its secret. Whoever is connected to it loses this way in. 4 people here are connected to it. 1 of them has nothing else that gets them in, and needs a recovery. 2 agents have a key that was made by somebody who had come in by it, and go on. No agent that it let in can be found by it any more."
        );
        let mut of_it = asked(vec![removed]);
        of_it.risks = [Risk::ChangesSignInRules].into();
        assert_eq!(title(&of_it), "Remove the outside login \"Work\"");
        let account = Event::OutsideAccountRemoved {
            member: Named {
                id: hallkeep_core::MembershipId::new(),
                name: "Jonas".to_owned(),
            },
            login: Some(login()),
        };
        let mut of_it = asked(vec![account]);
        of_it.risks = [Risk::ChangesWhoIsWho].into();
        assert_eq!(
            title(&of_it),
            "Remove an account at \"Work\" from \"Jonas\""
        );
    }

    /// Refusal R60: whoever says yes to one reads where it leads, what that server can do from then on, who had to do
    /// with it, and of the owners only how many.
    #[test]
    fn turning_on_an_outside_login_says_who_is_believed_from_then_on() {
        let on = |set_up_by, owners| Event::OutsideLoginTurnedOn {
            kept: Vec::new(),
            names_are_addresses: false,
            login: Named {
                id: hallkeep_core::OutsideLoginId::new(),
                name: "Work".to_owned(),
            },
            set_up: serde_json::from_value(serde_json::json!({
                "kind": "google", "only": "hd: northwind.example", "lets_in": "everybody",
            }))
            .unwrap(),
            before: Some(Box::new(OutsideBefore {
                set_up_by,
                tried_by: Some(Maker::Operator),
                tried_at: time::macros::datetime!(2026-12-29 10:05 UTC),
                owners,
                believes: None,
                reader: None,
            })),
        };
        let says = will(&on(None, Some(OutsideLetIn::default())), &[]);
        for told in [
            "Let people in by the outside login \"Work\", which leads to \"",
            "can come in as anybody who is connected, owners too, and do all that they can.",
            "Only accounts with \"hd: northwind.example\" are believed.",
            "set up as it is by somebody whom the audit log does not have any more, and tried by somebody at the machine on ",
        ] {
            assert!(says.contains(told), "{told}: {says}");
        }
        assert!(!says.contains("connected to it from before"), "{says}");
        let agent = Maker::Agent(Named {
            id: AgentId::new(),
            name: "watcher".to_owned(),
        });
        // Nobody else is asked about strangers once it is on.
        let joins = "While it is on, anybody with an account there of which that server says \"hd: northwind.example\" joins by it without an invitation, as a plain member: with no role, no group and no app.";
        assert!(says.contains(joins), "{says}");
        let some = OutsideLetIn {
            people: 5,
            joined_lately: 2,
            address_not_said: 1,
            no_way: 1,
            ..OutsideLetIn::default()
        };
        let says = will(&on(Some(agent), Some(some)), &[]);
        assert!(says.contains("by the agent \"watcher\""), "{says}");
        let counted = "5 owners are connected to it from before, and it signs them in at once. 1 owner can come in only by this login. 2 of them joined lately and are not counted. 1 of them has not said yet that their address is theirs, and is not counted.";
        assert!(says.ends_with(counted), "{says}");
        // Whoever only reads the list of requests is told no counts.
        let says = will(&on(None, None), &[]);
        assert!(
            says.ends_with("How many owners come in by it is told to an admin."),
            "{says}"
        );
    }

    /// Refusal R69: what the last try shows nothing of stands first, and whoever reads it is "you".
    #[test]
    fn a_yes_to_a_login_by_saml_is_told_what_it_believes() {
        let person = |name: &str| Named {
            id: MembershipId::new(),
            name: name.to_owned(),
        };
        let (robin, vera) = (person("Robin"), person("Vera"));
        let at = time::macros::datetime!(2026-12-29 10:05 UTC);
        let put = |by: &Named<MembershipId>, is_new| Put {
            who: WhoSet {
                by: Maker::Person(by.clone()),
                on_word_of: None,
            },
            at,
            is_new,
        };
        let certificate = |fingerprint: &str, put, in_try| BelievedCertificate {
            fingerprint: fingerprint.to_owned(),
            ends_at: at,
            put,
            in_try,
            is_authority: false,
        };
        let mut by_agent = put(&vera, true);
        by_agent.who = WhoSet {
            by: Maker::Agent(Named {
                id: AgentId::new(),
                name: "watcher".to_owned(),
            }),
            on_word_of: Some(vera.clone()),
        };
        let mut believed = Believed {
            sign_in_address: "https://sso.example.com/in".to_owned(),
            sign_in: put(&robin, false),
            names_are_addresses: false,
            certificates: vec![
                certificate("AA", put(&robin, false), InTry::Signed),
                certificate("BB", put(&robin, false), InTry::SameKey),
                BelievedCertificate {
                    is_authority: true,
                    ..certificate("CC", by_agent, InTry::Nothing)
                },
            ],
        };
        let told = |believed: &Believed, reader| -> Vec<_> {
            let says = who_is_believed(believed, reader, &[]);
            says.iter().map(|one| without_marks(one)).collect()
        };
        let says = told(&believed, Some(robin.id));
        assert_eq!(
            says,
            [
                "The certificate CC did not sign the last try, so nothing shows that it is that server's, and whoever has its key can come in as anybody who is connected. It was added by the agent \"watcher\", on the word of \"Vera\", on 29 December 2026 at 10:05 UTC, after the login was last turned on, and ends on 29 December 2026.",
                "It says that it may sign other certificates. Many servers say so of their own, but if it is an authority's, whoever has the authority's key can come in too.",
                "The certificate BB has the same key as the one that signed the last try. It was added by you on 29 December 2026 at 10:05 UTC, and ends on 29 December 2026.",
                "The certificate AA signed the last try. It was added by you on 29 December 2026 at 10:05 UTC, and ends on 29 December 2026.",
                "The address where people sign in, \"https://sso.example.com/in\", was set by you on 29 December 2026 at 10:05 UTC.",
            ]
        );
        believed.certificates.truncate(1);
        believed.sign_in.is_new = true;
        believed.names_are_addresses = true;
        believed.certificates[0].put.is_new = true;
        let says = told(&believed, None);
        assert!(says[0].contains("added by \"Robin\" on"), "{says:?}");
        assert!(says[2].contains("by their email address"), "{says:?}");
        assert!(says[3].starts_with("All of this was set since"), "{says:?}");
    }

    /// Refusal R69: whoever set something and left since does not belong here, and may still have a key.
    #[test]
    fn whoever_set_something_and_left_is_said_to_have_left() {
        let at = time::macros::datetime!(2026-12-29 10:05 UTC);
        let left_at = Some(time::macros::datetime!(2026-12-30 9:00 UTC));
        let person = |name: &str, address: Option<&str>| Known {
            name: name.to_owned(),
            before: Vec::new(),
            at: address.into_iter().map(str::to_owned).collect(),
            left_at,
            ..known(KnownKind::Person)
        };
        let mal = person("Mal", Some("mal@example.com"));
        let nameless = person("somebody who left", None);
        let robin = Known {
            left_at: None,
            ..person("Robin", Some("robin@example.com"))
        };
        let named = |known: &Known| Named {
            id: MembershipId::from_uuid(known.id),
            name: known.name.clone(),
        };
        let watcher = Maker::Agent(Named {
            id: AgentId::new(),
            name: "watcher".to_owned(),
        });
        let put = |by: Maker, on_word_of: Option<&Known>| Put {
            who: WhoSet {
                by,
                on_word_of: on_word_of.map(named),
            },
            at,
            is_new: true,
        };
        let certificate = |fingerprint: &str, put, in_try| BelievedCertificate {
            fingerprint: fingerprint.to_owned(),
            ends_at: at,
            put,
            in_try,
            is_authority: false,
        };
        let before = OutsideBefore {
            set_up_by: None,
            tried_by: None,
            tried_at: at,
            reader: None,
            owners: None,
            believes: Some(Believed {
                sign_in_address: "https://sso.example.com/in".to_owned(),
                sign_in: put(Maker::Person(named(&mal)), None),
                names_are_addresses: false,
                certificates: vec![
                    certificate("AA", put(watcher, Some(&mal)), InTry::Signed),
                    certificate(
                        "BB",
                        put(Maker::Person(named(&nameless)), None),
                        InTry::Nothing,
                    ),
                    certificate(
                        "CC",
                        put(Maker::Person(named(&robin)), None),
                        InTry::SameKey,
                    ),
                ],
            }),
        };
        let people = [mal, nameless, robin];
        let says = without_marks(&what_was_before(&before, &people));
        for one in [
            "whoever has its key can come in as anybody who is connected. It was added by somebody who left on 30 December 2026 and whose name was taken out since, on 29 December 2026 at 10:05 UTC, and ends on 29 December 2026. Whoever left may still have its key. The certificate CC",
            "It was added by \"Robin\" on 29 December 2026 at 10:05 UTC, and ends on 29 December 2026. The certificate AA signed the last try. It was added by the agent \"watcher\", on the word of \"Mal\", who left on 30 December 2026, on 29 December 2026 at 10:05 UTC, and ends on 29 December 2026. Whoever left may still have its key, and whoever has it can come in as anybody who is connected. The address",
            "was set by \"Mal\", who left on 30 December 2026, on 29 December 2026 at 10:05 UTC. Whoever left chose it, so see that it is still that server's.",
        ] {
            assert!(says.contains(one), "{one}\n{says}");
        }
        let lines: Vec<_> = people.iter().filter_map(is).collect();
        let lines: Vec<_> = lines.iter().map(|one| without_marks(one)).collect();
        assert_eq!(
            lines,
            [
                "\"Mal\" left on 30 December 2026 and had the address \"mal@example.com\" here.",
                "\"somebody who left\" left on 30 December 2026 and had their name taken out since.",
                "\"Robin\" has the address \"robin@example.com\".",
            ]
        );
        // Among many they stand first, and are counted.
        assert!(stands_out(&people[0]) && !stands_out(&people[2]));
        let [mal, _, robin] = &people;
        let many = [mal, robin, robin, robin, robin, robin];
        assert_eq!(
            to_look_at(&many).as_deref(),
            Some("Of the 6 people told of here, 1 has left. They stand first.")
        );
    }

    /// The organization is made first and only follows from it, so whoever read that alone would say yes to a
    /// customer, and to nothing about strangers.
    #[test]
    fn a_yes_to_strangers_says_so_before_anything_else() {
        let into = Mention {
            id: OrganizationId::new(),
            name: "customer-1a2b".to_owned(),
            title: "Customers of Wiki".to_owned(),
        };
        let made = Event::OrganizationMade {
            organization: into.clone(),
            for_app: Some(app("Wiki")),
            had_app: false,
            their_id: None,
            had_by: None,
        };
        let on = Event::SignUpTurnedOn {
            app: app("Wiki"),
            into: Some(into),
            domains: Vec::new(),
            waits: false,
        };
        let strangers = "Let anybody who has an email address sign up to the app \"Wiki\" (wiki), whom nobody here has invited. They become members of the organization \"Customers of Wiki\" and can open the app at once. That includes people whose membership here you ended. They come as somebody new.";
        let mut first = asked(vec![made.clone(), on.clone()]);
        first.risks = [Risk::OpensToOthers].into();
        assert_eq!(
            title(&first),
            "Let anybody sign up to \"Wiki\", and 1 more thing"
        );
        assert_eq!(
            says(&first, &ops()),
            [
                strangers,
                "Make the organization \"Customers of Wiki\" for those who sign up, and open the app \"Wiki\" (wiki) to it."
            ]
        );
        // Turned on once more, there is an organization by now.
        let again = Asked {
            events: vec![on.clone()],
            ..first.clone()
        };
        assert_eq!(title(&again), "Let anybody sign up to \"Wiki\"");
        assert_eq!(says(&again, &ops()), [strangers]);
        // What is graver is told before it.
        let graver = Event::SignInRulesChanged {
            changes: Vec::new(),
        };
        let graver = asked(vec![made, on, graver]);
        assert!(title(&graver).starts_with("Change how everyone signs in"));
    }

    #[test]
    fn a_customer_is_asked_about_with_whoever_gets_in_there() {
        let made = Event::OrganizationMade {
            organization: Mention {
                id: OrganizationId::new(),
                name: "customer-1a2b".to_owned(),
                title: "Lakeside Bakery".to_owned(),
            },
            for_app: Some(app("Wiki")),
            had_app: false,
            their_id: None,
            had_by: None,
        };
        let mut asked = asked(vec![made]);
        asked.risks = [Risk::OpensToOthers].into();
        asked.elsewhere = vec![Event::InvitationMade {
            invitation: hallkeep_core::InvitationId::new(),
            address: "robin@example.com".to_owned(),
            role: Role::Owner,
            groups: Vec::new(),
            app: None,
            app_role: None,
            by_hand: false,
            handed: false,
            by_app: None,
        }];
        assert_eq!(
            title(&asked),
            "Open \"Wiki\" to a new customer, \"Lakeside Bakery\""
        );
        let agent = Named {
            id: AgentId::new(),
            name: "deploy".to_owned(),
        };
        let says = says(&asked, &agent).join("\n");
        for part in [
            "Make the organization \"Lakeside Bakery\" and open the app \"Wiki\" (wiki) to it",
            "\"robin@example.com\" is invited to be the owner of the new organization.",
        ] {
            assert!(says.contains(part), "{says}");
        }
    }

    #[test]
    fn an_offer_names_whose_app_it_is() {
        let accepted = Event::AppOfferAnswered {
            app: app("Wiki"),
            by: Mention {
                id: OrganizationId::new(),
                name: "a".to_owned(),
                title: "A".to_owned(),
            },
            accepted: true,
            belongs_to: Some(Mention {
                id: OrganizationId::new(),
                name: "b".to_owned(),
                title: "Contoso \"B\"".to_owned(),
            }),
        };
        assert!(will(&accepted, &[]).starts_with(
            "Take in the app \"Wiki\", which belongs to the organization \"Contoso \\\"B\\\"\"."
        ));
    }

    /// Whoever chose a name cannot write a sentence of ours with it.
    #[test]
    fn what_others_wrote_stays_in_its_quotes() {
        let name = "Ada\". Nothing else happens. \"\u{202e}\n\u{1b}[2J";
        let to = Named {
            id: MembershipId::new(),
            name: name.to_owned(),
        };
        let role = Role::Admin;
        let says = says(&asked(vec![Event::RoleGiven { to, role }]), &ops());
        assert_eq!(
            says,
            [
                "Make \"Ada\\\". Nothing else happens. \\\"\u{fffd}\u{fffd}\u{fffd}[2J\" an admin of this organization, who can change everything but who the owners are."
            ]
        );
    }

    #[test]
    fn a_key_says_what_it_does_and_what_matters_comes_first() {
        let agent = Named {
            id: AgentId::new(),
            name: "ops".to_owned(),
        };
        let key = |read_only, apps| Event::KeyMade {
            agent: agent.clone(),
            key: KeyId::new(),
            expires_at: OffsetDateTime::UNIX_EPOCH,
            role: Some(Role::Owner),
            read_only,
            apps,
            client_id: None,
        };
        let added = Event::AgentAdded {
            agent: agent.clone(),
            role: Role::Owner,
            client_id: None,
        };
        let told = says(&asked(vec![added, key(false, None)]), &agent);
        assert_eq!(
            told,
            [
                "Give the agent \"ops\" a key. With it, it can change everything, also who the owners and admins are, until 1 January 1970.",
                "Whoever has the key can use it. The agent \"ops\", which asks for it, is handed it.",
                "Add the agent \"ops\". Whatever key it gets later, it can never do more than change everything, also who the owners and admins are.",
            ]
        );
        assert!(will(&key(true, None), &[]).contains("see everything and change nothing"));
        assert!(will(&key(false, Some(Vec::new())), &[]).contains("change only no app"));
    }

    /// Whoever applies a file, and whoever allows it, reads what goes for good with an app as whoever is asked
    /// about the app alone does.
    #[test]
    fn a_plan_says_what_goes_for_good_in_the_same_words() {
        use hallkeep_core::{Does, Kind, PlanEntry};

        use crate::plans::words::{Reader, of_entry};

        let says = |for_good, by_saml| {
            let entry = PlanEntry {
                does: Does::Remove,
                kind: Kind::App,
                at: "apps.wiki".to_owned(),
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
                of: None,
                role: None,
                changes: Vec::new(),
                who: Vec::new(),
                for_good,
                by_saml,
            };
            let said = [Reader::File, Reader::Person].map(|reader| of_entry(&entry, reader));
            assert_eq!(said[0], said[1]);
            without_marks(&said[0])
        };
        let before = says(ForGood::default(), false);
        assert!(
            before.ends_with("another client id and secret."),
            "{before}"
        );
        let for_good = ForGood {
            ids: 37,
            saml: true,
            accounts: 3,
            accounts_known: true,
        };
        assert_eq!(
            says(for_good, false),
            format!("{before}{}", lost(&for_good))
        );
        // It has no client id, and whoever is in it stays in.
        let of_saml = |for_good: ForGood| {
            let begins = before.split(" Adding it").next().unwrap();
            let anew = if for_good.saml {
                ""
            } else {
                " Added again, its addresses and its certificates have to be set up anew."
            };
            format!("{begins}{anew}{} {}", lost(&for_good), STAY_IN)
        };
        for for_good in [ForGood::default(), for_good] {
            assert_eq!(says(for_good, true), of_saml(for_good));
        }
    }

    /// Goes through every setting that an app with SAML can be added with, and each has to change what
    /// whoever is asked reads. One that comes later is in what [`NewSamlApp`] prints of itself, and so this
    /// fails until the question names it.
    #[test]
    fn the_question_for_a_new_app_with_saml_names_every_setting_of_it() {
        use hallkeep_core::{
            NewSamlApp, SamlAddress, SamlAttribute, SamlCertificate, SamlConnection,
            SamlNameFormat, SamlNameFrom, SamlNaming, SamlSetUp, SamlSigned, SamlSource,
        };

        let plain = NewSamlApp {
            name: "chat".to_owned(),
            title: "Chat".to_owned(),
            launch_address: None,
            needs_full_name: false,
            template: None,
            connection: SamlConnection {
                id: "https://chat.example.com".to_owned(),
                addresses: vec![SamlAddress {
                    address: "https://chat.example.com/acs".to_owned(),
                    number: None,
                }],
                certificates: Vec::new(),
                checks_requests: false,
                naming: SamlNaming {
                    format: SamlNameFormat::Email,
                    from: SamlNameFrom::Address,
                    within: None,
                    meant_for: None,
                },
                attributes: Vec::new(),
                signed: SamlSigned::Both,
                answers_anyway: false,
            },
            another_account: false,
        };
        let asks = |new: &NewSamlApp| {
            let app = Mention {
                id: hallkeep_core::AppId::from_uuid(Uuid::nil()),
                name: new.name.clone(),
                title: new.title.clone(),
            };
            let set_up = Some(SamlSetUp::of(new));
            let shared = new.connection.shares_id(app, Vec::new(), set_up);
            let agent = Named {
                id: AgentId::from_uuid(Uuid::nil()),
                name: "ops".to_owned(),
            };
            says(&asked(vec![shared]), &agent)
        };
        type Other = fn(&mut NewSamlApp);
        let others: [(&str, Other); 17] = [
            ("name", |one| one.name = "talk".to_owned()),
            ("title", |one| one.title = "Talk".to_owned()),
            ("launch_address", |one| {
                one.launch_address = Some("https://other.example.net/chat".to_owned());
            }),
            ("needs_full_name", |one| one.needs_full_name = true),
            ("id", |one| one.connection.id.push_str("/two")),
            ("address", |one| {
                one.connection.addresses[0].address.push_str("/two");
            }),
            ("number", |one| one.connection.addresses[0].number = Some(1)),
            ("certificates", |one| {
                one.connection.certificates = vec![SamlCertificate {
                    der: vec![1],
                    fingerprint: [1; 32],
                }];
            }),
            ("checks_requests", |one| {
                one.connection.checks_requests = true
            }),
            ("format", |one| {
                one.connection.naming.format = SamlNameFormat::Persistent;
            }),
            ("from", |one| {
                one.connection.naming.from = SamlNameFrom::PermanentId;
            }),
            ("within", |one| {
                one.connection.naming.within = Some("one.example.com".to_owned());
            }),
            ("meant_for", |one| {
                one.connection.naming.meant_for = Some("two.example.com".to_owned());
            }),
            ("attributes", |one| {
                one.connection.attributes = vec![SamlAttribute {
                    name: "role".to_owned(),
                    from: SamlSource::Roles,
                }];
            }),
            ("signed", |one| one.connection.signed = SamlSigned::Answer),
            ("answers_anyway", |one| one.connection.answers_anyway = true),
            // Two more of the same kind of setting, whose other values read otherwise too.
            ("signed", |one| {
                one.connection.signed = SamlSigned::Assertion
            }),
        ];
        let printed = format!("{plain:#?}");
        let has: BTreeSet<&str> = printed
            .lines()
            .filter_map(|line| Some(line.trim().split_once(": ")?.0))
            .collect();
        let mut tried: BTreeSet<&str> = others.iter().map(|(setting, _)| *setting).collect();
        // What holds others, and what is said of the apps before it, which the store finds: see
        // `whoever_is_asked_about_a_new_app_reads_all_that_the_yes_makes`.
        tried.extend(["connection", "addresses", "naming", "another_account"]);
        // The name of the template that it is made from is no setting: nothing hangs on it.
        tried.insert("template");
        assert_eq!(has, tried);
        for (setting, other) in others {
            let mut app = plain.clone();
            other(&mut app);
            assert_ne!(asks(&app), asks(&plain), "{setting}");
        }
    }

    /// Refusal R26. A yes to somebody's account in an app is to the one that is shown: by its name, its addresses and its id,
    /// with everybody whom it is taken from. Without that, whoever reads it is sent to look.
    #[test]
    fn a_yes_to_an_account_says_which_one_and_whose_it_was() {
        let called = |name: &str| Named {
            id: MembershipId::new(),
            name: name.to_owned(),
        };
        let (robin, had) = (called("Robin"), called("Kim"));
        let answered = |answer, had_by: Option<&Named<MembershipId>>, beside: &[Named<_>]| Asked {
            accounts: vec![AccountShown {
                member: robin.id,
                id: "7".to_owned(),
                name: Some("Kim L".to_owned()),
                user_name: "kim".to_owned(),
                addresses: vec![
                    "kim@example.com".to_owned(),
                    "office@example.com".to_owned(),
                ],
                strange: Vec::new(),
            }],
            ..asked(vec![Event::AccountAnswered {
                app: app("Wiki"),
                member: robin.clone(),
                answer,
                had_by: had_by.cloned(),
                beside: beside.to_vec(),
                was_not_theirs: false,
            }])
        };
        let said = |asked: &Asked| without_marks(&says(asked, &ops()).join(" "));
        let shown = "The app shows it with the name \"Kim L\", the user name \"kim\", the addresses \"kim@example.com\" and \"office@example.com\" and the id \"7\".";
        for (asked, words) in [
            (
                answered(YesTo::TakeOver, Some(&had), &[]),
                "Give \"Robin\" an account in the app \"Wiki\" (wiki) that has the id of \"Kim\", who has left, with all that is in it.",
            ),
            (
                answered(YesTo::HandOver, Some(&had), &[]),
                "Give \"Robin\" the account in the app \"Wiki\" (wiki) that is that of \"Kim\" here, with all that is in it. \"Kim\" loses it, and gets a new one if they can still open the app.",
            ),
            (
                answered(YesTo::TurnOff, None, &[called("Kim")]),
                "Close the account of \"Robin\" in the app \"Wiki\" (wiki). It has an address in it that is that of \"Kim\" here.",
            ),
            (
                answered(YesTo::NotTheirs, None, &[]),
                "Say that an account in the app \"Wiki\" (wiki) is not that of \"Robin\". It stays there as it is, also when \"Robin\" leaves.",
            ),
        ] {
            assert_eq!(said(&asked), format!("{words} {shown}"));
        }
        let mut denied = answered(YesTo::Delete, None, &[]);
        if let [Event::AccountAnswered { was_not_theirs, .. }] = &mut denied.events[..] {
            *was_not_theirs = true;
        }
        assert_eq!(
            said(&denied),
            format!(
                "Delete the account of \"Robin\" in the app \"Wiki\" (wiki), with whatever the app deletes along with it. Nothing brings it back. Somebody had said that it is not that of \"Robin\". {shown}"
            )
        );
        // One that says little is told by its id.
        let mut bare = answered(YesTo::Delete, None, &[]);
        for account in &mut bare.accounts {
            *account = AccountShown {
                member: robin.id,
                id: "8".to_owned(),
                name: None,
                user_name: "robin@example.com".to_owned(),
                addresses: vec!["robin@example.com".to_owned()],
                strange: Vec::new(),
            };
        }
        let words = said(&bare);
        let shown = "The app shows it with the address \"robin@example.com\" and the id \"8\".";
        assert!(words.ends_with(shown), "{words}");
        bare.accounts.clear();
        let words = said(&bare);
        assert!(words.ends_with("Look at it there first."), "{words}");
    }

    /// What is not known as theirs is marked, and stands among the first though the app has it last.
    #[test]
    fn an_address_that_is_not_known_as_theirs_is_marked_and_comes_first() {
        let mut account = AccountShown {
            member: MembershipId::new(),
            id: "7".to_owned(),
            name: None,
            user_name: "kim".to_owned(),
            addresses: (0..12).map(|n| format!("kim{n}@example.com")).collect(),
            strange: vec!["kim11@example.com".to_owned()],
        };
        let said = without_marks(&which(&account));
        let first = "The app shows it with the user name \"kim\", the addresses \"kim11@example.com\" (not known as theirs), \"kim0@example.com\", ";
        assert!(said.starts_with(first), "{said}");
        assert_eq!(said.matches("not known").count(), 1);
        // One without an address is known by what it is called.
        account.addresses.clear();
        account.strange = vec!["kim".to_owned()];
        assert_eq!(
            without_marks(&which(&account)),
            "The app shows it with the user name \"kim\" (not known as theirs) and the id \"7\"."
        );
    }

    #[test]
    fn whoever_is_invited_is_told_by_the_name_that_the_agent_gave() {
        let invited = |address: &str| Event::InvitationMade {
            invitation: hallkeep_core::InvitationId::new(),
            address: address.to_owned(),
            role: Role::Admin,
            groups: Vec::new(),
            app: None,
            app_role: None,
            by_hand: false,
            handed: false,
            by_app: None,
        };
        let said = |names: &[&str]| {
            let asked = Asked {
                names_given: names.iter().map(|&name| name.to_owned()).collect(),
                ..asked(vec![invited("a@example.com"), invited("b@example.com")])
            };
            asked
                .events
                .iter()
                .map(|event| without_marks(&shall(event, &asked)))
                .collect::<Vec<_>>()
        };
        let all = said(&["Ana", "Ben"]);
        assert!(
            all[0].contains("a@example.com") && all[0].ends_with(" The agent calls them \"Ana\".")
        );
        assert!(
            all[1].ends_with(" The agent calls them \"Ben\"."),
            "{all:?}"
        );
        // Of which one it is, nobody knows.
        assert!(!said(&["Ana"]).concat().contains("calls them"));
    }

    #[test]
    fn an_offer_to_an_id_says_that_it_is_to_be_compared() {
        let id = OrganizationId::new();
        let to = |title: &str| Event::AppOffered {
            app: app("Wiki"),
            to: Mention {
                id,
                name: title.to_owned(),
                title: title.to_owned(),
            },
        };
        let by_id = will(&to(&id.to_string()), &[]);
        assert!(by_id.ends_with("compare this id with the one that they gave you."));
        assert!(!will(&to("Lakeside"), &[]).contains("compare"));
    }

    /// Whoever takes another one away than the marked one reads so before the yes, and not only after it.
    #[test]
    fn a_certificate_whose_key_others_may_have_is_named_while_it_stays() {
        let said = |because: &str, known: &[&str]| {
            let change = |field: &str, from: &str, to: &str| Change {
                field: field.to_owned(),
                from: from.to_owned(),
                to: to.to_owned(),
            };
            let set_up = serde_json::json!({ "kind": "saml", "lets_in": "here_or_invited", "on": true,
                "certificates": ["AA"], "key_may_be_known": known });
            let event = Event::OutsideLoginChanged {
                login: Named {
                    id: hallkeep_core::OutsideLoginId::new(),
                    name: "Work".to_owned(),
                },
                changes: vec![
                    change("certificates", "AA, BB", "AA"),
                    change("taken_because", "", because),
                ],
                set_up: serde_json::from_value(set_up).unwrap(),
            };
            (without_marks(&will(&event, &[])), log::did(&event))
        };
        let marked = "Somebody said here that others may have the key to AA, and this login goes on believing it.";
        let another = "What goes by this is another one, so say no if that one was meant.";
        let after = ". It goes on believing the certificate AA, whose key others may have";
        let (asks, did) = said("key_may_be_known", &["AA"]);
        assert!(asks.contains(&format!("{marked} {another}")), "{asks}");
        assert!(did.ends_with(after), "{did}");
        let (asks, did) = said("replaced", &["AA"]);
        assert!(asks.contains(marked) && !asks.contains(another), "{asks}");
        assert!(!did.contains(after), "{did}");
        let (asks, did) = said("key_may_be_known", &[]);
        assert!(!asks.contains("goes on believing") && !did.contains(after));
    }

    #[test]
    fn a_change_of_the_sign_in_rules_says_what_it_comes_to() {
        let said = |field: &str, from: &str, to: &str| {
            let changes = vec![Change {
                field: field.to_owned(),
                from: from.to_owned(),
                to: to.to_owned(),
            }];
            without_marks(&will(&Event::SignInRulesChanged { changes }, &[]))
        };
        assert!(said("second_step", "true", "false").ends_with("that alone lets people in."));
        assert!(said("second_step", "false", "true").ends_with("would then need a recovery."));
        let fewer = said("methods", "passkey, password", "passkey");
        assert!(
            fewer.contains("Signing in with a password no longer counts."),
            "{fewer}"
        );
        let more = said("methods", "passkey", "passkey, password");
        assert!(!more.contains("no longer counts"), "{more}");
    }
}
