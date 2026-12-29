//! What the sign-in pages keep and read, before and after it is known who is there, and the links
//! that the machine itself hands out.

use std::collections::HashMap;

use hallkeep_core::{
    Actor, AppId, Event, FullySignedIn, Home, HomeApp, Installation, IssuerId, LINK_LASTS,
    MeansVersion, MembershipId, Mention, Named, NewInstallation, NewPasskey, OrganizationId,
    Outage, PersonId, Refused, RequestId, Role, RoleId, Session, SignInRefusal, SignIns, Storage,
    Takes, saml_app_opens_at,
};
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::audit::stored;
use crate::called::{Called, name_in};
use crate::error::Result;
use crate::scope::{AsPerson, InOrganization, Joining, System, Tx};
use crate::sessions::still_open;
use crate::tries::ToNote;

/// An owner who can be recovered, as the operator is shown them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub name: String,
    pub address: String,
    pub organization: String,
    /// The organization's short name.
    pub organization_name: String,
}

/// What came of asking for a recovery link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// The link's hash was stored for this owner.
    Made(Owner),
    /// Not one owner but these, or none of them has the address that was given.
    Which(Vec<Owner>),
}

impl SignIns for Store {
    async fn installation(&self) -> Result<Option<Installation>> {
        // Every page asks for it.
        let look_up = |store: Self, _| async move {
            store
                .system(System::Setup, |mut tx| async move {
                    let installation = tx.installation().await?;
                    Ok((tx, installation.map(|one| ((), one)).into_iter().collect()))
                })
                .await
        };
        self.together(|store| &store.pages.installation, (), look_up)
            .await
    }

