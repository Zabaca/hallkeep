use std::time::Instant;

use hallkeep_core::provisioning::{
    AccountThere, AsksPeople, Closing, ConnectionChange, Provisioning, SealedToken,
    Side as Settles, StillUsed, Stopped, Ways,
};
use hallkeep_core::{
    Acting, ApprovalFailure, Doing, Failure, Invitations, Jobs, Management, MemberChange, Met,
    NotAllowed, Organizations, Ref, Risk, Role, Thing, Whose, Work,
};
use time::Duration;

use super::*;
use crate::error::Error;
use crate::manage::tests::{agent, inside};
use crate::testing::{Fixture, Side, end_membership};

const HERE: &str = "https://app.example.com/scim/v2";

/// Work waits from when the database says it was queued, and its clock can be a little ahead.
fn soon() -> OffsetDateTime {
    OffsetDateTime::now_utc() + Duration::seconds(5)
}

fn token(is: u8) -> ConnectionChange {
    ConnectionChange {
        token: Some(SealedToken(vec![is])),
        ..ConnectionChange::default()
    }
}

/// An app that is connected, to which somebody has said yes. Everybody shows an address that they said is theirs.
struct Setup {
    fixture: Fixture,
    by: Acting,
}

impl Setup {
    async fn new() -> Self {
        let fixture = Fixture::create().await;
        let sql = "SET session_replication_role = replica;
            DELETE FROM provisioning; DELETE FROM app_accounts; DELETE FROM jobs; DELETE FROM told_addresses;
            UPDATE memberships m SET address = e.address, address_said = true FROM person_emails e
                WHERE e.person_id = m.person_id AND m.ended_at IS NULL";
        fixture.database.run(sql).await;
        let by = inside(&fixture.store, &fixture.a, &fixture.a.admin).await;
        let setup = Self { fixture, by };
        setup
            .connect(ConnectionChange {
                address: Some(HERE.to_owned()),
                ..token(1)
            })
            .await;
        let agree = "UPDATE provisioning SET agreed_at = now()";
        setup.fixture.database.run(agree).await;
        setup
    }

    fn store(&self) -> &Store {
        &self.fixture.store
    }

    fn a(&self) -> &Side {
        &self.fixture.a
    }

    /// The workspace there is the organization's alone after that, as somebody has said.
    async fn connect(&self, change: ConnectionChange) -> State {
        let app = Ref::Id(self.a().app);
        let changed = self
            .store()
            .change_provisioning(&self.by, &app, None, &change);
        let state = changed.await.unwrap().state;
        self.said_whose(true).await;
        state
    }

    async fn is_said_whose(&self) -> bool {
        let with = self
            .store()
            .connection_of(self.a().organization, self.a().app);
        with.await.unwrap().unwrap().own_workspace
    }

    async fn said_whose(&self, is_said: bool) {
        let say =
            format!("UPDATE provisioning SET own_workspace = {is_said}, said_by_owner = {is_said}");
        self.fixture.database.run(say).await;
    }

    /// What everything that changes who can open the app does.
    async fn begin(&self) {
        let own = self.a().organization;
        let begun = self.store().in_organization(own, |mut tx| async move {
            tx.begin_finds(own.as_uuid(), None, None).await?;
            Ok((tx, ()))
        });
        begun.await.unwrap();
    }

    async fn value(&self, sql: &str) -> String {
        self.fixture.database.value(sql).await
    }

    async fn take(&self) -> Vec<Job> {
        let taken = self.store().take_jobs(&Doing::default(), soon()).await;
        taken.unwrap()
    }

    async fn find(&self, job: &Job) {
        let Work::FindAccounts { changed } = &job.work else {
            panic!("{:?}", job.work)
        };
        let found = self.store().find_accounts(
            job,
            self.a().organization,
            self.a().app,
            changed,
            OffsetDateTime::now_utc(),
        );
        found.await.unwrap();
    }

    /// Does what looks for who differs, until nothing of it is left, and gives the names of those who are queued.
    async fn found(&self) -> Vec<String> {
        while let Some(job) = self.take_one("find_accounts").await {
            self.find(&job).await;
        }
        self.queued().await
    }

    async fn queued(&self) -> Vec<String> {
        let names = "SELECT coalesce(string_agg(split_part(j.kind, '_', 1) || ' ' || m.name, ', '
                ORDER BY j.kind, m.name), '')
            FROM jobs j JOIN memberships m ON m.id = j.membership_id WHERE j.done_at IS NULL";
        let names = self.value(names).await;
        let names = names.split(", ").filter(|name| !name.is_empty());
        names.map(str::to_owned).collect()
    }

    /// Takes one of this kind and leaves the others as they were.
    async fn take_one(&self, kind: &str) -> Option<Job> {
        let others = format!(
            "UPDATE jobs SET next_at = next_at + interval '10 years'
            WHERE kind <> '{kind}' AND done_at IS NULL"
        );
        self.fixture.database.run(others).await;
        let mut doing = Doing::default();
        let mut taken = self.store().take_jobs(&doing, soon()).await.unwrap();
        let one = (!taken.is_empty()).then(|| taken.remove(0));
        for one in &taken {
            doing.begins(&one.line, soon());
        }
        let back = format!(
            "UPDATE jobs SET next_at = next_at - interval '10 years'
            WHERE kind <> '{kind}' AND done_at IS NULL"
        );
        self.fixture.database.run(back).await;
        for one in taken {
            let sql = format!(
                "UPDATE jobs SET attempts = attempts - 1, next_at = now() WHERE id = '{}'",
                one.id.as_uuid()
            );
            self.fixture.database.run(sql).await;
        }
        one
    }

    async fn read(&self, member: MembershipId) -> ToSettle {
        let (own, app) = (self.a().organization, self.a().app);
        let read = self.store().to_settle(own, app, member).await;
        read.unwrap().unwrap()
    }

    async fn end(&self, job: &Job, was: &ToSettle) -> bool {
        let settled = Settled {
            side: was.should.side(),
            account: None,
            waits: None,
        };
        let of = (self.a().organization, self.a().app);
        let now = OffsetDateTime::now_utc();
        let ended = self.store().end_settling(job, of, was, Some(&settled), now);
        ended.await.unwrap()
    }

    /// Settles all who are queued, as whoever asks the app does.
    async fn settle_all(&self) {
        self.found().await;
        for kind in ["close_account", "settle_account"] {
            while let Some(job) = self.take_one(kind).await {
                let was = self.read(of(&job)).await;
                assert!(self.end(&job, &was).await);
            }
        }
    }

    async fn keep(&self, was: &ToSettle, found: Found<'_>) -> bool {
        let (own, app) = (self.a().organization, self.a().app);
        let kept = self.store().keep_found(own, app, was, found);
        kept.await.unwrap()
    }

    async fn keep_said(&self, member: MembershipId, id: &str, other_id: Option<&str>) {
        let (own, app) = (self.a().organization, self.a().app);
        let at = self.store().connection_of(own, app).await.unwrap().unwrap();
        let is = KnownAccount {
            member,
            id: Some(id.to_owned()),
            known_as: Vec::new(),
            other_id: other_id.map(str::to_owned),
            not_theirs: Vec::new(),
        };
        let kept = self.store().keep_account(own, app, &at, &is);
        kept.await.unwrap();
    }

    /// Whose account this is.
    async fn has(&self, id: &str) -> String {
        let whose = format!(
            "SELECT coalesce(string_agg(m.name, ' '), '') FROM app_accounts k
            JOIN memberships m ON m.id = k.membership_id WHERE k.account_id = '{id}'"
        );
        self.value(&whose).await
    }
}

fn of(job: &Job) -> MembershipId {
    match job.work {
        Work::SettleAccount { member } | Work::CloseAccount { member } => member,
        _ => panic!("{:?}", job.work),
    }
}

const NOBODY: [&str; 0] = [];

/// Whoever can open the app and whose address may be told has an account, and nobody else.
#[tokio::test]
async fn whoever_differs_is_found_once_and_again_when_something_changes() {
    let setup = Setup::new().await;
    let (store, a, by) = (setup.store(), setup.a(), &setup.by);
    let app = Ref::Id(a.app);
    // Not whoever has left, who never had one here.
    let all = ["settle admin", "settle member", "settle shared"];
    assert_eq!(setup.found().await, all);
    assert_eq!(setup.found().await, all);
    setup.settle_all().await;
    assert_eq!(setup.found().await, NOBODY);

    // An app that is turned off closes nobody's account, and whoever leaves meanwhile is found all the same.
    let off = hallkeep_core::AppChange {
        enabled: Some(false),
        ..hallkeep_core::AppChange::default()
    };
    let now = OffsetDateTime::now_utc();
    store.change_app(by, &app, None, &off, now).await.unwrap();
    assert_eq!(setup.found().await, NOBODY);
    end_membership(store, by, a.shared.membership)
        .await
        .unwrap();
    assert_eq!(setup.found().await, ["close shared"]);
    setup.settle_all().await;

    let group = Ref::Id(a.group);
    let member = a.member.membership;
    store.remove_from_group(by, &group, member).await.unwrap();
    assert_eq!(setup.found().await, ["close member"]);
    // It was not done yet when they came back, and one person has one job.
    store.add_to_group(by, &group, member).await.unwrap();
    assert_eq!(setup.found().await, ["settle member"]);
    setup.settle_all().await;

    let change = MemberChange {
        name: Some("Robin".to_owned()),
        ..MemberChange::default()
    };
    store
        .change_person(by, member, None, &change)
        .await
        .unwrap();
    assert_eq!(setup.found().await, ["settle Robin"]);
    setup.settle_all().await;
    assert_eq!(setup.found().await, NOBODY);

    // Another address is not said to be theirs, so it is neither: nobody is made, changed or closed.
    let change = MemberChange {
        address: Some("other@example.com".to_owned()),
        ..MemberChange::default()
    };
    store
        .change_person(by, member, None, &change)
        .await
        .unwrap();
    assert_eq!(setup.found().await, NOBODY);
    setup
        .fixture
        .joined_with(member, "member@example.com")
        .await;
    setup.begin().await;
    assert_eq!(setup.found().await, ["settle Robin"]);
}

/// The next look comes by itself, whatever came between, and there is one of it.
#[tokio::test]
async fn it_is_looked_at_each_hour() {
    let setup = Setup::new().await;
    let waits =
        "SELECT coalesce(string_agg(round(extract(epoch FROM next_at - now()) / 600)::text, ' '), '')
        FROM jobs WHERE kind = 'find_accounts' AND done_at IS NULL";
    for _ in 0..3 {
        setup.found().await;
        assert_eq!(setup.value(waits).await, "6");
        let sql =
            "UPDATE jobs SET next_at = now() WHERE kind = 'find_accounts' AND done_at IS NULL";
        setup.fixture.database.run(sql).await;
    }
    // Several changes are one look.
    let own = setup.a().organization;
    let mut tx = setup
        .store()
        .begin(InOrganization::from(own))
        .await
        .unwrap();
    for _ in 0..5 {
        tx.begin_finds(own.as_uuid(), None, None).await.unwrap();
    }
    tx.commit().await.unwrap();
    let job = setup.take_one("find_accounts").await.unwrap();
    setup.find(&job).await;
    assert_eq!(setup.value(waits).await, "6");
    // One that another copy has by now does nothing.
    let done = "SELECT count(*)::text FROM jobs WHERE done_at IS NOT NULL";
    let before = setup.value(done).await;
    setup.find(&job).await;
    assert_eq!(setup.value(done).await, before);
}

