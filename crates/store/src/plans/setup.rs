//! All of an organization that a file can set. Its rows are read in one transaction, and made into what
//! they stand for apart from the threads that answer requests, since there can be very many.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hallkeep_core::{
    AccessId, AgentId, AppId, AppRole, AppThere, ForGood, FrontCheck, FrontCheckThere, GrantThere,
    Group, GroupId, GroupThere, Holder, KeyId, KeyThere, Mark, MembershipId, Mention, Named,
    OrganizationId, OutsideLoginSettings, OwnApp, PersonThere, Role, RoleId, Rules, SamlSaid,
    Settings, Setup, SignUpThere,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use super::broken;
use crate::access::role;
use crate::apps::{read_app, read_here};
use crate::called::{if_name_in, name_in, name_part_in};
use crate::error::Result;
use crate::looks::look_of;
use crate::organization::known_by_id;
use crate::provisioning::connection;
use crate::scope::{InOrganization, Tx};
use crate::sign_ups::there_in;

/// The people whose membership has not ended.
const PEOPLE: &str = "SELECT id, name::text, given_name::text, family_name::text, address::text,
        last_ended_at
    FROM memberships WHERE organization_id = $1 AND ended_at IS NULL";
/// Who has which role inside Hallkeep, put together with the people here and not by Postgres. Before that has
/// counted an organization it takes it for one person, and would go through all roles again for each.
const HELD: &str = "SELECT membership_id, role_id FROM membership_roles WHERE organization_id = $1";
const INSIDE: &str =
    "SELECT id, key::text FROM roles WHERE organization_id = $1 AND app_id IS NULL";
const GROUPS: &str =
    "SELECT g.id, g.name::text, g.title::text, g.external_id, g.version, g.created_at,
        ARRAY(SELECT i.membership_id FROM group_members i
            WHERE i.organization_id = g.organization_id AND i.group_id = g.id) AS members
    FROM groups g WHERE g.organization_id = $1";
/// Its own apps, and those that are open to it.
const APPS: &str =
    "SELECT a.id, a.name::text, a.title::text, a.disabled_at, a.organization_id AS owner,
        a.version, s.app_id IS NOT NULL AS open, s.owner_title::text, c.client_secret_hash,
        f.host, f.proxy_key_hash, f.proxy_networks, f.refuse_sent_headers,
        f.created_at AS checked_since,
        EXISTS (SELECT FROM saml_person_ids p WHERE p.organization_id = $1 AND p.app_id = a.id)
            AS has_own_ids,
        EXISTS (SELECT FROM saml_other_accounts o JOIN saml_connections l
            ON l.organization_id = $1 AND l.app_id = o.app_id AND l.entity_id = o.entity_id
            WHERE o.organization_id = $1 AND o.app_id = a.id) AS another_account,
        EXISTS (SELECT FROM saml_other_accounts o JOIN saml_connections l
            ON l.organization_id = $1 AND l.app_id = o.other_app_id AND l.entity_id = o.entity_id
            JOIN saml_connections says ON says.organization_id = $1 AND says.app_id = o.app_id
                AND says.entity_id = o.entity_id
            WHERE o.organization_id = $1 AND o.other_app_id = a.id) AS another_says_so
    FROM apps a
    LEFT JOIN app_organizations s ON s.app_id = a.id AND s.served_organization_id = $1
    LEFT JOIN oidc_connections c ON c.organization_id = $1 AND c.app_id = a.id
    LEFT JOIN front_checks f ON f.organization_id = $1 AND f.app_id = a.id
    WHERE a.organization_id = $1 OR s.app_id IS NOT NULL";
/// The others that its apps are open to, as the owner knows them, which is what each was called when it
/// said yes.
const OPEN_TO: &str = "SELECT app_id, served_organization_id AS id, served_name::text AS name,
        served_title::text AS title
    FROM app_organizations WHERE organization_id = $1 AND served_organization_id <> $1
    ORDER BY served_title, served_organization_id";
/// A role in an app of another organization is that one's, and is given here with access.
const ROLES: &str =
    "SELECT r.id, r.app_id, r.key::text AS name, r.title::text, r.version, r.created_at
    FROM roles r WHERE r.app_id = ANY(ARRAY(
        SELECT id FROM apps WHERE organization_id = $1
        UNION SELECT app_id FROM app_organizations WHERE served_organization_id = $1))";