    async fn setup_link_works(&self, link: [u8; 32], now: OffsetDateTime) -> Result<bool> {
        self.system(System::Setup, |mut tx| async move {
            let works = sqlx::query_scalar(
                "SELECT NOT EXISTS (SELECT FROM issuers) AND EXISTS (
                    SELECT FROM setup_links
                    WHERE token_hash = $1 AND used_at IS NULL AND expires_at > $2)",
            )
            .bind(link.as_slice())
            .bind(now)
            .fetch_one(tx.connection())
            .await?;
            Ok((tx, works))
        })
        .await
    }

    async fn set_up(
        &self,
        link: [u8; 32],
        new: &NewInstallation,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.system(System::Setup, |mut tx| async move {
            // Of two at once, the second waits here and then finds an issuer.
            tx.lock("issuers").await?;
            if tx.installation().await?.is_some() || !tx.use_setup_link(&link, now).await? {
                return Ok((tx, false));
            }
            let organization = Mention {
                id: OrganizationId::new(),
                name: short_name(&new.organization),
                title: new.organization.clone(),
            };
            tx.create_installation(new, &organization).await?;

            let mut tx = tx.in_organization(organization.id).await?;
            let owner = tx.create_roles().await?;
            let id = organization.id;
            let event = Event::OrganizationMade {
                organization,
                for_app: None,
                had_app: false,
                their_id: None,
                had_by: None,
            };
            tx.record(Actor::Operator, &event).await?;

            let mut tx = tx.joining(id, new.person).await?;
            // Their address is only what they typed, so it is not verified: a mistake in it would
            // otherwise let a stranger recover the owner.
            let membership = tx.join_as_new_person(&new.name, &new.address, true, None, now);
            let membership = membership.await?;

            let mut tx = tx.as_person(new.person).await?;
            tx.add_passkey(&new.passkey_domain, &new.passkey, now)
                .await?;

            let mut tx = tx.in_organization(id).await?;
            let to = Named {
                id: membership,
                name: new.name.clone(),
            };
            tx.make_first_owner(Actor::Operator, to, owner).await?;
            Ok((tx.enter(System::Setup).await?, true))
        })
        .await
    }

    async fn passkey(
        &self,
        person: PersonId,
        domain: &str,
        credential_id: &[u8],
    ) -> Result<Option<(String, MeansVersion)>> {
        self.as_person(person, |mut tx| async move {
            let passkey: Option<(String, i64)> = sqlx::query_as(
                "SELECT k.credential::text, p.means_version
                FROM passkeys k JOIN people p ON p.id = k.person_id
                WHERE k.person_id = $1 AND k.passkey_domain = $2 AND k.credential_id = $3",
            )
            .bind(tx.person())
            .bind(domain)
            .bind(credential_id)
            .fetch_optional(tx.connection())
            .await?;
            let found = |(passkey, version)| (passkey, MeansVersion::from_i64(version));
            Ok((tx, passkey.map(found)))
        })
        .await
    }

    async fn passkey_ids(&self, person: PersonId, domain: &str) -> Result<Vec<Vec<u8>>> {
        self.as_person(person, |mut tx| async move {
            let ids = sqlx::query_scalar(
                "SELECT credential_id FROM passkeys
                WHERE person_id = $1 AND passkey_domain = $2 ORDER BY id",
            )
            .bind(tx.person())
            .bind(domain)
            .fetch_all(tx.connection())
            .await?;
            Ok((tx, ids))
        })
        .await
    }

    async fn add_passkey(
        &self,
        by: &FullySignedIn,
        domain: &str,
        passkey: &NewPasskey,
        now: OffsetDateTime,
    ) -> Result<Option<MeansVersion>> {
        self.as_person(by.person(), |mut tx| async move {
            // Whoever ends the session or disables the person waits, and those who did are seen here.
            let open = still_open(by.person(), by.session());
            let still = tx.hold_enabled().await?
                && open.fetch_optional(tx.connection()).await? == Some(true);
            if !still {
                return Ok((tx, None));
            }
            tx.add_passkey(domain, passkey, now).await?;
            let version = tx.means_version().await?;
            Ok((tx, Some(version)))
        })
        .await
    }

    async fn passkey_used(
        &self,
        person: PersonId,
        credential_id: &[u8],
        was: &str,
        becomes: &str,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.as_person(person, |mut tx| async move {
            let used = sqlx::query(
                "UPDATE passkeys SET credential = $4::jsonb, last_used_at = $5
                WHERE person_id = $1 AND credential_id = $2 AND credential = $3::jsonb",
            )
            .bind(tx.person())
            .bind(credential_id)
            .bind(was)
            .bind(becomes)
            .bind(now)
            .execute(tx.connection())
            .await?;
            Ok((tx, used.rows_affected() == 1))
        })
        .await
    }

    async fn home(&self, session: &Session) -> Result<Home> {
        let home = self.as_person(session.person, |mut tx| async move {
            let home = tx.home(session).await?;
            Ok((tx, home))
        });
        let mut home = home.await?;
        // A person cannot read how an app is connected, and need not.
        let is_silent = |app: &&mut HomeApp| app.launch_address.is_none();
        let silent: Vec<_> = home.apps.iter_mut().filter(is_silent).collect();
        if !silent.is_empty() {
            let ids = silent.iter().map(|app| app.id.as_uuid()).collect();
            let owners = self.owners_of_saml_apps(ids).await?;
            for app in silent {
                let owner = owners.get(&app.id.as_uuid());
                app.launch_address = owner.map(|owner| saml_app_opens_at(*owner, app.id));
            }
        }
        Ok(home)
    }

    async fn sign_in_refused(
        &self,
        person: Option<PersonId>,
        why: SignInRefusal,
        reference: &str,
    ) -> Result<()> {
        let event = &Event::SignInRefused { why };
        let Some(person) = person else {
            return self
                .system(System::SignIn, |mut tx| async move {
                    tx.record_for(reference, event).await?;
                    Ok((tx, ()))
                })
                .await;
        };
        self.as_person(person, |mut tx| async move {
            tx.record(None, Some(reference), event).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn app_refused(
        &self,
        person: PersonId,
        app: &Mention<AppId>,
        refused: &Refused,
        sign_in: Option<Uuid>,
        visit: Option<RequestId>,
        reference: &str,
    ) -> Result<()> {
        let place = refused.places.first().map(|place| place.organization);
        let one = ToNote {
            what: "app_refused",
            owner: refused.app_owner.or(place),
            app: Some(app.id),
            person: Some(person),
            from: None,
        };
        // Someone can open an app that is off as often as they like.
        let is_noted = || self.memory.is_noted(one, OffsetDateTime::now_utc());
        let event = &Event::AppRefused {
            app: app.clone(),
            reason: refused.reason.clone(),
            sign_in,
        };
        let Some(visit) = visit else {
            if !is_noted() {
                return Ok(());
            }
            return self
                .as_person(person, |tx| async move {
                    let tx = tx.turned_away(refused, event, reference).await?;
                    Ok((tx, ()))
                })
                .await;
        };
        let said = &said_of(person, refused, event)?;
        self.system(System::SignIn, |mut tx| async move {
            // Together with the entry, so that neither is there without the other.
            let is_new = tx.is_turned_away_anew(visit, said).await?;
            let mut tx = tx.as_person(person).await?;
            if is_new && is_noted() {
                tx = tx.turned_away(refused, event, reference).await?;
            }
            Ok((tx, ()))
        })
        .await
    }

    async fn app_opens(&self, visit: RequestId) -> Result<()> {
        self.system(System::SignIn, |mut tx| async move {
            sqlx::query(
                "UPDATE pending_requests SET last_refused = NULL
                WHERE id = $1 AND last_refused IS NOT NULL",
            )
            .bind(visit.as_uuid())
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        })
        .await
    }
}

/// All that the entries of a refusal say, and in whose logs they are.
fn said_of(person: PersonId, refused: &Refused, event: &Event) -> Result<Value> {
    let (_, event) = stored(event)?;
    let places = refused.places.iter();
    let places: Vec<_> = places.map(|place| place.membership.as_uuid()).collect();
    let owner = refused.app_owner.map(OrganizationId::as_uuid);
    Ok(json!([person.as_uuid(), event, places, owner]))
}

impl Tx<System> {
    /// Whether this is something else than what was last written of the visit, which it is from now on. Of
    /// two at once the second waits for the first. A visit that is over by now can say nothing of it.
    async fn is_turned_away_anew(&mut self, visit: RequestId, said: &Value) -> Result<bool> {
        let is_new = sqlx::query_scalar(
            "WITH changed AS (
                UPDATE pending_requests SET last_refused = $2
                WHERE id = $1 AND last_refused IS DISTINCT FROM $2 RETURNING id)
            SELECT EXISTS (SELECT FROM changed)
                OR NOT EXISTS (SELECT FROM pending_requests WHERE id = $1)",
        )
        .bind(visit.as_uuid())
        .bind(said)
        .fetch_one(self.connection())
        .await?;
        Ok(is_new)
    }
}

impl Tx<AsPerson> {
    async fn turned_away(
        mut self,
        refused: &Refused,
        event: &Event,
        reference: &str,
    ) -> Result<Self> {
        for place in &refused.places {
            self.record(Some(*place), Some(reference), event).await?;
        }
        if refused.places.is_empty() {
            self.record(None, Some(reference), event).await?;
        }
        let Some(owner) = refused.app_owner else {
            return Ok(self);
        };
        let person = self.person();
        let mut there = self.in_one_that_may_have_ended(owner).await?;
        there.record_for(None, reference, event).await?;
        there.as_person(PersonId::from_uuid(person)).await
    }
}

/// What goes when its time is over, a thousand at a time where there can be many. What hangs on others
/// is before them.
///
/// What is found first is an array and no `IN`, for the reason that `remove` in `waiting` has. And what
/// is asked of each row says after `WHERE` only by what it is found, and all else in `bool_or`. By an old
/// count any other index would seem as good, such as that of when something is over, and a join of all
/// with all as good as a question for each.
const EXPIRED: [&str; 34] = [
    "DELETE FROM setup_links WHERE expires_at < now()",
    "DELETE FROM recovery_links WHERE expires_at < now()",
    "DELETE FROM passkey_steps WHERE expires_at < now()",
    "DELETE FROM pending_requests WHERE expires_at < now()",
    "DELETE FROM outside_begun WHERE expires_at < now()",
    "DELETE FROM created_once WHERE expires_at < now()",
    // 10b
    "DELETE FROM tries WHERE kept_until < now()",
    // 12
    "DELETE FROM email_codes WHERE expires_at < now() AND (shown_until < now() OR shown_until IS NULL)",
    "DELETE FROM first_steps WHERE expires_at < now()",
    // 31
    "DELETE FROM moves WHERE expires_at < now()",
    // 13. Its policy keeps each for a while after its time, for whoever looks what became of it.
    "DELETE FROM invitations WHERE expires_at < now()",
    // Begun, and never shown to work.
    "DELETE FROM second_steps WHERE kind = 'totp' AND confirmed_at IS NULL
        AND created_at < now() - interval '1 day'",
    // 15
    "DELETE FROM front_sessions WHERE expires_at < now()",
    // 16
    "DELETE FROM plans WHERE greatest(expires_at, waits_until) < now()",
    // 17
    "UPDATE approvals SET request = NULL WHERE expires_at < now() AND request IS NOT NULL",
    "DELETE FROM approvals WHERE expires_at < now() - interval '7 days'",
    "DELETE FROM access_lost WHERE expires_at < now()",
    // 25b
    "DELETE FROM asked_access WHERE expires_at < now()",
    "DELETE FROM access_requests WHERE expires_at < now()",
    // 32c
    "DELETE FROM saml_requests WHERE expires_at < now()",
    // 45
    "DELETE FROM saml_seen WHERE expires_at < now()",
    // 33. With what it showed of people whom nobody here knows.
    "DELETE FROM provisioning_previews WHERE expires_at < now()",
    // 11
    "DELETE FROM jobs WHERE id = ANY (ARRAY(
        SELECT id FROM jobs WHERE done_at < now() - interval '30 days' LIMIT 1000))",
    // What waited for the app was told or given up long ago.
    "DELETE FROM app_person_ids WHERE app_id = ANY (ARRAY(
        SELECT app_id FROM removed_apps WHERE removed_at < now() - interval '30 days'))",
    "DELETE FROM told_addresses WHERE app_id = ANY (ARRAY(
        SELECT app_id FROM removed_apps WHERE removed_at < now() - interval '30 days'))",
    "DELETE FROM removed_apps WHERE removed_at < now() - interval '30 days'",
    // 42a
    "DELETE FROM offers_taken_back WHERE taken_at < now() - interval '1 day'",
    // 42e
    "DELETE FROM customer_letters WHERE at < now() - interval '1 day'",
    "DELETE FROM refresh_tokens WHERE hash = ANY (ARRAY(
        SELECT hash FROM refresh_tokens WHERE expires_at < now() ORDER BY expires_at LIMIT 1000))",
    // Sign-ins to apps, with all that hangs on them. A day after the end nobody asks about one.
    "DELETE FROM app_sessions WHERE id = ANY (ARRAY(
        SELECT id FROM app_sessions WHERE ended_at < now() - interval '1 day'
        ORDER BY ended_at LIMIT 1000))",
    // The app never fetched what the code was for, so it knows of no sign-in.
    "DELETE FROM app_sessions WHERE id = ANY (ARRAY(
        SELECT app_session_id FROM auth_codes
        WHERE used_at IS NULL AND expires_at < now() - interval '1 hour'
        ORDER BY expires_at LIMIT 1000))",
    // Nobody ended these. Without the session no sign-out reaches them, and without a token the app
    // has nothing of us that works.
    "DELETE FROM app_sessions WHERE id = ANY (ARRAY(
        SELECT s.id FROM app_sessions s
        WHERE s.ended_at IS NULL AND s.created_at < now() - interval '30 days'
            AND (s.session_id IS NULL OR (
                SELECT bool_or(o.expires_at < now()) FROM sessions o WHERE o.id = s.session_id))
            AND (SELECT bool_or(t.used_at IS NULL AND t.revoked_at IS NULL AND t.expires_at > now())
                FROM refresh_tokens t WHERE t.app_session_id = s.id) IS NOT TRUE
            AND (SELECT count(*) FROM front_sessions f WHERE f.app_session_id = s.id) = 0
        ORDER BY s.created_at LIMIT 1000))",
    // Its policy says when nothing that came of one can still be in use. One that was never used goes
    // with its sign-in, because it is how that is known.
    "DELETE FROM auth_codes WHERE hash = ANY (ARRAY(
        SELECT hash FROM auth_codes WHERE used_at IS NOT NULL AND expires_at < now()
        ORDER BY expires_at LIMIT 1000))",
    // Its policy keeps those that a sign-in still hangs on.
    "DELETE FROM sessions WHERE id = ANY (ARRAY(
        SELECT o.id FROM sessions o WHERE o.expires_at < now() AND (
            SELECT bool_or(s.ended_at IS NULL) FROM app_sessions s WHERE s.session_id = o.id) IS NOT TRUE
        ORDER BY o.expires_at LIMIT 1000))",
];

