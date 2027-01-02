//! What a change of a setting comes to, in sentences for someone who never saw its name. The words for
//! each are here and nowhere else.

use hallkeep_core::{
    Change, NEED_APPROVAL, PASSWORD_FOR, RolesTold, SIGN_UP_DOMAINS, SIGN_UP_OPEN, SIGN_UP_OWN,
    SIGN_UP_WAITS, TakenBecause, host_in, reaches_further,
};

use crate::plans::words::{count, listed, quoted};

/// Each in a sentence of its own, with what it was before.
pub fn say(changes: &[Change]) -> String {
    let each = changes.iter().map(|change| {
        let (now, before) = one(change);
        now + &before.map_or_else(String::new, |before| format!(" Before: {before}."))
    });
    each.collect::<Vec<_>>().join(" ")
}

/// The same of something new, which was nothing before.
pub fn say_of_new(changes: &[Change]) -> String {
    let each = changes.iter().map(|change| one(change).0);
    each.collect::<Vec<_>>().join(" ")
}

/// What a change of the sign-in rules comes to for people, as Settings says it beside the rules.
pub fn what_rules_mean(changes: &[Change]) -> Vec<String> {
    let mut says = Vec::new();
    for change in changes {
        match (change.field.as_str(), change.to.as_str()) {
            ("methods", to) => {
                let stays: Vec<_> = to.split(", ").collect();
                let gone = change.from.split(", ").filter(|way| !stays.contains(way));
                let gone: Vec<_> = gone.filter(|way| !way.is_empty()).collect();
                if !gone.is_empty() {
                    says.push(format!(
                        "Signing in with {} no longer counts. Whoever has only that may not get in any more and would then need a recovery.",
                        methods(&gone.join(", "))
                    ));
                }
            }
            ("second_step", "true") => says.push("Whoever has no passkey and no second step may not get in any more and would then need a recovery.".to_owned()),
            ("second_step", _) => says.push("Where a password or a code by mail is taken, that alone lets people in.".to_owned()),
            _ => {}
        }
    }
    says
}

/// A sign-in rule by name, and what it says as it stands, for where what is now stands beside what would be.
/// None for what is no rule of those.
pub fn rule(field: &str, value: &str) -> Option<(&'static str, String)> {
    Some(match field {
        "methods" => ("Ways to sign in", methods(value)),
        "second_step" if value == "true" => (
            "A second step",
            "asked of whoever signs in without a passkey".to_owned(),
        ),
        "second_step" => ("A second step", "not asked of anyone".to_owned()),
        "idle_minutes" => ("Signs in again when away for", time(value, 1)),
        "longest_hours" => ("Signs in again in any case after", time(value, 60)),
        _ => return None,
    })
}

/// The word that lets everybody who signs up make an organization of their own, said to whoever is asked for a yes.
pub const APART: &str = " Whoever asks for this says that the app keeps its customers apart by \"organization\". If it does not, whoever signs up can see or change what other customers have there, and whoever was ended gets back what they had.";

/// Of the roles of an app that has each who signs up make an organization of their own.
pub const NO_ROLE_OF_OTHERS: &str = "So no role may open anything of another customer, or of yours. Your own people are those of your organization's id.";
pub const TAKES_THIS_ROLE: &str =
    "Whoever signs up to this app owns their organization, and can give themselves this role too.";

/// Their titles, and how many more there are.
pub fn named_roles(roles: &RolesTold) -> Vec<String> {
    let mut named: Vec<_> = roles.titles.iter().map(|title| quoted(title)).collect();
    if roles.more > 0 {
        named.push(format!("{} more", roles.more));
    }
    named
}

/// Why nobody makes an organization of their own by signing up to an app of which nobody has said more.
pub fn has_to_keep_apart(app: &str, roles: &RolesTold) -> String {
    format!(
        "Whoever signs up would make an organization of their own, and nobody has said that the app keeps its customers apart. The app knows a person by the same id in each of them. If it does not keep them apart, whoever signs up can see or change what other customers have there, and whoever was ended gets back what they had. {}",
        every_role(app, roles)
    )
}

