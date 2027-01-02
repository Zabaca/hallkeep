//! Every setting that a file can have, in one table. The reader takes its names from here, the JSON
//! Schema is made of it, and a test holds it against the API's description: what can be set there and
//! not in a file is a gap.

use hallkeep_core::{AUDIT_KEPT_DAYS, LONGEST_SAML_URI};

/// The settings of one table of a file.
pub struct Section {
    /// Where the table is, with a * for a name of one's own.
    pub at: &'static str,
    pub what: &'static str,
    pub settings: &'static [Setting],
}

pub struct Setting {
    pub name: &'static str,
    pub takes: Takes,
    pub what: &'static str,
}

/// What a setting is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    /// A section of its own.
    Table,
    /// A section for each name in it.
    Named,
    /// A short name.
    Name,
    /// What people read.
    Title,
    Flag,
    /// From one to the other.
    Number(u16, u16),
    /// Text, where "" stands for none.
    TextOrNone,
    /// An address, where "" stands for none.
    AddressOrNone,
    /// Some of these.
    Some(&'static [&'static str]),
    Addresses,
    /// What stands after the @ of addresses.
    Domains,
    Networks,
    Host,
    /// People by their addresses.
    People,
    /// Groups and people, each with a role in the app if it says so.
    Access,
    /// Where a secret is kept.
    Secret,
    /// The app's own roles, each with its title.
    AppRoles,
    /// Texts, each by its name.
    Blanks,
    /// Text of at most so many bytes.
    Text(usize),
    /// One of these.
    One(&'static [&'static str]),
    /// Where an app takes answers, each with its number if it has one.
    AnswerAddresses,
    /// Each in PEM.
    Certificates,
    /// Each with its name and with what it is filled from.
    Attributes,
    /// A claim and what it has to say.
    OnlyWith,
}

pub const WAYS: &[&str] = &["passkey", "password", "email_code", "outside_login"];

/// As `core` has them, which a test holds them to.
pub const NAME_FORMATS: &[&str] = &["unspecified", "email", "persistent"];
pub const NAMES_FROM: &[&str] = &["address", "permanent_id"];
pub const SOURCES: &[&str] = &[
    "permanent_id",
    "address",
    "name",
    "given_name",
    "family_name",
    "groups",
    "roles",
];
pub const SIGNED: &[&str] = &["both", "answer", "assertion"];
pub const CLOSINGS: &[&str] = &["deactivate", "delete"];
pub const EXTERNAL_IDS: &[&str] = &["kept", "kept_as_made", "not_kept"];
pub const FINDS_BY_ADDRESS: &[&str] = &["standard", "email", "never"];
pub const CHANGES: &[&str] = &["patch", "patch_together", "put"];

/// How long the address can be at which an app is connected, as the API has it.
pub const LONGEST_ADDRESS: usize = 2000;

pub const LOGIN_KINDS: &[&str] = &["google", "github", "open_id", "saml"];
pub const LETS_IN: &[&str] = &["here_or_invited", "everybody"];

const RENAMED: &str = "What it is called now, when this file calls it something else. It keeps all that it has. Leave it out once that was applied.";

const fn setting(name: &'static str, takes: Takes, what: &'static str) -> Setting {
    Setting { name, takes, what }
}

