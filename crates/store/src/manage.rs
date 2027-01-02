//! What the API reads and changes in an organization. Here are the transactions: which queries belong
//! together, and that each change is judged and written down in its own. The queries are beside the
//! others about the same table.

use hallkeep_core::{
    AccessId, Acting, Actor, AgentId, App, AppChange, AppId, ByName, Entry, EntryFilter, EntryId,
    Event, Failure, ForGood, Grant, GrantFilter, Group, GroupId, Holder, IdsMissing, Key, KeyId,
    Lacking, Listed, MOST_KEYS, MOST_KEYS_OF_AGENT, Made, Management, Member, MemberFilter,
    MemberKnown, MembershipId, Mention, Named, NewApp, NewGroup, NewKey, NotAllowed, ONCE_LASTS,
    OidcConnection, Once, OrganizationFailure, OrganizationId, Page, Permission, PlanFailure, Ref,
    Role, RoleId, Session, Sorted, Thing, Through, Whoami, Words,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::called::name_in;
use crate::error::{Error, Result, Taken};
use crate::scope::{InOrganization, System, Tx};
use crate::tokens::Ended;
use crate::{Store, access};

impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        Self::Management(failure)
    }
}

impl From<OrganizationFailure> for Error {
    fn from(failure: OrganizationFailure) -> Self {
        Failure::Organization(failure).into()
    }
}

