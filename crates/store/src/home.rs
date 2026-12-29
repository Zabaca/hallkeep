//! What a person sees of themselves (ticket 14 has the page lead to the apps).

use hallkeep_core::{AppId, Home, HomeApp, HomePlace, Look, OrganizationId, Role, Session, ToShow};
use uuid::Uuid;

use crate::access::role;
use crate::called::Called;
use crate::error::Result;
use crate::scope::{AsPerson, Tx};

impl Tx<AsPerson> {
    pub(crate) async fn home(&mut self, session: &Session) -> Result<Home> {
        let person = "SELECT name::text, recovered_at FROM people WHERE id = $1";
        let (Called(name), recovered_at) = sqlx::query_as(person)
            .bind(self.person())
            .fetch_one(self.connection())
            .await?;
        let rows: Vec<(Uuid, Called, Vec<String>)> = sqlx::query_as(
            "SELECT o.id, o.title::text, ARRAY(
                SELECT r.key::text FROM membership_roles h
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                    AND r.app_id IS NULL)
            FROM memberships m JOIN organizations o ON o.id = m.organization_id
            WHERE m.person_id = $1 AND m.ended_at IS NULL ORDER BY o.title, o.id",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let (mut places, mut shown) = (Vec::new(), Vec::new());
        for (id, Called(organization), held) in rows {
            let own = OrganizationId::from_uuid(id);
            if !session.tells_of(own) {
                continue;
            }
            shown.push(id);
            let held: Vec<Role> = held
                .iter()
                .map(|name| role(name))
                .collect::<Result<_, _>>()?;
            places.push(HomePlace {
                id: own,
                organization,
                role: held.into_iter().max().unwrap_or(Role::Member),
            });
        }
        let apps: Vec<(Uuid, Called, Option<String>)> = sqlx::query_as(
            // From the person to the apps, each looked up for the one before, as in the decision.
            "SELECT a.id, a.title::text, a.launch_address FROM (
                SELECT DISTINCT way.app_id FROM (
                    SELECT id, organization_id FROM memberships
                    WHERE person_id = $1 AND ended_at IS NULL AND organization_id = ANY($2) OFFSET 0) m
                CROSS JOIN LATERAL (
                    SELECT app_id FROM access
                    WHERE organization_id = m.organization_id AND membership_id = m.id
                    UNION ALL
                    SELECT x.app_id FROM (
                        SELECT group_id FROM group_members
                        WHERE organization_id = m.organization_id AND membership_id = m.id OFFSET 0) i
                    CROSS JOIN LATERAL (
                        SELECT app_id FROM access
                        WHERE organization_id = m.organization_id AND group_id = i.group_id OFFSET 0) x
                    OFFSET 0) way
                OFFSET 0) opens
            CROSS JOIN LATERAL (
                SELECT id, title, launch_address FROM apps
                WHERE id = opens.app_id AND disabled_at IS NULL OFFSET 0) a
            ORDER BY lower(a.title), a.id",
        )
        .bind(self.person())
        .bind(&shown)
        .fetch_all(self.connection())
        .await?;
        let to_show: Vec<(Uuid, String, Uuid, Called, bool)> = sqlx::query_as(
            "SELECT coalesce(e.id, m.id), m.address::text, o.id, o.title::text, m.address_said
            FROM memberships m
            JOIN organizations o ON o.id = m.organization_id
            LEFT JOIN person_emails e ON e.person_id = m.person_id
                AND e.address_key = m.address_key
            WHERE m.person_id = $1 AND m.ended_at IS NULL
                AND (e.verified_at IS NULL OR NOT m.address_said)
                AND m.organization_id = ANY($2)
            ORDER BY o.title, m.id",
        )
        .bind(self.person())
        .bind(&shown)
        .fetch_all(self.connection())
        .await?;
        let to_show = to_show.into_iter();
        let to_show = to_show.map(|(id, address, of, Called(shown_by), is_said)| ToShow {
            id,
            address,
            organization: OrganizationId::from_uuid(of),
            shown_by,
            is_said,
        });
        // The colour alone, which is all that this page takes of a look, and all that a person's own
        // view of one has behind it: the pictures are their organization's to read.
        let colour = match shown.as_slice() {
            &[only] => sqlx::query_scalar::<_, Option<String>>(
                "SELECT colour FROM looks WHERE organization_id = $1 AND app_id IS NULL",
            )
            .bind(only)
            .fetch_optional(self.connection())
            .await?
            .flatten(),
            _ => None,
        };
        let look = Look {
            colour,
            ..Look::default()
        };
        let app = |(id, Called(title), launch_address)| HomeApp {
            id: AppId::from_uuid(id),
            title,
            launch_address,
        };
        let apps = apps.into_iter().map(app).collect();
        Ok(Home {
            name,
            places,
            apps,
            recovered_at,
            to_show: to_show.collect(),
            look,
        })
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        AppId, Decision, PersonId, ProofRow, Proven, SessionId, Sessions, SignIns, SignedInBy,
        decide_access,
    };
    use time::OffsetDateTime;

    use super::*;
    use crate::testing::{Fixture, nobodys_login};

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn session(person: PersonId, by: SignedInBy) -> Session {
        Session {
            id: SessionId::new(),
            person,
            proofs: vec![ProofRow::new(Proven::SignIn(by), now())],
        }
    }

    /// The list says what the decision would.
    #[tokio::test]
    async fn the_apps_on_a_persons_page_are_those_that_open() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let name = |app: AppId, title: &str| {
            format!("UPDATE apps SET title = '{title}' WHERE id = '{app}'")
        };
        for sql in [name(a.app, "zeta"), name(b.app, "Alpha")] {
            fixture.database.run(sql).await;
        }
        let own = |person| session(person, SignedInBy::Passkey);
        let everyone = [
            &a.admin, &a.member, &a.ended, &a.shared, &b.member, &b.ended,
        ];
        let same = async || {
            let mut lists = Vec::new();
            for (at, member) in (0..).zip(everyone) {
                let person = member.person;
                let start = store.start_session(person, SignedInBy::Passkey, [at; 32], now());
                let session = start.await.unwrap().unwrap();
                let mut opens = Vec::new();
                for (app, title) in [(b.app, "Alpha"), (a.app, "zeta")] {
                    let decision = decide_access(store, person, app, None, session, now());
                    if let Decision::Granted(_) = decision.await.unwrap() {
                        opens.push(title);
                    }
                }
                let home = store.home(&own(person)).await.unwrap();
                let titles: Vec<_> = home.apps.iter().map(|app| app.title.as_str()).collect();
                assert_eq!(titles, opens);
                lists.push(opens.len());
            }
            fixture
                .database
                .run("UPDATE sessions SET cookie_hash = sha256(id::text::bytea)")
                .await;
            lists
        };
        assert_eq!(same().await, [1, 1, 0, 2, 1, 0]);
        let off = format!("UPDATE apps SET disabled_at = now() WHERE id = '{}'", a.app);
        fixture.database.run(off).await;
        assert_eq!(same().await, [0, 0, 0, 1, 1, 0]);
        fixture
            .database
            .run("DELETE FROM access WHERE group_id IS NOT NULL")
            .await;
        assert_eq!(same().await, [0, 0, 0, 0, 0, 0]);

        let home = store.home(&own(fixture.shared)).await.unwrap();
        let places = home.places.iter();
        let places: Vec<_> = places
            .map(|place| (place.id, place.organization.as_str(), place.role))
            .collect();
        let expected = [
            (a.organization, "Organization a", Role::Member),
            (b.organization, "Organization b", Role::Member),
        ];
        assert_eq!(places, expected);
        let home = store.home(&own(a.ended.person)).await.unwrap();
        assert_eq!(home.places, []);
        // With more than one organization there is no single title to show.
        let installation = store.installation().await.unwrap().unwrap();
        assert_eq!(installation.organization, None);
    }

    /// Whoever runs one organization's login could be the one who looks.
    #[tokio::test]
    async fn an_outside_login_shows_nothing_of_other_organizations() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let title = format!("UPDATE apps SET title = 'B''s' WHERE id = '{}'", b.app);
        fixture.database.run(title).await;
        for (by, places, apps) in [
            (SignedInBy::Passkey, 2, 2),
            (SignedInBy::OutsideLogin(a.outside), 1, 1),
            (SignedInBy::OutsideLogin(nobodys_login()), 0, 0),
        ] {
            let home = store.home(&session(fixture.shared, by)).await.unwrap();
            assert_eq!((home.places.len(), home.apps.len()), (places, apps));
            if let SignedInBy::OutsideLogin(_) = by {
                let elsewhere = |place: &HomePlace| place.organization == "Organization b";
                assert!(!home.places.iter().any(elsewhere));
                assert!(!home.apps.iter().any(|app| app.title == "B's"));
            }
        }
    }
}
