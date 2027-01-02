use hallkeep_core::{
    ApprovalFailure, ApprovalFilter, Approvals, Asked, Failure, Management, NewKey, Page, Risk,
    Role, RoleId, Yes, decide_key,
};
use serde_json::{Value, json};

use super::*;
use crate::approvals::{to_ask, waits as waits_for};
use crate::manage::tests::{inside, key};
use crate::testing::{Fixture, Side};

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// Has the member of this side wait for a person, with an account that has a strange address in it.
async fn waits(fixture: &Fixture, side: &Side) -> (MembershipId, Read) {
    let store = &fixture.store;
    let sql = format!(
        "UPDATE provisioning SET agreed_at = now(), stopped = NULL, own_workspace = true, said_by_owner = true WHERE app_id = '{app}';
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
    walk.did("answer yes", agreed).await;
    let whom = waits(walk.fixture, side).await;
    let said = store
        .say_not_theirs(by, &Ref::Id(side.app), whom, now())
        .await;
    walk.did("answer not theirs", said).await;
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
    // Whoever says yes is shown what in it is not known as theirs.
    assert_eq!(asked.accounts[0].strange, ["office@example.com"]);
    let said = store.say_not_theirs(&agent, &app, whom, now()).await;
    let Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) = said else {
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
    assert!(
        store
            .say_not_theirs(&there, &own, whom, now())
            .await
            .is_err()
    );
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

/// Has the member of this side wait with this step, in an app that is looked after.
async fn asks(fixture: &Fixture, side: &Side, step: Value) -> Waiting {
    waits_with(fixture, side, &json!({ "step": step })).await
}

async fn waits_with(fixture: &Fixture, side: &Side, waits: &Value) -> Waiting {
    let (app, member) = (side.app, side.member.membership);
    let waits = waits.to_string().replace('\'', "''");
    let sql = format!(
        "UPDATE provisioning SET agreed_at = now(), stopped = NULL, own_workspace = true, said_by_owner = true WHERE app_id = '{app}';
        INSERT INTO app_accounts (organization_id, app_id, membership_id, wanted, seen, seen_at, waits, waits_since)
        VALUES ('{}', '{app}', '{member}', 1, '{{\"should\": \"have\"}}', now(), '{waits}', now())
        ON CONFLICT (organization_id, app_id, membership_id) DO UPDATE
            SET waits = excluded.waits, waits_since = now(), seen = excluded.seen, seen_at = now()",
        side.organization
    );
    fixture.database.run(&sql).await;
    let by = Acting::operator(side.organization);
    let all = fixture
        .store
        .accounts_that_wait(&by, &Ref::Id(app), None, 100)
        .await;
    let all = all.unwrap();
    all.into_iter().find(|one| one.member.id == member).unwrap()
}

/// An account that is that of this one here.
fn of(who: MembershipId, id: &str) -> Value {
    let account = json!({
        "id": id, "name": "Kim Lee", "user_name": "kim", "addresses": ["kim@example.com", "office@example.com"],
    });
    json!({ "unclear": { "somebody_elses": { "who": { "member": who }, "account": account } } })
}

/// Has them have this role, and nobody else who had it.
async fn gives(fixture: &Fixture, side: &Side, who: MembershipId, role: RoleId) {
    let sql = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{who}', '{role}')",
        side.organization
    );
    fixture.database.run(&sql).await;
}

/// An agent that a person has made with this role.
async fn agent(store: &Store, by: &Acting, name: &str, hash: u8, role: Role) -> Acting {
    let new = NewKey {
        role: Some(role),
        ..key(name, [hash; 32])
    };
    store.add_key(by, &new, None, now()).await.unwrap();
    let agent = decide_key(store, [hash; 32], now()).await;
    agent.unwrap().unwrap()
}

/// Refusal R26. Whoever has somebody's account in an app is them there. So an owner's account is given to nobody, nobody's
/// is given to an owner, and none of an owner's is closed or deleted, but by the word of an owner, whoever asks.
#[tokio::test]
async fn an_owners_account_goes_to_nobody_without_an_owner() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let app = Ref::Id(a.app);
    let (member, shared) = (a.member.membership, a.shared.membership);
    let admin = inside(store, a, &a.admin).await;
    let operator = Acting::operator(a.organization);
    let low = agent(store, &admin, "low", 1, Role::Admin).await;
    let high = agent(store, &operator, "high", 2, Role::Owner).await;
    let with = |strange: Value| json!({ "account": { "id": "7" }, "by": "external_id", "strange": strange, "how": "delete" });
    let beside = json!([{ "address": "kim@example.com", "of": [{ "member": shared }] }]);
    let other = json!([{ "address": "desk@example.com", "of": [] }]);
    let several = json!({ "who": [{ "member": shared }], "account": { "id": "7" } });
    let cases = [
        (shared, of(shared, "7"), YesTo::HandOver),
        (
            shared,
            json!({ "unclear": { "several_people": several } }),
            YesTo::HandOver,
        ),
        (
            shared,
            json!({ "change": with(beside.clone()) }),
            YesTo::Theirs,
        ),
        (shared, json!({ "close": with(beside) }), YesTo::Delete),
        (member, of(shared, "7"), YesTo::HandOver),
        (
            member,
            json!({ "unclear": { "another_id": { "id": "7", "external_id": "else" } } }),
            YesTo::TakeOver,
        ),
        (
            member,
            json!({ "matched": with(other.clone()) }),
            YesTo::Theirs,
        ),
        (member, json!({ "close": with(other) }), YesTo::Delete),
    ];
    let above = || Err(NotAllowed::AboveOwnRole.into());
    for (owner, step, answer) in cases {
        let what = format!("{answer:?} {step}");
        let asked = asks(&fixture, a, step.clone()).await;
        assert_eq!(asked.answer, Some(answer), "{what}");
        assert_eq!(asked.needs, Role::Admin, "{what}");
        let whom = [(member, asked.read)];
        // As long as neither is an owner, an admin says it.
        let needs = waits_for(store.agree_to_accounts(&low, &app, &whom, now()).await).needs;
        assert_eq!(needs, Role::Admin, "{what}");

        gives(&fixture, a, owner, a.roles.owner).await;
        // Whoever reads the question is told what the yes will need.
        let told = store.accounts_that_wait(&admin, &app, None, 100).await;
        let mut told = told.unwrap().into_iter();
        let told = told.find(|one| one.member.id == member).unwrap();
        assert_eq!(told.needs, Role::Owner, "{what}");
        for by in [&admin, &low] {
            let said = store.agree_to_accounts(by, &app, &whom, now()).await;
            assert_eq!(said, above(), "{what}");
        }
        let asks_for = waits_for(store.agree_to_accounts(&high, &app, &whom, now()).await);
        assert_eq!(asks_for.needs, Role::Owner, "{what}");
        let agreed = "SELECT count(*) FROM app_accounts WHERE waits ? 'agreed'";
        assert_eq!(fixture.database.value(agreed).await, "0", "{what}");
        let said = store.agree_to_accounts(&operator, &app, &whom, now()).await;
        assert_eq!(said, Ok(()), "{what}");
        let sql = format!(
            "DELETE FROM membership_roles WHERE membership_id = '{owner}' AND role_id = '{}'",
            a.roles.owner
        );
        fixture.database.run(&sql).await;
    }
}