/// What whoever signs up to such an app becomes there, with the roles that it has now.
pub fn every_role(app: &str, roles: &RolesTold) -> String {
    let these = match named_roles(roles) {
        named if named.is_empty() => String::new(),
        named => format!(" In {} these are: {}.", quoted(app), listed(&named)),
    };
    format!(
        "Whoever signs up owns their organization, and can give themselves every role that the app has.{these} {NO_ROLE_OF_OTHERS}"
    )
}

/// Whose addresses can sign up to an app, by the domains with a space between two.
fn at_domains(domains: &str) -> String {
    let all: Vec<_> = domains.split_whitespace().map(quoted).collect();
    match all.as_slice() {
        [] => "Whoever has any address".to_owned(),
        all => format!("Only whoever has an address at {}", either(all)),
    }
}

/// One of these.
pub fn either(all: &[String]) -> String {
    match all {
        [first @ .., last] if !first.is_empty() => format!("{} or {last}", first.join(", ")),
        all => all.concat(),
    }
}

/// What a front check does that refuses no visitor for Hallkeep's own headers.
pub(crate) const SENT_HEADERS_TAKEN: &str = "A request that brings one of Hallkeep's own headers is let through. If its proxy does not remove them, anyone can say that they are somebody else.";

/// What it is, and what it was where that is not said with it.
fn one(change: &Change) -> (String, Option<String>) {
    let (from, to) = (change.from.as_str(), change.to.as_str());
    let on = to == "true";
    // A file has no part for the connection.
    let field = change.field.as_str();
    let begins = match field.strip_prefix("oidc.").unwrap_or(field) {
        "idle_minutes" => {
            let now = format!("Whoever is away for {} signs in again.", time(to, 1));
            return (now, Some(time(from, 1)));
        }
        "longest_hours" => {
            let now = format!(
                "After {} everyone signs in again in any case.",
                time(to, 60)
            );
            return (now, Some(time(from, 60)));
        }
        "password" if let Some(server) = to.strip_prefix(PASSWORD_FOR) => {
            let now = format!(
                "The password is given for the mail server {}.",
                quoted(server)
            );
            return (now, None);
        }
        "audit_kept_days" => {
            let now = format!("The audit log is kept for {}.", time(to, 24 * 60));
            return (now, Some(time(from, 24 * 60)));
        }
        SIGN_UP_OPEN => {
            let now = match on {
                true => "People whom nobody invited can sign up by themselves.",
                false => "Nobody new can sign up. Whoever has signed up stays.",
            };
            return (now.to_owned(), None);
        }
        SIGN_UP_DOMAINS => {
            let now = format!("{} can sign up.", at_domains(to));
            return (now, Some(at_domains(from)));
        }
        SIGN_UP_WAITS => {
            let is = |waits| match waits {
                true => "waits for a yes there before they can open it",
                false => "can open it at once",
            };
            let now = format!("Whoever signs up {}.", is(on));
            return (now, Some(is(from == "true").to_owned()));
        }
        // Whoever is asked hears what was said, since all of it rests on that.
        SIGN_UP_OWN => {
            let is = |own| match own {
                true => "makes an organization of their own and owns it",
                false => "goes into one organization with all others",
            };
            let word = if on { APART } else { "" };
            let now = format!("Whoever signs up {}.{word}", is(on));
            return (now, Some(is(from == "true").to_owned()));
        }
        "colour" if to.is_empty() => {
            return (
                "No colour is set any more.".to_owned(),
                Some(from.to_owned()),
            );
        }
        "colour" => {
            let before = (!from.is_empty()).then(|| from.to_owned());
            return (format!("The colour is {to}."), before);
        }
        // What a picture is named says nothing to anybody: the page that asks shows both.
        part @ ("picture" | "picture_dark") => {
            let what = match part {
                "picture" => "The picture",
                _ => "The picture for dark screens",
            };
            let now = match (from.is_empty(), to.is_empty()) {
                (_, true) => "is shown no more",
                (true, false) => "is new",
                (false, false) => "is another one",
            };
            return (format!("{what} {now}."), None);
        }
        "line" => {
            let now = if to.is_empty() {
                "No line of text is set any more.".to_owned()
            } else {
                format!("The line of text says {}.", quoted(to))
            };
            return (now, (!from.is_empty()).then(|| quoted(from)));
        }
        part @ ("help_address" | "terms_address" | "privacy_address") => {
            let what = match part {
                "help_address" => "help",
                "terms_address" => "the terms",
                _ => "the privacy notice",
            };
            let now = if to.is_empty() {
                format!("There is no link to {what} set any more.")
            } else {
                format!("The link to {what} leads to {}.", quoted(to))
            };
            return (now, (!from.is_empty()).then(|| quoted(from)));
        }
        "methods" => {
            let now = format!("To sign in, people can use {}.", methods(to));
            return (now, Some(methods(from)));
        }
        // Their ids say nothing to whoever reads this, and the page of the rules has the names.
        "owners_with_passkey" => {
            let named = |ids: &str| ids.split(", ").filter(|id| !id.is_empty()).count();
            let now = match named(to) {
                0 => "No owner is named any more who comes in with a passkey where nobody else does.".to_owned(),
                1 => "Where everybody else has to come through the outside login, 1 owner comes in with a passkey as well.".to_owned(),
                many => format!(
                    "Where everybody else has to come through the outside login, {many} owners come in with a passkey as well."
                ),
            };
            return (now, Some(named(from).to_string()));
        }
        "rules" => return alone("The rules before could not be read."),
        // Which ways people have is another setting, so neither sentence names one that may be off.
        "second_step" if on => {
            return alone("A second step is asked of whoever signs in without a passkey.");
        }
        "second_step" => return alone("No second step is asked of anyone."),
        NEED_APPROVAL if on => return alone("Agents ask a person before a risky change."),
        NEED_APPROVAL => return alone("Agents make risky changes without asking anyone."),
        "saml.attribute" | "saml.attributes" => return told(from, to),
        "saml.name_from" | "saml.naming.from" => {
            let now = format!("It knows people by {}.", source(to));
            return (now, Some(source(from)));
        }
        "saml.signed" => {
            let now = format!("What it is told is signed: {}.", signed(to));
            return (now, Some(signed(from)));
        }
        "saml.answers_anyway" if on => {
            return alone(
                "If it asks for a second step, for another way to sign in or for another kind of name, people get in without that, unless the organization's own rules ask for it.",
            );
        }
        "saml.another_account" => {
            return alone(
                "It is another account at its service than the other apps with its id, with people of its own.",
            );
        }
        "saml.answers_anyway" => {
            return alone(
                "Nobody gets in without the way to sign in and the kind of name that it asks for.",
            );
        }
        // These say what is asked no more. The other way round is told as any setting is.
        "saml.checks_requests" if to == "false" => {
            return alone(
                "A request to sign in to it is taken from then on without the app having signed it.",
            );
        }
        "pkce_required" if to == "false" => {
            return alone(
                "It gets people in without proving that it began the sign-in itself (PKCE).",
            );
        }
        "outlasts_sign_out" if on => {
            return alone(
                "With refresh tokens, whoever signs out of Hallkeep stays signed in to it.",
            );
        }
        "proxy_networks" if reaches_further(from, to) => {
            let now = match to {
                "" => "anywhere".to_owned(),
                _ => to.replace(' ', ", "),
            };
            let now = format!("Its proxy is believed from more places than before: from {now}.");
            return (now, None);
        }
        "tell_sign_out_address" if to.is_empty() && !from.is_empty() => {
            return alone(
                "It is not told any more when somebody signs out, so they can stay signed in to it.",
            );
        }
        "tell_sign_out_address" if !from.is_empty() => {
            let now = format!(
                "It is told at {} that somebody signed out, and no longer at {}. If nothing there ends their sign-in, they can stay signed in to it.",
                quoted(to),
                quoted(from)
            );
            return (now, None);
        }
        "refuse_sent_headers" if to == "false" => {
            return alone(SENT_HEADERS_TAKEN);
        }
        "provisioning.closing" if to == "delete" => {
            return alone(
                "Whoever is to have no account in it any more has theirs deleted there, with whatever the app deletes along with it.",
            );
        }
        "provisioning.closing" => {
            return alone(
                "Whoever is to have no account in it any more has theirs deactivated there, and nothing is deleted.",
            );
        }
        "provisioning.puts_right" if on => {
            return alone(
                "What is found to differ in the app at night is put right without asking anyone.",
            );
        }
        "provisioning.own_workspace" if on && from == "true" => {
            return alone(
                "An owner says too that its workspace is this organization's alone. From then on that counts for the accounts of owners as well: whoever of them loses this app here has theirs turned off or deleted without being asked about, also if somebody outside this organization uses it.",
            );
        }
        "provisioning.own_workspace" if on => {
            return alone(
                "Somebody says that its workspace is this organization's alone. Accounts of whoever loses this app here are then turned off or deleted without asking, also if somebody outside this organization uses them.",
            );
        }
        "provisioning.own_workspace" => {
            return alone(
                "Nobody says any more that its workspace is this organization's alone. Whoever loses this app here is asked about, and none of their accounts is deleted.",
            );
        }
        "provisioning.closes" => {
            let now = match to {
                "1" => "1 account that waits for that is turned off by it.".to_owned(),
                many => format!("Up to {many} accounts that wait for that are turned off by it."),
            };
            return (now, None);
        }
        "provisioning.deletes" => {
            let now = match to {
                "1" => "1 account that waits for that is turned off or deleted by it, with whatever the app deletes along with it. Nothing brings it back once it is deleted.".to_owned(),
                many => format!(
                    "Up to {many} accounts that wait for that are turned off or deleted by it, with whatever the app deletes along with them. Nothing brings back what is deleted."
                ),
            };
            return (now, None);
        }
        "provisioning.puts_right" => {
            return alone("What is found to differ in the app at night is only shown.");
        }
        "provisioning.token" => {
            return alone("Hallkeep gets another token to look after the accounts in it.");
        }
        "provisioning.known" => {
            let people = match from {
                "1" => "1 person".to_owned(),
                many => format!("{many} people"),
            };
            let now = format!(
                "What is known of the accounts of {people} in it is forgotten, with each yes that was given to them. Hallkeep closes none of them after that, also not for people who have left."
            );
            return (now, None);
        }
        "provisioning.address" if to.is_empty() => {
            return alone(
                "Hallkeep looks after the accounts in it no more. All of them stay as they are.",
            );
        }
        "provisioning.address" => "Where Hallkeep looks after the accounts in it",
        "provisioning.external_ids" => {
            let now = format!(
                "The id that Hallkeep gives an account in it is {}.",
                ids(to)
            );
            return (now, Some(ids(from)));
        }
        "provisioning.finds_by_address" => {
            let now = format!("It finds an account by its address {}.", finds(to));
            return (now, Some(finds(from)));
        }
        "provisioning.changes" => {
            let now = format!("It is told a change of an account {}.", tells(to));
            return (now, Some(tells(from)));
        }
        "provisioning.keeps_user_name" => "It keeps the user name that it is told",
        "provisioning.finds_by_external_id" => {
            "It finds an account by the id that Hallkeep gave it"
        }
        "provisioning.closed_holds_address" => {
            "A deactivated account in it still holds its address"
        }
        "provisioning.groups" => "It has groups that Hallkeep could fill",
        "provisioning.plain_json" => "It wants plain JSON",
        "saml.person_id" => "What they are called there",
        "saml.id" => "What it calls itself",
        "saml.addresses" => "Where people are sent after signing in",
        "saml.address_numbers" | "saml.addresses.number" => "The numbers of these addresses",
        "saml.certificates" => "The certificates that it signs its requests with",
        // Of an outside login.
        "only_domain" => {
            let is = |domain: &str| match domain {
                "" => "Every account at Google comes as far as the door.".to_owned(),
                domain => format!("Only accounts of {} at Google are let in.", quoted(domain)),
            };
            return (is(to), Some(is(from).trim_end_matches('.').to_owned()));
        }
        "only_with" => {
            let is = |only: &str| match only {
                "" => "Every account there comes as far as the door.".to_owned(),
                only => format!("Only accounts with {} are believed.", quoted(only)),
            };
            return (is(to), Some(is(from).trim_end_matches('.').to_owned()));
        }
        "lets_in" => {
            let is = |who: &str| match who {
                "everybody" => "Everybody who comes by it joins as a plain member.",
                _ => "Only people who are here or were invited come in by it.",
            };
            return (
                is(to).to_owned(),
                Some(is(from).trim_end_matches('.').to_owned()),
            );
        }
        "sign_in_address" => {
            let now = format!(
                "People are sent to {} to sign in, to the address {}.",
                quoted(host_in(to)),
                quoted(to)
            );
            return (now, (!from.is_empty()).then(|| quoted(from)));
        }
        "certificates" => "The certificates that its answers are taken by",
        "taken_because" if to == TakenBecause::KeyMayBeKnown.as_str() => {
            return alone(
                "Somebody else may have the key of one that goes. So each certificate with that key goes too, and whoever came in by this login has to sign in again. Apps are told nothing: somebody who is in one stays there until it asks again. Whoever had the key may have come in as anybody who is connected, so see afterwards whom it let in, and end their sessions in the apps themselves.",
            );
        }
        "taken_because" => {
            return alone(
                "That server uses another certificate now. Nobody is signed out by it, and nothing that is signed by one that goes counts from then on. One that stays with the same key goes on counting.",
            );
        }
        "address_attribute" => "The attribute that holds an address",
        "name_attribute" => "The attribute that holds a name",
        "issuer" => "What the other server calls itself",
        "saml.checks_requests" => "A request that it did not sign is refused",
        "saml.name_format" | "saml.naming.format" => "The kind of name that it is told people have",
        "saml.name_within" | "saml.naming.within" => "Within what a name stands for one person",
        "saml.name_meant_for" | "saml.naming.meant_for" => "For whom the names are",
        "enabled" if on => return alone("It is turned on."),
        "enabled" => return alone("It is turned off, so nobody can open it."),
        "pkce_required" => "It has to prove that it began the sign-in itself (PKCE)",
        "groups_in_id_token" => "It is told the groups of whoever signs in with the sign-in itself",
        "profile_in_id_token" => {
            "It is told the name and address of whoever signs in with the sign-in itself"
        }
        "offline_access" => "It may stay signed in while nobody uses it",
        "needs_full_name" => "It needs a first and a last name of each person",
        "outlasts_sign_out" => "Its access outlasts a sign-out",
        "refuse_sent_headers" => "A request that brings one of Hallkeep's own headers is refused",
        "name" => "The name",
        "given_name" => "The first name",
        "family_name" => "The last name",
        "title" => "The title",
        "address" => "The address",
        "launch_address" => "The address that it opens at",
        "redirect_addresses" => "Where people are sent after signing in",
        "public" => "It cannot keep a secret, so it has none",
        "external_id" => "The id that it has elsewhere",
        "logout_addresses" => "Where people are sent after signing out",
        "tell_sign_out_address" => "Where it is told that somebody signed out",
        "host" => "The host",
        "port" => "The port",
        "sender" => "The address that letters come from",
        "sender_name" => "The name that letters come from",
        "proxy_networks" => "The networks that its proxy may ask from",
        other => {
            let name = other.replace(['_', '.'], " ");
            return (format!("{name}: {}.", value(to)), Some(value(from)));
        }
    };
    (format!("{begins}: {}.", value(to)), Some(value(from)))
}

