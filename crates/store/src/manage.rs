//! What the API reads and changes in an organization. Here are the transactions: which queries belong
//! together, and that each change is judged and written down in its own. The queries are beside the
//! others about the same table.

use hallkeep_core::{
    AccessId, Acting, Actor, AgentId, App, AppChange, AppId, Entry, EntryFilter, EntryId, Event,
    Failure, Grant, GrantFilter, Group, GroupId, Holder, Key, KeyId, Listed, Made, Management,
    Member, MemberFilter, MembershipId, Mention, Named, NewApp, NewGroup, NewKey, NotAllowed,
    ONCE_LASTS, Once, OrganizationId, Page, Permission, Ref, Role, Session, Thing, Whoami,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::{Error, Result, Taken};
use crate::scope::{InOrganization, System, Tx};
use crate::{Store, access};

impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        Self::Management(failure)
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        match error {
            Error::Management(failure) => failure,
            Error::NotAllowed(why) => Self::NotAllowed(why),
            Error::Unavailable => Self::Unavailable,
            Error::Busy => Self::Busy,
            Error::Interrupted => Self::Interrupted,
            Error::Reference => Self::Gone,
            Error::Invalid { rule } => Self::Invalid(rule),
            Error::Taken(Taken::Name) => Self::NameTaken,
            Error::Taken(Taken::GroupMember) => Self::AlreadyInGroup,
            Error::Taken(Taken::Access) => Self::AlreadyHasAccess,
            // The API writes none of the rows that the others are about.
            Error::Taken(_) | Error::Refused { .. } => Self::Fault,
        }
    }
}

pub(crate) fn missing(thing: Thing) -> Error {
    Failure::NotFound(thing).into()
}

/// What a query takes for a [`Ref`]: an id or a name, of which one is null.
pub(crate) fn id_and_name<I: Copy>(
    of: &Ref<I>,
    uuid: impl Fn(I) -> Uuid,
) -> (Option<Uuid>, Option<&str>) {
    match of {
        Ref::Id(id) => (Some(uuid(*id)), None),
        Ref::Name(name) => (None, Some(name)),
    }
}

/// How many rows to ask for: one more than the page holds, to see whether there are others.
pub(crate) fn rows_of<I>(page: Page<I>) -> i64 {
    i64::from(page.limit) + 1
}

pub(crate) fn listed<T>(
    rows: Vec<PgRow>,
    limit: u16,
    read: fn(&PgRow) -> Result<T>,
) -> Result<Listed<T>> {
    let more = rows.len() > usize::from(limit);
    let rows = rows.iter().take(limit.into());
    let items = rows.map(read).collect::<Result<_>>()?;
    Ok(Listed { items, more })
}

impl Store {
    /// Every organization of the installation, for whoever is at the machine itself.
    pub async fn organizations(&self) -> Result<Vec<Mention<OrganizationId>>> {
        self.system(System::Setup, |mut tx| async move {
            let sql = "SELECT id, name::text, title::text FROM organizations ORDER BY name";
            let rows = sqlx::query(sql).fetch_all(tx.connection()).await?;
            let read = |row| mention(row, ["id", "name", "title"], OrganizationId::from_uuid);
            let organizations = rows.iter().map(read).collect::<Result<_>>()?;
            Ok((tx, organizations))
        })
        .await
    }

    async fn read<'a, T, W, F>(&self, by: &'a Acting, work: W) -> Result<T>
    where
        W: Fn(Tx<InOrganization>) -> F + 'a,
        F: Future<Output = Result<(Tx<InOrganization>, T)>>,
    {
        self.in_organization(by.organization(), work).await
    }

    /// A change by someone who may make it when it is made. `work` is given the role they have then.
    async fn change<T, W, F>(&self, by: &Acting, permission: Permission, work: W) -> Result<T>
    where
        W: Fn(Tx<InOrganization>, Role) -> F,
        F: Future<Output = Result<(Tx<InOrganization>, T)>>,
    {
        let work = &work;
        self.in_organization(by.organization(), |mut tx| async move {
            let role = tx.still_may(by, permission).await?;
            work(tx, role).await
        })
        .await
    }
}

