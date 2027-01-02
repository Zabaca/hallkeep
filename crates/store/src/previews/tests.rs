use hallkeep_core::provisioning::{
    AsksPeople, ConnectionChange, Line, Provisioning, SealedToken, Stopped, YesTo,
};
use hallkeep_core::{
    AppChange, ApprovalFailure, Doing, Jobs, Management, Risk, Role, Whose, Work, decide_key,
};
use serde_json::{Value, json};
use time::Duration;

use super::*;
use crate::manage::tests::{app, inside, key};
use crate::testing::{Fixture, Side as Of};

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn old<T>() -> Result<T> {
    Err(ProvisioningFailure::PreviewOld.into())
}

/// Reads who is there as if the app had an account for each that is as this says.
async fn keep(store: &Store, side: &Of, kinds: &[(MembershipId, Kind)]) -> PreviewId {
    let of = (side.organization, side.app);
    let there = store.who_is_to_read(of.0, of.1).await.unwrap();
    let kind = |id| {
        let kind = kinds.iter().find(|(member, _)| *member == id);
        kind.map_or(Kind::Make, |(_, kind)| *kind)
    };
    let line = |one: &ToRead| Line {
        member: Some((one.known.member, one.side)),
        kind: kind(one.known.member),
        step: Some("{\"is\": \"a step\"}".to_owned()),
        used: StillUsed::No,
        not_theirs: one.known.not_theirs.clone(),
    };
    let nobodys = Line {
        member: None,
        kind: Kind::OfNobody,
        step: Some("{\"account\": \"kim@example.org\"}".to_owned()),
        used: StillUsed::No,
        not_theirs: Vec::new(),
    };
    let new = NewPreview {
        print: [7; 32],
        asked_by: Some(side.admin.membership.as_uuid()),
        unread: 2,
        left_out: vec!["left out".to_owned()],
        lines: there.iter().map(line).chain([nobodys]).collect(),
    };
    let with = store.connection_of(of.0, of.1).await.unwrap().unwrap();
    assert_eq!(store.keep_preview(of, &with, &new).await, Ok(true));
    let by = Acting::operator(side.organization);
    let look = store.last_look(&by, &Ref::Id(side.app)).await.unwrap();
    look.last.unwrap().id
}

pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by, side) = (walk.store, walk.by, walk.side);
    let id = keep(store, side, &[]).await;
    let agreed = store
        .agree_to_preview(by, &Ref::Id(side.app), id, Part::Usual, now())
        .await;
    walk.did("agree_to_preview", agreed).await;
}

struct Setup {
    fixture: Fixture,
    by: Acting,
    app: Ref<AppId>,
}

impl Setup {
    async fn new() -> Self {
        let fixture = Fixture::create().await;
        let by = inside(&fixture.store, &fixture.a, &fixture.a.admin).await;
        let app = Ref::Id(fixture.a.app);
        Self { fixture, by, app }
    }

    fn a(&self) -> &Of {
        &self.fixture.a
    }

    async fn keep(&self, kinds: &[(MembershipId, Kind)]) -> PreviewId {
        keep(&self.fixture.store, self.a(), kinds).await
    }

    async fn agree(&self, id: PreviewId, part: Part) -> Result<()> {
        self.agree_at(id, part, now()).await
    }

    async fn agree_at(&self, id: PreviewId, part: Part, at: OffsetDateTime) -> Result<()> {
        let store = &self.fixture.store;
        store
            .agree_to_preview(&self.by, &self.app, id, part, at)
            .await
    }

    async fn value(&self, sql: &str) -> String {
        self.fixture.database.value(sql).await
    }

    /// What waits beside each person, by name.
    async fn beside(&self) -> String {
        self.value(
            "SELECT string_agg(m.name || ': ' || coalesce((SELECT string_agg(k, ' ')
                FROM jsonb_object_keys(waits) k), 'nothing'), ', ' ORDER BY m.name)
            FROM app_accounts k JOIN memberships m ON m.id = k.membership_id
            WHERE k.wanted > 0",
        )
        .await
    }
}

/// Refusal R40. A yes is to what somebody saw. When that is not what would be done any more, nothing is agreed to.
#[tokio::test]
async fn a_yes_to_what_is_no_longer_so_is_none() {
    let setup = Setup::new().await;
    let (store, a) = (&setup.fixture.store, setup.a());
    let nothing_was_agreed = async || {
        let agreed = "SELECT (SELECT count(*) FROM provisioning WHERE agreed_at IS NOT NULL)
            + (SELECT count(*) FROM provisioning_previews WHERE agreed_at IS NOT NULL)
            + (SELECT count(*) FROM provisioning_steps WHERE agreed_at IS NOT NULL)
            + (SELECT count(*) FROM app_accounts WHERE waits IS NOT NULL)
            + (SELECT count(*) FROM audit_log WHERE kind = 'accounts_agreed')";
        assert_eq!(setup.value(agreed).await, "0");
    };

    // One that never was, one of another organization, and one that is seen an hour later.
    assert_eq!(setup.agree(PreviewId::new(), Part::Usual).await, old());
    let elsewhere = keep(store, &setup.fixture.b, &[]).await;
    assert_eq!(setup.agree(elsewhere, Part::Usual).await, old());
    let id = setup.keep(&[]).await;
    let later = now() + SHOWN_FOR + Duration::minutes(1);
    assert_eq!(setup.agree_at(id, Part::Usual, later).await, old());

    // Somebody went, and somebody came.
    let group = Ref::Id(a.group);
    let robin = a.member.membership;
    store
        .remove_from_group(&setup.by, &group, robin)
        .await
        .unwrap();
    assert_eq!(setup.agree(id, Part::Usual).await, old());
    let id = setup.keep(&[]).await;
    store.add_to_group(&setup.by, &group, robin).await.unwrap();
    assert_eq!(setup.agree(id, Part::Usual).await, old());

    // Whatever is changed of the connection takes it away, also when it is only what closing is.
    let id = setup.keep(&[]).await;
    let change = ConnectionChange {
        closing: Some(hallkeep_core::provisioning::Closing::Delete),
        ..ConnectionChange::default()
    };
    let changed = store.change_provisioning(&setup.by, &setup.app, None, &change);
    changed.await.unwrap();
    assert_eq!(setup.agree(id, Part::Usual).await, old());

    // The next one takes its place.
    let id = setup.keep(&[]).await;
    let next = setup.keep(&[]).await;
    assert_eq!(setup.agree(id, Part::Usual).await, old());
    // Nothing else is agreed to before the first yes.
    assert_eq!(setup.agree(next, Part::Deletions).await, old());

    let stop = "UPDATE provisioning SET stopped = 'token_refused'";
    setup.fixture.database.run(stop).await;
    let stopped = ProvisioningFailure::HasStopped(Stopped::TokenRefused);
    assert_eq!(
        setup.agree(next, Part::Usual).await,
        Err(stopped.clone().into())
    );
    let asked = store.ask_for_preview(&setup.by, &setup.app).await;
    assert_eq!(asked, Err(stopped.into()));
    nothing_was_agreed().await;

    let go_on = "UPDATE provisioning SET stopped = NULL";
    setup.fixture.database.run(go_on).await;
    assert_eq!(setup.agree(next, Part::Usual).await, Ok(()));
    assert_eq!(setup.agree(next, Part::Usual).await, old());
}

