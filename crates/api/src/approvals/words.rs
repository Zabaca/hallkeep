//! What waits for a person's word, in sentences that someone understands who never heard of keys and
//! roles. What others wrote stands in quotes.

use hallkeep_core::{
    Agent, AppId, Asked, Change, Event, GroupId, Holder, MembershipId, Mention, Named,
    OrganizationId, Risk, Role,
};
use time::OffsetDateTime;

use crate::log;
use crate::plans::words::{NAMED, called, count, listed, quoted};

/// How much of a name stands in a title. The sentences below have all of it.
const LONGEST_IN_TITLE: usize = 40;

fn short(name: &str) -> String {
    if name.chars().count() <= LONGEST_IN_TITLE {
        return quoted(name);
    }
    let cut: String = name.chars().take(LONGEST_IN_TITLE).collect();
    quoted(&format!("{}...", cut.trim_end()))
}

/// The whole in a few words, which go on after "Yes," as well.
pub fn title(asked: &Asked) -> String {
    let mut risky = asked.events.iter().filter(|event| event.risk().is_some());
    if let (None, Some(only), None) = (asked.plan, risky.next(), risky.next()) {
        match only {
            Event::RoleGiven { to, role } => {
                return format!("Make {} {}", short(&to.name), a(*role));
            }
            Event::KeyMade { agent, .. } => {
                return format!("Give the agent {} a key", short(&agent.name));
            }
            Event::InvitationMade { address, role, .. } => {
                return format!("Invite {} as {}", short(address), a(*role));
            }
            Event::AppOffered { app, .. } => {
                return format!("Open {} to another organization", short(&app.title));
            }
            Event::AppOfferAnswered { app, .. } => {
                return format!("Take in {} from another organization", short(&app.title));
            }
            _ => {}
        }
    }
    let title = match asked.risks.first() {
        _ if asked.plan.is_some() => "Apply a configuration file",
        Some(Risk::MakesOwner) => "Make someone an owner",
        Some(Risk::MakesAdmin) => "Make someone an admin",
        Some(Risk::MakesKey) => "Give an agent a key",
        Some(Risk::ChangesSignInRules) => "Change how everyone signs in",
        Some(Risk::OpensToOthers) => "Open an app to another organization",
        Some(Risk::TakesInApp) => "Take in an app of another organization",
        Some(Risk::ShortensLog) => "Remove old entries of the audit log",
        Some(Risk::TakesFromMany) => "Take access from many people",
        Some(Risk::TakesFromOthers) => "Take access from another organization",
        Some(Risk::ChangesMail) => "Change how letters are sent",
        Some(Risk::ChangesApproval) => "Change what agents may do alone",
        None => "Change something",
    };
    title.to_owned()
}

/// All that it does, what matters most first.
pub fn says(asked: &Asked) -> Vec<String> {
    let (risky, others): (Vec<_>, Vec<_>) = asked
        .events
        .iter()
        .partition(|event| event.risk().is_some());
    let mut says: Vec<_> = risky.into_iter().map(will).collect();
    if asked.lose > 0 {
        says.push(losers(asked));
    }
    says.extend(asked.elsewhere.iter().filter_map(elsewhere));
    says.extend(others.into_iter().map(will));
    says
}

fn losers(asked: &Asked) -> String {
    let names = asked.losers.iter().take(NAMED);
    let mut names: Vec<_> = names.map(|loser| quoted(&loser.name)).collect();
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
        Event::AppClosedTo { app, organization } => format!(
            "Everyone of the organization {} loses the app {}.",
            of(organization),
            of(app)
        ),
        Event::AppRemoved { app } => format!(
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
        other => format!("In another organization: {}", will(other)),
    };
    Some(said)
}

fn of<I>(one: &Mention<I>) -> String {
    called(&one.title, &one.name)
}

/// Another organization. Whoever offers it something knows no more than its id.
fn other_one(one: &Mention<OrganizationId>) -> String {
    if one.title == one.id.to_string() {
        format!("with the id {}", one.id)
    } else {
        of(one)
    }
}