impl From<PlanFailure> for Error {
    fn from(failure: PlanFailure) -> Self {
        Failure::Plan(failure).into()
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        match error {
            Error::Management(failure) => failure,
            Error::NotAllowed(why) => Self::NotAllowed(why),
            Error::Unavailable | Error::Full => Self::Unavailable,
            Error::Busy | Error::TooLong => Self::Busy,
            Error::Interrupted => Self::Interrupted,
            Error::Reference => Self::Gone,
            Error::Ended => Self::Organization(OrganizationFailure::Ended),
            Error::Invalid { rule } => Self::Invalid(rule),
            Error::Taken(Taken::Name) => Self::NameTaken,
            Error::Taken(Taken::GroupMember) => Self::AlreadyInGroup,
            Error::Taken(Taken::Access) => Self::AlreadyHasAccess,
            Error::Taken(Taken::TheirId) => Self::TheirIdTaken,
            // The API writes none of the rows that the others are about, and never asks who is connected.
            Error::Taken(_) | Error::Renamed | Error::Refused { .. } => Self::Fault,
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
pub(crate) fn rows_of<I>(page: &Page<I>) -> i64 {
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

/// The same of a list that is sorted by name, whose rows have what they are sorted by.
pub(crate) fn sorted<T>(
    rows: Vec<PgRow>,
    limit: u16,
    total: i64,
    read: impl Fn(&PgRow) -> Result<T>,
) -> Result<Sorted<T>> {
    let limit = usize::from(limit);
    let last = rows.get(..limit).and_then(<[_]>::last);
    let next = last.filter(|_| rows.len() > limit).map(|row| {
        Ok::<_, Error>(ByName {
            name: row.try_get("name_key")?,
            address: row.try_get("address_key")?,
            id: row.try_get("id")?,
        })
    });
    Ok(Sorted {
        next: next.transpose()?,
        items: rows.iter().take(limit).map(read).collect::<Result<_>>()?,
        total: total.unsigned_abs(),
    })
}

/// Says that whoever asks for a change may make it, judged in its own transaction, and that their
/// organization makes no other meanwhile. Only [`Store::change`] and [`Store::take_away`] give one.
pub struct Judged(Role);

/// The same from [`Store::take_away`] and from nothing else. So what asks for one cannot be made to wait
/// behind the changes of whoever is to be kept out, and the apps are told.
pub struct TakingAway(Judged);

impl TakingAway {
    /// The role that whoever takes it had when they were judged, in the transaction that holds the organization.
    pub(crate) fn role(&self) -> Role {
        self.0.role()
    }
}

/// The same for a plan, which takes something away or does not. It was said which when it was made.
pub(crate) enum ByPlan {
    Changing(Judged),
    Taking(TakingAway),
}

impl std::ops::Deref for ByPlan {
    type Target = Judged;

    fn deref(&self) -> &Judged {
        match self {
            Self::Changing(judged) => judged,
            Self::Taking(taking) => taking,
        }
    }
}

impl ByPlan {
    pub(crate) fn taking(&self) -> Option<&TakingAway> {
        match self {
            Self::Changing(_) => None,
            Self::Taking(taking) => Some(taking),
        }
    }
}

fn not_too_long<T>(found: Result<T>) -> Result<T> {
    match found {
        Err(Error::TooLong) => Err(Failure::TooMuchToRead.into()),
        found => found,
    }
}

impl Judged {
    /// The role they have now, which can be another than when their request came in.
    pub(crate) fn role(&self) -> Role {
        self.0
    }

    /// Whether the role they have now reaches as far as another.
    pub(crate) fn reaches(&self, role: Role) -> bool {
        self.0.reaches(role)
    }
}

impl std::ops::Deref for TakingAway {
    type Target = Judged;

    fn deref(&self) -> &Judged {
        &self.0
    }
}

#[cfg(test)]
impl TakingAway {
    /// For a test of what is done with one, without what comes before and after it.
    pub(crate) fn untold(role: Role) -> Self {
        Self(Judged(role))
    }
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

    pub(crate) async fn read<'a, T, W, F>(&self, by: &'a Acting, work: W) -> Result<T>
    where
        W: Fn(Tx<InOrganization>) -> F + 'a,
        F: Future<Output = Result<(Tx<InOrganization>, T)>>,
    {
        let (store, turn) = self.reader(by).await?;
        let found = store.in_organization(by.organization(), work).await;
        turn.done();
        not_too_long(found)
    }

    /// The same for what is judged from several statements, which all see the same moment.
    pub(crate) async fn read_one_moment<'a, T, W, F>(&self, by: &'a Acting, work: W) -> Result<T>
    where
        W: Fn(Tx<InOrganization>) -> F + 'a,
        F: Future<Output = Result<(Tx<InOrganization>, T)>>,
    {
        let (store, turn) = self.reader(by).await?;
        let found = store.at_one_moment(by.organization(), work).await;
        turn.done();
        not_too_long(found)
    }

    /// What belongs to finding out who calls, which waits for no list.
    pub(crate) async fn about_caller<'a, T, W, F>(&self, by: &'a Acting, work: W) -> Result<T>
    where
        W: Fn(Tx<InOrganization>) -> F + 'a,
        F: Future<Output = Result<(Tx<InOrganization>, T)>>,
    {
        let (id, caller) = match by.through() {
            Through::Session { session, .. } => (session.as_uuid(), None),
            _ => (by.organization().as_uuid(), Some(by.into())),
        };
        let (store, turn) = self.judge(id, caller).await?;
        let found = store.in_organization(by.organization(), work).await;
        turn.done();
        found
    }

    /// A change by someone who may make it when it is made. For what takes something away from someone
    /// there is [`Store::take_away`].
    pub(crate) async fn change<T, W, F>(
        &self,
        by: &Acting,
        permission: Permission,
        work: W,
    ) -> Result<T>
    where
        W: Fn(Tx<InOrganization>, Judged) -> F,
        F: Future<Output = Result<(Tx<InOrganization>, T)>>,
    {
        let (work, yes) = (&work, self.yes.as_deref());
        self.change_in(by.organization(), None, |mut tx| async move {
            let role = tx.may_with(yes, by, permission).await?;
            let (mut tx, done) = work(tx, Judged(role)).await?;
            tx.weigh().await?;
            Ok((tx, done))
        })
        .await
    }

    /// The same for ending a key, an agent, a membership or a role, for taking access, for turning an
    /// app off and for a new secret. It goes before every change that waits, because those can come from
    /// whoever is to be kept out.
    ///
    /// What lets people into apps is taken only by what ends the sign-ins that rest on it, and `work`
    /// shows that with an [`Ended`].
    pub(crate) async fn take_away<T, W, F>(
        &self,
        by: &Acting,
        permission: Permission,
        work: W,
    ) -> Result<T>
    where
        W: Fn(Tx<InOrganization>, TakingAway) -> F,
        F: Future<Output = Result<(Tx<InOrganization>, T, Ended)>>,
    {
        let (work, yes) = (&work, self.yes.as_deref());
        self.change_in(by.organization(), Some(by.into()), |mut tx| async move {
            let role = tx.may_with(yes, by, permission).await?;
            let (mut tx, done, _) = work(tx, TakingAway(Judged(role))).await?;
            tx.weigh().await?;
            Ok((tx, done))
        })
        .await
    }
}

impl Store {
    /// What a plan does, all at once. It goes behind whoever takes one thing away, and makes room for
    /// them. `permission` is what everyone needs who applies one, and each thing that it does is judged
    /// beside that.
    pub(crate) async fn do_plan<T, W, F>(
        &self,
        by: &Acting,
        permission: Permission,
        takes_away: bool,
        work: W,
    ) -> Result<T>
    where
        W: Fn(Tx<InOrganization>, ByPlan) -> F,
        F: Future<Output = Result<(Tx<InOrganization>, T, Ended)>>,
    {
        let (work, yes) = (&work, self.yes.as_deref());
        self.plan_in(by, takes_away, |mut tx| async move {
            let judged = Judged(tx.may_with(yes, by, permission).await?);
            let judged = if takes_away {
                ByPlan::Taking(TakingAway(judged))
            } else {
                ByPlan::Changing(judged)
            };
            let (mut tx, done, _) = work(tx, judged).await?;
            tx.weigh().await?;
            tx.write_entries().await?;
            Ok((tx, done))
        })
        .await
    }
}

impl Tx<InOrganization> {
    /// Notes that a request is about to create `id`. When it was sent before, this gives what it
    /// created then, and nothing is to be created. Of two at once, the second waits here.
    pub(crate) async fn once(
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

/// Changes of an app, for a request about that app and for a plan about many things. Each is judged and
/// written down here, so that neither way in can do what the other may not.
impl Tx<InOrganization> {
    pub(crate) async fn add_app(&mut self, by: &Acting, id: AppId, new: &NewApp) -> Result<App> {
        self.add_apps(by, &[(id, new)]).await?;
        self.app(&Ref::Id(id)).await
    }

    pub(crate) async fn add_apps(&mut self, by: &Acting, new: &[(AppId, &NewApp)]) -> Result<()> {
        self.create_apps(new).await?;
        for (id, new) in new {
            let app = Mention {
                id: *id,
                name: new.name.clone(),
                title: new.title.clone(),
            };
            self.record(by.actor(), &Event::AppAdded { app }).await?;
        }
        Ok(())
    }

    /// Turning it off is taking something away, and needs `taking`.
    pub(crate) async fn change_app(
        &mut self,
        taking: Option<&TakingAway>,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &AppChange,
        now: OffsetDateTime,
    ) -> Result<(App, Ended)> {
        let was = self.app_to_change(app, version).await?;
        if change.is_of_oidc() {
            of_oidc(&was)?;
        }
        let (becomes, changes) = was.changed(change);
        if changes.is_empty() {
            return Ok((was, Ended::no_access()));
        }
        if becomes
            .oidc()
            .is_some_and(|oidc| oidc.public && !oidc.pkce_required)
        {
            return Err(Failure::PublicNeedsPkce.into());
        }
        let off = was.enabled && !becomes.enabled;
        if off && taking.is_none() {
            return Err(Error::NotAllowed(NotAllowed::Permission));
        }
        if off {
            self.watch_apps(&[was.id]).await?;
        }
        self.save_app(&was, &becomes, now).await?;
        let becomes = App {
            version: was.version + 1,
            ..becomes
        };
        if was.enabled != becomes.enabled {
            // Whoever was given access elsewhere loses it as well, or has it again. What else was changed
            // is not told there.
            let switched = changes.iter().filter(|change| change.field == "enabled");
            let event = Event::AppChanged {
                app: app_named(&becomes),
                changes: switched.cloned().collect(),
            };
            let others = self.others_with_access(was.id, None).await?;
            let what: Vec<_> = others.map(|there| (there, event.clone())).collect();
            self.record_elsewhere(&what, becomes.enabled).await?;
        }
        let event = Event::AppChanged {
            app: app_named(&becomes),
            changes,
        };
        self.record(by.actor(), &event).await?;
        Ok((becomes, Ended::by_the_database()))
    }

    pub(crate) async fn remove_apps(
        &mut self,
        _: &TakingAway,
        by: &Acting,
        apps: &[Mention<AppId>],
        known: Option<&ForGood>,
    ) -> Result<Ended> {
        let ids = each(apps, |app| app.id);
        self.hold_saml_sign_ins(&ids).await?;
        // An organization that accepts an offer meanwhile is waited for, or it would not be told below. One
        // that comes later waits, and finds no offer.
        sqlx::query(
            "SELECT FROM apps WHERE organization_id = $1 AND id = ANY ($2) ORDER BY id FOR UPDATE",
        )
        .bind(self.organization())
        .bind(each(&ids, |id| id.as_uuid()))
        .execute(self.connection())
        .await?;
        // Whoever keeps what is known of an account holds the connection, and not the app.
        sqlx::query(
            "SELECT FROM provisioning WHERE organization_id = $1 AND app_id = ANY ($2)
            ORDER BY app_id FOR UPDATE",
        )
        .bind(self.organization())
        .bind(each(&ids, |id| id.as_uuid()))
        .execute(self.connection())
        .await?;
        // While nobody can get an id there or come in by SAML any more, and nothing more is known of an account.
        let mut for_good = self.lost_with(&ids).await?;
        if let Some(known) = known
            && let Some(goes) = for_good.values().find(|goes| goes.has_more_than(known))
            && !self.is_shown_first()
        {
            return Err(Failure::GoesForGood(*goes).into());
        }
        // Their people there lose them as well.
        let others = self.others_served(&ids).await?.into_iter();
        let closed = others.filter_map(|(id, there, organization)| {
            let app = apps.iter().find(|app| app.id == id)?.clone();
            Some((there, Event::AppClosedTo { app, organization }))
        });
        self.record_elsewhere(&closed.collect::<Vec<_>>(), false)
            .await?;
        let ended = self.delete_apps(&ids).await?;
        for app in apps {
            let event = Event::AppRemoved {
                app: app.clone(),
                for_good: for_good.remove(&app.id).unwrap_or_default(),
            };
            self.record(by.actor(), &event).await?;
        }
        Ok(ended)
    }

    pub(crate) async fn new_app_secret(
        &mut self,
        _: &TakingAway,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        secret: &[u8; 32],
        asked: &ForSecret<'_>,
    ) -> Result<(App, Option<IdsMissing>)> {
        let app = self.app_to_change(app, version).await?;
        if of_oidc(&app)?.public {
            return Err(Failure::AppIsPublic.into());
        }
        let missing = self.ids_for_a_secret(&app, asked).await?;
        self.set_app_secret(app.id, secret).await?;
        let event = Event::AppSecretMade {
            app: app_named(&app),
            without_ids: missing.is_some_and(IdsMissing::is_to_be_put_right),
        };
        self.record(by.actor(), &event).await?;
        Ok((self.app(&Ref::Id(app.id)).await?, missing))
    }
}

/// What decides on a secret beside the app that gets it.
pub(crate) struct ForSecret<'a> {
    pub without_ids: bool,
    /// Whoever can open the app once a plan is done. None by itself: whoever can now.
    pub after: Option<&'a [MembershipId]>,
    pub now: OffsetDateTime,
}

/// For what an app that uses SAML has nothing of.
pub(crate) fn of_oidc(app: &App) -> Result<&OidcConnection> {
    app.oidc().ok_or_else(|| Failure::AppUsesSaml.into())
}

/// One column of rows to write.
pub(crate) fn each<T, V>(rows: &[T], value: impl Fn(&T) -> V) -> Vec<V> {
    rows.iter().map(value).collect()
}

/// What was created before can have been removed since.
pub(crate) fn before<T>(found: Result<T>) -> Result<Made<T>> {
    match found {
        Err(Error::Management(Failure::NotFound(_))) => Err(Failure::OnceGone.into()),
        found => found.map(Made::Before),
    }
}

impl Management for Store {
    async fn organizations_of(&self, session: &Session) -> Result<Vec<Mention<OrganizationId>>> {
        let (store, turn) = self.judge(session.id.as_uuid(), None).await?;
        let found = store.as_person(session.person, |mut tx| async move {
            let mut organizations = tx.organizations().await?;
            organizations.retain(|one| session.tells_of(one.id));
            Ok((tx, organizations))
        });
        let found = found.await;
        turn.done();
        found
    }

