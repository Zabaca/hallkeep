//! What is asked here is what the database has to hold: that a plan does what it said, once, by someone
//! who may, and is in nobody's way. What a file means is tested in `config`, and what someone sees of
//! all this in `hallkeep`.

use hallkeep_core::provisioning::{Closing, ExternalIds, OwnConnection, Provisioning};
use hallkeep_core::{
    AppChange, At, EntryFilter, Failure, FrontChecks, GroupChange, LoginCalled, LoginKind,
    MOST_WAYS, Management, Method, NewKey, OrganizationFailure, Organizations, OutsideLoginFailure,
    OutsideLoginId, Page, Risk, RulesChange, SamlAddress, Sessions, SignedInBy, Spot, WantedAccess,
    WantedApp, WantedAppRole, WantedFrontCheck, WantedGroup, WantedOpenedApp, WantedOrganization,
    WantedOutsideLogin, WantedProvisioning, WantedRole, WantedRules, WantedSaml, WantedTheirSaml,
    Who, decide_key,
};
use sqlx::{AssertSqlSafe, Executor};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tokio::task::JoinSet;

use super::*;
use crate::changes::Walk;
use crate::manage::tests::{agent, inside};
use crate::outside_in_use::{Is, Tried, by_logins_alone, certificate};
use crate::testing::{Fixture, Side, until};
use hallkeep_core::Role::{Admin, Auditor, Helper, Owner};

const PAGE: Page<hallkeep_core::EntryId> = Page {
    after: None,
    limit: 100,
};

fn at<T>(is: T) -> At<T> {
    let spot = Spot::default();
    At { spot, is }
}

fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

fn file(name: &str) -> Wanted {
    Wanted {
        file: name.to_owned(),
        allow_remove: true,
        ..Wanted::default()
    }
}

/// A key that nobody knows is told of only while there is a proxy that needs one and nobody made another.
#[tokio::test]
async fn a_key_is_unknown_until_another_is_made_or_none_is_needed() {
    let fixture = unmanaged().await;
    let (store, by) = (&fixture.store, Acting::operator(fixture.a.organization));
    let names = ["made", "ended", "removed", "left"];
    let apps = names.map(|name| WantedApp {
        front_check: Some(WantedFrontCheck {
            host: Some(at(format!("{name}.example.com"))),
            ..WantedFrontCheck::default()
        }),
        ..app(name)
    });
    let wanted = Wanted {
        apps: apps.into(),
        ..file("a.toml")
    };
    let id = plan(&fixture, &wanted).await.id;
    store.apply_plan(&by, id, now()).await.unwrap();
    let unknown = async || {
        let plan = store.plan(&by, id, now()).await.unwrap();
        let mut unknown = plan.tells.without_proxy_key;
        unknown.sort();
        unknown
    };
    let of = |name: &str| Ref::Name(name.to_owned());
    assert_eq!(unknown().await, ["ended", "left", "made", "removed"]);
    let made = store.new_proxy_key(&by, &of("made"), None, [9; 32]).await;
    made.unwrap();
    assert_eq!(unknown().await, ["ended", "left", "removed"]);
    let ended = store.end_front_check(&by, &of("ended"), None).await;
    ended.unwrap();
    assert_eq!(unknown().await, ["left", "removed"]);
    store.remove_app(&by, &of("removed"), None).await.unwrap();
    assert_eq!(unknown().await, ["left"]);
}

/// Whoever a plan takes the last way in from is signed out of the app, at once and however many ways it
/// takes, and the app is told. Whoever has another way in at the end stays signed in.
#[tokio::test]
async fn whoever_loses_an_app_by_a_plan_is_signed_out_and_the_app_is_told() {
    let to = |to: Holder<Who, String>| WantedAccess {
        to,
        ..access("", Some("editor"))
    };
    let staff = || access("staff", Some("editor"));
    // `admin` has the app by themselves, `member` and `shared` through the group.
    for case in 0..10 {
        let fixture = unmanaged().await;
        let (database, a) = (&fixture.database, &fixture.a);
        let used = "UPDATE auth_codes SET used_at = now() WHERE used_at IS NULL;
            UPDATE oidc_connections SET tell_sign_out_address = 'https://wiki.example.com/out'";
        database.run(used).await;
        let a_way_of_their_own = format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{}', '{}', '{}')",
            a.organization,
            a.app,
            a.member.membership.as_uuid()
        );
        let set_by_file = |kind: &str, id: Uuid| {
            format!(
                "INSERT INTO managed (organization_id, kind, object_id, file)
                VALUES ('{}', '{kind}', '{id}', 'a.toml')",
                a.organization
            )
        };
        let members = |of: &[MembershipId]| WantedGroup {
            members: Some(of.iter().map(|id| at(Who::Id(*id))).collect()),
            ..group("staff")
        };
        let who_opens = |access: Vec<WantedAccess>| WantedApp {
            access: Some(access),
            ..app("wiki")
        };
        let (before, wanted, out) = match case {
            // Two grants that let one person in, both in one statement...
            0 => (
                a_way_of_their_own,
                of_app(who_opens(vec![])),
                "admin member shared",
            ),
            1 => (String::new(), of_group(members(&[])), "member shared"),
            // ...a grant and a place in a group, in two, and one of the two alone.
            2 => {
                let wanted = Wanted {
                    groups: vec![members(&[a.shared.membership])],
                    ..of_app(who_opens(vec![staff()]))
                };
                (a_way_of_their_own, wanted, "admin member")
            }
            3 => (a_way_of_their_own, of_group(members(&[])), "shared"),
            // Another way in place of the one that goes.
            4 => {
                let night = WantedGroup {
                    title: some("Night"),
                    members: Some(vec![at(Who::Id(a.member.membership))]),
                    ..group("night")
                };
                let wanted = Wanted {
                    groups: vec![night],
                    ..of_app(who_opens(vec![access("night", Some("editor"))]))
                };
                (String::new(), wanted, "admin shared")
            }
            // The same people with another role.
            5 => {
                let admin = to(Holder::Person(Who::Id(a.admin.membership)));
                let access = [staff(), admin].map(|one| WantedAccess { role: None, ..one });
                (String::new(), of_app(who_opens(access.into())), "")
            }
            6 => {
                let none = WantedApp {
                    roles: Some(vec![]),
                    ..app("wiki")
                };
                (String::new(), of_app(none), "admin member shared")
            }
            7 => {
                let group = set_by_file("group", a.group.as_uuid());
                (group, file("a.toml"), "member shared")
            }
            8 => {
                let app = set_by_file("app", a.app.as_uuid());
                (app, file("a.toml"), "admin member shared")
            }
            _ => {
                let off = WantedApp {
                    enabled: Some(false),
                    ..app("wiki")
                };
                (String::new(), of_app(off), "admin member shared")
            }
        };
        database.run(before).await;
        let made = plan(&fixture, &wanted).await;
        let by = Acting::operator(a.organization);
        let applied = fixture.store.apply_plan(&by, made.id, now()).await;
        assert!(applied.is_ok(), "{case}: {applied:?}");
        let names = |from: &str| {
            format!(
                "SELECT coalesce(string_agg(m.name, ' ' ORDER BY m.name), '')
                FROM app_sessions s JOIN memberships m ON m.id = s.membership_id {from}
                    AND s.app_id = '{}' AND m.ended_at IS NULL",
                a.app
            )
        };
        let over = names("WHERE sign_in_is_over(s)");
        assert_eq!(database.value(over).await, out, "{case}: signed out");
        fixture.write_ends().await;
        let told = "JOIN jobs j ON j.data ->> 'sign_in' = s.sid::text
            WHERE j.kind = 'tell_signed_out'";
        assert_eq!(database.value(names(told)).await, out, "{case}: told");
    }
}

/// A sign-in that begins looks at the ways in one after the other, and the same ones go in a plan. Neither
/// waits for the other for good, and none begins by a way that is gone.
#[tokio::test]
async fn nobody_comes_in_by_what_a_plan_takes() {
    let fixture = unmanaged().await;
    let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
    let none = Wanted {
        groups: vec![WantedGroup {
            members: Some(vec![]),
            ..group("staff")
        }],
        ..of_app(WantedApp {
            roles: Some(vec![]),
            access: Some(vec![]),
            ..app("wiki")
        })
    };
    let made = plan(&fixture, &none).await;
    let begins = format!(
        "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
            session_id, issuer_id, auth_time, methods)
        SELECT gen_random_uuid(), organization_id, app_id, membership_id, person_id, session_id,
            issuer_id, auth_time, methods FROM app_sessions WHERE id = '{}'",
        a.member.app_session
    );
    // One that has begun and is not saved yet.
    let mut beginning = database.superuser().await;
    let begun = AssertSqlSafe(format!("BEGIN; {begins}"));
    beginning.execute(begun).await.unwrap();
    let by = Acting::operator(a.organization);
    let applies = store.apply_plan(&by, made.id, now());
    let saves = async {
        database.until_one_waits().await;
        beginning.execute("COMMIT").await.unwrap();
    };
    let (applied, ()) = tokio::join!(applies, saves);
    applied.unwrap();
    let open = format!(
        "SELECT count(*) FROM app_sessions s WHERE NOT sign_in_is_over(s) AND app_id = '{}'",
        a.app
    );
    assert_eq!(database.value(open).await, "0");
    let late = beginning.execute(AssertSqlSafe(begins)).await;
    let late = late.unwrap_err();
    assert!(late.to_string().contains("no access"), "{late}");
}

/// Each way that goes has a lock until the plan is done, and the database has only so many for all.
#[tokio::test]
async fn a_plan_takes_only_so_much_away() {
    let fixture = unmanaged().await;
    let (database, a) = (&fixture.database, &fixture.a);
    let many = format!(
        "WITH people AS (
            INSERT INTO people (id, name) SELECT gen_random_uuid(), 'many ' || n
            FROM generate_series(1, {MOST_WAYS} - 1) n RETURNING id, name),
        members AS (
            INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT gen_random_uuid(), '{}', id, name, 'many@example.com' FROM people RETURNING organization_id, id)
        INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT organization_id, '{}', id FROM members",
        a.organization,
        a.group.as_uuid()
    );
    database
        .run(format!("SET session_replication_role = replica; {many}"))
        .await;
    let staff = |of: &[MembershipId]| {
        of_group(WantedGroup {
            members: Some(of.iter().map(|id| at(Who::Id(*id))).collect()),
            ..group("staff")
        })
    };
    let by = Acting::operator(a.organization);
    let all = fixture.store.make_plan(&by, &staff(&[]), now()).await;
    let too_much = PlanFailure::TakesTooMuch(MOST_WAYS + 1);
    assert_eq!(all.err(), Some(too_much.into()));
    let made = plan(&fixture, &staff(&[a.member.membership])).await;
    fixture.store.apply_plan(&by, made.id, now()).await.unwrap();
    let left = format!(
        "SELECT count(*) FROM group_members WHERE group_id = '{}'",
        a.group.as_uuid()
    );
    assert_eq!(database.value(left).await, "1");
}

/// Everybody is read once with their roles, also when Postgres never counted the people, or did when they
/// were few.
#[tokio::test]
async fn a_file_reads_each_person_once() {
    const PEOPLE: usize = 1000;
    for (rows, pages, of_indexes) in [(0, 0, 2), (0, 500, 200), (3, 1, 1)] {
        let mut fixture = Fixture::create().await;
        fixture.many_open_many(PEOPLE, 0).await;
        let (own, roles) = (fixture.a.organization, &fixture.a.roles);
        let give = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT '{own}'::uuid, member, '{}'::uuid FROM public.many
                UNION ALL SELECT '{own}', member, '{}' FROM public.many WHERE n <= 10",
            roles.member.as_uuid(),
            roles.admin.as_uuid(),
        );
        fixture.database.run(give).await;
        fixture.count_as(rows, pages, of_indexes).await;
        let before = fixture.all_read().await;
        let there = fixture.store.setup(&Acting::operator(own)).await.unwrap();
        let read = fixture.all_read().await - before;
        let with = |roles: &[Role]| {
            let roles = roles.iter().copied().collect();
            let people = there.people.values();
            people.filter(|person| person.roles == roles).count()
        };
        // Those of the fixture have roles as well.
        let some = with(&[Role::Member]);
        assert!((PEOPLE - 10..PEOPLE).contains(&some), "{some}");
        assert_eq!(with(&[Role::Member, Role::Admin]), 10);
        assert!(read < 5 * PEOPLE, "{rows} rows on {pages} pages: {read}");
    }
}

