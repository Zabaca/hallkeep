//! Exporting, planning and applying configuration files (ticket 16).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use axum::http::{HeaderValue, Method};
use hallkeep_config::{File, Kept, LONGEST, LONGEST_NAME, SecretKind, SecretRef, values};
use hallkeep_core::{
    AccessId, Acting, Actor, AppId, Does, Effort, Failure, GroupId, Kind, MOST_WAYS, MembershipId,
    NamesThen, OutsideLoginId, Permission, Plan, PlanEntry, PlanFailure, PlanId, Pointed, Ref,
    Role, SIGN_UP_OPEN, SamlSetup, Thing, Wanted, without_marks,
};
use hallkeep_keys::{RandomToken, TokenKind};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Read, flag, shortened, text, wrong};
use crate::problem::{Code, Fault, MOST_FAULTS, Problem};
use crate::route::{Answer, Call};
use crate::saml::{AS_THE_APP_SAYS, unfit};
use crate::shown::Note;
use crate::{App, Route, Storage, rules};

mod beforehand;
mod desk;
pub(crate) mod words;

pub use desk::{Desks, Place, apart};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[("plan", "The id of a plan, from the answer that made it.")];

/// A file in JSON can be twice as long as it is, and has the secrets beside it.
const LONGEST_BODY: usize = 2 * LONGEST + 1024 * 1024;
/// As many as a file can refer to.
const MOST_SECRETS: usize = 10_000;
/// What stands in the place of a file's name, for a change that is no file's.
const ONCE: &str = "once";
/// What to do with a file that is too much at once.
/// The database can have stood still for a moment, and only whoever tries again finds out.
const ONCE_MORE: &str =
    "Apply it once more: the database may only have been slow. If it takes too long again, ";
const PART_FIRST: &str = "Plan and apply a part of the file first, such as its groups and half of its apps, without \"allow_remove\", and then the whole file under the same name.";
/// How long a file is read. One that is as long as any may be takes a small part of this.
const READS_LONGEST: Duration = Duration::from_secs(2);

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/export",
            "export_organization",
            "Writes all that a configuration file can set as such a file, as it is now.",
            Permission::Read,
            Shape::of::<Exported>(),
            export,
        )
        .more("Planned again as it is, the file changes nothing. A plan takes at most 1 MiB: one that is longer says so in its first lines, and how to split it. It has no secret in it: where an app has one, a comment says how to refer to it. People, invitations, keys, offers and mail settings are not in it either, and it says so."),
        Route::inside(
            Method::POST,
            "/plans",
            "make_plan",
            "Says what a configuration file would change, and for whom, without changing anything.",
            Permission::Read,
            Shape::of::<PlanShown>(),
            make,
        )
        .more("The plan is saved for an hour, and applied by its id. What the file does not say stays as it is. Something that this file set before and does not name any more, and whatever is in a list there and not in the file's, is removed only with \"allow_remove\"; without it, \"left\" says what that would be. The last 20 plans of each caller are kept.")
        .takes::<PlanToMake>()
        .longest(LONGEST_BODY)
        .at_a_desk(),
        Route::inside(
            Method::GET,
            "/plans/{plan}",
            "get_plan",
            "Shows a plan again, as it was when it was made.",
            Permission::Read,
            Shape::of::<PlanShown>(),
            show,
        ),
        Route::inside(
            Method::POST,
            "/plans/{plan}/apply",
            "apply_plan",
            "Does all that a plan says, or nothing.",
            Permission::ChangeOrganization,
            Shape::of::<PlanShown>(),
            apply,
        )
        .more("It is refused when anything that the plan rests on was changed since, and when the caller may not make one of the changes alone. Each change has an entry of its own in the audit log, which names the plan. A plan is applied once: sending this again answers \"plan_applied\", so it is safe when an answer was lost."),
    ]
}

/// An organization as a configuration file.
#[derive(Serialize, ToSchema)]
pub struct Exported {
    /// The file, in TOML.
    #[schema(example = "[groups.staff]\ntitle = \"Staff\"\n")]
    text: String,
    /// The files that set something here now. Only one file can set a thing.
    #[schema(example = json!(["hallkeep.toml"]))]
    files: Vec<String>,
}

/// A configuration file to plan.
#[derive(ToSchema)]
#[expect(dead_code, reason = "the description is made of it")]
pub struct PlanToMake {
    /// What the file is called. It is written beside all that the file sets, so give it the same name
    /// each time. Without it, say `once`.
    #[schema(max_length = 200, nullable = false, example = "hallkeep.toml")]
    file: Option<String>,
    /// Whether this is a change for once and no file's. Nothing is written beside what it sets, so a later
    /// change by hand stays, and it changes nothing that a file sets.
    #[schema(nullable = false, example = false)]
    once: Option<bool>,
    /// What is in it. docs/configuration-files has every setting.
    #[schema(example = "[groups.staff]\ntitle = \"All staff\"\n")]
    text: String,
    /// Whether to remove what the file set before and does not name any more, and whatever is in a list
    /// there and not in the file's. Without it, false.
    #[schema(nullable = false, example = false)]
    allow_remove: Option<bool>,
    /// The name of another file whose place this one takes, such as the name that it had before.
    #[schema(nullable = false, max_length = 200, example = "before.toml")]
    takes_over: Option<String>,
    /// Whether what the file set before and does not name any more stays, and is set by no file from then
    /// on. Without it, false: such a thing stays the file's until it is removed. It does not go together
    /// with `allow_remove`.
    #[schema(nullable = false, example = false)]
    let_go: Option<bool>,
    /// Whether an app that is here gets the secret in the file though no id is kept by which it knows people who came
    /// from another login server: it never was there, or is to take everybody for somebody new. Without it, false,
    /// and such a plan is `ids_not_kept`. An app that the file adds is a new one, and a note says what comes first.
    #[schema(nullable = false, example = false)]
    without_ids: Option<bool>,
    /// The secrets that the file refers to, by the setting that does, such as `apps.wiki.secret`. Only
    /// their hashes are kept.
    #[schema(nullable = false, example = json!({}))]
    secrets: Option<BTreeMap<String, String>>,
}