/// Refusal R26. Whoever left holds no role any more, and their account in an app is as much as it was. So it goes to
/// somebody by the word of whom their last role takes. Where nobody can tell it any more, that is an owner.
#[tokio::test]
async fn the_account_of_an_owner_who_left_goes_to_nobody_without_an_owner() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let app = Ref::Id(a.app);
    let (member, shared) = (a.member.membership, a.shared.membership);
    let admin = inside(store, a, &a.admin).await;
    let operator = Acting::operator(a.organization);
    let high = agent(store, &operator, "high", 2, Role::Owner).await;
    let theirs =
        json!({ "unclear": { "another_id": { "id": "7", "external_id": shared.as_uuid() } } });
    let no_owner = format!(
        "DELETE FROM membership_roles WHERE role_id = '{}'",
        a.roles.owner
    );
    let left = async || {
        // An organization always has one.
        gives(&fixture, a, a.admin.membership, a.roles.owner).await;
        let left = crate::testing::end_membership(store, &operator, shared).await;
        left.unwrap();
        fixture.database.run(&no_owner).await;
        let asked = asks(&fixture, a, theirs.clone()).await;
        assert_eq!(asked.had_by.as_ref().map(|one| one.id), Some(shared));
        asked
    };
    let back = format!(
        "SET session_replication_role = replica;
        UPDATE memberships SET ended_at = NULL WHERE id = '{shared}';
        DELETE FROM membership_roles WHERE membership_id = '{shared}'"
    );
    let above = || Err(NotAllowed::AboveOwnRole.into());

    let asked = left().await;
    // What an admin may say yes to an agent may ask for, and it waits for an admin.
    let low = agent(store, &admin, "low", 1, Role::Admin).await;
    let whom = [(member, asked.read)];
    let asks_for = store.agree_to_accounts(&low, &app, &whom, now()).await;
    assert_eq!(waits_for(asks_for).needs, Role::Admin);
    fixture.database.run(&back).await;
    gives(&fixture, a, shared, a.roles.owner).await;
    let asked = left().await;
    let held = format!("SELECT count(*) FROM membership_roles WHERE membership_id = '{shared}'");
    assert_eq!(fixture.database.value(&held).await, "0");
    let whom = [(member, asked.read)];
    let is_for_an_owner = async || {
        let told = store.accounts_that_wait(&admin, &app, None, 100).await;
        assert_eq!(told.unwrap()[0].needs, Role::Owner);
        let said = store.agree_to_accounts(&admin, &app, &whom, now()).await;
        assert_eq!(said, above());
        let asks_for = store.agree_to_accounts(&high, &app, &whom, now()).await;
        assert_eq!(waits_for(asks_for).needs, Role::Owner);
    };
    is_for_an_owner().await;
    // The log is kept for as long as the organization says.
    let forgotten = "SET session_replication_role = replica;
        DELETE FROM audit_log WHERE kind = 'membership_ended'";
    fixture.database.run(forgotten).await;
    assert_eq!(asks(&fixture, a, theirs.clone()).await.read, asked.read);
    is_for_an_owner().await;
    let said = store.agree_to_accounts(&operator, &app, &whom, now()).await;
    assert_eq!(said, Ok(()));

    // Whoever is here again is what they are now.
    fixture.database.run(&back).await;
    gives(&fixture, a, shared, a.roles.owner).await;
    left().await;
    fixture.database.run(&back).await;
    let asked = asks(&fixture, a, of(shared, "7")).await;
    let whom = [(member, asked.read)];
    let said = store.agree_to_accounts(&admin, &app, &whom, now()).await;
    assert_eq!(said, Ok(()));
}

