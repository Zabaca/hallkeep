use std::fmt;

use crate::{Frozen, TheirApp, TheirGroup, TheirPerson};

/// The longest text from there that is shown.
const LONGEST: usize = 200;

/// Text from an authentik, as it can be shown, logged and written to a file: one line of it, not too long,
/// and nothing in it that a reader does not see.
pub fn seen(text: &str) -> String {
    let shown = text.chars().take(LONGEST).map(|letter| {
        let hidden = letter != ' ' && (letter.is_control() || hallkeep_core::is_unseen(letter));
        if hidden { '\u{fffd}' } else { letter }
    });
    shown.collect()
}

/// Something that does not come across, or comes and needs a look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub about: About,
    /// What it is called there.
    pub called: String,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum About {
    Person(TheirPerson),
    Group(TheirGroup),
    App(TheirApp),
    /// What belongs to no single one of them.
    Installation,
}

/// What the access to an app rests on there, and Hallkeep cannot judge.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Condition {
    #[error("the policy \"{called}\" ({kind}) decides who can open it")]
    Policy { called: String, kind: String },
    /// By its short name: what in it does so is said once, in [`Gate`].
    #[error("the flow {flow} can turn people away on their way to it")]
    Flow { flow: String },
    #[error("somebody's access to it ends by itself")]
    Ends,
    /// authentik says the same: a setting of it closes such apps, where they are open to all otherwise.
    #[error("it is given to nobody there, and that authentik is set to keep such apps closed")]
    NotGiven,
    // Nobody gets in there either, though authentik's own answer on who can open it says yes.
    #[error("nobody can sign in to it there: it may use {}, and none of these brings people in", if .0.is_empty() { "no grant".to_owned() } else { quoted(.0) })]
    NoGrant(Vec<String>),
    #[error(
        "people come in to it there by a code on another device alone (device_code), which Hallkeep has not"
    )]
    DeviceCode,
    #[error("it has no redirect address there, so nobody can sign in to it")]
    NoRedirect,
    #[error("no outpost serves it there, so nobody can sign in to it")]
    NoOutpost,
    #[error("no flow there signs people in to it")]
    NoFlow,
    #[error("its access has \"{0}\" in it, which this Hallkeep does not know")]
    Unknown(String),
}

impl Condition {
    /// Whether authentik's own answer on who can open an app counts it. It judges policies, groups and dates,
    /// and asks neither what a flow does nor whether anybody can sign in to the app at all.
    pub fn is_answered(&self) -> bool {
        match self {
            Self::Policy { .. } | Self::Ends | Self::NotGiven | Self::Unknown(_) => true,
            Self::Flow { .. }
            | Self::NoGrant(_)
            | Self::DeviceCode
            | Self::NoRedirect
            | Self::NoOutpost
            | Self::NoFlow => false,
        }
    }
}

/// A flow that can turn people away, for all the apps behind it at once.
///
/// authentik's own answer on who can open an app says nothing of its flow, so these apps are for nobody
/// until whoever imports has looked at this one flow and names it. Then they are for those they were given
/// to, as if the flow let everybody through. There is no yes to all flows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gate {
    /// Its short name, which a yes names.
    pub flow: String,
    pub called: String,
    /// Never empty.
    pub turns_away: Vec<Turns>,
    pub apps: Vec<TheirApp>,
    /// Whether somebody said yes.
    pub let_past: bool,
}

/// What in a flow can turn somebody away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turns {
    /// The flow is only for some, as authentik names it, such as `require_superuser`.
    Only(String),
    /// The flow itself asks for this.
    Bound(String),
    /// A stage that may stop them, and what is asked before it is shown.
    Stage {
        called: String,
        kind: String,
        by: Vec<String>,
    },
    /// This stage turns away whoever has no second step.
    WithoutSecondStep(String),
    /// Nobody is signed in at its end.
    SignsNobodyIn,
    /// A field that is new.
    Unknown(String),
}

impl fmt::Display for Turns {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Only(whom) => write!(to, "It is only for some: {whom}."),
            Self::Bound(what) => write!(to, "It asks for {what}."),
            Self::Stage { called, kind, by } if by.is_empty() => {
                write!(to, "Its stage \"{called}\" ({kind}) can stop everybody.")
            }
            Self::Stage { called, kind, by } => write!(
                to,
                "Its stage \"{called}\" ({kind}) depends on {}.",
                by.join(" and ")
            ),
            Self::WithoutSecondStep(stage) => write!(
                to,
                "Its stage \"{stage}\" turns away whoever has no second step."
            ),
            Self::SignsNobodyIn => write!(to, "Nobody is signed in at its end."),
            Self::Unknown(field) => {
                write!(to, "It has \"{field}\", which this Hallkeep does not know.")
            }
        }
    }
}