/// Those who go had opened many apps, which is what a plan costs, and nobody else's are read. That goes for a
/// database that never counted its rows too, and for one that did when they were few. What is over is
/// written down once for each app, and no statement takes so many that it runs into its limit.
#[tokio::test]
async fn a_plan_takes_much_from_people_who_opened_many_apps() {
    const PEOPLE: usize = 1000;
    const LEAVE: usize = 250;
    const APPS: usize = 20;
    for (rows, pages, of_indexes) in [(0, 0, 2), (0, 500, 200), (3, 1, 1)] {
        let mut fixture = unmanaged().await;
        let a = &fixture.a;
        let (own, staff) = (a.organization, a.group.as_uuid());
        fixture.many_open_many(PEOPLE, APPS).await;
        let goes = "CREATE TABLE public.gone (at timestamptz);
            CREATE FUNCTION public.goes() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$ BEGIN
                INSERT INTO public.gone VALUES (statement_timestamp()); RETURN NULL; END $$;
            CREATE TRIGGER goes AFTER DELETE ON group_members
                FOR EACH ROW EXECUTE FUNCTION public.goes()";
        fixture.database.run(goes).await;
        fixture.count_as(rows, pages, of_indexes).await;
        let stay = format!(
            "SELECT string_agg(membership_id::text, ' ') FROM group_members WHERE group_id = '{staff}'
                AND membership_id NOT IN (SELECT member FROM public.many WHERE n <= {LEAVE})"
        );
        let stay = fixture.database.value(stay).await;
        let stay = stay
            .split(' ')
            .map(|id| MembershipId::from_uuid(id.parse().unwrap()));
        let members = WantedGroup {
            members: Some(stay.map(|id| at(Who::Id(id))).collect()),
            ..group("staff")
        };
        let made = plan(&fixture, &of_group(members)).await;

        let case = format!("{rows} rows on {pages} pages");
        let before = fixture.all_read().await;
        let by = Acting::operator(own);
        let applied = fixture.store.apply_plan(&by, made.id, now()).await;
        let read = fixture.all_read().await - before;
        assert!(applied.is_ok(), "{case}: {applied:?}");
        assert!(read < 100 * LEAVE * APPS, "{case}: {read}");
        let ended = "SELECT count(*) FROM admissions JOIN public.opened ON app = app_id
            WHERE ended_at IS NOT NULL";
        let ended = fixture.database.value(ended).await;
        assert_eq!(ended, (LEAVE * APPS).to_string(), "{case}");
        let queued = "SELECT count(*) FROM jobs WHERE kind = 'end_sign_ins_to_app'";
        assert_eq!(
            fixture.database.value(queued).await,
            APPS.to_string(),
            "{case}"
        );
        let at_once = "SELECT max(n) || ' of ' || sum(n)
            FROM (SELECT count(*) AS n FROM public.gone GROUP BY at) gone";
        let at_once = fixture.database.value(at_once).await;
        assert_eq!(at_once, format!("100 of {LEAVE}"), "{case}");
    }
}

/// One statement of a plan that runs into its limit would do so again, so nobody is told to try again, no
/// more than when all of them together take too long. Whoever only takes something away hears how much that
/// is, since there is nothing else to do first.
#[tokio::test]
async fn a_plan_that_is_too_long_says_what_it_takes() {
    let staff = |title: Option<&str>, stay: &[MembershipId]| {
        of_group(WantedGroup {
            title: title.map(str::to_owned),
            members: Some(stay.iter().map(|id| at(Who::Id(*id))).collect()),
            ..group("staff")
        })
    };
    let one_statement =
        ["AFTER INSERT ON audit_log FOR EACH STATEMENT EXECUTE FUNCTION public.slow(60)"];
    let of = async |wanted: Wanted, slow: &[&str], why: PlanFailure| {
        let fixture = unmanaged().await;
        let made = plan(&fixture, &wanted).await;
        let sleeps = "CREATE FUNCTION public.slow() RETURNS trigger LANGUAGE plpgsql AS
            $$ BEGIN PERFORM pg_sleep(TG_ARGV[0]::float); RETURN NULL; END $$";
        fixture.database.run(sleeps).await;
        for (n, slow) in slow.iter().enumerate() {
            let slow = format!("CREATE TRIGGER slow{n} {slow}");
            fixture.database.run(slow).await;
        }
        let by = Acting::operator(fixture.a.organization);
        let applied = fixture.store.apply_plan(&by, made.id, now()).await;
        assert_eq!(applied.err(), Some(why.into()));
    };
    let takes = |ways, lose| PlanFailure::TakesTooLong { ways, lose };
    // None of these is too long by itself.
    let all_together = [
        "BEFORE DELETE ON group_members FOR EACH STATEMENT EXECUTE FUNCTION public.slow(1.7)",
        "AFTER INSERT ON managed FOR EACH STATEMENT EXECUTE FUNCTION public.slow(3)",
        "AFTER INSERT ON audit_log FOR EACH STATEMENT EXECUTE FUNCTION public.slow(3)",
    ];
    tokio::join!(
        of(staff(None, &[]), &one_statement, takes(2, 2)),
        of(staff(None, &[]), &all_together, takes(2, 2)),
        of(
            staff(Some("New"), &[]),
            &one_statement,
            PlanFailure::TooLong
        ),
        of(titled("New"), &one_statement, PlanFailure::TooLong),
    );
}

fn group(name: &str) -> WantedGroup {
    WantedGroup {
        name: name.to_owned(),
        ..WantedGroup::default()
    }
}

fn app(name: &str) -> WantedApp {
    WantedApp {
        name: name.to_owned(),
        ..WantedApp::default()
    }
}

fn of_group(group: WantedGroup) -> Wanted {
    Wanted {
        groups: vec![group],
        ..file("a.toml")
    }
}

fn of_app(app: WantedApp) -> Wanted {
    Wanted {
        apps: vec![app],
        ..file("a.toml")
    }
}

fn checked(front_check: WantedFrontCheck) -> Wanted {
    of_app(WantedApp {
        front_check: Some(front_check),
        ..app("wiki")
    })
}

fn closing(closing: Closing) -> Wanted {
    of_app(WantedApp {
        provisioning: Some(Box::new(WantedProvisioning {
            closing: Some(closing),
            ..WantedProvisioning::default()
        })),
        ..app("wiki")
    })
}

fn titled(title: &str) -> Wanted {
    of_group(WantedGroup {
        title: some(title),
        ..group("staff")
    })
}

fn roles(lists: &[(Role, &[MembershipId])]) -> Wanted {
    let role = |(role, people): &(Role, &[MembershipId])| WantedRole {
        spot: Spot::default(),
        role: *role,
        people: people.iter().map(|id| at(Who::Id(*id))).collect(),
    };
    Wanted {
        roles: lists.iter().map(role).collect(),
        ..file("a.toml")
    }
}

fn rules(change: RulesChange) -> WantedRules {
    let spot = Spot::default();
    WantedRules { spot, change }
}

/// One at GitHub, which says nothing of it but that.
fn outside(title: &str) -> WantedOutsideLogin {
    WantedOutsideLogin {
        spot: Spot::default(),
        called: LoginCalled::Title(title.to_owned()),
        renamed_from: None,
        kind: at(LoginKind::GitHub),
        issuer: None,
        client_id: None,
        only: None,
        lets_in: None,
        enabled: None,
        saml: Default::default(),
    }
}

fn of_login(login: WantedOutsideLogin) -> Wanted {
    Wanted {
        outside_logins: vec![login],
        ..file("a.toml")
    }
}

fn access(to: &str, role: Option<&str>) -> WantedAccess {
    WantedAccess {
        spot: Spot::default(),
        to: Holder::Group(to.to_owned()),
        role: role.map(str::to_owned),
    }
}