/// Refusal R40. The id of somebody who has left is no id from elsewhere, also where nothing is kept of them for this app:
/// they are named, and the yes is to this one alone. What is said of an id that is nobody's here is no more than that.
#[tokio::test]
async fn the_id_of_somebody_who_left_is_named_and_asked_about_alone() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let (ended, shared) = (a.ended.membership, a.shared.membership);
    let app = Ref::Id(a.app);
    let operator = Acting::operator(a.organization);
    let has = |id: &str| json!({ "id": "7", "external_id": id });
    let another = |id: &str| json!({ "unclear": { "another_id": has(id) } });
    let left = ended.as_uuid().to_string();

    for id in [left.clone(), left.to_uppercase()] {
        let asked = asks(&fixture, a, another(&id)).await;
        assert_eq!(
            (asked.answer, asked.is_alone),
            (Some(YesTo::TakeOver), true)
        );
        assert_eq!(asked.had_by.unwrap().id, ended);
    }
    for id in [
        "elsewhere-7".to_owned(),
        b.member.membership.as_uuid().to_string(),
    ] {
        let asked = asks(&fixture, a, another(&id)).await;
        assert_eq!(
            (asked.answer, asked.is_alone),
            (Some(YesTo::TakeOver), false)
        );
        assert_eq!(asked.had_by, None);
    }
    // They are back, or never left. The question is another one by now.
    let asked = asks(&fixture, a, another(&shared.as_uuid().to_string())).await;
    assert_eq!((asked.answer, asked.is_alone), (None, true));

    // It would take the account from two.
    let several = |id: &str| json!({ "unclear": { "several_people": { "who": [{ "member": shared }], "account": has(id) } } });
    let asked = asks(&fixture, a, several("elsewhere-7")).await;
    assert_eq!(asked.answer, Some(YesTo::HandOver));
    let asked = asks(&fixture, a, several(&shared.as_uuid().to_string())).await;
    assert_eq!(asked.answer, Some(YesTo::HandOver));
    let asked = asks(&fixture, a, several(&left)).await;
    assert_eq!(asked.answer, None);
    let whom = [(asked.member.id, asked.read)];
    let said = store.agree_to_accounts(&operator, &app, &whom, now()).await;
    assert_eq!(said, Err(ProvisioningFailure::QuestionOld.into()));

    // The log says whose it was.
    let asked = asks(&fixture, a, another(&left)).await;
    let whom = [(asked.member.id, asked.read)];
    store
        .agree_to_accounts(&operator, &app, &whom, now())
        .await
        .unwrap();
    let log = "SELECT details -> 'had_by' ->> 'id' FROM audit_log WHERE kind = 'account_answered'";
    assert_eq!(fixture.database.value(log).await, left);
}

