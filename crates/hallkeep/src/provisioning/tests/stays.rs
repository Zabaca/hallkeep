//! Somebody can open the app no more here, and still has it through another organization: it is the same account.

use hallkeep_core::provisioning::{
    Closing as Closes, Kind, Part, ProvisioningFailure, ShownLine, YesTo,
};

use super::leaving::is_open;
use super::yes::one;
use super::*;

const OPEN: &str = "SELECT count(*) FROM jobs WHERE kind = 'settle_account' AND done_at IS NULL";

const KIM: &str = "shared@example.com";

/// How somebody has the app without this organization.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Through {
    AnotherOrganization,
    /// One that was made for the app.
    ACustomer,
    /// By a group there.
    AGroup,
    /// By an app of the other organization's own, which is connected at the same place.
    AnotherApp,
}

impl World {
    /// The app was told this address of Kim, who came through the other organization.
    async fn was_told_of_kim(&self, address: &str, since: &str) {
        let (app, kim) = (self.fixture.a.app, &self.fixture.b.shared);
        self.run(&format!(
            "INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address, since)
            VALUES ('{}', '{}', '{}', '{app}', told_address('{app}', '{address}'), {since})",
            self.fixture.b.organization,
            kim.membership,
            kim.person.as_uuid()
        ))
        .await;
    }

    async fn robin_leaves(&self) {
        let robin = self.fixture.a.member.membership;
        let left = end_membership(self.store(), &self.by, robin);
        left.await.unwrap();
    }

    /// The app is open to the other organization as well, where Kim belongs too.
    pub(super) async fn is_open_elsewhere(&self, through: Through) {
        let Fixture { a, b, .. } = &self.fixture;
        if through == Through::AnotherApp {
            self.run(&format!(
                "SET session_replication_role = replica;
                DELETE FROM access WHERE app_id = '{0}';
                INSERT INTO provisioning (organization_id, app_id, address, token, ways, closing, puts_right)
                    SELECT '{2}', '{0}', address, 'sealed', ways, closing, puts_right FROM provisioning
                    WHERE app_id = '{1}'",
                b.app, a.app, b.organization
            ))
            .await;
            return;
        }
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
        let app = if through == Through::AnotherApp {
            b.app
        } else {
            a.app
        };
        self.run(&format!(
            "INSERT INTO access (id, organization_id, app_id, {to})
            VALUES (gen_random_uuid(), '{}', '{app}', '{id}')",
            b.organization
        ))
        .await;
    }

    /// Kim opens the app through the other organization, by which it is told the address that is shown there, if any.
    pub(super) async fn opens_it_elsewhere(&self) {
        self.has_it_elsewhere(Through::AnotherOrganization).await;
        self.is_told_elsewhere().await;
    }

    async fn is_told_elsewhere(&self) {
        let Fixture { a, b, .. } = &self.fixture;
        self.run(&format!(
            "INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address)
            SELECT organization_id, id, person_id, '{0}', told_address('{0}', address_key) FROM memberships m
            WHERE id = '{1}' AND address_said AND EXISTS (SELECT FROM person_emails e
                WHERE e.person_id = m.person_id AND e.address_key = m.address_key AND e.verified_at IS NOT NULL)
            ON CONFLICT DO NOTHING",
            a.app, b.shared.membership
        ))
        .await;
    }

    async fn loses_it_elsewhere(&self) {
        let Fixture { a, b, .. } = &self.fixture;
        self.run(&format!(
            "DELETE FROM access WHERE organization_id = '{}' AND app_id IN ('{}', '{}')",
            b.organization, a.app, b.app
        ))
        .await;
    }

    pub(super) async fn kim_leaves(&self, only_the_app: bool) {
        let kim = &self.fixture.a.shared;
        if only_the_app {
            self.leaves(kim).await;
        } else {
            let left = end_membership(self.store(), &self.by, kim.membership);
            left.await.unwrap();
        }
    }

