use std::time::{Duration as Time, Instant};

use hallkeep_core::{
    Decision, EntryFilter, GrantFilter, Holder, Management, Missing, NewKey, NotAllowed, Reason,
    decide_access, decide_inside,
};
use time::Duration;

use super::*;
use crate::changes::Walk;
use crate::manage::tests::{agent, inside};
use crate::testing::{Fixture, Member as Person, Side};

const ABOVE: Error = Error::NotAllowed(NotAllowed::AboveOwnRole);
const NOT_PERMITTED: Error = Error::NotAllowed(NotAllowed::Permission);
const LAST_OWNER: Error = Error::NotAllowed(NotAllowed::LastOwner);

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn page<I>() -> Page<I> {
    Page {
        after: None,
        limit: 200,
    }
}

fn failure(why: OrganizationFailure) -> Error {
    why.into()
}

fn role_named(name: &str) -> NewAppRole {
    NewAppRole {
        name: name.to_owned(),
        title: "A role".to_owned(),
    }
}

fn methods(some: &[Method]) -> RulesChange {
    RulesChange {
        methods: Some(some.iter().copied().collect()),
        ..RulesChange::default()
    }
}

/// Makes these the only roles that someone holds.
async fn set_roles(fixture: &Fixture, side: &Side, person: &Person, roles: &[Role]) {
    let names: Vec<_> = roles.iter().map(|role| role.as_str()).collect();
    let (organization, id) = (side.organization, person.membership);
    let sql = format!(
        "DELETE FROM membership_roles WHERE membership_id = '{id}';
        INSERT INTO membership_roles (organization_id, membership_id, role_id)
        SELECT organization_id, '{id}', id FROM roles
        WHERE organization_id = '{organization}' AND app_id IS NULL
            AND key = ANY ('{{{}}}'::text[])",
        names.join(",")
    );
    fixture.database.run(sql).await;
}

/// Rules that nobody can meet, as an organization can have them from before they were refused.
async fn break_rules(fixture: &Fixture, side: &Side, rules: &str) {
    let sql = format!(
        "DO $$ DECLARE rule text; BEGIN
            SELECT pg_get_constraintdef(oid) INTO rule FROM pg_constraint
                WHERE conname = 'rules_can_be_met';
            ALTER TABLE organizations DROP CONSTRAINT rules_can_be_met;
            UPDATE organizations SET rules = '{rules}' WHERE id = '{}';
            EXECUTE 'ALTER TABLE organizations ADD CONSTRAINT rules_can_be_met ' || rule;
        END $$",
        side.organization
    );
    fixture.database.run(sql).await;
}

/// This part's share of the changes that [`crate::changes`] makes. What a change needs to be there is
/// put there beside it, so that each is made whatever became of the ones before.
pub(crate) async fn every_change(walk: &mut Walk<'_>) {
    let (store, by, a, b) = (walk.store, walk.by, walk.side, &walk.fixture.b);
    let database = &walk.fixture.database;
    let (app, group) = (Ref::Id(a.app), Ref::Id(a.group));
    let member = a.member.membership;

    let change = SettingsChange {
        title: Some("Other".to_owned()),
        ..SettingsChange::default()
    };
    let done = store.change_settings(by, None, &change).await;
    walk.did("change_settings", done).await;
    let change = RulesChange {
        longest_hours: Some(100),
        ..RulesChange::default()
    };
    let done = store.change_rules(by, None, &change, now()).await;
    walk.did("change_rules", done).await;
    let change = GroupChange {
        title: Some("Other".to_owned()),
        ..GroupChange::default()
    };
    let done = store.change_group(by, &group, None, &change).await;
    walk.did("change_group", done).await;

    let done = store.give_role(by, member, Role::Helper).await;
    walk.did("give_role", done).await;
    let auditor = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id)
        VALUES ('{}', '{member}', '{}') ON CONFLICT DO NOTHING",
        a.organization, a.roles.auditor
    );
    database.run(auditor).await;
    let done = store.take_role(by, member, Role::Auditor).await;
    walk.did("take_role", done).await;

    let editor = Ref::Id(a.app_role);
    let viewer = role_named("viewer");
    let done = store.add_app_role(by, &app, &viewer, None, now()).await;
    walk.did("add_app_role", done).await;
    let change = AppRoleChange {
        title: Some("Other".to_owned()),
        ..AppRoleChange::default()
    };
    let done = store.change_app_role(by, &app, &editor, None, &change);
    walk.did("change_app_role", done.await).await;
    let done = store.remove_app_role(by, &app, &editor, None).await;
    walk.did("remove_app_role", done).await;

    let done = store.offer_app(by, &app, b.organization, None, now());
    walk.did("offer_app", done.await).await;
    let offered = |id: OfferId, app: AppId| {
        format!(
            "INSERT INTO app_offers (id, organization_id, app_id, served_organization_id, app_title,
                organization_title)
            VALUES ('{id}', '{}', '{app}', '{}', 'Wiki', 'Organization b')
            ON CONFLICT (organization_id, app_id, served_organization_id)
                DO UPDATE SET id = excluded.id",
            b.organization, a.organization
        )
    };
    let id = OfferId::new();
    database.run(offered(id, b.app)).await;
    let done = store.accept_offer(by, id).await;
    walk.did("accept_offer", done).await;
    let id = OfferId::new();
    database.run(offered(id, b.app)).await;
    let done = store.refuse_offer(by, id).await;
    walk.did("refuse_offer", done).await;
    let open = |app: AppId, owner: &Side, served: &Side| {
        format!(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            VALUES ('{}', '{app}', '{}') ON CONFLICT DO NOTHING",
            owner.organization, served.organization
        )
    };
    database.run(open(b.app, b, a)).await;
    let done = store.give_up_app(by, b.app).await;
    walk.did("give_up_app", done).await;
    database.run(open(a.app, a, b)).await;
    let done = store.close_app(by, &app, b.organization).await;
    walk.did("close_app to another", done).await;
    // Its own people have signed in to it.
    let done = store.close_app(by, &app, a.organization).await;
    walk.did("close_app to its own", done).await;
}