use hallkeep_core::Role;

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// Each thing that a plan can do, in a plan of its own.
pub(crate) async fn every_change(walk: &mut Walk<'_>) {
    let (fixture, side) = (walk.fixture, walk.side);
    let person = Holder::Person(Who::Id(side.admin.membership));
    let own = WantedAccess {
        to: person,
        ..access("", Some("editor"))
    };
    let role = |name: &str, title: &str| WantedAppRole {
        spot: Spot::default(),
        name: name.to_owned(),
        renamed_from: None,
        title: title.to_owned(),
    };
    let host = |host: &str| WantedFrontCheck {
        host: Some(at(host.to_owned())),
        ..WantedFrontCheck::default()
    };
    let (member, shared) = (side.member.membership, side.shared.membership);
    let new_app = WantedApp {
        redirect_addresses: Some(at(vec!["https://new.example.com/".to_owned()])),
        ..app("new")
    };
    let with_saml = WantedApp {
        saml: Some(Box::new(WantedSaml {
            id: Some(at("https://saml.example.com".to_owned())),
            addresses: Some(at(vec![SamlAddress {
                address: "https://saml.example.com/saml".to_owned(),
                number: None,
            }])),
            ..WantedSaml::default()
        })),
        ..app("with-saml")
    };
    // None of them needs one before it, since not all are made in every one of these walks.
    let plans: [(&'static str, Wanted); 29] = [
        (
            "apply_or_try settings",
            Wanted {
                organization: Some(WantedOrganization {
                    title: some("New"),
                    ..WantedOrganization::default()
                }),
                ..file("a.toml")
            },
        ),
        ("apply_or_try adds a group", of_group(group("new"))),
        ("apply_or_try changes a group", titled("New")),
        ("apply_or_try adds an app", of_app(new_app)),
        ("apply_or_try adds an app with SAML", of_app(with_saml)),
        (
            "apply_or_try changes an app",
            of_app(WantedApp {
                title: some("New"),
                ..app("wiki")
            }),
        ),
        (
            "apply_or_try changes how accounts are looked after",
            closing(Closing::Delete),
        ),
        (
            "apply_or_try adds a role in an app",
            of_app(WantedApp {
                roles: Some(vec![role("editor", "editor"), role("reader", "Reader")]),
                ..app("wiki")
            }),
        ),
        (
            "apply_or_try changes a role in an app",
            Wanted {
                allow_remove: false,
                ..of_app(WantedApp {
                    roles: Some(vec![role("editor", "Editor")]),
                    ..app("wiki")
                })
            },
        ),
        (
            "apply_or_try gives access",
            of_app(WantedApp {
                access: Some(vec![
                    access("staff", Some("editor")),
                    access("staff", None),
                    own.clone(),
                ]),
                ..app("wiki")
            }),
        ),
        (
            "apply_or_try gives a role",
            roles(&[(Role::Auditor, &[member])]),
        ),
        (
            "apply_or_try adds a member",
            of_group(WantedGroup {
                members: Some(
                    [member, shared, side.admin.membership]
                        .map(|id| at(Who::Id(id)))
                        .into(),
                ),
                ..group("staff")
            }),
        ),
        (
            "apply_or_try changes who is trusted",
            checked(WantedFrontCheck {
                refuse_sent_headers: Some(false),
                ..WantedFrontCheck::default()
            }),
        ),
        (
            "apply_or_try another host",
            checked(host("another.example.com")),
        ),
        (
            "apply_or_try another proxy key",
            checked(WantedFrontCheck {
                proxy_key: Some(at([7; 32])),
                ..WantedFrontCheck::default()
            }),
        ),
        (
            "apply_or_try another secret",
            of_app(WantedApp {
                secret: Some(at([8; 32])),
                ..app("wiki")
            }),
        ),
        (
            "apply_or_try rules",
            Wanted {
                rules: Some(rules(RulesChange {
                    idle_minutes: Some(9),
                    ..RulesChange::default()
                })),
                ..file("a.toml")
            },
        ),
        (
            "apply_or_try takes access",
            of_app(WantedApp {
                access: Some(vec![access("staff", Some("editor"))]),
                ..app("wiki")
            }),
        ),
        (
            "apply_or_try takes a member",
            of_group(WantedGroup {
                members: Some(vec![at(Who::Id(member))]),
                ..group("staff")
            }),
        ),
        (
            "apply_or_try takes a role",
            // That of whoever does it, last of all.
            roles(&[(Admin, &[side.admin.membership]), (Helper, &[])]),
        ),
        (
            "apply_or_try removes a role in an app",
            of_app(WantedApp {
                roles: Some(Vec::new()),
                ..app("wiki")
            }),
        ),
        (
            "apply_or_try turns an app off",
            of_app(WantedApp {
                enabled: Some(false),
                ..app("wiki")
            }),
        ),
        ("apply_or_try ends a front check", of_app(app("wiki"))),
        (
            "apply_or_try adds an outside login",
            of_login(outside("New by a file")),
        ),
        (
            "apply_or_try changes an outside login",
            of_login(WantedOutsideLogin {
                client_id: Some(at("hallkeep".to_owned())),
                ..outside("Of a file")
            }),
        ),
        (
            "apply_or_try turns an outside login off",
            of_login(WantedOutsideLogin {
                enabled: Some(at(false)),
                ..outside("Of a file")
            }),
        ),
        ("apply_or_try removes an outside login", file("a.toml")),
        ("apply_or_try removes a group", file("a.toml")),
        ("apply_or_try removes an app", file("a.toml")),
    ];
    // Someone has the app again, through the group and by themselves, whatever was taken above.
    let (organization, app, staff) = (side.organization, side.app, side.group.as_uuid());
    let role = format!("(SELECT id FROM roles WHERE app_id = '{app}' AND key = 'editor')");
    let again = format!(
        "DELETE FROM access WHERE organization_id = '{organization}' AND app_id = '{app}';
        DELETE FROM roles WHERE app_id = '{app}' AND key <> 'editor';
        INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT organization_id, id, '{member}' FROM groups WHERE id = '{staff}'
            ON CONFLICT DO NOTHING;
        INSERT INTO access (id, organization_id, app_id, group_id, role_id)
            SELECT gen_random_uuid(), organization_id, '{app}', id, {role}
            FROM groups WHERE id = '{staff}';
        INSERT INTO access (id, organization_id, app_id, membership_id, role_id)
            VALUES (gen_random_uuid(), '{organization}', '{app}', '{}', {role})",
        side.admin.membership.as_uuid(),
    );
    let by_file = OutsideLoginId::new();
    let login = format!(
        "DELETE FROM outside_logins WHERE title = 'Of a file';
        INSERT INTO outside_logins (id, organization_id, kind, title, disabled_at)
        VALUES ('{by_file}', '{organization}', 'github', 'Of a file', now())"
    );
    // Not by a change that anything counts.
    let is_on = format!(
        "SET LOCAL session_replication_role = replica;
        UPDATE outside_logins SET disabled_at = NULL WHERE id = '{by_file}';
        SET LOCAL session_replication_role = origin"
    );
    for (name, wanted) in plans {
        let mark = |kind: &str, id: Uuid| {
            format!(
                "INSERT INTO managed (organization_id, kind, object_id, file)
                VALUES ('{}', '{kind}', '{id}', 'a.toml')",
                side.organization
            )
        };
        fixture.database.run("TRUNCATE managed").await;
        match name {
            "apply_or_try ends a front check" => {
                let mark = mark("front_check", side.app.as_uuid());
                fixture.database.run(mark).await;
            }
            "apply_or_try removes a group" => {
                let mark = mark("group", side.group.as_uuid());
                let on = "UPDATE apps SET disabled_at = NULL";
                walk.prepare(format!("{mark}; {on}; {again}")).await;
            }
            "apply_or_try changes an outside login" => walk.prepare(login.clone()).await,
            "apply_or_try turns an outside login off" => {
                walk.prepare(format!("{login}; {is_on}")).await;
            }
            "apply_or_try removes an outside login" => {
                let mark = mark("outside_login", by_file.as_uuid());
                walk.prepare(format!("{login}; {mark}")).await;
            }
            "apply_or_try removes an app" => {
                let mark = mark("app", side.app.as_uuid());
                walk.prepare(format!("{mark}; {again}")).await;
            }
            "apply_or_try removes a role in an app" => {
                walk.prepare(again.clone()).await;
            }
            "apply_or_try turns an app off" => walk.prepare(again.clone()).await,
            // What was given above, if it was. So the admin has the app by themselves alone, and then
            // not at all.
            "apply_or_try takes access" | "apply_or_try takes a member" => {
                let admin = side.admin.membership;
                let given = format!(
                    "DELETE FROM access WHERE role_id IS NULL;
                    DELETE FROM group_members WHERE membership_id = '{admin}'"
                );
                walk.prepare(given).await;
            }
            "apply_or_try takes a role" => {
                let give = format!(
                    "INSERT INTO membership_roles (organization_id, membership_id, role_id)
                    VALUES ('{}', '{member}', '{}') ON CONFLICT DO NOTHING",
                    side.organization,
                    side.roles.helper.as_uuid()
                );
                fixture.database.run(give).await;
            }
            _ => {}
        }
        // Whoever has ended makes none, and applies one that someone else made.
        let operator = Acting::operator(side.organization);
        let plan = walk.store.make_plan(&operator, &wanted, now()).await;
        let plan = plan.unwrap_or_else(|why| panic!("{name}: {why:?}"));
        assert_eq!(plan.tells.changes.len(), 1, "{name}: {:?}", plan.tells);
        let applied = if plan.tells.adds_saml() {
            let key = crate::saml::key_of(side.organization);
            let (store, by) = (walk.store, walk.by);
            store.apply_plan_with_key(by, plan.id, &key, now()).await
        } else {
            walk.store.apply_plan(walk.by, plan.id, now()).await
        };
        walk.did(name, applied).await;
    }
}

/// The fixture without its mark, by which another file sets the app.
async fn unmanaged() -> Fixture {
    let fixture = Fixture::create().await;
    fixture.database.run("TRUNCATE managed").await;
    fixture
}

async fn plan(fixture: &Fixture, wanted: &Wanted) -> Plan {
    let by = Acting::operator(fixture.a.organization);
    let plan = fixture.store.make_plan(&by, wanted, now()).await;
    plan.unwrap_or_else(|why| panic!("{why:?}"))
}

fn is_changed<T: std::fmt::Debug>(result: &Result<T>) -> Option<&[String]> {
    match result {
        Err(Error::Management(Failure::Plan(PlanFailure::Changed(names)))) => Some(names),
        _ => None,
    }
}

fn is_applied_before<T>(result: &Result<T>) -> bool {
    let failure = match result {
        Err(Error::Management(Failure::Plan(failure))) => failure,
        _ => return false,
    };
    matches!(failure, PlanFailure::AlreadyApplied(_))
}

async fn title(fixture: &Fixture) -> String {
    let sql = format!(
        "SELECT title FROM groups WHERE id = '{}'",
        fixture.a.group.as_uuid()
    );
    fixture.database.value(sql).await
}

/// Whether it waits is found out by doing it, and nothing of that is left: not what it changes, not in the
/// log, and it can be applied afterwards.
#[tokio::test]
async fn a_plan_that_is_only_tried_leaves_nothing() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (by, _) = agent(store, a, "ops", [9; 32]).await;
    let everything = "SELECT md5(concat(
        (SELECT string_agg(t::text, ',' ORDER BY id) FROM groups t),
        (SELECT string_agg(t::text, ',' ORDER BY id) FROM audit_log t),
        (SELECT string_agg(t::text, ',' ORDER BY object_id) FROM managed t),
        (SELECT string_agg(t::text, ',' ORDER BY membership_id, role_id) FROM membership_roles t),
        (SELECT string_agg(t::text, ',' ORDER BY id) FROM plans t),
        (SELECT string_agg(t::text, ',' ORDER BY id) FROM approvals t)))";
    let small = store.make_plan(&by, &titled("New"), now()).await.unwrap();
    let admins = [a.admin.membership, a.member.membership];
    let large = store
        .make_plan(&by, &roles(&[(Admin, &admins)]), now())
        .await;
    let large = large.unwrap();
    let before = fixture.database.value(everything).await;
    for (plan, needs) in [(&small, None), (&large, Some(Admin))] {
        for _ in 0..2 {
            let waits = store.would_wait(&by, plan.id, now()).await;
            assert_eq!(waits, Ok(needs));
        }
        assert_eq!(fixture.database.value(everything).await, before);
    }
    let done = store.apply_plan(&by, small.id, now()).await.unwrap();
    assert!(done.applied_at.is_some());
    assert_eq!(title(&fixture).await, "New");
    // One that would be refused waits for nobody.
    assert_eq!(store.would_wait(&by, small.id, now()).await, Ok(None));
}

/// Refusals R26 and R40. A file is no way around the word that the change by itself takes, and says nothing beside it: the
/// address, the token and whose the workspace is stay.
#[tokio::test]
async fn an_agents_file_asks_before_it_decides_over_accounts() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (by, _) = agent(store, a, "ops", [9; 32]).await;
    let before = store.connection_of(a.organization, a.app).await.unwrap();
    let before = before.unwrap();
    assert_eq!(before.connection.closing, Closing::Deactivate);
    let with = |of: WantedProvisioning| {
        of_app(WantedApp {
            provisioning: Some(Box::new(of)),
            ..app("wiki")
        })
    };
    let kept = before.connection.ways.external_ids;
    let other = ExternalIds::ALL.iter().find(|one| **one != kept);
    for wanted in [
        closing(Closing::Delete),
        with(WantedProvisioning {
            puts_right: Some(true),
            ..WantedProvisioning::default()
        }),
        with(WantedProvisioning {
            external_ids: other.copied(),
            ..WantedProvisioning::default()
        }),
    ] {
        let made = store.make_plan(&by, &wanted, now()).await.unwrap();
        assert_eq!(store.would_wait(&by, made.id, now()).await, Ok(Some(Admin)));
        let asked = store.apply_plan(&by, made.id, now()).await;
        let Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) = asked else {
            panic!("{asked:?}");
        };
        assert!(asked.risks.contains(&Risk::ChangesAppAccounts));
        let now = store.connection_of(a.organization, a.app).await.unwrap();
        assert_eq!(now, Some(before.clone()));
    }

    // How the app writes something decides over nobody.
    let ways = with(WantedProvisioning {
        plain_json: Some(!before.connection.ways.plain_json),
        ..WantedProvisioning::default()
    });
    let made = store.make_plan(&by, &ways, now()).await.unwrap();
    store.apply_plan(&by, made.id, now()).await.unwrap();
    let after = store.connection_of(a.organization, a.app).await.unwrap();
    let after = after.unwrap();
    assert_ne!(after.connection.ways, before.connection.ways);
    let same = |of: &OwnConnection| {
        (
            of.connection.address.clone(),
            of.connection.closing,
            of.token.clone(),
            of.place,
            of.own_workspace,
        )
    };
    assert_eq!(same(&after), same(&before));
}

/// When there was no time to see whether something of it is left to do, nobody is told that there is.
#[tokio::test]
async fn a_file_that_could_not_be_worked_out_again_waits_on() {
    let fixture = unmanaged().await;
    let store = &fixture.store;
    let by = Acting::operator(fixture.a.organization);
    let plan = plan(&fixture, &titled("New")).await;
    let waits = "UPDATE plans SET waits_until = now() + interval '1 day'";
    fixture.database.run(waits).await;
    store.apply_plan(&by, plan.id, now()).await.unwrap();
    let in_no_time = store.leaves_nothing(&by, plan.id, Duration::ZERO).await;
    assert_eq!(in_no_time, Err(PlanFailure::TooLong.into()));
    let in_time = store.leaves_nothing(&by, plan.id, WORKS_LONGEST).await;
    assert_eq!(in_time, Ok(true));

    // What is too much at any time does not wait on, or it would say "try again" at every yes.
    let group = |n| WantedGroup {
        name: format!("group-{n}"),
        title: Some("x".repeat(200)),
        ..WantedGroup::default()
    };
    let mut much = titled("New");
    much.groups = (0..25_000).map(group).collect();
    let much = serde_json::to_string(&much).unwrap();
    let grown = format!("UPDATE plans SET wanted = '{much}'");
    fixture.database.run(grown).await;
    let too_much = store.leaves_nothing(&by, plan.id, WORKS_LONGEST).await;
    assert_eq!(too_much, Ok(false));
}