    pub async fn is_a_day_later(&self) {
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
/// The id of the account that has this address.
async fn has_address(peer: &StandIn, its: &str) -> String {
    let all = peer.all().await;
    let one = all.iter().find(|one| address(one) == its).unwrap();
    one["id"].as_str().unwrap().to_owned()
}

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

/// Refusal R40. An address goes from Kim to Robin, and the app was told it of both. An account that was not made for Robin
/// can be Kim's still, also with our id for Robin in it, so a person is asked before it is turned off, and nobody deletes
/// it. One that was made for Robin is closed as any other.
#[tokio::test]
async fn an_account_that_can_be_an_earlier_persons_is_turned_off_by_a_word_alone() {
    const ROBINS: &str = "member-a@example.com";
    for (quirks, closing, was_made) in [
        (KEEPS_NO_ID, Closes::Deactivate, false),
        (KEEPS_NO_ID, Closes::Delete, false),
        (KEEPS_NO_ID, Closes::Delete, true),
        (STRICT, Closes::Deactivate, false),
        (STRICT, Closes::Delete, false),
        (STRICT, Closes::Delete, true),
    ] {
        let what = format!("{:?} {closing:?} {was_made}", quirks.external_ids);
        let (peer, world, _) = all_have_one(quirks, closing).await;
        let id = has_address(&peer, ROBINS).await;
        world.is_open_elsewhere(Through::AnotherOrganization).await;
        world.has_it_elsewhere(Through::AnotherOrganization).await;
        world.was_told_of_kim(ROBINS, "now()").await;
        if !was_made {
            // It was there before Hallkeep, and was found by the address.
            world
                .run("UPDATE app_accounts SET made_id = NULL, made_at = NULL")
                .await;
        }
        let before = one(&peer, &id).await;
        world.robin_leaves().await;
        let is_there = async || peer.all().await.iter().any(|one| one["id"] == id.as_str());
        for _ in 0..2 {
            world.hours(&peer).await;
            world.is_a_day_later().await;
        }
        if was_made {
            assert_eq!(world.asked().await.len(), 0, "{what}");
            let is_open = is_there().await && is_open(&peer, &id).await;
            assert!(!is_open, "{what}");
            assert_eq!(is_there().await, closing != Closes::Delete, "{what}");
            continue;
        }
        assert_eq!(one(&peer, &id).await, before, "{what}");
        let asked = world.asked().await;
        let [question] = asked.as_slice() else {
            panic!("{what}: {}", asked.len());
        };
        assert_eq!(question.answer, Some(YesTo::TurnOff), "{what}");
        assert!(
            !question.takes_no_yes() && question.used == Some(StillUsed::Unsure),
            "{what}"
        );
        world.yes_to(&[question]).await.unwrap();
        for _ in 0..3 {
            world.hours(&peer).await;
            world.wants().await;
            assert!(is_there().await, "{what}");
            assert!(!is_open(&peer, &id).await, "{what}");
            assert_eq!(world.asked().await.len(), 0, "{what}");
        }
        // Also where it was turned off to be deleted by another yes, before anybody knew.
        let waits = question.waits.as_ref().unwrap();
        let waits = waits.replace("\"is_open\": true", "\"is_open\": false");
        let waits = waits.replace("\"deactivate\"", "\"delete\"");
        assert!(waits.contains("\"is_open\": false") && waits.contains("\"delete\""));
        world
            .run(&format!(
                "UPDATE app_accounts SET waits = '{waits}', waits_since = now() WHERE account_id = '{id}'"
            ))
            .await;
        assert_eq!(world.asked().await.len(), 1, "{what}");
        world.wants().await;
        world.hours(&peer).await;
        assert!(is_there().await, "{what}");
        assert_eq!(world.asked().await.len(), 0, "{what}");
    }
}

/// Refusal R40. An account is made for Robin, and then the address is Kim's for a while and Robin's again. Kim can have come
/// to the account by it, whether the app was told it of Kim then or long before, so it is not closed by itself.
#[tokio::test]
async fn an_address_that_went_there_and_back_leaves_it_open_whose_an_account_is() {
    const ROBINS: &str = "member-a@example.com";
    for (quirks, told, goes_there) in [
        (STRICT, "now()", true),
        (STRICT, "now() - interval '1 year'", true),
        (KEEPS_NO_ID, "now()", true),
        (KEEPS_NO_ID, "now() - interval '1 year'", true),
        (STRICT, "now() - interval '1 year'", false),
        (KEEPS_NO_ID, "now() - interval '1 year'", false),
    ] {
        let what = format!("{:?} {told} {goes_there}", quirks.external_ids);
        let (peer, world, _) = all_have_one(quirks, Closes::Delete).await;
        let id = has_address(&peer, ROBINS).await;
        world.is_open_elsewhere(Through::AnotherOrganization).await;
        world.has_it_elsewhere(Through::AnotherOrganization).await;
        world.was_told_of_kim(ROBINS, told).await;
        if goes_there {
            for at in ["NULL", "clock_timestamp()"] {
                world
                    .run(&format!(
                        "UPDATE person_emails SET verified_at = {at} WHERE address_key = '{ROBINS}'"
                    ))
                    .await;
            }
        }
        world.robin_leaves().await;
        for _ in 0..2 {
            world.hours(&peer).await;
            world.is_a_day_later().await;
        }
        let is_there = peer.all().await.iter().any(|one| one["id"] == id.as_str());
        assert_eq!(is_there, goes_there, "{what}");
        let asked = world.asked().await;
        let asked: Vec<_> = asked.iter().map(|one| one.answer).collect();
        let expected = goes_there.then_some(Some(YesTo::TurnOff));
        assert_eq!(asked, Vec::from_iter(expected), "{what}");
        if goes_there {
            assert!(is_open(&peer, &id).await, "{what}");
        }
    }
}

/// Refusal R40. A preview shows that a person is asked about an account that can be an earlier person's, and not that it is
/// deleted. The yes to all of it does nothing to that one.
#[tokio::test]
async fn a_preview_says_which_account_can_be_an_earlier_persons() {
    const ROBINS: &str = "member-a@example.com";
    for (closing, was_made, is_open_there, expected) in [
        (Closes::Delete, false, true, (Kind::Asks, StillUsed::Unsure)),
        (
            Closes::Deactivate,
            false,
            true,
            (Kind::Asks, StillUsed::Unsure),
        ),
        (Closes::Delete, true, true, (Kind::Delete, StillUsed::No)),
        (Closes::Delete, false, false, (Kind::Fits, StillUsed::No)),
    ] {
        let what = format!("{closing:?} {was_made} {is_open_there}");
        let (peer, world, _) = all_have_one(STRICT, closing).await;
        let id = has_address(&peer, ROBINS).await;
        let robin = world.fixture.a.member.membership;
        world.is_open_elsewhere(Through::AnotherOrganization).await;
        world.has_it_elsewhere(Through::AnotherOrganization).await;
        world.was_told_of_kim(ROBINS, "now()").await;
        if !was_made {
            world
                .run("UPDATE app_accounts SET made_id = NULL, made_at = NULL")
                .await;
        }
        if !is_open_there {
            peer.alter(&id, json!({ "active": false })).await;
        }
        world
            .run("UPDATE provisioning SET agreed_at = NULL; DELETE FROM jobs")
            .await;
        world.robin_leaves().await;
        if !is_open_there {
            // It was turned off to be deleted by a yes, before anybody knew.
            let close = json!({ "account": {
                "id": id, "external_id": robin, "name": null, "user_name": ROBINS, "addresses": [ROBINS], "is_open": false,
            }, "by": "external_id", "strange": [], "how": "delete" });
            let waits = json!({ "step": { "close": close } });
            world
                .run(&format!(
                    "UPDATE app_accounts SET waits = '{waits}', waits_since = now() WHERE account_id = '{id}'"
                ))
                .await;
        }
        let before = one(&peer, &id).await;
        let preview = world.reads(&peer).await;
        let lines = world.lines(preview).await;
        let of_robin = |line: &&ShownLine| line.member.as_ref().is_some_and(|one| one.id == robin);
        let line = lines.iter().find(of_robin).unwrap();
        assert_eq!((line.kind, line.used), expected, "{what}");
        if !was_made {
            let step = line.step.as_deref().unwrap();
            assert!(!step.contains("\"delete\""), "{what} {step}");
            world.agrees(preview, Part::Usual).await;
            world.works(&peer).await;
            assert_eq!(one(&peer, &id).await, before, "{what}");
        }
    }
}

/// An app that never says that it made an account.
struct HadThem<'a>(&'a StandIn);

impl Sends for HadThem<'_> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let mut answer = self.0.send(request).await?;
        if answer.status == 201 {
            answer.status = 200;
        }
        Ok(answer)
    }
}

/// Refusal R40. An app that is asked to make an account can answer with one that it had. That one is not known as made for
/// anybody.
#[tokio::test]
async fn an_account_that_the_app_had_already_is_not_known_as_made() {
    let made = "SELECT concat_ws(' ', count(account_id), count(made_id), count(made_at)) FROM app_accounts";
    for (says_so, known) in [(true, "3 3 3"), (false, "3 0 0")] {
        let peer = StandIn::new(STRICT);
        let world = World::new(peer_ways(&STRICT)).await;
        if says_so {
            world.works(&peer).await;
        } else {
            world.works(&HadThem(&peer)).await;
        }
        assert_eq!(world.value(made).await, known);
    }
}

/// Refusal R40. Kim's account becomes Robin's by a yes to the whole or by one of its own, and has our id for Robin from then
/// on. It can be Kim's all the same: whoever says yes is told so, and it is not closed by itself when Robin leaves.
#[tokio::test]
async fn a_yes_that_gives_somebody_an_account_does_not_prove_that_it_is_theirs() {
    const ROBINS: &str = "member-a@example.com";
    for (quirks, name) in [
        (STRICT, "Kim Park"),
        (STRICT, "member"),
        (KEEPS_NO_ID, "Kim Park"),
        (KEEPS_NO_ID, "member"),
    ] {
        let what = format!("{:?} {name}", quirks.external_ids);
        let peer = StandIn::new(quirks);
        let world = World::before(&quirks).await;
        world.closing(Closes::Delete).await;
        let mut kims = super::yes::there(ROBINS);
        kims["displayName"] = json!(name);
        let kims = peer.put_there(kims).await;
        world.is_open_elsewhere(Through::AnotherOrganization).await;
        world.has_it_elsewhere(Through::AnotherOrganization).await;
        world
            .was_told_of_kim(ROBINS, "now() - interval '1 year'")
            .await;
        let preview = world.reads(&peer).await;
        world.agrees(preview, Part::Usual).await;
        world.works(&peer).await;
        for one in &world.asked().await {
            assert!(
                one.used == Some(StillUsed::Unsure) && !one.takes_no_yes(),
                "{what}"
            );
            world.yes_to(&[one]).await.unwrap();
        }
        world.hours(&peer).await;
        let row = "SELECT concat_ws(' ', account_id, made_id) FROM app_accounts WHERE account_id =";
        assert_eq!(
            world.value(&format!("{row} '{kims}'")).await,
            kims,
            "{what}"
        );
        world.robin_leaves().await;
        for _ in 0..2 {
            world.hours(&peer).await;
            world.is_a_day_later().await;
        }
        assert!(is_open(&peer, &kims).await, "{what}");
        let asked = world.asked().await;
        assert_eq!(asked[0].answer, Some(YesTo::TurnOff), "{what}");
        assert!(asked[0].used == Some(StillUsed::Unsure), "{what}");
    }
}

