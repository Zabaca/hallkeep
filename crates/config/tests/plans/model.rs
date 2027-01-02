//! An organization in memory, with what the database holds it to. It does the steps of a plan one after
//! the other, so a plan that is right only in its end and not on the way does not pass here.

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hallkeep_config::{CertificateText, Faults, read};
use hallkeep_core::*;
use time::OffsetDateTime;

pub const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
pub const PEOPLE: [&str; 6] = ["ada", "bo", "cy", "di", "ed", "flo"];

/// An organization with six people, of whom Ada is its owner, and nothing else.
pub fn nothing() -> Setup {
    let people = PEOPLE.iter().enumerate().map(|(number, name)| {
        let roles = if number == 0 {
            BTreeSet::from([Role::Owner])
        } else {
            BTreeSet::new()
        };
        let person = PersonThere {
            name: name.to_uppercase(),
            given_name: None,
            family_name: None,
            address: format!("{name}@example.com"),
            roles,
            came_back: None,
        };
        (person_id(name), person)
    });
    Setup {
        look: Box::default(),
        settings: Settings {
            organization: Mention {
                id: OrganizationId::from_uuid(uuid::Uuid::from_u128(1)),
                name: "example".to_owned(),
                title: "Example".to_owned(),
            },
            audit_kept_days: 365,
            agents_need_approval: true,
            version: 1,
            created_at: NOW,
        },
        rules: Rules::default(),
        people: people.collect(),
        groups: BTreeMap::new(),
        apps: BTreeMap::new(),
        for_good: BTreeMap::new(),
        marks: BTreeMap::new(),
        keys: Vec::new(),
        own_mail_server: false,
        made_by_signing_up: false,
        outside_logins: BTreeMap::new(),
    }
}

/// The same with this login on, and with what an owner's turning it on makes of the rules.
pub fn turned_on(mut is: Setup, title: &str) -> Setup {
    let mut logins = is.outside_logins.values_mut();
    let login = logins.find(|login| login.title == title).unwrap();
    (login.on, login.tried_at) = (true, Some(NOW));
    if let Some(change) = is.rules.with_outside() {
        is.rules = is.rules.changed(&change).unwrap().0;
    }
    is.rules.second_step = false;
    is
}

pub fn person_id(name: &str) -> MembershipId {
    let number = PEOPLE.iter().position(|one| *one == name).unwrap();
    MembershipId::from_uuid(uuid::Uuid::from_u128(100 + number as u128))
}

/// What a file asks for. Each secret that it refers to has a hash of its own.
pub fn wanted(text: &str) -> Wanted {
    try_wanted(text).unwrap_or_else(|faults| panic!("{faults:#?}\n{text}"))
}

pub fn try_wanted(text: &str) -> Result<Wanted, Faults> {
    let file = read(text, "a.toml", None)?;
    let hash = |secret: &hallkeep_config::SecretRef| {
        let from = format!("{:?}", secret.from);
        Some(
            [from.bytes()
                .fold(7, |sum: u8, one| sum.wrapping_mul(31).wrapping_add(one)); 32],
        )
    };
    let theirs = |one: &CertificateText| {
        let SamlCertificate { der, fingerprint } = certificate(one);
        Some(TheirCertificate {
            der,
            fingerprint,
            key: fingerprint,
            ends_at: NOW,
            added_at: None,
            added_by: None,
            last_signed_at: None,
            last_tried_by: None,
            signs_people_in: false,
            key_may_be_known: false,
        })
    };
    Ok(file.with_hashes(hash, |_| [0xee; 32], |one| Some(certificate(one)), theirs))
}

/// What stands between the first and the last line, whatever that is.
fn certificate(one: &CertificateText) -> SamlCertificate {
    let lines = one.text.lines().filter(|line| !line.starts_with("-----"));
    let der = STANDARD.decode(lines.collect::<String>()).unwrap();
    let mut fingerprint = [0; 32];
    fingerprint[..der.len().min(32)].copy_from_slice(&der[..der.len().min(32)]);
    SamlCertificate { der, fingerprint }
}

/// The same file with ids in the place of addresses in its list of owners. Without it, it makes no owner.
pub fn owners_by_id(text: &str) -> String {
    let Some((before, rest)) = text.split_once("owner = [") else {
        return text.to_owned();
    };
    let (owners, after) = rest.split_once(']').unwrap();
    let by_id = PEOPLE
        .iter()
        .fold(owners.to_ascii_lowercase(), |owners, name| {
            let address = format!("\"{name}@example.com\"");
            owners.replace(&address, &format!("\"{}\"", person_id(name)))
        });
    format!("{before}owner = [{by_id}]{after}")
}