/// Refusal R19, for every role that someone can have, every role that the other one can have and
/// every role that is given or taken, about someone else and about oneself.
#[tokio::test]
async fn nobody_grants_above_their_own_role_by_any_way() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    // So that it is never the last one that is in the way.
    set_roles(&fixture, a, &a.shared, &[Role::Owner]).await;
    let may = |by: Role, held: Role, role: Role| match by {
        Role::Owner => Ok(()),
        Role::Admin if held == Role::Owner || role == Role::Owner => Err(ABOVE),
        Role::Admin => Ok(()),
        Role::Helper | Role::Auditor | Role::Member => Err(NOT_PERMITTED),
    };
    let mut made = 0;
    for own in Role::ALL {
        for held in Role::ALL {
            for role in Role::ALL {
                set_roles(&fixture, a, &a.admin, &[own]).await;
                let by = inside(store, a, &a.admin).await;
                assert_eq!(by.role(), own);

                // Someone else.
                set_roles(&fixture, a, &a.member, &[held]).await;
                let to = a.member.membership;
                let given = store.give_role(&by, to, role).await;
                let expected = may(own, held, role).and_then(|()| match role == held {
                    true => Err(failure(OrganizationFailure::AlreadyHasRole)),
                    false => Ok(BTreeSet::from([held, role])),
                });
                let given = given.map(|member| member.roles);
                assert_eq!(given, expected, "{own:?} gives {role:?} to a {held:?}");
                set_roles(&fixture, a, &a.member, &[held]).await;
                let taken = store.take_role(&by, to, role).await;
                let expected = may(own, held, role).and_then(|()| match role == held {
                    true => Ok(BTreeSet::new()),
                    false => Err(failure(OrganizationFailure::RoleNotHeld)),
                });
                let taken = taken.map(|member| member.roles);
                assert_eq!(taken, expected, "{own:?} takes {role:?} from a {held:?}");
            }
            // By making a key, for a new agent and for one that has the role.
            let by = inside(store, a, &a.admin).await;
            let name = format!("{}-{}", own.as_str(), held.as_str());
            let hash = |at: u8| [made * 2 + at; 32];
            let key = |agent: &str, role, at| NewKey {
                agent: agent.to_owned(),
                role,
                expires_at: now() + Duration::DAY,
                may_end_sooner: false,
                hash: hash(at),
            };
            let new = key(&name, Some(held), 0);
            let new = store.add_key(&by, &new, None, now()).await;
            assert_eq!(new.map(drop), may(own, held, held), "{name}");
            let there = format!(
                "INSERT INTO agents (id, organization_id, name, role_id)
                SELECT gen_random_uuid(), organization_id, 'has-{name}', id FROM roles
                WHERE organization_id = '{}' AND app_id IS NULL AND key = '{}'",
                a.organization,
                held.as_str()
            );
            fixture.database.run(there).await;
            let there = key(&format!("has-{name}"), None, 1);
            let there = store.add_key(&by, &there, None, now()).await;
            assert_eq!(there.map(drop), may(own, held, held), "{name}");
            made += 1;
        }
        // Themselves.
        for role in Role::ALL {
            set_roles(&fixture, a, &a.admin, &[own]).await;
            let by = inside(store, a, &a.admin).await;
            let given = store.give_role(&by, a.admin.membership, role).await;
            let expected = may(own, own, role).and_then(|()| match role == own {
                true => Err(failure(OrganizationFailure::AlreadyHasRole)),
                false => Ok(BTreeSet::from([own, role])),
            });
            assert_eq!(given.map(|member| member.roles), expected, "{own:?}");
            let own = inside(store, a, &a.admin).await.role();
            assert!(own <= by.role().max(role) && (own <= by.role() || role < own));
        }
    }
}

/// An app's role can be called what a role inside Hallkeep is called, and be given to a group. None
/// of that makes anyone something here.
#[tokio::test]
async fn a_role_in_an_app_and_a_group_give_nothing_inside() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = inside(store, a, &a.admin).await;
    let app = Ref::Id(a.app);
    let change = AppRoleChange {
        name: Some("owner".to_owned()),
        ..AppRoleChange::default()
    };
    let editor = Ref::Id(a.app_role);
    let renamed = store.change_app_role(&by, &app, &editor, None, &change);
    assert_eq!(renamed.await.unwrap().name, "owner");
    let admin = role_named("admin");
    let admin = store.add_app_role(&by, &app, &admin, None, now()).await;
    let admin = Ref::Id(admin.unwrap().into_inner().id);
    let to = [
        Holder::Group(Ref::Id(a.group)),
        Holder::Person(a.member.membership),
    ];
    for to in &to {
        let given = store.grant(&by, &app, to, Some(&admin), None, now()).await;
        let given = given.unwrap().into_inner();
        assert_eq!(given.role.as_deref(), Some("admin"));
    }
    let group = GroupChange {
        name: Some("owner".to_owned()),
        ..GroupChange::default()
    };
    let id = Ref::Id(a.group);
    store.change_group(&by, &id, None, &group).await.unwrap();
    let member = inside(store, a, &a.member).await;
    assert_eq!(member.role(), Role::Member);
    let refused = store.give_role(&member, a.member.membership, Role::Member);
    assert_eq!(refused.await.map(drop), Err(NOT_PERMITTED));
    // The one inside is not the app's either: what is taken is what was given here.
    let taken = store.take_role(&by, a.member.membership, Role::Admin).await;
    let refused = failure(OrganizationFailure::RoleNotHeld);
    assert_eq!(taken.map(drop), Err(refused));
}