/// Refusal (R27): a plan is applied once, however many do it at the same moment.
#[tokio::test]
async fn of_50_who_apply_one_plan_at_once_one_does() {
    let fixture = unmanaged().await;
    let plan = plan(&fixture, &titled("New")).await;
    let mut all = JoinSet::new();
    for _ in 0..50 {
        let store = fixture.store.clone();
        let by = Acting::operator(fixture.a.organization);
        all.spawn(async move { store.apply_plan(&by, plan.id, now()).await });
    }
    let results = all.join_all().await;
    assert_eq!(results.iter().filter(|one| one.is_ok()).count(), 1);
    assert_eq!(
        results.iter().filter(|one| is_applied_before(one)).count(),
        49
    );
    let written = "SELECT count(*) FROM audit_log WHERE kind IN ('group_changed', 'plan_applied')";
    assert_eq!(fixture.database.value(written).await, "2");
    // What the file asked for is not kept once it is done.
    let kept = "SELECT count(*) FROM plans WHERE wanted IS NOT NULL AND file = 'a.toml'";
    assert_eq!(fixture.database.value(kept).await, "0");
}

/// Refusal (R27): of plans that were made from the same, one is applied, and each of the others was made
/// for an organization that is not there any more.
#[tokio::test]
async fn of_plans_made_from_the_same_one_is_applied() {
    let fixture = unmanaged().await;
    let mut plans = Vec::new();
    for number in 0..20 {
        plans.push(plan(&fixture, &titled(&format!("Title {number}"))).await.id);
    }
    let mut all = JoinSet::new();
    for id in plans {
        let store = fixture.store.clone();
        let by = Acting::operator(fixture.a.organization);
        all.spawn(async move { store.apply_plan(&by, id, now()).await });
    }
    let results = all.join_all().await;
    let done: Vec<_> = results.iter().filter_map(|one| one.as_ref().ok()).collect();
    assert_eq!(done.len(), 1);
    let changed = results.iter().filter_map(is_changed);
    assert_eq!(
        changed.filter(|names| *names == ["groups.staff"]).count(),
        19
    );
    let [entry] = done[0].tells.changes.as_slice() else {
        panic!("{done:?}");
    };
    assert_eq!(title(&fixture).await, entry.title);
}

/// Refusal (R27): a change by someone else at the same moment comes before the plan, which is refused
/// then, or after it. It is never lost under the plan.
#[tokio::test]
async fn a_single_change_beside_a_plan_is_never_lost() {
    let fixture = unmanaged().await;
    let by = Acting::operator(fixture.a.organization);
    let (mut before, mut after) = (0, 0);
    for round in 0..30 {
        let made = plan(&fixture, &titled(&format!("Plan {round}"))).await;
        let change = GroupChange {
            title: Some(format!("Single {round}")),
            ..GroupChange::default()
        };
        let staff = Ref::Id(fixture.a.group);
        let single = fixture.store.change_group(&by, &staff, None, &change);
        let applied = fixture.store.apply_plan(&by, made.id, now());
        // Whoever is first in line goes first.
        let (single, applied) = if round % 2 == 0 {
            tokio::join!(single, applied)
        } else {
            let (applied, single) = tokio::join!(applied, single);
            (single, applied)
        };
        assert!(single.is_ok());
        if applied.is_ok() {
            after += 1;
        } else {
            assert_eq!(is_changed(&applied).unwrap(), ["groups.staff"]);
            before += 1;
        }
        assert_eq!(title(&fixture).await, format!("Single {round}"));
    }
    assert_eq!(before + after, 30);
    assert!(before > 0, "none of the changes came first");
}

/// Refusal (R27): anything that the plan looked at counts, also what it would not have changed.
#[tokio::test]
async fn whatever_a_plan_looked_at_has_to_be_the_same() {
    let fixture = unmanaged().await;
    let a = &fixture.a;
    let gives = of_app(WantedApp {
        access: Some(vec![access("staff", Some("editor")), access("staff", None)]),
        ..app("wiki")
    });
    let gives = Wanted {
        allow_remove: false,
        ..gives
    };
    for (change, names) in [
        // Another member of the group would get it as well.
        (
            format!(
                "INSERT INTO group_members (organization_id, group_id, membership_id)
                VALUES ('{}', '{}', '{}')",
                a.organization, a.group, a.admin.membership
            ),
            &["groups.staff"][..],
        ),
        (
            format!("UPDATE apps SET disabled_at = now() WHERE id = '{}'", a.app),
            &["apps.wiki"],
        ),
        (
            format!(
                "UPDATE oidc_connections SET client_secret_hash = pg_catalog.sha256('x'::bytea) WHERE app_id = '{}'",
                a.app
            ),
            &["apps.wiki"],
        ),
        (
            format!(
                "UPDATE provisioning SET puts_right = NOT puts_right WHERE app_id = '{}'",
                a.app
            ),
            &["apps.wiki"],
        ),
        (
            format!(
                "UPDATE managed SET file = 'other.toml' WHERE organization_id = '{}'",
                a.organization
            ),
            &["apps.wiki"],
        ),
    ] {
        fixture.database.run("TRUNCATE managed").await;
        fixture
            .database
            .run(format!(
                "INSERT INTO managed (organization_id, kind, object_id, file)
                VALUES ('{}', 'app', '{}', 'a.toml')",
                a.organization, a.app
            ))
            .await;
        let made = plan(&fixture, &gives).await;
        fixture.database.run(change.clone()).await;
        let by = Acting::operator(a.organization);
        let applied = fixture.store.apply_plan(&by, made.id, now()).await;
        let told: Vec<_> = is_changed(&applied).unwrap().to_vec();
        assert!(
            names.iter().all(|name| told.contains(&(*name).to_owned())),
            "{change}: {told:?}"
        );
    }
    // Someone's name is in what the plan says, and nothing else rests on it.
    let made = plan(&fixture, &roles(&[(Auditor, &[a.member.membership])])).await;
    let rename = format!(
        "UPDATE memberships SET name = 'Other' WHERE id = '{}'",
        a.member.membership
    );
    fixture.database.run(rename).await;
    let by = Acting::operator(a.organization);
    let applied = fixture.store.apply_plan(&by, made.id, now()).await;
    assert_eq!(is_changed(&applied), Some(&[][..]));
}

/// Refusal (R27): another organization's plan is not found, and nor is one whose hour is over.
#[tokio::test]
async fn a_plan_is_there_for_its_organization_and_for_an_hour() {
    let fixture = unmanaged().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let made = plan(&fixture, &titled("New")).await;
    let not_found = Error::Management(Failure::NotFound(Thing::Plan));
    let there = inside(store, b, &b.admin).await;
    let theirs = Acting::operator(b.organization);
    for by in [&there, &theirs] {
        let read = store.plan(by, made.id, now()).await;
        assert_eq!(read.unwrap_err(), not_found);
        let applied = store.apply_plan(by, made.id, now()).await;
        assert_eq!(applied.unwrap_err(), not_found);
    }
    let by = Acting::operator(a.organization);
    assert_eq!(made.expires_at - made.created_at, PLAN_LASTS);
    let later = made.expires_at;
    let read = store.plan(&by, made.id, later).await;
    assert_eq!(read.unwrap_err(), not_found);
    let applied = store.apply_plan(&by, made.id, later).await;
    assert_eq!(applied.unwrap_err(), not_found);
    let just = later - time::Duration::SECOND;
    let read = store.plan(&by, made.id, just).await.unwrap();
    assert_eq!((&read.tells, read.applied_at), (&made.tells, None));
    // A clock can be finer than what Postgres keeps, and the answers are the same all the same.
    let just = just.replace_nanosecond(123_456_789).unwrap();
    let applied = store.apply_plan(&by, made.id, just).await.unwrap();
    let read = store.plan(&by, made.id, just).await.unwrap();
    assert!(read.applied_at.is_some());
    assert_eq!(read.applied_at, applied.applied_at);
    let made = store.make_plan(&by, &titled("Newer"), just).await.unwrap();
    let read = store.plan(&by, made.id, just).await.unwrap();
    let times = |plan: &Plan| (plan.created_at, plan.expires_at);
    assert_eq!(times(&read), times(&made));
}

/// A plan can be of many megabytes, so none stays after its hour, whether it was applied or not.
#[tokio::test]
async fn plans_go_when_their_hour_is_over() {
    let fixture = unmanaged().await;
    let store = &fixture.store;
    let by = Acting::operator(fixture.a.organization);
    let before = now() - PLAN_LASTS - time::Duration::SECOND;
    let old = titled("Old");
    store.make_plan(&by, &old, before).await.unwrap();
    let used = store.make_plan(&by, &old, before).await.unwrap();
    store.apply_plan(&by, used.id, before).await.unwrap();
    let new = store.make_plan(&by, &titled("New"), now()).await.unwrap();
    assert_eq!(store.remove_expired().await.unwrap(), 2);
    let left = "SELECT count(*) FROM plans WHERE file = 'a.toml'";
    assert_eq!(fixture.database.value(left).await, "1");
    store.plan(&by, new.id, now()).await.unwrap();
}

/// Refusal (R27): a plan is worth what whoever applies it may do, and not what whoever made it may.
#[tokio::test]
async fn a_plan_does_what_the_one_who_applies_it_may() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let admin = inside(store, a, &a.admin).await;
    set_roles(&fixture, a, a.member.membership, &["helper"]).await;
    let helper = inside(store, a, &a.member).await;
    assert_eq!(helper.role(), Helper);
    let refused = Error::NotAllowed(NotAllowed::Permission);

    let made = store
        .make_plan(&admin, &titled("New"), now())
        .await
        .unwrap();
    let applied = store.apply_plan(&helper, made.id, now()).await;
    assert_eq!(applied.unwrap_err(), refused);
    // Whoever may read makes one, and someone who may applies it.
    let made = store
        .make_plan(&helper, &titled("New"), now())
        .await
        .unwrap();
    assert!(store.apply_plan(&admin, made.id, now()).await.is_ok());

    // An admin makes nobody an owner by a plan either, and takes it from nobody.
    let owner = roles(&[(Owner, &[a.member.membership])]);
    let made = store.make_plan(&admin, &owner, now()).await.unwrap();
    assert!(made.tells.needs_owner);
    let applied = store.apply_plan(&admin, made.id, now()).await;
    assert_eq!(
        applied.unwrap_err(),
        Error::NotAllowed(NotAllowed::AboveOwnRole)
    );
    let shorter = Wanted {
        organization: Some(WantedOrganization {
            audit_kept_days: Some(30),
            ..WantedOrganization::default()
        }),
        ..file("a.toml")
    };
    let made = store.make_plan(&admin, &shorter, now()).await.unwrap();
    assert!(made.tells.needs_owner);
    let applied = store.apply_plan(&admin, made.id, now()).await;
    let by_owner = OrganizationFailure::LogShortenedByOwner;
    assert_eq!(applied.unwrap_err(), by_owner.into());

    // A role that was taken in between counts, though they are still let in with it.
    let made = store
        .make_plan(&admin, &titled("Newer"), now())
        .await
        .unwrap();
    set_roles(&fixture, a, a.admin.membership, &["helper"]).await;
    let applied = store.apply_plan(&admin, made.id, now()).await;
    assert_eq!(applied.unwrap_err(), refused);
    assert_eq!(title(&fixture).await, "New");
}

/// Gives someone these roles and no others, without asking anybody.
async fn set_roles(fixture: &Fixture, side: &Side, who: MembershipId, roles: &[&str]) {
    let roles = roles.join("', '");
    let sql = format!(
        "DELETE FROM membership_roles WHERE membership_id = '{who}';
        INSERT INTO membership_roles (organization_id, membership_id, role_id)
        SELECT organization_id, '{who}', id FROM roles
        WHERE organization_id = '{}' AND app_id IS NULL AND key IN ('{roles}')",
        side.organization
    );
    fixture.database.run(sql).await;
}

/// A file that names the ways in as they are, and shorter sign-ins, is not refused for an owner whom those
/// ways shut out already.
#[tokio::test]
async fn a_file_that_leaves_the_ways_in_alone_is_not_refused_for_an_owner() {
    let fixture = unmanaged().await;
    fixture.agents_need_no_approval().await;
    let (store, a) = (&fixture.store, &fixture.a);
    set_roles(&fixture, a, a.admin.membership, &["owner"]).await;
    let sql = format!(
        "UPDATE organizations SET rules = '{{\"methods\": [\"password\"], \"second_step\": false}}';
        UPDATE outside_logins SET disabled_at = now();
        DELETE FROM passwords WHERE person_id = '{}'",
        a.admin.person.as_uuid()
    );
    fixture.database.run(sql).await;
    let by_key = agent(store, a, "pipeline", [9; 32]).await.0;
    let wanted = |second_step| Wanted {
        rules: Some(rules(RulesChange {
            methods: Some([Method::Password].into()),
            second_step: Some(second_step),
            longest_hours: Some(3),
            ..RulesChange::default()
        })),
        ..file("a.toml")
    };
    let apply = async |wanted: &Wanted| {
        let made = store.make_plan(&by_key, wanted, now()).await.unwrap();
        store.apply_plan(&by_key, made.id, now()).await.map(drop)
    };
    let shut_out = Failure::Organization(OrganizationFailure::RulesShutOutOwners);
    assert_eq!(apply(&wanted(true)).await, Err(Error::Management(shut_out)));
    assert_eq!(apply(&wanted(false)).await, Ok(()));
}

