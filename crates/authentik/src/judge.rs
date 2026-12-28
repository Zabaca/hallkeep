//! From what authentik sent to what comes across. Whoever changes a line here changes who gets in: what
//! is not understood is for nobody, and what stands in a list only once it is understood is let in.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use hallkeep_config::values;
use hallkeep_core::Holder;
use uuid::Uuid;

use crate::theirs::{
    Application, Attributes, Binding, Flow, OAuth2, Prompt, StageBinding, Theirs, User, is_upn,
};
use crate::{
    About, Access, App, Condition, Connection, Frozen, Gate, Group, KnownAs, KnownBy, Left, Moving,
    NotRead, Oidc, Person, Saml, TheirApp, TheirGroup, TheirPerson, Turns, Why, file, seen,
};

/// How many steps are taken at most, where the work grows by more than what was sent: each group and each
/// person is one for each app that names them. 5,000 people and 200 apps that are open to all are half of
/// this. What is meant to do harm can ask for thousands of millions.
const MOST_STEPS: usize = 2_000_000;
/// Of many groups that would have one name, so many are named.
const NAMED: usize = 5;

pub(crate) fn judge(theirs: &Theirs, yes: &[String]) -> Result<Moving, NotRead> {
    Judge::new(theirs)?.moving(yes)
}

/// Their short names are in addresses there, so they have no other letters. They are shown and asked with as
/// they are.
fn is_slug(slug: &str, at: &'static str) -> Result<(), NotRead> {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    if (1..=100).contains(&slug.len()) && slug.bytes().all(plain) {
        return Ok(());
    }
    Err(NotRead::Unreadable(at.to_owned()))
}

struct Judge<'a> {
    theirs: &'a Theirs,
    /// What is bound to something and counts, by what it is bound to.
    bound: HashMap<Uuid, Vec<&'a Binding>>,
    policies: HashMap<Uuid, &'a crate::theirs::Policy>,
    logins: HashMap<i64, &'a str>,
    oauth2: HashMap<i64, &'a OAuth2>,
    saml: HashMap<i64, &'a crate::theirs::Saml>,
    proxies: HashMap<i64, &'a crate::theirs::Proxy>,
    mappings: HashMap<Uuid, &'a crate::theirs::Mapping>,
    /// By the app that they belong to.
    entitlements: HashMap<Uuid, Vec<&'a crate::theirs::Entitlement>>,
    /// What the stages do that ask for a second step, when somebody has none.
    without_second_step: HashMap<Uuid, &'a str>,
    flows: HashMap<Uuid, &'a Flow>,
    /// The stages of each flow.
    stages: HashMap<Uuid, Vec<&'a StageBinding>>,
    /// The groups right below each.
    below: HashMap<Uuid, Vec<Uuid>>,
    group_names: HashMap<Uuid, &'a str>,
    /// Those who come.
    people: BTreeMap<TheirPerson, Person>,
    disabled: BTreeMap<TheirPerson, String>,
    groups: BTreeMap<TheirGroup, Group>,
    left: Vec<Left>,
    steps: Cell<usize>,
}

/// Who can change something of their own.
struct Changes {
    /// Whether an attribute says so.
    says: fn(&Attributes) -> Option<bool>,
    /// Whoever nothing else is said of.
    usual: bool,
    groups: HashMap<Uuid, bool>,
}

impl Changes {
    fn of(&self, user: &User) -> bool {
        if let Some(own) = (self.says)(&user.attributes) {
            return own;
        }
        let groups = user
            .groups
            .iter()
            .filter_map(|group| self.groups.get(group));
        groups.copied().reduce(|a, b| a || b).unwrap_or(self.usual)
    }
}

/// As authentik takes it, where a yes can be written in many ways. What is not surely a no is one.
fn counts(value: &serde_json::Value) -> bool {
    use serde_json::Value::{Array, Bool, Null, Number, Object, String};
    match value {
        Null => false,
        Bool(yes) => *yes,
        Number(number) => number.as_f64() != Some(0.0),
        String(text) => !text.is_empty(),
        Array(all) => !all.is_empty(),
        Object(all) => !all.is_empty(),
    }
}

fn by<T, K: Eq + Hash>(all: &[T], key: impl Fn(&T) -> K) -> HashMap<K, &T> {
    all.iter().map(|one| (key(one), one)).collect()
}

fn grouped<'a, T>(
    all: impl Iterator<Item = &'a T>,
    key: impl Fn(&T) -> Uuid,
) -> HashMap<Uuid, Vec<&'a T>> {
    let mut grouped: HashMap<_, Vec<_>> = HashMap::new();
    for one in all {
        grouped.entry(key(one)).or_default().push(one);
    }
    grouped
}