/// What a configuration file changes.
#[derive(Serialize, ToSchema)]
#[schema(as = Plan)]
pub struct PlanShown {
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    id: Uuid,
    /// What the file is called. Null for a change for once, which is no file's.
    #[schema(required = true, example = "hallkeep.toml")]
    file: Option<String>,
    /// Whether the organization is as the file says already: nothing changes, and no setting of the file is
    /// among what is `left`. There can be more than the file names, which is in `left` too.
    #[schema(example = false)]
    empty: bool,
    /// Whether it takes something away from someone, or something that an app could do before stops, such as
    /// sending people back to an address or refreshing its tokens.
    #[schema(example = false)]
    takes_away: bool,
    /// The least role that can apply it: `admin` or `owner`.
    #[schema(example = "admin")]
    needs_role: &'static str,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T09:30:00Z")]
    created_at: OffsetDateTime,
    /// Until when it can be applied.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime, example = "2027-01-10T10:30:00Z")]
    expires_at: OffsetDateTime,
    /// Null until it was applied.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime, required = true, example = json!(null))]
    applied_at: Option<OffsetDateTime>,
    /// All that it does.
    changes: Vec<PlannedChange>,
    /// What that means for who can open which app in this organization. A note names the others that an
    /// app is open to, when they lose or gain it too.
    effects: Vec<EffectShown>,
    /// What stays as it is, and is only done with `allow_remove`.
    left: Vec<PlannedChange>,
    /// Each new app that uses OpenID Connect, with what it has to be told of Hallkeep. Empty until the plan was
    /// applied. An app that has only a front check needs none of this, and for one that uses SAML a note says
    /// where it is.
    new_apps: Vec<NewAppShown>,
    /// What else there is to know, with what to do about it.
    notes: Vec<Note>,
}

/// An app that a plan added.
#[derive(Serialize, ToSchema)]
pub struct NewAppShown {
    /// Its short name.
    #[schema(example = "wiki")]
    app: String,
    #[schema(example = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e")]
    client_id: String,
    /// The address of Hallkeep, which the app reads all else from.
    #[schema(example = "https://login.example.com")]
    issuer: String,
}

/// One thing that a plan does.
#[derive(Serialize, ToSchema)]
pub struct PlannedChange {
    /// `add`, `change` or `remove`.
    #[schema(value_type = String, example = "change")]
    does: hallkeep_core::Does,
    /// What it does that to: `organization`, `sign_in_rules`, `role`, `group`, `group_members`, `app`,
    /// `app_secret`, `app_role`, `access`, `front_check`, `proxy_key` or `outside_login`.
    #[schema(value_type = String, example = "group")]
    kind: hallkeep_core::Kind,
    /// The setting in the file.
    #[schema(example = "groups.staff")]
    at: String,
    /// The short name of what it is about, or the role.
    #[schema(example = "staff")]
    name: String,
    #[schema(example = "All staff")]
    title: String,
    /// The app that a role in it belongs to, by its title.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, example = "Wiki")]
    of: Option<String>,
    /// The role in the app that access comes with.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, example = "editor")]
    role: Option<String>,
    /// All of it in a sentence, which names up to 10 people and groups.
    #[schema(
        example = "Change the group \"All staff\" (staff): title becomes \"All staff\" and was \"Staff\"."
    )]
    says: String,
    /// Each setting, with what it was and what it becomes.
    settings: Vec<SettingShown>,
    /// Everyone who is put in, taken out or given something.
    who: Vec<WhoShown>,
}

/// A setting that changes. A secret is never among them.
#[derive(Serialize, ToSchema)]
pub struct SettingShown {
    #[schema(example = "title")]
    field: String,
    /// Empty for none.
    #[schema(example = "Staff")]
    from: String,
    #[schema(example = "All staff")]
    to: String,
}

/// A person or a group.
#[derive(Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[schema(example = json!({ "kind": "person", "name": "Robin Vega", "address": "robin@example.com" }))]
pub enum WhoShown {
    Person {
        name: String,
        address: String,
    },
    /// By its short name and its title.
    Group {
        name: String,
        title: String,
    },
}

/// What a plan means for the people who can open an app.
#[derive(Serialize, ToSchema)]
pub struct EffectShown {
    /// The app's short name.
    #[schema(example = "wiki")]
    app: String,
    #[schema(example = "Wiki")]
    title: String,
    /// All of it in words.
    #[schema(example = "1 person loses \"Wiki\" (wiki): \"Robin Vega\" <robin@example.com>.")]
    says: String,
    /// Those who can open it from then on, and could not.
    gain: PeopleShown,
    /// Those who cannot open it any more.
    lose: PeopleShown,
    /// Those who can open it before and after, with other roles in it.
    other_roles: PeopleShown,
}

/// Some people.
#[derive(Serialize, ToSchema)]
pub struct PeopleShown {
    #[schema(example = 1)]
    count: usize,
    /// All of them. When a plan means something for very many, only the first 20 are here for some
    /// apps, and `count` is more than there are here.
    who: Vec<WhoShown>,
}

impl From<hallkeep_core::About> for WhoShown {
    fn from(about: hallkeep_core::About) -> Self {
        match about {
            hallkeep_core::About::Person { name, address } => Self::Person { name, address },
            hallkeep_core::About::Group { title, name } => Self::Group { name, title },
        }
    }
}