/// Nothing is looked at while the organization has ended. Once it is brought back it is, at once and each hour.
#[tokio::test]
async fn it_is_looked_at_again_in_one_that_is_brought_back() {
    let setup = Setup::new().await;
    setup.settle_all().await;
    let waits = "SELECT count(*)::text FROM jobs WHERE kind = 'find_accounts' AND done_at IS NULL";
    assert_eq!(setup.value(waits).await, "1");
    let own = setup.a().organization;
    let operator = Acting::operator(own);
    let name = format!("SELECT name FROM organizations WHERE id = '{own}'");
    let name = setup.value(&name).await;
    let ended = setup.store().end_organization(&operator, &name);
    ended.await.unwrap();
    assert_eq!(setup.value(waits).await, "0");

    let back = setup.store().bring_back(&operator).await.unwrap();
    assert!(back.is_some());
    let job = setup.take_one("find_accounts").await.unwrap();
    setup.find(&job).await;
    let hourly = format!("{waits} AND next_at > now() + interval '50 minutes'");
    assert_eq!(setup.value(&hourly).await, "1");
}

/// Each change is followed, also one that comes while the job on the same person is under way.
#[tokio::test]
async fn a_change_in_the_middle_of_the_work_on_somebody_is_not_lost() {
    let setup = Setup::new().await;
    let (store, a, by) = (setup.store(), setup.a(), &setup.by);
    let (group, member) = (Ref::Id(a.group), a.member.membership);
    setup.settle_all().await;
    store.remove_from_group(by, &group, member).await.unwrap();
    setup.found().await;
    let job = setup.take_one("close_account").await.unwrap();
    let was = setup.read(member).await;
    assert_eq!(was.should, ShouldBe::HaveNone);

    store.add_to_group(by, &group, member).await.unwrap();
    // Not found yet, so nothing says so. It is when it is found, before the job ends or after.
    setup.found().await;
    assert!(!setup.end(&job, &was).await);
    assert_eq!(setup.queued().await, ["settle member"]);
    let was = setup.read(member).await;
    assert!(matches!(was.should, ShouldBe::Have(_)));
    assert!(setup.end(&job, &was).await);
    assert_eq!(setup.found().await, NOBODY);

    store.remove_from_group(by, &group, member).await.unwrap();
    setup.found().await;
    let job = setup.take_one("close_account").await.unwrap();
    let was = setup.read(member).await;
    store.add_to_group(by, &group, member).await.unwrap();
    assert!(setup.end(&job, &was).await);
    assert_eq!(setup.found().await, ["settle member"]);

    // Of a job that another copy has taken since, nothing is written.
    let job = setup.take_one("settle_account").await.unwrap();
    let was = setup.read(member).await;
    let taken = format!(
        "UPDATE jobs SET attempts = attempts + 1 WHERE id = '{}'",
        job.id.as_uuid()
    );
    setup.fixture.database.run(taken).await;
    assert!(setup.end(&job, &was).await);
    assert_eq!(setup.queued().await, ["settle member"]);
    assert!(
        !store
            .hold_job(&job, OffsetDateTime::now_utc())
            .await
            .unwrap()
    );
    let mut now = job;
    now.attempts += 1;
    assert!(
        store
            .hold_job(&now, OffsetDateTime::now_utc())
            .await
            .unwrap()
    );
}

/// Refusal R40. What was found by itself never stands above what a person said, however late it comes.
#[tokio::test]
async fn what_comes_late_takes_no_account_from_whom_a_person_gave_it() {
    let setup = Setup::new().await;
    let (robin, kim) = (setup.a().member.membership, setup.a().admin.membership);
    setup.found().await;
    let (robins, kims) = (setup.read(robin).await, setup.read(kim).await);
    // A person gives Kim an account while the work on Robin finds the same one.
    setup.keep_said(kim, "7", Some("from-elsewhere")).await;
    assert!(!setup.keep(&robins, Found::There("7")).await);
    assert!(!setup.keep(&robins, Found::Made("7")).await);
    assert!(!setup.keep(&kims, Found::Gone).await);
    assert_eq!(setup.has("7").await, "admin");
    let said = "SELECT other_id FROM app_accounts WHERE account_id = '7'";
    assert_eq!(setup.value(said).await, "from-elsewhere");
    // Nor does it bring back what was taken from Robin.
    setup.keep_said(robin, "8", None).await;
    let robins = setup.read(robin).await;
    setup.keep_said(kim, "8", None).await;
    assert!(!setup.keep(&robins, Found::There("8")).await);
    assert_eq!(setup.has("8").await, "admin");
    // Whoever it was taken from is looked at again.
    setup.settle_all().await;
    setup.keep_said(robin, "8", None).await;
    let queued = setup.found().await;
    assert_eq!(queued, ["settle admin", "settle member"]);
}

/// Refusal R40. A yes says whose an account is no more. When it is known as a third person's by then, it stays theirs.
#[tokio::test]
async fn an_account_is_handed_over_only_by_whom_the_yes_names() {
    let setup = Setup::new().await;
    let a = setup.a();
    let (robin, kim, third) = (a.member.membership, a.admin.membership, a.shared.membership);
    setup.found().await;
    let kims = setup.read(kim).await;
    setup.keep_said(third, "7", None).await;
    let names = ["office@example.com".to_owned()];
    let handed = |from| Found::HandedOver("7", &names, Some("robins"), from);
    assert!(!setup.keep(&kims, handed(robin)).await);
    assert_eq!(setup.has("7").await, "shared");
    assert!(setup.keep(&kims, handed(third)).await);
    assert_eq!(setup.has("7").await, "admin");
    assert_eq!(setup.read(third).await.known.id, None);
    let now = setup.read(kim).await.known;
    assert_eq!(now.other_id.as_deref(), Some("robins"));
    assert!(now.known_as.contains(&names[0]));
}

/// Refusal R40. That an account is one person's now ends what was said and asked of it for everybody else. A yes to
/// delete it is a question again, which nobody can answer while the later yes counts, and which is there again when that
/// comes to nothing. Once the account is theirs nobody else is asked about it, and of several accounts about the rest.
#[tokio::test]
async fn an_account_that_somebody_gets_is_asked_about_for_nobody_else() {
    let setup = Setup::new().await;
    let a = setup.a();
    let (robin, kim, third) = (a.member.membership, a.admin.membership, a.shared.membership);
    setup.found().await;
    let app = Ref::Id(a.app);
    let later = OffsetDateTime::now_utc() + Duration::hours(1);
    let deletes = json!({ "close": {
        "account": { "id": "7" }, "by": "external_id", "strange": [], "how": "delete" } });
    let gets = json!({ "step": { "unclear": { "somebody_elses": {
        "who": { "member": robin }, "account": { "id": "7" } } } } });
    let several = |ids: &[&str]| json!({ "step": { "unclear": { "several_accounts": ids } } });
    for (who, waits) in [
        (
            robin,
            json!({ "agreed": { "step": deletes, "until": later.unix_timestamp() } }),
        ),
        (kim, gets),
        (third, several(&["6", "7"])),
    ] {
        let sql = format!(
            "UPDATE app_accounts SET waits = '{waits}', waits_since = now(), seen_at = now(), seen = '{{ \"should\": \"have\" }}',
                account_id = CASE WHEN membership_id = '{robin}' THEN '7' END
            WHERE membership_id = '{who}'"
        );
        setup.fixture.database.run(&sql).await;
    }
    let asked = async || -> Vec<_> {
        let all = setup.store().accounts_that_wait(&setup.by, &app, None, 100);
        let all = all.await.unwrap().into_iter();
        all.map(|one| (one.member.id, one.read)).collect()
    };
    let waits = async |who| {
        let waits = setup.read(who).await.waits;
        waits.map(|waits| serde_json::from_str::<Value>(&waits).unwrap())
    };
    let agrees = async |yes| {
        let at = OffsetDateTime::now_utc();
        setup
            .store()
            .agree_to_accounts(&setup.by, &app, &[yes], at)
            .await
    };
    let before = asked().await;
    assert!(before.iter().all(|(who, _)| *who != robin));
    let kims = *before.iter().find(|(who, _)| *who == kim).unwrap();
    let was = setup.read(robin).await;
    agrees(kims).await.unwrap();
    // Whoever is about to delete it sees that before the request, and it is asked about with no answer meanwhile.
    assert!(!was.is_still(&setup.read(robin).await));
    let question = json!({ "step": deletes });
    assert_eq!(waits(robin).await, Some(question.clone()));
    assert!(asked().await.iter().all(|(who, _)| *who != robin));
    let run_out = format!(
        "UPDATE app_accounts SET waits = jsonb_set(waits, '{{agreed,until}}', '1') WHERE membership_id = '{kim}'"
    );
    setup.fixture.database.run(&run_out).await;
    let robins = asked().await.into_iter().find(|(who, _)| *who == robin);
    let robins = robins.unwrap();
    let counts = run_out.replace("'1'", &format!("'{}'", later.unix_timestamp()));
    setup.fixture.database.run(&counts).await;
    let old = Err(ProvisioningFailure::QuestionOld.into());
    assert_eq!(agrees(robins).await, old);

    // Another account of theirs stays a question.
    assert_eq!(waits(third).await, Some(several(&["6", "7"])));
    let was = setup.read(third).await;
    let kims = setup.read(kim).await;
    assert!(
        setup
            .keep(&kims, Found::HandedOver("7", &[], None, robin))
            .await
    );
    assert_eq!(setup.has("7").await, "admin");
    assert_eq!(waits(robin).await, None);
    assert_eq!(waits(third).await, Some(several(&["6"])));
    assert!(!was.is_still(&setup.read(third).await));
}

