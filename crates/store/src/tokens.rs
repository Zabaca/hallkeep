//! Refresh tokens, and the ends of sign-ins to apps (ticket 11).

use std::collections::HashMap;

use hallkeep_core::{
    ASKED_TWICE_WITHIN, AccessId, AppId, AppSessionId, AppSignIn, CodeOf, Event, GroupId,
    MembershipId, Mention, OrganizationId, PersonId, Place, RefreshRow, Refreshed, RoleId,
    SALT_KEPT_FOR, Tokens,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::name_in;
use crate::error::{Error, Result};
use crate::manage::each;
use crate::oidc::{code_of, sign_in};
use crate::scope::{AsPerson, InOrganization, System, Tx};
use crate::turns::Caller;

/// What a refresh token is that could not be used, of a sign-in that is not over.
enum Spent {
    /// It was used a moment ago, and the one that took its place, made with this salt, was not.
    JustNow([u8; 32]),
    Used,
    Expired,
}

impl Tokens for Store {
    async fn give_refresh_token(
        &self,
        sign_in: &AppSignIn,
        hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<bool> {
        let given = self.as_person(sign_in.of.person, |mut tx| async move {
            // It comes first, as for whoever ends the sign-in.
            if tx.hold_app_session(sign_in.app_session).await? {
                return Ok((tx, false));
            }
            tx.add_refresh_token(sign_in, &hash, now).await?;
            Ok((tx, true))
        });
        match given.await {
            Err(Error::Reference) => Ok(false),
            given => given,
        }
    }

    async fn refresh(
        &self,
        app: AppId,
        owner: OrganizationId,
        hash: [u8; 32],
        next: impl Fn(&[u8; 32]) -> [u8; 32] + Send + Sync,
        salt: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Refreshed> {
        // Anyone can make one up in the name of an app that has no secret, and whoever had one can send
        // it again without end: as with a code.
        let Some(row) = self.refresh_token(hash).await? else {
            return Ok(Refreshed::Unknown);
        };
        let app_session = Caller::SignedIn(row.app_session.as_uuid());
        let (store, turn) = self.for_person(row.of.person, app_session).await?;
        // An app that lost the answer has all of its time to ask again, however long this waited. It is in
        // time if it asks by then, however long that waits.
        let used_at = now + turn.waited();
        let next = &next;
        let refresh = || {
            store.system(System::FindToken, |mut tx| async move {
                let row = tx.find_refresh_tokens(&[hash]).await?.pop();
                // As with a code: without a token there is no person either, and none has the id zero.
                let of = row.as_ref().map(code_of).transpose()?;
                let person = of.map_or(PersonId::from_uuid(Uuid::nil()), |of| of.person);
                let mut tx = tx.as_person(person).await?;
                let (Some(row), Some(of)) = (row, of) else {
                    return Ok((tx, Refreshed::Unknown));
                };
                if AppId::from_uuid(row.try_get("app_id")?) != app {
                    return Ok((tx, Refreshed::OfAnotherApp(of)));
                }
                let app_session = AppSessionId::from_uuid(row.try_get("app_session_id")?);
                // First, so that whoever ends the sign-in, for whatever reason, does not wait for this
                // while this waits for them.
                if tx.hold_app_session(app_session).await? {
                    return Ok((tx, Refreshed::Over(of)));
                }
                let profile = tx.profile(owner, Some(app), Some(of.organization)).await?;
                let sign_in = sign_in(&row, of, app_session, profile)?;
                let refreshed = if tx.use_refresh_token(&hash, &salt, used_at).await? {
                    tx.forget_salt_before(app_session, &hash).await?;
                    tx.add_refresh_token(&sign_in, &next(&salt), used_at)
                        .await?;
                    tx.id_token_told(&sign_in).await?;
                    Refreshed::Given(Box::new(sign_in), salt)
                } else {
                    match tx.why_spent(&hash, next, now).await? {
                        Spent::JustNow(old) => {
                            tx.id_token_told(&sign_in).await?;
                            Refreshed::Given(Box::new(sign_in), old)
                        }
                        Spent::Expired => Refreshed::Expired(of),
                        Spent::Used if tx.end_app_session(app_session, now).await? => {
                            Refreshed::Replayed(of)
                        }
                        Spent::Used => Refreshed::Over(of),
                    }
                };
                Ok((tx, refreshed))
            })
        };
        let refreshed = match refresh().await {
            // What the sign-in rests on was taken in that moment. Now it is seen to be over.
            Err(Error::Reference) => refresh().await,
            refreshed => refreshed,
        };
        turn.done();
        refreshed
    }

    async fn forget_salts(&self, now: OffsetDateTime) -> Result<u64> {
        self.system(System::Upkeep, |mut tx| async move {
            let forgotten = sqlx::query(
                "UPDATE refresh_tokens SET salt = NULL WHERE hash = ANY (ARRAY(
                    SELECT hash FROM refresh_tokens WHERE salt IS NOT NULL AND used_at <= $1
                    ORDER BY used_at LIMIT 10000 FOR NO KEY UPDATE SKIP LOCKED))",
            )
            .bind(now - SALT_KEPT_FOR)
            .execute(tx.connection())
            .await?;
            let of_agents = tx.forget_salts_of_agents(now - SALT_KEPT_FOR).await?;
            Ok((tx, forgotten.rows_affected() + of_agents))
        })
        .await
    }

    async fn sign_out_of_app(
        &self,
        person: PersonId,
        app_session: AppSessionId,
        now: OffsetDateTime,
    ) -> Result<bool> {
        // An app can give the same token back without end.
        let caller = Caller::SignedIn(app_session.as_uuid());
        let (store, turn) = self.for_person(person, caller).await?;
        let ended = store.as_person(person, |mut tx| async move {
            let row = sqlx::query(
                "SELECT s.organization_id, s.membership_id, s.sid, a.id, a.name::text, a.title::text
                FROM app_sessions s LEFT JOIN apps a ON a.id = s.app_id
                WHERE s.person_id = $1 AND s.id = $2",
            )
            .bind(tx.person())
            .bind(app_session.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let ended = tx.end_app_session(app_session, now).await?;
            let Some(row) = row.filter(|_| ended) else {
                return Ok((tx, ended));
            };
            let place = Place {
                organization: OrganizationId::from_uuid(row.try_get("organization_id")?),
                membership: MembershipId::from_uuid(row.try_get("membership_id")?),
            };
            // It is hidden from them when their membership or its access ended, and the sign-in with it.
            if let Some(id) = row.try_get("id")? {
                let app = Mention {
                    id: AppId::from_uuid(id),
                    name: row.try_get("name")?,
                    title: name_in(&row, "title")?,
                };
                let sign_in = row.try_get("sid")?;
                let event = Event::AppSignedOut { app, sign_in };
                tx.record(Some(place), None, &event).await?;
            }
            Ok((tx, true))
        });
        let ended = ended.await;
        turn.done();
        ended
    }

    async fn refresh_token(&self, hash: [u8; 32]) -> Result<Option<RefreshRow>> {
        self.together(
            |store| &store.pages.refresh_tokens,
            hash,
            Self::refresh_rows,
        )
        .await
    }
}

impl Store {
    async fn refresh_rows(self, hashes: Vec<[u8; 32]>) -> Result<HashMap<[u8; 32], RefreshRow>> {
        let hashes = &hashes;
        self.system(System::FindToken, |mut tx| async move {
            let rows = tx.find_refresh_tokens(hashes).await?;
            let rows = rows
                .iter()
                .map(|row| Ok((row.try_get("hash")?, refresh_row(row)?)));
            let rows = rows.collect::<Result<_, sqlx::Error>>()?;
            Ok((tx, rows))
        })
        .await
    }
}

fn refresh_row(row: &PgRow) -> Result<RefreshRow, sqlx::Error> {
    let of: CodeOf = code_of(row)?;
    Ok(RefreshRow {
        app: AppId::from_uuid(row.try_get("app_id")?),
        of,
        app_session: AppSessionId::from_uuid(row.try_get("app_session_id")?),
        scopes: row.try_get("scopes")?,
        expires_at: row.try_get("expires_at")?,
        is_unused: row.try_get("is_unused")?,
    })
}

impl Tx<System> {
    async fn find_refresh_tokens(&mut self, hashes: &[[u8; 32]]) -> Result<Vec<PgRow>> {
        let hashes: Vec<&[u8]> = hashes.iter().map(|hash| &hash[..]).collect();
        let rows = sqlx::query(
            "SELECT t.hash::bytea, t.person_id, t.organization_id, t.app_id, t.app_session_id, s.sid, t.scopes,
                t.id_token_claims, t.userinfo_claims, t.expires_at,
                t.used_at IS NULL AND t.revoked_at IS NULL AS is_unused
            FROM refresh_tokens t JOIN app_sessions s ON s.id = t.app_session_id
            WHERE t.hash = ANY($1)",
        )
        .bind(hashes)
        .fetch_all(self.connection())
        .await?;
        Ok(rows)
    }
}

impl Tx<AsPerson> {
    /// Only for a sign-in that the transaction holds, and that was not over when it did. One that
    /// outlasts signing out would seem to be, between the use of its last token and this.
    ///
    /// Nobody who takes access away waits for it, so it can be over by now. Then it is
    /// [`Error::Reference`].
    async fn add_refresh_token(
        &mut self,
        of: &AppSignIn,
        hash: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<()> {
        let row = self.app_session_row(of.app_session).await?;
        let (app, row) = row.ok_or(Error::Reference)?;
        let ends_at = row.ends_at(&self.belongs_to().await?);
        sqlx::query(
            "INSERT INTO refresh_tokens (hash, organization_id, person_id, app_id, app_session_id,
                scopes, id_token_claims, userinfo_claims, created_at, expires_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(hash.as_slice())
        .bind(row.organization.as_uuid())
        .bind(self.person())
        .bind(app.as_uuid())
        .bind(of.app_session.as_uuid())
        .bind(&of.scopes)
        .bind(&of.claims.id_token)
        .bind(&of.claims.userinfo)
        .bind(now)
        .bind(ends_at)
        .execute(self.connection())
        .await
        .map_err(Error::of_a_sign_in)?;
        Ok(())
    }

    /// Of any number of tries at once, one gets it: see [`Tx::use_auth_code`].
    async fn use_refresh_token(
        &mut self,
        hash: &[u8; 32],
        salt: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<bool> {
        let used = sqlx::query(
            "UPDATE refresh_tokens SET used_at = $3, salt = $4
            WHERE person_id = $1 AND hash = $2 AND used_at IS NULL AND revoked_at IS NULL
                AND expires_at > $3 AND NOT EXISTS (SELECT FROM apps a
                    WHERE a.id = refresh_tokens.app_id AND a.refresh_since >= refresh_tokens.created_at)",
        )
        .bind(self.person())
        .bind(hash.as_slice())
        .bind(now)
        .bind(salt.as_slice())
        .execute(self.connection())
        .await?;
        Ok(used.rows_affected() == 1)
    }

    /// Of the token before this one, which gets no answer again now that this one is used.
    async fn forget_salt_before(
        &mut self,
        app_session: AppSessionId,
        hash: &[u8; 32],
    ) -> Result<()> {
        sqlx::query(
            "UPDATE refresh_tokens SET salt = NULL
            WHERE person_id = $1 AND app_session_id = $2 AND hash <> $3 AND salt IS NOT NULL",
        )
        .bind(self.person())
        .bind(app_session.as_uuid())
        .bind(hash.as_slice())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Why a refresh token could not be used, by now: also because of another use at the same moment.
    async fn why_spent(
        &mut self,
        hash: &[u8; 32],
        next: impl Fn(&[u8; 32]) -> [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Spent> {
        let row: Option<(Option<OffsetDateTime>, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT used_at, salt FROM refresh_tokens WHERE person_id = $1 AND hash = $2",
        )
        .bind(self.person())
        .bind(hash.as_slice())
        .fetch_optional(self.connection())
        .await?;
        // One that is gone was removed because its time was over.
        let Some((Some(used_at), salt)) = row else {
            return Ok(Spent::Expired);
        };
        let salt = salt.and_then(|salt| <[u8; 32]>::try_from(salt).ok());
        let Some(salt) = salt.filter(|_| now - used_at < ASKED_TWICE_WITHIN) else {
            return Ok(Spent::Used);
        };
        let waits: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM refresh_tokens WHERE person_id = $1 AND hash = $2
                AND used_at IS NULL AND revoked_at IS NULL AND expires_at > $3
                AND NOT EXISTS (SELECT FROM apps a
                    WHERE a.id = refresh_tokens.app_id AND a.refresh_since >= refresh_tokens.created_at))",
        )
        .bind(self.person())
        .bind(next(&salt).as_slice())
        .bind(now)
        .fetch_one(self.connection())
        .await?;
        Ok(if waits {
            Spent::JustNow(salt)
        } else {
            Spent::Used
        })
    }
}

/// What gives access to apps, and can be taken away.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Gives {
    Grant(AccessId),
    Group(GroupId),
    GroupMember(GroupId, MembershipId),
    /// One in an app of the organization's, which every organization that has the app can give.
    Role(RoleId),
}

impl Gives {
    /// What the functions of the database are told.
    fn parts(&self) -> (&'static str, Uuid, Option<Uuid>) {
        match self {
            Self::Grant(id) => ("access", id.as_uuid(), None),
            Self::Group(id) => ("group", id.as_uuid(), None),
            Self::GroupMember(id, member) => ("member", id.as_uuid(), Some(member.as_uuid())),
            Self::Role(id) => ("role", id.as_uuid(), None),
        }
    }
}

/// That a change has ended the sign-ins to apps which rested on what it takes away. Whoever takes
/// something away has to show one ([`Store::take_away`]), and has it only from what does that.
///
/// [`Store::take_away`]: crate::Store
#[derive(Debug)]
#[must_use = "`take_away` asks for it"]
pub struct Ended(());

impl Ended {
    /// For what lets nobody into an app: a key of the API, an app's secret, a role inside Hallkeep.
    /// The walk through the changes finds one that says so and is wrong.
    pub(crate) fn no_access() -> Self {
        Self(())
    }

    /// For the end of a membership ([`Tx::end_membership`]) and for an app that is turned off: the
    /// database ends what rests on them by itself, whoever writes that they are over.
    pub(crate) fn by_the_database() -> Self {
        Self(())
    }

    /// For a plan, of which each step shows its own.
    pub(crate) fn all(_: Vec<Self>) -> Self {
        Self(())
    }
}

impl Tx<InOrganization> {
    /// Before something that gives access is taken away: the sign-ins to apps of those who have no other
    /// way in are over with this change, however many there are. It costs what those people are, and not
    /// what the organization is, and nobody else who opens an app waits for it. A job writes the ends
    /// down after it and tells the apps, as with every other end (migration 0009).
    ///
    /// One transaction does this for one organization only: what it has queued already is known by the app
    /// alone (`hallkeep.queued`, migration 0026).
    ///
    /// Whoever loses an app by this that the organization was made for is kept, so that the app's key does not
    /// give it back (migration 0065).
    pub(crate) async fn end_what_rests_on(&mut self, what: Gives) -> Result<Ended> {
        self.remember_taken(what.parts()).await?;
        self.end_without_remembering(what).await
    }

    pub(crate) async fn remember_taken(
        &mut self,
        (kind, id, membership): (&str, Uuid, Option<Uuid>),
    ) -> Result<()> {
        sqlx::query("SELECT remember_taken($1, $2, $3)")
            .bind(kind)
            .bind(id)
            .bind(membership)
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// The same for what the app's own key takes, which it may give back.
    pub(crate) async fn end_without_remembering(&mut self, what: Gives) -> Result<Ended> {
        self.watch_ways(&[what]).await?;
        self.confirm_before_ends().await?;
        let (kind, id, membership) = what.parts();
        sqlx::query("SELECT end_admissions_by($1, $2, $3)")
            .bind(kind)
            .bind(id)
            .bind(membership)
            .execute(self.connection())
            .await?;
        self.told().await
    }

    /// The same for many ways of one kind, a trip to the database for all of them, and here they are gone
    /// afterwards. None when one of them was not there.
    pub(crate) async fn take_ways(&mut self, ways: &[Gives]) -> Result<Option<Ended>> {
        self.watch_ways(ways).await?;
        self.confirm_before_ends().await?;
        let ended = self.told().await?;
        let Some(first) = ways.first() else {
            return Ok(None);
        };
        let ways: Vec<_> = ways.iter().map(Gives::parts).collect();
        let gone: i32 = sqlx::query_scalar("SELECT take_ways($1, $2, $3)")
            .bind(first.parts().0)
            .bind(each(&ways, |(_, id, _)| *id))
            .bind(each(&ways, |(.., membership)| *membership))
            .fetch_one(self.connection())
            .await?;
        Ok((usize::try_from(gone) == Ok(ways.len())).then_some(ended))
    }

    /// Before an app is removed, or closed to an organization: with that, every sign-in to
    /// the app is over, or with `at` those of that organization, and this has the ends written down. It
    /// looks at no one of them, so it is quick for any number.
    pub(crate) async fn tell_before_removal(
        &mut self,
        apps: &[AppId],
        at: Option<OrganizationId>,
    ) -> Result<Ended> {
        match at {
            None => self.hold_saml_sign_ins(apps).await?,
            Some(at) => self.hold_saml_sign_ins_from(apps, at).await?,
        }
        if at.is_none_or(|at| at.as_uuid() == self.organization()) {
            self.watch_apps(apps).await?;
        }
        self.confirm_before_ends().await?;
        // This transaction does not see what is other organizations'.
        sqlx::query("SELECT queue_ends_to_own(app, $2) FROM unnest($1::uuid[]) AS app")
            .bind(each(apps, |app| app.as_uuid()))
            .bind(at.map(OrganizationId::as_uuid))
            .execute(self.connection())
            .await?;
        self.told().await
    }

    /// The walk through the changes looks whether each of them told, and before anything was gone.
    #[cfg_attr(
        not(test),
        allow(clippy::unused_async, reason = "tests ask the database")
    )]
    async fn told(&mut self) -> Result<Ended> {
        #[cfg(test)]
        sqlx::query("SELECT set_config('hallkeep.told', 'true', true)")
            .execute(self.connection())
            .await?;
        Ok(Ended(()))
    }
}

#[cfg(test)]
mod tests {
    mod large;

    use std::cell::Cell;
    use std::collections::BTreeSet;

    use hallkeep_core::{
        AccessStorage, Acting, AppChange, ClaimsAsked, Connections, Management, Means, NewMeans,
        Organizations, Proven, RecoverWith, Ref, SecondStep, Sessions, SignedInBy, decide_again,
        decide_inside,
    };
    use sqlx::{AssertSqlSafe, Executor};
    use time::Duration;
    use tokio::task::JoinSet;
    use tokio::time::timeout;

    use super::*;
    use crate::testing::{
        Fixture, Member, Side, end_membership, hold_line, open, patient, until_waiting,
    };

    const FIRST: [u8; 32] = [1; 32];
    /// Much longer than anything takes that waits for nothing.
    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

    /// As the database keeps it, so that a limit can be met exactly.
    fn now() -> OffsetDateTime {
        let now = OffsetDateTime::now_utc();
        now - Duration::nanoseconds(i64::from(now.nanosecond() % 1000))
    }

    /// Whoever takes things away in these tests.
    fn acting(side: &Side) -> Acting {
        Acting::operator(side.organization)
    }

    /// Stands in for what `keys` makes of a token and a salt.
    fn after(hash: [u8; 32]) -> impl Fn(&[u8; 32]) -> [u8; 32] {
        move |salt| {
            let mut next = hash;
            for (to, from) in next.iter_mut().zip(salt) {
                *to ^= *from;
            }
            next
        }
    }

    /// The fixture's sign-in to its app, of which the app has exchanged the code and has no refresh
    /// token.
    async fn signed_in(fixture: &Fixture, side: &Side, member: &Member) -> AppSignIn {
        known(fixture, side, member, member.app_session).await
    }

    /// Someone signs in to an app as they did to another, unless they may not.
    fn sign_in_to(app: AppId, id: AppSessionId, like: AppSessionId) -> String {
        format!(
            "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                session_id, issuer_id, auth_time, methods)
            SELECT '{id}', organization_id, '{app}', membership_id, person_id, session_id,
                issuer_id, auth_time, methods FROM app_sessions WHERE id = '{like}'"
        )
    }

    /// So many more like one there is.
    async fn begin_many(fixture: &Fixture, like: AppSessionId, count: usize) {
        fixture
            .database
            .run(format!(
                "SET session_replication_role = replica;
                INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                    session_id, issuer_id, auth_time, methods, admission_id)
                SELECT gen_random_uuid(), organization_id, app_id, membership_id, person_id,
                    session_id, issuer_id, auth_time, methods, admission_id
                FROM app_sessions, generate_series(1, {count}) WHERE id = '{like}';
                ANALYZE app_sessions"
            ))
            .await;
    }

    /// Gives a member of `of` access to an app that is open to it.
    fn may_open(of: OrganizationId, app: AppId, member: &Member) -> String {
        format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{of}', '{app}', '{}')",
            member.membership.as_uuid()
        )
    }

    /// One that `member` began.
    async fn known(fixture: &Fixture, side: &Side, member: &Member, id: AppSessionId) -> AppSignIn {
        let database = &fixture.database;
        database
            .run(format!(
                "UPDATE auth_codes SET used_at = now() WHERE app_session_id = '{id}';
                UPDATE refresh_tokens SET revoked_at = now() WHERE app_session_id = '{id}'"
            ))
            .await;
        let sid = format!("SELECT sid FROM app_sessions WHERE id = '{id}'");
        let profile = fixture.store.profile(
            member.person,
            member.session,
            side.organization,
            side.app,
            None,
        );
        let shown = format!(
            "SELECT name FROM memberships WHERE id = '{}'",
            member.membership
        );
        AppSignIn {
            of: CodeOf {
                person: member.person,
                organization: side.organization,
                sid: database.value(sid).await.parse().unwrap(),
            },
            app_session: id,
            profile: hallkeep_core::Profile {
                name: database.value(shown).await,
                ..profile.await.unwrap()
            },
            scopes: vec!["openid".to_owned(), "offline_access".to_owned()],
            claims: ClaimsAsked {
                id_token: vec!["groups".to_owned()],
                userinfo: vec!["email".to_owned()],
            },
        }
    }

    async fn give(store: &Store, sign_in: &AppSignIn) -> bool {
        let given = store.give_refresh_token(sign_in, FIRST, now());
        given.await.unwrap()
    }

    /// The app of `side` sends a token.
    async fn send(
        store: &Store,
        side: &Side,
        hash: [u8; 32],
        salt: u8,
        at: OffsetDateTime,
    ) -> Refreshed {
        let (app, owner) = (side.app, side.organization);
        let refreshed = store.refresh(app, owner, hash, after(hash), [salt; 32], at);
        refreshed.await.unwrap()
    }

    async fn is_open(fixture: &Fixture, sign_in: &AppSignIn) -> bool {
        let (person, id) = (sign_in.of.person, sign_in.app_session);
        let decided = decide_again(&fixture.store, person, id, now()).await;
        decided.unwrap().is_ok()
    }

    /// The apps of both sides want to be told.
    async fn tell_all(fixture: &Fixture) {
        let tell = "UPDATE oidc_connections
            SET tell_sign_out_address = 'https://wiki.example.com/ended'";
        fixture.database.run(tell).await;
    }

    /// The `sid` of each sign-in that an app is to be told the end of.
    async fn told(fixture: &Fixture) -> String {
        fixture.write_ends().await;
        let told = "SELECT coalesce(string_agg(data ->> 'sign_in', ' ' ORDER BY created_at), '')
            FROM jobs WHERE kind = 'tell_signed_out'";
        fixture.database.value(told).await
    }

    #[tokio::test]
    async fn each_use_gives_the_next_token_and_all_that_the_first_was_given_for() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let sign_in = signed_in(&fixture, a, &a.member).await;
        assert!(give(store, &sign_in).await);
        let row = store.refresh_token(FIRST).await.unwrap().unwrap();
        let ends_at = row.expires_at;
        let expected = RefreshRow {
            app: a.app,
            of: sign_in.of,
            app_session: sign_in.app_session,
            scopes: sign_in.scopes.clone(),
            expires_at: ends_at,
            is_unused: true,
        };
        assert_eq!(row, expected);
        assert_eq!(store.refresh_token([9; 32]).await, Ok(None));

        let given = send(store, a, FIRST, 32, now()).await;
        assert_eq!(given, Refreshed::Given(Box::new(sign_in.clone()), [32; 32]));
        let second = after(FIRST)(&[32; 32]);
        let given = send(store, a, second, 64, now()).await;
        assert_eq!(given, Refreshed::Given(Box::new(sign_in.clone()), [64; 32]));
        let used = store.refresh_token(second).await.unwrap().unwrap();
        assert!(!used.is_unused);
        // It lasts no longer for being used: the organization's longest time counts from the sign-in.
        let third = store.refresh_token(after(second)(&[64; 32])).await.unwrap();
        assert_eq!(
            third.map(|row| (row.is_unused, row.expires_at)),
            Some((true, ends_at))
        );
        assert!(is_open(&fixture, &sign_in).await);
    }

    #[tokio::test]
    async fn an_app_that_lost_the_answer_gets_the_same_one_again() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let sign_in = signed_in(&fixture, a, &a.member).await;
        assert!(give(store, &sign_in).await);
        let start = now();
        let given = Refreshed::Given(Box::new(sign_in.clone()), [32; 32]);
        let last = ASKED_TWICE_WITHIN - Duration::SECOND;
        for (salt, at) in [(32, Duration::ZERO), (33, Duration::SECOND), (34, last)] {
            assert_eq!(send(store, a, FIRST, salt, start + at).await, given);
        }
        // The next is the one that was made first, and there is no other.
        let tokens = format!(
            "SELECT count(*) FROM refresh_tokens WHERE revoked_at IS NULL AND used_at IS NULL
                AND app_session_id = '{}'",
            sign_in.app_session
        );
        assert_eq!(fixture.database.value(tokens).await, "1");
        assert!(is_open(&fixture, &sign_in).await);
    }

    /// Whoever has a copy of the database and a token that was used can make the next one for as long
    /// as the salt is there.
    #[tokio::test]
    async fn a_salt_is_kept_for_no_longer_than_the_same_answer_is_given() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let sign_in = signed_in(&fixture, a, &a.member).await;
        assert!(give(store, &sign_in).await);
        let salts = async || {
            let salts = "SELECT coalesce(string_agg(left(encode(salt, 'hex'), 2), ' '), '')
                FROM refresh_tokens";
            fixture.database.value(salts).await
        };
        assert_eq!(salts().await, "");
        let start = now();
        send(store, a, FIRST, 0x20, start).await;
        assert_eq!(salts().await, "20");
        // Not that of the one before it.
        let second = after(FIRST)(&[0x20; 32]);
        send(store, a, second, 0x40, start).await;
        assert_eq!(salts().await, "40");
        let last = start + ASKED_TWICE_WITHIN - Duration::MICROSECOND;
        let again = send(store, a, second, 0x41, last).await;
        assert_eq!(
            again,
            Refreshed::Given(Box::new(sign_in.clone()), [0x40; 32])
        );
        let over = start + SALT_KEPT_FOR;
        let before = over - Duration::MICROSECOND;
        assert_eq!(store.forget_salts(before).await, Ok(0));
        assert_eq!(store.forget_salts(over).await, Ok(1));
        assert_eq!(salts().await, "");
        assert_eq!(store.forget_salts(over).await, Ok(0));
        // The one that waits works as before.
        let third = after(second)(&[0x40; 32]);
        let given = send(store, a, third, 0x11, over).await;
        assert_eq!(given, Refreshed::Given(Box::new(sign_in), [0x11; 32]));
    }

    /// Whoever sends it is a thief, or the app that a thief was faster than.
    #[tokio::test]
    async fn a_refresh_token_that_is_sent_again_ends_the_sign_in() {
        // Too late, and in time but after the next was used, so that the answer was not lost.
        for (use_next, at) in [
            (false, ASKED_TWICE_WITHIN),
            (true, Duration::SECOND),
            // Its time is over as well, and still it was used twice.
            (true, Duration::days(400)),
        ] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            tell_all(&fixture).await;
            let sign_in = signed_in(&fixture, a, &a.member).await;
            let others = signed_in(&fixture, a, &a.admin).await;
            assert!(give(store, &sign_in).await);
            let start = now();
            let next = after(FIRST)(&[32; 32]);
            let third = after(next)(&[64; 32]);
            assert!(matches!(
                send(store, a, FIRST, 32, start).await,
                Refreshed::Given(..)
            ));
            if use_next {
                let given = send(store, a, next, 64, start).await;
                assert!(matches!(given, Refreshed::Given(..)));
            }
            let again = send(store, a, FIRST, 33, start + at).await;
            assert_eq!(again, Refreshed::Replayed(sign_in.of), "{at}");
            assert!(!is_open(&fixture, &sign_in).await);
            assert_eq!(told(&fixture).await, sign_in.of.sid.to_string());
            for hash in [FIRST, next, third] {
                let over = send(store, a, hash, 65, start).await;
                let known = use_next || hash != third;
                let expected = if known {
                    Refreshed::Over(sign_in.of)
                } else {
                    Refreshed::Unknown
                };
                assert_eq!(over, expected);
            }
            assert!(!give(store, &sign_in).await);
            assert!(is_open(&fixture, &others).await);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn of_50_refreshes_at_once_one_family_lives_or_none() {
        for late in [false, true] {
            let fixture = Fixture::create().await;
            let a = &fixture.a;
            let sign_in = signed_in(&fixture, a, &a.member).await;
            assert!(give(&fixture.store, &sign_in).await);
            let other = open(&fixture.database.url()).await;
            let start = now();
            if late {
                // Used before, so that whoever is late is so whichever of them comes first.
                let used = send(&fixture.store, a, FIRST, 99, start).await;
                assert!(matches!(used, Refreshed::Given(..)), "{used:?}");
            }
            let mut tasks = JoinSet::new();
            for number in 0..50_u8 {
                let store = [&fixture.store, &other][usize::from(number % 2)].clone();
                let (app, owner) = (a.app, a.organization);
                // Half of them long after that, in one case.
                let at = if late && number % 4 < 2 {
                    start + Duration::MINUTE
                } else {
                    start
                };
                // None of them zero, which would make the same token again.
                let salt = [100 + number; 32];
                tasks.spawn(async move {
                    let next = after(FIRST);
                    store.refresh(app, owner, FIRST, next, salt, at).await
                });
            }
            let answers: Vec<_> = tasks.join_all().await;
            let failed: Vec<_> = answers.iter().filter(|answer| answer.is_err()).collect();
            assert!(failed.is_empty(), "{failed:?}");
            let count = |is: fn(&Refreshed) -> bool| {
                answers.iter().flatten().filter(|answer| is(answer)).count()
            };
            let given = count(|one| matches!(one, Refreshed::Given(..)));
            // All that got one got the same.
            let salts = answers.iter().flatten().filter_map(|answer| match answer {
                Refreshed::Given(_, salt) => Some(salt),
                _ => None,
            });
            assert!(salts.collect::<BTreeSet<_>>().len() <= 1);
            let replayed = count(|one| matches!(one, Refreshed::Replayed(_)));
            let over = count(|one| matches!(one, Refreshed::Over(_)));
            assert_eq!(given + replayed + over, 50);
            let alive = format!(
                "SELECT count(*) FROM refresh_tokens WHERE app_session_id = '{}'
                    AND used_at IS NULL AND revoked_at IS NULL",
                sign_in.app_session
            );
            let alive = fixture.database.value(alive).await;
            if late {
                assert_eq!(replayed, 1, "{given} {over}");
                assert_eq!(
                    (alive.as_str(), is_open(&fixture, &sign_in).await),
                    ("0", false)
                );
            } else {
                assert_eq!((given, alive.as_str()), (50, "1"));
                assert!(is_open(&fixture, &sign_in).await);
            }
        }
    }

    #[tokio::test]
    async fn a_refresh_token_works_for_its_own_app_in_time_and_while_its_sign_in_lasts() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let sign_in = signed_in(&fixture, a, &a.member).await;
        assert!(give(store, &sign_in).await);
        let row = store.refresh_token(FIRST).await.unwrap().unwrap();
        for (side, hash, at, expected) in [
            (b, FIRST, now(), Refreshed::OfAnotherApp(sign_in.of)),
            (a, [2; 32], now(), Refreshed::Unknown),
            (a, FIRST, row.expires_at, Refreshed::Expired(sign_in.of)),
        ] {
            assert_eq!(send(store, side, hash, 32, at).await, expected);
        }
        // None of that did anything to it.
        assert!(store.refresh_token(FIRST).await.unwrap().unwrap().is_unused);
        let ended = store.sign_out_of_app(a.member.person, sign_in.app_session, now());
        assert_eq!(ended.await, Ok(true));
        let over = send(store, a, FIRST, 32, now()).await;
        assert_eq!(over, Refreshed::Over(sign_in.of));
        assert!(!give(store, &sign_in).await);
    }

    /// Whoever had a token can send it again without end, and that takes no more than any person has.
    #[tokio::test]
    async fn refresh_tokens_of_one_person_go_in_turn() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        // Only for what waits in vain.
        let hurried = &store.with_patience(std::time::Duration::from_millis(500));
        let (a, b) = (&fixture.a, &fixture.b);
        let sign_in = signed_in(&fixture, a, &a.member).await;
        assert!(give(store, &sign_in).await);
        let refresh = |store: &Store, hash| {
            let store = store.clone();
            let next = |salt: &[u8; 32]| *salt;
            async move {
                let refreshed = store.refresh(a.app, a.organization, hash, next, [7; 32], now());
                refreshed.await
            }
        };
        let given = refresh(store, FIRST).await;
        assert!(matches!(given, Ok(Refreshed::Given(..))));
        let (person, id) = (a.member.person, sign_in.app_session);
        let others = hold_line(store, person.as_uuid()).await;
        assert_eq!(refresh(hurried, FIRST).await, Err(Error::Busy));
        let out = hurried.sign_out_of_app(person, id, now()).await;
        assert_eq!(out, Err(Error::Busy));
        assert!(matches!(
            hurried
                .profile(person, a.member.session, a.organization, a.app, None)
                .await,
            Err(Error::Busy)
        ));
        let sid = sign_in.of.sid;
        let known = hurried.app_session(sid, a.organization).await;
        assert_eq!(known, Err(Error::Busy));
        // Nobody else waits for that.
        let unknown = refresh(store, [9; 32]).await;
        assert_eq!(unknown, Ok(Refreshed::Unknown));
        let theirs = store
            .profile(
                b.member.person,
                b.member.session,
                b.organization,
                b.app,
                None,
            )
            .await;
        assert!(theirs.is_ok());
        drop(others);
        let given = refresh(store, FIRST).await;
        assert!(matches!(given, Ok(Refreshed::Given(..))));
        assert_eq!(store.sign_out_of_app(person, id, now()).await, Ok(true));
    }

    /// Whatever an app asks about someone, and however often, it keeps them out of no other app: not of
    /// another organization's, nor of one of the same.
    #[tokio::test]
    async fn an_app_that_never_stops_is_in_nobody_elses_way() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        // Only for what waits in vain.
        let hurried = &store.with_patience(std::time::Duration::from_millis(500));
        let (a, b, person) = (&fixture.a, &fixture.b, fixture.shared);
        let sign_in = signed_in(&fixture, a, &a.shared).await;
        assert!(give(store, &sign_in).await);
        // All that an app can ask about someone with its secret, but what ends the sign-in.
        let answers = async |store: &Store| {
            let (id, owner) = (sign_in.app_session, a.organization);
            let known = store.app_session(sign_in.of.sid, owner).await;
            let decided = decide_again(store, person, id, now()).await.map(drop);
            let next = |salt: &[u8; 32]| *salt;
            let refreshed = store.refresh(a.app, owner, FIRST, next, [7; 32], now());
            [known.map(drop), decided, refreshed.await.map(drop)]
        };
        let (all, none) = ([const { Ok(()) }; 3], [const { Err(Error::Busy) }; 3]);
        let never_stops = hurried.asked_by(a.app);
        let line = hold_line(store, a.app.as_uuid()).await;
        assert_eq!(answers(&never_stops).await, none);
        // It is in the way of whatever else is asked with its secret.
        assert_eq!(answers(&never_stops.asked_by(b.app)).await, none);
        for other in [b.app, AppId::new()] {
            assert_eq!(answers(&store.asked_by(other)).await, all, "{other}");
        }
        // Nor of the person in their own browser.
        assert_eq!(answers(store).await, all);
        let session = fixture.shared_session;
        let profile = store
            .profile(person, session, b.organization, b.app, None)
            .await;
        assert!(profile.is_ok());
        drop(line);
        // And the person not of an app.
        let _line = hold_line(store, person.as_uuid()).await;
        assert_eq!(answers(hurried).await, none);
        assert_eq!(answers(&store.asked_by(a.app)).await, all);
    }

    /// What a refresh used up is not lost for want of a turn to judge it in.
    #[tokio::test]
    async fn a_request_waits_for_its_turn_once_and_leaves_the_line_when_it_is_judged() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let (a, line) = (&fixture.a, fixture.a.app.as_uuid());
        let sign_in = signed_in(&fixture, a, &a.member).await;
        assert!(give(store, &sign_in).await);
        let (person, id) = (a.member.person, sign_in.app_session);
        for keeps in [true, false] {
            let app = store.asked_by(a.app);
            let asks = if keeps { app.in_one_turn() } else { app };
            let refreshed = send(&asks, a, FIRST, 32, now()).await;
            assert!(matches!(refreshed, Refreshed::Given(..)));
            let _others = hold_line(store, line).await;
            // Only who has no turn waits, and in vain.
            let asks = if keeps {
                asks
            } else {
                asks.with_patience(std::time::Duration::from_millis(500))
            };
            let decided = decide_again(&asks, person, id, now()).await;
            assert_eq!(decided.is_ok(), keeps);
            if keeps {
                // Before the answer is signed.
                hold_line(store, line).await;
            }
        }
    }

    /// Whoever has a turn never waits for someone who waits for that turn.
    #[tokio::test]
    async fn a_turn_that_is_kept_is_given_back_before_waiting_in_another_line() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (me, line) = (&a.member, a.member.person.as_uuid());
        let begin = async || {
            let asks = store.in_one_turn();
            let profile = asks
                .profile(me.person, me.session, a.organization, a.app, None)
                .await;
            assert!(profile.is_ok());
            (asks, hold_line(store, line).await)
        };
        let (asks, others) = begin().await;
        let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
        let change = AppChange {
            title: Some("Other".to_owned()),
            ..AppChange::default()
        };
        let changed = asks.change_app(&by, &app, None, &change, now()).await;
        assert!(changed.is_ok());
        drop((hold_line(store, line).await, others));

        let (asks, others) = begin().await;
        assert!(asks.access_rows(me.person, me.session, None).await.is_ok());
        drop((hold_line(store, line).await, others));

        let (asks, others) = begin().await;
        let (admin, owner) = (&a.admin, a.organization);
        assert!(
            asks.profile(admin.person, admin.session, owner, a.app, None)
                .await
                .is_ok()
        );
        drop((hold_line(store, line).await, others));

        // And when the request is over, or cut.
        let (asks, others) = begin().await;
        drop(asks);
        drop((hold_line(store, line).await, others));
    }

    /// On a slow server a request can wait for as long as an app takes to ask again.
    #[tokio::test]
    async fn the_time_to_ask_again_begins_when_the_token_is_used() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let sign_in = signed_in(&fixture, a, &a.member).await;
        assert!(give(store, &sign_in).await);
        let line = a.app.as_uuid();
        let asks = store.asked_by(a.app);
        // The upkeep comes by meanwhile, as it does every few seconds.
        let waits_a_second = async |salt, at, upkeep| {
            let others = hold_line(store, line).await;
            let release = async {
                until_waiting(store, line, 1).await;
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                assert_eq!(store.forget_salts(upkeep).await, Ok(0));
                drop(others);
            };
            tokio::join!(send(&asks, a, FIRST, salt, at), release).0
        };
        let given = Refreshed::Given(Box::new(sign_in.clone()), [32; 32]);
        let at = now();
        assert_eq!(waits_a_second(32, at, at).await, given);
        let used = "SELECT (extract(epoch FROM used_at) * 1000000)::bigint FROM refresh_tokens
            WHERE used_at IS NOT NULL";
        let used: i64 = fixture.database.value(used).await.parse().unwrap();
        let used = OffsetDateTime::UNIX_EPOCH + Duration::microseconds(used);
        assert!(used - at >= Duration::seconds(1), "{}", used - at);
        // Who asks in time is in time, however long that waits. Who does not is a thief, or was robbed.
        let last = used + ASKED_TWICE_WITHIN - Duration::milliseconds(1);
        let answered = last + Duration::seconds(20);
        assert_eq!(waits_a_second(33, last, answered).await, given);
        let late = send(&asks, a, FIRST, 34, used + ASKED_TWICE_WITHIN).await;
        assert_eq!(late, Refreshed::Replayed(sign_in.of));
    }

    #[tokio::test]
    async fn an_app_signs_its_own_person_out_once() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        tell_all(&fixture).await;
        let sign_in = signed_in(&fixture, a, &a.member).await;
        let end = |person| store.sign_out_of_app(person, sign_in.app_session, now());
        assert_eq!(end(a.admin.person).await, Ok(false));
        assert!(is_open(&fixture, &sign_in).await);
        assert_eq!(end(a.member.person).await, Ok(true));
        assert!(!is_open(&fixture, &sign_in).await);
        assert_eq!(end(a.member.person).await, Ok(false));
        assert_eq!(told(&fixture).await, sign_in.of.sid.to_string());
        let log = format!(
            "SELECT string_agg(concat_ws(' ', actor, details #>> '{{app,title}}',
                details ->> 'sign_in'), ', ')
            FROM audit_log WHERE kind = 'app_signed_out' AND organization_id = '{}'
                AND actor_id = '{}'",
            a.organization,
            a.member.membership.as_uuid()
        );
        let written = format!("person Wiki {}", sign_in.of.sid);
        assert_eq!(fixture.database.value(log).await, written);
    }

    /// What ends a sign-in to an app, whoever does it.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum End {
        SignedOut,
        /// A recovery with a new password, which keeps the rest.
        NewPassword,
        /// A recovery that takes away whatever they had.
        Recovered,
        Membership,
        Access,
        LeftGroup,
        GroupRemoved,
        Disabled,
        AppTurnedOff,
        AppRemoved,
    }

    impl End {
        const ALL: [Self; 10] = [
            Self::SignedOut,
            Self::NewPassword,
            Self::Recovered,
            Self::Membership,
            Self::Access,
            Self::LeftGroup,
            Self::GroupRemoved,
            Self::Disabled,
            Self::AppTurnedOff,
            Self::AppRemoved,
        ];

        /// Whether they are signed out by it, and nothing more.
        fn is_sign_out(self) -> bool {
            matches!(self, Self::SignedOut | Self::NewPassword)
        }

        async fn happens(self, fixture: &Fixture) {
            let (store, a) = (&fixture.store, &fixture.a);
            let (me, app) = (&a.member, Ref::Id(a.app));
            let operator = Acting::operator(a.organization);
            match self {
                Self::SignedOut => store.end_session(me.person, me.session, now()).await,
                Self::NewPassword | Self::Recovered => {
                    let link = [77; 32];
                    let vouched = format!(
                        "INSERT INTO recovery_links
                            (token_hash, person_id, sent_to, started_in, expires_at)
                        SELECT decode(repeat('4d', 32), 'hex'), person_id, address, '{}',
                            now() + interval '1 hour'
                        FROM person_emails WHERE person_id = '{}'",
                        a.organization,
                        me.person.as_uuid()
                    );
                    fixture.database.run(vouched).await;
                    let recovery = RecoverWith {
                        link,
                        browser: [78; 32],
                        person: me.person,
                        means: NewMeans::Password("new".to_owned()),
                        keeps_old: Some(self == Self::NewPassword),
                        letter: None,
                    };
                    let done = store.recover(&recovery, now()).await;
                    done.map(|done| assert!(done.is_some()))
                }
                Self::Membership => end_membership(store, &operator, me.membership).await,
                Self::Access => {
                    let id = format!("SELECT id FROM access WHERE group_id = '{}'", a.group);
                    let id = fixture.database.value(id).await.parse().unwrap();
                    let removed = store.remove_grant(&operator, AccessId::from_uuid(id));
                    removed.await.map(drop)
                }
                Self::LeftGroup => {
                    let group = Ref::Id(a.group);
                    let left = store.remove_from_group(&operator, &group, me.membership);
                    left.await.map(drop)
                }
                Self::GroupRemoved => {
                    let group = Ref::Id(a.group);
                    store.remove_group(&operator, &group).await.map(drop)
                }
                Self::Disabled => {
                    let id = me.person.as_uuid();
                    let disable = "UPDATE people SET disabled_at = now() WHERE id";
                    fixture.database.run(format!("{disable} = '{id}'")).await;
                    Ok(())
                }
                Self::AppTurnedOff => {
                    let off = AppChange {
                        enabled: Some(false),
                        ..AppChange::default()
                    };
                    let turned = store.change_app(&operator, &app, None, &off, now());
                    turned.await.map(drop)
                }
                Self::AppRemoved => store.remove_app(&operator, &app, None).await.map(drop),
            }
            .unwrap();
        }
    }

    #[tokio::test]
    async fn whatever_ends_a_sign_in_tells_the_app_and_takes_its_token() {
        for end in End::ALL {
            for exchanged in [true, false] {
                let fixture = Fixture::create().await;
                let (store, a) = (&fixture.store, &fixture.a);
                tell_all(&fixture).await;
                let sign_in = signed_in(&fixture, a, &a.member).await;
                assert!(give(store, &sign_in).await);
                if !exchanged {
                    // What the app never exchanged it does not know of.
                    let unused = "SET session_replication_role = replica;
                        UPDATE auth_codes SET used_at = NULL";
                    fixture.database.run(unused).await;
                }
                end.happens(&fixture).await;
                // At once, and just the same when that is written down.
                for _ in 0..2 {
                    assert!(!is_open(&fixture, &sign_in).await, "{end:?}");
                    let sent = send(store, a, FIRST, 32, now()).await;
                    assert_eq!(sent, Refreshed::Over(sign_in.of), "{end:?}");
                    assert!(!give(store, &sign_in).await, "{end:?}");
                    let (person, id) = (a.member.person, sign_in.app_session);
                    let ended = store.sign_out_of_app(person, id, now()).await;
                    assert_eq!(ended, Ok(false), "{end:?}");
                    fixture.write_ends().await;
                }
                let told = told(&fixture).await;
                let sid = sign_in.of.sid.to_string();
                assert_eq!(told.contains(&sid), exchanged, "{end:?}: {told}");
                assert_eq!(told.matches(&sid).count(), usize::from(exchanged));
            }
        }
    }

    /// More than nobody could have begun in good faith: one browser that opens an app without a pause
    /// makes hundreds a second.
    #[tokio::test]
    async fn no_number_of_sign_ins_holds_up_whoever_takes_access_away() {
        /// The fixture comes back to be dropped when all cases are done, see
        /// [`crate::testing::TestDatabase`].
        async fn ends_soon(end: End) -> Fixture {
            let mut fixture = Fixture::create().await;
            let sign_in = signed_in(&fixture, &fixture.a, &fixture.a.member).await;
            assert!(give(&fixture.store, &sign_in).await);
            begin_many(&fixture, sign_in.app_session, 20_000).await;
            let written = "SELECT count(*) FROM app_sessions WHERE ended_at IS NOT NULL";
            let before = fixture.database.value(written).await;
            // Counted, since time says more of the machine.
            let read = fixture.rows_read("app_sessions").await;
            end.happens(&fixture).await;
            let read = fixture.rows_read("app_sessions").await - read;
            assert!(read < 100, "{end:?} looks at {read} sign-ins");
            assert_eq!(fixture.database.value(written).await, before, "{end:?}");

            let (store, a) = (&fixture.store, &fixture.a);
            assert!(!is_open(&fixture, &sign_in).await, "{end:?}");
            let sent = send(store, a, FIRST, 32, now()).await;
            assert_eq!(sent, Refreshed::Over(sign_in.of), "{end:?}");
            let open = format!(
                "SELECT count(*) FROM app_sessions s
                WHERE person_id = '{}' AND NOT sign_in_is_over(s)",
                a.member.person.as_uuid()
            );
            assert_eq!(fixture.database.value(open).await, "0", "{end:?}");
            fixture
        }
        let [a, b, c, d, e, f, g, h, i, j] = End::ALL.map(ends_soon);
        let _until_all_are_done = tokio::join!(a, b, c, d, e, f, g, h, i, j);
    }

    /// More than one portion of them.
    #[tokio::test]
    async fn every_end_is_written_down_and_told() {
        for end in [End::SignedOut, End::Access] {
            let fixture = Fixture::create().await;
            let a = &fixture.a;
            tell_all(&fixture).await;
            signed_in(&fixture, a, &a.member).await;
            begin_many(&fixture, a.member.app_session, 1200).await;
            let open = "SELECT count(*) FROM app_sessions WHERE ended_at IS NULL";
            assert_eq!(fixture.database.value(open).await, "1206");
            end.happens(&fixture).await;
            fixture.write_ends().await;
            let left = format!("{open} AND person_id = '{}'", a.member.person.as_uuid());
            assert_eq!(fixture.database.value(left).await, "0", "{end:?}");
            assert_eq!(told(&fixture).await.split(' ').count(), 1201, "{end:?}");
        }
    }

    /// Someone who may take access away waits for a sign-in that is just beginning, and for none that
    /// is in use, such as one whose app is refreshing.
    #[tokio::test]
    async fn no_end_waits_for_a_sign_in_that_is_in_use() {
        for end in End::ALL {
            let fixture = Fixture::create().await;
            let sign_in = signed_in(&fixture, &fixture.a, &fixture.a.member).await;
            let mut holder = fixture.database.superuser().await;
            let hold = format!(
                "BEGIN; SELECT FROM app_sessions WHERE id = '{}' FOR UPDATE",
                sign_in.app_session
            );
            holder.execute(AssertSqlSafe(hold)).await.unwrap();
            let done = timeout(PATIENCE, end.happens(&fixture)).await;
            assert!(done.is_ok(), "{end:?}");
            assert!(!is_open(&fixture, &sign_in).await, "{end:?}");
        }
    }

    /// Between the look at the sign-in and the next token.
    #[tokio::test]
    async fn an_app_whose_access_ends_while_it_refreshes_is_told_that_it_is_over() {
        for end in End::ALL {
            for first in [true, false] {
                let fixture = Fixture::create().await;
                let (store, a) = (&patient(&fixture.store), &fixture.a);
                let sign_in = signed_in(&fixture, a, &a.member).await;
                assert!(first || give(store, &sign_in).await);
                let mut holder = fixture.database.superuser().await;
                let hold = "BEGIN; LOCK TABLE refresh_tokens IN SHARE MODE";
                holder.execute(hold).await.unwrap();
                let ends = async {
                    fixture.database.until_one_waits().await;
                    end.happens(&fixture).await;
                    holder.execute("COMMIT").await.unwrap();
                };
                let refresh = async {
                    if first {
                        !give(store, &sign_in).await
                    } else {
                        let refreshed = send(store, a, FIRST, 32, now()).await;
                        refreshed == Refreshed::Over(sign_in.of)
                    }
                };
                let (is_over, ()) = tokio::join!(refresh, ends);
                assert!(!is_open(&fixture, &sign_in).await, "{end:?}");
                // Who signs out in that moment did so after it.
                assert!(is_over || end.is_sign_out(), "{end:?}, first: {first}");
            }
        }
    }

    /// Of whoever begins a sign-in and whoever takes access away at that moment, one sees what the
    /// other did, so none is missed. Without that, one would work again when access is given back.
    #[tokio::test]
    async fn access_that_is_given_back_brings_no_sign_in_back() {
        for end in [
            End::Access,
            End::LeftGroup,
            End::GroupRemoved,
            End::AppTurnedOff,
            End::AppRemoved,
        ] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            tell_all(&fixture).await;
            let before = signed_in(&fixture, a, &a.member).await;
            assert!(give(store, &before).await);
            // One is halfway when it happens.
            let mut beginning = fixture.database.superuser().await;
            let id = AppSessionId::new();
            let begin = format!("BEGIN; {}", sign_in_to(a.app, id, before.app_session));
            beginning.execute(AssertSqlSafe(begin)).await.unwrap();
            if matches!(end, End::AppTurnedOff | End::AppRemoved) {
                // This waits for nobody, and what is halfway rests on nothing by the time it is there.
                let done = timeout(PATIENCE, end.happens(&fixture)).await;
                assert!(done.is_ok(), "{end:?}");
                beginning.execute("COMMIT").await.unwrap();
            } else {
                let release = async {
                    fixture.database.until_one_waits().await;
                    beginning.execute("COMMIT").await.unwrap();
                };
                tokio::join!(end.happens(&fixture), release);
            }
            let during = known(&fixture, a, &a.member, id).await;
            for sign_in in [&before, &during] {
                assert!(!is_open(&fixture, sign_in).await, "{end:?}");
            }
            if end != End::AppRemoved {
                let back = format!(
                    "UPDATE apps SET disabled_at = NULL;
                    INSERT INTO access (id, organization_id, app_id, membership_id)
                        VALUES (gen_random_uuid(), '{}', '{}', '{}')",
                    a.organization,
                    a.app,
                    a.member.membership.as_uuid()
                );
                fixture.database.run(back).await;
                let id = AppSessionId::new();
                let begin = sign_in_to(a.app, id, before.app_session);
                fixture.database.run(begin).await;
                let after = known(&fixture, a, &a.member, id).await;
                assert!(is_open(&fixture, &after).await, "{end:?}");
                // Nothing has been written down yet, and those from before are over all the same.
                for sign_in in [&before, &during] {
                    assert!(!is_open(&fixture, sign_in).await, "{end:?}");
                }
                let sent = send(store, a, FIRST, 31, now()).await;
                assert_eq!(sent, Refreshed::Over(before.of), "{end:?}");
                fixture.write_ends().await;
                assert!(is_open(&fixture, &after).await, "{end:?}");
            }
            for sign_in in [&before, &during] {
                assert!(!is_open(&fixture, sign_in).await, "{end:?}");
                let sid = sign_in.of.sid.to_string();
                assert!(told(&fixture).await.contains(&sid), "{end:?}");
            }
            let sent = send(store, a, FIRST, 32, now()).await;
            assert_eq!(sent, Refreshed::Over(before.of), "{end:?}");
        }
    }

    /// The other way round: whoever begins one while access is being taken waits, and gets none. That
    /// holds for each thing that gives it, whichever of them is taken.
    #[tokio::test]
    async fn nobody_begins_a_sign_in_while_their_access_is_taken() {
        let take = |a: &Side, what: &str| match what {
            "access" => (
                format!(
                    "(SELECT id FROM access WHERE group_id = '{}'), NULL",
                    a.group
                ),
                format!("access WHERE group_id = '{}'", a.group),
            ),
            "role" => (
                format!("'{}', NULL", a.app_role),
                format!("roles WHERE id = '{}'", a.app_role),
            ),
            "group" => (
                format!("'{}', NULL", a.group),
                format!("groups WHERE id = '{}'", a.group),
            ),
            _ => (
                format!("'{}', '{}'", a.group, a.member.membership),
                format!(
                    "group_members WHERE membership_id = '{}'",
                    a.member.membership
                ),
            ),
        };
        for what in ["access", "role", "group", "member"] {
            let fixture = Fixture::create().await;
            let (a, me) = (&fixture.a, &fixture.a.member);
            let (which, rows) = take(a, what);
            let taking = format!(
                "SELECT set_config('hallkeep.organization', '{}', true);
                SELECT end_admissions_by('{what}', {which});
                DELETE FROM {rows}",
                a.organization
            );
            for ends in ["ROLLBACK", "COMMIT"] {
                let mut taker = fixture.database.superuser().await;
                let begin = AssertSqlSafe(format!("BEGIN; {taking}"));
                taker.execute(begin).await.unwrap();
                let mut db = fixture.database.superuser().await;
                let sign_in = sign_in_to(a.app, AppSessionId::new(), me.app_session);
                let release = async {
                    fixture.database.until_one_waits().await;
                    taker.execute(ends).await.unwrap();
                };
                let (begun, ()) = tokio::join!(db.execute(AssertSqlSafe(sign_in)), release);
                if ends == "ROLLBACK" {
                    begun.unwrap();
                    continue;
                }
                let refused = begun.unwrap_err().into_database_error().unwrap();
                assert_eq!(refused.code().unwrap(), "23001");
                assert_eq!(refused.constraint(), Some("access_ended"));
            }
        }
    }

    /// An app that is being turned off holds up nobody. Whoever begins one meanwhile has it end with
    /// that, or go on when nothing comes of it.
    #[tokio::test]
    async fn a_sign_in_that_begins_while_the_app_is_turned_off_ends_with_it() {
        for ends in ["ROLLBACK", "COMMIT"] {
            let fixture = Fixture::create().await;
            let (a, me) = (&fixture.a, &fixture.a.member);
            let mut taker = fixture.database.superuser().await;
            let off = "BEGIN; UPDATE apps SET disabled_at = now()";
            taker.execute(off).await.unwrap();
            let id = AppSessionId::new();
            let begin = fixture.database.run(sign_in_to(a.app, id, me.app_session));
            timeout(PATIENCE, begin).await.unwrap();
            taker.execute(ends).await.unwrap();
            let sign_in = known(&fixture, a, me, id).await;
            assert_eq!(is_open(&fixture, &sign_in).await, ends == "ROLLBACK");
            // Nor when it is on again.
            let on = "UPDATE apps SET disabled_at = NULL";
            fixture.database.run(on).await;
            assert_eq!(is_open(&fixture, &sign_in).await, ends == "ROLLBACK");
        }
    }

    /// An app's role is given in each organization that has the app, and goes in all of them at once.
    /// Somebody there who has another way in, which their organization takes at that moment, has none.
    #[tokio::test]
    async fn a_role_and_the_other_way_in_are_not_taken_past_each_other() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        let there = AppSessionId::new();
        let by_role = format!(
            "INSERT INTO access (id, organization_id, app_id, role_id, group_id)
                VALUES (gen_random_uuid(), '{}', '{}', '{}', '{}')",
            b.organization, a.app, a.app_role, b.group
        );
        for sql in [
            may_open(b.organization, a.app, &b.member),
            by_role,
            sign_in_to(a.app, there, b.member.app_session),
        ] {
            fixture.database.run(sql).await;
        }
        let other_way = format!(
            "SELECT id FROM access WHERE app_id = '{}' AND membership_id = '{}'",
            a.app, b.member.membership
        );
        let other_way = fixture.database.value(other_way).await;
        let take = |organization: OrganizationId, what: &str, which: &str, table: &str| {
            format!(
                "BEGIN; SELECT set_config('hallkeep.organization', '{organization}', true);
                SELECT end_admissions_by('{what}', '{which}', NULL);
                DELETE FROM {table} WHERE id = '{which}'"
            )
        };
        let role = a.app_role.to_string();
        let mut first = fixture.database.superuser().await;
        let sql = take(b.organization, "access", &other_way, "access");
        first.execute(AssertSqlSafe(sql)).await.unwrap();
        let mut second = fixture.database.superuser().await;
        let sql = take(a.organization, "role", &role, "roles");
        let release = async {
            fixture.database.until_one_waits().await;
            first.execute("COMMIT").await.unwrap();
        };
        let (taken, ()) = tokio::join!(second.execute(AssertSqlSafe(sql)), release);
        taken.unwrap();
        second.execute("COMMIT").await.unwrap();
        let open =
            format!("SELECT NOT sign_in_is_over(s) FROM app_sessions s WHERE id = '{there}'");
        assert_eq!(fixture.database.value(open).await, "false");
    }

    /// Leaving one group takes nothing that another still gives, and what a group gives counts for
    /// nobody outside it.
    #[tokio::test]
    async fn access_ends_with_the_last_that_gives_it() {
        let fixture = Fixture::create().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let operator = Acting::operator(a.organization);
        let other = AppId::new();
        let another_app = format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT '{other}', organization_id, issuer_id, 'crm', 'Crm' FROM apps
                WHERE id = '{0}';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{1}', '{other}', '{1}')",
            a.app, a.organization
        );
        fixture.database.run(another_app).await;
        let mut groups = vec![a.group];
        for (name, is_in) in [("one", true), ("two", true), ("three", false)] {
            let group = GroupId::new();
            let mut sql = format!(
                "INSERT INTO groups (id, organization_id, name, title)
                    VALUES ('{group}', '{0}', '{name}', '{name}');
                INSERT INTO access (id, organization_id, app_id, group_id)
                    VALUES (gen_random_uuid(), '{0}', '{1}', '{group}');",
                a.organization,
                if name == "two" { other } else { a.app }
            );
            if is_in {
                sql += &format!(
                    "INSERT INTO group_members (organization_id, group_id, membership_id)
                        VALUES ('{}', '{group}', '{}')",
                    a.organization,
                    me.membership.as_uuid()
                );
                groups.push(group);
            }
            fixture.database.run(sql).await;
        }
        let sign_in = signed_in(&fixture, a, me).await;
        // The decision would refuse whoever has no access now. This asks what the sign-in rests on.
        let rests = async |sign_in: &AppSignIn| {
            let id = sign_in.app_session;
            let sql =
                format!("SELECT NOT sign_in_is_over(s) FROM app_sessions s WHERE id = '{id}'");
            fixture.database.value(sql).await == "true"
        };
        // The fixture's group and "one" give access, "two" gives it to another app, and "three" is not
        // theirs. The fixture's has other members, who stay.
        for (at, stays) in [(0, true), (1, false)] {
            let group = Ref::Id(groups[at]);
            let left = store.remove_from_group(&operator, &group, me.membership);
            left.await.unwrap();
            assert_eq!(rests(&sign_in).await, stays, "{at}");
            assert_eq!(is_open(&fixture, &sign_in).await, stays, "{at}");
        }
        let others = signed_in(&fixture, a, &a.shared).await;
        assert!(rests(&others).await && is_open(&fixture, &others).await);
    }

    #[tokio::test]
    async fn an_app_that_wants_no_word_gets_none() {
        let fixture = Fixture::create().await;
        let sign_in = signed_in(&fixture, &fixture.a, &fixture.a.member).await;
        End::SignedOut.happens(&fixture).await;
        assert!(!is_open(&fixture, &sign_in).await);
        assert_eq!(told(&fixture).await, "");
    }

    /// With `outlasts_sign_out` it goes on with its refresh token when the person signs out, and with
    /// nothing else that ends.
    #[tokio::test]
    async fn an_app_that_outlasts_signing_out_does_so_while_it_holds_a_refresh_token() {
        let both = "offline_access = true, outlasts_sign_out = true";
        for end in End::ALL {
            for (settings, later, holds) in [
                (both, both, true),
                (both, both, false),
                (
                    "offline_access = false, outlasts_sign_out = true",
                    both,
                    true,
                ),
                // What is changed later is for the sign-ins after that.
                (
                    "offline_access = true, outlasts_sign_out = false",
                    both,
                    true,
                ),
                (both, "outlasts_sign_out = false", true),
            ] {
                let fixture = Fixture::create().await;
                let (store, a) = (&fixture.store, &fixture.a);
                tell_all(&fixture).await;
                let id = AppSessionId::new();
                let begin = sign_in_to(a.app, id, a.member.app_session);
                for sql in [
                    format!("UPDATE oidc_connections SET {settings}"),
                    begin,
                    format!("UPDATE oidc_connections SET {later}"),
                ] {
                    fixture.database.run(sql).await;
                }
                let sign_in = known(&fixture, a, &a.member, id).await;
                if holds {
                    assert!(give(store, &sign_in).await);
                }
                end.happens(&fixture).await;
                let outlasts = end.is_sign_out() && holds && settings == both;
                let what = format!("{end:?} {settings} {later} {holds}");
                // At once, and when the app was told.
                let mut token = FIRST;
                for salt in [32, 64] {
                    assert_eq!(is_open(&fixture, &sign_in).await, outlasts, "{what}");
                    let sent = send(store, a, token, salt, now()).await;
                    assert_eq!(matches!(sent, Refreshed::Given(..)), outlasts, "{what}");
                    token = after(token)(&[salt; 32]);
                    let told = told(&fixture).await;
                    let sid = sign_in.of.sid.to_string();
                    assert_eq!(told.matches(&sid).count(), 1, "{what}");
                }
            }
        }
    }

    /// Whoever turns `offline_access` off ends what was given with it, also for when it is on again.
    #[tokio::test]
    async fn a_refresh_token_from_before_offline_access_was_turned_off_stays_over() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let owner = Acting::operator(a.organization);
        let offline = async |offline| {
            let change = AppChange {
                offline_access: Some(offline),
                ..AppChange::default()
            };
            let app = Ref::Id(a.app);
            let done = store.change_app(&owner, &app, None, &change, now());
            done.await.unwrap();
        };
        offline(true).await;
        let sign_in = signed_in(&fixture, a, &a.member).await;
        assert!(give(store, &sign_in).await);
        let sent = send(store, a, FIRST, 32, now()).await;
        assert!(matches!(sent, Refreshed::Given(..)), "{sent:?}");
        let second = after(FIRST)(&[32; 32]);
        offline(false).await;
        offline(true).await;
        for token in [second, FIRST] {
            let sent = send(store, a, token, 64, now()).await;
            assert!(!matches!(sent, Refreshed::Given(..)), "{sent:?}");
        }
        // Another change of the app ends nothing, and what is given from now on goes on.
        let later = AppSessionId::new();
        let begin = sign_in_to(a.app, later, a.member.app_session);
        fixture.database.run(begin).await;
        let sign_in = known(&fixture, a, &a.member, later).await;
        let hash = [9; 32];
        assert!(
            store
                .give_refresh_token(&sign_in, hash, now())
                .await
                .unwrap()
        );
        offline(true).await;
        let sent = send(store, a, hash, 32, now()).await;
        assert!(matches!(sent, Refreshed::Given(..)), "{sent:?}");
    }

    /// Refusal: whoever sets `outlasts_sign_out` back leaves those who signed in before with a token that
    /// outlasts it. Turning the app off and on again ends that token for good, whether or not the ends were
    /// written down in between, and a new sign-in does not bring it back. A plan advises just this.
    #[tokio::test]
    async fn an_app_turned_off_and_on_again_takes_no_token_from_before() {
        // None is not turned off, and else whether the ends are written down before it is on again.
        for turned_off in [None, Some(false), Some(true)] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let owner = Acting::operator(a.organization);
            let change = async |change: AppChange| {
                let app = Ref::Id(a.app);
                let done = store.change_app(&owner, &app, None, &change, now());
                done.await.unwrap();
            };
            let outlasts = |offline, outlasts| AppChange {
                offline_access: offline,
                outlasts_sign_out: Some(outlasts),
                ..AppChange::default()
            };
            let enabled = |enabled| AppChange {
                enabled: Some(enabled),
                ..AppChange::default()
            };
            change(outlasts(Some(true), true)).await;
            let id = AppSessionId::new();
            let begin = sign_in_to(a.app, id, a.member.app_session);
            fixture.database.run(begin).await;
            let sign_in = known(&fixture, a, &a.member, id).await;
            assert!(give(store, &sign_in).await);
            change(outlasts(None, false)).await;
            if let Some(written) = turned_off {
                change(enabled(false)).await;
                if written {
                    fixture.write_ends().await;
                }
                change(enabled(true)).await;
                let again = AppSessionId::new();
                let begin = sign_in_to(a.app, again, a.member.app_session);
                fixture.database.run(begin).await;
                let again = known(&fixture, a, &a.member, again).await;
                assert!(is_open(&fixture, &again).await, "{written}");
            } else {
                End::SignedOut.happens(&fixture).await;
            }
            let works = turned_off.is_none();
            assert_eq!(is_open(&fixture, &sign_in).await, works, "{turned_off:?}");
            let sent = send(store, a, FIRST, 32, now()).await;
            assert_eq!(matches!(sent, Refreshed::Given(..)), works, "{sent:?}");
        }
    }

    #[tokio::test]
    async fn signing_in_again_keeps_the_sign_ins_to_apps_and_somebody_else_does_not() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        tell_all(&fixture).await;
        let (cookie, me) = ([7; 32], &a.member);
        let shown = format!(
            "UPDATE sessions SET cookie_hash = decode(repeat('07', 32), 'hex') WHERE id = '{}'",
            me.session.as_uuid()
        );
        fixture.database.run(shown).await;
        let sign_in = signed_in(&fixture, a, me).await;
        assert!(give(store, &sign_in).await);

        let begin = async |before, person, cookie| {
            let by = SignedInBy::Passkey;
            let begun = store.start_session_after(before, person, by, cookie, now());
            begun.await.unwrap().unwrap()
        };
        let second = begin(cookie, me.person, [8; 32]).await;
        assert!(is_open(&fixture, &sign_in).await);
        assert_eq!(told(&fixture).await, "");
        assert_eq!(store.session(cookie, now()).await, Ok(None));
        let of = format!(
            "SELECT session_id FROM app_sessions WHERE id = '{}'",
            sign_in.app_session
        );
        let of = fixture.database.value(of).await;
        assert_eq!(of, second.as_uuid().to_string());

        // A cookie of nobody's is no reason not to begin.
        begin([99; 32], a.admin.person, [98; 32]).await;
        assert!(is_open(&fixture, &sign_in).await);
        begin([8; 32], a.admin.person, [9; 32]).await;
        assert_eq!(store.session([8; 32], now()).await, Ok(None));
        assert!(!is_open(&fixture, &sign_in).await);
        assert_eq!(told(&fixture).await, sign_in.of.sid.to_string());
    }

    /// Whoever an app is open to can give that up as well, which ends what its own people have there.
    #[tokio::test]
    async fn an_owner_ends_the_sign_ins_to_its_app_of_everyone_it_serves_and_no_others() {
        for gives_up in [false, true] {
            ends_of_everyone_served(gives_up).await;
        }
    }

    async fn ends_of_everyone_served(gives_up: bool) {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        tell_all(&fixture).await;
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        // B's member signs in to A's app, and their own.
        let there = AppSessionId::new();
        for sql in [
            may_open(b.organization, a.app, &b.member),
            sign_in_to(a.app, there, b.member.app_session),
        ] {
            fixture.database.run(sql).await;
        }
        let subject = format!(
            "INSERT INTO subjects (organization_id, person_id) VALUES ('{}', '{}')",
            a.organization,
            b.member.person.as_uuid()
        );
        fixture.database.run(subject).await;
        let open = async |id: AppSessionId| {
            let open =
                format!("SELECT NOT sign_in_is_over(s) FROM app_sessions s WHERE id = '{id}'");
            let open = fixture.database.value(open).await;
            fixture.write_ends().await;
            let written = format!("SELECT ended_at IS NULL FROM app_sessions WHERE id = '{id}'");
            assert_eq!(fixture.database.value(written).await, open);
            open == "true"
        };
        let end = async |by, app, at| {
            let mut tx = store.begin(InOrganization::from(by)).await.unwrap();
            let _ = tx.tell_before_removal(&[app], at).await.unwrap();
            let close = match at {
                Some(at) => format!(
                    "DELETE FROM app_organizations
                    WHERE app_id = '{app}' AND served_organization_id = '{at}'"
                ),
                None => format!("DELETE FROM apps WHERE id = '{app}'"),
            };
            tx.connection().execute(AssertSqlSafe(close)).await.unwrap();
            // Nothing of what the function may see is left to whoever called it.
            let left = "SELECT current_setting('hallkeep.system') = '' AND count(*) = 1
                FROM organizations";
            let left: bool = sqlx::query_scalar(left)
                .fetch_one(tx.connection())
                .await
                .unwrap();
            assert!(left);
            tx.commit().await.unwrap();
        };
        // B is served, and does not own it.
        for at in [None, Some(a.organization)] {
            end(b.organization, a.app, at).await;
            assert!(open(a.member.app_session).await && open(there).await);
        }
        let closes = if gives_up { b } else { a };
        end(closes.organization, a.app, Some(b.organization)).await;
        assert!(open(a.member.app_session).await && !open(there).await);
        assert!(open(b.member.app_session).await);
        let whose = "SELECT string_agg(organization_id::text, ' ') FROM jobs
            WHERE kind = 'tell_signed_out'";
        let whose = fixture.database.value(whose).await;
        assert_eq!(whose, b.organization.as_uuid().to_string());
        end(a.organization, a.app, None).await;
        assert!(!open(a.member.app_session).await && !open(a.admin.app_session).await);
        assert!(open(b.member.app_session).await);
    }

    #[tokio::test]
    async fn turning_an_app_off_ends_the_sign_ins_of_those_it_serves_as_well() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        fixture
            .open_app(b.app, b.organization, a.organization)
            .await;
        let there = AppSessionId::new();
        for sql in [
            may_open(a.organization, b.app, &a.member),
            sign_in_to(b.app, there, a.member.app_session),
        ] {
            fixture.database.run(sql).await;
        }
        let open =
            format!("SELECT NOT sign_in_is_over(s) FROM app_sessions s WHERE id = '{there}'");
        // What A turns off is not B's.
        End::AppTurnedOff.happens(&fixture).await;
        assert_eq!(fixture.database.value(&open).await, "true");
        let off = AppChange {
            enabled: Some(false),
            ..AppChange::default()
        };
        let (owner, app) = (Acting::operator(b.organization), Ref::Id(b.app));
        let turned = fixture.store.change_app(&owner, &app, None, &off, now());
        turned.await.unwrap();
        assert_eq!(fixture.database.value(&open).await, "false");
    }

    /// A's app is open to so many more organizations, with one person in each who has a role in it and is
    /// signed in to it. In the first one there is another who may also open it without the role.
    async fn serve_many(fixture: &Fixture, count: usize) {
        let a = &fixture.a;
        let sql = format!(
            "CREATE FUNCTION public.id(what text, n integer) RETURNS uuid LANGUAGE sql IMMUTABLE
                RETURN md5(what || n)::uuid;
            CREATE TEMP TABLE one AS SELECT n, CASE WHEN n = 0 THEN 1 ELSE n END AS own
                FROM generate_series(0, {count}) n;
            INSERT INTO organizations (id, name, title)
                SELECT public.id('organization', n), 'served-' || n, 'Served' FROM one WHERE n > 0;
            INSERT INTO people (id, name) SELECT public.id('person', n), 'Someone' FROM one;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT public.id('member', n), public.id('organization', own), public.id('person', n),
                    'Someone', 'someone' || n || '@example.com' FROM one;
            INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                SELECT public.id('session', n), public.id('person', n), sha256(n::text::bytea),
                    now() + interval '1 day' FROM one;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT '{0}', '{1}', public.id('organization', n) FROM one WHERE n > 0;
            INSERT INTO roles (id, organization_id, app_id, key, title)
                VALUES (public.id('role', 0), '{0}', '{1}', 'reads-here', 'Reads here');
            INSERT INTO access (id, organization_id, app_id, membership_id, role_id)
                SELECT gen_random_uuid(), public.id('organization', own), '{1}'::uuid, public.id('member', n),
                    public.id('role', 0) FROM one
                UNION ALL SELECT gen_random_uuid(), public.id('organization', 1), '{1}',
                    public.id('member', 0), NULL;
            INSERT INTO subjects (organization_id, person_id) SELECT '{0}', public.id('person', n) FROM one;
            INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                    session_id, issuer_id, auth_time, methods)
                SELECT public.id('sign-in', n), public.id('organization', own), '{1}',
                    public.id('member', n), public.id('person', n), public.id('session', n), i.id, now(),
                    '{{passkey}}' FROM one, issuers i",
            a.organization, a.app
        );
        fixture.database.run(sql).await;
    }

    /// Whatever an owner takes from its app takes it from the people of every organization that has it:
    /// they are out at once, and the app is told of each of them.
    #[tokio::test]
    async fn what_an_owner_takes_from_its_app_ends_the_sign_ins_of_every_organization() {
        // Those who are out, of the one with two ways in and one in each of three organizations.
        for (what, out) in [
            ("role", "1 2 3"),
            ("closed", "0 1"),
            ("off", "0 1 2 3"),
            ("removed", "0 1 2 3"),
        ] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            tell_all(&fixture).await;
            serve_many(&fixture, 3).await;
            let ids = |which: &str, of: &str| {
                format!(
                    "SELECT coalesce(string_agg(n::text, ' ' ORDER BY n), '') FROM generate_series(0, 3) n
                    JOIN app_sessions s ON s.id = public.id('sign-in', n) WHERE {which} {of}"
                )
            };
            let is_over = ids("sign_in_is_over(s)", "");
            assert_eq!(fixture.database.value(&is_over).await, "", "{what}");
            let app = Ref::Id(a.app);
            let (by, id) = (Acting::operator(a.organization), async |of: &str| {
                let id = fixture
                    .database
                    .value(format!("public.id('{of}', {})", u8::from(of != "role")));
                id.await.parse::<Uuid>().unwrap()
            });
            let done = match what {
                "role" => {
                    let role = Ref::Id(RoleId::from_uuid(id("role").await));
                    store
                        .remove_app_role(&by, &app, &role, None)
                        .await
                        .map(drop)
                }
                "closed" => {
                    let to = OrganizationId::from_uuid(id("organization").await);
                    store.close_app(&by, &app, to).await.map(drop)
                }
                "off" => {
                    let off = AppChange {
                        enabled: Some(false),
                        ..AppChange::default()
                    };
                    let turned = store.change_app(&by, &app, None, &off, now());
                    turned.await.map(drop)
                }
                _ => store.remove_app(&by, &app, None).await.map(drop),
            };
            assert_eq!(done, Ok(()), "{what}");
            assert_eq!(fixture.database.value(&is_over).await, out, "{what}");
            fixture.write_ends().await;
            let written = ids("s.ended_at IS NOT NULL", "");
            assert_eq!(fixture.database.value(written).await, out, "{what}");
            // Each is told once, in the name of the organization that it is about.
            let told = ids(
                "1 = (SELECT count(*) FROM jobs j WHERE j.kind = 'tell_signed_out'",
                "AND j.organization_id = s.organization_id AND j.data ->> 'sign_in' = s.sid::text)",
            );
            assert_eq!(fixture.database.value(told).await, out, "{what}");
            // The owner's own had no such role.
            let own = format!(
                "SELECT sign_in_is_over(s) FROM app_sessions s WHERE id = '{}'",
                a.member.app_session
            );
            let own = fixture.database.value(own).await;
            assert_eq!(own == "true", matches!(what, "off" | "removed"), "{what}");
        }
    }

    /// That an app was queued counts for that transaction and not for the next on the same connection.
    #[tokio::test]
    async fn what_ends_is_queued_once_in_a_transaction_and_again_in_the_next() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let own = crate::scope::InOrganization::from(a.organization);
        let mut tx = fixture.store.begin(own).await.unwrap();
        for one in [&a.member, &a.shared] {
            let way = Gives::GroupMember(a.group, one.membership);
            let _ = tx.end_what_rests_on(way).await.unwrap();
        }
        let queued = "SELECT count(*) FROM jobs WHERE kind = 'end_sign_ins_to_app'";
        let queued: i64 = sqlx::query_scalar(queued)
            .fetch_one(tx.connection())
            .await
            .unwrap();
        assert_eq!(queued, 1);
        let known = "SELECT coalesce(current_setting('hallkeep.queued', true), '')";
        let mut now_known = Vec::new();
        for end in ["SAVEPOINT here", "COMMIT"] {
            tx.connection().execute(end).await.unwrap();
            let known = sqlx::query_scalar(known).fetch_one(tx.connection());
            let known: String = known.await.unwrap();
            now_known.push(known.trim().to_owned());
        }
        assert_eq!(now_known, [a.app.to_string(), String::new()]);
    }

    /// Whoever leaves while something else ends what they had waits for that, and then leaves.
    #[tokio::test]
    async fn somebody_leaves_while_their_access_is_taken() {
        let fixture = Fixture::create().await;
        let (a, me) = (&fixture.a, &fixture.a.member);
        let mut takes = fixture.database.superuser().await;
        let take = format!(
            "BEGIN; UPDATE admissions SET ended_at = now() - interval '1 minute'
            WHERE membership_id = '{}' AND ended_at IS NULL",
            me.membership
        );
        takes.execute(AssertSqlSafe(take)).await.unwrap();
        let by = acting(a);
        let leaves = end_membership(&fixture.store, &by, me.membership);
        let taken = async {
            fixture.database.until_one_waits().await;
            takes.execute("COMMIT").await.unwrap();
        };
        let (left, ()) = tokio::join!(leaves, taken);
        assert_eq!(left, Ok(()));
    }

    /// Only the functions of migration 0009 go by this name, and it opens nothing more than they need.
    #[tokio::test]
    async fn the_scope_that_ends_sign_ins_may_do_no_more_than_that() {
        let fixture = Fixture::create().await;
        assert!(System::ALL.iter().all(|purpose| purpose.name() != "ending"));
        let mut tx = fixture.store.begin(System::Jobs).await.unwrap();
        let scope = "SET LOCAL hallkeep.system = 'ending'";
        tx.connection().execute(scope).await.unwrap();
        let policies = "SELECT string_agg(concat_ws(' ', tablename, cmd), ', '
                ORDER BY tablename, cmd) FROM pg_policies
            WHERE schemaname = 'hallkeep' AND policyname LIKE 'ending%'";
        assert_eq!(
            fixture.database.value(policies).await,
            "access SELECT, admissions ALL, app_organizations SELECT, app_organizations UPDATE, app_person_ids SELECT, app_person_ids UPDATE, app_sessions SELECT, app_sessions UPDATE, \
            apps SELECT, auth_codes SELECT, auth_codes UPDATE, departure_apps SELECT, departure_apps UPDATE, \
            departures SELECT, front_checks SELECT, group_members SELECT, jobs INSERT, last_opened INSERT, \
            last_opened SELECT, last_opened UPDATE, last_told INSERT, last_told SELECT, last_told UPDATE, \
            log_to_read DELETE, log_to_read SELECT, log_to_read UPDATE, oidc_connections SELECT, refresh_tokens SELECT, \
            refresh_tokens UPDATE, removed_apps INSERT, removed_apps SELECT, sessions SELECT, silent_lines DELETE, \
            silent_lines SELECT, subjects SELECT"
        );
        for hidden in [
            "people",
            "session_presence",
            "session_proofs",
            "keys",
            "groups",
            "memberships",
            "jobs",
        ] {
            let count = AssertSqlSafe(format!("SELECT count(*) FROM {hidden}"));
            let count: i64 = sqlx::query_scalar(count)
                .fetch_one(tx.connection())
                .await
                .unwrap();
            assert_eq!(count, 0, "{hidden}");
        }
        let mail = "INSERT INTO jobs (id, kind, key) VALUES (gen_random_uuid(), 'send_mail', 'x')";
        let refused = tx.connection().execute(mail).await.unwrap_err();
        assert_eq!(
            refused.into_database_error().unwrap().code().unwrap(),
            "42501"
        );
    }

    /// Someone takes what lets them into an app that they are signed in to, and signs out at the same
    /// moment. Whoever ends sign-ins takes the person first, and then what their sign-ins rest on.
    #[tokio::test]
    async fn whoever_ends_their_own_sign_in_does_not_wait_for_their_signing_out() {
        for leaves in [false, true] {
            let mut came_of_it = Vec::new();
            while came_of_it.last() != Some(&(Ok(()), Ok(()))) {
                assert!(came_of_it.len() < 5, "{leaves}: {came_of_it:?}");
                came_of_it.push(end_and_sign_out_at_once(leaves).await);
            }
        }
    }

    /// What came of the change and of the signing out. Both are done only if both waited at once. The
    /// change lets go of its locks after four seconds and tries again right after. On a machine that is
    /// held up for so long the signing out can come in between, and then the change is refused, since
    /// its session is over. Nor may there be a deadlock then.
    async fn end_and_sign_out_at_once(leaves: bool) -> (Result<()>, Result<()>) {
        let fixture = Fixture::create().await;
        let (a, me) = (&fixture.a, &fixture.a.admin);
        let only_way = format!(
            "INSERT INTO group_members (organization_id, group_id, membership_id)
                    VALUES ('{0}', '{1}', '{2}');
                DELETE FROM access WHERE membership_id = '{2}'",
            a.organization, a.group, me.membership
        );
        fixture.database.run(only_way).await;
        let mut copies = Vec::new();
        for _ in 0..2 {
            copies.push(open(&fixture.database.url()).await);
        }
        let passkey = Proven::SecondStep(SecondStep::Totp);
        let session = copies[0]
            .step_up(me.person, me.session, passkey, [5; 32], now())
            .await
            .unwrap()
            .unwrap();
        let by = decide_inside(&copies[0], me.person, a.organization, session, now()).await;
        let by = by.unwrap().unwrap();

        let mut holder = fixture.database.superuser().await;
        let hold = format!(
            "BEGIN; SELECT FROM admissions WHERE membership_id = '{}' FOR UPDATE",
            me.membership.as_uuid()
        );
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let (group, is_over) = (Ref::Id(a.group), Cell::new(false));
        let change = async {
            let changed = if leaves {
                let left = copies[0].remove_from_group(&by, &group, me.membership);
                left.await.map(drop)
            } else {
                copies[0].remove_group(&by, &group).await.map(drop)
            };
            is_over.set(true);
            changed
        };
        let ending = async {
            fixture.database.until_waiting(1, || is_over.get()).await;
            copies[1].end_session(me.person, session, now()).await
        };
        let release = async {
            fixture.database.until_waiting(2, || is_over.get()).await;
            holder.execute("ROLLBACK").await.unwrap();
        };
        let (changed, ended, ()) = tokio::join!(change, ending, release);
        for copy in copies {
            copy.pool.close().await;
            copy.changing.pool.close().await;
        }
        let deadlocks = "SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()";
        assert_eq!(fixture.database.value(deadlocks).await, "0", "{leaves}");
        (changed, ended)
    }
}