impl From<hallkeep_core::People> for PeopleShown {
    fn from(people: hallkeep_core::People) -> Self {
        Self {
            count: people.count,
            who: people.who.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<PlanEntry> for PlannedChange {
    fn from(entry: PlanEntry) -> Self {
        let settings = |change: hallkeep_core::Change| SettingShown {
            field: change.field.to_string(),
            from: change.from,
            to: change.to,
        };
        Self {
            says: words::of_entry(&entry, words::Reader::File),
            does: entry.does,
            kind: entry.kind,
            at: entry.at,
            name: entry.name,
            title: entry.title,
            of: entry.of,
            role: entry.role,
            settings: entry.changes.into_iter().map(settings).collect(),
            who: entry.who.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<hallkeep_core::Effect> for EffectShown {
    fn from(effect: hallkeep_core::Effect) -> Self {
        Self {
            says: words::of_effect(&effect),
            app: effect.name,
            title: effect.title,
            gain: effect.gain.into(),
            lose: effect.lose.into(),
            other_roles: effect.other_roles.into(),
        }
    }
}

impl PlanShown {
    fn of(plan: Plan, issuer: &str, asked_by: Role) -> Self {
        let tells = plan.tells;
        let needs = if tells.needs_owner {
            Role::Owner
        } else {
            Role::Admin
        };
        // First what it means for others, who have no plan to read.
        let mut notes: Vec<_> = tells.elsewhere.iter().map(words::of_elsewhere).collect();
        if tells.takes_up > 0 {
            let things = words::count(tells.takes_up, "thing", "things");
            notes.push(Note::new(
                "file_takes_up",
                format!("The file sets {things} from now on that no file set before."),
                "Whoever changes one of them elsewhere is told so, and the next plan of the file changes back what the file says otherwise.",
            ));
        }
        if let Some((from, count)) = &tells.takes_from {
            let things = words::count(*count, "thing", "things");
            notes.push(Note::new(
                "file_takes_over",
                format!("The file sets {things} from now on that the file {} set before.", words::quoted(from)),
                "Once this was applied, the file before sets nothing of that any more. Do not plan it again.",
            ));
        }
        // Any other plan is applied for what it does, and once this one is, they are kept.
        if plan.applied_at.is_none()
            && tells.is_empty()
            && tells.takes_up == 0
            && tells.takes_from.is_none()
        {
            let file = words::quoted(&plan.file);
            let detail = match tells.names {
                NamesThen::Same => None,
                NamesThen::Others => Some(format!(
                    "The text of {file} that was applied last names other people than this one."
                )),
                NamesThen::New => Some(format!(
                    "Hallkeep does not know yet whom {file} names. It keeps that when a plan is applied."
                )),
            };
            notes.extend(detail.map(|detail| Note::new(
                "file_names_not_kept",
                detail,
                "Apply this plan although it changes nothing. Then, when somebody leaves, Hallkeep can say whether the file names them.",
            )));
        }
        // A setting that the file has otherwise is a shorter log, and all else is there beyond the file.
        let (undone, beyond): (Vec<_>, Vec<_>) = tells
            .left
            .iter()
            .partition(|entry| entry.does == Does::Change);
        if !beyond.is_empty() {
            let things = words::count(beyond.len(), "thing is", "things are");
            // Only that is let go of, and not whoever is in a list beside those the file names.
            let whole = |entry: &&PlanEntry| {
                matches!(
                    entry.kind,
                    Kind::Group | Kind::App | Kind::FrontCheck | Kind::OutsideLogin
                )
            };
            let let_go = if beyond.iter().any(whole) {
                " To keep the groups, apps, front checks and outside logins that the file does not name any more, without this file, use \"let_go\"."
            } else {
                ""
            };
            notes.push(Note::new(
                "not_removed",
                format!("{things} there and not in the file. That stays as it is, and each plan of the file says so again."),
                format!("To take it away, make the plan again with \"allow_remove\", now or after this was applied. Or put it into the file.{let_go}"),
            ));
        }
        if !undone.is_empty() {
            notes.push(Note::new(
                "log_not_shortened",
                "The file has the audit log kept for less time than it is now. That is not done yet, because what is older would go for good.",
                "To shorten it, make the plan again with \"allow_remove\". Or give the longer time in the file.",
            ));
        }
        let empty = tells.changes.is_empty() && undone.is_empty();
        if !tells.lets_go.is_empty() {
            notes.push(Note::new(
                "file_lets_go",
                format!(
                    "The file set these and does not name them any more: {}. They stay as they are, and no file sets them from then on.",
                    words::first_named(&tells.lets_go)
                ),
                "To have the file go on setting them, put them back into it and plan it again.",
            ));
        }
        notes.extend(beforehand::warnings(&tells.changes));
        notes.extend(beforehand::outside(&tells.changes));
        notes.extend(beforehand::outlasting(&tells.outlasting));
        notes.extend(words::of_roles_to_take(&tells.to_take));
        let of_rules = |entry: &PlanEntry| entry.kind == hallkeep_core::Kind::SignInRules;
        if tells.changes.iter().any(of_rules) {
            notes.push(Note::new(
                "rules_count_at_once",
                "The sign-in rules count for everyone at once, also for those who are signed in. Whoever has not signed in as they ask does so before they open anything, and whoever has no such way cannot.",
                "When a way to sign in goes or a second step is asked for, tell people beforehand, so that they add what they need.",
            ));
        }
        let is_done = plan.applied_at.is_some();
        notes.extend(words::of_saml(&tells, is_done));
        notes.extend(words::of_accounts(&tells));
        notes.extend(words::of_new_apps(&tells, is_done));
        let ids = tells.ids_missing.iter();
        notes.extend(ids.map(|(app, ids)| crate::apps::ids_missing(Some(app), *ids)));
        if tells.needs_owner && plan.applied_at.is_none() && asked_by != Role::Owner {
            notes.push(Note::new(
                "owner_needed",
                "Something in this only an owner may do.",
                "Give the id of the plan to an owner to apply.",
            ));
        }
        for key in &tells.keys {
            let agent = words::quoted(&key.agent.name);
            let detail = match key.role {
                Some(role) => format!(
                    "A key of {agent} does no more than {} from then on, because whoever made it loses a role.",
                    role.as_str()
                ),
                None => format!(
                    "A key of {agent} does nothing from then on, because whoever made it loses their role."
                ),
            };
            notes.push(Note::new(
                "key_lowered",
                detail,
                "If the agent needs it, someone with the role makes a new key for it.",
            ));
        }
        let cut = |effect: &hallkeep_core::Effect| {
            let parts = [&effect.gain, &effect.lose, &effect.other_roles];
            parts.iter().any(|people| people.who.len() < people.count)
        };
        if tells.effects.iter().any(cut) {
            notes.push(Note::new(
                "not_all_named",
                "This is about more people than there is room to name. Where fewer are named than are counted, those are the first.",
                "To see everyone for an app, plan a part of the file.",
            ));
        }
        let new_apps = tells.made.into_iter().map(|made| NewAppShown {
            app: made.name,
            client_id: made.client_id,
            issuer: issuer.to_owned(),
        });
        Self {
            id: plan.id.as_uuid(),
            file: (!plan.once).then_some(plan.file),
            empty,
            takes_away: tells.takes_away,
            needs_role: needs.as_str(),
            created_at: plan.created_at,
            expires_at: plan.expires_at,
            applied_at: plan.applied_at,
            changes: tells.changes.into_iter().map(Into::into).collect(),
            effects: tells.effects.into_iter().map(Into::into).collect(),
            left: tells.left.into_iter().map(Into::into).collect(),
            new_apps: new_apps.collect(),
            notes,
        }
    }

    /// With what to do as it can be done here.
    fn answer(mut self, organization: &str) -> Answer {
        for note in &mut self.notes {
            note.fix = note.fix.replace("{organization}", organization);
        }
        Answer::of(&self)
    }
}

/// All that a plan does, and what else there is to know of it, for a person who has to allow it.
pub(crate) async fn told<S: Storage>(
    app: &App<S>,
    by: &Acting,
    id: PlanId,
) -> Result<(Vec<String>, Vec<String>), Problem> {
    let place = app.desks.making.place(by).await?;
    let plan = app.storage.plan(by, id, OffsetDateTime::now_utc()).await;
    let (plan, issuer) = (plan.map_err(no_plan)?, app.issuer().await?);
    let tell = move || {
        let changes = plan.tells.changes.iter();
        let changes = changes.map(|entry| words::of_entry(entry, words::Reader::Person));
        let changes: Vec<_> = changes.collect();
        let plan = PlanShown::of(plan, &issuer, Role::Owner);
        let effects = plan.effects.into_iter().map(|one| one.says);
        let notes = plan.notes.into_iter().map(|one| one.detail);
        (
            changes.into_iter().chain(effects).collect(),
            notes.collect(),
        )
    };
    Ok(apart(place, tell).await?.1)
}

/// What is left for a person to do after this was applied. Nothing is said of a plan that cannot be read, as
/// one that is kept no longer.
pub(crate) async fn left_to_do<S: Storage>(app: &App<S>, by: &Acting, id: PlanId) -> Vec<String> {
    let Ok(_place) = app.desks.making.place(by).await else {
        return Vec::new();
    };
    let plan = app.storage.plan(by, id, OffsetDateTime::now_utc()).await;
    plan.map_or_else(|_| Vec::new(), |plan| words::of_left_to_do(&plan.tells))
}

async fn export<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let place = call.desks.making.place(&call.by).await?;
    let setup = call.storage.setup(&call.by).await.map_err(failed)?;
    let write = move || {
        let files: BTreeSet<_> = setup.marks.values().cloned().collect();
        Answer::of(&Exported {
            text: hallkeep_config::write(&setup),
            files: files.into_iter().collect(),
        })
    };
    Ok(apart(place, write).await?.1)
}

fn file_name(value: &Value) -> Read<String> {
    // One that is kept beside what it sets has to be found again.
    let (name, _) = rules::held(value, values::title_kept)?;
    if name.chars().count() > LONGEST_NAME {
        return wrong(
            format!("This is longer than {LONGEST_NAME} characters."),
            "Give the name of the file alone, without its folders.",
        );
    }
    Ok(name)
}

/// By the setting that each is for. None of it is ever repeated.
fn secrets(value: &Value) -> Read<BTreeMap<String, String>> {
    let Value::Object(sent) = value else {
        return wrong(
            "This has to be an object.",
            "Give an object with each secret under the setting that refers to it, such as \"apps.wiki.secret\".",
        );
    };
    if sent.len() > MOST_SECRETS {
        return wrong(
            format!("There are more than {MOST_SECRETS} of these."),
            "Split the file into several.",
        );
    }
    let mut secrets = BTreeMap::new();
    let mut faults = Vec::new();
    for (at, secret) in sent {
        match secret.as_str() {
            Some(secret) => {
                secrets.insert(at.clone(), secret.to_owned());
            }
            None => faults.push(Fault::new(
                format!(".{}", shortened(at)),
                Code::ValueWrong,
                "This has to be text.",
                "Give the secret, in quotes.",
            )),
        }
    }
    if faults.is_empty() {
        Ok(secrets)
    } else {
        Err(faults)
    }
}

/// The kind of token that a secret in a file is.
fn token(kind: SecretKind) -> TokenKind {
    match kind {
        SecretKind::App => TokenKind::AppSecret,
        SecretKind::ProxyKey => TokenKind::ProxyKey,
    }
}

/// The hash of the secret that a setting refers to.
fn hash_of(one: &SecretRef, sent: Option<String>) -> Result<[u8; 32], Fault> {
    let fault = |code, detail: String, fix: String| {
        words::at(Fault::new(&one.at, code, detail, fix), one.spot)
    };
    let from = match &one.from {
        Kept::Variable(name) => format!("the variable {}", words::named(name)),
        Kept::File(path) => format!("the file {}", words::quoted(path)),
    };
    let Some(sent) = sent else {
        return Err(fault(
            Code::SecretNotSent,
            format!(
                "The secret in {from} was not sent. Hallkeep reads nothing on your machine by itself."
            ),
            format!(
                "Send it in \"secrets\", under \"{}\". The command \"hallkeep plan\" does that.",
                one.at
            ),
        ));
    };
    let kind = token(one.kind);
    let token = RandomToken::presented(kind, &sent).map_err(|_| {
        fault(
            Code::ValueWrong,
            format!("What {from} has is not such a secret, or not a whole one."),
            format!(
                "It begins with {}, and \"hallkeep new-secret {}\" makes one without a server. One of your own could be guessed.",
                one.kind.begins(),
                match one.kind {
                    SecretKind::App => "app",
                    SecretKind::ProxyKey => "proxy",
                }
            ),
        )
    })?;
    Ok(*token.hash().as_bytes())
}

async fn make<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let once = body.may("once", flag).unwrap_or(false);
    let name = if once {
        for of_a_file in ["file", "takes_over", "let_go"] {
            let _: Option<()> = body.may(of_a_file, |_| {
                wrong(
                    "A change for once is no file's.",
                    "Leave this out, or leave out \"once\".",
                )
            });
        }
        Some(ONCE.to_owned())
    } else {
        body.need("file", "\"hallkeep.toml\"", file_name)
    };
    let sent = body.need(
        "text",
        "\"[groups.staff]\\ntitle = \\\"Staff\\\"\"",
        |value| text(value).map(str::to_owned),
    );
    let allow_remove = body.may("allow_remove", flag).unwrap_or(false);
    let takes_over = body.may("takes_over", file_name);
    let let_go = body.may("let_go", |value| {
        let let_go = flag(value)?;
        if let_go && allow_remove {
            return wrong(
                "This keeps what \"allow_remove\" removes, so only one of the two can be true.",
                "Leave one of them out.",
            );
        }
        Ok(let_go)
    });
    let let_go = let_go.unwrap_or(false);
    let without_ids = body.may("without_ids", flag).unwrap_or(false);
    let secrets = body.may("secrets", secrets).unwrap_or_default();
    let made = || Some((name?, sent?));
    let (name, sent) = body.done(made())?;

    let place = match call.place.take() {
        Some(place) => place,
        None => call.desks.making.place(&call.by).await?,
    };
    let (mut effort, waits) = Effort::within(READS_LONGEST);
    let (issuer, saml) = (call.issuer.clone(), call.saml.clone());
    let read = move || {
        let file = hallkeep_config::read_within(&sent, &name, Some(&issuer), &mut effort);
        let file = match file {
            Ok(file) => file,
            Err(faults) => {
                let wrong = Wrong {
                    first: faults.first.into_iter().map(of_file).collect(),
                    count: faults.count,
                };
                return Ok((Err(wrong), faults.doubted.map(|doubted| *doubted)));
            }
        };
        let doubted = file.doubted();
        let wanted = with_secrets(file, secrets, &issuer, &*saml)?;
        let wanted = wanted.map(|wanted| Wanted {
            allow_remove,
            takes_over,
            let_go,
            once,
            without_ids,
            ..wanted
        });
        Ok::<_, Problem>((wanted, doubted))
    };
    let (mut place, read) = apart(place, read).await?;
    drop(waits);
    let (mut wanted, doubted) = read?;
    if let Some(doubted) = doubted {
        // What is there from before a rule is no change, and only what is new is held against it.
        let setup = call.storage.setup(&call.by).await.map_err(not_planned)?;
        let (mut effort, waits) = Effort::within(READS_LONGEST);
        let look = move || {
            let new = doubted.new_faults(&setup, &mut effort);
            (!effort.is_over()).then_some(new)
        };
        let (again, new) = apart(place, look).await?;
        drop(waits);
        place = again;
        let new = new.ok_or_else(|| not_planned(Failure::TooMuchToRead))?;
        if !new.is_empty() {
            let mut wrong = wanted.err().unwrap_or_default();
            new.into_iter().for_each(|fault| wrong.add(of_file(fault)));
            wanted = Err(wrong);
        }
    }
    let wanted = wanted.map_err(Wrong::told)?;
    let plan = call.storage.make_plan(&call.by, &wanted, call.now).await;
    let plan = plan.map_err(not_planned)?;
    can_be_written_to(&call, &plan)?;
    let (place, waits) = match call.by.actor() {
        Actor::Agent(_) if !plan.tells.is_empty() => {
            drop(place);
            // It is as much work as applying it, and holds the organization as long.
            let applying = call.desks.applying.place(&call.by).await?;
            let found = call.storage.would_wait(&call.by, plan.id, call.now).await;
            drop(applying);
            let waits = match found.map_err(Into::into) {
                Ok(needs) => needs.map(|needs| words::of_waiting(Some(needs))),
                Err(Failure::Busy | Failure::Unavailable | Failure::Interrupted) => {
                    Some(words::of_waiting(None))
                }
                Err(why) => return Err(no_plan(why)),
            };
            (call.desks.making.place(&call.by).await?, waits)
        }
        _ => (place, None),
    };
    shown(place, &call, plan, waits).await
}

/// A plan that lets people sign up is one for a server that can write to them, as by itself.
fn can_be_written_to<S>(call: &Call<S>, plan: &Plan) -> Result<(), Problem> {
    let mut changes = plan.tells.changes.iter().flat_map(|entry| &entry.changes);
    if changes.any(|one| one.field == SIGN_UP_OPEN && one.to == "true") && !call.post.has_server() {
        return Err(crate::sign_ups::no_mail_server());
    }
    Ok(())
}

/// Why there is no plan. Looking for less, as other questions are advised, is no way to ask for one.
fn not_planned(error: impl Into<Failure>) -> Problem {
    let why = match error.into() {
        Failure::TooMuchToRead => Failure::Plan(PlanFailure::TooMuch),
        why => why,
    };
    failed(why)
}

/// The same for one that was made. There is nothing less to ask for than one plan, so when that takes too
/// long the database is busy.
fn no_plan(error: impl Into<Failure>) -> Problem {
    let why = match error.into() {
        Failure::TooMuchToRead => Failure::Busy,
        why => why,
    };
    failed(why)
}

/// The file with the hashes of the secrets that it refers to, and with the certificates that it has.
fn with_secrets(
    file: File,
    mut secrets: BTreeMap<String, String>,
    issuer: &str,
    saml: &dyn SamlSetup,
) -> Result<Result<Wanted, Wrong>, Problem> {
    let (mut hashes, mut certificates) = (BTreeMap::new(), BTreeMap::new());
    let mut faults = Wrong::default();
    let mut wrong = |fault| faults.add(fault);
    for one in &file.secrets {
        match hash_of(one, secrets.remove(&one.at)) {
            Ok(hash) => {
                hashes.insert(one.at.clone(), hash);
            }
            Err(fault) => wrong(fault),
        }
    }
    for one in &file.certificates {
        match saml.certificate(&one.text) {
            Ok(certificate) => {
                certificates.insert(one.at.clone(), certificate);
            }
            Err(why) => wrong(words::at(
                Fault::new(
                    &one.at,
                    Code::ValueWrong,
                    why,
                    "Give the certificate itself, in PEM, with its first and its last line.",
                ),
                one.spot,
            )),
        }
    }
    let mut theirs = BTreeMap::new();
    for one in &file.their_certificates {
        match saml.their_certificate(&one.text) {
            Ok(certificate) => {
                theirs.insert(one.at.clone(), certificate);
            }
            Err(why) => wrong(words::at(
                Fault::new(
                    &one.at,
                    Code::ValueWrong,
                    why,
                    "Give the certificate itself, in PEM, with its first and its last line.",
                ),
                one.spot,
            )),
        }
    }
    for at in secrets.keys() {
        wrong(Fault::new(
            format!("secrets.{}", shortened(at)),
            Code::FieldUnknown,
            "The file refers to no secret here, so this one was not used.",
            "Leave it out, or refer to it in the file, such as secret = { variable = \"WIKI_SECRET\" }.",
        ));
    }
    if faults.count > 0 {
        return Ok(Err(faults));
    }
    // For what needs a secret and has none in the file: one that nobody is shown.
    let mut unknown = BTreeMap::new();
    for kind in [SecretKind::App, SecretKind::ProxyKey] {
        let apps = file.wanted.apps.len();
        let hashes: Result<Vec<_>, _> = (0..apps)
            .map(|_| RandomToken::new(token(kind)).map(|token| *token.hash().as_bytes()))
            .collect();
        unknown.insert(kind.begins(), hashes.map_err(Problem::failed)?);
    }
    let wanted = file.with_hashes(
        |one| hashes.get(&one.at).copied(),
        |kind| {
            let next = unknown.get_mut(kind.begins()).and_then(Vec::pop);
            next.unwrap_or_default()
        },
        |one| certificates.get(&one.at).cloned(),
        |one| theirs.get(&one.at).cloned(),
    );
    let (mut faults, mut count) = (Vec::new(), 0);
    for login in &wanted.outside_logins {
        for (spot, fault) in crate::outside_logins::unfit_in_a_file(login, issuer, saml) {
            count += 1;
            if faults.len() < MOST_FAULTS {
                faults.push(words::at(fault, spot));
            }
        }
    }
    for app in &wanted.apps {
        let written = app.saml.as_deref().map(|saml| (saml, None));
        // What a template says is made of what was filled into it, so that is where it is told.
        let of = app.of_template.as_ref().and_then(|of| of.saml.as_deref());
        let of = of.map(|saml| (saml, Some("blanks")));
        for (wanted, place) in written.into_iter().chain(of) {
            for (spot, why) in unfit(wanted, saml) {
                count += 1;
                if faults.len() < MOST_FAULTS {
                    let at = match place {
                        Some(place) => format!("apps.{}.{place}", app.name),
                        None => format!("apps.{}.saml.{}", app.name, why.field),
                    };
                    let fault = Fault::new(at, Code::ValueWrong, why.detail, AS_THE_APP_SAYS);
                    faults.push(words::at(fault, spot));
                }
            }
        }
    }
    if count > 0 {
        return Err(in_file(faults, count));
    }
    Ok(Ok(wanted))
}

/// The first of these places in the file, and how many more there are.
/// A plan as it is shown. It can name everyone in the organization, so this too is done apart.
async fn shown<S>(
    place: Place,
    call: &Call<S>,
    plan: Plan,
    waits: Option<Note>,
) -> Result<Answer, Problem> {
    let (organization, issuer) = (call.organization().to_owned(), call.issuer.clone());
    let asked_by = call.by.role();
    let show = move || {
        let mut shown = PlanShown::of(plan, &issuer, asked_by);
        shown.notes.extend(waits);
        shown.answer(&organization)
    };
    Ok(apart(place, show).await?.1)
}

async fn show<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("plan", PlanId::from_uuid, Thing::Plan)?;
    std::mem::take(&mut call.query).done(Some(()))?;
    let place = call.desks.making.place(&call.by).await?;
    let plan = call.storage.plan(&call.by, id, call.now).await;
    shown(place, &call, plan.map_err(no_plan)?, None).await
}

async fn apply<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let id = call.id("plan", PlanId::from_uuid, Thing::Plan)?;
    // Before the organization is held for it.
    let place = call.desks.applying.place(&call.by).await?;
    let plan = call.storage.plan(&call.by, id, call.now).await;
    let plan = plan.map_err(|error| not_applied(no_plan(error)))?;
    if plan.applied_at.is_none() {
        can_be_written_to(&call, &plan)?;
    }
    // The key is made beforehand, since that can take a second and nobody is to wait for it.
    let applied = if plan.applied_at.is_none() && plan.tells.adds_saml() {
        let key = crate::saml_keys::new_key(&call).await?;
        let storage = &call.storage;
        storage
            .apply_plan_with_key(&call.by, id, &key, call.now)
            .await
    } else {
        call.storage.apply_plan(&call.by, id, call.now).await
    };
    let plan = applied.map_err(|error| not_applied(no_plan(error)))?;
    shown(place, &call, plan, None).await
}

/// What only the database could say, about one thing among many. The words are those of the change
/// alone, whose fields are not in the plan.
fn not_applied(problem: Problem) -> Problem {
    let whole = matches!(
        problem.code,
        Code::PlanNotFound
            | Code::PlanApplied
            | Code::PlanOutdated
            | Code::PlanTooLong
            | Code::PlanTooLarge
            | Code::FileWrong
            | Code::DatabaseInterrupted
    );
    if whole {
        return problem;
    }
    let fix = match problem.code {
        Code::RoleAboveOwn | Code::LogShortenedByOwner => {
            "Let an owner apply this same plan. Or take out of the file who is an owner, and a shorter \"audit_kept_days\", and plan again.".to_owned()
        }
        _ => problem.fix,
    };
    Problem {
        detail: format!("Nothing of the plan was done. {}", problem.detail),
        fix,
        faults: Vec::new(),
        ..problem
    }
}

/// Those that needed no database.
/// What is wrong with a file: the first few in its order, and how many there are. What has no place in it
/// comes last.
#[derive(Default)]
struct Wrong {
    first: Vec<Fault>,
    count: usize,
}

impl Wrong {
    fn add(&mut self, fault: Fault) {
        let place = |one: &Fault| (one.line.is_none(), one.line, one.column);
        let at = self
            .first
            .partition_point(|one| place(one) <= place(&fault));
        self.first.insert(at, fault);
        self.first.truncate(MOST_FAULTS);
        self.count += 1;
    }

    fn told(self) -> Problem {
        in_file(self.first, self.count)
    }
}

fn of_file(fault: hallkeep_config::Fault) -> Fault {
    use hallkeep_config::Code as Wrong;
    let code = match fault.code {
        Wrong::TooLong => Code::FileTooLong,
        Wrong::NotToml => Code::FileNotToml,
        Wrong::SettingUnknown => Code::SettingUnknown,
        Wrong::SettingMissing => Code::SettingMissing,
        Wrong::ValueWrong => Code::ValueWrong,
        Wrong::NamedTwice => Code::NamedTwice,
        Wrong::SecretInFile => Code::SecretInFile,
    };
    words::at(
        Fault::new(fault.at, code, fault.detail, fault.fix),
        fault.spot,
    )
}

fn in_file(faults: Vec<Fault>, count: usize) -> Problem {
    let problem = Problem::first_faults(faults, count);
    Problem {
        code: Code::FileWrong,
        detail: problem
            .detail
            .replace("wrong with it", "wrong with the file"),
        ..problem
    }
}

/// What a change by itself is about, by the route's id: something that a file can set. None for the
/// others, and for what adds something, which no file sets yet.
fn pointed<S>(route: &str, call: &Call<S>) -> Option<Pointed> {
    let app = || call.reference("app", AppId::from_uuid, Thing::App).ok();
    let group = || call.reference("group", GroupId::from_uuid, Thing::Group);
    let role = |name: &str| Role::from_name(name).map(Pointed::Role);
    let sent = |name: &str| call.body.peek(name).and_then(Value::as_str);
    match route {
        "change_organization" | "change_look" => Some(Pointed::Organization),
        "change_rules" => Some(Pointed::Rules),
        "give_role" => role(sent("role")?),
        "take_role" => role(call.name("inside_role")),
        "change_group" | "remove_group" | "add_group_member" | "remove_group_member" => {
            Some(Pointed::Group(group().ok()?))
        }
        "change_app"
        | "remove_app"
        | "new_app_secret"
        | "add_app_role"
        | "change_app_role"
        | "remove_app_role"
        | "change_app_look"
        | "change_provisioning"
        | "remove_provisioning"
        | "let_people_sign_up"
        | "stop_sign_up" => Some(Pointed::App(app()?)),
        "grant_access" => {
            let app: Ref<AppId> = rules::reference(sent("app")?, AppId::from_uuid)?;
            Some(Pointed::App(app))
        }
        "remove_access" => {
            let access = call.id("access", AccessId::from_uuid, Thing::Access).ok()?;
            Some(Pointed::AppOfAccess(access))
        }
        "add_front_check" | "change_front_check" | "end_front_check" | "new_proxy_key" => {
            Some(Pointed::FrontCheck(app()?))
        }
        "change_outside_login"
        | "remove_outside_login"
        | "turn_on_outside_login"
        | "turn_off_outside_login" => {
            let login = hallkeep_config::values::uuid(call.name("outside_login"));
            Some(Pointed::OutsideLogin(OutsideLoginId::from_uuid(login?)))
        }
        // A file sets no other thing of a person.
        "change_person" => {
            let parts = ["given_name", "family_name"];
            parts.iter().find(|name| call.body.peek(name).is_some())?;
            let person = call.id("person", MembershipId::from_uuid, Thing::Person);
            Some(Pointed::Person(person.ok()?))
        }
        _ => None,
    }
}

/// Asked before every change, by the route's id: what the header `Hallkeep-Warning` of the answer
/// says when a file sets what is changed here.
pub async fn warning<S: Storage>(
    route: &str,
    call: &Call<S>,
) -> Result<Option<HeaderValue>, Problem> {
    let Some(what) = pointed(route, call) else {
        return Ok(None);
    };
    // A change that takes something away is not kept from that by a word about files.
    let file = match call.storage.set_by(&call.by, &what).await {
        Ok(file) => file,
        Err(error) => {
            tracing::warn!("nobody could be told whether a file sets this: {error}");
            None
        }
    };
    let warns = file.map(|file| {
        // A header has only the letters of ASCII.
        // It is no sentence with marks: what stands in quotes in it is the name of the file.
        let file: String = without_marks(&words::quoted(&file))
            .chars()
            .flat_map(|letter| {
                let plain = letter.is_ascii();
                let escaped = (!plain).then(|| letter.escape_unicode());
                let as_it_is = plain.then_some(letter);
                as_it_is.into_iter().chain(escaped.into_iter().flatten())
            })
            .collect();
        if route == "change_outside_login" && call.body.peek("title").is_some() {
            return format!(
                "The configuration file {file} sets this. If it names the login by its title and that is another one now, change it there as well: until then the next plan of that file is refused. It changes back what else it says otherwise, and leaves what it says nothing of."
            );
        }
        // What a file does not find by its name is a new one to it.
        let named = match route {
            "change_group" => Some(("group", "with its members and all that it gives")),
            "change_app" => Some(("app", "with its connection, its roles and all access to it")),
            "change_app_role" => Some(("role", "with the access that was given with it")),
            _ => None,
        };
        if let Some((thing, with)) = named.filter(|_| call.body.peek("name").is_some()) {
            return format!(
                "The configuration file {file} sets this. If it says the name before, change it there as well, or say there with renamed_from that this {thing} gets it back: otherwise the next plan of that file adds a new {thing} with the name before and lists this one, {with}, as more than the file says. A plan that may remove things removes it. What else was changed that the file says is changed back as well."
            );
        }
        format!(
            "The configuration file {file} sets this. If it says anything of what was changed, change it there as well: the next plan of that file changes that back, leaves what it says nothing of, and lists what is more than it says."
        )
    });
    Ok(warns.and_then(|text| HeaderValue::from_str(&text).ok()))
}

impl From<PlanFailure> for Problem {
    fn from(why: PlanFailure) -> Self {
        match why {
            PlanFailure::Misfits(faults) => {
                let told = faults.first.into_iter().take(MOST_FAULTS);
                in_file(told.map(words::of_fault).collect(), faults.count)
            }
            PlanFailure::TooMuch => Self::new(
                Code::PlanTooLarge,
                "What the file asks for is more than Hallkeep works out in one plan, or says in one. Nothing was done.",
                PART_FIRST,
            ),
            PlanFailure::TakesTooMuch(ways) => Self::new(
                Code::PlanTooLarge,
                format!(
                    "The file takes away {ways} grants, places in groups, groups and roles in apps, and one plan takes at most {MOST_WAYS}. Nothing was done."
                ),
                "Take away a part of them first: leave the others in the file, plan and apply it, and then the next part. A whole group counts once, however many are in it, and an app that goes does not count.",
            ),
            PlanFailure::AlreadyApplied(at) => {
                let at = at.replace_nanosecond(0).unwrap_or(at);
                Self::new(
                    Code::PlanApplied,
                    format!(
                        "This plan was applied at {}, and a plan is applied once. Nothing was changed now.",
                        at.format(&Rfc3339).unwrap_or_default()
                    ),
                    "There is nothing left to do. To see whether all is as the file says, plan it again.",
                )
            }
            PlanFailure::Changed(names) => {
                let what = if names.is_empty() {
                    "Something that the plan tells of has another name now, or this is another version of Hallkeep.".to_owned()
                } else {
                    format!(
                        "Somebody changed these since the plan was made: {}.",
                        words::first_named(&names)
                    )
                };
                Self::new(
                    Code::PlanOutdated,
                    format!("{what} Nothing was done."),
                    "Plan the file again, read what is different now, and apply that plan.",
                )
            }
            PlanFailure::TooLong => Self::new(
                Code::PlanTooLong,
                "The plan would hold up everyone else in the organization for too long. Nothing of it was done.",
                format!("{ONCE_MORE}do it in parts. {PART_FIRST}"),
            ),
            PlanFailure::TakesTooLong { ways, lose } => {
                let ways = match ways {
                    0 => String::new(),
                    _ => format!(": {ways} grants, places in groups, groups and roles in apps"),
                };
                let lose = match lose {
                    0 => String::new(),
                    1 => ", and somebody loses an app by it".to_owned(),
                    _ => format!(", and at least {lose} people lose an app by it"),
                };
                Self::new(
                    Code::PlanTooLong,
                    format!(
                        "The plan takes away too much at once{ways}{lose}. It would hold up everyone else in the organization for too long. Nothing of it was done."
                    ),
                    format!(
                        "{ONCE_MORE}take away a part of it first: leave the others in the file, plan and apply it, and then the next part. Of a large group, take out its people first, in parts, and the group last. The more apps the people have opened, the fewer of them go at once."
                    ),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever only takes something away has no part to do first without `allow_remove`.
    #[test]
    fn a_plan_that_only_takes_away_too_much_is_told_what_helps() {
        let told = |why: PlanFailure| {
            let problem = Problem::from(why);
            assert_eq!(problem.code, Code::PlanTooLong);
            (problem.detail, problem.fix)
        };
        let (_, fix) = told(PlanFailure::TooLong);
        assert_eq!(fix, format!("{ONCE_MORE}do it in parts. {PART_FIRST}"));
        for (ways, lose, says) in [
            (
                950,
                940,
                "at once: 950 grants, places in groups, groups and roles in apps, and at least 940 people lose an app by it. It",
            ),
            (
                3,
                1,
                "at once: 3 grants, places in groups, groups and roles in apps, and somebody loses an app by it. It",
            ),
            (0, 0, "at once. It"),
        ] {
            let (detail, fix) = told(PlanFailure::TakesTooLong { ways, lose });
            assert!(detail.contains(says), "{detail}");
            let part = fix.strip_prefix(ONCE_MORE).unwrap();
            assert!(
                part.starts_with("take away a part of it first: leave the others in the file"),
                "{fix}"
            );
            // One group is one way, and there are no others to leave.
            assert!(part.contains("take out its people first"), "{fix}");
            assert!(!fix.contains("allow_remove"), "{fix}");
        }
    }
}