fn who<I>(one: &Named<I>) -> String {
    quoted(&one.name)
}

fn holder(holder: &Holder<Named<MembershipId>, Mention<GroupId>>) -> String {
    match holder {
        Holder::Person(person) => who(person),
        Holder::Group(group) => format!("everyone in the group {}", of(group)),
    }
}

fn with(role: Option<&String>) -> String {
    role.map_or_else(String::new, |role| {
        format!(" with the role {}", quoted(role))
    })
}

fn settings(changes: &[Change]) -> String {
    let settings = changes.iter().map(|change| {
        let name = match change.field.as_str() {
            "methods" => "the ways to sign in that count".to_owned(),
            "second_step" => "asking for a second step".to_owned(),
            "idle_minutes" => "minutes without a sign of them until they sign in again".to_owned(),
            "longest_hours" => "hours until they sign in again in any case".to_owned(),
            "audit_kept_days" => "days that the audit log is kept".to_owned(),
            field => field.replace(['_', '.'], " "),
        };
        match (change.from.is_empty(), change.to.is_empty()) {
            (true, _) => format!("{name}: now {}", quoted(&change.to)),
            (_, true) => format!("{name}: no longer {}", quoted(&change.from)),
            _ => format!(
                "{name}: now {}, before {}",
                quoted(&change.to),
                quoted(&change.from)
            ),
        }
    });
    settings.collect::<Vec<_>>().join("; ")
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

fn day(at: OffsetDateTime) -> String {
    let (year, month, day) = at.to_calendar_date();
    format!("{day} {month} {year}")
}

fn apps(apps: &[Mention<AppId>]) -> String {
    let apps: Vec<_> = apps.iter().map(of).collect();
    if apps.is_empty() {
        "no app".to_owned()
    } else {
        listed(&apps)
    }
}

/// What a change does, before it is done.
fn will(event: &Event) -> String {
    match event {
        Event::RoleGiven { to, role } => format!(
            "Make {} {} of this organization, who can {}.",
            who(to),
            a(*role),
            can(*role)
        ),
        Event::RoleTaken { from, role } => {
            format!("Take the role {} from {}.", role.as_str(), who(from))
        }
        Event::MembershipEnded { member, .. } => format!(
            "End the membership of {}, who loses everything here.",
            who(member)
        ),
        Event::GroupAdded { group } => format!("Add the group {}.", of(group)),
        Event::GroupRemoved { group } => {
            format!("Remove the group {}, with all that it gives.", of(group))
        }
        Event::GroupChanged { group, changes } => {
            format!("Change the group {}: {}.", of(group), settings(changes))
        }
        Event::GroupMemberAdded { group, member } => {
            format!("Put {} into the group {}.", who(member), of(group))
        }
        Event::GroupMemberRemoved { group, member } => {
            format!("Take {} out of the group {}.", who(member), of(group))
        }
        Event::AppAdded { app } => format!("Add the app {}.", of(app)),
        Event::AppRemoved { app } => {
            format!("Remove the app {}, with all access to it.", of(app))
        }
        Event::AppChanged { app, changes } => match changes.as_slice() {
            [only] if only.field == "enabled" && only.to == "false" => {
                format!("Turn off the app {}, so nobody can open it.", of(app))
            }
            [only] if only.field == "enabled" => format!("Turn on the app {} again.", of(app)),
            _ => format!("Change the app {}: {}.", of(app), settings(changes)),
        },
        Event::AppSecretMade { app } => format!(
            "Give the app {} another secret. The one it has stops working.",
            of(app)
        ),
        Event::AccessGiven { app, to, role } => format!(
            "Give {} access to the app {}{}.",
            holder(to),
            of(app),
            with(role.as_ref())
        ),
        Event::AccessTaken { app, from, role } => format!(
            "Take access to the app {}{} from {}.",
            of(app),
            with(role.as_ref()),
            holder(from)
        ),
        Event::AgentAdded { agent, role } => format!(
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
            ..
        } => {
            let groups: Vec<_> = groups.iter().map(of).collect();
            let into = if groups.is_empty() {
                String::new()
            } else {
                format!(" They join the groups {}.", listed(&groups))
            };
            format!(
                "Invite {} as {}, who can {}.{into}",
                quoted(address),
                a(*role),
                can(*role)
            )
        }
        Event::InvitationEnded { address, .. } => {
            format!("End the invitation of {}.", quoted(address))
        }
        Event::MemberChanged { member, changes } => {
            format!("Change {}: {}.", who(member), settings(changes))
        }
        Event::MailSettingsChanged { changes } => format!(
            "Change the server that sends this organization's letters, which can read the links in them: {}.",
            settings(changes)
        ),
        Event::MailSettingsRemoved => {
            "Remove the mail settings, so letters go out by the server that everyone here shares."
                .to_owned()
        }
        Event::OrganizationChanged { changes } => {
            let shorter = event.risk() == Some(Risk::ShortensLog);
            let gone = if shorter {
                " Older entries of the audit log are removed for good."
            } else {
                ""
            };
            format!(
                "Change the settings of the organization: {}.{gone}",
                settings(changes)
            )
        }
        Event::SignInRulesChanged { changes } => format!(
            "Change what everyone here needs to sign in: {}.",
            settings(changes)
        ),
        Event::AppRoleAdded { app, role } => {
            format!("Add the role {} to the app {}.", quoted(role), of(app))
        }
        Event::AppRoleChanged { app, role, changes } => format!(
            "Change the role {} of the app {}: {}.",
            quoted(role),
            of(app),
            settings(changes)
        ),
        Event::AppRoleRemoved { app, role } => format!(
            "Remove the role {} of the app {}, with the access that was given with it.",
            quoted(role),
            of(app)
        ),
        Event::AppOffered { app, to } => format!(
            "Offer the app {} to the organization {}. Once it accepts, that organization decides who of its people can open it.",
            of(app),
            other_one(to)
        ),
        Event::AppOfferAnswered {
            app,
            accepted: true,
            ..
        } => format!(
            "Take in the app {}, which belongs to another organization. Whoever of you opens it is made known to that organization, by name and address.",
            of(app)
        ),
        Event::AppOfferAnswered { app, .. } => format!("Decline the offer of the app {}.", of(app)),
        Event::AppClosedTo { app, organization } => format!(
            "Close the app {} to the organization {}.",
            of(app),
            of(organization)
        ),
        Event::FrontCheckAdded { app } => format!("Put a front check before the app {}.", of(app)),
        Event::FrontCheckChanged { app, changes } => format!(
            "Change the front check of the app {}: {}.",
            of(app),
            settings(changes)
        ),
        Event::ProxyKeyMade { app } => format!(
            "Give the proxy of the app {} another key. The one it has stops working.",
            of(app)
        ),
        Event::FrontCheckEnded { app } => format!("End the front check of the app {}.", of(app)),
        Event::PlanApplied { file, .. } => {
            format!("Apply the configuration file {}.", quoted(file))
        }
        // Nobody asks for these, and one that comes later is still told.
        other => format!("It {}.", log::did(other)),
    }
}

fn a(role: Role) -> &'static str {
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
    let own = agent.keys.iter();
    let own = own.filter(|key| key.agent.id == agent.agent.id).count();
    let others = agent.keys.len() - own;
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
    use hallkeep_core::{AgentId, KeyId};

    use super::*;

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
            seen: String::new(),
        }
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
        let says = says(&asked(vec![Event::RoleGiven { to, role }]));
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
        };
        let added = Event::AgentAdded {
            agent: agent.clone(),
            role: Role::Owner,
        };
        let told = says(&asked(vec![added, key(false, None)]));
        assert_eq!(
            told,
            [
                "Give the agent \"ops\" a key. With it, it can change everything, also who the owners and admins are, until 1 January 1970.",
                "Add the agent \"ops\". Whatever key it gets later, it can never do more than change everything, also who the owners and admins are.",
            ]
        );
        assert!(will(&key(true, None)).contains("see everything and change nothing"));
        assert!(will(&key(false, Some(Vec::new()))).contains("change only no app"));
    }
}