/// Refusal R40. A yes to deleting an account is none any more once it can be an earlier person's: not when
/// they get the app elsewhere before any of the requests. It is asked about anew.
#[tokio::test]
async fn no_yes_deletes_an_account_that_can_be_an_earlier_persons() {
    const ROBINS: &str = "member-a@example.com";
    let mut at = 0;
    loop {
        let (peer, world, _) = all_have_one(KEEPS_NO_ID, Closes::Delete).await;
        let id = has_address(&peer, ROBINS).await;
        world.is_open_elsewhere(Through::AnotherOrganization).await;
        world.was_told_of_kim(ROBINS, "now()").await;
        world
            .run("UPDATE app_accounts SET made_id = NULL, made_at = NULL")
            .await;
        world
            .run("UPDATE provisioning SET agreed_at = NULL; DELETE FROM jobs")
            .await;
        world.robin_leaves().await;
        let preview = world.reads(&peer).await;
        world.agrees(preview, Part::Usual).await;
        world.says_yes(preview, Part::Deletions).await.unwrap();
        world.does_kind(&peer, "find_accounts").await;
        let before = one(&peer, &id).await;
        let has_come = AtomicBool::new(false);
        let way = Way::new(&peer, async |now, method| {
            let is_first = !has_come.load(Ordering::Relaxed);
            assert!(is_first || method == Method::Get, "{at}: sent after that");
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
        assert_eq!(one(&peer, &id).await, before, "{at}");
        world.hours(&peer).await;
        assert_eq!(one(&peer, &id).await, before, "{at}");
        let asked = world.asked().await;
        assert_eq!(asked[0].answer, Some(YesTo::TurnOff), "{at}");
        at += 1;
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
                assert_eq!(
                    said,
                    Err(ProvisioningFailure::StillUsed(vec![admin.member.id]).into())
                );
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

/// Refusal R40. The same when they get the app elsewhere while the yes is carried out, before any of the requests and
/// where nothing has to be sent at all.
#[tokio::test]
async fn an_account_is_given_to_nobody_when_it_is_used_again_right_before() {
    // The last has nothing but our id of Kim in it, and nothing is known here.
    for (quirks, is_known) in [(KEEPS_NO_ID, true), (STRICT, true), (STRICT, false)] {
        let mut at = 0;
        loop {
            let what = format!("{:?} {is_known} {at}", quirks.external_ids);
            let (peer, world, id) = looks_like_the_admins(quirks).await;
            world.kim_leaves(false).await;
            if !is_known {
                world
                    .run(
                        "UPDATE app_accounts k SET account_id = NULL, known_as = '{}' FROM memberships m
                        WHERE m.id = k.membership_id AND m.name = 'shared'",
                    )
                    .await;
            }
            world.wants().await;
            world.hours(&peer).await;
            let asked = world.asked().await;
            let admin = asked.iter().find(|one| one.member.name == "admin");
            world.yes_to(&[admin.unwrap()]).await.unwrap();
            world.does_kind(&peer, "find_accounts").await;
            let before = one(&peer, &id).await;
            let has_come = AtomicBool::new(false);
            let way = Way::new(&peer, async |now, method| {
                let is_first = !has_come.load(Ordering::Relaxed);
                assert!(is_first || method == Method::Get, "{what}: sent after that");
                if now == at && method == Method::Get {
                    world.has_it_elsewhere(Through::AnotherOrganization).await;
                    has_come.store(true, Ordering::Relaxed);
                }
                None
            });
            world.does_kind(&way, "settle_account").await;
            if !has_come.load(Ordering::Relaxed) {
                assert!(at > 0, "{what}");
                break;
            }
            let given =
                "SELECT count(*) FROM app_accounts k JOIN memberships m ON m.id = k.membership_id
                WHERE m.name = 'admin' AND k.account_id IS NOT NULL";
            if one(&peer, &id).await == before {
                assert_eq!(world.value(given).await, "0", "{what}");
                // The yes is over at once, and comes to no end of its own.
                assert_eq!(world.value(OPEN).await, "0", "{what}");
            } else {
                // It was sent before that, and only read after it.
                assert!(way.asked.load(Ordering::Relaxed) > 0 && at > 1, "{what}");
            }
            at += 1;
        }
    }
}

/// Refusal R40. Somebody was asked about an account that is to be deleted, and says yes when its person has the app again
/// elsewhere.
#[tokio::test]
async fn a_yes_by_name_deletes_no_account_that_is_used_again() {
    let (peer, world, id) = all_have_one(STRICT, Closes::Delete).await;
    world.is_open_elsewhere(Through::AnotherOrganization).await;
    world
        .run("UPDATE provisioning SET agreed_at = NULL; DELETE FROM jobs")
        .await;
    world.kim_leaves(false).await;
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    world.works(&peer).await;
    world.hours(&peer).await;
    let asked = world.asked().await;
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].answer, Some(YesTo::Delete));
    world.has_it_elsewhere(Through::AnotherOrganization).await;
    let said = world.yes_to(&[&asked[0]]).await;
    assert_eq!(
        said,
        Err(ProvisioningFailure::StillUsed(vec![asked[0].member.id]).into())
    );
    let is_there = async || peer.all().await.iter().any(|one| one["id"] == id.as_str());
    world.wants().await;
    world.hours(&peer).await;
    assert!(is_there().await);
    assert_eq!(world.asked().await, []);
    // It is asked about once more when they have lost it.
    world.loses_it_elsewhere().await;
    world.is_a_day_later().await;
    world.hours(&peer).await;
    let asked = world.asked().await;
    assert_eq!(asked.len(), 1);
    world.yes_to(&[&asked[0]]).await.unwrap();
    world.hours(&peer).await;
    assert!(!is_there().await);
}

/// Refusal R40. That an account is somebody's can be known by nothing but a yes that nobody got to before they left. It is
/// still known when it stays, and somebody is asked about it after that.
#[tokio::test]
async fn what_only_a_yes_tells_is_not_forgotten_while_it_stays() {
    let peer = StandIn::new(KEEPS_NO_ID);
    let world = World::before(&KEEPS_NO_ID).await;
    world.is_open_elsewhere(Through::AnotherOrganization).await;
    let id = peer.put_there(super::yes::there(KIM)).await;
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    world.kim_leaves(false).await;
    world.has_it_elsewhere(Through::AnotherOrganization).await;
    world.hours(&peer).await;
    assert!(is_open(&peer, &id).await);
    let about = async || {
        let all = world.asked().await.into_iter();
        all.filter(|one| one.member.name == "shared").count()
    };
    assert_eq!(about().await, 0);
    world.loses_it_elsewhere().await;
    world.is_a_day_later().await;
    world.hours(&peer).await;
    assert!(about().await == 1 || !is_open(&peer, &id).await);
}

/// Refusal R40. The app is away for a day. What is given up of somebody whose account stays is said of nobody else, and
/// each is looked at anew as it is for them.
#[tokio::test]
async fn that_one_account_stays_is_said_of_no_other() {
    let (peer, world, id) = all_have_one(STRICT, Closes::Deactivate).await;
    let robin = &world.fixture.a.member;
    world.is_open_elsewhere(Through::AnotherOrganization).await;
    world.has_it_elsewhere(Through::AnotherOrganization).await;
    world.kim_leaves(false).await;
    world.leaves(robin).await;
    let away = Way::new(&peer, async |_, _| says(503));
    world.does_kind(&away, "find_accounts").await;
    for _ in 0..3 {
        world.later().await;
        world
            .run("UPDATE jobs SET created_at = now() - interval '25 hours'")
            .await;
        world.does_kind(&away, "close_account").await;
    }
    let left = "SELECT count(*) FROM jobs WHERE kind = 'close_account' AND done_at IS NULL";
    assert_eq!(world.value(left).await, "0");
    let sides = "SELECT string_agg(m.name || ' ' || (k.seen ->> 'should'), ', ' ORDER BY m.name)
        FROM app_accounts k JOIN memberships m ON m.id = k.membership_id WHERE m.name <> 'admin'";
    let sides = world.value(sides).await;
    assert!(sides.starts_with("member have_none, "), "{sides}");
    world.later().await;
    world.wants().await;
    world.hours(&peer).await;
    let (open, _) = open(&peer).await;
    assert_eq!(open, ["admin-a@example.com", KIM]);
    assert!(is_open(&peer, &id).await);
    assert_eq!(world.log_of_stays().await.matches("\"shared\"").count(), 1);
}

/// Where nothing is open there is nothing that stays, and nothing is said of it. One that may still come is looked for as
/// soon as they have lost the app everywhere.
#[tokio::test]
async fn only_an_account_that_is_there_or_can_come_stays() {
    for can_come in [false, true] {
        let (peer, world, id) = all_have_one(STRICT, Closes::Deactivate).await;
        world.is_open_elsewhere(Through::AnotherOrganization).await;
        world.has_it_elsewhere(Through::AnotherOrganization).await;
        peer.removes(&id);
        if can_come {
            world
                .run(
                    "UPDATE app_accounts k SET account_id = NULL, unsure_since = now() - interval '11 minutes'
                    FROM memberships m WHERE m.id = k.membership_id AND m.name = 'shared'",
                )
                .await;
        }
        world.kim_leaves(false).await;
        world.hours(&peer).await;
        assert_eq!(world.log_of_stays().await.is_empty(), !can_come);
        if can_come {
            let mut account = super::yes::there(KIM);
            let own = world.fixture.a.shared.membership.as_uuid();
            account["externalId"] = json!(own.to_string());
            let late = peer.put_there(account).await;
            world.loses_it_elsewhere().await;
            world.is_a_day_later().await;
            world.hours(&peer).await;
            assert!(!is_open(&peer, &late).await);
        }
    }
}

/// Refusal R40. The organization through which somebody has the app has ended. It can be brought back, and what was deleted
/// could not, so the account stays, and what is said is the same to the letter. When it is removed for good, the account
/// goes on as it would have.
#[tokio::test]
async fn an_account_stays_until_the_other_organization_is_removed_for_good() {
    let mut said = Vec::new();
    for (through, has_ended) in [
        (Through::AnotherOrganization, false),
        (Through::AnotherOrganization, true),
        (Through::AGroup, true),
    ] {
        let what = format!("{through:?} {has_ended}");
        let (peer, world, id) = all_have_one(STRICT, Closes::Delete).await;
        world.is_open_elsewhere(through).await;
        world.has_it_elsewhere(through).await;
        let there = world.fixture.b.organization;
        if has_ended {
            let ends = format!(
                "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{there}', now())"
            );
            world.run(&ends).await;
        }
        let writes = peer.writes();
        world.kim_leaves(false).await;
        world.hours(&peer).await;
        world.is_a_day_later().await;
        world.hours(&peer).await;
        assert!(is_open(&peer, &id).await, "{what}");
        assert_eq!(peer.writes(), writes, "{what}");
        let says =
            "SELECT string_agg(kind || (details - 'app' - 'member')::text, ' ') FROM audit_log
            WHERE kind = 'account_stays'";
        said.push(world.value(says).await);
        if !has_ended {
            continue;
        }
        world
            .run(
                "SET session_replication_role = replica;
                UPDATE organization_ends SET ended_at = now() - interval '31 days' WHERE taken_back_at IS NULL;
                DELETE FROM offers_taken_back",
            )
            .await;
        assert_eq!(world.store().remove_ended().await.unwrap(), [there]);
        world.is_a_day_later().await;
        world.hours(&peer).await;
        let is_there = peer.all().await.iter().any(|one| one["id"] == id.as_str());
        assert!(!is_there, "{what}");
    }
    assert!(said.iter().all(|one| *one == said[0]), "{said:?}");
}

/// Refusal R40. The account that is known as Robin's has Kim's address by now, and Kim has the app elsewhere. No yes deletes
/// it or writes Robin's address into it, whether Kim belongs here or not, and also when Kim gets the app only after the
/// yes. The question says that somebody still uses it, and names nobody who is not here.
#[tokio::test]
async fn no_yes_takes_an_account_with_the_address_of_somebody_who_still_uses_it() {
    for (robin_leaves, comes_after_the_yes, kim_is_here) in [
        (true, false, true),
        (true, true, true),
        (false, false, true),
        (false, true, true),
        (true, false, false),
        (true, true, false),
        (false, false, false),
        (false, true, false),
    ] {
        let what = format!("{robin_leaves} {comes_after_the_yes} {kim_is_here}");
        let (peer, world, robins) = robins_is_kims(robin_leaves, kim_is_here).await;
        if !comes_after_the_yes {
            world.opens_it_elsewhere().await;
        }
        world.wants().await;
        world.hours(&peer).await;
        let before = one(&peer, &robins).await;
        let robins_question = async || {
            let mut asked = world.asked().await.into_iter();
            asked.find(|one| one.member.name == "member")
        };
        let asked = robins_question().await.unwrap();
        let named: Vec<_> = asked.others.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(
            named,
            if kim_is_here { vec!["shared"] } else { vec![] },
            "{what}"
        );
        assert_eq!(asked.takes_no_yes(), !comes_after_the_yes, "{what}");
        let said = world.yes_to(&[&asked]).await;
        if comes_after_the_yes {
            assert_eq!(said, Ok(()), "{what}");
            world.opens_it_elsewhere().await;
        } else {
            assert_eq!(
                said,
                Err(ProvisioningFailure::StillUsed(vec![asked.member.id]).into()),
                "{what}"
            );
        }
        world.hours(&peer).await;
        assert_eq!(one(&peer, &robins).await, before, "{what}");
        let asked = robins_question().await.unwrap();
        assert!(asked.takes_no_yes(), "{what}");
        // Nobody uses it any more, and the same yes counts.
        world.loses_it_elsewhere().await;
        let asked = robins_question().await.unwrap();
        assert!(!asked.takes_no_yes(), "{what}");
        world.yes_to(&[&asked]).await.unwrap();
        world.hours(&peer).await;
        let after = peer
            .all()
            .await
            .into_iter()
            .find(|one| one["id"] == robins.as_str());
        let address = after.as_ref().map(address);
        assert_eq!(
            address,
            (!robin_leaves).then(|| "member-a@example.com".to_owned()),
            "{what}"
        );
    }
}

/// Robin's account has nothing of Robin in it but our id, and is Kim's by its address. Kim has had no app here.
async fn robins_is_kims(robin_leaves: bool, kim_is_here: bool) -> (StandIn, World, String) {
    let peer = StandIn::new(STRICT);
    let world = World::new(peer_ways(&STRICT)).await;
    world.closing(Closes::Delete).await;
    world.leaves(&world.fixture.a.shared).await;
    world
        .run("DELETE FROM jobs WHERE kind <> 'find_accounts'; DELETE FROM app_accounts")
        .await;
    world.hours(&peer).await;
    let robins = id_of(&peer, "member-a@example.com").await;
    world.is_open_elsewhere(Through::AnotherOrganization).await;
    if !kim_is_here {
        world.kim_leaves(false).await;
    }
    let to = json!({ "userName": KIM, "displayName": "shared", "emails": [{ "value": KIM }] });
    peer.alter(&robins, to).await;
    if robin_leaves {
        world.leaves(world.robin()).await;
    }
    (peer, world, robins)
}

/// Refusal R40. Kim's address was once said to be in Robin's account as well, so nobody would be asked. The account is
/// neither deleted nor turned off by itself while Kim uses it, also when Kim gets the app right before the request.
#[tokio::test]
async fn an_account_with_the_address_of_somebody_who_uses_it_is_not_closed_unasked() {
    for (closing, comes_at) in [
        (Closes::Delete, None),
        (Closes::Delete, Some(0)),
        (Closes::Delete, Some(1)),
        (Closes::Delete, Some(2)),
        (Closes::Delete, Some(3)),
        (Closes::Deactivate, None),
        (Closes::Deactivate, Some(0)),
        (Closes::Deactivate, Some(1)),
        (Closes::Deactivate, Some(2)),
        (Closes::Deactivate, Some(3)),
    ] {
        let what = format!("{closing:?} {comes_at:?}");
        let (peer, world, robins) = robins_is_kims(true, false).await;
        world.closing(closing).await;
        world
            .run(&format!(
                "UPDATE app_accounts SET known_as = known_as || ARRAY['{KIM}'] WHERE account_id = '{robins}'"
            ))
            .await;
        if comes_at.is_none() {
            world.opens_it_elsewhere().await;
        }
        world.looks().await;
        world.does_kind(&peer, "find_accounts").await;
        let before = one(&peer, &robins).await;
        let has_come = AtomicBool::new(comes_at.is_none());
        let way = Way::new(&peer, async |now, method| {
            assert_eq!(method, Method::Get, "{what}");
            if Some(now) == comes_at && !has_come.swap(true, Ordering::Relaxed) {
                world.opens_it_elsewhere().await;
            }
            None
        });
        world.does_kind(&way, "close_account").await;
        assert!(has_come.load(Ordering::Relaxed), "{what}");
        assert_eq!(one(&peer, &robins).await, before, "{what}");
        let asked = world.asked().await;
        assert_eq!(asked.len(), 1, "{what}");
        assert!(asked[0].takes_no_yes(), "{what}");
        assert_eq!(
            world.yes_to(&[&asked[0]]).await,
            Err(ProvisioningFailure::StillUsed(vec![asked[0].member.id]).into()),
            "{what}"
        );
        let preview = world.reads(&peer).await;
        let of_whom = |line: &&ShownLine| line.member.as_ref() == Some(&asked[0].member);
        let lines = world.lines(preview).await;
        let line = lines.iter().find(of_whom).unwrap();
        assert_eq!(
            (line.kind, line.used),
            (Kind::Asks, StillUsed::Yes),
            "{what}"
        );
        world.loses_it_elsewhere().await;
        world.yes_to(&[&asked[0]]).await.unwrap();
        world.hours(&peer).await;
        let all = peer.all().await;
        let left = all.iter().find(|one| one["id"] == robins.as_str());
        assert!(left.is_none_or(|one| one["active"] == false), "{what}");
    }
}

/// Refusal R40. The app is connected anew while an account stays, or after somebody left. Whose it was is known by its number
/// alone, and it is not forgotten: it is in the preview, stays for as long as before, and is then closed, or asked about
/// where nothing in it says whose it is.
#[tokio::test]
async fn whose_account_stays_is_looked_after_when_the_app_is_connected_anew() {
    for (quirks, closing) in [
        (KEEPS_NO_ID, Closes::Deactivate),
        (KEEPS_NO_ID, Closes::Delete),
        (STRICT, Closes::Deactivate),
        (STRICT, Closes::Delete),
    ] {
        for is_used in [true, false] {
            let what = format!("{:?} {closing:?} {is_used}", quirks.external_ids);
            let (peer, world, id) = all_have_one(quirks, closing).await;
            world.is_open_elsewhere(Through::AnotherOrganization).await;
            world.has_it_elsewhere(Through::AnotherOrganization).await;
            world.kim_leaves(false).await;
            world.hours(&peer).await;
            let app = Ref::Id(world.fixture.a.app);
            let gone = world
                .store()
                .remove_provisioning(&world.by, &app, None)
                .await;
            gone.unwrap();
            world
                .connect(ConnectionChange {
                    address: Some(peer.address()),
                    ways: Some(peer_ways(&quirks)),
                    closing: Some(closing),
                    ..world.token()
                })
                .await;
            if !is_used {
                world.loses_it_elsewhere().await;
            }
            let preview = world.reads(&peer).await;
            let kims = world.says(preview).await.into_iter();
            let kims: Vec<_> = kims.filter(|(name, _)| name == "shared").collect();
            assert_eq!(kims.len(), 1, "{what}");
            assert_eq!(kims[0].1 == Kind::Stays, is_used, "{what} {kims:?}");
            assert!(is_used || kims[0].1.is_of_an_open_one(), "{what} {kims:?}");
            world.agrees(preview, Part::Usual).await;
            world.hours(&peer).await;
            if is_used {
                assert!(is_open(&peer, &id).await, "{what}");
                assert_eq!(world.asked().await, [], "{what}");
                world.loses_it_elsewhere().await;
                world.is_a_day_later().await;
                world.hours(&peer).await;
            }
            let there = peer
                .all()
                .await
                .into_iter()
                .find(|one| one["id"] == id.as_str());
            let is_open = there.is_some_and(|one| one["active"] == true);
            let asked = world.asked().await;
            let is_asked = asked.iter().any(|one| one.member.name == "shared");
            assert_eq!(is_open, is_asked, "{what}");
            // Nothing says any more that the address in it is theirs, so it is not deleted without a word.
            let is_unsure =
                quirks.external_ids == ExternalIds::NotKept || closing == Closes::Delete;
            assert_eq!(is_asked, is_unsure, "{what}");
            for one in asked.iter().filter(|one| one.member.name == "shared") {
                assert!(!one.takes_no_yes(), "{what}");
                if one.answer.is_some() {
                    world.yes_to(&[one]).await.unwrap();
                } else {
                    // Nothing in it says whose it is, so it is closed in the app.
                    assert_eq!(quirks.external_ids, ExternalIds::NotKept, "{what}");
                    peer.alter(&id, json!({ "active": false })).await;
                    world.wants().await;
                }
            }
            world.hours(&peer).await;
            let there = peer
                .all()
                .await
                .into_iter()
                .find(|one| one["id"] == id.as_str());
            assert!(there.is_none_or(|one| one["active"] == false), "{what}");
            assert_eq!(world.asked().await, [], "{what}");
        }
    }
}

/// Refusal R40. Of several who are answered at once, whose account stays is said, and nobody's is agreed to. The others get
/// their yes without it.
#[tokio::test]
async fn a_yes_to_several_says_whose_account_stays() {
    let (peer, world, id) = all_have_one(STRICT, Closes::Delete).await;
    let robins = id_of(&peer, "member-a@example.com").await;
    world.is_open_elsewhere(Through::AnotherOrganization).await;
    world
        .run("UPDATE provisioning SET agreed_at = NULL; DELETE FROM jobs")
        .await;
    world.kim_leaves(false).await;
    world.leaves(world.robin()).await;
    let preview = world.reads(&peer).await;
    world.agrees(preview, Part::Usual).await;
    world.works(&peer).await;
    world.hours(&peer).await;
    let asked = world.asked().await;
    let of = |name: &str| asked.iter().find(|one| one.member.name == name).unwrap();
    let (kim, robin) = (of("shared"), of("member"));
    world.has_it_elsewhere(Through::AnotherOrganization).await;
    for all in [[kim, robin], [robin, kim]] {
        let stays = ProvisioningFailure::StillUsed(vec![kim.member.id]);
        assert_eq!(world.yes_to(&all).await, Err(stays.into()));
    }
    world.yes_to(&[robin]).await.unwrap();
    world.hours(&peer).await;
    let all = peer.all().await;
    assert!(all.iter().any(|one| one["id"] == id.as_str()));
    assert!(!all.iter().any(|one| one["id"] == robins.as_str()));
}

/// Refusal R40. Whoever manages the app writes an address into the account of somebody who has left, and asks. The answer is
/// the same for each, whoever has the address and whatever they have elsewhere, but for one that the app was told
/// already, or has from a customer of its own.
#[tokio::test]
async fn nobody_learns_from_an_account_who_has_the_app_elsewhere() {
    const PRIVATE: &str = "private@example.com";
    let none = Through::AnotherOrganization;
    for (what, address, is_shown, through, opens, is_told) in [
        (
            "nobody's",
            "nobody@example.com",
            true,
            Some(none),
            true,
            false,
        ),
        ("only typed", PRIVATE, false, Some(none), true, false),
        ("without the app", PRIVATE, true, None, false, false),
        ("not known there", PRIVATE, true, Some(none), true, false),
        ("never opened", KIM, true, Some(none), false, false),
        ("not said to be theirs", KIM, true, Some(none), true, false),
        ("opened", KIM, true, Some(none), true, true),
        (
            "opened, and it has ended",
            KIM,
            true,
            Some(none),
            true,
            true,
        ),
        (
            "never opened, and it has ended",
            KIM,
            true,
            Some(none),
            false,
            false,
        ),
        (
            "of a customer",
            KIM,
            true,
            Some(Through::ACustomer),
            false,
            true,
        ),
    ] {
        let peer = StandIn::new(STRICT);
        let world = World::new(peer_ways(&STRICT)).await;
        world.closing(Closes::Delete).await;
        world.hours(&peer).await;
        let robins = id_of(&peer, "member-a@example.com").await;
        world.is_open_elsewhere(through.unwrap_or(none)).await;
        world.kim_leaves(false).await;
        let kim = world.fixture.b.shared.person.as_uuid();
        world
            .run(&format!(
                "INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES (gen_random_uuid(), '{kim}', '{PRIVATE}', {})",
                if is_shown { "now()" } else { "NULL" }
            ))
            .await;
        if what == "not said to be theirs" {
            let sql = "SET session_replication_role = replica; UPDATE memberships SET address_said = false WHERE id =";
            let kim = world.fixture.b.shared.membership;
            world.run(&format!("{sql} '{kim}'")).await;
        }
        match through {
            Some(_) if opens => world.opens_it_elsewhere().await,
            Some(through) => world.has_it_elsewhere(through).await,
            None => {}
        }
        if what.ends_with("it has ended") {
            let there = world.fixture.b.organization;
            let sql = "INSERT INTO organization_ends (organization_id, ended_at) VALUES";
            world.run(&format!("{sql} ('{there}', now())")).await;
        }
        let to =
            json!({ "userName": address, "displayName": "x", "emails": [{ "value": address }] });
        peer.alter(&robins, to).await;
        world.leaves(world.robin()).await;
        world.hours(&peer).await;
        let asked = world.asked().await;
        let asked = asked
            .iter()
            .find(|one| one.member.name == "member")
            .unwrap();
        assert_eq!(asked.takes_no_yes(), is_told, "{what}");
        assert_eq!(asked.others, [], "{what}");
        let said = world.yes_to(&[asked]).await;
        assert_eq!(said.is_err(), is_told, "{what} {said:?}");
        world.hours(&peer).await;
        let is_there = peer
            .all()
            .await
            .iter()
            .any(|one| one["id"] == robins.as_str());
        assert_eq!(is_there, is_told, "{what}");
    }
}

/// Refusal R40. The app keeps no id of ours, and the account of somebody who has left has the address of somebody else by
/// now. It can only be closed by hand, and whoever is asked to do that reads that it is still used.
#[tokio::test]
async fn what_is_closed_by_hand_says_that_somebody_still_uses_it() {
    for is_told in [true, false] {
        let peer = StandIn::new(KEEPS_NO_ID);
        let world = World::new(peer_ways(&KEEPS_NO_ID)).await;
        world.closing(Closes::Delete).await;
        world.is_open_elsewhere(Through::AnotherOrganization).await;
        world.leaves(&world.fixture.a.shared).await;
        // Kim never had an account by this organization.
        world
            .run("DELETE FROM jobs WHERE kind <> 'find_accounts'; DELETE FROM app_accounts")
            .await;
        world.hours(&peer).await;
        let robins = id_of(&peer, "member-a@example.com").await;
        if is_told {
            world.opens_it_elsewhere().await;
        } else {
            world.has_it_elsewhere(Through::AnotherOrganization).await;
        }
        let to = json!({ "userName": KIM, "displayName": "shared", "emails": [{ "value": KIM }] });
        peer.alter(&robins, to).await;
        world.leaves(world.robin()).await;
        world.hours(&peer).await;
        let asked = world.asked().await;
        let [asked] = &asked[..] else {
            panic!("{asked:?}")
        };
        assert_eq!((asked.answer, asked.others.len()), (None, 0));
        assert_eq!(asked.takes_no_yes(), is_told);
        assert!(
            peer.all()
                .await
                .iter()
                .any(|one| one["id"] == robins.as_str())
        );
    }
}

/// Refusal R40. The app goes by the address that it was told, whatever is shown since and however long ago it was. One that
/// it was not told counts from when it is.
#[tokio::test]
async fn what_an_app_was_told_outlasts_what_is_shown_and_the_log() {
    const LATER: &str = "later@example.com";
    let shows_later = "INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), person_id, 'later@example.com', now() FROM memberships WHERE id = '{kim}';
        UPDATE memberships SET address = 'later@example.com', address_said = true WHERE id = '{kim}'";
    let is_gone = "DELETE FROM last_opened; DELETE FROM admissions; DELETE FROM audit_log";
    for (what, address, since, opens_again, is_used) in [
        ("shows another one since", KIM, shows_later, false, true),
        ("a later one", LATER, shows_later, false, false),
        ("a later one, told by now", LATER, shows_later, true, true),
        (
            "the log is gone, and it was off and on",
            KIM,
            is_gone,
            false,
            true,
        ),
        (
            "has lost it",
            KIM,
            "DELETE FROM access WHERE membership_id = '{kim}'",
            false,
            false,
        ),
    ] {
        let peer = StandIn::new(STRICT);
        let world = World::new(peer_ways(&STRICT)).await;
        world.closing(Closes::Delete).await;
        world.hours(&peer).await;
        let robins = id_of(&peer, "member-a@example.com").await;
        world.is_open_elsewhere(Through::AnotherOrganization).await;
        world.kim_leaves(false).await;
        world.opens_it_elsewhere().await;
        let kim = world.fixture.b.shared.membership.to_string();
        let since = since.replace("{kim}", &kim);
        world
            .run(&format!("SET session_replication_role = replica; {since}"))
            .await;
        if opens_again {
            world.is_told_elsewhere().await;
        }
        let to =
            json!({ "userName": address, "displayName": "x", "emails": [{ "value": address }] });
        peer.alter(&robins, to).await;
        world.leaves(world.robin()).await;
        world.hours(&peer).await;
        let asked = world.asked().await;
        let asked = asked
            .iter()
            .find(|one| one.member.name == "member")
            .unwrap();
        assert_eq!(asked.takes_no_yes(), is_used, "{what}");
        assert_eq!(world.yes_to(&[asked]).await.is_err(), is_used, "{what}");
        world.hours(&peer).await;
        let is_there = peer
            .all()
            .await
            .iter()
            .any(|one| one["id"] == robins.as_str());
        assert_eq!(is_there, is_used, "{what}");
    }
}

impl World {
    /// Another organization has an app of its own at the same place, by which Kim has an account there too, with this id.
    async fn has_the_same_place(&self, id: &str) {
        self.is_open_elsewhere(Through::AnotherApp).await;
        self.has_it_elsewhere(Through::AnotherApp).await;
        let b = &self.fixture.b;
        self.run(&format!(
            "SET session_replication_role = replica;
            UPDATE provisioning SET agreed_at = now();
            INSERT INTO app_accounts (organization_id, app_id, membership_id, account_id, known_as)
                VALUES ('{}', '{}', '{}', '{id}', ARRAY['{KIM}'])",
            b.organization, b.app, b.shared.membership
        ))
        .await;
    }
}

/// Refusal R40. An app can have one address for all its customers, and then the token says whose accounts are meant. Whether
/// somebody outside the organization uses the same ones is not looked for, so what another one is connected to changes
/// nothing. Of whoever loses the app a person is asked, who can have the account turned off, and nobody deletes it.
/// Once somebody has said that the workspace is the organization's alone, it is closed as the app closes accounts, but one
/// that was turned off by a yes before that is not deleted.
#[tokio::test]
async fn whoever_loses_an_app_is_asked_about_until_it_is_said_whose_the_workspace_is() {
    for (closing, quirks) in [(Closes::Deactivate, KEEPS_NO_ID), (Closes::Delete, STRICT)] {
        for (is_there_too, is_agreed_first) in [(false, true), (true, true), (true, false)] {
            let what = format!("{closing:?} {is_there_too} {is_agreed_first}");
            let (peer, world, id) = all_have_one(quirks, closing).await;
            world.said_whose(false).await;
            if is_there_too {
                world.has_the_same_place(&id).await;
            }
            let writes = peer.writes();
            world.kim_leaves(false).await;
            for _ in 0..2 {
                world.hours(&peer).await;
                world.is_a_day_later().await;
                world.is_night(&peer).await;
            }
            assert_eq!(peer.writes(), writes, "{what}");
            assert!(is_open(&peer, &id).await, "{what}");
            assert!(!world.log_of_stays().await.contains("shared"), "{what}");
            let asked = world.asked().await;
            assert_eq!(asked.len(), 1, "{what}");
            assert_eq!(asked[0].used, Some(StillUsed::Perhaps), "{what}");
            assert_eq!(asked[0].answer, Some(YesTo::TurnOff), "{what}");
            let preview = world.reads(&peer).await;
            let lines = world.lines(preview).await;
            let of_kim = |line: &&ShownLine| line.member.as_ref() == Some(&asked[0].member);
            let line = lines.iter().find(of_kim).unwrap();
            let is = (line.kind, line.used);
            assert_eq!(is, (Kind::Asks, StillUsed::Perhaps), "{what}");

            if is_agreed_first {
                world.yes_to(&[&asked[0]]).await.unwrap();
                world.hours(&peer).await;
                assert!(!is_open(&peer, &id).await, "{what}");
            }
            let app = world.app();
            let closes = Some(u32::from(!is_agreed_first));
            let said = world
                .store()
                .say_whose_workspace(&world.by, &app, None, closes);
            said.await.unwrap();
            world.hours(&peer).await;
            assert_eq!(world.waits().await, [], "{what}");
            for _ in 0..2 {
                world.is_a_day_later().await;
                world.is_night(&peer).await;
            }
            let is_there = peer.all().await.iter().any(|one| one["id"] == id.as_str());
            assert_eq!(
                is_there,
                is_agreed_first || closing == Closes::Deactivate,
                "{what}"
            );
            assert!(!is_there || !is_open(&peer, &id).await, "{what}");
            assert_eq!(world.waits().await, [], "{what}");
        }
    }
}

/// Refusal R40. Somebody has said yes to turning an account off, and the app refuses that, or is away for a day, or somebody
/// turns the account on again there. Whenever it is said that the workspace is the organization's alone, that is no yes to
/// deleting this one: a person is asked about that, and only their yes does it.
#[tokio::test]
async fn a_yes_to_turning_off_deletes_nothing_when_the_app_did_not_do_it() {
    let refused = async |peer: &StandIn, world: &World, _: &str| {
        let refuses = Way::new(peer, async |_, method| {
            (!matches!(method, Method::Get)).then(|| says(400).unwrap())
        });
        world.hours(&refuses).await;
    };
    let away = async |peer: &StandIn, world: &World, _: &str| {
        let away = Way::new(peer, async |_, _| says(503));
        world.looks().await;
        world.does_kind(&away, "find_accounts").await;
        world.later().await;
        world
            .run("UPDATE jobs SET created_at = now() - interval '25 hours'")
            .await;
        world.does_kind(&away, "close_account").await;
        world.later().await;
    };
    for quirks in [STRICT, KEEPS_NO_ID] {
        for is_said_first in [false, true] {
            for what in ["refused", "away", "changed", "on again"] {
                let which = format!("{:?} {is_said_first} {what}", quirks.external_ids);
                let (peer, world, id) = all_have_one(quirks, Closes::Delete).await;
                world.said_whose(false).await;
                world.kim_leaves(false).await;
                world.hours(&peer).await;
                let asked = world.asked().await;
                world.yes_to(&[&asked[0]]).await.unwrap();
                let app = world.app();
                // It counts nobody whose account is not deleted by it.
                let is_own = async || {
                    let said = world
                        .store()
                        .say_whose_workspace(&world.by, &app, None, Some(0));
                    said.await.unwrap();
                };
                if is_said_first {
                    is_own().await;
                }
                match what {
                    "refused" => refused(&peer, &world, &id).await,
                    "away" => away(&peer, &world, &id).await,
                    // Then it is another question than the one that somebody had said yes to.
                    "changed" => {
                        refused(&peer, &world, &id).await;
                        peer.alter(&id, json!({ "displayName": "Kim of the office" }))
                            .await;
                        world.is_a_day_later().await;
                        world.is_night(&peer).await;
                    }
                    _ => {
                        world.hours(&peer).await;
                        assert!(!is_open(&peer, &id).await, "{which}");
                        peer.alter(&id, json!({ "active": true })).await;
                    }
                }
                assert!(is_open(&peer, &id).await, "{which}");
                if !is_said_first {
                    is_own().await;
                }
                // Nor does a preview say that it is deleted by itself.
                let shown = world.reads(&peer).await;
                let lines = world.lines(shown).await;
                let kinds: Vec<_> = lines.iter().map(|line| line.kind).collect();
                assert!(kinds.contains(&Kind::Delete), "{which} {kinds:?}");
                assert!(!kinds.contains(&Kind::DeleteAtOnce), "{which}");
                for _ in 0..2 {
                    world.wants().await;
                    world.hours(&peer).await;
                    world.is_a_day_later().await;
                    world.is_night(&peer).await;
                }
                let is_there = async || {
                    let all = peer.all().await;
                    all.iter().any(|one| one["id"] == id.as_str())
                };
                assert!(is_there().await, "{which}");
                let asked = world.asked().await;
                assert_eq!(asked.len(), 1, "{which}");
                assert_eq!(asked[0].answer, Some(YesTo::Delete), "{which}");
                world.yes_to(&[&asked[0]]).await.unwrap();
                world.hours(&peer).await;
                assert!(!is_there().await, "{which}");
            }
        }
    }
}

/// Refusal R40. Somebody has said yes to turning an account off, and before that is done it is said that the workspace is the
/// organization's alone, in an app that deletes. The yes is carried out, and what was agreed to is all that is done.
#[tokio::test]
async fn a_yes_to_turning_off_deletes_nothing_once_it_is_said_whose_the_workspace_is() {
    let (peer, world, id) = all_have_one(STRICT, Closes::Delete).await;
    world.said_whose(false).await;
    world.kim_leaves(false).await;
    world.hours(&peer).await;
    let asked = world.asked().await;
    world.yes_to(&[&asked[0]]).await.unwrap();
    let app = world.app();
    let said = world
        .store()
        .say_whose_workspace(&world.by, &app, None, Some(0));
    said.await.unwrap();
    for _ in 0..2 {
        world.hours(&peer).await;
        world.is_a_day_later().await;
        world.is_night(&peer).await;
    }
    let all = peer.all().await;
    assert!(all.iter().any(|one| one["id"] == id.as_str()));
    assert!(!is_open(&peer, &id).await);
    assert_eq!(world.waits().await, []);
}

impl World {
    /// The app is taken off and connected again at this place, and somebody says yes to what usually is done.
    async fn is_connected_anew(&self, peer: &StandIn, quirks: Quirks) {
        let app = self.app();
        let removed = self.store().remove_provisioning(&self.by, &app, None);
        removed.await.unwrap();
        self.connect(ConnectionChange {
            address: Some(peer.address()),
            ways: Some(peer_ways(&quirks)),
            closing: Some(Closes::Delete),
            ..self.token()
        })
        .await;
        let preview = self.reads(peer).await;
        self.agrees(preview, Part::Usual).await;
        self.hours(peer).await;
    }

    pub async fn is_night(&self, peer: &StandIn) {
        self.run("UPDATE jobs SET next_at = now() WHERE key LIKE '% each night'")
            .await;
        self.does_kind(peer, "read_accounts").await;
        self.works(peer).await;
        self.hours(peer).await;
    }
}

/// Refusal R40. Where no yes closes an account, somebody does it in the app. The night after they are asked no more, and
/// until then they are.
#[tokio::test]
async fn a_question_ends_once_it_was_closed_in_the_app() {
    for is_removed in [false, true] {
        let (peer, world, id) = all_have_one(KEEPS_NO_ID, Closes::Delete).await;
        world.kim_leaves(false).await;
        world
            .run("DELETE FROM jobs WHERE kind = 'close_account'")
            .await;
        world.is_connected_anew(&peer, KEEPS_NO_ID).await;
        for _ in 0..2 {
            let asked = world.asked().await;
            assert_eq!(asked.len(), 1);
            assert_eq!(asked[0].answer, None);
            world.is_night(&peer).await;
        }
        assert_eq!(world.asked().await.len(), 1, "it is still open");
        assert!(is_open(&peer, &id).await);
        if is_removed {
            peer.removes(&id);
        } else {
            peer.alter(&id, json!({ "active": false })).await;
        }
        world.is_night(&peer).await;
        assert_eq!(world.asked().await, [], "{is_removed}");
    }
}

/// Refusal R40. Whoever left had an account that is by now that of somebody who works here. While they are asked whether it is
/// theirs, no yes to the other question deletes it.
#[tokio::test]
async fn an_account_that_somebody_here_is_asked_about_is_deleted_by_no_yes() {
    let (peer, world, _) = all_have_one(STRICT, Closes::Delete).await;
    let robins = id_of(&peer, "member-a@example.com").await;
    let admins = "admin-a@example.com";
    peer.removes(&id_of(&peer, admins).await);
    let to = json!({ "userName": admins, "displayName": "admin", "emails": [{ "value": admins }] });
    peer.alter(&robins, to).await;
    world.leaves(world.robin()).await;
    world.run("DELETE FROM jobs").await;
    world.is_connected_anew(&peer, STRICT).await;
    let asked = world.asked().await;
    let of = |name: &str| asked.iter().find(|one| one.member.name == name).unwrap();
    assert_eq!(of("admin").answer, Some(YesTo::HandOver));
    assert_eq!(of("member").answer, None);
    let old = ProvisioningFailure::QuestionOld;
    assert_eq!(world.yes_to(&[of("member")]).await, Err(old.into()));
    world.yes_to(&[of("admin")]).await.unwrap();
    world.hours(&peer).await;
    assert!(is_open(&peer, &robins).await);
    assert_eq!(world.asked().await, []);
}

/// Refusal R40. At another place the same number is a stranger's account. Whoever left is asked about, and no yes turns it off
/// or deletes it, however often it is looked at.
#[tokio::test]
async fn at_another_place_no_yes_closes_a_strangers_account() {
    for quirks in [STRICT, KEEPS_NO_ID] {
        let (peer, world, id) = all_have_one(quirks, Closes::Delete).await;
        world.kim_leaves(false).await;
        world
            .run("DELETE FROM jobs WHERE kind = 'close_account'")
            .await;
        let there = StandIn::new(quirks);
        let strangers = there
            .put_there(super::yes::there("stranger@example.com"))
            .await;
        there.alter(&strangers, json!({ "id": id })).await;
        world.is_connected_anew(&there, quirks).await;
        drop(peer);
        let before = one(&there, &id).await;
        for _ in 0..3 {
            let asked = world.asked().await;
            let kim = asked
                .iter()
                .find(|one| one.member.name == "shared")
                .unwrap();
            assert_eq!(kim.answer, None);
            let old = ProvisioningFailure::QuestionOld;
            assert_eq!(world.yes_to(&[kim]).await, Err(old.into()));
            world.is_night(&there).await;
        }
        assert_eq!(one(&there, &id).await, before);
        // And a preview does not say that a yes would.
        let preview = world.reads(&there).await;
        let lines = world.lines(preview).await;
        let of_kim =
            |line: &&ShownLine| line.member.as_ref().is_some_and(|one| one.name == "shared");
        let step = lines.iter().find(of_kim).unwrap().step.clone().unwrap();
        assert!(step.contains("no_longer_fits"), "{step}");
    }
}

/// The same place once more, where the account still shows the address that the organization has for them: a yes counts.
#[tokio::test]
async fn connected_anew_at_the_same_place_a_yes_closes_their_account() {
    let (peer, world, id) = all_have_one(STRICT, Closes::Delete).await;
    peer.alter(&id, json!({ "externalId": null })).await;
    world.kim_leaves(false).await;
    world
        .run("DELETE FROM jobs WHERE kind = 'close_account'")
        .await;
    world.is_connected_anew(&peer, STRICT).await;
    let asked = world.asked().await;
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].answer, Some(YesTo::Delete));
    world.yes_to(&[&asked[0]]).await.unwrap();
    world.hours(&peer).await;
    assert!(!peer.all().await.iter().any(|one| one["id"] == id.as_str()));
}