pub fn removing(text: &str) -> Wanted {
    Wanted {
        allow_remove: true,
        ..wanted(text)
    }
}

/// Lets go of what the file does not name any more.
pub fn letting_go(text: &str) -> Wanted {
    Wanted {
        let_go: true,
        ..wanted(text)
    }
}

pub fn try_plan(setup: &Setup, wanted: &Wanted) -> Result<Planned, PlanFailure> {
    work_out(setup, wanted, NOW, &mut Effort::unlimited())
}

pub fn plan(setup: &Setup, wanted: &Wanted) -> Planned {
    try_plan(setup, wanted).unwrap_or_else(|why| panic!("{why:#?}"))
}

pub fn applied(setup: &Setup, text: &str) -> Setup {
    apply(setup, &removing(text))
}

pub fn apply(setup: &Setup, wanted: &Wanted) -> Setup {
    let planned = plan(setup, wanted);
    let mut is = setup.clone();
    for step in &planned.steps {
        one_step(&mut is, step);
        hold(&is, step);
    }
    // On the way there an app can have neither: its front check comes after it.
    for own in is.apps.values().filter_map(|there| there.own.as_ref()) {
        let listed = own.app.oidc().map(|oidc| &oidc.redirect_addresses);
        let has_one = listed != Some(&Vec::new()) || own.front_check.is_some();
        assert!(has_one, "nowhere to go back to: {}", own.app.name);
    }
    let ours = |file: &String| *file == wanted.file || Some(file) == wanted.takes_over.as_ref();
    is.marks.retain(|_, file| !ours(file));
    for mark in planned.marks {
        assert!(
            is.marks.insert(mark, wanted.file.clone()).is_none(),
            "{mark:?} is another file's"
        );
    }
    is
}

/// What the database refuses after any step.
fn hold(is: &Setup, step: &Step) {
    let once = |all: Vec<String>, what: &str| {
        let set: BTreeSet<_> = all.iter().collect();
        assert_eq!(
            set.len(),
            all.len(),
            "{what} is there twice after {step:?}: {all:?}"
        );
    };
    let saml = is.apps.values().filter_map(|there| there.own.as_ref());
    let saml = saml.filter_map(|own| own.app.saml()).flat_map(|saml| {
        let addresses = saml.addresses.iter();
        addresses.map(|one| format!("{} at {}", saml.id, one.address))
    });
    once(saml.collect(), "where an app with SAML is answered");
    let groups = || is.groups.values().map(|there| &there.group);
    once(
        groups().map(|one| one.name.clone()).collect(),
        "a group's name",
    );
    once(
        groups().filter_map(|one| one.external_id.clone()).collect(),
        "an outside id",
    );
    let own = || is.apps.values().filter_map(|there| there.own.as_ref());
    once(
        own().map(|one| one.app.name.clone()).collect(),
        "an app's name",
    );
    let hosts = own().filter_map(|one| Some(one.front_check.as_ref()?.check.host.clone()));
    once(hosts.collect(), "a host");
    for there in is.apps.values() {
        once(
            there.roles.values().map(|role| role.name.clone()).collect(),
            "a role",
        );
        let grants = there.grants.values().map(|grant| format!("{grant:?}"));
        once(grants.collect(), "a grant");
        for grant in there.grants.values() {
            assert!(
                grant
                    .role
                    .is_none_or(|role| there.roles.contains_key(&role)),
                "{step:?}"
            );
            if let Holder::Group(id) = grant.to {
                assert!(is.groups.contains_key(&id), "{step:?}");
            }
        }
        if let Some(own) = &there.own
            && let Some(oidc) = own.app.oidc()
        {
            once(oidc.redirect_addresses.clone(), "an address");
            let back = own.front_check.as_ref();
            let back = back.map(|there| back_address(&there.check.host));
            assert_eq!(oidc.front_check_address, back, "{step:?}");
        }
    }
    let logins = || is.outside_logins.values();
    let servers = logins().filter_map(|one| one.kind.saml()?.issuer.clone());
    once(servers.collect(), "a server by SAML");
    assert!(logins().count() <= 20, "{step:?}");
    if logins().any(|one| one.on) {
        let takes = is.rules.methods.contains(&Method::OutsideLogin);
        assert!(takes && !is.rules.second_step, "{step:?}");
    }
    let owners = is
        .people
        .values()
        .filter(|one| one.roles.contains(&Role::Owner));
    assert!(owners.count() > 0, "no owner after {step:?}");
}