/// Refusal R40. An app gives an id out again. The account that it just made is Kim's, and what is still to be done
/// about Robin, who had the id before, is not done to it.
#[tokio::test]
async fn an_id_that_is_given_out_again_goes_to_whom_it_was_made_for() {
    let setup = Setup::new().await;
    let (robin, kim) = (setup.a().member.membership, setup.a().admin.membership);
    setup.keep_said(robin, "7", None).await;
    setup.found().await;
    // Of the one that had it somebody has said that it is not Kim's. What was read before that is not done.
    let before = setup.read(kim).await;
    let not_kims = r#"UPDATE app_accounts SET not_theirs = '[{ "id": "7", "pointed": [] }, { "id": "8", "pointed": [] }]'"#;
    setup.fixture.database.run(not_kims).await;
    assert!(!setup.keep(&before, Found::Made("7")).await);
    let kims = setup.read(kim).await;
    assert!(!setup.keep(&kims, Found::There("7")).await);
    assert!(setup.keep(&kims, Found::Made("7")).await);
    assert_eq!(setup.has("7").await, "admin");
    let not_theirs = setup.read(kim).await.known.not_theirs;
    assert_eq!(
        not_theirs
            .iter()
            .map(|one| one.id.as_str())
            .collect::<Vec<_>>(),
        ["8"]
    );
    assert_eq!(setup.read(robin).await.known.id, None);
}

/// Some apps have one address for all their customers, so another token can be for somebody else's accounts.
#[tokio::test]
async fn after_a_new_token_nothing_is_done_before_the_app_is_known_to_be_the_same() {
    let setup = Setup::new().await;
    let (own, app, robin) = (
        setup.a().organization,
        setup.a().app,
        setup.a().member.membership,
    );
    let store = setup.store();
    // Nobody is known in there yet, so nothing can tell whether it is the same one, and somebody has to say yes again.
    assert_eq!(setup.connect(token(2)).await, State::SettingUp);
    assert_eq!(setup.found().await, NOBODY);
    let again = "UPDATE provisioning SET agreed_at = now()";
    setup.fixture.database.run(again).await;
    setup.keep_said(robin, "7", None).await;
    let with = async || store.connection_of(own, app).await.unwrap().unwrap();
    let before = with().await;
    assert_eq!(setup.connect(token(3)).await, State::NewToken);
    assert_eq!(setup.found().await, NOBODY);
    // It stays so whatever else is changed.
    let ways = ConnectionChange {
        ways: Some(Ways {
            plain_json: true,
            ..Ways::default()
        }),
        ..ConnectionChange::default()
    };
    assert_eq!(setup.connect(ways).await, State::NewToken);
    let known = store.accounts_seen_last(own, app).await.unwrap();
    assert_eq!(known.len(), 1);
    // What was found with the token of before says nothing.
    store
        .token_was_tried(own, app, &before, true)
        .await
        .unwrap();
    assert_eq!(with().await.state, State::NewToken);
    let is = with().await;
    store.token_was_tried(own, app, &is, true).await.unwrap();
    assert_eq!(with().await.state, State::On);

    assert_eq!(setup.connect(token(4)).await, State::NewToken);
    let is = with().await;
    store.token_was_tried(own, app, &is, false).await.unwrap();
    assert_eq!(with().await.state, State::SettingUp);
    assert_eq!(setup.found().await, NOBODY);
    // What is known stays for whoever gives the right one after all.
    assert_eq!(setup.has("7").await, "member");

    // The account goes while it is not known yet whose the token is, so nothing will tell any more.
    let goes = "UPDATE provisioning SET agreed_at = now(), stopped = 'new_token';
        UPDATE app_accounts SET account_id = NULL, other_id = NULL";
    setup.fixture.database.run(goes).await;
    let ways = ConnectionChange {
        ways: Some(Ways::default()),
        ..ConnectionChange::default()
    };
    assert_eq!(setup.connect(ways).await, State::SettingUp);
}

/// A later version adds a way, and a row from before does not have it.
#[tokio::test]
async fn a_connection_from_before_there_was_a_setting_is_stopped_as_well() {
    let setup = Setup::new().await;
    let (own, app) = (setup.a().organization, setup.a().app);
    let store = setup.store();
    let sql = "UPDATE provisioning SET ways = '{\"plain_json\": true}'";
    setup.fixture.database.run(sql).await;
    let with = store.connection_of(own, app).await.unwrap().unwrap();
    let stop = async |why| {
        let stopped = store.stop_provisioning(own, app, &with, why);
        stopped.await.unwrap()
    };
    assert!(stop(Stopped::TokenRefused).await);
    assert!(!stop(Stopped::NotScim).await);
    assert_eq!(setup.found().await, NOBODY);

    // What came meanwhile is found when it goes on, also what nothing else tells of.
    let member = setup.a().member.membership;
    let set = "UPDATE provisioning SET stopped = NULL";
    setup.fixture.database.run(set).await;
    setup.begin().await;
    setup.settle_all().await;
    let with = store.connection_of(own, app).await.unwrap().unwrap();
    let stopped = store.stop_provisioning(own, app, &with, Stopped::TokenRefused);
    assert!(stopped.await.unwrap());
    let change = MemberChange {
        name: Some("Robin".to_owned()),
        ..MemberChange::default()
    };
    store
        .change_person(&setup.by, member, None, &change)
        .await
        .unwrap();
    assert_eq!(setup.found().await, NOBODY);
    let ways = ConnectionChange {
        ways: Some(Ways::default()),
        ..ConnectionChange::default()
    };
    assert_eq!(setup.connect(ways).await, State::On);
    assert_eq!(setup.found().await, ["settle Robin"]);
}

#[tokio::test]
async fn an_app_that_did_not_answer_for_a_day_is_given_up_for_all_who_wait() {
    is_given_up_for_all(Settles::Have, "2 1", "have, have").await;
}

/// That the account of one stays is said of nobody who waits in the same line, and whose stays waits for nothing.
#[tokio::test]
async fn whose_account_stays_is_not_said_of_all_who_wait() {
    is_given_up_for_all(Settles::Stays, "1 2", "have_none").await;
}

async fn is_given_up_for_all(side: Settles, many: &str, sides: &str) {
    let setup = Setup::new().await;
    let store = setup.store();
    let of_app = (setup.a().organization, setup.a().app);
    setup.found().await;
    let mut jobs = Vec::new();
    while let Some(job) = setup.take_one("settle_account").await {
        jobs.push(job);
    }
    assert_eq!(jobs.len(), 3);
    let line = jobs[0].line.clone();
    // The app asks to wait, and all that goes there does.
    let wait = Duration::hours(3);
    let now = OffsetDateTime::now_utc();
    let failed = store.job_failed(&jobs[1], Met::Busy(wait), "Busy.", now);
    let again = failed.await.unwrap().unwrap().again_at.unwrap();
    assert!(again >= now + wait);
    let sql = format!(
        "SELECT (min(next_at) > now() + interval '2 hours' AND min(new_at) > now() + interval '2 hours')::text
        FROM silent_lines WHERE line = '{}'",
        line.name
    );
    assert_eq!(setup.value(&sql).await, "true");

    // Two are as old and were tried, and one of those is under way.
    let sql = format!(
        "UPDATE jobs SET created_at = now() - interval '2 days',
            next_at = CASE WHEN id = '{}' THEN now() - interval '1 minute' ELSE next_at END",
        jobs[1].id.as_uuid()
    );
    setup.fixture.database.run(sql).await;
    let was = setup.read(of(&jobs[0])).await;
    let settled = Settled {
        side,
        account: None,
        waits: Some("{\"given_up\": {\"why\": \"No answer.\"}}".to_owned()),
    };
    let given_up = store.give_up_settling(&jobs[0], of_app, &was, &settled, true, now);
    assert!(given_up.await.unwrap());
    let waits = "SELECT count(*) FILTER (WHERE waits #>> '{given_up,why}' = 'No answer.') || ' '
        || count(*) FILTER (WHERE waits IS NULL) FROM app_accounts";
    assert_eq!(setup.value(waits).await, many);
    let said =
        "SELECT string_agg(seen ->> 'should', ', ' ORDER BY seen ->> 'should') FROM app_accounts
        WHERE waits IS NOT NULL";
    assert_eq!(setup.value(said).await, sides);
    // They wait for a person, or until something changes, and not for the next hour.
    assert_eq!(setup.found().await.len(), 1);
}

/// 5,000 people in a group are one job in the transaction of whoever gives them the app.
#[tokio::test]
async fn a_group_of_5000_is_found_at_once() {
    let setup = Setup::new().await;
    setup.settle_all().await;
    setup.fixture.many_open_many(5000, 0).await;
    let said = "SET session_replication_role = replica; UPDATE memberships SET address_said = true";
    setup.fixture.database.run(said).await;
    setup.begin().await;
    let job = setup.take_one("find_accounts").await.unwrap();
    let began = Instant::now();
    setup.find(&job).await;
    let took = began.elapsed();
    let count = "SELECT count(*)::text FROM jobs WHERE kind = 'settle_account' AND done_at IS NULL";
    assert_eq!(setup.value(count).await, "5000");
    assert!(took.as_secs() < 10, "{took:?}");
    println!("found 5,000 in {took:?}");
    // All who are queued are of one organization, which has no more places than any other.
    assert!(setup.take().await.len() <= 8);
}

/// Somebody who is to be out does not wait for all who are to be in.
#[tokio::test]
async fn closing_goes_before_making() {
    let setup = Setup::new().await;
    let (store, a) = (setup.store(), setup.a());
    let (own, app) = (a.organization, a.app);
    setup.keep_said(a.ended.membership, "7", None).await;
    let queued = setup.found().await;
    assert_eq!(queued.first().unwrap(), "close ended");
    let making = setup.take_one("settle_account").await.unwrap();
    let first = async |job: &Job| store.closing_goes_first(job, own, app).await.unwrap();
    assert!(first(&making).await);
    let closing = setup.take_one("close_account").await.unwrap();
    assert!(first(&making).await);
    assert!(!first(&closing).await);
    // The app did not answer: it is still the first to go.
    let now = OffsetDateTime::now_utc();
    let failed = store.job_failed(&closing, Met::Silence, "Silent.", now);
    failed.await.unwrap();
    assert!(first(&making).await);
    // It answered, and it is about this one alone, who holds up nobody.
    let later =
        "DELETE FROM silent_lines; UPDATE jobs SET next_at = now() WHERE kind = 'close_account'";
    setup.fixture.database.run(later).await;
    let closing = setup.take_one("close_account").await.unwrap();
    let failed = store.job_failed(&closing, Met::Doubt, "Open.", now);
    failed.await.unwrap();
    assert!(!first(&making).await);
    assert_eq!(closing.whose, Whose::Organization(own));
    assert_eq!(Closing::default(), Closing::Deactivate);
}