/// Refusal: nobody is shut out by a plan who would not be by the same changes one by one, and what is
/// good only in the end is not refused for its middle.
#[tokio::test]
async fn the_last_owner_and_the_rules_are_judged_by_the_end() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (admin, member) = (a.admin.membership, a.member.membership);
    set_roles(&fixture, a, admin, &["owner"]).await;
    // The member signs in with a password alone.
    let password = format!(
        "DELETE FROM passkeys WHERE person_id = '{0}'; DELETE FROM second_steps WHERE person_id = '{0}'",
        a.member.person.as_uuid()
    );
    fixture.database.run(password).await;
    let owner = inside(store, a, &a.admin).await;
    let by_key = agent(store, a, "pipeline", [9; 32]).await.0;
    let operator = Acting::operator(a.organization);
    let other = |change: RulesChange| Wanted {
        rules: Some(rules(change)),
        ..roles(&[(Owner, &[member])])
    };
    let refused = |by: &Acting, wanted: Wanted| {
        let (store, by) = (store.clone(), by.clone());
        async move {
            let made = store.make_plan(&by, &wanted, now()).await.unwrap();
            store.apply_plan(&by, made.id, now()).await.unwrap_err()
        }
    };
    // By the rules that stay, the only owner who would be left has no way in.
    let stays = RulesChange::default();
    let last = Error::from(NotAllowed::LastOwner);
    assert_eq!(refused(&owner, other(stays.clone())).await, last);
    assert_eq!(refused(&operator, other(stays)).await, last);
    // Nor by rules that only the one who goes can meet.
    let passkey = RulesChange {
        methods: Some([Method::Passkey].into()),
        ..RulesChange::default()
    };
    assert_eq!(refused(&owner, other(passkey)).await, last);
    assert_ne!(by_key.role(), Owner);
    let held = store.settings(&operator).await.unwrap();
    assert_eq!(held.version, 1, "nothing of these was done");

    // Rules that let the new owner in come with them, though under the old ones they would be refused.
    let password = RulesChange {
        second_step: Some(false),
        ..RulesChange::default()
    };
    let made = store.make_plan(&owner, &other(password), now()).await;
    let made = made.unwrap();
    store.apply_plan(&owner, made.id, now()).await.unwrap();
    let owners = format!(
        "SELECT string_agg(h.membership_id::text, ' ') FROM membership_roles h
        WHERE h.role_id = '{}'",
        a.roles.owner.as_uuid()
    );
    assert_eq!(fixture.database.value(owners).await, member.to_string());
}

/// A key goes back to whoever made it, and does no more than they may. When a plan takes their role, all
/// else that it does is done first.
#[tokio::test]
async fn a_plan_takes_the_role_of_the_one_who_applies_it_last() {
    let fixture = unmanaged().await;
    fixture.agents_need_no_approval().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let admin = inside(store, a, &a.admin).await;
    let new = NewKey {
        agent: "pipeline".to_owned(),
        role: Some(Admin),
        read_only: false,
        apps: None,
        expires_at: now() + time::Duration::DAY,
        may_end_sooner: true,
        hash: [9; 32],
    };
    let made = store.add_key(&admin, &new, None, now()).await.unwrap();
    assert!(matches!(made, hallkeep_core::Made::Now(_)));
    let by = decide_key(store, [9; 32], now()).await.unwrap().unwrap();
    let (own, member) = (a.admin.membership, a.member.membership);
    set_roles(&fixture, a, member, &["admin", "auditor"]).await;
    let takes = roles(&[(Admin, &[]), (Auditor, &[own])]);
    let made = store.make_plan(&by, &takes, now()).await.unwrap();
    let applied = store.apply_plan(&by, made.id, now()).await.unwrap();
    let keys: Vec<_> = applied.tells.keys.iter().map(|key| key.role).collect();
    assert_eq!(
        keys,
        [Some(Auditor)],
        "the key does less, and is told of once"
    );
    let again = store.apply_plan(&by, made.id, now()).await;
    assert!(again.is_err());

    // The same for someone who does it themselves, and for a key that does less with each role that its
    // maker loses.
    set_roles(&fixture, a, own, &["admin"]).await;
    set_roles(&fixture, a, member, &["admin", "auditor"]).await;
    let made = store.make_plan(&admin, &takes, now()).await.unwrap();
    store.apply_plan(&admin, made.id, now()).await.unwrap();
    set_roles(&fixture, a, member, &["admin", "helper", "auditor"]).await;
    let maker = inside(store, a, &a.member).await;
    let new = NewKey {
        agent: "other".to_owned(),
        hash: [8; 32],
        ..new
    };
    store.add_key(&maker, &new, None, now()).await.unwrap();
    let takes = roles(&[(Admin, &[]), (Helper, &[])]);
    let operator = Acting::operator(a.organization);
    let made = store.make_plan(&operator, &takes, now()).await.unwrap();
    let applied = store.apply_plan(&operator, made.id, now()).await.unwrap();
    let keys: Vec<_> = applied.tells.keys.iter().map(|key| key.role).collect();
    assert_eq!(keys, [Some(Auditor)]);
    assert_eq!(applied.tells, made.tells, "it was said before");

    // It is what taking the role alone says, also of keys that end nothing by it.
    set_roles(&fixture, a, member, &["admin", "auditor"]).await;
    for (role, hash) in [(Auditor, [7; 32]), (Helper, [6; 32])] {
        let new = NewKey {
            agent: format!("has-{}", role.as_str()),
            role: Some(role),
            read_only: false,
            apps: None,
            hash,
            ..new.clone()
        };
        store.add_key(&maker, &new, None, now()).await.unwrap();
    }
    let takes = roles(&[(Admin, &[])]);
    let made = store.make_plan(&operator, &takes, now()).await;
    let said = made.unwrap().tells.keys;
    let (_, keys) = store.take_role(&operator, member, Admin).await.unwrap();
    assert_eq!(said, keys);
    assert_eq!(keys.len(), 2);
}

fn event(entry: &hallkeep_core::Entry) -> Event {
    let mut whole: serde_json::Value = serde_json::from_str(&entry.details).unwrap();
    whole["kind"] = entry.kind.clone().into();
    serde_json::from_value(whole).unwrap()
}

/// The log has an entry for each thing that a plan did, by whom, with which key, and in which plan.
#[tokio::test]
async fn each_thing_that_a_plan_does_is_in_the_log_under_the_plan() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let (by, key) = agent(store, a, "pipeline", [9; 32]).await;
    let people = [a.admin.membership, a.member.membership];
    let wanted = Wanted {
        groups: vec![
            WantedGroup {
                external_id: Some(at("staff-1".to_owned())),
                members: Some(people.map(|id| at(Who::Id(id))).into()),
                ..group("new")
            },
            WantedGroup {
                external_id: Some(at(String::new())),
                members: Some(Vec::new()),
                ..group("staff")
            },
        ],
        apps: vec![WantedApp {
            access: Some(vec![access("new", None), access("new", Some("editor"))]),
            ..app("wiki")
        }],
        ..file("a.toml")
    };
    let made = store.make_plan(&by, &wanted, now()).await.unwrap();
    store.apply_plan(&by, made.id, now()).await.unwrap();
    let operator = Acting::operator(a.organization);
    let entries = store
        .entries(&operator, &EntryFilter::default(), PAGE)
        .await
        .unwrap()
        .items;
    let of_plan: Vec<_> = entries
        .iter()
        .filter(|entry| entry.word.plan == Some(made.id))
        .collect();
    assert!(of_plan.iter().all(|entry| entry.word.key == Some(key)));
    let mut told: Vec<_> = of_plan
        .iter()
        .map(|entry| match event(entry) {
            Event::GroupAdded { group } => format!("added {}", group.name),
            // As it was before the plan took it for the other group.
            Event::GroupChanged { group, changes } => {
                format!("{} {:?}", group.name, changes[0].from)
            }
            Event::GroupMemberAdded { group, member } => {
                format!("{} in {}", member.name, group.name)
            }
            Event::GroupMemberRemoved { group, member } => {
                format!("{} out of {}", member.name, group.name)
            }
            Event::AccessGiven { app, to, role, .. } => match to {
                Holder::Group(group) => format!("{} to {} as {role:?}", app.name, group.name),
                Holder::Person(person) => person.name.clone(),
            },
            Event::AccessTaken { from, role, .. } => match from {
                Holder::Group(group) => format!("taken from {} as {role:?}", group.name),
                Holder::Person(person) => format!("taken from {} as {role:?}", person.name),
            },
            Event::PlanApplied { plan, file } => format!("{file} {}", plan == made.id),
            other => format!("{other:?}"),
        })
        .collect();
    told.sort();
    assert_eq!(
        told,
        [
            "a.toml true",
            "added new",
            "admin in new",
            "member in new",
            "member out of staff",
            "shared out of staff",
            "staff \"staff-1\"",
            "taken from admin as Some(\"editor\")",
            "taken from staff as Some(\"editor\")",
            "wiki to new as None",
            "wiki to new as Some(\"editor\")",
        ]
    );
    // And it is there, not only written down.
    let again = store.make_plan(&by, &wanted, now()).await.unwrap().tells;
    assert_eq!((again.changes, again.left), (Vec::new(), Vec::new()));
}

/// What a file sets is marked, and whoever changes it elsewhere hears of it.
#[tokio::test]
async fn what_a_file_sets_is_known() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = Acting::operator(a.organization);
    let grant = store
        .grants(
            &by,
            &hallkeep_core::GrantFilter::default(),
            Page {
                after: None,
                limit: 1,
            },
        )
        .await
        .unwrap()
        .items[0]
        .id;
    let points = [
        Pointed::Organization,
        Pointed::Rules,
        Pointed::Role(Admin),
        Pointed::Role(Owner),
        Pointed::Group(Ref::Id(a.group)),
        Pointed::Group(Ref::Name("staff".to_owned())),
        Pointed::App(Ref::Id(a.app)),
        Pointed::App(Ref::Name("wiki".to_owned())),
        Pointed::FrontCheck(Ref::Id(a.app)),
        Pointed::AppOfAccess(grant),
        Pointed::OutsideLogin(a.outside.id),
    ];
    let asked = async || {
        let mut files = Vec::new();
        for point in &points {
            files.push(store.set_by(&by, point).await.unwrap());
        }
        files
    };
    assert!(asked().await.iter().all(Option::is_none));

    // Each kind has a file of its own, and none is taken for another. The other organization's marks
    // are of no one here.
    let marked = |side: &Side, prefix: &str| {
        format!(
            "INSERT INTO managed (organization_id, kind, object_id, file)
            SELECT '{organization}', kind, id, '{prefix}' || kind FROM (VALUES
                ('organization', '{organization}'::uuid), ('rules', '{organization}'),
                ('role_admin', '{organization}'), ('role_owner', '{organization}'),
                ('group', '{}'), ('app', '{}'), ('front_check', '{}'), ('outside_login', '{}'))
                marks (kind, id);",
            side.group,
            side.app,
            side.app,
            side.outside.id,
            organization = side.organization
        )
    };
    let all = marked(a, "a/") + &marked(&fixture.b, "b/");
    fixture.database.run(all).await;
    let files: Vec<_> = asked().await.into_iter().map(Option::unwrap).collect();
    let expected = [
        "a/organization",
        "a/rules",
        "a/role_admin",
        "a/role_owner",
        "a/group",
        "a/group",
        "a/app",
        "a/app",
        "a/front_check",
        "a/app",
        "a/outside_login",
    ];
    assert_eq!(files, expected);
    let theirs = Pointed::Group(Ref::Id(fixture.b.group));
    assert_eq!(store.set_by(&by, &theirs).await.unwrap(), None);
}