impl Tx<InOrganization> {
    /// Notes that a request is about to create `id`. When it was sent before, this gives what it
    /// created then, and nothing is to be created. Of two at once, the second waits here.
    async fn once(
        &mut self,
        by: &Acting,
        once: Option<&Once>,
        id: Uuid,
        now: OffsetDateTime,
    ) -> Result<Option<Uuid>> {
        let actor = match by.actor() {
            Actor::Person(id) => id.as_uuid(),
            Actor::Agent(id) => id.as_uuid(),
            Actor::Operator | Actor::System => return Ok(None),
        };
        let Some(Once { key, request }) = once else {
            return Ok(None);
        };
        sqlx::query(
            "DELETE FROM created_once
            WHERE organization_id = $1 AND actor_id = $2 AND key = $3 AND expires_at <= $4",
        )
        .bind(self.organization())
        .bind(actor)
        .bind(key)
        .bind(now)
        .execute(self.connection())
        .await?;
        let noted = sqlx::query(
            "INSERT INTO created_once
                (organization_id, actor_id, key, request_hash, created_id, expires_at)
            VALUES ($1, $2, $3, sha256(convert_to($4, 'UTF8')), $5, $6)
            ON CONFLICT DO NOTHING",
        )
        .bind(self.organization())
        .bind(actor)
        .bind(key)
        .bind(request)
        .bind(id)
        .bind(now + ONCE_LASTS)
        .execute(self.connection())
        .await?;
        if noted.rows_affected() == 1 {
            return Ok(None);
        }
        let (created, same): (Uuid, bool) = sqlx::query_as(
            "SELECT created_id, request_hash = sha256(convert_to($4, 'UTF8')) FROM created_once
            WHERE organization_id = $1 AND actor_id = $2 AND key = $3",
        )
        .bind(self.organization())
        .bind(actor)
        .bind(key)
        .bind(request)
        .fetch_one(self.connection())
        .await?;
        if same {
            Ok(Some(created))
        } else {
            Err(Failure::OnceReused.into())
        }
    }
}

/// What was created before can have been removed since.
fn before<T>(found: Result<T>) -> Result<Made<T>> {
    match found {
        Err(Error::Management(Failure::NotFound(_))) => Err(Failure::OnceGone.into()),
        found => found.map(Made::Before),
    }
}

impl Management for Store {
    async fn organizations_of(&self, session: &Session) -> Result<Vec<Mention<OrganizationId>>> {
        self.as_person(session.person, |mut tx| async move {
            let mut organizations = tx.organizations().await?;
            organizations.retain(|one| session.tells_of(one.id));
            Ok((tx, organizations))
        })
        .await
    }

    async fn whoami(&self, by: &Acting) -> Result<Whoami> {
        self.read(by, |mut tx| async move {
            let whoami = tx.whoami(by.actor()).await?;
            Ok((tx, whoami))
        })
        .await
    }

