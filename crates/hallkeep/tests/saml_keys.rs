//! Keys for SAML through the whole of it: made and sealed, stored, read again and opened (ticket 32b).

#![cfg(test)]

use hallkeep_core::{Acting, OrganizationId, SamlLogins, SamlSigning, SealedSamlKey};
use hallkeep_keys::{KeyRing, OpenError};
use hallkeep_saml_sign_in::{KeyError, metadata, new_key, open};
use hallkeep_store::testing::Fixture;
use time::{Duration, OffsetDateTime};

fn ring() -> KeyRing {
    KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap()
}

/// Refusals R29 and R37. Whoever can write to the database puts one organization's rows in the place of
/// another's, and gets no answer signed with them.
#[tokio::test]
async fn an_organizations_key_signs_for_it_and_opens_in_no_other_row() {
    let fixture = Fixture::create().await;
    let (store, ring, now) = (&fixture.store, ring(), OffsetDateTime::now_utc());
    fixture.database.run("DELETE FROM saml_keys").await;
    let (a, b) = (fixture.a.organization, fixture.b.organization);
    let signing = async |organization: OrganizationId| -> SamlSigning {
        store.saml_signing(organization).await.unwrap().unwrap()
    };
    for organization in [a, b] {
        let by = Acting::operator(organization);
        let new = new_key(&ring, organization, now).unwrap();
        store.begin_saml(&by, &new, now).await.unwrap();
        let next = new_key(&ring, organization, now).unwrap();
        store.add_next_saml_key(&by, &next, now).await.unwrap();

        for key in [new.id, next.id] {
            store.sign_with_saml_key(&by, key, now).await.unwrap();
            let read = signing(organization).await;
            assert_eq!(read.keys.active().id, key);
            // It opens only when id, key and certificate belong together.
            let signer = open(&ring, &read).unwrap();
            assert_eq!(signer.id(), read.keys.id());
            assert!(signer.id().ends_with(&format!("/saml/{organization}")));
            let public = store.saml_keys(&by).await.unwrap().unwrap();
            let written = metadata(&public, &format!("{}/sign-in", public.id())).unwrap();
            assert!(written.contains(&format!("entityID=\"{}\"", signer.id())));
        }
        assert!(!signing(organization).await.keys.ends_soon(now));
        assert!(
            signing(organization)
                .await
                .keys
                .ends_soon(now + Duration::days(5 * 365 - 60))
        );
    }

    // The program itself changes no key, so only somebody with the database can do this.
    let swap = |columns: &str| {
        format!(
            "SET session_replication_role = replica;
            CREATE TABLE public.were AS SELECT * FROM saml_keys;
            UPDATE saml_keys k SET ({columns}) = (SELECT {columns} FROM public.were w
                WHERE w.signs = k.signs AND w.organization_id <> k.organization_id);
            DROP TABLE public.were"
        )
    };
    for columns in [
        "private_key, since",
        "id, private_key",
        "id, private_key, certificate, ends_at",
    ] {
        fixture.database.run(swap(columns)).await;
        for organization in [a, b] {
            let read = signing(organization).await;
            let closed = KeyError::Closed {
                key: read.keys.active().id,
                source: OpenError::Damaged,
            };
            assert_eq!(open(&ring, &read).unwrap_err(), closed, "{columns}");
        }
        fixture.database.run(swap(columns)).await;
        for organization in [a, b] {
            open(&ring, &signing(organization).await).unwrap();
        }
    }
    fixture.database.run(swap("certificate, ends_at")).await;
    let read = signing(a).await;
    assert_eq!(open(&ring, &read).unwrap_err().code(), "saml_key_unfit");

    // Put together in the program, they do not open either.
    let mixed = SamlSigning {
        private_key: SealedSamlKey(signing(b).await.private_key.0),
        ..read
    };
    assert_eq!(open(&ring, &mixed).unwrap_err().code(), "saml_key_closed");
}

/// The key ring was lost, and another one is in its place: the way to go on is another key.
#[tokio::test]
async fn a_key_that_does_not_open_any_more_gives_way_to_another() {
    let fixture = Fixture::create().await;
    let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
    fixture.database.run("DELETE FROM saml_keys").await;
    let organization = fixture.a.organization;
    let by = Acting::operator(organization);
    let lost = new_key(&ring(), organization, now).unwrap();
    store.begin_saml(&by, &lost, now).await.unwrap();
    let ring = ring();
    let read = store.saml_signing(organization).await.unwrap().unwrap();
    let id = read.keys.id().to_owned();
    assert_eq!(open(&ring, &read).unwrap_err().code(), "saml_key_closed");

    let new = new_key(&ring, organization, now).unwrap();
    store.add_next_saml_key(&by, &new, now).await.unwrap();
    store.sign_with_saml_key(&by, new.id, now).await.unwrap();
    store.end_saml_key(&by, lost.id).await.unwrap();
    let read = store.saml_signing(organization).await.unwrap().unwrap();
    // Apps know it by the same id.
    assert_eq!(open(&ring, &read).unwrap().id(), id);
}
