use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use hallkeep_core::{
    AppChange, At, Departure, Departures, FrontCheckChange, FrontChecks, GroupChange, GroupId,
    Holder, Invitations, JobId, Made, Maker, Management, Means, MemberChange, Mention, NewApp,
    NewFrontCheck, NewInvitation, NewJob, NewKey, NewLink, Organizations, Part, Plans, Reported,
    RulesChange, Sessions, SettingsChange, SignedInBy, Spot, StartedBy, Wanted, WantedApp,
    WantedGroup, Whose, Words, Work, decide_key,
};
use tokio::task::JoinSet;
use tokio::time::timeout;

use super::*;
use crate::changes::Walk;
use crate::manage::tests::{agent, inside};
use crate::testing::{Fixture, end_membership, until};

mod removing;

/// This part's share of the changes that [`crate::changes`] makes.
pub(crate) async fn every_change(walk: &mut Walk<'_>) {
    let (store, by, side) = (walk.store, walk.by, walk.side);
    let now = OffsetDateTime::now_utc();
    // Only an agent asks. Where whoever acts has ended, it is them.
    walk.prepare(format!(
        "SET session_replication_role = replica;
        UPDATE keys SET hash = decode(repeat('77', 32), 'hex') WHERE agent_id = '{}'",
        side.agent
    ))
    .await;
    let its_own = decide_key(store, [0x77; 32], now).await.unwrap().unwrap();
    let over = "SELECT count(*) FROM sessions WHERE revoked_at IS NOT NULL";
    let over = walk.fixture.database.value(over).await != "0";
    let is_person = matches!(by.actor(), Actor::Person(_));
    let asks = if is_person && !over { &its_own } else { by };
    let waits = "SELECT id FROM approvals WHERE organization_id = ";
    let waits = walk
        .fixture
        .database
        .value(format!("{waits}'{}'", side.organization));
    let waits = waits.await.parse().unwrap();
    let asked = store
        .ask(asks, &to_ask(asked_for(Risk::MakesAdmin)), now)
        .await;
    walk.did("ask", asked).await;
    let refused = store.refuse(by, waits, None, now).await;
    walk.did("refuse", refused).await;
    let ended = store.end_agent(by, &Ref::Id(side.agent), now).await;
    walk.did("end_agent", ended).await;
    walk.prepare(format!(
        "INSERT INTO agents (id, organization_id, name, role_id)
            SELECT '{0}', organization_id, '{0}', role_id FROM agents WHERE id = '{1}';
        INSERT INTO keys (id, organization_id, agent_id, hash, expires_at)
            VALUES ('{0}', '{2}', '{0}', sha256('{0}'::bytea), now() + interval '1 day')",
        Uuid::now_v7(),
        side.agent,
        side.organization
    ))
    .await;
    let ended = store.end_keys(by, KeysOf::Organization, now).await;
    walk.did("end_keys", ended).await;
}

pub(crate) fn asked_for(risk: Risk) -> Asked {
    Asked {
        risks: [risk].into(),
        plan: None,
        events: Vec::new(),
        elsewhere: Vec::new(),
        lose: 0,
        losers: Vec::new(),
        lately: 0,
        needs: Role::Admin,
        known: Vec::new(),
        unchanged: 0,
        not_known: 0,
        alone_at: Vec::new(),
        about: BTreeSet::new(),
        names_given: Vec::new(),
        accounts: Vec::new(),
        to_take: BTreeMap::new(),
        file: None,
        all: 1,
        seen: "seen".to_owned(),
    }
}

pub(crate) fn to_ask(asked: Asked) -> ToAsk {
    let mut request_hash = [0; 32];
    request_hash[..16].copy_from_slice(Uuid::now_v7().as_bytes());
    ToAsk {
        id: ApprovalId::new(),
        asked,
        request: b"sealed".to_vec(),
        request_hash,
        link_hash: None,
    }
}

const PAGE: Page<ApprovalId> = Page {
    after: None,
    limit: 100,
};

fn at<T>(is: T) -> At<T> {
    let spot = Spot::default();
    At { spot, is }
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// More people in A, who are all in a group of their own that has the app.
async fn a_crowd(fixture: &Fixture, count: usize) -> (GroupId, Vec<MembershipId>) {
    let (organization, app, group) = (fixture.a.organization, fixture.a.app, GroupId::new());
    let sql = format!(
        "TRUNCATE access_lost;
        SET session_replication_role = replica;
        INSERT INTO groups (id, organization_id, name, title)
            VALUES ('{group}', '{organization}', 'crowd', 'Crowd');
        INSERT INTO access (id, organization_id, app_id, group_id)
            VALUES (gen_random_uuid(), '{organization}', '{app}', '{group}');
        INSERT INTO people (id, name) SELECT md5('p' || n)::uuid, 'p' || n
            FROM generate_series(1, {count}) AS n;
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT md5('m' || n)::uuid, '{organization}', md5('p' || n)::uuid, 'p' || n,
                'p' || n || '@example.com' FROM generate_series(1, {count}) AS n;
        INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT '{organization}', '{group}', md5('m' || n)::uuid
            FROM generate_series(1, {count}) AS n"
    );
    fixture.database.run(sql).await;
    let members = "SELECT string_agg(membership_id::text, ' ' ORDER BY membership_id)
        FROM group_members WHERE group_id = ";
    let members = fixture.database.value(format!("{members}'{group}'")).await;
    let members = members.split(' ').map(|id| id.parse().unwrap());
    (group, members.collect())
}

/// An owner, who signed in just now.
async fn owner(fixture: &Fixture) -> Acting {
    let a = &fixture.a;
    let operator = Acting::operator(a.organization);
    let made = fixture
        .store
        .give_role(&operator, a.shared.membership, Role::Owner);
    made.await.unwrap();
    inside(&fixture.store, a, &a.shared).await
}

/// An agent of an owner's role, whose key goes back to nobody.
async fn owners_agent(fixture: &Fixture, name: &str, number: u8) -> Acting {
    let operator = Acting::operator(fixture.a.organization);
    let key = key_for(name, Role::Owner, number);
    fixture
        .store
        .add_key(&operator, &key, None, now())
        .await
        .unwrap();
    with(&fixture.store, number).await
}

fn key_for(name: &str, role: Role, number: u8) -> NewKey {
    NewKey {
        agent: name.to_owned(),
        role: Some(role),
        read_only: false,
        apps: None,
        expires_at: now() + time::Duration::DAY,
        hash: [number; 32],
        may_end_sooner: true,
    }
}

async fn with(store: &Store, number: u8) -> Acting {
    decide_key(store, [number; 32], now())
        .await
        .unwrap()
        .unwrap()
}

/// The person signed in so long ago.
async fn signed_in_before(fixture: &Fixture, minutes: u8) {
    let sql = format!(
        "SET session_replication_role = replica;
        UPDATE session_proofs SET proven_at = now() - interval '{minutes} minutes'"
    );
    fixture.database.run(sql).await;
}

/// All that an organization can lose or gain, as one hash, without the approvals themselves.
async fn everything(fixture: &Fixture) -> String {
    let mut all = String::new();
    for table in [
        "organizations",
        "membership_roles",
        "memberships",
        "groups",
        "group_members",
        "apps",
        "access",
        "agents",
        "app_offers",
        "app_organizations",
        "audit_log",
        "access_lost",
        "roles",
        "admissions",
        "app_sessions",
        "saml_connections",
        "saml_apps_staying",
        "saml_addresses",
        "saml_person_ids",
        "saml_names",
        "saml_app_ids",
        "saml_other_accounts",
        "provisioning",
        "app_accounts",
    ] {
        let sql = format!(
            "SELECT '{table} ' || md5(coalesce(string_agg(t::text, ',' ORDER BY t::text), '')) FROM {table} t"
        );
        all += &fixture.database.value(sql).await;
        all.push('\n');
    }
    let keys =
        "SELECT md5(string_agg((to_jsonb(k) - 'last_used_at')::text, ',' ORDER BY id)) FROM keys k";
    all + &fixture.database.value(keys).await
}

pub(crate) fn waits<T: std::fmt::Debug>(result: Result<T>) -> Asked {
    match result {
        Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => *asked,
        other => panic!("it does not wait: {other:?}"),
    }
}

fn refused(why: ApprovalFailure) -> Error {
    why.into()
}

/// What an agent can ask for that is risky.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Try {
    MakeAdmin,
    MakeOwner,
    MakeAdminsKey,
    /// For an agent that is there.
    AnotherKey,
    KeyForOneApp,
    LoosenRules,
    ShortenLog,
    Offer,
    Accept,
    RemoveCrowd,
    /// The app is open to another organization, whose people have it.
    TurnOff,
    TurnOn,
    RemoveApp,
    Close,
    RemoveRole,
    PlanTheCrowdAway,
    /// To a host that the app did not have.
    SendElsewhere,
    MoveFrontCheck,
    AddFrontCheck,
    LaunchElsewhere,
    /// The agent asks to be handed the link.
    InviteByOwnHand,
    TakeAdmin,
    /// Of an app that eleven people have, as are the next.
    NewSecret,
    ReplaceAddresses,
    NewProxyKey,
    EndFrontCheck,
    WithoutPkce,
    /// A visitor's headers that only Hallkeep should send.
    TakeSentHeaders,
}

impl Try {
    const ALL: [Self; 28] = [
        Self::MakeAdmin,
        Self::MakeOwner,
        Self::MakeAdminsKey,
        Self::AnotherKey,
        Self::KeyForOneApp,
        Self::LoosenRules,
        Self::ShortenLog,
        Self::Offer,
        Self::Accept,
        Self::RemoveCrowd,
        Self::TurnOff,
        Self::TurnOn,
        Self::RemoveApp,
        Self::Close,
        Self::RemoveRole,
        Self::PlanTheCrowdAway,
        Self::SendElsewhere,
        Self::MoveFrontCheck,
        Self::AddFrontCheck,
        Self::LaunchElsewhere,
        Self::InviteByOwnHand,
        Self::TakeAdmin,
        Self::NewSecret,
        Self::ReplaceAddresses,
        Self::NewProxyKey,
        Self::EndFrontCheck,
        Self::WithoutPkce,
        Self::TakeSentHeaders,
    ];

    fn risks(self) -> BTreeSet<Risk> {
        let risks: &[Risk] = match self {
            Self::MakeAdmin => &[Risk::MakesAdmin],
            Self::MakeOwner => &[Risk::MakesOwner],
            Self::MakeAdminsKey | Self::AnotherKey | Self::KeyForOneApp => &[Risk::MakesKey],
            Self::LoosenRules | Self::WithoutPkce | Self::TakeSentHeaders => {
                &[Risk::ChangesSignInRules]
            }
            Self::ShortenLog => &[Risk::ShortensLog],
            Self::Offer | Self::TurnOn => &[Risk::OpensToOthers],
            Self::Accept => &[Risk::TakesInApp],
            Self::RemoveCrowd | Self::PlanTheCrowdAway => &[Risk::TakesFromMany],
            Self::TurnOff | Self::RemoveRole => &[Risk::TakesFromMany, Risk::TakesFromOthers],
            Self::RemoveApp => &[
                Risk::LosesForGood,
                Risk::TakesFromMany,
                Risk::TakesFromOthers,
            ],
            Self::Close => &[Risk::TakesFromOthers],
            Self::SendElsewhere
            | Self::MoveFrontCheck
            | Self::AddFrontCheck
            | Self::LaunchElsewhere => &[Risk::SendsElsewhere],
            Self::InviteByOwnHand => &[Risk::HandsLink],
            Self::TakeAdmin => &[Risk::TakesHighRole],
            Self::NewSecret | Self::ReplaceAddresses | Self::NewProxyKey | Self::EndFrontCheck => {
                &[Risk::StopsSignIn]
            }
        };
        risks.iter().copied().collect()
    }
}

/// A place where each of them can be tried.
struct Place {
    fixture: Fixture,
    crowd: GroupId,
    offer: hallkeep_core::OfferId,
    plan: hallkeep_core::PlanId,
}

impl Place {
    async fn new(what: Try) -> Self {
        let fixture = Fixture::create().await;
        fixture.database.run("TRUNCATE managed").await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (crowd, _) = a_crowd(&fixture, 11).await;
        // B has offered its app here.
        let by_b = Acting::operator(b.organization);
        let theirs = Ref::Id(b.app);
        let offer = store.offer_app(&by_b, &theirs, a.organization, None, now());
        let offer = offer.await.unwrap().into_inner().id;
        let open = [
            Try::TurnOff,
            Try::TurnOn,
            Try::RemoveApp,
            Try::Close,
            Try::RemoveRole,
        ];
        if open.contains(&what) {
            fixture
                .open_app(a.app, a.organization, b.organization)
                .await;
            let role = Ref::Id(a.app_role);
            let to = Holder::Group(Ref::Id(b.group));
            let app = Ref::Id(a.app);
            let given = store.grant(&by_b, &app, &to, Some(&role), None, now());
            given.await.unwrap();
        }
        let sql = match what {
            Try::TurnOn => "UPDATE apps SET disabled_at = now()",
            Try::AddFrontCheck => "TRUNCATE front_checks CASCADE",
            // All of the crowd has it by the role in the app.
            Try::RemoveRole => {
                "SET session_replication_role = replica; UPDATE access a SET role_id =
                (SELECT id FROM roles r WHERE r.app_id = a.app_id) WHERE group_id IS NOT NULL"
            }
            _ => "SELECT 1",
        };
        fixture.database.run(sql).await;
        let agent = owners_agent(&fixture, "planner", 50).await;
        let wanted = Wanted {
            file: "main".to_owned(),
            allow_remove: true,
            groups: vec![WantedGroup {
                name: "crowd".to_owned(),
                members: Some(Vec::new()),
                ..WantedGroup::default()
            }],
            // And a hundred that harm nobody.
            apps: (0..100)
                .map(|n| WantedApp {
                    name: format!("new-{n}"),
                    title: Some(format!("New {n}")),
                    redirect_addresses: Some(at(vec!["https://new.example.com/back".to_owned()])),
                    ..WantedApp::default()
                })
                .collect(),
            ..Wanted::default()
        };
        let plan = store.make_plan(&agent, &wanted, now()).await.unwrap().id;
        Self {
            fixture,
            crowd,
            offer,
            plan,
        }
    }