/// Several owners take the role from each other and from themselves, end each other's memberships and
/// are turned off, over two copies of the program, all at once. One stays, whatever comes first.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_owner_stays_however_many_remove_each_other_at_once() {
    let fixture = Fixture::create().await;
    let a = &fixture.a;
    let other = Store::open(&fixture.database.url()).await.unwrap();
    let people = [&a.admin, &a.member, &a.shared];
    let owners = format!(
        "SELECT count(*) FROM membership_roles h JOIN roles r ON r.id = h.role_id
        JOIN memberships m ON m.id = h.membership_id
        WHERE h.organization_id = '{}' AND r.key = 'owner' AND m.ended_at IS NULL",
        a.organization
    );
    let (mut done, mut last) = (0, 0);
    for round in 0..12 {
        for person in people {
            set_roles(&fixture, a, person, &[Role::Owner]).await;
        }
        let mut acting = Vec::new();
        for person in people {
            acting.push(inside(&fixture.store, a, person).await);
        }
        let operator = Acting::operator(a.organization);
        acting.push(operator);
        let mut tries = Vec::new();
        for (at, by) in acting.iter().enumerate() {
            for (of, person) in people.iter().enumerate() {
                let store = if (at + of + round) % 2 == 0 {
                    &fixture.store
                } else {
                    &other
                };
                tries.push(store.take_role(by, person.membership, Role::Owner));
            }
        }
        // A different one begins each time.
        let from = round % tries.len();
        tries.rotate_left(from);
        let mut running: Vec<_> = tries.into_iter().map(Box::pin).collect();
        let results = std::future::poll_fn(|context| {
            use std::future::Future;
            use std::task::Poll;
            let mut left = Vec::new();
            for mut one in std::mem::take(&mut running) {
                match one.as_mut().poll(context) {
                    Poll::Ready(Ok(_)) => done += 1,
                    Poll::Ready(Err(refused)) => {
                        if refused == LAST_OWNER {
                            last += 1;
                        }
                        let held = failure(OrganizationFailure::RoleNotHeld);
                        assert!(
                            matches!(refused, Error::NotAllowed(_)) || refused == held,
                            "{refused:?}"
                        );
                    }
                    Poll::Pending => left.push(one),
                }
            }
            running = left;
            if running.is_empty() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        });
        results.await;
        assert_eq!(fixture.database.value(owners.clone()).await, "1");
    }
    // In each round two lost it, and somebody was told that the last one cannot.
    assert_eq!(done, 24);
    assert!(last >= 12, "{last}");
}

#[tokio::test]
async fn rules_that_shut_out_their_maker_or_every_owner_are_refused() {
    use OrganizationFailure::{RulesNobodyMeets, RulesShutOutMaker, RulesShutOutOwners};
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let operator = Acting::operator(a.organization);
    let before = store.sign_in_rules(&operator).await.unwrap();
    let code = methods(&[Method::EmailCode]);
    let passkey = methods(&[Method::Passkey]);

    // The admin signed in with a passkey. There is no owner to ask about yet.
    let admin = inside(store, a, &a.admin).await;
    let refused = store.change_rules(&admin, None, &code, now()).await;
    let missing = Missing::Method(BTreeSet::from([Method::EmailCode]));
    assert_eq!(refused, Err(failure(RulesShutOutMaker(missing))));
    let sql = format!(
        "UPDATE sessions SET last_seen_at = now() - interval '1 minute', idle_seconds = 1200
        WHERE id = '{}'",
        a.admin.session.as_uuid()
    );
    fixture.database.run(sql).await;
    let short = RulesChange {
        idle_minutes: Some(20),
        ..RulesChange::default()
    };
    let refused = store.change_rules(&admin, None, &short, now()).await;
    assert!(matches!(
        refused,
        Err(Error::Management(Failure::Organization(RulesShutOutMaker(
            _
        ))))
    ));
    let none = methods(&[]);
    let refused = store.change_rules(&operator, None, &none, now()).await;
    assert!(matches!(
        refused,
        Err(Error::Management(Failure::Organization(RulesNobodyMeets(
            _
        ))))
    ));
    assert_eq!(store.sign_in_rules(&operator).await.unwrap(), before);

    // Now an owner, who has a password and no second step that was shown to work.
    set_roles(&fixture, a, &a.member, &[Role::Owner]).await;
    let owner = a.member.person.as_uuid();
    let shut_out = Err(failure(RulesShutOutOwners));
    let password = methods(&[Method::Password]);
    let (by_key, _) = agent(store, a, "ops", [7; 32]).await;
    for by in [&operator, &by_key] {
        for (change, first) in [
            (&password, None),
            (&code, None),
            (&methods(&[Method::OutsideLogin]), None),
            (
                &passkey,
                Some(format!("DELETE FROM passkeys WHERE person_id = '{owner}'")),
            ),
        ] {
            if let Some(first) = first {
                fixture.database.run(first).await;
            }
            let refused = store.change_rules(by, None, change, now()).await;
            assert_eq!(refused, shut_out, "{change:?}");
        }
    }
    // An admin whom they would let in does not shut out the owner either.
    let refused = store.change_rules(&admin, None, &passkey, now()).await;
    assert_eq!(refused, shut_out);
    assert_eq!(store.sign_in_rules(&operator).await.unwrap(), before);

    // With the second step they can.
    let step = format!("UPDATE second_steps SET confirmed_at = now() WHERE person_id = '{owner}'");
    fixture.database.run(step).await;
    let changed = store.change_rules(&operator, None, &password, now()).await;
    let changed = changed.unwrap();
    assert_eq!(changed.rules.methods, BTreeSet::from([Method::Password]));
    assert_eq!(changed.version, before.version + 1);
    // An owner who is disabled is no reason, and shows in nothing.
    let sql = format!("UPDATE people SET disabled_at = now() WHERE id = '{owner}'");
    fixture.database.run(sql).await;
    let changed = store.change_rules(&operator, None, &passkey, now()).await;
    assert_eq!(changed.unwrap().version, before.version + 2);

    let kinds = EntryFilter {
        kind: Some("sign_in_rules_changed".to_owned()),
        ..EntryFilter::default()
    };
    let entries = store.entries(&operator, &kinds, page()).await.unwrap();
    assert_eq!(entries.items.len(), 2, "what was refused is not in the log");
    assert!(entries.items[1].details.contains("passkey, password"));
}