const ACCESS: &str =
    "SELECT id, app_id, membership_id, group_id, role_id FROM access WHERE organization_id = $1";
/// Those that work. What decides it for one that is used is `Tx::keys_lowered`'s and the keys' own.
const KEYS: &str = "SELECT k.id, a.id AS agent_id, a.name::text AS agent_name, r.key::text AS role,
        s.key::text AS maker_role, m.id AS member
    FROM keys k
    JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
    JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
    CROSS JOIN LATERAL (SELECT coalesce(k.made_by_membership, k.goes_back_to) AS id OFFSET 0) word
    JOIN LATERAL (SELECT * FROM memberships WHERE id = word.id OFFSET 0) m
        ON m.organization_id = k.organization_id
    LEFT JOIN agents b ON b.organization_id = k.organization_id AND b.id = k.made_by_agent
    LEFT JOIN roles s ON s.organization_id = b.organization_id AND s.id = b.role_id
    WHERE k.organization_id = $1 AND k.ended_at IS NULL AND k.expires_at > clock_timestamp()
        AND a.ended_at IS NULL AND b.ended_at IS NULL
        AND k.created_at > coalesce(m.last_ended_at, '-infinity')
    ORDER BY k.id";
/// How the accounts in its apps are looked after. The token is not read.
const PROVISIONING: &str = "SELECT app_id, address, ways, closing, puts_right FROM provisioning
    WHERE organization_id = $1";
const OWN_MAIL: &str = "SELECT FROM mail_settings WHERE organization_id = $1";
const MARKS: &str = "SELECT kind, object_id, file FROM managed WHERE organization_id = $1";

/// The rows of an organization.
pub(super) struct Rows {
    here: OrganizationId,
    settings: Settings,
    rules: Rules,
    people: Vec<PgRow>,
    held: Vec<PgRow>,
    inside: Vec<PgRow>,
    groups: Vec<PgRow>,
    own_apps: Vec<PgRow>,
    apps: Vec<PgRow>,
    open_to: Vec<PgRow>,
    roles: Vec<PgRow>,
    access: Vec<PgRow>,
    for_good: HashMap<AppId, ForGood>,
    marks: Vec<PgRow>,
    keys: Vec<PgRow>,
    own_mail: Vec<PgRow>,
    provisioning: Vec<PgRow>,
    looks: Vec<PgRow>,
    sign_ups: Vec<PgRow>,
    made_by_signing_up: bool,
    outside_logins: Vec<OutsideLoginSettings>,
}

impl Tx<InOrganization> {
    pub(super) async fn setup_rows(&mut self) -> Result<Rows> {
        let marks = self.rows(MARKS).await?;
        let mut apps = Vec::new();
        for (mark, _) in read_marks(&marks)? {
            if let Mark::App(id) = mark {
                apps.push(id);
            }
        }
        Ok(Rows {
            here: OrganizationId::from_uuid(self.organization()),
            settings: self.settings(None).await?,
            rules: self.rules(None).await?.rules,
            people: self.rows(PEOPLE).await?,
            held: self.rows(HELD).await?,
            inside: self.rows(INSIDE).await?,
            groups: self.rows(GROUPS).await?,
            own_apps: self.every_app().await?,
            apps: self.rows(APPS).await?,
            open_to: self.rows(OPEN_TO).await?,
            roles: self.rows(ROLES).await?,
            access: self.rows(ACCESS).await?,
            for_good: self.lost_with(&apps).await?,
            marks,
            keys: self.rows(KEYS).await?,
            own_mail: self.rows(OWN_MAIL).await?,
            provisioning: self.rows(PROVISIONING).await?,
            looks: self.every_look().await?,
            sign_ups: self.every_sign_up().await?,
            made_by_signing_up: self.counts_for().await?.is_some(),
            outside_logins: self.outside_logins_of_a_file().await?,
        })
    }

    async fn rows(&mut self, select: &'static str) -> Result<Vec<PgRow>> {
        let rows = sqlx::query(select).bind(self.organization());
        Ok(rows.fetch_all(self.connection()).await?)
    }
}