/// Why something is left, or needs a look.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Why {
    // People.
    /// A member here who is not disabled gets in, and only an operator can disable somebody, for all
    /// organizations at once.
    #[error("They are disabled there, so they do not come.")]
    Disabled,
    #[error("This is a program and no person.")]
    Program,
    #[error("They have no address that Hallkeep takes.")]
    NoAddress,
    #[error("{} people there have this address, so nobody can say whose it is.", .0.len())]
    SameAddress(Vec<TheirPerson>),

    // Groups.
    #[error("It is below {} there. Here a group is in no other: its members keep the apps they could open by it, and get none that is given to the other group later.", quoted(.0))]
    Below(Vec<String>),
    /// An app that makes something of a group's name looks for the one that it had.
    #[error("Its name is \"{there}\" there and \"{here}\" here. An app may give rights by a group's name.{}", .taken_by.as_ref().map(|other| format!(" The nearest name went to \"{other}\".")).unwrap_or_default())]
    NewName {
        there: String,
        here: String,
        /// The group that has the short name which this one would have had.
        taken_by: Option<String>,
    },
    /// Nothing says which of them an app means that is told the name.
    #[error("The groups {} would all have this name here, and none is called exactly that.", quoted(.0))]
    SameName(Vec<String>),
    #[error("Whoever is in it runs that authentik. Here they are people like all others.")]
    Superusers,

    // Access.
    #[error("Nobody can open it here, because {0}.")]
    ForNobody(Condition),
    #[error("{0}")]
    Frozen(Frozen),

    // Connections.
    #[error("It is connected by {0}, which Hallkeep has not.")]
    Connection(String),
    #[error("It has no connection. It is a link there.")]
    Link,
    #[error("It uses SAML. Neither its connection comes nor what it calls each person.")]
    Saml,
    #[error(
        "One connection there guards a whole domain. Hallkeep has a front check for each host."
    )]
    WholeDomain,
    #[error("authentik itself is the proxy before it. Hallkeep needs one of yours there.")]
    OwnProxy,
    #[error("Some of its paths are open there without a sign-in. Here none is.")]
    OpenPaths,
    #[error("Some of its redirect addresses are patterns, and Hallkeep compares whole addresses: {}.", .0.join(", "))]
    Pattern(Vec<String>),
    #[error("Hallkeep does not take these of its addresses: {}.", .0.join(", "))]
    NotTaken(Vec<String>),
    #[error(
        "It is told in the browser that somebody signs out. Hallkeep tells apps from server to server."
    )]
    ToldInBrowser,
    #[error("It has no redirect address, so nobody can sign in to it.")]
    NoWayBack,
    #[error(
        "It asks for tokens in the browser there (implicit or hybrid). Hallkeep gives a code alone."
    )]
    TokensInBrowser,
    #[error("This of its connection does not come: {}.", .0.join(", "))]
    Settings(Vec<&'static str>),
    #[error(
        "It knows people by \"{0}\", which Hallkeep does not know, so it would take them for new ones."
    )]
    KnownBy(String),
    #[error("It is told things about people that \"{0}\" works out.")]
    ToldMore(String),
    #[error("Some there have more rights in it: {}. Those would be roles of the app here.", quoted(.0))]
    Entitlements(Vec<String>),

    // The installation.
    #[error("A flow does not come. What people need to sign in is in Hallkeep's rules.")]
    Flow,
    #[error(
        "The flows that every authentik has do not come either, nor what was changed in them. One that can turn people away is named with the apps behind it."
    )]
    OwnFlows,
    #[error(
        "It has everybody set up a second step. Hallkeep asks for one when the organization's rules say so."
    )]
    SecondStep,
    #[error("People sign in there through this other login.")]
    Source,
    #[error("An outpost does not come. Your own proxy asks Hallkeep.")]
    Outpost,
}

fn quoted(names: &[String]) -> String {
    let names: Vec<_> = names.iter().map(|name| format!("\"{name}\"")).collect();
    names.join(" and ")
}

impl fmt::Display for Frozen {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        let was = match self {
            Self::OpenToAll => "It is open to everybody there.",
            Self::AllBut => "It is open there to everybody but some.",
            Self::InAllOf => "It is open there to whoever is in each of several groups.",
        };
        write!(
            to,
            "{was} Here it is for those who can open it now, and nobody joins them by themselves."
        )
    }
}