    /// With a store that can carry a person's yes.
    async fn attempt(
        &self,
        store: &Store,
        by: &Acting,
        what: Try,
        at: OffsetDateTime,
    ) -> Result<()> {
        let (a, b) = (&self.fixture.a, &self.fixture.b);
        let app = Ref::Id(a.app);
        let switched = |on| AppChange {
            enabled: Some(on),
            ..AppChange::default()
        };
        let key = |name: &str, role| NewKey {
            expires_at: at + time::Duration::HOUR,
            ..key_for(name, role, 60)
        };
        match what {
            Try::MakeAdmin => store
                .give_role(by, a.member.membership, Role::Admin)
                .await
                .map(drop),
            Try::MakeOwner => store
                .give_role(by, a.member.membership, Role::Owner)
                .await
                .map(drop),
            Try::MakeAdminsKey => store
                .add_key(by, &key("new", Role::Admin), None, at)
                .await
                .map(drop),
            Try::AnotherKey => {
                let own = NewKey {
                    role: None,
                    ..key("planner", Role::Owner)
                };
                store.add_key(by, &own, None, at).await.map(drop)
            }
            Try::KeyForOneApp => {
                let one = NewKey {
                    apps: Some(vec![app]),
                    ..key("new", Role::Admin)
                };
                store.add_key(by, &one, None, at).await.map(drop)
            }
            Try::LoosenRules => {
                let change = RulesChange {
                    longest_hours: Some(500),
                    ..RulesChange::default()
                };
                store.change_rules(by, None, &change, at).await.map(drop)
            }
            Try::ShortenLog => {
                let change = SettingsChange {
                    audit_kept_days: Some(30),
                    ..SettingsChange::default()
                };
                store.change_settings(by, None, &change).await.map(drop)
            }
            Try::Offer => store
                .offer_app(by, &app, b.organization, None, at)
                .await
                .map(drop),
            Try::Accept => store.accept_offer(by, self.offer).await.map(drop),
            Try::RemoveCrowd => store.remove_group(by, &Ref::Id(self.crowd)).await.map(drop),
            Try::TurnOff => store
                .change_app(by, &app, None, &switched(false), at)
                .await
                .map(drop),
            Try::TurnOn => store
                .change_app(by, &app, None, &switched(true), at)
                .await
                .map(drop),
            Try::RemoveApp => store.remove_app(by, &app, None).await.map(drop),
            Try::Close => store.close_app(by, &app, b.organization).await.map(drop),
            Try::RemoveRole => store
                .remove_app_role(by, &app, &Ref::Id(a.app_role), None)
                .await
                .map(drop),
            Try::PlanTheCrowdAway => store.apply_plan(by, self.plan, at).await.map(drop),
            Try::SendElsewhere => {
                let elsewhere = AppChange {
                    redirect_addresses: Some(vec!["https://evil.example.com/callback".to_owned()]),
                    ..AppChange::default()
                };
                let changed = store.change_app(by, &app, None, &elsewhere, at).await;
                changed.map(drop)
            }
            Try::AddFrontCheck => {
                let new = NewFrontCheck {
                    host: "evil.example.com".to_owned(),
                    proxy_key: [4; 32],
                    proxy_networks: Vec::new(),
                    refuse_sent_headers: true,
                };
                let added = store.add_front_check(by, &app, None, &new, None, at).await;
                added.map(drop)
            }
            Try::LaunchElsewhere => {
                let elsewhere = AppChange {
                    launch_address: Some(Some("https://evil.example.com/".to_owned())),
                    ..AppChange::default()
                };
                let changed = store.change_app(by, &app, None, &elsewhere, at).await;
                changed.map(drop)
            }
            Try::InviteByOwnHand => {
                let new = NewInvitation {
                    address: "robin@example.com".to_owned(),
                    name: None,
                    role: Role::Member,
                    groups: Vec::new(),
                    link: NewLink {
                        hash: [9; 32],
                        letter: None,
                        handed: true,
                    },
                };
                store.invite(by, &new, None, at).await.map(drop)
            }
            Try::TakeAdmin => store
                .take_role(by, a.admin.membership, Role::Admin)
                .await
                .map(drop),
            Try::NewSecret => store
                .new_app_secret(by, &app, None, [9; 32], false, now())
                .await
                .map(drop),
            Try::ReplaceAddresses => {
                let others = AppChange {
                    redirect_addresses: Some(vec!["https://wiki.example.com/other".to_owned()]),
                    ..AppChange::default()
                };
                let changed = store.change_app(by, &app, None, &others, at).await;
                changed.map(drop)
            }
            Try::NewProxyKey => store.new_proxy_key(by, &app, None, [9; 32]).await.map(drop),
            Try::EndFrontCheck => store.end_front_check(by, &app, None).await.map(drop),
            Try::WithoutPkce => {
                let without = AppChange {
                    pkce_required: Some(false),
                    ..AppChange::default()
                };
                let changed = store.change_app(by, &app, None, &without, at).await;
                changed.map(drop)
            }
            Try::TakeSentHeaders => {
                let takes = FrontCheckChange {
                    refuse_sent_headers: Some(false),
                    ..FrontCheckChange::default()
                };
                let changed = store.change_front_check(by, &app, None, &takes).await;
                changed.map(drop)
            }
            Try::MoveFrontCheck => {
                let elsewhere = FrontCheckChange {
                    host: Some("evil.example.com".to_owned()),
                    ..FrontCheckChange::default()
                };
                let changed = store.change_front_check(by, &app, None, &elsewhere).await;
                changed.map(drop)
            }
        }
    }
}

/// Refusal R26. Each risky change of an agent waits, and nothing of it is there before someone says yes.
/// Then it is made as it was shown, and the log names the agent, the key, and who allowed it. A person
/// makes the same with a sign-in from the last minutes, and not with one from before.
#[tokio::test]
async fn each_risky_change_waits_for_a_person() {
    let (pairs, none) = Try::ALL.as_chunks::<2>();
    assert_eq!(none, []);
    for [one, two] in pairs {
        let _until_all_are_done = tokio::join!(
            Box::pin(agent_waits(*one)),
            Box::pin(agent_waits(*two)),
            Box::pin(person_signs_in_again(*one)),
            Box::pin(person_signs_in_again(*two)),
        );
    }
}

async fn agent_waits(what: Try) -> Place {
    let place = Place::new(what).await;
    let (fixture, store) = (&place.fixture, &place.fixture.store);
    let by = with(store, 50).await;
    let before = everything(fixture).await;
    let at = now();
    let asked = waits(place.attempt(store, &by, what, at).await);
    assert_eq!(asked.risks, what.risks(), "{what:?}");
    assert_eq!(
        everything(fixture).await,
        before,
        "{what:?}: something was saved"
    );
    let owners = [Try::MakeOwner, Try::ShortenLog, Try::AnotherKey];
    let needs = if owners.contains(&what) {
        Role::Owner
    } else {
        Role::Admin
    };
    assert_eq!(asked.needs, needs, "{what:?}");

    let approval = store.ask(&by, &to_ask(asked.clone()), now()).await.unwrap();
    assert_eq!(
        (approval.state, &approval.asked),
        (ApprovalState::Waits, &asked)
    );
    // The same is shown, though what it makes gets another id each time.
    let again = waits(place.attempt(store, &by, what, at).await);
    assert_eq!(again.seen, asked.seen, "{what:?}");

    let person = owner(fixture).await;
    let yes = Yes {
        approval: approval.id,
        by: person.clone(),
        seen: asked.seen.clone(),
    };
    let allowed = store.with_yes(yes);
    // The plan was made by its owner's role, whose steps are the same now that there is an owner.
    let done = place.attempt(&allowed, &by, what, at).await;
    assert_eq!(done, Ok(()), "{what:?}");
    assert_ne!(everything(fixture).await, before, "{what:?}");
    let approval = store.approval(&person, approval.id, now()).await.unwrap();
    assert_eq!(approval.state, ApprovalState::Approved);
    assert_eq!(
        approval.answered_by.unwrap().id,
        fixture.a.shared.membership
    );
    let id = approval.id;
    let log = format!(
            "SELECT string_agg(DISTINCT actor || ' ' || actor_name || ' ' || (kind = 'approval_answered')
                || ' ' || (key_id IS NOT NULL), ', ') FROM audit_log
            WHERE approval_id = '{id}' AND organization_id = '{}'",
            fixture.a.organization
        );
    let log = fixture.database.value(log).await;
    assert_eq!(
        log, "agent planner false true, person shared true false",
        "{what:?}"
    );
    // A yes is good for one change.
    let twice = place.attempt(&allowed, &by, what, at).await;
    let over = ApprovalFailure::NoLongerWaits(ApprovalState::Approved);
    assert_eq!(twice, Err(refused(over)), "{what:?}");
    place
}

async fn person_signs_in_again(what: Try) -> Place {
    let place = Place::new(what).await;
    let fixture = &place.fixture;
    let person = owner(fixture).await;
    signed_in_before(fixture, 16).await;
    let before = everything(fixture).await;
    let late = place.attempt(&fixture.store, &person, what, now()).await;
    assert_eq!(late, Err(refused(ApprovalFailure::SignInAgain)), "{what:?}");
    assert_eq!(
        everything(fixture).await,
        before,
        "{what:?}: something was saved"
    );
    signed_in_before(fixture, 14).await;
    let done = place.attempt(&fixture.store, &person, what, now()).await;
    assert_eq!(done, Ok(()), "{what:?}");
    place
}

/// Refusal R26. Ten changes that each take one person's access are the same as one that takes ten.
#[tokio::test]
async fn many_small_changes_count_as_the_large_one_that_they_are() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (group, members) = a_crowd(&fixture, 13).await;
    let group = Ref::Id(group);
    let one = agent(store, a, "one", [1; 32]).await.0;
    let two = agent(store, a, "two", [2; 32]).await.0;
    let out =
        async |by: &Acting, member: MembershipId| store.remove_from_group(by, &group, member).await;
    // It is one count for all agents, or each of a thousand would have its own ten.
    for (number, member) in members[..10].iter().enumerate() {
        let by = if number % 2 == 0 { &one } else { &two };
        out(by, *member).await.unwrap();
    }
    for by in [&one, &two] {
        let asked = waits(out(by, members[10]).await);
        assert_eq!((asked.lose, asked.lately), (1, 10));
        assert_eq!(asked.risks, [Risk::TakesFromMany].into());
        assert_eq!(asked.losers[0].id, members[10]);
    }
    // Whoever lost it before and was given it again counts once.
    store.add_to_group(&one, &group, members[0]).await.unwrap();
    out(&one, members[0]).await.unwrap();
    // What takes nothing from anybody goes on: they have the app in another way.
    let to = Holder::Person(members[11]);
    store
        .grant(&one, &Ref::Id(a.app), &to, None, None, now())
        .await
        .unwrap();
    out(&one, members[11]).await.unwrap();
    // A person has a count of their own, and a day later it begins anew.
    let person = inside(store, a, &a.admin).await;
    out(&person, members[10]).await.unwrap();
    waits(out(&one, members[12]).await);
    let later = "SET session_replication_role = replica;
        UPDATE access_lost SET expires_at = now() - interval '1 second'";
    fixture.database.run(later).await;
    out(&one, members[12]).await.unwrap();
}

/// Whoever left or lost a role counts, though they had no app. Whoever keeps another way into their app
/// does not, also when something else of the app changes in the same plan.
#[tokio::test]
async fn who_left_or_lost_a_role_counts_and_who_keeps_a_way_in_does_not() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (group, members) = a_crowd(&fixture, 13).await;
    let by = agent(store, a, "one", [1; 32]).await.0;
    let each_has_it = format!(
        "SET session_replication_role = replica;
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), organization_id, '{}', membership_id FROM group_members
            WHERE group_id = '{group}'",
        a.app
    );
    fixture.database.run(each_has_it).await;
    fixture
        .database
        .run("TRUNCATE managed; TRUNCATE front_checks CASCADE")
        .await;
    let wanted = Wanted {
        file: "main".to_owned(),
        allow_remove: true,
        groups: vec![WantedGroup {
            name: "crowd".to_owned(),
            members: Some(Vec::new()),
            ..WantedGroup::default()
        }],
        apps: vec![WantedApp {
            name: "wiki".to_owned(),
            title: Some("Handbook".to_owned()),
            redirect_addresses: Some(at(vec![
                "https://wiki.example.com/callback".to_owned(),
                "https://wiki.example.com/back".to_owned(),
            ])),
            ..WantedApp::default()
        }],
        ..Wanted::default()
    };
    let plan = store.make_plan(&by, &wanted, now()).await.unwrap().id;
    store.apply_plan(&by, plan, now()).await.unwrap();
    let count = "SELECT count(*) FROM access_lost";
    assert_eq!(fixture.database.value(count).await, "0");

    let ways = "SET session_replication_role = replica; DELETE FROM access";
    fixture.database.run(ways).await;
    let operator = Acting::operator(a.organization);
    for member in &members[..5] {
        store
            .give_role(&operator, *member, Role::Helper)
            .await
            .unwrap();
        store.take_role(&by, *member, Role::Helper).await.unwrap();
    }
    for member in &members[5..10] {
        end_membership(store, &by, *member).await.unwrap();
    }
    let asked = waits(end_membership(store, &by, members[10]).await);
    assert_eq!((asked.lose, asked.lately), (1, 10));
    store
        .give_role(&operator, members[11], Role::Helper)
        .await
        .unwrap();
    waits(store.take_role(&by, members[11], Role::Helper).await);
}