    async fn key_used(&self, by: &Acting, hash: [u8; 32], now: OffsetDateTime) -> Result<()> {
        self.read(by, |mut tx| async move {
            tx.key_used(&hash, now).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn people(
        &self,
        by: &Acting,
        filter: &MemberFilter,
        page: Page<MembershipId>,
    ) -> Result<Listed<Member>> {
        self.read(by, |mut tx| async move {
            let people = tx.people(filter, page).await?;
            Ok((tx, people))
        })
        .await
    }

    async fn person(&self, by: &Acting, id: MembershipId) -> Result<Member> {
        self.read(by, |mut tx| async move {
            let person = tx.person_here(id).await?;
            Ok((tx, person))
        })
        .await
    }

    async fn groups(&self, by: &Acting, page: Page<GroupId>) -> Result<Listed<Group>> {
        self.read(by, |mut tx| async move {
            let groups = tx.groups(page).await?;
            Ok((tx, groups))
        })
        .await
    }

    async fn group(&self, by: &Acting, group: &Ref<GroupId>) -> Result<Group> {
        self.read(by, |mut tx| async move {
            let group = tx.group(group).await?;
            Ok((tx, group))
        })
        .await
    }

    async fn add_group(
        &self,
        by: &Acting,
        new: &NewGroup,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<Group>> {
        self.change(by, Permission::ManageGroups, |mut tx, _| async move {
            let id = GroupId::new();
            if let Some(id) = tx.once(by, once, id.as_uuid(), now).await? {
                let group = tx.group(&Ref::Id(GroupId::from_uuid(id))).await;
                return Ok((tx, before(group)?));
            }
            let group = tx.create_group(id, new).await?;
            let event = Event::GroupAdded {
                group: named(&group),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, Made::Now(group)))
        })
        .await
    }

    async fn remove_group(&self, by: &Acting, group: &Ref<GroupId>) -> Result<Group> {
        self.change(by, Permission::ManageGroups, |mut tx, _| async move {
            let group = tx.group(group).await?;
            if !tx.remove_group(group.id).await? {
                return Err(missing(Thing::Group));
            }
            let event = Event::GroupRemoved {
                group: named(&group),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, group))
        })
        .await
    }

    async fn add_to_group(
        &self,
        by: &Acting,
        group: &Ref<GroupId>,
        person: MembershipId,
    ) -> Result<Member> {
        self.change(by, Permission::ManageGroups, |mut tx, _| async move {
            let group = tx.group(group).await?;
            let member = tx.person_now(person).await?;
            tx.add_group_member(group.id, person).await?;
            let event = Event::GroupMemberAdded {
                group: named(&group),
                member,
            };
            tx.record(by.actor(), &event).await?;
            let person = tx.person_here(person).await?;
            Ok((tx, person))
        })
        .await
    }

    async fn remove_from_group(
        &self,
        by: &Acting,
        group: &Ref<GroupId>,
        person: MembershipId,
    ) -> Result<Member> {
        self.change(by, Permission::ManageGroups, |mut tx, _| async move {
            let group = tx.group(group).await?;
            let member = tx.person_now(person).await?;
            if !tx.remove_group_member(group.id, person).await? {
                return Err(Failure::NotInGroup.into());
            }
            let event = Event::GroupMemberRemoved {
                group: named(&group),
                member,
            };
            tx.record(by.actor(), &event).await?;
            let person = tx.person_here(person).await?;
            Ok((tx, person))
        })
        .await
    }

    async fn apps(&self, by: &Acting, page: Page<AppId>) -> Result<Listed<App>> {
        self.read(by, |mut tx| async move {
            let apps = tx.apps(page).await?;
            Ok((tx, apps))
        })
        .await
    }

    async fn app(&self, by: &Acting, app: &Ref<AppId>) -> Result<App> {
        self.read(by, |mut tx| async move {
            let app = tx.app(app).await?;
            Ok((tx, app))
        })
        .await
    }

    async fn add_app(
        &self,
        by: &Acting,
        new: &NewApp,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<App>> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let id = AppId::new();
            if let Some(id) = tx.once(by, once, id.as_uuid(), now).await? {
                let app = tx.app(&Ref::Id(AppId::from_uuid(id))).await;
                return Ok((tx, before(app)?));
            }
            tx.create_app(id, new).await?;
            let app = tx.app(&Ref::Id(id)).await?;
            let event = Event::AppAdded { app: title(&app) };
            tx.record(by.actor(), &event).await?;
            Ok((tx, Made::Now(app)))
        })
        .await
    }