/// An organization that is shut by its own rules is changed in nothing until those are mended, and
/// then in everything.
#[tokio::test]
async fn broken_rules_are_mended_first() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let operator = Acting::operator(a.organization);
    let title = SettingsChange {
        title: Some("Other".to_owned()),
        ..SettingsChange::default()
    };
    break_rules(&fixture, a, r#"{"methods": [], "idle_minutes": 5}"#).await;
    let refused = store.change_settings(&operator, None, &title).await;
    let first = failure(OrganizationFailure::RulesFirst);
    assert_eq!(refused, Err(first));
    // Everybody is told of the same thing when they ask who can open an app.
    let (app, everyone) = (Ref::Id(a.app), OpeningFilter::default());
    let who = store.who_can_open(&operator, &app, &everyone, page(), now());
    for one in who.await.unwrap().items {
        assert!(matches!(one.opens, Err(Reason::ProofMissing(_))));
    }
    // One of them does not mend them.
    let hours = RulesChange {
        longest_hours: Some(10),
        ..RulesChange::default()
    };
    let refused = store.change_rules(&operator, None, &hours, now()).await;
    assert!(refused.is_err());
    let mend = methods(&[Method::Passkey]);
    let mended = store.change_rules(&operator, None, &mend, now()).await;
    let mended = mended.unwrap().rules;
    assert_eq!((mended.idle_minutes, mended.fault()), (5, None));
    let changed = store.change_settings(&operator, None, &title).await;
    assert_eq!(changed.unwrap().organization.title, "Other");

    // Rules of a later version are not lost without a word.
    let later = r#"{"methods": ["passkey"], "only_from_the_office": true}"#;
    break_rules(&fixture, b, later).await;
    let operator = Acting::operator(b.organization);
    let refused = store.change_rules(&operator, None, &mend, now()).await;
    let unread = failure(OrganizationFailure::RulesUnread);
    assert_eq!(refused, Err(unread));
    let whole = RulesChange {
        methods: mend.methods,
        second_step: Some(true),
        idle_minutes: Some(60),
        longest_hours: Some(24),
    };
    let mended = store.change_rules(&operator, None, &whole, now()).await;
    assert_eq!(mended.unwrap().rules.fault(), None);
}

#[tokio::test]
async fn a_change_is_for_the_version_that_was_read() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let by = inside(store, a, &a.admin).await;
    let name = |name: &str| SettingsChange {
        name: Some(name.to_owned()),
        ..SettingsChange::default()
    };
    let old = |now| Some(Error::from(Failure::VersionOld(now)));
    let taken = store.change_settings(&by, None, &name("org-b")).await;
    let refused = failure(OrganizationFailure::NameTaken);
    assert_eq!(taken, Err(refused));
    let changed = store.change_settings(&by, Some(1), &name("first")).await;
    let changed = changed.unwrap();
    let is = (changed.version, changed.organization.name.as_str());
    assert_eq!(is, (2, "first"));
    let late = store.change_settings(&by, Some(1), &name("second")).await;
    assert_eq!(late.err(), old(2));
    // The rules have the same version, and the same change twice is one.
    let hours = RulesChange {
        longest_hours: Some(24),
        ..RulesChange::default()
    };
    let late = store.change_rules(&by, Some(1), &hours, now()).await;
    assert_eq!(late.err(), old(2));
    for _ in 0..2 {
        let changed = store.change_rules(&by, None, &hours, now()).await;
        assert_eq!(changed.unwrap().version, 3);
    }

    let group = Ref::Id(a.group);
    let change = async |group: &Ref<GroupId>, version, id: Option<&str>| {
        let change = GroupChange {
            external_id: Some(id.map(str::to_owned)),
            ..GroupChange::default()
        };
        store.change_group(&by, group, version, &change).await
    };
    let changed = change(&group, Some(1), None).await.unwrap();
    assert_eq!((changed.version, changed.external_id), (2, None));
    let late = change(&group, Some(1), Some("x")).await;
    assert_eq!(late.err(), old(2));
    // What B calls a group is no concern of A's, and twice in A is.
    let theirs = change(&Ref::Id(b.group), None, None).await;
    assert_eq!(theirs, Err(missing(Thing::Group)));
    let again = change(&group, None, Some("staff-1")).await;
    assert!(again.is_ok());
    let new = hallkeep_core::NewGroup {
        name: "sales".to_owned(),
        title: "Sales".to_owned(),
        external_id: Some("staff-1".to_owned()),
    };
    let twice = store.add_group(&by, &new, None, now()).await;
    let refused = failure(OrganizationFailure::ExternalIdTaken);
    assert_eq!(twice, Err(refused));

    let (app, role) = (Ref::Id(a.app), Ref::Name("editor".to_owned()));
    let titled = async |title: &str| {
        let change = AppRoleChange {
            title: Some(title.to_owned()),
            ..AppRoleChange::default()
        };
        let changed = store.change_app_role(&by, &app, &role, Some(1), &change);
        changed.await
    };
    assert_eq!(titled("Editor").await.unwrap().version, 2);
    assert_eq!(titled("Other").await.err(), old(2));
    let late = store.remove_app_role(&by, &app, &role, Some(1)).await;
    assert_eq!(late.err(), old(2));
}

/// What was written since the fixture was made, as "organization kind actor title-of-app".
async fn log(fixture: &Fixture) -> Vec<String> {
    let sql = "SELECT string_agg(o.name || ' ' || l.kind || ' ' || l.actor || ' '
            || coalesce(l.actor_name, '-') || ' ' || coalesce(l.key_id::text, 'no key'), E'\\n'
            ORDER BY l.id)
        FROM audit_log l JOIN organizations o ON o.id = l.organization_id
        WHERE l.kind LIKE 'app_%' AND l.kind NOT IN ('app_opened', 'app_added')";
    let all = fixture.database.value(sql).await;
    all.lines().map(str::to_owned).collect()
}