/// What is done at the machine itself, and by the program on its own.
impl Store {
    /// Keeps the hash of a new setup link. False when setup has been done, and then there is none.
    /// An older link goes on working until its hour is over, since another copy may have shown it.
    pub async fn add_setup_link(&self, link: [u8; 32], now: OffsetDateTime) -> Result<bool> {
        self.system(System::Setup, |mut tx| async move {
            let added = sqlx::query(
                "INSERT INTO setup_links (token_hash, expires_at)
                SELECT $1, $2 WHERE NOT EXISTS (SELECT FROM issuers)",
            )
            .bind(link.as_slice())
            .bind(now + LINK_LASTS)
            .execute(tx.connection())
            .await?;
            Ok((tx, added.rows_affected() == 1))
        })
        .await
    }

    /// Keeps the hash of a link with which an owner makes a new passkey, and says so in the log of
    /// every organization they own. `address` is needed when there are several owners.
    pub async fn add_recovery_link(
        &self,
        address: Option<&str>,
        organization: Option<&str>,
        link: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Recovery> {
        self.system(System::Operator, |mut tx| async move {
            let owners = tx.owners().await?;
            // Anybody can be shown with any address in an organization of their own.
            let meant = |owner: &&FoundOwner| {
                let shown = &owner.shown;
                address.is_none_or(|address| shown.address.eq_ignore_ascii_case(address))
                    && organization.is_none_or(|name| shown.organization_name == name)
            };
            let mut found = owners.iter().filter(meant);
            let one = found
                .next()
                .filter(|one| found.all(|other| other.person == one.person));
            let Some(one) = one else {
                let all = owners.into_iter().map(|owner| owner.shown).collect();
                return Ok((tx, Recovery::Which(all)));
            };
            sqlx::query(
                "INSERT INTO recovery_links (token_hash, person_id, expires_at)
                VALUES ($1, $2, $3)",
            )
            .bind(link.as_slice())
            .bind(one.person.as_uuid())
            .bind(now + LINK_LASTS)
            .execute(tx.connection())
            .await?;
            for place in owners.iter().filter(|owner| owner.person == one.person) {
                let mut inside = tx.in_organization(place.organization).await?;
                let event = Event::RecoveryLinkMade {
                    owner: Named {
                        id: place.membership,
                        name: place.shown.name.clone(),
                    },
                };
                inside.record(Actor::Operator, &event).await?;
                tx = inside.enter(System::Operator).await?;
            }
            Ok((tx, Recovery::Made(one.shown.clone())))
        })
        .await
    }

    /// Removes links, passkey steps, requests, codes, sessions, sign-ins to apps and what was created
    /// once, when their time is over, and says how many. Where one of them cannot be
    /// removed the others still are, and what was wrong first is said at the end.
    pub async fn remove_expired(&self) -> Result<u64> {
        // 10b. What is over goes also when this fails.
        let mut failed = self.note_refused().await.err();
        let mut removed = 0;
        let mut was_away = false;
        for sql in EXPIRED {
            let done = self.remove_all(sql, &mut removed).await;
            // One can be told so for a row that somebody holds. When the next is told it too, the database
            // is away, and each of the others would only wait as well.
            let is_away = matches!(&done, Err(error) if Self::outage(error) == Some(Outage::Away));
            match done {
                Ok(()) => {}
                Err(error) if is_away && was_away => return Err(failed.unwrap_or(error)),
                Err(error) => {
                    let what = sql.split_whitespace().nth(2);
                    tracing::warn!(
                        code = error.code(),
                        what,
                        "Not all that is over was removed."
                    );
                    failed.get_or_insert(error);
                }
            }
            was_away = is_away;
        }
        for done in [
            self.remove_kept_hosts().await,
            self.end_unused_passwords().await,
        ] {
            match done {
                Ok(more) => removed += more,
                Err(error) => _ = failed.get_or_insert(error),
            }
        }
        failed.map_or(Ok(removed), Err)
    }

    /// Each time in a transaction of its own, so that nobody waits for long behind it. What is more than
    /// a hundred of them goes the next time.
    async fn remove_all(&self, sql: &'static str, removed: &mut u64) -> Result<()> {
        for _ in 0..100 {
            let portion = self.system(System::Upkeep, |mut tx| async move {
                let gone = sqlx::query(sql).execute(tx.connection()).await?;
                Ok((tx, gone.rows_affected()))
            });
            let portion = portion.await?;
            *removed += portion;
            if portion != 1000 {
                break;
            }
        }
        Ok(())
    }

    /// 15b. Whoever runs the installation kept these for somebody, and has to hear that nobody took them.
    async fn remove_kept_hosts(&self) -> Result<u64> {
        let unused = self.system(System::Upkeep, |mut tx| async move {
            let gone: Vec<(String, String)> = sqlx::query_as(
                "WITH gone AS (
                    DELETE FROM kept_hosts WHERE expires_at < now() RETURNING host, kept_for)
                SELECT gone.host, o.name::text FROM gone
                JOIN organizations o ON o.id = gone.kept_for",
            )
            .fetch_all(tx.connection())
            .await?;
            Ok((tx, gone))
        });
        let unused = unused.await?;
        let mut count = 0;
        for (host, organization) in unused {
            count += 1;
            tracing::warn!(
                code = "kept_host_unused",
                host,
                organization,
                "a host was freed and kept for this organization, which put no front check there in time: anyone can take it from now on"
            );
        }
        Ok(count)
    }

    /// Whether setup has been done. An error is what shows that the database does not answer.
    pub async fn is_set_up(&self) -> Result<bool> {
        // Anyone can ask, not only what looks after the program.
        let ask = |store: Self, _| async move {
            store
                .system(System::Setup, |mut tx| async move {
                    let issuers = sqlx::query("SELECT FROM issuers")
                        .execute(tx.connection())
                        .await?;
                    let is_set_up = issuers.rows_affected() > 0;
                    Ok((tx, HashMap::from_iter(is_set_up.then_some(((), ())))))
                })
                .await
        };
        let asked = self.together(|store| &store.pages.is_set_up, (), ask);
        asked.await.map(|found: Option<()>| found.is_some())
    }
}

struct FoundOwner {
    person: PersonId,
    organization: OrganizationId,
    membership: MembershipId,
    shown: Owner,
}

impl Tx<System> {
    async fn installation(&mut self) -> Result<Option<Installation>> {
        // An organization that says nothing of its methods takes the usual ones (`Rules`).
        let row: Option<(String, String, Option<Called>, bool, bool)> = sqlx::query_as(
            "SELECT origin, passkey_domain, (
                    SELECT min(title::text) FROM organizations HAVING count(*) = 1),
                EXISTS (SELECT FROM organizations
                    WHERE coalesce(rules -> 'methods' ? 'password', true)),
                EXISTS (SELECT FROM organizations WHERE rules -> 'methods' ? 'email_code')
            FROM issuers ORDER BY id LIMIT 1",
        )
        .fetch_optional(self.connection())
        .await?;
        Ok(row.map(
            |(issuer, passkey_domain, organization, password, email_code)| Installation {
                issuer,
                passkey_domain,
                organization: organization.map(|Called(title)| title),
                takes: Takes {
                    password,
                    email_code,
                },
            },
        ))
    }

    async fn use_setup_link(&mut self, link: &[u8; 32], now: OffsetDateTime) -> Result<bool> {
        let used = sqlx::query(
            "UPDATE setup_links SET used_at = $2
            WHERE token_hash = $1 AND used_at IS NULL AND expires_at > $2",
        )
        .bind(link.as_slice())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(used.rows_affected() == 1)
    }

    async fn create_installation(
        &mut self,
        new: &NewInstallation,
        organization: &Mention<OrganizationId>,
    ) -> Result<()> {
        sqlx::query("INSERT INTO issuers (id, origin, passkey_domain) VALUES ($1, $2, $3)")
            .bind(IssuerId::new().as_uuid())
            .bind(&new.issuer)
            .bind(&new.passkey_domain)
            .execute(self.connection())
            .await?;
        sqlx::query("INSERT INTO organizations (id, name, title) VALUES ($1, $2, $3)")
            .bind(organization.id.as_uuid())
            .bind(&organization.name)
            .bind(&organization.title)
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Every owner of every organization, who has not left and is not disabled.
    async fn owners(&mut self) -> Result<Vec<FoundOwner>> {
        let rows = sqlx::query(
            "SELECT m.person_id, m.organization_id, m.id, m.name::text, m.address::text,
                o.title::text, o.name::text AS organization_name
            FROM memberships m
            JOIN people p ON p.id = m.person_id
            JOIN organizations o ON o.id = m.organization_id
            WHERE m.ended_at IS NULL AND p.disabled_at IS NULL AND EXISTS (
                SELECT FROM membership_roles h
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                    AND r.key = 'owner')
            ORDER BY o.title, m.name, m.id",
        )
        .fetch_all(self.connection())
        .await?;
        let owner = |row: &sqlx::postgres::PgRow| {
            Ok(FoundOwner {
                person: PersonId::from_uuid(row.try_get("person_id")?),
                organization: OrganizationId::from_uuid(row.try_get("organization_id")?),
                membership: MembershipId::from_uuid(row.try_get("id")?),
                shown: Owner {
                    name: name_in(row, "name")?,
                    address: row.try_get("address")?,
                    organization: name_in(row, "title")?,
                    organization_name: row.try_get("organization_name")?,
                },
            })
        };
        rows.iter().map(owner).collect()
    }
}