impl<'a> Judge<'a> {
    fn new(theirs: &'a Theirs) -> Result<Self, NotRead> {
        let mut judge = Self {
            theirs,
            bound: grouped(
                theirs.bindings.iter().filter(|binding| binding.in_force()),
                |binding| binding.target,
            ),
            policies: by(&theirs.policies, |policy| policy.pk),
            logins: theirs
                .users
                .iter()
                .map(|user| (user.pk, user.username.as_str()))
                .collect(),
            oauth2: by(&theirs.oauth2, |one| one.pk),
            saml: by(&theirs.saml, |one| one.pk),
            proxies: by(&theirs.proxies, |one| one.pk),
            mappings: by(&theirs.mappings, |one| one.pk),
            entitlements: grouped(theirs.entitlements.iter(), |one| one.app),
            without_second_step: theirs
                .validate
                .iter()
                .map(|stage| (stage.pk, stage.not_configured_action.as_str()))
                .collect(),
            flows: by(&theirs.flows, |flow| flow.pk),
            stages: grouped(theirs.stages.iter(), |stage| stage.target),
            below: HashMap::new(),
            group_names: HashMap::new(),
            people: BTreeMap::new(),
            disabled: BTreeMap::new(),
            groups: BTreeMap::new(),
            left: Vec::new(),
            steps: Cell::new(0),
        };
        judge.groups()?;
        judge.people()?;
        judge.names();
        Ok(judge)
    }

    fn leave(&mut self, about: About, called: &str, why: Why) {
        self.left.push(Left {
            about,
            called: seen(called),
            why,
        });
    }

    fn groups(&mut self) -> Result<(), NotRead> {
        for group in &self.theirs.groups {
            self.group_names.insert(group.pk, &group.name);
            let come = Group {
                title: seen(&group.name),
                members: BTreeSet::new(),
            };
            self.groups.insert(TheirGroup(group.pk), come);
            if group.is_superuser {
                let about = About::Group(TheirGroup(group.pk));
                self.leave(about, &group.name, Why::Superusers);
            }
        }
        for group in &self.theirs.groups {
            let mut above = Vec::new();
            for parent in &group.parents {
                // It came between two pages, or went.
                let name = self.group_names.get(parent).ok_or(NotRead::Changed)?;
                above.push(seen(name));
                self.below.entry(*parent).or_default().push(group.pk);
            }
            if !above.is_empty() {
                self.leave(
                    About::Group(TheirGroup(group.pk)),
                    &group.name,
                    Why::Below(above),
                );
            }
        }
        Ok(())
    }

    /// The short name is what an app is told, so each that is another than there is named.
    fn names(&mut self) {
        let named = file::group_names(&mut file::Names::default(), &self.groups);
        let owners: HashMap<_, _> = named.iter().map(|(id, name)| (name, *id)).collect();
        let mut left = Vec::new();
        for (id, here) in &named {
            let there = self.group_names.get(&id.0).copied().unwrap_or_default();
            if here == there {
                continue;
            }
            let nearest = values::as_name(there).filter(|nearest| nearest != here);
            let owner = nearest.and_then(|nearest| owners.get(&nearest).copied());
            let owner = owner.and_then(|owner| self.group_names.get(&owner.0));
            let why = Why::NewName {
                there: seen(there),
                here: here.clone(),
                taken_by: owner.map(|owner| seen(owner)),
            };
            left.push((About::Group(*id), there, why));
        }
        let mut alike: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for (id, group) in &self.groups {
            let there = self.group_names.get(&id.0).copied().unwrap_or_default();
            let nearest = values::as_name(&group.title);
            alike
                .entry(nearest.unwrap_or_default())
                .or_default()
                .push(there);
        }
        for (about, called, why) in left {
            self.leave(about, called, why);
        }
        for (name, all) in alike {
            if !name.is_empty() && all.len() > 1 && !all.contains(&name.as_str()) {
                let some = all.into_iter().take(NAMED).map(seen).collect();
                self.leave(About::Installation, &name, Why::SameName(some));
            }
        }
    }