/// A stolen key can apply plans without a pause, each of them a long one, and as many keys as there may
/// be can do that at once. Whoever ends one of them waits for the plan that is under way and for no
/// other.
#[tokio::test]
async fn plans_do_not_keep_an_admin_from_ending_a_stolen_key() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let operator = Acting::operator(a.organization);
    let (admin, _) = agent(store, a, "admin", [1; 32]).await;
    let (_, stolen) = agent(store, a, "stolen", [2; 32]).await;
    // Each has an app of its own, so that none is refused for what another did, and takes a secret away
    // from it over and over.
    let its_app = |number: u8, secret: [u8; 32]| WantedApp {
        redirect_addresses: Some(at(vec!["https://app.example.com/".to_owned()])),
        secret: Some(at(secret)),
        ..app(&format!("app-{number}"))
    };
    let apps = Wanted {
        apps: (0..60).map(|number| its_app(number, [0; 32])).collect(),
        ..file("all.toml")
    };
    let apps = plan(&fixture, &apps).await;
    store.apply_plan(&operator, apps.id, now()).await.unwrap();
    fixture.database.run("TRUNCATE managed").await;
    slow(&fixture, 0.3).await;
    let mut all = JoinSet::new();
    for number in 0..60_u8 {
        let name = format!("k{number}");
        let (by, _) = agent(store, a, &name, [100 + number; 32]).await;
        let store = store.clone();
        all.spawn(async move {
            for on in 1_u32.. {
                let mut secret = [0; 32];
                secret[..4].copy_from_slice(&on.to_be_bytes());
                let wanted = Wanted {
                    apps: vec![its_app(number, secret)],
                    without_ids: true,
                    ..file(&format!("{number}.toml"))
                };
                let made = store.make_plan(&by, &wanted, now()).await.unwrap();
                let _ = store.apply_plan(&by, made.id, now()).await;
            }
        });
    }
    // The line is full of them.
    let turns = store.turns.clone();
    let here = a.organization.as_uuid();
    until("a line of plans", async || turns.plans_waiting(here) >= 20).await;
    let applied = "SELECT count(*) FROM audit_log WHERE kind = 'plan_applied'";
    let before: u32 = fixture.database.value(applied).await.parse().unwrap();
    let ended = store.end_key(&admin, stolen, now()).await;
    let after: u32 = fixture.database.value(applied).await.parse().unwrap();
    assert!(ended.is_ok(), "{ended:?}");
    // The one under way, one more that began while the end was let in, and one while this was counted.
    assert!(after - before <= 3, "{} plans went first", after - before);
    all.shutdown().await;
}

/// Whatever is written about a plan takes this many seconds.
async fn slow(fixture: &Fixture, seconds: f64) {
    let sql = format!(
        "CREATE OR REPLACE FUNCTION public.slow() RETURNS trigger LANGUAGE plpgsql AS
            $$ BEGIN PERFORM pg_sleep({seconds}); RETURN NULL; END $$;
        CREATE OR REPLACE TRIGGER slow AFTER INSERT ON managed
            FOR EACH STATEMENT EXECUTE FUNCTION public.slow()"
    );
    fixture.database.run(sql).await;
}

/// One plan alone can be longer than an end may wait. It makes room then, does nothing of what it began,
/// and can be applied again. One that nobody waits for ends by itself before another copy of the program
/// has given up on it.
#[tokio::test]
async fn a_long_plan_makes_room_for_an_end() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let operator = Acting::operator(a.organization);
    let (_, stolen) = agent(store, a, "stolen", [2; 32]).await;
    let made = plan(&fixture, &titled("New")).await;
    // Longer than an end waits for its turn, and no statement is that long.
    fixture
        .database
        .run(
            "CREATE FUNCTION public.slow() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN PERFORM pg_sleep(3.5); RETURN NULL; END $$;
            CREATE TRIGGER slow_groups AFTER UPDATE ON groups
                FOR EACH STATEMENT EXECUTE FUNCTION public.slow();
            CREATE TRIGGER slow_marks AFTER INSERT ON managed
                FOR EACH STATEMENT EXECUTE FUNCTION public.slow();
            CREATE TRIGGER slow_log AFTER INSERT ON audit_log
                FOR EACH STATEMENT WHEN (pg_trigger_depth() = 0)
                EXECUTE FUNCTION public.slow()",
        )
        .await;
    let alone = store.apply_plan(&operator, made.id, now()).await;
    let too_long = Error::from(PlanFailure::TooLong);
    assert_eq!(alone.unwrap_err(), too_long);
    // It has been given up, and may still sleep. This waits for that, or it would be taken for the next.
    let it_is_over =
        "BEGIN; LOCK TABLE groups, managed; DROP TRIGGER slow_log ON audit_log; COMMIT";
    fixture.database.run(it_is_over).await;

    let applies = {
        let (store, by) = (store.clone(), operator.clone());
        tokio::spawn(async move {
            let began = std::time::Instant::now();
            let done = store.apply_plan(&by, made.id, now()).await;
            (done, began.elapsed())
        })
    };
    // It has begun something, and what is left of it is longer than an end waits.
    fixture.database.until_one_sleeps().await;
    let ended = store.end_key(&operator, stolen, now()).await;
    assert!(ended.is_ok(), "{ended:?}");
    let (done, had) = applies.await.unwrap();
    assert_eq!(done.unwrap_err(), Error::Busy);
    // Not before it had the time that any plan has: most are done within it.
    assert!(had >= Duration::from_millis(500), "{had:?}");
    assert_eq!(title(&fixture).await, "Staff");

    // In another copy of the program too, which knows nothing of who waits here.
    let copy = Store::open(&fixture.database.url()).await.unwrap();
    let (_, stolen) = agent(store, a, "stolen-too", [3; 32]).await;
    let applies = {
        let by = operator.clone();
        tokio::spawn(async move { copy.apply_plan(&by, made.id, now()).await })
    };
    fixture.database.until_one_sleeps().await;
    // This end comes when the plan has had that time already. It makes room then all the same.
    tokio::time::sleep(Duration::from_millis(700)).await;
    let ended = store.end_key(&operator, stolen, now()).await;
    assert!(ended.is_ok(), "{ended:?}");
    assert_eq!(applies.await.unwrap().unwrap_err(), Error::Busy);

    let quick = "DROP TRIGGER slow_groups ON groups; DROP TRIGGER slow_marks ON managed";
    fixture.database.run(quick).await;
    assert!(store.apply_plan(&operator, made.id, now()).await.is_ok());
    assert_eq!(title(&fixture).await, "New");
}

/// A plan whose connection is lost is done by another, as a change by itself is.
#[tokio::test]
async fn a_plan_that_loses_the_database_is_tried_again() {
    let fixture = unmanaged().await;
    let store = &fixture.store;
    let by = Acting::operator(fixture.a.organization);
    let made = plan(&fixture, &titled("New")).await;
    // Only the first try, and for longer than it takes to end its connection on any machine.
    let slow = "CREATE SEQUENCE public.tries;
        CREATE FUNCTION public.slow() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$ BEGIN
            IF nextval('public.tries') = 1 THEN PERFORM pg_sleep(60); END IF;
            RETURN NULL;
        END $$;
        CREATE TRIGGER slow_groups AFTER UPDATE ON groups
            FOR EACH STATEMENT EXECUTE FUNCTION public.slow()";
    fixture.database.run(slow).await;
    let applies = {
        let (store, by) = (store.clone(), by.clone());
        tokio::spawn(async move { store.apply_plan(&by, made.id, now()).await })
    };
    fixture.database.until_one_sleeps().await;
    let lost = "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
        WHERE datname = current_database() AND wait_event = 'PgSleep'";
    assert_eq!(fixture.database.value(lost).await, "true");
    let applied = applies.await.unwrap();
    assert!(applied.is_ok(), "{applied:?}");
    assert_eq!(title(&fixture).await, "New");
}

/// Postgres is not left with how it went about things when the tables were small.
#[tokio::test]
async fn many_rows_are_checked_with_an_index() {
    let fixture = unmanaged().await;
    let by = Acting::operator(fixture.a.organization);
    let read = |mut tx: Tx<InOrganization>| async move {
        tx.expects_many_rows().await?;
        let set: String = sqlx::query_scalar("SELECT current_setting('enable_seqscan')")
            .fetch_one(tx.connection())
            .await?;
        Ok((tx, set))
    };
    assert_eq!(fixture.store.read(&by, read).await.unwrap(), "off");
}

/// One who plans without a pause keeps no more than so many.
#[tokio::test]
async fn only_so_many_plans_of_one_wait() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let other = agent(store, a, "other", [1; 32]).await.0;
    let others = store
        .make_plan(&other, &titled("New"), now())
        .await
        .unwrap();
    let mut plans = Vec::new();
    for _ in 0..MOST_PLANS + 2 {
        plans.push(plan(&fixture, &titled("New")).await.id);
    }
    let by = Acting::operator(a.organization);
    let mut there = Vec::new();
    for id in &plans {
        there.push(store.plan(&by, *id, now()).await.is_ok());
    }
    assert_eq!(there.iter().filter(|there| **there).count(), 20);
    assert!(!there[0] && !there[1] && there[2]);
    assert!(store.plan(&by, others.id, now()).await.is_ok());
}

/// Nor more than there is room for: a plan can say very much.
#[tokio::test]
async fn long_plans_make_room_for_new_ones() {
    let fixture = unmanaged().await;
    let mut made = Vec::new();
    for _ in 0..3 {
        made.push(plan(&fixture, &titled("New")).await.id);
    }
    // More than half of the room for each, which nothing makes shorter.
    let long = format!(
        "UPDATE plans SET seen = (SELECT jsonb_build_object('a', string_agg(gen_random_uuid()::text, ''))
            FROM generate_series(1, 900000)) WHERE id IN ('{}', '{}')",
        made[0], made[1]
    );
    fixture.database.run(long).await;
    plan(&fixture, &titled("New")).await;
    let left = fixture
        .database
        .value("SELECT string_agg(id::text, ' ' ORDER BY id) FROM plans")
        .await;
    assert!(!left.contains(&made[0].to_string()), "{left}");
    assert!(left.contains(&made[1].to_string()), "{left}");
}

/// What takes long to work out is not in the way of anyone's sign-in, and ends when nobody waits for it.
/// This test has one thread, as a small server has few.
#[tokio::test]
async fn someone_is_let_in_while_a_plan_is_worked_out() {
    let fixture = Fixture::create().await;
    let (store, member) = (&fixture.store, &fixture.a.member);
    let (end, ended) = std::sync::mpsc::channel();
    let works = apart(move || ended.recv().map_err(|_| broken("nobody ended it")));
    let signs_in = async {
        let hash = [7; 32];
        let session = store.start_session(member.person, SignedInBy::Passkey, hash, now());
        assert!(session.await.unwrap().is_ok());
        end.send(()).unwrap();
    };
    let (worked, ()) = tokio::join!(works, signs_in);
    assert_eq!(worked, Ok(()));
}

/// An app that is turned off by a plan is off for the other organizations that it is open to, and their
/// logs say so, as when it is done alone.
#[tokio::test]
async fn other_organizations_are_told_what_a_plan_takes_from_them() {
    let fixture = unmanaged().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    fixture
        .open_app(a.app, a.organization, b.organization)
        .await;
    // It may be called something else by now, which is not this one's to know.
    let known = format!(
        "UPDATE app_organizations SET served_name = 'beta', served_title = 'Beta'
        WHERE app_id = '{}' AND served_organization_id = '{}'",
        a.app, b.organization
    );
    fixture.database.run(known).await;
    let there = Acting::operator(b.organization);
    let to = Holder::Person(b.member.membership);
    store
        .grant(&there, &Ref::Id(a.app), &to, None, None, now())
        .await
        .unwrap();
    let off = of_app(WantedApp {
        enabled: Some(false),
        ..app("wiki")
    });
    let made = plan(&fixture, &off).await;
    let [said] = &made.tells.elsewhere[..] else {
        panic!("{:?}", made.tells);
    };
    assert_eq!((said.count, &said.first[..]), (1, &["Beta".to_owned()][..]));
    let by = Acting::operator(a.organization);
    store.apply_plan(&by, made.id, now()).await.unwrap();
    let there = store.entries(&there, &EntryFilter::default(), PAGE).await;
    let last = &there.unwrap().items[0];
    assert!(matches!(event(last), Event::AppChanged { app, .. } if app.id == a.app));
    assert_eq!(last.word.plan, None, "a plan is of the one that made it");
    // As for one that is changed alone.
    let on = AppChange {
        enabled: Some(true),
        ..AppChange::default()
    };
    let wiki = Ref::Id(a.app);
    let on = store.change_app(&by, &wiki, None, &on, now()).await;
    assert!(on.unwrap().enabled);
}

