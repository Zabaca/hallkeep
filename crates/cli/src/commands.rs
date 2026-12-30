//! What can be typed after `hallkeep` to talk to a running Hallkeep.

use crate::customers::CustomerCommand;
use std::path::PathBuf;

use clap::{Args, Subcommand};

use crate::approvals::Approvals;
use crate::asking::Asking;
use crate::config_files::ConfigFiles;
use crate::explain::Explain;
use crate::front_check::FrontCheck;
use crate::import::{Import, PeopleToBring, Source};
use crate::look::Look;
use crate::organization::{ItsVersion, Organization, OrganizationToCreate, SettingsCommand};
use crate::outside::Outside;
use crate::people::{Membership, People};
use crate::place::Place;
use crate::problem::Problem;
use crate::provisioning::Provisioning;
use crate::saml::Saml;

/// How long a key works, as the API has it too.
const USUAL_DAYS: u16 = 90;
const LONGEST_DAYS: u16 = 365;

/// `M` is what `key create --owner` and `organization create` need at the machine itself. That is for the program to do, since
/// nothing here reaches the database.
#[derive(Subcommand)]
pub enum Command<M: Args> {
    /// Say who the key is for, and what it may do.
    Whoami {
        #[command(flatten)]
        place: Place,
    },
    /// The apps that people sign in to.
    App {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: AppCommand,
    },
    /// Who may open which app.
    Access {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: AccessCommand,
    },
    /// Groups, and who is in them.
    Group {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: GroupCommand,
    },
    /// The people of the organization.
    Person {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: PersonCommand,
    },
    /// Keys for agents: programs that call Hallkeep, as this command does.
    Key {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: KeyCommand<M>,
    },
    /// Show what happened and who did it, the newest first.
    Audit {
        #[command(flatten)]
        place: Place,
        #[command(flatten)]
        filter: AuditFilter,
    },
    /// Servers with their keys, saved so that they need not be given each time.
    Profile {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: ProfileCommand,
    },
    #[command(flatten)]
    People(People),
    #[command(flatten)]
    Organization(Organization<M>),
    #[command(flatten)]
    FrontCheck(FrontCheck),
    #[command(flatten)]
    Look(Look),
    #[command(flatten)]
    Saml(Saml),
    #[command(flatten)]
    Outside(Outside),
    #[command(flatten)]
    Provisioning(Provisioning),
    #[command(flatten)]
    ConfigFiles(ConfigFiles),
    #[command(flatten)]
    Approvals(Approvals),
    #[command(flatten)]
    Asking(Asking),
    #[command(flatten)]
    Explain(Explain),
    #[command(flatten)]
    Import(Import<M>),
}

impl<M: Args> Command<M> {
    pub(crate) fn place(&self) -> &Place {
        match self {
            Self::Whoami { place }
            | Self::App { place, .. }
            | Self::Access { place, .. }
            | Self::Group { place, .. }
            | Self::Person { place, .. }
            | Self::Key { place, .. }
            | Self::Audit { place, .. }
            | Self::Profile { place, .. } => place,
            Self::People(command) => command.place(),
            Self::Organization(command) => command.place(),
            Self::FrontCheck(command) => command.place(),
            Self::Look(command) => command.place(),
            Self::Saml(command) => command.place(),
            Self::Outside(command) => command.place(),
            Self::Provisioning(command) => command.place(),
            Self::ConfigFiles(command) => command.place(),
            Self::Approvals(command) => command.place(),
            Self::Asking(command) => command.place(),
            Self::Explain(command) => command.place(),
            Self::Import(command) => command.place(),
        }
    }

    /// Whether whoever typed this wants JSON.
    pub fn json(&self) -> bool {
        self.place().json
    }

    /// The first key, when that is what was asked for, and how many days it is to work. It is made at
    /// the machine itself.
    pub fn owner_key(&self) -> Option<Result<(&KeyToCreate<M>, u16), Problem>> {
        match self {
            Self::Key {
                place,
                command: KeyCommand::Create(create),
            } if create.owner => Some(create.at_the_machine(place).map(|days| (create, days))),
            _ => None,
        }
    }