impl Rows {
    pub fn read(self) -> Result<Setup> {
        let looks = self.looks.iter().map(|row| {
            let app: Option<Uuid> = row.try_get("app_id")?;
            Ok((app.map(AppId::from_uuid), look_of(row)?))
        });
        let mut looks: HashMap<_, _> = looks.collect::<Result<_>>()?;
        let mut apps = self.read_apps()?;
        for (id, there) in &mut apps {
            if let Some(own) = &mut there.own {
                *own.look = looks.remove(&Some(*id)).unwrap_or_default();
            }
        }
        for row in &self.sign_ups {
            let there = apps.get_mut(&AppId::from_uuid(row.try_get("app_id")?));
            if let Some(own) = there.and_then(|there| there.own.as_mut()) {
                own.sign_up = there_in(row)?;
            }
        }
        Ok(Setup {
            look: Box::new(looks.remove(&None).unwrap_or_default()),
            people: self.read_people()?,
            groups: self.groups.iter().map(group).collect::<Result<_>>()?,
            apps,
            marks: read_marks(&self.marks)?,
            for_good: self.for_good.into_iter().collect(),
            keys: self.keys.iter().map(key).collect::<Result<_>>()?,
            own_mail_server: !self.own_mail.is_empty(),
            made_by_signing_up: self.made_by_signing_up,
            outside_logins: self
                .outside_logins
                .into_iter()
                .map(|login| (login.id, login))
                .collect(),
            settings: self.settings,
            rules: self.rules,
        })
    }

    fn read_people(&self) -> Result<BTreeMap<MembershipId, PersonThere>> {
        let inside = self.inside.iter().map(|row| {
            let key: &str = row.try_get("key")?;
            Ok((row.try_get("id")?, role(key)?))
        });
        let inside: HashMap<Uuid, Role> = inside.collect::<Result<_>>()?;
        let mut held: HashMap<Uuid, BTreeSet<Role>> = HashMap::new();
        for row in &self.held {
            let role: Uuid = row.try_get("role_id")?;
            let role = inside.get(&role).ok_or_else(|| broken("a role"))?;
            held.entry(row.try_get("membership_id")?)
                .or_default()
                .insert(*role);
        }
        let person = |row: &PgRow| {
            let id: Uuid = row.try_get("id")?;
            let person = PersonThere {
                name: name_in(row, "name")?,
                given_name: name_part_in(row, "given_name")?,
                family_name: name_part_in(row, "family_name")?,
                address: row.try_get("address")?,
                roles: held.remove(&id).unwrap_or_default(),
                came_back: row.try_get("last_ended_at")?,
            };
            Ok((MembershipId::from_uuid(id), person))
        };
        self.people.iter().map(person).collect()
    }