    async fn whoami(&self, by: &Acting) -> Result<Whoami> {
        self.about_caller(by, |mut tx| async move {
            let mut whoami = tx.whoami(by.actor()).await?;
            if let Through::Key(key) = by.through() {
                whoami.apps = tx.key(key).await?.apps;
            }
            Ok((tx, whoami))
        })
        .await
    }

    async fn key_used(&self, by: &Acting, hash: [u8; 32], now: OffsetDateTime) -> Result<()> {
        self.about_caller(by, |mut tx| async move {
            tx.key_used(&hash, now).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn people(
        &self,
        by: &Acting,
        filter: &MemberFilter,
        page: &Page<ByName>,
    ) -> Result<Sorted<Member>> {
        self.read(by, |mut tx| async move {
            let people = tx.people(filter, page, None).await?;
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

    async fn lacking_names(&self, by: &Acting, app: AppId) -> Result<Option<Lacking>> {
        self.read(by, |mut tx| async move {
            let lacking = tx.lacking_names(app).await?;
            Ok((tx, lacking))
        })
        .await
    }

    async fn person_known(
        &self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> Result<MemberKnown> {
        self.read(by, |mut tx| async move {
            let known = tx.person_known(by, id, now).await?;
            Ok((tx, known))
        })
        .await
    }

    async fn groups(
        &self,
        by: &Acting,
        search: Option<&Words>,
        page: Page<GroupId>,
    ) -> Result<Listed<Group>> {
        self.read(by, |mut tx| async move {
            let groups = tx.groups(search, page).await?;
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
                group: group_named(&group),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, Made::Now(group)))
        })
        .await
    }

    async fn remove_group(&self, by: &Acting, group: &Ref<GroupId>) -> Result<Group> {
        self.take_away(by, Permission::ManageGroups, |mut tx, _| async move {
            let group = tx.group(group).await?;
            let ended = tx.remove_group(group.id).await?;
            let ended = ended.ok_or_else(|| missing(Thing::Group))?;
            let event = Event::GroupRemoved {
                group: group_named(&group),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, group, ended))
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
                group: group_named(&group),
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
        self.take_away(by, Permission::ManageGroups, |mut tx, _| async move {
            let group = tx.group(group).await?;
            let member = tx.person_now(person).await?;
            let ended = tx.remove_group_member(group.id, person).await?;
            let ended = ended.ok_or(Failure::NotInGroup)?;
            let event = Event::GroupMemberRemoved {
                group: group_named(&group),
                member,
            };
            tx.record(by.actor(), &event).await?;
            let person = tx.person_here(person).await?;
            Ok((tx, person, ended))
        })
        .await
    }

    async fn apps(
        &self,
        by: &Acting,
        search: Option<&Words>,
        saml_id: Option<&str>,
        page: Page<AppId>,
    ) -> Result<Listed<App>> {
        self.read(by, |mut tx| async move {
            let apps = tx.apps(search, saml_id, page).await?;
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

    async fn lost_with_app(&self, by: &Acting, app: AppId) -> Result<ForGood> {
        self.read(by, |mut tx| async move {
            let lost = tx.lost_with(&[app]).await?.remove(&app);
            Ok((tx, lost.unwrap_or_default()))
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
            let app = tx.add_app(by, id, new).await?;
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
        let work = |mut tx: Tx<InOrganization>, taking: Option<TakingAway>| async move {
            let is = tx.change_app(taking.as_ref(), by, app, version, change, now);
            let (is, ended) = is.await?;
            Ok((tx, is, ended))
        };
        let permission = Permission::ManageApps;
        if change.enabled == Some(false) {
            self.take_away(by, permission, |tx, taking| work(tx, Some(taking)))
                .await
        } else {
            self.change(by, permission, |tx, _| async {
                let (tx, is, _) = work(tx, None).await?;
                Ok((tx, is))
            })
            .await
        }
    }

    async fn remove_app_knowing(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        known: Option<&ForGood>,
    ) -> Result<App> {
        self.take_away(by, Permission::ManageApps, |mut tx, taking| async move {
            let app = tx.app_to_change(app, version).await?;
            let named = [app_named(&app)];
            let ended = tx.remove_apps(&taking, by, &named, known).await?;
            Ok((tx, app, ended))
        })
        .await
    }

    async fn new_app_secret(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        secret: [u8; 32],
        without_ids: bool,
        now: OffsetDateTime,
    ) -> Result<(App, Option<IdsMissing>)> {
        self.take_away(by, Permission::ManageApps, |mut tx, taking| async move {
            let asked = ForSecret {
                without_ids,
                after: None,
                now,
            };
            let made = tx.new_app_secret(&taking, by, app, version, &secret, &asked);
            let (app, missing) = made.await?;
            let missing = missing.filter(|_| !without_ids);
            Ok((tx, (app, missing), Ended::no_access()))
        })
        .await
    }

    async fn app_lacks_ids(
        &self,
        by: &Acting,
        app: AppId,
        now: OffsetDateTime,
    ) -> Result<Option<IdsMissing>> {
        self.read(by, |mut tx| async move {
            let ids = tx.ids_missing(app, None, now).await?;
            Ok((tx, ids.filter(|ids| ids.is_to_be_put_right())))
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
        role: Option<&Ref<RoleId>>,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<Grant>> {
        self.change(by, Permission::ManageAccess, |mut tx, _| async move {
            let id = AccessId::new();
            if let Some(id) = tx.once(by, once, id.as_uuid(), now).await? {
                let grant = tx.grant(AccessId::from_uuid(id)).await;
                return Ok((tx, before(grant)?));
            }
            let grant = tx.give(by, id, app, to, role).await?;
            Ok((tx, Made::Now(grant)))
        })
        .await
    }

    async fn remove_grant(&self, by: &Acting, id: AccessId) -> Result<Grant> {
        self.take_away(by, Permission::ManageAccess, |mut tx, _| async move {
            let grant = tx.grant(id).await?;
            let ended = tx.delete_grant(id).await?;
            let ended = ended.ok_or_else(|| missing(Thing::Access))?;
            let event = Event::AccessTaken {
                app: grant.app.clone(),
                from: grant.to.clone(),
                role: grant.role.clone(),
                by_app: None,
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, grant, ended))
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

    async fn key(&self, by: &Acting, id: KeyId) -> Result<Key> {
        self.read(by, |mut tx| async move {
            let key = tx.key(id).await?;
            Ok((tx, key))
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
            // As Postgres keeps it, so that the log and the row say the same.
            let mut expires_at = new.expires_at.truncate_to_microsecond();
            if let Through::Key(own) = by.through() {
                let end = tx.key(own).await?.expires_at;
                if expires_at > end && !new.may_end_sooner {
                    return Err(Failure::OutlivesOwnKey(end).into());
                }
                expires_at = expires_at.min(end);
            }
            let agent = Named {
                id: there.map_or_else(AgentId::new, |(id, _)| id),
                name: new.agent.clone(),
            };
            // Whoever is at the machine can always make one more, to end the others with.
            if by.through() != Through::Machine {
                let (all, of_agent) = tx.working_keys(agent.id, now).await?;
                if of_agent >= i64::from(MOST_KEYS_OF_AGENT) {
                    return Err(Failure::AgentHasTooManyKeys.into());
                }
                if all >= i64::from(MOST_KEYS) {
                    return Err(Failure::TooManyKeys.into());
                }
            }
            if there.is_none() {
                tx.create_agent(&agent, role).await?;
                let agent = agent.clone();
                let event = Event::AgentAdded {
                    agent,
                    role,
                    client_id: None,
                };
                tx.record(by.actor(), &event).await?;
            }
            let apps = match &new.apps {
                Some(named) => {
                    let mut apps = Vec::with_capacity(named.len());
                    for app in named {
                        apps.push(tx.own_app(app).await?);
                    }
                    Some(apps)
                }
                None => None,
            };
            tx.create_key(id, agent.id, by, new, apps.as_deref(), expires_at)
                .await?;
            let event = Event::KeyMade {
                agent,
                key: id,
                expires_at,
                role: Some(role),
                read_only: new.read_only,
                apps,
                client_id: None,
            };
            tx.record(by.actor(), &event).await?;
            let key = tx.key(id).await?;
            Ok((tx, Made::Now(key)))
        })
        .await
    }

    async fn end_key(&self, by: &Acting, id: KeyId, now: OffsetDateTime) -> Result<Key> {
        self.take_away(by, Permission::ManageAgents, |mut tx, own| async move {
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
            Ok((tx, key, Ended::no_access()))
        })
        .await
    }

    async fn key_role(&self, by: &Acting) -> Result<Option<Role>> {
        let Through::Key(key) = by.through() else {
            return Ok(None);
        };
        self.about_caller(by, |mut tx| async move {
            let (role, _) = tx.role_of_key(key).await?;
            Ok((tx, role))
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
            let mut entries = tx.entries(filter, page).await?;
            let tx = tx.names_in_entries(&mut entries.items).await?;
            Ok((tx, entries))
        })
        .await
    }

    async fn entry(&self, by: &Acting, id: EntryId) -> Result<Entry> {
        self.read(by, |mut tx| async move {
            let mut entry = [tx.entry(id).await?];
            let tx = tx.names_in_entries(&mut entry).await?;
            let [entry] = entry;
            Ok((tx, entry))
        })
        .await
    }
}

pub(crate) fn group_named(group: &Group) -> Mention<GroupId> {
    Mention {
        id: group.id,
        name: group.name.clone(),
        title: group.title.clone(),
    }
}

pub(crate) fn app_named(app: &App) -> Mention<AppId> {
    Mention {
        id: app.id,
        name: app.name.clone(),
        title: app.title.clone(),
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
        title: name_in(row, title)?,
    })
}

pub(crate) fn role_in(row: &PgRow, column: &str) -> Result<Role> {
    Ok(access::role(row.try_get(column)?)?)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use hallkeep_core::{
        Maker, Organizations, ProofRow, Proven, SecondStep, SessionId, Sessions, SignedInBy,
        decide_inside, decide_key,
    };
    use sqlx::{AssertSqlSafe, Executor, PgConnection};
    use time::Duration;
    use tokio::task::JoinSet;

    use super::*;
    use crate::changes::Walk;
    use crate::testing::{
        Fixture, Member as Person, Side, end_membership, keys_after_ending, nobodys_login, open,
        until,
    };

    const HASH: [u8; 32] = [0xcd; 32];
    const PAGE: Page<KeyId> = Page {
        after: None,
        limit: 50,
    };

    pub(crate) fn app() -> NewApp {
        NewApp {
            name: "notes".to_owned(),
            title: "Notes".to_owned(),
            secret: Some([1; 32]),
            pkce_required: true,
            redirect_addresses: vec!["https://wiki.example.com/callback".to_owned()],
            logout_addresses: Vec::new(),
            groups_in_id_token: false,
            profile_in_id_token: false,
            launch_address: Some("https://notes.example.com/".to_owned()),
            offline_access: false,
            outlasts_sign_out: false,
            tell_sign_out_address: None,
            needs_full_name: false,
            template: None,
        }
    }

    pub(crate) fn key(agent: &str, hash: [u8; 32]) -> NewKey {
        NewKey {
            agent: agent.to_owned(),
            role: Some(Role::Admin),
            read_only: false,
            apps: None,
            expires_at: OffsetDateTime::now_utc() + Duration::DAY,
            may_end_sooner: false,
            hash,
        }
    }

    /// Another copy of the program. In one, changes wait for each other before they are here.
    async fn another(fixture: &Fixture) -> Store {
        open(&fixture.database.url()).await
    }

    /// The agent `name`, with a key made for it now.
    pub(crate) async fn agent(
        store: &Store,
        side: &Side,
        name: &str,
        hash: [u8; 32],
    ) -> (Acting, KeyId) {
        key_by(store, &Acting::operator(side.organization), name, hash).await
    }

    /// The same by someone, or by another key.
    pub(crate) async fn key_by(
        store: &Store,
        by: &Acting,
        name: &str,
        hash: [u8; 32],
    ) -> (Acting, KeyId) {
        let now = OffsetDateTime::now_utc();
        let mut new = key(name, hash);
        new.may_end_sooner = true;
        let made = store.add_key(by, &new, None, now).await;
        let id = made.unwrap().into_inner().id;
        let agent = decide_key(store, hash, now).await.unwrap().unwrap();
        (agent, id)
    }

    pub(crate) async fn inside(store: &Store, side: &Side, person: &Person) -> Acting {
        let (now, session) = (OffsetDateTime::now_utc(), person.session);
        let by = decide_inside(store, person.person, side.organization, session, now).await;
        by.unwrap().unwrap()
    }

    fn titled(title: &str) -> AppChange {
        AppChange {
            title: Some(title.to_owned()),
            ..AppChange::default()
        }
    }

    /// Keeps a row from everyone else until the connection is closed or rolls back.
    async fn hold(fixture: &Fixture, row: String) -> PgConnection {
        let mut holder = fixture.database.superuser().await;
        let sql = format!("BEGIN; SELECT FROM {row} FOR UPDATE");
        holder.execute(AssertSqlSafe(sql)).await.unwrap();
        holder
    }

    fn enabled(enabled: bool) -> AppChange {
        AppChange {
            enabled: Some(enabled),
            ..AppChange::default()
        }
    }

    /// This part's share of the changes that [`crate::changes`] makes.
    pub(crate) async fn every_change(walk: &mut Walk<'_>) {
        let (store, by, side) = (walk.store, walk.by, walk.side);
        let now = OffsetDateTime::now_utc();
        let operator = Acting::operator(side.organization);
        let (app_ref, group) = (Ref::Id(side.app), Ref::Id(side.group));
        let (to, person) = (Holder::Group(group.clone()), side.member.membership);
        let of_group = GrantFilter {
            app: Some(side.app),
            group: Some(side.group),
            ..GrantFilter::default()
        };
        let first = Page {
            after: None,
            limit: 1,
        };
        let grants = store.grants(&operator, &of_group, first).await.unwrap();
        let access = grants.items[0].id;
        let one = store.keys(&operator, PAGE).await.unwrap().items[0].id;
        let new_group = NewGroup {
            name: "sales".to_owned(),
            title: "Sales".to_owned(),
            external_id: None,
        };
        let done = store.add_group(by, &new_group, None, now).await;
        walk.did("add_group", done).await;
        let done = store.add_app(by, &app(), None, now).await;
        walk.did("add_app", done).await;
        let done = store.add_key(by, &key("new", [2; 32]), None, now).await;
        walk.did("add_key", done).await;
        let change = titled("Other");
        let changed = store.change_app(by, &app_ref, None, &change, now);
        walk.did("change_app title", changed.await).await;
        let change = enabled(false);
        let off = store.change_app(by, &app_ref, None, &change, now);
        walk.did("change_app off", off.await).await;
        let change = enabled(true);
        let on = store.change_app(by, &app_ref, None, &change, now);
        walk.did("change_app on", on.await).await;
        let done = store
            .new_app_secret(by, &app_ref, None, [3; 32], false, now)
            .await;
        walk.did("new_app_secret", done).await;
        let done = store.remove_grant(by, access).await;
        walk.did("remove_grant", done).await;
        let done = store.grant(by, &app_ref, &to, None, None, now).await;
        walk.did("grant", done).await;
        let done = store.remove_from_group(by, &group, person).await;
        walk.did("remove_from_group", done).await;
        let done = store.add_to_group(by, &group, person).await;
        walk.did("add_to_group", done).await;
        let done = store.end_key(by, one, now).await;
        walk.did("end_key", done).await;
        let done = store.remove_group(by, &group).await;
        walk.did("remove_group", done).await;
        let done = store.remove_app(by, &app_ref, None).await;
        walk.did("remove_app_knowing", done).await;
    }

    /// Somebody else removed it meanwhile and added another one by the same name, with addresses of its
    /// own. Whoever read the first has never seen the second.
    #[tokio::test]
    async fn a_change_of_an_app_is_not_for_another_one_that_was_added_under_the_same_name() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let (now, notes) = (OffsetDateTime::now_utc(), Ref::Name("notes".to_owned()));
        let first = store.add_app(&by, &app(), None, now).await.unwrap();
        let read = Some(first.into_inner().version);
        store.remove_app(&by, &notes, read).await.unwrap();
        let second = store.add_app(&by, &app(), None, now).await.unwrap();
        let old = Error::from(Failure::VersionOld(second.into_inner().version));
        let change = titled("Other");
        let late = store.change_app(&by, &notes, read, &change, now).await;
        assert_eq!(late.err(), Some(old.clone()));
        let late = store
            .new_app_secret(&by, &notes, read, [3; 32], false, now)
            .await;
        assert_eq!(late.err(), Some(old.clone()));
        let late = store.remove_app(&by, &notes, read).await;
        assert_eq!(late.err(), Some(old));
    }

    /// An agent whose key was ended and a person who signed out, both let in just before.
    pub(crate) async fn two_who_ended(fixture: &Fixture) -> (Acting, Acting) {
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let (agent, id) = agent(store, a, "ops", HASH).await;
        let person = inside(store, a, &a.admin).await;
        let operator = Acting::operator(a.organization);
        store.end_key(&operator, id, now).await.unwrap();
        let (who, session) = (a.admin.person, a.admin.session);
        store.end_session(who, session, now).await.unwrap();
        (agent, person)
    }

    /// Whoever signs in to an app holds on to its row, and there is always someone.
    #[tokio::test]
    async fn an_app_is_turned_off_without_waiting_for_those_who_sign_in() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let mut signs_in = fixture.database.superuser().await;
        let hold = format!(
            "BEGIN; SELECT FROM apps WHERE id = '{}' FOR KEY SHARE",
            a.app
        );
        signs_in.execute(AssertSqlSafe(hold)).await.unwrap();
        let off = enabled(false);
        let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
        // Less than a lock is waited for.
        let store = fixture
            .store
            .with_patience(std::time::Duration::from_secs(2));
        let now = OffsetDateTime::now_utc();
        let turned_off = store.change_app(&by, &app, None, &off, now).await;
        assert!(!turned_off.unwrap().enabled);
    }

    /// The ways to lose what lets someone act.
    #[derive(Clone, Copy, Debug)]
    enum End {
        Key,
        Agent,
        Role,
        Membership,
        Disabled,
        SignedOut,
        /// Of whoever made the key that it is done with.
        MakersRole,
        MakersMembership,
        MakerDisabled,
    }

    /// A change is halfway when what lets its maker act ends. Whoever is told that it ended finds the
    /// change saved by then, or it never is. The fixture comes back to be dropped when all cases are done,
    /// see [`crate::testing::TestDatabase`].
    async fn ends_during_a_change(end: End) -> Fixture {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let (now, operator) = (OffsetDateTime::now_utc(), Acting::operator(a.organization));
        let (by_key, key) = agent(store, a, "ops", HASH).await;
        let by = match end {
            End::Key | End::Agent => by_key,
            End::MakersRole | End::MakersMembership | End::MakerDisabled => {
                let maker = inside(store, a, &a.admin).await;
                key_by(store, &maker, "next", [0xce; 32]).await.0
            }
            _ => inside(store, a, &a.admin).await,
        };
        let (admin, app) = (&a.admin, Ref::Id(a.app));
        let title = format!("SELECT title FROM apps WHERE id = '{}'", a.app);

        let mut holder = hold(&fixture, format!("apps WHERE id = '{}'", a.app)).await;
        let (change, other) = (titled("Other"), another(&fixture).await);
        let change = other.change_app(&by, &app, None, &change, now);
        let answered = AtomicBool::new(false);
        let ending = async {
            database.until_one_waits().await;
            let by_operator = &operator;
            match end {
                End::Key => store.end_key(&operator, key, now).await.map(drop),
                End::Agent => {
                    let sql = "UPDATE agents SET ended_at = now()";
                    database.run(sql).await;
                    Ok(())
                }
                End::Role | End::MakersRole => {
                    let may = Permission::ManagePeople;
                    let take = store.take_away(&operator, may, |mut tx, taking| async move {
                        tx.take_role(&taking, by_operator, admin.membership, Role::Admin)
                            .await?;
                        Ok((tx, (), Ended::no_access()))
                    });
                    take.await
                }
                End::Membership | End::MakersMembership => {
                    end_membership(store, &operator, admin.membership).await
                }
                End::Disabled | End::MakerDisabled => {
                    let id = admin.person.as_uuid();
                    let sql = format!("UPDATE people SET disabled_at = now() WHERE id = '{id}'");
                    database.run(sql).await;
                    Ok(())
                }
                End::SignedOut => store.end_session(admin.person, admin.session, now).await,
            }
            .unwrap();
            let when_told = database.value(title.clone()).await;
            answered.store(true, Ordering::SeqCst);
            when_told
        };
        let release = async {
            // Only when the end waits for the change as well, or was answered while that still waits.
            let is_answered = || answered.load(Ordering::SeqCst);
            database.until_waiting(2, is_answered).await;
            holder.execute("ROLLBACK").await.unwrap();
        };
        let (_, when_told, ()) = tokio::join!(change, ending, release);
        assert_eq!(database.value(title).await, when_told, "{end:?}");
        let change = titled("Late");
        let late = store.change_app(&by, &app, None, &change, now).await;
        let refused = Err(Error::NotAllowed(NotAllowed::Permission));
        assert_eq!(late.map(drop), refused, "{end:?}");
        fixture
    }

    #[tokio::test]
    async fn nothing_is_saved_by_someone_after_the_answer_that_they_ended() {
        let _until_all_are_done = tokio::join!(
            ends_during_a_change(End::Key),
            ends_during_a_change(End::Agent),
            ends_during_a_change(End::Role),
            ends_during_a_change(End::Membership),
            ends_during_a_change(End::Disabled),
            ends_during_a_change(End::SignedOut),
            ends_during_a_change(End::MakersRole),
            ends_during_a_change(End::MakersMembership),
            ends_during_a_change(End::MakerDisabled),
        );
    }

    /// Refusal R19. A key goes back to a person through every key between, and whoever comes back does
    /// not find the keys they made before they left.
    #[tokio::test]
    async fn a_key_goes_back_to_a_person_and_stays_shut_when_they_come_back() {
        let fixture = Fixture::create().await;
        fixture.agents_need_no_approval().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        let judged = async |hash| {
            let now = OffsetDateTime::now_utc();
            let judged = decide_key(store, hash, now).await.unwrap();
            judged.map(|by| by.role()).map_err(|refused| refused.code())
        };
        let maker = inside(store, a, &a.admin).await;
        let (first, _) = key_by(store, &maker, "first", [1; 32]).await;
        let (second, middle) = key_by(store, &first, "second", [2; 32]).await;
        let (_, last) = key_by(store, &second, "third", [3; 32]).await;
        // One between has ended, and the next goes on, as when an agent changes its own.
        let now = OffsetDateTime::now_utc();
        store.end_key(&operator, middle, now).await.unwrap();
        assert_eq!(judged([2; 32]).await, Err("key_ended"));
        assert_eq!(judged([3; 32]).await, Ok(Role::Admin));

        let lost = keys_after_ending(store, &operator, a.admin.membership).await;
        let lost: Vec<_> = lost.unwrap().into_iter().map(|key| key.id).collect();
        assert_eq!(lost.len(), 2, "one had ended before");
        assert!(lost.contains(&last) && !lost.contains(&middle));
        let back = store.joining(a.organization, a.admin.person, |mut tx| async move {
            let sql = "UPDATE memberships SET ended_at = NULL WHERE organization_id = $1 AND person_id = $2";
            sqlx::query(sql)
                .bind(a.organization.as_uuid())
                .bind(a.admin.person.as_uuid())
                .execute(tx.connection())
                .await?;
            Ok((tx, ()))
        });
        back.await.unwrap();
        let again = store.give_role(&operator, a.admin.membership, Role::Admin);
        again.await.unwrap();
        for hash in [[1; 32], [3; 32]] {
            assert_eq!(judged(hash).await, Err("key_maker_gone"));
        }
        // What they make from now on does what they may, and only that is told when they lose it.
        fixture.database.run("DELETE FROM sessions").await;
        let start = store.start_session(a.admin.person, SignedInBy::Passkey, [9; 32], now);
        let session = start.await.unwrap().unwrap();
        let maker = decide_inside(store, a.admin.person, a.organization, session, now).await;
        let (_, new) = key_by(store, &maker.unwrap().unwrap(), "fourth", [4; 32]).await;
        assert_eq!(judged([4; 32]).await, Ok(Role::Admin));
        let taken = store.take_role(&operator, a.admin.membership, Role::Admin);
        let (_, lost) = taken.await.unwrap();
        let lost: Vec<_> = lost.into_iter().map(|key| (key.id, key.role)).collect();
        assert_eq!(lost, [(new, Some(Role::Member))]);

        // An agent that ended makes nothing go on either.
        let (chief, _) = agent(store, a, "chief", [5; 32]).await;
        let _ = key_by(store, &chief, "under", [6; 32]).await;
        assert_eq!(judged([6; 32]).await, Ok(Role::Admin));
        let sql = "UPDATE agents SET ended_at = now() WHERE name = 'chief'";
        fixture.database.run(sql).await;
        assert_eq!(judged([6; 32]).await, Err("key_maker_gone"));
    }

    #[tokio::test]
    async fn a_key_or_session_that_expires_while_its_change_waits_changes_nothing() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (agent, _) = agent(store, a, "ops", HASH).await;
        let person = inside(store, a, &a.admin).await;
        let soon = "SET expires_at = now() + interval '1 second'";
        let sql = format!(
            "SET session_replication_role = replica; UPDATE keys {soon}; UPDATE sessions {soon}"
        );
        fixture.database.run(sql).await;
        let mut holder = hold(&fixture, "organizations".to_owned()).await;
        let (now, app, change) = (OffsetDateTime::now_utc(), Ref::Id(a.app), titled("Other"));
        let release = async {
            tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
            holder.execute("ROLLBACK").await.unwrap();
        };
        let other = another(&fixture).await;
        let (by_agent, by_person, ()) = tokio::join!(
            store.change_app(&agent, &app, None, &change, now),
            other.change_app(&person, &app, None, &change, now),
            release
        );
        for done in [by_agent, by_person] {
            let refused = Err(Error::NotAllowed(NotAllowed::Permission));
            assert_eq!(done.map(drop), refused);
        }
    }

    /// Two keys that end each other, one that ends itself, and people who change something, prove
    /// something more, sign out and leave, all at once. Nobody stands in another's way for good.
    #[tokio::test]
    async fn changes_and_ends_at_once_never_lock_each_other_out() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let now = OffsetDateTime::now_utc();
        let admin = inside(store, a, &a.admin).await;
        // Three copies, or the changes would never meet. They wait for as long as a slow machine takes for
        // all of it: this is about whoever would wait for good.
        let copies = [
            store.clone(),
            another(&fixture).await,
            another(&fixture).await,
        ]
        .map(|copy| copy.with_patience(std::time::Duration::from_secs(60)));
        let store = &copies[0];
        // Whoever takes something away goes first, and a change that hangs meanwhile gives way to them. On a
        // slow machine they all do.
        let gave_way = |error: &Error| matches!(error, Error::Unavailable | Error::TooLong);
        let operator = Acting::operator(a.organization);
        let new_agent = async |name: String, hash| loop {
            let made = store.add_key(&operator, &key(&name, hash), None, now).await;
            if !made.as_ref().is_err_and(gave_way) {
                let id = made.unwrap().into_inner().id;
                break (decide_key(store, hash, now).await.unwrap().unwrap(), id);
            }
        };
        let mut in_turn = copies.iter().cycle();
        let mut tasks = JoinSet::new();
        for round in 0..3_u8 {
            let of = move |which: u8| [round * 10 + which + 1; 32];
            let (one, one_id) = new_agent(format!("one-{round}"), of(0)).await;
            let (two, two_id) = new_agent(format!("two-{round}"), of(1)).await;
            for (by, id) in [
                (one.clone(), two_id),
                (two.clone(), one_id),
                (two.clone(), two_id),
            ] {
                let store = in_turn.next().unwrap().clone();
                tasks.spawn(async move { store.end_key(&by, id, now).await.map(drop) });
            }
            for by in [one, two, admin.clone()] {
                let (store, app) = (in_turn.next().unwrap().clone(), Ref::Id(a.app));
                let change = titled(&format!("Title {round}"));
                tasks.spawn(async move {
                    let done = store.change_app(&by, &app, None, &change, now).await;
                    done.map(drop).or_else(
                        |error| {
                            if gave_way(&error) { Ok(()) } else { Err(error) }
                        },
                    )
                });
            }
            let (person, session) = (a.admin.person, a.admin.session);
            let store = store.clone();
            tasks.spawn(async move {
                let totp = Proven::SecondStep(SecondStep::Totp);
                let step_up = store.step_up(person, session, totp, of(2), now);
                step_up.await.map(drop)
            });
        }
        let (person, session) = (a.admin.person, a.admin.session);
        let ending = store.clone();
        tasks.spawn(async move { ending.end_session(person, session, now).await });
        for (organization, membership) in [
            (a.organization, a.shared.membership),
            (b.organization, b.shared.membership),
        ] {
            let store = store.clone();
            tasks.spawn(async move {
                let operator = Acting::operator(organization);
                end_membership(&store, &operator, membership).await
            });
        }
        assert_eq!(tasks.len(), 24);
        for done in tasks.join_all().await {
            let refused = Err(Error::NotAllowed(NotAllowed::Permission));
            assert!(done == Ok(()) || done == refused, "{done:?}");
        }
        // Of two keys that end each other, one was first.
        let left = "SELECT count(*) <= 3 FROM keys k JOIN agents a ON a.id = k.agent_id
            WHERE k.ended_at IS NULL AND a.name ~ '^(one|two)-'";
        assert_eq!(fixture.database.value(left).await, "true");

        // Postgres counts them when a connection ends.
        for copy in &copies {
            let lanes = [&copy.judging, &copy.reading, &copy.changing].map(|lane| &lane.pool);
            for pool in lanes.into_iter().chain([&copy.pool]) {
                pool.close().await;
            }
        }
        let open = "SELECT count(*) FROM pg_stat_activity
            WHERE datname = current_database() AND pid <> pg_backend_pid()";
        let own = fixture.database.pool().size();
        until("the connections are gone", async || {
            fixture.database.value(open).await.parse::<u32>().unwrap() <= own
        })
        .await;
        let deadlocks = "SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()";
        assert_eq!(fixture.database.value(deadlocks).await, "0");
    }

    #[tokio::test]
    async fn a_key_makes_none_that_outlives_it_and_says_who_made_it() {
        let fixture = Fixture::create().await;
        fixture.agents_need_no_approval().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let (by_key, own) = agent(store, a, "ops", HASH).await;
        let person = inside(store, a, &a.admin).await;
        let first = store.keys(&person, PAGE).await.unwrap().items;
        let own = first.into_iter().find(|key| key.id == own).unwrap();
        assert_eq!(own.made_by, Maker::Operator);

        let later = |by: Duration| own.expires_at + by;
        let made = async |by: &Acting, hash: u8, expires_at, may_end_sooner| {
            let new = NewKey {
                expires_at,
                may_end_sooner,
                ..key("other", [hash; 32])
            };
            let made = store.add_key(by, &new, None, now).await;
            let made = made.map(Made::into_inner);
            made.map(|key| (key.expires_at, key.made_by))
        };
        let agent = Maker::Agent(own.agent.clone());
        let refused = Err(Failure::OutlivesOwnKey(own.expires_at).into());
        let past = later(Duration::MICROSECOND);
        assert_eq!(made(&by_key, 1, past, false).await, refused);
        let shorter = later(-Duration::MICROSECOND);
        for (hash, asked, may_end_sooner, got) in [
            (2, own.expires_at, false, own.expires_at),
            (3, past, true, own.expires_at),
            (4, shorter + Duration::nanoseconds(900), true, shorter),
        ] {
            let made = made(&by_key, hash, asked, may_end_sooner).await;
            assert_eq!(made, Ok((got, agent.clone())));
        }
        // A person's session is no such bound, and neither is the machine itself.
        let admin = Maker::Person(Named {
            id: a.admin.membership,
            name: "admin".to_owned(),
        });
        let far = later(Duration::weeks(9));
        assert_eq!(made(&person, 5, far, false).await, Ok((far, admin)));
        let operator = Acting::operator(a.organization);
        let made = made(&operator, 6, far, false).await;
        assert_eq!(made, Ok((far, Maker::Operator)));
        // The log says when the key really ends.
        let log = "SELECT count(*) FROM audit_log l JOIN keys k ON l.details ->> 'key' = k.id::text
            WHERE l.kind = 'key_made' AND (l.details ->> 'expires_at')::timestamptz <> k.expires_at";
        assert_eq!(fixture.database.value(log).await, "0");
    }

    /// Otherwise whoever makes keys without end has more and more of what Hallkeep can do.
    #[tokio::test]
    async fn only_so_many_keys_work_at_once() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let now = OffsetDateTime::now_utc();
        let by = inside(store, a, &a.admin).await;
        let mut last = 0_u64;
        let mut make = async |by: &Acting, agent: &str| {
            last += 1;
            let mut hash = [0xee; 32];
            hash[..8].copy_from_slice(&last.to_be_bytes());
            let made = store.add_key(by, &key(agent, hash), None, now).await;
            made.map(|made| match made {
                Made::Now(key) | Made::Before(key) => key.id,
            })
        };
        let first = make(&by, "deploy").await.unwrap();
        for _ in 1..MOST_KEYS_OF_AGENT {
            assert!(make(&by, "deploy").await.is_ok());
        }
        let refused = Err(Failure::AgentHasTooManyKeys.into());
        assert_eq!(make(&by, "deploy").await, refused);
        assert!(make(&by, "other").await.is_ok());
        assert!(store.end_key(&by, first, now).await.is_ok());
        assert!(make(&by, "deploy").await.is_ok());

        // One place is left, however many have ended or expired.
        let fill = format!(
            "WITH others AS (INSERT INTO agents (id, organization_id, name, role_id)
                SELECT gen_random_uuid(), organization_id, 'more', id FROM roles
                WHERE organization_id = '{}' AND app_id IS NULL AND key = 'auditor'
                RETURNING id, organization_id)
            INSERT INTO keys (id, organization_id, agent_id, hash, expires_at, ended_at)
            SELECT gen_random_uuid(), o.organization_id, o.id, sha256(n::text::bytea),
                now() + CASE WHEN n % 3 = 1 THEN '-1 hour' ELSE '1 hour' END::interval,
                CASE WHEN n % 3 = 2 THEN now() END
            FROM others o, generate_series(1, 3 * ({MOST_KEYS} - 1 - (SELECT count(*) FROM keys
                WHERE organization_id = '{}' AND ended_at IS NULL AND expires_at > now()))) n",
            a.organization, a.organization
        );
        fixture.database.run(fill).await;
        let last_one = make(&by, "last").await.unwrap();
        let refused = Err(Failure::TooManyKeys.into());
        assert_eq!(make(&by, "last").await, refused);
        // Whoever is at the machine gets in all the same, and so does another organization.
        assert!(
            make(&Acting::operator(a.organization), "rescue")
                .await
                .is_ok()
        );
        assert!(
            make(&inside(store, b, &b.admin).await, "deploy")
                .await
                .is_ok()
        );
        assert_eq!(make(&by, "last").await, refused);
        assert!(store.end_key(&by, last_one, now).await.is_ok());
        assert_eq!(make(&by, "last").await, refused);
        let rescue = "UPDATE keys k SET ended_at = now() FROM agents a
            WHERE a.id = k.agent_id AND a.name = 'rescue'";
        fixture.database.run(rescue).await;
        assert!(make(&by, "last").await.is_ok());
    }

    /// The session was replaced at the moment the change was to be saved: it goes on with the new one.
    #[tokio::test]
    async fn a_change_is_saved_while_whoever_makes_it_proves_something_more() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let (person, old) = (a.admin.person.as_uuid(), a.admin.session.as_uuid());
        // What `step_up` does, up to the end.
        let mut step_up = hold(&fixture, format!("people WHERE id = '{person}'")).await;
        let replace = format!(
            "INSERT INTO sessions (id, person_id, cookie_hash, expires_at, replaces)
            SELECT gen_random_uuid(), person_id, pg_catalog.sha256('new'), expires_at, id
            FROM sessions WHERE id = '{old}';
            UPDATE sessions SET revoked_at = now() WHERE id = '{old}'"
        );
        step_up.execute(AssertSqlSafe(replace)).await.unwrap();
        let (app, change) = (Ref::Id(a.app), titled("Other"));
        let changed = store.change_app(&by, &app, None, &change, OffsetDateTime::now_utc());
        let saved = async {
            fixture.database.until_one_waits().await;
            step_up.execute("COMMIT").await.unwrap();
        };
        let (changed, ()) = tokio::join!(changed, saved);
        assert_eq!(changed.map(drop), Ok(()));
    }

    /// A change that is made with the key holds it, and may hang.
    #[tokio::test]
    async fn that_a_key_was_used_is_noted_without_waiting() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, id) = agent(store, a, "ops", HASH).await;
        let used = format!("SELECT last_used_at IS NOT NULL FROM keys WHERE id = '{id}'");
        let mut holder = hold(&fixture, format!("keys WHERE id = '{id}'")).await;
        let started = std::time::Instant::now();
        let now = OffsetDateTime::now_utc();
        assert_eq!(store.key_used(&by, HASH, now).await, Ok(()));
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(fixture.database.value(&*used).await, "false");
        holder.execute("ROLLBACK").await.unwrap();
        assert_eq!(store.key_used(&by, HASH, now).await, Ok(()));
        assert_eq!(fixture.database.value(&*used).await, "true");
    }

    /// The database stops, and who asked is told what to ask for in place of it.
    #[tokio::test]
    async fn a_list_that_takes_too_long_is_given_up_on() {
        let fixture = Fixture::create().await;
        let by = Acting::operator(fixture.a.organization);
        let started = std::time::Instant::now();
        let slow = fixture.store.read(&by, |mut tx| async move {
            sqlx::query("SELECT pg_sleep(20)")
                .execute(tx.connection())
                .await?;
            Ok((tx, ()))
        });
        assert_eq!(slow.await, Err(Failure::TooMuchToRead.into()));
        let took = started.elapsed();
        assert!(took >= std::time::Duration::from_millis(900));
        assert!(took < std::time::Duration::from_secs(5));
    }

    #[tokio::test]
    async fn a_session_shows_only_the_organizations_it_says_something_of() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        for (by, expected) in [
            (SignedInBy::Passkey, vec!["org-a", "org-b"]),
            (SignedInBy::OutsideLogin(a.outside), vec!["org-a"]),
            (SignedInBy::OutsideLogin(b.outside), vec!["org-b"]),
            (SignedInBy::OutsideLogin(nobodys_login()), vec![]),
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

#[cfg(test)]
mod lacking {
    use hallkeep_core::Organizations;
    use time::OffsetDateTime;

    use super::*;
    use crate::testing::Fixture;

    fn app() -> NewApp {
        NewApp {
            name: "crm".to_owned(),
            title: "CRM".to_owned(),
            secret: Some([7; 32]),
            pkce_required: true,
            redirect_addresses: vec!["https://crm.example.com/back".to_owned()],
            logout_addresses: Vec::new(),
            groups_in_id_token: false,
            profile_in_id_token: false,
            launch_address: None,
            offline_access: false,
            outlasts_sign_out: false,
            tell_sign_out_address: None,
            needs_full_name: true,
            template: None,
        }
    }

    /// Who lacks a first or a last name is told of this organization's own people who were given access,
    /// and of nobody else: neither the owner of an app hears of those who come from elsewhere, nor they
    /// of the owner's.
    #[tokio::test]
    async fn only_your_own_who_lack_a_name_are_named() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let now = OffsetDateTime::now_utc();
        let (by_a, by_b) = (
            Acting::operator(a.organization),
            Acting::operator(b.organization),
        );
        let added = store.add_app(&by_a, &app(), None, now).await.unwrap();
        let made = added.into_inner().id;
        let lacking = async |by: &Acting| {
            let lacking = store.lacking_names(by, made).await.unwrap();
            lacking.map(|lacking| {
                let first: Vec<_> = lacking.first.iter().map(|one| one.id).collect();
                (lacking.total, first)
            })
        };
        // Nobody was given access, so nobody is missing anything.
        assert_eq!(lacking(&by_a).await, None);
        let crm = Ref::Id(made);
        let offered = store.offer_app(&by_a, &crm, b.organization, None, now);
        let offered = offered.await.unwrap().into_inner();
        store.accept_offer(&by_b, offered.id).await.unwrap();
        for (by, person) in [(&by_a, a.member.membership), (&by_b, b.member.membership)] {
            let to = Holder::Person(person);
            let given = store.grant(by, &crm, &to, None, None, now);
            given.await.unwrap();
        }
        let name = async |given: &str, family: &str| {
            fixture
                .database
                .run(format!(
                    "UPDATE memberships SET given_name = {given}, family_name = {family}
                    WHERE id = '{}'",
                    a.member.membership
                ))
                .await;
        };
        let theirs = Some((1, vec![a.member.membership]));
        assert_eq!(lacking(&by_a).await, theirs);
        assert_eq!(lacking(&by_b).await, Some((1, vec![b.member.membership])));
        // One of the two is not enough.
        name("'Ada'", "NULL").await;
        assert_eq!(lacking(&by_a).await, theirs);
        name("NULL", "'Lovelace'").await;
        assert_eq!(lacking(&by_a).await, theirs);
        name("'Ada'", "'Lovelace'").await;
        assert_eq!(lacking(&by_a).await, None);
        assert_eq!(lacking(&by_b).await, Some((1, vec![b.member.membership])));
        // Whoever has left is not asked for one.
        name("NULL", "NULL").await;
        let end = format!(
            "UPDATE memberships SET ended_at = now() WHERE id = '{}'",
            a.member.membership
        );
        fixture.database.run(end).await;
        assert_eq!(lacking(&by_a).await, None);
        // Whoever has it through a group counts as well, and of another organization's group nobody does.
        let to = Holder::Group(Ref::Id(a.group));
        let given = store.grant(&by_a, &crm, &to, None, None, now);
        given.await.unwrap();
        assert_eq!(lacking(&by_a).await, Some((1, vec![a.shared.membership])));
        assert_eq!(lacking(&by_b).await, Some((1, vec![b.member.membership])));
        // An app that needs neither names nobody.
        fixture
            .database
            .run("UPDATE apps SET needs_full_name = false")
            .await;
        assert_eq!(lacking(&by_b).await, None);
    }
}