/// Refusal R26. A yes to what an agent asks for is to one account, which whoever says it is shown as the app shows it. The
/// agent is told nothing of that, however it asks.
#[tokio::test]
async fn whoever_answers_an_agent_is_shown_which_account_it_is() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let app = Ref::Id(a.app);
    let shared = a.shared.membership;
    let admin = inside(store, a, &a.admin).await;
    let agent = agent(store, &admin, "agent", 1, Role::Admin).await;
    let asks_for = async |id: &str| -> (Asked, [(MembershipId, Read); 1]) {
        let asked = asks(&fixture, a, of(shared, id)).await;
        let whom = [(asked.member.id, asked.read)];
        let asked = store.agree_to_accounts(&agent, &app, &whom, now()).await;
        (waits_for(asked), whom)
    };
    let (seven, _) = asks_for("7").await;
    let (eight, _) = asks_for("8").await;
    assert_ne!(seven.seen, eight.seen);
    let [shown] = &seven.accounts[..] else {
        panic!("{:?}", seven.accounts)
    };
    assert_eq!(
        (shown.id.as_str(), shown.name.as_deref()),
        ("7", Some("Kim Lee"))
    );
    assert_eq!(shown.user_name, "kim");
    assert_eq!(shown.addresses, ["kim@example.com", "office@example.com"]);
    assert_eq!(shown.member, a.member.membership);

    // Sent twice, looked at and listed.
    let new = to_ask(seven.clone());
    let again = hallkeep_core::ToAsk {
        id: hallkeep_core::ApprovalId::new(),
        ..new.clone()
    };
    let page = || Page {
        after: None,
        limit: 50,
    };
    let mut told = Vec::new();
    for new in [&new, &again] {
        told.push(store.ask(&agent, new, now()).await.unwrap());
    }
    told.push(store.approval(&agent, new.id, now()).await.unwrap());
    let all = store.approvals(&agent, ApprovalFilter::default(), page(), now());
    let listed = all.await.unwrap().items.into_iter();
    told.extend(listed.filter(|one| one.id == new.id));
    assert_eq!(told.len(), 4);
    for one in told {
        assert_eq!((one.id, one.asked.accounts), (new.id, Vec::new()));
    }
    let one = store.approval(&admin, new.id, now()).await.unwrap();
    assert_eq!(one.asked.accounts, seven.accounts);
    let all = store.approvals(&admin, ApprovalFilter::default(), page(), now());
    let mut listed = all.await.unwrap().items.into_iter();
    let one = listed.find(|one| one.id == new.id).unwrap();
    assert_eq!(one.asked.accounts, seven.accounts);

    // A no to the one is none to the other, and is told when the same is asked again.
    let ask = async |asked: &Asked| {
        let new = to_ask(asked.clone());
        store.ask(&agent, &new, now()).await.unwrap()
    };
    let refused = ask(&eight).await;
    store.refuse(&admin, refused.id, None, now()).await.unwrap();
    assert!(ask(&seven).await.said_no_before.is_none());
    assert!(ask(&eight).await.said_no_before.is_some());

    // The yes to the one is none to the other.
    let yes = || {
        store.with_yes(Yes {
            approval: new.id,
            by: admin.clone(),
            seen: seven.seen.clone(),
        })
    };
    let (_, whom) = asks_for("8").await;
    let said = yes().agree_to_accounts(&agent, &app, &whom, now()).await;
    let Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(now_is)))) = said else {
        panic!("{said:?}")
    };
    assert_eq!(now_is.accounts, eight.accounts);
    let (_, whom) = asks_for("7").await;
    let said = yes().agree_to_accounts(&agent, &app, &whom, now()).await;
    assert_eq!(said, Ok(()));
}

