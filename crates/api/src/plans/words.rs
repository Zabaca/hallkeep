//! What a plan says to people: each thing that it does in one sentence, and what does not fit with what
//! to write in its place.

use std::collections::BTreeSet;

use hallkeep_config::values::{NO_EVERYONE, means_everyone};
use hallkeep_core::{
    About, Change, Does, Effect, Elsewhere, Kind, MOST_APP_ROLES, Misfit, OnlyOutside,
    OrganizationFailure, OutsideLoginFailure, People, PlanEntry, PlanFault, Role, Spot, Tells,
    TemplateLeft, There, ToTake, as_seen, by_others, is_unseen,
};

use crate::problem::{Code, Fault, Problem};
use crate::saml::STAY_IN;
use crate::settings;
use crate::shown::Note;

/// How many are named in a sentence. The entry itself has all of them.
pub const NAMED: usize = 10;

/// What others wrote, in quotes that it cannot get out of, and with nothing in it that a terminal takes
/// for an order or that nobody sees. It is marked as theirs.
pub fn quoted(text: &str) -> String {
    // A name that is kept has none but the joiners that it is written with.
    let is_clean = as_seen(text) == text;
    let mut quoted = String::from("\"");
    for letter in text.chars() {
        match letter {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            ' ' => quoted.push(' '),
            hidden if !is_clean && (hidden.is_control() || is_unseen(hidden)) => {
                quoted.push('\u{fffd}')
            }
            letter => quoted.push(letter),
        }
    }
    quoted.push('"');
    by_others(&quoted)
}

/// The same without quotes, for a short name or an address.
pub fn named(text: &str) -> String {
    let hidden = |letter: char| letter != ' ' && (letter.is_control() || is_unseen(letter));
    by_others(&text.replace(hidden, "\u{fffd}"))
}

/// Several of them.
fn each_named(names: &[String]) -> Vec<String> {
    names.iter().map(|name| named(name)).collect()
}

/// By its title, and by its short name, which only has small letters, digits and hyphens.
pub fn called(title: &str, name: &str) -> String {
    format!("{} ({})", quoted(title), named(name))
}

fn one(about: &About) -> String {
    match about {
        About::Group { title, name } => format!("the group {}", called(title, name)),
        About::Person { name, address } => {
            format!("{} <{}>", quoted(name), named(address))
        }
    }
}

/// The first of them by name, and how many more there are.
fn all(who: &[About], count: usize) -> String {
    let mut names: Vec<_> = who.iter().take(NAMED).map(one).collect();
    let more = count.saturating_sub(names.len());
    if more > 0 {
        names.push(format!("{more} more"));
    }
    listed(&names)
}

