//! Apps that sign people in with OpenID Connect: whom a request comes from, and codes from the making
//! to the end.

use std::collections::HashMap;

use hallkeep_core::{
    AppId, AppSessionId, ClaimsAsked, CodeIssued, CodeOf, CodeRow, CodeTaken, ConnectedApp,
    Connections, Event, Granted, Mention, NewCode, OrganizationId, PersonId, Profile, RequestId,
    SessionId,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::{AsPerson, InOrganization, System, Tx};
use crate::turns::Caller;

impl Store {
    async fn connected_apps(self, ids: Vec<String>) -> Result<HashMap<String, ConnectedApp>> {
        let ids = &ids;
        self.system(System::FindApp, |mut tx| async move {
            let rows = sqlx::query(
                "SELECT a.id, a.name::text, a.title::text, a.organization_id, c.client_id, c.client_secret_hash,
                    c.pkce_required, c.redirect_addresses, c.groups_in_id_token
                FROM oidc_connections c
                JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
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
            // An origin is all before the path, so each address is held against all of them at once.
            let found: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT origin FROM oidc_connections c
                JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
                CROSS JOIN unnest(c.redirect_addresses) AS address
                CROSS JOIN substring(address FROM '^[^:/?]+://[^/?]+') AS origin
                WHERE a.disabled_at IS NULL AND origin = ANY($1)",
            )
            .bind(origins)
            .fetch_all(tx.connection())
            .await?;
            let found = found.into_iter().map(|origin| (origin, ()));
            Ok((tx, found.collect()))
        })
        .await
    }

    /// Which of these are codes, whether they still work or not, and in whose name.
    async fn codes(
        self,
        hashes: Vec<[u8; 32]>,
    ) -> Result<HashMap<[u8; 32], (PersonId, AppSessionId)>> {
        let hashes: &Vec<&[u8]> = &hashes.iter().map(|hash| &hash[..]).collect();
        self.system(System::FindToken, |mut tx| async move {
            let found: Vec<([u8; 32], Uuid, Uuid)> = sqlx::query_as(
                "SELECT hash::bytea, person_id, app_session_id FROM auth_codes WHERE hash = ANY($1)",
            )
            .bind(hashes)
            .fetch_all(tx.connection())
            .await?;
            let found = found.into_iter();
            let found = found.map(|(hash, person, session)| {
                let session = AppSessionId::from_uuid(session);
                (hash, (PersonId::from_uuid(person), session))
            });
            Ok((tx, found.collect()))
        })
        .await
    }
}

impl Connections for Store {
    async fn connected_app(&self, client_id: &str) -> Result<Option<ConnectedApp>> {
        let id = client_id.to_owned();
        self.together(|store| &store.pages.apps, id, Self::connected_apps)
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
            if !tx.holds_session(granted).await? {
                return Ok((tx, CodeIssued::SessionOver));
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
            let session = session.ok_or(Error::Reference)?;
            tx.create_subject(granted.app_owner()).await?;
            tx.create_code(granted, session, code).await?;
            let mut claims = code.claims.id_token.iter().chain(&code.claims.userinfo);
            let without = match claims.find(|claim| *claim == "email") {
                Some(email) if !tx.has_shown_an_address().await? => vec![email.clone()],
                _ => Vec::new(),
            };
            let event = Event::AppOpened {
                app: granted.app().clone(),
                scopes: code.scopes.clone(),
                without,
            };
            tx.record(Some(granted.place()), None, &event).await?;
            Ok((tx, CodeIssued::Issued))
        });
        let issued = issued.await;
        turn.done();
        issued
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
        let Some((whose, session)) = whose.await? else {
            return Ok(CodeTaken::Unknown);
        };
        let (store, turn) = self
            .for_person(whose, Caller::SignedIn(session.as_uuid()))
            .await?;
        let taken = store.system(System::FindToken, |mut tx| async move {
            let row = sqlx::query(
                "SELECT c.person_id, c.organization_id, c.app_id, c.app_session_id, s.sid,
                    c.redirect_address, c.code_challenge, c.nonce, c.scopes, c.id_token_claims,
                    c.userinfo_claims
                FROM auth_codes c JOIN app_sessions s ON s.id = c.app_session_id
                WHERE c.hash = $1",
            )
            .bind(hash.as_slice())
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
            tx.hold_app_session(app_session).await?;
            let taken = if tx.use_auth_code(&hash, now).await?.is_some() {
                let profile = tx.profile(owner).await?;
                CodeTaken::Taken(Box::new(code_row(&row, of, app_session, profile)?))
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

    async fn app_session(
        &self,
        sid: Uuid,
        owner: OrganizationId,
    ) -> Result<Option<(PersonId, AppSessionId, Profile)>> {
        self.system(System::FindToken, |mut tx| async move {
            let found: Option<(Uuid, Uuid)> =
                sqlx::query_as("SELECT person_id, id FROM app_sessions WHERE sid = $1")
                    .bind(sid)
                    .fetch_optional(tx.connection())
                    .await?;
            // As in `take_code`: none has the id zero.
            let person = found.map_or(Uuid::nil(), |(person, _)| person);
            let person = PersonId::from_uuid(person);
            let mut tx = tx.as_person(person).await?;
            let Some((_, id)) = found else {
                return Ok((tx, None));
            };
            let profile = tx.profile(owner).await?;
            Ok((tx, Some((person, AppSessionId::from_uuid(id), profile))))
        })
        .await
    }

    async fn profile(&self, person: PersonId, owner: OrganizationId) -> Result<Profile> {
        self.as_person(person, |mut tx| async move {
            let profile = tx.profile(owner).await?;
            Ok((tx, profile))
        })
        .await
    }

    async fn app_request_refused(
        &self,
        owner: Option<OrganizationId>,
        person: Option<PersonId>,
        event: &Event,
        reference: &str,
    ) -> Result<()> {
        let now = OffsetDateTime::now_utc();
        let app = match event {
            Event::AppRequestRefused { app, .. } => app.as_ref().map(|app| app.id),
            _ => None,
        };
        if !self.memory.is_noted(owner, person, app, now) {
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
        self.in_organization(owner, |mut tx| async move {
            let member = match person {
                Some(person) => tx.membership_of(person).await?,
                None => None,
            };
            tx.record_for(member, reference, event).await?;
            Ok((tx, ()))
        })
        .await
    }
}

fn connected_app(row: &PgRow) -> Result<ConnectedApp, sqlx::Error> {
    let secret: Option<Vec<u8>> = row.try_get("client_secret_hash")?;
    let secret = secret.map(<[u8; 32]>::try_from).transpose();
    Ok(ConnectedApp {
        app: Mention {
            id: AppId::from_uuid(row.try_get("id")?),
            name: row.try_get("name")?,
            title: row.try_get("title")?,
        },
        owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
        client_id: row.try_get("client_id")?,
        secret: secret.map_err(|_| sqlx::Error::Decode("a hash of another length".into()))?,
        pkce_required: row.try_get("pkce_required")?,
        redirect_addresses: row.try_get("redirect_addresses")?,
        groups_in_id_token: row.try_get("groups_in_id_token")?,
    })
}

fn code_of(row: &PgRow) -> Result<CodeOf, sqlx::Error> {
    Ok(CodeOf {
        person: PersonId::from_uuid(row.try_get("person_id")?),
        organization: OrganizationId::from_uuid(row.try_get("organization_id")?),
        sid: row.try_get("sid")?,
    })
}

fn code_row(
    row: &PgRow,
    of: CodeOf,
    app_session: AppSessionId,
    profile: Profile,
) -> Result<CodeRow, sqlx::Error> {
    Ok(CodeRow {
        of,
        app_session,
        profile,
        redirect_address: row.try_get("redirect_address")?,
        code_challenge: row.try_get("code_challenge")?,
        nonce: row.try_get("nonce")?,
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
    async fn answer_request(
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

impl Tx<AsPerson> {
    pub(crate) async fn profile(&mut self, owner: OrganizationId) -> Result<Profile> {
        // The address they showed to be theirs first, so that it stays the same.
        let row = sqlx::query(
            "SELECT p.name::text,
                (SELECT subject FROM subjects WHERE organization_id = $2 AND person_id = p.id)
                    AS subject,
                (SELECT address::text FROM person_emails
                    WHERE person_id = p.id AND verified_at IS NOT NULL
                    ORDER BY verified_at, id LIMIT 1) AS address
            FROM people p WHERE p.id = $1",
        )
        .bind(self.person())
        .bind(owner.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(Error::Reference)?;
        Ok(Profile {
            subject: row.try_get("subject")?,
            name: row.try_get("name")?,
            address: row.try_get("address")?,
        })
    }

    /// Whether there is an address that they have shown to be theirs.
    async fn has_shown_an_address(&mut self) -> Result<bool> {
        let has = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM person_emails
                WHERE person_id = $1 AND verified_at IS NOT NULL)",
        )
        .bind(self.person())
        .fetch_one(self.connection())
        .await?;
        Ok(has)
    }

    /// The id that the owner of an app has for the person, which is made once.
    async fn create_subject(&mut self, owner: OrganizationId) -> Result<()> {
        sqlx::query(
            "INSERT INTO subjects (organization_id, person_id) VALUES ($1, $2)
            ON CONFLICT DO NOTHING",
        )
        .bind(owner.as_uuid())
        .bind(self.person())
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
        .await?;
        Ok(())
    }

    /// Keeps others from ending the sign-in to an app until the transaction ends. It comes before its
    /// codes, as when a membership ends: whoever finds a code used holds that too by then, and goes on to
    /// end this.
    async fn hold_app_session(&mut self, id: AppSessionId) -> Result<()> {
        sqlx::query("SELECT FROM app_sessions WHERE person_id = $1 AND id = $2 FOR NO KEY UPDATE")
            .bind(self.person())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        Ok(())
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

    /// Whether it had not ended before.
    async fn end_app_session(&mut self, id: AppSessionId, now: OffsetDateTime) -> Result<bool> {
        let ended = sqlx::query(
            "UPDATE app_sessions SET ended_at = $3
            WHERE person_id = $1 AND id = $2 AND ended_at IS NULL",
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
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Instant;

    use hallkeep_core::{
        AccessId, Acting, Decision, Management, PendingRequest, Proven, RequestFault, SecondStep,
        SessionId, Sessions, Visitor, Waiting, decide_access, decide_again,
    };
    use sqlx::{AssertSqlSafe, Executor};
    use time::Duration;
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::{Fixture, Member, Side};

    const BROWSER: [u8; 32] = [1; 32];

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn new_code(hash: u8, answers: Option<(RequestId, [u8; 32])>) -> NewCode {
        NewCode {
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

    async fn granted(store: &Store, app: AppId, member: &Member) -> Granted {
        let (person, session) = (member.person, member.session);
        let decision = decide_access(store, person, app, None, session, now()).await;
        match decision.unwrap() {
            Decision::Granted(granted) => granted,
            other => panic!("{other:?}"),
        }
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
        assert_eq!(
            app.redirect_addresses,
            ["https://wiki.example.com/callback"]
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
        assert_eq!(app.redirect_addresses.len(), 2);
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

    #[tokio::test]
    async fn a_code_holds_what_was_asked_and_is_told_to_its_own_app() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let me = &a.member;
        let take = |app, hash, at| store.take_code(app, a.organization, hash, at);
        let subject = async || {
            let profile = store.profile(me.person, a.organization).await;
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
        assert_eq!((code.of, code.profile.subject), (of, Some(first)));
        assert_eq!(code.redirect_address, new.redirect_address);
        assert_eq!(code.code_challenge, new.code_challenge);
        assert_eq!((&code.nonce, &code.scopes), (&new.nonce, &new.scopes));
        assert_eq!(code.claims, new.claims);
        let session = store.app_session(of.sid, a.organization).await;
        let found = (me.person, code.app_session, code.profile.clone());
        assert_eq!(session, Ok(Some(found)));
        let none = store.app_session(Uuid::now_v7(), a.organization).await;
        assert_eq!(none, Ok(None));
        let holds = async || {
            let decided = decide_again(store, me.person, code.app_session, now()).await;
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
            .end_app_session(me.person, code.app_session, now())
            .await;
        assert_eq!(ended, Ok(()));
        let decided = decide_again(store, me.person, code.app_session, now()).await;
        assert!(decided.unwrap().is_err());
    }

    /// Whatever ends in between, there is either a code with all that belongs to it or nothing.
    /// Whoever had a code can send it again without end, and that takes no more than any person has.
    #[tokio::test]
    async fn codes_of_one_person_go_in_turn() {
        let fixture = Fixture::create().await;
        let store = fixture
            .store
            .with_patience(std::time::Duration::from_millis(500));
        let (a, b) = (&fixture.a, &fixture.b);
        let take = |app, side: &Side, hash| store.take_code(app, side.organization, hash, now());
        let first = take(a.app, a, a.member.code).await;
        assert!(matches!(first, Ok(CodeTaken::Taken(_))));
        let mut others = Vec::new();
        while let Ok(turn) = store.for_person(a.member.person, Caller::Unknown).await {
            others.push(turn);
        }
        let again = take(a.app, a, a.member.code).await;
        assert!(matches!(again, Err(Error::Busy)));
        // Nobody else waits for that.
        let made_up = take(a.app, a, [9; 32]).await;
        assert!(matches!(made_up, Ok(CodeTaken::Unknown)));
        let theirs = take(b.app, b, b.member.code).await;
        assert!(matches!(theirs, Ok(CodeTaken::Taken(_))));
        drop(others);
        let again = take(a.app, a, a.member.code).await;
        assert!(matches!(again, Ok(CodeTaken::Used(_))));
    }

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

        /// Signing out ends the session and no sign-in to an app (ADR 0007).
        fn leaves_apps(self) -> bool {
            matches!(
                self,
                Self::SignedOut | Self::SignedOutOfTheNext | Self::Revoked
            )
        }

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
            "SELECT count(*) FROM app_sessions WHERE person_id = '{me}' AND ended_at IS NULL"
        );
        fixture.database.value(open).await
    }

    /// Looks again and again, for much longer than anything takes on a slow machine.
    async fn until(what: &str, is_so: impl AsyncFn() -> bool) {
        let started = Instant::now();
        while !is_so().await {
            assert!(started.elapsed().as_secs() < 60, "never came: {what}");
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    async fn two_wait(fixture: &Fixture) -> bool {
        let waiting = "SELECT count(*) >= 2 FROM pg_stat_activity
            WHERE datname = current_database() AND wait_event_type = 'Lock'";
        fixture.database.value(waiting).await == "true"
    }

    /// The code is halfway when it happens: the session was found open, and the app's request is
    /// still to be answered. The fixture comes back to be dropped when all cases are done, see
    /// [`crate::testing::TestDatabase`].
    async fn ends_while_a_code_is_given_out(end: End) -> Fixture {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let me = &a.member;
        let other = Store::open(&fixture.database.url()).await.unwrap();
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
            // Access is looked at when the code comes back, so nobody waits to take it.
            let is_answered = || answered.load(Ordering::SeqCst);
            until("the end waits or is answered", async || {
                is_answered() || two_wait(&fixture).await
            })
            .await;
            assert_eq!(is_answered(), end == End::Access, "{end:?}");
            holder.execute("ROLLBACK").await.unwrap();
        };
        let (issued, (), ()) = tokio::join!(issue, ending, release);
        assert_eq!(issued, Ok(CodeIssued::Issued), "{end:?}");

        // What was begun meanwhile was found by whoever ended it.
        let open = open_app_sessions(&fixture).await;
        let expected = match end {
            End::Membership | End::Disabled => "0",
            _ => "2",
        };
        assert_eq!(open, expected, "{end:?}");
        let in_open_sessions = "SELECT count(*) FROM app_sessions a
            JOIN sessions s ON s.id = a.session_id JOIN auth_codes c ON c.app_session_id = a.id
            WHERE s.revoked_at IS NULL AND c.hash = decode(repeat('07', 32), 'hex')";
        let in_open_sessions = fixture.database.value(in_open_sessions).await;
        let expected = if end == End::Access { "1" } else { "0" };
        assert_eq!(in_open_sessions, expected, "{end:?}");
        let taken = store.take_code(a.app, a.organization, [7; 32], now()).await;
        let works = match taken.unwrap() {
            CodeTaken::Taken(code) => holds(store, me.person, code.app_session).await,
            _ => false,
        };
        assert_eq!(works, end.leaves_apps(), "{end:?}");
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
                    CodeTaken::Taken(code) if holds(&store, of.person, code.app_session).await => {
                        Some((code.app_session, asked))
                    }
                    _ => None,
                }
            };
            if round % 2 == 0 {
                seen.tokens.extend(take().await);
            } else {
                let (one, two) = tokio::join!(take(), take());
                assert!(one.is_none() || two.is_none());
                seen.tokens.extend(one.or(two));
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
            copies.push(Store::open(&fixture.database.url()).await.unwrap());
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
            until("24 codes were exchanged for tokens", async || {
                tokens.load(Ordering::SeqCst) >= 24
            })
            .await;
            end.happens(&fixture, &copies[2]).await;
            let answered = Instant::now();
            let begun = fixture.database.value(begun).await;
            // They find out by themselves, and would go on for ever if they did not.
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            over.store(true, Ordering::SeqCst);
            (answered, begun)
        };
        let (seen, (answered, begun_by_then)) = tokio::join!(browsers.join_all(), ending);

        let codes: Vec<_> = seen.iter().flat_map(|seen| &seen.codes).collect();
        let tokens: Vec<_> = seen.iter().flat_map(|seen| &seen.tokens).collect();
        println!("{end:?}: {} codes and {} tokens", codes.len(), tokens.len());
        assert!(codes.len() > 8 && tokens.len() > 8, "{end:?}");
        assert!(codes.iter().all(|(_, asked)| *asked < answered), "{end:?}");
        // Nothing is begun after the answer, whatever was under way.
        if end != End::Access {
            let begun = fixture.database.value(begun).await;
            assert_eq!(begun, begun_by_then, "{end:?}");
        }
        if matches!(end, End::Membership | End::Disabled) {
            assert_eq!(open_app_sessions(&fixture).await, "0", "{end:?}");
        }
        if !end.leaves_apps() {
            assert!(tokens.iter().all(|(_, asked)| *asked < answered), "{end:?}");
            for (app_session, _) in tokens {
                assert!(!holds(&copies[0], me, *app_session).await, "{end:?}");
            }
            for (hash, _) in codes {
                let (app, owner) = (fixture.a.app, fixture.a.organization);
                let taken = copies[1].take_code(app, owner, *hash, now()).await;
                if let CodeTaken::Taken(code) = taken.unwrap() {
                    assert!(!holds(&copies[1], me, code.app_session).await, "{end:?}");
                }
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

    /// The second use ends the sign-in to the app, and so does the end of the membership, which uses up
    /// the codes as well.
    #[tokio::test]
    async fn a_code_used_twice_and_the_end_of_the_membership_do_not_wait_for_each_other() {
        let fixture = Fixture::create().await;
        let (a, me) = (&fixture.a, &fixture.a.member);
        let mut copies = Vec::new();
        for _ in 0..2 {
            copies.push(Store::open(&fixture.database.url()).await.unwrap());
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
        };
        let release = async {
            until("both wait", async || two_wait(&fixture).await).await;
            first.execute("COMMIT").await.unwrap();
        };
        let (second, (), ()) = tokio::join!(second, ending, release);
        assert!(matches!(second, Ok(CodeTaken::Used(_))), "{second:?}");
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

    #[tokio::test]
    async fn only_an_address_that_was_shown_to_be_theirs_is_told() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let me = a.member.person;
        let told = async || {
            let profile = store.profile(me, a.organization).await.unwrap();
            assert_eq!(profile.name, "member-a");
            profile.address
        };
        let first = Some("member-a@example.com".to_owned());
        assert_eq!(told().await, first);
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
        assert_eq!(told().await, first);
        fixture
            .database
            .run("UPDATE person_emails SET verified_at = NULL")
            .await;
        assert_eq!(told().await, None);
        // The id is the organization's own.
        let theirs = store.profile(me, fixture.b.organization).await.unwrap();
        assert_eq!(theirs.subject, None);
    }

    #[tokio::test]
    async fn a_wrong_request_is_found_in_the_log_of_the_apps_owner() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let event = Event::AppRequestRefused {
            app: None,
            why: RequestFault::AppUnknown,
            sign_in: None,
            sent: None,
            allowed: Vec::new(),
        };
        let owner = Some(fixture.a.organization);
        let (me, other) = (fixture.a.member.person, fixture.b.member.person);
        for (owner, person, reference) in [
            (owner, None, "R1"),
            (None, None, "R2"),
            (owner, Some(me), "R3"),
            // Someone who is no member of the owner's is not named there.
            (owner, Some(other), "R4"),
        ] {
            let noted = store.app_request_refused(owner, person, &event, reference);
            noted.await.unwrap();
        }
        let log = format!(
            "SELECT string_agg(concat_ws(' ', reference, actor, details ->> 'why',
                organization_id = '{0}', actor_id = (SELECT id FROM memberships
                    WHERE organization_id = '{0}' AND person_id = '{1}')), ', ' ORDER BY reference)
            FROM audit_log WHERE kind = 'app_request_refused'",
            fixture.a.organization,
            me.as_uuid()
        );
        assert_eq!(
            fixture.database.value(log).await,
            "R1 person app_unknown t, R2 person app_unknown, R3 person app_unknown t t, R4 person app_unknown t"
        );
    }

    #[tokio::test]
    async fn codes_are_removed_when_nothing_of_them_is_in_use() {
        let fixture = Fixture::create().await;
        let codes = "SELECT count(*) FROM auth_codes";
        let before = fixture.database.value(codes).await;
        fixture.store.remove_expired().await.unwrap();
        assert_eq!(fixture.database.value(codes).await, before);
        fixture
            .database
            .run(
                "UPDATE auth_codes SET expires_at = now() - interval '61 minutes';
                UPDATE refresh_tokens SET revoked_at = coalesce(revoked_at, now())",
            )
            .await;
        fixture.store.remove_expired().await.unwrap();
        assert_eq!(fixture.database.value(codes).await, "0");
    }
}