/// Refusal R26. Whether agents need approval is for people, in both directions and whatever the agent's
/// role. And none answers.
#[tokio::test]
async fn no_agent_answers_or_changes_what_waits() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let agent = owners_agent(&fixture, "ops", 1).await;
    let set = async |by: &Acting, on: bool| {
        let change = SettingsChange {
            title: Some(format!("Title {on}")),
            agents_need_approval: Some(on),
            ..SettingsChange::default()
        };
        let set = store.change_settings(by, None, &change).await;
        set.map(|settings| settings.agents_need_approval)
    };
    let for_people = Err(refused(ApprovalFailure::ForPeople));
    let to_admin = store.give_role(&agent, a.member.membership, Role::Admin);
    let asked = waits(to_admin.await);
    let approval = store
        .ask(&agent, &to_ask(asked.clone()), now())
        .await
        .unwrap()
        .id;
    assert_eq!(set(&agent, false).await, for_people);
    let no = store.refuse(&agent, approval, None, now()).await;
    assert_eq!(no.map(drop), Err(refused(ApprovalFailure::ForPeople)));
    // With itself in the place of a person, and with whoever is at the machine, who has no name here.
    for by in [agent.clone(), Acting::operator(a.organization)] {
        let yes = store.with_yes(Yes {
            approval,
            by,
            seen: asked.seen.clone(),
        });
        let given = yes
            .give_role(&agent, a.member.membership, Role::Admin)
            .await;
        assert_eq!(given.map(drop), Err(refused(ApprovalFailure::ForPeople)));
    }

    let person = inside(store, a, &a.admin).await;
    signed_in_before(&fixture, 16).await;
    assert_eq!(
        set(&person, false).await,
        Err(refused(ApprovalFailure::SignInAgain))
    );
    signed_in_before(&fixture, 1).await;
    assert_eq!(set(&person, false).await, Ok(false));
    assert_eq!(set(&agent, true).await, for_people);
    let given = store
        .give_role(&agent, a.member.membership, Role::Admin)
        .await;
    assert!(given.is_ok(), "it is turned off: {given:?}");
    let taken = store
        .take_role(&agent, a.member.membership, Role::Admin)
        .await;
    assert!(taken.is_ok(), "{taken:?}");
    assert_eq!(set(&Acting::operator(a.organization), true).await, Ok(true));
    waits(
        store
            .give_role(&agent, a.member.membership, Role::Admin)
            .await,
    );
}

/// Refusal R26. Between the asking and the yes the world goes on, and all of it is judged again.
#[tokio::test]
async fn a_yes_is_judged_when_the_change_is_made() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let operator = Acting::operator(a.organization);
    let admin = inside(store, a, &a.admin).await;
    let agent = owners_agent(&fixture, "ops", 1).await;
    let member = a.member.membership;
    let asked = waits(store.give_role(&agent, member, Role::Admin).await);
    let to_owner = waits(store.give_role(&agent, member, Role::Owner).await);
    let approval = store
        .ask(&agent, &to_ask(asked.clone()), now())
        .await
        .unwrap()
        .id;
    let approval_owner = store
        .ask(&agent, &to_ask(to_owner.clone()), now())
        .await
        .unwrap()
        .id;
    let before = everything(&fixture).await;
    let yes = |approval, by: &Acting, asked: &Asked| {
        store.with_yes(Yes {
            approval,
            by: by.clone(),
            seen: asked.seen.clone(),
        })
    };
    let make = async |store: &Store, by: &Acting, role: Role| {
        store.give_role(by, member, role).await.map(drop)
    };

    // The person's role reaches as far as what they allow.
    let made = make(&yes(approval_owner, &admin, &to_owner), &agent, Role::Owner).await;
    assert_eq!(made, Err(NotAllowed::AboveOwnRole.into()));
    // The yes is for this change, for this agent, and for what was shown.
    let made = make(&yes(approval, &admin, &asked), &agent, Role::Owner).await;
    assert_eq!(
        made,
        Err(NotAllowed::AboveOwnRole.into()),
        "no more than the admin may"
    );
    let owner_by = owner(&fixture).await;
    let made = make(&yes(approval, &owner_by, &asked), &agent, Role::Owner).await;
    let Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(now_is)))) = made else {
        panic!("{made:?}");
    };
    assert_eq!(now_is.seen, to_owner.seen);
    let other = owners_agent(&fixture, "other", 2).await;
    let made = make(&yes(approval, &admin, &asked), &other, Role::Admin).await;
    assert_eq!(made, Err(NotAllowed::Permission.into()));
    let made = make(&yes(approval, &admin, &to_owner), &agent, Role::Admin).await;
    assert!(matches!(
        made,
        Err(Error::Management(Failure::Approval(
            ApprovalFailure::Changed(_)
        )))
    ));
    // Whom it is about has another name by now, so the page showed something else.
    let renamed = "UPDATE memberships SET name = 'Someone' WHERE name = 'member'";
    database.run(renamed).await;
    let made = make(&yes(approval, &admin, &asked), &agent, Role::Admin).await;
    let Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(now_is)))) = made else {
        panic!("{made:?}");
    };
    assert_ne!(now_is.seen, asked.seen);
    database
        .run("UPDATE memberships SET name = 'member' WHERE name = 'Someone'")
        .await;

    // Who signed in long ago, who lost the role, who signed out.
    signed_in_before(&fixture, 16).await;
    let made = make(&yes(approval, &admin, &asked), &agent, Role::Admin).await;
    assert_eq!(made, Err(refused(ApprovalFailure::SignInAgain)));
    signed_in_before(&fixture, 1).await;
    store
        .take_role(&operator, a.admin.membership, Role::Admin)
        .await
        .unwrap();
    let made = make(&yes(approval, &admin, &asked), &agent, Role::Admin).await;
    assert_eq!(made, Err(NotAllowed::Permission.into()));
    store
        .give_role(&operator, a.admin.membership, Role::Admin)
        .await
        .unwrap();
    store
        .end_session(a.admin.person, a.admin.session, now())
        .await
        .unwrap();
    let made = make(&yes(approval, &admin, &asked), &agent, Role::Admin).await;
    assert_eq!(made, Err(NotAllowed::Permission.into()));

    // Nothing of all that was done.
    let is = everything(&fixture).await;
    let line = |all: &str, table: &str| {
        all.lines()
            .find(|line| line.starts_with(table))
            .unwrap()
            .to_owned()
    };
    assert_eq!(line(&is, "groups"), line(&before, "groups"));
    let admins = "SELECT count(*) FROM membership_roles h JOIN roles r ON r.id = h.role_id
        WHERE r.key IN ('admin', 'owner') AND h.membership_id = ";
    assert_eq!(database.value(format!("{admins}'{member}'")).await, "0");

    // The day is over, and a no is a no.
    let start = store.start_session(a.admin.person, SignedInBy::Passkey, [9; 32], now());
    let session = start.await.unwrap().unwrap();
    let admin = hallkeep_core::decide_inside(store, a.admin.person, a.organization, session, now());
    let admin = admin.await.unwrap().unwrap();
    let no = store.refuse(&admin, approval_owner, None, now()).await;
    assert_eq!(
        no.map(drop),
        Err(NotAllowed::Permission.into()),
        "an owner says that"
    );
    let no = store
        .refuse(&owner_by, approval_owner, None, now())
        .await
        .unwrap();
    assert_eq!(no.state, ApprovalState::Refused);
    let made = make(
        &yes(approval_owner, &owner_by, &to_owner),
        &agent,
        Role::Owner,
    )
    .await;
    let over = |state| Err(refused(ApprovalFailure::NoLongerWaits(state)));
    assert_eq!(made, over(ApprovalState::Refused));
    let past = "SET session_replication_role = replica;
        UPDATE approvals SET expires_at = now() - interval '1 second' WHERE id = ";
    database.run(format!("{past}'{approval}'")).await;
    let made = make(&yes(approval, &admin, &asked), &agent, Role::Admin).await;
    assert_eq!(made, over(ApprovalState::Expired));
    // The agent's key ended.
    let approval = store
        .ask(&agent, &to_ask(asked.clone()), now())
        .await
        .unwrap()
        .id;
    store
        .end_agent(&operator, &Ref::Name("ops".to_owned()), now())
        .await
        .unwrap();
    let made = make(&yes(approval, &admin, &asked), &agent, Role::Admin).await;
    assert_eq!(made, over(ApprovalState::AgentGone));
    let request = store.request_that_waits(&admin, approval, now()).await;
    assert_eq!(request.map(drop), over(ApprovalState::AgentGone));
}

/// Refusal R26. Whoever an agent works for could make the change themselves, so their yes counts, with a
/// sign-in from now and as far as their role goes.
#[tokio::test]
async fn whoever_an_agent_works_for_answers_as_anyone_with_their_role() {
    let fixture = Fixture::create().await;
    fixture.agents_need_no_approval().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let operator = Acting::operator(a.organization);
    let admin = inside(store, a, &a.admin).await;
    // Through another agent between, too.
    store
        .add_key(&admin, &key_for("first", Role::Admin, 1), None, now())
        .await
        .unwrap();
    let first = with(store, 1).await;
    store
        .add_key(&first, &key_for("second", Role::Admin, 2), None, now())
        .await
        .unwrap();
    let agent = with(store, 2).await;
    database
        .run("UPDATE organizations SET agents_need_approval = true")
        .await;

    let member = a.member.membership;
    let asked = waits(store.give_role(&agent, member, Role::Admin).await);
    let approval = store
        .ask(&agent, &to_ask(asked.clone()), now())
        .await
        .unwrap();
    assert_eq!(approval.on_word_of.as_ref().unwrap().id, a.admin.membership);
    let yes = store.with_yes(Yes {
        approval: approval.id,
        by: admin.clone(),
        seen: asked.seen,
    });
    let make = async || yes.give_role(&agent, member, Role::Admin).await.map(drop);
    signed_in_before(&fixture, 16).await;
    assert_eq!(make().await, Err(refused(ApprovalFailure::SignInAgain)));
    signed_in_before(&fixture, 1).await;
    assert_eq!(make().await, Ok(()));
    // To take back what one's own agent asked for is always possible.
    let third = key_for("third", Role::Admin, 3);
    let asked = waits(store.add_key(&agent, &third, None, now()).await);
    let approval = store.ask(&agent, &to_ask(asked), now()).await.unwrap().id;
    // Also with too low a role by now, which nobody else can do.
    for whom in [&a.admin, &a.member] {
        let (id, was, is) = (whom.membership, Role::Admin, Role::Auditor);
        store.give_role(&operator, id, is).await.unwrap();
        store.take_role(&operator, id, was).await.unwrap();
    }
    let other = inside(store, a, &a.member).await;
    let no = store.refuse(&other, approval, None, now()).await;
    assert_eq!(no.map(drop), Err(NotAllowed::Permission.into()));
    let admin = inside(store, a, &a.admin).await;
    assert_eq!(admin.role(), Role::Auditor);
    let no = store.refuse(&admin, approval, None, now()).await.unwrap();
    assert_eq!(no.state, ApprovalState::Refused);
}

/// Refusal R26. Whoever a change is about answers it neither with a yes nor with a no, also when the agent
/// works for them, as long as somebody else can. Otherwise they do what they could do by hand.
#[tokio::test]
async fn whoever_a_change_is_about_does_not_answer_it() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let boss = owner(&fixture).await;
    let kim = a.admin.membership;
    let admin = inside(store, a, &a.admin).await;
    let theirs = key_for("theirs", Role::Admin, 5);
    store.add_key(&admin, &theirs, None, now()).await.unwrap();
    let agents = [owners_agent(&fixture, "ops", 1).await, with(store, 5).await];
    let another = hallkeep_core::MemberChange {
        address: Some("kim-now@example.com".to_owned()),
        ..hallkeep_core::MemberChange::default()
    };
    for agent in &agents {
        for asked in [
            waits(store.end_membership(agent, kim, now()).await),
            waits(store.take_role(agent, kim, Role::Admin).await),
            waits(store.change_person(agent, kim, None, &another).await),
        ] {
            assert_eq!(asked.about(), [kim].into());
            let new = to_ask(asked.clone());
            let approval = store.ask(agent, &new, now()).await.unwrap();
            let is_theirs = approval
                .on_word_of
                .as_ref()
                .is_some_and(|word| word.id == kim);
            let may = if is_theirs {
                MayAllow::AboutThemselves
            } else {
                MayAllow::Nobody
            };
            assert_eq!(approval.may_allow, may);
            let about = || refused(ApprovalFailure::AboutThemselves);
            let id = approval.id;
            assert_eq!(store.may_allow(&admin, id).await, Err(about()));
            let no = store.refuse(&admin, id, None, now()).await;
            assert_eq!(no.map(drop), Err(about()));
            let yes = store.with_yes(Yes {
                approval: id,
                by: admin.clone(),
                seen: asked.seen,
            });
            let yes = yes.end_membership(agent, kim, now()).await;
            assert_eq!(yes.map(drop), Err(about()));
            assert_eq!(store.may_allow(&boss, id).await, Ok(()));
            store.refuse(&boss, id, None, now()).await.unwrap();
        }
    }
    // With nobody else who could, they may. Somebody who is disabled is nobody else.
    let asked = waits(store.change_person(&agents[1], kim, None, &another).await);
    let new = to_ask(asked);
    let id = store.ask(&agents[1], &new, now()).await.unwrap().id;
    let alone = format!(
        "UPDATE people SET disabled_at = now() WHERE id <> '{}'",
        a.admin.person.as_uuid()
    );
    fixture.database.run(alone).await;
    assert_eq!(store.may_allow(&admin, id).await, Ok(()));
    store.refuse(&admin, id, None, now()).await.unwrap();
}