/// Refusal R40. What a person is asked about in a preview already says too that somebody still uses the account, whether a yes
/// could close it or it is closed by hand in the app, and whether it would be turned off or deleted.
#[tokio::test]
async fn a_line_that_asks_already_says_that_somebody_uses_the_account() {
    for closing in [Closes::Deactivate, Closes::Delete] {
        for keeps_our_id in [true, false] {
            for is_used in [true, false] {
                let what = format!("{closing:?} {keeps_our_id} {is_used}");
                let (peer, world, robins) = robins_is_kims(true, false).await;
                world.closing(closing).await;
                if !keeps_our_id {
                    // Then it says of nothing that it is Robin's.
                    let not_kept = Ways {
                        external_ids: ExternalIds::NotKept,
                        ..peer_ways(&STRICT)
                    };
                    world
                        .connect(ConnectionChange {
                            ways: Some(not_kept),
                            ..ConnectionChange::default()
                        })
                        .await;
                    world.run("UPDATE provisioning SET agreed_at = now()").await;
                    peer.alter(&robins, json!({ "externalId": null })).await;
                }
                if is_used {
                    world.opens_it_elsewhere().await;
                }
                let preview = world.reads(&peer).await;
                let robin = world.robin().membership;
                let lines = world.lines(preview).await;
                let of_robin =
                    |line: &&ShownLine| line.member.as_ref().is_some_and(|one| one.id == robin);
                let line = lines.iter().find(of_robin).unwrap();
                let used = if is_used {
                    StillUsed::Yes
                } else {
                    StillUsed::No
                };
                assert_eq!(line.used, used, "{what}");
                assert_eq!(
                    line.kind == Kind::Asks,
                    is_used || !(keeps_our_id && closing == Closes::Deactivate),
                    "{what} {:?}",
                    line.kind
                );
            }
        }
    }
}