/// Refusal R40. Whoever allows an agent's yes to one account is told that somebody had said it is not that person's. A request
/// from before that was told is shown anew first, and then takes a yes.
#[tokio::test]
async fn whoever_answers_an_agent_is_told_that_the_account_is_not_theirs() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let app = Ref::Id(a.app);
    let admin = inside(store, a, &a.admin).await;
    let agent = agent(store, &admin, "agent", 1, Role::Admin).await;
    let asked = asks(&fixture, a, of(a.shared.membership, "7")).await;
    let whom = [(asked.member.id, asked.read)];
    let asks_for = async || waits_for(store.agree_to_accounts(&agent, &app, &whom, now()).await);
    let tells = |asked: &Asked| {
        matches!(
            &asked.events[..],
            [Event::AccountAnswered {
                was_not_theirs: true,
                ..
            }]
        )
    };
    let said_of = async |id: &str| {
        let sql = format!(
            "UPDATE app_accounts SET not_theirs = '[{{ \"id\": \"{id}\", \"pointed\": [] }}]' WHERE membership_id = '{}'",
            a.member.membership
        );
        fixture.database.run(&sql).await;
    };
    // That of another account says nothing of this one.
    said_of("9").await;
    let before = asks_for().await;
    assert!(!tells(&before));
    let new = to_ask(before.clone());
    store.ask(&agent, &new, now()).await.unwrap();
    said_of("7").await;
    let yes = |seen: &str| {
        store.with_yes(Yes {
            approval: new.id,
            by: admin.clone(),
            seen: seen.to_owned(),
        })
    };
    let allowed = yes(&before.seen);
    let said = allowed.agree_to_accounts(&agent, &app, &whom, now());
    let Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(now_is)))) = said.await
    else {
        panic!("it was done without a word")
    };
    assert!(tells(&now_is));
    let one = store.approval(&admin, new.id, now()).await.unwrap();
    assert!(!tells(&one.asked));
    store.show_anew(&admin, new.id, &now_is).await.unwrap();
    let allowed = yes(&now_is.seen);
    let said = allowed.agree_to_accounts(&agent, &app, &whom, now());
    assert_eq!(said.await, Ok(()));
}