    fn read_apps(&self) -> Result<BTreeMap<AppId, AppThere>> {
        let own = self.own_apps.iter().map(|row| {
            let app = read_app(row)?;
            Ok((app.id, app))
        });
        let mut own: HashMap<_, _> = own.collect::<Result<_>>()?;
        let mut apps = BTreeMap::new();
        for row in &self.apps {
            let name = read_here(row, self.here)?;
            let id = name.name.id;
            let app = own.remove(&id);
            let owner_title = if_name_in(row, "owner_title")?;
            let there = AppThere {
                owner_title: owner_title.filter(|_| app.is_none()),
                own: match app {
                    Some(app) => Some(OwnApp {
                        app,
                        secret: hash(row, "client_secret_hash")?,
                        front_check: front_check(row, &name.name)?,
                        said: SamlSaid {
                            has_own_ids: row.try_get("has_own_ids")?,
                            another_account: row.try_get("another_account")?,
                            another_says_so: row.try_get("another_says_so")?,
                        },
                        provisioning: None,
                        open_to: Vec::new(),
                        look: Box::default(),
                        sign_up: SignUpThere::default(),
                    }),
                    None => None,
                },
                row: name,
                roles: BTreeMap::new(),
                grants: BTreeMap::new(),
            };
            apps.insert(id, there);
        }
        for row in &self.open_to {
            let there = apps.get_mut(&AppId::from_uuid(row.try_get("app_id")?));
            let id = OrganizationId::from_uuid(row.try_get("id")?);
            let name: Option<String> = row.try_get("name")?;
            let called = match name.zip(if_name_in(row, "title")?) {
                Some((name, title)) => Mention { id, name, title },
                None => known_by_id(id),
            };
            if let Some(own) = there.and_then(|there| there.own.as_mut()) {
                own.open_to.push(called);
            }
        }
        for row in &self.provisioning {
            let there = apps.get_mut(&AppId::from_uuid(row.try_get("app_id")?));
            if let Some(own) = there.and_then(|there| there.own.as_mut()) {
                own.provisioning = Some(connection(row)?);
            }
        }
        for row in &self.roles {
            let role = AppRole {
                id: RoleId::from_uuid(row.try_get("id")?),
                name: row.try_get("name")?,
                title: name_in(row, "title")?,
                version: row.try_get("version")?,
                // Nothing is decided by how many have it.
                grants: 0,
                created_at: row.try_get("created_at")?,
            };
            if let Some(there) = apps.get_mut(&AppId::from_uuid(row.try_get("app_id")?)) {
                there.roles.insert(role.id, role);
            }
        }
        for row in &self.access {
            let person: Option<Uuid> = row.try_get("membership_id")?;
            let group: Option<Uuid> = row.try_get("group_id")?;
            let to = match (person, group) {
                (Some(id), _) => Holder::Person(MembershipId::from_uuid(id)),
                (None, Some(id)) => Holder::Group(GroupId::from_uuid(id)),
                (None, None) => continue,
            };
            let role: Option<Uuid> = row.try_get("role_id")?;
            let grant = GrantThere {
                to,
                role: role.map(RoleId::from_uuid),
            };
            if let Some(there) = apps.get_mut(&AppId::from_uuid(row.try_get("app_id")?)) {
                let id = AccessId::from_uuid(row.try_get("id")?);
                there.grants.insert(id, grant);
            }
        }
        Ok(apps)
    }
}

fn read_marks(rows: &[PgRow]) -> Result<BTreeMap<Mark, String>> {
    let mut marks = BTreeMap::new();
    for row in rows {
        let kind: String = row.try_get("kind")?;
        if let Some(mark) = Mark::read(&kind, row.try_get("object_id")?) {
            marks.insert(mark, row.try_get("file")?);
        }
    }
    Ok(marks)
}

fn key(row: &PgRow) -> Result<KeyThere> {
    let own = role(row.try_get("role")?)?;
    let maker: Option<&str> = row.try_get("maker_role")?;
    Ok(KeyThere {
        id: KeyId::from_uuid(row.try_get("id")?),
        agent: Named {
            id: AgentId::from_uuid(row.try_get("agent_id")?),
            name: row.try_get("agent_name")?,
        },
        role: maker
            .map(role)
            .transpose()?
            .map_or(own, |maker| own.min(maker)),
        goes_back_to: MembershipId::from_uuid(row.try_get("member")?),
    })
}

fn group(row: &PgRow) -> Result<(GroupId, GroupThere)> {
    let id = GroupId::from_uuid(row.try_get("id")?);
    let members: Vec<Uuid> = row.try_get("members")?;
    let group = Group {
        id,
        name: row.try_get("name")?,
        title: name_in(row, "title")?,
        external_id: row.try_get("external_id")?,
        version: row.try_get("version")?,
        created_at: row.try_get("created_at")?,
    };
    let members = members.into_iter().map(MembershipId::from_uuid).collect();
    Ok((id, GroupThere { group, members }))
}

fn hash(row: &PgRow, column: &str) -> Result<Option<[u8; 32]>> {
    let hash: Option<Vec<u8>> = row.try_get(column)?;
    let hash = hash.map(<[u8; 32]>::try_from).transpose();
    hash.map_err(|_| broken("decode"))
}

fn front_check(row: &PgRow, app: &Mention<AppId>) -> Result<Option<FrontCheckThere>> {
    let host: Option<String> = row.try_get("host")?;
    let Some((host, proxy_key)) = host.zip(hash(row, "proxy_key_hash")?) else {
        return Ok(None);
    };
    let check = FrontCheck {
        app: app.clone(),
        host,
        proxy_networks: row.try_get("proxy_networks")?,
        refuse_sent_headers: row.try_get("refuse_sent_headers")?,
        version: row.try_get("version")?,
        created_at: row.try_get("checked_since")?,
    };
    Ok(Some(FrontCheckThere { check, proxy_key }))
}