/// An attribute, as `name=source`. What it is called is up to the app, and no source has a `=` in it.
fn told(from: &str, to: &str) -> (String, Option<String>) {
    let name = |one: &str| one.rsplit_once('=').map_or("", |(name, _)| name).to_owned();
    let of = |one: &str| one.rsplit_once('=').map(|(_, of)| source(of));
    let before = of(from).unwrap_or_else(|| "nothing".to_owned());
    let now = match of(to) {
        Some(now) => format!("It is told {now} as {}.", quoted(&name(to))),
        None => format!("It is told nothing as {} any more.", quoted(&name(from))),
    };
    (now, Some(before))
}

/// An attribute, as `name=source`: what of a person the app is told, and as what.
pub fn attribute(one: &str) -> String {
    let (name, of) = one.rsplit_once('=').unwrap_or((one, ""));
    format!("{} as {}", source(of), quoted(name))
}

/// What of a person an app that uses SAML is told.
pub(crate) fn source(word: &str) -> String {
    match word {
        "permanent_id" => "an id that never changes".to_owned(),
        "address" => "their address".to_owned(),
        "name" => "their name".to_owned(),
        "given_name" => "their first name".to_owned(),
        "family_name" => "their last name".to_owned(),
        "groups" => "their groups".to_owned(),
        "roles" => "their roles in it".to_owned(),
        other => quoted(other),
    }
}