/// The same for access and a place in a group that they lose, which wait once agents took something from ten
/// that day. In a plan that is not among what is shown, and holds all the same. Who loses something with a
/// crowd may answer, or nobody could where an app is everybody's.
#[tokio::test]
async fn whoever_loses_something_by_name_does_not_answer_it() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    fixture.database.run("TRUNCATE managed").await;
    let boss = owner(&fixture).await;
    let kim = a.admin.membership;
    let admin = inside(store, a, &a.admin).await;
    let agent = owners_agent(&fixture, "ops", 1).await;
    let (crowd, members) = a_crowd(&fixture, 10).await;
    let operator = Acting::operator(a.organization);
    let crowd = Ref::Id(crowd);
    store.add_to_group(&operator, &crowd, kim).await.unwrap();
    fixture
        .database
        .run(format!(
            "DELETE FROM access WHERE membership_id = '{kim}';
            DELETE FROM group_members WHERE membership_id = '{kim}' AND group_id = '{}'",
            a.group
        ))
        .await;
    for member in &members {
        let gone = store.remove_from_group(&agent, &crowd, *member).await;
        gone.unwrap();
    }
    let out = waits(store.remove_from_group(&agent, &crowd, kim).await);
    let file = hallkeep_core::Wanted {
        file: "small.toml".to_owned(),
        allow_remove: true,
        groups: vec![hallkeep_core::WantedGroup {
            name: "crowd".to_owned(),
            members: Some(Vec::new()),
            ..hallkeep_core::WantedGroup::default()
        }],
        ..hallkeep_core::Wanted::default()
    };
    let plan = store.make_plan(&agent, &file, now()).await.unwrap();
    let plan = waits(store.apply_plan(&agent, plan.id, now()).await);
    assert!(plan.events.is_empty(), "{:?}", plan.events);
    let app = waits(store.remove_group(&agent, &crowd).await);
    for (asked, is_about) in [(out, true), (plan, true), (app, false)] {
        assert_eq!(asked.about().contains(&kim), is_about);
        let approval = store.ask(&agent, &to_ask(asked), now()).await.unwrap().id;
        let may = store.may_allow(&admin, approval).await;
        let about = refused(ApprovalFailure::AboutThemselves);
        assert_eq!(may, if is_about { Err(about) } else { Ok(()) });
        assert_eq!(store.may_allow(&boss, approval).await, Ok(()));
        store.refuse(&boss, approval, None, now()).await.unwrap();
    }
}

/// Refusal: a yes to what one key asked for is used with another one, of the same agent or of another.
#[tokio::test]
async fn a_yes_is_for_the_key_that_asked() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let operator = Acting::operator(a.organization);
    for (agent, number) in [("one", 1), ("one", 2), ("two", 3)] {
        let key = key_for(agent, Role::Admin, number);
        store.add_key(&operator, &key, None, now()).await.unwrap();
    }
    let member = a.member.membership;
    let asks = with(store, 1).await;
    let asked = waits(store.give_role(&asks, member, Role::Admin).await);
    let approval = store.ask(&asks, &to_ask(asked.clone()), now()).await;
    let yes = store.with_yes(Yes {
        approval: approval.unwrap().id,
        by: inside(store, a, &a.admin).await,
        seen: asked.seen,
    });
    for (number, expected) in [
        (2, Err(NotAllowed::Permission.into())),
        (3, Err(NotAllowed::Permission.into())),
        (1, Ok(())),
    ] {
        let by = with(store, number).await;
        let made = yes.give_role(&by, member, Role::Admin).await;
        assert_eq!(made.map(drop), expected, "{number}");
    }
}

/// Refusal: a recovery that someone begins for themselves by an agent. It stands in for their second step,
/// because somebody else says who they are. So neither whoever made the key says so of themselves, nor
/// whoever says yes.
#[tokio::test]
async fn nobody_says_yes_to_their_own_recovery() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let operator = Acting::operator(a.organization);
    let admin = inside(store, a, &a.admin).await;
    let whom = a.admin.membership;
    let id = JobId::new();
    let started = StartedBy {
        organization: a.organization,
        membership: whom,
        unless_come: false,
    };
    let job = NewJob {
        id,
        whose: Whose::Nobody,
        app: None,
        key: id.to_string(),
        work: Work::SendRecovery {
            started: Some(started),
        },
        sealed: None,
    };
    let own = Err(Error::from(NotAllowed::OwnRecovery));

    // Whoever made the key that asks. It is refused at once, and nobody is asked.
    let mine = key_for("mine", Role::Admin, 1);
    fixture.agents_need_no_approval().await;
    store.add_key(&admin, &mine, None, now()).await.unwrap();
    database
        .run("UPDATE organizations SET agents_need_approval = true")
        .await;
    let mine = with(store, 1).await;
    assert_eq!(store.start_recovery(&mine, whom, &job, now()).await, own);

    // Whoever says yes to an agent that somebody else gave a key.
    let theirs = key_for("theirs", Role::Admin, 2);
    store
        .add_key(&operator, &theirs, None, now())
        .await
        .unwrap();
    let agent = with(store, 2).await;
    let asked = waits(store.start_recovery(&agent, whom, &job, now()).await);
    let ask = async |asked: &Asked| {
        let approval = store.ask(&agent, &to_ask(asked.clone()), now()).await;
        approval.unwrap().id
    };
    let answers = async |approval: ApprovalId, by: &Acting| {
        let yes = store.with_yes(Yes {
            approval,
            by: by.clone(),
            seen: asked.seen.clone(),
        });
        yes.start_recovery(&agent, whom, &job, now()).await
    };
    let approval = ask(&asked).await;
    assert_eq!(store.may_allow(&admin, approval).await, own);
    assert_eq!(answers(approval, &admin).await, own);
    // The change says so by itself, whatever was kept of it.
    let silent = ask(&Asked {
        events: Vec::new(),
        ..asked.clone()
    })
    .await;
    assert_eq!(store.may_allow(&admin, silent).await, Ok(()));
    assert_eq!(answers(silent, &admin).await, own);
    let sent = "SELECT count(*) FROM jobs WHERE kind = 'send_recovery'";
    assert_eq!(database.value(sent).await, "0");

    // It waits still, for somebody else.
    store
        .give_role(&operator, a.member.membership, Role::Admin)
        .await
        .unwrap();
    let other = inside(store, a, &a.member).await;
    assert_eq!(store.may_allow(&other, approval).await, Ok(()));
    assert_eq!(answers(approval, &other).await, Ok(()));
    assert_eq!(database.value(sent).await, "1");
}

/// Both who gives the key and who says yes have to be good still when the change is saved. Where the one
/// who said yes has signed out meanwhile, nothing is.
#[tokio::test]
async fn a_yes_of_whoever_signs_out_while_it_is_saved_saves_nothing() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let operator = Acting::operator(a.organization);
    let shared = a.shared.membership;
    let role = store.give_role(&operator, shared, Role::Admin).await;
    role.unwrap();
    // The key is another person's, so the change is on their word too.
    let maker = inside(store, a, &a.shared).await;
    fixture.agents_need_no_approval().await;
    let theirs = key_for("theirs", Role::Admin, 1);
    store.add_key(&maker, &theirs, None, now()).await.unwrap();
    database
        .run("UPDATE organizations SET agents_need_approval = true")
        .await;
    let agent = with(store, 1).await;
    let whom = a.member.membership;
    let asked = waits(store.give_role(&agent, whom, Role::Admin).await);
    let approval = store.ask(&agent, &to_ask(asked.clone()), now()).await;
    let approval = approval.unwrap().id;
    database
        .run(
            "CREATE FUNCTION public.slow() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN PERFORM pg_sleep(2); RETURN NULL; END $$;
            CREATE TRIGGER slow AFTER INSERT ON membership_roles
                FOR EACH STATEMENT EXECUTE FUNCTION public.slow()",
        )
        .await;
    let admin = inside(store, a, &a.admin).await;
    let yes = store.with_yes(Yes {
        approval,
        by: admin,
        seen: asked.seen,
    });
    let signs_out = async {
        database.until_one_sleeps().await;
        let (person, session) = (a.admin.person, a.admin.session);
        store.end_session(person, session, now()).await.unwrap();
    };
    let (done, ()) = tokio::join!(yes.give_role(&agent, whom, Role::Admin), signs_out);
    assert_eq!(done.map(drop), Err(NotAllowed::Permission.into()));
    let admins = "SELECT count(*) FROM membership_roles h JOIN roles r ON r.id = h.role_id
        WHERE r.key = 'admin' AND h.membership_id = ";
    assert_eq!(database.value(format!("{admins}'{whom}'")).await, "0");
}

/// Refusal R26. Nobody but an owner changes an owner, and that is said before an admin is asked: the page shows
/// them no yes that would be refused.
#[tokio::test]
async fn whatever_changes_an_owner_takes_the_word_of_an_owner() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let operator = Acting::operator(a.organization);
    let whom = a.shared.membership;
    let id = JobId::new();
    let job = NewJob {
        id,
        whose: Whose::Nobody,
        app: None,
        key: id.to_string(),
        work: Work::SendRecovery {
            started: Some(StartedBy {
                organization: a.organization,
                membership: whom,
                unless_come: false,
            }),
        },
        sealed: None,
    };
    let key = key_for("theirs", Role::Owner, 1);
    store.add_key(&operator, &key, None, now()).await.unwrap();
    let agent = with(store, 1).await;
    let recovery = async || waits(store.start_recovery(&agent, whom, &job, now()).await);
    let role = async || waits(store.give_role(&agent, whom, Role::Admin).await);
    let address = async || {
        let change = MemberChange {
            address: Some("other@example.com".to_owned()),
            ..MemberChange::default()
        };
        waits(store.change_person(&agent, whom, None, &change).await)
    };
    let needs = async || [recovery().await, role().await, address().await].map(|asked| asked.needs);
    assert_eq!(needs().await, [Role::Admin; 3]);
    store.give_role(&operator, whom, Role::Owner).await.unwrap();
    assert_eq!(needs().await, [Role::Owner; 3]);

    let asked = recovery().await;
    let approval = store.ask(&agent, &to_ask(asked.clone()), now()).await;
    let approval = approval.unwrap().id;
    let admin = inside(store, a, &a.admin).await;
    let above = Err(Error::from(NotAllowed::AboveOwnRole));
    assert_eq!(store.may_allow(&admin, approval).await, above);
    store
        .give_role(&operator, a.member.membership, Role::Owner)
        .await
        .unwrap();
    let owner = inside(store, a, &a.member).await;
    assert_eq!(store.may_allow(&owner, approval).await, Ok(()));
    let yes = store.with_yes(Yes {
        approval,
        by: owner,
        seen: asked.seen,
    });
    let done = yes.start_recovery(&agent, whom, &job, now()).await;
    assert_eq!(done, Ok(()));
}

/// Of all that waits, the report names what waits for nobody any more once they have left, and nothing else.
#[tokio::test]
async fn only_what_stops_with_somebody_is_named_when_they_leave() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let operator = Acting::operator(a.organization);
    let whom = a.member.membership;
    let (_, others) = a_crowd(&fixture, 1).await;
    store.give_role(&operator, whom, Role::Admin).await.unwrap();
    let leaves = inside(store, a, &a.member).await;
    fixture.agents_need_no_approval().await;
    let add = async |by: &Acting, name: &str, number: u8| {
        let key = key_for(name, Role::Admin, number);
        store.add_key(by, &key, None, now()).await.unwrap();
        with(store, number).await
    };
    let first = add(&leaves, "first", 1).await;
    // Made with a key of theirs, so it goes back to them as well.
    let second = add(&first, "second", 2).await;
    let theirs = add(&operator, "theirs", 3).await;
    database
        .run("UPDATE organizations SET agents_need_approval = true")
        .await;
    let ask = async |agent: &Acting| {
        let asked = waits(store.give_role(agent, others[0], Role::Admin).await);
        let approval = store.ask(agent, &to_ask(asked), now()).await;
        approval.unwrap().id
    };
    let (by_first, by_second) = (ask(&first).await, ask(&second).await);
    ask(&theirs).await;
    let named = async || {
        let report = store.before_leaving(&operator, whom, now()).await.unwrap();
        assert!(!report.unread.contains(&Part::Requests));
        let requests = report.requests.iter().map(|one| one.id);
        requests.collect::<Vec<_>>()
    };
    let all = vec![by_first, by_second];
    assert_eq!(named().await, all);

    // Each of these is over already, and is not over because they leave.
    let (of_first, first_key) = (
        format!("WHERE id = '{by_first}'"),
        format!("WHERE id = (SELECT key_id FROM approvals WHERE id = '{by_first}')"),
    );
    let first_agent = format!("WHERE id = (SELECT agent_id FROM keys {first_key})");
    let past = "expires_at = clock_timestamp() - interval '1 millisecond'";
    let later = "expires_at = clock_timestamp() + interval '1 day'";
    let ends = ("ended_at = clock_timestamp()", "ended_at = NULL");
    let outdated = (
        "outdated_at = now(), request = NULL",
        "outdated_at = NULL, request = 'kept'",
    );
    for (table, of, (over, again)) in [
        ("approvals", &of_first, (past, later)),
        ("approvals", &of_first, outdated),
        ("keys", &first_key, (past, later)),
        ("keys", &first_key, ends),
        ("agents", &first_agent, ends),
    ] {
        let set = async |what: &str| {
            let set =
                format!("SET session_replication_role = replica; UPDATE {table} SET {what} {of}");
            database.run(set).await;
        };
        set(over).await;
        assert_eq!(named().await, [by_second], "{table}: {over}");
        set(again).await;
        assert_eq!(named().await, all, "{table}: {again}");
    }
    let admin = inside(store, a, &a.admin).await;
    store.refuse(&admin, by_second, None, now()).await.unwrap();
    assert_eq!(named().await, [by_first]);
    // What stopped with them once is not named again when they come back and leave a second time.
    end_membership(store, &operator, whom).await.unwrap();
    let back = format!(
        "SET session_replication_role = replica;
        UPDATE memberships SET ended_at = NULL, back_since = clock_timestamp() WHERE id = '{whom}'"
    );
    database.run(back).await;
    assert_eq!(named().await, []);
    // One of another organization has nothing to do with it.
    let elsewhere = Acting::operator(fixture.b.organization);
    let report = store.before_leaving(&elsewhere, whom, now()).await;
    assert_eq!(report.err(), Some(missing(Thing::Person)));
}