/// Refusal R26. A deletion that the app did not do is asked about with the same account, and with everybody who is in it.
#[tokio::test]
async fn a_deletion_that_was_not_done_says_which_account_it_is() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (app, shared) = (Ref::Id(a.app), a.shared.membership);
    let admin = inside(store, a, &a.admin).await;
    let agent = agent(store, &admin, "agent", 1, Role::Admin).await;
    let beside = json!([{ "address": "kim@example.com", "of": [{ "member": shared }] }]);
    let close =
        json!({ "account": { "id": "7" }, "by": "address", "strange": beside, "how": "delete" });
    for why in ["refused", "given_up"] {
        let waits = json!({ why: { "why": "The app said no.", "step": { "close": close } } });
        let asked = waits_with(&fixture, a, &waits).await;
        assert_eq!((asked.answer, asked.is_alone), (Some(YesTo::Delete), true));
        assert_eq!(asked.others[0].id, shared);
        let whom = [(asked.member.id, asked.read)];
        let asked = waits_for(store.agree_to_accounts(&agent, &app, &whom, now()).await);
        assert_eq!(asked.accounts[0].id, "7", "{why}");
    }
}

/// Refusal R40. Whatever waits for a person says that somebody still uses the account that it is about, also when no yes
/// answers it and it can only be put right in the app. Whoever goes by it would close it there.
#[tokio::test]
async fn whatever_waits_says_that_its_account_is_still_used() {
    let fixture = Fixture::create().await;
    let (a, b) = (&fixture.a, &fixture.b);
    fixture
        .open_app(a.app, a.organization, b.organization)
        .await;
    let has_it = format!(
        "SET session_replication_role = replica;
        UPDATE app_organizations SET made_for_app = true WHERE served_organization_id = '{0}' AND app_id = '{1}';
        INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{0}', '{1}', '{2}')",
        b.organization, a.app, b.shared.membership
    );
    fixture.database.run(has_it).await;
    let shapes = |account: &Value| {
        let by = json!({ "account": account, "by": "known", "strange": [], "how": "delete", "differences": [] });
        let steps = [
            json!({ "matched": by }),
            json!({ "change": by }),
            json!({ "close": by }),
            json!({ "unclear": { "another_id": account } }),
            json!({ "unclear": { "no_longer_fits": account } }),
            json!({ "unclear": { "several_people": { "who": [], "account": account } } }),
        ];
        let mut all = vec![json!({ "may_be_there": account })];
        for step in steps {
            all.push(json!({ "step": step }));
            all.push(json!({ "refused": { "why": "", "step": step } }));
            all.push(json!({ "given_up": { "why": "", "step": step } }));
        }
        all
    };
    let has = |address: &str| json!({ "id": "7", "name": null, "user_name": "someone", "addresses": [address] });
    for (address, is_used) in [
        ("Shared@Example.com", true),
        ("somebody@example.com", false),
    ] {
        for waits in shapes(&has(address)) {
            let asked = waits_with(&fixture, a, &waits).await;
            assert_eq!(asked.takes_no_yes(), is_used, "{waits}");
            // That it is not this person's takes nothing from whoever uses it.
            let by = inside(&fixture.store, a, &a.admin).await;
            let (app, whom) = (Ref::Id(a.app), (a.member.membership, asked.read));
            let said = fixture.store.say_not_theirs(&by, &app, whom, now());
            assert_eq!(said.await, Ok(()), "{waits}");
        }
    }
    for waits in [
        json!({ "may_be_there": null }),
        json!({ "step": { "unclear": { "several_people": { "who": [], "account": null } } } }),
        json!({ "step": { "unclear": { "several_accounts": ["7", "8"] } } }),
        json!({ "refused": { "why": "", "step": null } }),
    ] {
        // It is not known, and that is not the same as nobody.
        assert_eq!(waits_with(&fixture, a, &waits).await.used, None, "{waits}");
    }
}