/// Refusal R40. When somebody says of an account that it is not theirs, a preview from before is old for a yes that covers
/// it: that one stays, and what was said too. Whose question was answered so is not asked it again by the preview.
#[tokio::test]
async fn a_preview_from_before_covers_no_account_that_is_not_theirs() {
    let setup = Setup::new().await;
    let a = setup.a();
    let (admin, robin, shared) = (&a.admin, &a.member, &a.shared);
    let kinds = [
        (admin.membership, Kind::Asks),
        (robin.membership, Kind::Delete),
        (shared.membership, Kind::Match),
    ];
    let says = async |of: &crate::testing::Member, said: &str| {
        let sql = format!(
            "INSERT INTO app_accounts (organization_id, app_id, membership_id, not_theirs)
                VALUES ('{}', '{}', '{}', '{said}')
            ON CONFLICT (organization_id, app_id, membership_id) DO UPDATE SET not_theirs = excluded.not_theirs",
            a.organization, a.app, of.membership
        );
        setup.fixture.database.run(&sql).await;
    };
    let said = r#"[{ "id": "7", "pointed": ["robin@example.com"] }]"#;
    let id = setup.keep(&kinds).await;
    says(shared, said).await;
    assert_eq!(setup.agree(id, Part::Usual).await, old());
    let untouched = "SELECT count(*) FROM app_accounts WHERE wanted > 0";
    assert_eq!(setup.value(untouched).await, "0");
    says(shared, "[]").await;
    says(admin, said).await;
    says(robin, said).await;
    setup.agree(id, Part::Usual).await.unwrap();
    assert_eq!(setup.beside().await, "shared: agreed");
    assert_eq!(setup.agree(id, Part::Deletions).await, old());
    assert_eq!(setup.beside().await, "shared: agreed");
    let kept = "SELECT count(*) FROM app_accounts WHERE not_theirs #>> '{0,id}' = '7'";
    assert_eq!(setup.value(kept).await, "2");

    // One that is read after it knows it, and says so of whoever has that account in their line.
    let id = setup.keep(&kinds).await;
    let step = |of: &crate::testing::Member, id: &str| {
        format!(
            r#"UPDATE provisioning_steps SET step = step || '{{ "step": {{ "matched": {{ "account": {{ "id": "{id}" }} }} }} }}'
            WHERE membership_id = '{}';"#,
            of.membership
        )
    };
    let steps = [step(admin, "7"), step(robin, "8"), step(shared, "7")];
    setup.fixture.database.run(steps.concat()).await;
    let store = &setup.fixture.store;
    let lines = store.preview_lines(&setup.by, &setup.app, id, None, 0, 100);
    let lines = lines.await.unwrap();
    let denied = lines.iter().filter(|line| line.is_denied);
    let denied: Vec<_> = denied
        .map(|line| line.member.as_ref().unwrap().id)
        .collect();
    assert_eq!(denied, [admin.membership]);
    setup.agree(id, Part::Usual).await.unwrap();
    setup.agree(id, Part::Deletions).await.unwrap();
}

/// Whoever says yes to deleting reads the first names and how many more there are. So those of which somebody had said
/// that the account is not theirs come first of their kind, and are counted by the same that marks each line.
#[tokio::test]
async fn what_was_said_to_be_not_theirs_is_first_of_its_kind_and_counted() {
    let setup = Setup::new().await;
    let (store, a) = (&setup.fixture.store, setup.a());
    let of = (a.organization, a.app);
    let there = store.who_is_to_read(of.0, of.1).await.unwrap();
    assert_eq!(there.len(), 3);
    let denied = |id: &str| {
        let id = id.to_owned();
        let pointed = std::collections::BTreeSet::new();
        vec![NotTheirs { id, pointed }]
    };
    // Of the first it was said of another account. The last has it deep in what is asked about them.
    let account = |id: &str| json!({ "id": id, "external_id": "8", "user_name": "8" });
    let steps = [
        (json!({ "close": { "account": account("7") } }), denied("8")),
        (json!({ "close": { "account": account("7") } }), Vec::new()),
        (
            json!({ "unclear": { "somebody_elses": { "account": account("7") } } }),
            denied("7"),
        ),
    ];
    let with = store.connection_of(of.0, of.1).await.unwrap().unwrap();
    let kept = async |kinds: [Kind; 3]| {
        let lines = there.iter().zip(&steps).zip(kinds);
        let line =
            |((one, (step, not_theirs)), kind): ((&ToRead, &(Value, Vec<NotTheirs>)), Kind)| Line {
                member: Some((one.known.member, one.side)),
                kind,
                step: Some(step.to_string()),
                used: StillUsed::No,
                not_theirs: not_theirs.clone(),
            };
        let new = NewPreview {
            print: [7; 32],
            asked_by: Some(a.admin.membership.as_uuid()),
            unread: 0,
            left_out: Vec::new(),
            lines: lines.map(line).collect(),
        };
        assert_eq!(store.keep_preview(of, &with, &new).await, Ok(true));
        let last = store.last_look(&setup.by, &setup.app).await.unwrap().last;
        let last = last.unwrap();
        let lines = store.preview_lines(&setup.by, &setup.app, last.id, None, 0, 10);
        let lines = lines.await.unwrap();
        let lines = lines.iter().map(|line| {
            let member = line.member.as_ref().unwrap().id;
            let at = there.iter().position(|one| one.known.member == member);
            (line.kind, at.unwrap(), line.is_denied)
        });
        (lines.collect::<Vec<_>>(), last.denied)
    };
    let (lines, counted) = kept([Kind::Delete; 3]).await;
    let all = [(2, true), (0, false), (1, false)];
    assert_eq!(lines, all.map(|(at, is)| (Kind::Delete, at, is)));
    assert_eq!(counted, BTreeMap::from([(Kind::Delete, 1)]));
    // The kinds stay in their order.
    let (lines, counted) = kept([Kind::Asks, Kind::Delete, Kind::Match]).await;
    let kinds: Vec<_> = lines.iter().map(|(kind, ..)| *kind).collect();
    assert_eq!(kinds, [Kind::Asks, Kind::Delete, Kind::Match]);
    assert_eq!(counted, BTreeMap::from([(Kind::Match, 1)]));
}