/// Whoever removes an app counts what is known of accounts there, and holds the connection's row for that. So whatever
/// writes something that counts waits for that row, and the rest changes nothing that counts.
#[tokio::test]
async fn what_counts_when_an_app_is_removed_is_written_with_its_connection_held() {
    let setup = Setup::new().await;
    let (store, a) = (setup.store(), setup.a());
    let (own, app, robin) = (a.organization, a.app, a.member.membership);
    let known = async || {
        let known = "SELECT coalesce(json_agg(json_build_array(membership_id, account_id, known_as) ORDER BY membership_id), '[]')
            FROM app_accounts WHERE account_id IS NOT NULL OR known_as <> '{}'";
        setup.value(known).await
    };
    // Finding who differs and ending the work on them.
    let before = known().await;
    setup.settle_all().await;
    assert_eq!(known().await, before);

    let was = setup.read(robin).await;
    let kept = async || drop(store.keep_found(own, app, &was, Found::Made("7")).await);
    let told = async || {
        let told = store.note_told(own, app, &was.with, robin, &["a@example.com"], true);
        told.await.unwrap();
    };
    let not_made = async || store.was_not_made(own, app, &was).await.unwrap();
    let mut removes = setup.fixture.database.superuser().await;
    for what in 0..3 {
        let begins = "BEGIN; SELECT FROM provisioning FOR NO KEY UPDATE";
        sqlx::raw_sql(begins).execute(&mut removes).await.unwrap();
        let before = known().await;
        let writes = async {
            match what {
                0 => told().await,
                1 => kept().await,
                _ => not_made().await,
            }
        };
        let goes_on = async {
            setup.fixture.database.until_one_waits().await;
            assert_eq!(known().await, before, "{what}");
            sqlx::raw_sql("COMMIT").execute(&mut removes).await.unwrap();
        };
        tokio::join!(writes, goes_on);
        assert_eq!(known().await == before, what == 2, "{what}");
    }
}

/// Refusal R40. The app was silent for a day about somebody who left while it was tried for the last time. Their job
/// is about something else by then, so nothing is given up.
#[tokio::test]
async fn nothing_is_given_up_that_has_changed_since() {
    let setup = Setup::new().await;
    let (store, a) = (setup.store(), setup.a());
    setup.found().await;
    let job = setup.take_one("settle_account").await.unwrap();
    let was = setup.read(of(&job)).await;
    let old =
        "UPDATE jobs SET created_at = now() - interval '25 hours' WHERE kind = 'settle_account'";
    setup.fixture.database.run(old).await;
    let given_up = Settled {
        side: was.should.side(),
        account: None,
        waits: Some("{\"given_up\": {\"why\": \"It is silent.\"}}".to_owned()),
    };
    let gives_up = async |was: &ToSettle| {
        let of = (a.organization, a.app);
        let now = OffsetDateTime::now_utc();
        let done = store.give_up_settling(&job, of, was, &given_up, false, now);
        done.await.unwrap()
    };
    let counted = "UPDATE app_accounts SET wanted = wanted + 1";
    setup.fixture.database.run(counted).await;
    assert!(!gives_up(&was).await);
    let waits = "SELECT count(*) FROM app_accounts WHERE waits IS NOT NULL";
    assert_eq!(setup.value(waits).await, "0");
    assert!(gives_up(&setup.read(of(&job)).await).await);
    assert_eq!(setup.value(waits).await, "1");
}

/// What becomes a closing has been tried for no time at all.
#[tokio::test]
async fn a_closing_is_as_old_as_the_leaving() {
    let setup = Setup::new().await;
    let a = setup.a();
    setup.found().await;
    let robin = a.member.membership;
    let old = "UPDATE jobs SET created_at = now() - interval '25 hours' WHERE done_at IS NULL";
    setup.fixture.database.run(old).await;
    let group = Ref::Id(a.group);
    let left = setup.store().remove_from_group(&setup.by, &group, robin);
    left.await.unwrap();
    assert!(setup.found().await.contains(&"close member".to_owned()));
    let is_new = "SELECT string_agg(kind || ' ' || (created_at > now() - interval '1 hour'), ', ' ORDER BY kind)
        FROM (SELECT DISTINCT kind, created_at FROM jobs WHERE done_at IS NULL AND kind IN ('settle_account', 'close_account')) j";
    assert_eq!(
        setup.value(is_new).await,
        "close_account true, settle_account false"
    );
}

#[tokio::test]
async fn what_may_have_been_made_is_known_until_it_is_seen() {
    let setup = Setup::new().await;
    let store = setup.store();
    let (own, app, robin) = (
        setup.a().organization,
        setup.a().app,
        setup.a().member.membership,
    );
    setup.found().await;
    let was = setup.read(robin).await;
    let tell = async |is_unsure| {
        let told = store.note_told(own, app, &was.with, robin, &["a@example.com"], is_unsure);
        told.await.unwrap();
    };
    tell(false).await;
    assert!(setup.read(robin).await.unsure_since.is_none());
    tell(true).await;
    tell(false).await;
    assert!(setup.read(robin).await.unsure_since.is_some());
    // Whoever looked before it was to be made has seen nothing.
    store.was_not_made(own, app, &was).await.unwrap();
    let is = setup.read(robin).await;
    assert!(is.can_come_late());
    // The app can still be at it, and then none being there says nothing.
    store.was_not_made(own, app, &is).await.unwrap();
    assert!(setup.read(robin).await.unsure_since.is_some());
    let before = "UPDATE app_accounts SET unsure_since = now() - interval '10 minutes'";
    setup.fixture.database.run(before).await;
    let is = setup.read(robin).await;
    assert!(is.unsure_since.is_some() && !is.can_come_late());
    store.was_not_made(own, app, &is).await.unwrap();
    assert!(setup.read(robin).await.unsure_since.is_none());
    tell(true).await;
    // What is found then can be of another request, and this one is still to come.
    let is = setup.read(robin).await;
    for found in [Found::Made("7"), Found::There("7"), Found::Gone] {
        let is = setup.read(robin).await;
        assert!(setup.keep(&is, found).await);
        assert!(setup.read(robin).await.can_come_late());
    }
    let known = KnownAccount {
        member: robin,
        id: Some("7".to_owned()),
        known_as: Vec::new(),
        other_id: None,
        not_theirs: Vec::new(),
    };
    let kept = store.keep_account(own, app, &is.with, &known).await;
    kept.unwrap();
    assert!(setup.read(robin).await.can_come_late());
    setup.fixture.database.run(before).await;
    let is = setup.read(robin).await;
    assert!(setup.keep(&is, Found::There("7")).await);
    assert!(setup.read(robin).await.unsure_since.is_none());
    // The app answered the only request that there was.
    let is = setup.read(robin).await;
    tell(true).await;
    assert!(setup.keep(&is, Found::Made("7")).await);
    assert!(setup.read(robin).await.unsure_since.is_none());
}

/// The lists are read when few people are at work, and not all of them at once. The same app has the same moment each night.
#[tokio::test]
async fn each_app_is_looked_at_at_a_moment_of_its_own_between_midnight_and_six() {
    let setup = Setup::new().await;
    let sql = concat!(
        "WITH these AS MATERIALIZED (SELECT gen_random_uuid() AS app_id FROM generate_series(1, 1000)),
            nights AS (SELECT ",
        tonight!(),
        " AS at FROM these)
        SELECT (min(at) >= date_trunc('day', now(), 'UTC')
            AND max(at) < date_trunc('day', now(), 'UTC') + interval '6 hours'
            AND count(DISTINCT at) > 900
            AND count(DISTINCT extract(hour FROM at AT TIME ZONE 'UTC')) = 6)::text FROM nights"
    );
    assert_eq!(setup.fixture.database.value(sql).await, "true");
}

/// Refusal R40. An account is still used by whoever has the app elsewhere when an address in it is theirs and the app was
/// told so, however it is written, and whether or not they belong here. Of every other address nothing is said.
#[tokio::test]
async fn an_account_is_used_by_who_the_app_was_told_an_address_of() {
    let setup = Setup::new().await;
    let (a, b) = (setup.a(), &setup.fixture.b);
    let (robin, kim) = (a.member.membership, a.shared.membership);
    let is_used = async |own: MembershipId, others: &[MembershipId], account: &[&str]| {
        let account: Vec<_> = account.iter().map(|one| (*one).to_owned()).collect();
        let store = setup.store();
        let account = AccountThere {
            id: None,
            addresses: &account,
        };
        let is = store.still_used(a.organization, a.app, own, others, &account);
        let is = is.await.unwrap();
        assert_ne!(is, StillUsed::Unsure);
        is == StillUsed::Yes
    };
    const KIM: &str = "Shared@Example.com";
    assert!(!is_used(robin, &[kim], &[KIM]).await);
    let opened = setup
        .fixture
        .open_app(a.app, a.organization, b.organization);
    opened.await;
    let elsewhere = format!(
        "INSERT INTO access (id, organization_id, app_id, membership_id)
        VALUES (gen_random_uuid(), '{}', '{}', '{}')",
        b.organization, a.app, b.shared.membership
    );
    setup.fixture.database.run(elsewhere).await;
    let run = async |sql: &str| {
        let sql = format!("SET session_replication_role = replica; {sql}");
        setup.fixture.database.run(sql).await;
    };
    // They have never opened it, so the app does not know the address.
    assert!(!is_used(robin, &[], &[KIM]).await);
    let made_for = |made: bool| {
        format!(
            "UPDATE app_organizations SET made_for_app = {made}
        WHERE served_organization_id = '{}'",
            b.organization
        )
    };
    run(&made_for(true)).await;
    assert!(is_used(robin, &[], &[KIM]).await);
    run(&made_for(false)).await;
    // The app was told it, whichever organization they came through, and whatever they show since.
    let (at, kim_there) = (b.organization, b.shared.membership);
    let person = b.shared.person.as_uuid();
    let told = |through: OrganizationId, member: MembershipId, app: AppId, address: &str| {
        format!(
            "INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address)
            VALUES ('{through}', '{member}', '{person}', '{app}', told_address('{app}', '{address}'))"
        )
    };
    run(&told(at, kim_there, b.app, "shared@example.com")).await;
    assert!(
        !is_used(robin, &[], &[KIM]).await,
        "another app was told it"
    );
    // Whoever reads the table does not see that both know one address.
    let alike = format!(
        "SELECT told_address('{}', '{KIM}') = told_address('{}', '{KIM}')",
        a.app, b.app
    );
    assert_eq!(setup.fixture.database.value(alike).await, "false");
    for (through, member) in [(at, kim_there), (a.organization, kim)] {
        run(&told(through, member, a.app, "shared@example.com")).await;
        assert!(is_used(robin, &[], &["kim", KIM]).await);
        run(&format!(
            "DELETE FROM told_addresses WHERE organization_id = '{through}' AND app_id = '{}'",
            a.app
        ))
        .await;
        assert!(!is_used(robin, &[], &[KIM]).await);
    }
    run(&told(at, kim_there, a.app, "shared@example.com")).await;
    assert!(is_used(robin, &[kim], &[]).await);
    assert!(!is_used(robin, &[], &["kim", "somebody@example.com", ""]).await);
    // It is theirs by right. Whether they are to have it is another question.
    assert!(!is_used(kim, &[], &[KIM]).await);
    run(&format!(
        "UPDATE memberships SET address = 'later@example.com', address_said = false WHERE id = '{kim_there}';
        DELETE FROM person_emails WHERE person_id = '{person}';
        INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{person}', 'later@example.com', now());
        DELETE FROM admissions; DELETE FROM last_opened"
    ))
    .await;
    assert!(is_used(robin, &[], &[KIM]).await);
    assert!(!is_used(robin, &[], &["later@example.com"]).await);
    // Of a customer that was made for the app its owner knows what is shown there: said, and shown to be theirs.
    run("DELETE FROM told_addresses").await;
    run(&made_for(true)).await;
    assert!(!is_used(robin, &[], &["later@example.com"]).await);
    run(&format!(
        "UPDATE memberships SET address_said = true WHERE id = '{kim_there}'"
    ))
    .await;
    assert!(is_used(robin, &[], &["later@example.com"]).await);
    // Not another one that is theirs, which is not shown there.
    let also = |address: &str| {
        format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{person}', '{address}', now())"
        )
    };
    run(&also("also@example.com")).await;
    assert!(!is_used(robin, &[], &["also@example.com"]).await);
    run("UPDATE person_emails SET verified_at = NULL").await;
    assert!(!is_used(robin, &[], &["later@example.com"]).await);
    // Beside another one of theirs that is shown to be theirs, and that this organization does not have.
    run(&also("other@example.com")).await;
    assert!(!is_used(robin, &[], &["other@example.com"]).await);
    assert!(!is_used(robin, &[], &["later@example.com", "other@example.com"]).await);
}