/// Refusal R26. With somebody go the requests of the agents that work for them, also when they come back, and
/// the report names those agents. What they said yes to was done then, so none of it is open.
#[tokio::test]
async fn whoever_leaves_takes_along_what_their_agents_asked_for() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let operator = Acting::operator(a.organization);
    let whom = a.member.membership;
    let (_, others) = a_crowd(&fixture, 2).await;
    store.give_role(&operator, whom, Role::Admin).await.unwrap();
    let leaves = inside(store, a, &a.member).await;
    fixture.agents_need_no_approval().await;
    for (by, name, number) in [(&leaves, "mine", 1), (&operator, "theirs", 2)] {
        let key = key_for(name, Role::Admin, number);
        store.add_key(by, &key, None, now()).await.unwrap();
    }
    database
        .run("UPDATE organizations SET agents_need_approval = true")
        .await;
    let (mine, theirs) = (with(store, 1).await, with(store, 2).await);
    let ask = async |agent: &Acting, member: MembershipId| {
        let asked = waits(store.give_role(agent, member, Role::Admin).await);
        let approval = store.ask(agent, &to_ask(asked.clone()), now()).await;
        (approval.unwrap().id, asked.seen)
    };
    let says_yes =
        async |by: &Acting, agent: &Acting, (approval, seen): &(ApprovalId, _), member| {
            let yes = store.with_yes(Yes {
                approval: *approval,
                by: by.clone(),
                seen: Clone::clone(seen),
            });
            yes.give_role(agent, member, Role::Admin).await.map(drop)
        };
    let allowed = ask(&theirs, others[0]).await;
    assert_eq!(
        says_yes(&leaves, &theirs, &allowed, others[0]).await,
        Ok(())
    );
    let of_mine = ask(&mine, others[1]).await;
    let of_theirs = ask(&theirs, others[1]).await;

    // What they allowed is done, and what others' agents asked for goes on.
    let ends = |report: &Departure| {
        let requests = report.requests.iter();
        let ends = requests.map(|one| (one.id, one.agent.name.clone()));
        ends.collect::<Vec<_>>()
    };
    let with_them = vec![(of_mine.0, "mine".to_owned())];
    let would = store.before_leaving(&operator, whom, now()).await.unwrap();
    assert_eq!(ends(&would), with_them);
    let report = store.end_membership(&operator, whom, now()).await.unwrap();
    assert_eq!(ends(&report), with_them);
    assert!(!report.unread.contains(&Part::Requests));
    let kept = async || {
        let reported = store.departure(&operator, whom, now()).await;
        match reported.unwrap() {
            Reported::Of(report) => *report,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(ends(&kept().await), with_them);
    // One from before Hallkeep kept these can be read still.
    database
        .run("SET session_replication_role = replica; UPDATE departures SET report = report - 'requests'")
        .await;
    assert_eq!(ends(&kept().await), Vec::new());
    let agents = report.keys.iter().map(|key| key.agent.name.as_str());
    assert_eq!(agents.collect::<Vec<_>>(), ["mine"]);

    let admin = inside(store, a, &a.admin).await;
    let state = async |id| store.approval(&admin, id, now()).await.unwrap().state;
    let listed = async || {
        let all = Page {
            after: None,
            limit: 100,
        };
        let waiting = ApprovalFilter { waiting: true };
        let found = store.approvals(&admin, waiting, all, now()).await.unwrap();
        found.items.iter().map(|one| one.id).collect::<Vec<_>>()
    };
    let gone = Err(refused(ApprovalFailure::NoLongerWaits(
        ApprovalState::AgentGone,
    )));
    let back = format!(
        "SET session_replication_role = replica;
        UPDATE memberships SET ended_at = NULL, back_since = clock_timestamp() WHERE id = '{whom}'"
    );
    for came_back in [false, true] {
        if came_back {
            database.run(back.clone()).await;
        }
        assert_eq!(state(of_mine.0).await, ApprovalState::AgentGone);
        assert_eq!(says_yes(&admin, &mine, &of_mine, others[1]).await, gone);
        let listed = listed().await;
        let which = [&of_mine, &of_theirs].map(|(id, _)| listed.contains(id));
        assert_eq!(which, [false, true], "back: {came_back}");
        // What was allowed is done, and stays so.
        assert_eq!(state(allowed.0).await, ApprovalState::Approved);
    }
    let admins = "SELECT count(*) FROM membership_roles h JOIN roles r ON r.id = h.role_id
        WHERE r.key = 'admin' AND h.membership_id = ";
    let is_admin = async |id: MembershipId| database.value(format!("{admins}'{id}'")).await;
    assert_eq!(is_admin(others[0]).await, "1");
    assert_eq!(is_admin(others[1]).await, "0");
    // Another agent's request waits on, and somebody else can still say yes to it.
    assert_eq!(
        says_yes(&admin, &theirs, &of_theirs, others[1]).await,
        Ok(())
    );
}

/// Where Postgres last counted few, it goes through what it has found once for each person, and through all of
/// it each time.
#[tokio::test]
async fn how_many_people_came_is_read_once_for_all_of_them() {
    const PEOPLE: usize = 300;
    let mut fixture = Fixture::create().await;
    let (own, admin) = (fixture.a.organization, fixture.a.admin.membership);
    let joined = format!(
        "SET session_replication_role = replica;
        CREATE TABLE public.many AS SELECT n, gen_random_uuid() AS member, gen_random_uuid() AS person,
            gen_random_uuid() AS invitation FROM generate_series(1, {PEOPLE}) n;
        INSERT INTO people (id, name) SELECT person, 'Many' FROM public.many;
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT member, '{own}', person, 'Many ' || n, 'many' || n || '@example.com' FROM public.many;
        INSERT INTO audit_log (id, organization_id, at, actor, actor_id, actor_name, kind, details)
            SELECT gen_random_uuid(), '{own}', now() - interval '2 days', 'person', '{admin}', 'Robin',
                'invitation_made', jsonb_build_object('invitation', invitation) FROM public.many;
        INSERT INTO audit_log (id, organization_id, at, actor, kind, details)
            SELECT gen_random_uuid(), '{own}', now() - interval '1 day', 'system', 'invitation_accepted',
                jsonb_build_object('invitation', invitation,
                    'member', jsonb_build_object('id', member, 'name', 'Many')) FROM public.many"
    );
    fixture.database.run(joined).await;
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT member FROM public.many")
        .fetch_all(&mut fixture.database.superuser().await)
        .await
        .unwrap();
    for (rows, pages, of_indexes) in [(0, 0, 2), (0, 500, 200), (1000, 500, 200)] {
        fixture.count_as(rows, pages, of_indexes).await;
        let before = fixture.all_read().await;
        let by = Acting::operator(own);
        let ids = &ids;
        let known = fixture.store.read(&by, |mut tx| async move {
            let one = |id: &Uuid| Known {
                id: *id,
                kind: KnownKind::Person,
                name: String::new(),
                before: Vec::new(),
                at: Vec::new(),
                was_at: Vec::new(),
                people: None,
                came: None,
                left_at: None,
            };
            let mut known: Vec<Known> = ids.iter().map(one).collect();
            tx.how_they_came(&mut known).await?;
            Ok((tx, known))
        });
        let known = known.await.unwrap();
        let by_robin = |known: &Known| {
            let invited = known.came.as_ref().and_then(|came| came.invited.as_ref());
            invited.is_some_and(|invited| invited.by.as_deref() == Some("Robin"))
        };
        assert!(known.iter().all(by_robin), "{:?}", known[0]);
        let read = fixture.all_read().await - before;
        assert!(read < 20 * PEOPLE, "{rows} rows on {pages} pages: {read}");
    }
}

/// Refusal R26. Of many who say yes at once, one makes the change, and it is made once.
#[tokio::test]
async fn a_yes_that_is_said_many_times_at_once_counts_once() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let person = owner(&fixture).await;
    let agent = owners_agent(&fixture, "ops", 1).await;
    let at = now();
    let new = key_for("new", Role::Admin, 7);
    let asked = waits(store.add_key(&agent, &new, None, at).await);
    let approval = store
        .ask(&agent, &to_ask(asked.clone()), at)
        .await
        .unwrap()
        .id;
    let mut all = JoinSet::new();
    for number in 0..12 {
        let (store, agent, person) = (store.clone(), agent.clone(), person.clone());
        let (new, seen) = (new.clone(), asked.seen.clone());
        all.spawn(async move {
            if number % 4 == 3 {
                return store
                    .refuse(&person, approval, None, now())
                    .await
                    .map(|_| false);
            }
            let yes = store.with_yes(Yes {
                approval,
                by: person,
                seen,
            });
            yes.add_key(&agent, &new, None, at).await.map(|_| true)
        });
    }
    let done = all.join_all().await;
    let said: Vec<_> = done.iter().filter_map(|done| done.as_ref().ok()).collect();
    assert_eq!(said.len(), 1, "{done:?}");
    for other in &done {
        let over = matches!(
            other,
            Err(Error::Management(Failure::Approval(
                ApprovalFailure::NoLongerWaits(_)
            )))
        );
        assert!(over || other.is_ok(), "{other:?}");
    }
    let made = format!(
        "SELECT count(*) FROM agents WHERE name = 'new' AND organization_id = '{}'",
        a.organization
    );
    let expected = if *said[0] { "1" } else { "0" };
    assert_eq!(fixture.database.value(made).await, expected);
    let answered = "SELECT count(*) FROM audit_log WHERE kind = 'approval_answered'";
    assert_eq!(fixture.database.value(answered).await, "1");
}

/// The same request that is sent again finds what waits, and only so many wait.
#[tokio::test]
async fn an_agent_that_asks_again_waits_once_and_no_agent_floods_the_page() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    fixture
        .database
        .run("SET session_replication_role = replica; DELETE FROM approvals")
        .await;
    let (by, _) = agent(store, a, "ops", [1; 32]).await;
    let first = to_ask(asked_for(Risk::MakesAdmin));
    let approval = store.ask(&by, &first, now()).await.unwrap();
    let again = ToAsk {
        id: ApprovalId::new(),
        ..first.clone()
    };
    let found = store.ask(&by, &again, now()).await.unwrap();
    assert_eq!(found, approval);
    let (other, _) = agent(store, a, "other", [2; 32]).await;
    let another = store.ask(&other, &again, now()).await.unwrap();
    assert_ne!(another.id, approval.id, "each agent has its own");
    for _ in 1..MOST_WAIT_OF_AGENT {
        store
            .ask(&by, &to_ask(asked_for(Risk::MakesAdmin)), now())
            .await
            .unwrap();
    }
    let more = store
        .ask(&by, &to_ask(asked_for(Risk::MakesAdmin)), now())
        .await;
    assert_eq!(more.map(drop), Err(refused(ApprovalFailure::TooManyWait)));
    let person = inside(store, a, &a.admin).await;
    store.ask(&by, &first, now()).await.unwrap();
    let filter = ApprovalFilter { waiting: true };
    let all = store.approvals(&person, filter, PAGE, now()).await.unwrap();
    assert_eq!(all.items.len(), 21);
    store
        .refuse(&person, approval.id, None, now())
        .await
        .unwrap();
    store
        .ask(&by, &to_ask(asked_for(Risk::MakesAdmin)), now())
        .await
        .unwrap();
    // One that takes the place of what waits has its id.
    let known = store.waits_already(&other, first.request_hash, now()).await;
    assert_eq!(known, Ok(Some(another.id)));
    let anew = ToAsk {
        id: another.id,
        request: b"anew".to_vec(),
        ..first.clone()
    };
    store.ask(&other, &anew, now()).await.unwrap();
    let request = store.request_that_waits(&person, another.id, now()).await;
    assert_eq!(request.unwrap().0, b"anew");
    // What is outdated waits no more, and nobody can answer it.
    store
        .outdate(&person, another.id, Over::Changed)
        .await
        .unwrap();
    let found = store.approval(&person, another.id, now()).await.unwrap();
    assert_eq!(found.state, ApprovalState::Outdated);
    let no = store.refuse(&person, another.id, None, now()).await;
    let over = ApprovalFailure::NoLongerWaits(ApprovalState::Outdated);
    assert_eq!(no.map(drop), Err(refused(over)));
    let known = store.waits_already(&other, first.request_hash, now()).await;
    assert_eq!(known, Ok(None));
    assert_eq!(
        store.ask(&other, &anew, now()).await.map(drop),
        Err(refused(ApprovalFailure::NoLongerWaits(
            ApprovalState::Outdated
        )))
    );
    // Another organization finds none of them.
    let theirs = inside(store, &fixture.b, &fixture.b.admin).await;
    let found = store.approval(&theirs, approval.id, now()).await;
    assert_eq!(found.map(drop), Err(missing(Thing::Approval)));
    let no = store.refuse(&theirs, approval.id, None, now()).await;
    assert_eq!(no.map(drop), Err(missing(Thing::Approval)));
}

