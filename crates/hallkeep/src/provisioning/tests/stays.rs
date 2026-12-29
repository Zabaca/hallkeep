//! Somebody can open the app no more here, and still has it through another organization: it is the same account.

use hallkeep_core::provisioning::{Closing as Closes, Part, ProvisioningFailure, YesTo};

use super::leaving::is_open;
use super::yes::one;
use super::*;

const KIM: &str = "shared@example.com";

/// How somebody has the app without this organization.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Through {
    AnotherOrganization,
    /// One that was made for the app.
    ACustomer,
    /// By a group there.
    AGroup,
}

impl World {
    /// The app is open to the other organization as well, where Kim belongs too.
    async fn is_open_elsewhere(&self, through: Through) {
        let Fixture { a, b, .. } = &self.fixture;
        self.fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        if through == Through::ACustomer {
            self.run(&format!(
                "SET session_replication_role = replica; UPDATE app_organizations SET made_for_app = true
                WHERE app_id = '{}' AND served_organization_id = '{}'",
                a.app, b.organization
            ))
            .await;
        }
    }

    async fn has_it_elsewhere(&self, through: Through) {
        let Fixture { a, b, .. } = &self.fixture;
        let (to, id) = if through == Through::AGroup {
            ("group_id", b.group.as_uuid())
        } else {
            ("membership_id", b.shared.membership.as_uuid())
        };
        self.run(&format!(
            "INSERT INTO access (id, organization_id, app_id, {to})
            VALUES (gen_random_uuid(), '{}', '{}', '{id}')",
            b.organization, a.app
        ))
        .await;
    }

    async fn loses_it_elsewhere(&self) {
        let Fixture { a, b, .. } = &self.fixture;
        self.run(&format!(
            "DELETE FROM access WHERE organization_id = '{}' AND app_id = '{}'",
            b.organization, a.app
        ))
        .await;
    }

    async fn kim_leaves(&self, only_the_app: bool) {
        let kim = &self.fixture.a.shared;
        if only_the_app {
            self.leaves(kim).await;
        } else {
            let left = end_membership(self.store(), &self.by, kim.membership);
            left.await.unwrap();
        }
    }

    async fn is_a_day_later(&self) {
        self.run("UPDATE app_accounts SET seen_at = seen_at - interval '25 hours'")
            .await;
    }

    /// What the log says of accounts that stay, and of whom.
    async fn log_of_stays(&self) -> String {
        let log = "SELECT coalesce(string_agg(details::text, ' '), '') FROM audit_log
            WHERE kind = 'account_stays'";
        self.value(log).await
    }
}

async fn kims(peer: &StandIn) -> String {
    let all = peer.all().await;
    let kim = all.iter().find(|one| address(one) == KIM).unwrap();
    kim["id"].as_str().unwrap().to_owned()
}

/// Everybody has their account in the app.
async fn all_have_one(quirks: Quirks, closing: Closes) -> (StandIn, World, String) {
    let peer = StandIn::new(quirks);
    let world = World::new(peer_ways(&quirks)).await;
    world.closing(closing).await;
    world.works(&peer).await;
    let id = kims(&peer).await;
    (peer, world, id)
}