/// Refusal R40. An address goes from one person to the next, and the app was told it of both. The account is the later one's
/// where Hallkeep had it made for them, and the address was theirs from before that on without a break. Else nobody can tell
/// whose it is. Any other address that the app was told of the earlier one still says that it is theirs.
#[tokio::test]
async fn an_address_that_somebody_else_had_before_leaves_it_open_whose_an_account_is() {
    use StillUsed::{No, Unsure, Yes};
    let setup = Setup::new().await;
    let (a, b) = (setup.a(), &setup.fixture.b);
    let (robin, kim) = (&a.member, &b.shared);
    let opened = setup
        .fixture
        .open_app(a.app, a.organization, b.organization);
    opened.await;
    let run = async |sql: String| {
        let sql = format!("SET session_replication_role = replica; {sql}");
        setup.fixture.database.run(sql).await;
    };
    let told = |address: &str| {
        let (app, there, person) = (a.app, b.organization, kim.person.as_uuid());
        format!(
            "INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address)
            VALUES ('{there}', '{}', '{person}', '{app}', told_address('{app}', '{address}'));",
            kim.membership
        )
    };
    let was_robins = "member-a@example.com";
    let is_used = async |id: Option<&str>, addresses: &[&str]| {
        let addresses: Vec<_> = addresses.iter().map(|one| (*one).to_owned()).collect();
        let account = AccountThere {
            id,
            addresses: &addresses,
        };
        let store = setup.store();
        let is = store.still_used(a.organization, a.app, robin.membership, &[], &account);
        is.await.unwrap()
    };
    run(told("kim@example.com") + &told(was_robins)).await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, No);
    run(format!(
        "INSERT INTO access (id, organization_id, app_id, membership_id)
        VALUES (gen_random_uuid(), '{}', '{}', '{}')",
        b.organization, a.app, kim.membership
    ))
    .await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, Unsure);
    assert_eq!(is_used(None, &[was_robins]).await, Unsure);
    let both = [was_robins, "kim@example.com"];
    assert_eq!(is_used(Some("7"), &both).await, Yes);

    // One that was made for them, for as long as it is that one.
    run(format!(
        "INSERT INTO app_accounts (organization_id, app_id, membership_id) VALUES ('{}', '{}', '{}')",
        a.organization, a.app, robin.membership
    ))
    .await;
    let keep = async |found| {
        let was = setup.read(robin.membership).await;
        assert!(setup.keep(&was, found).await);
    };
    keep(Found::Made("7")).await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, No);
    assert_eq!(is_used(Some("8"), &[was_robins]).await, Unsure);
    keep(Found::There("7")).await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, No);
    keep(Found::Gone).await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, Unsure);
    keep(Found::There("7")).await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, Unsure);

    // Not while it was somebody else's in between, or became Robin's after it was made.
    keep(Found::Made("7")).await;
    let shown = async |at: &str| {
        run(format!(
            "UPDATE person_emails SET verified_at = {at} WHERE person_id = '{}'",
            robin.person.as_uuid()
        ))
        .await;
    };
    shown("NULL").await;
    shown("clock_timestamp()").await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, Unsure);
    keep(Found::Made("7")).await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, No);
    // Nor when it was somebody else's here in between, or another one was theirs.
    let kims = a.shared.membership;
    run(format!(
        "INSERT INTO app_accounts (organization_id, app_id, membership_id) VALUES ('{}', '{}', '{kims}')",
        a.organization, a.app
    ))
    .await;
    let taken = async |by, from| {
        let was = setup.read(by).await;
        let found = Found::HandedOver("7", &[], None, from);
        assert!(setup.keep(&was, found).await);
    };
    run(format!("DELETE FROM access WHERE app_id = '{}'", a.app)).await;
    taken(kims, robin.membership).await;
    taken(robin.membership, kims).await;
    run(format!(
        "INSERT INTO access (id, organization_id, app_id, membership_id)
        VALUES (gen_random_uuid(), '{}', '{}', '{}')",
        b.organization, a.app, kim.membership
    ))
    .await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, Unsure);
    keep(Found::Made("7")).await;
    keep(Found::There("8")).await;
    keep(Found::There("7")).await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, Unsure);

    // Nor by somebody's word alone.
    keep(Found::Made("7")).await;
    let was = setup.read(robin.membership).await;
    let store = setup.store();
    let kept = store.keep_account(a.organization, a.app, &was.with, &was.known);
    kept.await.unwrap();
    assert_eq!(is_used(Some("7"), &[was_robins]).await, Unsure);

    // Nobody has shown that it is Robin's by now.
    shown("NULL").await;
    assert_eq!(is_used(Some("7"), &[was_robins]).await, Yes);
}

/// Refusal R40. Two apps of an organization that are connected to one place lead to one account there. Whoever loses the
/// first and has the second still uses it. Another place, or another account at the same one, is none of theirs. Of another
/// organization's app at that place nothing is said, whatever is known there.
#[tokio::test]
async fn an_account_is_used_by_who_has_another_app_at_the_same_place() {
    let setup = Setup::new().await;
    let (a, b) = (setup.a(), &setup.fixture.b);
    let kim = a.shared.membership;
    let run = async |sql: String| {
        let sql = format!("SET session_replication_role = replica; {sql}");
        setup.fixture.database.run(sql).await;
    };
    let stays = async || {
        let whom = [kim];
        let have = setup.store().who_still_has(a.organization, a.app, &whom);
        let have = have.await.unwrap();
        assert!(have.is_empty() || have == [kim].into());
        !have.is_empty()
    };
    let mut there = Vec::new();
    // One of another organization, and another one here.
    for (owner, member) in [(b.organization, b.shared.membership), (a.organization, kim)] {
        let app = AppId::new();
        run(format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT '{app}', '{owner}', id, 'second', 'Second' FROM issuers LIMIT 1;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id) VALUES ('{owner}', '{app}', '{owner}')"
        ))
        .await;
        there.push((owner, app, member));
    }
    // The same of an account that has nothing of theirs but an address, which the owner of the app can know only from an app
    // of its own.
    let robin = a.member.membership;
    let by_address = async || {
        let address = ["shared@example.com".to_owned()];
        let store = setup.store();
        let account = AccountThere {
            id: None,
            addresses: &address,
        };
        let is = store.still_used(a.organization, a.app, robin, &[], &account);
        is.await.unwrap() == StillUsed::Yes
    };
    for (owner, app, member) in there {
        let connected = async |address: &str| {
            run(format!(
                "DELETE FROM provisioning WHERE app_id = '{app}';
                INSERT INTO provisioning (organization_id, app_id, address, token, ways, closing, puts_right, agreed_at)
                    VALUES ('{owner}', '{app}', '{address}', 'sealed', '{{}}', 'deactivate', false, now())"
            ))
            .await;
        };
        connected(HERE).await;
        assert!(!stays().await, "Kim does not have the second one yet");
        run(format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id) VALUES (gen_random_uuid(), '{owner}', '{app}', '{member}')"
        ))
        .await;
        let is_ours = owner == a.organization;
        assert_eq!(stays().await, is_ours);
        assert!(!by_address().await, "it was told nothing yet");
        let kims = a.shared.person.as_uuid();
        run(format!(
            "INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address)
                VALUES ('{owner}', '{member}', '{kims}', '{app}', told_address('{app}', 'shared@example.com'))"
        ))
        .await;
        assert_eq!(by_address().await, is_ours);
        // Also once they have taken it out, which only what the app was told still says.
        let shows = |address: &str| {
            format!("UPDATE person_emails SET address = '{address}' WHERE person_id = '{kims}'")
        };
        run(shows("later@example.com")).await;
        assert_eq!(by_address().await, is_ours);
        run(shows("shared@example.com")).await;
        for (address, is_one) in [
            ("https://APP.example.com:443/scim/v2/", true),
            ("https://app.example.com/scim", false),
            ("https://app.example.com:8443/scim/v2", false),
            ("https://other.example.com/scim/v2", false),
        ] {
            connected(address).await;
            assert_eq!(stays().await, is_one && is_ours, "{address}");
        }
        connected(HERE).await;
        // Another account by its id is another one, and only when both are known.
        for (here, at_the_other, is_one) in [
            ("'kims'", "'kims'", true),
            ("'kims'", "'another'", false),
            ("'kims'", "NULL", true),
            ("NULL", "'another'", true),
        ] {
            run(format!(
                "DELETE FROM app_accounts WHERE membership_id IN ('{kim}', '{member}') AND app_id IN ('{0}', '{app}');
                INSERT INTO app_accounts (organization_id, app_id, membership_id, account_id)
                    VALUES ('{1}', '{0}', '{kim}', {here}), ('{owner}', '{app}', '{member}', {at_the_other})",
                a.app, a.organization
            ))
            .await;
            assert_eq!(stays().await, is_one && is_ours, "{here} {at_the_other}");
        }
        run(format!(
            "DELETE FROM app_accounts WHERE app_id IN ('{}', '{app}') AND membership_id IN ('{kim}', '{member}')",
            a.app
        ))
        .await;
        run(format!("DELETE FROM access WHERE app_id = '{app}'")).await;
        assert!(!stays().await);
    }
}

