//! What waits for a person's word, in sentences that someone understands who never heard of keys and
//! roles. What others wrote stands in quotes.

use hallkeep_core::{
    Agent, AgentId, AppId, Asked, Before, Change, Event, GroupId, Holder, Known, KnownKind,
    MembershipId, Mention, Named, OrganizationId, Risk, Role,
};
use time::OffsetDateTime;

use crate::log;
use crate::plans::words::{NAMED, called, count, listed, quoted};
use crate::settings;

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
    let risky = || asked.events.iter().filter(|event| asked.is_risky(event));
    let Some(event) = risky().find(|event| event.risk() == Some(*gravest)) else {
        // No part of it by itself, but all together.
        let title = match gravest {
            Risk::TakesFromMany => {
                let who = count(asked.lose, "person", "people");
                format!("Take access from {who}")
            }
            _ if asked.events.iter().any(opens) => "Open an app to another organization".to_owned(),
            _ => "Take access from another organization".to_owned(),
        };
        let more = asked.risks.len() > 1 || (asked.plan.is_some() && asked.all > 1);
        return title + if more { ", and more" } else { "" };
    };
    let all = if asked.plan.is_some() {
        asked.all
    } else {
        risky().count()
    };
    match all.saturating_sub(1) {
        0 => in_short(event),
        more => {
            let more = count(more, "more thing", "more things");
            format!("{}, and {more}", in_short(event))
        }
    }
}

/// Whether it turns an app on.
fn opens(event: &Event) -> bool {
    let on = |change: &Change| change.field == "enabled" && change.to == "true";
    matches!(event, Event::AppChanged { changes, .. } if changes.iter().any(on))
}

/// One risky change.
fn in_short(event: &Event) -> String {
    match event {
        Event::RoleGiven { to, role } => format!("Make {} {}", short(&to.name), a(*role)),
        Event::RoleTaken { from, role } => {
            format!("Make {} no longer {}", short(&from.name), a(*role))
        }
        Event::MembershipEnded { member, .. } => {
            format!("End the membership of {}", short(&member.name))
        }
        Event::KeyMade { agent, .. } => format!("Give the agent {} a key", short(&agent.name)),
        Event::InvitationMade { address, role, .. } => {
            format!("Invite {} as {}", short(address), a(*role))
        }
        Event::SignInRulesChanged { .. } => "Change how everyone signs in".to_owned(),
        Event::AppOffered { app, .. } => {
            format!("Open {} to another organization", short(&app.title))
        }
        Event::AppOfferAnswered { app, .. } => {
            format!("Take in {} from another organization", short(&app.title))
        }
        Event::AppChanged { app, .. }
        | Event::FrontCheckAdded { app, .. }
        | Event::FrontCheckChanged { app, .. }
            if event.risk() == Some(Risk::SendsElsewhere) =>
        {
            format!("Send people who open {} elsewhere", short(&app.title))
        }
        Event::AppSecretMade { app } => format!("Give {} another secret", short(&app.title)),
        Event::ProxyKeyMade { app } => {
            format!("Give the proxy of {} another key", short(&app.title))
        }
        Event::FrontCheckEnded { app } => {
            format!("End the front check of {}", short(&app.title))
        }
        Event::AppChanged { app, .. } => {
            format!("Replace every address of {}", short(&app.title))
        }
        Event::MemberChanged { member, .. } => {
            format!("Change the address of {}", short(&member.name))
        }
        Event::RecoveryStarted { member } => {
            format!("Start a recovery for {}", short(&member.name))
        }
        Event::MailSettingsChanged { .. } | Event::MailSettingsRemoved => {
            "Change how letters are sent".to_owned()
        }
        Event::OrganizationChanged { .. } if event.risk() == Some(Risk::ShortensLog) => {
            "Remove old entries of the audit log".to_owned()
        }
        Event::OrganizationChanged { .. } => "Change what agents may do alone".to_owned(),
        // None of these is risky by itself.
        _ => "Change something".to_owned(),
    }
}