/// What becomes of our id for an account in an app.
fn ids(word: &str) -> String {
    match word {
        "kept" => "kept, and can be given later".to_owned(),
        "kept_as_made" => "only there when Hallkeep made the account".to_owned(),
        "not_kept" => "not kept".to_owned(),
        other => quoted(other),
    }
}

fn finds(word: &str) -> String {
    match word {
        "standard" => "as the standard says".to_owned(),
        "email" => "by a name of its own for that".to_owned(),
        "never" => "not at all, so the whole list is read".to_owned(),
        other => quoted(other),
    }
}

fn tells(word: &str) -> String {
    match word {
        "patch" => "field by field".to_owned(),
        "patch_together" => "with all fields that change in one".to_owned(),
        "put" => "with the whole account".to_owned(),
        other => quoted(other),
    }
}

pub(crate) fn signed(word: &str) -> String {
    match word {
        "both" => "the answer and what it says of the person".to_owned(),
        "answer" => "the answer".to_owned(),
        "assertion" => "what it says of the person".to_owned(),
        other => quoted(other),
    }
}

/// A sentence that says by itself what it was before.
fn alone(now: &str) -> (String, Option<String>) {
    (now.to_owned(), None)
}

/// So many of what has this many minutes, in the largest measure that leaves nothing over.
fn time(number: &str, minutes: u32) -> String {
    let Some(minutes) = number
        .parse::<u32>()
        .ok()
        .and_then(|n| n.checked_mul(minutes))
    else {
        return quoted(number);
    };
    let (measure, one, more) = match minutes {
        0 => (1, "minute", "minutes"),
        _ if minutes.is_multiple_of(24 * 60) => (24 * 60, "day", "days"),
        _ if minutes.is_multiple_of(60) => (60, "hour", "hours"),
        _ => (1, "minute", "minutes"),
    };
    let times = usize::try_from(minutes / measure).unwrap_or(usize::MAX);
    count(times, one, more)
}