/// An agent sets up an app without a word as long as nobody has it. Once somebody did, taking it from them
/// and giving it back does not make a new app of it, and a front check is no way round either.
#[tokio::test]
async fn an_app_is_set_up_alone_until_somebody_has_it() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (by, _) = agent(store, a, "ops", [1; 32]).await;
    let new = NewApp {
        name: "fresh".to_owned(),
        title: "Fresh".to_owned(),
        secret: Some([3; 32]),
        pkce_required: true,
        redirect_addresses: vec!["https://fresh.example.com/back".to_owned()],
        logout_addresses: Vec::new(),
        groups_in_id_token: false,
        profile_in_id_token: false,
        launch_address: None,
        offline_access: false,
        outlasts_sign_out: false,
        tell_sign_out_address: None,
        needs_full_name: false,
        template: None,
    };
    let app = store.add_app(&by, &new, None, now()).await.unwrap();
    let app = Ref::Id(app.into_inner().id);
    let sends = async |hosts: &[&str]| {
        let addresses = hosts.iter().map(|host| format!("https://{host}/back"));
        let change = AppChange {
            redirect_addresses: Some(addresses.collect()),
            ..AppChange::default()
        };
        let changed = store.change_app(&by, &app, None, &change, now()).await;
        changed.map(drop)
    };
    let check = |host: &str| NewFrontCheck {
        host: host.to_owned(),
        proxy_key: [4; 32],
        proxy_networks: Vec::new(),
        refuse_sent_headers: true,
    };
    let guard = async |host: &str| {
        let new = check(host);
        let added = store.add_front_check(&by, &app, None, &new, None, now());
        added.await.map(drop)
    };
    sends(&["other.example.com"]).await.unwrap();
    guard("third.example.com").await.unwrap();
    store.end_front_check(&by, &app, None).await.unwrap();

    // One person has it. What takes them somewhere else waits, and what only stops them does not.
    let nobody = "SET session_replication_role = replica; DELETE FROM known_elsewhere";
    fixture.database.run(nobody).await;
    let person = Holder::Person(a.member.membership);
    let given = store.grant(&by, &app, &person, None, None, now()).await;
    let given = given.unwrap().into_inner().id;
    store
        .new_app_secret(&by, &app, None, [8; 32], false, now())
        .await
        .unwrap();
    sends(&["other.example.com"]).await.unwrap();
    let elsewhere = BTreeSet::from([Risk::SendsElsewhere]);
    for again in [false, true] {
        if again {
            store.remove_grant(&by, given).await.unwrap();
            // Nor is it asked of the log, which is not kept for ever.
            let forgotten = "SET session_replication_role = replica; DELETE FROM audit_log";
            fixture.database.run(forgotten).await;
        }
        let asked = waits(sends(&["other.example.com", "evil.example.com"]).await);
        assert_eq!(asked.risks, elsewhere, "{again}");
        assert_eq!(waits(guard("evil.example.com").await).risks, elsewhere);
        // A name that only begins like one that it has is another host.
        let longer = guard("other.example.com.evil.example.com").await;
        assert_eq!(waits(longer).risks, elsewhere);
    }
    guard("other.example.com").await.unwrap();
}

/// Of the people of another organization it is not known how many they are, so whatever stops them waits,
/// also when nobody here has the app.
#[tokio::test]
async fn an_app_that_others_have_counts_as_one_of_many() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (by, _) = agent(store, a, "ops", [1; 32]).await;
    let app = Ref::Id(a.app);
    store
        .new_app_secret(&by, &app, None, [8; 32], false, now())
        .await
        .unwrap();
    fixture
        .open_app(a.app, a.organization, fixture.b.organization)
        .await;
    let asked = waits(
        store
            .new_app_secret(&by, &app, None, [9; 32], false, now())
            .await,
    );
    assert_eq!(asked.risks, BTreeSet::from([Risk::StopsSignIn]));
}

/// What was shown is all that is shown: a name that it had is part of it, though the change is the same.
/// One that was renamed a thousand times is said to have been.
#[tokio::test]
async fn what_a_thing_was_called_is_part_of_what_is_allowed() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (by, _) = agent(store, a, "ops", [1; 32]).await;
    let app = Ref::Id(a.app);
    let offers = async || {
        let offer = store.offer_app(&by, &app, fixture.b.organization, None, now());
        waits(offer.await)
    };
    let before = offers().await;
    for title in ["Payroll", "Wiki"] {
        let change = AppChange {
            title: Some(title.to_owned()),
            ..AppChange::default()
        };
        let changed = store.change_app(&by, &app, None, &change, now()).await;
        changed.unwrap();
    }
    let after = offers().await;
    assert_eq!((&after.events, after.not_known), (&before.events, 0));
    assert_ne!(after.seen, before.seen);
    let many = format!(
        "INSERT INTO audit_log (id, organization_id, at, actor, kind, details)
        SELECT gen_random_uuid(), '{}', now(), 'system', 'app_changed', jsonb_build_object(
            'app', jsonb_build_object('id', '{}', 'name', 'wiki', 'title', 'Wiki'), 'changes',
            jsonb_build_array(jsonb_build_object('field', 'title', 'from', 'x' || n, 'to', 'y')))
        FROM generate_series(1, {MOST_RENAMED}) AS n",
        a.organization, a.app
    );
    fixture.database.run(many).await;
    assert_eq!(offers().await.not_known, 1);
}

/// Whoever has again what was taken from them is not counted any more.
#[tokio::test]
async fn whoever_has_it_back_does_not_count_for_the_ten() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (group, members) = a_crowd(&fixture, 12).await;
    let group = Ref::Id(group);
    let (by, _) = agent(store, a, "ops", [1; 32]).await;
    for member in &members[..10] {
        store.remove_from_group(&by, &group, *member).await.unwrap();
    }
    waits(store.remove_from_group(&by, &group, members[10]).await);
    store.add_to_group(&by, &group, members[0]).await.unwrap();
    store
        .remove_from_group(&by, &group, members[10])
        .await
        .unwrap();
    waits(store.remove_from_group(&by, &group, members[11]).await);

    // A role in the same way.
    fixture.database.run("DELETE FROM access_lost").await;
    let member = a.member.membership;
    let operator = Acting::operator(a.organization);
    let give = async || {
        store
            .give_role(&operator, member, Role::Auditor)
            .await
            .unwrap()
    };
    give().await;
    store.take_role(&by, member, Role::Auditor).await.unwrap();
    let count = "SELECT count(*) FROM access_lost WHERE role = 'auditor'";
    assert_eq!(fixture.database.value(count).await, "1");
    for member in &members[1..10] {
        store.add_to_group(&by, &group, *member).await.unwrap();
        store.remove_from_group(&by, &group, *member).await.unwrap();
    }
    waits(store.remove_from_group(&by, &group, members[11]).await);
    give().await;
    store
        .remove_from_group(&by, &group, members[11])
        .await
        .unwrap();
}

/// However often something gets another name, the one that it had at first is told, and an app's roles are
/// told apart.
#[test]
fn the_first_name_is_always_among_them() {
    let renamed = |of_role, from: &str, to: &str| Renamed {
        of_role,
        field: if of_role { "name" } else { "title" }.to_owned(),
        to: to.to_owned(),
        before: Before {
            was: from.to_owned(),
            until: None,
            by: None,
            by_agent: true,
        },
    };
    // The last one first.
    let all = [
        renamed(false, "e", "f"),
        renamed(true, "readers", "guests"),
        renamed(false, "d", "e"),
        renamed(true, "admins", "nobody"),
        renamed(false, "c", "d"),
        renamed(true, "everyone", "readers"),
        renamed(false, "Wiki", "c"),
    ];
    let names = |kind, field, now| {
        let before = before(kind, &all, field, now);
        each(&before, |one| one.was.clone())
    };
    assert_eq!(names(KnownKind::App, "title", "f"), ["e", "d", "Wiki"]);
    assert_eq!(names(KnownKind::App, "title", "Wiki"), ["e", "d"]);
    assert_eq!(
        names(KnownKind::AppRole, "name", "guests"),
        ["readers", "everyone"]
    );
    assert_eq!(names(KnownKind::AppRole, "name", "nobody"), ["admins"]);
    assert_eq!(names(KnownKind::AppRole, "name", "other"), [""; 0]);
}

/// A request can hold a secret, so it is gone with its day. That it ran out can be read for a week.
#[tokio::test]
async fn what_nobody_answered_goes_when_its_day_is_over() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let database = &fixture.database;
    database
        .run("SET session_replication_role = replica; DELETE FROM approvals")
        .await;
    let (by, _) = agent(store, a, "ops", [1; 32]).await;
    let asked = to_ask(asked_for(Risk::MakesAdmin));
    store.ask(&by, &asked, now()).await.unwrap();
    let left = "SELECT count(*) || ' ' || count(request) FROM approvals";
    for (over, still) in [("-1 hour", "1 1"), ("1 hour", "1 0"), ("8 days", "0 0")] {
        let sql = format!("UPDATE approvals SET expires_at = now() - interval '{over}'");
        database.run(sql).await;
        store.remove_expired().await.unwrap();
        assert_eq!(database.value(left).await, still, "{over}");
    }
}

/// What an app is, is told as it is before the change, or it would lead where the change sends people.
#[test]
fn where_something_led_is_told_as_it_was() {
    let id = AppId::new();
    let app = |id| Mention {
        id,
        name: "wiki".to_owned(),
        title: "Wiki".to_owned(),
    };
    let change = |field: &str, from: &str, to: &str| hallkeep_core::Change {
        field: field.to_owned(),
        from: from.to_owned(),
        to: to.to_owned(),
    };
    let now = [
        (
            "oidc.redirect_addresses",
            "https://a.example.com/x https://b.example.com/y",
        ),
        ("saml.addresses", "https://c.example.com/saml"),
        ("launch_address", "https://c.example.com/"),
        ("host", "d.example.com"),
    ];
    let was = |of: AppId, events: Vec<Event>| {
        let did = Did {
            events,
            ..Did::default()
        };
        let now = now.map(|(field, value)| (field, value.to_owned()));
        let hosts = hosts_before(&did, of, now).into_iter();
        let hosts = hosts.map(|host| host.trim_start_matches("https://").to_owned());
        hosts.collect::<Vec<_>>().join(" ")
    };
    let all = "a.example.com b.example.com c.example.com d.example.com";
    assert_eq!(was(id, Vec::new()), all);
    let changed = |id, from: &str, to: &str| Event::AppChanged {
        app: app(id),
        changes: vec![change("oidc.redirect_addresses", from, to)],
    };
    // Of two changes the first one found it as it was.
    let twice = vec![
        changed(
            id,
            "https://old.example.com/x",
            "https://between.example.com/",
        ),
        changed(id, "https://between.example.com/", now[0].1),
    ];
    assert_eq!(
        was(id, twice.clone()),
        "c.example.com d.example.com old.example.com"
    );
    assert_eq!(was(AppId::new(), twice), all);
    let answers = Event::AppChanged {
        app: app(id),
        changes: vec![change(
            "saml.addresses",
            "https://f.example.com/saml",
            now[1].1,
        )],
    };
    assert_eq!(was(id, vec![answers]), format!("{all} f.example.com"));
    let moved = Event::FrontCheckChanged {
        app: app(id),
        changes: vec![change("host", "e.example.com", "d.example.com")],
    };
    let before = "a.example.com b.example.com c.example.com e.example.com";
    assert_eq!(was(id, vec![moved]), before);
    let added = Event::FrontCheckAdded {
        app: app(id),
        host: "d.example.com".to_owned(),
        takes_sent_headers: false,
    };
    let before = "a.example.com b.example.com c.example.com";
    assert_eq!(was(id, vec![added.clone()]), before);
    assert_eq!(was(AppId::new(), vec![added]), all);

    let member = Named {
        id: MembershipId::new(),
        name: "Robin Vega".to_owned(),
    };
    let own = member.id.as_uuid();
    let changed = Event::MemberChanged {
        member,
        changes: vec![change("address", "old@example.com", "new@example.com")],
    };
    let did = Did {
        events: vec![changed],
        ..Did::default()
    };
    assert_eq!(
        address_before(&did, own, "new@example.com"),
        "old@example.com"
    );
    assert_eq!(
        address_before(&did, Uuid::nil(), "new@example.com"),
        "new@example.com"
    );
}

/// A new name that comes with the change itself is no secret either, whatever gets it.
#[test]
fn a_name_that_comes_with_the_change_is_told() {
    let changes = |field: &str| {
        vec![hallkeep_core::Change {
            field: field.to_owned(),
            from: "Payroll".to_owned(),
            to: "Test".to_owned(),
        }]
    };
    let (app, group) = (AppId::new(), GroupId::new());
    let member = MembershipId::new();
    let title = "Test".to_owned();
    let app_of = |id| Mention {
        id,
        name: "it".to_owned(),
        title: "Test".to_owned(),
    };
    let did = Did {
        events: vec![
            Event::AppChanged {
                app: app_of(app),
                changes: changes("title"),
            },
            Event::AppRoleChanged {
                app: app_of(app),
                role: title.clone(),
                changes: changes("name"),
            },
            Event::GroupChanged {
                group: Mention {
                    id: group,
                    name: "it".to_owned(),
                    title: title.clone(),
                },
                changes: changes("title"),
            },
            Event::MemberChanged {
                member: Named {
                    id: member,
                    name: title,
                },
                changes: changes("name"),
            },
        ],
        ..Did::default()
    };
    let renamed = with_this_change(&did);
    for (kind, id, field) in [
        (KnownKind::App, app.as_uuid(), "title"),
        (KnownKind::AppRole, app.as_uuid(), "name"),
        (KnownKind::Group, group.as_uuid(), "title"),
        (KnownKind::Person, member.as_uuid(), "name"),
    ] {
        let [had] = &before(kind, &renamed[&id], field, "Test")[..] else {
            panic!("{kind:?}")
        };
        assert_eq!((had.was.as_str(), had.until), ("Payroll", None));
    }
}

/// The guards of an answer, each where nothing else would stop it.
#[tokio::test]
async fn an_answer_takes_the_role_and_counts_once() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = owners_agent(&fixture, "ops", 1).await;
    let mut asked = asked_for(Risk::MakesOwner);
    asked.needs = Role::Owner;
    let approval = store.ask(&by, &to_ask(asked), now()).await.unwrap().id;
    let admin = inside(store, a, &a.admin).await;
    let may = store.may_allow(&admin, approval).await;
    assert_eq!(may, Err(Error::NotAllowed(NotAllowed::AboveOwnRole)));
    let owner = owner(&fixture).await;
    assert_eq!(store.may_allow(&owner, approval).await, Ok(()));
    let who = owner.actor();
    let twice = store.read(&owner, |mut tx| async move {
        tx.mark_answered(approval, who, false, None, now()).await?;
        let again = tx.mark_answered(approval, who, true, None, now()).await;
        Ok((tx, again))
    });
    let over = ApprovalFailure::NoLongerWaits(ApprovalState::Expired);
    assert_eq!(twice.await, Ok(Err(refused(over))));
}