/// Refusal R40. Apps were told addresses before that was written down: whoever opened one has told it what they show.
#[tokio::test]
async fn what_an_app_was_told_before_it_was_written_down_counts_too() {
    let setup = Setup::new().await;
    let (a, b) = (setup.a(), &setup.fixture.b);
    let database = &setup.fixture.database;
    let migration = include_str!("../../migrations/0076_which_address_an_app_was_told.sql");
    let (_, fills) = migration
        .split_once("-- What was told before this.")
        .unwrap();
    let fills = format!("DELETE FROM told_addresses; --{fills}");
    let (kim, app) = (&b.shared, a.app);
    let is_told = async |address: &str| {
        let found = format!(
            "SELECT count(*) FROM told_addresses WHERE membership_id = '{}' AND app_id = '{app}'
                AND address = told_address('{app}', '{address}')",
            kim.membership
        );
        database.value(found).await == "1"
    };
    let run = async |sql: &str| {
        let sql = format!("SET session_replication_role = replica; {sql}");
        database.run(sql).await;
        database.run(fills.clone()).await;
    };
    let ids = format!(
        "DELETE FROM app_person_ids; INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
        VALUES ('{}', '{app}', '{}', 'Old@example.com')",
        a.organization,
        kim.person.as_uuid()
    );
    run(&format!(
        "DELETE FROM admissions; DELETE FROM last_opened; {ids}"
    ))
    .await;
    assert!(!is_told("shared@example.com").await, "they never opened it");
    assert!(!is_told("old@example.com").await);
    let opened = format!(
        "INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
        VALUES ('{}', '{}', '{app}', now(), 'wiki', 'Wiki')",
        b.organization, kim.membership
    );
    run(&opened).await;
    assert!(is_told("shared@example.com").await);
    assert!(is_told("old@example.com").await);
    let of_kim = format!("WHERE person_id = '{}'", kim.person.as_uuid());
    run(&format!(
        "UPDATE memberships SET address_said = false {of_kim}"
    ))
    .await;
    assert!(!is_told("shared@example.com").await, "an admin wrote it");
    run(&format!(
        "UPDATE memberships SET address_said = true {of_kim}; UPDATE person_emails SET verified_at = NULL {of_kim}"
    ))
    .await;
    assert!(
        !is_told("shared@example.com").await,
        "it is not shown to be theirs"
    );
    assert!(is_told("old@example.com").await);
    // The walls stand again.
    let open = "SELECT count(*) FROM pg_class WHERE relnamespace = 'hallkeep'::regnamespace AND relrowsecurity
        AND NOT relforcerowsecurity";
    assert_eq!(database.value(open).await, "0");
}

/// Refusal R40. An admin's word on whose the workspace is goes for nobody who is an owner, or was one when they left. It is said
/// with how many it closes, and theirs are not among those. An owner says it for everybody.
#[tokio::test]
async fn an_admins_word_on_a_workspace_goes_for_no_owner() {
    let setup = Setup::new().await;
    let a = setup.a();
    let (robin, kim) = (a.member.membership, a.shared.membership);
    let (store, app) = (setup.store(), Ref::Id(a.app));
    setup.said_whose(false).await;
    setup.fixture.database.run(format!(
        r#"INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{0}', '{kim}', '{2}');
        INSERT INTO app_accounts (organization_id, app_id, membership_id, wanted, seen, seen_at, waits, waits_since)
            SELECT '{0}', '{1}', one, 1, '{{ "should": "have_none" }}', now(), '{{ "step": {{ "close": {{
                "account": {{ "id": "7", "is_open": true }}, "by": "external_id", "how": "deactivate", "strange": [] }} }} }}', now()
            FROM unnest('{{{robin}, {kim}}}'::uuid[]) one"#,
        a.organization, a.app, a.roles.owner
    ))
    .await;
    let used = async || {
        let account = AccountThere {
            id: Some("7"),
            addresses: &[],
        };
        let mut both = Vec::new();
        for one in [robin, kim] {
            let whom = [one];
            let is = store.still_used(a.organization, a.app, one, &whom, &account);
            both.push(is.await.unwrap());
        }
        both
    };
    let is = store.provisioning(&setup.by, &app).await.unwrap().unwrap();
    assert_eq!((is.closed_when_said, is.of_owners), (2, 1));
    let closed = [Role::Admin, Role::Owner].map(|role| is.closed_by_word_of(role));
    assert_eq!(closed, [1, 2]);
    assert_eq!(used().await, [StillUsed::Perhaps; 2]);

    let owner = Acting::operator(a.organization);
    let says = async |by: &Acting, closes| {
        let said = store.say_whose_workspace(by, &app, None, closes).await;
        said.map(|is| is.own_workspace)
    };
    let closes = |many| Err(ProvisioningFailure::ClosesOthers(many).into());
    assert_eq!(says(&setup.by, Some(2)).await, closes(1));
    assert_eq!(says(&setup.by, Some(1)).await, Ok(true));
    assert_eq!(used().await, [StillUsed::No, StillUsed::Perhaps]);
    let wait = async || {
        let is = store.provisioning(&setup.by, &app).await.unwrap().unwrap();
        (is.closed_when_said, is.of_owners)
    };
    assert_eq!(wait().await, (1, 1));
    // Nor when they have left.
    let left = format!(
        "SET session_replication_role = replica; DELETE FROM membership_roles WHERE membership_id = '{kim}';
        UPDATE memberships SET ended_at = now() WHERE id = '{kim}'"
    );
    setup.fixture.database.run(left).await;
    assert_eq!(used().await, [StillUsed::No, StillUsed::Perhaps]);

    // An owner says it on top, once, and it is written down as the first time.
    let log =
        "SELECT count(*) FROM audit_log WHERE details::text LIKE '%provisioning.own_workspace%'
        AND details::text LIKE '%provisioning.closes%'";
    assert_eq!(setup.value(log).await, "1");
    assert_eq!(says(&owner, Some(0)).await, closes(1));
    for _ in 0..2 {
        assert_eq!(says(&owner, Some(1)).await, Ok(true));
        assert_eq!(used().await, [StillUsed::No; 2]);
        assert_eq!(setup.value(log).await, "2");
    }
    // Each says whose word it was on top of.
    let befores = "SELECT string_agg(one ->> 'from', ' ' ORDER BY l.at, l.id) FROM audit_log l,
        jsonb_array_elements(l.details -> 'changes') one WHERE one ->> 'field' = 'provisioning.own_workspace'";
    assert_eq!(setup.value(befores).await, "false true");
    // An admin's word on top of that takes nothing from it.
    assert_eq!(says(&setup.by, Some(0)).await, Ok(true));
    assert_eq!(used().await, [StillUsed::No; 2]);

    assert_eq!(says(&setup.by, None).await, Ok(false));
    assert_eq!(says(&owner, Some(1)).await, closes(2));
    assert_eq!(says(&owner, Some(2)).await, Ok(true));
    assert_eq!(used().await, [StillUsed::No; 2]);
    assert_eq!(wait().await, (0, 0));
    // What an owner said before does not count for another word.
    assert_eq!(says(&setup.by, None).await, Ok(false));
    assert_eq!(says(&setup.by, Some(1)).await, Ok(true));
    assert_eq!(used().await, [StillUsed::No, StillUsed::Perhaps]);
}

/// Refusal R40. Whether somebody outside the organization uses the same workspace of an app is not looked for. For as long
/// as nobody has said that nobody does, the answer is that it cannot be told, and what another organization is connected to,
/// and knows, changes nothing about it. Whoever still has the app is known to use it all the same.
#[tokio::test]
async fn whose_a_workspace_is_nobody_but_a_person_says() {
    use StillUsed::{No, Perhaps, Unsure, Yes};
    let setup = Setup::new().await;
    let (a, b) = (setup.a(), &setup.fixture.b);
    let (robin, kim) = (&a.member, &a.shared);
    let run = async |sql: String| {
        let sql = format!("SET session_replication_role = replica; {sql}");
        setup.fixture.database.run(sql).await;
    };
    let used = async |own: MembershipId, addresses: &[&str]| {
        let addresses: Vec<_> = addresses.iter().map(ToString::to_string).collect();
        let account = AccountThere {
            id: Some("U07QK3ZP9XA"),
            addresses: &addresses,
        };
        let store = setup.store();
        let whom = [own];
        let is = store.still_used(a.organization, a.app, own, &whom, &account);
        is.await.unwrap()
    };
    let (owner, theirs) = (b.organization, b.app);
    for (nth, elsewhere) in [
        String::new(),
        // B has an app at the same place, and knows Kim by the same id, or by another.
        format!(
            "INSERT INTO provisioning (organization_id, app_id, address, token, ways, closing, puts_right, agreed_at)
                VALUES ('{owner}', '{theirs}', '{HERE}', 'sealed', '{{}}', 'deactivate', false, now());
            INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), '{owner}', '{theirs}', '{0}' WHERE NOT EXISTS (SELECT FROM access
                    WHERE organization_id = '{owner}' AND app_id = '{theirs}' AND membership_id = '{0}');
            INSERT INTO app_accounts (organization_id, app_id, membership_id, account_id)
                VALUES ('{owner}', '{theirs}', '{0}', 'U07QK3ZP9XA'), ('{1}', '{2}', '{3}', 'U07QK3ZP9XA')",
            b.shared.membership, a.organization, a.app, kim.membership
        ),
        "UPDATE app_accounts SET account_id = 'U99AAAAAAAA' WHERE organization_id <> app_id
            AND app_id IN (SELECT app_id FROM provisioning WHERE NOT own_workspace)"
            .to_owned(),
    ]
    .into_iter()
    .enumerate()
    {
        if !elsewhere.is_empty() {
            run(elsewhere).await;
        }
        for (is_said, is) in [(false, Perhaps), (true, No)] {
            run(format!(
                "UPDATE provisioning SET own_workspace = {is_said}, said_by_owner = {is_said} WHERE organization_id = '{}'",
                a.organization
            ))
            .await;
            for one in [robin, kim] {
                assert_eq!(used(one.membership, &[]).await, is, "{nth} {is_said}");
            }
            let both = [robin.membership, kim.membership];
            let have = setup.store().who_still_has(a.organization, a.app, &both);
            assert_eq!(have.await.unwrap(), BTreeSet::new(), "{nth} {is_said}");
        }
    }

    // Kim comes to have this very app through B, and it was told Robin's address of them.
    run(format!(
        "INSERT INTO app_organizations (organization_id, app_id, served_organization_id) VALUES ('{0}', '{1}', '{owner}');
        INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{owner}', '{1}', '{2}');
        INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address)
            VALUES ('{owner}', '{2}', '{3}', '{1}', told_address('{1}', 'member-a@example.com'))",
        a.organization,
        a.app,
        b.shared.membership,
        kim.person.as_uuid()
    ))
    .await;
    for is_said in [false, true] {
        setup.said_whose(is_said).await;
        assert_eq!(used(kim.membership, &[]).await, Yes, "{is_said}");
        let robins = used(robin.membership, &["member-a@example.com"]).await;
        assert_eq!(robins, Unsure, "{is_said}");
    }
}