/// All that it does, what matters most first. The agent is the one that asks.
pub fn says(asked: &Asked, agent: &Named<AgentId>) -> Vec<String> {
    if !asked.is_readable() {
        return vec![
            "Another version of Hallkeep wrote down what it does, and this one cannot show it. So nobody can say yes to it here, only no. The agent can ask again.".to_owned(),
        ];
    }
    let (mut risky, others): (Vec<_>, Vec<_>) =
        asked.events.iter().partition(|event| asked.is_risky(event));
    risky.sort_by_key(|event| event.risk());
    let mut says: Vec<_> = risky.iter().map(|event| will(event)).collect();
    if risky
        .iter()
        .any(|event| matches!(event, Event::KeyMade { .. }))
    {
        says.push(format!(
            "Whoever has the key can use it. The agent {}, which asks for it, is handed it.",
            who(agent)
        ));
    }
    let by_hand = |event: &&&Event| matches!(event, Event::InvitationMade { by_hand: true, .. });
    if risky.iter().any(|event| by_hand(&event)) {
        says.push(format!(
            "No letter brings the link. The agent {}, which asks for it, is handed it, and whoever opens it first is the one who is let in.",
            who(agent)
        ));
    }
    says.extend(asked.known.iter().filter_map(is));
    if asked.not_known > 0 {
        let more = count(asked.not_known, "more name", "more names");
        says.push(format!(
            "There are {more} in this of which it is not told what they stood for before. Say yes only if you know all of it."
        ));
    }
    if asked.lose > 0 {
        says.push(losers(asked));
    }
    says.extend(asked.elsewhere.iter().filter_map(elsewhere));
    says.extend(others.into_iter().map(will));
    if let Some(file) = &asked.file {
        let all = count(asked.all, "change", "changes");
        says.push(format!(
            "It comes from the configuration file {}, with {all} in all.",
            quoted(file)
        ));
    }
    says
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
        KnownKind::Person if !at.is_empty() => {
            said.push(format!("has the address {}", listed(&at)));
        }
        _ => {}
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
    (!said.is_empty()).then(|| format!("{what} {}.", listed(&said)))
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

/// Where people are sent from then on.
fn sent(event: &Event) -> String {
    let hosts: Vec<_> = event.new_hosts().into_iter().map(quoted).collect();
    if hosts.is_empty() {
        return String::new();
    }
    format!(
        " Whoever opens the app can then be sent, signed in, to {}, which it did not have before. Whoever has that place can act there as them.",
        listed(&hosts)
    )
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
            format!(
                "Take the role {} from {}, who can then no longer {}.",
                role.as_str(),
                who(from),
                can(*role)
            )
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
            format!("Change the group {}. {}", of(group), settings::say(changes))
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
            _ => {
                let stops = if event.risk() == Some(Risk::StopsSignIn) {
                    " None of the addresses that it had is left, so nobody can sign in to it until it uses one of the new ones."
                } else {
                    ""
                };
                format!(
                    "Change the app {}. {}{}{stops}",
                    of(app),
                    settings::say(changes),
                    sent(event)
                )
            }
        },
        Event::AppSecretMade { app } => format!(
            "Give the app {} another secret. The one it has stops working, and nobody can sign in to it until it has the new one.",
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
            format!("Change {}. {}", who(member), settings::say(changes))
        }
        Event::RecoveryStarted { member } => format!(
            "Send {} a link with which whoever reads it gets in as them, also without what they sign in with now.",
            who(member)
        ),
        Event::MailSettingsChanged { changes } => format!(
            "Change the server that sends this organization's letters, which can read the links in them. {}",
            settings::say(changes)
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
                "Change the settings of the organization. {}{gone}",
                settings::say(changes)
            )
        }
        Event::SignInRulesChanged { changes } => format!(
            "Change what everyone here needs to sign in. {}",
            settings::say(changes)
        ),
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
            "Offer the app {} to the organization {}. Once it accepts, that organization decides who of its people can open it.",
            of(app),
            other_one(to)
        ),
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
        Event::FrontCheckAdded { app, host, .. } => format!(
            "Put a front check before the app {} at {}.{}",
            of(app),
            quoted(host),
            sent(event)
        ),
        Event::FrontCheckChanged { app, changes } => format!(
            "Change the front check of the app {}. {}{}",
            of(app),
            settings::say(changes),
            sent(event)
        ),
        Event::ProxyKeyMade { app } => format!(
            "Give the proxy of the app {} another key. The one it has stops working, and nobody gets to the app until the proxy has the new one.",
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
    use hallkeep_core::KeyId;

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
            known: Vec::new(),
            not_known: 0,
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

    #[test]
    fn a_title_names_the_gravest_and_counts_the_rest() {
        let rules = || Event::SignInRulesChanged {
            changes: vec![Change {
                field: "idle_minutes".to_owned(),
                from: "1440".to_owned(),
                to: "45".to_owned(),
            }],
        };
        let secret = || Event::AppSecretMade { app: app("Wiki") };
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
        assert!(will(&accepted).starts_with(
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
        };
        let added = Event::AgentAdded {
            agent: agent.clone(),
            role: Role::Owner,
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
        assert!(will(&key(true, None)).contains("see everything and change nothing"));
        assert!(will(&key(false, Some(Vec::new()))).contains("change only no app"));
    }
}