/// Refusal R40. The account is neither turned off nor deleted while its person has the app in any other way, and nobody
/// is asked about it. Nothing tells which way that is. Once they have lost it everywhere, it is closed as it would have
/// been.
#[tokio::test]
async fn an_account_that_somebody_still_uses_stays() {
    for (through, only_the_app, closing, quirks) in [
        (
            Through::AnotherOrganization,
            false,
            Closes::Deactivate,
            STRICT,
        ),
        (Through::ACustomer, false, Closes::Delete, STRICT),
        (Through::AGroup, true, Closes::Delete, KEEPS_NO_ID),
        (Through::ACustomer, true, Closes::Deactivate, LIKE_SLACK),
    ] {
        let what = format!("{through:?} {only_the_app} {closing:?}");
        let (peer, world, id) = all_have_one(quirks, closing).await;
        world.is_open_elsewhere(through).await;
        world.has_it_elsewhere(through).await;
        let (before, writes) = (one(&peer, &id).await, peer.writes());
        world.kim_leaves(only_the_app).await;
        world.hours(&peer).await;
        assert_eq!(peer.writes(), writes, "{what}");
        assert_eq!(one(&peer, &id).await, before, "{what}");
        assert_eq!(world.waits().await, [], "{what}");
        // It is asked again once a day, and not each hour.
        world.looks().await;
        world.does_kind(&peer, "find_accounts").await;
        let queued = "SELECT count(*) FROM jobs WHERE kind = 'close_account' AND done_at IS NULL";
        assert_eq!(world.value(queued).await, "0", "{what}");
        world.is_a_day_later().await;
        world.looks().await;
        world.does_kind(&peer, "find_accounts").await;
        assert_eq!(world.value(queued).await, "1", "{what}");
        world.hours(&peer).await;
        assert_eq!(peer.writes(), writes, "{what}");
        let log = world.log_of_stays().await;
        assert_eq!(log.matches("\"shared\"").count(), 1, "{what} {log}");
        let there = world.fixture.b.organization.as_uuid().to_string();
        assert!(!log.contains(&there), "{log}");

        world.loses_it_elsewhere().await;
        world.is_a_day_later().await;
        world.hours(&peer).await;
        if closing == Closes::Delete {
            assert_eq!(peer.all().await.len(), 2, "{what}");
        } else {
            assert!(!is_open(&peer, &id).await, "{what}");
        }
    }
}

/// Refusal R40. An app that is open to an organization where its person belongs is none that they have, and whoever has it
/// there is nobody else.
#[tokio::test]
async fn an_app_that_is_only_open_to_them_keeps_no_account() {
    let (peer, world, id) = all_have_one(STRICT, Closes::Deactivate).await;
    let (a, b) = (&world.fixture.a, &world.fixture.b);
    world.is_open_elsewhere(Through::AnotherOrganization).await;
    world
        .run(&format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{0}', '{1}', '{2}');
            SET session_replication_role = replica;
            INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{0}', '{1}', '{3}');
            UPDATE memberships SET ended_at = now() WHERE id = '{3}'",
            b.organization, a.app, b.member.membership, b.shared.membership
        ))
        .await;
    world.kim_leaves(false).await;
    world.hours(&peer).await;
    assert!(!is_open(&peer, &id).await);
    assert_eq!(world.log_of_stays().await, "");
}

/// Refusal R40. Somebody gets the app elsewhere while their account is about to be closed, before any of the requests.
#[tokio::test]
async fn whoever_gets_the_app_elsewhere_right_before_keeps_their_account() {
    for closing in [Closes::Deactivate, Closes::Delete] {
        let mut at = 0;
        loop {
            let (peer, world, id) = all_have_one(STRICT, closing).await;
            world.is_open_elsewhere(Through::AnotherOrganization).await;
            world.kim_leaves(true).await;
            world.does_kind(&peer, "find_accounts").await;
            let before = one(&peer, &id).await;
            let has_come = AtomicBool::new(false);
            let way = Way::new(&peer, async |now, method| {
                if now == at && method == Method::Get {
                    world.has_it_elsewhere(Through::AnotherOrganization).await;
                    has_come.store(true, Ordering::Relaxed);
                }
                None
            });
            world.does_kind(&way, "close_account").await;
            if !has_come.load(Ordering::Relaxed) {
                assert!(at > 0);
                break;
            }
            let all = peer.all().await;
            let now = all.into_iter().find(|one| one["id"] == id.as_str());
            assert_eq!(now, Some(before), "{closing:?} {at}");
            at += 1;
        }
    }
}