    async fn change_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &AppChange,
        now: OffsetDateTime,
    ) -> Result<App> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let was = tx.app_to_change(app, version).await?;
            let (becomes, changes) = was.changed(change);
            if changes.is_empty() {
                return Ok((tx, was));
            }
            if becomes.oidc.public && !becomes.oidc.pkce_required {
                return Err(Failure::PublicNeedsPkce.into());
            }
            tx.save_app(&becomes, now).await?;
            let event = Event::AppChanged {
                app: title(&becomes),
                changes,
            };
            tx.record(by.actor(), &event).await?;
            let app = tx.app(&Ref::Id(was.id)).await?;
            Ok((tx, app))
        })
        .await
    }

    async fn remove_app(&self, by: &Acting, app: &Ref<AppId>, version: Option<i64>) -> Result<App> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.app_to_change(app, version).await?;
            tx.delete_app(app.id).await?;
            let event = Event::AppRemoved { app: title(&app) };
            tx.record(by.actor(), &event).await?;
            Ok((tx, app))
        })
        .await
    }

    async fn new_app_secret(&self, by: &Acting, app: &Ref<AppId>, secret: [u8; 32]) -> Result<App> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.app_to_change(app, None).await?;
            if app.oidc.public {
                return Err(Failure::AppIsPublic.into());
            }
            tx.set_app_secret(app.id, &secret).await?;
            let event = Event::AppSecretMade { app: title(&app) };
            tx.record(by.actor(), &event).await?;
            let app = tx.app(&Ref::Id(app.id)).await?;
            Ok((tx, app))
        })
        .await
    }

    async fn grants(
        &self,
        by: &Acting,
        filter: &GrantFilter,
        page: Page<AccessId>,
    ) -> Result<Listed<Grant>> {
        self.read(by, |mut tx| async move {
            let grants = tx.grants(filter, page).await?;
            Ok((tx, grants))
        })
        .await
    }

    async fn grant(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        to: &Holder<MembershipId, Ref<GroupId>>,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<Grant>> {
        self.change(by, Permission::ManageAccess, |mut tx, _| async move {
            let id = AccessId::new();
            if let Some(id) = tx.once(by, once, id.as_uuid(), now).await? {
                let grant = tx.grant(AccessId::from_uuid(id)).await;
                return Ok((tx, before(grant)?));
            }
            let app = tx.app(app).await?;
            let to = match to {
                Holder::Person(person) => {
                    tx.person_now(*person).await?;
                    Holder::Person(*person)
                }
                Holder::Group(group) => Holder::Group(tx.group(group).await?.id),
            };
            tx.create_grant(id, app.id, &to).await?;
            let grant = tx.grant(id).await?;
            let event = Event::AccessGiven {
                app: title(&app),
                to: holder(&grant),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, Made::Now(grant)))
        })
        .await
    }

    async fn remove_grant(&self, by: &Acting, id: AccessId) -> Result<Grant> {
        self.change(by, Permission::ManageAccess, |mut tx, _| async move {
            let grant = tx.grant(id).await?;
            if !tx.delete_grant(id).await? {
                return Err(missing(Thing::Access));
            }
            let event = Event::AccessTaken {
                app: Named {
                    id: grant.app.id,
                    name: grant.app.title.clone(),
                },
                from: holder(&grant),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, grant))
        })
        .await
    }

    async fn keys(&self, by: &Acting, page: Page<KeyId>) -> Result<Listed<Key>> {
        self.read(by, |mut tx| async move {
            let keys = tx.keys(page).await?;
            Ok((tx, keys))
        })
        .await
    }

    async fn add_key(
        &self,
        by: &Acting,
        new: &NewKey,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<Key>> {
        self.change(by, Permission::ManageAgents, |mut tx, own| async move {
            let id = KeyId::new();
            if let Some(id) = tx.once(by, once, id.as_uuid(), now).await? {
                let key = tx.key(KeyId::from_uuid(id)).await;
                return Ok((tx, before(key)?));
            }
            let there = tx.agent_named(&new.agent).await?;
            let role = match (&there, new.role) {
                (None, None) => return Err(Failure::AgentNeedsRole.into()),
                (Some((_, has)), Some(role)) if role != *has => {
                    return Err(Failure::AgentHasRole(*has).into());
                }
                (Some((_, has)), _) => *has,
                (None, Some(role)) => role,
            };
            // Otherwise a key for an owner's agent would make its maker an owner.
            if !own.reaches(role) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            let agent = Named {
                id: there.map_or_else(AgentId::new, |(id, _)| id),
                name: new.agent.clone(),
            };
            if there.is_none() {
                tx.create_agent(&agent, role).await?;
                let agent = agent.clone();
                let event = Event::AgentAdded { agent, role };
                tx.record(by.actor(), &event).await?;
            }
            tx.create_key(id, agent.id, new).await?;
            let event = Event::KeyMade {
                agent,
                key: id,
                expires_at: new.expires_at,
            };
            tx.record(by.actor(), &event).await?;
            let key = tx.key(id).await?;
            Ok((tx, Made::Now(key)))
        })
        .await
    }

    async fn end_key(&self, by: &Acting, id: KeyId, now: OffsetDateTime) -> Result<Key> {
        self.change(by, Permission::ManageAgents, |mut tx, own| async move {
            let key = tx.key(id).await?;
            if !own.reaches(key.role) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            if tx.mark_key_ended(id, now).await? {
                let event = Event::KeyEnded {
                    agent: key.agent,
                    key: id,
                };
                tx.record(by.actor(), &event).await?;
            }
            let key = tx.key(id).await?;
            Ok((tx, key))
        })
        .await
    }

    async fn entries(
        &self,
        by: &Acting,
        filter: &EntryFilter,
        page: Page<EntryId>,
    ) -> Result<Listed<Entry>> {
        self.read(by, |mut tx| async move {
            let entries = tx.entries(filter, page).await?;
            Ok((tx, entries))
        })
        .await
    }
}