    /// Another organization, when that is to be made, which is done at the machine itself too.
    pub fn organization_to_create(&self) -> Option<Result<&OrganizationToCreate<M>, Problem>> {
        let Self::Organization(Organization::Settings {
            place,
            command: SettingsCommand::Create(create),
        }) = self
        else {
            return None;
        };
        Some(place.elsewhere().map_or(Ok(create), |flag| {
            Err(Problem::usage(
                "machine_and_server_given",
                format!(
                    "An organization is made in the database of the machine this runs on, and {flag} is about a server elsewhere. Nothing was made."
                ),
                format!("Leave out {flag}, and run this on the machine that Hallkeep runs on."),
            ))
        }))
    }
}

impl<M: Args> Command<M> {
    /// Who is to come from another login server, and what to read there. That is done at the machine itself too.
    pub fn people_to_bring(&self) -> Option<Result<(&PeopleToBring<M>, Source), Problem>> {
        let Self::Import(command) = self else {
            return None;
        };
        let people = command.people()?;
        let source = people.source(command.place());
        Some(source.map(|source| (people, source)))
    }
}

impl<M: Args> KeyToCreate<M> {
    fn at_the_machine(&self, place: &Place) -> Result<u16, Problem> {
        if let Some(flag) = place.elsewhere() {
            return Err(Problem::usage(
                "owner_and_server_given",
                format!(
                    "With --owner the key is made in the database of the machine this runs on, and {flag} is about a server elsewhere. No key was made."
                ),
                format!(
                    "Leave out {flag}, and run this on the machine that Hallkeep runs on. Or leave out --owner, and make a key over the server with --role."
                ),
            ));
        }
        let days = self.days.unwrap_or(USUAL_DAYS);
        if !(1..=LONGEST_DAYS).contains(&days) {
            return Err(Problem::usage(
                "value_wrong",
                format!(
                    "A key works from 1 to {LONGEST_DAYS} days, and --days says {days}. No key was made."
                ),
                format!(
                    "Give --days a number from 1 to {LONGEST_DAYS}, or leave it out for {USUAL_DAYS}."
                ),
            ));
        }
        Ok(days)
    }
}

/// So that a creation can be repeated without being done twice.
#[derive(Args)]
pub struct Once {
    /// Any text of your own for this one creation. Sent again within a day with the same request, it
    /// gives what was made before instead of making another
    #[arg(long, value_name = "TEXT")]
    pub idempotency_key: Option<String>,
}