    fn people(&mut self) -> Result<(), NotRead> {
        let mut addresses: HashMap<String, Vec<TheirPerson>> = HashMap::new();
        let settings = &self.theirs.settings;
        let changes_address = self.changes(settings.default_user_change_email, |attributes| {
            attributes.can_change_email.as_ref().map(counts)
        })?;
        let changes_login = self.changes(settings.default_user_change_username, |attributes| {
            attributes.can_change_username.as_ref().map(counts)
        })?;
        let changes_name = self.changes(settings.default_user_change_name, |attributes| {
            attributes.can_change_name.as_ref().map(counts)
        })?;
        for user in &self.theirs.users {
            let id = TheirPerson(user.pk);
            let about = About::Person(id);
            if !user.is_active {
                self.leave(about, &user.username, Why::Disabled);
                if let Ok(address) = hallkeep_core::mail_address(&user.email) {
                    self.disabled.insert(id, address);
                }
                continue;
            }
            // A kind that is new is no person until somebody says so.
            if !matches!(user.kind.as_str(), "internal" | "external") {
                self.leave(about, &user.username, Why::Program);
                continue;
            }
            for group in &user.groups {
                let group = self.groups.get_mut(&TheirGroup(*group));
                group.ok_or(NotRead::Changed)?.members.insert(id);
            }
            let address = hallkeep_core::mail_address(&user.email).ok();
            match &address {
                Some(address) => addresses
                    .entry(address.to_ascii_lowercase())
                    .or_default()
                    .push(id),
                None => self.leave(about, &user.username, Why::NoAddress),
            }
            let upn = user.attributes.upn.as_ref().and_then(|upn| match upn {
                serde_json::Value::String(upn) => Some(upn.clone()),
                serde_json::Value::Number(upn) => Some(upn.to_string()),
                _ => None,
            });
            let person = Person {
                name: seen(if user.name.trim().is_empty() {
                    &user.username
                } else {
                    &user.name
                }),
                address,
                changes_address: changes_address.of(user),
                changes_login: changes_login.of(user),
                changes_name: changes_name.of(user),
                made_at: user.date_joined,
                locked: user.password_locked,
                password_set_at: user.password_change_date,
                known_as: KnownAs {
                    hashed: user.uid.clone(),
                    number: id,
                    uuid: user.uuid,
                    login: user.username.clone(),
                    address: user.email.clone(),
                    upn,
                },
            };
            self.people.insert(id, person);
        }
        // Whoever came back has another number there, and mostly the same address.
        self.disabled
            .retain(|_, address| !addresses.contains_key(&address.to_ascii_lowercase()));
        let mut shared: Vec<_> = addresses
            .into_iter()
            .filter(|(_, who)| who.len() > 1)
            .collect();
        shared.sort();
        for (address, who) in shared {
            self.leave(About::Installation, &address, Why::SameAddress(who));
        }
        Ok(())
    }

    /// Who can write something else for themselves, by the settings of authentik's own page for that.
    fn changes(
        &self,
        usual: bool,
        says: fn(&Attributes) -> Option<bool>,
    ) -> Result<Changes, NotRead> {
        let brands = self.theirs.brands.iter();
        let mut changes = Changes {
            says,
            usual: usual
                || brands
                    .filter_map(|one| says(&one.attributes))
                    .any(|yes| yes),
            groups: HashMap::new(),
        };
        // For those in the groups below it too. Which of two groups counts, their names decide there: here a
        // yes does.
        for group in &self.theirs.groups {
            let Some(yes) = says(&group.attributes) else {
                continue;
            };
            for below in self.with_those_below(group.pk)? {
                *changes.groups.entry(below).or_default() |= yes;
            }
        }
        Ok(changes)
    }