/// Refusal R40. An account that can be somebody else's, who had the address before, is turned off by a yes and not
/// deleted, also with our id for the person in it, which a yes writes there. One that was made for them is deleted.
#[tokio::test]
async fn an_account_that_can_be_an_earlier_persons_is_deleted_by_no_yes() {
    let fixture = Fixture::create().await;
    let (a, b) = (&fixture.a, &fixture.b);
    fixture
        .open_app(a.app, a.organization, b.organization)
        .await;
    let (app, robin, kim) = (a.app, &a.member, &b.shared);
    let was_kims = format!(
        "SET session_replication_role = replica;
        INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{0}', '{app}', '{1}');
        INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address)
            VALUES ('{0}', '{1}', '{2}', '{app}', told_address('{app}', 'robin@example.com'));
        DELETE FROM person_emails WHERE person_id = '{3}';
        INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{3}', 'robin@example.com', now())",
        b.organization,
        kim.membership,
        kim.person.as_uuid(),
        robin.person.as_uuid()
    );
    fixture.database.run(was_kims).await;
    let by = Acting::operator(a.organization);
    let is_ours = robin.membership.to_string();
    for (how, external_id, was_made, may) in [
        ("delete", None, false, false),
        ("delete", Some("another"), false, false),
        ("delete", Some(is_ours.as_str()), false, false),
        ("deactivate", None, false, true),
        ("delete", Some(is_ours.as_str()), true, true),
    ] {
        let account = json!({
            "id": "7", "name": null, "external_id": external_id, "user_name": "robin", "addresses": ["robin@example.com"],
        });
        let close = json!({ "account": account, "by": "known", "strange": [], "how": how });
        let waits = json!({ "step": { "close": close } });
        waits_with(&fixture, a, &waits).await;
        if was_made {
            let made = "UPDATE app_accounts SET made_id = '7', made_at = clock_timestamp()";
            fixture.database.run(made).await;
        }
        let of_app = Ref::Id(app);
        let all = fixture.store.accounts_that_wait(&by, &of_app, None, 10);
        let all = all.await.unwrap();
        let asked = &all[0];
        assert_eq!(asked.takes_no_yes(), !may, "{waits}");
        assert_eq!(asked.used == Some(StillUsed::Unsure), !was_made, "{waits}");
        let whom = [(robin.membership, asked.read)];
        let said = fixture
            .store
            .agree_to_accounts(&by, &Ref::Id(app), &whom, now())
            .await;
        let refused = ProvisioningFailure::StillUsed(vec![robin.membership]);
        let wanted = if may { Ok(()) } else { Err(refused.into()) };
        assert_eq!(said, wanted, "{waits}");
    }
}