#[derive(Subcommand)]
pub enum AppCommand {
    /// Add an app. Prints what its own settings page asks for, with the secret, once.
    Add {
        /// Its short name, for commands and files, such as grafana-prod. Without it, the template's
        #[arg(required_unless_present = "template")]
        name: Option<String>,
        /// An app that Hallkeep knows, from "hallkeep app templates". It says the rest, and what you
        /// give here counts before it
        #[arg(long, value_name = "NAME")]
        template: Option<String>,
        /// What the template asks for, such as app_url=https://grafana.example.com. Repeat it for
        /// more
        #[arg(long = "blank", value_name = "NAME=VALUE", requires = "template")]
        blanks: Vec<String>,
        /// What people read, such as "Grafana". Without it, the name
        #[arg(long)]
        title: Option<String>,
        /// Where people may be sent after they signed in. The app's documentation calls it redirect
        /// URI or callback URL. Repeat it for more. An app that gets a front check needs none
        #[arg(long = "redirect", value_name = "ADDRESS")]
        redirects: Vec<String>,
        /// Where people may be sent after they signed out. Repeat it for more
        #[arg(long = "logout", value_name = "ADDRESS")]
        logouts: Vec<String>,
        /// The app cannot keep a secret, as in a browser or on a phone. It gets none and uses PKCE
        #[arg(long)]
        public: bool,
        /// Let the app do without PKCE. Only for one that cannot do it
        #[arg(long)]
        no_pkce: bool,
        /// Name the person's groups and roles in the ID token too, for an app that reads them only
        /// there
        #[arg(long)]
        groups_in_id_token: bool,
        /// Put the person's name and address in the ID token too, as far as the app asks for them, for an
        /// app that reads them only there
        #[arg(long)]
        profile_in_id_token: bool,
        /// Where the page with a person's apps leads. Without it the app is named there and is no
        /// link
        #[arg(long = "launch", value_name = "ADDRESS")]
        launch_address: Option<String>,
        /// Give the app a refresh token when it asks for one, for what it does while nobody is
        /// there
        #[arg(long)]
        offline_access: bool,
        /// Let that token go on working when the person signs out of Hallkeep
        #[arg(long, requires = "offline_access")]
        outlasts_sign_out: bool,
        /// Where to tell the app that someone signed out. Its documentation calls it back-channel
        /// logout
        #[arg(long = "tell-sign-out", value_name = "ADDRESS")]
        tell_sign_out_address: Option<String>,
        /// Say that the app needs a first and a last name of each person, so that whoever lacks one is
        /// named
        #[arg(long)]
        needs_full_name: bool,
        #[command(flatten)]
        once: Once,
    },
    /// List the apps.
    List,
    /// List the apps that Hallkeep knows how to connect, with what each asks for.
    Templates {
        /// One of them, to see what to do in it before it is added. An app with SAML mostly wants
        /// Hallkeep's values first and shows its own after
        name: Option<String>,
    },
    /// Show one app, with what its own settings page asks for, but for the secret.
    Show {
        /// Its short name or its id
        app: String,
    },
    /// Change what is given of an app, and leave the rest as it is.
    Change(AppToChange),
    /// Make a new secret for an app. The one before stops working at once.
    ///
    /// For an app that nobody has opened from here yet Hallkeep looks first whether people who came from authentik can
    /// open it. When no id is kept by which the app knows them, it says so and makes none. When some have one and
    /// others not, it makes the secret, and says of how many.
    NewSecret {
        /// Its short name or its id
        app: String,
        /// The app was never at authentik, or is to take everybody for somebody new
        #[arg(long)]
        without_ids: bool,
        #[command(flatten)]
        version: Version,
    },
    /// Show whether people whom nobody invited can sign up to an app, let them, or stop it.
    ///
    /// Whoever signs up belongs to an organization that is made for them the first time, called "Customers
    /// of" and the app's title, and can open this app. Whoever has signed up stays when it is stopped. Whom it lets
    /// sign up and whether they wait stays as it is until something else is said, also when it is stopped and
    /// started again. With "--own" each makes an organization of their own instead, as its owner.
    SignUp {
        /// Its short name or its id
        app: String,
        /// Let people sign up. The first time, this address gets a letter with an invitation to own their
        /// organization. Later the owner stays who they are, whatever is given here
        #[arg(long, value_name = "ADDRESS")]
        owner: Option<String>,
        /// Let only addresses at this domain sign up, and at none below it. Once for each. These take the place of
        /// all that were named before
        #[arg(long, value_name = "DOMAIN", conflicts_with = "all_domains")]
        only: Vec<String>,
        /// Let every address sign up again
        #[arg(long)]
        all_domains: bool,
        /// Have each who signs up make an organization of their own. It takes "--keeps-apart", also each time that it is
        /// started again
        #[arg(long, conflicts_with_all = ["one_for_all", "wait"])]
        own: bool,
        /// Say that the app keeps its customers apart: it keeps all that it has by the "organization" that it is told
        /// with each sign-in. If it does not, whoever signs up can see or change what other customers have there, and
        /// whoever was ended gets back what they had. Whoever signs up owns their organization, and can give themselves
        /// every role that the app has. So no role may open anything of another customer, or of yours. Your own people
        /// are those of your organization's id
        #[arg(long)]
        keeps_apart: bool,
        /// Have whoever signs up go into one organization with all others again
        #[arg(long)]
        one_for_all: bool,
        /// Have whoever signs up wait until somebody there gives them access
        #[arg(long, conflicts_with = "no_wait")]
        wait: bool,
        /// Let whoever signs up open the app at once. Whoever waits already goes on waiting
        #[arg(long)]
        no_wait: bool,
        /// Let nobody new sign up
        #[arg(long, conflicts_with_all = ["owner", "only", "all_domains", "own", "keeps_apart", "one_for_all", "wait", "no_wait"])]
        off: bool,
    },
    /// List the organizations that an app is open or offered to. "hallkeep offer make" offers it.
    OpenedTo {
        /// Its short name or its id
        app: String,
    },
    /// Close an app to an organization, or take back the offer. The access that was given there goes.
    Close {
        /// Its short name or its id
        app: String,
        /// The organization's id, from "hallkeep app opened-to"
        #[arg(long, value_name = "ID")]
        to: String,
    },
    /// The organizations that were made for an app, as its customers.
    Customers {
        #[command(subcommand)]
        command: CustomerCommand,
    },
    /// List the apps of other organizations that are open to this one.
    FromOthers,
    /// Give up an app of another organization. The access that was given to it here goes.
    GiveUp {
        /// Its id, from "hallkeep app from-others"
        id: String,
    },
    /// Remove an app, and all access to it. Added again, one with OpenID Connect gets another client id and
    /// secret.
    ///
    /// When something goes with it that nobody can make again, such as the ids by which it knows people, the
    /// command says what, removes nothing and ends with exit code 10.
    Remove {
        /// Its short name or its id
        app: String,
        /// Remove it with what goes for good, which the command says without this
        #[arg(long)]
        for_good: bool,
        #[command(flatten)]
        version: Version,
    },
}