/// Refusal R40. Whose the workspace at an app is was said of one address and one token. With another one nobody has said it,
/// and neither when the app is connected again.
#[tokio::test]
async fn with_another_address_or_token_nobody_has_said_whose_the_workspace_is() {
    let setup = Setup::new().await;
    let app = Ref::Id(setup.a().app);
    let to = |address: &str| Some(address.to_owned());
    let mut closing = [Closing::Deactivate, Closing::Delete].into_iter().cycle();
    for (change, is_said) in [
        (
            ConnectionChange {
                puts_right: Some(true),
                address: to(HERE),
                ..ConnectionChange::default()
            },
            true,
        ),
        // Also the same place, written otherwise: nobody compares here whether it is.
        (
            ConnectionChange {
                address: to("https://APP.example.com:443/scim/v2/"),
                ..ConnectionChange::default()
            },
            false,
        ),
        (
            ConnectionChange {
                address: to("https://app.example.com/other/v2"),
                ..ConnectionChange::default()
            },
            false,
        ),
        (
            ConnectionChange {
                address: to("https://other.example.com/scim/v2"),
                ..token(1)
            },
            false,
        ),
        (token(2), false),
    ] {
        setup.said_whose(true).await;
        let store = setup.store();
        let changed = store.change_provisioning(&setup.by, &app, None, &change);
        changed.await.unwrap();
        assert_eq!(setup.is_said_whose().await, is_said, "{change:?}");
        if is_said {
            continue;
        }
        // Nor does the next change bring it back.
        for closing in closing.by_ref().take(2) {
            let next = ConnectionChange {
                closing: Some(closing),
                ..ConnectionChange::default()
            };
            let changed = store.change_provisioning(&setup.by, &app, None, &next);
            changed.await.unwrap();
        }
        assert!(!setup.is_said_whose().await, "{change:?}");
    }
    // A version of the program that knows nothing of it saves these too.
    for change in [
        "token = 'another'",
        "address = 'https://app.example.com/v3'",
    ] {
        setup.said_whose(true).await;
        let older = format!("UPDATE provisioning SET {change}");
        setup.fixture.database.run(older).await;
        assert!(!setup.is_said_whose().await, "{change}");
    }
    setup.said_whose(true).await;
    let store = setup.store();
    let removed = store.remove_provisioning(&setup.by, &app, None);
    removed.await.unwrap();
    let again = ConnectionChange {
        address: to(HERE),
        ..token(2)
    };
    let connected = store.change_provisioning(&setup.by, &app, None, &again);
    connected.await.unwrap();
    assert!(!setup.is_said_whose().await);
}

/// Refusal R40. That somebody has said yes to turning an account off, and to no more, outlasts that yes until its person has
/// the app again.
#[tokio::test]
async fn a_yes_to_no_more_is_over_when_they_have_the_app_again() {
    let setup = Setup::new().await;
    setup.settle_all().await;
    let kim = setup.a().shared.membership;
    let is = async |set: &str| {
        let sql = format!("UPDATE app_accounts SET {set} WHERE membership_id = '{kim}'");
        setup.fixture.database.run(sql).await;
        let member = setup.read(kim).await;
        let all = setup
            .store()
            .who_is_to_read(setup.a().organization, setup.a().app);
        let all = all.await.unwrap();
        let listed = all.iter().find(|one| one.known.member == kim).unwrap();
        assert_eq!(member.only_off, listed.only_off);
        member.only_off
    };
    let agreed = r#"waits = '{ "agreed": { "step": { "close": { "how": "deactivate" } }, "until": 1 } }', waits_since = now()"#;
    assert!(!is("wanted = wanted").await);
    assert!(is(agreed).await);
    assert!(is("waits = NULL, waits_since = NULL").await);
    // They have the app all the while, so whatever is done next is done for somebody who has it.
    is("wanted = wanted + 1").await;
    setup.begin().await;
    setup.settle_all().await;
    assert!(!is("wanted = wanted").await);
}

/// Refusal R40. Whoever says that the workspace is the organization's alone has read how many accounts are closed by that, and
/// it is said of no other number. Only those who wait for nothing else are looked at again. When it is taken back, or the token
/// is another one, that is in the log, and no yes from before counts.
#[tokio::test]
async fn whose_a_workspace_is_is_said_with_how_many_it_closes() {
    let setup = Setup::new().await;
    let a = setup.a();
    let (robin, admin, kim) = (&a.member, &a.admin, &a.shared);
    setup.said_whose(false).await;
    let app = Ref::Id(a.app);
    let store = setup.store();
    let waits = async |whom: MembershipId, waits: Value| {
        setup.fixture.database.run(format!(
            "INSERT INTO app_accounts (organization_id, app_id, membership_id, wanted, seen, seen_at, waits, waits_since)
            VALUES ('{}', '{}', '{whom}', 1, '{{\"should\": \"have_none\"}}', now(), '{waits}', now())
            ON CONFLICT (organization_id, app_id, membership_id) DO UPDATE SET waits = excluded.waits",
            a.organization, a.app
        ))
        .await;
    };
    let closes = |how: &str, by: &str, is_open: bool, strange: Value| {
        json!({ "close": {
            "account": { "id": "7", "is_open": is_open }, "by": by, "how": how, "strange": strange
        } })
    };
    let strange = json!([{ "address": "office@example.com", "of": [] }]);
    let read = async || store.provisioning(&setup.by, &app).await.unwrap().unwrap();
    for (step, only_that) in [
        (closes("deactivate", "external_id", true, json!([])), 1),
        (closes("deactivate", "account", true, json!([])), 1),
        (
            closes("deactivate", "external_id", true, strange.clone()),
            1,
        ),
        // Whether it is theirs, or whether it is deleted, is asked too. And one that is closed is closed.
        (closes("deactivate", "account", true, strange), 0),
        (closes("deactivate", "address", true, json!([])), 0),
        (closes("delete", "external_id", true, json!([])), 0),
        (closes("deactivate", "external_id", false, json!([])), 0),
        (json!({ "unclear": { "several_accounts": ["7", "8"] } }), 0),
    ] {
        waits(kim.membership, json!({ "step": step })).await;
        assert_eq!(read().await.closed_when_said, only_that, "{step}");
        for undone in ["refused", "given_up"] {
            let one = json!({ undone: { "why": "The app says no.", "step": step } });
            waits(kim.membership, one).await;
            assert_eq!(read().await.closed_when_said, only_that, "{undone} {step}");
        }
    }
    let only_that = closes("deactivate", "external_id", true, json!([]));
    waits(kim.membership, json!({ "step": only_that })).await;
    // Whoever should have one is not closed by it.
    for (should, closed) in [("have", 0), ("have_none", 1)] {
        let is = format!(
            "UPDATE app_accounts SET seen = '{{\"should\": \"{should}\"}}' WHERE membership_id = '{}'",
            kim.membership
        );
        setup.fixture.database.run(is).await;
        assert_eq!(read().await.closed_when_said, closed, "{should}");
    }
    // Whoever has said yes to turning it off has said no more, whatever became of that since. It is over with the next yes, or
    // once they have the app again.
    let only_off = "SELECT only_off FROM app_accounts";
    let agreed = |step: &Value| json!({ "agreed": { "step": step, "until": 4_000_000_000_u64 } });
    let no = json!({ "refused": { "why": "The app says no.", "step": only_that } });
    let delete = closes("delete", "external_id", true, json!([]));
    for (next, is_only_off, closed) in [
        (agreed(&only_that), "true", 0),
        (no.clone(), "true", 0),
        (json!({ "step": only_that }), "true", 0),
        (agreed(&delete), "false", 0),
        (no, "false", 1),
    ] {
        waits(kim.membership, next.clone()).await;
        assert_eq!(setup.value(only_off).await, is_only_off, "{next}");
        assert_eq!(read().await.closed_when_said, closed, "{next}");
    }
    let by_address = closes("deactivate", "address", true, json!([]));
    waits(robin.membership, json!({ "step": by_address })).await;
    let agreed = json!({ "agreed": { "step": only_that, "until": 4_000_000_000_u64 } });
    waits(admin.membership, agreed).await;
    let is = read().await;
    assert_eq!(
        (is.own_workspace, is.closed_when_said, is.waiting),
        (false, 1, 2)
    );

    let log =
        "SELECT count(*) FROM audit_log WHERE details::text LIKE '%provisioning.own_workspace%'";
    for other in [0, 2] {
        let said = store.say_whose_workspace(&setup.by, &app, None, Some(other));
        assert_eq!(said.await, Err(ProvisioningFailure::ClosesOthers(1).into()));
    }
    let old = Some(is.version - 1);
    let said = store
        .say_whose_workspace(&setup.by, &app, old, Some(1))
        .await;
    assert!(said.is_err(), "it was read before a change");
    assert_eq!(read().await, is);
    assert_eq!(setup.value(log).await, "0");

    let wanted = "SELECT string_agg(wanted::text, ' ' ORDER BY m.name) FROM app_accounts k
        JOIN memberships m ON m.id = k.membership_id";
    // One preview without a yes, and one with.
    setup.fixture.database.run(format!(
        "DELETE FROM provisioning_previews;
        INSERT INTO provisioning_previews (organization_id, app_id, id, print, counts, agreed_by, agreed_at)
        SELECT '{}', '{}', gen_random_uuid(), sha256('a'::bytea), '{{}}', one.by, CASE WHEN one.by IS NOT NULL THEN now() END
        FROM (VALUES (NULL), ('{}'::uuid)) one (by)",
        a.organization, a.app, kim.membership
    ))
    .await;
    let version = Some(is.version);
    let said = store.say_whose_workspace(&setup.by, &app, version, Some(1));
    let said = said.await.unwrap();
    assert_eq!((said.own_workspace, said.closed_when_said), (true, 0));
    assert!(said.version > is.version);
    // The admin, Robin and Kim.
    assert_eq!(setup.value(wanted).await, "1 1 2");
    let left = "SELECT string_agg((agreed_at IS NOT NULL)::text, ' ') FROM provisioning_previews";
    assert_eq!(setup.value(left).await, "true");
    // Once more is nothing new.
    let again = store
        .say_whose_workspace(&setup.by, &app, None, Some(9))
        .await;
    assert_eq!(again, Ok(said));
    assert_eq!(setup.value(log).await, "1");
    let details =
        "SELECT details::text FROM audit_log WHERE details::text LIKE '%provisioning.closes%'";
    assert!(setup.value(details).await.contains("\"1\""));

    let back = store.say_whose_workspace(&setup.by, &app, None, None).await;
    assert!(!back.unwrap().own_workspace);
    assert_eq!(setup.value(log).await, "2");
    let agreed = "SELECT count(*) FROM app_accounts WHERE waits ? 'agreed'";
    assert_eq!(setup.value(agreed).await, "0");
    // Where accounts are deleted, whoever is asked and whoever reads the log is told that.
    let deletes = "UPDATE provisioning SET closing = 'delete'";
    setup.fixture.database.run(deletes).await;
    let closes = Some(read().await.closed_when_said);
    assert_ne!(closes, Some(0));
    let said = store.say_whose_workspace(&setup.by, &app, None, closes);
    said.await.unwrap();
    let deleted =
        "SELECT count(*) FROM audit_log WHERE details::text LIKE '%provisioning.deletes%'";
    assert_eq!(setup.value(deleted).await, "1");
    let back = store.say_whose_workspace(&setup.by, &app, None, None);
    back.await.unwrap();

    setup.said_whose(true).await;
    let another = token(2);
    let changed = store.change_provisioning(&setup.by, &app, None, &another);
    assert!(!changed.await.unwrap().own_workspace);
    let last = "SELECT details::text FROM audit_log WHERE kind = 'app_changed' ORDER BY at DESC, id DESC LIMIT 1";
    assert!(
        setup
            .value(last)
            .await
            .contains("provisioning.own_workspace")
    );
    let removed = store.remove_provisioning(&setup.by, &app, None).await;
    removed.unwrap();
    let said = store
        .say_whose_workspace(&setup.by, &app, None, Some(0))
        .await;
    assert_eq!(said, Err(ProvisioningFailure::NotConnected.into()));
}