fn own(is: &mut Setup, app: AppId) -> &mut OwnApp {
    is.apps.get_mut(&app).unwrap().own.as_mut().unwrap()
}

fn one_step(is: &mut Setup, step: &Step) {
    match step.clone() {
        Step::ChangeSettings(change) => is.settings = is.settings.changed(&change).0,
        Step::ShortenLog(days) => is.settings.audit_kept_days = days,
        Step::ChangeLook(app, change) => {
            let look = match app {
                Some(app) => &mut own(is, app).look,
                None => &mut is.look,
            };
            **look = look
                .changed(&change, |_| panic!("a file holds no pictures"))
                .0;
        }
        Step::ChangeSignUp(app, change, opens) => {
            let there = &mut own(is, app).sign_up;
            there.is_on |= opens;
            there.rules = change.rules(&there.rules);
        }
        Step::StopSignUp(app) => own(is, app).sign_up.is_on = false,
        Step::FreeOutsideIds(groups) => {
            for id in groups {
                is.groups.get_mut(&id).unwrap().group.external_id = None;
            }
        }
        Step::AddGroup(id, new) => {
            let group = Group {
                id,
                name: new.name,
                title: new.title,
                external_id: new.external_id,
                version: 1,
                created_at: NOW,
            };
            is.groups.insert(
                id,
                GroupThere {
                    group,
                    members: BTreeSet::new(),
                },
            );
        }
        Step::ChangeGroup(id, change) => {
            let there = is.groups.get_mut(&id).unwrap();
            there.group = there.group.changed(&change).0;
        }
        Step::RemoveGroup(id) => {
            is.groups.remove(&id).unwrap();
            for app in is.apps.values_mut() {
                app.grants.retain(|_, grant| grant.to != Holder::Group(id));
            }
        }
        Step::AddMembers(id, people) => {
            for person in people {
                assert!(is.groups.get_mut(&id).unwrap().members.insert(person));
            }
        }
        Step::TakeMembers(id, people) => {
            for person in people {
                assert!(is.groups.get_mut(&id).unwrap().members.remove(&person));
            }
        }
        Step::AddApp(id, new) => {
            let app = App {
                id,
                name: new.name.clone(),
                title: new.title.clone(),
                enabled: true,
                version: 1,
                grants: 0,
                created_at: NOW,
                launch_address: new.launch_address,
                needs_full_name: new.needs_full_name,
                template: new.template,
                connection: AppConnection::Oidc(OidcConnection {
                    client_id: id.to_string(),
                    public: new.secret.is_none(),
                    pkce_required: new.pkce_required,
                    redirect_addresses: new.redirect_addresses,
                    logout_addresses: new.logout_addresses,
                    groups_in_id_token: new.groups_in_id_token,
                    profile_in_id_token: new.profile_in_id_token,
                    offline_access: new.offline_access,
                    outlasts_sign_out: new.outlasts_sign_out,
                    tell_sign_out_address: new.tell_sign_out_address,
                    front_check_address: None,
                }),
            };
            let here = is.settings.organization.id;
            let there = AppThere {
                row: AppRow {
                    name: Mention {
                        id,
                        name: new.name,
                        title: new.title,
                    },
                    owner: here,
                    disabled_at: None,
                    serves: BTreeSet::from([here]),
                },
                own: Some(OwnApp {
                    app,
                    secret: new.secret,
                    front_check: None,
                    said: SamlSaid::default(),
                    provisioning: None,
                    open_to: Vec::new(),
                    look: Box::default(),
                    sign_up: SignUpThere::default(),
                }),
                owner_title: None,
                roles: BTreeMap::new(),
                grants: BTreeMap::new(),
            };
            assert!(is.apps.insert(id, there).is_none());
        }
        Step::AddSamlApp(id, new) => {
            let name = Mention {
                id,
                name: new.name.clone(),
                title: new.title.clone(),
            };
            let here = is.settings.organization.id;
            let there = AppThere {
                row: AppRow {
                    name,
                    owner: here,
                    disabled_at: None,
                    serves: BTreeSet::from([here]),
                },
                own: Some(OwnApp {
                    app: App {
                        id,
                        name: new.name,
                        title: new.title,
                        enabled: true,
                        version: 1,
                        grants: 0,
                        created_at: NOW,
                        launch_address: new.launch_address,
                        needs_full_name: new.needs_full_name,
                        template: new.template,
                        connection: AppConnection::Saml(Box::new(new.connection)),
                    },
                    secret: None,
                    front_check: None,
                    said: SamlSaid {
                        another_account: new.another_account,
                        has_own_ids: false,
                        another_says_so: false,
                    },
                    provisioning: None,
                    open_to: Vec::new(),
                    look: Box::default(),
                    sign_up: SignUpThere::default(),
                }),
                owner_title: None,
                roles: BTreeMap::new(),
                grants: BTreeMap::new(),
            };
            assert!(is.apps.insert(id, there).is_none());
        }
        Step::ChangeSaml(id, change) => {
            let own = own(is, id);
            let (becomes, changes) = own.app.saml().unwrap().changed(&change);
            assert!(!changes.is_empty(), "{change:?}");
            own.app.connection = AppConnection::Saml(Box::new(becomes));
            own.said.another_account |= change.another_account;
        }
        Step::ChangeProvisioning(id, change) => {
            assert!(change.address.is_none() && change.token.is_none());
            let was = own(is, id).provisioning.as_mut().unwrap();
            let (becomes, changes) = change.apply(Some(was)).unwrap();
            assert!(!changes.is_empty(), "{change:?}");
            *was = becomes;
        }
        Step::ChangeApp(id, change) => {
            let there = is.apps.get_mut(&id).unwrap();
            let own = there.own.as_mut().unwrap();
            own.app = own.app.changed(&change).0;
            there.row.name.name.clone_from(&own.app.name);
            there.row.name.title.clone_from(&own.app.title);
            there.row.disabled_at = (!own.app.enabled).then_some(NOW);
        }
        Step::RemoveApp(id) => assert!(is.apps.remove(&id).is_some()),
        Step::NewSecret(id, secret) => own(is, id).secret = Some(secret),
        Step::AddAppRole(app, id, new) => {
            let role = AppRole {
                id,
                name: new.name,
                title: new.title,
                version: 1,
                grants: 0,
                created_at: NOW,
            };
            is.apps.get_mut(&app).unwrap().roles.insert(id, role);
        }
        Step::ChangeAppRole(app, id, change) => {
            let role = is.apps.get_mut(&app).unwrap().roles.get_mut(&id).unwrap();
            *role = role.changed(&change).0;
        }
        Step::RemoveAppRole(app, id) => {
            let there = is.apps.get_mut(&app).unwrap();
            there.roles.remove(&id).unwrap();
            there.grants.retain(|_, grant| grant.role != Some(id));
        }
        Step::GiveAccess(app, grants) => {
            for (id, grant) in grants {
                is.apps.get_mut(&app).unwrap().grants.insert(id, grant);
            }
        }
        Step::TakeAccess(app, grants) => {
            for id in grants {
                is.apps.get_mut(&app).unwrap().grants.remove(&id).unwrap();
            }
        }
        Step::AddFrontCheck(id, new) => {
            let app = is.apps[&id].row.name.clone();
            let own = own(is, id);
            assert!(own.front_check.is_none());
            own.app.oidc_mut().unwrap().front_check_address = Some(back_address(&new.host));
            let check = FrontCheck {
                app,
                host: new.host,
                proxy_networks: new.proxy_networks,
                refuse_sent_headers: new.refuse_sent_headers,
                version: 1,
                created_at: NOW,
            };
            own.front_check = Some(FrontCheckThere {
                check,
                proxy_key: new.proxy_key,
            });
        }
        Step::ChangeFrontCheck(id, change) => {
            let own = own(is, id);
            let there = own.front_check.as_mut().unwrap();
            there.check = there.check.changed(&change).0;
            own.app.oidc_mut().unwrap().front_check_address = Some(back_address(&there.check.host));
        }
        Step::NewProxyKey(id, key) => own(is, id).front_check.as_mut().unwrap().proxy_key = key,
        Step::EndFrontCheck(id) => {
            let own = own(is, id);
            assert!(own.front_check.take().is_some());
            own.app.oidc_mut().unwrap().front_check_address = None;
        }
        Step::GiveRole(person, role) => {
            assert!(is.people.get_mut(&person).unwrap().roles.insert(role));
        }
        Step::TakeRole(person, role) => {
            assert!(is.people.get_mut(&person).unwrap().roles.remove(&role));
        }
        Step::ChangeRules(change) => is.rules = is.rules.changed(&change).unwrap().0,
        Step::TurnOffOutsideLogin(id) => {
            let login = is.outside_logins.get_mut(&id).unwrap();
            assert!(std::mem::take(&mut login.on));
            let last = !is.outside_logins.values().any(|one| one.on);
            if let Some(change) = is.rules.without_outside().filter(|_| last) {
                is.rules = is.rules.changed(&change).unwrap().0;
            }
        }
        Step::RemoveOutsideLogin(id) => assert!(!is.outside_logins.remove(&id).unwrap().on),
        Step::ChangeOutsideLogin(id, change) => {
            let login = is.outside_logins.get_mut(&id).unwrap();
            assert!(!login.apply(&change).unwrap().is_empty(), "{change:?}");
        }
        Step::AddOutsideLogin(new) => {
            let mut login = OutsideLoginSettings::new(new.id, new.kind, NOW);
            login.apply(&new.set).unwrap();
            assert!(is.outside_logins.insert(new.id, login).is_none());
        }
        Step::ChangePerson(id, change) => {
            assert!(change.name.is_none() && change.address.is_none());
            let person = is.people.get_mut(&id).unwrap();
            if let Some(part) = change.given_name {
                person.given_name = part;
            }
            if let Some(part) = change.family_name {
                person.family_name = part;
            }
        }
    }
}