impl Tx<InOrganization> {
    /// The roles inside Hallkeep, which every organization has. Gives the owner's.
    pub(crate) async fn create_roles(&mut self) -> Result<RoleId> {
        let owner = RoleId::new();
        for (role, title) in [
            (Role::Owner, "Owner"),
            (Role::Admin, "Admin"),
            (Role::Helper, "Helper"),
            (Role::Auditor, "Auditor"),
            (Role::Member, "Member"),
        ] {
            sqlx::query(
                "INSERT INTO roles (id, organization_id, key, title) VALUES ($1, $2, $3, $4)",
            )
            .bind(
                if role == Role::Owner {
                    owner
                } else {
                    RoleId::new()
                }
                .as_uuid(),
            )
            .bind(self.organization())
            .bind(role.as_str())
            .bind(title)
            .execute(self.connection())
            .await?;
        }
        Ok(owner)
    }

    /// Nobody is here yet who could give a role, so this one is not judged like the others. It is
    /// only for the transaction that makes the organization: the first one, which a setup link from the
    /// machine itself has allowed, so the log names the operator, or a customer of an app.
    pub(crate) async fn make_first_owner(
        &mut self,
        by: Actor,
        to: Named<MembershipId>,
        owner: RoleId,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ($1, $2, $3)",
        )
        .bind(self.organization())
        .bind(to.id.as_uuid())
        .bind(owner.as_uuid())
        .execute(self.connection())
        .await?;
        let role = Role::Owner;
        self.record(by, &Event::RoleGiven { to, role }).await
    }
}

impl Tx<Joining> {
    /// Makes the person and their membership. The address is verified only when something that was sent
    /// to it, and to nobody else, has come back, or by an owner's yes to a move. `said` as in
    /// [`Tx::join_as`].
    pub(crate) async fn join_as_new_person(
        &mut self,
        name: &str,
        address: &str,
        said: bool,
        verified_at: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) -> Result<MembershipId> {
        let (_, person) = self.both();
        sqlx::query("INSERT INTO people (id, name, created_at) VALUES ($1, $2, $3)")
            .bind(person)
            .bind(name)
            .bind(now)
            .execute(self.connection())
            .await?;
        sqlx::query(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES ($1, $2, $3, $4)",
        )
        .bind(Uuid::now_v7())
        .bind(person)
        .bind(address)
        .bind(verified_at)
        .execute(self.connection())
        .await?;
        self.join_as(name, address, said).await
    }
}

impl Tx<AsPerson> {
    pub(crate) async fn add_passkey(
        &mut self,
        domain: &str,
        passkey: &NewPasskey,
        now: OffsetDateTime,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO passkeys
                (id, person_id, passkey_domain, credential_id, credential, name, created_at)
            VALUES ($1, $2, $3, $4, $5::jsonb, $6, $7)",
        )
        .bind(Uuid::now_v7())
        .bind(self.person())
        .bind(domain)
        .bind(&passkey.credential_id)
        .bind(&passkey.credential)
        .bind(&passkey.name)
        .bind(now)
        .execute(self.connection())
        .await?;
        self.record(None, None, &Event::PasskeyAdded).await
    }

    /// The person's name, if they are an owner now and not disabled.
    pub(crate) async fn name_of_owner(&mut self) -> Result<Option<String>> {
        let name: Option<Called> = sqlx::query_scalar(
            "SELECT p.name::text FROM people p
            WHERE p.id = $1 AND p.disabled_at IS NULL AND EXISTS (
                SELECT FROM memberships m
                JOIN membership_roles h
                    ON h.organization_id = m.organization_id AND h.membership_id = m.id
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE m.person_id = p.id AND m.ended_at IS NULL AND r.app_id IS NULL
                    AND r.key = 'owner')",
        )
        .bind(self.person())
        .fetch_optional(self.connection())
        .await?;
        Ok(name.map(|Called(name)| name))
    }

    /// Uses a link up, and with it every other one of the person's. Of two used at once, the second
    /// waits for the first and then finds none left to use.
    pub(crate) async fn use_recovery_link(
        &mut self,
        link: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<bool> {
        let used = sqlx::query(
            "UPDATE recovery_links SET used_at = $3
            WHERE person_id = $1 AND used_at IS NULL AND EXISTS (
                SELECT FROM recovery_links
                WHERE person_id = $1 AND token_hash = $2 AND used_at IS NULL AND expires_at > $3)",
        )
        .bind(self.person())
        .bind(link.as_slice())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(used.rows_affected() > 0)
    }
}