/// An app is opened by an offer that the other organization accepts, and either of the two closes it.
/// Neither learns who or what did it on the other side.
#[tokio::test]
async fn an_app_is_open_to_another_organization_from_its_yes_until_either_ends_it() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let (by_a, by_b) = (
        inside(store, a, &a.admin).await,
        agent(store, b, "ops", [9; 32]).await.0,
    );
    let (app, to) = (Ref::Id(a.app), Holder::Person(b.member.membership));
    let grant = async || {
        let given = store.grant(&by_b, &app, &to, None, None, now()).await;
        given.map(|made| made.into_inner().id)
    };
    let opens = async || {
        let (person, session) = (b.member.person, b.member.session);
        let through = Some(b.organization);
        let decided = decide_access(store, person, a.app, through, session, now()).await;
        matches!(decided.unwrap(), Decision::Granted(_))
    };
    let offer = async || {
        store
            .offer_app(&by_a, &app, b.organization, None, now())
            .await
    };

    assert_eq!(grant().await, Err(missing(Thing::App)));
    let offered = offer().await.unwrap().into_inner();
    let again = failure(OrganizationFailure::AlreadyOffered);
    assert_eq!(offer().await, Err(again));
    // Nothing comes of it before the answer, and only the one it is made to gives that.
    assert_eq!(grant().await, Err(missing(Thing::App)));
    let not_there = Err(missing(Thing::Offer));
    assert_eq!(store.accept_offer(&by_a, offered.id).await, not_there);
    let theirs = store.offers(&by_b, page()).await.unwrap().items;
    assert!(theirs.contains(&offered));
    assert_eq!(offered.owner_title, "Organization a");
    let served = store.served(&by_a, &app, page()).await.unwrap().items;
    let to_b = served.iter().find(|one| one.organization == b.organization);
    assert_eq!((to_b.unwrap().open, &to_b.unwrap().called), (false, &None));

    let opened = store.accept_offer(&by_b, offered.id).await.unwrap();
    assert_eq!(opened.owner_title.as_deref(), Some("Organization a"));
    assert_eq!(store.accept_offer(&by_b, offered.id).await, not_there);
    let served = store.served(&by_a, &app, page()).await.unwrap().items;
    let to_b = served.iter().find(|one| one.organization == b.organization);
    let called = Some(("org-b".to_owned(), "Organization b".to_owned()));
    assert_eq!((to_b.unwrap().open, &to_b.unwrap().called), (true, &called));
    let again = failure(OrganizationFailure::AlreadyOpen);
    assert_eq!(offer().await, Err(again));
    assert!(!opens().await);
    grant().await.unwrap();
    assert!(opens().await);
    // What was given there is not told to the owner of the app.
    let all = store.grants(&by_a, &GrantFilter::default(), page()).await;
    assert_eq!(all.unwrap().items.len(), 2);

    // The one it is open to gives it up.
    store.give_up_app(&by_b, a.app).await.unwrap();
    assert!(!opens().await);
    let gone = store.give_up_app(&by_b, a.app).await;
    assert_eq!(gone, Err(missing(Thing::App)));
    // Its own it closes in the other way.
    let own = store.give_up_app(&by_b, b.app).await;
    assert_eq!(own, Err(missing(Thing::App)));

    // And then the owner closes it, while people are signed in.
    let offered = offer().await.unwrap().into_inner();
    store.accept_offer(&by_b, offered.id).await.unwrap();
    grant().await.unwrap();
    assert!(opens().await);
    let closed = store.close_app(&by_a, &app, b.organization).await;
    assert!(closed.unwrap().open);
    assert!(!opens().await);
    let closed = store.close_app(&by_a, &app, b.organization).await;
    let refused = failure(OrganizationFailure::NotOpenThere);
    assert_eq!(closed, Err(refused));

    // An offer is refused, and one is taken back.
    let offered = offer().await.unwrap().into_inner();
    store.refuse_offer(&by_b, offered.id).await.unwrap();
    let offered = offer().await.unwrap().into_inner();
    let back = store.close_app(&by_a, &app, b.organization).await;
    assert!(!back.unwrap().open);
    assert_eq!(store.accept_offer(&by_b, offered.id).await, not_there);

    let nobody = store.offer_app(&by_a, &app, OrganizationId::new(), None, now());
    let refused = failure(OrganizationFailure::NobodyToOffer);
    assert_eq!(nobody.await, Err(refused));

    let key = "SELECT id FROM keys WHERE organization_id = (SELECT id FROM organizations
        WHERE name = 'org-b') ORDER BY created_at DESC LIMIT 1";
    let key = fixture.database.value(key).await;
    let in_a = |kind: &str| format!("org-a {kind} person admin no key");
    let in_b = |kind: &str| format!("org-b {kind} agent ops {key}");
    let told = |side: &str, kind: &str| format!("org-{side} {kind} system - no key");
    let (offered, answered, closed) = ("app_offered", "app_offer_answered", "app_closed_to");
    let expected = [
        in_a(offered),
        in_b(answered),
        told("a", answered),
        in_b(closed),
        told("a", closed),
        in_a(offered),
        in_b(answered),
        told("a", answered),
        in_a(closed),
        told("b", closed),
        in_a(offered),
        in_b(answered),
        told("a", answered),
        in_a(offered),
        in_a(closed),
    ];
    assert_eq!(log(&fixture).await, expected);
}

/// One takes the offer back while the other accepts it. In the end the app is closed, or it is open
/// and the one who took it back was told so, never open without anyone knowing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_offer_that_is_taken_back_and_accepted_at_once_ends_closed() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let by_a = inside(store, a, &a.admin).await;
    let by_b = inside(store, b, &b.admin).await;
    let app = Ref::Id(a.app);
    let open = format!(
        "SELECT count(*) FROM app_organizations WHERE app_id = '{}' AND served_organization_id = '{}'",
        a.app, b.organization
    );
    let mut accepted_first = 0;
    for _ in 0..25 {
        let offer = store.offer_app(&by_a, &app, b.organization, None, now());
        let offer = offer.await.unwrap().into_inner().id;
        let (accepted, closed) = tokio::join!(
            store.accept_offer(&by_b, offer),
            store.close_app(&by_a, &app, b.organization)
        );
        match (accepted, closed) {
            (Ok(_), Ok(was)) => accepted_first += i32::from(was.open),
            (Err(refused), Ok(_)) => assert_eq!(refused, missing(Thing::Offer)),
            other => panic!("{other:?}"),
        }
        assert_eq!(fixture.database.value(open.clone()).await, "0");
    }
    println!("accepted before it was closed: {accepted_first} of 25");
}

