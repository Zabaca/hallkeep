//! Apps that sign people in with OpenID Connect: whom a request comes from, and codes from the making
//! to the end.

use std::collections::HashMap;

use hallkeep_core::provisioning::compared;
use hallkeep_core::{
    AgainstTheApp, AppId, AppSessionId, AppSignIn, AskedAt, CameAs, CameFrom, ClaimsAsked,
    CodeIssued, CodeOf, CodeRow, CodeTaken, ConnectedApp, Connections, EmailTold, EndedBy, Event,
    Granted, KnownSignIn, Mention, NewCode, OrganizationId, PersonId, Profile, RequestId,
    SessionId, back_address, is_back_address,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::{name_in, name_part_in};
use crate::error::{Error, Result};
use crate::scope::{AsPerson, InOrganization, System, Tx};
use crate::tries::ToNote;
use crate::turns::{Caller, Kept};

impl Store {
    async fn connected_apps(self, ids: Vec<String>) -> Result<HashMap<String, ConnectedApp>> {
        let ids = &ids;
        self.system(System::FindApp, |mut tx| async move {
            let rows = sqlx::query(
                "SELECT a.id, a.name::text, a.title::text, a.organization_id, c.client_id, c.client_secret_hash,
                    c.pkce_required, c.redirect_addresses, c.logout_addresses, c.groups_in_id_token,
                    c.profile_in_id_token, c.offline_access, f.host AS front_host
                FROM oidc_connections c
                JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
                LEFT JOIN front_checks f
                    ON f.organization_id = c.organization_id AND f.app_id = c.app_id
                WHERE c.client_id = ANY($1)",
            )
            .bind(ids)
            .fetch_all(tx.connection())
            .await?;
            let apps = rows.iter().map(|row| {
                let app = connected_app(row)?;
                Ok((app.client_id.clone(), app))
            });
            let apps = apps.collect::<Result<_>>()?;
            Ok((tx, apps))
        })
        .await
    }

    /// Those of these on which an app that is turned on has a redirect address.
    async fn origins(self, origins: Vec<String>) -> Result<HashMap<String, ()>> {
        let origins = &origins;
        self.system(System::FindApp, |mut tx| async move {
            // Where Postgres last counted few apps, it would go through all of them for each connection.
            sqlx::query("SELECT set_config('enable_nestloop', 'off', true)")
                .execute(tx.connection())
                .await?;
            // An origin is all before the path, so each address is held against all of them at once.
            let found: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT origin FROM oidc_connections c
                JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
                CROSS JOIN unnest(c.redirect_addresses) AS address
                CROSS JOIN substring(address FROM '^[^:/?]+://[^/?]+') AS origin
                WHERE a.disabled_at IS NULL AND origin = ANY($1)
                    AND address !~ '^https?://[^/]+/_hallkeep/back$'",
            )
            .bind(origins)
            .fetch_all(tx.connection())
            .await?;
            let found = found.into_iter().map(|origin| (origin, ()));
            Ok((tx, found.collect()))
        })
        .await
    }

    /// Which of these are codes, whether they still work or not, and for which sign-in.
    async fn codes(self, hashes: Vec<[u8; 32]>) -> Result<HashMap<[u8; 32], FoundCode>> {
        let hashes: &Vec<&[u8]> = &hashes.iter().map(|hash| &hash[..]).collect();
        self.system(System::FindToken, |mut tx| async move {
            let rows = sqlx::query(
                "SELECT c.hash::bytea, c.person_id, c.organization_id, c.app_id, c.app_session_id, s.sid
                FROM auth_codes c JOIN app_sessions s ON s.id = c.app_session_id
                WHERE c.hash = ANY($1)",
            )
            .bind(hashes)
            .fetch_all(tx.connection())
            .await?;
            let found = rows.iter().map(|row| {
                let found = FoundCode {
                    of: code_of(row)?,
                    app: AppId::from_uuid(row.try_get("app_id")?),
                    app_session: AppSessionId::from_uuid(row.try_get("app_session_id")?),
                };
                Ok((row.try_get("hash")?, found))
            });
            let found = found.collect::<Result<_, sqlx::Error>>()?;
            Ok((tx, found))
        })
        .await
    }

    async fn app_sessions(self, sids: Vec<Uuid>) -> Result<HashMap<Uuid, FoundSignIn>> {
        let sids = &sids;
        self.system(System::FindToken, |mut tx| async move {
            let rows = sqlx::query(
                "SELECT sid, person_id, organization_id, id, app_id, session_id, asked_userinfo
                FROM app_sessions WHERE sid = ANY($1)",
            )
            .bind(sids)
            .fetch_all(tx.connection())
            .await?;
            let found = rows.iter().map(|row| {
                let session: Option<Uuid> = row.try_get("session_id")?;
                let found = FoundSignIn {
                    person: PersonId::from_uuid(row.try_get("person_id")?),
                    through: OrganizationId::from_uuid(row.try_get("organization_id")?),
                    app: AppId::from_uuid(row.try_get("app_id")?),
                    app_session: AppSessionId::from_uuid(row.try_get("id")?),
                    session: session.map(SessionId::from_uuid),
                    asked_userinfo: row.try_get("asked_userinfo")?,
                };
                Ok((row.try_get("sid")?, found))
            });
            let found = found.collect::<Result<_>>()?;
            Ok((tx, found))
        })
        .await
    }
}

/// What a code was given for, whether it still works or not.
#[derive(Clone, Copy)]
pub(crate) struct FoundCode {
    of: CodeOf,
    app: AppId,
    app_session: AppSessionId,
}

/// A sign-in to an app, over or not.
#[derive(Clone, Copy)]
pub(crate) struct FoundSignIn {
    person: PersonId,
    through: OrganizationId,
    app: AppId,
    app_session: AppSessionId,
    session: Option<SessionId>,
    asked_userinfo: Option<bool>,
}

impl Connections for Store {
    fn asked_by(&self, app: AppId) -> Self {
        Self {
            asked_by: self.asked_by.or(Some(app)),
            ..self.clone()
        }
    }

    fn in_one_turn(&self) -> Self {
        Self {
            kept: Some(Kept::default()),
            ..self.clone()
        }
    }

    async fn connected_app(&self, client_id: &str) -> Result<Option<ConnectedApp>> {
        let id = client_id.to_owned();
        self.together(|store| &store.pages.apps, id, Self::connected_apps)
            .await
    }

    async fn last_chosen(&self, person: PersonId, app: AppId) -> Result<Option<OrganizationId>> {
        self.as_person(person, |mut tx| async move {
            let sql = "SELECT chosen FROM last_chosen WHERE person_id = $1 AND app_id = $2";
            let chosen: Option<Uuid> = sqlx::query_scalar(sql)
                .bind(person.as_uuid())
                .bind(app.as_uuid())
                .fetch_optional(tx.connection())
                .await?;
            Ok((tx, chosen.map(OrganizationId::from_uuid)))
        })
        .await
    }

    async fn is_origin_of_an_app(&self, origin: &str) -> Result<bool> {
        let origin = origin.to_owned();
        let is = self.together(|store| &store.pages.origins, origin, Self::origins);
        Ok(is.await?.is_some())
    }

    async fn issue_code(
        &self,
        granted: Granted,
        code: &NewCode,
        now: OffsetDateTime,
    ) -> Result<CodeIssued> {
        let granted = &granted;
        let session = granted.session().map(SessionId::as_uuid);
        let browser = Caller::SignedIn(session.unwrap_or_default());
        let (store, turn) = self.for_person(granted.person(), browser).await?;
        let issued = store.as_person(granted.person(), |mut tx| async move {
            // First what can turn out to be over, so that nothing has to be taken back.
            let Some(session) = tx.holds_session(granted).await? else {
                return Ok((tx, CodeIssued::SessionOver));
            };
            let mut claims = code.claims.id_token.iter().chain(&code.claims.userinfo);
            let email = if claims.any(|claim| claim == "email") {
                tx.email_told(granted.place().organization).await?
            } else {
                None
            };
            // Everybody, whatever is known of the address and whether or not there is a way to show it here.
            // Whoever writes the address runs the app too, and would learn it from who is asked.
            if code.may_ask
                && email == Some(EmailTold::NotSaid)
                && !tx.leaves_address_out(session, granted.app().id).await?
            {
                return Ok((tx, CodeIssued::AddressNotSaid));
            }
            if let Some((request, browser)) = &code.answers {
                let mut before = tx.enter(System::SignIn).await?;
                let answered = before.answer_request(*request, browser, now).await?;
                tx = before.as_person(granted.person()).await?;
                if !answered {
                    return Ok((tx, CodeIssued::RequestOver));
                }
            }
            let session = tx.start_app_session(granted).await?;
            let (session, sid) = session.ok_or(Error::Reference)?;
            tx.create_subject(granted.app_owner()).await?;
            tx.create_code(granted, session, code).await?;
            tx.came_through(granted.app().id, granted.place().organization)
                .await?;
            let (mut tx, login) = tx.login_of(granted).await?;
            let event = Event::AppOpened {
                app: granted.app().clone(),
                scopes: code.scopes.clone(),
                email,
                sign_in: Some(sid),
                with: granted.proofs().iter().map(|proof| proof.proven).collect(),
                login,
                not_kept: Vec::new(),
            };
            tx.record(Some(granted.place()), None, &event).await?;
            Ok((tx, CodeIssued::Issued))
        });
        let issued = issued.await;
        turn.done();
        match issued {
            // What the code would have hung on is gone.
            Err(Error::Reference) => Ok(CodeIssued::Changed),
            issued => issued,
        }
    }