/// Refusal R40, R26. An agent does not say whose a workspace is: a person allows it, also where agents do all else at once.
/// Nobody of another organization says it either, nor whoever may not manage apps.
#[tokio::test]
async fn whose_a_workspace_is_is_said_by_a_person_who_may() {
    let setup = Setup::new().await;
    let (a, b) = (setup.a(), &setup.fixture.b);
    let store = setup.store();
    let app = Ref::Id(a.app);
    setup.said_whose(false).await;
    let at_once = "UPDATE organizations SET agents_need_approval = false";
    setup.fixture.database.run(at_once).await;
    let (agent, _) = agent(store, a, "agent", [1; 32]).await;
    let said = store.say_whose_workspace(&agent, &app, None, Some(0)).await;
    let Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) = said else {
        panic!("it was done")
    };
    assert_eq!(asked.risks, [Risk::ChangesAppAccounts].into());
    let there = inside(&setup.fixture.store, b, &b.admin).await;
    let said = store.say_whose_workspace(&there, &app, None, Some(0)).await;
    assert_eq!(said, Err(Failure::NotFound(Thing::App).into()));
    let robin = inside(&setup.fixture.store, a, &a.member).await;
    let said = store.say_whose_workspace(&robin, &app, None, Some(0)).await;
    assert_eq!(said, Err(NotAllowed::Permission.into()));
    // Whoever signed in long ago shows that it is them now.
    for (minutes, said) in [
        (16, Err(ApprovalFailure::SignInAgain.into())),
        (1, Ok(true)),
    ] {
        let ago = format!(
            "SET session_replication_role = replica;
            UPDATE session_proofs SET proven_at = now() - interval '{minutes} minutes'"
        );
        setup.fixture.database.run(ago).await;
        let is = store
            .say_whose_workspace(&setup.by, &app, None, Some(0))
            .await;
        assert_eq!(is.map(|is| is.own_workspace), said, "{minutes}");
        assert_eq!(setup.is_said_whose().await, minutes == 1);
    }
}

/// Refusal R40. Many are asked about at once, and nobody gets the answer that another one's app or account gives.
#[tokio::test]
async fn of_many_who_leave_at_once_each_has_their_own_answer() {
    let setup = Setup::new().await;
    let a = setup.a();
    let (robin, admin, kim) = (&a.member, &a.admin, &a.shared);
    let run = async |sql: String| {
        let sql = format!("SET session_replication_role = replica; {sql}");
        setup.fixture.database.run(sql).await;
    };
    let (first, second) = (AppId::new(), AppId::new());
    let owner = a.organization;
    for (app, name) in [(first, "first"), (second, "second")] {
        run(format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT '{app}', '{owner}', id, '{name}', 'Theirs' FROM issuers LIMIT 1;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{owner}', '{app}', '{owner}')"
        ))
        .await;
    }
    let connected = async |app: AppId, address: &str| {
        run(format!(
            "DELETE FROM provisioning WHERE app_id = '{app}';
            INSERT INTO provisioning (organization_id, app_id, address, token, ways, closing, puts_right, agreed_at)
                VALUES ('{owner}', '{app}', '{address}', 'sealed', '{{}}', 'deactivate', false, now())"
        ))
        .await;
    };
    connected(first, HERE).await;
    connected(second, "https://other.example.com/scim/v2").await;
    let knows = async |here: &str, there: &str| {
        run(format!(
            "DELETE FROM app_accounts WHERE app_id IN ('{}', '{first}')",
            a.app
        ))
        .await;
        for (who, there) in [(robin, here), (admin, there)] {
            run(format!(
                "INSERT INTO app_accounts (organization_id, app_id, membership_id, account_id)
                    VALUES ('{}', '{}', '{}', '{who}-id');
                INSERT INTO app_accounts (organization_id, app_id, membership_id, account_id)
                    SELECT '{owner}', '{first}', id, '{there}' FROM memberships
                    WHERE organization_id = '{owner}' AND person_id = '{}'",
                a.organization,
                a.app,
                who.membership,
                who.person.as_uuid(),
                who = who.membership,
            ))
            .await;
        }
    };
    for (who, app) in [(robin, first), (admin, first), (kim, second)] {
        run(format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{owner}', '{app}', '{}')",
            who.membership
        ))
        .await;
    }
    let all = [robin.membership, admin.membership, kim.membership];
    let have = async || {
        let have = setup.store().who_still_has(a.organization, a.app, &all);
        have.await.unwrap()
    };
    let (robins, admins) = (
        format!("{}-id", robin.membership),
        format!("{}-id", admin.membership),
    );
    knows(&robins, "another").await;
    assert_eq!(have().await, [robin.membership].into());
    knows("another", &admins).await;
    assert_eq!(have().await, [admin.membership].into());
    // Each other's is another one too.
    knows(&admins, &robins).await;
    assert_eq!(have().await, [].into());
    connected(second, HERE).await;
    assert_eq!(have().await, [kim.membership].into());
}

/// Refusals R40 and R43. A preview is read without the address of whoever has not shown that it is theirs, and whether it
/// is shown changes nothing for who never said so. Who may not be told of yet is not being done, and is taken up again by
/// each look, so that nothing has to tell of it when they have shown it.
#[tokio::test]
async fn whoever_has_not_shown_their_address_is_read_without_it_and_taken_up_again() {
    let setup = Setup::new().await;
    let (a, app) = (setup.a(), Ref::Id(setup.a().app));
    let member = a.member.membership;
    let set = async |sql: &str| {
        let sql = format!("SET session_replication_role = replica; {sql}");
        setup.fixture.database.run(sql).await;
    };
    let shown = async |at: &str| {
        let person = a.member.person.as_uuid();
        set(&format!(
            "UPDATE person_emails SET verified_at = {at} WHERE person_id = '{person}'"
        ))
        .await;
    };
    let said = async |is: bool| {
        set(&format!(
            "UPDATE memberships SET address_said = {is} WHERE id = '{member}'"
        ))
        .await;
    };
    let read = async || {
        let all = setup.store().who_is_to_read(a.organization, a.app);
        let all = all.await.unwrap();
        let own = all.into_iter().find(|one| one.known.member == member);
        own.unwrap().address
    };
    assert!(read().await.is_some());
    said(false).await;
    assert_eq!(read().await, None);
    said(true).await;
    shown("NULL").await;
    assert_eq!(read().await, None);

    setup.settle_all().await;
    set(&format!(
        "UPDATE app_accounts SET wanted = wanted + 1, waits_since = now(),
            waits = '{{\"agreed\": {{\"step\": {{}}, \"until\": 1}}}}' WHERE membership_id = '{member}'"
    ))
    .await;
    let is = async || {
        let read = setup.store().provisioning(&setup.by, &app).await;
        let read = read.unwrap().unwrap();
        (read.waiting, read.being_done)
    };
    assert_eq!(is().await, (0, 1));
    setup.begin().await;
    assert_eq!(setup.found().await, ["settle member"]);
    let job = setup.take_one("settle_account").await.unwrap();
    let was = setup.read(member).await;
    let ShouldBe::Have(profile) = &was.should else {
        panic!("{:?}", was.should)
    };
    assert_eq!(profile.address, None);
    let not_told = Settled {
        side: was.should.side(),
        account: None,
        waits: Some(r#"{"not_told": {"step": null}}"#.to_owned()),
    };
    let of = (a.organization, a.app);
    let now = OffsetDateTime::now_utc();
    let ended = setup
        .store()
        .end_settling(&job, of, &was, Some(&not_told), now);
    assert!(ended.await.unwrap());
    assert_eq!(is().await, (0, 0));
    setup.begin().await;
    assert_eq!(setup.found().await, ["settle member"]);
}

/// Refusal R40. What was asked about somebody, or said yes to, is looked at once more after another address is written for
/// them, though nothing else of theirs differs. Their line is left alone after that, and somebody of whom nothing was asked
/// is left alone from the first.
#[tokio::test]
async fn what_was_asked_of_whoever_is_given_another_address_is_looked_at_once_more() {
    let setup = Setup::new().await;
    let a = setup.a();
    let member = a.member.membership;
    let set = async |sql: String| {
        let sql = format!("SET session_replication_role = replica; {sql}");
        setup.fixture.database.run(sql).await;
    };
    setup.settle_all().await;
    set(format!(
        "UPDATE memberships SET address_said = false WHERE id = '{member}'"
    ))
    .await;
    for waits in [r#"{"step": {}}"#, r#"{"agreed": {"step": {}, "until": 1}}"#] {
        setup.begin().await;
        assert_eq!(setup.found().await, NOBODY);
        set(format!(
            "UPDATE app_accounts SET waits = '{waits}', waits_since = now() WHERE membership_id = '{member}'"
        ))
        .await;
        setup.begin().await;
        assert_eq!(setup.found().await, ["settle member"], "{waits}");
        let job = setup.take_one("settle_account").await.unwrap();
        let was = setup.read(member).await;
        let not_told = Settled {
            side: was.should.side(),
            account: None,
            waits: Some(r#"{"not_told": {"step": null}}"#.to_owned()),
        };
        let of = (a.organization, a.app);
        let now = OffsetDateTime::now_utc();
        let ended = setup
            .store()
            .end_settling(&job, of, &was, Some(&not_told), now);
        assert!(ended.await.unwrap());
        setup.begin().await;
        assert_eq!(setup.found().await, NOBODY, "{waits}");
        set(format!(
            "UPDATE app_accounts SET waits = NULL, waits_since = NULL WHERE membership_id = '{member}'"
        ))
        .await;
    }
}