/// What goes with a role or an app in another organization is in the log there.
#[tokio::test]
async fn an_organization_is_told_what_the_owner_of_an_app_takes_from_its_people() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    fixture
        .open_app(a.app, a.organization, b.organization)
        .await;
    let (by_a, by_b) = (
        inside(store, a, &a.admin).await,
        inside(store, b, &b.admin).await,
    );
    let app = Ref::Id(a.app);
    let editor = Ref::Name("editor".to_owned());
    // B gives a role of A's app, and changes none.
    let to = Holder::Group(Ref::Id(b.group));
    let given = store.grant(&by_b, &app, &to, Some(&editor), None, now());
    let given = given.await.unwrap().into_inner();
    assert_eq!(given.role.as_deref(), Some("editor"));
    let roles = store.app_roles(&by_b, &app, page()).await.unwrap().items;
    assert_eq!((roles.len(), roles[0].grants), (1, 1), "its own grants");
    let viewer = role_named("viewer");
    let add = store.add_app_role(&by_b, &app, &viewer, None, now()).await;
    assert_eq!(add, Err(missing(Thing::App)));
    let change = AppRoleChange::default();
    let change = store.change_app_role(&by_b, &app, &editor, None, &change);
    assert_eq!(change.await, Err(missing(Thing::App)));
    let remove = store.remove_app_role(&by_b, &app, &editor, None).await;
    assert_eq!(remove, Err(missing(Thing::App)));
    // A role of another app does not fit.
    let other = Ref::Id(b.app_role);
    let wrong = store.grant(&by_b, &app, &to, Some(&other), None, now());
    assert_eq!(wrong.await, Err(missing(Thing::Role)));

    store
        .remove_app_role(&by_a, &app, &editor, None)
        .await
        .unwrap();
    let left = format!("SELECT count(*) FROM access WHERE app_id = '{}'", a.app);
    assert_eq!(fixture.database.value(left).await, "0");
    store.remove_app(&by_a, &app, None).await.unwrap();
    let mut told = log(&fixture).await;
    told.retain(|line| line.starts_with("org-b"));
    let system = |kind: &str| format!("org-b {kind} system - no key");
    let expected = [system("app_role_removed"), system("app_closed_to")];
    assert_eq!(told, expected);
}

/// Numbers that look random and are the same each time.
struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % end
    }
}

/// Fills both organizations with people, groups, apps and access without any plan.
async fn at_random(fixture: &Fixture, random: &mut Random) {
    let (a, b) = (fixture.a.organization, fixture.b.organization);
    let people = 25 + random.below(15);
    // The rules of each, of which some can be met by nobody and one cannot be read.
    let rules = [
        "{}",
        r#"{"methods": ["outside_login"]}"#,
        r#"{"methods": ["password"], "second_step": false, "idle_minutes": 1}"#,
        r#"{"methods": ["email_code"], "longest_hours": 1}"#,
        r#"{"methods": []}"#,
        r#"{"idle_minutes": 0}"#,
        r#"{"longest_hours": 0}"#,
        r#"{"only_from_the_office": true}"#,
    ];
    for side in [&fixture.a, &fixture.b] {
        // Mostly some that can be met.
        let at = random.below(12).min(11) % 12;
        let rules = rules.get(usize::try_from(at).unwrap()).unwrap_or(&"{}");
        break_rules(fixture, side, rules).await;
    }
    let sql = format!(
        "SELECT setseed({seed});
        CREATE TEMP TABLE new_people AS
            SELECT gen_random_uuid() AS id, gen_random_uuid() AS session, n
            FROM generate_series(1, {people}) n;
        INSERT INTO people (id, name) SELECT id, 'Person ' || n FROM new_people;
        INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
            SELECT session, id, sha256(convert_to(session::text, 'UTF8')), now() + interval '1 day'
            FROM new_people;
        INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at)
            SELECT gen_random_uuid(), session, p.id, m.method, m.organization::uuid, now()
            FROM new_people p, (VALUES ('passkey', NULL), ('password', NULL), ('email_code', NULL),
                ('totp', NULL), ('outside_login', '{a}'), ('outside_login', '{b}'))
                m (method, organization);
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT gen_random_uuid(), o::uuid, p.id, 'Person ' || n, 'p' || n || '@example.com'
            FROM new_people p, unnest(ARRAY['{a}', '{b}']) o WHERE random() < 0.8;
        INSERT INTO groups (id, organization_id, name, title)
            SELECT gen_random_uuid(), o::uuid, 'group-' || substr(gen_random_uuid()::text, 1, 8), 'Group'
            FROM unnest(ARRAY['{a}', '{b}']) o, generate_series(1, 5);
        INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT g.organization_id, g.id, m.id
            FROM groups g JOIN memberships m ON m.organization_id = g.organization_id
            WHERE m.ended_at IS NULL AND random() < 0.25 ON CONFLICT DO NOTHING;
        INSERT INTO apps (id, organization_id, issuer_id, name, title, disabled_at)
            SELECT gen_random_uuid(), o::uuid, (SELECT id FROM issuers LIMIT 1),
                'app-' || substr(gen_random_uuid()::text, 1, 8), 'App',
                CASE WHEN random() < 0.15 THEN now() END
            FROM unnest(ARRAY['{a}', '{b}']) o, generate_series(1, 5);
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT p.organization_id, p.id, o::uuid FROM apps p, unnest(ARRAY['{a}', '{b}']) o
            WHERE random() < CASE WHEN o::uuid = p.organization_id THEN 0.85 ELSE 0.4 END
            ON CONFLICT DO NOTHING;
        INSERT INTO roles (id, organization_id, app_id, key, title)
            SELECT gen_random_uuid(), p.organization_id, p.id, k, k
            FROM apps p, unnest(ARRAY['reader', 'writer']) k ON CONFLICT DO NOTHING;
        INSERT INTO access (id, organization_id, app_id, role_id, membership_id)
            SELECT gen_random_uuid(), m.organization_id, s.app_id,
                (SELECT r.id FROM roles r WHERE r.app_id = s.app_id AND m.id IS NOT NULL
                    ORDER BY random() LIMIT (random() * 1.5)::int), m.id
            FROM app_organizations s JOIN memberships m
                ON m.organization_id = s.served_organization_id
            WHERE m.ended_at IS NULL AND random() < 0.2 ON CONFLICT DO NOTHING;
        INSERT INTO access (id, organization_id, app_id, role_id, group_id)
            SELECT gen_random_uuid(), g.organization_id, s.app_id,
                (SELECT r.id FROM roles r WHERE r.app_id = s.app_id AND g.id IS NOT NULL
                    ORDER BY random() LIMIT (random() * 1.5)::int), g.id
            FROM app_organizations s JOIN groups g ON g.organization_id = s.served_organization_id
            WHERE random() < 0.25 ON CONFLICT DO NOTHING;
        UPDATE memberships SET ended_at = now() WHERE ended_at IS NULL AND random() < 0.1;
        DROP TABLE new_people",
        seed = f64::from(u32::try_from(random.below(1000)).unwrap()) / 1000.0,
    );
    fixture.database.run(sql).await;
}