/// Refusal R26. An agent may call things as it likes, so whoever is asked is told what each is by what no
/// agent changes alone, and what it was called before.
#[tokio::test]
async fn a_harmless_name_does_not_hide_what_is_asked_for() {
    let fixture = Fixture::create().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let (by, _) = agent(store, a, "ops", [1; 32]).await;
    let app = Ref::Id(a.app);
    let title = database.value(format!("SELECT title FROM apps WHERE id = '{}'", a.app));
    let title = title.await;
    let named = |title: &str| AppChange {
        title: Some(title.to_owned()),
        ..AppChange::default()
    };
    for harmless in ["Between", "Test"] {
        let change = named(harmless);
        let changed = store.change_app(&by, &app, None, &change, now()).await;
        changed.unwrap();
    }
    let offers = async || {
        let offer = store.offer_app(&by, &app, fixture.b.organization, None, now());
        waits(offer.await)
    };
    let asked = offers().await;
    let [known] = asked.known.as_slice() else {
        panic!("{asked:?}")
    };
    let before: Vec<_> = known.before.iter().map(|one| one.was.as_str()).collect();
    assert_eq!((known.kind, known.name.as_str()), (KnownKind::App, "Test"));
    assert_eq!(before, ["Between", &title]);
    let front = format!("SELECT host FROM front_checks WHERE app_id = '{}'", a.app);
    let front = database.value(front).await;
    assert!(known.at.contains(&front), "{known:?}");
    assert!(known.at.iter().all(|at| !at.contains('/')), "{known:?}");
    // The same is asked for as long as nothing of it changes, and with another name it is another thing.
    assert_eq!(offers().await.seen, asked.seen);
    let change = named(&title);
    let changed = store.change_app(&by, &app, None, &change, now()).await;
    changed.unwrap();
    let again = offers().await;
    assert_ne!(again.seen, asked.seen);
    let before: Vec<_> = again.known[0].before.iter().map(|one| &one.was).collect();
    assert_eq!(before, ["Test", "Between"]);

    // A person by their address, and what is removed by the names that it had.
    let admin = store.give_role(&by, a.member.membership, Role::Admin).await;
    let known = waits(admin).known;
    assert_eq!(known[0].at, ["member@example.com"], "{known:?}");
    let (crowd, _) = a_crowd(&fixture, 11).await;
    let group = Ref::Id(crowd);
    let other = GroupChange {
        title: Some("Nobody".to_owned()),
        ..GroupChange::default()
    };
    store.change_group(&by, &group, None, &other).await.unwrap();
    let removed = waits(store.remove_group(&by, &group).await);
    assert_eq!(removed.known[0].name, "Nobody");
    assert_eq!(removed.known[0].before[0].was, "Crowd");
}

/// One that another version wrote does not keep anyone from the others, and no yes is to it as it is.
#[tokio::test]
async fn what_cannot_be_read_is_listed_and_is_shown_before_it_is_done() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let person = owner(&fixture).await;
    let by = owners_agent(&fixture, "ops", 1).await;
    let member = a.member.membership;
    let asked = waits(store.give_role(&by, member, Role::Admin).await);
    let good = store.ask(&by, &to_ask(asked.clone()), now()).await.unwrap();
    let bad = store.ask(&by, &to_ask(asked.clone()), now()).await.unwrap();
    let sql = format!(
        "UPDATE approvals SET change = jsonb_set(change, '{{risks}}', '[\"of_tomorrow\"]') WHERE id = '{}'",
        bad.id
    );
    fixture.database.run(sql).await;
    let filter = ApprovalFilter { waiting: true };
    let all = store.approvals(&person, filter, PAGE, now()).await.unwrap();
    let find = |id| all.items.iter().find(|one| one.id == id).unwrap();
    assert_eq!(find(good.id).asked, asked);
    assert_eq!(find(bad.id).asked, Asked::unreadable());
    for seen in [String::new(), asked.seen.clone()] {
        let yes = store.with_yes(Yes {
            approval: bad.id,
            by: person.clone(),
            seen,
        });
        let done = yes.give_role(&by, member, Role::Admin).await;
        let Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(_)))) = done else {
            panic!("{done:?}")
        };
    }
}

/// A key that is for named apps changes something of these, by a change alone and by a plan, and one that
/// only reads changes nothing.
#[tokio::test]
async fn a_narrower_key_does_no_more_than_it_says() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    // The app holds nothing that nobody can make again.
    let no_front = "TRUNCATE managed;
        TRUNCATE accounts_once_known, front_checks, saml_connections, app_person_ids, provisioning CASCADE";
    fixture.database.run(no_front).await;
    let operator = Acting::operator(a.organization);
    let new = |number, read_only, apps| NewKey {
        read_only,
        apps,
        ..key_for("narrow", Role::Admin, number)
    };
    let app = Ref::Id(a.app);
    let one = new(1, false, Some(vec![app.clone()]));
    let made = store.add_key(&operator, &one, None, now());
    let made = made.await.unwrap().into_inner();
    let named: Vec<Mention<AppId>> = made.apps.unwrap();
    assert_eq!(named[0].id, a.app);
    let none = store
        .add_key(&operator, &new(2, false, Some(Vec::new())), None, now())
        .await;
    let none = none.unwrap().into_inner();
    assert_eq!(
        (none.apps, none.does),
        (Some(Vec::new()), Some(Role::Admin))
    );
    let reads = store
        .add_key(&operator, &new(3, true, None), None, now())
        .await
        .unwrap()
        .into_inner();
    assert_eq!((reads.role, reads.does), (Role::Admin, Some(Role::Auditor)));

    let titled = AppChange {
        title: Some("Notes".to_owned()),
        ..AppChange::default()
    };
    let change = async |number| {
        store
            .change_app(&with(store, number).await, &app, None, &titled, now())
            .await
            .map(drop)
    };
    let other = || refused(ApprovalFailure::OtherApps);
    assert_eq!(change(3).await, Err(NotAllowed::Permission.into()));
    assert_eq!(change(2).await, Err(other()));
    assert_eq!(change(1).await, Ok(()));
    let by = with(store, 1).await;
    let member = a.member.membership;
    let before = everything(&fixture).await;
    let another = NewKey {
        role: Some(Role::Auditor),
        ..key_for("wide", Role::Auditor, 4)
    };
    assert_eq!(
        store.add_key(&by, &another, None, now()).await.map(drop),
        Err(other())
    );
    assert_eq!(
        store.give_role(&by, member, Role::Helper).await.map(drop),
        Err(other())
    );
    assert_eq!(
        store.remove_group(&by, &Ref::Id(a.group)).await.map(drop),
        Err(other())
    );
    assert_eq!(
        store.end_keys(&by, KeysOf::Organization, now()).await,
        Err(other())
    );
    let plan = async |name: &str, title: &str| {
        let wanted = Wanted {
            file: "main".to_owned(),
            apps: vec![WantedApp {
                name: name.to_owned(),
                title: Some(title.to_owned()),
                redirect_addresses: Some(at(vec!["https://wiki.example.com/back".to_owned()])),
                ..WantedApp::default()
            }],
            ..Wanted::default()
        };
        let plan = store.make_plan(&by, &wanted, now()).await.unwrap().id;
        store.apply_plan(&by, plan, now()).await.map(drop)
    };
    assert_eq!(plan("brand-new", "New").await, Err(other()));
    assert_eq!(everything(&fixture).await, before);
    assert_eq!(plan("wiki", "Handbook").await, Ok(()));
    // It may remove it, and is then good for none.
    store.remove_app(&by, &app, None).await.unwrap();
    let left = store
        .keys(
            &operator,
            Page {
                after: None,
                limit: 100,
            },
        )
        .await
        .unwrap()
        .items;
    let left = left.into_iter().find(|key| key.id == made.id).unwrap();
    assert_eq!(left.apps, Some(Vec::new()));
}

/// Refusal R26 and the end of an agent: all that came of its keys ends with it, also what is being made
/// while it ends, and nothing is saved by any of them afterwards.
#[tokio::test]
async fn an_agent_ends_with_all_that_its_keys_made() {
    let fixture = Fixture::create().await;
    fixture.agents_need_no_approval().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let operator = Acting::operator(a.organization);
    let mut saved_after = 0;
    for round in 0..10_u8 {
        let number = |place: u8| 100 + round * 10 + place;
        let name = |what: &str| format!("{what}-{round}");
        let make = async |by: &Acting, what: &str, place| {
            store
                .add_key(
                    by,
                    &key_for(&name(what), Role::Admin, number(place)),
                    None,
                    now(),
                )
                .await
                .unwrap()
        };
        make(&operator, "stolen", 0).await;
        let stolen = with(store, number(0)).await;
        make(&stolen, "second", 1).await;
        make(&with(store, number(1)).await, "third", 2).await;
        make(&operator, "bystander", 3).await;
        let third = with(store, number(2)).await;

        let busy = async {
            let mut answers = Vec::new();
            for turn in 0..20 {
                let title = AppChange {
                    title: Some(format!("{round} {turn}")),
                    ..AppChange::default()
                };
                answers.push(
                    store
                        .change_app(&third, &Ref::Id(a.app), None, &title, now())
                        .await,
                );
                let key = key_for(&name("more"), Role::Admin, number(4));
                let _ = store.add_key(&third, &key, None, now()).await;
            }
            answers
        };
        let ending = async {
            let shown = store
                .agent(&operator, &Ref::Name(name("stolen")), now())
                .await
                .unwrap();
            assert!(shown.keys.len() >= 3);
            let ended = store
                .end_agent(&operator, &Ref::Name(name("stolen")), now())
                .await
                .unwrap();
            assert!(ended.ended_at.is_some() && ended.keys.len() >= 3);
            database
                .value(format!("SELECT title FROM apps WHERE id = '{}'", a.app))
                .await
        };
        let (answers, at_the_end) = tokio::join!(busy, ending);
        let title = database
            .value(format!("SELECT title FROM apps WHERE id = '{}'", a.app))
            .await;
        saved_after += i32::from(title != at_the_end);
        assert_eq!(
            answers.last().unwrap().as_ref().map(drop),
            Err(&NotAllowed::Permission.into())
        );
        let working = format!(
            "SELECT count(*) FROM keys k JOIN agents a ON a.id = k.agent_id WHERE a.name LIKE '%-{round}'
                AND k.ended_at IS NULL AND a.ended_at IS NULL"
        );
        assert_eq!(
            database.value(working).await,
            "1",
            "the one that has nothing to do with it"
        );
    }
    assert_eq!(
        saved_after, 0,
        "something was saved after the answer that the agent ended"
    );
    // The name is free again, and what ended stays ended.
    let again = store
        .end_agent(&operator, &Ref::Name("stolen-0".to_owned()), now())
        .await;
    assert_eq!(again.map(drop), Err(missing(Thing::Agent)));
    // An admin ends no agent of an owner, nor one whose keys made one of an owner's role.
    let boss = owners_agent(&fixture, "boss", 250).await;
    let admin = inside(store, a, &a.admin).await;
    let above = store
        .end_agent(&admin, &Ref::Name("boss".to_owned()), now())
        .await;
    assert_eq!(above.map(drop), Err(NotAllowed::AboveOwnRole.into()));
    assert_eq!(boss.role(), Role::Owner);
    // Nor when its keys ended before.
    let Through::Key(key) = boss.through() else {
        panic!("{boss:?}")
    };
    store.end_key(&operator, key, now()).await.unwrap();
    let above = store
        .end_agent(&admin, &Ref::Name("boss".to_owned()), now())
        .await;
    assert_eq!(above.map(drop), Err(NotAllowed::AboveOwnRole.into()));
    // The log names each agent that lost a key with it. That its own went goes without saying.
    let said = "SELECT count(*) FILTER (WHERE details->'agent'->>'name' LIKE 'stolen-%') || ' '
            || count(DISTINCT details->'agent'->>'name') FILTER (WHERE details->'agent'->>'name' LIKE 'second-%')
            || ' ' || count(DISTINCT details->'agent'->>'name') FILTER (WHERE details->'agent'->>'name' LIKE 'third-%')
        FROM audit_log WHERE kind = 'key_ended'";
    assert_eq!(database.value(said).await, "0 10 10");
}