/// Refusal R40. A preview shows which accounts stay, and no yes to it deletes one: not when it is known as it is read, nor
/// when its person got the app elsewhere after somebody saw that it would be deleted.
#[tokio::test]
async fn no_yes_to_the_whole_deletes_an_account_that_is_still_used() {
    for is_known in [true, false] {
        let (peer, world, id) = all_have_one(STRICT, Closes::Delete).await;
        world.is_open_elsewhere(Through::AnotherOrganization).await;
        if is_known {
            world.has_it_elsewhere(Through::AnotherOrganization).await;
        }
        world
            .run("UPDATE provisioning SET agreed_at = NULL; DELETE FROM jobs")
            .await;
        world.kim_leaves(false).await;
        let preview = world.reads(&peer).await;
        let says = world.says(preview).await;
        let kim = says.iter().find(|(name, _)| name == "shared").unwrap();
        let kind = if is_known { "stays" } else { "delete" };
        assert_eq!(kim.1.as_str(), kind);
        world.agrees(preview, Part::Usual).await;
        let deletes = world.says_yes(preview, Part::Deletions).await;
        assert_eq!(deletes.is_ok(), !is_known);
        if !is_known {
            world.has_it_elsewhere(Through::AnotherOrganization).await;
        }
        let before = one(&peer, &id).await;
        world.works(&peer).await;
        world.hours(&peer).await;
        assert_eq!(one(&peer, &id).await, before);
        assert_eq!(world.asked().await.len(), 0);
        // What somebody said yes to is none any more when it can be done.
        world.loses_it_elsewhere().await;
        world.is_a_day_later().await;
        world.hours(&peer).await;
        let is_there = peer.all().await.iter().any(|one| one["id"] == id.as_str());
        assert_eq!(is_there, !is_known, "{is_known}");
    }
}

/// Kim's account has the address of the admin by now, and Kim has left.
async fn looks_like_the_admins(quirks: Quirks) -> (StandIn, World, String) {
    let (peer, world, id) = all_have_one(quirks, Closes::Deactivate).await;
    let admins = "admin-a@example.com";
    let all = peer.all().await;
    let own = all.iter().find(|one| address(one) == admins).unwrap();
    peer.removes(own["id"].as_str().unwrap());
    let is_the_admins =
        json!({ "userName": admins, "displayName": "admin", "emails": [{ "value": admins }] });
    peer.alter(&id, is_the_admins).await;
    world
        .run(
            "UPDATE app_accounts k SET account_id = NULL, known_as = '{}' FROM memberships m
            WHERE m.id = k.membership_id AND m.name = 'admin'",
        )
        .await;
    world.is_open_elsewhere(Through::AnotherOrganization).await;
    (peer, world, id)
}

/// Refusal R40. Nobody is given the account of somebody who still uses it: not by a yes, and not when they got the app
/// elsewhere after the yes.
#[tokio::test]
async fn an_account_that_is_still_used_is_given_to_nobody() {
    for quirks in [KEEPS_NO_ID, STRICT] {
        for is_known in [true, false] {
            let (peer, world, id) = looks_like_the_admins(quirks).await;
            if is_known {
                world.has_it_elsewhere(Through::AnotherOrganization).await;
            }
            world.kim_leaves(false).await;
            world.wants().await;
            world.hours(&peer).await;
            let asked = world.asked().await;
            let admin = asked.iter().find(|one| one.member.name == "admin");
            let admin = admin.unwrap();
            assert_eq!(admin.answer, Some(YesTo::HandOver));
            assert_eq!(admin.had_by.as_ref().unwrap().name, "shared");
            let said = world.yes_to(&[admin]).await;
            if is_known {
                assert_eq!(said, Err(ProvisioningFailure::StillUsed.into()));
            } else {
                assert_eq!(said, Ok(()));
                world.has_it_elsewhere(Through::AnotherOrganization).await;
            }
            let before = one(&peer, &id).await;
            world.hours(&peer).await;
            assert_eq!(one(&peer, &id).await, before);
            let whose = format!(
                "SELECT string_agg(m.name, ' ') FROM app_accounts k
                JOIN memberships m ON m.id = k.membership_id WHERE k.account_id = '{id}'"
            );
            assert_eq!(world.value(&whose).await, "shared");
        }
    }
}