impl Why {
    /// What to do about it.
    pub fn fix(&self) -> &'static str {
        match self {
            Self::Disabled => {
                "Nothing, if they left. Otherwise turn them on there, and read it again. If you invite them here instead, an app may take them for somebody new."
            }
            Self::Program => "If it asks Hallkeep's API, make an agent for it.",
            Self::NoAddress => "Give them a working address in authentik, and read it again.",
            Self::SameAddress(_) => {
                "Give each of them an address of their own in authentik, or disable those who left, and read it again."
            }
            Self::Below(_) => "Give an app to each group that is to have it.",
            Self::NewName { .. } => {
                "Where an app has the name of a group in its settings, write the new one there."
            }
            Self::SameName(_) => {
                "Give all but one of them another name in authentik, and read it again."
            }
            Self::Superusers => "Give a role to whoever is to manage Hallkeep.",
            Self::ForNobody(_) => "Decide who is to open it, and give it to a group or to people.",
            Self::Frozen(_) => {
                "Look at who is in the group that was made for it, or give the app to another. The apps that are open to everybody share one."
            }
            Self::Connection(_) => "See whether the app can do OpenID Connect.",
            Self::Link => "Add it with the way it signs people in, or keep the link elsewhere.",
            Self::Saml => {
                "Add its SAML connection by hand, with \"hallkeep saml add\", and see what it calls people before you move it."
            }
            Self::WholeDomain => "Make a front check for each of its hosts.",
            Self::OwnProxy => "Put one before it, as docs/front-check says.",
            Self::OpenPaths => {
                "Let your proxy pass those paths by itself, if they are to stay open."
            }
            Self::Pattern(_) => "Give each address in full.",
            Self::NotTaken(_) => "Give each as a whole address that begins with https://.",
            Self::ToldInBrowser => {
                "Give the address where its server is told (back-channel), if it has one."
            }
            Self::NoWayBack => "Give the address where the app takes people back.",
            Self::TokensInBrowser => "Set the app to the authorization code flow.",
            Self::Settings(_) => "See in the app's own settings whether it needs any of this.",
            Self::KnownBy(_) => "Ask for a newer Hallkeep before you move this app.",
            Self::ToldMore(_) => {
                "See whether the app needs it. Hallkeep tells what its scopes say."
            }
            Self::Entitlements(_) => "Make the roles for the app, and give them with the access.",
            Self::Flow => "Set the rules of the organization.",
            Self::OwnFlows => {
                "If you changed one, see whether the organization's rules say the same."
            }
            Self::SecondStep => "Set the rule for a second step.",
            Self::Source => "They sign in with a passkey or a password of their own here.",
            Self::Outpost => "Set up your proxy as docs/front-check says.",
        }
    }
}

/// Why there is nothing to show. None of them has the token in it, nor what authentik sent.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotRead {
    #[error("This is not the address of an authentik.")]
    NoAddress,
    #[error(
        "The address begins with http://, so anyone on the way could read the token and use it."
    )]
    NotHttps,
    #[error("No authentik answers there, or it broke off.")]
    Unreachable,
    #[error("authentik fails when it is asked for {0}.")]
    Fails(String),
    #[error("The address sends on to another, and the token does not follow.")]
    SendsOn,
    #[error("authentik does not take this token.")]
    TokenRefused,
    /// Not merely less to show: an app whose access is left out looks open to everybody.
    #[error(
        "This takes the token of a superuser. authentik shows others less, whatever rights they have, and does not say so."
    )]
    NeedsSuperuser,
    #[error("This authentik is {0}, and Hallkeep reads 2026.11, and 2026.8 from 2026.8.7 on.")]
    Version(String),
    /// It could change who gets in, as others do.
    #[error("This authentik has the setting \"{0}\", which this Hallkeep does not know.")]
    Setting(String),
    #[error("Something changed there while it was read.")]
    Changed,
    #[error("There is more of this than Hallkeep reads: {0}.")]
    TooMuch(&'static str),
    #[error("It took too long.")]
    TooLong,
    #[error("Hallkeep cannot read what authentik answers at {0}.")]
    Unreadable(String),
    #[error("No app waits for a yes to the flow \"{0}\".")]
    NoSuchGate(String),
}