/// Another organization, with who has access there to the apps of this one, and in which role. This
/// one knows its title and nothing else of it.
#[derive(Clone, Debug)]
pub struct Other {
    pub title: String,
    pub access: BTreeSet<(AppId, Option<RoleId>, u8)>,
}

impl Other {
    /// Opens an app to it, where one of its people has it as it is and one in each of its roles.
    pub fn is_given(&mut self, is: &mut Setup, app: AppId) {
        let there = is.apps.get_mut(&app).unwrap();
        let roles = there.roles.keys().copied().map(Some).chain([None]);
        let all = roles.zip(0..).map(|(role, person)| (app, role, person));
        self.access.extend(all);
        let own = there.own.as_mut().unwrap();
        let id = OrganizationId::from_uuid(uuid::Uuid::from_u128(1000 + own.open_to.len() as u128));
        own.open_to.push(Mention {
            id,
            name: self.title.to_lowercase(),
            title: self.title.clone(),
        });
    }

    /// Who can open what of it.
    fn opens(&self, is: &Setup) -> BTreeSet<(AppId, Option<RoleId>, u8)> {
        let open = |(app, role, _): &&(AppId, Option<RoleId>, u8)| {
            let there = is.apps.get(app);
            there.is_some_and(|there| {
                there.row.disabled_at.is_none()
                    && role.is_none_or(|role| there.roles.contains_key(&role))
            })
        };
        self.access.iter().filter(open).copied().collect()
    }