    fn moving(mut self, yes: &[String]) -> Result<Moving, NotRead> {
        let mut gates: BTreeMap<Uuid, Gate> = BTreeMap::new();
        let targets = self.theirs.bindings.iter().map(|binding| binding.target);
        let targets: HashSet<_> = targets.collect();
        for flow in &self.theirs.flows {
            is_slug(&flow.slug, "flows/instances")?;
            // It says that it has some, so they were not found, and nobody can say whom it turns away.
            let ids = [flow.pk, flow.policybindingmodel_ptr_id];
            if !flow.policies.is_empty() && !ids.iter().any(|id| targets.contains(id)) {
                return Err(NotRead::Unreadable("policies/bindings".to_owned()));
            }
            let turns_away = self.turns_away(flow);
            if !turns_away.is_empty() {
                let gate = Gate {
                    flow: flow.slug.clone(),
                    called: seen(&flow.name),
                    turns_away,
                    apps: Vec::new(),
                    let_past: yes.contains(&flow.slug),
                };
                gates.insert(flow.pk, gate);
            }
        }
        let mut apps = BTreeMap::new();
        let mut used = BTreeSet::new();
        for app in &self.theirs.applications {
            is_slug(&app.slug, "core/applications")?;
            let id = TheirApp(app.slug.clone());
            let mut closed_by = Vec::new();
            let mut let_past = Vec::new();
            let (flows, no_way_in) = self.way_in(app)?;
            for flow in flows {
                used.insert(flow.pk);
                let Some(gate) = gates.get_mut(&flow.pk) else {
                    continue;
                };
                gate.apps.push(id.clone());
                if gate.let_past {
                    let_past.push(flow.slug.clone());
                } else {
                    closed_by.push(Condition::Flow {
                        flow: flow.slug.clone(),
                    });
                }
            }
            let access = self.access(app, no_way_in, closed_by)?;
            let (connection, known_by) = self.connection(app)?;
            // It can have a place in it for somebody's name there, and leads nowhere without.
            let is_plain = !app.meta_launch_url.contains("%(");
            let launch_address = values::web_address(&app.meta_launch_url).ok();
            let launch_address = launch_address.filter(|_| is_plain);
            if launch_address.is_none() && !app.meta_launch_url.is_empty() {
                let address = vec![seen(&app.meta_launch_url)];
                self.leave(About::App(id.clone()), &app.name, Why::NotTaken(address));
            }
            let come = App {
                title: seen(&app.name),
                launch_address,
                connection,
                known_by,
                access,
                let_past,
            };
            if apps.insert(id, come).is_some() {
                return Err(NotRead::Changed);
            }
        }
        // A flow that no app waits for is one of those that merely do not come.
        gates.retain(|_, gate| !gate.apps.is_empty());
        // A yes to a flow that nobody waits for is a slip of the pen, and what was meant stays closed.
        let asks = |name: &&String| gates.values().any(|gate| gate.flow == **name);
        if let Some(name) = yes.iter().find(|name| !asks(name)) {
            return Err(NotRead::NoSuchGate(seen(name)));
        }
        self.installation(&gates, &used);
        let prompts = &self.theirs.prompts;
        let attributes = || prompts.iter().filter_map(Prompt::attribute);
        Ok(Moving {
            version: seen(&self.theirs.version),
            people: self.people,
            disabled: self.disabled,
            groups: self.groups,
            apps,
            gates: gates.into_values().collect(),
            left: self.left,
            log_kept: seen(&self.theirs.settings.event_retention),
            writes_attributes: attributes().next().is_some(),
            writes_upn: attributes().any(is_upn),
        })
    }

    /// The flows that people go through before they are in an app: the one to sign in with, unless they
    /// are, and the app's own. And why nobody gets in there at all, which authentik's answer on who can open
    /// an app does not say.
    fn way_in(&self, app: &Application) -> Result<(Vec<&'a Flow>, Vec<Condition>), NotRead> {
        // A link asks for nothing.
        let Some(provider) = &app.provider_obj else {
            return Ok((Vec::new(), Vec::new()));
        };
        let mut none = Vec::new();
        let mut ids = BTreeSet::new();
        match provider.authentication_flow {
            Some(own) => {
                ids.insert(own);
            }
            // The brand's, and which brand it is depends on the address that somebody comes by.
            None => {
                let brands = &self.theirs.brands;
                ids.extend(brands.iter().filter_map(|brand| brand.flow_authentication));
                // Somebody can come by an address that no brand is for, or by one whose brand names no flow.
                // Then authentik takes the first that signs people in, and any can be the first one day.
                let each_has_one = brands.iter().all(|one| one.flow_authentication.is_some());
                if !each_has_one || !brands.iter().any(|brand| brand.default) {
                    let flows = self.theirs.flows.iter();
                    let sign_in = flows.filter(|flow| flow.designation == "authentication");
                    ids.extend(sign_in.map(|flow| flow.pk));
                }
            }
        }
        if ids.is_empty() || provider.authorization_flow.is_none() {
            none.push(Condition::NoFlow);
        }
        ids.extend(provider.authorization_flow);
        match provider.meta_model_name.as_str() {
            "authentik_providers_oauth2.oauth2provider" => {
                let found = self.oauth2.get(&provider.pk).copied();
                let found = found.ok_or(NotRead::Changed)?;
                let mut back = found.redirect_uris.iter();
                if !back.any(|uri| uri.redirect_uri_type == "authorization") {
                    none.push(Condition::NoRedirect);
                }
                let has = |grant: &str| found.grant_types.iter().any(|one| one == grant);
                if !["authorization_code", "implicit", "hybrid"]
                    .into_iter()
                    .any(has)
                {
                    none.push(if has("urn:ietf:params:oauth:grant-type:device_code") {
                        Condition::DeviceCode
                    } else {
                        let grants = found.grant_types.iter().take(NAMED);
                        Condition::NoGrant(grants.map(|one| seen(one)).collect())
                    });
                }
            }
            "authentik_providers_proxy.proxyprovider" => {
                let found = self.proxies.get(&provider.pk).copied();
                if found.ok_or(NotRead::Changed)?.outpost_set.is_empty() {
                    none.push(Condition::NoOutpost);
                }
            }
            _ => {}
        }
        self.count(ids.len())?;
        let flows = ids.iter().map(|id| self.flows.get(id).copied());
        let flows: Result<_, _> = flows.map(|flow| flow.ok_or(NotRead::Changed)).collect();
        Ok((flows?, none))
    }