fn named(group: &Group) -> Named<GroupId> {
    Named {
        id: group.id,
        name: group.title.clone(),
    }
}

fn title(app: &App) -> Named<AppId> {
    Named {
        id: app.id,
        name: app.title.clone(),
    }
}

fn holder(grant: &Grant) -> Holder<Named<MembershipId>, Named<GroupId>> {
    match &grant.to {
        Holder::Person(person) => Holder::Person(person.clone()),
        Holder::Group(group) => Holder::Group(Named {
            id: group.id,
            name: group.title.clone(),
        }),
    }
}

pub(crate) fn mention<I>(
    row: &PgRow,
    [id, name, title]: [&str; 3],
    read: fn(Uuid) -> I,
) -> Result<Mention<I>> {
    Ok(Mention {
        id: read(row.try_get(id)?),
        name: row.try_get(name)?,
        title: row.try_get(title)?,
    })
}

pub(crate) fn role_in(row: &PgRow, column: &str) -> Result<Role> {
    Ok(access::role(row.try_get(column)?)?)
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{ProofRow, Proven, SessionId, SignedInBy, decide_inside, decide_key};
    use time::Duration;

    use super::*;
    use crate::testing::{Fixture, Side};

    const HASH: [u8; 32] = [0xcd; 32];

    fn app() -> NewApp {
        NewApp {
            name: "notes".to_owned(),
            title: "Notes".to_owned(),
            secret: Some([1; 32]),
            pkce_required: true,
            redirect_addresses: vec!["https://wiki.example.com/callback".to_owned()],
            logout_addresses: Vec::new(),
            groups_in_id_token: false,
        }
    }

    fn key(agent: &str, hash: [u8; 32]) -> NewKey {
        NewKey {
            agent: agent.to_owned(),
            role: Some(Role::Admin),
            expires_at: OffsetDateTime::now_utc() + Duration::DAY,
            hash,
        }
    }

    /// Every change there is, and what became of it.
    async fn every_change(store: &Store, by: &Acting, side: &Side) -> Vec<Result<()>> {
        let now = OffsetDateTime::now_utc();
        let first = Page {
            after: None,
            limit: 1,
        };
        let operator = Acting::operator(side.organization);
        let any = GrantFilter::default();
        let grants = store.grants(&operator, &any, first).await.unwrap();
        let access = grants.items[0].id;
        let keys = store
            .keys(
                &operator,
                Page {
                    after: None,
                    limit: 1,
                },
            )
            .await;
        let one = keys.unwrap().items[0].id;
        let (app_ref, group) = (Ref::Id(side.app), Ref::Id(side.group));
        let (to, person) = (Holder::Group(group.clone()), side.member.membership);
        let title = AppChange {
            title: Some("Other".to_owned()),
            ..AppChange::default()
        };
        let new_group = NewGroup {
            name: "sales".to_owned(),
            title: "Sales".to_owned(),
            external_id: None,
        };
        vec![
            store.add_group(by, &new_group, None, now).await.map(drop),
            store.add_app(by, &app(), None, now).await.map(drop),
            store
                .add_key(by, &key("new", [2; 32]), None, now)
                .await
                .map(drop),
            store
                .change_app(by, &app_ref, None, &title, now)
                .await
                .map(drop),
            store.new_app_secret(by, &app_ref, [3; 32]).await.map(drop),
            store.remove_grant(by, access).await.map(drop),
            store.grant(by, &app_ref, &to, None, now).await.map(drop),
            store.remove_from_group(by, &group, person).await.map(drop),
            store.add_to_group(by, &group, person).await.map(drop),
            store.end_key(by, one, now).await.map(drop),
            store.remove_group(by, &group).await.map(drop),
            store.remove_app(by, &app_ref, None).await.map(drop),
        ]
    }

    /// Whoever was let in a moment before changes nothing once that has ended, by any way there is.
    #[tokio::test]
    async fn no_change_is_made_by_someone_who_stands_there_no_more() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let operator = Acting::operator(a.organization);
        let new = store.add_key(&operator, &key("ops", HASH), None, now).await;
        let id = new.unwrap().into_inner().id;
        let agent = decide_key(store, HASH, now).await.unwrap().unwrap();
        let admin = &a.admin;
        let person = decide_inside(store, admin.person, a.organization, admin.session, now).await;
        let person = person.unwrap().unwrap();
        store.end_key(&operator, id, now).await.unwrap();
        fixture
            .database
            .run(format!(
                "UPDATE sessions SET revoked_at = now() WHERE id = '{}'",
                admin.session.as_uuid()
            ))
            .await;

        let log = "SELECT count(*) FROM audit_log";
        let before = fixture.database.value(log).await;
        for by in [&agent, &person] {
            for refused in every_change(store, by, a).await {
                assert_eq!(refused, Err(Error::NotAllowed(NotAllowed::Permission)));
            }
        }
        assert_eq!(fixture.database.value(log).await, before);
        // The same changes are good ones for someone who does stand there.
        for (at, done) in every_change(store, &operator, a).await.iter().enumerate() {
            let there = Err(Failure::AlreadyHasAccess.into());
            assert!(
                *done == Ok(()) || at == 6 && *done == there,
                "{at} {done:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_session_shows_only_the_organizations_it_says_something_of() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        for (by, expected) in [
            (SignedInBy::Passkey, vec!["org-a", "org-b"]),
            (SignedInBy::OutsideLogin(a.organization), vec!["org-a"]),
            (SignedInBy::OutsideLogin(b.organization), vec!["org-b"]),
            (SignedInBy::OutsideLogin(OrganizationId::new()), vec![]),
        ] {
            let session = Session {
                id: SessionId::new(),
                person: fixture.shared,
                proofs: vec![ProofRow::new(Proven::SignIn(by), OffsetDateTime::now_utc())],
            };
            let mut shown = store.organizations_of(&session).await.unwrap();
            shown.sort_by(|one, other| one.name.cmp(&other.name));
            let names: Vec<_> = shown.iter().map(|one| one.name.as_str()).collect();
            assert_eq!(names, expected);
        }
        let all = store.organizations().await.unwrap();
        let ids: Vec<_> = all.iter().map(|one| one.id).collect();
        assert_eq!(ids, [a.organization, b.organization]);
    }

    #[test]
    fn what_the_database_refuses_is_told_as_what_it_means() {
        for (error, failure) in [
            (
                Error::NotAllowed(NotAllowed::LastOwner),
                Failure::NotAllowed(NotAllowed::LastOwner),
            ),
            (Error::Unavailable, Failure::Unavailable),
            (Error::Busy, Failure::Busy),
            (Error::Interrupted, Failure::Interrupted),
            (Error::Reference, Failure::Gone),
            (Error::Taken(Taken::Name), Failure::NameTaken),
            (Error::Taken(Taken::GroupMember), Failure::AlreadyInGroup),
            (Error::Taken(Taken::Access), Failure::AlreadyHasAccess),
            (Error::Taken(Taken::MemberRole), Failure::Fault),
            (Error::Management(Failure::OnceGone), Failure::OnceGone),
        ] {
            assert_eq!(Failure::from(error), failure);
        }
    }
}