#[derive(Args)]
pub struct AppToChange {
    /// Its short name or its id
    pub app: String,
    /// Another short name. Commands and files that use the old one no longer find it
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long, help = "What people read")]
    pub title: Option<String>,
    /// With false, nobody can sign in to it, and nothing else about it is lost. With true, all who
    /// were given access can again, also in other organizations that it is open to. Whoever is in an app
    /// with SAML when it is turned off stays in until it ends that itself
    #[arg(long, value_name = "true|false")]
    pub enabled: Option<bool>,
    /// Where people may be sent after they signed in. These take the place of all that are there, but
    /// for that of its front check
    #[arg(long = "redirect", value_name = "ADDRESS")]
    pub redirects: Vec<String>,
    /// Where people may be sent after they signed out. These take the place of all that are there
    #[arg(long = "logout", value_name = "ADDRESS")]
    pub logouts: Vec<String>,
    /// Whether the app has to use PKCE
    #[arg(long, value_name = "true|false")]
    pub pkce: Option<bool>,
    /// Whether the ID token names the person's groups and roles too
    #[arg(long, value_name = "true|false")]
    pub groups_in_id_token: Option<bool>,
    /// Whether the ID token has the person's name and address too. Counts from the next sign-in to the
    /// app: one that is signed in gets what it got before at each refresh, until that sign-in ends
    #[arg(long, value_name = "true|false")]
    pub profile_in_id_token: Option<bool>,
    /// Where the page with a person's apps leads. With empty text the app is named there and is no
    /// link
    #[arg(long = "launch", value_name = "ADDRESS")]
    pub launch_address: Option<String>,
    /// Whether the app gets a refresh token when it asks for one
    #[arg(long, value_name = "true|false")]
    pub offline_access: Option<bool>,
    /// Whether that token goes on working when the person signs out of Hallkeep. It counts for those who
    /// sign in to the app from then on
    #[arg(long, value_name = "true|false")]
    pub outlasts_sign_out: Option<bool>,
    /// Where to tell the app that someone signed out. With empty text it is no longer told
    #[arg(long = "tell-sign-out", value_name = "ADDRESS")]
    pub tell_sign_out_address: Option<String>,
    /// Whether it needs a first and a last name of each person, so that whoever lacks one is named
    #[arg(long, value_name = "true|false")]
    pub needs_full_name: Option<bool>,
    #[command(flatten)]
    pub version: Version,
}

#[derive(Args)]
pub struct Version {
    /// Do it only when the app is still at this version
    #[arg(long, value_name = "NUMBER")]
    pub if_version: Option<i64>,
}

/// Whom access is given to.
#[derive(Args)]
#[group(required = true, multiple = false)]
pub struct To {
    /// A group's short name or id
    #[arg(long)]
    pub group: Option<String>,
    /// A person's email address or id
    #[arg(long)]
    pub person: Option<String>,
}