/// The whole of a list, a few at a time.
async fn all<T, F>(limit: u16, id: fn(&T) -> Uuid, list: impl Fn(Option<Uuid>, u16) -> F) -> Vec<T>
where
    F: Future<Output = Result<Listed<T>>>,
{
    let (mut all, mut after) = (Vec::new(), None);
    loop {
        let some = list(after, limit).await.unwrap();
        assert!(some.items.len() <= limit.into());
        after = some.items.last().map(id);
        all.extend(some.items);
        if !some.more {
            return all;
        }
    }
}

/// Who can open an app, and what someone can open, are what a sign-in would say, for everyone and
/// every app of organizations that were put together at random.
#[tokio::test]
async fn who_can_open_an_app_never_differs_from_the_decision() {
    let mut random = Random(0x5eed_1e55_0bad_cafe);
    let (mut opened, mut refused) = (0, std::collections::BTreeMap::new());
    for _ in 0..4 {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        at_random(&fixture, &mut random).await;
        for side in [&fixture.a, &fixture.b] {
            let by = Acting::operator(side.organization);
            let everyone = OpeningFilter {
                ended: true,
                ..OpeningFilter::default()
            };
            let apps = format!(
                "SELECT string_agg(DISTINCT p.id::text, ' ') FROM apps p
                LEFT JOIN app_organizations s ON s.app_id = p.id
                WHERE '{0}' IN (p.organization_id, s.served_organization_id)",
                side.organization
            );
            let sessions = format!(
                "SELECT string_agg(m.id || ' ' || m.person_id || ' ' || s.id, E'\\n')
                FROM memberships m JOIN sessions s ON s.person_id = m.person_id
                WHERE m.organization_id = '{}' AND m.address LIKE 'p%@example.com'",
                side.organization
            );
            let sessions = fixture.database.value(sessions).await;
            let mut table = std::collections::BTreeMap::new();
            for app in fixture.database.value(apps).await.split(' ') {
                let app = AppId::from_uuid(app.parse().unwrap());
                let limit = u16::try_from(1 + random.below(30)).unwrap();
                let (of, by, everyone) = (&Ref::Id(app), &by, &everyone);
                let list = |after: Option<Uuid>, limit| {
                    let after = after.map(MembershipId::from_uuid);
                    store.who_can_open(by, of, everyone, Page { after, limit }, now())
                };
                let who = all(limit, |one| one.what.id.as_uuid(), list).await;
                for one in who {
                    table.insert((one.what.id, app), one.opens);
                }
            }
            for line in sessions.lines() {
                let ids: Vec<Uuid> = line.split(' ').map(|id| id.parse().unwrap()).collect();
                let member = MembershipId::from_uuid(ids[0]);
                let person = PersonId::from_uuid(ids[1]);
                let session = hallkeep_core::SessionId::from_uuid(ids[2]);
                let limit = u16::try_from(1 + random.below(5)).unwrap();
                let (by, everyone) = (&by, &everyone);
                let list = |after: Option<Uuid>, limit| {
                    let after = after.map(AppId::from_uuid);
                    store.what_opens(by, member, everyone, Page { after, limit }, now())
                };
                let what = all(limit, |one| one.what.id.as_uuid(), list).await;
                assert_eq!(
                    what.len(),
                    table.keys().filter(|(id, _)| *id == member).count()
                );
                for one in what {
                    let through = Some(side.organization);
                    let app = one.what.id;
                    let decided = decide_access(store, person, app, through, session, now()).await;
                    let decided = match decided.unwrap() {
                        Decision::Granted(granted) => Ok(granted.roles().clone()),
                        Decision::Refused(refused) => Err(refused.reason),
                        Decision::Choose(_) => panic!("they chose"),
                    };
                    match &decided {
                        Ok(_) => opened += 1,
                        Err(reason) => *refused.entry(reason.code()).or_insert(0) += 1,
                    }
                    assert_eq!(table.remove(&(member, app)), Some(decided.clone()));
                    assert_eq!(one.opens, decided, "{member} {app}");
                    // The grants are those that let them in.
                    if let Ok(roles) = decided {
                        let given = one.grants.iter().filter_map(|given| given.role.clone());
                        assert_eq!(given.collect::<BTreeSet<_>>(), roles);
                        assert!(!one.grants.is_empty());
                    }
                }
            }
        }
    }
    println!("opened {opened}, refused {refused:?}");
    assert!(opened > 100, "{opened}");
    // Each reason that an organization can be told of came up.
    for reason in ["app_off", "not_a_member", "membership_ended", "no_access"] {
        assert!(refused.get(reason).copied() > Some(20), "{refused:?}");
    }
}