/// Refusal R40. That an account is not somebody's is said of the question that was read, wherever that is about one account,
/// by whoever could say yes to it. What pointed to them is kept, whose it was stays known, and a later yes takes it back.
#[tokio::test]
async fn that_an_account_is_not_theirs_is_said_of_the_question_that_was_read() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (robin, app) = (a.member.membership, Ref::Id(a.app));
    let admin = inside(store, a, &a.admin).await;
    let value = async |sql: &str| fixture.database.value(sql).await;
    let of_robin = async |what: &str| {
        let sql = format!("SELECT {what} FROM app_accounts WHERE membership_id = '{robin}'");
        fixture.database.value(&sql).await
    };
    let address = "SELECT address FROM memberships WHERE id = ";
    let address = value(&format!("{address}'{robin}'")).await;
    let old = || Err(ProvisioningFailure::QuestionOld.into());
    let account = json!({ "id": "7", "external_id": robin.to_string(), "user_name": "r.vega",
        "addresses": [address.to_uppercase(), "office@example.com"], "is_open": true });
    let close =
        json!({ "close": { "account": account, "by": "account", "strange": [], "how": "delete" } });
    let several = json!({ "unclear": { "several_accounts": ["7", "8"] } });
    let asked = asks(&fixture, a, several).await;
    assert!(!asked.names_one);
    let said = store
        .say_not_theirs(&admin, &app, (robin, asked.read), now())
        .await;
    assert_eq!(said, old());
    // Whoever has it is not asked, since nothing is done to them: also where no yes is taken.
    let unclear = json!({ "unclear": { "no_longer_fits": account } });
    for waits in [
        json!({ "step": unclear }),
        json!({ "may_be_there": account }),
        json!({ "refused": { "why": "The app says no.", "step": close } }),
        json!({ "step": close }),
    ] {
        let known = "DELETE FROM accounts_once_known; UPDATE app_accounts SET account_id = '7', other_id = '9', wanted = 5,
            not_theirs = '[{ \"id\": \"5\", \"pointed\": [] }]', known_as = '{r.vega}'";
        let asked = waits_with(&fixture, a, &waits).await;
        fixture.database.run(known).await;
        assert!(asked.names_one, "{waits}");
        let another = (robin, Read([0; 32]));
        assert_eq!(
            store.say_not_theirs(&admin, &app, another, now()).await,
            old()
        );
        let whom = (robin, asked.read);
        assert_eq!(
            store.say_not_theirs(&admin, &app, whom, now()).await,
            Ok(())
        );
        let is =
            "jsonb_build_array(waits, waits_since, account_id, other_id, known_as, wanted = 6)";
        assert_eq!(
            of_robin(is).await,
            "[null, null, null, null, [\"r.vega\"], true]",
            "{waits}"
        );
        let mut pointed = [robin.to_string(), address.clone(), "r.vega".to_owned()];
        pointed.sort();
        let kept: Value = serde_json::from_str(&of_robin("not_theirs").await).unwrap();
        assert_eq!(
            kept,
            json!([{ "id": "5", "pointed": [] }, { "id": "7", "pointed": pointed }])
        );
        let had =
            "SELECT string_agg(account_id || ' ' || membership_id, ',') FROM accounts_once_known";
        assert_eq!(value(had).await, format!("7 {robin}"));
        assert_eq!(store.say_not_theirs(&admin, &app, whom, now()).await, old());
    }
    let log = "SELECT string_agg(DISTINCT details ->> 'answer', ',') FROM audit_log WHERE kind = 'account_answered'";
    assert_eq!(value(log).await, "not_theirs");

    // Of another account nobody had said it.
    let other = json!({ "matched": { "account": { "id": "9", "external_id": "7", "user_name": "7" }, "by": "address" } });
    assert!(!asks(&fixture, a, other).await.is_denied);
    // Something new points to them, and somebody says yes to it. That it was said before is read first.
    let matched = json!({ "matched": { "account": account, "by": "address", "strange": [] } });
    let asked = asks(&fixture, a, matched).await;
    assert!(asked.is_denied);
    let agreed = store
        .agree_to_accounts(&admin, &app, &[(robin, asked.read)], now())
        .await;
    assert_eq!(agreed, Ok(()));
    let left = "not_theirs #>> '{0,id}' || jsonb_array_length(not_theirs)";
    assert_eq!(of_robin(left).await, "51");
    assert!(!asks(&fixture, a, close.clone()).await.is_denied);

    // Of an owner only an owner says it.
    gives(&fixture, a, robin, a.roles.owner).await;
    let asked = asks(&fixture, a, close).await;
    let said = store
        .say_not_theirs(&admin, &app, (robin, asked.read), now())
        .await;
    assert_eq!(said, Err(NotAllowed::AboveOwnRole.into()));
}