    /// What in a flow can keep somebody from getting to its end. What only asks for a proof, such as a
    /// password, does not: whoever has it goes on.
    fn turns_away(&self, flow: &Flow) -> Vec<Turns> {
        let signs_in = flow.designation == "authentication";
        let mut turns = Vec::new();
        turns.extend(flow.unknown().map(|field| Turns::Unknown(seen(field))));
        let asked_of_all = match flow.authentication.as_str() {
            "none" => true,
            "require_authenticated" => !signs_in,
            "require_unauthenticated" => signs_in,
            _ => false,
        };
        if !asked_of_all {
            turns.push(Turns::Only(seen(&flow.authentication)));
        }
        for binding in self.bound_to([flow.pk, flow.policybindingmodel_ptr_id]) {
            turns.push(Turns::Bound(self.called(binding)));
        }
        let mut has_login = false;
        for stage in self.stages.get(&flow.pk).into_iter().flatten() {
            turns.extend(stage.unknown().map(|field| Turns::Unknown(seen(field))));
            let conditions = self.bound_to([stage.pk, stage.policybindingmodel_ptr_id]);
            let kind = stage.stage_obj.meta_model_name.as_str();
            let asks_only = match kind {
                "authentik_stages_consent.consentstage" => true,
                "authentik_stages_password.passwordstage"
                | "authentik_stages_captcha.captchastage" => signs_in,
                "authentik_stages_authenticator_validate.authenticatorvalidatestage" => {
                    if self.denies_without_second_step(stage.stage) {
                        turns.push(Turns::WithoutSecondStep(seen(&stage.stage_obj.name)));
                    }
                    signs_in
                }
                // Without them nobody is signed in, so a condition on one keeps people out.
                "authentik_stages_identification.identificationstage" => {
                    signs_in && conditions.is_empty()
                }
                "authentik_stages_user_login.userloginstage" => {
                    has_login |= conditions.is_empty();
                    signs_in && conditions.is_empty()
                }
                _ => false,
            };
            if asks_only {
                continue;
            }
            turns.push(Turns::Stage {
                called: seen(&stage.stage_obj.name),
                kind: seen(&stage.stage_obj.verbose_name),
                by: conditions
                    .iter()
                    .map(|binding| self.called(binding))
                    .collect(),
            });
        }
        if signs_in && !has_login && turns.is_empty() {
            turns.push(Turns::SignsNobodyIn);
        }
        turns
    }

    /// What it does is said by the stage itself, and not where it stands in a flow. One that is not in
    /// the list came after it.
    fn denies_without_second_step(&self, stage: Uuid) -> bool {
        let does = self.without_second_step.get(&stage).copied();
        !matches!(does, Some("skip" | "configure"))
    }

