//! What a plan warns of: what comes with a change and does not show in it. Each of these is said in the
//! help of the same change by itself as well, and whoever writes a new one there adds it here.

use hallkeep_core::{Change, Does, Kind, Outlasting, PlanEntry, SIGN_UP_DOMAINS, SIGN_UP_OPEN};

use super::words::{NAMED, called, first_of, listed, login, named, quoted};
use crate::shown::Note;

struct Warning {
    code: &'static str,
    kind: Kind,
    field: &'static str,
    /// What to say of one such change. None when it is of no concern.
    one: fn(&PlanEntry, &Change) -> Option<String>,
    /// Before all of them and after.
    detail: [&'static str; 2],
    fix: &'static str,
}

const WARNINGS: [Warning; 13] = [
    Warning {
        code: "log_shortened",
        kind: Kind::Organization,
        field: "audit_kept_days",
        one: |_, change| {
            let days = |text: &str| text.parse::<u32>().ok();
            (days(&change.to)? < days(&change.from)?).then(|| change.to.clone())
        },
        detail: [
            "What is older than ",
            " days goes from the audit log for good. A longer time does not bring it back.",
        ],
        fix: "What you may need of it has to be saved beforehand, with \"GET /api/v1/organizations/{organization}/audit-log/export\".",
    },
    Warning {
        code: "group_renamed",
        kind: Kind::Group,
        field: "name",
        one: renamed,
        detail: [
            "Apps are told the groups of a person by their short names, so from the next sign-in on they get the new one: ",
            ". Another file or a command that uses the old one does not find it any more.",
        ],
        fix: "Look for the old name in the settings of your apps and in your other files, and change it there at the same time.",
    },
    Warning {
        code: "app_renamed",
        kind: Kind::App,
        field: "name",
        one: renamed,
        detail: [
            "Commands and files that use the old short name do not find the app any more: ",
            ".",
        ],
        fix: "Change it there too. The app itself knows nothing of its short name here.",
    },
    Warning {
        code: "app_role_renamed",
        kind: Kind::AppRole,
        field: "name",
        one: |entry, change| {
            let app = quoted(entry.of.as_deref().unwrap_or_default());
            Some(format!("{} in {app}", renamed(entry, change)?))
        },
        detail: [
            "Apps are told the new name of a role from the next sign-in on: ",
            ". Another file or a command that uses the old one does not find it any more, also in other organizations that the app is open to.",
        ],
        fix: "Give the role the same name in the settings of the app itself and in the other files, and tell the other organizations.",
    },
    Warning {
        code: "strangers_sign_up",
        kind: Kind::App,
        field: SIGN_UP_OPEN,
        one: |entry, change| (change.to == "true").then(|| of_app(entry)),
        detail: [
            "People whom nobody invited sign up to these apps by themselves, within what is set of their domains and of waiting for a yes: ",
            ". That includes people whose membership here you ended. They come as somebody new.",
        ],
        fix: "Say in the file which domains count and whether they wait, or leave \"open\" out. What is set now is in \"GET /api/v1/organizations/{organization}/apps/{app}/sign-up\".",
    },
    Warning {
        code: "any_address_signs_up",
        kind: Kind::App,
        field: SIGN_UP_DOMAINS,
        one: |entry, change| change.to.is_empty().then(|| of_app(entry)),
        detail: [
            "No domain is named any more, so whoever has any address can sign up to these apps while that is on: ",
            ".",
        ],
        fix: "To let nobody sign up, write open = false. To let in fewer, name the domains that count.",
    },
    Warning {
        code: "redirect_address_goes",
        kind: Kind::App,
        field: "redirect_addresses",
        one: |entry, change| {
            let is: Vec<_> = change.to.split(' ').collect();
            let gone = change.from.split(' ').filter(|one| !is.contains(one));
            let gone: Vec<_> = gone.filter(|one| !one.is_empty()).map(quoted).collect();
            let first = gone.get(..NAMED).unwrap_or(&gone);
            (!gone.is_empty()).then(|| format!("{} from {}", listed(first), of_app(entry)))
        },
        detail: [
            "People are not sent back to these addresses after they signed in, so whoever begins there is refused: ",
            ".",
        ],
        fix: "See to it that the app does not use them any more, or keep them in the file.",
    },
    Warning {
        code: "pkce_not_required",
        kind: Kind::App,
        field: "pkce_required",
        one: |entry, change| (change.to == "false").then(|| of_app(entry)),
        detail: [
            "Without PKCE a stolen code can be used by someone else, and it is no longer asked of ",
            ".",
        ],
        fix: "Do this only for an app that cannot use it.",
    },
    Warning {
        code: "refresh_tokens_stop",
        kind: Kind::App,
        field: "offline_access",
        one: |entry, change| {
            (change.to == "false" && !change.from.is_empty()).then(|| of_app(entry))
        },
        detail: [
            "The refresh tokens that these apps hold work no more, so what they do while nobody is there stops: ",
            ".",
        ],
        fix: "People have to sign in there again. If the app needs them, leave offline_access as it is.",
    },
    Warning {
        code: "sign_out_not_told",
        kind: Kind::App,
        field: "tell_sign_out_address",
        one: |entry, change| change.to.is_empty().then(|| of_app(entry)),
        detail: [
            "These apps are no longer told that someone signed out or lost access, so people can stay in them until they ask Hallkeep again: ",
            ".",
        ],
        fix: "Keep the address in the file if the app still takes them.",
    },
    Warning {
        code: "front_check_host_changed",
        kind: Kind::FrontCheck,
        field: "host",
        one: |entry, change| (!change.from.is_empty()).then(|| of_app(entry)),
        detail: [
            "The host of the front check is another, so everyone signs in anew, and nobody comes in by the old one: ",
            ".",
        ],
        fix: "Let the new host lead to the app's proxy beforehand.",
    },
    Warning {
        code: "proxy_networks_changed",
        kind: Kind::FrontCheck,
        field: "proxy_networks",
        one: |entry, change| {
            let asked = entry.does == Does::Change && !change.to.is_empty();
            asked.then(|| format!("{} from {}", of_app(entry), quoted(&change.to)))
        },
        detail: [
            "A proxy that asks from anywhere else is refused, and nobody opens the app through it: ",
            ".",
        ],
        fix: "Check from which address Hallkeep sees the proxy.",
    },
    Warning {
        code: "sent_headers_taken",
        kind: Kind::FrontCheck,
        field: "refuse_sent_headers",
        one: |entry, change| (change.to == "false").then(|| of_app(entry)),
        detail: [
            "A request that arrives with one of Hallkeep's own headers is let through. If the proxy does not remove those, anyone can say that they are someone else in ",
            ".",
        ],
        fix: "See to it that the proxy removes them, or leave refuse_sent_headers out.",
    },
];

fn of_app(entry: &PlanEntry) -> String {
    called(&entry.title, &entry.name)
}

fn renamed(_: &PlanEntry, change: &Change) -> Option<String> {
    Some(format!(
        "{} becomes {}",
        named(&change.from),
        named(&change.to)
    ))
}

/// What signing out of Hallkeep leaves in these apps, which takes two settings.
pub fn outlasting(apps: &[Outlasting]) -> Vec<Note> {
    let some_of = |from_now_on: bool| {
        let some = apps.iter().filter(|app| app.from_now_on == from_now_on);
        let some: Vec<_> = some.map(|app| called(&app.title, &app.name)).collect();
        (!some.is_empty()).then(|| first_of(&some))
    };
    let begins = some_of(true).map(|apps| {
        Note::new(
            "sign_out_outlasted",
            format!("The refresh tokens of these apps go on working when someone signs out of Hallkeep: {apps}. This counts for those who sign in to the app from then on."),
            "Do this only for an app that works for people while they are away.",
        )
    });
    let ceases = some_of(false).map(|apps| {
        Note::new(
            "sign_out_outlasted_before",
            format!("The refresh tokens of these apps stop again when someone signs out of Hallkeep: {apps}. This counts for those who sign in to the app from then on. Whoever signed in before keeps one that goes on working."),
            "To end those too, turn the app off and on again. That signs everyone out of it.",
        )
    });
    begins.into_iter().chain(ceases).collect()
}

/// What comes with outside logins, of which a file sets everything but the secret and that they are on.
pub fn outside(changes: &[PlanEntry]) -> Vec<Note> {
    let some = |does: Does, is: fn(&PlanEntry) -> bool| {
        let all = changes.iter();
        let all = all.filter(|one| (one.kind, one.does) == (Kind::OutsideLogin, does) && is(one));
        let all: Vec<_> = all.map(|one| login(&one.title, &one.name)).collect();
        (!all.is_empty()).then(|| first_of(&all))
    };
    let has = |entry: &PlanEntry, field: &str, to: &str| {
        let mut changes = entry.changes.iter();
        changes.any(|one| one.field == field && one.to == to)
    };
    fn goes_off(entry: &PlanEntry) -> bool {
        entry.changes.iter().any(|one| one.field == "enabled")
    }
    let has_everybody =
        |entry: &&PlanEntry| entry.kind == Kind::OutsideLogin && has(entry, "lets_in", "everybody");
    let everybody = changes.iter().filter(has_everybody);
    let everybody: Vec<_> = everybody.map(|one| login(&one.title, &one.name)).collect();
    let off = some(Does::Change, goes_off).map(|logins| {
        Note::new(
            "outside_login_goes_off",
            format!("Whoever has no other way to sign in than these cannot sign in from then on, and is out at once: {logins}."),
            "See beforehand who that is, with \"GET /api/v1/organizations/{organization}/outside-logins/{outside_login}/let-in\", and have them set up a passkey on their own page at /ways-in. A file does not turn one on again: an owner does.",
        )
    });
    let gone = some(Does::Remove, |_| true).map(|logins| {
        Note::new(
            "outside_login_goes",
            format!("Whoever is connected to these is connected no more, also when a login like it is added again: {logins}. A new one has another return address, and gets its secret and is tried anew."),
            "To keep one and only have nobody come in by it, leave it in the file with \"enabled = false\".",
        )
    });
    let new = some(Does::Add, |_| true).map(|logins| {
        Note::new(
            "outside_login_to_be_tried",
            format!("Nobody comes in by these until they were tried and an owner turned them on: {logins}. What the other server gives out as a secret is in no file."),
            "Once this was applied, \"GET /api/v1/organizations/{organization}/outside-logins\" says what each still needs and where it is tried. A secret is given with \"PATCH /api/v1/organizations/{organization}/outside-logins/{outside_login}\".",
        )
    });
    let again = some(Does::Change, |entry| {
        let counts = |one: &Change| !matches!(one.field.as_str(), "title" | "enabled");
        entry.changes.iter().any(counts)
    });
    let again = again.map(|logins| {
        Note::new(
            "outside_login_tried_again",
            format!("With another setting than before these count as not tried: {logins}."),
            "Somebody tries each again before an owner can turn it on.",
        )
    });
    let another = some(Does::Change, |entry| {
        let is_another = |one: &Change| one.field == "client_id" && !one.from.is_empty();
        entry.changes.iter().any(is_another)
    });
    let another = another.map(|logins| {
        Note::new(
            "outside_login_other_client",
            format!("Some servers call the same person otherwise for each client. Then whoever is connected to these has to connect again, and nobody whose membership you ended is known again when they come by them: {logins}."),
            "With another client ID, let in only people who are here or were invited: lets_in = \"here_or_invited\". Unless you know that the server calls people the same.",
        )
    });
    let everybody = (!everybody.is_empty()).then(|| {
        Note::new(
            "everybody_joins",
            format!(
                "Everybody who comes by these joins as a plain member once they are on, without an invitation: {}.",
                first_of(&everybody)
            ),
            "To let in only people who are here or were invited, write lets_in = \"here_or_invited\".",
        )
    });
    let notes = [off, gone, new, again, another, everybody];
    notes.into_iter().flatten().collect()
}

/// One note for each of these that the changes give reason to.
pub fn warnings(changes: &[PlanEntry]) -> Vec<Note> {
    let notes = WARNINGS.iter().filter_map(|warning| {
        let all = changes
            .iter()
            .filter(|entry| entry.kind == warning.kind && entry.does != Does::Remove)
            .flat_map(|entry| entry.changes.iter().map(move |change| (entry, change)))
            .filter(|(_, change)| change.field == warning.field)
            .filter_map(|(entry, change)| (warning.one)(entry, change));
        let mut first: Vec<String> = Vec::new();
        let mut more = 0_usize;
        for one in all {
            if first.len() < NAMED {
                first.push(one);
            } else {
                more += 1;
            }
        }
        if first.is_empty() {
            return None;
        }
        if more > 0 {
            first.push(format!("{more} more"));
        }
        let [before, after] = warning.detail;
        let detail = format!("{before}{}{after}", listed(&first));
        Some(Note::new(warning.code, detail, warning.fix))
    });
    notes.collect()
}