/// The name an organization has in files and commands: what is left of its title.
pub(crate) fn short_name(title: &str) -> String {
    let mut name = String::new();
    for letter in title.to_ascii_lowercase().chars() {
        if letter.is_ascii_alphanumeric() {
            name.push(letter);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    name.truncate(63);
    let name = name.trim_end_matches('-');
    if name.is_empty() {
        "organization".to_owned()
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        HomePlace, Means, NewMeans, Place, ProofRow, Proven, Reason, RecoverWith, SessionId,
        SignedInBy, Waiting, decide_fully_signed_in,
    };
    use tokio::task::JoinSet;

    use super::*;
    use crate::Error;
    use crate::testing::{Fixture, Member, TestDatabase, open};

    const LINK: [u8; 32] = [7; 32];
    const BROWSER: [u8; 32] = [8; 32];

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn passkey(id: u8) -> NewPasskey {
        NewPasskey {
            credential_id: vec![id; 16],
            credential: r#"{"counter": 1}"#.to_owned(),
            name: "Laptop".to_owned(),
        }
    }

    /// Whom a link is for, by its name, in a browser that has shown nothing.
    async fn recovering(
        store: &Store,
        link: [u8; 32],
        at: OffsetDateTime,
    ) -> Result<Option<(PersonId, String)>> {
        let found = store.recovering(link, BROWSER, at).await?;
        Ok(found.map(|found| (found.person, found.name)))
    }

    /// What they had goes on working.
    async fn recover(
        store: &Store,
        link: [u8; 32],
        person: PersonId,
        passkey: &NewPasskey,
        at: OffsetDateTime,
    ) -> Result<bool> {
        let recovery = RecoverWith {
            link,
            browser: BROWSER,
            person,
            means: NewMeans::Passkey(passkey.clone()),
            keeps_old: Some(true),
            letter: None,
        };
        let done = store.recover(&recovery, at).await;
        done.map(|done| done.is_some())
    }

    fn installation() -> NewInstallation {
        NewInstallation {
            issuer: "https://login.example.com".to_owned(),
            passkey_domain: "login.example.com".to_owned(),
            organization: "Northwind Dental & Co.".to_owned(),
            person: PersonId::new(),
            name: "Robin Vega".to_owned(),
            address: "robin@example.com".to_owned(),
            passkey: passkey(1),
        }
    }

    fn session(person: PersonId, by: SignedInBy) -> Session {
        Session {
            id: SessionId::new(),
            person,
            proofs: vec![ProofRow::new(Proven::SignIn(by), now())],
        }
    }

    async fn full(store: &Store, member: &Member) -> FullySignedIn {
        let decided = decide_fully_signed_in(store, member.person, member.session, now());
        decided.await.unwrap().unwrap()
    }

    async fn empty() -> (Store, TestDatabase) {
        let database = TestDatabase::create().await;
        (open(&database.url()).await, database)
    }

    #[tokio::test]
    async fn setup_makes_an_organization_with_its_owner() {
        let (store, database) = empty().await;
        assert_eq!(store.installation().await, Ok(None));
        assert!(!store.setup_link_works(LINK, now()).await.unwrap());
        assert!(store.add_setup_link(LINK, now()).await.unwrap());
        assert!(store.setup_link_works(LINK, now()).await.unwrap());
        let new = installation();
        assert!(store.set_up(LINK, &new, now()).await.unwrap());

        let made = store.installation().await.unwrap().unwrap();
        assert_eq!(made.issuer, new.issuer);
        assert_eq!(made.passkey_domain, new.passkey_domain);
        assert_eq!(made.organization, Some(new.organization.clone()));
        let mine = session(new.person, SignedInBy::Passkey);
        let home = store.home(&mine).await.unwrap();
        let place = HomePlace {
            id: home.places[0].id,
            organization: new.organization.clone(),
            role: Role::Owner,
        };
        assert_eq!((home.name, home.places), (new.name, vec![place]));
        let found = store.passkey(new.person, &new.passkey_domain, &[1; 16]);
        let found = found.await.unwrap();
        assert_eq!(
            found,
            Some((new.passkey.credential, MeansVersion::default()))
        );

        let name = "SELECT name FROM organizations";
        assert_eq!(database.value(name).await, "northwind-dental-co");
        let roles = "SELECT string_agg(key, ' ' ORDER BY key) FROM roles";
        assert_eq!(
            database.value(roles).await,
            "admin auditor helper member owner"
        );
        // Nobody has shown that the address is theirs.
        let verified = "SELECT count(*) || ' ' || count(verified_at) FROM person_emails";
        assert_eq!(database.value(verified).await, "1 0");
        let log = "SELECT string_agg(concat_ws(' ', organization_id IS NOT NULL, actor, kind), ', '
            ORDER BY id) FROM audit_log";
        assert_eq!(
            database.value(log).await,
            "t operator organization_made, f person passkey_added, t operator role_given"
        );
    }

    #[tokio::test]
    async fn a_setup_link_is_good_for_an_hour_and_until_setup_is_done() {
        let (store, database) = empty().await;
        let made = now();
        store.add_setup_link(LINK, made).await.unwrap();
        store.add_setup_link([6; 32], made).await.unwrap();
        let late = made + LINK_LASTS;
        assert!(!store.setup_link_works(LINK, late).await.unwrap());
        assert!(!store.setup_link_works([9; 32], made).await.unwrap());
        for (link, at) in [(LINK, late), ([9; 32], made)] {
            assert!(!store.set_up(link, &installation(), at).await.unwrap());
        }
        assert_eq!(store.installation().await, Ok(None));

        assert!(store.set_up(LINK, &installation(), made).await.unwrap());
        // Not the one that was used, nor one that was not.
        for link in [LINK, [6; 32]] {
            assert!(!store.setup_link_works(link, made).await.unwrap());
            assert!(!store.set_up(link, &installation(), made).await.unwrap());
        }
        assert!(!store.add_setup_link([5; 32], made).await.unwrap());
        let made = "SELECT (SELECT count(*) FROM organizations) || ' ' ||
            (SELECT count(*) FROM people) || ' ' || (SELECT count(*) FROM setup_links)";
        assert_eq!(database.value(made).await, "1 1 2");
    }

    /// With one link each, so that it is not the link that decides.
    #[tokio::test]
    async fn of_20_setups_at_once_one_wins() {
        let (store, database) = empty().await;
        let mut tries = JoinSet::new();
        for at in 0..20 {
            let store = store.clone();
            store.add_setup_link([at; 32], now()).await.unwrap();
            // Nothing of theirs is the same, so that only the order they are held to can stop them.
            let new = NewInstallation {
                issuer: format!("https://l{at}.example.com"),
                passkey_domain: format!("l{at}.example.com"),
                organization: format!("Organization {at}"),
                address: format!("robin{at}@example.com"),
                passkey: passkey(at),
                ..installation()
            };
            tries.spawn(async move { store.set_up([at; 32], &new, now()).await });
        }
        let won = tries.join_all().await;
        assert_eq!(won.iter().filter(|done| **done == Ok(true)).count(), 1);
        let made = "SELECT (SELECT count(*) FROM issuers) || ' ' || (SELECT count(*) FROM people)";
        assert_eq!(database.value(made).await, "1 1");
    }

    #[tokio::test]
    async fn a_setup_that_fails_makes_nothing_and_leaves_its_link() {
        let (store, database) = empty().await;
        store.add_setup_link(LINK, now()).await.unwrap();
        let bad = NewInstallation {
            address: "not an address".to_owned(),
            ..installation()
        };
        let failed = store.set_up(LINK, &bad, now()).await;
        assert!(matches!(failed, Err(Error::Invalid { .. })));
        assert_eq!(database.value("SELECT count(*) FROM issuers").await, "0");
        assert!(store.setup_link_works(LINK, now()).await.unwrap());
    }

    #[test]
    fn an_organizations_short_name_is_made_of_its_title() {
        let long = format!("{}-b", "a".repeat(62));
        for (title, name) in [
            ("Northwind Dental", "northwind-dental"),
            ("  A.B. & C!  ", "a-b-c"),
            ("東京", "organization"),
            (long.as_str(), long.trim_end_matches("-b")),
        ] {
            assert_eq!(short_name(title), name);
        }
        assert_eq!(short_name(&"a".repeat(200)).len(), 63);
    }

    /// Makes someone an owner behind the walls.
    async fn own(fixture: &Fixture, organization: OrganizationId, membership: MembershipId) {
        let sql = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, '{membership}', id FROM roles
            WHERE organization_id = '{organization}' AND key = 'owner'"
        );
        fixture.database.run(sql).await;
    }

    #[tokio::test]
    async fn an_owner_is_recovered_once_and_it_is_written_down() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let nobody = store.add_recovery_link(None, None, LINK, now()).await;
        assert_eq!(nobody, Ok(Recovery::Which(vec![])));
        own(&fixture, a.organization, a.shared.membership).await;
        own(&fixture, b.organization, b.shared.membership).await;
        // Someone else is shown with the same address in an organization of theirs.
        own(&fixture, b.organization, b.member.membership).await;
        let same = "UPDATE memberships SET address = 'Shared@example.com' WHERE id = ";
        let same = format!("{same}'{}'", b.member.membership);
        fixture.database.run(same).await;
        let address = Some("shared@example.com");
        let unclear = store.add_recovery_link(address, None, LINK, now()).await;
        let Ok(Recovery::Which(all)) = unclear else {
            panic!("{unclear:?}")
        };
        let whose = |one: &Owner| (one.name.clone(), one.organization_name.clone());
        let of = |name: &str, place: &str| (name.to_owned(), place.to_owned());
        assert_eq!(
            all.iter().map(whose).collect::<Vec<_>>(),
            [
                of("shared", "org-a"),
                of("member", "org-b"),
                of("shared", "org-b")
            ]
        );
        let other = store
            .add_recovery_link(address, Some("org-c"), LINK, now())
            .await;
        assert!(matches!(other, Ok(Recovery::Which(_))));

        let made = now();
        let recovery = store
            .add_recovery_link(address, Some("org-a"), LINK, made)
            .await;
        let owner = Owner {
            name: "shared".to_owned(),
            address: "shared@example.com".to_owned(),
            organization: "Organization a".to_owned(),
            organization_name: "org-a".to_owned(),
        };
        assert_eq!(recovery, Ok(Recovery::Made(owner)));
        // Each organization they own is told, and of nothing but its own.
        let log =
            "SELECT string_agg(concat_ws(' ', o.name, l.actor, l.details -> 'owner' ->> 'id'),
            ', ' ORDER BY o.name) FROM audit_log l JOIN organizations o ON o.id = l.organization_id
            WHERE kind = 'recovery_link_made'";
        assert_eq!(
            fixture.database.value(log).await,
            format!(
                "org-a operator {}, org-b operator {}",
                a.shared.membership, b.shared.membership
            )
        );

        let person = fixture.shared;
        let found = Some((person, "shared".to_owned()));
        assert_eq!(recovering(store, LINK, made).await, Ok(found));
        let late = made + LINK_LASTS;
        assert_eq!(recovering(store, LINK, late).await, Ok(None));
        assert_eq!(recovering(store, [9; 32], made).await, Ok(None));
        for (link, whose, at) in [
            (LINK, person, late),
            ([9; 32], person, made),
            (LINK, a.admin.person, made),
        ] {
            let done = recover(store, link, whose, &passkey(2), at).await;
            assert_eq!(done, Ok(false));
        }
        let mut tries = JoinSet::new();
        for at in 0..20 {
            let store = store.clone();
            tries.spawn(async move { recover(&store, LINK, person, &passkey(at), made).await });
        }
        let won = tries.join_all().await;
        assert_eq!(won.iter().filter(|done| **done == Ok(true)).count(), 1);
        assert_eq!(recovering(store, LINK, made).await, Ok(None));
        let ids = store.passkey_ids(person, "login.example.com").await;
        assert_eq!(ids.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn using_a_recovery_link_ends_the_persons_others() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        own(&fixture, a.organization, a.shared.membership).await;
        own(&fixture, a.organization, a.member.membership).await;
        let elsewhere = [100; 32];
        for (address, link) in (0..20)
            .map(|at| ("shared@example.com", [at; 32]))
            .chain([("member@example.com", elsewhere)])
        {
            let made = store
                .add_recovery_link(Some(address), None, link, now())
                .await;
            assert!(matches!(made, Ok(Recovery::Made(_))), "{made:?}");
        }
        // One that does not work ends nothing.
        let late = now() + LINK_LASTS;
        for (link, at) in [([99; 32], now()), ([0; 32], late), (elsewhere, now())] {
            let done = recover(store, link, fixture.shared, &passkey(50), at).await;
            assert_eq!(done, Ok(false));
        }
        let works = async |link| recovering(store, link, now()).await.unwrap().is_some();
        assert!(works([0; 32]).await && works([1; 32]).await);

        let mut tries = JoinSet::new();
        for at in 0..20 {
            let (store, person) = (store.clone(), fixture.shared);
            tries
                .spawn(async move { recover(&store, [at; 32], person, &passkey(at), now()).await });
        }
        let won = tries.join_all().await;
        assert_eq!(won.iter().filter(|done| **done == Ok(true)).count(), 1);
        assert_eq!(won.iter().filter(|done| **done == Ok(false)).count(), 19);
        for at in 0..20 {
            assert!(!works([at; 32]).await);
        }
        assert!(works(elsewhere).await);
    }

    #[tokio::test]
    async fn a_recovery_link_is_worth_nothing_to_someone_who_is_no_owner_any_more() {
        let own_membership = |fixture: &Fixture| fixture.a.member.membership;
        for change in [
            "UPDATE memberships SET ended_at = now() WHERE id = '{}'",
            "DELETE FROM membership_roles WHERE membership_id = '{}'",
            "UPDATE people SET disabled_at = now()
            WHERE id = (SELECT person_id FROM memberships WHERE id = '{}')",
        ] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            own(&fixture, a.organization, own_membership(&fixture)).await;
            let made = store.add_recovery_link(None, None, LINK, now()).await;
            assert!(matches!(made, Ok(Recovery::Made(_))));
            assert!(recovering(store, LINK, now()).await.unwrap().is_some());
            let id = own_membership(&fixture).to_string();
            fixture.database.run(change.replace("{}", &id)).await;
            assert_eq!(recovering(store, LINK, now()).await, Ok(None), "{change}");
            let key = passkey(2);
            let done = recover(store, LINK, a.member.person, &key, now()).await;
            assert_eq!(done, Ok(false), "{change}");
            let none = store.add_recovery_link(None, None, [6; 32], now()).await;
            assert_eq!(none, Ok(Recovery::Which(vec![])), "{change}");
        }
    }

    #[tokio::test]
    async fn of_several_owners_the_operator_says_which() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        own(&fixture, a.organization, a.shared.membership).await;
        own(&fixture, a.organization, a.member.membership).await;
        for address in [None, Some("admin@example.com")] {
            let Recovery::Which(owners) = store
                .add_recovery_link(address, None, LINK, now())
                .await
                .unwrap()
            else {
                panic!("{address:?} was enough");
            };
            let names: Vec<_> = owners.iter().map(|owner| owner.name.as_str()).collect();
            assert_eq!(names, ["member", "shared"]);
        }
        assert_eq!(recovering(store, LINK, now()).await, Ok(None));
        let made = store
            .add_recovery_link(Some("Member@Example.com"), None, LINK, now())
            .await;
        assert!(matches!(made, Ok(Recovery::Made(owner)) if owner.name == "member"));
        let (person, _) = recovering(store, LINK, now()).await.unwrap().unwrap();
        assert_eq!(person, a.member.person);
    }

    #[tokio::test]
    async fn a_passkey_is_found_only_as_its_persons_and_for_its_domain() {
        let fixture = Fixture::create().await;
        let (store, me, other) = (
            &fixture.store,
            fixture.a.member.person,
            fixture.a.admin.person,
        );
        let domain = "login.example.com";
        let by = full(store, &fixture.a.member).await;
        let added = store.add_passkey(&by, domain, &passkey(1), now()).await;
        assert_eq!(added, Ok(Some(MeansVersion::default())));
        let find = async |person, domain, id: u8| {
            let found = store.passkey(person, domain, &[id; 16]).await;
            found.unwrap().is_some()
        };
        assert!(find(me, domain, 1).await);
        assert!(!find(other, domain, 1).await);
        assert!(!find(PersonId::new(), domain, 1).await);
        assert!(!find(me, "other.example.com", 1).await);
        assert!(!find(me, domain, 2).await);
        assert_eq!(store.passkey_ids(me, "other.example.com").await, Ok(vec![]));
        let by = full(store, &fixture.a.admin).await;
        let again = store.add_passkey(&by, domain, &passkey(1), now()).await;
        assert_eq!(again.unwrap_err().code(), "passkey_taken");
    }

    #[tokio::test]
    async fn a_passkeys_counter_moves_on_once_for_each_use() {
        let fixture = Fixture::create().await;
        let (store, me) = (&fixture.store, fixture.a.member.person);
        let by = full(store, &fixture.a.member).await;
        let domain = "login.example.com";
        let added = store.add_passkey(&by, domain, &passkey(1), now()).await;
        assert_eq!(added, Ok(Some(MeansVersion::default())));
        let (one, two) = (r#"{"counter": 1}"#, r#"{"counter": 2}"#);
        let used = async |person, was, becomes| {
            let used = store.passkey_used(person, &[1; 16], was, becomes, now());
            used.await.unwrap()
        };
        assert!(!used(fixture.a.admin.person, one, two).await);
        assert!(used(me, one, two).await);
        assert!(!used(me, one, two).await);
        assert!(used(me, two, two).await);
        let noted = "SELECT count(*) FROM passkeys WHERE last_used_at IS NOT NULL";
        assert_eq!(fixture.database.value(noted).await, "1");
    }

    #[tokio::test]
    async fn what_has_expired_is_removed_and_nothing_else() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        assert_eq!(store.remove_expired().await, Ok(0));
        fixture
            .database
            .run(
                "UPDATE setup_links SET expires_at = now(); UPDATE recovery_links SET
                expires_at = now(); UPDATE passkey_steps SET expires_at = now();
                UPDATE pending_requests SET expires_at = now();
                UPDATE refresh_tokens SET expires_at = now() WHERE hash = (SELECT min(hash::text)::bytea
                    FROM refresh_tokens);
                UPDATE jobs SET done_at = now() - interval '29 days' WHERE person_id IS NOT NULL;
                UPDATE jobs SET done_at = now() - interval '31 days'
                    WHERE organization_id = (SELECT min(id::text)::uuid FROM organizations)",
            )
            .await;
        store.keep_step(BROWSER, None, "{}", now()).await.unwrap();
        let people = fixture.database.value("SELECT count(*) FROM people").await;
        let removed = store.remove_expired().await.unwrap();
        // One refresh token and one job among them.
        assert_eq!(removed, 5 + people.parse::<u64>().unwrap());
        let steps = "SELECT count(*) FROM passkey_steps";
        assert_eq!(fixture.database.value(steps).await, "1");
    }

    /// The digits of somebody who signs up are over after ten minutes. That they were right is good for an hour, in
    /// which they say what they are called.
    #[tokio::test]
    async fn digits_that_were_right_outlast_the_digits_of_a_letter() {
        let fixture = Fixture::create().await;
        fixture.database.run("DELETE FROM email_codes").await;
        let sql = format!(
            "INSERT INTO email_codes (id, browser_hash, address, purpose, sealed, app_id, shown_until, expires_at)
            SELECT gen_random_uuid(), decode(repeat('07', 32), 'hex'), name, 'sign_up', 'sealed', '{}', shown_until, expires_at
            FROM (VALUES ('never@example.com', NULL, now() - interval '1 second'),
                ('long.ago@example.com', now() - interval '1 second', now() - interval '51 minutes'),
                ('typed@example.com', now() + interval '1 minute', now() - interval '49 minutes'),
                ('coming@example.com', NULL, now() + interval '1 minute')) c (name, shown_until, expires_at)",
            fixture.a.app
        );
        fixture.database.run(sql).await;
        fixture.store.remove_expired().await.unwrap();
        let left = "SELECT string_agg(address, ', ' ORDER BY address) FROM email_codes";
        assert_eq!(
            fixture.database.value(left).await,
            "coming@example.com, typed@example.com"
        );
    }

    /// More than one portion of each. Nobody ends most sign-ins to apps, and without this they would
    /// stay for good.
    #[tokio::test]
    async fn sign_ins_to_apps_are_removed_once_nothing_can_come_of_them() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let like = a.member.app_session;
        // Without a token or a code, and with a session of its own that is over.
        let begin = async |count: usize, ended: &str, created: &str| {
            let sql = format!(
                "SET session_replication_role = replica;
                WITH new AS (
                    INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                        session_id, issuer_id, auth_time, methods, admission_id, created_at, ended_at)
                    SELECT gen_random_uuid(), organization_id, app_id, membership_id, person_id,
                        gen_random_uuid(), issuer_id, auth_time, methods, admission_id,
                        now() - interval '{created}', now() - {ended}
                    FROM app_sessions, generate_series(1, {count}) WHERE id = '{like}'
                    RETURNING session_id, person_id)
                INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                SELECT session_id, person_id, sha256(session_id::text::bytea),
                    now() - interval '1 day' FROM new"
            );
            fixture.database.run(sql).await;
        };
        let left = async || {
            store.remove_expired().await.unwrap();
            let left = "SELECT concat_ws(' ', (SELECT count(*) FROM app_sessions),
                (SELECT count(*) FROM sessions WHERE expires_at < now()))";
            fixture.database.value(left).await
        };
        assert_eq!(left().await, "8 0");
        begin(2500, "interval '25 hours'", "26 hours").await;
        begin(1, "interval '23 hours'", "40 days").await;
        begin(2500, "NULL::interval", "31 days").await;
        begin(1, "NULL::interval", "29 days").await;
        // Of the two that stay, one has not ended, and so its session stays too.
        assert_eq!(left().await, "10 1");

        // Nor does one go whose app has something that works, however old it is.
        let sql = format!(
            "SET session_replication_role = replica;
            UPDATE sessions SET expires_at = now() - interval '1 day';
            UPDATE app_sessions SET created_at = now() - interval '31 days';
            UPDATE auth_codes SET used_at = coalesce(used_at, now());
            DELETE FROM refresh_tokens WHERE app_session_id NOT IN ('{like}', '{}');
            DELETE FROM front_sessions WHERE app_session_id <> '{}';
            UPDATE refresh_tokens SET used_at = now() WHERE app_session_id <> '{like}'",
            a.admin.app_session, a.shared.app_session
        );
        fixture.database.run(sql).await;
        left().await;
        let stay =
            "SELECT count(*) || ' ' || bool_and(id IN (SELECT app_session_id FROM refresh_tokens
                WHERE used_at IS NULL UNION SELECT app_session_id FROM front_sessions))
            FROM app_sessions WHERE ended_at IS NULL";
        assert_eq!(fixture.database.value(stay).await, "2 true");
    }

    #[tokio::test]
    async fn nobody_adds_a_passkey_whose_sign_in_ended_meanwhile() {
        for change in [
            "UPDATE sessions SET revoked_at = now() WHERE id = '{session}'",
            "UPDATE people SET disabled_at = now() WHERE id = '{person}'",
        ] {
            let fixture = Fixture::create().await;
            let (store, me) = (&fixture.store, &fixture.a.member);
            let by = full(store, me).await;
            let change = change
                .replace("{session}", &me.session.as_uuid().to_string())
                .replace("{person}", &me.person.as_uuid().to_string());
            fixture.database.run(&change).await;
            let domain = "login.example.com";
            let added = store.add_passkey(&by, domain, &passkey(1), now()).await;
            assert_eq!(added, Ok(None), "{change}");
            let have = store.passkey_ids(me.person, domain).await.unwrap();
            assert!(!have.contains(&passkey(1).credential_id), "{change}");
        }
    }

    #[tokio::test]
    async fn a_refusal_is_found_by_its_reference() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let me = a.member.person;
        let app = Mention {
            id: a.app,
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        };
        let place = Place {
            organization: a.organization,
            membership: a.member.membership,
        };
        let refused = |places| Refused {
            reason: Reason::NoAccess,
            places,
            app_owner: None,
        };
        let unknown = SignInRefusal::PasskeyUnknown;
        store.sign_in_refused(None, unknown, "R1").await.unwrap();
        let failed = SignInRefusal::PasskeyFailed;
        store.sign_in_refused(Some(me), failed, "R2").await.unwrap();
        let there = refused(vec![place]);
        let noted = store.app_refused(me, &app, &there, None, None, "R3").await;
        noted.unwrap();
        let nowhere = refused(vec![]);
        let noted = store
            .app_refused(me, &app, &nowhere, None, None, "R4")
            .await;
        noted.unwrap();
        // The owner of the app reads that someone was turned away, and not who.
        let off = Refused {
            reason: Reason::AppOff,
            places: Vec::new(),
            app_owner: Some(fixture.b.organization),
        };
        let sid = Some(Uuid::now_v7());
        let noted = store.app_refused(me, &app, &off, sid, None, "R5").await;
        noted.unwrap();
        let owners = format!(
            "SELECT concat_ws(' ', reference, actor, actor_id, actor_name, person_id,
                details ->> 'reason', details ? 'sign_in')
            FROM audit_log WHERE reference = 'R5' AND organization_id = '{}'",
            fixture.b.organization
        );
        let expected = "R5 person app_off t";
        assert_eq!(fixture.database.value(owners).await, expected);
        let log = "SELECT string_agg(concat_ws(' ', reference, actor, kind, details ->> 'why',
                organization_id IS NOT NULL, person_id IS NOT NULL), ', '
                ORDER BY reference, organization_id IS NOT NULL)
            FROM audit_log WHERE reference IS NOT NULL";
        assert_eq!(
            fixture.database.value(log).await,
            "R1 person sign_in_refused passkey_unknown f f, \
            R2 person sign_in_refused passkey_failed f t, \
            R3 person app_refused t t, R4 person app_refused f t, \
            R5 person app_refused f t, R5 person app_refused t f"
        );
        assert_eq!(store.is_set_up().await, Ok(true));
        // Also the log, which nothing empties while its rules hold.
        let empties = "SET session_replication_role = replica; TRUNCATE issuers CASCADE";
        fixture.database.run(empties).await;
        assert_eq!(store.is_set_up().await, Ok(false));
    }

    /// Postgres can have counted when there was nothing. Upkeep then reads what is over a few times, and
    /// not once more for each row.
    #[tokio::test]
    async fn upkeep_reads_no_table_again_and_again_whatever_postgres_counted() {
        const MANY: u32 = 1_500;
        for (pages, of_indexes) in [(0, 2), (500, 200)] {
            let mut fixture = Fixture::create().await;
            fixture.fill_all(MANY).await;
            // All of it was over long ago.
            for one in [
                "setup_links SET expires_at",
                "recovery_links SET expires_at",
                "passkey_steps SET expires_at",
                "pending_requests SET expires_at",
                "tries SET kept_until",
                "front_sessions SET expires_at",
                "plans SET expires_at",
                "approvals SET expires_at",
                "passwords SET unused_until",
                "moves SET expires_at",
                "jobs SET done_at",
                "removed_apps SET removed_at",
                "refresh_tokens SET expires_at",
                "auth_codes SET expires_at",
                "sessions SET expires_at",
                "app_sessions SET ended_at",
            ] {
                let over = format!("UPDATE {one} = now() - interval '60 days'");
                let over = format!("SET session_replication_role = replica; {over}");
                fixture.database.run(over).await;
            }
            fixture.count_as(0, pages, of_indexes).await;
            let before = fixture.all_read().await;
            let removed = fixture.store.remove_expired().await.unwrap();
            let read = fixture.all_read().await - before;
            assert!(removed > u64::from(MANY) * 5, "{removed}");
            let most = 200 * MANY as usize;
            assert!(read < most, "counted on {pages} pages: {read}");
        }
    }

    /// Upkeep comes again and again, and a second step that works is not looked at each time to see that it does.
    #[tokio::test]
    async fn upkeep_finds_the_second_steps_that_were_never_shown_to_work_without_the_others() {
        const OTHERS: usize = 2_000;
        for (rows, pages, of_indexes) in [(0, 0, 2), (3, 500, 1), (1_000, 5_000, 5_000)] {
            let mut fixture = Fixture::create().await;
            let others = format!(
                "SET session_replication_role = replica;
                INSERT INTO people (id, name)
                    SELECT md5('person ' || n)::uuid, 'Many' FROM generate_series(0, {OTHERS}) n;
                INSERT INTO second_steps (id, person_id, kind, sealed, created_at, confirmed_at)
                    SELECT uuidv7(), md5('person ' || n)::uuid, 'totp', 'sealed', now() - interval '9 days',
                        CASE WHEN n > 0 THEN now() END FROM generate_series(0, {OTHERS}) n"
            );
            fixture.database.run(others).await;
            let begun = "SELECT count(*) FROM second_steps WHERE confirmed_at IS NULL
                AND created_at < now() - interval '1 day'";
            assert_eq!(fixture.database.value(begun).await, "1");
            fixture.count_as(rows, pages, of_indexes).await;
            let before = fixture.all_read_of("second_steps").await;
            fixture.store.remove_expired().await.unwrap();
            let read = fixture.all_read_of("second_steps").await - before;
            assert_eq!(fixture.database.value(begun).await, "0");
            assert!(
                read < 100,
                "{rows} rows on {pages} pages, {of_indexes} of indexes: {read}"
            );
        }
    }

    /// On a Monday many sessions are over, and many sign-ins of others are open. Whether one hangs on a
    /// session is looked up for each, and all that are open are not gone through each time.
    #[tokio::test]
    async fn upkeep_does_not_go_through_all_open_sign_ins_for_each_session() {
        const MANY: usize = 600;
        for (pages, of_indexes, people) in [(0, 2, 0), (500, 200, 0), (500, 2, 100_000)] {
            let mut fixture = Fixture::create().await;
            fixture
                .database
                .run(format!(
                    "SET session_replication_role = replica;
                    INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                    SELECT uuidv7(), person_id, sha256(n::text::bytea),
                        now() + CASE WHEN n > {MANY} THEN interval '1 day' ELSE '-1 hour' END
                    FROM (SELECT * FROM sessions LIMIT 1) one, generate_series(1, 2 * {MANY}) n;
                    INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                        session_id, issuer_id, auth_time, methods)
                    SELECT uuidv7(), a.organization_id, a.app_id, a.membership_id, a.person_id, s.id,
                        a.issuer_id, a.auth_time, a.methods
                    FROM (SELECT * FROM app_sessions LIMIT 1) a, sessions s
                    WHERE s.expires_at > now()"
                ))
                .await;
            fixture.count_as(0, pages, of_indexes).await;
            let more = format!(
                "SELECT pg_restore_relation_stats('schemaname', 'hallkeep', 'relname', 'people',
                    'relpages', 1, 'reltuples', {people}::real)"
            );
            fixture.database.run(more).await;
            let before = fixture.all_read().await;
            assert_eq!(fixture.store.remove_expired().await, Ok(MANY as u64));
            let read = fixture.all_read().await - before;
            assert!(read < 50 * MANY, "counted on {pages} pages: {read}");
        }
    }

    /// Nobody ended these sign-ins, and what each hangs on is looked up by itself, whatever was counted.
    #[tokio::test]
    async fn upkeep_looks_once_for_each_sign_in_that_nobody_ended() {
        const MANY: usize = 1_200;
        for (pages, of_indexes) in [(0, 2), (500, 200)] {
            let mut fixture = Fixture::create().await;
            fixture
                .database
                .run(format!(
                    "SET session_replication_role = replica;
                    UPDATE refresh_tokens SET used_at = NULL, revoked_at = NULL;
                    CREATE TABLE public.token AS SELECT * FROM refresh_tokens LIMIT 1;
                    INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                    SELECT md5('s' || n)::uuid, person_id, sha256(n::text::bytea),
                        now() + CASE WHEN n % 2 = 0 THEN interval '1 day' ELSE '-1 hour' END
                    FROM (SELECT * FROM sessions LIMIT 1) one, generate_series(1, {MANY}) n;
                    INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                        session_id, issuer_id, auth_time, methods, created_at)
                    SELECT md5('a' || n)::uuid, organization_id, app_id, membership_id, person_id,
                        md5('s' || n)::uuid, issuer_id, auth_time, methods, now() - interval '40 days'
                    FROM (SELECT * FROM app_sessions LIMIT 1) one, generate_series(1, {MANY}) n;
                    INSERT INTO refresh_tokens
                    SELECT (jsonb_populate_record(t, jsonb_build_object(
                        'hash', sha256(n::text::bytea), 'app_session_id', md5('a' || n)::uuid,
                        'expires_at', now() + CASE WHEN n % 3 = 0 THEN interval '1 day' ELSE '-1 hour' END
                    ))).* FROM public.token t, generate_series(1, {MANY}) n"
                ))
                .await;
            fixture.count_as(0, pages, of_indexes).await;
            let before = fixture.all_read().await;
            fixture.store.remove_expired().await.unwrap();
            let read = fixture.all_read().await - before;
            assert!(read < 100 * MANY, "counted on {pages} pages: {read}");
            // Those stay whose session goes on, and those with a token that works.
            let left = "SELECT count(*) FROM app_sessions a, generate_series(1, 1200) n
                WHERE a.id = md5('a' || n)::uuid AND n % 2 <> 0 AND n % 3 <> 0";
            assert_eq!(fixture.database.value(left).await, "0");
            let kept = "SELECT count(*) FROM app_sessions a, generate_series(1, 1200) n
                WHERE a.id = md5('a' || n)::uuid";
            assert_eq!(fixture.database.value(kept).await, "800");
        }
    }

    /// A row that somebody holds for long looks as if the database were away, and the parts after it have
    /// nothing to do with it. Two parts in a row are not held by chance.
    #[tokio::test]
    async fn a_row_that_is_held_keeps_nothing_else_from_being_removed() {
        for (held, left) in [
            (["pending_requests", "pending_requests"], "0"),
            (["setup_links", "pending_requests"], "0"),
            (["passkey_steps", "pending_requests"], "1"),
        ] {
            let fixture = Fixture::create().await;
            for table in [
                "setup_links",
                "passkey_steps",
                "pending_requests",
                "refresh_tokens",
            ] {
                let over = format!("UPDATE {table} SET expires_at = now() - interval '1 hour'");
                fixture.database.run(over).await;
            }
            let mut other = fixture.database.pool().begin().await.unwrap();
            for table in held {
                let hold = format!("SELECT FROM hallkeep.{table} FOR UPDATE");
                let rows = sqlx::query(sqlx::AssertSqlSafe(hold)).fetch_all(&mut *other);
                assert!(!rows.await.unwrap().is_empty(), "{table}");
            }
            let store = fixture
                .store
                .with_patience(std::time::Duration::from_secs(1));
            assert_eq!(store.remove_expired().await, Err(Error::Unavailable));
            let there = "SELECT count(*) FILTER (WHERE expires_at < now()) > 0 FROM refresh_tokens";
            let there = format!("SELECT ({there})::integer");
            assert_eq!(fixture.database.value(there).await, left, "{held:?}");
        }
    }

    /// Each has little to do with the others, and there are twenty.
    #[tokio::test]
    async fn what_cannot_be_removed_keeps_nothing_else_from_being_removed() {
        let fixture = Fixture::create().await;
        let over = "UPDATE setup_links SET expires_at = now() - interval '1 hour';
            UPDATE pending_requests SET expires_at = now() - interval '1 hour';
            CREATE FUNCTION public.refuses() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN RAISE EXCEPTION 'no'; END $$;
            CREATE TRIGGER refuses BEFORE DELETE ON setup_links
                FOR EACH ROW EXECUTE FUNCTION public.refuses()";
        fixture.database.run(over).await;
        let removed = fixture.store.remove_expired().await;
        assert!(matches!(removed, Err(Error::Refused { .. })), "{removed:?}");
        let left = "SELECT (SELECT count(*) FROM setup_links) || ' ' || (SELECT count(*) FROM pending_requests)";
        assert_eq!(fixture.database.value(left).await, "1 0");
    }
}