    /// What counts for something that has two ids. authentik takes either for a binding, and lists it by one
    /// of them: an app by the second, a flow and a stage by the first. A binding that is overlooked opens
    /// what it was to close, so both are looked for.
    fn bound_to(&self, ids: [Uuid; 2]) -> Vec<&'a Binding> {
        let ids = BTreeSet::from(ids);
        let bound = ids.iter().filter_map(|id| self.bound.get(id));
        bound.flatten().copied().collect()
    }

    /// What a binding holds somebody against, for whoever reads it.
    fn called(&self, binding: &Binding) -> String {
        let not = if binding.negate { "not " } else { "" };
        if let Some(policy) = binding.policy {
            let policy = self.policies.get(&policy);
            let name = policy.map_or("", |policy| &policy.name);
            return seen(&format!("{not}the policy \"{name}\""));
        }
        if let Some(group) = binding.group {
            let name = self.group_names.get(&group).copied().unwrap_or_default();
            return seen(&format!("{not}the group \"{name}\""));
        }
        let person = binding
            .user
            .and_then(|user| self.logins.get(&user).copied());
        seen(&format!(
            "{not}the person \"{}\"",
            person.unwrap_or_default()
        ))
    }

    /// Who can open an app. `no_way_in` is why nobody can there, and `closed_by` the flows in the way.
    fn access(
        &mut self,
        app: &Application,
        no_way_in: Vec<Condition>,
        closed_by: Vec<Condition>,
    ) -> Result<Access, NotRead> {
        let some_get_in = no_way_in.is_empty();
        let id = TheirApp(app.slug.clone());
        let bound = self.bound_to([app.pk, app.pbm_uuid]);
        let mut not_understood = no_way_in;
        let unknown = app.unknown();
        not_understood.extend(unknown.map(|field| Condition::Unknown(seen(field))));
        // Those that say yes to somebody by themselves, whatever the others say.
        let mut names = BTreeSet::new();
        for binding in &bound {
            let conditions = self.conditions(binding);
            if conditions.is_empty() && !binding.negate {
                names.extend(self.holders(binding)?);
            }
            not_understood.extend(conditions);
        }
        if bound.is_empty() && !self.theirs.settings.flags.core_default_app_access {
            not_understood.push(Condition::NotGiven);
        }
        let any = match app.policy_engine_mode.as_str() {
            "any" => true,
            "all" => bound.len() == 1,
            other => {
                not_understood.push(Condition::Unknown(seen(other)));
                false
            }
        };
        for condition in &not_understood {
            let why = Why::ForNobody(condition.clone());
            self.leave(About::App(id.clone()), &app.name, why);
        }
        let because = [not_understood, closed_by].concat();
        if !because.is_empty() {
            let surely = if any && some_get_in {
                names
            } else {
                BTreeSet::new()
            };
            return Ok(Access::Nobody { because, surely });
        }
        // Everybody is held against each binding.
        self.count(self.people.len().saturating_mul(bound.len().max(1)))?;
        let (who, from) = if bound.is_empty() {
            (self.people.keys().copied().collect(), Frozen::OpenToAll)
        } else if any && bound.iter().all(|binding| !binding.negate) {
            return Ok(Access::To(names));
        } else {
            let mut each = Vec::new();
            for binding in &bound {
                each.push((self.people_of(binding)?, binding.negate));
            }
            let passes = |person: &TheirPerson| {
                let mut each = each.iter();
                let passes = |(who, negate): &(BTreeSet<_>, bool)| who.contains(person) != *negate;
                if any {
                    each.any(passes)
                } else {
                    each.all(passes)
                }
            };
            let who = self.people.keys().copied().filter(passes).collect();
            let from = if each.iter().any(|(_, negate)| *negate) {
                Frozen::AllBut
            } else {
                Frozen::InAllOf
            };
            (who, from)
        };
        let who: BTreeSet<TheirPerson> = who;
        self.leave(About::App(id), &app.name, Why::Frozen(from));
        Ok(Access::Made { who, from })
    }

    fn count(&self, steps: usize) -> Result<(), NotRead> {
        self.steps.set(self.steps.get().saturating_add(steps));
        if self.steps.get() > MOST_STEPS {
            return Err(NotRead::TooMuch("ways into apps"));
        }
        Ok(())
    }

    /// What about a binding is not understood.
    fn conditions(&self, binding: &Binding) -> Vec<Condition> {
        let unknown = binding
            .unknown()
            .map(|field| Condition::Unknown(seen(field)));
        let mut conditions: Vec<_> = unknown.collect();
        if binding.ends() {
            conditions.push(Condition::Ends);
        }
        match (binding.policy, binding.group, binding.user) {
            (None, Some(_), None) | (None, None, Some(_)) => {}
            (Some(policy), None, None) => {
                let policy = self.policies.get(&policy);
                conditions.push(Condition::Policy {
                    called: seen(policy.map_or("", |policy| &policy.name)),
                    kind: seen(policy.map_or("", |policy| &policy.verbose_name)),
                });
            }
            _ => conditions.push(Condition::Unknown("binding".to_owned())),
        }
        conditions
    }

    /// Whom a binding names, for those who come: a group with all the groups below it.
    fn holders(&self, binding: &Binding) -> Result<Vec<Holder<TheirPerson, TheirGroup>>, NotRead> {
        if let Some(group) = binding.group {
            let groups = self.with_those_below(group)?;
            return Ok(groups
                .into_iter()
                .map(|group| Holder::Group(TheirGroup(group)))
                .collect());
        }
        let person = binding.user.map(TheirPerson);
        let comes = person.filter(|person| self.people.contains_key(person));
        Ok(comes.map(Holder::Person).into_iter().collect())
    }

    fn people_of(&self, binding: &Binding) -> Result<BTreeSet<TheirPerson>, NotRead> {
        let holders: BTreeSet<_> = self.holders(binding)?.into_iter().collect();
        for holder in &holders {
            if let Holder::Group(group) = holder {
                self.count(
                    self.groups
                        .get(group)
                        .map_or(0, |group| group.members.len()),
                )?;
            }
        }
        Ok(Access::To(holders).who(&self.groups))
    }

    /// Two groups can be below each other in what a broken authentik sends, so each is taken once.
    fn with_those_below(&self, group: Uuid) -> Result<BTreeSet<Uuid>, NotRead> {
        if !self.group_names.contains_key(&group) {
            return Err(NotRead::Changed);
        }
        let mut found = BTreeSet::from([group]);
        let mut next = vec![group];
        while let Some(group) = next.pop() {
            self.count(1)?;
            for below in self.below.get(&group).into_iter().flatten() {
                if found.insert(*below) {
                    next.push(*below);
                }
            }
        }
        Ok(found)
    }

    fn connection(&mut self, app: &Application) -> Result<(Connection, Option<KnownBy>), NotRead> {
        let id = About::App(TheirApp(app.slug.clone()));
        let named: Vec<_> = self
            .entitlements
            .get(&app.pk)
            .into_iter()
            .flatten()
            .map(|one| seen(&one.name))
            .collect();
        if !named.is_empty() {
            self.leave(id.clone(), &app.name, Why::Entitlements(named));
        }
        for other in &app.backchannel_providers_obj {
            let why = Why::Connection(seen(&other.verbose_name));
            self.leave(id.clone(), &app.name, why);
        }
        let Some(provider) = &app.provider_obj else {
            self.leave(id, &app.name, Why::Link);
            return Ok((Connection::None, None));
        };
        let other = Why::Connection(seen(&provider.verbose_name));
        match provider.meta_model_name.as_str() {
            "authentik_providers_oauth2.oauth2provider" => {
                let found = self.oauth2.get(&provider.pk).copied();
                let found = found.ok_or(NotRead::Changed)?;
                let offline = self.told(app, &provider.property_mappings);
                Ok(self.oidc(app, found, offline))
            }
            "authentik_providers_saml.samlprovider" => {
                let found = self.saml.get(&provider.pk).copied();
                let found = found.ok_or(NotRead::Changed)?;
                self.told(app, &provider.property_mappings);
                self.leave(id.clone(), &app.name, Why::Saml);
                self.settings(
                    id,
                    &app.name,
                    &[
                        (found.signing_kp.is_some(), "the signature of its answers"),
                        (
                            found.verification_kp.is_some(),
                            "the check of its requests' signature",
                        ),
                        (
                            found.encryption_kp.is_some(),
                            "the encryption of its answers",
                        ),
                    ],
                );
                let saml = Saml {
                    app_id: Some(seen(&found.audience)).filter(|id| !id.is_empty()),
                    answer_at: seen(&found.acs_url),
                };
                Ok((Connection::Saml(saml), None))
            }
            "authentik_providers_proxy.proxyprovider" => {
                let found = self.proxies.get(&provider.pk).copied();
                let found = found.ok_or(NotRead::Changed)?;
                if !found.skip_path_regex.trim().is_empty() {
                    self.leave(id.clone(), &app.name, Why::OpenPaths);
                }
                self.settings(
                    id.clone(),
                    &app.name,
                    &[(
                        found.basic_auth_enabled,
                        "the name and password it is sent for each person (basic auth)",
                    )],
                );
                let host = values::host_of(&found.external_host)
                    .and_then(|host| values::host(&host, None).ok());
                let host = host.filter(|_| found.mode != "forward_domain");
                let Some(host) = host else {
                    self.leave(id, &app.name, Why::WholeDomain);
                    return Ok((Connection::None, None));
                };
                if found.mode != "forward_single" {
                    self.leave(id, &app.name, Why::OwnProxy);
                }
                Ok((Connection::FrontCheck { host }, None))
            }
            _ => {
                self.leave(id, &app.name, other);
                Ok((Connection::None, None))
            }
        }
    }

    /// Names those of an app's settings that are on and that Hallkeep has not.
    fn settings(&mut self, about: About, called: &str, all: &[(bool, &'static str)]) {
        let on: Vec<_> = all
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, what)| *what)
            .collect();
        if !on.is_empty() {
            self.leave(about, called, Why::Settings(on));
        }
    }

    /// Names what an app is told by code, and says whether it may ask for a token that lasts.
    fn told(&mut self, app: &Application, mappings: &[Uuid]) -> bool {
        let mut offline = false;
        for mapping in mappings {
            let Some(mapping) = self.mappings.get(mapping).copied() else {
                continue;
            };
            match &mapping.managed {
                Some(managed)
                    if managed == "goauthentik.io/providers/oauth2/scope-offline_access" =>
                {
                    offline = true;
                }
                Some(managed) if managed.starts_with("goauthentik.io/") => {}
                _ => {
                    let why = Why::ToldMore(seen(&mapping.name));
                    self.leave(About::App(TheirApp(app.slug.clone())), &app.name, why);
                }
            }
        }
        offline
    }

    fn oidc(
        &mut self,
        app: &Application,
        found: &OAuth2,
        offline_access: bool,
    ) -> (Connection, Option<KnownBy>) {
        let about = About::App(TheirApp(app.slug.clone()));
        let public = found.client_type == "public";
        let has = |grant: &str| found.grant_types.iter().any(|one| one == grant);
        if !has("authorization_code") && (has("implicit") || has("hybrid")) {
            self.leave(about.clone(), &app.name, Why::TokensInBrowser);
        }
        let federated =
            !found.jwt_federation_sources.is_empty() || !found.jwt_federation_providers.is_empty();
        self.settings(
            about.clone(),
            &app.name,
            &[
                (
                    found.encryption_key.is_some(),
                    "the encryption of its ID token",
                ),
                (
                    found.signing_key.is_none(),
                    "the signature of its ID token with its secret (HS256)",
                ),
                (
                    found.issuer_mode != "per_provider",
                    "one issuer for all apps",
                ),
                (
                    federated,
                    "tokens of other issuers that it may come with (JWT federation)",
                ),
            ],
        );
        let mut patterns = Vec::new();
        let mut not_taken = Vec::new();
        let mut redirect_addresses = Vec::new();
        let mut logout_addresses = Vec::new();
        for uri in &found.redirect_uris {
            if uri.matching_mode != "strict" {
                patterns.push(seen(&uri.url));
                continue;
            }
            let (list, taken) = match uri.redirect_uri_type.as_str() {
                "authorization" => (
                    &mut redirect_addresses,
                    values::redirect_address(&uri.url, public),
                ),
                "logout" => (&mut logout_addresses, values::address(&uri.url, public)),
                _ => {
                    not_taken.push(seen(&uri.url));
                    continue;
                }
            };
            match taken {
                Ok(address) if list.contains(&address) => {}
                Ok(address) if list.len() < values::MOST_ADDRESSES => list.push(address),
                _ => not_taken.push(seen(&uri.url)),
            }
        }
        let told_at = found.logout_uri.as_deref().filter(|uri| !uri.is_empty());
        if told_at.is_some() && found.logout_method != "backchannel" {
            self.leave(about.clone(), &app.name, Why::ToldInBrowser);
        }
        let told_at = told_at.filter(|_| found.logout_method == "backchannel");
        let tell_sign_out_address = told_at.and_then(|uri| values::web_address(uri).ok());
        if let (Some(uri), None) = (told_at, &tell_sign_out_address) {
            not_taken.push(seen(uri));
        }
        if !patterns.is_empty() {
            self.leave(about.clone(), &app.name, Why::Pattern(patterns));
        }
        if !not_taken.is_empty() {
            self.leave(about.clone(), &app.name, Why::NotTaken(not_taken));
        }
        if redirect_addresses.is_empty() {
            self.leave(about.clone(), &app.name, Why::NoWayBack);
        }
        let known_by = match found.sub_mode.as_str() {
            "hashed_user_id" => Some(KnownBy::Hashed),
            "user_id" => Some(KnownBy::Number),
            "user_uuid" => Some(KnownBy::Uuid),
            "user_username" => Some(KnownBy::Login),
            "user_email" => Some(KnownBy::Address),
            "user_upn" => Some(KnownBy::Upn),
            other => {
                self.leave(about, &app.name, Why::KnownBy(seen(other)));
                None
            }
        };
        let oidc = Oidc {
            number: found.pk,
            client_id: found.client_id.clone(),
            public,
            redirect_addresses,
            logout_addresses,
            tell_sign_out_address,
            offline_access,
            told_in_id_token: found.include_claims_in_id_token,
        };
        (Connection::Oidc(oidc), known_by)
    }

    /// What belongs to no app: once each, and not what every authentik has from the beginning.
    /// `used` are the flows that lead to an app.
    fn installation(&mut self, gates: &BTreeMap<Uuid, Gate>, used: &BTreeSet<Uuid>) {
        let ours = |slug: &str| slug.starts_with("default-") || slug == "initial-setup";
        for flow in &self.theirs.flows {
            if !gates.contains_key(&flow.pk) && !ours(&flow.slug) {
                self.leave(About::Installation, &flow.name, Why::Flow);
            }
        }
        for flow in self
            .theirs
            .flows
            .iter()
            .filter(|flow| used.contains(&flow.pk))
        {
            let mut stages = self.stages.get(&flow.pk).into_iter().flatten();
            let for_all = |stage: &&StageBinding| {
                self.without_second_step.get(&stage.stage) == Some(&"configure")
            };
            if stages.any(for_all) {
                self.leave(About::Installation, &flow.name, Why::SecondStep);
            }
        }
        if self.theirs.flows.iter().any(|flow| ours(&flow.slug)) {
            self.leave(About::Installation, "default-*", Why::OwnFlows);
        }
        for source in &self.theirs.sources {
            let built_in = source.managed.is_some();
            if source.enabled && !built_in {
                self.leave(About::Installation, &source.name, Why::Source);
            }
        }
        for outpost in &self.theirs.outposts {
            self.leave(About::Installation, &outpost.name, Why::Outpost);
        }
    }
}

#[cfg(test)]
mod tests;