impl NotRead {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoAddress => "authentik_address_wrong",
            Self::NotHttps => "authentik_not_https",
            Self::Unreachable => "authentik_unreachable",
            Self::Fails(_) => "authentik_fails",
            Self::SendsOn => "authentik_sends_on",
            Self::TokenRefused => "authentik_token_refused",
            Self::NeedsSuperuser => "authentik_needs_superuser",
            Self::Version(_) => "authentik_version",
            Self::Setting(_) => "authentik_setting",
            Self::Changed => "authentik_changed",
            Self::TooMuch(_) => "authentik_too_much",
            Self::TooLong => "authentik_too_slow",
            Self::Unreadable(_) => "authentik_unreadable",
            Self::NoSuchGate(_) => "authentik_no_such_flow",
        }
    }

    pub fn fix(&self) -> &'static str {
        match self {
            Self::NoAddress => "Give one such as https://authentik.example.com.",
            Self::NotHttps => {
                "Give the address that begins with https://. If the network is yours alone, allow http."
            }
            Self::Unreachable => "See whether it opens in a browser on this machine.",
            Self::Fails(_) => "Its own log says why. Mend that there first.",
            Self::SendsOn => "Give the address that opens in the browser in the end.",
            Self::TokenRefused => {
                "Make one in authentik, under Directory, Tokens and App passwords, with the intent API Token."
            }
            Self::NeedsSuperuser => {
                "Make one as a superuser in authentik, under Directory, Tokens and App passwords, with the intent API Token. Let it end tomorrow, and remove it as soon as you have the files."
            }
            Self::Version(_) => "Bring authentik up to one of these first.",
            Self::Setting(_) => "Ask for a newer Hallkeep.",
            Self::Changed => "Try again when nobody works on it.",
            Self::TooMuch(_) | Self::TooLong => {
                "Look at what is in there that nobody needs. If all of it is, tell us how much it is."
            }
            Self::Unreadable(_) => {
                "See whether this is the address of authentik itself, and of nothing before it."
            }
            Self::NoSuchGate(_) => {
                "Take one of the flows that the report names, as it is written there."
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn text_from_outside_is_one_short_line() {
        assert_eq!(seen("Wiki & Co. \u{e9}"), "Wiki & Co. \u{e9}");
        assert_eq!(
            seen("a\nb\u{202e}c\u{1b}[31md\te"),
            "a\u{fffd}b\u{fffd}c\u{fffd}[31md\u{fffd}e"
        );
        assert_eq!(seen(&"x".repeat(5000)).len(), LONGEST);
    }

    #[test]
    fn every_reason_says_what_to_do_and_every_refusal_has_a_code() {
        let names = || vec!["A".to_owned(), "B".to_owned()];
        let policy = Condition::Policy {
            called: "By code".to_owned(),
            kind: "Expression Policy".to_owned(),
        };
        let whys = [
            Why::Disabled,
            Why::Program,
            Why::NoAddress,
            Why::SameAddress(vec![TheirPerson(1), TheirPerson(2)]),
            Why::Below(names()),
            Why::ForNobody(policy),
            Why::Frozen(Frozen::OpenToAll),
            Why::SameName(names()),
            Why::TokensInBrowser,
            Why::Settings(vec!["the encryption of its ID token"]),
            Why::SecondStep,
            Why::ForNobody(Condition::NoGrant(Vec::new())),
            Why::NewName {
                there: "Admins!".to_owned(),
                here: "admins-2".to_owned(),
                taken_by: Some("admins".to_owned()),
            },
            Why::Superusers,
            Why::ToldInBrowser,
            Why::OwnFlows,
            Why::Connection("LDAP".to_owned()),
            Why::Link,
            Why::Saml,
            Why::WholeDomain,
            Why::OwnProxy,
            Why::OpenPaths,
            Why::Pattern(names()),
            Why::NotTaken(names()),
            Why::NoWayBack,
            Why::KnownBy("shoe".to_owned()),
            Why::ToldMore("Shoe".to_owned()),
            Why::Entitlements(names()),
            Why::Flow,
            Why::Source,
            Why::Outpost,
        ];
        for why in &whys {
            assert!(
                why.to_string().ends_with('.') && why.fix().ends_with('.'),
                "{why}"
            );
        }
        assert_eq!(
            whys[5].to_string(),
            "Nobody can open it here, because the policy \"By code\" (Expression Policy) decides who can open it."
        );
        assert!(
            whys[6]
                .to_string()
                .starts_with("It is open to everybody there. Here it is for those")
        );
        let refusals = [
            NotRead::NoAddress,
            NotRead::NotHttps,
            NotRead::Unreachable,
            NotRead::Fails("core/users".to_owned()),
            NotRead::SendsOn,
            NotRead::TokenRefused,
            NotRead::NeedsSuperuser,
            NotRead::Version("2025.1.0".to_owned()),
            NotRead::Setting("new".to_owned()),
            NotRead::Changed,
            NotRead::TooMuch("bytes"),
            NotRead::TooLong,
            NotRead::Unreadable("core/users".to_owned()),
            NotRead::NoSuchGate("sign-in".to_owned()),
        ];
        let codes: BTreeSet<_> = refusals.iter().map(NotRead::code).collect();
        assert_eq!(codes.len(), refusals.len());
        for refusal in refusals {
            assert!(refusal.code().starts_with("authentik_"));
            assert!(
                refusal.to_string().ends_with('.') && refusal.fix().ends_with('.'),
                "{refusal}"
            );
        }
    }
}
