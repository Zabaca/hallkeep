use hallkeep_core::{ApprovalFailure, Failure, Management, Risk, decide_key};

use super::*;
use crate::manage::tests::{inside, key};
use crate::testing::{Fixture, Side};

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// Has the member of this side wait for a person, with an account that has a strange address in it.
async fn waits(fixture: &Fixture, side: &Side) -> (MembershipId, Read) {
    let store = &fixture.store;
    let sql = format!(
        "UPDATE provisioning SET agreed_at = now(), stopped = NULL WHERE app_id = '{app}';
        INSERT INTO app_accounts AS k (organization_id, app_id, membership_id, wanted, waits, waits_since)
        VALUES ('{organization}', '{app}', '{member}', 1, '{{ \"step\": {{ \"matched\": {{
            \"account\": {{ \"id\": \"7\" }}, \"by\": \"address\",
            \"strange\": [{{ \"address\": \"office@example.com\", \"of\": [] }}] }} }} }}', now())
        ON CONFLICT (organization_id, app_id, membership_id)
            DO UPDATE SET waits = excluded.waits, waits_since = now()",
        app = side.app,
        organization = side.organization,
        member = side.member.membership,
    );
    fixture.database.run(&sql).await;
    let by = Acting::operator(side.organization);
    let app = Ref::Id(side.app);
    let all = store.accounts_that_wait(&by, &app, None, 100).await;
    let all = all.unwrap();
    let own = all
        .iter()
        .find(|one| one.member.id == side.member.membership);
    let own = own.unwrap();
    (own.member.id, own.read)
}

pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by, side) = (walk.store, walk.by, walk.side);
    let whom = waits(walk.fixture, side).await;
    let agreed = store
        .agree_to_accounts(by, &Ref::Id(side.app), &[whom], now())
        .await;
    walk.did("agree_to_accounts", agreed).await;
}

/// Refusal R26. Whose an account in an app is, an agent does not say, also where agents do everything else at once. It
/// sees who waits, and no address that stands in the app.
#[tokio::test]
async fn an_agents_yes_to_one_account_waits_for_a_person() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let admin = inside(store, a, &a.admin).await;
    let app = Ref::Id(a.app);
    let run = async |sql: &str| fixture.database.run(sql).await;
    let whom = waits(&fixture, a).await;
    fixture
        .database
        .run("UPDATE organizations SET agents_need_approval = false")
        .await;
    let mut new = key("agent", [1; 32]);
    new.may_end_sooner = true;
    store.add_key(&admin, &new, None, now()).await.unwrap();
    let agent = decide_key(store, [1; 32], now()).await.unwrap().unwrap();

    let seen = store.accounts_that_wait(&agent, &app, None, 100).await;
    let seen = seen.unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!((seen[0].read, seen[0].waits.as_ref()), (whom.1, None));
    let agreed = store.agree_to_accounts(&agent, &app, &[whom], now()).await;
    let Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) = agreed else {
        panic!("it was done")
    };
    assert_eq!(asked.risks, [Risk::ChangesWhoIsWho].into());
    let agreed = "SELECT count(*) FROM app_accounts WHERE waits ? 'agreed'";
    assert_eq!(fixture.database.value(agreed).await, "0");

    // Another organization has none of it, and nobody says yes to it from there.
    let there = inside(store, &fixture.b, &fixture.b.admin).await;
    assert!(
        store
            .accounts_that_wait(&there, &app, None, 100)
            .await
            .is_err()
    );
    let own = Ref::Id(fixture.b.app);
    let agreed = store.agree_to_accounts(&there, &own, &[whom], now()).await;
    assert!(agreed.is_err());
    // Page by page, and the last one is empty.
    let all = store
        .accounts_that_wait(&admin, &app, None, 1)
        .await
        .unwrap();
    assert!(all[0].waits.is_some());
    let after = Some((all[0].since, all[0].member.id));
    let rest = store.accounts_that_wait(&admin, &app, after, 1).await;
    assert_eq!(rest, Ok(Vec::new()));

    // Nothing is agreed to for an app that has stopped, or of which it is not known whether it is the same.
    for (is, expected) in [
        (
            "stopped = 'token_refused'",
            ProvisioningFailure::HasStopped(hallkeep_core::provisioning::Stopped::TokenRefused),
        ),
        ("stopped = 'new_token'", ProvisioningFailure::QuestionOld),
        (
            "stopped = NULL, agreed_at = NULL",
            ProvisioningFailure::QuestionOld,
        ),
    ] {
        run(&format!("UPDATE provisioning SET {is}")).await;
        let agreed = store.agree_to_accounts(&admin, &app, &[whom], now()).await;
        assert_eq!(agreed, Err(expected.into()), "{is}");
    }
    run("UPDATE provisioning SET agreed_at = now()").await;
    let agreed = store.agree_to_accounts(&admin, &app, &[whom], now()).await;
    assert_eq!(agreed, Ok(()));
}