pub const SECTIONS: &[Section] = &[
    Section {
        at: "",
        what: "How an organization in Hallkeep is to be. What is not said stays as it is.",
        settings: &[
            setting("organization", Takes::Table, "The organization itself."),
            setting(
                "rules",
                Takes::Table,
                "What everyone needs to sign in to anything here.",
            ),
            setting(
                "roles",
                Takes::Table,
                "Who may do what inside Hallkeep. Each list is all who have the role.",
            ),
            setting(
                "groups",
                Takes::Named,
                "The groups, each by its short name.",
            ),
            setting("apps", Takes::Named, "The apps, each by its short name."),
            setting(
                "opened_apps",
                Takes::Named,
                "Apps of other organizations that are open to this one, each by its id.",
            ),
            setting(
                "people",
                Takes::Named,
                "The first and last names of people who belong here, each by their address or id.",
            ),
            setting(
                "outside_logins",
                Takes::Named,
                "The logins of other servers by which people may come in, each by its title, or by its id where two have one title.",
            ),
        ],
    },
    Section {
        at: "organization",
        what: "The organization itself.",
        settings: &[
            setting(
                "name",
                Takes::Name,
                "The short name of the organization that the file is for. Alone it is checked and sets nothing.",
            ),
            setting(
                "title",
                Takes::Title,
                "What people read, on the sign-in page too.",
            ),
            setting(
                "audit_kept_days",
                Takes::Number(*AUDIT_KEPT_DAYS.start(), *AUDIT_KEPT_DAYS.end()),
                "After how many days an entry of the audit log goes by itself. Shorter takes an owner and --allow-remove.",
            ),
            setting("look", Takes::Table, "How the sign-in pages look."),
        ],
    },
    Section {
        at: "organization.look",
        what: "How the sign-in pages look. A file holds no pictures.",
        settings: LOOK,
    },
    Section {
        at: "apps.*.look",
        what: "How the sign-in pages of this app look, in place of what the organization sets. A file holds no pictures.",
        settings: LOOK,
    },
    Section {
        at: "rules",
        what: "What everyone needs to sign in to anything here.",
        settings: &[
            setting(
                "methods",
                Takes::Some(WAYS),
                "The ways to sign in that count here.",
            ),
            setting(
                "second_step",
                Takes::Flag,
                "Whether a password or an emailed code needs a second step.",
            ),
            setting(
                "idle_minutes",
                Takes::Number(1, 44640),
                "How long someone may be away before they sign in again.",
            ),
            setting(
                "longest_hours",
                Takes::Number(1, 8760),
                "How long a sign-in counts, however busy they are.",
            ),
        ],
    },
    Section {
        at: "roles",
        what: "Who may do what inside Hallkeep. Each list is all who have the role.",
        settings: &[
            setting(
                "owner",
                Takes::People,
                "They change everything, and only another owner changes them. Whoever a file makes an owner is named by their id.",
            ),
            setting(
                "admin",
                Takes::People,
                "They change everything, but for who is an owner.",
            ),
            setting(
                "helper",
                Takes::People,
                "They read everything, and start the recovery of someone who cannot sign in.",
            ),
            setting(
                "auditor",
                Takes::People,
                "They read everything and change nothing.",
            ),
        ],
    },
    Section {
        at: "groups.*",
        what: "A group.",
        settings: &[
            setting("renamed_from", Takes::Name, RENAMED),
            setting(
                "title",
                Takes::Title,
                "What people read. A new group without it is called by its name.",
            ),
            setting(
                "external_id",
                Takes::TextOrNone,
                "What another system calls it. Empty text for none.",
            ),
            setting(
                "members",
                Takes::People,
                "All who are in it. Without this the file leaves that alone.",
            ),
        ],
    },
    Section {
        at: "apps.*",
        what: "An app that people sign in to.",
        settings: &[
            setting("renamed_from", Takes::Name, RENAMED),
            setting(
                "title",
                Takes::Title,
                "What people read. A new app without it is called by its name.",
            ),
            setting(
                "enabled",
                Takes::Flag,
                "With false nobody can sign in to it, and nothing else about it is lost.",
            ),
            setting(
                "launch_address",
                Takes::AddressOrNone,
                "Where the page with a person's apps leads. Empty text for none.",
            ),
            setting(
                "template",
                Takes::Title,
                "The name of a template, from \"hallkeep app templates\". What it says of the app stands for whatever is not said here.",
            ),
            setting(
                "blanks",
                Takes::Blanks,
                "What the template asks for, each by its name.",
            ),
            setting(
                "public",
                Takes::Flag,
                "Whether it cannot keep a secret, as in a browser or on a phone. It never changes.",
            ),
            setting(
                "redirect_addresses",
                Takes::Addresses,
                "Where people may be sent after they signed in, which the app's documentation calls its redirect URI or callback URL. A new app needs one, unless it has a front check, whose own address is not listed.",
            ),
            setting(
                "logout_addresses",
                Takes::Addresses,
                "Where people may be sent after they signed out.",
            ),
            setting(
                "pkce_required",
                Takes::Flag,
                "Turn it off only for an app that cannot do PKCE.",
            ),
            setting(
                "groups_in_id_token",
                Takes::Flag,
                "Whether the ID token names the person's groups and roles too.",
            ),
            setting(
                "profile_in_id_token",
                Takes::Flag,
                "Whether the ID token has the person's name and address too, as far as the app asks for them.",
            ),
            setting(
                "offline_access",
                Takes::Flag,
                "Whether it gets a refresh token when it asks for one.",
            ),
            setting(
                "outlasts_sign_out",
                Takes::Flag,
                "Whether that token goes on working when the person signs out of Hallkeep.",
            ),
            setting(
                "tell_sign_out_address",
                Takes::AddressOrNone,
                "Where it is told that someone signed out (back-channel logout). Empty text for none.",
            ),
            setting(
                "needs_full_name",
                Takes::Flag,
                "Whether it needs a first and a last name of each person, so that whoever lacks one is named on its page. They are let in all the same.",
            ),
            setting(
                "secret",
                Takes::Secret,
                "Where the app's client secret is kept. Never the secret itself.",
            ),
            setting(
                "roles",
                Takes::AppRoles,
                "The roles that the app knows, each with its title. At most 1000.",
            ),
            setting(
                "access",
                Takes::Access,
                "All who can open it. Without this the file leaves that alone.",
            ),
            setting("look", Takes::Table, "How its sign-in pages look."),
            setting(
                "sign_up",
                Takes::Table,
                "Who can sign up to it by themselves. Without this the file leaves that alone.",
            ),
            setting(
                "front_check",
                Takes::Table,
                "The front check of an app that knows nothing of sign-ins.",
            ),
            setting(
                "saml",
                Takes::Table,
                "How an app uses SAML. Nothing of OpenID Connect and no front check goes with it, and an app never goes from the one to the other. A template of an app that uses SAML goes with it: what is said here counts before the template.",
            ),
            setting(
                "provisioning",
                Takes::Table,
                "How Hallkeep looks after the accounts that people have in the app (SCIM). The app has to be connected first, which no file does.",
            ),
        ],
    },
    Section {
        at: "apps.*.provisioning",
        what: "How Hallkeep looks after the accounts that people have in the app. A file changes this for an app that is connected. It connects none, since that takes a token, and no file has one.",
        settings: &[
            setting(
                "address",
                Takes::Text(LONGEST_ADDRESS),
                "Where the app is connected. It only says which connection this is for: with another address than the one that is there, the file is refused.",
            ),
            setting(
                "closing",
                Takes::One(CLOSINGS),
                "What is done with an account that somebody should no longer have. With \"delete\" it is deleted, with whatever the app deletes along with it.",
            ),
            setting(
                "puts_right",
                Takes::Flag,
                "Whether what is found to differ in the app at night is put right, and not only shown.",
            ),
            setting(
                "external_ids",
                Takes::One(EXTERNAL_IDS),
                "What becomes of externalId, the id that Hallkeep gives an account there.",
            ),
            setting(
                "keeps_user_name",
                Takes::Flag,
                "Whether the app keeps the user name that it is sent.",
            ),
            setting(
                "finds_by_external_id",
                Takes::Flag,
                "Whether it finds an account by externalId.",
            ),
            setting(
                "finds_by_address",
                Takes::One(FINDS_BY_ADDRESS),
                "How it finds an account by its address: by emails.value, by a name of its own (email), or not at all.",
            ),
            setting(
                "changes",
                Takes::One(CHANGES),
                "How it is told a change of an account: by PATCH with a part for each field, by PATCH with all in one, or by PUT.",
            ),
            setting(
                "closed_holds_address",
                Takes::Flag,
                "Whether a deactivated account still holds its address there.",
            ),
            setting(
                "groups",
                Takes::Flag,
                "Whether it has groups that could be filled from here.",
            ),
            setting(
                "plain_json",
                Takes::Flag,
                "Whether it wants application/json, and not application/scim+json.",
            ),
        ],
    },
    Section {
        at: "apps.*.sign_up",
        what: "Who can sign up to the app by themselves. What is left out stays as it is.",
        settings: &[
            setting(
                "open",
                Takes::Flag,
                "Whether people whom nobody invited can. The first time it is false here, and the file is applied, so that the other two hold from the start. Then it is turned on once by hand, with \"hallkeep app sign-up NAME --owner ADDRESS\": that makes the organization that they go into and invites its owner, which no file does. From then on true fits.",
            ),
            setting(
                "domains",
                Takes::Domains,
                "Only addresses at these domains, each meant exactly. An empty list means every address.",
            ),
            setting(
                "waits",
                Takes::Flag,
                "Whether whoever signs up waits until somebody there gives them access.",
            ),
            setting(
                "own",
                Takes::Flag,
                "Whether each who signs up makes an organization of their own, as its owner, with the app open to it. Nobody waits then, and nobody has to turn it on by hand first. It takes keeps_apart = true.",
            ),
            setting(
                "keeps_apart",
                Takes::Flag,
                "Your word that the app keeps its customers apart by \"organization\". If it does not, whoever signs up can see or change what other customers have there, and whoever was ended gets back what they had. Whoever signs up owns their organization, and can give themselves every role that the app has. So no role may open anything of another customer, or of yours. Your own people are those of your organization's id. It has to stand here each time that this is turned on.",
            ),
        ],
    },
    Section {
        at: "apps.*.saml",
        what: "How an app uses SAML. What it has to be told of Hallkeep is on its own page, and \"hallkeep app show\" says it.",
        settings: &[
            setting(
                "id",
                Takes::Text(LONGEST_SAML_URI),
                "What the app calls itself: its entity id. A new app needs it. One whose people were given ids by hand, or that was said to be another account, keeps its id.",
            ),
            setting(
                "addresses",
                Takes::AnswerAddresses,
                "Where the app takes answers (assertion consumer service), the usual one first. A new app needs one. Those that are left out stop working.",
            ),
            setting(
                "certificates",
                Takes::Certificates,
                "All that the app signs its requests with, each whole and in PEM. They are public, and count only with checks_requests.",
            ),
            setting(
                "checks_requests",
                Takes::Flag,
                "Whether each request has to be signed with the key of one of them. Only for an app that sends its requests by redirect.",
            ),
            setting("naming", Takes::Table, "What people are called at the app."),
            setting(
                "attributes",
                Takes::Attributes,
                "All that the app is told of a person beside their name.",
            ),
            setting(
                "signed",
                Takes::One(SIGNED),
                "Which parts of an answer are signed.",
            ),
            setting(
                "answers_anyway",
                Takes::Flag,
                "With true, people get in also where the app asks for a second step, for another way to sign in or for another kind of name than they have. Whom your own rules let in stays the same.",
            ),
            setting(
                "another_account",
                Takes::Flag,
                "Whether it is another account at its service than the other apps that have or had its id, with people of its own. It counts when the app is made or gets another id or address, and cannot be taken back.",
            ),
        ],
    },
    Section {
        at: "apps.*.saml.naming",
        what: "What people are called at the app. Whoever is called something else is somebody else to it.",
        settings: &[
            setting(
                "format",
                Takes::One(NAME_FORMATS),
                "The kind of name that the app is told it gets. Without it, the one that goes with \"from\".",
            ),
            setting(
                "from",
                Takes::One(NAMES_FROM),
                "Their address, or the id that never changes.",
            ),
            setting(
                "within",
                Takes::AddressOrNone,
                "Within what the names are unique (NameQualifier). Few apps ask for it. Empty text for none.",
            ),
            setting(
                "meant_for",
                Takes::AddressOrNone,
                "For whom they are (SPNameQualifier). Few apps ask for it. Empty text for none.",
            ),
        ],
    },
    Section {
        at: "apps.*.front_check",
        what: "The front check of an app that knows nothing of sign-ins: its proxy asks Hallkeep about each request.",
        settings: &[
            setting(
                "host",
                Takes::Host,
                "Where people open the app, without https://. A new front check needs it.",
            ),
            setting(
                "proxy_networks",
                Takes::Networks,
                "From where the proxy has to ask, beside showing its key. Empty when that does not matter.",
            ),
            setting(
                "refuse_sent_headers",
                Takes::Flag,
                "Whether a request is refused that arrives with one of Hallkeep's own headers.",
            ),
            setting(
                "proxy_key",
                Takes::Secret,
                "Where the key is kept that the proxy shows. Never the key itself.",
            ),
        ],
    },
    Section {
        at: "opened_apps.*",
        what: "An app of another organization that is open to this one.",
        settings: &[setting(
            "access",
            Takes::Access,
            "All here who can open it.",
        )],
    },
    Section {
        at: "people.*",
        what: "The first and last name of somebody who belongs here. A file makes nobody, and says nothing else of them.",
        settings: &[
            setting(
                "given_name",
                Takes::TextOrNone,
                "Their first name, as apps that want one are told it. Empty text for none.",
            ),
            setting(
                "family_name",
                Takes::TextOrNone,
                "Their last name. Empty text for none.",
            ),
        ],
    },
    Section {
        at: "outside_logins.*",
        what: "The login of another server by which people may come in. Its secret is in no file: \"hallkeep outside-login set\" takes it.",
        settings: &[
            setting("renamed_from", Takes::Title, RENAMED),
            setting(
                "kind",
                Takes::One(LOGIN_KINDS),
                "Which server says who somebody is. It has to be there, and never changes: open_id is any other that speaks OpenID Connect.",
            ),
            setting(
                "issuer",
                Takes::Text(LONGEST_OF_A_SERVER),
                "What the other server calls itself, letter for letter. For open_id and saml. Once it is set it never changes.",
            ),
            setting(
                "client_id",
                Takes::Text(LONGEST_OF_A_SERVER),
                "The client ID that the other server gave out. Not for saml.",
            ),
            setting(
                "only_domain",
                Takes::TextOrNone,
                "For google: the domain of your company's accounts there, whose people alone come in. Empty text for every account there is.",
            ),
            setting(
                "only_with",
                Takes::OnlyWith,
                "For open_id: a claim that the other server has to have signed, or nobody comes in. Both empty for none.",
            ),
            setting(
                "lets_in",
                Takes::One(LETS_IN),
                "Whether people come in who are here or were invited, or everybody who comes by it, as a plain member.",
            ),
            setting(
                "enabled",
                Takes::Flag,
                "With false nobody comes in by it, at once. True fits only while it is on: an owner turns it on by hand, once it was tried.",
            ),
            setting(
                "saml",
                Takes::Table,
                "What there is to know of a server that speaks SAML.",
            ),
        ],
    },
    Section {
        at: "outside_logins.*.saml",
        what: "What there is to know of a server that speaks SAML.",
        settings: &[
            setting(
                "sign_in_address",
                Takes::AddressOrNone,
                "Where people sign in there, by redirect. It begins with https://.",
            ),
            setting(
                "certificates",
                Takes::Certificates,
                "All that it signs with, each whole and in PEM. Whoever has the key to one of them can come in as anybody who is connected, so take them from the server's own settings.",
            ),
            setting(
                "address_attribute",
                Takes::TextOrNone,
                "The attribute that holds the email address of whoever comes. Empty text for none.",
            ),
            setting(
                "name_attribute",
                Takes::TextOrNone,
                "The one that holds their name. Empty text for none.",
            ),
        ],
    },
];