fn methods(all: &str) -> String {
    let all = all.split(", ").filter(|method| !method.is_empty());
    let all: Vec<_> = all
        .map(|method| match method {
            "passkey" => "a passkey".to_owned(),
            "password" => "a password".to_owned(),
            "email_code" => "a code sent by mail".to_owned(),
            "outside_login" => "another login that the organization connected".to_owned(),
            "outside_login_of_app" => "the app's login at Google or GitHub".to_owned(),
            other => quoted(other),
        })
        .collect();
    if all.is_empty() {
        return "nothing".to_owned();
    }
    listed(&all)
}

fn value(value: &str) -> String {
    match value {
        "" => "nothing".to_owned(),
        "true" => "yes".to_owned(),
        "false" => "no".to_owned(),
        number if number.parse::<u32>().is_ok() => number.to_owned(),
        text => quoted(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(field: &str, from: &str, to: &str) -> String {
        let says = say(&[Change {
            field: field.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
        }]);
        hallkeep_core::without_marks(&says)
    }

    /// A plan has the settings of an app by their names in the file, and the log by those of the API.
    #[test]
    fn the_second_step_is_said_without_a_way_to_sign_in_that_may_be_off() {
        for (from, to) in [("true", "false"), ("false", "true")] {
            let says = said("second_step", from, to);
            assert!(
                !says.contains("password") && !says.contains("mail"),
                "{says}"
            );
        }
    }

    /// Whoever is asked for a yes to another password alone reads where it goes, and nobody reads what it is.
    #[test]
    fn a_mail_password_is_said_with_the_server_that_it_is_for() {
        assert_eq!(
            said("password", "", "given for smtp.example.com:465"),
            "The password is given for the mail server \"smtp.example.com:465\"."
        );
    }

    #[test]
    fn a_setting_is_said_the_same_by_either_name() {
        for name in [
            "pkce_required",
            "groups_in_id_token",
            "profile_in_id_token",
            "offline_access",
            "outlasts_sign_out",
            "redirect_addresses",
            "logout_addresses",
            "tell_sign_out_address",
        ] {
            let in_file = said(name, "true", "false");
            assert_eq!(said(&format!("oidc.{name}"), "true", "false"), in_file);
            assert!(!in_file.starts_with(&name.replace('_', " ")), "{in_file}");
        }
    }

    #[test]
    fn a_setting_of_saml_is_said_the_same_by_either_name() {
        for (in_log, in_file) in [
            ("attribute", "attributes"),
            ("address_numbers", "addresses.number"),
            ("name_format", "naming.format"),
            ("name_from", "naming.from"),
            ("name_within", "naming.within"),
            ("name_meant_for", "naming.meant_for"),
        ] {
            let by = |name| said(&format!("saml.{name}"), "a=name", "a=address");
            assert_eq!(by(in_log), by(in_file));
            assert!(!by(in_file).starts_with("saml "), "{}", by(in_file));
        }
    }

    /// Every word that the core has for something of SAML is said, and none as it is written there.
    #[test]
    fn what_an_app_with_saml_is_told_is_said_in_words() {
        for one in hallkeep_core::SamlSource::ALL {
            assert!(!source(one.as_str()).starts_with('"'), "{one:?}");
        }
        for one in hallkeep_core::SamlNameFrom::ALL {
            assert!(!source(one.as_str()).starts_with('"'), "{one:?}");
        }
        for one in hallkeep_core::SamlSigned::ALL {
            assert!(!signed(one.as_str()).starts_with('"'), "{one:?}");
        }
        for (field, from, to, words) in [
            (
                "saml.attribute",
                "urn:a=b=name",
                "urn:a=b=groups",
                "It is told their groups as \"urn:a=b\". Before: their name.",
            ),
            (
                "saml.attribute",
                "mail=address",
                "",
                "It is told nothing as \"mail\" any more. Before: their address.",
            ),
            (
                "saml.name_from",
                "address",
                "permanent_id",
                "It knows people by an id that never changes. Before: their address.",
            ),
            (
                "saml.checks_requests",
                "true",
                "false",
                "A request to sign in to it is taken from then on without the app having signed it.",
            ),
            (
                "saml.answers_anyway",
                "false",
                "true",
                "If it asks for a second step, for another way to sign in or for another kind of name, people get in without that, unless the organization's own rules ask for it.",
            ),
            (
                "saml.answers_anyway",
                "true",
                "false",
                "Nobody gets in without the way to sign in and the kind of name that it asks for.",
            ),
        ] {
            assert_eq!(said(field, from, to), words);
        }
    }

    /// The same for an app whose accounts are looked after.
    #[test]
    fn what_becomes_of_accounts_is_said_in_words() {
        use hallkeep_core::provisioning::{Changes, Closing, ExternalIds, FindsByAddress};
        let words = |all: Vec<&str>, says: fn(&str) -> String| {
            for one in all {
                assert!(!says(one).starts_with('"'), "{one}");
            }
        };
        words(
            ExternalIds::ALL.iter().map(|one| one.as_str()).collect(),
            ids,
        );
        words(
            FindsByAddress::ALL.iter().map(|one| one.as_str()).collect(),
            finds,
        );
        words(Changes::ALL.iter().map(|one| one.as_str()).collect(), tells);
        let [to_deactivate, to_delete] = Closing::ALL else {
            panic!("there is another way of closing")
        };
        for (field, from, to, words) in [
            (
                "closing",
                to_deactivate.as_str(),
                to_delete.as_str(),
                "Whoever is to have no account in it any more has theirs deleted there, with whatever the app deletes along with it.",
            ),
            (
                "closing",
                to_delete.as_str(),
                to_deactivate.as_str(),
                "Whoever is to have no account in it any more has theirs deactivated there, and nothing is deleted.",
            ),
            (
                "puts_right",
                "false",
                "true",
                "What is found to differ in the app at night is put right without asking anyone.",
            ),
            (
                "puts_right",
                "true",
                "false",
                "What is found to differ in the app at night is only shown.",
            ),
            (
                "own_workspace",
                "false",
                "true",
                "Somebody says that its workspace is this organization's alone. Accounts of whoever loses this app here are then turned off or deleted without asking, also if somebody outside this organization uses them.",
            ),
            (
                "own_workspace",
                "true",
                "true",
                "An owner says too that its workspace is this organization's alone. From then on that counts for the accounts of owners as well: whoever of them loses this app here has theirs turned off or deleted without being asked about, also if somebody outside this organization uses it.",
            ),
            (
                "own_workspace",
                "true",
                "false",
                "Nobody says any more that its workspace is this organization's alone. Whoever loses this app here is asked about, and none of their accounts is deleted.",
            ),
            (
                "closes",
                "0",
                "3",
                "Up to 3 accounts that wait for that are turned off by it.",
            ),
            (
                "closes",
                "0",
                "1",
                "1 account that waits for that is turned off by it.",
            ),
            (
                "deletes",
                "0",
                "3",
                "Up to 3 accounts that wait for that are turned off or deleted by it, with whatever the app deletes along with them. Nothing brings back what is deleted.",
            ),
            (
                "deletes",
                "0",
                "1",
                "1 account that waits for that is turned off or deleted by it, with whatever the app deletes along with it. Nothing brings it back once it is deleted.",
            ),
            (
                "token",
                "",
                "given",
                "Hallkeep gets another token to look after the accounts in it.",
            ),
            (
                "address",
                "https://a.example.com/",
                "https://b.example.com/",
                "Where Hallkeep looks after the accounts in it: \"https://b.example.com/\". Before: \"https://a.example.com/\".",
            ),
            (
                "address",
                "https://a.example.com/",
                "",
                "Hallkeep looks after the accounts in it no more. All of them stay as they are.",
            ),
            (
                "known",
                "3",
                "0",
                "What is known of the accounts of 3 people in it is forgotten, with each yes that was given to them. Hallkeep closes none of them after that, also not for people who have left.",
            ),
            (
                "external_ids",
                "kept",
                "not_kept",
                "The id that Hallkeep gives an account in it is not kept. Before: kept, and can be given later.",
            ),
            (
                "changes",
                "patch",
                "of_tomorrow",
                "It is told a change of an account \"of_tomorrow\". Before: field by field.",
            ),
        ] {
            assert_eq!(said(&format!("provisioning.{field}"), from, to), words);
        }
    }

    #[test]
    fn a_setting_is_said_in_words() {
        for (field, from, to, words) in [
            (
                "idle_minutes",
                "1440",
                "45",
                "Whoever is away for 45 minutes signs in again. Before: 1 day.",
            ),
            (
                "longest_hours",
                "168",
                "10",
                "After 10 hours everyone signs in again in any case. Before: 7 days.",
            ),
            (
                "audit_kept_days",
                "365",
                "1",
                "The audit log is kept for 1 day. Before: 365 days.",
            ),
            (
                "methods",
                "passkey, outside_login",
                "passkey",
                "To sign in, people can use a passkey. Before: a passkey and another login that the organization connected.",
            ),
            ("port", "25", "587", "The port: 587. Before: 25."),
            (
                "title",
                "Wiki",
                "a \"b\"",
                "The title: \"a \\\"b\\\"\". Before: \"Wiki\".",
            ),
            (
                "launch_address",
                "",
                "https://a.example.com/",
                "The address that it opens at: \"https://a.example.com/\". Before: nothing.",
            ),
            (
                "offline_access",
                "false",
                "true",
                "It may stay signed in while nobody uses it: yes. Before: no.",
            ),
            ("of_tomorrow", "1", "x", "of tomorrow: \"x\". Before: 1."),
            // What is no number is said as it is.
            (
                "idle_minutes",
                "?",
                "4294967295",
                "Whoever is away for 4294967295 minutes signs in again. Before: \"?\".",
            ),
        ] {
            assert_eq!(said(field, from, to), words);
        }
    }
}
