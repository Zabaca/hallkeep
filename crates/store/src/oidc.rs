//! Apps that sign people in with OpenID Connect: whom a request comes from, and codes from the making
//! to the end.

use hallkeep_core::{
    AppId, AppSessionId, ClaimsAsked, CodeIssued, CodeRow, CodeTaken, ConnectedApp, Connections,
    Event, Granted, Mention, NewCode, OrganizationId, PersonId, Profile, RequestId,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::{AsPerson, System, Tx};

impl Connections for Store {
    async fn connected_app(&self, client_id: &str) -> Result<Option<ConnectedApp>> {
        self.system(System::FindApp, |mut tx| async move {
            let row = sqlx::query(
                "SELECT a.id, a.name::text, a.title::text, a.organization_id, c.client_id, c.client_secret_hash,
                    c.pkce_required, c.redirect_addresses, c.groups_in_id_token
                FROM oidc_connections c
                JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
                WHERE c.client_id = $1",
            )
            .bind(client_id)
            .fetch_optional(tx.connection())
            .await?;
            let app = row.as_ref().map(connected_app).transpose()?;
            Ok((tx, app))
        })
        .await
    }

    async fn is_origin_of_an_app(&self, origin: &str) -> Result<bool> {
        self.system(System::FindApp, |mut tx| async move {
            let is = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT FROM oidc_connections c
                    JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
                    CROSS JOIN unnest(c.redirect_addresses) AS address
                    WHERE a.disabled_at IS NULL AND (address = $1
                        OR starts_with(address, $1 || '/') OR starts_with(address, $1 || '?')))",
            )
            .bind(origin)
            .fetch_one(tx.connection())
            .await?;
            Ok((tx, is))
        })
        .await
    }

    async fn issue_code(
        &self,
        granted: Granted,
        code: &NewCode,
        now: OffsetDateTime,
    ) -> Result<CodeIssued> {
        let granted = &granted;
        self.as_person(granted.person(), |mut tx| async move {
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
            let event = Event::AppOpened {
                app: granted.app().clone(),
                scopes: code.scopes.clone(),
            };
            tx.record(Some(granted.place()), None, &event).await?;
            Ok((tx, CodeIssued::Issued))
        })
        .await
    }

    async fn take_code(
        &self,
        app: AppId,
        hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<CodeTaken> {
        self.system(System::FindToken, |mut tx| async move {
            let row = sqlx::query(
                "SELECT c.person_id, c.app_id, c.app_session_id, s.sid, c.redirect_address,
                    c.code_challenge, c.nonce, c.scopes, c.id_token_claims, c.userinfo_claims
                FROM auth_codes c JOIN app_sessions s ON s.id = c.app_session_id
                WHERE c.hash = $1",
            )
            .bind(hash.as_slice())
            .fetch_optional(tx.connection())
            .await?;
            // Without a code there is no person either, and none has the id zero.
            let code = row.as_ref().map(code_row).transpose()?;
            let person = code.as_ref().map(|(_, code)| code.person);
            let person = person.unwrap_or(PersonId::from_uuid(Uuid::nil()));
            let mut tx = tx.as_person(person).await?;
            let Some((of, code)) = code else {
                return Ok((tx, CodeTaken::Unknown));
            };
            if of != app {
                return Ok((tx, CodeTaken::OfAnotherApp));
            }
            let taken = if tx.use_auth_code(&hash, now).await?.is_some() {
                CodeTaken::Taken(code)
            } else if !tx.was_used(&hash).await? {
                CodeTaken::Expired
            } else if tx.end_app_session(code.app_session, now).await? {
                CodeTaken::Used
            } else {
                CodeTaken::Over
            };
            Ok((tx, taken))
        })
        .await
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

    async fn app_session(&self, sid: Uuid) -> Result<Option<(PersonId, AppSessionId)>> {
        self.system(System::FindToken, |mut tx| async move {
            let found: Option<(Uuid, Uuid)> =
                sqlx::query_as("SELECT person_id, id FROM app_sessions WHERE sid = $1")
                    .bind(sid)
                    .fetch_optional(tx.connection())
                    .await?;
            let ids = |(person, id)| (PersonId::from_uuid(person), AppSessionId::from_uuid(id));
            Ok((tx, found.map(ids)))
        })
        .await
    }

    async fn profile(&self, person: PersonId, owner: OrganizationId) -> Result<Profile> {
        self.as_person(person, |mut tx| async move {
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
            .bind(tx.person())
            .bind(owner.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let row = row.ok_or(Error::Reference)?;
            let profile = Profile {
                subject: row.try_get("subject")?,
                name: row.try_get("name")?,
                address: row.try_get("address")?,
            };
            Ok((tx, profile))
        })
        .await
    }

    async fn app_request_refused(
        &self,
        owner: Option<OrganizationId>,
        event: &Event,
        reference: &str,
    ) -> Result<()> {
        let Some(owner) = owner else {
            return self
                .system(System::FindApp, |mut tx| async move {
                    tx.record_for(reference, event).await?;
                    Ok((tx, ()))
                })
                .await;
        };
        self.in_organization(owner, |mut tx| async move {
            tx.record_for(reference, event).await?;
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

/// With the app that it was given to.
fn code_row(row: &PgRow) -> Result<(AppId, CodeRow), sqlx::Error> {
    let code = CodeRow {
        person: PersonId::from_uuid(row.try_get("person_id")?),
        app_session: AppSessionId::from_uuid(row.try_get("app_session_id")?),
        sid: row.try_get("sid")?,
        redirect_address: row.try_get("redirect_address")?,
        code_challenge: row.try_get("code_challenge")?,
        nonce: row.try_get("nonce")?,
        scopes: row.try_get("scopes")?,
        claims: ClaimsAsked {
            id_token: row.try_get("id_token_claims")?,
            userinfo: row.try_get("userinfo_claims")?,
        },
    };
    Ok((AppId::from_uuid(row.try_get("app_id")?), code))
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
    use hallkeep_core::{
        Decision, PendingRequest, RequestFault, SignIns, decide_access, decide_again,
    };
    use time::Duration;

    use super::*;
    use crate::testing::{Fixture, Member};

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
        store.keep_request(BROWSER, &request, now()).await.unwrap()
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

        assert_eq!(
            store.take_code(b.app, [7; 32], now()).await,
            Ok(CodeTaken::OfAnotherApp)
        );
        assert_eq!(
            store.take_code(a.app, [8; 32], now()).await,
            Ok(CodeTaken::Unknown)
        );
        let taken = store.take_code(a.app, [7; 32], now()).await.unwrap();
        let CodeTaken::Taken(code) = taken else {
            panic!("{taken:?}");
        };
        assert_eq!(code.person, me.person);
        assert_eq!(code.redirect_address, new.redirect_address);
        assert_eq!(code.code_challenge, new.code_challenge);
        assert_eq!((&code.nonce, &code.scopes), (&new.nonce, &new.scopes));
        assert_eq!(code.claims, new.claims);
        let session = store.app_session(code.sid).await;
        assert_eq!(session, Ok(Some((me.person, code.app_session))));
        assert_eq!(store.app_session(Uuid::now_v7()).await, Ok(None));
        let holds = async || {
            let decided = decide_again(store, me.person, code.app_session, now()).await;
            decided.unwrap().is_ok()
        };
        assert!(holds().await);

        // The second use ends what the first began, and the third finds it over.
        assert_eq!(
            store.take_code(a.app, [7; 32], now()).await,
            Ok(CodeTaken::Used)
        );
        assert!(!holds().await);
        assert_eq!(
            store.take_code(a.app, [7; 32], now()).await,
            Ok(CodeTaken::Over)
        );

        // The next sign-in finds the same id, and an exact end.
        let new = new_code(9, None);
        let one = granted(store, a.app, me).await;
        store.issue_code(one, &new, now()).await.unwrap();
        assert_eq!(subject().await, Some(first));
        assert_eq!(
            store.take_code(a.app, [9; 32], new.expires_at).await,
            Ok(CodeTaken::Expired)
        );
        let in_time = new.expires_at - Duration::seconds(1);
        let taken = store.take_code(a.app, [9; 32], in_time).await.unwrap();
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
            sent: None,
            allowed: Vec::new(),
        };
        let owner = Some(fixture.a.organization);
        store
            .app_request_refused(owner, &event, "R1")
            .await
            .unwrap();
        store.app_request_refused(None, &event, "R2").await.unwrap();
        let log = format!(
            "SELECT string_agg(concat_ws(' ', reference, actor, details ->> 'why',
                organization_id = '{}'), ', ' ORDER BY reference)
            FROM audit_log WHERE kind = 'app_request_refused'",
            fixture.a.organization
        );
        assert_eq!(
            fixture.database.value(log).await,
            "R1 person app_unknown t, R2 person app_unknown"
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