/// How long what another server gives out can be, as in the API.
pub const LONGEST_OF_A_SERVER: usize = 2048;

/// What a table of a look takes.
const LOOK: &[Setting] = &[
    setting(
        "colour",
        Takes::TextOrNone,
        "The one colour, such as \"#1a7f64\". Empty text for none.",
    ),
    setting(
        "line",
        Takes::TextOrNone,
        "One line of plain words, of at most 120 characters. What looks like a link, an email address or a number to call is refused. Empty text for none.",
    ),
    setting(
        "help_address",
        Takes::AddressOrNone,
        "Where somebody who cannot get in asks for help, beginning with https://. Empty text for none.",
    ),
    setting(
        "terms_address",
        Takes::AddressOrNone,
        "Where the terms of use stand. Empty text for none.",
    ),
    setting(
        "privacy_address",
        Takes::AddressOrNone,
        "Where it says what is done with what is known of somebody. Empty text for none.",
    ),
];

/// The settings of the table at `at`.
pub fn settings(at: &str) -> &'static [Setting] {
    let section = SECTIONS.iter().find(|section| section.at == at);
    section.map_or(&[], |section| section.settings)
}

/// Each setting that the API can change, with the place that sets it in a file. One that takes nothing,
/// such as a route that removes, is there by the route's name alone.
///
/// `every_setting_of_the_api_is_in_a_file_or_left_out`, in the `hallkeep` crate, fails for one that is
/// neither here nor in [`LEFT_OUT`].
pub const COVERED: &[(&str, &str)] = &[
    ("change_organization.title", "organization.title"),
    (
        "change_organization.audit_kept_days",
        "organization.audit_kept_days",
    ),
    ("change_rules.methods", "rules.methods"),
    ("change_rules.second_step", "rules.second_step"),
    ("change_rules.idle_minutes", "rules.idle_minutes"),
    ("change_rules.longest_hours", "rules.longest_hours"),
    ("give_role.role", "roles.admin"),
    ("take_role", "roles.admin"),
    ("add_group.name", "groups.*"),
    ("add_group.title", "groups.*.title"),
    ("add_group.external_id", "groups.*.external_id"),
    ("change_group.name", "groups.*.renamed_from"),
    ("change_group.title", "groups.*.title"),
    ("change_group.external_id", "groups.*.external_id"),
    ("remove_group", "groups.*"),
    ("add_group_member.person", "groups.*.members"),
    ("remove_group_member", "groups.*.members"),
    ("add_app.template", "apps.*.template"),
    ("add_app.blanks", "apps.*.blanks"),
    ("add_app.name", "apps.*"),
    ("add_app.title", "apps.*.title"),
    ("add_app.needs_full_name", "apps.*.needs_full_name"),
    ("add_app.oidc.public", "apps.*.public"),
    ("add_app.launch_address", "apps.*.launch_address"),
    (
        "add_app.oidc.redirect_addresses",
        "apps.*.redirect_addresses",
    ),
    ("add_app.oidc.logout_addresses", "apps.*.logout_addresses"),
    ("add_app.oidc.pkce_required", "apps.*.pkce_required"),
    (
        "add_app.oidc.groups_in_id_token",
        "apps.*.groups_in_id_token",
    ),
    (
        "add_app.oidc.profile_in_id_token",
        "apps.*.profile_in_id_token",
    ),
    ("add_app.oidc.offline_access", "apps.*.offline_access"),
    ("add_app.oidc.outlasts_sign_out", "apps.*.outlasts_sign_out"),
    (
        "add_app.oidc.tell_sign_out_address",
        "apps.*.tell_sign_out_address",
    ),
    ("add_app.saml.id", "apps.*.saml.id"),
    ("add_app.saml.addresses", "apps.*.saml.addresses"),
    ("add_app.saml.certificates", "apps.*.saml.certificates"),
    (
        "add_app.saml.checks_requests",
        "apps.*.saml.checks_requests",
    ),
    ("add_app.saml.naming.format", "apps.*.saml.naming.format"),
    ("add_app.saml.naming.from", "apps.*.saml.naming.from"),
    ("add_app.saml.naming.within", "apps.*.saml.naming.within"),
    (
        "add_app.saml.naming.meant_for",
        "apps.*.saml.naming.meant_for",
    ),
    ("add_app.saml.attributes", "apps.*.saml.attributes"),
    ("add_app.saml.signed", "apps.*.saml.signed"),
    ("add_app.saml.answers_anyway", "apps.*.saml.answers_anyway"),
    (
        "add_app.saml.another_account",
        "apps.*.saml.another_account",
    ),
    ("change_app.saml.id", "apps.*.saml.id"),
    ("change_app.saml.addresses", "apps.*.saml.addresses"),
    ("change_app.saml.certificates", "apps.*.saml.certificates"),
    (
        "change_app.saml.checks_requests",
        "apps.*.saml.checks_requests",
    ),
    ("change_app.saml.naming.format", "apps.*.saml.naming.format"),
    ("change_app.saml.naming.from", "apps.*.saml.naming.from"),
    ("change_app.saml.naming.within", "apps.*.saml.naming.within"),
    (
        "change_app.saml.naming.meant_for",
        "apps.*.saml.naming.meant_for",
    ),
    ("change_app.saml.attributes", "apps.*.saml.attributes"),
    ("change_app.saml.signed", "apps.*.saml.signed"),
    (
        "change_app.saml.answers_anyway",
        "apps.*.saml.answers_anyway",
    ),
    (
        "change_app.saml.another_account",
        "apps.*.saml.another_account",
    ),
    ("change_app.name", "apps.*.renamed_from"),
    ("change_app.title", "apps.*.title"),
    ("change_app.needs_full_name", "apps.*.needs_full_name"),
    ("change_app.enabled", "apps.*.enabled"),
    ("change_app.launch_address", "apps.*.launch_address"),
    (
        "change_app.oidc.redirect_addresses",
        "apps.*.redirect_addresses",
    ),
    (
        "change_app.oidc.logout_addresses",
        "apps.*.logout_addresses",
    ),
    ("change_app.oidc.pkce_required", "apps.*.pkce_required"),
    (
        "change_app.oidc.groups_in_id_token",
        "apps.*.groups_in_id_token",
    ),
    (
        "change_app.oidc.profile_in_id_token",
        "apps.*.profile_in_id_token",
    ),
    ("change_app.oidc.offline_access", "apps.*.offline_access"),
    (
        "change_app.oidc.outlasts_sign_out",
        "apps.*.outlasts_sign_out",
    ),
    (
        "change_app.oidc.tell_sign_out_address",
        "apps.*.tell_sign_out_address",
    ),
    ("remove_app", "apps.*"),
    ("new_app_secret", "apps.*.secret"),
    ("add_app_role.name", "apps.*.roles"),
    ("add_app_role.title", "apps.*.roles"),
    ("change_app_role.name", "apps.*.roles"),
    ("change_app_role.title", "apps.*.roles"),
    ("remove_app_role", "apps.*.roles"),
    ("grant_access.app", "opened_apps.*"),
    ("grant_access.group", "apps.*.access"),
    ("grant_access.person", "apps.*.access"),
    ("grant_access.role", "apps.*.access"),
    ("remove_access", "opened_apps.*.access"),
    ("add_front_check.host", "apps.*.front_check.host"),
    (
        "add_front_check.proxy_networks",
        "apps.*.front_check.proxy_networks",
    ),
    (
        "add_front_check.refuse_sent_headers",
        "apps.*.front_check.refuse_sent_headers",
    ),
    ("change_front_check.host", "apps.*.front_check.host"),
    (
        "change_front_check.proxy_networks",
        "apps.*.front_check.proxy_networks",
    ),
    (
        "change_front_check.refuse_sent_headers",
        "apps.*.front_check.refuse_sent_headers",
    ),
    ("end_front_check", "apps.*.front_check"),
    ("new_proxy_key", "apps.*.front_check.proxy_key"),
    ("change_provisioning.address", "apps.*.provisioning.address"),
    ("change_provisioning.closing", "apps.*.provisioning.closing"),
    (
        "change_provisioning.puts_right",
        "apps.*.provisioning.puts_right",
    ),
    (
        "change_provisioning.ways.external_ids",
        "apps.*.provisioning.external_ids",
    ),
    (
        "change_provisioning.ways.keeps_user_name",
        "apps.*.provisioning.keeps_user_name",
    ),
    (
        "change_provisioning.ways.finds_by_external_id",
        "apps.*.provisioning.finds_by_external_id",
    ),
    (
        "change_provisioning.ways.finds_by_address",
        "apps.*.provisioning.finds_by_address",
    ),
    (
        "change_provisioning.ways.changes",
        "apps.*.provisioning.changes",
    ),
    (
        "change_provisioning.ways.closed_holds_address",
        "apps.*.provisioning.closed_holds_address",
    ),
    (
        "change_provisioning.ways.groups",
        "apps.*.provisioning.groups",
    ),
    (
        "change_provisioning.ways.plain_json",
        "apps.*.provisioning.plain_json",
    ),
    ("change_look.colour", "organization.look.colour"),
    ("change_look.line", "organization.look.line"),
    ("change_look.help_address", "organization.look.help_address"),
    (
        "change_look.terms_address",
        "organization.look.terms_address",
    ),
    (
        "change_look.privacy_address",
        "organization.look.privacy_address",
    ),
    ("change_app_look.colour", "apps.*.look.colour"),
    ("change_app_look.line", "apps.*.look.line"),
    ("change_app_look.help_address", "apps.*.look.help_address"),
    ("change_app_look.terms_address", "apps.*.look.terms_address"),
    (
        "change_app_look.privacy_address",
        "apps.*.look.privacy_address",
    ),
    ("let_people_sign_up.domains", "apps.*.sign_up.domains"),
    ("let_people_sign_up.waits", "apps.*.sign_up.waits"),
    ("let_people_sign_up.own", "apps.*.sign_up.own"),
    (
        "let_people_sign_up.keeps_apart",
        "apps.*.sign_up.keeps_apart",
    ),
    ("stop_sign_up", "apps.*.sign_up.open"),
    ("change_person.given_name", "people.*.given_name"),
    ("change_person.family_name", "people.*.family_name"),
    ("add_outside_login.kind", "outside_logins.*.kind"),
    ("add_outside_login.issuer", "outside_logins.*.issuer"),
    ("add_outside_login.title", "outside_logins.*"),
    ("add_outside_login.client_id", "outside_logins.*.client_id"),
    (
        "add_outside_login.only_domain",
        "outside_logins.*.only_domain",
    ),
    (
        "add_outside_login.only_with.claim",
        "outside_logins.*.only_with",
    ),
    (
        "add_outside_login.only_with.is",
        "outside_logins.*.only_with",
    ),
    ("add_outside_login.lets_in", "outside_logins.*.lets_in"),
    (
        "add_outside_login.saml.sign_in_address",
        "outside_logins.*.saml.sign_in_address",
    ),
    (
        "add_outside_login.saml.certificates",
        "outside_logins.*.saml.certificates",
    ),
    (
        "add_outside_login.saml.address_attribute",
        "outside_logins.*.saml.address_attribute",
    ),
    (
        "add_outside_login.saml.name_attribute",
        "outside_logins.*.saml.name_attribute",
    ),
    (
        "change_outside_login.title",
        "outside_logins.*.renamed_from",
    ),
    ("change_outside_login.issuer", "outside_logins.*.issuer"),
    (
        "change_outside_login.client_id",
        "outside_logins.*.client_id",
    ),
    (
        "change_outside_login.only_domain",
        "outside_logins.*.only_domain",
    ),
    (
        "change_outside_login.only_with.claim",
        "outside_logins.*.only_with",
    ),
    (
        "change_outside_login.only_with.is",
        "outside_logins.*.only_with",
    ),
    ("change_outside_login.lets_in", "outside_logins.*.lets_in"),
    (
        "change_outside_login.saml.sign_in_address",
        "outside_logins.*.saml.sign_in_address",
    ),
    (
        "change_outside_login.saml.certificates",
        "outside_logins.*.saml.certificates",
    ),
    (
        "change_outside_login.saml.address_attribute",
        "outside_logins.*.saml.address_attribute",
    ),
    (
        "change_outside_login.saml.name_attribute",
        "outside_logins.*.saml.name_attribute",
    ),
    ("remove_outside_login", "outside_logins.*"),
    ("turn_off_outside_login", "outside_logins.*.enabled"),
];