#[derive(Subcommand)]
pub enum AccessCommand {
    /// Let a person, or everyone in a group, open an app.
    Grant {
        /// The app's short name or id
        #[arg(long)]
        app: String,
        #[command(flatten)]
        to: To,
        /// What it makes them in the app: one of the roles from "hallkeep app-role list"
        #[arg(long)]
        role: Option<String>,
        #[command(flatten)]
        once: Once,
    },
    /// Say who can open an app, through which access, and why the others cannot.
    Who {
        /// The app's short name or id
        app: String,
        /// Only who is called something like this
        #[arg(long, value_name = "WORDS")]
        search: Option<String>,
        /// Only those who can, or with false only those who cannot
        #[arg(long, value_name = "true|false")]
        opens: Option<bool>,
        /// Also those who have left
        #[arg(long)]
        ended: bool,
    },
    /// Say which apps a person can open, through which access, and why not the others.
    What {
        /// Their email address or id
        person: String,
        /// Only those they can open, or with false only those they cannot
        #[arg(long, value_name = "true|false")]
        opens: Option<bool>,
    },
    /// List the access that was given.
    List {
        /// Only to this app: its short name or id
        #[arg(long)]
        app: Option<String>,
        /// Only what was given to this group: its short name or id
        #[arg(long)]
        group: Option<String>,
        /// Only what was given to this person directly, and not to their groups: their email address
        /// or id
        #[arg(long)]
        person: Option<String>,
        /// Only what was given to groups, whichever they are, or to people directly
        #[arg(long, value_parser = ["person", "group"])]
        given_to: Option<String>,
    },
    /// Take access away. Whoever also has it in another way, such as through a group, keeps that.
    Remove(AccessToRemove),
}

#[derive(Args)]
pub struct AccessToRemove {
    /// Its id, from "hallkeep access list". Or say whose access to what with the flags
    #[arg(required_unless_present = "app", conflicts_with_all = ["app", "group", "person"])]
    pub id: Option<String>,
    /// The app's short name or id
    #[arg(long)]
    pub app: Option<String>,
    /// A group's short name or id
    #[arg(long, requires = "app", conflicts_with = "person")]
    pub group: Option<String>,
    /// A person's email address or id
    #[arg(long, requires = "app")]
    pub person: Option<String>,
}

#[derive(Subcommand)]
pub enum GroupCommand {
    /// Add a group with nobody in it.
    Add {
        /// Its short name, for commands and files, such as staff
        name: String,
        /// What people read, such as "Staff". Without it, the name
        #[arg(long)]
        title: Option<String>,
        /// What another system calls it, if one keeps the groups
        #[arg(long, value_name = "TEXT")]
        external_id: Option<String>,
        #[command(flatten)]
        once: Once,
    },
    /// Change what is given of a group, and leave the rest as it is.
    Change {
        /// Its short name or its id
        group: String,
        /// Another short name. Apps, commands and files that use the old one no longer find it
        #[arg(long)]
        name: Option<String>,
        #[arg(long, help = "What people read")]
        title: Option<String>,
        /// What another system calls it. Empty text takes that away
        #[arg(long, value_name = "TEXT")]
        external_id: Option<String>,
        #[command(flatten)]
        version: ItsVersion,
    },
    /// List the groups.
    List,
    /// Show one group and who is in it.
    Show {
        /// Its short name or its id
        group: String,
    },
    /// Remove a group and the access it has. Its members lose the apps they had through it alone.
    Remove {
        /// Its short name or its id
        group: String,
    },
    /// Put a person in a group, which gives them the access that the group has.
    AddMember {
        /// The group's short name or its id
        group: String,
        /// The person's email address or id
        #[arg(long)]
        person: String,
    },
    /// Take a person out of a group, and with it the access they had through it.
    RemoveMember {
        /// The group's short name or its id
        group: String,
        /// The person's email address or id
        #[arg(long)]
        person: String,
    },
}

#[derive(Subcommand)]
pub enum PersonCommand {
    /// List the people.
    List {
        /// Only who has this email address
        #[arg(long)]
        address: Option<String>,
        /// Only who is in this group: its short name or id
        #[arg(long)]
        group: Option<String>,
        /// Also those who have left
        #[arg(long)]
        ended: bool,
    },
    /// Show one person, with their roles and groups.
    Show {
        /// Their email address or id
        person: String,
    },
    /// Give a person a role inside Hallkeep, up to your own.
    GiveRole {
        /// Their email address or id. To make an owner, the id
        person: String,
        /// owner, admin, helper, auditor or member
        role: String,
    },
    /// Take a role inside Hallkeep from a person. They stay in the organization, with their apps. The keys
    /// they made do no more than they may, and it says which do less.
    TakeRole {
        /// Their email address or id
        person: String,
        /// owner, admin, helper, auditor or member
        role: String,
    },
    #[command(flatten)]
    Membership(Membership),
}