    async fn take_code(
        &self,
        app: AppId,
        owner: OrganizationId,
        hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<CodeTaken> {
        // Anyone can make one up in the name of an app that has no secret. And whoever had one can send it
        // again without end, so those of one person go in turn.
        let whose = self.together(|store| &store.pages.codes, hash, Self::codes);
        let Some(found) = whose.await? else {
            return Ok(CodeTaken::Unknown);
        };
        let session = Caller::SignedIn(found.app_session.as_uuid());
        let (store, turn) = self.for_person(found.of.person, session).await?;
        let taken = store.system(System::FindToken, |mut tx| async move {
            let row = sqlx::query(
                "SELECT c.person_id, c.organization_id, c.app_id, c.app_session_id, s.sid,
                    c.redirect_address, c.code_challenge, c.nonce, c.scopes, c.id_token_claims,
                    c.userinfo_claims, EXISTS (SELECT FROM apps_that_worked w
                        WHERE w.organization_id = $2 AND w.app_id = c.app_id
                            AND w.went_wrong_at IS NULL) AS is_app_known_to_work
                FROM auth_codes c JOIN app_sessions s ON s.id = c.app_session_id
                WHERE c.hash = $1",
            )
            .bind(hash.as_slice())
            .bind(owner.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            // Without a code there is no person either, and none has the id zero.
            let of = row.as_ref().map(code_of).transpose()?;
            let person = of.map_or(PersonId::from_uuid(Uuid::nil()), |of| of.person);
            let mut tx = tx.as_person(person).await?;
            let (Some(row), Some(of)) = (row, of) else {
                return Ok((tx, CodeTaken::Unknown));
            };
            if AppId::from_uuid(row.try_get("app_id")?) != app {
                return Ok((tx, CodeTaken::OfAnotherApp(of)));
            }
            let app_session = AppSessionId::from_uuid(row.try_get("app_session_id")?);
            if tx.hold_app_session(app_session).await? {
                return Ok((tx, CodeTaken::Over(of)));
            }
            let taken = if tx.use_auth_code(&hash, now).await?.is_some() {
                tx.make_room_beside(app_session).await?;
                let profile = tx.profile(owner, Some(app), Some(of.organization)).await?;
                let sign_in = sign_in(&row, of, app_session, profile)?;
                tx.id_token_told(&sign_in).await?;
                CodeTaken::Taken(Box::new(code_row(&row, sign_in)?))
            } else if !tx.was_used(&hash).await? {
                CodeTaken::Expired(of)
            } else if tx.end_app_session(app_session, now).await? {
                CodeTaken::Used(of)
            } else {
                CodeTaken::Over(of)
            };
            Ok((tx, taken))
        });
        let taken = taken.await;
        turn.done();
        taken
    }

    async fn app_worked(
        &self,
        app: AppId,
        owner: OrganizationId,
        at: OffsetDateTime,
    ) -> Result<()> {
        self.in_one_that_may_have_ended(owner, |mut tx| async move {
            sqlx::query(
                "INSERT INTO apps_that_worked AS w (organization_id, app_id) VALUES ($1, $2)
                ON CONFLICT (organization_id, app_id) DO UPDATE SET went_wrong_at = NULL
                    WHERE w.went_wrong_at < $3",
            )
            .bind(owner.as_uuid())
            .bind(app.as_uuid())
            .bind(at)
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn code_of(&self, app: AppId, hash: [u8; 32]) -> Result<Option<CodeOf>> {
        let found = self.together(|store| &store.pages.codes, hash, Self::codes);
        let found = found.await?.filter(|found| found.app == app);
        Ok(found.map(|found| found.of))
    }

    async fn end_app_session(
        &self,
        person: PersonId,
        app_session: AppSessionId,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.as_person(person, |mut tx| async move {
            tx.end_app_session(app_session, now).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn app_session(&self, sid: Uuid, owner: OrganizationId) -> Result<Option<KnownSignIn>> {
        // It comes from a token that we signed, but whoever has an old one can send it without end.
        let found = self.together(|store| &store.pages.app_sessions, sid, Self::app_sessions);
        let Some(FoundSignIn {
            person,
            through,
            app,
            app_session,
            session,
            asked_userinfo,
        }) = found.await?
        else {
            return Ok(None);
        };
        let caller = Caller::SignedIn(app_session.as_uuid());
        let (store, turn) = self.for_person(person, caller).await?;
        let known = store.as_person(person, |mut tx| async move {
            let profile = tx.profile(owner, Some(app), Some(through)).await?;
            let known = KnownSignIn {
                person,
                app_session,
                session,
                untold: tx.untold(app, Some(through), &profile).await?,
                profile,
                asked_userinfo,
            };
            Ok((tx, known))
        });
        let known = known.await;
        turn.done();
        known.map(Some)
    }

    async fn asked_userinfo(&self, person: PersonId, app_session: AppSessionId) -> Result<()> {
        let caller = Caller::SignedIn(app_session.as_uuid());
        let (store, turn) = self.for_person(person, caller).await?;
        let noted = store.as_person(person, |mut tx| async move {
            sqlx::query(
                "UPDATE app_sessions SET asked_userinfo = true
                WHERE person_id = $1 AND id = $2 AND NOT asked_userinfo",
            )
            .bind(person.as_uuid())
            .bind(app_session.as_uuid())
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        });
        let noted = noted.await;
        turn.done();
        noted
    }

    async fn addresses_told(
        &self,
        person: PersonId,
        app_session: AppSessionId,
        addresses: &[String],
    ) -> Result<()> {
        let caller = Caller::SignedIn(app_session.as_uuid());
        let (store, turn) = self.for_person(person, caller).await?;
        let noted = store.as_person(person, |mut tx| async move {
            tx.addresses_told(app_session, addresses).await?;
            Ok((tx, ()))
        });
        let noted = noted.await;
        turn.done();
        noted
    }

    async fn profile(
        &self,
        person: PersonId,
        session: SessionId,
        owner: OrganizationId,
        app: AppId,
        through: Option<OrganizationId>,
    ) -> Result<Profile> {
        let browser = Caller::SignedIn(session.as_uuid());
        let (store, turn) = self.for_person(person, browser).await?;
        let profile = store.as_person(person, |mut tx| async move {
            let profile = tx.profile(owner, Some(app), through).await?;
            Ok((tx, profile))
        });
        let profile = profile.await;
        turn.done();
        profile
    }

    async fn app_request_refused(
        &self,
        owner: Option<OrganizationId>,
        came_as: Option<CameAs>,
        event: &Event,
        reference: &str,
        from: Option<CameFrom>,
    ) -> Result<()> {
        let app = match event {
            Event::AppRequestRefused { app, .. } => app.as_ref(),
            _ => None,
        };
        let one = ToNote {
            what: "app_request",
            owner,
            app: app.map(|app| app.id),
            person: came_as.map(|came_as| came_as.person),
            from,
        };
        // Of what tells that a sign-in was ended by this there is one for each sign-in, and ordinary
        // faults are not to hide it. Without this entry that of another organization is not made either.
        if EndedBy::of(event).is_none() && !self.memory.is_noted(one, OffsetDateTime::now_utc()) {
            return Ok(());
        }
        let Some(owner) = owner else {
            return self
                .system(System::FindApp, |mut tx| async move {
                    tx.record_for(reference, event).await?;
                    Ok((tx, ()))
                })
                .await;
        };
        // Someone who came through another organization is not told to the app's owner, also when they
        // belong to both, and what the app sent is not told to the other one.
        let elsewhere = came_as
            .map(|came_as| (came_as.person, came_as.through))
            .filter(|(_, through)| *through != owner);
        let here = came_as.filter(|_| elsewhere.is_none());
        let theirs = &without_what_is_the_apps(event);
        self.in_one_that_may_have_ended(owner, |mut tx| async move {
            let member = match here {
                Some(came_as) => tx.membership_of(came_as.person).await?,
                None => None,
            };
            tx.record_for(member, reference, event).await?;
            if let Some(app) = failed_with_a_code(event) {
                tx.app_failed(app).await?;
            }
            if let Some((person, through)) = elsewhere {
                tx = tx.in_one_that_may_have_ended(through).await?;
                let member = tx.membership_of(person).await?;
                tx.record_for(member, reference, theirs).await?;
            }
            Ok((tx, ()))
        })
        .await
    }
}

/// The app that came with the code of a sign-in and gets nobody in like that.
fn failed_with_a_code(event: &Event) -> Option<AppId> {
    match event {
        Event::AppRequestRefused {
            app: Some(app),
            why,
            sign_in: Some(_),
            asked_at: Some(AskedAt::Token),
            ..
        } if why.against_the_app() == AgainstTheApp::AtOnce => Some(app.id),
        _ => None,
    }
}

impl Tx<InOrganization> {
    /// Only the first time since it last worked, or since it was set in another way. An app that nobody
    /// ever got into has no row, and needs none.
    async fn app_failed(&mut self, app: AppId) -> Result<()> {
        let sql = format!(
            "UPDATE apps_that_worked w SET went_wrong_at = now()
            WHERE w.organization_id = $1 AND w.app_id = $2 AND (w.went_wrong_at IS NULL
                OR w.went_wrong_at <= (SELECT {SET_AT} FROM apps a WHERE a.id = w.app_id))"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(app.as_uuid())
            .execute(self.connection())
            .await?;
        Ok(())
    }
}

/// When something that signing in to an app `a` rests on was last set in another way: whether it is turned
/// on, how it is connected, its front check, and to whom it is open.
pub(crate) const SET_AT: &str = "greatest(a.set_at,
    (SELECT set_at FROM oidc_connections
        WHERE organization_id = a.organization_id AND app_id = a.id),
    (SELECT set_at FROM front_checks
        WHERE organization_id = a.organization_id AND app_id = a.id),
    (SELECT max(created_at) FROM app_organizations WHERE app_id = a.id))";

/// What another organization than the app's own may read of a request that was wrong.
fn without_what_is_the_apps(event: &Event) -> Event {
    let mut event = event.clone();
    if let Event::AppRequestRefused {
        sent,
        allowed,
        told_app,
        saml,
        ..
    } = &mut event
    {
        *sent = None;
        allowed.clear();
        // An app with SAML is told no words of ours. They are for whoever looks after it, and say how it is
        // set up.
        if saml.take().is_some() {
            *told_app = None;
        }
    }
    event
}

fn connected_app(row: &PgRow) -> Result<ConnectedApp, sqlx::Error> {
    let secret: Option<Vec<u8>> = row.try_get("client_secret_hash")?;
    let secret = secret.map(<[u8; 32]>::try_from).transpose();
    let mut redirect_addresses: Vec<String> = row.try_get("redirect_addresses")?;
    redirect_addresses.retain(|address| !is_back_address(address));
    let front_host: Option<&str> = row.try_get("front_host")?;
    redirect_addresses.extend(front_host.map(back_address));
    Ok(ConnectedApp {
        app: Mention {
            id: AppId::from_uuid(row.try_get("id")?),
            name: row.try_get("name")?,
            title: name_in(row, "title")?,
        },
        owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
        client_id: row.try_get("client_id")?,
        secret: secret.map_err(|_| sqlx::Error::Decode("a hash of another length".into()))?,
        pkce_required: row.try_get("pkce_required")?,
        redirect_addresses,
        logout_addresses: row.try_get("logout_addresses")?,
        groups_in_id_token: row.try_get("groups_in_id_token")?,
        profile_in_id_token: row.try_get("profile_in_id_token")?,
        offline_access: row.try_get("offline_access")?,
    })
}

pub(crate) fn code_of(row: &PgRow) -> Result<CodeOf, sqlx::Error> {
    Ok(CodeOf {
        person: PersonId::from_uuid(row.try_get("person_id")?),
        organization: OrganizationId::from_uuid(row.try_get("organization_id")?),
        sid: row.try_get("sid")?,
    })
}

fn code_row(row: &PgRow, sign_in: AppSignIn) -> Result<CodeRow, sqlx::Error> {
    Ok(CodeRow {
        sign_in,
        redirect_address: row.try_get("redirect_address")?,
        code_challenge: row.try_get("code_challenge")?,
        nonce: row.try_get("nonce")?,
        is_app_known_to_work: row.try_get("is_app_known_to_work")?,
    })
}

/// From the row of a code or of a refresh token.
pub(crate) fn sign_in(
    row: &PgRow,
    of: CodeOf,
    app_session: AppSessionId,
    profile: Profile,
) -> Result<AppSignIn, sqlx::Error> {
    Ok(AppSignIn {
        of,
        app_session,
        profile,
        scopes: row.try_get("scopes")?,
        claims: ClaimsAsked {
            id_token: row.try_get("id_token_claims")?,
            userinfo: row.try_get("userinfo_claims")?,
        },
    })
}

impl Tx<InOrganization> {
    /// Also one that has ended: its name is still in this organization's log.
    async fn membership_of(&mut self, person: PersonId) -> Result<Option<Uuid>> {
        let id = sqlx::query_scalar(
            "SELECT id FROM memberships WHERE organization_id = $1 AND person_id = $2",
        )
        .bind(self.organization())
        .bind(person.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(id)
    }
}

impl Tx<System> {
    /// Takes a pending request out, so that of any number of answers one is given. Whether this is
    /// the one.
    pub(crate) async fn answer_request(
        &mut self,
        id: RequestId,
        browser: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<bool> {
        let taken = sqlx::query(
            "DELETE FROM pending_requests
            WHERE id = $1 AND browser_hash = $2 AND expires_at > $3",
        )
        .bind(id.as_uuid())
        .bind(browser.as_slice())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(taken.rows_affected() == 1)
    }
}

/// Whether an address, $2, is a verified one of the person $1.
pub(crate) const HAS_SHOWN: &str = "SELECT EXISTS (SELECT FROM person_emails
    WHERE person_id = $1 AND verified_at IS NOT NULL
        AND address_key = lower($2 COLLATE \"C\"))";

impl Tx<AsPerson> {
    /// What an app of `owner` is told of someone who comes `through` this organization: the address that it
    /// shows of them, once they have shown that it is theirs and said so here, and otherwise none. Nothing else
    /// that they have is told in its place, since the organization would learn it from its apps.
    ///
    /// Whatever tells an app who somebody is reads it here. The word is asked for as well as the proof: without
    /// it, whoever may write addresses reads from an app of theirs which of them the person has shown elsewhere
    /// (refusal R43).
    pub(crate) async fn profile(
        &mut self,
        owner: OrganizationId,
        app: Option<AppId>,
        through: Option<OrganizationId>,
    ) -> Result<Profile> {
        let row = sqlx::query(
            "SELECT coalesce(m.name::text, p.name::text) AS name,
                m.given_name::text AS given_name, m.family_name::text AS family_name,
                app_calls($2, $4, p.id) AS subject,
                (SELECT k.name_there FROM app_person_ids i JOIN known_elsewhere k
                        ON k.organization_id = i.organization_id AND k.person_id = i.person_id
                    WHERE i.organization_id = $2 AND i.app_id = $4 AND i.person_id = p.id
                        AND i.tells_name) AS name_there,
                (SELECT e.address::text FROM person_emails e
                    WHERE m.address_said AND e.person_id = p.id AND e.verified_at IS NOT NULL
                        AND e.address_key = m.address_key
                    ORDER BY e.id LIMIT 1) AS address
            FROM people p
            LEFT JOIN memberships m ON m.organization_id = $3 AND m.person_id = p.id
            WHERE p.id = $1",
        )
        .bind(self.person())
        .bind(owner.as_uuid())
        .bind(through.map(OrganizationId::as_uuid))
        .bind(app.map(AppId::as_uuid))
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(Error::Reference)?;
        Ok(Profile {
            subject: row.try_get("subject")?,
            name: name_in(&row, "name")?,
            // Only the organization that they come through says these, and nobody else does in its place.
            given_name: name_part_in(&row, "given_name")?,
            family_name: name_part_in(&row, "family_name")?,
            address: row.try_get("address")?,
            name_there: row.try_get("name_there")?,
        })
    }

    /// Which addresses of a profile the app is not known to have been told, through this organization.
    pub(crate) async fn untold(
        &mut self,
        app: AppId,
        through: Option<OrganizationId>,
        profile: &Profile,
    ) -> Result<Vec<String>> {
        let mut all: Vec<_> = profile.addresses().map(|(_, one)| one.to_owned()).collect();
        // A sign-in that is over tells nothing.
        let Some(through) = through.filter(|_| !all.is_empty()) else {
            return Ok(Vec::new());
        };
        let untold: Vec<String> = sqlx::query_scalar(
            "SELECT one FROM unnest($4::text[]) one WHERE NOT EXISTS (SELECT FROM told_addresses
                WHERE app_id = $1 AND address = told_address($1, one) AND person_id = $2 AND organization_id = $3)",
        )
        .bind(app.as_uuid())
        .bind(self.person())
        .bind(through.as_uuid())
        .bind(all.iter().filter_map(|one| compared(one)).collect::<Vec<_>>())
        .fetch_all(self.connection())
        .await?;
        all.retain(|one| compared(one).is_some_and(|one| untold.contains(&one)));
        Ok(all)
    }

    /// Writes down that the app of this sign-in is told these addresses. What is no address is left out, and what it was
    /// told before is there already. Whoever is not in the organization any more is told of to no app.
    pub(crate) async fn addresses_told(
        &mut self,
        app_session: AppSessionId,
        addresses: &[String],
    ) -> Result<()> {
        let addresses: Vec<_> = addresses.iter().filter_map(|one| compared(one)).collect();
        if addresses.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address)
            SELECT s.organization_id, s.membership_id, s.person_id, s.app_id, told_address(s.app_id, one)
            FROM app_sessions s, unnest($3::text[]) one WHERE s.person_id = $1 AND s.id = $2
                AND s.membership_id IN (SELECT person_memberships())
            ON CONFLICT DO NOTHING",
        )
        .bind(self.person())
        .bind(app_session.as_uuid())
        .bind(addresses)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The same of what an ID token says, which goes out with the tokens of this sign-in.
    pub(crate) async fn id_token_told(&mut self, sign_in: &AppSignIn) -> Result<()> {
        let claims = &sign_in.claims.id_token;
        let told = sign_in.profile.addresses().filter(|(claim, _)| {
            // It always has the id.
            *claim == "sub" || claims.iter().any(|one| one == claim)
        });
        let told: Vec<_> = told.map(|(_, one)| one.to_owned()).collect();
        self.addresses_told(sign_in.app_session, &told).await
    }

    /// What the log of an organization says of the address that [`Tx::profile`] tells an app through it.
    pub(crate) async fn email_told(
        &mut self,
        through: OrganizationId,
    ) -> Result<Option<EmailTold>> {
        let told: Option<(bool, bool)> = sqlx::query_as(
            "SELECT m.address_said, EXISTS (SELECT FROM person_emails e WHERE e.person_id = m.person_id
                AND e.verified_at IS NOT NULL AND e.address_key = m.address_key)
            FROM memberships m WHERE m.organization_id = $1 AND m.person_id = $2",
        )
        .bind(through.as_uuid())
        .bind(self.person())
        .fetch_optional(self.connection())
        .await?;
        Ok(told.map(|told| match told {
            (false, _) => EmailTold::NotSaid,
            (true, true) => EmailTold::Told,
            (true, false) => EmailTold::NotShown,
        }))
    }

    /// The id that the owner of an app has for the person, which is made once.
    pub(crate) async fn create_subject(&mut self, owner: OrganizationId) -> Result<()> {
        sqlx::query(
            "INSERT INTO subjects (organization_id, person_id) VALUES ($1, $2)
            ON CONFLICT DO NOTHING",
        )
        .bind(owner.as_uuid())
        .bind(self.person())
        .execute(self.connection())
        .await
        .map_err(Error::of_a_sign_in)?;
        Ok(())
    }

    /// For the next time that they are asked which organization to open the app through.
    async fn came_through(&mut self, app: AppId, organization: OrganizationId) -> Result<()> {
        sqlx::query(
            "INSERT INTO last_chosen (person_id, app_id, chosen) VALUES ($1, $2, $3)
            ON CONFLICT (person_id, app_id) DO UPDATE SET chosen = EXCLUDED.chosen
                WHERE last_chosen.chosen <> EXCLUDED.chosen",
        )
        .bind(self.person())
        .bind(app.as_uuid())
        .bind(organization.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn create_code(
        &mut self,
        granted: &Granted,
        app_session: AppSessionId,
        code: &NewCode,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO auth_codes (hash, organization_id, person_id, app_id, app_session_id,
                redirect_address, code_challenge, nonce, scopes, id_token_claims, userinfo_claims,
                expires_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(code.hash.as_slice())
        .bind(granted.place().organization.as_uuid())
        .bind(self.person())
        .bind(granted.app().id.as_uuid())
        .bind(app_session.as_uuid())
        .bind(&code.redirect_address)
        .bind(&code.code_challenge)
        .bind(&code.nonce)
        .bind(&code.scopes)
        .bind(&code.claims.id_token)
        .bind(&code.claims.userinfo)
        .bind(code.expires_at)
        .execute(self.connection())
        .await
        .map_err(Error::of_a_sign_in)?;
        Ok(())
    }

    /// Keeps others from writing down an end of the sign-in to an app until the transaction ends, and
    /// says whether it is over. It comes before its codes and refresh tokens, as for whoever ends
    /// several: who finds one used holds that too by then, and goes on to end this.
    ///
    /// What it rests on is not held, and can be lost right after this looked.
    pub(crate) async fn hold_app_session(&mut self, id: AppSessionId) -> Result<bool> {
        let held = sqlx::query(
            "SELECT FROM app_sessions WHERE person_id = $1 AND id = $2 FOR NO KEY UPDATE",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .execute(self.connection())
        .await?;
        if held.rows_affected() == 0 {
            return Ok(true);
        }
        // Only now, so that it sees what was done while this waited.
        let is_over = sqlx::query_scalar(
            "SELECT sign_in_is_over(s) FROM app_sessions s WHERE s.person_id = $1 AND s.id = $2",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(is_over.unwrap_or(true))
    }

    /// Whether it was, by now: also by another at the same moment.
    async fn was_used(&mut self, hash: &[u8; 32]) -> Result<bool> {
        let used: Option<bool> = sqlx::query_scalar(
            "SELECT used_at IS NOT NULL FROM auth_codes WHERE person_id = $1 AND hash = $2",
        )
        .bind(self.person())
        .bind(hash.as_slice())
        .fetch_optional(self.connection())
        .await?;
        // One that is gone was removed because its time was over.
        Ok(used.unwrap_or(false))
    }

    /// Whether it was not over before. What was given for it ends with it, and the app is told: the
    /// database sees to that, whoever ends one (migration 0009).
    pub(crate) async fn end_app_session(
        &mut self,
        id: AppSessionId,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let ended = sqlx::query(
            "UPDATE app_sessions s SET ended_at = $3
            WHERE s.person_id = $1 AND s.id = $2 AND NOT sign_in_is_over(s)",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(ended.rows_affected() == 1)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Instant;

    use hallkeep_core::{
        AccessId, Acting, Decision, Management, Means, PendingRequest, Proven, Ref, Refreshed,
        RequestFault, SecondStep, SessionId, Sessions, SignedInBy, Tokens, Visitor, Waiting,
        decide_access, decide_again,
    };
    use sqlx::{AssertSqlSafe, Executor};
    use time::Duration;
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::{Fixture, Member, Side, hold_line, open, patient, until};

    const BROWSER: [u8; 32] = [1; 32];

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn new_code(hash: u8, answers: Option<(RequestId, [u8; 32])>) -> NewCode {
        NewCode {
            may_ask: false,
            hash: [hash; 32],
            expires_at: now() + Duration::minutes(1),
            redirect_address: "https://wiki.example.com/callback".to_owned(),
            code_challenge: Some("challenge".to_owned()),
            nonce: Some("nonce".to_owned()),
            scopes: vec!["openid".to_owned(), "email".to_owned()],
            claims: ClaimsAsked {
                id_token: vec!["groups".to_owned()],
                userinfo: vec!["email".to_owned()],
            },
            answers,
        }
    }

    /// Somebody opens an app in a browser, as far as the code for it.
    pub(crate) async fn opened(
        store: &Store,
        app: AppId,
        member: &Member,
        through: Option<OrganizationId>,
    ) -> Result<CodeIssued> {
        // No two alike, and none like those that the tests below make of one byte repeated: an app is
        // opened many times, and a code that is there already is refused.
        let mut code = new_code(0, None);
        code.hash[..16].copy_from_slice(Uuid::now_v7().as_bytes());
        let granted = granted_through(store, app, member, through).await;
        store.issue_code(granted, &code, now()).await
    }

    async fn granted(store: &Store, app: AppId, member: &Member) -> Granted {
        granted_through(store, app, member, None).await
    }

    async fn granted_through(
        store: &Store,
        app: AppId,
        member: &Member,
        through: Option<OrganizationId>,
    ) -> Granted {
        let (person, session) = (member.person, member.session);
        let decision = decide_access(store, person, app, through, session, now()).await;
        match decision.unwrap() {
            Decision::Granted(granted) => granted,
            other => panic!("{other:?}"),
        }
    }

    /// Only what an app does with the code of a sign-in to it says that it gets nobody in.
    #[test]
    fn an_app_fails_with_a_code_and_with_nothing_else() {
        let app = Mention {
            id: AppId::new(),
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        };
        let (sign_in, token) = (Some(Uuid::now_v7()), Some(AskedAt::Token));
        for (app, why, sign_in, asked_at, fails) in [
            (Some(&app), RequestFault::AppNotProven, sign_in, token, true),
            (
                Some(&app),
                RequestFault::VerifierWrong,
                sign_in,
                token,
                true,
            ),
            (Some(&app), RequestFault::CodeUsed, sign_in, token, false),
            (Some(&app), RequestFault::CodeOver, sign_in, token, false),
            // Whoever knows its client_id can send any secret, and has no code.
            (Some(&app), RequestFault::AppNotProven, None, token, false),
            // With a refresh token of somebody who is in.
            (
                Some(&app),
                RequestFault::AppNotProven,
                sign_in,
                Some(AskedAt::Refresh),
                false,
            ),
            (Some(&app), RequestFault::AppNotProven, sign_in, None, false),
            (None, RequestFault::AppNotProven, sign_in, token, false),
        ] {
            let event = Event::AppRequestRefused {
                app: app.cloned(),
                why,
                sign_in,
                sent: None,
                allowed: Vec::new(),
                asked_at,
                told_app: None,
                saml: None,
            };
            let expected = app.filter(|_| fails).map(|app| app.id);
            assert_eq!(failed_with_a_code(&event), expected, "{event:?}");
        }
        let refused = Event::RefreshReplayed { app, sign_in };
        assert_eq!(failed_with_a_code(&refused), None);
    }

    /// Whoever was let in and finds the app gone before they have the code is told that something changed,
    /// whichever of the two is first and however close they are. It is no fault of ours. The app is the
    /// only one that its owner has open to them, so the owner is nobody to them once it is gone.
    #[tokio::test]
    async fn an_app_that_is_removed_while_someone_opens_it_is_no_fault() {
        let fixture = Fixture::create().await;
        let (a, b, me) = (&fixture.a, &fixture.b, &fixture.a.member);
        let copies = [fixture.store.clone(), open(&fixture.database.url()).await];
        let mut seen = BTreeSet::new();
        // How much later than the other the removal begins, in microseconds, or how much sooner. Whoever was
        // first begins later the next time, so it goes to and fro about the moment at which the two meet,
        // wherever that is on this machine.
        let (mut later, mut step, mut last) = (0_i64, 100, None);
        let mut round = 0_u32;
        while round < 60 || seen.len() < 2 {
            round += 1;
            assert!(round < 2_000, "the two never meet: {seen:?}");
            let app = AppId::new();
            let add = format!(
                "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    SELECT '{app}', '{0}', id, 'app-{round}', 'App' FROM issuers LIMIT 1;
                INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                    VALUES ('{0}', '{app}', '{1}');
                INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses)
                    VALUES ('{0}', '{app}', 'app-{round}', '{{https://app.example.com/callback}}');
                INSERT INTO access (id, organization_id, app_id, membership_id)
                    VALUES (gen_random_uuid(), '{1}', '{app}', '{2}')",
                b.organization, a.organization, me.membership
            );
            fixture.database.run(add).await;
            let one = granted(&copies[0], app, me).await;
            let mut code = new_code(0, None);
            code.hash[..4].copy_from_slice(&round.to_be_bytes());
            let by = Acting::operator(b.organization);
            let gone = Ref::Id(app);
            let after = async |micros: i64| {
                let micros = u64::try_from(micros).unwrap_or(0);
                tokio::time::sleep(std::time::Duration::from_micros(micros)).await;
            };
            let remove = async {
                after(later).await;
                copies[1].remove_app(&by, &gone, None).await
            };
            let issue = async {
                after(-later).await;
                copies[0].issue_code(one, &code, now()).await
            };
            let (issued, removed) = tokio::join!(issue, remove);
            assert!(removed.is_ok(), "{removed:?}");
            let issued = issued.unwrap();
            assert!(
                matches!(issued, CodeIssued::Issued | CodeIssued::Changed),
                "{issued:?}"
            );
            let is_issued = matches!(issued, CodeIssued::Issued);
            step = if last == Some(is_issued) {
                step * 2
            } else {
                100
            };
            later += if is_issued { -step } else { step };
            last = Some(is_issued);
            // Whoever begins that much later finds the other done.
            assert!(later.abs() < 60_000_000, "always the same: {issued:?}");
            seen.insert(is_issued);
            let taken = copies[0].take_code(app, b.organization, code.hash, now());
            assert!(!matches!(taken.await.unwrap(), CodeTaken::Taken(_)));
        }

        // And when it is gone all the time.
        let one = granted(&copies[0], a.app, me).await;
        let by = Acting::operator(a.organization);
        copies[1]
            .remove_app(&by, &Ref::Id(a.app), None)
            .await
            .unwrap();
        let issued = copies[0].issue_code(one, &new_code(255, None), now()).await;
        assert_eq!(issued, Ok(CodeIssued::Changed));
        // The same for whoever is no member any more, but signed in still. That they can open the app as
        // a member of another organization is another sign-in.
        let one = granted(&copies[0], b.app, &b.shared).await;
        let open = format!(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{0}', '{1}', '{2}')",
            b.organization, b.app, a.organization
        );
        fixture.database.run(open).await;
        let end = format!(
            "UPDATE memberships SET ended_at = now() WHERE id = '{}'",
            b.shared.membership
        );
        fixture.database.run(end).await;
        let issued = copies[0].issue_code(one, &new_code(254, None), now()).await;
        assert_eq!(issued, Ok(CodeIssued::Changed));
    }

    /// The app goes when the sign-in is written already, and the rest is not.
    #[tokio::test]
    async fn an_app_that_is_removed_halfway_through_opening_it_is_no_fault() {
        let fixture = Fixture::create().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let other = open(&fixture.database.url()).await;
        let one = granted(store, a.app, me).await;
        // Whoever begins a sign-in asks last whether the membership goes on.
        let mut holder = fixture.database.superuser().await;
        let hold = format!(
            "BEGIN; SELECT FROM memberships WHERE id = '{}' FOR UPDATE",
            me.membership
        );
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let remove = async {
            fixture.database.until_one_waits().await;
            let by = Acting::operator(a.organization);
            let removed = other.remove_app(&by, &Ref::Id(a.app), None).await;
            holder.execute("ROLLBACK").await.unwrap();
            removed
        };
        let code = new_code(7, None);
        let (issued, removed) = tokio::join!(store.issue_code(one, &code, now()), remove);
        assert!(removed.is_ok(), "{removed:?}");
        assert_eq!(issued, Ok(CodeIssued::Changed));
        let taken = store.take_code(a.app, a.organization, code.hash, now());
        assert!(matches!(taken.await, Ok(CodeTaken::Unknown)));
    }

    /// The person is asked first where there is a page to ask on, whatever is known of the address and whether or
    /// not mail is sent. Nothing is kept until then, so that the request is still there when they come back.
    #[tokio::test]
    async fn no_code_is_made_before_they_were_asked_whether_an_address_is_theirs() {
        let fixture = Fixture::create().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let (person, member) = (me.person.as_uuid(), me.membership);
        let opened = "SELECT count(*) || ' ' || count(DISTINCT details ->> 'email') FROM audit_log
            WHERE kind = 'app_opened'";
        let write = async |address: &str| {
            let write =
                format!("UPDATE memberships SET address = '{address}' WHERE id = '{member}'");
            fixture.database.run(write).await;
        };
        let mut number = 0;
        let mut open = async |store: &Store, may_ask: bool, asks: bool| {
            number += 1;
            let mut code = new_code(number, None);
            code.may_ask = may_ask;
            if !asks {
                code.claims.userinfo.clear();
            }
            let one = granted(store, a.app, me).await;
            store.issue_code(one, &code, now()).await.unwrap()
        };
        let both = [store.with_mail(true), store.with_mail(false)];
        // Whoever joined with it is not asked, and neither is anybody of an app that does not want it.
        fixture.joined_with(member, "member-a@example.com").await;
        for store in &both {
            assert_eq!(open(store, true, true).await, CodeIssued::Issued);
        }
        write("nobody@example.com").await;
        for store in &both {
            assert_eq!(open(store, true, false).await, CodeIssued::Issued);
            assert_eq!(open(store, false, true).await, CodeIssued::Issued);
        }
        let before = fixture.database.value(opened).await;
        let shown = format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{person}', 'nobody@example.com', now())"
        );
        for shown in ["SELECT 1".to_owned(), shown] {
            fixture.database.run(shown).await;
            for store in &both {
                assert_eq!(open(store, true, true).await, CodeIssued::AddressNotSaid);
            }
        }
        assert_eq!(fixture.database.value(opened).await, before);
        fixture.joined_with(member, "nobody@example.com").await;
        for store in &both {
            assert_eq!(open(store, true, true).await, CodeIssued::Issued);
        }
    }

    /// "Not now" is for one app and one session, with all that takes its place. Whatever address is written after
    /// it, and whether that is shown to be theirs, the answer to the app is the same.
    #[tokio::test]
    async fn whoever_goes_on_without_an_address_is_not_asked_again_in_that_session() {
        let fixture = Fixture::create().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let (person, member) = (me.person, me.membership);
        let mut number = 0;
        let mut open = async |session: SessionId| {
            number += 1;
            let mut code = new_code(number, None);
            code.may_ask = true;
            let me = Member { session, ..*me };
            let one = granted(store, a.app, &me).await;
            store.issue_code(one, &code, now()).await.unwrap()
        };
        let shown = format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{}', 'elsewhere@example.com', now())",
            person.as_uuid()
        );
        fixture.database.run(shown).await;
        let write = async |address: &str| {
            let write =
                format!("UPDATE memberships SET address = '{address}' WHERE id = '{member}'");
            fixture.database.run(write).await;
        };
        write("nobody@example.com").await;
        let session = me.session;
        let other = AppId::new();
        store
            .leave_address_out(person, session, other)
            .await
            .unwrap();
        assert_eq!(open(session).await, CodeIssued::AddressNotSaid);
        for _ in 0..2 {
            store
                .leave_address_out(person, session, a.app)
                .await
                .unwrap();
        }
        let kept = format!(
            "SELECT cardinality(address_left_out) FROM sessions WHERE id = '{}'",
            session.as_uuid()
        );
        assert_eq!(fixture.database.value(kept).await, "2");
        for address in [
            "nobody@example.com",
            "elsewhere@example.com",
            "third@example.com",
        ] {
            write(address).await;
            assert_eq!(open(session).await, CodeIssued::Issued, "{address}");
        }
        // Proving something more is no other session. Somebody at another device is asked there.
        let more = store.step_up(
            person,
            session,
            Proven::SignIn(SignedInBy::Passkey),
            [91; 32],
            now(),
        );
        let more = more.await.unwrap().unwrap();
        assert_eq!(open(more).await, CodeIssued::Issued);
        let elsewhere = store.start_session(person, SignedInBy::Passkey, [92; 32], now());
        let elsewhere = elsewhere.await.unwrap().unwrap();
        assert_eq!(open(elsewhere).await, CodeIssued::AddressNotSaid);
        // A page that was open since before says it for the session that there is now, and nobody for another.
        store
            .leave_address_out(fixture.b.member.person, elsewhere, a.app)
            .await
            .unwrap();
        assert_eq!(open(elsewhere).await, CodeIssued::AddressNotSaid);
    }

    /// Another site can have somebody's browser open an app as often as it likes. That costs nobody the
    /// sign-in they work with, in that app or behind a front check, which exchanges its codes as well.
    #[tokio::test]
    async fn sign_ins_that_no_app_took_up_make_room_for_each_other_only() {
        let fixture = Fixture::create().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let mut number = 0_u32;
        let mut begin = async || {
            number += 1;
            let mut code = new_code(0, None);
            code.hash[..4].copy_from_slice(&number.to_be_bytes());
            let one = granted(store, a.app, me).await;
            let issued = store.issue_code(one, &code, now()).await;
            assert_eq!(issued, Ok(CodeIssued::Issued));
            code.hash
        };
        let exchange = async |hash| {
            let taken = store.take_code(a.app, a.organization, hash, now()).await;
            matches!(taken, Ok(CodeTaken::Taken(_)))
        };
        let open = async |which: &str| {
            let sql = format!(
                "SELECT count(*) FROM app_sessions s WHERE session_id = '{}' AND ended_at IS NULL
                    AND {which} EXISTS (SELECT FROM auth_codes c
                        WHERE c.app_session_id = s.id AND c.used_at IS NULL)",
                me.session.as_uuid()
            );
            fixture.database.value(sql).await
        };
        // The fixture has one that is open already, with a code or without.
        let clear = "UPDATE app_sessions SET ended_at = now() WHERE ended_at IS NULL";
        fixture.database.run(clear.to_owned()).await;

        let working = begin().await;
        assert!(exchange(working).await);
        let mut begun = Vec::new();
        for _ in 0..53 {
            begun.push(begin().await);
        }
        assert_eq!(
            (open("").await, open("NOT").await),
            ("50".into(), "1".into())
        );
        // The oldest of them are over, and the others are as good as ever.
        assert!(!exchange(begun[2]).await);
        assert!(exchange(begun[3]).await);
        assert_eq!(
            (open("").await, open("NOT").await),
            ("49".into(), "2".into())
        );

        // Of those that an app took up it is the oldest as well, and only when it is one too many.
        let more = format!(
            "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                session_id, issuer_id, auth_time, methods)
            SELECT overlay(id::text PLACING lpad(to_hex(number), 12, '0') FROM 25)::uuid,
                organization_id, app_id, membership_id, person_id, session_id, issuer_id,
                auth_time, methods
            FROM (SELECT * FROM app_sessions WHERE session_id = '{}' AND ended_at IS NULL
                ORDER BY id DESC LIMIT 1) newest, generate_series(1, 497) number",
            me.session.as_uuid()
        );
        fixture.database.run(more).await;
        let is_working = async || {
            let sql = "SELECT s.ended_at IS NULL FROM app_sessions s
                JOIN auth_codes c ON c.app_session_id = s.id WHERE c.hash = $1";
            let open: bool = sqlx::query_scalar(sql)
                .bind(working.as_slice())
                .fetch_one(&mut fixture.database.superuser().await)
                .await
                .unwrap();
            open
        };
        assert_eq!(open("NOT").await, "499");
        for (count, stays) in [("500", true), ("500", false)] {
            let next = begin().await;
            assert!(exchange(next).await);
            assert_eq!(
                (open("NOT").await.as_str(), is_working().await),
                (count, stays)
            );
        }
        // Somebody else's are counted for themselves.
        let one = granted(store, a.app, &a.admin).await;
        let code = new_code(255, None);
        assert_eq!(
            store.issue_code(one, &code, now()).await,
            Ok(CodeIssued::Issued)
        );
        assert!(exchange(code.hash).await);
    }

    async fn pending(store: &Store) -> RequestId {
        let request = PendingRequest {
            app: None,
            continue_at: "/oauth/continue".to_owned(),
            data: "{}".to_owned(),
        };
        let kept = store
            .keep_request(
                Visitor {
                    browser: BROWSER,
                    also: &[],
                    from: None,
                    person: None,
                },
                &request,
                now(),
            )
            .await;
        kept.unwrap()
    }

    #[tokio::test]
    async fn an_app_is_found_by_its_client_id_with_all_that_is_set() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let of = |app| format!("SELECT client_id FROM oidc_connections WHERE app_id = '{app}'");
        let id = fixture.database.value(of(a.app)).await;
        let app = store.connected_app(&id).await.unwrap().unwrap();
        assert_eq!((app.app.id, app.owner), (a.app, a.organization));
        assert_eq!((app.app.title.as_str(), &app.client_id), ("Wiki", &id));
        let host = "SELECT host FROM front_checks WHERE app_id = ";
        let host = fixture.database.value(format!("{host}'{}'", a.app)).await;
        assert_eq!(
            app.redirect_addresses,
            [
                "https://wiki.example.com/callback".to_owned(),
                back_address(&host)
            ]
        );
        assert!(app.secret.is_some() && app.pkce_required && !app.groups_in_id_token);
        fixture
            .database
            .run(
                "UPDATE oidc_connections SET client_secret_hash = NULL, groups_in_id_token = true,
                redirect_addresses = '{http://127.0.0.1/a, https://a.example.com?b}'",
            )
            .await;
        let app = store.connected_app(&id).await.unwrap().unwrap();
        assert!(app.secret.is_none() && app.groups_in_id_token);
        assert_eq!(app.redirect_addresses.len(), 3);
        assert_eq!(store.connected_app("none").await, Ok(None));

        for (origin, is) in [
            ("https://a.example.com", true),
            ("http://127.0.0.1", true),
            ("https://a.example.co", false),
            ("http://a.example.com", false),
            ("https://wiki.example.com", false),
            ("", false),
        ] {
            assert_eq!(store.is_origin_of_an_app(origin).await, Ok(is), "{origin}");
        }
        fixture
            .database
            .run("UPDATE apps SET disabled_at = now()")
            .await;
        let origin = "https://a.example.com";
        assert_eq!(store.is_origin_of_an_app(origin).await, Ok(false));
    }

    /// Refusal R40 rests on this: what an ID token says is written down, by what it says and no more.
    #[tokio::test]
    async fn the_addresses_that_an_id_token_says_are_written_down() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        // The profile has an address once they have said it there and shown that it is theirs.
        let said = format!(
            "DELETE FROM told_addresses; DELETE FROM person_emails WHERE person_id = '{0}';
            INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT gen_random_uuid(), person_id, address, now() FROM memberships WHERE id = '{1}';
            UPDATE memberships SET address_said = true WHERE id = '{1}'",
            a.member.person.as_uuid(),
            a.member.membership
        );
        fixture.database.run(said).await;
        let told = async |hash: u8, claim: &str| {
            let mut code = new_code(hash, None);
            code.claims.id_token = vec![claim.to_owned()];
            let granted = granted(store, a.app, &a.member).await;
            store.issue_code(granted, &code, now()).await.unwrap();
            let taken = store.take_code(a.app, a.organization, [hash; 32], now());
            let taken = taken.await.unwrap();
            let CodeTaken::Taken(code) = taken else {
                panic!("{taken:?}");
            };
            assert!(code.sign_in.profile.address.is_some());
            let all = "SELECT count(*) FROM told_addresses";
            fixture.database.value(all).await
        };
        assert_eq!(told(1, "groups").await, "0");
        assert_eq!(told(2, "email").await, "1");
    }

    #[tokio::test]
    async fn a_code_holds_what_was_asked_and_is_told_to_its_own_app() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let me = &a.member;
        let take = |app, hash, at| store.take_code(app, a.organization, hash, at);
        let subject = async || {
            let profile = store
                .profile(me.person, me.session, a.organization, a.app, None)
                .await;
            profile.unwrap().subject
        };
        let (before, answers) = (subject().await, Some((pending(store).await, BROWSER)));
        let new = new_code(7, answers);
        let one = granted(store, a.app, me).await;
        let issued = store.issue_code(one, &new, now()).await;
        assert_eq!(issued, Ok(CodeIssued::Issued));
        let first = subject().await.unwrap();
        assert!(before.is_none_or(|before| before == first));
        // Whose it is, is told of any code there is.
        let sid = async |hash: u8| {
            let of =
                "SELECT s.sid FROM app_sessions s JOIN auth_codes c ON c.app_session_id = s.id";
            let hash = format!("{of} WHERE c.hash = decode(repeat('0{hash}', 32), 'hex')");
            fixture.database.value(hash).await.parse().unwrap()
        };
        let of = CodeOf {
            person: me.person,
            organization: a.organization,
            sid: sid(7).await,
        };

        assert_eq!(
            take(b.app, [7; 32], now()).await,
            Ok(CodeTaken::OfAnotherApp(of))
        );
        assert_eq!(take(a.app, [8; 32], now()).await, Ok(CodeTaken::Unknown));
        let taken = take(a.app, [7; 32], now()).await.unwrap();
        let CodeTaken::Taken(code) = taken else {
            panic!("{taken:?}");
        };
        assert_eq!(
            (code.sign_in.of, code.sign_in.profile.subject.clone()),
            (of, Some(first.clone()))
        );
        assert_eq!(code.redirect_address, new.redirect_address);
        assert_eq!(code.code_challenge, new.code_challenge);
        assert_eq!(
            (&code.nonce, &code.sign_in.scopes),
            (&new.nonce, &new.scopes)
        );
        assert_eq!(code.sign_in.claims, new.claims);
        let session = store.app_session(of.sid, a.organization).await;
        let found = KnownSignIn {
            person: me.person,
            app_session: code.sign_in.app_session,
            session: Some(me.session),
            profile: code.sign_in.profile.clone(),
            untold: Vec::new(),
            asked_userinfo: Some(false),
        };
        assert_eq!(session, Ok(Some(found)));
        // Another person changes nothing of it, and what nobody looked at stays so.
        let asked = async |person| {
            let asked = store.asked_userinfo(person, code.sign_in.app_session);
            asked.await.unwrap();
            let session = store.app_session(of.sid, a.organization).await;
            session.unwrap().unwrap().asked_userinfo
        };
        assert_eq!(asked(a.admin.person).await, Some(false));
        assert_eq!(asked(me.person).await, Some(true));
        // An address is told of who is in the organization, and of nobody else.
        let is_told = async |person| {
            let told = ["Told@Example.com".to_owned(), "no address".to_owned()];
            let told = store.addresses_told(person, code.sign_in.app_session, &told);
            told.await.unwrap();
            let found = "SELECT count(*) FROM told_addresses
                WHERE address = told_address(app_id, 'told@example.com')";
            fixture.database.value(found).await
        };
        let ended = |at: &str| {
            format!(
                "SET session_replication_role = replica;
                UPDATE memberships SET ended_at = {at} WHERE id = '{}'",
                me.membership
            )
        };
        assert_eq!(is_told(a.admin.person).await, "0");
        fixture.database.run(ended("now()")).await;
        assert_eq!(is_told(me.person).await, "0");
        fixture.database.run(ended("NULL")).await;
        assert_eq!(is_told(me.person).await, "1");
        // The walls keep it so: nobody takes it back.
        let back = "UPDATE app_sessions SET asked_userinfo = NULL";
        let mut superuser = fixture.database.superuser().await;
        for back in [back, "UPDATE app_sessions SET asked_userinfo = false"] {
            let refused = sqlx::raw_sql(back).execute(&mut superuser).await;
            let refused = refused.unwrap_err().into_database_error().unwrap();
            assert_eq!(refused.code().unwrap(), "23001");
        }
        let before = format!("SET session_replication_role = replica; {back}");
        fixture.database.run(before).await;
        assert_eq!(asked(me.person).await, None);
        let none = store.app_session(Uuid::now_v7(), a.organization).await;
        assert_eq!(none, Ok(None));
        let holds = async || {
            let decided = decide_again(store, me.person, code.sign_in.app_session, now()).await;
            decided.unwrap().is_ok()
        };
        assert!(holds().await);

        // The second use ends what the first began, and the third finds it over.
        assert_eq!(take(a.app, [7; 32], now()).await, Ok(CodeTaken::Used(of)));
        assert!(!holds().await);
        assert_eq!(take(a.app, [7; 32], now()).await, Ok(CodeTaken::Over(of)));

        // The next sign-in finds the same id, and an exact end.
        let new = new_code(9, None);
        let one = granted(store, a.app, me).await;
        store.issue_code(one, &new, now()).await.unwrap();
        assert_eq!(subject().await, Some(first));
        assert_eq!(
            take(a.app, [9; 32], new.expires_at).await,
            Ok(CodeTaken::Expired(CodeOf {
                sid: sid(9).await,
                ..of
            }))
        );
        let in_time = new.expires_at - Duration::seconds(1);
        let taken = take(a.app, [9; 32], in_time).await.unwrap();
        let CodeTaken::Taken(code) = taken else {
            panic!("{taken:?}");
        };
        let ended = store
            .end_app_session(me.person, code.sign_in.app_session, now())
            .await;
        assert_eq!(ended, Ok(()));
        let decided = decide_again(store, me.person, code.sign_in.app_session, now()).await;
        assert!(decided.unwrap().is_err());
    }

    /// Whoever had a code can send it again without end, and that takes no more than any person has.
    #[tokio::test]
    async fn codes_of_one_person_go_in_turn() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        // Only for what waits in vain.
        let hurried = store.with_patience(std::time::Duration::from_millis(500));
        let (a, b) = (&fixture.a, &fixture.b);
        let take = |app, side: &Side, hash| store.take_code(app, side.organization, hash, now());
        let first = take(a.app, a, a.member.code).await;
        assert!(matches!(first, Ok(CodeTaken::Taken(_))));
        let others = hold_line(store, a.member.person.as_uuid()).await;
        let again = hurried.take_code(a.app, a.organization, a.member.code, now());
        assert!(matches!(again.await, Err(Error::Busy)));
        // Nobody else waits for that.
        let made_up = take(a.app, a, [9; 32]).await;
        assert!(matches!(made_up, Ok(CodeTaken::Unknown)));
        let theirs = take(b.app, b, b.member.code).await;
        assert!(matches!(theirs, Ok(CodeTaken::Taken(_))));
        drop(others);
        let again = take(a.app, a, a.member.code).await;
        assert!(matches!(again, Ok(CodeTaken::Used(_))));
    }

    /// Whatever ends in between, there is either a code with all that belongs to it or nothing.
    #[tokio::test]
    async fn a_request_is_answered_once_and_only_while_the_session_is_open() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let me = &a.member;
        let counts = async || {
            let counts = "SELECT concat_ws(' ', (SELECT count(*) FROM auth_codes),
                (SELECT count(*) FROM app_sessions), (SELECT count(*) FROM pending_requests),
                (SELECT count(*) FROM audit_log WHERE kind = 'app_opened'))";
            fixture.database.value(counts).await
        };
        let request = pending(store).await;
        let before = counts().await;
        for (id, browser, at) in [
            (request, [2; 32], now()),
            (RequestId::new(), BROWSER, now()),
            (request, BROWSER, now() + Duration::hours(2)),
        ] {
            let one = granted(store, a.app, me).await;
            let code = new_code(1, Some((id, browser)));
            let issued = store.issue_code(one, &code, at).await;
            assert_eq!(issued, Ok(CodeIssued::RequestOver));
            assert_eq!(counts().await, before);
        }
        let one = granted(store, a.app, me).await;
        fixture
            .database
            .run(format!(
                "UPDATE sessions SET revoked_at = now() WHERE id = '{}'",
                me.session.as_uuid()
            ))
            .await;
        let code = new_code(1, Some((request, BROWSER)));
        let issued = store.issue_code(one, &code, now()).await;
        assert_eq!(issued, Ok(CodeIssued::SessionOver));
        assert_eq!(counts().await, before);
        // The request is still there for when they have signed in again.
        let kept = store.request(request, BROWSER, now()).await;
        assert!(kept.unwrap().is_some());
    }

    /// What can end while an app is given a code, or exchanges it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum End {
        SignedOut,
        /// By the browser that still shows the session from before they proved something more.
        SignedOutOfTheNext,
        /// By something that knows nothing of the queue for each person.
        Revoked,
        Membership,
        Access,
        Disabled,
    }

    impl End {
        const ALL: [Self; 6] = [
            Self::SignedOut,
            Self::SignedOutOfTheNext,
            Self::Revoked,
            Self::Membership,
            Self::Access,
            Self::Disabled,
        ];

        /// Makes A's member lose it, in another copy of the program than theirs.
        async fn happens(self, fixture: &Fixture, store: &Store) {
            let (a, me) = (&fixture.a, &fixture.a.member);
            let operator = Acting::operator(a.organization);
            let done = match self {
                Self::SignedOut => store.end_session(me.person, me.session, now()).await,
                Self::SignedOutOfTheNext => {
                    let more = Proven::SecondStep(SecondStep::Totp);
                    let next = store.step_up(me.person, me.session, more, [99; 32], now());
                    assert!(next.await.unwrap().is_some());
                    store.end_session(me.person, me.session, now()).await
                }
                Self::Revoked => {
                    let id = me.session.as_uuid();
                    let revoke =
                        format!("UPDATE sessions SET revoked_at = now() WHERE id = '{id}'");
                    fixture.database.run(revoke).await;
                    Ok(())
                }
                Self::Membership => {
                    crate::testing::end_membership(store, &operator, me.membership).await
                }
                Self::Access => {
                    let id = format!("SELECT id FROM access WHERE group_id = '{}'", a.group);
                    let id = fixture.database.value(id).await.parse().unwrap();
                    let id = AccessId::from_uuid(id);
                    store.remove_grant(&operator, id).await.map(drop)
                }
                // Nothing in Hallkeep does this yet. Whatever will waits in the person's queue.
                Self::Disabled => {
                    let id = me.person.as_uuid();
                    let disable = format!(
                        "SELECT pg_advisory_xact_lock(hashtextextended('{id}', 0));
                        UPDATE people SET disabled_at = now() WHERE id = '{id}'"
                    );
                    fixture.database.run(disable).await;
                    Ok(())
                }
            };
            assert_eq!(done, Ok(()), "{self:?}");
        }
    }

    /// Whether an app gets tokens for a code, and whether they work: both ask this last.
    async fn holds(store: &Store, person: PersonId, app_session: AppSessionId) -> bool {
        let decided = decide_again(store, person, app_session, now()).await;
        decided.unwrap().is_ok()
    }

    async fn open_app_sessions(fixture: &Fixture) -> String {
        let me = fixture.a.member.person.as_uuid();
        let open = format!(
            "SELECT count(*) FROM app_sessions s WHERE person_id = '{me}' AND NOT sign_in_is_over(s)"
        );
        fixture.database.value(open).await
    }

    /// The code is halfway when it happens: the session was found open, and the app's request is
    /// still to be answered. The fixture comes back to be dropped when all cases are done, see
    /// [`crate::testing::TestDatabase`].
    async fn ends_while_a_code_is_given_out(end: End) -> Fixture {
        let fixture = Fixture::create().await;
        let (store, a) = (&patient(&fixture.store), &fixture.a);
        let me = &a.member;
        let other = patient(&open(&fixture.database.url()).await);
        let request = pending(store).await;
        let mut holder = fixture.database.superuser().await;
        let hold = format!(
            "BEGIN; SELECT FROM pending_requests WHERE id = '{}' FOR UPDATE",
            request.as_uuid()
        );
        holder.execute(AssertSqlSafe(hold)).await.unwrap();

        let one = granted(store, a.app, me).await;
        let code = new_code(7, Some((request, BROWSER)));
        let answered = AtomicBool::new(false);
        let issue = store.issue_code(one, &code, now());
        let ending = async {
            fixture.database.until_one_waits().await;
            end.happens(&fixture, &other).await;
            answered.store(true, Ordering::SeqCst);
        };
        let release = async {
            // Access is looked at again when the sign-in begins, so until then nobody waits to take it.
            let is_answered = || answered.load(Ordering::SeqCst);
            fixture.database.until_waiting(2, is_answered).await;
            assert_eq!(is_answered(), end == End::Access, "{end:?}");
            holder.execute("ROLLBACK").await.unwrap();
        };
        let (issued, (), ()) = tokio::join!(issue, ending, release);
        let expected = if end == End::Access {
            CodeIssued::Changed
        } else {
            CodeIssued::Issued
        };
        assert_eq!(issued, Ok(expected), "{end:?}");

        // What was begun meanwhile was found by whoever ended it.
        assert_eq!(open_app_sessions(&fixture).await, "0", "{end:?}");
        fixture.write_ends().await;
        let in_open_sessions = "SELECT count(*) FROM app_sessions a
            JOIN sessions s ON s.id = a.session_id JOIN auth_codes c ON c.app_session_id = a.id
            WHERE s.revoked_at IS NULL AND c.hash = decode(repeat('07', 32), 'hex')";
        let in_open_sessions = fixture.database.value(in_open_sessions).await;
        assert_eq!(in_open_sessions, "0", "{end:?}");
        let taken = store.take_code(a.app, a.organization, [7; 32], now()).await;
        let works = match taken.unwrap() {
            CodeTaken::Taken(code) => holds(store, me.person, code.sign_in.app_session).await,
            _ => false,
        };
        assert!(!works, "{end:?}");
        fixture
    }

    #[tokio::test]
    async fn whatever_ends_while_a_code_is_given_out_takes_it_along() {
        let [a, b, c, d, e, f] = End::ALL.map(ends_while_a_code_is_given_out);
        let _until_all_are_done = tokio::join!(a, b, c, d, e, f);
    }

    /// What one browser and its app saw: codes given out, and tokens that were given or worked, each
    /// with when it was asked for.
    #[derive(Default)]
    struct Seen {
        codes: Vec<([u8; 32], Instant)>,
        tokens: Vec<(AppSessionId, Instant)>,
        /// Refresh tokens that the app holds in the end.
        refresh: Vec<[u8; 32]>,
    }

    /// The hash of the refresh token that comes after another, for tokens nobody has.
    fn after(hash: [u8; 32]) -> impl Fn(&[u8; 32]) -> [u8; 32] {
        move |salt| {
            let mut next = hash;
            for (to, from) in next.iter_mut().zip(salt) {
                *to ^= *from;
            }
            next
        }
    }

    fn random() -> [u8; 32] {
        let halves = [Uuid::now_v7().into_bytes(), Uuid::now_v7().into_bytes()];
        halves.concat().try_into().unwrap()
    }

    /// The app gets a refresh token and refreshes twice, each time with two of its threads at once. In
    /// the end someone sends an old one now and then, which ends the sign-in. Gives the last token,
    /// and when each answer was asked for that gave the app something.
    async fn refresh_without_a_pause(
        store: &Store,
        of: Browser,
        sign_in: &AppSignIn,
        replay: bool,
    ) -> (Option<[u8; 32]>, Vec<Instant>) {
        let first = random();
        let mut worked = Vec::new();
        let given = store.give_refresh_token(sign_in, first, now());
        if !given.await.unwrap() {
            return (None, worked);
        }
        let mut held = first;
        for _ in 0..2 {
            let asked = Instant::now();
            let refresh = async || {
                let next = after(held);
                let refreshed = store.refresh(of.app, of.owner, held, &next, random(), now());
                match refreshed.await.unwrap() {
                    Refreshed::Given(_, salt)
                        if holds(store, of.person, sign_in.app_session).await =>
                    {
                        Some(next(&salt))
                    }
                    _ => None,
                }
            };
            let (one, two) = tokio::join!(refresh(), refresh());
            if let (Some(one), Some(two)) = (one, two) {
                assert_eq!(one, two);
            }
            let Some(next) = one.or(two) else { break };
            worked.push(asked);
            held = next;
        }
        if replay {
            let late = now() + Duration::MINUTE;
            let refreshed = store.refresh(of.app, of.owner, first, after(first), random(), late);
            let refreshed = refreshed.await.unwrap();
            assert!(!matches!(refreshed, Refreshed::Given(..)), "{refreshed:?}");
        }
        (Some(held), worked)
    }

    /// Whose browser it is, and what it opens.
    #[derive(Clone, Copy)]
    struct Browser {
        person: PersonId,
        session: SessionId,
        app: AppId,
        owner: OrganizationId,
    }

    /// Opens the app without a pause until it is over. Every other code is sent twice at once, of which
    /// one at most counts.
    async fn open_without_a_pause(
        store: Store,
        of: Browser,
        over: Arc<AtomicBool>,
        tokens: Arc<AtomicUsize>,
    ) -> Seen {
        let mut seen = Seen::default();
        for round in 0.. {
            let asked = Instant::now();
            let decision = decide_access(&store, of.person, of.app, None, of.session, now());
            let Decision::Granted(granted) = decision.await.unwrap() else {
                break;
            };
            let answers = Some((pending(&store).await, BROWSER));
            let mut code = new_code(0, answers);
            let halves = [Uuid::now_v7().into_bytes(), Uuid::now_v7().into_bytes()];
            code.hash = halves.concat().try_into().unwrap();
            let issued = store.issue_code(granted, &code, now()).await;
            if issued.unwrap() != CodeIssued::Issued {
                break;
            }
            seen.codes.push((code.hash, asked));
            let counted = seen.tokens.len();
            let take = async || {
                let asked = Instant::now();
                let taken = store.take_code(of.app, of.owner, code.hash, now()).await;
                match taken.unwrap() {
                    CodeTaken::Taken(code)
                        if holds(&store, of.person, code.sign_in.app_session).await =>
                    {
                        Some((code.sign_in, asked))
                    }
                    _ => None,
                }
            };
            let taken = if round % 2 == 0 {
                take().await
            } else {
                let (one, two) = tokio::join!(take(), take());
                assert!(one.is_none() || two.is_none());
                one.or(two)
            };
            if let Some((sign_in, asked)) = taken {
                seen.tokens.push((sign_in.app_session, asked));
                let replay = round % 4 == 0;
                let refreshing = refresh_without_a_pause(&store, of, &sign_in, replay);
                let (held, worked) = refreshing.await;
                seen.refresh.extend(held);
                let worked = worked.into_iter();
                seen.tokens
                    .extend(worked.map(|asked| (sign_in.app_session, asked)));
            }
            let new = seen.tokens.len() - counted;
            tokens.fetch_add(new, Ordering::SeqCst);
            if over.load(Ordering::SeqCst) {
                break;
            }
        }
        seen
    }

    /// Eight browsers with one session, over two copies of the program, while it ends in a third.
    async fn ends_while_apps_are_opened(end: End) {
        let fixture = Fixture::create().await;
        let me = fixture.a.member.person;
        let mut copies = Vec::new();
        for _ in 0..3 {
            copies.push(open(&fixture.database.url()).await);
        }
        let browser = Browser {
            person: me,
            session: fixture.a.member.session,
            app: fixture.a.app,
            owner: fixture.a.organization,
        };
        let begun = "SELECT count(*) FROM app_sessions";
        let over = Arc::new(AtomicBool::new(false));
        let tokens = Arc::new(AtomicUsize::new(0));
        let mut browsers = JoinSet::new();
        for number in 0..8 {
            let store = copies[number % 2].clone();
            let (over, tokens) = (over.clone(), tokens.clone());
            browsers.spawn(open_without_a_pause(store, browser, over, tokens));
        }
        let ending = async {
            until("apps were given 72 tokens", async || {
                tokens.load(Ordering::SeqCst) >= 72
            })
            .await;
            end.happens(&fixture, &copies[2]).await;
            let answered = Instant::now();
            let begun = fixture.database.value(begun).await;
            // While the apps go on asking.
            fixture.write_ends().await;
            // They find out by themselves, and would go on for ever if they did not.
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            over.store(true, Ordering::SeqCst);
            (answered, begun)
        };
        let (seen, (answered, begun_by_then)) = tokio::join!(browsers.join_all(), ending);

        let codes: Vec<_> = seen.iter().flat_map(|seen| &seen.codes).collect();
        let tokens: Vec<_> = seen.iter().flat_map(|seen| &seen.tokens).collect();
        let refresh: Vec<_> = seen.iter().flat_map(|seen| &seen.refresh).collect();
        println!(
            "{end:?}: {} codes, {} tokens and {} refresh tokens",
            codes.len(),
            tokens.len(),
            refresh.len()
        );
        assert!(
            codes.len() > 8 && tokens.len() > 8 && refresh.len() > 8,
            "{end:?}"
        );
        assert!(codes.iter().all(|(_, asked)| *asked < answered), "{end:?}");
        // Nothing is begun after the answer, whatever was under way.
        let begun = fixture.database.value(begun).await;
        assert_eq!(begun, begun_by_then, "{end:?}");
        assert_eq!(open_app_sessions(&fixture).await, "0", "{end:?}");
        let unwritten = "SELECT count(*) FROM app_sessions WHERE ended_at IS NULL AND person_id";
        let unwritten = format!("{unwritten} = '{}'", me.as_uuid());
        assert_eq!(fixture.database.value(unwritten).await, "0", "{end:?}");
        assert!(tokens.iter().all(|(_, asked)| *asked < answered), "{end:?}");
        for (app_session, _) in tokens {
            assert!(!holds(&copies[0], me, *app_session).await, "{end:?}");
        }
        let (app, owner) = (fixture.a.app, fixture.a.organization);
        for (hash, _) in codes {
            let taken = copies[1].take_code(app, owner, *hash, now()).await;
            if let CodeTaken::Taken(code) = taken.unwrap() {
                assert!(
                    !holds(&copies[1], me, code.sign_in.app_session).await,
                    "{end:?}"
                );
            }
        }
        for hash in refresh {
            let refreshed = copies[1].refresh(app, owner, *hash, after(*hash), random(), now());
            if let Refreshed::Given(sign_in, _) = refreshed.await.unwrap() {
                assert!(!holds(&copies[1], me, sign_in.app_session).await, "{end:?}");
            }
        }
        assert_eq!(deadlocks(&fixture, &copies).await, "0", "{end:?}");
    }

    /// How often Postgres had to stop one of two that waited for each other. Each closes its
    /// connections for this, because only then are its counts sure to be there.
    async fn deadlocks(fixture: &Fixture, copies: &[Store]) -> String {
        for copy in copies {
            copy.pool.close().await;
            copy.changing.pool.close().await;
        }
        let deadlocks = "SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()";
        fixture.database.value(deadlocks).await
    }

    /// The second use ends the sign-in to the app, and so does the job that follows the end of the
    /// membership, which uses up the codes as well. The end itself waits for nobody.
    #[tokio::test]
    async fn a_code_used_twice_and_the_end_of_the_membership_do_not_wait_for_each_other() {
        let fixture = Fixture::create().await;
        let (a, me) = (&fixture.a, &fixture.a.member);
        let mut copies = Vec::new();
        for _ in 0..2 {
            copies.push(patient(&open(&fixture.database.url()).await));
        }
        let mut first = fixture.database.superuser().await;
        first.execute("BEGIN").await.unwrap();
        sqlx::query("UPDATE auth_codes SET used_at = now() WHERE hash = $1")
            .bind(me.code.as_slice())
            .execute(&mut first)
            .await
            .unwrap();
        let second = copies[0].take_code(a.app, a.organization, me.code, now());
        let ending = async {
            fixture.database.until_one_waits().await;
            End::Membership.happens(&fixture, &copies[1]).await;
            assert_eq!(open_app_sessions(&fixture).await, "0");
            fixture.write_ends().await;
        };
        let release = async {
            fixture.database.until_waiting(2, || false).await;
            first.execute("COMMIT").await.unwrap();
        };
        let (second, (), ()) = tokio::join!(second, ending, release);
        assert!(matches!(second, Ok(CodeTaken::Over(_))), "{second:?}");
        assert_eq!(open_app_sessions(&fixture).await, "0");
        assert_eq!(deadlocks(&fixture, &copies).await, "0");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn no_code_or_token_works_after_the_answer_that_what_it_rests_on_ended() {
        // Whoever passes by the queue may never get their turn while someone opens apps like this.
        let queued = End::ALL.into_iter().filter(|end| *end != End::Revoked);
        for end in queued {
            ends_while_apps_are_opened(end).await;
        }
    }

    /// And nothing in its place, whatever else they have shown.
    #[tokio::test]
    async fn only_an_address_that_was_shown_to_be_theirs_is_told() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let me = a.member.person;
        let told = async || {
            let told = store.as_person(me, |mut tx| async move {
                let through = Some(a.organization);
                let profile = tx.profile(a.organization, Some(a.app), through).await?;
                Ok((tx, profile.address))
            });
            told.await.unwrap()
        };
        let first = Some("member-a@example.com".to_owned());
        // Theirs is another than the one that is shown.
        assert_eq!(told().await, None);
        // A second one, which became theirs later.
        fixture
            .database
            .run(format!(
                "INSERT INTO person_emails (id, person_id, address, verified_at) VALUES
                    ('00000000-0000-7000-8000-000000000000', '{0}', 'a@example.com',
                        now() + interval '1 minute'),
                    ('00000000-0000-7000-8000-000000000001', '{0}', 'b@example.com', NULL)",
                me.as_uuid()
            ))
            .await;
        assert_eq!(told().await, None);
        // In other letters it is the same one.
        for (shown, expected) in [
            ("A@Example.com", Some("a@example.com".to_owned())),
            ("b@example.com", None),
            ("nobody@example.com", None),
            ("member-a@example.com", first),
        ] {
            let member = a.member.membership;
            let show = format!("UPDATE memberships SET address = '{shown}' WHERE id = '{member}'");
            fixture.database.run(show).await;
            // Whoever wrote it learns nothing by it.
            assert_eq!(told().await, None, "{shown}");
            fixture.joined_with(member, shown).await;
            assert_eq!(told().await, expected, "{shown}");
        }
        fixture
            .database
            .run("UPDATE person_emails SET verified_at = NULL WHERE address = 'member-a@example.com'")
            .await;
        assert_eq!(told().await, None);
        // Before it is known through which organization they come, there is none to tell.
        fixture
            .database
            .run("UPDATE person_emails SET verified_at = now()")
            .await;
        let before = store
            .profile(me, a.member.session, a.organization, a.app, None)
            .await;
        let before = before.unwrap();
        assert_eq!((before.name.as_str(), before.address), ("member-a", None));
        // The id is the organization's own.
        let theirs = store
            .profile(
                me,
                a.member.session,
                fixture.b.organization,
                fixture.b.app,
                None,
            )
            .await
            .unwrap();
        assert_eq!(theirs.subject, None);
    }

    /// Refusal: what an app calls somebody is theirs at that app for good. It is told to no other app, and never
    /// becomes anybody else's.
    #[tokio::test]
    async fn what_an_app_calls_somebody_is_theirs_alone_and_for_good() {
        use hallkeep_core::Departures;

        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let me = &a.member;
        let calls = async |app: Option<AppId>, owner: OrganizationId| {
            let person = me.person;
            let told = store.as_person(person, |mut tx| async move {
                let profile = tx.profile(owner, app, Some(a.organization)).await?;
                Ok((tx, profile.subject))
            });
            told.await.unwrap()
        };
        let before = format!("before {}", me.membership);
        assert_eq!(
            calls(Some(a.app), a.organization).await.as_ref(),
            Some(&before)
        );
        let own = calls(None, a.organization).await.unwrap();
        assert!(own.parse::<Uuid>().is_ok(), "{own}");
        assert_eq!(calls(Some(AppId::new()), a.organization).await, Some(own));
        // Another organization's app with the same row would have to be that organization's.
        assert_eq!(calls(Some(a.app), b.organization).await, None);

        // The app hears the same when their sign-in ends, or it would end nobody's.
        let database = &fixture.database;
        let told =
            "UPDATE oidc_connections SET tell_sign_out_address = 'https://wiki.example.com/out';
            DELETE FROM jobs; DELETE FROM auth_codes;
            UPDATE app_sessions SET ended_at = NULL";
        database
            .run(format!("SET session_replication_role = replica; {told}"))
            .await;
        let by = Acting::operator(a.organization);
        let left = store.end_membership(&by, me.membership, now()).await;
        left.unwrap();
        fixture.write_ends().await;
        let heard = format!(
            "SELECT string_agg(DISTINCT data ->> 'subject', ' ') FROM jobs
            WHERE kind = 'tell_signed_out' AND membership_id = '{}'",
            me.membership
        );
        assert_eq!(database.value(heard).await, before);

        let row = |person: PersonId, called: &str| {
            format!(
                "INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
                VALUES ('{}', '{}', '{}', '{called}')",
                a.organization,
                a.app,
                person.as_uuid()
            )
        };
        for (what, sql, refused) in [
            ("somebody else's", row(b.member.person, &before), "23505"),
            ("another one", row(me.person, "other"), "23505"),
            ("none", row(b.member.person, ""), "23514"),
            ("with a space", row(b.member.person, "kim "), "23514"),
            ("no ASCII", row(b.member.person, "K\u{131}m"), "23514"),
            ("too long", row(b.member.person, &"k".repeat(256)), "23514"),
            (
                "changed",
                "UPDATE app_person_ids SET called = 'x' || called".to_owned(),
                "23001",
            ),
        ] {
            let mut superuser = database.superuser().await;
            let done = superuser.execute(AssertSqlSafe(sql)).await;
            let error = done.unwrap_err();
            let code = error.as_database_error().unwrap().code();
            assert_eq!(code.as_deref(), Some(refused), "{what}");
        }
        // It outlasts them, and goes only with the app.
        let kept = format!(
            "SELECT count(*) FROM app_person_ids WHERE person_id = '{}'",
            me.person.as_uuid()
        );
        assert_eq!(database.value(kept).await, "1");
    }

    /// The first and last name are those of the organization that they come through, and no other's stand
    /// in for them. What cannot be seen is none.
    #[tokio::test]
    async fn an_app_is_told_only_the_first_and_last_name_of_where_they_came_from() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let person = fixture.shared;
        fixture
            .database
            .run(format!(
                "UPDATE memberships SET given_name = 'Sam', family_name = U&'\\200B' WHERE id = '{}'",
                b.shared.membership
            ))
            .await;
        let told = async |through: Option<OrganizationId>| {
            let told = store.as_person(person, |mut tx| async move {
                let profile = tx.profile(a.organization, Some(a.app), through).await?;
                Ok((tx, profile))
            });
            let told = told.await.unwrap();
            (told.given_name, told.family_name)
        };
        assert_eq!(told(Some(a.organization)).await, (None, None));
        let sam = (Some("Sam".to_owned()), None);
        assert_eq!(told(Some(b.organization)).await, sam);
        assert_eq!(told(None).await, (None, None));
    }

    /// Someone in two organizations opens the same app of the first through each of them.
    #[tokio::test]
    async fn an_app_is_told_what_the_organization_shows_that_they_came_through() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let person = fixture.shared;
        fixture
            .database
            .run(format!(
                "UPDATE memberships SET name = 'Work Sam' WHERE id = '{}';
                INSERT INTO person_emails (id, person_id, address, verified_at)
                    VALUES (uuidv7(), '{}', 'work@example.com', NULL)",
                b.shared.membership,
                person.as_uuid()
            ))
            .await;
        fixture
            .joined_with(b.shared.membership, "Work@example.com")
            .await;
        let told = async |through: OrganizationId| {
            let told = store.as_person(person, |mut tx| async move {
                let profile = tx
                    .profile(a.organization, Some(a.app), Some(through))
                    .await?;
                Ok((tx, profile))
            });
            let told = told.await.unwrap();
            (told.name, told.address)
        };
        let of = |name: &str, address| (name.to_owned(), Option::map(address, str::to_owned));
        let first = of("shared", Some("shared@example.com"));
        assert_eq!(told(a.organization).await, first);
        // What it shows was not shown to be theirs yet.
        assert_eq!(told(b.organization).await, of("Work Sam", None));
        let shown =
            "UPDATE person_emails SET verified_at = now() WHERE address = 'work@example.com'";
        fixture.database.run(shown).await;
        assert_eq!(
            told(b.organization).await,
            of("Work Sam", Some("work@example.com"))
        );
        assert_eq!(told(a.organization).await, first);
    }

    #[tokio::test]
    async fn a_wrong_request_is_found_in_the_log_of_the_apps_owner() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let event = Event::AppRequestRefused {
            app: None,
            why: RequestFault::AppUnknown,
            sign_in: None,
            sent: Some("x".to_owned()),
            allowed: vec!["y".to_owned()],
            asked_at: None,
            told_app: None,
            saml: None,
        };
        let owner = Some(fixture.a.organization);
        let (me, other) = (fixture.a.member.person, fixture.b.member.person);
        let shared = fixture.shared;
        let (a, b) = (fixture.a.organization, fixture.b.organization);
        let came_as = |person, through| Some(CameAs { person, through });
        for (owner, person, reference) in [
            (owner, None, "R1"),
            (None, None, "R2"),
            (owner, came_as(me, a), "R3"),
            // Someone who is no member of the owner's is not named there.
            (owner, came_as(other, a), "R4"),
            // Nor is one who is and came through another, which is told what is its own.
            (owner, came_as(shared, b), "R5"),
        ] {
            let noted = store.app_request_refused(owner, person, &event, reference, None);
            noted.await.unwrap();
        }
        let log = format!(
            "SELECT string_agg(concat_ws(' ', reference, actor, details ->> 'why',
                organization_id = '{0}', actor_id = (SELECT id FROM memberships
                    WHERE organization_id = '{0}' AND person_id = '{1}')), ', ' ORDER BY reference)
            FROM audit_log WHERE kind = 'app_request_refused'
                AND organization_id IS DISTINCT FROM '{2}'",
            fixture.a.organization,
            me.as_uuid(),
            fixture.b.organization
        );
        assert_eq!(
            fixture.database.value(log).await,
            "R1 person app_unknown t, R2 person app_unknown, R3 person app_unknown t t, R4 person app_unknown t, \
            R5 person app_unknown t"
        );
        let log = format!(
            "SELECT string_agg(concat_ws(' ', reference, actor_id = '{}', details ->> 'sent',
                details ->> 'allowed'), ', ') FROM audit_log WHERE organization_id = '{}'
                AND kind = 'app_request_refused'",
            fixture.b.shared.membership, fixture.b.organization
        );
        assert_eq!(fixture.database.value(log).await, "R5 t []");
    }

    #[tokio::test]
    async fn codes_are_removed_when_nothing_of_them_is_in_use() {
        let fixture = Fixture::create().await;
        let me = fixture.a.member.app_session;
        let left = async || {
            fixture.store.remove_expired().await.unwrap();
            let left = "SELECT concat_ws(' ', (SELECT count(*) FROM auth_codes),
                (SELECT count(*) FROM app_sessions))";
            fixture.database.value(left).await
        };
        assert_eq!(left().await, "8 8");
        // One was used, and nothing that came of it works any more.
        for (sql, expected) in [
            (
                format!(
                    "UPDATE refresh_tokens SET revoked_at = now() WHERE app_session_id = '{me}';
                    UPDATE auth_codes SET used_at = now(), expires_at = now() - interval '59 minutes'
                        WHERE app_session_id = '{me}'"
                ),
                "8 8",
            ),
            (
                format!(
                    "UPDATE auth_codes SET expires_at = now() - interval '61 minutes'
                    WHERE app_session_id = '{me}'"
                ),
                "7 8",
            ),
            // Nobody fetched the others, so no app knows of these sign-ins.
            (
                "SET session_replication_role = replica;
                DELETE FROM refresh_tokens;
                UPDATE app_sessions SET created_at = now() - interval '2 hours';
                UPDATE auth_codes SET expires_at = now() - interval '61 minutes'"
                    .to_owned(),
                "0 3",
            ),
        ] {
            fixture.database.run(sql).await;
            assert_eq!(left().await, expected);
        }
    }
}