pub fn listed(names: &[String]) -> String {
    match names {
        [] => "nobody".to_owned(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

pub fn count(count: usize, one: &str, more: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {more}")
    }
}

/// The first of these, which others named.
pub fn first_named(names: &[String]) -> String {
    first_of(&each_named(names))
}

/// The first of them, and how many more there are.
pub fn first_of(names: &[String]) -> String {
    let mut first: Vec<_> = names.iter().take(NAMED).cloned().collect();
    let more = names.len().saturating_sub(first.len());
    if more > 0 {
        first.push(format!("{more} more"));
    }
    listed(&first)
}

/// Every setting with what it was and what it becomes, or for something new with what it is.
fn settings(changes: &[Change], new: bool) -> String {
    let settings = changes.iter().map(|change| {
        let (field, from, to) = (&change.field, &change.from, &change.to);
        if new {
            return format!("{field} is {}", quoted(to));
        }
        match (from.is_empty(), to.is_empty()) {
            (true, _) => format!("{field} becomes {}", quoted(to)),
            (_, true) => format!("{field} is no longer {}", quoted(from)),
            _ => format!("{field} becomes {} and was {}", quoted(to), quoted(from)),
        }
    });
    settings.collect::<Vec<_>>().join("; ")
}

/// An outside login by its title, and by its id where the file names it so.
pub fn login(title: &str, name: &str) -> String {
    if title == name {
        quoted(title)
    } else {
        called(title, name)
    }
}

/// Who reads a plan.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// Whoever has the file open. A setting has the name that it has there.
    File,
    /// Whoever is asked to allow it, and never saw the file.
    Person,
}

/// What an entry does, in a sentence.
pub fn of_entry(entry: &PlanEntry, reader: Reader) -> String {
    let with_settings = |begins: String, entry: &PlanEntry| {
        let new = entry.does == Does::Add;
        match reader {
            _ if entry.changes.is_empty() => format!("{begins}."),
            Reader::File => format!("{begins}: {}.", settings(&entry.changes, new)),
            Reader::Person if new => {
                format!("{begins}. {}", crate::settings::say_of_new(&entry.changes))
            }
            Reader::Person => format!("{begins}. {}", crate::settings::say(&entry.changes)),
        }
    };
    let it = called(&entry.title, &entry.name);
    let who = all(&entry.who, entry.who.len());
    let app = quoted(entry.of.as_deref().unwrap_or_default());
    let role = match &entry.role {
        Some(role) => format!(" with the role {}", named(role)),
        None => String::new(),
    };
    let changes = |what: String| with_settings(format!("Change {what}"), entry);
    match (entry.kind, entry.does) {
        (Kind::Organization, _) => changes(format!("the organization {it}")),
        (Kind::SignInRules, _) => changes("what everyone needs to sign in here".to_owned()),
        (Kind::Role, Does::Remove) => {
            format!("Take the role {} inside Hallkeep from {who}.", entry.name)
        }
        (Kind::Role, _) => format!("Give the role {} inside Hallkeep to {who}.", entry.name),
        (Kind::Person, _) => {
            let person = one(&About::Person {
                name: entry.title.clone(),
                address: entry.name.clone(),
            });
            changes(format!("the first and last name of {person}"))
        }
        (Kind::Group, Does::Add) => with_settings(format!("Add the group {it}"), entry),
        (Kind::Group, Does::Change) => changes(format!("the group {it}")),
        (Kind::Group, Does::Remove) => format!("Remove the group {it}, with all that it gives."),
        (Kind::GroupMembers, Does::Remove) => format!("Take out of the group {it}: {who}."),
        (Kind::GroupMembers, _) => format!("Put into the group {it}: {who}."),
        (Kind::App, Does::Add) => with_settings(format!("Add the app {it}"), entry),
        (Kind::App, Does::Change) => {
            let off = |change: &Change| change.field == "enabled" && change.to == "false";
            let is_off = entry.changes.iter().any(off);
            let begins = if is_off {
                format!("Turn off the app {it}, so nobody can open it")
            } else {
                format!("Change the app {it}")
            };
            let mut said = with_settings(begins, entry);
            if is_off && entry.by_saml {
                said = format!("{said} {STAY_IN}");
            }
            said
        }
        (Kind::App, Does::Remove) => {
            let lost = crate::approvals::words::lost(&entry.for_good);
            let gone = if entry.by_saml && entry.for_good.saml {
                format!("{lost} {STAY_IN}")
            } else if entry.by_saml {
                // Nobody has come to it yet, so whoever set it up can do so again.
                format!(
                    " Added again, its addresses and its certificates have to be set up anew.{lost} {STAY_IN}"
                )
            } else {
                format!(" Adding it again gives it another client id and secret.{lost}")
            };
            format!(
                "Remove the app {it}, with its connection, its roles and all access to it.{gone}"
            )
        }
        (Kind::AppSecret, _) => format!(
            "Give the app {it} the secret that the file refers to. The one it has stops working at once."
        ),
        (Kind::AppRole, Does::Add) => format!("Add the role {it} to the app {app}."),
        (Kind::AppRole, Does::Change) => changes(format!("the role {it} of the app {app}")),
        (Kind::AppRole, Does::Remove) => {
            format!(
                "Remove the role {it} of the app {app}, with the access that was given with it."
            )
        }
        (Kind::Access, Does::Remove) => format!("Take the access to {it}{role} from {who}."),
        (Kind::Access, _) => format!("Give access to {it}{role} to {who}."),
        (Kind::FrontCheck, Does::Add) => {
            with_settings(format!("Put a front check before the app {it}"), entry)
        }
        (Kind::FrontCheck, Does::Change) => changes(format!("the front check of the app {it}")),
        (Kind::FrontCheck, Does::Remove) => {
            format!("End the front check of the app {it}. Its proxy is refused from then on.")
        }
        (Kind::OutsideLogin, does) => {
            let it = format!("the outside login {}", login(&entry.title, &entry.name));
            let off = |change: &Change| change.field == "enabled" && change.to == "false";
            match does {
                Does::Add => with_settings(format!("Add {it}, turned off"), entry),
                Does::Change if entry.changes.iter().any(off) => format!(
                    "Turn off {it}. Nobody comes in by it from then on, and whoever is signed in by it alone is asked to sign in again."
                ),
                Does::Change => changes(it),
                Does::Remove => format!(
                    "Remove {it}, with its settings and its secret. Whoever is connected to it loses this way in."
                ),
            }
        }
        (Kind::ProxyKey, _) => format!(
            "Give the proxy of the app {it} the key that the file refers to. The one it has stops working at once."
        ),
    }
}

/// What a plan means for the people who can open an app.
pub fn of_effect(effect: &Effect) -> String {
    let app = called(&effect.title, &effect.name);
    let part = |people: &People, one: &str, more: &str| {
        let who = all(&people.who, people.count);
        let begins = count(
            people.count,
            &format!("person {one}"),
            &format!("people {more}"),
        );
        (people.count > 0).then(|| format!("{begins}: {who}."))
    };
    let parts = [
        part(
            &effect.lose,
            &format!("loses {app}"),
            &format!("lose {app}"),
        ),
        part(
            &effect.gain,
            &format!("gains {app}"),
            &format!("gain {app}"),
        ),
        part(
            &effect.other_roles,
            &format!("keeps {app} with other roles in it"),
            &format!("keep {app} with other roles in it"),
        ),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// What it means for the people of others, of whom only the organizations are known here.
pub fn of_elsewhere(one: &Elsewhere) -> Note {
    let app = called(&one.title, &one.name);
    let mut others: Vec<_> = one
        .first
        .iter()
        .take(NAMED)
        .map(|one| quoted(one))
        .collect();
    let more = one.count.saturating_sub(others.len());
    if more > 0 {
        others.push(format!("{more} more"));
    }
    let open = format!("The app {app} is also open to {}.", listed(&others));
    match &one.what {
        There::Lose => Note::new(
            "other_organizations_lose",
            format!("{open} Its people there lose it too, and are not counted here."),
            BEFOREHAND,
        ),
        There::LoseRole(role) => Note::new(
            "other_organizations_lose",
            format!(
                "{open} Its people there lose the access that they have with the role {} too, and are not counted here.",
                named(role)
            ),
            BEFOREHAND,
        ),
        There::Gain => Note::new(
            "other_organizations_gain",
            format!(
                "{open} This turns it on for them as well: whoever was given access there can open it from then on. They are not counted here."
            ),
            "How many they are is theirs to know. If it was turned off to keep them out, leave \"enabled\" out of the file, or close the app to them first.",
        ),
        There::SignInChanges => Note::new(
            "other_organizations_sign_in",
            format!("{open} What changes about signing in to it changes for its people there too."),
            "Tell someone in each beforehand, as you do here.",
        ),
    }
}

const BEFOREHAND: &str = "How many they are is theirs to know. Tell someone in each beforehand, so that they can say what they need.";

/// That whoever applies it will be told to wait for somebody of this role. Without one it could not be found
/// out.
pub fn of_waiting(needs: Option<Role>) -> Note {
    let Some(needs) = needs else {
        return Note::new(
            "may_wait_for_approval",
            "Hallkeep was too busy to find out whether this waits for a person when you apply it.",
            "Plan it again in a moment to know. Or apply it: if it waits, the answer says so.",
        );
    };
    let who = crate::approvals::words::whoever(needs);
    Note::new(
        "waits_for_approval",
        format!(
            "This waits for a person when you apply it: {who} of the organization has to allow it."
        ),
        "Apply it all the same. The answer has the page on which they allow it.",
    )
}

/// Said once at an app that is there and names a template.
fn template_left(app: &TemplateLeft) -> Note {
    let title = named(&app.title);
    let (detail, fix) = match &app.elsewhere {
        None => (
            format!("{title} is there already, so its template changes nothing."),
            "Write into the file what it is to keep.".to_owned(),
        ),
        Some(addresses) => {
            let quoted: Vec<_> = addresses.iter().map(|one| format!("{one:?}")).collect();
            (
                format!(
                    "{title} is there already, so its template changes nothing, and neither do the blanks, which are for an address that it sends nobody back to."
                ),
                format!(
                    "To change where it sends people back to, write redirect_addresses = [{}] under [apps.{}].",
                    quoted.join(", "),
                    app.name
                ),
            )
        }
    };
    Note::new("template_left", detail, fix)
}

/// Where it is told what each of these new apps with SAML has to be told. An app that a template makes has
/// things that have to be so in it first, which only the template says.
fn what_to_tell(tells: &Tells, new: &[String]) -> String {
    let made = tells.saml.iter().filter(|one| one.app.is_none());
    let of_templates: BTreeSet<_> = made.filter_map(|one| one.template.as_deref()).collect();
    let by_hand = tells
        .saml
        .iter()
        .any(|one| one.app.is_none() && one.template.is_none());
    let app = match new {
        [only] => named(only),
        _ => "{app}".to_owned(),
    };
    let under = format!(
        "in the answer of \"GET /api/v1/organizations/{{organization}}/apps/{app}\", as what the app's own settings page asks for (\"saml_settings\"). An app that takes the metadata address finds the rest there."
    );
    let requests: Vec<_> = of_templates
        .iter()
        .map(|template| {
            format!("\"GET /api/v1/organizations/{{organization}}/templates/{template}\"")
        })
        .collect();
    let so = match requests.as_slice() {
        [] => return format!("What to put where is {under}"),
        [only] => format!("{only} says what has to be so in the app first, and what to put where."),
        _ => format!(
            "{} say what has to be so in each app first, and what to put where.",
            listed(&requests)
        ),
    };
    if by_hand {
        format!("{so} For an app that no template made, what to put where is {under}")
    } else {
        so
    }
}

/// What a person still has to do once this was applied, for whoever said yes to it: in the new apps, and at
/// the proxies of new front checks. Empty where it made neither.
pub fn of_left_to_do(tells: &Tells) -> Vec<String> {
    let added = |kind| {
        let all = tells.changes.iter();
        all.filter(move |one| (one.does, one.kind) == (Does::Add, kind))
    };
    let by_saml = added(Kind::App).filter(|one| one.by_saml);
    let new = by_saml.map(|one| &one.name);
    let new = new.chain(tells.made.iter().map(|one| &one.name));
    let new: Vec<_> = new.cloned().collect();
    let checks: Vec<_> = added(Kind::FrontCheck)
        .map(|one| one.name.clone())
        .collect();
    let mut left = Vec::new();
    if !new.is_empty() {
        left.push(format!(
            "Nobody gets in to these new apps until somebody has set them up in their own settings too: {}. What to enter there stands on the page of each app in the console. Hallkeep does not see whether that was done since.",
            first_named(&new)
        ));
    }
    if !checks.is_empty() {
        left.push(format!(
            "The new front checks of these apps close nothing until the proxy before each asks Hallkeep, with its key: {}.",
            first_named(&checks)
        ));
    }
    if !tells.without_proxy_key.is_empty() {
        left.push(format!(
            "Nobody knows the key for the proxies of these, because the file refers to none: {}. \"hallkeep front-check new-key NAME\" makes one and shows it, and every new key ends the one before.",
            first_named(&tells.without_proxy_key)
        ));
    }
    left
}

/// Before a new app has the secret that Hallkeep has of it.
const IDS_FIRST: &str = "Was the app at the other login server? Then put the secret into it only after \"hallkeep import authentik people\" with --move was given once more, which keeps the ids by which it knows people if it has the short name here that is in its file from there, and \"hallkeep import authentik check\" says yes. Let nobody open it from here before.";

/// Where each who signs up makes an organization of their own by it, and which roles they can give themselves then.
pub fn of_roles_to_take(all: &[ToTake]) -> Vec<Note> {
    let begins = all.iter().filter(|one| one.begins).map(|one| {
        Note::new(
            "each_makes_their_own",
            format!(
                "Whoever signs up to {} makes an organization of their own and owns it.{} {}",
                quoted(&one.app),
                settings::APART,
                settings::every_role(&one.app, &one.roles)
            ),
            "Look at it in the app before this is applied. Without that, leave \"own\" out.",
        )
    });
    let more = all.iter().filter(|one| !one.begins).map(|one| {
        Note::new(
            "role_for_the_taking",
            format!(
                "Whoever signs up to {} owns their organization, and can give themselves these roles too: {}.",
                quoted(&one.app),
                listed(&settings::named_roles(&one.roles))
            ),
            settings::NO_ROLE_OF_OTHERS,
        )
    });
    begins.chain(more).collect()
}

/// What was forgotten for new apps, once for all of them, however many a file sets up.
pub fn of_new_apps(tells: &Tells, is_done: bool) -> Vec<Note> {
    // With one, the request to send is whole.
    let app = |names: &[String]| match names {
        [only] => named(only),
        _ => "{app}".to_owned(),
    };
    let (access, secret, key) = (
        &tells.without_access,
        &tells.without_secret,
        &tells.without_proxy_key,
    );
    let mut notes: Vec<_> = tells.templates_left.iter().map(template_left).collect();
    let new = tells
        .changes
        .iter()
        .filter(|one| (one.does, one.kind, one.by_saml) == (Does::Add, Kind::App, true));
    let new: Vec<_> = new.map(|one| one.name.clone()).collect();
    if is_done && !new.is_empty() {
        notes.push(Note::new(
            "saml_app_to_be_told",
            format!(
                "Nobody gets in to these new apps until their own settings have what they need to know of Hallkeep: {}.",
                first_named(&new)
            ),
            what_to_tell(tells, &new),
        ));
    }
    if !access.is_empty() {
        notes.push(Note::new(
            "nobody_can_open",
            format!(
                "Nobody can open these new apps yet: {}.",
                first_named(access)
            ),
            "Say who can in the file, with \"access\" in the app, such as access = [\"staff\"].",
        ));
    }
    if !secret.is_empty() {
        notes.push(Note::new(
            "secret_unknown",
            format!(
                "These apps get a secret that nobody knows, because the file refers to none: {}.",
                first_named(secret)
            ),
            format!(
                "Make one that is shown to you with \"POST /api/v1/organizations/{{organization}}/apps/{}/secret\" after this was applied{}",
                app(secret),
                // One in the file goes to the app before any id can be kept.
                if tells.some_came {
                    format!(". {IDS_FIRST}")
                } else {
                    ", or refer to one in the file.".to_owned()
                }
            ),
        ));
    }
    if tells.some_came && !tells.with_secret.is_empty() {
        notes.push(Note::new(
            "secret_before_ids",
            format!(
                "These new apps get the secret in the file, and know nobody yet who came from another login server: {}.",
                first_named(&tells.with_secret)
            ),
            IDS_FIRST,
        ));
    }
    if !key.is_empty() {
        notes.push(Note::new(
            "proxy_key_unknown",
            format!(
                "The proxies before these apps get a key that nobody knows, because the file refers to none: {}.",
                first_named(key)
            ),
            format!(
                "Make one that is shown to you with \"POST /api/v1/organizations/{{organization}}/apps/{}/front-check/proxy-key\" after this was applied, or refer to one in the file.",
                app(key)
            ),
        ));
    }
    notes
}

/// What comes with how apps use SAML, for each of them.
pub fn of_saml(tells: &Tells, is_done: bool) -> Vec<Note> {
    let about = tells.saml.iter();
    let about = about.flat_map(|one| crate::saml::about_planned(one, is_done));
    let anyway = tells.changes.iter().filter(|entry| {
        let mut changes = entry.changes.iter();
        entry.kind == Kind::App
            && changes.any(|one| one.field == "saml.answers_anyway" && one.to == "true")
    });
    let anyway =
        anyway.map(|entry| crate::saml::answered_anyway_by_file(&entry.title, &entry.name));
    about.chain(anyway).collect()
}

/// Which apps have accounts deleted from then on, since "delete" alone does not say how much that is. Whose the
/// workspace is can be said at any time, so it is a condition here and not what is so now.
pub fn of_accounts(tells: &Tells) -> Option<Note> {
    let deletes = tells.changes.iter().filter(|entry| {
        let mut changes = entry.changes.iter();
        entry.kind == Kind::App
            && changes.any(|one| one.field == "provisioning.closing" && one.to == "delete")
    });
    let apps: Vec<_> = deletes
        .map(|entry| called(&entry.title, &entry.name))
        .collect();
    (!apps.is_empty()).then(|| {
        Note::new(
            "accounts_deleted",
            format!(
                "Whoever is to have no account any more in {} has theirs deleted there from then on, with whatever the app deletes along with it. Nothing brings it back. Where nobody has said that an app's workspace is this organization's alone, somebody is asked about each account first.",
                first_of(&apps)
            ),
            "To have them turned off, which can be undone, write closing = \"deactivate\".",
        )
    })
}

fn names(names: &[String]) -> String {
    if names.is_empty() {
        "There are none yet.".to_owned()
    } else {
        format!("There are: {}.", each_named(names).join(", "))
    }
}

/// What the API says of the same by hand.
fn as_by_hand(problem: Problem) -> (Code, String, String) {
    match problem.faults.into_iter().next() {
        Some(one) => (one.code, one.detail, one.fix),
        None => (problem.code, problem.detail, problem.fix),
    }
}

/// The short name of the app that a place such as `apps.wiki.provisioning` is about. No short name has a dot.
fn app_of(at: &str) -> &str {
    at.split('.').nth(1).unwrap_or_default()
}

/// Something in the file that does not fit what is there.
pub fn of_fault(fault: PlanFault) -> Fault {
    let name = fault.at.rsplit('.').next().unwrap_or_default().to_owned();
    let (code, detail, fix) = match fault.why {
        Misfit::OtherOrganization(is) => (
            Code::OtherOrganization,
            format!("The file is for another organization. This one is {}.", named(&is)),
            "Use a key of the organization that the file is for. If it is meant for this one, change the name here.".to_owned(),
        ),
        Misfit::RulesNobodyMeets(why) => (
            Code::RulesNobodyMeets,
            format!("With this nobody could sign in. {why}"),
            format!("Give {name} a value that can be met."),
        ),
        Misfit::RulesUnread => (
            Code::RulesUnreadable,
            "The rules that are stored cannot be read, so it is not clear what the ones that are not in the file would be.".to_owned(),
            "Say all four here: methods, second_step, idle_minutes and longest_hours.".to_owned(),
        ),
        Misfit::NoOwnerLeft => (
            Code::LastOwner,
            "This would leave the organization without an owner.".to_owned(),
            "Name at least one person who is here, such as owner = [\"ada@example.com\"]. Without the line the owners stay as they are.".to_owned(),
        ),
        Misfit::NobodyHere(who) => (
            Code::PersonNotFound,
            format!("Nobody in the organization has the address or id {}. A file names people and does not add them.", quoted(&who)),
            "Check it against \"GET /api/v1/organizations/{organization}/people\". Someone new has to join first, or leave them out until they have.".to_owned(),
        ),
        Misfit::SeveralHere(who) => (
            Code::SeveralPeople,
            format!("Several people here have the address {}, so it does not say who is meant.", quoted(&who)),
            "Give the person's id in place of the address. \"GET /api/v1/organizations/{organization}/people\" lists them with their ids.".to_owned(),
        ),
        Misfit::OwnerByAddress(id, address) => (
            Code::OwnerByAddress,
            format!("This would make whoever is shown here with the address {} an owner, and an admin can change with which address somebody is shown.", quoted(&address)),
            format!("Look at \"GET /api/v1/organizations/{{organization}}/people/{id}\". If that is who you mean, give the id \"{id}\" in place of the address."),
        ),
        Misfit::OwnerCameBack(id, name, left) => (
            Code::OwnerCameBack,
            format!("This would make {} an owner again, who left the organization on {} and came back. Whoever comes back begins with nothing.", quoted(&name), left.date()),
            format!("If they are to be an owner, an owner gives them that once by hand, with \"POST /api/v1/organizations/{{organization}}/people/{id}/roles\" and the role owner. Then the file fits. Otherwise take them out of the list."),
        ),
        Misfit::NoGroup(name, there) => (
            Code::GroupNotFound,
            format!("There is no group {}, here or in the file. {}", quoted(&name), names(&there)),
            if means_everyone(&name) {
                NO_EVERYONE
            } else {
                "Use the short name of a group, or add the group to the file. A person is named by their address."
            }.to_owned(),
        ),
        Misfit::GroupGoes => (
            Code::GroupGoes,
            "This plan removes the group, because this file set it before and does not name it any more.".to_owned(),
            "Put the group back into the file, or take it out here too.".to_owned(),
        ),
        Misfit::NoAppRole(name, there) => (
            Code::RoleNotFound,
            format!("The app has no role {}. {}", quoted(&name), names(&there)),
            "Use one of its roles, or add this one to the roles of the app in the file.".to_owned(),
        ),
        Misfit::TooManyAppRoles(count) => (
            Code::TooManyAppRoles,
            format!("The app would have {count} roles, and an app has at most {MOST_APP_ROLES}."),
            "Leave roles out that nobody needs. Those that are there and not in the file go with \"allow_remove\".".to_owned(),
        ),
        Misfit::PersonTwice(who) => (
            Code::NamedTwice,
            format!("The names of {} are in the file before, by their address or their id.", quoted(&who)),
            "Say them once: leave one of the two tables out.".to_owned(),
        ),
        Misfit::SetByFile(file) => (
            Code::SetByAnotherFile,
            format!("The file {} sets this, and only one file can.", quoted(&file)),
            "Take it out of one of the two. If it moves from that file to this one, take it out there, plan that file with \"let_go\" and apply that, and then plan this one. If this file takes the place of that one altogether, say so: \"takes_over\" with that file's name.".to_owned(),
        ),
        Misfit::KeptByFile(file) => (
            Code::SetByAnotherFile,
            format!("The file {} sets this, so the next plan of that file would change it back.", quoted(&file)),
            "Change it in that file, and plan that under its own name. Or leave it out of this.".to_owned(),
        ),
        Misfit::NothingToRename => (
            Code::NothingToRename,
            "There is nothing with the name before, and nothing with the new one.".to_owned(),
            "Check the name. To add something new, leave \"renamed_from\" out.".to_owned(),
        ),
        Misfit::BothNamesThere => (
            Code::NameTaken,
            "There is one with the name before and another with the new name, so it cannot be renamed.".to_owned(),
            "Choose another name for one of them, or remove one first.".to_owned(),
        ),
        Misfit::OutsideIdTaken(group) => (
            Code::ExternalIdTaken,
            format!("The group {} has this outside id, and it is there only once.", named(&group)),
            "Take it from that group in the same file, with external_id = \"\", or give another.".to_owned(),
        ),
        Misfit::HostTaken(app) => (
            Code::HostTaken,
            format!("The app {} has a front check at this host already.", named(&app)),
            "Give each app a host of its own.".to_owned(),
        ),
        Misfit::NoAddress => (
            Code::SettingMissing,
            "The app would have no address to send people back to after they signed in.".to_owned(),
            "Add redirect_addresses = [\"https://...\"], which the app's documentation calls its redirect URI or callback URL. An app that uses SAML has [apps.NAME.saml] in its place, and one that knows nothing of sign-in a front check.".to_owned(),
        ),
        Misfit::UsesSaml => (
            Code::AppNotOidc,
            "The app signs people in with SAML, and this belongs to OpenID Connect.".to_owned(),
            "Leave it out. How an app uses SAML is under [apps.NAME.saml]. To connect it with OpenID Connect, add it under another name.".to_owned(),
        ),
        Misfit::UsesOidc => (
            Code::AppNotSaml,
            "The app signs people in with OpenID Connect or has a front check, and an app never goes from that to SAML.".to_owned(),
            "Leave this table out. To connect it with SAML, add it under another name.".to_owned(),
        ),
        Misfit::NeededForSaml => (
            Code::SettingMissing,
            format!("A new app that uses SAML needs {name}."),
            if name == "id" {
                "Add id = \"https://...\", with what the app calls itself: its entity id, as its own settings page or metadata has it."
            } else {
                "Add addresses = [{ address = \"https://...\" }], with where the app takes answers: its assertion consumer service (ACS) address."
            }
            .to_owned(),
        ),
        Misfit::NoSamlCertificate => (
            Code::ValueWrong,
            "The app's requests are to be checked, and it has no certificate to check them against, so nobody would get in.".to_owned(),
            "Give the certificate that the app signs with, in PEM, or write checks_requests = false.".to_owned(),
        ),
        Misfit::SamlIdFixed => (
            Code::SamlIdFixed,
            "This app has people with an id of their own, or was said to be another account at its service. That was said of the app with this id, and would be wrong for another one.".to_owned(),
            "Leave the id as it is. For another one, add an app under another name, and take this one out.".to_owned(),
        ),
        Misfit::SamlAddressTaken(app) => (
            Code::SamlAddressTaken,
            format!("The app {} has the same id and one of these addresses, now or after this plan. A request could not be told to be of one of them.", named(&app)),
            "Give each address to the one app that takes answers there. If it moves from that app to this one, take it from there in a plan before this.".to_owned(),
        ),
        Misfit::PublicNeverChanges => (
            Code::NeverChanges,
            "Whether an app can keep a secret is decided when it is added.".to_owned(),
            "Leave it as it is. To change it, add the app under another name and remove this one.".to_owned(),
        ),
        Misfit::PublicHasNoSecret => (
            Code::AppIsPublic,
            "The app is public, so it has no secret and uses PKCE.".to_owned(),
            "Take the secret out of the file.".to_owned(),
        ),
        Misfit::PublicNeedsPkce => (
            Code::ValueWrong,
            "An app without a secret has nothing but PKCE to show that it is the one that asked.".to_owned(),
            "Leave pkce_required out, or make it true.".to_owned(),
        ),
        Misfit::NotProvisioned => {
            let app = app_of(&fault.at);
            (
                Code::AppNotProvisioned,
                "Hallkeep does not look after the accounts in this app yet. A file cannot begin it: that takes a token, which goes into no file.".to_owned(),
                format!("First plan and apply the file without [{}]. Then connect the app with \"PATCH /api/v1/organizations/{{organization}}/apps/{app}/provisioning\", with the address and a token that the app gives for SCIM. Then plan and apply the file with that table.", fault.at),
            )
        }
        Misfit::ProvisionedElsewhere(is) => {
            let app = app_of(&fault.at);
            (
                Code::ValueWrong,
                format!("The app is connected at {}. A file cannot move it to another address: that takes the token once more, and what is known of the accounts there is forgotten.", quoted(&is)),
                format!("Write the address that is there, or leave the line out. To move the app, use \"PATCH /api/v1/organizations/{{organization}}/apps/{app}/provisioning\" with the address and the token, and then write that address here."),
            )
        }
        Misfit::NotOpenHere => (
            Code::NotOpenHere,
            "The app is closed to its own organization, so nobody here can be given access.".to_owned(),
            "Leave \"access\" out, or open the app to its own organization again.".to_owned(),
        ),
        Misfit::NoOpenedApp => (
            Code::AppNotFound,
            "No app of another organization with this id is open here.".to_owned(),
            "\"GET /api/v1/organizations/{organization}/apps-from-others\" lists those that are, with their ids. The organization's own apps are under [apps.NAME].".to_owned(),
        ),
        Misfit::SignUpBegunByHand(app) => (
            Code::SignUpByHand,
            "The first time, turning this on makes an organization for whoever signs up and invites its owner. A file does not do that.".to_owned(),
            format!("Write \"open = false\" here and apply the file, so that only those can sign up from the start whom it says. Then turn it on once by hand, with \"POST /api/v1/organizations/{{organization}}/apps/{app}/sign-up\" and an \"owner\", or \"hallkeep app sign-up {app} --owner ADDRESS\". After that \"open = true\" fits."),
        ),
        Misfit::HasToKeepApart(of) => (
            Code::HasToKeepApart,
            settings::has_to_keep_apart(&of.0, &of.1),
            "Have the app keep what it has by \"organization\", which it is told with each person who signs in. The library for apps shows how. Then say so with keeps_apart = true beside this.".to_owned(),
        ),
        Misfit::DoesNotKeepApart => (
            Code::HasToKeepApart,
            "Whoever signs up makes an organization of their own now, and goes on doing so: saying that the app does not keep its customers apart does not stop it.".to_owned(),
            "Write open = false, and nobody new signs up. Or write own = false, and whoever signs up from then on goes into one organization with all others.".to_owned(),
        ),
        Misfit::MadeBySigningUp => (
            Code::MadeBySigningUp,
            "This organization was made by somebody who signed up, or as a customer of such an organization. Whoever signs up to one of its apps cannot make an organization of their own.".to_owned(),
            "Leave \"own\" out. Whoever signs up goes into one organization then.".to_owned(),
        ),
        Misfit::NobodySaysYes => (
            Code::NobodySaysYes,
            "Whoever signs up to this app makes an organization of their own, and nobody else is there to say yes to them.".to_owned(),
            "Leave this out, or write own = false to have everybody go into one organization.".to_owned(),
        ),
        Misfit::NoOutsideLogin => (
            Code::OutsideLoginNotFound,
            "The organization has no outside login with this id, or has it no more.".to_owned(),
            "\"GET /api/v1/organizations/{organization}/outside-logins\" lists those there are. A new one is named by its title, as in [outside_logins.\"Google\"].".to_owned(),
        ),
        Misfit::SeveralLogins(title) => (
            Code::NameTaken,
            format!("Several outside logins here are called {}, so it does not say which one is meant.", quoted(&title)),
            "Name it by its id in place of the title. \"GET /api/v1/organizations/{organization}/outside-logins\" lists them with their ids.".to_owned(),
        ),
        Misfit::LoginRenamed(all) => {
            let called: Vec<_> = all.iter().map(|one| quoted(&one.text())).collect();
            // Of several it is for them to say which one it was.
            let (one, that_one, both) = match called.as_slice() {
                [one] => (one.as_str(), "that one", "both"),
                _ => ("\"TITLE\"", "each of those", "all"),
            };
            (
                Code::OutsideLoginRenamed,
                format!("No outside login has this title. This file set {}, of the same kind, and does not name it any more: somebody gave it another title, or it was left out of the file. A new one would be another login, to which nobody is connected.", first_of(&called)),
                format!("To keep the title that it has now, write [outside_logins.{one}] here. To give it this title again, add renamed_from = {one}. If this is another login, name {that_one} here too, [outside_logins.{one}], and {both} stay. Only to have {that_one} removed, with everybody's connection to it, take this one out, plan the file with \"allow_remove\", apply that, and then add it."),
            )
        }
        Misfit::LoginTwice => (
            Code::NamedTwice,
            "This outside login is in the file before, by its title or by its id.".to_owned(),
            "Say it once: leave one of the two tables out.".to_owned(),
        ),
        Misfit::LoginOfKind(kind) => (
            Code::NeverChanges,
            format!("This outside login is of the kind {}, and that never changes: another server has other people.", kind.as_str()),
            "Leave the kind as it is. For another server, add another login under another title.".to_owned(),
        ),
        Misfit::NeededForLogin => (
            Code::SettingMissing,
            "A new outside login of the kind open_id has to say which server it leads to.".to_owned(),
            "Add issuer = \"https://login.example.com\", with what that server calls itself, letter for letter. For one that is there already, check its title.".to_owned(),
        ),
        Misfit::LoginOnByOwner(there) => (
            Code::OutsideLoginByOwner,
            "No file turns an outside login on. Whoever runs the other server can come in as anybody who is connected, an owner too, so an owner does that who is there and reads what it does.".to_owned(),
            match there {
                Some(id) => format!("Leave \"enabled\" out here. Once somebody has tried the login, an owner turns it on, signed in, on the page /console/{{organization}}/settings?open=outside.{id}. After that \"enabled = true\" fits."),
                None => "Leave \"enabled\" out here and apply the file. Then give the login its secret and try it, and an owner turns it on, signed in, on its page in the console, under Settings. After that \"enabled = true\" fits.".to_owned(),
            },
        ),
        Misfit::OutsideLogin(OutsideLoginFailure::IsOn) => (
            Code::OutsideLoginIsOn,
            "People sign in by this outside login, so only its title can be changed.".to_owned(),
            "Leave the rest as it is. Or write \"enabled = false\" beside it: then it is turned off first, and everybody who is signed in by it alone is out. An owner turns it on again once somebody has tried it.".to_owned(),
        ),
        // What is wrong with one is the same as when it is set by hand.
        Misfit::OutsideLogin(why) => as_by_hand(why.into()),
        Misfit::LoginOpenTo(login, app) => (
            Code::OutsideLoginIsOpen,
            format!("It is open to the customers of {}. Every account that their people connected goes with it for good, and whether there are any is not known here.", quoted(&app.title)),
            format!("To keep them, leave the login in the file, with \"enabled = false\" when nobody is to come in by it. To remove it all the same, close it first with \"DELETE /api/v1/organizations/{{organization}}/outside-logins/{login}/customers-of/{}\".", app.name),
        ),
        Misfit::OnlyOutsideByOwner => {
            as_by_hand(OrganizationFailure::from(OnlyOutside::ByOwner).into())
        }
        Misfit::OnlyLoginOfApp => as_by_hand(OrganizationFailure::RulesShutOutOwners.into()),
        Misfit::SecondStepWithOutside => (
            Code::OutsideLoginSecondStep,
            "People sign in by an outside login, and nobody is asked for a second step who comes by it. So this rule would promise what does not hold.".to_owned(),
            format!("{} Or turn the login off in the same file, with \"enabled = false\".", crate::outside_logins::WITHOUT_A_SECOND_STEP),
        ),
        Misfit::OutsideStillOn => (
            Code::OutsideLoginIsOn,
            "An outside login is on, and its button would lead to a page that lets nobody in.".to_owned(),
            "Leave \"outside_login\" among the methods. To have nobody come by it any more, turn the login off in the same file, with \"enabled = false\".".to_owned(),
        ),
        Misfit::OutsideGoesOff => (
            Code::RulesNobodyMeets,
            "This plan turns the last outside login off, and these methods still have \"outside_login\", by which nobody could come in any more.".to_owned(),
            "Take \"outside_login\" out of the methods.".to_owned(),
        ),
        Misfit::NoHost => (
            Code::SettingMissing,
            "A new front check has to say where people open the app.".to_owned(),
            format!("Add {name} = \"wiki.example.com\", with the host that people open."),
        ),
    };
    at(Fault::new(fault.at, code, detail, fix), fault.spot)
}

/// With its place in the file, unless the file has none for it.
pub fn at(fault: Fault, spot: Spot) -> Fault {
    let there = spot.line > 0;
    Fault {
        line: there.then_some(spot.line),
        column: there.then_some(spot.column),
        ..fault
    }
}