#[derive(Subcommand)]
pub enum KeyCommand<M: Args> {
    /// Make a key for an agent, and the agent too when it is not there yet. Prints the key, once. It never
    /// does more than you may, also later.
    Create(KeyToCreate<M>),
    /// List the keys, also those that have ended. DOES is the role that each acts with now, which is less
    /// than its agent's when whoever made it may do less.
    List,
    /// Make another key for the same agent that is good for the same, on your word. The one before goes on
    /// until you end it. Prints the new key, once.
    Renew {
        /// Its id, from "hallkeep key list". This is not the key itself
        id: String,
        #[command(flatten)]
        once: Once,
    },
    /// End a key. It stops working at once.
    End {
        /// Its id, from "hallkeep key list". This is not the key itself
        id: String,
    },
}

#[derive(Args)]
pub struct KeyToCreate<M: Args> {
    /// The short name of the agent that will use it, such as deploy-agent. With --owner it can be
    /// left out
    #[arg(required_unless_present = "owner")]
    pub agent: Option<String>,
    /// What the agent may do: auditor reads everything, admin changes everything but who is an owner,
    /// owner everything. Needed for a new agent. One that is there keeps the role it has
    #[arg(long, conflicts_with = "owner")]
    pub role: Option<String>,
    /// How many days it works, up to 365 and no longer than the key that makes it. Without this, 90,
    /// or until that key ends
    #[arg(long)]
    pub days: Option<u16>,
    /// A key that only reads, whatever the agent's role
    #[arg(long, conflicts_with = "owner")]
    pub read_only: bool,
    /// A key that changes something of this app alone: its short name or its id. Repeat it for more. It
    /// reads all that its role does
    #[arg(long = "app", value_name = "APP", conflicts_with = "owner")]
    pub apps: Vec<String>,
    #[command(flatten)]
    pub once: Once,
    /// Make a key that may do everything, at the machine Hallkeep runs on and without another key.
    /// This is how the first one is made. It works in the database, and not over --server
    #[arg(
        long,
        help_heading = "At the machine itself",
        conflicts_with = "idempotency_key"
    )]
    pub owner: bool,
    /// The organization's short name, when there are several
    #[arg(long, help_heading = "At the machine itself", requires = "owner")]
    pub organization: Option<String>,
    #[command(flatten, next_help_heading = "At the machine itself")]
    pub machine: M,
}

#[derive(Args)]
pub struct AuditFilter {
    /// Only this kind of entry, such as access_given
    #[arg(long)]
    pub kind: Option<String>,
    /// Only what this person or agent did: their id
    #[arg(long, value_name = "ID")]
    pub actor: Option<String>,
    /// Only what names this app, group, person, agent or key: its id. Given twice, only what names both,
    /// such as an app and the person who was let into it
    #[arg(long, value_name = "ID")]
    pub about: Vec<String>,
    /// Only what a person was shown this reference for, when something went wrong for them
    #[arg(long)]
    pub reference: Option<String>,
    /// Only from this time on, such as 2027-01-10T00:00:00Z
    #[arg(long, value_name = "TIME")]
    pub from: Option<String>,
    /// Only before this time
    #[arg(long, value_name = "TIME")]
    pub until: Option<String>,
    /// How many entries at most
    #[arg(long, value_name = "NUMBER", default_value_t = 50, value_parser = clap::value_parser!(u32).range(1..))]
    pub limit: u32,
    /// Write all that fits to this new file, one entry in JSON on each line
    #[arg(long, value_name = "FILE", conflicts_with = "limit")]
    pub export: Option<PathBuf>,
}

#[derive(Subcommand)]
pub enum ProfileCommand {
    /// Save the server and the key that are given with flags or variables, after trying them.
    Save {
        /// What to call it. "default" is used whenever nothing else is said
        #[arg(default_value = "default")]
        name: String,
    },
    /// List what is saved, without the keys.
    List,
    /// Forget one. Its key goes on working until it is ended.
    Remove { name: String },
}