/// Refusal R40. The account has an address that is not known as Robin's, and the app was told Robin's of somebody who had it
/// before and still has the app. The preview says what the job asks: whether it is turned off, and that it can be somebody
/// else's, not only that an address is strange.
#[tokio::test]
async fn a_line_that_asks_already_says_that_the_account_can_be_an_earlier_persons() {
    let robins = "member-a@example.com";
    for closing in [Closes::Deactivate, Closes::Delete] {
        for is_told in [true, false] {
            let what = format!("{closing:?} {is_told}");
            let (peer, world, _) = all_have_one(KEEPS_NO_ID, closing).await;
            let id = id_of(&peer, robins).await;
            world.is_open_elsewhere(Through::AnotherOrganization).await;
            world.has_it_elsewhere(Through::AnotherOrganization).await;
            if is_told {
                world.was_told_of_kim(robins, "now()").await;
            }
            world
                .run("UPDATE app_accounts SET made_id = NULL, made_at = NULL")
                .await;
            let two =
                json!([{ "value": robins, "primary": true }, { "value": "office@example.com" }]);
            peer.alter(&id, json!({ "emails": two })).await;
            world.robin_leaves().await;
            let preview = world.reads(&peer).await;
            let lines = world.lines(preview).await;
            let robin = world.robin().membership;
            let of_robin =
                |line: &&ShownLine| line.member.as_ref().is_some_and(|one| one.id == robin);
            let line = lines.iter().find(of_robin).unwrap();
            let used = if is_told {
                StillUsed::Unsure
            } else {
                StillUsed::No
            };
            assert_eq!((line.kind, line.used), (Kind::Asks, used), "{what}");
            let step: Step = serde_json::from_str(line.step.as_deref().unwrap()).unwrap();
            world.hours(&peer).await;
            let asked = world.asked().await;
            assert_eq!((asked.len(), asked[0].used), (1, Some(used)), "{what}");
            let turns_off = matches!(&step, Step::Close { how, .. } if *how == Closing::Deactivate);
            assert_eq!(turns_off, asked[0].answer == Some(YesTo::TurnOff), "{what}");
            assert!(turns_off || !is_told, "{what}");
        }
    }
}