/// An organization with 5000 people, 200 groups and 300 apps, some of them given to thousands one by
/// one. Each list has a second to be found, see `Limits` in `scope`.
#[tokio::test]
async fn who_can_open_what_is_quick_with_thousands_of_people() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let sql = format!(
        "INSERT INTO people (id, name) SELECT gen_random_uuid(), 'Many ' || n
            FROM generate_series(1, 5000) n;
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT gen_random_uuid(), '{0}', id, name, replace(lower(name), ' ', '-') || '@example.com'
            FROM people WHERE name LIKE 'Many %';
        INSERT INTO groups (id, organization_id, name, title)
            SELECT gen_random_uuid(), '{0}', 'many-' || n, 'Many ' || n FROM generate_series(1, 200) n;
        INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT '{0}', g.id, m.id
            FROM (SELECT id, row_number() OVER () AS n FROM memberships
                WHERE organization_id = '{0}' AND name LIKE 'Many %') m
            JOIN (SELECT id, row_number() OVER () AS n FROM groups
                WHERE organization_id = '{0}' AND name LIKE 'many-%') g ON (m.n * 7 + g.n) % 20 = 0;
        INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT gen_random_uuid(), '{0}', (SELECT id FROM issuers LIMIT 1), 'many-' || n, 'Many ' || n
            FROM generate_series(1, 300) n;
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT '{0}', id, '{0}' FROM apps WHERE name LIKE 'many-%';
        INSERT INTO access (id, organization_id, app_id, group_id)
            SELECT gen_random_uuid(), '{0}', p.id, g.id FROM apps p, groups g
            WHERE p.name LIKE 'many-%' AND g.name = p.name;
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), '{0}', p.id, m.id FROM apps p, memberships m
            WHERE p.name IN ('many-1', 'many-2') AND m.organization_id = '{0}' AND m.name LIKE 'Many %';
        ANALYZE memberships, groups, group_members, apps, app_organizations, access",
        a.organization
    );
    fixture.database.run(sql).await;
    let by = Acting::operator(a.organization);
    let filter = |opens: Option<bool>, search: Option<&str>| OpeningFilter {
        opens,
        search: search.map(|word| hallkeep_core::Words(vec![word.to_owned()])),
        ended: false,
    };
    let named = |name: &str| Ref::Name(name.to_owned());
    let slow = Time::from_secs(1);
    for (what, app, filter, expected) in [
        ("a page of everyone", "many-1", filter(None, None), 200),
        (
            "those who can, all of them",
            "many-1",
            filter(Some(true), None),
            200,
        ),
        (
            "those who cannot, who are 3 at the end",
            "many-1",
            filter(Some(false), None),
            3,
        ),
        (
            "those who can, who are 1 in 20",
            "many-9",
            filter(Some(true), None),
            200,
        ),
        (
            "those who can, of whom there are none",
            "many-250",
            filter(Some(true), None),
            0,
        ),
        (
            "one of them by name",
            "many-1",
            filter(None, Some("many-4321")),
            1,
        ),
    ] {
        let begun = Instant::now();
        let app = named(app);
        let who = store.who_can_open(&by, &app, &filter, page(), now()).await;
        let who = who.unwrap().items;
        let took = begun.elapsed();
        println!("{what}: {took:?}");
        assert_eq!(who.len(), expected, "{what}");
        assert!(took < slow, "{what}: {took:?}");
    }
    let (app, only) = (named("many-1"), filter(None, Some("many-4321")));
    let one = store.who_can_open(&by, &app, &only, page(), now()).await;
    let person = one.unwrap().items[0].what.id;
    for (what, filter, at_least) in [
        ("a page of the apps of one", filter(None, None), 200),
        ("those that they can open", filter(Some(true), None), 10),
    ] {
        let begun = Instant::now();
        let apps = store.what_opens(&by, person, &filter, page(), now());
        let apps = apps.await.unwrap().items;
        let took = begun.elapsed();
        println!("{what}: {} in {took:?}", apps.len());
        assert!(apps.len() >= at_least, "{what}: {}", apps.len());
        assert!(took < slow, "{what}: {took:?}");
    }
}

/// Each organization's log is as long as it says, and what is older goes by itself.
#[tokio::test]
async fn old_entries_go_by_themselves_and_no_others() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let by = inside(store, a, &a.admin).await;
    let change = |days| SettingsChange {
        audit_kept_days: Some(days),
        ..SettingsChange::default()
    };
    let is = store.settings(&by).await.unwrap();
    assert_eq!(is.audit_kept_days, 365, "a year, unless it is changed");
    for days in [29, 3661] {
        let refused = store.change_settings(&by, None, &change(days)).await;
        assert!(matches!(refused, Err(Error::Invalid { .. })), "{days}");
    }
    let shorter = store.change_settings(&by, None, &change(30)).await;
    assert_eq!(shorter.unwrap().audit_kept_days, 30);
    // More than go at once.
    let old = format!(
        "INSERT INTO audit_log (id, organization_id, at, kind, actor)
        SELECT gen_random_uuid(), o, now() - make_interval(days => d), 'old', 'system'
        FROM unnest(ARRAY['{}', '{}', NULL]::uuid[]) o, unnest(ARRAY[29, 31, 364, 366, 401]) d,
            generate_series(1, 2000)",
        a.organization, b.organization
    );
    fixture.database.run(old).await;
    assert_eq!(store.remove_old_entries().await, Ok(8000 + 4000 + 2000));
    assert_eq!(store.remove_old_entries().await, Ok(0));
    let left = "SELECT string_agg(coalesce(o.name, 'none') || ' ' || c.left, ', ' ORDER BY o.name)
        FROM (SELECT organization_id, count(*) AS left FROM audit_log WHERE kind = 'old'
            GROUP BY 1) c LEFT JOIN organizations o ON o.id = c.organization_id";
    let left = fixture.database.value(left).await;
    assert_eq!(left, "org-a 2000, org-b 6000, none 8000");
}

/// Refusal R21: someone whose membership has ended is given nothing, and is not found where only
/// those who are here now belong.
#[tokio::test]
async fn someone_who_has_left_is_given_nothing_and_opens_nothing() {
    let fixture = Fixture::create().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = inside(store, a, &a.admin).await;
    let ended = a.ended.membership;
    let not_there = Err(missing(Thing::Person));
    let given = store.give_role(&by, ended, Role::Admin).await;
    assert_eq!(given.map(drop), not_there);
    let to = Holder::Person(ended);
    let app = Ref::Id(a.app);
    let given = store.grant(&by, &app, &to, None, None, now()).await;
    assert_eq!(given.map(drop), not_there);
    let everything = OpeningFilter::default();
    let what = store.what_opens(&by, ended, &everything, page(), now());
    let what = what.await.unwrap().items;
    assert!(what.iter().all(|one| one.opens == Err(Reason::Ended)));
    let (person, session) = (a.ended.person, a.ended.session);
    let inside = decide_inside(store, person, a.organization, session, now()).await;
    assert!(inside.unwrap().is_err());
}