    /// The apps that anyone there can open and could not.
    pub fn gains(&self, was: &Setup, is: &Setup) -> BTreeSet<AppId> {
        self.loses(is, was)
    }

    /// The apps that anyone there loses.
    pub fn loses(&self, was: &Setup, is: &Setup) -> BTreeSet<AppId> {
        let (before, after) = (self.opens(was), self.opens(is));
        before.difference(&after).map(|(app, ..)| *app).collect()
    }
}

pub type Openers = BTreeMap<AppId, BTreeMap<MembershipId, BTreeSet<String>>>;

/// Who can open each app, asked one by one.
pub fn who_opens(is: &Setup) -> Openers {
    let mut all = BTreeMap::new();
    for there in is.apps.values() {
        let who = is.people.keys().filter_map(|person| {
            let has = there.grants.values().filter(|grant| match grant.to {
                Holder::Person(id) => id == *person,
                Holder::Group(id) => is.groups[&id].members.contains(person),
            });
            let access: Vec<_> = has
                .map(|grant| grant.role.map(|role| there.roles[&role].name.clone()))
                .collect();
            let shut = there.row.disabled_at.is_some() || is.rules.fault().is_some();
            (!shut && !access.is_empty()).then(|| (*person, access.into_iter().flatten().collect()))
        });
        all.insert(there.row.name.id, who.collect());
    }
    all
}