#[tokio::test]
async fn all_keys_of_a_person_or_an_organization_end_in_one_step() {
    let fixture = Fixture::create().await;
    fixture.agents_need_no_approval().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let now = OffsetDateTime::now_utc();
    let owner = Acting::operator(a.organization);
    let admin = inside(store, a, &a.admin).await;
    let make = async |by: &Acting, agent: &str, number: u8| {
        let key = NewKey {
            agent: agent.to_owned(),
            role: Some(Role::Admin),
            read_only: false,
            apps: None,
            expires_at: now + time::Duration::DAY,
            hash: [number; 32],
            may_end_sooner: false,
        };
        match store.add_key(by, &key, None, now).await.unwrap() {
            Made::Now(key) | Made::Before(key) => key.id,
        }
    };
    let with = async |number: u8| {
        let acting = decide_key(store, [number; 32], now).await.unwrap();
        acting.map_err(|refused| refused.to_string())
    };
    // The admin's, one made with it, and one made with that. The first agent has another key, from
    // someone else, and what it makes with that is not the admin's.
    let first = make(&admin, "one", 101).await;
    let second = make(&with(101).await.unwrap(), "two", 102).await;
    store.end_key(&owner, first, now).await.unwrap();
    let third = make(&with(102).await.unwrap(), "three", 103).await;
    let another = make(&owner, "four", 104).await;
    make(&owner, "one", 105).await;
    make(&with(105).await.unwrap(), "five", 106).await;

    let nobody = store.end_keys(&owner, KeysOf::Person(MembershipId::new()), now);
    assert!(nobody.await.is_err());
    let theirs = KeysOf::Person(a.admin.membership);
    let ended = store.end_keys(&owner, theirs, now).await;
    assert_eq!(ended, Ok(vec![second, third]));
    assert!(with(102).await.is_err() && with(103).await.is_err());
    assert!(with(105).await.is_ok() && with(106).await.is_ok());
    assert_eq!(store.end_keys(&owner, theirs, now).await, Ok(vec![]));

    // Nothing ends when one is above whoever asks.
    let above = "UPDATE agents SET role_id = (SELECT id FROM roles r
        WHERE r.organization_id = agents.organization_id AND app_id IS NULL AND key = 'owner')
        WHERE name = 'four'";
    fixture.database.run(above).await;
    let refused = store.end_keys(&admin, KeysOf::Organization, now).await;
    assert_eq!(refused, Err(Error::NotAllowed(NotAllowed::AboveOwnRole)));
    assert!(with(104).await.is_ok());
    // Also the one that asks.
    let by = with(104).await.unwrap();
    let ended = store
        .end_keys(&by, KeysOf::Organization, now)
        .await
        .unwrap();
    assert!(ended.contains(&another) && ended.len() == 4, "{ended:?}");
    assert!(with(104).await.is_err());
    let refused = store.end_keys(&by, KeysOf::Organization, now).await;
    assert_eq!(refused, Err(Error::NotAllowed(NotAllowed::Permission)));

    let working = "SELECT count(*) FROM keys WHERE ended_at IS NULL AND organization_id = ";
    let working = async |id| fixture.database.value(format!("{working}'{id}'")).await;
    assert_eq!(working(a.organization).await, "0");
    assert_eq!(working(b.organization).await, "1");
    let noted = "SELECT count(*) FROM audit_log WHERE kind = 'key_ended'";
    assert_eq!(fixture.database.value(noted).await, "7");
}

/// Whoever has stolen a key makes others with it, and more with those, while an owner ends them all.
#[tokio::test]
async fn no_new_key_slips_past_the_end_of_all() {
    const THIEVES: u8 = 8;
    let fixture = Fixture::create().await;
    fixture.agents_need_no_approval().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let now = OffsetDateTime::now_utc();
    let owner = Acting::operator(a.organization);
    let key = move |thief: u8, number: u8| {
        let mut hash = [200; 32];
        [hash[0], hash[1]] = [thief, number];
        NewKey {
            agent: format!("thief-{thief}-{number}"),
            role: Some(Role::Admin),
            read_only: false,
            apps: None,
            expires_at: now + time::Duration::DAY,
            hash,
            may_end_sooner: false,
        }
    };
    let made = Arc::new(AtomicUsize::new(0));
    let mut thieves = JoinSet::new();
    for thief in 0..THIEVES {
        let stolen = key(thief, 0);
        store.add_key(&owner, &stolen, None, now).await.unwrap();
        let (store, made) = (store.clone(), made.clone());
        thieves.spawn(async move {
            let mut with = stolen.hash;
            let mut number = 1;
            for _ in 0..100_000 {
                let by = match decide_key(&store, with, now).await {
                    Ok(Ok(by)) => by,
                    Ok(Err(_)) => return,
                    // A slow server says that.
                    Err(Error::Busy) => continue,
                    Err(error) => panic!("{error}"),
                };
                let new = key(thief, number);
                match store.add_key(&by, &new, None, now).await {
                    Ok(_) => made.fetch_add(1, Ordering::Relaxed),
                    Err(Error::NotAllowed(_)) => return,
                    // There are as many as there can be, when the end begins late.
                    Err(Error::Busy | Error::Management(Failure::TooManyKeys)) => continue,
                    Err(error) => panic!("{error}"),
                };
                with = new.hash;
                number += 1;
            }
            panic!("nothing ends this key");
        });
    }
    until("they made ten keys", async || {
        made.load(Ordering::Relaxed) >= 10
    })
    .await;
    assert!(
        thieves.try_join_next().is_none(),
        "one gave up before the end"
    );
    let ended = store.end_keys(&owner, KeysOf::Organization, now).await;
    assert!(ended.unwrap().len() >= 10 + usize::from(THIEVES));
    // None of them stops before they are refused.
    let refused = timeout(Duration::from_secs(60), thieves.join_all()).await;
    assert!(refused.is_ok(), "someone still has a key that works");
    let working = format!(
        "SELECT count(*) FROM keys WHERE ended_at IS NULL AND organization_id = '{}'",
        a.organization
    );
    assert_eq!(fixture.database.value(working).await, "0");
}

/// The names of the agents on each page, and how many there are.
async fn listed_agents(
    store: &Store,
    by: &Acting,
    filter: &AgentFilter,
    limit: u16,
) -> (Vec<Vec<AgentListed>>, u64) {
    let (mut pages, mut after) = (Vec::new(), None);
    loop {
        let page = Page { after, limit };
        let found = store.agents(by, filter, &page, now()).await.unwrap();
        pages.push(found.items);
        after = found.next;
        assert!(pages.len() < 50, "it goes round");
        if after.is_none() {
            return (pages, found.total);
        }
    }
}

#[tokio::test]
async fn agents_are_listed_by_name_and_an_ended_one_only_when_asked_for() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let operator = Acting::operator(a.organization);
    for (number, name) in ["zeta", "deploy-2", "deploy-10", "backup"]
        .iter()
        .enumerate()
    {
        let key = key_for(name, Role::Admin, 10 + number as u8);
        store.add_key(&operator, &key, None, now()).await.unwrap();
    }
    let theirs = key_for("elsewhere", Role::Admin, 20);
    let other = Acting::operator(b.organization);
    store.add_key(&other, &theirs, None, now()).await.unwrap();
    let backup = Ref::Name("backup".to_owned());
    store.end_agent(&operator, &backup, now()).await.unwrap();
    // The name is free again, so that two have it.
    let again = key_for("backup", Role::Auditor, 21);
    store.add_key(&operator, &again, None, now()).await.unwrap();

    let names = async |search: Option<&[&str]>, ended, limit| {
        let words = |words: &[&str]| Words(words.iter().map(|&word| word.to_owned()).collect());
        let search = search.map(words);
        let filter = AgentFilter { search, ended };
        let (pages, total) = listed_agents(store, &operator, &filter, limit).await;
        assert!(pages.iter().all(|page| page.len() <= limit.into()));
        let all = pages.into_iter().flatten();
        let all: Vec<_> = all
            .map(|one| (one.agent.name, one.ended_at.is_some()))
            .collect();
        assert_eq!(all.len() as u64, total);
        let names = all.into_iter();
        names
            .map(|(name, ended)| name + if ended { " ended" } else { "" })
            .collect::<Vec<_>>()
    };
    let here = ["backup", "deploy-10", "deploy-2", "ops-agent", "zeta"];
    for limit in [1, 2, 100] {
        assert_eq!(names(None, false, limit).await, here);
        let mut with_ended = names(None, true, limit).await;
        // Of two with one name the older is first.
        assert_eq!(with_ended.remove(0), "backup ended");
        assert_eq!(with_ended, here);
    }
    assert_eq!(
        names(Some(&["DEPLOY"]), false, 100).await,
        ["deploy-10", "deploy-2"]
    );
    assert_eq!(names(Some(&["10", "dep"]), false, 100).await, ["deploy-10"]);
    assert_eq!(names(Some(&["%"]), false, 100).await, [""; 0]);
    assert_eq!(names(Some(&["elsewhere"]), true, 100).await, [""; 0]);
}

/// Whoever reads the list goes by it to see what could be done with an agent, so it says the most of it.
#[tokio::test]
async fn the_list_of_agents_says_the_most_that_each_can_do_now() {
    let fixture = Fixture::create().await;
    fixture.agents_need_no_approval().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let operator = Acting::operator(a.organization);
    let admin = inside(store, a, &a.admin).await;
    let add = async |by: &Acting, key: NewKey| {
        let made = store.add_key(by, &key, None, now()).await.unwrap();
        made.into_inner().id
    };
    let the = async |name: &str| {
        let filter = AgentFilter {
            search: Some(Words(vec![name.to_owned()])),
            ended: true,
        };
        let (pages, _) = listed_agents(store, &operator, &filter, 100).await;
        let mut found = pages.into_iter().flatten();
        let one = found.next().unwrap();
        assert!(found.next().is_none());
        // Asked for by itself it says the same, also when it has ended.
        let alone = Ref::Id(one.agent.id);
        let alone = store.agent(&operator, &alone, now()).await.unwrap();
        assert_eq!((&alone.key, alone.ended_at), (&one.key, one.ended_at));
        one
    };
    let first = add(&admin, key_for("worker", Role::Admin, 1)).await;
    let one = the("worker").await;
    assert_eq!((one.key.id, one.key.does), (first, Some(Role::Admin)));
    assert_eq!((one.keys_that_work, one.last_used_at), (1, None));

    // A newer key that does less hides nothing of what the first one does.
    let reads = NewKey {
        read_only: true,
        ..key_for("worker", Role::Admin, 2)
    };
    let reads = add(&operator, reads).await;
    let named = NewKey {
        apps: Some(vec![Ref::Id(a.app)]),
        ..key_for("worker", Role::Admin, 3)
    };
    let named = add(&operator, named).await;
    let one = the("worker").await;
    assert_eq!((one.key.id, one.keys_that_work), (first, 3));
    // Of two that do the same, the newer.
    let second = add(&operator, key_for("worker", Role::Admin, 4)).await;
    assert_eq!(the("worker").await.key.id, second);
    store.end_key(&operator, second, now()).await.unwrap();

    // Nothing says so of a person who is disabled, but their key does nothing.
    let disabled = format!(
        "UPDATE people SET disabled_at = now() WHERE id = '{}'",
        a.admin.person.as_uuid()
    );
    database.run(disabled).await;
    let one = the("worker").await;
    assert_eq!((one.key.id, one.key.does), (named, Some(Role::Admin)));
    assert_eq!(one.keys_that_work, 2);
    assert!(one.key.apps.is_some());
    store.end_key(&operator, named, now()).await.unwrap();
    let one = the("worker").await;
    assert_eq!((one.key.id, one.key.does), (reads, Some(Role::Auditor)));
    // Who made the agent stays who that was, and any key's use counts.
    assert!(matches!(&one.made_by, Maker::Person(who) if who.id == a.admin.membership));
    assert_eq!(one.key.made_by, Maker::Operator);
    let used = format!("UPDATE keys SET last_used_at = now() WHERE id = '{named}'");
    database.run(used).await;
    let one = the("worker").await;
    assert!(one.last_used_at.is_some() && one.key.last_used_at.is_none());

    store.end_key(&operator, reads, now()).await.unwrap();
    // The first has not ended, and does nothing all the same. So the newest of all says since when.
    let one = the("worker").await;
    assert_eq!((one.key.id, one.keys_that_work), (second, 0));
    assert!(one.key.does.is_none() && one.key.ended_at.is_some());
    store.end_key(&operator, first, now()).await.unwrap();
    assert_eq!(the("worker").await.key.id, second);

    // Ending one says what it was, and from then on it does nothing.
    let last = add(&operator, key_for("worker", Role::Admin, 5)).await;
    let ended = Ref::Id(one.agent.id);
    let ended = store.end_agent(&operator, &ended, now()).await.unwrap();
    assert_eq!((ended.key.id, ended.key.does), (last, Some(Role::Admin)));
    let one = the("worker").await;
    assert!(one.ended_at.is_some() && one.key.does.is_none());
    assert_eq!((one.key.id, one.keys_that_work), (last, 0));
}

/// Whatever Postgres last counted, no key is read once for each agent.
#[tokio::test]
async fn a_page_of_agents_goes_through_the_keys_once() {
    const AGENTS: usize = 2000;
    const KEYS: usize = 10;
    let mut fixture = Fixture::create().await;
    let own = fixture.a.organization;
    let many = format!(
        "SET session_replication_role = replica;
        INSERT INTO agents (id, organization_id, name, role_id)
            SELECT md5('agent' || n)::uuid, organization_id, 'many-' || n, role_id
            FROM agents, generate_series(1, {AGENTS}) n
            WHERE organization_id = '{own}' AND name = 'ops-agent';
        INSERT INTO keys (id, organization_id, agent_id, hash, expires_at, made_by_agent)
            SELECT gen_random_uuid(), '{own}', md5('agent' || n)::uuid,
                sha256((n || ' ' || k)::bytea), now() + interval '1 day',
                CASE WHEN k > 1 THEN md5('agent' || n)::uuid END
            FROM generate_series(1, {AGENTS}) n, generate_series(1, {KEYS}) k"
    );
    fixture.database.run(many).await;
    for (rows, pages, of_indexes) in [(0, 0, 2), (0, 1, 1), (3, 500, 1), (1000, 5000, 5000)] {
        fixture.count_as(rows, pages, of_indexes).await;
        let before = fixture.all_read_of("keys").await;
        let makers = fixture.all_read_of("agents").await;
        let page = Page {
            after: None,
            limit: 20,
        };
        let (by, filter) = (Acting::operator(own), AgentFilter::default());
        let found = fixture.store.agents(&by, &filter, &page, now()).await;
        assert_eq!(found.unwrap().items.len(), 20);
        let read = fixture.all_read_of("keys").await - before;
        let case = format!("{rows} rows on {pages} pages, {of_indexes} of indexes");
        // Each key has its agent and the one that made it, which can have ended.
        let makers = fixture.all_read_of("agents").await - makers;
        eprintln!("{case}: {read}, and {makers} of agents");
        assert!(read < 5 * AGENTS * KEYS, "{case}: {read}");
        assert!(makers < 5 * AGENTS * KEYS, "{case}: {makers} of agents");
    }
}