/// What the API can change and no file says, with the reason. One with a dot is a setting, and one
/// without is a whole route.
pub const LEFT_OUT: &[(&str, &str)] = &[
    (
        "put_look_picture",
        "A file holds no pictures, and applying one never touches them.",
    ),
    ("remove_look_picture", "As for setting it."),
    ("put_look_picture_dark", "As for the other picture."),
    ("remove_look_picture_dark", "As for setting it."),
    ("put_app_look_picture", "As for the organization's."),
    ("remove_app_look_picture", "As for setting it."),
    ("put_app_look_picture_dark", "As for the organization's."),
    ("remove_app_look_picture_dark", "As for setting it."),
    (
        "add_app.saml",
        "A file does not say yet how an app uses SAML. An export names each app that does.",
    ),
    ("change_app.saml", "As for adding one."),
    (
        "add_saml_key",
        "What it signs with is a secret that nobody is shown, so no file has it.",
    ),
    (
        "sign_with_saml_key",
        "It is done once, when each app has the certificate, which no file knows.",
    ),
    ("end_saml_key", "It ends for good, and is done once."),
    ("read_saml_metadata", "It only looks."),
    (
        "change_provisioning.token",
        "It is a secret that Hallkeep has to use, so it is no hash, and the app is tried with it at once. So an app is connected by hand, and a file says how from then on.",
    ),
    (
        "remove_provisioning",
        "It leaves accounts open that nothing here closes after, so it is done by hand.",
    ),
    (
        "say_whose_workspace",
        "It is said by somebody who has looked in the app, and closes accounts that wait for it.",
    ),
    ("preview_accounts", "It only looks."),
    (
        "agree_to_preview",
        "It is a yes to what somebody has read, once.",
    ),
    (
        "agree_to_accounts",
        "It is a yes to what somebody has read, once.",
    ),
    (
        "try_accounts_again",
        "It asks an app again at once what it was asked before, and changes no setting.",
    ),
    (
        "say_account_not_theirs",
        "It is said of what somebody has read, once.",
    ),
    ("check_saml_change", "It only looks."),
    ("are_known_again", "It only looks."),
    (
        "set_saml_person_id",
        "Whose something at an app is, is said by somebody who knows, for one person at a time.",
    ),
    ("end_saml_person_id", "As for giving one."),
    (
        "change_organization.name",
        "Files, commands and addresses find the organization by it, so it is changed by itself and by hand. In a file it says which organization the file is for.",
    ),
    (
        "add_key",
        "A key is a secret that is shown once to whoever makes it, and it ends by itself. It is no setup to keep.",
    ),
    ("end_key", "As for making one."),
    ("renew_key", "As for making one."),
    (
        "change_rules.owners_with_passkey",
        "Whoever names them is an owner who is signed in and has just shown that they get in. A file shows nothing.",
    ),
    (
        "change_organization.agents_need_approval",
        "Only a person changes it, signed in. A file is mostly applied by an agent, and is never the way around that.",
    ),
    (
        "end_agent",
        "An agent comes with its first key, which no file makes, and it ends for good.",
    ),
    (
        "offer_app",
        "It asks another organization, which answers. A file cannot say how it is afterwards.",
    ),
    (
        "close_app",
        "It ends what two organizations agreed on, and both know of it.",
    ),
    ("accept_offer", "It is an answer, given once."),
    ("refuse_offer", "It is an answer, given once."),
    (
        "let_people_sign_up.owner",
        "The first time it makes an organization and invites its owner, which no file does. After that a file says whether people can sign up.",
    ),
    (
        "make_customer",
        "Customers come and go by the thousand, each made with an invitation to its owner. A file is one organization's setup.",
    ),
    (
        "let_app_make_customers",
        "A file does not say yet whether an app's own key makes its customers (ticket 42).",
    ),
    ("stop_app_making_customers", "As for letting it."),
    (
        "change_customer",
        "As for making one: it is the app that keeps what it calls them.",
    ),
    (
        "give_up_app",
        "It ends what two organizations agreed on, and both know of it.",
    ),
    (
        "accept_access_request",
        "It is an answer to somebody, given once. A file gives access as such.",
    ),
    ("decline_access_request", "It is an answer, given once."),
    (
        "invite",
        "It asks somebody, who answers once, and it ends by itself. A file names whoever has joined.",
    ),
    ("invite_again", "As for inviting."),
    ("end_invitation", "As for inviting."),
    (
        "start_recovery",
        "It sends somebody a letter once, and what they do with it is theirs.",
    ),
    (
        "write_to_not_come",
        "It sends several people a letter once, as for one.",
    ),
    (
        "end_restore",
        "An owner says it once after a restore, and it sets nothing.",
    ),
    (
        "stop_recovery",
        "It ends what was started once, and sets nothing.",
    ),
    (
        "change_person.name",
        "What somebody is called is theirs. A file sets only their first and last name, which apps ask for.",
    ),
    (
        "change_person.address",
        "What somebody is shown with is theirs, and a file finds them by it.",
    ),
    (
        "end_membership",
        "Nobody is put out of the organization because a line is missing in a file.",
    ),
    (
        "end_memberships.people",
        "Nobody is put out of the organization because a line is missing in a file.",
    ),
    (
        "set_leave_dates.people",
        "A file says how things are to be. A date is one act, and is over when it has come.",
    ),
    (
        "set_leave_dates.at",
        "A file says how things are to be. A date is one act, and is over when it has come.",
    ),
    (
        "set_leave_date.at",
        "A file says how things are to be. A date is one act on one person, and is over when it has come.",
    ),
    (
        "take_back_leave_date",
        "Nobody stays because a line is missing in a file.",
    ),
    (
        "tick_departure_line.line",
        "A tick says that somebody has done one thing about somebody who left. A file says how things are to be.",
    ),
    ("untick_departure_line", "As for ticking a line."),
    (
        "change_mail",
        "Only a letter shows whether a mail server, its login and its password work together, so they are set and tried by hand. An exported file says when there are such settings.",
    ),
    (
        "remove_name",
        "It cannot be taken back, and is about one person who has left. An owner does it by hand.",
    ),
    (
        "end_organization",
        "Nobody ends an organization because a line is missing in a file. An owner does it by hand.",
    ),
    ("remove_mail", "As for changing it."),
    ("test_mail", "It sends a letter and sets nothing."),
    (
        "add_outside_login.client_secret",
        "Hallkeep needs the secret itself at the other server, and a plan would have to keep it. It is given by itself, from a file or standard input.",
    ),
    ("change_outside_login.client_secret", "As for adding one."),
    (
        "change_outside_login.saml.taken_because",
        "It goes with a certificate that is taken from a login in use, which no file does.",
    ),
    (
        "add_outside_login.saml.taken_because",
        "As for changing one.",
    ),
    ("read_outside_login_metadata", "It only looks."),
    (
        "remove_outside_account",
        "It mends one mistake, and no file says which account somebody has.",
    ),
    (
        "turn_on_outside_login",
        "It takes an owner who reads what it does, and who is there. A file can say that one is off.",
    ),
    (
        "turn_off_outside_login.end_agents",
        "Agents come with their first keys, which no file makes, and end for good.",
    ),
    (
        "open_outside_login_to_customers",
        "It says who comes in at other organizations, so whoever does it is there, or waits for a yes. A file leaves it as it is.",
    ),
    ("close_outside_login_to_customers", "As for opening it."),
    ("make_plan", "It is how a file is used."),
    (
        "weigh_rules",
        "It says what a change would do and sets nothing.",
    ),
    ("apply_plan", "It is how a file is used."),
    (
        "add_domain.domain",
        "A domain counts once a record is set in its DNS, with a value that Hallkeep gives when it is added, so a file cannot set one up by itself.",
    ),
    (
        "check_domain",
        "It looks for that record, and sets nothing up.",
    ),
    ("remove_domain", "As for adding one."),
    ("let_join_by_domain", "As for adding one."),
    ("stop_join_by_domain", "As for adding one."),
];