/// Of the apps that go in one plan, each is told of its sign-ins, and each other organization that has one
/// is told that it is gone.
#[tokio::test]
async fn each_app_that_goes_in_a_plan_is_told_and_so_is_whoever_has_it() {
    let fixture = unmanaged().await;
    let (store, database) = (&fixture.store, &fixture.database);
    let (a, b) = (&fixture.a, &fixture.b);
    let second = AppId::new();
    let more = format!(
        "UPDATE auth_codes SET used_at = now() WHERE used_at IS NULL;
        UPDATE oidc_connections SET tell_sign_out_address = 'https://wiki.example.com/out';
        INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT '{second}', '{0}', issuer_id, 'second', 'Second' FROM apps WHERE id = '{1}';
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            VALUES ('{0}', '{second}', '{0}');
        INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses,
                tell_sign_out_address)
            VALUES ('{0}', '{second}', 'second', '{{https://second.example.com/back}}',
                'https://second.example.com/out');
        INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{0}', '{second}', '{2}');
        INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id, session_id,
                issuer_id, auth_time, methods)
            SELECT gen_random_uuid(), organization_id, '{second}', membership_id, person_id, session_id,
                issuer_id, auth_time, methods FROM app_sessions WHERE id = '{3}';
        INSERT INTO managed (organization_id, kind, object_id, file)
            VALUES ('{0}', 'app', '{1}', 'a.toml'), ('{0}', 'app', '{second}', 'a.toml')",
        a.organization, a.app, a.member.membership, a.member.app_session
    );
    database.run(more).await;
    for app in [a.app, second] {
        fixture.open_app(app, a.organization, b.organization).await;
    }
    let made = plan(&fixture, &file("a.toml")).await;
    let by = Acting::operator(a.organization);
    store.apply_plan(&by, made.id, now()).await.unwrap();
    fixture.write_ends().await;
    let told = "SELECT count(DISTINCT s.app_id) FROM app_sessions s
        JOIN jobs j ON j.data ->> 'sign_in' = s.sid::text WHERE j.kind = 'tell_signed_out'";
    assert_eq!(database.value(told).await, "2");
    let there = Acting::operator(b.organization);
    let there = store.entries(&there, &EntryFilter::default(), PAGE).await;
    let there = there.unwrap().items;
    let closed = there.iter().filter_map(|entry| match event(entry) {
        Event::AppClosedTo { app, .. } => Some(app.id),
        _ => None,
    });
    let closed: BTreeSet<_> = closed.collect();
    assert_eq!(closed, BTreeSet::from([a.app, second]));
}

/// An organization that says yes to an offer while the app is removed is told that it is gone.
#[tokio::test]
async fn whoever_accepts_an_app_while_it_is_removed_is_told() {
    for by_plan in [false, true] {
        let fixture = unmanaged().await;
        let (store, database) = (&fixture.store, &fixture.database);
        let (a, b) = (&fixture.a, &fixture.b);
        let file_sets = format!(
            "INSERT INTO managed (organization_id, kind, object_id, file)
                VALUES ('{}', 'app', '{}', 'a.toml')",
            a.organization, a.app
        );
        database.run(file_sets).await;
        let by = Acting::operator(a.organization);
        let there = Acting::operator(b.organization);
        let wiki = Ref::Id(a.app);
        let offer = store.offer_app(&by, &wiki, b.organization, None, now());
        let offer = offer.await.unwrap().into_inner().id;
        let made = plan(&fixture, &file("a.toml")).await;
        // It has the app, and still has to take out the offer.
        let mut holder = database.superuser().await;
        let hold = format!("BEGIN; SELECT FROM app_offers WHERE id = '{offer}' FOR UPDATE");
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let removes = async {
            // The accepting one, by what it does: it is the removal that has to come second.
            database.until_one_waits_at("DELETE FROM app_offers").await;
            if by_plan {
                store.apply_plan(&by, made.id, now()).await.map(drop)
            } else {
                store.remove_app(&by, &wiki, None).await.map(drop)
            }
        };
        let lets_go = async {
            database.until_waiting(2, || false).await;
            holder.execute("ROLLBACK").await.unwrap();
        };
        let (accepted, removed, ()) =
            tokio::join!(store.accept_offer(&there, offer), removes, lets_go);
        assert!(accepted.is_ok(), "{accepted:?}");
        assert_eq!(removed, Ok(()), "by a plan: {by_plan}");
        let entries = store.entries(&there, &EntryFilter::default(), PAGE).await;
        let last = &entries.unwrap().items[0];
        let is_told = matches!(event(last), Event::AppClosedTo { app, .. } if app.id == a.app);
        assert!(is_told, "by a plan: {by_plan}, {last:?}");
    }
}

/// Two organizations can take ways into the same apps at once, each in the order of its own file. Whoever
/// waits for one app holds none that comes after it, so neither waits for the other for good.
#[tokio::test]
async fn plans_of_several_organizations_hold_the_ways_into_apps_in_one_order() {
    // The owner takes a role from each app, the other organization its access to each.
    for owner_goes in [true, false] {
        let fixture = unmanaged().await;
        let (store, database) = (&fixture.store, &fixture.database);
        let (a, b) = (&fixture.a, &fixture.b);
        let mut apps = [AppId::new(), AppId::new()];
        apps.sort();
        for (app, name) in apps.iter().zip(["first", "second"]) {
            let more = format!(
                "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    SELECT '{app}', '{0}', issuer_id, '{name}', 'App' FROM apps WHERE id = '{1}';
                INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses)
                    VALUES ('{0}', '{app}', '{name}', '{{https://app.example.com/back}}');
                INSERT INTO roles (id, organization_id, app_id, key, title)
                    VALUES (gen_random_uuid(), '{0}', '{app}', 'editor', 'Editor')",
                a.organization, a.app
            );
            database.run(more).await;
            fixture.open_app(*app, a.organization, b.organization).await;
            let given = format!(
                "INSERT INTO access (id, organization_id, app_id, membership_id)
                    VALUES (gen_random_uuid(), '{}', '{app}', '{}')",
                b.organization, b.member.membership
            );
            database.run(given).await;
        }
        // Each file has the later one first.
        let (by, wanted) = if owner_goes {
            let none = |name| WantedApp {
                roles: Some(vec![]),
                ..app(name)
            };
            let wanted = Wanted {
                apps: vec![none("second"), none("first")],
                ..file("a.toml")
            };
            (Acting::operator(a.organization), wanted)
        } else {
            let none = |id: &AppId| WantedOpenedApp {
                spot: Spot::default(),
                app: *id,
                access: Some(vec![]),
            };
            let wanted = Wanted {
                opened_apps: apps.iter().rev().map(none).collect(),
                ..file("b.toml")
            };
            (Acting::operator(b.organization), wanted)
        };
        let made = store.make_plan(&by, &wanted, now()).await.unwrap();
        let lock = |of: &str, app: AppId| format!("SELECT {of}(hallkeep.lock_of('ways {app}'))");
        let mut holder = database.superuser().await;
        let hold = format!("BEGIN; {}", lock("pg_advisory_xact_lock", apps[0]));
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let looks = async {
            database.until_one_waits().await;
            let is_free = database.value(lock("pg_try_advisory_xact_lock", apps[1]));
            let is_free = is_free.await;
            holder.execute("ROLLBACK").await.unwrap();
            is_free
        };
        let (applied, is_free) = tokio::join!(store.apply_plan(&by, made.id, now()), looks);
        assert!(applied.is_ok(), "{applied:?}");
        assert_eq!(is_free, "true", "by the owner: {owner_goes}");
    }
}

/// They are held until the plan is done, so not before it comes to the first that it takes.
#[tokio::test]
async fn a_plan_holds_the_ways_into_apps_no_longer_than_it_has_to() {
    let fixture = unmanaged().await;
    let (database, a) = (&fixture.database, &fixture.a);
    let wanted = Wanted {
        groups: titled("New").groups,
        ..of_app(WantedApp {
            access: Some(vec![]),
            ..app("wiki")
        })
    };
    let made = plan(&fixture, &wanted).await;
    assert!(made.tells.takes_away);
    let mut holder = database.superuser().await;
    let hold = format!(
        "BEGIN; SELECT FROM groups WHERE id = '{}' FOR UPDATE",
        a.group
    );
    holder.execute(AssertSqlSafe(hold)).await.unwrap();
    let looks = async {
        database.until_one_waits().await;
        let lock = format!(
            "SELECT pg_try_advisory_xact_lock(hallkeep.lock_of('ways {}'))",
            a.app
        );
        let is_free = database.value(lock).await;
        holder.execute("ROLLBACK").await.unwrap();
        is_free
    };
    let by = Acting::operator(a.organization);
    let (applied, is_free) = tokio::join!(fixture.store.apply_plan(&by, made.id, now()), looks);
    assert!(applied.is_ok(), "{applied:?}");
    assert_eq!(is_free, "true");
}

/// A plan that lost out against another transaction is done again, also while another plan waits for it.
/// That the database cannot be reached is not so, and nobody is told it.
#[tokio::test]
async fn a_plan_is_tried_again_while_another_waits() {
    let fixture = unmanaged().await;
    let store = &fixture.store;
    let by = Acting::operator(fixture.a.organization);
    let (tries, asked) = (AtomicUsize::new(0), AtomicBool::new(false));
    let first = store.plan_in(&by, true, |tx| async {
        if tries.fetch_add(1, Ordering::Relaxed) == 0 {
            // Both are one task, so by then the other has asked and is in the line.
            until("the other asks", async || asked.load(Ordering::Relaxed)).await;
            return Err(Error::Unavailable);
        }
        Ok((tx, ()))
    });
    let second = async {
        until("the first is tried", async || {
            tries.load(Ordering::Relaxed) > 0
        })
        .await;
        asked.store(true, Ordering::Relaxed);
        store.plan_in(&by, true, |tx| async { Ok((tx, ())) }).await
    };
    let (first, second) = tokio::join!(first, second);
    assert_eq!((first, second), (Ok(()), Ok(())));
    assert_eq!(tries.load(Ordering::Relaxed), 2);
}

/// Refusal: the owner of an app takes a role from it, and with that what others gave by it, after another
/// organization's plan has looked and before it takes the same. Nothing of that plan is done, and it says
/// what is different.
#[tokio::test]
async fn what_another_organization_takes_while_a_plan_waits_is_named() {
    let fixture = unmanaged().await;
    let (store, database) = (&fixture.store, &fixture.database);
    let (a, b) = (&fixture.a, &fixture.b);
    fixture
        .open_app(a.app, a.organization, b.organization)
        .await;
    let given = format!(
        "INSERT INTO access (id, organization_id, app_id, membership_id, role_id)
        SELECT gen_random_uuid(), '{}', app_id, '{}', id FROM roles
        WHERE app_id = '{}' AND key = 'editor'",
        b.organization, b.member.membership, a.app
    );
    database.run(given).await;
    let none = Wanted {
        opened_apps: vec![WantedOpenedApp {
            spot: Spot::default(),
            app: a.app,
            access: Some(vec![]),
        }],
        ..file("b.toml")
    };
    let by = Acting::operator(b.organization);
    let made = store.make_plan(&by, &none, now()).await.unwrap();
    let mut owner = database.superuser().await;
    let holds = format!(
        "BEGIN; SELECT pg_advisory_xact_lock(hallkeep.lock_of('ways {}'))",
        a.app
    );
    owner.execute(AssertSqlSafe(holds)).await.unwrap();
    let takes = async {
        database.until_one_waits().await;
        let role = format!(
            "DELETE FROM roles WHERE app_id = '{}' AND key = 'editor'; COMMIT",
            a.app
        );
        owner.execute(AssertSqlSafe(role)).await.unwrap();
    };
    let (applied, ()) = tokio::join!(store.apply_plan(&by, made.id, now()), takes);
    let names = is_changed(&applied).unwrap_or_else(|| panic!("{applied:?}"));
    let at = format!("opened_apps.{}", a.app);
    assert!(names.iter().any(|name| name.starts_with(&at)), "{names:?}");
}

