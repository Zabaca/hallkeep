//! Refresh tokens, and the ends of sign-ins to apps (ticket 11).

use hallkeep_core::{
    ASKED_TWICE_WITHIN, AppId, AppSessionId, AppSignIn, CodeOf, Event, Mention, NewRefresh,
    OrganizationId, PersonId, Place, RefreshRow, Refreshed, Tokens,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::oidc::{code_of, sign_in};
use crate::scope::{AsPerson, InOrganization, System, Tx};

/// What a refresh token is that could not be used.
enum Spent {
    /// It was used a moment ago, and the one that took its place was not.
    JustNow,
    Used,
    Expired,
    Over,
}

impl Tokens for Store {
    async fn give_refresh_token(
        &self,
        sign_in: &AppSignIn,
        new: NewRefresh,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let given = self.as_person(sign_in.of.person, |mut tx| async move {
            // It comes first, as for whoever ends the sign-in.
            tx.hold_app_session(sign_in.app_session).await?;
            tx.add_refresh_token(sign_in, new, now).await?;
            Ok((tx, ()))
        });
        match given.await {
            Ok(()) => Ok(true),
            // Nothing is added to what has ended.
            Err(Error::Reference) => Ok(false),
            Err(error) => Err(error),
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
        let next = &next;
        self.system(System::FindToken, |mut tx| async move {
            let row = tx.find_refresh_token(&hash).await?;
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
            tx.hold_app_session(app_session).await?;
            let old: Vec<u8> = row.try_get("salt")?;
            let Ok(old) = <[u8; 32]>::try_from(old) else {
                return Err(Error::Refused {
                    state: "salt".to_owned(),
                });
            };
            let taken = NewRefresh {
                hash: next(&old),
                salt,
            };
            let profile = tx.profile(owner).await?;
            let sign_in = sign_in(&row, of, app_session, profile)?;
            let refreshed = if tx.use_refresh_token(&hash, now).await? {
                tx.add_refresh_token(&sign_in, taken, now).await?;
                Refreshed::Given(Box::new(sign_in), old)
            } else {
                match tx.why_spent(&hash, &taken.hash, now).await? {
                    Spent::JustNow => Refreshed::Given(Box::new(sign_in), old),
                    Spent::Expired => Refreshed::Expired(of),
                    Spent::Over => Refreshed::Over(of),
                    Spent::Used if tx.end_app_session(app_session, now).await? => {
                        Refreshed::Replayed(of)
                    }
                    Spent::Used => Refreshed::Over(of),
                }
            };
            Ok((tx, refreshed))
        })
        .await
    }

    async fn sign_out_of_app(
        &self,
        person: PersonId,
        app_session: AppSessionId,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.as_person(person, |mut tx| async move {
            let row = sqlx::query(
                "SELECT s.organization_id, s.membership_id, a.id, a.name::text, a.title::text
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
                membership: hallkeep_core::MembershipId::from_uuid(row.try_get("membership_id")?),
            };
            // It is hidden from them when their membership or its access ended, and the sign-in with it.
            if let Some(id) = row.try_get("id")? {
                let app = Mention {
                    id: AppId::from_uuid(id),
                    name: row.try_get("name")?,
                    title: row.try_get("title")?,
                };
                let event = Event::AppSignedOut { app };
                tx.record(Some(place), None, &event).await?;
            }
            Ok((tx, true))
        })
        .await
    }

    async fn refresh_token(&self, hash: [u8; 32]) -> Result<Option<RefreshRow>> {
        self.system(System::FindToken, |mut tx| async move {
            let row = tx.find_refresh_token(&hash).await?;
            let row = row.as_ref().map(refresh_row).transpose()?;
            Ok((tx, row))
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
    async fn find_refresh_token(&mut self, hash: &[u8; 32]) -> Result<Option<PgRow>> {
        let row = sqlx::query(
            "SELECT t.person_id, t.organization_id, t.app_id, t.app_session_id, s.sid, t.scopes,
                t.id_token_claims, t.userinfo_claims, t.salt, t.expires_at,
                t.used_at IS NULL AND t.revoked_at IS NULL AS is_unused
            FROM refresh_tokens t JOIN app_sessions s ON s.id = t.app_session_id
            WHERE t.hash = $1",
        )
        .bind(hash.as_slice())
        .fetch_optional(self.connection())
        .await?;
        Ok(row)
    }
}

impl Tx<AsPerson> {
    /// Refused with [`Error::Reference`] when the sign-in has ended, or is not there. Whoever asks
    /// holds it, so that it does not end after this looked.
    async fn add_refresh_token(
        &mut self,
        of: &AppSignIn,
        new: NewRefresh,
        now: OffsetDateTime,
    ) -> Result<()> {
        let row = self.app_session_row(of.app_session).await?;
        let Some((app, row)) = row.filter(|(_, row)| row.ended_at.is_none()) else {
            return Err(Error::Reference);
        };
        let ends_at = row.ends_at(&self.belongs_to().await?);
        sqlx::query(
            "INSERT INTO refresh_tokens (hash, organization_id, person_id, app_id, app_session_id,
                scopes, id_token_claims, userinfo_claims, salt, created_at, expires_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(new.hash.as_slice())
        .bind(row.organization.as_uuid())
        .bind(self.person())
        .bind(app.as_uuid())
        .bind(of.app_session.as_uuid())
        .bind(&of.scopes)
        .bind(&of.claims.id_token)
        .bind(&of.claims.userinfo)
        .bind(new.salt.as_slice())
        .bind(now)
        .bind(ends_at)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Of any number of tries at once, one gets it: see [`Tx::use_auth_code`].
    async fn use_refresh_token(&mut self, hash: &[u8; 32], now: OffsetDateTime) -> Result<bool> {
        let used = sqlx::query(
            "UPDATE refresh_tokens SET used_at = $3
            WHERE person_id = $1 AND hash = $2 AND used_at IS NULL AND revoked_at IS NULL
                AND expires_at > $3",
        )
        .bind(self.person())
        .bind(hash.as_slice())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(used.rows_affected() == 1)
    }

    /// Why a refresh token could not be used, by now: also because of another use at the same moment.
    async fn why_spent(
        &mut self,
        hash: &[u8; 32],
        next: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<Spent> {
        let row = sqlx::query(
            "SELECT used_at, revoked_at IS NOT NULL AS revoked, EXISTS (
                SELECT FROM refresh_tokens n WHERE n.person_id = $1 AND n.hash = $3
                    AND n.used_at IS NULL AND n.revoked_at IS NULL AND n.expires_at > $4) AS waits
            FROM refresh_tokens WHERE person_id = $1 AND hash = $2",
        )
        .bind(self.person())
        .bind(hash.as_slice())
        .bind(next.as_slice())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        // One that is gone was removed because its time was over.
        let Some(row) = row else {
            return Ok(Spent::Expired);
        };
        if row.try_get("revoked")? {
            return Ok(Spent::Over);
        }
        let used_at: Option<OffsetDateTime> = row.try_get("used_at")?;
        let waits: bool = row.try_get("waits")?;
        Ok(match used_at {
            None => Spent::Expired,
            Some(used_at) if waits && now - used_at < ASKED_TWICE_WITHIN => Spent::JustNow,
            Some(_) => Spent::Used,
        })
    }
}

impl Tx<InOrganization> {
    /// The last step of every change that takes something away ([`Store::take_away`]), so that what
    /// ends access need not know of the sign-ins to apps that rest on it. Those of people who may not
    /// open the app any more end here, and those to an app that is turned off. Their apps are told by
    /// the database, as with every other end (migration 0009).
    ///
    /// [`Store::take_away`]: crate::Store
    pub(crate) async fn tell_apps_of_ends(&mut self) -> Result<()> {
        self.confirm_before_ends().await?;
        sqlx::query("SELECT end_sign_ins_without_access(now())")
            .execute(self.connection())
            .await?;
        self.told().await
    }

    /// The same for what removes the sign-ins themselves, which comes here before it does: every
    /// sign-in to the app ends, or with `at` those of one organization that it was open to. From here
    /// on none begins.
    pub(crate) async fn tell_before_removal(
        &mut self,
        app: AppId,
        at: Option<OrganizationId>,
    ) -> Result<()> {
        self.confirm_before_ends().await?;
        // This transaction does not see the sign-ins of other organizations.
        sqlx::query("SELECT end_sign_ins_to_app($1, $2, now())")
            .bind(app.as_uuid())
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
    async fn told(&mut self) -> Result<()> {
        #[cfg(test)]
        sqlx::query("SELECT set_config('hallkeep.told', 'true', true)")
            .execute(self.connection())
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        AccessId, Acting, AppChange, ClaimsAsked, Connections, Management, Proven, Ref, SecondStep,
        Sessions, SignedInBy, decide_again, decide_inside,
    };
    use sqlx::{AssertSqlSafe, Executor};
    use time::Duration;
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::{Fixture, Member, Side, end_membership};

    const FIRST: [u8; 32] = [1; 32];
    const SALT: [u8; 32] = [16; 32];

    /// As the database keeps it, so that a limit can be met exactly.
    fn now() -> OffsetDateTime {
        let now = OffsetDateTime::now_utc();
        now - Duration::nanoseconds(i64::from(now.nanosecond() % 1000))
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

    /// The fixture's sign-in to its app, of which the app has exchanged the code.
    async fn signed_in(fixture: &Fixture, side: &Side, member: &Member) -> AppSignIn {
        let id = member.app_session;
        let database = &fixture.database;
        let used = "UPDATE auth_codes SET used_at = now() WHERE app_session_id";
        database.run(format!("{used} = '{id}'")).await;
        let sid = format!("SELECT sid FROM app_sessions WHERE id = '{id}'");
        let profile = fixture.store.profile(member.person, side.organization);
        AppSignIn {
            of: CodeOf {
                person: member.person,
                organization: side.organization,
                sid: database.value(sid).await.parse().unwrap(),
            },
            app_session: id,
            profile: profile.await.unwrap(),
            scopes: vec!["openid".to_owned(), "offline_access".to_owned()],
            claims: ClaimsAsked {
                id_token: vec!["groups".to_owned()],
                userinfo: vec!["email".to_owned()],
            },
        }
    }

    async fn give(store: &Store, sign_in: &AppSignIn) -> bool {
        let new = NewRefresh {
            hash: FIRST,
            salt: SALT,
        };
        store.give_refresh_token(sign_in, new, now()).await.unwrap()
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
        assert_eq!(given, Refreshed::Given(Box::new(sign_in.clone()), SALT));
        let second = after(FIRST)(&SALT);
        let given = send(store, a, second, 64, now()).await;
        assert_eq!(given, Refreshed::Given(Box::new(sign_in.clone()), [32; 32]));
        let used = store.refresh_token(second).await.unwrap().unwrap();
        assert!(!used.is_unused);
        // It lasts no longer for being used: the organization's longest time counts from the sign-in.
        let third = store.refresh_token(after(second)(&[32; 32])).await.unwrap();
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
        let given = Refreshed::Given(Box::new(sign_in.clone()), SALT);
        let last = ASKED_TWICE_WITHIN - Duration::SECOND;
        for (salt, at) in [(32, Duration::ZERO), (33, Duration::SECOND), (34, last)] {
            assert_eq!(send(store, a, FIRST, salt, start + at).await, given);
        }
        // The next is the one that was made first, and there is no other.
        let tokens = format!(
            "SELECT count(*) FROM refresh_tokens WHERE revoked_at IS NULL AND used_at IS NULL
                AND octet_length(salt) = 32 AND app_session_id = '{}'",
            sign_in.app_session
        );
        assert_eq!(fixture.database.value(tokens).await, "1");
        assert!(is_open(&fixture, &sign_in).await);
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
            let next = after(FIRST)(&SALT);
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
            for hash in [FIRST, next, after(next)(&[32; 32])] {
                let over = send(store, a, hash, 65, start).await;
                let known = use_next || hash != after(next)(&[32; 32]);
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
            let other = Store::open(&fixture.database.url()).await.unwrap();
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
                tasks.spawn(async move {
                    let next = after(FIRST);
                    store
                        .refresh(app, owner, FIRST, next, [number; 32], at)
                        .await
                });
            }
            let answers: Vec<_> = tasks.join_all().await;
            let count = |is: fn(&Refreshed) -> bool| {
                answers.iter().flatten().filter(|answer| is(answer)).count()
            };
            let given = count(|one| matches!(one, Refreshed::Given(_, SALT)));
            let replayed = count(|one| matches!(one, Refreshed::Replayed(_)));
            let over = count(|one| matches!(one, Refreshed::Over(_)));
            assert_eq!(given + replayed + over, 50, "{answers:?}");
            let alive = format!(
                "SELECT count(*) FROM refresh_tokens WHERE app_session_id = '{}'
                    AND octet_length(salt) = 32 AND used_at IS NULL AND revoked_at IS NULL",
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
            "SELECT string_agg(concat_ws(' ', actor, details #>> '{{app,title}}'), ', ')
            FROM audit_log WHERE kind = 'app_signed_out' AND organization_id = '{}'
                AND actor_id = '{}'",
            a.organization,
            a.member.membership.as_uuid()
        );
        assert_eq!(fixture.database.value(log).await, "person Wiki");
    }

    /// What ends a sign-in to an app, whoever does it.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum End {
        SignedOut,
        Membership,
        Access,
        Disabled,
        AppTurnedOff,
        AppRemoved,
    }

    impl End {
        const ALL: [Self; 6] = [
            Self::SignedOut,
            Self::Membership,
            Self::Access,
            Self::Disabled,
            Self::AppTurnedOff,
            Self::AppRemoved,
        ];

        async fn happens(self, fixture: &Fixture) {
            let (store, a) = (&fixture.store, &fixture.a);
            let (me, app) = (&a.member, Ref::Id(a.app));
            let operator = Acting::operator(a.organization);
            match self {
                Self::SignedOut => store.end_session(me.person, me.session, now()).await,
                Self::Membership => end_membership(store, &operator, me.membership).await,
                Self::Access => {
                    let id = format!("SELECT id FROM access WHERE group_id = '{}'", a.group);
                    let id = fixture.database.value(id).await.parse().unwrap();
                    let removed = store.remove_grant(&operator, AccessId::from_uuid(id));
                    removed.await.map(drop)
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
                let told = told(&fixture).await;
                let sid = sign_in.of.sid.to_string();
                assert_eq!(told.contains(&sid), exchanged, "{end:?}: {told}");
                assert_eq!(told.matches(&sid).count(), usize::from(exchanged));
                assert!(!is_open(&fixture, &sign_in).await, "{end:?}");
                let sent = send(store, a, FIRST, 32, now()).await;
                let over = match end {
                    End::AppRemoved => Refreshed::Unknown,
                    _ => Refreshed::Over(sign_in.of),
                };
                assert_eq!(sent, over, "{end:?}");
                assert!(!give(store, &sign_in).await, "{end:?}");
            }
        }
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
        for end in End::ALL {
            for (settings, holds) in [
                ("offline_access = true, outlasts_sign_out = true", true),
                ("offline_access = true, outlasts_sign_out = true", false),
                ("offline_access = false, outlasts_sign_out = true", true),
                ("offline_access = true, outlasts_sign_out = false", true),
            ] {
                let fixture = Fixture::create().await;
                let (store, a) = (&fixture.store, &fixture.a);
                tell_all(&fixture).await;
                let sign_in = signed_in(&fixture, a, &a.member).await;
                // The fixture's own.
                let set = format!(
                    "UPDATE oidc_connections SET {settings};
                    UPDATE refresh_tokens SET revoked_at = coalesce(revoked_at, now())"
                );
                fixture.database.run(set).await;
                if holds {
                    assert!(give(store, &sign_in).await);
                }
                end.happens(&fixture).await;
                let outlasts = end == End::SignedOut
                    && holds
                    && settings == "offline_access = true, outlasts_sign_out = true";
                let what = format!("{end:?} {settings} {holds}");
                assert_eq!(is_open(&fixture, &sign_in).await, outlasts, "{what}");
                assert!(
                    told(&fixture).await.contains(&sign_in.of.sid.to_string()),
                    "{what}"
                );
                let sent = send(store, a, FIRST, 32, now()).await;
                assert_eq!(matches!(sent, Refreshed::Given(..)), outlasts, "{what}");
            }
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

    #[tokio::test]
    async fn an_owner_ends_the_sign_ins_to_its_app_of_everyone_it_serves_and_no_others() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        tell_all(&fixture).await;
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        // B's member signs in to A's app, and their own.
        let there = AppSessionId::new();
        let sign_in = format!(
            "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                session_id, issuer_id, auth_time, methods)
            SELECT '{there}', organization_id, '{}', membership_id, person_id, session_id,
                issuer_id, auth_time, methods FROM app_sessions WHERE id = '{}'",
            a.app, b.member.app_session
        );
        fixture.database.run(sign_in).await;
        let subject = format!(
            "INSERT INTO subjects (organization_id, person_id) VALUES ('{}', '{}')",
            a.organization,
            b.member.person.as_uuid()
        );
        fixture.database.run(subject).await;
        let open = async |id: AppSessionId| {
            let open = format!("SELECT ended_at IS NULL FROM app_sessions WHERE id = '{id}'");
            fixture.database.value(open).await == "true"
        };
        let end = async |by, app, at| {
            let mut tx = store.begin(InOrganization::from(by)).await.unwrap();
            tx.tell_before_removal(app, at).await.unwrap();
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
        for at in [None, Some(a.organization), Some(b.organization)] {
            end(b.organization, a.app, at).await;
            assert!(open(a.member.app_session).await && open(there).await);
        }
        end(a.organization, a.app, Some(b.organization)).await;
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
        let sign_in = format!(
            "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                session_id, issuer_id, auth_time, methods)
            SELECT '{there}', organization_id, '{}', membership_id, person_id, session_id,
                issuer_id, auth_time, methods FROM app_sessions WHERE id = '{}';
            INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{}', '{0}', '{}')",
            b.app,
            a.member.app_session,
            a.organization,
            a.member.membership.as_uuid()
        );
        fixture.database.run(sign_in).await;
        let open = format!("SELECT ended_at IS NULL FROM app_sessions WHERE id = '{there}'");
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
            "app_sessions SELECT, app_sessions UPDATE, apps SELECT, auth_codes SELECT, \
            auth_codes UPDATE, jobs INSERT, oidc_connections SELECT, refresh_tokens SELECT, \
            refresh_tokens UPDATE, subjects SELECT"
        );
        for hidden in [
            "people",
            "sessions",
            "keys",
            "access",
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

    /// Someone turns off an app that they are signed in to, and signs out at the same moment. Each
    /// wants the person and the sign-in, and both take the person first.
    #[tokio::test]
    async fn whoever_ends_their_own_sign_in_does_not_wait_for_their_signing_out() {
        for remove in [false, true] {
            let fixture = Fixture::create().await;
            let (a, me) = (&fixture.a, &fixture.a.admin);
            let mut copies = Vec::new();
            for _ in 0..2 {
                copies.push(Store::open(&fixture.database.url()).await.unwrap());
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
                "BEGIN; SELECT FROM app_sessions WHERE id = '{}' FOR UPDATE",
                me.app_session
            );
            holder.execute(AssertSqlSafe(hold)).await.unwrap();
            let app = Ref::Id(a.app);
            let change = async {
                if remove {
                    copies[0].remove_app(&by, &app, None).await.map(drop)
                } else {
                    let off = AppChange {
                        enabled: Some(false),
                        ..AppChange::default()
                    };
                    let turned = copies[0].change_app(&by, &app, None, &off, now());
                    turned.await.map(drop)
                }
            };
            let ending = async {
                fixture.database.until_one_waits().await;
                copies[1].end_session(me.person, session, now()).await
            };
            let release = async {
                fixture.database.until_waiting(2).await;
                holder.execute("ROLLBACK").await.unwrap();
            };
            let (changed, ended, ()) = tokio::join!(change, ending, release);
            assert_eq!((changed, ended), (Ok(()), Ok(())), "{remove}");
            for copy in copies {
                copy.pool.close().await;
                copy.changing.pool.close().await;
            }
            let deadlocks =
                "SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()";
            assert_eq!(fixture.database.value(deadlocks).await, "0", "{remove}");
        }
    }
}
