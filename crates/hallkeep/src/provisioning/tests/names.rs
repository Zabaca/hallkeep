//! An app that came from another login server, and goes on hearing the names that it knows people by.

use hallkeep_core::provisioning::{Kind, Part, ShouldBe};
use serde_json::json;

use super::yes::one;
use super::*;

const TELLS: &str =
    "SET session_replication_role = replica; UPDATE app_person_ids SET tells_name = true";

/// Refusal R40. People keep their name in both ways, at sign-in and in their account: in one that was there with their
/// address, in one that says nothing but the name, and in a new one. Written over with the address, the app would find
/// them no more. An app that hears no such name is told the address.
#[tokio::test]
async fn an_app_from_another_login_server_keeps_the_names_that_it_knows() {
    for quirks in [STRICT, KEEPS_NO_ID] {
        for tells in [true, false] {
            let peer = StandIn::new(quirks);
            let world = World::before(&quirks).await;
            if tells {
                world.run(TELLS).await;
            }
            for (name, emails) in [
                (
                    "member there",
                    json!([{ "value": "member-a@example.com", "primary": true }]),
                ),
                ("shared there", json!([])),
            ] {
                let there = json!({ "userName": name, "displayName": "Somebody", "emails": emails, "active": true });
                peer.put_there(there).await;
            }
            let preview = world.reads(&peer).await;
            let says = world.says(preview).await;
            let of = |name: &str| {
                says.iter()
                    .find(|(who, _)| who == name)
                    .map(|(_, kind)| *kind)
            };
            let of_shared = if tells { Kind::Match } else { Kind::Make };
            assert_eq!(
                [of("member"), of("shared"), of("admin")],
                [Some(Kind::Match), Some(of_shared), Some(Kind::Make)],
                "{says:?}"
            );
            world.agrees(preview, Part::Usual).await;
            world.works(&peer).await;
            assert_eq!(world.waits().await, []);
            let there = peer.all().await;
            assert_eq!(there.len(), if tells { 3 } else { 4 }, "{there:?}");
            for who in [
                &world.fixture.a.member,
                &world.fixture.a.shared,
                &world.fixture.a.admin,
            ] {
                let (owner, app) = (world.fixture.a.organization, world.fixture.a.app);
                let is = world.store().to_settle(owner, app, who.membership).await;
                let is = is.unwrap().unwrap();
                // It is read as whatever signs them in to the app reads it.
                let ShouldBe::Have(told) = is.should else {
                    panic!("{:?}", is.should)
                };
                let there = one(&peer, &is.known.id.unwrap()).await;
                assert_eq!(told.name_there.is_some(), tells);
                let address = told.address.unwrap();
                assert_eq!(there["userName"], told.name_there.unwrap_or(address));
            }

            // Also for an app that later says of the account no more than this. What is looked for is the address.
            let known =
                "SELECT array_to_string(known_as, ', ') FROM app_accounts k JOIN memberships m
                ON m.id = k.membership_id WHERE m.name = 'admin' AND k.account_id IS NOT NULL";
            let expected = if tells {
                "admin there, admin-a@example.com"
            } else {
                "admin-a@example.com"
            };
            assert_eq!(world.value(known).await, expected);

            world.leaves(world.robin()).await;
            world.works(&peer).await;
            let (is_open, _) = open(&peer).await;
            assert!(
                !is_open.contains(&"member-a@example.com".to_owned()),
                "{is_open:?}"
            );
            assert_eq!(world.waits().await, []);
        }
    }
}