/// Refusal R27: a plan that was made while a login was off does nothing to it once an owner turned it on, and the other
/// way round. That somebody tried it or came by it meanwhile is no change of it.
#[tokio::test]
async fn a_plan_rests_on_whether_an_outside_login_is_on() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let by = Acting::operator(a.organization);
    let set = |what: &str| {
        format!(
            "UPDATE outside_logins SET {what} WHERE id = '{}'",
            a.outside.id
        )
    };
    let wanted = |client: &str| {
        of_login(WantedOutsideLogin {
            kind: at(LoginKind::Google),
            client_id: Some(at(client.to_owned())),
            enabled: Some(at(false)),
            ..outside("Google")
        })
    };
    for (before, meanwhile) in [("now()", "NULL"), ("NULL", "now()")] {
        let is = |disabled: &str| set(&format!("disabled_at = {disabled}"));
        fixture.database.run(is(before)).await;
        let made = plan(&fixture, &wanted("another")).await;
        fixture.database.run(is(meanwhile)).await;
        let applied = store.apply_plan(&by, made.id, now()).await;
        let told = is_changed(&applied).unwrap().to_vec();
        assert_eq!(told, ["outside_logins.Google"]);
    }
    let made = plan(&fixture, &wanted("hallkeep")).await;
    let tried = set("tried_at = now(), version = version + 1");
    fixture.database.run(tried).await;
    store.apply_plan(&by, made.id, now()).await.unwrap();
    let is = "SELECT client_id || ' ' || (disabled_at IS NOT NULL)::text || ' ' || (tried_at IS NULL)::text";
    let is = format!("{is} FROM outside_logins WHERE id = '{}'", a.outside.id);
    assert_eq!(fixture.database.value(is).await, "hallkeep true true");
}

/// Refusal R51: a file does not take the last way in from the owners either. It is one change with all else that the
/// file does, so nothing of that is done.
#[tokio::test]
async fn a_file_turns_off_no_login_that_an_owner_needs() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    let owner = a.admin.membership;
    let person = a.admin.person.as_uuid();
    let sql = format!(
        "SET session_replication_role = replica;
        DELETE FROM membership_roles WHERE organization_id = '{0}' AND role_id = '{1}';
        INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{0}', '{owner}', '{1}');
        UPDATE memberships SET created_at = now() - interval '30 days', came_back_at = NULL, address_said = true;
        UPDATE organizations SET rules = '{{\"methods\": [\"passkey\", \"outside_login\"], \"second_step\": false}}';
        DELETE FROM passkeys WHERE person_id = '{person}'",
        a.organization, a.roles.owner
    );
    fixture.database.run(sql).await;
    let wanted = Wanted {
        groups: vec![group("new")],
        ..of_login(WantedOutsideLogin {
            kind: at(LoginKind::Google),
            enabled: Some(at(false)),
            ..outside("Google")
        })
    };
    let by = Acting::operator(a.organization);
    let expected = Error::Management(Failure::OutsideLogin(OutsideLoginFailure::NoOwnerLeft));
    // Whoever may turn it off hears it from the plan.
    let refused = store.make_plan(&by, &wanted, now()).await.map(drop);
    assert_eq!(refused, Err(expected.clone()));
    // Whoever only reads hears nothing of what an owner has. Whoever then applies it does.
    set_roles(&fixture, a, a.member.membership, &["auditor"]).await;
    let auditor = inside(store, a, &a.member).await;
    assert!(!auditor.may(Permission::ChangeOrganization));
    let made = store.make_plan(&auditor, &wanted, now()).await.unwrap();
    let applied = store.apply_plan(&by, made.id, now()).await.map(drop);
    assert_eq!(applied, Err(expected.clone()));
    let new = "SELECT count(*)::text FROM groups WHERE name = 'new'";
    assert_eq!(fixture.database.value(new).await, "0");

    // A file that first makes somebody an owner who gets in is held up by no plan, and is done.
    let (admin, member) = (a.admin.membership, a.member.membership);
    let with_owner = Wanted {
        roles: roles(&[(Owner, &[admin, member])]).roles,
        ..wanted.clone()
    };
    let made = store.make_plan(&by, &with_owner, now()).await.unwrap();
    store.apply_plan(&by, made.id, now()).await.unwrap();
    let before = format!(
        "UPDATE outside_logins SET disabled_at = NULL WHERE id = '{}';
        SET session_replication_role = replica;
        DELETE FROM groups WHERE name = 'new';
        DELETE FROM membership_roles WHERE role_id = '{}' AND membership_id = '{member}'",
        a.outside.id, a.roles.owner
    );
    fixture.database.run(before).await;

    // Where everybody has to come through it, the same holds, and with a passkey of an owner it is the way back.
    let only = format!(
        "UPDATE organizations SET rules = '{{\"methods\": [\"outside_login\"], \"owners_with_passkey\": [\"{owner}\"], \"second_step\": false}}'
        WHERE id = '{}'",
        a.organization
    );
    fixture.database.run(only).await;
    let refused = store.make_plan(&by, &wanted, now()).await.map(drop);
    assert_eq!(refused, Err(expected));
    let passkey = format!(
        "SET session_replication_role = replica;
        UPDATE passkeys SET person_id = '{person}' WHERE person_id = '{}'",
        a.member.person.as_uuid()
    );
    fixture.database.run(passkey).await;
    let made = store.make_plan(&by, &wanted, now()).await.unwrap();
    store.apply_plan(&by, made.id, now()).await.unwrap();
    let rules = format!(
        "SELECT rules::text FROM organizations WHERE id = '{}'",
        a.organization
    );
    let rules = fixture.database.value(rules).await;
    let rules =
        hallkeep_core::Rules::read(&serde_json::from_str::<serde_json::Value>(&rules).unwrap());
    assert_eq!(rules.methods, hallkeep_core::Rules::default().methods);
    assert!(rules.owners_with_passkey.is_empty());
}

/// Refusal: nobody tells by a plan that everybody comes through the outside login, not even an owner who could by hand.
#[tokio::test]
async fn a_file_does_not_have_everybody_come_through_an_outside_login() {
    let fixture = unmanaged().await;
    let (store, a) = (&fixture.store, &fixture.a);
    set_roles(&fixture, a, a.admin.membership, &["owner"]).await;
    let wanted = Wanted {
        rules: Some(rules(RulesChange {
            methods: Some([Method::OutsideLogin].into()),
            second_step: Some(false),
            ..RulesChange::default()
        })),
        ..file("a.toml")
    };
    let owner = inside(store, a, &a.admin).await;
    for by in [owner, Acting::operator(a.organization)] {
        let refused = store.make_plan(&by, &wanted, now()).await.unwrap_err();
        let Error::Management(Failure::Plan(PlanFailure::Misfits(faults))) = refused else {
            panic!("{refused:?}")
        };
        assert_eq!(
            faults.first[0].why,
            hallkeep_core::Misfit::OnlyOutsideByOwner
        );
    }
}

/// Refusal R69: no file says anew whom a login by SAML believes that is on or that somebody is connected to, whoever
/// applies it. It is told when the plan is made, and asked again when it is applied: then nothing of the file is done.
#[tokio::test]
async fn no_file_says_whom_a_login_by_saml_in_use_believes() {
    let tried = Tried::create().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    let database = &tried.fixture.database;
    database.run("TRUNCATE managed").await;
    let by = Acting::operator(a.organization);
    let said = |saml: WantedTheirSaml| Wanted {
        groups: vec![group("new")],
        ..of_login(WantedOutsideLogin {
            called: LoginCalled::Id(tried.login),
            kind: at(LoginKind::Saml),
            saml,
            ..outside("")
        })
    };
    let certificates = |all: &[u8]| {
        said(WantedTheirSaml {
            certificates: Some(at(all.iter().map(|of| certificate(*of, *of)).collect())),
            ..WantedTheirSaml::default()
        })
    };
    let elsewhere = said(WantedTheirSaml {
        sign_in: Some(at("https://sso.example.com/other".to_owned())),
        ..WantedTheirSaml::default()
    });
    let refused = Err(Error::from(OutsideLoginFailure::NotByFile));
    let anew = [certificates(&[1, 2, 3]), certificates(&[1]), elsewhere];
    for is in [Is::On, Is::Connected] {
        let is_on = matches!(is, Is::On);
        tried.set(is).await;
        for wanted in &anew {
            let made = store.make_plan(&by, wanted, now()).await;
            if is_on {
                let Err(Error::Management(Failure::Plan(PlanFailure::Misfits(faults)))) = made
                else {
                    panic!("{made:?}")
                };
                let why = hallkeep_core::Misfit::OutsideLogin(OutsideLoginFailure::NotByFile);
                assert_eq!(faults.first[0].why, why);
            } else {
                assert_eq!(made.map(drop), refused);
            }
        }
        // What is there fits, and what lets nobody in is changed beside it.
        let mut same = certificates(&[1, 2]);
        same.outside_logins[0].saml.name_in = Some(at(String::from(if is_on { "cn" } else { "" })));
        let made = store.make_plan(&by, &same, now()).await.unwrap();
        store.apply_plan(&by, made.id, now()).await.unwrap();
        let server = tried.is().await.kind;
        let server = server.saml().unwrap();
        assert_eq!(server.name_in.as_deref(), is_on.then_some("cn"));
        assert_eq!(server.certificates.len(), 2);
        database.run("DELETE FROM groups WHERE name = 'new'").await;
    }
    // Somebody connects an account after the plan was made.
    tried.set(Is::Off).await;
    let connects = format!(
        "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at, by_saml)
        VALUES (gen_random_uuid(), '{}', '{}', '{}', 'https://sso.example.com/metadata', 'a', now(), true)",
        a.organization, a.member.person.as_uuid(), tried.login
    );
    let new = "SELECT count(*)::text FROM groups WHERE name = 'new'";
    for wanted in &anew {
        let made = store.make_plan(&by, wanted, now()).await.unwrap();
        database.run(connects.clone()).await;
        let applied = store.apply_plan(&by, made.id, now()).await;
        assert_eq!(applied.map(drop), refused);
        assert_eq!(database.value(new).await, "0");
        database.run("DELETE FROM outside_people").await;
    }
    // Nobody is connected, so a file sets it up.
    let made = store.make_plan(&by, &anew[0], now()).await.unwrap();
    store.apply_plan(&by, made.id, now()).await.unwrap();
    let server = tried.is().await.kind;
    assert_eq!(server.saml().unwrap().certificates.len(), 3);
}

/// Refusals R51 and R69: a login by SAML that is on holds up no file that turns the owners' other one off, unless a
/// certificate of it is known to be its server's. By hand it is the same.
#[tokio::test]
async fn a_file_counts_no_login_as_a_way_in_whose_certificates_never_signed() {
    let tried = Tried::create().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    let database = &tried.fixture.database;
    tried.make_owner(a, &a.member).await;
    tried.set(Is::Connected).await;
    let google = format!(
        "TRUNCATE managed;
        UPDATE outside_logins SET disabled_at = NULL WHERE id = '{0}';
        INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
        VALUES (gen_random_uuid(), '{1}', '{2}', '{0}', 'https://accounts.google.com', 'b', now())",
        a.outside.id, a.organization, a.member.person.as_uuid()
    );
    let never = "UPDATE outside_certificates SET last_signed_at = NULL";
    let ready = [&google, &by_logins_alone(&tried), never].join(";");
    database.run(ready).await;
    let by = Acting::operator(a.organization);
    let off = of_login(WantedOutsideLogin {
        kind: at(LoginKind::Google),
        enabled: Some(at(false)),
        ..outside("Google")
    });
    let refused = store.make_plan(&by, &off, now()).await.map(drop);
    assert_eq!(refused, Err(OutsideLoginFailure::NoOwnerLeft.into()));
    database
        .run("UPDATE outside_certificates SET last_signed_at = now()")
        .await;
    let made = store.make_plan(&by, &off, now()).await.unwrap();
    // It is asked again when it is applied.
    database.run(never).await;
    let refused = store.apply_plan(&by, made.id, now()).await.map(drop);
    assert_eq!(refused, Err(OutsideLoginFailure::NoOwnerLeft.into()));
}