/// Refusal R40. Whom it was said of goes with the yes, the first ten by name, so that whoever allows an agent's reads it. Of
/// those that the yes does not cover it says nothing. Deletions take the yes to the rest before, and that is given once.
#[tokio::test]
async fn a_yes_says_of_whom_it_was_said_that_the_account_is_not_theirs() {
    let setup = Setup::new().await;
    let a = setup.a();
    let (admin, robin, shared) = (&a.admin, &a.member, &a.shared);
    let kinds = [
        (admin.membership, Kind::Delete),
        (robin.membership, Kind::Delete),
        (shared.membership, Kind::Match),
    ];
    let id = setup.keep(&kinds).await;
    // Of Robin and the one who is matched, and eleven times more of Robin. Of the admin it was said of another account.
    let denied = |id: &str| format!("[{{ \"id\": \"{id}\", \"pointed\": [] }}]");
    for (who, which) in [(admin, "8"), (robin, "7"), (shared, "7")] {
        let (who, all) = (who.membership, denied(which));
        setup.fixture.database.run(&format!(
            "SET session_replication_role = replica;
            UPDATE provisioning_steps SET step = step || '{{ \"step\": {{ \"close\": {{ \"account\": {{ \"id\": \"7\" }} }} }},
                \"not_theirs\": {all} }}' WHERE membership_id = '{who}';
            INSERT INTO app_accounts (organization_id, app_id, membership_id, not_theirs)
                VALUES ('{}', '{}', '{who}', '{all}')
                ON CONFLICT (organization_id, app_id, membership_id) DO UPDATE SET not_theirs = excluded.not_theirs",
            a.organization, a.app
        ))
        .await;
    }
    let said = "SELECT coalesce(string_agg(concat_ws(' ', details ->> 'part', details #>> '{not_theirs,many}',
            jsonb_array_length(details #> '{not_theirs,first}'), details #>> '{not_theirs,first,0,name}'), ', ' ORDER BY at, id), '')
        FROM audit_log WHERE kind = 'accounts_agreed'";
    let said = async || setup.fixture.database.value(said).await;
    assert_eq!(setup.agree(id, Part::Deletions).await, old());
    assert_eq!(said().await, "");
    setup.agree(id, Part::Usual).await.unwrap();
    assert_eq!(said().await, "usual 1 1 shared");
    assert_eq!(setup.agree(id, Part::Usual).await, old());
    let others = format!(
        "SET session_replication_role = replica;
        WITH new AS (
            INSERT INTO memberships (id, organization_id, person_id, address, name)
            SELECT gen_random_uuid(), m.organization_id, gen_random_uuid(), 'other' || n || '@example.com', 'other ' || n
            FROM memberships m, generate_series(1, 11) n WHERE m.id = '{0}' RETURNING id),
        line AS (
            INSERT INTO provisioning_steps (organization_id, preview_id, place, membership_id, step)
            SELECT s.organization_id, s.preview_id, 1000 + row_number() OVER (), new.id, s.step
            FROM provisioning_steps s, new WHERE s.membership_id = '{0}')
        INSERT INTO app_accounts (organization_id, app_id, membership_id, not_theirs)
            SELECT k.organization_id, k.app_id, new.id, k.not_theirs FROM app_accounts k, new WHERE k.membership_id = '{0}'",
        robin.membership
    );
    setup.fixture.database.run(&others).await;
    setup.agree(id, Part::Deletions).await.unwrap();
    assert_eq!(said().await, "usual 1 1 shared, deletions 12 10 member");
    // A newer one takes the yes to the rest too, though the app is looked after by now.
    setup
        .fixture
        .database
        .run("UPDATE app_accounts SET not_theirs = '[]'")
        .await;
    let newer = setup.keep(&kinds).await;
    assert_eq!(setup.agree(newer, Part::Deletions).await, old());
    setup.agree(newer, Part::Usual).await.unwrap();
    assert_eq!(setup.agree(newer, Part::Deletions).await, Ok(()));
}

/// Refusal R40. Whoever has to be looked at waits on, and so does whoever would lose their account for good.
#[tokio::test]
async fn a_yes_to_the_whole_leaves_out_what_takes_one_by_itself() {
    let setup = Setup::new().await;
    let a = setup.a();
    let (admin, robin, shared) = (&a.admin, &a.member, &a.shared);
    let kinds = [
        (admin.membership, Kind::Asks),
        (robin.membership, Kind::Delete),
        (shared.membership, Kind::Match),
    ];
    let id = setup.keep(&kinds).await;
    // Of each account somebody had said that it is not theirs, and that it is so of another one.
    setup.fixture.database.run(
        r#"SET session_replication_role = replica;
        UPDATE provisioning_steps SET step = step || '{ "step": { "matched": { "account": { "id": "7" } } },
            "not_theirs": [{ "id": "7", "pointed": [] }, { "id": "8", "pointed": [] }] }' WHERE membership_id IS NOT NULL;
        INSERT INTO app_accounts (organization_id, app_id, membership_id, not_theirs)
            SELECT p.organization_id, p.app_id, s.membership_id,
                '[{ "id": "7", "pointed": [] }, { "id": "8", "pointed": [] }]'
            FROM provisioning_steps s JOIN provisioning_previews p ON p.id = s.preview_id
            WHERE s.membership_id IS NOT NULL
            ON CONFLICT (organization_id, app_id, membership_id) DO UPDATE SET not_theirs = excluded.not_theirs"#,
    ).await;
    let said = "SELECT string_agg(m.name || ' ' || jsonb_path_query_array(not_theirs, '$[*].id')::text, ' ' ORDER BY m.name)
        FROM app_accounts k JOIN memberships m ON m.id = k.membership_id WHERE k.wanted > 0";
    // What is deleted is no part of an app that nobody has said yes to.
    assert_eq!(setup.agree(id, Part::Deletions).await, old());
    setup.agree(id, Part::Usual).await.unwrap();
    assert_eq!(
        setup.beside().await,
        "admin: step, member: step, shared: agreed"
    );
    // Whoever says yes to it has read whose it is said to be.
    let only_shared = r#"admin ["7", "8"] member ["7", "8"] shared ["8"]"#;
    assert_eq!(setup.value(said).await, only_shared);
    let said_yes = async || {
        let look = setup.fixture.store.last_look(&setup.by, &setup.app).await;
        let last = look.unwrap().last.unwrap();
        (last.agreed.is_some(), last.deletions_agreed_at.is_some())
    };
    assert_eq!(said_yes().await, (true, false));
    // It is rounded to a second.
    let is_for_a_day = "SELECT abs((waits -> 'agreed' ->> 'until')::bigint - extract(epoch FROM waits_since) - 86400)
        <= 1 FROM app_accounts WHERE waits ? 'agreed'";
    assert_eq!(setup.value(is_for_a_day).await, "true");
    let looks = "SELECT count(*) FROM jobs WHERE kind = 'find_accounts' AND done_at IS NULL";
    assert_ne!(setup.value(looks).await, "0");

    setup.agree(id, Part::Deletions).await.unwrap();
    assert_eq!(said_yes().await, (true, true));
    assert_eq!(
        setup.beside().await,
        "admin: step, member: agreed, shared: agreed"
    );
    assert_eq!(setup.agree(id, Part::Deletions).await, old());
    let log = "SELECT string_agg(details::text, ' ' ORDER BY id) FROM audit_log
        WHERE kind = 'accounts_agreed'";
    let log = setup.value(log).await;
    assert!(log.contains(r#""counts": {"match": 1}"#), "{log}");
    assert!(log.contains(r#""counts": {"delete": 1}"#), "{log}");
    assert!(!log.contains("example.org"));
}

/// What a yes to somebody's question means is said right after the first yes to the whole, before anybody is looked at.
#[tokio::test]
async fn a_question_from_a_preview_says_at_once_what_a_yes_would_mean() {
    let setup = Setup::new().await;
    let (admin, robin) = (setup.a().admin.membership, setup.a().member.membership);
    let fresh = "SET session_replication_role = replica; DELETE FROM app_accounts";
    setup.fixture.database.run(fresh).await;
    let id = setup.keep(&[(admin, Kind::Asks)]).await;
    let step = json!({ "unclear": { "another_id": { "id": "7", "external_id": "other", "user_name": "a", "name": null,
        "addresses": [], "is_open": true } } });
    let is = format!(
        "SET session_replication_role = replica;
        UPDATE provisioning_steps SET step = jsonb_set(step, '{{step}}', '{step}') WHERE membership_id = '{admin}'"
    );
    setup.fixture.database.run(is).await;
    // Robin has been looked at, and that stays as it was.
    setup
        .fixture
        .database
        .run(format!(
        "INSERT INTO app_accounts (organization_id, app_id, membership_id, wanted, seen, seen_at)
        VALUES ('{}', '{}', '{robin}', 4, '{{ \"should\": \"stays\", \"wanted\": 4 }}', now())",
        setup.a().organization, setup.a().app
    ))
        .await;
    setup.agree(id, Part::Usual).await.unwrap();
    let asked = setup
        .fixture
        .store
        .accounts_that_wait(&setup.by, &setup.app, None, 10);
    let asked = asked.await.unwrap();
    let answers: Vec<_> = asked
        .iter()
        .map(|one| (one.member.id, one.answer))
        .collect();
    assert_eq!(answers, [(admin, Some(YesTo::TakeOver))]);
    let robins = format!("SELECT seen FROM app_accounts WHERE membership_id = '{robin}'");
    assert_eq!(
        setup.value(&robins).await,
        r#"{"should": "stays", "wanted": 4}"#
    );
}

/// Refusal R40. Each has to be looked at, so the yes covers nobody by name. It is one all the same, and counts once.
#[tokio::test]
async fn a_yes_that_covers_nobody_yet_counts_once() {
    let setup = Setup::new().await;
    let there = setup
        .fixture
        .store
        .who_is_to_read(setup.a().organization, setup.a().app);
    let there = there.await.unwrap();
    let kinds: Vec<_> = there
        .iter()
        .map(|one| (one.known.member, Kind::Asks))
        .collect();
    let id = setup.keep(&kinds).await;
    assert_eq!(setup.agree(id, Part::Usual).await, Ok(()));
    assert_eq!(setup.agree(id, Part::Usual).await, old());
    let log = "SELECT string_agg(details ->> 'counts', ' ') FROM audit_log WHERE kind = 'accounts_agreed'";
    assert_eq!(setup.value(log).await, "{}");
}

/// Refusal R26. Whose each account in an app is, an agent does not say, also where agents do everything else at once.
/// It may have the list read, and gets no address out of it.
#[tokio::test]
async fn an_agents_yes_waits_for_a_person_and_it_sees_nobody_from_elsewhere() {
    let setup = Setup::new().await;
    let (store, a) = (&setup.fixture.store, setup.a());
    let free = "UPDATE organizations SET agents_need_approval = false";
    setup.fixture.database.run(free).await;
    let agent = async |hash: u8, apps: Option<Vec<Ref<AppId>>>| {
        let mut new = key(&format!("agent-{hash}"), [hash; 32]);
        new.may_end_sooner = true;
        new.apps = apps;
        store.add_key(&setup.by, &new, None, now()).await.unwrap();
        let agent = decide_key(store, [hash; 32], now()).await;
        agent.unwrap().unwrap()
    };
    let id = setup.keep(&[(a.member.membership, Kind::Asks)]).await;
    let by = agent(1, None).await;
    let agreed = store.agree_to_preview(&by, &setup.app, id, Part::Usual, now());
    let Err(Error::Management(hallkeep_core::Failure::Approval(ApprovalFailure::Waits(asked)))) =
        agreed.await
    else {
        panic!("it was done")
    };
    assert_eq!(asked.risks, [Risk::ChangesAppAccounts].into());
    assert_eq!(asked.needs, Role::Admin);
    let agreed = "SELECT count(*) FROM provisioning WHERE agreed_at IS NOT NULL";
    assert_eq!(setup.value(agreed).await, "0");

    let lines = store.preview_lines(&by, &setup.app, id, None, 0, 100).await;
    let lines = lines.unwrap();
    assert_eq!(lines[0].kind, Kind::Asks);
    assert!(
        lines
            .iter()
            .all(|line| line.step.is_none() && line.member.is_some())
    );
    let look = store.last_look(&by, &setup.app).await.unwrap();
    let last = look.last.unwrap();
    assert_eq!(last.counts[&Kind::OfNobody], 1);
    assert_eq!((last.unread, last.left_out), (2, 1));
    // A person sees whose they are, page by page.
    let all = store.preview_lines(&setup.by, &setup.app, id, None, 0, 100);
    let all = all.await.unwrap();
    assert_eq!(all.len(), lines.len() + 1);
    assert!(all.iter().all(|line| line.step.is_some()));
    let last = all.last().unwrap();
    assert_eq!((last.kind, last.member.as_ref()), (Kind::OfNobody, None));
    let rest = store.preview_lines(&setup.by, &setup.app, id, None, last.place, 1);
    assert_eq!(rest.await.unwrap(), std::slice::from_ref(last));
    // Not by the name of another app, and not from another organization.
    let there = inside(store, &setup.fixture.b, &setup.fixture.b.admin).await;
    let own = Ref::Id(setup.fixture.b.app);
    let theirs = store.preview_lines(&there, &own, id, None, 0, 100);
    assert_eq!(theirs.await, Ok(Vec::new()));

    assert_eq!(store.ask_for_preview(&by, &setup.app).await, Ok(()));
    // A key that is for another app alone has none of this one read.
    let another = store.add_app(&setup.by, &app(), None, now()).await;
    let another = another.unwrap();
    let by = agent(2, Some(vec![Ref::Id(another.into_inner().id)])).await;
    let asked = store.ask_for_preview(&by, &setup.app).await;
    assert_eq!(asked, Err(ApprovalFailure::OtherApps.into()));
}

/// It is asked for once, whoever asks, and what goes wrong is said until it is there.
#[tokio::test]
async fn a_list_is_asked_for_once_and_says_what_is_wrong() {
    let setup = Setup::new().await;
    let (store, a) = (&setup.fixture.store, setup.a());
    setup.fixture.database.run("DELETE FROM jobs").await;
    for _ in 0..2 {
        store.ask_for_preview(&setup.by, &setup.app).await.unwrap();
    }
    let look = async || {
        let look = store.last_look(&setup.by, &setup.app).await.unwrap();
        look.under_way
    };
    assert_eq!(look().await.unwrap().trouble, None);
    let soon = now() + Duration::seconds(5);
    let jobs = store.take_jobs(&Doing::default(), soon).await.unwrap();
    let [job] = jobs.as_slice() else {
        panic!("one is enough")
    };
    let asked_by = Some(a.admin.membership.as_uuid());
    assert_eq!(job.work, Work::ReadAccounts { asked_by });
    assert_eq!(job.whose, Whose::Organization(a.organization));
    let why = "The app does not answer.";
    let failed = store.job_failed(job, hallkeep_core::Met::Silence, why, now());
    failed.await.unwrap();
    assert_eq!(look().await.unwrap().trouble.as_deref(), Some(why));
    store.job_done(job, now()).await.unwrap();
    assert_eq!(look().await, None);

    // Of an app that is not connected there is nothing to read.
    let gone = store.remove_provisioning(&setup.by, &setup.app, None);
    gone.await.unwrap();
    let asked = store.ask_for_preview(&setup.by, &setup.app).await;
    assert_eq!(asked, Err(ProvisioningFailure::NotConnected.into()));
}

/// The look that somebody asked for, as the program tries it.
struct Looks<'a> {
    setup: &'a Setup,
    tries: u32,
}

impl Looks<'_> {
    async fn run(&self, sql: &str) {
        self.setup.fixture.database.run(sql).await;
    }

    async fn asks(&self) {
        let (store, setup) = (&self.setup.fixture.store, self.setup);
        store.ask_for_preview(&setup.by, &setup.app).await.unwrap();
    }

    /// So much time goes by, for all that waits.
    async fn goes_by(&self, time: Duration) {
        let seconds = time.whole_seconds();
        self.run(&format!(
            "SET session_replication_role = replica;
            UPDATE jobs SET created_at = created_at - interval '{seconds} s', next_at = next_at - interval '{seconds} s',
                done_at = done_at - interval '{seconds} s',
                data = CASE WHEN data ? 'asked_again' THEN data || jsonb_build_object('asked_again',
                    (data ->> 'asked_again')::float8 - {seconds}) ELSE data END;
            UPDATE silent_lines SET since = since - interval '{seconds} s', next_at = next_at - interval '{seconds} s',
                new_at = new_at - interval '{seconds} s'"
        ))
        .await;
    }

    /// Tries it if its time has come, and this comes of it. Whether it was tried.
    async fn tries(&mut self, met: hallkeep_core::Met) -> bool {
        let store = &self.setup.fixture.store;
        let mut all = store.take_jobs(&Doing::default(), now()).await.unwrap();
        let Some(job) = all.pop() else {
            return false;
        };
        store
            .job_failed(&job, met, "No list.", now())
            .await
            .unwrap();
        self.tries += 1;
        true
    }

    async fn begins(&mut self) {
        self.run("DELETE FROM jobs; DELETE FROM silent_lines").await;
        self.tries = 0;
        self.asks().await;
        self.is_due().await;
    }

    async fn has_one_of_the_night(&self) {
        let a = self.setup.a();
        self.run(&format!(
            "INSERT INTO jobs (id, organization_id, kind, app_id, key)
            VALUES (gen_random_uuid(), '{0}', 'read_accounts', '{1}', 'read_accounts {1} each night')",
            a.organization, a.app
        ))
        .await;
        self.is_due().await;
    }

    /// The clock of Postgres can be ahead of ours, and what begins by it is not due yet then.
    async fn is_due(&self) {
        self.goes_by(Duration::SECOND).await;
    }

    /// Both are begun anew and under way at once, as where the app answered until now: the asked one and that of the night.
    async fn both_under_way(&mut self) -> [Job; 2] {
        self.begins().await;
        self.has_one_of_the_night().await;
        let store = &self.setup.fixture.store;
        let all = store.take_jobs(&Doing::default(), now()).await.unwrap();
        let of_the_night = self.of_the_night().await;
        let (night, asked): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|job| job.id.as_uuid().to_string() == of_the_night);
        let both: Vec<_> = asked.into_iter().chain(night).collect();
        both.try_into().ok().expect("both are under way")
    }

    async fn of_the_night(&self) -> String {
        let id = "SELECT id FROM jobs WHERE key LIKE '% each night'";
        self.setup.value(id).await
    }

    async fn fails(&self, job: &Job, met: hallkeep_core::Met, why: &str) {
        let failed = self.setup.fixture.store.job_failed(job, met, why, now());
        failed.await.unwrap();
    }

    /// What the page says of the asked one.
    async fn trouble(&self) -> Option<String> {
        let (store, setup) = (&self.setup.fixture.store, self.setup);
        let look = store.last_look(&setup.by, &setup.app).await.unwrap();
        look.under_way.unwrap().trouble
    }

    /// Over this time, with somebody who presses every ten seconds or nobody.
    async fn tries_in(&mut self, time: Duration, met: hallkeep_core::Met, presses: bool) -> u32 {
        let before = self.tries;
        // What the steps themselves take has gone by as well, or a slow machine would come out behind the end.
        let begun = std::time::Instant::now();
        let mut gone = Duration::ZERO;
        loop {
            let left = time - gone - begun.elapsed();
            let step = left.min(Duration::seconds(10));
            if step < Duration::SECOND {
                break;
            }
            if presses {
                self.asks().await;
            }
            self.tries(met).await;
            self.goes_by(step).await;
            gone += Duration::seconds(step.whole_seconds());
        }
        self.tries - before
    }
}

/// Whoever asks again has a look that waits for its next try tried within a minute, whatever it waits for.
#[tokio::test]
async fn asking_again_has_a_look_that_waits_tried_within_a_minute() {
    use hallkeep_core::Met;
    let setup = Setup::new().await;
    let mut looks = Looks {
        setup: &setup,
        tries: 0,
    };
    let minute = Duration::MINUTE;
    for met in [Met::Silence, Met::Doubt, Met::Refusal] {
        looks.begins().await;
        // By then the next try is a quarter of an hour away, or more.
        looks.tries_in(Duration::minutes(22), met, false).await;
        looks.goes_by(minute).await;
        assert_eq!(looks.tries_in(minute, met, false).await, 0, "{met:?}");
        looks.asks().await;
        let look = setup.fixture.store.last_look(&setup.by, &setup.app);
        let look = look.await.unwrap();
        assert_eq!(look.under_way.unwrap().trouble, None, "{met:?}");
        assert!(looks.tries(met).await, "{met:?}");
        // That was one try, and the next waits for as long as it would have without it.
        looks.goes_by(minute).await;
        assert_eq!(
            looks.tries_in(Duration::minutes(10), met, false).await,
            0,
            "{met:?}"
        );
    }
}

/// The look of the night waits for the same app, and a silent one is tried for one of the two at a time. Whoever asks has
/// it tried all the same, no more than once a minute, reads afterwards why nothing came, and leaves the other as it is.
#[tokio::test]
async fn asking_again_has_an_app_tried_where_the_look_of_the_night_waits_too() {
    use hallkeep_core::Met;
    let setup = Setup::new().await;
    let mut looks = Looks {
        setup: &setup,
        tries: 0,
    };
    looks.begins().await;
    looks.has_one_of_the_night().await;
    looks
        .tries_in(Duration::minutes(30), Met::Silence, false)
        .await;
    for ask in 1..=6 {
        let tries = looks
            .tries_in(Duration::minutes(2), Met::Silence, true)
            .await;
        assert!((1..=3).contains(&tries), "{ask}: {tries}");
        // Once nobody asks any more and it was tried, the page says why it waits.
        looks.goes_by(Duration::minutes(1)).await;
        looks.tries(Met::Silence).await;
        assert_eq!(looks.trouble().await.as_deref(), Some("No list."), "{ask}");
    }
    let tries = looks.tries_in(Duration::HOUR, Met::Silence, true).await;
    assert!((50..=64).contains(&tries), "{tries}");
}

/// The page says what came of the last try, whichever of the two it was for, and that of the night keeps its own reason.
#[tokio::test]
async fn why_an_app_is_not_tried_is_said_of_the_last_try() {
    use hallkeep_core::Met;
    let setup = Setup::new().await;
    let mut looks = Looks {
        setup: &setup,
        tries: 0,
    };
    let [asked, night] = looks.both_under_way().await;
    looks.fails(&asked, Met::Silence, "No answer.").await;
    assert_eq!(looks.trouble().await.as_deref(), Some("No answer."));
    let busy = Met::Busy(Duration::HOUR);
    looks.fails(&night, busy, "It asked for time.").await;
    assert_eq!(looks.trouble().await.as_deref(), Some("It asked for time."));

    let [asked, night] = looks.both_under_way().await;
    looks.fails(&night, Met::Silence, "No answer.").await;
    looks.fails(&asked, busy, "It asked for time.").await;
    let of_the_night = "SELECT last_error FROM jobs WHERE key LIKE '% each night'";
    assert_eq!(setup.value(of_the_night).await, "No answer.");
}

/// Two that fail at the same moment do not wait for each other.
#[tokio::test]
async fn both_looks_at_an_app_can_fail_at_once() {
    use hallkeep_core::Met;
    let setup = Setup::new().await;
    let mut looks = Looks {
        setup: &setup,
        tries: 0,
    };
    for _ in 0..40 {
        let [asked, night] = looks.both_under_way().await;
        tokio::join!(
            looks.fails(&asked, Met::Silence, "No answer."),
            looks.fails(&night, Met::Silence, "No answer."),
        );
    }
    // Only when its connections are closed are the counts sure to be there.
    let store = &setup.fixture.store;
    store.pool.close().await;
    store.changing.pool.close().await;
    let deadlocks = "SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()";
    assert_eq!(setup.value(deadlocks).await, "0");
}

/// Where somebody else has the asked one in hand, that of the night fails without it and without waiting. The next ask has
/// the app tried all the same.
#[tokio::test]
async fn whoever_asks_again_is_heard_where_no_reason_could_be_written() {
    use hallkeep_core::Met;
    use sqlx::Connection;
    let setup = Setup::new().await;
    let store = &setup.fixture.store;
    let mut looks = Looks {
        setup: &setup,
        tries: 0,
    };
    looks.begins().await;
    looks.has_one_of_the_night().await;
    looks
        .tries_in(Duration::minutes(30), Met::Silence, false)
        .await;
    // The two take turns, so by the second ask at the latest it is tried for that of the night.
    let of_the_night = looks.of_the_night().await;
    let mut night = None;
    for _ in 0..2 {
        looks.asks().await;
        looks.goes_by(Duration::MINUTE).await;
        let mut taken = store.take_jobs(&Doing::default(), now()).await.unwrap();
        let job = taken.pop().unwrap();
        if job.id.as_uuid().to_string() == of_the_night {
            night = Some(job);
            break;
        }
        looks.fails(&job, Met::Silence, "No answer.").await;
        looks.goes_by(Duration::MINUTE).await;
    }
    let night = night.unwrap();
    let mut other = setup.fixture.database.superuser().await;
    let mut holds = other.begin().await.unwrap();
    let asked = "SELECT FROM jobs WHERE key = line AND done_at IS NULL FOR NO KEY UPDATE";
    sqlx::query(asked).execute(&mut *holds).await.unwrap();
    looks.fails(&night, Met::Silence, "No answer.").await;
    holds.rollback().await.unwrap();
    assert_eq!(looks.trouble().await, None);

    looks.goes_by(Duration::MINUTE).await;
    assert!(!looks.tries(Met::Silence).await);
    looks.asks().await;
    assert!(looks.tries(Met::Silence).await);
}

/// Nothing of the look of the night is changed by whoever asks.
#[tokio::test]
async fn whoever_asks_again_leaves_the_look_of_the_night_alone() {
    use hallkeep_core::Met;
    let setup = Setup::new().await;
    let mut looks = Looks {
        setup: &setup,
        tries: 0,
    };
    looks.run("DELETE FROM jobs").await;
    looks.has_one_of_the_night().await;
    // It failed by itself, so its next try is far away.
    looks
        .tries_in(Duration::minutes(22), Met::Doubt, false)
        .await;
    let of_the_night = "SELECT concat_ws(' ', attempts, next_at, last_error, data) FROM jobs
        WHERE key LIKE '% each night'";
    let before = setup.value(of_the_night).await;
    assert!(before.contains("No list."), "{before}");
    looks.asks().await;
    assert!(looks.tries(Met::Doubt).await);
    // The second of these finds that of the night alone, since the other was asked for right now.
    looks.asks().await;
    looks.asks().await;
    assert_eq!(setup.value(of_the_night).await, before);
}

/// However often somebody asks, the app is asked about once a minute at most.
#[tokio::test]
async fn whoever_goes_on_asking_has_a_look_tried_once_a_minute_at_most() {
    use hallkeep_core::Met;
    let setup = Setup::new().await;
    let mut looks = Looks {
        setup: &setup,
        tries: 0,
    };
    for met in [Met::Silence, Met::Doubt, Met::Refusal, Met::Never] {
        looks.begins().await;
        let hour = Duration::HOUR;
        let tries = looks.tries_in(hour, met, true).await;
        assert!((50..=64).contains(&tries), "{met:?}: {tries}");
    }
}

/// An app that asked to be left alone for an hour is, whoever asks, and however old the look is.
#[tokio::test]
async fn whoever_asks_again_shortens_no_wait_that_the_app_asked_for() {
    use hallkeep_core::Met;
    let setup = Setup::new().await;
    let mut looks = Looks {
        setup: &setup,
        tries: 0,
    };
    for (age, waits) in [(1, 60), (23 * 60 + 30, 60), (1, 3)] {
        looks.begins().await;
        looks.goes_by(Duration::minutes(age)).await;
        let busy = Met::Busy(Duration::minutes(waits));
        assert!(looks.tries(busy).await);
        let early = Duration::minutes(waits) - Duration::seconds(20);
        assert_eq!(looks.tries_in(early, busy, true).await, 0, "{age} {waits}");
        // Nor is it said to come while it waits for that.
        if waits == 60 {
            looks.begins().await;
            assert!(looks.tries(busy).await);
            looks.goes_by(Duration::seconds(5)).await;
            looks.asks().await;
            let look = setup.fixture.store.last_look(&setup.by, &setup.app);
            let trouble = look.await.unwrap().under_way.unwrap().trouble;
            assert_eq!(trouble.as_deref(), Some("No list."));
        }
    }
}

/// One that is under way is left to whoever does it, for as long as that takes.
#[tokio::test]
async fn whoever_asks_again_has_no_look_done_twice_at_once() {
    let setup = Setup::new().await;
    let store = &setup.fixture.store;
    let mut looks = Looks {
        setup: &setup,
        tries: 0,
    };
    for met in [hallkeep_core::Met::Silence, hallkeep_core::Met::Doubt] {
        looks.begins().await;
        assert!(looks.tries(met).await);
        looks.goes_by(Duration::minutes(1)).await;
        let job = store.take_jobs(&Doing::default(), now()).await.unwrap();
        assert_eq!(job.len(), 1, "{met:?}");
        for _ in 0..3 {
            looks.goes_by(Duration::seconds(70)).await;
            looks.asks().await;
            assert!(!looks.tries(met).await, "{met:?}");
            assert!(store.hold_job(&job[0], now()).await.unwrap(), "{met:?}");
        }
    }
}

/// A look whose tries are over says when that was and why, until somebody asks again, the list was read or the app is
/// connected otherwise.
#[tokio::test]
async fn a_look_that_was_given_up_says_when_and_why() {
    let setup = Setup::new().await;
    let (store, a) = (&setup.fixture.store, setup.a());
    let look = async || store.last_look(&setup.by, &setup.app).await.unwrap();
    let ends = async || {
        setup
            .fixture
            .database
            .run("DELETE FROM jobs; DELETE FROM silent_lines")
            .await;
        store.ask_for_preview(&setup.by, &setup.app).await.unwrap();
        assert_eq!(look().await.ended, None);
        let soon = now() + Duration::seconds(5);
        let job = store
            .take_jobs(&Doing::default(), soon)
            .await
            .unwrap()
            .remove(0);
        let job = Job {
            created_at: now() - Duration::days(1),
            ..job
        };
        let failed = store.job_failed(&job, hallkeep_core::Met::Silence, "No answer.", now());
        assert_eq!(failed.await.unwrap().unwrap().again_at, None);
        let is = look().await;
        assert_eq!(is.under_way, None);
        let ended = is.ended.unwrap();
        assert_eq!(ended.why, "No answer.");
        assert!(now() - ended.at < Duration::MINUTE);
    };
    ends().await;
    // Of another organization nobody reads it.
    let b = &setup.fixture.b;
    let elsewhere = store
        .last_look(&Acting::operator(b.organization), &Ref::Id(b.app))
        .await;
    assert_eq!(elsewhere.unwrap().ended, None);
    store.ask_for_preview(&setup.by, &setup.app).await.unwrap();
    assert_eq!(look().await.ended, None);
    ends().await;
    setup.keep(&[(a.member.membership, Kind::Match)]).await;
    assert_eq!(look().await.ended, None);
    ends().await;
    let change = ConnectionChange {
        closing: Some(hallkeep_core::provisioning::Closing::Delete),
        ..ConnectionChange::default()
    };
    let changed = store.change_provisioning(&setup.by, &setup.app, None, &change);
    changed.await.unwrap();
    assert_eq!(look().await.ended, None);
    ends().await;
    let long_ago = "SET session_replication_role = replica; UPDATE jobs SET done_at = now() - interval '8 days'";
    setup.fixture.database.run(long_ago).await;
    assert_eq!(look().await.ended, None);
}

/// What was read with a connection is of that connection. One that Hallkeep reads by itself takes away none that
/// somebody may be looking at.
#[tokio::test]
async fn what_was_read_before_a_change_is_not_kept() {
    let setup = Setup::new().await;
    let (store, a) = (&setup.fixture.store, setup.a());
    let of = (a.organization, a.app);
    let with = store.connection_of(of.0, of.1).await.unwrap().unwrap();
    let by_itself = NewPreview {
        print: [1; 32],
        asked_by: None,
        unread: 0,
        left_out: Vec::new(),
        lines: Vec::new(),
    };
    let id = setup.keep(&[]).await;
    assert_eq!(store.keep_preview(of, &with, &by_itself).await, Ok(true));
    assert_eq!(setup.agree(id, Part::Usual).await, Ok(()));

    let closing = ConnectionChange {
        closing: Some(hallkeep_core::provisioning::Closing::Delete),
        ..ConnectionChange::default()
    };
    let token = ConnectionChange {
        token: Some(SealedToken(vec![9])),
        ..ConnectionChange::default()
    };
    for change in [closing, token] {
        let with = store.connection_of(of.0, of.1).await.unwrap().unwrap();
        let changed = store.change_provisioning(&setup.by, &setup.app, None, &change);
        changed.await.unwrap();
        assert_eq!(store.keep_preview(of, &with, &by_itself).await, Ok(false));
    }
}

/// Each statement has four seconds. An app can have 20,000 accounts, and as many can be nobody's here. Nothing says to
/// Postgres how many rows there are, since they were written a moment ago.
#[tokio::test]
async fn a_yes_for_twenty_thousand_is_in_time() {
    let setup = Setup::new().await;
    let (store, a) = (&setup.fixture.store, setup.a());
    let fill = format!(
        "CREATE TABLE public.many AS SELECT gen_random_uuid() AS person, gen_random_uuid() AS member
            FROM generate_series(1, 20000);
        INSERT INTO people (id, name) SELECT person, 'Many' FROM public.many;
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT member, '{0}', person, 'Many', member || '@example.com' FROM public.many;
        INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT '{0}', '{1}', member FROM public.many",
        a.organization, a.group
    );
    setup.fixture.database.run(&fill).await;
    let of = (a.organization, a.app);
    let there = store.who_is_to_read(of.0, of.1).await.unwrap();
    assert!(there.len() > 20_000);
    let line = |member| Line {
        member,
        kind: member.map_or(Kind::OfNobody, |_| Kind::Match),
        step: Some("{}".to_owned()),
        used: StillUsed::No,
        not_theirs: Vec::new(),
    };
    let theirs = there
        .iter()
        .map(|one| line(Some((one.known.member, one.side))));
    let new = NewPreview {
        print: [7; 32],
        asked_by: None,
        unread: 0,
        left_out: Vec::new(),
        lines: theirs
            .chain(std::iter::repeat_n(line(None), 20_000))
            .collect(),
    };
    let with = store.connection_of(of.0, of.1).await.unwrap().unwrap();
    assert_eq!(store.keep_preview(of, &with, &new).await, Ok(true));
    let look = store.last_look(&setup.by, &setup.app).await.unwrap();
    let id = look.last.unwrap().id;
    assert_eq!(setup.agree(id, Part::Usual).await, Ok(()));
    let agreed = "SELECT count(*) FROM app_accounts WHERE waits ? 'agreed'";
    assert_eq!(setup.value(agreed).await, there.len().to_string());
    let change = ConnectionChange {
        closing: Some(hallkeep_core::provisioning::Closing::Delete),
        ..ConnectionChange::default()
    };
    let changed = store.change_provisioning(&setup.by, &setup.app, None, &change);
    changed.await.unwrap();
    assert_eq!(setup.value(agreed).await, "0");
}

/// Refusal R40. What was read, and every yes to it, is of one address with its path, one token, one way of closing and
/// one answer to whether both names are needed. What concerns none of it takes nothing away.
#[tokio::test]
async fn a_yes_is_to_the_connection_that_was_looked_at() {
    use hallkeep_core::provisioning::{Closing, ExternalIds, Ways};
    for what in ["nights", "path", "token", "closing", "ways", "names"] {
        let mut change = ConnectionChange::default();
        match what {
            "nights" => change.puts_right = Some(true),
            "path" => change.address = Some("https://wiki.example.com/scim/two".to_owned()),
            "closing" => change.closing = Some(Closing::Delete),
            "ways" => {
                change.ways = Some(Ways {
                    external_ids: ExternalIds::NotKept,
                    ..Ways::default()
                });
            }
            _ => {}
        }
        if matches!(what, "path" | "token") {
            change.token = Some(SealedToken(vec![9]));
        }
        let setup = Setup::new().await;
        let (store, a) = (&setup.fixture.store, setup.a());
        let id = setup
            .keep(&[
                (a.member.membership, Kind::Delete),
                (a.admin.membership, Kind::Match),
            ])
            .await;
        setup.agree(id, Part::Usual).await.unwrap();
        if what == "names" {
            let change = AppChange {
                needs_full_name: Some(true),
                ..AppChange::default()
            };
            let changed = store.change_app(&setup.by, &setup.app, None, &change, now());
            changed.await.unwrap();
        } else {
            let changed = store.change_provisioning(&setup.by, &setup.app, None, &change);
            changed.await.unwrap();
        }
        // As if it had been said yes to again.
        let on = "UPDATE provisioning SET agreed_at = now(), stopped = NULL";
        setup.fixture.database.run(on).await;
        if what == "path" {
            // Another place, so nothing is known of the accounts there, and no yes is left to any.
            let known = format!(
                "SELECT count(*) FROM app_accounts WHERE app_id = '{}'",
                a.app
            );
            assert_eq!(setup.fixture.database.value(known).await, "0");
            assert_eq!(setup.agree(id, Part::Deletions).await, old());
            continue;
        }
        let stays = what == "nights";
        let agreed = if stays { "agreed" } else { "step" };
        assert_eq!(
            setup.beside().await,
            format!("admin: {agreed}, member: step, shared: {agreed}"),
            "{what}"
        );
        let expected = if stays { Ok(()) } else { old() };
        assert_eq!(setup.agree(id, Part::Deletions).await, expected, "{what}");
    }
}

/// Refusal R40. Neither while it is not known whether a new token leads to the same app, nor before the app is on.
#[tokio::test]
async fn a_yes_counts_only_for_an_app_that_is_known_to_be_the_same() {
    let setup = Setup::new().await;
    let robin = setup.a().member.membership;
    let id = setup.keep(&[(robin, Kind::Delete)]).await;
    let state = async |sql: &str| {
        let sql = format!("SET session_replication_role = replica; UPDATE provisioning SET {sql}");
        setup.fixture.database.run(&sql).await;
    };
    state("agreed_at = now(), stopped = 'new_token'").await;
    assert_eq!(setup.agree(id, Part::Usual).await, old());
    state("stopped = NULL").await;
    setup.agree(id, Part::Usual).await.unwrap();
    for not_on in [
        "agreed_at = NULL",
        "agreed_at = now(), stopped = 'new_token'",
    ] {
        state(not_on).await;
        assert_eq!(setup.agree(id, Part::Deletions).await, old(), "{not_on}");
    }
    state("agreed_at = now(), stopped = NULL").await;
    assert_eq!(setup.agree(id, Part::Deletions).await, Ok(()));
}

/// Refusal R40. A key for one app reads the lines of that one, whichever preview it names.
#[tokio::test]
async fn the_lines_of_a_preview_are_read_with_its_own_app() {
    let setup = Setup::new().await;
    let store = &setup.fixture.store;
    let id = setup.keep(&[]).await;
    let another = store.add_app(&setup.by, &app(), None, now()).await.unwrap();
    let another = Ref::Id(another.into_inner().id);
    let of = async |app: &Ref<AppId>| {
        let lines = store.preview_lines(&setup.by, app, id, None, 0, 100).await;
        lines.unwrap().len()
    };
    assert_ne!(of(&setup.app).await, 0);
    assert_eq!(of(&another).await, 0);
}
